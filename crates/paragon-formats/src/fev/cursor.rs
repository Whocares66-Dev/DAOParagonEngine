use crate::bytes::{self, ReadError};

/// A place in the file, moved on by each read.
pub(super) struct Cursor<'a> {
    pub(super) bytes: &'a [u8],
    pub(super) at: usize,
}

impl Cursor<'_> {
    pub(super) fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.at)
    }

    pub(super) fn u16(&mut self, what: &'static str) -> Result<u16, ReadError> {
        let value = bytes::u16_at(self.bytes, self.at, what)?;
        self.at += 2;
        Ok(value)
    }

    pub(super) fn i16(&mut self, what: &'static str) -> Result<i16, ReadError> {
        let value = bytes::i16_at(self.bytes, self.at, what)?;
        self.at += 2;
        Ok(value)
    }

    pub(super) fn u32(&mut self, what: &'static str) -> Result<u32, ReadError> {
        let value = bytes::u32_at(self.bytes, self.at, what)?;
        self.at += 4;
        Ok(value)
    }

    pub(super) fn i32(&mut self, what: &'static str) -> Result<i32, ReadError> {
        let value = bytes::i32_at(self.bytes, self.at, what)?;
        self.at += 4;
        Ok(value)
    }

    pub(super) fn f32(&mut self, what: &'static str) -> Result<f32, ReadError> {
        let value = bytes::f32_at(self.bytes, self.at, what)?;
        self.at += 4;
        Ok(value)
    }

    pub(super) fn u32s<const N: usize>(&mut self, what: &'static str) -> Result<[u32; N], ReadError> {
        let mut out = [0; N];
        for value in &mut out {
            *value = self.u32(what)?;
        }
        Ok(out)
    }

    pub(super) fn f32s<const N: usize>(&mut self, what: &'static str) -> Result<[f32; N], ReadError> {
        let mut out = [0.0; N];
        for value in &mut out {
            *value = self.f32(what)?;
        }
        Ok(out)
    }

    /// A count of things each at least `each` bytes long, which what is left of the file must be able to hold: a count
    /// a damaged file gives is refused before anything is allocated for it.
    pub(super) fn count(&mut self, each: usize, what: &'static str) -> Result<usize, ReadError> {
        let at = self.at;
        let count = self.u32(what)? as usize;
        if count > self.remaining() / each {
            return Err(ReadError { at, what });
        }
        Ok(count)
    }

    /// A counted list: the count ([`Cursor::count`]), then that many of what `read` reads.
    pub(super) fn list<T>(
        &mut self,
        each: usize,
        what: &'static str,
        mut read: impl FnMut(&mut Self) -> Result<T, ReadError>,
    ) -> Result<Vec<T>, ReadError> {
        let count = self.count(each, what)?;
        (0..count).map(|_| read(&mut *self)).collect()
    }

    /// A string: a length that counts the NUL, then the bytes, the text ending at the first NUL. Bytes that are not
    /// UTF-8 (none in the game's projects, whose names are ASCII) become U+FFFD.
    pub(super) fn string(&mut self, what: &'static str) -> Result<String, ReadError> {
        let length = self.count(1, what)?;
        let raw = bytes::slice(self.bytes, self.at, length, what)?;
        self.at += length;
        let text = raw.split(|&b| b == 0).next().unwrap_or_default();
        Ok(String::from_utf8_lossy(text).into_owned())
    }
}
