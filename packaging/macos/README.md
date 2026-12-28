# macOS sandbox redirector — Apple Developer setup

Argus ships **Argus Redirector.app** (App Proxy System Extension) for `argus run` capture.

## App IDs

| Bundle ID | Capabilities |
|-----------|----------------|
| `com.useargus.dev.redirector` | Network Extension, System Extension |
| `com.useargus.dev.redirector.network-extension` | Network Extension |

Entitlement values for Developer ID distribution (not Mac App Store):

- `com.apple.developer.networking.networkextension` → `app-proxy-provider-systemextension`
- Host also: `com.apple.developer.system-extension.install`

See [TN3134](https://developer.apple.com/documentation/technotes/tn3134-network-extension-provider-deployment).

## Provisioning profiles

Create **Developer ID** profiles named:

- `Argus Redirector`
- `Argus Redirector Network` (bundle `com.useargus.dev.redirector.network-extension`)

## CI secrets

| Secret | Purpose |
|--------|---------|
| `APPLE_TEAM_ID` | Team ID |
| `APPLE_ID` | Apple ID for notarization |
| `APPLE_PASSWORD` or `APPLE_APP_PASSWORD` | App-specific password |
| `APPLE_CERTIFICATE` | Base64 `.p12` Developer ID Application |
| `APPLE_CERTIFICATE_PASSWORD` | `.p12` password |
| `APPLE_PROVISIONING_PROFILE_REDIRECTOR_APP` | Base64 host profile |
| `APPLE_PROVISIONING_PROFILE_REDIRECTOR_EXT` | Base64 extension profile |

Build: `./scripts/build-macos-redirector.sh` → `crates/redirectors/macos/dist/Argus Redirector.app.tar`.
