//! Pulling and removing images, and finding out which have a newer version.

use anyhow::{Result, bail};
use bollard::Docker;
use bollard::query_parameters::{CreateImageOptionsBuilder, RemoveImageOptionsBuilder};
use futures_util::StreamExt;
use std::collections::HashSet;

pub async fn remove_image(docker: Docker, reference: String, force: bool) -> Result<()> {
    docker
        .remove_image(
            &reference,
            Some(RemoveImageOptionsBuilder::new().force(force).build()),
            None,
        )
        .await?;
    Ok(())
}

/// Pulls an image, reporting progress lines through `progress`.
pub async fn pull_image(
    docker: Docker,
    reference: String,
    progress: async_channel::Sender<String>,
) -> Result<()> {
    let (image, tag) = match reference.rsplit_once(':') {
        Some((i, t)) if !t.contains('/') => (i.to_string(), t.to_string()),
        _ => (reference.clone(), "latest".to_string()),
    };
    let opts = CreateImageOptionsBuilder::new()
        .from_image(&image)
        .tag(&tag)
        .build();
    let mut stream = docker.create_image(Some(opts), None, None);
    while let Some(item) = stream.next().await {
        let item = item?;
        if let Some(err) = item.error_detail.and_then(|e| e.message) {
            bail!(err);
        }
        if let Some(status) = item.status {
            let line = match item.id {
                Some(id) => format!("{id}: {status}"),
                None => status,
            };
            let _ = progress.try_send(line);
        }
    }
    Ok(())
}

/// The image references among `references` that the registry now serves a
/// different version of. Images built here, and registries that do not answer,
/// are passed over.
pub async fn outdated_images(docker: Docker, references: Vec<String>) -> HashSet<String> {
    let mut out = HashSet::new();
    for reference in references {
        if reference.starts_with("sha256:") || reference.contains('@') {
            continue;
        }
        let local = docker
            .inspect_image(
                &reference,
                None::<bollard::query_parameters::InspectImageOptions>,
            )
            .await;
        let digests = match local {
            Ok(image) => image.repo_digests.unwrap_or_default(),
            Err(_) => continue,
        };
        // No digest: it never came from a registry.
        if digests.is_empty() {
            continue;
        }
        let Ok(remote) = docker.inspect_registry_image(&reference, None).await else {
            continue;
        };
        let Some(digest) = remote.descriptor.digest else {
            continue;
        };
        if !digests.iter().any(|d| d.ends_with(&digest)) {
            out.insert(reference);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "needs PORTREEVE_TEST_ENGINE and the network"]
    fn tells_which_images_have_newer_versions() {
        use super::{outdated_images, pull_image};
        use crate::engine::{RT, test_engine};
        use bollard::query_parameters::{RemoveImageOptions, TagImageOptionsBuilder};
        use std::collections::HashSet;
        let docker = test_engine();
        RT.block_on(async {
            let (tx, _rx) = async_channel::unbounded();
            // An old release, tagged as the latest, stands in for one pulled long ago.
            pull_image(docker.clone(), "busybox:1.36.0".into(), tx.clone())
                .await
                .unwrap();
            pull_image(docker.clone(), "alpine:3.20".into(), tx)
                .await
                .unwrap();
            let tag = TagImageOptionsBuilder::new()
                .repo("busybox")
                .tag("latest")
                .build();
            docker.tag_image("busybox:1.36.0", Some(tag)).await.unwrap();
            let references = ["busybox:latest", "alpine:3.20", "sha256:abc"].map(String::from);
            let outdated = outdated_images(docker.clone(), references.to_vec()).await;
            for image in ["busybox:latest", "busybox:1.36.0"] {
                let _ = docker
                    .remove_image(image, None::<RemoveImageOptions>, None)
                    .await;
            }
            assert_eq!(outdated, HashSet::from(["busybox:latest".to_string()]));
        });
    }
}
