use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use paragon_formats::erf;

use crate::pak;

use super::{DirectoryData, DirectoryRead, KeptDirectory};

/// Binary archive directory cache magic and format version.
/// Version 2 stores mtime as nanoseconds since `UNIX_EPOCH` (distinguishing it from DAOLib C++'s version 1
/// which used MSVC `file_time_type` ticks).
/// Version 3 additionally persisted ERF V2.2 `module_id` and `password_digest` on each archive header.
/// Version 4 additionally stores `(name, offset, packed, size)` per archive entry so reopening an archive requires
/// no directory re-parse (for both plain and encrypted V2.2 archives).
/// Version 5 adds a format tag (`0` = ERF/RIM, `1` = ZIP64 `.pak`) to cache `.pak` central directories too.
const CACHE_MAGIC: &[u8; 8] = b"DAOLIBAC";
const CACHE_VERSION: u32 = 5;
const KIND_ERF: u8 = 0;
const KIND_PAK: u8 = 1;
pub(super) const CACHE_FILE: &str = "archives.bin";

pub(super) fn load_kept(folder: &Path) -> HashMap<String, KeptDirectory> {
    fs::read(folder.join(CACHE_FILE))
        .ok()
        .and_then(|bytes| read_kept(&bytes))
        .unwrap_or_default()
}

pub(super) fn keep_directories(folder: &Path, reads: &[DirectoryRead], kept_before: usize) {
    let mut holding = 0usize;
    let mut changed = false;
    for read in reads {
        if read.directory.is_some() && !read.key.is_empty() {
            holding += 1;
            changed = changed || !read.kept;
        }
    }
    if !changed && holding == kept_before {
        return;
    }
    let mut bytes = Vec::new();
    bytes.extend_from_slice(CACHE_MAGIC);
    bytes.extend_from_slice(&CACHE_VERSION.to_le_bytes());
    bytes.extend_from_slice(&(holding as u32).to_le_bytes());
    for read in reads {
        let Some(directory) = &read.directory else {
            continue;
        };
        if read.key.is_empty() {
            continue;
        }
        write_str(&mut bytes, &read.key);
        bytes.extend_from_slice(&read.size.to_le_bytes());
        bytes.extend_from_slice(&read.written.to_le_bytes());
        match directory.as_ref() {
            DirectoryData::Erf { header, files } => {
                bytes.push(KIND_ERF);
                let ver: u32 = match header.version {
                    erf::Version::V20 => 0,
                    erf::Version::V22 => 1,
                };
                bytes.extend_from_slice(&ver.to_le_bytes());
                bytes.extend_from_slice(&header.count.to_le_bytes());
                bytes.extend_from_slice(&header.flags.to_le_bytes());
                bytes.extend_from_slice(&header.module_id.to_le_bytes());
                bytes.extend_from_slice(&header.password_digest);
                bytes.extend_from_slice(&(files.len() as u32).to_le_bytes());
                for (name, offset, packed, size) in files {
                    write_str(&mut bytes, name);
                    bytes.extend_from_slice(&offset.to_le_bytes());
                    bytes.extend_from_slice(&packed.to_le_bytes());
                    bytes.extend_from_slice(&size.to_le_bytes());
                }
            }
            DirectoryData::Pak { files } => {
                bytes.push(KIND_PAK);
                bytes.extend_from_slice(&(files.len() as u32).to_le_bytes());
                for (name, meta) in files {
                    write_str(&mut bytes, name);
                    bytes.extend_from_slice(&meta.local_header_offset.to_le_bytes());
                    bytes.extend_from_slice(&meta.compressed_size.to_le_bytes());
                    bytes.extend_from_slice(&meta.uncompressed_size.to_le_bytes());
                    bytes.extend_from_slice(&meta.method.to_le_bytes());
                    bytes.extend_from_slice(&meta.crc32.to_le_bytes());
                }
            }
        }
    }

    let _ = fs::create_dir_all(folder);
    let stamp = system_time_to_i64(SystemTime::now()) as u64;
    let pid = std::process::id();
    let tmp = folder.join(format!("{CACHE_FILE}.{pid}.{stamp}.tmp"));
    if fs::write(&tmp, &bytes).is_err() {
        let _ = fs::remove_file(&tmp);
        return;
    }
    if fs::rename(&tmp, folder.join(CACHE_FILE)).is_err() {
        let _ = fs::remove_file(&tmp);
    }
}

fn write_str(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&(s.len() as u32).to_le_bytes());
    out.extend_from_slice(s.as_bytes());
}

fn read_kept(bytes: &[u8]) -> Option<HashMap<String, KeptDirectory>> {
    if bytes.len() < 16 || &bytes[..8] != CACHE_MAGIC {
        return None;
    }
    let mut at = 8usize;
    let version = read_u32(bytes, &mut at)?;
    let count = read_u32(bytes, &mut at)? as usize;
    if version != CACHE_VERSION || count > (bytes.len() - at) / 25 {
        return None;
    }
    let mut dirs = HashMap::with_capacity(count);
    for _ in 0..count {
        let path = read_str(bytes, &mut at)?;
        let size = read_u64(bytes, &mut at)?;
        let written = read_i64(bytes, &mut at)?;
        let kind = *bytes.get(at)?;
        at += 1;
        let directory = match kind {
            KIND_ERF => {
                let ver = read_u32(bytes, &mut at)?;
                let entry_count = read_u32(bytes, &mut at)?;
                let flags = read_u32(bytes, &mut at)?;
                let module_id = read_u32(bytes, &mut at)?;
                let digest_slice = bytes.get(at..at + 16)?;
                at += 16;
                let mut password_digest = [0u8; 16];
                password_digest.copy_from_slice(digest_slice);
                let file_count = read_u32(bytes, &mut at)? as usize;
                let version = match ver {
                    0 => erf::Version::V20,
                    1 => erf::Version::V22,
                    _ => return None,
                };
                if file_count > (bytes.len() - at) / 16 {
                    return None;
                }
                let header = erf::Header {
                    version,
                    count: entry_count,
                    flags,
                    module_id,
                    password_digest,
                };
                let readable = header.readable();
                let mut files = Vec::with_capacity(file_count);
                for _ in 0..file_count {
                    let name = read_str(bytes, &mut at)?;
                    let offset = read_u32(bytes, &mut at)?;
                    let packed = read_u32(bytes, &mut at)?;
                    let fsize = read_u32(bytes, &mut at)?;
                    let stored_len = if readable { fsize } else { packed };
                    if u64::from(offset)
                        .checked_add(u64::from(stored_len))
                        .is_none_or(|end| end > size)
                    {
                        return None;
                    }
                    files.push((name, offset, packed, fsize));
                }
                DirectoryData::Erf { header, files }
            }
            KIND_PAK => {
                let file_count = read_u32(bytes, &mut at)? as usize;
                if file_count > (bytes.len() - at) / 34 {
                    return None;
                }
                let mut files = Vec::with_capacity(file_count);
                for _ in 0..file_count {
                    let name = read_str(bytes, &mut at)?;
                    let local_header_offset = read_u64(bytes, &mut at)?;
                    let compressed_size = read_u64(bytes, &mut at)?;
                    let uncompressed_size = read_u64(bytes, &mut at)?;
                    let method = read_u16(bytes, &mut at)?;
                    let crc32 = read_u32(bytes, &mut at)?;
                    if local_header_offset.checked_add(30).is_none_or(|end| end > size) || compressed_size > size {
                        return None;
                    }
                    files.push((
                        name,
                        pak::EntryMeta {
                            local_header_offset,
                            compressed_size,
                            uncompressed_size,
                            method,
                            crc32,
                        },
                    ));
                }
                DirectoryData::Pak { files }
            }
            _ => return None,
        };
        dirs.insert(
            path,
            KeptDirectory {
                size,
                written,
                directory: Arc::new(directory),
            },
        );
    }
    (at == bytes.len()).then_some(dirs)
}

fn read_u16(bytes: &[u8], at: &mut usize) -> Option<u16> {
    let slice = bytes.get(*at..*at + 2)?;
    *at += 2;
    Some(u16::from_le_bytes(slice.try_into().ok()?))
}

fn read_u32(bytes: &[u8], at: &mut usize) -> Option<u32> {
    let slice = bytes.get(*at..*at + 4)?;
    *at += 4;
    Some(u32::from_le_bytes(slice.try_into().ok()?))
}

fn read_u64(bytes: &[u8], at: &mut usize) -> Option<u64> {
    let slice = bytes.get(*at..*at + 8)?;
    *at += 8;
    Some(u64::from_le_bytes(slice.try_into().ok()?))
}

fn read_i64(bytes: &[u8], at: &mut usize) -> Option<i64> {
    let slice = bytes.get(*at..*at + 8)?;
    *at += 8;
    Some(i64::from_le_bytes(slice.try_into().ok()?))
}

fn read_str(bytes: &[u8], at: &mut usize) -> Option<String> {
    let len = read_u32(bytes, at)? as usize;
    let slice = bytes.get(*at..*at + len)?;
    *at += len;
    String::from_utf8(slice.to_vec()).ok()
}

pub(super) fn system_time_to_i64(t: SystemTime) -> i64 {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_nanos().min(i64::MAX as u128) as i64,
        Err(e) => -(e.duration().as_nanos().min(i64::MAX as u128) as i64),
    }
}
