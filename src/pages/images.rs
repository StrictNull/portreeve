//! The Images page.

use super::list::{cell, eid, th};
use crate::app::*;
use crate::engine::PruneKind;
use crate::ui::widgets::*;
use crate::util;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::ops::Range;

impl Portreeve {
    fn image_rows_el(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.pal;
        let snap = self.snap.clone();
        let mono: SharedString = self.cfg.appearance.mono_font.clone().into();
        let wide = self.wide();
        self.image_rows[range]
            .to_vec()
            .into_iter()
            .map(|i| {
                let im = &snap.images[i];
                let reference = im.reference();
                let key = format!("{}-{}", im.id, im.tag);
                let busy = self.busy.contains(&reference);
                let copy_ref = reference.clone();
                let run_ref = reference.clone();
                let pull_ref = reference.clone();
                let outdated = self.outdated.contains(&reference);
                let in_use = im.in_use > 0;
                self.list_row(eid("img", &key))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .when(im.dangling, |d| d.text_color(p.muted))
                            .child(im.name.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(px(150.))
                            .child(h_flex().child(tag(im.tag.clone(), &p))),
                    )
                    .when(wide, |d| {
                        d.child(
                            cell(110.)
                                .font_family(mono.clone())
                                .text_size(px(12.))
                                .text_color(p.muted)
                                .child(im.short_id().to_string()),
                        )
                    })
                    .child(cell(80.).text_color(p.muted).child(util::bytes(im.size)))
                    .child(cell(120.).text_color(p.faint).child(util::ago(im.created)))
                    .child(
                        div()
                            .flex_none()
                            .w(px(90.))
                            .child(h_flex().child(if outdated {
                                pill("Update", p.accent)
                            } else if in_use {
                                pill("In use", p.green)
                            } else {
                                pill("Unused", p.faint)
                            })),
                    )
                    .child(
                        h_flex()
                            .flex_none()
                            .w(px(120.))
                            .justify_end()
                            .gap(px(2.))
                            .when(outdated, |d| {
                                d.child(
                                    icon_button(
                                        eid("img-update", &key),
                                        IconName::CircleArrowUp,
                                        "Pull the newer version",
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, window, cx| {
                                            this.pull_reference(pull_ref.clone(), window, cx)
                                        },
                                    )),
                                )
                            })
                            .child(
                                icon_button(
                                    eid("img-run", &key),
                                    IconName::Play,
                                    "Run a container",
                                )
                                .on_click(cx.listener(
                                    move |this, _, window, cx| {
                                        this.open_run_form(Some(run_ref.clone()), window, cx)
                                    },
                                )),
                            )
                            .child(
                                icon_button(
                                    eid("img-copy", &key),
                                    IconName::Copy,
                                    "Copy reference",
                                )
                                .on_click(cx.listener(
                                    move |this, _, window, cx| {
                                        this.copy(copy_ref.clone(), "image reference", window, cx)
                                    },
                                )),
                            )
                            .child(
                                icon_button(eid("img-rm", &key), IconName::Trash, "Remove")
                                    .loading(busy)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.request(
                                            Act::RemoveImage {
                                                reference: reference.clone(),
                                                in_use,
                                            },
                                            window,
                                            cx,
                                        )
                                    })),
                            ),
                    )
                    .into_any_element()
            })
            .collect()
    }

    pub fn images_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal;
        let pulling = self.pulling.clone();
        v_flex()
            .flex_1()
            .min_h_0()
            .child(
                h_flex()
                    .flex_none()
                    .h(px(50.))
                    .px(px(20.))
                    .gap(px(8.))
                    .child(div().w(px(320.)).child(
                        Input::new(&self.pull_input).small().prefix(icon(
                            IconName::Download,
                            14.,
                            p.faint,
                        )),
                    ))
                    .child(
                        Button::new("pull")
                            .small()
                            .primary()
                            .label("Pull")
                            .loading(pulling.is_some())
                            .on_click(cx.listener(|this, _, window, cx| this.pull(window, cx))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(p.muted)
                            .when_some(pulling, |d, line| d.child(line)),
                    )
                    .child(
                        Button::new("check-images")
                            .small()
                            .icon(Icon::new(IconName::RefreshCw))
                            .label("Check for updates")
                            .tooltip("Ask the registries whether these images have newer versions")
                            .loading(self.image_checking)
                            .on_click(cx.listener(|this, _, _, cx| this.check_images(cx))),
                    )
                    .child(self.prune_button(PruneKind::Images, "Remove unused", cx)),
            )
            .child(
                self.list_header(
                    [
                        Some(th("REPOSITORY", None)),
                        Some(th("TAG", Some(150.))),
                        self.wide().then(|| th("ID", Some(110.))),
                        Some(th("SIZE", Some(80.))),
                        Some(th("CREATED", Some(120.))),
                        Some(th("STATUS", Some(90.))),
                        Some(th("", Some(120.))),
                    ]
                    .into_iter()
                    .flatten()
                    .collect(),
                ),
            )
            .map(|d| {
                if self.image_rows.is_empty() {
                    d.child(empty_state(
                        &p,
                        IconName::Layers,
                        "No images",
                        "Pull an image above to get started.",
                    ))
                } else {
                    d.child(
                        uniform_list(
                            "images",
                            self.image_rows.len(),
                            cx.processor(|this, range: Range<usize>, _, cx| {
                                this.image_rows_el(range, cx)
                            }),
                        )
                        .track_scroll(&self.list_scroll)
                        .flex_1(),
                    )
                }
            })
    }
}
