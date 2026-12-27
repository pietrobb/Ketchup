//! Which objects a selection window catches: those it holds whole, drawn left to right,
//! or those it touches, drawn right to left (Peťo 2026-12-08, bod 4); and the outlines a
//! highlight of an object is drawn along.

use super::{ObjectIndex, as_index};
use crate::underlay::objects::{ObjectDetail, ring_contains};
use crate::underlay::text::UnderlayText;

/// What an object shows of itself, in the underlay's millimetres.
#[derive(Default)]
struct Shown {
    /// Polylines drawn, open.
    runs: Vec<Vec<[f64; 2]>>,
    /// Closed outlines that cover an area: fills, letter cells and hatch rings.
    areas: Vec<Vec<[f64; 2]>>,
}

impl ObjectIndex<'_> {
    /// The top-level objects `window` catches, in order. `window` is a convex ring in the
    /// underlay's millimetres. With `crossing` false an object is caught when all it shows
    /// lies inside; with `crossing` true when any of it lies inside or crosses the edge,
    /// or the window lies inside an area it covers. Only what lies on a layer `shown`
    /// keeps counts; `text_cells` gives the cell of each letter of a text as it is drawn.
    #[must_use]
    pub fn in_window(
        &self,
        window: &[[f64; 2]],
        crossing: bool,
        shown: impl Fn(usize) -> bool,
        text_cells: impl Fn(&UnderlayText) -> Vec<[[f64; 2]; 4]>,
    ) -> Vec<u32> {
        if window.len() < 3 {
            return Vec::new();
        }
        let window_bounds = bounds_of(window);
        (0..self.len())
            .filter_map(|index| u32::try_from(index).ok())
            .filter(|id| {
                self.object(*id)
                    .is_some_and(|object| object.parent.is_none())
            })
            .filter(|id| {
                // Bounds hold all an object draws, so one off the window is never caught.
                self.bounds(*id)
                    .is_some_and(|own| super::meets(own, window_bounds))
            })
            .filter(|id| {
                let shown = self.shown_below(*id, &shown, &text_cells);
                if shown.runs.is_empty() && shown.areas.is_empty() {
                    return false;
                }
                if crossing {
                    touches(&shown, window)
                } else {
                    shown
                        .runs
                        .iter()
                        .chain(&shown.areas)
                        .flatten()
                        .all(|point| ring_contains(window, *point))
                }
            })
            .collect()
    }

    /// The top-level objects that draw anything on a layer `shown` keeps, themselves or in
    /// the objects below them, in order.
    #[must_use]
    pub fn on_shown_layers(&self, shown: impl Fn(usize) -> bool) -> Vec<u32> {
        (0..self.len())
            .filter_map(|index| u32::try_from(index).ok())
            .filter(|id| {
                self.object(*id)
                    .is_some_and(|object| object.parent.is_none())
            })
            .filter(|id| {
                (self.below(*id).into_iter())
                    .filter_map(|below| self.object(below))
                    .flat_map(|object| &object.parts)
                    .any(|part| shown(as_index(part.layer)))
            })
            .collect()
    }

    /// What `id` and the objects below it show on layers `shown` keeps, as polylines to
    /// draw a highlight along: its lines, then the closed outlines of its fills, of the
    /// cells of its letters and of its hatch rings.
    #[must_use]
    pub fn outlines(
        &self,
        id: u32,
        shown: impl Fn(usize) -> bool,
        text_cells: impl Fn(&UnderlayText) -> Vec<[[f64; 2]; 4]>,
    ) -> Vec<Vec<[f64; 2]>> {
        let shown = self.shown_below(id, &shown, &text_cells);
        let closed = shown.areas.into_iter().map(|mut ring| {
            if let Some(first) = ring.first().copied() {
                ring.push(first);
            }
            ring
        });
        shown.runs.into_iter().chain(closed).collect()
    }

    /// What `id` and the objects below it show on layers `shown` keeps.
    fn shown_below(
        &self,
        id: u32,
        shown: &impl Fn(usize) -> bool,
        text_cells: &impl Fn(&UnderlayText) -> Vec<[[f64; 2]; 4]>,
    ) -> Shown {
        let mut all = Shown::default();
        let layers = self.lines.layers();
        for id in self.below(id) {
            let Some(object) = self.object(id) else {
                continue;
            };
            let mut any_shown = false;
            for part in &object.parts {
                let layer = as_index(part.layer);
                let Some(lines) = layers.get(layer).filter(|_| shown(layer)) else {
                    continue;
                };
                any_shown = true;
                let range =
                    |range: &std::ops::Range<u32>| as_index(range.start)..as_index(range.end);
                for fill in lines.fills().get(range(&part.fills)).into_iter().flatten() {
                    all.areas.extend(fill.rings().map(<[[f64; 2]]>::to_vec));
                }
                for text in lines.texts().get(range(&part.texts)).into_iter().flatten() {
                    all.areas
                        .extend(text_cells(text).into_iter().map(|cell| cell.to_vec()));
                }
            }
            if !any_shown {
                continue;
            }
            all.runs.extend(
                self.own_polylines_on(id, shown)
                    .into_iter()
                    .map(<[[f64; 2]]>::to_vec),
            );
            if let ObjectDetail::Hatch { rings, .. } = &object.detail {
                all.areas
                    .extend(rings.iter().filter(|ring| ring.len() >= 3).cloned());
            }
        }
        all
    }
}

/// Whether any of `shown` lies inside `window`, crosses its edge, or covers it.
fn touches(shown: &Shown, window: &[[f64; 2]]) -> bool {
    let edges = || window.iter().zip(window.iter().cycle().skip(1));
    let crosses_edge =
        |a: [f64; 2], b: [f64; 2]| edges().any(|(c, d)| segments_cross(a, b, *c, *d));
    let runs_touch = shown.runs.iter().any(|run| {
        run.iter().any(|point| ring_contains(window, *point))
            || run.windows(2).any(|pair| crosses_edge(pair[0], pair[1]))
    });
    runs_touch
        || shown.areas.iter().any(|ring| {
            ring.iter().any(|point| ring_contains(window, *point))
                || ring
                    .iter()
                    .zip(ring.iter().cycle().skip(1))
                    .any(|(a, b)| crosses_edge(*a, *b))
                || ring_contains(ring, window[0])
        })
}

/// Whether the pieces `a`–`b` and `c`–`d` share a point.
fn segments_cross(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> bool {
    let side = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| {
        (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])
    };
    let (d1, d2) = (side(c, d, a), side(c, d, b));
    let (d3, d4) = (side(a, b, c), side(a, b, d));
    let between = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| {
        r[0] >= p[0].min(q[0])
            && r[0] <= p[0].max(q[0])
            && r[1] >= p[1].min(q[1])
            && r[1] <= p[1].max(q[1])
    };
    ((d1 > 0.0) != (d2 > 0.0)
        && (d3 > 0.0) != (d4 > 0.0)
        && d1 != 0.0
        && d2 != 0.0
        && d3 != 0.0
        && d4 != 0.0)
        || (d1 == 0.0 && between(c, d, a))
        || (d2 == 0.0 && between(c, d, b))
        || (d3 == 0.0 && between(a, b, c))
        || (d4 == 0.0 && between(a, b, d))
}

fn bounds_of(points: &[[f64; 2]]) -> [[f64; 2]; 2] {
    points.iter().fold(
        [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]],
        |[low, high], point| {
            [
                [low[0].min(point[0]), low[1].min(point[1])],
                [high[0].max(point[0]), high[1].max(point[1])],
            ]
        },
    )
}
