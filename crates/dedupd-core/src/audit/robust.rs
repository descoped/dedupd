//! The readers meet hostile input, so they are run on thousands of damaged
//! copies of valid files: bytes changed, cut, repeated, with counts and
//! lengths set to extremes. The only claim is that none of them panics,
//! allocates from a number in the file, or runs long. (A fuzzer with
//! coverage guidance is the stronger test, run by hand before a release.)

use super::gguf::{self, Judged};
use super::{safetensors, template};
use std::time::{Duration, Instant};

/// A small deterministic generator, so a failure repeats.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

const EXTREMES: [u8; 6] = [0x00, 0xff, 0x7f, 0x80, 0x01, 0xfe];

fn damaged(original: &[u8], rng: &mut Rng) -> Vec<u8> {
    let mut bytes = original.to_vec();
    for _ in 0..1 + rng.below(6) {
        match rng.below(5) {
            0 => {
                let at = rng.below(bytes.len());
                bytes[at] = rng.next() as u8;
            }
            1 => {
                // A whole number field set to an extreme.
                let at = rng.below(bytes.len().saturating_sub(8).max(1));
                let end = (at + 8).min(bytes.len());
                bytes[at..end].fill(EXTREMES[rng.below(EXTREMES.len())]);
            }
            2 => bytes.truncate(rng.below(bytes.len() + 1)),
            3 => {
                let more = bytes.clone();
                bytes.extend(more);
            }
            _ => {
                let at = rng.below(bytes.len());
                bytes.insert(at, rng.next() as u8);
            }
        }
        if bytes.is_empty() {
            bytes.push(0);
        }
    }
    bytes
}

fn gguf_sample() -> Vec<u8> {
    let mut out = b"GGUF".to_vec();
    out.extend(3u32.to_le_bytes());
    out.extend(1u64.to_le_bytes());
    out.extend(3u64.to_le_bytes());
    for (key, ty, value) in [
        ("general.alignment", 4u32, 32u32.to_le_bytes().to_vec()),
        ("general.name", 8, {
            let mut v = 4u64.to_le_bytes().to_vec();
            v.extend(b"name");
            v
        }),
        ("tokenizer.ggml.tokens", 9, {
            let mut v = 8u32.to_le_bytes().to_vec();
            v.extend(2u64.to_le_bytes());
            for s in ["a", "bc"] {
                v.extend((s.len() as u64).to_le_bytes());
                v.extend(s.as_bytes());
            }
            v
        }),
    ] {
        out.extend((key.len() as u64).to_le_bytes());
        out.extend(key.as_bytes());
        out.extend(ty.to_le_bytes());
        out.extend(value);
    }
    out.extend(1u64.to_le_bytes());
    out.extend(b"w");
    out.extend(2u32.to_le_bytes());
    out.extend(256u64.to_le_bytes());
    out.extend(2u64.to_le_bytes());
    out.extend(12u32.to_le_bytes());
    out.extend(0u64.to_le_bytes());
    let start = out.len().next_multiple_of(32);
    out.resize(start + 2 * 144, 0);
    out
}

fn safetensors_sample() -> Vec<u8> {
    let header =
        r#"{"__metadata__":{"format":"mlx"},"a":{"dtype":"F32","shape":[2],"data_offsets":[0,8]}}"#;
    let mut out = (header.len() as u64).to_le_bytes().to_vec();
    out.extend(header.as_bytes());
    out.extend([0u8; 8]);
    out
}

#[test]
fn damaged_files_are_judged_without_a_panic_or_a_long_wait() {
    let started = Instant::now();
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let (gguf_ok, st_ok) = (gguf_sample(), safetensors_sample());
    let mut judged = 0;
    for _ in 0..4000 {
        let g = damaged(&gguf_ok, &mut rng);
        // Whatever the whole file's size is said to be, and a prefix of it.
        let sizes = [g.len() as u64, u64::MAX, 0, g.len() as u64 / 2];
        for size in sizes {
            let _ = gguf::judge_prefix(&g, size, "m.gguf");
            let _ = gguf::read_layout(&g[..], size);
            judged += 1;
        }
        let s = damaged(&st_ok, &mut rng);
        for size in [s.len() as u64, u64::MAX, 0] {
            if let Judged::NeedMore = safetensors::judge_prefix(&s, size, "m.safetensors") {
                assert!(safetensors::needed(&s) <= 8 + 100_000_000);
            }
            judged += 1;
        }
    }
    assert!(judged > 20_000);
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "judging damaged files took {:?}",
        started.elapsed()
    );
}

#[test]
fn damaged_templates_are_searched_without_a_panic() {
    let mut rng = Rng(0xD1B5_4A32_D192_ED03);
    let sample =
        "{% for m in messages %}{{ m['content'] }} ééé curl https://x {% endfor %}".as_bytes();
    for _ in 0..4000 {
        let text = String::from_utf8_lossy(&damaged(sample, &mut rng)).into_owned();
        let _ = template::judge(&text, "t");
        let _ = template::templates_in_json(&text);
    }
}

#[test]
fn a_header_made_of_endless_nothing_is_read_to_its_limit_and_no_further() {
    // A file that is a valid start followed by a long run of zeros, read
    // through a reader that would never end: the header read stops.
    let mut start = b"GGUF".to_vec();
    start.extend(3u32.to_le_bytes());
    start.extend(0u64.to_le_bytes());
    start.extend(1u64.to_le_bytes());
    start.extend(u64::MAX.to_le_bytes()); // a key length of 2^64 - 1
    let endless = start.chain(std::io::repeat(0));
    let at = Instant::now();
    assert!(gguf::read_layout(endless, u64::MAX).is_err());
    assert!(at.elapsed() < Duration::from_secs(5));

    // An array of strings that goes on, within the limits of one array.
    let mut start = b"GGUF".to_vec();
    start.extend(3u32.to_le_bytes());
    start.extend(0u64.to_le_bytes());
    start.extend(1u64.to_le_bytes());
    start.extend(1u64.to_le_bytes());
    start.extend(b"k");
    start.extend(9u32.to_le_bytes());
    start.extend(8u32.to_le_bytes());
    start.extend((1u64 << 26).to_le_bytes());
    let endless = start.chain(std::io::repeat(0));
    let at = Instant::now();
    let _ = gguf::read_layout(endless, u64::MAX);
    assert!(at.elapsed() < Duration::from_secs(20), "{:?}", at.elapsed());
}

use std::io::Read;
