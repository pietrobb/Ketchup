//! A way is a direction through the point a line, a move or a measurement starts from. An
//! arrow key pins one of the axes.
use crate::*;

/// What a way runs along.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum WayName {
    Axis(Axis),
}

/// The line through `start` in the direction `unit`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Way {
    pub(crate) start: Vec3,
    pub(crate) unit: Vec3,
    pub(crate) name: WayName,
}

impl Way {
    pub(crate) fn along(start: Vec3, axis: Axis) -> Self {
        Self {
            start,
            unit: axis_direction(axis),
            name: WayName::Axis(axis),
        }
    }

    pub(crate) fn at(&self, travel: f64) -> Vec3 {
        self.start + self.unit * travel
    }

    /// How far along the way `point` lies.
    pub(crate) fn travel(&self, point: Vec3) -> f64 {
        dot(point - self.start, self.unit)
    }

    /// Where `point` falls on the way.
    pub(crate) fn foot(&self, point: Vec3) -> Vec3 {
        self.at(self.travel(point))
    }

    pub(crate) fn runs_through(&self, point: Vec3) -> bool {
        length(point - self.foot(point)) <= DEFAULT_LINEAR_TOLERANCE_MM
    }

    /// Where the pointer is on the way, `None` when it points into the view.
    pub(crate) fn under(&self, ray: &Ray) -> Option<Vec3> {
        travel_along(ray, self.start, self.unit).map(|travel| self.at(travel))
    }
}

impl KetchupApp {
    /// The way the point being placed is held to: the axis an arrow key pinned, through the
    /// start of the line, the first point measured or the point grabbed.
    pub(crate) fn locked_way(&self) -> Option<Way> {
        let (start, axis) = match self.active_tool {
            ActiveTool::Line => {
                let sketch = &self.gesture.sketch;
                sketch.start.zip(sketch.axis_lock)
            }
            ActiveTool::Measure => self.measure_anchor().zip(self.measure_axis_lock()),
            ActiveTool::Move => self
                .move_session()
                .and_then(|(drag, _)| Some((drag.pointer_start_world, drag.axis?))),
            _ => None,
        }?;
        Some(Way::along(start, axis))
    }
}
