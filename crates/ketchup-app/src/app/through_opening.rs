//! The opening a click goes through: in the middle of a slot or a window one sees through, the
//! view meets no wall of it, only what lies behind, or nothing.
use super::annotations_view::distance_to_segment;
use super::feature_card::FeatureCard;
use crate::*;
use ketchup_model::exact_face_outline::{EdgeMatcher, border_loops};
use ketchup_model::exact_product::ExactBodyPackage;
use ketchup_model::tolerance::{DEFAULT_LINEAR_TOLERANCE_MM, ROUNDING};
use ketchup_program::FeatureKind as CardKind;

/// A closed rim of a body the view goes through.
struct Rim<'a> {
    path: InstancePath,
    package: &'a ExactBodyPackage,
    face: u32,
    /// In the frame of the body and on the screen.
    corners: Vec<([f64; 3], Pos2)>,
    area_px: f32,
}

impl Rim<'_> {
    /// The edges round it, the nearest to `pointer` first.
    fn edges(&self, pointer: Pos2) -> Vec<u32> {
        let next = self.corners.iter().cycle().skip(1);
        let mut sides = (self.corners.iter().zip(next))
            .map(|((from, a), (to, b))| (distance_to_segment(pointer, [*a, *b]), [*from, *to]))
            .collect::<Vec<_>>();
        sides.sort_by(|(left, _), (right, _)| left.total_cmp(right));
        let matcher = EdgeMatcher::new(self.package.edge_evidence());
        let face = BTreeSet::from([self.face]);
        let mut edges = Vec::new();
        for (_, ends) in sides {
            if let Some(edge) = matcher.edge_of(&face, ends)
                && !edges.contains(&edge.edge_ordinal)
            {
                edges.push(edge.edge_ordinal);
            }
        }
        edges
    }
}

/// Twice the area `outline` goes round; `None` when `point` is not inside it.
fn area_around(point: Pos2, outline: &[([f64; 3], Pos2)]) -> Option<f32> {
    let (mut inside, mut area) = (false, 0.0);
    for ((_, a), (_, b)) in outline.iter().zip(outline.iter().cycle().skip(1)) {
        let (from, to) = (*a - point, *b - point);
        area += from.x * to.y - from.y * to.x;
        if (from.y > 0.0) != (to.y > 0.0)
            && from.x + (to.x - from.x) * from.y / (from.y - to.y) > 0.0
        {
            inside = !inside;
        }
    }
    inside.then_some(area.abs())
}

/// How far along `ray` it meets the plane the closed row of `corners` lies about.
fn distance_to_rim(ray: Ray, corners: &[Vec3]) -> Option<f64> {
    let first = *corners.first()?;
    let normal = (corners.windows(2)).fold(Vec3::new(0.0, 0.0, 0.0), |sum, side| {
        sum + cross(side[0] - first, side[1] - first)
    });
    let count = u32::try_from(corners.len()).ok()?;
    let middle = (corners.iter()).fold(Vec3::new(0.0, 0.0, 0.0), |sum, corner| {
        sum + (*corner - first)
    });
    let middle = first + middle * (1.0 / f64::from(count));
    let across = dot(ray.direction, normal);
    (across.abs() > ROUNDING * length(normal))
        .then(|| dot(middle - ray.origin, normal) / across)
        .filter(|distance| *distance > 0.0)
}

impl KetchupApp {
    /// An edge of the smallest hole, pocket or cut whose rim the view at `pointer` goes through
    /// before it meets anything. An opening none of whose rim shows is not what is meant.
    pub(super) fn opening_at_screen(&self, pointer: Pos2, rect: Rect) -> Option<SelectionId> {
        let ray = self.view_ray(pointer, rect)?;
        let met = (self.pick_result_at_screen(pointer, rect, 0.0))
            .map_or(f64::INFINITY, |pick| pick.primary.ray_distance_mm);
        self.refresh_interaction_projection_cache(&self.document.current());
        let cache = self.hover.projection_cache.borrow();
        let projector = self.screen_projector(rect);
        let mut rims = Vec::new();
        for (path, placement, package) in cache.as_ref()?.exact.bodies_along(ray) {
            let mut faces = BTreeMap::<u32, Vec<[[f64; 3]; 3]>>::new();
            for (index, triangle) in package.triangles().iter().enumerate() {
                if let Some(face) = package.triangle_face_ordinal(index) {
                    let corners = (triangle.vertex_indices)
                        .map(|at| package.vertices()[screen_projector::mesh_index(at)].position_mm);
                    faces.entry(face).or_default().push(corners);
                }
            }
            for (face, triangles) in faces {
                for outline in border_loops(&triangles) {
                    let world = (outline.iter())
                        .map(|[x, y, z]| transform_model_point(placement, Vec3::new(*x, *y, *z)))
                        .collect::<Vec<_>>();
                    let screen = world.iter().map(|corner| projector.project(*corner));
                    let corners = outline.into_iter().zip(screen).collect::<Vec<_>>();
                    let Some(area_px) = area_around(pointer, &corners) else {
                        continue;
                    };
                    let is_open = distance_to_rim(ray, &world).is_some_and(|distance| {
                        distance < met - DEFAULT_LINEAR_TOLERANCE_MM
                            && self.section_keeps(ray.at(distance))
                    });
                    if is_open && corners.iter().any(|(_, corner)| rect.contains(*corner)) {
                        rims.push(Rim {
                            path: path.clone(),
                            package,
                            face,
                            corners,
                            area_px,
                        });
                    }
                }
            }
        }
        rims.sort_by(|left, right| left.area_px.total_cmp(&right.area_px));
        rims.iter().find_map(|rim| {
            let feature_id = rim.package.producer_feature_id();
            rim.edges(pointer).into_iter().find_map(|ordinal| {
                let edge = self.bind_topological_selection(&TopologicalPickLocator {
                    instance_path: rim.path.clone(),
                    producer_feature_id: feature_id,
                    kind: TopologicalElementKind::Edge,
                    ordinal,
                })?;
                let opens = matches!(
                    self.feature_behind(&edge, None)?.kind,
                    CardKind::Hole
                        | CardKind::ThroughHole
                        | CardKind::Pocket
                        | CardKind::Cut
                        | CardKind::Removed
                );
                opens.then(|| SelectionId {
                    definition_id: rim.package.definition_id(),
                    instance_path: rim.path.clone(),
                    element: ElementId::TopologicalEdge {
                        feature_id,
                        ordinal,
                    },
                })
            })
        })
    }

    /// The opening the last click went through to what it picked, and the part it is in; not the
    /// one whose wall or floor was clicked.
    pub(crate) fn opening_clicked_through(&self) -> Option<(InstancePath, FeatureCard)> {
        let rim = self.selection.through.as_ref()?;
        let path = &rim.target().instance_path;
        let card = self.feature_behind(rim, None)?;
        let clicked = match &self.selection.clicked {
            Some((part, _)) => Some(&part.instance_path),
            None => self.selection.occurrences.first(),
        };
        let is_clicked = clicked == Some(path) && self.clicked_feature().as_ref() == Some(&card);
        (!is_clicked).then(|| (path.clone(), card))
    }

    /// What the part at `path` is told as beside something else.
    pub(crate) fn told_part_name(&self, path: &InstancePath) -> String {
        (self.part_card(path).title)
            .or_else(|| ketchup_application::rule_program_part_name(&self.document.current(), path))
            .unwrap_or_else(|| self.object_name(&PickedObject::Occurrence(path.clone())))
    }
}
