//! The Logs tab.

use crate::app::*;
use crate::ui::widgets::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::input::Input;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::*;
use std::ops::Range;
use std::rc::Rc;

impl Portreeve {
    pub(super) fn detail_logs(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal;
        let mono: SharedString = self.cfg.appearance.mono_font.clone().into();
        let Some(detail) = &self.detail else {
            return div().into_any_element();
        };
        let needle = detail.log_filter.read(cx).value().trim().to_lowercase();
        // `None` shows every line; otherwise the indices of the matching ones.
        let matches: Option<Rc<Vec<usize>>> = (!needle.is_empty()).then(|| {
            Rc::new(
                detail
                    .logs
                    .iter()
                    .enumerate()
                    .filter(|(_, (text, _))| text.to_lowercase().contains(&needle))
                    .map(|(i, _)| i)
                    .collect(),
            )
        });
        let total = detail.logs.len();
        let shown = matches.as_ref().map(|m| m.len()).unwrap_or(total);
        let list_matches = matches.clone();

        let toolbar = h_flex()
            .flex_none()
            .h(px(50.))
            .px(px(20.))
            .gap(px(14.))
            .child(
                div().w(px(280.)).child(
                    Input::new(&detail.log_filter)
                        .small()
                        .cleanable(true)
                        .prefix(icon(IconName::ListFilter, 14., p.faint)),
                ),
            )
            .child(
                Switch::new("follow")
                    .small()
                    .checked(detail.follow)
                    .label("Follow")
                    .on_click(cx.listener(|this, on: &bool, _, cx| {
                        if let Some(d) = &mut this.detail {
                            d.follow = *on;
                            if *on {
                                d.log_scroll.scroll_to_bottom();
                            }
                        }
                        cx.notify();
                    })),
            )
            .child(
                Switch::new("timestamps")
                    .small()
                    .checked(detail.timestamps)
                    .label("Timestamps")
                    .on_click(cx.listener(|this, on: &bool, _, cx| {
                        if let Some(d) = &mut this.detail {
                            d.timestamps = *on;
                        }
                        this.start_logs(true, cx);
                        cx.notify();
                    })),
            )
            .child(div().flex_1())
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(p.faint)
                    .child(if matches.is_some() {
                        format!("{shown} of {total} lines")
                    } else {
                        format!("{total} lines")
                    }),
            )
            .child(
                icon_button("copy-logs", IconName::Copy, "Copy shown lines").on_click(cx.listener(
                    move |this, _, window, cx| {
                        let Some(d) = &this.detail else { return };
                        let text: Vec<&str> = match &matches {
                            Some(m) => m
                                .iter()
                                .filter_map(|&i| d.logs.get(i))
                                .map(|l| l.0.as_ref())
                                .collect(),
                            None => d.logs.iter().map(|l| l.0.as_ref()).collect(),
                        };
                        let text = text.join("\n");
                        this.copy(text, "logs", window, cx);
                    },
                )),
            )
            .child(
                icon_button("clear-logs", IconName::Eraser, "Clear view").on_click(cx.listener(
                    |this, _, _, cx| {
                        if let Some(d) = &mut this.detail {
                            d.logs.clear();
                        }
                        cx.notify();
                    },
                )),
            );

        let list: AnyElement = if shown == 0 {
            empty_state(
                &p,
                IconName::ScrollText,
                if total == 0 {
                    "No log output yet"
                } else {
                    "No matching lines"
                },
                if total == 0 {
                    "Output appears here as the container writes it."
                } else {
                    "Try a different filter."
                },
            )
            .into_any_element()
        } else {
            uniform_list(
                "logs",
                shown,
                cx.processor(move |this, range: Range<usize>, _, _| {
                    let pal = this.pal;
                    let Some(d) = &this.detail else {
                        return Vec::new();
                    };
                    range
                        .filter_map(|ix| {
                            let line = match &list_matches {
                                Some(m) => d.logs.get(*m.get(ix)?)?,
                                None => d.logs.get(ix)?,
                            };
                            Some(
                                div()
                                    .h(px(19.))
                                    .px(px(14.))
                                    .whitespace_nowrap()
                                    .text_color(if line.1 { pal.amber } else { pal.text })
                                    .child(line.0.clone()),
                            )
                        })
                        .collect()
                }),
            )
            .track_scroll(&detail.log_scroll)
            .size_full()
            .py(px(8.))
            .into_any_element()
        };

        v_flex()
            .flex_1()
            .min_h_0()
            .child(toolbar)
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
                    .child(list),
            )
            .into_any_element()
    }
}
