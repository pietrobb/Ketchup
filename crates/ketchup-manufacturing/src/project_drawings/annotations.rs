//! The drawing annotations of the plan: texts, dimensions writing the value the
//! document measured, leaders and drawn lines. They are projected like the solids
//! and drawn at the sheet scale; text heights and the marks of a dimension (ticks,
//! extension lines, the arrowhead of a leader) are millimetres on paper.

use super::ViewFrame;
use ketchup_geometry::linalg::dot;
use ketchup_model::annotation::follow::{FollowedAnnotations, UNKNOWN_VALUE};
use ketchup_model::annotation::{Annotation, AnnotationMark, DecimalMark, DimensionLayout, paper};
use ketchup_model::sheet_pdf::{Anchor, Mark, Page, Stroke};
use ketchup_model::tolerance::{APPROXIMATION, MIN_DIMENSION_MM, ROUNDING};
use ketchup_model::underlay::text::LINE_PITCH_PER_HEIGHT;
use serde::Serialize;

// not a tolerance: the pen width of an annotation on the sheet.
const ANNOTATION_STROKE_MM: f64 = 0.25;
const ANNOTATION_COLOR: [u8; 3] = [0, 0, 0];

/// The annotations a plan draws, by kind.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct AnnotationCounts {
    pub texts: usize,
    pub dimensions: usize,
    pub leaders: usize,
    pub lines: usize,
    /// Dimensions measured straight up or down: they have no length in plan and
    /// are left out.
    pub outside_plan: usize,
    /// Dimensions drawn with `?`, by name, because what they measured is gone or not
    /// evaluated.
    pub lost: Vec<String>,
}

impl AnnotationCounts {
    fn dimension(&mut self, name: &str, value: &str) {
        self.dimensions += 1;
        if value == UNKNOWN_VALUE {
            self.lost.push(name.to_owned());
        }
    }

    /// These and `other` together: the annotations of a sheet with several views, or of
    /// several sheets.
    pub(super) fn add(&mut self, other: &Self) {
        self.texts += other.texts;
        self.dimensions += other.dimensions;
        self.leaders += other.leaders;
        self.lines += other.lines;
        self.outside_plan += other.outside_plan;
        for name in &other.lost {
            if !self.lost.contains(name) {
                self.lost.push(name.clone());
            }
        }
    }
}

/// One annotation in view millimetres.
enum Projected {
    Text {
        at: [f64; 2],
        text: String,
        height_mm: f64,
    },
    Dimension {
        measured: [[f64; 2]; 2],
        line: [[f64; 2]; 2],
        value: String,
        height_mm: f64,
    },
    Leader {
        point: [f64; 2],
        at: [f64; 2],
        text: String,
        height_mm: f64,
    },
    Line {
        points: Vec<[f64; 2]>,
        closed: bool,
    },
}

/// The annotations of a plan, projected into its view.
pub(super) struct PlanAnnotations {
    marks: Vec<Projected>,
    pub(super) counts: AnnotationCounts,
}

impl PlanAnnotations {
    /// The annotations as the plan in `frame` draws them, their dimensions
    /// written with `separator` before the decimal.
    pub(super) fn project(
        frame: &ViewFrame,
        annotations: &FollowedAnnotations,
        separator: DecimalMark,
    ) -> Self {
        let mut counts = AnnotationCounts::default();
        let mut marks = Vec::new();
        for annotation in annotations.iter() {
            // The view places every point, so only a dimension without length in plan
            // is left out, and one standing upright, which an elevation draws.
            let value = annotations.text(annotation, separator);
            let mark = projected(annotation, value, |point| Some(frame.project(point)));
            let upright = annotation
                .dimension()
                .is_some_and(|layout| layout.stands_upright());
            let Some(mark) = mark.filter(|_| !upright) else {
                counts.outside_plan += 1;
                continue;
            };
            match &mark {
                Projected::Text { .. } => counts.texts += 1,
                Projected::Dimension { value, .. } => counts.dimension(&annotation.name, value),
                Projected::Leader { .. } => counts.leaders += 1,
                Projected::Line { .. } => counts.lines += 1,
            }
            marks.push(mark);
        }
        Self { marks, counts }
    }

    /// The dimensions a section or an elevation draws (Měchenice MECH-6): those with a
    /// height or set off upright that lie parallel to the view, which shows their true
    /// length, and in a section only those at or beyond the cut. A plan leaves a vertical
    /// one out. Its offset, along −x as [`DimensionLayout`] sets it, has no length
    /// in a view along x: the line is set off to the left in the view there.
    pub(super) fn project_upright(
        frame: &ViewFrame,
        annotations: &FollowedAnnotations,
        centre: [f64; 3],
        separator: DecimalMark,
    ) -> Self {
        let mut marks = Vec::new();
        let mut counts = AnnotationCounts::default();
        for annotation in annotations.iter() {
            let AnnotationMark::Dimension {
                from_mm,
                to_mm,
                offset_mm,
                height_mm,
                across,
                ..
            } = &annotation.mark
            else {
                continue;
            };
            let layout = DimensionLayout::new(*from_mm, *to_mm, *offset_mm, *across);
            // Upright and parallel to the view within the shortest length a
            // drawing gives (review 2026-11-04: a rounding tolerance on a unit
            // vector dropped one a hundred-thousandth of a mm off upright from
            // every view).
            let run = |axis: [f64; 3]| (dot(*to_mm, axis) - dot(*from_mm, axis)).abs();
            let depth = (dot(*from_mm, frame.depth) + dot(*to_mm, frame.depth)) / 2.0;
            let near = depth - dot(centre, frame.depth);
            // An elevation draws those of its own half of the model, so the
            // opposite one does not repeat them; one in the middle goes to the
            // view looking along +x or +y.
            let own_half = near < -MIN_DIMENSION_MM
                || (near <= MIN_DIMENSION_MM && frame.depth[0] + frame.depth[1] > 0.0);
            let upright = layout.stands_upright();
            if (run([0.0, 0.0, 1.0]) <= MIN_DIMENSION_MM && !upright)
                || (upright && dot(layout.across, frame.depth).abs() > APPROXIMATION)
                || run(frame.depth) > MIN_DIMENSION_MM
                || frame
                    .cut
                    .map_or(!own_half, |cut| dot(*from_mm, frame.depth) < cut - ROUNDING)
            {
                continue;
            }
            let measured = [frame.project(*from_mm), frame.project(*to_mm)];
            let across = frame.project(layout.across);
            let across = if across[0].hypot(across[1]) > ROUNDING {
                across
            } else {
                [-1.0, 0.0]
            };
            let line = measured.map(|point| {
                [
                    point[0] + across[0] * offset_mm,
                    point[1] + across[1] * offset_mm,
                ]
            });
            let value = annotations.text(annotation, separator);
            let value = value.unwrap_or_else(|| UNKNOWN_VALUE.to_owned());
            counts.dimension(&annotation.name, &value);
            marks.push(Projected::Dimension {
                measured,
                line,
                value,
                height_mm: *height_mm,
            });
        }
        Self { marks, counts }
    }

    /// Every point the annotations are drawn through, in view millimetres.
    pub(super) fn points(&self) -> impl Iterator<Item = [f64; 2]> + '_ {
        self.marks.iter().flat_map(|mark| match mark {
            Projected::Text { at, .. } => vec![*at],
            Projected::Dimension { measured, line, .. } => {
                vec![measured[0], measured[1], line[0], line[1]]
            }
            Projected::Leader { point, at, .. } => vec![*point, *at],
            Projected::Line { points, .. } => points.clone(),
        })
    }

    /// Draws them on `page`; `at` takes a view point to the page.
    pub(super) fn draw(&self, page: &mut Page, at: impl Fn([f64; 2]) -> [f64; 2]) {
        for mark in &self.marks {
            mark.draw(page, &at);
        }
    }
}

/// The marks one annotation draws where `project` places its points in page
/// millimetres (y down): the plan of a sheet, or a window's view of the model, a dimension
/// with the text `value`. Text
/// heights and the marks of a dimension are millimetres of that page. `None` when
/// `project` has no place for a point, or a dimension has no length there.
pub fn annotation_marks(
    annotation: &Annotation,
    value: Option<String>,
    project: impl Fn([f64; 3]) -> Option<[f64; 2]>,
) -> Option<Vec<Mark>> {
    let mut page = Page::default();
    projected(annotation, value, project)?.draw(&mut page, &|point| point);
    Some(page.marks)
}

fn projected(
    annotation: &Annotation,
    value: Option<String>,
    project: impl Fn([f64; 3]) -> Option<[f64; 2]>,
) -> Option<Projected> {
    Some(match &annotation.mark {
        AnnotationMark::Text {
            at_mm,
            text,
            height_mm,
        } => Projected::Text {
            at: project(*at_mm)?,
            text: text.clone(),
            height_mm: *height_mm,
        },
        AnnotationMark::Dimension {
            from_mm,
            to_mm,
            offset_mm,
            height_mm,
            across,
            ..
        } => {
            let layout = DimensionLayout::new(*from_mm, *to_mm, *offset_mm, *across);
            let line = [project(layout.line[0])?, project(layout.line[1])?];
            if distance(line[0], line[1]) < MIN_DIMENSION_MM {
                return None;
            }
            Projected::Dimension {
                measured: [project(*from_mm)?, project(*to_mm)?],
                line,
                value: value.unwrap_or_else(|| UNKNOWN_VALUE.to_owned()),
                height_mm: *height_mm,
            }
        }
        AnnotationMark::Leader {
            point_mm,
            at_mm,
            text,
            height_mm,
        } => Projected::Leader {
            point: project(*point_mm)?,
            at: project(*at_mm)?,
            text: text.clone(),
            height_mm: *height_mm,
        },
        AnnotationMark::Line { points_mm, closed } => Projected::Line {
            points: points_mm
                .iter()
                .map(|point| project(*point))
                .collect::<Option<_>>()?,
            closed: *closed,
        },
    })
}

impl Projected {
    fn draw(&self, page: &mut Page, at: &impl Fn([f64; 2]) -> [f64; 2]) {
        match self {
            Self::Text {
                at: point,
                text,
                height_mm,
            } => lines_of_text(page, at(*point), text, *height_mm),
            Self::Dimension {
                measured,
                line,
                value,
                height_mm,
            } => dimension(page, measured.map(at), line.map(at), value, *height_mm),
            Self::Leader {
                point,
                at: text_at,
                text,
                height_mm,
            } => {
                let (point, text_at) = (at(*point), at(*text_at));
                leader(page, point, text_at);
                lines_of_text(page, text_at, text, *height_mm);
            }
            Self::Line { points, closed } => page.marks.push(Mark::Line {
                points: points.iter().map(|point| at(*point)).collect(),
                closed: *closed,
                stroke: stroke(),
            }),
        }
    }
}

fn stroke() -> Stroke {
    Stroke {
        width_mm: ANNOTATION_STROKE_MM,
        color: ANNOTATION_COLOR,
        dash_mm: Vec::new(),
    }
}

/// A left-aligned text, the first line on the baseline at `at` (page mm, y down).
fn lines_of_text(page: &mut Page, at: [f64; 2], text: &str, height_mm: f64) {
    let mut baseline = at[1];
    for line in text.split('\n') {
        page.text([at[0], baseline], line, height_mm, Anchor::Start);
        baseline += height_mm * LINE_PITCH_PER_HEIGHT;
    }
}

/// The page runs y down and [`paper`] y up: a point of the one is the other's
/// with y negated, and a turn keeps its sense as the sheet shows it.
const fn flipped([x, y]: [f64; 2]) -> [f64; 2] {
    [x, -y]
}

/// An aligned dimension on the page as [`paper::dimension_marks`] draws it.
fn dimension(
    page: &mut Page,
    measured: [[f64; 2]; 2],
    line: [[f64; 2]; 2],
    value: &str,
    height_mm: f64,
) {
    let Some(marks) = paper::dimension_marks(measured.map(flipped), line.map(flipped), 1.0) else {
        return;
    };
    for drawn in marks.lines {
        page.line(drawn.map(flipped).to_vec(), stroke());
    }
    page.marks.push(Mark::Text {
        at: flipped(marks.value_at),
        text: value.to_owned(),
        height_mm,
        anchor: Anchor::Middle,
        angle_deg: marks.value_angle_degrees,
        bold: false,
    });
}

/// The line of a leader from `point` to `at` with a filled arrowhead at `point`.
fn leader(page: &mut Page, point: [f64; 2], at: [f64; 2]) {
    page.line(vec![point, at], stroke());
    if let Some(corners) = paper::leader_arrowhead(point, at, 1.0) {
        page.marks.push(Mark::Fill {
            loops: vec![corners.to_vec()],
            color: ANNOTATION_COLOR,
            outline: None,
        });
    }
}

fn distance(left: [f64; 2], right: [f64; 2]) -> f64 {
    (left[0] - right[0]).hypot(left[1] - right[1])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A view along x has no length for the offset along −x: the line of a
    /// vertical dimension still stands off the edge it measures.
    #[test]
    fn a_side_view_sets_a_vertical_dimension_off_to_the_left() {
        let side = ViewFrame {
            right: [0.0, -1.0, 0.0],
            up: [0.0, 0.0, 1.0],
            depth: [1.0, 0.0, 0.0],
            cut: None,
        };
        let vertical = Annotation {
            name: "height".to_owned(),
            tags: std::collections::BTreeSet::new(),
            mark: AnnotationMark::Dimension {
                from_mm: [0.0, 0.0, 0.0],
                to_mm: [0.0, 0.0, 2000.0],
                offset_mm: 400.0,
                height_mm: 2.5,
                across: None,
                anchors: None,
            },
        };
        let drawn = PlanAnnotations::project_upright(
            &side,
            &vec![vertical].into(),
            [500.0; 3],
            DecimalMark::Point,
        );
        let Some(Projected::Dimension { measured, line, .. }) = drawn.marks.first() else {
            panic!("the vertical dimension is drawn");
        };
        assert_eq!(*measured, [[0.0, 0.0], [0.0, 2000.0]]);
        assert_eq!(*line, [[-400.0, 0.0], [-400.0, 2000.0]]);
    }

    /// Review 2026-11-04 (P3): a vertical dimension 1e-5 mm off upright left
    /// every view (parallel within 1e-9 of a unit vector), and an upright one
    /// was drawn on the front and the back elevation both. It is drawn within
    /// the drawing's shortest length, on the elevation of its own half.
    #[test]
    fn a_vertical_dimension_is_drawn_once_on_the_elevation_of_its_side() {
        let front = ViewFrame {
            right: [1.0, 0.0, 0.0],
            up: [0.0, 0.0, 1.0],
            depth: [0.0, 1.0, 0.0],
            cut: None,
        };
        let back = ViewFrame {
            right: [-1.0, 0.0, 0.0],
            up: [0.0, 0.0, 1.0],
            depth: [0.0, -1.0, 0.0],
            cut: None,
        };
        let vertical = |y: f64, lean: f64| Annotation {
            name: "height".to_owned(),
            tags: std::collections::BTreeSet::new(),
            mark: AnnotationMark::Dimension {
                from_mm: [0.0, y, 0.0],
                to_mm: [0.0, y + lean, 2000.0],
                offset_mm: 400.0,
                height_mm: 2.5,
                across: None,
                anchors: None,
            },
        };
        let centre = [2000.0, 500.0, 1000.0];
        let count = |frame: &ViewFrame, annotation: Annotation| {
            PlanAnnotations::project_upright(
                frame,
                &vec![annotation].into(),
                centre,
                DecimalMark::Point,
            )
            .counts
            .dimensions
        };
        for lean in [0.0, 1.0e-5] {
            assert_eq!(count(&front, vertical(0.0, lean)), 1, "{lean}");
            assert_eq!(count(&back, vertical(0.0, lean)), 0, "{lean}");
            assert_eq!(count(&front, vertical(1000.0, lean)), 0, "{lean}");
            assert_eq!(count(&back, vertical(1000.0, lean)), 1, "{lean}");
        }
        // One in the middle is drawn on one of the two.
        assert_eq!(
            count(&front, vertical(500.0, 0.0)) + count(&back, vertical(500.0, 0.0)),
            1
        );
        // Leaning a millimetre towards the viewer, it is no true length.
        assert_eq!(count(&front, vertical(0.0, 1.0)), 0);
    }

    /// SN-4: the width dimensioned in the front view stands over the part: the front
    /// elevation draws it there and the plan, which would draw it over the edge, does not.
    #[test]
    fn a_width_set_off_upright_is_drawn_on_the_elevation_and_not_on_the_plan() {
        let front = ViewFrame {
            right: [1.0, 0.0, 0.0],
            up: [0.0, 0.0, 1.0],
            depth: [0.0, 1.0, 0.0],
            cut: None,
        };
        let plan = ViewFrame {
            right: [1.0, 0.0, 0.0],
            up: [0.0, 1.0, 0.0],
            depth: [0.0, 0.0, -1.0],
            cut: None,
        };
        let width: FollowedAnnotations = vec![Annotation {
            name: "width".to_owned(),
            tags: std::collections::BTreeSet::new(),
            mark: AnnotationMark::Dimension {
                from_mm: [0.0, 0.0, 100.0],
                to_mm: [300.0, 0.0, 100.0],
                offset_mm: 30.0,
                height_mm: 2.5,
                across: Some([0.0, 0.0, 1.0]),
                anchors: None,
            },
        }]
        .into();
        let drawn =
            PlanAnnotations::project_upright(&front, &width, [150.0; 3], DecimalMark::Point);
        let Some(Projected::Dimension { line, .. }) = drawn.marks.first() else {
            panic!("the front elevation draws the width");
        };
        assert_eq!(*line, [[0.0, 130.0], [300.0, 130.0]]);
        let drawn = PlanAnnotations::project(&plan, &width, DecimalMark::Point);
        assert_eq!((drawn.marks.len(), drawn.counts.outside_plan), (0, 1));
    }
}
