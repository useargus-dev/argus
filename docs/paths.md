# Argus install paths vs runtime data

Argus uses two different directory concepts:

## Install home — sidecars (`argus_home()`)

Resolved by the shared `argus-paths` crate (CLI and desktop):

1. **Install layout** next to the running binary (or Windows `InstallPath` registry / macOS `…/Contents/Resources` when `lib/argus` exists) — **preferred**.
2. Else a validated **`ARGUS_HOME`** env dir (owned by current user or root; not world-writable on Unix).
3. Else platform fallbacks (`/usr/lib/argus`, `%ProgramFiles%\argus`, `/Applications/Argus.app/Contents/Resources`, …).

If both an install layout and `ARGUS_HOME` are set and they differ, the **layout wins**. Set `ARGUS_FORCE_HOME=1` to force a valid `ARGUS_HOME` (tests / advanced overrides). `argus run --dry-run` prints **Install home** (resolved path); it notes when the env var was ignored.

| Path | Contents |
|------|----------|
| `{home}/lib/argus/argus-cli` | CLI sidecar (`argus run`, Unix) |
| `{home}/lib/argus/argus-cli.exe` | CLI sidecar (`argus run`, Windows) |
| `{home}/lib/argus/argus-redirector-windows.exe` | WinDivert redirector (Windows) |
| `{home}/lib/argus/argus-redirector-linux` | eBPF redirector (Linux) |
| `{home}/lib/argus/Argus Redirector.app.tar` | macOS NE helper package |

Linux packages install under `/usr/lib/argus`; Windows per-machine NSIS under `%ProgramFiles%\argus`; macOS DMG under `Argus.app/Contents/Resources`. Installers may also set `ARGUS_HOME` for shells. The CLI on PATH is `/usr/local/bin/argus` (Linux) or `{home}\bin\argus.exe` (Windows).

Dev: stage `lib/argus/` under `target/debug` (or `target/release`) beside the CLI so layout discovery works without env.

## `~/.argus` / `ARGUS_DATA_DIR` — runtime data

Resolved by shared `argus_paths::argus_data_dir()` (desktop and CLI):

1. **`ARGUS_DATA_DIR`** env if set and valid (non-empty; if the path already exists it must be a directory owned by the current user or root and not world-writable on Unix). Invalid overrides are ignored with a warning.
2. Else `~/.argus` (or `./.argus` if home cannot be resolved).

A not-yet-created override is allowed; the desktop creates and hardens it. Unlike install `ARGUS_HOME`, Windows does **not** reject TEMP for the data dir (test harness / `reset_db`).

| Path | Contents |
|------|----------|
| `argus.sock` (Unix) | Desktop IPC |
| `\\.\pipe\argus-{sessionId}` (Windows; legacy fallback `\\.\pipe\argus`) | Desktop IPC |
| `ca-bundle.pem` | MITM CA bundle for sandbox children |
| `capture-trace.log` | Optional capture debug trail (`ARGUS_CAPTURE_LOG=1`) |
| SQLCipher DB | Buckets, grants, sandbox sessions |

The CLI connects to IPC in the data dir but loads redirectors from the resolved install home.
