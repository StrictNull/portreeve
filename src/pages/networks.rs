//! The Networks page.

use super::list::{cell, eid, th};
use crate::app::*;
use crate::engine::PruneKind;
use crate::ui::widgets::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::{Disableable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::ops::Range;

impl Portreeve {
    fn network_rows_el(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.pal;
        let snap = self.snap.clone();
        let mono: SharedString = self.cfg.appearance.mono_font.clone().into();
        self.network_rows[range]
            .to_vec()
            .into_iter()
            .map(|i| {
                let n = &snap.networks[i];
                let id = n.id.clone();
                let name = n.name.clone();
                let locked = n.builtin || n.in_use > 0;
                self.list_row(eid("net", &n.id))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(8.))
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(n.name.clone()),
                            )
                            .when(n.builtin, |d| d.child(tag("built-in", &p))),
                    )
                    .child(cell(100.).text_color(p.muted).child(n.driver.clone()))
                    .child(cell(80.).text_color(p.muted).child(n.scope.clone()))
                    .child(
                        cell(160.)
                            .font_family(mono.clone())
                            .text_size(px(12.))
                            .text_color(p.muted)
                            .child(n.subnet.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(px(110.))
                            .child(h_flex().child(if n.in_use > 0 {
                                pill(format!("In use · {}", n.in_use), p.green)
                            } else {
                                pill("Unused", p.faint)
                            })),
                    )
                    .child(
                        h_flex().flex_none().w(px(40.)).justify_end().child(
                            icon_button(
                                eid("net-rm", &n.id),
                                IconName::Trash,
                                if n.builtin {
                                    "Built-in networks cannot be removed"
                                } else if n.in_use > 0 {
                                    "In use by a container"
                                } else {
                                    "Remove"
                                },
                            )
                            .disabled(locked)
                            .loading(self.busy.contains(&n.id))
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    this.request(
                                        Act::RemoveNetwork {
                                            id: id.clone(),
                                            name: name.clone(),
                                        },
                                        window,
                                        cx,
                                    )
                                },
                            )),
                        ),
                    )
                    .into_any_element()
            })
            .collect()
    }

    pub fn networks_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal;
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
                            .flex_1()
                            .text_color(p.muted)
                            .child(format!("{} networks", self.snap.networks.len())),
                    )
                    .child(self.prune_button(PruneKind::Networks, "Remove unused", cx)),
            )
            .child(self.list_header(vec![
                th("NAME", None),
                th("DRIVER", Some(100.)),
                th("SCOPE", Some(80.)),
                th("SUBNET", Some(160.)),
                th("STATUS", Some(110.)),
                th("", Some(40.)),
            ]))
            .map(|d| {
                if self.network_rows.is_empty() {
                    d.child(empty_state(
                        &p,
                        IconName::Network,
                        "No networks",
                        "Nothing matches the current search.",
                    ))
                } else {
                    d.child(
                        uniform_list(
                            "networks",
                            self.network_rows.len(),
                            cx.processor(|this, range: Range<usize>, _, cx| {
                                this.network_rows_el(range, cx)
                            }),
                        )
                        .track_scroll(&self.list_scroll)
                        .flex_1(),
                    )
                }
            })
    }
}
