//! Opening, filling in and submitting the form.

use super::fields::RESTART;
use super::{ContainerForm, FormMode, ListField, ListKind};
use crate::app::*;
use crate::engine::spec::{self, Spec};
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::*;

impl Portreeve {
    fn form_input(
        &mut self,
        placeholder: &'static str,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<InputState>, Subscription) {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        if !value.is_empty() {
            let value = value.to_string();
            input.update(cx, |s, cx| s.set_value(value, window, cx));
        }
        // The command preview follows every keystroke; Enter submits.
        let sub = cx.subscribe_in(
            &input,
            window,
            |this, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => {
                    if let Some(form) = &mut this.form {
                        form.error = None;
                    }
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => this.submit_form(window, cx),
                _ => {}
            },
        );
        (input, sub)
    }

    fn build_form(
        &mut self,
        mode: FormMode,
        spec: &Spec,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> ContainerForm {
        let mut subs = Vec::new();
        let mut input = |this: &mut Self, placeholder: &'static str, value: &str| {
            let (input, sub) = this.form_input(placeholder, value, window, cx);
            subs.push(sub);
            input
        };
        let image = input(self, "nginx:alpine", &spec.image);
        let name = input(self, "Left empty, the engine picks one", &spec.name);
        let command = input(self, "The image's own command", &spec.command);
        let entrypoint = input(self, "The image's own entrypoint", &spec.entrypoint);
        let workdir = input(self, "/app", &spec.workdir);
        let user = input(self, "name or uid:gid", &spec.user);
        let hostname = input(self, "The container's ID", &spec.hostname);
        let network = input(self, "bridge", &spec.network);
        let memory = input(self, "512m, 2g — empty for no limit", &spec.memory);
        let cpus = input(self, "1.5 — empty for no limit", &spec.cpus);
        let mut list = |this: &mut Self, kind: ListKind, values: &[String]| {
            let mut field = ListField::default();
            for value in values {
                let input = input(this, kind.placeholder(), value);
                field.rows.push((field.next, input));
                field.next += 1;
            }
            field
        };
        let ports = list(self, ListKind::Ports, &spec.ports);
        let env = list(self, ListKind::Env, &spec.env);
        let volumes = list(self, ListKind::Volumes, &spec.volumes);
        let labels = list(self, ListKind::Labels, &spec.labels);
        let hosts = list(self, ListKind::Hosts, &spec.extra_hosts);
        ContainerForm {
            mode,
            image,
            name,
            command,
            entrypoint,
            workdir,
            user,
            hostname,
            network,
            memory,
            cpus,
            ports,
            env,
            volumes,
            labels,
            hosts,
            restart: RESTART
                .iter()
                .map(|(value, _)| *value)
                .find(|value| *value == spec.restart)
                .unwrap_or("no"),
            privileged: spec.privileged,
            read_only: spec.read_only,
            auto_remove: spec.auto_remove,
            interactive: spec.interactive,
            init: spec.init,
            extended: ContainerForm::uses_extended(spec),
            loading: false,
            job: None,
            error: None,
            scroll: ScrollHandle::new(),
            subs,
        }
    }

    /// Opens the form for a new container, from `image` if one is given.
    pub fn open_run_form(
        &mut self,
        image: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let spec = Spec {
            image: image.unwrap_or_default(),
            restart: "no".into(),
            ..Default::default()
        };
        let form = self.build_form(FormMode::Run, &spec, window, cx);
        let first = if spec.image.is_empty() {
            form.image.clone()
        } else {
            form.name.clone()
        };
        self.form = Some(form);
        first.read(cx).focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    /// Opens the form on an existing container's settings.
    pub fn open_edit_form(
        &mut self,
        id: String,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(docker) = self.docker() else { return };
        let mode = FormMode::Edit {
            id: id.clone(),
            name,
        };
        let mut form = self.build_form(mode, &Spec::default(), window, cx);
        form.loading = true;
        self.form = Some(form);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let loaded = io(spec::load(docker, id.clone())).await;
            this.update_in(cx, |this, window, cx| {
                // Only if this is still the form that asked.
                let same = this.form.as_ref().is_some_and(|f| {
                    matches!(&f.mode, FormMode::Edit { id: open, .. } if *open == id) && f.loading
                });
                if !same {
                    return;
                }
                match loaded {
                    Ok(spec) => {
                        let mode = this.form.take().expect("checked").mode;
                        this.form = Some(this.build_form(mode, &spec, window, cx));
                    }
                    Err(err) => {
                        let form = this.form.as_mut().expect("checked");
                        form.loading = false;
                        form.error = Some(format!("Could not read the container: {err:#}").into());
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn close_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.form.as_ref().is_some_and(|f| f.busy() && !f.loading) {
            return;
        }
        self.form = None;
        self.focus.focus(window, cx);
        cx.notify();
    }

    pub(super) fn add_row(&mut self, kind: ListKind, window: &mut Window, cx: &mut Context<Self>) {
        let (input, sub) = self.form_input(kind.placeholder(), "", window, cx);
        let Some(form) = &mut self.form else { return };
        form.subs.push(sub);
        let list = form.list(kind);
        list.rows.push((list.next, input.clone()));
        list.next += 1;
        input.read(cx).focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    pub fn submit_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(docker) = self.docker() else { return };
        let timeout = self.cfg.general.stop_timeout_secs;
        let in_wsl = self.connected_distro().is_some();
        let Some(form) = &mut self.form else { return };
        if form.busy() {
            return;
        }
        let mut spec = form.spec(cx);
        if in_wsl {
            // The engine lives in Linux, where C:\data is /mnt/c/data.
            for volume in &mut spec.volumes {
                *volume = crate::engine::wsl::bind(volume);
            }
        }
        // Catch what cannot work before anything is touched.
        if let Err(err) = spec.apply(&mut Default::default()) {
            form.error = Some(format!("{err:#}").into());
            cx.notify();
            return;
        }
        form.error = None;
        form.job = Some(Install {
            lines: Vec::new(),
            running: true,
            error: None,
        });
        let edit = match &form.mode {
            FormMode::Run => None,
            FormMode::Edit { id, .. } => Some(id.clone()),
        };
        cx.notify();
        let (tx, rx) = async_channel::bounded::<String>(256);
        let epoch = self.conn_epoch;
        let shown = if spec.name.is_empty() {
            spec.image.clone()
        } else {
            spec.name.clone()
        };
        cx.spawn_in(window, async move |this, cx| {
            let snapshot_from = docker.clone();
            let editing = edit.is_some();
            let work = io(async move {
                match edit {
                    Some(id) => {
                        spec::recreate(docker, id, Some(spec), false, timeout, Some(tx)).await
                    }
                    None => spec::run(docker, spec, true, Some(tx)).await,
                }
            });
            let progress = async {
                while let Ok(line) = rx.recv().await {
                    let ok = this.update(cx, |this, cx| {
                        if let Some(job) = this.form.as_mut().and_then(|f| f.job.as_mut()) {
                            // Pull progress repeats itself; keep the last of a kind.
                            let line: SharedString = line.into();
                            if job.lines.last() != Some(&line) {
                                job.lines.push(line);
                            }
                            cx.notify();
                        }
                    });
                    if ok.is_err() {
                        break;
                    }
                }
            };
            let (result, _) = futures_util::future::join(work, progress).await;
            // Have the new container on the list before showing it.
            let snap = match &result {
                Ok(_) => io(crate::engine::snapshot(snapshot_from)).await.ok(),
                Err(_) => None,
            };
            this.update_in(cx, |this, window, cx| {
                if this.conn_epoch != epoch {
                    return;
                }
                match result {
                    Ok(id) => {
                        this.form = None;
                        let verb = if editing { "Replaced" } else { "Started" };
                        window.push_notification(
                            Notification::success(format!("{verb} {shown}")),
                            cx,
                        );
                        match snap {
                            Some(snap) => {
                                this.apply_snapshot(snap, cx);
                                this.open_detail(id, DetailTab::Overview, window, cx);
                            }
                            None => this.refresh(cx),
                        }
                    }
                    Err(err) => {
                        if let Some(form) = &mut this.form {
                            if let Some(job) = &mut form.job {
                                job.running = false;
                            }
                            form.error = Some(format!("{err:#}").into());
                        }
                        this.refresh(cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
