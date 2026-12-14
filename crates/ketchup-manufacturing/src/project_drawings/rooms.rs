//! The rooms of a plan (permit roadmap WP-1.5): each a space the plan's cut walls
//! close, named by the designer with a point inside it, a number and a name, its
//! floor finish, clear height and free fields. Nothing is assumed of what a room
//! is: a living room, a shaft and a garage are found alike, as the face of the
//! plan's cut outlines (walls, and windows and doors, which close a room like its
//! wall from jamb to jamb) the point lies in.
//!
//! Its area and perimeter are those of that face, to the finished inner face of
//! whatever the plan cuts round it, across a window's or a door's reveal as along
//! the wall beside it; a column standing in it is a hole, and so is any part of
//! it with no floor under it, such as an opening in the slab its walls leave open to it. A room
//! whose point lies in a wall, in a space open to the outside, or in a space
//! another room names already is named as not measured, never left out unsaid,
//! and each space the walls close that no room names is named with its area.

use super::DIMENSION_TEXT_MM;
use super::floor_level::inside;
use ketchup_geometry::linalg::{cross2, dot2};
use ketchup_model::annotation::DecimalMark;
use ketchup_model::sheet_pdf::{Anchor, Page};
use ketchup_model::underlay::regions::{DEFAULT_JOIN_MM, Region, RegionError, find_regions};
use serde::{Deserialize, Serialize, Serializer};
use std::collections::BTreeMap;

/// How far inside a face, from the middle of one of its sides, the point that
/// tells air from material is taken, view millimetres: a sampling step finer
/// than [`DEFAULT_JOIN_MM`] (not a tolerance: a sampling step).
const INSIDE_MM: f64 = 0.1;
/// The least area of a space the walls close that is reported unnamed, square
/// view millimetres: a smaller one is a cavity in a wall (not a tolerance: the
/// floor of the narrowest room, 300 mm by 300 mm).
const SMALLEST_SPACE_MM2: f64 = 90_000.0;
/// How far under a storey's floor level its plan finds the floor a room stands
/// on, millimetres: a sampling depth just into the slab's top (not a
/// tolerance: a sampling step).
pub(super) const FLOOR_PROBE_MM: f64 = 1.0;
/// The height of a room's number on paper; its other lines are as high as a
/// dimension's text.
const NUMBER_TEXT_MM: f64 = 3.5;
/// The pitch of a label's lines, in their heights.
const LEADING: f64 = 1.6;

/// A room as the designer names it.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct Room {
    /// A point in the room, whole world millimetres: the plan of the storey its
    /// height lies in measures the space around its x and y.
    pub at_mm: [i32; 3],
    pub number: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub floor_finish: String,
    /// The clear height, floor to ceiling, whole millimetres.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clear_height_mm: Option<u32>,
    /// Further values by their captions, such as the room's use class.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fields: BTreeMap<String, String>,
}

impl Room {
    /// [`Self::at_mm`] in world millimetres.
    #[must_use]
    pub fn at(&self) -> [f64; 3] {
        self.at_mm.map(f64::from)
    }
}

/// A room as a plan measures it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MeasuredRoom {
    pub number: String,
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub floor_finish: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clear_height_mm: Option<u32>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub fields: BTreeMap<String, String>,
    /// Square metres to the hundredth.
    pub area_m2: f64,
    /// Its area unrounded, square view millimetres.
    #[serde(skip)]
    pub area_mm2: f64,
    /// Metres to the hundredth, round its holes too.
    pub perimeter_m: f64,
    /// Where its label stands, view millimetres.
    #[serde(skip)]
    pub at: [f64; 2],
}

/// Why a room is not measured.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case", tag = "reason")]
pub enum NotMeasured {
    /// Its point lies in what the plan cuts: a wall, a window or a door.
    InWall { number: String },
    /// Its point lies in no space the plan's walls close: outside, or in a
    /// space a gap in the walls opens to the outside.
    NotEnclosed { number: String },
    /// Its point lies in the space room `by` names already.
    SpaceNamedBy { number: String, by: String },
    /// The plan cuts more outlines than the search for its spaces takes, `why`.
    PlanNotSearched {
        number: String,
        #[serde(serialize_with = "written")]
        why: RegionError,
    },
}

impl NotMeasured {
    /// The room's number.
    #[must_use]
    pub fn number(&self) -> &str {
        match self {
            Self::InWall { number }
            | Self::NotEnclosed { number }
            | Self::SpaceNamedBy { number, .. }
            | Self::PlanNotSearched { number, .. } => number,
        }
    }
}

/// `error` as its message.
fn written<S: Serializer>(error: &RegionError, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_str(error)
}

/// A space the walls close that no room names.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct UnnamedSpace {
    /// A point inside it, view millimetres to the tenth.
    pub at: [f64; 2],
    /// Square metres to the hundredth.
    pub area_m2: f64,
    /// Its area unrounded, square view millimetres.
    #[serde(skip)]
    pub area_mm2: f64,
}

/// What a plan reads of its named rooms.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct PlanRooms {
    pub measured: Vec<MeasuredRoom>,
    pub not_measured: Vec<NotMeasured>,
    pub unnamed: Vec<UnnamedSpace>,
}

/// The rooms `rooms` (each with its point in view millimetres) in the spaces
/// the cut `walls` and the plan outlines of `openings` (closed loops, view mm)
/// close, in their order. With no room named every space is unnamed.
///
/// `floor` holds, solid by solid, the outlines of what the storey's floor is
/// cut from just under its level (see [`FLOOR_PROBE_MM`]): each space counts
/// only the part with floor under it, so an opening in the slab that a room's
/// walls do not close off is no part of its area. With
/// no `floor` the storey's floor is not modelled and each space counts whole.
pub(super) fn plan_rooms(
    walls: &[Vec<[f64; 2]>],
    openings: &[Vec<[f64; 2]>],
    floor: &[Vec<Vec<[f64; 2]>>],
    rooms: &[(&Room, [f64; 2])],
) -> PlanRooms {
    let mut plan = PlanRooms::default();
    let gaps = openings
        .iter()
        .map(|opening| wall_gap(walls, opening))
        .collect::<Vec<_>>();
    let solid = walls.iter().chain(&gaps).collect::<Vec<_>>();
    let in_material = |point: [f64; 2]| solid.iter().any(|points| inside(points, point));
    let segments = solid
        .iter()
        .flat_map(|points| {
            points
                .iter()
                .zip(points.iter().cycle().skip(1))
                .map(|(a, b)| [*a, *b])
        })
        .collect::<Vec<_>>();
    // Ends and crossings of the cut outlines as close as an underlay's are one point.
    let searched = find_regions(&segments, DEFAULT_JOIN_MM).and_then(|spaces| {
        let spaces = spaces
            .into_iter()
            .filter(|region| inner_point(region).is_some_and(|point| !in_material(point)))
            .collect::<Vec<_>>();
        let floored = floored_areas(&spaces, &segments, &in_material, floor)?;
        Ok((spaces, floored))
    });
    let (spaces, floored) = match searched {
        Ok(searched) => searched,
        Err(error) => {
            plan.not_measured = rooms
                .iter()
                .map(|(room, _)| NotMeasured::PlanNotSearched {
                    number: room.number.clone(),
                    why: error,
                })
                .collect();
            return plan;
        }
    };
    let mut named_by: Vec<Option<&str>> = vec![None; spaces.len()];
    for (room, at) in rooms {
        let number = room.number.clone();
        if in_material(*at) {
            plan.not_measured.push(NotMeasured::InWall { number });
            continue;
        }
        let Some(index) = spaces.iter().position(|space| space.contains(*at)) else {
            plan.not_measured.push(NotMeasured::NotEnclosed { number });
            continue;
        };
        if let Some(by) = named_by[index] {
            plan.not_measured.push(NotMeasured::SpaceNamedBy {
                number,
                by: by.to_owned(),
            });
            continue;
        }
        named_by[index] = Some(&room.number);
        plan.measured.push(MeasuredRoom {
            number,
            name: room.name.clone(),
            floor_finish: room.floor_finish.clone(),
            clear_height_mm: room.clear_height_mm,
            fields: room.fields.clone(),
            area_m2: square_metres(floored[index]),
            area_mm2: floored[index],
            perimeter_m: metres(perimeter(&spaces[index])),
            at: *at,
        });
    }
    plan.unnamed = spaces
        .iter()
        .zip(&floored)
        .zip(&named_by)
        .filter(|((_, area), named)| named.is_none() && **area >= SMALLEST_SPACE_MM2)
        .filter_map(|((space, area), _)| {
            inner_point(space).map(|at| UnnamedSpace {
                at: at.map(|value| (value * 10.0).round() / 10.0),
                area_m2: square_metres(*area),
                area_mm2: *area,
            })
        })
        .collect();
    plan
}

/// The area of each of `spaces` (found from the cut outlines `segments`) with
/// floor under it: the faces of those outlines and the `floor`'s together that
/// lie in it, out of material and in some solid of the floor. Each space's
/// whole area when no floor is modelled.
fn floored_areas(
    spaces: &[Region],
    segments: &[[[f64; 2]; 2]],
    in_material: &dyn Fn([f64; 2]) -> bool,
    floor: &[Vec<Vec<[f64; 2]>>],
) -> Result<Vec<f64>, RegionError> {
    if floor.is_empty() {
        return Ok(spaces.iter().map(|space| space.area_mm2).collect());
    }
    // In a solid's material where an odd number of its loops hold the point:
    // a hole cut through a slab is a loop inside its outline.
    let on_floor = |point: [f64; 2]| {
        floor
            .iter()
            .any(|loops| loops.iter().filter(|points| inside(points, point)).count() % 2 == 1)
    };
    let mut pieces = segments.to_vec();
    pieces.extend(floor.iter().flatten().flat_map(|points| {
        points
            .iter()
            .zip(points.iter().cycle().skip(1))
            .map(|(a, b)| [*a, *b])
    }));
    let mut areas = vec![0.0; spaces.len()];
    for piece in find_regions(&pieces, DEFAULT_JOIN_MM)? {
        let Some(point) = inner_point(&piece).filter(|point| !in_material(*point)) else {
            continue;
        };
        if !on_floor(point) {
            continue;
        }
        if let Some(index) = spaces.iter().position(|space| space.contains(point)) {
            areas[index] += piece.area_mm2;
        }
    }
    Ok(areas)
}

/// What `opening` (a window's or a door's plan outline) closes of the room: the
/// gap in its wall from jamb to jamb, as deep as the wall's faces of its jambs
/// reach, so the room ends at the wall's inner face across the opening as beside
/// it and the reveals are no part of it. The outline itself where no wall face
/// lies on the line of either of its ends.
fn wall_gap(walls: &[Vec<[f64; 2]>], opening: &[[f64; 2]]) -> Vec<[f64; 2]> {
    // Along the opening's longest side (its width), and across it.
    let Some(along) = opening
        .iter()
        .zip(opening.iter().cycle().skip(1))
        .map(|(a, b)| [b[0] - a[0], b[1] - a[1]])
        .max_by(|a, b| a[0].hypot(a[1]).total_cmp(&b[0].hypot(b[1])))
        .map(|[x, y]| [x / x.hypot(y), y / x.hypot(y)])
        .filter(|[x, y]| x.is_finite() && y.is_finite())
    else {
        return opening.to_vec();
    };
    let across = [-along[1], along[0]];
    let at = dot2;
    let range = |axis| {
        opening
            .iter()
            .fold([f64::INFINITY, f64::NEG_INFINITY], |[low, high], point| {
                let value = at(*point, axis);
                [low.min(value), high.max(value)]
            })
    };
    let ([u0, u1], [v0, v1]) = (range(along), range(across));
    // The wall faces lying across the line of each end, as far as they run on
    // from the opening without a break.
    let mut depth = [v0, v1];
    for end in [u0, u1] {
        let mut faces = walls
            .iter()
            .flat_map(|points| points.iter().zip(points.iter().cycle().skip(1)))
            .filter(|(a, b)| {
                (at(**a, along) - end).abs() <= DEFAULT_JOIN_MM
                    && (at(**b, along) - end).abs() <= DEFAULT_JOIN_MM
            })
            .map(|(a, b)| {
                let [p, q] = [at(*a, across), at(*b, across)];
                [p.min(q), p.max(q)]
            })
            .collect::<Vec<_>>();
        faces.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let mut reach = [v0, v1];
        // Grown downward from the opening, then upward, by each face that meets it.
        while let Some(index) = faces.iter().position(|face| {
            face[0] <= reach[1] + DEFAULT_JOIN_MM && face[1] >= reach[0] - DEFAULT_JOIN_MM
        }) {
            let face = faces.swap_remove(index);
            reach = [reach[0].min(face[0]), reach[1].max(face[1])];
        }
        depth = [depth[0].min(reach[0]), depth[1].max(reach[1])];
    }
    if depth[0] >= v0 && depth[1] <= v1 {
        return opening.to_vec();
    }
    let point = |u: f64, v: f64| [u * along[0] + v * across[0], u * along[1] + v * across[1]];
    let gap = vec![
        point(u0, depth[0]),
        point(u1, depth[0]),
        point(u1, depth[1]),
        point(u0, depth[1]),
    ];
    // Counter-clockwise, as the other outlines run.
    let doubled = gap
        .iter()
        .zip(gap.iter().cycle().skip(1))
        .map(|(a, b)| cross2(*a, *b))
        .sum::<f64>();
    if doubled < 0.0 {
        gap.into_iter().rev().collect()
    } else {
        gap
    }
}

/// Square millimetres as square metres to the hundredth, rounded from the
/// millimetres themselves: 7 695 000 mm² is 7.70 m², not 7.69.
fn square_metres(mm2: f64) -> f64 {
    (mm2 / 1e4).round() / 100.0
}

/// Millimetres as metres to the hundredth.
fn metres(mm: f64) -> f64 {
    (mm / 10.0).round() / 100.0
}

/// The length round `region`'s outline and its holes.
fn perimeter(region: &Region) -> f64 {
    std::iter::once(&region.outline)
        .chain(&region.holes)
        .flat_map(|ring| {
            ring.iter()
                .zip(ring.iter().cycle().skip(1))
                .map(|(a, b)| (b[0] - a[0]).hypot(b[1] - a[1]))
        })
        .sum()
}

/// A point just inside `region`, off the middle of one of its outline's sides,
/// the longest first; none when every such point falls in a hole.
fn inner_point(region: &Region) -> Option<[f64; 2]> {
    let ring = &region.outline;
    let mut sides = ring
        .iter()
        .zip(ring.iter().cycle().skip(1))
        .map(|(a, b)| (*a, *b, (b[0] - a[0]).hypot(b[1] - a[1])))
        .filter(|(.., length)| *length > 2.0 * INSIDE_MM)
        .collect::<Vec<_>>();
    sides.sort_by(|a, b| b.2.total_cmp(&a.2));
    // The outline runs counter-clockwise: its inside is on each side's left.
    sides
        .into_iter()
        .map(|(a, b, length)| {
            let left = [-(b[1] - a[1]) / length, (b[0] - a[0]) / length];
            [
                (a[0] + b[0]) / 2.0 + left[0] * INSIDE_MM,
                (a[1] + b[1]) / 2.0 + left[1] * INSIDE_MM,
            ]
        })
        .find(|point| region.contains(*point))
}

/// A room's area as its label and the table write it: "24,50 m²".
pub(super) fn area_text(area_m2: f64, separator: DecimalMark) -> String {
    format!("{} m²", separator.written(&format!("{area_m2:.2}")))
}

/// Writes each measured room's label centred on its point (`at` gives page
/// millimetres): its number, larger, then its name, its area and its floor
/// finish when it has one.
pub(super) fn draw_room_labels(
    page: &mut Page,
    rooms: &[MeasuredRoom],
    at: impl Fn([f64; 2]) -> [f64; 2],
    separator: DecimalMark,
) {
    for room in rooms {
        let mut lines = vec![room.name.clone(), area_text(room.area_m2, separator)];
        if !room.floor_finish.trim().is_empty() {
            lines.push(room.floor_finish.clone());
        }
        lines.retain(|line| !line.trim().is_empty());
        let pitch = DIMENSION_TEXT_MM * LEADING;
        let height = NUMBER_TEXT_MM + pitch * count(lines.len());
        let [x, y] = at(room.at);
        let mut baseline = y - height / 2.0 + NUMBER_TEXT_MM;
        page.text([x, baseline], &room.number, NUMBER_TEXT_MM, Anchor::Middle);
        for line in &lines {
            baseline += pitch;
            page.text([x, baseline], line, DIMENSION_TEXT_MM, Anchor::Middle);
        }
    }
}

/// A label's few lines as a number of lines.
fn count(lines: usize) -> f64 {
    f64::from(u32::try_from(lines).unwrap_or(u32::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    type Loops = Vec<Vec<[f64; 2]>>;

    fn rect([x0, y0]: [f64; 2], [x1, y1]: [f64; 2]) -> Vec<[f64; 2]> {
        vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
    }

    /// Two rooms, 3000 by 3400 and 2300 by 3400 clear, 300 mm outer walls and a
    /// 100 mm partition with a door 900 mm wide; the door's leaf is the
    /// opening, its outline across the partition.
    fn house() -> (Loops, Loops) {
        let walls = vec![
            rect([0.0, 0.0], [6000.0, 300.0]),
            rect([0.0, 3700.0], [6000.0, 4000.0]),
            rect([0.0, 300.0], [300.0, 3700.0]),
            rect([5700.0, 300.0], [6000.0, 3700.0]),
            rect([3300.0, 300.0], [3400.0, 1500.0]),
            rect([3300.0, 2400.0], [3400.0, 3700.0]),
        ];
        let openings = vec![rect([3300.0, 1500.0], [3400.0, 2400.0])];
        (walls, openings)
    }

    fn room(number: &str, name: &str) -> Room {
        Room {
            number: number.to_owned(),
            name: name.to_owned(),
            ..Room::default()
        }
    }

    #[test]
    fn each_named_room_measures_its_space_to_the_wall_faces_and_the_door_closes_it() {
        let (walls, openings) = house();
        let (living, kitchen) = (room("1.01", "Living room"), room("1.02", "Kitchen"));
        let plan = plan_rooms(
            &walls,
            &openings,
            &[],
            &[(&living, [1000.0, 1000.0]), (&kitchen, [4500.0, 2000.0])],
        );
        let measured = plan
            .measured
            .iter()
            .map(|room| (room.number.as_str(), room.area_m2, room.perimeter_m))
            .collect::<Vec<_>>();
        assert_eq!(
            measured,
            [("1.01", 10.2, 12.8), ("1.02", 7.82, 11.4)],
            "{plan:?}"
        );
        assert!(
            plan.not_measured.is_empty() && plan.unnamed.is_empty(),
            "{plan:?}"
        );
    }

    /// The tiny house measured its room 0.19 m² larger than the floor inside its walls:
    /// each window's frame, thinner than its wall, left the reveals in the room. A room
    /// ends at the inner face of the wall, across a window or a door as beside it.
    #[test]
    fn a_window_thinner_than_its_wall_leaves_its_reveal_out_of_the_room() {
        let (mut walls, mut openings) = house();
        // The south wall with a 1000 mm window in it, its frame 100 mm deep in the
        // middle of the 300 mm wall; a turned house measures the same.
        walls[0] = rect([0.0, 0.0], [1000.0, 300.0]);
        walls.push(rect([2000.0, 0.0], [6000.0, 300.0]));
        openings.push(rect([1000.0, 100.0], [2000.0, 200.0]));
        let living = room("1.01", "Living room");
        let plan = plan_rooms(&walls, &openings, &[], &[(&living, [1500.0, 1000.0])]);
        assert_eq!(
            (plan.measured[0].area_m2, plan.measured[0].perimeter_m),
            (10.2, 12.8),
            "{plan:?}"
        );
        let angle = 0.3_f64;
        let turn = |loops: &Loops| -> Loops {
            loops
                .iter()
                .map(|points| points.iter().map(|point| turned(*point, angle)).collect())
                .collect()
        };
        let plan = plan_rooms(
            &turn(&walls),
            &turn(&openings),
            &[],
            &[(&living, turned([1500.0, 1000.0], angle))],
        );
        assert_eq!(
            (plan.measured[0].area_m2, plan.measured[0].perimeter_m),
            (10.2, 12.8),
            "{plan:?}"
        );
    }

    fn turned([x, y]: [f64; 2], angle: f64) -> [f64; 2] {
        let (sin, cos) = angle.sin_cos();
        [x * cos - y * sin, x * sin + y * cos]
    }

    #[test]
    fn a_column_in_a_room_is_a_hole_of_its_floor() {
        let (mut walls, openings) = house();
        walls.push(rect([1000.0, 1000.0], [1300.0, 1300.0]));
        let living = room("1.01", "Living room");
        let plan = plan_rooms(&walls, &openings, &[], &[(&living, [600.0, 600.0])]);
        assert_eq!(plan.measured[0].area_m2, 10.11, "{plan:?}");
        assert_eq!(plan.measured[0].perimeter_m, 14.0, "{plan:?}");
    }

    /// The tiny house's loft counted the opening in its floor as floor: the railings
    /// fence it on three sides and leave the fourth open to the loft, so the
    /// opening was part of the loft's space (capability review run 1645). A room
    /// counts only the floor under it.
    #[test]
    fn an_opening_in_the_slab_open_to_the_room_is_no_part_of_its_floor() {
        let (mut walls, openings) = house();
        // Railings 40 mm thick round a 1000 by 800 opening, its east side open.
        walls.push(rect([1000.0, 960.0], [2000.0, 1000.0]));
        walls.push(rect([1000.0, 1800.0], [2000.0, 1840.0]));
        walls.push(rect([960.0, 960.0], [1000.0, 1840.0]));
        let slab = vec![
            rect([0.0, 0.0], [6000.0, 4000.0]),
            rect([1000.0, 1000.0], [2000.0, 1800.0]),
        ];
        let (living, kitchen) = (room("1.01", "Living room"), room("1.02", "Kitchen"));
        let named = [(&living, [600.0, 600.0]), (&kitchen, [4500.0, 2000.0])];
        let areas = |floor: &[Loops]| {
            let plan = plan_rooms(&walls, &openings, floor, &named);
            assert!(plan.not_measured.is_empty(), "{plan:?}");
            plan.measured
                .iter()
                .map(|room| room.area_m2)
                .collect::<Vec<_>>()
        };
        // 10.20 m² less the railings' 0.12 m² and the opening's 0.80 m².
        assert_eq!(areas(&[slab]), [9.28, 7.82]);
        // A storey whose floor is not modelled counts its spaces whole.
        assert_eq!(areas(&[]), [10.08, 7.82]);
    }

    #[test]
    fn a_room_in_a_wall_outside_or_in_a_named_space_is_named_not_measured() {
        let (walls, openings) = house();
        let rooms = [
            room("1.01", "Living room"),
            room("1.02", "Wall"),
            room("1.03", "Garden"),
            room("1.04", "Sofa corner"),
        ];
        let at = [
            [1000.0, 1000.0],
            [150.0, 1000.0],
            [-2000.0, 1000.0],
            [2000.0, 3000.0],
        ];
        let named = rooms.iter().zip(at).collect::<Vec<_>>();
        let plan = plan_rooms(&walls, &openings, &[], &named);
        assert_eq!(plan.measured.len(), 1);
        assert_eq!(
            plan.not_measured,
            [
                NotMeasured::InWall {
                    number: "1.02".to_owned()
                },
                NotMeasured::NotEnclosed {
                    number: "1.03".to_owned()
                },
                NotMeasured::SpaceNamedBy {
                    number: "1.04".to_owned(),
                    by: "1.01".to_owned()
                },
            ]
        );
        // The kitchen no room names is named with its area.
        assert_eq!(plan.unnamed.len(), 1, "{plan:?}");
        assert_eq!(plan.unnamed[0].area_m2, 7.82);
        assert!(plan.unnamed[0].at[0] > 3400.0 && plan.unnamed[0].at[0] < 5700.0);
    }

    /// A plan no room is named on still reads the floor its walls close, as
    /// unnamed spaces, so the usable floor area does not lose it.
    #[test]
    fn a_plan_with_no_room_named_reads_every_space_unnamed() {
        let (walls, openings) = house();
        let plan = plan_rooms(&walls, &openings, &[], &[]);
        assert!(plan.measured.is_empty() && plan.not_measured.is_empty());
        assert_eq!(plan.unnamed.len(), 2, "{plan:?}");
        let named = room("1.01", "Living room");
        let living = plan_rooms(&walls, &openings, &[], &[(&named, [1000.0, 1000.0])]);
        let enclosed = |plan: &PlanRooms| {
            plan.measured.iter().map(|room| room.area_mm2).sum::<f64>()
                + plan.unnamed.iter().map(|space| space.area_mm2).sum::<f64>()
        };
        assert!((enclosed(&plan) - enclosed(&living)).abs() < 1.0);
    }

    #[test]
    fn a_gap_in_the_walls_opens_a_room_to_the_outside() {
        let (mut walls, openings) = house();
        walls.remove(2);
        walls.push(rect([0.0, 300.0], [300.0, 1500.0]));
        walls.push(rect([0.0, 2400.0], [300.0, 3700.0]));
        let living = room("1.01", "Living room");
        let plan = plan_rooms(&walls, &openings, &[], &[(&living, [1000.0, 1000.0])]);
        assert_eq!(
            plan.not_measured,
            [NotMeasured::NotEnclosed {
                number: "1.01".to_owned()
            }]
        );
    }

    #[test]
    fn a_turned_room_measures_the_same() {
        let (walls, openings) = house();
        let angle = 30_f64.to_radians();
        let turn = |loops: &Loops| -> Loops {
            loops
                .iter()
                .map(|points| {
                    points
                        .iter()
                        .map(|[x, y]| {
                            [
                                x * angle.cos() - y * angle.sin(),
                                x * angle.sin() + y * angle.cos(),
                            ]
                        })
                        .collect()
                })
                .collect()
        };
        let [x, y] = [4500.0, 2000.0];
        let at = [
            x * angle.cos() - y * angle.sin(),
            x * angle.sin() + y * angle.cos(),
        ];
        let kitchen = room("1.02", "Kitchen");
        let plan = plan_rooms(&turn(&walls), &turn(&openings), &[], &[(&kitchen, at)]);
        assert_eq!(
            (plan.measured[0].area_m2, plan.measured[0].perimeter_m),
            (7.82, 11.4)
        );
    }

    #[test]
    fn a_label_writes_the_number_name_area_and_finish_centred_on_its_point() {
        let mut page = Page {
            size_mm: [420.0, 297.0],
            marks: Vec::new(),
        };
        let rooms = [MeasuredRoom {
            number: "1.01".to_owned(),
            name: "Obývacia izba".to_owned(),
            floor_finish: "dlažba".to_owned(),
            clear_height_mm: Some(2600),
            fields: BTreeMap::new(),
            area_m2: 24.5,
            area_mm2: 24.5e6,
            perimeter_m: 20.0,
            at: [100.0, 100.0],
        }];
        draw_room_labels(&mut page, &rooms, |point| point, DecimalMark::Comma);
        assert_eq!(
            page.texts().collect::<Vec<_>>(),
            ["1.01", "Obývacia izba", "24,50 m²", "dlažba"]
        );
        assert!(page.printed_as_question_mark().is_empty());
    }
}
