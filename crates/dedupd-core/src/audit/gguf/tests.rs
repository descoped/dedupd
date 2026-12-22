//! Inert files made here, in memory, at test time: a header, some tensor
//! bytes and, in some tests, bytes that no loader reads. Nothing is
//! executable and no real sample is ever used.

use super::*;

fn string(out: &mut Vec<u8>, s: &str) {
    out.extend((s.len() as u64).to_le_bytes());
    out.extend(s.as_bytes());
}

struct Tensor {
    ty: u32,
    dims: Vec<u64>,
    offset: u64,
}

/// A GGUF whose tensors are the given ones, padded to `alignment`, with
/// the data section filled up to the end of the farthest tensor and
/// `trailing` zero bytes after it.
fn file(
    alignment: u64,
    pairs: &[(&str, u32, Vec<u8>)],
    tensors: &[Tensor],
    trailing: usize,
) -> Vec<u8> {
    let mut out = b"GGUF".to_vec();
    out.extend(3u32.to_le_bytes());
    out.extend((tensors.len() as u64).to_le_bytes());
    out.extend((pairs.len() as u64).to_le_bytes());
    for (key, ty, value) in pairs {
        string(&mut out, key);
        out.extend(ty.to_le_bytes());
        out.extend(value);
    }
    let mut end = 0u64;
    for (i, t) in tensors.iter().enumerate() {
        string(&mut out, &format!("blk.{i}.w"));
        out.extend((t.dims.len() as u32).to_le_bytes());
        for d in &t.dims {
            out.extend(d.to_le_bytes());
        }
        out.extend(t.ty.to_le_bytes());
        out.extend(t.offset.to_le_bytes());
        let (elements, per_block) = block(t.ty).unwrap_or((1, 1));
        let n: u64 = t.dims[0] / elements * per_block * t.dims[1..].iter().product::<u64>();
        end = end.max(t.offset + n);
    }
    let start = (out.len() as u64).next_multiple_of(alignment);
    out.resize(start as usize, 0);
    out.resize((start + end) as usize + trailing, 0);
    out
}

fn alignment_pair(a: u32) -> (&'static str, u32, Vec<u8>) {
    ("general.alignment", 4, a.to_le_bytes().to_vec())
}

fn q4k() -> Tensor {
    Tensor {
        ty: 12,
        dims: vec![256, 4],
        offset: 0,
    }
}

fn judged(bytes: &[u8]) -> Vec<Finding> {
    match judge_prefix(bytes, bytes.len() as u64, "m.gguf") {
        Judged::Findings(findings, _) => findings,
        Judged::NeedMore => panic!("a whole file needs no more"),
    }
}

#[test]
fn a_file_that_ends_with_its_tensors_has_no_findings() {
    assert_eq!(judged(&file(32, &[], &[q4k()], 0)), vec![]);
}

#[test]
fn alignment_other_than_the_default_is_followed() {
    let pairs = [alignment_pair(64)];
    assert_eq!(judged(&file(64, &pairs, &[q4k()], 0)), vec![]);
}

#[test]
fn bytes_after_the_last_tensor_are_forbidden() {
    let found = judged(&file(32, &[], &[q4k()], 4096));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].kind, Kind::BytesAfterTensors);
    assert_eq!(found[0].level, Level::Forbidden);
    assert_eq!(found[0].amount, 4096);
    assert_eq!(found[0].file, "m.gguf");
}

#[test]
fn less_than_the_alignment_after_the_tensors_is_padding() {
    assert_eq!(judged(&file(32, &[], &[q4k()], 31)), vec![]);
    assert_eq!(judged(&file(32, &[], &[q4k()], 32)).len(), 1);
}

#[test]
fn the_farthest_tensor_ends_the_data_not_the_last_listed() {
    let far = Tensor {
        ty: 0,
        dims: vec![8],
        offset: 32,
    };
    let near = Tensor {
        ty: 0,
        dims: vec![8],
        offset: 0,
    };
    assert_eq!(judged(&file(32, &[], &[far, near], 0)), vec![]);
}

#[test]
fn a_file_cut_short_is_a_caution() {
    let mut bytes = file(32, &[], &[q4k()], 0);
    bytes.truncate(bytes.len() - 10);
    let found = judged(&bytes);
    assert_eq!(found[0].kind, Kind::EndsInsideTheTensors);
    assert_eq!(found[0].level, Level::Caution);
    assert_eq!(found[0].amount, 10);
}

#[test]
fn a_type_this_version_does_not_know_is_not_judged() {
    let odd = Tensor {
        ty: 999,
        dims: vec![32],
        offset: 0,
    };
    let mut bytes = file(32, &[], &[odd], 0);
    bytes.extend(vec![0u8; 5000]);
    let found = judged(&bytes);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].kind, Kind::UnknownTensorType);
    assert_eq!(found[0].level, Level::Caution);
    assert_eq!(found[0].amount, 999);
}

#[test]
fn a_file_that_is_not_a_gguf_is_forbidden() {
    let found = judged(b"MZ\x90\x00 this is not a model, only bytes of a test");
    assert_eq!(found[0].kind, Kind::NotTheFormatItIsNamedAs);
    assert_eq!(found[0].level, Level::Forbidden);
}

#[test]
fn an_unknown_version_is_a_caution_not_a_verdict() {
    let mut bytes = b"GGUF".to_vec();
    bytes.extend(9u32.to_le_bytes());
    bytes.extend([0u8; 16]);
    let found = judged(&bytes);
    assert_eq!(found[0].kind, Kind::HeaderNotUnderstood);
    assert_eq!(found[0].level, Level::Caution);
}

fn header(tensors: u64, pairs: u64) -> Vec<u8> {
    let mut out = b"GGUF".to_vec();
    out.extend(3u32.to_le_bytes());
    out.extend(tensors.to_le_bytes());
    out.extend(pairs.to_le_bytes());
    out
}

#[test]
fn absurd_counts_are_refused_without_allocating() {
    for (tensors, pairs) in [(u64::MAX, 0), (0, u64::MAX), (1 << 40, 1 << 40)] {
        let found = judged(&header(tensors, pairs));
        assert_eq!(
            found[0].kind,
            Kind::HeaderNotUnderstood,
            "{tensors} {pairs}"
        );
    }
}

#[test]
fn an_absurd_string_length_is_refused() {
    let mut bytes = header(0, 1);
    bytes.extend(u64::MAX.to_le_bytes());
    assert_eq!(judged(&bytes)[0].kind, Kind::HeaderNotUnderstood);
    let mut bytes = header(0, 1);
    string(&mut bytes, "tokenizer.chat_template");
    bytes.extend(8u32.to_le_bytes());
    bytes.extend(u64::MAX.to_le_bytes());
    assert_eq!(judged(&bytes)[0].kind, Kind::HeaderNotUnderstood);
}

#[test]
fn an_absurd_array_or_dimension_count_is_refused() {
    let mut bytes = header(0, 1);
    string(&mut bytes, "k");
    bytes.extend(9u32.to_le_bytes());
    bytes.extend(4u32.to_le_bytes());
    bytes.extend(u64::MAX.to_le_bytes());
    assert_eq!(judged(&bytes)[0].kind, Kind::HeaderNotUnderstood);

    let mut bytes = header(1, 0);
    string(&mut bytes, "t");
    bytes.extend(u32::MAX.to_le_bytes());
    assert_eq!(judged(&bytes)[0].kind, Kind::HeaderNotUnderstood);
}

#[test]
fn a_tensor_larger_than_any_file_is_refused_not_wrapped() {
    let big = Tensor {
        ty: 0,
        dims: vec![u64::MAX / 2, u64::MAX / 2],
        offset: u64::MAX - 1,
    };
    let mut bytes = header(1, 0);
    string(&mut bytes, "t");
    bytes.extend(2u32.to_le_bytes());
    for d in &big.dims {
        bytes.extend(d.to_le_bytes());
    }
    bytes.extend(big.ty.to_le_bytes());
    bytes.extend(big.offset.to_le_bytes());
    bytes.resize(bytes.len() + 64, 0);
    assert_eq!(judged(&bytes)[0].kind, Kind::HeaderNotUnderstood);
}

#[test]
fn an_alignment_no_real_file_has_is_refused() {
    for a in [0u32, 3, 12, 1 << 30] {
        let pairs = [alignment_pair(a)];
        let found = judged(&file(32, &pairs, &[], 0));
        assert_eq!(found[0].kind, Kind::HeaderNotUnderstood, "alignment {a}");
    }
}

#[test]
fn a_prefix_that_ends_inside_the_header_asks_for_more() {
    let bytes = file(32, &[], &[q4k()], 0);
    assert_eq!(
        judge_prefix(&bytes[..30], bytes.len() as u64, "m.gguf"),
        Judged::NeedMore
    );
    // A prefix that is the whole file is judged as it is.
    assert!(matches!(
        judge_prefix(&bytes[..30], 30, "m.gguf"),
        Judged::Findings(f, None) if f[0].kind == Kind::HeaderNotUnderstood
    ));
}

#[test]
fn a_header_alone_is_enough_to_find_slack() {
    let whole = file(32, &[], &[q4k()], 4096);
    let layout = read_layout(&whole[..], whole.len() as u64).unwrap();
    let header_end = layout.data_start as usize;
    match judge_prefix(&whole[..header_end], whole.len() as u64, "m.gguf") {
        Judged::Findings(f, _) => assert_eq!(f[0].kind, Kind::BytesAfterTensors),
        Judged::NeedMore => panic!("the header is all it needs"),
    }
}

#[test]
fn the_chat_template_is_kept_when_it_is_of_a_size_to_look_at() {
    let mut value = Vec::new();
    string(&mut value, "{{ messages }}");
    let pairs = [("tokenizer.chat_template", 8, value)];
    let bytes = file(32, &pairs, &[q4k()], 0);
    let layout = read_layout(&bytes[..], bytes.len() as u64).unwrap();
    assert_eq!(layout.templates, ["{{ messages }}"]);
    assert!(!layout.template_not_read);
}

#[test]
fn every_template_of_the_file_is_kept_and_one_too_long_is_said() {
    let text = |t: &str| {
        let mut value = Vec::new();
        string(&mut value, t);
        value
    };
    let pairs = [
        ("tokenizer.chat_template", 8, text("a")),
        ("tokenizer.chat_template.tool_use", 8, text("b")),
        (
            "tokenizer.chat_template.long",
            8,
            text(&"c".repeat((1 << 20) + 1)),
        ),
    ];
    let bytes = file(32, &pairs, &[q4k()], 0);
    let layout = read_layout(&bytes[..], bytes.len() as u64).unwrap();
    assert_eq!(layout.templates, ["a", "b"]);
    assert!(layout.template_not_read);
}

#[test]
fn room_between_tensors_or_under_a_large_alignment_is_found() {
    let at = |offset| Tensor {
        ty: 0,
        dims: vec![32],
        offset,
    };
    let kinds = |bytes: &[u8]| {
        judged(bytes)
            .into_iter()
            .map(|f| (f.level, f.kind))
            .collect::<Vec<_>>()
    };
    assert_eq!(kinds(&file(32, &[], &[at(0), at(128)], 0)), vec![]);
    assert_eq!(
        kinds(&file(32, &[], &[at(0), at(5120)], 0)),
        [(Level::Forbidden, Kind::BytesBetweenTensors)]
    );
    let big = 1 << 20;
    assert_eq!(
        kinds(&file(
            big,
            &[alignment_pair(big as u32)],
            &[at(0)],
            1_000_000
        )),
        [(Level::Caution, Kind::BytesAfterTensors)]
    );
}

#[test]
fn a_file_on_disk_is_judged_from_its_header() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("m.gguf");
    std::fs::write(&path, file(32, &[], &[q4k()], 100)).unwrap();
    let (found, layout) = judge_file(&path, "m.gguf").unwrap();
    assert_eq!(found[0].kind, Kind::BytesAfterTensors);
    assert_eq!(layout.unwrap().tensors, 1);
    assert!(judge_file(&dir.path().join("none.gguf"), "x").is_err());
}

#[test]
fn every_type_in_the_table_has_a_block_that_divides_a_row() {
    for ty in 0..200 {
        if let Some((elements, bytes)) = block(ty) {
            assert!(elements >= 1 && bytes >= 1, "type {ty}");
        }
    }
}
