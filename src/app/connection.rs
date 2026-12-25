//! Connecting to an engine, and starting over when it goes away.

use super::state::ConnState;
use super::{Portreeve, io};
use crate::engine::{self, Connection, EngineProfile, Snapshot};
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::*;
use std::sync::Arc;
use std::time::Duration;

impl Portreeve {
    /// The WSL distribution the connected engine runs in, if it does.
    pub fn connected_distro(&self) -> Option<&str> {
        match &self.conn {
            ConnState::Connected(c) => crate::engine::wsl::distro(&c.info.endpoint),
            _ => None,
        }
    }

    pub fn connected_profile(&self) -> Option<&str> {
        match &self.conn {
            ConnState::Connected(c) => Some(c.info.profile.as_str()),
            _ => None,
        }
    }

    /// Connects to `name` (the default engine when `None`). With `fallback`
    /// the remaining profiles are tried in order if that one is unreachable.
    pub fn connect(
        &mut self,
        name: Option<String>,
        fallback: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let wanted = name.unwrap_or_else(|| self.cfg.general.default_engine.clone());
        let mut profiles: Vec<EngineProfile> = self
            .cfg
            .engines
            .iter()
            .filter(|p| p.name == wanted)
            .cloned()
            .collect();
        if fallback || profiles.is_empty() {
            // Never drift onto another machine on our own.
            profiles.extend(
                self.cfg
                    .engines
                    .iter()
                    .filter(|p| p.name != wanted && p.kind != engine::EngineKind::Remote)
                    .cloned(),
            );
        }
        self.engine_menu = false;
        self.conn_epoch += 1;
        let epoch = self.conn_epoch;
        self.connect_inflight = true;
        let silent = matches!(self.conn, ConnState::Failed(_)) && fallback;
        if !silent {
            self.conn = ConnState::Connecting(wanted.clone());
        }
        self.reset_engine_state();
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let result = io(async move {
                let mut errors = Vec::new();
                for profile in profiles {
                    let name = profile.name.clone();
                    match engine::connect(profile).await {
                        Ok(conn) => return Ok(conn),
                        Err(err) => errors.push(format!("{name}: {err:#}")),
                    }
                }
                Err(errors.join("\n"))
            })
            .await;
            this.update_in(cx, |this, window, cx| {
                if this.conn_epoch != epoch {
                    return;
                }
                this.connect_inflight = false;
                match result {
                    Ok(conn) => {
                        if conn.info.profile != wanted {
                            window.push_notification(
                                Notification::info(format!(
                                    "{wanted} is not reachable — connected to {} instead",
                                    conn.info.profile
                                )),
                                cx,
                            );
                        }
                        this.on_connected(conn, window, cx);
                    }
                    Err(err) => {
                        this.conn = ConnState::Failed(err);
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn reset_engine_state(&mut self) {
        self._events = None;
        self._incidents = None;
        self.stat_streams.clear();
        self.stats.clear();
        self.history.clear();
        self.disk = None;
        self.disk_at = None;
        self.busy.clear();
        self.detail = None;
        self.form = None;
        self.plogs = None;
        self.compose = None;
        self.outdated.clear();
        self.image_checked = None;
        self.image_checking = false;
        self.snap = Arc::new(Snapshot::default());
        self.loaded = false;
        self.refreshing = false;
        self.refresh_queued = false;
        self.pulling = None;
    }

    fn on_connected(&mut self, conn: Connection, window: &mut Window, cx: &mut Context<Self>) {
        let (rx, happenings, handle) = engine::watch_events(conn.docker.clone());
        self.tracker = Default::default();
        self._incidents = Some(cx.spawn_in(window, async move |this, cx| {
            while let Ok(happening) = happenings.recv().await {
                let alive = this.update_in(cx, |this, window, cx| {
                    if let Some(incident) = this.tracker.observe(&happening) {
                        this.report(&happening, incident, window, cx);
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        }));
        let task = cx.spawn_in(window, async move |this, cx| {
            while rx.recv().await.is_ok() {
                // Operations emit bursts of events; one refresh covers them.
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                while rx.try_recv().is_ok() {}
                if this.update(cx, |this, cx| this.refresh(cx)).is_err() {
                    break;
                }
            }
        });
        self._events = Some((handle, task));
        self.conn = ConnState::Connected(conn);
        self.refresh(cx);
        cx.notify();
    }
}
