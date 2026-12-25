//! Installing an engine, stopping it, and importing from another one.

use super::state::Install;
use super::{Portreeve, io};
use crate::engine::{self};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::*;

impl Portreeve {
    /// Offers to install or start Docker Engine, showing exactly what will run.
    pub fn request_install(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use crate::engine::install::{self, Plan};
        if self.install.as_ref().is_some_and(|i| i.running) {
            return;
        }
        let plan = install::plan();
        if let Some(reason) = install::blocker(plan) {
            // Something only the user can do; say what, and show it in Settings too.
            if plan == Plan::NeedsHomebrew {
                cx.open_url("https://brew.sh");
            }
            if plan == Plan::NeedsWsl {
                cx.open_url("https://learn.microsoft.com/windows/wsl/install");
            }
            self.install = Some(Install {
                lines: Vec::new(),
                running: false,
                error: Some(reason.clone().into()),
            });
            window.push_notification(Notification::info(reason), cx);
            cx.notify();
            return;
        }
        let commands = install::commands(plan).join("  ·  ");
        let (title, description, ok) = match plan {
            Plan::WslSetup => (
                "Set up Docker Engine in WSL?",
                format!(
                    "Portreeve creates a small WSL distribution of its own, named {}, and installs Docker Engine in it, so that Docker Desktop is not needed. \
                     This downloads Alpine Linux and its docker packages and takes a minute or two. The steps: {commands}",
                    crate::engine::wsl::DISTRO
                ),
                "Set up",
            ),
            Plan::WslStart => (
                "Start the WSL engine?",
                format!(
                    "This starts Docker Engine in the {} distribution. It keeps running when Portreeve is closed, until it is stopped in Settings. It runs: {commands}",
                    crate::engine::wsl::DISTRO
                ),
                "Start",
            ),
            Plan::Install | Plan::InstallBinaries => (
                "Install Colima?",
                format!(
                    "Colima runs Docker Engine in a small Linux virtual machine, separate from your other engines. \
                     This downloads a few hundred MB and can take several minutes. It runs: {commands}"
                ),
                "Install",
            ),
            _ => (
                "Start Colima?",
                format!(
                    "This starts the Colima virtual machine and its Docker Engine. It runs: {commands}"
                ),
                "Start",
            ),
        };
        let weak = cx.entity().downgrade();
        let description = SharedString::from(description);
        window.open_alert_dialog(cx, move |alert, _, cx| {
            let weak = weak.clone();
            alert
                .bg(cx.theme().popover)
                .title(title)
                .description(description.clone())
                .show_cancel(true)
                .ok_text(ok)
                .on_ok(move |_, window, cx| {
                    weak.update(cx, |this, cx| this.run_install(plan, window, cx))
                        .ok();
                    true
                })
        });
    }

    fn run_install(
        &mut self,
        plan: crate::engine::install::Plan,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.install = Some(Install {
            lines: Vec::new(),
            running: true,
            error: None,
        });
        cx.notify();
        let (tx, rx) = async_channel::bounded::<String>(1024);
        cx.spawn_in(window, async move |this, cx| {
            let job = io(crate::engine::install::run(plan, tx));
            let progress = async {
                while let Ok(line) = rx.recv().await {
                    let ok = this.update(cx, |this, cx| {
                        if let Some(install) = &mut this.install {
                            install.lines.push(line.into());
                            let extra = install.lines.len().saturating_sub(200);
                            install.lines.drain(..extra);
                        }
                        cx.notify();
                    });
                    if ok.is_err() {
                        break;
                    }
                }
            };
            let (result, _) = futures_util::future::join(job, progress).await;
            this.update_in(cx, |this, window, cx| {
                let Some(install) = &mut this.install else {
                    return;
                };
                install.running = false;
                match result {
                    Ok(()) => {
                        window.push_notification(
                            Notification::success(if cfg!(windows) {
                                "The WSL engine is running"
                            } else {
                                "Colima is running"
                            }),
                            cx,
                        );
                        let docker = this
                            .cfg
                            .engines
                            .iter()
                            .find(|e| e.kind == crate::engine::install::KIND && e.host.is_none())
                            .map(|e| e.name.clone());
                        this.connect(docker, false, window, cx);
                    }
                    Err(err) => {
                        install.error = Some(format!("{err:#}").into());
                        window.push_notification(
                            Notification::error(if cfg!(windows) {
                                "Setting up the WSL engine failed — see Settings for details"
                            } else {
                                "Colima setup failed — see Settings for details"
                            }),
                            cx,
                        );
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Asks before stopping the engine in WSL, since its containers stop with it.
    pub fn request_stop_engine(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.install.as_ref().is_some_and(|i| i.running) {
            return;
        }
        let weak = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, cx| {
            let weak = weak.clone();
            alert
                .bg(cx.theme().popover)
                .title("Stop the WSL engine?")
                .description(
                    "Its running containers are stopped; containers, images and volumes are kept. \
                     Start it again from Settings.",
                )
                .show_cancel(true)
                .ok_text("Stop")
                .on_ok(move |_, window, cx| {
                    weak.update(cx, |this, cx| this.stop_engine(window, cx))
                        .ok();
                    true
                })
        });
    }

    fn stop_engine(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.install = Some(Install {
            lines: vec!["Stopping Docker Engine…".into()],
            running: true,
            error: None,
        });
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = io(crate::engine::wsl::stop()).await;
            this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(()) => {
                        this.install = None;
                        window.push_notification(
                            Notification::success("The WSL engine is stopped"),
                            cx,
                        );
                        // Notice now, rather than at the next refresh.
                        this.connect(None, true, window, cx);
                    }
                    Err(err) => {
                        if let Some(install) = &mut this.install {
                            install.running = false;
                            install.error = Some(format!("{err:#}").into());
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Offers to copy everything from the engine profile `from` into the connected one.
    pub fn request_import(&mut self, from: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.import.as_ref().is_some_and(|i| i.running) {
            return;
        }
        let Some(into) = self.connected_profile().map(str::to_string) else {
            return;
        };
        let weak = cx.entity().downgrade();
        let title = SharedString::from(format!("Import everything from {from}?"));
        let description = SharedString::from(format!(
            "Images, volumes with their data, networks and containers are copied from {from} into {into}. \
             Anything that already exists in {into} is left as it is, and nothing is removed from {from}. \
             Containers arrive stopped. Large images and volumes can take a while; for a consistent copy \
             of a database volume, stop its container in {from} first."
        ));
        window.open_alert_dialog(cx, move |alert, _, cx| {
            let weak = weak.clone();
            let from = from.clone();
            alert
                .bg(cx.theme().popover)
                .title(title.clone())
                .description(description.clone())
                .show_cancel(true)
                .ok_text("Import")
                .on_ok(move |_, window, cx| {
                    weak.update(cx, |this, cx| this.run_import(from.clone(), window, cx))
                        .ok();
                    true
                })
        });
    }

    fn run_import(&mut self, from: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dst) = self.docker() else { return };
        let Some(profile) = self.cfg.engines.iter().find(|e| e.name == from).cloned() else {
            return;
        };
        self.import = Some(Install {
            lines: Vec::new(),
            running: true,
            error: None,
        });
        cx.notify();
        let (tx, rx) = async_channel::bounded::<String>(1024);
        let epoch = self.conn_epoch;
        cx.spawn_in(window, async move |this, cx| {
            let job = io(async move {
                let src = engine::connect(profile).await?;
                crate::engine::migrate::import_all(src.docker.clone(), dst, None, tx).await
            });
            let progress = async {
                while let Ok(line) = rx.recv().await {
                    let ok = this.update(cx, |this, cx| {
                        if let Some(import) = &mut this.import {
                            import.lines.push(line.into());
                            let extra = import.lines.len().saturating_sub(400);
                            import.lines.drain(..extra);
                        }
                        cx.notify();
                    });
                    if ok.is_err() {
                        break;
                    }
                }
            };
            let (result, _) = futures_util::future::join(job, progress).await;
            this.update_in(cx, |this, window, cx| {
                let Some(import) = &mut this.import else {
                    return;
                };
                import.running = false;
                let note = match result {
                    Ok(summary) if summary.failed == 0 => Notification::success(summary.describe()),
                    Ok(summary) => {
                        import.error = Some(
                            "Some items could not be copied — scroll up for the lines in red."
                                .into(),
                        );
                        Notification::warning(summary.describe())
                    }
                    Err(err) => {
                        import.error = Some(format!("{err:#}").into());
                        Notification::error(format!("Import failed: {err:#}"))
                    }
                };
                window.push_notification(note, cx);
                if this.conn_epoch == epoch {
                    this.disk_at = None;
                    this.refresh(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
