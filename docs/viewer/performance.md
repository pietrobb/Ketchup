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
cargo test -p ketchup-app --release --test integration viewer_reference_packages -- --ignored --nocapture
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
  and is not counted.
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
they come with the benchmark change of PR #460; they are in the run on `main`
below.

### Furniture set and house on `main` after #460

Release build of commit `1c8bf7c6` (`main` after #460; it also contains the
batched GPU upload of #463),
`cargo build --release --locked -p ketchup-viewer`, without local changes. Same Mac and packages as above (same
SHA-256). One warm-up run per package that is not counted, then five runs of
each package, alternating, each in a new process, 4 s apart, offscreen at
1600×900, without `nice`. The Viewer named its device "Apple M4 (Metal)" on
all runs.

Median of 5, range in brackets:

| Measure | Furniture set | House |
|---|---|---|
| cold open | 5.2 ms (5.0–5.4) | 31.7 ms (31.4–32.2) |
| until the first image | 15.6 ms (14.0–15.9) | 45.8 ms (45.4–46.4) |
| GPU upload | 2.0 ms | 7.4 ms (7.3–7.5) |
| orbit | 520.7 fps (520.3–521.5) | 146.0 fps (145.5–147.3) |
| orbit frame, median | 1.92 ms | 6.85 ms (6.79–6.87) |
| orbit frame, p95 | 2.00 ms (1.99–2.00) | 8.28 ms (8.22–8.34) |
| orbit frame, worst | 2.12–3.13 ms | 9.66–9.82 ms |
| pick a part, median | 0.004 ms | 0.078 ms (0.076–0.082) |
| pick a part, p95 | 0.007 ms (0.007–0.009) | 0.105 ms (0.102–0.109) |
| positions that hit a part | 49 of 81 | 81 of 81 |
| scene switch, median | 1.9 ms (1.9–2.0) | 7.2 ms (6.9–7.6) |
| peak memory | 124.0 MB (123.9–124.0) | 154.6 MB (154.6–154.7) |

With #463 the house's GPU upload fell from 42.7–46.4 ms to 7.3–7.5 ms, its
first image from 82.9 ms to 45.8 ms and its peak memory from 184.0 MB to
154.6 MB. The house's open (19.1 → 31.7 ms) and pick median (0.009 →
0.078 ms) are slower than in the `d1789f25` run above, but neither comes from
the code: `d1789f25` measured again on the same Mac opened the house in
31.35 ms, and with the processor kept busy for 300 ms right before the picks,
the house's pick median is 0.009 ms both before and after #463. The slower
picks are the processor waking from idle. Every number of both packages meets
the proposed budget below.

## Proposed budget

Limits for the release build on a mid-range PC and on a phone. "House" means
a package of the house's class: up to 6 MB and 2000 components.

| Measure | Kitchen and furniture set | House | Today |
|---|---|---|---|
| open | ≤ 50 ms | ≤ 150 ms | met everywhere |
| open + GPU upload, until the first image | ≤ 500 ms | ≤ 1 s | met on Windows; the house on Android takes 4.9 s |
| orbit at 1600×900, median | ≥ 60 fps | ≥ 60 fps | met; the house on Android is exactly at the limit |
| worst orbit frame after the first image | ≤ 100 ms | ≤ 150 ms | the house misses it on Android (500 ms) |
| pick, median | ≤ 5 ms | ≤ 5 ms | met everywhere |
| scene switch, worst | ≤ 50 ms | ≤ 100 ms | met everywhere |
| peak memory, Windows | ≤ 400 MB | ≤ 1 GB | met |
| peak memory, Android | ≤ 300 MB | ≤ 500 MB | met |

If the owner accepts this budget, the work it implies is the Android GPU
upload and worst frame of the house. Their cause has not been investigated.
