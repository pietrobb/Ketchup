#[cfg(test)]
use super::segment;
use super::{Kind, Loads, Segment, envelope};
use ketchup_tolerance::CURVATURE_FIT_SHARE;

/// Quartic Bézier controls, each a vector over the load components.
pub(super) type Interval = [Vec<f64>; 5];

pub(super) fn curves(
    seg: &Segment,
    arc: f64,
    corners: &[f64],
    mut flexibility: impl FnMut(f64) -> Option<[f64; 2]>,
) -> Vec<Interval> {
    // M is quadratic between load boundaries. Split also at profile corners
    // so that all quadrature nodes lie strictly on one side of each step.
    let mut pending = Vec::new();
    for samples in seg.bending_samples.windows(3).step_by(2) {
        let (p, q) = (samples[0].0, samples[2].0);
        let mut a = p;
        for b in corners
            .iter()
            .copied()
            .filter(|&x| p < x && x < q)
            .chain([q])
        {
            pending.push((a, b, samples, 0));
            a = b;
        }
    }
    if seg.kind == Kind::LeftCantilever {
        for (a, b, ..) in &mut pending {
            std::mem::swap(a, b);
        }
    } else {
        pending.reverse();
    }
    let mut w = vec![0.0; 2 * seg.moments.len()];
    let mut slope = vec![0.0; w.len()];
    let mut curves = Vec::new();
    let mut bounds = Vec::new();
    while let Some((a, b, samples, depth)) = pending.pop() {
        let mid = a.midpoint(b);
        let h = (b - a) * arc;
        let Some((controls, split)) = curvature(samples, a, b, &mut flexibility) else {
            return Vec::new();
        };
        if split && depth < 14 && mid != a && mid != b {
            pending.push((mid, b, samples, depth + 1));
            pending.push((a, mid, samples, depth + 1));
            continue;
        }
        // Integrate the quadratic curvature twice. Each second difference
        // of a quartic Bézier curve is h²/12 times one curvature control.
        let mut interval: Interval = std::array::from_fn(|_| Vec::with_capacity(w.len()));
        for (i, k) in controls.into_iter().enumerate() {
            let mut delta = slope[i] * h / 4.0;
            interval[0].push(w[i]);
            w[i] += delta;
            interval[1].push(w[i]);
            for (values, curvature) in interval[2..].iter_mut().zip(k) {
                delta += curvature * h * h / 12.0;
                w[i] += delta;
                values.push(w[i]);
            }
            slope[i] = 4.0 * delta / h;
        }
        bounds.push((a, b));
        curves.push(interval);
    }
    if seg.kind == Kind::Span {
        // Subtract the chord to impose zero displacement at both supports.
        for (interval, (a, b)) in curves.iter_mut().zip(bounds) {
            for (values, j) in interval.iter_mut().zip([0.0, 1.0, 2.0, 3.0, 4.0]) {
                let t = (a - seg.p + (b - a) * j / 4.0) / (seg.q - seg.p);
                for (v, end) in values.iter_mut().zip(&w) {
                    *v -= t * end;
                }
            }
        }
    }
    curves
}

/// Fit w'' = -M/I at three Gauss points on [-1,1]. Its integral and first
/// moment are then three-point Gauss quadratures, exact for constant EI.
/// Two extra interior samples test the fit on a taper, not the verdict.
fn curvature(
    samples: &[(f64, Vec<f64>)],
    a: f64,
    b: f64,
    flexibility: &mut impl FnMut(f64) -> Option<[f64; 2]>,
) -> Option<(Vec<[f64; 3]>, bool)> {
    let r = 0.6_f64.sqrt();
    let probe = 0.95;
    let xs = [-r, 0.0, r, -probe, probe].map(|z| a.midpoint(b) + z * (b - a) / 2.0);
    let [Some(l), Some(m), Some(h), Some(u), Some(v)] = xs.map(flexibility) else {
        return None;
    };
    let (p, q) = (samples[0].0, samples[2].0);
    let n = samples[0].1.len();
    let mut controls = vec![[0.0; 3]; 2 * n];
    let mut split = false;
    for i in 0..n {
        let (left, mid, right) = (samples[0].1[i], samples[1].1[i], samples[2].1[i]);
        let moments = xs.map(|x| {
            let t = (x - p) / (q - p);
            left + t * (right - left + 4.0 * (t - 1.0) * (left.midpoint(right) - mid))
        });
        let mut scale = 0.0_f64;
        let mut error = 0.0_f64;
        for d in 0..2 {
            let [lo, centre, hi, before, after] =
                std::array::from_fn(|j| -moments[j] * [l, m, h, u, v][j][d]);
            let odd = (hi - lo) / (2.0 * r);
            let even = (lo.midpoint(hi) - centre) / 0.6;
            controls[d * n + i] = [centre - odd + even, centre - even, centre + odd + even];
            scale = scale.max(lo.abs()).max(centre.abs()).max(hi.abs());
            let mean = centre + probe * probe * even;
            error = error.max((before - mean + probe * odd).abs());
            error = error.max((after - mean - probe * odd).abs());
        }
        split |= error > CURVATURE_FIT_SHARE * scale && [l, h, u, v].iter().any(|f| *f != m);
    }
    Some((controls, split))
}

/// The envelope is the maximum of absolute linear effects, hence convex.
/// Its largest control value bounds the entire interval, even if the worst
/// load pattern switches inside it. Only actual curve values enter the check.
pub(super) fn maximum(curves: &[Interval], factors: &Loads, kinds: &[usize]) -> f64 {
    let value = |v: &[f64]| {
        let (vertical, sideways) = v.split_at(kinds.len());
        envelope(factors, kinds, vertical, None).hypot(envelope(factors, kinds, sideways, None))
    };
    let mut best = 0.0_f64;
    for curve in curves {
        best = best.max(value(&curve[0])).max(value(&curve[4]));
        refine(curve, &value, &mut best, 32);
    }
    best
}

fn refine(curve: &Interval, value: &impl Fn(&[f64]) -> f64, best: &mut f64, depth: u8) {
    if depth == 0 || !curve[1..4].iter().any(|v| value(v) > *best) {
        return;
    }
    // De Casteljau subdivision: the inner controls converge quadratically
    // in interval width to the chord (32 halvings cover f64 precision).
    let mut left = curve.clone();
    let mut right = curve.clone();
    for (level, control) in left.iter_mut().enumerate().skip(1) {
        for i in 0..=4 - level {
            let (a, b) = right.split_at_mut(i + 1);
            for (x, y) in a[i].iter_mut().zip(&b[0]) {
                *x = x.midpoint(*y);
            }
        }
        control.copy_from_slice(&right[0]);
    }
    *best = best.max(value(&right[0]));
    refine(&left, value, best, depth - 1);
    refine(&right, value, best, depth - 1);
}

#[cfg(test)]
#[test]
fn tapered_cantilevers_under_uniform_load_match_virtual_work() {
    let components = [vec![(0.0, 10.0, 10.0)]];
    let ends = [[0.0; 2]];
    let factors = Loads::from([("imposed".to_owned(), 1.0)]);
    // At distance s from the tip, integrate s³ / (2 (1 + s/10)³) from 0 to 10.
    let expected = 5000.0 * (17.0 / 8.0 - 3.0 * 2_f64.ln());
    for (kind, tip) in [(Kind::LeftCantilever, 0.0), (Kind::RightCantilever, 10.0)] {
        let seg = segment(kind, &components, &ends, 1.0, 1.0, vec![0.0, 10.0], |_| {
            [[1.0, 0.0]; 2]
        });
        let intervals = curves(&seg, 1.0, &[], |x| {
            Some([(1.0 + (x - tip).abs() / 10.0).powi(-3), 0.0])
        });
        let actual = maximum(&intervals, &factors, &[1]);
        assert!((actual - expected).abs() < 1e-9, "{actual} vs {expected}");
    }
}

#[cfg(test)]
#[test]
fn stepped_cantilevers_integrate_both_directions_across_two_changes() {
    let components = [vec![(0.0, 10.0, 10.0)]];
    let ends = [[0.0; 2]];
    let factors = Loads::from([("imposed".to_owned(), 1.0)]);
    for (kind, cuts) in [
        (Kind::LeftCantilever, [2.0, 7.0]),
        (Kind::RightCantilever, [3.0, 8.0]),
    ] {
        let seg = segment(kind, &components, &ends, 1.0, 1.0, vec![0.0, 10.0], |_| {
            [[1.0, 0.0]; 2]
        });
        let intervals = curves(&seg, 1.0, &cuts, |x| {
            Some(if cuts[0] < x && x < cuts[1] {
                [2.0, 0.5]
            } else {
                [1.0, 0.0]
            })
        });
        // Unit distributed load: M times the tip's unit-load moment is
        // s³/2 at distance s from the tip. Extra compliance on 2 < s < 7.
        let extra = (7_f64.powi(4) - 2_f64.powi(4)) / 8.0;
        let expected = (10_f64.powi(4) / 8.0 + extra).hypot(extra / 2.0);
        assert!((maximum(&intervals, &factors, &[1]) - expected).abs() < 1e-10);
    }
}

#[cfg(test)]
#[test]
fn maximum_combines_a_patch_and_a_point_at_the_same_position() {
    // Unit EI. Integrate the point-load solution over [0,a] for q=1,
    // then add P=1 at a. The two separate maxima are at different x.
    let (l, a) = (10.0_f64, 3.0_f64);
    let components = [vec![(0.0, a, a)], vec![(a, a, 1.0)]];
    let ends = [[0.0; 2]; 2];
    let seg = segment(
        super::Kind::Span,
        &components,
        &ends,
        1.0,
        1.0,
        vec![0.0, l],
        |_| [[1.0, 0.0]; 2],
    );
    let intervals = curves(&seg, 1.0, &[], |_| Some([1.0, 0.0]));
    let factors = Loads::from([("permanent".to_owned(), 1.0), ("imposed".to_owned(), 1.0)]);
    let linear = a * a / 2.0 * (l * l - a * a / 2.0) + a * (l * l - a * a);
    let cubic = a * a / 2.0 + a;
    let y = (linear / (3.0 * cubic)).sqrt();
    let expected = y * (linear - cubic * y * y) / (6.0 * l);
    assert!((maximum(&intervals, &factors, &[0, 1]) - expected).abs() < 1e-12);
}
