//! Continue reading dashboard view presentation adapter.

use std::collections::HashSet;
use std::sync::Arc;

use gpui_kit::{AnyElement, Context, Window, px};

use crate::app::state::{CachedContinueRecent, ContinueReadingViewCache, Yomu};
use crate::ui;
use yomu::library::{Book, LibraryGroup, directory_groups};

impl Yomu {
    pub(crate) fn render_continue_reading_view(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = self.colors;
        let radius = px(self.radius_px());
        let yomu = cx.entity();

        let books = self.library.books();
        let thumb_size = self.library.settings().thumbnail_size;
        let group_series = self.library.settings().group_series;
        let sidebar_collapsed = self.is_sidebar_collapsed(window);
        let grid = ui::components::compute_responsive_grid(
            f32::from(window.viewport_size().width),
            !sidebar_collapsed,
            thumb_size,
        );
        let card_w = grid.card_w;
        let cover_h = grid.cover_h;

        let mutation_seq = self.library.mutation_seq();
        let progress_seq = self.progress_seq;
        let books_len = books.len();
        let cols = grid.cols;

        {
            let mut cache = self.continue_reading_view_cache.borrow_mut();
            let valid = cache.as_ref().is_some_and(|c| {
                c.mutation_seq == mutation_seq
                    && c.progress_seq == progress_seq
                    && c.books_len == books_len
                    && c.group_series == group_series
                    && c.cols == cols
            });

            if !valid {
                // Select top 4 in-progress books by last_read in O(N) without sorting the whole library.
                let mut top_in_progress: [Option<(usize, &Book)>; 4] = [None; 4];
                for (idx, book) in books.iter().enumerate().filter(|(_, b)| b.has_progress()) {
                    let mut candidate = Some((idx, book));
                    for slot in &mut top_in_progress {
                        match (*slot, candidate) {
                            (None, Some(c)) => {
                                *slot = Some(c);
                                break;
                            }
                            (Some(existing), Some(c)) if c.1.last_read > existing.1.last_read => {
                                *slot = Some(c);
                                candidate = Some(existing);
                            }
                            _ => {}
                        }
                    }
                }
                let hero_idx = top_in_progress[0]
                    .map(|(i, _)| i)
                    .or_else(|| (!books.is_empty()).then_some(0));
                let queue_indices: Vec<usize> = top_in_progress
                    .iter()
                    .skip(1)
                    .flatten()
                    .map(|(i, _)| *i)
                    .collect();

                let mut recent: Vec<CachedContinueRecent> = Vec::with_capacity(cols);
                if group_series {
                    let groups = directory_groups(books.iter());
                    let mut grouped_ids: HashSet<&str> = HashSet::new();
                    for group in &groups {
                        for b in &group.books {
                            grouped_ids.insert(b.id.as_str());
                        }
                    }

                    enum RecentEntry<'a> {
                        Group(&'a LibraryGroup<'a>, u64),
                        Book(usize, u64),
                    }

                    let mut entries: Vec<RecentEntry> = Vec::new();
                    for group in &groups {
                        let latest_added =
                            group.books.iter().map(|b| b.added_at).max().unwrap_or(0);
                        entries.push(RecentEntry::Group(group, latest_added));
                    }
                    for (idx, book) in books
                        .iter()
                        .enumerate()
                        .filter(|(_, b)| !grouped_ids.contains(b.id.as_str()))
                    {
                        entries.push(RecentEntry::Book(idx, book.added_at));
                    }

                    let k = cols.min(entries.len());
                    if k > 0 {
                        let time_of = |e: &RecentEntry<'_>| match e {
                            RecentEntry::Group(_, t) | RecentEntry::Book(_, t) => *t,
                        };
                        entries
                            .select_nth_unstable_by_key(k - 1, |e| std::cmp::Reverse(time_of(e)));
                        entries[..k].sort_by_key(|e| std::cmp::Reverse(time_of(e)));
                    }

                    for entry in entries.into_iter().take(k) {
                        match entry {
                            RecentEntry::Group(group, _) => {
                                let first = group.books[0];
                                let member_ids: Arc<[String]> = group
                                    .books
                                    .iter()
                                    .map(|b| b.id.clone())
                                    .collect::<Vec<_>>()
                                    .into();
                                recent.push(CachedContinueRecent::Group {
                                    key: group.key.clone(),
                                    name: group.name.clone(),
                                    count: group.books.len(),
                                    cover_id: first.id.clone(),
                                    member_ids,
                                });
                            }
                            RecentEntry::Book(index, _) => {
                                recent.push(CachedContinueRecent::Book { index });
                            }
                        }
                    }
                } else {
                    let mut indexed: Vec<(usize, u64)> = books
                        .iter()
                        .enumerate()
                        .map(|(i, b)| (i, b.added_at))
                        .collect();
                    let k = cols.min(indexed.len());
                    if k > 0 {
                        indexed.select_nth_unstable_by_key(k - 1, |&(_, t)| std::cmp::Reverse(t));
                        indexed[..k].sort_by_key(|&(_, t)| std::cmp::Reverse(t));
                    }
                    for (index, _) in indexed.into_iter().take(k) {
                        recent.push(CachedContinueRecent::Book { index });
                    }
                }

                *cache = Some(ContinueReadingViewCache {
                    mutation_seq,
                    progress_seq,
                    books_len,
                    group_series,
                    cols,
                    hero_idx,
                    queue_indices,
                    recent,
                });
            }
        }

        let cache_ref = self.continue_reading_view_cache.borrow();
        let Some(cached) = cache_ref.as_ref() else {
            return gpui_kit::IntoElement::into_any_element(gpui_kit::div());
        };

        let hero = cached.hero_idx.and_then(|idx| books.get(idx)).map(|book| {
            let cover_path = self.dirs.cover(&book.id);
            let display_title = book.title.as_str();
            let total = book.page_count;
            let current = book.display_page_number();
            let progress = book.progress();
            let chapter_label = format!("Page {current} of {total}");
            let genres = book
                .series
                .as_ref()
                .map(|s| vec![s.clone()])
                .unwrap_or_default();

            ui::continue_reading::ContinueReadingItem {
                book,
                cover_path,
                display_title,
                chapter_label,
                progress,
                genres,
            }
        });

        let queue: Vec<ui::continue_reading::ContinueReadingItem> = cached
            .queue_indices
            .iter()
            .filter_map(|&idx| books.get(idx))
            .map(|book| {
                let cover_path = self.dirs.cover(&book.id);
                let display_title = book.title.as_str();
                let current = book.display_page_number();
                let progress = book.progress();
                let chapter_label = format!("Page {current}");

                ui::continue_reading::ContinueReadingItem {
                    book,
                    cover_path,
                    display_title,
                    chapter_label,
                    progress,
                    genres: Vec::new(),
                }
            })
            .collect();

        let mut cards: Vec<AnyElement> = Vec::with_capacity(cached.recent.len());
        for entry in &cached.recent {
            match entry {
                CachedContinueRecent::Group {
                    key,
                    name,
                    count,
                    cover_id,
                    member_ids,
                } => {
                    let cover_path: Arc<std::path::Path> =
                        Arc::from(self.dirs.cover_for_size(cover_id, thumb_size).as_path());
                    let selection_state = ui::library_view::compute_group_selection_state(
                        member_ids.iter().map(String::as_str),
                        &self.selection,
                    );
                    cards.push(self.render_folder_card(
                        key,
                        name,
                        *count,
                        cover_path,
                        card_w,
                        cover_h,
                        radius,
                        selection_state,
                        Arc::clone(member_ids),
                        colors,
                        None,
                        &yomu,
                    ));
                }
                CachedContinueRecent::Book { index } => {
                    if let Some(book) = books.get(*index) {
                        cards.push(
                            self.render_book_card(book, card_w, cover_h, radius, colors, &yomu),
                        );
                    }
                }
            }
        }

        let hero_cover_w = (window.viewport_size().width * 0.11)
            .max(px(130.))
            .min(px(190.));
        let props = ui::continue_reading::ContinueReadingProps {
            scroll_handle: &self.continue_reading_scroll,
            hero,
            queue,
            recent_cards: cards,
            recent_gap: px(grid.gap),
            pad_x: px(grid.pad_x),
            colors,
            radius,
            border_px: self.border_px(),
            hero_cover_w,
        };

        ui::continue_reading::render_continue_reading_view(
            props,
            {
                let yomu = yomu.clone();
                move |id, window, cx| yomu.update(cx, |this, cx| this.open_book(id, window, cx))
            },
            {
                let yomu = yomu.clone();
                move |id, _, cx| {
                    yomu.update(cx, |this, cx| {
                        this.navigate_to(ui::sidebar::MainView::Details(id.to_string()), cx)
                    })
                }
            },
            {
                let yomu = yomu.clone();
                move |_, _, cx| {
                    yomu.update(cx, |this, cx| {
                        this.navigate_to(ui::sidebar::MainView::AllManga, cx)
                    })
                }
            },
            {
                let yomu = yomu.clone();
                move |id, menu, _window, cx| {
                    let yomu_menu = yomu.clone();
                    yomu.update(cx, |this, cx| {
                        this.build_book_context_menu(id, menu, yomu_menu, cx)
                    })
                }
            },
            {
                let yomu = yomu.clone();
                move |_, _, cx| {
                    yomu.update(cx, |this, cx| {
                        this.import_dialog(false, cx);
                    });
                }
            },
            {
                let yomu = yomu.clone();
                move |_, _, cx| {
                    yomu.update(cx, |this, cx| {
                        this.import_dialog(true, cx);
                    });
                }
            },
        )
    }
}
