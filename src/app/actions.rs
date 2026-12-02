#![forbid(unsafe_code)]

//! Menu, dialog, confirmation, and book action orchestration.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::description_list::{DescriptionItem, DescriptionList};
use gpui_kit::component::dialog::DialogEntrance;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::{WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{App, AppContext, Context, Entity, Focusable, Pixels, SharedString, Window, px};

use yomu::library::Book;
use yomu::menu::{self, BookAction, Entry};

use crate::app::state::Yomu;
use crate::ui::overlays::{ConfirmAction, ConfirmDialog, Overlay, SeriesDialog};

/// Computes a viewport-proportional dialog width clamped to `[min_w, max_w]` and viewport margins.
fn responsive_dialog_width(vp_w: Pixels, ratio: f32, min_w: f32, max_w: f32) -> Pixels {
    (vp_w * ratio)
        .max(px(min_w))
        .min(px(max_w))
        .min((vp_w - px(32.)).max(px(280.)))
}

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
                let file_exists = !self.missing_book_ids.contains(id);
                let book_id_bg = id.to_string();
                let path_bg = book.path.clone();
                let entries = menu::book_menu(book, file_exists);
                cx.spawn(async move |this, cx| {
                    let exists = cx
                        .background_executor()
                        .spawn(async move { path_bg.exists() })
                        .await;
                    let _ = this
                        .update(cx, |this, cx| {
                            if this.is_quitting {
                                return;
                            }
                            let changed = if exists {
                                this.missing_book_ids.remove(&book_id_bg)
                            } else {
                                this.missing_book_ids.insert(book_id_bg)
                            };
                            if changed {
                                cx.notify();
                            }
                        })
                        .ok();
                })
                .detach();
                (entries, Arc::from([id.to_string()]))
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
            .filter(|b| yomu::library::book_belongs_to_group(b, group_key))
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
                        BookAction::Open => IconName::Play,
                        BookAction::StartOver | BookAction::ResetProgress => IconName::RotateCcw,
                        BookAction::MarkRead => IconName::CircleCheck,
                        BookAction::MarkUnread => IconName::CircleX,
                        BookAction::RevealFile => IconName::FolderOpen,
                        BookAction::Details => IconName::BookOpen,
                        BookAction::Properties => IconName::Info,
                        BookAction::SetSeries => IconName::Library,
                        BookAction::Remove | BookAction::RemoveSelected => IconName::Trash,
                        BookAction::ClearSelection => IconName::X,
                    };
                    let action = item.action;
                    let item_id = Arc::clone(item_id);
                    let target_ids = Arc::clone(target_ids);
                    let yomu = yomu.clone();
                    let mut menu_item = PopupMenuItem::new(item.label)
                        .icon(icon)
                        .disabled(!item.enabled);
                    if matches!(action, BookAction::Remove | BookAction::RemoveSelected) {
                        menu_item = menu_item.danger();
                    }
                    menu = menu.item(menu_item.on_click(move |_, window, cx| {
                        yomu.update(cx, |this, cx| {
                            this.run_book_action(action, &item_id, &target_ids, window, cx);
                        });
                    }));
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
            let yomu_cancel = yomu.clone();
            let yomu_save = yomu.clone();
            let dialog_w = responsive_dialog_width(window.viewport_size().width, 0.42, 340., 560.);
            dialog
                .title(title)
                .entrance(DialogEntrance::Fade)
                .close_button(true)
                .centered()
                .w(dialog_w)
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
                        .child(
                            Button::new("series-cancel")
                                .debug_selector(|| "series-cancel".into())
                                .label("Cancel")
                                .on_click(move |_, window, cx| {
                                    yomu_cancel.update(cx, |this, cx| {
                                        this.close_overlay_window(window, cx);
                                    });
                                }),
                        )
                        .child(
                            Button::new("series-save")
                                .debug_selector(|| "series-save".into())
                                .primary()
                                .label("Save")
                                .on_click(move |_, window, cx| {
                                    yomu_save.update(cx, |this, cx| {
                                        this.save_series_dialog(cx);
                                        window.close_dialog(cx);
                                        window.focus(&this.focus_handle, cx);
                                    });
                                }),
                        ),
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
            BookAction::Details => {
                if !id.starts_with("group:") && self.library.get(id).is_some() {
                    self.navigate_to(crate::ui::sidebar::MainView::Details(id.to_string()), cx);
                    self.dismiss();
                }
                return;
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
                    self.mark_books_read(&ids, None, cx);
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
                self.mark_books_read(
                    &[id.to_string()],
                    Some(format!("Marked “{title}” as read")),
                    cx,
                );
            }
            BookAction::MarkUnread | BookAction::ResetProgress => {
                let message = if action == BookAction::ResetProgress {
                    format!("Progress reset for “{title}”")
                } else {
                    format!("Marked “{title}” as unread")
                };
                self.mark_books_unread_with_toast(&[id.to_string()], Some(message), cx);
            }
            BookAction::RevealFile => {
                if let Some(path) = self.library.get(id).map(|book| book.path.clone()) {
                    let book_id = id.to_string();
                    let title = title.clone();
                    cx.spawn(async move |this, cx| {
                        let (exists, path) = cx
                            .background_executor()
                            .spawn(async move { (path.exists(), path) })
                            .await;
                        let _ = this
                            .update(cx, |this, cx| {
                                if this.is_quitting {
                                    return;
                                }
                                if exists {
                                    this.missing_book_ids.remove(&book_id);
                                    cx.reveal_path(&path);
                                } else {
                                    this.missing_book_ids.insert(book_id);
                                    this.show_toast(format!("“{title}” is missing from disk"), cx);
                                }
                            })
                            .ok();
                    })
                    .detach();
                }
            }
            BookAction::Details => {
                self.navigate_to(crate::ui::sidebar::MainView::Details(id.to_string()), cx);
            }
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
        self.overlay = Some(Overlay::Properties);
        cx.notify();

        let yomu = cx.entity().clone();
        let content_rows = rows.clone();
        let modal_focus = cx.focus_handle();
        let initial_focus = std::cell::Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if initial_focus.replace(false) {
                window.focus(&modal_focus, cx);
            }
            let yomu_close = yomu.clone();
            let yomu_cancel = yomu.clone();
            let yomu_key = yomu.clone();
            let dialog_w = responsive_dialog_width(window.viewport_size().width, 0.48, 360., 640.);
            dialog
                .title(title.clone())
                .entrance(DialogEntrance::Fade)
                .close_button(true)
                .centered()
                .w(dialog_w)
                .on_close(move |_, window, cx| {
                    yomu_close.update(cx, |this, cx| {
                        if matches!(this.overlay, Some(Overlay::Properties)) {
                            this.dismiss();
                            window.focus(&this.focus_handle, cx);
                            cx.notify();
                        }
                    });
                })
                .child(
                    gpui_kit::div()
                        .id("properties-modal-body")
                        .track_focus(&modal_focus)
                        .on_key_down(move |event: &gpui_kit::KeyDownEvent, window, cx| {
                            if let Some(token) = Self::key_token_from_event(event)
                                && !matches!(token.as_str(), "tab" | "S-tab" | "C-q")
                            {
                                cx.stop_propagation();
                                yomu_key.update(cx, |this, cx| {
                                    this.on_overlay_key(&token, window, cx);
                                });
                            }
                        })
                        .child(
                            DescriptionList::new()
                                .columns(1)
                                .bordered(false)
                                .label_width(px(100.))
                                .children(content_rows.iter().cloned().map(|(label, value)| {
                                    DescriptionItem::new(label).value(value)
                                })),
                        ),
                )
                .footer(
                    h_flex().justify_end().child(
                        Button::new("properties-close")
                            .debug_selector(|| "properties-close".into())
                            .label("Close")
                            .on_click(move |_, window, cx| {
                                yomu_cancel.update(cx, |this, cx| {
                                    this.close_overlay_window(window, cx);
                                });
                            }),
                    ),
                )
        });
    }

    pub(crate) fn open_help_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_quitting {
            return;
        }
        if matches!(self.overlay, Some(Overlay::Help)) {
            self.close_overlay_window(window, cx);
            return;
        }
        if self.overlay.is_some() {
            return;
        }
        self.overlay = Some(Overlay::Help);
        cx.notify();

        let yomu = cx.entity().clone();
        let colors = self.colors;
        let vim_mode = self.is_vim_enabled();
        let modal_focus = cx.focus_handle();
        let initial_focus = std::cell::Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if initial_focus.replace(false) {
                window.focus(&modal_focus, cx);
            }
            let yomu_close = yomu.clone();
            let yomu_cancel = yomu.clone();
            let yomu_key = yomu.clone();
            let dialog_w = responsive_dialog_width(window.viewport_size().width, 0.54, 400., 760.);
            dialog
                .title("Reader Shortcuts")
                .entrance(DialogEntrance::Fade)
                .close_button(true)
                .centered()
                .w(dialog_w)
                .max_w_full()
                .on_close(move |_, window, cx| {
                    yomu_close.update(cx, |this, cx| {
                        if matches!(this.overlay, Some(Overlay::Help)) {
                            this.dismiss();
                            window.focus(&this.focus_handle, cx);
                            cx.notify();
                        }
                    });
                })
                .child(
                    gpui_kit::div()
                        .id("help-modal-body")
                        .track_focus(&modal_focus)
                        .on_key_down(move |event: &gpui_kit::KeyDownEvent, window, cx| {
                            if let Some(token) = Self::key_token_from_event(event)
                                && !matches!(token.as_str(), "tab" | "S-tab" | "C-q")
                            {
                                cx.stop_propagation();
                                yomu_key.update(cx, |this, cx| {
                                    this.on_overlay_key(&token, window, cx);
                                });
                            }
                        })
                        .child(crate::ui::overlays::help_dialog_content(colors, vim_mode)),
                )
                .footer(
                    h_flex().justify_end().child(
                        Button::new("help-close")
                            .debug_selector(|| "help-close".into())
                            .label("Close")
                            .on_click(move |_, window, cx| {
                                yomu_cancel.update(cx, |this, cx| {
                                    this.close_overlay_window(window, cx);
                                });
                            }),
                    ),
                )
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
                .entrance(DialogEntrance::Fade)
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
    /// Removes books from `Library` (in-memory), purges corresponding progress records
    /// from `ProgressStore`, unselects removed books, prunes empty groups, relocates/clears
    /// stale library focus, and prunes invalid navigation history entries. Callers that
    /// have a `Context<Self>` should also schedule `remove_covers_background` to unlink
    /// cached cover files off the UI thread.
    fn remove_books_domain(&mut self, ids: &[String]) {
        let old_focus_pos = self.focused_library_item.as_ref().and_then(|cur| {
            let (_, items) = self.library_nav_items();
            items.iter().position(|e| &e.focus == cur)
        });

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
        }
        if matches!(
            &self.active_view,
            crate::ui::sidebar::MainView::Details(detail_id)
                if ids.iter().any(|id| id == detail_id)
        ) {
            self.active_section = crate::ui::sidebar::SidebarSection::AllManga;
            self.active_view = crate::ui::sidebar::MainView::AllManga;
        }
        for id in ids {
            if let Some(book) = self.library.get(id) {
                yomu::archive::evict_archive_pool(&book.path);
            }
            self.selection.remove(id);
            self.missing_book_ids.remove(id);
        }
        self.library.remove_batch(ids);
        self.progress.remove_batch(ids.iter().map(String::as_str));
        self.prune_selection();
        self.prune_open_group();
        self.reconcile_focus_after_removal(old_focus_pos);
        self.prune_nav_history();
        self.invalidate_cover_cache_size();
    }

    pub(crate) fn remove_covers_with_coordinator(
        dirs: &yomu::library::DataDirs,
        ids: &[String],
        delete_seq: u64,
        coordinator: &yomu::library::CoverCoordinator,
    ) {
        for id in ids {
            coordinator.run_book_op(id, delete_seq, || {
                dirs.remove_book_covers(id);
            });
        }
    }

    fn remove_covers_background(&self, ids: Vec<String>, cx: &mut Context<Self>) {
        if ids.is_empty() {
            return;
        }
        let delete_seq = self.cover_coordinator.next_seq();
        let dirs = self.dirs.clone();
        let coordinator = std::sync::Arc::clone(&self.cover_coordinator);
        cx.background_executor()
            .spawn(async move {
                Self::remove_covers_with_coordinator(&dirs, &ids, delete_seq, &coordinator);
            })
            .detach();
    }

    fn reconcile_focus_after_removal(&mut self, old_focus_pos: Option<usize>) {
        let Some(cur) = self.focused_library_item.as_ref() else {
            return;
        };
        let (_, post_items) = self.library_nav_items();
        if post_items.iter().any(|e| &e.focus == cur) {
            return;
        }
        self.focused_library_item = if post_items.is_empty() {
            None
        } else {
            old_focus_pos.map(|ix| post_items[ix.min(post_items.len() - 1)].focus.clone())
        };
    }

    fn prune_nav_history(&mut self) {
        let mut kept: Vec<crate::app::state::NavDestination> = Vec::new();
        let mut new_idx = 0usize;
        for (i, dest) in self.nav_history.iter().enumerate() {
            let valid = match dest {
                crate::app::state::NavDestination::Section(_) => true,
                crate::app::state::NavDestination::Details(id) => self.library.get(id).is_some(),
                crate::app::state::NavDestination::Group { key, .. } => self
                    .library
                    .books()
                    .iter()
                    .any(|b| yomu::library::book_belongs_to_group(b, key)),
            };
            if !valid {
                continue;
            }
            if kept.last() != Some(dest) {
                kept.push(dest.clone());
            }
            if i <= self.nav_history_idx {
                new_idx = kept.len().saturating_sub(1);
            }
        }
        if kept.is_empty() {
            kept.push(crate::app::state::NavDestination::Section(
                self.active_section,
            ));
            new_idx = 0;
        }
        self.nav_history = kept;
        self.nav_history_idx = new_idx.min(self.nav_history.len() - 1);
    }

    pub(crate) fn remove_book(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.is_quitting {
            return;
        }
        let Some(title) = self.library.get(id).map(|b| b.title.clone()) else {
            return;
        };
        let id_owned = id.to_string();
        self.remove_books_domain(std::slice::from_ref(&id_owned));
        self.remove_covers_background(vec![id_owned], cx);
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

    pub(crate) fn mark_books_read(
        &mut self,
        ids: &[String],
        toast: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.apply_book_progress_batch(ids, true, toast, "read", cx);
    }

    pub(crate) fn mark_books_unread(&mut self, ids: &[String], cx: &mut Context<Self>) {
        self.mark_books_unread_with_toast(ids, None, cx);
    }

    pub(crate) fn mark_books_unread_with_toast(
        &mut self,
        ids: &[String],
        toast: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.apply_book_progress_batch(ids, false, toast, "unread", cx);
    }

    fn apply_book_progress_batch(
        &mut self,
        ids: &[String],
        mark_read: bool,
        toast: Option<String>,
        verb: &str,
        cx: &mut Context<Self>,
    ) {
        if ids.is_empty() {
            return;
        }
        let mut count = 0usize;
        for bid in ids {
            if let Some(book) = self.library.get_mut(bid) {
                if mark_read {
                    book.mark_read();
                } else {
                    book.reset_progress();
                }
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
        let msg = toast.unwrap_or_else(|| {
            if count == 1 {
                format!("Marked 1 book as {verb}")
            } else {
                format!("Marked {count} books as {verb}")
            }
        });
        self.show_toast(msg, cx);
    }

    pub(crate) fn remove_books(&mut self, ids: &[String], cx: &mut Context<Self>) {
        if self.is_quitting || ids.is_empty() {
            return;
        }
        self.dismiss();
        self.remove_books_domain(ids);
        self.remove_covers_background(ids.to_vec(), cx);
        self.save_progress(cx);
        self.save_library(cx);
        let message = if ids.len() == 1 {
            "Removed 1 book from the library".to_string()
        } else {
            format!("Removed {} books from the library", ids.len())
        };
        self.show_toast(message, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_support::test_dirs;
    use gpui_kit::component::Root;
    use gpui_kit::{AppContext, Modifiers, TestAppContext, VisualTestContext};
    use std::cell::RefCell;
    use std::rc::Rc;
    use yomu::archive::SourceKind;

    fn assert_dialog_footer_close(
        label: &str,
        button_id: &'static str,
        cx: &mut TestAppContext,
        open_dialog: impl FnOnce(&mut Yomu, &mut Window, &mut Context<Yomu>),
    ) {
        let (root, dirs) = test_dirs(label);
        let comic_dir = root.join("comic");
        std::fs::create_dir_all(&comic_dir).unwrap();

        cx.update(|cx| {
            gpui_kit::init(cx);
            cx.bind_keys([gpui_kit::KeyBinding::new(
                "ctrl-,",
                crate::OpenSettings,
                None,
            )]);
        });
        let host: Rc<RefCell<Option<Entity<Yomu>>>> = Rc::new(RefCell::new(None));
        let host_clone = host.clone();
        let (_root_view, cx): (_, &mut VisualTestContext) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| Yomu::with_dirs(dirs, window, cx));
            *host_clone.borrow_mut() = Some(view.clone());
            Root::new(view, window, cx)
        });
        let view = host.borrow().clone().unwrap();

        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                this.library.add(Book {
                    id: "b1".into(),
                    title: "Test Book".into(),
                    series: None,
                    path: comic_dir.clone(),
                    kind: SourceKind::Folder,
                    page_count: 5,
                    current_page: 0,
                    opened: false,
                    added_at: 0,
                    last_read: None,
                    marks: Default::default(),
                    spread_overrides: Default::default(),
                    page_dimensions: Default::default(),
                    metadata: None,
                });
                open_dialog(this, window, cx);
                assert!(
                    this.overlay.is_some(),
                    "overlay must be Some after opening dialog"
                );
            });
        });

        cx.background_executor
            .advance_clock(std::time::Duration::from_millis(300));
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();

        let bounds = cx
            .debug_bounds(button_id)
            .unwrap_or_else(|| panic!("expected footer button `{button_id}` to be painted"));
        cx.simulate_mouse_move(bounds.center(), None, Modifiers::none());
        cx.simulate_click(bounds.center(), Modifiers::none());
        cx.run_until_parked();

        cx.update(|window, cx| {
            view.update(cx, |this, _cx| {
                assert!(
                    this.overlay.is_none(),
                    "clicking `{button_id}` must clear Yomu.overlay"
                );
                assert!(
                    this.focus_handle.is_focused(window),
                    "clicking `{button_id}` must restore focus to Yomu.focus_handle"
                );
            });
        });

        cx.simulate_keystrokes("ctrl-,");
        cx.update(|_window, cx| {
            view.update(cx, |this, _cx| {
                assert!(
                    matches!(this.overlay, Some(Overlay::Settings)),
                    "subsequent keyboard modal shortcut must work after `{button_id}`"
                );
            });
        });
        cx.simulate_keystrokes("escape");
        cx.update(|_window, cx| {
            view.update(cx, |this, _cx| {
                assert!(this.overlay.is_none());
            });
        });

        let _ = std::fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn test_series_cancel_button_clears_overlay_and_restores_focus(cx: &mut TestAppContext) {
        assert_dialog_footer_close("series-cancel", "series-cancel", cx, |this, window, cx| {
            this.open_series_dialog(vec!["b1".into()], window, cx);
        });
    }

    #[gpui_kit::test]
    fn test_series_save_button_clears_overlay_and_restores_focus(cx: &mut TestAppContext) {
        assert_dialog_footer_close("series-save", "series-save", cx, |this, window, cx| {
            this.open_series_dialog(vec!["b1".into()], window, cx);
        });
    }

    #[gpui_kit::test]
    fn test_properties_close_button_clears_overlay_and_restores_focus(cx: &mut TestAppContext) {
        assert_dialog_footer_close(
            "properties-close",
            "properties-close",
            cx,
            |this, window, cx| {
                this.open_properties_dialog("b1", window, cx);
            },
        );
    }

    #[gpui_kit::test]
    fn test_help_close_button_clears_overlay_and_restores_focus(cx: &mut TestAppContext) {
        assert_dialog_footer_close("help-close", "help-close", cx, |this, window, cx| {
            this.open_help_dialog(window, cx);
        });
    }

    #[gpui_kit::test]
    fn test_audit_008_book_action_details_opens_details_view(cx: &mut TestAppContext) {
        let (_root, dirs) = test_dirs("audit-008-details");
        cx.update(gpui_kit::init);
        let host: Rc<RefCell<Option<Entity<Yomu>>>> = Rc::new(RefCell::new(None));
        let host_clone = host.clone();
        let (_root_view, cx): (_, &mut VisualTestContext) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| Yomu::with_dirs(dirs, window, cx));
            *host_clone.borrow_mut() = Some(view.clone());
            Root::new(view, window, cx)
        });
        let view = host.borrow().clone().unwrap();

        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                this.library.add(Book {
                    id: "b1".into(),
                    title: "Test Book".into(),
                    series: None,
                    path: PathBuf::from("/tmp/b1.cbz"),
                    kind: SourceKind::Archive,
                    page_count: 10,
                    current_page: 0,
                    opened: false,
                    added_at: 0,
                    last_read: None,
                    marks: Default::default(),
                    spread_overrides: Default::default(),
                    page_dimensions: Default::default(),
                    metadata: None,
                });
                this.navigate_to(crate::ui::sidebar::MainView::AllManga, cx);
                this.run_book_action(BookAction::Details, "b1", &[], window, cx);
                assert_eq!(
                    this.active_view,
                    crate::ui::sidebar::MainView::Details("b1".into())
                );
            });
        });

        let _ = std::fs::remove_dir_all(&_root);
    }

    #[gpui_kit::test]
    fn test_audit_009_search_focus_click_typing_and_escape_lifecycle(cx: &mut TestAppContext) {
        let (root, dirs) = test_dirs("audit-009-search");
        cx.update(gpui_kit::init);
        let host: Rc<RefCell<Option<Entity<Yomu>>>> = Rc::new(RefCell::new(None));
        let host_clone = host.clone();
        let (_root_view, cx): (_, &mut VisualTestContext) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| Yomu::with_dirs(dirs, window, cx));
            *host_clone.borrow_mut() = Some(view.clone());
            Root::new(view, window, cx)
        });
        let view = host.borrow().clone().unwrap();

        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                this.navigate_to(crate::ui::sidebar::MainView::AllManga, cx);
                this.open_group = Some("series:demo".into());
                window.focus(&this.focus_handle, cx);
            });
        });
        cx.run_until_parked();

        // 1. Ctrl+F focuses search input and allows immediate typing
        cx.simulate_keystrokes("ctrl-f");
        cx.update(|window, cx| {
            view.read_with(cx, |this, cx| {
                assert!(this.search_active);
                let input_focus = this
                    .search_input
                    .as_ref()
                    .unwrap()
                    .read(cx)
                    .focus_handle(cx);
                assert!(input_focus.is_focused(window));
            });
        });
        cx.simulate_keystrokes("n a r u t o");
        cx.run_until_parked();
        cx.update(|_window, cx| {
            view.read_with(cx, |this, _| {
                assert_eq!(this.search_query, "naruto");
            });
        });

        // 2. Escape clears query first, then deactivates search without exiting open_group
        cx.simulate_keystrokes("escape");
        cx.update(|_window, cx| {
            view.read_with(cx, |this, _| {
                assert!(this.search_query.is_empty());
                assert!(this.search_active);
                assert!(this.open_group.is_some());
            });
        });
        cx.simulate_keystrokes("escape");
        cx.update(|window, cx| {
            view.read_with(cx, |this, _| {
                assert!(!this.search_active);
                assert!(this.open_group.is_some());
                assert!(this.focus_handle.is_focused(window));
            });
        });

        // 3. Mouse-clicking search input focuses it, allows typing, does NOT steal focus on 2nd click,
        //    and Escape deactivates search without exiting open_group
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let search_bounds = cx
            .debug_bounds("main-search-input-box")
            .expect("main-search-input-box must be painted");
        cx.simulate_mouse_move(search_bounds.center(), None, Modifiers::none());
        cx.simulate_click(search_bounds.center(), Modifiers::none());
        cx.run_until_parked();
        cx.update(|window, cx| {
            view.read_with(cx, |this, cx| {
                assert!(
                    this.is_search_focused(window, cx),
                    "clicking main-search-input must focus search input"
                );
            });
        });
        cx.simulate_keystrokes("o n e");
        cx.run_until_parked();
        cx.update(|_window, cx| {
            view.read_with(cx, |this, _| {
                assert_eq!(this.search_query, "one");
            });
        });
        // Clicking inside search input a second time must NOT steal focus
        cx.simulate_click(search_bounds.center(), Modifiers::none());
        cx.run_until_parked();
        cx.update(|window, cx| {
            view.read_with(cx, |this, cx| {
                assert!(
                    this.is_search_focused(window, cx),
                    "clicking inside active search input must not steal focus"
                );
            });
        });
        // Escape clears query, then deactivates search without exiting open_group
        cx.simulate_keystrokes("escape escape");
        cx.update(|window, cx| {
            view.read_with(cx, |this, cx| {
                assert!(this.search_query.is_empty());
                assert!(!this.search_active);
                assert!(!this.is_search_focused(window, cx));
                assert!(this.open_group.is_some());
                assert!(this.focus_handle.is_focused(window));
            });
        });

        // 4. Reopening via Ctrl+F after blur restores focus
        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                this.deactivate_search(window, cx);
            });
        });
        cx.simulate_keystrokes("ctrl-f");
        cx.update(|window, cx| {
            view.read_with(cx, |this, cx| {
                assert!(this.search_active);
                let input_focus = this
                    .search_input
                    .as_ref()
                    .unwrap()
                    .read(cx)
                    .focus_handle(cx);
                assert!(input_focus.is_focused(window));
            });
        });

        let _ = std::fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn test_audit_010_modal_dialog_layer_shortcuts_tab_and_focus_restoration(
        cx: &mut TestAppContext,
    ) {
        let (root, dirs) = test_dirs("audit-010-modal-keys");
        cx.update(|cx| {
            gpui_kit::init(cx);
            cx.bind_keys([gpui_kit::KeyBinding::new(
                "ctrl-,",
                crate::OpenSettings,
                None,
            )]);
        });
        let host: Rc<RefCell<Option<Entity<Yomu>>>> = Rc::new(RefCell::new(None));
        let host_clone = host.clone();
        let (_root_view, cx): (_, &mut VisualTestContext) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| Yomu::with_dirs(dirs, window, cx));
            *host_clone.borrow_mut() = Some(view.clone());
            Root::new(view, window, cx)
        });
        let view = host.borrow().clone().unwrap();

        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                this.navigate_to(crate::ui::sidebar::MainView::AllManga, cx);
                window.focus(&this.focus_handle, cx);
            });
        });
        cx.run_until_parked();

        // Open Settings via Ctrl+, -> focus moves inside dialog-layer (not Yomu.focus_handle)
        cx.simulate_keystrokes("ctrl-,");
        cx.run_until_parked();
        cx.update(|window, cx| {
            view.read_with(cx, |this, _| {
                assert!(matches!(this.overlay, Some(Overlay::Settings)));
                assert!(
                    !this.focus_handle.is_focused(window),
                    "Settings focus must live inside dialog-layer for Tab traversal"
                );
            });
        });

        // Pressing Tab keeps focus inside dialog-layer, and modal shortcuts (1..7, q) still work
        cx.simulate_keystrokes("tab");
        cx.simulate_keystrokes("7");
        cx.update(|_window, cx| {
            view.read_with(cx, |this, _| {
                assert_eq!(this.settings_tab, crate::ui::overlays::SettingsTab::About);
            });
        });

        // Underlying library shortcuts (e.g. '/') must NOT activate search while Settings is open
        cx.simulate_keystrokes("/");
        cx.update(|_window, cx| {
            view.read_with(cx, |this, _| {
                assert!(!this.search_active);
            });
        });

        // Pressing 'q' closes Settings and restores focus to Yomu.focus_handle
        cx.simulate_keystrokes("q");
        cx.run_until_parked();
        cx.update(|window, cx| {
            view.read_with(cx, |this, _| {
                assert!(this.overlay.is_none());
                assert!(this.focus_handle.is_focused(window));
            });
        });

        let _ = std::fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn test_audit_016_remove_books_cleans_state_persists_and_deletes_covers_async(
        cx: &mut TestAppContext,
    ) {
        let (root, dirs) = test_dirs("audit-016-remove-books");
        let comic_dir = root.join("comic");
        std::fs::create_dir_all(&comic_dir).unwrap();

        cx.update(|cx| {
            gpui_kit::init(cx);
        });
        let host: Rc<RefCell<Option<Entity<Yomu>>>> = Rc::new(RefCell::new(None));
        let host_clone = host.clone();
        let dirs_clone = dirs.clone();
        let (_root_view, cx): (_, &mut VisualTestContext) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| Yomu::with_dirs(dirs_clone, window, cx));
            *host_clone.borrow_mut() = Some(view.clone());
            Root::new(view, window, cx)
        });
        let view = host.borrow().clone().unwrap();

        // Pre-populate sized and legacy cover files for b1, b2, and b3.
        for id in ["b1", "b2", "b3"] {
            for size in yomu::library::ThumbnailSize::ALL {
                let p = dirs.cover_for_size(id, size);
                std::fs::create_dir_all(p.parent().unwrap()).unwrap();
                std::fs::write(&p, b"cover").unwrap();
            }
            let legacy = dirs.cover(id);
            std::fs::create_dir_all(legacy.parent().unwrap()).unwrap();
            std::fs::write(&legacy, b"legacy").unwrap();
        }

        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                for id in ["b1", "b2", "b3"] {
                    this.library.add(Book {
                        id: id.into(),
                        title: format!("Book {id}"),
                        series: None,
                        path: comic_dir.clone(),
                        kind: SourceKind::Folder,
                        page_count: 5,
                        current_page: 2,
                        opened: true,
                        added_at: 0,
                        last_read: Some(100),
                        marks: Default::default(),
                        spread_overrides: Default::default(),
                        page_dimensions: Default::default(),
                        metadata: None,
                    });
                    this.progress.set(id, 2, true, Some(100));
                }
                this.missing_book_ids.insert("b2".into());
                this.open_book("b1", window, cx);
                assert!(this.reader.is_some());
                this.selection.select_many(["b1", "b2", "b3"]);

                this.remove_books(&["b1".into(), "b2".into()], cx);

                assert!(this.reader.is_none());
                assert!(this.library.get("b1").is_none());
                assert!(this.library.get("b2").is_none());
                assert!(this.library.get("b3").is_some());
                assert!(this.progress.get("b1").is_none());
                assert!(this.progress.get("b2").is_none());
                assert!(this.progress.get("b3").is_some());
                assert!(!this.selection.contains("b1"));
                assert!(!this.selection.contains("b2"));
                assert!(this.selection.contains("b3"));
                assert!(!this.missing_book_ids.contains("b2"));
            });
        });

        cx.background_executor
            .advance_clock(std::time::Duration::from_millis(600));
        cx.run_until_parked();

        // Cover files for removed books are deleted asynchronously; b3's covers remain.
        for id in ["b1", "b2"] {
            for size in yomu::library::ThumbnailSize::ALL {
                assert!(!dirs.cover_for_size(id, size).exists());
            }
            assert!(!dirs.cover(id).exists());
        }
        for size in yomu::library::ThumbnailSize::ALL {
            assert!(dirs.cover_for_size("b3", size).exists());
        }
        assert!(dirs.cover("b3").exists());

        // Persisted library.json and progress.json reflect the removal on reload.
        let reloaded_lib = yomu::library::Library::load(&dirs).unwrap();
        assert!(reloaded_lib.get("b1").is_none());
        assert!(reloaded_lib.get("b2").is_none());
        assert!(reloaded_lib.get("b3").is_some());
        let reloaded_prog = yomu::progress::ProgressStore::load(&dirs).unwrap();
        assert!(reloaded_prog.get("b1").is_none());
        assert!(reloaded_prog.get("b2").is_none());
        assert!(reloaded_prog.get("b3").is_some());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn test_audit_016_large_batch_removal_consistency(cx: &mut TestAppContext) {
        let (root, dirs) = test_dirs("audit-016-large-batch");
        let comic_dir = root.join("comic");
        std::fs::create_dir_all(&comic_dir).unwrap();

        cx.update(|cx| {
            gpui_kit::init(cx);
        });
        let host: Rc<RefCell<Option<Entity<Yomu>>>> = Rc::new(RefCell::new(None));
        let host_clone = host.clone();
        let (_root_view, cx): (_, &mut VisualTestContext) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| Yomu::with_dirs(dirs, window, cx));
            *host_clone.borrow_mut() = Some(view.clone());
            Root::new(view, window, cx)
        });
        let view = host.borrow().clone().unwrap();

        cx.update(|_window, cx| {
            view.update(cx, |this, cx| {
                for i in 0..1000 {
                    let id = format!("book-{i:04}");
                    this.library.add(Book {
                        id: id.clone(),
                        title: format!("Book {i}"),
                        series: None,
                        path: comic_dir.clone(),
                        kind: SourceKind::Folder,
                        page_count: 5,
                        current_page: 1,
                        opened: true,
                        added_at: 0,
                        last_read: Some(10),
                        marks: Default::default(),
                        spread_overrides: Default::default(),
                        page_dimensions: Default::default(),
                        metadata: None,
                    });
                    this.progress.set(&id, 1, true, Some(10));
                }

                let to_remove: Vec<String> =
                    (0..500).map(|i| format!("book-{:04}", i * 2)).collect();
                this.remove_books(&to_remove, cx);

                assert_eq!(this.library.books().len(), 500);
                for i in 0..1000 {
                    let id = format!("book-{i:04}");
                    if i % 2 == 0 {
                        assert!(this.library.get(&id).is_none());
                        assert!(this.progress.get(&id).is_none());
                    } else {
                        assert_eq!(
                            this.library.get(&id).map(|b| b.id.as_str()),
                            Some(id.as_str())
                        );
                        assert!(this.progress.get(&id).is_some());
                    }
                }
            });
        });
        cx.run_until_parked();

        let _ = std::fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn test_audit_026_stale_cover_deletion_does_not_delete_reimported_cover(
        cx: &mut TestAppContext,
    ) {
        let (root, dirs) = test_dirs("audit-026-cover-race");
        let comic_dir = root.join("comic");
        std::fs::create_dir_all(&comic_dir).unwrap();
        let img = image::RgbaImage::from_pixel(8, 8, image::Rgba([20, 140, 220, 255]));
        img.save(comic_dir.join("001.png")).unwrap();

        cx.update(|cx| {
            gpui_kit::init(cx);
        });
        let host: Rc<RefCell<Option<Entity<Yomu>>>> = Rc::new(RefCell::new(None));
        let host_slot = host.clone();
        let d = dirs.clone();
        let _window = cx.add_window(|window, cx| {
            let entity = cx.new(|cx| Yomu::with_dirs(d, window, cx));
            *host_slot.borrow_mut() = Some(entity.clone());
            gpui_kit::component::Root::new(entity, window, cx)
        });
        let view = host.borrow().clone().unwrap();

        // Seed initial covers for b1 and b2.
        let seed = yomu::library::import_paths_with_progress_cancellable(
            std::slice::from_ref(&comic_dir),
            &dirs,
            &std::collections::HashSet::new(),
            None,
            |_| {},
        );
        let b1_id = seed.added[0].id.clone();
        for size in yomu::library::ThumbnailSize::ALL {
            let p = dirs.cover_for_size("b2", size);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, b"old-cover").unwrap();
        }

        let coordinator =
            view.read_with(cx, |this, _| std::sync::Arc::clone(&this.cover_coordinator));

        // Step 1: Remove b1 and b2 -> delete_seq = 1.
        let delete_seq = coordinator.next_seq();

        // Step 2 & 3: Before background deletion runs, re-import b1 (import_seq = 2) using the
        // real coordinated import pipeline.
        let import_seq = coordinator.next_seq();
        let report = yomu::library::import_paths_with_progress_cancellable_coordinated(
            std::slice::from_ref(&comic_dir),
            &dirs,
            &std::collections::HashSet::new(),
            None,
            Some((&coordinator, import_seq)),
            |_| {},
        );
        assert_eq!(report.added.len(), 1);

        // Step 4: Stale deletion task (delete_seq = 1) runs.
        Yomu::remove_covers_with_coordinator(
            &dirs,
            &[b1_id.clone(), "b2".into()],
            delete_seq,
            &coordinator,
        );

        for size in yomu::library::ThumbnailSize::ALL {
            assert!(
                dirs.cover_for_size(&b1_id, size).exists(),
                "re-imported cover size {size:?} must survive stale deletion"
            );
            assert!(
                !dirs.cover_for_size("b2", size).exists(),
                "deleted book cover size {size:?} must be removed"
            );
        }

        // Step 5: Clear-all (global clear barrier) blocks an older pending import from recreating covers.
        let stale_import_seq = coordinator.next_seq();
        view.update(cx, |this, cx| {
            this.clear_all_data(cx);
        });
        cx.run_until_parked();
        let stale_report = yomu::library::import_paths_with_progress_cancellable_coordinated(
            std::slice::from_ref(&comic_dir),
            &dirs,
            &std::collections::HashSet::new(),
            None,
            Some((&coordinator, stale_import_seq)),
            |_| {},
        );
        assert!(
            stale_report.added.is_empty(),
            "stale pre-clear import must be blocked by global_clear_seq"
        );
        for size in yomu::library::ThumbnailSize::ALL {
            assert!(!dirs.cover_for_size(&b1_id, size).exists());
        }

        let _ = std::fs::remove_dir_all(&root);
    }
}
