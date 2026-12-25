//! Bringing a compose project up, up to date or down from its file.

use anyhow::{Context as _, Result, bail};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt as _, BufReader};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ComposeAction {
    /// Create and start what is missing or changed.
    Up,
    /// Pull newer images first, then recreate what uses them.
    Update,
    /// Stop and remove the project's containers and networks.
    Down,
}

impl ComposeAction {
    pub fn done(self) -> &'static str {
        match self {
            ComposeAction::Up => "is up",
            ComposeAction::Update => "is up to date",
            ComposeAction::Down => "is down",
        }
    }
}

/// The name Compose would give a project in this folder, or the one the file
/// sets itself.
pub fn project_name(file: &Path, contents: &str) -> String {
    let own = contents.lines().find_map(|line| {
        let value = line.strip_prefix("name:")?.trim();
        let value = value.split(" #").next().unwrap_or(value).trim();
        let value = value.trim_matches(['"', '\'']);
        (!value.is_empty()).then(|| value.to_string())
    });
    let folder = || {
        file.parent()
            .and_then(|dir| dir.file_name())
            .map(|name| name.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    };
    let raw = own.unwrap_or_else(folder);
    let name: String = raw
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_'))
        .collect();
    let name = name.trim_start_matches(['-', '_']).to_string();
    if name.is_empty() {
        "project".into()
    } else {
        name
    }
}

/// What the `docker` command needs in its environment to talk to the engine
/// Portreeve is connected to.
pub fn engine_env(endpoint: &str, cert_path: Option<&str>) -> Vec<(&'static str, String)> {
    let mut env = vec![("DOCKER_HOST", endpoint.to_string())];
    match cert_path.map(str::trim).filter(|c| !c.is_empty()) {
        Some(certs) => {
            env.push(("DOCKER_TLS_VERIFY", "1".into()));
            env.push(("DOCKER_CERT_PATH", certs.to_string()));
        }
        // Whatever the shell had set was meant for another engine.
        None => env.push(("DOCKER_TLS_VERIFY", String::new())),
    }
    env.push(("DOCKER_CONTEXT", String::new()));
    env
}

/// The `docker compose` invocations an action takes, without the program.
pub fn compose_args(file: &Path, project: &str, action: ComposeAction) -> Vec<Vec<String>> {
    let base = |rest: &[&str]| {
        let mut args: Vec<String> = ["compose", "--ansi", "never", "--progress", "plain", "-f"]
            .map(String::from)
            .to_vec();
        args.push(file.to_string_lossy().into_owned());
        args.extend(["-p".to_string(), project.to_string()]);
        args.extend(rest.iter().map(|s| s.to_string()));
        args
    };
    match action {
        ComposeAction::Up => vec![base(&["up", "-d", "--remove-orphans"])],
        ComposeAction::Update => vec![base(&["pull"]), base(&["up", "-d", "--remove-orphans"])],
        ComposeAction::Down => vec![base(&["down", "--remove-orphans"])],
    }
}

/// Runs the action with the `docker` command, streaming what it prints.
pub async fn compose(
    endpoint: String,
    cert_path: Option<String>,
    file: PathBuf,
    project: String,
    action: ComposeAction,
    out: async_channel::Sender<String>,
) -> Result<()> {
    // An engine in WSL has docker next to it, and sees paths as Linux does.
    let distro = crate::engine::wsl::distro(&endpoint).map(str::to_string);
    let name = if cfg!(windows) {
        "docker.exe"
    } else {
        "docker"
    };
    let docker = match &distro {
        Some(_) => None,
        None => match crate::engine::install::find(name) {
            Some(docker) => Some(docker),
            None => bail!(
                "The docker command was not found. Compose files are run by `docker compose`, which comes with Docker Desktop, or as the docker-compose-plugin package (Linux) or `brew install docker docker-compose` (macOS)."
            ),
        },
    };
    // Inside the distribution the file is named from its own folder, which
    // needs no translating.
    let named = match (&distro, file.file_name()) {
        (Some(_), Some(name)) => PathBuf::from(name),
        _ => file.clone(),
    };
    for args in compose_args(&named, &project, action) {
        let _ = out.send(format!("$ docker {}", args.join(" "))).await;
        let mut command = match (&distro, &docker) {
            (Some(distro), _) => crate::engine::wsl::docker_in(distro, file.parent()),
            (None, Some(docker)) => {
                let mut command = tokio::process::Command::new(docker);
                command
                    .env("PATH", crate::engine::install::path_env())
                    .envs(engine_env(&endpoint, cert_path.as_deref()));
                if let Some(dir) = file.parent() {
                    command.current_dir(dir);
                }
                command
            }
            (None, None) => unreachable!("docker was found above"),
        };
        command
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(windows)]
        command.creation_flags(0x0800_0000);
        let mut child = command.spawn().context("starting docker compose")?;
        let pump = |reader: Option<Box<dyn tokio::io::AsyncRead + Unpin + Send>>| {
            let out = out.clone();
            async move {
                let Some(reader) = reader else { return };
                let mut lines = BufReader::new(reader).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let line = crate::util::clean_line(&line);
                    if !line.trim().is_empty() {
                        let _ = out.send(line).await;
                    }
                }
            }
        };
        let stdout = child.stdout.take().map(|s| Box::new(s) as _);
        let stderr = child.stderr.take().map(|s| Box::new(s) as _);
        let (_, _, status) = tokio::join!(pump(stdout), pump(stderr), child.wait());
        let status = status?;
        if !status.success() {
            bail!("docker compose failed ({status})");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{ComposeAction, compose_args, engine_env, project_name};
    use std::path::Path;

    #[test]
    fn names_a_project_like_compose_does() {
        let file = Path::new("/home/me/My Shop.v2/compose.yaml");
        assert_eq!(project_name(file, "services:\n  web: {}\n"), "myshopv2");
        assert_eq!(
            project_name(file, "name: \"shop\" # ours\nservices: {}\n"),
            "shop"
        );
        // Only a top-level `name:` counts.
        assert_eq!(project_name(file, "services:\n  name: x\n"), "myshopv2");
    }

    #[test]
    fn builds_compose_commands() {
        let file = Path::new("/srv/shop/compose.yaml");
        let update = compose_args(file, "shop", ComposeAction::Update);
        assert_eq!(update.len(), 2);
        assert_eq!(
            update[0].join(" "),
            "compose --ansi never --progress plain -f /srv/shop/compose.yaml -p shop pull"
        );
        assert!(update[1].join(" ").ends_with("up -d --remove-orphans"));
        let env = engine_env("tcp://10.0.0.5:2376", Some("/certs"));
        assert!(env.contains(&("DOCKER_HOST", "tcp://10.0.0.5:2376".to_string())));
        assert!(env.contains(&("DOCKER_CERT_PATH", "/certs".to_string())));
        let plain = engine_env("unix:///var/run/docker.sock", None);
        assert!(plain.contains(&("DOCKER_TLS_VERIFY", String::new())));
    }

    #[test]
    #[ignore = "needs PORTREEVE_TEST_ENGINE and PORTREEVE_TEST_COMPOSE"]
    fn brings_a_project_up_and_down() {
        use super::compose;
        let endpoint = std::env::var("PORTREEVE_TEST_ENGINE").unwrap();
        let file = std::path::PathBuf::from(std::env::var("PORTREEVE_TEST_COMPOSE").unwrap());
        let docker = crate::engine::test_engine();
        crate::engine::RT.block_on(async {
            let members = || async {
                crate::engine::snapshot(docker.clone())
                    .await
                    .unwrap()
                    .containers
                    .into_iter()
                    .filter(|c| c.project.as_deref() == Some("pt-shop"))
                    .collect::<Vec<_>>()
            };
            let run = |action| {
                let (tx, rx) = async_channel::unbounded();
                let (endpoint, file) = (endpoint.clone(), file.clone());
                async move {
                    let result = compose(endpoint, None, file, "pt-shop".into(), action, tx).await;
                    let mut lines = Vec::new();
                    while let Ok(line) = rx.try_recv() {
                        lines.push(line);
                    }
                    (result, lines)
                }
            };
            let (result, lines) = run(ComposeAction::Update).await;
            assert!(result.is_ok(), "{result:?}\n{}", lines.join("\n"));
            assert!(lines[0].starts_with("$ docker compose"));
            let up = members().await;
            assert_eq!(up.len(), 3);
            assert!(
                up.iter()
                    .all(|c| c.service.is_some() && c.compose_file.is_some())
            );
            let (result, _) = run(ComposeAction::Down).await;
            assert!(result.is_ok());
            assert!(members().await.is_empty());
        });
    }
}
