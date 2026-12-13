//! The dimension chains outside each side of a plan (permit roadmap WP-1.3),
//! from the walls the plan cuts and the openings in them: nearest the plan
//! the openings, their jambs and the corners of the facade; then the corners
//! and offsets of the walls; outermost the overall size.
//!
//! A side sees the walls' silhouette: along it, the cut edge nearest the
//! outside. The facade turns where that silhouette steps in or out. An opening
//! faces the side when no wall stands between it and the outside; its gap in
//! the wall is bridged for the wall chain. Each side is read in its own
//! coordinates, along it (`u`) and inward (`d`), so one reading serves all four
//! sides and walls at any angle.

/// Positions closer than this along a side are one.
const SAME_MM: f64 = 1.0;
/// A step of the silhouette shallower than this is no offset.
const STEP_MM: f64 = 1.0;

/// A side of a plan view, in the view's coordinates (`y` up).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Side {
    Bottom,
    Right,
    Top,
    Left,
}

impl Side {
    pub(super) const ALL: [Self; 4] = [Self::Bottom, Self::Right, Self::Top, Self::Left];

    /// `point` along the side and inward from it.
    fn local(self, [x, y]: [f64; 2]) -> [f64; 2] {
        match self {
            Self::Bottom => [x, y],
            Self::Top => [x, -y],
            Self::Left => [y, x],
            Self::Right => [y, -x],
        }
    }
}

/// The chains of one side, nearest the plan first: positions along the side
/// (view `x` for the bottom and top, `y` for the left and right), ascending.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct SideChains {
    pub openings: Vec<f64>,
    pub walls: Vec<f64>,
    pub overall: [f64; 2],
}

/// One stretch of the silhouette between two positions where an edge ends:
/// the depth of the nearest edge at either end, none where no edge is.
#[derive(Clone, Copy, Debug)]
struct Stretch {
    from: f64,
    to: f64,
    depth: Option<[f64; 2]>,
}

/// The chains of `side` for the cut `walls` (closed loops) and the plan
/// rectangles of the `openings` (least and greatest corner); none when no
/// wall is cut.
pub(super) fn side_chains(
    walls: &[Vec<[f64; 2]>],
    openings: &[[[f64; 2]; 2]],
    side: Side,
) -> Option<SideChains> {
    let edges = walls
        .iter()
        .flat_map(|points| {
            points
                .iter()
                .zip(points.iter().cycle().skip(1))
                .map(|(a, b)| [side.local(*a), side.local(*b)])
        })
        .collect::<Vec<_>>();
    let stretches = silhouette(&edges);
    let first = stretches.iter().find(|stretch| stretch.depth.is_some())?.from;
    let last = stretches.iter().rev().find(|stretch| stretch.depth.is_some())?.to;
    let facing = openings
        .iter()
        .filter_map(|[low, high]| {
            let corners = [*low, [low[0], high[1]], *high, [high[0], low[1]]].map(|corner| side.local(corner));
            let along = |pick: fn(f64, f64) -> f64| {
                corners.iter().map(|[u, _]| *u).fold(corners[0][0], pick)
            };
            let outer = corners.iter().map(|[_, d]| *d).fold(f64::INFINITY, f64::min);
            let [from, to] = [along(f64::min), along(f64::max)];
            let middle = f64::midpoint(from, to);
            let wall_before = depth_at(&stretches, middle).is_some_and(|depth| depth < outer - STEP_MM);
            (!wall_before && to - from > SAME_MM).then_some([from.max(first), to.min(last)])
        })
        .collect::<Vec<_>>();
    // The silhouette with the gaps of the facing openings bridged.
    let bridged = stretches
        .iter()
        .filter(|stretch| {
            let middle = f64::midpoint(stretch.from, stretch.to);
            !facing.iter().any(|[from, to]| (*from..=*to).contains(&middle))
        })
        .collect::<Vec<_>>();
    let mut walls_chain = vec![first, last];
    for pair in bridged.windows(2) {
        let [before, after] = [pair[0], pair[1]];
        match (before.depth, after.depth) {
            (Some([_, end]), Some([start, _])) if (end - start).abs() <= STEP_MM => {}
            (None, None) => {}
            // A step, or the end of a wall: where the earlier stretch ends, and
            // where the later begins when an opening's gap lies between.
            _ => walls_chain.extend([before.to, after.from]),
        }
    }
    let walls_chain = distinct(walls_chain, first, last);
    let openings_chain = distinct(
        walls_chain
            .iter()
            .copied()
            .chain(facing.iter().flatten().copied())
            .collect(),
        first,
        last,
    );
    Some(SideChains {
        openings: openings_chain,
        walls: walls_chain,
        overall: [first, last],
    })
}

/// The nearest edge between each two positions where an edge ends.
fn silhouette(edges: &[[[f64; 2]; 2]]) -> Vec<Stretch> {
    let mut ends = edges.iter().flatten().map(|[u, _]| *u).collect::<Vec<_>>();
    ends.sort_by(f64::total_cmp);
    ends.dedup_by(|later, earlier| *later - *earlier < SAME_MM / 2.0);
    ends.windows(2)
        .map(|pair| {
            let [from, to] = [pair[0], pair[1]];
            let middle = f64::midpoint(from, to);
            let depth = edges
                .iter()
                .filter(|[a, b]| a[0].min(b[0]) <= middle && middle <= a[0].max(b[0]))
                .filter(|[a, b]| (b[0] - a[0]).abs() > f64::EPSILON)
                .map(|[a, b]| {
                    let at = |u: f64| a[1] + (b[1] - a[1]) * (u - a[0]) / (b[0] - a[0]);
                    [at(from), at(middle), at(to)]
                })
                .min_by(|one, other| one[1].total_cmp(&other[1]))
                .map(|[start, _, end]| [start, end]);
            Stretch { from, to, depth }
        })
        .collect()
}

/// The depth of the silhouette at `u`, none where no wall is.
fn depth_at(stretches: &[Stretch], u: f64) -> Option<f64> {
    let stretch = stretches
        .iter()
        .find(|stretch| stretch.from <= u && u <= stretch.to)?;
    let [start, end] = stretch.depth?;
    let share = (u - stretch.from) / (stretch.to - stretch.from).max(f64::EPSILON);
    Some(start + (end - start) * share)
}

/// `positions` from `first` to `last`, ascending, those within [`SAME_MM`] one.
fn distinct(mut positions: Vec<f64>, first: f64, last: f64) -> Vec<f64> {
    positions.retain(|position| (first - SAME_MM..=last + SAME_MM).contains(position));
    positions.sort_by(f64::total_cmp);
    positions.dedup_by(|later, earlier| *later - *earlier < SAME_MM);
    if let Some(end) = positions.last_mut() {
        *end = end.max(last);
    }
    positions
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect([x0, y0]: [f64; 2], [x1, y1]: [f64; 2]) -> Vec<[f64; 2]> {
        vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
    }

    /// A 6 × 4 m room of 300 mm walls, a 1.2 m window in the south wall from
    /// 1 m: its wall is cut in two beside the window.
    fn room() -> (Vec<Vec<[f64; 2]>>, Vec<[[f64; 2]; 2]>) {
        let walls = vec![
            rect([0.0, 0.0], [1000.0, 300.0]),
            rect([2200.0, 0.0], [6000.0, 300.0]),
            rect([0.0, 3700.0], [6000.0, 4000.0]),
            rect([0.0, 300.0], [300.0, 3700.0]),
            rect([5700.0, 300.0], [6000.0, 3700.0]),
        ];
        (walls, vec![[[1000.0, 100.0], [2200.0, 200.0]]])
    }

    #[test]
    fn the_wall_with_a_window_measures_its_jambs_and_the_others_only_the_corners() {
        let (walls, openings) = room();
        let south = side_chains(&walls, &openings, Side::Bottom).unwrap();
        assert_eq!(south.overall, [0.0, 6000.0]);
        assert_eq!(south.walls, [0.0, 6000.0]);
        assert_eq!(south.openings, [0.0, 1000.0, 2200.0, 6000.0]);
        // Seen from the north the window stands behind the south wall.
        let north = side_chains(&walls, &openings, Side::Top).unwrap();
        assert_eq!(north.openings, [0.0, 6000.0]);
        let west = side_chains(&walls, &openings, Side::Left).unwrap();
        assert_eq!(west.overall, [0.0, 4000.0]);
        assert_eq!(west.openings, [0.0, 4000.0]);
    }

    /// The south facade steps back 1 m from 3 m on: the wall chain measures
    /// the step, the overall chain does not.
    #[test]
    fn an_offset_of_the_facade_is_a_point_of_the_wall_chain() {
        let walls = vec![
            rect([0.0, 0.0], [3000.0, 300.0]),
            rect([2700.0, 300.0], [3000.0, 1000.0]),
            rect([3000.0, 1000.0], [6000.0, 1300.0]),
        ];
        let south = side_chains(&walls, &[], Side::Bottom).unwrap();
        assert_eq!(south.walls, [0.0, 3000.0, 6000.0]);
        assert_eq!(south.overall, [0.0, 6000.0]);
        assert_eq!(south.openings, south.walls);
    }

    /// A wall at an angle is one stretch of the facade, not a step at each of
    /// the edges behind it.
    #[test]
    fn a_slanted_wall_is_one_stretch() {
        let walls = vec![
            vec![[0.0, 0.0], [4000.0, 1000.0], [4000.0, 1300.0], [0.0, 300.0]],
            rect([1000.0, 2000.0], [3000.0, 2300.0]),
        ];
        let south = side_chains(&walls, &[], Side::Bottom).unwrap();
        assert_eq!(south.walls, [0.0, 4000.0]);
    }

    #[test]
    fn a_plan_without_walls_has_no_chains() {
        assert!(side_chains(&[], &[], Side::Right).is_none());
    }
}
