//! A face's clock, hold and fade (issue #392; creature/face.rs is the Bevy side): the engine's FaceFX player as DAOLib
//! dev/ANIMATION.md "The face" reads it (PlayVO 0x00A5DA60, the face player 0x0084EEF0, `StopAnimation` 0x0084EC40, the
//! player's `Update` 0x00850FB0).

/// How long a stopped face takes to ease to rest (0x00B2B56C).
pub const FADE: f32 = 2.0;

/// A playing face's time: the voice's position when it is heard, else the frame clock since it began; held at the animation's
/// end (`end`) until the voice is stopped.
pub fn face_time(heard: Option<f32>, now: f32, started: f32, end: f32) -> f32 {
    heard.unwrap_or(now - started).min(end)
}

/// A stopped face's snapshot's weight at `now`, the voice having been stopped at `since` on the frame clock: w = 1 - 0.5 d
/// (d the seconds since; 0x00B2B56C = 2.0 is [`FADE`]).
pub fn fade_weight(now: f32, since: f32) -> f32 {
    (1.0 - (now - since) / FADE).clamp(0.0, 1.0)
}

/// Whether a stopped face's fade has run out.
pub fn fade_done(now: f32, since: f32) -> bool {
    now - since >= FADE
}

/// The face's name of a voice clip: its sample's, `36667_m` of `bhm100_jowan/36667_m.wav`.
pub fn line_of(clip_name: &str) -> &str {
    let tail = clip_name.rsplit('/').next().unwrap_or(clip_name);
    tail.split(['.', ' ']).next().unwrap_or(tail)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_voice_names_its_face() {
        assert_eq!(line_of("bhm100_jowan/36667_m.wav"), "36667_m");
        assert_eq!(line_of("36658_m (tone)"), "36658_m");
        assert_eq!(line_of("179932_f.wav"), "179932_f");
    }

    /// A face follows its voice, else the clock; past its end it holds its last pose; once stopped it eases to rest over 2 s
    /// and is taken away.
    #[test]
    fn a_face_holds_its_last_pose_then_eases_to_rest() {
        assert_eq!(face_time(Some(1.5), 9.0, 0.0, 4.0), 1.5);
        assert_eq!(face_time(None, 3.0, 1.0, 4.0), 2.0);
        assert_eq!(face_time(None, 9.0, 0.0, 4.0), 4.0);
        assert_eq!(face_time(Some(7.0), 9.0, 0.0, 4.0), 4.0);
        assert_eq!(fade_weight(10.0, 10.0), 1.0);
        assert_eq!(fade_weight(11.0, 10.0), 0.5);
        assert_eq!(fade_weight(13.0, 10.0), 0.0);
        assert!(!fade_done(11.9, 10.0) && fade_done(12.0, 10.0));
    }
}
