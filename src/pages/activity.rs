//! The Activity page: use over the last minutes, and what explains each spike.

use crate::activity::{History, Spike, Summary, WINDOW_SECS, investigate, now};
use crate::app::*;
use crate::engine::{self, CState, StatSample};
use crate::ui::widgets::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

fn since(t: f64) -> String {
    let secs = (now() - t).max(0.) as u64;
    match secs {
        0..=59 => format!("{secs}s ago"),
        _ => format!("{} min ago", secs / 60),
    }
}

impl Portreeve {
    /// Adds a batch of readings to the history and looks into any new spikes.
    pub fn record_stats(&mut self, batch: &[(String, StatSample)], cx: &mut Context<Self>) {
        let t = now();
        for (id, sample) in batch {
            let Some(spike_t) = self.history.entry(id.clone()).or_default().push(t, sample) else {
                continue;
            };
            let Some(docker) = self.docker() else {
                continue;
            };
            let net = self.history[id].spikes.last().map_or((0, 0), |s| s.net);
            let id = id.clone();
            cx.spawn(async move |this, cx| {
                let why = io(investigate(docker, id.clone(), spike_t, net)).await;
                this.update(cx, |this, cx| {
                    if let Some(spike) = this
                        .history
                        .get_mut(&id)
                        .and_then(|h| h.spikes.iter_mut().find(|s| s.t == spike_t))
                    {
                        spike.why = Some(why);
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
    }

    pub fn activity_page(&mut self, _cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal;
        let snap = self.snap.clone();
        let t_now = now();
        let mut rows: Vec<(&engine::ContainerRow, &History, Summary)> = snap
            .containers
            .iter()
            .filter(|c| c.k8s.is_none())
            .filter_map(|c| {
                let h = self.history.get(&c.id)?;
                Some((c, h, h.summary()?))
            })
            .collect();
        // Running first, then whatever peaked highest.
        rows.sort_by(|a, b| {
            (b.0.state == CState::Running)
                .cmp(&(a.0.state == CState::Running))
                .then(b.2.cpu_max.total_cmp(&a.2.cpu_max))
        });

        let stat = |label: &'static str, value: String| {
            v_flex()
                .flex_none()
                .w(px(86.))
                .child(div().text_size(px(11.)).text_color(p.faint).child(label))
                .child(div().font_weight(FontWeight::MEDIUM).child(value))
        };

        let cards: Vec<AnyElement> = rows
            .into_iter()
            .map(|(c, h, sum)| {
                let now_cpu = self.stats.get(&c.id).map(|s| s.cpu);
                // The chart spans the history there is (at least two minutes), up to
                // the full window, so a short history is not squeezed into a corner.
                let span = h.samples.front().map_or(WINDOW_SECS, |first| {
                    (t_now - first.t).clamp(120., WINDOW_SECS)
                });
                let points: Vec<(f32, f32)> = h
                    .samples
                    .iter()
                    .map(|s| (((s.t - (t_now - span)) / span) as f32, s.cpu as f32))
                    .collect();
                let marks: Vec<(f32, f32)> = h
                    .spikes
                    .iter()
                    .filter(|s| t_now - s.t <= span)
                    .map(|s| (((s.t - (t_now - span)) / span) as f32, s.peak as f32))
                    .collect();
                let top = (sum.cpu_max as f32).max(10.);
                let (line, mark) = (p.accent, p.amber);
                let chart = canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        let (w, hgt) =
                            (f32::from(bounds.size.width), f32::from(bounds.size.height));
                        let at = |x: f32, cpu: f32| {
                            bounds.origin
                                + point(
                                    px(x.clamp(0., 1.) * w),
                                    px(hgt - 2. - (cpu / top) * (hgt - 6.)),
                                )
                        };
                        let mut path = PathBuilder::stroke(px(1.4));
                        for (ix, (x, cpu)) in points.iter().enumerate() {
                            if ix == 0 {
                                path.move_to(at(*x, *cpu));
                            } else {
                                path.line_to(at(*x, *cpu));
                            }
                        }
                        if points.len() > 1 {
                            if let Ok(path) = path.build() {
                                window.paint_path(path, line);
                            }
                        }
                        for (x, cpu) in &marks {
                            let c = at(*x, *cpu);
                            window.paint_quad(
                                fill(
                                    Bounds::new(c - point(px(3.), px(3.)), size(px(6.), px(6.))),
                                    mark,
                                )
                                .corner_radii(px(3.)),
                            );
                        }
                    },
                )
                .w_full()
                .h(px(48.));

                let recent: Vec<&Spike> = h.spikes.iter().rev().take(4).collect();
                card(&p)
                    .p(px(14.))
                    .gap(px(10.))
                    .child(
                        h_flex()
                            .gap(px(10.))
                            .child(
                                div()
                                    .flex_none()
                                    .size(px(8.))
                                    .rounded_full()
                                    .bg(state_color(c.state, &p)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(c.display_name().to_string()),
                            )
                            .child(stat(
                                "CPU NOW",
                                now_cpu.map_or("—".into(), |v| format!("{v:.1}%")),
                            ))
                            .child(stat("LOWEST", format!("{:.1}%", sum.cpu_min)))
                            .child(stat("AVERAGE", format!("{:.1}%", sum.cpu_avg)))
                            .child(stat("HIGHEST", format!("{:.1}%", sum.cpu_max)))
                            .child(
                                stat(
                                    "MEMORY",
                                    format!(
                                        "{} – {}",
                                        crate::util::bytes(sum.mem_min as i64),
                                        crate::util::bytes(sum.mem_max as i64)
                                    ),
                                )
                                .w(px(150.)),
                            )
                            .child(stat("SPIKES", h.spikes.len().to_string()).w(px(54.))),
                    )
                    .child(chart)
                    .when(!recent.is_empty(), |d| {
                        d.child(v_flex().gap(px(6.)).children(recent.into_iter().map(|s| {
                            h_flex()
                                .items_start()
                                .gap(px(10.))
                                .text_size(px(12.))
                                .child(div().flex_none().pt(px(2.)).child(icon(
                                    IconName::Zap,
                                    12.,
                                    p.amber,
                                )))
                                .child(div().flex_none().w(px(150.)).text_color(p.muted).child(
                                    format!(
                                        "{} · {:.0}% (usually {:.1}%)",
                                        since(s.t),
                                        s.peak,
                                        s.usual
                                    ),
                                ))
                                .child(v_flex().flex_1().min_w_0().gap(px(2.)).map(
                                    |d| match &s.why {
                                        None => d.child(
                                            div().text_color(p.faint).child("Looking into it…"),
                                        ),
                                        Some(why) => d.children(
                                            why.iter().map(|line| div().child(line.clone())),
                                        ),
                                    },
                                ))
                        })))
                    })
                    .into_any_element()
            })
            .collect();

        v_flex()
            .flex_1()
            .min_h_0()
            .child(
                h_flex()
                    .flex_none()
                    .h(px(50.))
                    .px(px(20.))
                    .text_size(px(12.))
                    .text_color(p.faint)
                    .child(
                        "CPU and memory over the last 15 minutes while Portreeve has been open. \
                         Amber dots are spikes, listed with what coincided with them.",
                    ),
            )
            .map(|d| {
                if !self.cfg.general.live_stats {
                    d.child(empty_state(
                        &p,
                        IconName::Activity,
                        "Live stats are off",
                        "Turn on live stats in Settings to record activity.",
                    ))
                } else if cards.is_empty() {
                    d.child(empty_state(
                        &p,
                        IconName::Activity,
                        "Nothing recorded yet",
                        "Readings appear here once a container is running.",
                    ))
                } else {
                    d.child(
                        v_flex()
                            .id("activity")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .px(px(20.))
                            .pb(px(20.))
                            .gap(px(12.))
                            .children(cards),
                    )
                }
            })
    }
}
