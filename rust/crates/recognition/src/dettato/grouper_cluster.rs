//! Bounded average-linkage cuts and overlap assignment for Dettato.
//! Adapted from KobiMusic 097b0bd grouper/decode.py, Apache-2.0.
//! Exact average-linkage metric with deterministic index ties; SciPy's
//! cluster numbering and ambiguous tie order need not be identical.
use super::{INVALID, check, network::timed, parallel};
use std::{
    collections::BTreeMap,
    sync::{OnceLock, atomic::AtomicBool},
};

const MAX_WINDOW: usize = 4096;

pub(super) fn root(parent: &[usize], mut i: usize) -> usize {
    while parent[i] != i {
        i = parent[i];
    }
    i
}

pub(super) fn compact(labels: &mut [usize]) -> usize {
    let Some(max) = labels.iter().copied().max() else {
        return 0;
    };
    // Common dense tracklet IDs require at most one word per note.
    // Keep the sorted fallback for sparse or arbitrary large IDs.
    if max < labels.len() {
        let mut map = vec![usize::MAX; max + 1];
        for &label in labels.iter() {
            map[label] = 0;
        }
        let mut count = 0;
        for slot in &mut map {
            if *slot != usize::MAX {
                *slot = count;
                count += 1;
            }
        }
        for label in labels {
            *label = map[*label];
        }
        return count;
    }
    compact_sorted(labels)
}

fn compact_sorted(labels: &mut [usize]) -> usize {
    let mut keys = labels.to_vec();
    keys.sort_unstable();
    keys.dedup();
    for label in labels {
        *label = keys.binary_search(label).unwrap();
    }
    keys.len()
}

/// Enable the replicated large-matrix optimization by default.
/// Average-linkage merges and tie resolution always remain serial.
/// Small matrices avoid thread creation; the old serial path is selectable.
pub(super) fn parallel_distances() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("PIANINO_DETTATO_CLUSTER_PARALLEL").as_deref() != Ok("0"))
}

// Exact alternative retained for paired original-weight A/B.
fn fast_cluster_scan() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("PIANINO_DETTATO_CLUSTER_SCAN").as_deref() != Ok("0"))
}

const PARALLEL_MIN_ROWS: usize = 512;

fn distance_workers(n: usize, enabled: bool, cap: usize) -> usize {
    if enabled && n >= PARALLEL_MIN_ROWS {
        cap.clamp(1, 4)
    } else {
        1
    }
}

struct Distances {
    data: Vec<f64>,
}

impl Distances {
    fn new(
        n: usize,
        stop: &AtomicBool,
        workers: usize,
        distance: impl Fn(usize, usize) -> f64 + Sync,
    ) -> Result<Self, String> {
        check(stop)?;
        if n > MAX_WINDOW || !(1..=4).contains(&workers) {
            return Err(INVALID.into());
        }
        let count = n * n.saturating_sub(1) / 2;
        let mut data = Vec::new();
        data.try_reserve_exact(count)
            .map_err(|_| "Недостаточно памяти для кластеризации Grouper")?;
        if workers == 1 || count == 0 {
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
        } else {
            data.resize(count, 0.);
            // Divide by pair count, not triangle rows: every worker has
            // near-identical work and exclusive contiguous matrix cells.
            parallel::blocks(&mut data, 1, workers, |first, block| {
                let base = |i: usize| i * i.saturating_sub(1) / 2;
                let (mut lo, mut hi) = (1, n);
                while hi - lo > 1 {
                    let mid = lo + (hi - lo) / 2;
                    if base(mid) <= first {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                let (mut i, mut j) = (lo, first - base(lo));
                for (k, value) in block.iter_mut().enumerate() {
                    if k % 256 == 0 {
                        check(stop)?;
                    }
                    let d = distance(i, j);
                    if !d.is_finite() {
                        return Err(INVALID.into());
                    }
                    *value = d;
                    j += 1;
                    if j == i {
                        i += 1;
                        j = 0;
                    }
                }
                Ok(())
            })?;
        }
        check(stop)?;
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
    weights: Vec<usize>,
    tau: f64,
    stop: &AtomicBool,
    distance: impl Fn(usize, usize) -> f64 + Sync,
) -> Result<Vec<usize>, String> {
    let n = weights.len();
    let workers = distance_workers(n, parallel_distances(), parallel::worker_cap());
    linkage_scan(weights, tau, stop, workers, fast_cluster_scan(), distance)
}

#[cfg(test)]
fn linkage_mode(
    weights: Vec<usize>,
    tau: f64,
    stop: &AtomicBool,
    workers: usize,
    distance: impl Fn(usize, usize) -> f64 + Sync,
) -> Result<Vec<usize>, String> {
    linkage_scan(weights, tau, stop, workers, true, distance)
}

fn linkage_scan(
    mut weights: Vec<usize>,
    tau: f64,
    stop: &AtomicBool,
    workers: usize,
    fast: bool,
    distance: impl Fn(usize, usize) -> f64 + Sync,
) -> Result<Vec<usize>, String> {
    check(stop)?;
    let n = weights.len();
    if n > MAX_WINDOW || !tau.is_finite() || weights.contains(&0) {
        return Err(INVALID.into());
    }
    if n < 2 {
        return Ok((0..n).collect());
    }
    let mut distances = timed("grouper_distance_fill", || {
        Distances::new(n, stop, workers, distance)
    })?;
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
        if fast {
            // The matrix is immutable during this scan. Hoist the current
            // minimum while preserving strict predecessor/first-index ties.
            let mut best = distances.get(i, nearest);
            for (j, &alive) in active.iter().enumerate() {
                if alive && j != i {
                    let candidate = distances.get(i, j);
                    if candidate < best {
                        nearest = j;
                        best = candidate;
                    }
                }
            }
        } else {
            for (j, &alive) in active.iter().enumerate() {
                if alive && j != i && distances.get(i, j) < distances.get(i, nearest) {
                    nearest = j;
                }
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
    overlap_mode(count, local, old, stop, fast_cluster_scan())
}

fn overlap_mode(
    count: usize,
    local: &[usize],
    old: &[Option<usize>],
    stop: &AtomicBool,
    fast: bool,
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
        // Ordered count-map edges preserve the exact first maximum chosen
        // by the one-row Hungarian problem, including equal weights.
        // Skip sorting and dense assignment for one-sided components.
        if fast {
            let first = edges[0];
            let mut best = first;
            let mut single_left = true;
            let mut single_right = true;
            for &edge in &edges[1..] {
                single_left &= edge.0 == first.0;
                single_right &= edge.1 == first.1;
                if edge.2 > best.2 {
                    best = edge;
                }
            }
            if single_left || single_right {
                result[best.0] = Some(best.1);
                continue;
            }
        }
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
    fn dense_compaction_matches_sorted_oracle_including_sparse_ids() {
        for n in [0, 1, 2, 31, 512, 200_000] {
            let mut labels: Vec<_> = (0..n).map(|i| (i * 7919 + 17) % (n / 3 + 1)).collect();
            let mut sorted = labels.clone();
            let expected = compact_sorted(&mut sorted);
            assert_eq!(compact(&mut labels), expected);
            assert_eq!(labels, sorted);
        }
        let mut sparse = [usize::MAX, 3, usize::MAX, 0, 9000, 3];
        let mut expected = sparse;
        let count = compact_sorted(&mut expected);
        assert_eq!(compact(&mut sparse), count);
        assert_eq!(sparse, expected);
    }

    #[test]
    fn cluster_dispatch_uses_measured_sizes_and_bounded_workers() {
        for n in [0, 1, 127, 511] {
            assert_eq!(distance_workers(n, true, 4), 1);
        }
        for n in [512, 1024, 2048, 4096] {
            for cap in 1..=4 {
                assert_eq!(distance_workers(n, true, cap), cap);
                assert_eq!(distance_workers(n, false, cap), 1);
            }
        }
        assert_eq!(distance_workers(512, true, 99), 4);
    }

    #[test]
    fn parallel_triangle_is_exact_with_unaligned_partitions_and_ties() {
        let stop = AtomicBool::new(false);
        for n in [0, 1, 2, 3, 17, 64, 127, 513] {
            let distance = |i: usize, j: usize| {
                if (i + j) % 7 == 0 {
                    -0.
                } else {
                    ((i * 31 + j * 17) % 101) as f64 / 100.
                }
            };
            let serial = Distances::new(n, &stop, 1, distance).unwrap();
            for workers in [2, 3, 4] {
                let other = Distances::new(n, &stop, workers, distance).unwrap();
                assert_eq!(serial.data.len(), other.data.len());
                assert!(
                    serial
                        .data
                        .iter()
                        .zip(&other.data)
                        .all(|(a, b)| a.to_bits() == b.to_bits())
                );
            }
        }
        for n in [3, 17, 65] {
            let distance = |i: usize, j: usize| ((i * 13 + j * 7) % 9) as f64 / 10.;
            let weights = (0..n).map(|i| i % 5 + 1).collect::<Vec<_>>();
            let reference = linkage_mode(weights.clone(), 0.4, &stop, 1, distance).unwrap();
            for workers in [2, 4] {
                assert_eq!(
                    linkage_mode(weights.clone(), 0.4, &stop, workers, distance).unwrap(),
                    reference
                );
            }
        }
        assert!(
            Distances::new(32, &stop, 4, |i, j| if (i, j) == (11, 4) {
                f64::NAN
            } else {
                0.
            })
            .is_err()
        );
        stop.store(true, std::sync::atomic::Ordering::Release);
        assert!(Distances::new(32, &stop, 4, |_, _| unreachable!()).is_err());
    }

    #[test]
    #[ignore = "explicit release-mode same-runner CPU measurement"]
    fn measured_cluster_distance_preparation() {
        use std::{hint::black_box, time::Instant};
        let stop = AtomicBool::new(false);
        let workers = parallel::worker_cap();
        for n in [512usize, 1024, 2048] {
            let width = 128;
            let values: Vec<_> = (0..n * width)
                .map(|i| ((i * 7919 + 17) % 1021) as f32 / 1021.)
                .collect();
            let distance = |i: usize, j: usize| {
                let a = &values[i * width..(i + 1) * width];
                let b = &values[j * width..(j + 1) * width];
                f64::from(1. - a.iter().zip(b).map(|(x, y)| x * y).sum::<f32>())
            };
            let oracle = Distances::new(n, &stop, 1, distance).unwrap();
            let mut serial = Vec::new();
            let mut parallel = Vec::new();
            // Alternate order to avoid favoring either path after warmup.
            for trial in 0..3 {
                let order = if trial % 2 == 0 {
                    [false, true]
                } else {
                    [true, false]
                };
                for is_parallel in order {
                    let start = Instant::now();
                    let matrix =
                        Distances::new(n, &stop, if is_parallel { workers } else { 1 }, distance)
                            .unwrap();
                    let elapsed = start.elapsed().as_micros();
                    assert!(
                        matrix
                            .data
                            .iter()
                            .zip(&oracle.data)
                            .all(|(a, b)| a.to_bits() == b.to_bits())
                    );
                    black_box(&matrix);
                    if is_parallel {
                        parallel.push(elapsed);
                    } else {
                        serial.push(elapsed);
                    }
                }
            }
            serial.sort_unstable();
            parallel.sort_unstable();
            println!(
                "M1_CLUSTER_DISTANCE n={n} width={width} workers={workers} serial_us={} parallel_us={} exact=true",
                serial[1], parallel[1]
            );
        }
    }

    #[test]
    fn cached_nearest_and_one_sided_overlap_match_exact_reference() {
        let stop = AtomicBool::new(false);
        let mut seed = 17u64;
        let mut random = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            (seed >> 32) as usize
        };
        for trial in 0..384 {
            let n = trial % 37;
            let weights: Vec<_> = (0..n).map(|_| 1 + random() % 11).collect();
            let table: Vec<_> = (0..n * n)
                .map(|_| match random() % 11 {
                    0 => -0.0,
                    v => v as f64 / 10.,
                })
                .collect();
            let distance = |i: usize, j: usize| table[i * n + j];
            let a = linkage_scan(weights.clone(), 0.4, &stop, 1, false, distance);
            let b = linkage_scan(weights, 0.4, &stop, 1, true, distance);
            assert_eq!(a, b, "linkage case {trial}");
            let count = 1 + trial % 64;
            let mut local = Vec::new();
            let mut old = Vec::new();
            for _ in 0..trial % 257 {
                local.push(random() % count);
                old.push(match random() % 7 {
                    0 => None,
                    v => Some(usize::MAX - v * (1 + random() % 7)),
                });
            }
            assert_eq!(
                overlap_mode(count, &local, &old, &stop, false),
                overlap_mode(count, &local, &old, &stop, true),
                "overlap case {trial}"
            );
        }
        for n in [1, 2, 17, 512, 4096] {
            let local: Vec<_> = (0..n).collect();
            let old = vec![Some(usize::MAX); n];
            let expected = overlap_mode(n, &local, &old, &stop, false).unwrap();
            assert_eq!(expected[0], Some(usize::MAX));
            assert!(expected[1..].iter().all(Option::is_none));
            assert_eq!(
                overlap_mode(n, &local, &old, &stop, true).unwrap(),
                expected
            );
            let local = vec![0; n];
            let old: Vec<_> = (0..n).rev().map(Some).collect();
            assert_eq!(
                overlap_mode(1, &local, &old, &stop, true).unwrap(),
                overlap_mode(1, &local, &old, &stop, false).unwrap()
            );
        }
        assert!(overlap_mode(1, &[1], &[Some(0)], &stop, true).is_err());
        stop.store(true, std::sync::atomic::Ordering::Release);
        assert!(overlap_mode(1, &[0], &[Some(0)], &stop, true).is_err());
        assert!(linkage_scan(vec![1, 1], 1., &stop, 1, true, |_, _| 0.).is_err());
    }

    #[test]
    #[ignore = "paired exact component measurement"]
    fn measured_cluster_scan_and_sparse_overlap() {
        use std::{hint::black_box, time::Instant};

        let stop = AtomicBool::new(false);
        let n = 4096;
        let local: Vec<_> = (0..n).collect();
        let old: Vec<_> = (0..n).map(|i| Some(usize::MAX - i)).collect();
        let oracle = overlap_mode(n, &local, &old, &stop, false).unwrap();
        let weights = vec![1; 512];
        let distance = |i: usize, j: usize| ((i * 47 + j * 13) % 97) as f64 / 97.;
        let expected = linkage_scan(weights.clone(), 0.8, &stop, 1, false, distance).unwrap();
        for pair in 0..5 {
            let mut overlap_ns = [0; 2];
            let mut scan_ns = [0; 2];
            for arm in [pair % 2, 1 - pair % 2] {
                let begin = Instant::now();
                for _ in 0..10 {
                    let result =
                        overlap_mode(n, black_box(&local), black_box(&old), &stop, arm == 1)
                            .unwrap();
                    assert_eq!(result, oracle);
                }
                overlap_ns[arm] = begin.elapsed().as_nanos();
                let begin = Instant::now();
                for _ in 0..3 {
                    let result =
                        linkage_scan(weights.clone(), 0.8, &stop, 1, arm == 1, distance).unwrap();
                    assert_eq!(result, expected);
                }
                scan_ns[arm] = begin.elapsed().as_nanos();
            }
            println!(
                "PN_CLUSTER_EXACT_PAIR pair={pair} overlap_old_ns={} overlap_new_ns={} linkage_old_ns={} linkage_new_ns={} exact=true",
                overlap_ns[0], overlap_ns[1], scan_ns[0], scan_ns[1]
            );
        }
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
