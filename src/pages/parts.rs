//! Parts that several pages use.

use crate::app::*;
use crate::ui::widgets::card;
use gpui_kit::component::h_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

pub(crate) fn section_title(title: &'static str) -> Div {
    div()
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(title)
}

/// A card with a title, as the settings and the run form are made of.
pub(crate) fn section(title: &'static str, p: &Pal) -> Div {
    card(p)
        .px(px(18.))
        .py(px(12.))
        .child(div().pb(px(4.)).child(section_title(title)))
}

pub(super) fn bar(fraction: f64, color: Hsla, p: &Pal) -> Div {
    div().h(px(5.)).w_full().rounded_full().bg(p.border).child(
        div()
            .h_full()
            .rounded_full()
            .bg(color)
            .w(relative(fraction.clamp(0.0, 1.0) as f32)),
    )
}

pub(crate) fn chip(id: &'static str, label: String, active: bool, p: &Pal) -> Stateful<Div> {
    let p = *p;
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
        .child(label)
}

pub(super) fn kv(label: &'static str, value: impl IntoElement, p: &Pal) -> Div {
    h_flex()
        .items_start()
        .gap(px(12.))
        .py(px(5.))
        .child(
            div()
                .flex_none()
                .w(px(110.))
                .text_color(p.muted)
                .child(label),
        )
        .child(div().flex_1().min_w_0().child(value))
}
