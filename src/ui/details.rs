//! Dedicated Manga Details view matching the macOS reference design.

use std::path::PathBuf;

use gpui_kit::component::button::{Button, ButtonRounded, ButtonVariants};
use gpui_kit::component::collapsible::Collapsible;
use gpui_kit::component::description_list::DescriptionList;
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{DropdownMenu, PopupMenu};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{Icon, IconName, Sizable, Size};
use gpui_kit::prelude::*;
use gpui_kit::{
    Anchor, AnyElement, App, Axis, ClickEvent, Context, FontWeight, InteractiveElement, Pixels,
    ScrollHandle, Styled, Window, div, img, px,
};
use yomu::archive::SourceKind;
use yomu::library::{Book, ReadStatus};

use super::components::{
    CONTROL_HEIGHT_PRIMARY, button_radius, control_icon, genre_tag, with_alpha,
};
use super::theme::UiColors;

pub struct MangaDetailsProps<'a> {
    pub scroll_handle: &'a ScrollHandle,
    pub book: &'a Book,
    pub cover_path: PathBuf,
    pub cover_available: bool,
    pub selected_tab: usize,
    pub synopsis_expanded: bool,
    pub colors: UiColors,
    pub radius: Pixels,
    pub border_px: f32,
    pub cover_w: Pixels,
    pub cover_h: Pixels,
}

#[allow(clippy::too_many_arguments)]
pub fn render_manga_details(
    props: MangaDetailsProps,
    on_continue_reading: impl Fn(&str, &mut Window, &mut App) + 'static,
    on_select_tab: impl Fn(usize, &mut Window, &mut App) + 'static,
    on_toggle_synopsis: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_more_menu: impl Fn(&str, PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
) -> AnyElement {
    let colors = props.colors;
    let book = props.book;
    let book_id = book.id.clone();
    let book_id_clone = book_id.clone();

    let display_title = book.title.as_str();
    let meta = book.metadata.as_ref();
    let subtitle: Option<String> = match (
        book.series.as_deref(),
        meta.and_then(|m| m.number.as_deref()),
    ) {
        (Some(s), Some(n)) => Some(format!("{s} · #{n}")),
        (Some(s), None) => Some(s.to_string()),
        (None, Some(n)) => Some(format!("#{n}")),
        (None, None) => None,
    };

    let status_str = match book.status() {
        ReadStatus::Finished => "Completed",
        ReadStatus::InProgress => "Reading",
        ReadStatus::Unread => "Unread",
    };

    let kind_str = match book.kind {
        SourceKind::Archive => "Archive",
        SourceKind::Folder => "Folder",
    };

    let metadata_line = format!("Local · {kind_str} · {status_str}");

    let genres: Vec<String> = meta.map(|m| m.genres.clone()).unwrap_or_default();
    let synopsis: Option<&str> = meta
        .and_then(|m| m.summary.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let current_pos = book.display_page_number();
    let progress_val = book.progress();

    div()
        .id("manga-details-container")
        .size_full()
        .overflow_y_scrollbar()
        .track_scroll(props.scroll_handle)
        .scroll_bounce(true)
        .scroll_wheel(false)
        .p_6()
        .flex()
        .flex_col()
        .gap_6()
        // Hero section: Left cover, right rich information
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap_8()
                .child(
                    // Left: Cover Preview Card
                    div()
                        .w(props.cover_w)
                        .h(props.cover_h)
                        .flex_none()
                        .rounded(props.radius)
                        .overflow_hidden()
                        .shadow_lg()
                        .when(props.border_px > 0.0, |s| {
                            s.border(px(props.border_px))
                                .border_color(with_alpha(colors.border, 0.6))
                        })
                        .bg(with_alpha(colors.surface, 0.4))
                        .child(if props.cover_available {
                            img(props.cover_path.clone())
                                .size_full()
                                .object_fit(gpui_kit::ObjectFit::Cover)
                                .into_any_element()
                        } else {
                            div()
                                .size_full()
                                .relative()
                                .child(div().size_full().bg(with_alpha(colors.surface, 0.5)))
                                .child(
                                    div()
                                        .absolute()
                                        .size_full()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(
                                            Icon::new(IconName::BookOpen)
                                                .size(px(48.))
                                                .text_color(colors.muted),
                                        ),
                                )
                                .into_any_element()
                        }),
                )
                .child(
                    // Right: Title, Metadata, Synopsis, Action Buttons
                    div()
                        .flex_1()
                        .min_w(px(240.))
                        .flex()
                        .flex_col()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(
                                    Label::new(display_title.to_string())
                                        .text_2xl()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(colors.foreground),
                                )
                                .children(subtitle.map(|sub| {
                                    Label::new(sub)
                                        .text_sm()
                                        .font_weight(FontWeight::NORMAL)
                                        .text_color(colors.muted)
                                }))
                                .child(
                                    Label::new(metadata_line)
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(colors.muted),
                                )
                                .when(!genres.is_empty(), |this| {
                                    this.child(
                                        div()
                                            .flex()
                                            .flex_wrap()
                                            .gap_1p5()
                                            .pt_1()
                                            .children(genres.iter().map(|g| genre_tag(g.as_str()))),
                                    )
                                })
                                .children(synopsis.map(|summary| {
                                    Collapsible::new()
                                        .open(props.synopsis_expanded)
                                        .pt_2()
                                        .gap_1()
                                        .items_start()
                                        .child(
                                            div()
                                                .text_xs()
                                                .line_height(px(18.))
                                                .text_color(colors.foreground)
                                                .when(!props.synopsis_expanded, |s| s.line_clamp(3))
                                                .child(summary.to_string()),
                                        )
                                        .child(
                                            div()
                                                .debug_selector(|| "toggle-synopsis-btn".into())
                                                .child(
                                                    Button::new("toggle-synopsis-btn")
                                                        .ghost()
                                                        .small()
                                                        .label(if props.synopsis_expanded {
                                                            "Read less"
                                                        } else {
                                                            "Read more"
                                                        })
                                                        .on_click(on_toggle_synopsis),
                                                ),
                                        )
                                })),
                        )
                        // Action buttons row
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .pt_2()
                                .child(
                                    Button::new("details-continue-btn")
                                        .primary()
                                        .with_size(Size::Size(CONTROL_HEIGHT_PRIMARY))
                                        .icon(control_icon(IconName::Play))
                                        .label(if !props.book.opened {
                                            "Start Reading"
                                        } else if props.book.is_finished() {
                                            "Read Again"
                                        } else {
                                            "Continue Reading"
                                        })
                                        .rounded(ButtonRounded::Size(button_radius(
                                            props.radius,
                                            CONTROL_HEIGHT_PRIMARY,
                                        )))
                                        .tooltip("Start or resume reading")
                                        .on_click(move |_, window, cx| {
                                            on_continue_reading(&book_id, window, cx)
                                        }),
                                )
                                .child(
                                    Button::new("details-more-menu-btn")
                                        .ghost()
                                        .with_size(Size::Size(CONTROL_HEIGHT_PRIMARY))
                                        .rounded(ButtonRounded::Size(button_radius(
                                            props.radius,
                                            CONTROL_HEIGHT_PRIMARY,
                                        )))
                                        .tooltip("More options")
                                        .accessibility_label("More options")
                                        .icon(control_icon(IconName::Ellipsis))
                                        .dropdown_menu_with_anchor(
                                            Anchor::TopLeft,
                                            move |menu, window, cx| {
                                                on_more_menu(&book_id_clone, menu, window, cx)
                                            },
                                        ),
                                ),
                        ),
                ),
        )
        // Underline Tab Bar
        .child(
            TabBar::new("manga-details-tabbar")
                .underline()
                .selected_index(props.selected_tab)
                .on_click(move |idx, window, cx| on_select_tab(*idx, window, cx))
                .child(Tab::new().label("Overview"))
                .child(Tab::new().label("Info")),
        )
        .child({
            let tab_body = if props.selected_tab != 1 {
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap_4()
                    // Tab Content: Overview Metadata Grid (4 cols x 1 row)
                    .child(
                        div()
                            .w_full()
                            .p_4()
                            .rounded(props.radius)
                            .bg(with_alpha(colors.surface, 0.5))
                            .when(props.border_px > 0.0, |s| {
                                s.border(px(props.border_px)).border_color(colors.border)
                            })
                            .child(
                                DescriptionList::new()
                                    .layout(Axis::Vertical)
                                    .columns(4)
                                    .bordered(false)
                                    .item("Pages", format!("{}", book.page_count), 1)
                                    .item("Status", status_str, 1)
                                    .item("Series", book.series.as_deref().unwrap_or("None"), 1)
                                    .item("Format", kind_str, 1),
                            ),
                    )
                    // Bottom Progress Card (Local Progress & Pages Read)
                    .child(
                        div()
                            .w_full()
                            .p_4()
                            .rounded(props.radius)
                            .bg(with_alpha(colors.surface, 0.6))
                            .when(props.border_px > 0.0, |s| {
                                s.border(px(props.border_px)).border_color(colors.border)
                            })
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_6()
                            // Left: Progress
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap_1p5()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .child(
                                                Label::new("My Progress")
                                                    .text_xs()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(colors.foreground),
                                            )
                                            .child(
                                                Label::new(format!("{:.0}%", progress_val * 100.0))
                                                    .text_xs()
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(colors.muted),
                                            ),
                                    )
                                    .child(
                                        Progress::new("details-progress")
                                            .value(progress_val * 100.0),
                                    )
                                    .child(
                                        Label::new(format!("{current_pos} / {}", book.page_count))
                                            .text_xs()
                                            .text_color(colors.muted),
                                    ),
                            )
                            // Right: Pages Read
                            .child(
                                div().flex().items_center().gap_3().child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .child(
                                            Label::new("Pages Read")
                                                .text_xs()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(colors.foreground),
                                        )
                                        .child(
                                            Label::new(current_pos.to_string())
                                                .text_base()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(colors.foreground),
                                        ),
                                ),
                            ),
                    )
            } else {
                let added_str = yomu::util::format_date(book.added_at);
                let last_read_str = book
                    .last_read
                    .map(yomu::util::format_date)
                    .unwrap_or_else(|| "Never".to_string());
                let location_str = book.path.display().to_string();
                div()
                    .w_full()
                    .p_4()
                    .rounded(props.radius)
                    .bg(with_alpha(colors.surface, 0.5))
                    .when(props.border_px > 0.0, |s| {
                        s.border(px(props.border_px)).border_color(colors.border)
                    })
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child({
                        let mut list = DescriptionList::new()
                            .layout(Axis::Vertical)
                            .columns(4)
                            .bordered(false)
                            .item("Added", added_str, 1)
                            .item("Last Read", last_read_str, 1)
                            .item("Marks", format!("{}", book.marks.len()), 1)
                            .item("Source", kind_str, 1);
                        if let Some(m) = meta {
                            if let Some(writer) = m.writer.as_deref() {
                                list = list.item("Writer", writer.to_string(), 1);
                            }
                            if let Some(penciller) = m.penciller.as_deref() {
                                list = list.item("Penciller", penciller.to_string(), 1);
                            }
                            if let Some(publisher) = m.publisher.as_deref() {
                                list = list.item("Publisher", publisher.to_string(), 1);
                            }
                            if let Some(year) = m.year {
                                list = list.item("Year", year.to_string(), 1);
                            }
                        }
                        list.item("Location", location_str, 4)
                    })
            };

            gpui_kit::base::animation::EffectTransition::new(std::time::Duration::from_millis(140))
                .ease(gpui_kit::base::animation::ease_out_cubic)
                .fade(0.85, 1.0)
                .apply(tab_body, ("details-tab-fade", props.selected_tab))
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[gpui_kit::test]
    fn test_details_view_fallback_constructs_without_skeleton(cx: &mut gpui_kit::TestAppContext) {
        let book = Book {
            id: "details-no-cover".into(),
            title: "No Cover Book".into(),
            series: None,
            path: PathBuf::from("/tmp/no_cover.cbz"),
            kind: SourceKind::Archive,
            page_count: 0,
            current_page: 0,
            opened: false,
            added_at: 0,
            last_read: None,
            marks: BTreeMap::new(),
            spread_overrides: BTreeMap::new(),
            page_dimensions: Default::default(),
            metadata: None,
        };
        let scroll = ScrollHandle::new();
        let colors = cx.update(|cx| {
            gpui_kit::init(cx);
            UiColors::from_app(cx)
        });
        let props = MangaDetailsProps {
            scroll_handle: &scroll,
            book: &book,
            cover_path: PathBuf::from("/tmp/missing_cover.jpg"),
            cover_available: false,
            selected_tab: 0,
            synopsis_expanded: false,
            colors,
            radius: px(8.),
            border_px: 1.0,
            cover_w: px(200.),
            cover_h: px(290.),
        };
        let _elem = render_manga_details(
            props,
            |_, _, _| {},
            |_, _, _| {},
            |_, _, _| {},
            |_, m, _, _| m,
        );
    }
}
