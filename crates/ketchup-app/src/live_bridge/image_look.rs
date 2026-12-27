//! An image with a camera and display switches of its own. They are the window's only while
//! the image is painted, within one frame, so the user's view never changes.

use super::super::{CaptureMode, ImageRequest, ImageStyle};
use super::{Picture, failure};
use crate::app::commands::standard_view;
use crate::renderer::single_precision;
use crate::{KetchupApp, ProjectionMode, ViewFlag};
use eframe::egui::{Pos2, Rect, Vec2};
use ketchup_interaction::Vec3;
use serde_json::json;

/// The line between the pictures of one image, in pixels.
const GAP_PX: u16 = 2;
/// What [`KetchupApp::paint_cad`] leaves off on each side of its canvas.
pub(super) const MARGIN: f32 = 2.0;
const GAP_RGB: u8 = 96;
/// How close an image looks at a small part; the window's own zoom stops sooner.
const MAX_IMAGE_ZOOM: f32 = 100.0;

/// Why an image cannot look as asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LookRefusal {
    VisibleViewport,
    ViewAndDirection,
    NoDirection,
}

impl LookRefusal {
    pub(super) fn code(self) -> &'static str {
        let reason = match self {
            Self::VisibleViewport => {
                "view, look_from and style paint an image of their own, which capture_mode visible_viewport does not show. Use capture_mode offscreen."
            }
            Self::ViewAndDirection => "Pass view or look_from, not both.",
            Self::NoDirection => {
                "look_from is the direction from the model to the eye, such as [1, -1, 1]; it needs three finite numbers that are not all zero."
            }
        };
        failure("invalid_image_view", reason, json!({}))
    }
}

/// One picture of an image: its name and the camera's yaw and pitch, or the window's own
/// direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Side {
    pub(super) name: &'static str,
    angles: Option<(f32, f32)>,
}

impl Side {
    pub(super) const fn keeps_direction(&self) -> bool {
        self.angles.is_none()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Look {
    pub(super) sides: Vec<Side>,
    style: Option<ImageStyle>,
}

/// The pictures of one image side by side, and where each one is: `[x, y, width, height]`.
pub(super) struct Sheet {
    pub(super) size: [usize; 2],
    pub(super) rgb: Vec<u8>,
    pub(super) cells: Vec<[usize; 4]>,
}

impl Look {
    /// The camera and switches `request` asks for, or none when it shows what the window does.
    pub(super) fn of(request: &ImageRequest) -> Result<Option<Self>, LookRefusal> {
        let sides = match (request.view, request.look_from) {
            (None, None) if request.style.is_none() => return Ok(None),
            (Some(_), Some(_)) => return Err(LookRefusal::ViewAndDirection),
            (None, None) => vec![Side {
                name: "window",
                angles: None,
            }],
            (Some(view), None) => view
                .sides()
                .into_iter()
                .map(|(name, command)| Side {
                    name,
                    angles: standard_view(command).map(|(yaw, pitch, _)| (yaw, pitch)),
                })
                .collect(),
            (None, Some(direction)) => vec![Side {
                name: "look_from",
                angles: Some(angles_from(direction).ok_or(LookRefusal::NoDirection)?),
            }],
        };
        if request.capture_mode == CaptureMode::VisibleViewport {
            return Err(LookRefusal::VisibleViewport);
        }
        Ok(Some(Self {
            sides,
            style: request.style,
        }))
    }

    /// What one picture is painted on: the window's shape at the size it has in the image, so
    /// nothing is scaled down afterwards.
    pub(super) fn canvas(&self, window: Rect, max_side_px: u32) -> Rect {
        let longest = if self.sides.len() > 1 {
            max_side_px.saturating_sub(GAP_PX.into()) / 2
        } else {
            max_side_px
        };
        let longest = f32::from(u16::try_from(longest).unwrap_or(u16::MAX));
        let scale = longest / window.size().max_elem().max(1.0);
        let size = (window.size() * scale).round().max(Vec2::splat(1.0));
        Rect::from_min_size(Pos2::ZERO, size + Vec2::splat(2.0 * MARGIN))
    }

    /// `pictures`, one per side and all of one size, as one image.
    pub(super) fn sheet(&self, pictures: Vec<Picture>) -> Sheet {
        let columns = pictures.len().clamp(1, 2);
        let gap = usize::from(GAP_PX);
        let [w, h] = pictures.first().map_or([0, 0], |picture| picture.size);
        let rows = pictures.len().div_ceil(columns);
        let size = [
            w * columns + gap * (columns - 1),
            h * rows + gap * rows.saturating_sub(1),
        ];
        let mut rgb = vec![GAP_RGB; size[0] * size[1] * 3];
        let mut cells = Vec::with_capacity(pictures.len());
        for (index, picture) in pictures.iter().enumerate() {
            let [x, y] = [(index % columns) * (w + gap), (index / columns) * (h + gap)];
            for (row, line) in picture.rgb.chunks_exact(w * 3).enumerate() {
                let start = ((y + row) * size[0] + x) * 3;
                rgb[start..start + line.len()].copy_from_slice(line);
            }
            cells.push([x, y, w, h]);
        }
        Sheet { size, rgb, cells }
    }
}

/// The yaw and pitch of a camera that sees the model from `direction`, Z up; none without a
/// direction. Straight from above or below, +Y is up in the image.
fn angles_from(direction: [f64; 3]) -> Option<(f32, f32)> {
    let [x, y, z] = single_precision(ketchup_geometry::linalg::normalize(direction)?);
    let pitch = -z.clamp(-1.0, 1.0).acos();
    let yaw = if x.hypot(y) <= f32::EPSILON {
        0.0
    } else {
        (-x).atan2(-y)
    };
    Some((yaw, pitch))
}

impl KetchupApp {
    /// Runs `paint` with the camera of `side` and the switches of `look`, framing `bounds` on
    /// `canvas`; without `bounds` the camera shows what it does in the window. The window's own
    /// camera and switches are back afterwards.
    pub(super) fn with_look<T>(
        &mut self,
        look: &Look,
        side: Side,
        canvas: Rect,
        bounds: &[(Vec3, Vec3)],
        paint: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let kept = self.camera_view_state();
        let (distance_mm, window) = (self.camera.distance_mm, self.camera.viewport_rect);
        self.camera.viewport_rect = Some(canvas);
        if let Some((yaw, pitch)) = side.angles {
            self.camera.projection_mode = ProjectionMode::Parallel;
            self.camera.yaw = yaw;
            self.camera.pitch = pitch;
        }
        if let Some(style) = look.style {
            for flag in [
                ViewFlag::Xray,
                ViewFlag::Wireframe,
                ViewFlag::Monochrome,
                ViewFlag::HiddenLine,
            ] {
                self.view.set(flag, style.flag() == Some(flag));
            }
            if style != ImageStyle::Shaded {
                self.view.set(ViewFlag::Edges, true);
            }
        }
        if !self.frame_bounds_within(bounds, MAX_IMAGE_ZOOM)
            && let Some(window) = window
        {
            // The pan is in pixels of the window.
            self.camera.pan *= canvas.size().min_elem() / window.size().min_elem().max(1.0);
        }
        self.refresh_camera_distance();
        let painted = paint(self);
        self.set_camera_view_state(kept);
        self.camera.distance_mm = distance_mm;
        self.camera.viewport_rect = window;
        painted
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AppCommand;

    fn forward((yaw, pitch): (f32, f32)) -> [f32; 3] {
        [
            -yaw.sin() * pitch.sin(),
            -yaw.cos() * pitch.sin(),
            -pitch.cos(),
        ]
    }

    /// Every named side is the direction its name says, and `look_from` the same direction
    /// turns the camera the same way.
    #[test]
    fn a_side_and_its_direction_turn_the_camera_the_same_way() {
        for (command, from) in [
            (AppCommand::ViewIso, [1.0, -1.0, 1.0]),
            (AppCommand::ViewTop, [0.0, 0.0, 2.0]),
            (AppCommand::ViewBottom, [0.0, 0.0, -1.0]),
            (AppCommand::ViewFront, [0.0, -5.0, 0.0]),
            (AppCommand::ViewBack, [0.0, 1.0, 0.0]),
            (AppCommand::ViewLeft, [-1.0, 0.0, 0.0]),
            (AppCommand::ViewRight, [1.0, 0.0, 0.0]),
        ] {
            let (yaw, pitch, _) = standard_view(command).unwrap();
            let named = forward((yaw, pitch));
            let free = forward(angles_from(from).unwrap());
            let length = from.iter().map(|c| c * c).sum::<f64>().sqrt();
            for axis in 0..3 {
                let expected = (-from[axis] / length) as f32;
                assert!(
                    (named[axis] - expected).abs() < 1e-5,
                    "{command:?} {named:?}"
                );
                assert!((free[axis] - expected).abs() < 1e-5, "{command:?} {free:?}");
            }
        }
        assert_eq!(angles_from([0.0; 3]), None);
        assert_eq!(angles_from([f64::NAN, 0.0, 1.0]), None);
    }
}
