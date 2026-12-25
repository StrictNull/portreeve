//! The logs of a compose project's services, side by side in one list.

use crate::app::*;
use crate::engine::{self, RT, StreamHandle};
use crate::ui::widgets::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Icon, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::collections::VecDeque;
use std::ops::Range;
use std::rc::Rc;

pub struct PLine {
    /// When the engine recorded it, as it writes it: sorts as text.
    pub stamp: String,
    pub service: usize,
    pub text: SharedString,
    pub stderr: bool,
}

pub struct Service {
    pub name: SharedString,
    pub shown: bool,
}

pub struct ProjectLogs {
    pub project: String,
    pub services: Vec<Service>,
    pub lines: VecDeque<PLine>,
    pub follow: bool,
    pub timestamps: bool,
    pub scroll: UniformListScrollHandle,
    pub filter: Entity<InputState>,
    _streams: Vec<StreamHandle>,
    _task: Task<()>,
    _sub: Subscription,
}

/// Splits the engine's timestamp off the front of a log line.
pub fn split_stamp(line: &str) -> (&str, &str) {
    match line.split_once(' ') {
        Some((stamp, rest))
            if stamp.len() >= 20 && stamp.as_bytes()[4] == b'-' && stamp.contains('T') =>
        {
            (stamp, rest)
        }
        _ => ("", line),
    }
}

/// Puts a line where its time says it belongs. Lines mostly arrive in order,
/// so the search starts at the end.
pub fn insert(lines: &mut VecDeque<PLine>, line: PLine) {
    let mut at = lines.len();
    if !line.stamp.is_empty() {
        while at > 0 && lines[at - 1].stamp.as_str() > line.stamp.as_str() {
            at -= 1;
        }
    }
    lines.insert(at, line);
}

/// `2026-12-12T07:34:01.123456789Z` → `07:34:01`.
pub(crate) fn clock(stamp: &str) -> &str {
    stamp.get(11..19).unwrap_or("")
}

/// One colour per service, readable on dark and on light.
fn service_color(index: usize, dark: bool) -> Hsla {
    const DARK: [u32; 8] = [
        0x60a5fa, 0x34d399, 0xfbbf24, 0xf472b6, 0xa78bfa, 0x22d3ee, 0xfb923c, 0xa3e635,
    ];
    const LIGHT: [u32; 8] = [
        0x2563eb, 0x059669, 0xb45309, 0xdb2777, 0x7c3aed, 0x0891b2, 0xc2410c, 0x4d7c0f,
    ];
    rgb((if dark { DARK } else { LIGHT })[index % 8]).into()
}

impl Portreeve {
    pub fn open_project_logs(
        &mut self,
        project: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(docker) = self.docker() else { return };
        let mut members: Vec<(String, String)> = self
            .snap
            .containers
            .iter()
            .filter(|c| c.project.as_deref() == Some(project.as_str()))
            .map(|c| {
                let service = c.service.clone().unwrap_or_else(|| c.display_name());
                (c.id.clone(), service)
            })
            .collect();
        members.sort_by(|a, b| a.1.cmp(&b.1));
        // Replicas of one service share its name and colour.
        let mut services: Vec<Service> = Vec::new();
        let (tx, rx) = async_channel::bounded::<(usize, engine::LogLine)>(4096);
        let mut streams = Vec::new();
        let tail = self.cfg.logs.tail;
        for (id, name) in members {
            let index = match services.iter().position(|s| s.name.as_ref() == name) {
                Some(index) => index,
                None => {
                    services.push(Service {
                        name: name.into(),
                        shown: true,
                    });
                    services.len() - 1
                }
            };
            let (lines, handle) = engine::watch_logs(docker.clone(), id, tail, true);
            let tx = tx.clone();
            streams.push(handle);
            streams.push(StreamHandle(RT.spawn(async move {
                while let Ok(line) = lines.recv().await {
                    if tx.send((index, line)).await.is_err() {
                        break;
                    }
                }
            })));
        }
        let max = self.cfg.logs.max_lines;
        let task = cx.spawn(async move |this, cx| {
            while let Ok(first) = rx.recv().await {
                let mut batch = vec![first];
                while batch.len() < 2000 {
                    match rx.try_recv() {
                        Ok(more) => batch.push(more),
                        Err(_) => break,
                    }
                }
                let alive = this.update(cx, |this, cx| {
                    let Some(logs) = &mut this.plogs else { return };
                    for (service, line) in batch {
                        let (stamp, text) = split_stamp(&line.text);
                        insert(
                            &mut logs.lines,
                            PLine {
                                stamp: stamp.to_string(),
                                service,
                                text: text.to_string().into(),
                                stderr: line.stderr,
                            },
                        );
                    }
                    while logs.lines.len() > max {
                        logs.lines.pop_front();
                    }
                    if logs.follow {
                        logs.scroll.scroll_to_bottom();
                    }
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(30))
                    .await;
            }
        });
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Filter logs…"));
        let sub = cx.subscribe_in(&filter, window, |_, _, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                cx.notify();
            }
        });
        self.form = None;
        self.compose = None;
        self.detail = None;
        self.plogs = Some(ProjectLogs {
            project,
            services,
            lines: VecDeque::new(),
            follow: self.cfg.logs.follow,
            timestamps: self.cfg.logs.timestamps,
            scroll: UniformListScrollHandle::new(),
            filter,
            _streams: streams,
            _task: task,
            _sub: sub,
        });
        cx.notify();
    }

    /// The lines on show, written out as text.
    fn project_log_text(&self, cx: &App) -> String {
        let Some(logs) = &self.plogs else {
            return String::new();
        };
        let needle = logs.filter.read(cx).value().trim().to_lowercase();
        let width = logs
            .services
            .iter()
            .map(|s| s.name.len())
            .max()
            .unwrap_or(0);
        let mut out = String::new();
        for line in &logs.lines {
            let service = &logs.services[line.service];
            if !service.shown || (!needle.is_empty() && !line.text.to_lowercase().contains(&needle))
            {
                continue;
            }
            out.push_str(&format!(
                "{} {:width$} | {}\n",
                line.stamp, service.name, line.text
            ));
        }
        out
    }

    fn save_project_logs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(logs) = &self.plogs else { return };
        let text = self.project_log_text(cx);
        let folder = dirs::download_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_default();
        let suggested = format!("{}-logs.log", logs.project);
        let chosen = cx.prompt_for_new_path(&folder, Some(&suggested));
        cx.spawn_in(window, async move |_, cx| {
            let Ok(Ok(Some(path))) = chosen.await else {
                return;
            };
            let result = std::fs::write(&path, text);
            cx.update(|window, cx| {
                let note = match result {
                    Ok(()) => Notification::success(format!("Saved {}", path.display())),
                    Err(err) => Notification::error(format!("Could not save: {err}")),
                };
                window.push_notification(note, cx);
            })
            .ok();
        })
        .detach();
    }

    pub fn project_logs_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal;
        let dark = p.bg.l < 0.5;
        let mono: SharedString = self.cfg.appearance.mono_font.clone().into();
        let Some(logs) = &self.plogs else {
            return div().into_any_element();
        };
        let needle = logs.filter.read(cx).value().trim().to_lowercase();
        let all_shown = logs.services.iter().all(|s| s.shown);
        // Indices of the lines on show; `None` when that is all of them.
        let matches: Option<Rc<Vec<usize>>> = (!needle.is_empty() || !all_shown).then(|| {
            Rc::new(
                logs.lines
                    .iter()
                    .enumerate()
                    .filter(|(_, line)| {
                        logs.services[line.service].shown
                            && (needle.is_empty() || line.text.to_lowercase().contains(&needle))
                    })
                    .map(|(i, _)| i)
                    .collect(),
            )
        });
        let total = logs.lines.len();
        let shown = matches.as_ref().map_or(total, |m| m.len());
        let name_w = logs
            .services
            .iter()
            .map(|s| s.name.chars().count())
            .max()
            .unwrap_or(4)
            .min(24) as f32
            * 7.4
            + 14.;
        let timestamps = logs.timestamps;

        let header = h_flex()
            .flex_none()
            .px(px(20.))
            .pt(px(14.))
            .gap(px(12.))
            .child(
                icon_button("plogs-back", IconName::ArrowLeft, "Back").on_click(cx.listener(
                    |this, _, window, cx| {
                        let page = this.page;
                        this.go(page, window, cx)
                    },
                )),
            )
            .child(icon(IconName::Layers, 17., p.accent))
            .child(
                div()
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("{} · logs", logs.project)),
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
                icon_button("plogs-copy", IconName::Copy, "Copy shown lines").on_click(
                    cx.listener(|this, _, window, cx| {
                        let text = this.project_log_text(cx);
                        this.copy(text, "logs", window, cx);
                    }),
                ),
            )
            .child(
                Button::new("plogs-save")
                    .small()
                    .icon(Icon::new(IconName::Download))
                    .label("Save to file")
                    .on_click(
                        cx.listener(|this, _, window, cx| this.save_project_logs(window, cx)),
                    ),
            );

        let toolbar = h_flex()
            .flex_none()
            .min_h(px(50.))
            .py(px(8.))
            .px(px(20.))
            .gap(px(8.))
            .flex_wrap()
            .child(div().w(px(240.)).child(Input::new(&logs.filter).small()))
            .children(logs.services.iter().enumerate().map(|(ix, service)| {
                let color = service_color(ix, dark);
                h_flex()
                    .id(("plogs-svc", ix))
                    .h(px(28.))
                    .px(px(10.))
                    .gap(px(7.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .border_1()
                    .border_color(p.border)
                    .when(!service.shown, |d| d.opacity(0.45))
                    .hover(|s| s.bg(p.hover))
                    .child(div().size(px(8.)).rounded_full().bg(color))
                    .child(service.name.clone())
                    .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                        if let Some(logs) = &mut this.plogs {
                            // A plain click toggles one; with Alt, shows only that one.
                            if ev.modifiers().alt {
                                let only = logs
                                    .services
                                    .iter()
                                    .enumerate()
                                    .all(|(i, s)| s.shown == (i == ix));
                                for (i, s) in logs.services.iter_mut().enumerate() {
                                    s.shown = only || i == ix;
                                }
                            } else {
                                logs.services[ix].shown = !logs.services[ix].shown;
                            }
                        }
                        cx.notify();
                    }))
            }))
            .child(div().flex_1())
            .child(
                Switch::new("plogs-ts")
                    .small()
                    .checked(timestamps)
                    .label("Timestamps")
                    .on_click(cx.listener(|this, on: &bool, _, cx| {
                        if let Some(logs) = &mut this.plogs {
                            logs.timestamps = *on;
                        }
                        cx.notify();
                    })),
            )
            .child(
                Switch::new("plogs-follow")
                    .small()
                    .checked(logs.follow)
                    .label("Follow")
                    .on_click(cx.listener(|this, on: &bool, _, cx| {
                        if let Some(logs) = &mut this.plogs {
                            logs.follow = *on;
                            if *on {
                                logs.scroll.scroll_to_bottom();
                            }
                        }
                        cx.notify();
                    })),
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
                    "Output appears here as the project's containers write it."
                } else {
                    "Try a different filter, or show more services."
                },
            )
            .into_any_element()
        } else {
            let list_matches = matches.clone();
            uniform_list(
                "plogs",
                shown,
                cx.processor(move |this, range: Range<usize>, _, _| {
                    let pal = this.pal;
                    let Some(logs) = &this.plogs else {
                        return Vec::new();
                    };
                    range
                        .filter_map(|ix| {
                            let line = match &list_matches {
                                Some(m) => logs.lines.get(*m.get(ix)?)?,
                                None => logs.lines.get(ix)?,
                            };
                            let color = service_color(line.service, dark);
                            Some(
                                h_flex()
                                    .h(px(19.))
                                    .px(px(14.))
                                    .gap(px(10.))
                                    .whitespace_nowrap()
                                    .when(timestamps, |d| {
                                        d.child(
                                            div()
                                                .flex_none()
                                                .text_color(pal.faint)
                                                .child(clock(&line.stamp).to_string()),
                                        )
                                    })
                                    .child(
                                        div()
                                            .flex_none()
                                            .w(px(name_w))
                                            .truncate()
                                            .text_color(color)
                                            .child(logs.services[line.service].name.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_color(if line.stderr {
                                                pal.amber
                                            } else {
                                                pal.text
                                            })
                                            .child(line.text.clone()),
                                    ),
                            )
                        })
                        .collect()
                }),
            )
            .track_scroll(&logs.scroll)
            .size_full()
            .py(px(8.))
            .into_any_element()
        };

        v_flex()
            .flex_1()
            .min_h_0()
            .child(header)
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

#[cfg(test)]
mod tests {
    use super::{PLine, clock, insert, split_stamp};
    use std::collections::VecDeque;

    #[test]
    fn splits_the_time_off_a_log_line() {
        let (stamp, text) = split_stamp("2026-12-12T07:34:01.123456789Z ready to accept");
        assert_eq!(stamp, "2026-12-12T07:34:01.123456789Z");
        assert_eq!(text, "ready to accept");
        assert_eq!(clock(stamp), "07:34:01");
        assert_eq!(split_stamp("no time here"), ("", "no time here"));
    }

    #[test]
    fn lines_from_several_services_interleave_by_time() {
        let mut lines = VecDeque::new();
        let line = |stamp: &str, service: usize| PLine {
            stamp: stamp.into(),
            service,
            text: stamp.to_string().into(),
            stderr: false,
        };
        for (stamp, service) in [
            ("2026-12-12T07:00:01.0Z", 0),
            ("2026-12-12T07:00:03.0Z", 0),
            ("2026-12-12T07:00:02.0Z", 1),
            ("2026-12-12T07:00:04.0Z", 1),
            ("", 1),
        ] {
            insert(&mut lines, line(stamp, service));
        }
        let order: Vec<usize> = lines.iter().map(|l| l.service).collect();
        assert_eq!(order, [0, 1, 0, 1, 1]);
    }
}
