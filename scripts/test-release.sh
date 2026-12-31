#!/usr/bin/env bash
# Checks for scripts/release.sh, without building anything: the version
# and build number, the Info.plist and entitlements it writes, and the
# rules (nothing opened, no secrets taken as arguments, the Apple steps
# only with the owner's settings).
#
# Usage: scripts/test-release.sh

set -uo pipefail

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SCRIPT="$REPO_ROOT/scripts/release.sh"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
fails=0
pass() { echo "ok    $1"; }
fail() { echo "FAIL  $1"; fails=$((fails + 1)); }
check() { if eval "$2"; then pass "$1"; else fail "$1"; fi; }

if [[ ! -f "$SCRIPT" ]]; then
  echo "FAIL  scripts/release.sh is missing"
  exit 1
fi
# shellcheck source=release.sh
source "$SCRIPT"

# Until the switch: nothing is built from this tree unless asked for.
# Only in the whole repository: the public copy, without the server's
# crate, builds for anyone. Both scripts run here as copies in made-up
# repositories, with a cargo that only says it was asked, and stops.
mkdir -p "$TMP/whole/crates/server" "$TMP/whole/scripts" "$TMP/public/crates/core" "$TMP/public/scripts" "$TMP/bin"
touch "$TMP/whole/crates/server/Cargo.toml" "$TMP/public/crates/core/Cargo.toml"
printf '#!/bin/sh\necho "cargo was asked"\nexit 9\n' > "$TMP/bin/cargo"
printf '#!/bin/sh\necho "something was opened"\n' > "$TMP/bin/open"
chmod +x "$TMP/bin/cargo" "$TMP/bin/open"
for r in whole public; do
  cp "$SCRIPT" "$REPO_ROOT/scripts/bundle.sh" "$TMP/$r/scripts/"
  printf '[package]\nversion = "1.2.3"\n' > "$TMP/$r/Cargo.toml"
done
# What script $2 says in repository $1, with LIMACI_NEW_ID as $3.
says() { (cd "$TMP" && PATH="$TMP/bin:$PATH" LIMACI_NEW_ID="$3" LSKILLS_BUILD=1 CARGO_TARGET_DIR="$TMP/$1/target" bash "$TMP/$1/scripts/$2" 2>&1); }
for s in release.sh bundle.sh; do
  code=0; out="$(says whole "$s" "")" || code=$?
  check "$s refuses the new ID in the whole repository" '[[ $code -eq 1 && "$out" == *"stopped, nothing was built"* && "$out" != *"cargo was asked"* ]]'
  code=0; out="$(says whole "$s" yes)" || code=$?
  check "$s builds there when asked for" '[[ $code -eq 9 && "$out" == *"cargo was asked"* ]]'
  code=0; out="$(says public "$s" "")" || code=$?
  check "$s builds in the public copy, with no word of our branches" '[[ $code -eq 9 && "$out" == *"cargo was asked"* && "$out" != *stopped* && "$out" != *last-with* && "$out" != *LIMACI_NEW_ID* ]]'
done
check "bundle.sh says first that an installed Limaci has the same notes" '[[ "$out" == *"uses the same notes."*"quit it first, or this one closes again."*"cargo was asked"* && "$out" != *"something was opened"* ]]'
check "and does nothing before that" '[[ "$(awk "/^main\(\)/{getline; print; exit}" "$SCRIPT")" == *new_id_only_when_asked* ]]'
gate=$(grep -n "^new_id_only_when_asked " "$REPO_ROOT/scripts/bundle.sh" | head -1 | cut -d: -f1 || true)
build=$(grep -n "cargo build" "$REPO_ROOT/scripts/bundle.sh" | head -1 | cut -d: -f1 || true)
check "bundle.sh refuses it too, before it builds" '[[ -n "$gate" && -n "$build" && "$gate" -lt "$build" ]]'

# A value left from building Limaci Test (scripts/test-copy.sh) would make
# this app a test copy too: neither script passes it on to cargo.
check "no build is a test copy by a value left behind" '[[ -z "$(LIMACI_TEST_COPY=com.limaci.mac.test bash -c "source \"$SCRIPT\"; printenv LIMACI_TEST_COPY")" ]]'
left=$(grep -n "^unset LIMACI_TEST_COPY$" "$REPO_ROOT/scripts/bundle.sh" | head -1 | cut -d: -f1 || true)
check "nor bundle.sh's, before it builds" '[[ -n "$left" && -n "$build" && "$left" -lt "$build" ]]'

# The version is the package's, not a dependency's further down.
cat > "$TMP/Cargo.toml" <<'EOF'
[package]
name = "learning-skills-app"
version = "1.2.3"

[dependencies]
serde = { version = "9.9.9" }
version = "0.0.1"
EOF
check "the version comes from [package] in Cargo.toml" '[[ "$(version_from_cargo "$TMP/Cargo.toml")" == "1.2.3" ]]'
check "the real Cargo.toml gives a version" '[[ "$(version_from_cargo "$REPO_ROOT/Cargo.toml")" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]'
check "bundle.sh writes the same one" 'grep -q "CFBundleShortVersionString</key><string>$(version_from_cargo "$REPO_ROOT/Cargo.toml")<" "$REPO_ROOT/scripts/bundle.sh"'

# The build number: LSKILLS_BUILD if set, else the commit count.
check "LSKILLS_BUILD sets the build number" '[[ "$(LSKILLS_BUILD=42 build_number)" == "42" ]]'
check "without it, the commit count" '[[ "$(LSKILLS_BUILD= build_number)" == "$(git -C "$REPO_ROOT" rev-list --count HEAD)" ]]'
check "a build number that isn't a number is refused" '! (LSKILLS_BUILD="1; rm -rf x" build_number >/dev/null 2>&1)'

# The Info.plist: valid, with the version, build and the usage strings.
write_info_plist "$TMP/Info.plist" "1.2.3" "42"
check "Info.plist is valid" 'plutil -lint "$TMP/Info.plist" >/dev/null'
pb() { /usr/libexec/PlistBuddy -c "Print :$1" "$TMP/Info.plist" 2>/dev/null; }
check "CFBundleShortVersionString is the version" '[[ "$(pb CFBundleShortVersionString)" == "1.2.3" ]]'
check "CFBundleVersion is the build number" '[[ "$(pb CFBundleVersion)" == "42" ]]'
check "the executable is named" '[[ "$(pb CFBundleExecutable)" == "learning-skills-app" ]]'
check "the name people see is Limaci" '[[ "$(pb CFBundleName)" == "Limaci" && "$(pb CFBundleDisplayName)" == "Limaci" ]]'
check "the network sentence says Limaci" '[[ "$(pb NSLocalNetworkUsageDescription)" == "Limaci uses your local network to sync with your iPhone." ]]'
check "it asks for macOS 13.3, and the website says so" '[[ "$(pb LSMinimumSystemVersion)" == "13.3" ]] && { [[ ! -f "$REPO_ROOT/site/site.json" ]] || grep -q "\"minimum_macos\": \"13.3\"" "$REPO_ROOT/site/site.json"; } && grep -q "LSMinimumSystemVersion</key><string>13.3<" "$REPO_ROOT/scripts/bundle.sh"'
mkdir -p "$TMP/libs/release/build/x"; echo "int limaci_x;" >"$TMP/x.c"
lib_for() { xcrun clang -c -target "arm64-apple-macosx$1" "$TMP/x.c" -o "$TMP/x.o" && rm -f "$TMP/libs/release/build/x/libx.a" && xcrun ar -rc "$TMP/libs/release/build/x/libx.a" "$TMP/x.o"; }
lib_for 13.3; check "a C library for that macOS is fine" 'check_min_macos "$TMP/libs"'
lib_for 11.0; check "for an older one too" 'check_min_macos "$TMP/libs"'
lib_for 15.0; check "for a newer one it stops" '! check_min_macos "$TMP/libs" 2>/dev/null'
echo "no library" >"$TMP/libs/release/build/x/libx.a"; check "nor with one it can't read" '! check_min_macos "$TMP/libs" 2>/dev/null'
rm "$TMP/libs/release/build/x/libx.a"; check "nor with none at all" '! check_min_macos "$TMP/libs" 2>/dev/null'
check "cargo is told which macOS, and the libraries are looked at" '[[ "$(grep -nE "MACOSX_DEPLOYMENT_TARGET=|cargo build --release|check_min_macos \"" "$REPO_ROOT/scripts/release.sh" | sed -E "s/.*(MACOSX|cargo build|check_min).*/\1/" | tr "\n" " ")" == "MACOSX cargo build check_min " ]]'
for k in NSMicrophoneUsageDescription NSSpeechRecognitionUsageDescription NSCameraUsageDescription; do
  check "$k is there" '[[ -n "$(pb '"$k"')" ]]'
done

# macOS 15+ asks before an app uses the local network: the hub's
# Bonjour service and why.
check "NSLocalNetworkUsageDescription is there" '[[ "$(pb NSLocalNetworkUsageDescription)" == *iPhone* ]]'
check "NSBonjourServices lists _lskills._tcp" '[[ "$(pb NSBonjourServices:0)" == "_lskills._tcp" ]]'

# A pack page's "Open in Limaci" (robora://pack/<id>) opens the app.
check "the app takes robora:// links" '[[ "$(pb CFBundleURLTypes:0:CFBundleURLSchemes:0)" == "robora" && "$(pb CFBundleURLTypes:0:CFBundleURLName)" == "$BUNDLE_ID" ]]'

# The app's icon: named in the Info.plist, copied into the bundle, and
# the committed .icns holds every size macOS asks for.
check "CFBundleIconFile names AppIcon" '[[ "$(pb CFBundleIconFile)" == "AppIcon" ]]'
mkdir -p "$TMP/Icon.app/Contents/Resources"
check "put_icon succeeds" '(put_icon "$REPO_ROOT" "$TMP/Icon.app" >/dev/null 2>&1)'
check "the bundle has Contents/Resources/AppIcon.icns" 'cmp -s "$TMP/Icon.app/Contents/Resources/AppIcon.icns" "$REPO_ROOT/assets/AppIcon.icns"'
if iconutil -c iconset "$REPO_ROOT/assets/AppIcon.icns" -o "$TMP/AppIcon.iconset" 2>/dev/null; then
  for n in 16 32 128 256 512; do
    check "the .icns has ${n}px and its @2x" '[[ -f "$TMP/AppIcon.iconset/icon_'"$n"'x'"$n"'.png" && -f "$TMP/AppIcon.iconset/icon_'"$n"'x'"$n"'@2x.png" ]]'
  done
else
  fail "assets/AppIcon.icns is a readable .icns"
fi

# The entitlements the hardened runtime needs for the mic and camera.
write_entitlements "$TMP/app.entitlements"
check "the entitlements are valid" 'plutil -lint "$TMP/app.entitlements" >/dev/null'
eb() { /usr/libexec/PlistBuddy -c "Print :$1" "$TMP/app.entitlements" 2>/dev/null; }
check "the microphone entitlement" '[[ "$(eb com.apple.security.device.audio-input)" == "true" ]]'
check "the camera entitlement" '[[ "$(eb com.apple.security.device.camera)" == "true" ]]'

# The .dmg from a stand-in .app: made, mountable, holding the app and a
# link to /Applications, and no staging folder left behind.
mkdir -p "$TMP/Fake.app/Contents/MacOS" "$TMP/tmpdirs"
echo x > "$TMP/Fake.app/Contents/MacOS/Fake"
check "make_dmg succeeds" '(TMPDIR="$TMP/tmpdirs" make_dmg "$TMP/Fake.app" "$TMP/out.dmg" Fake >/dev/null 2>&1)'
check "the .dmg is a compressed image" 'hdiutil imageinfo "$TMP/out.dmg" 2>/dev/null | grep -q "Format: ULMO"'
check "no staging folder is left" '[[ -z "$(ls -A "$TMP/tmpdirs")" ]]'
if mnt="$(hdiutil attach -nobrowse -readonly -mountrandom "$TMP" "$TMP/out.dmg" 2>/dev/null | awk -F'\t' '/\/Volumes|\/private/ {print $NF}' | tail -1)" && [[ -n "$mnt" ]]; then
  check "it holds the app" '[[ -d "$mnt/Fake.app" ]]'
  check "and a link to /Applications" '[[ "$(readlink "$mnt/Applications")" == "/Applications" ]]'
  hdiutil detach -quiet "$mnt" || true
else
  fail "the .dmg mounts"
fi

# Nothing of the builder's own folder in the program: a small one, built as
# the release is, has the path without it and not with it.
mkdir -p "$TMP/home/p"
printf 'fn main() { if std::env::args().count() > 9 { panic!("x") } println!("{}", file!()); }\n' > "$TMP/home/p/a.rs"
(rustc -o "$TMP/plain" "$TMP/home/p/a.rs" && unset RUSTFLAGS && HOME="$TMP/home" hide_home && rustc $RUSTFLAGS -o "$TMP/hidden" "$TMP/home/p/a.rs") || true
mkdir -p "$TMP/P.app" "$TMP/H.app"; cp "$TMP/plain" "$TMP/P.app/" ; cp "$TMP/hidden" "$TMP/H.app/"
check "a program with the home folder's path stops the release" '! (HOME="$TMP/home" check_no_home "$TMP/P.app" 2>/dev/null)'
check "built as the release is, it has none" '(HOME="$TMP/home" check_no_home "$TMP/H.app") && [[ "$("$TMP/hidden")" == "~/p/a.rs" ]]'
check "an app that can't be read stops it" '! (HOME="$TMP/home" check_no_home "$TMP/none.app" 2>/dev/null)'
mkdir -p "$TMP/home/t" && ln -s "$TMP/home" "$TMP/link"
check "a target folder in the home folder isn't built in" '[[ "$(HOME="$TMP/home" LIMACI_BUILD_DIR="$TMP/b" build_dir "$TMP/home/t")" == "$TMP/b" && -d "$TMP/b" && "$(HOME="$TMP/home" build_dir /x/t)" == /x/t ]]'
check "nor in a link to another folder" '! (HOME="$TMP/home" LIMACI_BUILD_DIR="$TMP/link" build_dir "$TMP/home/t" 2>/dev/null)'
check "the C parts too" '[[ "$(HOME=/h/me CFLAGS= CXXFLAGS=-O2; hide_home; echo "$CFLAGS|$CXXFLAGS")" == "-ffile-prefix-map=/h/me=~|-O2 -ffile-prefix-map=/h/me=~" ]]'
mkfile -n 25m "$TMP/big.dmg"; mkfile -n 24m "$TMP/fits.dmg"
check "a .dmg of 25 MiB stops the release, a smaller one doesn't" '! (check_size "$TMP/big.dmg" 2>/dev/null) && (check_size "$TMP/fits.dmg")'
order="$(awk '/^main\(\)/,/^}/' "$SCRIPT" | grep -oE "^  (hide_home|check_no_home|check_size|make_dmg|sign)|cargo build" | tr -d ' ' | tr '\n' ' ')"
check "both in their place" '[[ "$order" == "hide_home cargobuild check_no_home sign make_dmg check_size "* ]]'

# The rules.
code="$(grep -v '^\s*#' "$SCRIPT")"
# `open` as a command (a line's start, or after ; & | ( then do else),
# not as an argument such as `spctl --type open`.
check "nothing is opened (no 'open')" '! grep -qE "(^|[;&|(]|then|do|else)[[:space:]]*open[[:space:]]" <<<"$code"'
check "no password on a command line" '! grep -qE -- "--password|-p [^ ]*@|APPLE_PASSWORD|app-specific" <<<"$code"'
check "notarizing uses a Keychain profile" 'grep -q -- "--keychain-profile" <<<"$code"'
check "signing uses the hardened runtime" 'grep -q -- "--options runtime" <<<"$code"'
check "--notarize without an identity is refused" '! (LSKILLS_SIGN_IDENTITY= LSKILLS_NOTARY_PROFILE=x check_apple_settings 1 >/dev/null 2>&1)'
check "--notarize without a profile is refused" '! (LSKILLS_SIGN_IDENTITY="Developer ID Application: X" LSKILLS_NOTARY_PROFILE= check_apple_settings 1 >/dev/null 2>&1)'
check "no Apple settings and no --notarize: fine (ad-hoc)" '(LSKILLS_SIGN_IDENTITY= LSKILLS_NOTARY_PROFILE= check_apple_settings 0 >/dev/null 2>&1)'

# OpenRouter is in every build now: the old option is refused, so nobody
# takes a build made with it for something else.
check "--owner-openrouter is gone" '! (parse_args --owner-openrouter 2>/dev/null)'
check "no build switch is passed to cargo" '! grep -qE -- "--features|openrouter" <<<"$code"'
# How sign() calls codesign, with codesign stubbed (nothing is signed).
signed_with() { ( codesign() { printf "%s\n" "$*"; }; LSKILLS_SIGN_IDENTITY="$1" sign "$TMP/x.app" "$TMP/ent" ); }
check "Apple Development: hardened, entitlements, no timestamp server" '[[ "$(signed_with "Apple Development: X (T)")" == "--force --options runtime --timestamp=none --entitlements $TMP/ent --sign Apple Development: X (T) $TMP/x.app" ]]'
check "Developer ID: hardened, entitlements, timestamped" '[[ "$(signed_with "Developer ID Application: X (T)")" == "--force --options runtime --timestamp --entitlements $TMP/ent --sign Developer ID Application: X (T) $TMP/x.app" ]]'
check "no identity: ad-hoc" '[[ "$(signed_with "")" == "--force --entitlements $TMP/ent --sign - $TMP/x.app" ]]'
check "--notarize is taken" '(parse_args --notarize && [[ "$notarize" == 1 ]])'
check "no options: the normal build" '(parse_args && [[ "$notarize" == 0 ]])'
check "an unknown option is refused" '! (parse_args --features 2>/dev/null)'
check "the target folder follows CARGO_TARGET_DIR" '[[ "$(CARGO_TARGET_DIR=/x/t target_dir /r)" == "/x/t" && "$(CARGO_TARGET_DIR= target_dir /r)" == "/r/target" ]]'
check "the binary is taken from that folder" '! grep -qE "\$(root/)?target/release/" <<<"$code"'
# A build for testers needs a real feedback address; others don't.
printf 'pub const FEEDBACK_ADDRESS: &str = "feedback@example.invalid";\n' > "$TMP/placeholder.rs"
printf 'pub const FEEDBACK_ADDRESS: &str = "beta@robora.test";\n' > "$TMP/address.rs"
check "--notarize with the placeholder address is refused" '! (check_feedback_address 1 "$TMP/placeholder.rs" >/dev/null 2>&1)'
check "--notarize with no address line is refused" '! (check_feedback_address 1 "$TMP/Cargo.toml" >/dev/null 2>&1)'
check "--notarize with an address: fine" '(check_feedback_address 1 "$TMP/address.rs" >/dev/null 2>&1)'
check "no --notarize: the placeholder is fine" '(check_feedback_address 0 "$TMP/placeholder.rs" >/dev/null 2>&1)'
# The licences go into the bundle; a notices script that stops, stops it.
mkdir -p "$TMP/n.app/Contents/Resources"
printf 'import sys\nopen(sys.argv[1], "w").write("notices\\n")\n' > "$TMP/ok.py"
printf 'import sys\nsys.exit(1)\n' > "$TMP/stops.py"
printf 'import sys\nopen(sys.argv[1], "w").write("")\n' > "$TMP/empty.py"
check "the notices go into Contents/Resources/Licences.txt" '(write_notices "$TMP/ok.py" "$TMP/n.app" >/dev/null 2>&1) && [[ "$(cat "$TMP/n.app/Contents/Resources/Licences.txt")" == notices ]]'
check "a notices script that stops stops the release" '! (write_notices "$TMP/stops.py" "$TMP/n.app" >/dev/null 2>&1)'
check "an empty notices file stops the release" '! (write_notices "$TMP/empty.py" "$TMP/n.app" >/dev/null 2>&1)'
check "the release writes the notices into the bundle" 'grep -q "write_notices \"\$root/scripts/notices.py\" \"\$app\"" "$SCRIPT"'
check "the real src/feedback.rs has the line the check reads" '[[ -n "$(sed -n '"'"'s/^pub const FEEDBACK_ADDRESS: &str = "\(.*\)";$/\1/p'"'"' "$REPO_ROOT/src/feedback.rs")" ]]'

if ((fails)); then
  echo "$fails failed"
  exit 1
fi
echo "all passed"
