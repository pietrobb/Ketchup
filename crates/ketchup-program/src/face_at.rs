//! Names the faces of a part's solid in the program's own words, so a face or edge picked in
//! the window can be used directly in `on`, `hole`, `push_pull` or `fillet`. A face the kernel
//! labelled is told by its label; any other by the surface of the part it lies on.
use crate::faces::FaceFrame;
use crate::model::{Part, ProgramOperation, ProgramPartBody, ProgramProfileSegment};
use ketchup_geometry::linalg::{dot, dot2};
use ketchup_model::tolerance::{APPROXIMATION, PICK_MATCH_MM, ROUNDING};
use std::f64::consts::TAU;

/// One face of a part's solid, in the part's own frame.
#[derive(Clone, Debug)]
pub struct FaceSample<'a> {
    /// The corners of its triangles; each lies on the face.
    pub corners: Vec<[f64; 3]>,
    /// A point of the face, or of a triangle spanning it, and the outward unit normal there.
    pub point: [f64; 3],
    pub normal: [f64; 3],
    /// The label the exact kernel gave the face, when it kept the program's names.
    pub label: Option<&'a str>,
}

impl FaceSample<'_> {
    /// Whether all of the face lies in one plane.
    #[must_use]
    pub fn is_flat(&self) -> bool {
        self.corners.iter().all(|corner| {
            let across = std::array::from_fn(|axis| corner[axis] - self.point[axis]);
            dot(across, self.normal).abs() <= APPROXIMATION
        })
    }
}

impl Part {
    /// The program's name of each of `faces`: "x-" ... "z+" on a box, "start", "end" or a
    /// segment name on a profile part, "<operation>.<face>" for one an operation left. `None`
    /// for a face the program cannot name. Two faces are named alike when an operation split
    /// one into them and the kernel did not number them.
    #[must_use]
    pub fn face_names(&self, faces: &[FaceSample<'_>]) -> Vec<Option<String>> {
        if !self.is_solid() {
            return vec![None; faces.len()];
        }
        let frames = if faces.iter().all(|face| face.label.is_some()) {
            Vec::new()
        } else {
            self.face_frames()
        };
        let slack = self.outline_slack();
        (faces.iter())
            .map(|face| match face.label {
                Some(label) => self.face_of_label(label),
                None => framed(&frames, face, slack).unwrap_or_else(|| self.curved_side(face)),
            })
            .collect()
    }

    /// How far a corner of a face may lie outside the outline of its frame: the outlines are
    /// kept to chords, their surfaces are exact.
    pub(crate) fn outline_slack(&self) -> f64 {
        let (min, max) = self.local_bounds();
        let extent = (0..3).map(|i| max[i] - min[i]).fold(1.0, f64::max);
        (0.01 * extent).max(0.1)
    }

    /// The side of an extrusion or a revolved body that is neither flat nor round, a slope, a
    /// ball or a free curve, `face` lies on.
    fn curved_side(&self, face: &FaceSample<'_>) -> Option<String> {
        let (segments, extruded) = match &self.body {
            ProgramPartBody::Extrusion { segments, .. } => (segments, true),
            ProgramPartBody::Revolve {
                segments,
                axis_start_mm,
                axis_end_mm,
                ..
            } if axis_start_mm[0].abs() <= ROUNDING && axis_end_mm[0].abs() <= ROUNDING => {
                (segments, false)
            }
            _ => return None,
        };
        if extruded && face.normal[2].abs() > APPROXIMATION {
            return None;
        }
        // Where a corner was in the profile, before the mirrors of the part.
        let drawn = |mut corner: [f64; 3]| {
            for operation in self.operations.iter().rev() {
                if let ProgramOperation::Mirror(mirror) = operation {
                    corner[mirror.axis] = 2.0 * mirror.center_mm - corner[mirror.axis];
                }
            }
            let [x, y, z] = corner;
            [if extruded { x } else { x.hypot(z) }, y]
        };
        // The outline says nothing of the height: a flat or round side of an extrusion that no
        // frame holds was joined with one of another body.
        let sought = (segments.iter()).filter(|segment| !extruded || segment.bezier.is_some());
        let mut sides = sought.filter(|segment| {
            (face.corners.iter()).all(|corner| distance(segment, drawn(*corner)) <= PICK_MATCH_MM)
        });
        let side = sides.next()?;
        sides.next().is_none().then(|| side.name.clone())
    }
}

/// Those of `frames` whose surface, however far it goes on, `face` lies on.
pub(crate) fn on_surface<'a>(
    frames: &'a [FaceFrame],
    face: &'a FaceSample<'_>,
) -> impl Iterator<Item = &'a FaceFrame> {
    frames.iter().filter(move |frame| {
        dot(frame.normal_at(frame.coordinates(face.point)), face.normal) > 0.5
            && (face.corners.iter()).all(|corner| frame.distance(*corner) <= PICK_MATCH_MM)
    })
}

/// Those of `frames` the whole of `face` lies on.
pub(crate) fn lying_on<'a>(
    frames: &'a [FaceFrame],
    face: &'a FaceSample<'_>,
    slack: f64,
) -> impl Iterator<Item = &'a FaceFrame> {
    on_surface(frames, face)
        .filter(move |frame| (face.corners.iter()).all(|corner| frame.contains(*corner, slack)))
}

/// The one of `frames` the whole of `face` lies on. `Some(None)` when it lies on several: it
/// was joined of them and no name of one is its own.
fn framed(frames: &[FaceFrame], face: &FaceSample<'_>, slack: f64) -> Option<Option<String>> {
    let mut lies_on = lying_on(frames, face, slack);
    let first = lies_on.next()?;
    let alone = lies_on.all(|other| other.name == first.name);
    Some(alone.then(|| first.name.clone()))
}

/// How far `p` lies from `segment`.
fn distance(segment: &ProgramProfileSegment, p: [f64; 2]) -> f64 {
    let [a, b] = [segment.start_mm, segment.end_mm];
    let length = |v: [f64; 2]| v[0].hypot(v[1]);
    let minus = |u: [f64; 2], v: [f64; 2]| [u[0] - v[0], u[1] - v[1]];
    if segment.bezier.is_some() {
        const SAMPLES: u32 = 256;
        let off = |t: f64| length(minus(p, segment.bezier_point(t)));
        let nearest = (0..=SAMPLES)
            .map(|index| f64::from(index) / f64::from(SAMPLES))
            .min_by(|s, t| off(*s).total_cmp(&off(*t)))
            .unwrap_or(0.0);
        let step = 1.0 / f64::from(SAMPLES);
        let (mut low, mut high) = ((nearest - step).max(0.0), (nearest + step).min(1.0));
        while high - low > ROUNDING {
            let third = (high - low) / 3.0;
            if off(low + third) < off(high - third) {
                high -= third;
            } else {
                low += third;
            }
        }
        return off(0.5 * (low + high));
    }
    let Some(arc) = segment.arc else {
        let d = minus(b, a);
        let squared = dot2(d, d);
        let t = if squared > 0.0 {
            (dot2(minus(p, a), d) / squared).clamp(0.0, 1.0)
        } else {
            0.0
        };
        return length(minus(p, [a[0] + t * d[0], a[1] + t * d[1]]));
    };
    let c = arc.center_mm;
    let angle = |q: [f64; 2]| (q[1] - c[1]).atan2(q[0] - c[0]);
    // Counter-clockwise from `from` to `to`; a clockwise arc is the
    // counter-clockwise one from its end back to its start.
    let (from, to) = if arc.clockwise { (b, a) } else { (a, b) };
    let span = (angle(to) - angle(from)).rem_euclid(TAU);
    let span = if span <= ROUNDING { TAU } else { span };
    if (angle(p) - angle(from)).rem_euclid(TAU) <= span {
        (length(minus(p, c)) - length(minus(a, c))).abs()
    } else {
        length(minus(p, a)).min(length(minus(p, b)))
    }
}
