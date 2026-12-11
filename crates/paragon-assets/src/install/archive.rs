use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use paragon_formats::erf;

use super::{
    CopyRecord, DirectoryData, DirectoryRead, InstallIndex, KeptDirectory, LOOSE, PendingArchive, ReadFailure,
    SourceKind, Unused, path_to_slash,
};

/// Number of archive file handles kept open in the LRU read cache.
const OPEN_KEPT: usize = 32;

/// An open ERF/RIM archive kept in the LRU cache. Positioned reads (`read_at` / `seek_read`) on `file`
/// require no lock once the `Arc<OpenArchive>` is cloned out of the cache.
pub(super) struct OpenArchive {
    pub(super) file: File,
    pub(super) header: erf::Header,
    /// `(offset, packed, size)` for each entry in directory order.
    pub(super) entries: Vec<(u32, u32, u32)>,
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

    let Some(dir) = read_erf_directory(&pending.path) else {
        return out;
    };
    let files = dir
        .entries
        .into_iter()
        .map(|mut entry| {
            entry.name.make_ascii_lowercase();
            (entry.name, entry.size)
        })
        .collect();
    out.directory = Some(Arc::new(DirectoryData {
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
    let mut dir_buf = vec![0u8; dir_size];
    read_exact_at(file, 0, &mut dir_buf)?;
    erf::Directory::read(&dir_buf).map_err(invalid)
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
        self.read_inner(name, false)
    }

    /// Reads the bytes of the first usable copy of `name`, skipping DAOLib plugin overrides.
    pub(crate) fn read_shipped(&self, name: &str) -> Result<Vec<u8>, ReadFailure> {
        self.read_inner(name, true)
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

    pub(super) fn readable(&self, copy: &CopyRecord) -> bool {
        if copy.archive == LOOSE {
            return true;
        }
        let archive = &self.archives[copy.archive as usize];
        self.can_read_header(&archive.header)
            || archive
                .copied
                .get(copy.entry as usize)
                .is_some_and(|name| !name.is_empty())
    }

    fn read_inner(&self, name: &str, shipped: bool) -> Result<Vec<u8>, ReadFailure> {
        let Some(copies) = self.find(name) else {
            return Err(ReadFailure::NotFound(format!("no resource {name}")));
        };
        for copy in copies {
            if !matches!(copy.unused, Unused::No | Unused::Level) {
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
            let Some(mut file) = optional_file(&path, File::open(&path))? else {
                return Ok(None);
            };
            let mut buf = vec![0u8; copy.size as usize];
            file.read_exact(&mut buf).map_err(|e| read_failed(&path, e))?;
            return Ok(Some(buf));
        }

        let record = &self.archives[copy.archive as usize];
        if let Some(plain_name) = record.copied.get(copy.entry as usize).filter(|s| !s.is_empty())
            && let Some(copies_dir) = &record.copies
        {
            let path = copies_dir.join(plain_name);
            return optional_file(&path, fs::read(&path));
        }

        let archive_path = || {
            self.base_folder(self.sources[copy.source as usize].base)
                .join(&record.path)
        };
        let opened = self.get_or_open_archive(copy.archive, archive_path)?;
        let Some(opened) = opened else {
            return Ok(None);
        };
        let Some(&(offset, packed, size)) = opened.entries.get(copy.entry as usize) else {
            return Err(read_failed(
                &archive_path(),
                format_args!("missing archive entry {}", copy.entry),
            ));
        };
        if opened.header.readable() {
            let mut buf = vec![0u8; size as usize];
            read_exact_at(&opened.file, u64::from(offset), &mut buf).map_err(|e| read_failed(&archive_path(), e))?;
            Ok(Some(buf))
        } else if let Some(cipher) = self.keys.cipher_for(&opened.header) {
            if !packed.is_multiple_of(8) || size > packed {
                return Err(read_failed(
                    &archive_path(),
                    format_args!("invalid encrypted entry sizes: size={size}, packed={packed}"),
                ));
            }
            let mut buf = vec![0u8; packed as usize];
            read_exact_at(&opened.file, u64::from(offset), &mut buf).map_err(|e| read_failed(&archive_path(), e))?;
            cipher
                .decrypt_in_place(&mut buf)
                .map_err(|e| read_failed(&archive_path(), e))?;
            buf.truncate(size as usize);
            Ok(Some(buf))
        } else {
            Ok(None)
        }
    }

    fn get_or_open_archive(
        &self,
        archive_idx: u32,
        path: impl FnOnce() -> PathBuf,
    ) -> Result<Option<Arc<OpenArchive>>, String> {
        {
            let mut open = self.open.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(pos) = open.iter().position(|(idx, _)| *idx == archive_idx) {
                let entry = open.remove(pos);
                let arc = Arc::clone(&entry.1);
                open.insert(0, entry);
                return Ok(Some(arc));
            }
        }

        // Open and parse directory outside the lock so concurrent reads of different archives overlap.
        let path = path();
        let Some(file) = optional_file(&path, File::open(&path))? else {
            return Ok(None);
        };
        let dir = read_erf_directory_from_file(&file).map_err(|e| read_failed(&path, e))?;
        let opened = OpenArchive {
            file,
            header: dir.header,
            entries: dir
                .entries
                .into_iter()
                .map(|entry| (entry.offset, entry.packed, entry.size))
                .collect(),
        };
        {
            let mut open = self.open.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(pos) = open.iter().position(|(idx, _)| *idx == archive_idx) {
                let entry = open.remove(pos);
                let existing = Arc::clone(&entry.1);
                open.insert(0, entry);
                return Ok(Some(existing));
            }
            let arc = Arc::new(opened);
            open.insert(0, (archive_idx, Arc::clone(&arc)));
            if open.len() > OPEN_KEPT {
                open.pop();
            }
            Ok(Some(arc))
        }
    }
}
