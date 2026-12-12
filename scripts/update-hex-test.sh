#!/bin/sh
# Installs or updates Hex Test from the newest Zoom speaker names release:
#   curl -fsSL https://github.com/KnowItAllKing/hex/releases/latest/download/update-hex-test.sh | sh
# Every release is signed with the same certificate, so macOS keeps Hex Test's
# permissions across updates. Hex Test is never quit during a meeting.
set -eu

repo=KnowItAllKing/hex
asset=Hex-Test-zoom-speaker-names-arm64.zip
requirement='identifier "anomaly.hex.test" and certificate leaf = H"3d53f47bf7965535c51bb9d35c8184ed77f76912"'
app="/Applications/Hex Test.app"
stamp="$HOME/Library/Caches/hex-test-update.sha256"
base="https://github.com/$repo/releases/latest/download"

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

curl -fsSL -o "$tmp/SHA256SUMS" "$base/SHA256SUMS"
sum=$(awk -v asset="$asset" '$2 == asset { print $1 }' "$tmp/SHA256SUMS")
if [ -d "$app" ] && [ -f "$stamp" ] && [ "$(cat "$stamp")" = "$sum" ]; then
  echo "Hex Test is up to date."
  exit 0
fi

curl -fsSL -o "$tmp/$asset" "$base/$asset"
(cd "$tmp" && grep " $asset\$" SHA256SUMS | shasum -a 256 -c -s) || {
  echo "The download doesn't match its checksum." >&2
  exit 1
}
ditto -x -k "$tmp/$asset" "$tmp/new"
if ! codesign --verify --strict -R="$requirement" "$tmp/new/Hex Test.app" 2>/dev/null; then
  echo "The download isn't signed with the Hex Test certificate." >&2
  exit 1
fi

running() { pgrep -f "$app/Contents/MacOS/hex" >/dev/null; }
if running; then
  if ! "$app/Contents/MacOS/hex" quit >/dev/null 2>&1; then
    echo "Hex Test is busy (a meeting or dictation is running). Try again after it ends." >&2
    exit 1
  fi
  for _ in $(seq 1 40); do
    running || break
    sleep 0.5
  done
  if running; then
    echo "Hex Test did not quit; quit it and run this again." >&2
    exit 1
  fi
fi

rm -rf "$app"
ditto "$tmp/new/Hex Test.app" "$app"
xattr -dr com.apple.quarantine "$app" 2>/dev/null || true
mkdir -p "$(dirname "$stamp")"
echo "$sum" >"$stamp"
echo "Installed Hex Test $(defaults read "$app/Contents/Info.plist" CFBundleShortVersionString)."
open "$app"
