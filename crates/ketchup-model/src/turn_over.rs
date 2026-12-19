//! Setup instructions shared by the drawings and labels. The standard
//! setup turns about X. JAF A/B keeps the physical front at Y=0 instead:
//! X becomes length minus X, and the opposite end touches the same stop.
//!
//! Every program and drawing also says what X and Y are measured from: the
//! edges of the part as modelled, its finished size with any edge banding,
//! which nothing makes smaller by the banding (CENTAURY 8203: pins of the
//! table were 185 against 190 mm and nothing said whether a coordinate
//! counts the banding).

use crate::tolerance::ROUNDING;

/// What a part laid underside up says first.
pub const UNDERSIDE_UP_NOTE: &str = "turned over: lay the part underside (as drawn) up";

/// What X and Y of a part `size` long and wide are measured from: its
/// finished edges, edge banding included, the size not reduced by it.
#[must_use]
pub fn origin_note([length, width]: [f64; 2]) -> String {
    format!(
        "X/Y from finished edge incl. banding: {} x {}",
        shop_mm(length),
        shop_mm(width)
    )
}

/// The edge a setup lays a part by: one of its long edges, along X.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReferenceEdge {
    /// The edge at Y=width, else the one at Y=0.
    pub at_far_side: bool,
    /// The way the edge faces in the model, and the end of it at X=0.
    pub edge: &'static str,
    pub end: &'static str,
}

/// The way a direction in the model faces, by its largest component: +Y is
/// the back, as a named box calls its faces.
fn facing(direction: [f64; 3]) -> &'static str {
    let axis = (0..3)
        .max_by(|left, right| direction[*left].abs().total_cmp(&direction[*right].abs()))
        .unwrap_or(0);
    match (axis, direction[axis] > 0.0) {
        (0, true) => "right",
        (0, false) => "left",
        (1, true) => "back",
        (1, false) => "front",
        (2, true) => "top",
        _ => "bottom",
    }
}

/// A number of millimetres as the shop reads it: at most one decimal.
#[must_use]
pub fn shop_mm(value: f64) -> String {
    format!("{}", (value * 10.0).round() / 10.0 + 0.0)
}

impl ReferenceEdge {
    /// For an aligned horizontal workpiece with the model's front along machine X.
    #[must_use]
    pub fn jaf(underside_up: bool) -> Self {
        Self {
            at_far_side: false,
            edge: "front",
            end: if underside_up { "right" } else { "left" },
        }
    }

    #[must_use]
    pub fn jaf_notes(underside_up: bool, width: f64) -> Vec<String> {
        let end = Self::jaf(underside_up).end;
        vec![
            if underside_up {
                "JAF A: underside up"
            } else {
                "JAF B: top up after A"
            }
            .to_owned(),
            format!("front on both supports at Y=0; back Y={}", shop_mm(width)),
            format!("front-{end} at right stop: X=0 Y=0"),
            "X left, Y down; flip: X becomes L-X, Y stays".to_owned(),
            "Check blank size and banding before machining".to_owned(),
        ]
    }

    /// The reference edge of a setup whose +Y runs along `far` in the model
    /// and whose −X along `start`: the long edge facing back is kept, else the
    /// one facing up, else right, the same physical edge whichever face is up.
    #[must_use]
    pub fn of(far: [f64; 3], start: [f64; 3]) -> Self {
        let at_far_side = [far[1], far[2], far[0]]
            .into_iter()
            .find(|component| component.abs() > ROUNDING)
            .is_some_and(|component| component > 0.0);
        let normal = if at_far_side {
            far
        } else {
            far.map(|value| -value)
        };
        Self {
            at_far_side,
            edge: facing(normal),
            end: facing(start),
        }
    }

    /// Where the edge lies along Y on a part `width` across.
    #[must_use]
    pub fn y(&self, width: f64) -> f64 {
        if self.at_far_side { width } else { 0.0 }
    }

    /// About which edge a part `width` across is turned over, and where the
    /// edge and its corner lie: what a setup says after which face is up.
    #[must_use]
    pub fn notes(&self, width: f64) -> [String; 2] {
        let edge_y = shop_mm(self.y(width));
        [
            format!(
                "turn about long edge: X stays, Y=0 goes to Y={}",
                shop_mm(width)
            ),
            format!(
                "{} edge at Y={edge_y}, {}-{} corner X=0 Y={edge_y}",
                self.edge, self.edge, self.end
            ),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_edge_is_named_whichever_face_is_up() {
        // Laid top up, +Y runs to the back; underside up, to the front.
        let top_up = ReferenceEdge::of([0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]);
        let underside_up = ReferenceEdge::of([0.0, -1.0, 0.0], [-1.0, 0.0, 0.0]);
        assert_eq!(
            (top_up.edge, top_up.end, top_up.y(400.0)),
            ("back", "left", 400.0)
        );
        assert_eq!(
            (underside_up.edge, underside_up.end, underside_up.y(400.0)),
            ("back", "left", 0.0)
        );
        assert_eq!(
            underside_up.notes(400.0),
            [
                "turn about long edge: X stays, Y=0 goes to Y=400".to_owned(),
                "back edge at Y=0, back-left corner X=0 Y=0".to_owned(),
            ]
        );
    }

    #[test]
    fn the_origin_note_gives_the_finished_size_banding_included() {
        assert_eq!(
            origin_note([1200.0, 600.25]),
            "X/Y from finished edge incl. banding: 1200 x 600.3"
        );
    }
}
