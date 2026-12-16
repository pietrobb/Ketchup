import importlib.util
import itertools
import os
import re
import subprocess
import sys
import threading
import types
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location("release_reads", ROOT / "scripts" / "release_reads.py")
checker = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(checker)

SOURCE = """
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind")]
pub enum Shape {
    /// A point.
    Point,
    Line { from: [f64; 2], to: [f64; 2] },
    Arc(Center, #[serde(default)] Option<f64>),
    Text { lines: Vec<(String, f64)>, style: Style { size: f64 } },
}

#[derive(Clone, Debug)]
pub enum NotSaved {
    Kept,
}
"""


def enums_of(source):
    return {
        match.group(2): checker.variants(checker.enum_body(source, match.end()))
        for match in checker.ENUM.finditer(source)
        if "Deserialize" in match.group(1)
    }


def test_the_variants_of_a_saved_enum_are_its_names_without_their_fields():
    assert enums_of(SOURCE) == {"Shape": {"Point", "Line", "Arc", "Text"}}


def test_a_new_variant_fails_until_reviewed_and_a_removed_one_always_fails():
    # Review 2026-10-29 MD-60: Decimetre was new since 0.2.0 and written as 103.
    old = {"ImportLengthUnit": {"Millimetre", "Metre"}, "Shape": {"Point", "Line"}}
    new = {"ImportLengthUnit": {"Millimetre", "Metre", "Decimetre", "Furlong"}, "Shape": {"Point"}}
    reviewed = {"ImportLengthUnit": {"Decimetre"}}
    problems = checker.variant_problems(old, new, reviewed)
    assert [problem.split(": ")[0] for problem in problems] == ["ImportLengthUnit::Furlong", "Shape::Line"]
    assert checker.variant_problems(old, {"ImportLengthUnit": old["ImportLengthUnit"]}, {}, "0.3.0") == [
        "Shape: 0.3.0 has this enum, HEAD no longer does"
    ]


def test_an_extension_field_a_release_lacks_must_be_marked():
    # Review 2026-11-10 REL-404: 0.3.2 dropped the north it did not know.
    old = """
pub struct SheetSettings {
    #[serde(default)]
    pub format: Option<SheetFormat>,
    // pub north: Option<i32>,
}
"""
    head = """
pub struct SheetSettings {
    pub format: Option<SheetFormat>,
    pub north: Option<i32>,
    pub scale: Option<u32>,
}

impl SheetSettings {
    pub fn lost_by_released_readers(&self) -> bool {
        let Self { format: _, scale: _, north } = self;
        north.is_some()
    }
}
"""
    assert checker.struct_fields(old, "SheetSettings") == {"format"}
    assert checker.field_problems("SheetSettings", "lost_by_released_readers", head, old, "0.3.2") == [
        "SheetSettings::scale: 0.3.2 drops it at its next Save; mark it in lost_by_released_readers"
    ]
    assert checker.field_problems("SheetSettings", "lost_by_released_readers", head, "", "0.1.0") == []
    # Review 2026-11-20 ac P3: the last field of a one-line pattern, a field `..` leaves
    # out and a function that takes nothing apart were not read as ignored.
    for function in (
        "let Self { north, format: _, scale: _ } = self;\n        north.is_some()",
        "let Self { north, format: _, .. } = self;\n        north.is_some()",
        "self.north.is_some()",
    ):
        changed = head.replace("let Self { format: _, scale: _, north } = self;\n        north.is_some()", function)
        assert function in changed
        assert checker.field_problems(
            "SheetSettings", "lost_by_released_readers", changed, old, "0.3.2"
        ) == [
            *(["SheetSettings::north: 0.3.2 drops it at its next Save; mark it in lost_by_released_readers"]
              if function.startswith("self.") else []),
            "SheetSettings::scale: 0.3.2 drops it at its next Save; mark it in lost_by_released_readers",
        ]
    # Review 2026-11-21 ac P3: a field bound to an unused `_name` was read as marked, and
    # of two patterns only the first was read.
    for function, unmarked in (
        ("let Self { north: _north, format: _, scale } = self;\n        scale.is_some()", "north"),
        ("let Self { north, format: _, scale } = self;\n"
         "        let Self { north, format: _, .. } = self;\n        north.is_some()", "scale"),
    ):
        changed = head.replace("let Self { format: _, scale: _, north } = self;\n        north.is_some()", function)
        assert function in changed
        assert checker.field_problems(
            "SheetSettings", "lost_by_released_readers", changed, old, "0.3.2"
        ) == [f"SheetSettings::{unmarked}: 0.3.2 drops it at its next Save; mark it in lost_by_released_readers"]


def test_what_a_release_reads_is_a_product_of_integers():
    assert checker.product("64 * 1024 * 1024") == 64 * 1024 * 1024
    assert checker.product("1_000") == 1000


def test_the_underlay_versions_a_release_draws_come_from_its_source():
    # Review 2026-11-25 R1125og-DXF-1001: a release opened files whose underlay it drew blank.
    assert checker.underlay_versions("HEAD") >= 7
    # Review 2026-11-26 R1126og-DXF-1103: the newest version, not how often a magic is written:
    # a comment repeating one hid a newer blob.
    source = 'const MAGICS = [b"KUNDRLY1", b"KUNDRLY2", b"KUNDRLY3"];\n// b"KUNDRLY2" and b"KUNDRLY3" grew\n'
    assert checker.newest_underlay_version(source) == 3
    assert checker.newest_underlay_version('[b"KUNDRLY9", b"KUNDRLY10"]') == 10
    assert checker.newest_underlay_version("") == 0
    tags = subprocess.run(
        ["git", "tag", "--list", "v0.2.0", "v0.3.3"], cwd=ROOT, capture_output=True, text=True, check=False
    ).stdout.split()
    if len(tags) == 2:
        assert checker.underlay_versions("v0.3.3") == 6
        assert checker.underlay_versions("v0.2.0") == 0


def test_the_container_schemas_a_release_reads_include_those_of_its_container_source():
    # 0.6.0 reads container schema 4 (underlay corners), kept in `persistence/container.rs`;
    # taken from `persistence.rs` alone, 0.6.0 "opened files it should refuse".
    assert "4" in checker.what_it_reads("HEAD")[1].split(",")
    tags = subprocess.run(["git", "tag", "--list", "v0.6.0"], cwd=ROOT, capture_output=True, text=True, check=False)
    if tags.stdout.split():
        assert checker.what_it_reads("v0.6.0")[1] == "1,2,3,4"


def test_the_reader_is_named_by_the_script_and_built_outside_the_workspace():
    workspace = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    assert "release_reader" not in workspace
    script = (ROOT / "scripts" / "release_reads.py").read_text(encoding="utf-8")
    assert "release_reader.rs" in script
    ci = (ROOT / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8")
    fetches = re.findall(r"git fetch --no-tags --depth=1 origin ((?:tag v[\d.]+ ?)+)", ci)
    assert fetches
    # Review 2026-10-31 CI-80: CI fetches every release the script checks.
    for fetch in fetches:
        assert set(re.findall(r"v[\d.]+", fetch)) == set(checker.RELEASES)
    assert set(checker.REVIEWED) == set(checker.RELEASES)


def test_every_published_tag_is_a_release_the_script_checks():
    # Review 2026-10-31 CI-80: only 0.2.0 was checked when 0.3.0 had shipped.
    tags = subprocess.run(
        ["git", "tag", "--list", "v*"], cwd=ROOT, capture_output=True, text=True, check=False
    ).stdout.split()
    if not tags:
        # Review 2026-11-02 CI-120: CI's checkout has no tags, so this always skipped there.
        if os.environ.get("CI"):
            pytest.fail("CI must fetch the release tags before the Python tests")
        pytest.skip("no tags in this clone")
    numbered = (re.fullmatch(r"v(\d+)\.(\d+)\.(\d+)", tag) for tag in tags)
    released = [m.group(0) for m in numbered if m and tuple(map(int, m.groups())) >= (0, 2, 0)]
    assert sorted(released) == sorted(checker.RELEASES)


def test_ci_fetches_the_release_tags_before_the_python_tests():
    # Review 2026-11-02 CI-120: without them the test above skipped in every CI run.
    ci = (ROOT / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8")
    fetched = ci.index("git fetch --no-tags --depth=1 origin '+refs/tags/v*:refs/tags/v*'")
    assert fetched < ci.index("python -m pytest -q tests")


def test_the_script_speaks_in_a_console_without_the_products_letters(tmp_path):
    # PR #8 CI: the Windows runner writes cp1252, which has no "č" in "Kečup".
    stubbed = f"""
import importlib.util, pathlib, sys, types
spec = importlib.util.spec_from_file_location("release_reads", {str(ROOT / "scripts" / "release_reads.py")!r})
checker = importlib.util.module_from_spec(spec)
spec.loader.exec_module(checker)
checker.serde_enums = lambda tag: {{}}
checker.extension_problems = lambda tag: []
checker.version = lambda tag: "0.3.0"
checker.what_it_reads = lambda tag: []
checker.old_workspace = lambda tag, target: pathlib.Path(".")
def run(command, **kwargs):
    if "release-reader" in command:
        history = pathlib.Path(command[-1]) / "history"
        history.mkdir()
        (history / "saved-108-a.ketchup").write_bytes(b"x")
    return types.SimpleNamespace(returncode=0)
checker.subprocess.run = run
sys.exit(checker.main(["--tag", "v0.3.0", "--files", {str(tmp_path)!r}]))
"""
    result = subprocess.run(
        [sys.executable, "-c", stubbed],
        capture_output=True,
        env={**os.environ, "PYTHONIOENCODING": "cp1252", "PYTHONUTF8": "0"},
        check=False,
    )
    assert result.returncode == 0, result.stderr.decode("utf-8", "replace")
    assert "Kečup 0.3.0 opens the saved files" in result.stdout.decode("utf-8")


def test_every_job_that_tests_its_crates_keeps_their_saved_files_for_the_releases():
    # Review 2026-10-29 proposal 5.4: the application tests save documents too.
    ci = (ROOT / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8")
    runs = re.findall(r"cargo test --locked \$(?:env:)?CRATES[^\n]*", ci)
    # A build with --no-run (for the tests run as root) saves nothing.
    tests = [run for run in runs if "--ignored" not in run and "--no-run" not in run]
    # Crates without OCCT, and those with it on Windows and on Linux.
    assert len(tests) == 3
    assert all("--features ketchup-model/saved-files" in run for run in tests)
    assert ci.count("scripts/release_reads.py --files") == len(tests)


def test_a_failing_test_does_not_stop_the_reads_of_the_files_others_saved(tmp_path, monkeypatch):
    # Review 2026-11-01 TST-44: two lock tests fail as root, and the script then stopped
    # before it read a file.
    calls = []

    def run(command, **kwargs):
        calls.append(command)
        if "test" in command:
            (tmp_path / "saved.ketchup").write_bytes(b"x")
            if kwargs.get("check"):
                raise checker.subprocess.CalledProcessError(101, command)
            return type("Done", (), {"returncode": 101})()
        return type("Done", (), {"returncode": 0})()

    monkeypatch.setattr(checker.subprocess, "run", run)
    monkeypatch.setattr(checker.subprocess, "CalledProcessError", subprocess.CalledProcessError)
    monkeypatch.setattr(checker, "serde_enums", lambda tag: {})
    monkeypatch.setattr(checker, "extension_problems", lambda tag: [])
    monkeypatch.setattr(checker, "version", lambda tag: "0.3.0")
    monkeypatch.setattr(checker, "what_it_reads", lambda tag: [])
    monkeypatch.setattr(checker, "old_workspace", lambda tag, target: tmp_path)
    monkeypatch.setattr(checker.tempfile, "TemporaryDirectory", lambda **kwargs: _Here(tmp_path))
    assert checker.main(["--tag", "v0.3.0"]) == 1
    assert any("run" in command for command in calls), "the release read no file"


def test_a_file_a_release_opens_but_loses_a_field_of_when_saving_fails(tmp_path, monkeypatch):
    # Review 2026-11-04 REL-143: snapshots are read without deny_unknown_fields, so 0.3.1
    # opened a file with a struct field it did not know and its Save dropped it; only
    # opening was checked. The release saves each file again, and HEAD compares.
    calls = []

    def run(command, **kwargs):
        calls.append([str(part) for part in command])
        lost = "--example" in command and "resaved" in command
        return type("Done", (), {"returncode": 1 if lost else 0})()

    monkeypatch.setattr(checker.subprocess, "run", run)
    monkeypatch.setattr(checker, "serde_enums", lambda tag: {})
    monkeypatch.setattr(checker, "extension_problems", lambda tag: [])
    monkeypatch.setattr(checker, "what_it_reads", lambda tag: ["108", "1", "0"])
    monkeypatch.setattr(checker, "old_workspace", lambda tag, target: tmp_path)
    monkeypatch.setattr(checker.tempfile, "TemporaryDirectory", lambda **kwargs: _Here(tmp_path))
    assert checker.main(["--tag", "v0.3.1", "--files", str(tmp_path / "files")]) == 1
    opened, compared = calls
    resaved = str(tmp_path / "resaved-0.3.1")
    assert opened[-1] == resaved
    assert compared[-3:-1] == [str((tmp_path / "files").resolve()), resaved]


@pytest.mark.parametrize("restores", [False, True])
def test_no_release_restoring_the_history_fails(tmp_path, monkeypatch, capsys, restores):
    # Review 2026-11-06 P3: a release that does not restore a file's history saves none
    # in history/, and the comparison of the history was skipped without a word. At
    # least one release read must restore it.
    def run(command, **kwargs):
        if "release-reader" in command and restores:
            history = Path(command[-1]) / "history"
            history.mkdir(parents=True)
            (history / "saved-108-a.ketchup").write_bytes(b"x")
        return type("Done", (), {"returncode": 0})()

    monkeypatch.setattr(checker.subprocess, "run", run)
    monkeypatch.setattr(checker, "serde_enums", lambda tag: {})
    monkeypatch.setattr(checker, "extension_problems", lambda tag: [])
    monkeypatch.setattr(checker, "what_it_reads", lambda tag: ["108", "1", "0"])
    monkeypatch.setattr(checker, "old_workspace", lambda tag, target: tmp_path)
    monkeypatch.setattr(checker.tempfile, "TemporaryDirectory", lambda **kwargs: _Here(tmp_path))
    result = checker.main(["--tag", "v0.3.1", "--files", str(tmp_path / "files")])
    assert result == (0 if restores else 1)
    assert ("restored the Undo history of no file" in capsys.readouterr().out) != restores


def test_a_release_restoring_no_history_fails_while_another_restores_it(tmp_path, monkeypatch, capsys):
    # Review 2026-11-06 r23 P3: one release restoring a file's history passed the run, so
    # a release that stopped restoring it went unseen.
    def run(command, **kwargs):
        if "release-reader" in command and Path(command[-1]).name == "resaved-0.3.1":
            history = Path(command[-1]) / "history"
            history.mkdir(parents=True)
            (history / "saved-108-a.ketchup").write_bytes(b"x")
        return type("Done", (), {"returncode": 0})()

    monkeypatch.setattr(checker.subprocess, "run", run)
    monkeypatch.setattr(checker, "serde_enums", lambda tag: {})
    monkeypatch.setattr(checker, "extension_problems", lambda tag: [])
    monkeypatch.setattr(checker, "what_it_reads", lambda tag: ["108", "1", "0"])
    monkeypatch.setattr(checker, "old_workspace", lambda tag, target: tmp_path)
    monkeypatch.setattr(checker.tempfile, "TemporaryDirectory", lambda **kwargs: _Here(tmp_path))
    assert checker.main(["--files", str(tmp_path / "files")]) == 1
    out = capsys.readouterr().out
    for tag in checker.RELEASES:
        named = f"Kečup {checker.version(tag)} restored the Undo history of no file" in out
        assert named == (tag != "v0.3.1"), out


def test_a_file_the_tests_saved_but_did_not_keep_fails_the_reads(tmp_path, monkeypatch, capsys):
    # Review 2026-11-03 TST-122: a file Save could not keep was only logged, which libtest
    # captures, so the reads lost it without a word. It leaves a `.lost` mark instead.
    files = tmp_path / "files"
    files.mkdir()
    (files / "saved-108-a.ketchup").write_bytes(b"x")
    (files / "lost-1.lost").write_text("Access is denied. (os error 5)", encoding="utf-8")

    def run(command, **kwargs):
        if "release-reader" in command:
            history = Path(command[-1]) / "history"
            history.mkdir(parents=True)
            (history / "saved-108-a.ketchup").write_bytes(b"x")
        return type("Done", (), {"returncode": 0})()

    monkeypatch.setattr(checker.subprocess, "run", run)
    monkeypatch.setattr(checker, "serde_enums", lambda tag: {})
    monkeypatch.setattr(checker, "extension_problems", lambda tag: [])
    monkeypatch.setattr(checker, "what_it_reads", lambda tag: ["108", "1", "0"])
    monkeypatch.setattr(checker, "old_workspace", lambda tag, target: tmp_path)
    monkeypatch.setattr(checker.tempfile, "TemporaryDirectory", lambda **kwargs: _Here(tmp_path))
    assert checker.main(["--tag", "v0.3.1", "--files", str(files)]) == 1
    assert "Access is denied. (os error 5)" in capsys.readouterr().out


def test_the_releases_read_at_once_and_report_in_their_order(tmp_path, monkeypatch, capsys):
    # Idea #214: the ten releases read one after another took 22 to 34 minutes of the ubuntu
    # job, which PR #418 then ran past its 60. The first two readers pass the barrier only
    # together; the rest do not wait, so any number of releases fits.
    together = threading.Barrier(2, timeout=20)
    readers = itertools.count()

    def run(command, **kwargs):
        if "release-reader" in command:
            if next(readers) < 2:
                together.wait()
            resaved = Path(command[-1])
            (resaved / "history").mkdir(parents=True)
            (resaved / "history" / "saved-108-a.ketchup").write_bytes(b"x")
            return types.SimpleNamespace(returncode=0, stdout=f"read by {resaved.name}\n".encode())
        return types.SimpleNamespace(returncode=0, stdout=b"")

    monkeypatch.setattr(checker.subprocess, "run", run)
    monkeypatch.setattr(checker.os, "cpu_count", lambda: 2)
    monkeypatch.setattr(checker, "serde_enums", lambda tag: {})
    monkeypatch.setattr(checker, "extension_problems", lambda tag: [])
    monkeypatch.setattr(checker, "what_it_reads", lambda tag: ["108", "1", "0"])
    monkeypatch.setattr(checker, "old_workspace", lambda tag, target: tmp_path)
    monkeypatch.setattr(checker.tempfile, "TemporaryDirectory", lambda **kwargs: _Here(tmp_path))
    assert checker.main(["--files", str(tmp_path / "files")]) == 0
    out = capsys.readouterr().out
    reports = [
        (out.index(f"Kečup {checker.version(tag)} opens the saved files"), out.index(f"read by resaved-{checker.version(tag)}"))
        for tag in checker.RELEASES
    ]
    assert all(opens < read for opens, read in reports), out
    assert reports == sorted(reports), out


def test_the_release_builds_are_kept_by_their_tag_toolchain_and_lock_file(monkeypatch):
    # Idea #214: a tag does not change, so CI keeps its reader's build; a key naming
    # anything less would restore a build of other dependencies or another rustc.
    blobs = {
        f"{tag}:{name}": f"{tag} {name}"
        for tag in checker.RELEASES
        for name in ("rust-toolchain.toml", "Cargo.lock")
    }
    monkeypatch.setattr(checker, "git", lambda *args, binary=False: blobs[args[-1]] + "\n")
    key = checker.cache_key(checker.RELEASES)
    assert re.fullmatch(r"[0-9a-f]{64}", key)
    assert checker.cache_key(checker.RELEASES) == key
    assert checker.cache_key(checker.RELEASES[:-1]) != key
    for changed in ("v0.2.0:Cargo.lock", "v0.6.2:rust-toolchain.toml"):
        kept = blobs[changed]
        blobs[changed] = "another"
        assert checker.cache_key(checker.RELEASES) != key, changed
        blobs[changed] = kept
    # The settings of the build are part of what is kept.
    monkeypatch.setitem(checker.BUILD_ENV, "CARGO_INCREMENTAL", "1")
    assert checker.cache_key(checker.RELEASES) != key


def test_a_release_builds_with_the_settings_its_kept_build_has(tmp_path, monkeypatch):
    seen = {}

    def run(command, **kwargs):
        if "release-reader" in command:
            seen.update(kwargs["env"])
        return types.SimpleNamespace(returncode=0, stdout=b"")

    monkeypatch.setattr(checker.subprocess, "run", run)
    monkeypatch.setattr(checker, "what_it_reads", lambda tag: ["108", "1", "0"])
    monkeypatch.setattr(checker, "old_workspace", lambda tag, target: tmp_path)
    checker.read_files("v0.3.1", tmp_path, tmp_path, tmp_path / "resaved")
    assert checker.BUILD_ENV and all(seen[name] == value for name, value in checker.BUILD_ENV.items())


def test_every_job_reading_the_releases_restores_and_keeps_their_builds():
    # Idea #214: each job that reads the releases restores their builds before and keeps
    # them after, even when a read fails, under the key the script names.
    ci = (ROOT / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8")
    jobs = [job for job in re.split(r"\n  (?=[\w-]+:\n)", ci) if "scripts/release_reads.py --files" in job]
    assert len(jobs) == 3
    pinned = "actions/cache/{}@55cc8345863c7cc4c66a329aec7e433d2d1c52a9"
    for job in jobs:
        order = [job.index("release_reads.py --cache-key")]
        for step in (pinned.format("restore"), "release_reads.py --files", pinned.format("save")):
            order.append(job.index(step, order[-1]))
        assert "path: target/release-*" in job[order[1]:order[2]], job[:80]
        assert job.count("path: target/release-*") == 2, job[:80]
        save = job[order[3]:]
        assert "!cancelled()" in job[job.rindex("- name:", 0, order[3]):order[3]], job[:80]
        assert "key: ${{ steps.release-builds.outputs.cache-primary-key }}" in save, job[:80]


class _Here:
    def __init__(self, path):
        self.path = path

    def __enter__(self):
        return str(self.path)

    def __exit__(self, *exc):
        return False
