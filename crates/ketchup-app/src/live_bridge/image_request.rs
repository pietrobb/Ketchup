//! What a client asks of the window's camera and of one CAD image.

use super::{EntityKind, Stamp};
use crate::{AppCommand, ViewFlag};
use serde::{Deserialize, Serialize};

/// Where the window's own camera goes.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum View {
    Iso,
    Top,
    Bottom,
    Front,
    Back,
    Left,
    Right,
    ZoomFit,
}

impl View {
    pub(super) const fn command(self) -> AppCommand {
        match self {
            Self::Iso => AppCommand::ViewIso,
            Self::Top => AppCommand::ViewTop,
            Self::Bottom => AppCommand::ViewBottom,
            Self::Front => AppCommand::ViewFront,
            Self::Back => AppCommand::ViewBack,
            Self::Left => AppCommand::ViewLeft,
            Self::Right => AppCommand::ViewRight,
            Self::ZoomFit => AppCommand::ZoomFit,
        }
    }
}

/// What a client asks of one CAD image; it answers only after a painted frame.
///
/// With `view`, `look_from` or `style` the image has a camera and display switches of its
/// own and the window keeps what it shows.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ImageRequest {
    #[serde(default)]
    pub expected: Option<Stamp>,
    pub image_protocol_version: u32,
    pub capture_mode: CaptureMode,
    pub max_side_px: u32,
    #[serde(default)]
    pub framing: ImageFraming,
    #[serde(default)]
    pub detail_target: Option<ImageDetailTarget>,
    #[serde(default)]
    pub view: Option<ImageView>,
    /// The direction from the model to the eye, of any length.
    #[serde(default)]
    pub look_from: Option<[f64; 3]>,
    #[serde(default)]
    pub style: Option<ImageStyle>,
}

/// The side an image looks from, whatever the window shows.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ImageView {
    Iso,
    Top,
    Bottom,
    Front,
    Back,
    Left,
    Right,
    /// Top and iso above front and right, in one image.
    Four,
}

impl ImageView {
    /// The sides in the image, row by row, by name and window command.
    pub(super) fn sides(self) -> Vec<(&'static str, AppCommand)> {
        vec![match self {
            Self::Iso => ("iso", AppCommand::ViewIso),
            Self::Top => ("top", AppCommand::ViewTop),
            Self::Bottom => ("bottom", AppCommand::ViewBottom),
            Self::Front => ("front", AppCommand::ViewFront),
            Self::Back => ("back", AppCommand::ViewBack),
            Self::Left => ("left", AppCommand::ViewLeft),
            Self::Right => ("right", AppCommand::ViewRight),
            Self::Four => {
                return [Self::Top, Self::Iso, Self::Front, Self::Right]
                    .into_iter()
                    .flat_map(Self::sides)
                    .collect();
            }
        }]
    }
}

/// How an image paints the faces, whatever the window shows.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ImageStyle {
    Shaded,
    Xray,
    Wireframe,
    HiddenLine,
}

impl ImageStyle {
    /// The display switch of the style; the ordinary shaded faces have none.
    pub(super) const fn flag(self) -> Option<ViewFlag> {
        match self {
            Self::Shaded => None,
            Self::Xray => Some(ViewFlag::Xray),
            Self::Wireframe => Some(ViewFlag::Wireframe),
            Self::HiddenLine => Some(ViewFlag::HiddenLine),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CaptureMode {
    #[default]
    Offscreen,
    VisibleViewport,
}

impl CaptureMode {
    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::Offscreen => "offscreen",
            Self::VisibleViewport => "visible_viewport",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ImageFraming {
    #[default]
    Viewport,
    Selection,
    DetailSelection,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ImageDetailTarget {
    pub occurrence_id: u64,
    pub kind: EntityKind,
    pub entity_id: u64,
}

impl ImageFraming {
    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::Viewport => "viewport",
            Self::Selection => "selection",
            Self::DetailSelection => "detail_selection",
        }
    }
}
