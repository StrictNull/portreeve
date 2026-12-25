//! Changing the configuration while the app runs.

use super::Portreeve;
use crate::config::Config;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::*;

impl Portreeve {
    /// Changes the configuration, persists it and applies whatever it affects.
    pub fn set_cfg(
        &mut self,
        edit: impl FnOnce(&mut Config),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let before = self.cfg.clone();
        edit(&mut self.cfg);
        if let Err(err) = self.cfg.save() {
            window.push_notification(
                Notification::error(format!("Could not save settings: {err}")),
                cx,
            );
        }
        self.config_changed(&before, window, cx);
    }

    fn config_changed(&mut self, before: &Config, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_theme(window, cx);
        if before.general.refresh_interval_ms != self.cfg.general.refresh_interval_ms {
            self.start_poll(window, cx);
        }
        if before.general.live_stats != self.cfg.general.live_stats {
            self.sync_stat_streams();
        }
        cx.notify();
    }

    pub fn reload_config(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let before = self.cfg.clone();
        let (cfg, warning) = Config::load();
        self.cfg = cfg;
        self.config_warning = warning.clone();
        self.config_changed(&before, window, cx);
        let note = match warning {
            Some(w) => Notification::error(format!("Config not loaded: {w}")),
            None => Notification::success("Configuration reloaded"),
        };
        window.push_notification(note, cx);
    }

    /// Moves a dashboard section up (-1) or down (+1).
    pub fn move_widget(
        &mut self,
        key: &'static str,
        by: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_cfg(
            |c| {
                let w = &mut c.dashboard.widgets;
                if let Some(at) = w.iter().position(|k| k == key) {
                    let to = at as isize + by;
                    if to >= 0 && (to as usize) < w.len() {
                        w.swap(at, to as usize);
                    }
                }
            },
            window,
            cx,
        );
    }

    /// Puts the dragged dashboard section where `target` is.
    pub fn drop_widget(
        &mut self,
        dragged: &'static str,
        target: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if dragged == target {
            return;
        }
        self.set_cfg(
            |c| {
                let w = &mut c.dashboard.widgets;
                let (Some(from), Some(to)) = (
                    w.iter().position(|k| k == dragged),
                    w.iter().position(|k| k == target),
                ) else {
                    return;
                };
                let item = w.remove(from);
                w.insert(to, item);
            },
            window,
            cx,
        );
    }

    /// Shows or hides a dashboard section.
    pub fn toggle_widget(
        &mut self,
        key: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_cfg(
            |c| {
                let w = &mut c.dashboard.widgets;
                match w.iter().position(|k| k == key) {
                    Some(at) => {
                        w.remove(at);
                    }
                    None => w.push(key.to_string()),
                }
            },
            window,
            cx,
        );
    }
}
