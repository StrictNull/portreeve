//! Where each node goes, so that lines cross as little as possible.

use std::collections::HashMap;

pub(super) const PAD: f32 = 24.;

pub(super) const NODE_H: f32 = 46.;

pub(super) const GAP: f32 = 10.;

pub(super) const HEAD_H: f32 = 30.;

/// Padding (including the 1px border) inside a project frame, and its label height.
pub(super) const FRAME_PAD: f32 = 9.;

pub(super) const FRAME_LABEL: f32 = 22.;

/// Spacing of the canvas's background dots.
pub(super) const GRID: f32 = 24.;

pub(super) fn node_y(ix: usize) -> f32 {
    HEAD_H + ix as f32 * (NODE_H + GAP) + NODE_H / 2.
}

/// One thing to place in the middle column: its group, name and networks.
pub(super) struct Item {
    pub(super) project: Option<String>,
    pub(super) name: String,
    pub(super) networks: Vec<String>,
}

/// Orders containers and networks so connected ones sit at similar heights and
/// the lines between them cross as little as possible. Each side is repeatedly
/// moved to the average position of what it connects to; containers of one
/// project always stay together. Returns the container order and a rank per
/// network name (lower is higher up).
pub(super) fn arrange(items: &[Item]) -> (Vec<usize>, HashMap<String, f32>) {
    let mut order: Vec<usize> = (0..items.len()).collect();
    order.sort_by_key(|&i| {
        (
            items[i]
                .project
                .clone()
                .unwrap_or_else(|| "\u{10ffff}".into()),
            items[i].name.to_lowercase(),
        )
    });
    let mut rank: HashMap<String, f32> = HashMap::new();
    let mean = |values: &[f32]| values.iter().sum::<f32>() / values.len() as f32;
    for _ in 0..6 {
        // Networks move to the middle of their containers.
        let mut seats: HashMap<&str, Vec<f32>> = HashMap::new();
        for (pos, &i) in order.iter().enumerate() {
            for net in &items[i].networks {
                seats.entry(net.as_str()).or_default().push(pos as f32);
            }
        }
        // Ties are broken by name so the result is stable; then ranks become 0, 1, 2…
        let mut nets: Vec<(&str, f32)> = seats.iter().map(|(n, v)| (*n, mean(v))).collect();
        nets.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(b.0)));
        rank = nets
            .iter()
            .enumerate()
            .map(|(ix, (name, _))| (name.to_string(), ix as f32))
            .collect();
        // Containers move towards their networks, as whole projects.
        let scale = items.len().max(1) as f32 / rank.len().max(1) as f32;
        let mut own = vec![0f32; items.len()];
        for (pos, &i) in order.iter().enumerate() {
            let ranks: Vec<f32> = items[i]
                .networks
                .iter()
                .filter_map(|n| rank.get(n).map(|r| r * scale))
                .collect();
            own[i] = if ranks.is_empty() {
                pos as f32
            } else {
                mean(&ranks)
            };
        }
        let mut by_project: HashMap<&str, Vec<f32>> = HashMap::new();
        for (i, item) in items.iter().enumerate() {
            if let Some(project) = &item.project {
                by_project.entry(project.as_str()).or_default().push(own[i]);
            }
        }
        let group = |i: usize| match &items[i].project {
            Some(project) => mean(&by_project[project.as_str()]),
            None => own[i],
        };
        let before = order.clone();
        order.sort_by(|&a, &b| {
            group(a)
                .total_cmp(&group(b))
                .then_with(|| items[a].project.cmp(&items[b].project))
                .then_with(|| own[a].total_cmp(&own[b]))
                .then_with(|| {
                    items[a]
                        .name
                        .to_lowercase()
                        .cmp(&items[b].name.to_lowercase())
                })
        });
        if order == before {
            break;
        }
    }
    (order, rank)
}

/// Vertical centres for a column whose nodes each want to sit at `wanted` (level
/// with what they connect to). Nodes are kept a full row apart: where several
/// want the same height they are spread evenly around it, moving each as little
/// as possible, and nothing goes above the column heading.
pub(super) fn level(wanted: &[f32]) -> Vec<f32> {
    let step = NODE_H + GAP;
    let mut order: Vec<usize> = (0..wanted.len()).collect();
    order.sort_by(|&a, &b| wanted[a].total_cmp(&wanted[b]).then(a.cmp(&b)));
    // With row k shifted up by k rows, "a row apart" becomes "not decreasing",
    // which pooling neighbours that are out of order solves exactly.
    let mut pools: Vec<(f32, usize)> = Vec::new();
    for (k, &i) in order.iter().enumerate() {
        pools.push((wanted[i] - k as f32 * step, 1));
        while pools.len() > 1 {
            let (b, a) = (pools[pools.len() - 1], pools[pools.len() - 2]);
            if a.0 / a.1 as f32 <= b.0 / b.1 as f32 {
                break;
            }
            pools.pop();
            *pools.last_mut().unwrap() = (a.0 + b.0, a.1 + b.1);
        }
    }
    let mut out = vec![0f32; wanted.len()];
    let mut k = 0;
    for (sum, n) in pools {
        for _ in 0..n {
            out[order[k]] = sum / n as f32 + k as f32 * step;
            k += 1;
        }
    }
    let top = HEAD_H + NODE_H / 2.;
    if let Some(first) = order.first().map(|&i| out[i]).filter(|y| *y < top) {
        out.iter_mut().for_each(|y| *y += top - first);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{GAP, HEAD_H, Item, NODE_H, arrange, level};
    use std::collections::HashMap;

    fn item(project: Option<&str>, name: &str, nets: &[&str]) -> Item {
        Item {
            project: project.map(str::to_string),
            name: name.to_string(),
            networks: nets.iter().map(|n| n.to_string()).collect(),
        }
    }

    fn crossings(items: &[Item], order: &[usize], rank: &HashMap<String, f32>) -> usize {
        let mut lines = Vec::new();
        for (pos, &i) in order.iter().enumerate() {
            for n in &items[i].networks {
                lines.push((pos as f32, rank[n]));
            }
        }
        let mut count = 0;
        for (x, a) in lines.iter().enumerate() {
            for b in &lines[x + 1..] {
                if (a.0 - b.0) * (a.1 - b.1) < 0. {
                    count += 1;
                }
            }
        }
        count
    }

    #[test]
    fn networks_follow_their_containers() {
        // Alphabetically "bridge" would come first, above the project networks,
        // while its containers (no project) sit at the bottom.
        let items = [
            item(Some("shop"), "shop-db", &["shop_default"]),
            item(Some("shop"), "shop-web", &["shop_default"]),
            item(Some("mail"), "mail-1", &["mail_default"]),
            item(None, "loose-a", &["bridge"]),
            item(None, "loose-b", &["bridge"]),
        ];
        let (order, rank) = arrange(&items);
        assert_eq!(crossings(&items, &order, &rank), 0);
        // Projects stay contiguous.
        let shop: Vec<usize> = order
            .iter()
            .position(|&i| i == 0)
            .into_iter()
            .chain(order.iter().position(|&i| i == 1))
            .collect();
        assert_eq!(shop[0].abs_diff(shop[1]), 1);
    }

    #[test]
    fn levelled_nodes_keep_their_height_and_never_overlap() {
        let step = NODE_H + GAP;
        // Far apart: each stays exactly where it wants to be.
        assert_eq!(level(&[100., 400., 250.]), vec![100., 400., 250.]);
        // Three wanting the same height are spread evenly around it.
        assert_eq!(
            level(&[300., 300., 300.]),
            vec![300. - step, 300., 300. + step]
        );
        // Always a full row apart, and never above the heading.
        let out = level(&[10., 12., 300., 301.]);
        let mut sorted = out.clone();
        sorted.sort_by(f32::total_cmp);
        assert!(
            sorted.windows(2).all(|w| w[1] - w[0] >= step - 0.01),
            "{out:?}"
        );
        assert!(sorted[0] >= HEAD_H + NODE_H / 2. - 0.01, "{out:?}");
    }
}
