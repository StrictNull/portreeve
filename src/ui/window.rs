//! The window: its frame, and what fills it before an engine is connected.

use super::widgets::{card, icon};
use crate::app::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

/// Empty area that moves the window, standing in for the hidden title bar.
pub(super) fn drag_region() -> Div {
    if cfg!(windows) {
        // Windows moves, snaps and maximises the window itself once told
        // that this is its caption.
        return div().window_control_area(WindowControlArea::Drag);
    }
    div().on_mouse_down(MouseButton::Left, |ev, window, _| {
        if ev.click_count == 2 {
            window.titlebar_double_click();
        } else {
            window.start_window_move();
        }
    })
}

/// Minimise, maximise and close. With the title bar hidden, Windows leaves
/// drawing these to the app and handles the clicks itself.
pub(super) fn window_buttons(p: &Pal, maximized: bool) -> Div {
    let (muted, hover) = (p.muted, p.hover);
    let button = |id: &'static str, name: IconName, area: WindowControlArea| {
        let close = area == WindowControlArea::Close;
        div()
            .id(id)
            .w(px(46.))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .text_color(muted)
            .hover(move |s| {
                if close {
                    s.bg(rgb(0xe81123)).text_color(rgb(0xffffff))
                } else {
                    s.bg(hover)
                }
            })
            .window_control_area(area)
            .child(Icon::new(name).size(px(14.)))
    };
    h_flex()
        .h_full()
        .flex_none()
        .child(button(
            "window-minimize",
            IconName::WindowMinimize,
            WindowControlArea::Min,
        ))
        .child(button(
            "window-maximize",
            if maximized {
                IconName::WindowRestore
            } else {
                IconName::WindowMaximize
            },
            WindowControlArea::Max,
        ))
        .child(button(
            "window-close",
            IconName::WindowClose,
            WindowControlArea::Close,
        ))
}

impl Portreeve {
    fn connecting_screen(&self, name: &str) -> Div {
        let p = self.pal;
        v_flex()
            .flex_1()
            .items_center()
            .justify_center()
            .gap(px(12.))
            .child(Spinner::new())
            .child(
                div()
                    .text_color(p.muted)
                    .child(format!("Connecting to {name}…")),
            )
    }

    fn failed_screen(&self, error: &str, cx: &mut Context<Self>) -> Div {
        let p = self.pal;
        v_flex().flex_1().items_center().justify_center().child(
            card(&p)
                .w(px(520.))
                .p(px(24.))
                .gap(px(14.))
                .child(
                    h_flex()
                        .gap(px(12.))
                        .child(
                            div()
                                .size(px(40.))
                                .rounded(px(10.))
                                .bg(p.red.opacity(0.14))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icon(IconName::Unplug, 20., p.red)),
                        )
                        .child(
                            v_flex()
                                .child(
                                    div()
                                        .text_size(px(16.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child("No container engine reachable"),
                                )
                                .child(div().text_color(p.muted).child(
                                    "Portreeve keeps looking and connects as soon as one starts.",
                                )),
                        ),
                )
                .child(
                    v_flex()
                        .p(px(12.))
                        .gap(px(4.))
                        .rounded(px(8.))
                        .bg(p.bg)
                        .border_1()
                        .border_color(p.border)
                        .text_size(px(12.))
                        .text_color(p.muted)
                        .children(error.lines().map(|l| div().child(l.to_string()))),
                )
                .child(
                    h_flex()
                        .gap(px(8.))
                        .child(Button::new("retry").primary().label("Try again").on_click(
                            cx.listener(|this, _, window, cx| this.connect(None, true, window, cx)),
                        ))
                        .child(
                            Button::new("install-docker-failed")
                                .label(match crate::engine::install::plan() {
                                    crate::engine::install::Plan::WslStart => {
                                        "Start the WSL engine"
                                    }
                                    _ if cfg!(windows) => "Set up the WSL engine",
                                    _ => "Set up Colima",
                                })
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.go(Page::Settings, window, cx);
                                    this.request_install(window, cx);
                                })),
                        )
                        .child(
                            Button::new("to-settings")
                                .label("Engine settings")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.go(Page::Settings, window, cx)
                                })),
                        ),
                ),
        )
    }
}

impl Render for Portreeve {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.rebuild_rows(cx);
        crate::system::tray::update(self.tray_summary(), cx);
        let sidebar_w = if self.cfg.appearance.sidebar_collapsed {
            64.
        } else {
            228.
        };
        self.main_w = f32::from(window.viewport_size().width) - sidebar_w;
        self.main_h = f32::from(window.viewport_size().height) - 102.;
        let p = self.pal;

        let body: AnyElement = if self.page == Page::Settings {
            self.settings_page(cx).into_any_element()
        } else {
            match &self.conn {
                ConnState::Connecting(name) => self.connecting_screen(name).into_any_element(),
                ConnState::Failed(err) => {
                    let err = err.clone();
                    self.failed_screen(&err, cx).into_any_element()
                }
                ConnState::Connected(_) if !self.loaded => {
                    self.connecting_screen("engine").into_any_element()
                }
                ConnState::Connected(_) if self.form.is_some() => {
                    self.form_page(cx).into_any_element()
                }
                ConnState::Connected(_) if self.compose.is_some() => {
                    self.compose_page(cx).into_any_element()
                }
                ConnState::Connected(_) if self.plogs.is_some() => {
                    self.project_logs_page(cx).into_any_element()
                }
                ConnState::Connected(_) if self.detail.is_some() => {
                    self.detail_page(window, cx).into_any_element()
                }
                ConnState::Connected(_) => match self.page {
                    Page::Dashboard => self.dashboard_page(cx).into_any_element(),
                    Page::Containers => self.containers_page(window, cx).into_any_element(),
                    Page::Kubernetes => self.kubernetes_page(cx).into_any_element(),
                    Page::Images => self.images_page(cx).into_any_element(),
                    Page::Volumes => self.volumes_page(cx).into_any_element(),
                    Page::Networks => self.networks_page(cx).into_any_element(),
                    Page::Topology => self.topology_page(cx).into_any_element(),
                    Page::Activity => self.activity_page(cx).into_any_element(),
                    Page::Settings => unreachable!(),
                },
            }
        };

        div()
            .id("portreeve")
            .key_context("Portreeve")
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .flex()
            // In glass mode the window root already paints the one tint layer.
            .when(!p.glass, |d| d.bg(p.bg))
            .text_color(p.text)
            .text_size(px(13.))
            .on_action(cx.listener(|this, _: &GoDashboard, w, cx| this.go(Page::Dashboard, w, cx)))
            .on_action(
                cx.listener(|this, _: &GoContainers, w, cx| this.go(Page::Containers, w, cx)),
            )
            .on_action(
                cx.listener(|this, _: &GoKubernetes, w, cx| this.go(Page::Kubernetes, w, cx)),
            )
            .on_action(cx.listener(|this, _: &GoTopology, w, cx| this.go(Page::Topology, w, cx)))
            .on_action(cx.listener(|this, _: &GoActivity, w, cx| this.go(Page::Activity, w, cx)))
            .on_action(cx.listener(|this, _: &GoImages, w, cx| this.go(Page::Images, w, cx)))
            .on_action(cx.listener(|this, _: &GoVolumes, w, cx| this.go(Page::Volumes, w, cx)))
            .on_action(cx.listener(|this, _: &GoNetworks, w, cx| this.go(Page::Networks, w, cx)))
            .on_action(cx.listener(|this, _: &GoSettings, w, cx| this.go(Page::Settings, w, cx)))
            .on_action(cx.listener(|this, _: &Refresh, _, cx| this.refresh(cx)))
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                this.search.read(cx).focus_handle(cx).focus(window, cx);
            }))
            .on_action(
                cx.listener(|this, _: &OpenPalette, window, cx| this.toggle_palette(window, cx)),
            )
            .on_action(cx.listener(|this, _: &Back, window, cx| {
                if this.form.is_some() {
                    this.close_form(window, cx);
                } else if this.detail.is_some() || this.plogs.is_some() || this.compose.is_some() {
                    let page = this.page;
                    this.go(page, window, cx);
                }
            }))
            .child(self.sidebar(cx))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(self.top_bar(window, cx))
                    .child(body),
            )
            .children(self.palette_overlay(cx))
    }
}
