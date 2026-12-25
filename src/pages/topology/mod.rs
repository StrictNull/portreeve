//! Topology: published ports, containers and networks drawn as a graph, so
//! what is wired to what (and what is not) can be seen at a glance.

mod graph;
mod layout;
mod lines;
mod nodes;
mod placement;
mod toolbar;
mod tour;

use self::graph::{Focus, Graph, Layers};
use self::nodes::Nodes;
use crate::app::*;
use crate::ui::widgets::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl Portreeve {
    /// Shows or hides one of the topology's layers: ports, volumes or networks.
    fn toggle_layer(&mut self, key: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.set_cfg(
            |c| {
                let hidden = &mut c.topology.hidden;
                match hidden.iter().position(|h| h == key) {
                    Some(at) => {
                        hidden.remove(at);
                    }
                    None => hidden.push(key.to_string()),
                }
            },
            window,
            cx,
        )
    }

    pub fn topology_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal;
        let layers = Layers::new(&self.cfg.topology.hidden);
        let query = self.query(cx);
        let graph = Graph::new(self.snap.clone(), self.c_filter, &query, layers, &p);
        let focus = Focus::new(self.topo_focus.clone(), &graph.edges);
        let at = self.place_nodes(&graph);

        let lines = self.topology_lines(&graph, &focus, &at);
        let nodes = Nodes {
            p,
            graph: &graph,
            focus: &focus,
            at: &at,
        }
        .all(layers, cx);
        let tour = self.topology_tour(cx);
        v_flex()
            .flex_1()
            .min_h_0()
            .child(self.topology_toolbar(layers, at.zoom, cx))
            .when(!graph.issues.is_empty(), |d| {
                d.child(issues_row(graph.issues))
            })
            .map(|d| {
                if graph.containers.is_empty() {
                    d.child(empty_state(
                        &p,
                        IconName::Waypoints,
                        "Nothing to draw",
                        "No containers match the current filter.",
                    ))
                } else {
                    d.child(
                        self.topology_canvas(at.zoom, cx)
                            .child(lines)
                            .children(nodes)
                            .children(tour),
                    )
                }
            })
    }

    /// The area that is dragged to pan and scrolled to zoom.
    fn topology_canvas(&self, z: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id("topology")
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, _, _| {
                    this.topo_moved = false;
                    this.topo_drag = Some(TopoDrag::Pan {
                        from: e.position,
                        start: this.topo_pan,
                    });
                }),
            )
            .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button != Some(MouseButton::Left) {
                    this.topo_drag = None;
                    return;
                }
                let Some(drag) = &this.topo_drag else { return };
                let delta = |from: &Point<Pixels>| {
                    (
                        f32::from(e.position.x - from.x),
                        f32::from(e.position.y - from.y),
                    )
                };
                match drag {
                    TopoDrag::Pan { from, start } => {
                        let (dx, dy) = delta(from);
                        this.topo_moved |= dx.abs() + dy.abs() > 3.;
                        this.topo_pan = (start.0 + dx, start.1 + dy);
                    }
                    TopoDrag::Nodes { from, starts } => {
                        let (dx, dy) = delta(from);
                        // A few pixels of slack, so a click is still a click.
                        this.topo_moved |= dx.abs() + dy.abs() > 3.;
                        if this.topo_moved {
                            for (key, at) in starts.clone() {
                                // Screen distance to canvas distance.
                                this.topo_pos.insert(key, (at.0 + dx / z, at.1 + dy / z));
                            }
                        }
                    }
                }
                cx.notify();
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.topo_drag = None),
            )
            .on_scroll_wheel(cx.listener(move |this, e: &ScrollWheelEvent, _, cx| {
                let d = e.delta.pixel_delta(px(20.));
                // Scrolling pans; with Cmd (Ctrl on Linux) held it zooms.
                if e.modifiers.secondary(&**cx) {
                    let to = (z * (1. + f32::from(d.y) * 0.004)).clamp(0.4, 1.6);
                    this.topo_zoom = Some(to);
                    cx.notify();
                    return;
                }
                this.topo_pan.0 += f32::from(d.x);
                this.topo_pan.1 += f32::from(d.y);
                cx.notify();
            }))
    }
}

/// Things worth a second look, above the canvas.
fn issues_row(issues: Vec<(Hsla, String)>) -> Div {
    h_flex()
        .flex_none()
        .flex_wrap()
        .px(px(20.))
        .pb(px(10.))
        .gap(px(8.))
        .children(issues.into_iter().map(|(color, text)| {
            h_flex()
                .h(px(26.))
                .px(px(10.))
                .gap(px(7.))
                .rounded(px(8.))
                .bg(color.opacity(0.13))
                .text_size(px(12.))
                .child(icon(IconName::TriangleAlert, 13., color))
                .child(text)
        }))
}
