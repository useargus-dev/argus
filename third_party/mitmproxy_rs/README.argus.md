# Vendored mitmproxy_rs (patched)

Upstream: https://github.com/mitmproxy/mitmproxy_rs

## Patches applied

1. **`src/packet_sources/wireguard.rs`** — `Tunn::new()` now returns `Result`; map error for `anyhow` compatibility.
2. **`argus/Cargo.toml`** — removed nested `[workspace]` so this crate can be a path dependency of the Argus workspace.
3. **`mitmproxy-linux-ebpf*` manifests** — explicit metadata (no workspace inheritance).
4. **`mitmproxy-linux-ebpf/src/main.rs`** — Argus `FLOW_PID` map uses `#[cgroup_sock_addr(connect4)]` + `SockAddrContext` (aya-ebpf 0.1.x API).
5. **`src/packet_sources/macos.rs`** — `MacosConf` takes `executable_path: PathBuf` (no hard-coded Mitmproxy app path). Unix control socket uses `/tmp/argus-XXXXXXXX/control.sock` (`0700` dir / `0600` sock). PyO3 `local_redirector` still points at Mitmproxy’s `/Applications` path after its own unpack.

**Do not build** upstream sample redirectors under `mitmproxy-linux/`, `mitmproxy-windows/`, or `mitmproxy-macos/` for Argus releases. Ship from `crates/redirectors/{linux,windows,macos}/` instead. Upstream trees remain read-only reference for patch rebases.

Used by `intercept`, `argus-redirector-linux`, `argus-redirector-windows`, and macOS `Argus Redirector.app` (see `crates/redirectors/macos/`).
