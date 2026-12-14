//! The build-ups the sections cut (permit roadmap WP-1.7): layers of the model lying face to
//! face, each cut as a long strip, read across from the outside in, each with its material
//! and thickness. A sheet tags each build-up S1, S2, … once; each section that cuts it draws
//! a leader from its outer face across its layers to the tag, and the legend lists its
//! layers under the tag. The layers are the model's solids as they are cut, so a wall the
//! program builds in two parts reads as one.

use std::collections::BTreeMap;

use ketchup_geometry::linalg::dot2;
use ketchup_model::annotation::DecimalMark;
use ketchup_model::sheet_pdf::{Mark, Page, Stroke};
use ketchup_model::tolerance::{CONTACT_FIT_MM, STRAIGHT_VIEW_ANGLE_RAD};
use serde::Serialize;

use super::{DrawingSolid, DrawnView, NamedHatch, ProjectView};

/// A cut at least this many times as long as it is thick is a layer.
// not a tolerance: the shape of a layer's cut.
const LAYER_ASPECT: f64 = 3.0;
/// The share of its bounding strip a layer's cut fills at least.
// not a tolerance: the shape of a layer's cut.
const LAYER_FILL: f64 = 0.9;
/// How far past the inner face a leader runs to its tag, on paper.
const LEADER_MM: f64 = 8.0;
/// The dot a leader starts with on the outer face, on paper.
// not a tolerance: the size of a dot printed on the sheet.
const DOT_MM: f64 = 0.6;

/// One layer of a build-up.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BuildUpLayer {
    /// The materials of the solids it is cut from, as the framing members and the insulation between them.
    pub material: String,
    pub thickness_mm: f64,
    #[serde(skip)]
    pub hatch: Option<NamedHatch>,
}

/// A build-up a sheet's sections cut and the tag they call it out by.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BuildUp {
    pub tag: String,
    /// From the outside in: a wall from its outer face, one lying flat or sloped from its top.
    pub layers: Vec<BuildUpLayer>,
}

impl BuildUp {
    #[must_use]
    pub fn thickness_mm(&self) -> f64 {
        self.layers.iter().map(|layer| layer.thickness_mm).sum()
    }
}

/// A leader across a build-up a view cuts: from `outer` on its outer face (view mm) in
/// along `inward` across `thickness_mm`, and on to the tag.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Callout {
    pub tag: String,
    pub outer: [f64; 2],
    pub inward: [f64; 2],
    pub thickness_mm: f64,
}

/// One cut loop that is a layer: its long direction (pointing up or right) and its points.
struct Strip<'a> {
    along: [f64; 2],
    points: &'a [[f64; 2]],
    material: &'a str,
    hatch: Option<&'a NamedHatch>,
}

/// The extent of `points` along `axis`.
fn span(points: &[[f64; 2]], axis: [f64; 2]) -> [f64; 2] {
    points
        .iter()
        .fold([f64::INFINITY, f64::NEG_INFINITY], |[low, high], point| {
            let at = dot2(*point, axis);
            [low.min(at), high.max(at)]
        })
}

fn area(points: &[[f64; 2]]) -> f64 {
    let mut twice = 0.0;
    for (index, a) in points.iter().enumerate() {
        let b = points[(index + 1) % points.len()];
        twice += a[0] * b[1] - b[0] * a[1];
    }
    (twice / 2.0).abs()
}

/// `points` as a layer: a strip along its longest side, long and filled.
fn strip<'a>(points: &'a [[f64; 2]], solid: &'a DrawingSolid) -> Option<Strip<'a>> {
    let longest = (0..points.len())
        .map(|index| {
            let [a, b] = [points[index], points[(index + 1) % points.len()]];
            [b[0] - a[0], b[1] - a[1]]
        })
        .max_by(|a, b| a[0].hypot(a[1]).total_cmp(&b[0].hypot(b[1])))?;
    let length = longest[0].hypot(longest[1]);
    if length <= CONTACT_FIT_MM {
        return None;
    }
    let mut along = [longest[0] / length, longest[1] / length];
    if along[1] < 0.0 || (along[1] == 0.0 && along[0] < 0.0) {
        along = [-along[0], -along[1]];
    }
    let across = [-along[1], along[0]];
    let [low, high] = span(points, along);
    let [inner, outer] = span(points, across);
    let (long, thick) = (high - low, outer - inner);
    (thick > CONTACT_FIT_MM
        && long >= LAYER_ASPECT * thick
        && area(points) >= LAYER_FILL * long * thick)
        .then(|| Strip {
            along,
            points,
            material: solid.material.as_deref().unwrap_or(&solid.name),
            hatch: solid.hatch.as_ref(),
        })
}

fn root(parent: &mut [usize], mut index: usize) -> usize {
    while parent[index] != index {
        parent[index] = parent[parent[index]];
        index = parent[index];
    }
    index
}

/// Whether `a` and `b` lie face to face across `across` (or side by side in one layer) and
/// run past each other along `along`.
fn touching(a: &Strip, b: &Strip, along: [f64; 2], across: [f64; 2]) -> bool {
    let [a_low, a_high] = span(a.points, across);
    let [b_low, b_high] = span(b.points, across);
    let [a_from, a_to] = span(a.points, along);
    let [b_from, b_to] = span(b.points, along);
    let overlap = a_to.min(b_to) - a_from.max(b_from);
    let face_to_face =
        (a_high - b_low).abs() <= CONTACT_FIT_MM || (b_high - a_low).abs() <= CONTACT_FIT_MM;
    let one_layer =
        (a_low - b_low).abs() <= CONTACT_FIT_MM && (a_high - b_high).abs() <= CONTACT_FIT_MM;
    (face_to_face && overlap > CONTACT_FIT_MM) || (one_layer && overlap >= -CONTACT_FIT_MM)
}

/// The intervals both `a` and `b` cover.
fn common(a: &[[f64; 2]], b: &[[f64; 2]]) -> Vec<[f64; 2]> {
    a.iter()
        .flat_map(|x| {
            b.iter().filter_map(move |y| {
                let both = [x[0].max(y[0]), x[1].min(y[1])];
                (both[1] - both[0] > CONTACT_FIT_MM).then_some(both)
            })
        })
        .collect()
}

/// A build-up a view cuts: its layers from the outside in, the point on its outer face
/// where a leader across all of them starts, and the direction in.
struct Found {
    layers: Vec<BuildUpLayer>,
    outer: [f64; 2],
    inward: [f64; 2],
}

/// A layer of a stack: its low and high side across it, and the strips it is cut as.
type Layer = (f64, f64, Vec<usize>);

/// The layers of `members` (indices into `strips`, parallel to `along`) from the low side
/// of `across` up, and where along all of them a line across meets each: `None` when they
/// are no clean stack, a layer overlapping another or a gap between two.
fn stack(
    strips: &[Strip],
    members: &[usize],
    along: [f64; 2],
    across: [f64; 2],
) -> Option<(Vec<Layer>, f64)> {
    let mut sorted = members
        .iter()
        .map(|&index| (span(strips[index].points, across), index))
        .collect::<Vec<_>>();
    sorted.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]));
    let mut layers: Vec<Layer> = Vec::new();
    for ([low, high], index) in sorted {
        match layers.last_mut() {
            Some((from, to, members))
                if (low - *from).abs() <= CONTACT_FIT_MM
                    && (high - *to).abs() <= CONTACT_FIT_MM =>
            {
                members.push(index);
            }
            Some((_, to, _)) if (low - *to).abs() > CONTACT_FIT_MM => return None,
            _ => layers.push((low, high, vec![index])),
        }
    }
    if layers.len() < 2 {
        return None;
    }
    let covered = |members: &[usize]| {
        members
            .iter()
            .map(|&index| span(strips[index].points, along))
            .collect::<Vec<_>>()
    };
    let mut through = covered(&layers[0].2);
    for layer in &layers[1..] {
        through = common(&through, &covered(&layer.2));
    }
    let widest = through
        .into_iter()
        .max_by(|a, b| (a[1] - a[0]).total_cmp(&(b[1] - b[0])))?;
    Some((layers, f64::midpoint(widest[0], widest[1])))
}

/// The build-ups `view` cuts, of the solids `solids` its cuts are of, the leftmost first.
fn found(view: &DrawnView, solids: &[DrawingSolid]) -> Vec<Found> {
    let Some((low, high)) = view.solids else {
        return Vec::new();
    };
    let centre = [
        f64::midpoint(low[0], high[0]),
        f64::midpoint(low[1], high[1]),
    ];
    let strips = view
        .cuts
        .iter()
        .zip(&view.cut_solids)
        .flat_map(|((loops, ..), &index)| {
            loops
                .iter()
                .filter_map(move |points| strip(points, &solids[index]))
        })
        .collect::<Vec<_>>();
    let mut parent = (0..strips.len()).collect::<Vec<_>>();
    for a in 0..strips.len() {
        for b in a + 1..strips.len() {
            let along = strips[a].along;
            let turned = along[0] * strips[b].along[1] - along[1] * strips[b].along[0];
            if turned.abs() <= STRAIGHT_VIEW_ANGLE_RAD
                && touching(&strips[a], &strips[b], along, [-along[1], along[0]])
            {
                let (ra, rb) = (root(&mut parent, a), root(&mut parent, b));
                parent[ra] = rb;
            }
        }
    }
    let mut groups = BTreeMap::<usize, Vec<usize>>::new();
    for index in 0..strips.len() {
        groups
            .entry(root(&mut parent, index))
            .or_default()
            .push(index);
    }
    let mut found = groups
        .into_values()
        .filter_map(|members| {
            let along = strips[members[0]].along;
            let across = [-along[1], along[0]];
            let (mut layers, at) = stack(&strips, &members, along, across)?;
            let (inner, outer) = (layers[0].0, layers[layers.len() - 1].1);
            // One lying flat or sloped reads from its top, a wall from the face away from the
            // middle of the view.
            let top_first = if across[1].abs() > across[0].abs() {
                across[1] > 0.0
            } else {
                f64::midpoint(inner, outer) > dot2(centre, across)
            };
            let outer_at = if top_first {
                layers.reverse();
                outer
            } else {
                inner
            };
            let sign = if top_first { -1.0 } else { 1.0 };
            let layers = layers
                .into_iter()
                .map(|(low, high, members)| {
                    let mut materials: Vec<&str> = Vec::new();
                    for &index in &members {
                        if !materials.contains(&strips[index].material) {
                            materials.push(strips[index].material);
                        }
                    }
                    BuildUpLayer {
                        material: materials.join(", "),
                        thickness_mm: ((high - low) * 10.0).round() / 10.0,
                        hatch: members
                            .iter()
                            .find_map(|&index| strips[index].hatch.cloned()),
                    }
                })
                .collect();
            Some(Found {
                layers,
                outer: [
                    along[0] * at + across[0] * outer_at,
                    along[1] * at + across[1] * outer_at,
                ],
                inward: [across[0] * sign, across[1] * sign],
            })
        })
        .collect::<Vec<_>>();
    found.sort_by(|a, b| {
        a.outer[0]
            .total_cmp(&b.outer[0])
            .then(b.outer[1].total_cmp(&a.outer[1]))
    });
    found
}

/// What tells two build-ups apart: their layers' materials and thicknesses in order.
fn key(layers: &[BuildUpLayer]) -> Vec<(String, String)> {
    layers
        .iter()
        .map(|layer| (layer.material.clone(), format!("{:.1}", layer.thickness_mm)))
        .collect()
}

/// Tags the build-ups the sections among `views` cut, S1, S2, … in the order they first
/// come, gives each section a callout of each it cuts, and returns them.
pub(super) fn tag_buildups(views: &mut [DrawnView], solids: &[DrawingSolid]) -> Vec<BuildUp> {
    let mut tagged: Vec<BuildUp> = Vec::new();
    for view in views.iter_mut().filter(|view| {
        matches!(
            view.view,
            ProjectView::LongitudinalSection | ProjectView::CrossSection
        )
    }) {
        let mut callouts: Vec<Callout> = Vec::new();
        for found in found(view, solids) {
            let index = tagged
                .iter()
                .position(|buildup| key(&buildup.layers) == key(&found.layers))
                .unwrap_or_else(|| {
                    tagged.push(BuildUp {
                        tag: format!("S{}", tagged.len() + 1),
                        layers: found.layers.clone(),
                    });
                    tagged.len() - 1
                });
            let tag = &tagged[index].tag;
            if callouts.iter().all(|callout| callout.tag != *tag) {
                callouts.push(Callout {
                    tag: tag.clone(),
                    outer: found.outer,
                    inward: found.inward,
                    thickness_mm: tagged[index].thickness_mm(),
                });
            }
        }
        view.callouts = callouts;
    }
    tagged
}

/// A thickness as a callout writes it: whole millimetres plain, else to a tenth.
pub(super) fn thickness_text(mm: f64, separator: DecimalMark) -> String {
    let tenths = format!("{mm:.1}");
    let text = tenths.strip_suffix(".0").unwrap_or(&tenths);
    separator.written(text)
}

/// Draws `callout` on `page` with its view's point `at` on paper and its 1:`scale`: a dot
/// on the outer face, a leader in across the build-up and past it, and the boxed tag.
pub(super) fn draw_callout(
    page: &mut Page,
    callout: &Callout,
    at: impl Fn([f64; 2]) -> [f64; 2],
    scale: f64,
    stroke: &Stroke,
    painted: bool,
) {
    let start = at(callout.outer);
    // Paper y runs down.
    let inward = [callout.inward[0], -callout.inward[1]];
    let reach = callout.thickness_mm / scale + LEADER_MM;
    let end = [start[0] + inward[0] * reach, start[1] + inward[1] * reach];
    page.line(vec![start, end], stroke.clone());
    let dot = (0..8_u8)
        .map(|corner| {
            let angle = f64::from(corner) * std::f64::consts::FRAC_PI_4;
            [
                start[0] + DOT_MM / 2.0 * angle.cos(),
                start[1] + DOT_MM / 2.0 * angle.sin(),
            ]
        })
        .collect();
    page.marks.push(Mark::Fill {
        loops: vec![dot],
        color: stroke.color,
        outline: None,
    });
    let half = super::openings::mark_half(&callout.tag);
    let out = [inward[0].abs(), inward[1].abs()];
    let to_edge = if out[0] * half[1] > out[1] * half[0] {
        half[0] / out[0]
    } else {
        half[1] / out[1]
    };
    let centre = [end[0] + inward[0] * to_edge, end[1] + inward[1] * to_edge];
    super::openings::draw_mark(page, centre, &callout.tag, painted);
}
