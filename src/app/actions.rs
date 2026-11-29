#![forbid(unsafe_code)]

//! Menu, dialog, confirmation, and book action orchestration.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::description_list::{DescriptionItem, DescriptionList};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::{WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{App, AppContext, Context, Entity, Focusable, SharedString, Window, px};

use yomu::library::Book;
use yomu::menu::{self, BookAction, Entry};

use crate::app::state::Yomu;
use crate::ui::overlays::{ConfirmAction, ConfirmDialog, Overlay, PropertiesDialog, SeriesDialog};

impl Yomu {
    pub(crate) fn build_book_context_menu(
        &mut self,
        id: &str,
        menu: PopupMenu,
        yomu: Entity<Self>,
        cx: &mut Context<Self>,
    ) -> PopupMenu {
        if self.is_quitting {
            return menu;
        }

        #[cfg(test)]
        {
            self.last_context_menu_book = Some(id.to_string());
        }
        let (entries, target_ids): (Vec<Entry>, Arc<[String]>) =
            if self.selection.contains(id) && self.selection.len() > 1 {
                let selected_ids = self.selected_ids();
                (
                    menu::selection_menu(selected_ids.len()),
                    Arc::from(selected_ids),
                )
            } else {
                if !self.selection.is_empty() {
                    self.selection.clear();
                    cx.notify();
                }
                let Some(book) = self.library.get(id) else {
                    return menu;
                };
                (
                    menu::book_menu(book, book.path.exists()),
                    Arc::from([id.to_string()]),
                )
            };

        let book_id: Arc<str> = Arc::from(id);
        Self::append_book_menu_entries(menu, entries, &book_id, &target_ids, &yomu)
    }

    pub(crate) fn build_group_context_menu(
        &mut self,
        group_key: &str,
        group_name: &str,
        menu: PopupMenu,
        yomu: Entity<Self>,
        cx: &mut Context<Self>,
    ) -> PopupMenu {
        if self.is_quitting {
            return menu;
        }
        let book_ids: Vec<String> = self
            .library
            .books()
            .iter()
            .filter(|b| crate::ui::library_view::book_belongs_to_group(b, group_key))
            .map(|b| b.id.clone())
            .collect();
        if !self.selection.is_empty() && !book_ids.iter().any(|id| self.selection.contains(id)) {
            self.selection.clear();
            cx.notify();
        }

        let entries = menu::group_menu(group_name, book_ids.len());
        let shared_ids: Arc<[String]> = book_ids.into();
        let group_id: Arc<str> = format!("group:{group_key}").into();
        Self::append_book_menu_entries(menu, entries, &group_id, &shared_ids, &yomu)
    }

    fn append_book_menu_entries(
        mut menu: PopupMenu,
        entries: Vec<Entry>,
        item_id: &Arc<str>,
        target_ids: &Arc<[String]>,
        yomu: &Entity<Self>,
    ) -> PopupMenu {
        menu = menu.min_w(px(200.));
        for entry in entries {
            match entry {
                Entry::Separator => {
                    menu = menu.separator();
                }
                Entry::Item(item) => {
                    let icon = match item.action {
                        BookAction::Open => IconName::BookOpen,
                        BookAction::StartOver | BookAction::ResetProgress => IconName::RotateCcw,
                        BookAction::MarkRead => IconName::CircleCheck,
                        BookAction::MarkUnread => IconName::CircleX,
                        BookAction::RevealFile => IconName::FolderOpen,
                        BookAction::Properties => IconName::Info,
                        BookAction::SetSeries => IconName::Library,
                        BookAction::Remove | BookAction::RemoveSelected => IconName::Trash,
                        BookAction::ClearSelection => IconName::X,
                    };
                    let action = item.action;
                    let item_id = Arc::clone(item_id);
                    let target_ids = Arc::clone(target_ids);
                    let yomu = yomu.clone();
                    menu = menu.item(
                        PopupMenuItem::new(item.label)
                            .icon(icon)
                            .disabled(!item.enabled)
                            .on_click(move |_, window, cx| {
                                yomu.update(cx, |this, cx| {
                                    this.run_book_action(action, &item_id, &target_ids, window, cx);
                                });
                            }),
                    );
                }
            }
        }
        menu
    }

    pub(crate) fn open_series_dialog(
        &mut self,
        book_ids: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_quitting || book_ids.is_empty() {
            return;
        }
        let books: Vec<&Book> = book_ids
            .iter()
            .filter_map(|id| self.library.get(id))
            .collect();
        let existing = books
            .first()
            .and_then(|first| first.series.clone())
            .filter(|name| {
                books.iter().all(|book| {
                    book.series
                        .as_deref()
                        .is_some_and(|other| other.eq_ignore_ascii_case(name))
                })
            });
        let common_parent = books
            .first()
            .and_then(|book| book.path.parent().map(PathBuf::from))
            .filter(|parent| {
                books
                    .iter()
                    .all(|book| book.path.parent() == Some(parent.as_path()))
            })
            .and_then(|parent| {
                parent
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
            });
        let value = existing.or(common_parent).unwrap_or_default();
        self.dismiss();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(value)
                .placeholder("Type a series name…")
        });
        let yomu = cx.entity().clone();
        cx.subscribe(&input, move |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.save_series_dialog(cx);
                let _ = this.window_handle.update(cx, |_, window, cx| {
                    window.close_dialog(cx);
                });
            }
        })
        .detach();
        self.overlay = Some(Overlay::Series(SeriesDialog {
            book_ids: book_ids.clone(),
            input: input.clone(),
        }));
        cx.notify();

        let title = if book_ids.len() == 1 {
            "Set Series"
        } else {
            "Set Series for Selected Books"
        };
        let input_clone = input.clone();
        let initial_focus = std::cell::Cell::new(true);

        window.open_dialog(cx, move |dialog, window, cx| {
            if initial_focus.replace(false) {
                input_clone.read(cx).focus_handle(cx).focus(window, cx);
            }
            let yomu_close = yomu.clone();
            let yomu_save = yomu.clone();
            dialog
                .title(title)
                .close_button(true)
                .centered()
                .w(px(460.))
                .on_close(move |_, window, cx| {
                    yomu_close.update(cx, |this, cx| {
                        if matches!(this.overlay, Some(Overlay::Series(_))) {
                            this.dismiss();
                        }
                        window.focus(&this.focus_handle, cx);
                        cx.notify();
                    });
                })
                .child(
                    v_flex()
                        .gap_3()
                        .py_2()
                        .child(
                            gpui_kit::div()
                                .text_xs()
                                .text_color(yomu.read(cx).colors.muted)
                                .child("Assign a series name to group these volumes."),
                        )
                        .child(
                            Input::new(&input_clone)
                                .id("series-name-input")
                                .cleanable(true),
                        ),
                )
                .footer(
                    h_flex()
                        .justify_end()
                        .gap_2()
                        .child(Button::new("series-cancel").label("Cancel").on_click(
                            move |_, window, cx| {
                                window.close_dialog(cx);
                            },
                        ))
                        .child(Button::new("series-save").primary().label("Save").on_click(
                            move |_, window, cx| {
                                yomu_save.update(cx, |this, cx| {
                                    this.save_series_dialog(cx);
                                });
                                window.close_dialog(cx);
                            },
                        )),
                )
        });
    }

    pub(crate) fn save_series_dialog(&mut self, cx: &mut Context<Self>) {
        if self.is_quitting {
            return;
        }
        let Some(Overlay::Series(dialog)) = self.overlay.take() else {
            return;
        };
        self.overlay_closed_at = Some(Instant::now());
        let count = dialog.book_ids.len();
        let value = dialog.input.read(cx).value().to_string();
        let series = (!value.trim().is_empty()).then_some(value);

        self.library.set_series(&dialog.book_ids, series.clone());
        self.prune_open_group();
        self.save_library(cx);
        let message = match (&series, count) {
            (Some(name), 1) => format!("Added to series “{name}”"),
            (Some(name), _) => format!("Assigned {count} books to “{name}”"),
            (None, 1) => "Removed from series".to_string(),
            (None, _) => format!("Removed {count} books from their series"),
        };
        self.show_toast(message, cx);
        cx.notify();
    }

    /// Run a menu action, asking first if it would throw away progress.
    pub(crate) fn run_book_action(
        &mut self,
        action: BookAction,
        id: &str,
        target_ids: &[String],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_quitting {
            return;
        }
        match action {
            BookAction::Open => {
                if let Some(group_key) = id.strip_prefix("group:") {
                    self.enter_group(group_key.to_string(), cx);
                    self.dismiss();
                    return;
                }
            }
            BookAction::SetSeries => {
                let ids = if !target_ids.is_empty() {
                    target_ids.to_vec()
                } else if id.starts_with("group:")
                    || (self.selection.contains(id) && self.selection.len() > 1)
                {
                    self.selected_ids()
                } else {
                    vec![id.to_string()]
                };
                self.open_series_dialog(ids, window, cx);
                return;
            }
            BookAction::MarkRead => {
                let ids = if !target_ids.is_empty() {
                    target_ids.to_vec()
                } else {
                    self.selected_ids()
                };
                if ids.len() > 1 || id.starts_with("group:") {
                    if ids.is_empty() {
                        return;
                    }
                    let mut count = 0usize;
                    for bid in &ids {
                        if let Some(book) = self.library.get_mut(bid) {
                            book.mark_read();
                            self.progress
                                .set(bid, book.current_page, book.opened, book.last_read);
                            count += 1;
                        }
                    }
                    if count == 0 {
                        return;
                    }
                    self.save_progress(cx);
                    self.save_library(cx);
                    for bid in &ids {
                        self.selection.remove(bid);
                    }
                    self.dismiss();
                    let msg = if count == 1 {
                        "Marked 1 book as read".to_string()
                    } else {
                        format!("Marked {count} books as read")
                    };
                    self.show_toast(msg, cx);
                    return;
                }
            }
            BookAction::MarkUnread => {
                let ids = if !target_ids.is_empty() {
                    target_ids.to_vec()
                } else {
                    self.selected_ids()
                };
                if ids.len() > 1 || id.starts_with("group:") {
                    if ids.is_empty() {
                        return;
                    }
                    let has_progress = ids
                        .iter()
                        .filter_map(|bid| self.library.get(bid))
                        .any(|book| book.has_progress());
                    if has_progress {
                        let count = ids.len();
                        let message = if count == 1 {
                            "Reset reading progress for this book? You'll start from page 1 next time.".to_string()
                        } else {
                            format!(
                                "Reset reading progress for {count} books? You'll start from page 1 next time."
                            )
                        };
                        self.open_confirm_alert(
                            ConfirmDialog {
                                title: "Mark as Unread?".into(),
                                message: message.into(),
                                confirm_label: "Reset Progress",
                                action: ConfirmAction::MarkUnreadBooks(ids),
                            },
                            window,
                            cx,
                        );
                        return;
                    }
                    self.mark_books_unread(&ids, cx);
                    return;
                }
            }
            BookAction::RemoveSelected => {
                if id.starts_with("group:") || target_ids.len() > 1 {
                    self.request_remove_books(target_ids, window, cx);
                    return;
                }
                self.request_remove_selected(window, cx);
                return;
            }
            BookAction::ClearSelection => {
                self.dismiss();
                self.selection.clear();
                cx.notify();
                return;
            }
            _ => {}
        }
        let confirmation = {
            let Some(book) = self.library.get(id) else {
                self.dismiss();
                cx.notify();
                return;
            };
            menu::confirmation(action, book)
        };
        if let Some(confirmation) = confirmation {
            let confirm_dialog = ConfirmDialog {
                title: confirmation.title.into(),
                message: confirmation.message.into(),
                confirm_label: confirmation.confirm_label,
                action: ConfirmAction::Book(action, id.to_string()),
            };
            self.open_confirm_alert(confirm_dialog, window, cx);
            return;
        }
        self.perform_book_action(action, id, window, cx);
    }

    pub(crate) fn perform_book_action(
        &mut self,
        action: BookAction,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_quitting {
            return;
        }
        self.dismiss();
        let Some(title) = self.library.get(id).map(|book| book.title.clone()) else {
            cx.notify();
            return;
        };
        match action {
            BookAction::Open => self.open_book(id, window, cx),
            BookAction::StartOver => {
                if let Some(book) = self.library.get_mut(id) {
                    book.start_over();
                    self.progress
                        .set(id, book.current_page, book.opened, book.last_read);
                }
                self.save_progress(cx);
                self.save_library(cx);
                self.open_book(id, window, cx);
            }
            BookAction::MarkRead => {
                if let Some(book) = self.library.get_mut(id) {
                    book.mark_read();
                    self.progress
                        .set(id, book.current_page, book.opened, book.last_read);
                }
                self.save_progress(cx);
                self.save_library(cx);
                self.show_toast(format!("Marked “{title}” as read"), cx);
            }
            BookAction::MarkUnread | BookAction::ResetProgress => {
                if let Some(book) = self.library.get_mut(id) {
                    book.reset_progress();
                    self.progress
                        .set(id, book.current_page, book.opened, book.last_read);
                }
                self.save_progress(cx);
                self.save_library(cx);
                let message = if action == BookAction::ResetProgress {
                    format!("Progress reset for “{title}”")
                } else {
                    format!("Marked “{title}” as unread")
                };
                self.show_toast(message, cx);
            }
            BookAction::RevealFile => match self.library.get(id).map(|book| book.path.clone()) {
                Some(path) if path.exists() => cx.reveal_path(&path),
                _ => self.show_toast(format!("“{title}” is missing from disk"), cx),
            },
            BookAction::Properties => {
                self.open_properties_dialog(id, window, cx);
            }
            BookAction::SetSeries => {}
            BookAction::Remove => self.remove_book(id, cx),
            // Handled in `run_book_action`; they never reach here.
            BookAction::RemoveSelected | BookAction::ClearSelection => {}
        }
        cx.notify();
    }

    pub(crate) fn open_properties_dialog(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_quitting {
            return;
        }
        let (title, rows): (SharedString, Vec<(String, String)>) = {
            let Some(book) = self.library.get(id) else {
                return;
            };
            (book.title.clone().into(), menu::properties(book))
        };
        self.dismiss();
        self.overlay = Some(Overlay::Properties(PropertiesDialog {
            title: title.clone(),
            rows: rows.clone(),
        }));
        cx.notify();

        let yomu = cx.entity().clone();
        let content_rows = rows.clone();
        let initial_focus = std::cell::Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if initial_focus.replace(false) {
                let focus = yomu.read(cx).focus_handle.clone();
                window.focus(&focus, cx);
            }
            let yomu_close = yomu.clone();
            dialog
                .title(title.clone())
                .close_button(true)
                .centered()
                .w(px(520.))
                .on_close(move |_, window, cx| {
                    yomu_close.update(cx, |this, cx| {
                        if matches!(this.overlay, Some(Overlay::Properties(_))) {
                            this.dismiss();
                            window.focus(&this.focus_handle, cx);
                            cx.notify();
                        }
                    });
                })
                .child(
                    DescriptionList::new()
                        .columns(1)
                        .bordered(false)
                        .label_width(px(100.))
                        .children(
                            content_rows
                                .iter()
                                .cloned()
                                .map(|(label, value)| DescriptionItem::new(label).value(value)),
                        ),
                )
                .footer(h_flex().justify_end().child(
                    Button::new("properties-close").label("Close").on_click(
                        move |_, window, cx| {
                            window.close_dialog(cx);
                        },
                    ),
                ))
        });
    }

    pub(crate) fn show_confirm_alert_on_window(
        window: &mut Window,
        cx: &mut App,
        dialog: &ConfirmDialog,
        yomu: Entity<Self>,
        was_in_settings: bool,
    ) {
        let title = dialog.title.clone();
        let message = dialog.message.clone();
        let confirm_label = dialog.confirm_label;
        let action = dialog.action.clone();
        let is_destructive = matches!(
            action,
            ConfirmAction::ClearAllData
                | ConfirmAction::ForceQuit
                | ConfirmAction::RemoveBooks(_)
                | ConfirmAction::RemoveSelected
                | ConfirmAction::ResetSettings
                | ConfirmAction::Book(BookAction::Remove | BookAction::RemoveSelected, _)
        );

        let initial_focus = std::cell::Cell::new(true);
        window.open_alert_dialog(cx, move |alert, window, cx| {
            if initial_focus.replace(false) {
                let focus = yomu.read(cx).focus_handle.clone();
                window.focus(&focus, cx);
            }
            let yomu_ok = yomu.clone();
            let yomu_cancel = yomu.clone();
            let action_cancel = action.clone();
            alert
                .confirm()
                .centered()
                .title(title.clone())
                .description(message.clone())
                .ok_text(confirm_label)
                .ok_variant(if is_destructive {
                    ButtonVariant::Danger
                } else {
                    ButtonVariant::Primary
                })
                .on_ok(move |_event, window, cx| {
                    yomu_ok.update(cx, |this, cx| {
                        this.confirm_accept(window, cx);
                        window.focus(&this.focus_handle, cx);
                    });
                    true
                })
                .on_cancel(move |_event, window, cx| {
                    yomu_cancel.update(cx, |this, cx| {
                        let back_to_settings =
                            was_in_settings && action_cancel.returns_to_settings();
                        this.confirm_return_to_settings = false;
                        this.dismiss();
                        if back_to_settings {
                            this.overlay = Some(Overlay::Settings);
                        }
                        window.focus(&this.focus_handle, cx);
                        cx.notify();
                    });
                    true
                })
        });
    }

    pub(crate) fn open_confirm_alert(
        &mut self,
        dialog: ConfirmDialog,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_quitting && !matches!(dialog.action, ConfirmAction::ForceQuit) {
            return;
        }
        let was_in_settings = matches!(self.overlay, Some(Overlay::Settings));
        self.confirm_return_to_settings = was_in_settings && dialog.action.returns_to_settings();
        self.overlay = Some(Overlay::Confirm(dialog.clone()));
        cx.notify();
        let entity = cx.entity().clone();
        Self::show_confirm_alert_on_window(window, cx, &dialog, entity, was_in_settings);
    }

    pub(crate) fn prompt_confirm(&mut self, dialog: ConfirmDialog, cx: &mut Context<Self>) {
        if self.is_quitting && !matches!(dialog.action, ConfirmAction::ForceQuit) {
            return;
        }
        let was_in_settings = matches!(self.overlay, Some(Overlay::Settings));
        self.confirm_return_to_settings = was_in_settings && dialog.action.returns_to_settings();
        self.overlay = Some(Overlay::Confirm(dialog.clone()));
        cx.notify();
        let entity = cx.entity().clone();
        let _ = self.window_handle.update(cx, |_, window, cx| {
            Self::show_confirm_alert_on_window(window, cx, &dialog, entity, was_in_settings);
        });
    }

    pub(crate) fn confirm_accept(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Overlay::Confirm(dialog)) = self.overlay.take() else {
            return;
        };
        if self.is_quitting && !matches!(dialog.action, ConfirmAction::ForceQuit) {
            return;
        }
        self.overlay_closed_at = Some(Instant::now());
        let back_to_settings =
            self.confirm_return_to_settings && dialog.action.returns_to_settings();
        self.confirm_return_to_settings = false;
        match dialog.action {
            ConfirmAction::Book(action, id) => self.perform_book_action(action, &id, window, cx),
            ConfirmAction::MarkUnreadBooks(ids) => self.mark_books_unread(&ids, cx),
            ConfirmAction::RemoveBooks(ids) => self.remove_books(&ids, cx),
            ConfirmAction::RemoveSelected => self.remove_selected(cx),
            ConfirmAction::ResetSettings => self.reset_settings(cx),
            ConfirmAction::ClearThumbnailCache => self.clear_thumbnail_cache(cx),
            ConfirmAction::ClearAllData => self.clear_all_data(cx),
            ConfirmAction::ForceQuit => {
                self.overlay = None;
                cx.quit();
            }
        }
        if back_to_settings {
            self.overlay = Some(Overlay::Settings);
            window.focus(&self.focus_handle, cx);
        }
    }

    /// Core domain cleanup when removing books from the library.
    ///
    /// Removes books from `Library` (and deletes cached covers), purges corresponding
    /// progress records from `ProgressStore`, unselects removed books, and prunes empty groups.
    fn remove_books_domain(&mut self, ids: &[String]) {
        if self
            .reader
            .as_ref()
            .is_some_and(|r| ids.iter().any(|id| id == &r.book_id))
        {
            self.cleanup_current_reader();
        }
        if self
            .selected_book_id
            .as_ref()
            .is_some_and(|sel| ids.iter().any(|id| id == sel))
        {
            self.selected_book_id = None;
            if matches!(self.active_view, crate::ui::sidebar::MainView::Details(_)) {
                self.active_section = crate::ui::sidebar::SidebarSection::AllManga;
                self.active_view = crate::ui::sidebar::MainView::AllManga;
            }
        }
        for id in ids {
            if let Some(book) = self.library.get(id) {
                yomu::archive::evict_archive_pool(&book.path);
            }
            self.library.remove(id, &self.dirs);
            self.progress.remove(id);
            self.selection.remove(id);
        }
        self.prune_selection();
        self.prune_open_group();
    }

    pub(crate) fn remove_book(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.is_quitting {
            return;
        }
        let Some(title) = self.library.get(id).map(|b| b.title.clone()) else {
            return;
        };
        self.remove_books_domain(&[id.to_string()]);
        self.save_progress(cx);
        self.save_library(cx);
        self.show_toast(format!("Removed “{title}” from the library"), cx);
    }

    /// Remove books from the library, asking first only if progress or marks would be lost.
    pub(crate) fn request_remove_books(
        &mut self,
        ids: &[String],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if ids.is_empty() {
            return;
        }
        let confirmation = {
            let books: Vec<&Book> = ids.iter().filter_map(|id| self.library.get(id)).collect();
            menu::bulk_remove_confirmation(&books)
        };
        match confirmation {
            Some(confirmation) => {
                let confirm_dialog = ConfirmDialog {
                    title: confirmation.title.into(),
                    message: confirmation.message.into(),
                    confirm_label: confirmation.confirm_label,
                    action: ConfirmAction::RemoveBooks(ids.to_vec()),
                };
                self.open_confirm_alert(confirm_dialog, window, cx);
            }
            None => self.remove_books(ids, cx),
        }
    }

    pub(crate) fn request_remove_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ids = self.selected_ids();
        self.request_remove_books(&ids, window, cx);
    }

    pub(crate) fn mark_books_unread(&mut self, ids: &[String], cx: &mut Context<Self>) {
        if ids.is_empty() {
            return;
        }
        let mut count = 0usize;
        for bid in ids {
            if let Some(book) = self.library.get_mut(bid) {
                book.reset_progress();
                self.progress
                    .set(bid, book.current_page, book.opened, book.last_read);
                count += 1;
            }
        }
        if count == 0 {
            return;
        }
        self.save_progress(cx);
        self.save_library(cx);
        for bid in ids {
            self.selection.remove(bid);
        }
        self.dismiss();
        let msg = if count == 1 {
            "Marked 1 book as unread".to_string()
        } else {
            format!("Marked {count} books as unread")
        };
        self.show_toast(msg, cx);
    }

    pub(crate) fn remove_books(&mut self, ids: &[String], cx: &mut Context<Self>) {
        if self.is_quitting || ids.is_empty() {
            return;
        }
        self.dismiss();
        self.remove_books_domain(ids);
        self.save_progress(cx);
        self.save_library(cx);
        let message = if ids.len() == 1 {
            "Removed 1 book from the library".to_string()
        } else {
            format!("Removed {} books from the library", ids.len())
        };
        self.show_toast(message, cx);
    }

    pub(crate) fn remove_selected(&mut self, cx: &mut Context<Self>) {
        let ids = self.selected_ids();
        self.remove_books(&ids, cx);
    }
}
