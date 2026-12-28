# Rules for coding agents working on Ketchup

These rules apply to every agent (Codex/GPT, Claude, or others) and to human contributors.
They override conflicting guidance in older documents, including `docs/archive/EXECUTION_CONTRACT.md`
§11, §12 and §16 and the gate/preregistration process.
Decision and rationale: `docs/adr/0009-rule-programs-and-a-generic-core.md`. `docs/` holds only
normative English documents and ADRs; dated reviews, status files and notes go to `docs/archive/`.

## 1. No bespoke shapes or products in the core

- Rust crates contain **only generic geometric operations**: sketch, profile, extrude, revolve,
  sweep, loft, boolean, shell, fillet, chamfer, offset, transform, pattern, generic joint,
  collision/contact/support.
- Before adding anything, ask: *"Would someone modeling something completely different use this?"*
  If not, it does not belong in Rust.
- Domain concepts (board, dowel, groove, shelf, cabinet, drawer, beam, roof, stair, hardware
  catalogs) live **only** in the program language library (`crates/ketchup-program/library/`),
  examples, and test fixtures.
- Forbidden everywhere: named-product types, commands, features or face roles (bottle, teapot,
  balloon letters, capsule, nightstand, …); evaluators that support one shape; hand-written meshes
  for specific shape combinations; features with a fixed point count; modules written for one test.
- Format exporters (STEP, BTLx, HOMAG, DXF, …) are allowed. A format is not a product.
- Validators against a design standard (EN 1995-1-1, …) are allowed. They only read finished parts
  and create no geometry; a standard is not a product.
- If a generic operation is missing, **extend the generic operation**. Do not add a special case
  next to it.

## 2. Errors must tell the caller what to fix

- Every rejection is a `ketchup_rejection::Rejection`: `code`, `phase`, `target` (the field, part
  or program line), `reason` in plain language, `fix_hint` (a concrete fix) and the causing error
  (`caused_by`). Geometric failures also name the parts and a location in mm. Host error codes
  and their hints live in one catalog, `ketchup_application::rejections`.
- Never discard an error's content: no `map_err(|_| "...")`, no `Err("...".to_owned())`, no
  `Result<_, String>`, no `map_err(|e| e.to_string())`, no `Variant(format!(…))` instead of
  fields, no bare `unreachable!()` or `.unwrap()`, no
  rewriting of messages in the SDK or skills, no collapsing many causes into one code.
  `.expect("…")` panics as `.unwrap()` does: new production code has neither. Shape the type
  so the case cannot exist, or return a `Rejection`; the older ones, `panic!` and stderr
  writes are counted per file by clippy (`scripts/check_clippy_panics.py -p <crate>`, run by
  CI in each job against the counts of its system, `scripts/clippy_panics_baseline_<system>.txt`)
  and may only go down.
  Only an error type that carries nothing but its type (`TryFromIntError`, `PoisonError`, …; the
  list is `CONTENT_FREE` in `scripts/check_error_hygiene.py`) may be dropped, and the closure names
  it: `map_err(|_: std::num::TryFromIntError| …)`. The script is a CI ratchet: counts per file may
  only shrink (`--update` locks progress in).
- An error nobody can act on (a receiver gone, a process already ended) is dropped only through
  `ketchup_rejection::dropped(result, Reason::…)`, which names why and writes it to the log; not
  `let _ =`, an empty `if …is_err() {}` or `let (Ok(..) | Err(..)) =`. Log with
  `ketchup_rejection::log!`, not `eprintln!`: a window has no console (outside a command line's
  `main.rs` and `src/bin/`).
- Rules the caller must satisfy (for example derived hole depths) belong in the schema/library
  documentation, not only in the rejection.

## 3. Validation reports; it does not block editing

- Validators return a list of issues. Edits are applied even when issues exist.
- Blocking is allowed only for:
  - production export,
  - violations of document integrity (unknown IDs, cycles, non-finite numbers).
- Validation runs locally over the changed parts and their neighbours, not over the whole model
  on every command.

## 4. Keep only the checks that protect data

**Keep:**
- one mutation path (`apply_batch`), atomic batches, one undo step per batch;
- a revision number on asynchronous OCCT results, with stale results dropped;
- worker process isolation and timeouts;
- no silent mesh-for-exact substitution;
- a checksum on saved files.

**Do not add** new digests, fingerprints, stamps, epochs, receipts, signatures, preregistrations,
freeze IDs, frozen-hash locks or evidence documents. The only exceptions are a concrete,
reproduced failure that they catch, or explicit approval by the owner.

## 5. Tests assert outcomes

- Test geometry and product outputs: volumes, bounds, contacts, collisions, bill of materials,
  drilling plans, exported files. Prefer golden tests of whole programs (cabinet, nightstand,
  timber beam).
- Do not write tests whose main assertions are digests, revision numbers or rejection codes of
  internal plumbing.
- Do not generate combinatorial per-shape test matrices.
- When a feature is deleted, delete its tests. Do not port them.

## 6. Delete more than you add

- When a new path replaces an old one, remove the old one in the same change. No parallel
  "legacy" paths.
- Do not grow `crates/ketchup-app/src/lib.rs`, `crates/ketchup-model/src/document.rs` or any
  module past 3000 lines (`FROZEN_MODULES` in `scripts/check_crate_layers.py`; a production
  module that crosses 3000 lines fails the check until it is split or listed there). Put new
  code in new modules.
- New code: functions under ~150 lines, files under ~3000 lines. No crate source module may
  exceed 5000 lines; `scripts/check_crate_layers.py` enforces it and only lets the listed
  older modules shrink.
- Integration tests build as one binary per crate: add `tests/<name>.rs` as `mod <name>;` in
  that crate's `tests/integration.rs`. Build and test only with the one canonical command
  `cargo test --locked --workspace --all-targets` (filter after `--`, e.g. `-- <name>::`;
  build without running: `--no-run`). No `-p`, `--features` or `--all-features`: each other
  feature set compiles a second copy of the workspace into `target\debug`. CI is the exception:
  each job builds from scratch for its own runner, so it names its crates with `-p`, and
  `scripts/check_ci_crates.py` fails on a crate no job names or a crate with tests no job
  tests. Release builds and
  `cargo clippy --locked --workspace --all-targets -- -D warnings` are the only other cargo
  commands. A test that starts external processes (workers, plugins) takes
  `crate::integration_support::file_turn()` first; the app harness `Shell` takes it itself.
- Per step, run no tests (owner 2026-12-11: development must be fast). A step only has to
  compile: the canonical command with `--no-run`. A new test for the step is written, but it
  runs with everything else at the end of the block. Tests run once, when all fixes of the block
  are done: the unfiltered suite and all `scripts/check_*.py`, also before an installer build or
  a push. When the full suite fails, fix it and rerun only the failed tests by filter.
- Tests that need a large house or a document of its size (750-part `tiny-house.star`,
  1 855-part `house-project.star`, whole-house collisions and drawings) are named `large_house_*` and marked
  `#[ignore = "large-house: runs in full suite"]`, so per-step runs skip them. The end of a
  block also runs them: `cargo test --locked --workspace --all-targets -- --ignored large_house`
  (plain `--include-ignored` would also start the opt-in tests that need Blender, a GPU or
  external fixtures). A test that only needs "some model" uses the small house
  `crates/ketchup-app/tests/fixtures/small-house.star`, not the large one.
  `scripts/check_large_house_tests.py` fails on a test that reaches either house and
  is not ignored this way.
- Tests check outcomes (finished, cancelled, timed out), not how long something took. A time
  budget lives only in a function named `perf_*`, marked
  `#[ignore = "perf: release timing budget, runs nightly"]`; CI runs them nightly in release
  (`-- --ignored perf_`). A deadline that only stops waiting on a hung condition is fine.
  `scripts/check_test_timing.py` enforces this.
- Report the net line delta in every PR description.

## 7. Communication

- Commit messages and PR descriptions are short, plain prose: what changed and why.
- No walls of hashes, nonces, test counts or "evidence" paragraphs.
- Code, identifiers, schemas and error codes are in English (ADR 0001).
- A review finding is named with the date of its review, `R<MMDD>-<ID>` (`R1108-PG-244`), in
  commits, status files and later reviews, since the bare IDs of reviews on different branches
  collide. A second review of the same day adds its round as its file name does
  (`review-2026-11-06-r23.md` names `R1106r23-SEC-170`), so two reviews of one day do not
  collide either. A review lands on `main` with its status file; a later review reads both.

## 8. Definition of done

1. A step: the code compiles (§6); commit it locally, do not push. A block of steps, an
   installer build or a push: `cargo clippy --locked --workspace --all-targets -- -D warnings`,
   `cargo fmt --all -- --check`, the
   unfiltered `cargo test --locked --workspace --all-targets`, the large-house tests
   (`-- --ignored large_house`) and all `scripts/check_*.py`. Push once per block, not per
   commit: a push sooner than CI finishes (~30 min) cancels the run before it. The hook
   `scripts/hooks/pre-push` runs fmt, every `scripts/check_*.py` and clippy before each push;
   install it once per clone with `git config core.hooksPath scripts/hooks`.
   GitHub runs the macOS jobs of `ci.yml` only nightly and by hand (owner 2026-12-28), and
   "CI passed" does not wait for them: before a merge, run their steps on the owner's Mac on
   the pull request's head commit and merge only when they pass.
2. The named-product check passes, once `scripts/check_no_named_products.py` exists. It is a
   ratchet: the baseline may only shrink.
3. Manual smoke test:
   - open the examples;
   - draw a rectangle and Push/Pull it;
   - save and reopen;
   - once the program language exists, run the cabinet program and export the bill of materials.
