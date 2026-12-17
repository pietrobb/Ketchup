#!/bin/bash
# Measure the iPhone Kečup Viewer on a simulator, as
# scripts/windows/benchmark-android-viewer.ps1 does on the Android emulator:
# each package is put in the app's Library/Caches as benchmark.ketchup-view,
# the Viewer is started again and measures it on its window's Metal device,
# and benchmark.txt, with the peak memory, is printed. Install the Viewer
# first (build-viewer-ios.sh --benchmark --run DEVICE): a Viewer built without
# --benchmark ignores the package. A simulator is not an iPhone: it draws on
# the Mac's GPU.
#
#   scripts/macos/benchmark-viewer-ios.sh DEVICE PACKAGE...
#
# DEVICE is a simulator name or UDID from `xcrun simctl list devices`; it runs
# without the Simulator window.
set -euo pipefail

identifier=sk.ketchup.viewer
timeout_seconds="${TIMEOUT_SECONDS:-600}"
if [ $# -lt 2 ]; then
    echo "usage: $0 DEVICE PACKAGE..." >&2
    exit 2
fi
device="$1"
shift

xcrun simctl boot "$device" 2>/dev/null || true
xcrun simctl bootstatus "$device" -b >/dev/null
described="$(xcrun simctl list devices booted -j | DEVICE="$device" python3 -c '
import json, os, sys
wanted = os.environ["DEVICE"]
for runtime, devices in json.load(sys.stdin)["devices"].items():
    for d in devices:
        if wanted in (d["udid"], d["name"]):
            version = runtime.rsplit(".", 1)[-1].replace("iOS-", "iOS ").replace("-", ".")
            print(d["udid"], d["name"] + " (" + d["udid"] + "), " + version)
            raise SystemExit
raise SystemExit("no booted simulator " + wanted)
')"
udid="${described%% *}"
host="$(scutil --get ComputerName), $(sysctl -n machdep.cpu.brand_string), macOS $(sw_vers -productVersion)"
echo "Device: simulator ${described#* } on $host"

caches="$(xcrun simctl get_app_container "$udid" "$identifier" data)/Library/Caches"
mkdir -p "$caches"
for package in "$@"; do
    xcrun simctl terminate "$udid" "$identifier" 2>/dev/null || true
    rm -f "$caches/benchmark.txt"
    cp "$package" "$caches/benchmark.ketchup-view"
    xcrun simctl launch "$udid" "$identifier" >/dev/null
    report=""
    for _ in $(seq 1 $((timeout_seconds / 2))); do
        sleep 2
        # The Viewer removes the package only after the report is written.
        if [ ! -e "$caches/benchmark.ketchup-view" ] && [ -s "$caches/benchmark.txt" ]; then
            report="$(cat "$caches/benchmark.txt")"
            break
        fi
    done
    xcrun simctl terminate "$udid" "$identifier" 2>/dev/null || true
    if [ -z "$report" ]; then
        echo "No benchmark report for $package within $timeout_seconds s; see $caches/viewer.log" >&2
        exit 1
    fi
    echo
    echo "== $package"
    echo "$report"
done
