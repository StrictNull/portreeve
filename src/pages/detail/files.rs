//! The Files tab of a container, and saving and restoring volumes.

use crate::app::*;
use crate::engine::CState;
use crate::engine::files::{
    Entry, Kind, backup_volume, download, join, list, parent, restore_volume, upload,
};
use crate::ui::widgets::*;
use anyhow::Result;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{Disableable as _, Icon, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

pub struct FilesState {
    pub path: String,
    pub entries: Vec<Entry>,
    pub loading: bool,
    pub error: Option<SharedString>,
    /// What is being copied right now, if anything.
    pub busy: Option<SharedString>,
}

/// More than this many entries are not all drawn.
const SHOWN: usize = 1500;

impl Portreeve {
    /// Shows the Files tab, starting where the container's program starts.
    pub fn open_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(detail) = &mut self.detail else {
            return;
        };
        detail.tab = DetailTab::Files;
        self.focus.focus(window, cx);
        if detail.files.is_none() {
            let start = detail
                .inspect
                .as_ref()
                .and_then(|v| v.pointer("/Config/WorkingDir"))
                .and_then(|v| v.as_str())
                .filter(|dir| dir.starts_with('/'))
                .unwrap_or("/")
                .to_string();
            self.browse(start, cx);
        }
        cx.notify();
    }

    /// Lists `path` in the container whose detail is open.
    pub fn browse(&mut self, path: String, cx: &mut Context<Self>) {
        let Some(docker) = self.docker() else { return };
        let Some(detail) = &mut self.detail else {
            return;
        };
        let id = detail.id.clone();
        let files = detail.files.get_or_insert_with(|| FilesState {
            path: path.clone(),
            entries: Vec::new(),
            loading: false,
            error: None,
            busy: None,
        });
        files.path = path.clone();
        files.loading = true;
        files.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let listed = io(list(docker, id.clone(), path.clone())).await;
            this.update(cx, |this, cx| {
                let Some(detail) = this.detail.as_mut().filter(|d| d.id == id) else {
                    return;
                };
                let Some(files) = detail.files.as_mut().filter(|f| f.path == path) else {
                    return;
                };
                files.loading = false;
                match listed {
                    Ok(entries) => files.entries = entries,
                    Err(err) => {
                        files.entries.clear();
                        files.error = Some(format!("{err:#}").into());
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Runs a copy in the background, saying how it went.
    fn copy_job(
        &mut self,
        what: String,
        done: String,
        work: impl Future<Output = Result<()>> + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(files) = self.detail.as_mut().and_then(|d| d.files.as_mut()) {
            files.busy = Some(what.into());
        }
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = io(work).await;
            this.update_in(cx, |this, window, cx| {
                let note = match result {
                    Ok(()) => Notification::success(done),
                    Err(err) => Notification::error(format!("{err:#}")),
                };
                window.push_notification(note, cx);
                if let Some(files) = this.detail.as_mut().and_then(|d| d.files.as_mut()) {
                    files.busy = None;
                    let path = files.path.clone();
                    this.browse(path, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn download_entry(&mut self, entry: Entry, window: &mut Window, cx: &mut Context<Self>) {
        let Some(docker) = self.docker() else { return };
        let Some(detail) = &self.detail else { return };
        let Some(files) = &detail.files else { return };
        let (id, from) = (detail.id.clone(), join(&files.path, &entry.name));
        let folder = entry.kind == Kind::Dir;
        let suggested = if folder {
            format!("{}.tar", entry.name)
        } else {
            entry.name.clone()
        };
        let start = dirs::download_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_default();
        let chosen = cx.prompt_for_new_path(&start, Some(&suggested));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(dest))) = chosen.await else {
                return;
            };
            this.update_in(cx, |this, window, cx| {
                let done = format!("Saved {}", dest.display());
                this.copy_job(
                    format!("Copying {} out…", entry.name),
                    done,
                    download(docker, id, from, dest, folder),
                    window,
                    cx,
                );
            })
            .ok();
        })
        .detach();
    }

    fn upload_here(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(docker) = self.docker() else { return };
        let Some(detail) = &self.detail else { return };
        let Some(files) = &detail.files else { return };
        let (id, dir) = (detail.id.clone(), files.path.clone());
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: true,
            multiple: true,
            prompt: Some("Copy in".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(sources))) = chosen.await else {
                return;
            };
            if sources.is_empty() {
                return;
            }
            this.update_in(cx, |this, window, cx| {
                let count = sources.len();
                let done = if count == 1 {
                    format!("Copied 1 item into {dir}")
                } else {
                    format!("Copied {count} items into {dir}")
                };
                this.copy_job(
                    "Copying in…".into(),
                    done,
                    upload(docker, id, dir.clone(), sources),
                    window,
                    cx,
                );
            })
            .ok();
        })
        .detach();
    }

    /// Saves a volume to a file the user picks.
    pub fn backup_volume(&mut self, volume: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(docker) = self.docker() else { return };
        let start = dirs::download_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_default();
        let chosen = cx.prompt_for_new_path(&start, Some(&format!("{volume}.tar")));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(dest))) = chosen.await else {
                return;
            };
            this.update_in(cx, |this, window, cx| {
                let done = format!("Saved {volume} to {}", dest.display());
                this.volume_job(
                    volume.clone(),
                    done,
                    backup_volume(docker, volume, dest),
                    window,
                    cx,
                );
            })
            .ok();
        })
        .detach();
    }

    /// Unpacks a file the user picks into a volume, after asking.
    pub fn restore_volume(&mut self, volume: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(docker) = self.docker() else { return };
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Restore".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let Some(source) = paths.into_iter().next() else {
                return;
            };
            let weak = this.clone();
            cx.update(|window, cx| {
                let title = SharedString::from(format!("Restore {volume} from this file?"));
                let description = SharedString::from(format!(
                    "The contents of {} are unpacked into {volume}. Files of the same name are replaced; other files in the volume stay. Stop containers that use the volume first if they write to it.",
                    source.display()
                ));
                window.open_alert_dialog(cx, move |alert, _, cx| {
                    let (weak, docker) = (weak.clone(), docker.clone());
                    let (volume, source) = (volume.clone(), source.clone());
                    alert
                        .bg(gpui_kit::component::ActiveTheme::theme(cx).popover)
                        .title(title.clone())
                        .description(description.clone())
                        .show_cancel(true)
                        .ok_text("Restore")
                        .on_ok(move |_, window, cx| {
                            let (docker, volume, source) =
                                (docker.clone(), volume.clone(), source.clone());
                            weak.update(cx, |this, cx| {
                                let done = format!("Restored {volume}");
                                this.volume_job(
                                    volume.clone(),
                                    done,
                                    restore_volume(docker, volume, source),
                                    window,
                                    cx,
                                );
                            })
                            .ok();
                            true
                        })
                });
            })
            .ok();
        })
        .detach();
    }

    fn volume_job(
        &mut self,
        volume: String,
        done: String,
        work: impl Future<Output = Result<()>> + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.busy.insert(volume.clone()) {
            return;
        }
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = io(work).await;
            this.update_in(cx, |this, window, cx| {
                this.busy.remove(&volume);
                let note = match result {
                    Ok(()) => Notification::success(done),
                    Err(err) => Notification::error(format!("{volume}: {err:#}")),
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

    pub fn detail_files(&mut self, state: CState, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal;
        let mono: SharedString = self.cfg.appearance.mono_font.clone().into();
        let Some(files) = self.detail.as_ref().and_then(|d| d.files.as_ref()) else {
            return div().into_any_element();
        };
        if state != CState::Running {
            return empty_state(
                &p,
                IconName::Folder,
                "The container is not running",
                "Start it to look around inside.",
            )
            .into_any_element();
        }
        let path = files.path.clone();
        let busy = files.busy.clone();

        // The path, each part a way back up.
        let mut crumbs: Vec<(String, String)> = vec![("/".into(), "/".into())];
        let mut so_far = String::new();
        for part in path.split('/').filter(|part| !part.is_empty()) {
            so_far = format!("{so_far}/{part}");
            crumbs.push((part.to_string(), so_far.clone()));
        }
        let last = crumbs.len() - 1;
        let up = parent(&path);
        let refresh = path.clone();

        let toolbar = h_flex()
            .flex_none()
            .h(px(50.))
            .px(px(20.))
            .gap(px(8.))
            .child(
                icon_button("files-up", IconName::ArrowUp, "Up one folder")
                    .disabled(path == "/")
                    .on_click(cx.listener(move |this, _, _, cx| this.browse(up.clone(), cx))),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .gap(px(2.))
                    .font_family(mono.clone())
                    .text_size(px(12.5))
                    .children(crumbs.into_iter().enumerate().map(|(ix, (label, target))| {
                        h_flex()
                            .id(("crumb", ix))
                            .flex_none()
                            .px(px(5.))
                            .h(px(24.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .text_color(if ix == last { p.text } else { p.muted })
                            .hover(|s| s.bg(p.hover).text_color(p.text))
                            .child(if ix > 1 { format!("/{label}") } else { label })
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.browse(target.clone(), cx)),
                            )
                    })),
            )
            .when_some(busy.clone(), |d, what| {
                d.child(div().text_size(px(12.)).text_color(p.muted).child(what))
            })
            .child(
                icon_button("files-refresh", IconName::RefreshCw, "Refresh")
                    .on_click(cx.listener(move |this, _, _, cx| this.browse(refresh.clone(), cx))),
            )
            .child(
                Button::new("files-upload")
                    .small()
                    .icon(Icon::new(IconName::Upload))
                    .label("Copy in")
                    .tooltip("Copy files or folders from this machine into this folder")
                    .disabled(busy.is_some())
                    .on_click(cx.listener(|this, _, window, cx| this.upload_here(window, cx))),
            );

        let body: AnyElement = if let Some(err) = files.error.clone() {
            empty_state(
                &p,
                IconName::TriangleAlert,
                "Could not open this folder",
                &err,
            )
            .into_any_element()
        } else if files.loading && files.entries.is_empty() {
            div()
                .p(px(20.))
                .text_color(p.muted)
                .child("Looking…")
                .into_any_element()
        } else if files.entries.is_empty() {
            empty_state(
                &p,
                IconName::Folder,
                "This folder is empty",
                "Copy something in with the button above.",
            )
            .into_any_element()
        } else {
            let hidden = files.entries.len().saturating_sub(SHOWN);
            v_flex()
                .id("files-list")
                .size_full()
                .overflow_y_scroll()
                .children(
                    files
                        .entries
                        .iter()
                        .take(SHOWN)
                        .enumerate()
                        .map(|(ix, entry)| {
                            let enter = matches!(entry.kind, Kind::Dir | Kind::Link);
                            let target = join(&path, &entry.name);
                            let can_save = matches!(entry.kind, Kind::Dir | Kind::File);
                            let saved = entry.clone();
                            h_flex()
                                .id(("file", ix))
                                .flex_none()
                                .h(px(30.))
                                .px(px(14.))
                                .gap(px(10.))
                                .border_b_1()
                                .border_color(p.border.opacity(0.4))
                                .hover(|s| s.bg(p.hover.opacity(0.6)))
                                .when(enter, |d| {
                                    d.cursor_pointer().on_click(cx.listener(
                                        move |this, _, _, cx| this.browse(target.clone(), cx),
                                    ))
                                })
                                .child(icon(
                                    match entry.kind {
                                        Kind::Dir => IconName::Folder,
                                        Kind::Link => IconName::ExternalLink,
                                        _ => IconName::File,
                                    },
                                    14.,
                                    if entry.kind == Kind::Dir {
                                        p.accent
                                    } else {
                                        p.muted
                                    },
                                ))
                                .child(
                                    h_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap(px(8.))
                                        .child(div().truncate().child(entry.name.clone()))
                                        .when_some(entry.target.clone(), |d, to| {
                                            d.child(
                                                div()
                                                    .truncate()
                                                    .text_color(p.faint)
                                                    .child(format!("→ {to}")),
                                            )
                                        }),
                                )
                                .child(div().flex_none().w(px(80.)).text_color(p.muted).child(
                                    if entry.kind == Kind::File {
                                        crate::util::bytes(entry.size as i64)
                                    } else {
                                        String::new()
                                    },
                                ))
                                .child(
                                    div()
                                        .flex_none()
                                        .w(px(110.))
                                        .text_color(p.faint)
                                        .child(entry.modified.clone()),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .w(px(90.))
                                        .text_color(p.faint)
                                        .child(entry.mode.clone()),
                                )
                                .child(div().flex_none().w(px(30.)).when(can_save, |d| {
                                    d.child(
                                        icon_button(
                                            ("file-save", ix),
                                            IconName::Download,
                                            if entry.kind == Kind::Dir {
                                                "Save as a .tar archive"
                                            } else {
                                                "Save to this machine"
                                            },
                                        )
                                        .disabled(busy.is_some())
                                        .on_click(
                                            cx.listener(move |this, _, window, cx| {
                                                cx.stop_propagation();
                                                this.download_entry(saved.clone(), window, cx)
                                            }),
                                        ),
                                    )
                                }))
                        }),
                )
                .when(hidden > 0, |d| {
                    d.child(
                        div()
                            .flex_none()
                            .p(px(14.))
                            .text_color(p.faint)
                            .child(format!(
                                "…and {hidden} more. Use the shell for folders this large."
                            )),
                    )
                })
                .into_any_element()
        };

        v_flex()
            .flex_1()
            .min_h_0()
            .child(toolbar)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .mx(px(20.))
                    .mb(px(20.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(p.border)
                    .bg(p.card)
                    .overflow_hidden()
                    .font_family(mono)
                    .text_size(px(12.))
                    .child(body),
            )
            .into_any_element()
    }
}
