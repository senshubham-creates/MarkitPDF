#!/usr/bin/env bash
# Puts MarkitPDF on your iPad from this Mac, with a free Apple account, and
# keeps it there. Apple lets such an app run for 7 days, so this Mac installs
# it again every 3 days, over Wi-Fi, without you doing anything. Your notes
# and PDFs stay on the iPad.
#
# Before the first time:
#   1. Install Xcode, and sign in with your Apple account under
#      Xcode > Settings > Accounts.
#   2. Connect the iPad with a cable, unlock it and tap Trust.
#   3. Turn on Settings > Privacy & Security > Developer Mode on the iPad.
# After the first time, on the iPad: Settings > General > VPN & Device
# Management > your Apple account > Trust.
#
# Usage: scripts/install-ipad.sh          build, install, and keep it renewed
#        scripts/install-ipad.sh --stop   stop renewing
# (--renew is what the Mac runs by itself. TEAM=… picks an Apple team.)
set -euo pipefail

label=com.markitpdf.ipad-renew
agent="$HOME/Library/LaunchAgents/$label.plist"
# A copy of everything that installing again needs, so that it goes on working
# whatever happens to the source code.
kept="$HOME/Library/Application Support/MarkitPDF iPad"
every_days=3

# Xcode's own tools, also where the Mac is still set to the smaller set.
if [[ -z "${DEVELOPER_DIR:-}" && -d /Applications/Xcode.app ]] \
    && ! xcode-select -p 2>/dev/null | grep -q '\.app/'; then
  export DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer
fi

say() { echo "$*"; }
tell_user() {
  osascript -e 'on run a' -e 'display notification (item 1 of a) with title "MarkitPDF on your iPad"' -e 'end run' "$1" || true
}

stop_renewing() {
  launchctl bootout "gui/$(id -u)/$label" 2>/dev/null || true
  rm -f "$agent"
}

# The Apple team to sign with: a free account has one of its own.
find_team() {
  defaults export com.apple.dt.Xcode - 2>/dev/null | /usr/bin/python3 -c '
import plistlib, sys
d = plistlib.load(sys.stdin.buffer)
found = d.get("IDEProvisioningTeamByIdentifier") or d.get("IDEProvisioningTeams") or {}
teams = [t for v in found.values() for t in (v if isinstance(v, list) else [v]) if isinstance(t, dict)]
# A paid team first, as its apps run for a year.
teams.sort(key=lambda t: bool(t.get("isFreeProvisioningTeam")))
print(next((t["teamID"] for t in teams if t.get("teamID")), ""))' || true
}

# The iPads that this Mac knows: identifier and name.
find_ipads() {
  local out; out="$(mktemp)"
  xcrun devicectl list devices --json-output "$out" > /dev/null
  /usr/bin/python3 -c '
import json, sys
for d in json.load(open(sys.argv[1]))["result"]["devices"]:
    kind = d.get("hardwareProperties", {})
    if kind.get("deviceType") == "iPad" and kind.get("reality", "physical") == "physical" \
            and d.get("connectionProperties", {}).get("pairingState") == "paired":
        print(d["identifier"], d.get("deviceProperties", {}).get("name", "iPad"))' "$out"
  rm -f "$out"
}

# Signs the kept app anew and installs it. (Each step that matters says what
# to do if it fails: `set -e` is off while this is part of an `if`.)
sign_and_install() {
  local team ipad
  team="$(cat "$kept/team")"
  ipad="$(cat "$kept/ipad")"
  local id; id="com.markitpdf.ipad.$(echo "$team" | tr '[:upper:]' '[:lower:]')"
  # Xcode asks Apple for a new permission only when there is none.
  local dir f
  for dir in "$HOME/Library/Developer/Xcode/UserData/Provisioning Profiles" \
             "$HOME/Library/MobileDevice/Provisioning Profiles"; do
    for f in "$dir"/*.mobileprovision; do
      [[ -e "$f" ]] || continue
      if security cms -D -i "$f" 2>/dev/null | grep -qF "<string>$team.$id</string>"; then rm -f "$f"; fi
    done
  done
  rm -rf "$kept/signed"
  xcodebuild -quiet -project "$kept/ipad-project/MarkitPDF.xcodeproj" -scheme MarkitPDF \
    -configuration Release -destination generic/platform=iOS -derivedDataPath "$kept/signed" \
    -allowProvisioningUpdates -allowProvisioningDeviceRegistration \
    DEVELOPMENT_TEAM="$team" PRODUCT_BUNDLE_IDENTIFIER="$id" \
    MARKETING_VERSION="$(cat "$kept/version")" CURRENT_PROJECT_VERSION="$(date +%Y%m%d%H%M)" MARKITPDF_BUILT="$kept/MarkitPDF.app" build \
    || return 1
  xcrun devicectl device install app --device "$ipad" \
    "$kept/signed/Build/Products/Release-iphoneos/MarkitPDF.app" || return 1
  rm -rf "$kept/signed"
  date +%s > "$kept/installed"
}

days_since_install() { echo $((($(date +%s) - $(cat "$kept/installed" 2>/dev/null || echo 0)) / 86400)); }

case "${1:-}" in
  --stop)
    stop_renewing
    say "Stopped. The app on the iPad runs until its 7 days are over."
    exit ;;
  --renew)
    (($(days_since_install) < every_days)) && exit 0
    if (sign_and_install); then exit 0; fi
    # The iPad is out of reach: tried again in a few hours.
    if (($(days_since_install) >= 5)); then
      tell_user "It stops working soon. Unlock the iPad near this Mac, on the same Wi-Fi."
    fi
    exit 1 ;;
  "") ;;
  *) echo "Unknown option $1" >&2; exit 1 ;;
esac

cd "$(dirname "$0")/.."
xcodebuild -version > /dev/null 2>&1 || { echo "Install Xcode from the App Store first, and open it once." >&2; exit 1; }
team="${TEAM:-$(find_team)}"
[[ -n "$team" ]] || { echo "Sign in with your Apple account under Xcode > Settings > Accounts first." >&2; exit 1; }
ipads="$(find_ipads)"
[[ -n "$ipads" ]] || { echo "No iPad found: connect it with a cable, unlock it and tap Trust." >&2; exit 1; }
if [[ "$(wc -l <<< "$ipads")" -gt 1 && -z "${IPAD:-}" ]]; then
  echo "More than one iPad: run this with IPAD=<identifier>, one of:" >&2; echo "$ipads" >&2; exit 1
fi
ipad="${IPAD:-${ipads%% *}}"

say "Getting the app's parts"
scripts/fetch-ipad.sh device
rustup target add aarch64-apple-ios
say "Building"
version="$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)"
xcodebuild -quiet -project packaging/ipad/MarkitPDF.xcodeproj -scheme MarkitPDF -configuration Release \
  -destination generic/platform=iOS -derivedDataPath target/xcode \
  CODE_SIGNING_ALLOWED=NO MARKETING_VERSION="$version" build

mkdir -p "$kept"
rsync -a --delete target/xcode/Build/Products/Release-iphoneos/MarkitPDF.app/ "$kept/MarkitPDF.app/"
rsync -a --delete packaging/ipad/ "$kept/ipad-project/"
cp scripts/install-ipad.sh "$kept/install-ipad.sh"
echo "$version" > "$kept/version"
echo "$team" > "$kept/team"
echo "$ipad" > "$kept/ipad"

say "Installing on the iPad"
sign_and_install

stop_renewing
mkdir -p "$(dirname "$agent")"
cat > "$agent" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>$label</string>
  <key>ProgramArguments</key>
  <array><string>/bin/bash</string><string>$kept/install-ipad.sh</string><string>--renew</string></array>
  <key>StartInterval</key><integer>10800</integer>
  <key>RunAtLoad</key><true/>
  <key>StandardOutPath</key><string>$kept/renew.log</string>
  <key>StandardErrorPath</key><string>$kept/renew.log</string>
</dict>
</plist>
PLIST
launchctl bootstrap "gui/$(id -u)" "$agent"
say "Done. This Mac installs it again every $every_days days by itself."
