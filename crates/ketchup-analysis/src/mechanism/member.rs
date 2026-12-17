//! A member's inner forces from where its ends are and how far their bodies have turned: an
//! Euler–Bernoulli member that rides along with its chord (co-rotated), so a member that only
//! turns carries nothing and the bodies' turns may be large.

use super::{MemberForce, PlanarMember};
use ketchup_geometry::linalg::sub2;
use std::f64::consts::{PI, TAU};

pub(super) struct MemberLoads {
    pub(super) force: MemberForce,
    /// The forces on the bodies at the two ends.
    pub(super) end_forces_n: [[f64; 2]; 2],
}

pub(super) fn drawn_length(member: &PlanarMember) -> f64 {
    let drawn = sub2(member.ends[1].at_mm, member.ends[0].at_mm);
    drawn[0].hypot(drawn[1])
}

/// The stiffness of the member against a sideways move of one end, `12·E·I / L³`.
pub(super) fn bending_stiffness(member: &PlanarMember) -> f64 {
    12.0 * member.youngs_modulus_n_per_mm2 * member.second_moment_mm4 / drawn_length(member).powi(3)
}

/// The member's forces with its ends at `ends` and their bodies turned by `turns` (rad).
pub(super) fn member_loads(
    member: &PlanarMember,
    ends: [[f64; 2]; 2],
    turns: [f64; 2],
) -> MemberLoads {
    let drawn = sub2(member.ends[1].at_mm, member.ends[0].at_mm);
    let drawn_length = drawn[0].hypot(drawn[1]);
    let span = sub2(ends[1], ends[0]);
    let length = span[0].hypot(span[1]).max(f64::MIN_POSITIVE);
    let chord_turn = wrapped(span[1].atan2(span[0]) - drawn[1].atan2(drawn[0]));
    let [first, second] = turns.map(|turn| wrapped(turn - chord_turn));
    let flexural = member.youngs_modulus_n_per_mm2 * member.second_moment_mm4 / drawn_length;
    let first_moment = flexural * (4.0 * first + 2.0 * second);
    let second_moment = flexural * (2.0 * first + 4.0 * second);
    let axial_n =
        member.youngs_modulus_n_per_mm2 * member.area_mm2 * (length - drawn_length) / drawn_length;
    let shear_n = (first_moment + second_moment) / length;
    let along = [span[0] / length, span[1] / length];
    let across = [-along[1], along[0]];
    let on_first = [
        axial_n * along[0] - shear_n * across[0],
        axial_n * along[1] - shear_n * across[1],
    ];
    MemberLoads {
        force: MemberForce {
            axial_n,
            shear_n,
            end_moments_nmm: [-first_moment, -second_moment],
        },
        end_forces_n: [on_first, [-on_first[0], -on_first[1]]],
    }
}

/// The same angle within (−π, π].
fn wrapped(angle: f64) -> f64 {
    PI - (PI - angle).rem_euclid(TAU)
}
