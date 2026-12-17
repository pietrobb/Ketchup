"""Speed of the built web Viewer (scripts/windows/build-web-viewer.ps1) in
headless Chrome, on WebGPU and on the WebGL2 fallback (V9v).

For each package and GPU path it starts a new Chrome per run, opens the package
through a shared link at 1600x900 and measures, inside the page:

- ready: from the start of the page load to the Viewer's `ready` status, so
  the page, the WebAssembly, the package download, reading it and the GPU
  upload;
- first image: to the first animation frame after `ready`, when the frame that
  drew the model has been handed to the GPU;
- orbit: the intervals of 300 animation frames while the view is dragged 4 px
  per frame. Chrome runs without vsync and frame-rate limit, so an interval is
  what a frame costs, not a display refresh. Every step must be drawn by a
  frame of the Viewer, whose own run time is the frame work: its update and the
  drawing it hands to the GPU;
- click: how long a click in the 3D view takes, picking included; Chrome runs
  the Viewer's update inside the release event. Nine clicks on a 3x3 grid over
  the view, hits and misses alike.

Prints every run and, per package and GPU path, the median of the runs as a
Markdown table row. WebGL2 is measured as a browser without WebGPU, a page
without `navigator.gpu`. Exit code 1 when a run does not reach `ready` on the
expected GPU path or does not draw every drag step.

usage: python benchmark.py <site-folder> <package.ketchup-view>... [--runs N]
"""

import os
import shutil
import statistics
import sys
import tempfile

from browser_smoke import TIMEOUT_MS, panel_left, serve, status
from playwright.sync_api import sync_playwright

SIZE = {"width": 1600, "height": 900}
ORBIT_FRAMES = 300
ORBIT_PX_PER_FRAME = 4
# Longer than egui's double-click time, so two clicks never fit the view.
CLICK_GAP_MS = 400
UNLIMITED = ["--disable-gpu-vsync", "--disable-frame-rate-limit"]
# Chrome has WebGPU by default; a browser without it is a page without
# navigator.gpu, where the Viewer falls back to WebGL2.
NO_WEBGPU = "Object.defineProperty(Navigator.prototype, 'gpu', {get: () => undefined});"
PATHS = {
    "WebGPU": ("", "browserwebgpu"),
    "WebGL2": (NO_WEBGPU, "gl"),
}

# Times the status changes, from the start of the page load, and how long each
# of the Viewer's animation frames runs (its update and the drawing it hands
# to the GPU); the benchmark's own frame callbacks are marked and left out.
STATUS_CLOCK = """
window.__viewerFrames = [];
const requestFrame = window.requestAnimationFrame.bind(window);
window.requestAnimationFrame = (callback) => requestFrame((time) => {
  const started = performance.now();
  callback(time);
  if (!callback.benchmark) window.__viewerFrames.push(performance.now() - started);
});
window.__ready = null; window.__firstImage = null;
new MutationObserver((changes) => {
  for (const change of changes) {
    const value = change.target.dataset.ketchupViewer || '';
    if (window.__ready === null && value.startsWith('ready')) {
      window.__ready = performance.now();
      requestAnimationFrame(() => { window.__firstImage = performance.now(); });
    }
  }
}).observe(document, {attributes: true, subtree: true, attributeFilter: ['data-ketchup-viewer']});
"""

ORBIT = """
([x, y, frames, step]) => new Promise((done) => {
  const canvas = document.getElementById('ketchup-viewer');
  const at = (type, dx, buttons) => ({clientX: x + dx, clientY: y, button: 0, buttons,
    bubbles: true, pointerId: 1, pointerType: 'mouse', isPrimary: true});
  canvas.dispatchEvent(new PointerEvent('pointerdown', at('pointerdown', 0, 1)));
  const times = [];
  const frame = (now) => {
    times.push(now);
    if (times.length > frames) {
      canvas.dispatchEvent(new PointerEvent('pointerup', at('pointerup', times.length * step, 0)));
      done(times.slice(1).map((t, i) => t - times[i]));
      return;
    }
    canvas.dispatchEvent(new MouseEvent('mousemove', at('mousemove', times.length * step, 1)));
    requestAnimationFrame(frame);
  };
  frame.benchmark = true;
  window.__viewerFrames = [];
  requestAnimationFrame(frame);
})
"""

CLICK = """
([x, y]) => {
  const canvas = document.getElementById('ketchup-viewer');
  const at = (buttons) => ({clientX: x, clientY: y, button: 0, buttons, bubbles: true,
    pointerId: 1, pointerType: 'mouse', isPrimary: true});
  canvas.dispatchEvent(new MouseEvent('mousemove', at(0)));
  canvas.dispatchEvent(new PointerEvent('pointerdown', at(1)));
  const started = performance.now();
  canvas.dispatchEvent(new PointerEvent('pointerup', at(0)));
  return performance.now() - started;
}
"""

GPU_NAME = """
async (path) => {
  if (path === 'WebGPU') {
    const adapter = await navigator.gpu?.requestAdapter();
    const info = adapter?.info || {};
    return [info.vendor, info.architecture, info.description].filter(Boolean).join(' ');
  }
  const gl = document.createElement('canvas').getContext('webgl2');
  const debug = gl?.getExtension('WEBGL_debug_renderer_info');
  return debug ? gl.getParameter(debug.UNMASKED_RENDERER_WEBGL) : 'unknown';
}
"""


def percentile(values, share):
    ordered = sorted(values)
    return ordered[min(len(ordered) - 1, int(share * len(ordered)))]


def cells(m):
    """The measurements of a run or of the median as Markdown table cells."""
    return (
        f"{m['ready']:.0f} ms | {m['first_image']:.0f} ms | "
        f"{1000 / m['frame_median']:.0f} fps ({m['frame_median']:.2f} ms) | "
        f"{m['frame_p95']:.2f} ms | {m['frame_worst']:.1f} ms | {m['work_median']:.2f} ms | "
        f"{m['click_median']:.1f} ms | {m['click_worst']:.1f} ms"
    )


def run(playwright, base, package, path):
    """One measurement in a new Chrome; None when the Viewer is not ready on `path`."""
    script, backend = PATHS[path]
    browser = playwright.chromium.launch(channel="chrome", args=UNLIMITED)
    try:
        page = browser.new_page(viewport=SIZE, locale="en-US")
        page.add_init_script(STATUS_CLOCK + script)
        page.goto(f"{base}/index.html?model={package}")
        opened = status(page, "ready")
        if not opened.endswith(f"backend={backend}"):
            print(f"  not on {path}: {opened}")
            return None
        page.wait_for_function("window.__firstImage !== null", timeout=TIMEOUT_MS)
        ready, first_image = page.evaluate("[window.__ready, window.__firstImage]")
        right = panel_left(page) - 30
        middle = (right // 2, SIZE["height"] // 2)
        frames = page.evaluate(ORBIT, [*middle, ORBIT_FRAMES, ORBIT_PX_PER_FRAME])
        work = page.evaluate("window.__viewerFrames")
        # Every drag step must have been drawn, or the intervals time nothing.
        if len(work) < ORBIT_FRAMES:
            print(f"  only {len(work)} Viewer frames for {ORBIT_FRAMES} drag steps")
            return None
        clicks = []
        for fx in (0.3, 0.5, 0.7):
            for fy in (0.3, 0.5, 0.7):
                page.wait_for_timeout(CLICK_GAP_MS)
                clicks.append(page.evaluate(CLICK, [int(right * fx), int(SIZE["height"] * fy)]))
        return {
            "gpu": page.evaluate(GPU_NAME, path),
            "components": opened.split("components=")[1].split()[0],
            "ready": ready,
            "first_image": first_image,
            "frame_median": statistics.median(frames),
            "frame_p95": percentile(frames, 0.95),
            "frame_worst": max(frames),
            "work_median": statistics.median(work),
            "click_median": statistics.median(clicks),
            "click_worst": max(clicks),
        }
    finally:
        browser.close()


def main():
    arguments = sys.argv[1:]
    runs = 5
    if "--runs" in arguments:
        at = arguments.index("--runs")
        runs = int(arguments[at + 1])
        del arguments[at : at + 2]
    site, packages = arguments[0], arguments[1:]
    failed = False
    with tempfile.TemporaryDirectory() as folder:
        served = os.path.join(folder, "site")
        shutil.copytree(site, served)
        names = []
        for package in packages:
            names.append(os.path.basename(package))
            shutil.copy(package, os.path.join(served, names[-1]))
        server, base = serve(served)
        rows = []
        with sync_playwright() as playwright:
            probe = playwright.chromium.launch(channel="chrome")
            print(f"Chrome {probe.version}")
            probe.close()
            for name in names:
                for path in PATHS:
                    results = []
                    for number in range(1, runs + 1):
                        result = run(playwright, base, name, path)
                        if result is None:
                            failed = True
                            break
                        results.append(result)
                        print(f"{name} {path} run {number}: {cells(result)}")
                    if len(results) < runs:
                        continue
                    median = {
                        key: statistics.median(r[key] for r in results)
                        for key in results[0]
                        if key not in ("gpu", "components")
                    }
                    rows.append(f"| {name} | {results[0]['components']} | {path} | {cells(median)} |")
                    print(f"{name} {path} GPU: {results[0]['gpu']}")
        server.shutdown()
    print(f"\nMedian of {runs} runs:")
    print(
        "| Package | Components | GPU path | Ready | First image | Orbit | Orbit p95 | "
        "Worst frame | Viewer frame work | Click median | Slowest click |"
    )
    print("|---|---|---|---|---|---|---|---|---|---|---|")
    for row in rows:
        print(row)
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
