# OpenSKP 1.11.0 (MIT), vendored for Ketchup

Based on the Rust package of OpenSKP (`packages/rust`) at upstream tag
`v1.11.0`, commit
`e01140b43e78b3e054e8a33bf49c4c42701b8d11`.
See `LICENSE` for the MIT license.

Only `src/`, `Cargo.toml`, `LICENSE`, `README.md`, `.gitattributes` and the two
test helpers `src/unit_tests` includes by path (`tests/common/mod.rs`,
`tests/gltf_helper/mod.rs`, so `cargo fmt --all` can read them) are vendored.
Upstream tests and fixtures are not included in this directory.
The migration copy was tested separately before this vendor update.

Ketchup uses this package through the path dependency in
`crates/ketchup-skp/Cargo.toml`. Do not replace it with the unrelated
GPL-3.0 crate also named `openskp` on crates.io.

## Ketchup compatibility and retained behavior

- `TextureRegistry`: texture identity uses hash buckets followed by full
  byte equality, with a pointer/length fast cache. Equal-sized but different
  images must remain distinct. Relevant Ketchup regression test:
  `two_different_pictures_of_the_same_file_size_stay_two`.

- Instance visibility: `InstancedNode::hidden` is now `Option<bool>`.
  Parsed SKP placements carry `Some(hidden)`; the root carries
  `Some(false)`. `None` is possible for Fragments read-back, whose format
  does not preserve per-instance visibility. The Ketchup SKP adapter maps
  this field to its existing `Vec<bool>` API with `unwrap_or(false)`.
  Relevant regression test:
  `a_hidden_placement_comes_hidden_by_node`.

- Face sides: `FaceSideMode` makes front/back handling configurable.
  The default is `Preserve`; Ketchup explicitly selects
  `FaceSideMode::SingleSurface` to retain its single, front-wound,
  double-sided surface behavior. The front material is preferred; the
  back material is used when the front is unpainted.

- sRGB colors: conversion to linear color space is performed by the
  GLB writer in `src/glb.rs`. Do not reintroduce the old scene-side
  conversion in `face_groups.rs`, as that would convert the color twice.

- Unpainted faces: the parser supports configurable fallback behavior.
  Ketchup explicitly selects `with_unpainted_faces("white")` to retain
  its white default-face behavior.

- Far geometry and large texture coordinates: per-mesh origins are
  calculated and compensated in the scene builders for baked and
  instanced geometry. Large UV coordinates are shifted by whole
  repeating-texture tiles. Do not apply `mesh_origin` a second time
  in the Ketchup adapter.

- Public API compatibility: `sniff_image_mime` is re-exported from
  the crate root because `face_groups` is crate-private. Ketchup calls
  `openskp::sniff_image_mime`. GLB options use
  `InstancedGlbOptions::new().with_textures(true)` so optional logging
  and image-codec fields retain their defaults.

- White fallback semantics: Ketchup's `"white"` mode bypasses model rendering-style
  fallback colors so unpainted faces are white. Explicit face materials are preserved.
  `"style"` remains the option for using model rendering-style face colors.

- Corners on a straight line: `triangulator::triangulate_with` passes every
  face's triangles through `repair_t_junctions`. Earcut (identical to upstream
  1.11) and the quad split leave a triangle of zero area at a loop corner that
  lies on the straight line between its neighbours, and earcut's point filter
  drops such a corner altogether when holes lie side by side on one line; a
  triangle side then runs past a corner the neighbouring face uses. When a
  loop edge is no triangle side, the repair removes zero-area triangles and
  splits each triangle whose side passes through a corner, so the face keeps
  its area and every edge stays shared by two triangles. Without it Ketchup's import refuses such a wall as a piece
  that closes no solid. Relevant regression tests:
  `a_face_with_corners_on_one_line_triangulates_to_a_closed_solid` and
  `a_face_whose_corners_earcut_drops_keeps_them` (ketchup-skp).

## Update procedure

When updating this vendor, record the upstream tag and commit, review
the behavior above against the new source, preserve Ketchup-specific
compatibility settings, and run the Ketchup adapter tests and relevant
workspace tests.
