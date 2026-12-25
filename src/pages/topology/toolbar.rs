//! The bar above the canvas: filters, layers, zoom and options.

use super::graph::Layers;
use crate::app::*;
use crate::ui::widgets::icon;
use gpui_kit::assets::IconName;
use gpui_kit::component::h_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl Portreeve {
    pub(super) fn topology_toolbar(&self, layers: Layers, z: f32, cx: &mut Context<Self>) -> Div {
        let p = self.pal;
        let arranged =
            !self.topo_pos.is_empty() || self.topo_pan != (0., 0.) || self.topo_zoom.is_some();
        h_flex()
            .flex_none()
            .h(px(50.))
            .px(px(20.))
            .gap(px(8.))
            .child(self.filter_chip("t-all", "All", CFilter::All, cx))
            .child(self.filter_chip("t-run", "Running", CFilter::Running, cx))
            .child(self.filter_chip("t-stop", "Stopped", CFilter::Stopped, cx))
            .child(
                div()
                    .flex_none()
                    .mx(px(4.))
                    .w(px(1.))
                    .h(px(18.))
                    .bg(p.border),
            )
            .child(self.layer_chip("ports", "Ports", layers.ports, cx))
            .child(self.layer_chip("volumes", "Volumes", layers.volumes, cx))
            .child(self.layer_chip("networks", "Networks", layers.networks, cx))
            .child(div().flex_1())
            .child(div().text_size(px(12.)).text_color(p.faint).child(
                if cfg!(target_os = "macos") {
                    "Drag to arrange · click to trace · ⌘-scroll to zoom"
                } else {
                    "Drag to arrange · click to trace · Ctrl-scroll to zoom"
                },
            ))
            .child(self.zoom_buttons(z, cx))
            .child(
                h_flex()
                    .id("t-options")
                    .h(px(28.))
                    .px(px(10.))
                    .gap(px(6.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(p.border)
                    .text_color(p.muted)
                    .cursor_pointer()
                    .hover(|s| s.bg(p.hover).text_color(p.text))
                    .child(icon(IconName::Settings2, 13., p.muted))
                    .child("Options")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.topo_tour = 0;
                        this.topo_tour_open = !this.topo_tour_open;
                        cx.notify();
                    })),
            )
            .when(arranged, |d| {
                d.child(
                    h_flex()
                        .id("t-reset")
                        .h(px(28.))
                        .px(px(10.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(p.border)
                        .text_color(p.muted)
                        .cursor_pointer()
                        .hover(|s| s.bg(p.hover).text_color(p.text))
                        .child("Reset layout")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.topo_pos.clear();
                            this.topo_pan = (0., 0.);
                            this.topo_zoom = None;
                            cx.notify();
                        })),
                )
            })
    }

    fn filter_chip(
        &self,
        id: &'static str,
        text: &'static str,
        f: CFilter,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let p = self.pal;
        let active = self.c_filter == f;
        h_flex()
            .id(id)
            .h(px(28.))
            .px(px(10.))
            .rounded(px(8.))
            .cursor_pointer()
            .border_1()
            .map(|d| {
                if active {
                    d.bg(p.accent_soft)
                        .border_color(p.accent.opacity(0.4))
                        .text_color(p.text)
                } else {
                    d.border_color(p.border)
                        .text_color(p.muted)
                        .hover(|s| s.bg(p.hover).text_color(p.text))
                }
            })
            .child(text)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.c_filter = f;
                cx.notify();
            }))
    }

    fn layer_chip(
        &self,
        key: &'static str,
        text: &'static str,
        shown: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let p = self.pal;
        h_flex()
            .id(key)
            .h(px(28.))
            .px(px(10.))
            .gap(px(6.))
            .rounded(px(8.))
            .cursor_pointer()
            .border_1()
            .border_color(p.border)
            .text_color(if shown { p.text } else { p.faint })
            .hover(|s| s.bg(p.hover))
            .child(icon(
                if shown {
                    IconName::Eye
                } else {
                    IconName::EyeOff
                },
                13.,
                if shown { p.accent } else { p.faint },
            ))
            .child(text)
            .on_click(cx.listener(move |this, _, window, cx| this.toggle_layer(key, window, cx)))
    }

    fn zoom_buttons(&self, z: f32, cx: &mut Context<Self>) -> Div {
        let p = self.pal;
        let nudge = |id: &'static str, sign: &'static str, by: f32| {
            h_flex()
                .id(id)
                .size(px(28.))
                .justify_center()
                .rounded(px(8.))
                .border_1()
                .border_color(p.border)
                .text_color(p.muted)
                .cursor_pointer()
                .hover(|s| s.bg(p.hover).text_color(p.text))
                .child(sign)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.topo_zoom = Some((z + by).clamp(0.4, 1.6));
                    cx.notify();
                }))
        };
        h_flex()
            .gap(px(4.))
            .child(nudge("t-zoom-out", "−", -0.1))
            .child(
                h_flex()
                    .id("t-zoom-fit")
                    .h(px(28.))
                    .w(px(52.))
                    .justify_center()
                    .rounded(px(8.))
                    .text_size(px(12.))
                    .text_color(p.muted)
                    .cursor_pointer()
                    .hover(|s| s.bg(p.hover).text_color(p.text))
                    .child(format!("{:.0}%", z * 100.))
                    // Clicking the percentage goes back to fitting the window.
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.topo_zoom = None;
                        this.topo_pan = (0., 0.);
                        cx.notify();
                    })),
            )
            .child(nudge("t-zoom-in", "+", 0.1))
    }
}
