//! Continue Reading view with Hero banner, Up Next queue, and Recently Added grid.

use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonRounded, ButtonVariants};
use gpui_kit::component::label::Label;
use gpui_kit::component::list::ListItem;
use gpui_kit::component::menu::{DropdownMenu, PopupMenu};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::{Sizable, Size};
use gpui_kit::prelude::*;
use gpui_kit::{
    Anchor, AnyElement, App, ClickEvent, Context, ElementId, FontWeight, InteractiveElement,
    Pixels, ScrollHandle, Styled, Window, div, img, px,
};
use yomu::library::Book;

use super::components::{
    CONTROL_HEIGHT_ACTION, CONTROL_HEIGHT_PRIMARY, button_radius, control_icon, genre_tag,
    render_empty_library_state, with_alpha,
};
use super::theme::UiColors;

pub struct ContinueReadingItem<'a> {
    pub book: &'a Book,
    pub cover_path: PathBuf,
    pub display_title: &'a str,
    pub chapter_label: String,
    pub progress: f32,
    pub genres: Vec<String>,
}

pub struct ContinueReadingProps<'a> {
    pub scroll_handle: &'a ScrollHandle,
    pub hero: Option<ContinueReadingItem<'a>>,
    pub queue: Vec<ContinueReadingItem<'a>>,
    pub recent_cards: Vec<AnyElement>,
    pub recent_gap: Pixels,
    pub pad_x: Pixels,
    pub colors: UiColors,
    pub radius: Pixels,
    pub border_px: f32,
}

pub fn render_continue_reading_view(
    props: ContinueReadingProps,
    on_continue_hero: impl Fn(&str, &mut Window, &mut App) + 'static,
    on_open_details: impl Fn(&str, &mut Window, &mut App) + 'static,
    on_see_all: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_book_menu: impl Fn(&str, PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
    on_import_files: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_import_folder: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let on_open_details = std::rc::Rc::new(on_open_details);
    let on_book_menu = std::rc::Rc::new(on_book_menu);
    let colors = props.colors;
    let inner_radius = (props.radius - px(props.border_px)).max(px(0.));

    if props.hero.is_none() && props.recent_cards.is_empty() {
        return render_empty_library_state(
            IconName::BookOpen,
            "Your Library is Empty",
            "Import comic archives (.cbz, .cbr, .zip) or manga folders to start reading.",
            true,
            props.radius,
            colors,
            on_import_files,
            on_import_folder,
        );
    }

    div()
        .id("continue-reading-container")
        .size_full()
        .overflow_y_scrollbar()
        .track_scroll(props.scroll_handle)
        .scroll_bounce(true)
        .scroll_wheel(false)
        .px(props.pad_x)
        .py_6()
        .flex()
        .flex_col()
        .gap_6()
        // Section 1: Continue Reading
        .when(props.hero.is_some() || !props.queue.is_empty(), |this| {
            this.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        Label::new("Continue Reading")
                            .text_lg()
                            .font_weight(FontWeight::BOLD)
                            .text_color(colors.foreground),
                    )
                    // Hero card + Up Next Queue
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap_4()
                            // Hero card
                            .child(if let Some(hero) = props.hero {
                                let hero_id = hero.book.id.clone();
                                let hero_id_clone = hero_id.clone();
                                let on_book_menu_hero = on_book_menu.clone();
                                div()
                                    .flex_1()
                                    .min_w(px(320.))
                                    .min_h(px(210.))
                                    .rounded(props.radius)
                                    .bg(with_alpha(colors.surface, 0.7))
                                    .when(props.border_px > 0.0, |s| {
                                        s.border(px(props.border_px)).border_color(colors.border)
                                    })
                                    .overflow_hidden()
                                    .flex()
                                    .flex_row()
                                    .child(
                                        div()
                                            .w(px(140.))
                                            .flex_none()
                                            .h_full()
                                            .rounded_l(inner_radius)
                                            .overflow_hidden()
                                            .bg(with_alpha(colors.foreground, 0.05))
                                            .child(
                                                img(hero.cover_path)
                                                    .size_full()
                                                    .rounded_l(inner_radius)
                                                    .object_fit(gpui_kit::ObjectFit::Cover),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .p_4()
                                            .flex()
                                            .flex_col()
                                            .justify_between()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_col()
                                                    .gap_1p5()
                                                    .child(
                                                        Label::new(hero.display_title.to_string())
                                                            .text_base()
                                                            .font_weight(FontWeight::BOLD)
                                                            .text_color(colors.foreground)
                                                            .truncate(),
                                                    )
                                                    .child(
                                                        Label::new(hero.chapter_label)
                                                            .text_xs()
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(colors.muted)
                                                            .truncate(),
                                                    )
                                                    .child(
                                                        div()
                                                            .pt_2()
                                                            .pb_1()
                                                            .flex()
                                                            .items_center()
                                                            .gap_3()
                                                            .child(
                                                                div()
                                                                    .w_full()
                                                                    .max_w(px(220.))
                                                                    .child(
                                                                        Progress::new(
                                                                            "hero-progress",
                                                                        )
                                                                        .value(
                                                                            hero.progress * 100.0,
                                                                        ),
                                                                    ),
                                                            )
                                                            .child(
                                                                Label::new(format!(
                                                                    "{:.0}%",
                                                                    hero.progress * 100.0
                                                                ))
                                                                .text_xs()
                                                                .font_weight(FontWeight::MEDIUM)
                                                                .text_color(colors.muted),
                                                            ),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .flex_wrap()
                                                            .gap_1p5()
                                                            .pt_1()
                                                            .children(hero.genres.iter().map(
                                                                |g| {
                                                                    genre_tag(
                                                                        g.as_str(),
                                                                        colors,
                                                                        props.radius,
                                                                    )
                                                                },
                                                            )),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap_3()
                                                    .child(
                                                        Button::new("hero-continue-btn")
                                                            .primary()
                                                            .with_size(Size::Size(
                                                                CONTROL_HEIGHT_PRIMARY,
                                                            ))
                                                            .icon(control_icon(IconName::Play))
                                                            .label("Continue Reading")
                                                            .rounded(ButtonRounded::Size(
                                                                button_radius(
                                                                    props.radius,
                                                                    CONTROL_HEIGHT_PRIMARY,
                                                                ),
                                                            ))
                                                            .on_click(move |_, window, cx| {
                                                                on_continue_hero(
                                                                    &hero_id, window, cx,
                                                                )
                                                            }),
                                                    )
                                                    .child(
                                                        Button::new("hero-more-btn")
                                                            .ghost()
                                                            .with_size(Size::Size(
                                                                CONTROL_HEIGHT_ACTION,
                                                            ))
                                                            .rounded(ButtonRounded::Size(
                                                                button_radius(
                                                                    props.radius,
                                                                    CONTROL_HEIGHT_ACTION,
                                                                ),
                                                            ))
                                                            .tooltip("More options")
                                                            .accessibility_label("More options")
                                                            .icon(control_icon(IconName::Ellipsis))
                                                            .dropdown_menu_with_anchor(
                                                                Anchor::TopRight,
                                                                move |menu, window, cx| {
                                                                    on_book_menu_hero(
                                                                        &hero_id_clone,
                                                                        menu,
                                                                        window,
                                                                        cx,
                                                                    )
                                                                },
                                                            ),
                                                    ),
                                            ),
                                    )
                                    .into_any_element()
                            } else {
                                div().into_any_element()
                            })
                            // Up Next Queue Column (only rendered when items exist)
                            .when(!props.queue.is_empty(), |row| {
                                row.child(
                                    div()
                                        .w(px(280.))
                                        .flex_none()
                                        .flex()
                                        .flex_col()
                                        .gap_2()
                                        .children(props.queue.iter().map(|item| {
                                            let on_open_details = on_open_details.clone();
                                            let book_id = item.book.id.clone();
                                            let queue_radius = if props.radius > px(0.) {
                                                (props.radius - px(props.border_px))
                                                    .max(px(0.))
                                                    .min(px(6.))
                                            } else {
                                                px(0.)
                                            };
                                            ListItem::new(ElementId::from((
                                                "queue-item",
                                                yomu::util::fnv1a(item.book.id.as_bytes()),
                                            )))
                                            .accessibility_label(item.display_title)
                                            .h(px(68.))
                                            .p_2()
                                            .rounded(props.radius)
                                            .when(props.border_px > 0.0, |s| {
                                                s.border(px(props.border_px))
                                                    .border_color(colors.border)
                                            })
                                            .on_click(move |_, window, cx| {
                                                on_open_details(&book_id, window, cx)
                                            })
                                            .child(
                                                div()
                                                    .size_full()
                                                    .flex()
                                                    .flex_row()
                                                    .gap_3()
                                                    .child(
                                                        div()
                                                            .w(px(46.))
                                                            .h_full()
                                                            .rounded(queue_radius)
                                                            .overflow_hidden()
                                                            .bg(with_alpha(colors.foreground, 0.05))
                                                            .child(
                                                                img(item.cover_path.clone())
                                                                    .size_full()
                                                                    .rounded(queue_radius)
                                                                    .object_fit(
                                                                        gpui_kit::ObjectFit::Cover,
                                                                    ),
                                                            ),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .flex()
                                                            .flex_col()
                                                            .justify_center()
                                                            .gap_0p5()
                                                            .child(
                                                                Label::new(
                                                                    item.display_title.to_string(),
                                                                )
                                                                .id((
                                                                    ElementId::from("queue-title"),
                                                                    item.book.id.as_str(),
                                                                ))
                                                                .text_xs()
                                                                .font_weight(FontWeight::SEMIBOLD)
                                                                .text_color(colors.foreground)
                                                                .truncate(),
                                                            )
                                                            .child(
                                                                Label::new(format!(
                                                                    "{} · {:.0}%",
                                                                    item.chapter_label,
                                                                    item.progress * 100.0
                                                                ))
                                                                .id((
                                                                    ElementId::from("queue-sub"),
                                                                    item.book.id.as_str(),
                                                                ))
                                                                .text_xs()
                                                                .text_color(colors.muted)
                                                                .truncate(),
                                                            ),
                                                    ),
                                            )
                                        })),
                                )
                            }),
                    ),
            )
        })
        // Section 2: Recently Added
        .child(
            div()
                .flex()
                .flex_col()
                .gap_3()
                .pt_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            Label::new("Recently Added")
                                .text_base()
                                .font_weight(FontWeight::BOLD)
                                .text_color(colors.foreground),
                        )
                        .child(
                            Button::new("recently-added-see-all-btn")
                                .ghost()
                                .small()
                                .label("See All")
                                .on_click(on_see_all),
                        ),
                )
                // Grid of Cover Cards
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_start()
                        .gap(props.recent_gap)
                        .children(props.recent_cards),
                ),
        )
        .into_any_element()
}
