//! Proves a clearance over a whole interval of a rigid motion without asking
//! the native worker: a plane that keeps the two solids apart by the required
//! distance at every position of the interval. The extreme of a moving point
//! along a fixed direction is a closed formula of the position, so motion along
//! a face or around a corner costs nothing, where a bound on travel alone would
//! need ever shorter intervals. It works on convex pieces that enclose the
//! solids: it can prove them clear, never that they collide.
use super::pieces::{self, Piece, unit};
use super::{ExactBRepGraph, bounds};
use ketchup_geometry::linalg::{cross, dot};
use ketchup_model::assembly_joint::AssemblyJointKind;
use ketchup_model::document::Transform;
use ketchup_model::tolerance::ROUNDING;

/// Most interval halvings of one proof beyond one look at each pair of pieces.
const MAX_STEPS: usize = 2048;
const MAX_DEPTH: u32 = 16;
/// Steps towards the nearest points of two pieces; any direction it ends at is
/// a valid candidate, a better one only separates more.
const NEAREST_STEPS: usize = 64;

/// Convex pieces that together enclose the solid at `place`: its profile
/// pieces, or the box of its certified bounds. `None` without either.
pub(super) fn enclosure(graph: &ExactBRepGraph, place: Transform) -> Option<Vec<Piece>> {
    if !place.is_rigid() {
        return None;
    }
    if let Some(hull) = pieces::local_pieces(graph).and_then(|local| local.world(place)) {
        return Some(hull.pieces);
    }
    let block = Piece::block(bounds::certified_bounds(graph)?.coordinates())?;
    Some(vec![block.placed(place)])
}

/// The box between the facing sides of two enclosures: where they meet, or the
/// gap between them.
pub(super) fn meeting_box(a: &[Piece], b: &[Piece]) -> [[f64; 3]; 2] {
    let extent = |pieces: &[Piece], axis: usize| {
        pieces
            .iter()
            .flat_map(Piece::vertices)
            .map(|point| point[axis])
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), x| {
                (low.min(x), high.max(x))
            })
    };
    let sides: [[f64; 2]; 3] = std::array::from_fn(|axis| {
        let ((a_low, a_high), (b_low, b_high)) = (extent(a, axis), extent(b, axis));
        let (from, to) = (a_low.max(b_low), a_high.min(b_high));
        [from.min(to), from.max(to)]
    });
    [0, 1].map(|end| sides.map(|side| side[end]))
}

/// Whether `moving` (at position zero) stays at least `least_mm` from
/// `obstacle` at every position between `from` and `to`. False means not
/// proven, not that it comes nearer.
pub(super) fn clear(
    moving: &[Piece],
    motion: AssemblyJointKind,
    [from, to]: [f64; 2],
    obstacle: &[Piece],
    least_mm: f64,
) -> bool {
    let Some(pivot) = motion.axis().map(|axis| axis.pivot_in_parent_mm()) else {
        return false;
    };
    let scale = moving
        .iter()
        .chain(obstacle)
        .flat_map(Piece::vertices)
        .chain([&pivot])
        .flatten()
        .fold(from.abs().max(to.abs()).max(1.0), |scale, x| {
            scale.max(x.abs())
        });
    // Rounding of the moved extents, so a proof never rests on it.
    let least = least_mm + 64.0 * ROUNDING * scale;
    let mut steps = MAX_STEPS + moving.len() * obstacle.len();
    moving.iter().all(|a| {
        obstacle
            .iter()
            .all(|b| pair_clear(a, motion, [from, to], b, least, &mut steps))
    })
}

fn pair_clear(
    a: &Piece,
    motion: AssemblyJointKind,
    [from, to]: [f64; 2],
    b: &Piece,
    least: f64,
    steps: &mut usize,
) -> bool {
    let mut pending = vec![(from, to, 0)];
    while let Some((from, to, depth)) = pending.pop() {
        let Some(left) = steps.checked_sub(1) else {
            return false;
        };
        *steps = left;
        let mid = from * 0.5 + to * 0.5;
        let Some(place) = motion
            .with_position(mid)
            .and_then(AssemblyJointKind::transform_from_zero)
        else {
            return false;
        };
        let apart = |direction: [f64; 3]| {
            lowest(a, motion, [from, to], direction)
                .is_some_and(|low| low - b.extent(direction).1 >= least)
        };
        let posed = a.placed(place);
        if b.normals().any(apart) || posed.normals().any(|n| apart(n.map(|x| -x))) {
            continue;
        }
        let nearest = nearest(&posed, b);
        // Two points of the pieces are already too near each other.
        if dot(nearest, nearest).sqrt() < least {
            return false;
        }
        if directions(nearest, &posed, b).any(apart) {
            continue;
        }
        if depth >= MAX_DEPTH || mid == from || mid == to {
            return false;
        }
        pending.push((from, mid, depth + 1));
        pending.push((mid, to, depth + 1));
    }
    true
}

/// Least extent of `piece` along `direction` over all positions of the
/// interval; `None` for a motion without a closed formula.
fn lowest(
    piece: &Piece,
    motion: AssemblyJointKind,
    [from, to]: [f64; 2],
    direction: [f64; 3],
) -> Option<f64> {
    match motion {
        AssemblyJointKind::Prismatic { axis, .. } => {
            let along = dot(axis.direction_in_parent(), direction);
            Some(piece.extent(direction).0 + (from * along).min(to * along))
        }
        AssemblyJointKind::Revolute { axis, .. } => {
            let (axis, pivot) = (axis.direction_in_parent(), axis.pivot_in_parent_mm());
            let turn = [from.min(to).to_radians(), from.max(to).to_radians()];
            let least = piece.vertices().iter().map(|point| {
                let arm: [f64; 3] = std::array::from_fn(|i| point[i] - pivot[i]);
                let along = dot(arm, axis);
                let level = dot(direction, pivot) + along * dot(direction, axis);
                // direction . point(angle) = level + cosine cos(angle) + sine sin(angle)
                let cosine = dot(direction, arm) - along * dot(direction, axis);
                let sine = dot(direction, cross(axis, arm));
                lowest_wave(level, cosine, sine, turn)
            });
            Some(least.fold(f64::INFINITY, f64::min))
        }
        AssemblyJointKind::Fixed | AssemblyJointKind::Helical { .. } => None,
    }
}

/// Least `level + cosine cos(t) + sine sin(t)` for `t` in `[low, high]`.
fn lowest_wave(level: f64, cosine: f64, sine: f64, [low, high]: [f64; 2]) -> f64 {
    let bottom = sine.atan2(cosine) + std::f64::consts::PI;
    let turns = ((low - bottom) / std::f64::consts::TAU).ceil();
    if bottom + turns * std::f64::consts::TAU <= high {
        return level - cosine.hypot(sine);
    }
    let at = |angle: f64| level + cosine * angle.cos() + sine * angle.sin();
    at(low).min(at(high))
}

/// Candidate directions from `b` to `a`: between their nearest points, the
/// same square to each edge (exact when parallel edges are nearest), and
/// square to an edge of each.
fn directions<'p>(
    nearest: [f64; 3],
    a: &'p Piece,
    b: &'p Piece,
) -> impl Iterator<Item = [f64; 3]> + 'p {
    let square = move |edge: &[f64; 3]| {
        let along = dot(nearest, *edge);
        unit(std::array::from_fn(|i| nearest[i] - along * edge[i]))
    };
    let crossed = a.edges().iter().flat_map(move |left| {
        b.edges()
            .iter()
            .filter_map(move |right| unit(cross(*left, *right)))
            .flat_map(|axis| [axis, axis.map(|x| -x)])
    });
    unit(nearest)
        .into_iter()
        .chain(a.edges().iter().chain(b.edges()).filter_map(square))
        .chain(crossed)
}

/// Difference of two points of `a` and `b` that are nearly the nearest ones
/// (Gilbert's algorithm); its length is never less than their distance.
fn nearest(a: &Piece, b: &Piece) -> [f64; 3] {
    let between = |p: [f64; 3], q: [f64; 3]| [0, 1, 2].map(|i| p[i] - q[i]);
    let lowest = |piece: &Piece, direction: [f64; 3]| {
        piece
            .vertices()
            .iter()
            .copied()
            .min_by(|p, q| dot(*p, direction).total_cmp(&dot(*q, direction)))
            .unwrap_or([0.0; 3])
    };
    let start = [1.0, 0.0, 0.0];
    let mut point = between(lowest(a, start), lowest(b, start));
    for _ in 0..NEAREST_STEPS {
        let support = between(lowest(a, point), lowest(b, point.map(|x| -x)));
        let step = between(support, point);
        let (gain, length) = (-dot(point, step), dot(step, step));
        if gain <= ROUNDING * dot(point, point) || length <= 0.0 {
            break;
        }
        let share = (gain / length).min(1.0);
        point = [0, 1, 2].map(|i| point[i] + share * step[i]);
    }
    point
}

#[cfg(test)]
mod tests {
    use super::*;
    use ketchup_model::assembly_joint::AssemblyJointAxis;

    fn turn(pivot: [f64; 3]) -> AssemblyJointKind {
        AssemblyJointKind::Revolute {
            axis: AssemblyJointAxis::new([0.0, 0.0, 1.0], pivot),
            limits: None,
            position_degrees: 0.0,
        }
    }

    fn block(low: [f64; 3], high: [f64; 3]) -> Vec<Piece> {
        vec![Piece::block([low, high]).unwrap()]
    }

    #[test]
    fn the_lowest_point_of_a_turn_bounds_every_sampled_pose_and_is_reached() {
        let piece = &block([10.0, -30.0, 0.0], [400.0, 5.0, 20.0])[0];
        let motion = AssemblyJointKind::Revolute {
            axis: AssemblyJointAxis::new([0.3, -0.2, 1.0], [7.0, 3.0, -4.0]),
            limits: None,
            position_degrees: 0.0,
        };
        for (direction, range) in [
            ([1.0, 0.0, 0.0], [0.0, 300.0]),
            ([0.0, -1.0, 0.0], [-40.0, 15.0]),
            (unit([1.0, 2.0, -1.0]).unwrap(), [200.0, 500.0]),
        ] {
            let bound = lowest(piece, motion, range, direction).unwrap();
            let sampled = (0..=20_000)
                .map(|i| range[0] + (range[1] - range[0]) * f64::from(i) / 20_000.0)
                .map(|position| {
                    let place = motion
                        .with_position(position)
                        .unwrap()
                        .transform_from_zero()
                        .unwrap();
                    piece.placed(place).extent(direction).0
                })
                .fold(f64::INFINITY, f64::min);
            assert!(bound <= sampled + 1e-9, "{bound} {sampled}");
            assert!(bound >= sampled - 1e-3, "{bound} {sampled}");
        }
    }

    #[test]
    fn a_door_two_mm_before_its_cabinet_is_clear_over_its_swing_but_not_by_more() {
        // The door hangs in front of the side panel and turns about its front edge.
        let door = block([0.0, -20.0, 0.0], [600.0, -2.0, 700.0]);
        let side = block([0.0, 0.0, 0.0], [18.0, 500.0, 700.0]);
        let motion = turn([0.0, -20.0, 0.0]);
        assert!(clear(&door, motion, [0.0, -110.0], &side, 1.99));
        assert!(!clear(&door, motion, [0.0, -110.0], &side, 2.01));
        // Turned the other way it swings into the cabinet.
        assert!(!clear(&door, motion, [0.0, 110.0], &side, 1.99));
    }

    #[test]
    fn a_corner_passing_a_corner_is_measured_along_the_line_between_them() {
        // At 0 degrees the corners (100, 0) and (103, 4) are 5 mm apart, and the
        // turn takes them farther apart.
        let arm = block([0.0, -10.0, 0.0], [100.0, 0.0, 10.0]);
        let post = block([103.0, 4.0, -50.0], [150.0, 60.0, 50.0]);
        let motion = turn([0.0; 3]);
        assert!(clear(&arm, motion, [0.0, -90.0], &post, 4.99));
        assert!(!clear(&arm, motion, [0.0, -90.0], &post, 5.01));
    }

    #[test]
    fn a_slide_between_clear_ends_through_an_obstacle_is_not_proven() {
        let motion = AssemblyJointKind::Prismatic {
            axis: AssemblyJointAxis::new([1.0, 0.0, 0.0], [0.0; 3]),
            limits: None,
            position_mm: 0.0,
        };
        let drawer = block([0.0; 3], [100.0; 3]);
        let post = block([300.0, 0.0, 0.0], [320.0, 100.0, 100.0]);
        assert!(!clear(&drawer, motion, [0.0, 500.0], &post, 0.01));
        assert!(clear(&drawer, motion, [0.0, 198.0], &post, 1.99));
        // Alongside a wall 3 mm away for any length.
        let wall = block([-900.0, 103.0, 0.0], [900.0, 120.0, 100.0]);
        assert!(clear(&drawer, motion, [0.0, 500.0], &wall, 2.99));
    }
}
