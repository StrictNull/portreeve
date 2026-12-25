//! Which engines there are, and where each is found on this computer.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EngineKind {
    Docker,
    Moby,
    /// Docker Engine inside a Colima-managed Linux VM.
    Colima,
    /// An engine on another machine, reached over SSH or TCP.
    Remote,
    /// Docker Engine inside a WSL distribution that Portreeve keeps, on Windows.
    Wsl,
}

impl EngineKind {
    pub fn label(self) -> &'static str {
        match self {
            EngineKind::Docker => "Docker Engine",
            EngineKind::Moby => "Moby",
            EngineKind::Colima => "Colima",
            EngineKind::Remote => "Remote",
            EngineKind::Wsl => "WSL",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EngineProfile {
    pub name: String,
    pub kind: EngineKind,
    /// Explicit endpoint. When unset the usual locations for `kind` are probed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    /// For tcp:// endpoints secured with TLS: a folder holding ca.pem, cert.pem and key.pem.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cert_path: Option<String>,
}

pub(super) fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"))
}

pub(super) fn unix(path: PathBuf) -> String {
    format!("unix://{}", path.display())
}

/// On Windows engines listen on named pipes instead of sockets.
pub(super) fn pipe(name: &str) -> String {
    format!("npipe:////./pipe/{name}")
}

/// Whether a named pipe is there. Pipes are listed rather than asked for by
/// name, because looking one up opens a connection to it.
fn pipe_exists(path: &str) -> bool {
    if !cfg!(windows) {
        return false;
    }
    let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
    match std::fs::read_dir(r"\\.\pipe\") {
        Ok(pipes) => pipes
            .flatten()
            .any(|p| p.file_name().to_string_lossy().eq_ignore_ascii_case(name)),
        // The list could not be read; let the connection attempt decide.
        Err(_) => true,
    }
}

/// Whether the socket or pipe of a local endpoint is there, without
/// connecting. `None` for endpoints on the network, which cannot be told.
pub(super) fn present(endpoint: &str) -> Option<bool> {
    if let Some(path) = endpoint.strip_prefix("unix://") {
        Some(std::path::Path::new(path).exists())
    } else if let Some(distro) = crate::engine::wsl::distro(endpoint) {
        // Portreeve's own distribution leaves a disk behind; others are asked
        // when connecting.
        (distro == crate::engine::wsl::DISTRO).then(crate::engine::wsl::installed)
    } else {
        endpoint.strip_prefix("npipe://").map(pipe_exists)
    }
}

impl EngineProfile {
    /// Endpoints to try, in order.
    pub fn candidates(&self) -> Vec<String> {
        if let Some(host) = self.host.as_ref().filter(|h| !h.trim().is_empty()) {
            return vec![host.trim().to_string()];
        }
        let h = home();
        let mut out = Vec::new();
        match self.kind {
            EngineKind::Docker => {
                if let Ok(host) = std::env::var("DOCKER_HOST") {
                    if !host.is_empty() {
                        out.push(host);
                    }
                }
                if cfg!(windows) {
                    out.push(pipe("docker_engine"));
                    out.push(pipe("dockerDesktopLinuxEngine"));
                } else {
                    out.push("unix:///var/run/docker.sock".to_string());
                    out.push(unix(h.join(".docker/run/docker.sock")));
                    out.push(unix(h.join(".docker/desktop/docker.sock")));
                    out.push(unix(h.join(".orbstack/run/docker.sock")));
                }
            }
            // A remote engine is only ever its configured host.
            EngineKind::Remote => {}
            // WSL is part of Windows.
            EngineKind::Wsl if cfg!(windows) => {
                out.push(crate::engine::wsl::endpoint(crate::engine::wsl::DISTRO));
            }
            EngineKind::Wsl => {}
            // Colima does not run on Windows.
            EngineKind::Colima if cfg!(windows) => {}
            EngineKind::Colima => {
                out.push(unix(h.join(".colima/default/docker.sock")));
                // On Linux, Colima follows XDG_CONFIG_HOME when it is set.
                if let Ok(dir) = std::env::var("XDG_CONFIG_HOME") {
                    out.push(unix(PathBuf::from(dir).join("colima/default/docker.sock")));
                }
                // Other Colima profiles (`colima start <name>`).
                if let Ok(dir) = std::fs::read_dir(h.join(".colima")) {
                    let mut extra: Vec<String> = dir
                        .flatten()
                        .map(|e| e.path().join("docker.sock"))
                        .filter(|p| p.exists())
                        .map(unix)
                        .collect();
                    extra.sort();
                    out.extend(extra);
                }
            }
            // Rancher Desktop on Windows serves the same pipe as Docker Desktop.
            EngineKind::Moby if cfg!(windows) => out.push(pipe("docker_engine")),
            EngineKind::Moby => {
                out.push(unix(h.join(".rd/docker.sock")));
                if let Ok(dir) = std::env::var("XDG_RUNTIME_DIR") {
                    out.push(unix(PathBuf::from(dir).join("docker.sock")));
                }
                out.push(unix(h.join(".lima/default/sock/docker.sock")));
                out.push(unix(h.join(".lima/docker/sock/docker.sock")));
                out.push("unix:///run/docker.sock".to_string());
            }
        }
        let mut seen = HashSet::new();
        out.retain(|c| seen.insert(c.clone()));
        out
    }

    /// Whether any candidate endpoint looks present, without connecting.
    pub fn looks_available(&self) -> bool {
        self.candidates().iter().any(|c| present(c).unwrap_or(true))
    }
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn finds_named_pipes() {
        // Windows always has pipes of its own.
        let first = std::fs::read_dir(r"\\.\pipe\")
            .ok()
            .and_then(|mut pipes| pipes.next()?.ok())
            .expect("pipes can be listed");
        let name = first.file_name().to_string_lossy().into_owned();
        assert!(super::pipe_exists(&format!("//./pipe/{name}")));
        assert!(!super::pipe_exists("//./pipe/portreeve-no-such-pipe"));
    }
}
