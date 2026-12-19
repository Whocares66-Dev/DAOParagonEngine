//! Little-endian reads over a byte slice. Every read is bounds-checked and answers [`ReadError`] past the end: a file
//! from a player's disk or a mod may be cut short or wrong, and a reader says so instead of panicking.

/// Why a read failed: where, and what was being read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadError {
    /// The offset the read began at.
    pub at: usize,
    /// What the reader was after, for the message.
    pub what: &'static str,
}

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} at offset {:#x}", self.what, self.at)
    }
}

impl std::error::Error for ReadError {}

/// `len` bytes at `at`, or the error naming `what`.
pub fn slice<'a>(bytes: &'a [u8], at: usize, len: usize, what: &'static str) -> Result<&'a [u8], ReadError> {
    at.checked_add(len)
        .and_then(|end| bytes.get(at..end))
        .ok_or(ReadError { at, what })
}

fn array<const N: usize>(bytes: &[u8], at: usize, what: &'static str) -> Result<[u8; N], ReadError> {
    slice(bytes, at, N, what).map(|s| {
        let mut out = [0; N];
        out.copy_from_slice(s);
        out
    })
}

pub fn u8_at(bytes: &[u8], at: usize, what: &'static str) -> Result<u8, ReadError> {
    array::<1>(bytes, at, what).map(|b| b[0])
}

pub fn u16_at(bytes: &[u8], at: usize, what: &'static str) -> Result<u16, ReadError> {
    array(bytes, at, what).map(u16::from_le_bytes)
}

pub fn u32_at(bytes: &[u8], at: usize, what: &'static str) -> Result<u32, ReadError> {
    array(bytes, at, what).map(u32::from_le_bytes)
}

pub fn u64_at(bytes: &[u8], at: usize, what: &'static str) -> Result<u64, ReadError> {
    array(bytes, at, what).map(u64::from_le_bytes)
}

pub fn i16_at(bytes: &[u8], at: usize, what: &'static str) -> Result<i16, ReadError> {
    array(bytes, at, what).map(i16::from_le_bytes)
}

pub fn i32_at(bytes: &[u8], at: usize, what: &'static str) -> Result<i32, ReadError> {
    array(bytes, at, what).map(i32::from_le_bytes)
}

pub fn i64_at(bytes: &[u8], at: usize, what: &'static str) -> Result<i64, ReadError> {
    array(bytes, at, what).map(i64::from_le_bytes)
}

pub fn f32_at(bytes: &[u8], at: usize, what: &'static str) -> Result<f32, ReadError> {
    array(bytes, at, what).map(f32::from_le_bytes)
}

pub fn f64_at(bytes: &[u8], at: usize, what: &'static str) -> Result<f64, ReadError> {
    array(bytes, at, what).map(f64::from_le_bytes)
}

/// UTF-16LE text of `units` code units at `at`, a lone surrogate becoming U+FFFD.
pub fn utf16_at(bytes: &[u8], at: usize, units: usize, what: &'static str) -> Result<String, ReadError> {
    let raw = slice(bytes, at, units.checked_mul(2).ok_or(ReadError { at, what })?, what)?;
    let units = raw.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c));
    Ok(char::decode_utf16(units)
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect())
}

/// A place in the file, advanced by each successful read.
pub(crate) struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    pub(crate) fn position(&self) -> usize {
        self.at
    }

    pub(crate) fn remaining(&self) -> usize {
        self.bytes.len() - self.at
    }

    pub(crate) fn rest(&self) -> &'a [u8] {
        &self.bytes[self.at..]
    }

    pub(crate) fn err(&self, what: &'static str) -> ReadError {
        ReadError { at: self.at, what }
    }

    pub(crate) fn take(&mut self, len: usize, what: &'static str) -> Result<&'a [u8], ReadError> {
        let raw = slice(self.bytes, self.at, len, what)?;
        self.at += len;
        Ok(raw)
    }

    fn read<const N: usize>(&mut self, what: &'static str) -> Result<[u8; N], ReadError> {
        let value = array(self.bytes, self.at, what)?;
        self.at += N;
        Ok(value)
    }

    pub(crate) fn u16(&mut self, what: &'static str) -> Result<u16, ReadError> {
        self.read(what).map(u16::from_le_bytes)
    }

    pub(crate) fn i16(&mut self, what: &'static str) -> Result<i16, ReadError> {
        self.read(what).map(i16::from_le_bytes)
    }

    pub(crate) fn u32(&mut self, what: &'static str) -> Result<u32, ReadError> {
        self.read(what).map(u32::from_le_bytes)
    }

    pub(crate) fn i32(&mut self, what: &'static str) -> Result<i32, ReadError> {
        self.read(what).map(i32::from_le_bytes)
    }

    pub(crate) fn f32(&mut self, what: &'static str) -> Result<f32, ReadError> {
        self.read(what).map(f32::from_le_bytes)
    }

    pub(crate) fn u32s<const N: usize>(&mut self, what: &'static str) -> Result<[u32; N], ReadError> {
        let mut out = [0; N];
        for value in &mut out {
            *value = self.u32(what)?;
        }
        Ok(out)
    }

    pub(crate) fn f32s<const N: usize>(&mut self, what: &'static str) -> Result<[f32; N], ReadError> {
        let mut out = [0.0; N];
        for value in &mut out {
            *value = self.f32(what)?;
        }
        Ok(out)
    }

    /// A count of things each at least `each` bytes long, which what is left of the file must be able to hold: a count
    /// a damaged file gives is refused before anything is allocated for it.
    pub(crate) fn count(&mut self, each: usize, what: &'static str) -> Result<usize, ReadError> {
        let at = self.at;
        let count = self.u32(what)? as usize;
        if count > self.remaining() / each {
            return Err(ReadError { at, what });
        }
        Ok(count)
    }

    /// A counted list: the count ([`Cursor::count`]), then that many of what `read` reads.
    pub(crate) fn list<T>(
        &mut self,
        each: usize,
        what: &'static str,
        mut read: impl FnMut(&mut Self) -> Result<T, ReadError>,
    ) -> Result<Vec<T>, ReadError> {
        let count = self.count(each, what)?;
        let mut entries = Vec::with_capacity(count);
        for _ in 0..count {
            entries.push(read(self)?);
        }
        Ok(entries)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A read within the bytes shall give the little-endian value there, and a read that would pass the end, or whose
    /// end overflows, shall give the error with the offset it began at.
    #[test]
    fn a_read_gives_the_little_endian_value_or_the_error_at_its_offset() {
        let b = [0x78, 0x56, 0x34, 0x12, 0xFF];
        assert_eq!(u32_at(&b, 0, "word"), Ok(0x1234_5678));
        assert_eq!(u16_at(&b, 3, "half"), Ok(0xFF12));
        assert_eq!(u32_at(&b, 2, "word"), Err(ReadError { at: 2, what: "word" }));
        assert_eq!(
            slice(&b, usize::MAX, 2, "tail"),
            Err(ReadError {
                at: usize::MAX,
                what: "tail"
            })
        );
    }

    /// Text shall be read as UTF-16LE code units, a lone surrogate becoming the replacement character.
    #[test]
    fn text_is_utf16_with_a_lone_surrogate_replaced() {
        let b = [b'a', 0, 0x00, 0xD8, b'b', 0];
        assert_eq!(utf16_at(&b, 0, 3, "text").as_deref(), Ok("a\u{FFFD}b"));
    }
}
