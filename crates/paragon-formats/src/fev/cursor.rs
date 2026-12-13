use crate::bytes::{Cursor, ReadError};

impl Cursor<'_> {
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
        let raw = self.take(length, what)?;
        let text = raw.split(|&b| b == 0).next().unwrap_or_default();
        Ok(String::from_utf8_lossy(text).into_owned())
    }
}
