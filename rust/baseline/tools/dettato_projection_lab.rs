//! Isolated exact FP32 projection research, not part of a shipped executable.
//! Include the actual production packing and wide operator as the oracle.
#![forbid(unsafe_code)]

use std::{
    fs::File,
    hint::black_box,
    io::{BufWriter, Write},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

const INVALID: &str = "invalid projection";
const CANCELLED: &str = "cancelled";

#[allow(dead_code)]
struct CpuKernelReceipt {
    name: &'static str,
    mode: &'static str,
    wide_median_ns: Option<u128>,
    split_median_ns: Option<u128>,
}

fn check(stop: &AtomicBool) -> Result<(), String> {
    if stop.load(Ordering::Acquire) {
        Err(CANCELLED.into())
    } else {
        Ok(())
    }
}

#[allow(dead_code)]
#[path = "../../crates/recognition/src/dettato/packed.rs"]
mod packed;

const WIDTH: usize = packed::WIDTH;

// Transpose each group of R input rows once, before visiting any output
// block. Keep exactly the existing bias and input-channel accumulation
// order. The alternative is deliberately not wired to inference.
fn interleaved<const R: usize>(
    input: &[f32],
    cin: usize,
    weights: &[f32],
    bias: &[f32],
    output: &mut [f32],
    scratch: &mut Vec<[f32; R]>,
    stop: &AtomicBool,
) -> Result<(), String> {
    check(stop)?;
    let cout = bias.len();
    if !matches!(R, 2 | 4)
        || !(1..=4096).contains(&cin)
        || !(1..=4096).contains(&cout)
        || input.len() % cin != 0
        || input.len() / cin > 128
        || cin.checked_mul(cout) != Some(weights.len())
        || (input.len() / cin).checked_mul(cout) != Some(output.len())
    {
        return Err(INVALID.into());
    }
    let rows = input.len() / cin;
    let full = rows / R;
    if full == 0 || cout % WIDTH != 0 {
        return packed::dense_rows(input, cin, weights, bias, output, stop);
    }
    scratch.resize(full * cin, [0.; R]);
    for (src, dst) in input[..full * R * cin]
        .chunks_exact(R * cin)
        .zip(scratch.chunks_exact_mut(cin))
    {
        check(stop)?;
        for (i, lane) in dst.iter_mut().enumerate() {
            *lane = std::array::from_fn(|r| src[r * cin + i]);
        }
    }
    for first in (0..cout).step_by(WIDTH) {
        check(stop)?;
        let block = &weights[first * cin..(first + WIDTH) * cin];
        let (w, rest) = block.as_chunks::<WIDTH>();
        debug_assert!(rest.is_empty() && w.len() == cin);
        let initial: [f32; WIDTH] = bias[first..first + WIDTH].try_into().unwrap();
        for (x, y) in scratch
            .chunks_exact(cin)
            .zip(output[..full * R * cout].chunks_exact_mut(R * cout))
        {
            check(stop)?;
            let mut sums = [initial; R];
            for (values, weights) in x.iter().zip(w) {
                for (sum, &value) in sums.iter_mut().zip(values) {
                    for (v, &weight) in sum.iter_mut().zip(weights) {
                        *v += weight * value;
                    }
                }
            }
            for (row, sum) in y.chunks_exact_mut(cout).zip(sums) {
                row[first..first + WIDTH].copy_from_slice(&sum);
            }
        }
    }
    if full * R < rows {
        packed::dense_rows(
            &input[full * R * cin..],
            cin,
            weights,
            bias,
            &mut output[full * R * cout..],
            stop,
        )?;
    }
    for chunk in output.chunks(16384) {
        check(stop)?;
        if chunk.iter().any(|x| !x.is_finite()) {
            return Err(INVALID.into());
        }
    }
    check(stop)
}

fn same(a: &[f32], b: &[f32]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.to_bits() == b.to_bits())
}

struct Fixture {
    cin: usize,
    cout: usize,
    rows: usize,
    input: Vec<f32>,
    raw: Vec<f32>,
    weights: Vec<f32>,
    bias: Vec<f32>,
}

impl Fixture {
    fn new(cin: usize, cout: usize, rows: usize, stop: &AtomicBool) -> Self {
        let raw: Vec<_> = (0..cin * cout)
            .map(|i| if i % 13 == 0 { -0. } else { (i % 97) as f32 / 97. - 0.5 })
            .collect();
        let input = (0..cin * rows)
            .map(|i| if i % 11 == 0 { -0. } else { (i % 101) as f32 / 101. - 0.5 })
            .collect();
        let weights = packed::pack(raw.clone(), cout, cin, 1, 1, stop).unwrap();
        let bias = (0..cout)
            .map(|i| if i % 3 == 0 { -0. } else { i as f32 / 991. })
            .collect();
        Self { cin, cout, rows, input, raw, weights, bias }
    }

    fn wide(&self, output: &mut [f32], stop: &AtomicBool) -> Result<(), String> {
        packed::dense_rows(&self.input, self.cin, &self.weights, &self.bias, output, stop)
    }

    fn variant<const R: usize>(
        &self, output: &mut [f32], scratch: &mut Vec<[f32; R]>, stop: &AtomicBool,
    ) -> Result<(), String> {
        interleaved(&self.input, self.cin, &self.weights, &self.bias, output, scratch, stop)
    }

    fn verify(&self, out: &mut impl Write, stop: &AtomicBool) {
        let mut a = vec![0.; self.rows * self.cout];
        let mut b = vec![0.; a.len()];
        self.wide(&mut a, stop).unwrap();
        self.variant::<2>(&mut b, &mut Vec::new(), stop).unwrap();
        assert!(same(&a, &b));
        self.variant::<4>(&mut b, &mut Vec::new(), stop).unwrap();
        assert!(same(&a, &b));
        for (input, row) in self.input.chunks_exact(self.cin).zip(a.chunks_exact(self.cout)) {
            for ((weights, &bias), &value) in self.raw.chunks_exact(self.cin).zip(&self.bias).zip(row) {
                let scalar = weights.iter().zip(input).fold(bias, |s, (&w, &x)| s + w * x);
                assert_eq!(scalar.to_bits(), value.to_bits());
            }
        }
        for value in a {
            out.write_all(&value.to_bits().to_le_bytes()).unwrap();
        }
    }
}

fn verify(path: &Path) {
    let stop = AtomicBool::new(false);
    let mut out = BufWriter::new(File::create_new(path).unwrap());
    let shapes = [
        (1, 16, 1), (3, 16, 2), (3, 16, 3), (7, 19, 7),
        (31, 32, 13), (368, 736, 5), (736, 368, 4),
        (368, 736, 64), (736, 368, 64), (368, 1104, 32), (192, 576, 128),
    ];
    for (cin, cout, rows) in shapes {
        Fixture::new(cin, cout, rows, &stop).verify(&mut out, &stop);
    }
    let mut a = vec![0.; 5 * 16];
    let weights = vec![-0.; 3 * 16];
    let bias = [-0.; 16];
    let input = [0.; 15];
    let mut scratch = Vec::new();
    interleaved::<4>(&input, 3, &weights, &bias, &mut a, &mut scratch, &stop).unwrap();
    assert!(a.iter().all(|x| x.to_bits() == (-0.0_f32).to_bits()));
    for v in &a {
        out.write_all(&v.to_bits().to_le_bytes()).unwrap();
    }
    assert!(interleaved::<4>(&input, 0, &weights, &bias, &mut a, &mut scratch, &stop).is_err());
    assert!(interleaved::<4>(&[2.; 15], 3, &[f32::MAX; 48], &bias, &mut a, &mut scratch, &stop).is_err());
    stop.store(true, Ordering::Release);
    assert_eq!(
        interleaved::<4>(&input, 3, &weights, &bias, &mut a, &mut scratch, &stop).unwrap_err(),
        CANCELLED
    );
    out.flush().unwrap();
    println!("M1_PANEL_VERIFY shapes={} exact=true", shapes.len());
}

fn benchmark() {
    let stop = AtomicBool::new(false);
    for (cin, cout, rows) in [(368, 736, 64), (736, 368, 64), (368, 1104, 64), (192, 576, 64)] {
        let fixture = Fixture::new(cin, cout, rows, &stop);
        let mut a = vec![0.; rows * cout];
        let mut b = vec![0.; a.len()];
        let mut s2 = Vec::new();
        let mut s4 = Vec::new();
        fixture.wide(&mut a, &stop).unwrap();
        fixture.variant::<2>(&mut b, &mut s2, &stop).unwrap();
        assert!(same(&a, &b));
        fixture.variant::<4>(&mut b, &mut s4, &stop).unwrap();
        assert!(same(&a, &b));
        let mut times = [[0u128; 6]; 3];
        // Every ordering occurs exactly once. Scratch allocation is reused
        // as it could be in a lane worker; packing/refilling is timed.
        for (trial, order) in [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]]
            .into_iter().enumerate()
        {
            for k in order {
                let t = Instant::now();
                for _ in 0..8 {
                    match k {
                        0 => black_box(&fixture).wide(&mut b, &stop).unwrap(),
                        1 => black_box(&fixture).variant::<2>(&mut b, &mut s2, &stop).unwrap(),
                        _ => black_box(&fixture).variant::<4>(&mut b, &mut s4, &stop).unwrap(),
                    }
                    black_box(&b);
                }
                times[k][trial] = t.elapsed().as_nanos();
                assert!(same(&a, &b));
            }
        }
        for t in &mut times { t.sort_unstable(); }
        let median = |k: usize| (times[k][2] + times[k][3]) / 2;
        println!(
            "M1_PANEL_BENCH cin={cin} cout={cout} rows={rows} wide_ns={} pair_ns={} four_ns={} pair_scratch_bytes={} four_scratch_bytes={} exact=true",
            median(0), median(1), median(2), s2.capacity() * 8, s4.capacity() * 16
        );
    }
}

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() == 1 && args[0] == "--cpu" {
        #[cfg(target_arch = "x86_64")]
        let avx2 = std::is_x86_feature_detected!("avx2");
        #[cfg(not(target_arch = "x86_64"))]
        let avx2 = false;
        println!("M1_PANEL_CPU avx2={avx2}");
        return;
    }
    assert_eq!(args.len(), 2, "usage: --verify|--bench NEW_BITS");
    assert!(args[0] == "--verify" || args[0] == "--bench");
    assert_eq!(packed::receipt().name, "wide");
    verify(Path::new(&args[1]));
    if args[0] == "--bench" {
        benchmark();
    }
}
