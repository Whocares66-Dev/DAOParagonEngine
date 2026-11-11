//! A face's clock, hold and fade (issue #392; creature/face.rs is the Bevy side): the engine's FaceFX player as DAOLib
//! dev/ANIMATION.md "The face" reads it (PlayVO 0x00A5DA60, the face player 0x0084EEF0, `StopAnimation` 0x0084EC40, the
//! player's `Update` 0x00850FB0).

/// How long a stopped face takes to ease to rest (0x00B2B56C).
pub const FADE: f32 = 2.0;

/// The time a face's curves are evaluated at: its instance's local time ([`Instance::local_time`], which a tick that finds the
/// animation over leaves at or past its end), held at the end once it has run its length (the pose the finishing tick made is
/// what the fade then eases out).
pub fn face_time(local: f32, end: f32) -> f32 {
    local.min(end)
}

/// A stopped face's snapshot's weight at `now`, the fade having begun at `since` on the frame clock (`Update` 0x00850FB0,
/// 0x00851005 to 0x00851042): w = 1 - 0.5 d for d, the seconds since, above 0 and under 2.0 (0x00B2B56C is [`FADE`], 0x00AE70F8 the 0.5);
/// 0 at d <= 0 and from 2.0 on (the weight starts at 0 and only that range sets it).
pub fn fade_weight(now: f32, since: f32) -> f32 {
    let d = now - since;
    // 0x00B2B56C (FADE) and the double 0.5 at 0x00AE70F8.
    if d > 0.0 && d < FADE { 1.0 - d * 0.5 } else { 0.0 }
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

/// A playing face animation as `OC3Ent::Face::FxActorInstance` keeps it (`PlayAnim` 0x00A0C0A0 starts it, `Tick` 0x00A0BAF0 runs
/// it each frame the player's `Update` 0x00850FB0 gives it). The instance's clock is its first tick's frame time (+0x20, the
/// -2^31 sentinel until then), less a lead (+0x2C): the animation's start when that is before 0 (a face whose first key is ahead
/// of its voice begins that long before it), so its local time (+0x28) begins at that start and reaches 0 once the lead has gone.
/// Once the sound is heard its position is the local time. The first tick whose local time reaches 0 tells `Update` to start the
/// voice ([`Tick::NotStarted`], once: +0x30 is then set); one whose local time reaches the animation's end finishes it.
/// `PlayAnim`'s no-lead byte (+0x31) is 0 for every caller there is (the player's `PlayAnimation` and `Update`'s restart), so it
/// is not kept.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Instance {
    anim_start: f32,
    anim_end: f32,
    /// +0x20: the clock of the first tick less the lead, none before it.
    start: Option<f64>,
    /// +0x2C.
    lead: f32,
    /// +0x28.
    local: f32,
    /// +0x30: the voice has been told to start.
    begun: bool,
    /// State 1 (playing); false is state 2.
    playing: bool,
}

impl Instance {
    /// `PlayAnim` found the animation (0x00A0C312 to 0x00A0C33A): state 1, the clock and the lead not yet taken, not begun. An
    /// animation not found leaves the instance stopped and plays no face, so no `Instance` is made of it.
    pub fn play(anim_start: f32, anim_end: f32) -> Self {
        Self {
            anim_start,
            anim_end,
            start: None,
            lead: 0.0,
            local: 0.0,
            begun: false,
            playing: true,
        }
    }

    /// Part of `FacialAnimation::FacialAnimationPlayer::SeekAnimation`: `SeekAnimation` (0x00850BB0), the instance's half, for the animation `anim` (its start and end, or none where the group or
    /// the animation is not found) and the seek's `to`: the answer is the new instance and the time its curves are put at. The
    /// seek stops the player and plays the animation again (`PlayAnimAt` 0x00A0C370 runs `PlayAnim` 0x00A0C0A0 first), which
    /// leaves the instance in state 1 with its clock unset ([`Instance::play`]): its next tick takes the frame's time as the
    /// start, so the face plays on from the animation's start, not from `to`. The curves are first put at `to` plus the
    /// animation's start (0x00850F76 to 0x00850F85; `to` unchanged where it is not found) and `ApplyPose(0, 0, 0, 0)` puts that
    /// pose on the bones, which the same frame's `Update` (0x00850FB0, after the cut's update) puts over. With no animation
    /// `PlayAnimAt` leaves the instance in state 2 (0x00A0C56E to 0x00A0C5AC).
    pub fn seek_animation_instance(anim: Option<(f32, f32)>, to: f32) -> (Self, f32) {
        match anim {
            Some((start, end)) => (Self::play(start, end), to + start),
            None => (
                Self {
                    playing: false,
                    ..Self::play(0.0, 0.0)
                },
                to,
            ),
        }
    }

    /// Whether the instance is still in state 1.
    pub fn is_playing(&self) -> bool {
        self.playing
    }

    /// The local time (+0x28) the last tick evaluated the curves at; negative while the lead runs.
    pub fn local_time(&self) -> f32 {
        self.local
    }

    /// `FxActorInstance::Tick` (0x00A0BAF0) for a playing instance, at frame time `clock` with the sound's position in seconds or -1
    /// (`Update` passes -1 where it has none, 0x00AE2E00): the first tick takes the clock and the lead (0x00A0BC91 to 0x00A0BCB9); the
    /// local time is the position when it is 0 or more (and the clock is rebased to it, 0x00A0BCC8), else the clock since the start
    /// less the lead; one that reaches the end finishes the instance (0x00A0BD73: state 2, the animation let go) and answers
    /// [`Tick::Finished`] (a NaN time does not finish); else the first time it is 0 or more answers [`Tick::NotStarted`] once
    /// (0x00A0BDD2), and every other tick [`Tick::Running`]. A stopped instance is not ticked by `Update`; it answers finished.
    pub fn tick(&mut self, clock: f64, position: f32) -> Tick {
        if !self.playing {
            return Tick::Finished;
        }
        if self.start.is_none() {
            self.start = Some(clock);
            self.lead = if self.anim_start < 0.0 { -self.anim_start } else { 0.0 };
        }
        if position >= 0.0 {
            self.local = position;
            self.start = Some(clock - f64::from(position) - f64::from(self.lead));
        } else {
            let since = clock - self.start.unwrap_or(clock);
            self.local = since as f32 - self.lead;
        }
        if self.local >= self.anim_end {
            self.playing = false;
            return Tick::Finished;
        }
        if !self.begun && self.local >= 0.0 {
            self.begun = true;
            return Tick::NotStarted;
        }
        Tick::Running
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

/// A face's weight: 1 while playing (no fade begun) and on the frame its tick finished it (`Update` applies that frame's pose as the
/// current face, `ApplyPose` with rest 0, 0x00851195, and the fade it begins there starts from it), else the fade's
/// ([`fade_weight`]).
pub fn face_weight(now: f32, since: Option<f32>) -> f32 {
    match since {
        Some(s) if now != s => fade_weight(now, s),
        _ => 1.0,
    }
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

    /// A face is held at its animation's end and a fade weighs 0 until it has begun, 1 - 0.5 d after, 0 from 2 s on (0x00851005 to
    /// 0x0085102A); a stopped face is taken away when it has run out.
    #[test]
    fn a_face_holds_its_last_pose_then_eases_to_rest() {
        assert_eq!(face_time(1.5, 4.0), 1.5);
        assert_eq!(face_time(-0.25, 4.0), -0.25, "the lead's time is before the animation");
        assert_eq!(face_time(7.0, 4.0), 4.0);
        assert_eq!(fade_weight(10.0, 10.0), 0.0, "d = 0: the weight is 0 (0x0085101B)");
        assert_eq!(fade_weight(9.0, 10.0), 0.0, "a fade not begun");
        assert_eq!(fade_weight(11.0, 10.0), 0.5);
        assert_eq!(fade_weight(12.0, 10.0), 0.0, "d = 2.0 and over: 0 (0x0085102A)");
        assert_eq!(fade_weight(13.0, 10.0), 0.0);
        assert!(!fade_done(11.9, 10.0) && fade_done(12.0, 10.0));
    }

    /// 0x00A0BAF0: the first tick takes the clock and the lead, so the local time begins at the animation's negative start and the
    /// tick that first reaches 0 says not begun, once (0x00A0BDD2); the animation's end finishes it (0x00A0BD73).
    #[test]
    fn a_tick_starts_before_zero_by_the_lead_and_says_not_begun_once() {
        let mut face = Instance::play(-0.25, 2.0);
        assert!(face.is_playing());
        assert_eq!(face.tick(10.0, -1.0), Tick::Running);
        assert_eq!(face.local_time(), -0.25, "the lead is |start| (0x00A0BC97)");
        assert_eq!(face.tick(10.125, -1.0), Tick::Running);
        assert_eq!(face.local_time(), -0.125);
        assert_eq!(face.tick(10.25, -1.0), Tick::NotStarted);
        assert_eq!(face.local_time(), 0.0);
        assert_eq!(face.tick(10.5, -1.0), Tick::Running, "told once");
        assert_eq!(face.tick(12.25, -1.0), Tick::Finished, "local time 2.0 is the end");
        assert!(!face.is_playing());
        assert_eq!(face.tick(12.5, -1.0), Tick::Finished);
    }

    /// With no negative start the first tick is at local time 0 and says not begun at once; the lead is 0 (0x00A0BC91).
    #[test]
    fn an_animation_starting_at_zero_begins_on_the_first_tick() {
        let mut face = Instance::play(0.0, 2.0);
        assert_eq!(face.tick(5.0, -1.0), Tick::NotStarted);
        assert_eq!(face.local_time(), 0.0);
        let mut later = Instance::play(0.4, 2.0);
        assert_eq!(later.tick(5.0, -1.0), Tick::NotStarted);
    }

    /// The sound's position, when it is 0 or more, is the local time and the clock is rebased to it (0x00A0BCC8); a later tick
    /// without one (-1) goes on from that rebased clock.
    #[test]
    fn the_sounds_position_is_the_local_time_and_rebases_the_clock() {
        let mut face = Instance::play(-0.25, 10.0);
        assert_eq!(face.tick(1.0, -1.0), Tick::Running);
        assert_eq!(face.tick(1.5, 0.75), Tick::NotStarted);
        assert_eq!(face.local_time(), 0.75);
        assert_eq!(face.tick(2.0, -1.0), Tick::Running);
        assert!((face.local_time() - 1.25).abs() < 1e-6, "{}", face.local_time());
        // A voice position of 0 counts (0x00A0BCC8: >= 0).
        let mut zero = Instance::play(0.0, 1.0);
        assert_eq!(zero.tick(3.0, 0.0), Tick::NotStarted);
        assert_eq!(zero.local_time(), 0.0);
    }

    /// A seek plays the animation again: the clock is the next tick's, so the face goes on from the animation's start, and the
    /// pose is put at `to` plus that start.
    #[test]
    fn a_seek_plays_the_animation_again_from_its_start() {
        let (mut face, at) = Instance::seek_animation_instance(Some((-0.25, 4.0)), 1.5);
        assert!((at - 1.25).abs() < 1e-6);
        assert_eq!(face.tick(3.0, -1.0), Tick::Running);
        assert!((face.local_time() + 0.25).abs() < 1e-6, "the lead again, not `to`");
        assert_eq!(
            face.tick(3.25, -1.0),
            Tick::NotStarted,
            "the voice is told again at local time 0"
        );
        let (stopped, at) = Instance::seek_animation_instance(None, 1.5);
        assert!(!stopped.is_playing() && at == 1.5);
    }

    /// The face drives its voice's start, and a finished looping face restarts while a non-looping one holds (0x00850FB0).
    #[test]
    fn the_face_starts_the_voice_and_a_looping_face_restarts() {
        assert!(step(Tick::NotStarted, true, false, true).voice_start);
        assert!(!step(Tick::NotStarted, true, false, false).voice_start);
        assert!(!step(Tick::Running, true, false, true).voice_start);
        assert!(
            !step(Tick::NotStarted, false, false, true).voice_start,
            "a state read as 2 before the tick (0x00851184)"
        );
        assert!(step(Tick::Finished, true, true, true).restart);
        assert!(!step(Tick::Finished, true, false, true).restart);
        assert_eq!(clock_position(Some(1.0), false), Some(1.0));
        assert_eq!(clock_position(Some(1.0), true), None);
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
        assert_eq!(
            face_weight(5.0, Some(5.0)),
            1.0,
            "the frame the tick finished: the current face at full (0x00851184 ApplyPose rest 0)"
        );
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
