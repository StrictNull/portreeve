//! The rows of each list: filtered, sorted and grouped.

use super::Portreeve;
use super::state::{CFilter, CRow, KRow};
use crate::engine::{self, CState};
use gpui_kit::*;

impl Portreeve {
    pub fn query(&self, cx: &App) -> String {
        self.search.read(cx).value().trim().to_lowercase()
    }

    /// Recomputes which rows each list shows from the snapshot, search and filters.
    pub fn rebuild_rows(&mut self, cx: &App) {
        let q = self.query(cx);
        let snap = self.snap.clone();
        let hit =
            |fields: &[&str]| q.is_empty() || fields.iter().any(|f| f.to_lowercase().contains(&q));

        let visible: Vec<usize> = snap
            .containers
            .iter()
            .enumerate()
            .filter(|(_, c)| c.k8s.is_none())
            .filter(|(_, c)| match self.c_filter {
                CFilter::All => true,
                CFilter::Running => c.state.is_active(),
                CFilter::Stopped => !c.state.is_active(),
            })
            .filter(|(_, c)| {
                hit(&[
                    &c.name,
                    &c.image,
                    &c.id,
                    c.project.as_deref().unwrap_or(""),
                    &c.ports_label(),
                ])
            })
            .map(|(i, _)| i)
            .collect();

        self.c_rows.clear();
        if self.cfg.general.group_by_project {
            let mut projects: Vec<&str> = visible
                .iter()
                .filter_map(|&i| snap.containers[i].project.as_deref())
                .collect();
            projects.sort_unstable();
            projects.dedup();
            for project in projects {
                let members: Vec<usize> = visible
                    .iter()
                    .copied()
                    .filter(|&i| snap.containers[i].project.as_deref() == Some(project))
                    .collect();
                self.c_rows.push(CRow::Group {
                    project: project.to_string(),
                    total: members.len(),
                    running: members
                        .iter()
                        .filter(|&&i| snap.containers[i].state == CState::Running)
                        .count(),
                });
                // Searching should always show its matches.
                if q.is_empty() && self.collapsed.contains(project) {
                    continue;
                }
                self.c_rows.extend(members.into_iter().map(CRow::Item));
            }
            self.c_rows.extend(
                visible
                    .iter()
                    .copied()
                    .filter(|&i| snap.containers[i].project.is_none())
                    .map(CRow::Item),
            );
        } else {
            self.c_rows.extend(visible.into_iter().map(CRow::Item));
        }

        // Kubernetes: namespace > pod > containers, pause containers left out.
        self.k_rows.clear();
        let mut kube: Vec<(usize, &engine::K8s)> = snap
            .containers
            .iter()
            .enumerate()
            .filter_map(|(i, c)| c.k8s.as_ref().filter(|k| !k.sandbox).map(|k| (i, k)))
            .filter(|(i, _)| match self.c_filter {
                CFilter::All => true,
                CFilter::Running => snap.containers[*i].state.is_active(),
                CFilter::Stopped => !snap.containers[*i].state.is_active(),
            })
            .filter(|(i, k)| {
                hit(&[
                    &k.namespace,
                    &k.pod,
                    &k.container,
                    &snap.containers[*i].image,
                ])
            })
            .collect();
        kube.sort_by(|a, b| {
            (&a.1.namespace, &a.1.pod, &a.1.container).cmp(&(
                &b.1.namespace,
                &b.1.pod,
                &b.1.container,
            ))
        });
        let mut at = 0;
        while at < kube.len() {
            let ns = &kube[at].1.namespace;
            let ns_end = at
                + kube[at..]
                    .iter()
                    .take_while(|(_, k)| &k.namespace == ns)
                    .count();
            let mut pods = 0;
            let header = self.k_rows.len();
            self.k_rows.push(KRow::Namespace {
                name: ns.clone(),
                pods: 0,
            });
            let ns_open = !q.is_empty() || !self.collapsed.contains(&format!("ns:{ns}"));
            while at < ns_end {
                let pod = &kube[at].1.pod;
                let pod_end = at
                    + kube[at..ns_end]
                        .iter()
                        .take_while(|(_, k)| &k.pod == pod)
                        .count();
                pods += 1;
                if ns_open {
                    let members = &kube[at..pod_end];
                    self.k_rows.push(KRow::Pod {
                        namespace: ns.clone(),
                        name: pod.clone(),
                        total: members.len(),
                        running: members
                            .iter()
                            .filter(|(i, _)| snap.containers[*i].state == CState::Running)
                            .count(),
                    });
                    if !q.is_empty() || !self.collapsed.contains(&format!("pod:{ns}/{pod}")) {
                        self.k_rows
                            .extend(members.iter().map(|(i, _)| KRow::Item(*i)));
                    }
                }
                at = pod_end;
            }
            if let KRow::Namespace { pods: n, .. } = &mut self.k_rows[header] {
                *n = pods;
            }
        }

        self.image_rows = (0..snap.images.len())
            .filter(|&i| {
                let im = &snap.images[i];
                hit(&[&im.name, &im.tag, &im.id])
            })
            .collect();
        self.volume_rows = (0..snap.volumes.len())
            .filter(|&i| {
                let v = &snap.volumes[i];
                hit(&[&v.name, &v.driver])
            })
            .collect();
        self.network_rows = (0..snap.networks.len())
            .filter(|&i| {
                let n = &snap.networks[i];
                hit(&[&n.name, &n.driver, &n.subnet])
            })
            .collect();
    }
}
