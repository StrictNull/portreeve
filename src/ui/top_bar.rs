//! The bar above the page: title, search and actions.

use super::widgets::{icon, icon_button};
use super::window::{drag_region, window_buttons};
use crate::app::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::input::Input;
use gpui_kit::component::{Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl Portreeve {
    pub(super) fn top_bar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal;
        let collapsed = self.cfg.appearance.sidebar_collapsed;
        let detail_name = self.detail.as_ref().map(|d| {
            self.snap
                .containers
                .iter()
                .find(|c| c.id == d.id)
                .map(|c| c.display_name())
                .unwrap_or_else(|| d.id.chars().take(12).collect())
        });
        let searchable = self.detail.is_none()
            && matches!(
                self.page,
                Page::Containers
                    | Page::Kubernetes
                    | Page::Images
                    | Page::Volumes
                    | Page::Networks
                    | Page::Topology
            )
            && matches!(self.conn, ConnState::Connected(_));

        h_flex()
            .flex_none()
            .h(px(52.))
            .pl(px(12.))
            .pr(px(16.))
            .gap(px(8.))
            .border_b_1()
            .border_color(p.border)
            .child(
                icon_button(
                    "toggle-sidebar",
                    if collapsed {
                        IconName::PanelLeftOpen
                    } else {
                        IconName::PanelLeftClose
                    },
                    "Toggle sidebar",
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.set_cfg(
                        |c| c.appearance.sidebar_collapsed = !c.appearance.sidebar_collapsed,
                        window,
                        cx,
                    )
                })),
            )
            .map(|d| match detail_name {
                Some(name) => d
                    .child(
                        div()
                            .id("crumb")
                            .cursor_pointer()
                            .text_color(p.muted)
                            .hover(|s| s.text_color(p.text))
                            .child(self.page.title())
                            .on_click(cx.listener(|this, _, window, cx| {
                                let page = this.page;
                                this.go(page, window, cx)
                            })),
                    )
                    .child(icon(IconName::ChevronRight, 14., p.faint))
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name),
                    ),
                None => d.child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(self.page.title()),
                ),
            })
            .child(drag_region().flex_1().h_full())
            .when(searchable, |d| {
                d.child(
                    div().w(px(260.)).child(
                        Input::new(&self.search)
                            .small()
                            .cleanable(true)
                            .prefix(icon(IconName::Search, 14., p.faint)),
                    ),
                )
            })
            .child(
                icon_button(
                    "refresh",
                    IconName::RefreshCw,
                    if cfg!(target_os = "macos") {
                        "Refresh (⌘R)"
                    } else {
                        "Refresh (Ctrl+R)"
                    },
                )
                .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
            )
            .when(cfg!(windows), |d| {
                d.pr(px(0.))
                    .child(window_buttons(&p, window.is_maximized()))
            })
    }
}
