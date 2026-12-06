//! The command chain's requirements: the creature's animations under a command. A PlayAnimation's play (sub-action 37,
//! `CSSubActionHandler::PlayAnimation` 0x007A4390, added by `Commands::PlayAnimationStart` 0x00744870) and the interact
//! command (`InteractWithObject` 0x0065C110, `Commands::InteractStart` 0x00743690, the sync animation of sub-action 53
//! `CSSubActionHandler::InteractWithObject` 0x007A6EA0 and `Commands::InteractEnd` 0x007472E0).

use super::*;
use crate::ai::movement::set_controller_interaction_count;
use crate::animation::trees::{APPLY, APPLY_FIRST, REMOVE};
use crate::game::carry_out::tests::Bare;
use crate::game::combat::attack::turn_toward::turn_to_object_way;
use crate::game::combat::attack::{FAILED, TARGET_DESTROYED};
use crate::game::commands::animation::{
    BLOCK_BLEND_FOLLOW_ON, Blend, PlayRows, PlayingAnimation, block_ints, command_ints,
};
use crate::game::commands::interact::{
    ENTER, EXIT, FLAG_INITIATOR, FLAG_PLAY_EXIT, FLAG_SKIP, POSE, PhaseClip, Turn, begin, clip_of, clips_of, column,
    interact_with_object_clips, partner_rows,
};
use crate::game::commands::queue::{PLAY_INTERRUPTIBLE_FLAG, queue_command_back};
use crate::game::commands::{INTERACT, INVALID_DATA, LOOPING, Subaction};
use crate::game::data_arrays::Lists;
use crate::scripting::commands::names::INTERACT_WITH_OBJECT;
use crate::test_support::TableRows;
use crate::world::creature::tests_support::tree_orders;
use crate::world::properties::TreeOrder;

/// The ticks the plays' timelines are stepped by: short enough to tell a lead of 100 ms from none.
const TICK_MS: f32 = 10.0;
/// A tick in seconds.
const TICK: f32 = TICK_MS / 1000.0;
/// The most ticks a timeline waits for its command's end.
const MOST_TICKS: usize = 1000;

/// A one-shot row with no TransitionTo: its clip 1.0 s, its step length 1.5 s.
const WAVE: i32 = 640;
/// A one-shot row whose TransitionTo is [`PRAY`]: clip 0.6 s, step 0.8 s.
const KNEEL: i32 = 650;
/// A looping row (Type bit 0) whose TransitionTo, its exit, is [`RISE`]: clip 0.5 s, step 0.7 s.
const PRAY: i32 = 652;
/// A one-shot row with no TransitionTo: clip 0.3 s, step 0.4 s.
const RISE: i32 = 654;
/// A looping row with no TransitionTo: clip 0.4 s, step 0.45 s.
const SPIN: i32 = 660;
/// A row the table calls a one-shot whose clip loops on the creature's model: clip 0.25 s, step 0.35 s.
const BOW: i32 = 662;
/// A row whose AnimName is spaces and tabs alone.
const BLANK: i32 = 670;
/// A row whose AnimName is padded with a space and a tab: clip and step 0.2 s.
const PADDED: i32 = 672;
/// A named one-shot row the creature has no clip for.
const NO_CLIP: i32 = 680;
/// A named looping row the creature has no clip for.
const NO_CLIP_LOOP: i32 = 682;
/// A row the animation table does not name.
const UNNAMED: i32 = 999;
/// The animation table's Type bit of a looping row.
const TYPE_LOOPS: i32 = 1;

/// Each row's clip seconds (`AnimationLength`) and step seconds (`AnimationStepLength`), unlike so a test tells which
/// was asked.
const CLIPS: [(i32, f32, f32); 7] = [
    (WAVE, 1.0, 1.5),
    (KNEEL, 0.6, 0.8),
    (PRAY, 0.5, 0.7),
    (RISE, 0.3, 0.4),
    (SPIN, 0.4, 0.45),
    (BOW, 0.25, 0.35),
    (PADDED, 0.2, 0.2),
];

/// The game's data of the plays: the animation table, with a creature model on which [`BOW`]'s clip loops
/// (`AnimBase::IsAnimationLooping` 0x00A5E940 asks the model's tree before the table's Type bit).
struct Model {
    rows: TableRows,
}

impl Data for Model {
    fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
        self.rows.m2da_int(table, column, row, file)
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<f32> {
        self.rows.m2da_float(table, column, row, file)
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, file: &str) -> Option<String> {
        self.rows.m2da_string(table, column, row, file)
    }
    fn clip_loops(&self, _trees: &crate::animation::trees::TreeSet, row: i32) -> crate::animation::ClipNodeLoops {
        (row == BOW).then_some(Some(true))
    }
}

/// The animation table of the plays.
fn play_rows() -> TableRows {
    let mut rows = TableRows::default()
        .int(crate::tables::anim_base::ID, "TransitionTo", KNEEL, PRAY)
        .int(crate::tables::anim_base::ID, "TransitionTo", PRAY, RISE)
        .int(crate::tables::anim_base::ID, "Type", PRAY, TYPE_LOOPS)
        .int(crate::tables::anim_base::ID, "Type", SPIN, TYPE_LOOPS)
        .int(crate::tables::anim_base::ID, "Type", NO_CLIP_LOOP, TYPE_LOOPS)
        .text(crate::tables::anim_base::ID, "AnimName", BLANK, " \t ")
        .text(crate::tables::anim_base::ID, "AnimName", PADDED, " padded\t");
    for (row, name) in [
        (WAVE, "wave"),
        (KNEEL, "kneel"),
        (PRAY, "pray"),
        (RISE, "rise"),
        (SPIN, "spin"),
        (BOW, "bow"),
        (NO_CLIP, "shrug"),
        (NO_CLIP_LOOP, "sway"),
    ] {
        rows = rows.text(crate::tables::anim_base::ID, "AnimName", row, name);
    }
    rows
}

/// A stage whose one creature has the plays' clips, with the plays' data.
fn player() -> (Stage, u32) {
    let model: &'static Model = Box::leak(Box::new(Model { rows: play_rows() }));
    let mut s = Stage::new();
    s.data = Some(model);
    let c = s.creature(Vec3::ZERO);
    let body = s.bodies.get_mut(&c).unwrap();
    for (row, clip, step) in CLIPS {
        body.clips.insert(row, clip);
        body.step_lengths.insert(row, step);
    }
    (s, c)
}

/// `AddCommand(c, CommandPlayAnimation(row, loops, play next, blend in))`, as a script gives it.
fn script_play(s: &mut Stage, c: u32, row: i32, loops: i32, next: bool, blend_in: bool) {
    let play = s
        .cmd(
            c,
            COMMAND_PLAY_ANIMATION,
            &[I(row), I(loops), I(next.into()), I(blend_in.into())],
        )
        .remove(0);
    s.give(c, &play);
}

/// A PlayAnimation of the ints `[row, loops, play next, blend in, explicit next, lead]` (and on), as the engine queues
/// it (`CCObject::QueueNewCommand` 0x0073D000): the ints no script constructor gives.
fn engine_play(s: &mut Stage, c: u32, ints: &[i32]) {
    let command = CommandData {
        kind: PLAY_ANIMATION,
        ints: ints.to_vec(),
        ..CommandData::default()
    };
    assert!(queue_command_back(&mut s.w, c, command, 0));
}

/// A row the creature was asked to play: its blend, whether looping, and the seconds since its command began.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Play {
    row: i32,
    blend: Blend,
    looping: bool,
    at: f32,
}

/// What the creature showed under its command: each play, then the command's result and the seconds it ended at.
#[derive(Debug)]
struct Shown {
    plays: Vec<Play>,
    result: i32,
    ended: f32,
}

/// Ticks of the world's update until the creature's command has ended, from the step that starts it.
fn shown(s: &mut Stage, c: u32) -> Shown {
    let mut began = None;
    let mut seen = s.bodies[&c].played.len();
    let mut plays = Vec::new();
    for _ in 0..MOST_TICKS {
        s.frame(TICK_MS);
        let start = *began.get_or_insert(s.now);
        let played = &s.bodies[&c].played;
        for &(row, blend, looping) in &played[seen..] {
            plays.push(Play {
                row,
                blend,
                looping,
                at: s.now - start,
            });
        }
        seen = played.len();
        if s.current(c) == 0 {
            let ended = s.completes(c);
            assert_eq!(ended.len(), 1, "{ended:?}");
            assert_eq!(ended[0].0, PLAY_ANIMATION);
            return Shown {
                plays,
                result: ended[0].1,
                ended: s.now - start,
            };
        }
    }
    panic!("the play never ended");
}

/// Whether `at` is `want` to the tick the step that sees it out takes, and the next step's head for an end.
fn about(at: f32, want: f32) -> bool {
    const EDGE: f32 = 1e-4;
    at >= want - EDGE && at <= want + 2.0 * TICK + EDGE
}

/// The plays' rows, blends and looping, without their times.
fn rows(shown: &Shown) -> Vec<(i32, Blend, bool)> {
    shown.plays.iter().map(|p| (p.row, p.blend, p.looping)).collect()
}

/// If a PlayAnimation's row is 0 or has no AnimName but spaces and tabs, then the PlayAnimation sub-action shall
/// immediately fail its command with -3, playing nothing. [`GdaTables::HasAnimName` 0x005CAAF0, `GetAnimNameOrEmpty`
/// 0x005CB810, the head of 0x007A4390 at 0x007A43C8, 0x007A43D9]
#[test]
fn a_play_of_a_row_with_no_name_fails_with_invalid_data_and_plays_nothing() {
    // (case, row)
    const CASES: [(&str, i32); 3] = [
        ("animation 0", 0),
        ("a row the table does not name", UNNAMED),
        ("a name of only spaces and tabs", BLANK),
    ];
    for (case, row) in CASES {
        let (mut s, c) = player();
        script_play(&mut s, c, row, 1, false, true);
        let shown = shown(&mut s, c);
        assert_eq!(shown.result, INVALID_DATA, "{case}");
        assert!(about(shown.ended, 0.0), "{case}: {shown:?}");
        assert!(shown.plays.is_empty(), "{case}");
    }
}

/// When a script's PlayAnimation of a one-shot row starts, the PlayAnimation sub-action shall play the row at 2.5 for
/// its step length and end its command with 1 at the next step. [0x007A4390: `AnimationStepLength` 0x006957A0 at
/// 0x007A4457, the one-shot's end at 0x007A47B8; `PlayAnimationEnd` 0x00746E80 stops no clip]
#[test]
fn a_one_shot_plays_once_for_its_step_length_and_ends_with_success() {
    // (case, row, loops, its step seconds)
    const CASES: [(&str, i32, i32, f32); 3] = [
        ("a one-shot", WAVE, 0, 1.5),
        ("a one-shot's loops count for nothing", WAVE, 5, 1.5),
        ("a padded name is the row's", PADDED, 1, 0.2),
    ];
    for (case, row, loops, seconds) in CASES {
        let (mut s, c) = player();
        script_play(&mut s, c, row, loops, false, true);
        let shown = shown(&mut s, c);
        assert_eq!(rows(&shown), [(row, Blend::DEFAULT, false)], "{case}");
        assert_eq!(shown.result, SUCCESSFUL, "{case}");
        assert!(about(shown.ended, seconds), "{case}: {shown:?}");
        assert_eq!(s.bodies[&c].ran_out.len(), 1, "{case}: let run out, not stopped");
    }
}

/// When a PlayAnimation with play next (its flag, or an explicit next) starts, the PlayAnimation sub-action shall time
/// its first clip by the clip's own length, not its step length. [0x007A4390: `AnimationLength` 0x00694E50 at
/// 0x007A446B for flag 4 or int 4, 0x007A444E]
#[test]
fn a_play_with_play_next_times_its_first_clip_by_its_own_length() {
    // (case, the ints, the next row, when it is played)
    let cases: [(&str, Vec<i32>, i32, f32); 2] = [
        ("play next", vec![KNEEL, 1, 1, 1], PRAY, 0.6),
        (
            "an explicit next that is its TransitionTo",
            vec![KNEEL, 1, 0, 1, PRAY, 0],
            PRAY,
            0.6,
        ),
    ];
    for (case, ints, next, at) in cases {
        let (mut s, c) = player();
        engine_play(&mut s, c, &ints);
        let shown = shown(&mut s, c);
        let next_at = shown.plays.iter().find(|p| p.row == next).map(|p| p.at);
        assert!(next_at.is_some_and(|t| about(t, at)), "{case}: {shown:?}");
    }
}

/// When a play of a clip that loops on the creature starts without play next, the PlayAnimation sub-action shall play
/// it for its step length times the loops asked, looping as the creature's tree has it, then end with 1. [0x007A4390:
/// `IsAnimationLooping` 0x00695390 at 0x007A44D0, the IMUL at 0x007A44F1, 0x007A470F; `CCObject::Play` 0x0069B3D0 and
/// `AnimBase::IsAnimationLooping` 0x00A5E940: the tree's node before the table's Type]
#[test]
fn a_loop_lasts_its_step_length_times_its_loops_and_ends_with_success() {
    // (case, row, loops, whether it plays looping (the model's tree, else the table's Type), the seconds it lasts)
    const CASES: [(&str, i32, i32, bool, f32); 3] = [
        ("the table's loop, three times", PRAY, 3, true, 2.1),
        ("a table's one-shot whose clip loops on the model", BOW, 2, true, 0.7),
        ("a loop asked 0 times ends at the next step", SPIN, 0, true, 0.0),
    ];
    for (case, row, loops, plays_looping, seconds) in CASES {
        let (mut s, c) = player();
        script_play(&mut s, c, row, loops, false, true);
        let shown = shown(&mut s, c);
        assert_eq!(shown.result, SUCCESSFUL, "{case}");
        assert!(about(shown.ended, seconds), "{case}: {shown:?}");
        if seconds > 0.0 {
            assert_eq!(rows(&shown), [(row, Blend::DEFAULT, plays_looping)], "{case}");
        }
    }
}

/// When a play reaches a loop asked below 0 times, the PlayAnimation sub-action shall immediately end its command with
/// 2 (COMMAND_LOOPING), the loop left playing on the creature. [0x007A4390: `return 2` for int 2 below 0 at 0x007A46FD;
/// `PlayAnimationEnd` 0x00746E80 and `EndShared` 0x00746900 call no animation player]
#[test]
fn a_loop_asked_below_zero_times_ends_as_looping_and_goes_on_playing() {
    // (case, row, play next, the rows played, when it ends)
    const CASES: [(&str, i32, bool, &[i32], f32); 2] = [
        ("a loop at once", SPIN, false, &[SPIN], 0.0),
        ("the loop a one-shot hands on to", KNEEL, true, &[KNEEL, PRAY], 0.6),
    ];
    for (case, row, next, played, ended) in CASES {
        let (mut s, c) = player();
        script_play(&mut s, c, row, -1, next, true);
        let shown = shown(&mut s, c);
        assert_eq!(shown.result, LOOPING, "{case}");
        assert!(about(shown.ended, ended), "{case}: {shown:?}");
        let body = &s.bodies[&c];
        assert_eq!(body.played.iter().map(|p| p.0).collect::<Vec<_>>(), played, "{case}");
        assert_eq!(
            body.played.last().map(|p| p.2),
            Some(true),
            "{case}: the loop is played looping"
        );
        assert!(
            !body.ran_out.iter().any(|r| *r == Some(SPIN) || *r == Some(PRAY)),
            "{case}"
        );
    }
}

/// When a PlayAnimation with play next runs, the PlayAnimation sub-action shall play in this order: its row at 2.5, its
/// TransitionTo at 3.0, after a loop the exit at the code -2.0. [0x007A4390: the one-shot's end 0x007A47A9..0x007A4878,
/// the loop's end 0x007A4711..0x007A4769, the blend -2.0 at 0x007A4748; the Done handler's 3.0, 0x00696C50]
#[test]
fn a_play_with_play_next_plays_its_transitions_in_order() {
    // (case, row, loops, the plays as (row, blend, looping, at), the seconds it ends at)
    type Case = (&'static str, i32, i32, Vec<(i32, Blend, bool, f32)>, f32);
    let cases: [Case; 2] = [
        (
            "an enter, its loop twice and the loop's exit",
            KNEEL,
            2,
            vec![
                (KNEEL, Blend::DEFAULT, false, 0.0),
                (PRAY, Blend::TRANSITION, true, 0.6),
                (RISE, Blend::ExitClip, false, 1.6),
            ],
            2.0,
        ),
        (
            "a loop once and its exit",
            PRAY,
            1,
            vec![(PRAY, Blend::DEFAULT, true, 0.0), (RISE, Blend::ExitClip, false, 0.5)],
            0.9,
        ),
    ];
    for (case, row, loops, plays, ended) in cases {
        let (mut s, c) = player();
        script_play(&mut s, c, row, loops, true, true);
        let shown = shown(&mut s, c);
        let want: Vec<(i32, Blend, bool)> = plays.iter().map(|p| (p.0, p.1, p.2)).collect();
        assert_eq!(rows(&shown), want, "{case}");
        for (play, want) in shown.plays.iter().zip(&plays) {
            assert!(about(play.at, want.3), "{case}: {shown:?}");
        }
        assert_eq!(shown.result, SUCCESSFUL, "{case}");
        assert!(about(shown.ended, ended), "{case}: {shown:?}");
    }
}

/// When a play starts, the PlayAnimation sub-action shall fade its first clip in at 2.5, at once for bBlendIn FALSE,
/// and at 3.0 for a queued block's blend of 1. [0x007A4390: the data's int 7 at 0x007A4558..0x007A45AA, the rate -1.0
/// at 0x007A4566, 3.0 at 0x007A456B; the constructor's int 7 = 2, 0x0066FC20; `QueuePlayAnimation` 0x0073D150]
#[test]
fn a_plays_first_clip_fades_in_by_its_blend() {
    // (case, made by a script with bBlendIn, else the engine's block with its blend, the fade)
    const CASES: [(&str, Option<bool>, i32, Blend); 3] = [
        ("a script's play", Some(true), 0, Blend::DEFAULT),
        ("bBlendIn FALSE", Some(false), 0, Blend::Instant),
        ("a block's blend of 1", None, BLOCK_BLEND_FOLLOW_ON, Blend::TRANSITION),
    ];
    for (case, script, blend, fade) in CASES {
        let (mut s, c) = player();
        match script {
            Some(blend_in) => script_play(&mut s, c, WAVE, 1, false, blend_in),
            None => engine_play(&mut s, c, &block_ints(WAVE, APPLY, blend)),
        }
        s.frame(TICK_MS);
        assert_eq!(s.bodies[&c].played, [(WAVE, fade, false)], "{case}");
    }
}

/// When a play's next clip has a lead (an explicit next not the TransitionTo has 100 ms at least), the PlayAnimation
/// sub-action shall begin it the lead before the clip's end, at 1000 / the lead. [0x007A4390: 0x007A450A..0x007A4535,
/// `RemainingMs` 0x007A1AE0, the rate at 0x007A47CB, the lead cleared at 0x007A46FF, 0x007A47F2]
#[test]
fn a_next_clip_with_a_lead_begins_the_lead_before_the_clips_end() {
    // (case, the ints, the plays as (row, blend, at), the seconds it ends at)
    type Case = (&'static str, Vec<i32>, Vec<(i32, Blend, f32)>, f32);
    let cases: [Case; 4] = [
        (
            "an explicit next is given a lead of 100 ms",
            vec![WAVE, 1, 0, 1, RISE, 0],
            vec![(WAVE, Blend::DEFAULT, 0.0), (RISE, Blend::Rate(10.0), 0.9)],
            1.2,
        ),
        (
            "an explicit next's own lead of 400 ms",
            vec![WAVE, 1, 0, 1, RISE, 400],
            vec![(WAVE, Blend::DEFAULT, 0.0), (RISE, Blend::Rate(2.5), 0.6)],
            0.9,
        ),
        (
            "play next with a lead: the next clip runs whole",
            vec![KNEEL, 1, 1, 1, 0, 400],
            vec![
                (KNEEL, Blend::DEFAULT, 0.0),
                (PRAY, Blend::Rate(2.5), 0.2),
                (RISE, Blend::ExitClip, 0.7),
            ],
            1.1,
        ),
        (
            "an explicit next that is its TransitionTo keeps no lead",
            vec![KNEEL, 1, 0, 1, PRAY, 0],
            vec![
                (KNEEL, Blend::DEFAULT, 0.0),
                (PRAY, Blend::TRANSITION, 0.6),
                (RISE, Blend::ExitClip, 1.1),
            ],
            1.5,
        ),
    ];
    for (case, ints, plays, ended) in cases {
        let (mut s, c) = player();
        engine_play(&mut s, c, &ints);
        let shown = shown(&mut s, c);
        let got: Vec<(i32, Blend)> = shown.plays.iter().map(|p| (p.row, p.blend)).collect();
        let want: Vec<(i32, Blend)> = plays.iter().map(|p| (p.0, p.1)).collect();
        assert_eq!(got, want, "{case}");
        for (play, want) in shown.plays.iter().zip(&plays) {
            assert!(about(play.at, want.2), "{case}: {shown:?}");
        }
        assert_eq!(shown.result, SUCCESSFUL, "{case}");
        assert!(about(shown.ended, ended), "{case}: {shown:?}");
    }
}

/// If the owner's deactivation is pending at a one-shot's end, then the PlayAnimation sub-action shall end its command
/// with 1 and take up no next clip. [0x007A4390: `CMP byte ptr [EBX + 0x421], 0x0` at 0x007A478B, to 0x007A488A]
#[test]
fn a_one_shot_ending_with_its_owners_deactivation_pending_takes_up_no_next_clip() {
    let (mut s, c) = player();
    s.w.activity_mut(c).unwrap().deactivating = true;
    script_play(&mut s, c, KNEEL, 1, true, true);
    let shown = shown(&mut s, c);
    assert_eq!(rows(&shown), [(KNEEL, Blend::DEFAULT, false)]);
    assert_eq!(shown.result, SUCCESSFUL);
    assert!(about(shown.ended, 0.6), "{shown:?}");
}

/// If a one-shot with play next has no TransitionTo and no explicit next, then the PlayAnimation sub-action shall take
/// up animation 0 at the one-shot's end and fail its command with -3 at the next step. [0x007A4390: 0x007A47AD, then
/// the head's test at 0x007A43C8]
#[test]
fn a_one_shot_with_play_next_and_no_next_row_fails_with_invalid_data_after_it() {
    let (mut s, c) = player();
    script_play(&mut s, c, WAVE, 1, true, true);
    let shown = shown(&mut s, c);
    assert_eq!(rows(&shown), [(WAVE, Blend::DEFAULT, false)]);
    assert_eq!(shown.result, INVALID_DATA);
    assert!(about(shown.ended, 1.0), "timed by the clip's length: {shown:?}");
}

/// If the creature has no clip for a play's row, then the PlayAnimation sub-action shall end its command at the next
/// step, with 1, or with 2 for a loop asked below 0 times, the step untimed. [`ModelAnimationTree::GetClipLength`
/// 0x00813E60 answers -1 s; 0x007A4390 at 0x007A46B4]
#[test]
fn a_play_of_a_clip_the_creature_lacks_ends_at_the_next_step() {
    // (case, row, loops, the result, the row played looping, if any)
    const CASES: [(&str, i32, i32, i32, Option<i32>); 2] = [
        ("a one-shot", NO_CLIP, 1, SUCCESSFUL, None),
        (
            "a loop asked below 0 times",
            NO_CLIP_LOOP,
            -1,
            LOOPING,
            Some(NO_CLIP_LOOP),
        ),
    ];
    for (case, row, loops, result, looping) in CASES {
        let (mut s, c) = player();
        script_play(&mut s, c, row, loops, false, true);
        let shown = shown(&mut s, c);
        assert_eq!(shown.result, result, "{case}");
        assert!(about(shown.ended, 0.0), "{case}: {shown:?}");
        let played: Vec<i32> = s.bodies[&c].played.iter().map(|p| p.0).collect();
        assert_eq!(played, looping.into_iter().collect::<Vec<_>>(), "{case}");
    }
}

/// When a play's set-up runs, the PlayAnimation sub-action shall immediately drop the creature's walk (its path), and
/// no later step of the play shall drop it. [0x007A4390: `CCCreature::DropWalk` 0x006A2A20 at 0x007A4636, inside the
/// flag-0 branch]
#[test]
fn a_plays_set_up_drops_the_walk_and_its_later_steps_do_not() {
    let path = vec![Vec3::new(3.0, 0.0, 0.0), Vec3::new(6.0, 0.0, 0.0)];
    let (mut s, c) = player();
    s.bodies.get_mut(&c).unwrap().controller.path = path.clone();
    script_play(&mut s, c, WAVE, 1, false, true);
    s.frame(TICK_MS);
    assert!(s.bodies[&c].controller.path.is_empty(), "the set-up's step drops it");
    s.bodies.get_mut(&c).unwrap().controller.path = path.clone();
    s.frame(TICK_MS);
    assert_eq!(s.current(c), PLAY_ANIMATION, "still playing");
    assert_eq!(s.bodies[&c].controller.path, path, "a later step keeps it");
}

/// When a clear comes during a PlayAnimation, the command queue shall immediately end it with -2 unless the clear is
/// soft and the play was made without flag 7. [`Commands::PlayAnimationStart` 0x00744870: the byte +4 is `GetFlag(7) ==
/// 0`, `SETZ` at 0x0074497B; `ClearCurrentCommand` 0x0073C730]
#[test]
fn a_play_gives_way_to_a_soft_clear_only_with_flag_7() {
    // (case, made with flag 7, the clear hard, whether it ends)
    const CASES: [(&str, bool, bool, bool); 4] = [
        ("a script's play under a soft clear", false, false, false),
        ("a script's play under a hard clear", false, true, true),
        ("the twitch's play under a soft clear", true, false, true),
        ("the twitch's play under a hard clear", true, true, true),
    ];
    for (case, twitch, hard, ends) in CASES {
        let (mut s, c) = player();
        if twitch {
            let mut flags = vec![false; PLAY_INTERRUPTIBLE_FLAG + 1];
            flags[PLAY_INTERRUPTIBLE_FLAG] = true;
            let command = CommandData {
                kind: PLAY_ANIMATION,
                ints: vec![WAVE, 1, 0, 1],
                flags,
                ..CommandData::default()
            };
            assert!(queue_command_back(&mut s.w, c, command, 0));
        } else {
            script_play(&mut s, c, WAVE, 1, false, true);
        }
        s.frame(FRAME_MS);
        assert_eq!(s.current(c), PLAY_ANIMATION, "{case}");
        s.clear(c, hard);
        assert_eq!(s.current(c) == 0, ends, "{case}");
        let want: &[(i32, i32)] = if ends { &[(PLAY_ANIMATION, CLEARED)] } else { &[] };
        assert_eq!(s.completes(c), want, "{case}");
    }
}

/// When a PlayAnimation carrying a tree name starts, the command shall apply the tree before the play for kinds 0 and 1
/// and after its success for kind 2; with another kind or no name, none. [`Commands::PlayAnimationStart` 0x00744870:
/// `JZ` at 0x007449C2, `PUSH 1` at 0x00744A2F, `PUSH 0` at 0x00744A17, `JNZ` at 0x00744A11;
/// `ApplyOrRemoveAnimationTree` 0x007A2110]
#[test]
fn a_plays_tree_is_applied_before_it_or_after_it_by_its_kind() {
    // (case, the tree's name, its kind, loops, the trees after the first step, the trees after the end)
    type Case = (&'static str, &'static str, i32, i32, usize, usize);
    const CASES: [Case; 6] = [
        ("kind 0 before the play", "t", APPLY, 1, 1, 1),
        ("kind 1 before the play", "t", APPLY_FIRST, 1, 1, 1),
        ("kind 2 after the play", "t", REMOVE, 1, 0, 1),
        ("kind 2 never after a play that ends looping", "t", REMOVE, -1, 0, 0),
        ("an empty name", "", APPLY_FIRST, 1, 0, 0),
        ("another kind", "t", REMOVE + 1, 1, 0, 0),
    ];
    for (case, name, kind, loops, first, last) in CASES {
        let (mut s, c) = player();
        let mut ints = command_ints(if loops < 0 { SPIN } else { RISE }, kind);
        ints[1] = loops;
        let command = CommandData {
            kind: PLAY_ANIMATION,
            ints,
            strings: vec![name.into()],
            ..CommandData::default()
        };
        assert!(queue_command_back(&mut s.w, c, command, 0));
        s.frame(TICK_MS);
        let tree = TreeOrder::Apply {
            kind,
            name: name.into(),
        };
        assert_eq!(tree_orders(&s.w, c), vec![tree.clone(); first], "{case}");
        shown(&mut s, c);
        assert_eq!(tree_orders(&s.w, c), vec![tree; last], "{case}");
    }
}

/// When a load gives back a play under way, the PlayAnimation sub-action shall go on with the lead its record holds: a
/// one-shot saved with its lead cleared hands on whole at 3.0. [`CurrentActionQueue::Read` 0x00747100; 0x007A4390 reads
/// int 5 each step]
#[test]
fn a_loaded_play_goes_on_with_its_records_lead() {
    let model = Model { rows: play_rows() };
    let record = Subaction {
        data: Lists {
            ints: vec![KNEEL, 0, 1, 0, 0, 0, 0, 0],
            flags: [true, false, false, false, true].map(i32::from).to_vec(),
            ..Lists::default()
        }
        .into(),
        ..Subaction::default()
    };
    let mut p = PlayingAnimation::read(&record);
    assert_eq!((p.phase(), p.lead()), (Some(0), 0));
    let clip = |row: i32| CLIPS.iter().find(|r| r.0 == row).map_or(0.0, |r| r.1);
    let step = |row: i32| CLIPS.iter().find(|r| r.0 == row).map_or(0.0, |r| r.2);
    let loops = |row: i32| row == PRAY;
    let next = p.step(
        &model,
        &PlayRows {
            length: &clip,
            step_length: &step,
            loops: &loops,
            deactivating: false,
        },
    );
    assert_eq!(
        next,
        crate::game::commands::animation::AnimationStep::Run {
            play: Some(PRAY),
            seconds: clip(PRAY),
            blend: Blend::TRANSITION
        }
    );
}

/// When a clip is played at a blend, the creature's play call shall fade it in over 1 / the rate seconds, at once for
/// -1.0, and over a fifth of the clip's step length for -2.0. [`CCCreature::Play` 0x006AA7E0, the codes at 0x00815100
/// and 0x0069B3D0]
#[test]
fn a_blends_fade_lasts_its_rate_or_its_codes_time() {
    const EDGE: f32 = 1e-6;
    // (case, blend, the clip's step seconds, the fade's seconds)
    const CASES: [(&str, Blend, f32, f32); 4] = [
        ("the default rate 2.5", Blend::DEFAULT, 0.0, 0.4),
        ("a lead's rate 10", Blend::Rate(10.0), 3.0, 0.1),
        ("at once", Blend::Instant, 3.0, 0.0),
        ("the exit clip's fifth", Blend::ExitClip, 1.0, 0.2),
    ];
    for (case, blend, step, fade) in CASES {
        assert!((blend.seconds(step) - fade).abs() < EDGE, "{case}");
    }
}

// The interact command.

/// The placeables' sync row of a bench: sit down, sit (pose 1), slump (pose 2), get up.
const SIT: i32 = 5;
const SIT_DOWN: i32 = 700;
const SITTING: i32 = 701;
const GET_UP: i32 = 702;
const SLUMP: i32 = 703;
/// Another placeables' sync row: lean in.
const LEAN: i32 = 6;
const LEAN_IN: i32 = 704;
/// The creatures' sync row of an embrace: each side's clip.
const EMBRACE: i32 = 7;
const EMBRACE_GIVEN: i32 = 710;
const EMBRACE_TAKEN: i32 = 711;
/// An interaction the tables have no row for.
const UNKNOWN: i32 = 99;
/// The clips' seconds, a clip's step length its own.
const SIT_DOWN_SECONDS: f32 = 1.0;
const SITTING_SECONDS: f32 = 0.5;
const GET_UP_SECONDS: f32 = 0.75;
const SLUMP_SECONDS: f32 = 0.5;
const LEAN_IN_SECONDS: f32 = 0.5;
const EMBRACE_SECONDS: f32 = 1.0;
/// The most frames an interaction is waited for.
const MOST_FRAMES: usize = 400;

/// A stage with the two sync tables, the animation table's rows, a creature that has every clip, and a bench at +x.
fn bench_stage() -> (Stage, u32, u32) {
    let table: &'static TableRows = Box::leak(Box::new(bench_tables()));
    bench_stage_over(table)
}

/// [`bench_stage`] with `data` its tables (the bench's rows, [`bench_tables`], with whatever else a test gives).
fn bench_stage_over(data: &'static (dyn Data + Sync)) -> (Stage, u32, u32) {
    let mut s = Stage::new();
    s.data = Some(data);
    let actor = actor(&mut s);
    let area = s.area;
    let bench = s.w.add(ObjectType::Placeable, "bench", "bench", area, Vec3::X);
    (s, actor, bench)
}

/// The two sync tables and the animation table's rows of the bench's interactions.
fn bench_tables() -> TableRows {
    let mut table = TableRows::default()
        .int(crate::tables::syncplaceableanimations::ID, "Enter", SIT, SIT_DOWN)
        .int(crate::tables::syncplaceableanimations::ID, "Pose1", SIT, SITTING)
        .int(crate::tables::syncplaceableanimations::ID, "Pose2", SIT, SLUMP)
        .int(crate::tables::syncplaceableanimations::ID, "Exit", SIT, GET_UP)
        .int(crate::tables::syncplaceableanimations::ID, "Enter", LEAN, LEAN_IN)
        .int(
            crate::tables::synccreatureanimations::ID,
            "Enter",
            EMBRACE,
            EMBRACE_GIVEN,
        )
        .int(
            crate::tables::synccreatureanimations::ID,
            "EnterSync",
            EMBRACE,
            EMBRACE_TAKEN,
        )
        .int(crate::tables::anim_base::ID, "Type", SITTING, TYPE_LOOPS)
        .int(crate::tables::anim_base::ID, "Type", SLUMP, TYPE_LOOPS);
    for (row, name) in [
        (SIT_DOWN, "sit_down"),
        (SITTING, "sitting"),
        (GET_UP, "get_up"),
        (SLUMP, "slump"),
        (LEAN_IN, "lean_in"),
        (EMBRACE_GIVEN, "embrace_given"),
        (EMBRACE_TAKEN, "embrace_taken"),
    ] {
        table = table.text(crate::tables::anim_base::ID, "AnimName", row, name);
    }
    table
}

/// A creature that has every clip of the interactions.
fn actor(s: &mut Stage) -> u32 {
    let c = s.creature(Vec3::ZERO);
    let body = s.bodies.get_mut(&c).unwrap();
    for (row, seconds) in [
        (SIT_DOWN, SIT_DOWN_SECONDS),
        (SITTING, SITTING_SECONDS),
        (GET_UP, GET_UP_SECONDS),
        (SLUMP, SLUMP_SECONDS),
        (LEAN_IN, LEAN_IN_SECONDS),
        (EMBRACE_GIVEN, EMBRACE_SECONDS),
        (EMBRACE_TAKEN, EMBRACE_SECONDS),
    ] {
        body.clips.insert(row, seconds);
    }
    c
}

/// The seconds a phase of `row` lasts with `loops` asked: a looping pose its clip times the loops (none below 0), else
/// its clip's step length.
fn phase_time(row: i32, loops: i32) -> f32 {
    match row {
        SITTING => SITTING_SECONDS * loops.max(0) as f32,
        SLUMP => SLUMP_SECONDS * loops.max(0) as f32,
        SIT_DOWN => SIT_DOWN_SECONDS,
        GET_UP => GET_UP_SECONDS,
        LEAN_IN => LEAN_IN_SECONDS,
        _ => EMBRACE_SECONDS,
    }
}

/// `InteractWithObject(creature, partner, interaction, pose, loops, play exit, skip the reposition)`, as a script calls
/// it: what it left on the stack.
fn interact(s: &mut Stage, creature: u32, partner: u32, ints: [i32; 5]) -> Vec<Value> {
    let mut args = vec![O(creature), O(partner)];
    args.extend(ints.map(I));
    s.cmd(creature, INTERACT_WITH_OBJECT, &args)
}

/// The same with the reposition skipped: the animation begins where the creature stands.
fn sit(s: &mut Stage, creature: u32, partner: u32, interaction: i32, pose: i32, loops: i32, exit: bool) {
    interact(s, creature, partner, [interaction, pose, loops, exit.into(), 1]);
}

/// Frames until the creature's command has ended: the seconds it was under way, from the step that started it.
fn lasted(s: &mut Stage, c: u32) -> f32 {
    s.frame(FRAME_MS);
    let began = s.now;
    for _ in 0..MOST_FRAMES {
        if s.current(c) == 0 {
            return s.now - began;
        }
        s.frame(FRAME_MS);
    }
    panic!("the interaction never ended");
}

/// The rows a body was asked to play, in order.
fn rows_played(s: &Stage, c: u32) -> Vec<i32> {
    s.bodies[&c].played.iter().map(|(row, ..)| *row).collect()
}

/// The seconds the steps between the phases may add: each phase is begun by the step after the one that found the last
/// over, and the command's end is found by the step after its last answer.
fn slack(phases: usize) -> f32 {
    (phases as f32 + 2.0) * FRAME_MS / 1000.0
}

/// The command at the front of `o`'s queue.
fn queued_front(s: &Stage, o: u32) -> Option<CommandData> {
    s.w.orders(o).unwrap().commands.front().cloned()
}

/// The command under way on `o`.
fn under_way(s: &Stage, o: u32) -> CommandData {
    s.w.orders(o).unwrap().current.clone().expect("a command under way")
}

/// When a creature calls InteractWithObject, the script command shall immediately queue its interact in front: object 0
/// the target, ints id, pose, loops, flag 2 set, flags 4 and 1 nonzero. [INTERACTWITHOBJECT 0x0065C110: the pops
/// 0x0065C126..0x0065C1D0, `SETNZ` at 0x0065C1F5 and 0x0065C1FC, `PUSH 0x1` at 0x0065C219; `QueueInteractCommand`
/// 0x006A3920]
#[test]
fn interact_with_object_queues_the_creatures_interact_in_front() {
    // (case, bPlayExit, bSkipReposition, the flags 4 and 1 set)
    const CASES: [(&str, i32, i32, bool); 3] = [
        ("one sets them", 1, 1, true),
        ("any nonzero sets them", 2, -1, true),
        ("zero clears them", 0, 0, false),
    ];
    for (case, exit, skip, set) in CASES {
        let (mut s, c, bench) = bench_stage();
        let wait = s.wait(c, 5.0);
        s.give(c, &wait);
        let stack = interact(&mut s, c, bench, [3, 1, -1, exit, skip]);
        assert!(stack.is_empty(), "{case}: nothing pushed, {stack:?}");
        let mine = queued_front(&s, c).unwrap();
        assert_eq!(mine.kind, INTERACT, "{case}: in front");
        assert_eq!((mine.objects, mine.ints), (vec![bench], vec![3, 1, -1]), "{case}");
        assert!(mine.flags[FLAG_INITIATOR], "{case}");
        assert_eq!(
            (mine.flags[FLAG_PLAY_EXIT], mine.flags[FLAG_SKIP]),
            (set, set),
            "{case}"
        );
    }
}

/// When InteractWithObject names a creature target, the script command shall immediately queue it the partner's
/// interact in front, object 0 the caller, flag 2 clear; any other target gets none. [INTERACTWITHOBJECT 0x0065C110:
/// `GetCreatureById` at 0x0065C229, `JZ` at 0x0065C230, `PUSH ESI` at 0x0065C259]
#[test]
fn interact_with_object_gives_a_creature_target_the_partners_interact() {
    let (mut s, c, bench) = bench_stage();
    let area = s.area;
    let t = s.w.add(ObjectType::Creature, "t", "t", area, Vec3::ZERO);
    interact(&mut s, c, t, [3, 1, -1, 1, 0]);
    let theirs = queued_front(&s, t).unwrap();
    assert_eq!(theirs.kind, INTERACT);
    assert_eq!((theirs.objects, theirs.ints), (vec![c], vec![3, 1, -1]));
    assert!(!theirs.flags[FLAG_INITIATOR]);
    assert!(theirs.flags[FLAG_PLAY_EXIT] && !theirs.flags[FLAG_SKIP]);
    interact(&mut s, c, bench, [3, 1, -1, 1, 0]);
    assert!(queued_front(&s, bench).is_none(), "a placeable is given nothing");
}

/// If InteractWithObject's first object is no creature, then the script command shall queue nothing, for it or for a
/// creature target. [INTERACTWITHOBJECT 0x0065C110: `GetCreatureById` 0x005D58C0 at 0x0065C1E8, `JZ` at 0x0065C1EF]
#[test]
fn interact_with_object_of_no_creature_queues_nothing() {
    let (mut s, t, chair) = bench_stage();
    // (case, the first object)
    let cases = [
        ("a placeable", chair),
        ("OBJECT_INVALID", OBJECT_INVALID),
        ("an id of no object", 0x7FFF_0000),
    ];
    for (case, o) in cases {
        let args = [O(o), O(t), I(3), I(1), I(-1), I(1), I(0)];
        assert!(s.cmd(t, INTERACT_WITH_OBJECT, &args).is_empty(), "{case}");
        assert!(queued_front(&s, t).is_none(), "{case}");
        assert!(queued_front(&s, chair).is_none(), "{case}");
    }
}

/// When InteractWithObject is called on a creature interacting, the script command shall immediately change its
/// interaction's id, pose, loops and bPlayExit alone, queueing nothing. [`CCCreature::ForScript_InteractWithObject`
/// 0x006A9390: the stores 0x006A939F..0x006A93B7, current type 37 at 0x006A93C2, `JZ` at 0x006A93C5]
#[test]
fn interact_with_object_on_one_interacting_changes_its_asks_alone() {
    let (mut s, c, bench) = bench_stage();
    let area = s.area;
    let chair = s.w.add(ObjectType::Placeable, "chair", "chair", area, Vec3::Y);
    interact(&mut s, c, bench, [SIT, 1, 4, 0, 1]);
    s.frame(FRAME_MS);
    assert_eq!(s.current(c), INTERACT);
    let wait = s.wait(c, 5.0);
    s.give(c, &wait);
    interact(&mut s, c, chair, [9, 2, 4, 1, 0]);
    assert_eq!(s.waiting(c), [WAIT], "no new command, the queue kept");
    let current = under_way(&s, c);
    assert_eq!(current.objects, [bench], "the partner kept");
    assert_eq!(current.ints, [9, 2, 4]);
    assert!(
        current.flags[FLAG_INITIATOR] && current.flags[FLAG_SKIP],
        "flags 2 and 1 kept"
    );
    assert!(current.flags[FLAG_PLAY_EXIT], "bPlayExit taken");
    assert!(s.completes(c).is_empty(), "nothing ended");
}

/// When InteractWithObject queues an interact, the command queue shall immediately clear first by commands.gda's row
/// 37, a hard clear in the shipped table. [`QueueInteractCommand` 0x006A3920: `QueueCommand` with the override -1,
/// 0x0073CD10]
#[test]
fn an_interact_clears_by_its_tables_add_behaviour() {
    let table = TableRows::default()
        .int(crate::tables::commands::ID, "AddBehavior", INTERACT, 2)
        .int(crate::tables::commands::ID, "AddBehaviorSelf", INTERACT, 2);
    let table: &'static TableRows = Box::leak(Box::new(table));
    let (mut s, c, bench) = bench_stage();
    s.data = Some(table);
    let (first, second) = (s.wait(c, 5.0), s.wait(c, 5.0));
    s.give(c, &first);
    s.give(c, &second);
    s.frame(FRAME_MS);
    assert_eq!(s.current(c), WAIT);
    interact(&mut s, c, bench, [3, 1, -1, 1, 0]);
    assert_eq!((s.current(c), s.waiting(c)), (0, vec![INTERACT]));
    assert_eq!(s.completes(c), [(WAIT, CLEARED)]);
}

/// The interactions' start fixture: table 123 row `id` places with the distance and angles given (Percentage 0.5), and
/// the creature's appearance (row 9) has a PerSpace of 0.5.
fn placing(id: i32, distance: f32, atk: f32, targ: f32) -> TableRows {
    TableRows::default()
        .float(crate::tables::syncplaceableanimations::ID, "Percentage", id, 0.5)
        .float(crate::tables::syncplaceableanimations::ID, "Distance", id, distance)
        .float(crate::tables::syncplaceableanimations::ID, "AngleATK", id, atk)
        .float(crate::tables::syncplaceableanimations::ID, "AngleTarg", id, targ)
        .float(crate::TABLE_APPEARANCE, "PerSpace", APPEARANCE, PER_SPACE)
}

/// The creature's appearance row in [`placing`], and its PersonalSpace.
const APPEARANCE: i32 = 9;
const PER_SPACE: f32 = 0.5;
/// The placing row of [`placing`]'s tables.
const PLACED: i32 = 1;

/// What the interact's start walks the creature to and turns it to: a creature at `me`, its partner of `kind` at `at`
/// with the orientation `facing`, the interact for `id`, with its skip flag.
fn start(
    data: &TableRows,
    kind: ObjectType,
    me: Vec3,
    at: Vec3,
    facing: Vec3,
    id: i32,
    skip: bool,
) -> Option<(Vec3, Turn)> {
    let mut w = World::default();
    let area = w.module();
    let creature = w.add(ObjectType::Creature, "c", "c", area, me);
    let partner = w.add(kind, "p", "p", area, at);
    w.model_state_mut(creature).unwrap().appearance = APPEARANCE;
    w.place_mut(partner).unwrap().orientation = facing;
    let mut flags = vec![false; FLAG_PLAY_EXIT + 1];
    flags[FLAG_SKIP] = skip;
    let command = CommandData {
        kind: INTERACT,
        ints: vec![id],
        objects: vec![partner],
        flags,
        ..CommandData::default()
    };
    begin(&w, data as &dyn Data, creature, &command)
        .expect("the partner is there")
        .1
}

/// Whether two vectors agree to a tenth of a millimetre.
fn near(a: Vec3, b: Vec3) -> bool {
    const EDGE: f32 = 1e-4;
    let d = a - b;
    d.x.abs() < EDGE && d.y.abs() < EDGE && d.z.abs() < EDGE
}

/// When an interaction with a placing row starts, InteractStart shall walk the creature to the partner plus Distance
/// times its orientation turned by -AngleTarg, the orientation as stored. [`GdaTables::ComputeSyncPlacement`
/// 0x005CA860, 0x005CA8B8..0x005CA913; `Commands::InteractStart` 0x00743690]
#[test]
fn an_interaction_with_a_placing_row_walks_to_its_spot() {
    // (case, Distance, AngleTarg, the partner's place, its orientation, the spot)
    type Case = (&'static str, f32, f32, Vec3, Vec3, Vec3);
    let cases: [Case; 6] = [
        (
            "Distance along the orientation",
            1.37,
            0.0,
            Vec3::new(10.0, 20.0, 1.0),
            Vec3::Y,
            Vec3::new(10.0, 21.37, 1.0),
        ),
        (
            "AngleTarg 90 turns it clockwise",
            2.0,
            90.0,
            Vec3::ZERO,
            Vec3::Y,
            Vec3::new(2.0, 0.0, 0.0),
        ),
        (
            "AngleTarg -90 turns it counter-clockwise",
            2.0,
            -90.0,
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::Y,
            Vec3::new(-1.0, 1.0, 0.0),
        ),
        (
            "a tilted orientation lifts the spot",
            2.0,
            90.0,
            Vec3::new(0.0, 0.0, 5.0),
            Vec3::new(0.0, 0.6, 0.8),
            Vec3::new(1.2, 0.0, 6.6),
        ),
        (
            "one tilted down lowers it",
            2.0,
            0.0,
            Vec3::new(0.0, 0.0, 5.0),
            Vec3::new(0.0, 0.6, -0.8),
            Vec3::new(0.0, 1.2, 3.4),
        ),
        (
            "an orientation of length 2 doubles it",
            1.5,
            0.0,
            Vec3::new(3.0, 4.0, 0.0),
            Vec3::new(0.0, 2.0, 0.0),
            Vec3::new(3.0, 7.0, 0.0),
        ),
    ];
    let far = Vec3::new(30.0, -40.0, 0.0);
    for (case, distance, targ, at, facing, spot) in cases {
        let data = placing(PLACED, distance, 0.0, targ);
        let walk = start(&data, ObjectType::Placeable, far, at, facing, PLACED, false);
        assert!(walk.is_some_and(|(goal, _)| near(goal, spot)), "{case}: {walk:?}");
    }
    // An orientation of no length: the spot on the partner, no way to turn to.
    let data = placing(PLACED, 1.5, 30.0, 45.0);
    let at = Vec3::new(3.0, 4.0, 1.0);
    let walk = start(&data, ObjectType::Placeable, far, at, Vec3::ZERO, PLACED, false);
    assert_eq!(
        walk,
        Some((at, Turn::Facing(Vec3::ZERO))),
        "an orientation of no length"
    );
}

/// When the walk to a placeable's spot ends, InteractStart shall turn the creature to the partner's orientation turned
/// by 180 - AngleATK about +Z, its x and y alone, its length kept. [`GdaTables::ComputeSyncPlacement` 0x005CA860: the
/// double at 0x00AF7ED8, `FSUBR` at 0x005CA925; `TurnToward` 0x007A51F0 as sub-action 42]
#[test]
fn an_interaction_with_a_placing_row_turns_to_its_facing_after_the_walk() {
    // (case, AngleATK, AngleTarg, the orientation, the way turned to)
    type Case = (&'static str, f32, f32, Vec3, Vec3);
    let cases: [Case; 5] = [
        (
            "AngleATK 0 faces against the orientation",
            0.0,
            0.0,
            Vec3::Y,
            Vec3::new(0.0, -1.0, 0.0),
        ),
        (
            "AngleATK 90 a quarter turn from it",
            90.0,
            90.0,
            Vec3::Y,
            Vec3::new(-1.0, 0.0, 0.0),
        ),
        (
            "AngleTarg turns only the spot",
            90.0,
            0.0,
            Vec3::Y,
            Vec3::new(-1.0, 0.0, 0.0),
        ),
        (
            "its length kept, its z dropped",
            90.0,
            0.0,
            Vec3::new(0.0, 2.0, 0.5),
            Vec3::new(-2.0, 0.0, 0.0),
        ),
        (
            "a tilted orientation on the ground",
            0.0,
            0.0,
            Vec3::new(0.0, 0.6, 0.8),
            Vec3::new(0.0, -0.6, 0.0),
        ),
    ];
    for (case, atk, targ, facing, way) in cases {
        let data = placing(PLACED, 1.0, atk, targ);
        let walk = start(
            &data,
            ObjectType::Placeable,
            Vec3::new(5.0, 5.0, 0.0),
            Vec3::ZERO,
            facing,
            PLACED,
            false,
        );
        let Some((_, Turn::Facing(turned))) = walk else {
            panic!("{case}: a walk and a turn to the facing, {walk:?}");
        };
        assert!(near(turned, way), "{case}: {turned:?}");
    }
}

/// When an interaction starts, InteractStart shall walk to a placing spot only beyond the PersonalSpace on the ground,
/// else approach the partner; with bSkipReposition, neither. [`Commands::InteractStart` 0x00743690: `JZ` at 0x007436E8,
/// `ComputeSyncPlacement` false at 0x00743756, `Distance2D` 0x0067A000 at 0x00743768, `FCOMP` at 0x00743788;
/// `GetSyncPlacement` 0x005CA7B0's `0.0 < Percentage` at 0x005CA7FC]
#[test]
fn an_interactions_start_walks_turns_or_stays_by_its_partner_and_spot() {
    /// Where the start sends the creature.
    #[derive(Debug, PartialEq)]
    enum Goes {
        Stays,
        ToTheSpot,
        UpToThePartner,
    }
    // The spot is (0, 1, 0).
    // (case, the partner's kind, the row asked, the creature's place, the skip flag, where it goes)
    type Case = (&'static str, ObjectType, i32, Vec3, bool, Goes);
    let cases: [Case; 7] = [
        (
            "bSkipReposition, however far",
            ObjectType::Placeable,
            PLACED,
            Vec3::new(30.0, -40.0, 0.0),
            true,
            Goes::Stays,
        ),
        (
            "at its PersonalSpace of the spot, high above",
            ObjectType::Placeable,
            PLACED,
            Vec3::new(0.0, 1.5, 30.0),
            false,
            Goes::Stays,
        ),
        (
            "within it",
            ObjectType::Placeable,
            PLACED,
            Vec3::new(0.0, 1.3, 0.0),
            false,
            Goes::Stays,
        ),
        (
            "beyond it",
            ObjectType::Placeable,
            PLACED,
            Vec3::new(0.0, 1.6, 0.0),
            false,
            Goes::ToTheSpot,
        ),
        (
            "a creature partner, its row placing",
            ObjectType::Creature,
            PLACED,
            Vec3::new(5.0, 5.0, 0.0),
            false,
            Goes::UpToThePartner,
        ),
        (
            "a placeable whose row has Percentage 0",
            ObjectType::Placeable,
            0,
            Vec3::new(5.0, 5.0, 0.0),
            false,
            Goes::UpToThePartner,
        ),
        (
            "a placeable with no row",
            ObjectType::Placeable,
            7,
            Vec3::new(5.0, 5.0, 0.0),
            false,
            Goes::UpToThePartner,
        ),
    ];
    let data = placing(PLACED, 1.0, 0.0, 0.0).float(crate::tables::syncplaceableanimations::ID, "Percentage", 0, 0.0);
    for (case, kind, id, me, skip, goes) in cases {
        let walk = start(&data, kind, me, Vec3::ZERO, Vec3::Y, id, skip);
        let got = match walk {
            None => Goes::Stays,
            Some((goal, Turn::Facing(_))) => {
                assert!(near(goal, Vec3::Y), "{case}");
                Goes::ToTheSpot
            }
            Some((goal, Turn::Partner)) => {
                assert_eq!(goal, Vec3::ZERO, "{case}: the partner's place");
                Goes::UpToThePartner
            }
        };
        assert_eq!(got, goes, "{case}");
    }
}

/// When the turn to an interaction's partner runs, the TurnToObject sub-action shall turn the creature the unit way on
/// the ground to the partner's place, and to +x for a partner where it stands. [`TurnToObject` 0x007A69E0:
/// `Vector3::Normalized` at 0x007A6AB5]
#[test]
fn the_turn_to_the_partner_is_the_unit_way_to_it() {
    let here = Vec3::new(1.0, 1.0, 2.0);
    // (case, the partner's place, the way)
    let cases = [
        (
            "a partner off on the ground",
            Vec3::new(4.0, 5.0, 2.0),
            Vec3::new(0.6, 0.8, 0.0),
        ),
        ("a partner where it stands", here, Vec3::X),
    ];
    for (case, goal, way) in cases {
        assert!(near(turn_to_object_way(goal, here), way), "{case}");
    }
}

/// When an interaction's sync animation runs, the sub-action shall play in this order: Enter, the pose for loops not 0
/// and a pose above 0, Exit if asked after a pose not held. [`CSSubActionHandler::InteractWithObject` 0x007A6EA0:
/// 0x007A703D..0x007A704D, 0x007A7068..0x007A7088, 0x007A705A; the phase's time 0x007A70E7, 0x007A7145]
#[test]
fn an_interaction_plays_its_phases_in_order_for_their_times() {
    // (case, pose, loops, bPlayExit, the rows played, the result)
    type Case = (&'static str, i32, i32, bool, &'static [i32], i32);
    const CASES: [Case; 10] = [
        (
            "enter, pose, exit",
            1,
            4,
            true,
            &[SIT_DOWN, SITTING, GET_UP],
            SUCCESSFUL,
        ),
        (
            "no exit asked: enter and pose",
            1,
            3,
            false,
            &[SIT_DOWN, SITTING],
            SUCCESSFUL,
        ),
        ("no loops: enter and exit", 1, 0, true, &[SIT_DOWN, GET_UP], SUCCESSFUL),
        (
            "no loops and no exit: the enter alone",
            1,
            0,
            false,
            &[SIT_DOWN],
            SUCCESSFUL,
        ),
        ("no pose is no loops", 0, 3, true, &[SIT_DOWN, GET_UP], SUCCESSFUL),
        ("a pose below 1 with no exit", -1, 2, false, &[SIT_DOWN], SUCCESSFUL),
        ("pose 2", 2, 1, false, &[SIT_DOWN, SLUMP], SUCCESSFUL),
        (
            "loops below 0 hold the pose, the exit never played",
            1,
            -1,
            true,
            &[SIT_DOWN, SITTING],
            LOOPING,
        ),
        ("held with no exit asked", 1, -1, false, &[SIT_DOWN, SITTING], LOOPING),
        (
            "no pose and loops below 0 end looping after the enter",
            0,
            -1,
            true,
            &[SIT_DOWN],
            LOOPING,
        ),
    ];
    for (case, pose, loops, exit, played, result) in CASES {
        let (mut s, c, bench) = bench_stage();
        sit(&mut s, c, bench, SIT, pose, loops, exit);
        let time = lasted(&mut s, c);
        assert_eq!(rows_played(&s, c), played, "{case}");
        let whole: f32 = played.iter().map(|row| phase_time(*row, loops)).sum();
        assert!((whole..=whole + slack(played.len())).contains(&time), "{case}: {time}");
        assert_eq!(s.completes(c), [(INTERACT, result)], "{case}");
    }
}

/// When a sync animation plays its phases with a placeable, the sub-action shall place the Enter clip alone against the
/// partner, fading it in at 3.0, the others at the code -2.0. [0x007A6EA0: 0x007A71ED; `PlayClipWithPlacement`
/// 0x007A6C10, `PlayClipTimed` 0x007A4D50 at 0x007A4D83]
#[test]
fn an_interactions_enter_alone_is_placed_against_its_partner() {
    let (mut s, c, bench) = bench_stage();
    sit(&mut s, c, bench, SIT, 1, 4, true);
    lasted(&mut s, c);
    let body: &Bare = &s.bodies[&c];
    assert_eq!(
        body.played,
        [
            (SIT_DOWN, Blend::TRANSITION, false),
            (SITTING, Blend::ExitClip, true),
            (GET_UP, Blend::ExitClip, false)
        ]
    );
    assert_eq!(body.placed.iter().map(|(row, ..)| *row).collect::<Vec<_>>(), [SIT_DOWN]);
    assert!(body.partner_played.is_empty());
}

/// When InteractWithObject changes an interaction under way, the sync animation shall take the change at its next run:
/// a new id from its Enter, a new pose in the pose phase again. [0x007A6EA0: 0x007A70EE..0x007A7140 for the row,
/// 0x007A6FD7..0x007A6FEE for the pose]
#[test]
fn an_interaction_changed_under_way_takes_the_change_at_its_next_run() {
    /// The change made: when (the row last played before it), and the asks (id, pose, loops, bPlayExit).
    struct Change {
        after: i32,
        asks: (i32, i32, i32, bool),
    }
    // (case, the change, the rows played, the result)
    let cases: [(&str, Change, &[i32], i32); 3] = [
        (
            "another id starts at its Enter",
            Change {
                after: SITTING,
                asks: (LEAN, 1, 0, false),
            },
            &[SIT_DOWN, SITTING, LEAN_IN],
            SUCCESSFUL,
        ),
        (
            "another pose in the pose phase plays it",
            Change {
                after: SITTING,
                asks: (SIT, 2, 4, false),
            },
            &[SIT_DOWN, SITTING, SLUMP],
            SUCCESSFUL,
        ),
        (
            "loops made below 0 hold the pose",
            Change {
                after: SITTING,
                asks: (SIT, 1, -1, true),
            },
            &[SIT_DOWN, SITTING],
            LOOPING,
        ),
    ];
    for (case, change, played, result) in cases {
        let (mut s, c, bench) = bench_stage();
        sit(&mut s, c, bench, SIT, 1, 4, true);
        for _ in 0..MOST_FRAMES {
            s.frame(FRAME_MS);
            if rows_played(&s, c).last() == Some(&change.after) {
                break;
            }
        }
        let (id, pose, loops, exit) = change.asks;
        sit(&mut s, c, bench, id, pose, loops, exit);
        lasted(&mut s, c);
        assert_eq!(rows_played(&s, c), played, "{case}");
        assert_eq!(s.completes(c), [(INTERACT, result)], "{case}");
    }
}

/// If a sync animation finds no clip for its side or its partner gone, then the sub-action shall immediately fail the
/// command, with -3 or with -7. [0x007A6EA0: the partner looked up each run at 0x007A6EE2, -7 at 0x007A6EED; the cell's
/// 0 at 0x007A70D0]
#[test]
fn an_interaction_with_no_clip_or_no_partner_fails() {
    // (case, the interaction, the partner destroyed after so many frames, the result)
    const CASES: [(&str, i32, Option<usize>, i32); 2] = [
        (
            "an interaction the tables have no clip for",
            UNKNOWN,
            None,
            INVALID_DATA,
        ),
        (
            "the partner destroyed while a phase plays",
            SIT,
            Some(3),
            TARGET_DESTROYED,
        ),
    ];
    for (case, id, destroyed, result) in CASES {
        let (mut s, c, bench) = bench_stage();
        sit(&mut s, c, bench, id, 1, 1, true);
        if let Some(frames) = destroyed {
            s.frames(frames);
            assert_eq!(s.current(c), INTERACT, "{case}");
            s.w.destroy(bench);
        }
        s.frames(2);
        assert_eq!(s.completes(c), [(INTERACT, result)], "{case}");
        if destroyed.is_none() {
            assert!(s.bodies[&c].played.is_empty(), "{case}");
        }
    }
}

/// When an interaction with a creature partner plays a phase, the actor's step shall play its side's clip on itself and
/// the other side's clip of the same row on the partner. [0x007A6EA0: `PlayClipWithPlacement` 0x007A6C10 at 0x007A7206
/// and 0x007A7261]
#[test]
fn an_actors_step_plays_the_other_sides_clip_on_a_creature_partner() {
    let (mut s, giver, _) = bench_stage();
    let area = s.area;
    let taker = s.w.add(ObjectType::Creature, "taker", "taker", area, Vec3::X);
    crate::game::commands::script_commands::interact_with_object(
        &mut s.functions().game,
        giver,
        taker,
        true,
        &[EMBRACE, 0, 0, 0, 1],
    );
    s.frames(2);
    assert_eq!(rows_played(&s, giver), [EMBRACE_GIVEN]);
    let on_partner: Vec<(u32, i32)> = s.bodies[&giver]
        .partner_played
        .iter()
        .map(|(partner, row, ..)| (*partner, *row))
        .collect();
    assert_eq!(on_partner, [(taker, EMBRACE_TAKEN)]);
}

/// If the actor already shows a phase's clip with a creature partner, then the sync animation shall play neither side's
/// clip again, and time the phase all the same. [0x007A6EA0: `GetPlayingAnimation` against the row at 0x007A7198]
#[test]
fn an_actor_already_showing_its_clip_plays_neither_side_again() {
    let (mut s, giver, _) = bench_stage();
    let taker = actor(&mut s);
    s.bodies.get_mut(&taker).unwrap().showing = EMBRACE_TAKEN;
    crate::game::commands::script_commands::interact_with_object(
        &mut s.functions().game,
        taker,
        giver,
        false,
        &[EMBRACE, 0, 0, 0, 1],
    );
    let time = lasted(&mut s, taker);
    assert!(s.bodies[&taker].played.is_empty());
    assert!(s.bodies[&taker].partner_played.is_empty());
    assert!((EMBRACE_SECONDS..=EMBRACE_SECONDS + slack(1)).contains(&time), "{time}");
    assert_eq!(s.completes(taker), [(INTERACT, SUCCESSFUL)]);
}

/// Each sync table's every column GetInteractionAnimation may name, row 5 only: each cell its own value.
const CELLS: Tables = Tables {
    ints: &[
        (crate::tables::syncplaceableanimations::ID, "Enter", 5, 10),
        (crate::tables::syncplaceableanimations::ID, "EnterSync", 5, 11),
        (crate::tables::syncplaceableanimations::ID, "Pose0", 5, 20),
        (crate::tables::syncplaceableanimations::ID, "Pose1", 5, 21),
        (crate::tables::syncplaceableanimations::ID, "Pose2", 5, 22),
        (crate::tables::syncplaceableanimations::ID, "Pose4", 5, 24),
        (crate::tables::syncplaceableanimations::ID, "Pose-1", 5, 29),
        (crate::tables::syncplaceableanimations::ID, "PoseSync0", 5, 30),
        (crate::tables::syncplaceableanimations::ID, "PoseSync2", 5, 32),
        (crate::tables::syncplaceableanimations::ID, "PoseSync7", 5, 37),
        (crate::tables::syncplaceableanimations::ID, "Exit", 5, 40),
        (crate::tables::syncplaceableanimations::ID, "ExitSync", 5, 41),
        (crate::tables::synccreatureanimations::ID, "Enter", 5, 10),
        (crate::tables::synccreatureanimations::ID, "EnterSync", 5, 11),
        (crate::tables::synccreatureanimations::ID, "Pose0", 5, 20),
        (crate::tables::synccreatureanimations::ID, "Pose1", 5, 21),
        (crate::tables::synccreatureanimations::ID, "Pose2", 5, 22),
        (crate::tables::synccreatureanimations::ID, "Pose4", 5, 24),
        (crate::tables::synccreatureanimations::ID, "Pose-1", 5, 29),
        (crate::tables::synccreatureanimations::ID, "PoseSync0", 5, 30),
        (crate::tables::synccreatureanimations::ID, "PoseSync2", 5, 32),
        (crate::tables::synccreatureanimations::ID, "PoseSync7", 5, 37),
        (crate::tables::synccreatureanimations::ID, "Exit", 5, 40),
        (crate::tables::synccreatureanimations::ID, "ExitSync", 5, 41),
    ],
    ..Tables::NONE
};

/// When a phase's clip is asked, GetInteractionAnimation shall answer the row's Enter, Pose<n> or Exit cell for the
/// first side, the Sync one for the other, any n, else 0. [`CSSubActionHandler::GetInteractionAnimation` 0x007A4BC0:
/// 0x007A4CF5..0x007A4D06, `pose%s%d` at 0x007A4CC2, 0x007A4C32..0x007A4C42, the column hash 0 at 0x007A4C1A, the out
/// value 0 at 0x007A4BFC]
#[test]
fn a_phases_clip_is_its_sides_cell_of_the_row() {
    // (case, table, first side, phase, row, pose, the clip)
    type Case = (&'static str, i32, bool, u8, i32, i32, i32);
    const CASES: [Case; 18] = [
        (
            "Enter",
            crate::tables::syncplaceableanimations::ID,
            true,
            ENTER,
            5,
            1,
            10,
        ),
        (
            "EnterSync",
            crate::tables::synccreatureanimations::ID,
            false,
            ENTER,
            5,
            1,
            11,
        ),
        (
            "Pose2",
            crate::tables::syncplaceableanimations::ID,
            true,
            POSE,
            5,
            2,
            22,
        ),
        (
            "PoseSync2",
            crate::tables::synccreatureanimations::ID,
            false,
            POSE,
            5,
            2,
            32,
        ),
        (
            "the first side never reads PoseSync",
            crate::tables::syncplaceableanimations::ID,
            true,
            POSE,
            5,
            7,
            0,
        ),
        (
            "the other side never reads Pose",
            crate::tables::synccreatureanimations::ID,
            false,
            POSE,
            5,
            1,
            0,
        ),
        (
            "Pose0, no range check",
            crate::tables::syncplaceableanimations::ID,
            true,
            POSE,
            5,
            0,
            20,
        ),
        (
            "Pose4",
            crate::tables::syncplaceableanimations::ID,
            true,
            POSE,
            5,
            4,
            24,
        ),
        (
            "Pose-1",
            crate::tables::syncplaceableanimations::ID,
            true,
            POSE,
            5,
            -1,
            29,
        ),
        (
            "PoseSync0",
            crate::tables::synccreatureanimations::ID,
            false,
            POSE,
            5,
            0,
            30,
        ),
        (
            "a pose with no column",
            crate::tables::syncplaceableanimations::ID,
            true,
            POSE,
            5,
            3,
            0,
        ),
        (
            "another pose with no column",
            crate::tables::syncplaceableanimations::ID,
            true,
            POSE,
            5,
            9,
            0,
        ),
        ("Exit", crate::tables::syncplaceableanimations::ID, true, EXIT, 5, 0, 40),
        (
            "ExitSync",
            crate::tables::synccreatureanimations::ID,
            false,
            EXIT,
            5,
            1,
            41,
        ),
        (
            "a row the table lacks",
            crate::tables::syncplaceableanimations::ID,
            true,
            EXIT,
            6,
            0,
            0,
        ),
        (
            "row 0",
            crate::tables::syncplaceableanimations::ID,
            true,
            ENTER,
            0,
            0,
            0,
        ),
        (
            "a phase past Exit",
            crate::tables::syncplaceableanimations::ID,
            true,
            3,
            5,
            1,
            0,
        ),
        (
            "a phase far past Exit",
            crate::tables::synccreatureanimations::ID,
            false,
            255,
            5,
            1,
            0,
        ),
    ];
    for (case, table, first, phase, row, pose, clip) in CASES {
        assert_eq!(clip_of(&CELLS, table, first, phase, row, pose), clip, "{case}");
    }
    assert_eq!(column(true, 4, 1), None, "no column past Exit");
}

/// When an interaction's clips are readied, the interact command shall name its side's Enter, Pose1 to Pose3 and Exit
/// cells that are not 0, in that order. [0x007A4BC0 for each phase; the caller's poses 1 to 3]
#[test]
fn an_interactions_readied_clips_are_its_sides_cells() {
    // (case, table, first side, the rows)
    const CASES: [(&str, i32, bool, &[i32]); 2] = [
        (
            "the first side, Pose0 and Pose4 left",
            crate::tables::syncplaceableanimations::ID,
            true,
            &[10, 21, 22, 40],
        ),
        (
            "the other side",
            crate::tables::synccreatureanimations::ID,
            false,
            &[11, 32, 41],
        ),
    ];
    for (case, table, first, rows) in CASES {
        assert_eq!(clips_of(&CELLS, table, first, 5), rows, "{case}");
    }
}

/// When an actor's interaction with a creature waits or is under way, the interact command shall ready the partner the
/// other side's clips, and none for the partner's own step. [0x007A6EA0: the partner's play from the actor's step, CALL
/// 0x007A7206]
#[test]
fn an_actors_partner_is_readied_the_other_sides_clips() {
    const ROWS: Tables = Tables {
        ints: &[
            (crate::tables::synccreatureanimations::ID, "Enter", 5, 700),
            (crate::tables::synccreatureanimations::ID, "EnterSync", 5, 701),
            (crate::tables::synccreatureanimations::ID, "Exit", 5, 702),
            (crate::tables::synccreatureanimations::ID, "ExitSync", 5, 703),
        ],
        ..Tables::NONE
    };
    let mut w = World::default();
    let area = w.module();
    let actor = w.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
    let partner = w.add(ObjectType::Creature, "p", "p", area, Vec3::new(1.0, 1.0, 1.0));
    let mut flags = vec![false; FLAG_INITIATOR + 1];
    flags[FLAG_INITIATOR] = true;
    let command = CommandData {
        kind: INTERACT,
        ints: vec![5],
        objects: vec![partner],
        flags,
        ..CommandData::default()
    };
    w.orders_mut(actor).unwrap().commands.push_back(command);
    assert_eq!(
        partner_rows(&w, actor, &ROWS),
        Some((partner, vec![701, 703])),
        "the initiator's partner: Sync"
    );
    assert_eq!(
        partner_rows(&w, partner, &ROWS),
        None,
        "the partner's own step readies nothing"
    );
    w.orders_mut(actor).unwrap().commands[0].objects = vec![actor];
    assert_eq!(partner_rows(&w, actor, &ROWS), None, "the actor itself");
}

/// When a phase is begun, the sync animation shall play its side's cell on the actor and the other's on a creature
/// partner, Enter placed for the initiator side, unless already playing. [0x007A6EA0: table 124 for a creature at
/// 0x007A6F00..0x007A6F36, 0x007A7160..0x007A71AC, 0x007A71DD..0x007A71F6, 0x007A7231..0x007A7261]
#[test]
fn a_phase_plays_each_sides_cell_on_its_creature() {
    /// A play: the row, placed, the initiator side.
    fn play(row: i32, placed: bool, initiator: bool) -> Option<PhaseClip> {
        Some(PhaseClip { row, placed, initiator })
    }
    // (case, a creature partner, the actor the initiator, phase, pose, the row playing, the actor's play, the
    // partner's)
    type Case = (
        &'static str,
        bool,
        bool,
        u8,
        i32,
        i32,
        Option<PhaseClip>,
        Option<PhaseClip>,
    );
    let cases: [Case; 9] = [
        (
            "the initiator's Enter, placed",
            true,
            true,
            ENTER,
            1,
            0,
            play(10, true, true),
            play(11, false, false),
        ),
        (
            "the other's Enter: the partner placed",
            true,
            false,
            ENTER,
            1,
            0,
            play(11, false, false),
            play(10, true, true),
        ),
        (
            "a pose is placed for neither",
            true,
            true,
            POSE,
            2,
            0,
            play(22, false, true),
            play(32, false, false),
        ),
        (
            "the other's Exit",
            true,
            false,
            EXIT,
            1,
            0,
            play(41, false, false),
            play(40, false, true),
        ),
        (
            "the other side's cell empty: no partner play",
            true,
            true,
            POSE,
            1,
            0,
            play(21, false, true),
            None,
        ),
        (
            "already playing its cell: neither plays",
            true,
            true,
            ENTER,
            1,
            10,
            None,
            None,
        ),
        (
            "a placeable partner: the first side whatever the flag",
            false,
            false,
            ENTER,
            1,
            0,
            play(10, true, true),
            None,
        ),
        (
            "a placeable's Exit",
            false,
            false,
            EXIT,
            1,
            0,
            play(40, false, true),
            None,
        ),
        (
            "a placeable partner plays what plays already",
            false,
            true,
            ENTER,
            1,
            10,
            play(10, true, true),
            None,
        ),
    ];
    for (case, creature, initiator, phase, pose, playing, own, partner) in cases {
        let clips = interact_with_object_clips(&CELLS, creature, initiator, phase, 5, pose, playing).unwrap();
        assert_eq!((clips.own, clips.partner), (own, partner), "{case}");
    }
    // (case, a creature partner, phase, row, pose): the actor's side has no cell.
    let empty = [
        ("a row the table lacks", true, POSE, 6, 2),
        ("a pose with no column", false, POSE, 5, 3),
    ];
    for (case, creature, phase, row, pose) in empty {
        let failed = interact_with_object_clips(&CELLS, creature, true, phase, row, pose, 0);
        assert_eq!(failed, Err(INVALID_DATA), "{case}");
    }
}

/// When an interaction's command ends, by any result, the interact command shall immediately give the controller back:
/// interaction count 1, the manual placement ended with its snap to the ground inside the end. [0x007A6EA0: 0x007A7130,
/// 0x007A7139; `Commands::InteractEnd` 0x007472E0: 0x00747309, `EndManualPlacement` 0x006BA870 at 0x00747318,
/// `SnapToGround` 0x006B1790]
#[test]
fn an_interactions_end_puts_its_creature_back_in_the_others_way() {
    /// How the interaction is ended.
    #[derive(Clone, Copy, Debug)]
    enum Ends {
        ItsOwnFinish,
        AHardClear,
        ItsPartnerGone,
    }
    // (case, the end, the result)
    const CASES: [(&str, Ends, i32); 3] = [
        ("a success", Ends::ItsOwnFinish, SUCCESSFUL),
        ("a clear", Ends::AHardClear, CLEARED),
        ("a failure", Ends::ItsPartnerGone, TARGET_DESTROYED),
    ];
    let grounded: &'static crate::test_support::Fixture = Box::leak(Box::new(
        crate::test_support::Fixture::default()
            .tables(bench_tables())
            .collision(crate::test_support::GROUNDED),
    ));
    for (case, ends, result) in CASES {
        let (mut s, c, bench) = bench_stage_over(grounded);
        sit(&mut s, c, bench, SIT, 1, 0, false);
        s.frame(FRAME_MS);
        assert_eq!(
            s.w.creature_data(c).controller.interaction_count,
            0,
            "{case}: out of the way"
        );
        assert!(s.w.place(c).unwrap().placement.manual, "{case}");
        assert!(!crate::test_support::snapped(&s.w, c), "{case}: no snap while it plays");
        match ends {
            Ends::ItsOwnFinish => {}
            Ends::AHardClear => s.clear(c, true),
            Ends::ItsPartnerGone => {
                s.w.destroy(bench);
            }
        }
        lasted(&mut s, c);
        assert_eq!(s.w.creature_data(c).controller.interaction_count, 1, "{case}");
        assert!(!s.w.place(c).unwrap().placement.manual, "{case}");
        assert!(crate::test_support::snapped(&s.w, c), "{case}: snapped by the end");
        assert_eq!(s.completes(c), [(INTERACT, result)], "{case}");
    }
}

/// When an interact command ends, its end handler shall set a creature's interaction count to exactly 1, leave any
/// other object as it was, and run the shared end. [`Commands::InteractEnd` 0x007472E0: 0x007472FD, 0x00747303,
/// `SetControllerInteractionCount(1)` 0x0069EBB0 at 0x00747309, `EndShared` 0x00746900 at 0x0074731F]
#[test]
fn an_interacts_end_counts_a_creature_in_once_and_leaves_any_other_object() {
    const STATUSES: [i32; 3] = [SUCCESSFUL, FAILED, CLEARED];
    let interact_command = |partner| CommandData {
        kind: INTERACT,
        objects: vec![partner],
        ..CommandData::default()
    };
    for status in STATUSES {
        for before in [0, 1, 2] {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let p = creature(&mut w, area, 1, Vec3::X);
            set_controller_interaction_count(&mut w, c, before);
            w.command_ended(&crate::game::NoTables, c, &interact_command(p), status, false);
            assert_eq!(
                w.creature_data(c).controller.interaction_count,
                1,
                "{status}, from {before}"
            );
            let previous = w
                .orders(c)
                .unwrap()
                .previous
                .as_ref()
                .map(|d| (d.kind, d.objects.clone()));
            assert_eq!(
                previous,
                Some((INTERACT, vec![p])),
                "{status}: the shared end's previous command"
            );
            assert!(w.has_queued(COMMAND_COMPLETE), "{status}: the shared end's event");
        }
        let (mut w, area) = world();
        let o = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let p = creature(&mut w, area, 0, Vec3::X);
        w.place_mut(o).unwrap().placement.manual = true;
        w.command_ended(&crate::test_support::GROUNDED, o, &interact_command(p), status, false);
        assert!(w.creature(o).is_none(), "{status}: no creature");
        assert!(w.place(o).unwrap().placement.manual, "{status}");
        assert!(!crate::test_support::snapped(&w, o), "{status}: no snap");
        assert!(w.has_queued(COMMAND_COMPLETE), "{status}: the shared end still runs");
    }
}
