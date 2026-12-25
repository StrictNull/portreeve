//! The Settings page.

mod controls;
mod engines;
mod general;
mod updates;

use crate::app::*;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl Portreeve {
    pub fn settings_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        div().id("settings").flex_1().overflow_y_scroll().child(
            v_flex()
                .p(px(20.))
                .gap(px(16.))
                .max_w(px(860.))
                .child(self.settings_engines(cx))
                .child(self.settings_appearance(cx))
                .child(self.settings_behaviour(cx))
                .child(self.settings_logs(cx))
                .child(self.settings_notifications(cx))
                .when(crate::system::tray::SUPPORTED, |d| {
                    d.child(self.settings_tray(cx))
                })
                .child(self.settings_updates(cx))
                .child(self.settings_file(cx)),
        )
    }
}
