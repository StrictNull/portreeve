//! The shell itself: an exec session on the engine.

use crate::engine::{RT, StreamHandle};
use anyhow::bail;
use bollard::Docker;
use bollard::exec::{CreateExecOptions, ResizeExecOptions, StartExecOptions, StartExecResults};
use futures_util::StreamExt as _;
use tokio::io::AsyncWriteExt as _;

/// Starts bash when the container has it, and plain sh otherwise.
const SHELL: &str = "if command -v bash >/dev/null 2>&1; then exec bash; else exec sh; fi";

/// Lines kept above the screen.
pub(super) const SCROLLBACK: usize = 5000;

pub enum ToShell {
    Data(Vec<u8>),
    Resize { rows: u16, cols: u16 },
}

pub enum FromShell {
    Data(Vec<u8>),
    /// The session is over; the text says why.
    Closed(String),
}

/// Opens a shell in a running container. Dropping the handle ends it.
pub fn open(
    docker: Docker,
    id: String,
    rows: u16,
    cols: u16,
) -> (
    async_channel::Sender<ToShell>,
    async_channel::Receiver<FromShell>,
    StreamHandle,
) {
    let (in_tx, in_rx) = async_channel::unbounded::<ToShell>();
    let (out_tx, out_rx) = async_channel::bounded::<FromShell>(256);
    let task = RT.spawn(async move {
        let session = async {
            let exec = docker
                .create_exec(
                    &id,
                    CreateExecOptions {
                        attach_stdin: Some(true),
                        attach_stdout: Some(true),
                        attach_stderr: Some(true),
                        tty: Some(true),
                        env: Some(vec!["TERM=xterm-256color"]),
                        cmd: Some(vec!["/bin/sh", "-c", SHELL]),
                        ..Default::default()
                    },
                )
                .await?;
            let started = docker
                .start_exec(
                    &exec.id,
                    Some(StartExecOptions {
                        detach: false,
                        tty: true,
                        output_capacity: None,
                    }),
                )
                .await?;
            let StartExecResults::Attached {
                mut output,
                mut input,
            } = started
            else {
                bail!("the engine did not attach to the shell");
            };
            let resize = |rows: u16, cols: u16| {
                let (docker, exec_id) = (docker.clone(), exec.id.clone());
                async move {
                    let _ = docker
                        .resize_exec(
                            &exec_id,
                            ResizeExecOptions {
                                height: rows,
                                width: cols,
                            },
                        )
                        .await;
                }
            };
            resize(rows, cols).await;
            loop {
                tokio::select! {
                    chunk = output.next() => match chunk {
                        Some(Ok(out)) => {
                            let data = FromShell::Data(out.into_bytes().to_vec());
                            if out_tx.send(data).await.is_err() {
                                break;
                            }
                        }
                        Some(Err(err)) => return Err(err.into()),
                        None => break,
                    },
                    message = in_rx.recv() => match message {
                        Ok(ToShell::Data(bytes)) => {
                            input.write_all(&bytes).await?;
                            input.flush().await?;
                        }
                        Ok(ToShell::Resize { rows, cols }) => resize(rows, cols).await,
                        Err(_) => break,
                    },
                }
            }
            let code = docker
                .inspect_exec(&exec.id)
                .await
                .ok()
                .and_then(|e| e.exit_code);
            anyhow::Ok(code)
        };
        let why = match session.await {
            Ok(Some(code)) if code != 0 => format!("The shell exited with code {code}."),
            Ok(_) => "The shell exited.".to_string(),
            Err(err) => format!("{err:#}"),
        };
        let _ = out_tx.send(FromShell::Closed(why)).await;
    });
    (in_tx, out_rx, StreamHandle(task))
}

#[cfg(test)]
mod tests {
    // Not `super::*`: the UI kit has a `test` macro of its own.
    use super::{FromShell, ToShell, open};
    use crate::engine::RT;

    #[test]
    #[ignore = "needs PORTREEVE_TEST_ENGINE"]
    fn a_shell_answers() {
        let docker = crate::engine::test_engine();
        RT.block_on(async {
            let _ = crate::engine::spec::run(
                docker.clone(),
                crate::engine::spec::Spec {
                    image: "alpine:3.20".into(),
                    name: "pt-shell".into(),
                    command: "sleep 600".into(),
                    ..Default::default()
                },
                true,
                None,
            )
            .await;
            let (tx, rx, _handle) = open(docker.clone(), "pt-shell".into(), 24, 80);
            tx.send(ToShell::Data(b"echo marker-$((6*7)); exit 3\r".to_vec()))
                .await
                .unwrap();
            let mut parser =
                vt100::Parser::new(vt100::Parser::DEFAULT_ROWS, vt100::Parser::DEFAULT_COLS, 0);
            let mut ending = String::new();
            while let Ok(message) = rx.recv().await {
                match message {
                    FromShell::Data(bytes) => parser.process(&bytes),
                    FromShell::Closed(why) => {
                        ending = why;
                        break;
                    }
                }
            }
            let _ = docker
                .remove_container(
                    "pt-shell",
                    Some(
                        bollard::query_parameters::RemoveContainerOptionsBuilder::new()
                            .force(true)
                            .build(),
                    ),
                )
                .await;
            let screen = parser.screen().contents();
            assert!(screen.contains("marker-42"), "{screen}");
            assert_eq!(ending, "The shell exited with code 3.");
        });
    }
}
