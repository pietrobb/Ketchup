//! A leader drawn in Kečup as the drawing's version writes it: from DXF 13 on a LEADER
//! through its points, an arrow by its dimension style, and an MTEXT beside its last point;
//! in DXF 12, which has neither, a polyline, an arrow as a SOLID and a TEXT for each line.
//! A dot is a donut (a closed polyline of two half circles as wide as their radius), a tick
//! a LINE. In a drawing with handles the LEADER names its MTEXT (73 = 0, 340) and the MTEXT
//! the LEADER among its reactors, so the two are read back as one leader (capability
//! review 1477).

use super::retext::{LEAN_DEG, leans, style_of};
use super::{Drawing, DxfEditRefusal, Frame, number, take_handle};
use crate::underlay::drawn::DrawnShape;
use crate::underlay::leader::{Leader, LeaderMark};

impl Drawing<'_> {
    /// The hook flags of the LEADER read as entity `entity` (74, 75): a leader read with a
    /// landing (75 1), its last piece, is written back with it, so AutoCAD still underlines
    /// its text there; `[false; 2]` for none.
    pub(super) fn leader_hook(&self, entity: usize) -> [bool; 2] {
        let flag = |code: i32| {
            (self.entities[entity].pairs.clone())
                .find(|&index| self.pairs[index].code == code)
                .is_some_and(|index| self.value(index).trim_ascii() == b"1")
        };
        [flag(74), flag(75)]
    }

    /// The entities of `leader`, drawn on `layer`, in the drawing's units; its LEADER and
    /// MTEXT with the handles `own` where given (a leader read written back), else new, and
    /// the hook flags `hook` (74, 75) it was read with ([`Self::leader_hook`]).
    pub(super) fn leader_entities(
        &self,
        layer: &str,
        leader: &Leader,
        frame: &Frame,
        handles: &mut Option<u64>,
        own: [Option<u64>; 2],
        hook: [bool; 2],
    ) -> Result<Vec<u8>, DxfEditRefusal> {
        let mut out = Vec::new();
        let layer_bytes = self.layer_bytes(layer);
        let hex = |handle: u64| format!("{handle:X}").into_bytes();
        let head = |out: &mut Vec<u8>, kind: &[u8], handle: Option<u64>, reactor: Option<u64>| {
            self.push_pair(out, 0, kind);
            if let Some(handle) = handle {
                self.push_pair(out, 5, &hex(handle));
            }
            if self.subclassed {
                if let Some(reactor) = reactor {
                    self.push_pair(out, 102, b"{ACAD_REACTORS");
                    self.push_pair(out, 330, &hex(reactor));
                    self.push_pair(out, 102, b"}");
                }
                if let Some(owner) = &self.owner {
                    self.push_pair(out, 330, owner);
                }
                self.push_pair(out, 100, b"AcDbEntity");
            }
            self.push_pair(out, 8, &layer_bytes);
        };
        let [mut leader_handle, mut text_handle] = [None, None];
        let point = |out: &mut Vec<u8>, code: i32, at: [f64; 2]| {
            let [x, y] = frame.point(at);
            self.push_pair(out, code, number(x).as_bytes());
            self.push_pair(out, code + 10, number(y).as_bytes());
            self.push_pair(out, code + 20, b"0");
        };
        let length = |value: f64| number(value / frame.mm_per_unit);
        let arrow_by_style = self.subclassed && leader.mark == LeaderMark::Arrow;
        if self.subclassed {
            leader_handle = own[0].or_else(|| take_handle(handles));
            text_handle = leader_handle.and_then(|_| own[1].or_else(|| take_handle(handles)));
            head(&mut out, b"LEADER", leader_handle, None);
            self.push_pair(&mut out, 100, b"AcDbLeader");
            if let Some(style) = self.dimension_style() {
                self.push_pair(&mut out, 3, &style);
            }
            // An arrow or none (71), straight (72), its MTEXT (73 = 0) or, in a drawing
            // without handles, no annotation it keeps (73 = 3), its text's height and no
            // width (40, 41), its points and the handle of its MTEXT (340).
            self.push_pair(&mut out, 71, if arrow_by_style { b"1" } else { b"0" });
            self.push_pair(&mut out, 72, b"0");
            let annotated: &[u8] = if text_handle.is_some() { b"0" } else { b"3" };
            self.push_pair(&mut out, 73, annotated);
            for (code, set) in [74, 75].into_iter().zip(hook) {
                self.push_pair(&mut out, code, if set { b"1" } else { b"0" });
            }
            self.push_pair(&mut out, 40, length(leader.text_height_mm).as_bytes());
            self.push_pair(&mut out, 41, b"0");
            let count = leader.points_mm.len().to_string();
            self.push_pair(&mut out, 76, count.as_bytes());
            for at in &leader.points_mm {
                point(&mut out, 10, *at);
            }
            if let Some(text) = text_handle {
                self.push_pair(&mut out, 340, &hex(text));
            }
            self.leader_override(&mut out, leader, frame);
        } else {
            let path = DrawnShape::Polyline {
                points_mm: leader.points_mm.clone(),
                closed: false,
            };
            out.extend(self.drawn(layer, &path, frame, handles)?);
        }
        match leader.mark {
            LeaderMark::Arrow if !arrow_by_style => {
                if let Some(arrow) = leader.mark_fill() {
                    head(&mut out, b"SOLID", take_handle(handles), None);
                    if self.subclassed {
                        self.push_pair(&mut out, 100, b"AcDbTrace");
                    }
                    for (code, corner) in [10, 11, 12, 13].into_iter().zip([0, 1, 2, 2]) {
                        point(&mut out, code, arrow[corner]);
                    }
                }
            }
            LeaderMark::Arrow | LeaderMark::None => {}
            LeaderMark::Dot => self.donut(&mut out, layer, leader, frame, handles),
            LeaderMark::Tick => {
                if let Some(tick) = leader.tick() {
                    let tick = DrawnShape::Polyline {
                        points_mm: tick.to_vec(),
                        closed: false,
                    };
                    out.extend(self.drawn(layer, &tick, frame, handles)?);
                }
            }
        }
        let anchor = leader.text_anchor();
        let left = leader.text_on_the_left();
        // Its text in its font, written as a text changed on the Text card is.
        let face = leader.text_edit();
        if self.subclassed {
            let reactor = text_handle.and(leader_handle);
            head(&mut out, b"MTEXT", text_handle, reactor);
            self.push_pair(&mut out, 100, b"AcDbMText");
            point(&mut out, 10, anchor);
            self.push_pair(&mut out, 40, length(leader.text_height_mm).as_bytes());
            // Middle right (6) or middle left (4) on its anchor, left to right (72 = 1).
            self.push_pair(&mut out, 71, if left { b"6" } else { b"4" });
            self.push_pair(&mut out, 72, b"1");
            let slanted = self.slanted_text_styles.contains("STANDARD");
            self.push_pair(&mut out, 1, &self.mtext_of(&face, slanted));
            if let Some((name, _)) = style_of(&face) {
                self.push_pair(&mut out, 7, &self.name(name));
            }
        } else {
            let pitch = leader.drawn_text().line_pitch_mm;
            // The lines' middle on the anchor: the first half a pitch up for each after it.
            let mut y = anchor[1]
                + leader
                    .text
                    .lines()
                    .skip(1)
                    .map(|_| pitch / 2.0)
                    .sum::<f64>();
            for line in leader.text.lines() {
                let characters = self.text_characters(line);
                if characters > super::super::MAX_DXF_LINE_CHARS {
                    return Err(DxfEditRefusal::DrawnTextTooLong {
                        starts: line.chars().take(20).collect(),
                        characters,
                        written: None,
                    });
                }
                let at = [anchor[0], y];
                y -= pitch;
                head(&mut out, b"TEXT", take_handle(handles), None);
                point(&mut out, 10, at);
                self.push_pair(&mut out, 40, length(leader.text_height_mm).as_bytes());
                self.push_pair(&mut out, 1, &self.text(line));
                // Right (2) or left (0) of its alignment point 11, on its middle (73 = 2).
                self.push_pair(&mut out, 72, if left { b"2" } else { b"0" });
                point(&mut out, 11, at);
                self.push_pair(&mut out, 73, b"2");
                if leans(&face) {
                    self.push_pair(&mut out, 51, LEAN_DEG.as_bytes());
                }
                if let Some((name, _)) = style_of(&face) {
                    self.push_pair(&mut out, 7, &self.name(name));
                }
            }
        }
        Ok(out)
    }

    /// The dot of `leader` as a donut: a closed polyline of two half circles (bulge 1) as
    /// wide as their radius, so filled to the middle.
    fn donut(
        &self,
        out: &mut Vec<u8>,
        layer: &str,
        leader: &Leader,
        frame: &Frame,
        handles: &mut Option<u64>,
    ) {
        let Some(tip) = leader.points_mm.first().copied() else {
            return;
        };
        let radius = leader.mark_size_mm / 8.0;
        let width = number(2.0 * radius / frame.mm_per_unit);
        let ends = [[tip[0] - radius, tip[1]], [tip[0] + radius, tip[1]]];
        let layer_bytes = self.layer_bytes(layer);
        let head =
            |out: &mut Vec<u8>, kind: &[u8], handles: &mut Option<u64>, owner: Option<&[u8]>| {
                self.push_pair(out, 0, kind);
                let handle = take_handle(handles);
                if let Some(handle) = handle {
                    self.push_pair(out, 5, format!("{handle:X}").as_bytes());
                }
                if self.subclassed {
                    if let Some(owner) = owner {
                        self.push_pair(out, 330, owner);
                    }
                    self.push_pair(out, 100, b"AcDbEntity");
                }
                self.push_pair(out, 8, &layer_bytes);
                handle
            };
        if self.lightweight {
            head(out, b"LWPOLYLINE", handles, self.owner.as_deref());
            self.push_pair(out, 100, b"AcDbPolyline");
            self.push_pair(out, 90, b"2");
            self.push_pair(out, 70, b"1");
            self.push_pair(out, 43, width.as_bytes());
            for at in ends {
                let [x, y] = frame.point(at);
                self.push_pair(out, 10, number(x).as_bytes());
                self.push_pair(out, 20, number(y).as_bytes());
                self.push_pair(out, 42, b"1");
            }
            return;
        }
        let polyline = head(out, b"POLYLINE", handles, self.owner.as_deref());
        if self.subclassed {
            self.push_pair(out, 100, b"AcDb2dPolyline");
        }
        self.push_pair(out, 66, b"1");
        self.push_pair(out, 70, b"1");
        let [x, y] = frame.point([0.0 - frame.offset_mm[0], 0.0 - frame.offset_mm[1]]);
        for (code, value) in [(10, x), (20, y), (30, 0.0)] {
            self.push_pair(out, code, number(value).as_bytes());
        }
        self.push_pair(out, 40, width.as_bytes());
        self.push_pair(out, 41, width.as_bytes());
        let owner = polyline.map(|handle| format!("{handle:X}").into_bytes());
        for at in ends {
            head(out, b"VERTEX", handles, owner.as_deref());
            if self.subclassed {
                self.push_pair(out, 100, b"AcDbVertex");
                self.push_pair(out, 100, b"AcDb2dVertex");
            }
            let [x, y] = frame.point(at);
            for (code, value) in [(10, x), (20, y), (30, 0.0)] {
                self.push_pair(out, code, number(value).as_bytes());
            }
            self.push_pair(out, 42, b"1");
        }
        head(out, b"SEQEND", handles, owner.as_deref());
    }
}
