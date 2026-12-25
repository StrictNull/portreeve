//! Installing, adding and importing from engines.

use crate::app::*;
use crate::engine::{EngineKind, EngineProfile};
use crate::pages::parts::section;
use crate::ui::widgets::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl Portreeve {
    pub(super) fn settings_engines(&self, cx: &mut Context<Self>) -> Div {
        let p = self.pal;
        let cfg = &self.cfg;
        section("Engines", &p)
            .child(
                div()
                    .pb(px(6.))
                    .text_size(px(12.))
                    .text_color(p.faint)
                    .child("Docker Engine, Moby and Colima share one API. Each profile looks in the usual places for its kind unless you give it an endpoint."),
            )
            .children((0..cfg.engines.len()).map(|ix| self.engine_row(ix, cx)))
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
            ))
    }

    /// One engine profile: what it is, whether it answers, and connecting to it.
    fn engine_row(&self, ix: usize, cx: &mut Context<Self>) -> Div {
        let p = self.pal;
        let cfg = &self.cfg;
        let profile = &cfg.engines[ix];
        let connected = self.connected_profile().map(str::to_string);
        let connecting = match &self.conn {
            ConnState::Connecting(name) => Some(name.clone()),
            _ => None,
        };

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
    }

    /// Offer to install or start Docker Engine, with live output while it runs.
    pub(super) fn install_panel(&self, cx: &mut Context<Self>) -> Div {
        use crate::engine::install::{self, Plan};
        let p = self.pal;
        let plan = install::plan();
        let running = self.install.as_ref().is_some_and(|i| i.running);
        // Connected to the engine in WSL: all there is left to offer is stopping it.
        let stops = self.connected_distro() == Some(crate::engine::wsl::DISTRO);
        let (hint, label) = match plan {
            _ if stops => (
                "Running, and it keeps running when Portreeve is closed. Stopping it stops its containers; nothing is removed.",
                "Stop the engine",
            ),
            Plan::WslSetup => (
                "Not set up. Portreeve can create a small WSL distribution with Docker Engine in it, so that Docker Desktop is not needed.",
                "Set up the engine",
            ),
            Plan::WslStart => ("Set up but not running.", "Start the engine"),
            Plan::NeedsWsl => (
                "Not set up. Windows Subsystem for Linux has to be turned on first.",
                "How to turn it on",
            ),
            Plan::Install => (
                "Not installed. Portreeve can install it with Homebrew, alongside your other engines.",
                "Install Colima",
            ),
            Plan::Start => ("Installed but not running.", "Start Colima"),
            Plan::InstallBinaries => (
                "Not installed. Portreeve can download Colima and Lima into ~/.local, without administrator rights.",
                "Install Colima",
            ),
            Plan::NeedsHomebrew => (
                "Not installed. Installing it needs Homebrew first.",
                "Get Homebrew",
            ),
            Plan::NeedsQemu => (
                "Not installed. Colima needs QEMU from your distribution first.",
                "How to install",
            ),
        };
        v_flex()
            .py(px(10.))
            .gap(px(10.))
            .border_t_1()
            .border_color(p.border.opacity(0.6))
            .child(
                h_flex()
                    .gap(px(16.))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(div().child(if cfg!(windows) {
                                "Docker Engine in WSL"
                            } else {
                                "Colima on this computer"
                            }))
                            .child(div().text_size(px(12.)).text_color(p.faint).child(hint)),
                    )
                    .child(
                        Button::new("install-docker")
                            .small()
                            .primary()
                            .icon(Icon::new(IconName::Download))
                            .label(label)
                            .loading(running)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if stops {
                                    this.request_stop_engine(window, cx)
                                } else {
                                    this.request_install(window, cx)
                                }
                            })),
                    ),
            )
            .when_some(self.install.as_ref(), |d, install| {
                d.child(self.job_log("install-log", install))
            })
    }

    /// What a background job printed, and its error if it failed. While it runs
    /// only the latest lines show; afterwards the whole log can be scrolled.
    fn job_log(&self, id: &'static str, job: &Install) -> impl IntoElement + use<> {
        let p = self.pal;
        let mono: SharedString = self.cfg.appearance.mono_font.clone().into();
        let from = if job.running {
            job.lines.len().saturating_sub(10)
        } else {
            0
        };
        v_flex()
            .id(id)
            .max_h(px(260.))
            .overflow_y_scroll()
            .p(px(10.))
            .gap(px(2.))
            .rounded(px(8.))
            .bg(p.bg)
            .border_1()
            .border_color(p.border)
            .font_family(mono)
            .text_size(px(11.5))
            .text_color(p.muted)
            .children(job.lines[from..].iter().map(|l| {
                // Failures are marked with "!" by the job; make them stand out and wrap.
                let failed = l.trim_start().starts_with('!');
                div()
                    .flex_none()
                    .when(failed, |d| d.text_color(p.red))
                    .when(!failed, |d| d.truncate())
                    .child(l.clone())
            }))
            .when(job.lines.is_empty(), |d| d.child("Starting…"))
            .when_some(job.error.clone(), |d, err| {
                d.child(div().flex_none().pt(px(4.)).text_color(p.red).child(err))
            })
    }

    /// Copy another engine's images, volumes, networks and containers into this one.
    pub(super) fn import_panel(&self, cx: &mut Context<Self>) -> Div {
        let p = self.pal;
        let connected = self.connected_profile().map(str::to_string);
        let running = self.import.as_ref().is_some_and(|i| i.running);
        let sources: Vec<String> = self
            .cfg
            .engines
            .iter()
            .filter(|e| Some(&e.name) != connected.as_ref())
            .filter(|e| e.kind == EngineKind::Remote || e.looks_available())
            .map(|e| e.name.clone())
            .collect();
        let hint = match (&connected, sources.is_empty()) {
            (None, _) => "Connect to an engine first.".to_string(),
            (Some(into), true) => format!("No other running engine to import into {into} from."),
            (Some(into), false) => format!(
                "Copy images, volumes with their data, networks and containers into {into}. Existing items are kept."
            ),
        };
        v_flex()
            .py(px(10.))
            .gap(px(10.))
            .border_t_1()
            .border_color(p.border.opacity(0.6))
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(div().child("Import from another engine"))
                            .child(div().text_size(px(12.)).text_color(p.faint).child(hint)),
                    )
                    .when(connected.is_some(), |d| {
                        d.children(sources.into_iter().enumerate().map(|(ix, name)| {
                            Button::new(("import-from", ix))
                                .small()
                                .icon(Icon::new(IconName::Download))
                                .label(format!("From {name}"))
                                .loading(running)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.request_import(name.clone(), window, cx)
                                }))
                        }))
                    }),
            )
            .when_some(self.import.as_ref(), |d, import| {
                d.child(self.job_log("import-log", import))
            })
    }

    pub(super) fn add_engine(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let host = self.host_input.read(cx).value().trim().to_string();
        if host.is_empty() {
            return;
        }
        let remote = !(host.starts_with("unix://")
            || host.starts_with("npipe://")
            || host.starts_with("wsl://")
            || host.starts_with('/'));
        let (kind, base) = if remote {
            // Name a remote after its machine: ssh://deploy@build01:22 → build01.
            let machine = host
                .split("://")
                .last()
                .unwrap_or(&host)
                .rsplit('@')
                .next()
                .unwrap_or("")
                .split([':', '/'])
                .next()
                .unwrap_or("")
                .to_string();
            (
                EngineKind::Remote,
                if machine.is_empty() {
                    "Remote".to_string()
                } else {
                    machine
                },
            )
        } else {
            (EngineKind::Docker, "Docker Engine (custom)".to_string())
        };
        let mut name = base.clone();
        let mut n = 2;
        while self.cfg.engines.iter().any(|e| e.name == name) {
            name = format!("{base} {n}");
            n += 1;
        }
        self.set_cfg(
            |c| {
                c.engines.push(EngineProfile {
                    name,
                    kind,
                    host: Some(host),
                    cert_path: None,
                })
            },
            window,
            cx,
        );
        self.host_input
            .update(cx, |s, cx| s.set_value("", window, cx));
    }
}
