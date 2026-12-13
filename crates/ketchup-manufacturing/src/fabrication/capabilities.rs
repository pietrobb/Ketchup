//! What each shop format carries of a part, and the one gate every export
//! passes before it writes a part: an element the format cannot carry is
//! refused by the part's name and the element, never as a generic block.

use super::*;

/// A file the projection writes for the shop.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShopFormat {
    /// The production drawing (SVG).
    Drawing,
    /// The neutral production job (JSON).
    ProductionJob,
    /// BTLx 2.3.1.
    Btlx,
    /// woodWOP MPR 4.0; a profile cut needs the vertical pocket tool.
    Woodwop { vertical_pocket_tool: bool },
    /// Shaper Origin SVG: each face of a part a handheld router cuts.
    ShaperSvg,
}

impl fmt::Display for ShopFormat {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Drawing => "the production drawing",
            Self::ProductionJob => "the production job",
            Self::Btlx => "BTLx",
            Self::Woodwop { .. } => "a woodWOP program",
            Self::ShaperSvg => "a Shaper Origin SVG",
        })
    }
}

impl ShopFormat {
    /// Whether the format writes a part of this kind: BTLx prismatic members
    /// only, the drawing every part, the others every part the shop makes
    /// (not one bought or built on site, review 2026-10-19 MF-15).
    #[must_use]
    pub fn writes(self, kind: GeneralBomItemKind) -> bool {
        match self {
            Self::Drawing => true,
            Self::Btlx => kind.is_member(),
            Self::ProductionJob | Self::Woodwop { .. } | Self::ShaperSvg => kind.is_shop_made(),
        }
    }
}

/// An element of a part a format carries, loses or refuses.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ShopElement {
    /// A copy placed mirrored: the opposite hand of its part.
    MirroredCopy,
    /// A machining operation of this kind.
    Operation(GeneralManufacturingKind),
    /// A thread tapped into a drilling, by its label.
    Thread(String),
    /// A pin hole only the pin joint of this name holds, not drilled into the part.
    PinHole(String),
    /// A hole of the pin joint of this name in a part the shop does not make
    /// (bought, built on site or outside the production scope), where the
    /// joint's other part is made (review 2026-11-09 MF-305).
    UnmadePinHole(String),
    /// A hole drilled through all: its interval is the padded Boolean cutter,
    /// not a depth a machine may drill.
    ThroughHole,
    /// A blind hole whose depth reaches the face its axis leaves the part by:
    /// drilled, it opens that face.
    HoleToFarFace,
    /// Machining that could not be described as operations (a fillet, chamfer,
    /// imported body or other cut no operation kind holds): the part's holes
    /// and cuts are unknown to every format (review 2026-10-31 MF-80).
    UndescribedMachining,
    /// A blank whose outline has an edge that is neither a line nor a
    /// circular arc (a cubic Bezier curve, a spline): no format describes the
    /// blank, so the part's machining has no frame (review 2026-11-01 MF-103,
    /// 2026-11-02 MF-121). Holes of the outline are openings cut through it.
    FreeFormBlank,
    /// A blank of lines and circular arcs that is not a rectangle (a rounded
    /// corner, an L-shaped outline): the production job and the drawing carry
    /// its outline, BTLx and woodWOP set a part up on a rectangular blank only
    /// (review 2026-11-02 MF-123).
    ShapedBlank,
    /// A cut that does not enter square through the top or the bottom face
    /// of a part: into an edge or an end, at an angle, or a cavity.
    CutNotFromAFace,
    /// A cut from a face deeper than [`SHAPER_MAX_CUT_DEPTH_MM`], all Shaper Origin
    /// plunges (R1202ac §4).
    CutDeeperThanOriginReaches,
    /// Fillets or chamfers on edges where a side of the part or of a cut
    /// meets its top or bottom face, this many: they leave the outline seen
    /// from the face as it is (operator kitchen 2026-11-28).
    EdgeFinish(usize),
    /// A slot milled into an edge or an end, inside the part's thickness,
    /// that no operation describes (a slot cutter's groove with a round
    /// bottom), by its tool's name (operator kitchen 2026-12-13).
    UndescribedEdgeCut(Option<String>),
}

impl fmt::Display for ShopElement {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MirroredCopy => formatter.write_str("a mirrored copy"),
            Self::Operation(kind) => write!(formatter, "a {} operation", kind.token()),
            Self::Thread(label) => write!(formatter, "a tapped hole ({label})"),
            Self::PinHole(joint) => write!(formatter, "a pin hole of pin joint {joint}"),
            Self::UnmadePinHole(joint) => write!(
                formatter,
                "a pin hole of pin joint {joint} in a part the shop does not make"
            ),
            Self::ThroughHole => formatter.write_str("a hole drilled through all"),
            Self::HoleToFarFace => formatter.write_str("a blind hole as deep as the part"),
            Self::UndescribedMachining => formatter.write_str("machining that is not described"),
            Self::FreeFormBlank => formatter.write_str("a blank with a free-form outline"),
            Self::ShapedBlank => formatter.write_str("a blank that is not a rectangle"),
            Self::CutNotFromAFace => {
                formatter.write_str("a cut that does not enter through a face of the part")
            }
            Self::CutDeeperThanOriginReaches => {
                write!(formatter, "a cut deeper than {SHAPER_MAX_CUT_DEPTH_MM} mm")
            }
            Self::EdgeFinish(1) => formatter.write_str("a fillet or chamfer of an edge"),
            Self::EdgeFinish(count) => write!(formatter, "{count} fillets or chamfers of edges"),
            Self::UndescribedEdgeCut(None) => {
                formatter.write_str("a slot into an edge that is not described as machining")
            }
            Self::UndescribedEdgeCut(Some(name)) => write!(
                formatter,
                "the slot {name} into an edge, not described as machining"
            ),
        }
    }
}

/// What a format does with an element.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Carriage {
    Carries,
    /// Written, but the machine may not make it: the loss report says why.
    Loses(&'static str),
    /// Not written, for this reason and with this way out.
    Refuses(&'static str),
}

const MIRRORED_COPY: &str = "its machining is given for a proper placement of the part, so the \
     opposite hand would be made as the original; make the mirrored part its own definition";
pub(super) const BTLX_THREAD_LOSS: &str = "BTLx 2.3.1 has no tapping processing; each thread is \
     only the Drilling's Comment and its ThreadSize, ThreadPitch and ThreadDepth user attributes, \
     and a machine that ignores them drills the core hole without the thread";
const WOODWOP_THREAD: &str = "its drilling macro drills the core hole only, so the part would be \
     made without the thread; export BTLx or the production job, which carry the thread, or \
     remove the thread";
const UNDRILLED_PIN_HOLE: &str = "it takes only the machining modelled in the part, and the \
     joint's holes are not drilled into it; drill them into the parts (pin joint holes: drill), \
     or export a woodWOP program or the production job, which drill the joint's holes";
pub(super) const UNMADE_PIN_HOLE: &str = "the joint's holes are drilled into its made part only; \
     this part is bought, built on site or outside the production scope, so no file drills its \
     holes; drill them before assembly, or make the part";
const THROUGH_HOLE: &str = "it drills only holes with a depth that stops inside the part, and a \
     through-all hole has no machine depth, only the Boolean cutter that runs past the part; choose \
     the vertical pocket tool number, so the router mills it as a round pocket that leaves 1 mm to \
     finish by hand, or export BTLx, which drills it through the stock, or the production job or \
     the drawing, which carry the hole as through-all";
const WOODWOP_HOLE_TO_FAR_FACE: &str = "its drilling macros drill only holes that stop inside \
     the part, and this hole's depth reaches the opposite face; choose the vertical pocket tool \
     number, so the router mills it as a round pocket that leaves 1 mm to finish by hand, make it \
     shallower than the part, or export BTLx or the production job, which drill it through";
/// Printed on the drawing of a part whose machining is not described.
pub(super) const DRAWING_UNDESCRIBED: &str = "the drawing shows the part's outline only, \
     without its holes and cuts; do not machine the part from this drawing";
pub(super) const UNDESCRIBED: &str = "the part's cuts could not be described as drillings, profile or \
     through cuts, so it would be made without them; model its machining as holes, pockets and \
     cuts, or make it from the model";
const FREE_FORM_BLANK: &str = "the outline of the part's blank or of an opening in it has a \
     free-form edge (a Bezier curve or a spline), and a blank is an outline of lines and circular \
     arcs, so its holes and cuts have no frame; make the outlines of lines and arcs, or make the \
     part from the model";
const WOODWOP_SHAPED_BLANK: &str = "this part's outline has arcs or edges off its rectangle, \
     which a woodWOP program mills with the router from the rectangle sawn around it; choose the \
     vertical pocket tool number for the router, or export the production job, which carries the \
     outline";
const WOODWOP_EDGE_OUTLINE: &str = "this part's outline has arcs or edges off its \
     rectangle and is drawn on its edge, so the router, which mills from the face, does not see \
     it; draw the outline on the part's face and extrude it by the thickness, or export the \
     production job, which carries the outline";
const BTLX_SHAPED_BLANK: &str = "a BTLx part is a rectangular raw member, and this part's \
     outline has arcs or edges off its rectangle, which BTLx would not cut; export the production \
     job, which carries the outline, or make the member's cross-section a rectangle";
const WOODWOP_PROFILE_WITHOUT_TOOL: &str =
    "a profile cut is milled as a vertical pocket; choose the vertical pocket tool number";
const WOODWOP_OTHER_CUT: &str =
    "woodWOP takes drillings and vertical pockets only; export BTLx or the production job";
const WOODWOP_THROUGH_CUT: &str = "this part has an opening cut through it, which a \
     woodWOP program mills with the router as a pocket that leaves 1 mm to finish by hand when the \
     opening is round or a rectangle along the part's edges, its corners rounded alike or square; \
     choose the vertical pocket tool number and draw the opening so, or export BTLx or the \
     production job, which carry the opening";
const SHAPER_THREAD: &str = "Origin cuts the core hole of the thread only; tap the thread by \
     hand after cutting";
pub(super) const SHAPER_NOT_FROM_A_FACE: &str = "Origin stands on a face of the part and cuts \
     straight down, so it makes only a cut that enters through a face square to it; cut this one \
     (into an edge, an end or at an angle) by other means, or model it as a cut from a face";
/// The deepest Shaper Origin cuts: its plunge.
pub const SHAPER_MAX_CUT_DEPTH_MM: f64 = 43.0;
pub(super) const SHAPER_DEEP_CUT: &str = "Origin cuts at most 43 mm deep, so it leaves the rest \
     of this cut; cut it through from the other face, or by other means";
const SHAPER_EDGE_FINISH: &str = "Origin cuts the outline and the cuts with square edges; round \
     or bevel those edges afterwards with a roundover or chamfer bit or by hand";
pub(super) const SHAPER_EDGE_CUT: &str = "Origin stands on a face of the part and cuts straight down, so it \
     does not make a slot inside the thickness of an edge; cut it afterwards with a slot cutter or \
     by hand as the model shows it, since the drawing gives the part's outline only";
pub(super) const SHAPER_FINISHED_SIDE_PROFILE: &str = "the outline of this part is drawn on its \
     edge, so a fillet or chamfer larger than 2 mm of its ends changes the outline Origin would \
     cut; draw the outline on the part's face and extrude it by the thickness, or make the part \
     from the model";
pub(super) const SHAPER_SIDE_PROFILE: &str = "the outline of this part is drawn on its edge, not \
     on the face Origin stands on, and is not a rectangle with corners or ends rounded by at most \
     2 mm; draw the outline on the part's face and extrude it by the thickness, or make the part \
     from the model";
pub(super) const SHAPER_ROUNDED_SIDE_PROFILE: &str = "the outline of this part is drawn on its \
     edge with corners or ends rounded by at most 2 mm, which Origin cannot cut from the face; it \
     cuts the blank square, so round those edges afterwards with a roundover bit or by hand, as \
     in the model, before fitting the part";

/// The capability table: what `format` does with `element`.
#[must_use]
pub fn carriage(format: ShopFormat, element: &ShopElement) -> Carriage {
    use GeneralManufacturingKind as Kind;
    match (format, element) {
        (_, ShopElement::UnmadePinHole(_)) => Carriage::Loses(UNMADE_PIN_HOLE),
        (
            ShopFormat::Drawing,
            ShopElement::UndescribedMachining
            | ShopElement::FreeFormBlank
            | ShopElement::EdgeFinish(_)
            | ShopElement::UndescribedEdgeCut(_),
        ) => Carriage::Loses(DRAWING_UNDESCRIBED),
        (ShopFormat::ShaperSvg, ShopElement::EdgeFinish(_)) => Carriage::Loses(SHAPER_EDGE_FINISH),
        (ShopFormat::ShaperSvg, ShopElement::UndescribedEdgeCut(_)) => {
            Carriage::Loses(SHAPER_EDGE_CUT)
        }
        // The other formats know a finished part as undescribed only.
        (
            _,
            ShopElement::UndescribedMachining
            | ShopElement::EdgeFinish(_)
            | ShopElement::UndescribedEdgeCut(_),
        ) => Carriage::Refuses(UNDESCRIBED),
        (_, ShopElement::FreeFormBlank) => Carriage::Refuses(FREE_FORM_BLANK),
        (
            ShopFormat::Woodwop {
                vertical_pocket_tool: true,
            },
            ShopElement::ShapedBlank,
        ) => Carriage::Carries,
        (ShopFormat::Woodwop { .. }, ShopElement::ShapedBlank) => {
            Carriage::Refuses(WOODWOP_SHAPED_BLANK)
        }
        // The router mills a cut through the part as a pocket leaving a skin.
        (
            ShopFormat::Woodwop {
                vertical_pocket_tool: true,
            },
            ShopElement::ThroughHole
            | ShopElement::HoleToFarFace
            | ShopElement::Operation(Kind::ThroughCut),
        ) => Carriage::Carries,
        (ShopFormat::Btlx, ShopElement::ShapedBlank) => Carriage::Refuses(BTLX_SHAPED_BLANK),
        (ShopFormat::ProductionJob, ShopElement::ShapedBlank) => Carriage::Carries,
        (
            ShopFormat::ShaperSvg,
            ShopElement::ShapedBlank
            | ShopElement::ThroughHole
            | ShopElement::HoleToFarFace
            // A Boolean prism cut is a profile cut too; the face layout
            // decides whether Origin can make it from a face.
            | ShopElement::Operation(_),
        ) => Carriage::Carries,
        (ShopFormat::ShaperSvg, ShopElement::Thread(_)) => Carriage::Loses(SHAPER_THREAD),
        (ShopFormat::ShaperSvg, ShopElement::PinHole(_)) => Carriage::Refuses(UNDRILLED_PIN_HOLE),
        // A worktop is cut with its end groove left to a slot cutter.
        (ShopFormat::ShaperSvg, ShopElement::CutNotFromAFace) => {
            Carriage::Loses(SHAPER_NOT_FROM_A_FACE)
        }
        // Every other format sets a cut into an edge or an end up as it is.
        (_, ShopElement::CutNotFromAFace) => Carriage::Carries,
        (ShopFormat::ShaperSvg, ShopElement::CutDeeperThanOriginReaches) => {
            Carriage::Loses(SHAPER_DEEP_CUT)
        }
        (_, ShopElement::CutDeeperThanOriginReaches) => Carriage::Carries,
        (ShopFormat::Drawing | ShopFormat::Btlx, ShopElement::PinHole(_)) => {
            Carriage::Refuses(UNDRILLED_PIN_HOLE)
        }
        (ShopFormat::ProductionJob | ShopFormat::Woodwop { .. }, ShopElement::PinHole(_))
        | (ShopFormat::Drawing, _)
        | (ShopFormat::ProductionJob | ShopFormat::Btlx, ShopElement::Operation(_))
        | (
            ShopFormat::ProductionJob,
            ShopElement::Thread(_) | ShopElement::ThroughHole | ShopElement::HoleToFarFace,
        )
        | (ShopFormat::Btlx, ShopElement::ThroughHole | ShopElement::HoleToFarFace)
        | (ShopFormat::Woodwop { .. }, ShopElement::Operation(Kind::Stock | Kind::CircularDrill))
        | (
            ShopFormat::Woodwop {
                vertical_pocket_tool: true,
            },
            ShopElement::Operation(Kind::ProfileCut),
        ) => Carriage::Carries,
        (_, ShopElement::MirroredCopy) => Carriage::Refuses(MIRRORED_COPY),
        (ShopFormat::Woodwop { .. }, ShopElement::ThroughHole) => Carriage::Refuses(THROUGH_HOLE),
        (ShopFormat::Woodwop { .. }, ShopElement::HoleToFarFace) => {
            Carriage::Refuses(WOODWOP_HOLE_TO_FAR_FACE)
        }
        (ShopFormat::Btlx, ShopElement::Thread(_)) => Carriage::Loses(BTLX_THREAD_LOSS),
        (ShopFormat::Woodwop { .. }, ShopElement::Thread(_)) => Carriage::Refuses(WOODWOP_THREAD),
        (ShopFormat::Woodwop { .. }, ShopElement::Operation(Kind::ProfileCut)) => {
            Carriage::Refuses(WOODWOP_PROFILE_WITHOUT_TOOL)
        }
        (ShopFormat::Woodwop { .. }, ShopElement::Operation(Kind::ThroughCut)) => {
            Carriage::Refuses(WOODWOP_THROUGH_CUT)
        }
        (ShopFormat::Woodwop { .. }, ShopElement::Operation(_)) => {
            Carriage::Refuses(WOODWOP_OTHER_CUT)
        }
    }
}

/// An element a format writes but a machine may not make.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ShopLoss {
    pub part: String,
    pub element: ShopElement,
    pub reason: &'static str,
}

impl GeneralFabricationProjection {
    /// The gate every export passes before it writes a part: the copies,
    /// operations and threads of each part `format` writes are looked up in
    /// the capability table for `format`. The first element refused is named with its part;
    /// the elements written at a loss are returned for the loss report.
    ///
    /// # Errors
    /// [`GeneralFabricationError::CannotCarry`] for a refused element, or
    /// the placement error of a copy that does not resolve or is scaled.
    pub fn admit(
        &self,
        snapshot: &Snapshot,
        format: ShopFormat,
    ) -> Result<Vec<ShopLoss>, GeneralFabricationError> {
        let mut losses = Vec::new();
        let pin_holes = undrilled_pin_holes(snapshot)?;
        for row in self
            .bom
            .rows
            .iter()
            .filter(|row| format.writes(row.item_kind))
        {
            losses.extend(self.admit_row(snapshot, format, row, &pin_holes)?);
        }
        losses.extend(self.unmade_pin_holes(snapshot, format));
        Ok(losses)
    }

    /// The gate of one BOM row `format` writes: its elements written at a
    /// loss, or the first one refused (review 2026-11-08 §5.2: the partial
    /// HOMAG package names that part and programs the others).
    pub(super) fn admit_row(
        &self,
        snapshot: &Snapshot,
        format: ShopFormat,
        row: &GeneralBomRow,
        pin_holes: &[(&PinJointContract, PinHole)],
    ) -> Result<Vec<ShopLoss>, GeneralFabricationError> {
        let mut losses = Vec::new();
        let part = snapshot
            .definition(row.definition_id)
            .map_or_else(String::new, |definition| definition.name().to_owned());
        let mut elements = Vec::new();
        if row.mirrored || copies_are_mirrored(snapshot, row)? {
            elements.push(ShopElement::MirroredCopy);
        }
        if self.manufacturing.free_form_sources.contains(&row.source) {
            elements.push(ShopElement::FreeFormBlank);
        } else if self.manufacturing.undescribed_sources.contains(&row.source) {
            // No finish left out: Shaper makes the part whole (a round outline
            // cut), but for the slots it names once it has laid the part out.
            match self.manufacturing.edge_finishes(format, &row.source) {
                Some(finishes) if finishes.count == 0 => {}
                Some(finishes) => elements.push(ShopElement::EdgeFinish(finishes.count)),
                None => elements.push(ShopElement::UndescribedMachining),
            }
        }
        let operations = self.manufacturing.row_operations(format, row);
        let stock = operations
            .iter()
            .find(|operation| operation.kind == GeneralManufacturingKind::Stock);
        let pin_hole = pin_holes
            .iter()
            .find(|(_, hole)| row.instances.contains(&hole.instance_path));
        let blank = stock.and_then(|stock| rectangular_stock(&stock.machining));
        // A piece with nothing to machine gets no woodWOP program, so its
        // blank cannot refuse the package (review 2026-11-03 MF-141); with
        // the router its outline off the rectangle is milled.
        let router = ShopFormat::Woodwop {
            vertical_pocket_tool: true,
        };
        if matches!(format, ShopFormat::Woodwop { .. })
            && stock.is_some()
            && (blank.is_some() || format != router)
            && !elements.iter().any(|element| {
                matches!(
                    element,
                    ShopElement::FreeFormBlank | ShopElement::UndescribedMachining
                )
            })
            && operations.len() == 1
            && pin_hole.is_none()
        {
            return Ok(losses);
        }
        if let Some(stock) = stock.filter(|_| blank.is_none())
            && !elements.contains(&ShopElement::FreeFormBlank)
        {
            if format == router && woodwop_part::shaped_stock_frame(&stock.machining).is_none() {
                return Err(GeneralFabricationError::CannotCarry {
                    format,
                    part,
                    element: ShopElement::ShapedBlank,
                    reason: WOODWOP_EDGE_OUTLINE,
                });
            }
            elements.push(ShopElement::ShapedBlank);
        }
        for operation in operations {
            if format == router
                && operation.kind == GeneralManufacturingKind::ThroughCut
                && !woodwop_part::mills_through(&operation.machining)
            {
                return Err(GeneralFabricationError::CannotCarry {
                    format,
                    part,
                    element: ShopElement::Operation(operation.kind),
                    reason: WOODWOP_THROUGH_CUT,
                });
            }
            elements.push(ShopElement::Operation(operation.kind));
            if let GeneralMachiningGeometry::CircularDrill { through: true, .. } =
                operation.machining
            {
                elements.push(ShopElement::ThroughHole);
            }
            if blank.is_some_and(|blank| reaches_far_face(blank, &operation.machining)) {
                elements.push(ShopElement::HoleToFarFace);
            }
            if let Some(thread) = &operation.thread {
                elements.push(ShopElement::Thread(thread.label()));
            }
        }
        if let Some((joint, _)) = pin_hole {
            elements.push(ShopElement::PinHole(joint.name.clone()));
        }
        for element in elements {
            match carriage(format, &element) {
                Carriage::Carries => {}
                Carriage::Loses(reason) => losses.push(ShopLoss {
                    part: part.clone(),
                    element,
                    reason,
                }),
                Carriage::Refuses(reason) => {
                    return Err(GeneralFabricationError::CannotCarry {
                        format,
                        part,
                        element,
                        reason,
                    });
                }
            }
        }
        Ok(losses)
    }

    /// The pin joints that join a part `format` writes to one the shop does
    /// not make and `format` does not write: the made side is drilled, the
    /// other part's holes are lost (review 2026-11-09 MF-305). Of the whole
    /// model, so once per export, not once per part.
    #[must_use]
    pub fn unmade_pin_holes(&self, snapshot: &Snapshot, format: ShopFormat) -> Vec<ShopLoss> {
        let in_row = |path: &InstancePath, kind: &dyn Fn(GeneralBomItemKind) -> bool| {
            self.bom
                .rows
                .iter()
                .any(|row| kind(row.item_kind) && row.instances.contains(path))
        };
        let written = |path: &InstancePath| in_row(path, &|kind| format.writes(kind));
        let unmade = |path: &InstancePath| {
            !written(path) && !in_row(path, &GeneralBomItemKind::is_shop_made)
        };
        let mut losses = Vec::new();
        for joint in snapshot.pin_joints() {
            let sides = [&joint.first.instance_path, &joint.second.instance_path];
            for (side, other) in [(sides[0], sides[1]), (sides[1], sides[0])] {
                if unmade(side) && written(other) {
                    let part = snapshot
                        .resolve_instance_path(side)
                        .ok()
                        .and_then(|resolved| snapshot.definition(resolved.definition_id))
                        .map_or_else(String::new, |definition| definition.name().to_owned());
                    losses.push(ShopLoss {
                        part,
                        element: ShopElement::UnmadePinHole(joint.name.clone()),
                        reason: UNMADE_PIN_HOLE,
                    });
                }
            }
        }
        losses
    }
}

/// The pin holes only their pin joint holds, with the joint. A joint whose
/// holes are drilled into its parts adds none: those pockets are the parts'
/// own drilling operations, so every format machines them once.
pub(super) fn undrilled_pin_holes(
    snapshot: &Snapshot,
) -> Result<Vec<(&PinJointContract, PinHole)>, GeneralFabricationError> {
    let mut holes = Vec::new();
    for joint in snapshot
        .pin_joints()
        .filter(|joint| joint.physical_hole_pairs.is_none())
    {
        let projection = project_pin_joint_contract(snapshot, joint)
            .map_err(GeneralFabricationError::PinJoint)?;
        for pair in projection.pairs {
            holes.push((joint, pair.first));
            holes.push((joint, pair.second));
        }
    }
    Ok(holes)
}

/// Whether a copy of `row` is placed mirrored; a scaled or sheared copy is
/// refused by its own error.
fn copies_are_mirrored(
    snapshot: &Snapshot,
    row: &GeneralBomRow,
) -> Result<bool, GeneralFabricationError> {
    let mut mirrored = false;
    for instance_path in &row.instances {
        let resolved = snapshot
            .resolve_instance_path(instance_path)
            .map_err(GeneralFabricationError::UnresolvedInstance)?;
        if resolved.definition_id != row.definition_id {
            return Err(GeneralFabricationError::ExportBlocked(
                ExportBlock::UnusablePlacement,
            ));
        }
        if !is_production_transform(resolved.world_transform) {
            ScaledPlacement::check(instance_path.root_occurrence(), resolved.world_transform)
                .map_err(GeneralFabricationError::ScaledPlacement)?;
            mirrored = true;
        }
    }
    Ok(mirrored)
}

/// Whether a blind drilling ends on or past a face of the blank its axis
/// runs towards, as BTLx drills it through.
fn reaches_far_face(blank: StockBlank, drilling: &GeneralMachiningGeometry) -> bool {
    let GeneralMachiningGeometry::CircularDrill {
        frame,
        center_mm,
        through: false,
        end_mm,
        ..
    } = drilling
    else {
        return false;
    };
    let tolerance = blank.extents_mm.into_iter().fold(1.0_f64, f64::max) * ROUNDING;
    let end = blank.local(std::array::from_fn(|axis| {
        frame.origin_mm[axis]
            + frame.x_axis[axis] * center_mm[0]
            + frame.y_axis[axis] * center_mm[1]
            + frame.normal[axis] * end_mm
    }));
    (0..3).any(|axis| {
        (frame.normal[axis] > ROUNDING && end[axis] >= blank.extents_mm[axis] - tolerance)
            || (frame.normal[axis] < -ROUNDING && end[axis] <= tolerance)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn woodwop_mills_profiles_only_with_its_pocket_tool_and_cuts_nothing_else() {
        use GeneralManufacturingKind as Kind;
        let carries = |tool, kind| {
            carriage(
                ShopFormat::Woodwop {
                    vertical_pocket_tool: tool,
                },
                &ShopElement::Operation(kind),
            ) == Carriage::Carries
        };
        assert!(carries(false, Kind::CircularDrill) && carries(false, Kind::Stock));
        assert!(!carries(false, Kind::ProfileCut) && carries(true, Kind::ProfileCut));
        // The router mills an opening through the part as a pocket (#2706).
        assert!(!carries(false, Kind::ThroughCut) && carries(true, Kind::ThroughCut));
        assert!(!carries(true, Kind::BooleanCut));
        for kind in [Kind::ThroughCut, Kind::BooleanCut, Kind::ProfileCut] {
            assert_eq!(
                carriage(ShopFormat::Btlx, &ShopElement::Operation(kind)),
                Carriage::Carries
            );
        }
    }

    /// Review 2026-11-06 r23 P3: a round opening through a part was refused
    /// with "woodWOP takes drillings and vertical pockets only", which a
    /// round hole looks like. The refusal names the opening and the way out.
    #[test]
    fn woodwop_names_an_opening_cut_through_a_part() {
        let Carriage::Refuses(reason) = carriage(
            ShopFormat::Woodwop {
                vertical_pocket_tool: false,
            },
            &ShopElement::Operation(GeneralManufacturingKind::ThroughCut),
        ) else {
            panic!("woodWOP carried a through cut without the router");
        };
        assert!(reason.contains("opening cut through it"), "{reason}");
        assert!(
            reason.contains("vertical pocket tool number") && reason.contains("BTLx"),
            "{reason}"
        );
    }

    #[test]
    fn only_woodwop_without_the_router_refuses_a_through_all_hole() {
        let woodwop = |router| ShopFormat::Woodwop {
            vertical_pocket_tool: router,
        };
        for (format, carried) in [
            (ShopFormat::Drawing, true),
            (ShopFormat::ProductionJob, true),
            (ShopFormat::Btlx, true),
            (woodwop(true), true),
            (woodwop(false), false),
        ] {
            let carriage = carriage(format, &ShopElement::ThroughHole);
            assert_eq!(carriage == Carriage::Carries, carried, "{format}");
            assert!(
                carried || carriage == Carriage::Refuses(THROUGH_HOLE),
                "{format}"
            );
        }
    }
}
