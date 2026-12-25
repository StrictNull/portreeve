//! The lines between nodes, and the pulse that travels along them.

use super::graph::{Focus, Graph};
use super::layout::{GRID, NODE_H};
use super::placement::Placement;
use crate::app::*;
use gpui_kit::*;
use std::sync::OnceLock;
use std::time::Instant;

/// Seconds a pulse takes to travel along a connection.
/// Seconds a pulse takes to cross one gap between columns, and the rest
/// between one wave reaching the ports and the next leaving the volumes.
pub(super) const PULSE_SECS: f32 = 1.5;

pub(super) const PULSE_REST: f32 = 0.5;

/// How far a line runs sideways before turning. Never too little, so lines stay
/// smooth when a node has been dragged past the one it connects to.
pub(super) fn bend(a: (f32, f32), b: (f32, f32)) -> f32 {
    ((b.0 - a.0).abs() / 2.).max(40.)
}

/// A point on the curve from `a` to `b` that leaves and arrives horizontally.
pub(super) fn curve_point(a: (f32, f32), b: (f32, f32), t: f32) -> (f32, f32) {
    let bend = bend(a, b);
    let (c1, c2) = ((a.0 + bend, a.1), (b.0 - bend, b.1));
    let u = 1. - t;
    let mix = |p0: f32, p1: f32, p2: f32, p3: f32| {
        u * u * u * p0 + 3. * u * u * t * p1 + 3. * u * t * t * p2 + t * t * t * p3
    };
    (mix(a.0, c1.0, c2.0, b.0), mix(a.1, c1.1, c2.1, b.1))
}

#[derive(Clone)]
pub(super) struct PortNode {
    pub(super) key: String,
    pub(super) host: u16,
    pub(super) target: String,
    pub(super) container: usize,
    pub(super) conflict: bool,
}

/// A node on the canvas, by column and index within it.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Slot {
    Port(usize),
    Network(usize),
    Container(usize),
    Volume(usize),
}

/// A line from the right edge of `from` to the left edge of `to`.
#[derive(Clone)]
pub(super) struct Edge {
    pub(super) from: Slot,
    pub(super) to: Slot,
    pub(super) a: String,
    pub(super) b: String,
    /// For a port drawn into a network: the container it ends up at.
    pub(super) via: Option<String>,
    pub(super) live: bool,
}

/// A line as it is painted, in canvas coordinates.
struct Line {
    from: (f32, f32),
    to: (f32, f32),
    color: Hsla,
    width: f32,
    /// Which leg of the journey this line is: out of a volume, into a network,
    /// or out to a port. None when no pulse runs along it.
    leg: Option<u8>,
}

/// How the canvas lies in the window.
#[derive(Clone, Copy)]
struct View {
    origin: (f32, f32),
    pan: (f32, f32),
    zoom: f32,
}

impl View {
    fn at(&self, x: f32, y: f32) -> Point<Pixels> {
        point(
            px(self.origin.0 + self.pan.0 + x * self.zoom),
            px(self.origin.1 + self.pan.1 + y * self.zoom),
        )
    }
}

impl Portreeve {
    /// The grid, the lines between the nodes, and the pulses along them.
    pub(super) fn topology_lines(
        &self,
        graph: &Graph,
        focus: &Focus,
        at: &Placement,
    ) -> AnyElement {
        let p = self.pal;
        let look = &self.cfg.topology;
        let line_w = look.line_width.clamp(1., 4.);
        let draw: Vec<Line> = graph
            .edges
            .iter()
            .map(|e| {
                let lit = focus.lights(e);
                let color = if !lit {
                    p.border.opacity(0.5)
                } else if e.live {
                    p.accent
                        .opacity(if focus.key.is_some() { 1.0 } else { 0.75 })
                } else {
                    p.faint.opacity(0.6)
                };
                let width = if lit && focus.key.is_some() {
                    line_w + 0.7
                } else {
                    line_w
                };
                // From the right edge of one node to the left edge of the next.
                // Edges are recorded port-first; on screen they run the other way.
                let ((from, from_w), (to, _)) = (at.spot(e.to), at.spot(e.from));
                Line {
                    from: (from.0 + from_w, from.1 + NODE_H / 2.),
                    to: (to.0, to.1 + NODE_H / 2.),
                    color,
                    width,
                    leg: (lit && e.live && look.pulse).then_some(match (e.from, e.to) {
                        (_, Slot::Volume(_)) => 0,
                        (Slot::Network(_), _) => 1,
                        _ => 2,
                    }),
                }
            })
            .collect();
        // A light, clearly "working" green, or blue; tuned per light and dark mode.
        let blue = look.pulse_color.eq_ignore_ascii_case("blue");
        let dot = look.pulse_shape.eq_ignore_ascii_case("dot");
        let on_dark = p.text.l > 0.5;
        let pulse: Hsla = rgb(match (blue, on_dark) {
            (false, true) => 0x4ade80,
            (false, false) => 0x22c55e,
            (true, true) => 0x60a5fa,
            (true, false) => 0x3b82f6,
        })
        .into();
        let dots = p.text.opacity(0.11);
        let (pan, zoom) = (at.pan, at.zoom);
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                static START: OnceLock<Instant> = OnceLock::new();
                let clock = START.get_or_init(Instant::now).elapsed().as_secs_f32() / PULSE_SECS;
                let view = View {
                    origin: (f32::from(bounds.origin.x), f32::from(bounds.origin.y)),
                    pan,
                    zoom,
                };
                paint_grid(bounds, &view, dots, window);
                let mut animated = false;
                for line in &draw {
                    paint_line(line, &view, window);
                    let Some(leg) = line.leg else { continue };
                    // One wave runs the whole way, the way data flows: out of the
                    // volumes, through the containers and networks, out to the ports.
                    // Each line carries it only during its own leg, and every line
                    // shares one clock, so the pulses move in step.
                    animated = true;
                    let at_leg = clock % (3. + PULSE_REST);
                    if at_leg.floor() != leg as f32 {
                        continue;
                    }
                    let raw = at_leg.fract();
                    // Ease in and out, so a pulse leaves one node and settles into the next.
                    let t = raw * raw * (3. - 2. * raw);
                    if dot {
                        paint_dot(line, &view, (raw, t), pulse, window);
                    } else {
                        paint_stretch(line, &view, t, pulse, window);
                    }
                }
                if animated {
                    window.request_animation_frame();
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element()
    }
}

/// The dotted grid, which moves with the canvas.
fn paint_grid(bounds: Bounds<Pixels>, view: &View, dots: Hsla, window: &mut Window) {
    let (ox, oy) = view.origin;
    let pan = view.pan;
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let mut y = pan.1.rem_euclid(GRID);
    while y < h {
        let mut x = pan.0.rem_euclid(GRID);
        while x < w {
            window.paint_quad(fill(
                Bounds::new(
                    point(px(ox + x - 1.), px(oy + y - 1.)),
                    size(px(2.), px(2.)),
                ),
                dots,
            ));
            x += GRID;
        }
        y += GRID;
    }
}

fn paint_line(line: &Line, view: &View, window: &mut Window) {
    let (a, b) = (line.from, line.to);
    let bend = bend(a, b);
    let mut path = PathBuilder::stroke(px(line.width));
    path.move_to(view.at(a.0, a.1));
    path.cubic_bezier_to(
        view.at(b.0, b.1),
        view.at(a.0 + bend, a.1),
        view.at(b.0 - bend, b.1),
    );
    if let Ok(path) = path.build() {
        window.paint_path(path, line.color);
    }
}

/// A small circle with a short fading tail; it grows out of the node it leaves
/// and shrinks into the one it reaches.
fn paint_dot(line: &Line, view: &View, (raw, t): (f32, f32), pulse: Hsla, window: &mut Window) {
    let grow = (raw / 0.18).min(1.).min((1. - raw) / 0.18);
    let r = (line.width * 2.).max(3.6) * view.zoom.max(0.6);
    for (back, scale, alpha) in [(0.09, 0.5, 0.25), (0.045, 0.75, 0.5), (0., 1., 1.)] {
        let (x, y) = curve_point(line.from, line.to, (t - back).max(0.));
        let r = r * scale * (0.35 + 0.65 * grow);
        window.paint_quad(
            fill(
                Bounds::new(view.at(x - r, y - r), size(px(r * 2.), px(r * 2.))),
                pulse.opacity(alpha * grow),
            )
            .corner_radii(px(r)),
        );
    }
}

/// A stretch of the line that runs along it.
fn paint_stretch(line: &Line, view: &View, t: f32, pulse: Hsla, window: &mut Window) {
    let (a, b) = (line.from, line.to);
    let (head, tail) = (t, (t * 1.3 - 0.3).max(0.));
    if head <= tail {
        return;
    }
    let mut stretch = PathBuilder::stroke(px(line.width + 0.8));
    let start = curve_point(a, b, tail);
    stretch.move_to(view.at(start.0, start.1));
    for step in 1..=10 {
        let t = tail + (head - tail) * step as f32 / 10.;
        let pt = curve_point(a, b, t);
        stretch.line_to(view.at(pt.0, pt.1));
    }
    if let Ok(stretch) = stretch.build() {
        window.paint_path(stretch, pulse);
    }
}

#[cfg(test)]
mod tests {
    use super::curve_point;

    #[test]
    fn pulse_curve_starts_and_ends_at_the_nodes() {
        assert_eq!(curve_point((0., 10.), (100., 50.), 0.), (0., 10.));
        assert_eq!(curve_point((0., 10.), (100., 50.), 1.), (100., 50.));
    }
}
