# Sandbox dev workflow (`argus run`)

How to run the desktop app and CLI sidecar together during development.

## Layout

| Artifact | Build output | Role |
|----------|--------------|------|
| Desktop app | `target/debug/argus` (package `argus`) | IPC server + transparent proxy |
| CLI | `target/debug/argus-cli` (package `argus-cli`) | `argus run` sidecar |
| Redirector (Windows) | `target/debug/argus-redirector-windows.exe` | WinDivert capture |
| Redirector (Linux) | `target/debug/argus-redirector-linux` | eBPF capture |
| Redirector (macOS) | `crates/redirectors/macos/` → `/Applications/Argus Redirector.app` | Network Extension capture |

The CLI and desktop **must** have different binary names so `cargo build` does not overwrite the Tauri app.

## Terminal 1 — desktop

```bash
cd argus
pnpm install          # once
cargo build --release -p argus-cli   # required before first tauri dev (bundled sidecar)
pnpm tauri dev
```

`pnpm tauri dev` runs `scripts/prepare-tauri-bundle.mjs --dev` to set the correct CLI resource path per OS.

Sign in and **enable Argus Proxy** on your bucket.

**Important:** run the desktop from source (`pnpm tauri dev`) after pulling CLI/sandbox changes. An older installed Argus build only supports library-mode IPC (`fetch_env`) and will not create sandbox sessions for `argus run`.

## Terminal 2 — build sidecars

### Windows

```powershell
cd argus
cargo build -p argus-cli
cargo build -p argus-redirector-windows
./scripts/stage-windivert.ps1
```

### Linux

```bash
cd argus
cargo build -p argus-cli -p argus-redirector-linux
```

### macOS

```bash
cd argus
cargo build -p argus-cli

# Option A — Xcode (local signed with your team)
open crates/redirectors/macos/macos-redirector.xcodeproj
# Build scheme macos-redirector (copies to /Applications/Argus Redirector.app)
export ARGUS_KEEP_REDIRECTOR=1   # CLI will not overwrite your Xcode build

# Option B — CI-style signed package (requires Apple secrets)
./scripts/build-macos-redirector.sh
mkdir -p target/debug/lib/argus
cp "crates/redirectors/macos/dist/Argus Redirector.app.tar" target/debug/lib/argus/
export ARGUS_HOME="$PWD/target/debug"
# If cargo's binary already sits under a tree with lib/argus, layout wins;
# use ARGUS_FORCE_HOME=1 to force the env path (see docs/paths.md).
```

See [packaging/macos/README.md](../packaging/macos/README.md) for App IDs and provisioning profiles.

## `.env` for your app

```env
ARGUS_BUCKET_ID=<bucket-uuid>
ARGUS_BUCKET_TOKEN=<token-from-app>
```

## Quick checks

```bash
./target/debug/argus-cli status
./target/debug/argus-cli run --dry-run -- echo hello
```

## Env injection only (no OS capture)

```bash
./target/debug/argus-cli run --no-proxy -- node app.js
```

## Full OS capture

### Windows

Stage the redirector next to the CLI, then run from a **normal** shell (not Administrator):

```powershell
mkdir target\debug\lib\argus -Force
copy target\debug\argus-redirector-windows.exe target\debug\lib\argus\
copy target\debug\WinDivert.dll target\debug\lib\argus\ -ErrorAction SilentlyContinue
copy target\debug\WinDivert64.sys target\debug\lib\argus\ -ErrorAction SilentlyContinue
$env:ARGUS_HOME = "$PWD\target\debug"
# Optional: $env:ARGUS_FORCE_HOME = "1" if an install layout would otherwise win

.\target\debug\argus-cli.exe run -- curl https://your-allowed-host.example/
```

Approve the **UAC** prompt for `argus-redirector-windows.exe`.

### Linux

```bash
mkdir -p target/debug/lib/argus
cp target/debug/argus-redirector-linux target/debug/lib/argus/
export ARGUS_HOME="$PWD/target/debug"
# If cargo's binary already sits under a tree with lib/argus, layout wins;
# use ARGUS_FORCE_HOME=1 to force the env path (see docs/paths.md).
./target/debug/argus-cli run -- curl https://your-allowed-host.example/
```

You may be prompted for **sudo**. Optional polkit: [packaging/linux/README.md](../packaging/linux/README.md).

### macOS

With `Argus Redirector.app` installed (Xcode or unpacked from tar):

```bash
export ARGUS_HOME="$PWD/target/debug"   # if using bundled tar under lib/argus/
./target/debug/argus-cli run -- curl https://your-allowed-host.example/
```

On first run, approve the System Extension in **System Settings → General → Login Items & Extensions → Network Extensions**.

## Installed layout (release)

| Platform | Redirector |
|----------|------------|
| Windows | `$ARGUS_HOME/lib/argus/argus-redirector-windows.exe` + WinDivert |
| Linux | `$ARGUS_HOME/lib/argus/argus-redirector-linux` |
| macOS | `$ARGUS_HOME/lib/argus/Argus Redirector.app.tar` → installs `/Applications/Argus Redirector.app` |

See also [run-mode.md](./run-mode.md) and [install-sidecars.md](./install-sidecars.md).
