# Contributing to Portreeve

Thanks for your interest. Bug reports, ideas and pull requests are all welcome.

## Reporting bugs and suggesting features

Open an issue using one of the templates. For bugs, the output of `portreeve --probe` and a
screenshot or recording make it much easier to help.

Please report security problems privately; see [SECURITY.md](SECURITY.md).

## Building

You need Rust 1.100 or newer (`rustup update stable`) and a container engine to talk to
(Docker Engine, Rancher Desktop or Colima).

    cargo run --release              # the app
    cargo run --release -- --probe   # print what each engine reports, no window
    cargo test
    ./scripts/bundle.sh --install    # macOS: build Portreeve.app and copy it to /Applications

## Where things live

| Folder | What it holds |
| --- | --- |
| `src/app/` | The application's state, and what changes it: connecting, refreshing, actions |
| `src/engine/` | Everything that talks to an engine: finding it, snapshots, operations, streams, files, compose |
| `src/engine/spec/` | What a container is made of: the run form's fields, and creating or replacing it |
| `src/engine/install.rs`, `src/engine/wsl/` | Setting up an engine: Colima, or Docker Engine in a WSL distribution |
| `src/pages/` | The pages in the main area, each in a file or folder of its own name |
| `src/ui/` | The window around them: sidebar, top bar, command palette, terminal, shared widgets |
| `src/system/` | Outside the window: tray icon, notifications, updates, pictures for the README |
| `src/activity.rs` | Usage history, spike detection and explanations |
| `src/config.rs` | The configuration file |

Code that talks to an engine knows nothing about the window, and pages reach the engine through
`src/app/`. A file that passes about 500 lines, or a function that passes about 200, is usually
ready to be split.

## Pull requests

- Keep a pull request to one change; small ones get reviewed faster.
- Run `cargo fmt` and `cargo test` before pushing.
- Logic that can be tested without a window or an engine (parsing, layout, ordering) should come
  with a unit test.
- For anything visible, attach a screenshot or recording, and say which OS and engine you tried it on.
- New options belong in `src/config.rs` with a default that keeps current behaviour.

By contributing you agree that your contribution is licensed under the
[GNU General Public License, version 3](LICENSE), the same licence as the project.

## Releasing

Set the version in `Cargo.toml`, run `cargo build` so `Cargo.lock` follows, commit, then push a
tag of the same number:

    git tag v0.2.0 && git push origin v0.2.0

The Release workflow builds the macOS app (universal), the Linux archives (x86_64 and
aarch64) and the Windows archive (x86_64), and publishes them with their checksums.
`scripts/install.sh` and `scripts/install.ps1` always fetch the latest release.

A tag with a suffix, such as `v0.4.0-rc.1` (with `0.4.0-rc.1` in `Cargo.toml`), is published as
a pre-release: it has the same downloads, but the install scripts and the update check pass
it by.
