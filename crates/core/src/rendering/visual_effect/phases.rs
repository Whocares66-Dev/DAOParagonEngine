//! A visual effect's life through its phases (`CCVisualEffect`'s phase, +0x444): an effect is placed, starts at the first
//! of its cast, impact, duration and cessation its animation tree has a clip for, moves on as a clip ends, loops its
//! duration until it is stopped, plays its cessation when stopped and is destroyed at its end. The phase decides which
//! clip plays and which of the row's sounds is heard; the host plays, fades and stops the clips and is told when to
//! destroy the effect.
//!
//! In order, as the exe runs it:
//! 1. Placed (`VfxManager::FinishPlacement` 0x0079D9F0): unless placed held, `AdvancePhase` (0x007EAC30) enters the first
//!    phase the tree has; held, it stays unstarted until `StartHeldEffect` (0x0079D810) advances it the same way.
//! 2. A clip's end (the animation system's event 13, `VfxManager::DestroyEffectIfFinished` 0x0079E3A0): the effect
//!    advances to the next phase its tree has, and is destroyed past its last. A duration's clip loops and raises no
//!    end, so a duration lasts until stopped.
//! 3. A stop (`VfxManager::StopEffect` 0x0079E3E0): an unstarted or done effect is destroyed; an impact alone
//!    (`GetStopMode` 0x007E9AD0) and an effect in its cessation play out; any other leaves for its cessation, the
//!    duration's clip fading out, or is destroyed where the tree has no cessation.
//!
//! Each phase's clip is the tree's animation of that phase's row (`SetPhase::s_phaseAnimationTable` 0x00B23D94: cast
//! 500 vfxcast, impact 502 vfximpact, duration 501 vfxduration, cessation 503 vfxcessation).

use crate::game::effects::DURATION_TEMPORARY;

/// An effect's phase (+0x444). A script or a save never sees it: it decides which clip the effect's model plays, which
/// sound is heard, and when the effect goes. The exe's numbers are 0 for [`Phase::Unstarted`] to 5 for [`Phase::Done`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Phase {
    /// Placed and not started (0): no clip plays and no sound is heard.
    #[default]
    Unstarted,
    /// 1: the cast's clip.
    Cast,
    /// 2: the impact's clip and sound.
    Impact,
    /// 3: the duration's clip, looping, and its sound following the effect.
    Duration,
    /// 4: the cessation's clip and sound; its end destroys the effect.
    Cessation,
    /// 5: past the last phase.
    Done,
}

/// The four phases that play a clip, in the order an effect goes through them.
pub const PLAYED: [Phase; CLIP_PHASES] = [Phase::Cast, Phase::Impact, Phase::Duration, Phase::Cessation];

/// How many phases play a clip.
pub const CLIP_PHASES: usize = 4;

impl Phase {
    /// The phase's place among the four that play a clip, where it is one: the index of its clip in a tree's
    /// [`PLAYED`] order.
    pub fn clip_slot(self) -> Option<usize> {
        PLAYED.iter().position(|&p| p == self)
    }

    /// The animation row of the phase's clip (the table at 0x00B23D94).
    pub fn animation(self) -> Option<i32> {
        match self {
            Phase::Cast => Some(VFXCAST),
            Phase::Impact => Some(VFXIMPACT),
            Phase::Duration => Some(VFXDURATION),
            Phase::Cessation => Some(VFXCESSATION),
            Phase::Unstarted | Phase::Done => None,
        }
    }

    /// The row's sound a phase plays as it is entered (`CCVisualEffect::PlayPhaseSound` 0x007EA220): none for the cast.
    pub fn sound(self) -> Option<PhaseSound> {
        match self {
            Phase::Impact => Some(PhaseSound::Impact),
            Phase::Duration => Some(PhaseSound::Duration),
            Phase::Cessation => Some(PhaseSound::Cessation),
            Phase::Cast | Phase::Unstarted | Phase::Done => None,
        }
    }
}

/// The cast's animation row, vfxcast.
const VFXCAST: i32 = 0x1F4;
/// The duration's animation row, vfxduration.
const VFXDURATION: i32 = 0x1F5;
/// The impact's animation row, vfximpact.
const VFXIMPACT: i32 = 0x1F6;
/// The cessation's animation row, vfxcessation.
const VFXCESSATION: i32 = 0x1F7;

/// Which of the row's three sounds a phase plays (`PlayPhaseSound` 0x007EA220). Each is played at the effect's place
/// with the row's volume and pitch; none in the loading mode (0x007EA26F).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhaseSound {
    /// `SoundImpact`, played once (0x007EA36C).
    Impact,
    /// `SoundDuration`: the effect's own instance (+0x458), following the effect each update (`AIUpdate` 0x007E9B80)
    /// and stopped at the next phase change and when the effect goes (0x007EA220, `ResetVisualState` 0x007E9910).
    Duration,
    /// `SoundCessation`, played once (0x007EA4D1).
    Cessation,
}

impl PhaseSound {
    /// Whether the sound is the effect's own instance that follows it and is stopped with the phase.
    pub fn follows_the_effect(self) -> bool {
        self == PhaseSound::Duration
    }
}

/// Whether `CCVisualEffect::PlayPhaseSound` (0x007EA220) goes on as `to` is set (`SetPhase` 0x007EAB50 calls it before it
/// stores the phase): it returns first for the phase the effect is in already (`from`), then in the loading mode (mode 9,
/// 0x007EA26F), both before the duration's instance is stopped, so an effect whose phase changes during a
/// load keeps its duration sounding. Going on, the duration's instance is stopped and the new phase's sound played.
pub fn plays_phase_sound(from: Option<Phase>, to: Phase, loading: bool) -> bool {
    from != Some(to) && !loading
}

/// The lengths in seconds of a tree's four clips as its files give them, in [`PLAYED`] order, 0 for a phase the tree
/// lacks: what `CCObject::AnimationLength` (0x00694E50, through `AnimBase::GetNodeLengthById` 0x00A5F7A0) answers of the
/// effect's object for each phase's row.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ClipLengths([f32; CLIP_PHASES]);

impl ClipLengths {
    /// The lengths in [`PLAYED`] order.
    pub const fn new(seconds: [f32; CLIP_PHASES]) -> Self {
        Self(seconds)
    }

    /// The length of a phase's clip; 0 for a phase that plays none.
    pub fn of(&self, phase: Phase) -> f32 {
        phase.clip_slot().map_or(0.0, |at| self.0[at])
    }

    /// Sets the length of a phase's clip; a phase that plays none has nothing to set.
    pub fn set(&mut self, phase: Phase, seconds: f32) {
        if let Some(at) = phase.clip_slot() {
            self.0[at] = seconds;
        }
    }

    /// A clip's length as `GetStopMode` (0x007E9AD0) reads it: whole milliseconds (`GetLengthMs` 0x00A38ED0), so a clip
    /// under a millisecond is as none, and a negative length (the exe's `MISSING_NODE_MS` for a named row no tree has) is
    /// below none (the signed tests at 0x007E9ADD and 0x007E9AED).
    fn milliseconds(&self, phase: Phase) -> i32 {
        let row = phase.animation().unwrap_or_default();
        crate::animation::get_node_length_by_id(row, Some(self.of(phase)), true)
    }

    /// `GetStopMode` (0x007E9AD0) answering 1: an impact of a millisecond or more and no duration of one. Such an effect
    /// plays out when stopped.
    pub fn impact_only(&self) -> bool {
        self.milliseconds(Phase::Duration) <= 0 && self.milliseconds(Phase::Impact) > 0
    }

    /// What `EffectsManager::FitDurationToVisual` (0x0079FA70, from `AgeEffect` 0x007A0B10 once the visual has begun)
    /// makes of the duration of an effect whose duration is fitted (`EffectData::keeps_its_duration`, 0x0079F380, false):
    /// an instant one with more than an impact, or a lasting one with an impact only, becomes temporary for its impact
    /// and duration clips; a temporary one ends the cessation's length early, an impact-only one no later than its clips.
    /// A clip of negative length counts as none (0x0079FAFE, 0x0079FB20, 0x0079FB4B). None: unchanged. The answer is the
    /// duration type and the duration.
    ///
    /// All of it is in whole milliseconds, as the exe's ints are: the effect's duration (+0x24) and each clip's length as
    /// `CCObject::AnimationLength` (0x00694E50) answers it, cut to a millisecond clip by clip (`GetLengthMs`) before any
    /// is added or taken off, so two clips of 1.2345 s and 0.5678 s are 1801 ms together, not 1802.
    pub fn fitted_duration(&self, duration_type: i32, duration_ms: i32) -> Option<(i32, i32)> {
        let only = self.impact_only();
        match duration_type {
            DURATION_INSTANT if only => return None,
            DURATION_INSTANT | DURATION_TEMPORARY => {}
            _ if !only => return None,
            _ => {}
        }
        let length = |phase: Phase| self.milliseconds(phase).max(0);
        let clips = length(Phase::Impact) + length(Phase::Duration);
        if duration_type != DURATION_TEMPORARY {
            return Some((DURATION_TEMPORARY, clips));
        }
        let lasting = if only { duration_ms.min(clips) } else { duration_ms };
        Some((DURATION_TEMPORARY, (lasting - length(Phase::Cessation)).max(0)))
    }
}

/// An effect's duration type for one that ends at once (`DurationType` 1).
const DURATION_INSTANT: i32 = crate::game::effects::DURATION_INSTANT;

/// Which phases an effect's tree has a clip for (`AnimBase::HasAnimationById`, asked by `SetPhase` 0x007EAB50).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TreeClips([bool; CLIP_PHASES]);

impl TreeClips {
    /// Whether the tree has the cast's, impact's, duration's and cessation's clip, in [`PLAYED`] order.
    pub const fn new(has: [bool; CLIP_PHASES]) -> Self {
        Self(has)
    }

    /// Whether the tree has the phase's clip.
    pub fn has(&self, phase: Phase) -> bool {
        phase.clip_slot().is_some_and(|at| self.0[at])
    }

    /// The first phase from `from` on the tree has (`AdvancePhase` 0x007EAC30 passes over the ones it lacks), else
    /// done. A tree with no clip at all goes from unstarted to done at once in the exe and is then destroyed by
    /// nothing, as no clip ends: it lives clipless until stopped, its emitters at their blueprint's values. That is
    /// held here as a duration with no clip, which plays no sound and never ends.
    fn first_from(&self, from: Phase) -> Phase {
        if from >= Phase::Done {
            return Phase::Done;
        }
        if self.0.iter().all(|has| !has) {
            return Phase::Duration;
        }
        PLAYED
            .into_iter()
            .filter(|&p| p >= from)
            .find(|&p| self.has(p))
            .unwrap_or(Phase::Done)
    }
}

/// How long an effect lasts once its phases run out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lasting {
    /// A visual effect (`CCVisualEffect`): destroyed past its last phase.
    #[default]
    UntilDone,
    /// A model played while its owner lasts: a room's effect model (the room's loader adds a plain model to the scene,
    /// 0x0053A510, with no `CCVisualEffect` and no phases: DAOLib `EFFECTS.md`, "An effect a level places"), a
    /// projectile's model (prj_base's ModelName, whose launch plays its duration, 0x007E80E0), and the selection rings,
    /// the aim's mark and the paper doll's copies as Paragon places them. Past its last phase it keeps a duration, and
    /// it goes with its owner or by a stop.
    WhileOwnerLasts,
}

/// A change of phase the host is to play: the clip of the phase entered from its start, at no weight, fading in at
/// the blend rate (`PlayPhaseAnimation` 0x007E9950), the clips left behind stopped outright (`StopPhaseAnimation`
/// 0x007E99A0) but for the duration's when `fade_duration` (`FadeOutPhaseAnimation` 0x007E99D0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhaseChange {
    /// The phase entered.
    pub to: Phase,
    /// The duration's clip, left for the cessation, fades out instead of stopping.
    pub fade_duration: bool,
}

/// What a clip's end does to the effect (`DestroyEffectIfFinished` 0x0079E3A0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipEnd {
    /// The duration's clip loops: no end is raised, the phase stays.
    Loops,
    /// The next phase the tree has is entered.
    Entered(PhaseChange),
    /// Past the last phase: the effect is destroyed (`DestroyEffect` 0x0079DF10).
    Destroyed,
}

/// What a stop that is not immediate does (`StopEffect` 0x0079E3E0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    /// Nothing changes: the effect plays out (an impact alone, or already in its cessation).
    PlaysOut,
    /// The cessation is entered.
    Entered(PhaseChange),
    /// The effect is destroyed at once (unstarted, done, or with no cessation).
    Destroyed,
}

/// An effect's phase and what decides its next: the clips its tree has, how long it lasts, and whether it was stopped.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EffectLife {
    phase: Phase,
    tree: TreeClips,
    lengths: ClipLengths,
    lasting: Lasting,
    stopped: bool,
}

impl EffectLife {
    /// An effect placed (`FinishPlacement` 0x0079D9F0): unless `held`, advanced from unstarted into the first phase its
    /// tree has (`AdvancePhase`, CALL 0x0079DA7B); held, unstarted until [`Self::start_held`].
    pub fn placed(tree: TreeClips, lengths: ClipLengths, held: bool) -> Self {
        let phase = if held {
            Phase::Unstarted
        } else {
            tree.first_from(Phase::Cast)
        };
        Self {
            phase,
            tree,
            lengths,
            lasting: Lasting::UntilDone,
            stopped: false,
        }
    }

    /// A model played while its owner lasts ([`Lasting::WhileOwnerLasts`]): in its duration where the tree has one,
    /// else the first phase it has.
    pub fn kept(tree: TreeClips, lengths: ClipLengths) -> Self {
        let mut life = Self::placed(tree, lengths, false);
        life.lasting = Lasting::WhileOwnerLasts;
        if tree.has(Phase::Duration) {
            life.phase = Phase::Duration;
        }
        life
    }

    /// The phase it is in.
    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// Whether it is a model played while its owner lasts ([`Lasting::WhileOwnerLasts`]).
    pub fn lasts_while_its_owner(&self) -> bool {
        self.lasting == Lasting::WhileOwnerLasts
    }

    /// Whether it was stopped and is playing its cessation out.
    pub fn is_stopping(&self) -> bool {
        self.stopped
    }

    /// The sound of the phase it is in, where that phase plays its clip (`SetPhase` 0x007EAB50 sounds only a phase whose
    /// clip the tree has, so a clipless duration is silent).
    pub fn sound(&self) -> Option<PhaseSound> {
        self.phase.sound().filter(|_| self.tree.has(self.phase))
    }

    /// `AdvancePhase` (0x007EAC30) asked from outside a clip's end: an unstarted effect enters the first phase its tree
    /// has, the cast among them; a started one the first later one it has; one in its cessation or done is done. The
    /// duration's clip, left for the cessation, fades out (0x007EACFD); the cast's and impact's stop outright.
    pub fn advance(&mut self) -> PhaseChange {
        let from = match self.phase {
            Phase::Unstarted => Phase::Cast,
            Phase::Cessation | Phase::Done => Phase::Done,
            started => PLAYED[started.clip_slot().unwrap_or_default() + 1],
        };
        let was_in_duration = self.phase == Phase::Duration;
        self.phase = self.tree.first_from(from);
        PhaseChange {
            to: self.phase,
            fade_duration: was_in_duration && self.phase == Phase::Cessation && self.tree.has(Phase::Duration),
        }
    }

    /// `VfxManager::StartHeldEffect` (0x0079D810): an unstarted effect is advanced into its first phase; a started one
    /// is left as it is (0x0079D827).
    pub fn start_held(&mut self) -> Option<PhaseChange> {
        (self.phase == Phase::Unstarted).then(|| self.advance())
    }

    /// The clip of the phase it is in has ended (`DestroyEffectIfFinished` 0x0079E3A0): a duration not stopped loops;
    /// any other phase advances, and past the last the effect is destroyed, unless it lasts while its owner does and was
    /// not stopped, when it keeps a duration.
    pub fn clip_ended(&mut self) -> ClipEnd {
        if self.phase == Phase::Duration && !self.stopped {
            return ClipEnd::Loops;
        }
        let change = self.advance();
        if change.to == Phase::Done && self.lasting == Lasting::WhileOwnerLasts && !self.stopped {
            self.phase = Phase::Duration;
            return ClipEnd::Entered(PhaseChange {
                to: Phase::Duration,
                fade_duration: false,
            });
        }
        if change.to == Phase::Done {
            ClipEnd::Destroyed
        } else {
            ClipEnd::Entered(change)
        }
    }

    /// `VfxManager::StopEffect` (0x0079E3E0) not immediate: an effect done or unstarted is destroyed (0x0079E3F2,
    /// 0x0079E3FE); an impact alone (`GetStopMode` 1, 0x0079E409) and an effect in its cessation (0x0079E40E) play out;
    /// any other stops its cast's and impact's clips, fades its duration's (0x0079E436) and enters its cessation
    /// (`SetPhase(4)` 0x0079E43F), or is destroyed where its tree has none (0x0079E446).
    pub fn stop(&mut self) -> Stop {
        if matches!(self.phase, Phase::Unstarted | Phase::Done) {
            self.phase = Phase::Done;
            return Stop::Destroyed;
        }
        if self.lengths.impact_only() || self.phase == Phase::Cessation {
            return Stop::PlaysOut;
        }
        self.stopped = true;
        let fade_duration = self.phase == Phase::Duration && self.tree.has(Phase::Duration);
        if self.tree.has(Phase::Cessation) {
            self.phase = Phase::Cessation;
            Stop::Entered(PhaseChange {
                to: Phase::Cessation,
                fade_duration,
            })
        } else {
            self.phase = Phase::Done;
            Stop::Destroyed
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // PlayPhaseSound 0x007EA220: the phase it is in already, and the loading mode (0x007EA26F), return before the
    // duration's stop; any other change stops it and sounds the new phase.
    #[test]
    fn play_phase_sound_0x007ea220_returns_in_the_loading_mode_before_the_durations_stop() {
        assert!(!plays_phase_sound(Some(Phase::Duration), Phase::Duration, false));
        assert!(!plays_phase_sound(Some(Phase::Duration), Phase::Cessation, true));
        assert!(plays_phase_sound(Some(Phase::Duration), Phase::Cessation, false));
        assert!(plays_phase_sound(None, Phase::Impact, false));
    }

    /// The lengths of a tree's clips, in the order cast, impact, duration, cessation.
    fn impact_only(seconds: [f32; CLIP_PHASES]) -> bool {
        ClipLengths::new(seconds).impact_only()
    }

    /// The fit of a duration given, and answered, in seconds that are whole milliseconds.
    fn fitted_duration(seconds: [f32; CLIP_PHASES], duration_type: i32, duration: f32) -> Option<(i32, f32)> {
        ClipLengths::new(seconds)
            .fitted_duration(duration_type, (duration * 1000.0) as i32)
            .map(|(kind, ms)| (kind, ms as f32 / 1000.0))
    }

    /// When a visual effect's duration is fitted to its visual, the engine shall work in whole milliseconds, each clip's
    /// length cut to a millisecond before the clips are added or taken off the effect's own whole milliseconds.
    /// [EffectsManager::FitDurationToVisual 0x0079FA70; CCObject::AnimationLength 0x00694E50]
    #[test]
    fn a_fitted_duration_is_whole_milliseconds_clip_by_clip() {
        let clips = ClipLengths::new([0.0, 1.2345, 0.5678, 0.2509]);
        assert_eq!(
            clips.fitted_duration(INSTANT, 0),
            Some((DURATION_TEMPORARY, 1234 + 567))
        );
        assert_eq!(
            clips.fitted_duration(DURATION_TEMPORARY, 4999),
            Some((DURATION_TEMPORARY, 4999 - 250))
        );
    }

    /// An instant effect's duration type.
    const INSTANT: i32 = DURATION_INSTANT;
    /// A lasting duration type that is neither instant nor temporary (permanent, 3).
    const PERMANENT: i32 = 3;

    /// A tree with clips for the phases named, each 1 s long.
    fn tree(phases: &[Phase]) -> (TreeClips, ClipLengths) {
        let has = PLAYED.map(|p| phases.contains(&p));
        (
            TreeClips::new(has),
            ClipLengths::new(has.map(|h| if h { 1.0 } else { 0.0 })),
        )
    }

    use Phase::{Cast, Cessation, Done, Duration, Impact, Unstarted};
    const ALL: &[Phase] = &[Cast, Impact, Duration, Cessation];

    /// An effect of a tree of `phases`, placed, then advanced from outside `advances` times.
    fn advanced(phases: &[Phase], held: bool, advances: usize) -> (Phase, bool) {
        let (t, l) = tree(phases);
        let mut life = EffectLife::placed(t, l, held);
        let mut fade = false;
        for _ in 0..advances {
            fade = life.advance().fade_duration;
        }
        (life.phase(), fade)
    }

    /// `AdvancePhase` (0x007EAC30), asked from outside a clip's end, case by case: the phase it goes to from where it is,
    /// and whether the duration's clip fades out. From unstarted it tries the cast (0x007EAC40), then 2, 3, 4
    /// (0x007EAC54, 0x007EAC8C, 0x007EACD1); from a phase, only the later ones; from the cessation or done it is done
    /// (0x007EAD0F). Only the duration's clip left for the cessation fades (0x007EACFD).
    #[test]
    fn an_advance_enters_the_next_phase_the_tree_has() {
        let cases: &[(&str, &[Phase], bool, usize, Phase, bool)] = &[
            ("an unstarted effect starts at its cast", ALL, true, 1, Cast, false),
            (
                "a castless one at its impact",
                &[Impact, Duration],
                true,
                1,
                Impact,
                false,
            ),
            (
                "one with a duration alone at its duration",
                &[Duration],
                true,
                1,
                Duration,
                false,
            ),
            (
                "one with a cessation alone at its cessation",
                &[Cessation],
                true,
                1,
                Cessation,
                false,
            ),
            ("from the cast to the impact", ALL, false, 1, Impact, false),
            (
                "from the cast past a missing impact",
                &[Cast, Duration, Cessation],
                false,
                1,
                Duration,
                false,
            ),
            (
                "from the cast to the cessation",
                &[Cast, Cessation],
                false,
                1,
                Cessation,
                false,
            ),
            ("from a lone cast to done", &[Cast], false, 1, Done, false),
            ("from the impact to the duration", ALL, false, 2, Duration, false),
            (
                "from the impact past a missing duration",
                &[Cast, Impact, Cessation],
                false,
                2,
                Cessation,
                false,
            ),
            ("from the impact to done", &[Cast, Impact], false, 2, Done, false),
            (
                "from the duration to the cessation, fading",
                ALL,
                false,
                3,
                Cessation,
                true,
            ),
            (
                "from the duration to done",
                &[Cast, Impact, Duration],
                false,
                3,
                Done,
                false,
            ),
            ("from the cessation to done", ALL, false, 4, Done, false),
            ("done stays done", ALL, false, 5, Done, false),
        ];
        for &(case, phases, held, advances, phase, fade) in cases {
            assert_eq!(advanced(phases, held, advances), (phase, fade), "{case}");
        }
    }

    /// `StartHeldEffect` (0x0079D810): an unstarted effect is advanced into its first phase; a started one is left
    /// (0x0079D827), so a second start does nothing. `EndEffect` (0x00765400) starts it, then advances once more past
    /// the phase the start gave.
    #[test]
    fn a_held_effect_starts_once_at_its_first_phase() {
        let (t, l) = tree(ALL);
        let mut life = EffectLife::placed(t, l, true);
        assert_eq!(life.phase(), Unstarted);
        assert_eq!(life.sound(), None, "an unstarted effect makes no sound");
        assert_eq!(
            life.start_held(),
            Some(PhaseChange {
                to: Cast,
                fade_duration: false
            })
        );
        assert_eq!(life.start_held(), None);
        assert_eq!(life.phase(), Cast);
        life.advance();
        assert_eq!(life.phase(), Impact);
    }

    /// `AdvancePhase` (0x007EAC30): a tree with no clip at all keeps a clipless duration, which no clip's end moves on
    /// and which plays no sound; a stop then destroys it.
    #[test]
    fn a_tree_with_no_clip_keeps_a_silent_duration_until_stopped() {
        let mut life = EffectLife::placed(TreeClips::default(), ClipLengths::default(), false);
        assert_eq!(life.phase(), Duration);
        assert_eq!(life.sound(), None);
        assert_eq!(life.clip_ended(), ClipEnd::Loops);
        assert_eq!(life.stop(), Stop::Destroyed);
    }

    /// A model kept while its owner lasts starts in its duration where it has one, and past its last phase keeps a
    /// duration instead of going; a stop still ends it.
    #[test]
    fn a_kept_model_keeps_a_duration_while_its_owner_lasts() {
        let (t, l) = tree(ALL);
        assert_eq!(EffectLife::kept(t, l).phase(), Duration);
        let (t, l) = tree(&[Cast]);
        let mut life = EffectLife::kept(t, l);
        assert_eq!(life.phase(), Cast);
        assert_eq!(
            life.clip_ended(),
            ClipEnd::Entered(PhaseChange {
                to: Duration,
                fade_duration: false
            })
        );
        assert_eq!(life.clip_ended(), ClipEnd::Loops);
        assert_eq!(life.stop(), Stop::Destroyed, "no cessation: it goes");
    }

    /// `GetStopMode` (0x007E9AD0), case by case: an impact of 1 ms or more and no duration of one is stop mode 1; lengths
    /// are whole milliseconds, truncated (`GetLengthMs` 0x00A38ED0), and a negative one (`MISSING_NODE_MS`) is no clip
    /// (the signed tests at 0x007E9ADD and 0x007E9AED). The cast and cessation are not asked.
    #[test]
    fn the_stop_mode_is_an_impact_without_a_duration() {
        let missing = crate::game::cast::MISSING_NODE_MS as f32 / 1000.0;
        let cases: &[(&str, [f32; CLIP_PHASES], bool)] = &[
            ("an impact alone", [0.0, 1.0, 0.0, 0.0], true),
            ("the cast and cessation not asked", [2.0, 0.5, 0.0, 3.0], true),
            ("a single millisecond of impact", [0.0, 0.001, 0.0, 0.0], true),
            ("a duration", [0.0, 1.0, 2.0, 0.0], false),
            ("a duration alone", [0.0, 0.0, 2.0, 0.0], false),
            ("a single millisecond of duration", [0.0, 1.0, 0.001, 0.0], false),
            ("neither", [0.0; CLIP_PHASES], false),
            ("a cast and cessation alone", [1.0, 0.0, 0.0, 1.0], false),
            ("a duration under 1 ms is none", [0.0, 1.0, 0.0009, 0.0], true),
            ("an impact under 1 ms is none", [0.0, 0.0009, 0.0, 0.0], false),
            ("a missing duration", [0.0, 1.0, missing, 0.0], true),
            ("a missing impact", [0.0, missing, 0.0, 0.0], false),
            ("both missing", [0.0, missing, missing, 0.0], false),
        ];
        for &(case, seconds, only) in cases {
            assert_eq!(impact_only(seconds), only, "{case}");
        }
    }

    /// `FitDurationToVisual` (0x0079FA70), case by case: the duration type and duration an effect leaves with, from its
    /// clips (cast, impact, duration, cessation), its type and its duration.
    #[test]
    fn a_visuals_clips_fit_the_effects_duration() {
        let temporary = |seconds: f32| Some((DURATION_TEMPORARY, seconds));
        let cases: &[(&str, [f32; CLIP_PHASES], i32, f32, Option<(i32, f32)>)] = &[
            // `JNZ 0x0079fc05` at 0x0079FACD.
            (
                "an impact-only instant effect is left",
                [0.0, 1.0, 0.0, 0.5],
                INSTANT,
                4.0,
                None,
            ),
            (
                "a cast and impact instant one is left",
                [2.0, 1.5, 0.0, 0.0],
                INSTANT,
                0.0,
                None,
            ),
            // +0x28 = 2 at 0x0079FBCB, +0x2C at 0x0079FBD2: the cast, cessation and old duration not counted.
            (
                "an instant one lasts its impact and duration",
                [4.0, 1.0, 2.0, 8.0],
                INSTANT,
                16.0,
                temporary(3.0),
            ),
            (
                "a duration clip without an impact",
                [0.0, 0.0, 2.5, 0.0],
                INSTANT,
                0.0,
                temporary(2.5),
            ),
            // `JZ 0x0079fc05` at 0x0079FADC.
            (
                "a lasting one with a duration is left",
                [0.0, 1.0, 2.0, 0.5],
                PERMANENT,
                0.0,
                None,
            ),
            (
                "a lasting one with a duration alone is left",
                [0.0, 0.0, 2.0, 0.0],
                PERMANENT,
                7.0,
                None,
            ),
            // 0x0079FBC0..0x0079FBD2.
            (
                "a lasting impact-only one is made temporary",
                [0.0, 1.5, 0.0, 0.5],
                PERMANENT,
                0.0,
                temporary(1.5),
            ),
            // 0x0079FBA0, never below 0 (0x0079FBA7..0x0079FBB1), not capped at its clips.
            (
                "a temporary one ends its cessation early",
                [0.0, 1.0, 2.0, 0.5],
                DURATION_TEMPORARY,
                10.0,
                temporary(9.5),
            ),
            (
                "not below 0",
                [0.0, 1.0, 2.0, 0.5],
                DURATION_TEMPORARY,
                0.25,
                temporary(0.0),
            ),
            (
                "exactly 0",
                [0.0, 1.0, 2.0, 0.5],
                DURATION_TEMPORARY,
                0.5,
                temporary(0.0),
            ),
            // `CMP EBX,EDI; JL` at 0x0079FB68, `JNS` at 0x0079FB70.
            (
                "an impact-only temporary one is capped at its clips",
                [0.0, 1.0, 0.0, 0.25],
                DURATION_TEMPORARY,
                10.0,
                temporary(0.75),
            ),
            (
                "shorter than its clips: its own",
                [0.0, 1.0, 0.0, 0.25],
                DURATION_TEMPORARY,
                0.5,
                temporary(0.25),
            ),
            (
                "a cessation past its clips",
                [0.0, 1.0, 0.0, 2.0],
                DURATION_TEMPORARY,
                10.0,
                temporary(0.0),
            ),
            // `TEST EAX,EAX; JGE` at 0x0079FAFE, 0x0079FB20, 0x0079FB4B.
            (
                "a negative impact counts as none",
                [0.0, -1.0, 2.0, 0.0],
                INSTANT,
                0.0,
                temporary(2.0),
            ),
            (
                "a negative cessation counts as none",
                [0.0, 1.0, 2.0, -0.5],
                DURATION_TEMPORARY,
                10.0,
                temporary(10.0),
            ),
        ];
        for &(case, seconds, duration_type, duration, fitted) in cases {
            assert_eq!(fitted_duration(seconds, duration_type, duration), fitted, "{case}");
        }
    }

    /// `FitDurationToVisual` (0x0079FA70) changes nothing when the flag `AgeEffect` passes is true (`JNZ 0x0079fbdc` at
    /// 0x0079FAE7): that flag is `IsHeldOrNonVisualEffect` (0x0079F380), true for an effect of another type and for a held
    /// visual effect, so the fit is made only for a visual effect not held.
    #[test]
    fn the_fit_is_made_only_for_a_visual_effect_not_held() {
        let visual = crate::game::effects::EffectData {
            kind: crate::game::effects::TYPE_VISUAL_EFFECT,
            ..crate::game::effects::EffectData::default()
        };
        assert!(!visual.keeps_its_duration());
        let mut held = visual.clone();
        held.engine.set(crate::game::effects::HELD_MARK, 1);
        assert!(held.keeps_its_duration());
        let other = crate::game::effects::EffectData {
            kind: crate::game::effects::TYPE_VISUAL_EFFECT + 1,
            ..crate::game::effects::EffectData::default()
        };
        assert!(other.keeps_its_duration());
    }
}
