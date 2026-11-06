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

/// What the actor instance's tick reports (`FxActorInstance::Tick`, called by the player's `Update` 0x00850FB0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tick {
    /// 0: not begun yet.
    NotStarted,
    /// Running.
    Running,
    /// 2: it has run its length.
    Finished,
}

/// A face's tick at `t` seconds (its voice's position or its clock), for an animation `end` long, once it has `begun`.
pub fn tick_of(begun: bool, t: f32, end: f32) -> Tick {
    match (begun, t >= end) {
        (false, _) => Tick::NotStarted,
        (true, true) => Tick::Finished,
        (true, false) => Tick::Running,
    }
}

/// What the player's `Update` (0x00850FB0) does after a tick of a face that was playing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    /// The face is what starts the voice: its tick said not begun and a sound is attached (`SoundEventInstance::Start`).
    pub voice_start: bool,
    /// A finished face with the looping flag (+0x7C) stops its voice and plays its animation again.
    pub restart: bool,
}

/// The player's decision after `tick` (it was `playing`: its instance not already finished; the engine's `Update` does
/// nothing of this otherwise). `looping` is `PlayAnimation`'s fifth argument, which `PlayVO` passes as 0.
pub fn step(tick: Tick, playing: bool, looping: bool, has_voice: bool) -> Step {
    Step {
        voice_start: tick == Tick::NotStarted && has_voice && playing,
        restart: tick == Tick::Finished && looping,
    }
}

/// When the face's tick first says "not begun" and so starts the voice, in seconds on the frame clock after the face began
/// (`FxActorInstance::Tick` 0x00A0BAF0 read 2026-11-06). The instance keeps a local time (+0x28), the frame clock since its
/// first tick less a lead (+0x2C) that is the animation's start (+0x18, its earliest key) when that is negative, so the
/// curves begin at that key and the local time reaches 0 after the lead. The tick reports 0 once, on the first tick whose
/// local time is above 0 (it sets +0x30), and the player's `Update` 0x00850FB0 then calls `SoundEventInstance::Start` (a sound
/// is attached). With no negative start the first tick after the first. The sound's position replaces the local time once
/// FMOD reports one (`GetPlaybackPositionMs` 0x005B65C0, true only once the event's channels exist), so until the voice is
/// heard the face runs on the frame clock; FMOD's own stream open follows the start and is the host's.
pub fn voice_start_after(anim_start: f32) -> f32 {
    (-anim_start).max(0.0)
}

/// The clock a face is ticked with: the voice's position when one is heard and the manager's ignore flag
/// (`SetIgnoreVoicePosition` 0x0084D370, the byte at +0xC8 that `UpdatePlayers` 0x0084CAF0 hands each `Update`; only
/// the `capturemovie` launch option sets it) is clear, else none and FaceFX's own clock.
pub fn clock_position(heard: Option<f32>, ignore_voice_position: bool) -> Option<f32> {
    heard.filter(|_| !ignore_voice_position)
}

/// Whether a bone takes the face's pose: its bind level (`BoneArray` +0x54) is at least the player's (+0x80; `ApplyPose`
/// 0x0084F550). `PlayVO` plays at level 0, so every bound bone; a cut's face at its `FaHeadMove` byte.
pub fn bone_takes(bone_level: i32, player_level: i32) -> bool {
    player_level <= bone_level
}

/// The levels `BindBone` (0x0084EA30) gives a skeleton's bones: 0 for the whole tree, 1 for the subtree under `subtree` (a
/// bone's index; None binds none at 1). `parents` gives each bone's parent index. Which node roots the subtree is read
/// from the object's +0xEC string, which is INFERRED (#169): the caller names it.
pub fn bind_levels(parents: &[Option<usize>], subtree: Option<usize>) -> Vec<i32> {
    (0..parents.len())
        .map(|mut bone| {
            let Some(root) = subtree else { return 0 };
            loop {
                if bone == root {
                    return 1;
                }
                match parents[bone] {
                    Some(p) => bone = p,
                    None => return 0,
                }
            }
        })
        .collect()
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

    /// The face drives its voice's start, and a finished looping face restarts while a non-looping one holds (0x00850FB0).
    #[test]
    fn the_face_starts_the_voice_and_a_looping_face_restarts() {
        assert_eq!(tick_of(false, 0.0, 3.0), Tick::NotStarted);
        assert_eq!(tick_of(true, 1.0, 3.0), Tick::Running);
        assert_eq!(tick_of(true, 3.0, 3.0), Tick::Finished);
        assert!(step(Tick::NotStarted, true, false, true).voice_start);
        assert!(!step(Tick::NotStarted, true, false, false).voice_start);
        assert!(!step(Tick::Running, true, false, true).voice_start);
        assert!(step(Tick::Finished, true, true, true).restart);
        assert!(!step(Tick::Finished, true, false, true).restart);
        assert_eq!(clock_position(Some(1.0), false), Some(1.0));
        assert_eq!(clock_position(Some(1.0), true), None);
    }

    /// The voice is started when the face's own time passes 0: after the lead of a negative first key, never before.
    #[test]
    fn the_face_starts_the_voice_when_its_time_passes_zero() {
        assert_eq!(voice_start_after(-0.28), 0.28);
        assert_eq!(voice_start_after(0.0), 0.0);
        assert_eq!(voice_start_after(0.1), 0.0);
    }

    /// A face at level 1 moves only the bound subtree; at level 0 every bone (BindBone 0x0084EA30, ApplyPose).
    #[test]
    fn a_higher_level_face_moves_only_the_subtree() {
        // 0 root, 1 spine, 2 head under it, 3 jaw under head, 4 arm under spine.
        let parents = [None, Some(0), Some(1), Some(2), Some(1)];
        let levels = bind_levels(&parents, Some(2));
        assert_eq!(levels, [0, 0, 1, 1, 0]);
        assert!(levels.iter().all(|&l| bone_takes(l, 0)));
        let moved: Vec<bool> = levels.iter().map(|&l| bone_takes(l, 1)).collect();
        assert_eq!(moved, [false, false, true, true, false]);
        assert_eq!(bind_levels(&parents, None), [0; 5]);
    }
}
