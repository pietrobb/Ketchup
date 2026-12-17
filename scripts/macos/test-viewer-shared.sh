#!/bin/bash
# V9 on macOS without a window: the shared Viewer (crates/ketchup-viewer, the
# same code Viewer.app runs) shows the author's scenes, notes and dimensions
# and writes a comment with an arrow, drawn on the Mac's own GPU (Metal) by
# egui_kittest offscreen. No window opens: the tests render into textures and
# drive the Viewer through its accessibility tree.
#   scenes      the scene buttons switch camera, visibility, style and section
#   notes       a tapped part shows its definition note, material and size
#   dimensions  the scene's dimensions are drawn where they project, also in
#               perspective, and "Show dimensions" hides them
#   comment     a comment with a name and an arrow onto a part keeps the
#               customer's view and travels in the saved comments
#   pixels      the model itself is drawn by the GPU at its projected place
#
#   scripts/macos/test-viewer-shared.sh [--output DIR]
#
# Writes DIR/test-viewer-shared.log (full cargo output) and prints one line
# per area; exits 1 when any test fails, is missing or the GPU is not Metal.
# The same steps in a real Viewer.app window wait for the operator's consent
# to a visible window.
set -euo pipefail

repo="$(cd "$(dirname "$0")/../.." && pwd)"
output="$repo/artifacts/macos-viewer/shared"
while [ $# -gt 0 ]; do
    case "$1" in
        --output) output="$2"; shift 2 ;;
        *) echo "unknown argument: $1" >&2; exit 2 ;;
    esac
done
[ "$(uname -s)" = Darwin ] || { echo "run this on a Mac" >&2; exit 2; }
mkdir -p "$output"
log="$output/test-viewer-shared.log"
echo "Mac: $(scutil --get ComputerName 2>/dev/null || hostname), $(sysctl -n machdep.cpu.brand_string), macOS $(sw_vers -productVersion)"
echo "Viewer: $(git -C "$repo" rev-parse --short HEAD)"

areas=(
    "scenes app::tests::package_open_selection_and_scenes_preserve_source_data_and_failed_open_state"
    "scenes app::tests::perspective_is_on_by_default_and_the_switch_holds_for_fit_views_and_scenes"
    "notes app::tests::package_open_selection_and_scenes_preserve_source_data_and_failed_open_state"
    "dimensions app::tests::scene_dimensions_are_drawn_where_they_project_and_switch_off"
    "comment app::tests::customer_comments_restore_their_view_keep_arrows_on_parts_and_travel_offline"
    "pixels app::tests::native_viewport_shows_the_rendered_model_at_its_projected_position"
    "pixels gpu_tests::package_instances_visibility_selection_edges_and_section_change_gpu_pixels"
)
tests=()
for entry in "${areas[@]}"; do
    name="${entry#* }"
    case " ${tests[*]-} " in *" $name "*) ;; *) tests+=("$name") ;; esac
done

status=0
(cd "$repo" && cargo test --locked -p ketchup-viewer --lib -- --exact \
    --test-threads=1 "${tests[@]}") >"$log" 2>&1 || status=$?
# Captured output would split libtest's "test … ok" lines, so the adapter
# the tests drew on is read in a second run of one GPU test.
probe="$output/gpu-probe.log"
(cd "$repo" && cargo test --locked -p ketchup-viewer --lib -- --exact --nocapture \
    gpu_tests::axes_and_grid_are_drawn_behind_the_model_and_ignore_the_section) >"$probe" 2>&1 || status=$?

failed=0
gpu="$(grep -m1 '^GPU probe:' "$probe" || true)"
case "$gpu" in
    *Metal*) echo "GPU: ${gpu#GPU probe: }" ;;
    *) echo "FAIL gpu: no Metal adapter in $probe (${gpu:-no GPU probe line})"; failed=1 ;;
esac
for area in scenes notes dimensions comment pixels; do
    line="ok"
    for entry in "${areas[@]}"; do
        [ "${entry%% *}" = "$area" ] || continue
        name="${entry#* }"
        if ! grep -q "^test $name \.\.\. ok$" "$log"; then
            line="FAIL ($name)"
            failed=1
        fi
    done
    echo "$area: $line"
done
if [ "$status" -ne 0 ] || [ "$failed" -ne 0 ]; then
    echo "FAIL: cargo test exit $status; see $log"
    exit 1
fi
echo "PASS: $(grep -c '\.\.\. ok$' "$log") tests; log $log"
