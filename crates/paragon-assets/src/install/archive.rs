use std::collections::HashMap;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use paragon_formats::erf;

use crate::pak;

use super::paths::extension;
use super::{
    ArchiveKind, CopyRecord, DirectoryData, DirectoryRead, InstallIndex, KeptDirectory, LOOSE, PendingArchive,
    ReadFailure, SourceKind, Unused, path_to_slash,
};

/// Number of archive file handles kept open in the LRU read cache.
const OPEN_KEPT: usize = 32;

/// An open ERF/RIM/PAK archive kept in the LRU cache along with its metadata file length.
/// Positioned reads (`read_at` / `seek_read`) on `file` require no lock once the `Arc<OpenArchive>` is cloned out.
pub(crate) struct OpenArchive {
    pub(crate) file: File,
    pub(crate) len: u64,
}

/// Lock-free positioned-read LRU cache shared by [`InstallIndex`] and runtime mod overlays.
pub(crate) struct OpenArchiveCache<K>(Mutex<Vec<(K, Arc<OpenArchive>)>>);

impl<K> Default for OpenArchiveCache<K> {
    fn default() -> Self {
        Self(Mutex::new(Vec::new()))
    }
}

impl<K: PartialEq> OpenArchiveCache<K> {
    pub(crate) fn evict(&self, key: &K) {
        let mut open = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        open.retain(|(k, _)| k != key);
    }

    pub(crate) fn clear(&self) {
        let mut open = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        open.clear();
    }

    pub(crate) fn get_or_open(
        &self,
        key: K,
        path: impl FnOnce() -> PathBuf,
    ) -> Result<Option<Arc<OpenArchive>>, String> {
        {
            let mut open = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(pos) = open.iter().position(|(k, _)| *k == key) {
                let entry = open.remove(pos);
                let arc = Arc::clone(&entry.1);
                open.insert(0, entry);
                return Ok(Some(arc));
            }
        }

        // Open outside the lock so concurrent reads of different archives overlap.
        let path = path();
        let Some(file) = optional_file(&path, File::open(&path))? else {
            return Ok(None);
        };
        let len = file.metadata().map_err(|e| read_failed(&path, e))?.len();
        let opened = OpenArchive { file, len };
        {
            let mut open = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(pos) = open.iter().position(|(k, _)| *k == key) {
                let entry = open.remove(pos);
                let existing = Arc::clone(&entry.1);
                open.insert(0, entry);
                return Ok(Some(existing));
            }
            let arc = Arc::new(opened);
            open.insert(0, (key, Arc::clone(&arc)));
            if open.len() > OPEN_KEPT {
                open.pop();
            }
            Ok(Some(arc))
        }
    }
}

pub(super) fn read_directory(pending: &PendingArchive, kept: &HashMap<String, KeptDirectory>) -> DirectoryRead {
    let mut out = DirectoryRead {
        directory: None,
        kept: false,
        key: String::new(),
        size: 0,
        written: 0,
    };

    if pending.stamped
        && let Ok(abs) = std::path::absolute(&pending.path)
    {
        out.key = path_to_slash(&abs);
        out.size = pending.size;
        out.written = pending.written;
        if let Some(found) = kept.get(&out.key)
            && found.size == out.size
            && found.written == out.written
        {
            out.directory = Some(Arc::clone(&found.directory));
            out.kept = true;
            return out;
        }
    }

    if extension(&pending.relative).eq_ignore_ascii_case("pak") {
        let Ok(mut dir) = pak::read_directory(&pending.path) else {
            return out;
        };
        dir.entries.sort_by(|a, b| {
            a.path
                .to_ascii_lowercase()
                .cmp(&b.path.to_ascii_lowercase())
                .then_with(|| a.path.cmp(&b.path))
        });
        let files = dir
            .entries
            .into_iter()
            .filter(|entry| {
                entry.name != "manifest.xml" && paragon_formats::resources::is_valid_resource_name(&entry.name)
            })
            .map(|entry| (entry.name, entry.meta))
            .collect();
        out.directory = Some(Arc::new(DirectoryData::Pak { files }));
        return out;
    }

    let Some(dir) = read_erf_directory(&pending.path) else {
        return out;
    };
    let files = dir
        .entries
        .into_iter()
        .map(|mut entry| {
            entry.name.make_ascii_lowercase();
            (entry.name, entry.offset, entry.packed, entry.size)
        })
        .collect();
    out.directory = Some(Arc::new(DirectoryData::Erf {
        header: dir.header,
        files,
    }));
    out
}

fn read_erf_directory(path: &Path) -> Option<erf::Directory> {
    let file = File::open(path).ok()?;
    read_erf_directory_from_file(&file).ok()
}

pub(crate) fn read_erf_directory_from_file(file: &File) -> io::Result<erf::Directory> {
    let file_len = file.metadata()?.len();
    let mut head_buf = [0u8; erf::HEADER_SIZE_V22];
    let mut len = 0;
    while len < head_buf.len() {
        let read = read_some_at(file, len as u64, &mut head_buf[len..])?;
        if read == 0 {
            break;
        }
        len += read;
    }
    let invalid = |e| io::Error::new(io::ErrorKind::InvalidData, e);
    let header = erf::read_header(&head_buf[..len]).map_err(invalid)?;
    let dir_size = header
        .directory_size()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid archive directory size"))?;
    if (dir_size as u64) > file_len {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "archive directory exceeds file size",
        ));
    }
    let mut dir_buf = vec![0u8; dir_size];
    read_exact_at(file, 0, &mut dir_buf)?;
    let dir = erf::Directory::read(&dir_buf).map_err(invalid)?;
    let readable = dir.header.readable();
    for entry in &dir.entries {
        let stored_len = if readable { entry.size } else { entry.packed };
        let end = u64::from(entry.offset).checked_add(u64::from(stored_len));
        if end.is_none_or(|e| e > file_len) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "archive entry exceeds file size",
            ));
        }
    }
    Ok(dir)
}

fn read_failed(path: &Path, detail: impl std::fmt::Display) -> String {
    format!("cannot read {}: {detail}", path.display())
}

fn optional_file<T>(path: &Path, result: io::Result<T>) -> Result<Option<T>, String> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(read_failed(path, e)),
    }
}

#[cfg(unix)]
fn read_some_at(file: &File, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
    use std::os::unix::fs::FileExt;
    loop {
        match file.read_at(buf, offset) {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            other => return other,
        }
    }
}

#[cfg(windows)]
fn read_some_at(file: &File, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
    use std::os::windows::fs::FileExt;
    file.seek_read(buf, offset)
}

pub(crate) fn read_exact_at(file: &File, mut offset: u64, mut buf: &mut [u8]) -> io::Result<()> {
    while !buf.is_empty() {
        let n = read_some_at(file, offset, buf)?;
        if n == 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "short read"));
        }
        offset += n as u64;
        buf = &mut buf[n..];
    }
    Ok(())
}

impl InstallIndex {
    /// Reads the bytes of the first usable copy of `name` (level-specific copies count).
    pub(crate) fn read(&self, name: &str) -> Result<Vec<u8>, ReadFailure> {
        self.read_inner(name, false, false)
    }

    /// Reads `name` from the active campaign first, falling back to enabled inactive-campaign copies
    /// (`Unused::Campaign`, e.g. imported base-campaign or DLC `.uti` item templates in standalone DLCs).
    pub(crate) fn read_with_campaign_fallback(&self, name: &str) -> Result<Vec<u8>, ReadFailure> {
        match self.read_inner(name, false, false) {
            Err(ReadFailure::NotFound(_)) => self.read_inner(name, false, true),
            other => other,
        }
    }

    /// Reads the bytes of the first usable copy of `name`, skipping DAOLib plugin overrides.
    pub(crate) fn read_shipped(&self, name: &str) -> Result<Vec<u8>, ReadFailure> {
        self.read_inner(name, true, false)
    }

    /// The bytes of a text's first copy where that copy is the game's or another language's (core's talk-table
    /// `Readable`: a table falls back to en-us's), and readable.
    pub(crate) fn read_text_copy(&self, name: &str) -> Result<Vec<u8>, ReadFailure> {
        let Some(copy) = self.text_copy(name) else {
            return Err(ReadFailure::NotFound(format!("no readable copy of {name}")));
        };
        match self.read_copy(copy) {
            Ok(Some(bytes)) => Ok(bytes),
            Ok(None) => Err(ReadFailure::NotFound(format!("no readable copy of {name}"))),
            Err(msg) => Err(ReadFailure::ReadError(msg)),
        }
    }

    /// Like [`Self::read_text_copy`], also accepting readable copies from enabled inactive campaigns
    /// (`Unused::Campaign`) for fallback talk-table lookups on imported items.
    pub(crate) fn read_any_campaign_text_copy(&self, name: &str) -> Result<Vec<u8>, ReadFailure> {
        let Some(copy) = self.any_campaign_text_copy(name) else {
            return Err(ReadFailure::NotFound(format!("no readable copy of {name}")));
        };
        match self.read_copy(copy) {
            Ok(Some(bytes)) => Ok(bytes),
            Ok(None) => Err(ReadFailure::NotFound(format!("no readable copy of {name}"))),
            Err(msg) => Err(ReadFailure::ReadError(msg)),
        }
    }

    pub(super) fn readable(&self, copy: &CopyRecord) -> bool {
        // A folder's `DirectorySource::Find` (0x004CF010) takes a file of any length; an archive's
        // `ResourceSource::Find` (0x004E6880) finds no entry of zero bytes, though `ListNames` still lists it.
        if copy.archive == LOOSE {
            return true;
        }
        match &self.archives[copy.archive as usize].kind {
            ArchiveKind::Pak { .. } => true,
            ArchiveKind::Erf { header, copied, .. } => {
                if copy.size == 0 {
                    return false;
                }
                self.can_read_header(header) || copied.get(copy.entry as usize).is_some_and(|name| !name.is_empty())
            }
        }
    }

    fn read_inner(&self, name: &str, shipped: bool, campaign_fallback: bool) -> Result<Vec<u8>, ReadFailure> {
        let Some(copies) = self.find(name) else {
            return Err(ReadFailure::NotFound(format!("no resource {name}")));
        };
        for copy in copies {
            let allowed = if campaign_fallback {
                matches!(copy.unused, Unused::Campaign)
            } else {
                matches!(copy.unused, Unused::No | Unused::Level)
            };
            if !allowed {
                continue;
            }
            if shipped && self.sources[copy.source as usize].kind == SourceKind::Plugin {
                continue;
            }
            match self.read_copy(copy) {
                Ok(Some(bytes)) => return Ok(bytes),
                Ok(None) => continue,
                Err(msg) => return Err(ReadFailure::ReadError(msg)),
            }
        }
        Err(ReadFailure::NotFound(format!("no readable copy of {name}")))
    }

    /// Reads one copy's bytes. Returns `Ok(None)` if not readable or the file has vanished since indexing;
    /// returns `Err(msg)` if the file exists on disk but could not be opened or read whole.
    pub(super) fn read_copy(&self, copy: &CopyRecord) -> Result<Option<Vec<u8>>, String> {
        if !self.readable(copy) {
            return Ok(None);
        }
        if let Some(path) = self.file_of(copy) {
            return optional_file(&path, fs::read(&path));
        }

        let record = &self.archives[copy.archive as usize];
        let archive_path = || {
            self.base_folder(self.sources[copy.source as usize].base)
                .join(&record.path)
        };
        match &record.kind {
            ArchiveKind::Pak { entries } => {
                let Some(meta) = entries.get(copy.entry as usize) else {
                    return Ok(None);
                };
                let Some(opened) = self.open.get_or_open(copy.archive, archive_path)? else {
                    return Ok(None);
                };
                match pak::read_entry_meta_from_file(&opened.file, opened.len, meta) {
                    Ok(bytes) => Ok(Some(bytes)),
                    Err(e) => {
                        self.open.evict(&copy.archive);
                        Err(read_failed(&archive_path(), e))
                    }
                }
            }
            ArchiveKind::Erf { header, copies, copied } => {
                if let Some(plain_name) = copied.get(copy.entry as usize).filter(|s| !s.is_empty())
                    && let Some(copies_dir) = copies
                {
                    let path = copies_dir.join(plain_name);
                    return optional_file(&path, fs::read(&path));
                }

                let Some(opened) = self.open.get_or_open(copy.archive, archive_path)? else {
                    return Ok(None);
                };
                let read_entry = |stored_len: u32| {
                    let end = u64::from(copy.offset).checked_add(u64::from(stored_len));
                    if end.is_none_or(|e| e > opened.len) {
                        self.open.evict(&copy.archive);
                        return Err(read_failed(
                            &archive_path(),
                            format_args!(
                                "archive entry {} ({}..+{}) exceeds file size {}",
                                copy.entry, copy.offset, stored_len, opened.len
                            ),
                        ));
                    }
                    let mut buf = vec![0u8; stored_len as usize];
                    if let Err(e) = read_exact_at(&opened.file, u64::from(copy.offset), &mut buf) {
                        self.open.evict(&copy.archive);
                        return Err(read_failed(&archive_path(), e));
                    }
                    Ok(buf)
                };
                if header.readable() {
                    return read_entry(copy.size).map(Some);
                }
                let Some(cipher) = self.keys.cipher_for(header) else {
                    return Ok(None);
                };
                if !copy.packed.is_multiple_of(8) || copy.size > copy.packed {
                    return Err(read_failed(
                        &archive_path(),
                        format_args!(
                            "invalid encrypted entry sizes: size={}, packed={}",
                            copy.size, copy.packed
                        ),
                    ));
                }
                let mut buf = read_entry(copy.packed)?;
                cipher
                    .decrypt_in_place(&mut buf)
                    .map_err(|e| read_failed(&archive_path(), e))?;
                buf.truncate(copy.size as usize);
                Ok(Some(buf))
            }
        }
    }
}
