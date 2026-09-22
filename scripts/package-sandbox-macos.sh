#!/usr/bin/env bash
# Package macOS sandbox redirector asset for GitHub Releases / install-sandbox.sh
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TAR_SRC="${1:-${ROOT}/crates/redirectors/macos/dist/Argus Redirector.app.tar}"
OUT_DIR="${ROOT}/dist"
ARCH="$(uname -m)"
case "$ARCH" in
  x86_64|amd64) ARCH="x86_64" ;;
  arm64|aarch64) ARCH="aarch64" ;;
esac

if [[ ! -f "$TAR_SRC" ]]; then
  echo "error: missing ${TAR_SRC} (run scripts/build-macos-redirector.sh first)" >&2
  exit 1
fi

mkdir -p "$OUT_DIR"
STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
cp "$TAR_SRC" "$STAGE/Argus Redirector.app.tar"

ASSET="argus-sandbox-macos-${ARCH}.tar.gz"
tar -czf "${OUT_DIR}/${ASSET}" -C "$STAGE" "Argus Redirector.app.tar"
echo "Wrote ${OUT_DIR}/${ASSET}"
