#!/bin/bash
# V9 robustness of "Ketchup Viewer.app" on macOS, checked through LaunchServices
# (`open -a`, as Finder hands a file over), the Viewer's log and its process,
# without a window on the desktop: every start and hand-over is `open -g -j`,
# the app stays hidden in the background and the script fails if it is not.
#   1. a cut-short package, a PNG picture named as a package and a JSON file
#      of another kind named as comments are refused with what is wrong, the
#      Viewer keeps running and the model open before stays open;
#   2. comments made on an earlier export, handed over while the export the
#      author changed since is open, are refused as belonging to another one;
#   3. a comments file the customer saved survives the Viewer being killed:
#      the same SHA-256 after `kill -9`, and a new start opens it again with
#      its comment. The desktop Viewer keeps no session of its own; the saved
#      file is all the customer has.
#
#   scripts/macos/check-viewer-app-robustness.sh [--output DIR] [--app APP]
#
# The Viewer is built (build-viewer-app.sh) unless --app names a built
# "Ketchup Viewer.app". Close any running Kečup Viewer first: the check starts
# and kills its own. Its log is ~/Library/Logs/Ketchup Viewer/viewer.log,
# written by release builds only.
set -euo pipefail

repo="$(cd "$(dirname "$0")/../.." && pwd)"
version="$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' "$repo/Cargo.toml")"
output="$repo/artifacts/macos-viewer/$version"
identifier=sk.ketchup.viewer
app=""
timeout=30
while [ $# -gt 0 ]; do
    case "$1" in
        --output) output="$2"; shift 2 ;;
        --app) app="$2"; shift 2 ;;
        *) echo "unknown argument: $1" >&2; exit 2 ;;
    esac
done
if [ -z "$app" ]; then
    "$repo/scripts/macos/build-viewer-app.sh" --output "$output"
    app="$output/Ketchup Viewer.app"
fi
# LaunchServices starts the resolved path (/tmp is /private/tmp), which
# viewer_pids matches against (Mac message 6602).
app="$(cd "$app" && pwd -P)"
executable="$app/Contents/MacOS/ketchup-viewer"
[ -x "$executable" ] || { echo "no Viewer executable in $app" >&2; exit 2; }
if pgrep -x ketchup-viewer >/dev/null; then
    echo "a Kečup Viewer is running; close it first: $(pgrep -lx ketchup-viewer | tr '\n' ' ')" >&2
    exit 2
fi
echo "Mac: $(scutil --get ComputerName 2>/dev/null || hostname), $(sysctl -n machdep.cpu.brand_string), macOS $(sw_vers -productVersion)"
echo "Viewer: $app ($(git -C "$repo" rev-parse --short HEAD))"

fixtures="$repo/crates/ketchup-app/tests/fixtures/viewer_round_trip"
changed="$repo/crates/ketchup-viewer/tests/fixtures/changed-model.ketchup-view"
work="$output/robustness"
rm -rf "$work"
mkdir -p "$work/model" "$work/changed" "$work/earlier" "$work/damaged"
cp "$fixtures/model.ketchup-view" "$work/model/model.ketchup-view"
cp "$fixtures/android.ketchup-comments" "$work/model/saved.ketchup-comments"
cp "$changed" "$work/changed/changed-model.ketchup-view"
# Alone in its folder: its own package is not beside it.
cp "$fixtures/android.ketchup-comments" "$work/earlier/earlier.ketchup-comments"
size="$(wc -c <"$fixtures/model.ketchup-view")"
head -c "$((size / 2))" "$fixtures/model.ketchup-view" >"$work/damaged/cut.ketchup-view"
cp "$repo/pic/splash.png" "$work/damaged/picture.ketchup-view"
printf '{"format":"something-else","version":1}' >"$work/damaged/other.ketchup-comments"
started_at="$work/.started"
touch "$started_at"

log="$HOME/Library/Logs/Ketchup Viewer/viewer.log"
mark=0
pid=""

viewer_pids() { pgrep -f "^$executable" || true; }

quit() {
    pkill -f "^$executable" 2>/dev/null || true
    for _ in $(seq 1 20); do
        [ -z "$(viewer_pids)" ] && return 0
        sleep 0.25
    done
    pkill -9 -f "^$executable" 2>/dev/null || true
}

fail() {
    echo "FAIL $1"
    [ -e "$log" ] && { echo "---- viewer.log since the step"; since; }
    quit
    exit 1
}

pass() {
    echo "PASS $1"
    echo "     $2"
}

# The Viewer's log since the last mark.
since() { [ -e "$log" ] && tail -c "+$((mark + 1))" "$log" || true; }

# Starts a new part of the log for the next wait.
next() { mark="$( [ -e "$log" ] && wc -c <"$log" || echo 0)"; }

# The first line since the mark matching $1, waited for at most $2 seconds.
wait_for() {
    local seconds="${2:-$timeout}" line
    for _ in $(seq 1 "$((seconds * 4))"); do
        line="$(grep -E -m1 "$1" <<<"$(since)" || true)"
        if [ -n "$line" ]; then
            echo "$line"
            return 0
        fi
        sleep 0.25
    done
    return 1
}

# Whether every running Viewer is hidden, as `open -j` left it: "true" or what
# AppKit says. NSRunningApplication needs no Automation permission.
hidden() {
    osascript -l JavaScript -e '
        ObjC.import("AppKit");
        var apps = $.NSRunningApplication.runningApplicationsWithBundleIdentifier("'"$identifier"'");
        var all = apps.count > 0;
        for (var i = 0; i < apps.count; i++) { all = all && apps.objectAtIndex(i).hidden; }
        all;' 2>&1
}

# Hands the file $1 to the Viewer as Finder does, starting it if needed.
hand_over() {
    open -g -j -a "$app" "$1"
}

# The Viewer runs as the same process, never panicked, stayed hidden, and the
# Mac kept no crash report of it.
assert_alive() {
    [ "$(viewer_pids)" = "$pid" ] || fail "$1: the Viewer process $pid is gone (now: $(viewer_pids))"
    # Matched in the text, not by grep -q, whose early exit pipefail counts.
    if [[ "$(since)" == *panicked* ]]; then fail "$1: the Viewer panicked"; fi
    local shown
    shown="$(hidden)"
    [ "$shown" = true ] || fail "$1: the Viewer did not stay hidden (AppKit hidden: $shown); a window may have shown"
    local reports
    reports="$(find "$HOME/Library/Logs/DiagnosticReports" -newer "$started_at" \
        \( -name 'ketchup-viewer*' -o -name 'Ketchup Viewer*' \) 2>/dev/null || true)"
    [ -z "$reports" ] || fail "$1: the Mac kept crash reports: $reports"
}

opened=""
# Starts the Viewer hidden with the file $1, waits for the log line $2 and
# keeps it in $opened, the process in $pid.
start_with() {
    next
    hand_over "$1"
    opened="$(wait_for "$2")" ||
        fail "$3: $(basename "$1") did not open at the start (does the hidden Viewer draw no frames?)"
    pid="$(viewer_pids)"
    if [ -z "$pid" ] || [ "$(wc -w <<<"$pid")" -ne 1 ]; then
        fail "$3: expected one Viewer process, found: $pid"
    fi
}

# Hands over the damaged file $1, refused with $2, and checks the open model stays.
refused() {
    next
    hand_over "$work/damaged/$1"
    local line kept
    line="$(wait_for "$2")" || fail "$3: no refusal of $1"
    kept="$(wait_for 'Still open: ' 5)" || fail "$3: the log does not say what stayed open after $1"
    kept="${kept#*] }"
    [ "$kept" = "$still" ] || fail "$3: after $1 the open model changed: $kept, was $still"
    pass "$3 $4 refused, the model open before stays open" "$line"
    echo "     $kept"
    assert_alive "$3"
}

# 1. Damaged and foreign files.
start_with "$work/model/model.ketchup-view" 'Opened model\.ketchup-view: [0-9]+ components' 1
still="Still open: ${opened#*: }"
echo "     $opened"
assert_alive 1
refused cut.ketchup-view 'viewer\.package\.invalid' 1a "cut-short package"
refused picture.ketchup-view 'viewer\.package\.invalid' 1b "PNG picture named as a package"
refused other.ketchup-comments 'viewer\.package\.invalid' 1c "JSON of another kind named as comments"
quit

# 2. Comments of the earlier export on the changed one.
start_with "$work/changed/changed-model.ketchup-view" \
    'Opened changed-model\.ketchup-view: [0-9]+ components, [0-9]+ scenes, 0 comments' 2
next
hand_over "$work/earlier/earlier.ketchup-comments"
line="$(wait_for 'comments\.export.*These comments belong to a different export|viewer\.comments\.package')" ||
    fail "2: the comments of the earlier export were not refused"
[[ "$line" == *comments.export* ]] || fail "2: refused as comments whose package is elsewhere, not as another export's: $line"
pass "2 comments of another export refused" "$line"
assert_alive 2
if [[ "$(since)" == *"Opened earlier.ketchup-comments"* ]]; then fail "2: the comments opened on the changed export"; fi
quit

# 3. A saved comments file across kill -9 and a new start.
before="$(shasum -a 256 "$work/model/saved.ketchup-comments" | cut -d' ' -f1)"
start_with "$work/model/saved.ketchup-comments" \
    'Opened saved\.ketchup-comments: [0-9]+ components, [0-9]+ scenes, 1 comments' 3
first="$opened"
assert_alive 3
sleep 2
kill -9 "$pid"
for _ in $(seq 1 20); do [ -z "$(viewer_pids)" ] && break; sleep 0.25; done
[ -z "$(viewer_pids)" ] || fail "3: the Viewer still runs after kill -9"
killed="$(shasum -a 256 "$work/model/saved.ketchup-comments" | cut -d' ' -f1)"
[ "$killed" = "$before" ] || fail "3: the saved comments changed when the Viewer was killed: $before before, $killed after"
start_with "$work/model/saved.ketchup-comments" \
    'Opened saved\.ketchup-comments: [0-9]+ components, [0-9]+ scenes, 1 comments' 3
assert_alive 3
after="$(shasum -a 256 "$work/model/saved.ketchup-comments" | cut -d' ' -f1)"
[ "$after" = "$before" ] || fail "3: the saved comments changed across the new start: $before before, $after after"
stray="$(find "$work/model" -name '*.part' -o -name '.*.tmp' 2>/dev/null || true)"
[ -z "$stray" ] || fail "3: the Viewer left partial files beside the comments: $stray"
pass "3 saved comments survive kill -9 and a new start" "$opened"
echo "     before kill: $first"
echo "     SHA-256 before $before, after kill -9 $killed, after the new start $after"
quit
echo "ALL PASSED"
