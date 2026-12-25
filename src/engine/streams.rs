//! What the engine keeps sending: events, readings and logs. Each function returns a receiver; dropping
//! the returned handle stops it.

use super::RT;
use bollard::Docker;
use bollard::query_parameters::{EventsOptionsBuilder, LogsOptionsBuilder, StatsOptionsBuilder};
use futures_util::StreamExt;
use std::collections::HashMap;
use std::time::Duration;

/// Aborts the background task when dropped.
pub struct StreamHandle(pub tokio::task::JoinHandle<()>);

impl Drop for StreamHandle {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Emits `()` whenever something the lists show has changed, and what
/// happened to containers for those who want to know more.
pub fn watch_events(
    docker: Docker,
) -> (
    async_channel::Receiver<()>,
    async_channel::Receiver<crate::system::notify::Happening>,
    StreamHandle,
) {
    let (tx, rx) = async_channel::bounded(1);
    let (happen_tx, happen_rx) = async_channel::bounded(256);
    let handle = RT.spawn(async move {
        let mut filters = HashMap::new();
        filters.insert("type", vec!["container", "image", "volume", "network"]);
        loop {
            let mut stream =
                docker.events(Some(EventsOptionsBuilder::new().filters(&filters).build()));
            while let Some(ev) = stream.next().await {
                let Ok(ev) = ev else { break };
                // exec_* events fire constantly for health checks and change nothing we show.
                if ev.action.as_deref().is_some_and(|a| a.starts_with("exec_")) {
                    continue;
                }
                if ev.typ == Some(bollard::models::EventMessageTypeEnum::CONTAINER) {
                    let actor = ev.actor.unwrap_or_default();
                    let attributes = actor.attributes.unwrap_or_default();
                    let _ = happen_tx.try_send(crate::system::notify::Happening {
                        id: actor.id.unwrap_or_default(),
                        name: attributes.get("name").cloned().unwrap_or_default(),
                        action: ev.action.unwrap_or_default(),
                        exit_code: attributes.get("exitCode").and_then(|c| c.parse().ok()),
                        at: ev.time.unwrap_or_default(),
                    });
                }
                let _ = tx.try_send(());
            }
            if tx.is_closed() {
                return;
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    });
    (rx, happen_rx, StreamHandle(handle))
}

#[derive(Clone, Copy, Debug, Default)]
pub struct StatSample {
    pub cpu: f64,
    pub mem: u64,
    pub mem_limit: u64,
    pub rx: u64,
    pub tx: u64,
}

pub fn watch_stats(
    docker: Docker,
    id: String,
    tx: async_channel::Sender<(String, StatSample)>,
) -> StreamHandle {
    let handle = RT.spawn(async move {
        let mut stream = docker.stats(&id, Some(StatsOptionsBuilder::new().stream(true).build()));
        while let Some(Ok(s)) = stream.next().await {
            let cpu = (|| {
                let cur = s.cpu_stats.as_ref()?;
                let pre = s.precpu_stats.as_ref()?;
                let total = cur.cpu_usage.as_ref()?.total_usage? as f64
                    - pre.cpu_usage.as_ref()?.total_usage? as f64;
                let system = cur.system_cpu_usage? as f64 - pre.system_cpu_usage? as f64;
                let cpus = cur.online_cpus.unwrap_or(1).max(1) as f64;
                (system > 0.0 && total >= 0.0).then(|| total / system * cpus * 100.0)
            })()
            .unwrap_or(0.0);
            let (mem, mem_limit) = s
                .memory_stats
                .as_ref()
                .map(|m| {
                    let cache = m
                        .stats
                        .as_ref()
                        .and_then(|st| st.get("inactive_file").copied())
                        .unwrap_or(0);
                    (
                        m.usage.unwrap_or(0).saturating_sub(cache),
                        m.limit.unwrap_or(0),
                    )
                })
                .unwrap_or((0, 0));
            let (rx, txb) = s
                .networks
                .as_ref()
                .map(|n| {
                    n.values().fold((0, 0), |(r, t), v| {
                        (r + v.rx_bytes.unwrap_or(0), t + v.tx_bytes.unwrap_or(0))
                    })
                })
                .unwrap_or((0, 0));
            let sample = StatSample {
                cpu,
                mem,
                mem_limit,
                rx,
                tx: txb,
            };
            if tx.send((id.clone(), sample)).await.is_err() {
                return;
            }
        }
    });
    StreamHandle(handle)
}

#[derive(Clone, Debug)]
pub struct LogLine {
    pub text: String,
    pub stderr: bool,
}

pub fn watch_logs(
    docker: Docker,
    id: String,
    tail: u32,
    timestamps: bool,
) -> (async_channel::Receiver<LogLine>, StreamHandle) {
    let (tx, rx) = async_channel::bounded(4096);
    let handle = RT.spawn(async move {
        let opts = LogsOptionsBuilder::new()
            .follow(true)
            .stdout(true)
            .stderr(true)
            .timestamps(timestamps)
            .tail(&tail.to_string())
            .build();
        let mut stream = docker.logs(&id, Some(opts));
        // Frames are arbitrary chunks, so carry partial lines per stream.
        let mut pending: [String; 2] = [String::new(), String::new()];
        while let Some(item) = stream.next().await {
            let chunk = match item {
                Ok(c) => c,
                Err(err) => {
                    let _ = tx
                        .send(LogLine {
                            text: format!("[log stream ended: {err}]"),
                            stderr: true,
                        })
                        .await;
                    return;
                }
            };
            let stderr = matches!(chunk, bollard::container::LogOutput::StdErr { .. });
            let buf = &mut pending[stderr as usize];
            buf.push_str(&String::from_utf8_lossy(chunk.as_ref()));
            while let Some(pos) = buf.find('\n') {
                let line: String = buf.drain(..=pos).collect();
                let text = crate::util::clean_line(line.trim_end_matches(['\n', '\r']));
                if tx.send(LogLine { text, stderr }).await.is_err() {
                    return;
                }
            }
        }
        for (i, rest) in pending.into_iter().enumerate() {
            if !rest.is_empty() {
                let _ = tx
                    .send(LogLine {
                        text: crate::util::clean_line(&rest),
                        stderr: i == 1,
                    })
                    .await;
            }
        }
    });
    (rx, StreamHandle(handle))
}
