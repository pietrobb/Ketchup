//! Gaussian elimination with full pivoting for the small, non-symmetric tangent matrices
//! of a planar mechanism (friction makes them non-symmetric). A matrix that runs out of
//! pivots gives back a motion it does not resist instead of a step.

pub(super) enum Solved {
    /// The solution of `a·x = b`.
    Step(Vec<f64>),
    /// A non-zero `x` with `a·x ≈ 0`, largest entry 1: a motion nothing resists.
    Singular(Vec<f64>),
}

/// Solves `rows·x = rhs`. A pivot at or below `tolerance` means the matrix is singular.
pub(super) fn solve(mut rows: Vec<Vec<f64>>, mut rhs: Vec<f64>, tolerance: f64) -> Solved {
    let size = rhs.len();
    let mut columns: Vec<usize> = (0..size).collect();
    for k in 0..size {
        let Some((pivot_row, pivot_column, pivot)) = largest_entry(&rows, k) else {
            return Solved::Singular(null_motion(&rows, &columns, k));
        };
        if pivot <= tolerance {
            return Solved::Singular(null_motion(&rows, &columns, k));
        }
        rows.swap(k, pivot_row);
        rhs.swap(k, pivot_row);
        for row in &mut rows {
            row.swap(k, pivot_column);
        }
        columns.swap(k, pivot_column);
        let pivot_values = rows[k].clone();
        let pivot_rhs = rhs[k];
        for (row, value) in rows.iter_mut().zip(rhs.iter_mut()).skip(k + 1) {
            let factor = row[k] / pivot_values[k];
            for (entry, above) in row.iter_mut().zip(&pivot_values).skip(k) {
                *entry -= factor * above;
            }
            *value -= factor * pivot_rhs;
        }
    }
    let mut permuted = vec![0.0; size];
    for k in (0..size).rev() {
        let known: f64 = rows[k]
            .iter()
            .zip(&permuted)
            .skip(k + 1)
            .map(|(entry, value)| entry * value)
            .sum();
        permuted[k] = (rhs[k] - known) / rows[k][k];
    }
    Solved::Step(unpermute(&permuted, &columns))
}

/// The row, column and size of the largest entry of the lower right block from `k` on.
fn largest_entry(rows: &[Vec<f64>], k: usize) -> Option<(usize, usize, f64)> {
    rows.iter()
        .enumerate()
        .skip(k)
        .flat_map(|(row_index, row)| {
            row.iter()
                .enumerate()
                .skip(k)
                .map(move |(column_index, entry)| (row_index, column_index, entry.abs()))
        })
        .max_by(|left, right| left.2.total_cmp(&right.2))
}

/// The motion of the first column without a pivot (`rank`), with the pivoted unknowns
/// following from the eliminated rows above it.
fn null_motion(rows: &[Vec<f64>], columns: &[usize], rank: usize) -> Vec<f64> {
    let mut permuted = vec![0.0; columns.len()];
    if let Some(free) = permuted.get_mut(rank) {
        *free = 1.0;
    }
    for k in (0..rank).rev() {
        let known: f64 = rows[k]
            .iter()
            .zip(&permuted)
            .skip(k + 1)
            .map(|(entry, value)| entry * value)
            .sum();
        permuted[k] = -known / rows[k][k];
    }
    let largest = permuted
        .iter()
        .fold(0.0_f64, |most, value| most.max(value.abs()));
    if largest > 0.0 {
        for value in &mut permuted {
            *value /= largest;
        }
    }
    unpermute(&permuted, columns)
}

fn unpermute(permuted: &[f64], columns: &[usize]) -> Vec<f64> {
    let mut values = vec![0.0; columns.len()];
    for (value, &column) in permuted.iter().zip(columns) {
        values[column] = *value;
    }
    values
}
