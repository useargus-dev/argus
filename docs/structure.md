# Argus source layout

## Naming rules

| Rule | TS/React | Rust | Python |
|------|----------|------|--------|
| File basename | ≤2 words, kebab-case | ≤2 words, snake_case | ≤2 words, snake_case |
| Function | ≤3 words | ≤3 words | ≤3 words |
| Long names | Use folders for context | Use `mod` folders | Use packages |

Examples: `features/buckets/mapping/detail.tsx` (not `bucket-mapping-detail-panel.tsx`).

## Frontend (`src/`)

```
app/          bootstrap, router, guards
core/         bridge, theme, toast, secrets helpers
shared/       ui primitives, hooks, types, utils, layout shell
features/     domain UI (auth, buckets, secrets, …)
state/        Zustand stores
styles/       global CSS
```

## Backend (`src-tauri/src/`)

```
api/          Tauri command handlers (thin)
infra/        db, persistence
crypto/       encryption, kdf, totp
proxy/        local HTTPS proxy (server/, transparent, peer_relay, …)
ipc/          client SDK socket server (handler/, peer/, …)
sandbox/      sandbox sessions, gate, cache
register/     account registration flow
sessions/     pending access sessions
util/         helpers (fs, secure, biometry, process_identity adapter, …)
```

Bootstrap/tray live in `lib.rs` / `main.rs` (not a separate `app/` module).

Shared leaf crates (workspace): `argus-paths`, `argus-process`, `argus-protocol` (folder `crates/protocol`), `intercept`, `ipc-client`.

Business logic lives in `api/` handlers and `infra/db/` today; a dedicated `domain/` layer is optional future work.

## Frontend bridge

Typed Tauri invokes: [`src/core/bridge.ts`](../src/core/bridge.ts) (not `lib/tauri-bridge.ts`).

## SDKs

Published client SDKs live in **sibling repositories** (not under this tree):

- [node-argus](https://github.com/useargus-dev/node-argus) — `@useargus/node`
- [py-argus](https://github.com/useargus-dev/py-argus) — `useargus`

This repo ships the desktop app, CLI sidecar, and shared crates (`argus-paths`, `argus-process`, `argus-protocol`, `intercept`, `ipc-client`).
