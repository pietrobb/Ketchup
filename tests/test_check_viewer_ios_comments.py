import copy
import importlib.util
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location(
    "check_viewer_ios_comments", ROOT / "scripts" / "macos" / "check_viewer_ios_comments.py"
)
checker = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(checker)

SAMPLE = ROOT / "viewer" / "samples" / "kitchen.ketchup-view"
EXPECTED = ROOT / "viewer" / "ios" / "uitest" / "expected-comments.json"


def saved_comments():
    """A comments file as the iPhone Viewer saves the fixture's comment."""
    comments = copy.deepcopy(json.loads(EXPECTED.read_text(encoding="utf-8")))
    comments["export"] = checker.export_of(SAMPLE)
    for comment in comments["comments"]:
        comment["id"] = 4419283
        comment["view"]["camera"] = {
            "eye_mm": [6265.4, 4112.4, 22147.4],
            "target_mm": [6265.4, 4112.4, 6.0],
            "up": [0.0, 1.0, 0.0],
            "projection": {"kind": "orthographic", "short_span_mm": 6881.8},
        }
    return comments


def container(root, comments, shared=None, log=None):
    """The Viewer's container after the test: saved, shared and logged."""
    data = json.dumps(comments).encode()
    (root / "Documents").mkdir(parents=True)
    (root / "Documents" / "kitchen.ketchup-comments").write_bytes(data)
    (root / "tmp" / "share").mkdir(parents=True)
    (root / "tmp" / "share" / "kitchen.ketchup-comments").write_bytes(
        data if shared is None else shared
    )
    (root / "Library" / "Caches").mkdir(parents=True)
    (root / "Library" / "Caches" / "viewer.log").write_text(
        log if log is not None else (
            f"Opened {root}/Documents/kitchen.ketchup-comments: 52 components, 1 scenes, 1 comments\n"
        ),
        encoding="utf-8",
    )
    return root


def problems(root):
    return checker.check(root, SAMPLE, EXPECTED)


def test_the_saved_shared_and_reopened_comment_passes(tmp_path):
    assert problems(container(tmp_path, saved_comments())) == []


def test_the_export_is_the_package_the_viewer_opened():
    export = checker.export_of(SAMPLE)
    assert len(export["package_sha256"]) == 64
    assert set(export["source"]) == {"document_id", "revision", "canonical_digest"}


def test_another_text_or_a_selected_part_fails(tmp_path):
    comments = saved_comments()
    comments["comments"][0]["text"] = "shelf higher"
    comments["comments"][0]["selected"] = {"root_occurrence_id": 3, "steps": []}
    found = problems(container(tmp_path, comments))
    assert len(found) == 1 and found[0].startswith("comment 0 is ")


def test_comments_on_another_export_fail(tmp_path):
    comments = saved_comments()
    comments["export"]["package_sha256"] = "0" * 64
    assert [p for p in problems(container(tmp_path, comments)) if p.startswith("export is")]


def test_a_comment_without_a_camera_fails(tmp_path):
    comments = saved_comments()
    del comments["comments"][0]["view"]["camera"]
    found = problems(container(tmp_path, comments))
    assert "comment 0: camera eye_mm is not three numbers: None" in found


def test_a_shared_copy_kept_in_documents_fails(tmp_path):
    root = container(tmp_path, saved_comments())
    (root / "Documents" / "kitchen (1).ketchup-comments").write_bytes(b"{}")
    found = problems(root)
    assert found == [
        "Documents holds ['kitchen (1).ketchup-comments', 'kitchen.ketchup-comments'],"
        " expected only kitchen.ketchup-comments"
    ]


def test_nothing_shared_from_tmp_or_another_copy_shared_fails(tmp_path):
    root = container(tmp_path / "other", saved_comments(), shared=b"{}")
    assert problems(root) == [
        "the shared copy in tmp/share differs from the one saved in Documents"
    ]
    root = container(tmp_path / "none", saved_comments())
    (root / "tmp" / "share" / "kitchen.ketchup-comments").unlink()
    assert problems(root) == ["tmp/share holds [], expected only kitchen.ketchup-comments"]


def test_a_saved_file_never_opened_again_fails(tmp_path):
    root = container(tmp_path, saved_comments(), log="Opened 52 components, 1 scenes, 0 comments\n")
    assert problems(root) == [
        "viewer.log has no line saying kitchen.ketchup-comments was opened from Documents"
    ]


def test_nothing_saved_fails(tmp_path):
    (tmp_path / "Documents").mkdir()
    assert problems(tmp_path) == [
        "Documents holds [], expected only kitchen.ketchup-comments",
        "tmp/share holds [], expected only kitchen.ketchup-comments",
    ]
