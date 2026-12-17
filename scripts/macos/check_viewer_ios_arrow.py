"""Checks the comment the iPhone arrow test left for the author.

testCommentWithArrowForTheAuthor in viewer/ios/uitest runs on the author's
export crates/ketchup-app/tests/fixtures/viewer_round_trip/model.ketchup-view
and saves Documents/model.ketchup-comments. That file must hold one comment,
"Make the board 20 mm thicker" by Jana, on that export, with the board
selected, one arrow whose tip is on the board and the customer's own camera,
not the scene's. The author's side of such a file is tested in
crates/ketchup-app/src/app/viewer_workflow_tests.rs once it is a fixture.

    python3 scripts/macos/check_viewer_ios_arrow.py COMMENTS MODEL
"""

import json
import math
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from check_viewer_ios_comments import HEADER, camera_problems, export_of  # noqa: E402

TEXT = "Make the board 20 mm thicker"
AUTHOR = "Jana"
PART = "board"


def manifest_of(model):
    data = Path(model).read_bytes()
    _, _, manifest_bytes, _, _ = HEADER.unpack_from(data)
    return json.loads(data[HEADER.size:HEADER.size + manifest_bytes])


def arrow_problems(comments, model):
    manifest = manifest_of(model)
    problems = []
    if comments.get("export") != export_of(model):
        problems.append(f"export is {comments.get('export')!r}, not the model's {export_of(model)!r}")
    written = comments.get("comments", [])
    if len(written) != 1:
        return problems + [f"{len(written)} comments, expected 1"]
    comment = written[0]
    if comment.get("text") != TEXT or comment.get("author") != AUTHOR:
        problems.append(f"comment is {comment.get('text')!r} by {comment.get('author')!r}")
    board = next(o["path"] for o in manifest["occurrences"] if o["name"] == PART)
    if comment.get("selected") != board:
        problems.append(f"selected is {comment.get('selected')!r}, not the board")
    arrows = comment.get("arrows", [])
    if len(arrows) != 1:
        problems.append(f"{len(arrows)} arrows, expected 1")
    elif arrows[0].get("tip", {}).get("occurrence") != board:
        problems.append(f"the arrow's tip is on {arrows[0].get('tip')!r}, not on the board")
    camera = comment.get("view", {}).get("camera", {})
    problems += camera_problems(camera)
    scenes = {scene["id"]: scene for scene in manifest["scenes"]}
    scene = scenes.get(manifest.get("start_scene"), manifest["scenes"][0])
    if not problems and math.dist(camera["eye_mm"], scene["camera"]["eye_mm"]) < 1.0:
        problems.append(f"the camera is the scene {scene['name']!r}'s; the customer's turn was not kept")
    return problems


def main(argv):
    if len(argv) != 3:
        print(__doc__.strip().splitlines()[-1].strip(), file=sys.stderr)
        return 2
    try:
        comments = json.loads(Path(argv[1]).read_bytes())
    except (OSError, ValueError) as error:
        print(f"ARROW_FAIL: {argv[1]}: {error}")
        return 1
    problems = arrow_problems(comments, argv[2])
    for problem in problems:
        print(f"ARROW_FAIL: {problem}")
    if not problems:
        print("ARROW_OK: one comment by Jana, the board selected, the arrow's tip on it, the customer's own view")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
