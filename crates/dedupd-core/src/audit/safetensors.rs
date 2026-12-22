//! The layout of a safetensors file, read from its header alone.
//!
//! The file is eight bytes (the length `N` of the header, little endian),
//! `N` bytes of JSON and then the data, which the header's `data_offsets`
//! cover completely. The official loader refuses a file whose data is
//! longer or shorter than the offsets say, so bytes after the last tensor
//! are not padding: they are room for something that is not the model,
//! a [`Kind::BytesAfterTensors`] finding.
//!
//! The header is hostile input: its length is bounded (the loader's own
//! limit, 100 MB) before anything is read for it, and the offsets are
//! summed with checked arithmetic.

use super::gguf::Judged;
use super::{Finding, Kind, Level};
use serde::de::{Deserialize, Deserializer, IgnoredAny, MapAccess, Visitor};
use std::fmt;

/// The official loader's limit on the header.
const MAX_HEADER: u64 = 100_000_000;

fn found(level: Level, kind: Kind, file: &str, amount: u64) -> Finding {
    Finding {
        name: String::new(),
        level,
        kind,
        file: file.to_string(),
        amount,
    }
}

fn not_understood(file: &str) -> Judged {
    Judged::Findings(
        vec![found(Level::Caution, Kind::HeaderNotUnderstood, file, 0)],
        None,
    )
}

/// What a tensor's entry says that matters here; the rest is stepped over.
#[derive(serde::Deserialize)]
struct Tensor {
    data_offsets: [u64; 2],
}

/// Where each tensor's bytes stand. Read from the header without building
/// it in memory: a header of the largest size, full of small values, would
/// take a hundred times its size as a tree.
struct Spans(Vec<[u64; 2]>);

impl<'de> Deserialize<'de> for Spans {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Header;
        impl<'de> Visitor<'de> for Header {
            type Value = Spans;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("the header of a safetensors file")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Spans, A::Error> {
                let mut spans = Vec::new();
                while let Some(name) = map.next_key::<String>()? {
                    if name == "__metadata__" {
                        map.next_value::<IgnoredAny>()?;
                    } else {
                        spans.push(map.next_value::<Tensor>()?.data_offsets);
                    }
                }
                Ok(Spans(spans))
            }
        }
        d.deserialize_map(Header)
    }
}

/// Judge a file from the start of it that has already been fetched. `size`
/// is the whole file's. When the prefix ends inside the header and is not
/// the whole file, more is needed: [`needed`] says how much.
pub fn judge_prefix(prefix: &[u8], size: u64, file: &str) -> Judged {
    let Some(len) = header_length(prefix) else {
        return if (prefix.len() as u64) < size.min(8) {
            Judged::NeedMore
        } else {
            not_understood(file)
        };
    };
    if len > MAX_HEADER || len.saturating_add(8) > size {
        return not_understood(file);
    }
    let end = 8 + len;
    if (prefix.len() as u64) < end {
        return Judged::NeedMore;
    }
    let Ok(Spans(spans)) = serde_json::from_slice::<Spans>(&prefix[8..end as usize]) else {
        return not_understood(file);
    };
    let (data_end, between) = super::covered(spans, 1);
    let Some(expected) = end.checked_add(data_end) else {
        return not_understood(file);
    };
    let mut findings = match size.checked_sub(expected) {
        None => vec![found(
            Level::Caution,
            Kind::EndsInsideTheTensors,
            file,
            expected - size,
        )],
        Some(0) => Vec::new(),
        Some(extra) => vec![found(
            Level::Forbidden,
            Kind::BytesAfterTensors,
            file,
            extra,
        )],
    };
    if between > 0 {
        findings.push(found(
            Level::Forbidden,
            Kind::BytesBetweenTensors,
            file,
            between,
        ));
    }
    Judged::Findings(findings, None)
}

fn header_length(prefix: &[u8]) -> Option<u64> {
    Some(u64::from_le_bytes(prefix.get(..8)?.try_into().ok()?))
}

/// How many bytes of the start of the file judging it takes, given what is
/// known so far: 8 until the length is read, then the whole header.
pub fn needed(prefix: &[u8]) -> u64 {
    match header_length(prefix) {
        Some(len) => 8u64.saturating_add(len.min(MAX_HEADER)),
        None => 8,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(header: &str, data: usize, trailing: usize) -> Vec<u8> {
        let mut out = (header.len() as u64).to_le_bytes().to_vec();
        out.extend(header.as_bytes());
        out.resize(out.len() + data + trailing, 0);
        out
    }

    const ONE: &str = r#"{"__metadata__":{"format":"mlx"},"a":{"dtype":"F32","shape":[2],"data_offsets":[0,8]},"b":{"dtype":"F32","shape":[1],"data_offsets":[8,12]}}"#;

    fn judged(bytes: &[u8]) -> Vec<Finding> {
        match judge_prefix(bytes, bytes.len() as u64, "m.safetensors") {
            Judged::Findings(f, _) => f,
            Judged::NeedMore => panic!("a whole file needs no more"),
        }
    }

    #[test]
    fn a_file_the_offsets_cover_has_no_findings() {
        assert_eq!(judged(&file(ONE, 12, 0)), vec![]);
    }

    #[test]
    fn any_byte_after_the_last_tensor_is_forbidden() {
        let found = judged(&file(ONE, 12, 1));
        assert_eq!(found[0].kind, Kind::BytesAfterTensors);
        assert_eq!(found[0].level, Level::Forbidden);
        assert_eq!(found[0].amount, 1);
    }

    #[test]
    fn a_gap_between_tensors_is_forbidden() {
        let h = r#"{"b":{"data_offsets":[5008,5012]},"a":{"data_offsets":[0,8]}}"#;
        let found = judged(&file(h, 5012, 0));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, Kind::BytesBetweenTensors);
        assert_eq!(found[0].level, Level::Forbidden);
        assert_eq!(found[0].amount, 5000);
    }

    #[test]
    fn a_header_of_small_values_is_refused_at_its_first() {
        let h = format!(r#"{{"a":[{}0]}}"#, r#"{"":0},"#.repeat(200_000));
        assert_eq!(judged(&file(&h, 0, 0))[0].kind, Kind::HeaderNotUnderstood);
    }

    #[test]
    fn a_file_cut_short_is_a_caution() {
        let found = judged(&file(ONE, 5, 0));
        assert_eq!(found[0].kind, Kind::EndsInsideTheTensors);
        assert_eq!(found[0].amount, 7);
    }

    #[test]
    fn a_header_that_is_not_json_or_has_no_offsets_is_not_understood() {
        assert_eq!(
            judged(&file("not json", 4, 0))[0].kind,
            Kind::HeaderNotUnderstood
        );
        assert_eq!(
            judged(&file(r#"{"a":{"dtype":"F32"}}"#, 4, 0))[0].kind,
            Kind::HeaderNotUnderstood
        );
        assert_eq!(
            judged(&file(r#"{"a":{"data_offsets":[0]}}"#, 4, 0))[0].kind,
            Kind::HeaderNotUnderstood
        );
    }

    #[test]
    fn an_absurd_header_length_is_refused_without_reading_it() {
        let mut bytes = u64::MAX.to_le_bytes().to_vec();
        bytes.extend([0u8; 32]);
        assert_eq!(judged(&bytes)[0].kind, Kind::HeaderNotUnderstood);
        let mut bytes = (MAX_HEADER + 1).to_le_bytes().to_vec();
        bytes.extend([0u8; 32]);
        assert_eq!(judged(&bytes)[0].kind, Kind::HeaderNotUnderstood);
    }

    #[test]
    fn offsets_that_overflow_are_refused() {
        let h = format!(r#"{{"a":{{"data_offsets":[0,{}]}}}}"#, u64::MAX);
        assert_eq!(judged(&file(&h, 0, 0))[0].kind, Kind::HeaderNotUnderstood);
    }

    #[test]
    fn a_short_prefix_asks_for_the_header() {
        let bytes = file(ONE, 12, 0);
        let size = bytes.len() as u64;
        assert_eq!(judge_prefix(&bytes[..3], size, "m"), Judged::NeedMore);
        assert_eq!(needed(&bytes[..3]), 8);
        assert_eq!(judge_prefix(&bytes[..20], size, "m"), Judged::NeedMore);
        assert_eq!(needed(&bytes[..20]), 8 + ONE.len() as u64);
        let enough = 8 + ONE.len();
        assert!(
            matches!(judge_prefix(&bytes[..enough], size, "m"), Judged::Findings(f, _) if f.is_empty())
        );
    }
}
