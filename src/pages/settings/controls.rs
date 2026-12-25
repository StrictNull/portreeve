//! The rows of the Settings page: a label with a switch or a choice.

use crate::app::*;
use crate::config::Config;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl Portreeve {
    pub(super) fn setting(
        &self,
        title: &'static str,
        hint: &'static str,
        control: impl IntoElement,
    ) -> Div {
        let p = self.pal;
        h_flex()
            .py(px(10.))
            .gap(px(16.))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(div().child(title))
                    .child(div().text_size(px(12.)).text_color(p.faint).child(hint)),
            )
            .child(div().flex_none().child(control))
    }

    pub(super) fn toggle(
        &self,
        id: &'static str,
        value: bool,
        set: fn(&mut Config, bool),
        cx: &mut Context<Self>,
    ) -> Switch {
        Switch::new(id)
            .checked(value)
            .on_click(cx.listener(move |this, on: &bool, window, cx| {
                let on = *on;
                this.set_cfg(|c| set(c, on), window, cx)
            }))
    }

    /// A row of mutually exclusive choices.
    pub(super) fn choice<T: Copy + PartialEq + 'static>(
        &self,
        id: &'static str,
        options: &[(T, &'static str)],
        current: T,
        set: fn(&mut Config, T),
        cx: &mut Context<Self>,
    ) -> Div {
        let p = self.pal;
        h_flex()
            .p(px(3.))
            .gap(px(2.))
            .rounded(px(9.))
            .bg(p.bg)
            .border_1()
            .border_color(p.border)
            .children(options.iter().enumerate().map(|(ix, (value, label))| {
                let value = *value;
                let active = value == current;
                h_flex()
                    .id((id, ix))
                    .h(px(26.))
                    .px(px(10.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .map(|d| {
                        if active {
                            d.bg(p.accent_soft)
                                .text_color(p.text)
                                .font_weight(FontWeight::MEDIUM)
                        } else {
                            d.text_color(p.muted).hover(|s| s.text_color(p.text))
                        }
                    })
                    .child(*label)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.set_cfg(|c| set(c, value), window, cx)
                    }))
            }))
    }
}
