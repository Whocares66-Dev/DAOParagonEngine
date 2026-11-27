//! A clip's play position as the animation tree keeps it: a 16-bit fraction of the clip's length, 0 its first pose and
//! 0xFFFF its last (`playhead`, the entry's word at +0x2E after its clip id, daodecomp
//! `include/Animation/ModelAnimationTree.h`), set by `ModelAnimationTree::Entry::SetTime` 0x00813670 and stepped by
//! `Entry::Advance` 0x00811BE0.

/// The steps of a clip's length in its play position: `SetTime` multiplies by the double 65535 (0x00813670), and
/// `Advance` holds a clip that does not loop at 0xFFFF, its end (0x00811BE0).
const PLAYHEAD_STEPS: f64 = 65535.0;

/// The play position `SetTime` (0x00813670) makes of `seconds` into a clip `length` seconds long: `(u16)(int)(seconds *
/// 65535 / length)`, the product and quotient in double, truncated to an int and that int's low 16 bits kept, so a time
/// past the length wraps every 65536/65535 lengths and exactly the length is the last pose.
pub fn playhead(seconds: f32, length: f32) -> u16 {
    (f64::from(seconds) * PLAYHEAD_STEPS / f64::from(length)) as i32 as u16
}

/// The time into the clip a play position stands for, in seconds: its fraction of 0xFFFF steps of the length.
pub fn playhead_seconds(playhead: u16, length: f32) -> f32 {
    (f64::from(playhead) / PLAYHEAD_STEPS * f64::from(length)) as f32
}

/// The time a clip sought to `seconds` shows: the play position `SetTime` keeps (0x00813670), as seconds into the clip;
/// `seconds` itself for a clip of no length, which the exe never seeks.
pub fn seek_time(seconds: f32, length: f32) -> f32 {
    if length > 0.0 {
        playhead_seconds(playhead(seconds, length), length)
    } else {
        seconds
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// When a clip is sought to exactly its length, the tree shall show its last pose, not its first.
    /// [`ModelAnimationTree::Entry::SetTime` 0x00813670: (u16)(int)(t × 65535 / length) is 0xFFFF at t = length]
    #[test]
    fn a_seek_to_the_clips_length_shows_its_last_pose() {
        assert_eq!(playhead(2.0, 2.0), 0xFFFF);
        assert_eq!(seek_time(2.0, 2.0), 2.0);
        assert_eq!(playhead(0.0, 2.0), 0);
    }

    /// When a clip is sought past its length, the tree shall wrap the play position by its low 16 bits, so a full
    /// 65536 steps on comes back to the start and a time before 0 comes in from the end.
    /// [`SetTime` 0x00813670: the int's low 16 bits kept]
    #[test]
    fn a_seek_past_the_length_wraps_by_the_positions_16_bits() {
        let length = 1.0;
        let one_step = (1.0 / PLAYHEAD_STEPS) as f32;
        assert_eq!(
            playhead(65536.0 * one_step + 0.5 * one_step, length),
            0,
            "65536 steps on"
        );
        assert_eq!(playhead(-1.5 * one_step, length), 0xFFFF, "a step before the start");
        assert_eq!(playhead(1.5, length), (1.5 * PLAYHEAD_STEPS) as i32 as u16);
    }
}
