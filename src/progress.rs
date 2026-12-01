#![forbid(unsafe_code)]

//! Reading progress persistence and sidecar management.
//!
//! Separates high-frequency reading progress updates (current page, opened state, last read timestamp)
//! from static library collection metadata, eliminating full-library serialization and SSD write
//! amplification on page turns.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::library::{DataDirs, Library};

/// Current schema version for `progress.json`.
pub const PROGRESS_VERSION: u32 = 1;

/// Compact reading progress record for a single book.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookProgress {
    /// Zero-based index of the page the reader was last on.
    #[serde(default)]
    pub current_page: usize,
    /// Whether the book has ever been opened.
    #[serde(default)]
    pub opened: bool,
    /// Unix timestamp in seconds when the book was last read.
    #[serde(default)]
    pub last_read: Option<u64>,
}

/// Tracks whether `progress.json` on disk has already been verified or written
/// cleanly in this session, avoiding redundant read+parse checks on every save.
#[derive(Debug, Clone)]
pub(crate) struct VerifiedDiskFlag(pub(crate) Arc<AtomicBool>);

impl Default for VerifiedDiskFlag {
    fn default() -> Self {
        Self(Arc::new(AtomicBool::new(false)))
    }
}

impl PartialEq for VerifiedDiskFlag {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl Eq for VerifiedDiskFlag {}

/// Bounded collection of reading progress records, stored in `progress.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgressStore {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub entries: BTreeMap<String, BookProgress>,
    #[serde(skip)]
    pub mutation_seq: u64,
    #[serde(skip)]
    verified_on_disk: VerifiedDiskFlag,
}

impl Default for ProgressStore {
    fn default() -> Self {
        Self {
            version: PROGRESS_VERSION,
            entries: BTreeMap::new(),
            mutation_seq: 0,
            verified_on_disk: VerifiedDiskFlag::default(),
        }
    }
}

impl ProgressStore {
    /// Create a new, empty progress store.
    pub fn new() -> Self {
        Self::default()
    }

    /// Read-only access to progress records.
    pub fn entries(&self) -> &BTreeMap<String, BookProgress> {
        &self.entries
    }

    /// Number of books with recorded progress.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether any progress records are stored.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Monotonically increasing mutation sequence for dirty tracking.
    pub fn mutation_seq(&self) -> u64 {
        self.mutation_seq
    }

    /// Look up the reading progress for a book by its identifier.
    pub fn get(&self, book_id: &str) -> Option<&BookProgress> {
        self.entries.get(book_id)
    }

    /// Update reading progress for a book.
    ///
    /// Returns `true` if the recorded progress changed (dirty), or `false`
    /// if the existing record was already identical (no-op).
    pub fn set(
        &mut self,
        book_id: &str,
        current_page: usize,
        opened: bool,
        last_read: Option<u64>,
    ) -> bool {
        let new_progress = BookProgress {
            current_page,
            opened,
            last_read,
        };

        if self.entries.get(book_id) == Some(&new_progress) {
            return false;
        }

        self.entries.insert(book_id.to_string(), new_progress);
        self.mutation_seq = self.mutation_seq.wrapping_add(1);
        true
    }

    /// Remove progress for a book (e.g. when removed from the library).
    pub fn remove(&mut self, book_id: &str) -> bool {
        if self.entries.remove(book_id).is_some() {
            self.mutation_seq = self.mutation_seq.wrapping_add(1);
            true
        } else {
            false
        }
    }

    /// Remove progress records for a batch of book identifiers.
    ///
    /// Returns the number of records actually removed.
    pub fn remove_batch<'a, I>(&mut self, book_ids: I) -> usize
    where
        I: IntoIterator<Item = &'a str>,
    {
        let mut count = 0;
        for id in book_ids {
            if self.entries.remove(id).is_some() {
                count += 1;
            }
        }
        if count > 0 {
            self.mutation_seq = self.mutation_seq.wrapping_add(1);
        }
        count
    }

    /// Reset all progress entries (e.g. clear all data).
    pub fn clear(&mut self) {
        if !self.entries.is_empty() {
            self.entries.clear();
            self.mutation_seq = self.mutation_seq.wrapping_add(1);
        }
    }

    /// Populate progress records from a `Library` snapshot (used for migration from `library.json`).
    ///
    /// Also prunes progress records for books that are no longer present in the library,
    /// preventing stale progress resurrection when a canonical path is re-imported.
    pub fn harvest_from_library(&mut self, library: &Library) -> usize {
        let valid_ids: HashSet<&str> = library.books().iter().map(|b| b.id.as_str()).collect();
        let initial_len = self.entries.len();
        self.entries.retain(|id, _| valid_ids.contains(id.as_str()));
        let pruned = initial_len.saturating_sub(self.entries.len());

        let mut upserted = 0;
        let mut reset = 0;
        for book in library.books() {
            if book.opened || book.current_page > 0 || book.last_read.is_some() {
                let next = BookProgress {
                    current_page: book.current_page,
                    opened: book.opened,
                    last_read: book.last_read,
                };
                if self.entries.get(&book.id) != Some(&next) {
                    self.entries.insert(book.id.clone(), next);
                    upserted += 1;
                }
            } else if self.entries.remove(&book.id).is_some() {
                reset += 1;
            }
        }
        if upserted > 0 || pruned > 0 || reset > 0 {
            self.mutation_seq = self.mutation_seq.wrapping_add(1);
        }
        upserted
    }

    /// Overlay all tracked progress records onto the books in `library`.
    pub fn apply_to_library(&self, library: &mut Library) {
        if self.entries.is_empty() {
            return;
        }
        for book in library.books_mut() {
            if let Some(progress) = self.entries.get(&book.id) {
                book.current_page = progress.current_page;
                book.opened = progress.opened;
                book.last_read = progress.last_read;
            }
        }
    }
}

/// Detailed outcome of loading `progress.json` during startup.
#[derive(Debug, PartialEq, Eq)]
pub enum ProgressLoadOutcome {
    /// File loaded cleanly.
    Loaded(ProgressStore),
    /// File does not exist (first run or clean state).
    Missing,
    /// Progress file was corrupted; safely renamed/backed up to `backup_path`.
    CorruptedRecovered {
        backup_path: std::path::PathBuf,
        error: String,
    },
    /// Progress file was corrupted; backup rename failed, original preserved at `file_path`.
    CorruptedBackupFailed {
        file_path: std::path::PathBuf,
        error: String,
        backup_error: String,
    },
    /// Progress file uses a newer schema version than this build supports.
    UnsupportedVersion { found: u32, supported: u32 },
    /// Genuine I/O error reading the progress file (e.g. permission denied).
    IoError(String),
}

/// Find a safe backup path that does not collide with existing backup files.
pub fn find_safe_corrupt_backup_path(file: &std::path::Path) -> std::path::PathBuf {
    let parent = file.parent().unwrap_or(std::path::Path::new("."));
    let stem = file
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("progress.json");
    let primary = parent.join(format!("{stem}.corrupt"));
    if !primary.exists() {
        return primary;
    }

    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let ts_path = parent.join(format!("{stem}.corrupt.{timestamp}"));
    if !ts_path.exists() {
        return ts_path;
    }

    for seq in 1..=1000 {
        let seq_path = parent.join(format!("{stem}.corrupt.{timestamp}.{seq}"));
        if !seq_path.exists() {
            return seq_path;
        }
    }

    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    parent.join(format!("{stem}.corrupt.{nanos}"))
}

/// Safely move a corrupted file to a non-colliding `.corrupt` backup path.
///
/// Prefers atomic `fs::rename`. If `rename` fails, falls back to `fs::copy` +
/// byte-length verification before removing the original file. Any partial or
/// unverified backup is cleaned up before returning `Err` so the original file
/// remains the sole intact copy on disk.
pub(crate) fn backup_corrupt_file(
    file: &std::path::Path,
) -> std::result::Result<std::path::PathBuf, String> {
    let backup = find_safe_corrupt_backup_path(file);
    backup_corrupt_file_with(
        file,
        &backup,
        |src, dst| fs::rename(src, dst),
        |src, dst| fs::copy(src, dst),
        |p| fs::remove_file(p),
    )
    .map(|()| backup)
}

pub(crate) fn backup_corrupt_file_with<FRename, FCopy, FRemove>(
    file: &std::path::Path,
    backup: &std::path::Path,
    rename_fn: FRename,
    copy_fn: FCopy,
    remove_fn: FRemove,
) -> std::result::Result<(), String>
where
    FRename: FnOnce(&std::path::Path, &std::path::Path) -> std::io::Result<()>,
    FCopy: FnOnce(&std::path::Path, &std::path::Path) -> std::io::Result<u64>,
    FRemove: Fn(&std::path::Path) -> std::io::Result<()>,
{
    match rename_fn(file, backup) {
        Ok(()) => Ok(()),
        Err(rename_err) => {
            let expected_len = fs::metadata(file).map(|m| m.len()).map_err(|e| {
                format!("{rename_err}; failed to stat source before fallback copy: {e}")
            })?;
            match copy_fn(file, backup) {
                Ok(copied) if copied == expected_len => {
                    if let Err(remove_err) = remove_fn(file) {
                        let _ = remove_fn(backup);
                        return Err(format!(
                            "{rename_err}; fallback copy succeeded but removing original failed: {remove_err}"
                        ));
                    }
                    Ok(())
                }
                Ok(copied) => {
                    let _ = remove_fn(backup);
                    Err(format!(
                        "{rename_err}; fallback copy incomplete ({copied} != {expected_len} bytes)"
                    ))
                }
                Err(copy_err) => {
                    let _ = remove_fn(backup);
                    Err(format!("{rename_err}; fallback copy failed: {copy_err}"))
                }
            }
        }
    }
}

impl ProgressStore {
    /// Load `progress.json` with an explicit recovery outcome.
    ///
    /// Distinguishes clean loads, missing files, successfully backed up corruption,
    /// failed backup attempts (preserving the original malformed bytes), and genuine I/O errors.
    pub fn load_with_outcome(dirs: &DataDirs) -> ProgressLoadOutcome {
        let file = dirs.progress_file();
        crate::library::cleanup_stale_tmp_files(&file, "progress.tmp.", "progress.json.tmp");

        let text = match fs::read_to_string(&file) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return ProgressLoadOutcome::Missing;
            }
            Err(err) => return ProgressLoadOutcome::IoError(err.to_string()),
        };

        if let Some(version) = crate::library::inspect_schema_version(&text)
            && version > PROGRESS_VERSION
        {
            return ProgressLoadOutcome::UnsupportedVersion {
                found: version,
                supported: PROGRESS_VERSION,
            };
        }

        match serde_json::from_str::<ProgressStore>(&text) {
            Ok(store) => {
                if store.version > PROGRESS_VERSION {
                    return ProgressLoadOutcome::UnsupportedVersion {
                        found: store.version,
                        supported: PROGRESS_VERSION,
                    };
                }
                store.verified_on_disk.0.store(true, Ordering::Release);
                ProgressLoadOutcome::Loaded(store)
            }
            Err(err) => match backup_corrupt_file(&file) {
                Ok(backup_path) => ProgressLoadOutcome::CorruptedRecovered {
                    backup_path,
                    error: err.to_string(),
                },
                Err(backup_error) => ProgressLoadOutcome::CorruptedBackupFailed {
                    file_path: file.clone(),
                    error: err.to_string(),
                    backup_error,
                },
            },
        }
    }

    /// Load `progress.json` from disk.
    ///
    /// If the file does not exist, returns an empty `ProgressStore`.
    /// If corrupted, renames the corrupted file safely without clobbering existing backups,
    /// and returns an error.
    pub fn load(dirs: &DataDirs) -> Result<Self> {
        match Self::load_with_outcome(dirs) {
            ProgressLoadOutcome::Loaded(store) => Ok(store),
            ProgressLoadOutcome::Missing => Ok(Self::default()),
            ProgressLoadOutcome::CorruptedRecovered { backup_path, error } => {
                anyhow::bail!(
                    "progress file was corrupted ({error}) and moved to {}; starting with fresh progress",
                    backup_path.display()
                )
            }
            ProgressLoadOutcome::CorruptedBackupFailed {
                file_path,
                error,
                backup_error,
            } => {
                anyhow::bail!(
                    "progress file was corrupted ({error}) and backup failed ({backup_error}); original file preserved at {}",
                    file_path.display()
                )
            }
            ProgressLoadOutcome::UnsupportedVersion { found, supported } => {
                anyhow::bail!(
                    "progress file uses newer schema version {found} (supported up to {supported})"
                )
            }
            ProgressLoadOutcome::IoError(err) => {
                anyhow::bail!("reading {}: {err}", dirs.progress_file().display())
            }
        }
    }

    /// Write `progress.json` atomically using temp file + fsync + rename + parent dir sync.
    pub fn save(&self, dirs: &DataDirs) -> Result<()> {
        let file = dirs.progress_file();

        // Safety guard: if destination has not yet been verified clean in this session
        // (e.g. failed backup, unsupported version, or transient I/O error on load),
        // never silently overwrite valid/newer data and always back up corrupt data first.
        if !self.verified_on_disk.0.load(Ordering::Acquire) && file.exists() {
            let existing = fs::read_to_string(&file)
                .with_context(|| format!("refusing to overwrite unverified {}", file.display()))?;
            if let Some(version) = crate::library::inspect_schema_version(&existing)
                && version > PROGRESS_VERSION
            {
                anyhow::bail!(
                    "refusing to overwrite newer-schema progress.json (v{version} > v{PROGRESS_VERSION})"
                );
            }
            match serde_json::from_str::<ProgressStore>(&existing) {
                Ok(existing_store) => {
                    if !existing_store.entries.is_empty() {
                        anyhow::bail!(
                            "refusing to overwrite non-empty progress.json at {} after an unverified load",
                            file.display()
                        );
                    }
                }
                Err(_) => {
                    backup_corrupt_file(&file).map_err(|backup_err| {
                        anyhow::anyhow!(
                            "refusing to overwrite corrupt {} before backup succeeds ({backup_err})",
                            file.display()
                        )
                    })?;
                }
            }
        }

        let json = serde_json::to_vec_pretty(self)?;
        Library::write_bytes_atomically(&file, "progress", &json)?;
        self.verified_on_disk.0.store(true, Ordering::Release);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_progress_store_lifecycle_and_dirty_checking() {
        let mut store = ProgressStore::new();
        assert_eq!(store.len(), 0);
        assert!(store.is_empty());
        assert_eq!(store.mutation_seq(), 0);

        // Setting a new book progress returns true (modified)
        assert!(store.set("book_1", 5, true, Some(100)));
        assert_eq!(store.len(), 1);
        assert_eq!(store.mutation_seq(), 1);
        assert_eq!(
            store.get("book_1"),
            Some(&BookProgress {
                current_page: 5,
                opened: true,
                last_read: Some(100),
            })
        );

        // Setting the exact same progress returns false (unchanged, zero dirty mutation)
        assert!(!store.set("book_1", 5, true, Some(100)));
        assert_eq!(store.mutation_seq(), 1);

        // Updating progress returns true
        assert!(store.set("book_1", 6, true, Some(105)));
        assert_eq!(store.mutation_seq(), 2);

        // Removing book returns true
        assert!(store.remove("book_1"));
        assert_eq!(store.len(), 0);
        assert_eq!(store.mutation_seq(), 3);
        assert!(!store.remove("book_1"));
    }

    #[test]
    fn test_first_time_progress_creation() {
        let tmp = std::env::temp_dir().join(format!("yomu-progress-test-1-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let dirs = DataDirs::at(tmp.join("data")).unwrap();
        let progress_file = dirs.progress_file();
        assert!(!progress_file.exists());

        let mut store = ProgressStore::new();
        store.set("manga_alpha", 12, true, Some(1700000000));
        store.save(&dirs).expect("first-time save must succeed");
        assert!(progress_file.exists());

        let loaded = ProgressStore::load(&dirs).expect("load should parse progress.json");
        assert_eq!(loaded.len(), 1);
        assert_eq!(
            loaded.get("manga_alpha"),
            Some(&BookProgress {
                current_page: 12,
                opened: true,
                last_read: Some(1700000000),
            })
        );
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_replacing_existing_progress_file() {
        let tmp = std::env::temp_dir().join(format!("yomu-progress-test-2-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let dirs = DataDirs::at(tmp.join("data")).unwrap();
        let progress_file = dirs.progress_file();

        let mut store = ProgressStore::new();
        store.set("manga_beta", 1, true, Some(100));
        store.save(&dirs).unwrap();

        // Mutate and replace
        store.set("manga_beta", 25, true, Some(200));
        store.save(&dirs).expect("replace save must succeed");

        let loaded = ProgressStore::load(&dirs).unwrap();
        assert_eq!(loaded.get("manga_beta").unwrap().current_page, 25);

        // Ensure no temporary files remained
        let parent = progress_file.parent().unwrap();
        let tmp_files: Vec<_> = fs::read_dir(parent)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("progress.tmp."))
            .collect();
        assert!(
            tmp_files.is_empty(),
            "temporary progress files must be cleaned up"
        );
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_progress_cleanup_stale_temporary_files_on_load() {
        let tmp = std::env::temp_dir().join(format!("yomu-progress-test-3-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let dirs = DataDirs::at(tmp.join("data")).unwrap();
        let progress_file = dirs.progress_file();
        let parent = progress_file.parent().unwrap();
        fs::create_dir_all(parent).unwrap();

        // Simulate leftover temp files from prior interrupted processes
        let stale1 = parent.join("progress.tmp.1234.5678.9");
        let stale2 = parent.join("progress.json.tmp");
        fs::write(&stale1, b"abandoned write 1").unwrap();
        fs::write(&stale2, b"abandoned write 2").unwrap();
        assert!(stale1.exists());
        assert!(stale2.exists());

        // Save a valid progress store
        let mut store = ProgressStore::new();
        store.set("book_gamma", 42, true, None);
        store.save(&dirs).unwrap();

        // Loading should clean up both stale temp files
        let loaded = ProgressStore::load(&dirs).unwrap();
        assert_eq!(loaded.len(), 1);
        assert!(
            !stale1.exists(),
            "stale temp file 1 must be cleaned up on load"
        );
        assert!(
            !stale2.exists(),
            "stale temp file 2 must be cleaned up on load"
        );
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_progress_remove_batch() {
        let mut store = ProgressStore::new();
        store.set("book_a", 10, true, Some(100));
        store.set("book_b", 20, true, Some(200));
        store.set("book_c", 30, true, Some(300));
        assert_eq!(store.len(), 3);

        let removed = store.remove_batch(["book_a", "book_c", "nonexistent"]);
        assert_eq!(removed, 2);
        assert_eq!(store.len(), 1);
        assert!(store.get("book_a").is_none());
        assert!(store.get("book_b").is_some());
        assert!(store.get("book_c").is_none());
    }

    #[test]
    fn test_harvest_prunes_absent_books() {
        let mut store = ProgressStore::new();
        store.set("book_orphan_1", 15, true, Some(100));
        store.set("book_orphan_2", 25, true, Some(200));

        // Create a library with only one book
        let mut library = Library::default();
        let book = crate::library::Book {
            id: "book_present".to_string(),
            title: "Present Book".to_string(),
            series: None,
            path: std::path::PathBuf::from("/tmp/dummy.cbz"),
            kind: crate::archive::SourceKind::Archive,
            page_count: 50,
            current_page: 5,
            opened: true,
            added_at: 100,
            last_read: Some(500),
            marks: std::collections::BTreeMap::new(),
            spread_overrides: std::collections::BTreeMap::new(),
            page_dimensions: std::sync::Arc::default(),
            metadata: None,
        };
        library.add(book);

        assert_eq!(store.len(), 2);
        let count = store.harvest_from_library(&library);
        assert_eq!(count, 1);
        assert_eq!(store.len(), 1);
        assert!(store.get("book_orphan_1").is_none());
        assert!(store.get("book_orphan_2").is_none());
        assert_eq!(store.get("book_present").unwrap().current_page, 5);
    }

    #[test]
    fn test_corrupt_progress_outcome_and_backup_preservation() {
        let tmp =
            std::env::temp_dir().join(format!("yomu-progress-corrupt-1-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let dirs = DataDirs::at(tmp.join("data")).unwrap();
        let file = dirs.progress_file();
        fs::create_dir_all(file.parent().unwrap()).unwrap();

        let malformed_bytes = b"{\"version\": 1, \"entries\": { broken json syntax here";
        fs::write(&file, malformed_bytes).unwrap();

        match ProgressStore::load_with_outcome(&dirs) {
            ProgressLoadOutcome::CorruptedRecovered { backup_path, error } => {
                assert!(backup_path.exists(), "backup file must exist on disk");
                assert_eq!(
                    fs::read(&backup_path).unwrap(),
                    malformed_bytes,
                    "backup must retain exact malformed bytes"
                );
                assert!(!file.exists(), "original file must be moved");
                assert!(!error.is_empty());
            }
            other => panic!("expected CorruptedRecovered, got {other:?}"),
        }
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_corrupt_progress_existing_backup_not_overwritten() {
        let tmp =
            std::env::temp_dir().join(format!("yomu-progress-corrupt-2-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let dirs = DataDirs::at(tmp.join("data")).unwrap();
        let file = dirs.progress_file();
        let parent = file.parent().unwrap();
        fs::create_dir_all(parent).unwrap();

        // 1. Existing pre-existing backup
        let existing_backup = parent.join("progress.json.corrupt");
        let first_corrupt_bytes = b"original corrupt backup bytes";
        fs::write(&existing_backup, first_corrupt_bytes).unwrap();

        // 2. New corrupted progress file
        let second_corrupt_bytes = b"second corrupt file bytes";
        fs::write(&file, second_corrupt_bytes).unwrap();

        // 3. Load with outcome
        match ProgressStore::load_with_outcome(&dirs) {
            ProgressLoadOutcome::CorruptedRecovered { backup_path, .. } => {
                assert_ne!(
                    backup_path, existing_backup,
                    "must not overwrite existing .corrupt backup"
                );
                assert!(backup_path.exists());
                assert_eq!(
                    fs::read(&existing_backup).unwrap(),
                    first_corrupt_bytes,
                    "existing backup must remain untouched"
                );
                assert_eq!(
                    fs::read(&backup_path).unwrap(),
                    second_corrupt_bytes,
                    "new backup must contain second corrupt bytes"
                );
            }
            other => panic!("expected CorruptedRecovered, got {other:?}"),
        }
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_subsequent_save_preserves_unbacked_corrupt_file() {
        let tmp =
            std::env::temp_dir().join(format!("yomu-progress-corrupt-3-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let dirs = DataDirs::at(tmp.join("data")).unwrap();
        let file = dirs.progress_file();
        fs::create_dir_all(file.parent().unwrap()).unwrap();

        let damaged_bytes = b"raw damaged bytes on disk";
        fs::write(&file, damaged_bytes).unwrap();

        // Save a clean store - save must detect damaged bytes and back them up before overwriting
        let mut store = ProgressStore::new();
        store.set("book_x", 10, true, Some(12345));
        store.save(&dirs).expect("save must succeed");

        // Verify the damaged bytes were preserved in a .corrupt backup
        let backup = dirs
            .progress_file()
            .parent()
            .unwrap()
            .join("progress.json.corrupt");
        assert!(
            backup.exists(),
            "backup must be created to preserve damaged bytes"
        );
        assert_eq!(fs::read(&backup).unwrap(), damaged_bytes);

        // Verify the new progress file is valid
        let loaded = ProgressStore::load(&dirs).expect("saved file must be valid");
        assert_eq!(loaded.get("book_x").unwrap().current_page, 10);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn backup_corrupt_file_with_rejects_partial_copy_and_preserves_original() {
        let tmp = std::env::temp_dir().join(format!("yomu-backup-partial-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let src = tmp.join("library.json");
        let backup = tmp.join("library.json.corrupt");
        fs::write(&src, b"1234567890").unwrap();

        let err = backup_corrupt_file_with(
            &src,
            &backup,
            |_, _| Err(std::io::Error::other("simulated cross-device rename")),
            |_, dst| {
                fs::write(dst, b"1234")?;
                Ok(4)
            },
            |p| fs::remove_file(p),
        )
        .unwrap_err();
        assert!(err.contains("incomplete"));
        assert!(!backup.exists(), "partial backup must be cleaned up");
        assert_eq!(fs::read(&src).unwrap(), b"1234567890");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn backup_corrupt_file_with_failed_remove_cleans_up_backup_and_preserves_original() {
        let tmp = std::env::temp_dir().join(format!("yomu-backup-rmfail-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let src = tmp.join("library.json");
        let backup = tmp.join("library.json.corrupt");
        fs::write(&src, b"corrupt-payload").unwrap();

        let err = backup_corrupt_file_with(
            &src,
            &backup,
            |_, _| Err(std::io::Error::other("simulated rename error")),
            |s, dst| fs::copy(s, dst),
            |p| {
                if p == src {
                    Err(std::io::Error::new(
                        std::io::ErrorKind::PermissionDenied,
                        "locked",
                    ))
                } else {
                    fs::remove_file(p)
                }
            },
        )
        .unwrap_err();
        assert!(err.contains("removing original failed"));
        assert!(!backup.exists(), "duplicate backup must be cleaned up");
        assert_eq!(fs::read(&src).unwrap(), b"corrupt-payload");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_progress_missing_file_returns_missing() {
        let tmp = std::env::temp_dir().join(format!("yomu-prog-missing-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let dirs = DataDirs::at(tmp.clone()).unwrap();
        assert_eq!(
            ProgressStore::load_with_outcome(&dirs),
            ProgressLoadOutcome::Missing
        );
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_progress_unverified_save_refuses_to_overwrite_valid_existing_progress() {
        let tmp = std::env::temp_dir().join(format!("yomu-prog-unverified-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let dirs = DataDirs::at(tmp.clone()).unwrap();

        let mut on_disk = ProgressStore::new();
        on_disk.set("book-1", 42, true, Some(1_700_000_000));
        on_disk.save(&dirs).unwrap();
        let original = fs::read_to_string(dirs.progress_file()).unwrap();

        // Empty unverified store (e.g. after transient IoError on startup) must not overwrite disk.
        let unverified_empty = ProgressStore::new();
        let err = unverified_empty.save(&dirs).unwrap_err();
        assert!(format!("{err:#}").contains("non-empty progress.json"));
        assert_eq!(fs::read_to_string(dirs.progress_file()).unwrap(), original);

        // Even a non-empty unverified store must not silently clobber existing progress.
        let mut unverified_partial = ProgressStore::new();
        unverified_partial.set("book-2", 1, true, None);
        let err = unverified_partial.save(&dirs).unwrap_err();
        assert!(format!("{err:#}").contains("non-empty progress.json"));
        assert_eq!(fs::read_to_string(dirs.progress_file()).unwrap(), original);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_progress_future_schema_version_is_unsupported_and_preserved() {
        let tmp = std::env::temp_dir().join(format!("yomu-prog-future-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let dirs = DataDirs::at(tmp.clone()).unwrap();
        let future_json = serde_json::json!({
            "version": PROGRESS_VERSION + 5,
            "entries": {
                "book-1": { "unexpected_shape": [1, 2, 3] }
            }
        });
        let raw = serde_json::to_string_pretty(&future_json).unwrap();
        fs::write(dirs.progress_file(), &raw).unwrap();

        assert_eq!(
            ProgressStore::load_with_outcome(&dirs),
            ProgressLoadOutcome::UnsupportedVersion {
                found: PROGRESS_VERSION + 5,
                supported: PROGRESS_VERSION,
            }
        );
        // Must not be renamed to .corrupt or modified
        assert_eq!(fs::read_to_string(dirs.progress_file()).unwrap(), raw);

        // Unverified save must refuse to overwrite newer schema
        let unverified = ProgressStore::new();
        let err = unverified.save(&dirs).unwrap_err();
        assert!(format!("{err:#}").contains("newer-schema progress.json"));
        assert_eq!(fs::read_to_string(dirs.progress_file()).unwrap(), raw);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[cfg(unix)]
    #[test]
    fn test_progress_permission_denied_load_and_save_preserves_original() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = std::env::temp_dir().join(format!("yomu-prog-perm-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let dirs = DataDirs::at(tmp.clone()).unwrap();

        let mut on_disk = ProgressStore::new();
        on_disk.set("book-1", 15, true, Some(123));
        on_disk.save(&dirs).unwrap();
        let original = fs::read_to_string(dirs.progress_file()).unwrap();

        let file = dirs.progress_file();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();

        // Only run permission assertions if the OS actually enforces mode 000 (e.g. non-root).
        if fs::read_to_string(&file).is_err() {
            assert!(matches!(
                ProgressStore::load_with_outcome(&dirs),
                ProgressLoadOutcome::IoError(_)
            ));
            let mut unverified = ProgressStore::new();
            unverified.set("book-2", 3, true, None);
            let err = unverified.save(&dirs).unwrap_err();
            assert!(format!("{err:#}").contains("refusing to overwrite unverified"));
        }

        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), original);
        let _ = fs::remove_dir_all(&tmp);
    }
}
