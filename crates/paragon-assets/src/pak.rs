//! Pure-Rust ZIP / ZIP64 `.pak` archive reader with lock-free positioned reads.
//!
//! Supports `STORE` (0), `DEFLATE` (8), and `ZSTD` (93) compression methods across Windows, macOS, and Linux,
//! verifying CRC-32 and uncompressed sizes on every read. Central directory parsing reads the archive tail once
//! at mount time; individual asset reads use positioned I/O (`pread` / `seek_read`) with no per-archive lock.

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use crate::install::read_exact_at;

/// Uncompressed ZIP entry (`STORE`).
pub const METHOD_STORE: u16 = 0;
/// Raw Deflate ZIP entry (`DEFLATE`).
pub const METHOD_DEFLATE: u16 = 8;
/// Zstandard ZIP entry (`ZSTD`, PKWARE APPNOTE method 93).
pub const METHOD_ZSTD: u16 = 93;

const LFH_SIG: u32 = 0x0403_4B50;
const CD_SIG: u32 = 0x0201_4B50;
const EOCD_SIG: u32 = 0x0605_4B50;
const ZIP64_EOCD_SIG: u32 = 0x0606_4B50;
const ZIP64_LOCATOR_SIG: u32 = 0x0706_4B50;
const ZIP64_EXTRA_ID: u16 = 0x0001;

/// Upper bound on central directory size read into memory (256 MiB).
const MAX_CENTRAL_DIR_BYTES: u64 = 256 * 1024 * 1024;
/// Upper bound on a single decompressed entry (512 MiB).
const MAX_ENTRY_BYTES: u64 = 512 * 1024 * 1024;

/// Compact per-entry metadata needed to locate, decompress, and verify one `.pak` entry via positioned I/O.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntryMeta {
    pub local_header_offset: u64,
    pub compressed_size: u64,
    pub uncompressed_size: u64,
    pub method: u16,
    pub crc32: u32,
}

/// One file entry parsed from a `.pak` central directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Normalized forward-slash relative path inside the archive (e.g. `"override/foo.dds"`).
    pub path: String,
    /// Lowercased filename (basename) for flat DAO resource lookup (e.g. `"foo.dds"`).
    pub name: String,
    pub meta: EntryMeta,
}

/// Parsed central directory of a `.pak` (ZIP / ZIP64) archive.
#[derive(Clone, Debug, Default)]
pub struct Directory {
    pub entries: Vec<Entry>,
}

/// Opens `path` and reads its ZIP / ZIP64 central directory.
pub fn read_directory(path: &Path) -> io::Result<Directory> {
    let file = File::open(path)?;
    read_directory_from_file(&file)
}

/// Reads the ZIP / ZIP64 central directory from an open `file` using positioned I/O.
pub fn read_directory_from_file(file: &File) -> io::Result<Directory> {
    let file_len = file.metadata()?.len();
    if file_len < 22 {
        return Err(invalid("archive too small for ZIP EOCD"));
    }

    let tail_len = file_len.min(22 + 65_535) as usize;
    let tail_start = file_len - tail_len as u64;
    let mut tail = vec![0u8; tail_len];
    read_exact_at(file, tail_start, &mut tail)?;

    let eocd_rel = find_eocd(&tail).ok_or_else(|| invalid("missing ZIP EOCD signature"))?;
    let eocd = &tail[eocd_rel..];
    let eocd_offset = tail_start + eocd_rel as u64;

    let disk_num = u16_le(eocd, 4);
    let cd_disk = u16_le(eocd, 6);
    let total_entries_16 = u16_le(eocd, 10);
    let cd_size_32 = u32_le(eocd, 12);
    let cd_offset_32 = u32_le(eocd, 16);

    let needs_zip64 = total_entries_16 == u16::MAX || cd_size_32 == u32::MAX || cd_offset_32 == u32::MAX;
    let (total_entries, cd_size, cd_offset) = if let Some(loc_off) = eocd_offset.checked_sub(20) {
        let mut loc = [0u8; 20];
        read_exact_at(file, loc_off, &mut loc)?;
        if u32_le(&loc, 0) == ZIP64_LOCATOR_SIG {
            let z64_off = u64_le(&loc, 8);
            let total_disks = u32_le(&loc, 16);
            if total_disks > 1 {
                return Err(invalid("multi-disk ZIP64 archives are not supported"));
            }
            if z64_off.checked_add(56).is_none_or(|end| end > file_len) {
                return Err(invalid("ZIP64 EOCD exceeds file size"));
            }
            let mut z64 = [0u8; 56];
            read_exact_at(file, z64_off, &mut z64)?;
            if u32_le(&z64, 0) != ZIP64_EOCD_SIG {
                return Err(invalid("invalid ZIP64 EOCD signature"));
            }
            if u32_le(&z64, 16) != 0 || u32_le(&z64, 20) != 0 {
                return Err(invalid("multi-disk ZIP64 archives are not supported"));
            }
            (u64_le(&z64, 32), u64_le(&z64, 40), u64_le(&z64, 48))
        } else if needs_zip64 {
            return Err(invalid("ZIP64 sentinel fields without ZIP64 locator"));
        } else {
            if disk_num != 0 || cd_disk != 0 {
                return Err(invalid("multi-disk ZIP archives are not supported"));
            }
            (
                u64::from(total_entries_16),
                u64::from(cd_size_32),
                u64::from(cd_offset_32),
            )
        }
    } else if needs_zip64 {
        return Err(invalid("ZIP64 sentinel fields without room for locator"));
    } else {
        if disk_num != 0 || cd_disk != 0 {
            return Err(invalid("multi-disk ZIP archives are not supported"));
        }
        (
            u64::from(total_entries_16),
            u64::from(cd_size_32),
            u64::from(cd_offset_32),
        )
    };

    if cd_size > MAX_CENTRAL_DIR_BYTES {
        return Err(invalid("ZIP central directory exceeds size limit"));
    }
    if cd_offset.checked_add(cd_size).is_none_or(|end| end > file_len) {
        return Err(invalid("ZIP central directory exceeds file size"));
    }

    let mut cd = vec![0u8; cd_size as usize];
    read_exact_at(file, cd_offset, &mut cd)?;

    let max_possible = cd.len() / 46;
    if total_entries > max_possible as u64 {
        return Err(invalid("ZIP entry count exceeds central directory size"));
    }

    let mut entries = Vec::with_capacity(total_entries as usize);
    let mut at = 0usize;
    for _ in 0..total_entries {
        if at + 46 > cd.len() || u32_le(&cd, at) != CD_SIG {
            return Err(invalid("invalid ZIP central directory entry"));
        }
        let flags = u16_le(&cd, at + 8);
        let method = u16_le(&cd, at + 10);
        let crc32 = u32_le(&cd, at + 16);
        let comp_32 = u32_le(&cd, at + 20);
        let uncomp_32 = u32_le(&cd, at + 24);
        let name_len = usize::from(u16_le(&cd, at + 28));
        let extra_len = usize::from(u16_le(&cd, at + 30));
        let comment_len = usize::from(u16_le(&cd, at + 32));
        let disk_start_16 = u16_le(&cd, at + 34);
        let local_off_32 = u32_le(&cd, at + 42);

        let name_start = at + 46;
        let extra_start = name_start + name_len;
        let next = extra_start + extra_len + comment_len;
        if next > cd.len() {
            return Err(invalid("truncated ZIP central directory entry"));
        }
        let raw_name = &cd[name_start..extra_start];
        let extra = &cd[extra_start..extra_start + extra_len];
        at = next;

        // Skip encrypted entries, unsupported compression methods, directories, and unsafe paths.
        if (flags & 0x1) != 0 || !matches!(method, METHOD_STORE | METHOD_DEFLATE | METHOD_ZSTD) {
            continue;
        }
        let Ok(raw_str) = std::str::from_utf8(raw_name) else {
            continue;
        };
        if raw_str.ends_with('/') || raw_str.ends_with('\\') {
            continue;
        }
        let Some(path) = normalize_archive_path(raw_str) else {
            continue;
        };
        let Some((uncompressed_size, compressed_size, local_header_offset)) =
            resolve_zip64_fields(extra, uncomp_32, comp_32, local_off_32, disk_start_16)
        else {
            return Err(invalid("invalid ZIP64 extra field"));
        };
        if local_header_offset.checked_add(30).is_none_or(|end| end > file_len) || compressed_size > file_len {
            return Err(invalid("ZIP entry offset or size exceeds file size"));
        }
        let name = path.rsplit('/').next().unwrap_or(&path).to_ascii_lowercase();
        entries.push(Entry {
            path,
            name,
            meta: EntryMeta {
                local_header_offset,
                compressed_size,
                uncompressed_size,
                method,
                crc32,
            },
        });
    }

    Ok(Directory { entries })
}

/// Reads, decompresses, and CRC-32 verifies one `.pak` entry using lock-free positioned I/O on `file`.
pub fn read_entry_meta_from_file(file: &File, file_len: u64, meta: &EntryMeta) -> io::Result<Vec<u8>> {
    if meta.uncompressed_size > MAX_ENTRY_BYTES {
        return Err(invalid("ZIP entry exceeds maximum supported uncompressed size"));
    }
    if meta
        .local_header_offset
        .checked_add(30)
        .is_none_or(|end| end > file_len)
    {
        return Err(invalid("ZIP local file header exceeds file size"));
    }
    let mut lfh = [0u8; 30];
    read_exact_at(file, meta.local_header_offset, &mut lfh)?;
    if u32_le(&lfh, 0) != LFH_SIG {
        return Err(invalid("invalid ZIP local file header signature"));
    }
    let lfh_name_len = u64::from(u16_le(&lfh, 26));
    let lfh_extra_len = u64::from(u16_le(&lfh, 28));
    let data_offset = meta
        .local_header_offset
        .checked_add(30)
        .and_then(|o| o.checked_add(lfh_name_len))
        .and_then(|o| o.checked_add(lfh_extra_len))
        .ok_or_else(|| invalid("ZIP data offset overflow"))?;
    let data_end = data_offset
        .checked_add(meta.compressed_size)
        .ok_or_else(|| invalid("ZIP data end overflow"))?;
    if data_end > file_len {
        return Err(invalid("ZIP entry data exceeds file size"));
    }

    let mut packed = vec![0u8; meta.compressed_size as usize];
    read_exact_at(file, data_offset, &mut packed)?;

    let expected_len = meta.uncompressed_size as usize;
    let out = match meta.method {
        METHOD_STORE => {
            if packed.len() != expected_len {
                return Err(invalid("ZIP STORE entry size mismatch"));
            }
            packed
        }
        METHOD_DEFLATE => {
            let mut decoder = flate2::read::DeflateDecoder::new(&packed[..]);
            read_exact_uncompressed(&mut decoder, expected_len)?
        }
        METHOD_ZSTD => {
            let mut decoder = ruzstd::decoding::StreamingDecoder::new(&packed[..])
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
            read_exact_uncompressed(&mut decoder, expected_len)?
        }
        other => return Err(invalid(format!("unsupported ZIP compression method {other}"))),
    };

    if crc32fast::hash(&out) != meta.crc32 {
        return Err(invalid("ZIP entry CRC-32 mismatch"));
    }
    Ok(out)
}

/// Reads a single relative path inside `archive_path` (case-insensitive, rejecting absolute paths and `..`).
/// Returns `Ok(None)` if the entry does not exist in the archive.
pub fn read_entry_by_path(archive_path: &Path, rel_path: &str) -> io::Result<Option<Vec<u8>>> {
    let Some(wanted) = normalize_archive_path(rel_path) else {
        return Err(invalid(format!("unsafe archive entry path {rel_path:?}")));
    };
    let file = File::open(archive_path)?;
    let file_len = file.metadata()?.len();
    let dir = read_directory_from_file(&file)?;
    let Some(entry) = dir.entries.iter().find(|e| e.path.eq_ignore_ascii_case(&wanted)) else {
        return Ok(None);
    };
    read_entry_meta_from_file(&file, file_len, &entry.meta).map(Some)
}

/// Normalizes a relative archive path to forward slashes, rejecting empty, absolute, drive-prefixed, or `..` paths.
pub(crate) fn normalize_archive_path(raw: &str) -> Option<String> {
    if raw.is_empty() || raw.starts_with('/') || raw.starts_with('\\') {
        return None;
    }
    let mut parts = Vec::new();
    for seg in raw.split(['/', '\\']) {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." || seg.contains(':') {
            return None;
        }
        parts.push(seg);
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

fn read_exact_uncompressed(reader: &mut impl Read, expected_len: usize) -> io::Result<Vec<u8>> {
    let mut out = Vec::with_capacity(expected_len);
    let limit = (expected_len as u64).saturating_add(1);
    reader.take(limit).read_to_end(&mut out)?;
    if out.len() != expected_len {
        return Err(invalid(format!(
            "ZIP decompressed size mismatch: got {}, expected {expected_len}",
            out.len()
        )));
    }
    Ok(out)
}

fn find_eocd(tail: &[u8]) -> Option<usize> {
    if tail.len() < 22 {
        return None;
    }
    for pos in (0..=tail.len() - 22).rev() {
        if u32_le(tail, pos) == EOCD_SIG {
            let comment_len = usize::from(u16_le(tail, pos + 20));
            if pos + 22 + comment_len == tail.len() {
                return Some(pos);
            }
        }
    }
    None
}

fn resolve_zip64_fields(
    extra: &[u8],
    uncomp_32: u32,
    comp_32: u32,
    local_off_32: u32,
    disk_start_16: u16,
) -> Option<(u64, u64, u64)> {
    let need_uncomp = uncomp_32 == u32::MAX;
    let need_comp = comp_32 == u32::MAX;
    let need_off = local_off_32 == u32::MAX;
    let need_disk = disk_start_16 == u16::MAX;
    if !need_uncomp && !need_comp && !need_off && !need_disk {
        return Some((u64::from(uncomp_32), u64::from(comp_32), u64::from(local_off_32)));
    }
    let mut at = 0usize;
    while at + 4 <= extra.len() {
        let id = u16_le(extra, at);
        let len = usize::from(u16_le(extra, at + 2));
        at += 4;
        if at + len > extra.len() {
            return None;
        }
        if id == ZIP64_EXTRA_ID {
            let mut f = &extra[at..at + len];
            let take_u64 = |slice: &mut &[u8]| -> Option<u64> {
                if slice.len() < 8 {
                    return None;
                }
                let v = u64::from_le_bytes(slice[..8].try_into().ok()?);
                *slice = &slice[8..];
                Some(v)
            };
            let uncomp = if need_uncomp {
                take_u64(&mut f)?
            } else {
                u64::from(uncomp_32)
            };
            let comp = if need_comp {
                take_u64(&mut f)?
            } else {
                u64::from(comp_32)
            };
            let off = if need_off {
                take_u64(&mut f)?
            } else {
                u64::from(local_off_32)
            };
            if need_disk && (f.len() < 4 || u32::from_le_bytes(f[..4].try_into().ok()?) != 0) {
                return None;
            }
            return Some((uncomp, comp, off));
        }
        at += len;
    }
    None
}

fn invalid(msg: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}

#[inline]
fn u16_le(buf: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([buf[at], buf[at + 1]])
}

#[inline]
fn u32_le(buf: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([buf[at], buf[at + 1], buf[at + 2], buf[at + 3]])
}

#[inline]
fn u64_le(buf: &[u8], at: usize) -> u64 {
    u64::from_le_bytes([
        buf[at],
        buf[at + 1],
        buf[at + 2],
        buf[at + 3],
        buf[at + 4],
        buf[at + 5],
        buf[at + 6],
        buf[at + 7],
    ])
}

/// Builds a valid ZIP (or ZIP64 when `force_zip64` is true) `.pak` archive in memory for testing.
/// Supports [`METHOD_STORE`], [`METHOD_DEFLATE`], and [`METHOD_ZSTD`].
#[doc(hidden)]
pub fn build_test_pak(entries: &[(&str, &[u8], u16)], force_zip64: bool) -> Vec<u8> {
    use std::io::Write;

    let mut out = Vec::new();
    let mut cd = Vec::new();

    for &(name, data, method) in entries {
        let crc = crc32fast::hash(data);
        let packed = match method {
            METHOD_STORE => data.to_vec(),
            METHOD_DEFLATE => {
                let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
                enc.write_all(data).unwrap();
                enc.finish().unwrap()
            }
            METHOD_ZSTD => ruzstd::encoding::compress_to_vec(data, ruzstd::encoding::CompressionLevel::Fastest),
            other => panic!("unsupported test method {other}"),
        };

        let local_offset = out.len() as u64;
        let name_bytes = name.as_bytes();
        let uncomp_u64 = data.len() as u64;
        let comp_u64 = packed.len() as u64;

        let mut lfh_extra = Vec::new();
        let (lfh_comp, lfh_uncomp) = if force_zip64 {
            lfh_extra.extend_from_slice(&ZIP64_EXTRA_ID.to_le_bytes());
            lfh_extra.extend_from_slice(&16u16.to_le_bytes());
            lfh_extra.extend_from_slice(&uncomp_u64.to_le_bytes());
            lfh_extra.extend_from_slice(&comp_u64.to_le_bytes());
            (u32::MAX, u32::MAX)
        } else {
            (comp_u64 as u32, uncomp_u64 as u32)
        };

        // Local file header
        out.extend_from_slice(&LFH_SIG.to_le_bytes());
        out.extend_from_slice(&(if force_zip64 { 45u16 } else { 20u16 }).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0u16.to_le_bytes()); // mod date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&lfh_comp.to_le_bytes());
        out.extend_from_slice(&lfh_uncomp.to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&(lfh_extra.len() as u16).to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(&lfh_extra);
        out.extend_from_slice(&packed);

        let mut cd_extra = Vec::new();
        let (cd_comp, cd_uncomp, cd_off) = if force_zip64 {
            cd_extra.extend_from_slice(&ZIP64_EXTRA_ID.to_le_bytes());
            cd_extra.extend_from_slice(&24u16.to_le_bytes());
            cd_extra.extend_from_slice(&uncomp_u64.to_le_bytes());
            cd_extra.extend_from_slice(&comp_u64.to_le_bytes());
            cd_extra.extend_from_slice(&local_offset.to_le_bytes());
            (u32::MAX, u32::MAX, u32::MAX)
        } else {
            (comp_u64 as u32, uncomp_u64 as u32, local_offset as u32)
        };

        // Central directory header
        cd.extend_from_slice(&CD_SIG.to_le_bytes());
        cd.extend_from_slice(&(if force_zip64 { 45u16 } else { 20u16 }).to_le_bytes());
        cd.extend_from_slice(&(if force_zip64 { 45u16 } else { 20u16 }).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes()); // flags
        cd.extend_from_slice(&method.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&crc.to_le_bytes());
        cd.extend_from_slice(&cd_comp.to_le_bytes());
        cd.extend_from_slice(&cd_uncomp.to_le_bytes());
        cd.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        cd.extend_from_slice(&(cd_extra.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes()); // comment len
        cd.extend_from_slice(&0u16.to_le_bytes()); // disk start
        cd.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        cd.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        cd.extend_from_slice(&cd_off.to_le_bytes());
        cd.extend_from_slice(name_bytes);
        cd.extend_from_slice(&cd_extra);
    }

    let cd_offset = out.len() as u64;
    let cd_size = cd.len() as u64;
    let count = entries.len() as u64;
    out.extend_from_slice(&cd);

    if force_zip64 {
        let z64_offset = out.len() as u64;
        out.extend_from_slice(&ZIP64_EOCD_SIG.to_le_bytes());
        out.extend_from_slice(&44u64.to_le_bytes()); // size of remaining record
        out.extend_from_slice(&45u16.to_le_bytes()); // version made by
        out.extend_from_slice(&45u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0u32.to_le_bytes()); // disk num
        out.extend_from_slice(&0u32.to_le_bytes()); // cd disk
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());

        // ZIP64 EOCD locator
        out.extend_from_slice(&ZIP64_LOCATOR_SIG.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&z64_offset.to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes());

        // Classic EOCD with ZIP64 sentinels
        out.extend_from_slice(&EOCD_SIG.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&u16::MAX.to_le_bytes());
        out.extend_from_slice(&u16::MAX.to_le_bytes());
        out.extend_from_slice(&u32::MAX.to_le_bytes());
        out.extend_from_slice(&u32::MAX.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
    } else {
        out.extend_from_slice(&EOCD_SIG.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(count as u16).to_le_bytes());
        out.extend_from_slice(&(count as u16).to_le_bytes());
        out.extend_from_slice(&(cd_size as u32).to_le_bytes());
        out.extend_from_slice(&(cd_offset as u32).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_pak(label: &str, bytes: &[u8]) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("paragon_pak_test_{label}_{}.pak", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn reads_store_deflate_and_zstd_in_classic_and_zip64() {
        let payload_store = b"stored payload bytes".as_slice();
        let payload_deflate = b"deflated payload repeated repeated repeated repeated!".as_slice();
        let payload_zstd = vec![0xABu8; 4096];

        for (label, force_zip64) in [("classic", false), ("zip64", true)] {
            let bytes = build_test_pak(
                &[
                    ("override/a_store.dds", payload_store, METHOD_STORE),
                    ("override/sub/B_Deflate.DDS", payload_deflate, METHOD_DEFLATE),
                    ("override/c_zstd.dds", &payload_zstd, METHOD_ZSTD),
                    ("../escape.dds", b"evil", METHOD_STORE),
                ],
                force_zip64,
            );
            let path = temp_pak(label, &bytes);
            let file = File::open(&path).unwrap();
            let file_len = file.metadata().unwrap().len();
            let dir = read_directory_from_file(&file).expect(label);

            // Path traversal entry must be skipped.
            assert_eq!(dir.entries.len(), 3, "{label}");
            assert_eq!(dir.entries[0].name, "a_store.dds");
            assert_eq!(dir.entries[1].name, "b_deflate.dds");
            assert_eq!(dir.entries[2].name, "c_zstd.dds");

            assert_eq!(
                read_entry_meta_from_file(&file, file_len, &dir.entries[0].meta).unwrap(),
                payload_store
            );
            assert_eq!(
                read_entry_meta_from_file(&file, file_len, &dir.entries[1].meta).unwrap(),
                payload_deflate
            );
            assert_eq!(
                read_entry_meta_from_file(&file, file_len, &dir.entries[2].meta).unwrap(),
                payload_zstd
            );

            // Case-insensitive path lookup works and rejects traversal.
            assert_eq!(
                read_entry_by_path(&path, "OVERRIDE/SUB/b_deflate.dds")
                    .unwrap()
                    .as_deref(),
                Some(payload_deflate)
            );
            assert!(read_entry_by_path(&path, "../escape.dds").is_err());

            let _ = std::fs::remove_file(&path);
        }
    }

    #[test]
    fn detects_crc_corruption() {
        let mut bytes = build_test_pak(&[("test.dds", b"hello world", METHOD_STORE)], false);
        // Flip one byte inside the stored payload right after the 30 + 8 byte local header.
        bytes[38] ^= 0xFF;
        let path = temp_pak("corrupt", &bytes);
        let file = File::open(&path).unwrap();
        let file_len = file.metadata().unwrap().len();
        let dir = read_directory_from_file(&file).unwrap();
        let err = read_entry_meta_from_file(&file, file_len, &dir.entries[0].meta).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        let _ = std::fs::remove_file(&path);
    }
}
