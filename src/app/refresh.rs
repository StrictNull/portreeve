//! Keeping what is shown up to date with the engine.

use super::state::{ConnState, DetailTab};
use super::{Portreeve, io};
use crate::engine::{self, CState, Snapshot};
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::*;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

impl Portreeve {
    /// What the tray icon should say right now.
    pub fn tray_summary(&self) -> crate::system::tray::Summary {
        let mut summary = crate::system::tray::Summary::default();
        match &self.conn {
            ConnState::Connected(conn) => {
                summary.engine = conn.info.profile.clone();
                summary.connected = true;
            }
            ConnState::Connecting(_) => summary.engine = "Connecting…".into(),
            ConnState::Failed(_) => summary.engine = "No engine connected".into(),
        }
        for c in self.snap.plain() {
            summary.total += 1;
            let running = c.state.is_active();
            summary.running += running as usize;
            if let Some(project) = &c.project {
                match summary.projects.iter_mut().find(|p| p.0 == *project) {
                    Some(entry) => {
                        entry.1 += running as usize;
                        entry.2 += 1;
                    }
                    None => summary
                        .projects
                        .push((project.clone(), running as usize, 1)),
                }
            }
        }
        summary.projects.sort();
        summary
    }

    /// Tells the user about a container that went wrong on its own.
    pub(super) fn report(
        &mut self,
        happening: &crate::system::notify::Happening,
        incident: crate::system::notify::Incident,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::system::notify::Incident;
        let wanted = &self.cfg.notifications;
        let on = match incident {
            Incident::Exited(_) | Incident::OutOfMemory => wanted.exited,
            Incident::Unhealthy => wanted.unhealthy,
            Incident::RestartLoop(_) => wanted.restart_loop,
        };
        // Helpers of our own come and go without anyone needing to know.
        if !on || happening.name.is_empty() {
            return;
        }
        let name = happening.name.trim_start_matches('/');
        let (title, body) = (incident.title(name), incident.body());
        let id = happening.id.clone();
        let weak = cx.entity().downgrade();
        window.push_notification(
            Notification::warning(body.clone())
                .title(title.clone())
                .on_click(move |_, window, cx| {
                    let id = id.clone();
                    weak.update(cx, |this, cx| {
                        if this.snap.containers.iter().any(|c| c.id == id) {
                            this.form = None;
                            this.open_detail(id, DetailTab::Logs, window, cx);
                        }
                    })
                    .ok();
                }),
            cx,
        );
        if wanted.system && !window.is_window_active() {
            cx.show_system_notification(SystemNotification {
                tag: format!("portreeve-{}", happening.id).into(),
                title: title.into(),
                body: body.into(),
                actions: Vec::new(),
            });
        }
    }

    pub(super) fn start_poll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let interval = Duration::from_millis(self.cfg.general.refresh_interval_ms.max(500));
        self._poll = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(interval).await;
                let alive = this.update_in(cx, |this, window, cx| match this.conn {
                    ConnState::Connected(_) => this.refresh(cx),
                    // Keep trying so the app recovers when the engine comes back.
                    ConnState::Failed(_) if !this.connect_inflight => {
                        this.connect(None, true, window, cx)
                    }
                    _ => {}
                });
                if alive.is_err() {
                    break;
                }
            }
        }));
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let Some(docker) = self.docker() else { return };
        if self.refreshing {
            self.refresh_queued = true;
            return;
        }
        self.refreshing = true;
        if self
            .disk_at
            .is_none_or(|at| at.elapsed() > Duration::from_secs(30))
        {
            self.refresh_disk(cx);
        }
        let epoch = self.conn_epoch;
        cx.spawn(async move |this, cx| {
            let result = io(engine::snapshot(docker)).await;
            this.update(cx, |this, cx| {
                if this.conn_epoch != epoch {
                    return;
                }
                this.refreshing = false;
                match result {
                    Ok(snap) => this.apply_snapshot(snap, cx),
                    Err(err) => {
                        this.reset_engine_state();
                        this.conn = ConnState::Failed(format!("Lost connection: {err:#}"));
                    }
                }
                if std::mem::take(&mut this.refresh_queued) {
                    this.refresh(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn refresh_disk(&mut self, cx: &mut Context<Self>) {
        let Some(docker) = self.docker() else { return };
        self.disk_at = Some(std::time::Instant::now());
        let epoch = self.conn_epoch;
        cx.spawn(async move |this, cx| {
            let result = io(engine::disk_usage(docker)).await;
            this.update(cx, |this, cx| {
                if this.conn_epoch == epoch {
                    if let Ok(disk) = result {
                        this.disk = Some(disk);
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn apply_snapshot(&mut self, snap: Snapshot, cx: &mut Context<Self>) {
        self.snap = Arc::new(snap);
        self.loaded = true;
        self.sync_stat_streams();

        let mut close = false;
        let mut reattach = false;
        if let Some(detail) = &mut self.detail {
            match self.snap.containers.iter().find(|c| c.id == detail.id) {
                None => close = true,
                Some(c) => {
                    // A log stream ends when its container stops; pick it up again on start.
                    if detail.last_state != Some(c.state) {
                        reattach = c.state == CState::Running
                            && detail.last_state.is_some_and(|s| s != CState::Paused);
                        detail.last_state = Some(c.state);
                        self.load_inspect(cx);
                    }
                }
            }
        }
        if close {
            self.detail = None;
        } else if reattach {
            self.start_logs(false, cx);
        }
        let due = self
            .image_checked
            .is_none_or(|at| at.elapsed() > Duration::from_secs(24 * 60 * 60));
        if due && self.cfg.updates.images && crate::system::shots::DIR.get().is_none() {
            self.check_images(cx);
        }
    }

    pub(super) fn sync_stat_streams(&mut self) {
        let Some(docker) = self.docker() else { return };
        if !self.cfg.general.live_stats {
            self.stat_streams.clear();
            self.stats.clear();
            return;
        }
        let running: HashSet<&str> = self
            .snap
            .containers
            .iter()
            .filter(|c| c.state == CState::Running)
            .map(|c| c.id.as_str())
            .collect();
        self.stat_streams
            .retain(|id, _| running.contains(id.as_str()));
        self.stats.retain(|id, _| running.contains(id.as_str()));
        for id in running {
            if !self.stat_streams.contains_key(id) {
                let handle =
                    engine::watch_stats(docker.clone(), id.to_string(), self.stats_tx.clone());
                self.stat_streams.insert(id.to_string(), handle);
            }
        }
    }
}
