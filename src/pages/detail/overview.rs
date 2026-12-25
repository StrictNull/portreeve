//! The Overview tab: use, ports, mounts, environment and health.

use crate::app::*;
use crate::engine::{CState, ContainerRow};
use crate::pages::parts::{bar, kv, section_title};
use crate::ui::widgets::*;
use crate::util;
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::Value;

fn jstr<'a>(v: &'a Value, pointer: &str) -> &'a str {
    v.pointer(pointer).and_then(Value::as_str).unwrap_or("")
}

impl Portreeve {
    pub(super) fn detail_overview(
        &self,
        c: &ContainerRow,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = self.pal;
        let mono: SharedString = self.cfg.appearance.mono_font.clone().into();
        let Some(detail) = &self.detail else {
            return div().into_any_element();
        };
        let empty = Value::Null;
        let v = detail.inspect.as_ref().unwrap_or(&empty);
        let panel = |title: &'static str| {
            card(&p)
                .flex_1()
                .min_w(px(360.))
                .p(px(16.))
                .gap(px(2.))
                .child(div().pb(px(8.)).child(section_title(title)))
        };
        let none = |text: &'static str| div().py(px(4.)).text_color(p.faint).child(text);

        let command = {
            let mut parts: Vec<String> = Vec::new();
            let path = jstr(v, "/Path");
            if !path.is_empty() {
                parts.push(path.to_string());
            }
            if let Some(args) = v.pointer("/Args").and_then(Value::as_array) {
                parts.extend(args.iter().filter_map(|a| a.as_str().map(str::to_string)));
            }
            parts.join(" ")
        };
        let restart = jstr(v, "/HostConfig/RestartPolicy/Name");

        let details = panel("Details")
            .child(kv("Image", c.image.clone(), &p))
            .child(kv(
                "Command",
                div()
                    .font_family(mono.clone())
                    .text_size(px(12.))
                    .child(command),
                &p,
            ))
            .child(kv("Created", util::ago(c.created), &p))
            .child(kv("Status", c.status.clone(), &p))
            .child(kv(
                "Restart policy",
                if restart.is_empty() {
                    "no".to_string()
                } else {
                    restart.to_string()
                },
                &p,
            ))
            .when_some(c.project.clone(), |d, project| {
                d.child(kv("Project", project, &p))
            })
            .child(kv("Platform", jstr(v, "/Platform").to_string(), &p));

        let stat = self.stats.get(&c.id).copied();
        let cpus = match &self.conn {
            ConnState::Connected(conn) => conn.info.cpus.max(1) as f64,
            _ => 1.0,
        };
        let resources = panel("Resources").map(|d| match stat {
            None => d.child(none(if c.state == CState::Running {
                "Waiting for the first sample…"
            } else {
                "Statistics are available while the container runs."
            })),
            Some(s) => d
                .child(
                    v_flex()
                        .gap(px(6.))
                        .py(px(4.))
                        .child(
                            h_flex()
                                .child(div().flex_1().text_color(p.muted).child("CPU"))
                                .child(format!("{:.1}%", s.cpu)),
                        )
                        .child(bar(s.cpu / (cpus * 100.0), p.accent, &p)),
                )
                .child(
                    v_flex()
                        .gap(px(6.))
                        .py(px(8.))
                        .child(
                            h_flex()
                                .child(div().flex_1().text_color(p.muted).child("Memory"))
                                .child(format!(
                                    "{} / {}",
                                    util::bytes(s.mem as i64),
                                    util::bytes(s.mem_limit as i64)
                                )),
                        )
                        .child(bar(
                            if s.mem_limit > 0 {
                                s.mem as f64 / s.mem_limit as f64
                            } else {
                                0.0
                            },
                            p.accent,
                            &p,
                        )),
                )
                .child(kv(
                    "Network",
                    format!(
                        "↓ {}   ↑ {}",
                        util::bytes(s.rx as i64),
                        util::bytes(s.tx as i64)
                    ),
                    &p,
                )),
        });

        let ports = panel("Ports").map(|d| {
            if c.ports.is_empty() {
                return d.child(none("No ports exposed."));
            }
            let mut seen = std::collections::HashSet::new();
            d.children(
                c.ports
                    .iter()
                    .filter(|pm| seen.insert((pm.host, pm.container, pm.proto.clone())))
                    .map(|pm| {
                        let target = format!("{}/{}", pm.container, pm.proto);
                        h_flex()
                            .py(px(3.))
                            .gap(px(8.))
                            .child(match pm.host {
                                Some(h) => {
                                    div().flex_1().child(format!("localhost:{h}  →  {target}"))
                                }
                                None => div()
                                    .flex_1()
                                    .text_color(p.muted)
                                    .child(format!("{target}  (not published)")),
                            })
                            .when_some(pm.host, |d, h| {
                                d.child(
                                    icon_button(
                                        ("open-port", h as usize),
                                        IconName::ExternalLink,
                                        "Open in browser",
                                    )
                                    .on_click(
                                        move |_, _, cx| {
                                            cx.open_url(&format!("http://localhost:{h}"))
                                        },
                                    ),
                                )
                            })
                    }),
            )
        });

        let mounts = panel("Mounts").map(|d| {
            let list = v.pointer("/Mounts").and_then(Value::as_array);
            match list.filter(|l| !l.is_empty()) {
                None => d.child(none("No mounts.")),
                Some(list) => d.children(list.iter().map(|m| {
                    let source = match jstr(m, "/Name") {
                        "" => jstr(m, "/Source"),
                        name => name,
                    };
                    v_flex()
                        .py(px(4.))
                        .child(
                            h_flex()
                                .gap(px(8.))
                                .child(tag(jstr(m, "/Type").to_string(), &p))
                                .child(div().truncate().child(jstr(m, "/Destination").to_string())),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(11.))
                                .text_color(p.faint)
                                .child(source.to_string()),
                        )
                })),
            }
        });

        let networks = panel("Networks").map(|d| {
            let nets = v
                .pointer("/NetworkSettings/Networks")
                .and_then(Value::as_object);
            match nets.filter(|n| !n.is_empty()) {
                None => d.child(none("Not attached to a network.")),
                Some(nets) => d.children(nets.iter().map(|(name, n)| {
                    h_flex()
                        .py(px(4.))
                        .gap(px(8.))
                        .child(div().flex_1().truncate().child(name.clone()))
                        .child(
                            div()
                                .font_family(mono.clone())
                                .text_size(px(12.))
                                .text_color(p.muted)
                                .child(jstr(n, "/IPAddress").to_string()),
                        )
                })),
            }
        });

        let env = panel("Environment").map(|d| {
            let vars = v.pointer("/Config/Env").and_then(Value::as_array);
            match vars.filter(|l| !l.is_empty()) {
                None => d.child(none("No environment variables.")),
                Some(vars) => d.child(
                    v_flex()
                        .font_family(mono.clone())
                        .text_size(px(12.))
                        .gap(px(3.))
                        .children(vars.iter().filter_map(Value::as_str).map(|e| {
                            let (k, val) = e.split_once('=').unwrap_or((e, ""));
                            h_flex()
                                .items_start()
                                .gap(px(6.))
                                .child(div().flex_none().text_color(p.accent).child(k.to_string()))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_color(p.muted)
                                        .child(val.to_string()),
                                )
                        })),
                ),
            }
        });

        let _ = cx;
        div()
            .id("overview")
            .flex_1()
            .overflow_y_scroll()
            .child(
                h_flex()
                    .items_start()
                    .flex_wrap()
                    .p(px(20.))
                    .gap(px(16.))
                    .child(details)
                    .child(resources)
                    .child(ports)
                    .child(networks)
                    .child(mounts)
                    .child(env),
            )
            .into_any_element()
    }
}
