//! The options walk-through: shown on the first visit, and from "Options".

use super::graph::Layers;
use crate::app::*;
use crate::config::Topology;
use crate::ui::widgets::icon;
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

/// One step: its title, what it is about, and what there is to choose.
type Step = (&'static str, &'static str, Div);

impl Portreeve {
    /// The walk-through, when it is open.
    pub(super) fn topology_tour(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.cfg.topology.intro_done && !self.topo_tour_open {
            return None;
        }
        let p = self.pal;
        let step = self.topo_tour.min(3);
        let (title, about, choices) = match step {
            0 => self.tour_alignment(cx),
            1 => self.tour_layers(cx),
            2 => self.tour_motion(cx),
            _ => self.tour_layout(cx),
        };
        let button = |id: &'static str, text: &'static str, primary: bool| {
            h_flex()
                .id(id)
                .h(px(28.))
                .px(px(12.))
                .rounded(px(8.))
                .cursor_pointer()
                .map(|d| {
                    if primary {
                        d.bg(p.accent).text_color(gpui_kit::white())
                    } else {
                        d.text_color(p.muted)
                            .hover(|s| s.bg(p.hover).text_color(p.text))
                    }
                })
                .child(text)
        };
        let finish = cx.listener(|this: &mut Self, _: &ClickEvent, window, cx| {
            this.topo_tour = 0;
            this.topo_tour_open = false;
            this.set_cfg(|c| c.topology.intro_done = true, window, cx)
        });
        let panel = v_flex()
            .id("topo-tour")
            .w(px(460.))
            .p(px(14.))
            .gap(px(10.))
            .rounded(px(14.))
            .border_1()
            .border_color(p.border)
            .bg(gpui_kit::component::ActiveTheme::theme(&**cx).popover)
            .shadow_lg()
            .occlude()
            // Presses here must not pan the canvas underneath.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(p.faint)
                            .child(format!("Topology options · {} of 4", step + 1)),
                    ),
            )
            .child(div().text_size(px(12.)).text_color(p.muted).child(about))
            // Stretch, so every choice is as tall as the tallest.
            .child(choices.items_stretch())
            .child(
                h_flex()
                    .gap(px(6.))
                    .child(button("tour-skip", "Close", false).on_click(finish))
                    .child(div().flex_1())
                    .when(step > 0, |d| {
                        d.child(button("tour-back", "Back", false).on_click(cx.listener(
                            |this: &mut Self, _: &ClickEvent, _, cx| {
                                this.topo_tour = this.topo_tour.saturating_sub(1);
                                cx.notify();
                            },
                        )))
                    })
                    .map(|d| {
                        if step < 3 {
                            d.child(button("tour-next", "Next", true).on_click(cx.listener(
                                |this: &mut Self, _: &ClickEvent, _, cx| {
                                    this.topo_tour += 1;
                                    cx.notify();
                                },
                            )))
                        } else {
                            d.child(button("tour-done", "Done", true).on_click(cx.listener(
                                |this: &mut Self, _: &ClickEvent, window, cx| {
                                    this.topo_tour = 0;
                                    this.topo_tour_open = false;
                                    this.set_cfg(|c| c.topology.intro_done = true, window, cx)
                                },
                            )))
                        }
                    }),
            );
        Some(
            h_flex()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(18.))
                .justify_center()
                .child(panel)
                .into_any_element(),
        )
    }

    /// A box to pick one of a few looks.
    fn tour_choice(
        &self,
        id: &'static str,
        title: &'static str,
        about: &'static str,
        on: bool,
    ) -> Stateful<Div> {
        let p = self.pal;
        v_flex()
            .id(id)
            .flex_1()
            .min_w_0()
            .p(px(10.))
            .gap(px(3.))
            .rounded(px(10.))
            .border_1()
            .cursor_pointer()
            .border_color(if on { p.accent } else { p.border })
            .when(on, |d| d.bg(p.accent_soft))
            .hover(|s| s.border_color(p.accent.opacity(0.6)))
            .child(
                h_flex()
                    .gap(px(6.))
                    .child(icon(
                        if on {
                            IconName::CircleCheck
                        } else {
                            IconName::Circle
                        },
                        14.,
                        if on { p.accent } else { p.faint },
                    ))
                    .child(div().font_weight(FontWeight::MEDIUM).child(title)),
            )
            .when(!about.is_empty(), |d| {
                d.child(div().text_size(px(11.5)).text_color(p.muted).child(about))
            })
    }

    fn tour_alignment(&self, cx: &mut Context<Self>) -> Step {
        let align = self.cfg.topology.align;
        let set_align = |v: bool| {
            cx.listener(move |this: &mut Self, _: &ClickEvent, window, cx| {
                // Hand-placed nodes would hide the difference.
                this.topo_pos.clear();
                this.set_cfg(|c| c.topology.align = v, window, cx)
            })
        };
        (
            "Alignment",
            "How should ports, networks and volumes be placed? The graph behind shows your choice.",
            h_flex()
                .gap(px(8.))
                .child(
                    self.tour_choice(
                        "tour-align",
                        "Aligned",
                        "Level with what they connect to.",
                        align,
                    )
                    .on_click(set_align(true)),
                )
                .child(
                    self.tour_choice(
                        "tour-stack",
                        "Stacked",
                        "Compact lists from the top.",
                        !align,
                    )
                    .on_click(set_align(false)),
                ),
        )
    }

    fn tour_layers(&self, cx: &mut Context<Self>) -> Step {
        let shown = Layers::new(&self.cfg.topology.hidden);
        let layer = |key: &'static str| {
            cx.listener(move |this: &mut Self, _: &ClickEvent, window, cx| {
                this.toggle_layer(key, window, cx)
            })
        };
        (
            "Layers",
            "Pick what to draw around your containers. You can change this any time in the toolbar.",
            h_flex()
                .gap(px(8.))
                .child(
                    self.tour_choice("tour-ports", "Ports", "Published on the host.", shown.ports)
                        .on_click(layer("ports")),
                )
                .child(
                    self.tour_choice(
                        "tour-nets",
                        "Networks",
                        "What can reach what.",
                        shown.networks,
                    )
                    .on_click(layer("networks")),
                )
                .child(
                    self.tour_choice("tour-vols", "Volumes", "Where data is kept.", shown.volumes)
                        .on_click(layer("volumes")),
                ),
        )
    }

    fn tour_motion(&self, cx: &mut Context<Self>) -> Step {
        let p = self.pal;
        let look = &self.cfg.topology;
        let pulse_on = look.pulse;
        let blue = look.pulse_color.eq_ignore_ascii_case("blue");
        let dot = look.pulse_shape.eq_ignore_ascii_case("dot");
        let set_pulse = |edit: fn(&mut Topology)| {
            cx.listener(move |this: &mut Self, _: &ClickEvent, window, cx| {
                this.set_cfg(|c| edit(&mut c.topology), window, cx)
            })
        };
        let row = |name: &'static str| {
            h_flex().items_stretch().gap(px(8.)).child(
                h_flex()
                    .flex_none()
                    .w(px(52.))
                    .text_size(px(12.))
                    .text_color(p.muted)
                    .child(name),
            )
        };
        (
            "Motion",
            "A pulse can travel along the connections of running containers.",
            v_flex()
                .gap(px(8.))
                .child(
                    row("Pulse")
                        .child(
                            self.tour_choice("tour-pulse", "On", "", pulse_on)
                                .on_click(set_pulse(|t| t.pulse = true)),
                        )
                        .child(
                            self.tour_choice("tour-still", "Off", "", !pulse_on)
                                .on_click(set_pulse(|t| t.pulse = false)),
                        ),
                )
                .child(
                    row("Shape")
                        .child(
                            self.tour_choice("tour-line", "Line", "", !dot)
                                .on_click(set_pulse(|t| t.pulse_shape = "line".into())),
                        )
                        .child(
                            self.tour_choice("tour-dot", "Circle", "", dot)
                                .on_click(set_pulse(|t| t.pulse_shape = "dot".into())),
                        ),
                )
                .child(
                    row("Colour")
                        .child(
                            self.tour_choice("tour-green", "Green", "", !blue)
                                .on_click(set_pulse(|t| t.pulse_color = "green".into())),
                        )
                        .child(
                            self.tour_choice("tour-blue", "Blue", "", blue)
                                .on_click(set_pulse(|t| t.pulse_color = "blue".into())),
                        ),
                ),
        )
    }

    fn tour_layout(&self, cx: &mut Context<Self>) -> Step {
        let p = self.pal;
        let spacing = self.cfg.topology.spacing.clamp(50, 300);
        let line_w = self.cfg.topology.line_width.clamp(1., 4.);
        let set_pulse = |edit: fn(&mut Topology)| {
            cx.listener(move |this: &mut Self, _: &ClickEvent, window, cx| {
                this.set_cfg(|c| edit(&mut c.topology), window, cx)
            })
        };
        let stepper = |name: &'static str,
                       value: String,
                       ids: (&'static str, &'static str),
                       less: fn(&mut Topology),
                       more: fn(&mut Topology)| {
            let nudge = |id: &'static str, sign: &'static str| {
                h_flex()
                    .id(id)
                    .size(px(28.))
                    .justify_center()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(p.border)
                    .cursor_pointer()
                    .hover(|s| s.bg(p.hover))
                    .child(sign)
            };
            h_flex()
                .gap(px(8.))
                .child(div().flex_1().child(name))
                .child(nudge(ids.0, "−").on_click(set_pulse(less)))
                .child(h_flex().w(px(56.)).justify_center().child(value))
                .child(nudge(ids.1, "+").on_click(set_pulse(more)))
        };
        (
            "Layout",
            "Adjust how far apart the columns sit and how heavy the lines are.",
            v_flex()
                .gap(px(8.))
                .child(stepper(
                    "Column spacing",
                    format!("{spacing}%"),
                    ("tour-gap-less", "tour-gap-more"),
                    |t| t.spacing = t.spacing.clamp(50, 300).saturating_sub(10).max(50),
                    |t| t.spacing = (t.spacing.clamp(50, 300) + 10).min(300),
                ))
                .child(stepper(
                    "Line width",
                    format!("{line_w:.1} px"),
                    ("tour-line-less", "tour-line-more"),
                    |t| t.line_width = (t.line_width.clamp(1., 4.) - 0.5).max(1.),
                    |t| t.line_width = (t.line_width.clamp(1., 4.) + 0.5).min(4.),
                )),
        )
    }
}
