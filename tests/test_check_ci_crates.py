import importlib.util
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location("check_ci_crates", ROOT / "scripts" / "check_ci_crates.py")
checker = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(checker)

WORKFLOW = """name: CI
jobs:
  linted:
    env:
      CRATES: >-
        -p alpha -p beta
    steps:
      - run: cargo clippy $CRATES
      - run: cargo build -p gamma --bins
  tested:
    env:
      CRATES: >-
        -p epsilon
    steps:
      - run: cargo test --locked $CRATES
      - run: cargo test --locked -p zeta
# delta is mentioned
"""


def test_only_crates_cargo_clippy_names_count_as_linted():
    linted = checker.linted_crates([WORKFLOW])
    assert linted == {"alpha", "beta"}
    assert checker.unchecked_crates(["alpha", "gamma", "delta"], linted, set(), set()) == [
        "gamma: no CI job runs cargo clippy on it; add it to a job's crate list",
        "delta: no CI job runs cargo clippy on it; add it to a job's crate list",
    ]


def test_a_crate_with_tests_needs_a_job_that_tests_it():
    tested = checker.tested_crates([WORKFLOW])
    assert tested == {"epsilon", "zeta"}
    linted = checker.linted_crates([WORKFLOW])
    assert checker.unchecked_crates(["alpha", "beta"], linted, tested, {"alpha"}) == [
        "alpha: has tests, but no CI job runs cargo test on it; add it to a test job"
    ]


DISABLED = """name: CI
jobs:
  switched-off:
    runs-on: ubuntu-latest
    if: false
    steps:
      - run: cargo clippy -p alpha
      - run: cargo test -p alpha
  running:
    runs-on: ubuntu-latest
    if: always()
    steps:
      - name: Lint beta
        if: ${{ false }}
        run: cargo clippy -p beta
      - if: false
        run: cargo test -p beta
      - run: cargo tree -p gamma -i js-sys | grep -q sys-locale
      - run: cargo test -p delta -- -p eta
      - run: cargo build -p theta && cargo clippy -p iota
      - run: |
          cargo clippy --locked \\
            -p kappa -- -D warnings
          cargo test --locked `
            -p lambda
"""


def test_build_tree_test_arguments_and_steps_that_never_run_do_not_count():
    assert checker.linted_crates([DISABLED]) == {"iota", "kappa"}
    # `-p eta` after `--` names no crate; `eta` there is a test filter, so delta counts neither.
    assert checker.tested_crates([DISABLED]) == {"lambda"}


COMMENTED = """name: CI
jobs:
  tested:
    env:
      CRATES: >-
        -p alpha
    steps:
      # - run: cargo test -p beta
      - run: cargo test --locked $CRATES  # later also -p gamma
      - run: |
          # cargo clippy -p delta
          cargo test --locked -p epsilon
"""


def test_a_crate_named_only_in_a_comment_is_not_checked():
    assert checker.linted_crates([COMMENTED]) == set()
    assert checker.tested_crates([COMMENTED]) == {"alpha", "epsilon"}


PULL_REQUEST_ONLY_FAILS = """name: CI
jobs:
  nightly:
    runs-on: ubuntu-latest
    if: github.event_name == 'schedule' || github.event_name == 'workflow_dispatch'
    steps:
      - run: cargo test -p alpha
  tolerant:
    runs-on: ubuntu-latest
    continue-on-error: true
    steps:
      - run: cargo clippy -p beta
      - run: cargo test -p beta
  per-step:
    runs-on: ubuntu-latest
    env:
      NIGHTLY: ${{ github.event_name == 'schedule' }}
    steps:
      - if: env.NIGHTLY == 'true'
        run: cargo test -p gamma
      - if: runner.os == 'Linux' && github.event_name == 'schedule'
        run: cargo test -p delta
      - continue-on-error: true
        run: cargo test -p epsilon
      - run: cargo test -p zeta -- --exact zeta::one
      - run: cargo test -p eta -- --ignored
      - run: >-
          cargo test -p theta --
          only_these
      - run: cargo test -p iota --no-fail-fast -- --skip slow --test-threads 2
      - if: github.event_name != 'schedule'
        continue-on-error: false
        run: cargo clippy -p kappa && cargo test -p kappa
"""


def test_a_run_that_cannot_fail_a_pull_request_or_runs_some_tests_only_does_not_count():
    # Review 2026-10-24 CI-20: nightly only, allowed to fail, or narrowed by a filter.
    assert checker.tested_crates([PULL_REQUEST_ONLY_FAILS]) == {"iota", "kappa"}
    assert checker.linted_crates([PULL_REQUEST_ONLY_FAILS]) == {"kappa"}


NIGHTLY_MAC = """name: CI
jobs:
  mac:
    runs-on: macos-latest
    if: github.event_name == 'schedule'
    steps:
      - run: cargo clippy -p alpha
      - if: github.event_name == 'schedule'
        run: cargo clippy -p beta
  mac-off:
    runs-on: macos-latest
    if: false
    steps:
      - run: cargo clippy -p gamma
  mac-tolerant:
    runs-on: macos-latest
    if: github.event_name == 'schedule'
    continue-on-error: true
    steps:
      - run: cargo clippy -p delta
"""


def test_a_nightly_job_on_macos_counts_since_the_owners_mac_runs_it_before_a_merge():
    assert checker.linted_crates([NIGHTLY_MAC], "macOS") == {"alpha"}


SYSTEMS = """name: CI
jobs:
  matrix:
    strategy:
      matrix:
        os: [ubuntu-latest, macos-latest]
    runs-on: ${{ matrix.os }}
    steps:
      - run: cargo clippy -p alpha && cargo test -p alpha
      - if: runner.os == 'Linux'
        run: cargo clippy -p beta && cargo test -p beta
      - if: runner.os != 'Linux'
        run: cargo clippy -p gamma
  windows:
    runs-on: windows-latest
    steps:
      - run: cargo clippy -p delta && cargo test -p delta
"""


def test_a_crate_counts_as_checked_only_on_the_systems_its_jobs_and_steps_run_on():
    # Review 2026-10-29 CI-62: the OCCT crates were checked on Windows only.
    assert checker.linted_crates([SYSTEMS], "Linux") == {"alpha", "beta"}
    assert checker.linted_crates([SYSTEMS], "macOS") == {"alpha", "gamma"}
    assert checker.tested_crates([SYSTEMS], "Windows") == {"delta"}
    assert checker.linted_crates([SYSTEMS]) == {"alpha", "beta", "gamma", "delta"}
    required = {"alpha": {"Linux"}, "delta": {"Linux", "Windows"}, "gamma": {"macOS"}}
    linted = {system: checker.linted_crates([SYSTEMS], system) for system in checker.SYSTEMS.values()}
    tested = {system: checker.tested_crates([SYSTEMS], system) for system in checker.SYSTEMS.values()}
    assert checker.unchecked_on_systems(required, linted, tested, {"alpha", "delta"}) == [
        "delta: no CI job on Linux runs cargo clippy on it; add it to a Linux job's crate list",
    ]


def test_a_crate_with_occt_is_checked_on_linux_and_windows():
    required = checker.required_systems(ROOT)
    assert required["ketchup-exact"] == {"Linux", "Windows"}
    assert required["ketchup-app"] == {"Linux", "Windows"}
    assert required["ketchup-model"] == {"Linux"}
    assert required["ketchup-viewer-macos"] == {"macOS"}


def test_every_workspace_crate_is_checked_on_its_systems_in_ci():
    workflows = [path.read_text(encoding="utf-8") for path in (ROOT / ".github/workflows").glob("*.yml")]
    linted = {system: checker.linted_crates(workflows, system) for system in checker.SYSTEMS.values()}
    tested = {system: checker.tested_crates(workflows, system) for system in checker.SYSTEMS.values()}
    problems = checker.unchecked_on_systems(
        checker.required_systems(ROOT), linted, tested, checker.crates_with_tests(ROOT)
    )
    assert problems == []


def test_every_workspace_crate_is_checked_in_ci():
    crates = checker.workspace_crates(ROOT)
    assert "ketchup-headless" in crates
    assert "ketchup-viewer" in checker.crates_with_tests(ROOT)
    workflows = [path.read_text(encoding="utf-8") for path in (ROOT / ".github/workflows").glob("*.yml")]
    problems = checker.unchecked_crates(
        crates, checker.linted_crates(workflows), checker.tested_crates(workflows), checker.crates_with_tests(ROOT)
    )
    assert problems == []


def test_a_feature_off_by_default_counts_only_when_some_clippy_turns_it_on():
    # Review 2026-11-01 TST-102: the code behind ketchup-model's saved-files was never linted.
    workflow = """name: CI
jobs:
  linted:
    env:
      CRATES: >-
        -p alpha -p beta
    steps:
      - run: cargo clippy $CRATES --all-targets --features alpha/kept,shared -- -D warnings
      - run: cargo test $CRATES --features beta/tested
      - if: false
        run: cargo clippy -p beta --features never
"""
    linted = checker.linted_features([workflow])
    assert linted == {("alpha", "kept"), ("alpha", "shared"), ("beta", "shared")}
    declared = {("alpha", "kept"), ("beta", "tested"), ("beta", "never")}
    assert checker.unlinted_features(declared, linted) == [
        "beta: feature never is off by default and no CI job runs cargo clippy with it on",
        "beta: feature tested is off by default and no CI job runs cargo clippy with it on",
    ]


def test_every_feature_of_the_workspace_is_linted_in_ci():
    workflows = [path.read_text(encoding="utf-8") for path in sorted((ROOT / ".github/workflows").glob("*.yml"))]
    assert checker.unlinted_features(checker.crate_features(ROOT), checker.linted_features(workflows)) == []


def test_a_crate_with_windows_only_code_has_its_panics_counted_on_windows(tmp_path):
    # Review 2026-11-08 CI-250: ketchup-mcp's credential ACL compiles on Windows only, and
    # its panics were counted on Linux only, where clippy never sees that code.
    (tmp_path / "Cargo.toml").write_text(
        '[workspace]\nmembers = ["a", "b", "c", "d", "e", "f", "g"]\n', encoding="utf-8")
    sources = {
        "a": ('#[cfg(windows)]\nmod acl;\n', "lib.rs"),
        "b": ('#[cfg(all(target_os = "windows", feature = "x"))]\nfn f() {}\n', "lib.rs"),
        "c": ("fn f() -> bool { cfg!(windows) }\n", "lib.rs"),  # both branches compile everywhere
        "d": ("#[cfg(windows)]\nfn only_in_tests() {}\n", "tests.rs"),
        # Review 2026-11-09 R1109-CI-300: `not(unix)` and a cfg rustfmt broke over lines.
        "e": ("#[cfg(not(unix))]\nfn f() {}\n", "lib.rs"),
        "f": ('#[cfg(all(\n    feature = "x",\n    target_os = "windows"\n))]\nfn f() {}\n', "lib.rs"),
        "g": ('#[cfg(unix)]\nfn f() {}\n#[derive(Debug)]\nstruct Windows;\n', "lib.rs"),
    }
    for name, (source, file) in sources.items():
        (tmp_path / name / "src").mkdir(parents=True)
        (tmp_path / name / "Cargo.toml").write_text(f'[package]\nname = "{name}"\n', encoding="utf-8")
        (tmp_path / name / "src" / file).write_text(source, encoding="utf-8")
    assert {name for name, systems in checker.crates_with_system_code(tmp_path).items()
            if "Windows" in systems} == {"a", "b", "e", "f"}
    workflow = """name: CI
jobs:
  linux:
    runs-on: ubuntu-latest
    env:
      CRATES: >-
        -p a -p b
    steps:
      - run: python3 scripts/check_clippy_panics.py $CRATES
  windows:
    runs-on: windows-latest
    steps:
      - run: >-
          python scripts/check_clippy_panics.py
          -p b
"""
    assert checker.panics_counted([workflow], "Linux") == {"a", "b"}
    assert checker.panics_counted([workflow], "Windows") == {"b"}
    assert checker.system_code_uncounted({"a": {"Windows"}, "b": {"Windows"}}, {"Windows": {"b"}}) == [
        "a: has code only Windows compiles, but no CI job on Windows counts its panics and stderr writes;"
        " add it (or a crate depending on it) to a scripts/check_clippy_panics.py step on Windows"
    ]


def test_code_for_one_system_or_target_is_counted_there_or_through_a_crate_depending_on_it(tmp_path):
    # Review 2026-11-09 R1109-TST-302: the unix code of the crates with OCCT, and the macOS,
    # Android and browser code, were counted by no job; nor were the workspace crates the
    # counted ones depend on.
    (tmp_path / "Cargo.toml").write_text(
        '[workspace]\nmembers = ["app", "lib", "phone", "web", "mac"]\n', encoding="utf-8")
    crates = {
        "app": ('#[cfg(target_os = "linux")]\nfn f() {}\n', '[dependencies]\nlib = { path = "../lib" }\n'),
        "lib": ("#[cfg(unix)]\nfn f() {}\n#[cfg(not(unix))]\nfn g() {}\n", ""),
        "phone": ('#[cfg(target_os = "android")]\nfn f() {}\n',
                  "[target.'cfg(target_os = \"android\")'.dependencies]\nlib = { path = \"../lib\" }\n"),
        "web": ('#[cfg(target_arch = "wasm32")]\nfn f() {}\n', ""),
        "mac": ('#[cfg(target_os = "macos")]\nfn f() {}\n', ""),
    }
    for name, (source, manifest) in crates.items():
        (tmp_path / name / "src").mkdir(parents=True)
        (tmp_path / name / "Cargo.toml").write_text(f'[package]\nname = "{name}"\n{manifest}', encoding="utf-8")
        (tmp_path / name / "src" / "lib.rs").write_text(source, encoding="utf-8")
    assert checker.crates_with_system_code(tmp_path) == {
        "app": {"Linux"}, "lib": {"unix", "Windows"}, "phone": {"Android"}, "web": {"Browser"}, "mac": {"macOS"}}
    workflow = """name: CI
jobs:
  linux:
    runs-on: ubuntu-latest
    steps:
      - run: python3 scripts/check_clippy_panics.py --baseline linux-occt -p app
      - run: >-
          python3 scripts/check_clippy_panics.py --target aarch64-linux-android
          -p phone
  windows:
    runs-on: windows-latest
    steps:
      - run: python scripts/check_clippy_panics.py -p lib
"""
    systems = (*checker.SYSTEMS.values(), "Android", "Browser")
    counted = {system: checker.panics_counted([workflow], system, tmp_path) for system in systems}
    # lib through app on Linux and through phone on Android, not on Windows through either.
    assert counted["Linux"] == {"app", "lib"}
    assert counted["Android"] == {"phone", "lib"}
    assert counted["Windows"] == {"lib"}
    assert checker.system_code_uncounted(checker.crates_with_system_code(tmp_path), counted) == [
        "mac: has code only macOS compiles, but no CI job on macOS counts its panics and stderr writes;"
        " add it (or a crate depending on it) to a scripts/check_clippy_panics.py step on macOS",
        "web: has code only Browser compiles, but no CI job on Browser counts its panics and stderr writes;"
        " add it (or a crate depending on it) to a scripts/check_clippy_panics.py step on Browser or with its"
        " --target",
    ]


def test_every_crate_with_code_for_one_system_has_its_panics_counted_there():
    workflows = [path.read_text(encoding="utf-8") for path in sorted((ROOT / ".github/workflows").glob("*.yml"))]
    with_system_code = checker.crates_with_system_code(ROOT)
    assert {"ketchup-mcp", "ketchup-pdm"} <= {name for name, systems in with_system_code.items() if "Windows" in systems}
    assert "Linux" in with_system_code["ketchup-scheduler"] and "macOS" in with_system_code["ketchup-app"]
    systems = (*checker.SYSTEMS.values(), "Android", "Browser")
    counted = {system: checker.panics_counted(workflows, system, ROOT) for system in systems}
    assert checker.system_code_uncounted(with_system_code, counted) == []


def test_a_step_counting_panics_against_a_baseline_that_does_not_exist_is_found(tmp_path):
    workflow = """name: CI
jobs:
  mac:
    runs-on: macos-latest
    steps:
      - run: python scripts/check_clippy_panics.py --baseline macos-app -p app
      - run: python scripts/check_clippy_panics.py -p viewer
  phone:
    runs-on: ubuntu-latest
    steps:
      - run: python3 scripts/check_clippy_panics.py --target aarch64-linux-android -p phone
      - if: false
        run: python3 scripts/check_clippy_panics.py --baseline never -p app
"""
    assert checker.panic_baselines([workflow]) == {"macos-app", "macos", "android"}
    (tmp_path / "scripts").mkdir()
    for name in ("macos", "android"):
        (tmp_path / "scripts" / f"clippy_panics_baseline_{name}.txt").write_text("", encoding="utf-8")
    assert checker.missing_panic_baselines(checker.panic_baselines([workflow]), tmp_path) == [
        "scripts/clippy_panics_baseline_macos-app.txt: a CI step counts panics against it, but it does"
        " not exist; record it with scripts/check_clippy_panics.py --update on that system"
    ]


def test_every_baseline_a_ci_step_counts_panics_against_exists():
    workflows = [path.read_text(encoding="utf-8") for path in sorted((ROOT / ".github/workflows").glob("*.yml"))]
    names = checker.panic_baselines(workflows)
    assert {"linux", "linux-occt", "windows", "macos", "macos-app", "android", "browser"} <= names
    assert checker.missing_panic_baselines(names, ROOT) == []
