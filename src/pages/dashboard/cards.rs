//! The cards on the dashboard: counts, use, running containers, the engine and cleaning up.

use crate::app::*;
use crate::engine::{CState, ContainerRow, PruneKind};
use crate::pages::list::eid;
use crate::pages::parts::{bar, kv, section_title};
use crate::ui::widgets::*;
use crate::util;
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl Portreeve {
    fn stat_card(
        &self,
        page: Page,
        name: IconName,
        value: String,
        sub: String,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = self.pal;
        card(&p)
            .id(eid("stat", page.title()))
            .flex_1()
            .min_w(px(170.))
            .p(px(16.))
            .gap(px(12.))
            .cursor_pointer()
            .hover(|s| s.border_color(p.accent.opacity(0.5)))
            .on_click(cx.listener(move |this, _, window, cx| this.go(page, window, cx)))
            .child(
                h_flex()
                    .gap(px(10.))
                    .child(
                        div()
                            .size(px(32.))
                            .rounded(px(9.))
                            .bg(p.accent_soft)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon(name, 16., p.accent)),
                    )
                    .child(div().text_color(p.muted).child(page.title())),
            )
            .child(
                v_flex()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(26.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(value),
                    )
                    .child(div().text_size(px(12.)).text_color(p.faint).child(sub)),
            )
    }

    /// How many there are of everything.
    pub(super) fn counts_card(&self, cx: &mut Context<Self>) -> Div {
        let snap = &self.snap;
        let unused_volumes = snap.volumes.iter().filter(|v| v.in_use == 0).count();
        h_flex()
            .gap(px(16.))
            .flex_wrap()
            .child(self.stat_card(
                Page::Containers,
                IconName::Container,
                snap.plain().count().to_string(),
                {
                    let up = snap.plain().filter(|c| c.state == CState::Running).count();
                    format!("{up} running · {} stopped", snap.plain().count() - up)
                },
                cx,
            ))
            .child(self.stat_card(
                Page::Images,
                IconName::Layers,
                snap.images.len().to_string(),
                format!("{} on disk", util::bytes(snap.image_bytes())),
                cx,
            ))
            .child(self.stat_card(
                Page::Volumes,
                IconName::HardDrive,
                snap.volumes.len().to_string(),
                format!("{} in use", snap.volumes.len() - unused_volumes),
                cx,
            ))
            .child(self.stat_card(
                Page::Networks,
                IconName::Network,
                snap.networks.len().to_string(),
                format!(
                    "{} user-defined",
                    snap.networks.iter().filter(|n| !n.builtin).count()
                ),
                cx,
            ))
    }

    /// Processor, memory and disk, side by side.
    pub(super) fn usage_card(&self) -> Div {
        let p = self.pal;
        let ConnState::Connected(conn) = &self.conn else {
            return div();
        };
        let info = &conn.info;
        let (total_cpu, total_mem) = self.total_use();
        let cpu_capacity = (info.cpus.max(1) as f64) * 100.0;
        let cpu_fraction = total_cpu / cpu_capacity;
        let mem_fraction = if info.mem_total > 0 {
            total_mem as f64 / info.mem_total as f64
        } else {
            0.0
        };
        let load_color = |f: f64| {
            if f > 0.9 {
                p.red
            } else if f > 0.7 {
                p.amber
            } else {
                p.accent
            }
        };
        let cpu_meter = meter(
            IconName::Cpu,
            "CPU",
            format!("{:.1}%", cpu_fraction * 100.0),
            format!("{} CPUs", info.cpus),
            bar(cpu_fraction, load_color(cpu_fraction), &p),
            &p,
        );
        let mem_meter = meter(
            IconName::MemoryStick,
            "Memory",
            util::bytes(total_mem as i64),
            format!("of {}", util::bytes(info.mem_total)),
            bar(mem_fraction, load_color(mem_fraction), &p),
            &p,
        );
        let disk_meter = match self.disk {
            None => meter(
                IconName::HardDrive,
                "Disk",
                "—".into(),
                "Measuring…".into(),
                bar(0.0, p.accent, &p),
                &p,
            ),
            Some(disk) => {
                let total = disk.total().max(1) as f32;
                let parts = [
                    (disk.images, p.accent),
                    (disk.containers, p.blue),
                    (disk.volumes, p.green),
                    (disk.build_cache, p.amber),
                ];
                meter(
                    IconName::HardDrive,
                    "Disk",
                    util::bytes(disk.total()),
                    format!(
                        "images {} · cache {} · {} reclaimable",
                        util::bytes(disk.images),
                        util::bytes(disk.build_cache),
                        util::bytes(disk.reclaimable)
                    ),
                    h_flex()
                        .h(px(5.))
                        .w_full()
                        .gap(px(2.))
                        .rounded_full()
                        .overflow_hidden()
                        .bg(p.border)
                        .children(parts.iter().filter(|(size, _)| *size > 0).map(
                            |(size, color)| {
                                div().h_full().bg(*color).w(relative(*size as f32 / total))
                            },
                        )),
                    &p,
                )
            }
        };
        h_flex()
            .gap(px(16.))
            .flex_wrap()
            .child(cpu_meter)
            .child(mem_meter)
            .child(disk_meter)
    }

    /// Processor in percent and memory in bytes, over all containers.
    fn total_use(&self) -> (f64, u64) {
        // An empty float sum is -0.0, which would print as "-0.0%".
        let total_cpu: f64 = self.stats.values().map(|s| s.cpu).sum::<f64>().max(0.0) + 0.0;
        let total_mem: u64 = self.stats.values().map(|s| s.mem).sum();
        (total_cpu, total_mem)
    }

    /// The running containers, busiest first.
    pub(super) fn running_card(&self, cx: &mut Context<Self>) -> Div {
        let p = self.pal;
        let snap = &self.snap;
        let ConnState::Connected(conn) = &self.conn else {
            return div();
        };
        let info = &conn.info;
        let (total_cpu, total_mem) = self.total_use();
        let cpu_capacity = (info.cpus.max(1) as f64) * 100.0;
        let mut active: Vec<&ContainerRow> = snap
            .containers
            .iter()
            .filter(|c| c.state == CState::Running)
            .collect();
        active.sort_by(|a, b| {
            let cpu = |c: &ContainerRow| self.stats.get(&c.id).map(|s| s.cpu).unwrap_or(0.0);
            cpu(b)
                .partial_cmp(&cpu(a))
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        card(&p)
            .flex_1()
            .min_w(px(380.))
            .child(
                h_flex()
                    .px(px(16.))
                    .h(px(46.))
                    .border_b_1()
                    .border_color(p.border)
                    .child(section_title("Running containers"))
                    .child(div().flex_1())
                    .child(div().text_size(px(12.)).text_color(p.faint).child(format!(
                        "{total_cpu:.1}% CPU · {}",
                        util::bytes(total_mem as i64)
                    ))),
            )
            .map(|d| {
                if active.is_empty() {
                    d.child(
                        div()
                            .p(px(24.))
                            .text_color(p.muted)
                            .child("Nothing is running right now."),
                    )
                } else {
                    d.children(
                        active
                            .iter()
                            .take(8)
                            .map(|c| self.running_row(c, cpu_capacity, cx)),
                    )
                }
            })
    }

    fn running_row(
        &self,
        c: &ContainerRow,
        cpu_capacity: f64,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let p = self.pal;

        let stat = self.stats.get(&c.id).copied();
        let id = c.id.clone();
        h_flex()
            .id(eid("dash", &c.id))
            .px(px(16.))
            .h(px(48.))
            .gap(px(14.))
            .border_b_1()
            .border_color(p.border.opacity(0.5))
            .cursor_pointer()
            .hover(|s| s.bg(p.hover.opacity(0.6)))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_detail(id.clone(), DetailTab::Overview, window, cx)
            }))
            .child(div().flex_none().size(px(7.)).rounded_full().bg(p.green))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(c.display_name()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.))
                            .text_color(p.faint)
                            .child(c.image.clone()),
                    ),
            )
            .child(
                v_flex()
                    .flex_none()
                    .w(px(120.))
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(p.muted)
                            .child(match stat {
                                Some(s) => format!("CPU {:.1}%", s.cpu),
                                None => "CPU —".into(),
                            }),
                    )
                    .child(bar(
                        stat.map(|s| s.cpu / cpu_capacity).unwrap_or(0.0),
                        p.accent,
                        &p,
                    )),
            )
            .child(
                v_flex()
                    .flex_none()
                    .w(px(120.))
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(p.muted)
                            .child(match stat {
                                Some(s) => {
                                    format!("Mem {}", util::bytes(s.mem as i64))
                                }
                                None => "Mem —".into(),
                            }),
                    )
                    .child(bar(
                        stat.filter(|s| s.mem_limit > 0)
                            .map(|s| s.mem as f64 / s.mem_limit as f64)
                            .unwrap_or(0.0),
                        p.accent,
                        &p,
                    )),
            )
    }

    pub(super) fn engine_card(&self) -> Div {
        let p = self.pal;
        let ConnState::Connected(conn) = &self.conn else {
            return div();
        };
        let info = &conn.info;
        card(&p)
            .flex_none()
            .w(px(340.))
            .p(px(16.))
            .gap(px(2.))
            .child(
                h_flex()
                    .pb(px(8.))
                    .gap(px(8.))
                    .child(section_title("Engine"))
                    .child(div().flex_1())
                    .child(pill("Connected", p.green)),
            )
            .child(kv("Profile", info.profile.clone(), &p))
            .child(kv("Engine", info.flavor.clone(), &p))
            .child(kv(
                "Version",
                format!("{} (API {})", info.version, info.api_version),
                &p,
            ))
            .child(kv(
                "Host",
                format!("{} · {}/{}", info.operating_system, info.os, info.arch),
                &p,
            ))
            .child(kv(
                "Resources",
                format!("{} CPUs · {}", info.cpus, util::bytes(info.mem_total)),
                &p,
            ))
            .child(kv("Storage", info.storage_driver.clone(), &p))
            .child(kv(
                "Endpoint",
                div()
                    .text_size(px(12.))
                    .text_color(p.muted)
                    .child(info.endpoint.clone()),
                &p,
            ))
    }

    pub(super) fn cleanup_card(&self, cx: &mut Context<Self>) -> Div {
        let p = self.pal;
        let snap = &self.snap;
        let unused_images = snap.images.iter().filter(|i| i.in_use == 0).count();
        let unused_volumes = snap.volumes.iter().filter(|v| v.in_use == 0).count();
        card(&p)
            .p(px(16.))
            .gap(px(12.))
            .child(h_flex().gap(px(8.)).child(section_title("Clean up")).child(
                div().text_color(p.faint).text_size(px(12.)).child(format!(
                    "{unused_images} unused images · {unused_volumes} unused volumes"
                )),
            ))
            .child(
                h_flex()
                    .gap(px(8.))
                    .flex_wrap()
                    .child(self.prune_button(PruneKind::Containers, "Stopped containers", cx))
                    .child(self.prune_button(PruneKind::Images, "Unused images", cx))
                    .child(self.prune_button(PruneKind::Volumes, "Unused volumes", cx))
                    .child(self.prune_button(PruneKind::Networks, "Unused networks", cx)),
            )
    }
}

/// One line of text over one bar. All the same height.
fn meter(
    name: IconName,
    title: &'static str,
    value: String,
    sub: String,
    gauge: Div,
    p: &Pal,
) -> Div {
    card(p)
        .flex_1()
        .min_w(px(220.))
        .h(px(64.))
        .px(px(14.))
        .justify_center()
        .gap(px(10.))
        .child(
            h_flex()
                .gap(px(8.))
                .child(icon(name, 14., p.muted))
                .child(div().text_color(p.muted).child(title))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(value))
                .child(div().flex_1())
                .child(
                    div()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(p.faint)
                        .child(sub),
                ),
        )
        .child(gauge)
}
