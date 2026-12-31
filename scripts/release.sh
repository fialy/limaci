#!/usr/bin/env bash
# The release build of the Mac app: a .app and a .dmg for testers.
#
#   scripts/release.sh               # build, bundle, sign ad-hoc, make the .dmg
#   scripts/release.sh --notarize    # also notarize and staple (owner only)
#
# Output: target/release-bundle/Limaci.app and
#         target/release-bundle/Limaci-<version>-<build>.dmg
# (target/ is CARGO_TARGET_DIR when that's set).
# It opens nothing.
#
# The version is Cargo.toml's (CFBundleShortVersionString). The build
# number (CFBundleVersion) is LSKILLS_BUILD if set, else the commit count.
#
# OWNER STEPS (they need the Apple Developer account; nothing secret is in
# the repo or on a command line):
#   1. Install the "Developer ID Application" certificate in the login
#      Keychain (Xcode > Settings > Accounts > Manage Certificates).
#   2. Once, store the notarizing login in the Keychain:
#        xcrun notarytool store-credentials lskills-notary \
#          --apple-id <you> --team-id <TEAMID>
#      (it asks for an app-specific password itself).
#   3. Then:
#        LSKILLS_SIGN_IDENTITY="Developer ID Application: <Name> (<TEAMID>)" \
#        LSKILLS_NOTARY_PROFILE=lskills-notary scripts/release.sh --notarize
#
# Without LSKILLS_SIGN_IDENTITY it signs ad-hoc: fine on this Mac, but
# other Macs' Gatekeeper refuses it.

set -euo pipefail

# Left from building Limaci Test (test-copy.sh), it would make this app a
# test copy.
unset LIMACI_TEST_COPY

# The binary's file name (cargo's), which the bundle runs.
APP_NAME="learning-skills-app"
# The name people see: the .app, the Dock, the .dmg (owner, 2026-12-28).
DISPLAY_NAME="Limaci"
# The app's ID (owner, 2026-12-29), for good.
BUNDLE_ID="com.limaci.mac"
# 13: the speech part (crates/speech/build.rs) is built for it.
# 13.3: whisper.cpp uses the Accelerate functions that came with it.
MIN_MACOS="13.3"

# The [package] version in Cargo.toml at $1.
version_from_cargo() {
  awk '
    /^\[/ { in_pkg = ($0 == "[package]") }
    in_pkg && /^version[[:space:]]*=/ {
      gsub(/^version[[:space:]]*=[[:space:]]*"|".*$/, ""); print; exit
    }' "$1"
}

# LSKILLS_BUILD if set (digits only), else the number of commits.
build_number() {
  local n="${LSKILLS_BUILD:-}"
  if [[ -z "$n" ]]; then
    n="$(git -C "$(dirname "${BASH_SOURCE[0]}")/.." rev-list --count HEAD)"
  fi
  if [[ ! "$n" =~ ^[0-9]+$ ]]; then
    echo "release: the build number must be digits, got '$n'" >&2
    return 1
  fi
  echo "$n"
}

# Info.plist at $1 for version $2, build $3.
write_info_plist() {
  cat > "$1" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>$DISPLAY_NAME</string>
  <key>CFBundleDisplayName</key><string>$DISPLAY_NAME</string>
  <key>CFBundleExecutable</key><string>$APP_NAME</string>
  <key>CFBundleIdentifier</key><string>$BUNDLE_ID</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundleShortVersionString</key><string>$2</string>
  <key>CFBundleVersion</key><string>$3</string>
  <key>LSMinimumSystemVersion</key><string>$MIN_MACOS</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSMicrophoneUsageDescription</key>
  <string>To dictate text into your notes.</string>
  <key>NSSpeechRecognitionUsageDescription</key>
  <string>To turn your dictation into text.</string>
  <key>NSCameraUsageDescription</key>
  <string>To take photos for your notes.</string>
  <key>NSLocalNetworkUsageDescription</key>
  <string>$DISPLAY_NAME uses your local network to sync with your iPhone.</string>
  <key>NSBonjourServices</key>
  <array><string>_lskills._tcp</string></array>
  <!-- A pack page's "Open in Limaci": robora://pack/<id> (crates/packs/src/link.rs). -->
  <key>CFBundleURLTypes</key>
  <array><dict>
    <key>CFBundleURLName</key><string>$BUNDLE_ID</string>
    <key>CFBundleURLSchemes</key><array><string>robora</string></array>
  </dict></array>
</dict>
</plist>
PLIST
}

# The app's icon (assets/AppIcon.icns, from repo $1) into the .app at $2.
put_icon() {
  cp "$1/assets/AppIcon.icns" "$2/Contents/Resources/AppIcon.icns"
}

# The hardened runtime's entitlements at $1: the microphone (dictation,
# live voice) and the camera. Nothing else is asked for.
write_entitlements() {
  cat > "$1" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>com.apple.security.device.audio-input</key><true/>
  <key>com.apple.security.device.camera</key><true/>
</dict>
</plist>
PLIST
}

# $1 = 1 when notarizing: that needs both the identity and the profile.
check_apple_settings() {
  if [[ "$1" == 1 ]]; then
    if [[ -z "${LSKILLS_SIGN_IDENTITY:-}" ]]; then
      echo "release: --notarize needs LSKILLS_SIGN_IDENTITY (a Developer ID Application certificate)" >&2
      return 1
    fi
    if [[ -z "${LSKILLS_NOTARY_PROFILE:-}" ]]; then
      echo "release: --notarize needs LSKILLS_NOTARY_PROFILE (xcrun notarytool store-credentials)" >&2
      return 1
    fi
  fi
}

# The licence notices (scripts/notices.py, run as $1) into the .app at
# $2: Contents/Resources/Licences.txt, which Settings › About opens. It
# stops the release at a licence off the checked list, or one without
# its text.
write_notices() {
  local out="$2/Contents/Resources/Licences.txt"
  if ! python3 "$1" "$out"; then
    echo "release: the licence notices couldn't be written (above)" >&2
    return 1
  fi
  if [[ ! -s "$out" ]]; then
    echo "release: the licence notices are missing from the bundle" >&2
    return 1
  fi
}

# $1 = 1 when notarizing (a build for testers): the feedback address in
# $2 (src/feedback.rs) has to be a real one, not the `.invalid`
# placeholder. The owner's own builds and the first tester's go without.
check_feedback_address() {
  [[ "$1" == 1 ]] || return 0
  local address
  address="$(sed -n 's/^pub const FEEDBACK_ADDRESS: &str = "\(.*\)";$/\1/p' "$2")"
  if [[ -z "$address" || "$address" == *.invalid ]]; then
    echo "release: --notarize needs the feedback address in src/feedback.rs (FEEDBACK_ADDRESS is still the placeholder)" >&2
    return 1
  fi
}

# Sign $1 with the identity (hardened runtime, entitlements $2; a
# timestamp for a Developer ID, which notarizing needs, none for an Apple
# Development one, so his own builds sign offline), or ad-hoc without one.
sign() {
  if [[ "${LSKILLS_SIGN_IDENTITY:-}" == "Apple Development: "* ]]; then
    codesign --force --options runtime --timestamp=none \
      ${2:+--entitlements "$2"} --sign "$LSKILLS_SIGN_IDENTITY" "$1"
  elif [[ -n "${LSKILLS_SIGN_IDENTITY:-}" ]]; then
    codesign --force --options runtime --timestamp \
      ${2:+--entitlements "$2"} --sign "$LSKILLS_SIGN_IDENTITY" "$1"
  else
    codesign --force ${2:+--entitlements "$2"} --sign - "$1"
  fi
}

# The compilers write the paths of the source files into the program, for its
# crash reports. Without the builder's home folder, and so their name.
hide_home() {
  export RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }--remap-path-prefix=$HOME=~"
  export CFLAGS="${CFLAGS:+$CFLAGS }-ffile-prefix-map=$HOME=~"
  export CXXFLAGS="${CXXFLAGS:+$CXXFLAGS }-ffile-prefix-map=$HOME=~"
}

# Where cargo builds the release, for the target folder $1: not in the home
# folder, as the Metal compiler writes its whole path into the shaders. Only
# a folder of this user's own.
build_dir() {
  case "$1/" in "$HOME"/*) ;; *) echo "$1"; return ;; esac
  local dir="${LIMACI_BUILD_DIR:-/private/tmp/limaci-release}"
  mkdir -m 700 "$dir" 2>/dev/null || true
  if [[ ! -d "$dir" || -L "$dir" || ! -O "$dir" ]]; then
    echo "release: $dir can't be used to build in" >&2
    return 1
  fi
  echo "$dir"
}

# Stops when a C library that cargo built in $1 is for a newer macOS than
# MIN_MACOS: made for this Mac's own, whisper.cpp needs what older ones
# don't have, and the app wouldn't even start there.
check_min_macos() {
  local lib v all bad="" n=0
  while IFS= read -r -d '' lib; do
    all="$(set -o pipefail; otool -l "$lib" | awk '$1 == "minos" { print $2 }' | sort -u)" && [[ -n "$all" ]] || bad+="$lib (can't tell) "
    n=$((n + 1))
    for v in $all; do
      if [[ "$(printf '%s\n%s\n' "$v" "$MIN_MACOS" | sort -V | tail -1)" != "$MIN_MACOS" ]]; then
        bad+="$lib ($v) "
      fi
    done
  done < <(find "$1/release/build" -name '*.a' -print0)
  if [[ "$n" == 0 ]]; then
    echo "release: no C libraries in $1/release/build to look at" >&2
    return 1
  fi
  if [[ -n "$bad" ]]; then
    echo "release: built for a newer macOS than $MIN_MACOS (remove $1/release and build again): $bad" >&2
    return 1
  fi
}

# Stops when a file in the .app at $1 still has the home folder's path.
check_no_home() {
  local found rc=0
  found="$(LC_ALL=C grep -rlaF -- "$HOME" "$1")" || rc=$?
  # (1: looked, and found nothing. Anything else isn't a yes.)
  if [[ "$rc" != 1 ]]; then
    echo "release: your home folder's path is in the app, or it couldn't be looked through: $found" >&2
    return 1
  fi
}

# Stops when the .dmg at $1 is too big for where the website is kept:
# 25 MiB a file (Cloudflare Pages).
check_size() {
  if (( $(stat -f %z "$1") >= 25 * 1024 * 1024 )); then
    echo "release: $1 is 25 MiB or more, too big for the website" >&2
    return 1
  fi
}

# The .dmg at $2 for the .app at $1, its volume named $3: the app and a
# link to /Applications to drag it onto. Its staging folder goes, also
# when hdiutil fails. LZMA (macOS 10.15 and later): a third smaller.
make_dmg() {
  local stage rc=0
  stage="$(mktemp -d)"
  cp -R "$1" "$stage/" && ln -s /Applications "$stage/Applications" &&
    hdiutil create -quiet -volname "$3" -srcfolder "$stage" -ov -format ULMO "$2" || rc=$?
  rm -rf "$stage"
  return "$rc"
}

# The options: sets `notarize` (1 or 0), or refuses them.
parse_args() {
  notarize=0
  for arg in "$@"; do
    case "$arg" in
      --notarize) notarize=1 ;;
      *) echo "usage: scripts/release.sh [--notarize]" >&2; return 2 ;;
    esac
  done
}

# Where cargo builds, for the repository at $1.
target_dir() {
  echo "${CARGO_TARGET_DIR:-$1/target}"
}

# While a Mac still uses the old ID, no build is made from this tree by
# mistake. The public build sets LIMACI_NEW_ID=yes. The public copy of the
# code has no such Mac: there, nothing stops. It's known as build.rs knows
# it, by the server's crate missing from the repository at $1.
new_id_only_when_asked() {
  [[ -f "$1/crates/server/Cargo.toml" ]] || return 0
  if [[ "${LIMACI_NEW_ID:-}" != "yes" ]]; then
    echo "release: stopped, nothing was built. This tree has the new app ID (com.limaci.mac)." >&2
    echo "The Mac that still uses the old ID gets its update from the branch last-with-todays-ids." >&2
    echo "For the public build only: set LIMACI_NEW_ID=yes." >&2
    return 1
  fi
}

main() {
  new_id_only_when_asked "$(dirname "${BASH_SOURCE[0]}")/.." || return 1
  local notarize
  parse_args "$@" || exit $?
  check_apple_settings "$notarize"

  local root target built out version build app dmg ent
  root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
  check_feedback_address "$notarize" "$root/src/feedback.rs"

  target="$(target_dir "$root")"
  out="$target/release-bundle"
  version="$(version_from_cargo "$root/Cargo.toml")"
  build="$(build_number)"
  app="$out/$DISPLAY_NAME.app"
  dmg="$out/$DISPLAY_NAME-$version-$build.dmg"
  echo "release: $DISPLAY_NAME $version ($build)"

  hide_home
  export MACOSX_DEPLOYMENT_TARGET="$MIN_MACOS"
  built="$(build_dir "$target")"
  (cd "$root" && CARGO_TARGET_DIR="$built" cargo build --release --bin "$APP_NAME")
  check_min_macos "$built"

  rm -rf "$app" "$dmg"
  mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
  cp "$built/release/$APP_NAME" "$app/Contents/MacOS/$APP_NAME"
  write_info_plist "$app/Contents/Info.plist" "$version" "$build"
  put_icon "$root" "$app"
  write_notices "$root/scripts/notices.py" "$app"
  ent="$out/app.entitlements"
  write_entitlements "$ent"
  check_no_home "$app"
  sign "$app" "$ent"
  codesign --verify --strict "$app"

  make_dmg "$app" "$dmg" "$DISPLAY_NAME"
  check_size "$dmg"
  if [[ -n "${LSKILLS_SIGN_IDENTITY:-}" ]]; then
    sign "$dmg" ""
  fi

  if [[ "$notarize" == 1 ]]; then
    # OWNER STEP: sends the .dmg to Apple and waits (a few minutes).
    xcrun notarytool submit "$dmg" --keychain-profile "$LSKILLS_NOTARY_PROFILE" --wait
    xcrun stapler staple "$dmg"
    spctl --assess --type open --context context:primary-signature --verbose "$dmg"
  elif [[ -z "${LSKILLS_SIGN_IDENTITY:-}" ]]; then
    echo "release: signed ad-hoc; for testers, the owner signs and notarizes (see the top of this script)"
  fi
  echo "release: $app"
  echo "release: $dmg"
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  main "$@"
fi
