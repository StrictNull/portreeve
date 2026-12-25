//! The Kubernetes page: the containers that belong to a cluster.

use super::list::{cell, eid, th};
use super::parts::chip;
use crate::app::*;
use crate::ui::widgets::*;
use crate::util;
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::ops::Range;

impl Portreeve {
    fn kube_rows_el(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.pal;
        let snap = self.snap.clone();
        let wide = self.wide();
        let rows: Vec<KRow> = self.k_rows[range].to_vec();
        rows.into_iter()
            .map(|row| {
                let chevron = |open: bool| {
                    icon(
                        if open {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        },
                        14.,
                        p.muted,
                    )
                };
                match row {
                    KRow::Namespace { name, pods } => {
                        let key = format!("ns:{name}");
                        let open = !self.collapsed.contains(&key);
                        self.list_row(eid("kns", &name))
                            .cursor_pointer()
                            .bg(p.card.opacity(0.6))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !this.collapsed.remove(&key) {
                                    this.collapsed.insert(key.clone());
                                }
                                cx.notify();
                            }))
                            .child(chevron(open))
                            .child(icon(IconName::ShipWheel, 15., p.accent))
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(name.clone()))
                            .child(tag("namespace", &p))
                            .child(div().flex_1())
                            .child(
                                div().text_color(p.faint).text_size(px(12.)).child(format!(
                                    "{pods} pod{}",
                                    if pods == 1 { "" } else { "s" }
                                )),
                            )
                            .into_any_element()
                    }
                    KRow::Pod {
                        namespace,
                        name,
                        total,
                        running,
                    } => {
                        let key = format!("pod:{namespace}/{name}");
                        let open = !self.collapsed.contains(&key);
                        let (label, color) = if running == total {
                            ("Running", p.green)
                        } else if running == 0 {
                            ("Stopped", p.faint)
                        } else {
                            ("Degraded", p.amber)
                        };
                        self.list_row(eid("kpod", &key))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !this.collapsed.remove(&key) {
                                    this.collapsed.insert(key.clone());
                                }
                                cx.notify();
                            }))
                            .child(
                                h_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .pl(px(26.))
                                    .gap(px(10.))
                                    .child(chevron(open))
                                    .child(icon(IconName::Boxes, 15., p.muted))
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(name.clone()),
                                    )
                                    .child(tag(format!("{running}/{total} ready"), &p))
                                    .child(div().flex_1()),
                            )
                            // No image cell: a pod's name may run across that column.
                            .child(
                                div()
                                    .flex_none()
                                    .w(px(104.))
                                    .child(h_flex().child(pill(label, color))),
                            )
                            .child(cell(56.))
                            .child(cell(74.))
                            .child(cell(180.))
                            .child(cell(40.))
                            .into_any_element()
                    }
                    KRow::Item(i) => {
                        let c = &snap.containers[i];
                        let stat = self.stats.get(&c.id);
                        let id = c.id.clone();
                        let log_id = c.id.clone();
                        let name = c
                            .k8s
                            .as_ref()
                            .map(|k| k.container.clone())
                            .unwrap_or_default();
                        self.list_row(eid("kc", &c.id))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_detail(id.clone(), DetailTab::Overview, window, cx)
                            }))
                            .child(div().flex_1().min_w_0().pl(px(77.)).truncate().child(name))
                            .when(wide, |d| {
                                d.child(cell(232.).text_color(p.muted).child(c.image.clone()))
                            })
                            .child(div().flex_none().w(px(104.)).child(
                                h_flex().child(pill(c.state.label(), state_color(c.state, &p))),
                            ))
                            .child(cell(56.).text_color(p.muted).child(match stat {
                                Some(s) => format!("{:.1}%", s.cpu),
                                None => "—".into(),
                            }))
                            .child(cell(74.).text_color(p.muted).child(match stat {
                                Some(s) => util::bytes(s.mem as i64),
                                None => "—".into(),
                            }))
                            .child(cell(180.).text_color(p.faint).child(c.status.clone()))
                            .child(
                                h_flex().flex_none().w(px(40.)).justify_end().child(
                                    icon_button(eid("klogs", &c.id), IconName::ScrollText, "Logs")
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            cx.stop_propagation();
                                            this.open_detail(
                                                log_id.clone(),
                                                DetailTab::Logs,
                                                window,
                                                cx,
                                            )
                                        })),
                                ),
                            )
                            .into_any_element()
                    }
                }
            })
            .collect()
    }

    pub fn kubernetes_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal;
        let snap = self.snap.clone();
        let all = snap.kube().count();
        let active = snap.kube().filter(|c| c.state.is_active()).count();
        let filter_chip =
            |id: &'static str, label: String, f: CFilter, this: &Self, cx: &mut Context<Self>| {
                chip(id, label, this.c_filter == f, &p).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.c_filter = f;
                        this.list_scroll.scroll_to_item(0, ScrollStrategy::Top);
                        cx.notify();
                    },
                ))
            };
        v_flex()
            .flex_1()
            .min_h_0()
            .child(
                h_flex()
                    .flex_none()
                    .h(px(50.))
                    .px(px(20.))
                    .gap(px(8.))
                    .child(filter_chip(
                        "k-all",
                        format!("All  {all}"),
                        CFilter::All,
                        self,
                        cx,
                    ))
                    .child(filter_chip(
                        "k-run",
                        format!("Running  {active}"),
                        CFilter::Running,
                        self,
                        cx,
                    ))
                    .child(filter_chip(
                        "k-stop",
                        format!("Stopped  {}", all - active),
                        CFilter::Stopped,
                        self,
                        cx,
                    ))
                    .child(div().flex_1())
                    .child(
                        div().text_size(px(12.)).text_color(p.faint).child(
                            "Pods running on this engine. Kubernetes manages their lifecycle.",
                        ),
                    ),
            )
            .child(
                self.list_header(
                    [
                        Some(th("NAMESPACE / POD / CONTAINER", None)),
                        self.wide().then(|| th("IMAGE", Some(232.))),
                        Some(th("STATE", Some(104.))),
                        Some(th("CPU", Some(56.))),
                        Some(th("MEMORY", Some(74.))),
                        Some(th("STATUS", Some(180.))),
                        Some(th("", Some(40.))),
                    ]
                    .into_iter()
                    .flatten()
                    .collect(),
                ),
            )
            .map(|d| {
                if self.k_rows.is_empty() {
                    d.child(empty_state(
                        &p,
                        IconName::ShipWheel,
                        "No pods",
                        if all == 0 {
                            "No Kubernetes containers on this engine."
                        } else {
                            "Nothing matches the current filter."
                        },
                    ))
                } else {
                    d.child(
                        uniform_list(
                            "kube",
                            self.k_rows.len(),
                            cx.processor(|this, range: Range<usize>, _, cx| {
                                this.kube_rows_el(range, cx)
                            }),
                        )
                        .track_scroll(&self.list_scroll)
                        .flex_1(),
                    )
                }
            })
    }
}
