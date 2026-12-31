#!/usr/bin/env python3
"""Every released Kečup reads what Save writes (review 2026-10-29 proposal 5.4, MD-60;
review 2026-10-31 CI-80).

A released version opens a file it can hold, and refuses a newer one as newer. A file it
takes for damaged it does not refuse: it opens the older `.recovery` in its place, and
its next Save overwrites the newer file. For each tag of `RELEASES` two checks keep that
from happening:

1. Variants. A serde enum of the saved model (`ketchup-model`, `ketchup-geometry`,
   `ketchup-tolerance`) that the release has may gain a variant only if a document using
   it is written in a format newer than the release reads (for 0.2.0 `fits_format_103`);
   `REVIEWED` lists those checked per release. A new unlisted variant or a removed one
   fails.
2. Reading. Every file the tests save, not a list picked to stand for them: a check
   relaxed since the release changes no enum (review 2026-10-26 MD-41). With the feature
   `ketchup-model/saved-files` and `KETCHUP_SAVED_FILES_DIR` set, Save also writes each
   file there, and a reader built from `ketchup-model` of the tag (`release_reader.rs`)
   opens them: a file in a format and container schema the release reads, within its
   file size, must open; any other must be refused as newer or as larger; none may open
   its `.recovery`. A file it opens may hold no underlay blob in a version it does not
   draw (review 2026-11-25 R1125og-DXF-1001). What the release reads is taken from its
   own source. `--files DIR`
   opens the files a test run already saved in DIR (CI keeps them from its test step);
   without it the tests of `ketchup-model` run here to save them.
3. Saving again. Snapshots are read without `deny_unknown_fields`, so a release opens a
   file with a struct field it does not know, and its next Save drops the field (review
   2026-11-04 REL-143). The release saves each file it opens editable once more, and
   once with its Undo history as its work recovery does, and HEAD
   (`crates/ketchup-model/examples/resaved.rs`) must find the original's document in the
   one and every revision of it in the other (review 2026-11-04 r19 P3). A release that
   does not restore the history saves none; every release read must restore it for one
   file at least (review 2026-11-06 P3 and r23 P3).

4. Extensions. A struct kept as JSON in a container extension (`EXTENSIONS`, such as the
   sheet settings in `sheet-v1.json`) is read the same way, and a release that has it drops
   a field it lacks at its next Save. Every field the function that marks such an entry
   ignores must be known to each release that has the struct; any other one makes the
   file container schema 3, which every release refuses as newer (review 2026-11-10
   REL-404). This runs with the variants.

`--tag vX` checks one release instead of all. Needs the tags (`git fetch --no-tags
--depth=1 origin tag v0.2.0 tag v0.3.0 tag v0.3.1 tag v0.3.2 tag v0.3.3 tag v0.4.0 tag v0.5.0 tag v0.6.0 tag v0.6.1 tag v0.6.2 tag v0.6.3 tag v0.6.4 tag v0.6.5 tag v0.6.6 tag v0.6.7 tag v0.7.0 tag v0.7.1 tag v0.7.2 tag v0.7.3` in a shallow clone). The old crates and their
build go to `<target>/release-<version>`; `--variants-only` skips the build. The releases
read at once, as many as there are processors, and each reports in the order of `RELEASES`.
`--cache-key` prints the key under which CI keeps those builds.
"""

from __future__ import annotations

import hashlib
import io
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
# Every release whose files Save may still write: add a tag here when it is published.
# Not v0.1.0: it takes every newer format and a document with a program for damage,
# so no file Save writes can be kept safe from it; the README warns against it
# (review 2026-11-01 DOC-100: 46 of 148 saved files opened its `.recovery`).
RELEASES = ("v0.2.0", "v0.3.0", "v0.3.1", "v0.3.2", "v0.3.3", "v0.4.0", "v0.5.0", "v0.6.0", "v0.6.1", "v0.6.2", "v0.6.3", "v0.6.4", "v0.6.5", "v0.6.6", "v0.6.7", "v0.7.0", "v0.7.1", "v0.7.2", "v0.7.3")
SAVED_CRATES = ("crates/ketchup-model", "crates/ketchup-geometry", "crates/ketchup-tolerance")
# `ketchup-test-env` is a dev-dependency of the model: the workspace needs its manifest.
OLD_CRATES = (*SAVED_CRATES, "crates/ketchup-test-env")
# A release's reader is built once and kept by CI (idea #214): without incremental data
# and debug information its build is a fraction of the size and builds faster.
BUILD_ENV = {"CARGO_INCREMENTAL": "0", "CARGO_PROFILE_DEV_DEBUG": "0"}

# Variants added since a release to its enums, each checked to keep a document using it
# out of the formats that release reads.
REVIEWED = {
    "v0.2.0": {
        # MD-60: `fits_format_103` writes an import in one of these units as 104.
        "ImportLengthUnit": {"Decimetre", "Kilometre", "Mile", "Yard"},
        # `format_of` writes a document with a boundary surface as 115, a blend between two
        # surfaces as 118 and a moved control point of a surface as 119.
        "SurfaceBodySpec": {"Boundary", "Blend", "ControlPoint"},
        "ExactBRepOperation": {"BoundarySurface", "SurfaceBlend", "SurfaceControlPoint"},
    },
    "v0.3.0": {
        # CD-61: `format_of` writes a document with a stretched line as 107.
        # Peto 2026-12-08 bod 5: `format_of` writes one with a polyline whose corners were
        # moved by their grips as 125.
        # Peto 2026-12-08 bod 9: `format_of` writes one with a dimension drawn or edited in an
        # underlay's drawing, an angular, radius, diameter or elevation one included, as 130,
        # and one with a leader drawn in it (K4) as 132.
        "AddedObject": {"Stretched", "Reshaped", "Dimension", "Redimensioned", "Angular", "Radial", "Elevation", "Leader"},
        # The program worker's answer to a drawing export, never part of a document;
        # ChangedInFile and DeletedInFile too (review 2026-11-04 r19 CD-163 and P3), and
        # Several, every refusal of one export at once (review 2026-11-06 DXF P3), and
        # TextTooLong, a value over the DXF line limit (review 2026-11-07 UL-220), and
        # DrawnTextTooLong, a text drawn so into a DXF 12 drawing (r26 UL-240).
        # DrawnHatchInDxf12, a filled area drawn so into a DXF 12 drawing (review 2026-11-08
        # §5.3 room areas), and LineweightBeforeDxf2000, a lineweight given in Kečup to an
        # object of a drawing older than DXF 2000 (Peťo 2026-12-08 bod 6), and
        # LinetypeScaleInDxf12, a linetype scale given so in a DXF 12 drawing (bod 7b), and
        # TextLinesInDxf12, a one-line text given more lines so (bod 10).
        "DxfEditRefusal": {
            "ReadDifferently", "TooLarge", "ChangedInFile", "DeletedInFile", "Several",
            "TextTooLong", "DrawnTextTooLong", "DrawnHatchInDxf12", "LineweightBeforeDxf2000",
            "LinetypeScaleInDxf12", "TextLinesInDxf12",
        },
        # `format_of` writes a document with a drawn hatch as 109 (review 2026-11-08 §5.3).
        "DrawnShape": {"Hatch"},
        # `format_of` writes a document with a boundary surface as 115, a blend between two
        # surfaces as 118 and a moved control point of a surface as 119.
        "SurfaceBodySpec": {"Boundary", "Blend", "ControlPoint"},
        "ExactBRepOperation": {"BoundarySurface", "SurfaceBlend", "SurfaceControlPoint"},
    },
    "v0.3.1": {
        "AddedObject": {"Reshaped", "Dimension", "Redimensioned", "Angular", "Radial", "Elevation", "Leader"},
        "DxfEditRefusal": {
            "ChangedInFile", "DeletedInFile", "Several", "TextTooLong", "DrawnTextTooLong",
            "DrawnHatchInDxf12", "LineweightBeforeDxf2000", "LinetypeScaleInDxf12",
            "TextLinesInDxf12",
        },
        "DrawnShape": {"Hatch"},
        # `format_of` writes a document with a boundary surface as 115, a blend between two
        # surfaces as 118 and a moved control point of a surface as 119.
        "SurfaceBodySpec": {"Boundary", "Blend", "ControlPoint"},
        "ExactBRepOperation": {"BoundarySurface", "SurfaceBlend", "SurfaceControlPoint"},
    },
    "v0.3.2": {
        "AddedObject": {"Reshaped", "Dimension", "Redimensioned", "Angular", "Radial", "Elevation", "Leader"},
        "DxfEditRefusal": {
            "ChangedInFile", "DeletedInFile", "Several", "TextTooLong", "DrawnTextTooLong",
            "DrawnHatchInDxf12", "LineweightBeforeDxf2000", "LinetypeScaleInDxf12",
            "TextLinesInDxf12",
        },
        "DrawnShape": {"Hatch"},
        # `format_of` writes a document with a boundary surface as 115, a blend between two
        # surfaces as 118 and a moved control point of a surface as 119.
        "SurfaceBodySpec": {"Boundary", "Blend", "ControlPoint"},
        "ExactBRepOperation": {"BoundarySurface", "SurfaceBlend", "SurfaceControlPoint"},
    },
    "v0.3.3": {
        "AddedObject": {"Reshaped", "Dimension", "Redimensioned", "Angular", "Radial", "Elevation", "Leader"},
        # Style comes only from comparing two revisions of a drawing, an answer never kept in
        # a document; an edit's `DxfEditRefusal::ChangedInFile` never carries it (review
        # 2026-11-10 og:R1110-UL-400).
        "Difference": {"Style"},
        # The edit a refusal of a drawing export names, and the refusals of a lineweight
        # in a drawing older than DXF 2000 and of a linetype scale in a DXF 12 one: a
        # worker's answer, never part of a document (Peťo 2026-12-08 bod 6 and 7b;
        # Colored and Layered, bod 8; Retexted, bod 10; Rehatched, bod 11).
        "EditOfObject": {"Weighed", "Linetyped", "Colored", "Layered", "Retexted", "Rehatched"},
        "DxfEditRefusal": {
            "LineweightBeforeDxf2000", "LinetypeScaleInDxf12", "TextLinesInDxf12",
        },
        # `format_of` writes a document with a boundary surface as 115, a blend between two
        # surfaces as 118 and a moved control point of a surface as 119.
        "SurfaceBodySpec": {"Boundary", "Blend", "ControlPoint"},
        "ExactBRepOperation": {"BoundarySurface", "SurfaceBlend", "SurfaceControlPoint"},
    },
    "v0.4.0": {
        "AddedObject": {"Reshaped", "Dimension", "Redimensioned", "Angular", "Radial", "Elevation", "Leader"},
        "EditOfObject": {"Weighed", "Linetyped", "Colored", "Layered", "Retexted", "Rehatched"},
        "DxfEditRefusal": {
            "LineweightBeforeDxf2000", "LinetypeScaleInDxf12", "TextLinesInDxf12",
        },
    },
    "v0.5.0": {
        "AddedObject": {"Reshaped", "Dimension", "Redimensioned", "Angular", "Radial", "Elevation", "Leader"},
        "EditOfObject": {"Weighed", "Linetyped", "Colored", "Layered", "Retexted", "Rehatched"},
        "DxfEditRefusal": {
            "LineweightBeforeDxf2000", "LinetypeScaleInDxf12", "TextLinesInDxf12",
        },
    },
    "v0.6.0": {},
    "v0.6.1": {},
    "v0.6.2": {},
    "v0.6.3": {},
    "v0.6.4": {},
    "v0.6.5": {},
    "v0.6.6": {},
    "v0.6.7": {},
    "v0.7.0": {},
    "v0.7.1": {},
    "v0.7.2": {},
    "v0.7.3": {},
}

# Structs kept as JSON in container extensions and read without `deny_unknown_fields`: a
# release that has the struct reads a field it lacks as absent and drops it at its next
# Save (review 2026-11-10 REL-404). Each names its source and the function that marks the
# entry so that every release refuses the file (container schema 3); a field that function
# ignores (`name: _`) must be known to every release that has the struct.
EXTENSIONS = {
    "SheetSettings": ("crates/ketchup-manufacturing/src/title_block.rs", "lost_by_released_readers"),
}

ENUM = re.compile(
    r"#\[derive\(([^)]*)\)\]\s*(?:#\[[^\]]*\]\s*)*pub(?:\([^)]*\))?\s+enum\s+(\w+)[^{]*\{",
    re.S,
)


def git(*args: str, binary: bool = False) -> str | bytes:
    result = subprocess.run(["git", *args], cwd=ROOT, capture_output=True, check=False)
    if result.returncode != 0:
        sys.exit(f"git {' '.join(args)}: {result.stderr.decode(errors='replace').strip()}")
    return result.stdout if binary else result.stdout.decode("utf-8")


def enum_body(source: str, start: int) -> str:
    depth, end = 1, start
    while depth:
        depth += {"{": 1, "}": -1}.get(source[end], 0)
        end += 1
    return source[start : end - 1]


def variants(body: str) -> set[str]:
    body = re.sub(r"//[^\n]*", "", body)
    body = re.sub(r"#\[[^\]]*\]", "", body)
    # Fields of struct and tuple variants, innermost first.
    while True:
        flat = re.sub(r"\{[^{}]*\}|\([^()]*\)", "", body)
        if flat == body:
            break
        body = flat
    names = (part.split("=")[0].strip() for part in body.split(","))
    return {name for name in names if re.fullmatch(r"[A-Z]\w*", name)}


def serde_enums(ref: str) -> dict[str, set[str]]:
    files = git("ls-tree", "-r", "--name-only", ref, *(f"{crate}/src" for crate in SAVED_CRATES))
    enums: dict[str, set[str]] = {}
    for path in files.split():
        if not path.endswith(".rs"):
            continue
        source = git("show", f"{ref}:{path}")
        for match in ENUM.finditer(source):
            if "Deserialize" in match.group(1):
                enums.setdefault(match.group(2), set()).update(
                    variants(enum_body(source, match.end()))
                )
    return enums


def version(tag: str) -> str:
    return tag.removeprefix("v")


def variant_problems(
    old: dict[str, set[str]],
    new: dict[str, set[str]],
    reviewed: dict[str, set[str]],
    release: str = "0.2.0",
) -> list[str]:
    problems = []
    for name, known in sorted(old.items()):
        current = new.get(name)
        if current is None:
            problems.append(f"{name}: {release} has this enum, HEAD no longer does")
            continue
        for variant in sorted(known - current):
            problems.append(f"{name}::{variant}: removed, so a file of {release} using it no longer opens")
        for variant in sorted(current - known - reviewed.get(name, set())):
            problems.append(
                f"{name}::{variant}: new since {release}; keep a document using it out of the "
                f"formats {release} reads and add it to REVIEWED"
            )
    return problems


def struct_fields(source: str, name: str) -> set[str] | None:
    match = re.search(rf"pub struct {name}\s*\{{", source)
    if not match:
        return None
    body = re.sub(r"//[^\n]*", "", enum_body(source, match.end()))
    return set(re.findall(r"\bpub\s+(\w+)\s*:", body))


def ignored_fields(source: str, name: str, function: str) -> set[str]:
    """The fields of `name` that `function` does not bind: `field: _`, those `..` leaves
    out, and every one when it takes `self` apart nowhere (review 2026-11-20 ac P3:
    only `field: _,` with its comma was read, so the last field of a one-line pattern,
    `..` and a function without the pattern passed). A field bound to an unused `_name`
    is not marked, and with several patterns one that leaves a field out is enough
    (review 2026-11-21 ac P3: `b: _b` counted, and only the first pattern was read)."""
    match = re.search(rf"fn {function}\s*\([^)]*\)[^{{]*\{{", source)
    if not match:
        sys.exit(f"HEAD: no fn {function}")
    fields = struct_fields(source, name)
    if fields is None:
        sys.exit(f"HEAD: no struct {name}")
    body = re.sub(r"//[^\n]*", "", enum_body(source, match.end()))
    patterns = list(re.finditer(rf"\blet\s+(?:Self|{name})\s*\{{([^}}]*)\}}\s*=", body))
    if not patterns:
        return fields
    ignored = set()
    for pattern in patterns:
        bound = set()
        for entry in pattern.group(1).split(","):
            taken = re.fullmatch(r"\s*(?:ref\s+)?(?:mut\s+)?(\w+)\s*(?::\s*(.*?)\s*)?", entry, re.S)
            unused = taken and re.fullmatch(r"(?:ref\s+)?(?:mut\s+)?_\w*", taken.group(2) or "")
            if taken and not unused:
                bound.add(taken.group(1))
        ignored |= fields - bound
    return ignored


def field_problems(name: str, function: str, head: str, old: str, release: str) -> list[str]:
    """The fields of `name` that `function` in the source `head` leaves unmarked and the
    release with the source `old` does not know; none when the release lacks the struct."""
    known = struct_fields(old, name)
    if known is None:
        return []
    return [
        f"{name}::{field}: {release} drops it at its next Save; mark it in {function}"
        for field in sorted(ignored_fields(head, name, function) - known)
    ]


def extension_problems(tag: str) -> list[str]:
    problems = []
    for name, (path, function) in EXTENSIONS.items():
        listed = subprocess.run(
            ["git", "cat-file", "-e", f"{tag}:{path}"], cwd=ROOT, capture_output=True, check=False
        )
        if listed.returncode == 0:
            problems += field_problems(
                name, function, git("show", f"HEAD:{path}"), git("show", f"{tag}:{path}"), version(tag)
            )
    return problems


def product(expression: str) -> int:
    """The value of a constant written as a product of integers, e.g. `64 * 1024 * 1024`."""
    value = 1
    for factor in expression.split("*"):
        value *= int(factor.strip().replace("_", ""))
    return value


def newest_underlay_version(source: str) -> int:
    """The highest version of an underlay's blob whose magic `source` names (0 for none),
    not how often magics are written: a comment or test repeating one would hide a newer
    blob (review 2026-11-26 R1126og-DXF-1103)."""
    return max((int(digits) for digits in re.findall(r'b"KUNDRLY(\d+)"', source)), default=0)


def underlay_versions(tag: str) -> int:
    """How many versions of an underlay's blob the release draws (0 before underlays): a
    file it opens with a newer one shows the underlay blank (review 2026-11-25
    R1125og-DXF-1001)."""
    path = f"{tag}:crates/ketchup-model/src/underlay.rs"
    listed = subprocess.run(["git", "cat-file", "-e", path], cwd=ROOT, capture_output=True, check=False)
    return newest_underlay_version(git("show", path)) if listed.returncode == 0 else 0


def what_it_reads(tag: str) -> list[str]:
    """The reader's arguments: the newest format, the container schemas, the file size
    (0 for none) and the versions of an underlay's blob the release reads, from its own
    source."""
    codec = git("show", f"{tag}:crates/ketchup-model/src/persistence/snapshot_codec.rs")
    persistence = git("show", f"{tag}:crates/ketchup-model/src/persistence.rs")
    # 0.6.0 keeps a container schema in `persistence/container.rs` too (underlay corners).
    container = f"{tag}:crates/ketchup-model/src/persistence/container.rs"
    listed = subprocess.run(["git", "cat-file", "-e", container], cwd=ROOT, capture_output=True, check=False)
    schema_source = persistence + (git("show", container) if listed.returncode == 0 else "")
    newest = re.search(r"const SNAPSHOT_FORMAT: u16 = (\d+);", codec)
    schemas = sorted(set(re.findall(r"const \w*CONTAINER_SCHEMA: u16 = (\d+);", schema_source)), key=int)
    if not newest or not schemas:
        sys.exit(f"{tag}: no SNAPSHOT_FORMAT or CONTAINER_SCHEMA in its persistence")
    limit = re.search(r"const MAX_NATIVE_DOCUMENT_BYTES: usize = ([\d_ *]+);", persistence)
    return [
        newest.group(1),
        ",".join(schemas),
        str(product(limit.group(1))) if limit else "0",
        str(underlay_versions(tag)),
    ]


PATH_DEPENDENCY = re.compile(r'path\s*=\s*"\.\./([\w-]+)"')


def old_crates(tag: str) -> tuple[str, ...]:
    """OLD_CRATES and every crate they depend on by path in the tag: 0.3.3's model
    depends on `ketchup-rejection`, which 0.3.2's did not."""
    crates, pending = [], list(OLD_CRATES)
    while pending:
        crate = pending.pop(0)
        if crate in crates:
            continue
        crates.append(crate)
        manifest = git("show", f"{tag}:{crate}/Cargo.toml")
        pending += (f"crates/{name}" for name in PATH_DEPENDENCY.findall(manifest))
    return tuple(crates)


def old_workspace(tag: str, target: Path) -> Path:
    """The crates of the tag under `target`, in a workspace of their own and the reader."""
    source = target / f"release-{version(tag)}"
    commit = git("rev-parse", f"{tag}^{{commit}}").strip()
    crates = old_crates(tag)
    marker = source / "commit"
    stamp = "\n".join((commit, *crates))
    if not (marker.is_file() and marker.read_text().strip() == stamp):
        shutil.rmtree(source, ignore_errors=True)
        archive = git("archive", tag, "Cargo.toml", "Cargo.lock", "rust-toolchain.toml", *crates, binary=True)
        with tarfile.open(fileobj=io.BytesIO(archive)) as tar:
            tar.extractall(source, filter="data")
        manifest = (source / "Cargo.toml").read_text(encoding="utf-8")
        members = ", ".join(f'"{crate}"' for crate in (*crates, "reader"))
        manifest = re.sub(r"^members = \[.*?\]$", f"members = [{members}]", manifest, flags=re.M | re.S)
        manifest = re.sub(r"^exclude = .*?$\n", "", manifest, flags=re.M)
        manifest = re.sub(r"^\[patch\.crates-io\]\n(?:[^\[\n].*\n)*", "", manifest, flags=re.M)
        (source / "Cargo.toml").write_text(manifest, encoding="utf-8")
        marker.write_text(stamp)
    reader = source / "reader"
    (reader / "src").mkdir(parents=True, exist_ok=True)
    (reader / "Cargo.toml").write_text(
        '[package]\nname = "release-reader"\nversion = "0.0.0"\nedition = "2024"\n'
        'publish = false\n\n[dependencies]\nketchup-model = { path = "../crates/ketchup-model" }\n',
        encoding="utf-8",
    )
    main = reader / "src" / "main.rs"
    text = (ROOT / "scripts" / "release_reader.rs").read_text(encoding="utf-8")
    if not main.is_file() or main.read_text(encoding="utf-8") != text:
        main.write_text(text, encoding="utf-8")
    return source


def cache_key(tags) -> str:
    """The key of the releases' builds: each tag with the toolchain and the Cargo.lock it
    builds with, the reader's source and BUILD_ENV. A tag does not change, so a build kept
    under the key is the one a fresh build would make (idea #214)."""
    parts = [
        f"{tag} {git('rev-parse', f'{tag}:rust-toolchain.toml').strip()} {git('rev-parse', f'{tag}:Cargo.lock').strip()}"
        for tag in tags
    ]
    parts.append(hashlib.sha256((ROOT / "scripts" / "release_reader.rs").read_bytes()).hexdigest())
    parts.append(repr(sorted(BUILD_ENV.items())))
    return hashlib.sha256("\n".join(parts).encode("utf-8")).hexdigest()


def write_files(directory: Path) -> int:
    """Keeps every file the model tests save in `directory`. A failing test does not stop the
    reads: the files the others saved are still read (review 2026-11-01 TST-44)."""
    env = dict(os.environ, KETCHUP_SAVED_FILES_DIR=str(directory))
    result = subprocess.run(
        ["cargo", "test", "--locked", "-q", "-p", "ketchup-model", "--features", "ketchup-model/saved-files"],
        cwd=ROOT, env=env, check=False,
    )
    if result.returncode != 0:
        print("the model tests that write the files failed; reading the files they saved", flush=True)
    if not any(directory.iterdir()):
        raise SystemExit("the model tests saved no file to read")
    return result.returncode


def captured(command: list, **kwargs) -> tuple[int, str]:
    """`command`'s exit code and what it wrote, stderr included."""
    result = subprocess.run(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, check=False, **kwargs)
    return result.returncode, (getattr(result, "stdout", None) or b"").decode("utf-8", "replace")


def read_files(tag: str, target: Path, files: Path, resaved: Path) -> tuple[int, str]:
    """The release opens every file and saves again each it opens to `resaved`; HEAD then
    finds in each the document of the original (review 2026-11-04 REL-143: a struct field
    the release does not know is dropped by that save, and opening alone passes). Returns
    the exit code and the report, as the releases read at once (idea #214: one after
    another they took 22 to 34 minutes of the ubuntu job). Each release builds in a target
    of its own, so no other build replaces its reader before it runs."""
    source = old_workspace(tag, target)
    env = {key: value for key, value in os.environ.items() if key != "CARGO_TARGET_DIR"}
    env.update(BUILD_ENV)
    report = [f"Kečup {version(tag)} opens the saved files:\n"]
    resaved.mkdir()
    opened, output = captured(
        ["cargo", "run", "-q", "-p", "release-reader", "--target-dir", str(source / "target"),
         "--", files, *what_it_reads(tag), resaved],
        cwd=source, env=env,
    )
    report += [output, f"HEAD opens what Kečup {version(tag)} saved again:\n"]
    kept, output = captured(
        ["cargo", "run", "--locked", "-q", "-p", "ketchup-model", "--example", "resaved",
         "--", files, resaved, f"Kečup {version(tag)}"],
        cwd=ROOT,
    )
    report.append(output)
    return opened or kept, "".join(report)


def main(arguments: list[str]) -> int:
    # A Windows console (CI's included) writes cp1252, which has no "č" in "Kečup".
    sys.stdout.reconfigure(encoding="utf-8")
    tags = [arguments[arguments.index("--tag") + 1]] if "--tag" in arguments else list(RELEASES)
    if "--cache-key" in arguments:
        print(cache_key(tags))
        return 0
    failed = False
    for tag in tags:
        problems = variant_problems(
            serde_enums(tag), serde_enums("HEAD"), REVIEWED.get(tag, {}), version(tag)
        ) + extension_problems(tag)
        for problem in problems:
            print(f"variant: {problem}")
        if problems:
            failed = True
        else:
            print(f"variants: the serde enums of {tag} gained only reviewed variants")
    if failed or "--variants-only" in arguments:
        return int(failed)
    target = Path(os.environ.get("CARGO_TARGET_DIR") or ROOT / "target")
    with tempfile.TemporaryDirectory(prefix="ketchup-saved-files-") as written:
        written_by_tests = 0
        if "--files" in arguments:
            files = Path(arguments[arguments.index("--files") + 1]).resolve()
        else:
            files = Path(written)
            written_by_tests = write_files(files)
        resaved = [Path(written) / f"resaved-{version(tag)}" for tag in tags]
        results = []
        with ThreadPoolExecutor(max_workers=min(len(tags), os.cpu_count() or 1)) as pool:
            reads = [
                pool.submit(read_files, tag, target, files, directory)
                for tag, directory in zip(tags, resaved)
            ]
            for read in reads:
                code, report = read.result()
                print(report, end="", flush=True)
                results.append(code)
        results.append(written_by_tests)
        # A file Save could not keep leaves a `.lost` mark naming why; the readers open only
        # `.ketchup` files, so without this the file is missing from the reads unseen
        # (review 2026-11-03 TST-122).
        for mark in sorted(files.glob("*.lost")):
            print(f"a saved file was not kept: {mark.read_text(encoding='utf-8', errors='replace')}")
            results.append(1)
        # A release that does not restore a file's history saves none in history/, and its
        # comparison is skipped; each release read must restore one (review 2026-11-06 P3,
        # and r23 P3: one restoring it let another that stopped pass).
        for tag, directory in zip(tags, resaved):
            if not any((directory / "history").glob("*.ketchup")):
                print(f"Kečup {version(tag)} restored the Undo history of no file, so none was compared")
                results.append(1)
    return 1 if any(results) else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
