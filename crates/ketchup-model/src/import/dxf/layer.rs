//! The layer an entity is on, by the name Kečup gives it.

use super::{
    DiagnosticCounts, DxfImportError, DxfPair, ImportDiagnosticSeverity, MAX_DXF_NAME_CHARS, text,
};
use std::borrow::Cow;
use std::collections::BTreeSet;

/// The layer `raw`, a name as the drawing writes it, is named in Kečup: each `\U+XXXX`
/// read as its character, as a text's is (review 2026-10-24 UL-23), and each control
/// character, which no name holds but a Windows code page reads a byte it leaves
/// undefined as (0x9D in Windows-1252), as U+FFFD and its code in two hex digits: the
/// name shows where it could not be read, two names that differ only there stay two
/// layers, and no control character reaches a saved file.
pub(super) fn layer_name(raw: &str) -> Cow<'_, str> {
    shown(text::unicode_escapes(raw))
}

/// `name`, read, with each control character shown as [`layer_name`] shows it.
fn shown(name: Cow<'_, str>) -> Cow<'_, str> {
    if !name.chars().any(char::is_control) {
        return name;
    }
    let mut shown = String::with_capacity(name.len() + 8);
    for character in name.chars() {
        if character.is_control() {
            // Every control character is below U+00A0, so two digits name it.
            let code = u32::from(character);
            shown.push(char::REPLACEMENT_CHARACTER);
            for digit in [code >> 4 & 0xF, code & 0xF] {
                shown.extend(char::from_digit(digit, 16).map(|digit| digit.to_ascii_uppercase()));
            }
        } else {
            shown.push(character);
        }
    }
    Cow::Owned(shown)
}

pub(super) fn parse_layer(record: &[DxfPair<'_>]) -> Result<String, DxfImportError> {
    Ok(parse_optional_layer(record)?.unwrap_or_else(|| "0".to_owned()))
}

pub(super) fn parse_optional_layer(
    record: &[DxfPair<'_>],
) -> Result<Option<String>, DxfImportError> {
    let mut values = record.iter().filter(|pair| pair.code == 8);
    let layer = values.next().map(|pair| text::unicode_escapes(pair.value));
    if values.next().is_some() {
        return Err(DxfImportError::MalformedPairs);
    }
    layer
        .map(|layer| {
            // The drawing's limit counts a character as one, before it is shown in three.
            if layer.is_empty()
                || layer.chars().count() > MAX_DXF_NAME_CHARS
                || layer.contains(['/', '\\'])
            {
                return Err(DxfImportError::MalformedPairs);
            }
            Ok(shown(layer).into_owned())
        })
        .transpose()
}

pub(super) fn ensure_matching_optional_layer(
    record: &[DxfPair<'_>],
    expected: &str,
) -> Result<(), DxfImportError> {
    if parse_optional_layer(record)?.is_some_and(|layer| layer != expected) {
        Err(DxfImportError::AmbiguousGeometry)
    } else {
        Ok(())
    }
}

/// Names each of the drawing's `layers` in the report, and warns of each whose name holds
/// a character that could not be read ([`layer_name`]).
pub(super) fn report_layers(
    diagnostics: &mut DiagnosticCounts,
    layers: &BTreeSet<String>,
) -> Result<(), DxfImportError> {
    for layer in layers {
        diagnostics.add(
            ImportDiagnosticSeverity::Info,
            "dxf.layer",
            Some(layer.clone()),
            1,
        )?;
        if layer.contains(char::REPLACEMENT_CHARACTER) {
            diagnostics.add(
                ImportDiagnosticSeverity::Warning,
                "dxf.layer-name-unreadable",
                Some(layer.clone()),
                1,
            )?;
        }
    }
    Ok(())
}
