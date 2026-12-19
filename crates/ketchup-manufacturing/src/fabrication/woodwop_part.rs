//! The macros of the woodWOP program of one part, shared by the program of one
//! part and each program of the production package (review 2026-11-08 MF-140).

use super::*;

pub(super) fn woodwop_coordinate(
    definition_coordinate: [f64; 3],
    stock_frame: WoodwopStockFrame,
) -> [f64; 3] {
    let mut point = woodwop_direction(stock_frame.blank.local(definition_coordinate), stock_frame);
    if stock_frame.rotate_xy {
        point[0] += stock_frame.dimensions_mm[0];
    }
    if stock_frame.reversed_y ^ stock_frame.turned_over ^ stock_frame.rotate_xy {
        point[1] += stock_frame.dimensions_mm[1];
    }
    if stock_frame.turned_over {
        point[2] += stock_frame.dimensions_mm[2];
    }
    point
}

pub(super) fn woodwop_direction(
    definition_vector: [f64; 3],
    stock_frame: WoodwopStockFrame,
) -> [f64; 3] {
    let mut vector = stock_frame
        .definition_axes
        .map(|axis| definition_vector[axis]);
    if stock_frame.reversed_y {
        vector[1] = -vector[1];
    }
    if stock_frame.turned_over {
        vector[1] = -vector[1];
        vector[2] = -vector[2];
    }
    if stock_frame.rotate_xy {
        vector[0] = -vector[0];
        vector[1] = -vector[1];
    }
    vector
}

mod contour;
mod setup_sheet;
mod through;
pub(super) use contour::shaped_stock_frame;
use setup_sheet::SetupSheet;
pub(super) use through::mills_through;

/// Whether a woodWOP program takes an operation of `kind` (with the router
/// only a pocket or a cut through the part).
pub(super) fn woodwop_takes(kind: GeneralManufacturingKind) -> bool {
    matches!(
        kind,
        GeneralManufacturingKind::CircularDrill
            | GeneralManufacturingKind::ProfileCut
            | GeneralManufacturingKind::ThroughCut
    )
}

/// The woodWOP program of one part: its stock frame, the contours the outline
/// macros of a blank that is not a rectangle mill, and its macros.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct WoodwopProgram {
    pub(super) frame: WoodwopStockFrame,
    pub(super) contours: String,
    pub(super) macros: Vec<String>,
}

/// Whether the woodWOP program of a part mills its outline: its blank is not
/// a rectangle and a router tool is chosen, so the program is set up on the
/// rectangle around the outline, sawn first, and mills the rest of it.
pub(super) fn mills_outline(stock: &GeneralMachiningGeometry, tool: Option<u32>) -> bool {
    tool.is_some() && rectangular_stock(stock).is_none()
}

/// The woodWOP program of one part of `stock`: its drillings and pockets,
/// the holes of its logical pin joints and, with a router tool, the outline of
/// a blank that is not a rectangle. The program of one part and each program
/// of the production package are written by it alike (review 2026-11-08
/// MF-140: the program of one part left the pin holes out).
pub(super) fn woodwop_program(
    stock: &GeneralMachiningGeometry,
    machining: &[&GeneralManufacturingOperation],
    holes: &[&PinHole],
    pocket_tool: Option<u32>,
) -> Result<WoodwopProgram, GeneralFabricationError> {
    woodwop_setup_program(stock, machining, holes, pocket_tool, true, false)
}

/// The woodWOP programs of one part: one setup, or a part machined from both
/// faces as setups A, laid underside up for what enters its underside, and B,
/// laid top up for the rest and its outline, as JAF Holz programs it (#2706).
pub(super) fn woodwop_programs(
    stock: &GeneralMachiningGeometry,
    machining: &[&GeneralManufacturingOperation],
    holes: &[&PinHole],
    pocket_tool: Option<u32>,
    jaf_world: Option<Transform>,
) -> Result<Vec<(Option<WoodwopSide>, WoodwopProgram)>, GeneralFabricationError> {
    match woodwop_program(stock, machining, holes, pocket_tool) {
        Err(GeneralFabricationError::DrilledFromBothFaces { .. }) => {}
        one => return one.map(|program| vec![(None, program)]),
    }
    let unsupported = || GeneralFabricationError::ExportBlocked(ExportBlock::UnsupportedMachining);
    let frame = woodwop_stock_frame(stock)
        .or_else(|| contour::shaped_stock_frame(stock))
        .ok_or_else(unsupported)?;
    let from_below = |normal: [f64; 3]| woodwop_direction(normal, frame)[2] >= 1.0 - ROUNDING;
    let (below, above): (Vec<_>, Vec<_>) = machining.iter().copied().partition(|operation| {
        !through::cuts_through(operation)
            && machining_normals(std::iter::once(*operation), std::iter::empty())
                .into_iter()
                .any(from_below)
    });
    let (holes_below, holes_above): (Vec<_>, Vec<_>) = holes
        .iter()
        .copied()
        .partition(|hole| from_below(hole.inward_unit_local));
    // A standard setup has already flipped Y and Z on A. To keep the
    // front on the supports rotate that setup in-plane, not just its X.
    let (rotate_a, rotate_b) = if let Some(world) = jaf_world {
        let unit = |axis| std::array::from_fn(|i| if i == axis { 1.0 } else { 0.0 });
        let [x, y, z] = frame
            .definition_axes
            .map(|axis| world.transform_vector(unit(axis)));
        if x[0].abs() < 1.0 - ROUNDING || y[1].abs() < 1.0 - ROUNDING || z[2] < 1.0 - ROUNDING {
            return Err(GeneralFabricationError::ExportBlocked(
                ExportBlock::UnusablePlacement,
            ));
        }
        let back_at_zero = (y[1] < 0.0) ^ frame.reversed_y;
        (!back_at_zero, back_at_zero)
    } else {
        (false, false)
    };
    let a = woodwop_setup_program(stock, &below, &holes_below, pocket_tool, false, rotate_a)?;
    let b = woodwop_setup_program(stock, &above, &holes_above, pocket_tool, true, rotate_b)?;
    Ok(vec![(Some(WoodwopSide::A), a), (Some(WoodwopSide::B), b)])
}

/// The setup of a part machined from both faces a program machines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum WoodwopSide {
    /// Laid underside up.
    A,
    /// Laid top up, after A.
    B,
}

/// The program of one setup of a part, milling its outline with `outline`.
fn woodwop_setup_program(
    stock: &GeneralMachiningGeometry,
    machining: &[&GeneralManufacturingOperation],
    holes: &[&PinHole],
    pocket_tool: Option<u32>,
    outline: bool,
    rotate_xy: bool,
) -> Result<WoodwopProgram, GeneralFabricationError> {
    let unsupported = || GeneralFabricationError::ExportBlocked(ExportBlock::UnsupportedMachining);
    let shaped = mills_outline(stock, pocket_tool);
    let stock_frame = if shaped {
        contour::shaped_stock_frame(stock)
    } else {
        woodwop_stock_frame(stock)
    }
    .ok_or_else(unsupported)?;
    let stock_frame = WoodwopStockFrame {
        rotate_xy,
        ..stock_frame
    };
    let (frame, mut macros) = woodwop_part_macros(stock_frame, machining, holes, pocket_tool)?;
    let mut contours = String::new();
    if let Some(tool) = pocket_tool.filter(|_| shaped && outline) {
        let outline = contour::outline(stock, frame, tool).ok_or_else(unsupported)?;
        contours = outline.contours;
        macros.extend(outline.macros);
    }
    Ok(WoodwopProgram {
        frame,
        contours,
        macros,
    })
}

/// The woodWOP stock frame of a rectangular blank.
pub(super) fn woodwop_stock_frame(
    geometry: &GeneralMachiningGeometry,
) -> Option<WoodwopStockFrame> {
    rectangular_stock(geometry).map(woodwop_blank_frame)
}

/// The woodWOP frame of `blank`: X along its longest extent, Z its thickness.
fn woodwop_blank_frame(blank: StockBlank) -> WoodwopStockFrame {
    let definition_dimensions = blank.extents_mm;
    let mut definition_axes = [0, 1, 2];
    definition_axes.sort_by(|left, right| {
        definition_dimensions[*right]
            .total_cmp(&definition_dimensions[*left])
            .then(left.cmp(right))
    });
    let [a, b, c] = definition_axes;
    let inversions = usize::from(a > b) + usize::from(a > c) + usize::from(b > c);
    WoodwopStockFrame {
        blank,
        definition_axes,
        dimensions_mm: definition_axes.map(|axis| definition_dimensions[axis]),
        reversed_y: inversions % 2 == 1,
        turned_over: false,
        rotate_xy: false,
    }
}

/// The MPR 4.0 text of `program`, with CRLF line ends. Its header holds only
/// what JAF Holz's woodWOP loaded and machined: no free-text `\...\` line
/// (capability review 1592); the label says which face goes up.
pub(super) fn woodwop_mpr_output(
    program: &WoodwopProgram,
) -> Result<Vec<u8>, GeneralFabricationError> {
    let stock_frame = program.frame;
    let [length_mm, width_mm, thickness_mm] = stock_frame.dimensions_mm;
    let length = GeneralFabricationError::positive_length("the length of a part", length_mm)?;
    let width = GeneralFabricationError::positive_length("the width of a part", width_mm)?;
    let thickness =
        GeneralFabricationError::positive_length("the thickness of a part", thickness_mm)?;
    // woodWOP reads the contours before the workpiece macro.
    let contours = &program.contours;
    let mut output = format!(
        "[H\nVERSION=\"4.0\"\nOP=\"1\"\nINCH=\"0\"\nMAT=\"HOMAG\"\n_BSX={length}\n_BSY={width}\n_BSZ={thickness}\n{contours}<100 \\WerkStck\\\nLA=\"{length}\"\nBR=\"{width}\"\nDI=\"{thickness}\"\nFNX=\"0\"\nFNY=\"0\"\nAX=\"0\"\nAY=\"0\"\nRNX=\"0\"\nRNY=\"0\"\nRNZ=\"0\"\n"
    );
    for processing in &program.macros {
        output.push_str(processing);
    }
    output.push_str("!\n");
    if let Some(character) = output.chars().find(|character| !character.is_ascii()) {
        return Err(GeneralFabricationError::ValueOutOfRange {
            what: "a character of the program",
            value: format!("\"{character}\""),
            limit: "plain ASCII",
            part: None,
        });
    }
    // woodWOP expects CRLF; with bare LF it reads an empty part, no machining.
    Ok(output.replace('\n', "\r\n").into_bytes())
}

/// The stock frame and macros of the drillings and pockets of one part and
/// the holes of its logical pin joints, laid as [`woodwop_setup`] lays them.
fn woodwop_part_macros(
    stock_frame: WoodwopStockFrame,
    machining: &[&GeneralManufacturingOperation],
    holes: &[&PinHole],
    pocket_tool: Option<u32>,
) -> Result<(WoodwopStockFrame, Vec<String>), GeneralFabricationError> {
    // A cut through the part is milled from whichever face is up.
    woodwop_setup(
        stock_frame,
        &machining_normals(
            machining
                .iter()
                .copied()
                .filter(|operation| !through::cuts_through(operation)),
            holes.iter().map(|hole| hole.inward_unit_local),
        ),
        |stock_frame| {
            let through = |operation: &GeneralManufacturingOperation| {
                pocket_tool.and_then(|tool| {
                    through::through_pocket_macro(&operation.machining, stock_frame, tool)
                })
            };
            let mut macros = machining
                .iter()
                .map(|operation| match operation.kind {
                    GeneralManufacturingKind::CircularDrill => {
                        woodwop_drilling_macro(&operation.machining, stock_frame)
                            .or_else(|| through(operation))
                    }
                    GeneralManufacturingKind::ProfileCut => pocket_tool.and_then(|tool| {
                        woodwop_vertical_pocket_macro(&operation.machining, stock_frame, tool)
                    }),
                    GeneralManufacturingKind::ThroughCut => through(operation),
                    _ => None,
                })
                .collect::<Option<Vec<_>>>()?;
            for hole in holes {
                macros.push(woodwop_pin_macro(hole, stock_frame)?);
            }
            Some(macros)
        },
    )
}

/// Whether two copies are drilled for pin joints alike, in their own frames.
pub(super) fn same_pin_holes(first: &[&PinHole], other: &[&PinHole]) -> bool {
    let close = |a: &[f64], b: &[f64]| a.iter().zip(b).all(|(a, b)| (a - b).abs() <= ROUNDING);
    first.len() == other.len()
        && first.iter().all(|hole| {
            other.iter().any(|copy| {
                close(&hole.entry_local_mm, &copy.entry_local_mm)
                    && close(&hole.inward_unit_local, &copy.inward_unit_local)
                    && close(
                        &[hole.diameter_mm, hole.depth_mm],
                        &[copy.diameter_mm, copy.depth_mm],
                    )
            })
        })
}

/// The woodWOP programs of each made part, by part name, or why it gets none.
pub(super) type PartPrograms = Vec<(String, Result<Vec<PieceProgram>, GeneralFabricationError>)>;

/// The woodWOP program of one piece, or of one setup of a piece machined from
/// both faces, and how it lays its part.
pub(super) type PieceProgram = (InstancePath, Option<WoodwopSide>, SetupSheet, Vec<u8>);

/// The HOMAG program of a piece, or of one setup of a piece machined from both
/// faces, with its barcode label and, for a part laid underside up or machined
/// from both faces, the drawing of its setup: the part as the machine holds it,
/// its reference edge and corner, and about which edge it is turned over.
#[derive(Clone, Debug, PartialEq)]
pub struct HomagProductionProgram {
    pub schema: &'static str,
    pub program_name: String,
    pub instance_path: InstancePath,
    pub mpr: Vec<u8>,
    pub barcode_svg: Vec<u8>,
    pub setup_drawing_svg: Option<Vec<u8>>,
    pub setup_dxf: Option<Vec<u8>>,
}

/// What a partial HOMAG package says it does not program, and why.
pub const HOMAG_PACKAGE_REPORT: &str = "not_programmed.txt";

/// A made part the partial HOMAG package has no program for, and why.
#[derive(Clone, Debug, PartialEq)]
pub struct NotProgrammed {
    pub part: String,
    pub reason: GeneralFabricationError,
}

/// The HOMAG package of the parts that can be programmed and the parts that
/// cannot (review 2026-11-08 §5.2): one part the machine cannot take does not
/// keep the others from the shop.
#[derive(Clone, Debug, PartialEq)]
pub struct HomagPartialPackage {
    pub programs: Vec<HomagProductionProgram>,
    pub not_programmed: Vec<NotProgrammed>,
}

impl HomagPartialPackage {
    /// The programs as one stored ZIP and, when a part has none,
    /// [`HOMAG_PACKAGE_REPORT`] naming each such part with its reason. With
    /// no program at all it is refused for the first part's reason.
    pub fn zip(&self) -> Result<Vec<u8>, GeneralFabricationError> {
        if self.programs.is_empty() {
            return Err(self
                .not_programmed
                .first()
                .map_or(GeneralFabricationError::NoPieceToProgram, |part| {
                    part.reason.clone()
                }));
        }
        let report = (!self.not_programmed.is_empty()).then(|| {
            let one_line = |text: &str| text.replace(['\r', '\n'], " ");
            std::iter::once("Not programmed:\n".to_owned())
                .chain(self.not_programmed.iter().map(|part| {
                    format!(
                        "- {}: {}\n",
                        one_line(&part.part),
                        one_line(&part.reason.to_string())
                    )
                }))
                .collect::<String>()
        });
        programs_zip(&self.programs, report.as_deref())
    }
}

/// The production program of a piece, or of its setup `side`, with its label:
/// setup B is named by the piece's code ending in A with that A turned to B.
fn homag_production_program(
    snapshot: &Snapshot,
    part: &str,
    (instance_path, side, sheet, mpr): PieceProgram,
) -> Result<HomagProductionProgram, GeneralFabricationError> {
    let notes = sheet.label_notes(side);
    let (mut program_name, mut barcode_svg) =
        homag_program_label(snapshot, &instance_path, &notes)?;
    if let Some(side) = side {
        let Some(base) = program_name.strip_suffix('A') else {
            return Err(GeneralFabricationError::TwoSidedCodeWithoutSide {
                part: part.to_owned(),
                code: program_name,
            });
        };
        if side == WoodwopSide::B {
            program_name = format!("{base}B");
            barcode_svg = homag_code128_svg(&program_name, &notes).ok_or_else(|| {
                GeneralFabricationError::HomagProgramCodeUnusable {
                    part: part.to_owned(),
                    code: Some(program_name.clone()),
                }
            })?;
        }
    }
    let setup_drawing_svg = sheet.drawing_svg(&program_name, side);
    Ok(HomagProductionProgram {
        schema: HOMAG_BHX_PRODUCTION_PACKAGE_V1,
        setup_dxf: sheet.dxf(&program_name, notes),
        program_name,
        instance_path,
        mpr,
        barcode_svg,
        setup_drawing_svg,
    })
}

/// The files of `program` in a package: `<code>.mpr`, its label `<code>.svg`
/// and the drawing of its setup `<code>-setup.svg`, if it has one.
pub(crate) fn homag_program_files(program: &HomagProductionProgram) -> Vec<(String, &[u8])> {
    let name = &program.program_name;
    let mut files = vec![
        (format!("{name}.mpr"), program.mpr.as_slice()),
        (format!("{name}.svg"), program.barcode_svg.as_slice()),
    ];
    if let Some(dxf) = &program.setup_dxf {
        files.push((format!("{name}.dxf"), dxf.as_slice()));
    }
    if let Some(drawing) = &program.setup_drawing_svg {
        files.push((format!("{name}-setup.svg"), drawing.as_slice()));
    }
    files
}

fn programs_zip(
    programs: &[HomagProductionProgram],
    report: Option<&str>,
) -> Result<Vec<u8>, GeneralFabricationError> {
    let files = programs
        .iter()
        .flat_map(homag_program_files)
        .collect::<Vec<_>>();
    let mut entries = files
        .iter()
        .map(|(name, bytes)| (name.as_str(), *bytes))
        .collect::<Vec<_>>();
    if let Some(report) = report {
        entries.push((HOMAG_PACKAGE_REPORT, report.as_bytes()));
    }
    crate::three_mf_export::encode_package(&entries, usize::MAX)
        .map_err(GeneralFabricationError::Package)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PackageMode {
    Standard,
    Partial,
    Jaf,
}

impl GeneralFabricationProjection {
    /// The production program of every piece, both setups of a piece
    /// machined from both faces; the first part the machine cannot make
    /// refuses them all.
    pub fn woodwop_mpr_4_0_production_package(
        &self,
        snapshot: &Snapshot,
        options: WoodwopMprOptions,
    ) -> Result<Vec<HomagProductionProgram>, GeneralFabricationError> {
        self.production_programs(snapshot, options, PackageMode::Standard)
    }

    /// JAF: only A/B pairs use the model front as the common datum.
    /// A pair without an unambiguous horizontal front refuses the package.
    pub fn woodwop_mpr_4_0_jaf_package(
        &self,
        snapshot: &Snapshot,
        options: WoodwopMprOptions,
    ) -> Result<Vec<HomagProductionProgram>, GeneralFabricationError> {
        self.production_programs(snapshot, options, PackageMode::Jaf)
    }

    fn production_programs(
        &self,
        snapshot: &Snapshot,
        options: WoodwopMprOptions,
        mode: PackageMode,
    ) -> Result<Vec<HomagProductionProgram>, GeneralFabricationError> {
        let mut programs = Vec::new();
        for (part, written) in self.woodwop_programs_by_part(snapshot, options, mode)? {
            for program in written? {
                programs.push(homag_production_program(snapshot, &part, program)?);
            }
        }
        if programs.is_empty() {
            return Err(GeneralFabricationError::NoPieceToProgram);
        }
        Ok(programs)
    }

    /// Only the existing top-face/edge setup; no inferred workpiece flip or labels.
    /// Program identifiers belong to the destination adapter, not physical identity.
    /// A piece machined from both faces, which needs setups A and B, is refused
    /// by name.
    pub fn woodwop_mpr_4_0_setup_a_programs(
        &self,
        snapshot: &Snapshot,
        options: WoodwopMprOptions,
    ) -> Result<Vec<(InstancePath, Vec<u8>)>, GeneralFabricationError> {
        let mut programs = Vec::new();
        for (part, written) in
            self.woodwop_programs_by_part(snapshot, options, PackageMode::Standard)?
        {
            for (path, side, _, mpr) in written? {
                if side.is_some() {
                    return Err(GeneralFabricationError::DrilledFromBothFaces { part });
                }
                programs.push((path, mpr));
            }
        }
        if programs.is_empty() {
            return Err(GeneralFabricationError::NoPieceToProgram);
        }
        Ok(programs)
    }

    pub fn woodwop_mpr_4_0_jaf_zip(
        &self,
        snapshot: &Snapshot,
        options: WoodwopMprOptions,
    ) -> Result<Vec<u8>, GeneralFabricationError> {
        let programs = self.woodwop_mpr_4_0_jaf_package(snapshot, options)?;
        programs_zip(&programs, None)
    }

    /// The production package as one stored ZIP: `<code>.mpr` and its
    /// barcode label `<code>.svg` for every piece the package programs.
    pub fn woodwop_mpr_4_0_production_zip(
        &self,
        snapshot: &Snapshot,
        options: WoodwopMprOptions,
    ) -> Result<Vec<u8>, GeneralFabricationError> {
        let programs = self.woodwop_mpr_4_0_production_package(snapshot, options)?;
        if programs.is_empty() {
            return Err(GeneralFabricationError::NoPieceToProgram);
        }
        programs_zip(&programs, None)
    }

    /// The production package of every made part that can be programmed, and
    /// each part that cannot with its reason, including an element the
    /// machine cannot make (a through hole, a thread). Whatever refuses the
    /// whole model (its validation, a pocket tool that is no tool number)
    /// still refuses the package.
    pub fn woodwop_mpr_4_0_partial_production_package(
        &self,
        snapshot: &Snapshot,
        options: WoodwopMprOptions,
    ) -> Result<HomagPartialPackage, GeneralFabricationError> {
        let mut package = HomagPartialPackage {
            programs: Vec::new(),
            not_programmed: Vec::new(),
        };
        for (part, written) in
            self.woodwop_programs_by_part(snapshot, options, PackageMode::Partial)?
        {
            let programs = written.and_then(|programs| {
                programs
                    .into_iter()
                    .map(|program| homag_production_program(snapshot, &part, program))
                    .collect::<Result<Vec<_>, _>>()
            });
            match programs {
                Ok(programs) => package.programs.extend(programs),
                Err(reason) => package.not_programmed.push(NotProgrammed { part, reason }),
            }
        }
        Ok(package)
    }

    /// The woodWOP programs of each made part, by part name, or why the part
    /// gets none. Only the partial package can skip an unmachinable part.
    fn woodwop_programs_by_part(
        &self,
        snapshot: &Snapshot,
        options: WoodwopMprOptions,
        mode: PackageMode,
    ) -> Result<PartPrograms, GeneralFabricationError> {
        self.bom_export(snapshot)?;
        self.manufacturing_export(snapshot)?;
        if let Some(tool) = options
            .vertical_pocket_tool_number
            .filter(|tool| *tool == 0 || *tool > 999_999)
        {
            return Err(GeneralFabricationError::PocketToolNumberInvalid { tool });
        }
        let format = ShopFormat::Woodwop {
            vertical_pocket_tool: options.vertical_pocket_tool_number.is_some(),
        };
        if mode != PackageMode::Partial {
            self.admit(snapshot, format)?;
        }
        let pin_holes = capabilities::undrilled_pin_holes(snapshot)?;
        let holes = pin_holes.iter().map(|(_, hole)| hole).collect::<Vec<_>>();
        let mut parts = Vec::new();
        let mut program_paths = BTreeSet::new();
        for row in self
            .bom
            .rows
            .iter()
            .filter(|row| format.writes(row.item_kind))
        {
            let part = snapshot
                .definition(row.definition_id)
                .map_or("", |definition| definition.name());
            let mut write_part = || -> Result<Vec<PieceProgram>, GeneralFabricationError> {
                let mut programs = Vec::new();
                self.admit_row(snapshot, format, row, &pin_holes)?;
                let GeneralBodySource::Exact(_) = &row.source else {
                    return Err(GeneralFabricationError::ExportBlocked(
                        ExportBlock::NotExactBody,
                    ));
                };
                let matching = self
                    .manufacturing
                    .operations
                    .iter()
                    .filter(|operation| is_row_operation(row, operation))
                    .collect::<Vec<_>>();
                let [stock, machining @ ..] = matching.as_slice() else {
                    return Err(GeneralFabricationError::ExportBlocked(
                        ExportBlock::ResultMismatch,
                    ));
                };
                if stock.kind != GeneralManufacturingKind::Stock
                    || !stock.semantic_inputs.is_empty()
                    || machining
                        .iter()
                        .any(|operation| !woodwop_takes(operation.kind))
                {
                    return Err(GeneralFabricationError::ExportBlocked(
                        ExportBlock::UnsupportedMachining,
                    ));
                }
                // No copy gets a program, so the blank need not be one a
                // program is set up on (review 2026-11-03 MF-141).
                let outline = mills_outline(&stock.machining, options.vertical_pocket_tool_number);
                if machining.is_empty()
                    && !outline
                    && !holes
                        .iter()
                        .any(|hole| row.instances.contains(&hole.instance_path))
                {
                    return Ok(programs);
                }
                for instance_path in &row.instances {
                    let resolved = snapshot
                        .resolve_instance_path(instance_path)
                        .map_err(GeneralFabricationError::UnresolvedInstance)?;
                    if resolved.definition_id != row.definition_id
                        || !is_production_transform(resolved.world_transform)
                    {
                        return Err(GeneralFabricationError::ExportBlocked(
                            ExportBlock::UnusablePlacement,
                        ));
                    }
                    let instance_holes = holes
                        .iter()
                        .copied()
                        .filter(|hole| hole.instance_path == *instance_path)
                        .collect::<Vec<_>>();
                    if machining.is_empty() && !outline && instance_holes.is_empty() {
                        continue;
                    }
                    if !program_paths.insert(instance_path.clone()) {
                        return Err(GeneralFabricationError::ExportBlocked(
                            ExportBlock::DuplicateName,
                        ));
                    }
                    for (side, program) in woodwop_programs(
                        &stock.machining,
                        machining,
                        &instance_holes,
                        options.vertical_pocket_tool_number,
                        (mode == PackageMode::Jaf).then_some(resolved.world_transform),
                    )? {
                        let mpr = woodwop_mpr_output(&program)?;
                        programs.push((
                            instance_path.clone(),
                            side,
                            SetupSheet::of(
                                &program,
                                resolved.world_transform,
                                mode == PackageMode::Jaf && side.is_some(),
                                &stock.machining,
                            )?,
                            mpr,
                        ));
                    }
                }
                Ok(programs)
            };
            parts.push((
                part.to_owned(),
                write_part().map_err(|error| error.at_part(part)),
            ));
        }
        Ok(parts)
    }
}
