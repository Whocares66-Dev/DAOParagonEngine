//! The renderer's Bink movie player (`Renderer::MoviePlayerInternal`): what of its pacing is a rule rather than the decoder's
//! work. The host decodes every frame in order and shows the latest one whose time has come (Bink's `BinkWait` and
//! `BinkShouldSkip` in `MoviePlayerInternal::Update` 0x004685A0); what is left here is the movie's header, which the key frames
//! come from, and the jump ahead to a key frame that a movie well behind an external clock (a cut's) makes.

/// The signature a Bink 1 file starts with (the version letter follows it).
const BINK_SIGNATURE: &[u8; 3] = b"BIK";

/// The bytes of a Bink 1 header before its audio tracks: signature and version, size, frame count, largest frame, frame
/// count again, width, height, frame rate, its divider, flags and the audio track count, eleven little-endian dwords.
pub const BINK_HEADER_LEN: usize = 44;

/// The bytes each audio track adds to the header: its largest packet, its rate and flags, its id (a dword each).
pub const BINK_TRACK_LEN: usize = 12;

/// The bit of a frame's offset in the header's index that marks it a key frame (Bink 1's format).
const KEY_FRAME_BIT: u32 = 1;

/// A Bink movie's header as the player reads it (the `BINK` struct `BinkOpen` fills): its frame count (+0x8), its frame
/// rate (+0x14) over its divider (+0x18), and its key frames (what `BinkGetKeyFrame` answers from).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BinkHeader {
    pub frames: u32,
    pub frame_rate: u32,
    pub frame_rate_div: u32,
    /// The key frames' numbers, 1-based as Bink counts them, rising.
    pub key_frames: Vec<u32>,
}

fn dword(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

impl BinkHeader {
    /// The header's length in bytes, from its first [`BINK_HEADER_LEN`]: the fixed part, the audio tracks and the frame index
    /// (one dword more than the frames); none for a file that is not Bink 1.
    pub fn len(start: &[u8]) -> Option<usize> {
        if start.get(..3)? != BINK_SIGNATURE {
            return None;
        }
        let frames = dword(start, 8)? as usize;
        let tracks = dword(start, 40)? as usize;
        Some(BINK_HEADER_LEN + tracks * BINK_TRACK_LEN + (frames + 1) * 4)
    }

    /// Reads the header from the file's first [`BinkHeader::len`] bytes; none for a file that is not Bink 1 or is cut short.
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let len = Self::len(bytes)?;
        if bytes.len() < len {
            return None;
        }
        let frames = dword(bytes, 8)?;
        let tracks = dword(bytes, 40)? as usize;
        let index = BINK_HEADER_LEN + tracks * BINK_TRACK_LEN;
        let key_frames = (0..frames)
            .filter(|&i| dword(bytes, index + i as usize * 4).is_some_and(|o| o & KEY_FRAME_BIT != 0))
            .map(|i| i + 1)
            .collect();
        Some(Self {
            frames,
            frame_rate: dword(bytes, 28)?,
            frame_rate_div: dword(bytes, 32)?,
            key_frames,
        })
    }

    /// `BinkGetKeyFrame(bink, frame, 0x81)` (next, not equal): the first key frame after `frame`.
    pub fn next_key_frame(&self, frame: u32) -> Option<u32> {
        self.key_frames.iter().copied().find(|&k| k > frame)
    }

    /// The frames a movie may fall behind its external clock before it jumps (`OpenMovie` 0x00469120 at 0x004692C9..0x004692E6:
    /// the first key frame after frame 1, less one, into +0x4C; none, the -1 its start leaves at 0x0046915F, with no such key
    /// frame past 1): a key frame's interval, so a jump is only made where it lands past the frame due.
    pub fn behind_allowed(&self) -> Option<u32> {
        self.next_key_frame(1).filter(|&k| k > 1).map(|k| k - 1)
    }
}

/// `MoviePlayerInternal::Update` 0x004685A0, the frame an external clock asks for: `external` seconds into the movie (+0x48,
/// `SetElapsedTime` 0x004689F0, a cut's local time), at the header's rate, rounded to the nearest frame (`+ 0.5` at 0x0046864D,
/// truncated by the round-toward-zero control word at 0x0046865C).
fn frame_due(header: &BinkHeader, external: f32) -> u32 {
    let rate = header.frame_rate as f32 * external / header.frame_rate_div as f32; // 0x00468626..0x00468646
    (f64::from(rate) + 0.5) as i64 as u32 // FISTP qword, low dword at 0x0046866D
}

/// `MoviePlayerInternal::Update` 0x004685A0 on a step that shows a frame (its `BinkWait` let it through): none where that
/// frame is the last (the movie ends), else the key frame it jumps to (`BinkGoto` at 0x0046874A), or none where it goes on to the next frame (0x00468759).
///
/// `next` is the frame that was due as the step began (Bink's +0xC before `BinkDoFrame`), `shown` the one shown after the
/// late ones are skipped (+0xC after). Only with an external clock set (not 0, 0x00468611; `Play` 0x00469390 clears it at
/// 0x004693EC, a cut's movie action sets it) and a key interval ([`BinkHeader::behind_allowed`]): when the frame the clock asks
/// for is more than that interval past `next` (`JBE` at 0x00468677), the movie is that far behind; the first key frame past
/// `shown` plus as far is gone to when there is one past it (0x00468739..0x00468741). The host makes that key frame the one
/// due next: the whole movie goes there, its sound with its picture.
///
/// Left: the player's lock (0x004685CB) and the driver kept for the texture upload (0x004685DE), which the host has no like
/// of; the hidden player (+0x47, 0x004685FA), set only by `SetHidden` 0x004684B0, which nothing calls; the step that does
/// not wait (0x0046860D), the one caller (`Renderer::RenderMovieFrame` 0x00459B90) passing 0; a looping movie's return to
/// its first key frame (0x00468701), both `Play` callers passing no loop (0x006DBFB5, 0x007CE7C1); the plane textures
/// locked round the decode (0x00468692), the host's decoder handing whole frames over.
pub fn update(header: &BinkHeader, external: f32, next: u32, shown: u32) -> Option<u32> {
    // The last frame shown ends the movie instead (0x004686FC, the playing flag cleared at 0x00468707).
    if shown == header.frames || external == 0.0 {
        return None;
    }
    let allowed = header.behind_allowed()?;
    let due = frame_due(header, external);
    if due <= allowed.wrapping_add(next) {
        return None;
    }
    let behind = due.wrapping_sub(next); // SUB EAX, EDX at 0x00468679
    let target = shown.wrapping_add(behind); // LEA EDI, [ECX + EDX*0x1] at 0x00468734
    header.next_key_frame(target).filter(|&k| k > target)
}

/// Whether a movie's sound is on, as `CClientOptions::ApplyAudioOptions` (0x005DDA30) tells the player with the audio
/// options (`MoviePlayerInternal::SetSoundEnabled` 0x00468E10, the byte +0x54): off where the sound effects are disabled
/// (`TEST BL, BL` at 0x005DDA90) or their slider is 0 or under (`FLDZ`, `FCOMP` at 0x005DDA9E: a slider that is not a
/// number leaves it on), else on. `ApplyVolume` (0x00468270) gives each movie it opens Bink's volume 0 with the sound
/// off, the player's own (0x8000, full) with it on. The music's and the dialogue's options play no part.
pub fn sound_enabled(effects_disabled: bool, effects_slider: f32) -> bool {
    !(effects_disabled || effects_slider <= 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// While the sound effects are disabled or their volume slider is at 0 or under, a movie the player opens shall be
    /// silent, and otherwise sound at the player's full volume. [CClientOptions::ApplyAudioOptions 0x005DDA30:
    /// 0x005DDA90-0x005DDAA9; MoviePlayerInternal::ApplyVolume 0x00468270]
    #[test]
    fn a_movies_sound_follows_the_sound_effects_option() {
        assert!(sound_enabled(false, 10.0));
        assert!(sound_enabled(false, 0.01));
        assert!(!sound_enabled(false, 0.0));
        assert!(!sound_enabled(false, -1.0));
        assert!(!sound_enabled(true, 10.0));
        assert!(
            sound_enabled(false, f32::NAN),
            "an unordered compare leaves the sound on"
        );
    }

    /// A Bink 1 file's header: `frames` frames at `rate` / `div`, `tracks` audio tracks, key frames at `keys` (1-based).
    fn bik(frames: u32, rate: u32, div: u32, tracks: u32, keys: &[u32]) -> Vec<u8> {
        let mut bytes = b"BIKi".to_vec();
        for d in [0, frames, 0, frames, 640, 480, rate, div, 0, tracks] {
            bytes.extend(d.to_le_bytes());
        }
        bytes.resize(BINK_HEADER_LEN + tracks as usize * BINK_TRACK_LEN, 0xAA);
        for i in 0..=frames {
            let key = keys.contains(&(i + 1));
            bytes.extend((i * 1000 + u32::from(key)).to_le_bytes());
        }
        bytes
    }

    /// 50 frames at 10 a second, a key frame every 10 (1, 11, 21, 31, 41): a key interval of 10.
    fn every_ten() -> BinkHeader {
        BinkHeader::parse(&bik(50, 10, 1, 0, &[1, 11, 21, 31, 41])).unwrap()
    }

    /// The header gives the frame count (+0x8), the rate (+0x14) and divider (+0x18), and the key frames from the low bit of
    /// each frame's offset, past the audio tracks' dwords.
    #[test]
    fn the_header_reads_frames_rate_and_key_frames_past_the_tracks() {
        let bytes = bik(5, 30000, 1001, 2, &[1, 4]);
        assert_eq!(BinkHeader::len(&bytes), Some(bytes.len()));
        assert_eq!(
            BinkHeader::parse(&bytes),
            Some(BinkHeader {
                frames: 5,
                frame_rate: 30000,
                frame_rate_div: 1001,
                key_frames: vec![1, 4],
            })
        );
        assert_eq!(BinkHeader::parse(&bytes[..bytes.len() - 1]), None);
        let mut other = bytes;
        other[..3].copy_from_slice(b"KB2");
        assert_eq!(BinkHeader::len(&other), None);
    }

    /// `OpenMovie` 0x00469120 (0x004692C9..0x004692E6): the interval is the first key frame after frame 1, less one; none
    /// (+0x4C left at -1) with no key frame past 1.
    #[test]
    fn the_key_interval_is_the_first_key_frame_past_one_less_one() {
        assert_eq!(every_ten().behind_allowed(), Some(10));
        let parse = |keys: &[u32]| BinkHeader::parse(&bik(20, 10, 1, 0, keys)).unwrap();
        assert_eq!(parse(&[1, 2]).behind_allowed(), Some(1));
        assert_eq!(parse(&[5, 9]).behind_allowed(), Some(4));
        assert_eq!(parse(&[1]).behind_allowed(), None);
        assert_eq!(parse(&[]).behind_allowed(), None);
    }

    /// `BinkGetKeyFrame(.., 0x81)`: the next key frame strictly after the one asked, none past the last.
    #[test]
    fn the_next_key_frame_is_strictly_after() {
        let h = every_ten();
        assert_eq!(h.next_key_frame(11), Some(21));
        assert_eq!(h.next_key_frame(12), Some(21));
        assert_eq!(h.next_key_frame(41), None);
    }

    /// 0x0046860F..0x00468619: with the external clock 0 (`Play` clears it at 0x004693EC) no jump is made however far behind;
    /// the same step with a clock set jumps.
    #[test]
    fn no_external_clock_makes_no_jump() {
        let h = every_ten();
        assert_eq!(update(&h, 0.0, 2, 2), None);
        assert_eq!(update(&h, 3.0, 2, 2), Some(31));
    }

    /// 0x0046861E: a movie with no key frame after frame 1 (+0x4C at -1) never jumps.
    #[test]
    fn no_key_interval_makes_no_jump() {
        let h = BinkHeader::parse(&bik(50, 10, 1, 0, &[1])).unwrap();
        assert_eq!(update(&h, 4.0, 2, 2), None);
    }

    /// 0x00468623..0x0046866D: the frame asked is `rate * clock / divider + 0.5`, truncated: 12.5 + 0.5 is 13, past the
    /// 2 + 10 allowed; 12.4 + 0.5 truncates to 12, not past it. The divider divides (20 / 2 is 10 a second).
    #[test]
    fn the_frame_asked_is_rounded_at_the_rate_over_its_divider() {
        let h = every_ten();
        assert_eq!(update(&h, 1.25, 2, 2), Some(21));
        assert_eq!(update(&h, 1.24, 2, 2), None);
        let halved = BinkHeader::parse(&bik(50, 20, 2, 0, &[1, 11, 21, 31, 41])).unwrap();
        assert_eq!(update(&halved, 1.25, 2, 2), Some(21));
        assert_eq!(update(&halved, 1.24, 2, 2), None);
    }

    /// `JBE` at 0x00468677: frame 12 asked, 2 due and 10 allowed, is not behind (inclusive); 13 is.
    #[test]
    fn behind_by_exactly_the_interval_makes_no_jump() {
        let h = every_ten();
        assert_eq!(update(&h, 1.2, 2, 2), None);
        assert_eq!(update(&h, 1.3, 2, 2), Some(21));
    }

    /// 0x00468727..0x0046874A: the jump is past the frame shown plus how far behind the frame due was: 30 asked, 2 due, 5
    /// shown after skipping makes 33, so 41, not 31.
    #[test]
    fn the_jump_is_past_the_shown_frame_plus_the_lag() {
        let h = every_ten();
        assert_eq!(update(&h, 3.0, 2, 5), Some(41));
        assert_eq!(update(&h, 3.0, 2, 2), Some(31));
    }

    /// `BinkGoto` at 0x0046874A leaves the key frame the one due (+0xC): the next step, the clock a frame on, asks for a frame
    /// within the interval of it and makes no second jump; with the frame due still one past the frame shown before, it would.
    #[test]
    fn the_step_after_a_jump_is_no_longer_behind() {
        let h = BinkHeader::parse(&bik(100, 10, 1, 0, &[1, 11, 21, 31, 41, 51, 61, 71])).unwrap();
        assert_eq!(update(&h, 3.0, 2, 2), Some(31));
        assert_eq!(update(&h, 3.1, 31, 31), None);
        // 31 asked, 3 due: 28 behind, past 31 + 28 = 59.
        assert_eq!(update(&h, 3.1, 3, 31), Some(61));
    }

    /// 0x00468739 with 0x81: a target that is itself a key frame jumps to the next one (31 to 41).
    #[test]
    fn a_target_on_a_key_frame_jumps_to_the_next() {
        let h = every_ten();
        assert_eq!(update(&h, 3.1, 2, 2), Some(41));
    }

    /// 0x0046873F `JBE` to 0x00468752: no key frame past the target, the movie goes on to its next frame.
    #[test]
    fn no_key_frame_past_the_target_goes_on() {
        let h = BinkHeader::parse(&bik(50, 10, 1, 0, &[1, 11])).unwrap();
        assert_eq!(update(&h, 3.0, 2, 2), None);
        assert_eq!(update(&h, 1.3, 2, 2), None);
    }

    /// 0x004686FC: a step showing the last frame ends the movie and makes no jump, however far behind.
    #[test]
    fn the_last_frame_ends_without_a_jump() {
        let h = BinkHeader::parse(&bik(50, 10, 1, 0, &[1, 11, 21, 31, 41, 50])).unwrap();
        assert_eq!(update(&h, 4.9, 30, 50), None);
        assert_eq!(update(&h, 4.9, 30, 30), Some(50));
    }
}
