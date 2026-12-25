//! Where every node sits on the canvas, and how far the canvas is zoomed.

use super::graph::Graph;
use super::layout::{FRAME_LABEL, FRAME_PAD, GAP, HEAD_H, NODE_H, PAD, level, node_y};
use super::lines::Slot;
use crate::app::*;

pub(super) struct Placement {
    /// Width of the ports, networks and volumes, and of the containers.
    pub(super) side_w: f32,
    pub(super) mid_w: f32,
    /// Containers of one Compose project sit in a labelled frame: these are the
    /// frames, or lone containers.
    pub(super) blocks: Vec<(Option<String>, Vec<usize>)>,
    /// Left edge of each column. Left to right, the way data flows: volume,
    /// container, network, port.
    pub(super) vol_x: f32,
    pub(super) cont_x: f32,
    pub(super) net_x: f32,
    pub(super) port_x: f32,
    /// Top left corner of each node.
    pub(super) ports: Vec<(f32, f32)>,
    pub(super) containers: Vec<(f32, f32)>,
    pub(super) volumes: Vec<(f32, f32)>,
    pub(super) networks: Vec<(f32, f32)>,
    pub(super) zoom: f32,
    pub(super) pan: (f32, f32),
}

impl Placement {
    /// Corner and width of the node at one end of a line.
    pub(super) fn spot(&self, slot: Slot) -> ((f32, f32), f32) {
        match slot {
            Slot::Port(i) => (self.ports[i], self.side_w),
            Slot::Network(i) => (self.networks[i], self.side_w),
            Slot::Container(i) => (self.containers[i], self.mid_w),
            Slot::Volume(i) => (self.volumes[i], self.side_w),
        }
    }
}

impl Portreeve {
    pub(super) fn place_nodes(&self, graph: &Graph) -> Placement {
        // Nodes take what the window allows, so long names are not cut short.
        let side_w = (self.main_w * 0.17).clamp(150., 240.);
        let mid_w = (self.main_w * 0.26).clamp(220., 360.);

        let align = self.cfg.topology.align;
        let blocks = blocks(graph);
        let (cy, end) = container_centres(graph, &blocks, align);
        let (port_c, net_c, vol_c) = side_centres(graph, &cy, align);

        // Zoom: by default the whole graph is shrunk to fit the window (never
        // enlarged); the user can override it.
        let bottom = [&cy, &port_c, &net_c, &vol_c]
            .iter()
            .flat_map(|col| col.iter().copied())
            .fold(end, |a, c| a.max(c + NODE_H / 2.))
            + FRAME_PAD
            + PAD;
        let view_h = (self.main_h - if graph.issues.is_empty() { 0. } else { 36. }).max(200.);
        let min_w = PAD * 2. + side_w * 3. + mid_w + 3. * 70.;
        let wanted = self
            .topo_zoom
            .unwrap_or((view_h / bottom).min(1.))
            .clamp(0.4, 1.6);
        // A zoomed-out canvas has more room sideways; the columns spread to use it.
        let world_w = (self.main_w / wanted).max(min_w);
        let z = if self.topo_zoom.is_none() {
            wanted.min(self.main_w / world_w).max(0.4)
        } else {
            wanted
        };
        let spacing = self.cfg.topology.spacing.clamp(50, 300);
        let gap_x = (world_w - PAD * 2. - side_w * 3. - mid_w) / 3. * spacing as f32 / 100.;
        let vol_x = PAD;
        let cont_x = vol_x + side_w + gap_x;
        let net_x = cont_x + mid_w + gap_x;
        let port_x = net_x + side_w + gap_x;

        // Where the user dragged a node, or else its place in the columns.
        let moved = &self.topo_pos;
        let place = |key: &str, x: f32, y: f32| moved.get(key).copied().unwrap_or((x, y));
        Placement {
            ports: graph
                .ports
                .iter()
                .enumerate()
                .map(|(ix, port)| place(&port.key, port_x, port_c[ix] - NODE_H / 2.))
                .collect(),
            containers: (0..graph.containers.len())
                .map(|pos| place(&graph.container_key(pos), cont_x, cy[pos] - NODE_H / 2.))
                .collect(),
            volumes: graph
                .volumes
                .iter()
                .enumerate()
                .map(|(ix, v)| place(&format!("v:{}", v.0), vol_x, vol_c[ix] - NODE_H / 2.))
                .collect(),
            networks: graph
                .networks
                .iter()
                .enumerate()
                .map(|(ix, n)| place(&format!("n:{}", n.0), net_x, net_c[ix] - NODE_H / 2.))
                .collect(),
            side_w,
            mid_w,
            blocks,
            vol_x,
            cont_x,
            net_x,
            port_x,
            zoom: z,
            pan: self.topo_pan,
        }
    }
}

fn blocks(graph: &Graph) -> Vec<(Option<String>, Vec<usize>)> {
    let mut blocks: Vec<(Option<String>, Vec<usize>)> = Vec::new();
    for (pos, &i) in graph.containers.iter().enumerate() {
        let project = graph.snap.containers[i].project.clone();
        match blocks.last_mut() {
            Some((p, members)) if project.is_some() && *p == project => members.push(pos),
            _ => blocks.push((project, vec![pos])),
        }
    }
    blocks
}

/// The vertical centre of each container, for the lines to meet, and where the
/// column ends.
fn container_centres(
    graph: &Graph,
    blocks: &[(Option<String>, Vec<usize>)],
    align: bool,
) -> (Vec<f32>, f32) {
    let containers = &graph.containers;
    // When aligning, a container with several volumes of its own is given
    // the height they need, so they can all sit beside it.
    let mut rows = vec![1usize; containers.len()];
    if align {
        let mut users = vec![0usize; graph.volumes.len()];
        for e in &graph.edges {
            if let Slot::Volume(v) = e.to {
                users[v] += 1;
            }
        }
        let mut own = vec![0usize; containers.len()];
        for e in &graph.edges {
            if let (Slot::Container(c), Slot::Volume(v)) = (e.from, e.to) {
                if users[v] == 1 {
                    own[c] += 1;
                }
            }
        }
        rows = own.into_iter().map(|n| n.max(1)).collect();
    }
    let mut cy = vec![0f32; containers.len()];
    let mut cursor = HEAD_H;
    for (project, members) in blocks {
        if project.is_some() {
            cursor += FRAME_PAD + FRAME_LABEL + GAP;
        }
        for &pos in members {
            let tall = rows[pos] as f32 * (NODE_H + GAP) - GAP;
            cy[pos] = cursor + tall / 2.;
            cursor += tall + GAP;
        }
        if project.is_some() {
            cursor += FRAME_PAD;
        }
    }
    (cy, cursor)
}

/// The vertical centre of every port, network and volume: stacked from the top,
/// or level with what it connects to.
fn side_centres(graph: &Graph, cy: &[f32], align: bool) -> (Vec<f32>, Vec<f32>, Vec<f32>) {
    let Graph {
        ports,
        volumes,
        networks,
        edges,
        ..
    } = graph;
    let mean = |ys: &[f32]| (!ys.is_empty()).then(|| ys.iter().sum::<f32>() / ys.len() as f32);
    let stacked = |n: usize| (0..n).map(node_y).collect::<Vec<f32>>();
    let (mut port_c, mut net_c, mut vol_c) = (
        stacked(ports.len()),
        stacked(networks.len()),
        stacked(volumes.len()),
    );
    if align {
        // Nodes with nothing to line up with go below the rest.
        let settle = |wanted: Vec<Option<f32>>| {
            let below = wanted
                .iter()
                .flatten()
                .copied()
                .fold(HEAD_H - NODE_H / 2. - GAP, f32::max);
            let mut spare = 0.;
            let wanted: Vec<f32> = wanted
                .into_iter()
                .map(|w| {
                    w.unwrap_or_else(|| {
                        spare += NODE_H + GAP;
                        below + spare
                    })
                })
                .collect();
            level(&wanted)
        };
        let joined = |slot: Slot, centre: &dyn Fn(Slot) -> Option<f32>| {
            let ys: Vec<f32> = edges
                .iter()
                .filter_map(|e| {
                    if e.from == slot {
                        centre(e.to)
                    } else if e.to == slot {
                        centre(e.from)
                    } else {
                        None
                    }
                })
                .collect();
            mean(&ys)
        };
        let at_container = |slot: Slot| match slot {
            Slot::Container(c) => Some(cy[c]),
            _ => None,
        };
        net_c = settle(
            (0..networks.len())
                .map(|i| joined(Slot::Network(i), &at_container))
                .collect(),
        );
        vol_c = settle(
            (0..volumes.len())
                .map(|i| joined(Slot::Volume(i), &at_container))
                .collect(),
        );
        let at_any = |slot: Slot| match slot {
            Slot::Container(c) => Some(cy[c]),
            Slot::Network(n) => Some(net_c[n]),
            _ => None,
        };
        port_c = settle(
            (0..ports.len())
                .map(|i| joined(Slot::Port(i), &at_any))
                .collect(),
        );
    }
    (port_c, net_c, vol_c)
}
