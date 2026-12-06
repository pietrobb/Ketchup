"""The changelog's Unreleased section stays short.

R1126ac P3: Unreleased grew to 119 lines of about 600 characters each (70.6 KB)
before 0.4.0, though the changelog says briefly what changed for users. Its
entries and the whole section have a ceiling; a release moves the section under
its version, which starts the next one empty. The ceilings may only go down.
"""
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CHANGELOG = ROOT / "CHANGELOG.md"
# Bytes of the whole Unreleased section, heading included.
SECTION_LIMIT = 12_000
# Characters of one entry (one `- ` line).
ENTRY_LIMIT = 900


def sections(text):
    """{heading: section text} of every `## ` section."""
    return {part.splitlines()[0]: part for part in text.split("\n## ")[1:]}


def too_long(section):
    """What of `section` passes its ceilings, as lines to print."""
    found = []
    size = len(section.encode("utf-8"))
    if size > SECTION_LIMIT:
        found.append(f"the section has {size} bytes, more than {SECTION_LIMIT}")
    for number, line in enumerate(section.splitlines(), 1):
        if line.startswith("- ") and len(line) > ENTRY_LIMIT:
            found.append(f"entry on line {number} has {len(line)} characters, more than {ENTRY_LIMIT}")
    return found


def test_unreleased_stays_within_its_ceilings():
    unreleased = sections(CHANGELOG.read_text(encoding="utf-8"))["Unreleased"]
    assert too_long(unreleased) == []


def test_the_ceilings_refuse_what_0_4_0_gathered_as_unreleased():
    released = next(
        text
        for heading, text in sections(CHANGELOG.read_text(encoding="utf-8")).items()
        if heading.startswith("0.4.0 ")
    )
    found = too_long(released)
    assert any("the section has" in line for line in found), found
    assert any(line.startswith("entry on line") for line in found), found
