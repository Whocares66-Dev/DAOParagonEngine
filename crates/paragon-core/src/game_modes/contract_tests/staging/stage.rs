//! The stage a line's cut stands on (`CutscenePlayer::SetStageByTag` 0x007D2AA0, the area's entries searched by
//! `CCArea::FindNearestNamedEntry` 0x0067CDD0), which the dialogue mode's staging asks for a line's cut.

use super::*;
use crate::game_modes::staging::{StageEntry, set_stage_by_tag};
use crate::math::Quat;

// SetStageByTag (0x007D2AA0) passes the bearing through ToAngle and FromAxisAngle.
// The game's degree conversion leaves the two components slightly unequal.
const WEST: [f32; 4] = [0.0, 0.0, f32::from_bits(0x3f35_04f4), f32::from_bits(0x3f35_04f2)];
const EAST: [f32; 4] = [0.0, 0.0, -f32::from_bits(0x3f35_04f4), f32::from_bits(0x3f35_04f2)];

/// An area's stage entry.
fn entry(tag: &str, at: Vec3, facing: Vec3) -> StageEntry<'_> {
    StageEntry { tag, at, facing }
}

/// The stage resource the cut's own file names (CutsceneStageResRef, 5017).
const CUT_STAGE: &str = "st.stg";

/// An entry of the name every case's stage asks for.
fn st(at: Vec3, facing: Vec3) -> StageEntry<'static> {
    entry("st", at, facing)
}

/// When a line's cut is staged at the speaker, the dialogue mode's staging shall immediately stand it at the speaker,
/// turned about z to the leader's bearing made unit, (1, 0, 0) on its spot. [SetStageByTag 0x007D2AA0: 0x007D2B49,
/// 0x007D2B60; Vector3::Normalized 0x00451A30; ToAngle 0x004EE570; FromAxisAngle 0x004CBC40]
#[test]
fn a_stage_at_the_speaker_stands_there_facing_the_leader() {
    struct Facing {
        case: &'static str,
        leader: Vec3,
        turn: [f32; 4],
    }
    let speaker = Vec3::new(1.0, 1.0, 0.0);
    let named = [st(Vec3::new(9.0, 9.0, 9.0), Vec3::Y)];
    #[rustfmt::skip]
    let cases = [
        Facing { case: "the leader along +y: no turn", leader: Vec3::new(1.0, 4.0, 0.0), turn: NO_TURN },
        Facing { case: "the leader 2 m along -x: a quarter turn", leader: Vec3::new(-1.0, 1.0, 0.0), turn: WEST },
        Facing { case: "the leader on the speaker: along +x", leader: speaker, turn: EAST },
        Facing { case: "the leader a hair along +y: along +x", leader: Vec3::new(1.0, 1.0005, 0.0), turn: EAST },
    ];
    for case in cases {
        let (at, turn) = set_stage_by_tag(CUT_STAGE, "st", true, &named, case.leader, Some(speaker)).expect(case.case);
        assert_eq!(at, speaker, "{}: at the speaker, not the entry of the name", case.case);
        assert_eq!(turn.to_array(), case.turn, "{}", case.case);
    }
}

/// When a line's cut is staged by name, the dialogue mode's staging shall immediately stand it at the entry of that
/// exact name nearest the leader in xy, turned by that entry's bearing. [SetStageByTag 0x007D2AA0: 0x007D2B9B,
/// 0x007D2BB2, 0x007D2BDB; FindNearestNamedEntry 0x0067CDD0: 0x0067CEB6, 0x0067CEBC, 0x0067CEC9, 0x0067CEE1,
/// 0x0067CF60]
#[test]
fn a_named_stage_is_the_entry_of_its_name_nearest_the_leader_on_the_flat() {
    struct Named {
        case: &'static str,
        entries: Vec<StageEntry<'static>>,
        place: Vec3,
        turn: [f32; 4],
    }
    let v = Vec3::new;
    let west = v(-1.0, 0.0, 0.0);
    let pitched = Quat::from_axis_angle(Vec3::X, 0.5).y_axis();
    let hair = 2f64.powf(-11.5) as f32;
    let y = Vec3::Y;
    #[rustfmt::skip]
    let cases = [
        Named { case: "the nearest in xy, the height left out", entries: vec![entry("other", v(0.1, 0.0, 0.0), y), entry("ST", v(0.2, 0.0, 0.0), y), st(v(3.0, 0.0, 0.0), y), st(v(1.0, 0.0, 100.0), y), st(v(2.0, 0.0, 0.0), y)], place: v(1.0, 0.0, 100.0), turn: NO_TURN },
        Named { case: "on the flat, 50 m up counts for nothing", entries: vec![st(v(10.0, 0.0, 0.0), y), st(v(3.0, 4.0, 50.0), y), st(v(0.0, 6.0, 0.0), y)], place: v(3.0, 4.0, 50.0), turn: NO_TURN },
        Named { case: "equals: the first", entries: vec![st(v(0.0, 2.0, 0.0), y), st(v(2.0, 0.0, 0.0), y)], place: v(0.0, 2.0, 0.0), turn: NO_TURN },
        Named { case: "roots that round alike: the first", entries: vec![st(v(1.0, hair, 0.0), y), st(Vec3::X, y)], place: v(1.0, hair, 0.0), turn: NO_TURN },
        Named { case: "roots that round alike, the other first", entries: vec![st(Vec3::X, y), st(v(1.0, hair, 0.0), y)], place: Vec3::X, turn: NO_TURN },
        Named { case: "as far as the search's start, then a near one", entries: vec![st(v(f32::MAX, 0.0, 0.0), y), st(Vec3::X, y)], place: Vec3::X, turn: NO_TURN },
        Named { case: "the chosen entry's own place and facing", entries: vec![entry("other", v(0.5, 0.0, 0.0), y), st(v(5.0, 0.0, 0.0), y), entry("other", v(1.0, 0.0, 0.0), y), st(v(0.0, 3.0, 7.0), west)], place: v(0.0, 3.0, 7.0), turn: WEST },
        Named { case: "a pitched facing: its bearing alone", entries: vec![st(v(4.0, 5.0, 6.0), pitched)], place: v(4.0, 5.0, 6.0), turn: NO_TURN },
        Named { case: "facing west: a quarter turn", entries: vec![st(v(4.0, 5.0, 6.0), west)], place: v(4.0, 5.0, 6.0), turn: WEST },
        Named { case: "a bearing that is no quarter", entries: vec![st(Vec3::ZERO, v(-0.3, 0.7, 0.2))], place: Vec3::ZERO, turn: [0.0, 0.0, 0.201_065_88, 0.979_577_7] },
        Named { case: "one entry: success", entries: vec![st(Vec3::X, y)], place: Vec3::X, turn: NO_TURN },
    ];
    for case in cases {
        let (at, turn) = set_stage_by_tag(CUT_STAGE, "st", false, &case.entries, Vec3::ZERO, None).expect(case.case);
        assert_eq!(at, case.place, "{}", case.case);
        assert_eq!(turn.to_array(), case.turn, "{}", case.case);
    }
}

/// Where a stage is asked to stand.
#[derive(Clone, Copy, PartialEq)]
enum Stand {
    AtTheSpeaker,
    AtAnEntry,
}

/// If the cut's own file names no stage, the stage's name is empty, the speaker missing for a stage at the speaker, or
/// no entry of the name nearer than the search's start, then the dialogue mode's staging shall immediately set no
/// stage. [SetStageByTag 0x007D2AA0: 0x007D2ADF, 0x007D2AED, 0x007D2B43, 0x007D2B90, 0x007D2C7D; FindNearestNamedEntry
/// 0x0067CDD0 at 0x0067CDDC]
#[test]
fn a_stage_with_no_cut_stage_name_speaker_or_entry_is_not_set() {
    struct Unset {
        case: &'static str,
        cut_stage: &'static str,
        stage: &'static str,
        stand: Stand,
        entries: Vec<StageEntry<'static>>,
        speaker: Option<Vec3>,
    }
    use Stand::{AtAnEntry, AtTheSpeaker};
    let untagged = || vec![entry("", Vec3::X, Vec3::Y)];
    #[rustfmt::skip]
    let cases = [
        Unset { cut_stage: "", case: "a cut with no stage of its own, at the speaker", stage: "st", stand: AtTheSpeaker, entries: vec![st(Vec3::X, Vec3::Y)], speaker: Some(Vec3::X) },
        Unset { cut_stage: "", case: "a cut with no stage of its own, an entry of the name", stage: "st", stand: AtAnEntry, entries: vec![st(Vec3::X, Vec3::Y)], speaker: Some(Vec3::X) },
        Unset { cut_stage: CUT_STAGE, case: "no name, at the speaker", stage: "", stand: AtTheSpeaker, entries: untagged(), speaker: Some(Vec3::X) },
        Unset { cut_stage: CUT_STAGE, case: "no name, an untagged entry", stage: "", stand: AtAnEntry, entries: untagged(), speaker: Some(Vec3::X) },
        Unset { cut_stage: CUT_STAGE, case: "no speaker, an entry of the name", stage: "st", stand: AtTheSpeaker, entries: vec![st(Vec3::X, Vec3::Y)], speaker: None },
        Unset { cut_stage: CUT_STAGE, case: "no entry of the name", stage: "st", stand: AtAnEntry, entries: vec![entry("other", Vec3::X, Vec3::Y)], speaker: Some(Vec3::X) },
        Unset { cut_stage: CUT_STAGE, case: "no entries", stage: "st", stand: AtAnEntry, entries: vec![], speaker: None },
        Unset { cut_stage: CUT_STAGE, case: "only one as far as the search's start", stage: "st", stand: AtAnEntry, entries: vec![st(Vec3::new(f32::MAX, 0.0, 0.0), Vec3::Y)], speaker: None },
    ];
    for case in cases {
        let at_speaker = case.stand == AtTheSpeaker;
        let got = set_stage_by_tag(
            case.cut_stage,
            case.stage,
            at_speaker,
            &case.entries,
            Vec3::ZERO,
            case.speaker,
        );
        assert_eq!(got, None, "{}", case.case);
    }
}
