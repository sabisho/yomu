//! Reader orchestration, page decoding queue, prefetch planning, and gesture navigation.

#![forbid(unsafe_code)]

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

use anyhow::Result;
use gpui_kit::{Context, RenderImage, TouchPhase, Window};
use image::Frame;
use yomu::{
    archive, imaging,
    layout::{self, Arrive, FitMode, PageLayout, ReadingDirection, Viewport},
    pagecache,
    util::now_secs,
    vim::{Amount, Dir},
};

use crate::app::reader_state::{Drag, Outgoing, Page, Reader};
use crate::app::state::{DRAG_THRESHOLD, EDGE_EPS, LINE_STEP, Side, WHEEL_LINE, Yomu};
use crate::ui::reader::{ReaderSyncOutcome, WheelParams, viewport_of};

struct ReaderInitPayload {
    pages: Vec<String>,
    rar_session: Option<Arc<archive::RarSession>>,
}

impl Yomu {
    // ------------------------------------------------------------------------------------
    // Opening and closing books
    // ------------------------------------------------------------------------------------

    pub(crate) fn open_book(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_quitting {
            return;
        }
        let Some(book) = self.library.get(id).cloned() else {
            return;
        };

        self.selection.clear();
        self.view_back_swipe.reset();
        self.search_active = false;
        self.search_query.clear();
        if let Some(input) = &self.search_input {
            input.update(cx, |state, cx| {
                state.set_value("", window, cx);
            });
        }
        window.set_window_title(&book.title);
        window.focus(&self.focus_handle, cx);

        self.cleanup_current_reader();
        self.cover_cache.update(cx, |cache, cx| {
            cache.trim_for_reader(32, 24 * 1024 * 1024, window, cx);
        });
        self.drain_garbage(window);

        let settings = self.library.settings().clone();
        let init_cancel = Arc::new(AtomicBool::new(false));
        let mut reader = Reader::new(&book, &settings);
        reader.init_cancel = Some(init_cancel.clone());
        self.reader = Some(reader);

        // Perform existence check, archive page listing, format detection, and RAR
        // session initialization off the UI thread with cooperative cancellation.
        let (path, kind, book_id, title) = (book.path, book.kind, book.id, book.title);
        let init_cancel_bg = init_cancel.clone();
        let task = cx.background_executor().spawn(async move {
            if init_cancel_bg.load(Ordering::Relaxed) {
                anyhow::bail!("reader initialization cancelled");
            }
            if let Err(err) = std::fs::metadata(&path) {
                if err.kind() == std::io::ErrorKind::NotFound {
                    anyhow::bail!("“{title}” is missing from disk");
                }
                return Err(
                    anyhow::Error::new(err).context(format!("accessing {}", path.display()))
                );
            }
            let (pages, format) = archive::list_pages_with_format(&path, kind)?;
            if init_cancel_bg.load(Ordering::Relaxed) {
                anyhow::bail!("reader initialization cancelled");
            }
            let rar_session = if format == Some(archive::ArchiveFormat::Rar) {
                Some(Arc::new(archive::RarSession::open(&path)?))
            } else {
                None
            };
            if init_cancel_bg.load(Ordering::Relaxed) {
                drop(rar_session);
                anyhow::bail!("reader initialization cancelled");
            }
            anyhow::Ok(ReaderInitPayload { pages, rar_session })
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.reader_initialized(book_id, init_cancel, result, cx)
            })
            .ok();
        })
        .detach();

        self.sync_reader_chrome(cx);
        cx.notify();
    }

    fn reader_initialized(
        &mut self,
        book_id: String,
        init_cancel: Arc<AtomicBool>,
        result: Result<ReaderInitPayload>,
        cx: &mut Context<Self>,
    ) {
        if self.is_quitting {
            return;
        }
        let Some(reader) = self.reader.as_mut() else {
            return;
        };
        let is_current = reader
            .init_cancel
            .as_ref()
            .is_some_and(|active| Arc::ptr_eq(active, &init_cancel));
        if reader.book_id != book_id || !is_current || init_cancel.load(Ordering::Relaxed) {
            return;
        }
        reader.init_cancel = None;
        match result {
            Ok(payload) => {
                reader.rar_session = payload.rar_session;
                self.pages_listed(book_id, Ok(payload.pages), cx);
            }
            Err(err) => {
                let msg = format!("{err:#}");
                if msg.contains("missing from disk") {
                    self.cleanup_current_reader();
                    self.sync_reader_chrome(cx);
                    let _ = self.window_handle.update(cx, |_, window, _| {
                        window.set_window_title("yomu");
                    });
                    self.show_toast(msg, cx);
                } else {
                    reader.error = Some(msg);
                    cx.notify();
                }
            }
        }
    }

    pub(crate) fn pages_listed(
        &mut self,
        book_id: String,
        result: Result<Vec<String>>,
        cx: &mut Context<Self>,
    ) {
        if self.is_quitting {
            return;
        }
        let Some(reader) = self.reader.as_mut() else {
            return;
        };

        if reader.book_id != book_id {
            return;
        }
        match result {
            Ok(pages) if pages.is_empty() => reader.error = Some("no pages found".into()),
            Ok(pages) => {
                reader.total = pages.len();
                reader.page = reader.page.min(pages.len() - 1);
                let (page, total) = (reader.page, pages.len());
                let mut orig_sizes = vec![None; total];
                if let Some(book) = self.library.get(&book_id) {
                    for (ix, name) in pages.iter().enumerate() {
                        if let Some(&dims) = book.page_dimensions.get(name) {
                            orig_sizes[ix] = Some(dims);
                        }
                    }
                    reader.spread_overrides = book.spread_overrides.clone();
                }
                reader.orig_sizes = orig_sizes;
                reader.layout_version += 1;
                reader.pages = Some(Arc::new(pages.clone()));
                reader.rebuild_spread_plan();

                let is_rar = reader.rar_session.is_some();
                let unprobed: Vec<(usize, String)> = if is_rar {
                    // RAR/CBR lacks random-access header-only probing without stopping the stream,
                    // so scope eager probing to a local window around `page` and populate remaining
                    // pages lazily as they are decoded.
                    let start = page.saturating_sub(4);
                    let end = (page + 12).min(total.saturating_sub(1));
                    (start..=end)
                        .filter(|&ix| reader.orig_sizes[ix].is_none())
                        .map(|ix| (ix, pages[ix].clone()))
                        .collect()
                } else {
                    reader
                        .orig_sizes
                        .iter()
                        .enumerate()
                        .filter(|(_, size)| size.is_none())
                        .map(|(ix, _)| (ix, pages[ix].clone()))
                        .collect()
                };
                let path = reader.path.clone();
                let kind = reader.kind;

                let cancel = if !unprobed.is_empty() {
                    let cancel = Arc::new(AtomicBool::new(false));
                    reader.probe_cancel = Some(cancel.clone());
                    Some(cancel)
                } else {
                    None
                };

                let mut page_count_changed = false;
                if self
                    .library
                    .get(&book_id)
                    .is_some_and(|book| book.page_count != total)
                    && let Some(book) = self.library.get_mut(&book_id)
                {
                    book.page_count = total;
                    page_count_changed = true;
                }
                let opened_at = now_secs();
                self.library
                    .update_progress(&book_id, page, true, Some(opened_at));
                self.progress.set(&book_id, page, true, Some(opened_at));
                self.save_progress_debounced(cx);
                if page_count_changed {
                    self.save_library(cx);
                }

                if let Some(cancel) = cancel {
                    let probe_book_id = book_id.clone();
                    let probe_cancel = cancel.clone();
                    let task = cx.background_executor().spawn(async move {
                        archive::probe_pages_dimensions(&path, kind, &unprobed, Some(&probe_cancel))
                    });
                    cx.spawn(async move |this, cx| {
                        let probed = task.await;
                        this.update(cx, |this, cx| {
                            this.pages_probed(probe_book_id, cancel, probed, cx);
                        })
                        .ok();
                    })
                    .detach();
                }
            }
            Err(err) => reader.error = Some(format!("{err:#}")),
        }
        self.sync_reader_chrome(cx);
        cx.notify();
    }

    pub(crate) fn pages_probed(
        &mut self,
        book_id: String,
        cancel: Arc<AtomicBool>,
        probed: Vec<(usize, String, (u32, u32))>,
        cx: &mut Context<Self>,
    ) {
        if self.is_quitting {
            return;
        }
        let Some(reader) = self.reader.as_mut() else {
            return;
        };
        let is_current = reader
            .probe_cancel
            .as_ref()
            .is_some_and(|active| Arc::ptr_eq(active, &cancel));
        if reader.book_id != book_id || !is_current || cancel.load(Ordering::Relaxed) {
            return;
        }
        reader.probe_cancel = None;
        if probed.is_empty() {
            return;
        }
        let mut changed = false;
        for (ix, name, dims) in probed {
            if let Some(slot) = reader.orig_sizes.get_mut(ix)
                && slot.is_none()
            {
                *slot = Some(dims);
                changed = true;
            }
            if let Some(book) = self.library.get_mut(&book_id) {
                book.insert_page_dimension(name, dims);
            }
        }
        if changed {
            reader.layout_version += 1;
            reader.rebuild_spread_plan();
            self.save_library_debounced(cx);
            cx.notify();
        }
    }

    pub(crate) fn cleanup_current_reader(&mut self) {
        self.reader_header_menu_mask = 0;
        self.reader_stillness_timer_active = false;
        self.reader_swipe_timer_active = false;
        if let Some(mut reader) = self.reader.take() {
            if let Some(ref cancel) = reader.init_cancel {
                cancel.store(true, Ordering::Relaxed);
            }
            if let Some(ref cancel) = reader.probe_cancel {
                cancel.store(true, Ordering::Relaxed);
            }
            for token in reader.cancellations.values() {
                token.store(true, Ordering::Relaxed);
            }
            if let Some(session) = reader.rar_session.take() {
                let _ = std::thread::Builder::new()
                    .name("rar-session-drop".into())
                    .spawn(move || drop(session));
            }
            self.garbage.extend(reader.into_images());
        }
    }

    pub(crate) fn drain_garbage(&mut self, window: &mut Window) {
        for image in self.garbage.drain(..) {
            let _ = window.drop_image(image);
        }
    }

    pub(crate) fn close_book(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_quitting {
            return;
        }
        self.cleanup_current_reader();
        self.sync_reader_chrome(cx);
        self.cover_cache.update(cx, |cache, cx| {
            cache.trim_for_reader(32, 24 * 1024 * 1024, window, cx);
        });
        self.drain_garbage(window);
        jemalloc_purge();
        self.last_frame = None;
        self.hud = None;
        self.cursor_pos = None;
        window.set_window_title("yomu");
        window.focus(&self.focus_handle, cx);
        self.save_progress(cx);
        cx.notify();
    }

    /// Resolves the natural-sorted volume list for the currently open book's series
    /// (or parent directory group when `series` is unset) and opens the adjacent volume.
    pub(crate) fn step_volume(
        &mut self,
        forward: bool,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_quitting {
            return;
        }
        let Some(current_id) = self.reader.as_ref().map(|r| r.book_id.clone()) else {
            return;
        };
        let Some(current_book) = self.library.get(&current_id).cloned() else {
            return;
        };

        let mut volumes: Vec<&yomu::library::Book> = self
            .library
            .books()
            .iter()
            .filter(|b| yomu::library::book_matches_book_group(b, &current_book))
            .collect();

        volumes.sort_by(|a, b| {
            yomu::util::natural_cmp(&a.title, &b.title).then_with(|| a.id.cmp(&b.id))
        });

        if volumes.len() <= 1 {
            self.show_hud("No other volumes in this series", cx);
            return;
        }
        let Some(pos) = volumes.iter().position(|b| b.id == current_id) else {
            return;
        };
        let target_id = if forward {
            if pos + 1 >= volumes.len() {
                self.show_hud("Already at the last volume", cx);
                return;
            }
            volumes[pos + 1].id.clone()
        } else {
            if pos == 0 {
                self.show_hud("Already at the first volume", cx);
                return;
            }
            volumes[pos - 1].id.clone()
        };

        let Some(target_book) = self.library.get(&target_id).cloned() else {
            return;
        };
        let (target_path, target_kind, target_title) =
            (target_book.path, target_book.kind, target_book.title);
        let probe = cx.background_executor().spawn(async move {
            if let Err(err) = std::fs::metadata(&target_path) {
                if err.kind() == std::io::ErrorKind::NotFound {
                    anyhow::bail!("“{target_title}” is missing from disk");
                }
                return Err(
                    anyhow::Error::new(err).context(format!("accessing {}", target_path.display()))
                );
            }
            let (pages, _) = archive::list_pages_with_format(&target_path, target_kind)?;
            if pages.is_empty() {
                anyhow::bail!("“{target_title}” has no readable pages");
            }
            anyhow::Ok(())
        });

        let window_handle = self.window_handle;
        cx.spawn(async move |this, cx| {
            let result = probe.await;
            let _ = window_handle.update(cx, move |_, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    if this.is_quitting {
                        return;
                    }
                    if !this
                        .reader
                        .as_ref()
                        .is_some_and(|r| r.book_id == current_id)
                    {
                        return;
                    }
                    match result {
                        Ok(()) => {
                            this.save_progress(cx);
                            this.open_book(&target_id, window, cx);
                        }
                        Err(err) => {
                            this.show_toast(format!("{err:#}"), cx);
                        }
                    }
                });
            });
        })
        .detach();
    }

    // ------------------------------------------------------------------------------------
    // Page turning & navigation
    // ------------------------------------------------------------------------------------

    pub(crate) fn goto_page(&mut self, target: usize, arrive: Arrive, cx: &mut Context<Self>) {
        self.goto_page_inner(target, arrive, 0.0, cx);
    }

    fn goto_page_inner(
        &mut self,
        target: usize,
        arrive: Arrive,
        out_start: f32,
        cx: &mut Context<Self>,
    ) {
        if self.is_quitting {
            return;
        }
        let Some(reader) = self.reader.as_mut() else {
            return;
        };
        if reader.pages.is_none() || reader.total == 0 {
            return;
        }
        let target = target.min(reader.total - 1);
        if out_start == 0.0 {
            reader.swipe.reset();
        }
        if target == reader.page {
            reader.arrive = Some(arrive);
            reader.drag = None;
            cx.notify();
            return;
        }
        // The reading position changes immediately; the slide is only a visual that catches up.
        let same_spread = reader.is_double_page_active()
            && reader.current_spread_index() == reader.spread_index_for_page(target);
        if !same_spread {
            if out_start == 0.0 {
                reader.begin_transition(target > reader.page, !reader.continuous);
            } else {
                reader.begin_transition_from(target > reader.page, !reader.continuous, out_start);
            }
        }
        reader.page = target;
        reader.arrive = Some(arrive);
        reader.drag = None;
        let book_id = reader.book_id.clone();
        self.library
            .update_progress(&book_id, target, true, Some(now_secs()));
        self.progress.set(&book_id, target, true, Some(now_secs()));
        self.save_progress_debounced(cx);
        self.sync_reader_chrome(cx);
        cx.notify();
    }

    /// A jump that `''` can undo (`gg`, `G`, `12G`, `:12`, marks).
    pub(crate) fn jump_to(&mut self, target: usize, cx: &mut Context<Self>) {
        if let Some(reader) = self.reader.as_mut() {
            let clamped = target.min(reader.total.saturating_sub(1));
            if clamped != reader.page {
                reader.back_page = Some(reader.page);
            }
        }
        self.goto_page(target, Arrive::Start, cx);
    }

    pub(crate) fn turn_by(
        &mut self,
        forward: bool,
        count: usize,
        arrive: Arrive,
        cx: &mut Context<Self>,
    ) {
        self.turn_by_inner(forward, count, arrive, 0.0, cx);
    }

    fn turn_by_inner(
        &mut self,
        forward: bool,
        count: usize,
        arrive: Arrive,
        out_start: f32,
        cx: &mut Context<Self>,
    ) {
        let Some(reader) = self.reader.as_ref() else {
            return;
        };
        let page = reader.page;
        let target = if reader.is_double_page_active() {
            let current_s = reader.current_spread_index();
            let total_s = reader.total_spreads();
            let target_s = if forward {
                current_s
                    .saturating_add(count)
                    .min(total_s.saturating_sub(1))
            } else {
                current_s.saturating_sub(count)
            };
            if let Some(pages) = reader.pages_for_spread(target_s) {
                pages.primary
            } else {
                page
            }
        } else if forward {
            page.saturating_add(count)
        } else {
            page.saturating_sub(count)
        };
        self.goto_page_inner(target, arrive, out_start, cx);
    }

    /// Screen-edge clicks: left goes back in LTR (forward in RTL), right advances in LTR (back in RTL).
    pub(crate) fn step(&mut self, side: Side, cx: &mut Context<Self>) {
        let Some(reader) = self.reader.as_ref() else {
            return;
        };
        let is_rtl = reader.reading_direction.is_rtl();
        let forward = match side {
            Side::Right => !is_rtl,
            Side::Left => is_rtl,
        };
        let arrive = if forward { Arrive::Start } else { Arrive::End };
        self.turn_by(forward, 1, arrive, cx);
    }

    // ------------------------------------------------------------------------------------
    // Scrolling, zooming, fit modes
    // ------------------------------------------------------------------------------------

    /// `j`/`k`/`h`/`l`/space/etc. Scrolls the page; when the page cannot scroll any further in
    /// that direction (or does not overflow at all) it turns the page instead.
    pub(crate) fn scroll(
        &mut self,
        dir: Dir,
        amount: Amount,
        count: usize,
        vp: Viewport,
        cx: &mut Context<Self>,
    ) {
        let count = count.max(1);
        let Some(reader) = self.reader.as_mut() else {
            return;
        };
        let Some(display) = reader.settle(&vp) else {
            return;
        };
        let max = if reader.continuous {
            let doc_height = reader.continuous_total_height(&vp);
            (
                (display.0 - vp.width).max(0.0),
                (doc_height - vp.height).max(0.0),
            )
        } else {
            layout::max_offset(display, &vp)
        };
        let vertical = matches!(dir, Dir::Up | Dir::Down);
        let positive = matches!(dir, Dir::Down | Dir::Right);
        // Edge checks and repeated presses work on where the scroll is *heading*, so pressing
        // `j` several times quickly accumulates instead of restarting from the glide's position.
        let (axis_max, view, current) = if vertical {
            (max.1, vp.height, reader.scroll_target.1)
        } else {
            (max.0, vp.width, reader.scroll_target.0)
        };

        let is_rtl = reader.reading_direction.is_rtl();
        let turn_forward = if vertical {
            positive
        } else if is_rtl {
            matches!(dir, Dir::Left)
        } else {
            matches!(dir, Dir::Right)
        };
        let arrive = if turn_forward {
            Arrive::Start
        } else {
            Arrive::End
        };

        if axis_max <= EDGE_EPS && !(reader.continuous && vertical) {
            self.turn_by(turn_forward, count, arrive, cx);
            return;
        }
        let at_end = if positive {
            current >= axis_max - EDGE_EPS
        } else {
            current <= EDGE_EPS
        };
        if at_end && !(reader.continuous && vertical) {
            self.turn_by(turn_forward, count, arrive, cx);
            return;
        }

        let step = match amount {
            Amount::Line => LINE_STEP,
            Amount::HalfPage => view * 0.5,
            Amount::Page => view * 0.9,
        };
        let delta = step * count as f32 * if positive { 1.0 } else { -1.0 };
        let target = (current + delta).clamp(0.0, axis_max);
        if vertical {
            reader.scroll_target.1 = target;
        } else {
            reader.scroll_target.0 = target;
        }
        cx.notify();
    }

    pub(crate) fn scroll_vertical_to(
        &mut self,
        fraction: f32,
        vp: Viewport,
        cx: &mut Context<Self>,
    ) {
        let Some(reader) = self.reader.as_mut() else {
            return;
        };
        let Some(display) = reader.settle(&vp) else {
            return;
        };
        let max = if reader.continuous {
            (reader.continuous_total_height(&vp) - vp.height).max(0.0)
        } else {
            layout::max_offset(display, &vp).1
        };
        reader.scroll_target.1 = max * fraction;
        cx.notify();
    }

    pub(crate) fn zoom_to(
        &mut self,
        zoom: f32,
        anchor: (f32, f32),
        vp: Viewport,
        cx: &mut Context<Self>,
    ) {
        self.zoom_to_inner(zoom, anchor, vp, true, cx);
    }

    fn zoom_to_inner(
        &mut self,
        zoom: f32,
        anchor: (f32, f32),
        vp: Viewport,
        commit: bool,
        cx: &mut Context<Self>,
    ) {
        let message = {
            let Some(reader) = self.reader.as_mut() else {
                return;
            };
            let Some(old_display) = reader.settle(&vp) else {
                return;
            };
            if reader.continuous {
                let old_zoom = reader.zoom;
                let old_doc = reader.continuous_total_height(&vp);
                let zoom = layout::clamp_zoom(zoom);
                reader.zoom = zoom;
                let new_doc = reader.continuous_total_height(&vp);

                if old_zoom > 1e-4 {
                    let zoom_ratio = zoom / old_zoom;
                    let target_y = (reader.off.1 + anchor.1) * zoom_ratio - anchor.1;
                    let max_y = (new_doc - vp.height).max(0.0);
                    reader.scroll_target.1 = target_y.clamp(0.0, max_y);
                } else if old_doc > vp.height {
                    reader.scroll_target.1 = reader.scroll_target.1 / (old_doc - vp.height)
                        * (new_doc - vp.height).max(0.0);
                } else {
                    reader.scroll_target.1 = 0.0;
                }

                let new_width = vp.width * zoom;
                let max_x = (new_width - vp.width).max(0.0);
                if max_x > 0.0 && old_display.0 > 0.0 {
                    let old_left = (vp.width - old_display.0) / 2.0 - reader.off.0;
                    let fraction_x = (anchor.0 - old_left) / old_display.0;
                    let new_left = anchor.0 - fraction_x * new_width;
                    let target_x = (vp.width - new_width) / 2.0 - new_left;
                    reader.scroll_target.0 = target_x.clamp(0.0, max_x);
                } else {
                    reader.scroll_target.0 = 0.0;
                }

                reader.off = reader.scroll_target;
                reader.cancel_transition();
                format!("continuous · {}%", (zoom * 100.0).round() as i32)
            } else if reader.is_double_page_active() {
                let vis = reader.active_visual_spread();
                let zoom = layout::clamp_zoom(zoom);
                let (new_display, new_spread_size) =
                    if let (Some(left_idx), Some(right_idx)) = (vis.left_page, vis.right_page) {
                        let left_orig = reader.page_orig_size(left_idx);
                        let right_orig = reader.page_orig_size(right_idx);
                        if let Some((lo, ro)) = match (left_orig, right_orig) {
                            (Some(l), Some(r)) => Some((l, r)),
                            (Some(l), None) => Some((l, l)),
                            (None, Some(r)) => Some((r, r)),
                            (None, None) => None,
                        } {
                            let (ld, rd) = layout::spread_display_sizes(
                                reader.fit,
                                zoom,
                                lo,
                                ro,
                                layout::SPREAD_GAP,
                                &vp,
                            );
                            let spread_sz = (ld.0 + layout::SPREAD_GAP + rd.0, ld.1.max(rd.1));
                            (spread_sz, spread_sz)
                        } else {
                            return;
                        }
                    } else {
                        let single_idx = vis.left_page.or(vis.right_page).unwrap_or(reader.page);
                        if let Some(orig) = reader.page_orig_size(single_idx) {
                            let disp = layout::display_size(reader.fit, zoom, orig, &vp);
                            (disp, disp)
                        } else {
                            return;
                        }
                    };
                let old_origin = layout::origin(reader.off, old_display, &vp);
                let off = layout::zoom_anchor_offset(old_origin, old_display, new_display, anchor);
                reader.cancel_transition();
                reader.zoom = zoom;
                reader.set_scroll(layout::clamp_offset(off, new_spread_size, &vp));
                format!(
                    "{} · {}%",
                    reader.fit.label(),
                    (zoom * 100.0).round() as i32
                )
            } else {
                let Some(orig) = reader.page_orig_size(reader.page) else {
                    return;
                };
                let zoom = layout::clamp_zoom(zoom);
                let old_origin = layout::origin(reader.off, old_display, &vp);
                let new_display = layout::display_size(reader.fit, zoom, orig, &vp);
                let off = layout::zoom_anchor_offset(old_origin, old_display, new_display, anchor);
                reader.cancel_transition();
                reader.zoom = zoom;
                reader.set_scroll(layout::clamp_offset(off, new_display, &vp));
                format!(
                    "{} · {}%",
                    reader.fit.label(),
                    (zoom * 100.0).round() as i32
                )
            }
        };
        if self.library.settings().remember_zoom
            && let Some(reader) = self.reader.as_ref()
        {
            self.library.settings_mut().zoom = reader.zoom;
            if commit {
                self.save_library_debounced(cx);
            }
        }
        if commit {
            self.show_hud(message, cx);
        } else {
            self.hud_seq = self.hud_seq.wrapping_add(1);
            self.hud = Some(message.into());
            cx.notify();
        }
    }

    pub(crate) fn zoom_by(
        &mut self,
        factor: f32,
        anchor: (f32, f32),
        vp: Viewport,
        cx: &mut Context<Self>,
    ) {
        let Some(zoom) = self.reader.as_ref().map(|r| r.zoom) else {
            return;
        };
        self.zoom_to(zoom * factor, anchor, vp, cx);
    }

    pub(crate) fn set_fit(&mut self, mode: FitMode, cx: &mut Context<Self>) {
        if self.is_quitting {
            return;
        }
        if let Some(reader) = self.reader.as_mut() {
            reader.cancel_transition();
            reader.fit = mode;
            reader.zoom = 1.0;
            reader.arrive = Some(Arrive::Start);
            self.show_hud(mode.label(), cx);
        }
        self.library.settings_mut().fit = mode;
        if self.library.settings().remember_zoom {
            self.library.settings_mut().zoom = 1.0;
        }
        self.save_library(cx);
        self.sync_reader_chrome(cx);
        cx.notify();
    }

    pub(crate) fn set_remember_zoom(&mut self, value: Option<bool>, cx: &mut Context<Self>) {
        if self.is_quitting {
            return;
        }
        let next = value.unwrap_or(!self.library.settings().remember_zoom);
        self.library.settings_mut().remember_zoom = next;
        if next && let Some(reader) = self.reader.as_ref() {
            self.library.settings_mut().zoom = reader.zoom;
        }
        self.save_library(cx);
        self.show_hud(
            if next {
                "Remember Zoom On"
            } else {
                "Remember Zoom Off"
            },
            cx,
        );
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn reset_zoom(&mut self, cx: &mut Context<Self>) {
        self.library.settings_mut().zoom = 1.0;
        if let Some(reader) = self.reader.as_mut() {
            reader.zoom = 1.0;
            reader.cancel_transition();
            reader.arrive = Some(Arrive::Start);
        }
        self.save_library(cx);
        self.show_hud("Zoom Reset (100%)", cx);
        cx.notify();
    }

    fn apply_continuous_webcomics_change(&mut self, cx: &mut Context<Self>) {
        let continuous = self.library.settings().continuous;
        let webcomics = self.library.settings().webcomics;
        if let Some(reader) = self.reader.as_mut() {
            reader.webcomics = webcomics;
            reader.continuous = continuous || webcomics;
            reader.zoom = 1.0;
            reader.off = (0.0, 0.0);
            reader.scroll_target = (0.0, 0.0);
            reader.arrive = Some(Arrive::Start);
            reader.cancel_transition();
        }
        if self.library.settings().remember_zoom {
            self.library.settings_mut().zoom = 1.0;
        }
        self.save_library(cx);
        self.show_hud(
            if webcomics {
                "Webcomics Mode"
            } else if continuous {
                "Continuous Scrolling"
            } else {
                "Single Page"
            },
            cx,
        );
        self.sync_reader_chrome(cx);
    }

    pub(crate) fn set_continuous(&mut self, value: Option<bool>, cx: &mut Context<Self>) {
        if self.is_quitting {
            return;
        }
        let next = value.unwrap_or(!self.library.settings().continuous);
        self.library.settings_mut().continuous = next;
        self.apply_continuous_webcomics_change(cx);
    }

    pub(crate) fn set_webcomics(&mut self, value: Option<bool>, cx: &mut Context<Self>) {
        if self.is_quitting {
            return;
        }
        let next = value.unwrap_or(!self.library.settings().webcomics);
        self.library.settings_mut().webcomics = next;
        self.apply_continuous_webcomics_change(cx);
    }

    // ------------------------------------------------------------------------------------
    // Gestures and interactions
    // ------------------------------------------------------------------------------------

    pub(crate) fn on_wheel(&mut self, params: WheelParams, cx: &mut Context<Self>) {
        if self.is_quitting {
            return;
        }
        let WheelParams {
            delta,
            zoom,
            at,
            discrete,
            touch_phase,
            vp,
        } = params;
        let (dx, dy) = delta;
        let Some(reader) = self.reader.as_mut() else {
            return;
        };

        let now = Instant::now();
        if touch_phase == TouchPhase::Started || touch_phase == TouchPhase::Cancelled || discrete {
            reader.swipe.reset();
        } else if touch_phase == TouchPhase::Ended && !reader.continuous && reader.swipe.is_active()
        {
            let (can_left, can_right) = reader.can_swipe_directions();
            let rel = reader.swipe.release(vp.width, can_left, can_right);
            self.apply_swipe_release(rel, cx);
            return;
        }
        if touch_phase == TouchPhase::Started
            || touch_phase == TouchPhase::Cancelled
            || discrete
            || reader.kinetic.has_active_inertia()
        {
            reader.kinetic.reset();
        }

        let Some(display) = reader.settle(&vp) else {
            return;
        };

        if zoom {
            reader.kinetic.cancel_inertia();
            reader.swipe.reset();
            // Wheel up (positive) zooms in, anchored at the pointer.
            self.zoom_by(1.2f32.powf(dy / WHEEL_LINE), at, vp, cx);
            return;
        }

        let max = if reader.continuous {
            reader.swipe.reset();
            let doc_height = reader.continuous_total_height(&vp);
            (
                (display.0 - vp.width).max(0.0),
                (doc_height - vp.height).max(0.0),
            )
        } else {
            layout::max_offset(display, &vp)
        };

        let can_scroll_x = max.0 > EDGE_EPS;
        let can_scroll_y = max.1 > EDGE_EPS || reader.continuous;
        if !discrete
            && !reader.swipe.is_active()
            && (can_scroll_x || can_scroll_y)
            && (dx.abs() > 0.001 || dy.abs() > 0.001)
            && touch_phase != TouchPhase::Cancelled
        {
            // Delta displacement in offset space is (-dx, -dy)
            reader.kinetic.push_motion(now, -dx, -dy);
        }

        if touch_phase == TouchPhase::Ended
            && !reader.swipe.is_active()
            && (can_scroll_x || can_scroll_y)
            && reader.kinetic.end_touch(now, true)
        {
            cx.notify();
            return;
        }

        if reader.continuous {
            let target = (reader.scroll_target.1 - dy).clamp(0.0, max.1);
            reader.scroll_target.1 = target;
            if !discrete {
                reader.off.1 = target;
            }
            if max.0 > EDGE_EPS {
                let target_x = (reader.scroll_target.0 - dx).clamp(0.0, max.0);
                reader.scroll_target.0 = target_x;
                if !discrete {
                    reader.off.0 = target_x;
                }
            }
        } else {
            if max.1 > EDGE_EPS && !reader.swipe.is_active() {
                // Wheel down gives a negative dy and should move further down the page.
                let at_bottom = reader.scroll_target.1 >= max.1 - EDGE_EPS;
                let at_top = reader.scroll_target.1 <= EDGE_EPS;
                if discrete && ((dy < 0.0 && at_bottom) || (dy > 0.0 && at_top)) {
                    let forward = dy < 0.0;
                    let arrive = if forward { Arrive::Start } else { Arrive::End };
                    self.turn_by(forward, 1, arrive, cx);
                    return;
                }
                let target = (reader.scroll_target.1 - dy).clamp(0.0, max.1);
                reader.scroll_target.1 = target;
                if !discrete {
                    // Touchpads already send a smooth stream of small deltas: follow them 1:1.
                    reader.off.1 = target;
                }
            } else if discrete && dy != 0.0 {
                let forward = dy < 0.0;
                let arrive = if forward { Arrive::Start } else { Arrive::End };
                self.turn_by(forward, 1, arrive, cx);
                return;
            }

            if dx.abs() > 0.001 {
                let at_right_edge = reader.scroll_target.0 >= max.0 - EDGE_EPS;
                let at_left_edge = reader.scroll_target.0 <= EDGE_EPS;
                let can_pan_x = max.0 > EDGE_EPS
                    && ((dx < 0.0 && !at_right_edge) || (dx > 0.0 && !at_left_edge));
                if can_pan_x && !reader.swipe.is_active() {
                    let target = (reader.scroll_target.0 - dx).clamp(0.0, max.0);
                    reader.scroll_target.0 = target;
                    if !discrete {
                        reader.off.0 = target;
                        reader.swipe.mark_locked(now);
                    }
                } else if discrete {
                    if dx.abs() > dy.abs() || dy == 0.0 {
                        let swiped_left = dx < 0.0;
                        let forward = if reader.reading_direction.is_rtl() {
                            !swiped_left
                        } else {
                            swiped_left
                        };
                        let arrive = if forward { Arrive::Start } else { Arrive::End };
                        self.turn_by(forward, 1, arrive, cx);
                        return;
                    }
                } else if touch_phase != TouchPhase::Ended {
                    let (can_left, can_right) = reader.can_swipe_directions();
                    if reader
                        .swipe
                        .feed_drag(now, dx, dy, can_left, can_right, vp.width)
                    {
                        reader.cancel_transition();
                    }
                }
            }
        }
        let awaiting_swipe_release = !cfg!(target_os = "macos")
            && !discrete
            && !reader.continuous
            && reader.swipe.is_awaiting_release();
        let awaiting_stillness = !cfg!(target_os = "macos")
            && !discrete
            && (can_scroll_x || can_scroll_y)
            && reader.kinetic.is_awaiting_release();
        if awaiting_swipe_release {
            self.schedule_reader_swipe_release_check(cx);
        }
        if awaiting_stillness {
            self.schedule_reader_stillness_check(cx);
        }
        cx.notify();
    }

    fn apply_swipe_release(&mut self, release: yomu::motion::SwipeRelease, cx: &mut Context<Self>) {
        match release {
            yomu::motion::SwipeRelease::None => {}
            yomu::motion::SwipeRelease::SnapBack => {
                cx.notify();
            }
            yomu::motion::SwipeRelease::Commit {
                swiped_left,
                start_shift,
            } => {
                let Some(reader) = self.reader.as_ref() else {
                    return;
                };
                let forward = if reader.reading_direction.is_rtl() {
                    !swiped_left
                } else {
                    swiped_left
                };
                let arrive = if forward { Arrive::Start } else { Arrive::End };
                self.turn_by_inner(forward, 1, arrive, start_shift, cx);
            }
        }
    }

    fn schedule_reader_swipe_release_check(&mut self, cx: &mut Context<Self>) {
        if self.reader_swipe_timer_active {
            return;
        }
        self.reader_swipe_timer_active = true;
        cx.spawn(async move |this, cx| {
            let mut wait = yomu::motion::SWIPE_RELEASE_TIMEOUT;
            loop {
                cx.background_executor().timer(wait).await;
                let mut next_wait = None;
                let updated = this.update(cx, |this, cx| {
                    if this.is_quitting {
                        this.reader_swipe_timer_active = false;
                        return;
                    }
                    let Some(reader) = this.reader.as_mut() else {
                        this.reader_swipe_timer_active = false;
                        return;
                    };
                    let now = Instant::now();
                    if let Some(remaining) = reader.swipe.remaining_release_timeout(now)
                        && !remaining.is_zero()
                    {
                        next_wait = Some(remaining);
                        return;
                    }
                    this.reader_swipe_timer_active = false;
                    let vp_w = reader.viewport.width;
                    let (can_left, can_right) = reader.can_swipe_directions();
                    let release = reader
                        .swipe
                        .check_release_timeout(now, vp_w, can_left, can_right);
                    this.apply_swipe_release(release, cx);
                });
                if updated.is_err() {
                    break;
                }
                match next_wait {
                    Some(rem) => wait = rem,
                    None => break,
                }
            }
        })
        .detach();
    }

    fn schedule_reader_stillness_check(&mut self, cx: &mut Context<Self>) {
        if self.reader_stillness_timer_active {
            return;
        }
        self.reader_stillness_timer_active = true;
        cx.spawn(async move |this, cx| {
            let mut wait = yomu::motion::INERTIA_STILLNESS_THRESHOLD;
            loop {
                cx.background_executor().timer(wait).await;
                let mut next_wait = None;
                let updated = this.update(cx, |this, cx| {
                    if this.is_quitting {
                        this.reader_stillness_timer_active = false;
                        return;
                    }
                    let Some(reader) = this.reader.as_mut() else {
                        this.reader_stillness_timer_active = false;
                        return;
                    };
                    let now = Instant::now();
                    if let Some(remaining) = reader.kinetic.remaining_stillness_timeout(now)
                        && !remaining.is_zero()
                    {
                        next_wait = Some(remaining);
                        return;
                    }
                    this.reader_stillness_timer_active = false;
                    if reader.kinetic.check_stillness_timeout(now, true) {
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    break;
                }
                match next_wait {
                    Some(rem) => wait = rem,
                    None => break,
                }
            }
        })
        .detach();
    }

    pub(crate) fn on_pinch(
        &mut self,
        at: (f32, f32),
        delta: f32,
        phase: TouchPhase,
        vp: Viewport,
        cx: &mut Context<Self>,
    ) {
        if self.is_quitting || self.overlay.is_some() {
            return;
        }
        let cursor_pos = self.cursor_pos;
        let Some(reader) = self.reader.as_mut() else {
            return;
        };

        if phase == TouchPhase::Started || phase == TouchPhase::Cancelled {
            reader.kinetic.reset();
            reader.swipe.reset();
            return;
        }

        if phase == TouchPhase::Ended {
            let message = if reader.continuous {
                format!("continuous · {}%", (reader.zoom * 100.0).round() as i32)
            } else {
                format!(
                    "{} · {}%",
                    reader.fit.label(),
                    (reader.zoom * 100.0).round() as i32
                )
            };
            if self.library.settings().remember_zoom {
                self.library.settings_mut().zoom = reader.zoom;
                self.save_library_debounced(cx);
            }
            self.show_hud(message, cx);
            return;
        }

        if delta.abs() > 1e-5 {
            reader.kinetic.cancel_inertia();
            let anchor = if at.0.abs() < 1e-3 && at.1.abs() < 1e-3 {
                cursor_pos.unwrap_or((vp.width * 0.5, vp.height * 0.5))
            } else {
                at
            };
            let factor = (1.0 + delta).clamp(0.2, 5.0);
            let zoom = reader.zoom * factor;
            self.zoom_to_inner(zoom, anchor, vp, false, cx);
        }
    }

    pub(crate) fn drag_start(&mut self, at: (f32, f32)) {
        if self.is_quitting {
            return;
        }
        // Prevent click/drag interaction when mouse is over the top bar
        if at.1 <= 56.0 {
            return;
        }
        if let Some(reader) = self.reader.as_mut() {
            reader.kinetic.reset();
            let off0 = reader.off;
            reader.drag = Some(Drag {
                start: at,
                off0,
                moved: false,
                last_at: at,
            });
        }
    }

    pub(crate) fn drag_move(
        &mut self,
        at: (f32, f32),
        pressed: bool,
        vp: Viewport,
        cx: &mut Context<Self>,
    ) {
        if self.is_quitting {
            return;
        }
        let Some(reader) = self.reader.as_mut() else {
            return;
        };
        let Some(drag) = reader.drag else {
            return;
        };
        if !pressed {
            reader.drag = None;
            return;
        }
        let (dx, dy) = (at.0 - drag.start.0, at.1 - drag.start.1);
        if !drag.moved && dx.abs().max(dy.abs()) < DRAG_THRESHOLD {
            return;
        }
        let Some(display) = reader.settle(&vp) else {
            return;
        };
        let now = Instant::now();
        let (step_x, step_y) = (at.0 - drag.last_at.0, at.1 - drag.last_at.1);
        reader.kinetic.push_motion(now, -step_x, -step_y);

        reader.drag = Some(Drag {
            moved: true,
            last_at: at,
            ..drag
        });
        let target = (drag.off0.0 - dx, drag.off0.1 - dy);
        if reader.continuous {
            let doc_height = reader.continuous_total_height(&vp);
            let max = (
                (display.0 - vp.width).max(0.0),
                (doc_height - vp.height).max(0.0),
            );
            reader.set_scroll((target.0.clamp(0.0, max.0), target.1.clamp(0.0, max.1)));
        } else {
            reader.set_scroll(layout::clamp_offset(target, display, &vp));
        }
        cx.notify();
    }

    /// Mouse released: if it was a drag flick, launch inertial glide; otherwise click.
    pub(crate) fn drag_end(&mut self, x: f32, vp: Viewport, cx: &mut Context<Self>) {
        if self.is_quitting {
            return;
        }
        let Some(reader) = self.reader.as_mut() else {
            return;
        };
        let Some(drag) = reader.drag.take() else {
            return;
        };
        if drag.moved {
            if reader.kinetic.end_touch(Instant::now(), true) {
                cx.notify();
            }
            return;
        }
        if !reader.continuous {
            if x < vp.width / 3.0 {
                self.step(Side::Left, cx);
            } else if x > vp.width * 2.0 / 3.0 {
                self.step(Side::Right, cx);
            }
        }
    }

    // ------------------------------------------------------------------------------------
    // Page decoding & prefetch scheduling
    // ------------------------------------------------------------------------------------

    /// Called every render: settles the scroll position, frees far-away pages and decodes the
    /// current and next pages at the resolution the current zoom needs.
    pub(crate) fn sync_reader(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        dt: f32,
    ) -> bool {
        let vp = viewport_of(window);
        let sync_key_changed;

        let ReaderSyncOutcome {
            animating,
            progress_changed,
        } = {
            let Some(reader) = self.reader.as_mut() else {
                return false;
            };
            reader.viewport = vp;
            let pages_len = match reader.pages.as_deref() {
                Some(pages) => pages.len(),
                None => {
                    self.sync_reader_chrome(cx);
                    return false;
                }
            };
            let previous_page = reader.page;
            if !reader.continuous || reader.arrive.is_some() {
                reader.settle(&vp);
            }
            let animating = reader.advance_animations(dt, &vp);
            if reader.continuous {
                reader.settle(&vp);
            }
            let progress_changed = reader.continuous && reader.page != previous_page;

            // Keep a bounded window of decoded pages around the current one, and stay under the
            // memory budget even with very large pages.
            let (keep, visible_continuous) = if reader.continuous {
                if reader.arrive.is_some() {
                    let target = reader.page.min(pages_len.saturating_sub(1));
                    (
                        target.saturating_sub(1)..=(target + 2).min(pages_len.saturating_sub(1)),
                        Some(target..=target),
                    )
                } else {
                    let low = reader.off.1;
                    let high = low + vp.height;
                    let (first, last) = reader.continuous_visible_range(low, high, &vp);
                    (
                        first.saturating_sub(2)
                            ..=(last + pagecache::PREFETCH_AHEAD).min(pages_len.saturating_sub(1)),
                        Some(first..=last),
                    )
                }
            } else if reader.is_double_page_active() {
                let spread = reader.active_spread();
                let min_p = spread
                    .primary
                    .min(spread.secondary.unwrap_or(spread.primary));
                let max_p = spread
                    .primary
                    .max(spread.secondary.unwrap_or(spread.primary));
                (
                    min_p.saturating_sub(pagecache::KEEP_BEHIND)
                        ..=(max_p + pagecache::KEEP_AHEAD).min(pages_len.saturating_sub(1)),
                    None,
                )
            } else {
                (
                    reader.page.saturating_sub(pagecache::KEEP_BEHIND)
                        ..=(reader.page + pagecache::KEEP_AHEAD).min(pages_len.saturating_sub(1)),
                    None,
                )
            };

            let zoom_tier = if reader.continuous {
                layout::tier_for(vp.width * reader.zoom * vp.scale)
            } else if let Some(orig) = reader.page_orig_size(reader.page) {
                let d = layout::display_size(reader.fit, reader.zoom, orig, &vp);
                layout::tier_for(d.0.max(d.1) * vp.scale)
            } else {
                layout::tier_for(vp.width.max(vp.height) * vp.scale * reader.zoom)
            };

            let sync_key = crate::app::reader_state::ReaderSyncKey {
                page: reader.page,
                keep_start: *keep.start(),
                keep_end: *keep.end(),
                vp_width_bits: vp.width.to_bits(),
                vp_height_bits: vp.height.to_bits(),
                vp_scale_bits: vp.scale.to_bits(),
                zoom_tier,
                layout_version: reader.layout_version,
                fit: reader.fit,
                continuous: reader.continuous,
                images_len: reader.images.len(),
                pending_len: reader.pending.len(),
                failed_len: reader.failed.len(),
            };

            sync_key_changed = reader.last_sync_key != Some(sync_key);
            if sync_key_changed {
                let zoomed_in = reader
                    .last_sync_key
                    .is_some_and(|prev| sync_key.zoom_tier > prev.zoom_tier);
                reader.last_sync_key = Some(sync_key);
                let is_double_active = reader.is_double_page_active();
                let active_spread = is_double_active.then(|| reader.active_spread());

                let drop_evicted_page =
                    |outgoing: Option<&Outgoing>, page: Page, window: &mut Window| {
                        // A page that is still sliding out is freed when its slide ends instead.
                        let leaving = outgoing.is_some_and(|out| {
                            Arc::ptr_eq(&out.image, &page.image)
                                || out
                                    .second
                                    .as_ref()
                                    .is_some_and(|sec| Arc::ptr_eq(&sec.image, &page.image))
                        });
                        if !leaving {
                            let _ = window.drop_image(page.image);
                        }
                    };

                // Pre-upload eviction on zoom-in: immediately release non-visible lower-tier
                // prefetch textures so old and new tiers do not coexist in CPU RAM + GPU VRAM.
                if zoomed_in {
                    reader.entries_scratch.clear();
                    for (&ix, page) in &reader.images {
                        let is_visible = if let Some(ref vis_range) = visible_continuous {
                            vis_range.contains(&ix)
                        } else if let Some(ref spread) = active_spread {
                            spread.contains(ix)
                        } else {
                            ix == reader.page
                        };
                        if !is_visible && page.tier < zoom_tier {
                            reader.entries_scratch.push(pagecache::Entry {
                                index: ix,
                                bytes: page.bytes,
                            });
                        }
                    }
                    for entry in reader.entries_scratch.drain(..) {
                        if let Some(page) = reader.images.remove(&entry.index) {
                            drop_evicted_page(reader.outgoing.as_ref(), page, window);
                        }
                    }
                }

                let mut retained_cpu: u64 = 0;
                let mut retained_gpu: u64 = 0;
                reader.entries_scratch.clear();
                reader
                    .entries_scratch
                    .extend(reader.images.iter().map(|(&index, page)| {
                        let tex_size = page.image.size(0);
                        let gpu_bytes = pagecache::estimated_gpu_texture_bytes(
                            tex_size.width.0.max(0) as u32,
                            tex_size.height.0.max(0) as u32,
                            page.bytes,
                        );
                        retained_cpu = retained_cpu.saturating_add(page.bytes);
                        retained_gpu = retained_gpu.saturating_add(gpu_bytes);
                        pagecache::Entry {
                            index,
                            bytes: gpu_bytes,
                        }
                    }));
                for ix in pagecache::plan_eviction_with_keep(
                    &reader.entries_scratch,
                    reader.page,
                    pagecache::reader_vram_budget(),
                    &keep,
                ) {
                    if active_spread.as_ref().is_some_and(|s| s.contains(ix)) {
                        continue;
                    }
                    if let Some(page) = reader.images.remove(&ix) {
                        let tex_size = page.image.size(0);
                        let gpu_bytes = pagecache::estimated_gpu_texture_bytes(
                            tex_size.width.0.max(0) as u32,
                            tex_size.height.0.max(0) as u32,
                            page.bytes,
                        );
                        retained_cpu = retained_cpu.saturating_sub(page.bytes);
                        retained_gpu = retained_gpu.saturating_sub(gpu_bytes);
                        drop_evicted_page(reader.outgoing.as_ref(), page, window);
                    }
                }

                // Separate CPU RAM budget pass for decoded BGRA buffers.
                reader.entries_scratch.clear();
                reader
                    .entries_scratch
                    .extend(reader.images.iter().map(|(&index, page)| pagecache::Entry {
                        index,
                        bytes: page.bytes,
                    }));
                for ix in pagecache::plan_eviction_with_keep(
                    &reader.entries_scratch,
                    reader.page,
                    pagecache::system_memory_budget(),
                    &keep,
                ) {
                    if active_spread.as_ref().is_some_and(|s| s.contains(ix)) {
                        continue;
                    }
                    if let Some(page) = reader.images.remove(&ix) {
                        let tex_size = page.image.size(0);
                        let gpu_bytes = pagecache::estimated_gpu_texture_bytes(
                            tex_size.width.0.max(0) as u32,
                            tex_size.height.0.max(0) as u32,
                            page.bytes,
                        );
                        retained_cpu = retained_cpu.saturating_sub(page.bytes);
                        retained_gpu = retained_gpu.saturating_sub(gpu_bytes);
                        drop_evicted_page(reader.outgoing.as_ref(), page, window);
                    }
                }

                // When zoom is retained, neighbours are pre-fetched at the reader's active zoom
                // so turning the page stays sharp without a secondary re-decode.
                let long_side = |display: (f32, f32)| display.0.max(display.1) * vp.scale;
                let (current_tier, neighbour_tier) = match reader.current().map(Reader::orig_of) {
                    Some(orig) => {
                        let tier = layout::tier_for(long_side(layout::display_size(
                            reader.fit,
                            reader.zoom,
                            orig,
                            &vp,
                        )));
                        (tier, tier)
                    }
                    None => {
                        let tier =
                            layout::tier_for(vp.width.max(vp.height) * vp.scale * reader.zoom);
                        (tier, tier)
                    }
                };

                reader.wanted_scratch.clear();
                let is_double_active = reader.is_double_page_active();
                let active_spread = if is_double_active {
                    Some(reader.active_spread())
                } else {
                    None
                };
                let to_tier = |ix: usize| -> u32 {
                    if reader.continuous {
                        let width = vp.width * reader.zoom * vp.scale;
                        let (w, h) = reader.orig_sizes.get(ix).and_then(|v| *v).unwrap_or((2, 3));
                        layout::tier_for(width.max(width * h as f32 / w.max(1) as f32))
                    } else if (is_double_active
                        && active_spread.as_ref().is_some_and(|s| s.contains(ix)))
                        || (!is_double_active && ix == reader.page)
                    {
                        current_tier
                    } else {
                        neighbour_tier
                    }
                };

                let vram_budget = pagecache::reader_vram_budget();
                let cpu_budget = pagecache::system_memory_budget();

                let estimate_page_bytes = |orig: Option<(u32, u32)>, tier: u32| -> (u64, u64) {
                    let (w, h) = match orig {
                        Some((w, h)) if w > 0 && h > 0 => (w, h),
                        _ => {
                            let th = tier.max(1);
                            let tw = (th * 2 / 3).max(1);
                            (tw, th)
                        }
                    };
                    let scale = (tier as f32 / w as f32).min(tier as f32 / h as f32);
                    let (tw, th) = if scale < 0.90 {
                        (
                            ((w as f32 * scale).round() as u32).max(1),
                            ((h as f32 * scale).round() as u32).max(1),
                        )
                    } else {
                        (w, h)
                    };
                    let cpu = u64::from(tw)
                        .saturating_mul(u64::from(th))
                        .saturating_mul(4);
                    let gpu = pagecache::estimated_gpu_texture_bytes(tw, th, cpu);
                    (cpu, gpu)
                };

                let mut try_push_wanted =
                    |wanted_scratch: &mut Vec<(usize, u32)>,
                     images: &std::collections::HashMap<usize, Page>,
                     orig_sizes: &[Option<(u32, u32)>],
                     ix: usize,
                     tier: u32,
                     is_visible: bool| {
                        if ix >= pages_len {
                            return;
                        }
                        if let Some(page) = images.get(&ix)
                            && page.tier >= tier
                        {
                            wanted_scratch.push((ix, tier));
                            return;
                        }
                        let (old_cpu, old_gpu) = match images.get(&ix) {
                            Some(page) => {
                                let tex_size = page.image.size(0);
                                (
                                    page.bytes,
                                    pagecache::estimated_gpu_texture_bytes(
                                        tex_size.width.0.max(0) as u32,
                                        tex_size.height.0.max(0) as u32,
                                        page.bytes,
                                    ),
                                )
                            }
                            None => (0, 0),
                        };
                        let orig = orig_sizes.get(ix).and_then(|v| *v);
                        let (est_cpu, est_gpu) = estimate_page_bytes(orig, tier);
                        let next_cpu = retained_cpu.saturating_sub(old_cpu).saturating_add(est_cpu);
                        let next_gpu = retained_gpu.saturating_sub(old_gpu).saturating_add(est_gpu);
                        if is_visible || (next_cpu <= cpu_budget && next_gpu <= vram_budget) {
                            retained_cpu = next_cpu;
                            retained_gpu = next_gpu;
                            wanted_scratch.push((ix, tier));
                        }
                    };

                if reader.continuous {
                    if let Some(vis) = visible_continuous {
                        let vis_start = (*vis.start()).min(pages_len);
                        let vis_end = (*vis.end()).min(pages_len.saturating_sub(1));
                        if vis_start <= vis_end && pages_len > 0 {
                            for ix in vis_start..=vis_end {
                                let tier = to_tier(ix);
                                try_push_wanted(
                                    &mut reader.wanted_scratch,
                                    &reader.images,
                                    &reader.orig_sizes,
                                    ix,
                                    tier,
                                    ix == reader.page,
                                );
                            }
                        }
                        for ix in (vis_end + 1)..=(*keep.end()).min(pages_len.saturating_sub(1)) {
                            let tier = to_tier(ix);
                            try_push_wanted(
                                &mut reader.wanted_scratch,
                                &reader.images,
                                &reader.orig_sizes,
                                ix,
                                tier,
                                false,
                            );
                        }
                        for ix in (*keep.start()..vis_start).rev() {
                            let tier = to_tier(ix);
                            try_push_wanted(
                                &mut reader.wanted_scratch,
                                &reader.images,
                                &reader.orig_sizes,
                                ix,
                                tier,
                                false,
                            );
                        }
                    } else {
                        for ix in keep {
                            if ix < pages_len {
                                let tier = to_tier(ix);
                                try_push_wanted(
                                    &mut reader.wanted_scratch,
                                    &reader.images,
                                    &reader.orig_sizes,
                                    ix,
                                    tier,
                                    ix == reader.page,
                                );
                            }
                        }
                    }
                } else if is_double_active {
                    let current_s = reader.current_spread_index();
                    let total_s = reader.total_spreads();
                    let next_s = (current_s + 1 < total_s).then_some(current_s + 1);
                    let next2_s = (current_s + 2 < total_s).then_some(current_s + 2);
                    let prev_s = (current_s > 0).then(|| current_s - 1);
                    let spread_order = if reader.rar_session.is_some() {
                        [Some(current_s), next_s, next2_s, prev_s]
                    } else {
                        [Some(current_s), next_s, prev_s, next2_s]
                    };
                    for s_idx in spread_order.into_iter().flatten() {
                        let is_visible = s_idx == current_s;
                        if let Some(pages) = reader.pages_for_spread(s_idx) {
                            let p_tier = to_tier(pages.primary);
                            try_push_wanted(
                                &mut reader.wanted_scratch,
                                &reader.images,
                                &reader.orig_sizes,
                                pages.primary,
                                p_tier,
                                is_visible,
                            );
                            if let Some(sec) = pages.secondary {
                                let s_tier = to_tier(sec);
                                try_push_wanted(
                                    &mut reader.wanted_scratch,
                                    &reader.images,
                                    &reader.orig_sizes,
                                    sec,
                                    s_tier,
                                    is_visible,
                                );
                            }
                        }
                    }
                } else if reader.rar_session.is_some() {
                    for ix in pagecache::prefetch_order_monotonic(reader.page, pages_len) {
                        let tier = to_tier(ix);
                        try_push_wanted(
                            &mut reader.wanted_scratch,
                            &reader.images,
                            &reader.orig_sizes,
                            ix,
                            tier,
                            ix == reader.page,
                        );
                    }
                } else {
                    for ix in pagecache::prefetch_order(reader.page, pages_len) {
                        let tier = to_tier(ix);
                        try_push_wanted(
                            &mut reader.wanted_scratch,
                            &reader.images,
                            &reader.orig_sizes,
                            ix,
                            tier,
                            ix == reader.page,
                        );
                    }
                }
            }

            ReaderSyncOutcome {
                animating,
                progress_changed,
            }
        };

        if progress_changed {
            if let Some(reader) = self.reader.as_ref() {
                let id = &reader.book_id;
                let page = reader.page;
                let now = now_secs();
                self.library.update_progress(id, page, true, Some(now));
                self.progress.set(id, page, true, Some(now));
            }
            self.save_progress_debounced(cx);
        }

        // Textures released by finished slides are freed on the next frame.
        let mut needs_dispatch = false;
        if let Some(reader) = self.reader.as_mut() {
            if !reader.released.is_empty() {
                self.garbage.append(&mut reader.released);
            }
            // Cancel background prefetch tasks for pages that are no longer wanted:
            if !reader.cancellations.is_empty() {
                reader.cancellations.retain(|ix, token| {
                    if !reader
                        .wanted_scratch
                        .iter()
                        .any(|(wanted_ix, _)| wanted_ix == ix)
                    {
                        token.store(true, Ordering::Relaxed);
                        reader.pending.remove(ix);
                        false
                    } else {
                        true
                    }
                });
            }
            needs_dispatch = if sync_key_changed || reader.dispatch_deferred {
                reader.dispatch_deferred = false;
                reader.wanted_scratch.iter().any(|&(ix, tier)| {
                    !reader.pending.contains(&ix)
                        && !reader.failed.contains_key(&ix)
                        && !matches!(reader.images.get(&ix), Some(page) if page.tier >= tier)
                })
            } else {
                false
            };
        }
        if needs_dispatch {
            let total_wanted = self.reader.as_ref().map_or(0, |r| r.wanted_scratch.len());
            let mut offset = 0;
            while offset < total_wanted {
                let mut stack_wanted = [(0usize, 0u32); 32];
                let chunk_len = (total_wanted - offset).min(stack_wanted.len());
                if let Some(reader) = self.reader.as_ref() {
                    stack_wanted[..chunk_len]
                        .copy_from_slice(&reader.wanted_scratch[offset..offset + chunk_len]);
                } else {
                    break;
                }
                for &(ix, tier) in &stack_wanted[..chunk_len] {
                    self.request_page(ix, tier, cx);
                }
                offset += chunk_len;
            }
        }
        self.sync_reader_chrome(cx);
        animating
    }

    pub(crate) fn request_page(&mut self, ix: usize, tier: u32, cx: &mut Context<Self>) {
        let Some(reader) = self.reader.as_mut() else {
            return;
        };
        let Some(pages) = reader.pages.as_ref() else {
            return;
        };
        if ix >= pages.len() || reader.pending.contains(&ix) || reader.failed.contains_key(&ix) {
            return;
        }
        if matches!(reader.images.get(&ix), Some(page) if page.tier >= tier) {
            return;
        }

        // Determine if this request is for the actively visible page/spread
        let is_active_visible = if reader.is_double_page_active() {
            reader.active_spread().contains(ix)
        } else {
            ix == reader.page
        };

        // Estimate transient in-flight memory required for this decode
        let orig = reader.orig_sizes.get(ix).and_then(|v| *v);
        let estimated_bytes = pagecache::estimate_decode_bytes(orig, tier, None);

        // Acquire decode admission reservation: active visible page has dedicated reservation
        // with dual-page concurrency limit (2), while prefetch requests are bounded to 75% of budget.
        let reservation = if is_active_visible {
            match self.decode_admission.try_admit_active(estimated_bytes) {
                Some(res) => res,
                None => {
                    // Active concurrency cap reached or budget saturated; retry next frame/wake
                    reader.dispatch_deferred = true;
                    return;
                }
            }
        } else {
            match self.decode_admission.try_admit_prefetch(estimated_bytes) {
                Some(res) => res,
                None => {
                    // In-flight decode budget or concurrency limit reached; defer prefetch
                    reader.dispatch_deferred = true;
                    return;
                }
            }
        };

        let name = match pages.get(ix) {
            Some(name) => name.clone(),
            None => return,
        };
        let cancel = Arc::new(AtomicBool::new(false));
        reader.pending.insert(ix);
        reader.cancellations.insert(ix, cancel.clone());

        let book_id = reader.book_id.clone();
        let path = reader.path.clone();
        let kind = reader.kind;
        let cancel_token = cancel.clone();
        let rar_session = reader.rar_session.clone();
        let admission_reservation = reservation;

        let task = cx.background_executor().spawn(async move {
            let mut reservation = admission_reservation;
            if cancel_token.load(Ordering::Relaxed) {
                anyhow::bail!("page decode cancelled");
            }
            let bytes = archive::read_page_with_session(
                &path,
                kind,
                &name,
                rar_session.as_deref(),
                Some(cancel_token.clone()),
            )?;
            if cancel_token.load(Ordering::Relaxed) {
                anyhow::bail!("page decode cancelled");
            }
            // Once compressed bytes are read, use cached dimensions when available or probe headers
            // to adjust the admission reservation to exact bytes without duplicate header parses.
            let probed = orig
                .filter(|&(w, h)| w > 0 && h > 0)
                .or_else(|| imaging::probe_dimensions(&bytes).ok());
            let exact_estimate =
                pagecache::estimate_decode_bytes(probed, tier, Some(bytes.len() as u64));
            if !reservation.adjust(exact_estimate) {
                anyhow::bail!("page decode cancelled: memory budget exceeded");
            }
            let decoded = imaging::decode_reader_fit_bgra(&bytes, tier)?;
            if cancel_token.load(Ordering::Relaxed) {
                anyhow::bail!("page decode cancelled");
            }
            let (width, height) = decoded.image.dimensions();
            anyhow::Ok((
                Arc::new(RenderImage::new(vec![Frame::new(decoded.image)])),
                decoded.orig,
                u64::from(width) * u64::from(height) * 4,
            ))
        });

        let cancel_token_cb = cancel.clone();
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this
                .update(cx, |this, cx| {
                    this.page_decoded(book_id, ix, tier, cancel_token_cb, result, cx)
                })
                .ok();
        })
        .detach();
    }

    pub(crate) fn page_decoded(
        &mut self,
        book_id: String,
        ix: usize,
        tier: u32,
        cancel_token: Arc<AtomicBool>,
        result: Result<(Arc<RenderImage>, (u32, u32), u64)>,
        cx: &mut Context<Self>,
    ) {
        let Some(reader) = self.reader.as_mut() else {
            return;
        };
        if reader.book_id != book_id {
            cx.notify();
            return;
        }

        let is_current = reader
            .cancellations
            .get(&ix)
            .is_some_and(|active| Arc::ptr_eq(active, &cancel_token));

        if is_current {
            reader.pending.remove(&ix);
            reader.cancellations.remove(&ix);
        }

        let was_cancelled = cancel_token.load(Ordering::Relaxed);
        if !is_current || was_cancelled {
            cx.notify();
            return;
        }

        let mut page_dimensions_changed = false;
        match result {
            Ok((image, orig, bytes)) => {
                if reader.continuous && reader.arrive.is_none() && ix < reader.page {
                    let width = (reader.viewport.width * reader.zoom).max(1.0);
                    let (old_w, old_h) =
                        reader.orig_sizes.get(ix).and_then(|v| *v).unwrap_or((2, 3));
                    let old_height = width * old_h as f32 / old_w.max(1) as f32;
                    let new_height = width * orig.1 as f32 / orig.0.max(1) as f32;
                    let shift = new_height - old_height;
                    reader.off.1 = (reader.off.1 + shift).max(0.0);
                    reader.scroll_target.1 = (reader.scroll_target.1 + shift).max(0.0);
                }
                let classification_changed = reader.update_page_dimensions(ix, orig);
                if let Some(pages) = reader.pages.as_ref()
                    && let Some(name) = pages.get(ix)
                    && self
                        .library
                        .get(&book_id)
                        .is_some_and(|book| book.page_dimensions.get(name.as_str()) != Some(&orig))
                    && let Some(book) = self.library.get_mut(&book_id)
                {
                    book.insert_page_dimension(name.clone(), orig);
                    page_dimensions_changed = true;
                }
                if classification_changed {
                    reader.rebuild_spread_plan();
                }
                if let Some(old) = reader.images.insert(
                    ix,
                    Page {
                        image,
                        orig,
                        tier,
                        bytes,
                    },
                ) {
                    let leaving = reader.outgoing.as_ref().is_some_and(|outgoing| {
                        Arc::ptr_eq(&outgoing.image, &old.image)
                            || outgoing
                                .second
                                .as_ref()
                                .is_some_and(|sec| Arc::ptr_eq(&sec.image, &old.image))
                    });
                    if !leaving {
                        self.garbage.push(old.image);
                    }
                }
            }
            Err(err) => {
                let msg = format!("{err:#}");
                if !msg.contains("cancelled") {
                    reader.failed.insert(ix, msg);
                }
            }
        }
        if page_dimensions_changed {
            self.save_library_debounced(cx);
        }
        cx.notify();
    }

    pub fn set_page_layout(&mut self, layout: PageLayout, cx: &mut Context<Self>) {
        if self.is_quitting || self.library.settings().page_layout == layout {
            return;
        }
        self.library.settings_mut().page_layout = layout;
        if let Some(reader) = self.reader.as_mut() {
            reader.page_layout = layout;
            reader.rebuild_spread_plan();
            reader.cancel_transition();
            reader.arrive = Some(Arrive::Start);
            self.show_hud(layout.label(), cx);
        }
        self.save_library_debounced(cx);
        self.sync_reader_chrome(cx);
        cx.notify();
    }

    pub fn set_reading_direction(&mut self, dir: ReadingDirection, cx: &mut Context<Self>) {
        if self.is_quitting || self.library.settings().reading_direction == dir {
            return;
        }
        self.library.settings_mut().reading_direction = dir;
        if let Some(reader) = self.reader.as_mut() {
            reader.reading_direction = dir;
            reader.cancel_transition();
            reader.arrive = Some(Arrive::Start);
            self.show_hud(dir.label(), cx);
        }
        self.save_library_debounced(cx);
        self.sync_reader_chrome(cx);
        cx.notify();
    }

    pub fn set_first_page_is_cover(&mut self, first_page_is_cover: bool, cx: &mut Context<Self>) {
        if self.is_quitting || self.library.settings().first_page_is_cover == first_page_is_cover {
            return;
        }
        self.library.settings_mut().first_page_is_cover = first_page_is_cover;
        if let Some(reader) = self.reader.as_mut() {
            reader.first_page_is_cover = first_page_is_cover;
            reader.rebuild_spread_plan();
            reader.cancel_transition();
            reader.arrive = Some(Arrive::Start);
            self.show_hud(
                if first_page_is_cover {
                    "First Page as Cover: On"
                } else {
                    "First Page as Cover: Off"
                },
                cx,
            );
        }
        self.save_library_debounced(cx);
        self.sync_reader_chrome(cx);
        cx.notify();
    }

    pub fn set_spread_ratio_threshold(&mut self, threshold: f32, cx: &mut Context<Self>) {
        if self.is_quitting {
            return;
        }
        let threshold = threshold.clamp(1.0, 3.0);
        if (self.library.settings().spread_ratio_threshold - threshold).abs() < 1e-4 {
            return;
        }
        self.library.settings_mut().spread_ratio_threshold = threshold;
        if let Some(reader) = self.reader.as_mut() {
            reader.spread_ratio_threshold = threshold;
            reader.rebuild_spread_plan();
        }
        self.save_library_debounced(cx);
        cx.notify();
    }

    pub fn set_page_spread_override(
        &mut self,
        override_mode: yomu::library::PageSpreadOverride,
        cx: &mut Context<Self>,
    ) {
        if self.is_quitting {
            return;
        }
        let Some(reader) = self.reader.as_mut() else {
            return;
        };
        let page = reader.page;
        reader.set_spread_override(page, override_mode);
        reader.cancel_transition();
        let book_id = reader.book_id.clone();
        if let Some(pages) = reader.pages.as_ref()
            && let Some(name) = pages.get(page)
            && let Some(book) = self.library.get_mut(&book_id)
        {
            if override_mode == yomu::library::PageSpreadOverride::Auto {
                book.spread_overrides.remove(name);
            } else {
                book.spread_overrides.insert(name.clone(), override_mode);
            }
        }
        let msg = match override_mode {
            yomu::library::PageSpreadOverride::Auto => "Spread: Auto Detection",
            yomu::library::PageSpreadOverride::ForceSpread => "Spread: Force Spread",
            yomu::library::PageSpreadOverride::ForceSingle => "Spread: Force Single",
        };
        self.show_hud(msg, cx);
        self.save_library_debounced(cx);
        self.sync_reader_chrome(cx);
        cx.notify();
    }
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn jemalloc_purge() {
    use tikv_jemalloc_ctl::{background_thread, epoch};
    let _ = epoch::mib().and_then(|e| e.advance());
    let _ = background_thread::write(true);
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
fn jemalloc_purge() {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_support::test_dirs;
    use gpui_kit::TestAppContext;
    use std::path::PathBuf;
    use yomu::archive::SourceKind;
    use yomu::library::Book;

    fn make_book(
        id: &str,
        title: &str,
        path: PathBuf,
        page_count: usize,
        current_page: usize,
    ) -> Book {
        Book {
            id: id.into(),
            title: title.into(),
            series: None,
            path,
            kind: SourceKind::Folder,
            page_count,
            current_page,
            opened: true,
            added_at: 0,
            last_read: None,
            marks: Default::default(),
            spread_overrides: Default::default(),
            page_dimensions: Default::default(),
            metadata: None,
        }
    }

    #[gpui_kit::test]
    fn test_sync_reader_dispatches_more_than_32_pages_in_continuous_mode(cx: &mut TestAppContext) {
        let (root, dirs) = test_dirs("gt-32-pages");
        let comic_dir = root.join("comic");
        std::fs::create_dir_all(&comic_dir).unwrap();
        let mut pages = Vec::new();
        for i in 0..60 {
            let name = format!("{i:03}.png");
            pages.push(name);
        }

        cx.update(|cx| {
            gpui_kit::init(cx);
        });
        let (view, cx) = cx.add_window_view(|window, cx| Yomu::with_dirs(dirs, window, cx));

        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                this.decode_admission = Arc::new(
                    yomu::pagecache::DecodeAdmissionController::with_budget_and_active_cap(
                        4 * 1024 * 1024 * 1024,
                        64,
                        64,
                    ),
                );
                let book = make_book("b60", "Sixty Pages", comic_dir.clone(), pages.len(), 0);
                let mut reader = Reader::new(&book, this.library.settings());
                reader.continuous = true;
                reader.zoom = 0.25;
                reader.pages = Some(Arc::new(pages.clone()));
                reader.orig_sizes = vec![Some((1000, 20)); 60];
                reader.rebuild_spread_plan();
                this.reader = Some(reader);
                this.sync_reader(window, cx, 0.0);
                let pending_count = this.reader.as_ref().unwrap().pending.len();
                assert!(
                    pending_count > 32,
                    "continuous mode must not truncate wanted pages at 32 (pending={pending_count})"
                );
            });
        });
        let _ = std::fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn test_cancelled_decode_completion_notifies_for_deferred_retry(cx: &mut TestAppContext) {
        let (root, dirs) = test_dirs("cancel-notify");
        let comic_dir = root.join("comic");
        std::fs::create_dir_all(&comic_dir).unwrap();

        cx.update(|cx| {
            gpui_kit::init(cx);
        });
        let (view, cx) = cx.add_window_view(|window, cx| Yomu::with_dirs(dirs, window, cx));

        // Saturate admission controller with a single-slot reservation, then simulate
        // page 0 being cancelled and completing in page_decoded.
        view.update(cx, |this, cx| {
            this.decode_admission = Arc::new(
                yomu::pagecache::DecodeAdmissionController::with_budget_and_active_cap(
                    512 * 1024 * 1024,
                    1,
                    1,
                ),
            );
            let book = make_book("b2", "Two Pages", comic_dir.clone(), 2, 1);
            let mut reader = Reader::new(&book, this.library.settings());
            reader.pages = Some(Arc::new(vec!["001.png".into(), "002.png".into()]));
            reader.orig_sizes = vec![Some((800, 1200)), Some((800, 1200))];
            reader.rebuild_spread_plan();

            let cancel_token = Arc::new(AtomicBool::new(true));
            reader.pending.insert(0);
            reader.cancellations.insert(0, cancel_token.clone());
            this.reader = Some(reader);

            // Hold the single admission slot, verifying page 1 is deferred.
            let held = this.decode_admission.try_admit_active(1024).unwrap();
            this.request_page(1, 1024, cx);
            assert!(
                !this.reader.as_ref().unwrap().pending.contains(&1),
                "page 1 must be deferred while admission slot is held"
            );

            // Release the slot (simulating cancelled task drop) and call page_decoded.
            drop(held);
            this.page_decoded(
                "b2".into(),
                0,
                1024,
                cancel_token,
                Err(anyhow::anyhow!("page decode cancelled")),
                cx,
            );
            assert!(!this.reader.as_ref().unwrap().failed.contains_key(&0));
        });

        // Running parked tasks executes the notified render -> sync_reader -> request_page(1).
        cx.run_until_parked();

        view.read_with(cx, |this, _| {
            let reader = this.reader.as_ref().unwrap();
            assert!(
                reader.pending.contains(&1) || reader.failed.contains_key(&1),
                "page 1 must be retried after cancelled task completion notified"
            );
        });
        let _ = std::fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn test_reader_new_performs_no_sync_archive_io_and_open_book_handles_missing_async(
        cx: &mut TestAppContext,
    ) {
        let (root, dirs) = test_dirs("async-init-missing");
        let missing_cbr = root.join("missing.cbr");

        cx.update(|cx| {
            gpui_kit::init(cx);
        });
        let (view, cx) = cx.add_window_view(|window, cx| Yomu::with_dirs(dirs, window, cx));

        let book = make_book("b_missing", "Missing CBR", missing_cbr.clone(), 10, 0);
        // 1. Reader::new must not touch disk or spawn a RarSession synchronously.
        view.read_with(cx, |this, _| {
            let reader = Reader::new(&book, this.library.settings());
            assert!(reader.rar_session.is_none());
            assert!(reader.pages.is_none());
            assert!(reader.error.is_none());
        });

        // 2. open_book enters loading state immediately, then surfaces error asynchronously.
        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                this.library.add(book.clone());
                this.open_book("b_missing", window, cx);
                let reader = this.reader.as_ref().unwrap();
                assert!(reader.pages.is_none());
                assert!(reader.error.is_none());
                assert!(reader.init_cancel.is_some());
            });
        });

        cx.run_until_parked();

        view.read_with(cx, |this, _| {
            assert!(
                this.reader.is_none(),
                "missing file must close loading reader instead of leaving it open"
            );
        });

        let _ = std::fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn test_open_book_cancels_on_close_and_rejects_stale_init_on_switch(cx: &mut TestAppContext) {
        let (root, dirs) = test_dirs("async-init-cancel");
        let dir_a = root.join("comic_a");
        let dir_b = root.join("comic_b");
        std::fs::create_dir_all(&dir_a).unwrap();
        std::fs::create_dir_all(&dir_b).unwrap();

        cx.update(|cx| {
            gpui_kit::init(cx);
        });
        let (view, cx) = cx.add_window_view(|window, cx| Yomu::with_dirs(dirs, window, cx));

        let book_a = make_book("book_a", "Book A", dir_a, 1, 0);
        let book_b = make_book("book_b", "Book B", dir_b, 1, 0);

        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                this.library.add(book_a.clone());
                this.library.add(book_b.clone());

                this.open_book("book_a", window, cx);
                let cancel_a = this
                    .reader
                    .as_ref()
                    .unwrap()
                    .init_cancel
                    .as_ref()
                    .unwrap()
                    .clone();
                assert!(!cancel_a.load(Ordering::Relaxed));

                // Closing cancels in-flight initialization.
                this.close_book(window, cx);
                assert!(cancel_a.load(Ordering::Relaxed));
                assert!(this.reader.is_none());

                // Opening book_a then immediately switching to book_b cancels book_a
                // and rejects a stale reader_initialized callback for book_a.
                this.open_book("book_a", window, cx);
                let cancel_a2 = this
                    .reader
                    .as_ref()
                    .unwrap()
                    .init_cancel
                    .as_ref()
                    .unwrap()
                    .clone();
                this.open_book("book_b", window, cx);
                assert!(cancel_a2.load(Ordering::Relaxed));

                this.reader_initialized(
                    "book_a".into(),
                    cancel_a2,
                    Ok(ReaderInitPayload {
                        pages: vec!["stale.png".into()],
                        rar_session: None,
                    }),
                    cx,
                );
                let active = this.reader.as_ref().unwrap();
                assert_eq!(active.book_id, "book_b");
                assert!(active.pages.is_none());
            });
        });

        let _ = std::fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn test_double_page_zoom_works_with_orig_sizes_when_images_incomplete(cx: &mut TestAppContext) {
        let (root, dirs) = test_dirs("double-zoom-orig");
        let comic_dir = root.join("comic");
        std::fs::create_dir_all(&comic_dir).unwrap();

        cx.update(|cx| {
            gpui_kit::init(cx);
        });
        let (view, cx) = cx.add_window_view(|window, cx| Yomu::with_dirs(dirs, window, cx));

        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                let mut book = make_book("dz", "Double Zoom", comic_dir.clone(), 3, 1);
                book.opened = true;
                let mut settings = this.library.settings().clone();
                settings.page_layout = PageLayout::Double;
                settings.first_page_is_cover = true;

                let mut reader = Reader::new(&book, &settings);
                reader.pages = Some(Arc::new(vec![
                    "001.png".into(),
                    "002.png".into(),
                    "003.png".into(),
                ]));
                reader.orig_sizes = vec![Some((800, 1200)), Some((800, 1200)), Some((800, 1200))];
                reader.viewport = Viewport {
                    width: 1400.0,
                    height: 900.0,
                    scale: 1.0,
                };
                reader.rebuild_spread_plan();
                assert!(reader.is_double_page_active());
                this.reader = Some(reader);

                let vp = Viewport {
                    width: 1400.0,
                    height: 900.0,
                    scale: 1.0,
                };
                // Neither page in the spread (1, 2) is decoded into reader.images yet;
                // zoom_to must still succeed using orig_sizes.
                this.zoom_to(2.0, (700.0, 450.0), vp, cx);
                assert!(
                    (this.reader.as_ref().unwrap().zoom - 2.0).abs() < 1e-4,
                    "double-page zoom must work from orig_sizes before images finish decoding"
                );

                // Single-page mode also works from orig_sizes without decoded image.
                let r = this.reader.as_mut().unwrap();
                r.page_layout = PageLayout::Single;
                r.rebuild_spread_plan();
                this.zoom_to(1.5, (700.0, 450.0), vp, cx);
                assert!((this.reader.as_ref().unwrap().zoom - 1.5).abs() < 1e-4);
            });
            let _ = window;
        });

        let _ = std::fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn test_trackpad_horizontal_swipe_navigation_and_panning(cx: &mut TestAppContext) {
        let (root, dirs) = test_dirs("trackpad-swipe");
        let comic_dir = root.join("comic");
        std::fs::create_dir_all(&comic_dir).unwrap();

        cx.update(|cx| {
            gpui_kit::init(cx);
        });
        let (view, cx) = cx.add_window_view(|window, cx| Yomu::with_dirs(dirs, window, cx));

        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                let mut book = make_book("ts", "Trackpad Swipe", comic_dir.clone(), 6, 2);
                book.opened = true;
                let mut settings = this.library.settings().clone();
                settings.page_layout = PageLayout::Single;
                settings.reading_direction = ReadingDirection::LeftToRight;
                settings.fit = FitMode::Page;
                settings.continuous = false;

                let mut reader = Reader::new(&book, &settings);
                reader.pages = Some(Arc::new((0..6).map(|i| format!("{i}.png")).collect()));
                reader.orig_sizes = vec![Some((800, 1200)); 6];
                let vp = Viewport {
                    width: 1200.0,
                    height: 900.0,
                    scale: 1.0,
                };
                reader.viewport = vp;
                this.reader = Some(reader);

                let wheel = |dx: f32, dy: f32, discrete: bool, phase: TouchPhase| {
                    WheelParams::new((dx, dy), false, (600.0, 450.0), discrete, phase, vp)
                };

                // 1. LTR: horizontal trackpad swipe tracks 1:1 and commits on Ended; trailing momentum is ignored.
                this.on_wheel(wheel(-150.0, 0.0, false, TouchPhase::Started), cx);
                assert_eq!(this.reader.as_ref().unwrap().page, 2);
                assert!((this.reader.as_ref().unwrap().swipe.offset_x() - (-150.0)).abs() < 1e-3);
                this.on_wheel(wheel(-200.0, 0.0, false, TouchPhase::Moved), cx);
                assert!((this.reader.as_ref().unwrap().swipe.offset_x() - (-350.0)).abs() < 1e-3);
                this.on_wheel(wheel(0.0, 0.0, false, TouchPhase::Ended), cx);
                assert_eq!(this.reader.as_ref().unwrap().page, 3);
                this.on_wheel(wheel(-80.0, 0.0, false, TouchPhase::Moved), cx);
                assert_eq!(this.reader.as_ref().unwrap().page, 3);

                // 2. LTR: horizontal trackpad swipe right tracks 1:1 and turns 1 page backward on Ended.
                this.on_wheel(wheel(350.0, 0.0, false, TouchPhase::Started), cx);
                assert!((this.reader.as_ref().unwrap().swipe.offset_x() - 350.0).abs() < 1e-3);
                this.on_wheel(wheel(0.0, 0.0, false, TouchPhase::Ended), cx);
                assert_eq!(this.reader.as_ref().unwrap().page, 2);

                // 3. RTL: swipe right advances forward, swipe left goes backward.
                this.reader.as_mut().unwrap().reading_direction = ReadingDirection::RightToLeft;
                this.on_wheel(wheel(350.0, 0.0, false, TouchPhase::Started), cx);
                this.on_wheel(wheel(0.0, 0.0, false, TouchPhase::Ended), cx);
                assert_eq!(this.reader.as_ref().unwrap().page, 3);
                this.on_wheel(wheel(-350.0, 0.0, false, TouchPhase::Started), cx);
                this.on_wheel(wheel(0.0, 0.0, false, TouchPhase::Ended), cx);
                assert_eq!(this.reader.as_ref().unwrap().page, 2);

                // 4. Discrete horizontal wheel (Shift+Wheel / tilt wheel) turns 1 page immediately.
                this.reader.as_mut().unwrap().reading_direction = ReadingDirection::LeftToRight;
                this.on_wheel(wheel(-96.0, 0.0, true, TouchPhase::Moved), cx);
                assert_eq!(this.reader.as_ref().unwrap().page, 3);

                // 5. Zoomed in: horizontal swipe pans first, only swiping at the horizontal edge.
                this.zoom_to(3.0, (600.0, 450.0), vp, cx);
                this.reader.as_mut().unwrap().set_scroll((0.0, 0.0));
                this.on_wheel(wheel(-50.0, 0.0, false, TouchPhase::Started), cx);
                assert_eq!(this.reader.as_ref().unwrap().page, 3);
                assert!(this.reader.as_ref().unwrap().off.0 > 0.0);

                // At left edge (off.0 == 0), swiping right turns backward on Ended.
                this.reader.as_mut().unwrap().set_scroll((0.0, 0.0));
                this.on_wheel(wheel(350.0, 0.0, false, TouchPhase::Started), cx);
                this.on_wheel(wheel(0.0, 0.0, false, TouchPhase::Ended), cx);
                assert_eq!(this.reader.as_ref().unwrap().page, 2);

                // 6. Continuous mode: horizontal swipe never turns pages, and lateral click is disabled.
                this.set_continuous(Some(true), cx);
                let page_before = this.reader.as_ref().unwrap().page;
                this.on_wheel(wheel(-350.0, 0.0, false, TouchPhase::Started), cx);
                this.on_wheel(wheel(0.0, 0.0, false, TouchPhase::Ended), cx);
                assert_eq!(this.reader.as_ref().unwrap().page, page_before);
                this.drag_start((100.0, 450.0));
                this.drag_end(100.0, vp, cx);
                assert_eq!(this.reader.as_ref().unwrap().page, page_before);

                // 7. Late TouchPhase::Ended with non-zero delta after release never starts a new swipe.
                this.set_continuous(Some(false), cx);
                this.on_wheel(wheel(-50.0, 0.0, false, TouchPhase::Ended), cx);
                assert!(!this.reader.as_ref().unwrap().swipe.is_active());
                assert_eq!(this.reader.as_ref().unwrap().swipe.offset_x(), 0.0);
            });
            let _ = window;
        });

        let _ = std::fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn test_goto_same_page_scroll_count_and_pinch_persistence(cx: &mut TestAppContext) {
        let (root, dirs) = test_dirs("reader-nav-pinch");
        let comic_dir = root.join("comic");
        std::fs::create_dir_all(&comic_dir).unwrap();

        cx.update(|cx| {
            gpui_kit::init(cx);
        });
        let (view, cx) = cx.add_window_view(|window, cx| Yomu::with_dirs(dirs, window, cx));

        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                let mut book = make_book("np", "Nav Pinch", comic_dir.clone(), 8, 0);
                book.opened = true;
                let mut settings = this.library.settings().clone();
                settings.continuous = false;
                settings.remember_zoom = true;

                let mut reader = Reader::new(&book, &settings);
                reader.pages = Some(Arc::new((0..8).map(|i| format!("{i}.png")).collect()));
                reader.orig_sizes = vec![Some((800, 1200)); 8];
                let vp = Viewport {
                    width: 800.0,
                    height: 600.0,
                    scale: 1.0,
                };
                reader.viewport = vp;
                this.reader = Some(reader);

                // 1. Same-page goto_page resets arrival to Start when scrolled down.
                this.zoom_to(2.0, (400.0, 300.0), vp, cx);
                this.reader.as_mut().unwrap().set_scroll((0.0, 200.0));
                this.goto_page(0, Arrive::Start, cx);
                assert_eq!(this.reader.as_ref().unwrap().arrive, Some(Arrive::Start));
                this.reader.as_mut().unwrap().settle(&vp);
                assert_eq!(this.reader.as_ref().unwrap().off.1, 0.0);

                // 2. Vim scroll count at boundary turns by `count` pages (not hardcoded 1).
                let r = this.reader.as_mut().unwrap();
                let max_y = layout::max_offset(r.settle(&vp).unwrap(), &vp).1;
                r.set_scroll((0.0, max_y));
                this.scroll(Dir::Down, Amount::Line, 3, vp, cx);
                assert_eq!(this.reader.as_ref().unwrap().page, 3);

                // 3. Pinch-to-zoom updates zoom during Moved and commits on Ended.
                this.save_pending = false;
                this.on_pinch((400.0, 300.0), 0.0, TouchPhase::Started, vp, cx);
                this.on_pinch((400.0, 300.0), 0.25, TouchPhase::Moved, vp, cx);
                assert!(!this.save_pending);
                let expected_zoom = this.reader.as_ref().unwrap().zoom;
                this.on_pinch((400.0, 300.0), 0.0, TouchPhase::Ended, vp, cx);
                assert!(this.save_pending);
                assert!((this.library.settings().zoom - expected_zoom).abs() < 1e-4);

                // 4. Header dropdown menu mask keeps top toolbar visible while open and resets on close.
                this.reader_header_menu_mask |= 1 << 1;
                assert_ne!(this.reader_header_menu_mask, 0);
                this.cleanup_current_reader();
                assert_eq!(this.reader_header_menu_mask, 0);
            });
            let _ = window;
        });

        let _ = std::fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn test_reader_sync_key_invalidates_on_fit_and_continuous_change(cx: &mut TestAppContext) {
        let root = std::env::temp_dir().join("yomu-sync-key-test");
        let _ = std::fs::remove_dir_all(&root);
        let comic_dir = root.join("comic");
        let _ = std::fs::create_dir_all(&comic_dir);
        let dirs = yomu::library::DataDirs::at(root.join("data")).unwrap();

        cx.update(|cx| {
            gpui_kit::init(cx);
        });
        let (view, cx) = cx.add_window_view(|window, cx| Yomu::with_dirs(dirs, window, cx));

        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                let mut book = make_book("sk", "Sync Key", comic_dir.clone(), 2, 0);
                book.opened = true;
                let mut settings = this.library.settings().clone();
                settings.fit = FitMode::Page;
                settings.continuous = false;

                let mut reader = Reader::new(&book, &settings);
                reader.pages = Some(Arc::new(vec!["0.png".into(), "1.png".into()]));
                reader.orig_sizes = vec![Some((2400, 3600)), Some((2400, 3600))];
                let vp = Viewport {
                    width: 800.0,
                    height: 600.0,
                    scale: 1.0,
                };
                reader.viewport = vp;
                this.reader = Some(reader);

                this.sync_reader(window, cx, 0.0);
                assert!(
                    !this.reader.as_ref().unwrap().wanted_scratch.is_empty(),
                    "initial sync should populate wanted_scratch"
                );
                assert_eq!(
                    this.reader.as_ref().unwrap().last_sync_key.unwrap().fit,
                    FitMode::Page
                );

                // Changing FitMode while zoom remains 1.0 must invalidate ReaderSyncKey
                // and recompute wanted_scratch.
                this.reader.as_mut().unwrap().wanted_scratch.clear();
                this.set_fit(FitMode::Original, cx);
                this.sync_reader(window, cx, 0.0);
                assert_eq!(
                    this.reader.as_ref().unwrap().last_sync_key.unwrap().fit,
                    FitMode::Original
                );
                assert!(
                    !this.reader.as_ref().unwrap().wanted_scratch.is_empty(),
                    "set_fit must invalidate ReaderSyncKey and rebuild wanted_scratch"
                );

                // Changing continuous mode while zoom remains 1.0 and keep range is 0..=1
                // must also invalidate ReaderSyncKey.
                this.reader.as_mut().unwrap().wanted_scratch.clear();
                this.set_continuous(Some(true), cx);
                this.sync_reader(window, cx, 0.0);
                assert!(
                    this.reader
                        .as_ref()
                        .unwrap()
                        .last_sync_key
                        .unwrap()
                        .continuous
                );
                assert!(
                    !this.reader.as_ref().unwrap().wanted_scratch.is_empty(),
                    "set_continuous must invalidate ReaderSyncKey and rebuild wanted_scratch"
                );
            });
        });

        let _ = std::fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn test_zoom_tier_upgrade_evicts_non_visible_lower_tier_pages(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let (root, dirs) = test_dirs("zoom-tier-evict");
        let view = cx.add_window(|window, cx| Yomu::with_dirs(dirs, window, cx));

        let mut book = Book {
            id: "zoom-evict-book".into(),
            title: "Zoom Evict".into(),
            series: None,
            path: root.join("zoom.cbz"),
            kind: yomu::archive::SourceKind::Archive,
            page_count: 5,
            current_page: 0,
            opened: true,
            added_at: 1,
            last_read: Some(1),
            marks: Default::default(),
            spread_overrides: Default::default(),
            page_dimensions: Default::default(),
            metadata: None,
        };
        for i in 0..5 {
            book.insert_page_dimension(format!("p{i}.png"), (1200, 1800));
        }

        let _ = view.update(cx, |this, window, cx| {
            this.library.add(book.clone());
            let mut reader = Reader::new(&book, this.library.settings());
            reader.pages = Some(Arc::new((0..5).map(|i| format!("p{i}.png")).collect()));
            reader.total = 5;
            reader.orig_sizes = vec![Some((1200, 1800)); 5];
            reader.page = 0;
            reader.fit = FitMode::Page;
            reader.zoom = 1.0;

            // Seed pages 0, 1, 2 at tier 1024
            for ix in 0..3 {
                let img = Arc::new(RenderImage::new(vec![Frame::new(image::RgbaImage::new(
                    16, 24,
                ))]));
                reader.images.insert(
                    ix,
                    Page {
                        image: img,
                        orig: (1200, 1800),
                        tier: 1024,
                        bytes: 1024 * 1024,
                    },
                );
            }
            this.reader = Some(reader);
            this.sync_reader(window, cx, 0.0);
            let initial_tier = this
                .reader
                .as_ref()
                .unwrap()
                .last_sync_key
                .unwrap()
                .zoom_tier;

            // Zoom in so zoom_tier increases strictly above initial_tier
            this.reader.as_mut().unwrap().zoom = 4.0;
            this.sync_reader(window, cx, 0.0);
            let upgraded_tier = this
                .reader
                .as_ref()
                .unwrap()
                .last_sync_key
                .unwrap()
                .zoom_tier;
            assert!(upgraded_tier > initial_tier);

            let reader = this.reader.as_ref().unwrap();
            assert!(
                reader.images.contains_key(&0),
                "currently visible page 0 must remain cached until higher tier arrives"
            );
            assert!(
                !reader.images.contains_key(&1) && !reader.images.contains_key(&2),
                "non-visible lower-tier prefetch pages must be evicted on zoom-in"
            );
        });

        let _ = std::fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn test_sync_reader_omits_excess_prefetch_pages_within_vram_budget(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let (root, dirs) = test_dirs("sync-vram-budget");
        let view = cx.add_window(|window, cx| Yomu::with_dirs(dirs, window, cx));

        let mut book = make_book("vram-book", "VRAM Budget", root.join("vram.cbz"), 10, 4);
        book.opened = true;
        for i in 0..10 {
            book.insert_page_dimension(format!("p{i}.png"), (4096, 6144));
        }

        let _ = view.update(cx, |this, window, cx| {
            this.library.add(book.clone());
            let mut reader = Reader::new(&book, this.library.settings());
            reader.pages = Some(Arc::new((0..10).map(|i| format!("p{i}.png")).collect()));
            reader.total = 10;
            reader.orig_sizes = vec![Some((4096, 6144)); 10];
            reader.page = 4;
            reader.fit = FitMode::Page;
            reader.continuous = false;
            reader.zoom = 8.0; // forces Tier 6144

            // Seed all 10 pages at Tier 6144 with 1024x1536 texture dimensions (qualifies for
            // mipmap 4/3 factor) and 96 MiB CPU bytes => 128 MiB estimated GPU bytes each.
            // 10 * 128 MiB = 1280 MiB, which exceeds max reader_vram_budget() (768 MiB).
            for ix in 0..10 {
                let img = Arc::new(RenderImage::new(vec![Frame::new(image::RgbaImage::new(
                    1024, 1536,
                ))]));
                reader.images.insert(
                    ix,
                    Page {
                        image: img,
                        orig: (4096, 6144),
                        tier: 6144,
                        bytes: 96 * 1024 * 1024,
                    },
                );
            }
            this.reader = Some(reader);
            this.sync_reader(window, cx, 0.0);

            let reader = this.reader.as_ref().unwrap();
            assert!(
                reader.images.contains_key(&4),
                "active visible page 4 must be retained"
            );
            assert!(
                reader.images.len() < 10,
                "plan_eviction_with_keep must evict excess pages beyond reader_vram_budget()"
            );

            // Any evicted page must NOT be re-requested in wanted_scratch or reader.pending.
            for ix in 0..10 {
                if !reader.images.contains_key(&ix) {
                    assert!(
                        !reader.wanted_scratch.iter().any(|&(w_ix, _)| w_ix == ix),
                        "evicted page {ix} must not be re-added to wanted_scratch"
                    );
                    assert!(
                        !reader.pending.contains(&ix),
                        "evicted page {ix} must not be re-dispatched into reader.pending"
                    );
                }
            }
        });

        let _ = std::fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn test_page_decoded_with_existing_dimensions_does_not_bump_mutation_seq(
        cx: &mut TestAppContext,
    ) {
        cx.update(gpui_kit::init);
        let (root, dirs) = test_dirs("decoded-existing-dim");
        let view = cx.add_window(|window, cx| Yomu::with_dirs(dirs, window, cx));

        let mut book = make_book("dim-book-1", "Existing Dim", root.join("dim1.cbz"), 2, 0);
        book.opened = true;
        book.insert_page_dimension("p0.png".into(), (1200, 1800));

        let _ = view.update(cx, |this, _window, cx| {
            this.library.add(book.clone());
            let mut reader = Reader::new(&book, this.library.settings());
            reader.pages = Some(Arc::new(vec!["p0.png".into(), "p1.png".into()]));
            reader.total = 2;
            let cancel_token = Arc::new(AtomicBool::new(false));
            reader.pending.insert(0);
            reader.cancellations.insert(0, cancel_token.clone());
            this.reader = Some(reader);

            let seq_before = this.library.mutation_seq();
            let save_seq_before = this.save_seq;
            let save_pending_before = this.save_pending;
            let img = Arc::new(RenderImage::new(vec![Frame::new(image::RgbaImage::new(
                16, 24,
            ))]));

            this.page_decoded(
                book.id.clone(),
                0,
                1024,
                cancel_token,
                Ok((img, (1200, 1800), 1024)),
                cx,
            );

            assert_eq!(
                this.library.mutation_seq(),
                seq_before,
                "page_decoded with already-stored dimensions must not bump mutation_seq"
            );
            assert_eq!(this.save_seq, save_seq_before);
            assert_eq!(this.save_pending, save_pending_before);
        });

        let _ = std::fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn test_page_decoded_with_new_dimensions_inserts_and_schedules_save(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let (root, dirs) = test_dirs("decoded-new-dim");
        let view = cx.add_window(|window, cx| Yomu::with_dirs(dirs, window, cx));

        let mut book = make_book("dim-book-2", "New Dim", root.join("dim2.cbz"), 2, 0);
        book.opened = true;

        let _ = view.update(cx, |this, _window, cx| {
            this.library.add(book.clone());
            let mut reader = Reader::new(&book, this.library.settings());
            reader.pages = Some(Arc::new(vec!["p0.png".into(), "p1.png".into()]));
            reader.total = 2;
            let cancel_token = Arc::new(AtomicBool::new(false));
            reader.pending.insert(1);
            reader.cancellations.insert(1, cancel_token.clone());
            this.reader = Some(reader);

            let seq_before = this.library.mutation_seq();
            let save_seq_before = this.save_seq;
            let img = Arc::new(RenderImage::new(vec![Frame::new(image::RgbaImage::new(
                16, 24,
            ))]));

            this.page_decoded(
                book.id.clone(),
                1,
                1024,
                cancel_token,
                Ok((img, (1400, 2100), 2048)),
                cx,
            );

            assert!(
                this.library.mutation_seq() > seq_before,
                "page_decoded with new dimensions must bump mutation_seq"
            );
            assert_eq!(
                this.library
                    .get(&book.id)
                    .unwrap()
                    .page_dimensions
                    .get("p1.png"),
                Some(&(1400, 2100))
            );
            assert!(
                this.save_seq > save_seq_before,
                "page_decoded with new dimensions must increment save_seq via save_library_debounced"
            );
            assert!(
                this.save_pending,
                "page_decoded with new dimensions must set save_pending"
            );
        });

        let _ = std::fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn test_audit_003_continuous_arrive_requests_target_page_and_guards_scroll_shift(
        cx: &mut TestAppContext,
    ) {
        cx.update(gpui_kit::init);
        let (root, dirs) = test_dirs("audit-003-continuous-arrive");
        let view = cx.add_window(|window, cx| Yomu::with_dirs(dirs, window, cx));

        let mut book = make_book(
            "arrive-cont",
            "Arrive Continuous",
            root.join("arrive.cbz"),
            20,
            10,
        );
        book.opened = true;

        let _ = view.update(cx, |this, window, cx| {
            this.library.add(book.clone());
            let mut reader = Reader::new(&book, this.library.settings());
            reader.continuous = true;
            reader.pages = Some(Arc::new((0..20).map(|i| format!("p{i:02}.png")).collect()));
            reader.total = 20;
            reader.page = 10;
            reader.orig_sizes = vec![None; 20];
            reader.arrive = Some(yomu::layout::Arrive::Start);
            reader.rebuild_spread_plan();
            this.reader = Some(reader);

            this.sync_reader(window, cx, 0.0);

            let reader = this.reader.as_ref().unwrap();
            assert!(
                reader.wanted_scratch.iter().any(|&(ix, _)| ix == 10),
                "sync_reader with pending arrive must request target page 10, got {:?}",
                reader.wanted_scratch
            );
            for ix in 0..=3 {
                assert!(
                    !reader.wanted_scratch.iter().any(|&(w_ix, _)| w_ix == ix),
                    "sync_reader with pending arrive at page 10 must not request page {ix}"
                );
            }
            assert_eq!(reader.arrive, Some(yomu::layout::Arrive::Start));
            assert_eq!(reader.off.1, 0.0);

            let cancel_token = Arc::new(AtomicBool::new(false));
            let reader_mut = this.reader.as_mut().unwrap();
            reader_mut.pending.insert(0);
            reader_mut.cancellations.insert(0, cancel_token.clone());
            let img = Arc::new(RenderImage::new(vec![Frame::new(image::RgbaImage::new(
                16, 48,
            ))]));

            this.page_decoded(
                book.id.clone(),
                0,
                1024,
                cancel_token,
                Ok((img, (1000, 3000), 1024)),
                cx,
            );

            let reader = this.reader.as_ref().unwrap();
            assert_eq!(
                reader.off.1, 0.0,
                "page_decoded while arrive is pending must not shift off.1"
            );
            assert_eq!(
                reader.scroll_target.1, 0.0,
                "page_decoded while arrive is pending must not shift scroll_target.1"
            );
        });

        let _ = std::fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn test_audit_002_continuous_zoomed_out_only_active_page_bypasses_vram_budget(
        cx: &mut TestAppContext,
    ) {
        cx.update(gpui_kit::init);
        let (root, dirs) = test_dirs("audit-002-continuous-vram");
        let view = cx.add_window(|window, cx| Yomu::with_dirs(dirs, window, cx));

        let mut book = make_book(
            "cont-vram",
            "Continuous VRAM",
            root.join("cont-vram.cbz"),
            20,
            0,
        );
        book.opened = true;
        for i in 0..20 {
            book.insert_page_dimension(format!("p{i:02}.png"), (1000, 100));
        }

        let _ = view.update(cx, |this, window, cx| {
            this.library.add(book.clone());
            let mut reader = Reader::new(&book, this.library.settings());
            reader.continuous = true;
            reader.zoom = 1.0;
            reader.arrive = None;
            reader.off = (0.0, 0.0);
            reader.scroll_target = (0.0, 0.0);
            reader.pages = Some(Arc::new((0..20).map(|i| format!("p{i:02}.png")).collect()));
            reader.total = 20;
            reader.orig_sizes = vec![Some((1000, 100)); 20];
            reader.rebuild_spread_plan();

            // Seed page 0 at the exact reader_vram_budget() so any additional uncached page in
            // vis_start..=vis_end exceeds the budget unless it is the active reader.page.
            let budget = yomu::pagecache::reader_vram_budget();
            let seed_img = Arc::new(RenderImage::new(vec![Frame::new(image::RgbaImage::new(
                1, 1,
            ))]));
            reader.images.insert(
                0,
                Page {
                    image: seed_img,
                    orig: (1000, 100),
                    tier: 6144,
                    bytes: budget,
                },
            );
            this.reader = Some(reader);

            this.sync_reader(window, cx, 0.0);

            let reader = this.reader.as_ref().unwrap();
            let (vis_start, vis_end) = reader.continuous_visible_range(
                reader.off.1,
                reader.off.1 + reader.viewport.height,
                &reader.viewport,
            );
            assert!(
                vis_end > 1,
                "expected multiple visible pages in continuous mode, got {vis_start}..={vis_end}"
            );
            assert!(
                reader.page > 0 && reader.page <= vis_end,
                "expected active reader.page ({}) inside visible range {vis_start}..={vis_end}",
                reader.page
            );
            assert!(
                reader.wanted_scratch.iter().any(|&(ix, _)| ix == reader.page),
                "active reader.page ({}) must bypass budget in wanted_scratch",
                reader.page
            );
            for ix in vis_start..=vis_end {
                if ix != 0 && ix != reader.page {
                    assert!(
                        !reader.wanted_scratch.iter().any(|&(w_ix, _)| w_ix == ix),
                        "non-active visible page {ix} must be omitted from wanted_scratch when over budget"
                    );
                }
            }
        });

        let _ = std::fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn test_audit_005_cleanup_current_reader_offloads_rar_session_drop(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let (root, dirs) = test_dirs("cleanup-rar-session");
        let cbr_path = root.join("test.cbr");
        std::fs::write(
            &cbr_path,
            yomu::archive::make_multi_page_cbr(&["page_001.jpg", "page_002.jpg"]),
        )
        .unwrap();

        let session =
            Arc::new(yomu::archive::RarSession::open(&cbr_path).expect("open rar session"));
        let weak_session = Arc::downgrade(&session);

        let view = cx.add_window(|window, cx| Yomu::with_dirs(dirs, window, cx));
        let book = make_book("cbr-book", "CBR Book", cbr_path.clone(), 2, 0);

        let _ = view.update(cx, |this, _window, _cx| {
            let mut reader = Reader::new(&book, this.library.settings());
            reader.rar_session = Some(session);
            this.reader = Some(reader);

            this.cleanup_current_reader();
            assert!(this.reader.is_none());
        });

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while weak_session.strong_count() > 0 && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(
            weak_session.strong_count(),
            0,
            "offloaded rar-session-drop thread must drop RarSession cleanly"
        );

        let _ = std::fs::remove_dir_all(&root);
    }
}
