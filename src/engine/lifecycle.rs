//! Starting, stopping and removing containers, alone or as a project in the order they depend on each other.

use anyhow::{Result, bail};
use bollard::Docker;
use bollard::query_parameters::{
    ListContainersOptionsBuilder, RemoveContainerOptionsBuilder, RestartContainerOptionsBuilder,
    StopContainerOptionsBuilder,
};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContainerOp {
    Start,
    Stop,
    Restart,
    Pause,
    Unpause,
    Kill,
    Remove,
}

impl ContainerOp {
    pub fn past(self) -> &'static str {
        match self {
            ContainerOp::Start => "Started",
            ContainerOp::Stop => "Stopped",
            ContainerOp::Restart => "Restarted",
            ContainerOp::Pause => "Paused",
            ContainerOp::Unpause => "Resumed",
            ContainerOp::Kill => "Killed",
            ContainerOp::Remove => "Removed",
        }
    }
}

/// What a Compose service waits for in a service it depends on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    Started,
    Healthy,
    Completed,
}

/// Reads Compose's `com.docker.compose.depends_on` label, which looks like
/// `db:service_healthy:false,cache:service_started:true`.
pub fn parse_depends_on(label: &str) -> Vec<(String, Wait)> {
    label
        .split(',')
        .filter_map(|entry| {
            let mut parts = entry.trim().split(':');
            let service = parts.next().filter(|s| !s.is_empty())?;
            let wait = match parts.next() {
                Some("service_healthy") => Wait::Healthy,
                Some("service_completed_successfully") => Wait::Completed,
                _ => Wait::Started,
            };
            Some((service.to_string(), wait))
        })
        .collect()
}

/// Orders services so each comes after the ones it depends on. `deps[i]` lists
/// the indexes service `i` depends on. A dependency cycle cannot be honoured;
/// its members keep their given order.
pub fn dependency_order(deps: &[Vec<usize>]) -> Vec<usize> {
    let mut order = Vec::with_capacity(deps.len());
    let mut placed = vec![false; deps.len()];
    while order.len() < deps.len() {
        let ready = (0..deps.len())
            .find(|&i| !placed[i] && deps[i].iter().all(|&d| d >= deps.len() || placed[d]))
            .or_else(|| (0..deps.len()).find(|&i| !placed[i]));
        let Some(i) = ready else { break };
        placed[i] = true;
        order.push(i);
    }
    order
}

/// Blocks until container `id` meets `wait`, as `docker compose up` would.
async fn wait_for(docker: &Docker, id: &str, name: &str, wait: Wait) -> Result<()> {
    if wait == Wait::Started {
        return Ok(());
    }
    let deadline = std::time::Instant::now() + Duration::from_secs(180);
    loop {
        let state = serde_json::to_value(docker.inspect_container(id, None).await?)?;
        let state = &state["State"];
        let status = state["Status"].as_str().unwrap_or("");
        match wait {
            Wait::Healthy => match state["Health"]["Status"].as_str() {
                Some("healthy") => return Ok(()),
                Some("unhealthy") => {
                    bail!("{name} is unhealthy, so what depends on it was not started")
                }
                // No health check defined: running is all there is to wait for.
                None | Some("none") | Some("") if status == "running" => return Ok(()),
                _ if matches!(status, "exited" | "dead") => {
                    bail!(
                        "{name} stopped before becoming healthy, so what depends on it was not started"
                    )
                }
                _ => {}
            },
            _ => {
                if status == "exited" {
                    if state["ExitCode"].as_i64() == Some(0) {
                        return Ok(());
                    }
                    bail!("{name} failed, so what depends on it was not started");
                }
            }
        }
        if std::time::Instant::now() > deadline {
            bail!("gave up waiting for {name} after 3 minutes");
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// Runs `op` on every container of a Compose project. Starting follows the
/// project's `depends_on` (including waiting for health checks); stopping goes
/// the other way round. Returns how many containers were acted on.
pub async fn project_op(
    docker: Docker,
    project: String,
    op: ContainerOp,
    timeout: i32,
) -> Result<usize> {
    struct Member {
        id: String,
        name: String,
        service: String,
        depends: Vec<(String, Wait)>,
        active: bool,
    }
    let members: Vec<Member> = docker
        .list_containers(Some(ListContainersOptionsBuilder::new().all(true).build()))
        .await?
        .into_iter()
        .filter_map(|c| {
            let labels = c.labels.unwrap_or_default();
            if labels.get("com.docker.compose.project") != Some(&project) {
                return None;
            }
            let id = c.id?;
            let name = c
                .names
                .unwrap_or_default()
                .first()
                .map(|n| n.trim_start_matches('/').to_string())
                .unwrap_or_else(|| id.chars().take(12).collect());
            let state = c.state.map(|s| s.to_string()).unwrap_or_default();
            Some(Member {
                id,
                name,
                service: labels
                    .get("com.docker.compose.service")
                    .cloned()
                    .unwrap_or_default(),
                depends: labels
                    .get("com.docker.compose.depends_on")
                    .map(|l| parse_depends_on(l))
                    .unwrap_or_default(),
                active: matches!(state.as_str(), "running" | "paused" | "restarting"),
            })
        })
        .collect();
    let deps: Vec<Vec<usize>> = members
        .iter()
        .map(|m| {
            (0..members.len())
                .filter(|&i| {
                    m.depends
                        .iter()
                        .any(|(service, _)| *service == members[i].service)
                })
                .collect()
        })
        .collect();
    let order = dependency_order(&deps);
    let mut done = 0;

    let stop = matches!(op, ContainerOp::Stop | ContainerOp::Restart);
    let start = matches!(op, ContainerOp::Start | ContainerOp::Restart);
    if !stop && !start {
        // Pause, kill, remove…: order does not matter.
        let results = futures_util::future::join_all(
            members
                .iter()
                .map(|m| container_op(docker.clone(), m.id.clone(), op, timeout)),
        )
        .await;
        if let Some(err) = results.into_iter().find_map(|r| r.err()) {
            return Err(err);
        }
        return Ok(members.len());
    }
    if stop {
        // Dependents first, then what they depend on.
        for &i in order.iter().rev() {
            if members[i].active {
                container_op(
                    docker.clone(),
                    members[i].id.clone(),
                    ContainerOp::Stop,
                    timeout,
                )
                .await?;
                done += 1;
            }
        }
    }
    if start {
        let mut started = 0;
        for &i in &order {
            let m = &members[i];
            for (service, wait) in &m.depends {
                for dep in members.iter().filter(|d| &d.service == service) {
                    wait_for(&docker, &dep.id, &dep.name, *wait).await?;
                }
            }
            if !m.active || op == ContainerOp::Restart {
                container_op(docker.clone(), m.id.clone(), ContainerOp::Start, timeout).await?;
                started += 1;
            }
        }
        done = done.max(started);
    }
    Ok(done)
}

pub async fn container_op(docker: Docker, id: String, op: ContainerOp, timeout: i32) -> Result<()> {
    match op {
        ContainerOp::Start => {
            docker.start_container(&id, None).await?;
        }
        ContainerOp::Stop => {
            docker
                .stop_container(
                    &id,
                    Some(StopContainerOptionsBuilder::new().t(timeout).build()),
                )
                .await?;
        }
        ContainerOp::Restart => {
            docker
                .restart_container(
                    &id,
                    Some(RestartContainerOptionsBuilder::new().t(timeout).build()),
                )
                .await?
        }
        ContainerOp::Pause => docker.pause_container(&id).await?,
        ContainerOp::Unpause => docker.unpause_container(&id).await?,
        ContainerOp::Kill => docker.kill_container(&id, None).await?,
        ContainerOp::Remove => {
            docker
                .remove_container(
                    &id,
                    Some(RemoveContainerOptionsBuilder::new().force(true).build()),
                )
                .await?
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Wait, dependency_order, parse_depends_on};

    #[test]
    fn reads_compose_dependencies() {
        assert_eq!(
            parse_depends_on("db:service_healthy:false,cache:service_started:true"),
            vec![
                ("db".to_string(), Wait::Healthy),
                ("cache".to_string(), Wait::Started)
            ]
        );
        assert_eq!(
            parse_depends_on("migrate:service_completed_successfully:false"),
            vec![("migrate".to_string(), Wait::Completed)]
        );
        assert!(parse_depends_on("").is_empty());
    }

    #[test]
    fn dependencies_start_first() {
        // editor → api → db, listed in the wrong order.
        assert_eq!(dependency_order(&[vec![1], vec![2], vec![]]), vec![2, 1, 0]);
        // A cycle still yields every service once.
        let mut cyclic = dependency_order(&[vec![1], vec![0]]);
        cyclic.sort_unstable();
        assert_eq!(cyclic, vec![0, 1]);
    }
}
