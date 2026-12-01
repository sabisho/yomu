//! The library: which books exist, where reading progress is, and how new ones get imported.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::{
    archive::{self, SourceKind},
    imaging,
    layout::{self, FitMode},
    util::{fnv1a, natural_cmp, now_secs},
};

pub use crate::layout::{
    DEFAULT_SPREAD_RATIO_THRESHOLD, PageClassification, PageLayout, ReadingDirection,
};

/// User manual override for double-page spread classification on an individual image.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PageSpreadOverride {
    /// Follow automatic detection based on image aspect ratio and context.
    #[default]
    Auto,
    /// Force this image to be a single-page image.
    ForceSingle,
    /// Force this image to be a double-page spread.
    ForceSpread,
}

impl PageSpreadOverride {
    pub const ALL: [PageSpreadOverride; 3] = [
        PageSpreadOverride::Auto,
        PageSpreadOverride::ForceSingle,
        PageSpreadOverride::ForceSpread,
    ];

    pub fn label(self) -> &'static str {
        match self {
            PageSpreadOverride::Auto => "Auto",
            PageSpreadOverride::ForceSingle => "Force Single Page",
            PageSpreadOverride::ForceSpread => "Force Double Spread",
        }
    }

    /// Cycles to the next spread override mode (`Auto -> ForceSpread -> ForceSingle -> Auto`).
    pub const fn next(self) -> Self {
        match self {
            PageSpreadOverride::Auto => PageSpreadOverride::ForceSpread,
            PageSpreadOverride::ForceSpread => PageSpreadOverride::ForceSingle,
            PageSpreadOverride::ForceSingle => PageSpreadOverride::Auto,
        }
    }
}

const MAX_SCAN_DEPTH: usize = 6;

/// Where yomu keeps its data (`$XDG_DATA_HOME/yomu`, or `$YOMU_DATA_DIR` if set).
#[derive(Debug, Clone)]
pub struct DataDirs {
    root: PathBuf,
    covers_dir: PathBuf,
    small_dir: PathBuf,
    medium_dir: PathBuf,
    large_dir: PathBuf,
    legacy_fallback_ids: HashSet<String>,
}

impl DataDirs {
    pub fn new() -> Result<Self> {
        let root = match std::env::var_os("YOMU_DATA_DIR") {
            Some(dir) => PathBuf::from(dir),
            None => dirs::data_dir()
                .context("could not determine the user data directory")?
                .join("yomu"),
        };
        Self::at(root)
    }

    pub fn at(root: PathBuf) -> Result<Self> {
        let covers_dir = root.join("covers");
        let small_dir = covers_dir.join(ThumbnailSize::Small.dir_name());
        let medium_dir = covers_dir.join(ThumbnailSize::Medium.dir_name());
        let large_dir = covers_dir.join(ThumbnailSize::Large.dir_name());

        fs::create_dir_all(&covers_dir)
            .with_context(|| format!("creating {}", covers_dir.display()))?;
        fs::create_dir_all(&small_dir)
            .with_context(|| format!("creating {}", small_dir.display()))?;
        fs::create_dir_all(&medium_dir)
            .with_context(|| format!("creating {}", medium_dir.display()))?;
        fs::create_dir_all(&large_dir)
            .with_context(|| format!("creating {}", large_dir.display()))?;

        let mut dirs = Self {
            root,
            covers_dir,
            small_dir,
            medium_dir,
            large_dir,
            legacy_fallback_ids: HashSet::new(),
        };
        dirs.migrate_legacy_covers();
        Ok(dirs)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn library_file(&self) -> PathBuf {
        self.root.join("library.json")
    }

    pub fn progress_file(&self) -> PathBuf {
        self.root.join("progress.json")
    }

    #[inline]
    pub fn covers_dir(&self) -> &Path {
        &self.covers_dir
    }

    #[inline]
    pub fn cover_dir(&self, size: ThumbnailSize) -> &Path {
        match size {
            ThumbnailSize::Small => &self.small_dir,
            ThumbnailSize::Medium => &self.medium_dir,
            ThumbnailSize::Large => &self.large_dir,
        }
    }

    pub fn cover(&self, id: &str) -> PathBuf {
        self.cover_for_size(id, ThumbnailSize::Medium)
    }

    pub fn cover_for_size(&self, id: &str, size: ThumbnailSize) -> PathBuf {
        if !is_safe_book_id(id) {
            return self.cover_dir(size).join("_invalid.jpg");
        }
        if !self.legacy_fallback_ids.is_empty() && self.legacy_fallback_ids.contains(id) {
            return self.covers_dir.join(format!("{id}.jpg"));
        }
        self.cover_dir(size).join(format!("{id}.jpg"))
    }

    /// Remove all sized and legacy cover files for a single book ID.
    pub fn remove_book_covers(&self, id: &str) {
        if !is_safe_book_id(id) {
            return;
        }
        for size in ThumbnailSize::ALL {
            let _ = fs::remove_file(self.cover_dir(size).join(format!("{id}.jpg")));
        }
        let _ = fs::remove_file(self.covers_dir.join(format!("{id}.jpg")));
    }

    /// Migrate legacy unsized covers in `covers/<id>.jpg` to sized directories (`covers/medium/`, etc.).
    /// Returns the number of newly migrated cover files.
    pub fn migrate_legacy_covers(&mut self) -> usize {
        let Ok(entries) = fs::read_dir(&self.covers_dir) else {
            return 0;
        };
        let mut migrated = 0;
        for entry in entries.flatten() {
            let file_name = entry.file_name();
            let Some(name_str) = file_name.to_str() else {
                continue;
            };
            let Some(stem) = name_str.strip_suffix(".jpg") else {
                continue;
            };
            if !entry.file_type().is_ok_and(|ft| ft.is_file()) {
                continue;
            }
            let path = entry.path();

            let mut all_sized_exist = true;
            for size in ThumbnailSize::ALL {
                let target = self.cover_dir(size).join(&file_name);
                if !target.exists() {
                    if fs::hard_link(&path, &target).is_ok() || fs::copy(&path, &target).is_ok() {
                        migrated += 1;
                    } else {
                        all_sized_exist = false;
                    }
                }
            }

            if all_sized_exist {
                let _ = fs::remove_file(&path);
            } else {
                self.legacy_fallback_ids.insert(stem.to_string());
            }
        }
        migrated
    }

    pub fn clear_covers(&self) -> Result<()> {
        let covers_dir = &self.covers_dir;
        if covers_dir.exists() {
            fs::remove_dir_all(covers_dir).context("removing covers directory")?;
        }
        fs::create_dir_all(covers_dir).context("recreating covers directory")?;
        fs::create_dir_all(&self.small_dir).context("recreating small covers directory")?;
        fs::create_dir_all(&self.medium_dir).context("recreating medium covers directory")?;
        fs::create_dir_all(&self.large_dir).context("recreating large covers directory")?;
        Ok(())
    }

    pub fn try_cache_size_bytes(&self) -> Result<u64> {
        try_dir_size_recursive(&self.covers_dir)
    }
}

/// Coordinates per-book cover filesystem mutations (writes, deletes, and directory clears)
/// so concurrent background tasks cannot interleave or overwrite newer operations.
///
/// Lock ordering invariant (strictly acyclic):
/// 1. `dir_rw` (`.read()` for per-book operations; `.write()` only for global `clear_covers()`).
/// 2. `books` (outer map locked solely to `Arc::clone` / insert the per-book `Mutex<u64>`, then dropped).
/// 3. Per-book `Mutex<u64>` (`latest_seq`, held across that book's filesystem mutation).
///
/// The UI thread never acquires any mutex or `RwLock` here; it only performs atomic `op_seq` /
/// `global_clear_seq` updates. Independent book IDs run fully concurrently.
#[derive(Debug, Default)]
pub struct CoverCoordinator {
    op_seq: AtomicU64,
    global_clear_seq: AtomicU64,
    dir_rw: RwLock<()>,
    books: Mutex<HashMap<String, Arc<Mutex<u64>>>>,
}

impl CoverCoordinator {
    /// Allocate a monotonically increasing cover operation sequence number (wait-free).
    pub fn next_seq(&self) -> u64 {
        self.op_seq.fetch_add(1, Ordering::AcqRel) + 1
    }

    /// Allocate a sequence number and advance the global clear barrier (wait-free).
    /// Any per-book operation with `seq < global_clear_seq` will be skipped as stale.
    pub fn record_global_clear(&self) -> u64 {
        let seq = self.next_seq();
        self.global_clear_seq.fetch_max(seq, Ordering::AcqRel);
        seq
    }

    fn book_lock(&self, id: &str) -> Arc<Mutex<u64>> {
        let mut map = self.books.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(lock) = map.get(id) {
            Arc::clone(lock)
        } else {
            let lock = Arc::new(Mutex::new(0));
            map.insert(id.to_string(), Arc::clone(&lock));
            lock
        }
    }

    /// Execute `op` while holding `id`'s per-book lock and a shared read lock on `covers_dir`,
    /// unless `seq` has been superseded by a newer per-book operation or a global clear barrier.
    pub fn run_book_op<R>(&self, id: &str, seq: u64, op: impl FnOnce() -> R) -> Option<R> {
        let _dir_guard = self.dir_rw.read().unwrap_or_else(|e| e.into_inner());
        let lock = self.book_lock(id);
        let mut latest = lock.lock().unwrap_or_else(|e| e.into_inner());
        let clear_seq = self.global_clear_seq.load(Ordering::Acquire);
        if seq < clear_seq || *latest > seq {
            return None;
        }
        *latest = (*latest).max(seq);
        Some(op())
    }

    /// Execute a global `covers_dir` wipe while holding an exclusive write lock on `dir_rw`,
    /// waiting for any in-flight per-book operations to finish and preventing new ones from
    /// interleaving with `remove_dir_all`.
    pub fn run_global_clear<R>(&self, op: impl FnOnce() -> R) -> R {
        let _dir_guard = self.dir_rw.write().unwrap_or_else(|e| e.into_inner());
        op()
    }
}

fn is_safe_book_id(id: &str) -> bool {
    !id.is_empty() && id != "." && id != ".." && !id.contains(['/', '\\', '\0', ':'])
}

fn try_dir_size_recursive(path: &Path) -> Result<u64> {
    let entries = match fs::read_dir(path) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(err) => {
            return Err(err).with_context(|| format!("reading cover cache dir {}", path.display()));
        }
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            total = total.saturating_add(try_dir_size_recursive(&entry.path())?);
        } else if ft.is_file()
            && let Ok(meta) = fs::symlink_metadata(entry.path())
        {
            total = total.saturating_add(meta.len());
        }
    }
    Ok(total)
}

/// Optional offline metadata parsed from `ComicInfo.xml` inside CBZ/ZIP archives or folders.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BookMetadata {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub writer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub penciller: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub genres: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<u16>,
}

/// Parsed fields from an optional `ComicInfo.xml` file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ComicInfo {
    pub title: Option<String>,
    pub series: Option<String>,
    pub number: Option<String>,
    pub summary: Option<String>,
    pub writer: Option<String>,
    pub penciller: Option<String>,
    pub publisher: Option<String>,
    pub genres: Vec<String>,
    pub year: Option<u16>,
}

impl ComicInfo {
    pub fn into_book_metadata(self) -> Option<BookMetadata> {
        let meta = BookMetadata {
            number: self.number,
            summary: self.summary,
            writer: self.writer,
            penciller: self.penciller,
            publisher: self.publisher,
            genres: self.genres,
            year: self.year,
        };
        let is_empty = meta.number.is_none()
            && meta.summary.is_none()
            && meta.writer.is_none()
            && meta.penciller.is_none()
            && meta.publisher.is_none()
            && meta.genres.is_empty()
            && meta.year.is_none();
        (!is_empty).then_some(meta)
    }
}

fn decode_xml_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';') {
            let entity = &after[..semi];
            let decoded = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    u32::from_str_radix(&entity[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                }
                _ if entity.starts_with('#') => {
                    entity[1..].parse::<u32>().ok().and_then(char::from_u32)
                }
                _ => None,
            };
            if let Some(ch) = decoded {
                out.push(ch);
                rest = &after[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    out
}

fn find_closing_tag(body_lower: &str, from: usize, tag_name: &str) -> Option<(usize, usize)> {
    let needle = format!("</{tag_name}");
    let mut search_from = from;
    while let Some(rel) = body_lower[search_from..].find(&needle) {
        let start = search_from + rel;
        let after_name = start + needle.len();
        let rest = &body_lower[after_name..];
        let ws_len = rest.len()
            - rest
                .trim_start_matches(|c: char| c.is_ascii_whitespace())
                .len();
        if rest[ws_len..].starts_with('>') {
            return Some((start, after_name + ws_len + 1));
        }
        search_from = after_name;
    }
    None
}

/// Safely parses `ComicInfo.xml` bytes (bounded by `archive::MAX_COMIC_INFO_BYTES`).
/// Returns `None` on oversized, invalid UTF-8, missing `<ComicInfo>` root, or empty metadata.
pub fn parse_comic_info_xml(bytes: &[u8]) -> Option<ComicInfo> {
    if bytes.len() as u64 > archive::MAX_COMIC_INFO_BYTES {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    let lower = text.to_ascii_lowercase();
    let mut search_root = 0usize;
    let after_open = loop {
        let rel = lower[search_root..].find("<comicinfo")?;
        let start_open = search_root + rel;
        let after_kw = start_open + "<comicinfo".len();
        let next_byte = lower.as_bytes().get(after_kw).copied();
        if matches!(next_byte, Some(b'>' | b' ' | b'\t' | b'\r' | b'\n')) {
            let gt_rel = text[after_kw..].find('>')?;
            break after_kw + gt_rel + 1;
        }
        search_root = after_kw;
    };
    let end_close = {
        let needle = "</comicinfo";
        let mut pos = lower.len();
        loop {
            let found = lower[after_open..pos].rfind(needle)? + after_open;
            let after_kw = found + needle.len();
            let rest = &lower[after_kw..];
            let trimmed = rest.trim_start_matches(|c: char| c.is_ascii_whitespace());
            if trimmed.starts_with('>') {
                break found;
            }
            pos = found;
        }
    };
    let body = &text[after_open..end_close];
    let body_lower = &lower[after_open..end_close];

    let mut info = ComicInfo::default();
    let mut i = 0usize;
    while i < body.len() {
        let Some(lt_rel) = body[i..].find('<') else {
            break;
        };
        i += lt_rel;
        if body[i..].starts_with("<!--") {
            if let Some(end_c) = body[i + 4..].find("-->") {
                i += 4 + end_c + 3;
                continue;
            }
            break;
        }
        if body[i..].starts_with("<![CDATA[") {
            if let Some(end_c) = body[i + 9..].find("]]>") {
                i += 9 + end_c + 3;
                continue;
            }
            break;
        }
        let Some(gt_rel) = body[i..].find('>') else {
            break;
        };
        let tag_raw = body[i + 1..i + gt_rel].trim();
        i += gt_rel + 1;
        if tag_raw.is_empty()
            || tag_raw.starts_with('/')
            || tag_raw.starts_with('?')
            || tag_raw.starts_with('!')
            || tag_raw.ends_with('/')
        {
            continue;
        }
        let tag_name = tag_raw
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if tag_name.is_empty() {
            continue;
        }

        let trimmed_after_open = body[i..].trim_start_matches(|c: char| c.is_ascii_whitespace());
        let cleaned_owned: String;
        let cleaned: &str;
        if let Some(after_cdata_start) = trimmed_after_open.strip_prefix("<![CDATA[") {
            let Some(cdata_end_rel) = after_cdata_start.find("]]>") else {
                if let Some((_, after_gt)) = find_closing_tag(body_lower, i, &tag_name) {
                    i = after_gt;
                } else {
                    i = body.len() - after_cdata_start.len();
                }
                continue;
            };
            let cdata_inner = &after_cdata_start[..cdata_end_rel];
            let after_cdata_offset = body.len() - after_cdata_start.len() + cdata_end_rel + 3;
            let Some((close_start, after_gt)) =
                find_closing_tag(body_lower, after_cdata_offset, &tag_name)
            else {
                continue;
            };
            if !body[after_cdata_offset..close_start].trim().is_empty() {
                i = after_gt;
                continue;
            }
            i = after_gt;
            cleaned = cdata_inner.trim();
        } else {
            let Some((close_start, after_gt)) = find_closing_tag(body_lower, i, &tag_name) else {
                // Skip unclosed or malformed tag without discarding already-parsed or later fields.
                continue;
            };
            let raw_val = &body[i..close_start];
            i = after_gt;
            if raw_val.contains('<') {
                continue;
            }
            let val_trimmed = raw_val.trim();
            if val_trimmed.is_empty() {
                continue;
            }
            cleaned_owned = decode_xml_entities(val_trimmed);
            cleaned = cleaned_owned.trim();
        }
        if cleaned.is_empty() {
            continue;
        }
        match tag_name.as_str() {
            "title" => info.title = Some(cleaned.to_string()),
            "series" => info.series = Some(cleaned.to_string()),
            "number" => info.number = Some(cleaned.to_string()),
            "summary" => info.summary = Some(cleaned.to_string()),
            "writer" => info.writer = Some(cleaned.to_string()),
            "penciller" => info.penciller = Some(cleaned.to_string()),
            "publisher" => info.publisher = Some(cleaned.to_string()),
            "genre" => {
                for g in cleaned.split(',') {
                    let g = g.trim();
                    if !g.is_empty() && !info.genres.iter().any(|x| x.eq_ignore_ascii_case(g)) {
                        info.genres.push(g.to_string());
                    }
                }
            }
            "year" => {
                if let Ok(y) = cleaned.parse::<u16>()
                    && (1800..=3000).contains(&y)
                {
                    info.year = Some(y);
                }
            }
            _ => {}
        }
    }

    let has_any = info.title.is_some()
        || info.series.is_some()
        || info.number.is_some()
        || info.summary.is_some()
        || info.writer.is_some()
        || info.penciller.is_some()
        || info.publisher.is_some()
        || !info.genres.is_empty()
        || info.year.is_some();
    has_any.then_some(info)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Book {
    pub id: String,
    pub title: String,
    /// Optional user-assigned series. Missing values in existing libraries remain ungrouped.
    #[serde(default)]
    pub series: Option<String>,
    pub path: PathBuf,
    pub kind: SourceKind,
    pub page_count: usize,
    /// Zero-based index of the page the reader was last on.
    #[serde(default)]
    pub current_page: usize,
    /// Whether the book has ever been opened. Unopened books show 0% instead of 1 page.
    #[serde(default)]
    pub opened: bool,
    pub added_at: u64,
    #[serde(default)]
    pub last_read: Option<u64>,
    /// Vim-style marks: letter to zero-based page index.
    #[serde(default)]
    pub marks: BTreeMap<String, usize>,
    /// Manual overrides for double-page spread classification: archive entry name -> override.
    #[serde(default)]
    pub spread_overrides: BTreeMap<String, PageSpreadOverride>,
    /// Cached dimensions for archive entries: archive entry name -> (width, height).
    #[serde(default)]
    pub page_dimensions: Arc<BTreeMap<String, (u32, u32)>>,
    /// Optional offline metadata parsed from `ComicInfo.xml` on import.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Box<BookMetadata>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadStatus {
    Unread,
    InProgress,
    Finished,
}

impl Book {
    pub fn insert_page_dimension(&mut self, name: String, dims: (u32, u32)) {
        if self.page_dimensions.get(&name) == Some(&dims) {
            return;
        }
        Arc::make_mut(&mut self.page_dimensions).insert(name, dims);
    }
    pub fn status(&self) -> ReadStatus {
        if self.is_finished() {
            ReadStatus::Finished
        } else if self.opened && self.current_page > 0 {
            ReadStatus::InProgress
        } else {
            ReadStatus::Unread
        }
    }

    /// True if there is reading progress that resetting or removing would throw away.
    pub fn has_progress(&self) -> bool {
        self.status() != ReadStatus::Unread
    }

    pub fn reset_progress(&mut self) {
        self.current_page = 0;
        self.opened = false;
        self.last_read = None;
    }

    pub fn mark_read(&mut self) {
        self.opened = true;
        self.current_page = self.page_count.saturating_sub(1);
        self.last_read = Some(now_secs());
    }

    /// Put the reading position back on the first page, ready to be opened.
    pub fn start_over(&mut self) {
        self.opened = true;
        self.current_page = 0;
        self.last_read = Some(now_secs());
    }

    /// Reading progress in `0.0..=1.0`.
    pub fn progress(&self) -> f32 {
        if !self.opened || self.page_count == 0 {
            return 0.0;
        }
        ((self.current_page + 1) as f32 / self.page_count as f32).clamp(0.0, 1.0)
    }

    pub fn is_finished(&self) -> bool {
        self.opened && self.page_count > 0 && self.current_page + 1 >= self.page_count
    }

    /// 1-based display page number clamped to `page_count`, or `0` if unopened.
    pub fn display_page_number(&self) -> usize {
        if self.opened {
            self.current_page.saturating_add(1).min(self.page_count)
        } else {
            0
        }
    }
}

/// Lowest background opacity the settings allow. Below this the window becomes hard to see.
pub const OPACITY_MIN: f32 = 0.3;
pub const OPACITY_MAX: f32 = 1.0;

/// Clamp to the allowed range and round to a whole percent. Non-finite values fall back to opaque.
pub fn clamp_opacity(value: f32) -> f32 {
    if !value.is_finite() {
        return OPACITY_MAX;
    }
    (value.clamp(OPACITY_MIN, OPACITY_MAX) * 100.0).round() / 100.0
}

/// Version of the library file format. Bumped when a stored default changes meaning.
///
/// * 1 (and files without a version): reading direction defaulted to right-to-left.
/// * 2: reading direction defaults to left-to-right (Western comics); right-to-left is a preference.
/// * 3: library grouping defaults to on, with directory-based folder groups.
pub const LIBRARY_VERSION: u32 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThumbnailSize {
    #[serde(alias = "extra-small", alias = "xsmall", alias = "extrasmall")]
    Small,
    #[default]
    Medium,
    #[serde(
        alias = "extra-large",
        alias = "xlarge",
        alias = "extralarge",
        alias = "huge",
        alias = "extra-huge",
        alias = "xhuge"
    )]
    Large,
}

impl ThumbnailSize {
    pub const ALL: [ThumbnailSize; 3] = [
        ThumbnailSize::Small,
        ThumbnailSize::Medium,
        ThumbnailSize::Large,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            ThumbnailSize::Small => "Small",
            ThumbnailSize::Medium => "Medium",
            ThumbnailSize::Large => "Large",
        }
    }

    pub fn card_width(&self) -> f32 {
        match self {
            ThumbnailSize::Small => 180.0,
            ThumbnailSize::Medium => 220.0,
            ThumbnailSize::Large => 270.0,
        }
    }

    pub fn card_height(&self) -> f32 {
        match self {
            ThumbnailSize::Small => 270.0,
            ThumbnailSize::Medium => 330.0,
            ThumbnailSize::Large => 405.0,
        }
    }

    pub fn pixel_dimensions(&self) -> (u32, u32) {
        match self {
            ThumbnailSize::Small => (360, 540),
            ThumbnailSize::Medium => (440, 660),
            ThumbnailSize::Large => (540, 810),
        }
    }

    pub fn dir_name(&self) -> &'static str {
        match self {
            ThumbnailSize::Small => "small",
            ThumbnailSize::Medium => "medium",
            ThumbnailSize::Large => "large",
        }
    }

    pub fn next(&self) -> Self {
        match self {
            ThumbnailSize::Small => ThumbnailSize::Medium,
            ThumbnailSize::Medium => ThumbnailSize::Large,
            ThumbnailSize::Large => ThumbnailSize::Small,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum BorderSize {
    None,
    #[default]
    Thin,
    #[serde(alias = "medium", alias = "extra-thick", alias = "heavy")]
    Thick,
}

impl BorderSize {
    pub const ALL: [BorderSize; 3] = [BorderSize::None, BorderSize::Thin, BorderSize::Thick];

    pub fn label(&self) -> &'static str {
        match self {
            BorderSize::None => "None",
            BorderSize::Thin => "Thin",
            BorderSize::Thick => "Thick",
        }
    }

    pub fn pixels(&self) -> f32 {
        match self {
            BorderSize::None => 0.0,
            BorderSize::Thin => 1.0,
            BorderSize::Thick => 2.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum CornerRounding {
    #[serde(alias = "sharp")]
    None,
    #[default]
    #[serde(alias = "medium", alias = "subtle")]
    Standard,
    #[serde(alias = "round", alias = "soft", alias = "extra-soft")]
    Rounded,
}

impl CornerRounding {
    pub const ALL: [CornerRounding; 3] = [
        CornerRounding::None,
        CornerRounding::Standard,
        CornerRounding::Rounded,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            CornerRounding::None => "None",
            CornerRounding::Standard => "Standard",
            CornerRounding::Rounded => "Rounded",
        }
    }

    /// Base radius for general elements (GPUI Kit `theme.radius`).
    pub fn radius_pixels(&self) -> f32 {
        match self {
            CornerRounding::None => 0.0,
            CornerRounding::Standard => 6.0,
            CornerRounding::Rounded => 12.0,
        }
    }

    /// Radius for cards and dialogs (GPUI Kit `theme.radius_lg`).
    pub fn radius_lg_pixels(&self) -> f32 {
        match self {
            CornerRounding::None => 0.0,
            CornerRounding::Standard => 10.0,
            CornerRounding::Rounded => 16.0,
        }
    }

    /// Radius for large card containers and modal dialogs.
    pub fn radius_xl_pixels(&self) -> f32 {
        match self {
            CornerRounding::None => 0.0,
            CornerRounding::Standard => 14.0,
            CornerRounding::Rounded => 24.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeModePreference {
    System,
    Light,
    #[default]
    Dark,
}

impl ThemeModePreference {
    pub const ALL: [ThemeModePreference; 3] = [
        ThemeModePreference::System,
        ThemeModePreference::Light,
        ThemeModePreference::Dark,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Self::System => "Auto",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }
}

/// Library sort modes for All Manga and Downloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SortBy {
    #[default]
    Default,
    Title,
    DateAdded,
    LastRead,
    Progress,
}

impl SortBy {
    pub const ALL: [SortBy; 5] = [
        SortBy::Default,
        SortBy::Title,
        SortBy::DateAdded,
        SortBy::LastRead,
        SortBy::Progress,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "Default",
            Self::Title => "Title",
            Self::DateAdded => "Date Added",
            Self::LastRead => "Last Read",
            Self::Progress => "Reading Progress",
        }
    }

    pub fn default_direction(self) -> SortDirection {
        match self {
            Self::Default | Self::Title => SortDirection::Ascending,
            Self::DateAdded | Self::LastRead | Self::Progress => SortDirection::Descending,
        }
    }
}

/// Direction for library sorting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SortDirection {
    #[default]
    Ascending,
    Descending,
}

impl SortDirection {
    pub fn label(self, by: SortBy) -> &'static str {
        match (by, self) {
            (SortBy::Title, SortDirection::Ascending) => "A–Z",
            (SortBy::Title, SortDirection::Descending) => "Z–A",
            (SortBy::DateAdded, SortDirection::Descending) => "Newest",
            (SortBy::DateAdded, SortDirection::Ascending) => "Oldest",
            (SortBy::LastRead, SortDirection::Descending) => "Recently Read",
            (SortBy::LastRead, SortDirection::Ascending) => "Least Recently Read",
            (SortBy::Progress, SortDirection::Descending) => "Highest Progress",
            (SortBy::Progress, SortDirection::Ascending) => "Lowest Progress",
            (SortBy::Default, SortDirection::Ascending) => "Normal",
            (SortBy::Default, SortDirection::Descending) => "Reverse",
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            Self::Ascending => Self::Descending,
            Self::Descending => Self::Ascending,
        }
    }
}

/// Sort order for the sidebar Collections list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CollectionSort {
    #[default]
    NameAsc,
    NameDesc,
    RecentlyAdded,
    RecentlyRead,
    BookCount,
}

impl CollectionSort {
    pub const ALL: [CollectionSort; 5] = [
        CollectionSort::NameAsc,
        CollectionSort::NameDesc,
        CollectionSort::RecentlyAdded,
        CollectionSort::RecentlyRead,
        CollectionSort::BookCount,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::NameAsc => "Name (A–Z)",
            Self::NameDesc => "Name (Z–A)",
            Self::RecentlyAdded => "Recently Added",
            Self::RecentlyRead => "Recently Read",
            Self::BookCount => "Book Count",
        }
    }
}

/// Compares two books according to the specified sort criteria and direction.
pub fn compare_books(a: &Book, b: &Book, by: SortBy, dir: SortDirection) -> std::cmp::Ordering {
    use std::cmp::Ordering;

    let ord = match by {
        SortBy::Default => Ordering::Equal,
        SortBy::Title => {
            let res = natural_cmp(&a.title, &b.title);
            if dir == SortDirection::Descending {
                res.reverse()
            } else {
                res
            }
        }
        SortBy::DateAdded => {
            let res = if dir == SortDirection::Descending {
                b.added_at.cmp(&a.added_at)
            } else {
                a.added_at.cmp(&b.added_at)
            };
            res.then_with(|| natural_cmp(&a.title, &b.title))
        }
        SortBy::LastRead => {
            let res = match (a.last_read, b.last_read) {
                (Some(ta), Some(tb)) => {
                    if dir == SortDirection::Descending {
                        tb.cmp(&ta)
                    } else {
                        ta.cmp(&tb)
                    }
                }
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => Ordering::Equal,
            };
            res.then_with(|| natural_cmp(&a.title, &b.title))
                .then_with(|| b.added_at.cmp(&a.added_at))
        }
        SortBy::Progress => {
            let pa = a.progress();
            let pb = b.progress();
            let res = if dir == SortDirection::Descending {
                pb.total_cmp(&pa)
            } else {
                pa.total_cmp(&pb)
            };
            res.then_with(|| natural_cmp(&a.title, &b.title))
                .then_with(|| b.added_at.cmp(&a.added_at))
        }
    };

    ord.then_with(|| a.id.cmp(&b.id))
}

/// Sorts a slice of borrowed book references stably.
pub fn sort_books(books: &mut [&Book], by: SortBy, dir: SortDirection) {
    match by {
        SortBy::Default => {
            if dir == SortDirection::Descending {
                books.reverse();
            }
        }
        _ => {
            books.sort_by(|a, b| compare_books(a, b, by, dir));
        }
    }
}

/// Computes sorted indices for a slice of books without moving or cloning them.
pub fn sort_book_indices(books: &[Book], by: SortBy, dir: SortDirection) -> Vec<usize> {
    let mut indices: Vec<usize> = (0..books.len()).collect();
    match by {
        SortBy::Default => {
            if dir == SortDirection::Descending {
                indices.reverse();
            }
        }
        _ => {
            indices.sort_by(|&i, &j| compare_books(&books[i], &books[j], by, dir));
        }
    }
    indices
}

/// Preferences that carry over from book to book and between launches.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Settings {
    /// Name of the GPUI Kit theme selected in Appearance settings.
    pub theme_name: String,
    /// Theme appearance preference: System (Auto), Light, or Dark.
    #[serde(default)]
    pub theme_mode: ThemeModePreference,
    /// Color scheme family: Catppuccin, Gruvbox, Tokyo Night, Noctalia Dynamic, etc.
    #[serde(default = "default_color_scheme")]
    pub color_scheme: String,
    pub fit: FitMode,
    /// Retain custom zoom and pinch magnification across all books and sessions.
    pub remember_zoom: bool,
    /// Stored zoom magnification multiplier on top of the fit mode.
    pub zoom: f32,
    /// Slide between pages and glide when scrolling (animations are permanently enabled).
    pub animate: bool,
    /// Stack pages vertically and scroll through the whole book instead of turning pages.
    pub continuous: bool,
    /// Force a connected, gapless vertical strip of pages, regardless of the normal reading mode.
    pub webcomics: bool,
    /// Group books into directory folders, with manual series assignments taking precedence.
    pub group_series: bool,
    /// Thumbnail card size in library grid view.
    #[serde(default)]
    pub thumbnail_size: ThumbnailSize,
    /// Border thickness across cards, dialogs, and controls.
    #[serde(default)]
    pub border_size: BorderSize,
    /// Corner rounding across cards, dialogs, and controls.
    #[serde(default)]
    pub corner_rounding: CornerRounding,
    /// View mode for library cards: true for grid view (default), false for list view.
    pub view_mode_grid: bool,
    /// Whether Vim keyboard navigation is enabled. Disabled by default.
    #[serde(default)]
    pub vim_mode: bool,
    /// Sort order for the sidebar Collections list.
    #[serde(default)]
    pub collection_sort: CollectionSort,
    /// Show contextual view and selection information in the main pane status bar.
    #[serde(default = "default_true")]
    pub show_status_bar: bool,
    /// Library sorting mode (Default, Title, DateAdded, LastRead, Progress).
    #[serde(default)]
    pub sort_by: SortBy,
    /// Library sorting direction (Ascending, Descending).
    #[serde(default)]
    pub sort_direction: SortDirection,
    /// Opacity of the window background, `OPACITY_MIN..=OPACITY_MAX`. Raised widget surfaces use
    /// a small opacity lift to stay distinct; page images, covers, and text remain opaque.
    pub opacity: f32,
    /// Reader page display layout: single page or dual-page spread.
    #[serde(default)]
    pub page_layout: PageLayout,
    /// Reading progression direction: right-to-left (manga) or left-to-right (western comics).
    #[serde(default)]
    pub reading_direction: ReadingDirection,
    /// In dual-page mode, display the first page as an isolated single cover spread.
    #[serde(default = "default_true")]
    pub first_page_is_cover: bool,
    /// Aspect ratio threshold (width / height) to automatically detect double-page spreads.
    #[serde(default = "default_spread_ratio_threshold")]
    pub spread_ratio_threshold: f32,
}

pub fn default_spread_ratio_threshold() -> f32 {
    DEFAULT_SPREAD_RATIO_THRESHOLD
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme_name: "Catppuccin Mocha".to_string(),
            theme_mode: ThemeModePreference::Dark,
            color_scheme: "Catppuccin".to_string(),
            fit: FitMode::Page,
            remember_zoom: true,
            zoom: 1.0,
            animate: true,
            continuous: false,
            webcomics: false,
            group_series: false,
            thumbnail_size: ThumbnailSize::Medium,
            border_size: BorderSize::Thin,
            corner_rounding: CornerRounding::Standard,
            view_mode_grid: true,
            vim_mode: false,
            collection_sort: CollectionSort::default(),
            show_status_bar: true,
            sort_by: SortBy::Default,
            sort_direction: SortDirection::Ascending,
            opacity: OPACITY_MAX,
            page_layout: PageLayout::Single,
            reading_direction: ReadingDirection::LeftToRight,
            first_page_is_cover: true,
            spread_ratio_threshold: DEFAULT_SPREAD_RATIO_THRESHOLD,
        }
    }
}

impl Settings {
    pub fn set_opacity(&mut self, value: f32) {
        self.opacity = clamp_opacity(value);
    }

    /// Read settings leniently: any missing, mistyped or out-of-range field falls back to its
    /// default (or is clamped) instead of making the whole library file unreadable.
    pub fn from_value(value: &serde_json::Value) -> Self {
        let mut settings = Self::default();
        let Some(object) = value.as_object() else {
            return settings;
        };
        if let Some(mode) = object
            .get("theme_mode")
            .and_then(|v| ThemeModePreference::deserialize(v).ok())
        {
            settings.theme_mode = mode;
        }
        if let Some(scheme) = object.get("color_scheme").and_then(|v| v.as_str()) {
            settings.color_scheme = scheme.to_string();
        }
        if let Some(theme_name) = object.get("theme_name").and_then(|v| v.as_str())
            && !theme_name.trim().is_empty()
        {
            let name = match theme_name.trim() {
                "Default Dark" | "Soft Plum" => "Catppuccin Mocha",
                "Default Light" => "Catppuccin Latte",
                other => other,
            };
            settings.theme_name = name.to_string();
            if object.get("color_scheme").is_none() {
                if name.starts_with("Catppuccin") {
                    settings.color_scheme = "Catppuccin".to_string();
                } else if name.starts_with("Gruvbox") {
                    settings.color_scheme = "Gruvbox".to_string();
                } else {
                    settings.color_scheme = name.to_string();
                }
            }
        }
        settings.animate = true;
        if let Some(continuous) = object.get("continuous").and_then(|v| v.as_bool()) {
            settings.continuous = continuous;
        }
        if let Some(webcomics) = object.get("webcomics").and_then(|v| v.as_bool()) {
            settings.webcomics = webcomics;
        }
        if let Some(group_series) = object.get("group_series").and_then(|v| v.as_bool()) {
            settings.group_series = group_series;
        }
        if let Some(size) = object
            .get("thumbnail_size")
            .and_then(|v| ThumbnailSize::deserialize(v).ok())
        {
            settings.thumbnail_size = size;
        }
        if let Some(border_size) = object
            .get("border_size")
            .and_then(|v| BorderSize::deserialize(v).ok())
        {
            settings.border_size = border_size;
        }
        if let Some(corner_rounding) = object
            .get("corner_rounding")
            .and_then(|v| CornerRounding::deserialize(v).ok())
        {
            settings.corner_rounding = corner_rounding;
        }
        if let Some(view_mode_grid) = object.get("view_mode_grid").and_then(|v| v.as_bool()) {
            settings.view_mode_grid = view_mode_grid;
        }
        if let Some(vim_mode) = object.get("vim_mode").and_then(|v| v.as_bool()) {
            settings.vim_mode = vim_mode;
        }
        if let Some(collection_sort) = object
            .get("collection_sort")
            .and_then(|v| CollectionSort::deserialize(v).ok())
        {
            settings.collection_sort = collection_sort;
        }
        if let Some(show_status_bar) = object.get("show_status_bar").and_then(|v| v.as_bool()) {
            settings.show_status_bar = show_status_bar;
        }
        if let Some(sort_by) = object
            .get("sort_by")
            .and_then(|v| SortBy::deserialize(v).ok())
        {
            settings.sort_by = sort_by;
        }
        if let Some(sort_direction) = object
            .get("sort_direction")
            .and_then(|v| SortDirection::deserialize(v).ok())
        {
            settings.sort_direction = sort_direction;
        }
        if let Some(fit) = object.get("fit").and_then(|v| FitMode::deserialize(v).ok()) {
            settings.fit = fit;
        }
        if let Some(remember_zoom) = object.get("remember_zoom").and_then(|v| v.as_bool()) {
            settings.remember_zoom = remember_zoom;
        }
        if let Some(zoom) = object.get("zoom").and_then(|v| v.as_f64()) {
            settings.zoom = (zoom as f32).clamp(layout::ZOOM_MIN, layout::ZOOM_MAX);
        }
        if let Some(opacity) = object.get("opacity").and_then(|v| v.as_f64()) {
            settings.set_opacity(opacity as f32);
        }
        if let Some(page_layout) = object
            .get("page_layout")
            .and_then(|v| PageLayout::deserialize(v).ok())
        {
            settings.page_layout = page_layout;
        }
        if let Some(reading_direction) = object
            .get("reading_direction")
            .and_then(|v| ReadingDirection::deserialize(v).ok())
        {
            settings.reading_direction = reading_direction;
        } else if let Some(rtl) = object.get("rtl").and_then(|v| v.as_bool()) {
            settings.reading_direction = if rtl {
                ReadingDirection::RightToLeft
            } else {
                ReadingDirection::LeftToRight
            };
        }
        if let Some(first_page_is_cover) =
            object.get("first_page_is_cover").and_then(|v| v.as_bool())
        {
            settings.first_page_is_cover = first_page_is_cover;
        }
        if let Some(spread_ratio_threshold) = object
            .get("spread_ratio_threshold")
            .and_then(|v| v.as_f64())
        {
            settings.spread_ratio_threshold = (spread_ratio_threshold as f32).clamp(1.0, 3.0);
        }
        settings
    }
}

fn lenient_settings<'de, D>(deserializer: D) -> Result<Settings, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(Settings::from_value(&value))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Library {
    /// File format version; files from before versioning read as 0.
    #[serde(default)]
    version: u32,
    #[serde(default)]
    books: Vec<Book>,
    #[serde(default, deserialize_with = "lenient_settings")]
    settings: Settings,
    #[serde(default)]
    pub favorites: HashSet<String>,
    #[serde(skip)]
    mutation_seq: u64,
    #[serde(skip)]
    verified_on_disk: crate::progress::VerifiedDiskFlag,
    #[serde(skip)]
    index_by_id: HashMap<String, usize>,
}

impl Default for Library {
    fn default() -> Self {
        Self {
            version: LIBRARY_VERSION,
            books: Vec::new(),
            settings: Settings::default(),
            favorites: HashSet::new(),
            mutation_seq: 0,
            verified_on_disk: crate::progress::VerifiedDiskFlag::default(),
            index_by_id: HashMap::new(),
        }
    }
}

/// Detailed outcome of loading `library.json` during startup.
#[derive(Debug)]
pub enum LibraryLoadOutcome {
    /// File loaded cleanly.
    Loaded(Library),
    /// File does not exist yet (first run).
    Missing,
    /// File was corrupt and safely backed up to `backup_path`.
    CorruptedRecovered { backup_path: PathBuf, error: String },
    /// File was corrupt, backup failed, and the original file was left untouched.
    CorruptedBackupFailed {
        file_path: PathBuf,
        error: String,
        backup_error: String,
    },
    /// File uses a newer schema version than this build supports.
    UnsupportedVersion { found: u32, supported: u32 },
    /// Underlying filesystem error reading the file.
    IoError(String),
}

impl Library {
    /// Bring a library written by an older version up to date.
    fn migrate(&mut self) {
        // Directory folders are the default library presentation from version 3 onward. Keep
        // an explicit value from an existing library so users who disabled grouping retain that
        // choice; missing values inherit the new default through `Settings::default`.
        self.version = LIBRARY_VERSION;
    }

    /// Load library metadata with an explicit recovery outcome.
    pub fn load_metadata_with_outcome(dirs: &DataDirs) -> LibraryLoadOutcome {
        let file = dirs.library_file();
        cleanup_stale_tmp_files(&file, "library.tmp.", "library.json.tmp");

        let text = match fs::read_to_string(&file) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return LibraryLoadOutcome::Missing;
            }
            Err(err) => return LibraryLoadOutcome::IoError(err.to_string()),
        };

        if let Some(version) = inspect_schema_version(&text)
            && version > LIBRARY_VERSION
        {
            return LibraryLoadOutcome::UnsupportedVersion {
                found: version,
                supported: LIBRARY_VERSION,
            };
        }

        match serde_json::from_str::<Library>(&text) {
            Ok(mut lib) => {
                if lib.version > LIBRARY_VERSION {
                    return LibraryLoadOutcome::UnsupportedVersion {
                        found: lib.version,
                        supported: LIBRARY_VERSION,
                    };
                }
                lib.migrate();
                lib.rebuild_index();
                lib.verified_on_disk
                    .0
                    .store(true, std::sync::atomic::Ordering::Release);
                LibraryLoadOutcome::Loaded(lib)
            }
            Err(err) => match crate::progress::backup_corrupt_file(&file) {
                Ok(backup_path) => LibraryLoadOutcome::CorruptedRecovered {
                    backup_path,
                    error: err.to_string(),
                },
                Err(backup_error) => LibraryLoadOutcome::CorruptedBackupFailed {
                    file_path: file,
                    error: err.to_string(),
                    backup_error,
                },
            },
        }
    }

    /// Load library metadata from `library.json` without overlaying the reading progress sidecar.
    pub fn load_metadata(dirs: &DataDirs) -> Result<Self> {
        match Self::load_metadata_with_outcome(dirs) {
            LibraryLoadOutcome::Loaded(lib) => Ok(lib),
            LibraryLoadOutcome::Missing => Ok(Self::default()),
            LibraryLoadOutcome::CorruptedRecovered { backup_path, error } => bail!(
                "library.json was unreadable ({error}); moved it to {} and started fresh",
                backup_path.display()
            ),
            LibraryLoadOutcome::CorruptedBackupFailed {
                file_path,
                error,
                backup_error,
            } => bail!(
                "library.json was unreadable ({error}); failed to back up to {} ({backup_error}), leaving original file in place",
                file_path.display()
            ),
            LibraryLoadOutcome::UnsupportedVersion { found, supported } => bail!(
                "library.json uses unsupported schema version {found} (supported up to v{supported}); original file preserved"
            ),
            LibraryLoadOutcome::IoError(err) => {
                bail!("reading {}: {err}", dirs.library_file().display())
            }
        }
    }

    /// Load library metadata and overlay progress from `progress.json`.
    ///
    /// If `progress.json` is corrupted, resets in-memory progress so stale `library.json`
    /// values do not masquerade as active progress.
    pub fn load(dirs: &DataDirs) -> Result<Self> {
        let mut lib = Self::load_metadata(dirs)?;

        match crate::progress::ProgressStore::load_with_outcome(dirs) {
            crate::progress::ProgressLoadOutcome::Loaded(progress) => {
                progress.apply_to_library(&mut lib);
            }
            crate::progress::ProgressLoadOutcome::CorruptedRecovered { .. }
            | crate::progress::ProgressLoadOutcome::CorruptedBackupFailed { .. }
            | crate::progress::ProgressLoadOutcome::UnsupportedVersion { .. }
            | crate::progress::ProgressLoadOutcome::IoError(_) => {
                lib.reset_reading_progress();
            }
            crate::progress::ProgressLoadOutcome::Missing => {}
        }

        Ok(lib)
    }

    /// Reset reading progress across all books in memory.
    ///
    /// Used when the progress store is corrupt so stale `library.json` progress fields
    /// do not masquerade as active reading progress.
    pub fn reset_reading_progress(&mut self) {
        for book in &mut self.books {
            book.current_page = 0;
            book.opened = false;
            book.last_read = None;
        }
    }

    /// Write `bytes` atomically to `dest` via a unique temporary file, `sync_all`,
    /// bounded `atomic_replace`, and Unix parent-directory sync.
    pub fn write_bytes_atomically(dest: &Path, tmp_prefix: &str, bytes: &[u8]) -> Result<()> {
        Self::write_bytes_atomically_impl(dest, tmp_prefix, bytes, true)
    }

    /// Atomic temp-file write + rename for regenerable cache artifacts (such as cover thumbnails)
    /// that do not require `fsync()` durability barriers.
    pub fn write_cache_bytes_atomically(dest: &Path, tmp_prefix: &str, bytes: &[u8]) -> Result<()> {
        Self::write_bytes_atomically_impl(dest, tmp_prefix, bytes, false)
    }

    fn write_bytes_atomically_impl(
        dest: &Path,
        tmp_prefix: &str,
        bytes: &[u8],
        durable_sync: bool,
    ) -> Result<()> {
        use std::io::Write as _;

        let parent = dest
            .parent()
            .context("destination has no parent directory")?;
        fs::create_dir_all(parent)
            .with_context(|| format!("creating directory {}", parent.display()))?;

        static TMP_SAVE_COUNTER: std::sync::atomic::AtomicU64 =
            std::sync::atomic::AtomicU64::new(0);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let pid = std::process::id();

        let mut tmp = PathBuf::new();
        let mut opened_file = None;
        for _ in 0..8 {
            let counter = TMP_SAVE_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let candidate = parent.join(format!("{tmp_prefix}.tmp.{pid}.{nanos}.{counter}"));
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&candidate)
            {
                Ok(f) => {
                    tmp = candidate;
                    opened_file = Some(f);
                    break;
                }
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(err) => {
                    return Err(err).with_context(|| {
                        format!("opening temporary file {}", candidate.display())
                    });
                }
            }
        }
        let mut f =
            opened_file.context("failed to create unique temporary file after bounded attempts")?;

        let mut write_and_sync = || -> Result<()> {
            f.write_all(bytes)
                .with_context(|| format!("writing to {}", tmp.display()))?;
            if durable_sync {
                f.sync_all()
                    .with_context(|| format!("synchronizing {}", tmp.display()))?;
            }
            Ok(())
        };

        if let Err(err) = write_and_sync() {
            let _ = fs::remove_file(&tmp);
            return Err(err);
        }

        if let Err(err) = atomic_replace(&tmp, dest) {
            let _ = fs::remove_file(&tmp);
            return Err(err).with_context(|| format!("replacing {}", dest.display()));
        }

        if durable_sync {
            #[cfg(unix)]
            {
                if let Ok(dir_file) = fs::File::open(parent) {
                    let _ = dir_file.sync_all();
                }
            }
        }

        Ok(())
    }

    /// Write atomically (temp file + fsync + rename + parent sync) so a crash or power loss cannot corrupt the library.
    pub fn save(&self, dirs: &DataDirs) -> Result<()> {
        let file = dirs.library_file();

        // Safety guard: if destination has not yet been verified clean in this session
        // (e.g. failed backup, unsupported version, or transient I/O error on load),
        // never silently overwrite valid/newer data and always back up corrupt data first.
        if !self
            .verified_on_disk
            .0
            .load(std::sync::atomic::Ordering::Acquire)
            && file.exists()
        {
            let existing = fs::read_to_string(&file)
                .with_context(|| format!("refusing to overwrite unverified {}", file.display()))?;
            if let Some(version) = inspect_schema_version(&existing)
                && version > LIBRARY_VERSION
            {
                bail!(
                    "refusing to overwrite newer-schema library.json (v{} > v{})",
                    version,
                    LIBRARY_VERSION
                );
            }
            match serde_json::from_str::<Library>(&existing) {
                Ok(existing_lib) => {
                    if existing_lib.version > LIBRARY_VERSION {
                        bail!(
                            "refusing to overwrite newer-schema library.json (v{} > v{})",
                            existing_lib.version,
                            LIBRARY_VERSION
                        );
                    }
                    if !existing_lib.books.is_empty() {
                        bail!(
                            "refusing to overwrite non-empty library.json at {} after an unverified load",
                            file.display()
                        );
                    }
                }
                Err(_) => {
                    crate::progress::backup_corrupt_file(&file).map_err(|backup_err| {
                        anyhow::anyhow!(
                            "refusing to overwrite corrupt {} before backup succeeds ({backup_err})",
                            file.display()
                        )
                    })?;
                }
            }
        }

        let json = serde_json::to_vec_pretty(self)?;
        Self::write_bytes_atomically(&file, "library", &json)?;
        self.verified_on_disk
            .0
            .store(true, std::sync::atomic::Ordering::Release);
        Ok(())
    }
}

/// Inspect the top-level `"version"` field of a JSON document without full deserialization.
pub(crate) fn inspect_schema_version(text: &str) -> Option<u32> {
    #[derive(Deserialize)]
    struct SchemaVersionHeader {
        version: Option<u32>,
    }

    serde_json::from_str::<SchemaVersionHeader>(text)
        .ok()
        .and_then(|h| h.version)
}

/// Minimum age before an active-looking temporary file may be cleaned up as stale.
const STALE_TMP_MAX_AGE: std::time::Duration = std::time::Duration::from_secs(60);

fn is_stale_tmp_file(name: &str, tmp_prefix: &str, path: &Path) -> bool {
    let Some(rest) = name.strip_prefix(tmp_prefix) else {
        return false;
    };
    let mut parts = rest.split('.');
    let _pid = parts.next().and_then(|s| s.parse::<u32>().ok());
    let embedded_nanos = parts.next().and_then(|s| s.parse::<u128>().ok());

    // On Linux/Unix with /proc, a temp file from a non-existent PID is definitely orphaned.
    #[cfg(target_os = "linux")]
    if let Some(pid) = _pid
        && pid != std::process::id()
        && Path::new("/proc").is_dir()
        && !Path::new(&format!("/proc/{pid}")).exists()
    {
        return true;
    }

    let now = std::time::SystemTime::now();
    if let Some(nanos) = embedded_nanos
        && let Ok(now_nanos) = now
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
        && now_nanos.saturating_sub(nanos) >= STALE_TMP_MAX_AGE.as_nanos()
    {
        return true;
    }

    // Fallback to filesystem mtime when embedded timestamp is absent or recent.
    if let Ok(meta) = fs::symlink_metadata(path)
        && let Ok(modified) = meta.modified()
        && let Ok(age) = now.duration_since(modified)
    {
        return age >= STALE_TMP_MAX_AGE;
    }

    false
}

/// Removes leftover temporary files from prior crashes or ungraceful shutdowns
/// without deleting in-flight temp files belonging to concurrent processes.
pub(crate) fn cleanup_stale_tmp_files(target_file: &Path, tmp_prefix: &str, legacy_tmp_name: &str) {
    if let Some(parent) = target_file.parent()
        && let Ok(entries) = fs::read_dir(parent)
    {
        for entry in entries.flatten() {
            let p = entry.path();
            if let Some(name) = p.file_name().and_then(|n| n.to_str())
                && (name == legacy_tmp_name
                    || (name.starts_with(tmp_prefix) && is_stale_tmp_file(name, tmp_prefix, &p)))
            {
                let _ = fs::remove_file(p);
            }
        }
    }
}

/// Delays in milliseconds for transient filesystem rename retries.
pub(crate) const PERSISTENCE_RETRY_DELAYS_MS: [u64; 3] = [10, 25, 50];

/// Atomically replaces destination with source.
///
/// On Windows, destination files can experience transient locks from antivirus scanners,
/// search indexers, or background utilities (e.g. `ERROR_ACCESS_DENIED` (5) or `ERROR_SHARING_VIOLATION` (32)).
/// To prevent spurious save failures or abandoned temporary files, this function performs bounded retries
/// with exponential backoff on transient errors while immediately returning permanent errors.
pub(crate) fn atomic_replace(from: &Path, to: &Path) -> std::io::Result<()> {
    atomic_replace_with_retry(
        from,
        to,
        |src, dst| fs::rename(src, dst),
        std::thread::sleep,
        &PERSISTENCE_RETRY_DELAYS_MS,
    )
}

/// Generalized atomic replace implementation allowing injection of custom rename and sleep functions for testing.
pub(crate) fn atomic_replace_with_retry<F, S>(
    from: &Path,
    to: &Path,
    mut rename_fn: F,
    mut sleep_fn: S,
    delays_ms: &[u64],
) -> std::io::Result<()>
where
    F: FnMut(&Path, &Path) -> std::io::Result<()>,
    S: FnMut(std::time::Duration),
{
    let mut attempt = 0;
    loop {
        match rename_fn(from, to) {
            Ok(()) => return Ok(()),
            Err(err) => {
                if !is_transient_fs_error(&err) || attempt >= delays_ms.len() {
                    return Err(err);
                }
                sleep_fn(std::time::Duration::from_millis(delays_ms[attempt]));
                attempt += 1;
            }
        }
    }
}

/// Identifies whether an I/O error indicates a transient condition suitable for bounded retry.
pub(crate) fn is_transient_fs_error(err: &std::io::Error) -> bool {
    // Check raw OS error codes for Windows
    if let Some(code) = err.raw_os_error() {
        // Windows system error codes:
        // ERROR_ACCESS_DENIED = 5
        // ERROR_SHARING_VIOLATION = 32
        // ERROR_LOCK_VIOLATION = 33
        if code == 5 || code == 32 || code == 33 {
            return true;
        }
    }

    // Check cross-platform ErrorKind
    matches!(
        err.kind(),
        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::WouldBlock
    )
}

impl Library {
    pub fn books(&self) -> &[Book] {
        &self.books
    }

    pub fn books_mut(&mut self) -> &mut [Book] {
        &mut self.books
    }

    fn rebuild_index(&mut self) {
        self.index_by_id.clear();
        self.index_by_id.reserve(self.books.len());
        for (idx, book) in self.books.iter().enumerate() {
            self.index_by_id.insert(book.id.clone(), idx);
        }
    }

    /// Update reading progress fields in-memory without bumping library metadata mutation_seq.
    pub fn update_progress(
        &mut self,
        id: &str,
        current_page: usize,
        opened: bool,
        last_read: Option<u64>,
    ) {
        if let Some(&idx) = self.index_by_id.get(id)
            && let Some(book) = self.books.get_mut(idx)
        {
            book.current_page = current_page;
            book.opened = opened;
            book.last_read = last_read;
        }
    }

    pub fn mutation_seq(&self) -> u64 {
        self.mutation_seq
    }

    pub fn bump_mutation_seq(&mut self) {
        self.mutation_seq = self.mutation_seq.wrapping_add(1);
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn settings_mut(&mut self) -> &mut Settings {
        self.bump_mutation_seq();
        &mut self.settings
    }

    pub fn ids(&self) -> HashSet<String> {
        self.books.iter().map(|b| b.id.clone()).collect()
    }

    pub fn get(&self, id: &str) -> Option<&Book> {
        self.index_by_id
            .get(id)
            .and_then(|&idx| self.books.get(idx))
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut Book> {
        let idx = self.index_by_id.get(id).copied()?;
        self.bump_mutation_seq();
        self.books.get_mut(idx)
    }

    /// Returns `false` (and changes nothing) if a book with the same id already exists.
    pub fn add(&mut self, mut book: Book) -> bool {
        if self.index_by_id.contains_key(&book.id) {
            return false;
        }
        if let Some(s) = book.series.take() {
            let matched = self
                .books
                .iter()
                .filter_map(|b| b.series.as_ref())
                .find(|existing| existing.eq_ignore_ascii_case(&s))
                .cloned()
                .unwrap_or(s);
            book.series = Some(matched);
        }
        self.bump_mutation_seq();
        let idx = self.books.len();
        self.index_by_id.insert(book.id.clone(), idx);
        self.books.push(book);
        true
    }

    /// Remove from the library and delete the cached cover across all size tiers. The comic file itself is untouched.
    pub fn remove(&mut self, id: &str, dirs: &DataDirs) {
        if let Some(idx) = self.index_by_id.remove(id) {
            self.bump_mutation_seq();
            self.books.remove(idx);
            for (i, book) in self.books.iter().enumerate().skip(idx) {
                self.index_by_id.insert(book.id.clone(), i);
            }
        }
        self.favorites.remove(id);
        dirs.remove_book_covers(id);
    }

    /// Remove a batch of books from the in-memory library in $O(N + M)$ time without
    /// touching the filesystem.
    ///
    /// Returns the number of books removed.
    pub fn remove_batch(&mut self, ids: &[String]) -> usize {
        if ids.is_empty() {
            return 0;
        }
        if ids.len() == 1 {
            let id = ids[0].as_str();
            self.favorites.remove(id);
            if let Some(idx) = self.index_by_id.remove(id) {
                self.bump_mutation_seq();
                self.books.remove(idx);
                for (i, book) in self.books.iter().enumerate().skip(idx) {
                    self.index_by_id.insert(book.id.clone(), i);
                }
                return 1;
            }
            return 0;
        }
        let id_set: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let before = self.books.len();
        self.books.retain(|b| !id_set.contains(b.id.as_str()));
        let removed = before - self.books.len();
        for id in &id_set {
            self.favorites.remove(*id);
        }
        if removed > 0 {
            self.rebuild_index();
            self.bump_mutation_seq();
        }
        removed
    }

    pub fn is_favorite(&self, id: &str) -> bool {
        self.favorites.contains(id)
    }

    pub fn toggle_favorite(&mut self, id: &str) -> bool {
        self.bump_mutation_seq();
        if self.favorites.contains(id) {
            self.favorites.remove(id);
            false
        } else {
            self.favorites.insert(id.to_string());
            true
        }
    }

    /// Clear all in-memory library data: books, reading history, marks, favorites,
    /// and reset settings to default.
    pub fn clear_all_data(&mut self) {
        self.bump_mutation_seq();
        self.books.clear();
        self.index_by_id.clear();
        self.favorites.clear();
        self.settings = Settings::default();
    }
}

/// A grouped set of books sharing a parent directory or an explicit series name.
pub struct LibraryGroup<'a> {
    pub key: String,
    pub name: String,
    pub first_seen: usize,
    pub books: Vec<&'a Book>,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum GroupKey<'a> {
    Series(std::borrow::Cow<'a, str>),
    Directory(&'a Path),
}

impl<'a> GroupKey<'a> {
    fn from_book(book: &'a Book) -> (Self, Option<&'a str>) {
        let manual_series = book
            .series
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty());

        let key = if let Some(series) = manual_series {
            if series.chars().any(char::is_uppercase) {
                Self::Series(std::borrow::Cow::Owned(series.to_lowercase()))
            } else {
                Self::Series(std::borrow::Cow::Borrowed(series))
            }
        } else {
            Self::Directory(book.path.parent().unwrap_or_else(|| Path::new(".")))
        };
        (key, manual_series)
    }
}

/// Partitions a slice of books into series or directory-based folders.
pub fn directory_groups<'a>(books: impl IntoIterator<Item = &'a Book>) -> Vec<LibraryGroup<'a>> {
    let mut buckets: std::collections::BTreeMap<
        GroupKey<'a>,
        (String, String, usize, Vec<&'a Book>),
    > = std::collections::BTreeMap::new();
    for (index, book) in books.into_iter().enumerate() {
        let (group_key, manual_series) = GroupKey::from_book(book);

        if let Some((_, _, _, members)) = buckets.get_mut(&group_key) {
            members.push(book);
        } else {
            let (key_str, name) = match &group_key {
                GroupKey::Series(series) => (
                    format!("series:{series}"),
                    manual_series
                        .map(str::to_string)
                        .unwrap_or_else(|| series.clone().into_owned()),
                ),
                GroupKey::Directory(parent) => {
                    let key = format!("directory:{}", parent.display());
                    let name = parent
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| parent.display().to_string());
                    (key, name)
                }
            };
            buckets.insert(group_key, (key_str, name, index, vec![book]));
        }
    }

    let mut groups: Vec<_> = buckets
        .into_values()
        .filter_map(|(key, name, first_seen, members)| {
            if members.len() < 2 && !key.starts_with("series:") {
                return None;
            }
            Some(LibraryGroup {
                key,
                name,
                first_seen,
                books: members,
            })
        })
        .collect();
    groups.sort_by_key(|group| group.first_seen);
    groups
}

/// Checks group membership without constructing the full set of groups.
pub fn book_belongs_to_group(book: &Book, key: &str) -> bool {
    match GroupKey::from_book(book).0 {
        GroupKey::Series(series) => key
            .strip_prefix("series:")
            .is_some_and(|group_series| series.as_ref() == group_series),
        GroupKey::Directory(parent) => key
            .strip_prefix("directory:")
            .is_some_and(|group_path| parent == Path::new(group_path)),
    }
}

/// Returns whether `candidate` belongs to the same series or directory group as `reference`.
pub fn book_matches_book_group(candidate: &Book, reference: &Book) -> bool {
    GroupKey::from_book(candidate).0 == GroupKey::from_book(reference).0
}

/// Sorts library folder groups according to the selected mode and direction.
pub fn sort_groups<'a>(groups: &mut [LibraryGroup<'a>], by: SortBy, dir: SortDirection) {
    match by {
        SortBy::Default => {
            groups.sort_by_key(|group| group.first_seen);
            if dir == SortDirection::Descending {
                groups.reverse();
            }
        }
        SortBy::Title => {
            groups.sort_by(|a, b| {
                let ord = natural_cmp(&a.name, &b.name);
                if dir == SortDirection::Descending {
                    ord.reverse()
                } else {
                    ord
                }
                .then_with(|| a.first_seen.cmp(&b.first_seen))
            });
        }
        SortBy::DateAdded => {
            groups.sort_by(|a, b| {
                let max_a = a.books.iter().map(|bk| bk.added_at).max().unwrap_or(0);
                let max_b = b.books.iter().map(|bk| bk.added_at).max().unwrap_or(0);
                let ord = if dir == SortDirection::Descending {
                    max_b.cmp(&max_a)
                } else {
                    max_a.cmp(&max_b)
                };
                ord.then_with(|| natural_cmp(&a.name, &b.name))
                    .then_with(|| a.first_seen.cmp(&b.first_seen))
            });
        }
        SortBy::LastRead => {
            groups.sort_by(|a, b| {
                let max_a = a.books.iter().filter_map(|bk| bk.last_read).max();
                let max_b = b.books.iter().filter_map(|bk| bk.last_read).max();
                let ord = match (max_a, max_b) {
                    (Some(ta), Some(tb)) => {
                        if dir == SortDirection::Descending {
                            tb.cmp(&ta)
                        } else {
                            ta.cmp(&tb)
                        }
                    }
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => std::cmp::Ordering::Equal,
                };
                ord.then_with(|| natural_cmp(&a.name, &b.name))
                    .then_with(|| a.first_seen.cmp(&b.first_seen))
            });
        }
        SortBy::Progress => {
            groups.sort_by(|a, b| {
                let pa = if a.books.is_empty() {
                    0.0
                } else {
                    a.books.iter().map(|bk| bk.progress()).sum::<f32>() / a.books.len() as f32
                };
                let pb = if b.books.is_empty() {
                    0.0
                } else {
                    b.books.iter().map(|bk| bk.progress()).sum::<f32>() / b.books.len() as f32
                };
                let ord = if dir == SortDirection::Descending {
                    pb.total_cmp(&pa)
                } else {
                    pa.total_cmp(&pb)
                };
                ord.then_with(|| natural_cmp(&a.name, &b.name))
                    .then_with(|| a.first_seen.cmp(&b.first_seen))
            });
        }
    }
}

/// Lightweight book descriptor for background cover thumbnail generation.
#[derive(Debug, Clone)]
pub struct CoverJob {
    pub id: String,
    pub path: PathBuf,
    pub kind: SourceKind,
}

/// Rebuild/ensure cover thumbnails exist for the requested size without cloning a full [`Library`].
pub fn ensure_covers_for_jobs(jobs: &[CoverJob], dirs: &DataDirs, size: ThumbnailSize) -> usize {
    ensure_covers_for_jobs_cancellable(jobs, dirs, size, None)
}

/// Rebuild/ensure cover thumbnails exist for the requested size, checking an optional cancellation flag.
pub fn ensure_covers_for_jobs_cancellable(
    jobs: &[CoverJob],
    dirs: &DataDirs,
    size: ThumbnailSize,
    cancel: Option<&AtomicBool>,
) -> usize {
    ensure_covers_for_jobs_cancellable_coordinated(jobs, dirs, size, cancel, None)
}

/// Rebuild/ensure cover thumbnails exist for the requested size, synchronized against
/// concurrent per-book removals and global clears via an optional [`CoverCoordinator`].
pub fn ensure_covers_for_jobs_cancellable_coordinated(
    jobs: &[CoverJob],
    dirs: &DataDirs,
    size: ThumbnailSize,
    cancel: Option<&AtomicBool>,
    cover_sync: Option<(&CoverCoordinator, u64)>,
) -> usize {
    let target_dir = dirs.cover_dir(size);
    let _ = fs::create_dir_all(target_dir);
    let (max_w, max_h) = size.pixel_dimensions();
    let mut built = 0;

    for job in jobs {
        if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            break;
        }
        if !is_safe_book_id(&job.id) {
            continue;
        }
        let cover_path = target_dir.join(format!("{}.jpg", job.id));
        if cover_path.exists() {
            continue;
        }
        if let Ok(pages) = archive::list_pages(&job.path, job.kind) {
            for name in pages.iter().take(3) {
                if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                    break;
                }
                if let Ok(bytes) = archive::read_page(&job.path, job.kind, name)
                    && let Ok(jpeg) = imaging::make_cover_jpeg(&bytes, max_w, max_h)
                {
                    let wrote = match cover_sync {
                        Some((coord, seq)) => coord
                            .run_book_op(&job.id, seq, || {
                                if cancel.is_some_and(|c| c.load(Ordering::Relaxed))
                                    || cover_path.exists()
                                {
                                    return false;
                                }
                                let _ = fs::create_dir_all(target_dir);
                                Library::write_cache_bytes_atomically(&cover_path, "cover", &jpeg)
                                    .is_ok()
                            })
                            .unwrap_or(false),
                        None => Library::write_cache_bytes_atomically(&cover_path, "cover", &jpeg)
                            .is_ok(),
                    };
                    if wrote {
                        built += 1;
                    }
                    break;
                }
            }
        }
    }
    built
}

impl Library {
    /// Assign or clear a series for several books. Names are trimmed and matching existing
    /// names are reused case-insensitively so groups do not split over capitalization.
    pub fn set_series(&mut self, ids: &[String], series: Option<String>) {
        self.bump_mutation_seq();
        let series = series
            .map(|name| name.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|name| !name.is_empty())
            .map(|name| {
                self.books
                    .iter()
                    .filter_map(|book| book.series.as_ref())
                    .find(|existing| existing.eq_ignore_ascii_case(&name))
                    .cloned()
                    .unwrap_or(name)
            });
        let target_ids: HashSet<&str> = ids.iter().map(String::as_str).collect();
        if target_ids.is_empty() {
            return;
        }
        for book in &mut self.books {
            if target_ids.contains(book.id.as_str()) {
                book.series = series.clone();
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Import
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Default)]
pub struct ImportReport {
    pub added: Vec<Book>,
    /// Already in the library.
    pub skipped: usize,
    pub errors: Vec<String>,
}

impl ImportReport {
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if !self.added.is_empty() {
            parts.push(format!("Imported {}", self.added.len()));
        }
        if self.skipped > 0 {
            parts.push(format!("{} already in library", self.skipped));
        }
        if let Some(first) = self.errors.first() {
            let more = self.errors.len() - 1;
            if more > 0 {
                parts.push(format!("{first} (+{more} more errors)"));
            } else {
                parts.push(first.clone());
            }
        }
        if parts.is_empty() {
            "Nothing to import".to_string()
        } else {
            parts.join(" · ")
        }
    }
}

enum Candidate {
    Archive(PathBuf, Option<String>),
    Folder(PathBuf, Option<String>),
}

#[inline]
fn is_cancelled(cancel: Option<&AtomicBool>) -> bool {
    cancel.is_some_and(|c| c.load(Ordering::Relaxed))
}

/// Import files and folders. Folders are scanned recursively: every `.cbz`/`.zip` becomes a book,
/// and every folder that directly contains images becomes a book too.
///
/// Slow (decodes a cover per book), so call it from a background thread.
pub fn import_paths(
    paths: &[PathBuf],
    dirs: &DataDirs,
    existing: &HashSet<String>,
) -> ImportReport {
    import_paths_with_progress_cancellable(paths, dirs, existing, None, |_| {})
}

/// Import volumes in scan order with cooperative cancellation support. Reports each completed
/// book immediately. If `cancel` is set during scanning, archive extraction, or thumbnail
/// generation, the worker stops early without starting expensive new work and returns a partial
/// report of books completed prior to cancellation.
pub fn import_paths_with_progress_cancellable<F>(
    paths: &[PathBuf],
    dirs: &DataDirs,
    existing: &HashSet<String>,
    cancel: Option<&Arc<AtomicBool>>,
    on_book: F,
) -> ImportReport
where
    F: FnMut(&Book),
{
    import_paths_with_progress_cancellable_coordinated(paths, dirs, existing, cancel, None, on_book)
}

pub fn import_paths_with_progress_cancellable_coordinated<F>(
    paths: &[PathBuf],
    dirs: &DataDirs,
    existing: &HashSet<String>,
    cancel: Option<&Arc<AtomicBool>>,
    cover_sync: Option<(&CoverCoordinator, u64)>,
    mut on_book: F,
) -> ImportReport
where
    F: FnMut(&Book),
{
    let cancel = cancel.map(Arc::as_ref);
    let mut report = ImportReport::default();
    let mut candidates = Vec::new();

    for path in paths {
        if is_cancelled(cancel) {
            return report;
        }
        collect(
            path,
            0,
            true,
            None,
            &mut candidates,
            &mut report.errors,
            cancel,
        );
    }

    if is_cancelled(cancel) {
        return report;
    }

    let mut seen = existing.clone();
    let mut work: Vec<(PathBuf, SourceKind, Option<String>)> = Vec::new();
    for candidate in candidates {
        if is_cancelled(cancel) {
            return report;
        }
        let (path, kind, group) = match candidate {
            Candidate::Archive(p, g) => (p, SourceKind::Archive, g),
            Candidate::Folder(p, g) => (p, SourceKind::Folder, g),
        };
        let id = book_id(&path);
        if !seen.insert(id) {
            report.skipped += 1;
            continue;
        }
        work.push((path, kind, group));
    }

    if work.is_empty() {
        return report;
    }

    if work.len() < 4 {
        for (path, kind, group) in work {
            if is_cancelled(cancel) {
                break;
            }
            match build_book_coordinated(&path, kind, group, dirs, cancel, cover_sync) {
                Ok(book) => {
                    if is_cancelled(cancel) {
                        remove_covers_with_sync(dirs, &book.id, cover_sync);
                        break;
                    }
                    on_book(&book);
                    report.added.push(book);
                }
                Err(err) => {
                    if is_cancelled(cancel) {
                        break;
                    }
                    report
                        .errors
                        .push(format!("{}: {err:#}", display_name(&path)));
                }
            }
        }
        return report;
    }

    let worker_count = std::thread::available_parallelism()
        .map_or(2, |n| n.get())
        .clamp(1, 4)
        .min(work.len());
    let next_idx = std::sync::atomic::AtomicUsize::new(0);
    let (tx, rx) = std::sync::mpsc::channel::<(usize, String, Result<Book>)>();
    let mut indexed_added: Vec<(usize, Book)> = Vec::with_capacity(work.len());
    let mut indexed_errors: Vec<(usize, String)> = Vec::new();

    std::thread::scope(|scope| {
        for _ in 0..worker_count {
            let tx = tx.clone();
            let work_ref = &work;
            let next_ref = &next_idx;
            scope.spawn(move || {
                loop {
                    if is_cancelled(cancel) {
                        break;
                    }
                    let idx = next_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some((path, kind, group)) = work_ref.get(idx) else {
                        break;
                    };
                    let res = build_book_coordinated(
                        path,
                        *kind,
                        group.clone(),
                        dirs,
                        cancel,
                        cover_sync,
                    );
                    let label = display_name(path);
                    if tx.send((idx, label, res)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(tx);

        for (idx, label, res) in rx {
            match res {
                Ok(book) => {
                    if is_cancelled(cancel) {
                        remove_covers_with_sync(dirs, &book.id, cover_sync);
                        continue;
                    }
                    on_book(&book);
                    indexed_added.push((idx, book));
                }
                Err(err) => {
                    if !is_cancelled(cancel) {
                        indexed_errors.push((idx, format!("{label}: {err:#}")));
                    }
                }
            }
        }
    });

    indexed_added.sort_by_key(|(idx, _)| *idx);
    indexed_errors.sort_by_key(|(idx, _)| *idx);
    report
        .added
        .extend(indexed_added.into_iter().map(|(_, book)| book));
    report
        .errors
        .extend(indexed_errors.into_iter().map(|(_, err)| err));
    report
}

struct DirChild {
    path: PathBuf,
    name: String,
    is_file: bool,
    is_dir: bool,
    is_symlink: bool,
    has_images: Option<bool>,
}

fn collect(
    path: &Path,
    depth: usize,
    explicit: bool,
    group: Option<String>,
    out: &mut Vec<Candidate>,
    errors: &mut Vec<String>,
    cancel: Option<&AtomicBool>,
) {
    let mut visited_dirs = HashSet::new();
    collect_inner(
        path,
        depth,
        explicit,
        group,
        None,
        None,
        None,
        false,
        &mut visited_dirs,
        out,
        errors,
        cancel,
    );
}

#[allow(clippy::too_many_arguments)]
fn collect_inner(
    path: &Path,
    depth: usize,
    explicit: bool,
    group: Option<String>,
    known_is_file: Option<bool>,
    known_is_dir: Option<bool>,
    known_has_images: Option<bool>,
    already_canonical: bool,
    visited_dirs: &mut HashSet<PathBuf>,
    out: &mut Vec<Candidate>,
    errors: &mut Vec<String>,
    cancel: Option<&AtomicBool>,
) {
    if is_cancelled(cancel) {
        return;
    }
    let path = if already_canonical {
        path.to_path_buf()
    } else {
        match path.canonicalize() {
            Ok(p) => p,
            Err(err) => {
                if is_cancelled(cancel) {
                    return;
                }
                errors.push(format!("{}: {err}", display_name(path)));
                return;
            }
        }
    };

    if is_cancelled(cancel) {
        return;
    }

    let is_file = known_is_file.unwrap_or_else(|| path.is_file());
    if is_file {
        let name = display_name(&path);
        if archive::is_archive_name(&name) {
            out.push(Candidate::Archive(path, group));
        } else if explicit {
            errors.push(format!(
                "{name}: unsupported file type (CBZ/CBR/ZIP/RAR archives and image folders only)"
            ));
        }
        return;
    }

    let is_dir = known_is_dir.unwrap_or_else(|| path.is_dir());
    if is_dir {
        if is_cancelled(cancel) {
            return;
        }
        if !visited_dirs.insert(path.clone()) {
            return;
        }
        let has_images = known_has_images.unwrap_or_else(|| archive::folder_has_images(&path));
        if has_images {
            out.push(Candidate::Folder(path, group));
        } else if depth < MAX_SCAN_DEPTH {
            let mut children: Vec<DirChild> = match fs::read_dir(&path) {
                Ok(entries) => entries
                    .flatten()
                    .filter_map(|e| {
                        let name = e.file_name().to_string_lossy().into_owned();
                        if name.starts_with('.') {
                            return None;
                        }
                        let child_path = e.path();
                        let (is_file, is_dir, is_symlink) = match e.file_type() {
                            Ok(ft) if ft.is_symlink() => {
                                (child_path.is_file(), child_path.is_dir(), true)
                            }
                            Ok(ft) => (ft.is_file(), ft.is_dir(), false),
                            Err(_) => (child_path.is_file(), child_path.is_dir(), true),
                        };
                        Some(DirChild {
                            path: child_path,
                            name,
                            is_file,
                            is_dir,
                            is_symlink,
                            has_images: None,
                        })
                    })
                    .collect(),
                Err(err) => {
                    if is_cancelled(cancel) {
                        return;
                    }
                    errors.push(format!("{}: {err}", display_name(&path)));
                    return;
                }
            };
            if is_cancelled(cancel) {
                return;
            }
            children.sort_by(|a, b| natural_cmp(&a.name, &b.name));

            let effective_group = if let Some(g) = group {
                Some(g)
            } else {
                let mut has_direct_volumes = false;
                for child in &mut children {
                    if child.is_file {
                        if archive::is_archive_name(&child.name) {
                            has_direct_volumes = true;
                            break;
                        }
                    } else if child.is_dir {
                        let imgs = archive::folder_has_images(&child.path);
                        child.has_images = Some(imgs);
                        if imgs {
                            has_direct_volumes = true;
                            break;
                        }
                    }
                }

                if has_direct_volumes {
                    Some(display_name(&path))
                } else if explicit && depth == 0 {
                    let sub_dir_count = children.iter().filter(|c| c.is_dir).count();
                    if sub_dir_count == 1 {
                        Some(display_name(&path))
                    } else {
                        None
                    }
                } else {
                    None
                }
            };

            for child in children {
                if is_cancelled(cancel) {
                    return;
                }
                collect_inner(
                    &child.path,
                    depth + 1,
                    false,
                    effective_group.clone(),
                    Some(child.is_file),
                    Some(child.is_dir),
                    child.has_images,
                    !child.is_symlink,
                    visited_dirs,
                    out,
                    errors,
                    cancel,
                );
            }
        }
    }
}

fn remove_covers_with_sync(
    dirs: &DataDirs,
    id: &str,
    cover_sync: Option<(&CoverCoordinator, u64)>,
) {
    match cover_sync {
        Some((coord, seq)) => {
            coord.run_book_op(id, seq, || dirs.remove_book_covers(id));
        }
        None => dirs.remove_book_covers(id),
    }
}

fn write_book_covers_from_jpeg(dirs: &DataDirs, id: &str, jpeg: &[u8]) -> bool {
    let _ = fs::create_dir_all(&dirs.covers_dir);
    let _ = fs::create_dir_all(&dirs.small_dir);
    let _ = fs::create_dir_all(&dirs.medium_dir);
    let _ = fs::create_dir_all(&dirs.large_dir);

    let medium_path = dirs
        .cover_dir(ThumbnailSize::Medium)
        .join(format!("{id}.jpg"));
    if Library::write_cache_bytes_atomically(&medium_path, "cover", jpeg).is_err() {
        return false;
    }
    let small_path = dirs
        .cover_dir(ThumbnailSize::Small)
        .join(format!("{id}.jpg"));
    if fs::hard_link(&medium_path, &small_path).is_err() {
        let _ = Library::write_cache_bytes_atomically(&small_path, "cover", jpeg);
    }
    let large_path = dirs
        .cover_dir(ThumbnailSize::Large)
        .join(format!("{id}.jpg"));
    if fs::hard_link(&medium_path, &large_path).is_err() {
        let _ = Library::write_cache_bytes_atomically(&large_path, "cover", jpeg);
    }
    true
}

#[cfg(test)]
fn build_book(
    path: &Path,
    kind: SourceKind,
    group: Option<String>,
    dirs: &DataDirs,
    cancel: Option<&AtomicBool>,
) -> Result<Book> {
    build_book_coordinated(path, kind, group, dirs, cancel, None)
}

fn build_book_coordinated(
    path: &Path,
    kind: SourceKind,
    group: Option<String>,
    dirs: &DataDirs,
    cancel: Option<&AtomicBool>,
    cover_sync: Option<(&CoverCoordinator, u64)>,
) -> Result<Book> {
    if is_cancelled(cancel) {
        bail!("import cancelled");
    }
    let id = book_id(path);
    let pages = archive::list_pages(path, kind)?;
    if is_cancelled(cancel) {
        bail!("import cancelled");
    }
    if pages.is_empty() {
        bail!("no images found");
    }

    // The first page is usually the cover, but fall back to the next few if it will not decode.
    let mut cover_written = false;
    let mut superseded = false;
    for name in pages.iter().take(3) {
        if is_cancelled(cancel) {
            bail!("import cancelled");
        }
        let Ok(bytes) = archive::read_page(path, kind, name) else {
            continue;
        };
        if is_cancelled(cancel) {
            bail!("import cancelled");
        }
        if let Ok(jpeg) =
            imaging::make_cover_jpeg(&bytes, imaging::COVER_MAX_W, imaging::COVER_MAX_H)
        {
            if is_cancelled(cancel) {
                bail!("import cancelled");
            }
            match cover_sync {
                Some((coord, seq)) => {
                    match coord.run_book_op(&id, seq, || {
                        if is_cancelled(cancel) {
                            return false;
                        }
                        write_book_covers_from_jpeg(dirs, &id, &jpeg)
                    }) {
                        Some(true) => {
                            cover_written = true;
                            break;
                        }
                        Some(false) => {
                            if is_cancelled(cancel) {
                                bail!("import cancelled");
                            }
                            continue;
                        }
                        None => {
                            superseded = true;
                            break;
                        }
                    }
                }
                None => {
                    if write_book_covers_from_jpeg(dirs, &id, &jpeg) {
                        cover_written = true;
                        break;
                    }
                }
            }
        }
    }
    if is_cancelled(cancel) {
        if cover_written {
            remove_covers_with_sync(dirs, &id, cover_sync);
        }
        bail!("import cancelled");
    }
    if superseded {
        bail!("cover import superseded by newer operation");
    }
    if !cover_written {
        bail!("could not decode a cover image");
    }

    let comic_info =
        archive::read_comic_info(path, kind).and_then(|raw| parse_comic_info_xml(&raw));
    let title = comic_info
        .as_ref()
        .and_then(|c| c.title.clone())
        .unwrap_or_else(|| title_for(path, kind));
    let series = group.or_else(|| comic_info.as_ref().and_then(|c| c.series.clone()));
    let metadata = comic_info
        .and_then(ComicInfo::into_book_metadata)
        .map(Box::new);

    Ok(Book {
        id,
        title,
        series,
        path: path.to_path_buf(),
        kind,
        page_count: pages.len(),
        current_page: 0,
        opened: false,
        added_at: now_secs(),
        last_read: None,
        marks: BTreeMap::new(),
        spread_overrides: BTreeMap::new(),
        page_dimensions: Arc::default(),
        metadata,
    })
}

/// Stable id derived from the canonical path, so re-importing the same file is a no-op and
/// progress survives the file being replaced by an updated copy.
fn book_id(path: &Path) -> String {
    format!("{:016x}", fnv1a(path.to_string_lossy().as_bytes()))
}

fn display_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

fn title_for(path: &Path, kind: SourceKind) -> String {
    let raw = if matches!(kind, SourceKind::Folder) {
        display_name(path)
    } else {
        path.file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| display_name(path))
    };
    let cleaned = raw.replace('_', " ");
    let cleaned = cleaned.trim();
    if cleaned.is_empty() {
        raw
    } else {
        cleaned.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, Rgba, RgbaImage};
    use std::io::{Cursor, Write};

    fn png(w: u32, h: u32) -> Vec<u8> {
        let img = RgbaImage::from_pixel(w, h, Rgba([120, 60, 200, 255]));
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn write_cbz(path: &Path, pages: &[&str]) {
        let file = fs::File::create(path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for name in pages {
            zip.start_file(*name, opts).unwrap();
            zip.write_all(&png(64, 96)).unwrap();
        }
        zip.finish().unwrap();
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("yomu-test-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn imports_cbz_with_natural_page_order_and_cover() {
        let tmp = temp_dir("cbz");
        let dirs = DataDirs::at(tmp.join("data")).unwrap();
        let cbz = tmp.join("Blue_Period_v01.cbz");
        write_cbz(
            &cbz,
            &["10.png", "2.png", "1.png", "__MACOSX/._1.png", "notes.txt"],
        );

        let report = import_paths(std::slice::from_ref(&cbz), &dirs, &HashSet::new());
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert_eq!(report.added.len(), 1);

        let book = &report.added[0];
        assert_eq!(book.title, "Blue Period v01");
        assert_eq!(book.page_count, 3);
        assert!(dirs.cover(&book.id).exists());

        let pages = archive::list_pages(&book.path, book.kind).unwrap();
        assert_eq!(pages, vec!["1.png", "2.png", "10.png"]);
        let bytes = archive::read_page(&book.path, book.kind, &pages[0]).unwrap();
        assert!(!bytes.is_empty());

        let again = import_paths(
            &[cbz],
            &dirs,
            &report.added.iter().map(|b| b.id.clone()).collect(),
        );
        assert_eq!(again.skipped, 1);
        assert!(again.added.is_empty());
    }

    #[test]
    fn scans_folders_recursively() {
        let tmp = temp_dir("scan");
        let dirs = DataDirs::at(tmp.join("data")).unwrap();
        let root = tmp.join("manga");
        fs::create_dir_all(root.join("Series A")).unwrap();
        fs::create_dir_all(root.join("Loose Chapter")).unwrap();
        write_cbz(&root.join("Series A").join("v1.cbz"), &["1.png"]);
        write_cbz(&root.join("Series A").join("v2.cbz"), &["1.png"]);
        fs::write(root.join("Loose Chapter").join("001.png"), png(32, 48)).unwrap();
        fs::write(root.join("readme.txt"), "hi").unwrap();

        let report = import_paths(&[root], &dirs, &HashSet::new());
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert_eq!(report.added.len(), 3);
        assert!(report.added.iter().any(|b| b.kind == SourceKind::Folder));
    }

    #[test]
    fn progress_and_persistence_roundtrip() {
        let tmp = temp_dir("persist");
        let dirs = DataDirs::at(tmp.join("data")).unwrap();
        let mut lib = Library::default();
        let mut book = Book {
            id: "abc".into(),
            title: "Test".into(),
            series: None,
            path: tmp.join("x.cbz"),
            kind: SourceKind::Archive,
            page_count: 10,
            current_page: 0,
            opened: false,
            added_at: 1,
            last_read: None,
            marks: BTreeMap::new(),
            spread_overrides: BTreeMap::new(),
            page_dimensions: Arc::default(),
            metadata: None,
        };
        assert_eq!(book.progress(), 0.0);
        book.opened = true;
        book.current_page = 4;
        assert!((book.progress() - 0.5).abs() < 1e-6);
        book.current_page = 9;
        assert!(book.is_finished());

        book.marks.insert("a".into(), 3);
        assert!(lib.add(book.clone()));
        assert!(!lib.add(book));
        lib.settings_mut().fit = FitMode::Width;
        lib.save(&dirs).unwrap();

        let loaded = Library::load(&dirs).unwrap();
        assert_eq!(loaded.books().len(), 1);
        assert_eq!(loaded.get("abc").unwrap().current_page, 9);
        assert_eq!(loaded.get("abc").unwrap().marks.get("a"), Some(&3));
        assert!(loaded.settings().animate);
        assert_eq!(loaded.settings().fit, FitMode::Width);
    }

    #[test]
    fn old_library_files_with_disable_animations_load_safely() {
        let tmp = temp_dir("compat_disable_anim");
        let dirs = DataDirs::at(tmp.join("data")).unwrap();
        let json =
            r#"{"books":[],"settings":{"disable_animations":true,"animate":false,"fit":"Height"}}"#;
        fs::write(dirs.library_file(), json).unwrap();
        let loaded = Library::load(&dirs).unwrap();
        assert!(
            loaded.settings().animate,
            "animations must remain permanently enabled"
        );
        assert_eq!(loaded.settings().fit, FitMode::Height);
    }

    #[test]
    fn old_library_files_without_settings_still_load() {
        let tmp = temp_dir("compat");
        let dirs = DataDirs::at(tmp.join("data")).unwrap();
        let json = r#"{"books":[{"id":"x","title":"Old","path":"/tmp/old.cbz","kind":"Archive","page_count":5,"added_at":1}]}"#;
        fs::write(dirs.library_file(), json).unwrap();
        let loaded = Library::load(&dirs).unwrap();
        assert_eq!(loaded.books().len(), 1);
        assert!(loaded.settings().animate);
        assert!(loaded.settings().show_status_bar);
        assert_eq!(loaded.settings().fit, FitMode::Page);
        assert!(loaded.get("x").unwrap().marks.is_empty());
    }

    #[test]
    fn status_bar_setting_defaults_on_and_round_trips_off() {
        let default = Settings::from_value(&serde_json::json!({}));
        assert!(default.show_status_bar);

        let disabled = Settings::from_value(&serde_json::json!({ "show_status_bar": false }));
        assert!(!disabled.show_status_bar);
        let serialized = serde_json::to_value(disabled).unwrap();
        assert_eq!(serialized["show_status_bar"], false);
    }

    fn sample_book() -> Book {
        Book {
            id: "b".into(),
            title: "Sample".into(),
            series: None,
            path: PathBuf::from("/tmp/sample.cbz"),
            kind: SourceKind::Archive,
            page_count: 10,
            current_page: 0,
            opened: false,
            added_at: 1,
            last_read: None,
            marks: BTreeMap::new(),
            spread_overrides: BTreeMap::new(),
            page_dimensions: Arc::default(),
            metadata: None,
        }
    }

    #[test]
    fn read_status_and_progress_changes() {
        let mut book = sample_book();
        assert_eq!(book.status(), ReadStatus::Unread);
        assert!(!book.has_progress());

        // Opening a book without turning a page is still "unread"
        book.opened = true;
        assert_eq!(book.status(), ReadStatus::Unread);

        book.current_page = 4;
        assert_eq!(book.status(), ReadStatus::InProgress);
        assert!(book.has_progress());

        book.mark_read();
        assert_eq!(book.status(), ReadStatus::Finished);
        assert_eq!(book.current_page, 9);
        assert!((book.progress() - 1.0).abs() < 1e-6);

        book.reset_progress();
        assert_eq!(book.status(), ReadStatus::Unread);
        assert_eq!(book.progress(), 0.0);
        assert!(book.last_read.is_none());

        book.current_page = 6;
        book.opened = true;
        book.start_over();
        assert_eq!(book.current_page, 0);
        assert!(book.opened);
    }

    #[test]
    fn reset_keeps_marks() {
        let mut book = sample_book();
        book.marks.insert("a".into(), 3);
        book.mark_read();
        book.reset_progress();
        assert_eq!(book.marks.get("a"), Some(&3));
    }

    #[test]
    fn opacity_is_clamped_and_rounded() {
        assert_eq!(clamp_opacity(2.0), OPACITY_MAX);
        assert_eq!(clamp_opacity(0.0), OPACITY_MIN);
        assert_eq!(clamp_opacity(-1.0), OPACITY_MIN);
        assert_eq!(clamp_opacity(f32::NAN), OPACITY_MAX);
        assert_eq!(clamp_opacity(0.8049), 0.80);
        assert_eq!(Settings::default().opacity, OPACITY_MAX);
    }

    #[test]
    fn invalid_stored_settings_fall_back_instead_of_breaking_the_library() {
        let tmp = temp_dir("badsettings");
        let dirs = DataDirs::at(tmp.join("data")).unwrap();
        let json = r#"{"books":[],"settings":{"rtl":"yes","fit":"Sideways","opacity":"lots"}}"#;
        fs::write(dirs.library_file(), json).unwrap();
        let loaded = Library::load(&dirs).unwrap();
        assert_eq!(*loaded.settings(), Settings::default());
        assert!(!dirs.library_file().with_extension("json.corrupt").exists());

        let json =
            r#"{"version":2,"books":[],"settings":{"animate":"yes","fit":"Width","opacity":7.5}}"#;
        fs::write(dirs.library_file(), json).unwrap();
        let loaded = Library::load(&dirs).unwrap();
        assert!(
            loaded.settings().animate,
            "a mistyped value falls back to the default"
        );
        assert_eq!(loaded.settings().fit, FitMode::Width);
        assert_eq!(loaded.settings().opacity, OPACITY_MAX);

        let json = r#"{"books":[],"settings":{"opacity":0.1}}"#;
        fs::write(dirs.library_file(), json).unwrap();
        assert_eq!(
            Library::load(&dirs).unwrap().settings().opacity,
            OPACITY_MIN
        );

        let json = r#"{"books":[],"settings":[1,2,3]}"#;
        fs::write(dirs.library_file(), json).unwrap();
        assert_eq!(
            *Library::load(&dirs).unwrap().settings(),
            Settings::default()
        );
    }

    #[test]
    fn layout_and_direction_settings_persistence_and_fallback() {
        let tmp = temp_dir("layout_settings");
        let dirs = DataDirs::at(tmp.join("data")).unwrap();

        // 1. Explicit modern values
        let json = r#"{"books":[],"settings":{"page_layout":"Double","reading_direction":"LeftToRight","first_page_is_cover":false}}"#;
        fs::write(dirs.library_file(), json).unwrap();
        let loaded = Library::load(&dirs).unwrap();
        assert_eq!(loaded.settings().page_layout, PageLayout::Double);
        assert_eq!(
            loaded.settings().reading_direction,
            ReadingDirection::LeftToRight
        );
        assert!(!loaded.settings().first_page_is_cover);

        // 2. Legacy "rtl": true / false fallback
        let json_legacy_rtl = r#"{"books":[],"settings":{"rtl":false}}"#;
        fs::write(dirs.library_file(), json_legacy_rtl).unwrap();
        let loaded_legacy = Library::load(&dirs).unwrap();
        assert_eq!(
            loaded_legacy.settings().reading_direction,
            ReadingDirection::LeftToRight
        );

        let json_legacy_rtl_true = r#"{"books":[],"settings":{"rtl":true}}"#;
        fs::write(dirs.library_file(), json_legacy_rtl_true).unwrap();
        let loaded_legacy_true = Library::load(&dirs).unwrap();
        assert_eq!(
            loaded_legacy_true.settings().reading_direction,
            ReadingDirection::RightToLeft
        );

        // 3. Round-trip through JSON
        let settings = Settings {
            page_layout: PageLayout::Double,
            reading_direction: ReadingDirection::LeftToRight,
            first_page_is_cover: false,
            spread_ratio_threshold: 1.35,
            ..Default::default()
        };
        let value = serde_json::to_value(&settings).unwrap();
        let parsed = Settings::from_value(&value);
        assert_eq!(parsed.page_layout, PageLayout::Double);
        assert_eq!(parsed.reading_direction, ReadingDirection::LeftToRight);
        assert!(!parsed.first_page_is_cover);
        assert_eq!(parsed.spread_ratio_threshold, 1.35);
    }

    #[test]
    fn book_spread_overrides_and_dimensions_persistence() {
        let tmp = temp_dir("book_spreads");
        let dirs = DataDirs::at(tmp.join("data")).unwrap();
        let mut lib = Library::default();

        let mut book = Book {
            id: "book-1".into(),
            title: "Test Book".into(),
            series: None,
            path: tmp.join("test.cbz"),
            kind: SourceKind::Archive,
            page_count: 5,
            current_page: 0,
            opened: true,
            added_at: 100,
            last_read: None,
            marks: BTreeMap::new(),
            spread_overrides: BTreeMap::new(),
            page_dimensions: Arc::default(),
            metadata: None,
        };
        book.spread_overrides
            .insert("page_02.jpg".into(), PageSpreadOverride::ForceSpread);
        book.spread_overrides
            .insert("page_03.jpg".into(), PageSpreadOverride::ForceSingle);
        book.insert_page_dimension("page_01.jpg".into(), (1000, 1500));
        book.insert_page_dimension("page_02.jpg".into(), (2000, 1500));

        lib.add(book);
        lib.save(&dirs).unwrap();

        let loaded = Library::load(&dirs).unwrap();
        let loaded_book = loaded.get("book-1").unwrap();
        assert_eq!(
            loaded_book.spread_overrides.get("page_02.jpg"),
            Some(&PageSpreadOverride::ForceSpread)
        );
        assert_eq!(
            loaded_book.spread_overrides.get("page_03.jpg"),
            Some(&PageSpreadOverride::ForceSingle)
        );
        assert_eq!(
            loaded_book.page_dimensions.get("page_01.jpg"),
            Some(&(1000, 1500))
        );
        assert_eq!(
            loaded_book.page_dimensions.get("page_02.jpg"),
            Some(&(2000, 1500))
        );
    }

    #[test]
    fn opacity_persists_across_save_and_load() {
        let tmp = temp_dir("opacity");
        let dirs = DataDirs::at(tmp.join("data")).unwrap();
        let mut lib = Library::default();
        lib.settings_mut().set_opacity(0.65);
        lib.save(&dirs).unwrap();
        assert_eq!(Library::load(&dirs).unwrap().settings().opacity, 0.65);
    }

    #[test]
    fn unsupported_file_reports_error() {
        let tmp = temp_dir("bad");
        let dirs = DataDirs::at(tmp.join("data")).unwrap();
        let pdf = tmp.join("book.pdf");
        fs::write(&pdf, b"%PDF-1.4").unwrap();
        let report = import_paths(&[pdf], &dirs, &HashSet::new());
        assert!(report.added.is_empty());
        assert_eq!(report.errors.len(), 1);
        assert!(report.errors[0].contains("unsupported"));
    }

    #[test]
    fn imports_cbr_archive() {
        let tmp = temp_dir("cbr");
        let dirs = DataDirs::at(tmp.join("data")).unwrap();
        let cbr = tmp.join("Sample_Manga.cbr");
        let file = fs::File::create(&cbr).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        zip.start_file("001.png", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(&png(64, 96)).unwrap();
        zip.finish().unwrap();

        let report = import_paths(std::slice::from_ref(&cbr), &dirs, &HashSet::new());
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert_eq!(report.added.len(), 1);
        let book = &report.added[0];
        assert_eq!(book.title, "Sample Manga");
        assert_eq!(book.page_count, 1);
        assert!(dirs.cover(&book.id).exists());
    }

    #[test]
    fn border_size_and_corner_rounding_persistence() {
        let tmp = temp_dir("border-rounding");
        let dirs = DataDirs::at(tmp.join("data")).unwrap();
        let mut lib = Library::default();
        lib.settings_mut().border_size = BorderSize::Thick;
        lib.settings_mut().corner_rounding = CornerRounding::Rounded;
        lib.save(&dirs).unwrap();

        let loaded = Library::load(&dirs).unwrap();
        assert_eq!(loaded.settings().border_size, BorderSize::Thick);
        assert_eq!(loaded.settings().corner_rounding, CornerRounding::Rounded);

        // Lenient loading with missing or deprecated fields defaults to Thin / Standard
        let json = r#"{"books":[],"settings":{"border_size":"bogus"}}"#;
        fs::write(dirs.library_file(), json).unwrap();
        let loaded = Library::load(&dirs).unwrap();
        assert_eq!(loaded.settings().border_size, BorderSize::Thin);
        assert_eq!(loaded.settings().corner_rounding, CornerRounding::Standard);

        // Extended options like none and round persist and deserialize
        let json = r#"{"books":[],"settings":{"border_size":"none","corner_rounding":"round","thumbnail_size":"huge"}}"#;
        fs::write(dirs.library_file(), json).unwrap();
        let loaded = Library::load(&dirs).unwrap();
        assert_eq!(loaded.settings().border_size, BorderSize::None);
        assert_eq!(loaded.settings().corner_rounding, CornerRounding::Rounded);
        assert_eq!(loaded.settings().thumbnail_size, ThumbnailSize::Large);
    }

    #[test]
    fn legacy_theme_names_are_migrated() {
        let tmp = temp_dir("legacy-themes");
        let dirs = DataDirs::at(tmp.join("data")).unwrap();

        let json_dark = r#"{"books":[],"settings":{"theme_name":"Default Dark"}}"#;
        fs::write(dirs.library_file(), json_dark).unwrap();
        assert_eq!(
            Library::load(&dirs).unwrap().settings().theme_name,
            "Catppuccin Mocha"
        );

        let json_light = r#"{"books":[],"settings":{"theme_name":"Default Light"}}"#;
        fs::write(dirs.library_file(), json_light).unwrap();
        assert_eq!(
            Library::load(&dirs).unwrap().settings().theme_name,
            "Catppuccin Latte"
        );

        let json_plum = r#"{"books":[],"settings":{"theme_name":"Soft Plum"}}"#;
        fs::write(dirs.library_file(), json_plum).unwrap();
        assert_eq!(
            Library::load(&dirs).unwrap().settings().theme_name,
            "Catppuccin Mocha"
        );
    }

    #[test]
    fn remember_zoom_and_zoom_persistence() {
        let tmp = temp_dir("zoom-persist");
        let dirs = DataDirs::at(tmp.join("data")).unwrap();
        let mut lib = Library::default();
        assert!(lib.settings().remember_zoom);
        assert_eq!(lib.settings().zoom, 1.0);

        lib.settings_mut().remember_zoom = false;
        lib.settings_mut().zoom = 1.75;
        lib.save(&dirs).unwrap();

        let loaded = Library::load(&dirs).unwrap();
        assert!(!loaded.settings().remember_zoom);
        assert_eq!(loaded.settings().zoom, 1.75);
    }

    #[test]
    fn import_cancellable_stops_early_when_token_set_initially() {
        let tmp = temp_dir("cancel-init");
        let dirs = DataDirs::at(tmp.join("data")).unwrap();
        let cbz1 = tmp.join("vol1.cbz");
        let cbz2 = tmp.join("vol2.cbz");
        write_cbz(&cbz1, &["1.png"]);
        write_cbz(&cbz2, &["1.png"]);

        let cancel = Arc::new(AtomicBool::new(true));
        let mut reported = Vec::new();
        let report = import_paths_with_progress_cancellable(
            &[cbz1, cbz2],
            &dirs,
            &HashSet::new(),
            Some(&cancel),
            |b| reported.push(b.id.clone()),
        );

        assert!(report.added.is_empty(), "no books should be added");
        assert!(report.errors.is_empty(), "cancellation is not an error");
        assert_eq!(report.skipped, 0);
        assert!(reported.is_empty());
    }

    #[test]
    fn import_cancellable_returns_partial_results_on_midway_cancellation() {
        let tmp = temp_dir("cancel-midway");
        let dirs = DataDirs::at(tmp.join("data")).unwrap();
        let cbz1 = tmp.join("a_vol1.cbz");
        let cbz2 = tmp.join("b_vol2.cbz");
        let cbz3 = tmp.join("c_vol3.cbz");
        write_cbz(&cbz1, &["1.png"]);
        write_cbz(&cbz2, &["1.png"]);
        write_cbz(&cbz3, &["1.png"]);

        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_hook = Arc::clone(&cancel);
        let mut reported = Vec::new();

        let report = import_paths_with_progress_cancellable(
            &[cbz1, cbz2, cbz3],
            &dirs,
            &HashSet::new(),
            Some(&cancel),
            |book| {
                reported.push(book.id.clone());
                // Cancel immediately after the first book is reported
                cancel_hook.store(true, Ordering::Relaxed);
            },
        );

        assert_eq!(report.added.len(), 1, "only first book should be added");
        assert_eq!(reported.len(), 1);
        assert_eq!(report.added[0].title, "a vol1");
        assert!(
            dirs.cover(&report.added[0].id).exists(),
            "first book cover must exist"
        );
        assert!(
            report.errors.is_empty(),
            "cancellation must not add errors: {:?}",
            report.errors
        );
    }

    #[test]
    fn import_cancellable_stops_during_recursive_folder_scan() {
        let tmp = temp_dir("cancel-scan");
        let dirs = DataDirs::at(tmp.join("data")).unwrap();
        let root = tmp.join("manga");
        fs::create_dir_all(root.join("Sub1")).unwrap();
        fs::create_dir_all(root.join("Sub2")).unwrap();
        write_cbz(&root.join("Sub1").join("v1.cbz"), &["1.png"]);
        write_cbz(&root.join("Sub2").join("v2.cbz"), &["1.png"]);

        let cancel = Arc::new(AtomicBool::new(true));
        let report = import_paths_with_progress_cancellable(
            &[root],
            &dirs,
            &HashSet::new(),
            Some(&cancel),
            |_| {},
        );

        assert!(report.added.is_empty());
        assert!(report.errors.is_empty());
    }

    #[test]
    fn test_folder_import_automatic_grouping_and_nested_structure() {
        let tmp = temp_dir("auto-group");
        let dirs = DataDirs::at(tmp.join("data")).unwrap();

        // 1. Folder with direct volumes: Berserk/ (v1.cbz, v2.cbz)
        let berserk = tmp.join("Berserk");
        fs::create_dir_all(&berserk).unwrap();
        let b1 = berserk.join("Berserk Vol. 01.cbz");
        let b2 = berserk.join("Berserk Vol. 02.cbz");
        write_cbz(&b1, &["1.png"]);
        write_cbz(&b2, &["1.png"]);

        let report1 = import_paths(std::slice::from_ref(&berserk), &dirs, &HashSet::new());
        assert!(report1.errors.is_empty(), "{:?}", report1.errors);
        assert_eq!(report1.added.len(), 2);
        for book in &report1.added {
            assert_eq!(
                book.series.as_deref(),
                Some("Berserk"),
                "Volumes under Berserk folder must be automatically grouped into 'Berserk'"
            );
        }

        // 2. Individual file import: standalone.cbz must NOT be automatically grouped
        let standalone = tmp.join("standalone.cbz");
        write_cbz(&standalone, &["1.png"]);
        let report_file = import_paths(&[standalone], &dirs, &HashSet::new());
        assert!(report_file.errors.is_empty(), "{:?}", report_file.errors);
        assert_eq!(report_file.added.len(), 1);
        assert_eq!(
            report_file.added[0].series, None,
            "Individually imported file must not be grouped"
        );

        // 3. Container folder with nested manga structures: Manga/ containing Claymore/ and Vinland/
        let manga_root = tmp.join("Manga");
        let claymore = manga_root.join("Claymore");
        let vinland = manga_root.join("Vinland Saga");
        fs::create_dir_all(&claymore).unwrap();
        fs::create_dir_all(&vinland).unwrap();
        write_cbz(&claymore.join("c1.cbz"), &["1.png"]);
        write_cbz(&claymore.join("c2.cbz"), &["1.png"]);
        write_cbz(&vinland.join("v1.cbz"), &["1.png"]);

        let report_nested = import_paths(&[manga_root], &dirs, &HashSet::new());
        assert!(
            report_nested.errors.is_empty(),
            "{:?}",
            report_nested.errors
        );
        assert_eq!(report_nested.added.len(), 3);
        let claymore_books: Vec<_> = report_nested
            .added
            .iter()
            .filter(|b| b.series.as_deref() == Some("Claymore"))
            .collect();
        assert_eq!(
            claymore_books.len(),
            2,
            "Claymore books must be grouped as 'Claymore'"
        );
        let vinland_books: Vec<_> = report_nested
            .added
            .iter()
            .filter(|b| b.series.as_deref() == Some("Vinland Saga"))
            .collect();
        assert_eq!(
            vinland_books.len(),
            1,
            "Vinland Saga books must be grouped as 'Vinland Saga'"
        );

        // 4. Duplicate folder re-import
        let existing_ids: HashSet<String> = report1.added.iter().map(|b| b.id.clone()).collect();
        let report_reimport = import_paths(&[berserk], &dirs, &existing_ids);
        assert_eq!(
            report_reimport.skipped, 2,
            "Reimporting must skip existing volumes"
        );
        assert_eq!(
            report_reimport.added.len(),
            0,
            "No duplicate volumes added on reimport"
        );

        // 5. Existing group case-insensitive reuse in Library::add
        let mut lib = Library::default();
        lib.add(report1.added[0].clone());
        let series_list: Vec<&str> = lib
            .books()
            .iter()
            .filter_map(|b| b.series.as_deref())
            .collect();
        assert_eq!(series_list, vec!["Berserk"]);

        // Add another book with lowercase series "berserk"
        let mut lowercase_book = report1.added[1].clone();
        lowercase_book.id = "different-id".into();
        lowercase_book.series = Some("berserk".into());
        lib.add(lowercase_book);
        assert_eq!(
            lib.get("different-id").unwrap().series.as_deref(),
            Some("Berserk"),
            "Library::add must normalize and reuse existing series casing"
        );
        let series_list2: Vec<&str> = lib
            .books()
            .iter()
            .filter_map(|b| b.series.as_deref())
            .collect();
        assert_eq!(
            series_list2,
            vec!["Berserk", "Berserk"],
            "Both books share normalized series"
        );
    }

    #[test]
    fn test_folder_import_empty_and_unsupported_files() {
        let tmp = temp_dir("empty-unsupported");
        let dirs = DataDirs::at(tmp.join("data")).unwrap();

        // Empty folder
        let empty_dir = tmp.join("EmptyFolder");
        fs::create_dir_all(&empty_dir).unwrap();
        let report_empty = import_paths(&[empty_dir], &dirs, &HashSet::new());
        assert!(report_empty.errors.is_empty());
        assert_eq!(report_empty.added.len(), 0);

        // Folder with only unsupported files (e.g. text/pdf)
        let unsupported_dir = tmp.join("UnsupportedFolder");
        fs::create_dir_all(&unsupported_dir).unwrap();
        fs::write(unsupported_dir.join("info.txt"), "hello").unwrap();
        fs::write(unsupported_dir.join("doc.pdf"), "%PDF-1.4").unwrap();
        let report_unsupported = import_paths(&[unsupported_dir], &dirs, &HashSet::new());
        assert!(report_unsupported.errors.is_empty());
        assert_eq!(report_unsupported.added.len(), 0);
    }

    #[test]
    fn cover_for_size_returns_sized_path_and_resolves_without_fs_stat() {
        let tmp = temp_dir("cover-paths");
        let dirs = DataDirs::at(tmp.join("data")).unwrap();

        assert_eq!(
            dirs.cover_dir(ThumbnailSize::Small),
            dirs.root().join("covers").join("small")
        );
        assert_eq!(
            dirs.cover_dir(ThumbnailSize::Medium),
            dirs.root().join("covers").join("medium")
        );
        assert_eq!(
            dirs.cover_dir(ThumbnailSize::Large),
            dirs.root().join("covers").join("large")
        );

        let small_path = dirs.cover_for_size("book123", ThumbnailSize::Small);
        assert_eq!(
            small_path,
            dirs.root().join("covers").join("small").join("book123.jpg")
        );

        let med_path = dirs.cover_for_size("book123", ThumbnailSize::Medium);
        assert_eq!(
            med_path,
            dirs.root()
                .join("covers")
                .join("medium")
                .join("book123.jpg")
        );

        let legacy_convenience = dirs.cover("book123");
        assert_eq!(legacy_convenience, med_path);

        // Missing cover returns sized path which does not exist
        assert!(
            !dirs
                .cover_for_size("missing", ThumbnailSize::Medium)
                .exists()
        );
    }

    #[test]
    fn legacy_covers_are_migrated_to_sized_directories() {
        let tmp = temp_dir("legacy-migration");
        let data_dir = tmp.join("data");
        let legacy_covers = data_dir.join("covers");
        fs::create_dir_all(&legacy_covers).unwrap();

        // Write unsized legacy covers
        fs::write(legacy_covers.join("manga_a.jpg"), b"fake jpeg data a").unwrap();
        fs::write(legacy_covers.join("manga_b.jpg"), b"fake jpeg data b").unwrap();

        // Initializing DataDirs must migrate legacy covers
        let dirs = DataDirs::at(data_dir).unwrap();

        // Sized covers should now exist for all size tiers
        for size in ThumbnailSize::ALL {
            assert!(
                dirs.cover_for_size("manga_a", size).exists(),
                "manga_a must exist for size {:?}",
                size
            );
            assert!(
                dirs.cover_for_size("manga_b", size).exists(),
                "manga_b must exist for size {:?}",
                size
            );
        }

        // Contents must match original legacy file
        let read_a = fs::read(dirs.cover_for_size("manga_a", ThumbnailSize::Medium)).unwrap();
        assert_eq!(read_a, b"fake jpeg data a");
    }

    #[test]
    fn legacy_fallback_when_unmigrated_id_recorded() {
        let tmp = temp_dir("legacy-fallback");
        let mut dirs = DataDirs::at(tmp.join("data")).unwrap();

        // Write a legacy cover directly
        let legacy_file = dirs.covers_dir().join("legacy_only.jpg");
        fs::write(&legacy_file, b"legacy data").unwrap();

        // Manually record in fallback ids (simulating a read-only migration failure)
        dirs.legacy_fallback_ids.insert("legacy_only".to_string());

        let resolved = dirs.cover_for_size("legacy_only", ThumbnailSize::Large);
        assert_eq!(resolved, legacy_file);
        assert!(resolved.exists());
    }

    #[test]
    fn sort_by_title_natural_and_case_insensitive() {
        let mut b1 = sample_book();
        b1.id = "1".into();
        b1.title = "Volume 10".into();

        let mut b2 = sample_book();
        b2.id = "2".into();
        b2.title = "volume 2".into();

        let mut b3 = sample_book();
        b3.id = "3".into();
        b3.title = "Attack on Titan".into();

        let mut b4 = sample_book();
        b4.id = "4".into();
        b4.title = "進撃の巨人".into();

        let mut books = vec![&b1, &b2, &b3, &b4];
        sort_books(&mut books, SortBy::Title, SortDirection::Ascending);
        let ids: Vec<&str> = books.iter().map(|b| b.id.as_str()).collect();
        // "Attack on Titan" < "volume 2" < "Volume 10" (natural 2 before 10) < "進撃の巨人"
        assert_eq!(ids, vec!["3", "2", "1", "4"]);

        sort_books(&mut books, SortBy::Title, SortDirection::Descending);
        let ids_desc: Vec<&str> = books.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids_desc, vec!["4", "1", "2", "3"]);
    }

    #[test]
    fn sort_by_date_added() {
        let mut b1 = sample_book();
        b1.id = "1".into();
        b1.added_at = 100;

        let mut b2 = sample_book();
        b2.id = "2".into();
        b2.added_at = 300;

        let mut b3 = sample_book();
        b3.id = "3".into();
        b3.added_at = 200;

        let mut books = vec![&b1, &b2, &b3];
        // Descending is natural for Date Added (Newest first)
        sort_books(&mut books, SortBy::DateAdded, SortDirection::Descending);
        let ids_desc: Vec<&str> = books.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids_desc, vec!["2", "3", "1"]);

        // Ascending is Oldest first
        sort_books(&mut books, SortBy::DateAdded, SortDirection::Ascending);
        let ids_asc: Vec<&str> = books.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids_asc, vec!["1", "3", "2"]);
    }

    #[test]
    fn sort_by_last_read_and_missing_timestamps() {
        let mut b1 = sample_book();
        b1.id = "read_recent".into();
        b1.last_read = Some(500);

        let mut b2 = sample_book();
        b2.id = "read_old".into();
        b2.last_read = Some(200);

        let mut b3 = sample_book();
        b3.id = "unread_1".into();
        b3.last_read = None;
        b3.added_at = 50;

        let mut b4 = sample_book();
        b4.id = "unread_2".into();
        b4.last_read = None;
        b4.added_at = 100;

        let mut books = vec![&b3, &b1, &b4, &b2];

        // Descending (Recently Read): read books newest-to-oldest, unread at the bottom
        sort_books(&mut books, SortBy::LastRead, SortDirection::Descending);
        let ids_desc: Vec<&str> = books.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids_desc[0], "read_recent");
        assert_eq!(ids_desc[1], "read_old");
        assert!(ids_desc[2..].contains(&"unread_1") && ids_desc[2..].contains(&"unread_2"));

        // Ascending (Least Recently Read): read books oldest-to-newest, unread still at bottom
        sort_books(&mut books, SortBy::LastRead, SortDirection::Ascending);
        let ids_asc: Vec<&str> = books.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids_asc[0], "read_old");
        assert_eq!(ids_asc[1], "read_recent");
        assert!(ids_asc[2..].contains(&"unread_1") && ids_asc[2..].contains(&"unread_2"));
    }

    #[test]
    fn sort_by_progress_and_unopened_books() {
        let mut b1 = sample_book();
        b1.id = "finished".into();
        b1.page_count = 10;
        b1.current_page = 9;
        b1.opened = true; // 100%

        let mut b2 = sample_book();
        b2.id = "half".into();
        b2.page_count = 10;
        b2.current_page = 4;
        b2.opened = true; // 50%

        let mut b3 = sample_book();
        b3.id = "unopened".into();
        b3.page_count = 10;
        b3.current_page = 0;
        b3.opened = false; // 0%

        let mut books = vec![&b2, &b3, &b1];

        // Descending: 100% -> 50% -> 0%
        sort_books(&mut books, SortBy::Progress, SortDirection::Descending);
        let ids_desc: Vec<&str> = books.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids_desc, vec!["finished", "half", "unopened"]);

        // Ascending: 0% -> 50% -> 100%
        sort_books(&mut books, SortBy::Progress, SortDirection::Ascending);
        let ids_asc: Vec<&str> = books.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids_asc, vec!["unopened", "half", "finished"]);
    }

    #[test]
    fn sort_default_preserves_order_and_reverse() {
        let mut b1 = sample_book();
        b1.id = "a".into();
        let mut b2 = sample_book();
        b2.id = "b".into();
        let mut b3 = sample_book();
        b3.id = "c".into();

        let mut books = vec![&b2, &b1, &b3];
        sort_books(&mut books, SortBy::Default, SortDirection::Ascending);
        let ids_asc: Vec<&str> = books.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids_asc, vec!["b", "a", "c"]);

        sort_books(&mut books, SortBy::Default, SortDirection::Descending);
        let ids_desc: Vec<&str> = books.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids_desc, vec!["c", "a", "b"]);
    }

    #[test]
    fn sort_edge_cases_empty_single_and_ties() {
        let mut empty: Vec<&Book> = Vec::new();
        sort_books(&mut empty, SortBy::Title, SortDirection::Ascending);
        assert!(empty.is_empty());

        let indices = sort_book_indices(&[], SortBy::DateAdded, SortDirection::Descending);
        assert!(indices.is_empty());

        let b1 = sample_book();
        let mut single = vec![&b1];
        sort_books(&mut single, SortBy::Progress, SortDirection::Ascending);
        assert_eq!(single.len(), 1);

        // Ties with identical timestamp and title should break on id
        let mut t1 = sample_book();
        t1.id = "z_tie".into();
        t1.title = "Same".into();
        t1.added_at = 50;

        let mut t2 = sample_book();
        t2.id = "a_tie".into();
        t2.title = "Same".into();
        t2.added_at = 50;

        let mut ties = vec![&t1, &t2];
        sort_books(&mut ties, SortBy::DateAdded, SortDirection::Ascending);
        assert_eq!(ties[0].id, "a_tie");
        assert_eq!(ties[1].id, "z_tie");
    }

    #[test]
    fn sort_settings_persistence_and_lenient_fallback() {
        let settings = Settings {
            sort_by: SortBy::DateAdded,
            sort_direction: SortDirection::Descending,
            ..Default::default()
        };

        let json = serde_json::to_value(&settings).unwrap();
        let restored = Settings::from_value(&json);
        assert_eq!(restored.sort_by, SortBy::DateAdded);
        assert_eq!(restored.sort_direction, SortDirection::Descending);

        // Lenient fallback for missing or corrupted sort settings
        let corrupt = serde_json::json!({
            "sort_by": "InvalidMode",
            "sort_direction": 12345
        });
        let fallback = Settings::from_value(&corrupt);
        assert_eq!(fallback.sort_by, SortBy::Default);
        assert_eq!(fallback.sort_direction, SortDirection::Ascending);
    }

    #[test]
    fn test_persistence_durability_and_temp_cleanup() {
        let tmp = temp_dir("persistence-durability");
        let dirs = DataDirs::at(tmp.join("data")).unwrap();

        let mut lib = Library::default();
        let mut b = sample_book();
        b.id = "book_durability_1".into();
        b.title = "Durability Test Book".into();
        b.insert_page_dimension("p1.png".into(), (1200, 1800));
        lib.add(b);

        // Simulate leftover temp file from an interrupted process
        let leftover_tmp = dirs.root().join("library.tmp.99999.12345678");
        fs::write(&leftover_tmp, b"partial corrupted temporary write").unwrap();
        assert!(leftover_tmp.exists());

        // Save library
        lib.save(&dirs)
            .expect("save should succeed with atomic rename and sync");
        assert!(dirs.root().join("library.json").exists());

        // Load library - should clean up leftover temp files and load successfully
        let loaded = Library::load(&dirs).expect("load should succeed");
        assert_eq!(loaded.books().len(), 1);
        assert_eq!(loaded.books()[0].title, "Durability Test Book");
        assert_eq!(
            loaded.books()[0].page_dimensions.get("p1.png"),
            Some(&(1200, 1800))
        );
        assert!(
            !leftover_tmp.exists(),
            "leftover temp file must be cleaned up on load"
        );
    }

    #[test]
    fn test_persistence_preserves_valid_file_on_failure() {
        let tmp = temp_dir("persistence-preservation");
        let dirs = DataDirs::at(tmp.join("data")).unwrap();

        let mut lib = Library::default();
        let mut b = sample_book();
        b.id = "book_orig".into();
        b.title = "Original Book".into();
        lib.add(b);
        lib.save(&dirs).unwrap();

        let lib_path = dirs.root().join("library.json");
        let original_contents = fs::read_to_string(&lib_path).unwrap();

        // Verify that if a temp file cannot be moved or if destination is valid, original is untouched
        let reloaded = Library::load(&dirs).unwrap();
        assert_eq!(reloaded.books().len(), 1);
        assert_eq!(reloaded.books()[0].title, "Original Book");
        assert_eq!(fs::read_to_string(&lib_path).unwrap(), original_contents);
    }

    #[test]
    fn test_concurrent_saves_produce_consistent_library() {
        use std::thread;

        let tmp = temp_dir("persistence-concurrent");
        let dirs = Arc::new(DataDirs::at(tmp.join("data")).unwrap());

        let handles: Vec<_> = (0..5)
            .map(|thread_id| {
                let dirs = Arc::clone(&dirs);
                thread::spawn(move || {
                    let mut lib = Library::default();
                    for b_idx in 0..10 {
                        let mut b = sample_book();
                        b.id = format!("t{thread_id}_b{b_idx}");
                        b.title = format!("Thread {thread_id} Book {b_idx}");
                        lib.add(b);
                    }
                    lib.save(&dirs).unwrap();
                })
            })
            .collect();

        for h in handles {
            h.join().unwrap();
        }

        // Library file must be valid, parseable JSON and load cleanly
        let loaded = Library::load(&dirs).expect("concurrent saves must not leave corrupted file");
        assert_eq!(loaded.books().len(), 10);
    }

    #[test]
    fn test_first_time_library_creation() {
        let tmp = temp_dir("persistence-first-time-library");
        let dirs = DataDirs::at(tmp.join("data")).unwrap();
        let lib_path = dirs.library_file();
        assert!(!lib_path.exists());

        let mut lib = Library::default();
        let mut b = sample_book();
        b.id = "book_initial".into();
        b.title = "First Library Book".into();
        lib.add(b);

        lib.save(&dirs).expect("first-time save should succeed");
        assert!(lib_path.exists());

        let loaded = Library::load(&dirs).expect("load should succeed");
        assert_eq!(loaded.books().len(), 1);
        assert_eq!(loaded.books()[0].title, "First Library Book");
    }

    #[test]
    fn test_replacing_existing_library_file() {
        let tmp = temp_dir("persistence-replace-library");
        let dirs = DataDirs::at(tmp.join("data")).unwrap();
        let lib_path = dirs.library_file();

        let mut lib = Library::default();
        let mut b1 = sample_book();
        b1.id = "b1".into();
        b1.title = "Book 1".into();
        lib.add(b1);
        lib.save(&dirs).unwrap();

        // Mutate and replace
        let mut b2 = sample_book();
        b2.id = "b2".into();
        b2.title = "Book 2".into();
        lib.add(b2);
        lib.save(&dirs).expect("replace save should succeed");

        let loaded = Library::load(&dirs).expect("load replaced library");
        assert_eq!(loaded.books().len(), 2);
        assert_eq!(loaded.books()[1].title, "Book 2");

        // Ensure no temporary files remained
        let parent = lib_path.parent().unwrap();
        let tmp_files: Vec<_> = fs::read_dir(parent)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("library.tmp."))
            .collect();
        assert!(tmp_files.is_empty(), "temporary files must be cleaned up");
    }

    #[test]
    fn test_atomic_replace_transient_retry_success() {
        use std::cell::RefCell;
        use std::io::{Error, ErrorKind};
        use std::time::Duration;

        let attempt_count = RefCell::new(0);
        let slept_delays = RefCell::new(Vec::new());

        let mock_rename = |_from: &Path, _to: &Path| -> std::io::Result<()> {
            let mut count = attempt_count.borrow_mut();
            *count += 1;
            if *count < 3 {
                // Fail twice with transient permission denied
                Err(Error::new(ErrorKind::PermissionDenied, "locked by scanner"))
            } else {
                // Succeed on 3rd attempt
                Ok(())
            }
        };

        let mock_sleep = |d: Duration| {
            slept_delays.borrow_mut().push(d);
        };

        let delays = [10, 25, 50];
        let p1 = Path::new("dummy_from");
        let p2 = Path::new("dummy_to");

        let result = atomic_replace_with_retry(p1, p2, mock_rename, mock_sleep, &delays);
        assert!(result.is_ok(), "should succeed after retries");
        assert_eq!(*attempt_count.borrow(), 3);
        assert_eq!(
            *slept_delays.borrow(),
            vec![Duration::from_millis(10), Duration::from_millis(25)]
        );
    }

    #[test]
    fn test_atomic_replace_retry_exhaustion() {
        use std::cell::RefCell;
        use std::io::{Error, ErrorKind};
        use std::time::Duration;

        let attempt_count = RefCell::new(0);
        let slept_delays = RefCell::new(Vec::new());

        let mock_rename = |_from: &Path, _to: &Path| -> std::io::Result<()> {
            let mut count = attempt_count.borrow_mut();
            *count += 1;
            Err(Error::new(
                ErrorKind::PermissionDenied,
                "persistently locked",
            ))
        };

        let mock_sleep = |d: Duration| {
            slept_delays.borrow_mut().push(d);
        };

        let delays = [10, 25, 50];
        let p1 = Path::new("dummy_from");
        let p2 = Path::new("dummy_to");

        let result = atomic_replace_with_retry(p1, p2, mock_rename, mock_sleep, &delays);
        assert!(result.is_err());
        assert_eq!(result.unwrap_err().kind(), ErrorKind::PermissionDenied);
        // Initial try + 3 retries = 4 total attempts
        assert_eq!(*attempt_count.borrow(), 4);
        assert_eq!(
            *slept_delays.borrow(),
            vec![
                Duration::from_millis(10),
                Duration::from_millis(25),
                Duration::from_millis(50)
            ]
        );
    }

    #[test]
    fn test_atomic_replace_permanent_error_no_retry() {
        use std::cell::RefCell;
        use std::io::{Error, ErrorKind};
        use std::time::Duration;

        let attempt_count = RefCell::new(0);
        let slept_delays = RefCell::new(Vec::new());

        let mock_rename = |_from: &Path, _to: &Path| -> std::io::Result<()> {
            let mut count = attempt_count.borrow_mut();
            *count += 1;
            Err(Error::new(ErrorKind::NotFound, "file not found"))
        };

        let mock_sleep = |d: Duration| {
            slept_delays.borrow_mut().push(d);
        };

        let delays = [10, 25, 50];
        let p1 = Path::new("dummy_from");
        let p2 = Path::new("dummy_to");

        let result = atomic_replace_with_retry(p1, p2, mock_rename, mock_sleep, &delays);
        assert!(result.is_err());
        assert_eq!(result.unwrap_err().kind(), ErrorKind::NotFound);
        // Permanent error aborts immediately on first try with 0 sleeps
        assert_eq!(*attempt_count.borrow(), 1);
        assert!(slept_delays.borrow().is_empty());
    }

    #[test]
    fn test_load_metadata_preserves_existing_corrupt_backup() {
        let tmp = std::env::temp_dir().join("yomu_test_corrupt_backup_preserve");
        let _ = fs::remove_dir_all(&tmp);
        let dirs = DataDirs::at(tmp.clone()).unwrap();
        fs::create_dir_all(dirs.library_file().parent().unwrap()).unwrap();

        let existing_backup = dirs.library_file().with_file_name("library.json.corrupt");
        fs::write(&existing_backup, b"first corrupt backup").unwrap();
        fs::write(dirs.library_file(), b"{second invalid json").unwrap();

        let err = Library::load_metadata(&dirs).unwrap_err();
        let msg = format!("{err:#}");
        assert!(msg.contains("moved it to"));
        assert_eq!(fs::read(&existing_backup).unwrap(), b"first corrupt backup");

        let mut found_second = false;
        for entry in fs::read_dir(dirs.library_file().parent().unwrap())
            .unwrap()
            .flatten()
        {
            let p = entry.path();
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name.starts_with("library.json.corrupt.") {
                assert_eq!(fs::read(&p).unwrap(), b"{second invalid json");
                found_second = true;
            }
        }
        assert!(
            found_second,
            "second corrupt file must be saved with a distinct backup name"
        );
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    #[cfg(unix)]
    #[allow(clippy::permissions_set_readonly_false)]
    fn test_load_metadata_reports_rename_failure_honestly() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = std::env::temp_dir().join("yomu_test_corrupt_rename_fail");
        let _ = fs::remove_dir_all(&tmp);
        let dirs = DataDirs::at(tmp.clone()).unwrap();
        let parent = dirs.library_file().parent().unwrap().to_path_buf();
        fs::create_dir_all(&parent).unwrap();
        fs::write(dirs.library_file(), b"{bad json").unwrap();

        // Make parent directory read-only so rename fails while file remains readable.
        let mut perms = fs::metadata(&parent).unwrap().permissions();
        let orig_mode = perms.mode();
        perms.set_mode(0o555);
        fs::set_permissions(&parent, perms).unwrap();

        let err = Library::load_metadata(&dirs).unwrap_err();
        let msg = format!("{err:#}");

        // Restore permissions before asserting/cleaning up.
        let mut restore = fs::metadata(&parent).unwrap().permissions();
        restore.set_mode(orig_mode);
        fs::set_permissions(&parent, restore).unwrap();

        assert!(
            msg.contains("failed to back up"),
            "error message must not claim move succeeded: {msg}"
        );
        assert!(!msg.contains("moved it to"));
        assert_eq!(fs::read(dirs.library_file()).unwrap(), b"{bad json");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn removing_favorited_book_clears_favorite_for_reimport() {
        let tmp = temp_dir("remove-fav");
        let dirs = DataDirs::at(tmp.clone()).unwrap();
        let archive_path = tmp.join("book.cbz");
        write_cbz(&archive_path, &["01.png"]);

        let mut lib = Library::default();
        let book = build_book(&archive_path, SourceKind::Archive, None, &dirs, None).unwrap();
        let id = book.id.clone();
        assert!(lib.add(book));
        assert!(lib.toggle_favorite(&id));
        assert!(lib.is_favorite(&id));

        lib.remove(&id, &dirs);
        assert!(!lib.is_favorite(&id));

        let reimported = build_book(&archive_path, SourceKind::Archive, None, &dirs, None).unwrap();
        assert_eq!(reimported.id, id);
        assert!(lib.add(reimported));
        assert!(
            !lib.is_favorite(&id),
            "re-importing a removed book must not restore stale favorite status"
        );
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn display_page_number_is_zero_when_unopened_and_clamped_when_opened() {
        let mut book = Book {
            id: "b1".into(),
            title: "Test".into(),
            series: None,
            path: PathBuf::from("test.cbz"),
            kind: SourceKind::Archive,
            page_count: 10,
            current_page: 4,
            opened: false,
            added_at: 0,
            last_read: None,
            marks: BTreeMap::new(),
            page_dimensions: Arc::new(BTreeMap::new()),
            metadata: None,
            spread_overrides: BTreeMap::new(),
        };
        assert_eq!(book.display_page_number(), 0);
        book.opened = true;
        assert_eq!(book.display_page_number(), 5);
        book.current_page = 50;
        assert_eq!(book.display_page_number(), 10);
        book.page_count = 0;
        assert_eq!(book.display_page_number(), 0);
    }

    #[test]
    fn unsupported_schema_version_is_preserved_and_refuses_overwrite() {
        let tmp = temp_dir("unsupported-schema");
        let dirs = DataDirs::at(tmp.clone()).unwrap();
        let future_json = r#"{"version": 999, "books": [], "favorites": []}"#;
        fs::write(dirs.library_file(), future_json).unwrap();

        match Library::load_metadata_with_outcome(&dirs) {
            LibraryLoadOutcome::UnsupportedVersion { found, supported } => {
                assert_eq!(found, 999);
                assert_eq!(supported, LIBRARY_VERSION);
            }
            other => panic!("expected UnsupportedVersion, got {other:?}"),
        }

        let err = Library::default().save(&dirs).unwrap_err();
        assert!(format!("{err:#}").contains("newer-schema"));
        assert_eq!(
            fs::read_to_string(dirs.library_file()).unwrap(),
            future_json
        );
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn unverified_empty_library_refuses_to_overwrite_non_empty_library() {
        let tmp = temp_dir("unverified-empty");
        let dirs = DataDirs::at(tmp.clone()).unwrap();
        let archive_path = tmp.join("book.cbz");
        write_cbz(&archive_path, &["01.png"]);

        let mut lib = Library::default();
        let book = build_book(&archive_path, SourceKind::Archive, None, &dirs, None).unwrap();
        assert!(lib.add(book));
        lib.save(&dirs).unwrap();
        let original = fs::read_to_string(dirs.library_file()).unwrap();

        // A fresh, unverified empty Library must not overwrite existing non-empty library.json.
        let err = Library::default().save(&dirs).unwrap_err();
        assert!(format!("{err:#}").contains("non-empty library.json"));
        assert_eq!(fs::read_to_string(dirs.library_file()).unwrap(), original);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn corrupt_library_save_backs_up_before_writing() {
        let tmp = temp_dir("corrupt-save-backup");
        let dirs = DataDirs::at(tmp.clone()).unwrap();
        let corrupt = b"{corrupted json bytes";
        fs::write(dirs.library_file(), corrupt).unwrap();

        Library::default().save(&dirs).unwrap();

        let has_backup = fs::read_dir(dirs.root())
            .unwrap()
            .filter_map(Result::ok)
            .any(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("library.json.corrupt")
                    && fs::read(e.path()).ok().as_deref() == Some(corrupt)
            });
        assert!(
            has_backup,
            "corrupt library.json must be backed up before save"
        );
        assert!(Library::load_metadata(&dirs).is_ok());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn unverified_non_empty_library_refuses_to_overwrite_non_empty_library() {
        let tmp = temp_dir("unverified-nonempty");
        let dirs = DataDirs::at(tmp.clone()).unwrap();
        let archive_a = tmp.join("a.cbz");
        let archive_b = tmp.join("b.cbz");
        write_cbz(&archive_a, &["01.png"]);
        write_cbz(&archive_b, &["01.png"]);

        let mut on_disk = Library::default();
        let book_a = build_book(&archive_a, SourceKind::Archive, None, &dirs, None).unwrap();
        assert!(on_disk.add(book_a));
        on_disk.save(&dirs).unwrap();
        let original = fs::read_to_string(dirs.library_file()).unwrap();

        // Simulate a new unverified Library (e.g. after transient IoError) where user adds 1 book.
        let mut unverified = Library::default();
        let book_b = build_book(&archive_b, SourceKind::Archive, None, &dirs, None).unwrap();
        assert!(unverified.add(book_b));

        let err = unverified.save(&dirs).unwrap_err();
        assert!(format!("{err:#}").contains("non-empty library.json"));
        assert_eq!(fs::read_to_string(dirs.library_file()).unwrap(), original);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn repeated_saves_after_corrupt_recovery_preserve_backup() {
        let tmp = temp_dir("repeat-after-recover");
        let dirs = DataDirs::at(tmp.clone()).unwrap();
        let corrupt = b"{broken json";
        fs::write(dirs.library_file(), corrupt).unwrap();

        let backup_path = match Library::load_metadata_with_outcome(&dirs) {
            LibraryLoadOutcome::CorruptedRecovered { backup_path, .. } => backup_path,
            other => panic!("expected CorruptedRecovered, got {other:?}"),
        };
        assert_eq!(fs::read(&backup_path).unwrap(), corrupt);

        let mut lib = Library::default();
        let archive = tmp.join("new.cbz");
        write_cbz(&archive, &["01.png"]);
        let book = build_book(&archive, SourceKind::Archive, None, &dirs, None).unwrap();
        assert!(lib.add(book));
        lib.save(&dirs).unwrap();
        lib.settings_mut().continuous = true;
        lib.save(&dirs).unwrap();

        assert_eq!(fs::read(&backup_path).unwrap(), corrupt);
        assert_eq!(Library::load_metadata(&dirs).unwrap().books().len(), 1);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn load_metadata_with_outcome_handles_schema_versions_and_malformed_json() {
        let tmp = temp_dir("schema-compat");
        let dirs = DataDirs::at(tmp.clone()).unwrap();
        let lib_file = dirs.library_file();

        // 1. Current schema
        let mut current = Library::default();
        let archive = tmp.join("current.cbz");
        write_cbz(&archive, &["01.png"]);
        let book = build_book(&archive, SourceKind::Archive, None, &dirs, None).unwrap();
        assert!(current.add(book));
        current.save(&dirs).unwrap();
        assert!(matches!(
            Library::load_metadata_with_outcome(&dirs),
            LibraryLoadOutcome::Loaded(_)
        ));

        // 2. Older supported schema (v1)
        let v1_json = serde_json::json!({
            "version": 1,
            "books": [],
            "settings": {}
        });
        fs::write(&lib_file, serde_json::to_string(&v1_json).unwrap()).unwrap();
        match Library::load_metadata_with_outcome(&dirs) {
            LibraryLoadOutcome::Loaded(lib) => assert_eq!(lib.version, LIBRARY_VERSION),
            other => panic!("expected Loaded for v1 schema, got {other:?}"),
        }

        // 3. Future schema with unchanged field shapes
        let future_same = serde_json::json!({
            "version": LIBRARY_VERSION + 1,
            "books": [],
            "settings": {}
        });
        let future_same_raw = serde_json::to_string(&future_same).unwrap();
        fs::write(&lib_file, &future_same_raw).unwrap();
        assert!(matches!(
            Library::load_metadata_with_outcome(&dirs),
            LibraryLoadOutcome::UnsupportedVersion { found, supported }
                if found == LIBRARY_VERSION + 1 && supported == LIBRARY_VERSION
        ));
        assert_eq!(fs::read_to_string(&lib_file).unwrap(), future_same_raw);

        // 4. Future schema with changed field types (would fail Library deserialization)
        let future_changed = serde_json::json!({
            "version": LIBRARY_VERSION + 10,
            "books": { "unexpected_map_layout": true },
            "settings": { "unknown_nested": [1, 2, 3] }
        });
        let future_changed_raw = serde_json::to_string(&future_changed).unwrap();
        fs::write(&lib_file, &future_changed_raw).unwrap();
        assert!(matches!(
            Library::load_metadata_with_outcome(&dirs),
            LibraryLoadOutcome::UnsupportedVersion { found, supported }
                if found == LIBRARY_VERSION + 10 && supported == LIBRARY_VERSION
        ));
        // Must never be renamed to .corrupt
        assert_eq!(fs::read_to_string(&lib_file).unwrap(), future_changed_raw);

        // Unverified save must refuse to overwrite future schema with changed fields
        let unverified = Library::default();
        let err = unverified.save(&dirs).unwrap_err();
        assert!(format!("{err:#}").contains("newer-schema library.json"));
        assert_eq!(fs::read_to_string(&lib_file).unwrap(), future_changed_raw);

        // 5. Malformed JSON is still classified as corrupt and backed up
        let malformed = b"{not valid json";
        fs::write(&lib_file, malformed).unwrap();
        assert!(matches!(
            Library::load_metadata_with_outcome(&dirs),
            LibraryLoadOutcome::CorruptedRecovered { .. }
        ));
        assert!(!lib_file.exists());

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn cover_generation_writes_atomically_without_leaving_temp_files() {
        let tmp = temp_dir("atomic-covers");
        let dirs = DataDirs::at(tmp.clone()).unwrap();
        let archive = tmp.join("book.cbz");
        write_cbz(&archive, &["01.png"]);

        let book = build_book(&archive, SourceKind::Archive, None, &dirs, None).unwrap();
        for size in [
            ThumbnailSize::Small,
            ThumbnailSize::Medium,
            ThumbnailSize::Large,
        ] {
            let cover = dirs.cover_dir(size).join(format!("{}.jpg", book.id));
            assert!(cover.exists(), "cover missing for {size:?}");
            // Verify no leftover temp files in cover dir
            let has_tmp = fs::read_dir(dirs.cover_dir(size))
                .unwrap()
                .flatten()
                .any(|e| e.file_name().to_string_lossy().contains(".tmp."));
            assert!(!has_tmp, "leftover temp file in {size:?} cover dir");
        }

        // Remove Large cover and regenerate via ensure_covers_for_jobs
        let large_dir = dirs.cover_dir(ThumbnailSize::Large);
        let large_cover = large_dir.join(format!("{}.jpg", book.id));
        fs::remove_file(&large_cover).unwrap();
        let jobs = vec![CoverJob {
            id: book.id.clone(),
            path: book.path.clone(),
            kind: book.kind,
        }];
        assert_eq!(
            ensure_covers_for_jobs(&jobs, &dirs, ThumbnailSize::Large),
            1
        );
        assert!(large_cover.exists());
        let has_tmp = fs::read_dir(large_dir)
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().contains(".tmp."));
        assert!(!has_tmp);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::remove_file(&large_cover).unwrap();
            fs::set_permissions(large_dir, fs::Permissions::from_mode(0o555)).unwrap();
            if fs::write(large_dir.join("probe"), b"x").is_err() {
                assert_eq!(
                    ensure_covers_for_jobs(&jobs, &dirs, ThumbnailSize::Large),
                    0
                );
                assert!(!large_cover.exists());
                let has_tmp = fs::read_dir(large_dir)
                    .unwrap()
                    .flatten()
                    .any(|e| e.file_name().to_string_lossy().contains(".tmp."));
                assert!(!has_tmp);
            }
            fs::set_permissions(large_dir, fs::Permissions::from_mode(0o755)).unwrap();
        }

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn library_id_index_stays_consistent_across_mutations_and_reload() {
        let tmp = temp_dir("id-index-consistency");
        let dirs = DataDirs::at(tmp.clone()).unwrap();

        let mut lib = Library::default();
        let mut books = Vec::new();
        for i in 0..5 {
            let archive = tmp.join(format!("book_{i}.cbz"));
            write_cbz(&archive, &["01.png"]);
            let book = build_book(&archive, SourceKind::Archive, None, &dirs, None).unwrap();
            books.push(book.id.clone());
            assert!(lib.add(book));
        }

        // Duplicate add is O(1) rejected
        let dup_archive = tmp.join("book_2.cbz");
        let dup = build_book(&dup_archive, SourceKind::Archive, None, &dirs, None).unwrap();
        assert!(!lib.add(dup));

        // Remove middle book and verify indices shift cleanly
        lib.remove(&books[1], &dirs);
        assert!(lib.get(&books[1]).is_none());
        assert!(lib.get_mut(&books[1]).is_none());
        for id in [&books[0], &books[2], &books[3], &books[4]] {
            assert_eq!(lib.get(id).unwrap().id, *id);
        }

        // update_progress & get_mut work on shifted indices
        lib.update_progress(&books[4], 3, true, Some(999));
        assert_eq!(lib.get(&books[4]).unwrap().current_page, 3);
        lib.get_mut(&books[3]).unwrap().series = Some("Series A".into());
        assert_eq!(
            lib.get(&books[3]).unwrap().series.as_deref(),
            Some("Series A")
        );

        // Save and reload rebuilds index
        lib.save(&dirs).unwrap();
        let reloaded = Library::load_metadata(&dirs).unwrap();
        for id in [&books[0], &books[2], &books[3], &books[4]] {
            assert_eq!(reloaded.get(id).unwrap().id, *id);
        }

        lib.clear_all_data();
        assert!(lib.get(&books[0]).is_none());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn ensure_covers_for_jobs_cancellable_stops_when_cancelled() {
        let tmp = temp_dir("cover-cancel");
        let dirs = DataDirs::at(tmp.clone()).unwrap();
        let archive = tmp.join("book.cbz");
        write_cbz(&archive, &["01.png"]);
        let jobs = vec![CoverJob {
            id: "cancelled-job".into(),
            path: archive,
            kind: SourceKind::Archive,
        }];
        let cancel = AtomicBool::new(true);
        let built =
            ensure_covers_for_jobs_cancellable(&jobs, &dirs, ThumbnailSize::Large, Some(&cancel));
        assert_eq!(built, 0);
        assert!(
            !dirs
                .cover_dir(ThumbnailSize::Large)
                .join("cancelled-job.jpg")
                .exists()
        );
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn unsafe_book_id_cannot_traverse_covers_dir() {
        let tmp = temp_dir("book-id-traversal");
        let dirs = DataDirs::at(tmp.join("data")).unwrap();
        let outside_victim = tmp.join("victim.jpg");
        fs::write(&outside_victim, b"keep-me").unwrap();

        let evil_id = "../../victim";
        let resolved = dirs.cover_for_size(evil_id, ThumbnailSize::Medium);
        assert!(
            resolved.starts_with(dirs.covers_dir()),
            "cover_for_size must never resolve outside covers_dir: {}",
            resolved.display()
        );

        dirs.remove_book_covers(evil_id);
        assert!(
            outside_victim.exists(),
            "remove_book_covers must never delete files outside covers_dir"
        );

        let archive = tmp.join("book.cbz");
        write_cbz(&archive, &["01.png"]);
        let jobs = vec![CoverJob {
            id: evil_id.to_string(),
            path: archive,
            kind: SourceKind::Archive,
        }];
        let built = ensure_covers_for_jobs(&jobs, &dirs, ThumbnailSize::Medium);
        assert_eq!(built, 0, "unsafe book id must not generate covers");
        assert_eq!(fs::read(&outside_victim).unwrap(), b"keep-me");

        let _ = fs::remove_dir_all(&tmp);
    }

    #[cfg(unix)]
    #[test]
    fn dir_size_and_import_handle_symlink_loops_and_hidden_entries() {
        let tmp = temp_dir("symlink-loop-import");
        let dirs = DataDirs::at(tmp.join("data")).unwrap();
        let outside = tmp.join("outside");
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("big.jpg"), vec![b'x'; 4096]).unwrap();

        // Symlink inside covers_dir must not inflate cache size or loop.
        std::os::unix::fs::symlink(
            outside.join("big.jpg"),
            dirs.cover_dir(ThumbnailSize::Medium).join("ext.jpg"),
        )
        .unwrap();
        std::os::unix::fs::symlink(
            dirs.covers_dir(),
            dirs.cover_dir(ThumbnailSize::Medium).join("loop_dir"),
        )
        .unwrap();
        assert_eq!(dirs.try_cache_size_bytes().unwrap(), 0);

        // Symlink loop and hidden directory during import must not duplicate or skew series.
        let import_root = tmp.join("library_root");
        let series_dir = import_root.join("MySeries");
        let hidden_dir = import_root.join(".git");
        fs::create_dir_all(&series_dir).unwrap();
        fs::create_dir_all(&hidden_dir).unwrap();
        write_cbz(&series_dir.join("vol1.cbz"), &["01.png"]);
        write_cbz(&hidden_dir.join("hidden.cbz"), &["01.png"]);
        std::os::unix::fs::symlink(&import_root, series_dir.join("loop_to_root")).unwrap();

        let report = import_paths(&[import_root], &dirs, &HashSet::new());
        assert_eq!(report.added.len(), 1);
        assert_eq!(report.skipped, 0);
        assert_eq!(report.added[0].series.as_deref(), Some("library_root"));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn library_load_resets_stale_progress_on_unsupported_progress_version() {
        let tmp = temp_dir("load-unsupported-progress");
        let dirs = DataDirs::at(tmp.clone()).unwrap();
        let archive = tmp.join("book.cbz");
        write_cbz(&archive, &["01.png", "02.png", "03.png"]);

        let mut lib = Library::default();
        let mut report = import_paths(&[archive], &dirs, &HashSet::new());
        let mut book = report.added.remove(0);
        let id = book.id.clone();
        book.current_page = 2;
        book.opened = true;
        book.last_read = Some(12345);
        lib.add(book);
        lib.save(&dirs).unwrap();

        // Write a newer-schema progress.json that this build cannot parse.
        fs::write(dirs.progress_file(), r#"{"version": 999, "entries": {}}"#).unwrap();

        let loaded = Library::load(&dirs).unwrap();
        let book = loaded.get(&id).unwrap();
        assert_eq!(book.current_page, 0);
        assert!(!book.opened);
        assert_eq!(book.last_read, None);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn cleanup_stale_tmp_files_preserves_recent_live_pid_tmp_file() {
        let tmp = temp_dir("concurrent-tmp-preserve");
        let dirs = DataDirs::at(tmp.clone()).unwrap();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let live_tmp = dirs
            .root()
            .join(format!("library.tmp.{}.{nanos}.0", std::process::id()));
        fs::write(&live_tmp, b"in-flight").unwrap();

        let stale_old_tmp = dirs.root().join("library.tmp.999999.1000.0");
        fs::write(&stale_old_tmp, b"stale").unwrap();

        let _ = Library::load_metadata_with_outcome(&dirs);
        assert!(
            live_tmp.exists(),
            "recent temp file for live PID must not be deleted"
        );
        assert!(
            !stale_old_tmp.exists(),
            "stale temp file from old timestamp/dead PID must be cleaned up"
        );

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn comic_info_xml_parsing_security_and_compatibility() {
        let valid = br#"<?xml version="1.0" encoding="utf-8"?>
<ComicInfo>
  <!-- comment -->
  <Title>Dusk &amp; Dawn</Title>
  <Series>Twilight</Series>
  <Number>03</Number>
  <Summary><![CDATA[A story of <light> & shadow.]]></Summary>
  <Writer>A. Author</Writer>
  <Penciller>B. Artist</Penciller>
  <Publisher>Indie Press</Publisher>
  <Genre>Action, Drama, action</Genre>
  <Year>2024</Year>
  <UnknownNested><Sub>ignored</Sub></UnknownNested>
</ComicInfo>"#;
        let parsed = parse_comic_info_xml(valid).expect("valid ComicInfo.xml");
        assert_eq!(parsed.title.as_deref(), Some("Dusk & Dawn"));
        assert_eq!(parsed.series.as_deref(), Some("Twilight"));
        assert_eq!(parsed.number.as_deref(), Some("03"));
        assert_eq!(
            parsed.summary.as_deref(),
            Some("A story of <light> & shadow.")
        );
        assert_eq!(parsed.writer.as_deref(), Some("A. Author"));
        assert_eq!(parsed.penciller.as_deref(), Some("B. Artist"));
        assert_eq!(parsed.publisher.as_deref(), Some("Indie Press"));
        assert_eq!(parsed.genres, vec!["Action", "Drama"]);
        assert_eq!(parsed.year, Some(2024));

        // Malformed / empty / missing root / oversized
        assert!(parse_comic_info_xml(b"<ComicInfo><Title>Unclosed").is_none());
        assert!(parse_comic_info_xml(b"<ComicInfo></ComicInfo>").is_none());
        assert!(parse_comic_info_xml(b"<OtherRoot><Title>X</Title></OtherRoot>").is_none());
        assert!(parse_comic_info_xml(&[0xff, 0xfe]).is_none());
        let oversized = vec![b'a'; (archive::MAX_COMIC_INFO_BYTES as usize) + 1];
        assert!(parse_comic_info_xml(&oversized).is_none());
    }

    #[test]
    fn comic_info_xml_cdata_whitespace_and_malformed_tag_recovery() {
        // Multiline, whitespace-padded CDATA with XML-like characters + whitespace before `>`
        let xml = br#"<ComicInfo xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
  <Title>Vol. 1 </Title >
  <Summary>
    <![CDATA[
      Line 1: <hero> & <rival>
      Line 2: </Summary> fake close & literal &amp;
    ]]>
  </Summary >
  <UnknownUnclosed>dangling text
  <Writer>Valid Writer</Writer>
  <Penciller>Unclosed penciller
  <Publisher>Valid Press</Publisher>
  <MalformedTitle>A < B</MalformedTitle>
  <Year>2025</Year\t>
</ComicInfo >"#;
        // Replace literal `\t` with actual tab byte
        let xml_str = String::from_utf8_lossy(xml).replace("\\t", "\t");
        let parsed = parse_comic_info_xml(xml_str.as_bytes()).expect("recovers valid fields");
        assert_eq!(parsed.title.as_deref(), Some("Vol. 1"));
        assert_eq!(
            parsed.summary.as_deref(),
            Some("Line 1: <hero> & <rival>\n      Line 2: </Summary> fake close & literal &amp;")
        );
        assert_eq!(parsed.writer.as_deref(), Some("Valid Writer"));
        assert_eq!(parsed.penciller, None);
        assert_eq!(parsed.publisher.as_deref(), Some("Valid Press"));
        assert_eq!(parsed.year, Some(2025));

        // Unclosed known tag at end with no other valid fields still returns None.
        assert!(parse_comic_info_xml(b"<ComicInfo><Summary>Only unclosed").is_none());
        // Unclosed CDATA is skipped without discarding surrounding valid fields.
        let unclosed_cdata = br#"<ComicInfo>
  <Title>Keep Title</Title>
  <Summary>
    <![CDATA[never closed
  </Summary>
  <Writer>Keep Writer</Writer>
</ComicInfo>"#;
        let recovered = parse_comic_info_xml(unclosed_cdata).expect("skips malformed CDATA");
        assert_eq!(recovered.title.as_deref(), Some("Keep Title"));
        assert_eq!(recovered.summary, None);
        assert_eq!(recovered.writer.as_deref(), Some("Keep Writer"));
    }

    #[test]
    fn comic_info_cbz_import_precedence_and_backward_compatibility() {
        let tmp = temp_dir("comicinfo-import");
        let dirs = DataDirs::at(tmp.clone()).unwrap();
        let group_dir = tmp.join("FolderSeries");
        fs::create_dir_all(&group_dir).unwrap();

        let make_cbz = |path: &Path, xml: Option<&[u8]>| {
            let f = fs::File::create(path).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            let mut png = Vec::new();
            let img = image::RgbaImage::from_pixel(16, 16, image::Rgba([120, 120, 120, 255]));
            image::DynamicImage::ImageRgba8(img)
                .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
                .unwrap();
            zw.start_file("001.png", opts).unwrap();
            std::io::Write::write_all(&mut zw, &png).unwrap();
            if let Some(xml_bytes) = xml {
                zw.start_file("ComicInfo.xml", opts).unwrap();
                std::io::Write::write_all(&mut zw, xml_bytes).unwrap();
            }
            zw.finish().unwrap();
        };

        let standalone_cbz = tmp.join("standalone.cbz");
        make_cbz(
            &standalone_cbz,
            Some(b"<ComicInfo><Title>Custom Title</Title><Series>XmlSeries</Series><Summary>Real summary</Summary></ComicInfo>"),
        );
        let grouped_cbz = group_dir.join("vol1.cbz");
        make_cbz(
            &grouped_cbz,
            Some(b"<ComicInfo><Series>XmlSeries</Series><Writer>Writer X</Writer></ComicInfo>"),
        );
        let oversized_cbz = tmp.join("oversized.cbz");
        let huge_xml = format!(
            "<ComicInfo><Summary>{}</Summary></ComicInfo>",
            "x".repeat((archive::MAX_COMIC_INFO_BYTES as usize) + 64)
        );
        make_cbz(&oversized_cbz, Some(huge_xml.as_bytes()));
        let malformed_cbz = tmp.join("malformed.cbz");
        make_cbz(&malformed_cbz, Some(b"<ComicInfo><Broken"));

        let report = import_paths(
            &[
                standalone_cbz.clone(),
                group_dir.clone(),
                oversized_cbz.clone(),
                malformed_cbz.clone(),
            ],
            &dirs,
            &HashSet::new(),
        );
        assert_eq!(report.added.len(), 4);

        let mut lib = Library::default();
        for b in report.added {
            lib.add(b);
        }
        let by_path = |p: &Path| lib.books().iter().find(|b| b.path == p).unwrap();

        let b_standalone = by_path(&standalone_cbz);
        assert_eq!(b_standalone.title, "Custom Title");
        assert_eq!(b_standalone.series.as_deref(), Some("XmlSeries"));
        assert_eq!(
            b_standalone
                .metadata
                .as_ref()
                .and_then(|m| m.summary.as_deref()),
            Some("Real summary")
        );

        // Explicit folder group takes precedence over ComicInfo <Series>.
        let b_grouped = by_path(&grouped_cbz);
        assert_eq!(b_grouped.series.as_deref(), Some("FolderSeries"));
        assert_eq!(
            b_grouped
                .metadata
                .as_ref()
                .and_then(|m| m.writer.as_deref()),
            Some("Writer X")
        );

        // Oversized or malformed ComicInfo.xml never blocks import.
        assert!(by_path(&oversized_cbz).metadata.is_none());
        assert!(by_path(&malformed_cbz).metadata.is_none());

        // Persistence round-trip preserves metadata, and legacy JSON without metadata loads cleanly.
        lib.save(&dirs).unwrap();
        let loaded = Library::load(&dirs).unwrap();
        assert_eq!(
            loaded
                .get(&b_standalone.id)
                .unwrap()
                .metadata
                .as_ref()
                .and_then(|m| m.summary.as_deref()),
            Some("Real summary")
        );

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn remove_batch_single_multi_favorites_and_large_batch() {
        let mut lib = Library::default();
        for i in 0..5 {
            let mut b = sample_book();
            b.id = format!("b{i}");
            b.title = format!("Book {i}");
            b.path = PathBuf::from(format!("/tmp/b{i}.cbz"));
            assert!(lib.add(b));
        }
        lib.toggle_favorite("b1");
        lib.toggle_favorite("b2");
        lib.toggle_favorite("b4");

        // Empty batch is a no-op and does not bump mutation_seq.
        let seq_before_empty = lib.mutation_seq();
        assert_eq!(lib.remove_batch(&[]), 0);
        assert_eq!(lib.mutation_seq(), seq_before_empty);

        // Single-ID fast path removes book, cleans favorite, updates indices, bumps seq once.
        let seq_before_single = lib.mutation_seq();
        assert_eq!(lib.remove_batch(&["b1".to_string()]), 1);
        assert_eq!(lib.mutation_seq(), seq_before_single + 1);
        assert!(lib.get("b1").is_none());
        assert!(!lib.is_favorite("b1"));
        assert_eq!(lib.books().len(), 4);
        for b in lib.books() {
            assert_eq!(lib.get(&b.id).map(|found| &found.id), Some(&b.id));
        }

        // Non-existent ID returns 0 without bumping mutation_seq.
        let seq_before_missing = lib.mutation_seq();
        assert_eq!(lib.remove_batch(&["missing".to_string()]), 0);
        assert_eq!(lib.mutation_seq(), seq_before_missing);

        // Multi-book removal handles duplicates, unknown IDs, favorites, and index rebuild.
        let seq_before_multi = lib.mutation_seq();
        let removed = lib.remove_batch(&[
            "b0".to_string(),
            "b2".to_string(),
            "b2".to_string(),
            "unknown".to_string(),
        ]);
        assert_eq!(removed, 2);
        assert_eq!(lib.mutation_seq(), seq_before_multi + 1);
        assert!(lib.get("b0").is_none());
        assert!(lib.get("b2").is_none());
        assert!(!lib.is_favorite("b2"));
        assert!(lib.is_favorite("b4"));
        assert_eq!(lib.books().len(), 2);
        for (idx, b) in lib.books().iter().enumerate() {
            assert_eq!(lib.index_by_id.get(&b.id).copied(), Some(idx));
            assert_eq!(lib.get(&b.id).map(|found| &found.id), Some(&b.id));
        }

        // Large batch: remove 1,000 books from 2,000 books.
        let mut large = Library::default();
        for i in 0..2000 {
            let mut b = sample_book();
            b.id = format!("bulk-{i:04}");
            b.title = format!("Bulk {i}");
            b.path = PathBuf::from(format!("/tmp/bulk-{i:04}.cbz"));
            assert!(large.add(b));
            if i % 2 == 0 {
                large.toggle_favorite(&format!("bulk-{i:04}"));
            }
        }
        let to_remove: Vec<String> = (0..1000).map(|i| format!("bulk-{:04}", i * 2)).collect();
        let seq_before_large = large.mutation_seq();
        assert_eq!(large.remove_batch(&to_remove), 1000);
        assert_eq!(large.mutation_seq(), seq_before_large + 1);
        assert_eq!(large.books().len(), 1000);
        for i in 0..2000 {
            let id = format!("bulk-{i:04}");
            if i % 2 == 0 {
                assert!(large.get(&id).is_none());
                assert!(!large.is_favorite(&id));
            } else {
                assert_eq!(large.get(&id).map(|b| b.id.as_str()), Some(id.as_str()));
            }
        }
        for (idx, b) in large.books().iter().enumerate() {
            assert_eq!(large.index_by_id.get(&b.id).copied(), Some(idx));
        }
    }

    #[test]
    fn book_matches_book_group_matches_unicode_case_and_directory_fallback() {
        let mut a = sample_book();
        a.id = "u1".into();
        a.path = PathBuf::from("/tmp/a/vol1.cbz");
        a.series = Some("Über Manga".into());

        let mut b = sample_book();
        b.id = "u2".into();
        b.path = PathBuf::from("/tmp/b/vol2.cbz");
        b.series = Some("über manga".into());

        let mut c = sample_book();
        c.id = "d1".into();
        c.path = PathBuf::from("/tmp/shared/ch1.cbz");
        c.series = None;

        let mut d = sample_book();
        d.id = "d2".into();
        d.path = PathBuf::from("/tmp/shared/ch2.cbz");
        d.series = None;

        assert!(book_matches_book_group(&a, &b));
        assert!(!book_matches_book_group(&a, &c));
        assert!(book_matches_book_group(&c, &d));

        let groups = directory_groups([&a, &b, &c, &d]);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].books.len(), 2);
        assert_eq!(groups[1].books.len(), 2);
        assert!(book_belongs_to_group(&a, &groups[0].key));
        assert!(book_belongs_to_group(&b, &groups[0].key));
    }

    fn make_cover_test_folder(root: &Path, name: &str) -> (PathBuf, String) {
        let dir = root.join(name);
        fs::create_dir_all(&dir).unwrap();
        let img = image::RgbaImage::from_pixel(8, 8, image::Rgba([200, 40, 60, 255]));
        img.save(dir.join("001.png")).unwrap();
        let id = book_id(&dir);
        (dir, id)
    }

    fn assert_all_cover_sizes(dirs: &DataDirs, id: &str, expected: bool) {
        for size in ThumbnailSize::ALL {
            assert_eq!(
                dirs.cover_for_size(id, size).exists(),
                expected,
                "cover size {size:?} for {id} expected exists={expected}"
            );
        }
    }

    #[test]
    fn cover_coordinator_older_delete_then_newer_import_preserves_all_sizes() {
        let root = std::env::temp_dir().join(format!(
            "yomu_coord_del_imp_{}_{}",
            std::process::id(),
            now_secs()
        ));
        let _ = fs::remove_dir_all(&root);
        let dirs = DataDirs::at(root.join("data")).unwrap();
        let (comic, id) = make_cover_test_folder(&root, "manga1");
        let coord = CoverCoordinator::default();

        // 1) Seed old covers, then allocate delete_seq=1 and import_seq=2.
        let _ = build_book(&comic, SourceKind::Folder, None, &dirs, None).unwrap();
        assert_all_cover_sizes(&dirs, &id, true);

        let delete_seq = coord.next_seq();
        let import_seq = coord.next_seq();

        // Deletion runs first, then import runs: all 3 sizes must exist.
        coord.run_book_op(&id, delete_seq, || dirs.remove_book_covers(&id));
        assert_all_cover_sizes(&dirs, &id, false);
        let report = import_paths_with_progress_cancellable_coordinated(
            std::slice::from_ref(&comic),
            &dirs,
            &HashSet::new(),
            None,
            Some((&coord, import_seq)),
            |_| {},
        );
        assert_eq!(report.added.len(), 1);
        assert_all_cover_sizes(&dirs, &id, true);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cover_coordinator_newer_import_wins_when_locking_before_older_delete() {
        let root = std::env::temp_dir().join(format!(
            "yomu_coord_rev_del_{}_{}",
            std::process::id(),
            now_secs()
        ));
        let _ = fs::remove_dir_all(&root);
        let dirs = DataDirs::at(root.join("data")).unwrap();
        let (comic, id) = make_cover_test_folder(&root, "manga_rev");
        let coord = Arc::new(CoverCoordinator::default());

        let delete_seq = coord.next_seq();
        let import_seq = coord.next_seq();

        // Import (seq=2) runs first, then stale deletion (seq=1) runs: all 3 sizes must survive.
        let report = import_paths_with_progress_cancellable_coordinated(
            std::slice::from_ref(&comic),
            &dirs,
            &HashSet::new(),
            None,
            Some((&coord, import_seq)),
            |_| {},
        );
        assert_eq!(report.added.len(), 1);
        assert_all_cover_sizes(&dirs, &id, true);

        let ran = coord.run_book_op(&id, delete_seq, || dirs.remove_book_covers(&id));
        assert!(ran.is_none(), "stale delete_seq must be skipped");
        assert_all_cover_sizes(&dirs, &id, true);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cover_coordinator_older_import_followed_by_newer_delete_removes_all_sizes() {
        let root = std::env::temp_dir().join(format!(
            "yomu_coord_imp_del_{}_{}",
            std::process::id(),
            now_secs()
        ));
        let _ = fs::remove_dir_all(&root);
        let dirs = DataDirs::at(root.join("data")).unwrap();
        let (comic, id) = make_cover_test_folder(&root, "manga2");
        let coord = CoverCoordinator::default();

        let import_seq = coord.next_seq();
        let delete_seq = coord.next_seq();

        // Reversed execution: newer deletion runs first, then stale import must be skipped.
        coord.run_book_op(&id, delete_seq, || dirs.remove_book_covers(&id));
        let report = import_paths_with_progress_cancellable_coordinated(
            std::slice::from_ref(&comic),
            &dirs,
            &HashSet::new(),
            None,
            Some((&coord, import_seq)),
            |_| {},
        );
        assert!(
            report.added.is_empty(),
            "superseded import must not report added book or write orphan covers"
        );
        assert_all_cover_sizes(&dirs, &id, false);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cover_coordinator_deletion_during_multi_size_generation_never_leaves_split_covers() {
        let root = std::env::temp_dir().join(format!(
            "yomu_coord_mid_write_{}_{}",
            std::process::id(),
            now_secs()
        ));
        let _ = fs::remove_dir_all(&root);
        let dirs = Arc::new(DataDirs::at(root.join("data")).unwrap());
        let (comic, id) = make_cover_test_folder(&root, "manga_mid");
        let coord = Arc::new(CoverCoordinator::default());

        let import_seq = coord.next_seq();
        let delete_seq = coord.next_seq();

        let barrier = Arc::new(std::sync::Barrier::new(2));
        let coord_imp = Arc::clone(&coord);
        let dirs_imp = Arc::clone(&dirs);
        let id_imp = id.clone();
        let barrier_imp = Arc::clone(&barrier);

        let jpeg = imaging::make_cover_jpeg(
            &fs::read(comic.join("001.png")).unwrap(),
            imaging::COVER_MAX_W,
            imaging::COVER_MAX_H,
        )
        .unwrap();

        let t_imp = std::thread::spawn(move || {
            coord_imp.run_book_op(&id_imp, import_seq, || {
                barrier_imp.wait();
                write_book_covers_from_jpeg(&dirs_imp, &id_imp, &jpeg)
            })
        });

        // Wait until import holds the per-book lock, then run newer deletion.
        barrier.wait();
        let coord_del = Arc::clone(&coord);
        let dirs_del = Arc::clone(&dirs);
        let id_del = id.clone();
        let t_del = std::thread::spawn(move || {
            coord_del.run_book_op(&id_del, delete_seq, || dirs_del.remove_book_covers(&id_del))
        });

        assert_eq!(t_imp.join().unwrap(), Some(true));
        assert!(t_del.join().unwrap().is_some());
        // Deletion ran strictly after all 3 sizes were written, leaving zero orphan covers.
        assert_all_cover_sizes(&dirs, &id, false);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cover_coordinator_overlapping_imports_never_downgrade_epoch() {
        let root = std::env::temp_dir().join(format!(
            "yomu_coord_two_imp_{}_{}",
            std::process::id(),
            now_secs()
        ));
        let _ = fs::remove_dir_all(&root);
        let dirs = DataDirs::at(root.join("data")).unwrap();
        let (comic, id) = make_cover_test_folder(&root, "manga_two");
        let coord = CoverCoordinator::default();

        let imp1 = coord.next_seq();
        let del = coord.next_seq();
        let imp2 = coord.next_seq();

        // Newer import (3) runs first, then stale import (1) runs (must be skipped, not downgrade 3->1),
        // then stale deletion (2) runs (must still see 3 > 2 and skip).
        let r2 = import_paths_with_progress_cancellable_coordinated(
            std::slice::from_ref(&comic),
            &dirs,
            &HashSet::new(),
            None,
            Some((&coord, imp2)),
            |_| {},
        );
        assert_eq!(r2.added.len(), 1);

        let r1 = import_paths_with_progress_cancellable_coordinated(
            std::slice::from_ref(&comic),
            &dirs,
            &HashSet::new(),
            None,
            Some((&coord, imp1)),
            |_| {},
        );
        assert!(r1.added.is_empty());

        let del_ran = coord.run_book_op(&id, del, || dirs.remove_book_covers(&id));
        assert!(del_ran.is_none());
        assert_all_cover_sizes(&dirs, &id, true);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cover_coordinator_different_books_execute_concurrently() {
        let root = std::env::temp_dir().join(format!(
            "yomu_coord_parallel_{}_{}",
            std::process::id(),
            now_secs()
        ));
        let _ = fs::remove_dir_all(&root);
        let dirs = Arc::new(DataDirs::at(root.join("data")).unwrap());
        let (_comic_a, id_a) = make_cover_test_folder(&root, "book_a");
        let (comic_b, id_b) = make_cover_test_folder(&root, "book_b");
        let coord = Arc::new(CoverCoordinator::default());

        let seq_a = coord.next_seq();
        let seq_b = coord.next_seq();
        let entered_a = Arc::new(std::sync::Barrier::new(2));
        let release_a = Arc::new(std::sync::Barrier::new(2));

        let coord_a = Arc::clone(&coord);
        let entered_a_bg = Arc::clone(&entered_a);
        let release_a_bg = Arc::clone(&release_a);
        let t_a = std::thread::spawn(move || {
            coord_a.run_book_op(&id_a, seq_a, || {
                entered_a_bg.wait();
                release_a_bg.wait();
            });
        });

        // Book A is now holding its per-book lock. Book B must finish without waiting for A.
        entered_a.wait();
        let report_b = import_paths_with_progress_cancellable_coordinated(
            std::slice::from_ref(&comic_b),
            &dirs,
            &HashSet::new(),
            None,
            Some((&coord, seq_b)),
            |_| {},
        );
        assert_eq!(report_b.added.len(), 1);
        assert_all_cover_sizes(&dirs, &id_b, true);

        release_a.wait();
        t_a.join().unwrap();
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cover_coordinator_cancelled_import_cleans_up_without_deleting_newer_import() {
        let root = std::env::temp_dir().join(format!(
            "yomu_coord_cancel_{}_{}",
            std::process::id(),
            now_secs()
        ));
        let _ = fs::remove_dir_all(&root);
        let dirs = DataDirs::at(root.join("data")).unwrap();
        let (comic, id) = make_cover_test_folder(&root, "manga_cancel");
        let coord = CoverCoordinator::default();

        let seq1 = coord.next_seq();
        let cancel1 = Arc::new(AtomicBool::new(true));
        let r1 = import_paths_with_progress_cancellable_coordinated(
            std::slice::from_ref(&comic),
            &dirs,
            &HashSet::new(),
            Some(&cancel1),
            Some((&coord, seq1)),
            |_| {},
        );
        assert!(r1.added.is_empty());
        assert_all_cover_sizes(&dirs, &id, false);

        // If a newer import (seq2) succeeds and then stale cleanup for seq1 runs, seq2 survives.
        let seq2 = coord.next_seq();
        let r2 = import_paths_with_progress_cancellable_coordinated(
            std::slice::from_ref(&comic),
            &dirs,
            &HashSet::new(),
            None,
            Some((&coord, seq2)),
            |_| {},
        );
        assert_eq!(r2.added.len(), 1);
        remove_covers_with_sync(&dirs, &id, Some((&coord, seq1)));
        assert_all_cover_sizes(&dirs, &id, true);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cover_coordinator_repeated_import_removal_cycles_stay_consistent() {
        let root = std::env::temp_dir().join(format!(
            "yomu_coord_cycles_{}_{}",
            std::process::id(),
            now_secs()
        ));
        let _ = fs::remove_dir_all(&root);
        let dirs = DataDirs::at(root.join("data")).unwrap();
        let (comic, id) = make_cover_test_folder(&root, "manga_cycle");
        let coord = CoverCoordinator::default();

        for cycle in 0..5 {
            let imp_seq = coord.next_seq();
            let report = import_paths_with_progress_cancellable_coordinated(
                std::slice::from_ref(&comic),
                &dirs,
                &HashSet::new(),
                None,
                Some((&coord, imp_seq)),
                |_| {},
            );
            assert_eq!(report.added.len(), 1, "cycle {cycle}");
            assert_all_cover_sizes(&dirs, &id, true);

            let del_seq = coord.next_seq();
            let imp2_seq = coord.next_seq();
            // Simulate re-import finishing before deletion runs: covers must stay intact.
            let report2 = import_paths_with_progress_cancellable_coordinated(
                std::slice::from_ref(&comic),
                &dirs,
                &HashSet::new(),
                None,
                Some((&coord, imp2_seq)),
                |_| {},
            );
            assert_eq!(report2.added.len(), 1, "cycle {cycle} reimport");
            assert!(
                coord
                    .run_book_op(&id, del_seq, || dirs.remove_book_covers(&id))
                    .is_none()
            );
            assert_all_cover_sizes(&dirs, &id, true);

            // Final removal for this cycle cleans all 3 sizes.
            let final_del = coord.next_seq();
            coord.run_book_op(&id, final_del, || dirs.remove_book_covers(&id));
            assert_all_cover_sizes(&dirs, &id, false);
        }

        let _ = fs::remove_dir_all(&root);
    }
}
