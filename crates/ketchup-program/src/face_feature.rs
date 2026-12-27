//! Which body a face of a part comes from: one cut out of the part, or one joined to it, as
//! the part's stored booleans name it. So "what is this for" is answered about the slot or the
//! lever pointed at, not only about the whole part.
use crate::face_at::{FaceSample, lying_on, on_surface};
use crate::face_label::{finish_faces, split_outside, split_suffix};
use crate::faces::FaceFrame;
use crate::model::{Part, ProgramOperation, ProgramPartBody};

/// The body all of `found` name; `None` when they differ or one names none.
fn alike<'a>(mut found: impl Iterator<Item = Option<&'a Part>>) -> Option<&'a Part> {
    let first = found.next()??;
    found
        .all(|other| other.is_some_and(|other| std::ptr::eq(first, other)))
        .then_some(first)
}

impl Part {
    /// For each of `faces`, the described body of the boolean that made it, the innermost one
    /// where that body was itself made of others. `None` for a face of the part itself or of a
    /// body `describe()` says nothing of, and where several bodies share the face. With
    /// `as_built` false the solid was changed since, so a face on no known surface may be new.
    #[must_use]
    pub fn face_features(&self, faces: &[FaceSample<'_>], as_built: bool) -> Vec<Option<&Self>> {
        if !self.is_solid() || self.booleans().next().is_none() {
            return vec![None; faces.len()];
        }
        let frames = if faces.iter().all(|face| face.label.is_some()) {
            Vec::new()
        } else {
            self.face_frames()
        };
        let slack = self.outline_slack();
        (faces.iter())
            .map(|face| match face.label {
                Some(label) => self.feature_of_face(label),
                None => self.feature_of_surface(&frames, face, slack, as_built),
            })
            .collect()
    }

    /// The described body behind a face the kernel gave no name, told by the surfaces of the
    /// part it lies on.
    fn feature_of_surface(
        &self,
        frames: &[FaceFrame],
        face: &FaceSample<'_>,
        slack: f64,
        as_built: bool,
    ) -> Option<&Self> {
        let owner = |frame: &FaceFrame| self.feature_of_face(&frame.name);
        if lying_on(frames, face, slack).next().is_some() {
            return alike(lying_on(frames, face, slack).map(owner));
        }
        if on_surface(frames, face).next().is_none() {
            if !as_built {
                return None;
            }
            // On none of the known surfaces: of the one body that has others, if there is one.
            let mut unknown = Vec::new();
            self.owners_of_unknown_surfaces(None, &mut unknown);
            return alike(unknown.into_iter());
        }
        // One face made of several, as the two halves of a round hole.
        let holds = |frame: &FaceFrame, corner: &[f64; 3]| frame.contains(*corner, slack);
        let pieces = on_surface(frames, face)
            .filter(|frame| face.corners.iter().any(|corner| holds(frame, corner)))
            .collect::<Vec<_>>();
        (face.corners.iter())
            .all(|corner| pieces.iter().any(|frame| holds(frame, corner)))
            .then(|| alike(pieces.iter().map(|frame| owner(frame))))?
    }

    /// The bodies with a surface [`Part::face_frames`] does not tell, each as the described
    /// body it belongs to; `owner` is that of this one.
    fn owners_of_unknown_surfaces<'a>(
        &'a self,
        owner: Option<&'a Self>,
        found: &mut Vec<Option<&'a Self>>,
    ) {
        let known = match &self.body {
            ProgramPartBody::Extrusion { segments, .. } => {
                self.body_face_frames().len() == segments.len() + 2
            }
            _ => false,
        };
        let shaped = self.operations.iter().any(|operation| {
            !matches!(
                operation,
                ProgramOperation::Boolean(_)
                    | ProgramOperation::Mirror(_)
                    | ProgramOperation::FaceOffset(_)
            )
        });
        if !known || shaped {
            found.push(owner);
        }
        for boolean in self.booleans() {
            let tool = &boolean.tool;
            let owner = if tool.is_described() {
                Some(tool)
            } else {
                owner
            };
            tool.owners_of_unknown_surfaces(owner, found);
        }
    }

    fn is_described(&self) -> bool {
        self.title().is_some() || self.note().is_some()
    }

    /// Whether [`Part::face_features`] has any body to tell.
    #[must_use]
    pub fn has_described_features(&self) -> bool {
        self.booleans()
            .any(|boolean| boolean.tool.is_described() || boolean.tool.has_described_features())
    }

    /// The described body the face called `name` comes from; `name` is the program's or the
    /// exact kernel's, which joins the names of faces that became one with `+`.
    fn feature_of_face(&self, name: &str) -> Option<&Self> {
        // The `+` of the program's own `x+` ends a name and joins nothing.
        let joined = split_outside(name, '+')
            .into_iter()
            .filter(|face| !face.is_empty());
        alike(joined.map(|face| {
            let face = split_suffix(face).map_or(face, |(face, _)| face);
            match finish_faces(face) {
                Some((_, sides)) => alike(
                    split_outside(sides, ',')
                        .into_iter()
                        .map(|side| self.feature_of_face(side.trim())),
                ),
                None => self.feature_of_operation(face),
            }
        }))
    }

    /// The body behind `<operation>.<face>`. A name two operations could have begun is not
    /// guessed at.
    fn feature_of_operation(&self, name: &str) -> Option<&Self> {
        let mut made = self.operations.iter().filter_map(|operation| {
            let face = name.strip_prefix(operation.name())?.strip_prefix('.')?;
            Some((operation, face))
        });
        let (operation, face) = made.next()?;
        if made.next().is_some() {
            return None;
        }
        match operation {
            ProgramOperation::Boolean(boolean) => {
                let tool = &boolean.tool;
                (tool.feature_of_face(face)).or_else(|| tool.is_described().then_some(tool))
            }
            ProgramOperation::Shell(_) => self.feature_of_face(face),
            _ => None,
        }
    }
}
