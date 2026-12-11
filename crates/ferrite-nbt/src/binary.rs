//! Bounded Java Edition binary NBT encoding and decoding.
use crate::{Compound, List, Tag};
use std::io::{Read, Write};

const MAX_BYTES: usize = 64 * 1024 * 1024;
const MAX_DEPTH: usize = 512;
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid NBT: {0}")]
    Invalid(&'static str),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}
type Result<T> = std::result::Result<T, Error>;

pub fn read_named(bytes: &[u8]) -> Result<(String, Tag)> {
    let mut r = Reader::new(bytes)?;
    let id = r.byte()?;
    let name = r.string()?;
    let tag = r.tag(id, 0)?;
    if r.pos != bytes.len() {
        return Err(Error::Invalid("trailing data"));
    }
    Ok((name, tag))
}
pub fn read_network(bytes: &[u8]) -> Result<Tag> {
    let mut r = Reader::new(bytes)?;
    let id = r.byte()?;
    let tag = r.tag(id, 0)?;
    if r.pos != bytes.len() {
        return Err(Error::Invalid("trailing data"));
    }
    Ok(tag)
}
/// Reads one nameless network tag from the front of `bytes` and reports how many bytes it used.
pub fn read_network_prefix(bytes: &[u8]) -> Result<(Tag, usize)> {
    let mut r = Reader::new(bytes)?;
    let id = r.byte()?;
    let tag = r.tag(id, 0)?;
    Ok((tag, r.pos))
}
pub fn write_named(name: &str, tag: &Tag) -> Result<Vec<u8>> {
    let mut w = Vec::with_capacity(256);
    w.push(tag.id());
    write_string(&mut w, name)?;
    write_tag(&mut w, tag, 0)?;
    Ok(w)
}
pub fn write_network(tag: &Tag) -> Result<Vec<u8>> {
    let mut w = vec![tag.id()];
    write_tag(&mut w, tag, 0)?;
    Ok(w)
}
/// Encodes a nameless network `TAG_Compound` straight into `out`, omitting any top-level keys in `skip`.
pub fn write_network_compound_into_skipping(
    out: &mut Vec<u8>,
    compound: &Compound,
    skip: &[&str],
) -> Result<()> {
    out.push(10);
    for (name, value) in compound {
        if skip.contains(&name.as_str()) {
            continue;
        }
        out.push(value.id());
        write_string(out, name)?;
        write_tag(out, value, 1)?;
    }
    out.push(0);
    if out.len() > MAX_BYTES {
        return Err(Error::Invalid("size limit"));
    }
    Ok(())
}
#[derive(Debug, Clone, Copy)]
pub enum Compression {
    None,
    Gzip,
    Zlib,
}
thread_local! {
    static ZLIB_COMPRESS: std::cell::RefCell<libdeflater::Compressor> =
        std::cell::RefCell::new(libdeflater::Compressor::new(
            libdeflater::CompressionLvl::default(),
        ));
    static ZLIB_DECOMPRESS: std::cell::RefCell<libdeflater::Decompressor> =
        std::cell::RefCell::new(libdeflater::Decompressor::new());
}

/// Zlib-compresses `bytes` with this thread's reusable `libdeflater` compressor (~1.6x faster
/// than `flate2` on Anvil chunk payloads).
pub fn zlib_compress(bytes: &[u8]) -> std::io::Result<Vec<u8>> {
    ZLIB_COMPRESS.with(|cell| {
        let mut comp = cell.borrow_mut();
        let max = comp.zlib_compress_bound(bytes.len());
        let mut out = vec![0u8; max];
        let written = comp
            .zlib_compress(bytes, &mut out)
            .map_err(|e| std::io::Error::other(format!("zlib compress failed: {e:?}")))?;
        out.truncate(written);
        Ok(out)
    })
}

/// Inflates a zlib stream with this thread's reusable `libdeflater` decompressor (~2.05x faster
/// than `flate2` on Anvil chunk payloads). Output past `limit` bytes stops the inflate and is
/// returned truncated to `limit + 1` bytes, so the caller can reject it without ever holding
/// more than a bounded amount (the `take(limit + 1)` contract).
/// `size_hint` is the expected output size, used for the first allocation. Bytes after the end
/// of the stream are ignored; a stream that ends early is an `UnexpectedEof` error.
pub fn zlib_decompress(bytes: &[u8], limit: usize, size_hint: usize) -> std::io::Result<Vec<u8>> {
    if bytes.len() < 2 {
        return Err(std::io::ErrorKind::UnexpectedEof.into());
    }
    ZLIB_DECOMPRESS.with(|cell| {
        let mut decomp = cell.borrow_mut();
        let max_len = limit.saturating_add(1);
        let mut cap = size_hint
            .max(bytes.len().saturating_mul(2))
            .clamp(256, max_len);
        loop {
            let mut out = vec![0u8; cap];
            match decomp.zlib_decompress(bytes, &mut out) {
                Ok(written) => {
                    out.truncate(written);
                    return Ok(out);
                }
                Err(libdeflater::DecompressionError::InsufficientSpace) => {
                    if cap >= max_len {
                        // Output exceeds `limit`; return `limit + 1` bytes to match the `take` contract.
                        return Ok(out);
                    }
                    cap = cap.saturating_mul(2).min(max_len);
                }
                Err(libdeflater::DecompressionError::BadData) => {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "invalid zlib stream",
                    ));
                }
            }
        }
    })
}

pub fn read_compressed(bytes: &[u8], compression: Compression) -> Result<(String, Tag)> {
    let hint = bytes.len().saturating_mul(2).min(MAX_BYTES);
    let out = match compression {
        Compression::Zlib => zlib_decompress(bytes, MAX_BYTES, hint)?,
        Compression::None | Compression::Gzip => {
            let source: Box<dyn Read + '_> = match compression {
                Compression::Gzip => Box::new(flate2::read::GzDecoder::new(bytes)),
                _ => Box::new(bytes),
            };
            let mut out = Vec::with_capacity(hint);
            source.take((MAX_BYTES + 1) as u64).read_to_end(&mut out)?;
            out
        }
    };
    read_named(&out)
}
pub fn write_compressed(name: &str, tag: &Tag, compression: Compression) -> Result<Vec<u8>> {
    let bytes = write_named(name, tag)?;
    match compression {
        Compression::None => Ok(bytes),
        Compression::Gzip => {
            let cap = (bytes.len() / 2).saturating_add(64);
            let mut w = flate2::write::GzEncoder::new(
                Vec::with_capacity(cap),
                flate2::Compression::default(),
            );
            w.write_all(&bytes)?;
            Ok(w.finish()?)
        }
        Compression::Zlib => Ok(zlib_compress(&bytes)?),
    }
}
struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
    remaining_tags: usize,
}
impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Result<Self> {
        if bytes.len() > MAX_BYTES {
            return Err(Error::Invalid("size limit"));
        }
        Ok(Self {
            bytes,
            pos: 0,
            remaining_tags: 1_000_000,
        })
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self
            .pos
            .checked_add(n)
            .ok_or(Error::Invalid("size overflow"))?;
        let b = self
            .bytes
            .get(self.pos..end)
            .ok_or(Error::Invalid("truncated"))?;
        self.pos = end;
        Ok(b)
    }
    fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn number<const N: usize>(&mut self) -> Result<[u8; N]> {
        self.take(N)?
            .try_into()
            .map_err(|_| Error::Invalid("truncated"))
    }
    fn len(&mut self) -> Result<usize> {
        let n = i32::from_be_bytes(self.number()?);
        if n < 0 || n as usize > self.bytes.len() - self.pos {
            return Err(Error::Invalid("invalid length"));
        }
        Ok(n as usize)
    }
    fn string(&mut self) -> Result<String> {
        let n = u16::from_be_bytes(self.number()?) as usize;
        decode_mutf8(self.take(n)?)
    }
    fn tag(&mut self, id: u8, depth: usize) -> Result<Tag> {
        if depth > MAX_DEPTH {
            return Err(Error::Invalid("depth limit"));
        }
        if self.remaining_tags == 0 {
            return Err(Error::Invalid("tag count limit"));
        }
        self.remaining_tags -= 1;
        Ok(match id {
            1 => Tag::Byte(self.byte()? as i8),
            2 => Tag::Short(i16::from_be_bytes(self.number()?)),
            3 => Tag::Int(i32::from_be_bytes(self.number()?)),
            4 => Tag::Long(i64::from_be_bytes(self.number()?)),
            5 => Tag::Float(f32::from_be_bytes(self.number()?)),
            6 => Tag::Double(f64::from_be_bytes(self.number()?)),
            7 => {
                let n = self.len()?;
                Tag::ByteArray(self.take(n)?.iter().map(|b| *b as i8).collect())
            }
            8 => Tag::String(self.string()?),
            9 => {
                let kind = self.byte()?;
                let n = self.len()?;
                Tag::List(self.list(kind, n, depth + 1)?)
            }
            10 => {
                let mut c = Compound::new();
                loop {
                    let kind = self.byte()?;
                    if kind == 0 {
                        break;
                    }
                    let name = self.string()?;
                    let value = self.tag(kind, depth + 1)?;
                    c.insert(name, value);
                }
                Tag::Compound(c)
            }
            11 => {
                let n = self.len()?;
                let byte_len = n.checked_mul(4).ok_or(Error::Invalid("truncated array"))?;
                if byte_len > self.bytes.len() - self.pos {
                    return Err(Error::Invalid("truncated array"));
                }
                let raw = &self.bytes[self.pos..self.pos + byte_len];
                self.pos += byte_len;
                let a: Vec<i32> = raw
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|b| i32::from_be_bytes(*b))
                    .collect();
                Tag::IntArray(a)
            }
            12 => {
                let n = self.len()?;
                let byte_len = n.checked_mul(8).ok_or(Error::Invalid("truncated array"))?;
                if byte_len > self.bytes.len() - self.pos {
                    return Err(Error::Invalid("truncated array"));
                }
                let raw = &self.bytes[self.pos..self.pos + byte_len];
                self.pos += byte_len;
                let a: Vec<i64> = raw
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .map(|b| i64::from_be_bytes(*b))
                    .collect();
                Tag::LongArray(a)
            }
            _ => return Err(Error::Invalid("invalid tag id")),
        })
    }
    fn list(&mut self, id: u8, n: usize, depth: usize) -> Result<List> {
        if n > self.remaining_tags {
            return Err(Error::Invalid("tag count limit"));
        }
        macro_rules! collect {
            ($tag:ident, $list:ident) => {{
                let mut v = Vec::with_capacity(n);
                for _ in 0..n {
                    if let Tag::$tag(x) = self.tag(id, depth)? {
                        v.push(x);
                    } else {
                        unreachable!()
                    }
                }
                List::$list(v)
            }};
        }
        Ok(match id {
            0 if n == 0 => List::End,
            1 => collect!(Byte, Byte),
            2 => collect!(Short, Short),
            3 => collect!(Int, Int),
            4 => collect!(Long, Long),
            5 => collect!(Float, Float),
            6 => collect!(Double, Double),
            7 => collect!(ByteArray, ByteArray),
            8 => collect!(String, String),
            9 => collect!(List, List),
            10 => collect!(Compound, Compound),
            11 => collect!(IntArray, IntArray),
            12 => collect!(LongArray, LongArray),
            _ => return Err(Error::Invalid("invalid list type")),
        })
    }
}
fn decode_mutf8(bytes: &[u8]) -> Result<String> {
    // Fast path: pure non-null ASCII is valid UTF-8 and valid MUTF-8 without UTF-16 transcoding.
    if bytes.iter().all(|&b| (1..=0x7f).contains(&b)) {
        return Ok(std::str::from_utf8(bytes)
            .expect("verified ASCII bytes")
            .to_owned());
    }
    let mut units = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let a = bytes[i];
        let (u, n) = if (1..=0x7f).contains(&a) {
            (u16::from(a), 1)
        } else if a & 0xe0 == 0xc0 && i + 1 < bytes.len() && bytes[i + 1] & 0xc0 == 0x80 {
            let u = (u16::from(a & 31) << 6) | u16::from(bytes[i + 1] & 63);
            if u != 0 && u < 0x80 {
                return Err(Error::Invalid("overlong string"));
            }
            (u, 2)
        } else if a & 0xf0 == 0xe0
            && i + 2 < bytes.len()
            && bytes[i + 1] & 0xc0 == 0x80
            && bytes[i + 2] & 0xc0 == 0x80
        {
            let u = (u16::from(a & 15) << 12)
                | (u16::from(bytes[i + 1] & 63) << 6)
                | u16::from(bytes[i + 2] & 63);
            if u < 0x800 {
                return Err(Error::Invalid("overlong string"));
            }
            (u, 3)
        } else {
            return Err(Error::Invalid("invalid modified UTF-8"));
        };
        units.push(u);
        i += n;
    }
    String::from_utf16(&units).map_err(|_| Error::Invalid("invalid surrogate"))
}
fn write_string(out: &mut Vec<u8>, s: &str) -> Result<()> {
    // Fast path: non-null ASCII strings encode identically in UTF-8 and MUTF-8 with zero allocation.
    if s.bytes().all(|b| (1..=0x7f).contains(&b)) {
        let n = u16::try_from(s.len()).map_err(|_| Error::Invalid("string too long"))?;
        out.extend_from_slice(&n.to_be_bytes());
        out.extend_from_slice(s.as_bytes());
        return Ok(());
    }
    let len_pos = out.len();
    out.extend_from_slice(&[0, 0]);
    for u in s.encode_utf16() {
        if u != 0 && u <= 0x7f {
            out.push(u as u8);
        } else if u <= 0x7ff {
            out.push(0xc0 | (u >> 6) as u8);
            out.push(0x80 | (u & 63) as u8);
        } else {
            out.push(0xe0 | (u >> 12) as u8);
            out.push(0x80 | ((u >> 6) & 63) as u8);
            out.push(0x80 | (u & 63) as u8);
        }
    }
    let byte_len = out.len() - len_pos - 2;
    let Ok(n) = u16::try_from(byte_len) else {
        out.truncate(len_pos);
        return Err(Error::Invalid("string too long"));
    };
    let be = n.to_be_bytes();
    out[len_pos] = be[0];
    out[len_pos + 1] = be[1];
    Ok(())
}
/// Appends a length-prefixed modified-UTF-8 string, exactly as a compound key or `TAG_String`
/// payload is written by [`write_named`].
pub fn write_string_into(out: &mut Vec<u8>, s: &str) -> Result<()> {
    write_string(out, s)
}
/// Appends the payload of `tag` (no id, no name) as [`write_named`] would at nesting `depth`
/// (a compound's direct children are at `depth + 1`; the root value is at depth 0).
pub fn write_tag_into(out: &mut Vec<u8>, tag: &Tag, depth: usize) -> Result<()> {
    write_tag(out, tag, depth)
}
/// Largest encoded size [`write_named`] accepts.
pub const MAX_ENCODED_BYTES: usize = MAX_BYTES;
fn write_len(out: &mut Vec<u8>, n: usize) -> Result<()> {
    let n = i32::try_from(n).map_err(|_| Error::Invalid("array too long"))?;
    out.extend_from_slice(&n.to_be_bytes());
    Ok(())
}
fn write_byte_array(out: &mut Vec<u8>, v: &[i8]) -> Result<()> {
    write_len(out, v.len())?;
    if out.len().saturating_add(v.len()) > MAX_BYTES {
        return Err(Error::Invalid("size limit"));
    }
    // SAFETY: `i8` and `u8` have identical size (1), alignment (1), and bit validity.
    let bytes = unsafe { std::slice::from_raw_parts(v.as_ptr().cast::<u8>(), v.len()) };
    out.extend_from_slice(bytes);
    Ok(())
}
fn write_int_array(out: &mut Vec<u8>, v: &[i32]) -> Result<()> {
    write_len(out, v.len())?;
    let byte_len = v.len().checked_mul(4).ok_or(Error::Invalid("size limit"))?;
    if out.len().saturating_add(byte_len) > MAX_BYTES {
        return Err(Error::Invalid("size limit"));
    }
    out.reserve(byte_len);
    let start = out.len();
    let spare = &mut out.spare_capacity_mut()[..byte_len];
    for (dst, &x) in spare.as_chunks_mut::<4>().0.iter_mut().zip(v) {
        let be = x.to_be_bytes();
        dst[0].write(be[0]);
        dst[1].write(be[1]);
        dst[2].write(be[2]);
        dst[3].write(be[3]);
    }
    // SAFETY: `reserve(byte_len)` succeeded and all `byte_len` bytes in `spare` were initialized.
    unsafe {
        out.set_len(start + byte_len);
    }
    Ok(())
}
fn write_long_array(out: &mut Vec<u8>, v: &[i64]) -> Result<()> {
    write_len(out, v.len())?;
    let byte_len = v.len().checked_mul(8).ok_or(Error::Invalid("size limit"))?;
    if out.len().saturating_add(byte_len) > MAX_BYTES {
        return Err(Error::Invalid("size limit"));
    }
    out.reserve(byte_len);
    let start = out.len();
    let spare = &mut out.spare_capacity_mut()[..byte_len];
    for (dst, &x) in spare.as_chunks_mut::<8>().0.iter_mut().zip(v) {
        let be = x.to_be_bytes();
        dst[0].write(be[0]);
        dst[1].write(be[1]);
        dst[2].write(be[2]);
        dst[3].write(be[3]);
        dst[4].write(be[4]);
        dst[5].write(be[5]);
        dst[6].write(be[6]);
        dst[7].write(be[7]);
    }
    // SAFETY: `reserve(byte_len)` succeeded and all `byte_len` bytes in `spare` were initialized.
    unsafe {
        out.set_len(start + byte_len);
    }
    Ok(())
}
fn write_compound(out: &mut Vec<u8>, v: &Compound, depth: usize) -> Result<()> {
    if depth > MAX_DEPTH || out.len() > MAX_BYTES {
        return Err(Error::Invalid("size or depth limit"));
    }
    for (name, value) in v {
        out.push(value.id());
        write_string(out, name)?;
        write_tag(out, value, depth + 1)?;
    }
    out.push(0);
    if out.len() > MAX_BYTES {
        return Err(Error::Invalid("size limit"));
    }
    Ok(())
}
fn write_tag(out: &mut Vec<u8>, tag: &Tag, depth: usize) -> Result<()> {
    if depth > MAX_DEPTH || out.len() > MAX_BYTES {
        return Err(Error::Invalid("size or depth limit"));
    }
    match tag {
        Tag::Byte(v) => out.push(*v as u8),
        Tag::Short(v) => out.extend_from_slice(&v.to_be_bytes()),
        Tag::Int(v) => out.extend_from_slice(&v.to_be_bytes()),
        Tag::Long(v) => out.extend_from_slice(&v.to_be_bytes()),
        Tag::Float(v) => out.extend_from_slice(&v.to_be_bytes()),
        Tag::Double(v) => out.extend_from_slice(&v.to_be_bytes()),
        Tag::String(v) => write_string(out, v)?,
        Tag::ByteArray(v) => write_byte_array(out, v)?,
        Tag::IntArray(v) => write_int_array(out, v)?,
        Tag::LongArray(v) => write_long_array(out, v)?,
        Tag::Compound(v) => write_compound(out, v, depth)?,
        Tag::List(v) => write_list(out, v, depth + 1)?,
    }
    if out.len() > MAX_BYTES {
        return Err(Error::Invalid("size limit"));
    }
    Ok(())
}
fn check_list_header(out: &mut Vec<u8>, len: usize, elem_bytes: usize, depth: usize) -> Result<()> {
    if !len.is_multiple_of(1) {
        unreachable!();
    }
    if len > 0 && (depth > MAX_DEPTH || out.len() > MAX_BYTES) {
        return Err(Error::Invalid("size or depth limit"));
    }
    if elem_bytes > 0 {
        let byte_len = len
            .checked_mul(elem_bytes)
            .ok_or(Error::Invalid("size limit"))?;
        if out.len().saturating_add(byte_len) > MAX_BYTES {
            return Err(Error::Invalid("size limit"));
        }
        out.reserve(byte_len);
    }
    Ok(())
}
fn write_list(out: &mut Vec<u8>, list: &List, depth: usize) -> Result<()> {
    match list {
        List::End => {
            out.push(0);
            write_len(out, 0)?;
        }
        List::Byte(v) => {
            out.push(1);
            write_len(out, v.len())?;
            check_list_header(out, v.len(), 1, depth)?;
            // SAFETY: `i8` and `u8` have identical size (1), alignment (1), and bit validity.
            let bytes = unsafe { std::slice::from_raw_parts(v.as_ptr().cast::<u8>(), v.len()) };
            out.extend_from_slice(bytes);
        }
        List::Short(v) => {
            out.push(2);
            write_len(out, v.len())?;
            check_list_header(out, v.len(), 2, depth)?;
            for &x in v {
                out.extend_from_slice(&x.to_be_bytes());
            }
        }
        List::Int(v) => {
            out.push(3);
            write_len(out, v.len())?;
            check_list_header(out, v.len(), 4, depth)?;
            for &x in v {
                out.extend_from_slice(&x.to_be_bytes());
            }
        }
        List::Long(v) => {
            out.push(4);
            write_len(out, v.len())?;
            check_list_header(out, v.len(), 8, depth)?;
            for &x in v {
                out.extend_from_slice(&x.to_be_bytes());
            }
        }
        List::Float(v) => {
            out.push(5);
            write_len(out, v.len())?;
            check_list_header(out, v.len(), 4, depth)?;
            for &x in v {
                out.extend_from_slice(&x.to_be_bytes());
            }
        }
        List::Double(v) => {
            out.push(6);
            write_len(out, v.len())?;
            check_list_header(out, v.len(), 8, depth)?;
            for &x in v {
                out.extend_from_slice(&x.to_be_bytes());
            }
        }
        List::ByteArray(v) => {
            out.push(7);
            write_len(out, v.len())?;
            check_list_header(out, v.len(), 0, depth)?;
            for arr in v {
                write_byte_array(out, arr)?;
            }
        }
        List::String(v) => {
            out.push(8);
            write_len(out, v.len())?;
            check_list_header(out, v.len(), 0, depth)?;
            for s in v {
                if out.len() > MAX_BYTES {
                    return Err(Error::Invalid("size or depth limit"));
                }
                write_string(out, s)?;
                if out.len() > MAX_BYTES {
                    return Err(Error::Invalid("size limit"));
                }
            }
        }
        List::List(v) => {
            out.push(9);
            write_len(out, v.len())?;
            check_list_header(out, v.len(), 0, depth)?;
            for sub in v {
                if out.len() > MAX_BYTES {
                    return Err(Error::Invalid("size or depth limit"));
                }
                write_list(out, sub, depth + 1)?;
                if out.len() > MAX_BYTES {
                    return Err(Error::Invalid("size limit"));
                }
            }
        }
        List::Compound(v) => {
            out.push(10);
            write_len(out, v.len())?;
            for c in v {
                write_compound(out, c, depth)?;
            }
        }
        List::IntArray(v) => {
            out.push(11);
            write_len(out, v.len())?;
            check_list_header(out, v.len(), 0, depth)?;
            for arr in v {
                write_int_array(out, arr)?;
            }
        }
        List::LongArray(v) => {
            out.push(12);
            write_len(out, v.len())?;
            check_list_header(out, v.len(), 0, depth)?;
            for arr in v {
                write_long_array(out, arr)?;
            }
        }
    }
    Ok(())
}

/// [PATCH NOTE: ZERO-COPY-NBT] Borrowed zero-copy NBT view (`simdnbt`-style) that scans Java
/// binary NBT directly over `&'a [u8]` with zero `String`, `BTreeMap`, or array heap allocations.
#[derive(Debug, Clone)]
pub enum TagRef<'a> {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(&'a [u8]),
    String(std::borrow::Cow<'a, str>),
    List {
        elem_id: u8,
        len: usize,
        raw: &'a [u8],
    },
    Compound(CompoundRef<'a>),
    IntArray(&'a [u8]),
    LongArray(&'a [u8]),
}

impl<'a> TagRef<'a> {
    #[inline]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            TagRef::String(s) => Some(s.as_ref()),
            _ => None,
        }
    }
    /// Iterates elements lazily when `self` is [`TagRef::List`].
    pub fn list_iter(self) -> Option<ListRefIter<'a>> {
        let TagRef::List { elem_id, len, raw } = self else {
            return None;
        };
        Some(ListRefIter {
            elem_id,
            remaining: len,
            cur: ZeroCopyReader {
                bytes: raw,
                pos: 0,
                remaining_tags: MAX_TAGS,
            },
        })
    }

    /// Zero-allocation big-endian `i64` iterator when `self` is [`TagRef::LongArray`].
    pub fn long_array_iter(self) -> Option<impl Iterator<Item = i64> + 'a> {
        let TagRef::LongArray(raw) = self else {
            return None;
        };
        Some(
            raw.as_chunks::<8>()
                .0
                .iter()
                .map(|c| i64::from_be_bytes(*c)),
        )
    }

    /// Zero-allocation big-endian `i32` iterator when `self` is [`TagRef::IntArray`].
    pub fn int_array_iter(self) -> Option<impl Iterator<Item = i32> + 'a> {
        let TagRef::IntArray(raw) = self else {
            return None;
        };
        Some(
            raw.as_chunks::<4>()
                .0
                .iter()
                .map(|c| i32::from_be_bytes(*c)),
        )
    }

    /// Materializes this borrowed node (and any children) into an owned [`Tag`].
    pub fn to_owned(self) -> Result<Tag> {
        Ok(match self {
            TagRef::Byte(v) => Tag::Byte(v),
            TagRef::Short(v) => Tag::Short(v),
            TagRef::Int(v) => Tag::Int(v),
            TagRef::Long(v) => Tag::Long(v),
            TagRef::Float(v) => Tag::Float(v),
            TagRef::Double(v) => Tag::Double(v),
            TagRef::ByteArray(raw) => Tag::ByteArray(raw.iter().map(|&b| b as i8).collect()),
            TagRef::String(s) => Tag::String(s.into_owned()),
            TagRef::List { elem_id, len, raw } => {
                let mut cur = ZeroCopyReader {
                    bytes: raw,
                    pos: 0,
                    remaining_tags: MAX_TAGS,
                };
                macro_rules! collect_ref {
                    ($variant:ident, $extract:expr) => {{
                        let mut out = Vec::with_capacity(len.min(1024));
                        for _ in 0..len {
                            let v = cur.tag_ref(elem_id, 0)?;
                            out.push($extract(v)?);
                        }
                        List::$variant(out)
                    }};
                }
                Tag::List(match elem_id {
                    0 => {
                        if len != 0 {
                            return Err(Error::Invalid("non-empty end list"));
                        }
                        List::End
                    }
                    1 => collect_ref!(Byte, |v| match v {
                        TagRef::Byte(x) => Ok(x),
                        _ => Err(Error::Invalid("list mismatch")),
                    }),
                    2 => collect_ref!(Short, |v| match v {
                        TagRef::Short(x) => Ok(x),
                        _ => Err(Error::Invalid("list mismatch")),
                    }),
                    3 => collect_ref!(Int, |v| match v {
                        TagRef::Int(x) => Ok(x),
                        _ => Err(Error::Invalid("list mismatch")),
                    }),
                    4 => collect_ref!(Long, |v| match v {
                        TagRef::Long(x) => Ok(x),
                        _ => Err(Error::Invalid("list mismatch")),
                    }),
                    5 => collect_ref!(Float, |v| match v {
                        TagRef::Float(x) => Ok(x),
                        _ => Err(Error::Invalid("list mismatch")),
                    }),
                    6 => collect_ref!(Double, |v| match v {
                        TagRef::Double(x) => Ok(x),
                        _ => Err(Error::Invalid("list mismatch")),
                    }),
                    7 => collect_ref!(ByteArray, |v| match v {
                        TagRef::ByteArray(raw) => Ok(raw.iter().map(|&b| b as i8).collect()),
                        _ => Err(Error::Invalid("list mismatch")),
                    }),
                    8 => collect_ref!(String, |v| match v {
                        TagRef::String(s) => Ok(s.into_owned()),
                        _ => Err(Error::Invalid("list mismatch")),
                    }),
                    9 => collect_ref!(List, |v: TagRef<'_>| match v.to_owned()? {
                        Tag::List(l) => Ok(l),
                        _ => Err(Error::Invalid("list mismatch")),
                    }),
                    10 => collect_ref!(Compound, |v| match v {
                        TagRef::Compound(c) => c.to_owned(),
                        _ => Err(Error::Invalid("list mismatch")),
                    }),
                    11 => collect_ref!(IntArray, |v| match v {
                        TagRef::IntArray(raw) => Ok(raw
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .map(|c| i32::from_be_bytes(*c))
                            .collect()),
                        _ => Err(Error::Invalid("list mismatch")),
                    }),
                    12 => collect_ref!(LongArray, |v| match v {
                        TagRef::LongArray(raw) => Ok(raw
                            .as_chunks::<8>()
                            .0
                            .iter()
                            .map(|c| i64::from_be_bytes(*c))
                            .collect()),
                        _ => Err(Error::Invalid("list mismatch")),
                    }),
                    _ => return Err(Error::Invalid("invalid list type")),
                })
            }
            TagRef::Compound(c) => Tag::Compound(c.to_owned()?),
            TagRef::IntArray(raw) => Tag::IntArray(
                raw.as_chunks::<4>()
                    .0
                    .iter()
                    .map(|c| i32::from_be_bytes(*c))
                    .collect(),
            ),
            TagRef::LongArray(raw) => Tag::LongArray(
                raw.as_chunks::<8>()
                    .0
                    .iter()
                    .map(|c| i64::from_be_bytes(*c))
                    .collect(),
            ),
        })
    }
}

pub struct ListRefIter<'a> {
    elem_id: u8,
    remaining: usize,
    cur: ZeroCopyReader<'a>,
}

impl<'a> Iterator for ListRefIter<'a> {
    type Item = TagRef<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.remaining == 0 {
            return None;
        }
        self.remaining -= 1;
        self.cur.tag_ref(self.elem_id, 0).ok()
    }
}

/// Zero-copy borrowed view over the body of a `TAG_Compound` (up to its terminating `TAG_End`).
#[derive(Debug, Clone, Copy)]
pub struct CompoundRef<'a> {
    raw: &'a [u8],
}

impl<'a> CompoundRef<'a> {
    /// Looks up `key` by scanning the raw NBT slice without allocating any `String` or `BTreeMap`.
    pub fn get(&self, key: &str) -> Option<TagRef<'a>> {
        let mut cur = ZeroCopyReader {
            bytes: self.raw,
            pos: 0,
            remaining_tags: MAX_TAGS,
        };
        while cur.pos < cur.bytes.len() {
            let id = cur.u8().ok()?;
            if id == 0 {
                break;
            }
            let name = cur.str_cow().ok()?;
            let val = cur.tag_ref(id, 0).ok()?;
            if name == key {
                return Some(val);
            }
        }
        None
    }

    /// Iterates `(name, TagRef)` pairs lazily over the raw compound slice.
    pub fn iter(&self) -> CompoundRefIter<'a> {
        CompoundRefIter {
            cur: ZeroCopyReader {
                bytes: self.raw,
                pos: 0,
                remaining_tags: MAX_TAGS,
            },
        }
    }

    /// Materializes this borrowed compound (and any nested fields) into an owned [`Compound`].
    pub fn to_owned(&self) -> Result<Compound> {
        let mut out = Compound::new();
        let mut cur = ZeroCopyReader {
            bytes: self.raw,
            pos: 0,
            remaining_tags: MAX_TAGS,
        };
        while cur.pos < cur.bytes.len() {
            let id = cur.u8()?;
            if id == 0 {
                break;
            }
            let name = cur.str_cow()?;
            let val = cur.tag_ref(id, 0)?;
            out.insert(name.into_owned(), val.to_owned()?);
        }
        Ok(out)
    }
}

pub struct CompoundRefIter<'a> {
    cur: ZeroCopyReader<'a>,
}

impl<'a> Iterator for CompoundRefIter<'a> {
    type Item = (std::borrow::Cow<'a, str>, TagRef<'a>);

    fn next(&mut self) -> Option<Self::Item> {
        if self.cur.pos >= self.cur.bytes.len() {
            return None;
        }
        let id = self.cur.u8().ok()?;
        if id == 0 {
            self.cur.pos = self.cur.bytes.len();
            return None;
        }
        let name = self.cur.str_cow().ok()?;
        let val = self.cur.tag_ref(id, 0).ok()?;
        Some((name, val))
    }
}

const MAX_TAGS: usize = 1_000_000;

struct ZeroCopyReader<'a> {
    bytes: &'a [u8],
    pos: usize,
    remaining_tags: usize,
}

impl<'a> ZeroCopyReader<'a> {
    #[inline]
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(n).ok_or(Error::Invalid("overflow"))?;
        if end > self.bytes.len() {
            return Err(Error::Invalid("unexpected EOF"));
        }
        let slice = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(slice)
    }
    #[inline]
    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    #[inline]
    fn i16(&mut self) -> Result<i16> {
        Ok(i16::from_be_bytes(self.take(2)?.try_into().unwrap()))
    }
    #[inline]
    fn i32(&mut self) -> Result<i32> {
        Ok(i32::from_be_bytes(self.take(4)?.try_into().unwrap()))
    }
    #[inline]
    fn i64(&mut self) -> Result<i64> {
        Ok(i64::from_be_bytes(self.take(8)?.try_into().unwrap()))
    }
    #[inline]
    fn str_cow(&mut self) -> Result<std::borrow::Cow<'a, str>> {
        let len = u16::from_be_bytes(self.take(2)?.try_into().unwrap()) as usize;
        let raw = self.take(len)?;
        if raw.iter().all(|&b| (1..=0x7f).contains(&b))
            && let Ok(s) = std::str::from_utf8(raw)
        {
            return Ok(std::borrow::Cow::Borrowed(s));
        }
        decode_mutf8(raw).map(std::borrow::Cow::Owned)
    }
    #[inline]
    fn skip_str(&mut self) -> Result<()> {
        let len = u16::from_be_bytes(self.take(2)?.try_into().unwrap()) as usize;
        let _ = self.take(len)?;
        Ok(())
    }
    /// Bytes of a scalar tag's payload (`0` for every other id).
    #[inline]
    const fn scalar_size(id: u8) -> usize {
        match id {
            1 => 1,
            2 => 2,
            3 | 5 => 4,
            4 | 6 => 8,
            _ => 0,
        }
    }
    /// Accounts for `n` tags against the tag limit, exactly as `n` calls of `skip_tag` would.
    #[inline]
    fn count_tags(&mut self, n: usize) -> Result<()> {
        self.remaining_tags = self
            .remaining_tags
            .checked_sub(n)
            .ok_or(Error::Invalid("tag limit"))?;
        Ok(())
    }
    /// Skips a payload that is a length prefix followed by `len` elements of `elem` bytes.
    #[inline]
    fn skip_array(&mut self, elem: usize) -> Result<()> {
        let len = usize::try_from(self.i32()?).map_err(|_| Error::Invalid("neg len"))?;
        self.take(len.checked_mul(elem).ok_or(Error::Invalid("overflow"))?)?;
        Ok(())
    }
    fn skip_tag(&mut self, id: u8, depth: usize) -> Result<()> {
        if depth > MAX_DEPTH {
            return Err(Error::Invalid("max depth"));
        }
        self.count_tags(1)?;
        self.skip_payload(id, depth)
    }
    /// Skips `len` list elements of type `elem_id` whose list tag is at `depth`.
    fn skip_list_body(&mut self, elem_id: u8, len: usize, depth: usize) -> Result<()> {
        if len == 0 {
            return Ok(());
        }
        // Elements are tags at `depth + 1`; every one counts against the limit.
        if depth + 1 > MAX_DEPTH {
            return Err(Error::Invalid("max depth"));
        }
        match elem_id {
            1..=6 => {
                // Fixed-size elements: one jump over the whole list.
                self.count_tags(len)?;
                let size = Self::scalar_size(elem_id);
                self.take(len.checked_mul(size).ok_or(Error::Invalid("overflow"))?)?;
            }
            7 | 11 | 12 => {
                self.count_tags(len)?;
                let elem = match elem_id {
                    7 => 1,
                    11 => 4,
                    _ => 8,
                };
                for _ in 0..len {
                    self.skip_array(elem)?;
                }
            }
            8 => {
                self.count_tags(len)?;
                for _ in 0..len {
                    self.skip_str()?;
                }
            }
            9 | 10 => {
                for _ in 0..len {
                    self.skip_tag(elem_id, depth + 1)?;
                }
            }
            _ => return Err(Error::Invalid("unknown tag id")),
        }
        Ok(())
    }
    /// The payload part of [`Self::skip_tag`] once the tag has been counted.
    fn skip_payload(&mut self, id: u8, depth: usize) -> Result<()> {
        match id {
            1..=6 => {
                self.take(Self::scalar_size(id))?;
            }
            7 => self.skip_array(1)?,
            8 => self.skip_str()?,
            9 => {
                let elem_id = self.u8()?;
                let len = usize::try_from(self.i32()?).map_err(|_| Error::Invalid("neg len"))?;
                self.skip_list_body(elem_id, len, depth)?;
            }
            10 => {
                // Hot loop over a compound's children with the cursor and tag budget in locals.
                let eof = || Error::Invalid("unexpected EOF");
                let bytes = self.bytes;
                let mut pos = self.pos;
                let mut remaining = self.remaining_tags;
                loop {
                    let cid = *bytes.get(pos).ok_or_else(eof)?;
                    pos += 1;
                    if cid == 0 {
                        break;
                    }
                    let name = bytes.get(pos..pos + 2).ok_or_else(eof)?;
                    pos += 2 + usize::from(u16::from_be_bytes([name[0], name[1]]));
                    if pos > bytes.len() {
                        return Err(eof());
                    }
                    if depth + 1 > MAX_DEPTH {
                        return Err(Error::Invalid("max depth"));
                    }
                    remaining = remaining
                        .checked_sub(1)
                        .ok_or(Error::Invalid("tag limit"))?;
                    let skip = match cid {
                        1..=6 => Self::scalar_size(cid),
                        8 => {
                            let h = bytes.get(pos..pos + 2).ok_or_else(eof)?;
                            2 + usize::from(u16::from_be_bytes([h[0], h[1]]))
                        }
                        7 | 11 | 12 => {
                            let h = bytes.get(pos..pos + 4).ok_or_else(eof)?;
                            let len = i32::from_be_bytes([h[0], h[1], h[2], h[3]]);
                            let len =
                                usize::try_from(len).map_err(|_| Error::Invalid("neg len"))?;
                            let elem = match cid {
                                7 => 1,
                                11 => 4,
                                _ => 8,
                            };
                            4 + len.checked_mul(elem).ok_or(Error::Invalid("overflow"))?
                        }
                        _ => {
                            self.pos = pos;
                            self.remaining_tags = remaining;
                            self.skip_payload(cid, depth + 1)?;
                            pos = self.pos;
                            remaining = self.remaining_tags;
                            continue;
                        }
                    };
                    pos = pos.checked_add(skip).ok_or(Error::Invalid("overflow"))?;
                    if pos > bytes.len() {
                        return Err(eof());
                    }
                }
                self.pos = pos;
                self.remaining_tags = remaining;
            }
            11 => self.skip_array(4)?,
            12 => self.skip_array(8)?,
            _ => return Err(Error::Invalid("unknown tag id")),
        }
        Ok(())
    }
    fn tag_ref(&mut self, id: u8, depth: usize) -> Result<TagRef<'a>> {
        if depth > MAX_DEPTH {
            return Err(Error::Invalid("max depth"));
        }
        Ok(match id {
            1 => TagRef::Byte(self.u8()? as i8),
            2 => TagRef::Short(self.i16()?),
            3 => TagRef::Int(self.i32()?),
            4 => TagRef::Long(self.i64()?),
            5 => TagRef::Float(f32::from_bits(self.i32()? as u32)),
            6 => TagRef::Double(f64::from_bits(self.i64()? as u64)),
            7 => {
                let len = usize::try_from(self.i32()?).map_err(|_| Error::Invalid("neg len"))?;
                TagRef::ByteArray(self.take(len)?)
            }
            8 => TagRef::String(self.str_cow()?),
            9 => {
                let elem_id = self.u8()?;
                let len = usize::try_from(self.i32()?).map_err(|_| Error::Invalid("neg len"))?;
                let start = self.pos;
                self.skip_list_body(elem_id, len, depth)?;
                TagRef::List {
                    elem_id,
                    len,
                    raw: &self.bytes[start..self.pos],
                }
            }
            10 => {
                let start = self.pos;
                self.skip_tag(10, depth)?;
                TagRef::Compound(CompoundRef {
                    raw: &self.bytes[start..self.pos],
                })
            }
            11 => {
                let len = usize::try_from(self.i32()?).map_err(|_| Error::Invalid("neg len"))?;
                TagRef::IntArray(self.take(len.checked_mul(4).ok_or(Error::Invalid("overflow"))?)?)
            }
            12 => {
                let len = usize::try_from(self.i32()?).map_err(|_| Error::Invalid("neg len"))?;
                TagRef::LongArray(self.take(len.checked_mul(8).ok_or(Error::Invalid("overflow"))?)?)
            }
            _ => return Err(Error::Invalid("unknown tag id")),
        })
    }
}

/// Zero-copy counterpart to [`read_named`] returning borrowed strings and lazy container views.
pub fn read_named_ref(bytes: &[u8]) -> Result<(std::borrow::Cow<'_, str>, TagRef<'_>)> {
    if bytes.len() > MAX_BYTES {
        return Err(Error::Invalid("size limit"));
    }
    let mut r = ZeroCopyReader {
        bytes,
        pos: 0,
        remaining_tags: MAX_TAGS,
    };
    let id = r.u8()?;
    let name = r.str_cow()?;
    let tag = r.tag_ref(id, 0)?;
    if r.pos != bytes.len() {
        return Err(Error::Invalid("trailing data"));
    }
    Ok((name, tag))
}

#[cfg(test)]
mod skip_tests {
    use super::*;

    impl ZeroCopyReader<'_> {
        fn skip_tag_reference(&mut self, id: u8, depth: usize) -> Result<()> {
            if depth > MAX_DEPTH {
                return Err(Error::Invalid("max depth"));
            }
            self.remaining_tags = self
                .remaining_tags
                .checked_sub(1)
                .ok_or(Error::Invalid("tag limit"))?;
            match id {
                1 => {
                    self.take(1)?;
                }
                2 => {
                    self.take(2)?;
                }
                3 | 5 => {
                    self.take(4)?;
                }
                4 | 6 => {
                    self.take(8)?;
                }
                7 => {
                    let len =
                        usize::try_from(self.i32()?).map_err(|_| Error::Invalid("neg len"))?;
                    self.take(len)?;
                }
                8 => {
                    self.skip_str()?;
                }
                9 => {
                    let elem_id = self.u8()?;
                    let len =
                        usize::try_from(self.i32()?).map_err(|_| Error::Invalid("neg len"))?;
                    for _ in 0..len {
                        self.skip_tag_reference(elem_id, depth + 1)?;
                    }
                }
                10 => loop {
                    let cid = self.u8()?;
                    if cid == 0 {
                        break;
                    }
                    self.skip_str()?;
                    self.skip_tag_reference(cid, depth + 1)?;
                },
                11 => {
                    let len =
                        usize::try_from(self.i32()?).map_err(|_| Error::Invalid("neg len"))?;
                    self.take(len.checked_mul(4).ok_or(Error::Invalid("overflow"))?)?;
                }
                12 => {
                    let len =
                        usize::try_from(self.i32()?).map_err(|_| Error::Invalid("neg len"))?;
                    self.take(len.checked_mul(8).ok_or(Error::Invalid("overflow"))?)?;
                }
                _ => return Err(Error::Invalid("unknown tag id")),
            }
            Ok(())
        }
    }

    struct Rng(u64);
    impl Rng {
        fn below(&mut self, n: u32) -> u32 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((self.0 >> 33) as u32) % n
        }
    }

    fn random_list(rng: &mut Rng, depth: u32) -> List {
        let n = rng.below(6) as usize;
        match rng.below(13) {
            0 => List::End,
            1 => List::Byte(vec![1; n]),
            2 => List::Short(vec![2; n]),
            3 => List::Int(vec![3; n]),
            4 => List::Long(vec![4; n]),
            5 => List::Float(vec![5.0; n]),
            6 => List::Double(vec![6.0; n]),
            7 => List::ByteArray((0..n).map(|i| vec![1; i]).collect()),
            8 => List::String((0..n).map(|i| "s".repeat(i)).collect()),
            9 if depth < 4 => List::List((0..n).map(|_| random_list(rng, depth + 1)).collect()),
            10 if depth < 4 => List::Compound(
                (0..n)
                    .map(|_| match random_tag(rng, depth + 1) {
                        Tag::Compound(c) => c,
                        _ => Compound::new(),
                    })
                    .collect(),
            ),
            11 => List::IntArray((0..n).map(|i| vec![7; i]).collect()),
            _ => List::LongArray((0..n).map(|i| vec![8; i]).collect()),
        }
    }

    fn random_tag(rng: &mut Rng, depth: u32) -> Tag {
        match rng.below(12) {
            0 => Tag::Byte(1),
            1 => Tag::Short(2),
            2 => Tag::Int(3),
            3 => Tag::Long(4),
            4 => Tag::Float(5.0),
            5 => Tag::Double(6.0),
            6 => Tag::ByteArray(vec![1; rng.below(9) as usize]),
            7 => Tag::String("ab".repeat(rng.below(4) as usize)),
            8 => Tag::IntArray(vec![2; rng.below(9) as usize]),
            9 => Tag::LongArray(vec![3; rng.below(9) as usize]),
            10 if depth < 4 => Tag::List(random_list(rng, depth + 1)),
            _ if depth < 4 => {
                let mut c = Compound::new();
                for i in 0..rng.below(6) {
                    c.insert(format!("k{i}"), random_tag(rng, depth + 1));
                }
                Tag::Compound(c)
            }
            _ => Tag::Byte(0),
        }
    }

    fn outcome(bytes: &[u8], reference: bool, id: u8, tags: usize) -> (bool, usize, usize) {
        let mut r = ZeroCopyReader {
            bytes,
            pos: 0,
            remaining_tags: tags,
        };
        let ok = if reference {
            r.skip_tag_reference(id, 0)
        } else {
            r.skip_tag(id, 0)
        }
        .is_ok();
        // Position and tag budget only matter when the skip succeeded.
        if ok {
            (true, r.pos, r.remaining_tags)
        } else {
            (false, 0, 0)
        }
    }

    // Differential: the jump-based skipper accepts/rejects exactly what the per-element one did,
    // ends at the same offset and spends the same tag budget, on valid and corrupted payloads
    // and with tight tag limits.
    #[test]
    fn skip_tag_matches_the_per_element_skipper() {
        let mut rng = Rng(42);
        let mut checked = 0;
        for _ in 0..3000 {
            let tag = random_tag(&mut rng, 0);
            let id = tag.id();
            let mut bytes = Vec::new();
            write_tag(&mut bytes, &tag, 0).unwrap();
            for variant in 0..6 {
                let mut b = bytes.clone();
                match variant {
                    1 if !b.is_empty() => {
                        let at = rng.below(b.len() as u32) as usize;
                        b[at] = rng.below(256) as u8;
                    }
                    2 if !b.is_empty() => {
                        let at = rng.below(b.len() as u32) as usize;
                        b[at] ^= 0x80;
                    }
                    3 => b.truncate(rng.below(b.len() as u32 + 1) as usize),
                    _ => {}
                }
                for tags in [MAX_TAGS, 3, 7, 20] {
                    assert_eq!(
                        outcome(&b, false, id, tags),
                        outcome(&b, true, id, tags),
                        "tag {tag:?} variant {variant} tags {tags}"
                    );
                    checked += 1;
                }
            }
        }
        assert!(checked > 10_000);
    }

    #[test]
    fn skip_tag_still_enforces_the_tag_limit_for_a_jumped_list() {
        // A list of 5 bytes: element count must be charged against the tag budget.
        let mut bytes = vec![1u8];
        bytes.extend_from_slice(&5i32.to_be_bytes());
        bytes.extend_from_slice(&[0; 5]);
        let mut r = ZeroCopyReader {
            bytes: &bytes,
            pos: 0,
            remaining_tags: 5,
        };
        assert!(r.skip_tag(9, 0).is_err());
        let mut r = ZeroCopyReader {
            bytes: &bytes,
            pos: 0,
            remaining_tags: 6,
        };
        assert!(r.skip_tag(9, 0).is_ok());
        assert_eq!((r.pos, r.remaining_tags), (bytes.len(), 0));
    }
}
