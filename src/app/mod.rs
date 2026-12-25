//! The application's state, and what changes it. How it looks lives in `ui` and `pages`.

mod actions;
mod connection;
mod detail;
mod refresh;
mod rows;
mod settings;
mod setup;
mod state;
mod theme;
mod updates;

pub use state::{Act, CFilter, CRow, ConnState, Detail, DetailTab, Install, KRow, Page, TopoDrag};
pub use theme::Pal;

use crate::config::Config;
use crate::engine::{self, RT, Snapshot, StatSample, StreamHandle};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

gpui_kit::actions!(
    portreeve,
    [
        GoDashboard,
        GoContainers,
        GoImages,
        GoVolumes,
        GoNetworks,
        GoKubernetes,
        GoTopology,
        GoActivity,
        GoSettings,
        Refresh,
        FocusSearch,
        Back,
        OpenPalette,
        Quit
    ]
);

/// Runs a future on the I/O runtime and resolves on whichever executor awaits it.
pub fn io<T: Send + 'static>(
    fut: impl Future<Output = T> + Send + 'static,
) -> impl Future<Output = T> {
    let handle = RT.spawn(fut);
    async move { handle.await.expect("I/O task failed") }
}

pub struct Portreeve {
    pub cfg: Config,
    pub pal: Pal,
    pub page: Page,
    pub conn: ConnState,
    pub(crate) conn_epoch: u64,
    connect_inflight: bool,
    pub snap: Arc<Snapshot>,
    pub loaded: bool,
    refreshing: bool,
    refresh_queued: bool,

    pub stats: HashMap<String, StatSample>,
    pub disk: Option<engine::DiskUsage>,
    pub(crate) disk_at: Option<std::time::Instant>,
    stat_streams: HashMap<String, StreamHandle>,
    stats_tx: async_channel::Sender<(String, StatSample)>,
    pub busy: HashSet<String>,

    pub focus: FocusHandle,
    pub search: Entity<InputState>,
    pub pull_input: Entity<InputState>,
    pub host_input: Entity<InputState>,
    pub pulling: Option<SharedString>,
    pub c_filter: CFilter,
    pub collapsed: HashSet<String>,
    pub c_rows: Vec<CRow>,
    pub k_rows: Vec<KRow>,
    pub image_rows: Vec<usize>,
    pub volume_rows: Vec<usize>,
    pub network_rows: Vec<usize>,
    pub list_scroll: UniformListScrollHandle,
    pub detail: Option<Detail>,
    /// The run or edit form, when it is open; it takes the place of the page.
    pub form: Option<crate::pages::form::ContainerForm>,
    /// The command palette, while it is open.
    pub palette: Option<Entity<gpui_kit::component::command::CommandState>>,
    /// A project's logs, when they are open.
    pub plogs: Option<crate::pages::project_logs::ProjectLogs>,
    /// A compose file being brought up or down.
    pub compose: Option<crate::pages::compose::ComposeView>,
    /// The node whose connections the topology highlights.
    pub topo_focus: Option<String>,
    pub dash_edit: bool,
    /// Topology canvas: how far it is panned, nodes the user has moved (by key,
    /// in canvas coordinates), and the drag in progress.
    pub topo_pan: (f32, f32),
    pub topo_pos: HashMap<String, (f32, f32)>,
    pub topo_drag: Option<TopoDrag>,
    /// Whether the last press turned into a drag, so it is not also taken as a click.
    pub topo_moved: bool,
    /// Zoom of the topology canvas; `None` fits the whole graph in the window.
    pub topo_zoom: Option<f32>,
    /// Height available to a page's content, below the top bar and toolbar.
    pub main_h: f32,
    /// The topology options walk-through: current step, and whether it was reopened.
    pub topo_tour: usize,
    /// Recent readings and spikes per container, for the Activity page.
    pub history: HashMap<String, crate::activity::History>,
    pub topo_tour_open: bool,
    /// Width of the area right of the sidebar, for dropping columns when narrow.
    pub main_w: f32,
    pub engine_menu: bool,
    pub config_warning: Option<String>,
    pub install: Option<Install>,
    /// Progress of copying another engine's contents into this one.
    pub import: Option<Install>,
    /// Sorts the engine's events into the troubles worth a notification.
    tracker: crate::system::notify::Tracker,
    /// A newer release, once one has been found.
    pub update: Option<crate::system::update::Release>,
    /// What the last look for a newer release came to, for the settings page.
    pub update_note: Option<SharedString>,
    pub update_checking: bool,
    /// Image references the registry has a newer version of.
    pub outdated: HashSet<String>,
    pub image_checking: bool,
    image_checked: Option<std::time::Instant>,

    _incidents: Option<Task<()>>,
    _update: Option<Task<()>>,
    _events: Option<(StreamHandle, Task<()>)>,
    _poll: Option<Task<()>>,
    _stats_task: Task<()>,
    _subs: Vec<Subscription>,
}

impl Portreeve {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (cfg, config_warning) = Config::load();
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search…"));
        let pull_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Pull image, e.g. nginx:alpine"));
        let host_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(if cfg!(windows) {
                "npipe:////./pipe/name, wsl://distribution or tcp://host:2375"
            } else {
                "unix:///path/docker.sock or tcp://host:2375"
            })
        });

        let mut subs = vec![
            cx.subscribe_in(&search, window, |this, _, ev: &InputEvent, _, cx| {
                if matches!(ev, InputEvent::Change) {
                    this.list_scroll.scroll_to_item(0, ScrollStrategy::Top);
                    cx.notify();
                }
            }),
            cx.subscribe_in(
                &pull_input,
                window,
                |this, _, ev: &InputEvent, window, cx| {
                    if matches!(ev, InputEvent::PressEnter { .. }) {
                        this.pull(window, cx);
                    }
                },
            ),
        ];
        subs.push(cx.observe_window_appearance(window, |this, window, cx| {
            this.apply_theme(window, cx);
        }));

        let (stats_tx, stats_rx) = async_channel::bounded::<(String, StatSample)>(1024);
        let stats_task = cx.spawn(async move |this, cx| {
            while let Ok(first) = stats_rx.recv().await {
                // Samples for all containers arrive within the same moment; apply them together.
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                let mut batch = vec![first];
                while let Ok(next) = stats_rx.try_recv() {
                    batch.push(next);
                }
                let alive = this.update(cx, |this, cx| {
                    batch.retain(|(id, _)| this.stat_streams.contains_key(id));
                    this.record_stats(&batch, cx);
                    for (id, sample) in batch {
                        if this.stat_streams.contains_key(&id) {
                            this.stats.insert(id, sample);
                        }
                    }
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        });

        let page = Page::parse(&cfg.general.start_page);
        let c_filter = if cfg.general.show_stopped {
            CFilter::All
        } else {
            CFilter::Running
        };
        let mut this = Self {
            pal: Pal::new(true, cfg.accent_rgb(), None),
            cfg,
            page,
            conn: ConnState::Connecting(String::new()),
            conn_epoch: 0,
            connect_inflight: false,
            snap: Arc::new(Snapshot::default()),
            loaded: false,
            refreshing: false,
            refresh_queued: false,
            stats: HashMap::new(),
            disk: None,
            disk_at: None,
            stat_streams: HashMap::new(),
            stats_tx,
            busy: HashSet::new(),
            focus: cx.focus_handle(),
            search,
            pull_input,
            host_input,
            pulling: None,
            c_filter,
            collapsed: HashSet::new(),
            c_rows: Vec::new(),
            k_rows: Vec::new(),
            image_rows: Vec::new(),
            volume_rows: Vec::new(),
            network_rows: Vec::new(),
            list_scroll: UniformListScrollHandle::new(),
            detail: None,
            form: None,
            palette: None,
            plogs: None,
            compose: None,
            topo_focus: None,
            dash_edit: false,
            topo_pan: (0., 0.),
            topo_pos: HashMap::new(),
            topo_drag: None,
            topo_moved: false,
            topo_zoom: None,
            main_h: 650.,
            topo_tour: 0,
            history: HashMap::new(),
            topo_tour_open: false,
            main_w: 1000.,
            engine_menu: false,
            config_warning,
            install: None,
            import: None,
            tracker: Default::default(),
            update: None,
            update_note: None,
            update_checking: false,
            outdated: HashSet::new(),
            image_checking: false,
            image_checked: None,
            _incidents: None,
            _update: None,
            _events: None,
            _poll: None,
            _stats_task: stats_task,
            _subs: subs,
        };
        cx.set_global(crate::system::tray::AppHandle {
            app: cx.entity().downgrade(),
            window: window.window_handle(),
        });
        if this.cfg.tray.enabled && crate::system::shots::DIR.get().is_none() {
            crate::system::tray::install(cx);
        }
        // With the icon to come back through, closing the window can leave
        // the app running.
        let weak = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            let keep = weak
                .read_with(cx, |this, _| {
                    this.cfg.tray.enabled && this.cfg.tray.keep_running
                })
                .unwrap_or(false);
            if !keep || !crate::system::tray::SUPPORTED {
                return true;
            }
            if cfg!(target_os = "macos") {
                cx.hide();
            } else {
                window.minimize_window();
            }
            false
        });
        this.apply_theme(window, cx);
        this.start_poll(window, cx);
        this.watch_for_updates(window, cx);
        this.connect(None, true, window, cx);
        this.focus.focus(window, cx);
        this
    }

    pub fn docker(&self) -> Option<bollard::Docker> {
        match &self.conn {
            ConnState::Connected(c) => Some(c.docker.clone()),
            _ => None,
        }
    }
}
