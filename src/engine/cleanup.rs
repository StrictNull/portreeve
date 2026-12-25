//! Removing volumes, networks and what is no longer used, and how much space it takes.

use anyhow::Result;
use bollard::Docker;
use bollard::query_parameters::{
    PruneContainersOptions, PruneImagesOptionsBuilder, PruneNetworksOptions, PruneVolumesOptions,
    RemoveVolumeOptionsBuilder,
};
use std::collections::HashMap;

pub async fn remove_volume(docker: Docker, name: String) -> Result<()> {
    docker
        .remove_volume(&name, Some(RemoveVolumeOptionsBuilder::new().build()))
        .await?;
    Ok(())
}

pub async fn remove_network(docker: Docker, id: String) -> Result<()> {
    docker.remove_network(&id).await?;
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PruneKind {
    Containers,
    Images,
    Volumes,
    Networks,
}

impl PruneKind {
    pub fn noun(self) -> &'static str {
        match self {
            PruneKind::Containers => "stopped containers",
            PruneKind::Images => "unused images",
            PruneKind::Volumes => "unused volumes",
            PruneKind::Networks => "unused networks",
        }
    }
}

/// Returns a short human summary of what was removed.
pub async fn prune(docker: Docker, kind: PruneKind) -> Result<String> {
    Ok(match kind {
        PruneKind::Containers => {
            let r = docker
                .prune_containers(None::<PruneContainersOptions>)
                .await?;
            format!(
                "Removed {} containers, reclaimed {}",
                r.containers_deleted.map(|c| c.len()).unwrap_or(0),
                crate::util::bytes(r.space_reclaimed.unwrap_or(0))
            )
        }
        PruneKind::Images => {
            // dangling=false also prunes tagged images that no container uses.
            let mut filters = HashMap::new();
            filters.insert("dangling", vec!["false"]);
            let r = docker
                .prune_images(Some(
                    PruneImagesOptionsBuilder::new().filters(&filters).build(),
                ))
                .await?;
            format!(
                "Removed {} image layers, reclaimed {}",
                r.images_deleted.map(|c| c.len()).unwrap_or(0),
                crate::util::bytes(r.space_reclaimed.unwrap_or(0))
            )
        }
        PruneKind::Volumes => {
            let r = docker.prune_volumes(None::<PruneVolumesOptions>).await?;
            format!(
                "Removed {} volumes, reclaimed {}",
                r.volumes_deleted.map(|c| c.len()).unwrap_or(0),
                crate::util::bytes(r.space_reclaimed.unwrap_or(0))
            )
        }
        PruneKind::Networks => {
            let r = docker.prune_networks(None::<PruneNetworksOptions>).await?;
            format!(
                "Removed {} networks",
                r.networks_deleted.map(|c| c.len()).unwrap_or(0)
            )
        }
    })
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DiskUsage {
    pub images: i64,
    pub containers: i64,
    pub volumes: i64,
    pub build_cache: i64,
    pub reclaimable: i64,
}

impl DiskUsage {
    pub fn total(&self) -> i64 {
        self.images + self.containers + self.volumes + self.build_cache
    }
}

/// What the engine's storage is spent on. Slow on large installs, so call sparingly.
pub async fn disk_usage(docker: Docker) -> Result<DiskUsage> {
    let r = docker.df(None).await?;
    let images = r.image_usage.unwrap_or_default();
    let containers = r.container_usage.unwrap_or_default();
    let volumes = r.volume_usage.unwrap_or_default();
    let cache = r.build_cache_usage.unwrap_or_default();
    Ok(DiskUsage {
        images: images.total_size.unwrap_or(0),
        containers: containers.total_size.unwrap_or(0),
        volumes: volumes.total_size.unwrap_or(0),
        build_cache: cache.total_size.unwrap_or(0),
        reclaimable: images.reclaimable.unwrap_or(0)
            + containers.reclaimable.unwrap_or(0)
            + volumes.reclaimable.unwrap_or(0)
            + cache.reclaimable.unwrap_or(0),
    })
}
