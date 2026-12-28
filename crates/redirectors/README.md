# Argus OS redirectors

Ship **only** these trees (not the upstream samples under `third_party/mitmproxy_rs/`):

| OS | Path | Build |
|----|------|-------|
| Linux | [`linux/`](linux/) | `cargo build -p argus-redirector-linux` (eBPF via `build.rs`) |
| Windows | [`windows/`](windows/) | `cargo build -p argus-redirector-windows` + WinDivert stage scripts |
| macOS | [`macos/`](macos/) | Xcode / `scripts/build-macos-redirector.sh` → `Argus Redirector.app.tar` |

Upstream `third_party/mitmproxy_rs/mitmproxy-{linux,windows,macos}/` are **reference only** for rebasing mitmproxy_rs patches. Do not package those binaries for Argus releases.

On-disk names (unchanged):

- `argus-redirector-linux`
- `argus-redirector-windows.exe`
- `Argus Redirector.app` (helper under `/Applications`)
