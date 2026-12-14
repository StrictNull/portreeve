# Engines

Portreeve talks to Docker Engine, Moby (Rancher Desktop), Colima and remote engines over the
Docker Engine API, and can run several of them side by side. If you have no engine yet, it sets
one up: [Colima](#colima) on macOS and Linux, [Docker Engine in WSL](#windows) on Windows.

## How engines are found

Portreeve looks for each engine's socket in its usual places. Colima is the default; if it is
not running, the next engine that is gets used.

Switch engines from the card at the bottom of the sidebar. Add more in Settings → Engines or in
the [config file](/docs/configuration).

<Screenshot name="settings" alt="Settings: engines and appearance" />

## Adding engines in the config file

Each engine is an `[[engine]]` table with a name and a kind. Leave `host` out to let Portreeve
find the socket itself.

```toml
[[engine]]
name = "Docker Engine"
kind = "docker"            # or "moby" / "colima" / "wsl" / "remote"
# host = "unix:///var/run/docker.sock"   # omit to auto-discover
```

## Remote engines

A remote engine is reached over SSH or TCP. For TLS, `cert_path` names a folder with `ca.pem`,
`cert.pem` and `key.pem`.

```toml
[[engine]]
name = "build01"
kind = "remote"
host = "ssh://deploy@build01"      # or tcp://build01:2376
# cert_path = "~/.docker/build01"  # ca.pem, cert.pem, key.pem for TLS
```

Remote engines are never used as an automatic fallback.

## Colima

If Colima is not installed, Settings → Engines offers to set it up:

- On macOS, and on Linux with Homebrew, that runs `brew install colima` (plus the `docker` CLI
  if missing).
- On Linux without Homebrew it downloads the Colima and Lima release binaries into `~/.local`.
  QEMU has to be installed from your distribution first.

It then runs `colima start --activate=false`, which leaves your current `docker` CLI context
untouched.

## Windows

### Docker Engine in WSL

Docker Desktop is not needed. Settings → Engines offers to set up an engine in WSL, and shows
each step before it runs:

- It downloads Alpine Linux from `dl-cdn.alpinelinux.org`, checks it against Alpine's
  checksum, and imports it as a WSL distribution named `portreeve`, kept in
  `%LOCALAPPDATA%\Portreeve\engine`.
- It installs Alpine's `docker` and `docker-cli-compose` packages in it.
- It starts Docker Engine there. The engine keeps running when Portreeve is closed, until you
  stop it in Settings → Engines; containers with a restart policy come back with it.

WSL 2 has to be there first. `wsl --install --no-distribution` installs it; that asks for
administrator rights, and Windows may need a restart. A recent WSL is best: `wsl --update`.

Portreeve reaches the engine through `wsl.exe`, so no network port is opened for it. Ports that
containers publish are reachable at `localhost`, as WSL forwards them.

The engine is Linux, so paths are Linux paths. Windows drives are under `/mnt`: a volume typed
as `C:\data:/data` is mounted from `/mnt/c/data`, and a Compose file is run inside the
distribution, from its own folder, so its relative paths work.

To remove the engine with all its containers, images and volumes, stop it and run
`wsl --unregister portreeve`.

### Docker in your own distribution

An engine in any WSL distribution that has docker installed and running can be added with a
`wsl://` address:

```toml
[[engine]]
name = "Ubuntu"
kind = "docker"
host = "wsl://Ubuntu"
```

Your user in that distribution has to be allowed to use docker.

### Docker Desktop and Rancher Desktop

Both serve the named pipe `npipe:////./pipe/docker_engine`, which the "Docker Engine" profile
finds on its own.

Colima does not run on Windows, and remote engines can be reached over `tcp://` but not yet
`ssh://`.

## Importing from another engine

Settings → Engines → "Import from another engine" copies everything from another running engine
into the connected one. Existing items are kept, nothing is removed from the source, and
containers arrive stopped.

The same is available [without a window](/docs/command-line#import):

```sh
portreeve --import Moby Colima
```
