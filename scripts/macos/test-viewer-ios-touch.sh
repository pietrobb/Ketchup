#!/bin/bash
# Drives the iPhone Viewer by finger on a simulator, which `simctl` alone
# cannot: installs it fresh with the kitchen sample (build-viewer-ios.sh
# --run), then runs viewer/ios/uitest, an XCUITest that writes a comment,
# saves it for the author, sends it with the share sheet, ends and starts the
# app and opens the saved comments; then taps a component, orbits with one
# finger, pinches and turns the phone to landscape and back. Last it shares the
# sample from On My iPhone in the Files app to the Viewer ("Open in"); the
# script puts the sample there and checks that the copy iOS handed over
# reached the Viewer's Documents/Inbox once, the Viewer opened it, and the
# customer's file is still in On My iPhone. Afterwards it checks the comments
# files in Documents and tmp/share against
# viewer/ios/uitest/expected-comments.json, and hands the saved comments over
# through Documents/Inbox, as "Open in" does, once while the Viewer runs and
# once before it starts. Last it installs the Viewer fresh with the author's
# export crates/ketchup-app/tests/fixtures/viewer_round_trip/model.ketchup-view
# and runs testCommentWithArrowForTheAuthor alone: the scene, the dimension
# switch, the board's notes and a comment with an arrow on the board, saved for
# the author and checked with check_viewer_ios_arrow.py (DIR/arrow keeps the
# file as iphone.ketchup-comments).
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
identifier=sk.ketchup.viewer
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

# A fresh install: no kept session, comments or files from an earlier run.
xcrun simctl boot "$device" 2>/dev/null || true
xcrun simctl bootstatus "$device" -b >/dev/null
xcrun simctl uninstall "$device" "$identifier" 2>/dev/null || true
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
container="$(xcrun simctl get_app_container "$udid" "$identifier" data)"
log="$container/Library/Caches/viewer.log"

# "Open in" as a customer does it: the sample goes to On My iPhone in the
# Files app, outside the Viewer, and the test shares it from there to the
# Viewer. The Files app's storage exists once Files has started. simctl
# rejects a group name as the container type (exit 117), so the path is
# picked from the list of the app's groups.
local_storage() {
    xcrun simctl get_app_container "$udid" com.apple.DocumentsApp groups 2>/dev/null |
        awk -F'\t' '$1 == "group.com.apple.FileProvider.LocalStorage" { print $2; found = 1 }
                    END { exit !found }'
}
storage="$(local_storage)" || {
    xcrun simctl launch "$udid" com.apple.DocumentsApp >/dev/null
    sleep 3
    xcrun simctl terminate "$udid" com.apple.DocumentsApp 2>/dev/null || true
    storage="$(local_storage)"
}
on_my_iphone="$storage/File Provider Storage"
mkdir -p "$on_my_iphone"
rm -f "$on_my_iphone"/kitchen*.ketchup-view
cp "$repo/viewer/samples/kitchen.ketchup-view" "$on_my_iphone/kitchen.ketchup-view"
rm -rf "$container/Documents/Inbox"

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
    -skip-testing:ViewerTouchTests/ViewerTouchTests/testCommentWithArrowForTheAuthor \
    >"$results/xcodebuild.log" 2>&1 || status=$?
grep -E "Test Case|error:|XCTAssert|screenshot|share sheet|Share sheet shows|Files shows|typed text|keyboard|unsaved after|\*\* TEST" \
    "$results/xcodebuild.log" || true

# The screenshots attached to the test, named after its steps.
if xcrun xcresulttool export attachments --path "$results/touch.xcresult" \
    --output-path "$results" >/dev/null 2>&1; then
    echo "Screenshots in $results (manifest.json names each step)"
else
    echo "xcresulttool cannot export attachments here; open $results/touch.xcresult in Xcode" >&2
fi

# iOS, not this script, put the package in the Viewer's Inbox, and the Viewer
# remembers it as the one it opened last.
handed="$container/Documents/Inbox/kitchen.ketchup-view"
opened="$(tail -n 1 "$container/Library/Application Support/opened-document.txt" 2>/dev/null || true)"
kept=("$container"/Documents/Inbox/kitchen*.ketchup-view)
if ! cmp -s "$repo/viewer/samples/kitchen.ketchup-view" "$on_my_iphone/kitchen.ketchup-view"; then
    # Sharing must leave the customer's file where it was.
    echo "OPEN_IN_FAIL: original removed from Files: $(ls -la "$on_my_iphone" 2>&1)"
    status=1
elif [ "${#kept[@]}" -ne 1 ]; then
    # One share, one copy: the package handed over twice is kept once.
    echo "OPEN_IN_FAIL: one share kept ${#kept[@]} copies: ${kept[*]}"
    status=1
elif [ -e "$handed" ] && [ "${opened%/Documents/Inbox/kitchen.ketchup-view}" != "$opened" ]; then
    echo "OPEN_IN_OK: iOS copied the package to $handed, the Viewer opened it, and the original stays in Files"
else
    echo "OPEN_IN_FAIL: the Viewer last opened '$opened'; in Inbox: $(ls "$container/Documents/Inbox" 2>&1)"
    status=1
fi

echo "== On-screen keyboard, as the Viewer saw it"
grep "On-screen keyboard" "$log" || echo "NOT LOGGED: the Viewer never saw the keyboard"

echo "== Comments files: saved to Documents, shared from tmp/share"
for file in "$container"/Documents/*.ketchup-comments "$container"/tmp/share/*.ketchup-comments; do
    [ -e "$file" ] || continue
    python3 -c 'import json, sys; print(sys.argv[1], len(json.load(open(sys.argv[1]))["comments"]), "comments")' \
        "$file"
done
# Before the handovers below add theirs: one saved file as the fixture
# describes, its shared copy only in tmp/share, and the saved file reopened.
python3 "$repo/scripts/macos/check_viewer_ios_comments.py" "$container" \
    "$repo/viewer/samples/kitchen.ketchup-view" "$repo/viewer/ios/uitest/expected-comments.json" ||
    status=1

# Waits until the Viewer's log has a line matching $1, at most $2 seconds.
wait_log() {
    for _ in $(seq 1 "$2"); do
        grep -q "$1" "$log" 2>/dev/null && return 0
        sleep 1
    done
    echo "NOT LOGGED: $1"
    return 1
}

saved="$container/Documents/kitchen.ketchup-comments"
if [ -e "$saved" ]; then
    echo "== Comments handed over while the Viewer runs"
    xcrun simctl terminate "$udid" "$identifier" 2>/dev/null || true
    xcrun simctl launch "$udid" "$identifier" >/dev/null
    sleep 5
    mkdir -p "$container/Documents/Inbox"
    cp "$saved" "$container/Documents/Inbox/od zakaznika.ketchup-comments"
    wait_log "Opened .*od zakaznika.ketchup-comments" 15 || status=1

    echo "== Comments handed over before the Viewer starts"
    xcrun simctl terminate "$udid" "$identifier" 2>/dev/null || true
    cp "$saved" "$container/Documents/Inbox/druha kopia.ketchup-comments"
    xcrun simctl launch "$udid" "$identifier" >/dev/null
    wait_log "Opened .*druha kopia.ketchup-comments" 20 || status=1
    xcrun simctl terminate "$udid" "$identifier" 2>/dev/null || true
else
    echo "NOT SAVED: $saved"
    status=1
fi

cp "$log" "$results/viewer.log" 2>/dev/null || true
echo "== What the Viewer opened (viewer.log)"
grep -E "Opened|failed|rror" "$results/viewer.log" || true
echo "Test log $results/xcodebuild.log"

# The customer's whole round on the author's export: installed fresh with
# only that export in Documents, testCommentWithArrowForTheAuthor alone, then
# the comments it saved for the author.
echo "== The author's export: scene, dimension, notes and a comment with an arrow"
model="$repo/crates/ketchup-app/tests/fixtures/viewer_round_trip/model.ketchup-view"
xcrun simctl terminate "$udid" "$identifier" 2>/dev/null || true
xcrun simctl uninstall "$udid" "$identifier"
xcrun simctl install "$udid" "$output/Ketchup Viewer.app"
container="$(xcrun simctl get_app_container "$udid" "$identifier" data)"
mkdir -p "$container/Documents"
cp "$model" "$container/Documents/model.ketchup-view"
arrow="$output/arrow"
rm -rf "$arrow"
mkdir -p "$arrow"
xcodebuild test \
    -project "$repo/viewer/ios/uitest/ViewerTouchTests.xcodeproj" \
    -scheme ViewerTouchTests \
    -destination "platform=iOS Simulator,id=$udid" \
    -derivedDataPath "$output/touch-build" \
    -resultBundlePath "$arrow/arrow.xcresult" \
    -only-testing:ViewerTouchTests/ViewerTouchTests/testCommentWithArrowForTheAuthor \
    >"$arrow/xcodebuild.log" 2>&1 || status=1
grep -E "Test Case|error:|XCTAssert|keyboard|\*\* TEST" "$arrow/xcodebuild.log" || true
xcrun xcresulttool export attachments --path "$arrow/arrow.xcresult" --output-path "$arrow" >/dev/null 2>&1 ||
    echo "xcresulttool cannot export attachments here; open $arrow/arrow.xcresult in Xcode" >&2
cp "$container/Library/Caches/viewer.log" "$arrow/viewer.log" 2>/dev/null || true
saved="$container/Documents/model.ketchup-comments"
if [ -e "$saved" ]; then
    cp "$saved" "$arrow/iphone.ketchup-comments"
    python3 "$repo/scripts/macos/check_viewer_ios_arrow.py" "$saved" "$model" || status=1
    echo "Comments for the author $arrow/iphone.ketchup-comments"
else
    echo "ARROW_FAIL: nothing saved for the author at $saved"
    status=1
fi
xcrun simctl terminate "$udid" "$identifier" 2>/dev/null || true
exit "$status"
