//! Permit WP-1.10: a sheet with every kind of mark the drawing set draws is a PDF/A-2b
//! file as veraPDF, the reference validator, reads it. veraPDF is a Java program the
//! crate does not ship, so the test runs only when asked for (`--ignored`), as the
//! Linux CI step that installs veraPDF does, and then needs `KETCHUP_VERAPDF`
//! (`ketchup_test_env::VERAPDF`), the path of its command line launcher; without it
//! the test fails rather than passing unchecked. A second test signs the file the way
//! a KEP is added and checks that both the signature and the conformance hold.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use ketchup_model::sheet_pdf::{Anchor, Mark, Page, PdfInfo, SheetImage, Stroke, pages_pdf};

/// An A3 sheet with what a permit set puts on paper: solid and dashed lines in
/// colour, an even-odd fill with a hole and an outline, plain, bold and turned text
/// with Slovak diacritics, and a clipped raster image.
fn every_mark() -> Page {
    let mut page = Page {
        size_mm: [420.0, 297.0],
        marks: Vec::new(),
    };
    page.rect([10.0, 10.0], [410.0, 287.0], Stroke::solid(0.7));
    page.line(
        vec![[20.0, 40.0], [200.0, 40.0], [200.0, 120.0]],
        Stroke {
            width_mm: 0.25,
            color: [200, 30, 30],
            dash_mm: vec![6.0, 1.5, 0.5, 1.5],
        },
    );
    page.marks.push(Mark::Fill {
        loops: vec![
            vec![[220.0, 40.0], [300.0, 40.0], [300.0, 120.0], [220.0, 120.0]],
            vec![[240.0, 60.0], [280.0, 60.0], [280.0, 100.0], [240.0, 100.0]],
        ],
        color: [180, 180, 180],
        outline: Some(Stroke::solid(0.5)),
    });
    page.text(
        [20.0, 20.0],
        "Pôdorys 1. NP – ľúbezná šťava",
        3.5,
        Anchor::Start,
    );
    page.marks.push(Mark::Text {
        at: [210.0, 150.0],
        text: "Rez A–A".to_owned(),
        height_mm: 5.0,
        anchor: Anchor::Middle,
        angle_deg: 90.0,
        bold: true,
    });
    let (width_px, height_px) = (8, 4);
    let rgb = (0..width_px * height_px)
        .flat_map(|pixel| [(pixel * 8) as u8, 120, 255 - (pixel * 8) as u8])
        .collect();
    page.marks.push(Mark::Image {
        image: Arc::new(SheetImage {
            width_px,
            height_px,
            rgb,
            jpeg: None,
        }),
        corners: [[320.0, 200.0], [400.0, 200.0], [320.0, 240.0]],
        clip: Some([[330.0, 205.0], [390.0, 235.0]]),
    });
    page
}

/// Two sheets with every mark, written as one PDF under a directory of this test.
fn written_set(test: &str) -> PathBuf {
    let pdf = pages_pdf(
        &[&every_mark(), &every_mark()],
        &PdfInfo {
            title: "Rodinný dom – Pôdorys".to_owned(),
            author: "Ing. arch. Ján Šťastný".to_owned(),
            subject: "Stavebné povolenie".to_owned(),
        },
    );
    let dir = std::env::temp_dir().join(format!("ketchup-pdfa-{}-{test}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("every_mark.pdf");
    std::fs::write(&path, &pdf).unwrap();
    path
}

/// Asserts veraPDF reads the file at `path` as PDF/A-2b.
fn assert_verapdf_passes(path: &Path) {
    let verapdf = ketchup_test_env::verapdf()
        .expect("KETCHUP_VERAPDF names the veraPDF launcher (verapdf or verapdf.bat)");
    let mut command = if cfg!(windows) {
        let mut command = Command::new("cmd");
        command.arg("/C").arg(&verapdf);
        command
    } else {
        Command::new(&verapdf)
    };
    let output = command
        .args(["--flavour", "2b", "--format", "text"])
        .arg(path)
        .output()
        .expect("veraPDF runs");
    let report = String::from_utf8_lossy(&output.stdout);
    assert!(
        report.lines().any(|line| line.starts_with("PASS ")),
        "veraPDF does not pass {}:\n{report}\n{}",
        path.display(),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
#[ignore = "needs veraPDF: set KETCHUP_VERAPDF to its launcher and run with --ignored"]
fn a_sheet_with_every_kind_of_mark_passes_verapdf_as_pdf_a_2b() {
    assert_verapdf_passes(&written_set("unsigned"));
}

/// A KEP is added to the set as an incremental update. Signed so by
/// `scripts/pdf_signature_check.py` (pyHanko, with KETCHUP_PYTHON), the signature
/// covers the whole file with nothing changed, and the signed file is still PDF/A-2b.
#[test]
#[ignore = "needs veraPDF and pyHanko: set KETCHUP_VERAPDF and KETCHUP_PYTHON and run with --ignored"]
fn a_signed_sheet_keeps_its_signature_whole_and_still_passes_verapdf() {
    let unsigned = written_set("signed");
    let signed = unsigned.with_file_name("every_mark_signed.pdf");
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/pdf_signature_check.py");
    let output = Command::new(ketchup_test_env::python())
        .arg(&script)
        .arg(&unsigned)
        .arg(&signed)
        .output()
        .expect("Python runs the signing check");
    assert!(
        output.status.success(),
        "the signature of {} does not hold:\n{}\n{}",
        signed.display(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_verapdf_passes(&signed);
}

/// Runs `scripts/pdf_signature_check.py` with `args` and returns whether it accepted
/// the files, with what it printed.
fn signature_check(args: &[&Path]) -> (bool, String) {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/pdf_signature_check.py");
    let output = Command::new(ketchup_test_env::python())
        .arg(&script)
        .args(args)
        .output()
        .expect("Python runs the signing check");
    let printed = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    (output.status.success(), printed)
}

/// A set signed with a real KEP card is signed outside Kečup, by the signer's own
/// program. `pdf_signature_check.py --verify <exported> <signed>` checks such a file:
/// the signing appended to the exported set without rewriting a byte of it, and the
/// signature is whole and covers the file. A file changed after signing, one with
/// something appended after the signature, or one signed from another export fails.
#[test]
#[ignore = "needs pyHanko: set KETCHUP_PYTHON and run with --ignored"]
fn a_set_signed_outside_kecup_is_checked_against_the_exported_set() {
    let exported = written_set("verify");
    let dir = exported.parent().unwrap().to_path_buf();
    let signed = dir.join("signed.pdf");
    let (signed_ok, printed) = signature_check(&[&exported, &signed]);
    assert!(signed_ok, "signing failed:\n{printed}");
    let verify = Path::new("--verify");

    let (accepted, printed) = signature_check(&[verify, &exported, &signed]);
    assert!(accepted, "an untouched signed set is rejected:\n{printed}");
    assert!(printed.contains("export unchanged"), "{printed}");

    let bytes = std::fs::read(&signed).unwrap();
    let changed = dir.join("changed.pdf");
    let mut changed_bytes = bytes.clone();
    let middle = std::fs::metadata(&exported).unwrap().len() as usize / 2;
    changed_bytes[middle] ^= 0x01;
    std::fs::write(&changed, &changed_bytes).unwrap();
    let appended = dir.join("appended.pdf");
    let mut appended_bytes = bytes;
    appended_bytes.extend_from_slice(b"\n% added after signing\n");
    std::fs::write(&appended, &appended_bytes).unwrap();
    let other_export = dir.join("other.pdf");
    let mut other_bytes = std::fs::read(&exported).unwrap();
    other_bytes[middle] ^= 0x01;
    std::fs::write(&other_export, &other_bytes).unwrap();

    for (case, args) in [
        (
            "changed after signing",
            [verify, exported.as_path(), changed.as_path()],
        ),
        (
            "appended after signing",
            [verify, exported.as_path(), appended.as_path()],
        ),
        (
            "signed from another export",
            [verify, other_export.as_path(), signed.as_path()],
        ),
    ] {
        let (accepted, printed) = signature_check(&args);
        assert!(!accepted, "a set {case} is accepted:\n{printed}");
    }
}

/// A KEP signer making the long-term form (PAdES-B-LTA) appends validation data
/// and a document timestamp after the signature, so the signature no longer covers
/// the whole file. `--verify` accepts such a set, which is still PDF/A-2b; bytes
/// appended after the timestamp, or a byte of the set changed, still fail.
#[test]
#[ignore = "needs veraPDF and pyHanko: set KETCHUP_VERAPDF and KETCHUP_PYTHON and run with --ignored"]
fn a_set_signed_in_the_long_term_form_is_accepted_and_still_passes_verapdf() {
    let exported = written_set("long-term");
    let dir = exported.parent().unwrap().to_path_buf();
    let signed = dir.join("long_term.pdf");
    let (signed_ok, printed) = signature_check(&[Path::new("--long-term"), &exported, &signed]);
    assert!(signed_ok, "long-term signing failed:\n{printed}");
    let verify = Path::new("--verify");

    let (accepted, printed) = signature_check(&[verify, &exported, &signed]);
    assert!(
        accepted,
        "an untouched long-term signed set is rejected:\n{printed}"
    );
    assert!(printed.contains("modifications=LTA_UPDATES"), "{printed}");
    assert!(
        printed.contains("document timestamp: intact=True valid=True"),
        "{printed}"
    );
    assert_verapdf_passes(&signed);

    let bytes = std::fs::read(&signed).unwrap();
    let appended = dir.join("long_term_appended.pdf");
    let mut appended_bytes = bytes.clone();
    appended_bytes.extend_from_slice(b"\n% added after the timestamp\n");
    std::fs::write(&appended, &appended_bytes).unwrap();
    let changed = dir.join("long_term_changed.pdf");
    let mut changed_bytes = bytes;
    let middle = std::fs::metadata(&exported).unwrap().len() as usize / 2;
    changed_bytes[middle] ^= 0x01;
    std::fs::write(&changed, &changed_bytes).unwrap();
    for (case, path) in [
        ("with bytes appended after the timestamp", &appended),
        ("changed after signing", &changed),
    ] {
        let (accepted, printed) = signature_check(&[verify, &exported, path]);
        assert!(
            !accepted,
            "a long-term signed set {case} is accepted:\n{printed}"
        );
    }
}
