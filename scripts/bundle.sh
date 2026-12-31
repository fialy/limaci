#!/usr/bin/env bash
# Build a minimal macOS .app bundle so SFSpeechRecognizer and the camera
# can prompt for microphone, speech-recognition and camera permissions. Running the raw target
# binary via `cargo run` won't trigger consent — macOS only shows the
# prompt for code hosted inside a signed bundle with the right Info.plist
# keys.
#
# Usage:
#   scripts/bundle.sh [--release]     # build and open the .app
#
# Output: target/bundle/Limaci.app

set -euo pipefail

# Left from building Limaci Test (test-copy.sh), it would make this app a
# test copy.
unset LIMACI_TEST_COPY

# While a Mac still uses the old ID, no build is made from this tree by
# mistake. The public build sets LIMACI_NEW_ID=yes. The public copy of the
# code has no such Mac: there, nothing stops. It's known as build.rs knows
# it, by the server's crate missing from the repository at $1.
new_id_only_when_asked() {
  [[ -f "$1/crates/server/Cargo.toml" ]] || return 0
  if [[ "${LIMACI_NEW_ID:-}" != "yes" ]]; then
    echo "bundle: stopped, nothing was built. This tree has the new app ID (com.limaci.mac)." >&2
    echo "The Mac that still uses the old ID gets its update from the branch last-with-todays-ids." >&2
    echo "For the public build only: set LIMACI_NEW_ID=yes." >&2
    return 1
  fi
}
new_id_only_when_asked "$(dirname "$0")/.."

echo "bundle: the app opens when it's built, with the notes in ~/Library/Application Support/learning-skills-app."
echo "bundle: an installed Limaci uses the same notes. If it's open, quit it first, or this one closes again."

PROFILE="debug"
if [[ "${1:-}" == "--release" ]]; then
  PROFILE="release"
fi

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
APP_DIR="$REPO_ROOT/target/bundle/Limaci.app"
BIN_SRC="$REPO_ROOT/target/$PROFILE/learning-skills-app"

cd "$REPO_ROOT"
if [[ "$PROFILE" == "release" ]]; then
  cargo build --release
else
  cargo build
fi

rm -rf "$APP_DIR"
mkdir -p "$APP_DIR/Contents/MacOS"
mkdir -p "$APP_DIR/Contents/Resources"
cp "$BIN_SRC" "$APP_DIR/Contents/MacOS/learning-skills-app"

cat > "$APP_DIR/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Limaci</string>
  <key>CFBundleDisplayName</key><string>Limaci</string>
  <key>CFBundleExecutable</key><string>learning-skills-app</string>
  <key>CFBundleIdentifier</key><string>com.limaci.mac</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>1.0.0</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>LSMinimumSystemVersion</key><string>13.3</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSMicrophoneUsageDescription</key>
  <string>To dictate text into your notes.</string>
  <key>NSSpeechRecognitionUsageDescription</key>
  <string>To turn your dictation into text.</string>
  <key>NSCameraUsageDescription</key>
  <string>To take photos for your notes.</string>
  <key>NSLocalNetworkUsageDescription</key>
  <string>Limaci uses your local network to sync with your iPhone.</string>
  <key>NSBonjourServices</key>
  <array><string>_lskills._tcp</string></array>
  <!-- A pack page's "Open in Limaci": robora://pack/<id> (crates/packs/src/link.rs). -->
  <key>CFBundleURLTypes</key>
  <array><dict>
    <key>CFBundleURLName</key><string>com.limaci.mac</string>
    <key>CFBundleURLSchemes</key><array><string>robora</string></array>
  </dict></array>
</dict>
</plist>
PLIST

# Ad-hoc sign so macOS lets the bundle hold TCC consent across launches.
# A real distribution signs with a Developer ID instead.
codesign --force --sign - "$APP_DIR" >/dev/null

echo "built: $APP_DIR"
open "$APP_DIR"
