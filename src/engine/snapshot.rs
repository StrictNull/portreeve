//! Everything the lists show, read from the engine at once.

use anyhow::{Context as _, Result};
use bollard::Docker;
use bollard::query_parameters::{
    ListContainersOptionsBuilder, ListImagesOptionsBuilder, ListNetworksOptions, ListVolumesOptions,
};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CState {
    Running,
    Paused,
    Restarting,
    Exited,
    Created,
    Dead,
    Other,
}

impl CState {
    fn parse(s: &str) -> Self {
        match s {
            "running" => CState::Running,
            "paused" => CState::Paused,
            "restarting" => CState::Restarting,
            "exited" => CState::Exited,
            "created" => CState::Created,
            "dead" | "removing" => CState::Dead,
            _ => CState::Other,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            CState::Running => "Running",
            CState::Paused => "Paused",
            CState::Restarting => "Restarting",
            CState::Exited => "Stopped",
            CState::Created => "Created",
            CState::Dead => "Dead",
            CState::Other => "Unknown",
        }
    }
    pub fn is_active(self) -> bool {
        matches!(self, CState::Running | CState::Paused | CState::Restarting)
    }
}

#[derive(Clone, Debug)]
pub struct PortMap {
    pub host: Option<u16>,
    pub container: u16,
    pub proto: String,
}

/// Where a container sits in a Kubernetes cluster, when the kubelet created it.
#[derive(Clone, Debug)]
pub struct K8s {
    pub namespace: String,
    pub pod: String,
    pub container: String,
    /// The pod's pause container, which only holds its network namespace.
    pub sandbox: bool,
}

#[derive(Clone, Debug)]
pub struct ContainerRow {
    pub k8s: Option<K8s>,
    pub id: String,
    pub name: String,
    pub image: String,
    pub image_id: String,
    pub state: CState,
    pub status: String,
    pub ports: Vec<PortMap>,
    pub created: i64,
    pub project: Option<String>,
    /// The Compose service this is a container of.
    pub service: Option<String>,
    /// The compose file its project was started from, as the engine noted it.
    pub compose_file: Option<String>,
    pub networks: Vec<String>,
    pub volumes: Vec<String>,
}

impl ContainerRow {
    /// Name to show: Kubernetes container names are long and machine-made.
    pub fn display_name(&self) -> String {
        match &self.k8s {
            Some(k) => format!("{} / {}", k.pod, k.container),
            None => self.name.clone(),
        }
    }
    pub fn short_id(&self) -> &str {
        &self.id[..self.id.len().min(12)]
    }
    pub fn ports_label(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        for p in &self.ports {
            let s = match p.host {
                Some(h) => format!("{h}:{}", p.container),
                None => continue,
            };
            if !parts.contains(&s) {
                parts.push(s);
            }
        }
        parts.join(", ")
    }
    pub fn first_host_port(&self) -> Option<u16> {
        self.ports.iter().find_map(|p| p.host)
    }
}

#[derive(Clone, Debug)]
pub struct ImageRow {
    pub id: String,
    pub name: String,
    pub tag: String,
    pub size: i64,
    pub created: i64,
    pub in_use: usize,
    pub dangling: bool,
}

impl ImageRow {
    pub fn short_id(&self) -> &str {
        let id = self.id.strip_prefix("sha256:").unwrap_or(&self.id);
        &id[..id.len().min(12)]
    }
    pub fn reference(&self) -> String {
        if self.dangling {
            self.id.clone()
        } else {
            format!("{}:{}", self.name, self.tag)
        }
    }
}

#[derive(Clone, Debug)]
pub struct VolumeRow {
    pub name: String,
    pub driver: String,
    pub mountpoint: String,
    pub created: String,
    pub in_use: usize,
}

#[derive(Clone, Debug)]
pub struct NetworkRow {
    pub id: String,
    pub name: String,
    pub driver: String,
    pub scope: String,
    pub subnet: String,
    pub in_use: usize,
    pub builtin: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub containers: Vec<ContainerRow>,
    pub images: Vec<ImageRow>,
    pub volumes: Vec<VolumeRow>,
    pub networks: Vec<NetworkRow>,
}

impl Snapshot {
    /// Containers the user manages directly, i.e. not created by Kubernetes.
    pub fn plain(&self) -> impl Iterator<Item = &ContainerRow> {
        self.containers.iter().filter(|c| c.k8s.is_none())
    }
    /// Kubernetes workload containers, without the pods' pause containers.
    pub fn kube(&self) -> impl Iterator<Item = &ContainerRow> {
        self.containers
            .iter()
            .filter(|c| c.k8s.as_ref().is_some_and(|k| !k.sandbox))
    }
    pub fn running(&self) -> usize {
        self.containers
            .iter()
            .filter(|c| c.state == CState::Running)
            .count()
    }
    pub fn image_bytes(&self) -> i64 {
        let mut seen = HashSet::new();
        self.images
            .iter()
            .filter(|i| seen.insert(i.id.as_str()))
            .map(|i| i.size)
            .sum()
    }
}

pub async fn snapshot(docker: Docker) -> Result<Snapshot> {
    let (containers, images, volumes, networks) = tokio::join!(
        docker.list_containers(Some(ListContainersOptionsBuilder::new().all(true).build())),
        docker.list_images(Some(ListImagesOptionsBuilder::new().all(false).build())),
        docker.list_volumes(None::<ListVolumesOptions>),
        docker.list_networks(None::<ListNetworksOptions>),
    );
    let containers = containers.context("listing containers")?;

    let mut rows: Vec<ContainerRow> = containers
        .into_iter()
        .map(|c| {
            let labels = c.labels.unwrap_or_default();
            let name = c
                .names
                .unwrap_or_default()
                .into_iter()
                .next()
                .map(|n| n.trim_start_matches('/').to_string())
                .unwrap_or_default();
            let mut ports: Vec<PortMap> = c
                .ports
                .unwrap_or_default()
                .into_iter()
                .map(|p| PortMap {
                    host: p.public_port,
                    container: p.private_port,
                    proto: p.typ.map(|t| t.to_string()).unwrap_or_default(),
                })
                .collect();
            ports.sort_by_key(|p| (p.host.is_none(), p.host, p.container));
            let mut networks: Vec<String> = c
                .network_settings
                .and_then(|n| n.networks)
                .map(|n| n.into_keys().collect())
                .unwrap_or_default();
            networks.sort();
            let volumes = c
                .mounts
                .unwrap_or_default()
                .into_iter()
                .filter_map(|m| m.name)
                .collect();
            let k8s = labels.get("io.kubernetes.pod.name").map(|pod| K8s {
                namespace: labels
                    .get("io.kubernetes.pod.namespace")
                    .cloned()
                    .unwrap_or_else(|| "default".into()),
                pod: pod.clone(),
                container: labels
                    .get("io.kubernetes.container.name")
                    .cloned()
                    .unwrap_or_default(),
                sandbox: labels.get("io.kubernetes.docker.type").map(String::as_str)
                    == Some("podsandbox"),
            });
            ContainerRow {
                k8s,
                id: c.id.unwrap_or_default(),
                name,
                image: c.image.unwrap_or_default(),
                image_id: c.image_id.unwrap_or_default(),
                state: CState::parse(&c.state.map(|s| s.to_string()).unwrap_or_default()),
                status: c.status.unwrap_or_default(),
                ports,
                created: c.created.unwrap_or(0),
                project: labels.get("com.docker.compose.project").cloned(),
                service: labels.get("com.docker.compose.service").cloned(),
                compose_file: labels
                    .get("com.docker.compose.project.config_files")
                    .and_then(|files| files.split(',').next())
                    .map(str::to_string),
                networks,
                volumes,
            }
        })
        .collect();
    rows.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));

    let mut image_use: HashMap<&str, usize> = HashMap::new();
    let mut volume_use: HashMap<&str, usize> = HashMap::new();
    let mut network_use: HashMap<&str, usize> = HashMap::new();
    for c in &rows {
        *image_use.entry(c.image_id.as_str()).or_default() += 1;
        for v in &c.volumes {
            *volume_use.entry(v.as_str()).or_default() += 1;
        }
        for n in &c.networks {
            *network_use.entry(n.as_str()).or_default() += 1;
        }
    }

    let mut image_rows = Vec::new();
    for img in images.unwrap_or_default() {
        let in_use = image_use.get(img.id.as_str()).copied().unwrap_or(0);
        let tags: Vec<String> = img
            .repo_tags
            .iter()
            .filter(|t| t.as_str() != "<none>:<none>")
            .cloned()
            .collect();
        if tags.is_empty() {
            let name = img
                .repo_digests
                .first()
                .and_then(|d| d.split('@').next())
                .unwrap_or("<none>")
                .to_string();
            image_rows.push(ImageRow {
                id: img.id.clone(),
                name,
                tag: "<none>".into(),
                size: img.size,
                created: img.created,
                in_use,
                dangling: true,
            });
        }
        for t in tags {
            let (name, tag) = match t.rsplit_once(':') {
                Some((n, tg)) if !tg.contains('/') => (n.to_string(), tg.to_string()),
                _ => (t.clone(), "latest".to_string()),
            };
            image_rows.push(ImageRow {
                id: img.id.clone(),
                name,
                tag,
                size: img.size,
                created: img.created,
                in_use,
                dangling: false,
            });
        }
    }
    image_rows.sort_by(|a, b| {
        (a.dangling, a.name.to_lowercase(), &a.tag).cmp(&(
            b.dangling,
            b.name.to_lowercase(),
            &b.tag,
        ))
    });

    let mut volume_rows: Vec<VolumeRow> = volumes
        .ok()
        .and_then(|v| v.volumes)
        .unwrap_or_default()
        .into_iter()
        .map(|v| VolumeRow {
            in_use: volume_use.get(v.name.as_str()).copied().unwrap_or(0),
            name: v.name,
            driver: v.driver,
            mountpoint: v.mountpoint,
            created: v.created_at.unwrap_or_default(),
        })
        .collect();
    volume_rows.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));

    let mut network_rows: Vec<NetworkRow> = networks
        .unwrap_or_default()
        .into_iter()
        .map(|n| {
            let name = n.name.unwrap_or_default();
            let subnet = n
                .ipam
                .and_then(|i| i.config)
                .and_then(|c| c.into_iter().find_map(|c| c.subnet))
                .unwrap_or_default();
            NetworkRow {
                id: n.id.unwrap_or_default(),
                builtin: matches!(name.as_str(), "bridge" | "host" | "none"),
                in_use: network_use.get(name.as_str()).copied().unwrap_or(0),
                name,
                driver: n.driver.unwrap_or_default(),
                scope: n.scope.unwrap_or_default(),
                subnet,
            }
        })
        .collect();
    network_rows.sort_by(|a, b| {
        (!a.builtin, a.name.to_lowercase()).cmp(&(!b.builtin, b.name.to_lowercase()))
    });

    Ok(Snapshot {
        containers: rows,
        images: image_rows,
        volumes: volume_rows,
        networks: network_rows,
    })
}

pub async fn inspect_container(docker: Docker, id: String) -> Result<serde_json::Value> {
    let r = docker.inspect_container(&id, None).await?;
    Ok(serde_json::to_value(r)?)
}
