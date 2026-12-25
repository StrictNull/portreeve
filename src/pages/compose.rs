//! The page of one compose file, and what it prints while it runs.

use crate::app::*;
use crate::engine::compose::{ComposeAction, compose, project_name};
use crate::ui::widgets::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{Disableable as _, Icon, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::path::PathBuf;

pub struct ComposeView {
    pub file: PathBuf,
    pub name: Entity<InputState>,
    pub job: Option<Install>,
    pub last: Option<ComposeAction>,
}

impl Portreeve {
    /// Asks for a compose file and opens it.
    pub fn pick_compose_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Open compose file".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let Some(file) = paths.into_iter().next() else {
                return;
            };
            this.update_in(cx, |this, window, cx| {
                this.open_compose(file, None, window, cx)
            })
            .ok();
        })
        .detach();
    }

    /// Opens the page for a compose file; `project` is its name when the
    /// project is already known to the engine.
    pub fn open_compose(
        &mut self,
        file: PathBuf,
        project: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let contents = std::fs::read_to_string(&file).unwrap_or_default();
        let name = project.unwrap_or_else(|| project_name(&file, &contents));
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Project name"));
        input.update(cx, |s, cx| s.set_value(name, window, cx));
        self.form = None;
        self.plogs = None;
        self.detail = None;
        self.compose = Some(ComposeView {
            file,
            name: input,
            job: None,
            last: None,
        });
        cx.notify();
    }

    pub fn run_compose(
        &mut self,
        action: ComposeAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ConnState::Connected(conn) = &self.conn else {
            return;
        };
        let endpoint = conn.info.endpoint.clone();
        let profile = conn.info.profile.clone();
        let cert_path = self
            .cfg
            .engines
            .iter()
            .find(|e| e.name == profile)
            .and_then(|e| e.cert_path.clone());
        let Some(view) = &mut self.compose else {
            return;
        };
        if view.job.as_ref().is_some_and(|j| j.running) {
            return;
        }
        let project = view.name.read(cx).value().trim().to_string();
        if project.is_empty() {
            return;
        }
        view.job = Some(Install {
            lines: Vec::new(),
            running: true,
            error: None,
        });
        view.last = Some(action);
        let file = view.file.clone();
        cx.notify();
        let (tx, rx) = async_channel::bounded::<String>(512);
        let epoch = self.conn_epoch;
        cx.spawn_in(window, async move |this, cx| {
            let shown = project.clone();
            let work = io(compose(endpoint, cert_path, file, project, action, tx));
            let progress = async {
                while let Ok(line) = rx.recv().await {
                    let ok = this.update(cx, |this, cx| {
                        if let Some(job) = this.compose.as_mut().and_then(|v| v.job.as_mut()) {
                            job.lines.push(line.into());
                            cx.notify();
                        }
                    });
                    if ok.is_err() {
                        break;
                    }
                }
            };
            let (result, _) = futures_util::future::join(work, progress).await;
            this.update_in(cx, |this, window, cx| {
                if this.conn_epoch != epoch {
                    return;
                }
                let note = match &result {
                    Ok(()) => Notification::success(format!("{shown} {}", action.done())),
                    Err(err) => Notification::error(format!("{shown}: {err:#}")),
                };
                window.push_notification(note, cx);
                if let Some(job) = this.compose.as_mut().and_then(|v| v.job.as_mut()) {
                    job.running = false;
                    job.error = result.err().map(|err| format!("{err:#}").into());
                }
                this.disk_at = None;
                this.refresh(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn compose_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal;
        let mono: SharedString = self.cfg.appearance.mono_font.clone().into();
        let Some(view) = &self.compose else {
            return div().into_any_element();
        };
        let running = view.job.as_ref().is_some_and(|j| j.running);
        let name = view.name.read(cx).value().trim().to_string();
        let exists = self
            .snap
            .containers
            .iter()
            .any(|c| c.project.as_deref() == Some(name.as_str()));
        let missing = !view.file.exists();
        let action = |id: &'static str,
                      icon_name: IconName,
                      label: &'static str,
                      action: ComposeAction,
                      cx: &mut Context<Self>| {
            Button::new(id)
                .small()
                .icon(Icon::new(icon_name))
                .label(label)
                .disabled(running || missing || name.is_empty())
                .loading(running && view.last == Some(action))
                .on_click(
                    cx.listener(move |this, _, window, cx| this.run_compose(action, window, cx)),
                )
        };
        let logs_name = name.clone();

        let header = h_flex()
            .flex_none()
            .px(px(20.))
            .py(px(14.))
            .gap(px(12.))
            .child(
                icon_button("compose-back", IconName::ArrowLeft, "Back").on_click(cx.listener(
                    |this, _, window, cx| {
                        let page = this.page;
                        this.go(page, window, cx)
                    },
                )),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(3.))
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Compose project"),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(p.muted)
                            .child("Runs the file with docker compose against the engine you are connected to."),
                    ),
            )
            .when(exists, |d| {
                d.child(
                    Button::new("compose-logs")
                        .small()
                        .icon(Icon::new(IconName::ScrollText))
                        .label("Logs")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_project_logs(logs_name.clone(), window, cx)
                        })),
                )
            });

        let row = |title: &'static str, control: AnyElement| {
            h_flex()
                .py(px(8.))
                .gap(px(16.))
                .child(div().flex_none().w(px(140.)).child(title))
                .child(div().flex_1().min_w_0().child(control))
        };
        let details = card(&p)
            .px(px(18.))
            .py(px(12.))
            .child(row(
                "File",
                div()
                    .font_family(mono.clone())
                    .text_size(px(12.))
                    .text_color(if missing { p.red } else { p.muted })
                    .child(if missing {
                        format!("{} is not on this machine", view.file.display())
                    } else {
                        view.file.display().to_string()
                    })
                    .into_any_element(),
            ))
            .child(row(
                "Project name",
                div()
                    .max_w(px(320.))
                    .child(Input::new(&view.name).disabled(running))
                    .into_any_element(),
            ))
            .child(
                h_flex()
                    .pt(px(10.))
                    .gap(px(8.))
                    .child(
                        action("compose-up", IconName::Play, "Up", ComposeAction::Up, cx).primary(),
                    )
                    .child(action(
                        "compose-update",
                        IconName::Download,
                        "Pull and recreate",
                        ComposeAction::Update,
                        cx,
                    ))
                    .child(action(
                        "compose-down",
                        IconName::Square,
                        "Down",
                        ComposeAction::Down,
                        cx,
                    ))
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(p.faint)
                            .child(if exists {
                                "This project has containers on the engine."
                            } else {
                                "Nothing by this name is on the engine yet."
                            }),
                    ),
            );

        let output = view.job.as_ref().map(|job| {
            let lines = job.lines.clone();
            let error = job.error.clone();
            card(&p).flex_1().min_h(px(120.)).overflow_hidden().child(
                v_flex()
                    .id("compose-out")
                    .size_full()
                    .overflow_y_scroll()
                    .p(px(12.))
                    .gap(px(2.))
                    .font_family(mono.clone())
                    .text_size(px(11.5))
                    .text_color(p.muted)
                    .children(lines.into_iter().map(|l| {
                        let command = l.starts_with("$ ");
                        div()
                            .flex_none()
                            .when(command, |d| d.text_color(p.text))
                            .child(l)
                    }))
                    .when(job.running && job.lines.is_empty(), |d| {
                        d.child("Starting…")
                    })
                    .when_some(error, |d, err| {
                        d.child(div().flex_none().pt(px(6.)).text_color(p.red).child(err))
                    }),
            )
        });

        v_flex()
            .flex_1()
            .min_h_0()
            .child(header)
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .px(px(20.))
                    .pb(px(20.))
                    .gap(px(14.))
                    .max_w(px(980.))
                    .child(details)
                    .when_some(output, |d, output| d.child(output)),
            )
            .into_any_element()
    }
}
