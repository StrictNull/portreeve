//! The Containers page, grouped by project.

use super::list::{cell, eid, th};
use super::parts::chip;
use crate::app::*;
use crate::engine::{CState, ContainerOp, ContainerRow, PruneKind};
use crate::ui::widgets::*;
use crate::util;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::ops::Range;

impl Portreeve {
    pub(super) fn container_actions(
        &self,
        c: &ContainerRow,
        labels: bool,
        cx: &mut Context<Self>,
    ) -> Vec<Button> {
        if c.k8s.is_some() {
            // The kubelet owns these; stopping one here only makes it come back.
            return Vec::new();
        }
        let busy = self.busy.contains(&c.id);
        let mk = |key: &str,
                  name: IconName,
                  tip: &'static str,
                  op: ContainerOp,
                  cx: &mut Context<Self>| {
            let id = c.id.clone();
            let cname = c.name.clone();
            let b = Button::new(eid(key, &c.id))
                .small()
                .icon(Icon::new(name))
                .disabled(busy)
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.request(
                        Act::Container {
                            id: id.clone(),
                            name: cname.clone(),
                            op,
                        },
                        window,
                        cx,
                    )
                }));
            if labels {
                b.label(tip)
            } else {
                b.ghost().tooltip(tip)
            }
        };
        let mut out = Vec::new();
        match c.state {
            CState::Running | CState::Restarting => {
                out.push(mk("stop", IconName::Square, "Stop", ContainerOp::Stop, cx).loading(busy));
                out.push(mk(
                    "restart",
                    IconName::RotateCw,
                    "Restart",
                    ContainerOp::Restart,
                    cx,
                ));
                if labels {
                    out.push(mk(
                        "pause",
                        IconName::Pause,
                        "Pause",
                        ContainerOp::Pause,
                        cx,
                    ));
                    out.push(mk("kill", IconName::Zap, "Kill", ContainerOp::Kill, cx));
                }
            }
            CState::Paused => {
                out.push(
                    mk("resume", IconName::Play, "Resume", ContainerOp::Unpause, cx).loading(busy),
                );
                out.push(mk("stop", IconName::Square, "Stop", ContainerOp::Stop, cx));
            }
            _ => {
                out.push(
                    mk("start", IconName::Play, "Start", ContainerOp::Start, cx).loading(busy),
                );
            }
        }
        out.push(mk(
            "remove",
            IconName::Trash,
            "Remove",
            ContainerOp::Remove,
            cx,
        ));
        out
    }

    fn container_rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.pal;
        let snap = self.snap.clone();
        let grouped = self.cfg.general.group_by_project;
        let wide = self.wide();
        let rows: Vec<CRow> = self.c_rows[range].to_vec();
        rows.into_iter()
            .map(|row| match row {
                CRow::Group {
                    project,
                    total,
                    running,
                } => {
                    let open = !self.collapsed.contains(&project);
                    let toggle = project.clone();
                    let logs_project = project.clone();
                    // The file the project came from, when it is on this machine.
                    let compose_file = snap
                        .containers
                        .iter()
                        .filter(|c| c.project.as_deref() == Some(project.as_str()))
                        .find_map(|c| c.compose_file.clone())
                        .map(std::path::PathBuf::from)
                        .filter(|file| file.exists());
                    let compose_project = project.clone();
                    let group_btn = |key: &str,
                                     name: IconName,
                                     tip: &'static str,
                                     op: ContainerOp,
                                     cx: &mut Context<Self>| {
                        let project = project.clone();
                        Button::new(eid(key, &project))
                            .ghost()
                            .small()
                            .icon(Icon::new(name))
                            .tooltip(tip)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.request(
                                    Act::Project {
                                        project: project.clone(),
                                        op,
                                    },
                                    window,
                                    cx,
                                )
                            }))
                    };
                    self.list_row(eid("group", &project))
                        .cursor_pointer()
                        .bg(p.card.opacity(0.6))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.collapsed.remove(&toggle) {
                                this.collapsed.insert(toggle.clone());
                            }
                            cx.notify();
                        }))
                        .child(icon(
                            if open {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            },
                            14.,
                            p.muted,
                        ))
                        .child(icon(IconName::Layers, 15., p.accent))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(project.clone()),
                        )
                        .child(tag(format!("{running}/{total} running"), &p))
                        .child(div().flex_1())
                        .child(
                            h_flex()
                                .gap(px(2.))
                                .child(
                                    icon_button(
                                        eid("glogs", &project),
                                        IconName::ScrollText,
                                        "Logs of the whole project",
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, window, cx| {
                                            cx.stop_propagation();
                                            this.open_project_logs(logs_project.clone(), window, cx)
                                        },
                                    )),
                                )
                                .when_some(compose_file, |d, file| {
                                    d.child(
                                        icon_button(
                                            eid("gcompose", &project),
                                            IconName::FileCode,
                                            "Compose file: update, up or down",
                                        )
                                        .on_click(
                                            cx.listener(move |this, _, window, cx| {
                                                cx.stop_propagation();
                                                this.open_compose(
                                                    file.clone(),
                                                    Some(compose_project.clone()),
                                                    window,
                                                    cx,
                                                )
                                            }),
                                        ),
                                    )
                                })
                                .child(group_btn(
                                    "gstart",
                                    IconName::Play,
                                    "Start all",
                                    ContainerOp::Start,
                                    cx,
                                ))
                                .child(group_btn(
                                    "gstop",
                                    IconName::Square,
                                    "Stop all",
                                    ContainerOp::Stop,
                                    cx,
                                ))
                                .child(group_btn(
                                    "grestart",
                                    IconName::RotateCw,
                                    "Restart all",
                                    ContainerOp::Restart,
                                    cx,
                                ))
                                .child(group_btn(
                                    "gremove",
                                    IconName::Trash,
                                    "Remove all",
                                    ContainerOp::Remove,
                                    cx,
                                )),
                        )
                        .into_any_element()
                }
                CRow::Item(i) => {
                    let c = &snap.containers[i];
                    let stat = self.stats.get(&c.id);
                    let id = c.id.clone();
                    let log_id = c.id.clone();
                    let color = state_color(c.state, &p);
                    let indent = grouped && c.project.is_some();
                    self.list_row(eid("c", &c.id))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_detail(id.clone(), DetailTab::Overview, window, cx)
                        }))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .when(indent, |d| d.pl(px(26.)))
                                .child(
                                    div()
                                        .truncate()
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(c.name.clone()),
                                )
                                .when(!self.cfg.appearance.compact, |d| {
                                    d.child(
                                        div()
                                            .truncate()
                                            .text_size(px(11.))
                                            .text_color(p.faint)
                                            // Without an image column, the image goes here.
                                            .child(if wide {
                                                c.short_id().to_string()
                                            } else {
                                                c.image.clone()
                                            }),
                                    )
                                }),
                        )
                        .when(wide, |d| {
                            d.child(
                                cell(230.).text_color(p.muted).child(
                                    h_flex()
                                        .gap(px(6.))
                                        .child(div().truncate().child(c.image.clone()))
                                        .when(self.outdated.contains(&c.image), |d| {
                                            d.child(icon(IconName::CircleArrowUp, 13., p.accent))
                                        }),
                                ),
                            )
                        })
                        .child(
                            div()
                                .flex_none()
                                .w(px(104.))
                                .child(h_flex().child(pill(c.state.label(), color))),
                        )
                        .child(cell(100.).text_color(p.muted).child(c.ports_label()))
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
                            h_flex()
                                .flex_none()
                                .w(px(124.))
                                .justify_end()
                                .gap(px(2.))
                                .children(self.container_actions(c, false, cx))
                                .child(
                                    icon_button(eid("logs", &c.id), IconName::ScrollText, "Logs")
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
            })
            .collect()
    }

    pub fn containers_page(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        if self.detail.is_some() {
            return self.detail_page(window, cx).into_any_element();
        }
        let p = self.pal;
        let snap = self.snap.clone();
        let all = snap.plain().count();
        let active = snap.plain().filter(|c| c.state.is_active()).count();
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
        let grouped = self.cfg.general.group_by_project;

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
                        "f-all",
                        format!("All  {all}"),
                        CFilter::All,
                        self,
                        cx,
                    ))
                    .child(filter_chip(
                        "f-run",
                        format!("Running  {active}"),
                        CFilter::Running,
                        self,
                        cx,
                    ))
                    .child(filter_chip(
                        "f-stop",
                        format!("Stopped  {}", all - active),
                        CFilter::Stopped,
                        self,
                        cx,
                    ))
                    .child(div().flex_1())
                    .child(
                        chip("f-group", "Group by project".into(), grouped, &p).on_click(
                            cx.listener(|this, _, window, cx| {
                                this.set_cfg(
                                    |c| c.general.group_by_project = !c.general.group_by_project,
                                    window,
                                    cx,
                                )
                            }),
                        ),
                    )
                    .child(self.prune_button(PruneKind::Containers, "Remove stopped", cx))
                    .child(
                        Button::new("open-compose")
                            .small()
                            .icon(Icon::new(IconName::FileCode))
                            .label("Compose")
                            .tooltip("Bring up a project from a compose file")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.pick_compose_file(window, cx)
                            })),
                    )
                    .child(
                        Button::new("new-container")
                            .small()
                            .primary()
                            .icon(Icon::new(IconName::Plus))
                            .label("Run")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_run_form(None, window, cx)
                            })),
                    ),
            )
            .child(
                self.list_header(
                    [
                        Some(th("NAME", None)),
                        self.wide().then(|| th("IMAGE", Some(230.))),
                        Some(th("STATE", Some(104.))),
                        Some(th("PORTS", Some(100.))),
                        Some(th("CPU", Some(56.))),
                        Some(th("MEMORY", Some(74.))),
                        Some(th("STATUS", Some(180.))),
                        Some(th("", Some(124.))),
                    ]
                    .into_iter()
                    .flatten()
                    .collect(),
                ),
            )
            .map(|d| {
                if self.c_rows.is_empty() {
                    d.child(empty_state(
                        &p,
                        IconName::Container,
                        "No containers",
                        if all == 0 {
                            "Containers you create will show up here."
                        } else {
                            "Nothing matches the current filter."
                        },
                    ))
                } else {
                    d.child(
                        uniform_list(
                            "containers",
                            self.c_rows.len(),
                            cx.processor(|this, range: Range<usize>, _, cx| {
                                this.container_rows(range, cx)
                            }),
                        )
                        .track_scroll(&self.list_scroll)
                        .flex_1(),
                    )
                }
            })
            .into_any_element()
    }
}
