//! Everything on the canvas that can be clicked: headings, project frames and nodes.

use super::graph::{Focus, Graph, Layers};
use super::layout::{FRAME_LABEL, FRAME_PAD, GAP, HEAD_H, NODE_H};
use super::placement::Placement;
use crate::app::*;
use crate::engine::CState;
use crate::ui::widgets::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

type Cx<'a> = Context<'a, Portreeve>;

pub(super) struct Nodes<'a> {
    pub(super) p: Pal,
    pub(super) graph: &'a Graph,
    pub(super) focus: &'a Focus,
    pub(super) at: &'a Placement,
}

impl Nodes<'_> {
    /// All of it, back to front.
    pub(super) fn all(&self, layers: Layers, cx: &mut Cx) -> Vec<AnyElement> {
        let Self { graph, at, .. } = self;
        let mut items = vec![self.heading("CONTAINERS", graph.containers.len(), at.cont_x)];
        if layers.ports {
            items.push(self.heading("PUBLISHED PORTS", graph.ports.len(), at.port_x));
        }
        if layers.volumes {
            items.push(self.heading("VOLUMES", graph.volumes.len(), at.vol_x));
        }
        if layers.networks {
            items.push(self.heading("NETWORKS", graph.networks.len(), at.net_x));
        }
        for (ix, (project, members)) in at.blocks.iter().enumerate() {
            if let Some(project) = project {
                items.push(self.frame(ix, project, members, cx));
            }
        }
        items.extend((0..graph.ports.len()).map(|ix| self.port(ix, cx)));
        items.extend((0..graph.volumes.len()).map(|ix| self.volume(ix, cx)));
        items.extend((0..graph.containers.len()).map(|pos| self.container(pos, cx)));
        items.extend((0..graph.networks.len()).map(|ix| self.network(ix, cx)));
        items
    }

    /// The box every node is made of. It can be selected and dragged.
    fn node(&self, key: String, at: (f32, f32), width: f32, cx: &mut Cx) -> Stateful<Div> {
        let Placement { zoom: z, pan, .. } = *self.at;
        let p = self.p;
        let selected = self.focus.key.as_deref() == Some(key.as_str());
        let faded = self.focus.dims(&key);
        let select = key.clone();
        let grab = key.clone();
        h_flex()
            .id(ElementId::Name(key.into()))
            .absolute()
            .left(px(at.0 * z + pan.0))
            .top(px(at.1 * z + pan.1))
            .w(px(width * z))
            .h(px(NODE_H * z))
            .px(px(12. * z))
            .gap(px(10. * z))
            .rounded(px(10. * z))
            .text_size(px(13. * z))
            .border_1()
            .border_color(if selected { p.accent } else { p.border })
            .bg(p.card)
            .cursor_pointer()
            .when(faded, |d| d.opacity(0.4))
            .hover(|s| s.border_color(p.accent.opacity(0.6)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.topo_moved = false;
                    this.topo_drag = Some(TopoDrag::Nodes {
                        from: e.position,
                        starts: vec![(grab.clone(), at)],
                    });
                }),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.topo_moved {
                    return;
                }
                this.topo_focus = if this.topo_focus.as_deref() == Some(select.as_str()) {
                    None
                } else {
                    Some(select.clone())
                };
                cx.notify();
            }))
    }

    /// A node's name, with a line of detail below it.
    fn label(&self, title: String, sub: String) -> Div {
        let z = self.at.zoom;
        v_flex()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(title),
            )
            .child(
                div()
                    .truncate()
                    .text_size(px(11. * z))
                    .text_color(self.p.faint)
                    .child(sub),
            )
    }

    fn heading(&self, title: &'static str, count: usize, x: f32) -> AnyElement {
        let Placement { zoom: z, pan, .. } = *self.at;
        h_flex()
            .absolute()
            .left(px(x * z + pan.0))
            .top(px(pan.1))
            .h(px((HEAD_H - GAP) * z))
            .gap(px(6.))
            .text_size(px(11. * z))
            .font_weight(FontWeight::MEDIUM)
            .text_color(self.p.faint)
            .child(title)
            .child(count.to_string())
            .into_any_element()
    }

    /// The frame around the containers of a project. Its label moves them all.
    fn frame(&self, ix: usize, project: &str, members: &[usize], cx: &mut Cx) -> AnyElement {
        let Self { p, graph, .. } = self;
        let Placement {
            zoom: z,
            pan,
            mid_w,
            ..
        } = *self.at;
        let cont_at = &self.at.containers;
        let running = members
            .iter()
            .filter(|&&pos| graph.snap.containers[graph.containers[pos]].state == CState::Running)
            .count();
        // A frame is as bright as its brightest member when tracing a selection.
        let faded = members
            .iter()
            .all(|&pos| self.focus.dims(&graph.container_key(pos)));
        // The frame wraps its containers wherever they have been dragged.
        let fold = |f: fn(f32, f32) -> f32, pick: fn(&(f32, f32)) -> f32, init: f32| {
            members.iter().map(|&pos| pick(&cont_at[pos])).fold(init, f)
        };
        let (x0, y0) = (
            fold(f32::min, |a| a.0, f32::MAX),
            fold(f32::min, |a| a.1, f32::MAX),
        );
        let (x1, y1) = (
            fold(f32::max, |a| a.0, f32::MIN),
            fold(f32::max, |a| a.1, f32::MIN),
        );
        let head = FRAME_PAD + FRAME_LABEL + GAP;
        let starts: Vec<(String, (f32, f32))> = members
            .iter()
            .map(|&pos| (graph.container_key(pos), cont_at[pos]))
            .collect();
        div()
            .absolute()
            .left(px((x0 - FRAME_PAD) * z + pan.0))
            .top(px((y0 - head) * z + pan.1))
            .w(px((x1 - x0 + mid_w + FRAME_PAD * 2.) * z))
            .h(px((y1 - y0 + NODE_H + head + FRAME_PAD) * z))
            .rounded(px(14. * z))
            .text_size(px(13. * z))
            .border_1()
            // A project with nothing running is grey rather than accent-tinted.
            .map(|d| {
                if running == 0 {
                    d.border_color(p.faint.opacity(if faded { 0.12 } else { 0.3 }))
                        .bg(p.faint.opacity(if faded { 0.02 } else { 0.05 }))
                } else {
                    d.border_color(p.accent.opacity(if faded { 0.15 } else { 0.45 }))
                        .bg(p.accent.opacity(if faded { 0.03 } else { 0.08 }))
                }
            })
            .child(
                h_flex()
                    .id(("topo-frame", ix))
                    .h(px(FRAME_LABEL * z))
                    .m(px((FRAME_PAD - 1.) * z))
                    .px(px(4. * z))
                    .gap(px(7. * z))
                    .cursor(CursorStyle::OpenHand)
                    .when(faded, |d| d.opacity(0.4))
                    // Dragging the label moves the whole project.
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.topo_moved = false;
                            this.topo_drag = Some(TopoDrag::Nodes {
                                from: e.position,
                                starts: starts.clone(),
                            });
                        }),
                    )
                    .child(icon(
                        IconName::Layers,
                        14. * z,
                        if running == 0 { p.faint } else { p.accent },
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .when(running == 0, |d| d.text_color(p.muted))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(project.to_string()),
                    )
                    .child(
                        div()
                            .text_size(px(11. * z))
                            .text_color(if running > 0 { p.green } else { p.faint })
                            .child(format!("{running}/{} running", members.len())),
                    ),
            )
            .into_any_element()
    }

    fn port(&self, ix: usize, cx: &mut Cx) -> AnyElement {
        let (p, z) = (self.p, self.at.zoom);
        let port = &self.graph.ports[ix];
        let host = port.host;
        self.node(port.key.clone(), self.at.ports[ix], self.at.side_w, cx)
            .child(icon(
                if port.conflict {
                    IconName::TriangleAlert
                } else {
                    IconName::Plug
                },
                15. * z,
                if port.conflict { p.amber } else { p.muted },
            ))
            .child(self.label(format!("localhost:{host}"), format!("→ {}", port.target)))
            .child(
                icon_button(
                    ("topo-open", host as usize),
                    IconName::ExternalLink,
                    "Open in browser",
                )
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    cx.open_url(&format!("http://localhost:{host}"))
                }),
            )
            .into_any_element()
    }

    fn volume(&self, ix: usize, cx: &mut Cx) -> AnyElement {
        let (p, z) = (self.p, self.at.zoom);
        let (name, _) = &self.graph.volumes[ix];
        let users = self
            .graph
            .snap
            .volumes
            .iter()
            .find(|v| &v.name == name)
            .map_or(0, |v| v.in_use);
        self.node(format!("v:{name}"), self.at.volumes[ix], self.at.side_w, cx)
            .child(icon(IconName::HardDrive, 15. * z, p.muted))
            .child(self.label(
                name.clone(),
                format!(
                    "volume · {users} container{}",
                    if users == 1 { "" } else { "s" }
                ),
            ))
            .into_any_element()
    }

    fn container(&self, pos: usize, cx: &mut Cx) -> AnyElement {
        let (p, z, graph) = (self.p, self.at.zoom, self.graph);
        let c = &graph.snap.containers[graph.containers[pos]];
        let id = c.id.clone();
        self.node(
            graph.container_key(pos),
            self.at.containers[pos],
            self.at.mid_w,
            cx,
        )
        .child(
            div()
                .flex_none()
                .size(px(8. * z))
                .rounded_full()
                .bg(state_color(c.state, &p)),
        )
        .child(self.label(c.name.clone(), c.image.clone()))
        .child(
            icon_button(
                ElementId::Name(format!("topo-detail-{}", c.id).into()),
                IconName::ChevronRight,
                "Open container",
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.open_detail(id.clone(), DetailTab::Overview, window, cx)
            })),
        )
        .into_any_element()
    }

    fn network(&self, ix: usize, cx: &mut Cx) -> AnyElement {
        let (p, z) = (self.p, self.at.zoom);
        let (name, members, builtin) = &self.graph.networks[ix];
        let net = self.graph.snap.networks.iter().find(|n| &n.name == name);
        let sub = match net {
            Some(n) if !n.subnet.is_empty() => format!("{} · {}", n.driver, n.subnet),
            Some(n) => n.driver.clone(),
            None => String::new(),
        };
        self.node(
            format!("n:{name}"),
            self.at.networks[ix],
            self.at.side_w,
            cx,
        )
        .child(icon(
            IconName::Network,
            15. * z,
            if *members == 0 { p.faint } else { p.accent },
        ))
        .child(self.label(name.clone(), sub))
        .when(*builtin, |d| d.child(tag("built-in", &p)))
        .when(*members == 0, |d| d.child(tag("unused", &p)))
        .into_any_element()
    }
}
