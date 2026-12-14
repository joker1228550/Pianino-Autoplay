//! Bounded average-linkage cuts and overlap assignment for Dettato.
//! Adapted from KobiMusic 097b0bd grouper/decode.py, Apache-2.0.
//! Exact average-linkage metric with deterministic index ties; SciPy's
//! cluster numbering and ambiguous tie order need not be identical.
use super::{INVALID, check};
use std::{collections::BTreeMap, sync::atomic::AtomicBool};

const MAX_WINDOW: usize = 4096;

pub(super) fn root(parent: &[usize], mut i: usize) -> usize {
    while parent[i] != i {
        i = parent[i];
    }
    i
}

pub(super) fn compact(labels: &mut [usize]) -> usize {
    let mut keys = labels.to_vec();
    keys.sort_unstable();
    keys.dedup();
    for label in labels {
        *label = keys.binary_search(label).unwrap();
    }
    keys.len()
}

struct Distances {
    data: Vec<f64>,
}

impl Distances {
    fn new(
        n: usize,
        stop: &AtomicBool,
        mut distance: impl FnMut(usize, usize) -> f64,
    ) -> Result<Self, String> {
        if n > MAX_WINDOW {
            return Err(INVALID.into());
        }
        let count = n * n.saturating_sub(1) / 2;
        let mut data = Vec::new();
        data.try_reserve_exact(count)
            .map_err(|_| "Недостаточно памяти для кластеризации Grouper")?;
        for i in 1..n {
            check(stop)?;
            for j in 0..i {
                let d = distance(i, j);
                if !d.is_finite() {
                    return Err(INVALID.into());
                }
                data.push(d);
            }
        }
        Ok(Self { data })
    }

    fn index(i: usize, j: usize) -> usize {
        let (hi, lo) = (i.max(j), i.min(j));
        debug_assert!(hi > lo);
        hi * (hi - 1) / 2 + lo
    }

    fn get(&self, i: usize, j: usize) -> f64 {
        self.data[Self::index(i, j)]
    }

    fn set(&mut self, i: usize, j: usize, value: f64) {
        self.data[Self::index(i, j)] = value;
    }
}

/// Nearest-neighbour chain for the reducible average-linkage metric.
/// Uses one condensed distance matrix, not a heap of all pairs. A
/// reciprocal pair above the cut can be finalized: all its distances
/// exceed the cut and convex averaging cannot decrease them below it.
pub(super) fn linkage(
    mut weights: Vec<usize>,
    tau: f64,
    stop: &AtomicBool,
    distance: impl FnMut(usize, usize) -> f64,
) -> Result<Vec<usize>, String> {
    check(stop)?;
    let n = weights.len();
    if n > MAX_WINDOW || !tau.is_finite() || weights.contains(&0) {
        return Err(INVALID.into());
    }
    if n < 2 {
        return Ok((0..n).collect());
    }
    let mut distances = Distances::new(n, stop, distance)?;
    let mut active = vec![true; n];
    let mut parent: Vec<_> = (0..n).collect();
    let mut chain = Vec::<usize>::with_capacity(n);
    let mut remaining = n;
    while remaining > 1 {
        check(stop)?;
        if chain.is_empty() {
            chain.push(active.iter().position(|v| *v).ok_or(INVALID)?);
        }
        let i = *chain.last().ok_or(INVALID)?;
        let previous = chain.len().checked_sub(2).map(|k| chain[k]);
        // Prefer the predecessor on ties so equal distances never
        // create a chain cycle. Otherwise choose the first live index.
        let mut nearest = previous
            .or_else(|| {
                active
                    .iter()
                    .enumerate()
                    .find(|&(j, v)| *v && j != i)
                    .map(|(j, _)| j)
            })
            .ok_or(INVALID)?;
        for (j, &alive) in active.iter().enumerate() {
            if alive && j != i && distances.get(i, j) < distances.get(i, nearest) {
                nearest = j;
            }
        }
        if Some(nearest) == previous {
            chain.truncate(chain.len() - 2);
            if distances.get(i, nearest) > tau {
                active[i] = false;
                active[nearest] = false;
                remaining -= 2;
                continue;
            }
            let (a, b) = (i.min(nearest), i.max(nearest));
            let weight = weights[a].checked_add(weights[b]).ok_or(INVALID)?;
            for (j, &alive) in active.iter().enumerate() {
                if alive && j != a && j != b {
                    let d = (distances.get(a, j) * weights[a] as f64
                        + distances.get(b, j) * weights[b] as f64)
                        / weight as f64;
                    distances.set(a, j, d);
                }
            }
            weights[a] = weight;
            parent[b] = a;
            active[b] = false;
            remaining -= 1;
        } else {
            if chain.contains(&nearest) {
                return Err("Некорректная цепочка кластеризации Grouper".into());
            }
            chain.push(nearest);
        }
    }
    let mut labels: Vec<_> = (0..n).map(|i| root(&parent, i)).collect();
    compact(&mut labels);
    check(stop)?;
    Ok(labels)
}

// Rectangular Hungarian algorithm. Rows <= columns, unmatched vertices
// are represented by zero-overlap assignments and discarded afterwards.
fn assignment(
    matrix: &[u32],
    rows: usize,
    cols: usize,
    stop: &AtomicBool,
) -> Result<Vec<usize>, String> {
    if rows == 0 || rows > cols || cols > MAX_WINDOW || matrix.len() != rows * cols {
        return Err(INVALID.into());
    }
    let mut u = vec![0i64; rows + 1];
    let mut v = vec![0i64; cols + 1];
    let mut p = vec![0usize; cols + 1];
    let mut way = vec![0usize; cols + 1];
    let mut minv = vec![i64::MAX; cols + 1];
    let mut used = vec![false; cols + 1];
    for row in 1..=rows {
        check(stop)?;
        p[0] = row;
        minv.fill(i64::MAX);
        used.fill(false);
        let mut j0 = 0;
        loop {
            check(stop)?;
            used[j0] = true;
            let i = p[j0];
            let mut delta = i64::MAX;
            let mut j1 = 0;
            for j in 1..=cols {
                if used[j] {
                    continue;
                }
                let cost = -i64::from(matrix[(i - 1) * cols + j - 1]) - u[i] - v[j];
                if cost < minv[j] {
                    minv[j] = cost;
                    way[j] = j0;
                }
                if minv[j] < delta {
                    delta = minv[j];
                    j1 = j;
                }
            }
            if j1 == 0 {
                return Err(INVALID.into());
            }
            for j in 0..=cols {
                if used[j] {
                    u[p[j]] += delta;
                    v[j] -= delta;
                } else {
                    minv[j] -= delta;
                }
            }
            j0 = j1;
            if p[j0] == 0 {
                break;
            }
        }
        loop {
            let j1 = way[j0];
            p[j0] = p[j1];
            j0 = j1;
            if j0 == 0 {
                break;
            }
        }
    }
    let mut result = vec![usize::MAX; rows];
    for (j, &i) in p.iter().enumerate().skip(1) {
        if i != 0 {
            result[i - 1] = j - 1;
        }
    }
    if result.contains(&usize::MAX) {
        return Err(INVALID.into());
    }
    Ok(result)
}

fn union(parent: &mut [usize], a: usize, b: usize) {
    let a = root(parent, a);
    let b = root(parent, b);
    parent[a.max(b)] = a.min(b);
}

/// Match each local cluster to at most one old global id, maximizing
/// shared note count (not greedy). Only positive-overlap connected
/// components need a matrix, often just a single row and column.
pub(super) fn overlap(
    count: usize,
    local: &[usize],
    old: &[Option<usize>],
    stop: &AtomicBool,
) -> Result<Vec<Option<usize>>, String> {
    check(stop)?;
    if count > MAX_WINDOW || local.len() != old.len() || local.len() > MAX_WINDOW {
        return Err(INVALID.into());
    }
    let mut counts = BTreeMap::<(usize, usize), u32>::new();
    for (&a, &b) in local.iter().zip(old) {
        if a >= count {
            return Err(INVALID.into());
        }
        if let Some(b) = b {
            *counts.entry((a, b)).or_default() += 1;
        }
    }
    let mut gids: Vec<_> = counts.keys().map(|&(_, g)| g).collect();
    gids.sort_unstable();
    gids.dedup();
    let mut parent: Vec<_> = (0..count + gids.len()).collect();
    for &(a, b) in counts.keys() {
        check(stop)?;
        union(&mut parent, a, count + gids.binary_search(&b).unwrap());
    }
    let mut components = BTreeMap::<usize, Vec<(usize, usize, u32)>>::new();
    for ((a, b), weight) in counts {
        components
            .entry(root(&parent, a))
            .or_default()
            .push((a, b, weight));
    }
    let mut result = vec![None; count];
    for edges in components.into_values() {
        check(stop)?;
        let mut left: Vec<_> = edges.iter().map(|e| e.0).collect();
        let mut right: Vec<_> = edges.iter().map(|e| e.1).collect();
        left.sort_unstable();
        left.dedup();
        right.sort_unstable();
        right.dedup();
        let transpose = left.len() > right.len();
        let (rows, cols) = if transpose {
            (right.len(), left.len())
        } else {
            (left.len(), right.len())
        };
        let mut matrix = vec![0u32; rows * cols];
        for (a, b, weight) in edges {
            let a = left.binary_search(&a).unwrap();
            let b = right.binary_search(&b).unwrap();
            let (i, j) = if transpose { (b, a) } else { (a, b) };
            matrix[i * cols + j] = weight;
        }
        for (i, j) in assignment(&matrix, rows, cols, stop)?
            .into_iter()
            .enumerate()
        {
            if matrix[i * cols + j] != 0 {
                let (a, b) = if transpose { (j, i) } else { (i, j) };
                result[left[a]] = Some(right[b]);
            }
        }
    }
    check(stop)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linkage_is_weighted_and_does_not_use_single_linkage() {
        let stop = AtomicBool::new(false);
        let labels = linkage(vec![1, 1, 1], 0.2, &stop, |i, j| match (i, j) {
            (1, 0) => 0.1,
            (2, 1) => 0.15,
            _ => 0.6,
        })
        .unwrap();
        assert_eq!(labels, [0, 0, 1]);
        let weighted = linkage(vec![9, 1, 1], 0.22, &stop, |i, j| match (i, j) {
            (1, 0) => 0.1,
            (2, 1) => 0.6,
            _ => 0.15,
        })
        .unwrap();
        assert_eq!(weighted, [0, 0, 0]);
    }

    #[test]
    fn hungarian_overlap_beats_greedy_and_supports_rectangles() {
        let stop = AtomicBool::new(false);
        let mut local = vec![0; 17];
        local.extend([1; 8]);
        let mut old = vec![Some(10); 9];
        old.extend([Some(20); 8]);
        old.extend([Some(10); 8]);
        // [[9,8],[8,0]]: maximum 16, not greedy 9.
        assert_eq!(
            overlap(3, &local, &old, &stop).unwrap(),
            [Some(20), Some(10), None]
        );
        assert_eq!(
            overlap(3, &[0, 1, 2, 2], &[Some(7); 4], &stop).unwrap(),
            [None, None, Some(7)]
        );
        assert_eq!(
            overlap(1, &[0, 0, 0], &[Some(7), Some(8), Some(8)], &stop).unwrap(),
            [Some(8)]
        );
        stop.store(true, std::sync::atomic::Ordering::Release);
        assert!(overlap(1, &[0], &[None], &stop).is_err());
    }
}
