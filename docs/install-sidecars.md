# Installing Argus (desktop + CLI + redirector)

GitHub releases ship **full installers** plus optional sandbox assets used by `scripts/install/install-sandbox.sh`.

| Platform | Installer | What you get |
|----------|-----------|--------------|
| Windows | `argus_*_x64-setup.exe` (NSIS) | Desktop app, `argus` CLI on system PATH, WinDivert redirector |
| Linux | `.deb` or `.rpm` | Desktop app, `/usr/local/bin/argus`, eBPF redirector |
| macOS | `.dmg` | Desktop app, CLI sidecar, `Argus Redirector.app.tar` (Network Extension) |

## Bundled layout

| Platform | CLI | Redirector | `ARGUS_HOME` |
|----------|-----|------------|--------------|
| Linux | `/usr/local/bin/argus` → `{ARGUS_HOME}/lib/argus/argus-cli` | `{ARGUS_HOME}/lib/argus/argus-redirector-linux` | `/usr/lib/argus` (set in `/etc/profile.d/argus.sh`) |
| Windows | `{ARGUS_HOME}\bin\argus.exe` (from bundled `argus-cli.exe`) | `{ARGUS_HOME}\lib\argus\argus-redirector-windows.exe` + WinDivert | `%ProgramFiles%\argus` (`ARGUS_HOME` env + registry `InstallPath`) |
| macOS | `Argus.app/Contents/MacOS/` + Resources CLI | `Contents/Resources/lib/argus/Argus Redirector.app.tar` → `/Applications/Argus Redirector.app` | `Argus.app/Contents/Resources` |

The Windows NSIS installer sets `ARGUS_HOME` (user + machine), registers **App Paths** for `argus.exe`, and drops `argus.cmd` into `%LOCALAPPDATA%\Microsoft\WindowsApps` (typically already on user Path). **It does not modify the Path environment variable.** Linux package postinst symlinks the CLI into `/usr/local/bin` and exports `ARGUS_HOME` for login shells.

## Dev / CI refresh (not always on releases)

For local sidecar refresh without reinstalling the GUI, use scripts under [argus/scripts/install/](../scripts/install/):

```bash
# Linux / macOS
curl -fsSL https://get.argus.dev/install-sandbox.sh | sh
# or from a clone:
./scripts/install/install-sandbox.sh
```

macOS asset: `argus-sandbox-macos-{arch}.tar.gz` containing `Argus Redirector.app.tar`.

Apple Developer / signing: [packaging/macos/README.md](../packaging/macos/README.md).

## Troubleshooting

| Issue | Fix |
|-------|-----|
| `IPC socket not found` | Start Argus desktop and sign in |
| `PROXY_DISABLED` | Enable proxy on bucket in Argus app |
| Linux sudo denied / no TTY | Approve sudo when prompted, configure polkit ([packaging/linux/README.md](../packaging/linux/README.md)), or use `--no-proxy` |
| Windows UAC denied | Approve the Administrator prompt for `argus-redirector-windows.exe`, or use `--no-proxy` |
| macOS System Extension denied | System Settings → General → Login Items & Extensions → Network Extensions → enable Argus Redirector |
| `Argus Redirector.app.tar` not found | Reinstall the DMG, or run `scripts/build-macos-redirector.sh` / `install-sandbox.sh` |
| `argus-redirector-linux not found` | Reinstall the `.deb`/`.rpm` bundle |
| `argus` not found after Windows install | Use `*_setup.exe` (not MSI), open a **new** terminal after install |

## Code signing

Release builds are signed in CI when signing secrets are configured. macOS requires Developer ID + Network Extension provisioning profiles for the redirector (see packaging/macos). SmartScreen on Windows requires an EV certificate for reputation.

## Version lock

CLI, redirectors, and desktop share the same release version (`CARGO_PKG_VERSION`). Mismatch may cause IPC compatibility issues — reinstall matching versions together. **Bump the Network Extension marketing version on every NE code change** or macOS will not replace an already-installed extension.
