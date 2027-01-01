//! Polygonal material shared by opposite coplanar faces.
use crate::faces::{FaceFrame, FaceKind};
use crate::model::Part;
use ketchup_geometry::linalg::dot;
use ketchup_model::tolerance::CONTACT_FIT_MM;
use ketchup_model::tolerance::ROUNDING;

#[path = "contact_polygon.rs"]
pub(crate) mod polygon;

/// A shared face patch of positive area between two parts.
#[derive(Clone, Debug, PartialEq)]
pub struct Contact {
    pub axis: usize,
    pub face_a: String,
    pub face_b: String,
    pub min_mm: [f64; 3],
    pub max_mm: [f64; 3],
    pub normal: [f64; 3],
    pub u: [f64; 3],
    pub v: [f64; 3],
    /// Bounding rectangle, not necessarily contained in the material.
    pub origin_mm: [f64; 3],
    pub size_mm: [f64; 2],
    /// Boundary walk, possibly concave. Holes/disconnected rings are joined
    /// by doubled, zero-area connectors; these are not material edges.
    pub points_mm: Vec<[f64; 3]>,
    /// The parts may touch on less than this, or not at all: the outline of
    /// one of the faces is not known ([`FaceFrame::doubtful`]).
    pub doubtful: bool,
}

/// Largest total overlap of an opposing planar face pair. Unsupported surfaces
/// are not replaced with their bounding boxes. Curves use the face tessellation.
#[must_use]
pub fn contact(a: &Part, b: &Part) -> Option<Contact> {
    if a.obb().separation(&b.obb()) > CONTACT_FIT_MM {
        return None;
    }
    contact_with_faces(a, b, &planar_faces(a), &planar_faces(b))
}

/// `contact`, with each part's faces (`Part::face_frames`) from `faces`.
pub(crate) fn contact_of_frames(
    a: &Part,
    b: &Part,
    faces: impl Fn(&Part) -> std::rc::Rc<Vec<FaceFrame>>,
) -> Option<Contact> {
    if a.obb().separation(&b.obb()) > CONTACT_FIT_MM {
        return None;
    }
    let planar = |part| -> Vec<FaceFrame> {
        faces(part)
            .iter()
            .filter(|face| face.kind == FaceKind::Planar)
            .cloned()
            .collect()
    };
    contact_with_faces(a, b, &planar(a), &planar(b))
}

/// Every face patch `a` and `b` are known to share (a birdsmouth seat and its
/// plumb face), not only the largest.
#[must_use]
pub fn contacts(a: &Part, b: &Part) -> Vec<Contact> {
    ContactFaces::default().contacts(a, b)
}
fn contact_with_faces(
    a: &Part,
    b: &Part,
    local_faces_a: &[FaceFrame],
    local_faces_b: &[FaceFrame],
) -> Option<Contact> {
    contacts_with_faces(a, b, local_faces_a, local_faces_b, CONTACT_FIT_MM)
        .into_iter()
        .fold(
            None,
            |best: Option<(f64, Contact)>, (area, found)| match best {
                Some((previous, _)) if previous >= area => best,
                _ => Some((area, found)),
            },
        )
        .map(|(_, found)| found)
}

/// Every opposing planar face pair of `a` and `b` no more than `apart` from each
/// other and sharing positive area, with that area.
fn contacts_with_faces(
    a: &Part,
    b: &Part,
    local_faces_a: &[FaceFrame],
    local_faces_b: &[FaceFrame],
    apart: f64,
) -> Vec<(f64, Contact)> {
    let faces_b: Vec<_> = local_faces_b
        .iter()
        // The cached frames stay part-local.
        .map(|f| b.world_face(f))
        .collect();
    let mut found: Vec<(f64, Contact)> = Vec::new();
    for local_a in local_faces_a {
        let face_a = a.world_face(local_a);
        for face_b in &faces_b {
            if dot(face_a.normal, face_b.normal) > ROUNDING - 1.0
                || dot(
                    std::array::from_fn(|i| face_b.origin_mm[i] - face_a.origin_mm[i]),
                    face_a.normal,
                )
                .abs()
                    > apart
            {
                continue;
            }
            let other = face_b
                .planar_rings()
                .iter()
                .map(|ring| {
                    ring.iter()
                        .map(|p| face_a.coordinates(face_b.point(*p)))
                        .collect()
                })
                .collect();
            let patch = polygon::boolean(&face_a.planar_rings(), &other, false);
            let area = polygon::area(&patch);
            let points = polygon::walk(&patch);
            let (min, max) = points.iter().fold(
                ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]),
                |(lo, hi), p| {
                    (
                        std::array::from_fn(|i| lo[i].min(p[i])),
                        std::array::from_fn(|i| hi[i].max(p[i])),
                    )
                },
            );
            let longest = (max[0] - min[0]).max(max[1] - min[1]);
            if longest <= CONTACT_FIT_MM || area <= CONTACT_FIT_MM * longest {
                continue;
            }
            let axis = (0..3)
                .max_by(|i, j| {
                    local_a.normal[*i]
                        .abs()
                        .total_cmp(&local_a.normal[*j].abs())
                })
                .unwrap_or(2);
            let points_mm: Vec<_> = points.iter().map(|p| face_a.point(*p)).collect();
            let (min_mm, max_mm) = points_mm.iter().fold(
                ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]),
                |(lo, hi), p| {
                    (
                        std::array::from_fn(|i| lo[i].min(p[i])),
                        std::array::from_fn(|i| hi[i].max(p[i])),
                    )
                },
            );
            found.push((
                area,
                Contact {
                    axis,
                    face_a: face_a.name.clone(),
                    face_b: face_b.name.clone(),
                    min_mm,
                    max_mm,
                    normal: face_a.normal,
                    u: face_a.u,
                    v: face_a.v,
                    origin_mm: face_a.point(min),
                    size_mm: [max[0] - min[0], max[1] - min[1]],
                    points_mm,
                    doubtful: local_a.doubtful || face_b.doubtful,
                },
            ));
        }
    }
    found
}

/// Where `a` and `b` face each other across no more than `apart`, on `a`.
pub(crate) fn contacts_across(a: &Part, b: &Part, apart: f64) -> Vec<Contact> {
    contacts_with_faces(a, b, &planar_faces(a), &planar_faces(b), apart)
        .into_iter()
        .map(|(_, found)| found)
        .filter(|contact| !contact.doubtful)
        .collect()
}

/// Face frames by part and the contacts of each pair asked for, so the load
/// path and the loads measure every pair once.
#[derive(Default)]
pub(crate) struct ContactFaces<'a> {
    faces: std::collections::BTreeMap<&'a str, Vec<FaceFrame>>,
    pairs: std::collections::BTreeMap<(&'a str, &'a str), Vec<Contact>>,
    #[cfg(test)]
    reused: usize,
}
impl<'a> ContactFaces<'a> {
    fn cache(&mut self, a: &'a Part, b: &'a Part) -> bool {
        if a.obb().separation(&b.obb()) > CONTACT_FIT_MM {
            return false;
        }
        for part in [a, b] {
            self.faces
                .entry(&part.name)
                .or_insert_with(|| planar_faces(part));
        }
        true
    }

    pub fn contact(&mut self, a: &'a Part, b: &'a Part) -> Option<Contact> {
        if !self.cache(a, b) {
            return None;
        }
        contact_with_faces(
            a,
            b,
            &self.faces[a.name.as_str()],
            &self.faces[b.name.as_str()],
        )
    }

    /// Every face patch the parts are known to share, not only the largest:
    /// what a doubtful one would carry or hold is not verified.
    pub fn contacts(&mut self, a: &'a Part, b: &'a Part) -> Vec<Contact> {
        let mut found = self.every_contact(a, b);
        found.retain(|contact| !contact.doubtful);
        found
    }

    /// [`Self::contacts`] and the doubtful ones.
    pub fn every_contact(&mut self, a: &'a Part, b: &'a Part) -> Vec<Contact> {
        let key = (a.name.as_str(), b.name.as_str());
        if let Some(found) = self.pairs.get(&key) {
            #[cfg(test)]
            {
                self.reused += 1;
            }
            return found.clone();
        }
        let found: Vec<Contact> = if self.cache(a, b) {
            contacts_with_faces(
                a,
                b,
                &self.faces[a.name.as_str()],
                &self.faces[b.name.as_str()],
                CONTACT_FIT_MM,
            )
            .into_iter()
            .map(|(_, found)| found)
            .collect()
        } else {
            Vec::new()
        };
        self.pairs.insert(key, found.clone());
        found
    }

    /// How many pairs had their contacts measured, and how many answers
    /// came from that cache.
    #[cfg(test)]
    pub fn measured_and_reused(&self) -> (usize, usize) {
        (self.pairs.len(), self.reused)
    }

    /// How many parts had their faces measured.
    #[cfg(test)]
    pub fn parts_measured(&self) -> usize {
        self.faces.len()
    }
}

/// Why a doubtful contact is not counted as a support.
pub(crate) fn doubted_rest(upper: &str, lower: &str) -> String {
    format!(
        "whether {upper} rests on {lower} is not verified: a boolean shaped a face there with a body whose section is not followed"
    )
}

/// [`doubted_rest`] of a part under `carrier` or beside it.
pub(crate) fn doubted_hold(part: &str, carrier: &str) -> String {
    format!(
        "whether {part} hangs from or leans on {carrier} is not verified: a boolean shaped a face there with a body whose section is not followed"
    )
}

fn planar_faces(part: &Part) -> Vec<FaceFrame> {
    part.face_frames()
        .into_iter()
        .filter(|face| face.kind == FaceKind::Planar)
        .collect()
}
