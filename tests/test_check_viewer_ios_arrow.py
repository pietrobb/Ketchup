import importlib.util
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts" / "macos"))
SPEC = importlib.util.spec_from_file_location(
    "check_viewer_ios_arrow", ROOT / "scripts" / "macos" / "check_viewer_ios_arrow.py"
)
checker = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(checker)

MODEL = ROOT / "crates" / "ketchup-app" / "tests" / "fixtures" / "viewer_round_trip" / "model.ketchup-view"
BOARD = {"root_occurrence_id": 3, "steps": [{"kind": "occurrence", "owner_definition_id": 2, "local_id": 1}]}
DESK = {"root_occurrence_id": 3, "steps": []}


def saved():
    """What the iPhone Viewer saved on the Mac: the model turned, an arrow on the board."""
    return {
        "format": "ketchup-comments",
        "version": 1,
        "export": checker.export_of(MODEL),
        "comments": [{
            "id": 280735649017790,
            "author": "Jana",
            "text": "Make the board 20 mm thicker",
            "view": {
                "camera": {
                    "eye_mm": [237.0, -509.8, 772.9],
                    "target_mm": [276.6, 39.7, 129.3],
                    "up": [0.05, 0.76, 0.65],
                    "projection": {"kind": "orthographic", "short_span_mm": 637.8},
                },
                "hidden": [], "style": "shaded_edges", "section": None,
            },
            "selected": BOARD,
            "arrows": [{
                "tip": {"occurrence": BOARD, "point_mm": [274.3, 0.0, 196.7]},
                "tail": {"occurrence": BOARD, "point_mm": [28.9, 294.9, 331.9]},
            }],
        }],
    }


def test_the_comment_made_on_the_mac_passes():
    assert checker.arrow_problems(saved(), MODEL) == []


def test_a_comment_without_the_board_selected_fails():
    comments = saved()
    comments["comments"][0]["selected"] = None
    assert any("not the board" in p for p in checker.arrow_problems(comments, MODEL))


def test_an_arrow_beside_the_board_fails():
    comments = saved()
    comments["comments"][0]["arrows"][0]["tip"]["occurrence"] = DESK
    assert any("tip" in p for p in checker.arrow_problems(comments, MODEL))


def test_no_arrow_fails():
    comments = saved()
    comments["comments"][0]["arrows"] = []
    assert "0 arrows, expected 1" in checker.arrow_problems(comments, MODEL)


def test_the_scene_s_own_camera_fails():
    comments = saved()
    comments["comments"][0]["view"]["camera"]["eye_mm"] = [701.6891682792088, -519.3963609639078, 1414.9763337583295]
    assert any("customer's turn" in p for p in checker.arrow_problems(comments, MODEL))


def test_comments_on_another_export_fail():
    comments = saved()
    comments["export"]["package_sha256"] = "0" * 64
    assert any("not the model's" in p for p in checker.arrow_problems(comments, MODEL))


def test_another_text_or_author_fails():
    comments = saved()
    comments["comments"][0]["author"] = ""
    assert any("by ''" in p for p in checker.arrow_problems(comments, MODEL))
