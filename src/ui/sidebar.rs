//! The sidebar, with the pages and the choice of engine.

use super::widgets::icon;
use super::window::drag_region;
use crate::app::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl Portreeve {
    fn nav_item(
        &self,
        page: Page,
        name: IconName,
        count: Option<usize>,
        collapsed: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = self.pal;
        let active = self.page == page;
        h_flex()
            .id(page.title())
            .h(px(34.))
            .px(px(10.))
            .gap(px(10.))
            .rounded(px(8.))
            .cursor_pointer()
            .when(collapsed, |d| d.justify_center().px(px(0.)))
            .map(|d| {
                if active {
                    d.bg(p.accent_soft)
                        .text_color(p.text)
                        .font_weight(FontWeight::MEDIUM)
                } else {
                    d.text_color(p.muted)
                        .hover(|s| s.bg(p.hover).text_color(p.text))
                }
            })
            .child(icon(name, 16., if active { p.accent } else { p.muted }))
            .when(!collapsed, |d| {
                d.child(div().flex_1().child(page.title()))
                    .when_some(count, |d, n| {
                        d.child(
                            div()
                                .text_size(px(11.))
                                .text_color(p.faint)
                                .child(n.to_string()),
                        )
                    })
            })
            .on_click(cx.listener(move |this, _, window, cx| this.go(page, window, cx)))
    }

    pub(super) fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal;
        let collapsed = self.cfg.appearance.sidebar_collapsed;
        let snap = &self.snap;
        let loaded = self.loaded;
        let count = |n: usize| loaded.then_some(n);

        let (dot, engine_name, engine_sub) = match &self.conn {
            ConnState::Connected(c) => (
                p.green,
                c.info.profile.clone(),
                format!("{} {}", c.info.flavor, c.info.version),
            ),
            ConnState::Connecting(name) => (p.amber, name.clone(), "Connecting…".to_string()),
            ConnState::Failed(_) => (p.red, "No engine".to_string(), "Not connected".to_string()),
        };

        v_flex()
            .flex_none()
            .h_full()
            .w(px(if collapsed { 64. } else { 228. }))
            .bg(p.side)
            .border_r_1()
            .border_color(p.border)
            // Room for the traffic lights.
            .child(drag_region().h(px(40.)).w_full())
            .child(
                h_flex()
                    .px(px(14.))
                    .pb(px(14.))
                    .gap(px(10.))
                    .when(collapsed, |d| d.justify_center().px(px(0.)))
                    .child(
                        div()
                            .size(px(30.))
                            .rounded(px(9.))
                            .bg(p.accent)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon(IconName::Container, 17., rgb(0xffffff).into())),
                    )
                    .when(!collapsed, |d| {
                        d.child(
                            v_flex()
                                .child(
                                    div()
                                        .text_size(px(15.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child("Portreeve"),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(p.faint)
                                        .child("Container manager"),
                                ),
                        )
                    }),
            )
            .child(
                v_flex()
                    .px(px(10.))
                    .gap(px(2.))
                    .child(self.nav_item(
                        Page::Dashboard,
                        IconName::LayoutDashboard,
                        None,
                        collapsed,
                        cx,
                    ))
                    .child(self.nav_item(
                        Page::Containers,
                        IconName::Container,
                        count(snap.plain().count()),
                        collapsed,
                        cx,
                    ))
                    .when(snap.kube().next().is_some(), |d| {
                        d.child(self.nav_item(
                            Page::Kubernetes,
                            IconName::ShipWheel,
                            count(snap.kube().count()),
                            collapsed,
                            cx,
                        ))
                    })
                    .child(self.nav_item(
                        Page::Images,
                        IconName::Layers,
                        count(snap.images.len()),
                        collapsed,
                        cx,
                    ))
                    .child(self.nav_item(
                        Page::Volumes,
                        IconName::HardDrive,
                        count(snap.volumes.len()),
                        collapsed,
                        cx,
                    ))
                    .child(self.nav_item(
                        Page::Networks,
                        IconName::Network,
                        count(snap.networks.len()),
                        collapsed,
                        cx,
                    ))
                    .child(self.nav_item(Page::Topology, IconName::Waypoints, None, collapsed, cx))
                    .child(self.nav_item(Page::Activity, IconName::Activity, None, collapsed, cx)),
            )
            .child(drag_region().flex_1().w_full())
            .child(
                v_flex()
                    .px(px(10.))
                    .pb(px(10.))
                    .gap(px(2.))
                    .when_some(self.update.clone().filter(|_| !collapsed), |d, release| {
                        d.child(
                            h_flex()
                                .id("update")
                                .mx(px(4.))
                                .mb(px(4.))
                                .px(px(10.))
                                .py(px(7.))
                                .gap(px(8.))
                                .rounded(px(8.))
                                .cursor_pointer()
                                .bg(p.accent_soft)
                                .text_size(px(12.))
                                .hover(|s| s.text_color(p.accent))
                                .child(icon(IconName::CircleArrowUp, 14., p.accent))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .child(format!("Version {} is out", release.version)),
                                )
                                .on_click(
                                    cx.listener(move |_, _, _, cx| cx.open_url(&release.url)),
                                ),
                        )
                    })
                    .child(self.nav_item(Page::Settings, IconName::Settings, None, collapsed, cx))
                    .when(self.engine_menu && !collapsed, |d| {
                        d.child(self.engine_switcher(cx))
                    })
                    .child(
                        h_flex()
                            .id("engine")
                            .mt(px(8.))
                            .p(px(10.))
                            .gap(px(10.))
                            .rounded(px(10.))
                            .border_1()
                            .border_color(p.border)
                            .bg(p.card)
                            .cursor_pointer()
                            .hover(|s| s.bg(p.hover))
                            .when(collapsed, |d| d.justify_center())
                            .child(div().flex_none().size(px(8.)).rounded_full().bg(dot))
                            .when(!collapsed, |d| {
                                d.child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .truncate()
                                                .font_weight(FontWeight::MEDIUM)
                                                .child(engine_name),
                                        )
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(px(11.))
                                                .text_color(p.faint)
                                                .child(engine_sub),
                                        ),
                                )
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.engine_menu = !this.engine_menu;
                                cx.notify();
                            })),
                    ),
            )
    }

    /// The engines to switch between, shown above the sidebar's engine card.
    fn engine_switcher(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal;
        let connected = self.connected_profile().map(str::to_string);
        v_flex()
            .mt(px(8.))
            .p(px(4.))
            .gap(px(1.))
            .rounded(px(10.))
            .border_1()
            .border_color(p.border)
            .bg(gpui_kit::component::ActiveTheme::theme(&**cx).popover)
            .children(self.cfg.engines.iter().enumerate().map(|(ix, profile)| {
                let active = connected.as_deref() == Some(profile.name.as_str());
                let name = profile.name.clone();
                let dot = if active {
                    p.green
                } else if profile.kind == crate::engine::EngineKind::Remote
                    || profile.looks_available()
                {
                    p.blue
                } else {
                    p.faint
                };
                h_flex()
                    .id(("switch-engine", ix))
                    .h(px(30.))
                    .px(px(8.))
                    .gap(px(8.))
                    .rounded(px(7.))
                    .cursor_pointer()
                    .hover(|s| s.bg(p.hover))
                    .child(div().flex_none().size(px(7.)).rounded_full().bg(dot))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(profile.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(p.faint)
                            .child(profile.kind.label()),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.connect(Some(name.clone()), false, window, cx)
                    }))
            }))
            .child(
                h_flex()
                    .id("manage-engines")
                    .h(px(30.))
                    .px(px(8.))
                    .gap(px(8.))
                    .rounded(px(7.))
                    .cursor_pointer()
                    .text_color(p.muted)
                    .hover(|s| s.bg(p.hover).text_color(p.text))
                    .child(icon(IconName::Plus, 13., p.muted))
                    .child("Add or manage engines…")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.engine_menu = false;
                        this.go(Page::Settings, window, cx)
                    })),
            )
    }
}
