//! What Kečup draws into an underlay's drawing and how it moves what is there: shapes added
//! on a layer, copies of objects and objects moved, turned or mirrored. The edits keep only
//! the shapes and the maps ([`super::edits::UnderlayEdits`]); here they become lines, texts
//! and fills of the drawing with objects of their own, as the read ones have.

use super::angular_dimension::AngularDimension;
use super::dimension::{DimensionDrawing, LinearDimension};
use super::elevation_mark::ElevationMark;
use super::leader::Leader;
use super::objects::{Affine, ObjectDetail, ObjectKind, ObjectPart, UnderlayObject, apply};
use super::radial_dimension::RadialDimension;
use super::read_dimension::ReadDimension;
use super::{LayerLines, UnderlayFill, UnderlayLines, UnderlayText, add_part, index, push_segment};
use crate::document::ProfileSegment;
use crate::tolerance::{NEGLIGIBLE, ROUNDING};
use ketchup_geometry::linalg::cross2;

/// A shape drawn into a layer, in the millimetres of the underlay's lines.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case")]
pub enum DrawnShape {
    /// Straight pieces through `points_mm`; `closed` joins the last back to the first. Two
    /// points not closed are a LINE, more an LWPOLYLINE.
    #[serde(alias = "line")]
    Polyline {
        points_mm: Vec<[f64; 2]>,
        #[serde(default)]
        closed: bool,
    },
    /// Counterclockwise from `start_deg` to `end_deg`, as a drawing's ARC.
    Arc {
        center_mm: [f64; 2],
        radius_mm: f64,
        start_deg: f64,
        end_deg: f64,
    },
    Circle {
        center_mm: [f64; 2],
        radius_mm: f64,
    },
    /// One line of text on its baseline from `anchor_mm`, letters `height_mm` high.
    Text {
        anchor_mm: [f64; 2],
        height_mm: f64,
        #[serde(default)]
        rotation_deg: f64,
        text: String,
    },
    /// A solid fill of the area inside its first ring and outside the others (holes), as a
    /// drawing's SOLID HATCH; each ring at least three points, not closed by a repeat.
    Hatch {
        rings_mm: Vec<Vec<[f64; 2]>>,
    },
}

/// One thing added to a drawing; each becomes objects after the drawing's own, in order.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "added", rename_all = "snake_case")]
pub enum AddedObject {
    /// A shape on the layer of that name.
    Drawn { layer: String, shape: DrawnShape },
    /// A copy of the drawing's own top-level object `of` and all it placed, as it was read,
    /// mapped by `map`.
    Copy { of: u32, map: Affine },
    /// A copy of the drawing's own straight line `of`, as it was read, its ends mapped by
    /// `map` and its widths as read: a piece of a trimmed line, or a line offset from one.
    Stretched { of: u32, map: Affine },
    /// A copy of the drawing's own polyline `of`, whose points are its corners
    /// ([`ObjectDetail::Corners`]), with these points instead, as many as it has: one or
    /// more of its corners moved by their grips (Peťo 2026-12-08, bod 5). It keeps all
    /// else it has, its widths and bulges as read.
    Reshaped { of: u32, points_mm: Vec<[f64; 2]> },
    /// A linear dimension made in Kečup on the layer of that name (Peťo 2026-12-08, bod 9):
    /// one object of kind DIMENSION drawing what [`LinearDimension::drawing`] makes.
    Dimension {
        layer: String,
        dimension: LinearDimension,
    },
    /// A copy of the drawing's own dimension `of` (rotated, aligned, angular, radius or
    /// diameter) drawn anew as `dimension`: one of its grips moved (bod 9). Written back,
    /// its entity keeps all else it has and gets new points, value and a block of its own.
    Redimensioned { of: u32, dimension: ReadDimension },
    /// An angular dimension made in Kečup on the layer of that name (bod 9): one object of
    /// kind DIMENSION drawing what [`AngularDimension::drawing`] makes.
    Angular {
        layer: String,
        dimension: AngularDimension,
    },
    /// A radius or diameter dimension made in Kečup on the layer of that name (bod 9): one
    /// object of kind DIMENSION drawing what [`RadialDimension::drawing`] makes.
    Radial {
        layer: String,
        dimension: RadialDimension,
    },
    /// An elevation mark made in Kečup on the layer of that name (bod 9): one object of
    /// kind DIMENSION drawing what [`ElevationMark::drawing`] makes.
    Elevation { layer: String, mark: ElevationMark },
    /// A leader with its text made in Kečup on the layer of that name (K4 "odkaz s
    /// popisom"): one object of kind LEADER drawing what [`Leader::drawing`] makes.
    Leader { layer: String, leader: Leader },
}

impl AddedObject {
    /// The drawing's own object it copies.
    #[must_use]
    pub fn copy_of(&self) -> Option<u32> {
        match self {
            Self::Copy { of, .. }
            | Self::Stretched { of, .. }
            | Self::Reshaped { of, .. }
            | Self::Redimensioned { of, .. } => Some(*of),
            Self::Drawn { .. }
            | Self::Dimension { .. }
            | Self::Angular { .. }
            | Self::Radial { .. }
            | Self::Elevation { .. }
            | Self::Leader { .. } => None,
        }
    }

    /// Whether it is a dimension of a length or an elevation mark drawn in Kečup.
    pub(super) fn is_number(&self) -> bool {
        self.number().is_some()
    }

    /// What a dimension of a length or an elevation mark drawn in Kečup shows.
    pub(crate) fn number(&self) -> Option<String> {
        match self {
            Self::Dimension { dimension, .. } => Some(dimension.text()),
            Self::Radial { dimension, .. } => Some(dimension.text()),
            Self::Elevation { mark, .. } => Some(mark.text()),
            _ => None,
        }
    }

    /// Makes one that shows a length or level count its lines `ratio` times more: where a
    /// millimetre of them is so much more of the model, its number is of the model still
    /// (R1223og-AN-6).
    pub(super) fn count_times(&mut self, ratio: f64) {
        let style = match self {
            Self::Dimension { dimension, .. } => &mut dimension.style,
            Self::Radial { dimension, .. } => &mut dimension.style,
            Self::Elevation { mark, .. } => &mut mark.style,
            Self::Redimensioned { dimension, .. } => match dimension {
                ReadDimension::Linear(dimension) => &mut dimension.style,
                ReadDimension::Radial(dimension) => &mut dimension.style,
                ReadDimension::Elevation(mark) => &mut mark.style,
                ReadDimension::Angular(_) | ReadDimension::Leader(_) => return,
            },
            Self::Drawn { .. }
            | Self::Copy { .. }
            | Self::Stretched { .. }
            | Self::Reshaped { .. }
            | Self::Angular { .. }
            | Self::Leader { .. } => return,
        };
        style.value = style.value.scaled(ratio);
    }

    /// The same mapped further by `map`, a similarity ([`is_similarity`]).
    #[must_use]
    pub fn transformed(&self, map: &Affine) -> Self {
        match self {
            Self::Drawn { layer, shape } => Self::Drawn {
                layer: layer.clone(),
                shape: shape.transformed(map),
            },
            Self::Copy { of, map: before } => Self::Copy {
                of: *of,
                map: then(before, map),
            },
            Self::Stretched { of, map: before } => Self::Stretched {
                of: *of,
                map: then(before, map),
            },
            Self::Reshaped { of, points_mm } => Self::Reshaped {
                of: *of,
                points_mm: points_mm.iter().map(|point| apply(map, *point)).collect(),
            },
            Self::Dimension { layer, dimension } => Self::Dimension {
                layer: layer.clone(),
                dimension: dimension.transformed(map),
            },
            Self::Redimensioned { of, dimension } => Self::Redimensioned {
                of: *of,
                dimension: dimension.transformed(map),
            },
            Self::Angular { layer, dimension } => Self::Angular {
                layer: layer.clone(),
                dimension: dimension.transformed(map),
            },
            Self::Radial { layer, dimension } => Self::Radial {
                layer: layer.clone(),
                dimension: dimension.transformed(map),
            },
            Self::Elevation { layer, mark } => Self::Elevation {
                layer: layer.clone(),
                mark: mark.transformed(map),
            },
            Self::Leader { layer, leader } => Self::Leader {
                layer: layer.clone(),
                leader: leader.transformed(map),
            },
        }
    }
}

/// The map that takes the straight line from `from[0]` to `from[1]` onto the one from
/// `to[0]` to `to[1]`, turning and scaling it about no mirror; `None` when either has no
/// length.
#[must_use]
pub fn stretch(from: [[f64; 2]; 2], to: [[f64; 2]; 2]) -> Option<Affine> {
    let [[ax, ay], [bx, by]] = from;
    let [[cx, cy], [dx, dy]] = to;
    let (ux, uy) = (bx - ax, by - ay);
    let (vx, vy) = (dx - cx, dy - cy);
    let length = ux * ux + uy * uy;
    if length <= f64::MIN_POSITIVE || vx == 0.0 && vy == 0.0 {
        return None;
    }
    // The complex factor v / u: a turn and a scale.
    let (re, im) = ((vx * ux + vy * uy) / length, (vy * ux - vx * uy) / length);
    let map = [
        [re, -im, cx - (re * ax - im * ay)],
        [im, re, cy - (im * ax + re * ay)],
    ];
    is_similarity(&map).then_some(map)
}

/// Whether an arc counterclockwise from `start_deg` to `end_deg` runs a whole number of
/// turns: a circle with no start to see (review 2026-11-08 UL-241). Its ends a whole turn
/// back, `360` to `0` or `180` to `-180`, are a circle too, as `ezdxf` and a HATCH's edges
/// take them and as a drawing is written back (review 2026-11-09 UL-300); only the same
/// angle twice is no arc.
#[must_use]
pub fn whole_turn(start_deg: f64, end_deg: f64) -> bool {
    let span = end_deg - start_deg;
    let turns = (span / 360.0).round();
    turns != 0.0 && (span - turns * 360.0).abs() <= ROUNDING * 360.0
}

impl DrawnShape {
    /// The kind of object it is.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Polyline { points_mm, closed } if points_mm.len() == 2 && !closed => "LINE",
            Self::Polyline { .. } => "LWPOLYLINE",
            Self::Arc { .. } => "ARC",
            Self::Circle { .. } => "CIRCLE",
            Self::Text { .. } => "TEXT",
            Self::Hatch { .. } => "HATCH",
        }
    }

    /// What the objects of the drawing know of it: a hatch its solid rings.
    fn detail(&self) -> ObjectDetail {
        match self {
            Self::Hatch { rings_mm } => ObjectDetail::Hatch {
                pattern: "SOLID".to_owned(),
                solid: true,
                rings: rings_mm.clone(),
                read: None,
            },
            _ => ObjectDetail::None,
        }
    }

    /// Whether it is drawable: finite numbers, a radius and height above zero, an arc of some
    /// span, a polyline of two points or more and a text with letters.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        let finite = |point: &[f64; 2]| point.iter().all(|value| value.is_finite());
        match self {
            Self::Polyline { points_mm, closed } => {
                points_mm.len() >= if *closed { 3 } else { 2 } && points_mm.iter().all(finite)
            }
            Self::Arc {
                center_mm,
                radius_mm,
                start_deg,
                end_deg,
            } => {
                // Within a turn the span is short of 0 and 360; else it is whole turns.
                let span = (end_deg - start_deg).rem_euclid(360.0);
                finite(center_mm)
                    && *radius_mm > 0.0
                    && radius_mm.is_finite()
                    && start_deg.is_finite()
                    && end_deg.is_finite()
                    && (whole_turn(*start_deg, *end_deg)
                        || span.min(360.0 - span) > ROUNDING * 360.0)
            }
            Self::Circle {
                center_mm,
                radius_mm,
            } => finite(center_mm) && *radius_mm > 0.0 && radius_mm.is_finite(),
            Self::Text {
                anchor_mm,
                height_mm,
                rotation_deg,
                text,
            } => {
                finite(anchor_mm)
                    && *height_mm > 0.0
                    && height_mm.is_finite()
                    && rotation_deg.is_finite()
                    && !text.trim().is_empty()
            }
            Self::Hatch { rings_mm } => super::rehatch::rings_are_valid(rings_mm),
        }
    }

    /// The same shape mapped by `map`, a similarity ([`is_similarity`]).
    #[must_use]
    pub fn transformed(&self, map: &Affine) -> Self {
        let scale = scale_of(map);
        let mirrored = area_scale(map) < 0.0;
        let angle_of = |center: [f64; 2], radius: f64, degrees: f64| {
            let point = [
                center[0] + radius * degrees.to_radians().cos(),
                center[1] + radius * degrees.to_radians().sin(),
            ];
            let [center, point] = [center, point].map(|point| apply(map, point));
            (point[1] - center[1])
                .atan2(point[0] - center[0])
                .to_degrees()
        };
        match self {
            Self::Polyline { points_mm, closed } => Self::Polyline {
                points_mm: points_mm.iter().map(|point| apply(map, *point)).collect(),
                closed: *closed,
            },
            Self::Arc {
                center_mm,
                radius_mm,
                start_deg,
                end_deg,
            } => {
                let [start, end] =
                    [*start_deg, *end_deg].map(|angle| angle_of(*center_mm, *radius_mm, angle));
                // A mirror runs the arc the other way: counterclockwise it starts at the
                // image of its end. A whole turn stays one; its ends map to one direction.
                let (start_deg, end_deg) = if whole_turn(*start_deg, *end_deg) {
                    (start, start + 360.0)
                } else if mirrored {
                    (end, start)
                } else {
                    (start, end)
                };
                Self::Arc {
                    center_mm: apply(map, *center_mm),
                    radius_mm: radius_mm * scale,
                    start_deg,
                    end_deg,
                }
            }
            Self::Circle {
                center_mm,
                radius_mm,
            } => Self::Circle {
                center_mm: apply(map, *center_mm),
                radius_mm: radius_mm * scale,
            },
            Self::Text {
                anchor_mm,
                height_mm,
                rotation_deg,
                text,
            } => Self::Text {
                anchor_mm: apply(map, *anchor_mm),
                height_mm: height_mm * scale,
                rotation_deg: readable_rotation(map, rotation_deg.to_radians()).to_degrees(),
                text: text.clone(),
            },
            Self::Hatch { rings_mm } => Self::Hatch {
                rings_mm: rings_mm
                    .iter()
                    .map(|ring| ring.iter().map(|point| apply(map, *point)).collect())
                    .collect(),
            },
        }
    }

    /// Its lines and texts.
    fn pieces(&self) -> Vec<Piece> {
        let arc = |center: [f64; 2], radius: f64, start: f64, end: f64| {
            let at = |degrees: f64| {
                [
                    center[0] + radius * degrees.to_radians().cos(),
                    center[1] + radius * degrees.to_radians().sin(),
                ]
            };
            let mut points = vec![at(start)];
            push_segment(
                &mut points,
                &ProfileSegment::CircularArc {
                    start_mm: at(start),
                    end_mm: at(end),
                    center_mm: center,
                    clockwise: false,
                },
            );
            points
        };
        match self {
            Self::Polyline { points_mm, closed } => {
                let mut points = points_mm.clone();
                if *closed {
                    points.push(points_mm[0]);
                }
                vec![Piece::Line(points)]
            }
            Self::Arc {
                center_mm,
                radius_mm,
                start_deg,
                end_deg,
            } if !whole_turn(*start_deg, *end_deg) => vec![Piece::Line(arc(
                *center_mm, *radius_mm, *start_deg, *end_deg,
            ))],
            Self::Arc {
                center_mm,
                radius_mm,
                ..
            }
            | Self::Circle {
                center_mm,
                radius_mm,
            } => {
                let mut points = arc(*center_mm, *radius_mm, 0.0, 180.0);
                points.extend(
                    arc(*center_mm, *radius_mm, 180.0, 360.0)
                        .into_iter()
                        .skip(1),
                );
                vec![Piece::Line(points)]
            }
            Self::Text {
                anchor_mm,
                height_mm,
                rotation_deg,
                text,
            } => {
                let mut drawn = UnderlayText::new(text.clone(), *anchor_mm, *height_mm);
                drawn.rotation_rad = rotation_deg.to_radians();
                vec![Piece::Text(drawn)]
            }
            Self::Hatch { rings_mm } => vec![Piece::Fill(UnderlayFill::new(0, rings_mm))],
        }
    }
}

/// Whether `map` keeps shapes as they are up to size and a mirror: a turn, a uniform
/// scale above zero, a mirror and a move, with finite numbers.
#[must_use]
pub fn is_similarity(map: &Affine) -> bool {
    let [[a, b, x], [c, d, y]] = *map;
    let finite = [a, b, c, d, x, y].iter().all(|value| value.is_finite());
    let scale = a.hypot(c);
    let close = |p: f64, q: f64| (p - q).abs() <= ROUNDING * scale.max(1.0);
    let turn = close(a, d) && close(b, -c);
    let mirror = close(a, -d) && close(b, c);
    finite && scale > NEGLIGIBLE && (turn || mirror)
}

/// `outer` after `inner`.
#[must_use]
pub fn then(inner: &Affine, outer: &Affine) -> Affine {
    super::objects::compose(outer, inner)
}

/// The map that undoes `map`; `None` when it flattens the plane.
#[must_use]
pub fn inverse(map: &Affine) -> Option<Affine> {
    let [[a, b, x], [c, d, y]] = *map;
    let det = area_scale(map);
    if det.abs() <= f64::MIN_POSITIVE || !det.is_finite() {
        return None;
    }
    let [ia, ib, ic, id] = [d / det, -b / det, -c / det, a / det];
    Some([[ia, ib, -(ia * x + ib * y)], [ic, id, -(ic * x + id * y)]])
}

/// `map`, a map of the document, as the map of the lines that `placement` (from the lines
/// to the document) places: into the document, `map`, and back.
#[must_use]
pub fn in_lines(map: &Affine, placement: &Affine) -> Option<Affine> {
    Some(then(&then(placement, map), &inverse(placement)?))
}

/// Scaled by `scale` and turned counterclockwise by `rotate_deg` about `about`, mirrored
/// across the line through the two points `mirror`, then moved by `by`.
#[must_use]
pub fn similarity(
    by: [f64; 2],
    rotate_deg: f64,
    scale: f64,
    about: [f64; 2],
    mirror: Option<[[f64; 2]; 2]>,
) -> Affine {
    let (sin, cos) = rotate_deg.to_radians().sin_cos();
    let [a, b, c, d] = [scale * cos, -scale * sin, scale * sin, scale * cos];
    let turned = [
        [a, b, about[0] - a * about[0] - b * about[1]],
        [c, d, about[1] - c * about[0] - d * about[1]],
    ];
    let mirrored = match mirror {
        Some([from, to]) => {
            let direction = [to[0] - from[0], to[1] - from[1]];
            let length = direction[0].hypot(direction[1]);
            let [u, v] = [direction[0] / length, direction[1] / length];
            // Reflection across the line through `from` along (u, v).
            let [ma, mb, mc, md] = [u * u - v * v, 2.0 * u * v, 2.0 * u * v, v * v - u * u];
            let reflect = [
                [ma, mb, from[0] - ma * from[0] - mb * from[1]],
                [mc, md, from[1] - mc * from[0] - md * from[1]],
            ];
            then(&turned, &reflect)
        }
        None => turned,
    };
    then(&mirrored, &[[1.0, 0.0, by[0]], [0.0, 1.0, by[1]]])
}

/// How much `map` scales areas, negative when it mirrors.
fn area_scale(map: &Affine) -> f64 {
    cross2([map[0][0], map[0][1]], [map[1][0], map[1][1]])
}

pub(super) fn scale_of(map: &Affine) -> f64 {
    area_scale(map).abs().sqrt()
}

/// The rotation of a text at `rotation` once mapped by `map`: its baseline's image, turned
/// round when a mirror would make it read backward, so it stays readable as a drawing's
/// mirrored text does.
pub(crate) fn readable_rotation(map: &Affine, rotation: f64) -> f64 {
    let direction = [rotation.cos(), rotation.sin()];
    let image = [
        map[0][0] * direction[0] + map[0][1] * direction[1],
        map[1][0] * direction[0] + map[1][1] * direction[1],
    ];
    let angle = image[1].atan2(image[0]);
    if area_scale(map) < 0.0 && image[0] < 0.0 {
        angle + std::f64::consts::PI
    } else {
        angle
    }
}

/// What one object draws itself on one layer.
#[derive(Clone, Debug)]
enum Piece {
    Line(Vec<[f64; 2]>),
    Text(UnderlayText),
    Fill(UnderlayFill),
}

/// One object of a captured tree: what it is, and what it draws by layer and style.
#[derive(Clone, Debug)]
struct CapturedObject {
    id: u32,
    kind: ObjectKind,
    layer: u32,
    /// Its parent's index in the captured tree.
    parent: Option<usize>,
    detail: ObjectDetail,
    /// By layer of the lines and style.
    pieces: Vec<(usize, u32, Piece)>,
}

/// A top-level object and all it placed, with what each draws, taken from the lines before
/// they are edited.
#[derive(Clone, Debug)]
pub(super) struct Captured(Vec<CapturedObject>);

impl Captured {
    /// The styles an annotation it is drawn anew in keeps: the first line's for its lines
    /// and fills, the first text's (else the line's) for its text; 0 for none.
    pub(super) fn annotation_styles(&self) -> [u32; 2] {
        let pieces = || self.0.iter().flat_map(|object| &object.pieces);
        let first = |text: bool| {
            pieces().find_map(|(_, style, piece)| {
                (matches!(piece, Piece::Text(_)) == text && !matches!(piece, Piece::Fill(_)))
                    .then_some(*style)
            })
        };
        let line = first(false).unwrap_or(0);
        [line, first(true).unwrap_or(line)]
    }

    /// The same with `points` instead of the points of the polyline it draws, when it is
    /// one object drawing one polyline of as many points ([`AddedObject::Reshaped`]).
    pub(super) fn with_points(&self, points: &[[f64; 2]]) -> Self {
        let mut reshaped = self.clone();
        if let [object] = &mut reshaped.0[..]
            && let [(_, _, Piece::Line(own))] = &mut object.pieces[..]
            && own.len() == points.len()
        {
            own.copy_from_slice(points);
        }
        reshaped
    }

    /// The same with all it draws on the lines' layer `lines_layer`, and the objects on
    /// the objects' layer `object_layer` ([`super::layering`]).
    pub(super) fn on_layer(mut self, lines_layer: usize, object_layer: u32) -> Self {
        for object in &mut self.0 {
            object.layer = object_layer;
            for (layer, _, _) in &mut object.pieces {
                *layer = lines_layer;
            }
        }
        self
    }
}

impl UnderlayLines {
    /// The children of every object, by its index.
    pub(super) fn children_index(&self) -> Vec<Vec<u32>> {
        let mut children = vec![Vec::new(); self.objects.objects.len()];
        for (id, object) in self.objects.objects.iter().enumerate() {
            if let (Some(parent), Ok(id)) = (object.parent, u32::try_from(id))
                && let Some(siblings) = children.get_mut(index(parent))
            {
                siblings.push(id);
            }
        }
        children
    }

    /// Object `root` and all it placed, with what each draws; `None` for no such object.
    pub(super) fn capture(&self, root: u32, children: &[Vec<u32>]) -> Option<Captured> {
        self.objects.objects.get(index(root))?;
        let mut captured = Vec::new();
        let mut queue = vec![(root, None)];
        while let Some((id, parent)) = queue.pop() {
            let object = &self.objects.objects[index(id)];
            let at = captured.len();
            captured.push(CapturedObject {
                id,
                kind: object.kind,
                layer: object.layer,
                parent,
                detail: object.detail.clone(),
                pieces: object
                    .parts
                    .iter()
                    .flat_map(|part| self.part_pieces(part))
                    .collect(),
            });
            queue.extend(
                children
                    .get(index(id))
                    .into_iter()
                    .flatten()
                    .rev()
                    .map(|child| (*child, Some(at))),
            );
        }
        Some(Captured(captured))
    }

    /// The polylines, texts and fills of `part`, each polyline with its style.
    fn part_pieces(&self, part: &ObjectPart) -> Vec<(usize, u32, Piece)> {
        let layer_index = index(part.layer);
        let Some(layer) = self.layers.get(layer_index) else {
            return Vec::new();
        };
        let mut pieces = Vec::new();
        let [start, end] = [part.points.start, part.points.end].map(index);
        // The first polyline that ends past `start`.
        let mut polyline = layer.ends.partition_point(|&ends| ends <= start);
        while let Some(&polyline_end) = layer.ends.get(polyline) {
            let polyline_start = if polyline == 0 {
                0
            } else {
                layer.ends[polyline - 1]
            };
            if polyline_start >= end {
                break;
            }
            let run = polyline_start.max(start)..polyline_end.min(end);
            if run.len() >= 2 {
                pieces.push((
                    layer_index,
                    layer.styles[polyline],
                    Piece::Line(layer.points_mm[run].to_vec()),
                ));
            }
            polyline += 1;
        }
        let range = |range: &std::ops::Range<u32>, len: usize| {
            index(range.start).min(len)..index(range.end).min(len)
        };
        for text in &layer.texts[range(&part.texts, layer.texts.len())] {
            pieces.push((layer_index, text.style, Piece::Text(text.clone())));
        }
        for fill in &layer.fills[range(&part.fills, layer.fills.len())] {
            pieces.push((layer_index, fill.style, Piece::Fill(fill.clone())));
        }
        pieces
    }

    /// Adds `captured` mapped by `map`: into the objects it was taken from when `keep_ids`,
    /// else as new objects made by edit `added_by`, which hold nothing and are removed when
    /// `removed`.
    pub(super) fn put(
        &mut self,
        captured: &Captured,
        map: &Affine,
        keep_ids: bool,
        added_by: Option<u32>,
        removed: bool,
    ) {
        let mut ids = Vec::with_capacity(captured.0.len());
        for object in &captured.0 {
            let detail = object.detail.transformed(map);
            let id = if keep_ids {
                let kept = &mut self.objects.objects[index(object.id)];
                kept.detail = detail;
                kept.layer = object.layer;
                kept.parts.clear();
                object.id
            } else {
                self.push_object(UnderlayObject {
                    kind: object.kind,
                    handle: 0,
                    layer: object.layer,
                    parent: object.parent.map(|parent| ids[parent]),
                    parts: Vec::new(),
                    detail,
                    removed,
                    added_by,
                })
            };
            ids.push(id);
            if removed {
                continue;
            }
            for (layer, style, piece) in &object.pieces {
                self.put_piece(id, *layer, *style, &mapped(piece, map));
            }
        }
    }

    /// Adds `shape` on the lines' layer `layer` and the objects' layer `object_layer` as
    /// a new object made by edit `added_by`; with no layer it holds nothing.
    pub(super) fn draw(
        &mut self,
        layer: Option<usize>,
        object_layer: u32,
        shape: &DrawnShape,
        added_by: u32,
    ) {
        let id = self.push_object(UnderlayObject {
            kind: ObjectKind::from_dxf(shape.kind()).expect("a kind objects are kept of"),
            handle: 0,
            layer: object_layer,
            parent: None,
            parts: Vec::new(),
            detail: shape.detail(),
            removed: false,
            added_by: Some(added_by),
        });
        if let Some(layer) = layer {
            for piece in shape.pieces() {
                self.put_piece(id, layer, 0, &piece);
            }
        }
    }

    /// Draws a dimension, whose object holds `detail` and which draws `drawing`, on the
    /// lines' layer `layer` into object `into`, emptied first, or else as a new object of
    /// kind DIMENSION on the objects' layer `object_layer` made by edit `added_by`; with no
    /// layer it holds nothing.
    pub(super) fn draw_dimension(
        &mut self,
        into: Option<u32>,
        layer: Option<usize>,
        object_layer: u32,
        drawn: (ObjectDetail, DimensionDrawing),
        added_by: Option<u32>,
    ) {
        let kind = ObjectKind::DIMENSION;
        self.draw_annotation(into, layer, object_layer, kind, drawn, added_by);
    }

    /// Draws as [`Self::draw_dimension`] does, a new object being of kind `kind`.
    pub(super) fn draw_annotation(
        &mut self,
        into: Option<u32>,
        layer: Option<usize>,
        object_layer: u32,
        kind: ObjectKind,
        (detail, drawing): (ObjectDetail, DimensionDrawing),
        added_by: Option<u32>,
    ) {
        let id = match into {
            Some(id) => {
                let kept = &mut self.objects.objects[index(id)];
                kept.detail = detail;
                kept.parts.clear();
                id
            }
            None => self.push_object(UnderlayObject {
                kind,
                handle: 0,
                layer: object_layer,
                parent: None,
                parts: Vec::new(),
                detail,
                removed: false,
                added_by,
            }),
        };
        let Some(layer) = layer else {
            return;
        };
        for line in drawing.lines {
            self.put_piece(id, layer, 0, &Piece::Line(line));
        }
        for fill in drawing.fills {
            let fill = UnderlayFill::new(0, &[fill.to_vec()]);
            self.put_piece(id, layer, 0, &Piece::Fill(fill));
        }
        self.put_piece(id, layer, 0, &Piece::Text(drawing.text));
    }

    /// Draws `hatch` into object `id`, which holds nothing, on the lines' layer `layer` in
    /// style `style`: a solid fill, or its pattern's dashes; a pattern too dense to draw
    /// draws the outline of its rings.
    pub(super) fn draw_hatch(
        &mut self,
        id: u32,
        layer: usize,
        style: u32,
        hatch: &super::rehatch::Hatch,
    ) {
        if hatch.pattern.is_none() {
            let fill = UnderlayFill::new(0, &hatch.rings_mm);
            self.put_piece(id, layer, style, &Piece::Fill(fill));
            return;
        }
        match hatch.dashes() {
            Ok(dashes) => {
                for dash in dashes {
                    self.put_piece(id, layer, style, &Piece::Line(dash.to_vec()));
                }
            }
            Err(error) => {
                ketchup_rejection::log!(
                    "a hatch whose pattern draws nothing is drawn as its outline: {error}"
                );
                for ring in &hatch.rings_mm {
                    let mut points = ring.clone();
                    points.push(ring[0]);
                    self.put_piece(id, layer, style, &Piece::Line(points));
                }
            }
        }
    }

    /// Draws what object `id` draws itself in the styles `[line, text]`: its lines and
    /// fills in `line`, its texts in `text`.
    pub(super) fn restyle(&mut self, id: u32, [line, text]: [u32; 2]) {
        let Some(object) = self.objects.objects.get(index(id)) else {
            return;
        };
        for part in object.parts.clone() {
            let Some(layer) = self.layers.get_mut(index(part.layer)) else {
                continue;
            };
            let [start, end] = [part.points.start, part.points.end].map(index);
            let first = layer.ends.partition_point(|&ends| ends <= start);
            for polyline in first..layer.ends.len() {
                let polyline_start = polyline.checked_sub(1).map_or(0, |at| layer.ends[at]);
                if polyline_start >= end {
                    break;
                }
                layer.styles[polyline] = line;
            }
            let texts = index(part.texts.start)..index(part.texts.end);
            for own in layer.texts.get_mut(texts).into_iter().flatten() {
                own.style = text;
            }
            let fills = index(part.fills.start)..index(part.fills.end);
            for fill in layer.fills.get_mut(fills).into_iter().flatten() {
                fill.style = line;
            }
        }
    }

    fn push_object(&mut self, object: UnderlayObject) -> u32 {
        self.objects.objects.push(object);
        u32::try_from(self.objects.objects.len() - 1)
            .expect("an underlay count fits the blob's u32")
    }

    /// Appends `piece` to layer `layer` in style `style` as part of object `id`.
    fn put_piece(&mut self, id: u32, layer: usize, style: u32, piece: &Piece) {
        if self.layers.len() <= layer {
            self.layers.resize_with(layer + 1, LayerLines::default);
        }
        let style = if index(style) < self.styles.len() {
            style
        } else {
            0
        };
        let lines = &mut self.layers[layer];
        let before = [lines.points_mm.len(), lines.texts.len(), lines.fills.len()];
        match piece {
            Piece::Line(points) => {
                lines.points_mm.extend_from_slice(points);
                lines.ends.push(lines.points_mm.len());
                lines.styles.push(style);
            }
            Piece::Text(text) => lines.texts.push(UnderlayText {
                style,
                ..text.clone()
            }),
            Piece::Fill(fill) => lines.fills.push(UnderlayFill {
                style,
                ..fill.clone()
            }),
        }
        let after = [lines.points_mm.len(), lines.texts.len(), lines.fills.len()];
        add_part(&mut self.objects, id, layer, before, after);
    }
}

/// `piece` mapped by `map`.
fn mapped(piece: &Piece, map: &Affine) -> Piece {
    match piece {
        Piece::Line(points) => Piece::Line(points.iter().map(|point| apply(map, *point)).collect()),
        Piece::Text(text) => Piece::Text(UnderlayText {
            anchor_mm: apply(map, text.anchor_mm),
            height_mm: text.height_mm * scale_of(map),
            wrap_width_mm: text.wrap_width_mm * scale_of(map),
            line_pitch_mm: text.line_pitch_mm * scale_of(map),
            rotation_rad: readable_rotation(map, text.rotation_rad),
            ..text.clone()
        }),
        Piece::Fill(fill) => Piece::Fill(UnderlayFill {
            points_mm: fill
                .points_mm
                .iter()
                .map(|point| apply(map, *point))
                .collect(),
            ..fill.clone()
        }),
    }
}
