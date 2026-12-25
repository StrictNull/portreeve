//! Creating, starting and stopping Portreeve's own distribution.

use super::{
    DISTRO, ENABLE, TRIED, ask, available, client, decode, dir, installed, listed, running,
    version, wsl,
};
use crate::engine::install::{Plan, stream};
use anyhow::{Context as _, Result, bail};
use bollard::Docker;
use sha2::{Digest, Sha256};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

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
