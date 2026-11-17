//! `EC::Cutscene::Actor`'s look-at realign: `RealignOrientation` and the head-tracking flags.

use crate::conversation::cutscene::actions::ActionKind;

/// `Actor::HasHeadtrackingAction` (0x007D09C0): whether any of its actions is a head-tracking (28) one.
pub fn has_headtracking_action(kinds: &[u8]) -> bool {
    kinds.contains(&(ActionKind::Headtracking as u8))
}

/// `Actor::HasRealignContAt` (0x007D0A50): whether any head-tracking action with RealignCont (+0x31) holds the time, from
/// `start <= time + 1e-4` to `time - 1e-4 <= stop`. `tracks` are those actions' (realign, start, stop). The sums are the x87's,
/// in double with the double 1e-4 ([`SEEK_NEAR`]) and never rounded to a float (`FCOMPP` at 0x007D0AEF, the stop's at 0x007D0AFF).
pub fn has_realign_cont_at(tracks: &[(bool, f32, f32)], time: f32) -> bool {
    let time = f64::from(time);
    tracks.iter().any(|&(realign, start, stop)| {
        realign && f64::from(start) <= time + SEEK_NEAR && time - SEEK_NEAR <= f64::from(stop) // 0x007D0AEF
    })
}

/// The double 1e-4 at 0x00B10B98 a time is compared with for the cut's start (`UpdateBetweenCategories` 0x007D8687, 0x007D86D0),
/// the margin a step's own time must clear past its last other time to be added (`CutscenePlayer::CollectStepTimes` 0x007DA1B7),
/// and an action's liveness margin either side of its interval (`Actor::Advance` 0x007DA388 and 0x007DA3C8, [`live`]).
pub const SEEK_NEAR: f64 = 1e-4;

/// The angle `RealignOrientation` (0x007D0850) holds the offset to, in degrees: the float at 0x00C111DC (10.0 in the exe's image,
/// read by `FLD` at 0x007D095B and written by nothing in the exe).
pub const REALIGN_LIMIT_DEGREES: f32 = 10.0;

/// The double 0.5 at 0x00AE70F8 the limit is multiplied by (`FMUL` at 0x007D0967), a quaternion's dot being the cosine of half the
/// angle between two turns.
pub const REALIGN_HALF: f64 = 0.5;

/// The cosine `RealignOrientation` compares the offsets' dot with (0x007D095B to 0x007D0974): the limit times the degrees' double
/// at 0x00AF14C0 (0x007D0961, [`crate::math::angle::RADIANS_PER_DEGREE`]) times 0.5, `_CIcos` of it.
pub fn realign_cos_limit() -> f32 {
    let angle = (f64::from(REALIGN_LIMIT_DEGREES) * crate::math::angle::RADIANS_PER_DEGREE * REALIGN_HALF) as f32;
    f64::from(angle).cos() as f32
}

/// The look-at flags an actor keeps (`Actor` +0x15E, +0x15F, +0x160, +0x161, +0x162) for `RealignOrientation` (0x007D0850): whether the
/// model's eye offset is passed to the look-at (+0x15E), whether the test against the offset it has is skipped (+0x15F), whether the
/// offset was passed the last time (+0x160), the start of a head tracking realigning (+0x161), and whether a head tracking has
/// applied the look since the step began (+0x162). The counter +0x164 and the player byte +0x11E that gates it are not kept:
/// +0x11E is written by the player's two constructors (0x007E26E0, 0x007E2A70) as 0 and by nothing else, so the counter's branch
/// (0x007D088B, 0x007D0899) never realigns, and the counter is read only there.
/// What the crossing of category 20 knows of an actor (`UpdateBetweenCategories` 0x007D8610).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CrossingActor {
    /// It has a look-at (`GetLookAt` 0x007CF730 not null, 0x007D865E).
    pub has_look_at: bool,
    /// It has a head-tracking action (`HasHeadtrackingAction` 0x007D09C0).
    pub has_headtracking: bool,
    /// A `RealignCont` head tracking is live at the time (`HasRealignContAt` 0x007D0A50).
    pub realign_cont_at: bool,
    /// Its pose (+0x454, `CutsceneActorPose`); None for -1.
    pub pose: Option<i32>,
    /// The pose its creature stood in before the cut (+0x458, `CutsceneActorPreviousPose`); None for -1.
    pub previous_pose: Option<i32>,
}

/// What the crossing asks of the actor's look-at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Crossed {
    /// `ResetToNeutral` then `ClearEyeOffsetRotation` (0x007D8692, 0x007D86A0).
    pub reset_to_neutral: bool,
    /// `RealignOrientation` follows (0x007D871F).
    pub realign: bool,
}

/// The look-at part of `Actor::Reset` (0x007D8920, from `CutscenePlayer::Teardown` 0x007E10A0 for every actor and from `Update`'s
/// state 5 rewind, which the player never enters): an actor with a look-at (`GetLookAt` 0x007CF730, not null: `TEST` of the result at
/// 0x007D8AD9) that is no participant of the cut's conversation (`FindConversationParticipant` 0x007CD250 null, `JNZ` at 0x007D8ADD) has
/// it reset to neutral without a restart (`ResetToNeutralNoRestart` 0x006CAB40) and its clips begun again (`StartPartClips` 0x006C9EF0).
/// A participant's look-at is the conversation's (`Conversation::~Conversation` 0x007F1040 resumes it).
pub fn resets_look_at_at_cut_end(has_look_at: bool, conversation_participant: bool) -> bool {
    has_look_at && !conversation_participant
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Realign {
    pub offset: bool,
    pub skip_test: bool,
    pub passed: bool,
    pub start: bool,
    pub applied: bool,
}

impl Realign {
    /// `Actor::Advance` (0x007DA1E0) clears +0x15E, +0x15F and +0x161 first (the stores at 0x007DA24E, 0x007DA255, 0x007DA25C).
    pub fn advance(&mut self) {
        self.offset = false;
        self.skip_test = false;
        self.start = false;
    }

    /// `CutscenePlayer::Step` (0x007DD4C0) clears +0x162 of every actor before its times (the store at the head of its loop).
    pub fn step(&mut self) {
        self.applied = false;
    }

    /// The look-at part of `UpdateBetweenCategories` (0x007D8610) in the crossing of category 20, for an actor that has a look-at
    /// (`GetLookAt` null ends it, 0x007D865E). First the neutral reset: an actor with no pose (+0x454 -1, 0x007D8667) whose creature
    /// stood in one before the cut (+0x458, `CutsceneActorPreviousPose`, not -1, 0x007D8671) at a time under 1e-4 (0x007D867C) has
    /// its look-at reset to neutral and its eye offset cleared (`ResetToNeutral` CALL 0x006CAB90 at 0x007D8692, `ClearEyeOffsetRotation`
    /// CALL 0x006CA130 at 0x007D86A0) and the offset, the skip and the realign set (0x007D86A5, 0x007D86AB, 0x007D86B1). Then, for a
    /// head-tracking action (`HasHeadtrackingAction` 0x007D09C0, the call at 0x007D86B9): at a time under 1e-4 (0x007D86D0) the offset
    /// and the realign are set (the stores at 0x007D86E3, 0x007D86E9), and with the player seeking (state 5, 0x007D86F6) the test is
    /// skipped (0x007D86F8); a `RealignCont` action live at the time (`HasRealignContAt` 0x007D0A50, 0x007D8707) sets the offset
    /// (0x007D8710). Answers whether the look-at is reset and whether `RealignOrientation` follows (the call at 0x007D871F is made for
    /// any head-tracking actor with a look-at).
    pub fn crossing(&mut self, time: f32, seeking: bool, actor: CrossingActor) -> Crossed {
        let CrossingActor {
            has_look_at,
            has_headtracking,
            realign_cont_at,
            pose,
            previous_pose,
        } = actor;
        if !has_look_at {
            return Crossed::default();
        }
        let reset_to_neutral = pose.is_none() && previous_pose.is_some() && f64::from(time) < SEEK_NEAR;
        if reset_to_neutral {
            self.offset = true;
            self.skip_test = true;
            self.start = true;
        }
        if !has_headtracking {
            return Crossed {
                reset_to_neutral,
                realign: false,
            };
        }
        if f64::from(time) < SEEK_NEAR {
            self.offset = true;
            self.start = true;
            if seeking {
                self.skip_test = true;
            }
        }
        if realign_cont_at {
            self.offset = true;
        }
        Crossed {
            reset_to_neutral,
            realign: true,
        }
    }

    /// `ActionHeadtracking::Update` (0x007D0D00) on its first update with RealignStart (+0x30, the action's field 5628): the three
    /// flags set (the stores at 0x007D0D84, 0x007D0D8E and 0x007D0D98) and `RealignOrientation` at once.
    pub fn update(&mut self) {
        self.offset = true;
        self.skip_test = true;
        self.start = true;
    }

    /// `Actor::RealignOrientation` (0x007D0850) for the offset it passes to the look-at, `dot` being the absolute dot of the model's
    /// eye offset with the one the look-at holds (`Dot4` 0x004CB3B0, called at 0x007D093D, `FABS` 0x007D0942). With +0x162 set and no
    /// realign (+0x161 clear, 0x007D08BA) the offset flag is cleared first (0x007D08C0); the offset is then asked for as +0x15E says
    /// (0x007D08F7). Unless +0x15F or +0x160 is set (0x007D092A, 0x007D0933) an offset within the limit's cosine of the one held
    /// (`cos` < `dot` is false, the test at 0x007D0988, 0x007D098B) is not passed. Stores +0x160 (0x007D099E) and answers whether to
    /// pass the offset to `SetEyePlacement` (the call at 0x007D09A7).
    pub fn realign_orientation(&mut self, dot: f32) -> bool {
        if self.applied && !self.start {
            self.offset = false;
        }
        let passed = self.offset
            && (self.skip_test
                || self.passed
                || realign_cos_limit().partial_cmp(&dot.abs()) != Some(std::cmp::Ordering::Less));
        self.passed = passed;
        passed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation::cutscene::cut_player::Clock;

    /// Fixture: a time past the cut's start, in seconds.
    const FIXTURE_LATER: f32 = 1.5;
    /// Fixture: the absolute dot of two offsets of the same turn.
    const FIXTURE_SAME: f32 = 1.0;
    /// Fixture: the absolute dot of two offsets a quarter turn apart.
    const FIXTURE_APART: f32 = 0.5;
    /// Fixture: the cosine of half the limit, 5 degrees, to the precision of a float.
    const FIXTURE_COS_LIMIT: f32 = 0.996_194_7;
    /// Fixture: the tolerance the cosine is compared to.
    const FIXTURE_TOLERANCE: f32 = 1e-6;

    /// A realign with the offset asked for.
    fn asking() -> Realign {
        Realign {
            offset: true,
            ..Default::default()
        }
    }

    /// `RealignOrientation` (0x007D0850): the limit is the cosine of half 10 degrees (0x00C111DC, 0x00AF14C0, 0x00AE70F8); an offset
    /// within it of the one held is not passed, one beyond it is, and +0x15F or +0x160 passes it whatever the dot (0x007D092A,
    /// 0x007D0933); +0x160 records whether it was passed (0x007D099E); no offset asked for (+0x15E clear) is none passed.
    #[test]
    fn realign_orientation_0x007d0850_passes_an_offset_only_outside_the_limit() {
        assert!((realign_cos_limit() - FIXTURE_COS_LIMIT).abs() < FIXTURE_TOLERANCE);
        assert!(
            !Realign::default().realign_orientation(FIXTURE_APART),
            "none asked for, none passed"
        );
        let mut r = asking();
        assert!(!r.realign_orientation(FIXTURE_SAME), "within the limit of the one held");
        assert!(!r.passed);
        assert!(r.realign_orientation(FIXTURE_APART), "beyond it");
        assert!(r.passed);
        assert!(
            r.realign_orientation(FIXTURE_SAME),
            "passed last time: kept without the test (+0x160)"
        );
        let mut skip = Realign {
            skip_test: true,
            ..asking()
        };
        assert!(skip.realign_orientation(FIXTURE_SAME), "+0x15F skips the test");
        assert!(
            !asking().realign_orientation(-FIXTURE_SAME),
            "the dot is taken absolute (0x007D0942)"
        );
    }

    /// `RealignOrientation` (0x007D0850): with the look applied since the step began (+0x162) and no realign (+0x161) the offset is
    /// no longer asked for (0x007D08C0); a realign keeps it. `Step` clears +0x162 (0x007DD4C0).
    #[test]
    fn realign_orientation_0x007d0850_stops_asking_once_applied_without_a_realign() {
        let mut r = Realign {
            applied: true,
            ..asking()
        };
        assert!(!r.realign_orientation(FIXTURE_APART));
        assert!(!r.offset);
        let mut start = Realign {
            applied: true,
            start: true,
            ..asking()
        };
        assert!(start.realign_orientation(FIXTURE_APART));
        r.step();
        assert!(!r.applied);
    }

    /// `RealignOrientation` (0x007D0850): +0x162 with no realign clears +0x15E first (0x007D08C0), so even an offset passed last time
    /// (+0x160) or one whose test is skipped (+0x15F) is not passed, and +0x160 ends clear (0x007D099E).
    #[test]
    fn realign_orientation_0x007d0850_applied_without_a_realign_clears_the_offset_first() {
        let mut r = Realign {
            applied: true,
            passed: true,
            skip_test: true,
            ..asking()
        };
        assert!(!r.realign_orientation(FIXTURE_APART));
        assert!(!r.offset);
        assert!(!r.passed);
    }

    /// `RealignOrientation` (0x007D0850): with the realign (+0x161) set, +0x162 does not clear +0x15E (`TEST CL` at 0x007D08BC); the
    /// offset stays asked for and is passed by the test as usual.
    #[test]
    fn realign_orientation_0x007d0850_a_realign_keeps_the_offset_asked_for() {
        let mut r = Realign {
            applied: true,
            start: true,
            ..asking()
        };
        assert!(
            !r.realign_orientation(FIXTURE_SAME),
            "within the limit: the test still runs"
        );
        assert!(r.offset);
        assert!(r.realign_orientation(FIXTURE_APART));
        assert!(r.offset);
    }

    /// `RealignOrientation` (0x007D0850): with +0x15E clear no offset is asked for (null at 0x007D08FD), whatever the dot and even
    /// with +0x15F or +0x160 set, and +0x160 is cleared (0x007D099E).
    #[test]
    fn realign_orientation_0x007d0850_passes_nothing_when_no_offset_is_asked_for() {
        for dot in [FIXTURE_SAME, FIXTURE_APART, 0.0] {
            let mut r = Realign {
                skip_test: true,
                passed: true,
                ..Realign::default()
            };
            assert!(!r.realign_orientation(dot));
            assert!(!r.passed);
        }
    }

    /// `RealignOrientation` (0x007D0850): with the offset asked for, +0x15F or +0x160 passes it without the test (0x007D092A,
    /// 0x007D0933), even for an offset the same as the one held.
    #[test]
    fn realign_orientation_0x007d0850_skip_or_passed_last_time_skips_the_test() {
        let mut skip = Realign {
            skip_test: true,
            ..asking()
        };
        assert!(skip.realign_orientation(FIXTURE_SAME));
        let mut kept = Realign {
            passed: true,
            ..asking()
        };
        assert!(kept.realign_orientation(FIXTURE_SAME));
    }

    /// `RealignOrientation` (0x007D0850): the offset is dropped only where the limit's cosine is below the dot (`TEST AH,5` and `JP`
    /// at 0x007D0988): a dot equal to the cosine is passed, the next float above it is not, and a NaN dot is passed (unordered).
    #[test]
    fn realign_orientation_0x007d0850_drops_only_an_offset_whose_dot_is_above_the_cosine() {
        let cos = realign_cos_limit();
        assert!(asking().realign_orientation(cos), "at the limit: passed");
        let above = f32::from_bits(cos.to_bits() + 1);
        assert!(!asking().realign_orientation(above), "within the limit: dropped");
        let below = f32::from_bits(cos.to_bits() - 1);
        assert!(asking().realign_orientation(below), "beyond the limit: passed");
        assert!(asking().realign_orientation(f32::NAN), "unordered: passed");
    }

    /// `RealignOrientation` (0x007D0850): the dot is taken absolute (`FABS` at 0x007D0942), so a negated offset of one within the limit
    /// is dropped too, and a negated one beyond it passed.
    #[test]
    fn realign_orientation_0x007d0850_takes_the_dot_absolute() {
        assert!(!asking().realign_orientation(-FIXTURE_SAME));
        assert!(asking().realign_orientation(-FIXTURE_APART));
    }

    /// `RealignOrientation` (0x007D0850): +0x160 is whether the offset was passed (0x007D099E); once set the next call passes without
    /// the test, and a call that drops it clears it.
    #[test]
    fn realign_orientation_0x007d0850_records_whether_it_passed() {
        let mut r = asking();
        assert!(r.realign_orientation(FIXTURE_APART));
        assert!(r.passed);
        assert!(r.realign_orientation(FIXTURE_SAME), "passed last time: no test");
        assert!(r.passed);
        r.applied = true;
        assert!(!r.realign_orientation(FIXTURE_APART));
        assert!(!r.passed);
    }

    /// `UpdateBetweenCategories` (0x007D8610), the crossing of category 20 for a head tracking: the start sets the offset and the
    /// realign (0x007D86E3, 0x007D86E9), a seek also skips the test (0x007D86F8), a `RealignCont` action sets the offset at any
    /// time (0x007D8710), and an actor with no look-at or no head tracking does nothing; `Advance` clears the three first.
    /// `UpdateBetweenCategories` (0x007D8610), the neutral reset (0x007D8664 to 0x007D86B1): an actor with a look-at, no pose and a
    /// previous pose, at the cut's start, has its look-at reset and the three flags set, head tracking or not; a pose of its own, no
    /// previous pose or a later time leave it.
    #[test]
    fn update_between_categories_0x007d8610_resets_to_neutral_from_a_previous_pose() {
        /// Fixture: a pose row.
        const POSE: i32 = 3;
        let posed = |pose, previous_pose| CrossingActor {
            has_look_at: true,
            pose,
            previous_pose,
            ..Default::default()
        };
        let mut r = Realign::default();
        let crossed = r.crossing(0.0, false, posed(None, Some(POSE)));
        assert!(crossed.reset_to_neutral && !crossed.realign);
        assert!(r.offset && r.skip_test && r.start);
        for (pose, previous, time) in [
            (Some(POSE), Some(POSE), 0.0),
            (None, None, 0.0),
            (None, Some(POSE), FIXTURE_LATER),
        ] {
            let mut r = Realign::default();
            assert!(!r.crossing(time, false, posed(pose, previous)).reset_to_neutral);
            assert_eq!(r, Realign::default());
        }
        let no_look_at = CrossingActor {
            has_look_at: false,
            ..posed(None, Some(POSE))
        };
        assert!(!Realign::default().crossing(0.0, false, no_look_at).reset_to_neutral);
    }

    /// `Actor::Reset` (0x007D8920): the look-at is reset to neutral only for an actor that has one and is no conversation participant.
    #[test]
    fn actor_reset_0x007d8920_resets_the_look_at_of_a_non_participant() {
        assert!(resets_look_at_at_cut_end(true, false));
        assert!(!resets_look_at_at_cut_end(true, true));
        assert!(!resets_look_at_at_cut_end(false, false));
    }

    #[test]
    fn update_between_categories_0x007d8610_head_tracking_flags() {
        let actor = |has_look_at, has_headtracking, realign_cont_at| CrossingActor {
            has_look_at,
            has_headtracking,
            realign_cont_at,
            ..Default::default()
        };
        let mut r = Realign::default();
        assert!(!r.crossing(0.0, false, actor(false, true, true)).realign, "no look-at");
        assert!(
            !r.crossing(0.0, false, actor(true, false, true)).realign,
            "no head tracking"
        );
        assert_eq!(r, Realign::default());
        assert!(r.crossing(0.0, false, actor(true, true, false)).realign);
        assert!(r.offset && r.start && !r.skip_test);
        r.advance();
        assert!(!r.offset && !r.start);
        assert!(r.crossing(0.0, true, actor(true, true, false)).realign);
        assert!(r.skip_test);
        r.advance();
        assert!(r.crossing(FIXTURE_LATER, false, actor(true, true, false)).realign);
        assert!(!r.offset && !r.start, "past the start nothing is set");
        assert!(r.crossing(FIXTURE_LATER, false, actor(true, true, true)).realign);
        assert!(r.offset && !r.start, "RealignCont sets the offset alone");
        r.advance();
        r.update();
        assert!(
            r.offset && r.skip_test && r.start,
            "ActionHeadtracking::Update (0x007D0D84, 0x007D0D8E, 0x007D0D98)"
        );
    }

    /// `HasHeadtrackingAction` (0x007D09C0): any action of kind 28 (0x007D0A10), first, last or among others, is a head tracking.
    #[test]
    fn has_headtracking_action_finds_one_anywhere_in_the_list() {
        let ht = ActionKind::Headtracking as u8;
        assert_eq!(ht, 28);
        assert!(has_headtracking_action(&[ht]));
        assert!(has_headtracking_action(&[ht, 4, 7]), "first");
        assert!(has_headtracking_action(&[4, 7, ht]), "last");
        assert!(has_headtracking_action(&[4, ht, 7, ht]), "among others, twice");
    }

    /// `HasHeadtrackingAction` (0x007D09C0): no action of kind 28 is no head tracking, kinds next to 28 included.
    #[test]
    fn has_headtracking_action_is_false_without_kind_28() {
        assert!(!has_headtracking_action(&[4]));
        assert!(!has_headtracking_action(&[27, 29, 0, 255]));
    }

    /// `HasHeadtrackingAction` (0x007D09C0): an actor with no actions has none (the loop never runs, 0x007D09DE).
    #[test]
    fn has_headtracking_action_is_false_with_no_actions() {
        assert!(!has_headtracking_action(&[]));
    }

    /// `HasRealignContAt` (0x007D0A50) adds 1e-4 in double: a start a float's ulp past `time + 1e-4` is outside, where a float sum
    /// rounds onto it.
    #[test]
    fn has_realign_cont_at_0x007d0a50_sums_in_double() {
        /// Fixture: a time the action is tested at.
        const TIME: f32 = 1.0;
        /// Fixture: a start whose float is 1.0001's nearest, a hair above the double 1.0001.
        const START: f32 = 1.0001;
        /// Fixture: a stop well past the time.
        const STOP: f32 = 2.0;
        assert!(TIME + SEEK_NEAR as f32 >= START, "a float sum would hold it");
        assert!(!has_realign_cont_at(&[(true, START, STOP)], TIME));
    }

    /// `HasRealignContAt` (0x007D0A50): a head tracking with RealignCont clear (+0x31, 0x007D0ACF) never holds the time.
    #[test]
    fn has_realign_cont_at_needs_realign_cont() {
        assert!(!has_realign_cont_at(&[(false, 1.0, 2.0)], 1.5));
        assert!(has_realign_cont_at(&[(true, 1.0, 2.0)], 1.5));
    }

    /// `HasRealignContAt` (0x007D0A50): a time strictly inside [start, stop] is held.
    #[test]
    fn has_realign_cont_at_holds_inside_the_interval() {
        assert!(has_realign_cont_at(&[(true, 1.0, 2.0)], 1.0));
        assert!(has_realign_cont_at(&[(true, 1.0, 2.0)], 1.25));
        assert!(has_realign_cont_at(&[(true, 1.0, 2.0)], 2.0));
        assert!(!has_realign_cont_at(&[(true, 1.0, 2.0)], 0.5));
        assert!(!has_realign_cont_at(&[(true, 1.0, 2.0)], 2.5));
    }

    /// `HasRealignContAt` (0x007D0A50): the start holds up to time + 1e-4 (0x007D0AEC): at time 0 a start of the float just under
    /// 1e-4 holds, the float just over it does not.
    #[test]
    fn has_realign_cont_at_start_edge_has_1e4_slack() {
        let under = 1e-4_f32;
        let over = f32::from_bits(under.to_bits() + 1);
        assert!(f64::from(under) < SEEK_NEAR && f64::from(over) > SEEK_NEAR);
        assert!(has_realign_cont_at(&[(true, under, 1.0)], 0.0));
        assert!(!has_realign_cont_at(&[(true, over, 1.0)], 0.0));
    }

    /// `HasRealignContAt` (0x007D0A50): the stop holds while time - 1e-4 <= stop (0x007D0AFC): a stop of 0 holds at the float just
    /// under 1e-4, not at the float just over it.
    #[test]
    fn has_realign_cont_at_stop_edge_has_1e4_slack() {
        let under = 1e-4_f32;
        let over = f32::from_bits(under.to_bits() + 1);
        assert!(has_realign_cont_at(&[(true, -1.0, 0.0)], under));
        assert!(!has_realign_cont_at(&[(true, -1.0, 0.0)], over));
    }

    /// `HasRealignContAt` (0x007D0A50): one holding action among others is enough; none, or none holding, is false.
    #[test]
    fn has_realign_cont_at_any_one_is_enough() {
        let miss = (true, 5.0, 6.0);
        let off = (false, 0.0, 10.0);
        let hit = (true, 1.0, 2.0);
        assert!(has_realign_cont_at(&[miss, off, hit], 1.5));
        assert!(has_realign_cont_at(&[hit, miss], 1.5));
        assert!(!has_realign_cont_at(&[miss, off], 1.5));
        assert!(!has_realign_cont_at(&[], 1.5));
    }

    /// `CutscenePlayer::Update` (0x007E3D30), state 3: a seek target at or below the seconds is no seek (0x007E4306 taken), and
    /// the target is cleared all the same (0x007E437E), so a later update does not go back to it.
    #[test]
    fn update_0x007e3d30_a_target_behind_the_seconds_is_cleared_with_no_seek() {
        let mut clock = Clock::new(10.0, 10.0);
        clock.update(0.0);
        clock.update(0.0);
        clock.update(1.0);
        // The marker at 1.5 is ahead when asked for, and behind once the frame's seconds are added.
        assert!(clock.seek_to_next_skip_marker(&[1.5]));
        let step = clock.update(1.0);
        assert!(!step.reset && step.play_all);
        assert!((clock.acc - 2.0).abs() < 1e-6, "the seconds are not the target");
        // Cleared: the next update does not go back to it.
        let later = clock.update(0.1);
        assert!(!later.reset && later.play_all);
        assert!((clock.acc - 2.1).abs() < 1e-6);
    }
}

/// Contracts of the cutscene player, through core's public API (the exe's address in each name).
#[cfg(test)]
mod cutscene_tests {
    use crate::conversation::cutscene::cut_player::actor_dependencies;
    use crate::conversation::cutscene::cut_player::bind_order;
    use crate::conversation::cutscene::cut_player::step_order;

    /// CutscenePlayer::Update 0x007E3D30: state 0 moves the `HENCHMAN ` actors to the end, in the order of their number
    /// (`MoveHenchmanActorsToEnd`, 0x007E3DD8), then the crust actors (`MoveCrustActorsToEnd`, 0x007E3DDF); state 1 binds in that
    /// order and then sorts the list (`SortActors`, 0x007E3F45): each actor after the actors it waits on (the one its camera aims at,
    /// its LinkToActor targets), the master first. Every step advances them in the sorted order, so the later actor's camera,
    /// subtitle and fog stand, and a linked actor follows its target's place of the same step.
    #[test]
    fn cutscene_player_update_orders_the_actors_before_any_step() {
        let tags: Vec<String> = ["a", "HENCHMAN 2", "HENCHMAN 1", "c", "m"]
            .iter()
            .map(|t| t.to_string())
            .collect();
        let bind = bind_order(&tags, &[false, false, false, true, false]);
        assert_eq!(
            bind,
            [0, 4, 2, 1, 3],
            "henchmen by number to the end, then the crust actor"
        );
        // Actor 0 is linked to actor 3 (id 13); actor 1's camera aims at actor 2 (id 12); actor 4 is the master.
        let ids = [10, 11, 12, 13, 14];
        let deps = actor_dependencies(
            &ids,
            &[None, Some(12), None, None, None],
            &[vec![13], vec![], vec![], vec![], vec![99]],
        );
        assert_eq!(
            deps,
            [vec![3], vec![2], vec![], vec![], vec![]],
            "an id no actor has adds nothing"
        );
        let step = step_order(&bind, &deps, &[false, false, false, false, true]);
        let at = |a: usize| step.iter().position(|&s| s == a).unwrap();
        assert_eq!(step[0], 4, "the master first");
        assert!(at(3) < at(0), "a linked actor after its target");
        assert!(at(2) < at(1), "a camera after the actor it aims at");
        assert_eq!(step.len(), 5);
    }
}
