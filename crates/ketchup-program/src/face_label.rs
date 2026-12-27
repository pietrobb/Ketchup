//! The program's name of a face and the exact kernel's label of it: `z+` of a box is the
//! kernel's `end`, its `x+` is `segment_2`. One is read from the other in both directions, so a
//! face picked in the window is written into the program by the name the kernel finds it by.
use crate::model::{
    FaceNameError, FinishKind, Part, ProgramOperation, ProgramPartBody, ProgramProfileSegment,
    segment_label,
};

/// `<face>#<n>` taken apart; the `#` of a face inside `fillet(...)` is that face's.
pub(crate) fn split_suffix(name: &str) -> Option<(&str, &str)> {
    let own = name.rfind(')').map_or(0, |at| at + 1);
    let at = own + name[own..].rfind('#')?;
    Some((&name[..at], &name[at + 1..]))
}

/// `fillet(<faces>)` or `chamfer(<faces>)` taken apart.
pub(crate) fn finish_faces(name: &str) -> Option<(FinishKind, &str)> {
    [FinishKind::Fillet, FinishKind::Chamfer]
        .into_iter()
        .find_map(|kind| Some((kind, name.strip_prefix(kind.prefix())?.strip_suffix(')')?)))
}

/// `names` split at every `separator` outside parentheses: one of the faces of `fillet(...)`
/// can be a finish itself.
pub(crate) fn split_outside(names: &str, separator: char) -> Vec<&str> {
    let (mut depth, mut from, mut found) = (0_usize, 0, Vec::new());
    for (at, character) in names.char_indices() {
        match character {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ if character == separator && depth == 0 => {
                found.push(&names[from..at]);
                from = at + character.len_utf8();
            }
            _ => {}
        }
    }
    found.push(&names[from..]);
    found
}

/// The segment the kernel labels `label`.
fn labelled<'a>(segments: &'a [ProgramProfileSegment], label: &str) -> Option<&'a str> {
    (0..segments.len())
        .find(|index| segment_label(segments, *index) == label)
        .map(|index| segments[index].name.as_str())
}

impl Part {
    /// The exact kernel's label of a program face name. Body faces are
    /// `start`, `end` and `segment_<n>` (a box is the rectangle y-, x+, y+, x-
    /// padded from z- to z+); a face an operation left is `<operation>.<face>`
    /// with the tool's own label; a finish face is `fillet(a,b)` or
    /// `chamfer(a,b)`; a face an operation split keeps its `#<n>` suffix.
    ///
    /// # Errors
    /// Names the unknown face and lists the names that exist.
    pub fn exact_face_label(&self, name: &str) -> Result<String, FaceNameError> {
        if let Some((base, suffix)) = split_suffix(name) {
            if suffix.is_empty() || !suffix.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(FaceNameError::SplitSuffix {
                    name: name.to_owned(),
                });
            }
            return Ok(format!("{}#{suffix}", self.exact_face_label(base)?));
        }
        if let Some((kind, rest)) = [FinishKind::Fillet, FinishKind::Chamfer]
            .into_iter()
            .find_map(|kind| name.strip_prefix(kind.prefix()).map(|rest| (kind, rest)))
        {
            let faces = rest
                .strip_suffix(')')
                .ok_or_else(|| FaceNameError::FinishForm {
                    name: name.to_owned(),
                    kind,
                })?;
            let mut labels = split_outside(faces, ',')
                .into_iter()
                .map(|face| self.exact_face_label(face.trim()))
                .collect::<Result<Vec<_>, _>>()?;
            labels.sort();
            return Ok(format!("{}{})", kind.prefix(), labels.join(",")));
        }
        if let Some((operation, face)) = name.split_once('.') {
            return match self.operations.iter().find(|op| op.name() == operation) {
                Some(ProgramOperation::Cut(cut)) => match face {
                    "start" | "end" => Ok(name.to_owned()),
                    _ => cut
                        .segments
                        .iter()
                        .position(|segment| segment.name == face)
                        .map(|index| format!("{operation}.{}", segment_label(&cut.segments, index)))
                        .ok_or_else(|| FaceNameError::UnknownCutFace {
                            name: name.to_owned(),
                            cut: operation.to_owned(),
                            faces: cut
                                .segments
                                .iter()
                                .map(|segment| segment.name.clone())
                                .collect(),
                        }),
                },
                Some(ProgramOperation::Boolean(boolean)) => Ok(format!(
                    "{operation}.{}",
                    boolean.tool.body_face_label(face).map_err(|cause| {
                        FaceNameError::ToolFace {
                            name: name.to_owned(),
                            operation: operation.to_owned(),
                            cause: Box::new(cause),
                        }
                    })?
                )),
                Some(ProgramOperation::Shell(_)) => Ok(format!(
                    "{operation}.{}",
                    self.exact_face_label(face)
                        .map_err(|cause| FaceNameError::InnerWall {
                            name: name.to_owned(),
                            cause: Box::new(cause),
                        })?
                )),
                _ => Err(FaceNameError::NotAFaceOperation {
                    name: name.to_owned(),
                    operation: operation.to_owned(),
                    part: self.name.clone(),
                }),
            };
        }
        self.body_face_label(name)
    }

    fn body_face_label(&self, name: &str) -> Result<String, FaceNameError> {
        let unknown = || {
            let faces = self.body_face_names();
            if faces.is_empty() {
                FaceNameError::Unnamed {
                    part: self.name.clone(),
                }
            } else {
                FaceNameError::Unknown {
                    name: name.to_owned(),
                    part: self.name.clone(),
                    faces,
                }
            }
        };
        match &self.body {
            ProgramPartBody::Extrusion { segments, caps, .. } => {
                if let Some(index) = caps.iter().position(|cap| cap == name) {
                    return Ok(["start", "end"][index].to_owned());
                }
                segments
                    .iter()
                    .position(|segment| segment.name == name)
                    .map(|index| segment_label(segments, index))
                    .ok_or_else(unknown)
            }
            ProgramPartBody::Revolve { segments, .. } => {
                if name == "start" || name == "end" {
                    return Ok(name.to_owned());
                }
                segments
                    .iter()
                    .position(|segment| segment.name == name)
                    .map(|index| segment_label(segments, index))
                    .ok_or_else(unknown)
            }
            ProgramPartBody::Loft { .. } if name == "start" || name == "end" => Ok(name.to_owned()),
            ProgramPartBody::Profile { .. }
            | ProgramPartBody::Sweep { .. }
            | ProgramPartBody::Loft { .. }
            | ProgramPartBody::Imported(_) => Err(unknown()),
        }
    }

    /// The program's name of the face the exact kernel labels `label`: what
    /// [`Self::exact_face_label`] reads as that label. `None` for a face the program cannot
    /// name: one several faces were joined into, or one left by a hole or a pocket.
    #[must_use]
    pub fn face_of_label(&self, label: &str) -> Option<String> {
        let name = self.name_of_label(label)?;
        (self.exact_face_label(&name).as_deref() == Ok(label)).then_some(name)
    }

    fn name_of_label(&self, label: &str) -> Option<String> {
        if let Some((base, suffix)) = split_suffix(label) {
            return Some(format!("{}#{suffix}", self.name_of_label(base)?));
        }
        if let Some((kind, faces)) = finish_faces(label) {
            let names = (split_outside(faces, ',').into_iter())
                .map(|face| self.name_of_label(face))
                .collect::<Option<Vec<_>>>()?;
            return Some(format!("{}{})", kind.prefix(), names.join(",")));
        }
        let Some((operation, face)) = label.split_once('.') else {
            return self.body_face_of_label(label);
        };
        let left = match self.operations.iter().find(|op| op.name() == operation)? {
            ProgramOperation::Cut(_) if matches!(face, "start" | "end") => face.to_owned(),
            ProgramOperation::Cut(cut) => labelled(&cut.segments, face)?.to_owned(),
            ProgramOperation::Boolean(boolean) => boolean.tool.body_face_of_label(face)?,
            ProgramOperation::Shell(_) => self.name_of_label(face)?,
            _ => return None,
        };
        Some(format!("{operation}.{left}"))
    }

    fn body_face_of_label(&self, label: &str) -> Option<String> {
        let end = ["start", "end"].iter().position(|end| *end == label);
        let name = match (&self.body, end) {
            (ProgramPartBody::Extrusion { caps, .. }, Some(end)) => &caps[end],
            (ProgramPartBody::Revolve { .. } | ProgramPartBody::Loft { .. }, Some(_)) => label,
            (
                ProgramPartBody::Extrusion { segments, .. }
                | ProgramPartBody::Revolve { segments, .. },
                None,
            ) => labelled(segments, label)?,
            _ => return None,
        };
        Some(name.to_owned())
    }
}
