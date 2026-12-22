//! The layout of a GGUF file, read from its header alone.
//!
//! A GGUF file says where its data ends: the data section starts at the
//! first multiple of the alignment after the tensor table, and the last
//! byte of the farthest tensor ends it. Loaders ignore what comes after, so
//! a file can carry a payload there that changes nothing about the model.
//! That is a [`Kind::BytesAfterTensors`] finding when it is more than the
//! padding the format allows.
//!
//! The header is hostile input. Every count and length is bounded before
//! anything is allocated, arithmetic on sizes is checked, and nothing is
//! kept except the two values the audit needs (`general.alignment` and
//! `tokenizer.chat_template`). The formula was checked against real files
//! (the file's size is exactly the expected size) and the block sizes of
//! the tensor types against `ggml-common.h`.

use super::{Finding, Kind, Level};
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read};
use std::path::Path;

const MAGIC: &[u8; 4] = b"GGUF";
const DEFAULT_ALIGNMENT: u64 = 32;
/// Most of a header is a vocabulary: strings in arrays. No single string is
/// anywhere near this, and none of them is kept.
const MAX_STRING: u64 = 16 << 20;
/// A chat template is kept to be looked at; one past this is not.
const MAX_TEMPLATE: u64 = 1 << 20;
/// All of a file's templates together.
const MAX_TEMPLATES: usize = 8 << 20;
/// Slack this small is padding, whatever alignment the file states.
const PADDING: u64 = 4096;
const MAX_KEY: u64 = 4096;
const MAX_ARRAY: u64 = 1 << 26;
const MAX_COUNT: u64 = 1 << 20;
const MAX_DIMENSIONS: u32 = 8;
/// What the audit reads of a file at most, to find the end of the tensor
/// table. A real header is a few megabytes.
pub const MAX_HEADER: u64 = 256 << 20;

/// What the header says about the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    /// The size of the whole file.
    pub size: u64,
    /// Where the data section starts.
    pub data_start: u64,
    /// Where the farthest tensor ends, relative to `data_start`.
    pub tensors_end: u64,
    pub alignment: u64,
    pub tensors: u64,
    /// The types of tensors this version does not know, so `tensors_end`
    /// is not complete when there are any.
    pub unknown_types: Vec<u32>,
    /// The bytes between tensors that are more than padding.
    pub between: u64,
    /// The file's own chat templates (it can have one for tool calls beside
    /// the ordinary one), those of a size to look at.
    pub templates: Vec<String>,
    /// It has a template that is longer than is looked at.
    pub template_not_read: bool,
}

/// Why a header could not be read to the end.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Unread {
    /// What was given ends inside the header. With a file read in full
    /// that is a damaged file; with the start of a file, more is needed.
    #[error("the header ends before it is complete")]
    Short,
    #[error("it does not start as a GGUF file")]
    NotGguf,
    #[error("version {0} of the format is not one this version knows")]
    Version(u32),
    #[error("the header holds {0}")]
    Odd(&'static str),
}

/// What it takes to judge a file from the start of it.
#[derive(Debug, PartialEq, Eq)]
pub enum Judged {
    Findings(Vec<Finding>, Option<Layout>),
    /// The prefix ended inside the header; give a longer one.
    NeedMore,
}

/// Elements and bytes per block of each tensor type, from `ggml.h` and
/// `ggml-common.h`. A type that is not here is not judged.
fn block(ty: u32) -> Option<(u64, u64)> {
    Some(match ty {
        0 => (1, 4),      // F32
        1 => (1, 2),      // F16
        2 => (32, 18),    // Q4_0
        3 => (32, 20),    // Q4_1
        6 => (32, 22),    // Q5_0
        7 => (32, 24),    // Q5_1
        8 => (32, 34),    // Q8_0
        9 => (32, 36),    // Q8_1
        10 => (256, 84),  // Q2_K
        11 => (256, 110), // Q3_K
        12 => (256, 144), // Q4_K
        13 => (256, 176), // Q5_K
        14 => (256, 210), // Q6_K
        15 => (256, 292), // Q8_K
        16 => (256, 66),  // IQ2_XXS
        17 => (256, 74),  // IQ2_XS
        18 => (256, 98),  // IQ3_XXS
        19 => (256, 50),  // IQ1_S
        20 => (32, 18),   // IQ4_NL
        21 => (256, 110), // IQ3_S
        22 => (256, 82),  // IQ2_S
        23 => (256, 136), // IQ4_XS
        24 => (1, 1),     // I8
        25 => (1, 2),     // I16
        26 => (1, 4),     // I32
        27 => (1, 8),     // I64
        28 => (1, 8),     // F64
        29 => (256, 56),  // IQ1_M
        30 => (1, 2),     // BF16
        34 => (256, 54),  // TQ1_0
        35 => (256, 66),  // TQ2_0
        39 => (32, 17),   // MXFP4
        40 => (64, 36),   // NVFP4
        41 => (128, 18),  // Q1_0
        42 => (64, 18),   // Q2_0
        43 => (1, 1),     // F8_E4M3
        143 => (128, 28), // PTQ1_0
        _ => return None,
    })
}

/// Reads the bytes it is given and counts them, so the end of the tensor
/// table is known without seeking, and stops at `MAX_HEADER`.
struct Counting<R> {
    inner: R,
    read: u64,
}

impl<R: BufRead> BufRead for Counting<R> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        let room = usize::try_from(MAX_HEADER.saturating_sub(self.read)).unwrap_or(usize::MAX);
        let buf = self.inner.fill_buf()?;
        if room == 0 && !buf.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "header too long",
            ));
        }
        Ok(&buf[..buf.len().min(room)])
    }

    fn consume(&mut self, amt: usize) {
        self.inner.consume(amt);
        self.read += amt as u64;
    }
}

impl<R: BufRead> Read for Counting<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let room = MAX_HEADER.saturating_sub(self.read);
        let want = buf.len().min(usize::try_from(room).unwrap_or(usize::MAX));
        if want == 0 && !buf.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "header too long",
            ));
        }
        let n = self.inner.read(&mut buf[..want])?;
        self.read += n as u64;
        Ok(n)
    }
}

fn short(e: io::Error) -> Unread {
    match e.kind() {
        io::ErrorKind::UnexpectedEof => Unread::Short,
        io::ErrorKind::InvalidData => Unread::Odd("a header longer than any real one"),
        _ => Unread::Odd("bytes that could not be read"),
    }
}

fn bytes<const N: usize>(r: &mut impl Read) -> Result<[u8; N], Unread> {
    let mut b = [0u8; N];
    r.read_exact(&mut b).map_err(short)?;
    Ok(b)
}

fn u32le(r: &mut impl Read) -> Result<u32, Unread> {
    Ok(u32::from_le_bytes(bytes(r)?))
}

fn u64le(r: &mut impl Read) -> Result<u64, Unread> {
    Ok(u64::from_le_bytes(bytes(r)?))
}

/// Read and drop `n` bytes, without holding them.
/// Step over `n` bytes without copying them: a vocabulary of a hundred
/// thousand strings is a hundred thousand skips.
fn skip(r: &mut impl BufRead, mut n: u64) -> Result<(), Unread> {
    while n > 0 {
        let have = r.fill_buf().map_err(short)?.len();
        if have == 0 {
            return Err(Unread::Short);
        }
        let step = have.min(usize::try_from(n).unwrap_or(usize::MAX));
        r.consume(step);
        n -= step as u64;
    }
    Ok(())
}

fn string_length(r: &mut impl Read, cap: u64) -> Result<u64, Unread> {
    let n = u64le(r)?;
    if n > cap {
        return Err(Unread::Odd("a string longer than any real one"));
    }
    Ok(n)
}

/// The size of a metadata type that is a plain number, 0 for the others.
fn scalar_size(ty: u32) -> u64 {
    match ty {
        0 | 1 | 7 => 1,
        2 | 3 => 2,
        4..=6 => 4,
        10..=12 => 8,
        _ => 0,
    }
}

fn skip_value(r: &mut impl BufRead, ty: u32, in_array: bool) -> Result<(), Unread> {
    match ty {
        8 => {
            let n = string_length(r, MAX_STRING)?;
            skip(r, n)
        }
        9 => {
            if in_array {
                return Err(Unread::Odd("an array in an array"));
            }
            let item = u32le(r)?;
            let count = u64le(r)?;
            if count > MAX_ARRAY {
                return Err(Unread::Odd("an array longer than any real one"));
            }
            match scalar_size(item) {
                0 if item == 8 => (0..count).try_for_each(|_| skip_value(r, 8, true)),
                0 => Err(Unread::Odd("an array of a type that does not exist")),
                size => skip(r, count * size),
            }
        }
        _ if scalar_size(ty) > 0 => skip(r, scalar_size(ty)),
        _ => Err(Unread::Odd("a value of a type that does not exist")),
    }
}

/// A number the metadata holds as an unsigned or signed integer.
fn integer(r: &mut impl BufRead, ty: u32) -> Result<Option<u64>, Unread> {
    Ok(match ty {
        0 => Some(u64::from(bytes::<1>(r)?[0])),
        2 => Some(u64::from(u16::from_le_bytes(bytes(r)?))),
        4 => Some(u64::from(u32le(r)?)),
        10 => Some(u64le(r)?),
        1 | 3 | 5 | 11 | 6 | 7 | 12 => {
            skip(r, scalar_size(ty))?;
            None
        }
        _ => {
            skip_value(r, ty, false)?;
            None
        }
    })
}

/// Read the header of a GGUF file and work out where its data ends.
/// `size` is the size of the whole file; `r` starts at its first byte.
pub fn read_layout(r: impl Read, size: u64) -> Result<Layout, Unread> {
    let mut r = Counting {
        inner: BufReader::with_capacity(1 << 16, r),
        read: 0,
    };
    if &bytes::<4>(&mut r)? != MAGIC {
        return Err(Unread::NotGguf);
    }
    let version = u32le(&mut r)?;
    if !(2..=3).contains(&version) {
        return Err(Unread::Version(version));
    }
    let tensors = u64le(&mut r)?;
    let pairs = u64le(&mut r)?;
    if tensors > MAX_COUNT || pairs > MAX_COUNT {
        return Err(Unread::Odd("more tensors or keys than any real file"));
    }
    let mut alignment = DEFAULT_ALIGNMENT;
    let mut templates: Vec<String> = Vec::new();
    let mut template_not_read = false;
    for _ in 0..pairs {
        let key = string_length(&mut r, MAX_KEY)?;
        let mut name = vec![0u8; usize::try_from(key).unwrap_or(0)];
        r.read_exact(&mut name).map_err(short)?;
        let ty = u32le(&mut r)?;
        match name.as_slice() {
            b"general.alignment" => {
                if let Some(a) = integer(&mut r, ty)? {
                    alignment = a;
                }
            }
            key if ty == 8 && key.starts_with(b"tokenizer.chat_template") => {
                let n = string_length(&mut r, MAX_STRING)?;
                let held: usize = templates.iter().map(String::len).sum();
                if n <= MAX_TEMPLATE && held < MAX_TEMPLATES {
                    let mut text = vec![0u8; usize::try_from(n).unwrap_or(0)];
                    r.read_exact(&mut text).map_err(short)?;
                    templates.push(String::from_utf8_lossy(&text).into_owned());
                } else {
                    skip(&mut r, n)?;
                    template_not_read = true;
                }
            }
            _ => skip_value(&mut r, ty, false)?,
        }
    }
    if alignment < 8 || !alignment.is_multiple_of(8) || alignment > (1 << 20) {
        return Err(Unread::Odd("an alignment no real file has"));
    }
    let mut spans = Vec::new();
    let mut unknown_types = Vec::new();
    for _ in 0..tensors {
        let name = string_length(&mut r, MAX_KEY)?;
        skip(&mut r, name)?;
        let dimensions = u32le(&mut r)?;
        if dimensions == 0 || dimensions > MAX_DIMENSIONS {
            return Err(Unread::Odd(
                "a tensor with a number of dimensions no real one has",
            ));
        }
        let mut dims = Vec::with_capacity(dimensions as usize);
        for _ in 0..dimensions {
            dims.push(u64le(&mut r)?);
        }
        let ty = u32le(&mut r)?;
        let offset = u64le(&mut r)?;
        let Some((elements, per_block)) = block(ty) else {
            unknown_types.push(ty);
            continue;
        };
        if dims[0] % elements != 0 {
            return Err(Unread::Odd("a row that is not a whole number of blocks"));
        }
        let mut n = u128::from(dims[0] / elements) * u128::from(per_block);
        for d in &dims[1..] {
            n = n.saturating_mul(u128::from(*d));
        }
        let end = u64::try_from(n)
            .ok()
            .and_then(|n| n.checked_add(offset))
            .ok_or(Unread::Odd("a tensor larger than any file"))?;
        spans.push([offset, end]);
    }
    let data_start = r
        .read
        .checked_next_multiple_of(alignment)
        .ok_or(Unread::Odd("a header longer than any real one"))?;
    let (tensors_end, between) = super::covered(spans, alignment);
    unknown_types.sort_unstable();
    unknown_types.dedup();
    Ok(Layout {
        size,
        data_start,
        tensors_end,
        alignment,
        tensors,
        unknown_types,
        between,
        templates,
        template_not_read,
    })
}

/// What the layout says about the file called `file`.
pub fn findings(layout: &Layout, file: &str) -> Vec<Finding> {
    let found = |level, kind, amount| Finding {
        name: String::new(),
        level,
        kind,
        file: file.to_string(),
        amount,
    };
    if let Some(first) = layout.unknown_types.first() {
        return vec![found(
            Level::Caution,
            Kind::UnknownTensorType,
            u64::from(*first),
        )];
    }
    let Some(expected) = layout.data_start.checked_add(layout.tensors_end) else {
        return vec![found(Level::Caution, Kind::HeaderNotUnderstood, 0)];
    };
    let mut all = match layout.size.checked_sub(expected) {
        None => vec![found(
            Level::Caution,
            Kind::EndsInsideTheTensors,
            expected - layout.size,
        )],
        Some(extra) if extra >= layout.alignment => {
            vec![found(Level::Forbidden, Kind::BytesAfterTensors, extra)]
        }
        // The file states its own alignment, so a large one is room too.
        Some(extra) if extra >= PADDING => {
            vec![found(Level::Caution, Kind::BytesAfterTensors, extra)]
        }
        Some(_) => Vec::new(),
    };
    if layout.between > 0 {
        all.push(found(
            Level::Forbidden,
            Kind::BytesBetweenTensors,
            layout.between,
        ));
    }
    all
}

/// What not being able to read a header means for the file.
fn unread(why: &Unread, file: &str) -> Finding {
    let (level, kind) = match why {
        Unread::NotGguf => (Level::Forbidden, Kind::NotTheFormatItIsNamedAs),
        _ => (Level::Caution, Kind::HeaderNotUnderstood),
    };
    Finding {
        name: String::new(),
        level,
        kind,
        file: file.to_string(),
        amount: 0,
    }
}

/// Judge a file from the start of it that has already been fetched (the
/// first bytes of a ranged download, or of a file on disk). `size` is the
/// whole file's. When the prefix ends inside the header and is not the
/// whole file, more is needed.
pub fn judge_prefix(prefix: &[u8], size: u64, file: &str) -> Judged {
    match read_layout(prefix, size) {
        Ok(layout) => Judged::Findings(findings(&layout, file), Some(layout)),
        Err(Unread::Short) if (prefix.len() as u64) < size => Judged::NeedMore,
        Err(why) => Judged::Findings(vec![unread(&why, file)], None),
    }
}

/// Judge a GGUF file on disk, reading only its header.
pub fn judge_file(path: &Path, file: &str) -> io::Result<(Vec<Finding>, Option<Layout>)> {
    let size = std::fs::metadata(path)?.len();
    let reader = File::open(path)?;
    Ok(match read_layout(reader, size) {
        Ok(layout) => (findings(&layout, file), Some(layout)),
        Err(why) => (vec![unread(&why, file)], None),
    })
}

#[cfg(test)]
mod tests;
