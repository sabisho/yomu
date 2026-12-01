//! Root application state, view router, and lifecycle initialization.

#![forbid(unsafe_code)]

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    fs,
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64},
    },
    time::Instant,
};

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{Theme as KitTheme, ThemeConfig, VirtualListScrollHandle};
use gpui_kit::{
    App, AppContext, Context, Entity, FocusHandle, Focusable, Point, RenderImage, ScrollHandle,
    SharedString, Window, px,
};
use yomu::{
    library::{Book, CornerRounding, DataDirs, Library, SortBy, SortDirection, sort_book_indices},
    selection::Selection,
};

use crate::ui;
use crate::ui::overlays::{Overlay, SettingsTab};
use crate::ui::reader::Reader;
use crate::ui::theme::{
    DEFAULT_THEME_NAME, UiColors, built_in_theme, built_in_theme_names, custom_theme_path,
    ensure_custom_theme_file, parse_custom_themes, resolve_theme_name,
};
#[cfg(not(test))]
use crate::ui::theme::{custom_theme_fingerprint, custom_theme_metadata};

#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct CoverSizeState {
    pub(crate) cached_bytes: Option<u64>,
    pub(crate) seq: u64,
    pub(crate) scanning: bool,
    pub(crate) error: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct SortedBooksCache {
    pub(crate) mutation_seq: u64,
    pub(crate) progress_seq: u64,
    pub(crate) books_len: usize,
    pub(crate) sort_by: SortBy,
    pub(crate) sort_direction: SortDirection,
    pub(crate) indices: Vec<usize>,
}

#[derive(Debug, Clone)]
pub(crate) struct CurrentViewOrderCache {
    pub(crate) mutation_seq: u64,
    pub(crate) progress_seq: u64,
    pub(crate) books_len: usize,
    pub(crate) search_query: String,
    pub(crate) sort_by: SortBy,
    pub(crate) sort_direction: SortDirection,
    pub(crate) group_series: bool,
    pub(crate) open_group: Option<String>,
    pub(crate) ids: Rc<[String]>,
    pub(crate) group_count: usize,
}

#[derive(Debug, Clone)]
pub(crate) enum CachedContinueRecent {
    Book {
        index: usize,
    },
    Group {
        key: String,
        name: String,
        count: usize,
        cover_id: String,
        member_ids: std::sync::Arc<[String]>,
    },
}

#[derive(Debug, Clone)]
pub(crate) struct ContinueReadingViewCache {
    pub(crate) mutation_seq: u64,
    pub(crate) progress_seq: u64,
    pub(crate) books_len: usize,
    pub(crate) group_series: bool,
    pub(crate) cols: usize,
    pub(crate) hero_idx: Option<usize>,
    pub(crate) queue_indices: Vec<usize>,
    pub(crate) recent: Vec<CachedContinueRecent>,
}

#[derive(Clone)]
pub(crate) struct SidebarCollectionsCache {
    pub(crate) mutation_seq: u64,
    pub(crate) progress_seq: u64,
    pub(crate) books_len: usize,
    pub(crate) sort: yomu::library::CollectionSort,
    pub(crate) entries: std::rc::Rc<Vec<ui::library_view::SidebarCollectionEntry>>,
    pub(crate) item_sizes: std::rc::Rc<Vec<gpui_kit::Size<gpui_kit::Pixels>>>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ContinueReadingCountCache {
    pub(crate) mutation_seq: u64,
    pub(crate) progress_seq: u64,
    pub(crate) books_len: usize,
    pub(crate) count: usize,
}

/// How far `j`/`k`/`h`/`l` scroll, in logical pixels.
pub const LINE_STEP: f32 = 64.0;
/// A wheel notch scrolls this many pixels (and is one zoom step with Ctrl).
pub const WHEEL_LINE: f32 = 96.0;
/// Slack when deciding whether the page is already scrolled to its edge.
pub const EDGE_EPS: f32 = 1.0;
/// Mouse travel before a press counts as a drag instead of a click.
pub const DRAG_THRESHOLD: f32 = 4.0;
pub const HUD_SECS: u64 = 2;

#[derive(Clone, Copy)]
pub enum Side {
    Left,
    Right,
}

pub enum ImportEvent {
    Book(Book),
    Finished(yomu::library::ImportReport),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NavDestination {
    Section(ui::sidebar::SidebarSection),
    Group { key: String, name: String },
    Details(String),
}

pub use crate::ui::reader::ReaderScrollHandle;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LibraryFocus {
    Book(String),
    Group(String),
}

pub struct Yomu {
    pub(crate) focus_handle: FocusHandle,
    pub(crate) dirs: Arc<DataDirs>,
    pub(crate) library: Library,
    pub(crate) colors: UiColors,
    pub(crate) custom_themes: HashMap<String, Rc<ThemeConfig>>,
    #[cfg_attr(test, allow(dead_code))]
    pub(crate) custom_theme_path: PathBuf,
    pub(crate) reader: Option<Reader>,
    /// Images that are no longer shown. Their GPU textures are freed on the next render,
    /// because that is where we have access to the `Window`.
    pub(crate) garbage: Vec<Arc<RenderImage>>,
    pub(crate) cover_cache: Entity<crate::ui::cover_cache::BoundedCoverCache>,
    pub(crate) toast: Option<SharedString>,
    pub(crate) pending_startup_toast: Option<SharedString>,
    pub(crate) toast_seq: u64,
    pub(crate) hud: Option<SharedString>,
    pub(crate) hud_seq: u64,
    pub(crate) importing: bool,
    pub(crate) imported_count: usize,
    pub(crate) import_cancel: Option<Arc<AtomicBool>>,
    pub(crate) cover_gen_cancel: Option<Arc<AtomicBool>>,
    pub(crate) missing_book_ids: HashSet<String>,
    pub(crate) system_dark: bool,
    /// When the previous animated frame was drawn; `None` while nothing is animating.
    pub(crate) last_frame: Option<Instant>,
    /// Smoothed frame interval for display vsync scheduling jitter mitigation.
    pub(crate) dt_smoothed: Option<f32>,
    /// Tests drive the animation clock by hand instead of using real time.
    #[cfg(test)]
    pub frame_dt: Option<f32>,
    /// Mirrors GPUI Kit's active `Dialog` / `AlertDialog` stack so `Yomu::on_key` /
    /// `on_overlay_key` can synchronously intercept and route modal shortcuts (`Esc`, `Enter`,
    /// `y`/`n`/`q`, `?`, `1`–`6`), track nested Settings return (`confirm_return_to_settings`),
    /// and dispatch `confirm_accept` / `save_series_dialog` without async dialog queries.
    pub(crate) overlay: Option<Overlay>,
    pub(crate) confirm_return_to_settings: bool,
    pub(crate) settings_tab: SettingsTab,
    pub(crate) overlay_closed_at: Option<Instant>,
    /// Books picked for bulk actions in the library.
    pub(crate) selection: Selection,
    /// Keyboard-focused item (book or group) in the active library view.
    pub(crate) focused_library_item: Option<LibraryFocus>,
    /// Transient library filter; it is not part of persisted reader settings.
    pub(crate) search_query: String,
    pub(crate) search_active: bool,
    pub(crate) search_input: Option<Entity<InputState>>,
    pub(crate) open_group: Option<String>,
    /// Which background appearance the window currently has (`None` before the first frame).
    pub(crate) decode_admission: Arc<yomu::pagecache::DecodeAdmissionController>,
    pub(crate) applied_opaque: Option<bool>,
    pub(crate) library_scroll: VirtualListScrollHandle,
    pub(crate) group_scroll: VirtualListScrollHandle,
    pub(crate) collections_scroll: VirtualListScrollHandle,
    pub(crate) continue_reading_scroll: ScrollHandle,
    pub(crate) details_scroll: ScrollHandle,
    pub(crate) settings_scroll: ScrollHandle,
    pub(crate) reader_scroll_sync: Rc<Cell<Option<f32>>>,
    pub(crate) library_scroll_controller: ui::scroll::PlatformScrollController,
    pub(crate) library_stillness_seq: u64,
    pub(crate) collections_scroll_controller: ui::scroll::PlatformScrollController,
    pub(crate) collections_stillness_seq: u64,
    pub(crate) reader_stillness_timer_active: bool,
    pub(crate) reader_swipe_timer_active: bool,
    pub(crate) reader_header_menu_mask: u8,
    pub(crate) library_pinch_scale: f32,
    pub(crate) view_back_swipe: yomu::motion::HorizontalSwipe,
    pub(crate) view_back_swipe_timer_active: bool,
    pub(crate) cursor_pos: Option<(f32, f32)>,
    pub(crate) save_seq: u64,
    pub(crate) last_saved_seq: Arc<AtomicU64>,
    pub(crate) write_lock: Arc<Mutex<()>>,
    pub(crate) save_pending: bool,
    pub(crate) save_pending_since: Option<Instant>,
    pub(crate) last_saved_library_mutation_seq: Arc<AtomicU64>,
    pub(crate) library_saved_once: Arc<AtomicBool>,
    pub(crate) progress: yomu::progress::ProgressStore,
    pub(crate) progress_seq: u64,
    pub(crate) last_saved_progress_seq: Arc<AtomicU64>,
    pub(crate) progress_write_lock: Arc<Mutex<()>>,
    pub(crate) progress_save_pending: bool,
    pub(crate) progress_save_pending_since: Option<Instant>,
    pub(crate) save_error_notified: bool,
    pub(crate) progress_save_error_notified: bool,
    pub(crate) is_quitting: bool,
    // Two-pane redesign fields:
    pub(crate) active_section: ui::sidebar::SidebarSection,
    pub(crate) active_view: ui::sidebar::MainView,
    pub(crate) selected_book_id: Option<String>,
    pub(crate) details_tab_index: usize,
    pub(crate) details_synopsis_expanded: bool,
    pub(crate) nav_history: Vec<NavDestination>,
    pub(crate) nav_history_idx: usize,
    pub(crate) view_mode_grid: bool,
    pub(crate) sidebar_collapsed: bool,
    pub(crate) narrow_window: bool,
    pub(crate) narrow_sidebar_open: bool,
    pub vim_cli_override: bool,
    pub(crate) details_cover_checked: Option<String>,
    pub(crate) details_cover_available: bool,
    pub(crate) details_cover_seq: u64,
    pub(crate) cover_size: CoverSizeState,
    pub(crate) sorted_books_cache: RefCell<Option<SortedBooksCache>>,
    pub(crate) current_view_order_cache: RefCell<Option<CurrentViewOrderCache>>,
    pub(crate) continue_reading_count_cache: RefCell<Option<ContinueReadingCountCache>>,
    pub(crate) continue_reading_view_cache: RefCell<Option<ContinueReadingViewCache>>,
    pub(crate) library_row_cache: RefCell<ui::library_view::LibraryRowCache>,
    pub(crate) sidebar_collections_cache: RefCell<Option<SidebarCollectionsCache>>,
    #[cfg(test)]
    pub(crate) last_context_menu_book: Option<String>,
    pub(crate) window_handle: gpui_kit::AnyWindowHandle,
}

impl Yomu {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let dirs = DataDirs::new().expect("cannot create the yomu data directory");
        Self::with_dirs(dirs, window, cx)
    }

    pub fn with_dirs(dirs: DataDirs, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let _ = yomu::pagecache::system_memory_budget();
        let dirs = Arc::new(dirs);
        let (mut library, lib_toast) = match Library::load_metadata(&dirs) {
            Ok(library) => (library, None),
            Err(err) => (Library::default(), Some(format!("{err:#}"))),
        };
        let (progress, prog_toast) = match yomu::progress::ProgressStore::load_with_outcome(&dirs) {
            yomu::progress::ProgressLoadOutcome::Loaded(store) => {
                store.apply_to_library(&mut library);
                (store, None)
            }
            yomu::progress::ProgressLoadOutcome::Missing => {
                let mut store = yomu::progress::ProgressStore::new();
                let mut migration_toast = None;
                if store.harvest_from_library(&library) > 0
                    && let Err(err) = store.save(&dirs)
                {
                    migration_toast = Some(format!("Failed to save migrated progress: {err:#}"));
                }
                store.apply_to_library(&mut library);
                (store, migration_toast)
            }
            yomu::progress::ProgressLoadOutcome::CorruptedRecovered { backup_path, .. } => {
                library.reset_reading_progress();
                let store = yomu::progress::ProgressStore::new();
                let backup_name = backup_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("backup");
                let msg = format!(
                    "Reading progress was corrupted and backed up to “{backup_name}”. Reading progress has been reset."
                );
                (store, Some(msg))
            }
            yomu::progress::ProgressLoadOutcome::CorruptedBackupFailed {
                file_path,
                backup_error,
                ..
            } => {
                library.reset_reading_progress();
                let store = yomu::progress::ProgressStore::new();
                let file_name = file_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("progress.json");
                let msg = format!(
                    "Reading progress was corrupted and could not be backed up ({backup_error}). Original preserved at “{file_name}”. Reading progress has been reset."
                );
                (store, Some(msg))
            }
            yomu::progress::ProgressLoadOutcome::UnsupportedVersion { found, supported } => {
                library.reset_reading_progress();
                let store = yomu::progress::ProgressStore::new();
                let msg = format!(
                    "Reading progress uses a newer format (v{found} > v{supported}) and cannot be loaded."
                );
                (store, Some(msg))
            }
            yomu::progress::ProgressLoadOutcome::IoError(err) => {
                library.reset_reading_progress();
                let store = yomu::progress::ProgressStore::new();
                let msg = format!("Failed to read reading progress: {err}");
                (store, Some(msg))
            }
        };
        let toast = match (lib_toast, prog_toast) {
            (Some(l), Some(p)) => Some(SharedString::from(format!("{l}\n{p}"))),
            (Some(l), None) => Some(SharedString::from(l)),
            (None, Some(p)) => Some(SharedString::from(p)),
            (None, None) => None,
        };
        let custom_theme_path = custom_theme_path(&dirs).unwrap_or_else(|error| {
            eprintln!("yomu: cannot determine custom theme path: {error:#}");
            dirs.library_file()
                .parent()
                .unwrap_or(std::path::Path::new("."))
                .join("themes.toml")
        });
        let mut custom_themes = HashMap::new();
        match ensure_custom_theme_file(&custom_theme_path).and_then(|()| {
            let contents = fs::read_to_string(&custom_theme_path)?;
            let built_in_names = built_in_theme_names(cx);
            parse_custom_themes(&contents, &built_in_names)
        }) {
            Ok(themes) => custom_themes = themes,
            Err(error) => eprintln!("yomu: custom theme file error: {error:#}"),
        }
        let system_dark = true;
        let scheme = library.settings().color_scheme.clone();
        let mode = library.settings().theme_mode;
        let resolved = resolve_theme_name(&scheme, mode, system_dark, &custom_themes);
        let selected_theme = resolved.as_str();
        let selected_config = custom_themes
            .get(selected_theme)
            .cloned()
            .or_else(|| built_in_theme(selected_theme));
        if let Some(config) = selected_config {
            KitTheme::update(cx, |theme| ui::theme::apply_theme_config(theme, &config));
        } else if selected_theme != DEFAULT_THEME_NAME
            && let Some(config) = built_in_theme(DEFAULT_THEME_NAME)
        {
            KitTheme::update(cx, |theme| ui::theme::apply_theme_config(theme, &config));
        }
        Self::apply_corner_rounding(library.settings().corner_rounding, cx);
        let mut colors = UiColors::from_app(cx);
        colors.widget_opacity = library.settings().opacity;
        let view_mode_grid = library.settings().view_mode_grid;

        // Clean up obsolete tracking persistence file if present
        let obsolete_tracking_file = dirs.root().join("anilist.json");
        if obsolete_tracking_file.exists() {
            let _ = std::fs::remove_file(obsolete_tracking_file);
        }

        let initial_mutation_seq = library.mutation_seq();
        let library_saved_once = dirs.library_file().exists();

        let search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search title, path, or series…"));
        cx.subscribe(
            &search_input,
            |this, input, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    this.search_query = input.read(cx).value().to_string();
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => {
                    this.deactivate_search_without_window(cx);
                }
                _ => {}
            },
        )
        .detach();

        let state = Self {
            focus_handle: cx.focus_handle(),
            dirs,
            library,
            colors,
            custom_themes,
            custom_theme_path,
            reader: None,
            decode_admission: Arc::new(yomu::pagecache::DecodeAdmissionController::for_system()),
            garbage: Vec::new(),
            cover_cache: crate::ui::cover_cache::BoundedCoverCache::new(
                crate::ui::cover_cache::DEFAULT_COVER_CACHE_CAPACITY,
                cx,
            ),
            pending_startup_toast: toast.clone(),
            toast,
            toast_seq: 0,
            hud: None,
            hud_seq: 0,
            importing: false,
            imported_count: 0,
            import_cancel: None,
            cover_gen_cancel: None,
            missing_book_ids: HashSet::new(),
            system_dark,
            last_frame: None,
            dt_smoothed: None,
            #[cfg(test)]
            frame_dt: None,
            overlay: None,
            confirm_return_to_settings: false,
            settings_tab: SettingsTab::Appearance,
            overlay_closed_at: None,
            selection: Selection::new(),
            focused_library_item: None,
            search_query: String::new(),
            search_active: false,
            search_input: Some(search_input),
            open_group: None,
            applied_opaque: None,
            library_scroll: VirtualListScrollHandle::new(),
            group_scroll: VirtualListScrollHandle::new(),
            collections_scroll: VirtualListScrollHandle::new(),
            continue_reading_scroll: ScrollHandle::new(),
            details_scroll: ScrollHandle::new(),
            settings_scroll: ScrollHandle::new(),
            reader_scroll_sync: Rc::new(Cell::new(None)),
            library_scroll_controller: ui::scroll::PlatformScrollController::new(),
            library_stillness_seq: 0,
            collections_scroll_controller: ui::scroll::PlatformScrollController::new(),
            collections_stillness_seq: 0,
            reader_stillness_timer_active: false,
            reader_swipe_timer_active: false,
            reader_header_menu_mask: 0,
            library_pinch_scale: 1.0,
            view_back_swipe: yomu::motion::HorizontalSwipe::new(),
            view_back_swipe_timer_active: false,
            cursor_pos: None,
            save_seq: 0,
            last_saved_seq: Arc::new(AtomicU64::new(0)),
            write_lock: Arc::new(Mutex::new(())),
            save_pending: false,
            save_pending_since: None,
            last_saved_library_mutation_seq: Arc::new(AtomicU64::new(initial_mutation_seq)),
            library_saved_once: Arc::new(AtomicBool::new(library_saved_once)),
            progress,
            progress_seq: 0,
            last_saved_progress_seq: Arc::new(AtomicU64::new(0)),
            progress_write_lock: Arc::new(Mutex::new(())),
            progress_save_pending: false,
            progress_save_pending_since: None,
            save_error_notified: false,
            progress_save_error_notified: false,
            is_quitting: false,
            active_section: ui::sidebar::SidebarSection::ContinueReading,
            active_view: ui::sidebar::MainView::ContinueReading,
            selected_book_id: None,
            details_tab_index: 0,
            details_synopsis_expanded: false,
            nav_history: vec![NavDestination::Section(
                ui::sidebar::SidebarSection::ContinueReading,
            )],
            nav_history_idx: 0,
            view_mode_grid,
            sidebar_collapsed: false,
            narrow_window: false,
            narrow_sidebar_open: false,
            vim_cli_override: false,
            details_cover_checked: None,
            details_cover_available: true,
            details_cover_seq: 0,
            cover_size: CoverSizeState::default(),
            sorted_books_cache: RefCell::new(None),
            current_view_order_cache: RefCell::new(None),
            continue_reading_count_cache: RefCell::new(None),
            continue_reading_view_cache: RefCell::new(None),
            library_row_cache: RefCell::new(ui::library_view::LibraryRowCache::default()),
            sidebar_collections_cache: RefCell::new(None),
            #[cfg(test)]
            last_context_menu_book: None,
            window_handle: window.window_handle(),
        };

        // Permanently ensure native animations are enabled in the GPUI runtime.
        cx.set_reduce_motion(false);

        #[cfg(not(test))]
        state.watch_custom_theme_file(cx);

        state
    }

    pub fn apply_corner_rounding(rounding: CornerRounding, cx: &mut App) {
        KitTheme::update(cx, |theme| {
            theme.radius = px(rounding.radius_pixels());
            theme.radius_lg = px(rounding.radius_lg_pixels());
        });
    }

    pub fn is_vim_enabled(&self) -> bool {
        if self.vim_cli_override {
            return true;
        }
        self.library.settings().vim_mode
    }

    /// Check cover availability on disk for the manga details inspector off the UI thread.
    ///
    /// Monotonically tracks `details_cover_seq` and validates that `selected_book_id` still
    /// matches before updating cached state.
    pub(crate) fn check_details_cover(&mut self, book_id: &str, cx: &mut Context<Self>) {
        if self.is_quitting {
            return;
        }
        if self.details_cover_checked.as_deref() == Some(book_id) {
            return;
        }
        self.details_cover_checked = Some(book_id.to_string());
        self.details_cover_available = true;
        self.details_cover_seq += 1;
        let seq = self.details_cover_seq;
        let book_id = book_id.to_string();
        let cover_path = self.dirs.cover(&book_id);
        cx.spawn(async move |this, cx| {
            let exists = cx
                .background_executor()
                .spawn(async move { cover_path.exists() })
                .await;
            let _ = this
                .update(cx, |this, cx| {
                    if this.details_cover_seq == seq
                        && this.selected_book_id.as_deref() == Some(&book_id)
                        && !this.is_quitting
                        && this.details_cover_available != exists
                    {
                        this.details_cover_available = exists;
                        cx.notify();
                    }
                })
                .ok();
        })
        .detach();
    }

    pub(crate) fn set_sort_mode(&mut self, by: SortBy, dir: SortDirection, cx: &mut Context<Self>) {
        if self.library.settings().sort_by == by && self.library.settings().sort_direction == dir {
            return;
        }
        self.library.settings_mut().sort_by = by;
        self.library.settings_mut().sort_direction = dir;
        *self.sorted_books_cache.borrow_mut() = None;
        self.save_library(cx);
        cx.notify();
    }

    pub(crate) fn get_sorted_books(&self) -> Vec<&Book> {
        let all_books = self.library.books();
        let sort_by = self.library.settings().sort_by;
        let sort_direction = self.library.settings().sort_direction;

        if sort_by == SortBy::Default && sort_direction == SortDirection::Ascending {
            return all_books.iter().collect();
        }

        let mutation_seq = self.library.mutation_seq();
        let effective_progress_seq = if matches!(sort_by, SortBy::LastRead | SortBy::Progress) {
            self.progress_seq
        } else {
            0
        };

        let mut cache = self.sorted_books_cache.borrow_mut();
        let needs_recompute = match cache.as_ref() {
            Some(c) => {
                c.mutation_seq != mutation_seq
                    || c.progress_seq != effective_progress_seq
                    || c.books_len != all_books.len()
                    || c.sort_by != sort_by
                    || c.sort_direction != sort_direction
            }
            None => true,
        };

        let cached = if needs_recompute {
            let indices = sort_book_indices(all_books, sort_by, sort_direction);
            cache.insert(SortedBooksCache {
                mutation_seq,
                progress_seq: effective_progress_seq,
                books_len: all_books.len(),
                sort_by,
                sort_direction,
                indices,
            })
        } else if let Some(cached) = cache.as_ref() {
            cached
        } else {
            return Vec::new();
        };

        cached.indices.iter().map(|&idx| &all_books[idx]).collect()
    }

    pub fn activate_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_active = true;
        if let Some(input) = &self.search_input {
            let focus_handle = input.read(cx).focus_handle(cx);
            window.focus(&focus_handle, cx);
        }
        cx.notify();
    }

    pub fn deactivate_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_active = false;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    pub fn deactivate_search_without_window(&mut self, cx: &mut Context<Self>) {
        self.search_active = false;
        let focus = self.focus_handle.clone();
        let _ = self.window_handle.update(cx, |_, window, cx| {
            window.focus(&focus, cx);
        });
        cx.notify();
    }

    pub fn navigate_to(&mut self, view: ui::sidebar::MainView, cx: &mut Context<Self>) {
        let dest = match view {
            ui::sidebar::MainView::ContinueReading => {
                NavDestination::Section(ui::sidebar::SidebarSection::ContinueReading)
            }
            ui::sidebar::MainView::AllManga => {
                NavDestination::Section(ui::sidebar::SidebarSection::AllManga)
            }
            ui::sidebar::MainView::Details(id) => NavDestination::Details(id),
        };
        self.navigate_to_dest(dest, cx);
    }

    pub fn navigate_to_dest(&mut self, dest: NavDestination, cx: &mut Context<Self>) {
        if let Some(current) = self.nav_history.get(self.nav_history_idx)
            && current == &dest
        {
            self.apply_destination(&dest, cx);
            return;
        }
        if self.nav_history_idx + 1 < self.nav_history.len() {
            self.nav_history.truncate(self.nav_history_idx + 1);
        }
        self.nav_history.push(dest.clone());
        self.nav_history_idx = self.nav_history.len() - 1;
        self.apply_destination(&dest, cx);
    }

    pub fn apply_destination(&mut self, dest: &NavDestination, cx: &mut Context<Self>) {
        match dest {
            NavDestination::Section(sec) => {
                self.open_group = None;
                self.active_section = *sec;
                self.active_view = match sec {
                    ui::sidebar::SidebarSection::ContinueReading => {
                        ui::sidebar::MainView::ContinueReading
                    }
                    ui::sidebar::SidebarSection::AllManga => ui::sidebar::MainView::AllManga,
                };
            }
            NavDestination::Group { key, .. } => {
                self.open_group = Some(key.clone());
                self.active_section = ui::sidebar::SidebarSection::AllManga;
                self.active_view = ui::sidebar::MainView::AllManga;
            }
            NavDestination::Details(id) => {
                self.selected_book_id = Some(id.clone());
                self.active_view = ui::sidebar::MainView::Details(id.clone());
                self.check_details_cover(id, cx);
            }
        }
        self.library_scroll_controller.reset();
        cx.notify();
    }

    pub fn is_narrow_window(window: &Window) -> bool {
        window.viewport_size().width < px(720.)
    }

    pub fn is_sidebar_collapsed(&self, window: &Window) -> bool {
        if Self::is_narrow_window(window) {
            !self.narrow_sidebar_open
        } else {
            self.sidebar_collapsed
        }
    }

    pub fn set_collection_sort(
        &mut self,
        sort: yomu::library::CollectionSort,
        cx: &mut Context<Self>,
    ) {
        if self.is_quitting {
            return;
        }
        if self.library.settings().collection_sort == sort {
            return;
        }
        self.library.settings_mut().collection_sort = sort;
        self.sidebar_collections_cache.borrow_mut().take();
        self.save_library(cx);
        cx.notify();
    }

    pub(crate) fn ensure_sidebar_collections_cache(&self) -> SidebarCollectionsCache {
        let mutation_seq = self.library.mutation_seq();
        let progress_seq = self.progress_seq;
        let books = self.library.books();
        let books_len = books.len();
        let sort = self.library.settings().collection_sort;

        if let Some(cached) = self.sidebar_collections_cache.borrow().as_ref()
            && cached.mutation_seq == mutation_seq
            && cached.progress_seq == progress_seq
            && cached.books_len == books_len
            && cached.sort == sort
        {
            return cached.clone();
        }

        let entries = ui::library_view::build_sidebar_collections(books, sort);
        let item_sizes = std::rc::Rc::new(vec![gpui_kit::size(px(216.), px(32.)); entries.len()]);
        let cached = SidebarCollectionsCache {
            mutation_seq,
            progress_seq,
            books_len,
            sort,
            entries: std::rc::Rc::new(entries),
            item_sizes,
        };
        *self.sidebar_collections_cache.borrow_mut() = Some(cached.clone());
        cached
    }

    pub fn current_scroll_handle(&self) -> ScrollHandle {
        if matches!(self.overlay, Some(Overlay::Settings)) {
            return self.settings_scroll.clone();
        }
        if self.open_group.is_some() {
            self.group_scroll.base_handle().clone()
        } else {
            match self.active_view {
                ui::sidebar::MainView::ContinueReading => self.continue_reading_scroll.clone(),
                ui::sidebar::MainView::AllManga => self.library_scroll.base_handle().clone(),
                ui::sidebar::MainView::Details(_) => self.details_scroll.clone(),
            }
        }
    }

    pub fn is_current_view_scrolled(&self) -> bool {
        self.current_scroll_handle().offset().y < px(-2.0)
    }

    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        if self.is_quitting || self.overlay.is_some() || self.reader.is_some() {
            return;
        }
        if self.narrow_window {
            self.narrow_sidebar_open = !self.narrow_sidebar_open;
        } else {
            self.sidebar_collapsed = !self.sidebar_collapsed;
        }
        cx.notify();
    }

    pub fn navigate_back(&mut self, cx: &mut Context<Self>) {
        if self.nav_history_idx > 0 {
            self.nav_history_idx -= 1;
            let dest = self.nav_history[self.nav_history_idx].clone();
            self.apply_destination(&dest, cx);
        } else if self.open_group.is_some() {
            self.open_group = None;
            self.group_scroll.set_offset(Point::default());
            cx.notify();
        }
    }

    #[cfg(test)]
    pub fn navigate_forward(&mut self, cx: &mut Context<Self>) {
        if self.nav_history_idx + 1 < self.nav_history.len() {
            self.nav_history_idx += 1;
            let dest = self.nav_history[self.nav_history_idx].clone();
            self.apply_destination(&dest, cx);
        }
    }

    /// Watch the generated custom theme file so Noctalia palette changes apply without a manual
    /// reload. Metadata check (len, mtime, inode) avoids reading or hashing the file while unchanged.
    #[cfg(not(test))]
    pub fn watch_custom_theme_file(&self, cx: &mut Context<Self>) {
        let path = self.custom_theme_path.clone();
        cx.spawn(async move |this, cx| {
            let mut last_meta = custom_theme_metadata(&path);
            let mut last_hash = custom_theme_fingerprint(&path);
            loop {
                let Ok(is_quitting) = this.read_with(cx, |this, _| this.is_quitting) else {
                    break;
                };
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(5000))
                    .await;
                if is_quitting {
                    continue;
                }

                let check_path = path.clone();
                let next_meta = cx
                    .background_executor()
                    .spawn(async move { custom_theme_metadata(&check_path) })
                    .await;

                // While metadata is unchanged, do NOT perform synchronous or asynchronous file reads.
                if next_meta == last_meta {
                    continue;
                }

                // Noctalia may replace the file atomically; debounce until the new contents
                // remain stable so a partial write is never applied.
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(200))
                    .await;

                let check_path = path.clone();
                let stable_meta = cx
                    .background_executor()
                    .spawn(async move { custom_theme_metadata(&check_path) })
                    .await;
                if stable_meta != next_meta {
                    continue;
                }

                let check_path = path.clone();
                let next_hash = cx
                    .background_executor()
                    .spawn(async move { custom_theme_fingerprint(&check_path) })
                    .await;

                if next_hash == last_hash {
                    last_meta = stable_meta;
                    continue;
                }

                let reloaded_ok = match this.update(cx, |this, cx| this.reload_custom_themes(cx)) {
                    Ok(ok) => ok,
                    Err(_) => break,
                };
                if reloaded_ok {
                    last_hash = next_hash;
                }
                last_meta = stable_meta;
            }
        })
        .detach();
    }

    pub fn decode_admission(&self) -> &Arc<yomu::pagecache::DecodeAdmissionController> {
        &self.decode_admission
    }

    pub(crate) fn invalidate_cover_cache_size(&mut self) {
        self.cover_size.seq = self.cover_size.seq.wrapping_add(1);
        self.cover_size.cached_bytes = None;
        self.cover_size.scanning = false;
        self.cover_size.error = false;
    }

    pub(crate) fn spawn_cover_size_task<F>(&mut self, cx: &mut Context<Self>, work: F)
    where
        F: FnOnce(&DataDirs) -> anyhow::Result<u64> + Send + 'static,
    {
        self.cover_size.seq = self.cover_size.seq.wrapping_add(1);
        self.cover_size.scanning = true;
        self.cover_size.error = false;
        let seq = self.cover_size.seq;
        let dirs = Arc::clone(&self.dirs);
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { work(&dirs) })
                .await;
            let _ = this
                .update(cx, |this, cx| {
                    if this.cover_size.seq == seq && !this.is_quitting {
                        this.cover_size.scanning = false;
                        match result {
                            Ok(bytes) => {
                                this.cover_size.cached_bytes = Some(bytes);
                                this.cover_size.error = false;
                            }
                            Err(err) => {
                                eprintln!("yomu: failed to calculate cover cache size: {err:#}");
                                this.cover_size.cached_bytes = None;
                                this.cover_size.error = true;
                            }
                        }
                        cx.notify();
                    }
                })
                .ok();
        })
        .detach();
    }

    pub(crate) fn refresh_cover_cache_size(&mut self, cx: &mut Context<Self>) {
        if self.is_quitting || self.cover_size.scanning {
            return;
        }
        self.spawn_cover_size_task(cx, |dirs| dirs.try_cache_size_bytes());
    }
}
