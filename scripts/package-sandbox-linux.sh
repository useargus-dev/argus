#!/usr/bin/env bash
# Package Linux sandbox redirector for GitHub releases / install-sandbox.sh
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DIST="$ROOT/dist"
STAGE="$DIST/sandbox-linux-staging"
RELEASE="$ROOT/target/release"
ARCH="$(uname -m)"
case "$ARCH" in
  x86_64|amd64) ARCH="x86_64" ;;
  aarch64|arm64) ARCH="aarch64" ;;
esac

mkdir -p "$STAGE"
if [[ ! -x "$RELEASE/argus-redirector-linux" ]]; then
  echo "error: missing $RELEASE/argus-redirector-linux (cargo build --release -p argus-redirector-linux)" >&2
  exit 1
fi
cp "$RELEASE/argus-redirector-linux" "$STAGE/"

mkdir -p "$DIST"
ASSET="argus-sandbox-linux-${ARCH}.tar.gz"
tar -czf "${DIST}/${ASSET}" -C "$STAGE" argus-redirector-linux
echo "Created ${DIST}/${ASSET}"
