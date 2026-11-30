//! Reusable UI elements, dialog buttons, and layout helpers.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonRounded, ButtonVariants};
use gpui_kit::component::empty::{
    Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyMediaVariant, EmptyTitle,
};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::{Icon, Sizable, Size, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, ElementId, Pixels, Rgba, SharedString, Styled, Window, div,
    px,
};

use super::theme::UiColors;
use crate::library::ThumbnailSize;

// ============================================================================
// 1. Control Sizing Constants
// ============================================================================

/// Standard height for toolbar actions, search fields, and top-level icon buttons (28px).
pub const CONTROL_HEIGHT_TOOLBAR: Pixels = px(28.);

/// Standard height for action buttons, dialog buttons, and sidebar nav rows (32px).
pub const CONTROL_HEIGHT_ACTION: Pixels = px(32.);

/// Prominent height for primary call-to-action buttons (hero continue reading, large imports) (36px).
pub const CONTROL_HEIGHT_PRIMARY: Pixels = px(36.);

/// Fixed height for application top toolbar and floating reader header (52px).
pub const TOOLBAR_HEIGHT: Pixels = px(52.);

// ============================================================================
// 2. Icon Sizing Scale
// ============================================================================

/// Compact icon size for inline indicators, search prefixes, and segmented buttons (14px).
pub const ICON_SIZE_COMPACT: Pixels = px(14.);

/// Standard icon size for toolbar buttons, navigation rows, and dropdown items (16px).
pub const ICON_SIZE_STANDARD: Pixels = px(16.);

/// Large icon size for lateral controls, floating chevrons, and hero actions (20px).
pub const ICON_SIZE_LARGE: Pixels = px(20.);

/// Standard icon for buttons and controls, independent of the button's outer size.
#[inline]
pub fn control_icon(icon: impl Into<IconName>) -> Icon {
    Icon::new(icon.into()).size(ICON_SIZE_STANDARD)
}

// ============================================================================
// 3. Desktop Semantic Spacing Scale
// ============================================================================

/// 8px: Standard gap between related buttons and controls.
pub const SPACE_SM: Pixels = px(8.);

/// 12px: Medium gap between content items, compact container padding.
pub const SPACE_MD: Pixels = px(12.);

/// Calculates a proportional button radius based on the configured application radius,
/// clamping to at most 25% of the button height (e.g. 7px for a 28px button, 6px for 24px)
/// to preserve rounded-square icon button geometry and prevent degenerating into a circular pill.
#[inline]
pub fn button_radius(app_radius: Pixels, control_height: Pixels) -> Pixels {
    let max_r = f32::from(control_height) * 0.25;
    px(f32::from(app_radius).clamp(0.0, max_r))
}

// ============================================================================
// 5. Button Builders
// ============================================================================

/// Creates a standard toolbar ghost button with consistent sizing (28x28px),
/// bounded corner radius, and accessibility tooltip.
pub fn toolbar_icon_button(
    id: impl Into<ElementId>,
    icon: IconName,
    tooltip: impl Into<SharedString>,
    app_radius: Pixels,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
    let tooltip: SharedString = tooltip.into();
    let radius = button_radius(app_radius, CONTROL_HEIGHT_TOOLBAR);
    Button::new(id)
        .ghost()
        .size(CONTROL_HEIGHT_TOOLBAR)
        .rounded(ButtonRounded::Size(radius))
        .tooltip(tooltip.clone())
        .accessibility_label(tooltip)
        .icon(Icon::new(icon).size(px(16.)))
        .on_click(on_click)
}

/// Renders a standardized empty state using GPUI Kit `Empty`, optionally including
/// the primary "Import Files" and "Import Folder" action buttons.
#[allow(clippy::too_many_arguments)]
pub fn render_empty_library_state(
    icon: IconName,
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    show_import_actions: bool,
    radius: Pixels,
    colors: UiColors,
    on_import_files: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_import_folder: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let btn_r = button_radius(radius, CONTROL_HEIGHT_PRIMARY);
    Empty::new()
        .header(
            EmptyHeader::new()
                .media(
                    EmptyMedia::new()
                        .with_variant(EmptyMediaVariant::Icon)
                        .child(Icon::new(icon).size(px(48.)).text_color(colors.muted)),
                )
                .title(EmptyTitle::new().child(title.into()))
                .description(EmptyDescription::new().child(description.into())),
        )
        .when(show_import_actions, |this| {
            this.content(
                EmptyContent::new().child(
                    h_flex()
                        .items_center()
                        .justify_center()
                        .gap_3()
                        .child(
                            div()
                                .debug_selector(|| "empty-import-files-btn".into())
                                .child(
                                    Button::new("empty-import-files-btn")
                                        .primary()
                                        .icon(control_icon(IconName::FilePlus))
                                        .label("Import Files")
                                        .accessibility_label("Import manga files")
                                        .with_size(Size::Size(CONTROL_HEIGHT_PRIMARY))
                                        .rounded(ButtonRounded::Size(btn_r))
                                        .on_click(on_import_files),
                                ),
                        )
                        .child(
                            div()
                                .debug_selector(|| "empty-import-folder-btn".into())
                                .child(
                                    Button::new("empty-import-folder-btn")
                                        .outline()
                                        .icon(control_icon(IconName::FolderPlus))
                                        .label("Import Folder")
                                        .accessibility_label("Import manga folder")
                                        .with_size(Size::Size(CONTROL_HEIGHT_PRIMARY))
                                        .rounded(ButtonRounded::Size(btn_r))
                                        .on_click(on_import_folder),
                                ),
                        ),
                ),
            )
        })
        .into_any_element()
}

#[derive(Clone, Copy, Debug)]
pub struct ResponsiveGrid {
    pub content_w: f32,
    pub cols: usize,
    pub card_w: f32,
    pub cover_h: f32,
    pub gap: f32,
    pub pad_x: f32,
}

/// Compact portrait cover dimensions for library list rows.
pub fn list_thumbnail_dimensions(thumb_size: ThumbnailSize) -> (f32, f32) {
    match thumb_size {
        ThumbnailSize::Small => (32.0, 48.0),
        ThumbnailSize::Medium => (40.0, 60.0),
        ThumbnailSize::Large => (48.0, 72.0),
    }
}

pub fn list_row_height(thumb_size: ThumbnailSize) -> f32 {
    list_thumbnail_dimensions(thumb_size).1 + 16.0
}

pub fn compute_responsive_grid(
    viewport_width: f32,
    sidebar_visible: bool,
    thumb_size: ThumbnailSize,
) -> ResponsiveGrid {
    compute_responsive_grid_scaled(viewport_width, sidebar_visible, thumb_size, 1.0)
}

pub fn compute_responsive_grid_scaled(
    viewport_width: f32,
    sidebar_visible: bool,
    thumb_size: ThumbnailSize,
    scale: f32,
) -> ResponsiveGrid {
    let sidebar_w = if sidebar_visible { 240.0 } else { 0.0 };
    let content_w = (viewport_width - sidebar_w).max(200.0);

    let scale = if scale.is_finite() {
        scale.clamp(0.65, 1.65)
    } else {
        1.0
    };
    let base_card_w = (thumb_size.card_width() * scale).clamp(130.0, 360.0);
    let aspect_ratio = thumb_size.card_height() / thumb_size.card_width();

    let pad_x = if content_w < 600.0 { 16.0 } else { 24.0 };
    let gap = if content_w < 600.0 { 12.0 } else { 16.0 };

    let avail_w = (content_w - 2.0 * pad_x).max(100.0);
    let slot_w = base_card_w + gap;

    let (cols, card_w) = if (scale - 1.0).abs() <= 1e-3 {
        // Calculate optimal column count to fill available content width
        let cols = ((avail_w + gap) / slot_w).round().max(1.0) as usize;
        // Distribute available width evenly among columns to eliminate dead margin space
        let card_w = ((avail_w - (cols - 1) as f32 * gap) / cols as f32).max(120.0);
        (cols, card_w)
    } else {
        // Continuous 1:1 pinch scaling: let card width track the pinch factor smoothly
        let cols = ((avail_w + gap) / slot_w).floor().max(1.0) as usize;
        let max_card_w = ((avail_w - (cols - 1) as f32 * gap) / cols as f32).max(120.0);
        let card_w = base_card_w.min(max_card_w).max(120.0);
        (cols, card_w)
    };
    let cover_h = (card_w * aspect_ratio).round();

    ResponsiveGrid {
        content_w,
        cols,
        card_w,
        cover_h,
        gap,
        pad_x,
    }
}

pub fn with_alpha(color: gpui_kit::Hsla, alpha: f32) -> Rgba {
    let mut color: Rgba = color.into();
    color.a = alpha;
    color
}

/// Returns the search shortcut for the current OS.
/// On macOS: "⌘K", on Linux / Windows: "Ctrl+K"
#[cfg(test)]
pub fn search_shortcut_str() -> &'static str {
    if cfg!(target_os = "macos") {
        "⌘K"
    } else {
        "Ctrl+K"
    }
}

/// Returns the settings shortcut for the current OS.
/// On macOS: "⌘,", on Linux / Windows: "Ctrl+,"
pub fn settings_shortcut_str() -> &'static str {
    if cfg!(target_os = "macos") {
        "⌘,"
    } else {
        "Ctrl+,"
    }
}

/// Returns the open / import files shortcut for the current OS.
/// On macOS: "⌘O", on Linux / Windows: "Ctrl+O"
pub fn open_shortcut_str() -> &'static str {
    if cfg!(target_os = "macos") {
        "⌘O"
    } else {
        "Ctrl+O"
    }
}

/// Returns the zoom shortcut description for the current OS.
/// On macOS: "+ / - or Cmd+Wheel", on Linux / Windows: "+ / - or Ctrl+Wheel"
pub fn zoom_shortcut_str() -> &'static str {
    if cfg!(target_os = "macos") {
        "+ / - or Cmd+Wheel"
    } else {
        "+ / - or Ctrl+Wheel"
    }
}

pub fn overlay_shade(colors: UiColors) -> gpui_kit::Hsla {
    if colors.is_light() {
        colors.foreground
    } else {
        colors.background
    }
}

pub fn pill(row: Div, text: impl Into<SharedString>, _colors: UiColors, radius: Pixels) -> Div {
    row.flex()
        .justify_center()
        .child(Tag::secondary().rounded(radius).child(text.into()))
}

/// Subtle count badge used in the sidebar and navigation items.
pub fn stat_badge(
    count: usize,
    active: bool,
    colors: UiColors,
    radius: Pixels,
) -> impl IntoElement {
    stat_badge_label(count.to_string(), active, colors, radius)
}

/// Subtle count badge accepting a pre-formatted `SharedString` label.
pub fn stat_badge_label(
    label: impl Into<SharedString>,
    active: bool,
    _colors: UiColors,
    _radius: Pixels,
) -> impl IntoElement {
    if active {
        Tag::primary().small().child(label.into())
    } else {
        Tag::secondary().small().child(label.into())
    }
}

/// Badge for manga genre tags.
pub fn genre_tag(
    label: impl Into<SharedString>,
    _colors: UiColors,
    _radius: Pixels,
) -> impl IntoElement {
    Tag::secondary().small().child(label.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::hsla;

    #[inline]
    fn inner_radius(outer_radius: Pixels, gap: Pixels) -> Pixels {
        px((f32::from(outer_radius) - f32::from(gap)).max(2.0))
    }

    fn segmented_button(
        id: impl Into<ElementId>,
        icon: IconName,
        tooltip: impl Into<SharedString>,
        selected: bool,
        inner_radius: Pixels,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Button {
        use gpui_kit::component::{Selectable, Size};
        let tooltip: SharedString = tooltip.into();
        Button::new(id)
            .ghost()
            .with_size(Size::Size(px(24.)))
            .rounded(ButtonRounded::Size(inner_radius))
            .tooltip(tooltip.clone())
            .accessibility_label(tooltip)
            .selected(selected)
            .icon(icon)
            .on_click(on_click)
    }

    #[test]
    fn test_sizing_scale_hierarchy() {
        assert!(CONTROL_HEIGHT_TOOLBAR < CONTROL_HEIGHT_ACTION);
        assert!(CONTROL_HEIGHT_ACTION < CONTROL_HEIGHT_PRIMARY);

        assert!(SPACE_SM < SPACE_MD);

        assert!(ICON_SIZE_COMPACT < ICON_SIZE_STANDARD);
        assert!(ICON_SIZE_STANDARD < ICON_SIZE_LARGE);
    }

    #[test]
    fn test_button_radius_clamping() {
        // For a 28px button, max radius is 28 * 0.25 = 7.0px
        assert_eq!(button_radius(px(0.), CONTROL_HEIGHT_TOOLBAR), px(0.));
        assert_eq!(button_radius(px(4.), CONTROL_HEIGHT_TOOLBAR), px(4.));
        assert_eq!(button_radius(px(7.), CONTROL_HEIGHT_TOOLBAR), px(7.));
        assert_eq!(button_radius(px(12.), CONTROL_HEIGHT_TOOLBAR), px(7.));
        assert_eq!(button_radius(px(999.), CONTROL_HEIGHT_TOOLBAR), px(7.));

        // For a 24px button, max radius is 24 * 0.25 = 6.0px
        assert_eq!(button_radius(px(0.), px(24.)), px(0.));
        assert_eq!(button_radius(px(4.), px(24.)), px(4.));
        assert_eq!(button_radius(px(6.), px(24.)), px(6.));
        assert_eq!(button_radius(px(12.), px(24.)), px(6.));
    }

    #[test]
    fn test_inner_radius_concentric() {
        // inner = max(2.0, outer - gap)
        assert_eq!(inner_radius(px(8.), px(2.)), px(6.));
        assert_eq!(inner_radius(px(4.), px(2.)), px(2.));
        assert_eq!(inner_radius(px(2.), px(2.)), px(2.));
        assert_eq!(inner_radius(px(1.), px(2.)), px(2.));
    }

    #[test]
    fn test_ui_colors_light_dark_modes() {
        let mut dark_colors = UiColors::from_tokens(gpui_kit::component::ColorTokens::dark());
        dark_colors.background = hsla(0.0, 0.0, 0.15, 1.0);
        assert!(dark_colors.is_dark());
        assert!(!dark_colors.is_light());

        let mut light_colors = UiColors::from_tokens(gpui_kit::component::ColorTokens::light());
        light_colors.background = hsla(0.0, 0.0, 0.95, 1.0);
        assert!(light_colors.is_light());
        assert!(!light_colors.is_dark());
    }

    #[test]
    fn test_button_builders_construct() {
        use gpui_kit::AnyElement;
        let btn = toolbar_icon_button(
            "test-toolbar-btn",
            IconName::PanelLeft,
            "Toggle",
            px(8.),
            |_, _, _| {},
        );
        let _elem: AnyElement = btn.into_any_element();

        let seg = segmented_button(
            "test-seg-btn",
            IconName::Folder,
            "Folder",
            true,
            px(4.),
            |_, _, _| {},
        );
        let _elem2: AnyElement = seg.into_any_element();
    }
}
