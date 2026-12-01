//! Library card, folder, and list row rendering primitives for Yomu's two-pane application shell.

#![allow(clippy::too_many_arguments)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::label::Label;
use gpui_kit::component::list::ListItem;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenu};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::skeleton::Skeleton;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::{Icon, Selectable as _, Sizable};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, ClickEvent, Context, Div, ElementId, FontWeight, InteractiveElement, ObjectFit,
    Pixels, SharedString, Styled, Window, div, img, px,
};

use crate::library::{Book, CollectionSort, ReadStatus, SortBy, SortDirection, ThumbnailSize};
use crate::ui::components::{stat_badge, stat_badge_label, with_alpha};
use crate::ui::theme::UiColors;
use yomu::selection::Selection;
use yomu::util::natural_cmp;

/// Non-interactive visual selection checkbox for library cards and rows.
fn selection_checkbox(id: impl Into<ElementId>, checked: bool, indeterminate: bool) -> Checkbox {
    Checkbox::new(id)
        .small()
        .checked(checked)
        .indeterminate(indeterminate)
        .tab_stop(false)
}

/// Returns a concise uppercase archive format or source label (e.g. "CBZ", "CBR", "ZIP", "DIR").
pub fn book_format_label(book: &Book) -> &'static str {
    if book.kind == yomu::archive::SourceKind::Folder {
        "DIR"
    } else if let Some(ext) = book.path.extension().and_then(|s| s.to_str()) {
        if ext.eq_ignore_ascii_case("cbz") {
            "CBZ"
        } else if ext.eq_ignore_ascii_case("cbr") {
            "CBR"
        } else if ext.eq_ignore_ascii_case("zip") {
            "ZIP"
        } else if ext.eq_ignore_ascii_case("rar") {
            "RAR"
        } else {
            "ARC"
        }
    } else {
        "ARC"
    }
}

/// Borderless poster tile container for grid items (cover frame + metadata below).
fn library_poster_tile(id: impl Into<ElementId>, card_w: f32) -> gpui_kit::Stateful<Div> {
    div()
        .id(id)
        .w(px(card_w))
        .flex_none()
        .flex()
        .flex_col()
        .gap_2()
        .cursor_pointer()
}

/// The selection state of a group or series folder card, derived from its member volumes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupSelectionState {
    /// No member volumes are selected.
    Unselected,
    /// Some, but not all, member volumes are selected.
    PartiallySelected,
    /// All member volumes are selected.
    FullySelected,
}

/// Derives the selection state of a group card from its member volume IDs.
pub fn compute_group_selection_state<'a>(
    member_ids: impl IntoIterator<Item = &'a str>,
    selection: &Selection,
) -> GroupSelectionState {
    if selection.is_empty() {
        return GroupSelectionState::Unselected;
    }
    let mut total = 0;
    let mut selected = 0;
    for id in member_ids {
        total += 1;
        if selection.contains(id) {
            selected += 1;
        }
    }
    if total == 0 || selected == 0 {
        GroupSelectionState::Unselected
    } else if selected == total {
        GroupSelectionState::FullySelected
    } else {
        GroupSelectionState::PartiallySelected
    }
}

/// Pre-formatted, ref-counted metadata for a book item in [`LibraryRowCache`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CachedBookMeta {
    pub id_arc: Arc<str>,
    pub cover_path: PathBuf,
    pub title: SharedString,
    pub grid_subtitle: SharedString,
    pub list_subtitle: SharedString,
    pub page_badge: Option<SharedString>,
    pub progress_pct: Option<SharedString>,
    pub series_tag: Option<SharedString>,
}

pub fn format_book_grid_subtitle(book: &Book) -> String {
    let total = book.page_count;
    if let Some(series) = book.series.as_deref() {
        format!("{series} · {total} pages")
    } else if book.opened {
        format!("Page {} of {total}", book.display_page_number())
    } else {
        format!("{total} pages")
    }
}

pub fn format_book_list_subtitle(book: &Book) -> String {
    let total = book.page_count;
    if book.opened {
        format!(
            "Page {} of {total} · {:.0}%",
            book.display_page_number(),
            book.progress() * 100.0
        )
    } else {
        format!("{total} pages")
    }
}

pub fn format_book_page_badge(book: &Book) -> Option<String> {
    (book.opened && book.page_count > 0)
        .then(|| format!("{}/{}", book.display_page_number(), book.page_count))
}

pub fn format_book_progress_pct(book: &Book) -> Option<String> {
    book.opened
        .then(|| format!("{:.0}%", book.progress() * 100.0))
}

pub fn format_folder_card_subtitle(count: usize) -> String {
    format!(
        "{count} {} · Series",
        if count == 1 { "volume" } else { "volumes" }
    )
}

pub fn format_folder_list_subtitle(count: usize) -> String {
    format!(
        "{count} {} · Series folder",
        if count == 1 { "volume" } else { "volumes" }
    )
}

impl CachedBookMeta {
    /// Builds cached render strings and paths for a book.
    pub fn from_book(book: &Book, cover_path: PathBuf) -> Self {
        let grid_subtitle: SharedString = format_book_grid_subtitle(book).into();
        let list_subtitle: SharedString = format_book_list_subtitle(book).into();
        let page_badge = format_book_page_badge(book).map(SharedString::from);
        let progress_pct = format_book_progress_pct(book).map(SharedString::from);
        let series_tag = book
            .series
            .as_deref()
            .map(|s| SharedString::from(s.to_string()));
        Self {
            id_arc: Arc::from(book.id.as_str()),
            cover_path,
            title: book.title.clone().into(),
            grid_subtitle,
            list_subtitle,
            page_badge,
            progress_pct,
            series_tag,
        }
    }
}

/// Pre-formatted, ref-counted metadata for a folder item in [`LibraryRowCache`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CachedFolderMeta {
    pub key_arc: Arc<str>,
    pub name_arc: Arc<str>,
    pub name_shared: SharedString,
    pub cover_path: PathBuf,
    pub count_badge: SharedString,
    pub card_subtitle: SharedString,
    pub list_subtitle: SharedString,
}

impl CachedFolderMeta {
    /// Builds cached render strings and paths for a folder group.
    pub fn new(key: &str, name: &str, count: usize, cover_path: PathBuf) -> Self {
        let card_subtitle: SharedString = format_folder_card_subtitle(count).into();
        let list_subtitle: SharedString = format_folder_list_subtitle(count).into();
        Self {
            key_arc: Arc::from(key),
            name_arc: Arc::from(name),
            name_shared: name.to_string().into(),
            cover_path,
            count_badge: count.to_string().into(),
            card_subtitle,
            list_subtitle,
        }
    }
}

/// A displayable item in the virtualized library view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LibraryItem {
    Folder {
        key: String,
        name: String,
        count: usize,
        cover_id: String,
        member_ids: Arc<[String]>,
        meta: CachedFolderMeta,
    },
    Book {
        id: String,
        /// Cached index in `Library::books` for fast O(1) lookup.
        index: usize,
        meta: CachedBookMeta,
    },
}

/// Cached partition of library items into virtualized rows to eliminate
/// per-frame element construction and layout recomputation.
#[derive(Clone, Default)]
pub struct LibraryRowCache {
    pub mutation_seq: u64,
    pub progress_seq: u64,
    pub books_len: usize,
    pub search_query: String,
    pub sort_by: SortBy,
    pub sort_direction: SortDirection,
    pub group_series: bool,
    pub open_group: Option<String>,
    pub view_mode_grid: bool,
    pub thumb_size: ThumbnailSize,
    pub cols: usize,
    pub card_w: f32,
    pub cover_h: f32,
    pub gap: f32,
    pub pad_x: f32,
    pub rows: Vec<Vec<LibraryItem>>,
    pub item_sizes: std::rc::Rc<Vec<gpui_kit::Size<gpui_kit::Pixels>>>,
}

impl LibraryRowCache {
    #[allow(clippy::too_many_arguments)]
    pub fn is_logically_valid(
        &self,
        mutation_seq: u64,
        progress_seq: u64,
        books_len: usize,
        search_query: &str,
        sort_by: SortBy,
        sort_direction: SortDirection,
        group_series: bool,
        open_group: Option<&str>,
        view_mode_grid: bool,
        thumb_size: ThumbnailSize,
    ) -> bool {
        self.cols > 0
            && self.mutation_seq == mutation_seq
            && self.progress_seq == progress_seq
            && self.books_len == books_len
            && self.search_query == search_query
            && self.sort_by == sort_by
            && self.sort_direction == sort_direction
            && self.group_series == group_series
            && self.open_group.as_deref() == open_group
            && self.view_mode_grid == view_mode_grid
            && self.thumb_size == thumb_size
    }

    #[allow(clippy::too_many_arguments)]
    pub fn is_valid(
        &self,
        mutation_seq: u64,
        progress_seq: u64,
        books_len: usize,
        search_query: &str,
        sort_by: SortBy,
        sort_direction: SortDirection,
        group_series: bool,
        open_group: Option<&str>,
        view_mode_grid: bool,
        thumb_size: ThumbnailSize,
        cols: usize,
        card_w: f32,
        cover_h: f32,
        gap: f32,
        pad_x: f32,
    ) -> bool {
        self.is_logically_valid(
            mutation_seq,
            progress_seq,
            books_len,
            search_query,
            sort_by,
            sort_direction,
            group_series,
            open_group,
            view_mode_grid,
            thumb_size,
        ) && self.cols == cols
            && (self.card_w - card_w).abs() < 0.1
            && (self.cover_h - cover_h).abs() < 0.1
            && (self.gap - gap).abs() < 0.1
            && (self.pad_x - pad_x).abs() < 0.1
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

/// Partitions a slice of books into series or directory-based folders.
pub fn directory_groups<'a>(books: impl IntoIterator<Item = &'a Book>) -> Vec<LibraryGroup<'a>> {
    let mut buckets: std::collections::BTreeMap<
        GroupKey<'a>,
        (String, String, usize, Vec<&'a Book>),
    > = std::collections::BTreeMap::new();
    for (index, book) in books.into_iter().enumerate() {
        let manual_series = book
            .series
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty());

        let group_key = if let Some(series) = manual_series {
            if series.chars().any(char::is_uppercase) {
                GroupKey::Series(std::borrow::Cow::Owned(series.to_lowercase()))
            } else {
                GroupKey::Series(std::borrow::Cow::Borrowed(series))
            }
        } else {
            let parent = book.path.parent().unwrap_or_else(|| Path::new("."));
            GroupKey::Directory(parent)
        };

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

/// Precomputed metadata for a single entry in the sidebar Collections list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SidebarCollectionEntry {
    pub key: String,
    pub name: String,
    pub name_shared: SharedString,
    pub count: usize,
    pub count_badge: SharedString,
    pub latest_added: u64,
    pub latest_read: Option<u64>,
}

/// Builds and deterministically sorts sidebar collection entries from the current library books.
pub fn build_sidebar_collections(
    books: &[Book],
    sort: CollectionSort,
) -> Vec<SidebarCollectionEntry> {
    let groups = directory_groups(books.iter());
    let mut entries: Vec<SidebarCollectionEntry> = groups
        .into_iter()
        .map(|g| {
            let count = g.books.len();
            let latest_added = g.books.iter().map(|b| b.added_at).max().unwrap_or(0);
            let latest_read = g.books.iter().filter_map(|b| b.last_read).max();
            SidebarCollectionEntry {
                key: g.key,
                name_shared: g.name.clone().into(),
                name: g.name,
                count,
                count_badge: count.to_string().into(),
                latest_added,
                latest_read,
            }
        })
        .collect();

    entries.sort_by(|a, b| {
        let primary = match sort {
            CollectionSort::NameAsc => natural_cmp(&a.name, &b.name),
            CollectionSort::NameDesc => natural_cmp(&b.name, &a.name),
            CollectionSort::RecentlyAdded => b.latest_added.cmp(&a.latest_added),
            CollectionSort::RecentlyRead => match (b.latest_read, a.latest_read) {
                (Some(tb), Some(ta)) => tb.cmp(&ta),
                (Some(_), None) => std::cmp::Ordering::Greater,
                (None, Some(_)) => std::cmp::Ordering::Less,
                (None, None) => std::cmp::Ordering::Equal,
            },
            CollectionSort::BookCount => b.count.cmp(&a.count),
        };
        primary
            .then_with(|| natural_cmp(&a.name, &b.name))
            .then_with(|| a.key.cmp(&b.key))
    });

    entries
}

/// Checks group membership without constructing the full set of groups.
pub fn book_belongs_to_group(book: &Book, key: &str) -> bool {
    let manual_series = book
        .series
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty());

    if let Some(series) = manual_series {
        let Some(group_series) = key.strip_prefix("series:") else {
            return false;
        };
        if series.chars().any(char::is_uppercase) {
            series.to_lowercase() == group_series
        } else {
            series == group_series
        }
    } else {
        let parent = book.path.parent().unwrap_or_else(|| Path::new("."));
        key.strip_prefix("directory:")
            .is_some_and(|group_path| parent == Path::new(group_path))
    }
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

/// Properties needed to render an individual book grid card.
pub struct BookCardProps<'a> {
    pub book: &'a Book,
    pub cover_path: PathBuf,
    pub card_w: f32,
    pub cover_h: f32,
    pub radius: Pixels,
    pub border_px: f32,
    pub is_selected: bool,
    pub is_focused: bool,
    pub colors: UiColors,
    pub meta: Option<&'a CachedBookMeta>,
}

/// Renders a single book grid poster tile.
pub fn render_book_card(
    props: BookCardProps,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
    context_menu: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
) -> AnyElement {
    let book = props.book;
    let card_w = props.card_w;
    let cover_h = props.cover_h;
    let radius = props.radius;
    let border_px = props.border_px;
    let is_selected = props.is_selected;
    let is_focused = props.is_focused;
    let colors = props.colors;
    let progress = book.progress();
    let format_label = book_format_label(book);
    let title: SharedString = props
        .meta
        .map(|m| m.title.clone())
        .unwrap_or_else(|| book.title.clone().into());
    let subtitle: SharedString = props
        .meta
        .map(|m| m.grid_subtitle.clone())
        .unwrap_or_else(|| format_book_grid_subtitle(book).into());

    library_poster_tile((ElementId::from("manga-item"), book.id.as_str()), card_w)
        .role(gpui_kit::Role::ListItem)
        .aria_label(title.clone())
        .on_click(on_click)
        .context_menu(context_menu)
        .child(
            div()
                .id((ElementId::from("manga-cover"), book.id.as_str()))
                .relative()
                .w_full()
                .h(px(cover_h))
                .rounded(radius)
                .bg(with_alpha(colors.surface, 0.5))
                .border(px(if is_selected || is_focused {
                    border_px.max(2.0)
                } else {
                    border_px.max(1.0)
                }))
                .border_color(if is_selected {
                    colors.accent.into()
                } else if is_focused {
                    with_alpha(colors.accent, 0.85)
                } else {
                    with_alpha(colors.border, 0.5)
                })
                .hover(|this| this.border_color(colors.accent))
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center()
                .child(Skeleton::new().absolute().size_full().rounded(radius))
                .child(
                    img(props.cover_path)
                        .size_full()
                        .object_fit(ObjectFit::Cover)
                        .rounded(radius),
                )
                // 1. Format tag overlay (top-left of cover)
                .child(
                    div()
                        .absolute()
                        .top_2()
                        .left_2()
                        .child(Tag::secondary().small().child(format_label)),
                )
                // 2. Selection indicator (top-right of cover)
                .children(is_selected.then(|| {
                    div().absolute().top_2().right_2().child(selection_checkbox(
                        (ElementId::from("card-check"), book.id.as_str()),
                        true,
                        false,
                    ))
                }))
                // 3. Selection tint over cover
                .children(is_selected.then(|| {
                    div()
                        .absolute()
                        .inset_0()
                        .bg(with_alpha(colors.accent, 0.15))
                }))
                // 4. In-progress page indicator pill on cover
                .children(
                    props
                        .meta
                        .and_then(|m| m.page_badge.clone())
                        .or_else(|| format_book_page_badge(book).map(SharedString::from))
                        .map(|page_badge| {
                            div()
                                .absolute()
                                .bottom_1p5()
                                .right_1p5()
                                .child(Tag::secondary().small().child(page_badge))
                        }),
                ),
        )
        .child(
            div()
                .px_0p5()
                .flex()
                .flex_col()
                .gap_0p5()
                .child(
                    Label::new(title)
                        .id((ElementId::from("card-title"), book.id.as_str()))
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors.foreground)
                        .truncate(),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            Label::new(subtitle)
                                .id((ElementId::from("card-sub"), book.id.as_str()))
                                .text_xs()
                                .text_color(colors.muted)
                                .truncate(),
                        )
                        .children(book.opened.then(|| {
                            let pct = props
                                .meta
                                .and_then(|m| m.progress_pct.clone())
                                .unwrap_or_else(|| {
                                    format_book_progress_pct(book).unwrap_or_default().into()
                                });
                            Label::new(pct)
                                .id((ElementId::from("card-pct"), book.id.as_str()))
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(colors.accent)
                        })),
                )
                .children(book.opened.then(|| {
                    div().w_full().pt_1().child(
                        Progress::new((ElementId::from("card-prog"), book.id.as_str()))
                            .value(progress * 100.0)
                            .h(px(3.))
                            .rounded(radius),
                    )
                })),
        )
        .into_any_element()
}

/// Renders a single book list row using native `ListItem` styling and selection states.
pub fn render_book_list_row(
    book: &Book,
    cover_path: PathBuf,
    thumb_size: ThumbnailSize,
    radius: Pixels,
    _border_px: f32,
    is_selected: bool,
    is_focused: bool,
    colors: UiColors,
    meta: Option<&CachedBookMeta>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
    context_menu: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
) -> AnyElement {
    let (cover_w, cover_h) = crate::ui::components::list_thumbnail_dimensions(thumb_size);
    let row_height = crate::ui::components::list_row_height(thumb_size);
    let progress = book.progress();
    let display_title: SharedString = meta
        .map(|m| m.title.clone())
        .unwrap_or_else(|| book.title.clone().into());
    let subtitle: SharedString = meta
        .map(|m| m.list_subtitle.clone())
        .unwrap_or_else(|| format_book_list_subtitle(book).into());
    let thumb_radius = px(f32::from(radius).min(4.));
    let book_id = book.id.clone();
    let pct_label: Option<SharedString> = meta
        .and_then(|m| m.progress_pct.clone())
        .or_else(|| format_book_progress_pct(book).map(SharedString::from));
    let opened = book.opened;
    let status = book.status();

    ListItem::new((ElementId::from("manga-item"), book.id.as_str()))
        .h(px(row_height))
        .px_3p5()
        .rounded(radius)
        .accessibility_label(display_title.clone())
        .selected(is_selected)
        .when(is_focused && !is_selected, |this| {
            this.border_1().border_color(colors.accent)
        })
        .on_click(on_click)
        .suffix(move |_, _| {
            div()
                .flex()
                .items_center()
                .gap_3()
                .flex_none()
                .children(opened.then(|| {
                    let pct = pct_label.clone().unwrap_or_default();
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Progress::new((ElementId::from("list-prog"), book_id.as_str()))
                                .value(progress * 100.0)
                                .w(px(90.)),
                        )
                        .child(
                            Label::new(pct)
                                .id((ElementId::from("list-pct"), book_id.as_str()))
                                .w(px(34.))
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(colors.muted),
                        )
                }))
                .child(match status {
                    ReadStatus::Finished => Tag::success().small().child("Completed"),
                    ReadStatus::InProgress => Tag::primary().small().child("Reading"),
                    ReadStatus::Unread => Tag::secondary().small().child("Unread"),
                })
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .min_w_0()
                .flex_1()
                .children(is_selected.then(|| {
                    selection_checkbox(
                        (ElementId::from("row-check"), book.id.as_str()),
                        true,
                        false,
                    )
                }))
                .child(
                    div()
                        .id((ElementId::from("manga-cover"), book.id.as_str()))
                        .w(px(cover_w))
                        .h(px(cover_h))
                        .flex_none()
                        .rounded(thumb_radius)
                        .overflow_hidden()
                        .relative()
                        .child(Skeleton::new().absolute().size_full().rounded(thumb_radius))
                        .child(
                            img(cover_path)
                                .size_full()
                                .rounded(thumb_radius)
                                .object_fit(ObjectFit::Contain),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .min_w_0()
                        .flex_1()
                        .child(
                            Label::new(display_title)
                                .id((ElementId::from("list-title"), book.id.as_str()))
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(colors.foreground)
                                .truncate(),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(Tag::secondary().small().child(book_format_label(book)))
                                .children(
                                    meta.and_then(|m| m.series_tag.clone())
                                        .or_else(|| {
                                            book.series
                                                .as_deref()
                                                .map(|s| SharedString::from(s.to_string()))
                                        })
                                        .map(|s| Tag::secondary().small().child(s)),
                                )
                                .child(
                                    Label::new(subtitle)
                                        .id((ElementId::from("list-sub"), book.id.as_str()))
                                        .text_xs()
                                        .text_color(colors.muted)
                                        .truncate(),
                                ),
                        ),
                ),
        )
        .context_menu(context_menu)
        .into_any_element()
}

/// Renders a series or directory folder grid poster tile.
pub fn render_folder_card(
    group_key: &str,
    group_name: &str,
    count: usize,
    cover_path: PathBuf,
    card_w: f32,
    cover_h: f32,
    radius: Pixels,
    border_px: f32,
    selection_state: GroupSelectionState,
    is_focused: bool,
    colors: UiColors,
    meta: Option<&CachedFolderMeta>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
    context_menu: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
) -> AnyElement {
    let is_selected = selection_state != GroupSelectionState::Unselected;
    let display_name: SharedString = meta
        .map(|m| m.name_shared.clone())
        .unwrap_or_else(|| group_name.to_string().into());
    let subtitle: SharedString = meta
        .map(|m| m.card_subtitle.clone())
        .unwrap_or_else(|| format_folder_card_subtitle(count).into());

    library_poster_tile((ElementId::from("folder"), group_key), card_w)
        .role(gpui_kit::Role::ListItem)
        .aria_label(display_name.clone())
        .on_click(on_click)
        .context_menu(context_menu)
        // Cover container
        .child(
            div()
                .relative()
                .w_full()
                .h(px(cover_h))
                .rounded(radius)
                .bg(with_alpha(colors.surface, 0.5))
                .border(px(if is_selected || is_focused {
                    border_px.max(2.0)
                } else {
                    border_px.max(1.0)
                }))
                .border_color(if is_selected {
                    colors.accent.into()
                } else if is_focused {
                    with_alpha(colors.accent, 0.85)
                } else {
                    with_alpha(colors.border, 0.5)
                })
                .hover(|this| this.border_color(colors.accent))
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center()
                .child(Skeleton::new().absolute().size_full().rounded(radius))
                .child(
                    img(cover_path)
                        .size_full()
                        .rounded(radius)
                        .object_fit(ObjectFit::Cover),
                )
                // Selection tint over cover
                .children(match selection_state {
                    GroupSelectionState::FullySelected => Some(
                        div()
                            .absolute()
                            .inset_0()
                            .bg(with_alpha(colors.accent, 0.15)),
                    ),
                    GroupSelectionState::PartiallySelected => Some(
                        div()
                            .absolute()
                            .inset_0()
                            .bg(with_alpha(colors.accent, 0.08)),
                    ),
                    GroupSelectionState::Unselected => None,
                })
                // Top-left folder tag
                .child(
                    div().absolute().top_2().left_2().child(
                        Tag::secondary()
                            .small()
                            .child(
                                Icon::new(IconName::Folder)
                                    .size(px(11.))
                                    .text_color(colors.accent),
                            )
                            .child("SERIES"),
                    ),
                )
                // Top-right volume count badge + selection indicator
                .child(
                    div()
                        .absolute()
                        .top_2()
                        .right_2()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .child(if let Some(m) = meta {
                            stat_badge_label(m.count_badge.clone(), false, colors, radius)
                                .into_any_element()
                        } else {
                            stat_badge(count, false, colors, radius).into_any_element()
                        })
                        .children(match selection_state {
                            GroupSelectionState::FullySelected => Some(selection_checkbox(
                                (ElementId::from("folder-card-check"), group_key),
                                true,
                                false,
                            )),
                            GroupSelectionState::PartiallySelected => Some(selection_checkbox(
                                (ElementId::from("folder-card-check"), group_key),
                                false,
                                true,
                            )),
                            GroupSelectionState::Unselected => None,
                        }),
                ),
        )
        // Metadata below cover
        .child(
            div()
                .px_0p5()
                .flex()
                .flex_col()
                .gap_0p5()
                .child(
                    Label::new(display_name)
                        .id((ElementId::from("folder-title"), group_key))
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors.foreground)
                        .truncate(),
                )
                .child(
                    Label::new(subtitle)
                        .id((ElementId::from("folder-sub"), group_key))
                        .text_xs()
                        .text_color(colors.muted)
                        .truncate(),
                ),
        )
        .into_any_element()
}

/// Renders a series or directory folder list row using native `ListItem` styling and selection states.
pub fn render_folder_list_row(
    group_key: &str,
    group_name: &str,
    count: usize,
    cover_path: PathBuf,
    thumb_size: ThumbnailSize,
    radius: Pixels,
    _border_px: f32,
    selection_state: GroupSelectionState,
    is_focused: bool,
    colors: UiColors,
    meta: Option<&CachedFolderMeta>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
    context_menu: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
) -> AnyElement {
    let (cover_w, cover_h) = crate::ui::components::list_thumbnail_dimensions(thumb_size);
    let row_height = crate::ui::components::list_row_height(thumb_size);
    let thumb_radius = px(f32::from(radius).min(4.));
    let display_name: SharedString = meta
        .map(|m| m.name_shared.clone())
        .unwrap_or_else(|| group_name.to_string().into());
    let subtitle: SharedString = meta
        .map(|m| m.list_subtitle.clone())
        .unwrap_or_else(|| format_folder_list_subtitle(count).into());
    let count_badge = meta.map(|m| m.count_badge.clone());

    ListItem::new((ElementId::from("folder-item"), group_key))
        .h(px(row_height))
        .px_3p5()
        .rounded(radius)
        .accessibility_label(display_name.clone())
        .selected(selection_state == GroupSelectionState::FullySelected)
        .secondary_selected(selection_state == GroupSelectionState::PartiallySelected)
        .when(
            is_focused && selection_state == GroupSelectionState::Unselected,
            |this| this.border_1().border_color(colors.accent),
        )
        .on_click(on_click)
        .suffix(move |_, _| {
            div()
                .flex()
                .items_center()
                .gap_2p5()
                .flex_none()
                .child(if let Some(badge) = &count_badge {
                    stat_badge_label(badge.clone(), false, colors, radius).into_any_element()
                } else {
                    stat_badge(count, false, colors, radius).into_any_element()
                })
                .child(
                    Icon::new(IconName::ChevronRight)
                        .size(px(16.))
                        .text_color(colors.muted),
                )
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .min_w_0()
                .flex_1()
                .children(match selection_state {
                    GroupSelectionState::FullySelected => Some(selection_checkbox(
                        (ElementId::from("folder-row-check"), group_key),
                        true,
                        false,
                    )),
                    GroupSelectionState::PartiallySelected => Some(selection_checkbox(
                        (ElementId::from("folder-row-check"), group_key),
                        false,
                        true,
                    )),
                    GroupSelectionState::Unselected => None,
                })
                .child(
                    div()
                        .w(px(cover_w))
                        .h(px(cover_h))
                        .flex_none()
                        .rounded(thumb_radius)
                        .overflow_hidden()
                        .relative()
                        .child(Skeleton::new().absolute().size_full().rounded(thumb_radius))
                        .child(
                            img(cover_path)
                                .size_full()
                                .rounded(thumb_radius)
                                .object_fit(ObjectFit::Contain),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .min_w_0()
                        .flex_1()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .child(
                                    Icon::new(IconName::Folder)
                                        .size(px(14.))
                                        .text_color(colors.accent),
                                )
                                .child(
                                    Label::new(display_name)
                                        .id((ElementId::from("folder-list-title"), group_key))
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(colors.foreground)
                                        .truncate(),
                                ),
                        )
                        .child(
                            Label::new(subtitle)
                                .id((ElementId::from("folder-list-sub"), group_key))
                                .text_xs()
                                .text_color(colors.muted)
                                .truncate(),
                        ),
                ),
        )
        .context_menu(context_menu)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use yomu::archive::SourceKind;

    fn make_book(
        id: &str,
        title: &str,
        series: Option<&str>,
        added_at: u64,
        last_read: Option<u64>,
    ) -> Book {
        Book {
            id: id.to_string(),
            title: title.to_string(),
            series: series.map(str::to_string),
            path: PathBuf::from(format!("/manga/{id}.cbz")),
            kind: SourceKind::Archive,
            page_count: 10,
            current_page: 0,
            opened: last_read.is_some(),
            added_at,
            last_read,
            marks: BTreeMap::new(),
            spread_overrides: BTreeMap::new(),
            page_dimensions: Default::default(),
            metadata: None,
        }
    }

    #[test]
    fn test_build_sidebar_collections_sorting_and_tie_breaking() {
        assert!(build_sidebar_collections(&[], CollectionSort::NameAsc).is_empty());

        let books = vec![
            make_book("a1", "Alpha 1", Some("Alpha"), 10, Some(100)),
            make_book("a2", "Alpha 2", Some("Alpha"), 15, None),
            make_book("b1", "Beta 1", Some("Beta"), 50, Some(50)),
            make_book("z1", "Zeta 1", Some("Zeta"), 20, None),
            make_book("z2", "Zeta 2", Some("Zeta"), 25, Some(200)),
            make_book("z3", "Zeta 3", Some("Zeta"), 30, None),
        ];

        let asc: Vec<_> = build_sidebar_collections(&books, CollectionSort::NameAsc)
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(asc, vec!["Alpha", "Beta", "Zeta"]);

        let desc: Vec<_> = build_sidebar_collections(&books, CollectionSort::NameDesc)
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(desc, vec!["Zeta", "Beta", "Alpha"]);

        let added: Vec<_> = build_sidebar_collections(&books, CollectionSort::RecentlyAdded)
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(added, vec!["Beta", "Zeta", "Alpha"]);

        let read: Vec<_> = build_sidebar_collections(&books, CollectionSort::RecentlyRead)
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(read, vec!["Zeta", "Alpha", "Beta"]);

        let count: Vec<_> = build_sidebar_collections(&books, CollectionSort::BookCount)
            .into_iter()
            .map(|c| (c.name, c.count))
            .collect();
        assert_eq!(
            count,
            vec![
                ("Zeta".to_string(), 3),
                ("Alpha".to_string(), 2),
                ("Beta".to_string(), 1),
            ]
        );
    }
}
