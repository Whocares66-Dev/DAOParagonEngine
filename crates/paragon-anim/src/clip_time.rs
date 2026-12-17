//! A clip's play position as the animation tree keeps it: a 16-bit fraction of the clip's length, 0 its first pose and
//! 0xFFFF its last (`playhead`, the entry's word at +0x2E after its clip id, daodecomp
//! `include/Animation/ModelAnimationTree.h`), set by `ModelAnimationTree::Entry::SetTime` 0x00813670 and stepped by
//! `Entry::Advance` 0x00811BE0.

/// The steps of a clip's length in its play position: `SetTime` multiplies by the double 65535 (0x00813670), and
/// `Advance` holds a clip that does not loop at 0xFFFF, its end (0x00811BE0).
const PLAYHEAD_STEPS: f32 = 65535.0;

/// The play position `SetTime` (0x00813670) makes of `seconds` into a clip `length` seconds long: `(u16)(int)(seconds *
/// 65535 / length)`, the product and quotient rounded to 24 bits, truncated to an int and that int's low 16 bits kept, so a time
/// past the length wraps every 65536/65535 lengths and exactly the length is the last pose.
pub fn playhead(seconds: f32, length: f32) -> u16 {
    (seconds * PLAYHEAD_STEPS / length) as i32 as u16
}

/// The time into the clip a play position stands for, in seconds: its fraction of 0xFFFF steps of the length.
fn playhead_seconds(playhead: u16, length: f32) -> f32 {
    f32::from(playhead) / PLAYHEAD_STEPS * length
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

    /// Entry::SetTime (0x00813670) truncates toward zero and retains the low word.
    /// At 1.5 lengths, 98302 whole steps leave 32766 after wrapping.
    #[test]
    fn seeking_reaches_the_last_pose_then_wraps_the_playhead() {
        let step = 1.0 / 65535.0;
        for (seconds, length, expected) in [
            (0.0, 2.0, 0),
            (2.0, 2.0, 0xFFFF),
            (65536.5 * step, 1.0, 0),
            (-1.5 * step, 1.0, 0xFFFF),
            (1.5, 1.0, 32766),
            (1.457, 2.3, 41515), // 24-bit arithmetic reaches the next whole step
        ] {
            assert_eq!(playhead(seconds, length), expected, "{seconds}s of {length}s");
        }
        assert_eq!(seek_time(2.0, 2.0), 2.0);
    }
}
