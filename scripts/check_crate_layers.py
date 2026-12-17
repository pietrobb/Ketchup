"""Workspace crates form layers: a crate may depend only on crates of a lower layer.

The table below is the one statement of the architecture. A new crate must be
placed in it, and a dependency that points sideways or upward fails, so the
assistant and PDM crates can never become dependencies of the model or geometry.
Only normal `[dependencies]` count; tests may use any crate.

No source module or integration-test file of any crate may exceed
MAX_MODULE_LINES. Modules that were
already larger are listed in OVERSIZED with their size: they may shrink but not
grow, and an entry must be removed once its module fits the limit. A production
module past FREEZE_AT_LINES must be listed in FROZEN_MODULES and may not grow; nor may
its entry, against where the branch left main (freeze_base). Production
functions follow the same rule with MAX_FUNCTION_LINES and LONG_FUNCTIONS: a
long function is split into named steps, never extended.

Test files are named after the behavior they check (push_pull, save_reopen),
never after a milestone, gate or slice (gate_d, m120_, assistant_m7, live_bridge_s4).
"""

import ast
import os
import re
import subprocess
import sys
import tomllib
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from source_roots import package_files, package_of  # noqa: E402

LAYERS = {
    # Below the log of ketchup-rejection, which opens its file in the user's folder
    # through it (review 2026-11-13 R1113-SEC-601).
    "ketchup-user-files": -1,
    "ketchup-tolerance": 0,
    "ketchup-rejection": 0,
    "ketchup-test-env": 0,
    "ketchup-test-gpu": 0,
    "ketchup-macos-open": 0,
    "ketchup-geometry": 1,
    "ketchup-dwg": 1,
    "ketchup-skp": 1,
    "ketchup-model": 2,
    "ketchup-exact": 2,
    "ketchup-interaction": 3,
    "ketchup-assistant": 3,
    "ketchup-analysis": 3,
    "ketchup-pdm": 3,
    "ketchup-manufacturing": 3,
    "ketchup-program": 4,
    # The scheduler's program worker evaluates programs (review PRG-M1).
    "ketchup-scheduler": 5,
    "ketchup-application": 6,
    "ketchup-mcp": 5,
    "ketchup-headless": 7,
    "ketchup-app": 7,
    "ketchup-viewer": 2,
    "ketchup-view-format": 1,
}

MAX_MODULE_LINES = 5_000

# Integration-test files that were already larger (review TST-1). The last five
# were split into child modules by theme; new tests go into a file named after
# the behavior they check.
OVERSIZED = {}

# Modules AGENTS.md §6 forbids to grow, with their size: new code goes into new
# modules, and an entry is lowered whenever its module shrinks (review UI-7).
FROZEN_MODULES = {
    "crates/ketchup-app/src/lib.rs": 2194,
    "crates/ketchup-model/src/document.rs": 373,
    # They kept growing past 3 000 lines (review 2026-11-07 P3).
    "crates/ketchup-manufacturing/src/fabrication.rs": 4154,
    "crates/ketchup-model/src/import/dxf.rs": 4370,
    # Past FREEZE_AT_LINES when the check began to require it (review 2026-11-08 TST-253);
    # live_bridge.rs and exact_worker.rs are the ones that review found growing.
    "crates/ketchup-app/src/app/drawing.rs": 3651,
    "crates/ketchup-app/src/app/structure.rs": 3390,
    "crates/ketchup-app/src/app/transform.rs": 3876,
    "crates/ketchup-app/src/app/viewport.rs": 4543,
    "crates/ketchup-app/src/assembly_ui.rs": 3174,
    "crates/ketchup-app/src/feature_history_ui.rs": 3257,
    "crates/ketchup-app/src/live_bridge.rs": 3325,
    "crates/ketchup-application/src/planner.rs": 4203,
    "crates/ketchup-application/src/validation.rs": 4049,
    "crates/ketchup-assistant/src/sidecar.rs": 3879,
    "crates/ketchup-geometry/src/sketch.rs": 3055,
    "crates/ketchup-headless/src/protocol.rs": 2935,
    "crates/ketchup-model/src/drawing.rs": 4442,
    "crates/ketchup-model/src/exact_product.rs": 4210,
    "crates/ketchup-model/src/persistence.rs": 4253,
    "crates/ketchup-model/src/persistence/legacy.rs": 4674,
    "crates/ketchup-model/src/shared_change.rs": 3191,
    "crates/ketchup-program/src/eval.rs": 3192,
    "crates/ketchup-scheduler/src/exact_worker.rs": 4180,
    "crates/ketchup-scheduler/src/lib.rs": 3038,
}

# A production module past this size must be listed in FROZEN_MODULES (review
# 2026-11-08 TST-253), so it stops growing when it crosses it, not when a review finds it.
FREEZE_AT_LINES = 3_000

MAX_FUNCTION_LINES = 400

# Production functions that were already longer, with their length. They may
# shrink but not grow; an entry is removed once its function fits the limit.
LONG_FUNCTIONS = {
    "crates/ketchup-app/src/assembly_ui.rs::show_assembly_editor_content": 729,
    "crates/ketchup-app/src/feature_history_ui.rs::show_feature_history_content": 628,
    "crates/ketchup-application/src/append_feature.rs::plan_feature_kind": 616,
    "crates/ketchup-application/src/creation.rs::plan_creation": 411,
    "crates/ketchup-application/src/planner.rs::plan_assistant_cad_edit_program_with_outputs": 1721,
    "crates/ketchup-application/src/validation.rs::assistant_assembly_retention_report": 455,
    "crates/ketchup-application/src/validation.rs::assistant_hardware_manufacturing_report": 431,
    "crates/ketchup-application/src/validation.rs::assistant_validation_context_base": 602,
    "crates/ketchup-model/src/document/digest_v3.rs::feature_kind": 601,
    "crates/ketchup-model/src/document/product_validation.rs::validate_features": 606,
    "crates/ketchup-model/src/document/proposal_analysis.rs::authoritative_dependencies": 733,
    "crates/ketchup-model/src/document/solid_tool.rs::clone_definition_and_repoint": 404,
    "crates/ketchup-model/src/exact_brep_graph/compiler.rs::compile_node": 474,
    "crates/ketchup-model/src/persistence/legacy.rs::read_product": 1333,
    "crates/ketchup-model/src/shared_change.rs::commit_occurrence_fork_change": 543,
    "crates/ketchup-model/src/shared_change.rs::project_occurrence_fork_impact": 457,
    "crates/ketchup-program/src/eval.rs::builtins": 674,
    "crates/ketchup-scheduler/src/exact_worker.rs::evaluate_exact_brep_graph": 491,
}

# A test checks one behavior; a longer one is several scenarios in one, and its
# first failing assert hides whether the rest still work.
MAX_TEST_LINES = 300

# Tests that were already longer, with their length. They may shrink but not
# grow; an entry is removed once its test fits the limit.
LONG_TESTS = {
    "crates/ketchup-app/src/live_bridge/product_integration_tests.rs::original_v9_nightstand_guarded_physical_repair_has_one_undo_and_verified_geometry": 489,
    "crates/ketchup-app/src/tests/exact_modeling.rs::contained_circle_subtract_intersect_split_and_containing_union_round_trip_atomically": 335,
    "crates/ketchup-app/src/tests/exact_modeling.rs::contained_slanted_polygon_solid_tools_round_trip_atomically": 398,
    "crates/ketchup-app/src/tests/exact_modeling.rs::mixed_extrusion_and_imported_exact_occurrences_route_through_solid_tools": 321,
    "crates/ketchup-app/tests/capstone_chain.rs::empty_document_manual_ux_capstone_has_rendered_and_native_exact_evidence": 305,
    "crates/ketchup-app/tests/capstone_chain.rs::the_manual_capstone_runs_end_to_end_through_the_designed_shell": 342,
    "crates/ketchup-app/tests/face_workflow_ui.rs::line_click_preview_exact_length_cancel_undo_and_save_open_are_canonical": 419,
    "crates/ketchup-app/tests/file_workflow/cad_imports.rs::file_import_dxf_reviews_and_commits_one_canonical_profile_transaction_offscreen": 471,
    "crates/ketchup-app/tests/file_workflow/cad_imports.rs::file_import_exact_step_preserves_a_real_nested_repeated_xde_assembly_offscreen": 344,
    "crates/ketchup-app/tests/instanced_rendering.rs::garden_studio_gpu_camera_frames": 333,
    "crates/ketchup-application/tests/cad_program/joints_patterns_and_targets.rs::one_physical_pin_joint_operation_creates_both_hole_rows_atomically": 305,
    "crates/ketchup-application/tests/cad_program/profiles_and_construction.rs::public_nested_assembly_joint_motion_drawing_round_trip_is_branch_exact": 371,
    "crates/ketchup-application/tests/evaluation_deadline.rs::physical_recipe_save_open_history_recomputes_full_exact_without_cached_evidence": 385,
    "crates/ketchup-application/tests/workflow_trace.rs::original_shared_side_make_unique_preserves_physical_holes_and_recipe": 332,
    "crates/ketchup-model/tests/pad_pocket.rs::face_supported_pocket_and_topology_history_make_unique_losslessly": 453,
    "crates/ketchup-model/tests/workplane_sketch.rs::all_principal_planes_and_one_resolved_planar_face_support_are_canonical": 310,
    "crates/ketchup-scheduler/tests/exact_brep_graph/exchange_booleans_and_lofts.rs::worker_binds_multiple_imported_sources_by_digest_for_boolean_and_mesh": 375,
    "crates/ketchup-scheduler/tests/exact_brep_graph/surfaces_offsets_and_finishes.rs::through_cut_uses_safe_bounds_for_revolve_loft_and_imported_exact_bodies": 332,
    "crates/ketchup-scheduler/tests/exact_brep_graph/surfaces_offsets_and_finishes.rs::worker_rebinds_topology_selected_finishes_and_rejects_lost_provenance": 376,
}


# A milestone, gate or slice label as one word of a snake_case file name.
MILESTONE_WORD = re.compile(r"(?:^|_)(?:gate(?:_[a-z]?\d+[a-z]?|_[a-z])?|[ms]\d+[a-z]?)(?:_|$)")


def workspace_dependencies(root):
    """{crate: [workspace crates it depends on]} from every crates/*/Cargo.toml.

    A path dependency outside crates/ (a vendored third_party library) is not a workspace layer.
    """
    crates = (root / "crates").resolve()
    graph = {}
    for manifest in sorted((root / "crates").glob("*/Cargo.toml")):
        data = tomllib.loads(manifest.read_text(encoding="utf-8"))
        dependencies = data.get("dependencies", {})
        graph[data["package"]["name"]] = sorted(
            name
            for name, spec in dependencies.items()
            if isinstance(spec, dict)
            and "path" in spec
            and (manifest.parent / spec["path"]).resolve().parent == crates
        )
    return graph


def violations(graph, layers=LAYERS):
    problems = []
    for crate, dependencies in graph.items():
        if crate not in layers:
            problems.append(f"{crate}: not placed in a layer")
            continue
        for dependency in dependencies:
            if dependency not in layers:
                problems.append(f"{crate} -> {dependency}: {dependency} not placed in a layer")
            elif layers[dependency] >= layers[crate]:
                problems.append(
                    f"{crate} (layer {layers[crate]}) -> {dependency} "
                    f"(layer {layers[dependency]}): dependencies must point to a lower layer"
                )
    return problems


def module_sizes(root):
    """{"crates/<crate>/{src,tests}/...rs": line count} for every crate source
    module and integration-test file."""
    return {
        path.relative_to(root).as_posix(): len(path.read_text(encoding="utf-8").splitlines())
        for pattern in ("src/**/*.rs", "tests/**/*.rs")
        for path in package_files(root, pattern)
    }


def oversized_modules(sizes, limit=MAX_MODULE_LINES, oversized=OVERSIZED):
    problems = []
    for module, lines in sizes.items():
        allowed = oversized.get(module, limit)
        if lines > allowed:
            problems.append(f"{module}: {lines} lines, limit {allowed}; split it into modules")
    for module, recorded in oversized.items():
        if sizes.get(module, 0) <= limit:
            problems.append(f"{module}: fits {limit} lines now; remove it from OVERSIZED")
        elif sizes[module] < recorded:
            problems.append(f"{module}: shrank to {sizes[module]} lines; lower OVERSIZED to it")
    return problems


def unfrozen_large_modules(sizes, limit=FREEZE_AT_LINES, frozen=FROZEN_MODULES):
    """Production modules past `limit` lines that FROZEN_MODULES does not list: the
    check names one as it crosses the size, not a later review (review 2026-11-08 TST-253)."""
    return [
        f"{module}: {lines} lines, over {limit}; split it or add it to FROZEN_MODULES"
        for module, lines in sorted(sizes.items())
        if lines > limit and module not in frozen and not is_test_module(Path(module))
    ]


def raised_frozen_entries(frozen, base_frozen, base_sizes, limit=FREEZE_AT_LINES):
    """Entries of FROZEN_MODULES higher than in the commit before, or added past
    `limit`: the list is a ratchet, not a record each change writes its own size into
    (review 2026-11-09 R1109-TST-305)."""
    problems = []
    for module, recorded in sorted(frozen.items()):
        if module in base_frozen:
            if recorded > base_frozen[module]:
                problems.append(
                    f"{module}: frozen at {base_frozen[module]} before this change, {recorded}"
                    " now; FROZEN_MODULES may only go down, put new code in a new module")
        elif recorded > max(limit, base_sizes.get(module, 0)):
            problems.append(
                f"{module}: added to FROZEN_MODULES at {recorded}, past {limit}; "
                f"split it so it stays under {limit} lines")
    return problems


def frozen_modules_of(text):
    """FROZEN_MODULES as `text`, a version of this file, sets it."""
    for node in ast.parse(text).body:
        if isinstance(node, ast.Assign) and any(
                isinstance(target, ast.Name) and target.id == "FROZEN_MODULES"
                for target in node.targets):
            return ast.literal_eval(node.value)
    return {}


# What FROZEN_MODULES is compared with in a pull request's merge commit, which has the
# target branch as its first parent, so CI checks out two commits.
FREEZE_BASE = "HEAD^1"


def freeze_base(root, environ=os.environ):
    """The commit FROZEN_MODULES is compared with: the one KETCHUP_FREEZE_BASE names (CI
    names main before a push to it), else where the branch left origin/main, so an entry
    raised in any commit of the branch fails, not only in its last (review 2026-11-10
    R1110-TST-400), else FREEZE_BASE when HEAD is a merge commit. Else None: compared
    with HEAD^1, a branch without origin/main checked its last commit alone, silently
    (review 2026-11-12 P3)."""
    if environ.get("KETCHUP_FREEZE_BASE"):
        return environ["KETCHUP_FREEZE_BASE"]
    merge_base = subprocess.run(["git", "merge-base", "HEAD", "origin/main"], cwd=root,
                                capture_output=True, text=True)
    if merge_base.returncode == 0:
        return merge_base.stdout.strip()
    parents = subprocess.run(["git", "rev-list", "--parents", "-n", "1", "HEAD"], cwd=root,
                             capture_output=True, text=True)
    return FREEZE_BASE if len(parents.stdout.split()) > 2 else None


def frozen_list_problems(root, frozen=FROZEN_MODULES, environ=os.environ):
    base = freeze_base(root, environ)
    if base is None:
        return ["scripts/check_crate_layers.py: no origin/main to compare FROZEN_MODULES "
                "with, and HEAD is no merge commit; fetch origin main or set "
                "KETCHUP_FREEZE_BASE to the commit the change starts from"]

    def at_base(path):
        shown = subprocess.run(["git", "show", f"{base}:{path}"], cwd=root,
                               capture_output=True, text=True, encoding="utf-8")
        return shown.stdout if shown.returncode == 0 else None

    base_text = at_base("scripts/check_crate_layers.py")
    if base_text is None:
        return [f"scripts/check_crate_layers.py: not readable at {base}; FROZEN_MODULES "
                "needs the commit it is compared with fetched"]
    base_frozen = frozen_modules_of(base_text)
    base_sizes = {module: len((at_base(module) or "").splitlines())
                  for module in frozen if module not in base_frozen}
    return raised_frozen_entries(frozen, base_frozen, base_sizes)


def grown_frozen_modules(sizes, frozen=FROZEN_MODULES):
    problems = []
    for module, recorded in frozen.items():
        lines = sizes.get(module, 0)
        if lines > recorded:
            problems.append(
                f"{module}: {lines} lines, frozen at {recorded}; put new code in a new module"
            )
        elif lines < recorded:
            problems.append(f"{module}: shrank to {lines} lines; lower FROZEN_MODULES to it")
    return problems


# A function item, rustfmt-formatted: its body closes on a `}` at the same indent.
FUNCTION = re.compile(r'^(\s*)(?:pub(?:\([^)]*\))? )?(?:(?:const|async|unsafe|extern "C")\s+)*fn (\w+)')
TEST_MODULE = re.compile(r"^(\s*)mod \w+ \{$")


def function_lengths(path):
    """{name: lines} for every function of one module, inline test modules skipped."""
    lines = path.read_text(encoding="utf-8").splitlines()
    lengths = {}
    index = 0
    while index < len(lines):
        test_module = TEST_MODULE.match(lines[index])
        if test_module and index and lines[index - 1].strip() == "#[cfg(test)]":
            index = lines.index(test_module.group(1) + "}", index + 1) + 1
            continue
        function = FUNCTION.match(lines[index])
        if function:
            indent, name = function.groups()
            opening = index
            while not lines[opening].rstrip().endswith(("{", ";", "}")):
                opening += 1
            if lines[opening].rstrip().endswith("{"):
                closing = lines.index(indent + "}", opening + 1)
                lengths[name] = max(lengths.get(name, 0), closing - index + 1)
        index += 1
    return lengths


def is_test_module(relative):
    """A file of tests: under a `tests` directory, `tests.rs` or `*_tests.rs`."""
    return "tests" in relative.parts[:-1] or relative.stem == "tests" or relative.stem.endswith("_tests")


def long_functions(root, limit=MAX_FUNCTION_LINES):
    """{"crates/<crate>/src/...rs::name": lines} for production functions over the limit."""
    return {
        f"{path.relative_to(root).as_posix()}::{name}": length
        for path in package_files(root, "src/**/*.rs")
        if not is_test_module(path.relative_to(root))
        for name, length in function_lengths(path).items()
        if length > limit
    }


def long_tests(root, limit=MAX_TEST_LINES):
    """{"crates/<crate>/...rs::name": lines} for functions of test files over the limit."""
    return {
        f"{path.relative_to(root).as_posix()}::{name}": length
        for path in package_files(root)
        if is_test_module(path.relative_to(root))
        for name, length in function_lengths(path).items()
        if length > limit
    }


def oversized_functions(
    lengths,
    recorded=LONG_FUNCTIONS,
    limit=MAX_FUNCTION_LINES,
    table="LONG_FUNCTIONS",
    remedy="split it into named steps",
):
    problems = []
    for function, length in lengths.items():
        allowed = recorded.get(function, limit)
        if length > allowed:
            problems.append(f"{function}: {length} lines, limit {allowed}; {remedy}")
    for function, length in recorded.items():
        if function not in lengths:
            problems.append(f"{function}: fits {limit} lines now; remove it from {table}")
        elif lengths[function] < length:
            problems.append(f"{function}: shrank to {lengths[function]} lines; lower {table} to it")
    return problems


def oversized_tests(lengths, recorded=LONG_TESTS, limit=MAX_TEST_LINES):
    return oversized_functions(
        lengths, recorded, limit, "LONG_TESTS", "split it into one test per behavior"
    )


def test_files(root):
    """Every Rust test file: integration tests and unit-test modules of each crate."""
    return [
        path.relative_to(root).as_posix()
        for pattern in ("tests/**/*.rs", "src/**/*tests*.rs")
        for path in package_files(root, pattern)
    ]


def milestone_named_tests(paths):
    return [
        f"{path}: name the test file after the behavior it checks, not a milestone or gate"
        for path in paths
        if MILESTONE_WORD.search(Path(path).stem)
    ]


# Vector and matrix arithmetic lives in ketchup_geometry::linalg; written out
# again elsewhere it drifts (singularity thresholds, row/column layout).
HAND_WRITTEN_LINEAR_ALGEBRA = (
    re.compile(r"\bfn (?:dot|cross|determinant)\d*\("),
    re.compile(r"\b(\w+)\[1\] \* (\w+)\[2\] - \1\[2\] \* \2\[1\]"),
    re.compile(r"\b(\w+)\[0\] \* (\w+)\[0\] \+ \1\[1\] \* \2\[1\]"),
    re.compile(r"\blet determinant = (?!.*\b(?:determinant|dot|cross2?)\()"),
    # A free vector helper (methods of a type such as Transform are its API).
    re.compile(
        r"\bfn (?:normalize|sub|transform_point)\d*\((?!&?self\b)\w+: (?:\[f(?:32|64); [23]\]|Point\b|Vec3\b)"
    ),
)
# The remaining hand-written spots per file; the counts may only fall.
LINEAR_ALGEBRA = {
    "crates/ketchup-analysis/src/fea.rs": 1,
    # GPU single-precision wrapper over linalg::normalize.
    "crates/ketchup-app/src/renderer.rs": 1,
    # 2D wrapper over Affine3::transform_point that checks the coordinate range.
    "crates/ketchup-manufacturing/src/dxf_export.rs": 1,
    # 2D point difference written before linalg::sub2 existed.
    "crates/ketchup-program/src/contact_polygon.rs": 1,
}


def linear_algebra_counts(root):
    """{"crates/...rs": hits} for hand-written linear algebra outside ketchup-geometry."""
    counts = {}
    for path in package_files(root):
        module = path.relative_to(root).as_posix()
        if module.startswith("crates/ketchup-geometry/"):
            continue
        hits = sum(
            1
            for line in path.read_text(encoding="utf-8").splitlines()
            if any(pattern.search(line) for pattern in HAND_WRITTEN_LINEAR_ALGEBRA)
        )
        if hits:
            counts[module] = hits
    return counts


def hand_written_linear_algebra(counts, recorded=LINEAR_ALGEBRA):
    problems = []
    for module, hits in counts.items():
        allowed = recorded.get(module, 0)
        if hits > allowed:
            problems.append(
                f"{module}: {hits} hand-written dot/cross/determinant/matrix products, "
                f"limit {allowed}; use ketchup_geometry::linalg"
            )
    for module, allowed in recorded.items():
        if counts.get(module, 0) < allowed:
            problems.append(
                f"{module}: hand-written linear algebra fell to {counts.get(module, 0)}; "
                "lower LINEAR_ALGEBRA to it"
            )
    return problems


# Numeric `as` casts truncate, wrap or round without saying so, and `#[allow(` or
# `#[expect(` switches a lint off; both are counted per crate in production source and may
# only fall (review 2026-11-20 ac P3: `#[expect(` went uncounted; review 2026-11-21 ac P3:
# so did `#[cfg_attr(…, allow(…))]`, on one line or broken over several).
NUMERIC_CAST = re.compile(r"\bas\s+(?:[ui](?:8|16|32|64|128|size)|f32|f64)\b")
LINT_ALLOW = re.compile(
    r"#!?\[\s*(?:cfg_attr\s*\((?:[^\[\]()]|\((?:[^()]|\([^()]*\))*\))*?,\s*)?(?:allow|expect)\s*\(")
# Each `unsafe` block, fn and impl is counted too: one allowance may cover any number of
# them (review 2026-11-13 P3: four new blocks under one module-wide allow went uncounted).
UNSAFE = re.compile(r"\bunsafe\b")
STRING = re.compile(r'"(?:[^"\\]|\\.)*"')
CASTS_AND_ALLOWS = {
    "ketchup-analysis allows": 1,
    "ketchup-analysis casts": 6,
    # Includes the audited WSAPoll / poll of live_bridge::transport::wait_readable (SEC-61)
    # and PR #21 running_programs: Toolhelp32, audited (live_bridge::running_programs;
    # #2687: each Supervisor instance reads the MCP servers in its own folder). Its one
    # module-wide allowance became one on each of the three items that call the system
    # (review 2026-11-04 P3: the module-wide one let new unsafe code in), so 12 -> 14.
    # ReplaceFileW of live_bridge::mcp_config (review 2026-11-04 r19 P3: an AI client's
    # configuration is swapped in one step and keeps its ACL), so 14 -> 15.
    # geteuid of live_bridge::mcp_config (review 2026-11-08 SEC-241: under sudo root writes
    # only where the user the file is named for owns), so 15 -> 16.
    # GetFileInformationByHandleEx(FileIdInfo) of app::written_drawings (review 2026-11-08:
    # on ReFS the 64-bit file index does not tell one file from another), so 16 -> 17.
    # GetShortPathNameW of app::project_drawings (review 2026-11-09 R1109-MF-304: an 8.3
    # name in a set's list is the folder the file system gives it), so 17 -> 18.
    # GetStdHandle/AttachConsole of the binary's console::attach_parent_console (feedback
    # 2026-11-10: the windowed release printed `--version` to no console), so 18 -> 19.
    # Becoming another user under sudo moved to ketchup-user-files, one allowance on each
    # item (review 2026-11-13 R1113-SEC-600..602, P3: a module-wide one hid 4 unsafe blocks),
    # so 19 -> 18. `#[expect(` counted too (review 2026-11-20 ac P3): theme's four on
    # casts are gone with the casts, its one on push_arc's seven SVG arc parameters stays,
    # so 18 -> 19, and 216 -> 208 casts. SHGetKnownFolderPath of live_bridge::write_policy
    # (review 2026-11-20 ac P3: the Startup folders where the shell keeps them, not as
    # %APPDATA% names them), so 19 -> 20. `#[cfg_attr(…, allow(…))]` counted too (review
    # 2026-11-21 ac P3): ten on items used on some platforms only, so 20 -> 30.
    "ketchup-app allows": 30,
    "ketchup-app casts": 191,
    # One `#[expect(` on the CAM review's export (review 2026-11-20 ac P3), so 9 -> 10.
    "ketchup-application allows": 10,
    "ketchup-application casts": 24,
    "ketchup-assistant allows": 3,
    "ketchup-assistant casts": 5,
    "ketchup-exact allows": 4,
    "ketchup-exact casts": 41,
    "ketchup-geometry allows": 1,
    "ketchup-geometry casts": 5,
    "ketchup-headless casts": 4,
    "ketchup-interaction casts": 20,
    # Objective-C callback for Finder open-file events (application:openURLs:).
    "ketchup-macos-open allows": 1,
    "ketchup-manufacturing allows": 9,
    # presentation::raster's named conversions (#2806 presentation image): a clamped sample
    # coordinate to its index, a depth/colour to f32, a share to an 8-bit channel, so 41 -> 44.
    "ketchup-manufacturing casts": 44,
    # Four `cfg_attr` allowances of path_policy counted since review 2026-11-21 ac P3.
    "ketchup-mcp allows": 6,
    "ketchup-mcp casts": 10,
    # One `cfg_attr` allowance of graph counted since review 2026-11-21 ac P3.
    "ketchup-model allows": 17,
    "ketchup-model casts": 251,
    "ketchup-pdm casts": 5,
    "ketchup-program allows": 9,
    "ketchup-program casts": 50,
    "ketchup-scheduler allows": 3,
    "ketchup-scheduler casts": 70,
    # One on each item calling the system to read or change this thread's user and
    # groups, on Linux and macOS (review 2026-11-13 P3: one on the module hid them), and
    # one `cfg_attr` allowance counted since review 2026-11-21 ac P3.
    "ketchup-user-files allows": 9,
    # The Viewer apps, counted since review 2026-10-31 TST-80; the allows are the
    # unsafe FFI entry points of Android.
    "ketchup-viewer-android allows": 3,
    "ketchup-viewer-android casts": 2,
    # Reading the safe area of winit's UIView, which egui does not report, and
    # showing the share sheet for comments over it (V8g), so 1 -> 2; since V8l one on
    # the module of both (uikit.rs), which also reads where the on-screen keyboard
    # starts (winit does not report it), and one on the app delegate's. One on
    # reading the peak memory of a benchmark run (V9o), so 2 -> 3.
    "ketchup-viewer-ios allows": 3,
    "ketchup-viewer-web allows": 1,
    "ketchup-viewer-web casts": 1,
    # `unsafe` blocks, fns and impls, counted since review 2026-11-13 P3: system calls of
    # the app and the configuration under sudo, the OCCT bridge, Finder's open-file
    # callback, the MCP server's checks of its token file and Android's FFI entry points.
    # One block more for the known Startup folders (review 2026-11-20 ac P3), so 18 -> 19.
    "ketchup-app unsafe": 19,
    "ketchup-exact unsafe": 1,
    "ketchup-macos-open unsafe": 7,
    "ketchup-mcp unsafe": 9,
    "ketchup-user-files unsafe": 8,
    "ketchup-viewer-android unsafe": 4,
    # The UIView of winit, and UIKit's share sheet (V8g), so 1 -> 2. The app delegate
    # taking files brought with "Open in" (V8l: winit sets none, so iOS removed them):
    # the four `unsafe impl` declare_class requires of an Objective-C class, and one
    # block each for its launch, its install and reading the URL, so 2 -> 9. The
    # on-screen keyboard's layout guide, which winit does not report, so 9 -> 10.
    # getrusage for the peak memory of a benchmark run (V9o), so 10 -> 11.
    "ketchup-viewer-ios unsafe": 11,
    # The vendored crates the workspace patches in build into the release too (review
    # 2026-11-13 r95 P3: the count saw none of them): starlark's value heap and
    # process-wrap's process groups and job objects, and its ProcessMeter (8: the window's
    # memory budget reads and stops worker processes through their handle or pid).
    # Starlark 596 -> 599 (review 2026-11-24 R1124og-PG-905): a garbage collection traces
    # a value copied too deep later, in place in the new arena, through the copy's address.
    "third_party/process-wrap unsafe": 57,
    "third_party/starlark unsafe": 599,
}


def production_lines(path):
    """The lines of a production module with its inline `#[cfg(test)] mod` removed."""
    lines = path.read_text(encoding="utf-8").splitlines()
    kept = []
    index = 0
    while index < len(lines):
        test_module = TEST_MODULE.match(lines[index])
        if test_module and index and lines[index - 1].strip() == "#[cfg(test)]":
            index = lines.index(test_module.group(1) + "}", index + 1) + 1
            continue
        kept.append(lines[index])
        index += 1
    return kept


def cast_and_allow_counts(root):
    """{"<crate> casts"|"<crate> allows"|"<crate> unsafe": count} over production source."""
    counts = {}
    for path in package_files(root, "src/**/*.rs"):
        relative = path.relative_to(root)
        if is_test_module(relative):
            continue
        crate = package_of(root, path)
        lines = production_lines(path)
        # An attribute may be broken over lines, so allowances are found in the whole text.
        found = len(LINT_ALLOW.findall("\n".join(lines)))
        if found:
            counts[f"{crate} allows"] = counts.get(f"{crate} allows", 0) + found
        for line in lines:
            code = line.split("//", 1)[0]
            for kind, pattern in (("casts", NUMERIC_CAST), ("unsafe", UNSAFE)):
                searched = STRING.sub('""', code) if kind == "unsafe" else code
                found = len(pattern.findall(searched))
                if found:
                    counts[f"{crate} {kind}"] = counts.get(f"{crate} {kind}", 0) + found
    for path in sorted((root / "third_party").glob("*/**/*.rs")):
        relative = path.relative_to(root)
        if is_test_module(relative) or "target" in relative.parts:
            continue
        key = f"third_party/{relative.parts[1]} unsafe"
        for line in production_lines(path):
            found = len(UNSAFE.findall(STRING.sub('""', line.split("//", 1)[0])))
            if found:
                counts[key] = counts.get(key, 0) + found
    return counts


def grown_casts_and_allows(counts, recorded=CASTS_AND_ALLOWS):
    problems = []
    for key in sorted(set(counts) | set(recorded)):
        found, allowed = counts.get(key, 0), recorded.get(key, 0)
        if found > allowed:
            remedy = (
                "write it in safe Rust, or audit it and raise the limit saying why"
                if key.endswith(" unsafe")
                else "use From/TryFrom or a named conversion, and fix the lint instead of allowing it"
            )
            problems.append(f"{key}: {found}, limit {allowed}; {remedy}")
        elif found < allowed:
            problems.append(f"{key}: fell to {found}; lower CASTS_AND_ALLOWS to it")
    return problems


# Switches a release binary reads only for tests (review 2026-10-29 SEC-62, CI-63).
# Each is a documented exception: a new one fails here until it is listed with why
# it is harmless, and one no longer read must leave the list.
TEST_SWITCH = re.compile(r"\bKETCHUP_TEST_\w+")
TEST_SWITCHES = {
    "KETCHUP_TEST_SOFTWARE_ADAPTER": "the window may also take the WARP software "
    "rasterizer, on CI runners without a graphics card; hardware still wins, and it "
    "changes only which adapter draws, never what a file or a client may do",
    "KETCHUP_TEST_OFFSCREEN": "the window opens off screen without focus, for tests "
    "on a desktop someone uses; it moves the window and grants nothing",
}
# Crates only tests depend on; they are no part of a release binary.
TEST_ONLY_CRATES = {"ketchup-test-env", "ketchup-test-gpu"}
NATIVE_SOURCE = {".rs", ".cc", ".cpp", ".h", ".hpp"}


def release_test_switches(root):
    """{switch: first production file reading it} over the release crates."""
    found = {}
    for path in package_files(root, "src/**/*"):
        relative = path.relative_to(root)
        if (
            path.suffix not in NATIVE_SOURCE
            or relative.parts[1] in TEST_ONLY_CRATES
            or is_test_module(relative)
        ):
            continue
        lines = (
            production_lines(path)
            if path.suffix == ".rs"
            else path.read_text(encoding="utf-8").splitlines()
        )
        for line in lines:
            for switch in TEST_SWITCH.findall(line):
                found.setdefault(switch, relative.as_posix())
    return found


def unlisted_test_switches(found, recorded=TEST_SWITCHES):
    problems = [
        f"{where}: {switch} is a test switch in a release binary; keep it in test code, "
        "or list it in TEST_SWITCHES with why it is harmless"
        for switch, where in sorted(found.items())
        if switch not in recorded
    ]
    problems += [
        f"{switch} is no longer read; remove it from TEST_SWITCHES"
        for switch in sorted(recorded)
        if switch not in found
    ]
    return problems


# A program body carries its own geometry (profile, path, sections); a
# variant without data is a shape fixed by name and size, as Panel was.
PROGRAM_BODY = re.compile(r"pub enum ProgramPartBody \{(.*?)\n\}", re.DOTALL)
UNIT_VARIANT = re.compile(r"^\s*(\w+),\s*$", re.MULTILINE)


def named_program_bodies(source):
    body = PROGRAM_BODY.search(source)
    if body is None:
        return ["ketchup-program model.rs: enum ProgramPartBody not found"]
    return [
        f"ProgramPartBody::{name} has no geometry of its own; describe it as a profile, "
        "path or section body"
        for name in UNIT_VARIANT.findall(body.group(1))
    ]


# A part applies its operations in the order the program wrote them; a kind of
# operation kept in a list of its own beside them (as holes and pockets were)
# is applied out of that order.
PROGRAM_OPERATION = re.compile(r"pub enum ProgramOperation \{(.*?)\n\}", re.DOTALL)
OPERATION_PAYLOAD = re.compile(r"^\s*\w+\((?:Box<)?(\w+)>?\),\s*$", re.MULTILINE)
PROGRAM_PART = re.compile(r"pub struct Part \{(.*?)\n\}", re.DOTALL)
LIST_FIELD = re.compile(r"^\s*pub (\w+): Vec<(\w+)>,\s*$", re.MULTILINE)


def operations_beside_operations(source):
    operations, part = PROGRAM_OPERATION.search(source), PROGRAM_PART.search(source)
    if operations is None or part is None:
        return ["ketchup-program model.rs: enum ProgramOperation or struct Part not found"]
    kinds = set(OPERATION_PAYLOAD.findall(operations.group(1)))
    return [
        f"Part.{field}: Vec<{kind}> keeps {kind} operations outside Part.operations; "
        "add them to the operations in program order"
        for field, kind in LIST_FIELD.findall(part.group(1))
        if kind in kinds
    ]


# The window evaluates its program through one service that keeps the result
# and warms it off the UI thread; a direct call evaluates a house program on the
# UI thread again (once per picked edge, as Fillet naming did).
PROGRAM_EVALUATION_SERVICE = "crates/ketchup-app/src/program_evaluation.rs"
DIRECT_PROGRAM_EVALUATION = re.compile(
    r"\bketchup_program::evaluate\(|\brule_program_part_sources\("
)


def direct_program_evaluations(root):
    return [
        f"{path.relative_to(root).as_posix()}:{number}: evaluate the program through "
        "KetchupApp::program_evaluations, not directly on the UI thread"
        for path in sorted((root / "crates/ketchup-app/src").glob("**/*.rs"))
        if path.relative_to(root).as_posix() != PROGRAM_EVALUATION_SERVICE
        and not is_test_module(path.relative_to(root))
        for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1)
        if DIRECT_PROGRAM_EVALUATION.search(line)
    ]


# Waiting for the evaluation is for answers owed in the same call only; a tool
# driven by the pointer or a key that waits freezes the window for a whole
# house evaluation after Open or Undo. Tools use try_get and show planning.
WAITING_FOR_EVALUATION = re.compile(r"\bget_blocking\(")
MAY_WAIT_FOR_EVALUATION = {
    PROGRAM_EVALUATION_SERVICE,
    "crates/ketchup-app/src/program_edit.rs",
    "crates/ketchup-app/src/live_bridge/program_access.rs",
    "crates/ketchup-app/src/live_bridge/program_navigation.rs",
    "crates/ketchup-app/src/live_bridge/program_pick.rs",
    "crates/ketchup-app/src/live_bridge/program_variants.rs",
}


def waiting_program_evaluations(root):
    return [
        f"{path.relative_to(root).as_posix()}:{number}: a UI tool asks "
        "program_evaluations.try_get and shows planning; get_blocking is for "
        "same-call answers (live bridge, built-in assistant)"
        for path in sorted((root / "crates/ketchup-app/src").glob("**/*.rs"))
        if path.relative_to(root).as_posix() not in MAY_WAIT_FOR_EVALUATION
        and not is_test_module(path.relative_to(root))
        for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1)
        if WAITING_FOR_EVALUATION.search(line)
    ]


def main():
    root = Path(__file__).resolve().parents[1]
    problems = violations(workspace_dependencies(root))
    sizes = module_sizes(root)
    problems += oversized_modules(sizes)
    problems += grown_frozen_modules(sizes)
    problems += unfrozen_large_modules(sizes)
    problems += frozen_list_problems(root)
    problems += oversized_functions(long_functions(root))
    problems += oversized_tests(long_tests(root))
    problems += milestone_named_tests(test_files(root))
    problems += hand_written_linear_algebra(linear_algebra_counts(root))
    problems += grown_casts_and_allows(cast_and_allow_counts(root))
    problems += unlisted_test_switches(release_test_switches(root))
    problems += direct_program_evaluations(root)
    problems += waiting_program_evaluations(root)
    model = (root / "crates/ketchup-program/src/model.rs").read_text(encoding="utf-8")
    problems += named_program_bodies(model)
    problems += operations_beside_operations(model)
    for problem in problems:
        print(problem)
    if not problems:
        print("OK")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
