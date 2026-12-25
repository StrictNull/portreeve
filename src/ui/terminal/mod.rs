//! A shell inside a container: an exec session on the engine, a terminal
//! emulator to interpret what it prints, and the view that draws it.

mod colors;
mod keys;
mod session;

use self::colors::color;
use self::keys::key_bytes;
use self::session::{FromShell, SCROLLBACK, ToShell, open};
use crate::app::Pal;
use crate::engine::StreamHandle;
use bollard::Docker;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::num::NonZeroU16;
use std::ops::Range;
use std::time::Duration;

const FONT_SIZE: f32 = 13.;

/// A stretch of one row that is drawn in one go: same look, starting at `col`.
struct Run {
    col: u16,
    cells: u16,
    text: String,
    fg: Hsla,
    bg: Option<Hsla>,
    bold: bool,
    italic: bool,
    underline: bool,
}

pub struct TerminalView {
    parser: vt100::Parser,
    pub focus: FocusHandle,
    /// Why the session ended, once it has.
    pub closed: Option<SharedString>,
    pub pal: Pal,
    pub mono: SharedString,
    /// Text an input method is still composing.
    marked: Option<String>,
    /// Size of one character cell, as last drawn.
    cell: Size<Pixels>,
    tx: async_channel::Sender<ToShell>,
    _stream: StreamHandle,
    _task: Task<()>,
}

impl TerminalView {
    pub fn new(
        docker: Docker,
        id: String,
        pal: Pal,
        mono: SharedString,
        cx: &mut Context<Self>,
    ) -> Self {
        let (rows, cols) = (24, 80);
        let (tx, rx, stream) = open(docker, id, rows, cols);
        let task = cx.spawn(async move |this, cx| {
            while let Ok(first) = rx.recv().await {
                let mut batch = vec![first];
                while let Ok(more) = rx.try_recv() {
                    batch.push(more);
                }
                let alive = this.update(cx, |this, cx| {
                    for message in batch {
                        match message {
                            FromShell::Data(bytes) => this.parser.process(&bytes),
                            FromShell::Closed(why) => this.closed = Some(why.into()),
                        }
                    }
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
                // One repaint per frame is plenty, however fast the output comes.
                cx.background_executor()
                    .timer(Duration::from_millis(12))
                    .await;
            }
        });
        Self {
            parser: vt100::Parser::new(
                NonZeroU16::new(rows).unwrap_or(vt100::Parser::DEFAULT_ROWS),
                NonZeroU16::new(cols).unwrap_or(vt100::Parser::DEFAULT_COLS),
                SCROLLBACK,
            ),
            focus: cx.focus_handle(),
            closed: None,
            pal,
            mono,
            marked: None,
            cell: size(px(8.), px(18.)),
            tx,
            _stream: stream,
            _task: task,
        }
    }

    fn send(&mut self, bytes: Vec<u8>) {
        // Typing returns the view to the live screen.
        self.parser.screen_mut().set_scrollback(0);
        let _ = self.tx.try_send(ToShell::Data(bytes));
    }

    /// Types into the shell, as the keyboard would.
    pub fn type_text(&mut self, text: &str) {
        self.send(text.as_bytes().to_vec());
    }

    /// Makes the emulator and the shell agree with the room there is.
    fn fit(&mut self, rows: u16, cols: u16, cx: &mut Context<Self>) {
        let (Some(high), Some(wide)) = (NonZeroU16::new(rows), NonZeroU16::new(cols)) else {
            return;
        };
        if rows < 2 || cols < 10 || self.parser.screen().size() == (high, wide) {
            return;
        }
        self.parser.screen_mut().set_size(high, wide);
        let _ = self.tx.try_send(ToShell::Resize { rows, cols });
        cx.notify();
    }

    fn paste_text(&mut self, text: &str) {
        let text = text.replace("\r\n", "\r").replace('\n', "\r");
        let bytes = if self.parser.screen().bracketed_paste() {
            format!("\x1b[200~{text}\x1b[201~").into_bytes()
        } else {
            text.into_bytes()
        };
        self.send(bytes);
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.closed.is_some() {
            return;
        }
        let key = &event.keystroke;
        let m = key.modifiers;
        let paste = key.key == "v"
            && if cfg!(target_os = "macos") {
                m.platform
            } else {
                m.control && m.shift
            };
        if paste {
            if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                self.paste_text(&text);
            }
            cx.stop_propagation();
            return;
        }
        let application_cursor = self.parser.screen().application_cursor();
        if let Some(bytes) = key_bytes(key, application_cursor) {
            self.send(bytes);
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn scroll(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let lines = match event.delta {
            ScrollDelta::Lines(l) => l.y,
            ScrollDelta::Pixels(p) => f32::from(p.y) / f32::from(self.cell.height),
        };
        let lines = if lines.abs() < 1. {
            lines.signum()
        } else {
            lines.round()
        } as i32;
        if lines == 0 {
            return;
        }
        if self.parser.screen().alternate_screen() {
            // Full-screen programs keep no history; hand them arrow keys instead.
            let arrow: &[u8] = match (lines > 0, self.parser.screen().application_cursor()) {
                (true, true) => b"\x1bOA",
                (true, false) => b"\x1b[A",
                (false, true) => b"\x1bOB",
                (false, false) => b"\x1b[B",
            };
            let bytes = arrow.repeat(lines.unsigned_abs() as usize);
            let _ = self.tx.try_send(ToShell::Data(bytes));
        } else {
            let at = self.parser.screen().scrollback() as i32;
            self.parser
                .screen_mut()
                .set_scrollback((at + lines).max(0) as usize);
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// What is on screen, as stretches that are each drawn in one go.
    fn runs(&self, dark: bool) -> Vec<Vec<Run>> {
        let p = self.pal;
        let screen = self.parser.screen();
        let (rows, cols) = screen.size();
        let (rows, cols) = (rows.get(), cols.get());
        let mut out = Vec::with_capacity(rows as usize);
        for row in 0..rows {
            let mut line: Vec<Run> = Vec::new();
            for col in 0..cols {
                let Some(cell) = screen.cell(row, col) else {
                    continue;
                };
                if cell.is_wide_continuation() {
                    continue;
                }
                let mut fg = color(cell.fgcolor(), dark).unwrap_or(p.text);
                let mut bg = color(cell.bgcolor(), dark);
                if cell.inverse() {
                    (fg, bg) = (bg.unwrap_or(p.bg), Some(fg));
                }
                if cell.dim() {
                    fg = fg.opacity(0.6);
                }
                let text = cell.contents();
                let text = if text.is_empty() { " " } else { text };
                let cells = if cell.is_wide() { 2 } else { 1 };
                // Only plain characters are trusted to be exactly one cell
                // wide; anything else starts afresh at its own column.
                let plain = cells == 1 && text.is_ascii();
                let joins = line.last().is_some_and(|run| {
                    plain
                        && run.text.is_ascii()
                        && run.col + run.cells == col
                        && run.fg == fg
                        && run.bg == bg
                        && run.bold == cell.bold()
                        && run.italic == cell.italic()
                        && run.underline == cell.underline()
                });
                if joins {
                    let run = line.last_mut().expect("checked");
                    run.text.push_str(text);
                    run.cells += 1;
                } else {
                    line.push(Run {
                        col,
                        cells,
                        text: text.to_string(),
                        fg,
                        bg,
                        bold: cell.bold(),
                        italic: cell.italic(),
                        underline: cell.underline(),
                    });
                }
            }
            // Nothing to draw for blank space with no background.
            line.retain(|run| run.bg.is_some() || run.underline || !run.text.trim().is_empty());
            out.push(line);
        }
        out
    }
}

impl EntityInputHandler for TerminalView {
    fn text_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        None
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: 0..0,
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked
            .as_ref()
            .map(|text| 0..text.encode_utf16().count())
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.marked = None;
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.marked = None;
        if self.closed.is_none() && !text.is_empty() {
            self.send(text.as_bytes().to_vec());
            cx.notify();
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        new_text: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        self.marked = Some(new_text.to_string()).filter(|t| !t.is_empty());
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        // Where an input method should put its window: at the cursor.
        let (row, col) = self.parser.screen().cursor_position();
        Some(Bounds::new(
            element_bounds.origin
                + point(self.cell.width * col as f32, self.cell.height * row as f32),
            self.cell,
        ))
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal;
        let dark = p.bg.l < 0.5;
        let font_size = px(FONT_SIZE);
        let base = font(self.mono.clone());
        let font_id = window.text_system().resolve_font(&base);
        let cell = size(
            window
                .text_system()
                .em_advance(font_id, font_size)
                .unwrap_or(px(FONT_SIZE * 0.6)),
            px((FONT_SIZE * 1.4).round()),
        );
        self.cell = cell;

        let rows = self.runs(dark);
        let screen = self.parser.screen();
        let focused = self.focus.is_focused(window);
        let live = self.closed.is_none() && screen.scrollback() == 0;
        let cursor = (live && !screen.hide_cursor()).then(|| screen.cursor_position());
        let scrolled = screen.scrollback();
        let entity = cx.entity();
        let focus = self.focus.clone();
        let cursor_color = p.accent;

        let grid = canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                window.handle_input(&focus, ElementInputHandler::new(bounds, entity.clone()), cx);
                // Keep the emulator the size of the room there is.
                let fit_rows = (bounds.size.height / cell.height).floor() as u16;
                let fit_cols = (bounds.size.width / cell.width).floor() as u16;
                let weak = entity.downgrade();
                window.defer(cx, move |_, cx| {
                    weak.update(cx, |this, cx| this.fit(fit_rows, fit_cols, cx))
                        .ok();
                });

                let at = |row: usize, col: u16| {
                    bounds.origin + point(cell.width * col as f32, cell.height * row as f32)
                };
                for (row, line) in rows.iter().enumerate() {
                    for run in line {
                        let origin = at(row, run.col);
                        if let Some(bg) = run.bg {
                            let area = size(cell.width * run.cells as f32, cell.height);
                            window.paint_quad(fill(Bounds::new(origin, area), bg));
                        }
                        if run.text.trim().is_empty() && !run.underline {
                            continue;
                        }
                        let mut style = base.clone();
                        if run.bold {
                            style = style.bold();
                        }
                        if run.italic {
                            style = style.italic();
                        }
                        let text_run = TextRun {
                            len: run.text.len(),
                            font: style,
                            color: run.fg,
                            background_color: None,
                            underline: run.underline.then(|| UnderlineStyle {
                                thickness: px(1.),
                                color: Some(run.fg),
                                wavy: false,
                            }),
                            strikethrough: None,
                        };
                        let shaped = window.text_system().shape_line(
                            run.text.clone().into(),
                            font_size,
                            &[text_run],
                            None,
                        );
                        let _ =
                            shaped.paint(origin, cell.height, TextAlign::Left, None, window, cx);
                    }
                }
                if let Some((row, col)) = cursor {
                    let area = Bounds::new(at(row as usize, col), cell);
                    if focused {
                        window.paint_quad(fill(area, cursor_color.opacity(0.55)));
                    } else {
                        window.paint_quad(outline(area, cursor_color, BorderStyle::Solid));
                    }
                }
            },
        )
        .size_full();

        div()
            .id("terminal")
            .key_context("Terminal")
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .cursor_text()
            .on_key_down(cx.listener(Self::key))
            .on_scroll(cx.listener(Self::scroll))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.focus.focus(window, cx);
                    cx.notify();
                }),
            )
            .child(grid)
            .when(scrolled > 0, |d| {
                d.child(
                    div()
                        .absolute()
                        .top(px(0.))
                        .right(px(0.))
                        .px(px(8.))
                        .py(px(2.))
                        .rounded(px(6.))
                        .bg(p.card)
                        .border_1()
                        .border_color(p.border)
                        .text_size(px(11.))
                        .text_color(p.muted)
                        .child(format!("{scrolled} lines up · type to return")),
                )
            })
    }
}
