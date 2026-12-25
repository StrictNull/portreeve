//! The Inspect tab: everything the engine says about the container.

use crate::app::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::*;
use std::ops::Range;

impl Portreeve {
    pub(super) fn detail_inspect(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal;
        let mono: SharedString = self.cfg.appearance.mono_font.clone().into();
        let Some(detail) = &self.detail else {
            return div().into_any_element();
        };
        let lines = detail.inspect_lines.clone();
        let copy_lines = lines.clone();
        v_flex()
            .flex_1()
            .min_h_0()
            .child(
                h_flex()
                    .flex_none()
                    .h(px(50.))
                    .px(px(20.))
                    .gap(px(8.))
                    .child(
                        div()
                            .text_color(p.muted)
                            .child("Raw inspect data as reported by the engine."),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("copy-inspect")
                            .small()
                            .icon(Icon::new(IconName::Copy))
                            .label("Copy JSON")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                let text = copy_lines
                                    .iter()
                                    .map(|l| l.as_ref())
                                    .collect::<Vec<&str>>()
                                    .join("\n");
                                this.copy(text, "inspect JSON", window, cx);
                            })),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .mx(px(20.))
                    .mb(px(20.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(p.border)
                    .bg(p.card)
                    .overflow_hidden()
                    .font_family(mono)
                    .text_size(px(12.))
                    .child(
                        uniform_list("inspect", lines.len(), move |range: Range<usize>, _, _| {
                            range
                                .map(|ix| {
                                    div()
                                        .h(px(19.))
                                        .px(px(14.))
                                        .whitespace_nowrap()
                                        .child(lines[ix].clone())
                                })
                                .collect()
                        })
                        .track_scroll(&detail.inspect_scroll)
                        .size_full()
                        .py(px(8.)),
                    ),
            )
            .into_any_element()
    }
}
