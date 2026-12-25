//! Looking for a newer release of Portreeve.

use anyhow::{Context as _, Result, bail};

/// The page that sends a browser on to the latest release. Asked for instead
/// of GitHub's API, which answers a whole network only sixty times an hour.
const LATEST: &str = "https://github.com/StrictNull/Portreeve/releases/latest";
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    /// Without the leading `v`.
    pub version: String,
    /// The page with its notes and downloads.
    pub url: String,
}

fn numbers(version: &str) -> Vec<u64> {
    version
        .trim()
        .trim_start_matches('v')
        .split(['.', '-', '+'])
        .map_while(|part| part.parse().ok())
        .collect()
}

/// Whether a version is a pre-release, like 0.4.0-rc.1.
fn early(version: &str) -> bool {
    version.contains('-')
}

/// Whether `latest` is a later version than `current`. A pre-release comes
/// before the release it leads up to.
pub fn newer(current: &str, latest: &str) -> bool {
    let (mut a, mut b) = (numbers(current), numbers(latest));
    let len = a.len().max(b.len());
    a.resize(len, 0);
    b.resize(len, 0);
    !b.is_empty() && (b > a || (b == a && early(current) && !early(latest)))
}

/// Reads where GitHub sent us: the address of the latest release, which ends
/// in its tag. A repository that has moved sends us to its new address first.
fn parse(headers: &str) -> Result<Release> {
    let url = headers
        .lines()
        .filter_map(|line| line.split_once(':'))
        .filter(|(name, _)| name.trim().eq_ignore_ascii_case("location"))
        .map(|(_, value)| value.trim())
        .last();
    let tag = url.and_then(|url| url.split_once("/releases/tag/"));
    match (url, tag) {
        (Some(url), Some((_, tag))) if !tag.is_empty() => Ok(Release {
            version: tag.trim_start_matches('v').to_string(),
            url: url.to_string(),
        }),
        _ => bail!("GitHub named no release"),
    }
}

/// Asks GitHub for the latest release. Nothing about this machine is sent.
/// Uses the system's `curl`, which macOS, Windows and nearly every Linux have.
pub async fn latest() -> Result<Release> {
    let mut command = tokio::process::Command::new("curl");
    command
        // Only the headers: the answer is in where they point.
        .args(["-fsSL", "-I", "--max-time", "15", "-A", "portreeve", LATEST])
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    // Without this a console window flashes up on Windows.
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    let out = command.output().await.context("running curl")?;
    if !out.status.success() {
        bail!(
            "GitHub could not be reached: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    parse(&String::from_utf8_lossy(&out.stdout))
}

/// The newer release, if there is one.
pub async fn check() -> Result<Option<Release>> {
    let release = latest().await?;
    Ok(newer(CURRENT, &release.version).then_some(release))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(newer("0.2.0", "0.3.0"));
        assert!(newer("0.2.0", "v0.2.1"));
        assert!(newer("0.9.0", "0.10.0"));
        assert!(newer("0.2", "0.2.1"));
        assert!(!newer("0.3.0", "0.3.0"));
        assert!(!newer("0.3.0", "0.2.9"));
        assert!(!newer("1.0.0", "nonsense"));
        assert!(newer("0.4.0-rc.1", "0.4.0"));
        assert!(newer("0.4.0-rc.1", "0.4.1"));
        assert!(!newer("0.4.0-rc.1", "0.3.0"));
        assert!(!newer("0.4.0", "0.4.0-rc.2"));
        assert!(!newer("0.4.0-rc.1", "0.4.0-rc.1"));
    }

    #[test]
    fn reads_a_release() {
        let headers = "HTTP/2 302 \r\nserver: github.com\r\nLocation: https://github.com/StrictNull/Portreeve/releases/tag/v0.3.0\r\ncontent-length: 0\r\n\r\n";
        assert_eq!(
            parse(headers).unwrap(),
            Release {
                version: "0.3.0".into(),
                url: "https://github.com/StrictNull/Portreeve/releases/tag/v0.3.0".into()
            }
        );
        // A repository that has moved.
        let moved = format!(
            "HTTP/2 301 \r\nlocation: https://github.com/StrictNull/Portreeve/releases/latest\r\n\r\n{headers}\r\nHTTP/2 200 \r\nserver: github.com\r\n\r\n"
        );
        assert_eq!(parse(&moved).unwrap(), parse(headers).unwrap());
        // A repository without releases is sent to the empty list.
        let none =
            "HTTP/2 302 \r\nlocation: https://github.com/StrictNull/Portreeve/releases\r\n\r\n";
        assert!(parse(none).is_err());
        assert!(parse("HTTP/2 200 \r\n\r\n").is_err());
    }

    /// Asks GitHub itself: `cargo test update -- --ignored`.
    #[tokio::test]
    #[ignore]
    async fn finds_the_latest_release() {
        let release = latest().await.unwrap();
        assert!(!numbers(&release.version).is_empty(), "{release:?}");
        assert!(release.url.ends_with(&release.version));
    }
}
