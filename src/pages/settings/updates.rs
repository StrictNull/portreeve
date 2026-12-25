//! Looking for new versions, and the icon in the menu bar or tray.

use crate::app::*;
use crate::pages::parts::section;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl Portreeve {
    pub(super) fn settings_updates(&self, cx: &mut Context<Self>) -> Div {
        let p = self.pal;
        let cfg = &self.cfg;
        let update_note = self.update_note.clone().unwrap_or_else(|| {
            format!("You have version {}.", crate::system::update::CURRENT).into()
        });

        section("Updates", &p)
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
            ).child(self.setting(
            "Look for newer images",
            "Asks the registries once a day whether the images on the engine have newer versions, and marks the ones that do.",
            self.toggle(
                "u-images",
                cfg.updates.images,
                |c, v| c.updates.images = v,
                cx,
            ),
        ))
    }

    pub(super) fn settings_tray(&self, cx: &mut Context<Self>) -> Div {
        let p = self.pal;
        let cfg = &self.cfg;
        let tray_name = if cfg!(target_os = "macos") {
            "Menu bar icon"
        } else {
            "Tray icon"
        };

        section(tray_name, &p)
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
            ))
    }
}
