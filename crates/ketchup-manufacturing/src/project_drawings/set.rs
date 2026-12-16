//! The project drawings as a set of sheets: a floor plan of each storey, a
//! sheet of the longitudinal and the cross section and a sheet of the four
//! elevations, all at one scale, each sheet on the smallest ISO A format that
//! holds it (or the format the caller fixes, on which views that do not fit side
//! by side go one under the other and the rest onto a further sheet of the same
//! kind) with its frame and title block.
//! The title block of every sheet says what the sheet shows and its number in
//! the set, "n / N". After the elevations comes a shop drawing of each group
//! of parts the caller names, at its own scale (see [`super::shop`]), then the
//! cutting plans the caller gives (see [`super::cutting`]). When the
//! model has windows or doors, each plan marks those of its storey and a last
//! sheet lists them (see [`super::openings`]); when the plans measure named
//! rooms, a sheet tables them (see [`super::room_table`]); a drawing register,
//! when asked for, comes last (see [`super::register`]). The sections and elevations mark
//! their levels against ±0,000 (see [`super::levels`]). The details the caller crops
//! from the sections follow the elevations, a sheet per scale (see [`super::details`]).
//!
//! Each sheet is drawn twice: painted far to near for the PDF, and as its
//! visible lines alone for a DXF, which cannot paint faces over lines.

use super::buildups::{BuildUp, tag_buildups};
use super::compass::{CompassSide, NorthArrow, elevation_side};
use super::cutting::{CuttingSheet, CuttingSummary, plan_cutting};
use super::details::{DetailError, DetailView, cropped};
use super::legend::{LegendEntry, draw_legend, legend_entries};
use super::levels::{level_heights, level_text};
use super::openings::{
    OpeningSchedule, draw_schedule, opening_boxes, opening_corners, opening_points,
    schedule_format, size_lines,
};
use super::placement::{
    ViewPlace, ViewPlacing, ViewScale, asked_places, asked_scale, lay_out, origin, unused_places,
    unused_scales, view_id,
};
use super::register::{DrawingRegister, draw_register, register_format};
use super::room_table::{RoomTable, RoomTableCaptions, draw_room_table, room_table_format};
use super::section_marks::{lettered, section_marks};
use super::shop::{PlannedShop, ShopDrawings, ShopSummary, plan_shop};
use super::situation::{self, SituationCross, SituationSheet, SituationSummary, UnderlayImage};
use super::visible::{VisibleLine, visible_lines};
use super::{Annotation, AnnotationCounts, PlanAnnotations};
use super::{
    DrawingSolid, DrawnView, HowDrawn, PlacedView, ProjectDrawingError, ProjectView, SheetViews,
    Storey, ViewFrame, ViewSummary, annotation_bounds, bounds, choose_layout_scale, draw_view,
    draw_view_on_page, extent, finished_floors, format_at_scale, ground_floor, lerp,
    marked_floor_levels, paged_rows, solid_edges, table_ground_floor, view_frames,
};
use super::{Point, RoomsOfStorey, SolidEdges, StoreyTableError};
use crate::revision_table::{RevisionCaptions, SheetRevision, draw_revisions};
use crate::sheet_cad::sheet_cad;
use crate::title_block::{
    DEFAULT_COARSEST_SCALE, SheetFormat, SheetLanguage, StoreyLevels, TitleBlock,
    TitleBlockTemplate, TitleBlockText, TitleField, draw_frame_and_title_block,
};

use ketchup_model::drawing_pens::{PenRole, PenTable};
use ketchup_model::sheet_pdf::{Page, PdfInfo, pages_pdf};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};

/// The plan of one storey and the texts it is titled with.
#[derive(Clone, Debug, PartialEq)]
pub struct PlanSheet {
    pub storey: Storey,
    /// The title under the plan view.
    pub view_title: String,
    /// What the sheet shows, in its title block.
    pub sheet_title: String,
}

/// What the sheets of sections and of elevations show, in their title blocks.
#[derive(Clone, Debug, Default)]
pub struct SheetTitles {
    pub sections: String,
    pub elevations: String,
    /// What the sheets of details show; "Details" when blank.
    pub details: String,
}

/// What the caller decides: the plans and titles, the format, the scale and
/// the title block.
#[derive(Clone, Debug, Default)]
pub struct DrawingSetOptions {
    /// One plan sheet per storey, lowest first ([`super::storeys`] finds them).
    pub plans: Vec<PlanSheet>,
    pub sheet_titles: SheetTitles,
    /// The titles under the sections and elevations.
    pub view_titles: BTreeMap<ProjectView, String>,
    /// The format of every sheet; when absent each takes the smallest that
    /// holds it at the set's scale.
    pub format: Option<SheetFormat>,
    /// The coarsest scale 1:N the automatic formats may use;
    /// [`DEFAULT_COARSEST_SCALE`] when absent.
    pub coarsest_scale: Option<u32>,
    /// Captions of the title block cells.
    pub title_labels: BTreeMap<TitleField, String>,
    /// The layout of the title block (permit roadmap WP-1.8); the library's
    /// English one when absent.
    pub title_template: Option<TitleBlockTemplate>,
    /// The values of the template's free fields by their keys.
    pub title_free_values: BTreeMap<String, String>,
    /// The title block values. A drawing title, when given, names the set
    /// before each sheet's own; scale, format and the sheet number are filled
    /// in by each sheet.
    pub title_block: TitleBlock,
    /// Only the plans, x to the right and y up.
    pub plan_only: bool,
    /// The scale 1:N every view is drawn at; when absent the set picks it.
    pub scale: Option<u32>,
    /// The annotations; each plan draws those of its storey (from its floor
    /// up to the next storey's floor; the lowest plan also those below it).
    pub annotations: Vec<Annotation>,
    /// The lines of the shown underlays lying flat, in world millimetres:
    /// each plan draws those of its storey (parted like the annotations, by
    /// their lower end) thin and grey beneath the model, cut at what the plan
    /// draws, which they never grow.
    pub underlay: Vec<[[f64; 3]; 2]>,
    /// The shown image underlays lying flat, an orthophoto: the site plan lays
    /// them all, each plan those of its storey (parted like the underlay lines,
    /// by their lowest corner), beneath everything where they reach into it.
    /// The PDF prints them; without pixels a sheet names them left out.
    pub images: Vec<UnderlayImage>,
    /// The windows and doors: each plan marks those of its storey (parted
    /// like the annotations, by their lowest point), and their schedule is
    /// the last sheet.
    pub openings: OpeningSchedule,
    /// The named rooms: each plan measures and labels those of its storey
    /// (parted like the annotations, by the height of their point).
    pub rooms: Vec<super::Room>,
    /// How the table of the rooms the plans measure, the last sheet, is captioned.
    pub room_table: RoomTableCaptions,
    /// A sheet per shop drawing, after the elevations, each at its own scale.
    pub shop: ShopDrawings,
    /// The cutting plans, after the shop drawings: each on as many sheets as
    /// its bars or sheets of stock need, at its own scale.
    pub cutting: Vec<CuttingSheet>,
    /// What the numbers of the sheets, level marks and dimensions alike,
    /// write before a decimal: a comma ("+2,850", "1234,5"), as Czech and
    /// Slovak drawings do, or a point (review 2026-11-04 MF-140, r19 P3).
    pub decimal_separator: ketchup_model::annotation::DecimalMark,
    /// The height of ±0,000 the level marks are read against; the ground
    /// floor of the drawn solids when absent (see [`super::ground_floor`]).
    pub zero_level_mm: Option<f64>,
    /// The table of storeys (review 2026-11-08 MF-241): when not empty,
    /// ±0,000 is the ground storey's finished floor and the sections and
    /// elevations mark each storey's finished floor and structure instead of
    /// the floors found from the faces (the plans are the caller's, see
    /// [`super::table_storeys`]).
    pub storeys: Vec<StoreyLevels>,
    /// Written after the ±0,000 mark, such as "= 245,300 m n. m. Bpv".
    pub zero_altitude: Option<String>,
    /// The direction of north in the model's plan, in degrees
    /// counter-clockwise from +y (review 2026-11-08 §5.2): each plan draws its
    /// north arrow and each elevation is named by the side of the world it
    /// shows ([`Self::facing_titles`]); none when not given.
    pub north_deg: Option<f64>,
    /// The letter at the tip of the north arrow; "N" when empty.
    pub north_letter: String,
    /// The title of an elevation that shows each side of the world, such as
    /// "South elevation"; a side missing here keeps the view's title.
    pub facing_titles: BTreeMap<CompassSide, String>,
    /// The revisions of the set, oldest first, which every sheet lists
    /// beside its title block (review 2026-11-08 §5.3).
    pub revisions: Vec<SheetRevision>,
    pub revision_captions: RevisionCaptions,
    /// The site plan, the first sheet, when the underlay lies in a national grid;
    /// it draws every underlay line, of whatever storey.
    pub situation: Option<SituationSheet>,
    /// What each sheet, in the set's order, is called in place of its own: its
    /// number in the title block ("C.1") for "n / N" and its title; a blank or
    /// missing one keeps the sheet's own (Vratimov VRAT-9).
    pub sheet_labels: Vec<SheetLabel>,
    /// The pens each kind of line is drawn with; the library's standard table when absent.
    pub pens: Option<PenTable>,
    /// What the legend of a sheet calls each hatch, by its name in the hatch table; a
    /// hatch missing here is called by that name (permit roadmap WP-1.7).
    pub hatch_labels: BTreeMap<String, String>,
    /// What the legend of a sheet calls the line of each role; a role missing here is
    /// called as the pen table says in English.
    pub line_labels: BTreeMap<PenRole, String>,
    /// The heading of the legend, such as "Legend".
    pub legend_caption: String,
    /// The drawing register, the last sheet, listing every sheet (permit
    /// roadmap WP-1.9); none when absent.
    pub register: Option<DrawingRegister>,
    /// What the legend writes before the thickness of a build-up the sections call out,
    /// such as "Build-up, outside in".
    pub buildup_caption: String,
    /// The details cropped from the sections, each at its own scale of 1:5 to 1:20,
    /// on a sheet per scale after the elevations (permit roadmap WP-1.9).
    pub details: Vec<DetailView>,
    /// Where the user places views on their sheets, which the document keeps between
    /// exports (permit roadmap WP-1.9); a view without a place, or whose place runs off
    /// its sheet or overlaps another view, lies in its row.
    pub view_places: Vec<ViewPlace>,
    /// The scales the user gives plans, sections and elevations of their own, each drawn
    /// at it on its sheet of the set's scale (permit roadmap WP-1.9).
    pub view_scales: Vec<ViewScale>,
}

/// A sheet's number and title as the caller names them, each blank to keep its own.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SheetLabel {
    pub number: String,
    pub title: String,
    /// The captions under the sheet's views in their order, each blank or
    /// missing to keep its own: a plan drawn as a coordination site plan is
    /// captioned so, not as a plan cut at a height (Vratimov VRAT-12).
    pub view_titles: Vec<String>,
}

/// What a sheet of the set shows.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum SheetKind {
    /// The site plan at its own scale, before the plans.
    Situation,
    /// The plan of storey `storey` (0 the lowest).
    Plan {
        storey: usize,
    },
    Sections,
    Elevations,
    /// The details at 1:`scale` cropped from the sections.
    Details {
        scale: u32,
    },
    /// Shop drawing `drawing` (an index into [`ShopDrawings::sheets`]).
    Shop {
        drawing: usize,
    },
    /// Sheet `page` (from 0) of cutting plan `plan` (an index into
    /// [`DrawingSetOptions::cutting`]).
    Cutting {
        plan: usize,
        page: usize,
    },
    /// The schedule of windows and doors.
    Openings,
    /// The table of the rooms.
    Rooms,
    /// The drawing register, which lists every sheet.
    Register,
}

/// One sheet of the set.
#[derive(Clone, Debug, PartialEq)]
pub struct SetSheet {
    pub kind: SheetKind,
    /// Its number in the set, from 1.
    pub number: usize,
    /// What it shows, as its title block says.
    pub title: String,
    pub format: SheetFormat,
    /// The painted sheet, as the PDF shows it.
    pub page: Page,
    /// The sheet with its views as visible lines alone, as its DXF carries it.
    pub lines: Page,
    /// Where the views of `lines` lie and which of its marks are theirs, at the set's
    /// scale; empty on a sheet without views of the set (shop drawings, cutting plans,
    /// the schedule), which a CAD drawing keeps on paper alone.
    pub placed: Vec<PlacedView>,
    pub views: Vec<ViewSummary>,
    /// The annotations its plan draws (none on the other sheets).
    pub annotations: AnnotationCounts,
    /// The underlay lines its plan draws (none on the other sheets).
    pub underlay_lines: usize,
    /// The names of the image underlays it prints beneath the model.
    pub underlay_images: Vec<String>,
    /// The names of those it would print but has no pixels of, as a DXF or DWG
    /// sheet, which keeps to lines.
    pub underlay_images_left_out: Vec<String>,
    /// The marks of the windows and doors its plan draws, one per opening.
    pub openings: Vec<String>,
    /// What a shop drawing shows.
    pub shop: Option<ShopSummary>,
    /// What a sheet of a cutting plan shows.
    pub cutting: Option<CuttingSummary>,
    /// The scale and grid crosses of the site plan.
    pub situation: Option<SituationSummary>,
    /// What its legend shows, a label per hatch its cuts are drawn with (permit roadmap
    /// WP-1.7).
    pub legend: Vec<String>,
    /// The hatches its legend had no room for beside the title block.
    pub legend_left_out: Vec<String>,
    /// The build-ups its sections call out, each with its layers from the outside in,
    /// which its legend lists.
    pub buildups: Vec<BuildUp>,
}

/// The sheets, numbered in order, and the scale 1:`scale` of every view.
#[derive(Clone, Debug, PartialEq)]
pub struct DrawingSet {
    pub sheets: Vec<SetSheet>,
    pub scale: u32,
    /// The height of ±0,000 the level marks were read against: the one the
    /// options set, else the ground floor found (review 2026-11-06 P3).
    pub zero_level_mm: f64,
    /// The rows of the table of storeys the model does not bear out, which
    /// do not refuse the drawings (review 2026-11-10 R1110-MF-400), then the
    /// storeys of the model no row covers (review 2026-11-10 r2 MF-501).
    pub storey_table_issues: Vec<StoreyTableError>,
    /// The pens the sheets were drawn with, which their CAD drawings' layers keep.
    pub pens: PenTable,
    /// The rooms each plan measures, with each storey's and the usable floor area.
    pub rooms: RoomTable,
    /// The indices of the options' view places that place no view ([`unused_places`]).
    pub view_places_unused: Vec<usize>,
    /// The indices of the options' view scales that scale no view ([`unused_scales`]).
    pub view_scales_unused: Vec<usize>,
}

impl DrawingSet {
    /// The set as one vector PDF, a page per sheet, the typeface embedded once.
    #[must_use]
    pub fn pdf(&self, info: &PdfInfo) -> Vec<u8> {
        let pages = self
            .sheets
            .iter()
            .map(|sheet| &sheet.page)
            .collect::<Vec<_>>();
        pages_pdf(&pages, info)
    }

    /// Each sheet as a PDF of its own, in sheet order, the typeface embedded in each.
    #[must_use]
    pub fn sheet_pdfs(&self, info: &PdfInfo) -> Vec<Vec<u8>> {
        self.sheets
            .iter()
            .map(|sheet| pages_pdf(&[&sheet.page], info))
            .collect()
    }

    /// Each sheet as a CAD drawing ([`sheet_cad`]): its views in model space at 1:1, the
    /// sheet a layout named by its number and title.
    #[must_use]
    pub fn cad(&self) -> Vec<ketchup_dwg::sheet::Sheet> {
        self.sheets
            .iter()
            .map(|sheet| sheet_cad(sheet, self.scale, &layout_name(sheet), &self.pens))
            .collect()
    }

    /// Each sheet as a DXF 2013 drawing ([`DrawingSet::cad`]).
    ///
    /// # Errors
    /// The [`ketchup_dwg::DwgError`] of the first sheet acadrust could not write.
    pub fn dxf(&self) -> Result<Vec<Vec<u8>>, ketchup_dwg::DwgError> {
        self.cad()
            .iter()
            .map(ketchup_dwg::sheet::sheet_dxf)
            .collect()
    }

    /// Each sheet as a DWG drawing of [`ketchup_dwg::WRITTEN_VERSION`] ([`DrawingSet::cad`]).
    ///
    /// # Errors
    /// As [`DrawingSet::dxf`].
    pub fn dwg(&self) -> Result<Vec<Vec<u8>>, ketchup_dwg::DwgError> {
        self.cad()
            .iter()
            .map(ketchup_dwg::sheet::sheet_dwg)
            .collect()
    }

    /// The annotations all plans draw.
    #[must_use]
    pub fn annotations(&self) -> AnnotationCounts {
        let mut total = AnnotationCounts::default();
        for counts in self.sheets.iter().map(|sheet| &sheet.annotations) {
            total.texts += counts.texts;
            total.dimensions += counts.dimensions;
            total.leaders += counts.leaders;
            total.lines += counts.lines;
            total.outside_plan += counts.outside_plan;
        }
        total
    }

    /// The characters of every sheet's texts the typeface lacks, each once.
    #[must_use]
    pub fn printed_as_question_mark(&self) -> Vec<char> {
        self.sheets
            .iter()
            .flat_map(|sheet| sheet.page.printed_as_question_mark())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    /// The image underlays some sheet would print but has no pixels of, each
    /// once: what a DXF or DWG set leaves out.
    #[must_use]
    pub fn underlay_images_left_out(&self) -> Vec<String> {
        self.sheets
            .iter()
            .flat_map(|sheet| sheet.underlay_images_left_out.iter().cloned())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    /// How many rooms the plans close but measure no clear dimension of.
    #[must_use]
    pub fn rooms_not_dimensioned(&self) -> usize {
        self.sheets
            .iter()
            .flat_map(|sheet| &sheet.views)
            .map(|view| view.rooms_not_dimensioned.len())
            .sum()
    }
}

/// The layout name of `sheet`: its number and title, without the characters AutoCAD refuses
/// in a layout's name.
fn layout_name(sheet: &SetSheet) -> String {
    let title = sheet
        .title
        .chars()
        .map(|c| {
            if "<>/\\\":;?*|,=`".contains(c) || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .take(LAYOUT_NAME_CHARS)
        .collect::<String>();
    format!("{:02} {}", sheet.number, title.trim())
}

/// The most characters of a sheet's title its layout's name takes (AutoCAD holds 255).
const LAYOUT_NAME_CHARS: usize = 200;

/// Sheets each at a scale 1:N of its own.
type ScaledSheets = Vec<(Planned, u32)>;

/// A sheet before it is laid out: its views with their titles.
struct Planned {
    kind: SheetKind,
    title: String,
    views: SheetViews,
    titles: Vec<String>,
}

/// The views of a sheet that draw anything, in rows of `per_row`.
fn sheet_views(drawn: Vec<(DrawnView, String)>, per_row: usize) -> (SheetViews, Vec<String>) {
    let (views, titles): (Vec<_>, Vec<_>) = drawn
        .into_iter()
        .filter(|(view, _)| view.min[0].is_finite())
        .unzip();
    let rows = (0..views.len())
        .collect::<Vec<_>>()
        .chunks(per_row)
        .map(<[usize]>::to_vec)
        .collect();
    (SheetViews { views, rows }, titles)
}

/// The sheets of `planned` on `format` at 1:`scale`: the rows of each wrapped where
/// they run past it, and those it does not hold on further sheets of the same kind
/// (Vratimov VRAT-9: the four elevations of a 56,6 m hall at 1:200 on A3).
///
/// # Errors
/// [`ProjectDrawingError::DoesNotFit`] when a view alone does not fit.
fn paged(
    planned: Vec<Planned>,
    format: SheetFormat,
    scale: u32,
) -> Result<Vec<Planned>, ProjectDrawingError> {
    let mut paged = Vec::with_capacity(planned.len());
    for sheet in planned {
        let pages =
            paged_rows(&sheet.views, format, scale).ok_or(ProjectDrawingError::DoesNotFit {
                scale,
                format: Some(format),
            })?;
        let mut views = sheet.views.views.into_iter().map(Some).collect::<Vec<_>>();
        for page in pages {
            let (mut page_views, mut titles) = (Vec::new(), Vec::new());
            let mut rows = Vec::with_capacity(page.len());
            for row in page {
                let mut indices = Vec::with_capacity(row.len());
                for index in row {
                    if let Some(view) = views[index].take() {
                        indices.push(page_views.len());
                        page_views.push(view);
                        titles.push(sheet.titles[index].clone());
                    }
                }
                rows.push(indices);
            }
            paged.push(Planned {
                kind: sheet.kind,
                title: sheet.title.clone(),
                views: SheetViews {
                    views: page_views,
                    rows,
                },
                titles,
            });
        }
    }
    Ok(paged)
}

/// What each view of `sheet` shows and where it lies, as the answer lists it: `placed`
/// as it was drawn, `laid` where.
fn view_summaries(
    sheet: &Planned,
    placed: &[PlacedView],
    laid: &[ViewPlacing],
) -> Vec<ViewSummary> {
    sheet
        .views
        .views
        .iter()
        .zip(&sheet.titles)
        .zip(placed.iter().zip(laid))
        .map(|((view, title), (placed, placing))| ViewSummary {
            place: Some(ViewPlacing {
                at_mm: placing.at_mm.map(|value| (value * 10.0).round() / 10.0),
                size_mm: placing.size_mm.map(|value| (value * 10.0).round() / 10.0),
                ..*placing
            }),
            view: view.view,
            id: view_id(sheet.kind, view),
            title: title.clone(),
            cut_solids: view.cuts.len(),
            cut_at_mm: view.cut_at_mm,
            extent_mm: extent(view).map(|value| (value * 10.0).round() / 10.0),
            own_scale: view.own_scale,
            levels: view.levels.iter().map(|(_, text)| text.clone()).collect(),
            floor_level: placed.floor_level.clone(),
            scale_bar_m: placed.scale_bar_m,
            facing: view.facing,
            north_arrow: view.north.is_some(),
            section_marks: view
                .sections
                .iter()
                .map(|mark| mark.letter.to_owned())
                .collect(),
            dimension_chains: view.chains.clone(),
            room_dimensions: view.rooms.dimensions.clone(),
            rooms_not_dimensioned: view
                .rooms
                .not_dimensioned
                .iter()
                .map(|point| point.map(|value| (value * 10.0).round() / 10.0))
                .collect(),
            rooms: view.named_rooms.measured.clone(),
            rooms_not_measured: view.named_rooms.not_measured.clone(),
            unnamed_spaces: view.named_rooms.unnamed.clone(),
        })
        .collect()
}

/// The lowest point of `annotation`, along z.
fn lowest(annotation: &Annotation) -> f64 {
    annotation
        .points()
        .into_iter()
        .map(|point| point[2])
        .fold(f64::INFINITY, f64::min)
}

/// Lays the views of `sheet` out on `page` at 1:`scale` where [`lay_out`] puts them, the
/// places the user asked for `places` (by view); with `visible`, as visible lines,
/// `on_paper` as [`draw_view_on_page`] takes it. Returns where each view lies, in the
/// order the sheet lists them.
fn draw_views(
    page: &mut Page,
    sheet: &Planned,
    (format, scale): (SheetFormat, u32),
    places: &[Option<[f64; 2]>],
    visible: Option<&[Vec<VisibleLine>]>,
    on_paper: bool,
    pens: &PenTable,
) -> (Vec<PlacedView>, Vec<ViewPlacing>) {
    let laid = lay_out(&sheet.views, format, scale, places);
    let placed = sheet
        .views
        .views
        .iter()
        .zip(&laid)
        .enumerate()
        .map(|(index, (view, placing))| {
            draw_view_on_page(
                page,
                view,
                &sheet.titles[index],
                origin(view, placing.at_mm, scale),
                view.paper_scale(scale),
                HowDrawn {
                    visible: visible.map(|lines| lines[index].as_slice()),
                    on_paper,
                    pens,
                },
            )
        })
        .collect();
    (placed, laid)
}

/// The scales of a sheet at 1:`scale` as its title block states them: the sheet's, then
/// each other one a view of it is drawn at, "1:50, 1:10".
fn scales_text(views: &[DrawnView], scale: u32) -> String {
    let mut scales = vec![scale];
    for own in views.iter().filter_map(|view| view.own_scale) {
        if !scales.contains(&own) {
            scales.push(own);
        }
    }
    scales
        .iter()
        .map(|scale| format!("1:{scale}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The views of `sheet` a CAD drawing puts in model space, of those `placed`: it puts
/// every one at the set's scale, so it keeps a view at a scale of its own on paper alone,
/// as a shop drawing: the site plan, the details, a detail beside its section and a view
/// given a scale of its own.
fn in_model_space(sheet: &Planned, placed: Vec<PlacedView>) -> Vec<PlacedView> {
    if matches!(sheet.kind, SheetKind::Situation | SheetKind::Details { .. }) {
        return Vec::new();
    }
    placed
        .into_iter()
        .zip(&sheet.views.views)
        .filter(|(_, view)| view.own_scale.is_none())
        .map(|(placed, _)| placed)
        .collect()
}

/// Draws the project drawings of `solids` as a set of sheets.
///
/// # Errors
/// [`ProjectDrawingError::Empty`] when there is no triangle and no annotation
/// to draw, or no plan is asked for; [`ProjectDrawingError::DoesNotFit`] when
/// a sheet does not fit its format at the scale the options fix;
/// [`ProjectDrawingError::TitleValueDoesNotFit`] when a title block value
/// does not fit its cell; [`ProjectDrawingError::StoreyTable`] when a row of
/// the table of storeys would draw wrong or empty plans (one the model only
/// does not bear out is in [`DrawingSet::storey_table_issues`]).
pub fn drawing_set(
    solids: &[DrawingSolid],
    options: &DrawingSetOptions,
) -> Result<DrawingSet, ProjectDrawingError> {
    drawing_set_until(solids, options, &AtomicBool::new(false))
}

/// [`drawing_set`] that stops once `stop` is set, also while it removes the
/// hidden lines of a view.
///
/// # Errors
/// As [`drawing_set`]; [`ProjectDrawingError::Cancelled`] once `stop` is set.
pub fn drawing_set_until(
    solids: &[DrawingSolid],
    options: &DrawingSetOptions,
    stop: &AtomicBool,
) -> Result<DrawingSet, ProjectDrawingError> {
    let stopped = || {
        if stop.load(Ordering::Relaxed) {
            Err(ProjectDrawingError::Cancelled)
        } else {
            Ok(())
        }
    };
    let pens = match &options.pens {
        Some(pens) => pens.clone(),
        None => PenTable::standard().map_err(ProjectDrawingError::Pens)?,
    };
    let annotated = annotation_bounds(&options.annotations);
    let (min, max) = match (bounds(solids), annotated) {
        (Some((min, max)), Some((low, high))) => (
            std::array::from_fn(|axis| min[axis].min(low[axis])),
            std::array::from_fn(|axis| max[axis].max(high[axis])),
        ),
        (Some(bounds), None) | (None, Some(bounds)) => bounds,
        (None, None) => return Err(ProjectDrawingError::Empty),
    };
    // The plans' cut over their floors, to find the storeys the table leaves out.
    let above_floor_mm = options
        .plans
        .iter()
        .find_map(|plan| plan.storey.floor_mm.map(|floor| plan.storey.cut_mm - floor));
    let storey_table_issues =
        super::storey_table::check(&options.storeys, solids, above_floor_mm, stop)?;
    stopped()?;
    let first_cut = options
        .plans
        .first()
        .ok_or(ProjectDrawingError::Empty)?
        .storey
        .cut_mm;
    let edges = solids.iter().map(solid_edges).collect::<Vec<_>>();
    let mut planned = plan_sheets(solids, &edges, options, (min, max), first_cut);
    let mut details = Vec::new();
    if !options.plan_only {
        let (sheets, cropped) =
            section_and_elevation_sheets(solids, &edges, options, (min, max), first_cut, stop)?;
        planned.extend(sheets);
        details = cropped;
    }
    if planned.is_empty() {
        return Err(ProjectDrawingError::Empty);
    }
    own_scales(&mut planned, &options.view_scales);

    let scale = match options.scale {
        Some(scale) => scale,
        None => {
            let preferred = options.coarsest_scale.unwrap_or(DEFAULT_COARSEST_SCALE);
            planned
                .iter()
                .map(|sheet| choose_layout_scale(&sheet.views, options.format, preferred))
                .max()
                .unwrap_or(preferred)
        }
    };
    if let Some(format) = options.format {
        planned = paged(planned, format, scale)?;
    }
    let mut formats = planned
        .iter()
        .map(|sheet| format_at_scale(&sheet.views, options.format, scale))
        .collect::<Result<Vec<_>, _>>()?;
    let mut scales = vec![scale; planned.len()];
    let site = plan_situation(solids, &edges, options)?;
    let sheets = (&mut planned, &mut formats, &mut scales);
    add_own_scale_sheets(sheets, site, details, options.format)?;

    // The schedule of windows and doors goes with the whole set, not the plans alone.
    let schedule = options.openings.rows();
    let schedule_format = if options.plan_only || schedule.is_empty() {
        None
    } else {
        Some(
            schedule_format(&options.openings.columns, &schedule, options.format).ok_or(
                ProjectDrawingError::DoesNotFit {
                    scale,
                    format: options.format,
                },
            )?,
        )
    };

    let shops = plan_shops(solids, options)?;

    let cuttings = if options.plan_only {
        Vec::new()
    } else {
        let mut cuttings = Vec::new();
        for (plan, sheet) in options.cutting.iter().enumerate() {
            cuttings.extend(plan_cutting(plan, sheet, options.format)?);
        }
        cuttings
    };

    let (room_table, room_cells, room_format) = plan_room_table(&planned, options, scale)?;

    let count = planned.len()
        + shops.len()
        + cuttings.len()
        + usize::from(schedule_format.is_some())
        + usize::from(room_format.is_some())
        + usize::from(options.register.is_some());
    let set_title = options
        .title_block
        .get(&TitleField::Drawing)
        .map(|title| title.trim().to_owned())
        .filter(|title| !title.is_empty());
    let label = |number: usize| options.sheet_labels.get(number - 1);
    // The title of sheet `number`, `own` unless the caller names it.
    let titled = |own: String, number: usize| {
        label(number)
            .map(|label| label.title.trim())
            .filter(|title| !title.is_empty())
            .map_or(own, str::to_owned)
    };
    // A row of the drawing register per sheet: its number, title, scale and format.
    let register_rows = std::cell::RefCell::new(Vec::with_capacity(count));
    let title_values = |title: &str, scale: String, format: SheetFormat, number: usize| {
        register_rows.borrow_mut().push(vec![
            label(number)
                .map(|label| label.number.trim())
                .filter(|named| !named.is_empty())
                .map_or_else(|| number.to_string(), str::to_owned),
            title.to_owned(),
            scale.clone(),
            format.name().to_owned(),
        ]);
        let mut values = options.title_block.clone();
        values.insert(
            TitleField::Drawing,
            set_title
                .as_ref()
                .map_or_else(|| title.to_owned(), |set| format!("{set} – {title}")),
        );
        values.insert(TitleField::Scale, scale);
        values.insert(TitleField::Format, format.name().to_owned());
        let named = label(number)
            .map(|label| label.number.trim())
            .filter(|named| !named.is_empty());
        values.insert(
            TitleField::Sheet,
            named.map_or_else(|| format!("{number} / {count}"), str::to_owned),
        );
        values
    };
    let mut sheets = Vec::with_capacity(count);
    for (index, ((mut sheet, format), sheet_scale)) in
        planned.into_iter().zip(formats).zip(scales).enumerate()
    {
        let number = index + 1;
        let scale = sheet_scale;
        let title = titled(sheet.title.clone(), number);
        // The sheet's title names the sheet; each view keeps its caption unless
        // the caller names that view's (review 2026-11-27 R1127-SH-1).
        let captions = label(number).map_or(&[][..], |label| label.view_titles.as_slice());
        for (own, named) in sheet.titles.iter_mut().zip(captions) {
            if !named.trim().is_empty() {
                named.trim().clone_into(own);
            }
        }
        let buildups = tag_buildups(&mut sheet.views.views, solids);
        let (format, entries) = legend_format(
            &sheet.views.views,
            &buildups,
            (format, scale),
            options,
            &pens,
        )?;
        let values = title_values(
            &title,
            scales_text(&sheet.views.views, scale),
            format,
            number,
        );
        let blank = || Page {
            size_mm: format.size_mm(),
            marks: Vec::new(),
        };
        let visible = sheet
            .views
            .views
            .iter()
            .map(|view| visible_lines(view, stop))
            .collect::<Vec<_>>();
        stopped()?;
        // A view goes on paper as its visible lines over its cut fills, as in
        // the DXF: painted far to near in depth slabs, the membrane of a hall
        // was 755 821 shaded pieces of its mesh on one sheet, 49 MB, and its
        // plan and site plan 15 MB more (Vratimov VRAT-10).
        let ids = (sheet.views.views.iter())
            .map(|view| view_id(sheet.kind, view))
            .collect::<Vec<_>>();
        let places = asked_places(&options.view_places, &ids);
        let mut page = blank();
        let (painted, laid) = draw_views(
            &mut page,
            &sheet,
            (format, scale),
            &places,
            Some(&visible),
            true,
            &pens,
        );
        let situation = situation_summary(&sheet, &painted, scale);
        let beside_mm = draw_frame(&mut page, format, options, &values)?;
        let caption = &options.legend_caption;
        let legend = draw_legend(&mut page, format, beside_mm, caption, &entries, &pens);
        let mut lines = blank();
        let (placed, _) = draw_views(
            &mut lines,
            &sheet,
            (format, scale),
            &places,
            Some(&visible),
            false,
            &pens,
        );
        draw_frame(&mut lines, format, options, &values)?;
        draw_legend(&mut lines, format, beside_mm, caption, &entries, &pens);
        let views = view_summaries(&sheet, &placed, &laid);
        let mut annotations = AnnotationCounts::default();
        for view in &sheet.views.views {
            if let Some(drawn) = &view.annotations {
                annotations.add(&drawn.counts);
            }
        }
        let openings = sheet
            .views
            .views
            .iter()
            .flat_map(|view| view.marks.iter().map(|(_, mark)| mark.clone()))
            .collect();
        let (underlay_images, underlay_images_left_out) = laid_images(&sheet.views);
        let placed = in_model_space(&sheet, placed);
        sheets.push(SetSheet {
            kind: sheet.kind,
            number,
            title,
            format,
            page,
            lines,
            placed,
            views,
            annotations,
            underlay_lines: sheet
                .views
                .views
                .iter()
                .map(|view| view.underlay.len())
                .sum(),
            underlay_images,
            underlay_images_left_out,
            openings,
            shop: None,
            cutting: None,
            situation,
            legend: legend.shown,
            legend_left_out: legend.left_out,
            buildups,
        });
    }
    for (drawing, shop) in shops {
        let number = sheets.len() + 1;
        let title = titled(shop.title.clone(), number);
        let values = title_values(&title, format!("1:{}", shop.scale), shop.format, number);
        let mut sheet = shop_sheet(drawing, shop, number, options, &values, &pens, stop)?;
        sheet.title = title;
        sheets.push(sheet);
        stopped()?;
    }
    let mut page_of_plan = 0;
    for (index, cutting) in cuttings.iter().enumerate() {
        if index > 0 && cuttings[index - 1].plan != cutting.plan {
            page_of_plan = 0;
        }
        let number = sheets.len() + 1;
        let title = titled(cutting.title.clone(), number);
        let values = title_values(
            &title,
            format!("1:{}", cutting.scale),
            cutting.format,
            number,
        );
        let mut page = Page {
            size_mm: cutting.format.size_mm(),
            marks: Vec::new(),
        };
        let summary = cutting.draw(&mut page);
        draw_frame(&mut page, cutting.format, options, &values)?;
        let kind = SheetKind::Cutting {
            plan: cutting.plan,
            page: page_of_plan,
        };
        sheets.push(SetSheet {
            cutting: Some(summary),
            ..table_sheet(kind, number, title, cutting.format, page)
        });
        page_of_plan += 1;
    }
    if let Some(format) = schedule_format {
        let number = sheets.len() + 1;
        let title = titled(schedule_title(&options.openings), number);
        // A table has no scale.
        let values = title_values(&title, "–".to_owned(), format, number);
        let page = framed_table(format, options, &values, |page| {
            draw_schedule(page, format, &options.openings.columns, &schedule);
        })?;
        sheets.push(table_sheet(
            SheetKind::Openings,
            number,
            title,
            format,
            page,
        ));
    }
    if let Some(format) = room_format {
        let number = sheets.len() + 1;
        let title = titled(options.room_table.title(), number);
        // A table has no scale.
        let values = title_values(&title, "–".to_owned(), format, number);
        let page = framed_table(format, options, &values, |page| {
            draw_room_table(page, format, &room_cells, &options.room_table);
        })?;
        sheets.push(table_sheet(SheetKind::Rooms, number, title, format, page));
    }
    if let Some(register) = &options.register {
        let title = titled(register.title_or_own(), count);
        let format = register_format(register, &register_rows.borrow(), &title, options.format)
            .ok_or(ProjectDrawingError::DoesNotFit {
                scale,
                format: options.format,
            })?;
        // A table has no scale.
        let values = title_values(&title, "–".to_owned(), format, count);
        let rows = register_rows.take();
        let page = framed_table(format, options, &values, |page| {
            draw_register(page, format, register, &rows);
        })?;
        sheets.push(table_sheet(SheetKind::Register, count, title, format, page));
    }
    let laid = (sheets.iter().flat_map(|sheet| &sheet.views))
        .filter(|view| view.place.is_some())
        .filter_map(|view| view.id)
        .collect::<Vec<_>>();
    let view_places_unused = unused_places(&options.view_places, &laid);
    let view_scales_unused = unused_scales(&options.view_scales, &laid);
    Ok(DrawingSet {
        sheets,
        scale,
        zero_level_mm: zero_level(solids, options),
        storey_table_issues,
        pens,
        rooms: room_table,
        view_places_unused,
        view_scales_unused,
    })
}

/// The title of the windows and doors sheet: the schedule's own, else "Windows and doors".
fn schedule_title(openings: &OpeningSchedule) -> String {
    if openings.title.trim().is_empty() {
        "Windows and doors".to_owned()
    } else {
        openings.title.clone()
    }
}

/// The legend entries of a sheet: the lines and hatches `views` draw and the build-ups
/// they call out.
fn sheet_legend_entries<'a>(
    views: &'a [DrawnView],
    buildups: &'a [BuildUp],
    options: &DrawingSetOptions,
    pens: &PenTable,
) -> Vec<LegendEntry<'a>> {
    legend_entries(
        views,
        &options.line_labels,
        &options.hatch_labels,
        pens,
        (
            buildups,
            &options.buildup_caption,
            options.decimal_separator,
        ),
    )
}

/// The format a sheet is drawn on, and its legend entries, so that the legend lists every layer of each build-up
/// `views` call out: `format` when they fit beside its title block, else, when the caller
/// chose no format, the next larger one they fit. A build-up's rows come last in the
/// legend, so it is the first a crowded band would leave out, and a tag with no layers on
/// paper says nothing (WP-1.7, capability review run 1639).
///
/// # Errors
/// [`ProjectDrawingError::DoesNotFit`] when no format allowed has room for them.
fn legend_format<'a>(
    views: &'a [DrawnView],
    buildups: &'a [BuildUp],
    (format, scale): (SheetFormat, u32),
    options: &DrawingSetOptions,
    pens: &PenTable,
) -> Result<(SheetFormat, Vec<LegendEntry<'a>>), ProjectDrawingError> {
    let entries = sheet_legend_entries(views, buildups, options, pens);
    if buildups.is_empty() {
        return Ok((format, entries));
    }
    let larger = SheetFormat::ALL
        .into_iter()
        .filter(|larger| options.format.is_none() && *larger > format);
    for candidate in std::iter::once(format).chain(larger) {
        let mut page = Page {
            size_mm: candidate.size_mm(),
            marks: Vec::new(),
        };
        let beside_mm = draw_frame(&mut page, candidate, options, &TitleBlock::new())?;
        let caption = &options.legend_caption;
        let legend = draw_legend(&mut page, candidate, beside_mm, caption, &entries, pens);
        if legend.left_out.is_empty() {
            return Ok((candidate, entries));
        }
    }
    Err(ProjectDrawingError::DoesNotFit {
        scale,
        format: options.format,
    })
}

/// A `format` page with what `draw` puts on it inside the frame, the title block
/// filled with `values`.
fn framed_table(
    format: SheetFormat,
    options: &DrawingSetOptions,
    values: &TitleBlock,
    draw: impl FnOnce(&mut Page),
) -> Result<Page, ProjectDrawingError> {
    let mut page = Page {
        size_mm: format.size_mm(),
        marks: Vec::new(),
    };
    draw(&mut page);
    draw_frame(&mut page, format, options, values)?;
    Ok(page)
}

/// A sheet without views of the set, such as a table: its DXF carries its page as it is.
fn table_sheet(
    kind: SheetKind,
    number: usize,
    title: String,
    format: SheetFormat,
    page: Page,
) -> SetSheet {
    SetSheet {
        kind,
        number,
        title,
        format,
        lines: page.clone(),
        page,
        placed: Vec::new(),
        views: Vec::new(),
        annotations: AnnotationCounts::default(),
        underlay_lines: 0,
        underlay_images: Vec::new(),
        underlay_images_left_out: Vec::new(),
        openings: Vec::new(),
        shop: None,
        cutting: None,
        situation: None,
        legend: Vec::new(),
        legend_left_out: Vec::new(),
        buildups: Vec::new(),
    }
}

/// The shop drawings of `options` that draw a part of `solids`, each with the
/// index of its sheet among those asked for: none for the plans alone.
fn plan_shops(
    solids: &[DrawingSolid],
    options: &DrawingSetOptions,
) -> Result<Vec<(usize, PlannedShop)>, ProjectDrawingError> {
    if options.plan_only {
        return Ok(Vec::new());
    }
    options
        .shop
        .sheets
        .iter()
        .enumerate()
        .filter_map(|(drawing, sheet)| {
            plan_shop(
                sheet,
                solids,
                &options.shop.columns,
                &options.shop.mirror_of,
                options.format,
            )
            .transpose()
            .map(|planned| planned.map(|planned| (drawing, planned)))
        })
        .collect()
}

/// The room table, the rows its sheet writes and that sheet's format.
type PlannedRoomTable = (RoomTable, Vec<Vec<String>>, Option<SheetFormat>);

/// The table of the rooms the plans of `planned` measure, its rows and the
/// format of its sheet: none for the plans alone or when no room is measured.
///
/// # Errors
/// [`ProjectDrawingError::DoesNotFit`] when no format, or not the one asked
/// for, holds the table.
fn plan_room_table(
    planned: &[Planned],
    options: &DrawingSetOptions,
    scale: u32,
) -> Result<PlannedRoomTable, ProjectDrawingError> {
    let table = RoomTable::of(
        planned
            .iter()
            .filter(|sheet| matches!(sheet.kind, SheetKind::Plan { .. }))
            .flat_map(|sheet| sheet.views.views.iter().zip(&sheet.titles))
            .map(|(view, title)| (title.clone(), view.named_rooms.clone()))
            .collect(),
    );
    let cells = table.cells(&options.room_table, options.decimal_separator);
    let format = if options.plan_only || table.is_empty() {
        None
    } else {
        Some(
            room_table_format(&cells, &options.room_table, options.format).ok_or(
                ProjectDrawingError::DoesNotFit {
                    scale,
                    format: options.format,
                },
            )?,
        )
    };
    Ok((table, cells, format))
}

/// The plan of each storey in `options`, a sheet each, those that draw
/// anything, `min` to `max` holding the solids and annotations together.
fn plan_sheets(
    solids: &[DrawingSolid],
    edges: &[SolidEdges],
    options: &DrawingSetOptions,
    (min, max): (Point, Point),
    first_cut: f64,
) -> Vec<Planned> {
    let opening_points = opening_points(&options.openings.openings, solids);
    let opening_boxes = opening_boxes(&options.openings.openings, solids);
    let opening_corners = opening_corners(&options.openings.openings, solids);
    let datum = zero_level(solids, options);
    let mut planned = Vec::new();
    for (index, plan) in options.plans.iter().enumerate() {
        let (view, frame) = view_frames(min, max, plan.storey.cut_mm, options.plan_only)[0];
        let mut drawn = draw_view(view, frame, solids, edges);
        // A plan draws the annotations from its floor up to the next plan's;
        // without a floor, two plans part at the lower one's cut (review
        // 2026-10-24 MF-29: they parted nowhere, so each drew them all).
        let parting = |lower: &PlanSheet, upper: &PlanSheet| {
            upper.storey.floor_mm.unwrap_or(lower.storey.cut_mm)
        };
        let below = index.checked_sub(1).map_or(f64::NEG_INFINITY, |lower| {
            parting(&options.plans[lower], plan)
        });
        let above = options
            .plans
            .get(index + 1)
            .map_or(f64::INFINITY, |upper| parting(plan, upper));
        let annotations = options
            .annotations
            .iter()
            .filter(|annotation| (below..above).contains(&lowest(annotation)))
            .cloned()
            .collect::<Vec<_>>();
        if !annotations.is_empty() {
            drawn.annotate(PlanAnnotations::project(
                &frame,
                &annotations,
                options.decimal_separator,
            ));
        }
        let (underlay, images) = storey_underlay(options, below..above);
        drawn.lay_underlay(&frame, &underlay);
        drawn.lay_images(&frame, &images);
        // The lists keep the openings whose solids are drawn, in their order.
        let shown = opening_points
            .iter()
            .zip(&opening_boxes)
            .zip(&opening_corners)
            .filter(|(((_, point), _), _)| (below..above).contains(&point[2]))
            .collect::<Vec<_>>();
        let corners = shown
            .iter()
            .map(|(_, corners)| corners.as_slice())
            .collect::<Vec<_>>();
        let shown = shown
            .into_iter()
            .map(|(shown, _)| shown)
            .collect::<Vec<_>>();
        let marks = shown
            .iter()
            .map(|(mark, _)| (*mark).clone())
            .collect::<Vec<_>>();
        drawn.mark_openings(&frame, &marks);
        let floor = plan.storey.floor_mm.unwrap_or(datum);
        drawn.opening_sizes = shown
            .iter()
            .map(|((_, point), bounds)| {
                (
                    frame.project(*point),
                    size_lines(**bounds, floor, &options.openings.sill),
                )
            })
            .collect();
        let boxes = shown.iter().map(|(_, bounds)| **bounds).collect::<Vec<_>>();
        let rooms = options
            .rooms
            .iter()
            .filter(|room| (below..above).contains(&room.at()[2]))
            .collect::<Vec<_>>();
        drawn.chain_dimensions(
            solids,
            &options.openings.openings,
            &boxes,
            &corners,
            &RoomsOfStorey {
                rooms: &rooms,
                project_names_rooms: !options.rooms.is_empty(),
                floor_mm: plan.storey.floor_mm,
            },
        );
        drawn.north = north_arrow(&frame, options);
        drawn.scale_bar = Some(options.decimal_separator);
        drawn.floor_level = plan
            .storey
            .floor_mm
            .map(|floor| level_label(floor - datum, options));
        if !options.plan_only {
            drawn.sections = section_marks(&frame, &view_frames(min, max, first_cut, false));
        }
        let (views, titles) = sheet_views(vec![(drawn, plan.view_title.clone())], 1);
        if !views.views.is_empty() {
            planned.push(Planned {
                kind: SheetKind::Plan { storey: index },
                title: plan.sheet_title.clone(),
                views,
                titles,
            });
        }
    }
    planned
}

/// The underlay lines and the image underlays of the storey whose plan draws
/// what lies at `heights`: each by its lowest point, as the annotations.
fn storey_underlay(
    options: &DrawingSetOptions,
    heights: std::ops::Range<f64>,
) -> (Vec<[[f64; 3]; 2]>, Vec<UnderlayImage>) {
    let lines = options
        .underlay
        .iter()
        .filter(|[a, b]| heights.contains(&a[2].min(b[2])))
        .copied()
        .collect();
    let images = options
        .images
        .iter()
        .filter(|image| {
            let lowest = image.corners.iter().map(|corner| corner[2]);
            heights.contains(&lowest.fold(f64::INFINITY, f64::min))
        })
        .cloned()
        .collect();
    (lines, images)
}

/// The names of the image underlays the views lay: those they print, and those
/// they have no pixels of and leave out.
fn laid_images(views: &SheetViews) -> (Vec<String>, Vec<String>) {
    let (printed, left_out): (Vec<_>, Vec<_>) = views
        .views
        .iter()
        .flat_map(DrawnView::laid_images)
        .partition(|(_, printed)| *printed);
    let names =
        |laid: Vec<(&str, bool)>| laid.into_iter().map(|(name, _)| name.to_owned()).collect();
    (names(printed), names(left_out))
}

/// The site plan sheet the options ask for, its format and its scale; none with
/// the plans alone or without a solid to draw.
fn plan_situation(
    solids: &[DrawingSolid],
    edges: &[SolidEdges],
    options: &DrawingSetOptions,
) -> Result<Option<(Planned, SheetFormat, u32)>, ProjectDrawingError> {
    let Some(site) = options.situation.as_ref().filter(|_| !options.plan_only) else {
        return Ok(None);
    };
    Ok(situation::plan(
        site,
        solids,
        edges,
        (&options.underlay, &options.images),
        options.format,
    )?
    .map(|(views, format, scale)| {
        let planned = Planned {
            kind: SheetKind::Situation,
            title: site.title.clone(),
            views,
            titles: vec![site.view_title.clone()],
        };
        (planned, format, scale)
    }))
}

/// The scale and the crosses of `sheet` when it is the site plan, its views
/// lying where `placed` puts them at 1:`scale`.
fn situation_summary(
    sheet: &Planned,
    placed: &[PlacedView],
    scale: u32,
) -> Option<SituationSummary> {
    let page_scale = f64::from(scale);
    (sheet.kind == SheetKind::Situation).then(|| SituationSummary {
        scale,
        crosses: sheet
            .views
            .views
            .iter()
            .zip(placed)
            .flat_map(|(view, placed)| {
                view.grid.iter().map(|cross| SituationCross {
                    coordinates_m: cross.coordinates_m,
                    at_mm: [
                        placed.origin[0] + (cross.at[0] - placed.min[0]) / page_scale,
                        placed.origin[1] - (cross.at[1] - placed.min[1]) / page_scale,
                    ],
                })
            })
            .collect(),
    })
}

/// The sheet of the sections and that of the elevations, those that draw
/// anything, `min` and `max` as for [`plan_sheets`].
fn section_and_elevation_sheets(
    solids: &[DrawingSolid],
    edges: &[SolidEdges],
    options: &DrawingSetOptions,
    (min, max): (Point, Point),
    first_cut: f64,
    stop: &AtomicBool,
) -> Result<(Vec<Planned>, ScaledSheets), ProjectDrawingError> {
    let mut sheets = Vec::new();
    let title_of = |view: ProjectView| view_title(options, view);
    let frames = view_frames(min, max, first_cut, false);
    let levels = section_levels(solids, options, stop)?;
    let drawn = |wanted: &[ProjectView]| {
        frames
            .iter()
            .filter(|(view, _)| wanted.contains(view))
            .map(|(view, frame)| {
                let mut drawn = draw_view(*view, *frame, solids, edges);
                drawn.levels.clone_from(&levels);
                let upright = PlanAnnotations::project_upright(
                    frame,
                    &options.annotations,
                    lerp(min, max, 0.5),
                    options.decimal_separator,
                );
                if upright.counts.dimensions > 0 {
                    drawn.annotate(upright);
                }
                let (facing, title) = named_elevation(*view, frame, options, title_of(*view));
                drawn.facing = facing;
                (drawn, title)
            })
            .collect::<Vec<_>>()
    };
    for (kind, views, per_row, title) in [
        (
            SheetKind::Sections,
            drawn(&[ProjectView::LongitudinalSection, ProjectView::CrossSection])
                .into_iter()
                .map(|(mut section, title)| {
                    section.detail_crops = detail_crops(&options.details, section.view);
                    (section, title)
                })
                .collect(),
            2,
            named(&options.sheet_titles.sections, "Sections"),
        ),
        (
            SheetKind::Elevations,
            drawn(&[
                ProjectView::Front,
                ProjectView::Back,
                ProjectView::Left,
                ProjectView::Right,
            ]),
            2,
            named(&options.sheet_titles.elevations, "Elevations"),
        ),
    ] {
        let (views, titles) = sheet_views(views, per_row);
        if !views.views.is_empty() {
            sheets.push(Planned {
                kind,
                title,
                views,
                titles,
            });
        }
    }
    let mut by_scale = BTreeMap::<u32, Vec<(DrawnView, String)>>::new();
    let mut beside = Vec::new();
    for (index, detail) in options.details.iter().enumerate() {
        detail.check(index)?;
        let (section, _) = drawn(&[detail.section])
            .pop()
            .ok_or(DetailError::NothingInCrop { detail: index })?;
        let mut view = cropped(section, detail.corners, index)?;
        view.detail = Some(index);
        let title = detail.caption(format!("Detail {}", index + 1));
        if detail.beside_section {
            // On a sheet at another scale its caption states its own.
            view.own_scale = Some(detail.scale);
            beside.push((view, format!("{title} (1:{})", detail.scale)));
        } else {
            by_scale
                .entry(detail.scale)
                .or_default()
                .push((view, title));
        }
    }
    if let Some(sections) = sheets
        .iter_mut()
        .find(|sheet| sheet.kind == SheetKind::Sections)
    {
        let (views, titles) = sheet_views(beside, 2);
        let first = sections.views.views.len();
        sections.views.views.extend(views.views);
        sections.titles.extend(titles);
        let rows = views.rows.into_iter();
        sections
            .views
            .rows
            .extend(rows.map(|row| row.iter().map(|index| first + index).collect()));
    }
    let details = by_scale
        .into_iter()
        .map(|(scale, views)| {
            let (views, titles) = sheet_views(views, 2);
            let title = named(&options.sheet_titles.details, "Details");
            let kind = SheetKind::Details { scale };
            let sheet = Planned {
                kind,
                title,
                views,
                titles,
            };
            (sheet, scale)
        })
        .collect();
    Ok((sheets, details))
}

/// Draws each view of `planned` `scales` gives a scale of its own ([`asked_scale`]) at it,
/// its caption stating it as a detail's beside its section does.
fn own_scales(planned: &mut [Planned], scales: &[ViewScale]) {
    for sheet in planned {
        for (view, title) in sheet.views.views.iter_mut().zip(&mut sheet.titles) {
            let asked = view_id(sheet.kind, view).and_then(|id| asked_scale(scales, id));
            if let (None, Some(scale)) = (view.own_scale, asked) {
                view.own_scale = Some(scale);
                *title = format!("{title} (1:{scale})");
            }
        }
    }
}

/// The crops the `details` take of `section`, each with its number, from 1 in the order
/// given: what the section frames and marks so a reader finds each detail.
fn detail_crops(details: &[DetailView], section: ProjectView) -> Vec<([[f64; 2]; 2], String)> {
    details
        .iter()
        .enumerate()
        .filter(|(_, detail)| detail.section == section)
        .map(|(index, detail)| (detail.corners, (index + 1).to_string()))
        .collect()
}

/// Adds the sheets at a scale of their own to `planned` with their formats and scales:
/// the site plan `site` first, the `details` last, each paged onto the format the caller
/// fixes, `requested`, or on the smallest that holds it.
///
/// # Errors
/// [`ProjectDrawingError::DoesNotFit`] when a detail does not fit.
fn add_own_scale_sheets(
    (planned, formats, scales): (&mut Vec<Planned>, &mut Vec<SheetFormat>, &mut Vec<u32>),
    site: Option<(Planned, SheetFormat, u32)>,
    details: ScaledSheets,
    requested: Option<SheetFormat>,
) -> Result<(), ProjectDrawingError> {
    if let Some((site, format, site_scale)) = site {
        planned.insert(0, site);
        formats.insert(0, format);
        scales.insert(0, site_scale);
    }
    for (sheet, scale) in details {
        let pages = match requested {
            Some(format) => paged(vec![sheet], format, scale)?,
            None => vec![sheet],
        };
        for page in pages {
            formats.push(format_at_scale(&page.views, requested, scale)?);
            scales.push(scale);
            planned.push(page);
        }
    }
    Ok(())
}

/// `title`, else `fallback` when it is blank.
fn named(title: &str, fallback: &str) -> String {
    if title.trim().is_empty() {
        fallback.to_owned()
    } else {
        title.to_owned()
    }
}

/// The title under `view`, a section's with its letters (A-A, B-B), which
/// the plans mark.
fn view_title(options: &DrawingSetOptions, view: ProjectView) -> String {
    let title = options
        .view_titles
        .get(&view)
        .cloned()
        .unwrap_or_else(|| format!("{view:?}"));
    lettered(view, title)
}

/// The north arrow of a plan seen along `frame`, when the options set north.
fn north_arrow(frame: &ViewFrame, options: &DrawingSetOptions) -> Option<NorthArrow> {
    options
        .north_deg
        .and_then(|north| NorthArrow::of(frame, north, &options.north_letter))
}

/// The side of the world elevation `view` seen along `frame` shows, when the
/// options set north, and its title: the side's when the options name it,
/// else `fallback` (review 2026-11-08 §5.2). A section has no side.
fn named_elevation(
    view: ProjectView,
    frame: &ViewFrame,
    options: &DrawingSetOptions,
    fallback: String,
) -> (Option<CompassSide>, String) {
    let facing = options
        .north_deg
        .filter(|_| !view.is_cut())
        .and_then(|north| elevation_side(frame, north));
    let title = facing
        .and_then(|side| options.facing_titles.get(&side))
        .filter(|title| !title.trim().is_empty())
        .cloned()
        .unwrap_or(fallback);
    (facing, title)
}

/// The height of ±0,000: where the options set it, else the ground floor, of
/// the table of storeys when there is one.
fn zero_level(solids: &[DrawingSolid], options: &DrawingSetOptions) -> f64 {
    options.zero_level_mm.unwrap_or_else(|| {
        if options.storeys.is_empty() {
            ground_floor(solids)
        } else {
            table_ground_floor(&options.storeys)
        }
    })
}

/// The level marks of the sections and elevations (Měchenice MECH-6): ±0,000
/// where the options set it, else at the ground floor; every floor, with a
/// plan of its own or not, the model's top and its bottom below ±0,000 (review
/// 2026-11-04 MF-141); [`ProjectDrawingError::Cancelled`] once `stop` is set
/// (review 2026-11-07 P3).
fn section_levels(
    solids: &[DrawingSolid],
    options: &DrawingSetOptions,
    stop: &AtomicBool,
) -> Result<Vec<(f64, String)>, ProjectDrawingError> {
    let Some((low, high)) = bounds(solids) else {
        return Ok(Vec::new());
    };
    let datum = zero_level(solids, options);
    let floors = if options.storeys.is_empty() {
        marked_floor_levels(solids, stop).ok_or(ProjectDrawingError::Cancelled)?
    } else {
        let mut floors = finished_floors(&options.storeys);
        floors.extend(
            options
                .storeys
                .iter()
                .map(|storey| f64::from(storey.structural_mm)),
        );
        floors.sort_by(f64::total_cmp);
        floors
    };
    Ok(level_heights(datum, &floors, low[2], high[2])
        .into_iter()
        .map(|height| (height, level_label(height - datum, options)))
        .collect())
}

/// A level `above_datum_mm` over ±0,000 as its mark writes it, ±0,000 followed
/// by its altitude when the options give one ("±0,000 = 245,300 m n. m. Bpv").
fn level_label(above_datum_mm: f64, options: &DrawingSetOptions) -> String {
    let text = level_text(above_datum_mm, options.decimal_separator);
    match &options.zero_altitude {
        Some(altitude) if text.starts_with('±') => format!("{text} {altitude}"),
        _ => text,
    }
}

/// The frame of a `format` sheet, its title block filled with `values` and
/// the set's revisions beside it. Returns how far left of the frame's right edge
/// they reach together.
fn draw_frame(
    page: &mut Page,
    format: SheetFormat,
    options: &DrawingSetOptions,
    values: &TitleBlock,
) -> Result<f64, ProjectDrawingError> {
    let standard;
    let template = match &options.title_template {
        Some(template) => template,
        None => {
            standard = TitleBlockTemplate::standard(SheetLanguage::English)
                .map_err(ProjectDrawingError::TitleTemplate)?;
            &standard
        }
    };
    let text = TitleBlockText {
        labels: &options.title_labels,
        values,
        free_values: &options.title_free_values,
    };
    draw_frame_and_title_block(page, format, template, text)?;
    super::folding::draw_folding_marks(page);
    let footprint = template.footprint_width_mm();
    let revisions = draw_revisions(
        page,
        format,
        footprint,
        &options.revision_captions,
        &options.revisions,
    )?;
    Ok(footprint + revisions)
}

/// Shop drawing `drawing` as sheet `number`, its title block filled with `values`.
fn shop_sheet(
    drawing: usize,
    shop: PlannedShop,
    number: usize,
    options: &DrawingSetOptions,
    values: &TitleBlock,
    pens: &PenTable,
    stop: &AtomicBool,
) -> Result<SetSheet, ProjectDrawingError> {
    let columns = &options.shop.columns;
    let blank = || Page {
        size_mm: shop.format.size_mm(),
        marks: Vec::new(),
    };
    let mut page = blank();
    shop.draw(&mut page, columns, None, pens);
    draw_frame(&mut page, shop.format, options, values)?;
    let visible = shop.visible_lines(stop);
    let mut lines = blank();
    shop.draw(&mut lines, columns, Some(&visible), pens);
    draw_frame(&mut lines, shop.format, options, values)?;
    let summary = |title: &str, view: &DrawnView| ViewSummary {
        view: ProjectView::Shop,
        id: None,
        title: title.to_owned(),
        cut_solids: 0,
        cut_at_mm: None,
        extent_mm: extent(view).map(|value| (value * 10.0).round() / 10.0),
        own_scale: None,
        levels: Vec::new(),
        floor_level: None,
        scale_bar_m: None,
        place: None,
        facing: None,
        north_arrow: false,
        section_marks: Vec::new(),
        dimension_chains: Vec::new(),
        room_dimensions: Vec::new(),
        rooms_not_dimensioned: Vec::new(),
        rooms: Vec::new(),
        rooms_not_measured: Vec::new(),
        unnamed_spaces: Vec::new(),
    };
    let views = std::iter::once(summary(&shop.title, &shop.view))
        .chain(
            shop.layers
                .iter()
                .map(|(title, layer)| summary(title, layer)),
        )
        .collect();
    Ok(SetSheet {
        kind: SheetKind::Shop { drawing },
        number,
        views,
        title: shop.title,
        format: shop.format,
        page,
        lines,
        placed: Vec::new(),
        annotations: AnnotationCounts::default(),
        underlay_lines: 0,
        underlay_images: Vec::new(),
        underlay_images_left_out: Vec::new(),
        openings: Vec::new(),
        shop: Some(shop.summary),
        cutting: None,
        situation: None,
        legend: Vec::new(),
        legend_left_out: Vec::new(),
        buildups: Vec::new(),
    })
}
