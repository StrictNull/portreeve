//! What the buttons do: asking first where it matters, then doing it.

use super::state::{Act, Page};
use super::{Portreeve, io};
use crate::engine::{self, ContainerOp, PruneKind};
use futures_util::FutureExt as _;
use futures_util::future::BoxFuture;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::ButtonVariant;
use gpui_kit::component::notification::Notification;
use gpui_kit::*;

impl Portreeve {
    pub fn go(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        let overlay = self.form.is_some() || self.plogs.is_some() || self.compose.is_some();
        if self.page != page || self.detail.is_some() || overlay {
            self.page = page;
            self.detail = None;
            self.form = None;
            self.plogs = None;
            self.compose = None;
            self.search.update(cx, |s, cx| s.set_value("", window, cx));
            self.list_scroll.scroll_to_item(0, ScrollStrategy::Top);
            self.focus.focus(window, cx);
        }
        cx.notify();
    }

    /// Runs `act`, asking first when it destroys something and the user wants to be asked.
    pub fn request(&mut self, act: Act, window: &mut Window, cx: &mut Context<Self>) {
        let question: Option<(String, String, &str)> = match &act {
            Act::Container {
                name,
                op: ContainerOp::Remove,
                ..
            } => Some((
                format!("Remove {name}?"),
                "The container and its writable layer are deleted. Named volumes are kept.".into(),
                "Remove",
            )),
            Act::Container {
                name,
                op: ContainerOp::Kill,
                ..
            } => Some((
                format!("Kill {name}?"),
                "The container is stopped immediately without a graceful shutdown.".into(),
                "Kill",
            )),
            Act::Project {
                project,
                op: ContainerOp::Remove,
            } => Some((
                format!("Remove project {project}?"),
                "Every container in this Compose project is stopped and deleted. Volumes are kept."
                    .into(),
                "Remove all",
            )),
            Act::RemoveImage { reference, in_use } => Some((
                format!("Remove image {reference}?"),
                if *in_use {
                    "Containers are using this image, so it is removed by force.".into()
                } else {
                    "The image is deleted from this engine.".into()
                },
                "Remove",
            )),
            Act::RemoveVolume(name) => Some((
                format!("Remove volume {name}?"),
                "All data stored in this volume is permanently deleted.".into(),
                "Remove",
            )),
            Act::RemoveNetwork { name, .. } => Some((
                format!("Remove network {name}?"),
                "The network is deleted from this engine.".into(),
                "Remove",
            )),
            Act::Prune(kind) => Some((
                format!("Remove all {}?", kind.noun()),
                match kind {
                    PruneKind::Volumes => {
                        "Every volume not used by a container is deleted, including its data."
                            .into()
                    }
                    PruneKind::Images => "Every image not used by a container is deleted.".into(),
                    _ => "This cannot be undone.".into(),
                },
                "Clean up",
            )),
            _ => None,
        };
        let Some((title, description, ok)) =
            question.filter(|_| self.cfg.general.confirm_destructive)
        else {
            self.perform(act, window, cx);
            return;
        };
        let weak = cx.entity().downgrade();
        let title = SharedString::from(title);
        let description = SharedString::from(description);
        window.open_alert_dialog(cx, move |alert, _, cx| {
            let weak = weak.clone();
            let act = act.clone();
            alert
                .bg(cx.theme().popover)
                .title(title.clone())
                .description(description.clone())
                .show_cancel(true)
                .ok_text(ok)
                .ok_variant(ButtonVariant::Danger)
                .on_ok(move |_, window, cx| {
                    weak.update(cx, |this, cx| this.perform(act.clone(), window, cx))
                        .ok();
                    true
                })
        });
    }

    fn perform(&mut self, act: Act, window: &mut Window, cx: &mut Context<Self>) {
        let Some(docker) = self.docker() else { return };
        let timeout = self.cfg.general.stop_timeout_secs;
        let (keys, fut): (Vec<String>, BoxFuture<'static, anyhow::Result<String>>) = match act {
            Act::Container { id, name, op } => (
                vec![id.clone()],
                async move {
                    engine::container_op(docker, id, op, timeout).await?;
                    Ok(format!("{} {name}", op.past()))
                }
                .boxed(),
            ),
            Act::Project { project, op } => {
                let ids: Vec<String> = self
                    .snap
                    .containers
                    .iter()
                    .filter(|c| c.project.as_deref() == Some(project.as_str()))
                    .filter(|c| match op {
                        ContainerOp::Start => !c.state.is_active(),
                        ContainerOp::Stop => c.state.is_active(),
                        _ => true,
                    })
                    .map(|c| c.id.clone())
                    .collect();
                let run_ids = ids.clone();
                (
                    ids,
                    async move {
                        // Compose projects start in dependency order and stop in reverse.
                        let _ = run_ids;
                        let n = engine::project_op(docker, project.clone(), op, timeout).await?;
                        Ok(format!(
                            "{} {n} container{} in {project}",
                            op.past(),
                            if n == 1 { "" } else { "s" }
                        ))
                    }
                    .boxed(),
                )
            }
            Act::RemoveImage { reference, in_use } => (
                vec![reference.clone()],
                async move {
                    engine::remove_image(docker, reference.clone(), in_use).await?;
                    Ok(format!("Removed {reference}"))
                }
                .boxed(),
            ),
            Act::RemoveVolume(name) => (
                vec![name.clone()],
                async move {
                    engine::remove_volume(docker, name.clone()).await?;
                    Ok(format!("Removed volume {name}"))
                }
                .boxed(),
            ),
            Act::RemoveNetwork { id, name } => (
                vec![id.clone()],
                async move {
                    engine::remove_network(docker, id).await?;
                    Ok(format!("Removed network {name}"))
                }
                .boxed(),
            ),
            Act::Prune(kind) => (
                vec![format!("prune:{kind:?}")],
                engine::prune(docker, kind).boxed(),
            ),
        };
        self.busy.extend(keys.iter().cloned());
        cx.notify();
        let epoch = self.conn_epoch;
        cx.spawn_in(window, async move |this, cx| {
            let result = io(fut).await;
            this.update_in(cx, |this, window, cx| {
                if this.conn_epoch != epoch {
                    return;
                }
                for key in &keys {
                    this.busy.remove(key);
                }
                let note = match result {
                    Ok(message) => Notification::success(message),
                    Err(err) => Notification::error(format!("{err:#}")),
                };
                window.push_notification(note, cx);
                this.disk_at = None;
                this.refresh(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn pull(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let reference = self.pull_input.read(cx).value().trim().to_string();
        self.pull_reference(reference, window, cx);
    }

    pub fn pull_reference(
        &mut self,
        reference: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(docker) = self.docker() else { return };
        if reference.is_empty() || self.pulling.is_some() {
            return;
        }
        self.pulling = Some(format!("Pulling {reference}…").into());
        cx.notify();
        let (tx, rx) = async_channel::bounded::<String>(256);
        let epoch = self.conn_epoch;
        cx.spawn_in(window, async move |this, cx| {
            let pull = io(engine::pull_image(docker, reference.clone(), tx));
            let progress = async {
                while let Ok(mut line) = rx.recv().await {
                    while let Ok(newer) = rx.try_recv() {
                        line = newer;
                    }
                    let ok = this.update(cx, |this, cx| {
                        if this.pulling.is_some() {
                            this.pulling = Some(line.into());
                            cx.notify();
                        }
                    });
                    if ok.is_err() {
                        break;
                    }
                }
            };
            // The progress channel closes when the pull finishes.
            let (result, _) = futures_util::future::join(pull, progress).await;
            this.update_in(cx, |this, window, cx| {
                if this.conn_epoch != epoch {
                    return;
                }
                this.pulling = None;
                let note = match result {
                    Ok(()) => {
                        this.outdated.remove(&reference);
                        if this.pull_input.read(cx).value().trim() == reference {
                            this.pull_input
                                .update(cx, |s, cx| s.set_value("", window, cx));
                        }
                        Notification::success(format!("Pulled {reference}"))
                    }
                    Err(err) => Notification::error(format!("Pull failed: {err:#}")),
                };
                window.push_notification(note, cx);
                this.disk_at = None;
                this.refresh(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn copy(
        &self,
        text: impl Into<String>,
        what: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.write_to_clipboard(ClipboardItem::new_string(text.into()));
        window.push_notification(Notification::info(format!("Copied {what}")), cx);
    }
}
