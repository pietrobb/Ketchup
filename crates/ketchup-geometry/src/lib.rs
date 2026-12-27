//! Geometry vocabulary of a Ketchup model: typed IDs, dimensions, face references, derived
//! rule-output identities, sketches and prismatic checks. It depends on nothing but the
//! tolerance crate, so a change here never waits for the document model to build.
#![forbid(unsafe_code)]
// An error is carried, never dropped (review 2026-11-02 TST-121).
#![deny(clippy::let_underscore_must_use)]

pub mod contact_patch;
pub mod derived;
pub mod dimension;
pub mod helix;
pub mod id;
pub mod linalg;
pub mod mass;
pub mod mitre;
pub mod prismatic;
pub mod reference;
pub mod self_overlap;
pub mod sketch;
pub mod slot;
pub mod tapping;
pub mod thread_profile;
pub use ketchup_tolerance as tolerance;
