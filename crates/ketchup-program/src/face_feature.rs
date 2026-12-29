//! Which body a face of a part comes from: one cut out of the part, or one joined to it, as
//! the part's stored booleans name it. So "what is this for" is answered about the slot or the
//! lever pointed at, not only about the whole part. One `describe()` says nothing of is told by
//! its kind and name.
use crate::face_at::{FaceSample, lying_on, on_surface};
use crate::face_label::{finish_faces, split_outside, split_suffix};
use crate::faces::{FaceFrame, FaceKind};
use crate::model::{
    CARD_KIND, CARD_NAMESPACE, CARD_NOTE, CARD_TITLE, CARD_WHOLE, Part, ProgramBoolean,
    ProgramBooleanKind, ProgramOperation, ProgramPartBody, operation_card,
};
use ketchup_tolerance::PICK_NEAR_OUTLINE_MM;
use std::cell::LazyCell;

/// What a feature is of the part it belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeatureKind {
    Hole,
    ThroughHole,
    Pocket,
    Cut,
    /// A body subtracted from the part.
    Removed,
    /// A body the part was intersected with.
    Common,
    /// A body joined to the part.
    Joined,
}

impl FeatureKind {
    const ALL: [Self; 7] = [
        Self::Hole,
        Self::ThroughHole,
        Self::Pocket,
        Self::Cut,
        Self::Removed,
        Self::Common,
        Self::Joined,
    ];

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Hole => "hole",
            Self::ThroughHole => "through_hole",
            Self::Pocket => "pocket",
            Self::Cut => "cut",
            Self::Removed => "removed_body",
            Self::Common => "common_body",
            Self::Joined => "joined_body",
        }
    }

    fn of(operation: &ProgramOperation) -> Option<Self> {
        Some(match operation {
            ProgramOperation::Hole(hole) if hole.through => Self::ThroughHole,
            ProgramOperation::Hole(_) => Self::Hole,
            ProgramOperation::Pocket(_) => Self::Pocket,
            ProgramOperation::Cut(_) => Self::Cut,
            ProgramOperation::Boolean(boolean) => match boolean.kind {
                ProgramBooleanKind::Subtract => Self::Removed,
                ProgramBooleanKind::Intersect => Self::Common,
                ProgramBooleanKind::Union => Self::Joined,
            },
            _ => return None,
        })
    }

    /// Whether it was made by hole(), pocket() or cut(), not with a body of its own.
    fn is_machined(self) -> bool {
        matches!(
            self,
            Self::Hole | Self::ThroughHole | Self::Pocket | Self::Cut
        )
    }
}

/// The body all of `found` name; `None` when they differ or one names none.
fn alike<'a>(mut found: impl Iterator<Item = Option<&'a Part>>) -> Option<&'a Part> {
    let first = found.next()??;
    found
        .all(|other| other.is_some_and(|other| std::ptr::eq(first, other)))
        .then_some(first)
}

/// The one body `found` name, those that name none left out, and so what is the part itself
/// beside another; where they differ, the one described body among them.
fn the_one<'a>(found: impl Iterator<Item = Option<&'a Part>>) -> Option<&'a Part> {
    let mut found = found.flatten().collect::<Vec<_>>();
    if !found.iter().all(|body| body.is_part_itself()) {
        found.retain(|body| !body.is_part_itself());
    }
    let described = found.iter().filter(|body| body.is_described());
    alike(found.iter().copied().map(Some)).or_else(|| alike(described.copied().map(Some)))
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
    /// For each of `faces`, the body of the boolean that made it. Where that body was itself
    /// made of others, the innermost described one, else the outermost. `None` for a face of
    /// the part itself and where several bodies share the face. With `as_built` false the
    /// solid was changed since, so a face on no known surface may be new. Only
    /// [`Part::with_features_told`] tells holes, pockets and cuts.
    #[must_use]
    pub fn face_features(&self, faces: &[FaceSample<'_>], as_built: bool) -> Vec<Option<&Self>> {
        if !self.is_solid() || self.booleans().next().is_none() {
            return vec![None; faces.len()];
        }
        let spans = if faces.iter().all(|face| face.label.is_some()) {
            Vec::new()
        } else {
            self.face_spans()
        };
        // Trimming the outlines costs a polygon boolean for each hole.
        let frames = LazyCell::new(|| self.face_frames());
        let slack = self.outline_slack();
        (faces.iter())
            .map(|face| match face.label {
                Some(label) => self.feature_of_face(label, None),
                None => (self.feature_of_spans(&spans, face, PICK_NEAR_OUTLINE_MM))
                    .or_else(|| self.feature_of_spans(&spans, face, slack))
                    .unwrap_or_else(|| self.feature_of_surface(&frames, face, slack, as_built)),
            })
            .collect()
    }

    /// The body at `point` of the flat or round `face`, told as in [`Part::face_features`]:
    /// `Some(None)` where that is the part itself or several bodies are there, `None` where no
    /// known face is.
    #[must_use]
    pub fn feature_at(&self, face: &FaceSample<'_>, point: [f64; 3]) -> Option<Option<&Self>> {
        let slack = self.outline_slack();
        let spans = self.face_spans();
        let told = |point: [f64; 3], normal: [f64; 3]| {
            let at = FaceSample {
                corners: vec![point],
                point,
                normal,
                label: None,
            };
            (self.feature_of_spans(&spans, &at, PICK_NEAR_OUTLINE_MM))
                .or_else(|| self.feature_of_spans(&spans, &at, slack))
                .or_else(|| self.feature_lying_on(&self.face_frames(), &at, slack))
        };
        if face.is_flat()
            && let Some(told) = told(point, face.normal)
        {
            return Some(told);
        }
        // The point is on a triangle drawn inside the round face, not on the face.
        let round = on_surface(&spans, face)
            .find(|span| matches!(span.kind, FaceKind::Cylindrical { .. }))?;
        let at = round.coordinates(point);
        told(round.point(at), round.normal_at(at))
    }

    /// The body all of `frames` that the whole of `face` lies on are of; `None` when it lies on
    /// none of them.
    fn feature_lying_on(
        &self,
        frames: &[FaceFrame],
        face: &FaceSample<'_>,
        slack: f64,
    ) -> Option<Option<&Self>> {
        [PICK_NEAR_OUTLINE_MM, slack].into_iter().find_map(|slack| {
            lying_on(frames, face, slack).next()?;
            let owners = lying_on(frames, face, slack);
            Some(alike(
                owners.map(|frame| self.feature_of_face(&frame.name, None)),
            ))
        })
    }

    /// What [`Part::feature_of_surface`] gives, when the untrimmed `spans` of the faces tell it:
    /// all of them that reach `face` are of one body, or of the part itself.
    fn feature_of_spans(
        &self,
        spans: &[FaceFrame],
        face: &FaceSample<'_>,
        slack: f64,
    ) -> Option<Option<&Self>> {
        lying_on(spans, face, slack).next()?;
        let mut owners = on_surface(spans, face)
            .filter(|span| (face.corners.iter()).any(|corner| span.contains(*corner, slack)))
            .map(|span| self.feature_of_face(&span.name, None));
        let first = owners.next()?;
        let same = |other: Option<&Self>| match (first, other) {
            (Some(first), Some(other)) => std::ptr::eq(first, other),
            (first, other) => first.is_none() && other.is_none(),
        };
        owners.all(same).then_some(first)
    }

    /// The body behind a face the kernel gave no name, told by the surfaces of the part it
    /// lies on.
    fn feature_of_surface(
        &self,
        frames: &[FaceFrame],
        face: &FaceSample<'_>,
        slack: f64,
        as_built: bool,
    ) -> Option<&Self> {
        let owner = |frame: &FaceFrame| self.feature_of_face(&frame.name, None);
        if let Some(told) = self.feature_lying_on(frames, face, slack) {
            return told;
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

    /// The bodies with a surface [`Part::face_frames`] does not tell, each as the body it is
    /// told as; `owner` is that of this one.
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
            tool.owners_of_unknown_surfaces(tool.told_within(owner), found);
        }
    }

    /// Whether `describe()` says anything of it.
    #[must_use]
    pub fn is_described(&self) -> bool {
        self.title().is_some() || self.note().is_some()
    }

    /// What this body is of the part it was told of by [`Part::with_features_told`].
    #[must_use]
    pub fn feature_kind(&self) -> Option<FeatureKind> {
        let name = self.attributes.get(CARD_KIND)?;
        (FeatureKind::ALL.into_iter()).find(|kind| kind.name() == name)
    }

    /// Whether this body, told of by [`Part::with_features_told`], is the part itself: the
    /// program said so with `describe(..., whole=True)`, and nothing else of it.
    #[must_use]
    pub fn is_part_itself(&self) -> bool {
        self.attributes.contains_key(CARD_WHOLE) && !self.is_described()
    }

    /// The body the faces of this one are told as, where those of the body it is in are told
    /// as `owner`: an undescribed piece of a slot or a lever is that slot or lever.
    fn told_within<'a>(&'a self, owner: Option<&'a Self>) -> Option<&'a Self> {
        let machined = self.feature_kind().is_some_and(FeatureKind::is_machined)
            && !self.is_part_itself()
            && !owner.is_some_and(Self::is_part_itself);
        if machined || self.is_described() {
            Some(self)
        } else {
            owner.or(Some(self))
        }
    }

    /// This part with each hole, pocket and cut as a body subtracted from it, called and
    /// described like the operation, those of a body joined to it too; every body knows its
    /// [`FeatureKind`].
    #[must_use]
    pub fn with_features_told(&self) -> Self {
        self.with_machining_told(true)
    }

    /// With `whole` false only the booleans of this body are told: of a tool that is subtracted
    /// or intersected the solid takes the shape and the booleans, not the holes and cuts.
    fn with_machining_told(&self, whole: bool) -> Self {
        let mut part = self.clone();
        for (index, operation) in part.operations.iter_mut().enumerate() {
            let Some(kind) = FeatureKind::of(operation) else {
                continue;
            };
            let kind_card = (CARD_KIND.to_owned(), kind.name().to_owned());
            if let ProgramOperation::Boolean(boolean) = operation {
                let joined = boolean.kind == ProgramBooleanKind::Union;
                boolean.tool = boolean.tool.with_machining_told(joined);
                boolean.tool.attributes.extend([kind_card]);
                (boolean.tool.attributes).extend(self.told_of(&boolean.name));
                continue;
            }
            if !whole {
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
            tool.attributes.extend([kind_card]);
            tool.attributes.extend(self.told_of(operation.name()));
            *operation = ProgramOperation::Boolean(Box::new(ProgramBoolean {
                name,
                kind: ProgramBooleanKind::Subtract,
                tool,
            }));
        }
        part
    }

    /// The title and the note of the operation called `id`, and whether it is the part itself.
    fn cards_of(&self, id: &str) -> [(&'static str, Option<&String>); 3] {
        [CARD_TITLE, CARD_NOTE, CARD_WHOLE]
            .map(|key| (key, self.attributes.get(&operation_card(key, id))))
    }

    /// What [`Part::cards_of`] has of the operation called `id`, as attributes of its body.
    fn told_of(&self, id: &str) -> impl Iterator<Item = (String, String)> {
        (self.cards_of(id).into_iter())
            .filter_map(|(key, text)| Some((key.to_owned(), text?.clone())))
    }

    /// Whether `describe()` says the same of the holes, pockets and cuts of both parts.
    #[must_use]
    pub fn machining_described_like(&self, other: &Self) -> bool {
        self.operations.len() == other.operations.len()
            && (self.operations.iter().zip(&other.operations))
                .all(|(own, others)| self.cards_of(own.name()) == other.cards_of(others.name()))
    }

    /// This part with no more than its features are told by, to be kept beside a model.
    #[must_use]
    pub fn for_features(&self) -> Self {
        let mut part = self.clone();
        part.keep_for_features();
        part
    }

    fn keep_for_features(&mut self) {
        self.features.clear();
        self.tags.clear();
        self.material = None;
        self.color = None;
        (self.attributes).retain(|name, _| name.starts_with(CARD_NAMESPACE));
        for boolean in self.booleans_mut() {
            boolean.tool.keep_for_features();
        }
    }

    /// Whether [`Part::face_features`] has any body, hole, pocket or cut to tell.
    #[must_use]
    pub fn has_features(&self) -> bool {
        (self.operations.iter()).any(|operation| FeatureKind::of(operation).is_some())
    }

    /// The body the face called `name` comes from; `name` is the program's or the exact
    /// kernel's, which joins the names of faces that became one with `+`. A rounded or
    /// bevelled edge is of the one body beside it, as the sharp one was; `own` is the body the
    /// faces of this one are told as, `None` in the part clicked.
    fn feature_of_face<'a>(&'a self, name: &str, own: Option<&'a Self>) -> Option<&'a Self> {
        // The `+` of the program's own `x+` ends a name and joins nothing.
        let joined = (self.joined_faces(name).into_iter()).filter(|face| !face.is_empty());
        let mut before = None::<&ProgramOperation>;
        alike(joined.map(|face| {
            let face = split_suffix(face).map_or(face, |(face, _)| face);
            if let Some((_, sides)) = finish_faces(face) {
                return the_one(
                    split_outside(sides, ',')
                        .into_iter()
                        .map(|side| self.feature_of_face(side.trim(), own).or(own)),
                );
            }
            let made = self.operation_behind(face);
            // Faces that became one before their body was used: the body's name is only before
            // the first of them, as in `slot.x+union end.x+`.
            if let (None, Some(ProgramOperation::Boolean(boolean))) = (made, before)
                && boolean.tool.operation_behind(face).is_some()
            {
                let told = boolean.tool.told_within(own);
                return boolean.tool.feature_of_face(face, told).or(told);
            }
            before = made.map(|(operation, _)| operation);
            self.feature_of_operation(made?, own)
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

    /// The operation and the face of `<operation>.<face>`. A name two operations could have
    /// begun is not guessed at.
    fn operation_behind<'a, 'n>(
        &'a self,
        name: &'n str,
    ) -> Option<(&'a ProgramOperation, &'n str)> {
        let mut made = self.operations.iter().filter_map(|operation| {
            let face = (name.strip_prefix(operation.name()))
                .and_then(|face| face.strip_prefix('.'))
                .or_else(|| machined_face(name, operation.name()))?;
            Some((operation, face))
        });
        let first = made.next()?;
        made.next().is_none().then_some(first)
    }

    fn feature_of_operation<'a>(
        &'a self,
        (operation, face): (&'a ProgramOperation, &str),
        own: Option<&'a Self>,
    ) -> Option<&'a Self> {
        match operation {
            ProgramOperation::Boolean(boolean) => {
                let tool = &boolean.tool;
                let told = tool.told_within(own);
                tool.feature_of_face(face, told).or(told)
            }
            ProgramOperation::Shell(_) => self.feature_of_face(face, own),
            _ => None,
        }
    }
}
