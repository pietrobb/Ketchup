"""CI runs only pinned code: actions by commit, Python packages by hash, and
cargo-deny checks the dependencies for every platform something is built for."""
import re
import subprocess
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
WORKFLOW = (ROOT / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8")


def test_every_action_is_pinned_to_a_commit():
    uses = re.findall(r"^\s*-?\s*uses:\s*(\S+)", WORKFLOW, re.MULTILINE)
    assert uses
    for action in uses:
        assert re.fullmatch(r"[\w.-]+/[\w./-]+@[0-9a-f]{40}", action), action


def test_python_packages_install_only_by_hash():
    installs = [line for line in WORKFLOW.splitlines() if "pip install" in line]
    assert installs
    files = set()
    for line in installs:
        pinned = re.search(r"--require-hashes -r (tests/requirements-[\w-]+\.txt)", line)
        assert pinned, line
        files.add(pinned.group(1))
    assert "tests/requirements-ci.txt" in files
    for name in files:
        requirements = (ROOT / name).read_text(encoding="utf-8")
        packages = re.findall(r"^([\w.-]+)==\S+", requirements, re.MULTILINE)
        assert packages, name
        if name == "tests/requirements-ci.txt":
            assert {"pytest", "openpyxl"} <= set(packages)
        for block in re.split(r"\n(?=[\w.-]+==)", requirements.split("\n", 2)[2]):
            assert "--hash=sha256:" in block, (name, block)


def test_a_push_to_main_is_never_cancelled_by_the_next():
    """CI-61: every commit on main gets a whole run; only a pull request's
    older run gives way to its newer push."""
    concurrency = re.search(r"^concurrency:\n((?:  .*\n)+)", WORKFLOW, re.MULTILINE)
    assert concurrency, "the workflow sets concurrency"
    # A pending run is replaced by the next one in its group even without
    # cancel-in-progress, so a push has a group of its own commit.
    group = re.search(r"group:\s*(.+)", concurrency.group(1))
    assert group and group.group(1).strip().endswith(
        "${{ github.event.pull_request.number || github.sha }}"
    ), concurrency.group(1)
    cancel = re.search(r"cancel-in-progress:\s*(.+)", concurrency.group(1))
    assert cancel, concurrency.group(1)
    assert cancel.group(1).strip() == "${{ github.event_name == 'pull_request' }}", cancel.group(1)


def test_every_occt_cache_key_hashes_the_math_linked_into_it():
    """PL-63: CORE-MATH is linked into every OCCT library, so a change in
    third_party/crmath must build OCCT again on every platform."""
    keys = re.findall(r"key:\s*(occt-.+)", WORKFLOW)
    assert keys
    for key in keys:
        assert "'third_party/crmath/**'" in key, key


def test_every_occt_cache_key_names_its_compiler():
    """Review 2026-10-31 P3 and 2026-11-01 CI-100: OCCT built by one compiler
    may not link with another's, so a runner image with a newer Visual Studio,
    clang or Xcode builds it again."""
    keys = {platform: key for key in re.findall(r"key:\s*(occt-.+)", WORKFLOW)
            for platform in ("windows", "ubuntu", "macos") if f"-{platform}" in key}
    assert set(keys) == {"windows", "ubuntu", "macos"}, keys
    assert "steps.vs.outputs.version" in keys["windows"], keys["windows"]
    assert "steps.clang.outputs.version" in keys["ubuntu"], keys["ubuntu"]
    clang = re.search(r"id: clang\n\s+run: \|\n((?:\s+.+\n)+)", WORKFLOW)
    assert clang and "clang --version" in clang.group(1), "the Linux job reads the clang version"
    assert "steps.xcode.outputs.version" in keys["macos"], keys["macos"]
    xcode = re.search(r"id: xcode\n\s+run: \|\n((?:\s+.+\n)+)", WORKFLOW)
    assert xcode and "clang --version" in xcode.group(1) and "--show-sdk-version" in xcode.group(1), \
        "the macOS job reads Apple clang's build and the SDK version"


def test_cargo_deny_runs_a_verified_release_for_all_targets():
    assert re.search(r"sha256sum --check", WORKFLOW)
    assert re.search(r"^\s*run: cargo deny --locked check\s*$", WORKFLOW, re.MULTILINE)
    assert re.search(r"needs: \[[^\]]*\bdependencies\b", WORKFLOW)
    deny = tomllib.loads((ROOT / "deny.toml").read_text(encoding="utf-8"))
    assert set(deny["graph"]["targets"]) >= {
        "x86_64-pc-windows-msvc",
        "x86_64-unknown-linux-gnu",
        "aarch64-apple-darwin",
        "aarch64-linux-android",
        "wasm32-unknown-unknown",
    }
    for ignored in deny["advisories"].get("ignore", []):
        assert ignored.get("reason"), ignored



def test_every_lockfile_of_the_repository_is_checked():
    """Review 2026-11-04 P3: the fuzz targets and the vendored process-wrap's tests
    resolve their dependencies from lockfiles of their own, which no check read."""
    lockfiles = subprocess.run(["git", "ls-files", "*Cargo.lock"], cwd=ROOT, check=True,
                               capture_output=True, text=True).stdout.split()
    assert "Cargo.lock" in lockfiles
    job = re.search(r"\n  dependencies:\n((?:    .*\n|\n)+)", WORKFLOW).group(1)
    denied = [line for line in job.splitlines() if "cargo deny" in line or "Cargo.toml" in line]
    missing = [lock for lock in lockfiles if lock != "Cargo.lock"
               and not any(lock.replace("Cargo.lock", "Cargo.toml") in line for line in denied)]
    assert not missing, missing
