//! Looking for newer versions of Portreeve and of images.

use super::state::DetailTab;
use super::{Portreeve, io};
use crate::engine::{self};
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::*;
use std::time::Duration;

impl Portreeve {
    /// Looks for a newer release now, and once a day from then on.
    pub fn watch_for_updates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self._update = None;
        if !self.cfg.updates.check || crate::system::shots::DIR.get().is_some() {
            return;
        }
        self._update = Some(cx.spawn_in(window, async move |this, cx| {
            // Not in the way of starting up.
            cx.background_executor().timer(Duration::from_secs(8)).await;
            loop {
                if this
                    .update_in(cx, |this, window, cx| {
                        this.check_for_update(false, window, cx)
                    })
                    .is_err()
                {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_secs(24 * 60 * 60))
                    .await;
            }
        }));
    }

    /// Asks whether there is a newer release. `asked` is when the user pressed
    /// the button, and so wants to hear the answer either way.
    pub fn check_for_update(&mut self, asked: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.update_checking {
            return;
        }
        self.update_checking = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = io(crate::system::update::check()).await;
            this.update_in(cx, |this, window, cx| {
                this.update_checking = false;
                match result {
                    Ok(Some(release)) => {
                        let first = this.update.as_ref() != Some(&release);
                        this.update_note =
                            Some(format!("Version {} is out.", release.version).into());
                        if first {
                            let url = release.url.clone();
                            window.push_notification(
                                Notification::info(format!(
                                    "Portreeve {} is out. Click to see what is new.",
                                    release.version
                                ))
                                .on_click(move |_, _, cx| cx.open_url(&url)),
                                cx,
                            );
                        }
                        this.update = Some(release);
                    }
                    Ok(None) => {
                        this.update = None;
                        this.update_note = Some(
                            format!("{} is the latest version.", crate::system::update::CURRENT)
                                .into(),
                        );
                    }
                    Err(err) if asked => {
                        this.update_note = Some(format!("Could not check: {err:#}").into());
                    }
                    Err(_) => {}
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Asks the registries whether the images here have newer versions.
    pub fn check_images(&mut self, cx: &mut Context<Self>) {
        let Some(docker) = self.docker() else { return };
        if self.image_checking {
            return;
        }
        self.image_checking = true;
        self.image_checked = Some(std::time::Instant::now());
        let mut references: Vec<String> = self
            .snap
            .images
            .iter()
            .filter(|im| !im.dangling)
            .map(|im| im.reference())
            .collect();
        references.dedup();
        let epoch = self.conn_epoch;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let outdated = io(engine::outdated_images(docker, references)).await;
            this.update(cx, |this, cx| {
                if this.conn_epoch == epoch {
                    this.outdated = outdated;
                    this.image_checking = false;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Pulls a container's image afresh and replaces the container with one
    /// made from it, keeping its settings and volumes.
    pub fn update_container(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(docker) = self.docker() else { return };
        let Some(c) = self.snap.containers.iter().find(|c| c.id == id) else {
            return;
        };
        let (name, image) = (c.display_name().to_string(), c.image.clone());
        if !self.busy.insert(id.clone()) {
            return;
        }
        let timeout = self.cfg.general.stop_timeout_secs;
        let epoch = self.conn_epoch;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let snapshot_from = docker.clone();
            let result = io(crate::engine::spec::recreate(
                docker,
                id.clone(),
                None,
                true,
                timeout,
                None,
            ))
            .await;
            let snap = match &result {
                Ok(_) => io(engine::snapshot(snapshot_from)).await.ok(),
                Err(_) => None,
            };
            this.update_in(cx, |this, window, cx| {
                if this.conn_epoch != epoch {
                    return;
                }
                this.busy.remove(&id);
                match result {
                    Ok(new_id) => {
                        this.outdated.remove(&image);
                        window.push_notification(
                            Notification::success(format!("Updated {name} to the latest {image}")),
                            cx,
                        );
                        let showing = this.detail.as_ref().is_some_and(|d| d.id == id);
                        match snap {
                            Some(snap) => {
                                this.apply_snapshot(snap, cx);
                                if showing {
                                    this.open_detail(new_id, DetailTab::Overview, window, cx);
                                }
                            }
                            None => this.refresh(cx),
                        }
                    }
                    Err(err) => {
                        window.push_notification(
                            Notification::error(format!("Could not update {name}: {err:#}")),
                            cx,
                        );
                        this.refresh(cx);
                    }
                }
                this.disk_at = None;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
