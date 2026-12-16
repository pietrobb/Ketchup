#!/bin/bash
# Drives the iPhone Viewer by finger on a simulator, which `simctl` alone
# cannot: builds and installs it with the kitchen sample (build-viewer-ios.sh
# --run), then runs viewer/ios/uitest, an XCUITest that taps a component,
# orbits with one finger, pinches and turns the phone to landscape and back.
#
#   scripts/macos/test-viewer-ios-touch.sh DEVICE [--output DIR]
#
# DEVICE is a simulator name or UDID from `xcrun simctl list devices`. The
# simulator runs without the Simulator window and nothing is signed for a
# device. The screenshots of every step, the test log and the Viewer's log
# are left in DIR/touch.
set -euo pipefail

repo="$(cd "$(dirname "$0")/../.." && pwd)"
version="$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' "$repo/Cargo.toml")"
output="$repo/artifacts/ios-viewer/$version"
device=""
while [ $# -gt 0 ]; do
    case "$1" in
        --output) output="$2"; shift 2 ;;
        -*) echo "unknown argument: $1" >&2; exit 2 ;;
        *) device="$1"; shift ;;
    esac
done
if [ -z "$device" ]; then
    echo "usage: $0 DEVICE [--output DIR]" >&2
    exit 2
fi

"$repo/scripts/macos/build-viewer-ios.sh" --output "$output" --run "$device"

# xcodebuild wants the UDID of the simulator build-viewer-ios.sh booted.
udid="$(xcrun simctl list devices booted -j | DEVICE="$device" python3 -c '
import json, os, sys
wanted = os.environ["DEVICE"]
for devices in json.load(sys.stdin)["devices"].values():
    for d in devices:
        if wanted in (d["udid"], d["name"]):
            print(d["udid"])
            raise SystemExit
raise SystemExit("no booted simulator " + wanted)
')"

results="$output/touch"
rm -rf "$results"
mkdir -p "$results"
status=0
xcodebuild test \
    -project "$repo/viewer/ios/uitest/ViewerTouchTests.xcodeproj" \
    -scheme ViewerTouchTests \
    -destination "platform=iOS Simulator,id=$udid" \
    -derivedDataPath "$output/touch-build" \
    -resultBundlePath "$results/touch.xcresult" \
    >"$results/xcodebuild.log" 2>&1 || status=$?
grep -E "Test Case|error:|XCTAssert|screenshot|\*\* TEST" "$results/xcodebuild.log" || true

# The screenshots attached to the test, named after its steps.
if xcrun xcresulttool export attachments --path "$results/touch.xcresult" \
    --output-path "$results" >/dev/null 2>&1; then
    echo "Screenshots in $results (manifest.json names each step)"
else
    echo "xcresulttool cannot export attachments here; open $results/touch.xcresult in Xcode" >&2
fi
container="$(xcrun simctl get_app_container "$udid" sk.ketchup.viewer data)"
cp "$container/Library/Caches/viewer.log" "$results/viewer.log" 2>/dev/null || true
echo "Test log $results/xcodebuild.log"
exit "$status"
