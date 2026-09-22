# Build dependencies (SQLCipher)

Argus encrypts `~/.argus/argus.db` with **SQLCipher** via `rusqlite` and the **`bundled-sqlcipher-vendored-openssl`** feature. SQLCipher and a vendored OpenSSL are compiled into the app so Windows CI and local builds do not require a system OpenSSL install.

The same setup applies to **`cargo check`**, **`pnpm tauri dev`**, and **`pnpm tauri build`**.

---

## Cargo.toml

```toml
rusqlite = { version = "0.39", features = ["bundled-sqlcipher-vendored-openssl"] }
```

Do **not** switch back to plain `bundled-sqlcipher` on Windows CI without installing OpenSSL (vcpkg) — that combination is unsupported in this tree.

---

## Windows

Vendored OpenSSL is built from source on first compile. You may need **Perl** (Strawberry Perl or Git’s Perl) on `PATH` for that first build only.

```powershell
cd src-tauri
cargo check
```

After changing SQLCipher / OpenSSL-related features:

```powershell
cd src-tauri
cargo clean
cargo check
```

End users do **not** install OpenSSL — it is linked into the release binary.

---

## macOS

- Feature: `bundled-sqlcipher-vendored-openssl` (same as other platforms).
- Install **Xcode Command Line Tools**: `xcode-select --install`

```bash
cd src-tauri && cargo check
```

---

## Linux

Install build tools (and optionally system OpenSSL headers if you experiment with non-vendored builds):

```bash
# Debian / Ubuntu
sudo apt install build-essential pkg-config libssl-dev

# Fedora
sudo dnf install gcc pkg-config openssl-devel
```

```bash
cd src-tauri && cargo check
```

Release packages link the vendored crypto; end users typically do not need a matching `libssl` for Argus’s SQLCipher path.

---

## CI

| Runner | Notes |
|--------|--------|
| `windows-latest` | Vendored OpenSSL; ensure Perl available for first OpenSSL compile |
| `macos-latest` | Xcode CLT |
| `ubuntu-latest` | `build-essential` / `pkg-config` |

---

## Troubleshooting

| Error | Fix |
|-------|-----|
| `Command 'perl' not found` (Windows, first vendored OpenSSL build) | Install Strawberry Perl or use Git Bash Perl on `PATH`, then rebuild |
| Link errors after feature change | `cargo clean` then rebuild |

---

## What does *not* need OpenSSL

Pure-Rust crates used for secrets (no SQLCipher): `argon2`, `aes-gcm`, `hkdf`, `totp-rs`, etc.
