//! The barcode label of a HOMAG program: its production code as Code 128,
//! for a part laid underside up which face goes up, and what X and Y are
//! measured from (capability review 1592: the program itself holds no free
//! text).

use super::*;

/// What the barcode label of a program whose part is laid the other face up says.
pub(super) use ketchup_model::turn_over::UNDERSIDE_UP_NOTE as WOODWOP_UNDERSIDE_UP_NOTE;

/// The production code naming the HOMAG program of the piece at
/// `instance_path` with its barcode label, or a refusal naming its part
/// (review 2026-11-02 MF-120; the label's too, review 2026-11-06 P3).
pub(super) fn homag_program_label(
    snapshot: &Snapshot,
    instance_path: &InstancePath,
    notes: &[String],
) -> Result<(String, Vec<u8>), GeneralFabricationError> {
    let code = snapshot.production_code(instance_path);
    if let Some(label) =
        code.and_then(|code| Some((code.to_owned(), homag_code128_svg(code, notes)?)))
    {
        return Ok(label);
    }
    let resolved = snapshot
        .resolve_instance_path(instance_path)
        .map_err(GeneralFabricationError::UnresolvedInstance)?;
    let part = snapshot
        .definition(resolved.definition_id)
        .map_or("", |definition| definition.name());
    Err(GeneralFabricationError::HomagProgramCodeUnusable {
        part: part.to_owned(),
        code: code.map(str::to_owned),
    })
}

/// The Code 128 label of the program `program_name`, with a line under its
/// code for each of `notes`: how to lay the part, which its program does not
/// say.
pub(super) fn homag_code128_svg(program_name: &str, notes: &[String]) -> Option<Vec<u8>> {
    if !is_homag_program_code(program_name) {
        return None;
    }
    const PATTERNS: [&str; 107] = [
        "212222", "222122", "222221", "121223", "121322", "131222", "122213", "122312", "132212",
        "221213", "221312", "231212", "112232", "122132", "122231", "113222", "123122", "123221",
        "223211", "221132", "221231", "213212", "223112", "312131", "311222", "321122", "321221",
        "312212", "322112", "322211", "212123", "212321", "232121", "111323", "131123", "131321",
        "112313", "132113", "132311", "211313", "231113", "231311", "112133", "112331", "132131",
        "113123", "113321", "133121", "313121", "211331", "231131", "213113", "213311", "213131",
        "311123", "311321", "331121", "312113", "312311", "332111", "314111", "221411", "431111",
        "111224", "111422", "121124", "121421", "141122", "141221", "112214", "112412", "122114",
        "122411", "142112", "142211", "241211", "221114", "413111", "241112", "134111", "111242",
        "121142", "121241", "114212", "124112", "124211", "411212", "421112", "421211", "212141",
        "214121", "412121", "111143", "111341", "131141", "114113", "114311", "411113", "411311",
        "113141", "114131", "311141", "411131", "211412", "211214", "211232", "2331112",
    ];
    let values = program_name
        .bytes()
        .map(|byte| usize::from(byte - 32))
        .collect::<Vec<_>>();
    let checksum = (104
        + values
            .iter()
            .enumerate()
            .map(|(index, value)| (index + 1) * value)
            .sum::<usize>())
        % 103;
    let symbols = std::iter::once(104)
        .chain(values)
        .chain([checksum, 106])
        .collect::<Vec<_>>();
    let module_count = 20
        + symbols
            .iter()
            .map(|symbol| {
                PATTERNS[*symbol]
                    .bytes()
                    .map(|digit| usize::from(digit - b'0'))
                    .sum::<usize>()
            })
            .sum::<usize>();
    let height = 80 + 10 * notes.len();
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" data-schema=\"{HOMAG_CODE128_LABEL_V1}\" viewBox=\"0 0 {module_count} {height}\" role=\"img\" aria-label=\"HOMAG program {program_name}\"><rect width=\"100%\" height=\"100%\" fill=\"white\"/>"
    );
    let mut x = 10usize;
    for symbol in symbols {
        let mut bar = true;
        for width in PATTERNS[symbol]
            .bytes()
            .map(|digit| usize::from(digit - b'0'))
        {
            if bar {
                svg.push_str(&format!(
                    "<rect x=\"{x}\" y=\"4\" width=\"{width}\" height=\"56\" fill=\"black\"/>"
                ));
            }
            x += width;
            bar = !bar;
        }
    }
    svg.push_str(&format!(
        "<text x=\"{}\" y=\"74\" text-anchor=\"middle\" font-family=\"monospace\" font-size=\"9\">{program_name}</text>",
        module_count / 2
    ));
    for (index, note) in notes.iter().enumerate() {
        // A monospace character at size 6 is 3.6 wide; a longer note is
        // narrowed to the width of the bars, a shorter one keeps its size.
        let narrowed = if note.len() * 36 > (module_count - 20) * 10 {
            format!(
                " textLength=\"{}\" lengthAdjust=\"spacingAndGlyphs\"",
                module_count - 20
            )
        } else {
            String::new()
        };
        svg.push_str(&format!(
            "<text x=\"{}\" y=\"{}\" text-anchor=\"middle\" font-family=\"monospace\" font-size=\"6\"{narrowed}>{note}</text>",
            module_count / 2,
            86 + 10 * index,
        ));
    }
    svg.push_str("</svg>\n");
    Some(svg.into_bytes())
}
