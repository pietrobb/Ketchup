# V9 verification of the Kečup Viewer

What proves each step of the customer workflow on each platform: the author
exports a `.ketchup-view`, the customer opens it, looks at its scenes, notes
and dimensions, writes a comment with an arrow and sends it back, and the
author sees the customer's view. State of `main` at `c9c0be80`
(2026-12-17); the real Android phone row was measured on `03473ec0` the
same day.

A cell names the evidence by its key (E1, E2, …), listed below the table.
**MISSING** means nothing in the repository proves the step on that platform
yet; **BLOCKED** means it waits for the operator (device, account or
signing). "PR #n (open)" is evidence that waits for its CI before it reaches
`main`; "PR #n (merged abc12345)" is on `main` in that merge commit.

`python scripts/check_viewer_verification.py` checks that every file and
test named here exists, so the table cannot keep naming a test that was
renamed or removed.

| Platform | Open a package | Scenes | Notes | Dimensions | Comment with an arrow | Back to the author, customer's view | Damaged or foreign package | Damaged or foreign comments | Performance: kitchen, furniture set, house |
|---|---|---|---|---|---|---|---|---|---|
| Windows | E1 | E2 | E2 | E3 | E4 | E5 | E6 | E7 | E8 (all three) |
| Web | E9 | E10 | E10 | E10 | E10 | E11 | E12; cut-short package PR #482 (merged cbeea3d9) | E10 | PR #487 (merged bbc379b8) |
| Android emulator | E13 | E22 | E22 | E22 | E14; E22 | E11; E22 | E15 | E15 | E16 (all three) |
| macOS Viewer.app | E17 | shared Viewer on Metal, no window: E23 | shared Viewer on Metal, no window: E23 | shared Viewer on Metal, no window: E23 | PR #484 (merged 73647ea2) | PR #484 (merged 73647ea2) | PR #481 (merged 3b8f16b7) | PR #481 (merged 3b8f16b7) | E18 (all three, with p95) |
| iPhone simulator | E19 | E24 | E24 | E24 | E20 without an arrow; with an arrow E24 | PR #484 (merged 73647ea2) | E21 | E21 | PR #480 (merged 21f97d4d) |
| Real Android phone | E25 | E25 | E25 | E25 | E25 | E25; E11 | E26 | E26 | E27 (all three; the house orbits at 28.7 fps, under the 60 fps budget) |
| Real iPhone (#3102) | BLOCKED | BLOCKED | BLOCKED | BLOCKED | BLOCKED | BLOCKED | BLOCKED | BLOCKED | BLOCKED |

## Evidence

The shared Viewer (`crates/ketchup-viewer`) is the Windows Viewer; its tests
run headless through egui_kittest in the Windows and Linux CI jobs. The other
platforms reuse its code, but a cell of theirs names only what ran on that
platform.

- **E1** — `crates/ketchup-viewer/tests/command_line.rs::verify_open_reads_a_path_relative_to_the_current_folder`;
  `crates/ketchup-viewer/src/desktop.rs::a_handed_over_comments_file_is_logged_with_what_it_opened`;
  `scripts/windows/build-installer.ps1` installs the release, checks the
  file associations and runs the installed Viewer with `--verify-open`.
- **E2** — `crates/ketchup-viewer/src/app/tests.rs::package_open_selection_and_scenes_preserve_source_data_and_failed_open_state`
  (scenes, selection and the definition note);
  `crates/ketchup-viewer/src/app/tests.rs::perspective_is_on_by_default_and_the_switch_holds_for_fit_views_and_scenes`.
- **E3** — `crates/ketchup-viewer/src/app/tests.rs::scene_dimensions_are_drawn_where_they_project_and_switch_off`;
  `crates/ketchup-viewer/src/dimensions.rs::dimensions_follow_their_component_scene_visibility_and_section`.
- **E4** — `crates/ketchup-viewer/src/app/tests.rs::customer_comments_restore_their_view_keep_arrows_on_parts_and_travel_offline`.
- **E5** — `crates/ketchup-app/src/app/viewer_workflow_tests.rs::a_customer_comment_made_in_the_viewer_shows_the_author_the_customer_s_view_and_arrow`;
  `crates/ketchup-app/src/tests/viewer_comments.rs::author_opens_customer_comment_with_its_camera_part_and_arrow_without_editing`.
- **E6** — `crates/ketchup-viewer/src/app/tests.rs::damaged_or_foreign_packages_are_refused_in_words_and_the_kept_comment_survives_a_restart`
  (also the comment kept across a restart);
  `crates/ketchup-viewer/src/model.rs::package_model_refuses_out_of_range_placements_and_corrupt_input`.
- **E7** — `crates/ketchup-viewer/src/app/tests.rs::comments_of_another_export_are_refused_in_words`;
  `crates/ketchup-viewer/src/app/tests.rs::comments_that_do_not_fit_their_package_leave_the_open_model_and_comments`;
  `crates/ketchup-viewer/tests/changed_export.rs::comments_of_the_earlier_export_are_refused_on_the_changed_one`;
  `crates/ketchup-app/src/tests/viewer_comments.rs::damaged_returned_files_are_refused_and_change_nothing`.
- **E8** — `scripts/windows/benchmark-viewer.ps1` on the packages exported by
  `crates/ketchup-app/tests/viewer_reference_packages.rs::export_viewer_reference_packages`;
  `crates/ketchup-viewer/src/app/benchmark.rs::benchmark_of_the_kitchen_sample_times_open_upload_orbit_pick_and_scenes`;
  numbers in `docs/viewer/performance.md`.
- **E9** — `viewer/web/tests/browser_smoke.py` (shared link and iframe open
  the model in Chrome, Edge, Firefox and a phone-sized Chrome).
- **E10** — `viewer/web/tests/customer_round_trip.py`: checks the author's
  scene, asserts that the scene's dimension is drawn and the board's notes
  are shown, selects the board, turns the model, writes a comment with an
  arrow and saves it; cut-short comments, JSON of another kind and comments
  of another export are refused while the open model and comment stay.
- **E11** — `crates/ketchup-app/src/app/viewer_workflow_tests.rs::comments_made_in_the_viewers_of_every_platform_show_the_author_the_customer_s_view_and_arrow`
  with `crates/ketchup-app/tests/fixtures/viewer_round_trip/web.ketchup-comments`,
  `crates/ketchup-app/tests/fixtures/viewer_round_trip/android.ketchup-comments`,
  `crates/ketchup-app/tests/fixtures/viewer_round_trip/macos.ketchup-comments`
  `crates/ketchup-app/tests/fixtures/viewer_round_trip/android-phone.ketchup-comments`
  (saved on the real Android phone by E25)
  and `crates/ketchup-app/tests/fixtures/viewer_round_trip/iphone.ketchup-comments`.
- **E12** — `viewer/web/tests/browser_smoke.py`: a link to a foreign origin
  and to a missing model are refused with their error codes.
- **E13** — `scripts/windows/check-android-viewer-robustness.ps1` and
  `scripts/windows/benchmark-android-viewer.ps1` open packages handed over to
  the Viewer on the emulator.
- **E14** — `crates/ketchup-app/tests/fixtures/viewer_round_trip/android.ketchup-comments`,
  written by the Android Viewer on the emulator in V9d by hand; E22 repeats
  it by script.
- **E15** — `scripts/windows/check-android-viewer-robustness.ps1`: cut-short
  package, PNG and foreign JSON refused, comments of another export refused,
  kept comments survive `am force-stop`.
- **E16** — `scripts/windows/benchmark-android-viewer.ps1`; numbers in
  `docs/viewer/performance.md`.
- **E17** — `scripts/macos/build-viewer-app.sh` registers `.ketchup-view` and
  `.ketchup-comments` and runs the bundled Viewer with `--verify-open`.
- **E18** — `crates/ketchup-viewer/src/app/benchmark.rs::benchmark_of_the_kitchen_sample_times_open_upload_orbit_pick_and_scenes`
  run on the Mac mini; numbers in `docs/viewer/performance.md`, the furniture
  set and house with their p95 frame after #460 and #463 from PR #483
  (merged 012b126a).
- **E19** — `viewer/ios/uitest/ViewerTouchTests.swift::testViewerOpensPackageSharedFromFiles`
  and `viewer/ios/uitest/ViewerTouchTests.swift::testTapOrbitPinchAndRotation`,
  run by `scripts/macos/test-viewer-ios-touch.sh`.
- **E20** — `viewer/ios/uitest/ViewerTouchTests.swift::testSaveShareAndReopenComments`,
  checked by `scripts/macos/check_viewer_ios_comments.py` against
  `viewer/ios/uitest/expected-comments.json` (a comment without an arrow).
- **E21** — `scripts/macos/check-viewer-ios-robustness.sh`: cut-short package,
  PNG and foreign JSON refused, comments of another export refused, kept
  comments survive `simctl terminate`.
- **E22** — `scripts/windows/check-android-viewer-workflow.ps1` with
  `viewer/android/tests/customer_steps.py`, on the emulator without a window,
  by touch through adb: the export opens with its scene, dimension and the
  board's notes, a comment with an arrow onto the board is saved through
  Android's save dialog, and the author's Kečup opens it with the customer's
  view, board and arrow (PR #488, merged 380a83ed).
- **E23** — `scripts/macos/test-viewer-shared.sh`: the shared Viewer's scene,
  note, dimension and arrow-comment tests drawn on the Mac's Metal GPU by
  egui_kittest offscreen, without a window; fails when the GPU is not Metal
  (PR #490, merged c9c0be80).
- **E24** — `viewer/ios/uitest/ViewerTouchTests.swift::testCommentWithArrowForTheAuthor`
  on the iPhone 17 simulator, run alone by `scripts/macos/test-viewer-ios-touch.sh`
  on `crates/ketchup-app/tests/fixtures/viewer_round_trip/model.ketchup-view`: the scene, the scene's dimension
  switched off and on, both notes of the tapped board, then a comment with an
  arrow onto the board, saved and checked by `scripts/macos/check_viewer_ios_arrow.py`
  (PR #489, merged 6cd0c7d7).
- **E25** — `scripts/windows/check-android-viewer-workflow.ps1` with
  `viewer/android/tests/customer_steps.py` on a real phone, Sony Xperia 1 V
  (XQ-DQ54, Android 15, arm64, set to Slovak), by touch through adb over USB
  on 2026-12-17: the same 17 checks as E22 passed, the Viewer set to English
  in its own settings and the comments saved through Android's Slovak save
  dialog into Downloads.
- **E26** — `scripts/windows/check-android-viewer-robustness.ps1` on the same
  phone: cut-short package, PNG and foreign JSON refused at the start and
  handed over, comments of another export refused, kept comments survive
  `am force-stop` with the same bytes.
- **E27** — `scripts/windows/benchmark-android-viewer.ps1` on the same phone
  (Adreno 740, Vulkan); numbers in `docs/viewer/performance.md`.

## Open cells and their goals

Goals under V9 (#2462):

- macOS scenes, notes and dimensions in the real Viewer.app window (E23 runs
  the shared Viewer without one) need a visible window and wait for the
  operator.
