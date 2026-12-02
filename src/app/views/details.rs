//! Manga details inspector view presentation adapter.

use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::component::empty::{
    Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyMediaVariant, EmptyTitle,
};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Window, px};

use crate::app::state::Yomu;
use crate::ui;

impl Yomu {
    pub(crate) fn render_details_screen(
        &self,
        book_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(book) = self.library.get(book_id) else {
            let yomu = cx.entity();
            return Empty::new()
                .header(
                    EmptyHeader::new()
                        .media(
                            EmptyMedia::new()
                                .with_variant(EmptyMediaVariant::Icon)
                                .child(Icon::new(IconName::BookOpen).size(px(48.))),
                        )
                        .title(EmptyTitle::new().child("Manga Not Found"))
                        .description(
                            EmptyDescription::new()
                                .child("The requested book could not be found in your library."),
                        ),
                )
                .content(
                    gpui_kit::component::empty::EmptyContent::new().child(
                        gpui_kit::component::button::Button::new("details-not-found-back")
                            .outline()
                            .label("Back to Library")
                            .on_click(move |_, _, cx| {
                                yomu.update(cx, |this, cx| this.navigate_back(cx));
                            }),
                    ),
                )
                .into_any_element();
        };

        let colors = self.colors;
        let radius = px(self.radius_px());
        let yomu = cx.entity();
        let cover_path = self.dirs.cover(&book.id);
        let cover_available = if self.details_cover_checked.as_deref() == Some(book_id) {
            self.details_cover_available
        } else {
            true
        };

        let cover_w = (window.viewport_size().width * 0.16)
            .max(px(160.))
            .min(px(250.));
        let cover_h = cover_w * 1.45;
        let props = ui::details::MangaDetailsProps {
            scroll_handle: &self.details_scroll,
            book,
            cover_path,
            cover_available,
            selected_tab: self.details_tab_index,
            synopsis_expanded: self.details_synopsis_expanded,
            colors,
            radius,
            border_px: self.border_px(),
            cover_w,
            cover_h,
        };

        ui::details::render_manga_details(
            props,
            {
                let yomu = yomu.clone();
                let book_id = book.id.clone();
                move |_, window, cx| {
                    yomu.update(cx, |this, cx| this.open_book(&book_id, window, cx))
                }
            },
            {
                let yomu = yomu.clone();
                move |idx, _, cx| {
                    yomu.update(cx, |this, cx| {
                        this.details_tab_index = idx;
                        cx.notify();
                    })
                }
            },
            {
                let yomu = yomu.clone();
                move |_, _, cx| {
                    yomu.update(cx, |this, cx| {
                        this.details_synopsis_expanded = !this.details_synopsis_expanded;
                        cx.notify();
                    })
                }
            },
            {
                let yomu = yomu.clone();
                let book_id = book.id.clone();
                move |_, menu, _window, cx| {
                    let yomu_menu = yomu.clone();
                    yomu.update(cx, |this, cx| {
                        this.build_book_context_menu(&book_id, menu, yomu_menu, cx)
                    })
                }
            },
        )
    }
}
