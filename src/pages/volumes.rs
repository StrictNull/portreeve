//! The Volumes page.

use super::list::{cell, eid, th};
use crate::app::*;
use crate::engine::PruneKind;
use crate::ui::widgets::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::{Disableable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::ops::Range;

impl Portreeve {
    fn volume_rows_el(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.pal;
        let snap = self.snap.clone();
        let wide = self.wide();
        self.volume_rows[range]
            .to_vec()
            .into_iter()
            .map(|i| {
                let v = &snap.volumes[i];
                let name = v.name.clone();
                let in_use = v.in_use > 0;
                self.list_row(eid("vol", &v.name))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(v.name.clone()),
                    )
                    .child(cell(90.).text_color(p.muted).child(v.driver.clone()))
                    .when(wide, |d| {
                        d.child(cell(320.).text_color(p.faint).child(v.mountpoint.clone()))
                    })
                    .child(
                        div()
                            .flex_none()
                            .w(px(110.))
                            .child(h_flex().child(if in_use {
                                pill(format!("In use · {}", v.in_use), p.green)
                            } else {
                                pill("Unused", p.faint)
                            })),
                    )
                    .child(
                        h_flex()
                            .flex_none()
                            .w(px(96.))
                            .justify_end()
                            .gap(px(2.))
                            .child(
                                icon_button(
                                    eid("vol-save", &v.name),
                                    IconName::HardDriveDownload,
                                    "Back up to a .tar file",
                                )
                                .disabled(self.busy.contains(&v.name))
                                .on_click(cx.listener({
                                    let name = v.name.clone();
                                    move |this, _, window, cx| {
                                        this.backup_volume(name.clone(), window, cx)
                                    }
                                })),
                            )
                            .child(
                                icon_button(
                                    eid("vol-load", &v.name),
                                    IconName::HardDriveUpload,
                                    "Restore from a .tar file",
                                )
                                .disabled(self.busy.contains(&v.name))
                                .on_click(cx.listener({
                                    let name = v.name.clone();
                                    move |this, _, window, cx| {
                                        this.restore_volume(name.clone(), window, cx)
                                    }
                                })),
                            )
                            .child(
                                icon_button(
                                    eid("vol-rm", &v.name),
                                    IconName::Trash,
                                    if in_use {
                                        "In use by a container"
                                    } else {
                                        "Remove"
                                    },
                                )
                                .disabled(in_use)
                                .loading(self.busy.contains(&v.name))
                                .on_click(cx.listener(
                                    move |this, _, window, cx| {
                                        this.request(Act::RemoveVolume(name.clone()), window, cx)
                                    },
                                )),
                            ),
                    )
                    .into_any_element()
            })
            .collect()
    }

    pub fn volumes_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal;
        let unused = self.snap.volumes.iter().filter(|v| v.in_use == 0).count();
        v_flex()
            .flex_1()
            .min_h_0()
            .child(
                h_flex()
                    .flex_none()
                    .h(px(50.))
                    .px(px(20.))
                    .gap(px(8.))
                    .child(div().flex_1().text_color(p.muted).child(format!(
                        "{} volumes · {unused} unused",
                        self.snap.volumes.len()
                    )))
                    .child(self.prune_button(PruneKind::Volumes, "Remove unused", cx)),
            )
            .child(
                self.list_header(
                    [
                        Some(th("NAME", None)),
                        Some(th("DRIVER", Some(90.))),
                        self.wide().then(|| th("MOUNT POINT", Some(320.))),
                        Some(th("STATUS", Some(110.))),
                        Some(th("", Some(96.))),
                    ]
                    .into_iter()
                    .flatten()
                    .collect(),
                ),
            )
            .map(|d| {
                if self.volume_rows.is_empty() {
                    d.child(empty_state(
                        &p,
                        IconName::HardDrive,
                        "No volumes",
                        "Named volumes show up here.",
                    ))
                } else {
                    d.child(
                        uniform_list(
                            "volumes",
                            self.volume_rows.len(),
                            cx.processor(|this, range: Range<usize>, _, cx| {
                                this.volume_rows_el(range, cx)
                            }),
                        )
                        .track_scroll(&self.list_scroll)
                        .flex_1(),
                    )
                }
            })
    }
}
