//! Container engine access. Docker Engine and Moby speak the same API, so one
//! client serves both; what differs is where each is found on disk and how the
//! daemon identifies itself. All I/O runs on a private Tokio runtime and hands
//! plain data back to the UI.

mod cleanup;
pub mod compose;
mod connection;
pub mod files;
mod images;
pub mod install;
mod lifecycle;
pub mod migrate;
mod profile;
mod snapshot;
pub mod spec;
pub mod stdio;
mod streams;
pub mod wsl;

pub use cleanup::{DiskUsage, PruneKind, disk_usage, prune, remove_network, remove_volume};
#[cfg(test)]
pub use connection::test_engine;
pub use connection::{Connection, connect};
pub use images::{outdated_images, pull_image, remove_image};
pub use lifecycle::{ContainerOp, container_op, project_op};
pub use profile::{EngineKind, EngineProfile};
pub use snapshot::{CState, ContainerRow, K8s, Snapshot, inspect_container, snapshot};
pub use streams::{LogLine, StatSample, StreamHandle, watch_events, watch_logs, watch_stats};

use std::sync::LazyLock;
use tokio::runtime::Runtime;

pub static RT: LazyLock<Runtime> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("portreeve-io")
        .enable_all()
        .build()
        .expect("tokio runtime")
});
