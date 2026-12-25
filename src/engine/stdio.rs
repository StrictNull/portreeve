//! A Docker client that reaches the engine through a process's standard input
//! and output, the way the docker CLI does over SSH. Every connection is one
//! run of a command such as `docker system dial-stdio`, which joins its pipes
//! to the engine's socket. Nothing listens on the network.

use bollard::{BollardRequest, Docker};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::{Connected, Connection};
use hyper_util::rt::{TokioExecutor, TokioIo};
use std::ffi::OsString;
use std::future::Future;
use std::io;
use std::pin::Pin;
use std::process::Stdio;
use std::task::{Context, Poll, ready};
use std::time::Duration;
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

/// The command that carries one connection.
#[derive(Clone)]
pub struct Dial {
    program: OsString,
    args: Vec<OsString>,
}

impl Dial {
    pub fn new<P, A>(program: P, args: impl IntoIterator<Item = A>) -> Self
    where
        P: Into<OsString>,
        A: Into<OsString>,
    {
        Self {
            program: program.into(),
            args: args.into_iter().map(Into::into).collect(),
        }
    }

    fn spawn(&self) -> io::Result<Pipe> {
        let mut command = Command::new(&self.program);
        command
            .args(&self.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            // Ends the process when the connection is dropped.
            .kill_on_drop(true);
        // Without this a console window flashes up on Windows.
        #[cfg(windows)]
        command.creation_flags(0x0800_0000);
        let mut child = command.spawn()?;
        let broken = || io::Error::from(io::ErrorKind::BrokenPipe);
        let stdin = child.stdin.take().ok_or_else(broken)?;
        let stdout = child.stdout.take().ok_or_else(broken)?;
        Ok(Pipe {
            stdin: Some(TokioIo::new(stdin)),
            stdout: TokioIo::new(stdout),
            _child: child,
        })
    }
}

impl tower_service::Service<hyper::Uri> for Dial {
    type Response = Pipe;
    type Error = io::Error;
    type Future = Pin<Box<dyn Future<Output = io::Result<Pipe>> + Send>>;

    fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    // The address is the same every time: whatever the command leads to.
    fn call(&mut self, _: hyper::Uri) -> Self::Future {
        let dial = self.clone();
        Box::pin(async move { dial.spawn() })
    }
}

/// One connection: what is written goes to the process, what it prints is read.
pub struct Pipe {
    stdin: Option<TokioIo<ChildStdin>>,
    stdout: TokioIo<ChildStdout>,
    _child: Child,
}

impl Pipe {
    fn stdin(&mut self) -> io::Result<Pin<&mut TokioIo<ChildStdin>>> {
        self.stdin
            .as_mut()
            .map(Pin::new)
            .ok_or_else(|| io::ErrorKind::BrokenPipe.into())
    }
}

impl hyper::rt::Read for Pipe {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: hyper::rt::ReadBufCursor<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().stdout).poll_read(cx, buf)
    }
}

impl hyper::rt::Write for Pipe {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        self.get_mut().stdin()?.poll_write(cx, buf)
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.get_mut().stdin()?.poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        ready!(this.stdin()?.poll_shutdown(cx))?;
        // Closing the pipe is what tells the other side that nothing more comes.
        this.stdin = None;
        Poll::Ready(Ok(()))
    }
}

impl Connection for Pipe {
    fn connected(&self) -> Connected {
        Connected::new()
    }
}

/// A client whose every connection is a run of `dial`.
pub fn connect(dial: Dial) -> Result<Docker, bollard::errors::Error> {
    let client = Client::builder(TokioExecutor::new())
        // An idle connection is an idle process; keep few, and not for long.
        .pool_max_idle_per_host(4)
        .pool_idle_timeout(Duration::from_secs(60))
        .build(dial);
    Docker::connect_with_custom_transport(
        move |request: BollardRequest| {
            let client = client.clone();
            async move {
                client
                    .request(request)
                    .await
                    .map_err(bollard::errors::Error::from)
            }
        },
        // Only names the connection pool; the command decides where it leads.
        Some("http://stdio"),
        30,
        bollard::API_DEFAULT_VERSION,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::StreamExt;

    /// Needs an engine and the docker command, and only reads:
    /// `PORTREEVE_TEST_DIAL="docker system dial-stdio" cargo test stdio -- --ignored`.
    #[tokio::test]
    #[ignore]
    async fn talks_to_an_engine_through_a_process() {
        let line = std::env::var("PORTREEVE_TEST_DIAL").expect("set PORTREEVE_TEST_DIAL");
        let mut words = line.split_whitespace();
        let docker = connect(Dial::new(words.next().unwrap(), words)).unwrap();
        let docker = docker.negotiate_version().await.unwrap();
        let version = docker.version().await.unwrap();
        assert!(version.version.is_some_and(|v| !v.is_empty()));
        // Several requests at once, each on a connection of its own.
        let (a, b, c) = tokio::join!(docker.ping(), docker.info(), docker.version());
        assert!(a.is_ok() && b.is_ok() && c.is_ok());
        // A stream that the engine keeps open until this side goes away.
        let mut events = docker.events(None::<bollard::query_parameters::EventsOptions>);
        let first = tokio::time::timeout(Duration::from_millis(500), events.next()).await;
        assert!(!matches!(first, Ok(Some(Err(_)))), "{first:?}");
        drop(events);
        assert!(docker.ping().await.is_ok());
    }
}
