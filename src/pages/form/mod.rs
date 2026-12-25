//! The form that runs a new container or edits an existing one.

mod fields;
mod sections;
mod state;

use crate::app::*;
use crate::engine::spec::Spec;
use crate::pages::parts::chip;
use crate::ui::widgets::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::InputState;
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
        let Some(form) = &self.form else {
            return div().into_any_element();
        };
        let extended = form.extended;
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
        let body = v_flex()
            .p(px(20.))
            .pt(px(4.))
            .gap(px(14.))
            .max_w(px(920.))
            .when_some(form.error.clone(), |d, err| {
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
            .when_some(self.form_progress(form), |d, status| d.child(status))
            .child(self.form_basics(form, cx))
            .child(more)
            .when(extended, |d| {
                d.child(self.form_process(form, cx))
                    .child(self.form_network(form, cx))
                    .child(self.form_limits(form))
                    .child(self.form_safety(form, cx))
                    .child(self.form_labels(cx))
            })
            .child(self.form_preview(form, cx));

        v_flex()
            .flex_1()
            .min_h_0()
            .child(self.form_header(form, cx))
            .child(
                div()
                    .id("form-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&form.scroll)
                    .when(form.loading, |d| {
                        d.child(
                            div()
                                .p(px(20.))
                                .text_color(p.muted)
                                .child("Reading the container's settings…"),
                        )
                    })
                    .when(!form.loading, |d| d.child(body)),
            )
            .into_any_element()
    }

    /// The title, and the buttons that leave or submit the form.
    fn form_header(&self, form: &ContainerForm, cx: &mut Context<Self>) -> Div {
        let p = self.pal;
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
        h_flex()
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
            )
    }
}
