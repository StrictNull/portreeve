//! Moving, hiding and bringing back sections while the dashboard is being customised.

use crate::app::*;
use crate::config::WIDGETS;
use crate::pages::list::eid;
use crate::ui::widgets::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

/// A dashboard section being dragged to a new position.
struct DragWidget(&'static str);

/// What follows the pointer while a section is dragged.
struct DragChip {
    title: &'static str,
    bg: Hsla,
}

impl Render for DragChip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .h(px(30.))
            .px(px(12.))
            .rounded(px(8.))
            .bg(self.bg)
            .text_color(gpui_kit::white())
            .text_size(px(13.))
            .font_weight(FontWeight::MEDIUM)
            .child(self.title)
    }
}

/// The sections to show, in the order the configuration lists them.
pub(super) fn order(widgets: &[String]) -> Vec<&'static str> {
    let mut order: Vec<&'static str> = Vec::new();
    for w in widgets {
        if let Some((key, _)) = WIDGETS.iter().find(|(k, _)| k == w) {
            if !order.contains(key) {
                order.push(key);
            }
        }
    }
    order
}

fn title_of(key: &str) -> &'static str {
    WIDGETS
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, t)| *t)
        .unwrap_or("")
}

impl Portreeve {
    /// The frame around a section that can be moved or hidden.
    pub(super) fn arrange_frame(
        &self,
        key: &'static str,
        (first, last): (bool, bool),
        element: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.pal;
        let title = title_of(key);
        v_flex()
            .id(eid("widget", key))
            .p(px(8.))
            .gap(px(8.))
            .rounded(px(p.radius + 6.))
            .border_1()
            .border_color(p.accent.opacity(0.35))
            // Drag a section onto another to take its place.
            .on_drag(DragWidget(key), move |_, _, _, cx| {
                cx.new(|_| DragChip {
                    title,
                    bg: p.accent,
                })
            })
            .drag_over::<DragWidget>(move |style, _, _, _| {
                style.border_color(p.accent).bg(p.accent_soft)
            })
            .on_drop(cx.listener(move |this, dragged: &DragWidget, window, cx| {
                this.drop_widget(dragged.0, key, window, cx)
            }))
            .child(
                h_flex()
                    .px(px(6.))
                    .gap(px(4.))
                    .cursor(CursorStyle::OpenHand)
                    .child(icon(IconName::GripVertical, 14., p.faint))
                    .child(div().flex_1().text_color(p.muted).child(title_of(key)))
                    .child(
                        icon_button(eid("w-up", key), IconName::ArrowUp, "Move up")
                            .disabled(first)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.move_widget(key, -1, window, cx)
                            })),
                    )
                    .child(
                        icon_button(eid("w-down", key), IconName::ArrowDown, "Move down")
                            .disabled(last)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.move_widget(key, 1, window, cx)
                            })),
                    )
                    .child(
                        icon_button(eid("w-hide", key), IconName::EyeOff, "Hide").on_click(
                            cx.listener(move |this, _, window, cx| {
                                this.toggle_widget(key, window, cx)
                            }),
                        ),
                    ),
            )
            .child(element)
            .into_any_element()
    }

    pub(super) fn dashboard_toolbar(&self, order: &[&'static str], cx: &mut Context<Self>) -> Div {
        let p = self.pal;
        let edit = self.dash_edit;
        let hidden: Vec<&'static str> = WIDGETS
            .iter()
            .map(|(k, _)| *k)
            .filter(|k| !order.contains(k))
            .collect();
        h_flex()
            .gap(px(8.))
            .when(edit, |d| {
                d.child(div().text_color(p.muted).child(if hidden.is_empty() {
                    "Drag sections to reorder them, or hide the ones you don't need."
                } else {
                    "Hidden:"
                }))
                .children(hidden.iter().map(|&key| {
                    Button::new(eid("w-show", key))
                        .small()
                        .icon(Icon::new(IconName::Plus))
                        .label(title_of(key))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.toggle_widget(key, window, cx)
                        }))
                }))
            })
            .child(div().flex_1())
            .when(edit, |d| {
                d.child(
                    Button::new("dash-reset")
                        .small()
                        .ghost()
                        .label("Reset")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.set_cfg(|c| c.dashboard = Default::default(), window, cx)
                        })),
                )
            })
            .child(
                Button::new("dash-edit")
                    .small()
                    .map(|b| if edit { b.primary() } else { b.ghost() })
                    .icon(Icon::new(if edit {
                        IconName::Check
                    } else {
                        IconName::Settings2
                    }))
                    .label(if edit { "Done" } else { "Customize" })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.dash_edit = !this.dash_edit;
                        cx.notify();
                    })),
            )
    }
}
