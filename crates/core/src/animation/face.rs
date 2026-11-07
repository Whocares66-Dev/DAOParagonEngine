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

/// A face animation's length as the player reports it (`FacialAnimationPlayer::GetAnimDuration` 0x0084E8B0): the animation's end,
/// or its end less its start where that is longer (a start before 0, the lead of its first key, adds to the length).
pub fn face_duration(start: f32, end: f32) -> f32 {
    end.max(end - start)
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

/// The nodes whose subtrees `Object::SetFacialAnimationPlayer` (0x0054BCC0) binds, by level, as the object's vtable slots
/// 60, 59 and 61 name them (`g_neckNodeName`, `g_headBaseNodeName`, `g_mouthBaseNodeName`: constants, L"Neck", L"headBase",
/// L"mouthBase"; read by lib-agent-2, DAOLib 69d990e, ANIMATION.md "The face's level").
pub const BIND_ROOTS: [&str; 3] = ["Neck", "headBase", "mouthBase"];

/// The levels the three bind passes of `SetFacialAnimationPlayer` give a skeleton's nodes (`BindBone` 0x0084EA30 binds one
/// node, writing its level at +0x54): level 0 the descendants of the node named `Neck` (not the node itself), level 1
/// `headBase` and its descendants, level 2 `mouthBase` and its descendants, each pass after the last so a node under two
/// takes the later level. A node under none is not bound (None) and no face moves it. `names` and `parents` (a node's
/// parent's index) describe the nodes; names compare without case. A missing `Neck` fails the bind (0x0054BD7A): None
/// for the whole; a missing `headBase` or `mouthBase` skips only its pass.
pub fn bind_levels<S: AsRef<str>>(names: &[S], parents: &[Option<usize>]) -> Option<Vec<Option<i32>>> {
    let find = |wanted: &str| names.iter().position(|n| n.as_ref().eq_ignore_ascii_case(wanted));
    let under = |root: usize, mut node: usize| {
        // The node's ancestors, a cycle in `parents` stopping at its length.
        for _ in 0..=parents.len() {
            match parents[node] {
                Some(p) if p == root => return true,
                Some(p) => node = p,
                None => return false,
            }
        }
        false
    };
    let mut levels = vec![None; names.len()];
    let neck = find(BIND_ROOTS[0])?;
    for (level, root) in [(0, Some(neck)), (1, find(BIND_ROOTS[1])), (2, find(BIND_ROOTS[2]))] {
        let Some(root) = root else { continue };
        for (node, slot) in levels.iter_mut().enumerate() {
            // Level 0 binds the descendants alone; the others their root too.
            if under(root, node) || (level > 0 && node == root) {
                *slot = Some(level);
            }
        }
    }
    Some(levels)
}

/// The fade's start after a frame (`+0x68`, `FacialAnimationPlayer::Update` 0x00850FB0): `ApplyPose`'s tail (0x008507A0)
/// sets it to the frame's time when its last argument is true, and `Update` passes `tick == 2`
/// ([`Tick::Finished`], `cmp edi, 2; sete` at 0x0085119B), so a face that runs its length eases to rest over [`FADE`] as a
/// stopped one does. (The later frames take the fade-only branch, 0x008510A1, which needs the FaceFX instance's byte
/// +0xD clear: it is zeroed by the constructor and never written.) `since` is the start so far (None: -1.0).
pub fn fade_started(since: Option<f32>, tick: Tick, now: f32) -> Option<f32> {
    since.or((tick == Tick::Finished).then_some(now))
}

/// A face's weight: 1 while playing (no fade begun), else the fade's ([`fade_weight`]).
pub fn face_weight(now: f32, since: Option<f32>) -> f32 {
    since.map_or(1.0, |s| fade_weight(now, s))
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

    /// The three passes: Neck's descendants at 0, headBase and below at 1, mouthBase and below at 2; a bone outside them is not
    /// bound; a face at level 1 moves only headBase's and mouthBase's (BindBone 0x0084EA30, ApplyPose 0x0084F550).
    #[test]
    fn the_three_bind_passes_give_the_levels() {
        // 0 root, 1 spine, 2 neck, 3 headBase, 4 jaw under it, 5 mouthBase under it, 6 lip, 7 arm, 8 neckTwist under neck.
        let names = [
            "root",
            "spine",
            "NECK",
            "headbase",
            "jaw",
            "mouthBase",
            "lip",
            "arm",
            "twist",
        ];
        let parents = [
            None,
            Some(0),
            Some(1),
            Some(2),
            Some(3),
            Some(3),
            Some(5),
            Some(1),
            Some(2),
        ];
        let levels = bind_levels(&names, &parents).expect("neck");
        assert_eq!(
            levels,
            [None, None, None, Some(1), Some(1), Some(2), Some(2), None, Some(0)]
        );
        let takes = |level| -> Vec<bool> { levels.iter().map(|l| l.is_some_and(|l| bone_takes(l, level))).collect() };
        assert_eq!(takes(0), [false, false, false, true, true, true, true, false, true]);
        assert_eq!(takes(1), [false, false, false, true, true, true, true, false, false]);
        assert_eq!(takes(2), [false, false, false, false, false, true, true, false, false]);
    }

    /// No Neck fails the bind; no headBase or mouthBase skips its pass.
    #[test]
    fn a_missing_node_fails_or_skips_its_pass() {
        assert_eq!(bind_levels(&["a", "b"], &[None, Some(0)]), None);
        let levels = bind_levels(&["neck", "x"], &[None, Some(0)]).expect("neck");
        assert_eq!(levels, [None, Some(0)]);
    }

    /// A face that runs its length starts the fade as a stopped one does, once, and a running one has none.
    #[test]
    fn a_finished_face_eases_to_rest_too() {
        assert_eq!(fade_started(None, Tick::Running, 5.0), None);
        assert_eq!(fade_started(None, Tick::Finished, 5.0), Some(5.0));
        assert_eq!(fade_started(Some(5.0), Tick::Finished, 6.0), Some(5.0));
        assert_eq!(face_weight(9.0, None), 1.0);
        assert_eq!(face_weight(6.0, Some(5.0)), 0.5);
        assert_eq!(face_weight(8.0, Some(5.0)), 0.0);
    }

    /// A face's duration is its end, plus the lead of a first key before 0.
    #[test]
    fn a_faces_duration_counts_a_lead_before_zero() {
        assert_eq!(face_duration(-0.27, 4.0), 4.27);
        assert_eq!(face_duration(0.0, 4.0), 4.0);
        assert_eq!(face_duration(0.5, 4.0), 4.0, "a start after 0 does not shorten it");
    }
}
