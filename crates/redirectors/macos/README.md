# Argus Redirector for macOS

App Proxy System Extension that redirects per-process TCP/UDP flows to the Argus CLI intercept layer for `argus run`.

Lives next to the Linux/Windows redirectors under `crates/redirectors/`. Upstream reference (unmodified branding): `third_party/mitmproxy_rs/mitmproxy-macos/`.

- `macos-redirector/`: Host app that installs the system extension and starts the transparent proxy.
- `network-extension/`: `NETransparentProxyProvider` that filters by PID / process name.
- `ipc/`: Protobuf IPC shared with `mitmproxy` (Rust) `packet_sources/macos.rs`.

## Bundle IDs

| Target | Identifier |
|--------|------------|
| Host app | `com.useargus.dev.redirector` |
| System extension | `com.useargus.dev.redirector.network-extension` |

## Runtime flow

1. Argus CLI / intercept unpacks `Argus Redirector.app.tar` into `/Applications` when stale.
2. Intercept opens a Unix socket listener and launches `Argus Redirector.app` with that path.
3. The host app activates the system extension and configures `NETransparentProxyManager`.
4. The extension opens a control channel, receives `InterceptConf`, and for matching flows opens a dedicated Unix socket to Argus (PID in handshake).
5. Argus `RelayTask` forwards TLS/TCP to the bucket transparent proxy port.

## Version bumps

**Bump `MARKETING_VERSION` / `CURRENT_PROJECT_VERSION` on every network-extension change.** macOS will not replace an installed system extension if version strings match (see [mitmproxy_rs#227](https://github.com/mitmproxy/mitmproxy_rs/pull/227)).

## Apple Developer setup

See [packaging/macos/README.md](../../../packaging/macos/README.md).

## Build

```bash
# From repo root (signed + notarized when secrets present):
./scripts/build-macos-redirector.sh

# Output: crates/redirectors/macos/dist/Argus Redirector.app.tar
```

Local Xcode: open `macos-redirector.xcodeproj`, set your team, Build. The scheme copies the app to `/Applications`. Use `ARGUS_KEEP_REDIRECTOR=1` so the CLI does not overwrite your Xcode build.
