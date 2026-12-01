//! Overlay definitions and rendering: menus, dialogs, settings tabs, and modal states.

use gpui_kit::component::Sizable;
use gpui_kit::component::input::InputState;
use gpui_kit::component::label::Label;
use gpui_kit::component::table::{Table, TableBody, TableCell, TableRow};
use gpui_kit::component::tag::Tag;
use gpui_kit::{
    AnyElement, Entity, FontWeight, IntoElement, ParentElement, SharedString, Styled, div,
};
use yomu::menu::BookAction;

use crate::ui::components::{open_shortcut_str, settings_shortcut_str, zoom_shortcut_str};
use crate::ui::theme::UiColors;

#[derive(Clone)]
pub enum ConfirmAction {
    Book(BookAction, String),
    MarkUnreadBooks(Vec<String>),
    RemoveBooks(Vec<String>),
    /// Constructed in UI integration tests for bulk removal confirmation.
    #[allow(dead_code)]
    RemoveSelected,
    ResetSettings,
    ClearThumbnailCache,
    ClearAllData,
    ForceQuit,
}

impl ConfirmAction {
    pub fn returns_to_settings(&self) -> bool {
        matches!(
            self,
            Self::ResetSettings | Self::ClearThumbnailCache | Self::ClearAllData
        )
    }
}

#[derive(Clone)]
pub struct ConfirmDialog {
    pub title: SharedString,
    pub message: SharedString,
    pub confirm_label: &'static str,
    pub action: ConfirmAction,
}

pub struct SeriesDialog {
    pub book_ids: Vec<String>,
    pub input: Entity<InputState>,
}

/// Application-level mirror of GPUI Kit's active `Dialog` / `AlertDialog` stack.
///
/// Kept in sync with `window.open_dialog` / `window.open_alert_dialog` so `Yomu::on_key`
/// and `on_overlay_key` can synchronously intercept modal shortcuts and manage return-to-Settings
/// confirmation flows. At most one dialog is open at a time.
pub enum Overlay {
    Confirm(ConfirmDialog),
    Properties,
    Series(SeriesDialog),
    Settings,
    Help,
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum SettingsTab {
    #[default]
    General,
    Appearance,
    Reader,
    Shortcuts,
    Advanced,
    About,
}

impl SettingsTab {
    pub fn from_index(idx: usize) -> Self {
        match idx {
            0 => Self::General,
            1 => Self::Appearance,
            2 => Self::Reader,
            3 => Self::Shortcuts,
            4 => Self::Advanced,
            5 => Self::About,
            _ => Self::General,
        }
    }

    pub fn to_index(self) -> usize {
        match self {
            Self::General => 0,
            Self::Appearance => 1,
            Self::Reader => 2,
            Self::Shortcuts => 3,
            Self::Advanced => 4,
            Self::About => 5,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Appearance => "Appearance",
            Self::Reader => "Reader",
            Self::Shortcuts => "Shortcuts",
            Self::Advanced => "Advanced",
            Self::About => "About",
        }
    }
}

pub type HelpSection = (&'static str, &'static [(&'static str, &'static str)]);

const HELP_VIM: &[HelpSection] = &[
    (
        "Navigation",
        &[
            (
                "j, k, h, l / Arrows",
                "Scroll view by step; turns page at boundary.",
            ),
            ("Space / Shift+Space", "Scroll one viewport down or up."),
            ("Ctrl+D / Ctrl+U", "Scroll half a viewport down or up."),
            ("J, K / PgDn, PgUp", "Navigate to next or previous page."),
            ("[ / ]", "Open previous or next volume in series."),
            ("gg / G / [N]G", "Jump to first, last, or page N."),
            ("m[a] / '[a] / ''", "Set mark, jump to mark, or jump back."),
        ],
    ),
    (
        "Display & Zoom",
        &[
            (
                "a / s / zh / z1",
                "Fit to page, width, height, or original size.",
            ),
            ("Tab", "Cycle through available fit modes."),
            ("+ / - / 0 / zi / zo", "Zoom in, zoom out, or reset zoom."),
            (
                "Ctrl+Wheel / Pinch / Drag",
                "Zoom at cursor position, or drag to pan.",
            ),
            ("zt / zz / zb", "Align view to top, center, or bottom."),
            (
                "d / zs / v / w",
                "Toggle double page, spread override, continuous, webcomics.",
            ),
            (
                "i / f, F11 / q, Esc",
                "Toggle info overlay, fullscreen, or close reader.",
            ),
        ],
    ),
];

const HELP_STANDARD: &[HelpSection] = &[
    (
        "Navigation",
        &[
            ("Arrows", "Scroll view by step; turns page at boundary."),
            ("Space / Shift+Space", "Scroll one viewport down or up."),
            ("PgDn / PgUp", "Navigate to next or previous page."),
            ("[ / ]", "Open previous or next volume in series."),
            ("Home / End", "Jump to first or last page."),
        ],
    ),
    (
        "Display & Zoom",
        &[
            ("Tab", "Cycle through available fit modes."),
            ("+ / - / 0", "Zoom in, zoom out, or reset zoom."),
            (
                "Ctrl+Wheel / Pinch / Drag",
                "Zoom at cursor position, or drag to pan.",
            ),
            (
                "d / s / v / w",
                "Toggle double page, spread override, continuous, webcomics.",
            ),
            (
                "i / f, F11 / Esc",
                "Toggle info overlay, fullscreen, or close reader.",
            ),
        ],
    ),
];

pub fn help_sections(vim_mode: bool) -> &'static [HelpSection] {
    if vim_mode { HELP_VIM } else { HELP_STANDARD }
}

pub fn app_shortcuts(vim_mode: bool) -> Vec<(&'static str, String)> {
    let search_sc = if cfg!(target_os = "macos") {
        if vim_mode {
            "⌘K or / or ⌘F"
        } else {
            "⌘K or ⌘F"
        }
    } else if vim_mode {
        "Ctrl+K or / or Ctrl+F"
    } else {
        "Ctrl+K or Ctrl+F"
    };
    let zoom_sc = zoom_shortcut_str();
    let settings_sc = settings_shortcut_str();
    let open_sc = open_shortcut_str();

    let mut shortcuts: Vec<(&'static str, String)> = vec![
        ("Continue / Open Manga", "Enter or Left Click".to_string()),
        ("Import Manga Files / Folder", open_sc.to_string()),
        ("Search Library", search_sc.to_string()),
        ("Toggle Fullscreen", "F or F11".to_string()),
    ];
    if vim_mode {
        shortcuts.push((
            "Next Page / Scroll Down",
            "j or J or Space or Down or Right or PageDown".to_string(),
        ));
        shortcuts.push((
            "Previous Page / Scroll Up",
            "k or K or Shift+Space or Up or Left or PageUp".to_string(),
        ));
        shortcuts.push(("First Page / Cover", "gg or Home".to_string()));
        shortcuts.push(("Last Page", "G or End".to_string()));
        shortcuts.push(("Jump to Page", "{count}G".to_string()));
        shortcuts.push(("Set / Jump to Mark", "m{a-z} / '{a-z}".to_string()));
    } else {
        shortcuts.push((
            "Next Page / Scroll Down",
            "Space or Down or Right or PageDown".to_string(),
        ));
        shortcuts.push((
            "Previous Page / Scroll Up",
            "Shift+Space or Up or Left or PageUp".to_string(),
        ));
        shortcuts.push(("First Page / Cover", "Home".to_string()));
        shortcuts.push(("Last Page", "End".to_string()));
    }
    shortcuts.push(("Cycle Fit Mode", "Tab".to_string()));
    shortcuts.push(("Toggle Continuous Vertical", "v".to_string()));
    shortcuts.push(("Toggle Webcomics Mode", "w".to_string()));
    shortcuts.push(("Toggle Double Page", "d".to_string()));
    shortcuts.push((
        "Cycle Spread Override",
        if vim_mode { "zs" } else { "s" }.to_string(),
    ));
    if vim_mode {
        shortcuts.push(("Zoom In / Out", format!("{zoom_sc} or zi / zo")));
        shortcuts.push(("Reset Zoom", "0 or z0".to_string()));
    } else {
        shortcuts.push(("Zoom In / Out", zoom_sc.to_string()));
        shortcuts.push(("Reset Zoom", "0".to_string()));
    }
    shortcuts.push(("Toggle Info Overlay", "i".to_string()));
    shortcuts.push(("Previous / Next Volume", "[ or ]".to_string()));
    shortcuts.push(("Reader Shortcuts Help", "?".to_string()));
    shortcuts.push(("Settings", settings_sc.to_string()));
    if vim_mode {
        shortcuts.push(("Close / Back to Library", "Esc or q".to_string()));
    } else {
        shortcuts.push(("Close / Back to Library", "Esc".to_string()));
    }
    shortcuts
}

pub fn help_dialog_content(colors: UiColors, vim_mode: bool) -> AnyElement {
    let mut panel = div().flex().flex_col().gap_3().text_sm();

    for (title, rows) in help_sections(vim_mode) {
        panel = panel.child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    Label::new(*title)
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors.muted),
                )
                .child(
                    Table::new().child(TableBody::new().children(rows.iter().map(
                        |(keys, what)| {
                            TableRow::new()
                                .child(
                                    TableCell::new()
                                        .child(
                                            Label::new(*what)
                                                .text_sm()
                                                .text_color(colors.foreground),
                                        )
                                        .py_1(),
                                )
                                .child(
                                    TableCell::new()
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .flex_wrap()
                                                .justify_end()
                                                .gap_1()
                                                .children(
                                                    keys.split(" / ")
                                                        .map(|k| Tag::secondary().small().child(k)),
                                                ),
                                        )
                                        .py_1(),
                                )
                        },
                    ))),
                ),
        );
    }
    panel
        .child(
            Label::new("Press ? or Esc to close")
                .text_xs()
                .text_color(colors.muted),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_help_overlay_has_no_conflicting_s_shortcut() {
        for vim_mode in [true, false] {
            let mut s_entries = Vec::new();
            for (_section, rows) in help_sections(vim_mode) {
                for (keys, desc) in *rows {
                    if keys.split(['/', ',']).any(|k| k.trim() == "s") {
                        s_entries.push((*keys, *desc));
                    }
                }
            }
            assert_eq!(
                s_entries.len(),
                1,
                "standalone 's' key should only appear once for vim_mode={vim_mode}, found: {s_entries:?}"
            );
        }
    }

    #[test]
    fn test_help_overlay_adapts_to_vim_mode() {
        let vim_keys: Vec<&str> = help_sections(true)
            .iter()
            .flat_map(|(_, rows)| rows.iter().map(|(k, _)| *k))
            .collect();
        let std_keys: Vec<&str> = help_sections(false)
            .iter()
            .flat_map(|(_, rows)| rows.iter().map(|(k, _)| *k))
            .collect();

        assert!(vim_keys.iter().any(|k| k.contains("gg")));
        assert!(vim_keys.iter().any(|k| k.contains("zh")));
        assert!(!std_keys.iter().any(|k| k.contains("gg")));
        assert!(!std_keys.iter().any(|k| k.contains("zh")));
        assert!(!std_keys.iter().any(|k| k.contains("zs")));
        assert!(std_keys.iter().any(|k| k.contains("Home / End")));
    }
}
