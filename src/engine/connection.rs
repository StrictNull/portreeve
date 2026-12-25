//! Opening a connection to an engine.

use super::profile::{EngineKind, EngineProfile, home, present};
use anyhow::{Result, anyhow, bail};
use bollard::Docker;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Debug, Default)]
pub struct EngineInfo {
    pub profile: String,
    pub endpoint: String,
    /// What the daemon says it is, e.g. "Docker Engine - Community" or "Moby".
    pub flavor: String,
    pub version: String,
    pub api_version: String,
    pub os: String,
    pub arch: String,
    pub kernel: String,
    pub cpus: i64,
    pub mem_total: i64,
    pub storage_driver: String,
    pub root_dir: String,
    pub host_name: String,
    pub operating_system: String,
}

#[derive(Clone)]
pub struct Connection {
    pub docker: Docker,
    pub info: Arc<EngineInfo>,
}

/// A local engine: a Unix socket, or a named pipe on Windows.
fn open_local(endpoint: &str) -> Result<Docker> {
    let v = bollard::API_DEFAULT_VERSION;
    #[cfg(unix)]
    return Ok(Docker::connect_with_unix(endpoint, 30, v)?);
    #[cfg(windows)]
    return Ok(Docker::connect_with_named_pipe(endpoint, 30, v)?);
}

pub(super) fn open(endpoint: &str, cert_path: Option<&str>) -> Result<Docker> {
    let v = bollard::API_DEFAULT_VERSION;
    if let Some(path) = endpoint.strip_prefix("unix://") {
        if cfg!(windows) {
            bail!("{endpoint} is a Unix socket (use npipe:// or tcp:// on Windows)");
        }
        if !std::path::Path::new(path).exists() {
            bail!("no socket at {path}");
        }
        open_local(path)
    } else if endpoint.starts_with("npipe://") {
        if !cfg!(windows) {
            bail!("{endpoint} is a named pipe, which only Windows has");
        }
        open_local(endpoint)
    } else if endpoint.starts_with("wsl://") {
        if !cfg!(windows) {
            bail!("{endpoint} is a WSL distribution, which only Windows has");
        }
        match crate::engine::wsl::distro(endpoint) {
            Some(distro) => crate::engine::wsl::client(distro),
            None => bail!("{endpoint} should be wsl:// and the name of a distribution"),
        }
    } else if endpoint.starts_with("ssh://") {
        // Uses the system ssh, so keys, agent and ~/.ssh/config apply as usual.
        #[cfg(unix)]
        return Ok(Docker::connect_with_ssh(endpoint, 30, v, None)?);
        #[cfg(not(unix))]
        bail!("engines over SSH are not supported on Windows yet (use tcp://)");
    } else if endpoint.starts_with("tcp://")
        || endpoint.starts_with("http://")
        || endpoint.starts_with("https://")
    {
        match cert_path.map(str::trim).filter(|c| !c.is_empty()) {
            Some(dir) => {
                let dir = match dir.strip_prefix("~/") {
                    Some(rest) => home().join(rest),
                    None => PathBuf::from(dir),
                };
                Ok(Docker::connect_with_ssl(
                    endpoint,
                    &dir.join("key.pem"),
                    &dir.join("cert.pem"),
                    &dir.join("ca.pem"),
                    30,
                    v,
                )?)
            }
            None => Ok(Docker::connect_with_http(endpoint, 30, v)?),
        }
    } else if endpoint.starts_with('/') && cfg!(unix) {
        open_local(endpoint)
    } else if cfg!(windows) {
        bail!("unsupported endpoint {endpoint} (use npipe://, wsl:// or tcp://)")
    } else {
        bail!("unsupported endpoint {endpoint} (use unix://, ssh:// or tcp://)")
    }
}

pub async fn connect(profile: EngineProfile) -> Result<Connection> {
    let candidates = profile.candidates();
    if cfg!(windows) && profile.kind == EngineKind::Colima && candidates.is_empty() {
        bail!("Colima does not run on Windows");
    }
    if profile.kind == EngineKind::Wsl && profile.host.is_none() {
        if !cfg!(windows) {
            bail!("WSL is part of Windows");
        }
        if !profile.looks_available() {
            bail!("not set up yet (Settings can do that)");
        }
    }
    if !profile.looks_available() {
        bail!(
            "not running (no socket in {} known location{})",
            candidates.len(),
            if candidates.len() == 1 { "" } else { "s" }
        );
    }
    let mut last = anyhow!("no endpoints configured for {}", profile.name);
    for endpoint in candidates {
        if present(&endpoint) == Some(false) {
            continue;
        }
        let attempt = async {
            if let Some(distro) = crate::engine::wsl::distro(&endpoint) {
                // Connecting would start the distribution, and to no end.
                if cfg!(windows) && !crate::engine::wsl::running(distro).await {
                    bail!("not running (the {distro} distribution is stopped)");
                }
            }
            let docker = open(&endpoint, profile.cert_path.as_deref())?;
            let docker = tokio::time::timeout(
                // Remote links need longer than a local socket.
                Duration::from_secs(
                    if endpoint.starts_with("unix://") || endpoint.starts_with("npipe://") {
                        4
                    } else {
                        20
                    },
                ),
                docker.negotiate_version(),
            )
            .await
            .map_err(|_| anyhow!("timed out"))??;
            let version = docker.version().await?;
            let info = docker.info().await.ok();
            anyhow::Ok((docker, version, info))
        };
        match attempt.await {
            Ok((docker, version, info)) => {
                let platform = version
                    .platform
                    .as_ref()
                    .map(|p| p.name.clone())
                    .unwrap_or_default();
                let flavor = if !platform.trim().is_empty() {
                    platform
                } else if endpoint.contains("/.rd/") {
                    "Moby (Rancher Desktop)".to_string()
                } else {
                    "Moby".to_string()
                };
                let info = info.unwrap_or_default();
                return Ok(Connection {
                    docker,
                    info: Arc::new(EngineInfo {
                        profile: profile.name.clone(),
                        endpoint,
                        flavor,
                        version: version.version.unwrap_or_default(),
                        api_version: version.api_version.unwrap_or_default(),
                        os: version.os.unwrap_or_default(),
                        arch: version.arch.unwrap_or_default(),
                        kernel: version.kernel_version.unwrap_or_default(),
                        cpus: info.ncpu.unwrap_or(0),
                        mem_total: info.mem_total.unwrap_or(0),
                        storage_driver: info.driver.unwrap_or_default(),
                        root_dir: info.docker_root_dir.unwrap_or_default(),
                        host_name: info.name.unwrap_or_default(),
                        operating_system: info.operating_system.unwrap_or_default(),
                    }),
                });
            }
            Err(err) => last = err.context(endpoint),
        }
    }
    Err(last)
}

/// The engine that tests may create and remove things on, if one is named:
/// `PORTREEVE_TEST_ENGINE=tcp://127.0.0.1:23751 cargo test -- --ignored`.
/// `PORTREEVE_TEST_DIAL="docker system dial-stdio"` reaches it through that
/// command instead, the way an engine in WSL is reached.
#[cfg(test)]
pub fn test_engine() -> Docker {
    if let Ok(line) = std::env::var("PORTREEVE_TEST_DIAL") {
        let mut words = line.split_whitespace();
        let program = words.next().expect("a command in PORTREEVE_TEST_DIAL");
        let docker = crate::engine::stdio::connect(crate::engine::stdio::Dial::new(program, words))
            .expect("a client for the test engine");
        // Settle on a version the engine knows, from wherever this is called.
        return std::thread::spawn(move || crate::engine::RT.block_on(docker.negotiate_version()))
            .join()
            .expect("the thread that asks")
            .expect("the test engine's version");
    }
    let host = std::env::var("PORTREEVE_TEST_ENGINE")
        .expect("set PORTREEVE_TEST_ENGINE to an engine that tests may use");
    open(&host, None).expect("the test engine's address")
}
