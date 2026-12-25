//! Docker Engine on Windows without Docker Desktop.
//!
//! Portreeve keeps a small WSL distribution of its own: Alpine Linux with the
//! docker packages, in the app's data folder. The engine runs in it for as
//! long as one `wsl.exe` that started it is alive, and it is reached through
//! `wsl.exe` too, over that process's standard input and output, so nothing
//! listens on the network. Any other distribution with docker in it can be
//! used the same way, as `wsl://name`.

mod setup;

pub use setup::{commands, plan, run, stop};

use anyhow::Result;
use bollard::Docker;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

/// The distribution Portreeve creates and looks after.
pub const DISTRO: &str = "portreeve";

/// What turns WSL on, for the user to run. It asks for administrator rights.
pub const ENABLE: &str = "wsl --install --no-distribution";

/// `docker` in a distribution. Named in full: `wsl --exec` has not always
/// searched the PATH.
const DOCKER: &str = "/usr/bin/docker";

/// `wsl://name` names the engine in the distribution `name`.
pub fn endpoint(distro: &str) -> String {
    format!("wsl://{distro}")
}

/// The distribution an endpoint names, if it is one of these.
pub fn distro(endpoint: &str) -> Option<&str> {
    let name = endpoint.strip_prefix("wsl://")?.trim_matches('/');
    let plain = name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    (!name.is_empty() && plain).then_some(name)
}

/// Where WSL installs itself. Windows also carries a `wsl.exe` of its own
/// that, without WSL, only offers to install it, and waits a minute for a key.
fn exe() -> PathBuf {
    let programs = std::env::var_os("ProgramW6432").or_else(|| std::env::var_os("ProgramFiles"));
    PathBuf::from(programs.unwrap_or_default())
        .join("WSL")
        .join("wsl.exe")
}

/// Whether WSL is installed. Nothing here runs `wsl.exe` unless it is.
pub fn available() -> bool {
    cfg!(windows) && exe().exists()
}

/// Where the distribution's disk lives: `%LOCALAPPDATA%\Portreeve\engine`.
fn dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_default()
        .join("Portreeve")
        .join("engine")
}

/// Whether the distribution has been created, as far as its disk tells.
pub fn installed() -> bool {
    dir().join("ext4.vhdx").exists()
}

fn wsl<'a>(args: impl IntoIterator<Item = &'a str>) -> Command {
    let mut command = Command::new(exe());
    command
        .args(args)
        // Has newer versions print UTF-8 rather than UTF-16.
        .env("WSL_UTF8", "1")
        .stdin(Stdio::null())
        .kill_on_drop(true);
    // Without this a console window flashes up.
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    command
}

/// What `wsl.exe` printed: UTF-16 from older versions, UTF-8 from newer ones.
fn decode(bytes: &[u8]) -> String {
    let zeros = bytes.iter().skip(1).step_by(2).filter(|b| **b == 0).count();
    let wide = bytes.len() >= 2 && bytes.len() % 2 == 0 && zeros * 4 >= bytes.len();
    let text = if wide {
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    };
    text.trim_start_matches('\u{feff}').to_string()
}

/// Runs `wsl.exe` for an answer, which it has a quarter of a minute to give.
async fn ask<'a>(args: impl IntoIterator<Item = &'a str>) -> Option<std::process::Output> {
    if !available() {
        return None;
    }
    let output = wsl(args).output();
    tokio::time::timeout(Duration::from_secs(15), output)
        .await
        .ok()?
        .ok()
}

/// WSL before this could stall when a program's input was a pipe, which is
/// how the engine is reached.
const TRIED: (u32, u32, u32) = (2, 5, 1);

/// The version in what `wsl --version` prints: its first line ends in it,
/// whatever the language.
fn version(text: &str) -> Option<(u32, u32, u32)> {
    let line = text.lines().find(|l| !l.trim().is_empty())?;
    let word = line
        .split_whitespace()
        .rev()
        .find(|w| w.starts_with(|c: char| c.is_ascii_digit()))?;
    let mut parts = word.split('.').map(|p| p.parse::<u32>().ok());
    Some((parts.next()??, parts.next()??, parts.next()??))
}

/// The distributions there are, or only the running ones. Empty when the
/// question cannot be answered, which includes WSL not being installed.
async fn distros(running: bool) -> Vec<String> {
    let args: &[&str] = if running {
        &["--list", "--running", "--quiet"]
    } else {
        &["--list", "--quiet"]
    };
    match ask(args.iter().copied()).await {
        Some(out) if out.status.success() => decode(&out.stdout)
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect(),
        _ => Vec::new(),
    }
}

async fn listed(distro: &str, running: bool) -> bool {
    distros(running)
        .await
        .iter()
        .any(|name| name.eq_ignore_ascii_case(distro))
}

/// Whether the distribution is up. Asking does not start it.
pub async fn running(distro: &str) -> bool {
    listed(distro, true).await
}

/// A client for the engine in `distro`. Every connection is a `wsl.exe`.
pub fn client(distro: &str) -> Result<Docker> {
    let args = [
        "-d",
        distro,
        "--cd",
        "/",
        "--exec",
        DOCKER,
        "system",
        "dial-stdio",
    ];
    Ok(crate::engine::stdio::connect(
        crate::engine::stdio::Dial::new(exe(), args),
    )?)
}

/// `docker` inside the distribution an endpoint names, started in `dir`, a
/// folder on Windows. Paths in a Compose file then mean what they say.
pub fn docker_in(distro: &str, dir: Option<&std::path::Path>) -> Command {
    let mut command = Command::new(exe());
    command.args(["-d", distro]);
    if let Some(dir) = dir {
        command.arg("--cd").arg(dir);
    }
    command.args(["--exec", DOCKER]);
    command
}

/// A folder on Windows as the engine sees it: `C:\Users\me` is `/mnt/c/Users/me`.
pub fn linux_path(path: &str) -> Option<String> {
    let mut chars = path.chars();
    let drive = chars.next().filter(char::is_ascii_alphabetic)?;
    let rest = chars.as_str().strip_prefix(':')?;
    if !(rest.is_empty() || rest.starts_with(['\\', '/'])) {
        return None;
    }
    let rest = rest.replace('\\', "/");
    Some(format!(
        "/mnt/{}{}",
        drive.to_ascii_lowercase(),
        rest.trim_end_matches('/')
    ))
}

/// A volume as typed on Windows, `C:\data:/data:ro`, for the engine in WSL.
/// Anything else, a named volume or a Linux path, is left as it is.
pub fn bind(volume: &str) -> String {
    let volume = volume.trim();
    let bytes = volume.as_bytes();
    let windows = bytes.len() > 2
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/');
    if !windows {
        return volume.to_string();
    }
    // The source ends at the first colon after the drive's own.
    let end = volume[2..].find(':').map_or(volume.len(), |i| i + 2);
    match linux_path(&volume[..end]) {
        Some(source) => format!("{source}{}", &volume[end..]),
        None => volume.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_distributions() {
        assert_eq!(distro("wsl://portreeve"), Some("portreeve"));
        assert_eq!(distro("wsl://Ubuntu-24.04/"), Some("Ubuntu-24.04"));
        assert_eq!(distro(&endpoint(DISTRO)), Some(DISTRO));
        assert_eq!(distro("wsl://"), None);
        assert_eq!(distro("wsl://a b"), None);
        assert_eq!(distro("npipe:////./pipe/docker_engine"), None);
    }

    #[test]
    fn decodes_what_wsl_prints() {
        let wide: Vec<u8> = "Ubuntu\r\nportreeve\r\n"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(decode(&wide), "Ubuntu\r\nportreeve\r\n");
        assert_eq!(decode(b"Ubuntu\nportreeve\n"), "Ubuntu\nportreeve\n");
        assert_eq!(decode(b""), "");
        let accented: Vec<u8> = "Kjører".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(decode(&accented), "Kjører");
        assert_eq!(decode("Kjører".as_bytes()), "Kjører");
    }

    #[test]
    fn reads_the_version_of_wsl() {
        let text = "WSL version: 3.0.5.0\r\nKernel version: 6.6.87.2-1\r\n";
        assert_eq!(version(text), Some((3, 0, 5)));
        assert_eq!(version("WSL-versjon: 2.4.13.0\n"), Some((2, 4, 13)));
        assert!(version("WSL-versjon: 2.4.13.0\n").unwrap() < TRIED);
        assert_eq!(version("Invalid command line option: --version"), None);
        assert_eq!(version(""), None);
    }

    #[test]
    fn translates_paths() {
        assert_eq!(
            linux_path(r"C:\Users\me\shop").as_deref(),
            Some("/mnt/c/Users/me/shop")
        );
        assert_eq!(linux_path("d:/data/").as_deref(), Some("/mnt/d/data"));
        assert_eq!(linux_path("C:").as_deref(), Some("/mnt/c"));
        assert_eq!(linux_path("/var/lib"), None);
        assert_eq!(linux_path("data"), None);
        assert_eq!(linux_path(r"\\server\share"), None);
    }

    #[test]
    fn translates_volumes() {
        assert_eq!(
            bind(r"C:\Users\me\data:/data"),
            "/mnt/c/Users/me/data:/data"
        );
        assert_eq!(bind(r"C:\data:/data:ro"), "/mnt/c/data:/data:ro");
        assert_eq!(bind("c:/data:/data"), "/mnt/c/data:/data");
        assert_eq!(
            bind("pgdata:/var/lib/postgresql/data"),
            "pgdata:/var/lib/postgresql/data"
        );
        assert_eq!(
            bind("/srv/www:/usr/share/nginx/html:ro"),
            "/srv/www:/usr/share/nginx/html:ro"
        );
        assert_eq!(bind("/data"), "/data");
    }
}
