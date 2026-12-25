//! The Settings page.

mod controls;
mod engines;

use crate::app::*;
use crate::config::{ACCENTS, Config};
use crate::engine::EngineKind;
use crate::pages::parts::section_title;
use crate::ui::widgets::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl Portreeve {
    pub fn settings_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal;
        let cfg = self.cfg.clone();
        let section = |title: &'static str| {
            card(&p)
                .px(px(18.))
                .py(px(12.))
                .child(div().pb(px(4.)).child(section_title(title)))
        };

        let theme_ix: usize = match cfg.appearance.theme.to_lowercase().as_str() {
            "light" => 1,
            "system" => 2,
            _ => 0,
        };
        let accent = cfg.appearance.accent.to_lowercase();

        let appearance = section("Appearance")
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
            ));

        let behaviour = section("Behaviour")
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
            ));

        let notifications = section("Notifications")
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
            ));

        let update_note = self.update_note.clone().unwrap_or_else(|| {
            format!("You have version {}.", crate::system::update::CURRENT).into()
        });
        let updates = section("Updates")
            .child(self.setting(
                "Look for new versions",
                "Asks GitHub once a day whether there is a newer Portreeve. Nothing about this machine is sent.",
                Switch::new("u-check")
                    .checked(cfg.updates.check)
                    .on_click(cx.listener(|this, on: &bool, window, cx| {
                        let on = *on;
                        this.set_cfg(|c| c.updates.check = on, window, cx);
                        this.watch_for_updates(window, cx);
                    })),
            ))
            .child(
                h_flex()
                    .py(px(8.))
                    .gap(px(12.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(p.muted)
                            .child(update_note),
                    )
                    .when_some(self.update.clone(), |d, release| {
                        d.child(
                            Button::new("u-open")
                                .small()
                                .primary()
                                .label("See what is new")
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cx.open_url(&release.url)
                                })),
                        )
                    })
                    .child(
                        Button::new("u-now")
                            .small()
                            .label("Check now")
                            .loading(self.update_checking)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.check_for_update(true, window, cx)
                            })),
                    ),
            );

        let updates = updates.child(self.setting(
            "Look for newer images",
            "Asks the registries once a day whether the images on the engine have newer versions, and marks the ones that do.",
            self.toggle(
                "u-images",
                cfg.updates.images,
                |c, v| c.updates.images = v,
                cx,
            ),
        ));

        let tray_name = if cfg!(target_os = "macos") {
            "Menu bar icon"
        } else {
            "Tray icon"
        };
        let tray = section(tray_name)
            .child(self.setting(
                "Show the icon",
                "Shows how many containers are running, and starts or stops whole projects from its menu.",
                Switch::new("t-enabled")
                    .checked(cfg.tray.enabled)
                    .on_click(cx.listener(|this, on: &bool, window, cx| {
                        let on = *on;
                        this.set_cfg(|c| c.tray.enabled = on, window, cx);
                        if on {
                            crate::system::tray::install(cx);
                        } else {
                            crate::system::tray::remove(cx);
                        }
                    })),
            ))
            .child(self.setting(
                "Keep running when the window is closed",
                "Portreeve stays behind the icon, so notifications keep coming. Quit from the icon's menu.",
                self.toggle(
                    "t-keep",
                    cfg.tray.keep_running,
                    |c, v| c.tray.keep_running = v,
                    cx,
                ),
            ));

        let logs = section("Logs")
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
            ));

        let connected = self.connected_profile().map(str::to_string);
        let connecting = match &self.conn {
            ConnState::Connecting(name) => Some(name.clone()),
            _ => None,
        };
        let engines = section("Engines")
            .child(
                div()
                    .pb(px(6.))
                    .text_size(px(12.))
                    .text_color(p.faint)
                    .child("Docker Engine, Moby and Colima share one API. Each profile looks in the usual places for its kind unless you give it an endpoint."),
            )
            .children(cfg.engines.iter().enumerate().map(|(ix, profile)| {
                let is_default = profile.name == cfg.general.default_engine;
                let is_connected = connected.as_deref() == Some(profile.name.as_str());
                let name = profile.name.clone();
                let default_name = profile.name.clone();
                let custom = profile.host.is_some();
                let status = if is_connected {
                    pill("Connected", p.green)
                } else if profile.kind == EngineKind::Remote {
                    pill("Remote", p.blue)
                } else if profile.looks_available() {
                    pill("Available", p.blue)
                } else {
                    pill("Not found", p.faint)
                };
                h_flex()
                    .py(px(10.))
                    .gap(px(10.))
                    .border_t_1()
                    .border_color(p.border.opacity(0.6))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(3.))
                            .child(
                                h_flex()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(profile.name.clone()),
                                    )
                                    .child(tag(profile.kind.label(), &p))
                                    .when(is_default, |d| d.child(tag("default", &p))),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(p.faint)
                                    .child(match &profile.host {
                                        Some(h) => h.clone(),
                                        None => format!(
                                            "Auto-discover · {} locations",
                                            profile.candidates().len()
                                        ),
                                    }),
                            ),
                    )
                    .child(status)
                    .when(!is_default, |d| {
                        d.child(
                            Button::new(("eng-default", ix))
                                .small()
                                .ghost()
                                .label("Make default")
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.set_cfg(
                                        |c| c.general.default_engine = default_name.clone(),
                                        window,
                                        cx,
                                    )
                                })),
                        )
                    })
                    .when(custom && !is_connected, |d| {
                        d.child(
                            icon_button(("eng-rm", ix), IconName::Trash, "Remove profile").on_click(
                                cx.listener(move |this, _, window, cx| {
                                    this.set_cfg(
                                        |c| {
                                            if ix < c.engines.len() {
                                                c.engines.remove(ix);
                                            }
                                        },
                                        window,
                                        cx,
                                    )
                                }),
                            ),
                        )
                    })
                    .child(
                        Button::new(("eng-connect", ix))
                            .small()
                            .label(if is_connected { "Reconnect" } else { "Connect" })
                            .loading(connecting.as_deref() == Some(profile.name.as_str()))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.connect(Some(name.clone()), false, window, cx)
                            })),
                    )
            }))
            .child(
                h_flex()
                    .pt(px(10.))
                    .gap(px(8.))
                    .border_t_1()
                    .border_color(p.border.opacity(0.6))
                    .child(div().flex_1().child(Input::new(&self.host_input).small()))
                    .child(
                        Button::new("add-engine")
                            .small()
                            .icon(Icon::new(IconName::Plus))
                            .label("Add engine")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.add_engine(window, cx)
                            })),
                    ),
            )
            .child(
                div()
                    .pt(px(6.))
                    .pb(px(4.))
                    .text_size(px(12.))
                    .text_color(p.faint)
                    .child(if cfg!(windows) {
                        "Remote engines: tcp://server:2375 is unencrypted; for TLS add cert_path to the profile in the config file."
                    } else {
                        "Remote engines: ssh://user@server uses your SSH keys, like the docker CLI. tcp://server:2375 is unencrypted; for TLS add cert_path to the profile in the config file."
                    }),
            )
            .child(self.import_panel(cx))
            .when(
                cfg.engines.iter().any(|e| {
                    e.kind == crate::engine::install::KIND
                        && e.host.is_none()
                        // The engine in WSL is also stopped from here.
                        && (cfg!(windows) || !e.looks_available())
                }) || self.install.is_some(),
                |d| d.child(self.install_panel(cx)),
            )
            .child(self.setting(
                "Fall back automatically",
                "If the default engine is not running, connect to the next one that is.",
                self.toggle(
                    "fallback",
                    cfg.general.auto_fallback,
                    |c, v| c.general.auto_fallback = v,
                    cx,
                ),
            ));

        let path = Config::path();
        let open_path = path.clone();
        let file = section("Configuration file")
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
            );

        div().id("settings").flex_1().overflow_y_scroll().child(
            v_flex()
                .p(px(20.))
                .gap(px(16.))
                .max_w(px(860.))
                .child(engines)
                .child(appearance)
                .child(behaviour)
                .child(logs)
                .child(notifications)
                .when(crate::system::tray::SUPPORTED, |d| d.child(tray))
                .child(updates)
                .child(file),
        )
    }
}
