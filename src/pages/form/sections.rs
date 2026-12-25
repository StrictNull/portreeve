//! The cards of the form, from the image to the command it comes down to.

use super::fields::RESTART;
use super::{ContainerForm, Flag, ListKind};
use crate::app::*;
use crate::pages::parts::section;
use crate::ui::widgets::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl Portreeve {
    fn code_input(&self, input: &Entity<InputState>) -> Div {
        let mono: SharedString = self.cfg.appearance.mono_font.clone().into();
        div().font_family(mono).child(Input::new(input))
    }

    pub(super) fn form_basics(&self, form: &ContainerForm, cx: &mut Context<Self>) -> Div {
        let p = self.pal;
        let restart = form.restart;
        section("Basics", &p)
            .child(self.field(
                "Image",
                "A name and tag, as you would give to docker run.",
                self.code_input(&form.image),
            ))
            .child(self.field(
                "Name",
                "What the container is called.",
                Input::new(&form.name),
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
            )
    }

    pub(super) fn form_process(&self, form: &ContainerForm, cx: &mut Context<Self>) -> Div {
        let p = self.pal;
        section("Process", &p)
            .child(self.field(
                "Command",
                "What runs, in place of the image's own command.",
                self.code_input(&form.command),
            ))
            .child(self.field(
                "Entrypoint",
                "The program the command is handed to.",
                self.code_input(&form.entrypoint),
            ))
            .child(self.field(
                "Working directory",
                "Where inside the container the command starts.",
                self.code_input(&form.workdir),
            ))
            .child(self.field("User", "Who the command runs as.", self.code_input(&form.user)))
            .child(
                self.field(
                    "Interactive",
                    "Keeps input open with a terminal attached, like -it. Shells and REPLs need it to stay up.",
                    self.flag_switch("form-interactive", Flag::Interactive, form.interactive, cx),
                )
                .items_center(),
            )
            .child(
                self.field(
                    "Init process",
                    "Runs a small init as process 1, which passes signals on and reaps what is left behind.",
                    self.flag_switch("form-init", Flag::Init, form.init, cx),
                )
                .items_center(),
            )
    }

    pub(super) fn form_network(&self, form: &ContainerForm, cx: &mut Context<Self>) -> Div {
        let p = self.pal;
        let networks: Vec<String> = self
            .snap
            .networks
            .iter()
            .map(|n| n.name.clone())
            .filter(|n| n != "bridge")
            .collect();
        let network_field = v_flex()
            .gap(px(6.))
            .child(self.code_input(&form.network))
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
        section("Network", &p)
            .child(self.field(
                "Network",
                "Which network it joins. Containers on the same one reach each other by name.",
                network_field,
            ))
            .child(self.field(
                "Hostname",
                "What the container calls itself.",
                self.code_input(&form.hostname),
            ))
            .child(self.field(
                "Extra hosts",
                "Names that resolve to fixed addresses inside the container.",
                self.list_rows(ListKind::Hosts, cx),
            ))
    }

    pub(super) fn form_limits(&self, form: &ContainerForm) -> Div {
        let p = self.pal;
        section("Limits", &p)
            .child(self.field(
                "Memory",
                "The most memory it may use.",
                self.code_input(&form.memory),
            ))
            .child(self.field(
                "CPUs",
                "The most processor time it may use, in cores.",
                self.code_input(&form.cpus),
            ))
    }

    pub(super) fn form_safety(&self, form: &ContainerForm, cx: &mut Context<Self>) -> Div {
        let p = self.pal;
        section("Safety and cleanup", &p)
            .child(
                self.field(
                    "Read-only filesystem",
                    "The container cannot write outside its volumes.",
                    self.flag_switch("form-ro", Flag::ReadOnly, form.read_only, cx),
                )
                .items_center(),
            )
            .child(
                self.field(
                    "Privileged",
                    "Full access to the host's devices. Rarely needed, and it removes most of the isolation.",
                    self.flag_switch("form-priv", Flag::Privileged, form.privileged, cx),
                )
                .items_center(),
            )
            .child(
                self.field(
                    "Remove when it exits",
                    "The container is deleted as soon as it stops, like --rm.",
                    self.flag_switch("form-rm", Flag::AutoRemove, form.auto_remove, cx),
                )
                .items_center(),
            )
    }

    pub(super) fn form_labels(&self, cx: &mut Context<Self>) -> Div {
        let p = self.pal;
        section("Labels", &p).child(self.field(
            "Labels",
            "Notes attached to the container, for you and for other tools.",
            self.list_rows(ListKind::Labels, cx),
        ))
    }

    /// The same container as a `docker run` command.
    pub(super) fn form_preview(&self, form: &ContainerForm, cx: &mut Context<Self>) -> Div {
        let p = self.pal;
        let mono: SharedString = self.cfg.appearance.mono_font.clone().into();
        let command_line = form.spec(cx).command_line();
        let copy_line = command_line.clone();
        section("As a command", &p).child(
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
        )
    }

    pub(super) fn form_progress(&self, form: &ContainerForm) -> Option<Div> {
        let p = self.pal;
        let mono: SharedString = self.cfg.appearance.mono_font.clone().into();
        let job = form.job.as_ref()?;
        let from = job.lines.len().saturating_sub(6);
        Some(
            section("Progress", &p).child(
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
    }
}
