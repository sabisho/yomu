#![forbid(unsafe_code)]

//! Keyboard shortcuts, Vim motions, and action dispatch.

use gpui_kit::component::WindowExt as _;
use gpui_kit::{Context, KeyDownEvent, Window};

use yomu::layout::{self, Arrive, FitMode, Viewport};
use yomu::vim::{self, Action, Amount, Dir};

use crate::app::state::Yomu;
use crate::ui::overlays::{Overlay, SettingsTab};
use crate::ui::reader::viewport_of;
use crate::ui::theme::BUILT_IN_THEMES;

impl Yomu {
    pub(crate) fn on_overlay_key(
        &mut self,
        token: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_quitting {
            return;
        }
        if self.narrow_window && self.narrow_sidebar_open && token == "escape" {
            self.narrow_sidebar_open = false;
            cx.notify();
            return;
        }
        match self.overlay.as_mut() {
            Some(Overlay::Confirm(_)) => match token {
                "enter" | "y" => {
                    let is_force_quit = matches!(
                        &self.overlay,
                        Some(Overlay::Confirm(dialog))
                            if matches!(dialog.action, crate::ui::overlays::ConfirmAction::ForceQuit)
                    );
                    if !is_force_quit {
                        window.close_dialog(cx);
                    }
                    self.confirm_accept(window, cx);
                }
                "escape" | "n" | "q" => self.close_overlay_window(window, cx),
                _ => {}
            },
            Some(Overlay::Properties) => {
                if matches!(token, "escape" | "enter" | "space" | "q") {
                    self.close_overlay_window(window, cx);
                }
            }
            Some(Overlay::Settings) => match token {
                "escape" | "q" | "C-," => self.close_overlay_window(window, cx),
                "up" | "k" => {
                    let idx = self.settings_tab.to_index();
                    let next = if idx == 0 {
                        crate::ui::overlays::SettingsTab::COUNT - 1
                    } else {
                        idx - 1
                    };
                    self.settings_tab = crate::ui::overlays::SettingsTab::from_index(next);
                    cx.notify();
                }
                "down" | "j" => {
                    let next = (self.settings_tab.to_index() + 1)
                        % crate::ui::overlays::SettingsTab::COUNT;
                    self.settings_tab = crate::ui::overlays::SettingsTab::from_index(next);
                    cx.notify();
                }
                "1" | "2" | "3" | "4" | "5" | "6" | "7" => {
                    if let Ok(n) = token.parse::<usize>() {
                        self.settings_tab = crate::ui::overlays::SettingsTab::from_index(n - 1);
                        cx.notify();
                    }
                }
                _ => {}
            },
            Some(Overlay::Help) => {
                if matches!(token, "escape" | "?" | "q") {
                    self.close_overlay_window(window, cx);
                }
            }
            Some(Overlay::Series(_)) | None => {}
        }
    }

    pub(crate) fn on_library_key(
        &mut self,
        token: &str,
        _key_char: Option<&str>,
        _control: bool,
        _alt: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_quitting {
            return;
        }
        if self.narrow_window && self.narrow_sidebar_open && token == "escape" {
            self.narrow_sidebar_open = false;
            cx.notify();
            return;
        }
        let is_library_view = matches!(self.active_view, crate::ui::sidebar::MainView::AllManga);
        if !is_library_view {
            if self.search_active {
                self.search_active = false;
                cx.notify();
            }
            match token {
                "escape" => {
                    if !self.selection.is_empty() {
                        self.selection.clear();
                        cx.notify();
                    } else if matches!(self.active_view, crate::ui::sidebar::MainView::Details(_)) {
                        self.navigate_back(cx);
                    }
                }
                "backspace" => {
                    if matches!(self.active_view, crate::ui::sidebar::MainView::Details(_)) {
                        self.navigate_back(cx);
                    }
                }
                "delete" if !self.selection.is_empty() => {
                    self.request_remove_selected(window, cx);
                }
                _ => {}
            }
            return;
        }
        let search_focused = self.search_active || self.is_search_focused(window, cx);
        if matches!(token, "C-f" | "C-k") || (!search_focused && matches!(token, "/" | "slash")) {
            self.activate_search(window, cx);
            return;
        }
        if search_focused {
            self.search_active = true;
            match token {
                "escape" => {
                    if self.search_query.is_empty() {
                        self.deactivate_search(window, cx);
                    } else {
                        self.search_query.clear();
                        if let Some(input) = &self.search_input {
                            input.update(cx, |state, cx| {
                                state.set_value("", window, cx);
                            });
                        }
                        cx.notify();
                    }
                }
                "enter" => {
                    self.deactivate_search(window, cx);
                }
                _ => {}
            }
            return;
        }
        let vim_enabled = self.is_vim_enabled();
        match token {
            "C-a" => {
                let order = self.current_view_order_shared();
                self.selection.select_all(&order);
                cx.notify();
            }
            "up" => self.move_library_focus(0, -1, cx),
            "down" => self.move_library_focus(0, 1, cx),
            "left" => self.move_library_focus(-1, 0, cx),
            "right" => self.move_library_focus(1, 0, cx),
            "k" if vim_enabled => self.move_library_focus(0, -1, cx),
            "j" if vim_enabled => self.move_library_focus(0, 1, cx),
            "h" if vim_enabled => self.move_library_focus(-1, 0, cx),
            "l" if vim_enabled => self.move_library_focus(1, 0, cx),
            "home" => self.focus_library_edge(false, cx),
            "end" => self.focus_library_edge(true, cx),
            "enter" => self.activate_focused_library_item(window, cx),
            "x" => self.toggle_focused_library_selection(cx),
            "escape" | "backspace" => {
                if !self.selection.is_empty() {
                    self.selection.clear();
                    cx.notify();
                } else if self.focused_library_item.is_some() {
                    self.focused_library_item = None;
                    cx.notify();
                } else if self.open_group.is_some() {
                    self.exit_group(cx);
                }
            }
            "delete" => self.request_remove_selected(window, cx),
            _ => {}
        }
    }

    pub(crate) fn key_token_from_event(event: &KeyDownEvent) -> Option<String> {
        let keystroke = &event.keystroke;
        let mods = &keystroke.modifiers;
        if mods.platform && !cfg!(target_os = "macos") {
            return None;
        }
        let primary_ctrl = mods.control || (cfg!(target_os = "macos") && mods.platform);
        Some(vim::key_token(
            &keystroke.key,
            keystroke.key_char.as_deref(),
            primary_ctrl,
            mods.alt,
            mods.shift,
        ))
    }

    pub(crate) fn on_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_quitting {
            return;
        }
        let Some(token) = Self::key_token_from_event(event) else {
            return;
        };
        let keystroke = &event.keystroke;
        let mods = &keystroke.modifiers;

        // An open menu or dialog gets every key; nothing leaks through.
        if self.overlay.is_some() {
            if token != "C-q" {
                cx.stop_propagation();
            }
            if matches!(self.overlay, Some(Overlay::Series(_))) {
                if token == "escape" {
                    self.close_overlay_window(window, cx);
                }
                return;
            }
            self.on_overlay_key(&token, window, cx);
            return;
        }

        let vim_enabled = self.is_vim_enabled();
        let Some(reader) = self.reader.as_mut() else {
            if self.narrow_window && self.narrow_sidebar_open && token == "escape" {
                self.narrow_sidebar_open = false;
                cx.notify();
                return;
            }
            self.on_library_key(
                &token,
                keystroke.key_char.as_deref(),
                mods.control,
                mods.alt,
                window,
                cx,
            );
            return;
        };

        match token.as_str() {
            "]" => {
                self.step_volume(true, window, cx);
                return;
            }
            "[" => {
                self.step_volume(false, window, cx);
                return;
            }
            _ => {}
        }

        let vp = viewport_of(window);
        if vim_enabled {
            let prev_status = reader.vim.status();
            let actions = reader.vim.feed(&token);
            let status_changed = reader.vim.status() != prev_status;
            if !actions.is_empty() || status_changed {
                cx.notify();
            }
            for action in actions {
                self.apply(action, vp, window, cx);
            }
        } else {
            let center = (vp.width / 2.0, vp.height / 2.0);
            let anchor = self.cursor_pos.unwrap_or(center);
            match token.as_str() {
                "escape" => {
                    self.close_book(window, cx);
                }
                "?" => {
                    self.open_help_dialog(window, cx);
                }
                "space" => {
                    self.scroll(Dir::Down, Amount::Page, 1, vp, cx);
                }
                "S-space" => {
                    self.scroll(Dir::Up, Amount::Page, 1, vp, cx);
                }
                "right" => {
                    self.scroll(Dir::Right, Amount::Line, 1, vp, cx);
                }
                "left" => {
                    self.scroll(Dir::Left, Amount::Line, 1, vp, cx);
                }
                "d" => {
                    let next = self
                        .reader
                        .as_ref()
                        .map(|r| r.page_layout.toggle())
                        .unwrap_or_else(|| self.library.settings().page_layout.toggle());
                    self.set_page_layout(next, cx);
                }
                "s" => {
                    if let Some(reader) = self.reader.as_ref() {
                        let next = reader.current_spread_override().next();
                        self.set_page_spread_override(next, cx);
                    }
                }
                "down" => {
                    self.scroll(Dir::Down, Amount::Line, 1, vp, cx);
                }
                "up" => {
                    self.scroll(Dir::Up, Amount::Line, 1, vp, cx);
                }
                "pagedown" => {
                    self.scroll(Dir::Down, Amount::Page, 1, vp, cx);
                }
                "pageup" => {
                    self.scroll(Dir::Up, Amount::Page, 1, vp, cx);
                }
                "home" => {
                    self.jump_to(0, cx);
                }
                "end" => {
                    self.jump_to(usize::MAX, cx);
                }
                "+" | "=" | "C-=" | "C-+" | "C-S-=" => {
                    self.zoom_by(layout::ZOOM_STEP, anchor, vp, cx);
                }
                "-" | "C--" => {
                    self.zoom_by(layout::ZOOM_STEP.recip(), anchor, vp, cx);
                }
                "0" | "C-0" => {
                    self.zoom_to(1.0, anchor, vp, cx);
                }
                "v" => {
                    let next = !self.library.settings().continuous;
                    self.set_continuous(Some(next), cx);
                }
                "w" => {
                    let next = !self.library.settings().webcomics;
                    self.set_webcomics(Some(next), cx);
                }
                "tab" => {
                    let next = self
                        .reader
                        .as_ref()
                        .map(|r| r.fit.next())
                        .unwrap_or(FitMode::Page);
                    self.set_fit(next, cx);
                }
                "f" => {
                    window.toggle_fullscreen();
                }
                "i" => {
                    reader.show_info = !reader.show_info;
                    cx.notify();
                }
                _ => {}
            }
        }
    }

    pub(crate) fn apply(
        &mut self,
        action: Action,
        vp: Viewport,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_quitting && !matches!(action, Action::QuitApp) {
            return;
        }
        let center = (vp.width / 2.0, vp.height / 2.0);
        let anchor = self.cursor_pos.unwrap_or(center);
        match action {
            Action::Scroll { dir, amount, count } => self.scroll(dir, amount, count, vp, cx),
            Action::NextPage(n) => self.turn_by(true, n, Arrive::Start, cx),
            Action::PrevPage(n) => self.turn_by(false, n, Arrive::Start, cx),
            Action::GotoPage(n) => self.jump_to(n.saturating_sub(1), cx),
            Action::FirstPage => self.jump_to(0, cx),
            Action::LastPage => self.jump_to(usize::MAX, cx),
            Action::ZoomIn(n) => {
                self.zoom_by(layout::ZOOM_STEP.powi(n.min(64) as i32), anchor, vp, cx)
            }
            Action::ZoomOut(n) => {
                self.zoom_by(layout::ZOOM_STEP.powi(-(n.min(64) as i32)), anchor, vp, cx)
            }
            Action::ZoomReset => self.zoom_to(1.0, anchor, vp, cx),
            Action::ZoomSet(zoom) => self.zoom_to(zoom, anchor, vp, cx),
            Action::Fit(mode) => self.set_fit(mode, cx),
            Action::CycleFit => {
                if let Some(next) = self.reader.as_ref().map(|r| r.fit.next()) {
                    self.set_fit(next, cx);
                } else {
                    let next = self.library.settings().fit.next();
                    self.set_fit(next, cx);
                }
            }
            Action::ScrollTop => self.scroll_vertical_to(0.0, vp, cx),
            Action::ScrollCenter => self.scroll_vertical_to(0.5, vp, cx),
            Action::ScrollBottom => self.scroll_vertical_to(1.0, vp, cx),
            Action::SetMark(key) => {
                let Some((id, page)) = self.reader.as_ref().map(|r| (r.book_id.clone(), r.page))
                else {
                    return;
                };
                if let Some(book) = self.library.get_mut(&id) {
                    book.marks.insert(key.to_string(), page);
                }
                self.save_library(cx);
                self.show_hud(format!("Mark {key} set on page {}", page + 1), cx);
            }
            Action::JumpMark(key) => {
                let Some(id) = self.reader.as_ref().map(|r| r.book_id.clone()) else {
                    return;
                };
                let target = self
                    .library
                    .get(&id)
                    .and_then(|book| book.marks.get(&key.to_string()).copied());
                match target {
                    Some(page) => self.jump_to(page, cx),
                    None => self.show_hud(format!("No mark {key}"), cx),
                }
            }
            Action::JumpBack => {
                let Some(reader) = self.reader.as_mut() else {
                    return;
                };
                match reader.back_page {
                    Some(previous) => {
                        reader.back_page = Some(reader.page);
                        self.goto_page(previous, Arrive::Start, cx);
                    }
                    None => self.show_hud("No previous position", cx),
                }
            }
            Action::SetContinuous(value) => self.set_continuous(value, cx),
            Action::SetWebcomics(value) => self.set_webcomics(value, cx),
            Action::SetRememberZoom(value) => self.set_remember_zoom(value, cx),
            Action::SetDoublePage(value) => {
                let next = match value {
                    Some(true) => yomu::layout::PageLayout::Double,
                    Some(false) => yomu::layout::PageLayout::Single,
                    None => {
                        let cur = self
                            .reader
                            .as_ref()
                            .map(|r| r.page_layout)
                            .unwrap_or_else(|| self.library.settings().page_layout);
                        cur.toggle()
                    }
                };
                self.set_page_layout(next, cx);
            }
            Action::CycleSpreadOverride => {
                if let Some(reader) = self.reader.as_ref() {
                    let next = reader.current_spread_override().next();
                    self.set_page_spread_override(next, cx);
                }
            }
            Action::ToggleInfo => {
                if let Some(reader) = self.reader.as_mut() {
                    reader.show_info = !reader.show_info;
                    cx.notify();
                }
            }
            Action::ToggleHelp => {
                if self.reader.is_some() {
                    self.open_help_dialog(window, cx);
                } else {
                    self.settings_tab = SettingsTab::Shortcuts;
                    self.open_settings_window(window, cx);
                }
            }
            Action::ToggleFullscreen => window.toggle_fullscreen(),
            Action::OpenSettings => self.open_settings_window(window, cx),
            Action::CloseBook => {
                if self.reader.is_some() {
                    self.close_book(window, cx);
                } else if self.open_group.is_some() {
                    self.exit_group(cx);
                } else if !self.selection.is_empty() {
                    self.selection.clear();
                    cx.notify();
                }
            }
            Action::QuitApp => {
                self.request_quit(cx);
            }
            Action::SetTheme(name) => {
                let name = name.trim();
                if name.is_empty() {
                    self.cycle_theme(1, cx);
                    self.show_toast(format!("Theme: {}", self.library.settings().theme_name), cx);
                } else {
                    let mut matched = self
                        .custom_themes
                        .keys()
                        .find(|k| k.eq_ignore_ascii_case(name))
                        .cloned();
                    if matched.is_none() {
                        matched = BUILT_IN_THEMES
                            .keys()
                            .find(|k| k.eq_ignore_ascii_case(name))
                            .cloned();
                    }
                    if matched.is_none() {
                        let lower = name.to_lowercase();
                        matched = self
                            .custom_themes
                            .keys()
                            .find(|k| k.to_lowercase().contains(&lower))
                            .or_else(|| {
                                BUILT_IN_THEMES
                                    .keys()
                                    .find(|k| k.to_lowercase().contains(&lower))
                            })
                            .cloned();
                    }
                    if let Some(theme_name) = matched {
                        self.apply_theme(&theme_name, cx);
                        self.show_toast(format!("Theme: {theme_name}"), cx);
                    } else {
                        self.show_toast(format!("Theme “{name}” is unavailable"), cx);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_support::test_dirs;
    use gpui_kit::TestAppContext;
    use std::sync::Arc;
    use yomu::archive::SourceKind;
    use yomu::library::Book;

    #[gpui_kit::test]
    fn test_search_shortcut_scoped_to_library_view_only(cx: &mut TestAppContext) {
        let (root, dirs) = test_dirs("search-scope");
        cx.update(|cx| {
            gpui_kit::init(cx);
        });
        let (view, cx) = cx.add_window_view(|window, cx| Yomu::with_dirs(dirs, window, cx));

        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                for view_mode in [
                    crate::ui::sidebar::MainView::ContinueReading,
                    crate::ui::sidebar::MainView::Details("dummy".into()),
                ] {
                    this.active_view = view_mode.clone();
                    this.on_library_key("C-f", None, true, false, window, cx);
                    assert!(
                        !this.search_active,
                        "C-f must not activate search in {view_mode:?}"
                    );
                    this.on_library_key("/", Some("/"), false, false, window, cx);
                    assert!(
                        !this.search_active,
                        "/ must not activate search in {view_mode:?}"
                    );
                }

                this.active_view = crate::ui::sidebar::MainView::AllManga;
                this.on_library_key("C-f", None, true, false, window, cx);
                assert!(this.search_active, "C-f must activate search in AllManga");
            });
        });

        let _ = std::fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn test_settings_enter_does_not_close_and_escape_closes(cx: &mut TestAppContext) {
        use gpui_kit::AppContext;
        use gpui_kit::component::Root;
        use std::cell::RefCell;
        use std::rc::Rc;

        let (root, dirs) = test_dirs("settings-enter");
        cx.update(|cx| {
            gpui_kit::init(cx);
        });
        let host: Rc<RefCell<Option<gpui_kit::Entity<Yomu>>>> = Rc::new(RefCell::new(None));
        let host_clone = host.clone();
        let (_root_view, cx) = cx.add_window_view(move |window, cx| {
            let view = cx.new(|cx| Yomu::with_dirs(dirs, window, cx));
            *host_clone.borrow_mut() = Some(view.clone());
            Root::new(view, window, cx)
        });
        let view = host.borrow().clone().unwrap();

        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                this.overlay = Some(Overlay::Settings);
                this.on_overlay_key("enter", window, cx);
                assert!(
                    matches!(this.overlay, Some(Overlay::Settings)),
                    "Enter must not close Settings overlay"
                );
                this.on_overlay_key("escape", window, cx);
                assert!(this.overlay.is_none(), "Escape must close Settings overlay");
            });
        });

        let _ = std::fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn test_reader_help_overlay_blocks_underlying_reader_actions(cx: &mut TestAppContext) {
        use gpui_kit::AppContext;
        use gpui_kit::component::Root;
        use std::cell::RefCell;
        use std::rc::Rc;

        let (root, dirs) = test_dirs("help-modal");
        let comic_dir = root.join("comic");
        std::fs::create_dir_all(&comic_dir).unwrap();
        cx.update(|cx| {
            gpui_kit::init(cx);
        });
        let host: Rc<RefCell<Option<gpui_kit::Entity<Yomu>>>> = Rc::new(RefCell::new(None));
        let host_clone = host.clone();
        let (_root_view, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| Yomu::with_dirs(dirs, window, cx));
            *host_clone.borrow_mut() = Some(view.clone());
            Root::new(view, window, cx)
        });
        let view = host.borrow().clone().unwrap();

        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                let book = Book {
                    id: "h1".into(),
                    title: "Help Test".into(),
                    series: None,
                    path: comic_dir.clone(),
                    kind: SourceKind::Folder,
                    page_count: 5,
                    current_page: 1,
                    opened: true,
                    added_at: 0,
                    last_read: None,
                    marks: Default::default(),
                    spread_overrides: Default::default(),
                    page_dimensions: Default::default(),
                    metadata: None,
                };
                let mut reader = crate::ui::reader::Reader::new(&book, this.library.settings());
                reader.pages = Some(Arc::new((0..5).map(|i| format!("{i}.png")).collect()));
                reader.orig_sizes = vec![Some((800, 1200)); 5];
                let orig_layout = reader.page_layout;
                let orig_zoom = reader.zoom;
                let orig_page = reader.page;
                this.reader = Some(reader);
                this.open_help_dialog(window, cx);

                // While help is open, reader keys must not leak through.
                for key in ["space", "right", "d", "+"] {
                    let ev = gpui_kit::KeyDownEvent {
                        keystroke: gpui_kit::Keystroke::parse(key).unwrap(),
                        is_held: false,
                        prefer_character_input: false,
                    };
                    this.on_key(&ev, window, cx);
                }
                let r = this.reader.as_ref().unwrap();
                assert!(matches!(this.overlay, Some(Overlay::Help)));
                assert_eq!(r.page, orig_page);
                assert_eq!(r.page_layout, orig_layout);
                assert!((r.zoom - orig_zoom).abs() < f32::EPSILON);

                // Dismissing with '?' restores normal reader key handling.
                let q_ev = gpui_kit::KeyDownEvent {
                    keystroke: gpui_kit::Keystroke::parse("?").unwrap(),
                    is_held: false,
                    prefer_character_input: false,
                };
                this.on_key(&q_ev, window, cx);
                assert!(this.overlay.is_none());

                let d_ev = gpui_kit::KeyDownEvent {
                    keystroke: gpui_kit::Keystroke::parse("d").unwrap(),
                    is_held: false,
                    prefer_character_input: false,
                };
                this.on_key(&d_ev, window, cx);
                assert_ne!(this.reader.as_ref().unwrap().page_layout, orig_layout);
            });
        });

        let _ = std::fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn test_non_vim_keyboard_consistency_and_zoomed_arrow_panning(cx: &mut TestAppContext) {
        let (root, dirs) = test_dirs("non-vim-keys");
        let comic_dir = root.join("comic");
        std::fs::create_dir_all(&comic_dir).unwrap();

        cx.update(|cx| {
            gpui_kit::init(cx);
        });
        let (view, cx) = cx.add_window_view(|window, cx| Yomu::with_dirs(dirs, window, cx));

        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                this.library.settings_mut().vim_mode = false;
                let book = Book {
                    id: "k1".into(),
                    title: "Key Test".into(),
                    series: None,
                    path: comic_dir.clone(),
                    kind: SourceKind::Folder,
                    page_count: 5,
                    current_page: 1,
                    opened: true,
                    added_at: 0,
                    last_read: None,
                    marks: Default::default(),
                    spread_overrides: Default::default(),
                    page_dimensions: Default::default(),
                    metadata: None,
                };
                let mut reader = crate::ui::reader::Reader::new(&book, this.library.settings());
                reader.pages = Some(Arc::new((0..5).map(|i| format!("{i}.png")).collect()));
                reader.orig_sizes = vec![Some((800, 1200)); 5];
                this.reader = Some(reader);

                let press = |this: &mut Yomu,
                             key: &'static str,
                             window: &mut Window,
                             cx: &mut Context<Yomu>| {
                    let ev = gpui_kit::KeyDownEvent {
                        keystroke: gpui_kit::Keystroke::parse(key).unwrap(),
                        is_held: false,
                        prefer_character_input: false,
                    };
                    this.on_key(&ev, window, cx);
                };

                // Tab cycles fit mode; 'f' does not cycle fit mode (toggles fullscreen instead).
                let initial_fit = this.reader.as_ref().unwrap().fit;
                press(this, "f", window, cx);
                assert_eq!(this.reader.as_ref().unwrap().fit, initial_fit);
                press(this, "tab", window, cx);
                assert_eq!(this.reader.as_ref().unwrap().fit, initial_fit.next());

                // Ctrl+= zooms in and Ctrl+- zooms out using vim::key_token ("C-=" / "C--").
                this.zoom_to(1.0, (400.0, 300.0), viewport_of(window), cx);
                press(this, "ctrl-=", window, cx);
                assert!(this.reader.as_ref().unwrap().zoom > 1.0);
                let zoomed = this.reader.as_ref().unwrap().zoom;
                press(this, "ctrl--", window, cx);
                assert!(this.reader.as_ref().unwrap().zoom < zoomed);

                // Left/Right arrows pan horizontally when zoomed in before turning pages.
                this.zoom_to(3.0, (400.0, 300.0), viewport_of(window), cx);
                this.reader.as_mut().unwrap().set_scroll((0.0, 0.0));
                press(this, "right", window, cx);
                assert_eq!(this.reader.as_ref().unwrap().page, 1);
                assert!(this.reader.as_ref().unwrap().scroll_target.0 > 0.0);
            });
        });

        let _ = std::fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn test_help_overlay_blocks_pointer_and_scroll_events_on_reader(cx: &mut TestAppContext) {
        use gpui_kit::AppContext;
        use gpui_kit::component::Root;
        use std::cell::RefCell;
        use std::rc::Rc;

        let (root, dirs) = test_dirs("help-overlay-occlusion");
        let comic_dir = root.join("comic");
        std::fs::create_dir_all(&comic_dir).unwrap();

        cx.update(|cx| {
            gpui_kit::init(cx);
        });
        let host: Rc<RefCell<Option<gpui_kit::Entity<Yomu>>>> = Rc::new(RefCell::new(None));
        let host_clone = host.clone();
        let (_root_view, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| Yomu::with_dirs(dirs, window, cx));
            *host_clone.borrow_mut() = Some(view.clone());
            Root::new(view, window, cx)
        });
        let view = host.borrow().clone().unwrap();

        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                let book = Book {
                    id: "ho1".into(),
                    title: "Occlusion".into(),
                    series: None,
                    path: comic_dir.clone(),
                    kind: SourceKind::Folder,
                    page_count: 5,
                    current_page: 2,
                    opened: true,
                    added_at: 0,
                    last_read: None,
                    marks: Default::default(),
                    spread_overrides: Default::default(),
                    page_dimensions: Default::default(),
                    metadata: None,
                };
                let mut reader = crate::ui::reader::Reader::new(&book, this.library.settings());
                reader.pages = Some(Arc::new((0..5).map(|i| format!("{i}.png")).collect()));
                reader.orig_sizes = vec![Some((800, 1200)); 5];
                this.reader = Some(reader);
                this.open_help_dialog(window, cx);
            });
        });

        cx.simulate_mouse_move(
            gpui_kit::point(gpui_kit::px(700.), gpui_kit::px(400.)),
            None,
            gpui_kit::Modifiers::default(),
        );
        cx.simulate_mouse_down(
            gpui_kit::point(gpui_kit::px(700.), gpui_kit::px(400.)),
            gpui_kit::MouseButton::Left,
            gpui_kit::Modifiers::default(),
        );
        cx.simulate_mouse_up(
            gpui_kit::point(gpui_kit::px(700.), gpui_kit::px(400.)),
            gpui_kit::MouseButton::Left,
            gpui_kit::Modifiers::default(),
        );
        cx.simulate_event(gpui_kit::ScrollEvent {
            position: gpui_kit::point(gpui_kit::px(400.), gpui_kit::px(400.)),
            delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(
                gpui_kit::px(-100.),
                gpui_kit::px(0.),
            )),
            modifiers: gpui_kit::Modifiers::default(),
            touch_phase: gpui_kit::TouchPhase::Moved,
            source: Default::default(),
        });

        cx.update(|_window, cx| {
            view.update(cx, |this, _cx| {
                let r = this.reader.as_ref().unwrap();
                assert!(matches!(this.overlay, Some(Overlay::Help)));
                assert_eq!(
                    r.page, 2,
                    "help overlay must block clicks and wheel from turning pages"
                );
            });
        });

        let _ = std::fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn test_closing_series_dialog_restores_root_focus(cx: &mut TestAppContext) {
        use gpui_kit::AppContext;
        use gpui_kit::component::Root;
        use std::cell::RefCell;
        use std::rc::Rc;

        let (root, dirs) = test_dirs("dialog-focus-restore");
        let comic_dir = root.join("comic");
        std::fs::create_dir_all(&comic_dir).unwrap();

        cx.update(|cx| {
            gpui_kit::init(cx);
        });
        let host: Rc<RefCell<Option<gpui_kit::Entity<Yomu>>>> = Rc::new(RefCell::new(None));
        let host_clone = host.clone();
        let (_root_view, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| Yomu::with_dirs(dirs, window, cx));
            *host_clone.borrow_mut() = Some(view.clone());
            Root::new(view, window, cx)
        });
        let view = host.borrow().clone().unwrap();

        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                let book = Book {
                    id: "df1".into(),
                    title: "Focus Book".into(),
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
                };
                this.library.add(book);
                this.open_series_dialog(vec!["df1".into()], window, cx);
                assert!(matches!(this.overlay, Some(Overlay::Series(_))));
                this.close_overlay_window(window, cx);
                assert!(this.overlay.is_none());
                assert!(this.focus_handle.is_focused(window));
            });
        });

        let _ = std::fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn test_reader_header_toolbar_and_help_overlay_roundtrip(cx: &mut TestAppContext) {
        use gpui_kit::AppContext;
        use gpui_kit::component::Root;
        use gpui_kit::test::TestWindowExt;
        use std::cell::RefCell;
        use std::rc::Rc;

        let (root, dirs) = test_dirs("reader-header-help-roundtrip");
        let comic_dir = root.join("comic");
        std::fs::create_dir_all(&comic_dir).unwrap();

        cx.update(|cx| {
            gpui_kit::init(cx);
        });
        let host: Rc<RefCell<Option<gpui_kit::Entity<Yomu>>>> = Rc::new(RefCell::new(None));
        let host_clone = host.clone();
        let (_root_view, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|cx| Yomu::with_dirs(dirs, window, cx));
            *host_clone.borrow_mut() = Some(view.clone());
            Root::new(view, window, cx)
        });
        let view = host.borrow().clone().unwrap();

        cx.update(|_window, cx| {
            view.update(cx, |this, cx| {
                let book = Book {
                    id: "rh1".into(),
                    title: "Header & Help".into(),
                    series: None,
                    path: comic_dir.clone(),
                    kind: SourceKind::Folder,
                    page_count: 5,
                    current_page: 0,
                    opened: true,
                    added_at: 0,
                    last_read: None,
                    marks: Default::default(),
                    spread_overrides: Default::default(),
                    page_dimensions: Default::default(),
                    metadata: None,
                };
                let mut reader = crate::ui::reader::Reader::new(&book, this.library.settings());
                reader.pages = Some(Arc::new((0..5).map(|i| format!("{i}.png")).collect()));
                reader.orig_sizes = vec![Some((800, 1200)); 5];
                this.reader = Some(reader);
                cx.notify();
            });
        });
        cx.update(|window, cx| window.render_frame(cx));
        for id in [
            "reader-back-btn",
            "reader-header-prev-btn",
            "reader-header-next-btn",
            "reader-layout-toggle",
            "reader-fit-toggle",
            "reader-fullscreen-toggle",
        ] {
            assert!(
                cx.update(|window, _| window.try_find(id).is_some()),
                "reader header element `{id}` must be rendered"
            );
        }

        // Press '?' to open help overlay, then Escape to close it without closing the reader.
        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                let ev = gpui_kit::KeyDownEvent {
                    keystroke: gpui_kit::Keystroke::parse("?").unwrap(),
                    is_held: false,
                    prefer_character_input: false,
                };
                this.on_key(&ev, window, cx);
                assert!(matches!(this.overlay, Some(Overlay::Help)));
            });
        });
        cx.update(|window, cx| window.render_frame(cx));
        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                let ev = gpui_kit::KeyDownEvent {
                    keystroke: gpui_kit::Keystroke::parse("escape").unwrap(),
                    is_held: false,
                    prefer_character_input: false,
                };
                this.on_key(&ev, window, cx);
                assert!(this.reader.is_some());
                assert!(this.overlay.is_none());
            });
        });

        let _ = std::fs::remove_dir_all(&root);
    }
}
