//! What the run and edit forms collect about a container, how that becomes a
//! create request, and replacing a container with an edited or updated copy.

mod run;
mod text;

pub use run::{load, recreate, run};
pub use text::{quote, split_words};

use self::text::{
    filled, format_memory, format_port, join_words, mount_line, pairs, parse_memory, parse_port,
    text,
};
use anyhow::{Result, anyhow, bail};
use bollard::models::{
    ContainerCreateBody, EndpointSettings, HostConfig, NetworkingConfig, PortBinding,
    RestartPolicy, RestartPolicyNameEnum,
};
use std::collections::HashMap;

/// A container as the forms see it. Lists hold one entry per row, written the
/// way the `docker` command takes them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spec {
    pub image: String,
    pub name: String,
    /// `8080:80`, `127.0.0.1:8080:80`, `53:53/udp`, or `80` for any free port.
    pub ports: Vec<String>,
    /// `KEY=value`.
    pub env: Vec<String>,
    /// `volume:/path`, `/host/path:/path:ro`, or `/path` for an anonymous volume.
    pub volumes: Vec<String>,
    /// no, always, unless-stopped or on-failure.
    pub restart: String,
    pub command: String,
    pub entrypoint: String,
    pub workdir: String,
    pub user: String,
    pub hostname: String,
    pub network: String,
    /// `key=value`.
    pub labels: Vec<String>,
    /// `512m`, `2g`, or a number of bytes.
    pub memory: String,
    /// `1.5` for one and a half cores.
    pub cpus: String,
    /// `host:ip`.
    pub extra_hosts: Vec<String>,
    pub privileged: bool,
    pub read_only: bool,
    pub auto_remove: bool,
    /// Keep standard input open with a terminal attached (`-it`).
    pub interactive: bool,
    pub init: bool,
}

impl Spec {
    /// Reads a create request back into form fields.
    pub fn from_body(name: &str, body: &ContainerCreateBody) -> Self {
        let host = body.host_config.clone().unwrap_or_default();
        let mut ports: Vec<String> = host
            .port_bindings
            .iter()
            .flatten()
            .flat_map(|(key, bindings)| {
                bindings
                    .iter()
                    .flatten()
                    .map(move |b| format_port(key, b))
                    .collect::<Vec<_>>()
            })
            .collect();
        ports.sort();
        let mut volumes: Vec<String> = host.binds.clone().unwrap_or_default();
        volumes.extend(host.mounts.iter().flatten().filter_map(mount_line));
        volumes.extend(body.volumes.iter().flatten().cloned());
        let mut labels: Vec<String> = body
            .labels
            .iter()
            .flatten()
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        labels.sort();
        let network = host
            .network_mode
            .clone()
            .filter(|n| n != "default" && n != "bridge")
            .unwrap_or_default();
        Spec {
            image: body.image.clone().unwrap_or_default(),
            name: name.trim_start_matches('/').to_string(),
            ports,
            env: body.env.clone().unwrap_or_default(),
            volumes,
            restart: host
                .restart_policy
                .and_then(|r| r.name)
                .map(|n| n.to_string())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| "no".into()),
            command: body.cmd.as_deref().map(join_words).unwrap_or_default(),
            entrypoint: body
                .entrypoint
                .as_deref()
                .map(join_words)
                .unwrap_or_default(),
            workdir: body.working_dir.clone().unwrap_or_default(),
            user: body.user.clone().unwrap_or_default(),
            hostname: body.hostname.clone().unwrap_or_default(),
            network,
            labels,
            memory: host
                .memory
                .filter(|m| *m > 0)
                .map(format_memory)
                .unwrap_or_default(),
            cpus: host
                .nano_cpus
                .filter(|n| *n > 0)
                .map(|n| format!("{}", n as f64 / 1e9))
                .unwrap_or_default(),
            extra_hosts: host.extra_hosts.clone().unwrap_or_default(),
            privileged: host.privileged == Some(true),
            read_only: host.readonly_rootfs == Some(true),
            auto_remove: host.auto_remove == Some(true),
            interactive: body.tty == Some(true) && body.open_stdin == Some(true),
            init: host.init == Some(true),
        }
    }

    /// Writes the form fields into a create request, leaving alone everything
    /// the form does not cover.
    pub fn apply(&self, body: &mut ContainerCreateBody) -> Result<()> {
        let image = self.image.trim();
        if image.is_empty() {
            bail!("an image is needed, such as nginx:alpine");
        }
        body.image = Some(image.to_string());

        let mut host: HostConfig = body.host_config.take().unwrap_or_default();

        let mut bindings: HashMap<String, Option<Vec<PortBinding>>> = HashMap::new();
        for port in filled(&self.ports) {
            let (key, binding) = parse_port(&port)?;
            bindings
                .entry(key)
                .or_insert_with(|| Some(Vec::new()))
                .get_or_insert_with(Vec::new)
                .push(binding);
        }
        let mut exposed = body.exposed_ports.take().unwrap_or_default();
        for key in bindings.keys() {
            if !exposed.contains(key) {
                exposed.push(key.clone());
            }
        }
        body.exposed_ports = Some(exposed).filter(|e| !e.is_empty());
        host.port_bindings = Some(bindings).filter(|b| !b.is_empty());

        pairs(&self.env, "variable")?;
        body.env = Some(filled(&self.env)).filter(|e| !e.is_empty());

        // Mounts that are still listed stay as they are, with their options;
        // everything else is taken as written.
        let mut wanted = filled(&self.volumes);
        let kept: Vec<_> = host
            .mounts
            .take()
            .unwrap_or_default()
            .into_iter()
            .filter(|m| {
                let line = mount_line(m);
                match wanted.iter().position(|w| Some(w) == line.as_ref()) {
                    Some(at) => {
                        wanted.remove(at);
                        true
                    }
                    None => false,
                }
            })
            .collect();
        host.mounts = Some(kept).filter(|m| !m.is_empty());
        let (binds, anonymous): (Vec<String>, Vec<String>) =
            wanted.into_iter().partition(|w| w.contains(':'));
        for bind in &binds {
            let target = bind.splitn(3, ':').nth(1).unwrap_or("");
            // A Windows path as the source has a colon of its own.
            if !target.starts_with('/') && !bind.contains(":\\") && !bind.contains(":/") {
                bail!("volume {bind:?} should be source:/path/in/container");
            }
        }
        host.binds = Some(binds).filter(|b| !b.is_empty());
        body.volumes = Some(anonymous).filter(|a| !a.is_empty());

        let restart = match self.restart.trim() {
            "" | "no" => RestartPolicyNameEnum::NO,
            "always" => RestartPolicyNameEnum::ALWAYS,
            "unless-stopped" => RestartPolicyNameEnum::UNLESS_STOPPED,
            "on-failure" => RestartPolicyNameEnum::ON_FAILURE,
            other => bail!("unknown restart policy {other:?}"),
        };
        let retries = host
            .restart_policy
            .as_ref()
            .and_then(|r| r.maximum_retry_count)
            .filter(|_| restart == RestartPolicyNameEnum::ON_FAILURE);
        host.restart_policy = Some(RestartPolicy {
            name: Some(restart),
            maximum_retry_count: retries,
        });

        body.cmd = Some(split_words(&self.command)?).filter(|c| !c.is_empty());
        body.entrypoint = Some(split_words(&self.entrypoint)?).filter(|c| !c.is_empty());
        body.working_dir = text(&self.workdir);
        body.user = text(&self.user);
        body.hostname = text(&self.hostname);

        let labels = pairs(&self.labels, "label")?;
        body.labels = Some(labels).filter(|l| !l.is_empty());

        let network = self.network.trim();
        let before = host.network_mode.clone().unwrap_or_default();
        let same = network == before
            || (network.is_empty() && matches!(before.as_str(), "" | "default" | "bridge"));
        if !same {
            host.network_mode = text(network);
            // The old network's addresses and aliases do not carry over.
            body.networking_config = text(network)
                .filter(|n| !matches!(n.as_str(), "host" | "none") && !n.starts_with("container:"))
                .map(|n| NetworkingConfig {
                    endpoints_config: Some([(n, EndpointSettings::default())].into()),
                });
        }

        host.memory = parse_memory(&self.memory)?;
        host.nano_cpus = match self.cpus.trim() {
            "" => None,
            cpus => {
                let n: f64 = cpus
                    .parse()
                    .ok()
                    .filter(|n: &f64| *n > 0.)
                    .ok_or_else(|| anyhow!("CPU limit {cpus:?} is not a number such as 1.5"))?;
                Some((n * 1e9) as i64)
            }
        };
        for entry in filled(&self.extra_hosts) {
            if !entry.contains(':') {
                bail!("extra host {entry:?} should be name:address");
            }
        }
        host.extra_hosts = Some(filled(&self.extra_hosts)).filter(|h| !h.is_empty());
        host.privileged = Some(self.privileged);
        host.readonly_rootfs = Some(self.read_only);
        host.auto_remove = Some(self.auto_remove);
        if self.auto_remove && restart != RestartPolicyNameEnum::NO {
            bail!("a container that removes itself cannot also have a restart policy");
        }
        host.init = self.init.then_some(true);
        body.tty = Some(self.interactive);
        body.open_stdin = Some(self.interactive);
        body.host_config = Some(host);
        Ok(())
    }

    /// The `docker run` command that makes the same container.
    pub fn command_line(&self) -> String {
        let mut out: Vec<String> = vec!["docker".into(), "run".into(), "-d".into()];
        let mut flag = |name: &str, value: &str| {
            if !value.trim().is_empty() {
                out.push(name.to_string());
                out.push(quote(value.trim()));
            }
        };
        flag("--name", &self.name);
        for p in &self.ports {
            flag("-p", p);
        }
        for e in &self.env {
            flag("-e", e);
        }
        for v in &self.volumes {
            flag("-v", v);
        }
        if !matches!(self.restart.trim(), "" | "no") {
            flag("--restart", &self.restart);
        }
        flag("--network", &self.network);
        flag("-w", &self.workdir);
        flag("-u", &self.user);
        flag("-h", &self.hostname);
        for l in &self.labels {
            flag("-l", l);
        }
        flag("-m", &self.memory);
        flag("--cpus", &self.cpus);
        for h in &self.extra_hosts {
            flag("--add-host", h);
        }
        let entry = split_words(&self.entrypoint).unwrap_or_default();
        if let Some(first) = entry.first() {
            flag("--entrypoint", first);
        }
        for (on, name) in [
            (self.privileged, "--privileged"),
            (self.read_only, "--read-only"),
            (self.auto_remove, "--rm"),
            (self.init, "--init"),
            (self.interactive, "-it"),
        ] {
            if on {
                out.push(name.into());
            }
        }
        out.push(quote(self.image.trim()));
        // `--entrypoint` takes one word; the rest of it goes in front of the command.
        out.extend(entry.iter().skip(1).map(|w| quote(w)));
        if !self.command.trim().is_empty() {
            out.push(self.command.trim().to_string());
        }
        out.join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn lines(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    fn sample() -> Spec {
        Spec {
            image: "nginx:alpine".into(),
            name: "web".into(),
            ports: lines(&["127.0.0.1:8080:80", "8443:443"]),
            env: lines(&["MODE=fast", "GREETING=hello world"]),
            volumes: lines(&["site:/usr/share/nginx/html:ro", "/cache"]),
            restart: "unless-stopped".into(),
            command: "nginx -g 'daemon off;'".into(),
            workdir: "/srv".into(),
            labels: lines(&["team=web"]),
            memory: "256m".into(),
            cpus: "0.5".into(),
            extra_hosts: lines(&["db:10.0.0.5"]),
            init: true,
            ..Default::default()
        }
    }

    #[test]
    fn a_form_survives_the_round_trip() {
        let spec = sample();
        let mut body = ContainerCreateBody::default();
        spec.apply(&mut body).unwrap();
        assert_eq!(Spec::from_body("/web", &body), spec);
        let host = body.host_config.as_ref().unwrap();
        assert_eq!(host.memory, Some(256 << 20));
        assert_eq!(host.nano_cpus, Some(500_000_000));
        assert_eq!(body.volumes, Some(lines(&["/cache"])));
        assert_eq!(body.cmd, Some(lines(&["nginx", "-g", "daemon off;"])));
    }

    #[test]
    fn rejects_what_cannot_work() {
        let mut body = ContainerCreateBody::default();
        let broken = |edit: fn(&mut Spec)| {
            let mut spec = sample();
            edit(&mut spec);
            spec
        };
        assert!(broken(|s| s.image.clear()).apply(&mut body).is_err());
        assert!(
            broken(|s| s.ports.push("eighty".into()))
                .apply(&mut body)
                .is_err()
        );
        assert!(
            broken(|s| s.restart = "sometimes".into())
                .apply(&mut body)
                .is_err()
        );
        assert!(broken(|s| s.auto_remove = true).apply(&mut body).is_err());
        assert!(
            broken(|s| s.env.push("=nameless".into()))
                .apply(&mut body)
                .is_err()
        );
    }

    #[test]
    fn writes_the_docker_command() {
        assert_eq!(
            sample().command_line(),
            "docker run -d --name web -p 127.0.0.1:8080:80 -p 8443:443 -e MODE=fast \
             -e 'GREETING=hello world' -v site:/usr/share/nginx/html:ro -v /cache \
             --restart unless-stopped -w /srv -l team=web -m 256m --cpus 0.5 \
             --add-host db:10.0.0.5 --init nginx:alpine nginx -g 'daemon off;'"
        );
    }
}
