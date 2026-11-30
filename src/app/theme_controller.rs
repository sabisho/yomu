//! Theme, appearance, and settings reset orchestration.

#![forbid(unsafe_code)]

use gpui_kit::component::Theme as KitTheme;
use gpui_kit::{Context, Window, WindowBackgroundAppearance};
use yomu::layout::Arrive;
use yomu::library::{BorderSize, CornerRounding, Settings, ThemeModePreference};

use crate::app::state::Yomu;
use crate::ui;
use crate::ui::overlays::{ConfirmAction, ConfirmDialog};
use crate::ui::theme::{
    BUILT_IN_THEMES, UiColors, built_in_theme, ensure_custom_theme_file, load_custom_themes,
};

impl Yomu {
    pub(crate) fn border_px(&self) -> f32 {
        self.library.settings().border_size.pixels()
    }

    pub(crate) fn radius_px(&self) -> f32 {
        self.library.settings().corner_rounding.radius_pixels()
    }

    #[cfg(test)]
    pub(crate) fn radius_lg_px(&self) -> f32 {
        self.library.settings().corner_rounding.radius_lg_pixels()
    }

    pub(crate) fn radius_xl_px(&self) -> f32 {
        self.library.settings().corner_rounding.radius_xl_pixels()
    }

    pub(crate) fn set_border_size(&mut self, size: BorderSize, cx: &mut Context<Self>) {
        if self.is_quitting || self.library.settings().border_size == size {
            return;
        }
        self.library.settings_mut().border_size = size;
        self.save_library(cx);
        cx.notify();
    }

    pub(crate) fn set_corner_rounding(&mut self, rounding: CornerRounding, cx: &mut Context<Self>) {
        if self.is_quitting || self.library.settings().corner_rounding == rounding {
            return;
        }
        self.library.settings_mut().corner_rounding = rounding;
        Self::apply_corner_rounding(rounding, cx);
        self.save_library(cx);
        cx.notify();
    }
    pub(crate) fn request_reset_settings(&mut self, cx: &mut Context<Self>) {
        if *self.library.settings() == Settings::default() {
            return;
        }
        let dialog = ConfirmDialog {
            title: "Reset settings?".into(),
            message: "All preferences go back to their defaults.".into(),
            confirm_label: "Reset",
            action: ConfirmAction::ResetSettings,
        };
        self.prompt_confirm(dialog, cx);
    }

    pub(crate) fn reset_settings(&mut self, cx: &mut Context<Self>) {
        if self.is_quitting {
            return;
        }
        *self.library.settings_mut() = Settings::default();
        let defaults = self.library.settings().clone();
        self.view_mode_grid = defaults.view_mode_grid;
        let resolved = ui::theme::resolve_theme_name(
            &defaults.color_scheme,
            defaults.theme_mode,
            self.system_dark,
            &self.custom_themes,
        );
        self.apply_theme(&resolved, cx);
        if let Some(reader) = self.reader.as_mut() {
            reader.fit = defaults.fit;
            reader.zoom = 1.0;
            reader.continuous = defaults.continuous;
            reader.webcomics = defaults.webcomics;
            reader.continuous |= reader.webcomics;
            reader.page_layout = defaults.page_layout;
            reader.reading_direction = defaults.reading_direction;
            reader.first_page_is_cover = defaults.first_page_is_cover;
            reader.spread_ratio_threshold = defaults.spread_ratio_threshold;
            reader.rebuild_spread_plan();
            reader.cancel_transition();
            reader.arrive = Some(Arrive::Start);
        }
        self.save_library(cx);
        cx.notify();
    }

    pub(crate) fn apply_theme(&mut self, name: &str, cx: &mut Context<Self>) {
        if self.is_quitting {
            return;
        }
        let config = self
            .custom_themes
            .get(name)
            .cloned()
            .or_else(|| built_in_theme(name));
        let Some(config) = config else {
            self.show_toast(format!("Theme “{name}” is unavailable"), cx);
            return;
        };
        KitTheme::update(cx, |theme| ui::theme::apply_theme_config(theme, &config));
        Self::apply_corner_rounding(self.library.settings().corner_rounding, cx);
        self.library.settings_mut().theme_name = name.to_string();
        if self.custom_themes.contains_key(name) {
            let base = name
                .strip_suffix(" Dark")
                .or_else(|| name.strip_suffix(" Light"))
                .unwrap_or(name);
            self.library.settings_mut().color_scheme = base.to_string();
        } else if name.starts_with("Catppuccin") {
            self.library.settings_mut().color_scheme = "Catppuccin".to_string();
        } else if name.starts_with("Gruvbox") {
            self.library.settings_mut().color_scheme = "Gruvbox".to_string();
        }
        self.colors = UiColors::from_app(cx);
        self.colors.widget_opacity = self.library.settings().opacity;
        self.save_library(cx);
        cx.notify();
    }

    pub(crate) fn cycle_theme(&mut self, delta: isize, cx: &mut Context<Self>) {
        let mut names: Vec<String> = BUILT_IN_THEMES.keys().cloned().collect();
        names.extend(self.custom_themes.keys().cloned());
        names.sort_by_key(|name| name.to_lowercase());
        if names.is_empty() {
            return;
        }
        let current = self.library.settings().theme_name.as_str();
        let index = names.iter().position(|name| name == current).unwrap_or(0) as isize;
        let next = (index + delta).rem_euclid(names.len() as isize) as usize;
        self.apply_theme(&names[next], cx);
    }

    pub(crate) fn set_theme_mode(&mut self, mode: ThemeModePreference, cx: &mut Context<Self>) {
        if self.is_quitting {
            return;
        }
        self.library.settings_mut().theme_mode = mode;
        let scheme = self.library.settings().color_scheme.clone();
        let resolved =
            ui::theme::resolve_theme_name(&scheme, mode, self.system_dark, &self.custom_themes);
        self.apply_theme(&resolved, cx);
    }

    pub(crate) fn set_color_scheme(&mut self, scheme: &str, cx: &mut Context<Self>) {
        if self.is_quitting {
            return;
        }
        self.library.settings_mut().color_scheme = scheme.to_string();
        let mode = self.library.settings().theme_mode;
        let resolved =
            ui::theme::resolve_theme_name(scheme, mode, self.system_dark, &self.custom_themes);
        self.apply_theme(&resolved, cx);
    }

    #[cfg_attr(test, allow(dead_code))]
    pub(crate) fn reload_custom_themes(&mut self, cx: &mut Context<Self>) -> bool {
        if self.is_quitting {
            return false;
        }
        let themes = match ensure_custom_theme_file(&self.custom_theme_path)
            .and_then(|()| load_custom_themes(&self.custom_theme_path, cx))
        {
            Ok(themes) => themes,
            Err(error) => {
                self.theme_status = Some(format!("Custom theme file error: {error:#}"));
                cx.notify();
                return false;
            }
        };

        let selected = self.library.settings().theme_name.clone();
        let was_custom = self.custom_themes.contains_key(&selected);
        self.custom_themes = themes;
        self.theme_status = Some(format!(
            "Loaded {} custom theme(s) from {}",
            self.custom_themes.len(),
            self.custom_theme_path.display()
        ));

        if let Some(config) = self.custom_themes.get(&selected).cloned() {
            KitTheme::update(cx, |theme| ui::theme::apply_theme_config(theme, &config));
            Self::apply_corner_rounding(self.library.settings().corner_rounding, cx);
            self.colors = UiColors::from_app(cx);
            self.colors.widget_opacity = self.library.settings().opacity;
        } else if was_custom {
            let scheme = self.library.settings().color_scheme.clone();
            let mode = self.library.settings().theme_mode;
            let resolved =
                ui::theme::resolve_theme_name(&scheme, mode, self.system_dark, &self.custom_themes);
            self.apply_theme(&resolved, cx);
        }
        cx.notify();
        true
    }

    /// Fully opaque windows use the opaque appearance, which lets the compositor skip blending;
    /// anything lower needs real alpha transparency.
    pub(crate) fn sync_appearance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_quitting {
            return;
        }
        if self.library.settings().theme_mode == ThemeModePreference::System {
            let is_dark = window.appearance() == gpui_kit::WindowAppearance::Dark;
            if self.system_dark != is_dark {
                self.system_dark = is_dark;
                let scheme = self.library.settings().color_scheme.clone();
                let resolved = ui::theme::resolve_theme_name(
                    &scheme,
                    ThemeModePreference::System,
                    is_dark,
                    &self.custom_themes,
                );
                if self.library.settings().theme_name != resolved {
                    self.apply_theme(&resolved, cx);
                }
            }
        }
        if self.applied_opaque == Some(true) {
            return;
        }
        self.applied_opaque = Some(true);
        window.defer(cx, move |window, _| {
            window.set_background_appearance(WindowBackgroundAppearance::Opaque)
        });
    }
}
