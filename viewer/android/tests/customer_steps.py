"""The customer's steps in the Android Kečup Viewer on an emulator or phone, by touch.

Opens the author's export (crates/ketchup-app/tests/fixtures/viewer_round_trip/
model.ketchup-view), checks its scene, the dimension switch and the board's
notes, writes a comment with an arrow onto the board, saves it for the author
through Android's save dialog and checks the saved file as
scripts/macos/check_viewer_ios_comments.py does the iPhone's: the board
selected, the arrow's tip on it, the customer's own camera. The author's
Kečup opening such a file is tested on the stored fixture android.ketchup-comments
(`comments_made_in_the_web_and_android_viewers_show_the_author_the_customer_s_view_and_arrow`).

Every step is a tap, swipe or typed text sent through adb into the Viewer's
window. The Viewer built with `-UiProbe` writes the controls it laid out and
what it shows to ui-tree.txt; the script finds controls there by their English
label and checks what came of each step. The Viewer's data on the device are
cleared first, so run it on a test emulator without a window or an unlocked
test phone with no model.ketchup-comments in Downloads:

    emulator -avd <name> -no-window -gpu host -no-audio -no-boot-anim
    scripts\\windows\\check-android-viewer-workflow.ps1

which builds a debug Viewer with -UiProbe and runs this script with
KETCHUP_VIEWER_APK naming it.

An emulator is not a phone: this proves the Viewer's own steps, not a phone's
touch screen, GPU or speed.
"""

import io
import json
import math
import os
import re
import subprocess
import sys
import time
import xml.etree.ElementTree as ElementTree
from pathlib import Path

from PIL import Image, ImageChops

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "scripts" / "macos"))
from check_viewer_ios_comments import HEADER, camera_problems, export_of  # noqa: E402
SDK = Path(os.environ.get("ANDROID_HOME") or Path(os.environ["LOCALAPPDATA"]) / "Android" / "Sdk")
ADB = str(SDK / "platform-tools" / "adb.exe")
APP = "sk.ketchup.viewer"
FILES = f"/sdcard/Android/data/{APP}/files"
MODEL = ROOT / "crates/ketchup-app/tests/fixtures/viewer_round_trip/model.ketchup-view"
APK = Path(os.environ.get("KETCHUP_VIEWER_APK") or ROOT / "target/viewer-android/ketchup-viewer-probe.apk")
# What the export holds; the author-side test checks the same.
SCENE = "Desk for Jana"
NOTES = ["Under the window", "HPL 0.8 mm on both faces"]
COMMENT = "Make the board 20 mm thicker"
AUTHOR = "Jana"
SAVED = "/sdcard/Download/model.ketchup-comments"
# Android's save dialog (DocumentsUI, AOSP and Google's) names its Save button
# android:id/button1 in any language; its label follows the phone's language, so the
# label is only a fallback for a vendor's dialog with another id.
SAVE_BUTTON_ID = "android:id/button1"
SAVE_LABELS = {"save", "uložiť"}
TIMEOUT = 20.0


def adb(*args, binary=False):
    result = subprocess.run([ADB, *args], capture_output=True)
    if result.returncode:
        raise AssertionError(f"adb {' '.join(args)} failed: {result.stdout!r} {result.stderr!r}")
    return result.stdout if binary else result.stdout.decode("utf-8", "replace")


class Viewer:
    def __init__(self, out):
        self.out = out
        self.failed = 0

    def check(self, label, ok, detail=""):
        print(f"{'PASS' if ok else 'FAIL'} {label} {detail}".rstrip())
        if not ok:
            self.failed += 1
        return ok

    def require(self, label, ok, detail=""):
        if not self.check(label, ok, detail):
            raise AssertionError(label)

    def in_front(self):
        activities = adb("shell", "dumpsys", "activity", "activities")
        return re.search(rf"topResumedActivity=ActivityRecord\{{\S+ \S+ {re.escape(APP)}/", activities)

    def tree(self):
        """The status and the controls the Viewer laid out last, while it is in front."""
        if not self.in_front():
            raise AssertionError("the Viewer is no longer in front")
        lines = adb("shell", "cat", f"{FILES}/ui-tree.txt").splitlines()
        status = dict(field.split("=", 1) for field in lines[0].split()[1:])
        controls = []
        for line in lines[1:]:
            fields = line.split("\t")
            y0, x0, y1, x1 = map(float, fields[0].split())
            controls.append(
                {
                    "rect": (x0, y0, x1, y1),
                    "kind": fields[1],
                    "label": fields[2],
                    "text": fields[3],
                    "flags": fields[5].split(),
                }
            )
        return status, controls

    def wait(self, what, condition):
        """The first (status, controls) for which condition holds."""
        deadline = time.monotonic() + TIMEOUT
        while True:
            try:
                status, controls = self.tree()
                if condition(status, controls):
                    return status, controls
            except (AssertionError, IndexError, ValueError) as error:
                # A file being replaced reads short; a Viewer gone from the front does not come back.
                if "no longer in front" in str(error):
                    raise
            if time.monotonic() > deadline:
                raise AssertionError(f"waited {TIMEOUT:.0f} s for {what}")
            time.sleep(0.3)

    def control(self, label, kind=None):
        """The control labelled `label`, scrolled into view."""
        for _ in range(6):
            _, controls = self.tree()
            found = find(controls, label, kind)
            if found is None:
                raise AssertionError(f"no control '{label}'")
            if not {"hidden", "clipped"} & set(found["flags"]):
                return found
            # Under the model the strip scrolls: drag it up by a third of its height.
            view = find(controls, "Model view")["rect"]
            top, bottom = view[3] + 40, screen_height() - 120
            swipe((540, bottom), (540, bottom - (bottom - top) / 3), 400)
            time.sleep(0.8)
        raise AssertionError(f"'{label}' did not scroll into view")

    def tap(self, label, kind=None):
        tap(centre(self.control(label, kind)["rect"]))
        time.sleep(0.8)

    def type_into(self, label, text):
        """Types `text` into the field under the label, then closes the keyboard
        by tapping the comments heading: Back with a written comment would send
        the Viewer to the background, as it does for the customer."""
        heading = self.control(label, "Label")
        _, controls = self.tree()
        fields = [c for c in controls if c["kind"] == "TextEdit" and c["rect"][1] >= heading["rect"][3] - 1]
        field = min(fields, key=lambda c: c["rect"][1])
        tap(centre(field["rect"]))
        view_before = find(controls, "Model view")["rect"]
        self.wait("the keyboard", lambda s, c: find(c, "Model view")["rect"] != view_before)
        adb("shell", "input", "text", text.replace(" ", "%s"))
        time.sleep(1.0)
        self.tap("Comments", "Label")
        self.wait("the keyboard to close", lambda s, c: find(c, "Model view")["rect"] == view_before)

    def shot(self, name):
        image = Image.open(io.BytesIO(adb("exec-out", "screencap", "-p", binary=True))).convert("RGB")
        image.save(self.out / f"{name}.png")
        return image


def find(controls, label, kind=None):
    return next((c for c in controls if c["label"] == label and kind in (None, c["kind"])), None)


def centre(rect):
    return ((rect[0] + rect[2]) / 2, (rect[1] + rect[3]) / 2)


def tap(point):
    adb("shell", "input", "tap", str(round(point[0])), str(round(point[1])))


def swipe(start, end, millis):
    adb("shell", "input", "swipe", *(str(round(v)) for v in (*start, *end)), str(millis))


def screen_height():
    return int(re.search(r"(\d+)x(\d+)", adb("shell", "wm", "size")).group(2))


def changed_share(a, b, rect):
    """Share of the model view's pixels that differ visibly between two screenshots."""
    box = tuple(round(v) for v in rect)
    difference = ImageChops.difference(a.crop(box), b.crop(box)).convert("L")
    histogram = difference.histogram()
    return sum(histogram[41:]) / sum(histogram)


def points(image, rect, test, step=12):
    x0, y0, x1, y1 = (round(v) for v in rect)
    return [
        (x, y)
        for y in range(y0 + 10, y1 - 10, step)
        for x in range(x0 + 10, x1 - 10, step)
        if test(*image.getpixel((x, y)))
    ]


def middle(found):
    """The found point closest to the middle of all of them."""
    xs = sorted(x for x, _ in found)
    ys = sorted(y for _, y in found)
    mx, my = xs[len(xs) // 2], ys[len(ys) // 2]
    return min(found, key=lambda p: (p[0] - mx) ** 2 + (p[1] - my) ** 2)


def coloured(r, g, b):
    return max(r, g, b) - min(r, g, b) > 60


def selection_orange(r, g, b):
    return r > 200 and 100 < g < 200 and b < 90


def start(viewer):
    emulator = adb("shell", "getprop", "ro.kernel.qemu").strip() == "1"
    if not emulator:
        # Never remove a customer's previous download to make room for the test.
        adb("shell", "test", "!", "-e", SAVED)
    adb("install", "-r", str(APK))
    adb("shell", "am", "force-stop", APP)
    adb("shell", "pm", "clear", APP)
    locale = adb("shell", "getprop", "persist.sys.locale").strip() or adb("shell", "getprop", "ro.product.locale").strip()
    if not locale.startswith("en"):
        # The labels the script looks for are English: on a phone set to another
        # language the Viewer starts in English as if the customer had chosen it
        # in its Settings menu. Android's own save dialog stays in the phone's language.
        adb("shell", "run-as", APP, "sh", "-c", "'mkdir -p files && echo language = en > files/viewer-settings.txt'")
    adb("shell", "mkdir", "-p", FILES)
    if emulator:
        adb("shell", "rm", "-f", SAVED)
    adb("push", str(MODEL), f"{FILES}/model.ketchup-view")
    adb("shell", "am", "start", "-W", "-n", f"{APP}/.ViewerActivity")
    status, _ = viewer.wait("the model", lambda s, c: s.get("components", "0") != "0" and find(c, "Model view"))
    viewer.check("the author's export opens", status["scenes"] == "1" and status["error"] == "none", str(status))


def dimensions(viewer):
    status, _ = viewer.wait("the scene's dimension", lambda s, c: int(s["dimensions"]) >= 1)
    viewer.check("the scene's dimension is drawn", True, f"dimensions={status['dimensions']}")
    viewer.tap("Views")
    viewer.require("the switch is on", "on" in viewer.control("Show dimensions", "Checkbox")["flags"])
    viewer.tap("Show dimensions", "Checkbox")
    status, _ = viewer.wait("no dimension", lambda s, c: s["dimensions"] == "0")
    viewer.check("switched off, no dimension is drawn", True)
    viewer.tap("Views")
    viewer.tap("Show dimensions", "Checkbox")
    status, _ = viewer.wait("the dimension again", lambda s, c: int(s["dimensions"]) >= 1)
    viewer.check("switched on, the dimension is back", True, f"dimensions={status['dimensions']}")


def scenes(viewer):
    _, controls = viewer.tree()
    view = find(controls, "Model view")["rect"]
    scene = viewer.shot("1-scene")
    swipe(centre(view), (centre(view)[0] + 300, centre(view)[1] + 150), 500)
    time.sleep(1.2)
    turned = viewer.shot("2-turned")
    moved = changed_share(scene, turned, view)
    viewer.check("a swipe turns the model away from the scene", moved > 0.02, f"{moved:.1%} of the view changed")
    viewer.tap(SCENE)
    time.sleep(0.8)
    back = viewer.shot("3-scene-again")
    left = changed_share(scene, back, view)
    viewer.check("tapping the scene shows the author's view again", left < 0.005, f"{left:.2%} differs")


def notes(viewer):
    _, controls = viewer.tree()
    view = find(controls, "Model view")["rect"]
    found = points(viewer.shot("4-before-pick"), view, coloured, step=24)
    viewer.require("components are drawn to tap", bool(found))
    # The board fills the middle of the author's scene; other parts are tried after it.
    first = middle(found)
    for point in [first] + sorted(found, key=lambda p: (p[0] - first[0]) ** 2 + (p[1] - first[1]) ** 2)[1:8]:
        tap(point)
        time.sleep(1.0)
        status, controls = viewer.tree()
        if find(controls, "board", "Label"):
            break
    else:
        raise AssertionError("no tap selected the board")
    viewer.check("a tap on the board selects it", True, f"at {point}")
    shown = [note for note in NOTES if find(controls, note, "Label")]
    viewer.check("the board's notes are shown", status["notes"] == "2" and shown == NOTES, f"notes={status['notes']}")
    viewer.check("its own size joins the scene's dimension", int(status["dimensions"]) >= 2, f"dimensions={status['dimensions']}")


def comment(viewer):
    _, controls = viewer.tree()
    view = find(controls, "Model view")["rect"]
    swipe(centre(view), (centre(view)[0] + 160, centre(view)[1] + 90), 500)
    time.sleep(1.0)
    viewer.tap("Add comment")
    viewer.type_into("Comment", COMMENT)
    viewer.type_into("Your name (optional)", AUTHOR)
    viewer.tap("Add arrow")
    _, controls = viewer.wait("the arrow's first tap", lambda s, c: find(c, "Tap the point the arrow shows"))
    view = find(controls, "Model view")["rect"]
    selected = points(viewer.shot("5-arrow"), view, selection_orange)
    viewer.require("the selected board shows in the view", bool(selected))
    tap(middle(selected))
    viewer.wait("the arrow's second tap", lambda s, c: find(c, "Tap where the arrow starts"))
    tap((view[0] + 105, view[1] + 105))
    viewer.wait("the arrow", lambda s, c: find(c, "Arrows: 1"))
    viewer.check("an arrow points onto the board", True)
    viewer.tap("Save comment")
    status, _ = viewer.wait("the comment", lambda s, c: s["comments"] == "1")
    viewer.check("the comment is written", status["unsaved"] == "true", str(status))
    viewer.shot("6-comment")


def save_dialog():
    """Android's save dialog as uiautomator sees it."""
    adb("shell", "uiautomator", "dump", "/sdcard/ui.xml")
    return ElementTree.fromstring(adb("shell", "cat", "/sdcard/ui.xml"))


def save(viewer):
    viewer.tap("Save comments for the author")
    deadline = time.monotonic() + TIMEOUT
    while True:
        nodes = list(save_dialog().iter("node"))
        clickable = [n for n in nodes if n.get("clickable") == "true"]
        button = next((n for n in clickable if n.get("resource-id") == SAVE_BUTTON_ID), None)
        if button is None:
            button = next((n for n in clickable if n.get("text", "").lower() in SAVE_LABELS), None)
        if button is not None:
            break
        if time.monotonic() > deadline:
            raise AssertionError("Android's save dialog did not offer Save")
        time.sleep(0.5)
    # android:id/title is also each file's name in the list; header_title is the folder's.
    names = [n.get("text") for n in nodes if n.get("resource-id", "").endswith(":id/header_title")]
    x0, y0, x1, y1 = map(int, re.findall(r"\d+", button.get("bounds")))
    tap(((x0 + x1) / 2, (y0 + y1) / 2))
    deadline = time.monotonic() + TIMEOUT
    while not viewer.in_front():
        if time.monotonic() > deadline:
            raise AssertionError("the Viewer did not come back after the save dialog")
        time.sleep(0.3)
    status, _ = viewer.wait("the saved comments", lambda s, c: s["unsaved"] == "false")
    # Only the dialog's folder title: on a phone the rest are the owner's own files.
    found_by = button.get("resource-id") if button.get("resource-id") == SAVE_BUTTON_ID else "label"
    viewer.check("comments saved through Android's save dialog", True, f"{next(filter(None, names), '')}, Save by {found_by}")
    local = viewer.out / "android.ketchup-comments"
    local.write_bytes(adb("exec-out", "cat", SAVED, binary=True))
    viewer.require("the saved file reached the PC", local.stat().st_size > 0, str(local))
    return local


def returned_problems(returned):
    """What is wrong with the saved file: one comment by Jana on this export,
    the board selected, one arrow whose tip is on it and the customer's own
    camera, not the scene's."""
    data = MODEL.read_bytes()
    _, _, manifest_bytes, _, _ = HEADER.unpack_from(data)
    manifest = json.loads(data[HEADER.size:HEADER.size + manifest_bytes])
    comments = json.loads(returned.read_bytes())
    problems = []
    if comments.get("export") != export_of(MODEL):
        problems.append(f"export is {comments.get('export')!r}, not the model's")
    written = comments.get("comments", [])
    if len(written) != 1:
        return problems + [f"{len(written)} comments, expected 1"]
    comment = written[0]
    if comment.get("text") != COMMENT or comment.get("author") != AUTHOR:
        problems.append(f"comment is {comment.get('text')!r} by {comment.get('author')!r}")
    board = next(o["path"] for o in manifest["occurrences"] if o["name"] == "board")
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


def returned(viewer, path):
    problems = returned_problems(path)
    viewer.check("the saved file holds the comment, the board, the arrow on it and the customer's view",
                 not problems, "; ".join(problems))


def main():
    out = Path(sys.argv[1] if len(sys.argv) > 1 else ROOT / "target/android-steps")
    out.mkdir(parents=True, exist_ok=True)
    viewer = Viewer(out)
    try:
        start(viewer)
        dimensions(viewer)
        scenes(viewer)
        notes(viewer)
        comment(viewer)
        returned(viewer, save(viewer))
    except AssertionError as error:
        viewer.check(f"stopped: {error}", False)
    print("ALL PASSED" if viewer.failed == 0 else f"{viewer.failed} FAILED")
    return 1 if viewer.failed else 0


if __name__ == "__main__":
    sys.exit(main())
