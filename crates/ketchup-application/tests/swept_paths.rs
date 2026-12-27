//! Solids a rule program sweeps along paths that are easily taken for impossible ones.
use crate::operations_support::{assert_volume, volume, worker};
use std::f64::consts::PI;

/// A strip 20 wide and 15 high in the middle of the path.
fn strip(path: &str, more: &str) -> String {
    format!(
        "sweep(\"strip\", profile = [(-10, 0), (10, 0), (10, 15), (-10, 15)], \
         path = [{path}]{more})\n"
    )
}

fn half_turn(from: &str, to: &str, centre: &str) -> String {
    format!("[{from}, {to}, {{\"center\": {centre}, \"normal\": (0, 0, 1)}}]")
}

#[test]
fn a_path_goes_round_half_a_turn_and_more_in_one_arc() {
    let mut worker = worker();
    let out = "[(0, 0, 0), (100, 0, 0)]";
    let round = half_turn("(100, 0, 0)", "(100, 100, 0)", "(100, 50, 0)");
    let hook = format!("{out}, {round}");
    let along = 100.0 + 50.0 * PI;
    assert_volume(
        volume(&mut worker, &strip(&hook, ""), "strip"),
        300.0 * along,
    );
    // Closed to a stadium, whose end may be typed a hair off its start.
    for end in ["(0, 0, 0)", "(0.000001, 0, 0)"] {
        let back = half_turn("(0, 100, 0)", end, "(0, 50, 0)");
        let ring = format!("{hook}, [(100, 100, 0), (0, 100, 0)], {back}");
        assert_volume(
            volume(&mut worker, &strip(&ring, ""), "strip"),
            600.0 * along,
        );
    }
    let through = |from: &str, to: &str, by: &str| format!("[{from}, {to}, {{\"through\": {by}}}]");
    let circle = [
        through("(0, 0, 0)", "(100, 0, 0)", "(50, -50, 0)"),
        through("(100, 0, 0)", "(0.000005, 0, 0)", "(50, 50, 0)"),
    ];
    assert_volume(
        volume(&mut worker, &strip(&circle.join(", "), ""), "strip"),
        300.0 * 100.0 * PI,
    );
    // Three quarters of a turn.
    let long = through("(0, 0, 0)", "(50, 50, 0)", "(100, 0, 0)");
    assert_volume(
        volume(&mut worker, &strip(&long, ""), "strip"),
        300.0 * 75.0 * PI,
    );
}

/// Two roundings that use up the side between them leave no gap and no line there.
#[test]
fn a_bend_may_be_half_as_wide_as_a_turn_back() {
    let mut worker = worker();
    for bend in [5.0, 12.5, 30.0, 50.0] {
        let wide = 2.0 * bend;
        let out = 300.0 - bend;
        let hairpin = format!("(0, 0, 0), (300, 0, 0), (300, {wide}, 0), (0, {wide}, 0)");
        // Narrow enough for the tightest bend.
        let strip = |path: &str| {
            format!(
                "sweep(\"strip\", profile = [(-4, 0), (4, 0), (4, 5), (-4, 5)], \
                 path = [{path}], bend = {bend})\n"
            )
        };
        assert_volume(
            volume(&mut worker, &strip(&hairpin), "strip"),
            40.0 * (2.0 * out + bend * PI),
        );
        let ring = format!("{hairpin}, (0, 0, 0)");
        assert_volume(
            volume(&mut worker, &strip(&ring), "strip"),
            40.0 * 2.0 * (300.0 - wide + bend * PI),
        );
    }
}

#[test]
fn a_ring_of_points_typed_a_hair_open_is_closed_like_one_of_segments() {
    let mut worker = worker();
    let ring = "(0, 0, 0), (100, 0, 0), (100, 80, 0), (0, 80, 0), (0.005, 0, 0)";
    assert_volume(
        volume(&mut worker, &strip(ring, ", up = (0, 0, 1)"), "strip"),
        300.0 * 360.0,
    );
    let rounded = 360.0 - 8.0 * 15.0 + 30.0 * PI;
    assert_volume(
        volume(&mut worker, &strip(ring, ", bend = 15"), "strip"),
        300.0 * rounded,
    );
}

/// A handrail falls less over a leg than it is high, a section may lie beyond the middle of a
/// bend and a spring be wound solid.
#[test]
fn a_sweep_near_itself_is_built() {
    let mut worker = worker();
    let rail = "sweep(\"rail\", profile = [(-25, -40), (25, -40), (25, 40), (-25, 40)], \
                path = [(0, 0, 0), (1000, 0, 20), (1000, 800, 36)], bend = 100, up = (0, 0, 1))\n";
    let built = volume(&mut worker, rail, "rail");
    let level = 4000.0 * (1600.0 + 50.0 * PI);
    assert!((built - level).abs() < 1.0e-4 * level, "{built} {level}");
    let beyond = "sweep(\"s\", profile = [(-30, -5), (-20, -5), (-20, 5), (-30, 5)], \
                  path = [[(0, 0, 0), (10, 10, 0), {\"center\": (0, 10, 0), \"normal\": (0, 0, 1)}]])\n";
    assert_volume(volume(&mut worker, beyond, "s"), 750.0 * PI);
    let spring = "sweep(\"spring\", profile = round_thread(1), \
                  path = helix(radius = 5, pitch = 2, turns = 3))\n";
    let built = volume(&mut worker, spring, "spring");
    let wire = PI * 3.0 * (10.0 * PI).hypot(2.0);
    assert!((built - wire).abs() < 2.0e-3 * wire, "{built} {wire}");
}
