//! STOPGAP (#30): an FMOD Ex sample bank's (`.fsb`, FSB4) table of samples, read here only until
//! DAOLib's core reads the game's audio (DAOLib dev/PARAGON_AUDIO.md asks lib-agent for the reader
//! of FSB4 and FEV1). It is kept to what the voice needs: a sample found by its name and its bytes
//! handed over as they are stored. The game's voice-over is MPEG audio (layer III, 24 kHz, mono)
//! in every VO bank, and MPEG frames need no more than their bytes; the sound banks' IMA ADPCM and
//! everything the event projects (`.fev`) say are left to core. Delete this file when core has it.
//!
//! The layout, read from the install's banks (all 9,052 are FSB4, version 0x00040000, header mode
//! 0x20): a 48-byte header (`FSB4`, the sample count, the size of the sample headers, the size of
//! the data, the version, the header's mode, eight zeros, a 16-byte hash), then a header per
//! sample, then each sample's data in order (every stored length in the game's banks is a multiple
//! of 32; one that is not is taken as padded to 32). A sample's header: its size
//! (u16, 80 with nothing after), its name (30 bytes, NUL-padded: `<strref>_m.wav` in a VO bank),
//! its length in samples, its stored length in bytes, its loop's start and end, its mode (bit
//! 0x200 MPEG, 0x400000 IMA ADPCM, 0x20 mono, 0x40 stereo, 0x100000 3-D), its default rate, volume,
//! pan and priority, its channels, its 3-D minimum and maximum distance, and three variations.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// The mode bit of a sample stored as MPEG audio.
const MODE_MPEG: u32 = 0x0000_0200;

/// One sample of a bank, as its header says.
#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    pub name: String,
    /// Its length in samples (per channel), and its rate: its length in time is their quotient.
    pub frames: u32,
    pub rate: u32,
    pub channels: u16,
    pub mode: u32,
    /// Where its stored bytes start in the file, and how many there are.
    pub offset: u64,
    pub size: u32,
}

impl Sample {
    pub fn seconds(&self) -> f32 {
        if self.rate == 0 {
            0.0
        } else {
            self.frames as f32 / self.rate as f32
        }
    }

    pub fn is_mpeg(&self) -> bool {
        self.mode & MODE_MPEG != 0
    }
}

/// A bank's samples, read from its headers; the data is read from the file when asked.
#[derive(Debug)]
pub struct Bank {
    path: PathBuf,
    pub samples: Vec<Sample>,
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// The samples of a bank from its header and sample headers (the file's first bytes, at least
/// 48 plus the sample headers' size).
pub fn samples(head: &[u8]) -> Result<Vec<Sample>, String> {
    if head.get(..4) != Some(b"FSB4") {
        return Err("not an FSB4 bank".into());
    }
    let count = u32_at(head, 4).ok_or("short header")? as usize;
    let headers = u32_at(head, 8).ok_or("short header")? as usize;
    let mode = u32_at(head, 20).ok_or("short header")?;
    if mode & 0x2 != 0 {
        // Basic headers (only the first sample's whole) are in none of the game's banks.
        return Err("basic sample headers are not read".into());
    }
    let table = head.get(48..48 + headers).ok_or("short sample headers")?;
    let mut out = Vec::with_capacity(count);
    let (mut at, mut data) = (0usize, 48 + headers as u64);
    for _ in 0..count {
        let size = u16_at(table, at).ok_or("short sample header")? as usize;
        if size < 80 {
            return Err(format!("sample header of {size} bytes"));
        }
        let name = table.get(at + 2..at + 32).ok_or("short sample header")?;
        let name = name.split(|&c| c == 0).next().unwrap_or_default();
        let stored = u32_at(table, at + 36).ok_or("short sample header")?;
        let sample = Sample {
            name: String::from_utf8_lossy(name).into_owned(),
            frames: u32_at(table, at + 32).ok_or("short sample header")?,
            mode: u32_at(table, at + 48).ok_or("short sample header")?,
            rate: u32_at(table, at + 52).ok_or("short sample header")?,
            channels: u16_at(table, at + 62).ok_or("short sample header")?,
            offset: data,
            size: stored,
        };
        // Each sample's data padded to 32 bytes (the game's are all multiples of 32 already).
        data += u64::from(stored).div_ceil(32) * 32;
        out.push(sample);
        at += size;
    }
    Ok(out)
}

impl Bank {
    /// Reads a bank's headers.
    pub fn open(path: &Path) -> Result<Self, String> {
        let mut file = File::open(path).map_err(|e| e.to_string())?;
        let mut head = [0u8; 48];
        file.read_exact(&mut head).map_err(|e| e.to_string())?;
        let headers = u32_at(&head, 8).unwrap_or(0) as usize;
        let mut all = head.to_vec();
        all.resize(48 + headers, 0);
        file.read_exact(&mut all[48..]).map_err(|e| e.to_string())?;
        Ok(Self {
            path: path.to_path_buf(),
            samples: samples(&all)?,
        })
    }

    /// A sample by its name, without case.
    pub fn find(&self, name: &str) -> Option<&Sample> {
        self.samples.iter().find(|s| s.name.eq_ignore_ascii_case(name))
    }

    /// A sample's stored bytes.
    pub fn bytes(&self, sample: &Sample) -> Result<Vec<u8>, String> {
        let mut file = File::open(&self.path).map_err(|e| e.to_string())?;
        file.seek(SeekFrom::Start(sample.offset)).map_err(|e| e.to_string())?;
        let mut out = vec![0u8; sample.size as usize];
        file.read_exact(&mut out).map_err(|e| e.to_string())?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bank of the game's layout with two samples, made here (no game file in the repository).
    fn bank() -> Vec<u8> {
        let mut headers = Vec::new();
        for (name, frames, stored, mode, rate) in [
            ("124685_m.wav", 20736u32, 40u32, 0x0010_0220u32, 24000u32),
            ("36667_m.wav", 1152, 8, 0x0010_0220, 24000),
        ] {
            let mut h = vec![0u8; 80];
            h[..2].copy_from_slice(&80u16.to_le_bytes());
            h[2..2 + name.len()].copy_from_slice(name.as_bytes());
            h[32..36].copy_from_slice(&frames.to_le_bytes());
            h[36..40].copy_from_slice(&stored.to_le_bytes());
            h[48..52].copy_from_slice(&mode.to_le_bytes());
            h[52..56].copy_from_slice(&rate.to_le_bytes());
            h[62..64].copy_from_slice(&1u16.to_le_bytes());
            headers.extend(h);
        }
        let mut out = b"FSB4".to_vec();
        for v in [2u32, headers.len() as u32, 72, 0x0004_0000, 0x20] {
            out.extend(v.to_le_bytes());
        }
        out.resize(48, 0);
        out.extend(headers);
        out.extend([0xAAu8; 40]);
        out.resize(out.len() + 24, 0);
        out.extend([0xBBu8; 8]);
        out
    }

    #[test]
    fn samples_are_found_by_name_and_their_data_follows_padded_to_32_bytes() {
        let bytes = bank();
        let all = samples(&bytes).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].name, "124685_m.wav");
        assert!(all[0].is_mpeg());
        assert!((all[0].seconds() - 0.864).abs() < 1e-6);
        assert_eq!(all[0].offset, 48 + 160);
        assert_eq!(all[1].offset, 48 + 160 + 64);
        assert_eq!(&bytes[all[1].offset as usize..][..8], &[0xBB; 8]);
    }

    #[test]
    fn what_is_not_a_bank_is_refused() {
        assert!(samples(b"FSB5....").is_err());
        assert!(samples(b"FSB4").is_err());
    }
}
