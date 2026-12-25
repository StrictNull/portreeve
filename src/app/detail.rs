//! Opening a container: its details, logs and shell.

use super::state::{Detail, DetailTab, Page};
use super::{Portreeve, io};
use crate::engine::{self, CState};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

impl Portreeve {
    pub fn open_detail(
        &mut self,
        id: String,
        tab: DetailTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let log_filter = cx.new(|cx| InputState::new(window, cx).placeholder("Filter logs…"));
        let sub = cx.subscribe_in(&log_filter, window, |_, _, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                cx.notify();
            }
        });
        let last_state = self
            .snap
            .containers
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.state);
        // Stay on the list the container was opened from; elsewhere pick its home.
        if !matches!(
            self.page,
            Page::Containers | Page::Kubernetes | Page::Topology
        ) {
            let kube = self
                .snap
                .containers
                .iter()
                .any(|c| c.id == id && c.k8s.is_some());
            self.page = if kube {
                Page::Kubernetes
            } else {
                Page::Containers
            };
        }
        self.detail = Some(Detail {
            id,
            tab,
            logs: VecDeque::new(),
            follow: self.cfg.logs.follow,
            timestamps: self.cfg.logs.timestamps,
            log_scroll: UniformListScrollHandle::new(),
            inspect_scroll: UniformListScrollHandle::new(),
            log_filter,
            inspect: None,
            inspect_lines: Arc::new(Vec::new()),
            shell: None,
            files: None,
            last_state,
            _shell_sub: None,
            _log_stream: None,
            _log_task: None,
            _filter_sub: sub,
        });
        self.start_logs(true, cx);
        self.load_inspect(cx);
        cx.notify();
    }

    /// Shows the Shell tab, opening a shell if there is none (or a new one,
    /// with `fresh`).
    pub fn open_shell(&mut self, fresh: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(docker) = self.docker() else { return };
        let pal = self.pal;
        let mono: SharedString = self.cfg.appearance.mono_font.clone().into();
        let Some(detail) = &mut self.detail else {
            return;
        };
        let running = self
            .snap
            .containers
            .iter()
            .any(|c| c.id == detail.id && c.state == CState::Running);
        detail.tab = DetailTab::Shell;
        if fresh {
            detail.shell = None;
        }
        if detail.shell.is_none() && running {
            let id = detail.id.clone();
            let shell =
                cx.new(|cx| crate::ui::terminal::TerminalView::new(docker, id, pal, mono, cx));
            // The tab shows when the shell has ended.
            detail._shell_sub = Some(cx.observe(&shell, |_, _, cx| cx.notify()));
            detail.shell = Some(shell);
        }
        if let Some(shell) = &detail.shell {
            let focus = shell.read(cx).focus.clone();
            focus.focus(window, cx);
        }
        cx.notify();
    }

    /// (Re)attaches the log stream. `history` refetches the configured tail;
    /// without it only new output is appended to what is already shown.
    pub fn start_logs(&mut self, history: bool, cx: &mut Context<Self>) {
        let Some(docker) = self.docker() else { return };
        let tail = if history { self.cfg.logs.tail } else { 0 };
        let Some(detail) = &mut self.detail else {
            return;
        };
        if history {
            detail.logs.clear();
        }
        let id = detail.id.clone();
        let (rx, handle) = engine::watch_logs(docker, id.clone(), tail, detail.timestamps);
        let max_lines = self.cfg.logs.max_lines;
        let task = cx.spawn(async move |this, cx| {
            while let Ok(first) = rx.recv().await {
                let mut batch = vec![first];
                while batch.len() < 5000 {
                    match rx.try_recv() {
                        Ok(line) => batch.push(line),
                        Err(_) => break,
                    }
                }
                let alive = this.update(cx, |this, cx| {
                    let Some(detail) = this.detail.as_mut().filter(|d| d.id == id) else {
                        return false;
                    };
                    for line in batch {
                        detail.logs.push_back((line.text.into(), line.stderr));
                    }
                    while detail.logs.len() > max_lines {
                        detail.logs.pop_front();
                    }
                    if detail.follow {
                        detail.log_scroll.scroll_to_bottom();
                    }
                    cx.notify();
                    true
                });
                if !matches!(alive, Ok(true)) {
                    break;
                }
                // One repaint per frame is plenty, however fast a container logs.
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
            }
        });
        detail._log_stream = Some(handle);
        detail._log_task = Some(task);
    }

    pub(super) fn load_inspect(&mut self, cx: &mut Context<Self>) {
        let Some(docker) = self.docker() else { return };
        let Some(id) = self.detail.as_ref().map(|d| d.id.clone()) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let result = io(engine::inspect_container(docker, id.clone())).await;
            this.update(cx, |this, cx| {
                let Some(detail) = this.detail.as_mut().filter(|d| d.id == id) else {
                    return;
                };
                if let Ok(value) = result {
                    let pretty = serde_json::to_string_pretty(&value).unwrap_or_default();
                    detail.inspect_lines = Arc::new(
                        pretty
                            .lines()
                            .map(|l| SharedString::from(l.to_string()))
                            .collect(),
                    );
                    detail.inspect = Some(value);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}
