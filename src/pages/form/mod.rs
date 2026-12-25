//! The form that runs a new container or edits an existing one.

mod fields;
mod state;

use self::fields::RESTART;
use crate::app::*;
use crate::engine::spec::Spec;
use crate::pages::parts::{chip, section_title};
use crate::ui::widgets::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{Disableable as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

pub enum FormMode {
    Run,
    /// Replacing the container with this ID, which goes by this name.
    Edit {
        id: String,
        name: String,
    },
}

/// The lists of the form: one row per entry.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ListKind {
    Ports,
    Env,
    Volumes,
    Labels,
    Hosts,
}

impl ListKind {
    fn key(self) -> &'static str {
        match self {
            ListKind::Ports => "ports",
            ListKind::Env => "env",
            ListKind::Volumes => "volumes",
            ListKind::Labels => "labels",
            ListKind::Hosts => "hosts",
        }
    }
    fn placeholder(self) -> &'static str {
        match self {
            ListKind::Ports => "8080:80",
            ListKind::Env => "KEY=value",
            ListKind::Volumes => "name-or-/host/path:/path/in/container",
            ListKind::Labels => "key=value",
            ListKind::Hosts => "name:address",
        }
    }
    fn add(self) -> &'static str {
        match self {
            ListKind::Ports => "Add port",
            ListKind::Env => "Add variable",
            ListKind::Volumes => "Add volume",
            ListKind::Labels => "Add label",
            ListKind::Hosts => "Add host",
        }
    }
}

/// The toggles of the form.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Flag {
    Privileged,
    ReadOnly,
    AutoRemove,
    Interactive,
    Init,
}

#[derive(Default)]
pub struct ListField {
    /// Each row with a number that stays its own while rows come and go.
    pub rows: Vec<(usize, Entity<InputState>)>,
    next: usize,
}

pub struct ContainerForm {
    pub mode: FormMode,
    pub image: Entity<InputState>,
    pub name: Entity<InputState>,
    pub command: Entity<InputState>,
    pub entrypoint: Entity<InputState>,
    pub workdir: Entity<InputState>,
    pub user: Entity<InputState>,
    pub hostname: Entity<InputState>,
    pub network: Entity<InputState>,
    pub memory: Entity<InputState>,
    pub cpus: Entity<InputState>,
    pub ports: ListField,
    pub env: ListField,
    pub volumes: ListField,
    pub labels: ListField,
    pub hosts: ListField,
    pub restart: &'static str,
    pub privileged: bool,
    pub read_only: bool,
    pub auto_remove: bool,
    pub interactive: bool,
    pub init: bool,
    /// Whether the less common options are shown.
    pub extended: bool,
    /// An existing container's settings are still being read.
    pub loading: bool,
    /// Progress of creating the container, once asked for.
    pub job: Option<Install>,
    pub error: Option<SharedString>,
    scroll: ScrollHandle,
    subs: Vec<Subscription>,
}

impl ContainerForm {
    fn list(&mut self, kind: ListKind) -> &mut ListField {
        match kind {
            ListKind::Ports => &mut self.ports,
            ListKind::Env => &mut self.env,
            ListKind::Volumes => &mut self.volumes,
            ListKind::Labels => &mut self.labels,
            ListKind::Hosts => &mut self.hosts,
        }
    }

    fn flag(&mut self, flag: Flag) -> &mut bool {
        match flag {
            Flag::Privileged => &mut self.privileged,
            Flag::ReadOnly => &mut self.read_only,
            Flag::AutoRemove => &mut self.auto_remove,
            Flag::Interactive => &mut self.interactive,
            Flag::Init => &mut self.init,
        }
    }

    pub fn busy(&self) -> bool {
        self.loading || self.job.as_ref().is_some_and(|j| j.running)
    }

    /// What the form says right now.
    pub fn spec(&self, cx: &App) -> Spec {
        let text = |input: &Entity<InputState>| input.read(cx).value().trim().to_string();
        let lines = |list: &ListField| -> Vec<String> {
            list.rows
                .iter()
                .map(|(_, input)| text(input))
                .filter(|line| !line.is_empty())
                .collect()
        };
        Spec {
            image: text(&self.image),
            name: text(&self.name),
            ports: lines(&self.ports),
            env: lines(&self.env),
            volumes: lines(&self.volumes),
            restart: self.restart.to_string(),
            command: text(&self.command),
            entrypoint: text(&self.entrypoint),
            workdir: text(&self.workdir),
            user: text(&self.user),
            hostname: text(&self.hostname),
            network: text(&self.network),
            labels: lines(&self.labels),
            memory: text(&self.memory),
            cpus: text(&self.cpus),
            extra_hosts: lines(&self.hosts),
            privileged: self.privileged,
            read_only: self.read_only,
            auto_remove: self.auto_remove,
            interactive: self.interactive,
            init: self.init,
        }
    }

    /// Whether anything outside the basic fields is filled in.
    fn uses_extended(spec: &Spec) -> bool {
        let basic = Spec {
            image: spec.image.clone(),
            name: spec.name.clone(),
            ports: spec.ports.clone(),
            env: spec.env.clone(),
            volumes: spec.volumes.clone(),
            restart: spec.restart.clone(),
            ..Default::default()
        };
        basic != *spec
    }
}

impl Portreeve {
    pub fn form_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal;
        let mono: SharedString = self.cfg.appearance.mono_font.clone().into();
        let Some(form) = &self.form else {
            return div().into_any_element();
        };
        let editing = matches!(form.mode, FormMode::Edit { .. });
        let title: SharedString = match &form.mode {
            FormMode::Run => "Run a container".into(),
            FormMode::Edit { name, .. } => format!("Edit {name}").into(),
        };
        let subtitle = if editing {
            "Saving makes a new container with these settings in place of this one. Its volumes stay; anything written elsewhere inside it does not."
        } else {
            "Starts a container from an image. The image is pulled first if this engine does not have it."
        };
        let busy = form.busy();
        let running = form.job.as_ref().is_some_and(|j| j.running);
        let spec = form.spec(cx);
        let command_line = spec.command_line();
        let extended = form.extended;
        let restart = form.restart;
        let flags = (
            form.privileged,
            form.read_only,
            form.auto_remove,
            form.interactive,
            form.init,
        );
        let scroll = form.scroll.clone();
        let error = form.error.clone();
        let networks: Vec<String> = self
            .snap
            .networks
            .iter()
            .map(|n| n.name.clone())
            .filter(|n| n != "bridge")
            .collect();

        let section = |title: &'static str| {
            card(&p)
                .px(px(18.))
                .py(px(12.))
                .child(div().pb(px(4.)).child(section_title(title)))
        };
        let text = |input: &Entity<InputState>| Input::new(input);
        let code =
            |input: &Entity<InputState>| div().font_family(mono.clone()).child(Input::new(input));

        let header = h_flex()
            .flex_none()
            .px(px(20.))
            .py(px(14.))
            .gap(px(12.))
            .child(
                icon_button("form-back", IconName::ArrowLeft, "Back")
                    .disabled(running)
                    .on_click(cx.listener(|this, _, window, cx| this.close_form(window, cx))),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(3.))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(div().text_size(px(12.)).text_color(p.muted).child(subtitle)),
            )
            .child(
                Button::new("form-cancel")
                    .small()
                    .label("Cancel")
                    .disabled(running)
                    .on_click(cx.listener(|this, _, window, cx| this.close_form(window, cx))),
            )
            .child(
                Button::new("form-submit")
                    .small()
                    .primary()
                    .icon(Icon::new(if editing {
                        IconName::Check
                    } else {
                        IconName::Play
                    }))
                    .label(if editing { "Save and replace" } else { "Run" })
                    .loading(running)
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, window, cx| this.submit_form(window, cx))),
            );

        let basics = section("Basics")
            .child(self.field(
                "Image",
                "A name and tag, as you would give to docker run.",
                code(&form.image),
            ))
            .child(self.field(
                "Name",
                "What the container is called.",
                text(&form.name),
            ))
            .child(self.field(
                "Ports",
                "host:container. Add an address in front to listen only there, or /udp behind.",
                self.list_rows(ListKind::Ports, cx),
            ))
            .child(self.field(
                "Environment",
                "Variables the program inside sees.",
                self.list_rows(ListKind::Env, cx),
            ))
            .child(self.field(
                "Volumes",
                "A volume's name or a folder on the host, then where it appears inside. End with :ro for read-only.",
                self.list_rows(ListKind::Volumes, cx),
            ))
            .child(
                self.field(
                    "Restart",
                    "When the engine starts it again on its own.",
                    h_flex()
                        .p(px(3.))
                        .gap(px(2.))
                        .rounded(px(9.))
                        .bg(p.bg)
                        .border_1()
                        .border_color(p.border)
                        .children(RESTART.iter().enumerate().map(|(ix, (value, label))| {
                            let value = *value;
                            let active = value == restart;
                            h_flex()
                                .id(("form-restart", ix))
                                .h(px(26.))
                                .px(px(10.))
                                .rounded(px(6.))
                                .cursor_pointer()
                                .map(|d| {
                                    if active {
                                        d.bg(p.accent_soft)
                                            .text_color(p.text)
                                            .font_weight(FontWeight::MEDIUM)
                                    } else {
                                        d.text_color(p.muted).hover(|s| s.text_color(p.text))
                                    }
                                })
                                .child(*label)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(form) = &mut this.form {
                                        form.restart = value;
                                        form.error = None;
                                    }
                                    cx.notify();
                                }))
                        })),
                )
                .items_center(),
            );

        let more = h_flex().child(
            chip(
                "form-more",
                if extended {
                    "Fewer options".into()
                } else {
                    "More options".into()
                },
                extended,
                &p,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(form) = &mut this.form {
                    form.extended = !form.extended;
                }
                cx.notify();
            })),
        );

        let process = section("Process")
            .child(self.field(
                "Command",
                "What runs, in place of the image's own command.",
                code(&form.command),
            ))
            .child(self.field(
                "Entrypoint",
                "The program the command is handed to.",
                code(&form.entrypoint),
            ))
            .child(self.field(
                "Working directory",
                "Where inside the container the command starts.",
                code(&form.workdir),
            ))
            .child(self.field("User", "Who the command runs as.", code(&form.user)))
            .child(
                self.field(
                    "Interactive",
                    "Keeps input open with a terminal attached, like -it. Shells and REPLs need it to stay up.",
                    self.flag_switch("form-interactive", Flag::Interactive, flags.3, cx),
                )
                .items_center(),
            )
            .child(
                self.field(
                    "Init process",
                    "Runs a small init as process 1, which passes signals on and reaps what is left behind.",
                    self.flag_switch("form-init", Flag::Init, flags.4, cx),
                )
                .items_center(),
            );

        let network_field =
            v_flex()
                .gap(px(6.))
                .child(code(&form.network))
                .when(!networks.is_empty(), |d| {
                    d.child(h_flex().flex_wrap().gap(px(6.)).children(
                        networks.into_iter().enumerate().map(|(ix, name)| {
                            let pick = name.clone();
                            tag(name, &p)
                                .id(("form-net", ix))
                                .cursor_pointer()
                                .hover(|s| s.text_color(p.text))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    if let Some(form) = &this.form {
                                        let pick = pick.clone();
                                        form.network
                                            .update(cx, |s, cx| s.set_value(pick, window, cx));
                                    }
                                    cx.notify();
                                }))
                        }),
                    ))
                });
        let network = section("Network")
            .child(self.field(
                "Network",
                "Which network it joins. Containers on the same one reach each other by name.",
                network_field,
            ))
            .child(self.field(
                "Hostname",
                "What the container calls itself.",
                code(&form.hostname),
            ))
            .child(self.field(
                "Extra hosts",
                "Names that resolve to fixed addresses inside the container.",
                self.list_rows(ListKind::Hosts, cx),
            ));

        let resources = section("Limits")
            .child(self.field("Memory", "The most memory it may use.", code(&form.memory)))
            .child(self.field(
                "CPUs",
                "The most processor time it may use, in cores.",
                code(&form.cpus),
            ));

        let behaviour = section("Safety and cleanup")
            .child(
                self.field(
                    "Read-only filesystem",
                    "The container cannot write outside its volumes.",
                    self.flag_switch("form-ro", Flag::ReadOnly, flags.1, cx),
                )
                .items_center(),
            )
            .child(
                self.field(
                    "Privileged",
                    "Full access to the host's devices. Rarely needed, and it removes most of the isolation.",
                    self.flag_switch("form-priv", Flag::Privileged, flags.0, cx),
                )
                .items_center(),
            )
            .child(
                self.field(
                    "Remove when it exits",
                    "The container is deleted as soon as it stops, like --rm.",
                    self.flag_switch("form-rm", Flag::AutoRemove, flags.2, cx),
                )
                .items_center(),
            );

        let labels = section("Labels").child(self.field(
            "Labels",
            "Notes attached to the container, for you and for other tools.",
            self.list_rows(ListKind::Labels, cx),
        ));

        let copy_line = command_line.clone();
        let preview = section("As a command").child(
            h_flex()
                .items_start()
                .gap(px(8.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .p(px(10.))
                        .rounded(px(8.))
                        .bg(p.bg)
                        .border_1()
                        .border_color(p.border)
                        .font_family(mono.clone())
                        .text_size(px(12.))
                        .text_color(p.muted)
                        .child(command_line),
                )
                .child(
                    icon_button("form-copy", IconName::Copy, "Copy command").on_click(cx.listener(
                        move |this, _, window, cx| {
                            this.copy(copy_line.clone(), "command", window, cx)
                        },
                    )),
                ),
        );

        let status = self.form.as_ref().and_then(|form| {
            let job = form.job.as_ref()?;
            let from = job.lines.len().saturating_sub(6);
            Some(
                section("Progress").child(
                    v_flex()
                        .gap(px(2.))
                        .font_family(mono.clone())
                        .text_size(px(11.5))
                        .text_color(p.muted)
                        .children(
                            job.lines[from..]
                                .iter()
                                .map(|l| div().truncate().child(l.clone())),
                        )
                        .when(job.lines.is_empty() && job.running, |d| {
                            d.child("Starting…")
                        }),
                ),
            )
        });

        let body = v_flex()
            .p(px(20.))
            .pt(px(4.))
            .gap(px(14.))
            .max_w(px(920.))
            .when_some(error, |d, err| {
                d.child(
                    h_flex()
                        .items_start()
                        .gap(px(10.))
                        .p(px(12.))
                        .rounded(px(p.radius))
                        .bg(p.red.opacity(0.1))
                        .border_1()
                        .border_color(p.red.opacity(0.35))
                        .child(icon(IconName::TriangleAlert, 15., p.red))
                        .child(div().flex_1().min_w_0().child(err)),
                )
            })
            .when_some(status, |d, status| d.child(status))
            .child(basics)
            .child(more)
            .when(extended, |d| {
                d.child(process)
                    .child(network)
                    .child(resources)
                    .child(behaviour)
                    .child(labels)
            })
            .child(preview);

        v_flex()
            .flex_1()
            .min_h_0()
            .child(header)
            .child(
                div()
                    .id("form-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&scroll)
                    .when(self.form.as_ref().is_some_and(|f| f.loading), |d| {
                        d.child(
                            div()
                                .p(px(20.))
                                .text_color(p.muted)
                                .child("Reading the container's settings…"),
                        )
                    })
                    .when(!self.form.as_ref().is_some_and(|f| f.loading), |d| {
                        d.child(body)
                    }),
            )
            .into_any_element()
    }
}
