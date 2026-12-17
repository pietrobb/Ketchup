"""Checks what the iPhone comments test left in the Viewer's container.

After viewer/ios/uitest saved a comment for the author, sent it with the
share sheet and opened the saved file again, the container must hold:

- exactly one comments file in Documents, kitchen.ketchup-comments, on the
  package the Viewer opened and with the comment viewer/ios/uitest/
  expected-comments.json describes (its id and camera differ every run);
- the copy the share sheet sent in tmp/share, byte for byte the saved one,
  and no second copy in Documents;
- a line in Library/Caches/viewer.log saying the saved file was opened.

    python3 scripts/macos/check_viewer_ios_comments.py CONTAINER SAMPLE EXPECTED
"""

import json
import math
import re
import struct
import sys
from pathlib import Path

NAME = "kitchen.ketchup-comments"
# Magic, version, manifest and GLB lengths, then the SHA-256 of both payloads.
HEADER = struct.Struct("<11sHII32s")


def export_of(sample):
    """The export a comment on `sample` refers to, as its envelope gives it."""
    data = Path(sample).read_bytes()
    magic, _, manifest_bytes, _, digest = HEADER.unpack_from(data)
    if magic != b"KETCHUPVIEW":
        raise ValueError(f"{sample} is not a Viewer package")
    manifest = json.loads(data[HEADER.size:HEADER.size + manifest_bytes])
    return {"source": manifest["source"], "package_sha256": digest.hex()}


def camera_problems(camera):
    problems = []
    for key in ("eye_mm", "target_mm", "up"):
        value = camera.get(key)
        if not (isinstance(value, list) and len(value) == 3
                and all(isinstance(v, (int, float)) and math.isfinite(v) for v in value)):
            problems.append(f"camera {key} is not three numbers: {value!r}")
    kind = camera.get("projection", {}).get("kind")
    if kind not in ("orthographic", "perspective"):
        problems.append(f"camera projection is {kind!r}")
    return problems


def comments_problems(comments, export, expected):
    problems = []
    for key in ("format", "version"):
        if comments.get(key) != expected[key]:
            problems.append(f"{key} is {comments.get(key)!r}, expected {expected[key]!r}")
    if comments.get("export") != export:
        problems.append(f"export is {comments.get('export')!r}, expected {export!r}")
    written = comments.get("comments", [])
    if len(written) != len(expected["comments"]):
        return problems + [f"{len(written)} comments, expected {len(expected['comments'])}"]
    for index, (comment, wanted) in enumerate(zip(written, expected["comments"])):
        if not isinstance(comment.get("id"), int):
            problems.append(f"comment {index} has no id")
        view = dict(comment.get("view", {}))
        problems += [f"comment {index}: {p}" for p in camera_problems(view.pop("camera", {}))]
        rest = {key: value for key, value in comment.items() if key not in ("id", "view")}
        rest["view"] = view
        if rest != wanted:
            problems.append(f"comment {index} is {json.dumps(rest)}, expected {json.dumps(wanted)}")
    return problems


def check(container, sample, expected_path):
    container = Path(container)
    documents = container / "Documents"
    saved = documents / NAME
    problems = []
    in_documents = sorted(p.name for p in documents.glob("*.ketchup-comments"))
    if in_documents != [NAME]:
        problems.append(f"Documents holds {in_documents}, expected only {NAME}")
    shared = sorted((container / "tmp" / "share").glob("*.ketchup-comments"))
    if [p.name for p in shared] != [NAME]:
        problems.append(f"tmp/share holds {[p.name for p in shared]}, expected only {NAME}")
    if not saved.is_file():
        return problems
    if shared and shared[0].read_bytes() != saved.read_bytes():
        problems.append("the shared copy in tmp/share differs from the one saved in Documents")
    expected = json.loads(Path(expected_path).read_text(encoding="utf-8"))
    try:
        comments = json.loads(saved.read_bytes())
    except ValueError as error:
        return problems + [f"{saved} is not JSON: {error}"]
    problems += comments_problems(comments, export_of(sample), expected)
    log = container / "Library" / "Caches" / "viewer.log"
    text = log.read_text(encoding="utf-8", errors="replace") if log.is_file() else ""
    count = len(expected["comments"])
    if not re.search(rf"Opened .*/Documents/{re.escape(NAME)}: .*\b{count} comments", text):
        problems.append(f"viewer.log has no line saying {NAME} was opened from Documents")
    return problems


def main(argv):
    if len(argv) != 4:
        print(__doc__.strip().splitlines()[-1].strip(), file=sys.stderr)
        return 2
    problems = check(*argv[1:])
    for problem in problems:
        print(f"COMMENTS_FAIL: {problem}")
    if not problems:
        print("COMMENTS_OK: saved in Documents as expected, shared from tmp/share, opened again")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
