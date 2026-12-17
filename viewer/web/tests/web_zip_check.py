"""Check of the release's web Viewer zip as a manufacturer gets it.

Unzips Ketchup-Viewer-<version>-Web.zip (scripts/windows/build-web-viewer-zip.ps1),
checks it holds the static site, the sample package, the notices and the README,
serves it on 127.0.0.1 and in headless Chromium (no window) checks that the shared
link opens the sample, that embed-test.html opens it in an iframe, and that a
cut-short copy of the sample is refused. Prints one line per check; exit code 1
on any failure.

usage: python web_zip_check.py <Ketchup-Viewer-<version>-Web.zip>
"""

import os
import re
import shutil
import sys
import tempfile
import zipfile

from playwright.sync_api import sync_playwright

from browser_smoke import TIMEOUT_MS, serve

FILES = {
    "index.html",
    "main.js",
    "viewer.css",
    "embed-test.html",
    "ketchup_viewer_web.js",
    "ketchup_viewer_web_bg.wasm",
    "THIRD_PARTY_NOTICES.txt",
    "model.ketchup-view",
    "README.txt",
}


def settled(frame):
    """Wait until the Viewer has opened the link or refused it; return its status."""
    frame.wait_for_function(
        "() => /^(ready|error) /.test(document.getElementById('ketchup-viewer')?.dataset.ketchupViewer || '')",
        timeout=TIMEOUT_MS,
    )
    return frame.eval_on_selector("#ketchup-viewer", "c => c.dataset.ketchupViewer")


def main():
    archive = sys.argv[1]
    results = []

    def check(label, ok, detail=""):
        results.append(bool(ok))
        print(f"{'PASS' if ok else 'FAIL'} {label} {detail}".rstrip())

    version = re.fullmatch(r"Ketchup-Viewer-(.+)-Web\.zip", os.path.basename(archive))
    check("the zip is named Ketchup-Viewer-<version>-Web.zip", version, os.path.basename(archive))
    with zipfile.ZipFile(archive) as zipped:
        names = set(zipped.namelist())
        check("the zip holds the site, the sample, the notices and the README", names == FILES, sorted(names ^ FILES))
        site = tempfile.mkdtemp(prefix="ketchup-web-zip-")
        zipped.extractall(site)
    readme = open(os.path.join(site, "README.txt"), encoding="utf-8").read() if "README.txt" in names else ""
    check(
        "the README names the version and tells how to host, link and embed",
        version and f"Ketchup Viewer {version.group(1)}" in readme
        and "?model=" in readme and "<iframe" in readme and "HTTPS" in readme,
    )
    sample = os.path.join(site, "model.ketchup-view")
    with open(sample, "rb") as file:
        whole = file.read()
    with open(os.path.join(site, "damaged.ketchup-view"), "wb") as file:
        file.write(whole[: len(whole) // 2])

    server, base = serve(site)
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(headless=True)
        page = browser.new_page(viewport={"width": 1100, "height": 760})
        errors = []
        page.on("pageerror", lambda error: errors.append(str(error)))
        try:
            page.goto(f"{base}/index.html?model=model.ketchup-view")
            opened = settled(page)
            check("the shared link opens the sample", re.match(r"ready components=[1-9]", opened), opened)
            page.goto(f"{base}/embed-test.html")
            inner = settled(page.wait_for_selector("#ketchup-viewer-embed").content_frame())
            check("embed-test.html opens the sample in an iframe", inner.startswith("ready ") and inner == opened, inner)
            page.goto(f"{base}/index.html?model=damaged.ketchup-view")
            refused = settled(page)
            check("a cut-short package is refused", refused == "error viewer.package.invalid", refused)
        except Exception as error:  # report it as a failed check
            check("the browser checks ran", False, f"{type(error).__name__}: {error}".splitlines()[0])
        check("no script errors", not errors, "; ".join(errors))
        browser.close()
    server.shutdown()
    shutil.rmtree(site, ignore_errors=True)
    sys.exit(0 if all(results) else 1)


if __name__ == "__main__":
    main()
