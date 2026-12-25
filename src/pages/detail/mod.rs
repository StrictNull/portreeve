//! One container: the frame around its tabs.

mod files;
mod inspect;
mod logs;
mod overview;

pub use files::FilesState;

use crate::app::*;
use crate::engine::{CState, ContainerRow};
use crate::ui::widgets::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl Portreeve {
    pub fn detail_page(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = self.pal;
        let snap = self.snap.clone();
        let Some(detail) = &self.detail else {
            return div().into_any_element();
        };
        let Some(c) = snap.containers.iter().find(|c| c.id == detail.id) else {
            return div().into_any_element();
        };
        let tab = detail.tab;
        let tab_button = |id: &'static str,
                          label: &'static str,
                          name: IconName,
                          t: DetailTab,
                          cx: &mut Context<Self>| {
            let active = tab == t;
            h_flex()
                .id(id)
                .h(px(36.))
                .px(px(12.))
                .gap(px(7.))
                .cursor_pointer()
                .border_b_2()
                .map(|d| {
                    if active {
                        d.border_color(p.accent)
                            .text_color(p.text)
                            .font_weight(FontWeight::MEDIUM)
                    } else {
                        d.border_color(gpui_kit::transparent_black())
                            .text_color(p.muted)
                            .hover(|s| s.text_color(p.text))
                    }
                })
                .child(icon(name, 14., if active { p.accent } else { p.muted }))
                .child(label)
                .on_click(cx.listener(move |this, _, window, cx| {
                    if t == DetailTab::Shell {
                        return this.open_shell(false, window, cx);
                    }
                    if t == DetailTab::Files {
                        return this.open_files(window, cx);
                    }
                    if let Some(d) = &mut this.detail {
                        d.tab = t;
                        if t == DetailTab::Logs && d.follow {
                            d.log_scroll.scroll_to_bottom();
                        }
                    }
                    this.focus.focus(window, cx);
                    cx.notify();
                }))
        };

        let copy_id = c.id.clone();
        let (edit_id, edit_name) = (c.id.clone(), c.display_name().to_string());
        let editable = c.k8s.is_none();
        let header = h_flex()
            .flex_none()
            .px(px(20.))
            .py(px(14.))
            .gap(px(12.))
            .child(
                div()
                    .size(px(38.))
                    .flex_none()
                    .rounded(px(10.))
                    .bg(p.accent_soft)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(IconName::Container, 19., p.accent)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(3.))
                    .child(
                        h_flex()
                            .gap(px(10.))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(16.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(c.display_name()),
                            )
                            .child(pill(c.state.label(), state_color(c.state, &p)))
                            .when_some(c.k8s.as_ref(), |d, k| {
                                d.child(tag(format!("Kubernetes · {}", k.namespace), &p))
                            }),
                    )
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .text_size(px(12.))
                            .text_color(p.muted)
                            .child(div().truncate().child(c.image.clone()))
                            .child(div().text_color(p.faint).child("·"))
                            .child(
                                div()
                                    .id("copy-id")
                                    .cursor_pointer()
                                    .hover(|s| s.text_color(p.text))
                                    .child(c.short_id().to_string())
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.copy(copy_id.clone(), "container ID", window, cx)
                                    })),
                            )
                            .child(div().text_color(p.faint).child("·"))
                            .child(c.status.clone()),
                    ),
            )
            .child(
                h_flex()
                    .flex_none()
                    .gap(px(6.))
                    .when(editable && self.outdated.contains(&c.image), |d| {
                        let id = c.id.clone();
                        d.child(
                            Button::new("detail-update")
                                .small()
                                .primary()
                                .icon(Icon::new(IconName::CircleArrowUp))
                                .label("Update")
                                .tooltip("Pull the newer image and replace this container with one made from it")
                                .loading(self.busy.contains(&c.id))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.update_container(id.clone(), window, cx)
                                })),
                        )
                    })
                    .when(editable, |d| {
                        d.child(
                            Button::new("detail-edit")
                                .small()
                                .icon(Icon::new(IconName::Pencil))
                                .label("Edit")
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.open_edit_form(
                                        edit_id.clone(),
                                        edit_name.clone(),
                                        window,
                                        cx,
                                    )
                                })),
                        )
                    })
                    .children(self.container_actions(c, true, cx)),
            );

        let tabs = h_flex()
            .flex_none()
            .px(px(12.))
            .border_b_1()
            .border_color(p.border)
            .child(tab_button(
                "tab-overview",
                "Overview",
                IconName::Info,
                DetailTab::Overview,
                cx,
            ))
            .child(tab_button(
                "tab-logs",
                "Logs",
                IconName::ScrollText,
                DetailTab::Logs,
                cx,
            ))
            .child(tab_button(
                "tab-shell",
                "Shell",
                IconName::SquareTerminal,
                DetailTab::Shell,
                cx,
            ))
            .child(tab_button(
                "tab-files",
                "Files",
                IconName::Folder,
                DetailTab::Files,
                cx,
            ))
            .child(tab_button(
                "tab-inspect",
                "Inspect",
                IconName::Braces,
                DetailTab::Inspect,
                cx,
            ));

        let body = match tab {
            DetailTab::Overview => self.detail_overview(c, cx).into_any_element(),
            DetailTab::Logs => self.detail_logs(cx).into_any_element(),
            DetailTab::Shell => self.detail_shell(c, cx).into_any_element(),
            DetailTab::Files => self.detail_files(c.state, cx).into_any_element(),
            DetailTab::Inspect => self.detail_inspect(cx).into_any_element(),
        };

        v_flex()
            .flex_1()
            .min_h_0()
            .child(header)
            .child(tabs)
            .child(body)
            .into_any_element()
    }

    fn detail_shell(&mut self, c: &ContainerRow, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal;
        let mono: SharedString = self.cfg.appearance.mono_font.clone().into();
        let Some(detail) = &self.detail else {
            return div().into_any_element();
        };
        let running = c.state == CState::Running;
        let open = |label: &'static str, cx: &mut Context<Self>| {
            Button::new("shell-open")
                .small()
                .icon(Icon::new(IconName::SquareTerminal))
                .label(label)
                .on_click(cx.listener(|this, _, window, cx| this.open_shell(true, window, cx)))
        };
        let Some(shell) = detail.shell.clone() else {
            let hint = if running {
                "Opens bash in the container, or sh where there is no bash."
            } else {
                "Start the container to open a shell in it."
            };
            return empty_state(&p, IconName::SquareTerminal, "No shell open", hint)
                .when(running, |d| d.child(open("Open a shell", cx)))
                .into_any_element();
        };
        // Follow the theme and the font if they change while the shell is open.
        shell.update(cx, |term, _| {
            term.pal = p;
            term.mono = mono;
        });
        let closed = shell.read(cx).closed.clone();
        v_flex()
            .flex_1()
            .min_h_0()
            .child(div().flex_1().min_h_0().p(px(12.)).child(shell))
            .when_some(closed, |d, why| {
                d.child(
                    h_flex()
                        .flex_none()
                        .px(px(16.))
                        .py(px(10.))
                        .gap(px(12.))
                        .border_t_1()
                        .border_color(p.border)
                        .text_color(p.muted)
                        .child(div().flex_1().min_w_0().truncate().child(why))
                        .when(running, |d| d.child(open("New shell", cx))),
                )
            })
            .into_any_element()
    }
}
