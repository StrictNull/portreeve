//! Reading and writing the fields of the form: words, sizes, ports and mounts.

use anyhow::{Result, anyhow, bail};
use bollard::models::PortBinding;
use std::collections::HashMap;

/// Splits a command line the way a shell would: quotes group, backslash escapes.
pub fn split_words(line: &str) -> Result<Vec<String>> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut quote: Option<char> = None;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some('"'), '\\') => match chars.next() {
                Some(next @ ('"' | '\\' | '$' | '`')) => word.push(next),
                Some(next) => {
                    word.push('\\');
                    word.push(next);
                }
                None => word.push('\\'),
            },
            (Some(_), c) => word.push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                started = true;
            }
            (None, '\\') => {
                if let Some(next) = chars.next() {
                    word.push(next);
                    started = true;
                }
            }
            (None, c) if c.is_whitespace() => {
                if started || !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            (None, c) => word.push(c),
        }
    }
    if quote.is_some() {
        bail!("a quote is not closed in: {line}");
    }
    if started || !word.is_empty() {
        words.push(word);
    }
    Ok(words)
}

/// Quotes a word for a POSIX shell when it needs it.
pub fn quote(word: &str) -> String {
    let plain = !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:=@%+,".contains(c));
    if plain {
        word.to_string()
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}

pub(super) fn join_words(words: &[String]) -> String {
    words.iter().map(|w| quote(w)).collect::<Vec<_>>().join(" ")
}

/// `512m` → bytes. Empty means no limit.
pub(super) fn parse_memory(text: &str) -> Result<Option<i64>> {
    let t = text.trim().to_lowercase();
    if t.is_empty() {
        return Ok(None);
    }
    let t = t.strip_suffix('b').unwrap_or(&t);
    let (number, scale) = match t.chars().last() {
        Some('k') => (&t[..t.len() - 1], 1u64 << 10),
        Some('m') => (&t[..t.len() - 1], 1 << 20),
        Some('g') => (&t[..t.len() - 1], 1 << 30),
        _ => (t, 1),
    };
    let value: f64 = number
        .trim()
        .parse()
        .map_err(|_| anyhow!("memory limit {text:?} is not a size such as 512m or 2g"))?;
    if value <= 0. {
        bail!("memory limit {text:?} must be more than zero");
    }
    Ok(Some((value * scale as f64) as i64))
}

pub(super) fn format_memory(bytes: i64) -> String {
    for (scale, unit) in [(1i64 << 30, "g"), (1 << 20, "m"), (1 << 10, "k")] {
        if bytes >= scale && bytes % scale == 0 {
            return format!("{}{unit}", bytes / scale);
        }
    }
    bytes.to_string()
}

/// One published port: the key the engine files it under, and where it listens.
pub(super) fn parse_port(text: &str) -> Result<(String, PortBinding)> {
    let bad = || anyhow!("port {text:?} is not of the form 8080:80, 127.0.0.1:8080:80 or 80/udp");
    let (mapping, proto) = match text.trim().rsplit_once('/') {
        Some((m, p)) => (m, p.to_lowercase()),
        None => (text.trim(), "tcp".to_string()),
    };
    if !matches!(proto.as_str(), "tcp" | "udp" | "sctp") {
        return Err(bad());
    }
    // The address may be an IPv6 one in brackets, which has colons of its own.
    let (ip, rest) = match mapping.strip_prefix('[') {
        Some(after) => {
            let (ip, rest) = after.split_once("]:").ok_or_else(bad)?;
            (ip.to_string(), rest)
        }
        None => match mapping.matches(':').count() {
            2 => {
                let (ip, rest) = mapping.split_once(':').ok_or_else(bad)?;
                (ip.to_string(), rest)
            }
            0 | 1 => (String::new(), mapping),
            _ => return Err(bad()),
        },
    };
    let (host, container) = match rest.split_once(':') {
        Some((h, c)) => (h, c),
        None => ("", rest),
    };
    let valid = |p: &str| {
        let (from, to) = p.split_once('-').unwrap_or((p, p));
        from.parse::<u16>().is_ok() && to.parse::<u16>().is_ok()
    };
    if !valid(container) || !(host.is_empty() || valid(host)) {
        return Err(bad());
    }
    Ok((
        format!("{container}/{proto}"),
        PortBinding {
            host_ip: Some(ip),
            host_port: Some(host.to_string()),
        },
    ))
}

pub(super) fn format_port(key: &str, binding: &PortBinding) -> String {
    let (container, proto) = key.split_once('/').unwrap_or((key, "tcp"));
    let ip = binding.host_ip.as_deref().unwrap_or("");
    let host = binding.host_port.as_deref().unwrap_or("");
    let mut out = String::new();
    if !ip.is_empty() && ip != "0.0.0.0" && ip != "::" {
        if ip.contains(':') {
            out.push_str(&format!("[{ip}]:"));
        } else {
            out.push_str(&format!("{ip}:"));
        }
    }
    if !host.is_empty() || !out.is_empty() {
        out.push_str(&format!("{host}:"));
    }
    out.push_str(container);
    if proto != "tcp" {
        out.push_str(&format!("/{proto}"));
    }
    out
}

pub(super) fn pairs(lines: &[String], what: &str) -> Result<HashMap<String, String>> {
    let mut out = HashMap::new();
    for line in lines.iter().map(|l| l.trim()).filter(|l| !l.is_empty()) {
        let (key, value) = line.split_once('=').unwrap_or((line, ""));
        if key.trim().is_empty() {
            bail!("{what} {line:?} has no name before the =");
        }
        out.insert(key.trim().to_string(), value.to_string());
    }
    Ok(out)
}

pub(super) fn filled(lines: &[String]) -> Vec<String> {
    lines
        .iter()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

pub(super) fn text(value: &str) -> Option<String> {
    Some(value.trim().to_string()).filter(|v| !v.is_empty())
}

/// How a mount is written in the volumes list.
pub(super) fn mount_line(mount: &bollard::models::Mount) -> Option<String> {
    let target = mount.target.as_deref()?;
    let source = mount.source.as_deref().unwrap_or("");
    let mut line = if source.is_empty() {
        target.to_string()
    } else {
        format!("{source}:{target}")
    };
    if mount.read_only == Some(true) {
        line.push_str(":ro");
    }
    Some(line)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::spec::tests::lines;

    #[test]
    fn splits_and_quotes_words() {
        assert_eq!(
            split_words(r#"sh -c "echo 'hi there' && sleep 1" plain\ word ''"#).unwrap(),
            lines(&["sh", "-c", "echo 'hi there' && sleep 1", "plain word", ""])
        );
        assert!(split_words("sh -c 'unterminated").is_err());
        assert_eq!(quote("nginx:alpine"), "nginx:alpine");
        assert_eq!(quote("it's here"), r#"'it'\''s here'"#);
        let words = lines(&["sh", "-c", "echo $HOME; ls -la", ""]);
        assert_eq!(split_words(&join_words(&words)).unwrap(), words);
    }

    #[test]
    fn reads_ports() {
        let (key, b) = parse_port("8080:80").unwrap();
        assert_eq!(
            (key.as_str(), b.host_port.as_deref(), b.host_ip.as_deref()),
            ("80/tcp", Some("8080"), Some(""))
        );
        let (key, b) = parse_port("127.0.0.1:5353:53/udp").unwrap();
        assert_eq!(key, "53/udp");
        assert_eq!(format_port(&key, &b), "127.0.0.1:5353:53/udp");
        let (key, b) = parse_port("[::1]:8080:80").unwrap();
        assert_eq!(format_port(&key, &b), "[::1]:8080:80");
        let (key, b) = parse_port("80").unwrap();
        assert_eq!(format_port(&key, &b), "80");
        for bad in ["", "abc", "80:80:80:80", "8080:80/icmp", "99999:80"] {
            assert!(parse_port(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn reads_sizes() {
        assert_eq!(parse_memory("512m").unwrap(), Some(512 << 20));
        assert_eq!(parse_memory("1.5g").unwrap(), Some(3 << 29));
        assert_eq!(parse_memory(" 2GB ").unwrap(), Some(2 << 30));
        assert_eq!(parse_memory("").unwrap(), None);
        assert!(parse_memory("lots").is_err());
        assert_eq!(format_memory(512 << 20), "512m");
        assert_eq!(format_memory(3 << 30), "3g");
    }
}
