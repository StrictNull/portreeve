//! The lines between nodes, and the pulse that travels along them.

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

#[cfg(test)]
mod tests {
    use super::curve_point;

    #[test]
    fn pulse_curve_starts_and_ends_at_the_nodes() {
        assert_eq!(curve_point((0., 10.), (100., 50.), 0.), (0., 10.));
        assert_eq!(curve_point((0., 10.), (100., 50.), 1.), (100., 50.));
    }
}
