//! Detailed `PalettedContainer` access measurement at every indirect width.
//!
//! The interesting widths are 5, 6 and 7 bits, where a 64-bit word holds 12, 10 or
//! 9 entries: the lane index is then not a power of two, so a runtime `per` costs
//! an integer division per block access. Separates sequential, pseudo-random and
//! single-hot-index reads, alternating writes, and bulk construction.
//!
//! Run with
//! `cargo run --release -p ferrite-world --example palette_bench -- [csv-path]`.

use ferrite_world::{PaletteKind, PalettedContainer};
use std::fs::File;
use std::hint::black_box;
use std::io::{BufWriter, Write};
use std::time::Instant;

const ITERS: usize = 4_000_000;
const TRIALS: usize = 5;

fn fixture(bits: u8) -> PalettedContainer {
    let values = 1usize << bits;
    let mut states = [0u16; 4096];
    for (i, state) in states.iter_mut().enumerate() {
        *state = (i % values) as u16;
    }
    let container = PalettedContainer::from_states_u16(PaletteKind::Blocks, &states, 16).unwrap();
    assert_eq!(
        container.bits_per_entry(),
        bits,
        "fixture should pack at {bits} bits"
    );
    container
}

fn next(state: &mut u64) -> usize {
    // xorshift64*: cheap, deterministic, good enough to defeat the cache line pattern.
    *state ^= *state >> 12;
    *state ^= *state << 25;
    *state ^= *state >> 27;
    ((*state).wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32) as usize & 4095
}

fn median(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    sorted[sorted.len() / 2]
}

fn main() {
    let csv_path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "palette_bench.csv".to_owned());
    let mut csv = BufWriter::new(File::create(&csv_path).expect("create csv"));
    writeln!(
        csv,
        "bench,bits,entries_per_word,trials,median_ns,min_ns,max_ns"
    )
    .unwrap();

    println!("Ferrite PalettedContainer — detailed measurement");
    println!("4,096 entries (16³ section), 16-bit global palette, {ITERS} ops x {TRIALS} trials");
    println!();
    println!(
        "{:<12} {:>4} {:>4} {:>12} {:>12} {:>12}",
        "bench", "bits", "per", "median ns", "min ns", "max ns"
    );

    for bits in [4u8, 5, 6, 7, 8] {
        let mut container = fixture(bits);
        let values = 1u32 << bits;
        let per = 64 / usize::from(bits);

        // ---- sequential reads: every entry, word and lane touched in order ----
        let mut samples = Vec::with_capacity(TRIALS);
        for _ in 0..TRIALS {
            let start = Instant::now();
            let mut sum = 0u64;
            for i in 0..ITERS {
                let index = black_box(i & 4095);
                sum = sum.wrapping_add(u64::from(container.get(index).unwrap()));
            }
            samples.push(start.elapsed().as_secs_f64() * 1e9 / ITERS as f64);
            black_box(sum);
        }
        report(&mut csv, "read_seq", bits, per, &samples);

        // ---- pseudo-random reads: destroy the sequential cache line pattern ----
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        let mut samples = Vec::with_capacity(TRIALS);
        for _ in 0..TRIALS {
            let start = Instant::now();
            let mut sum = 0u64;
            for _ in 0..ITERS {
                let index = black_box(next(&mut state));
                sum = sum.wrapping_add(u64::from(container.get(index).unwrap()));
            }
            samples.push(start.elapsed().as_secs_f64() * 1e9 / ITERS as f64);
            black_box(sum);
        }
        report(&mut csv, "read_random", bits, per, &samples);

        // ---- hot reads: the block an entity stands in, read every tick ----
        let mut samples = Vec::with_capacity(TRIALS);
        for _ in 0..TRIALS {
            let start = Instant::now();
            let mut sum = 0u64;
            for _ in 0..ITERS {
                sum = sum.wrapping_add(u64::from(container.get(black_box(2047)).unwrap()));
            }
            samples.push(start.elapsed().as_secs_f64() * 1e9 / ITERS as f64);
            black_box(sum);
        }
        report(&mut csv, "read_hot", bits, per, &samples);

        // ---- writes: flip one entry between two palette values ----
        let a = 0u32;
        let b = values - 1;
        let mut samples = Vec::with_capacity(TRIALS);
        for _ in 0..TRIALS {
            let start = Instant::now();
            for i in 0..ITERS {
                let value = if i & 1 == 0 { a } else { b };
                container.set(black_box(2047), value).unwrap();
            }
            samples.push(start.elapsed().as_secs_f64() * 1e9 / ITERS as f64);
            black_box(container.get(2047));
        }
        report(&mut csv, "write_flip", bits, per, &samples);

        // ---- bulk construction (worldgen / chunk decode path) ----
        let states = {
            let mut states = [0u16; 4096];
            for (i, state) in states.iter_mut().enumerate() {
                *state = (i % (values as usize)) as u16;
            }
            states
        };
        let mut samples = Vec::with_capacity(TRIALS);
        for _ in 0..TRIALS {
            let start = Instant::now();
            for _ in 0..20 {
                black_box(
                    PalettedContainer::from_states_u16(PaletteKind::Blocks, &states, 16).unwrap(),
                );
            }
            samples.push(start.elapsed().as_secs_f64() * 1e9 / 20.0);
        }
        report(&mut csv, "pack_16x16x16", bits, per, &samples);
    }

    csv.flush().unwrap();
    println!("\nCSV: {csv_path}");
}

fn report(csv: &mut BufWriter<File>, bench: &str, bits: u8, per: usize, samples: &[f64]) {
    let median = median(samples);
    let min = samples.iter().copied().fold(f64::INFINITY, f64::min);
    let max = samples.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    println!("{bench:<12} {bits:>4} {per:>4} {median:>12.3} {min:>12.3} {max:>12.3}");
    writeln!(
        csv,
        "{bench},{bits},{per},{TRIALS},{median:.4},{min:.4},{max:.4}"
    )
    .unwrap();
}
