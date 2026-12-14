//! Docker Engine on Windows without Docker Desktop.
//!
//! Portreeve keeps a small WSL distribution of its own: Alpine Linux with the
//! docker packages, in the app's data folder. The engine runs in it for as
//! long as one `wsl.exe` that started it is alive, and it is reached through
//! `wsl.exe` too, over that process's standard input and output, so nothing
//! listens on the network. Any other distribution with docker in it can be
//! used the same way, as `wsl://name`.

use crate::install::{Plan, stream};
use anyhow::{Context as _, Result, bail};
use bollard::Docker;
use sha2::{Digest, Sha256};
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

/// The Alpine Linux release the distribution starts from. Its packages are
/// brought up to date when the engine is installed.
const ALPINE: &str = "3.25.0";
const ROOTFS_X86_64: &str = "2ca566adec81d9e0002c2a50366c3a139236bfc9b5763165fd02809613bab568";
const ROOTFS_AARCH64: &str = "d5b86450b26f7c28fd3a9384615e5b7054d1fb16addcabd8444478598dfb7672";

/// What runs the engine inside the distribution.
const ENGINE: &str = "/usr/local/bin/portreeve-engine";

/// Run as root in the new distribution, once.
const SETUP: &str = r#"set -eu
cat > /etc/wsl.conf <<'CONF'
# Written by Portreeve.
[user]
default = root

[interop]
appendWindowsPath = false
CONF
grep -q '/community$' /etc/apk/repositories || sed -n 's#/main$#/community#p' /etc/apk/repositories >> /etc/apk/repositories
echo "Installing Docker Engine…"
apk upgrade --no-cache
apk add --no-cache docker docker-cli-compose
docker --version
"#;

/// Run as root before every start, so that what runs the engine is this
/// version's.
const PREPARE: &str = r#"set -eu
mkdir -p /usr/local/bin
cat > /usr/local/bin/portreeve-engine <<'RUN'
#!/bin/sh
# Written by Portreeve at every start. The engine, and the distribution, run
# for as long as this does.
pgrep -x dockerd >/dev/null 2>&1 && exit 0
rm -f /var/run/docker.pid
ulimit -n 1048576 2>/dev/null || true
mv -f /var/log/dockerd.log /var/log/dockerd.log.1 2>/dev/null
exec dockerd >/var/log/dockerd.log 2>&1
RUN
chmod +x /usr/local/bin/portreeve-engine
"#;

/// Run as root to stop the engine: containers get the chance to exit cleanly.
const STOP: &str = r#"pkill -TERM -x dockerd 2>/dev/null || exit 0
i=0
while pgrep -x dockerd >/dev/null 2>&1 && [ "$i" -lt 40 ]; do
  sleep 1
  i=$((i + 1))
done
"#;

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

/// Alpine's name for this machine's CPU.
fn arch() -> &'static str {
    // A build for Intel also runs on Windows on ARM, where WSL is ARM.
    let arm = cfg!(target_arch = "aarch64")
        || std::env::var("PROCESSOR_IDENTIFIER").is_ok_and(|id| id.starts_with("ARM"));
    if arm { "aarch64" } else { "x86_64" }
}

fn rootfs() -> (String, &'static str) {
    let arch = arch();
    let series = ALPINE.rsplit_once('.').map_or(ALPINE, |(series, _)| series);
    let url = format!(
        "https://dl-cdn.alpinelinux.org/alpine/v{series}/releases/{arch}/alpine-minirootfs-{ALPINE}-{arch}.tar.gz"
    );
    let sum = if arch == "aarch64" {
        ROOTFS_AARCH64
    } else {
        ROOTFS_X86_64
    };
    (url, sum)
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
    Ok(crate::stdio::connect(crate::stdio::Dial::new(exe(), args))?)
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

pub fn plan() -> Plan {
    if !available() {
        Plan::NeedsWsl
    } else if installed() {
        Plan::WslStart
    } else {
        Plan::WslSetup
    }
}

/// The steps `run` takes, for showing to the user beforehand.
pub fn commands(plan: Plan) -> Vec<String> {
    let start = format!("wsl -d {DISTRO} -u root --exec {ENGINE}");
    match plan {
        Plan::WslSetup => vec![
            format!("download Alpine Linux {ALPINE}"),
            format!("wsl --import {DISTRO}"),
            "apk add docker docker-cli-compose".to_string(),
            start,
        ],
        Plan::WslStart => vec![start],
        _ => Vec::new(),
    }
}

async fn send(out: &async_channel::Sender<String>, line: impl Into<String>) {
    let _ = out.send(line.into()).await;
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Runs a script as root in the distribution, handing it over on standard
/// input so that nothing in it has to survive a command line.
async fn script(text: &str, shown: &str, out: &async_channel::Sender<String>) -> Result<()> {
    let args = ["-d", DISTRO, "-u", "root", "--cd", "/", "--exec", "/bin/sh"];
    let mut command = wsl(args);
    command.arg("-s");
    stream(command, Some(text.to_string()), shown, out).await
}

/// Hands WSL back a disk it no longer lists, rather than lose what is on it.
async fn reattach(out: &async_channel::Sender<String>) -> Result<()> {
    let disk = dir().join("ext4.vhdx").to_string_lossy().into_owned();
    let command = wsl(["--import-in-place", DISTRO, &disk]);
    let shown = format!("wsl --import-in-place {DISTRO}");
    stream(command, None, &shown, out).await
}

/// Creates the distribution and installs Docker Engine in it.
async fn create(out: &async_channel::Sender<String>) -> Result<()> {
    let dir = dir();
    tokio::fs::create_dir_all(&dir)
        .await
        .with_context(|| format!("creating {}", dir.display()))?;
    let (url, sum) = rootfs();
    let archive = dir.join("alpine.tar.gz");
    let mut curl = Command::new("curl.exe");
    curl.args(["-fsSL", "--retry", "2", "-o"])
        .arg(&archive)
        .arg(&url);
    stream(
        curl,
        None,
        &format!("download Alpine Linux {ALPINE} from dl-cdn.alpinelinux.org"),
        out,
    )
    .await?;
    let bytes = tokio::fs::read(&archive).await?;
    let found = hex(&Sha256::digest(&bytes));
    if found != sum {
        let _ = tokio::fs::remove_file(&archive).await;
        bail!("the download does not match Alpine's checksum (got {found})");
    }
    send(out, "Checksum matches.").await;
    let (target, file) = (
        dir.to_string_lossy().into_owned(),
        archive.to_string_lossy().into_owned(),
    );
    let import = wsl(["--import", DISTRO, &target, &file, "--version", "2"]);
    let imported = stream(import, None, &format!("wsl --import {DISTRO}"), out).await;
    let _ = tokio::fs::remove_file(&archive).await;
    imported.context(
        "WSL could not create the distribution (`wsl --status` says if virtualization is off)",
    )?;
    if let Err(err) = script(SETUP, "apk add docker docker-cli-compose", out).await {
        // Half a distribution would look installed next time.
        let _ = ask(["--unregister", DISTRO]).await;
        return Err(err);
    }
    // Its settings take effect the next time it starts.
    let _ = ask(["--terminate", DISTRO]).await;
    Ok(())
}

async fn answers(docker: &Docker) -> bool {
    matches!(
        tokio::time::timeout(Duration::from_secs(10), docker.ping()).await,
        Ok(Ok(_))
    )
}

/// Starts the engine and waits until it answers.
async fn start(out: &async_channel::Sender<String>) -> Result<()> {
    let docker = client(DISTRO)?;
    if running(DISTRO).await && answers(&docker).await {
        send(out, "Docker Engine is already running.").await;
        return Ok(());
    }
    script(PREPARE, &format!("write {ENGINE}"), out).await?;
    send(out, format!("$ wsl -d {DISTRO} -u root --exec {ENGINE}")).await;
    // Left running on purpose: the engine outlives this window, as Colima does.
    let args = ["-d", DISTRO, "-u", "root", "--cd", "/", "--exec", "/bin/sh"];
    let mut engine = wsl(args);
    engine.arg(ENGINE);
    engine
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(false);
    drop(engine.spawn().context("starting wsl.exe")?);
    send(out, "Waiting for Docker Engine…").await;
    for _ in 0..60 {
        tokio::time::sleep(Duration::from_secs(1)).await;
        if answers(&docker).await {
            send(out, "Docker Engine is running.").await;
            return Ok(());
        }
    }
    // Say why, as far as the engine did.
    let tail = ["/usr/bin/tail", "-n", "15", "/var/log/dockerd.log"];
    let args = ["-d", DISTRO, "-u", "root", "--cd", "/", "--exec"];
    if let Some(log) = ask(args.into_iter().chain(tail)).await {
        for line in decode(&log.stdout).lines() {
            send(out, format!("! {line}")).await;
        }
    }
    bail!("Docker Engine did not start in the {DISTRO} distribution")
}

/// Creates the distribution if it is not there, then starts the engine.
pub async fn run(out: &async_channel::Sender<String>) -> Result<()> {
    if !available() {
        bail!("Windows Subsystem for Linux is not installed: `{ENABLE}`");
    }
    // Which WSL this is says a lot when something goes wrong.
    if let Some(found) = ask(["--version"]).await {
        let text = decode(&found.stdout);
        if let Some(line) = text.lines().find(|l| !l.trim().is_empty()) {
            send(out, line.trim()).await;
        }
        if version(&text).is_some_and(|v| v < TRIED) {
            send(
                out,
                "! This WSL is old enough to have trouble carrying the connection; `wsl --update` brings a newer one.",
            )
            .await;
        }
    }
    if !installed() {
        create(out).await?;
    } else if !listed(DISTRO, false).await {
        // If WSL knows it after all, this fails and starting goes ahead.
        let _ = reattach(out).await;
    }
    start(out).await
}

/// Stops the engine and the distribution. Containers are stopped, not removed.
pub async fn stop() -> Result<()> {
    if !running(DISTRO).await {
        return Ok(());
    }
    let (tx, _rx) = async_channel::unbounded();
    let _ = script(STOP, "stop dockerd", &tx).await;
    match ask(["--terminate", DISTRO]).await {
        Some(out) if out.status.success() => Ok(()),
        Some(out) => bail!("wsl --terminate failed: {}", decode(&out.stdout).trim()),
        None => bail!("wsl --terminate did not answer"),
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

    #[test]
    fn setup_is_valid_shell() {
        for script in [SETUP, PREPARE, STOP] {
            assert!(!script.contains('\r'));
            if cfg!(unix) {
                let ok = std::process::Command::new("/bin/sh")
                    .args(["-n", "-c", script])
                    .status()
                    .is_ok_and(|s| s.success());
                assert!(ok, "script does not parse:\n{script}");
            }
        }
    }

    #[test]
    fn knows_where_alpine_is() {
        let (url, sum) = rootfs();
        assert!(url.starts_with("https://dl-cdn.alpinelinux.org/alpine/v"));
        assert!(url.ends_with(&format!("alpine-minirootfs-{ALPINE}-{}.tar.gz", arch())));
        for sum in [sum, ROOTFS_X86_64, ROOTFS_AARCH64] {
            assert_eq!(sum.len(), 64);
            assert!(
                sum.chars()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
            );
        }
    }
}
