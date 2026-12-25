//! How the app looks and behaves, and the file all of it is kept in.

use crate::app::*;
use crate::config::{ACCENTS, Config};
use crate::pages::parts::section;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::{Icon, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl Portreeve {
    pub(super) fn settings_appearance(&self, cx: &mut Context<Self>) -> Div {
        let p = self.pal;
        let cfg = &self.cfg;
        let theme_ix: usize = match cfg.appearance.theme.to_lowercase().as_str() {
            "light" => 1,
            "system" => 2,
            _ => 0,
        };
        let accent = cfg.appearance.accent.to_lowercase();

        section("Appearance", &p)
            .child(self.setting(
                "Theme",
                "System follows your desktop's appearance.",
                self.choice(
                    "theme",
                    &[(0usize, "Dark"), (1, "Light"), (2, "System")],
                    theme_ix,
                    |c, v| c.appearance.theme = ["dark", "light", "system"][v].into(),
                    cx,
                ),
            ))
            .child(self.setting(
                "Accent colour",
                "Any hex colour can be set in the config file.",
                h_flex().gap(px(8.)).children(ACCENTS.iter().enumerate().map(|(ix, (name, rgb_value))| {
                    let name = *name;
                    let color: Hsla = rgb(*rgb_value).into();
                    let active = accent == name;
                    div()
                        .id(("accent", ix))
                        .size(px(24.))
                        .rounded_full()
                        .cursor_pointer()
                        .border_2()
                        .border_color(if active { p.text } else { p.card })
                        .p(px(2.))
                        .child(div().size_full().rounded_full().bg(color))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.set_cfg(|c| c.appearance.accent = name.into(), window, cx)
                        }))
                })),
            ))
            .child(self.setting(
                "Liquid glass",
                "The whole window turns translucent, blurring whatever is behind it.",
                self.toggle("glass", cfg.appearance.glass, |c, v| c.appearance.glass = v, cx),
            ))
            .when(cfg.appearance.glass, |d| {
                d.child(self.setting(
                    "Glass strength",
                    "How much shows through. Any value from 0 to 100 can be set in the config file.",
                    self.choice(
                        "glass-strength",
                        &[(20u8, "20%"), (35, "35%"), (50, "50%"), (65, "65%"), (80, "80%"), (95, "95%")],
                        cfg.appearance.glass_strength,
                        |c, v| c.appearance.glass_strength = v,
                        cx,
                    ),
                ))
            })
            .child(self.setting(
                "Compact rows",
                "Fit more rows on screen.",
                self.toggle("compact", cfg.appearance.compact, |c, v| c.appearance.compact = v, cx),
            ))
    }

    pub(super) fn settings_behaviour(&self, cx: &mut Context<Self>) -> Div {
        let p = self.pal;
        let cfg = &self.cfg;
        section("Behaviour", &p)
            .child(self.setting(
                "Confirm destructive actions",
                "Ask before removing or cleaning up anything.",
                self.toggle(
                    "confirm",
                    cfg.general.confirm_destructive,
                    |c, v| c.general.confirm_destructive = v,
                    cx,
                ),
            ))
            .child(self.setting(
                "Group by Compose project",
                "Show containers of one project together.",
                self.toggle(
                    "group",
                    cfg.general.group_by_project,
                    |c, v| c.general.group_by_project = v,
                    cx,
                ),
            ))
            .child(self.setting(
                "Live statistics",
                "Stream CPU and memory for running containers.",
                self.toggle(
                    "stats",
                    cfg.general.live_stats,
                    |c, v| c.general.live_stats = v,
                    cx,
                ),
            ))
            .child(self.setting(
                "Background refresh",
                "Changes appear instantly through engine events; this is the safety net.",
                self.choice(
                    "interval",
                    &[
                        (1000u64, "1s"),
                        (2000, "2s"),
                        (5000, "5s"),
                        (10_000, "10s"),
                        (30_000, "30s"),
                    ],
                    cfg.general.refresh_interval_ms,
                    |c, v| c.general.refresh_interval_ms = v,
                    cx,
                ),
            ))
            .child(self.setting(
                "Stop timeout",
                "How long a container gets to shut down before it is killed.",
                self.choice(
                    "timeout",
                    &[
                        (0i32, "0s"),
                        (5, "5s"),
                        (10, "10s"),
                        (30, "30s"),
                        (60, "60s"),
                    ],
                    cfg.general.stop_timeout_secs,
                    |c, v| c.general.stop_timeout_secs = v,
                    cx,
                ),
            ))
            .child(self.setting(
                "Start page",
                "What opens when Portreeve launches.",
                self.choice(
                    "start",
                    &[(0usize, "Dashboard"), (1, "Containers"), (2, "Images")],
                    match cfg.general.start_page.to_lowercase().as_str() {
                        "containers" => 1,
                        "images" => 2,
                        _ => 0,
                    },
                    |c, v| c.general.start_page = ["dashboard", "containers", "images"][v].into(),
                    cx,
                ),
            ))
    }

    pub(super) fn settings_logs(&self, cx: &mut Context<Self>) -> Div {
        let p = self.pal;
        let cfg = &self.cfg;
        section("Logs", &p)
            .child(self.setting(
                "History",
                "Lines loaded when a log view opens.",
                self.choice(
                    "tail",
                    &[
                        (100u32, "100"),
                        (500, "500"),
                        (2000, "2,000"),
                        (10_000, "10,000"),
                    ],
                    cfg.logs.tail,
                    |c, v| c.logs.tail = v,
                    cx,
                ),
            ))
            .child(self.setting(
                "Follow by default",
                "Keep the newest output in view.",
                self.toggle("log-follow", cfg.logs.follow, |c, v| c.logs.follow = v, cx),
            ))
            .child(self.setting(
                "Timestamps by default",
                "Prefix each line with the time the engine recorded.",
                self.toggle(
                    "log-ts",
                    cfg.logs.timestamps,
                    |c, v| c.logs.timestamps = v,
                    cx,
                ),
            ))
    }

    pub(super) fn settings_notifications(&self, cx: &mut Context<Self>) -> Div {
        let p = self.pal;
        let cfg = &self.cfg;
        section("Notifications", &p)
            .child(self.setting(
                "A container stops with an error",
                "It exited on its own with a non-zero code, or ran out of memory. Stopping one yourself does not count.",
                self.toggle(
                    "n-exited",
                    cfg.notifications.exited,
                    |c, v| c.notifications.exited = v,
                    cx,
                ),
            ))
            .child(self.setting(
                "A container turns unhealthy",
                "Its health check started failing.",
                self.toggle(
                    "n-unhealthy",
                    cfg.notifications.unhealthy,
                    |c, v| c.notifications.unhealthy = v,
                    cx,
                ),
            ))
            .child(self.setting(
                "A container keeps restarting",
                "It went down three times within a minute. Said once per bout.",
                self.toggle(
                    "n-loop",
                    cfg.notifications.restart_loop,
                    |c, v| c.notifications.restart_loop = v,
                    cx,
                ),
            ))
            .child(self.setting(
                "System notifications",
                "Also post these to the system while Portreeve is in the background.",
                self.toggle(
                    "n-system",
                    cfg.notifications.system,
                    |c, v| c.notifications.system = v,
                    cx,
                ),
            ))
    }

    pub(super) fn settings_file(&self, cx: &mut Context<Self>) -> Div {
        let p = self.pal;
        let path = Config::path();
        let open_path = path.clone();

        section("Configuration file", &p)
            .when_some(self.config_warning.clone(), |d, warning| {
                d.child(
                    div()
                        .my(px(6.))
                        .p(px(10.))
                        .rounded(px(8.))
                        .bg(p.red.opacity(0.12))
                        .text_color(p.red)
                        .text_size(px(12.))
                        .child(format!("Using defaults — {warning}")),
                )
            })
            .child(self.setting(
                "Everything here is stored as TOML",
                "More options, such as the monospace font and log buffer size, live in the file.",
                h_flex()
                    .gap(px(8.))
                    .child(
                        Button::new("open-config")
                            .small()
                            .icon(Icon::new(IconName::ExternalLink))
                            .label("Open")
                            .on_click(move |_, _, _| {
                                let _ = if cfg!(target_os = "macos") {
                                    std::process::Command::new("open")
                                        .arg("-t")
                                        .arg(&open_path)
                                        .spawn()
                                } else if cfg!(windows) {
                                    std::process::Command::new("notepad").arg(&open_path).spawn()
                                } else {
                                    std::process::Command::new("xdg-open").arg(&open_path).spawn()
                                };
                            }),
                    )
                    .child(
                        Button::new("reload-config")
                            .small()
                            .icon(Icon::new(IconName::RefreshCw))
                            .label("Reload")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.reload_config(window, cx)
                            })),
                    ),
            ))
            .child(
                div()
                    .pb(px(6.))
                    .text_size(px(12.))
                    .text_color(p.faint)
                    .child(path.display().to_string()),
            )
    }
}
