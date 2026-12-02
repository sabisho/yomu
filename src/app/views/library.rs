//! Library, downloads, book cards, and folder items view presentation adapters.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::base::{ScrollBounce, ScrollBounceMotion};
use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::component::menu::PopupMenu;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::v_virtual_list;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Entity, Pixels, SharedString, Window, div, px, size,
};

use crate::app::state::Yomu;
use crate::ui;
use crate::ui::library_view::{
    BookCardProps, CachedBookMeta, CachedFolderMeta, LibraryItem, render_book_card,
    render_book_list_row, render_folder_card, render_folder_list_row,
};
use crate::ui::theme::UiColors;
use yomu::library::{Book, directory_groups, sort_groups};

#[allow(clippy::type_complexity)]
fn book_item_callbacks(
    book_id: Arc<str>,
    yomu: &Entity<Yomu>,
) -> (
    impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
) {
    let yomu_click = yomu.clone();
    let id_click = Arc::clone(&book_id);
    let on_click = move |event: &ClickEvent, window: &mut Window, cx: &mut App| {
        let ctrl = event.modifiers().control || event.modifiers().platform;
        let shift = event.modifiers().shift;
        yomu_click.update(cx, |this, cx| {
            if this.select_click(&id_click, ctrl, shift, cx) {
                return;
            }
            this.open_book(&id_click, window, cx);
        });
    };

    let yomu_menu = yomu.clone();
    let id_menu = book_id;
    let context_menu = move |menu: PopupMenu, _window: &mut Window, cx: &mut Context<PopupMenu>| {
        let id = Arc::clone(&id_menu);
        let yomu = yomu_menu.clone();
        yomu_menu.update(cx, |this, cx| {
            this.build_book_context_menu(&id, menu, yomu, cx)
        })
    };

    (on_click, context_menu)
}

#[allow(clippy::type_complexity)]
fn group_item_callbacks(
    key_arc: Arc<str>,
    name_arc: Arc<str>,
    member_ids: Arc<[String]>,
    yomu: &Entity<Yomu>,
) -> (
    impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
) {
    let yomu_click = yomu.clone();
    let key_click = Arc::clone(&key_arc);
    let on_click = move |event: &ClickEvent, _window: &mut Window, cx: &mut App| {
        let ctrl = event.modifiers().control || event.modifiers().platform;
        yomu_click.update(cx, |this, cx| {
            if !this.selection.is_empty() || ctrl {
                this.toggle_group_selection(&member_ids, cx);
                return;
            }
            let key = key_click.to_string();
            this.enter_group(key, cx);
        });
    };

    let yomu_menu = yomu.clone();
    let key_menu = key_arc;
    let name_menu = name_arc;
    let context_menu = move |menu: PopupMenu, _window: &mut Window, cx: &mut Context<PopupMenu>| {
        let key = Arc::clone(&key_menu);
        let name = Arc::clone(&name_menu);
        let yomu = yomu_menu.clone();
        yomu_menu.update(cx, |this, cx| {
            this.build_group_context_menu(&key, &name, menu, yomu, cx)
        })
    };

    (on_click, context_menu)
}

impl Yomu {
    pub(crate) fn render_book_card(
        &self,
        book: &Book,
        card_w: f32,
        cover_h: f32,
        radius: Pixels,
        colors: UiColors,
        yomu: &Entity<Self>,
    ) -> AnyElement {
        let thumb_size = self.library.settings().thumbnail_size;
        let cover_path: Arc<Path> =
            Arc::from(self.dirs.cover_for_size(&book.id, thumb_size).as_path());
        let id_arc: Arc<str> = Arc::from(book.id.as_str());
        self.render_book_card_inner(
            book, id_arc, cover_path, card_w, cover_h, radius, colors, None, yomu,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_book_card_cached(
        &self,
        book: &Book,
        meta: &CachedBookMeta,
        card_w: f32,
        cover_h: f32,
        radius: Pixels,
        colors: UiColors,
        yomu: &Entity<Self>,
    ) -> AnyElement {
        self.render_book_card_inner(
            book,
            Arc::clone(&meta.id_arc),
            Arc::clone(&meta.cover_path),
            card_w,
            cover_h,
            radius,
            colors,
            Some(meta),
            yomu,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn render_book_card_inner(
        &self,
        book: &Book,
        book_id: Arc<str>,
        cover_path: Arc<Path>,
        card_w: f32,
        cover_h: f32,
        radius: Pixels,
        colors: UiColors,
        meta: Option<&CachedBookMeta>,
        yomu: &Entity<Self>,
    ) -> AnyElement {
        let is_selected = self.selection.contains(&book.id);
        let is_focused = matches!(
            self.focused_library_item.as_ref(),
            Some(crate::app::state::LibraryFocus::Book(id)) if id == &book.id
        );
        let border_px = self.border_px();

        let (on_click, context_menu) = book_item_callbacks(book_id, yomu);

        render_book_card(
            BookCardProps {
                book,
                cover_path,
                card_w,
                cover_h,
                radius,
                border_px,
                is_selected,
                is_focused,
                colors,
                meta,
            },
            on_click,
            context_menu,
        )
    }

    pub(crate) fn render_book_list_row(
        &self,
        book: &Book,
        meta: Option<&CachedBookMeta>,
        radius: Pixels,
        colors: UiColors,
        yomu: &Entity<Self>,
    ) -> AnyElement {
        let thumb_size = self.library.settings().thumbnail_size;
        let (book_id, cover_path) = if let Some(m) = meta {
            (Arc::clone(&m.id_arc), Arc::clone(&m.cover_path))
        } else {
            (
                Arc::from(book.id.as_str()),
                Arc::from(self.dirs.cover_for_size(&book.id, thumb_size).as_path()),
            )
        };
        let is_selected = self.selection.contains(&book.id);
        let is_focused = matches!(
            self.focused_library_item.as_ref(),
            Some(crate::app::state::LibraryFocus::Book(id)) if id == &book.id
        );
        let border_px = self.border_px();

        let (on_click, context_menu) = book_item_callbacks(book_id, yomu);

        render_book_list_row(
            book,
            cover_path,
            thumb_size,
            radius,
            border_px,
            is_selected,
            is_focused,
            colors,
            meta,
            on_click,
            context_menu,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_folder_list_row(
        &self,
        group_key: &str,
        group_name: &str,
        count: usize,
        cover_path: Arc<Path>,
        radius: Pixels,
        colors: UiColors,
        border_px: f32,
        selection_state: ui::library_view::GroupSelectionState,
        member_ids: Arc<[String]>,
        meta: Option<&CachedFolderMeta>,
        yomu: &Entity<Self>,
    ) -> AnyElement {
        let (key_arc, name_arc) = if let Some(m) = meta {
            (Arc::clone(&m.key_arc), Arc::clone(&m.name_arc))
        } else {
            (Arc::from(group_key), Arc::from(group_name))
        };

        let (on_click, context_menu) = group_item_callbacks(key_arc, name_arc, member_ids, yomu);
        let is_focused = matches!(
            self.focused_library_item.as_ref(),
            Some(crate::app::state::LibraryFocus::Group(k)) if k == group_key
        );

        render_folder_list_row(
            group_key,
            group_name,
            count,
            cover_path,
            self.library.settings().thumbnail_size,
            radius,
            border_px,
            selection_state,
            is_focused,
            colors,
            meta,
            on_click,
            context_menu,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_folder_card(
        &self,
        group_key: &str,
        group_name: &str,
        count: usize,
        cover_path: Arc<Path>,
        card_w: f32,
        cover_h: f32,
        radius: Pixels,
        selection_state: ui::library_view::GroupSelectionState,
        member_ids: Arc<[String]>,
        colors: UiColors,
        meta: Option<&CachedFolderMeta>,
        yomu: &Entity<Self>,
    ) -> AnyElement {
        let border_px = self.border_px();
        let (key_arc, name_arc) = if let Some(m) = meta {
            (Arc::clone(&m.key_arc), Arc::clone(&m.name_arc))
        } else {
            (Arc::from(group_key), Arc::from(group_name))
        };

        let (on_click, context_menu) = group_item_callbacks(key_arc, name_arc, member_ids, yomu);
        let is_focused = matches!(
            self.focused_library_item.as_ref(),
            Some(crate::app::state::LibraryFocus::Group(k)) if k == group_key
        );

        render_folder_card(
            group_key,
            group_name,
            count,
            cover_path,
            card_w,
            cover_h,
            radius,
            border_px,
            selection_state,
            is_focused,
            colors,
            meta,
            on_click,
            context_menu,
        )
    }

    fn render_empty_library_state(
        &self,
        radius: Pixels,
        colors: UiColors,
        yomu: &Entity<Self>,
        is_empty_library: bool,
    ) -> AnyElement {
        let (icon, title, desc) = if is_empty_library {
            (
                IconName::BookOpen,
                "Your Library is Empty",
                "Import comic archives (.cbz, .cbr, .zip, .rar) or manga folders to start reading.",
            )
        } else {
            (
                IconName::Search,
                "No matching manga found",
                "Try adjusting your search query.",
            )
        };
        let yomu1 = yomu.clone();
        let yomu2 = yomu.clone();
        ui::components::render_empty_library_state(
            icon,
            title,
            desc,
            is_empty_library,
            radius,
            colors,
            move |_, _, cx| yomu1.update(cx, |this, cx| this.import_dialog(false, cx)),
            move |_, _, cx| yomu2.update(cx, |this, cx| this.import_dialog(true, cx)),
        )
    }

    pub(crate) fn render_all_manga_view(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = self.colors;
        let radius = px(self.radius_px());
        let yomu = cx.entity();

        let query = self.search_query.trim();

        // If the library is completely empty and no search query is active, show empty state immediately
        if self.library.books().is_empty() && query.is_empty() {
            return self.render_empty_library_state(radius, colors, &yomu, true);
        }

        let thumb_size = self.library.settings().thumbnail_size;
        let sidebar_collapsed = self.is_sidebar_collapsed(window);
        let grid = ui::components::compute_responsive_grid_scaled(
            f32::from(window.viewport_size().width),
            !sidebar_collapsed,
            thumb_size,
            self.library_pinch_scale,
        );
        let card_w = grid.card_w;
        let cover_h = grid.cover_h;
        let border_px = self.border_px();
        let is_grid = self.view_mode_grid;
        let cols = if is_grid { grid.cols } else { 1 };
        let gap = if is_grid { grid.gap } else { 8.0 };
        let pad_x = if is_grid {
            grid.pad_x
        } else {
            grid.pad_x.max(16.0)
        };
        // Card metadata can include a title, series/page metadata, and progress.
        // Reserve enough height so the next virtual row cannot overlap it.
        let row_height = if is_grid {
            cover_h + 80.0
        } else {
            ui::components::list_row_height(thumb_size)
        };
        let row_slot_h = row_height + gap;
        let content_w = grid.content_w;

        let mutation_seq = self.library.mutation_seq();
        let sort_by = self.library.settings().sort_by;
        let sort_direction = self.library.settings().sort_direction;
        let group_series = self.library.settings().group_series;
        let open_group_str = self.open_group.as_deref();
        let progress_seq = self.progress_seq;
        let books_len = self.library.books().len();

        let mut cache = self.library_row_cache.borrow_mut();
        let is_cached = cache.is_valid(
            mutation_seq,
            progress_seq,
            books_len,
            query,
            sort_by,
            sort_direction,
            group_series,
            open_group_str,
            is_grid,
            thumb_size,
            cols,
            card_w,
            cover_h,
            gap,
            pad_x,
        );

        if !is_cached {
            let items =
                self.build_library_items(query, group_series, sort_by, sort_direction, thumb_size);

            if items.is_empty() {
                *cache = ui::library_view::LibraryRowCache {
                    mutation_seq,
                    progress_seq,
                    books_len,
                    search_query: query.to_string(),
                    sort_by,
                    sort_direction,
                    group_series,
                    open_group: self.open_group.clone(),
                    view_mode_grid: is_grid,
                    thumb_size,
                    cols,
                    card_w,
                    cover_h,
                    gap,
                    pad_x,
                    rows: Vec::new(),
                    item_sizes: std::rc::Rc::new(Vec::new()),
                };
                return self.render_empty_library_state(radius, colors, &yomu, query.is_empty());
            }

            let mut rows: Vec<Vec<LibraryItem>> =
                Vec::with_capacity((items.len() + cols - 1) / cols.max(1));
            for chunk in items.chunks(cols.max(1)) {
                rows.push(chunk.to_vec());
            }

            let row_count = rows.len();
            let item_sizes = std::rc::Rc::new(vec![size(px(content_w), px(row_slot_h)); row_count]);

            *cache = ui::library_view::LibraryRowCache {
                mutation_seq,
                progress_seq,
                books_len,
                search_query: query.to_string(),
                sort_by,
                sort_direction,
                group_series,
                open_group: self.open_group.clone(),
                view_mode_grid: is_grid,
                thumb_size,
                cols,
                card_w,
                cover_h,
                gap,
                pad_x,
                rows,
                item_sizes,
            };
        }

        if cache.rows.is_empty() {
            let empty = self.render_empty_library_state(radius, colors, &yomu, query.is_empty());
            if query.is_empty() {
                return empty;
            }
            return div()
                .size_full()
                .relative()
                .child(empty)
                .child(
                    LiveRegion::new("library-search-live", "No matching manga found")
                        .absolute()
                        .size_0()
                        .overflow_hidden(),
                )
                .into_any_element();
        }

        let search_live_text: SharedString = if query.is_empty() {
            SharedString::default()
        } else {
            let count: usize = cache.rows.iter().map(Vec::len).sum();
            if count == 1 {
                "1 result".into()
            } else {
                format!("{count} results").into()
            }
        };
        let item_sizes = cache.item_sizes.clone();
        drop(cache);

        let in_group = self.open_group.is_some();
        let scroll_handle = if in_group {
            &self.group_scroll
        } else {
            &self.library_scroll
        };

        let virtual_list = v_virtual_list(
            yomu.clone(),
            if in_group {
                "group-virtual-grid"
            } else {
                "library-virtual-grid"
            },
            item_sizes,
            move |this, visible_range, _window, cx| {
                let cache = this.library_row_cache.borrow();
                let yomu = cx.entity();
                let mut rendered = Vec::with_capacity(visible_range.len());

                for row_ix in visible_range {
                    let Some(row) = cache.rows.get(row_ix) else {
                        continue;
                    };

                    let row_element = if is_grid {
                        div()
                            .id(("grid-row", row_ix))
                            .w_full()
                            .h(px(row_slot_h))
                            .pb(px(gap))
                            .px(px(pad_x))
                            .flex()
                            .flex_row()
                            .items_start()
                            .gap(px(gap))
                            .children(row.iter().map(|item| match item {
                                LibraryItem::Folder {
                                    key,
                                    name,
                                    count,
                                    cover_id: _,
                                    member_ids,
                                    meta,
                                } => {
                                    let selection_state =
                                        ui::library_view::compute_group_selection_state(
                                            member_ids.iter().map(String::as_str),
                                            &this.selection,
                                        );
                                    this.render_folder_card(
                                        key,
                                        name,
                                        *count,
                                        Arc::clone(&meta.cover_path),
                                        card_w,
                                        cover_h,
                                        radius,
                                        selection_state,
                                        Arc::clone(member_ids),
                                        colors,
                                        Some(meta),
                                        &yomu,
                                    )
                                }
                                LibraryItem::Book { id, index, meta } => {
                                    let book = this
                                        .library
                                        .books()
                                        .get(*index)
                                        .filter(|b| b.id == *id)
                                        .or_else(|| this.library.get(id));
                                    if let Some(book) = book {
                                        this.render_book_card_cached(
                                            book, meta, card_w, cover_h, radius, colors, &yomu,
                                        )
                                    } else {
                                        div().into_any_element()
                                    }
                                }
                            }))
                            .into_any_element()
                    } else {
                        div()
                            .id(("list-row", row_ix))
                            .w_full()
                            .px(px(pad_x))
                            .h(px(row_slot_h))
                            .pb(px(8.0))
                            .children(row.first().map(|item| match item {
                                LibraryItem::Folder {
                                    key,
                                    name,
                                    count,
                                    cover_id: _,
                                    member_ids,
                                    meta,
                                } => {
                                    let selection_state =
                                        ui::library_view::compute_group_selection_state(
                                            member_ids.iter().map(String::as_str),
                                            &this.selection,
                                        );
                                    this.render_folder_list_row(
                                        key,
                                        name,
                                        *count,
                                        Arc::clone(&meta.cover_path),
                                        radius,
                                        colors,
                                        border_px,
                                        selection_state,
                                        Arc::clone(member_ids),
                                        Some(meta),
                                        &yomu,
                                    )
                                }
                                LibraryItem::Book { id, index, meta } => {
                                    let book = this
                                        .library
                                        .books()
                                        .get(*index)
                                        .filter(|b| b.id == *id)
                                        .or_else(|| this.library.get(id));
                                    if let Some(book) = book {
                                        this.render_book_list_row(
                                            book,
                                            Some(meta),
                                            radius,
                                            colors,
                                            &yomu,
                                        )
                                    } else {
                                        div().into_any_element()
                                    }
                                }
                            }))
                            .into_any_element()
                    };

                    rendered.push(row_element);
                }

                rendered
            },
        )
        .track_scroll(scroll_handle)
        .pt(px(if is_grid { 24.0 } else { 16.0 }))
        .pb(px(if is_grid { 24.0 } else { 16.0 }));

        div()
            .id(if in_group {
                "group-grid"
            } else {
                "all-manga-container"
            })
            .size_full()
            .relative()
            .overflow_hidden()
            .child(
                ScrollBounce::new(
                    if in_group {
                        "group-scroll-bounce"
                    } else {
                        "library-scroll-bounce"
                    },
                    scroll_handle,
                    virtual_list,
                )
                .enabled(true)
                .scroll_wheel(false)
                .motion(
                    ScrollBounceMotion::default()
                        .with_tracking(0.14)
                        .with_response(std::time::Duration::from_millis(360))
                        .with_max_stretch(44.0),
                ),
            )
            .vertical_scrollbar(scroll_handle)
            .child(
                LiveRegion::new("library-search-live", search_live_text)
                    .absolute()
                    .size_0()
                    .overflow_hidden(),
            )
            .into_any_element()
    }

    fn build_library_items(
        &self,
        query: &str,
        group_series: bool,
        sort_by: yomu::library::SortBy,
        sort_direction: yomu::library::SortDirection,
        thumb_size: yomu::library::ThumbnailSize,
    ) -> Vec<LibraryItem> {
        let (books, _) = self.filtered_books_in_current_view(query);
        if books.is_empty() {
            return Vec::new();
        }

        let id_to_index: std::collections::HashMap<&str, usize> = self
            .library
            .books()
            .iter()
            .enumerate()
            .map(|(i, b)| (b.id.as_str(), i))
            .collect();

        let mut items: Vec<LibraryItem> = Vec::new();
        if group_series && self.open_group.is_none() {
            let mut groups = directory_groups(books.iter().copied());
            sort_groups(&mut groups, sort_by, sort_direction);
            let mut grouped_ids: HashSet<&str> = HashSet::new();

            for group in &groups {
                for b in &group.books {
                    grouped_ids.insert(b.id.as_str());
                }
                let first = group.books[0];
                let count = group.books.len();
                let member_ids: Arc<[String]> = group
                    .books
                    .iter()
                    .map(|b| b.id.clone())
                    .collect::<Vec<_>>()
                    .into();
                let cover_path = self.dirs.cover_for_size(&first.id, thumb_size);
                let meta = CachedFolderMeta::new(&group.key, &group.name, count, cover_path);
                items.push(LibraryItem::Folder {
                    key: group.key.clone(),
                    name: group.name.clone(),
                    count,
                    cover_id: first.id.clone(),
                    member_ids,
                    meta,
                });
            }

            for book in books
                .iter()
                .filter(|b| !grouped_ids.contains(b.id.as_str()))
            {
                let index = id_to_index.get(book.id.as_str()).copied().unwrap_or(0);
                let cover_path = self.dirs.cover_for_size(&book.id, thumb_size);
                let meta = CachedBookMeta::from_book(book, cover_path);
                items.push(LibraryItem::Book {
                    id: book.id.clone(),
                    index,
                    meta,
                });
            }
        } else {
            for book in &books {
                let index = id_to_index.get(book.id.as_str()).copied().unwrap_or(0);
                let cover_path = self.dirs.cover_for_size(&book.id, thumb_size);
                let meta = CachedBookMeta::from_book(book, cover_path);
                items.push(LibraryItem::Book {
                    id: book.id.clone(),
                    index,
                    meta,
                });
            }
        }
        items
    }

    fn ensure_library_nav_rows(&self) {
        let mutation_seq = self.library.mutation_seq();
        let progress_seq = self.progress_seq;
        let books_len = self.library.books().len();
        let query = self.search_query.trim();
        let sort_by = self.library.settings().sort_by;
        let sort_direction = self.library.settings().sort_direction;
        let group_series = self.library.settings().group_series;
        let open_group_str = self.open_group.as_deref();
        let is_grid = self.view_mode_grid;
        let thumb_size = self.library.settings().thumbnail_size;

        let mut cache = self.library_row_cache.borrow_mut();
        if cache.is_logically_valid(
            mutation_seq,
            progress_seq,
            books_len,
            query,
            sort_by,
            sort_direction,
            group_series,
            open_group_str,
            is_grid,
            thumb_size,
        ) {
            return;
        }

        let cols = if is_grid { cache.cols.max(1) } else { 1 };
        let items =
            self.build_library_items(query, group_series, sort_by, sort_direction, thumb_size);
        let mut rows: Vec<Vec<LibraryItem>> = Vec::with_capacity(items.len().div_ceil(cols.max(1)));
        for chunk in items.chunks(cols.max(1)) {
            rows.push(chunk.to_vec());
        }

        *cache = ui::library_view::LibraryRowCache {
            mutation_seq,
            progress_seq,
            books_len,
            search_query: query.to_string(),
            sort_by,
            sort_direction,
            group_series,
            open_group: self.open_group.clone(),
            view_mode_grid: is_grid,
            thumb_size,
            cols,
            // Force render_all_manga_view to recompute pixel item_sizes on next paint.
            card_w: 0.0,
            cover_h: 0.0,
            gap: 0.0,
            pad_x: 0.0,
            rows,
            item_sizes: std::rc::Rc::new(Vec::new()),
        };
    }

    pub(crate) fn library_nav_items(&self) -> (usize, Vec<LibraryNavEntry>) {
        self.ensure_library_nav_rows();
        let cache = self.library_row_cache.borrow();
        let cols = cache.cols.max(1);
        let mut items = Vec::new();
        for (row_ix, row) in cache.rows.iter().enumerate() {
            for item in row {
                match item {
                    LibraryItem::Book { id, .. } => {
                        items.push(LibraryNavEntry {
                            focus: crate::app::state::LibraryFocus::Book(id.clone()),
                            row_ix,
                            member_ids: None,
                            group_name: None,
                        });
                    }
                    LibraryItem::Folder {
                        key,
                        name,
                        member_ids,
                        ..
                    } => {
                        items.push(LibraryNavEntry {
                            focus: crate::app::state::LibraryFocus::Group(key.clone()),
                            row_ix,
                            member_ids: Some(Arc::clone(member_ids)),
                            group_name: Some(name.clone()),
                        });
                    }
                }
            }
        }
        (cols, items)
    }

    pub(crate) fn move_library_focus(&mut self, dx: isize, dy: isize, cx: &mut Context<Self>) {
        let (cols, items) = self.library_nav_items();
        if items.is_empty() {
            self.focused_library_item = None;
            return;
        }
        let current_ix = self
            .focused_library_item
            .as_ref()
            .and_then(|cur| items.iter().position(|e| &e.focus == cur));
        let next_ix = match current_ix {
            None => 0,
            Some(ix) => {
                let delta = dy * (cols as isize) + dx;
                (ix as isize + delta).clamp(0, items.len() as isize - 1) as usize
            }
        };
        let entry = &items[next_ix];
        self.focused_library_item = Some(entry.focus.clone());
        let scroll = if self.open_group.is_some() {
            &self.group_scroll
        } else {
            &self.library_scroll
        };
        scroll.scroll_to_item(entry.row_ix, gpui_kit::gpui::ScrollStrategy::Nearest);
        cx.notify();
    }

    pub(crate) fn focus_library_edge(&mut self, end: bool, cx: &mut Context<Self>) {
        let (_, items) = self.library_nav_items();
        if items.is_empty() {
            self.focused_library_item = None;
            return;
        }
        let target_ix = if end { items.len() - 1 } else { 0 };
        let entry = &items[target_ix];
        self.focused_library_item = Some(entry.focus.clone());
        let scroll = if self.open_group.is_some() {
            &self.group_scroll
        } else {
            &self.library_scroll
        };
        scroll.scroll_to_item(entry.row_ix, gpui_kit::gpui::ScrollStrategy::Nearest);
        cx.notify();
    }

    pub(crate) fn activate_focused_library_item(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (_, items) = self.library_nav_items();
        if let Some(cur) = self.focused_library_item.as_ref()
            && let Some(entry) = items.iter().find(|e| &e.focus == cur)
        {
            match &entry.focus {
                crate::app::state::LibraryFocus::Book(id) => {
                    let id = id.clone();
                    self.open_book(&id, window, cx);
                }
                crate::app::state::LibraryFocus::Group(key) => {
                    let key = key.clone();
                    let name = entry.group_name.clone().unwrap_or_else(|| key.clone());
                    self.enter_group_named(key, name, cx);
                }
            }
            return;
        }
        if self.selection.len() == 1 {
            let order = self.current_view_order_shared();
            if let Some(id) = self.selection.in_order(&order).into_iter().next() {
                self.open_book(&id, window, cx);
            }
        }
    }

    pub(crate) fn toggle_focused_library_selection(&mut self, cx: &mut Context<Self>) {
        let (_, items) = self.library_nav_items();
        if let Some(cur) = self.focused_library_item.as_ref()
            && let Some(entry) = items.iter().find(|e| &e.focus == cur)
        {
            match &entry.focus {
                crate::app::state::LibraryFocus::Book(id) => {
                    self.selection.toggle(id);
                }
                crate::app::state::LibraryFocus::Group(_) => {
                    if let Some(ids) = &entry.member_ids {
                        self.toggle_group_selection(ids, cx);
                        return;
                    }
                }
            }
            cx.notify();
            return;
        }
        let order = self.current_view_order_shared();
        if let Some(first) = order.first() {
            self.selection.toggle(first);
            cx.notify();
        }
    }
}

pub(crate) struct LibraryNavEntry {
    pub(crate) focus: crate::app::state::LibraryFocus,
    row_ix: usize,
    member_ids: Option<Arc<[String]>>,
    group_name: Option<String>,
}
