#!/bin/bash
# V9 robustness of the iPhone Kečup Viewer on a simulator, checked through
# simctl, the app's container and the Viewer's log, without taps:
#   1. a cut-short package, a PNG picture named as a package and a JSON file
#      of another kind named as comments are refused with what is wrong, the
#      Viewer keeps running and the model open before stays open;
#   2. a file handed over while the Viewer is in front opens at once, without
#      a touch (on Android it waited for one);
#   3. comments made on an earlier export, handed over while the export the
#      author changed since is open, are refused as belonging to another one;
#   4. comments the Viewer keeps survive `simctl terminate` and a new start
#      with the same bytes, and open again as saved.
#
#   scripts/macos/check-viewer-ios-robustness.sh DEVICE [--output DIR] [--app APP]
#
# DEVICE is a simulator name or UDID from `xcrun simctl list devices`; it runs
# without the Simulator window. The Viewer is built for the simulator
# (build-viewer-ios.sh) unless --app names a built "Ketchup Viewer.app", and
# installed fresh for every case, so run it on a test simulator.
#
# Files are handed over as "Open in" does: from On My iPhone in the Files app
# with `simctl openurl`, which iOS delivers to the Viewer's app delegate. Where
# this simulator does not deliver it, the script says so and puts the file in
# the Viewer's folder in Files (its Documents) instead, as a customer copying
# it there does; both reach the same look for a file just brought.
set -euo pipefail

repo="$(cd "$(dirname "$0")/../.." && pwd)"
version="$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' "$repo/Cargo.toml")"
output="$repo/artifacts/ios-viewer/$version"
identifier=sk.ketchup.viewer
device=""
app=""
timeout=30
while [ $# -gt 0 ]; do
    case "$1" in
        --output) output="$2"; shift 2 ;;
        --app) app="$2"; shift 2 ;;
        -*) echo "unknown argument: $1" >&2; exit 2 ;;
        *) device="$1"; shift ;;
    esac
done
if [ -z "$device" ]; then
    echo "usage: $0 DEVICE [--output DIR] [--app APP]" >&2
    exit 2
fi
if [ -z "$app" ]; then
    "$repo/scripts/macos/build-viewer-ios.sh" --output "$output"
    app="$output/Ketchup Viewer.app"
fi

xcrun simctl boot "$device" 2>/dev/null || true
xcrun simctl bootstatus "$device" -b >/dev/null
udid="$(xcrun simctl list devices booted -j | DEVICE="$device" python3 -c '
import json, os, sys
wanted = os.environ["DEVICE"]
for devices in json.load(sys.stdin)["devices"].values():
    for d in devices:
        if wanted in (d["udid"], d["name"]):
            print(d["udid"], d["name"], sep="\t")
            raise SystemExit
raise SystemExit("no booted simulator " + wanted)
')"
name="${udid#*$'\t'}"
udid="${udid%%$'\t'*}"
echo "Device: simulator $name ($udid), $(xcrun simctl list runtimes | grep -m1 -o 'iOS [0-9.]*' || true)"

fixtures="$repo/crates/ketchup-app/tests/fixtures/viewer_round_trip"
model="$fixtures/model.ketchup-view"
comments="$fixtures/android.ketchup-comments"
changed="$repo/crates/ketchup-viewer/tests/fixtures/changed-model.ketchup-view"
work="$output/robustness"
rm -rf "$work"
mkdir -p "$work"
size="$(wc -c <"$model")"
head -c "$((size / 2))" "$model" >"$work/cut.ketchup-view"
cp "$repo/pic/splash.png" "$work/picture.ketchup-view"
printf '{"format":"something-else","version":1}' >"$work/other.ketchup-comments"
started_at="$work/.started"
touch "$started_at"

# On My iPhone in the Files app, outside the Viewer. Its storage exists once
# Files has started; simctl rejects a group name as the container type, so the
# path is picked from the list of the app's groups.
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
on_my_iphone="$storage/File Provider Storage/robustness"
mkdir -p "$on_my_iphone"

container=""
log=""
mark=0

fail() {
    echo "FAIL $1"
    [ -n "$log" ] && [ -e "$log" ] && { echo "---- viewer.log"; cat "$log"; }
    exit 1
}

pass() {
    echo "PASS $1"
    echo "     $2"
}

# The Viewer installed afresh, started, its log and container known.
fresh() {
    xcrun simctl terminate "$udid" "$identifier" 2>/dev/null || true
    xcrun simctl uninstall "$udid" "$identifier" 2>/dev/null || true
    xcrun simctl install "$udid" "$app"
    container="$(xcrun simctl get_app_container "$udid" "$identifier" data)"
    log="$container/Library/Caches/viewer.log"
    mkdir -p "$container/Documents"
    mark=0
}

launch() {
    mark="$( [ -e "$log" ] && wc -c <"$log" || echo 0)"
    xcrun simctl launch "$udid" "$identifier" >/dev/null
}

# The Viewer's log since the last mark.
since() { [ -e "$log" ] && tail -c "+$((mark + 1))" "$log" || true; }

# Starts a new part of the log for the next wait.
next() { mark="$( [ -e "$log" ] && wc -c <"$log" || echo 0)"; }

# The first line since the mark matching $1, waited for at most $2 seconds.
wait_for() {
    local seconds="${2:-$timeout}" line
    for _ in $(seq 1 "$((seconds * 4))"); do
        line="$(since | grep -E -m1 "$1" || true)"
        if [ -n "$line" ]; then
            echo "$line"
            return 0
        fi
        sleep 0.25
    done
    return 1
}

running() {
    xcrun simctl spawn "$udid" launchctl list 2>/dev/null |
        awk -v id="UIKitApplication:$identifier" 'index($3, id) == 1 && $1 != "-" { found = 1 } END { exit !found }'
}

# The Viewer still runs, never panicked, and the Mac kept no crash report of it.
assert_alive() {
    running || fail "$1: the Viewer is not running"
    # Matched in the text, not by grep -q, whose early exit pipefail counts.
    if [[ "$(since)" == *panicked* ]]; then fail "$1: the Viewer panicked"; fi
    local reports
    reports="$(find "$HOME/Library/Logs/DiagnosticReports" -newer "$started_at" \
        \( -name 'ketchup-viewer*' -o -name 'Ketchup Viewer*' \) 2>/dev/null || true)"
    [ -z "$reports" ] || fail "$1: the Mac kept crash reports: $reports"
}

# SHA-256 of the file the Viewer keeps its session in, "" before it has one.
kept() {
    local file="$container/Library/Application Support/session/$1"
    [ -e "$file" ] && shasum -a 256 "$file" | cut -d' ' -f1 || true
}

via=""
# Hands the file $1 over under the name $2, as "Open in" from Files does.
hand_over() {
    if [ "$via" != documents ]; then
        cp "$1" "$on_my_iphone/$2"
        xcrun simctl openurl "$udid" "file://$on_my_iphone/$2" 2>"$work/openurl.err" || true
        if [ -z "$via" ]; then
            if wait_for "Open in brought .*/$2" 10 >/dev/null; then
                via="open-in"
                echo "HAND_OVER: Open in (simctl openurl of a file in On My iPhone reaches the app delegate)"
            else
                via=documents
                # Whatever simctl opened instead, the Viewer is brought back to the front.
                xcrun simctl launch "$udid" "$identifier" >/dev/null
                echo "HAND_OVER: the Viewer's folder in Files (Documents); simctl openurl did not reach the app delegate: $(cat "$work/openurl.err")"
            fi
        fi
    fi
    if [ "$via" = documents ]; then
        cp "$1" "$container/Documents/$2"
    fi
}

# 1. Damaged and foreign files.
fresh
cp "$work/cut.ketchup-view" "$container/Documents/model.ketchup-view"
launch
line="$(wait_for 'viewer\.package\.invalid')" || fail "1a: no refusal of the cut-short package at the start"
pass "1a cut-short package at the start refused" "$line"
assert_alive "1a"

fresh
cp "$work/picture.ketchup-view" "$container/Documents/model.ketchup-view"
launch
line="$(wait_for 'viewer\.package\.invalid')" || fail "1b: no refusal of the PNG picture at the start"
pass "1b PNG picture named as a package refused at the start" "$line"
assert_alive "1b"

fresh
launch
sleep 3
next
hand_over "$model" "model.ketchup-view"
line="$(wait_for 'Opened .*model\.ketchup-view: [0-9]+ components')" || fail "1: the round-trip model did not open"
# What is open is kept as it happens; wait until the keeping settles.
for _ in $(seq 1 "$timeout"); do
    package="$(kept session.ketchup-view)"
    [ -n "$package" ] && break
    sleep 1
done
[ -n "$package" ] || fail "1: the Viewer kept no session of the open model"
sleep 2
package="$(kept session.ketchup-view)"

# 2. In front, untouched for a while, a file handed over opens at once.
sleep 5
next
began="$(date +%s)"
hand_over "$work/cut.ketchup-view" "cut.ketchup-view"
line="$(wait_for 'viewer\.package\.invalid')" || fail "1c: no refusal of the cut-short package handed over"
took="$(( $(date +%s) - began ))"
pass "1c cut-short package handed over refused" "$line"
assert_alive "1c"
next
hand_over "$work/other.ketchup-comments" "other.ketchup-comments"
line="$(wait_for 'viewer\.package\.invalid|rror')" || fail "1d: no refusal of the JSON file of another kind"
pass "1d JSON of another kind named as comments refused" "$line"
assert_alive "1d"
sleep 2
[ "$(kept session.ketchup-view)" = "$package" ] || fail "1c/1d: a refused file replaced the open model"
pass "1 the model open before stays open" "kept session package SHA-256 $package unchanged"
[ "$took" -le 5 ] || fail "2: the file handed over in front waited ${took} s for its refusal"
pass "2 a file handed over while the Viewer is in front is taken at once" "refused ${took} s after it was handed over, untouched"

# 3. Comments of the earlier export on the changed one.
fresh
launch
sleep 3
next
hand_over "$changed" "changed-model.ketchup-view"
wait_for 'Opened .*changed-model\.ketchup-view: [0-9]+ components, [0-9]+ scenes, 0 comments' >/dev/null ||
    fail "3: the changed export did not open"
sleep 2
next
began="$(date +%s)"
hand_over "$comments" "earlier.ketchup-comments"
line="$(wait_for 'comments\.export.*These comments belong to a different export')" ||
    fail "3: the comments of the earlier export were not refused as another export's"
pass "3 comments of another export refused" "$line"
assert_alive "3"
if [[ "$(since)" == *"Opened "*"earlier.ketchup-comments"* ]]; then fail "3: the comments opened on the changed export"; fi

# 4. Kept comments across terminate and a new start.
fresh
launch
sleep 3
next
hand_over "$model" "model.ketchup-view"
wait_for 'Opened .*model\.ketchup-view: [0-9]+ components' >/dev/null || fail "4: the round-trip model did not open"
sleep 2
next
hand_over "$comments" "android.ketchup-comments"
opened="$(wait_for 'Opened .*android\.ketchup-comments: [0-9]+ components, [0-9]+ scenes, 1 comments')" ||
    fail "4: the comments did not open on their export"
before=""
for _ in $(seq 1 "$timeout"); do
    before="$(kept session.ketchup-comments)"
    [ -n "$before" ] && break
    sleep 1
done
[ -n "$before" ] || fail "4: the Viewer kept no comments within $timeout s"
sleep 2
before="$(kept session.ketchup-comments)"
cp "$container/Library/Application Support/session/session.ketchup-comments" "$work/kept-before.ketchup-comments"
xcrun simctl terminate "$udid" "$identifier"
sleep 1
if running; then fail "4: the Viewer still runs after simctl terminate"; fi
launch
restored="$(wait_for 'Opened the kept session: [0-9]+ components, [0-9]+ scenes, 1 comments, unsaved false')" ||
    fail "4: the kept comments did not open again as saved"
assert_alive "4"
sleep 2
after="$(kept session.ketchup-comments)"
cp "$container/Library/Application Support/session/session.ketchup-comments" "$work/kept-after.ketchup-comments"
[ "$after" = "$before" ] || fail "4: the kept comments changed across the restart: $before before, $after after"
pass "4 kept comment survives terminate and a new start" "$restored"
echo "     handed over: $opened"
echo "     kept SHA-256 before terminate $before, after the new start $after"
handed="$(shasum -a 256 "$comments" | cut -d' ' -f1)"
if [ "$before" = "$handed" ]; then
    echo "     the same bytes as the handed-over android.ketchup-comments"
else
    echo "     handed-over file SHA-256 $handed (the Viewer writes the comments it keeps itself)"
fi
xcrun simctl terminate "$udid" "$identifier" 2>/dev/null || true
rm -rf "$on_my_iphone"
echo "ALL PASSED ($via)"
