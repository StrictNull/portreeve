//! Small parts that every page uses.

use crate::app::*;
use crate::engine::CState;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::*;

pub fn icon(name: IconName, size: f32, color: Hsla) -> Icon {
    Icon::new(name).size(px(size)).text_color(color)
}

pub fn card(p: &Pal) -> Div {
    v_flex()
        .bg(p.card)
        .border_1()
        .border_color(p.border)
        .rounded(px(p.radius))
}

/// A small rounded status label with a leading dot.
pub fn pill(label: impl Into<SharedString>, color: Hsla) -> Div {
    h_flex()
        .flex_none()
        .gap(px(6.))
        .px(px(8.))
        .h(px(22.))
        .rounded_full()
        .bg(color.opacity(0.13))
        .text_color(color)
        .text_size(px(11.5))
        .font_weight(FontWeight::MEDIUM)
        .child(div().size(px(6.)).rounded_full().bg(color))
        .child(label.into())
}

/// A plain rounded label without a dot.
pub fn tag(label: impl Into<SharedString>, p: &Pal) -> Div {
    h_flex()
        .flex_none()
        .px(px(7.))
        .h(px(20.))
        .rounded(px(6.))
        .bg(p.hover)
        .border_1()
        .border_color(p.border)
        .text_color(p.muted)
        .text_size(px(11.))
        .child(label.into())
}

pub fn state_color(state: CState, p: &Pal) -> Hsla {
    match state {
        CState::Running => p.green,
        CState::Paused | CState::Restarting => p.amber,
        CState::Dead => p.red,
        // Anything not running is grey, including containers created but never started.
        CState::Created | CState::Exited | CState::Other => p.faint,
    }
}

pub fn icon_button(id: impl Into<ElementId>, name: IconName, tooltip: &'static str) -> Button {
    Button::new(id)
        .ghost()
        .small()
        .icon(Icon::new(name))
        .tooltip(tooltip)
}

pub fn empty_state(p: &Pal, name: IconName, title: &str, hint: &str) -> Div {
    v_flex()
        .flex_1()
        .items_center()
        .justify_center()
        .gap(px(10.))
        .child(
            div()
                .size(px(52.))
                .rounded(px(14.))
                .bg(p.accent_soft)
                .flex()
                .items_center()
                .justify_center()
                .child(icon(name, 24., p.accent)),
        )
        .child(
            div()
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.to_string()),
        )
        .child(div().text_color(p.muted).child(hint.to_string()))
}
