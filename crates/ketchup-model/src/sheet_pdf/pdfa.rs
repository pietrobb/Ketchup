//! What makes a sheet PDF a PDF/A-2b file (ISO 19005-2, level B): the sRGB
//! profile its colours are meant in, the XMP metadata naming the part and
//! level and repeating the document information, and the file identifier.

/// The document information as both the information dictionary and the XMP
/// packet carry it: control characters dropped, as XML cannot hold them, and
/// surrounding blanks trimmed, so the two always agree.
#[must_use]
pub(super) fn metadata_text(value: &str) -> String {
    value
        .chars()
        .filter(|character| !character.is_control())
        .collect::<String>()
        .trim()
        .to_owned()
}

fn xml(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            _ => escaped.push(character),
        }
    }
    escaped
}

/// The XMP packet of the catalog's metadata stream, for the already
/// [`metadata_text`] title, author and subject; an empty one is left out of
/// it as it is of the information dictionary.
#[must_use]
pub(super) fn xmp(title: &str, author: &str, subject: &str) -> String {
    let mut properties = String::from(
        "<pdfaid:part>2</pdfaid:part>\n<pdfaid:conformance>B</pdfaid:conformance>\n<dc:format>application/pdf</dc:format>\n<xmp:CreatorTool>Ketchup</xmp:CreatorTool>\n<pdf:Producer>Ketchup</pdf:Producer>\n",
    );
    let alternative = |name: &str, value: &str| {
        format!(
            "<dc:{name}><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:{name}>\n",
            xml(value)
        )
    };
    if !title.is_empty() {
        properties.push_str(&alternative("title", title));
    }
    if !author.is_empty() {
        properties.push_str(&format!(
            "<dc:creator><rdf:Seq><rdf:li>{}</rdf:li></rdf:Seq></dc:creator>\n",
            xml(author)
        ));
    }
    if !subject.is_empty() {
        properties.push_str(&alternative("description", subject));
    }
    format!(
        "<?xpacket begin=\"\u{FEFF}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n<rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" xmlns:pdf=\"http://ns.adobe.com/pdf/1.3/\" xmlns:pdfaid=\"http://www.aiim.org/pdfa/ns/id/\">\n{properties}</rdf:Description>\n</rdf:RDF>\n</x:xmpmeta>\n<?xpacket end=\"w\"?>"
    )
}

/// The sRGB primaries adapted to D50, the profile connection white, from
/// IEC 61966-2-1, in the s15Fixed16 numbers (1/65536) sRGB ICC profiles
/// carry: red X 0.4361, Y 0.2225, Z 0.0139 and so on.
const SRGB_RED: [i32; 3] = [0x6FA2, 0x38F5, 0x0390];
const SRGB_GREEN: [i32; 3] = [0x6299, 0xB785, 0x18DA];
const SRGB_BLUE: [i32; 3] = [0x24A0, 0x0F84, 0xB6CF];
/// D50, X 0.9642, Y 1, Z 0.8249.
const D50: [i32; 3] = [0xF6D6, 0x1_0000, 0xD32D];
/// Points sampling the sRGB tone curve; 1024 is what common sRGB profiles use.
const CURVE_POINTS: u16 = 1024;

/// A length in the profile as its 32-bit number; the profile is a few
/// kilobytes, far below the 4 GB that would not fit.
fn word(length: usize) -> u32 {
    u32::try_from(length).unwrap_or(u32::MAX)
}

fn xyz_tag(xyz: [i32; 3]) -> Vec<u8> {
    let mut tag = b"XYZ \0\0\0\0".to_vec();
    for value in xyz {
        tag.extend_from_slice(&value.to_be_bytes());
    }
    tag
}

fn ascii_text_tag(text: &str) -> Vec<u8> {
    let mut tag = b"text\0\0\0\0".to_vec();
    tag.extend_from_slice(text.as_bytes());
    tag.push(0);
    tag
}

/// An ICC v2 textDescriptionType: the ASCII text, no Unicode or Macintosh
/// script text.
fn description_tag(text: &str) -> Vec<u8> {
    let mut tag = b"desc\0\0\0\0".to_vec();
    let count = word(text.len() + 1);
    tag.extend_from_slice(&count.to_be_bytes());
    tag.extend_from_slice(text.as_bytes());
    tag.push(0);
    tag.extend_from_slice(&[0; 8]);
    tag.extend_from_slice(&[0; 3]);
    tag.extend_from_slice(&[0; 67]);
    tag
}

/// The sRGB tone curve, encoded value to linear light, sampled evenly.
fn srgb_curve_tag() -> Vec<u8> {
    let mut tag = b"curv\0\0\0\0".to_vec();
    tag.extend_from_slice(&u32::from(CURVE_POINTS).to_be_bytes());
    // The curve rises, so each sample is found walking on from the last: the
    // nearest whole 1/65535 to the linear value.
    let mut sample = 0_u16;
    for index in 0..CURVE_POINTS {
        let encoded = f64::from(index) / f64::from(CURVE_POINTS - 1);
        let linear = if encoded <= 0.040_45 {
            encoded / 12.92
        } else {
            ((encoded + 0.055) / 1.055).powf(2.4)
        };
        let target = linear * f64::from(u16::MAX);
        while sample < u16::MAX && f64::from(sample) + 0.5 < target {
            sample += 1;
        }
        tag.extend_from_slice(&sample.to_be_bytes());
    }
    tag
}

/// An ICC version 2.1 display profile of sRGB, made here rather than shipped
/// as a file: the matrix of its D50-adapted primaries and the sRGB tone
/// curve, shared by the three channels.
#[must_use]
pub(super) fn srgb_profile() -> Vec<u8> {
    let curve = srgb_curve_tag();
    let tags: [(&[u8; 4], Vec<u8>); 9] = [
        (b"desc", description_tag("sRGB IEC61966-2.1")),
        (b"cprt", ascii_text_tag("No copyright, use freely")),
        (b"wtpt", xyz_tag(D50)),
        (b"rXYZ", xyz_tag(SRGB_RED)),
        (b"gXYZ", xyz_tag(SRGB_GREEN)),
        (b"bXYZ", xyz_tag(SRGB_BLUE)),
        (b"rTRC", curve.clone()),
        (b"gTRC", curve.clone()),
        (b"bTRC", curve),
    ];
    let table_end = 128 + 4 + 12 * tags.len();
    let mut table = word(tags.len()).to_be_bytes().to_vec();
    let mut data: Vec<u8> = Vec::new();
    // The three curves point at one copy of their data.
    let mut curve_at: Option<(u32, u32)> = None;
    for (signature, tag) in &tags {
        let size = word(tag.len());
        let shared = signature.ends_with(b"TRC") && curve_at.is_some();
        let offset = match curve_at.filter(|_| shared) {
            Some((offset, _)) => offset,
            None => {
                while !data.len().is_multiple_of(4) {
                    data.push(0);
                }
                let offset = word(table_end + data.len());
                data.extend_from_slice(tag);
                if signature.ends_with(b"TRC") {
                    curve_at = Some((offset, size));
                }
                offset
            }
        };
        table.extend_from_slice(*signature);
        table.extend_from_slice(&offset.to_be_bytes());
        table.extend_from_slice(&size.to_be_bytes());
    }
    while !data.len().is_multiple_of(4) {
        data.push(0);
    }
    let size = word(table_end + data.len());
    let mut profile = size.to_be_bytes().to_vec();
    profile.extend_from_slice(&[0; 4]);
    profile.extend_from_slice(&[2, 0x10, 0, 0]);
    profile.extend_from_slice(b"mntrRGB XYZ ");
    // 2026-01-01 00:00:00, fixed so the file is the same at every export.
    for part in [2026_u16, 1, 1, 0, 0, 0] {
        profile.extend_from_slice(&part.to_be_bytes());
    }
    profile.extend_from_slice(b"acsp");
    profile.extend_from_slice(&[0; 24]);
    // Perceptual rendering intent, then the D50 illuminant.
    profile.extend_from_slice(&[0; 4]);
    for value in D50 {
        profile.extend_from_slice(&value.to_be_bytes());
    }
    profile.resize(128, 0);
    profile.extend_from_slice(&table);
    profile.extend_from_slice(&data);
    profile
}

/// A file identifier from the bytes of the file: two 64-bit FNV-1a hashes
/// with different starting points, so the same sheets give the same file.
#[must_use]
pub(super) fn file_id(bytes: &[u8]) -> String {
    let mut id = String::with_capacity(32);
    for basis in [0xcbf2_9ce4_8422_2325_u64, 0x6c62_272e_07bb_0142] {
        let hash = bytes.iter().fold(basis, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
        });
        id.push_str(&format!("{hash:016X}"));
    }
    id
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_srgb_profile_has_a_valid_icc_header_and_its_tags_inside_it() {
        let profile = srgb_profile();
        let word = |at: usize| {
            usize::try_from(u32::from_be_bytes(profile[at..at + 4].try_into().unwrap())).unwrap()
        };
        assert_eq!(word(0), profile.len());
        assert_eq!(&profile[12..24], b"mntrRGB XYZ ");
        assert_eq!(&profile[36..40], b"acsp");
        assert_eq!(profile[8], 2, "an ICC version 2 profile");
        let count = word(128);
        assert_eq!(count, 9);
        let mut signatures = Vec::new();
        for entry in 0..count {
            let at = 132 + 12 * entry;
            let (offset, size) = (word(at + 4), word(at + 8));
            assert!(offset.is_multiple_of(4));
            assert!(offset + size <= profile.len());
            signatures.push(String::from_utf8_lossy(&profile[at..at + 4]).into_owned());
        }
        for required in [
            "desc", "cprt", "wtpt", "rXYZ", "gXYZ", "bXYZ", "rTRC", "gTRC", "bTRC",
        ] {
            assert!(signatures.iter().any(|signature| signature == required));
        }
        // The tone curve runs from black, through mid grey at about 21 % light,
        // to white.
        let curve = srgb_curve_tag();
        let sample =
            |index: usize| u16::from_be_bytes([curve[12 + 2 * index], curve[13 + 2 * index]]);
        assert_eq!(sample(0), 0);
        assert_eq!(sample(1023), u16::MAX);
        assert!((13_900..14_100).contains(&sample(511)), "{}", sample(511));
    }

    #[test]
    fn the_xmp_escapes_the_text_and_leaves_out_what_is_empty() {
        let packet = xmp("Dom & garáž <A>", "", "Stavebné povolenie");
        assert!(packet.contains("Dom &amp; garáž &lt;A&gt;"), "{packet}");
        assert!(!packet.contains("dc:creator"), "{packet}");
        assert!(packet.contains("<pdfaid:part>2</pdfaid:part>"));
        assert_eq!(metadata_text(" Ján\u{7} Novák\n"), "Ján Novák");
    }
}
