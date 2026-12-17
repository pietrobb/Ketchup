"""The customer's half of the V9d round trip in the built web Viewer.

Opens the author's export through a shared link in Chrome, checks that the
scene and its dimension are drawn, selects the board and checks that its notes
are shown, turns the model, writes a comment with an arrow onto the board and
saves it for the author. It writes the fixture `web.ketchup-comments` of the
Rust test
`comments_made_in_the_viewers_of_every_platform_show_the_author_the_customer_s_view_and_arrow`
in crates/ketchup-app, which checks what the author sees; the export is that
test's `model.ketchup-view`. Then a cut-short comments file, a JSON of another
kind and the saved comments on a changed export are refused, and the model and
comments open before stay. Screenshots of every step are kept beside the
comments file as web-*.png.

usage: python customer_round_trip.py <site-folder> <model.ketchup-view> <comments-file>
"""

import os
import shutil
import sys
import time
from pathlib import Path

from browser_smoke import SAVE_PICKER, TIMEOUT_MS, panel_left, serve, status
from playwright.sync_api import sync_playwright
from PIL import Image

COMMENT = "Make the board 20 mm thicker"
# The round-trip export after a change of its model: comments of the export
# before belong to another export.
CHANGED = Path(__file__).resolve().parents[3] / "crates/ketchup-viewer/tests/fixtures/changed-model.ketchup-view"


def fields(text):
    """The `name=value` parts of the Viewer's status."""
    return dict(part.split("=", 1) for part in text.split() if "=" in part)


def status_until(page, wanted, timeout_s=20):
    """The status once `wanted(status)` holds, or the last one after timeout_s."""
    deadline = time.monotonic() + timeout_s
    while True:
        text = page.eval_on_selector("#ketchup-viewer", "c => c.dataset.ketchupViewer || ''")
        if wanted(text) or time.monotonic() > deadline:
            return text
        page.wait_for_timeout(200)


def open_comments(page, path, listed=0):
    """Open a comments file with the panel's Open comments button, with no
    component picked and no comment or one comment listed above it."""
    with page.expect_file_chooser() as chooser:
        page.mouse.click(panel_left(page) + 50, 216 if listed else 165)
    chooser.value.set_files(path)


def refusals(page, base, exchange, returned, check):
    """Damaged, foreign and other-export comments are refused; what was open stays."""
    data = Path(returned).read_bytes()
    cut = Path(exchange, "web-cut.ketchup-comments")
    cut.write_bytes(data[: len(data) // 2])
    foreign = Path(exchange, "web-foreign.ketchup-comments")
    foreign.write_text('{"format":"something-else","version":1}', encoding="utf-8")

    # Each refusal on a new page: the error moves the panel's buttons.
    for label, path in [("cut-short comments", cut), ("JSON of another kind", foreign)]:
        page.goto(f"{base}/index.html?model=model.ketchup-view")
        opened = fields(status(page, "ready"))
        page.wait_for_timeout(800)
        open_comments(page, returned)
        imported = status_until(page, lambda s: fields(s).get("comments") == "1")
        check("saved comments open again", fields(imported).get("comments") == "1", imported)
        open_comments(page, path, listed=1)
        refused = status_until(page, lambda s: s.startswith("error"))
        kept = fields(refused)
        check(
            f"{label} refused, the model and its comment stay open",
            refused.startswith("error viewer.package.invalid ")
            and kept.get("components") == opened["components"]
            and kept.get("comments") == "1",
            refused,
        )
    page.screenshot(path=os.path.join(exchange, "web-7-refused.png"))

    page.goto(f"{base}/index.html?model=changed.ketchup-view")
    changed = fields(status(page, "ready"))
    page.wait_for_timeout(800)
    open_comments(page, returned)
    refused = status_until(page, lambda s: s.startswith("error"))
    check(
        "comments of another export refused, the changed export stays open",
        refused.startswith("error viewer.package.invalid ")
        and fields(refused).get("components") == changed["components"]
        and fields(refused).get("comments") == "0",
        refused,
    )


def selected_point(page, path):
    """A point of the selected (orange) board nearest to the middle of the view."""
    page.screenshot(path=path)
    shot = Image.open(path).convert("RGB")
    right = panel_left(page) - 30
    centre = (right / 2, shot.size[1] / 2)
    points = [
        (x, y)
        for y in range(80, shot.size[1] - 20, 5)
        for x in range(20, right, 5)
        if (lambda r, g, b: r > 200 and 120 < g < 200 and b < 90)(*shot.getpixel((x, y)))
    ]
    assert points, "the selected board is not visible"
    return min(points, key=lambda p: (p[0] - centre[0]) ** 2 + (p[1] - centre[1]) ** 2)


def main():
    site, model, returned = sys.argv[1], sys.argv[2], sys.argv[3]
    exchange = os.path.dirname(os.path.abspath(returned))
    shutil.copy(model, os.path.join(site, "model.ketchup-view"))
    shutil.copy(CHANGED, os.path.join(site, "changed.ketchup-view"))
    server, base = serve(site)
    failures = []

    def check(label, ok, detail=""):
        print(f"{'PASS' if ok else 'FAIL'} web: {label} {detail}".rstrip())
        if not ok:
            failures.append(label)

    def shot(name):
        page.screenshot(path=os.path.join(exchange, f"web-{name}.png"))

    def panel(dx, y):
        page.mouse.click(panel_left(page) + dx, y)
        page.wait_for_timeout(400)

    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(channel="chrome", args=["--enable-unsafe-webgpu"])
        page = browser.new_page(viewport={"width": 1100, "height": 760}, locale="en-US")
        page.add_init_script(SAVE_PICKER)
        page.on("dialog", lambda dialog: dialog.accept())
        errors = []
        page.on("pageerror", lambda error: errors.append(str(error)))

        page.goto(f"{base}/index.html?model=model.ketchup-view")
        opened = status(page, "ready")
        check("the shared link opens the author's export", "scenes=1" in opened, opened)
        page.wait_for_timeout(1500)
        drawn = status_until(page, lambda s: int(fields(s).get("dimensions", 0)) >= 1)
        check("the scene's dimension is drawn", int(fields(drawn).get("dimensions", 0)) >= 1, drawn)
        shot("1-scene")
        page.mouse.click(430, 400)  # the board, in the author's scene
        page.wait_for_timeout(600)
        noted = status_until(page, lambda s: int(fields(s).get("notes", 0)) >= 1)
        check("the board's notes are shown", int(fields(noted).get("notes", 0)) >= 1, noted)
        shot("2-board")

        # Turned to a view of their own.
        page.mouse.move(300, 600)
        page.mouse.down()
        for step in range(1, 7):
            page.mouse.move(300 + 12 * step, 600 - 5 * step)
            page.wait_for_timeout(30)
        page.mouse.up()
        page.wait_for_timeout(400)
        tip = selected_point(page, os.path.join(exchange, "web-3-turned.png"))
        panel(64, 247)  # Add comment
        shot("4-form")
        panel(110, 264)  # Your name
        page.keyboard.type("Jana")
        panel(110, 316)  # Comment
        page.keyboard.type(COMMENT)
        panel(44, 370)  # Add arrow
        page.mouse.click(*tip)
        page.wait_for_timeout(300)
        page.mouse.click(60, 100)
        page.wait_for_timeout(400)
        shot("5-arrow")
        panel(52, 391)  # Save comment, below Remove arrows once there is one
        written = status(page, "ready")
        check("the comment is kept", "comments=1" in written, written)
        shot("6-saved")
        page.evaluate("() => { window.__picker.cancel = false; }")
        panel(95, 368)  # Save comments for the author
        page.wait_for_function("() => window.__picker.saved !== null", timeout=TIMEOUT_MS)
        saved = page.evaluate("() => window.__picker")
        check("comments saved for the author", bool(saved["saved"]), saved["name"])
        with open(returned, "wb") as file:
            file.write(bytes(saved["saved"]))
        refusals(page, base, exchange, returned, check)
        check("no script errors", not errors, "; ".join(errors))
        browser.close()
    server.shutdown()
    sys.exit(1 if failures else 0)


if __name__ == "__main__":
    main()
