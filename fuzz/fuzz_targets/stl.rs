//! A binary or ASCII STL mesh of any bytes is read or refused, within the
//! fuzzer's time and memory limits, and a cancelled read of the same bytes stops
//! without a panic (review 2026-12-02 R1202ac-STL-1300).
#![no_main]

use std::sync::atomic::AtomicBool;

use ketchup_model::import::{ImportLengthUnit, ImportUnitAuthority, ImportUnitDecision};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    let units = ImportUnitDecision::new(
        ImportLengthUnit::Millimetre,
        ImportUnitAuthority::UserDeclared,
    );
    let _ = ketchup_model::import::parse_stl(bytes, units);
    let _ = ketchup_model::import::parse_stl_until(bytes, units, &AtomicBool::new(true));
});
