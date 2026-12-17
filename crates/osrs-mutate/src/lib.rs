//! Seeded mutations of a valid input, for the parsers' "never panics on bad bytes" tests:
//! every truncation, every byte flipped, then seeded random edits (bytes set to edge
//! values, ranges cut, repeated or inserted) and random noise. Deterministic: the same
//! seed input always gives the same mutants, so a failure can be run again.
//!
//! The normal test run sweeps at most [`SWEEP`] offsets per input and makes [`CASES`]
//! random mutants; `OSRS_MUTATIONS=<n>` sweeps every offset and makes `n` random mutants
//! (a longer run: `OSRS_MUTATIONS=200000 cargo test no_panic`).

use std::panic::{catch_unwind, AssertUnwindSafe};

/// Offsets swept (truncation and flip) per input in a normal run.
pub const SWEEP: usize = 128;
/// Random mutants per input in a normal run.
pub const CASES: usize = 300;

/// `(sweep, cases)`: the normal run's, or `OSRS_MUTATIONS`'s.
fn budget() -> (usize, usize) {
    match std::env::var("OSRS_MUTATIONS").ok().and_then(|v| v.trim().parse().ok()) {
        Some(n) => (usize::MAX, n),
        None => (SWEEP, CASES),
    }
}

/// A xorshift64* generator: tiny, seeded, and plenty for picking edits.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.max(1))
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    /// A number below `n` (0 when `n` is 0).
    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next_u64() % n as u64) as usize
        }
    }
}

/// Bytes that make lengths, counts and opcodes lie.
const EDGES: [u8; 8] = [0x00, 0x01, 0x7f, 0x80, 0xfe, 0xff, b',', b'\n'];

/// One to four random edits of `seed`.
fn mutate(seed: &[u8], rng: &mut Rng) -> Vec<u8> {
    let mut b = seed.to_vec();
    for _ in 0..1 + rng.below(4) {
        let at = rng.below(b.len() + 1);
        match rng.below(6) {
            0 if at < b.len() => b[at] = rng.next_u64() as u8,
            1 if at < b.len() => b[at] = EDGES[rng.below(EDGES.len())],
            2 => {
                // A big-endian edge number over up to 4 bytes (a lying length or count).
                let v = [0u32, 1, 0x7fff, 0x8000, 0xffff, 0x7fff_ffff, 0x8000_0000, u32::MAX][rng.below(8)];
                for (i, byte) in v.to_be_bytes().iter().enumerate() {
                    if let Some(slot) = b.get_mut(at + i) {
                        *slot = *byte;
                    }
                }
            }
            3 => {
                let end = (at + 1 + rng.below(64)).min(b.len());
                b.drain(at.min(end)..end);
            }
            4 => {
                let end = (at + 1 + rng.below(64)).min(b.len());
                let piece = b[at.min(end)..end].to_vec();
                b.splice(at..at, piece);
            }
            _ => {
                let n = 1 + rng.below(8);
                let noise: Vec<u8> = (0..n).map(|_| rng.next_u64() as u8).collect();
                b.splice(at..at, noise);
            }
        }
    }
    b
}

/// The mutants of `seed` (`tag` seeds the random part): every truncation, every byte
/// flipped (both sampled down to the sweep budget), then the random mutants and as many
/// again of random noise up to 64 bytes.
pub fn mutants(seed: &[u8], tag: u64) -> Vec<Vec<u8>> {
    let (sweep, cases) = budget();
    let step = seed.len().div_ceil(sweep).max(1);
    let mut out = Vec::new();
    for at in (0..=seed.len()).step_by(step) {
        out.push(seed[..at].to_vec());
    }
    for at in (0..seed.len()).step_by(step) {
        let mut b = seed.to_vec();
        b[at] ^= 0xff;
        out.push(b);
    }
    let mut rng = Rng::new(tag ^ 0x9e37_79b9_7f4a_7c15 ^ seed.len() as u64);
    for _ in 0..cases {
        out.push(mutate(seed, &mut rng));
    }
    for _ in 0..cases / 10 {
        let n = rng.below(65);
        out.push((0..n).map(|_| rng.next_u64() as u8).collect());
    }
    out
}

/// Runs `parse` on every mutant of every seed and fails, naming the parser, the seed and
/// the input (as hex), if any call panics. What `parse` returns is not checked: refusing
/// is fine, panicking is not.
pub fn assert_no_panic(name: &str, seeds: &[&[u8]], parse: impl Fn(&[u8])) {
    // The panic hook is left alone (it is the process's, and tests run in parallel):
    // a failure prints the panic once, then the input below.
    let mut failure = None;
    'all: for (n, seed) in seeds.iter().enumerate() {
        for input in mutants(seed, n as u64 + 1) {
            if let Err(e) = catch_unwind(AssertUnwindSafe(|| parse(&input))) {
                let why = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()));
                failure = Some((n, input, why.unwrap_or_default()));
                break 'all;
            }
        }
    }
    if let Some((n, input, why)) = failure {
        let hex: String = input.iter().take(256).map(|b| format!("{b:02x}")).collect();
        panic!("{name} panicked ({why}) on a mutant of seed {n}, {} bytes: {hex}", input.len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mutants_are_deterministic_and_cover_truncations_and_flips() {
        let seed: Vec<u8> = (0..40).collect();
        let a = mutants(&seed, 1);
        assert_eq!(a, mutants(&seed, 1), "same seed, same mutants");
        assert_ne!(a, mutants(&seed, 2), "another tag, other random mutants");
        for at in 0..=seed.len() {
            assert!(a.contains(&seed[..at].to_vec()), "truncated at {at}");
        }
        let mut flipped = seed.clone();
        flipped[17] ^= 0xff;
        assert!(a.contains(&flipped));
        assert!(a.iter().filter(|m| **m != seed).count() > CASES, "random mutants");
    }

    #[test]
    fn a_panicking_parser_is_caught_and_named() {
        let r = std::panic::catch_unwind(|| {
            assert_no_panic("toy", &[b"abcd"], |b| {
                if b.len() == 2 {
                    panic!("index out of range")
                }
            })
        });
        let e = r.unwrap_err();
        let msg = e.downcast_ref::<String>().unwrap();
        assert!(msg.starts_with("toy panicked (index out of range)") && msg.contains("2 bytes: 6162"), "{msg}");
        assert_no_panic("total", &[b"abcd"], |_| {});
    }
}
