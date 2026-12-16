//! A face animation's clock, lead, voice sync, and fade-out curve (`FxActorInstance` and `FacialAnimationPlayer`).

/// How long a stopped face takes to ease to rest (0x00B2B56C).
pub const FADE: f32 = 2.0;

/// How much of the fade's weight each second since its start takes away: the double 0.5 at 0x00AE70F8 (`FMUL` at
/// 0x0085102C).
pub const FADE_PER_SECOND: f32 = 0.5;

/// The time a face's curves are evaluated at: its instance's local time ([`Instance::local_time`], which a tick that
/// finds the animation over leaves at or past its end), held at the end once it has run its length (the pose the
/// finishing tick made is what the fade then eases out).
pub fn face_time(local: f32, end: f32) -> f32 {
    local.min(end)
}

/// The snapshot's weight at `now`, the fade having begun at `since` on the frame clock (`Update` 0x00850FB0, 0x00851005
/// to 0x00851042; both doubles there, +0x70 and +0x68, their difference stored as a float at 0x0085100C): w = 1 - 0.5 d
/// for d, the seconds since, above 0 and under 2.0 ([`FADE`], [`FADE_PER_SECOND`]); 0 at d <= 0 and from 2.0 on (the
/// weight starts at 0 and only that range sets it).
pub fn fade_weight(now: f64, since: f64) -> f32 {
    let d = (now - since) as f32;
    if d > 0.0 && d < FADE {
        1.0 - d * FADE_PER_SECOND
    } else {
        0.0
    }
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

/// A playing face animation as `OC3Ent::Face::FxActorInstance` keeps it (`PlayAnim` 0x00A0C0A0 starts it, `Tick`
/// 0x00A0BAF0 runs it each frame the player's `Update` 0x00850FB0 gives it). The instance's clock is its first tick's
/// frame time (+0x20, the -2^31 sentinel until then), less a lead (+0x2C): the animation's start when that is before 0
/// (a face whose first key is ahead of its voice begins that long before it), so its local time (+0x28) begins at that
/// start and reaches 0 once the lead has gone. Once the sound is heard its position is the local time. The first tick
/// whose local time reaches 0 tells `Update` to start the voice ([`Tick::NotStarted`], once: +0x30 is then set); one
/// whose local time reaches the animation's end finishes it. `PlayAnim`'s no-lead byte (+0x31) is 0 for every caller
/// there is (the player's `PlayAnimation` and `Update`'s restart), so it is not kept.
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
    /// `PlayAnim` found the animation (0x00A0C312 to 0x00A0C33A): state 1, the clock and the lead not yet taken, not
    /// begun. An animation not found leaves the instance stopped and plays no face, so no `Instance` is made of it.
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

    /// Whether the instance is still in state 1.
    pub fn is_playing(&self) -> bool {
        self.playing
    }

    /// The local time (+0x28) the last tick evaluated the curves at; negative while the lead runs.
    pub fn local_time(&self) -> f32 {
        self.local
    }

    /// `FxActorInstance::Tick` (0x00A0BAF0) for a playing instance, at frame time `clock` with the sound's position in
    /// seconds or -1 (`Update` passes -1 where it has none, 0x00AE2E00): the first tick takes the clock and the lead
    /// (0x00A0BC91 to 0x00A0BCB9); the local time is the position when it is 0 or more (and the clock is rebased to it,
    /// 0x00A0BCC8), else the clock since the start less the lead; one that reaches the end finishes the instance
    /// (0x00A0BD73: state 2, the animation let go) and answers [`Tick::Finished`] (a NaN time does not finish); else
    /// the first time it is 0 or more answers [`Tick::NotStarted`] once (0x00A0BDD2), and every other tick
    /// [`Tick::Running`]. A stopped instance is not ticked by `Update`; it answers finished.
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
    /// The face is what starts the voice: its tick said not begun and a sound is attached
    /// (`SoundEventInstance::Start`).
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

/// A face animation's length as the player reports it (`FacialAnimationPlayer::GetAnimDuration` 0x0084E8B0): the
/// animation's end, or its end less its start where that is longer (a start before 0, the lead of its first key, adds
/// to the length).
pub fn face_duration(start: f32, end: f32) -> f32 {
    end.max(end - start)
}

/// The clock a face is ticked with (`FacialAnimationPlayer::Update` 0x00850FB0, 0x008510DE to 0x00851146): the position
/// of the sound attached to the player (+0x10), read through `SoundEventInstance::GetPlaybackPositionMs` (0x005B65C0;
/// `CContent_FMOD`'s 0x005C05F0 answers the first channel of that event's own group, `GetChannelGroupPositionMs`
/// 0x005BF2C0), so the face's own voice and never another's. `heard` is that voice's position where it sounds;
/// `sound_started` whether the face has started it (`SoundEventInstance::Start`, 0x00851188): until then there is none
/// (inferred, #169: an event not yet started plays no channel, FMOD's own answer), though the line's voice before may
/// still sound. None either where the manager's ignore flag (`SetIgnoreVoicePosition` 0x0084D370, the byte at +0xC8
/// that `UpdatePlayers` 0x0084CAF0 hands each `Update`; only the `capturemovie` launch option sets it) is set. With
/// none the face runs on FaceFX's own clock.
pub fn clock_position(heard: Option<f32>, sound_started: bool, ignore_voice_position: bool) -> Option<f32> {
    heard.filter(|_| sound_started && !ignore_voice_position)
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

    /// A face's duration is its end, plus the lead of a first key before 0.
    #[test]
    fn a_faces_duration_counts_a_lead_before_zero() {
        assert_eq!(face_duration(-0.27, 4.0), 4.27);
        assert_eq!(face_duration(0.0, 4.0), 4.0);
        assert_eq!(face_duration(0.5, 4.0), 4.0, "a start after 0 does not shorten it");
    }

    /// FxActorInstance::Tick 0x00A0BAF0: the local time begins at the animation's negative start (the lead) and the
    /// tick that first reaches 0 says not begun, once (0x00A0BDD2): the face starts the voice at its lead.
    #[test]
    fn fx_actor_instance_tick_0x00a0baf0_starts_the_voice_at_its_lead() {
        let mut face = Instance::play(-0.25, 2.0);
        assert!(face.is_playing());
        assert_eq!(face.tick(10.0, -1.0), Tick::Running);
        assert_eq!(face.local_time(), -0.25, "the lead is |start| (0x00A0BC97)");
        assert_eq!(face.tick(10.125, -1.0), Tick::Running);
        assert_eq!(face.local_time(), -0.125);
        assert_eq!(face.tick(10.25, -1.0), Tick::NotStarted);
        assert_eq!(face.local_time(), 0.0);
        assert_eq!(face.tick(10.5, -1.0), Tick::Running, "told once");
    }

    /// FxActorInstance::Tick 0x00A0BAF0: the animation's end is reached when the local time, lead included, does
    /// (0x00A0BD73).
    #[test]
    fn fx_actor_instance_tick_0x00a0baf0_finishes_at_the_end_plus_the_lead() {
        let mut face = Instance::play(-0.25, 2.0);
        face.tick(10.0, -1.0);
        assert_eq!(face.tick(10.25, -1.0), Tick::NotStarted);
        assert_eq!(
            face.tick(12.0, -1.0),
            Tick::Running,
            "the clock since the start is 2.0, the local time 1.75"
        );
        assert_eq!(face.tick(12.25, -1.0), Tick::Finished);
        assert!(!face.is_playing());
        assert_eq!(face.tick(12.5, -1.0), Tick::Finished);
    }

    /// FxActorInstance::Tick 0x00A0BAF0: the sound's position, once it is 0 or more, 0 counting, is the local time and
    /// the clock is rebased to it (0x00A0BCC8); a later tick without one (-1) goes on from that rebased clock.
    #[test]
    fn fx_actor_instance_tick_0x00a0baf0_follows_the_sounds_position() {
        let mut face = Instance::play(-0.25, 10.0);
        face.tick(1.0, -1.0);
        assert_eq!(face.tick(1.5, 0.75), Tick::NotStarted);
        assert_eq!(face.local_time(), 0.75);
        assert_eq!(face.tick(2.0, -1.0), Tick::Running);
        assert!((face.local_time() - 1.25).abs() < 1e-6);
        let mut zero = Instance::play(0.0, 1.0);
        assert_eq!(zero.tick(3.0, 0.0), Tick::NotStarted);
        assert_eq!(zero.local_time(), 0.0);
    }

    /// FxActorInstance::Tick 0x00A0BAF0: with no negative start there is no lead (0x00A0BC91) and the first tick begins
    /// the voice.
    #[test]
    fn fx_actor_instance_tick_0x00a0baf0_has_no_lead_for_a_start_after_zero() {
        assert_eq!(Instance::play(0.0, 2.0).tick(5.0, -1.0), Tick::NotStarted);
        assert_eq!(Instance::play(0.4, 2.0).tick(5.0, -1.0), Tick::NotStarted);
    }

    /// FacialAnimationPlayer::Update 0x00850FB0: the face starts the voice it has attached on tick 0 (0x00851184), and
    /// a finished looping face stops it and plays again (0x008511D2).
    #[test]
    fn facial_animation_player_update_0x00850fb0_starts_and_restarts_the_voice() {
        assert!(step(Tick::NotStarted, true, false, true).voice_start);
        assert!(!step(Tick::NotStarted, true, false, false).voice_start);
        assert!(!step(Tick::NotStarted, false, false, true).voice_start);
        assert!(!step(Tick::Running, true, false, true).voice_start);
        assert!(step(Tick::Finished, true, true, true).restart);
        assert!(!step(Tick::Finished, true, false, true).restart);
    }

    /// FxActorInstance::Tick 0x00A0BAF0: the curves are evaluated at the local time, before 0 during the lead, held at
    /// the end.
    #[test]
    fn fx_actor_instance_tick_0x00a0baf0_evaluates_curves_at_the_local_time() {
        assert_eq!(face_time(1.5, 4.0), 1.5, "a time inside the animation passes through");
        assert_eq!(face_time(-0.25, 4.0), -0.25);
        assert_eq!(face_time(7.0, 4.0), 4.0);
    }
}
