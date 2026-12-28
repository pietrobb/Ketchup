//! Which body a face of a part comes from: one cut out of the part, or one joined to it, as
//! the part's stored booleans name it. So "what is this for" is answered about the slot or the
//! lever pointed at, not only about the whole part.
use crate::face_at::{FaceSample, lying_on, on_surface};
use crate::face_label::{finish_faces, split_outside, split_suffix};
use crate::faces::FaceFrame;
use crate::model::{
    CARD_NOTE, CARD_TITLE, Part, ProgramBoolean, ProgramBooleanKind, ProgramOperation,
    ProgramPartBody, operation_card,
};

/// The body all of `found` name; `None` when they differ or one names none.
fn alike<'a>(mut found: impl Iterator<Item = Option<&'a Part>>) -> Option<&'a Part> {
    let first = found.next()??;
    found
        .all(|other| other.is_some_and(|other| std::ptr::eq(first, other)))
        .then_some(first)
}

/// The one body `found` name, those that name none left out; `None` when they differ.
fn the_one<'a>(found: impl Iterator<Item = Option<&'a Part>>) -> Option<&'a Part> {
    alike(found.filter(Option::is_some))
}

/// The face of the hole or pocket tool `tool` in the kernel's `name` when it was machined
/// together with the body: the planner calls it `<part> hole <id> pocket` or
/// `<part> pocket <id> cut` there, after the part the solid was first made for.
fn machined_face<'a>(name: &'a str, tool: &str) -> Option<&'a str> {
    let made = match tool.split_once(' ')?.0 {
        "hole" => "pocket",
        "pocket" => "cut",
        _ => return None,
    };
    let (_, face) = name.split_once(&format!(" {tool} {made}."))?;
    Some(face)
}

impl Part {
    /// For each of `faces`, the described body of the boolean that made it, the innermost one
    /// where that body was itself made of others. `None` for a face of the part itself or of a
    /// body `describe()` says nothing of, and where several bodies share the face. With
    /// `as_built` false the solid was changed since, so a face on no known surface may be new.
    /// Holes, pockets and cuts are told of [`Part::with_described_machining`] only.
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
                Some(label) => self.feature_of_face(label, None),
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
        let owner = |frame: &FaceFrame| self.feature_of_face(&frame.name, None);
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

    /// This part with each hole, pocket and cut `describe()` says something of as a body
    /// subtracted from it, called and described like the operation; those of a body joined to
    /// it too.
    #[must_use]
    pub fn with_described_machining(&self) -> Self {
        self.with_machining_told(true)
    }

    /// With `whole` false only the booleans of this body are told: of a tool that is subtracted
    /// or intersected the solid takes the shape and the booleans, not the holes and cuts.
    fn with_machining_told(&self, whole: bool) -> Self {
        let mut part = self.clone();
        for (index, operation) in part.operations.iter_mut().enumerate() {
            if let ProgramOperation::Boolean(boolean) = operation {
                let joined = boolean.kind == ProgramBooleanKind::Union;
                boolean.tool = boolean.tool.with_machining_told(joined);
                continue;
            }
            if !whole {
                continue;
            }
            let cards = self.cards_of(operation.name());
            if cards.iter().all(|(_, text)| text.is_none()) {
                continue;
            }
            let mut tool = match operation {
                ProgramOperation::Hole(hole) => self.hole_tool(hole).tool,
                ProgramOperation::Pocket(pocket) => self.pocket_tool(pocket).tool,
                ProgramOperation::Cut(cut) => self.cut_tool(index, cut),
                _ => continue,
            };
            // The kernel's faces carry the name of the tool, those of a cut its own.
            let name = match operation {
                ProgramOperation::Cut(cut) => cut.name.clone(),
                _ => std::mem::take(&mut tool.name),
            };
            tool.name = operation.name().to_owned();
            for (key, text) in cards {
                if let Some(text) = text {
                    tool.attributes.insert(key.to_owned(), text.clone());
                }
            }
            *operation = ProgramOperation::Boolean(Box::new(ProgramBoolean {
                name,
                kind: ProgramBooleanKind::Subtract,
                tool,
            }));
        }
        part
    }

    /// The title and the note of the operation called `id`.
    fn cards_of(&self, id: &str) -> [(&'static str, Option<&String>); 2] {
        [CARD_TITLE, CARD_NOTE].map(|key| (key, self.attributes.get(&operation_card(key, id))))
    }

    /// Whether `describe()` says the same of the holes, pockets and cuts of both parts.
    #[must_use]
    pub fn machining_described_like(&self, other: &Self) -> bool {
        self.operations.len() == other.operations.len()
            && (self.operations.iter().zip(&other.operations))
                .all(|(own, others)| self.cards_of(own.name()) == other.cards_of(others.name()))
    }

    /// Whether [`Part::face_features`] has any body, hole, pocket or cut to tell.
    #[must_use]
    pub fn has_described_features(&self) -> bool {
        self.tells_features(true)
    }

    /// `whole` as in [`Part::with_machining_told`].
    fn tells_features(&self, whole: bool) -> bool {
        self.booleans().any(|boolean| {
            let joined = boolean.kind == ProgramBooleanKind::Union;
            boolean.tool.is_described() || boolean.tool.tells_features(joined)
        }) || whole
            && (self.operations.iter())
                .flat_map(|operation| self.cards_of(operation.name()))
                .any(|(_, text)| text.is_some())
    }

    /// The described body the face called `name` comes from; `name` is the program's or the
    /// exact kernel's, which joins the names of faces that became one with `+`. A rounded or
    /// bevelled edge is of the one described body beside it, as the sharp one was; `own` is the
    /// described body the faces of this one belong to, `None` in the part clicked.
    fn feature_of_face<'a>(&'a self, name: &str, own: Option<&'a Self>) -> Option<&'a Self> {
        // The `+` of the program's own `x+` ends a name and joins nothing.
        let joined = (self.joined_faces(name).into_iter()).filter(|face| !face.is_empty());
        alike(joined.map(|face| {
            let face = split_suffix(face).map_or(face, |(face, _)| face);
            match finish_faces(face) {
                Some((_, sides)) => the_one(
                    split_outside(sides, ',')
                        .into_iter()
                        .map(|side| self.feature_of_face(side.trim(), own).or(own)),
                ),
                None => self.feature_of_operation(face, own),
            }
        }))
    }

    /// `name` split at every `+` that joins two faces, not at one an operation is called by, as
    /// `countersink z+ 20 20`.
    fn joined_faces<'a>(&self, name: &'a str) -> Vec<&'a str> {
        let mut called = Vec::new();
        self.operations_called_with_plus(&mut called);
        let in_a_name = |at: usize| {
            called.iter().any(|operation| {
                (operation.match_indices('+'))
                    .filter_map(|(plus, _)| name.get(at.checked_sub(plus)?..))
                    .filter_map(|rest| rest.strip_prefix(operation))
                    .any(|rest| rest.starts_with(['.', ' ']))
            })
        };
        let (mut from, mut at, mut faces) = (0, 0, Vec::new());
        for piece in split_outside(name, '+') {
            at += piece.len();
            if at == name.len() || !in_a_name(at) {
                faces.push(&name[from..at]);
                from = at + 1;
            }
            at += 1;
        }
        faces
    }

    /// The operations with a `+` in their name, those of the bodies of the booleans too.
    fn operations_called_with_plus<'a>(&'a self, found: &mut Vec<&'a str>) {
        for operation in &self.operations {
            if operation.name().contains('+') {
                found.push(operation.name());
            }
            if let ProgramOperation::Boolean(boolean) = operation {
                boolean.tool.operations_called_with_plus(found);
            }
        }
    }

    /// The body behind `<operation>.<face>`. A name two operations could have begun is not
    /// guessed at.
    fn feature_of_operation<'a>(&'a self, name: &str, own: Option<&'a Self>) -> Option<&'a Self> {
        let mut made = self.operations.iter().filter_map(|operation| {
            let face = (name.strip_prefix(operation.name()))
                .and_then(|face| face.strip_prefix('.'))
                .or_else(|| machined_face(name, operation.name()))?;
            Some((operation, face))
        });
        let (operation, face) = made.next()?;
        if made.next().is_some() {
            return None;
        }
        match operation {
            ProgramOperation::Boolean(boolean) => {
                let tool = &boolean.tool;
                let described = tool.is_described().then_some(tool);
                (tool.feature_of_face(face, described.or(own))).or(described)
            }
            ProgramOperation::Shell(_) => self.feature_of_face(face, own),
            _ => None,
        }
    }
}
