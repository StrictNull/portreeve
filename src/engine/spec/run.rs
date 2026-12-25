//! Running a container, and replacing one with an edited or updated copy.

use super::Spec;
use super::text::text;
use crate::engine;
use anyhow::{Context as _, Result, anyhow};
use bollard::Docker;
use bollard::models::{ContainerCreateBody, ImageConfig};
use bollard::query_parameters::{
    CreateContainerOptionsBuilder, RemoveContainerOptionsBuilder, RenameContainerOptionsBuilder,
    StartContainerOptions, StopContainerOptionsBuilder,
};

/// Takes out of a create request what its image supplies anyway, so that a
/// container recreated from a newer image picks up that image's own settings.
fn strip_image_defaults(body: &mut ContainerCreateBody, image: &ImageConfig) {
    fn same<T: PartialEq>(mine: &Option<T>, theirs: &Option<T>) -> bool {
        mine.is_some() && mine == theirs
    }
    if let (Some(env), Some(theirs)) = (&mut body.env, &image.env) {
        env.retain(|e| !theirs.contains(e));
    }
    if same(&body.cmd, &image.cmd) {
        body.cmd = None;
    }
    if same(&body.entrypoint, &image.entrypoint) {
        body.entrypoint = None;
    }
    if same(&body.working_dir, &image.working_dir) {
        body.working_dir = None;
    }
    if same(&body.user, &image.user) {
        body.user = None;
    }
    if same(&body.stop_signal, &image.stop_signal) {
        body.stop_signal = None;
    }
    if same(&body.healthcheck, &image.healthcheck) {
        body.healthcheck = None;
    }
    if let (Some(labels), Some(theirs)) = (&mut body.labels, &image.labels) {
        labels.retain(|k, v| theirs.get(k) != Some(v));
    }
    if let (Some(ports), Some(theirs)) = (&mut body.exposed_ports, &image.exposed_ports) {
        ports.retain(|p| !theirs.contains(p));
    }
    if let (Some(volumes), Some(theirs)) = (&mut body.volumes, &image.volumes) {
        volumes.retain(|v| !theirs.contains(v));
    }
    // The engine fills in a hostname from the container's ID.
    body.hostname = None;
}

/// A container's configuration as it would be asked for today: its name, the
/// request that recreates it, and whether it is running.
async fn current(docker: &Docker, id: &str) -> Result<(String, ContainerCreateBody, bool)> {
    let inspect = docker.inspect_container(id, None).await?;
    let name = inspect
        .name
        .clone()
        .unwrap_or_default()
        .trim_start_matches('/')
        .to_string();
    let running = inspect
        .state
        .as_ref()
        .and_then(|s| s.running)
        .unwrap_or(false);
    let short: String = inspect
        .id
        .clone()
        .unwrap_or_default()
        .chars()
        .take(12)
        .collect();
    let value = serde_json::to_value(&inspect)?;
    let mut body = crate::engine::migrate::recreate_body(&value)?;
    // The engine names a container after its own ID unless told otherwise.
    let own_hostname = body.hostname.as_deref() == Some(short.as_str());
    if let Some(image_id) = inspect.image.as_deref() {
        if let Ok(image) = docker
            .inspect_image(
                image_id,
                None::<bollard::query_parameters::InspectImageOptions>,
            )
            .await
        {
            if let Some(config) = &image.config {
                let hostname = body.hostname.clone();
                strip_image_defaults(&mut body, config);
                body.hostname = hostname;
            }
        }
    }
    if own_hostname {
        body.hostname = None;
    }
    // Anonymous volumes hold data too: mount them by name so the copy keeps them.
    let host = body.host_config.get_or_insert_with(Default::default);
    let covered: Vec<String> = host
        .binds
        .iter()
        .flatten()
        .filter_map(|b| b.splitn(3, ':').nth(1).map(str::to_string))
        .chain(
            host.mounts
                .iter()
                .flatten()
                .filter_map(|m| m.target.clone()),
        )
        .collect();
    for mount in inspect.mounts.iter().flatten() {
        let is_volume = mount.typ.as_deref() == Some("volume");
        if let (true, Some(name), Some(target)) = (is_volume, &mount.name, &mount.destination) {
            if !covered.contains(target) {
                let mode = if mount.rw == Some(false) { ":ro" } else { "" };
                host.binds
                    .get_or_insert_with(Vec::new)
                    .push(format!("{name}:{target}{mode}"));
            }
        }
    }
    if let Some(volumes) = &mut body.volumes {
        let named: Vec<String> = host
            .binds
            .iter()
            .flatten()
            .filter_map(|b| b.splitn(3, ':').nth(1).map(str::to_string))
            .collect();
        volumes.retain(|v| !named.contains(v));
    }
    Ok((name, body, running))
}

/// The form fields of an existing container.
pub async fn load(docker: Docker, id: String) -> Result<Spec> {
    let (name, body, _) = current(&docker, &id).await?;
    Ok(Spec::from_body(&name, &body))
}

async fn say(progress: &Option<async_channel::Sender<String>>, line: impl Into<String>) {
    if let Some(tx) = progress {
        let _ = tx.send(line.into()).await;
    }
}

/// Pulls `image` unless the engine has it already (or always, with `refresh`).
async fn ensure_image(
    docker: &Docker,
    image: &str,
    refresh: bool,
    progress: &Option<async_channel::Sender<String>>,
) -> Result<()> {
    if !refresh
        && docker
            .inspect_image(
                image,
                None::<bollard::query_parameters::InspectImageOptions>,
            )
            .await
            .is_ok()
    {
        return Ok(());
    }
    say(progress, format!("Pulling {image}…")).await;
    let (tx, rx) = async_channel::bounded::<String>(256);
    let forward = async {
        while let Ok(line) = rx.recv().await {
            say(progress, line).await;
        }
    };
    let (result, _) = tokio::join!(
        engine::pull_image(docker.clone(), image.to_string(), tx),
        forward
    );
    result.with_context(|| format!("pulling {image}"))
}

/// Creates a container from the form, pulling its image first if needed, and
/// starts it unless `start` is off. Returns the new container's ID.
pub async fn run(
    docker: Docker,
    spec: Spec,
    start: bool,
    progress: Option<async_channel::Sender<String>>,
) -> Result<String> {
    let mut body = ContainerCreateBody::default();
    spec.apply(&mut body)?;
    ensure_image(&docker, spec.image.trim(), false, &progress).await?;
    say(&progress, "Creating the container…").await;
    let options = text(&spec.name).map(|n| CreateContainerOptionsBuilder::new().name(&n).build());
    let created = docker.create_container(options, body).await?;
    if start {
        if let Err(err) = docker
            .start_container(&created.id, None::<StartContainerOptions>)
            .await
        {
            // Leave nothing half-made behind.
            let _ = docker
                .remove_container(
                    &created.id,
                    Some(RemoveContainerOptionsBuilder::new().force(true).build()),
                )
                .await;
            return Err(err).context("the container was created but would not start");
        }
    }
    Ok(created.id)
}

/// Replaces a container with a new one of the same name: with `edit`, as the
/// form now describes it; with `refresh`, from a freshly pulled image. The old
/// container is kept until the new one is up, and put back if that fails.
pub async fn recreate(
    docker: Docker,
    id: String,
    edit: Option<Spec>,
    refresh: bool,
    timeout: i32,
    progress: Option<async_channel::Sender<String>>,
) -> Result<String> {
    let (old_name, mut body, was_running) = current(&docker, &id).await?;
    let mut name = old_name.clone();
    if let Some(spec) = &edit {
        spec.apply(&mut body)?;
        if let Some(wanted) = text(&spec.name) {
            name = wanted;
        }
    }
    let image = body
        .image
        .clone()
        .ok_or_else(|| anyhow!("the container does not say which image it uses"))?;
    ensure_image(&docker, &image, refresh, &progress).await?;

    if was_running {
        say(&progress, format!("Stopping {old_name}…")).await;
        docker
            .stop_container(
                &id,
                Some(StopContainerOptionsBuilder::new().t(timeout).build()),
            )
            .await?;
    }
    let short: String = id.chars().take(8).collect();
    let parked = format!("{old_name}-replaced-{short}");
    docker
        .rename_container(
            &id,
            RenameContainerOptionsBuilder::new().name(&parked).build(),
        )
        .await?;
    // From here on, a failure has to put the old container back.
    let restore = |docker: Docker, id: String, old_name: String| async move {
        let _ = docker
            .rename_container(
                &id,
                RenameContainerOptionsBuilder::new().name(&old_name).build(),
            )
            .await;
        if was_running {
            let _ = docker
                .start_container(&id, None::<StartContainerOptions>)
                .await;
        }
    };

    say(&progress, format!("Creating {name}…")).await;
    let created = match docker
        .create_container(
            Some(CreateContainerOptionsBuilder::new().name(&name).build()),
            body,
        )
        .await
    {
        Ok(created) => created,
        Err(err) => {
            restore(docker.clone(), id.clone(), old_name.clone()).await;
            return Err(err).context("the new container could not be created; the old one is back");
        }
    };
    if was_running {
        if let Err(err) = docker
            .start_container(&created.id, None::<StartContainerOptions>)
            .await
        {
            let _ = docker
                .remove_container(
                    &created.id,
                    Some(RemoveContainerOptionsBuilder::new().force(true).build()),
                )
                .await;
            restore(docker.clone(), id.clone(), old_name.clone()).await;
            return Err(err).context("the new container would not start; the old one is back");
        }
    }
    docker
        .remove_container(
            &id,
            Some(RemoveContainerOptionsBuilder::new().force(true).build()),
        )
        .await
        .context("the new container is up, but the old one could not be removed")?;
    Ok(created.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::spec::tests::lines;

    #[test]
    fn leaves_out_what_the_image_supplies() {
        let image = ImageConfig {
            env: Some(lines(&["PATH=/usr/bin", "NGINX_VERSION=1.27"])),
            cmd: Some(lines(&["nginx"])),
            working_dir: Some("/srv".into()),
            labels: Some([("maintainer".to_string(), "them".to_string())].into()),
            exposed_ports: Some(lines(&["80/tcp"])),
            ..Default::default()
        };
        let mut body = ContainerCreateBody {
            env: Some(lines(&["PATH=/usr/bin", "NGINX_VERSION=1.27", "MODE=fast"])),
            cmd: Some(lines(&["nginx"])),
            working_dir: Some("/app".into()),
            labels: Some(
                [
                    ("maintainer".to_string(), "them".to_string()),
                    ("team".to_string(), "web".to_string()),
                ]
                .into(),
            ),
            exposed_ports: Some(lines(&["80/tcp", "9000/tcp"])),
            ..Default::default()
        };
        strip_image_defaults(&mut body, &image);
        assert_eq!(body.env, Some(lines(&["MODE=fast"])));
        assert_eq!(body.cmd, None);
        assert_eq!(body.working_dir.as_deref(), Some("/app"));
        assert_eq!(body.labels.unwrap().len(), 1);
        assert_eq!(body.exposed_ports, Some(lines(&["9000/tcp"])));
    }

    #[test]
    #[ignore = "needs PORTREEVE_TEST_ENGINE"]
    fn runs_edits_and_replaces_a_container() {
        let docker = engine::test_engine();
        engine::RT.block_on(async {
            let force = || Some(RemoveContainerOptionsBuilder::new().force(true).build());
            for name in ["pt-spec", "pt-spec-blocker"] {
                let _ = docker.remove_container(name, force()).await;
            }
            let spec = Spec {
                image: "alpine:3.20".into(),
                name: "pt-spec".into(),
                command: "sleep 600".into(),
                env: lines(&["A=1"]),
                ports: lines(&["18080:80"]),
                volumes: lines(&["pt-spec-data:/data", "/anon"]),
                restart: "no".into(),
                ..Default::default()
            };
            let id = run(docker.clone(), spec.clone(), true, None).await.unwrap();
            let anon = |id: String| {
                let docker = docker.clone();
                async move {
                    let c = docker.inspect_container(&id, None).await.unwrap();
                    c.mounts
                        .unwrap()
                        .into_iter()
                        .find(|m| m.destination.as_deref() == Some("/anon"))
                        .and_then(|m| m.name)
                        .unwrap()
                }
            };
            let volume = anon(id.clone()).await;

            // What comes back is what went in, without the image's own settings.
            let loaded = load(docker.clone(), id.clone()).await.unwrap();
            assert_eq!(loaded.env, spec.env);
            assert_eq!(loaded.command, "sleep 600");
            assert_eq!(loaded.ports, spec.ports);
            assert!(loaded.volumes.contains(&"pt-spec-data:/data".to_string()));
            assert!(loaded.volumes.contains(&format!("{volume}:/anon")));

            // An edit replaces the container and keeps its data and its state.
            let mut edited = loaded.clone();
            edited.env.push("B=2".into());
            edited.ports = lines(&["18081:80"]);
            let new = recreate(docker.clone(), id.clone(), Some(edited), false, 1, None)
                .await
                .unwrap();
            assert_ne!(new, id);
            assert!(docker.inspect_container(&id, None).await.is_err());
            let c = docker.inspect_container("pt-spec", None).await.unwrap();
            assert_eq!(c.id.as_deref(), Some(new.as_str()));
            assert_eq!(c.state.unwrap().running, Some(true));
            let env = c.config.unwrap().env.unwrap();
            assert!(env.contains(&"B=2".to_string()));
            assert_eq!(env.iter().filter(|e| e.starts_with("PATH=")).count(), 1);
            assert_eq!(anon(new.clone()).await, volume);

            // A copy that cannot start gives way to the original again.
            let blocker = Spec {
                image: "alpine:3.20".into(),
                name: "pt-spec-blocker".into(),
                command: "sleep 600".into(),
                ports: lines(&["18082:80"]),
                ..Default::default()
            };
            run(docker.clone(), blocker, true, None).await.unwrap();
            let mut clash = load(docker.clone(), new.clone()).await.unwrap();
            clash.ports = lines(&["18082:80"]);
            let failed = recreate(docker.clone(), new.clone(), Some(clash), false, 1, None).await;
            assert!(failed.is_err());
            let c = docker.inspect_container("pt-spec", None).await.unwrap();
            assert_eq!(c.id.as_deref(), Some(new.as_str()));
            assert_eq!(c.state.unwrap().running, Some(true));

            for name in ["pt-spec", "pt-spec-blocker"] {
                let _ = docker.remove_container(name, force()).await;
            }
            let _ = docker
                .remove_volume(
                    "pt-spec-data",
                    None::<bollard::query_parameters::RemoveVolumeOptions>,
                )
                .await;
        });
    }
}
