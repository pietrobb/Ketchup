"""The V9 verification table names only files and tests that exist.

`docs/viewer/v9-verification.md` proves each step of the Viewer workflow on each
platform by naming a test, a script or a PR. A renamed or deleted test would leave
the table claiming proof that no longer runs. This check fails on:

- a quoted `path` that is no file of the repository,
- a quoted `path::name` whose file defines no `fn`, `func` or `def` of that name,
- an evidence key (E1, E2, …) used in the table but not listed, or listed but unused,
- a listed key that names no file,
- a table cell with neither a key, a PR, CHÝBA nor ZABLOKOVANÉ.
"""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DOC = ROOT / "docs" / "viewer" / "v9-verification.md"

# `crates/a/b.rs` or `crates/a/b.rs::test_name`: a path with a folder and an extension.
REFERENCE = re.compile(r"`([\w.\-]+(?:/[\w.\-]+)+\.[\w\-]+)(?:::(\w+))?`")
KEY = re.compile(r"\bE(\d+)\b")
LISTED = re.compile(r"^- \*\*E(\d+)\*\* — (.*?)(?=^- \*\*E|^#|\Z)", re.M | re.S)
CELL_OK = re.compile(r"\bE\d+\b|PR #\d+|CHÝBA|ZABLOKOVANÉ")


def defines(path, name):
    text = path.read_text(encoding="utf-8")
    return re.search(rf"\b(?:fn|func|def)\s+{re.escape(name)}\s*\(", text) is not None


def table_cells(text):
    """Cells of the table rows below its header, without the platform column."""
    rows = [line for line in text.splitlines() if line.startswith("|")]
    for row in rows[2:]:
        cells = [cell.strip() for cell in row.strip("|").split("|")]
        yield cells[0], cells[1:]


def problems(text):
    found = []
    references = REFERENCE.findall(text)
    if not references:
        found.append("names no file at all")
    for path, name in references:
        file = ROOT / path
        if not file.is_file():
            found.append(f"`{path}` is no file of the repository")
        elif name and not defines(file, name):
            found.append(f"`{path}` defines no `{name}`")

    used = set()
    width = None
    for platform, cells in table_cells(text):
        width = width or len(cells)
        if len(cells) != width:
            found.append(f"row {platform} has {len(cells)} cells, the header {width}")
        for cell in cells:
            if not CELL_OK.search(cell):
                found.append(f"row {platform}: cell {cell!r} names no evidence, CHÝBA nor ZABLOKOVANÉ")
            used.update(KEY.findall(cell))
    if not used:
        found.append("the table uses no evidence key")

    listed = {}
    for key, body in LISTED.findall(text):
        listed[key] = body
        if not REFERENCE.search(body):
            found.append(f"E{key} names no file")
    for key in sorted(used - listed.keys(), key=int):
        found.append(f"E{key} is used in the table but not listed")
    for key in sorted(listed.keys() - used, key=int):
        found.append(f"E{key} is listed but not used in the table")
    return found


def main():
    found = problems(DOC.read_text(encoding="utf-8"))
    for problem in found:
        print(f"{DOC.relative_to(ROOT).as_posix()}: {problem}")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
