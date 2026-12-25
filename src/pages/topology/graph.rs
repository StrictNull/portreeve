//! What is drawn: the containers that pass the filter, what they use, and what connects them.

use super::layout::{Item, arrange};
use super::lines::{Edge, PortNode, Slot};
use crate::app::*;
use crate::engine::{CState, Snapshot};
use gpui_kit::Hsla;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

/// Which kinds of nodes are drawn around the containers.
#[derive(Clone, Copy)]
pub(super) struct Layers {
    pub(super) ports: bool,
    pub(super) volumes: bool,
    pub(super) networks: bool,
}

impl Layers {
    pub(super) fn new(hidden: &[String]) -> Self {
        let shown = |name: &str| !hidden.iter().any(|h| h == name);
        Self {
            ports: shown("ports"),
            volumes: shown("volumes"),
            networks: shown("networks"),
        }
    }
}

/// Which containers publish each port of this computer.
type Owners<'a> = BTreeMap<u16, HashSet<&'a str>>;

pub(super) struct Graph {
    pub(super) snap: Arc<Snapshot>,
    /// Places in the snapshot, in the order they are stacked in the middle column.
    pub(super) containers: Vec<usize>,
    pub(super) ports: Vec<PortNode>,
    /// Name, and the average place of the containers that mount it.
    pub(super) volumes: Vec<(String, f32)>,
    /// Name, members shown, and whether it is built in.
    pub(super) networks: Vec<(String, usize, bool)>,
    pub(super) edges: Vec<Edge>,
    /// Things worth a second look.
    pub(super) issues: Vec<(Hsla, String)>,
}

impl Graph {
    pub(super) fn new(
        snap: Arc<Snapshot>,
        filter: CFilter,
        query: &str,
        layers: Layers,
        p: &Pal,
    ) -> Self {
        let (containers, net_rank) = containers(&snap, filter, query);
        let owners = owners(&snap);
        let mut ports = if layers.ports {
            ports(&snap, &containers, &owners)
        } else {
            Vec::new()
        };
        let volumes = if layers.volumes {
            volumes(&snap, &containers)
        } else {
            Vec::new()
        };
        let networks = if layers.networks {
            networks(&snap, &containers, &net_rank, query)
        } else {
            Vec::new()
        };
        // Ports line up with the networks they enter, then with their containers.
        ports.sort_by_key(|port| {
            (
                gateway(&snap, containers[port.container], &networks).unwrap_or(usize::MAX),
                port.container,
                port.host,
            )
        });
        let edges = edges(&snap, &containers, &ports, &volumes, &networks);
        let issues = issues(&snap, &owners, p);
        Self {
            snap,
            containers,
            ports,
            volumes,
            networks,
            edges,
            issues,
        }
    }

    /// What the canvas calls the container at this place in the column.
    pub(super) fn container_key(&self, pos: usize) -> String {
        format!("c:{}", self.snap.containers[self.containers[pos]].id)
    }
}

/// The containers, in the order they are stacked in the middle column, and the
/// order of the networks that goes with it.
fn containers(snap: &Snapshot, filter: CFilter, q: &str) -> (Vec<usize>, HashMap<String, f32>) {
    let containers: Vec<usize> = snap
        .containers
        .iter()
        .enumerate()
        .filter(|(_, c)| c.k8s.is_none())
        .filter(|(_, c)| match filter {
            CFilter::All => true,
            CFilter::Running => c.state.is_active(),
            CFilter::Stopped => !c.state.is_active(),
        })
        .filter(|(_, c)| {
            q.is_empty()
                || c.name.to_lowercase().contains(q)
                || c.image.to_lowercase().contains(q)
                || c.networks.iter().any(|n| n.to_lowercase().contains(q))
        })
        .map(|(i, _)| i)
        .collect();
    // Stack them so that lines to the networks cross as little as possible.
    let items: Vec<Item> = containers
        .iter()
        .map(|&i| {
            let c = &snap.containers[i];
            Item {
                project: c.project.clone(),
                name: c.name.clone(),
                networks: c.networks.clone(),
            }
        })
        .collect();
    let (order, net_rank) = arrange(&items);
    let containers = order.into_iter().map(|i| containers[i]).collect();
    (containers, net_rank)
}

fn owners(snap: &Snapshot) -> Owners<'_> {
    let mut owners: Owners = BTreeMap::new();
    for c in snap.plain() {
        for pm in &c.ports {
            if let Some(h) = pm.host {
                owners.entry(h).or_default().insert(c.id.as_str());
            }
        }
    }
    owners
}

/// Published ports, one node per container and host port.
fn ports(snap: &Snapshot, containers: &[usize], owners: &Owners) -> Vec<PortNode> {
    let mut ports: Vec<PortNode> = Vec::new();
    for (pos, &i) in containers.iter().enumerate() {
        let c = &snap.containers[i];
        let mut seen = HashSet::new();
        for pm in &c.ports {
            let Some(host) = pm.host else { continue };
            if !seen.insert(host) {
                continue;
            }
            ports.push(PortNode {
                key: format!("port:{}:{host}", c.id),
                host,
                target: format!("{}/{}", pm.container, pm.proto),
                container: pos,
                conflict: owners.get(&host).is_some_and(|o| o.len() > 1),
            });
        }
    }
    ports
}

/// Named volumes mounted by the shown containers, each level with its containers.
fn volumes(snap: &Snapshot, containers: &[usize]) -> Vec<(String, f32)> {
    let mut seats: BTreeMap<&str, Vec<f32>> = BTreeMap::new();
    for (pos, &i) in containers.iter().enumerate() {
        for v in &snap.containers[i].volumes {
            seats.entry(v.as_str()).or_default().push(pos as f32);
        }
    }
    let mut volumes: Vec<(String, f32)> = seats
        .into_iter()
        .map(|(name, at)| (name.to_string(), at.iter().sum::<f32>() / at.len() as f32))
        .collect();
    volumes.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
    volumes
}

/// Networks that the shown containers use, plus unused user-defined ones.
fn networks(
    snap: &Snapshot,
    containers: &[usize],
    net_rank: &HashMap<String, f32>,
    q: &str,
) -> Vec<(String, usize, bool)> {
    let mut networks: Vec<(String, usize, bool)> = Vec::new();
    for n in &snap.networks {
        let members = containers
            .iter()
            .filter(|&&i| snap.containers[i].networks.contains(&n.name))
            .count();
        if members > 0 || (!n.builtin && q.is_empty() && n.in_use == 0) {
            networks.push((n.name.clone(), members, n.builtin));
        }
    }
    // Used networks in the order that matches the containers; unused ones last.
    let rank = |name: &String| net_rank.get(name).copied().unwrap_or(f32::MAX);
    networks.sort_by(|a, b| {
        (a.1 == 0)
            .cmp(&(b.1 == 0))
            .then(rank(&a.0).total_cmp(&rank(&b.0)))
            .then(a.0.cmp(&b.0))
    });
    networks
}

/// A published port reaches its container through one network: Docker uses
/// the first by name of the networks the container is attached to.
fn gateway(snap: &Snapshot, container: usize, networks: &[(String, usize, bool)]) -> Option<usize> {
    snap.containers[container]
        .networks
        .iter()
        .filter(|n| !matches!(n.as_str(), "none" | "host"))
        .min()
        .and_then(|net| networks.iter().position(|n| &n.0 == net))
}

fn edges(
    snap: &Snapshot,
    containers: &[usize],
    ports: &[PortNode],
    volumes: &[(String, f32)],
    networks: &[(String, usize, bool)],
) -> Vec<Edge> {
    let mut edges: Vec<Edge> = Vec::new();
    for (ix, port) in ports.iter().enumerate() {
        let c = &snap.containers[containers[port.container]];
        let live = c.state == CState::Running;
        let ckey = format!("c:{}", c.id);
        match gateway(snap, containers[port.container], networks) {
            Some(nix) => edges.push(Edge {
                from: Slot::Port(ix),
                to: Slot::Network(nix),
                a: port.key.clone(),
                b: format!("n:{}", networks[nix].0),
                via: Some(ckey),
                live,
            }),
            // No network to show (hidden, or host networking): straight to the container.
            None => edges.push(Edge {
                from: Slot::Port(ix),
                to: Slot::Container(port.container),
                a: port.key.clone(),
                b: ckey,
                via: None,
                live,
            }),
        }
    }
    for (pos, &i) in containers.iter().enumerate() {
        let c = &snap.containers[i];
        let live = c.state == CState::Running;
        for net in &c.networks {
            if let Some(nix) = networks.iter().position(|n| &n.0 == net) {
                edges.push(Edge {
                    from: Slot::Network(nix),
                    to: Slot::Container(pos),
                    a: format!("n:{net}"),
                    b: format!("c:{}", c.id),
                    via: None,
                    live,
                });
            }
        }
        let mut seen = HashSet::new();
        for v in &c.volumes {
            if !seen.insert(v) {
                continue;
            }
            if let Some(vix) = volumes.iter().position(|(name, _)| name == v) {
                edges.push(Edge {
                    from: Slot::Container(pos),
                    to: Slot::Volume(vix),
                    a: format!("c:{}", c.id),
                    b: format!("v:{v}"),
                    via: None,
                    live,
                });
            }
        }
    }
    edges
}

fn issues(snap: &Snapshot, owners: &Owners, p: &Pal) -> Vec<(Hsla, String)> {
    let mut issues: Vec<(Hsla, String)> = Vec::new();
    for (host, ids) in owners {
        if ids.len() > 1 {
            let mut names: Vec<&str> = snap
                .plain()
                .filter(|c| ids.contains(c.id.as_str()))
                .map(|c| c.name.as_str())
                .collect();
            names.sort_unstable();
            issues.push((
                p.amber,
                format!("Port {host} is published by {}", names.join(" and ")),
            ));
        }
    }
    for c in snap.plain().filter(|c| c.state == CState::Running) {
        if c.networks.iter().all(|n| n == "none") {
            issues.push((p.amber, format!("{} is not attached to a network", c.name)));
        }
    }
    let unused = snap
        .networks
        .iter()
        .filter(|n| !n.builtin && n.in_use == 0)
        .count();
    if unused > 0 {
        issues.push((
            p.faint,
            format!(
                "{unused} network{} with no containers",
                if unused == 1 { "" } else { "s" }
            ),
        ));
    }
    issues
}

/// The node the user selected, and everything on its path.
pub(super) struct Focus {
    pub(super) key: Option<String>,
    related: HashSet<String>,
}

impl Focus {
    /// A selected node keeps its own connections bright and dims the rest.
    pub(super) fn new(selected: Option<String>, edges: &[Edge]) -> Self {
        let key = selected.filter(|f| edges.iter().any(|e| &e.a == f || &e.b == f));
        let related: HashSet<String> = match &key {
            None => HashSet::new(),
            Some(f) => {
                let mut set: HashSet<String> = HashSet::from([f.clone()]);
                // Two passes reach across a container: port → container → network.
                for _ in 0..2 {
                    for e in edges {
                        let through_container = |k: &String| k.starts_with("c:") || k == f;
                        if set.contains(&e.a) && through_container(&e.a) {
                            set.insert(e.b.clone());
                        }
                        if set.contains(&e.b) && through_container(&e.b) {
                            set.insert(e.a.clone());
                        }
                        // A port and its container belong together, though the
                        // line between them runs through a network.
                        if let Some(container) = &e.via {
                            if &e.a == f {
                                set.insert(container.clone());
                            }
                            if set.contains(container) && set.contains(&e.b) && container == f {
                                set.insert(e.a.clone());
                            }
                        }
                    }
                }
                set
            }
        };
        Self { key, related }
    }

    pub(super) fn dims(&self, key: &str) -> bool {
        self.key.is_some() && !self.related.contains(key)
    }

    pub(super) fn lights(&self, e: &Edge) -> bool {
        self.key.is_none() || (self.related.contains(&e.a) && self.related.contains(&e.b))
    }
}
