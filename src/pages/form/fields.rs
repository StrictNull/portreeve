//! The kinds of fields in the form.

use super::{Flag, ListKind};
use crate::app::*;
use crate::ui::widgets::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::*;

pub(super) const RESTART: [(&str, &str); 4] = [
    ("no", "Never"),
    ("on-failure", "On failure"),
    ("unless-stopped", "Unless stopped"),
    ("always", "Always"),
];

impl Portreeve {
    /// One labelled row of the form.
    pub(super) fn field(
        &self,
        title: &'static str,
        hint: &'static str,
        control: impl IntoElement,
    ) -> Div {
        let p = self.pal;
        h_flex()
            .items_start()
            .py(px(8.))
            .gap(px(16.))
            .child(
                v_flex()
                    .flex_none()
                    .w(px(210.))
                    .pt(px(5.))
                    .gap(px(2.))
                    .child(div().child(title))
                    .child(div().text_size(px(12.)).text_color(p.faint).child(hint)),
            )
            .child(div().flex_1().min_w_0().child(control))
    }

    pub(super) fn list_rows(&self, kind: ListKind, cx: &mut Context<Self>) -> Div {
        let Some(form) = &self.form else {
            return div();
        };
        let list = match kind {
            ListKind::Ports => &form.ports,
            ListKind::Env => &form.env,
            ListKind::Volumes => &form.volumes,
            ListKind::Labels => &form.labels,
            ListKind::Hosts => &form.hosts,
        };
        let mono: SharedString = self.cfg.appearance.mono_font.clone().into();
        v_flex()
            .gap(px(6.))
            .children(list.rows.iter().map(|(n, input)| {
                let n = *n;
                h_flex()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_family(mono.clone())
                            .child(Input::new(input)),
                    )
                    .child(
                        icon_button(
                            ElementId::Name(format!("{}-rm-{n}", kind.key()).into()),
                            IconName::X,
                            "Remove",
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(form) = &mut this.form {
                                form.list(kind).rows.retain(|(row, _)| *row != n);
                                form.error = None;
                            }
                            cx.notify();
                        })),
                    )
            }))
            .child(
                h_flex().child(
                    Button::new(ElementId::Name(format!("{}-add", kind.key()).into()))
                        .small()
                        .ghost()
                        .icon(Icon::new(IconName::Plus))
                        .label(kind.add())
                        .on_click(
                            cx.listener(move |this, _, window, cx| this.add_row(kind, window, cx)),
                        ),
                ),
            )
    }

    pub(super) fn flag_switch(
        &self,
        id: &'static str,
        flag: Flag,
        on: bool,
        cx: &mut Context<Self>,
    ) -> Switch {
        Switch::new(id)
            .checked(on)
            .on_click(cx.listener(move |this, on: &bool, _, cx| {
                if let Some(form) = &mut this.form {
                    *form.flag(flag) = *on;
                    form.error = None;
                }
                cx.notify();
            }))
    }
}
