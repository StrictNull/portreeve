//! Setting up an engine of Portreeve's own on this computer.
//!
//! macOS and Linux get Colima, which runs Docker Engine inside a small Linux VM.
//! macOS: installed through Homebrew.
//! Linux: through Homebrew when present; otherwise the official release
//! binaries of Colima and Lima are placed in `~/.local`, with no root needed.
//! QEMU, which Colima needs on Linux, must come from the distribution.
//! Windows: Colima does not run there; the engine lives in a WSL distribution
//! instead, which `crate::engine::wsl` creates and starts.

use crate::engine::EngineKind;
use anyhow::{Result, bail};
use std::path::PathBuf;
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

const LINUX: bool = cfg!(target_os = "linux");

/// The kind of engine that can be set up here.
pub const KIND: EngineKind = if cfg!(windows) {
    EngineKind::Wsl
} else {
    EngineKind::Colima
};

fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_default()
}

/// Where tools may live. Apps started from a launcher get a bare PATH.
fn bin_dirs() -> Vec<PathBuf> {
    let h = home();
    let mut dirs: Vec<PathBuf> = vec![
        "/opt/homebrew/bin".into(),
        "/usr/local/bin".into(),
        "/home/linuxbrew/.linuxbrew/bin".into(),
        h.join(".linuxbrew/bin"),
        h.join(".local/bin"),
        h.join(".rd/bin"),
        h.join(".docker/bin"),
        "/usr/bin".into(),
        "/bin".into(),
        "/usr/sbin".into(),
        "/sbin".into(),
    ];
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            if !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
    }
    dirs
}

pub(crate) fn find(name: &str) -> Option<PathBuf> {
    bin_dirs()
        .into_iter()
        .map(|d| d.join(name))
        .find(|p| p.exists())
}

pub(crate) fn path_env() -> String {
    std::env::join_paths(bin_dirs())
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Colima's and Lima's names for this machine's CPU.
fn arch() -> &'static str {
    match std::env::consts::ARCH {
        "aarch64" => "aarch64",
        _ => "x86_64",
    }
}

fn qemu() -> String {
    format!("qemu-system-{}", arch())
}

/// The command that installs QEMU on this distribution, for the user to run.
fn qemu_hint() -> String {
    let package = if find("apt-get").is_some() {
        "sudo apt install qemu-system"
    } else if find("dnf").is_some() {
        "sudo dnf install qemu-system-x86 qemu-system-aarch64 qemu-img"
    } else if find("pacman").is_some() {
        "sudo pacman -S qemu-full"
    } else if find("zypper").is_some() {
        "sudo zypper install qemu"
    } else {
        "install QEMU with your package manager"
    };
    package.to_string()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plan {
    /// Install Colima with Homebrew, then start it.
    Install,
    /// Linux without Homebrew: download the release binaries into ~/.local, then start.
    InstallBinaries,
    /// Colima is installed; it only needs starting.
    Start,
    /// macOS without Homebrew: nothing can be installed automatically.
    NeedsHomebrew,
    /// Linux without QEMU: the user has to install it first (needs root).
    NeedsQemu,
    /// Windows: create the WSL distribution with Docker Engine, then start it.
    WslSetup,
    /// Windows: the distribution is there; its engine only needs starting.
    WslStart,
    /// Windows without WSL: the user has to turn it on first (needs administrator rights).
    NeedsWsl,
}

pub fn plan() -> Plan {
    if cfg!(windows) {
        crate::engine::wsl::plan()
    } else if find("colima").is_some() {
        Plan::Start
    } else if find("brew").is_some() {
        Plan::Install
    } else if !LINUX {
        Plan::NeedsHomebrew
    } else if find(&qemu()).is_none() {
        Plan::NeedsQemu
    } else {
        Plan::InstallBinaries
    }
}

/// What the user has to do themselves before `plan` can proceed, if anything.
pub fn blocker(plan: Plan) -> Option<String> {
    match plan {
        Plan::NeedsHomebrew => {
            Some("Homebrew is required — install it from https://brew.sh".into())
        }
        Plan::NeedsQemu => Some(format!(
            "Colima needs QEMU, which requires administrator rights to install. Run: {}",
            qemu_hint()
        )),
        Plan::NeedsWsl => Some(format!(
            "Windows Subsystem for Linux is needed first. In a terminal, run: {} — it asks for administrator rights, and Windows may need a restart. If WSL is there but old, `wsl --update` is what it needs.",
            crate::engine::wsl::ENABLE
        )),
        _ => None,
    }
}

const COLIMA_START: &[&str] = &["start", "--activate=false"];

/// Shell script that fetches Colima and Lima into ~/.local without root.
fn binaries_script() -> String {
    let arch = arch();
    format!(
        r#"set -eu
mkdir -p "$HOME/.local/bin"
echo "Downloading Colima…"
curl -fsSL -o "$HOME/.local/bin/colima" "https://github.com/abiosoft/colima/releases/latest/download/colima-Linux-{arch}"
chmod +x "$HOME/.local/bin/colima"
if ! command -v limactl >/dev/null 2>&1; then
  echo "Looking up the latest Lima release…"
  version=$(curl -fsSI https://github.com/lima-vm/lima/releases/latest | tr -d '\r' | sed -n 's#^[Ll]ocation: .*/releases/tag/v##p' | head -n 1)
  [ -n "$version" ] || {{ echo "could not determine the latest Lima version" >&2; exit 1; }}
  echo "Downloading Lima $version…"
  curl -fsSL "https://github.com/lima-vm/lima/releases/download/v$version/lima-$version-Linux-{arch}.tar.gz" | tar -xz -C "$HOME/.local"
fi
echo "Installed into $HOME/.local/bin"
"#
    )
}

/// The commands `run` will execute, for showing to the user beforehand.
pub fn commands(plan: Plan) -> Vec<String> {
    let start = format!("colima {}", COLIMA_START.join(" "));
    match plan {
        Plan::Install => vec![
            if find("docker").is_some() {
                "brew install colima".to_string()
            } else {
                "brew install colima docker".to_string()
            },
            start,
        ],
        Plan::InstallBinaries => vec![
            "download colima and lima from their GitHub releases into ~/.local".to_string(),
            start,
        ],
        Plan::Start => vec![start],
        Plan::WslSetup | Plan::WslStart => crate::engine::wsl::commands(plan),
        Plan::NeedsHomebrew | Plan::NeedsQemu | Plan::NeedsWsl => Vec::new(),
    }
}

async fn step(
    program: PathBuf,
    args: &[&str],
    shown: &str,
    out: &async_channel::Sender<String>,
) -> Result<()> {
    let mut command = Command::new(&program);
    command
        .args(args)
        .env("PATH", path_env())
        .env("NONINTERACTIVE", "1")
        .env("HOMEBREW_NO_ENV_HINTS", "1");
    stream(command, None, shown, out).await
}

/// One line of what a command printed. `wsl.exe` writes its own messages as
/// UTF-16 on older versions; dropping the zero bytes keeps those readable.
fn printed(bytes: &[u8]) -> String {
    let bytes: Vec<u8> = bytes.iter().copied().filter(|b| *b != 0).collect();
    crate::util::clean_line(String::from_utf8_lossy(&bytes).trim_end_matches(['\r', '\n']))
}

/// Runs `command`, sending what it prints to `out` line by line. `input`, if
/// given, is what it reads on its standard input.
pub(crate) async fn stream(
    mut command: Command,
    input: Option<String>,
    shown: &str,
    out: &async_channel::Sender<String>,
) -> Result<()> {
    let _ = out.send(format!("$ {shown}")).await;
    command
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    // Without this a console window flashes up on Windows.
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    let mut child = command.spawn()?;
    let stdin = child.stdin.take();
    let feed = async move {
        if let (Some(mut stdin), Some(input)) = (stdin, input) {
            let _ = stdin.write_all(input.as_bytes()).await;
            let _ = stdin.shutdown().await;
        }
    };
    let pump = |reader: Option<Box<dyn tokio::io::AsyncRead + Unpin + Send>>| {
        let out = out.clone();
        async move {
            let Some(reader) = reader else { return };
            let mut reader = BufReader::new(reader);
            let mut line = Vec::new();
            while let Ok(n) = reader.read_until(b'\n', &mut line).await {
                if n == 0 {
                    break;
                }
                let text = printed(&line);
                if !text.trim().is_empty() {
                    let _ = out.send(text).await;
                }
                line.clear();
            }
        }
    };
    let stdout = child.stdout.take().map(|r| Box::new(r) as Box<_>);
    let stderr = child.stderr.take().map(|r| Box::new(r) as Box<_>);
    let (_, _, _, status) = tokio::join!(feed, pump(stdout), pump(stderr), child.wait());
    let status = status?;
    if !status.success() {
        bail!("`{shown}` failed ({status})");
    }
    Ok(())
}

/// Installs (if needed) and starts the engine, streaming output to `out`.
pub async fn run(plan: Plan, out: async_channel::Sender<String>) -> Result<()> {
    if let Some(reason) = blocker(plan) {
        bail!(reason);
    }
    if matches!(plan, Plan::WslSetup | Plan::WslStart) {
        return crate::engine::wsl::run(&out).await;
    }
    match plan {
        Plan::Install => {
            let Some(brew) = find("brew") else {
                bail!("Homebrew not found");
            };
            let mut args = vec!["install", "colima"];
            if find("docker").is_none() {
                args.push("docker");
            }
            let shown = format!("brew {}", args.join(" "));
            step(brew, &args, &shown, &out).await?;
        }
        Plan::InstallBinaries => {
            for tool in ["curl", "tar"] {
                if find(tool).is_none() {
                    bail!("`{tool}` is needed to download Colima");
                }
            }
            let script = binaries_script();
            step(
                "/bin/sh".into(),
                &["-c", &script],
                "download colima and lima into ~/.local",
                &out,
            )
            .await?;
        }
        _ => {}
    }
    let Some(colima) = find("colima") else {
        bail!("colima was not found after installing");
    };
    // --activate=false leaves the user's current `docker` CLI context alone.
    let shown = format!("colima {}", COLIMA_START.join(" "));
    step(colima, COLIMA_START, &shown, &out).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn binaries_script_is_valid_shell() {
        let script = binaries_script();
        let ok = std::process::Command::new("/bin/sh")
            .args(["-n", "-c", &script])
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        assert!(ok, "script does not parse:\n{script}");
        assert!(script.contains(&format!("colima-Linux-{}", arch())));
    }

    #[test]
    fn reads_what_commands_print() {
        assert_eq!(printed(b"Installing docker\r\n"), "Installing docker");
        // UTF-16, as older versions of wsl.exe write.
        let wide: Vec<u8> = "Import in progress\r\n"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(printed(&wide), "Import in progress");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn streams_a_command_and_feeds_it() {
        let (tx, rx) = async_channel::unbounded();
        let mut command = Command::new("/bin/sh");
        command.arg("-s");
        let script = "echo one\necho two >&2\n".to_string();
        stream(command, Some(script), "a script", &tx)
            .await
            .unwrap();
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "exit 3"]);
        assert!(stream(command, None, "failing", &tx).await.is_err());
        drop(tx);
        let mut lines = Vec::new();
        while let Ok(line) = rx.recv().await {
            lines.push(line);
        }
        lines.sort();
        assert_eq!(lines, ["$ a script", "$ failing", "one", "two"]);
    }
}
