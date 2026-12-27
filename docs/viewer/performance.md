# Kečup Viewer performance

Measured numbers for the three reference packages and the proposed budget.
The budget is a proposal until the owner accepts it; no speed-up work starts
before that.

## Reference packages

| Package | Size | Components | What it stands for |
|---|---|---|---|
| HPL kitchen (`viewer/samples/kitchen.ketchup-view`) | 0.4 MB | 24 | a typical single-room order |
| Nested furniture set (`examples/wardrobe-chair-table.ketchup`) | 1.0 MB | 82 | nested assemblies with joinery |
| Instanced house (`examples/house-project.ketchup`) | 5.4 MB | 1854 | a large instanced model |

The kitchen package is committed. The other two are exported the way
File > Viewer > Export package does it, by
[viewer_reference_packages.rs](../../crates/ketchup-app/tests/viewer_reference_packages.rs),
which the nightly build runs so both stay exportable:

```
cargo build --release --locked -p ketchup-scheduler --bin ketchup-program-worker
set KETCHUP_TEST_REPORT_DIR=C:\some\dir
cargo test -p ketchup-app --release --test integration export_viewer_reference_packages -- --ignored --nocapture
```

## How it is measured

`ketchup-viewer --benchmark <package>` reads the package, uploads it to the
GPU, orbits it for a first frame and 300 more at 1600×900, picks components
and switches scenes. Frames are drawn offscreen: without present, vsync,
compositor or the user interface, so a window draws fewer frames per second
than the orbit rate below. [benchmark-viewer.ps1](../../scripts/windows/benchmark-viewer.ps1)
runs it on Windows and adds the peak working set.
[benchmark-android-viewer.ps1](../../scripts/windows/benchmark-android-viewer.ps1)
runs the installed Android Viewer on the connected device or emulator; the
Viewer adds its peak resident memory (`VmHWM`).

- **open**: reading the package and building the model, before the GPU.
- **GPU upload**: building the GPU buffers of all components.
- **first frame**: the first orbit frame, which also builds the pipeline
  and compiles the shaders; reported on its own.
- **orbit**: offscreen frames per second from the median frame time of the
  300 frames after the first; worst is the slowest of them.
- **pick**: median time to find the component under the pointer, over the
  positions of a 9 × 9 grid that hit a component; a miss returns at once
  and is not counted. The CPU is kept busy for 300 ms right before the
  picks, on every platform, because the orbit before them mostly waits for
  the GPU and an idle core picks slower until it clocks up again (on the
  Mac Mini M4 up to 8×). Reports with a `pick warm-up` line were measured
  this way; picks from reports without it are not comparable with them.
- **scene switch**: slowest switch between saved scenes.
- **peak memory**: on Windows the peak working set, which includes the
  graphics driver's allocations; on Android the resident memory of the app
  process. The two are not directly comparable.

## Measured on 2026-10-31

Viewer 0.3.0, release build. PC: CENTAURY, AMD Ryzen 9 5900X, 64 GB RAM,
AMD Radeon RX 6800 XT. Other Kečup instances were running during the
measurement, so worst frames and Windows orbit rates vary between runs.
These runs predate the measurement above: their worst frame includes the
first frame, and their pick median includes positions that hit nothing, so
the worst frames may be too high and the picks too fast. They are to be
measured again.

### Windows 10, Direct3D 12

| Package | open | GPU upload | orbit | worst frame | pick | scene switch | peak memory |
|---|---|---|---|---|---|---|---|
| Kitchen | 1.9 ms | 54.6 ms | 2578 fps | 9.6 ms | 0.001 ms | 0.4 ms | 213 MB |
| Furniture set | 4.8 ms | 48.1 ms | 1784 fps | 42.6 ms | 0.003 ms | 0.9 ms | 215 MB |
| House | 34–57 ms | 283–348 ms | 118–190 fps | 88–108 ms | 0.042 ms | 5–18 ms | 840 MB |

The house row is the range of three runs.

### Android emulator, OpenGL ES

Emulator `Ketchup_Viewer_Bench` (sdk_gphone64_x86_64, Android 16, host GPU
through the emulator's OpenGL ES translator) on the same PC. An emulator is
not a phone; numbers from a real arm64 phone are still missing.

| Package | open | GPU upload | orbit | worst frame | pick | scene switch | peak memory |
|---|---|---|---|---|---|---|---|
| Kitchen | 3.4 ms | 119.7 ms | 706 fps | 63.9 ms | 0.010 ms | 1.4 ms | 135 MB |
| Furniture set | 10.2 ms | 190.0 ms | 537 fps | 36.3 ms | 0.016 ms | 2.6 ms | 138 MB |
| House | 70.7 ms | 4782.5 ms | 60 fps | 500.3 ms | 0.043 ms | 21.7 ms | 172 MB |

## V9 on Windows, measured on 2026-12-16

HPL kitchen only. Release build of commit `1b221bdd` (Viewer 0.6.5-dev),
`scripts\windows\benchmark-viewer.ps1 viewer\samples\kitchen.ketchup-view`,
five runs, each in a new process, offscreen, without a window. PC: CENTAURY,
AMD Ryzen 9 5900X, 64 GB RAM, AMD Radeon RX 6800 XT (driver
32.0.21045.29003), Windows 10 Pro 19045, Direct3D 12. Other Kečup instances
were running.

| Measure | Median of 5 | Range | What it is |
|---|---|---|---|
| package size | 616 784 B (0.6 MB) | | `viewer/samples/kitchen.ketchup-view`, 20 components, 1 scene |
| cold open | 2.0 ms | 1.7–2.3 ms | reading and checking the package in a new process |
| until the first image | 40.9 ms | 36.2–75.0 ms | cold open + GPU upload + first frame |
| peak memory | 213 MB | 213–230 MB | peak working set, the graphics driver's allocations included |

The slowest first image and the highest peak are both from the first run
after the build. "Cold" means a new process each run; the package file stays
in the system's file cache, and starting the process and the graphics device
before the open is not counted. Orbit, pick and scene switch from the same
runs: 2567–3069 fps, 0.130–0.133 ms, 0.3–0.4 ms.

## V9 on macOS, measured on 2026-12-16

HPL kitchen only. Release build of commit `d1789f25` (Viewer 0.6.5-dev,
`cargo build --release --locked -p ketchup-viewer`), the same package as on
Windows, five runs of `ketchup-viewer --benchmark`, each in a new process,
offscreen at 1600×900, without a window. Mac mini Mac16,10, Apple M4, 24 GB
RAM, macOS 26.6.2 (25G83), Metal 4. The Viewer named its device "Apple M4
(Metal)" on every run.

| Measure | Median of 5 | Range | What it is |
|---|---|---|---|
| package size | 616 784 B (0.6 MB) | | `viewer/samples/kitchen.ketchup-view`, 20 components, 1 scene |
| cold open | 2.9 ms | 2.6–3.0 ms | reading and checking the package in a new process |
| until the first image | 13.9 ms | 12.3–56.9 ms | cold open + GPU upload + first frame |
| peak memory | 121.3 MB | 121.3–121.7 MB | peak physical footprint, Metal allocations included |
| orbit | 562.9 fps | 562.3–614.8 fps | 300 frames after the first; median frame 1.63–1.78 ms, worst 1.98–3.20 ms |
| pick a part | 0.261 ms | 0.152–0.263 ms | median over 81 positions, 12 of them hit a part |
| scene switch | 1.8 ms | 1.8–3.4 ms | the slowest switch of a run |

The 56.9 ms first image is the first run of the new binary: its GPU upload
took 49.1 ms against 2.4–2.5 ms afterwards, most likely while Metal filled its
shader cache. The same run had the fastest orbit and pick; runs 2–5 agree with
each other within 1 %. Peak resident set was 26.0–26.3 MB; the footprint above
also counts memory the GPU driver holds for the process.

## V9 on Windows, all three references, measured on 2026-12-16

Release build of commit `4cf010df` (its code is that of `e6228be2`, Viewer
0.6.5-dev), `scripts\windows\benchmark-viewer.ps1 <package>`, five runs per
package, each in a new process, offscreen at 1600×900, without a window. Same
PC as above (CENTAURY, Ryzen 9 5900X, Radeon RX 6800 XT, Direct3D 12); other
Kečup instances were running. The furniture set and the house were exported
by the `viewer_reference_packages` test from `examples/wardrobe-chair-table`
and `examples/house-project`.

Median of 5, range in brackets:

| Measure | HPL kitchen | Furniture set | House |
|---|---|---|---|
| package | 616 784 B, 20 components | 1 043 021 B, 82 components | 5 376 440 B, 1854 components |
| cold open | 2.4 ms (1.6–3.2) | 3.8 ms (3.3–4.6) | 51.5 ms (42.8–58.5) |
| until the first image | 51.2 ms (42.3–54.7) | 52.7 ms (50.4–60.8) | 554.5 ms (505.4–586.3) |
| orbit | 2554 fps (2509–3017) | 1912 fps (1782–1952) | 85.5 fps (76.5–97.9) |
| orbit frame, p95 | 0.48 ms (0.42–0.63) | 0.72 ms (0.67–0.83) | 15.5 ms (13.3–17.1) |
| orbit frame, worst | 1.22–3.13 ms | 1.24–1.73 ms | 15.4–23.6 ms |
| pick a part, median | 0.136 ms (0.134–0.138) | 0.002 ms (0.002–0.003) | 0.040 ms (0.030–0.051) |
| pick a part, p95 | 0.148 ms (0.147–0.154) | 0.003 ms (0.003–0.005) | 0.061 ms (0.043–0.067) |
| positions that hit a part | 12 of 81 | 49 of 81 | 81 of 81 |
| scene switch | 0.4 ms | 0.5 ms (0.5–0.6) | 11.3 ms (9.5–11.9) |
| peak memory | 213 MB | 215 MB | 840 MB |

Orbit is 300 frames after the first while the camera turns; its p95 and worst
are frame times. A pick is timed only when it hits a part. Every package has
one saved scene, so the scene switch is the switch to that scene, including
drawing its first frame. The house meets the proposed budget on this PC: open
under 150 ms, first image under 1 s, orbit above 60 fps and its worst frame
far under 150 ms.

### The kitchen sample after #453

#453 exported the kitchen sample again: 419 121 B, 24 components, 1 scene
(before 616 784 B, 20 components). Measured again the same way with a
release build of `cd93175a`, five runs, same PC; median of 5, range in
brackets:

| Measure | HPL kitchen (419 121 B) |
|---|---|
| cold open | 1.8 ms (1.5–10.1) |
| until the first image | 41.6 ms (39.2–55.8) |
| orbit | 2571 fps (2536–2611) |
| orbit frame, p95 | 0.47 ms (0.45–0.52) |
| orbit frame, worst | 1.17–1.47 ms |
| pick a part, median | 0.049 ms (0.049–0.058) |
| pick a part, p95 | 0.125 ms (0.122–0.130) |
| positions that hit a part | 6 of 81 |
| scene switch | 0.4 ms (0.4–0.6) |
| peak memory | 213 MB (212–214) |

The 10.1 ms open and the 55.8 ms first image are the first run after the
build. The older kitchen numbers above are of the 616 784 B package.

## V9 on macOS, furniture set and house, measured on 2026-12-16

Same build, machine and method as the macOS kitchen above (commit `d1789f25`,
Mac mini, Apple M4, Metal 4), five runs per package, each in a new process,
offscreen at 1600×900. The packages are byte for byte the size of the Windows
ones. The Viewer named its device "Apple M4 (Metal)" on all ten runs.

Median of 5, range in brackets:

| Measure | Furniture set | House |
|---|---|---|
| package | 1 043 021 B, 82 components | 5 376 440 B, 1854 components |
| cold open | 5.2 ms (4.8–6.1) | 19.1 ms (19.0–31.0) |
| until the first image | 18.8 ms (16.9–19.1) | 82.9 ms (81.2–97.1) |
| orbit | 491.7 fps (490.1–492.6) | 151.0 fps (149.0–151.9) |
| orbit frame, worst | 2.49–3.74 ms | 8.22–8.53 ms |
| pick a part, median | 0.004 ms | 0.009 ms (0.009–0.010) |
| positions that hit a part | 49 of 81 | 81 of 81 |
| scene switch, worst | 2.1 ms (2.0–2.1) | 6.7 ms (6.6–6.8) |
| peak memory | 124.3 MB (124.2–124.4) | 184.0 MB (183.6–184.5) |

The first run of each package opened slower (file cache). The house's GPU
upload took 42.7–46.4 ms on every run, not only the first, so it is real cost
and not the shader cache. Peak memory is the physical footprint as on the
kitchen; peak resident set was 28.5–28.7 MB and 81.4–82.3 MB.

`d1789f25` does not print the orbit and pick p95 or the median scene switch yet;
they come with the benchmark change of PR #460. They are measured below.

## V9 on macOS, furniture set and house after #460 and #463, measured on 2026-12-17

Release build of commit `1f219d46` (Viewer 0.6.5-dev), so with the p95 of #460
and the batched GPU upload of #463. Same Mac mini (Mac16,10, Apple M4 with a
10-core GPU, 24 GB RAM, macOS 26.6.2 (25G83)) and the same two packages, byte
for byte. `/usr/bin/time -l target/release/ketchup-viewer --benchmark <package>`,
five runs per package, each in a new process, offscreen at 1600×900, without a
window. The Viewer named its device "Apple M4 (Metal)" on all ten runs.

Median of 5, range in brackets:

| Measure | Furniture set | House |
|---|---|---|
| package | 1 043 021 B, 82 components | 5 376 440 B, 1854 components |
| cold open | 5.3 ms (3.0–5.4) | 31.6 ms (31.0–32.5) |
| GPU upload | 2.1 ms (2.0–48.9) | 7.6 ms (7.3–7.7) |
| until the first image | 16.0 ms (15.7–57.2) | 45.9 ms (44.9–46.9) |
| orbit | 534.9 fps (524.1–594.3) | 156.1 fps (151.1–162.8) |
| orbit frame, p95 | 1.96 ms (1.93–1.96) | 8.15 ms (8.14–8.21) |
| orbit frame, worst | 2.01–2.19 ms | 9.46–9.66 ms |
| pick a part, median | 0.004 ms (0.002–0.004) | 0.048 ms (0.045–0.079) |
| pick a part, p95 | 0.006 ms (0.004–0.008) | 0.063 ms (0.059–0.107) |
| positions that hit a part | 49 of 81 | 81 of 81 |
| scene switch | 1.9 ms (1.9–2.0) | 6.0 ms (5.9–7.2) |
| peak memory | 124.1 MB (124.0–124.3) | 154.8 MB (154.6–154.8) |

Only the first furniture-set run uploaded slowly (48.9 ms, the first start of
Metal after the build); the other nine uploads took 2.0–7.7 ms. With the batched
upload, the house's GPU upload fell from 42.7–46.4 ms to 7.3–7.7 ms and its
first image from 82.9 to 45.9 ms, and its peak memory from 184.0 to 154.8 MB; its
cold open, measured the same way, is 31.6 ms instead of 19.1 ms. Peak memory is
the physical footprint; peak resident set was 28.5–28.7 MB and 56.4–56.7 MB.

The house's slower open (19.1 → 31.6 ms) and pick median (0.009 → 0.048 ms)
against the `d1789f25` run do not come from the code: `d1789f25` measured
again on the same Mac opened the house in 31.35 ms, and with the processor
kept busy for 300 ms right before the picks, the house's pick median is
0.009 ms both before and after #463. The slower picks are the processor
waking from idle.

## V9 on the Android emulator, measured on 2026-12-16

An emulator is not a phone. These numbers show how the Android build behaves
on the PC's GPU through the emulator's OpenGL ES translator; numbers from a
real arm64 phone are still missing.

Release benchmark APK (x86_64) of commit `d5155247` (the code of PR #460,
Viewer 0.6.5-dev), built with `scripts\windows\build-android-viewer.ps1
-Release -Benchmark -Abi x86_64`, measured with
`scripts\windows\benchmark-android-viewer.ps1 <packages>`: five runs of the
same three packages as on Windows and macOS, each package in a new Viewer
process, offscreen at 1600×900. Emulator `Ketchup_Viewer_Bench`
(sdk_gphone64_x86_64, Android 16, `-no-window -gpu host`); the Viewer named
its device "Android Emulator OpenGL ES Translator (AMD Radeon RX 6800 XT)
(Gl)". Host: CENTAURY, AMD Ryzen 9 5900X, 64 GB RAM, Windows 10 Pro 19045;
other Kečup instances were running.

Median of 5, range in brackets:

| Measure | HPL kitchen | Furniture set | House |
|---|---|---|---|
| package | 616 784 B, 20 components | 1 043 021 B, 82 components | 5 376 440 B, 1854 components |
| cold open | 10.1 ms (6.7–25.7) | 11.3 ms (11.2–12.8) | 103.9 ms (83.9–236.2) |
| GPU upload | 136.6 ms (90.9–325.7) | 289.9 ms (280.1–575.5) | 6624.4 ms (4564.9–8163.3) |
| until the first image | 175.4 ms (124.8–373.2) | 352.1 ms (346.9–649.0) | 7650.1 ms (5254.2–9725.2) |
| orbit | 424.0 fps (347.6–517.3) | 425.2 fps (272.7–472.3) | 34.4 fps (20.4–44.8) |
| orbit frame, p95 | 8.85 ms (8.27–12.09) | 5.90 ms (4.10–9.04) | 44.50 ms (28.10–98.92) |
| orbit frame, worst | 13.62–36.03 ms | 6.85–26.22 ms | 34.15–165.58 ms |
| pick a part, median | 0.144 ms (0.138–0.156) | 0.012 ms (0.010–0.022) | 0.043 ms (0.040–0.054) |
| pick a part, p95 | 0.552 ms (0.266–1.127) | 0.049 ms (0.013–0.066) | 0.109 ms (0.088–0.134) |
| positions that hit a part | 12 of 81 | 49 of 81 | 81 of 81 |
| scene switch | 2.4 ms (1.2–7.0) | 2.3 ms (2.0–7.3) | 38.8 ms (24.7–47.0) |
| peak memory | 130 MB (129–155) | 132 MB (132–145) | 161 MB (153–163) |

Peak memory is the Viewer process's peak resident set (`VmHWM`). The GPU
upload is most of the house's first image, which takes 5.3–9.7 s here against
83 ms on macOS and 555 ms on Windows (medians above). The house got faster
from run to run (orbit 20.4, 27.8, 34.4, 39.5, 44.8 fps; GPU upload 7.6, 8.2,
6.6, 5.4, 4.6 s) while the kitchen
and the furniture set did not, so the emulator's own warm-up is part of the
spread. Only the house's first run had a worst frame above 150 ms.

## Batched GPU upload on the Android emulator, measured on 2026-12-16

The house's first image went to creating GPU objects: one vertex buffer per
position set, one index buffer per index set, and one uniform buffer and bind
group per drawn part, about 13 000 objects for the house, each a round trip
through the emulator's OpenGL ES translator. PR #463 (`c1ef86b5`) puts all
positions in one vertex buffer, all indices in one index buffer, and every
placement and colour in one uniform buffer read through one bind group with a
dynamic offset.

Release benchmark APKs (x86_64) of main at `4ee5c5d3` (before) and of
`c1ef86b5` (after), same emulator and host as above, offscreen at 1600×900.
The two APKs alternated in one emulator session, so its warm-up favours
neither: six runs each of the house, two each of the furniture set and of the
kitchen (419 121 B, the sample after #453). Median, range in brackets:

| Measure | House before | House after | Furniture set before → after | Kitchen before → after |
|---|---|---|---|---|
| until the first image | 4412 ms (4055–8540) | 138 ms (127–182) | 264 → 40 ms | 104 → 39 ms |
| GPU upload | 3797 ms (3446–7370) | 53 ms (50–67) | 227 → 28 ms | 89 → 32 ms |
| first frame | 584 ms | 17 ms | 32 → 6 ms | 13 → 5 ms |
| orbit | 46 fps (33–50) | 130 fps (127–136) | 584 → 527 fps | 614 → 695 fps |
| peak memory | 169 MB | 162 MB | 136 → 136 MB | 132 → 132 MB |

The house's GPU upload split with temporary timers that are not in the code:

| Phase | before | after |
|---|---|---|
| reading the geometry and checking limits | 27 ms | 16 ms |
| shader and both pipelines | 17 ms | 14 ms |
| vertex and index buffers | 2375 ms | 12 ms |
| placements and colours | 1349 ms | 3 ms |

macOS (furniture set and house, above) and the Windows house were measured
again after this change, and the iPhone simulator for the first time (below);
real Android phones were not.

## The house's worst frame on the Android emulator, traced on 2026-12-16

The house's worst frame of 500 ms (31 Oct table) and 166 ms (first of the
five V9 runs) was investigated with a temporary per-frame timer that is not
in the code: the benchmark printed the time of every orbit frame. Release
benchmark APKs (x86_64), same emulator and host as above, offscreen at
1600×900: `139d01e8` (this benchmark, before #463) and the same commit merged
with main at `72daf6e1` (#463 merged), six house runs each, two each of the
furniture set and the kitchen.

| House | before #463 | after #463 |
|---|---|---|
| frame 0, right after the GPU upload | 587–1622 ms | 20–45 ms |
| frames 1–11 | 19–43 ms | 8–70 ms |
| orbit frame after the first, median | 19.1–32.5 ms | 12.2–18.0 ms |
| orbit frame after the first, worst | 29–149 ms | 43–80 ms |

The slowest frame is frame 0, the first draw after the upload; before #463
it used the thousands of separate buffers for the first time. The 31 Oct
worst frame included frame 0, which alone took 587–1622 ms here, so frame 0
accounts for the 500 ms. The later frames' worst
came in short runs of neighbouring frames at random points of the orbit
(for example frames 55–62 in one run, 237–245 in another), not at the start,
and in the furniture set too (up to 81 ms at 2 ms median) — the emulator's
translator and the host, not the Viewer's work, which is the same every frame.
After #463 every house run's worst frame after the first is within the
150 ms limit.

## The Windows house after the batched upload, measured on 2026-12-17

Release build of commit `4a5c8f37` (main at `62a4fdb1`, #463 merged, plus an
iPhone-only change; Viewer 0.6.5-dev), `scripts\windows\benchmark-viewer.ps1`
on the same house package as on 2026-12-16 (5 376 440 B, 1854 components), five
runs, each in a new process, offscreen at 1600×900. Same PC (CENTAURY, Ryzen 9
5900X, Radeon RX 6800 XT, Direct3D 12); other Kečup instances were running.
"Before" is the 2026-12-16 table above (`4cf010df`, before #463), measured the
same way but in a separate session, not alternated.

Median of 5, range in brackets:

| House | before #463 | after #463 |
|---|---|---|
| cold open | 51.5 ms (42.8–58.5) | 39.0 ms (31.9–43.9) |
| GPU upload | — | 48.0 ms (46.8–57.3) |
| first frame | — | 4.0 ms (3.8–4.9) |
| until the first image | 554.5 ms (505.4–586.3) | 92.2 ms (83.7–106.1) |
| orbit | 85.5 fps (76.5–97.9) | 384.6 fps (382.4–394.3) |
| orbit frame, median | — | 2.60 ms (2.54–2.62) |
| orbit frame, p95 | 15.5 ms (13.3–17.1) | 3.18 ms (3.08–3.29) |
| orbit frame, worst | 15.4–23.6 ms | 3.74–4.87 ms |
| pick a part, median | 0.040 ms (0.030–0.051) | 0.037 ms (0.029–0.038) |
| pick a part, p95 | 0.061 ms (0.043–0.067) | 0.046 ms (0.040–0.051) |
| scene switch | 11.3 ms (9.5–11.9) | 2.5 ms (2.4–2.7) |
| peak memory | 840 MB | 221 MB (221–223) |

"Until the first image" is open + GPU upload + first frame. The first image
is six times faster, the orbit four and a half times, and peak memory is a
quarter: the thousands of separate buffers cost time and memory on Direct3D 12
too, not only in the emulator's translator. All 81 pick positions hit a part
on every run.

## V9 on the iPhone simulator, measured on 2026-12-17

A simulator is not a phone. The Viewer draws through Metal on the Mac's
Apple M4, so these numbers compare packages and commits; numbers from a real
iPhone are still missing. Peak memory is that of the macOS process the
simulator runs the Viewer in.

Release build (aarch64-apple-ios-sim) of commit `4a5c8f37` (main at
`62a4fdb1`, #463 merged), built with `scripts/macos/build-viewer-ios.sh
--benchmark` and measured with `scripts/macos/benchmark-viewer-ios.sh
<packages>`: five runs of the three packages, each package in a new Viewer
process, offscreen at 1600×900, without the Simulator window. Simulator
iPhone 17, iOS 26.2; the Viewer named its device "Apple iOS simulator GPU
(Metal)". Host: Mac mini (Mac16,10), Apple M4, 24 GB RAM, macOS 26.6.2,
Xcode 26.2; nothing else heavy ran during the runs. The kitchen is the
sample after #453.

Median of 5, range in brackets:

| Measure | HPL kitchen | Furniture set | House |
|---|---|---|---|
| package | 419 121 B, 24 components | 1 043 021 B, 82 components | 5 376 440 B, 1854 components |
| cold open | 2.1 ms (2.1–3.1) | 4.3 ms (4.1–4.5) | 28.1 ms (26.9–28.3) |
| GPU upload | 3.9 ms (3.2–4.3) | 4.3 ms (4.2–5.0) | 11.0 ms (10.2–11.5) |
| first frame | 6.7 ms (2.9–8.0) | 4.2 ms (3.0–4.3) | 14.8 ms (12.4–16.3) |
| until the first image | 12.4 ms (10.2–14.5) | 12.5 ms (11.5–13.1) | 53.3 ms (51.0–55.6) |
| orbit | 689 fps (688–692) | 663 fps (660–696) | 106.7 fps (104.9–108.1) |
| orbit frame, median | 1.45 ms | 1.51 ms (1.44–1.52) | 9.37 ms (9.25–9.54) |
| orbit frame, p95 | 3.94 ms (2.74–3.97) | 4.01 ms (2.75–4.04) | 11.22 ms (11.13–11.51) |
| orbit frame, worst | 4.10–5.28 ms | 4.12–5.40 ms | 12.53–13.47 ms |
| pick a part, median | 0.042 ms (0.030–0.048) | 0.002 ms (0.001–0.002) | 0.057 ms (0.055–0.076) |
| pick a part, p95 | 0.095 ms (0.066–0.106) | 0.002 ms (0.001–0.003) | 0.075 ms (0.074–0.102) |
| positions that hit a part | 6 of 81 | 49 of 81 | 81 of 81 |
| scene switch | 1.4 ms (1.4–4.1) | 1.5 ms (1.5–1.6) | 9.4 ms (8.7–10.9) |
| peak memory | 109 MB (103–110) | 103 MB (103–104) | 117 MB (117–118) |

"Until the first image" is open + GPU upload + first frame. Every package
meets the proposed budget below on the simulator. The furniture set's pick
is as quick on Windows and macOS (0.002 and 0.004 ms), so its speed comes
from the package, not from how the iPhone measures.

## V9 in the web Viewer, measured on 2026-12-17

The site built by `scripts\windows\build-web-viewer.ps1` from commit
`1a3ffad2` (Viewer 0.6.5-dev), measured by
[benchmark.py](../../viewer/web/tests/benchmark.py) in headless Chrome
158.0.8127.108 at 1600×900: five runs per package and GPU path, each in a new
Chrome. WebGPU ran on "amd rdna-2"; WebGL2, measured as a browser without
WebGPU, on ANGLE over Direct3D 11 on the same AMD Radeon RX 6800 XT. PC:
CENTAURY, Ryzen 9 5900X, 64 GB RAM, Windows 10; other Kečup instances were
running. The packages are the ones of the Windows V9 table above.

The page measures itself, so unlike `--benchmark` it times what a customer
waits for in a browser:

- **ready**: from the start of the page load to the Viewer's `ready` status:
  the page, the WebAssembly, downloading the package from the same
  computer, reading it and the GPU upload.
- **first image**: to the next animation frame after `ready`, when the frame
  that drew the model has been handed to the GPU.
- **orbit**: 300 animation frames while the view is dragged 4 px per frame,
  Chrome without vsync and frame-rate limit; fps from the median interval,
  p95 and worst of the intervals. Every drag step was drawn by a frame of the
  Viewer.
- **Viewer frame work**: median run time of the Viewer's own frame: its update
  and the drawing it hands to the GPU, without the GPU's work.
- **click**: a click on a 3 × 3 grid over the 3D view, hits and misses alike;
  the browser runs the Viewer's update, picking included, inside the release
  event.

Median of 5, range in brackets:

| Measure | Kitchen, WebGPU | Kitchen, WebGL2 | Furniture set, WebGPU | Furniture set, WebGL2 | House, WebGPU | House, WebGL2 |
|---|---|---|---|---|---|---|
| ready = first image | 482 ms (457–500) | 431 ms (380–449) | 505 ms (486–511) | 482 ms (407–504) | 706 ms (638–726) | 665 ms (624–691) |
| orbit | 1429 fps (0.70 ms) | 1429 fps (1333–1429) | 1429 fps (0.70 ms) | 1250 fps (0.80 ms) | 435 fps (435–455) | 200 fps (196–204) |
| orbit frame, p95 | 1.10 ms (0.90–1.30) | 1.00 ms (1.00–1.10) | 1.20 ms (1.00–1.30) | 1.10 ms (1.10–1.30) | 4.70 ms (4.70–4.90) | 7.00 ms (6.50–7.90) |
| orbit frame, worst | 1.3–1.7 ms | 1.4–1.8 ms | 1.5–2.3 ms | 1.9–2.8 ms | 5.9–9.2 ms | 9.5–12.1 ms |
| Viewer frame work | 0.40 ms | 0.50 ms | 0.40 ms | 0.60 ms | 1.95 ms (1.90–2.10) | 4.70 ms (4.60–4.80) |
| click, median | 0.3 ms (0.3–0.4) | 0.4 ms | 0.4 ms (0.3–0.4) | 0.5 ms (0.4–0.5) | 1.8 ms (1.7–1.8) | 2.7 ms (2.6–2.7) |
| click, slowest | 1.0–1.3 ms | 0.9–1.0 ms | 1.3–1.8 ms | 1.3–1.6 ms | 2.6–2.8 ms | 3.5–4.8 ms |

The first image followed `ready` within 1–7 ms in every run. Chrome reports
time in steps of 0.1 ms, and its frame loop does not go below about 0.7 ms,
so the kitchen's and the furniture set's orbit say only that they are far
above 60 fps. All three packages meet the proposed budget in the browser on
this PC on both GPU paths: first image under 1 s, orbit above 60 fps, worst
frame far under 100 ms, a click with its pick under 5 ms. On WebGL2 the
house's frame costs the Viewer 2.4 times its WebGPU work; it still draws
200 frames a second. A phone's browser has not been measured.

## V9 on a real Android phone, measured on 2026-12-17

Release benchmark APK (arm64-v8a) of commit `03473ec0` (main after #485,
Viewer 0.6.5-dev), built with `scripts\windows\build-android-viewer.ps1
-Abi arm64-v8a -Release -Benchmark` and measured with
`scripts\windows\benchmark-android-viewer.ps1 <packages>`: five runs of the
three packages, each package in a new Viewer process, offscreen at 1600×900.
Phone: Sony Xperia 1 V (XQ-DQ54), Snapdragon 8 Gen 2, Android 15, connected
over USB; the Viewer named its device "Adreno (TM) 740 (Vulkan)". The
packages are the ones of the iPhone simulator table above.

Median of 5, range in brackets:

| Measure | HPL kitchen | Furniture set | House |
|---|---|---|---|
| package | 419 121 B, 24 components | 1 043 021 B, 82 components | 5 376 440 B, 1854 components |
| cold open | 2.5 ms (2.4–2.5) | 6.1 ms (6.0–6.3) | 54.6 ms (52.9–57.9) |
| GPU upload | 16.0 ms (15.6–17.8) | 18.1 ms (17.0–18.5) | 25.8 ms (24.8–27.9) |
| first frame | 3.3 ms (2.4–4.8) | 4.0 ms (3.5–4.9) | 29.9 ms (27.5–39.4) |
| until the first image | 22.7 ms (21.1–23.3) | 28.6 ms (26.8–29.0) | 113.5 ms (109.0–117.5) |
| orbit | 429 fps (421–604) | 333 fps (324–503) | 28.7 fps (24.2–31.7) |
| orbit frame, median | 2.33 ms (1.66–2.38) | 3.00 ms (1.99–3.09) | 34.79 ms (31.52–41.26) |
| orbit frame, p95 | 5.40 ms (3.22–5.73) | 6.41 ms (3.78–6.50) | 51.24 ms (50.69–51.49) |
| orbit frame, worst | 4.96–9.48 ms | 5.95–8.93 ms | 54.20–61.70 ms |
| pick a part, median | 0.091 ms (0.088–0.092) | 0.018 ms (0.004–0.018) | 0.424 ms (0.268–0.445) |
| pick a part, p95 | 0.217 ms (0.214–0.219) | 0.024 ms (0.006–0.031) | 0.998 ms (0.347–1.087) |
| positions that hit a part | 6 of 81 | 49 of 81 | 81 of 81 |
| scene switch | 2.4 ms (1.8–2.5) | 3.9 ms (2.1–5.2) | 30.4 ms (28.6–32.9) |
| peak memory | 141 MB (139–141) | 145 MB (143–145) | 180 MB (179–180) |

The kitchen and the furniture set meet the proposed budget below on the
phone. The house misses one limit: it orbits at 28.7 fps against the 60 fps
the budget asks for, with every frame of the orbit at 31–62 ms; its first
image (114 ms), worst frame (62 ms), pick, scene switch and memory are within
the budget. The same house orbits at 130 fps on the emulator and 107 fps on
the iPhone simulator, so the phone's GPU drawing all 1854 parts each frame is
what limits it.

## Proposed budget

Limits for the release build on a mid-range PC and on a phone. "House" means
a package of the house's class: up to 6 MB and 2000 components.

| Measure | Kitchen and furniture set | House | Today |
|---|---|---|---|
| open | ≤ 50 ms | ≤ 150 ms | met everywhere by the median; one house run on the Android emulator took 236 ms |
| open + GPU upload, until the first image | ≤ 500 ms | ≤ 1 s | met on Windows, macOS, the iPhone simulator and in the web Viewer (Chrome, WebGPU and WebGL2); on the Android emulator met since the batched upload (house 138 ms, was 7.7 s) |
| orbit at 1600×900, median | ≥ 60 fps | ≥ 60 fps | met on Windows, macOS, the iPhone simulator and in the web Viewer (Chrome, WebGPU and WebGL2); on the Android emulator met since the batched upload (house 130 fps, was 34 fps); on the real Android phone met by the kitchen and the furniture set, **missed by the house (28.7 fps)** |
| worst orbit frame after the first image | ≤ 100 ms | ≤ 150 ms | met on Windows, macOS, the iPhone simulator and in the web Viewer (Chrome, WebGPU and WebGL2); on the Android emulator met since the batched upload (house 43–80 ms in six runs, was up to 166 ms) |
| pick, median | ≤ 5 ms | ≤ 5 ms | met everywhere |
| scene switch, worst | ≤ 50 ms | ≤ 100 ms | met everywhere |
| peak memory, Windows | ≤ 400 MB | ≤ 1 GB | met |
| peak memory, Android | ≤ 300 MB | ≤ 500 MB | met |

The house's Android GPU upload, orbit and worst frame, the misses this budget
showed on the emulator, came from creating one GPU object per part; the
batched upload above brings all three within the budget there. On the real
Android phone (Xperia 1 V) the house's orbit misses the budget at 28.7 fps;
everything else is met there. No real iPhone has been measured.
