//! The small types the state is made of: pages, filters, rows and pending actions.

use crate::engine::{CState, Connection, ContainerOp, PruneKind, StreamHandle};
use gpui_kit::component::input::InputState;
use gpui_kit::*;
use std::collections::VecDeque;
use std::sync::Arc;

/// What is being dragged on the topology canvas, and where it started.
pub enum TopoDrag {
    Pan {
        from: Point<Pixels>,
        start: (f32, f32),
    },
    Nodes {
        from: Point<Pixels>,
        starts: Vec<(String, (f32, f32))>,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Dashboard,
    Containers,
    Kubernetes,
    Images,
    Volumes,
    Networks,
    Topology,
    Activity,
    Settings,
}

impl Page {
    pub fn title(self) -> &'static str {
        match self {
            Page::Dashboard => "Dashboard",
            Page::Containers => "Containers",
            Page::Kubernetes => "Kubernetes",
            Page::Images => "Images",
            Page::Volumes => "Volumes",
            Page::Networks => "Networks",
            Page::Topology => "Topology",
            Page::Activity => "Activity",
            Page::Settings => "Settings",
        }
    }
    pub(super) fn parse(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "containers" => Page::Containers,
            "kubernetes" => Page::Kubernetes,
            "images" => Page::Images,
            "volumes" => Page::Volumes,
            "networks" => Page::Networks,
            "topology" => Page::Topology,
            "activity" => Page::Activity,
            "settings" => Page::Settings,
            _ => Page::Dashboard,
        }
    }
}

pub enum ConnState {
    Connecting(String),
    Connected(Connection),
    Failed(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CFilter {
    All,
    Running,
    Stopped,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DetailTab {
    Overview,
    Logs,
    Shell,
    Files,
    Inspect,
}

pub struct Detail {
    pub id: String,
    pub tab: DetailTab,
    pub logs: VecDeque<(SharedString, bool)>,
    pub follow: bool,
    pub timestamps: bool,
    pub log_scroll: UniformListScrollHandle,
    pub inspect_scroll: UniformListScrollHandle,
    pub log_filter: Entity<InputState>,
    pub inspect: Option<serde_json::Value>,
    pub inspect_lines: Arc<Vec<SharedString>>,
    /// The shell opened in this container, once the Shell tab has been visited.
    pub shell: Option<Entity<crate::ui::terminal::TerminalView>>,
    /// The folder the Files tab is looking at, once it has been visited.
    pub files: Option<crate::pages::detail::FilesState>,
    pub(super) last_state: Option<CState>,
    pub(super) _shell_sub: Option<Subscription>,
    pub(super) _log_stream: Option<StreamHandle>,
    pub(super) _log_task: Option<Task<()>>,
    pub(super) _filter_sub: Subscription,
}

/// Progress of setting up Docker Engine on this machine.
pub struct Install {
    pub lines: Vec<SharedString>,
    pub running: bool,
    pub error: Option<SharedString>,
}

/// A row of the container list: a Compose project header or a container.
#[derive(Clone)]
pub enum CRow {
    Group {
        project: String,
        total: usize,
        running: usize,
    },
    Item(usize),
}

/// A row of the Kubernetes list.
#[derive(Clone)]
pub enum KRow {
    Namespace {
        name: String,
        pods: usize,
    },
    Pod {
        namespace: String,
        name: String,
        total: usize,
        running: usize,
    },
    Item(usize),
}

/// Something the user asked for that changes engine state.
#[derive(Clone)]
pub enum Act {
    Container {
        id: String,
        name: String,
        op: ContainerOp,
    },
    Project {
        project: String,
        op: ContainerOp,
    },
    RemoveImage {
        reference: String,
        in_use: bool,
    },
    RemoveVolume(String),
    RemoveNetwork {
        id: String,
        name: String,
    },
    Prune(PruneKind),
}
