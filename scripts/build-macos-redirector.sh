#!/usr/bin/env bash
# Build, sign, notarize, and package Argus Redirector.app for macOS sandbox capture.
#
# Required env (CI / release):
#   APPLE_TEAM_ID
#   APPLE_ID
#   APPLE_APP_PASSWORD          # app-specific password (or APPLE_PASSWORD)
#   APPLE_CERTIFICATE           # base64-encoded .p12 (or already imported in keychain)
#   APPLE_CERTIFICATE_PASSWORD  # optional if cert already in keychain
#   APPLE_PROVISIONING_PROFILE_REDIRECTOR_APP  # base64 .provisionprofile
#   APPLE_PROVISIONING_PROFILE_REDIRECTOR_EXT  # base64 .provisionprofile
#
# Output: crates/redirectors/macos/dist/Argus Redirector.app.tar
#
# Apple Developer portal:
#   App IDs: com.useargus.dev.redirector (+ System Extension + Network Extension)
#            com.useargus.dev.redirector.network-extension (Network Extension)
#   Profiles (Developer ID): "Argus Redirector", "Argus Redirector Network"
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
REDIR="${ROOT}/crates/redirectors/macos"
cd "$REDIR"

APP_NAME="Argus Redirector"
TAR_NAME="${APP_NAME}.app.tar"
DIST_DIR="${REDIR}/dist"
BUILD_DIR="${REDIR}/build"

require_env() {
  local name="$1"
  if [[ -z "${!name:-}" ]]; then
    echo "error: ${name} is required to build a signed Argus Redirector" >&2
    exit 1
  fi
}

require_env APPLE_TEAM_ID
require_env APPLE_ID
APPLE_APP_PASSWORD="${APPLE_APP_PASSWORD:-${APPLE_PASSWORD:-}}"
require_env APPLE_APP_PASSWORD
require_env APPLE_PROVISIONING_PROFILE_REDIRECTOR_APP
require_env APPLE_PROVISIONING_PROFILE_REDIRECTOR_EXT

# Install provisioning profiles under their UUIDs (required for xcodebuild lookup)
PROFILES_DIR="${HOME}/Library/MobileDevice/Provisioning Profiles"
mkdir -p "$PROFILES_DIR"
install_profile() {
  local b64="$1"
  local tmp uuid
  tmp="$(mktemp)"
  echo -n "$b64" | base64 --decode > "$tmp"
  uuid="$(security cms -D -i "$tmp" | plutil -extract UUID raw -o - -)"
  mv "$tmp" "${PROFILES_DIR}/${uuid}.provisionprofile"
  echo "Installed provisioning profile ${uuid}"
}
install_profile "$APPLE_PROVISIONING_PROFILE_REDIRECTOR_APP"
install_profile "$APPLE_PROVISIONING_PROFILE_REDIRECTOR_EXT"

# Keychain: use existing default if cert already imported (release.yml), else import
KEYCHAIN_PATH="${RUNNER_TEMP:-/tmp}/argus-redirector-signing.keychain-db"
KEYCHAIN_PASS="${ARGUS_KEYCHAIN_PASSWORD:-$(openssl rand -base64 24)}"
XCODE_EXTRA=()

if [[ -n "${APPLE_CERTIFICATE:-}" ]]; then
  security create-keychain -p "$KEYCHAIN_PASS" "$KEYCHAIN_PATH" || true
  security set-keychain-settings -lut 21600 "$KEYCHAIN_PATH"
  security unlock-keychain -p "$KEYCHAIN_PASS" "$KEYCHAIN_PATH"
  CERT_FILE="$(mktemp)"
  echo -n "$APPLE_CERTIFICATE" | base64 --decode > "$CERT_FILE"
  security import "$CERT_FILE" -k "$KEYCHAIN_PATH" -P "${APPLE_CERTIFICATE_PASSWORD:-}" -A -T /usr/bin/codesign -T /usr/bin/security
  rm -f "$CERT_FILE"
  security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$KEYCHAIN_PASS" "$KEYCHAIN_PATH" >/dev/null
  security list-keychain -s "$KEYCHAIN_PATH" $(security list-keychain -d user | tr -d '"')
  XCODE_EXTRA+=(OTHER_CODE_SIGN_FLAGS="--keychain ${KEYCHAIN_PATH}")
else
  echo "APPLE_CERTIFICATE unset; using identities already in the default keychain"
  KEYCHAIN_PATH=""
fi

rm -rf "$BUILD_DIR" "$DIST_DIR"
mkdir -p "$BUILD_DIR" "$DIST_DIR"

# Keep tracked Xcode sources team-agnostic: inject team into a temp export
# plist and temporarily into the pbxproj (restored on exit). Do NOT pass
# DEVELOPMENT_TEAM[sdk=macosx*] on the xcodebuild argv — brackets are misparsed
# into team id "macosx*]=…".
EXPORT_OPTIONS="${BUILD_DIR}/ExportOptions.plist"
sed "s/APPLE_TEAM_ID_PLACEHOLDER/${APPLE_TEAM_ID}/g" ExportOptions.plist > "$EXPORT_OPTIONS"

PBXPROJ="macos-redirector.xcodeproj/project.pbxproj"
PBXPROJ_BAK="$(mktemp)"
cp "$PBXPROJ" "$PBXPROJ_BAK"
restore_pbxproj() {
  if [[ -f "$PBXPROJ_BAK" ]]; then
    cp "$PBXPROJ_BAK" "$PBXPROJ"
    rm -f "$PBXPROJ_BAK"
  fi
}
trap restore_pbxproj EXIT
sed -i.bak "s/APPLE_TEAM_ID_PLACEHOLDER/${APPLE_TEAM_ID}/g" "$PBXPROJ"
rm -f "${PBXPROJ}.bak"

xcodebuild \
  -scheme macos-redirector \
  -archivePath "${BUILD_DIR}/macos-redirector.xcarchive" \
  ${XCODE_EXTRA[@]+"${XCODE_EXTRA[@]}"} \
  archive

xcodebuild \
  -exportArchive \
  -archivePath "${BUILD_DIR}/macos-redirector.xcarchive" \
  -exportOptionsPlist "$EXPORT_OPTIONS" \
  -exportPath "$BUILD_DIR"

restore_pbxproj
trap - EXIT

APP_PATH="${BUILD_DIR}/${APP_NAME}.app"
if [[ ! -d "$APP_PATH" ]]; then
  echo "error: expected ${APP_PATH} after export" >&2
  ls -la "$BUILD_DIR" >&2 || true
  exit 1
fi

# Notarize
NOTARY_KEYCHAIN_ARGS=()
if [[ -n "$KEYCHAIN_PATH" ]]; then
  NOTARY_KEYCHAIN_ARGS=(--keychain "$KEYCHAIN_PATH")
fi

xcrun notarytool store-credentials "AC_PASSWORD" \
  ${NOTARY_KEYCHAIN_ARGS[@]+"${NOTARY_KEYCHAIN_ARGS[@]}"} \
  --apple-id "$APPLE_ID" \
  --team-id "$APPLE_TEAM_ID" \
  --password "$APPLE_APP_PASSWORD"

ZIP_PATH="${BUILD_DIR}/${APP_NAME}.zip"
ditto -c -k --keepParent "$APP_PATH" "$ZIP_PATH"

xcrun notarytool submit "$ZIP_PATH" \
  ${NOTARY_KEYCHAIN_ARGS[@]+"${NOTARY_KEYCHAIN_ARGS[@]}"} \
  --keychain-profile "AC_PASSWORD" \
  --wait

xcrun stapler staple "$APP_PATH"

tar --create --file "${DIST_DIR}/${TAR_NAME}" --cd "$BUILD_DIR" "${APP_NAME}.app"

# Stage into target layout for Tauri bundling when run from CI
STAGE_DIR="${ROOT}/target/release/lib/argus"
mkdir -p "$STAGE_DIR"
cp "${DIST_DIR}/${TAR_NAME}" "${STAGE_DIR}/${TAR_NAME}"

echo "Built: ${DIST_DIR}/${TAR_NAME}"
echo "Staged: ${STAGE_DIR}/${TAR_NAME}"
