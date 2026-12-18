use super::*;

/// Fixture: row 0, which has no clip.
const NO_ROW: i32 = 0;
/// Fixture: an animation row.
const ROW: i32 = 5;
/// Fixture: a clip's length in seconds.
const CLIP_SECONDS: f32 = 2.2679;
/// Fixture: `CLIP_SECONDS` in whole milliseconds.
const CLIP_MS: i32 = 2267;

/// Fixture: an Animations table (worksheet 0) of rows with a Type and, where given, an AnimName; and the model's
/// answer for a creature's clip.
struct AnimRows {
    rows: &'static [(i32, i32, Option<&'static str>)],
    model: ClipNodeLoops,
}

impl crate::world::game::Data for AnimRows {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column) {
            (0, "Type") => self.rows.iter().find(|r| r.0 == row).map(|r| r.1),
            // The swings' table: a reader that took it first would see a loop here.
            (104, "Type") => Some(ANIM_TYPE_LOOPS),
            _ => None,
        }
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        (table == 0 && column == "AnimName")
            .then(|| self.rows.iter().find(|r| r.0 == row).and_then(|r| r.2))
            .flatten()
            .map(str::to_owned)
    }
    fn clip_loops(&self, _: &trees::TreeSet, _: i32) -> ClipNodeLoops {
        self.model
    }
}

/// Fixture: a named row of Type 1, a loop.
const LOOP_ROW: i32 = 5;
/// Fixture: a named row of Type 4096, no loop.
const ONCE_ROW: i32 = 6;
/// Fixture: a named row of Type 4097, a loop.
const HIGH_LOOP_ROW: i32 = 7;
/// Fixture: a row of Type 1 with no AnimName.
const UNNAMED_LOOP_ROW: i32 = 8;
/// Fixture: a row the table lacks.
const MISSING_ROW: i32 = 9;
/// Fixture: the rows above, and row 0 of Type 1.
const TABLE: &[(i32, i32, Option<&str>)] = &[
    (0, 1, Some("zero")),
    (LOOP_ROW, 1, Some("loop")),
    (ONCE_ROW, 4096, Some("once")),
    (HIGH_LOOP_ROW, 4097, Some("high")),
    (UNNAMED_LOOP_ROW, 1, None),
];

fn rows(model: ClipNodeLoops) -> AnimRows {
    AnimRows { rows: TABLE, model }
}

/// `AnimBase::IsAnimationLooping` (0x00A5E940). With no model (0x00A5E947 `JZ 0x00A5E9BF`) the answer is
/// `AnimTypeHasFlag(row, 1)` (0x00A5E9C6), the Type's bit 0 alone, the AnimName not asked, so an unnamed row of
/// Type 1 loops; row 0 never loops though its Type has bit 0 (`AnimTypeHasFlag` 0x005CA616 `JBE`), nor a row the
/// table lacks (0x005CA63E). With a model (0x00A5E966 `JZ 0x00A5E9E2`) a row with no AnimName does not loop,
/// whatever its Type and its node; a tree that has the clip decides by its node's flag (0x00A5E998 then `SETNZ` at
/// 0x00A5E99F, `ModelAnimationTree::IsLooping` 0x00813CA0), over the table's bit either way; where no tree has the
/// clip (0x00A5E98D `JZ 0x00A5E9A7`, `FindTreeNameForClip` 0x00A5E730 null) the table's bit 0 decides (0x00A5E9AA),
/// not false. The tree is looked for by the row's own name (0x00A5E983) and the bit is the Animations table's
/// (worksheet 0, `CRules::GetInt(0, ..)` 0x005CA637), not table 104's.
#[test]
fn is_animation_looping_0x00a5e940() {
    let d = rows(None);
    let once = Some(trees::is_looping(Some(trees::NODE_PLAYS_ONCE)));
    let looping = Some(trees::is_looping(Some(0)));
    for (row, model, loops) in [
        (LOOP_ROW, None, true),
        (ONCE_ROW, None, false),
        (HIGH_LOOP_ROW, None, true),
        (UNNAMED_LOOP_ROW, None, true),
        (0, None, false),
        (MISSING_ROW, None, false),
        (UNNAMED_LOOP_ROW, Some(Some(true)), false),
        (UNNAMED_LOOP_ROW, Some(None), false),
        (MISSING_ROW, Some(Some(true)), false),
        (LOOP_ROW, once, false),
        (ONCE_ROW, looping, true),
        (LOOP_ROW, looping, true),
        (ONCE_ROW, once, false),
        (LOOP_ROW, Some(None), true),
        (HIGH_LOOP_ROW, Some(None), true),
        (ONCE_ROW, Some(None), false),
    ] {
        assert_eq!(is_animation_looping(&d, row, model), loops, "row {row} model {model:?}");
    }
}

/// `CCObject::IsAnimationLooping` 0x00695390 over a creature: the host's model answer goes through this rule. A
/// clip no tree has falls to the row's Type bit; a node decides over it; no model takes the bit.
#[test]
fn cc_object_is_animation_looping_0x00695390_asks_is_animation_looping_0x00a5e940() {
    let loops = |model: ClipNodeLoops, row: i32| {
        let mut world = crate::world::World::default();
        let c = world.add(
            crate::world::state::object::ObjectType::Creature,
            "c",
            "",
            0,
            crate::math::Vec3::ZERO,
        );
        let d = rows(model);
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = &d;
        crate::game::effects::animation::animation_loops(f.game.world, f.game.tables, c, row)
    };
    assert!(loops(Some(None), LOOP_ROW));
    assert!(!loops(Some(None), ONCE_ROW));
    assert!(!loops(Some(Some(false)), LOOP_ROW));
    assert!(loops(Some(Some(true)), ONCE_ROW));
    assert!(!loops(Some(Some(true)), UNNAMED_LOOP_ROW));
    assert!(loops(None, UNNAMED_LOOP_ROW));
    assert!(!loops(None, 0));
}

/// `AnimBase::GetAnimationTime` 0x00A5F1E0: the time played in whole milliseconds, truncated (0x00A5F21A,
/// 0x008E34F0); 0 for no clip playing (0x00A5F9B5).
#[test]
fn get_animation_time_0x00a5f1e0_truncates_to_whole_milliseconds() {
    assert_eq!(animation_time_ms(Some(CLIP_SECONDS)), CLIP_MS);
    assert_eq!(animation_time_ms(Some(0.0)), 0);
    assert_eq!(animation_time_ms(None), 0);
}

/// `AnimBase::GetNodeLengthById` 0x00A5F7A0: row 0 answers 0 before its node or AnimName is asked (0x00A5F7AD); an
/// own node answers its whole milliseconds, AnimName or not (0x00A5F7BF, `GetLengthMs` 0x00A38ED0); no own node and
/// an AnimName is `GetNodeLengthByName`'s `MISSING_NODE_MS`, -1000 ms for a clip no tree has (0x00A5F7FB not taken,
/// the CALL at 0x00A5F800); no own node and no AnimName never asks it: 0 (0x00A5F7FB taken). The float times the
/// double 1000.0 (0x00A38F0B) is rounded to a float by the game thread's 24-bit x87 (the device is created without
/// D3DCREATE_FPU_PRESERVE, `D3DDriver::ChooseBehaviorFlags` 0x00865610, `CreateDevice` at 0x00865D67), then truncated:
/// a length whose exact milliseconds fall a hair under a whole one rounds up to it. The float 5.001 is
/// 10487857 / 2^21, whose milliseconds are 5001 - 19 / 2^18: 5001.
#[test]
fn get_node_length_by_id_0x00a5f7a0() {
    use crate::game::cast::MISSING_NODE_MS;
    assert_eq!(MISSING_NODE_MS, -1000);
    for (row, own, named, ms) in [
        (NO_ROW, Some(CLIP_SECONDS), true, 0),
        (NO_ROW, None, true, 0),
        (NO_ROW, None, false, 0),
        (ROW, Some(CLIP_SECONDS), true, CLIP_MS),
        (ROW, Some(CLIP_SECONDS), false, CLIP_MS),
        (ROW, Some(1.5), false, 1500),
        (ROW, Some(0.0), true, 0),
        (ROW, Some(5.001), false, 5001),
        (ROW, Some(0.0009), true, 0),
        (ROW, None, true, MISSING_NODE_MS),
        (ROW, None, false, 0),
    ] {
        assert_eq!(
            get_node_length_by_id(row, own, named),
            ms,
            "row {row} own {own:?} named {named}"
        );
    }
}

/// `CCCreature::AnimationLength` 0x00694E50: a creature with no animation object (+0x154 null, the JZ at
/// 0x00694E58) is 0 for any row: one with a clip of its own, a named row with no node (not `MISSING_NODE_MS`) and
/// row 0 alike. With an animation object it is `GetNodeLengthById` (the jump at 0x00694E5A).
#[test]
fn animation_length_0x00694e50_is_0_without_an_animation_object() {
    for (row, own, named) in [
        (ROW, Some(CLIP_SECONDS), true),
        (ROW, None, true),
        (ROW, None, false),
        (NO_ROW, None, false),
    ] {
        assert_eq!(animation_length(false, row, own, named), 0);
        assert_eq!(
            animation_length(true, row, own, named),
            get_node_length_by_id(row, own, named)
        );
    }
    // With an animation object: an own node is its whole milliseconds, its AnimName not asked
    // (`AnimClip::GetLengthMs` 0x00A38ED0); a missing node is `MISSING_NODE_MS` where the row is named
    // (`GetNodeLengthByName` 0x00A5EE50, past 0x00A5F7FB), else 0; row 0 is 0 (0x00A5F7AD), whatever its node or
    // name.
    for (row, own, named, ms) in [
        (ROW, Some(CLIP_SECONDS), true, CLIP_MS),
        (ROW, Some(CLIP_SECONDS), false, CLIP_MS),
        (ROW, Some(0.0), true, 0),
        (ROW, None, true, crate::game::cast::MISSING_NODE_MS),
        (ROW, None, false, 0),
        (NO_ROW, Some(CLIP_SECONDS), true, 0),
        (NO_ROW, None, true, 0),
    ] {
        assert_eq!(
            animation_length(true, row, own, named),
            ms,
            "row {row} own {own:?} named {named}"
        );
    }
}

/// The conjure of `Commands::UseAbilityStart` (0x00743F50) over `AnimationLength` (0x00694E50, called at 0x007445F8
/// and 0x0074460B): a creature with no model measures its start and loop clips at 0, so its conjure with loops and
/// no command time is 0 s (each clip 0, by 0x00694E5F) and with a command time only that time; a conjure clip named
/// but missing from the trees counts −1000 ms; a clip of its own counts its length.
#[test]
fn animation_length_0x00694e50_measures_the_conjures_clips() {
    use crate::game::cast::MISSING_NODE_MS;
    let seconds = |ms: i32| crate::ai::movement::ms_seconds(ms);
    let none = seconds(animation_length(false, ROW, None, true));
    assert_eq!(
        crate::game::combat::ability::conjure_seconds(none, Some(none), 2, -1.0),
        0.0
    );
    assert_eq!(
        crate::game::combat::ability::conjure_seconds(none, Some(none), 2, 0.5),
        0.5
    );
    let missing = seconds(animation_length(true, ROW, None, true));
    assert_eq!(missing, MISSING_NODE_MS as f32 / 1000.0);
    assert_eq!(
        crate::game::combat::ability::conjure_seconds(missing, Some(missing), 2, -1.0),
        -3.0
    );
    let own = seconds(animation_length(true, ROW, Some(1.5), true));
    assert_eq!(
        crate::game::combat::ability::conjure_seconds(own, Some(own), 2, -1.0),
        4.5
    );
}

/// The rows of the step-length tests: 10 runs on into 11 and then the loop 12; 20 is the deathblow attack row, 21
/// the killer's death row.
fn step_length(r: i32) -> i32 {
    match r {
        10 => 1000,
        11 => 300,
        12 => 4000,
        20 => 500,
        21 => 800,
        _ => 0,
    }
}
fn step_has_node(r: i32) -> bool {
    (10..=12).contains(&r)
}
fn step_loops(r: i32) -> bool {
    r == 12
}
fn step_next(r: i32) -> i32 {
    if r == 10 { 11 } else { 12 }
}
fn no_events(_: i32, _: i32) -> Option<i32> {
    None
}
fn never_asked(_: i32, _: i32) -> Option<i32> {
    panic!("no clip event is asked here")
}
/// Rows 10 to 12 with a node each, the given events, and a creature whose rows are 20 and 21.
fn step_rows(event_ms: &dyn Fn(i32, i32) -> Option<i32>) -> StepRows<'_> {
    StepRows {
        length_ms: &step_length,
        has_node: &step_has_node,
        loops: &step_loops,
        transition_to: &step_next,
        event_ms,
        killer: Some((20, 21)),
    }
}

/// 0x006957B8 to 0x006957D0: a looping row is its own length; its events are not asked, its TransitionTo not
/// followed.
#[test]
fn animation_step_length_0x006957a0_a_looping_row_is_its_own_length() {
    assert_eq!(animation_step_length(&step_rows(&never_asked), 12), 4000);
}

/// 0x006957EC, 0x00695836 to 0x00695864: event 0x1F adds the deathblow attack row's length, also where 0x20 is
/// there too; 0x006957FA, 0x0069586F to 0x00695891: no event 0x1F but event 0x20 adds the killer's death row's
/// length; 0x0069584F, 0x00695888: with no creature to ask, an event row is its own length alone, TransitionTo not
/// followed.
#[test]
fn animation_step_length_0x006957a0_events_0x1f_and_0x20_add_the_killers_rows() {
    let e1f = |r: i32, id: i32| (r == 10 && id == 0x1f).then_some(400);
    let e20 = |r: i32, id: i32| (r == 10 && id == 0x20).then_some(400);
    let both = |r: i32, id: i32| (r == 10 && (id == 0x1f || id == 0x20)).then_some(400);
    for (event, added) in [
        (&e1f as &dyn Fn(i32, i32) -> Option<i32>, 500),
        (&e20, 800),
        (&both, 500),
    ] {
        assert_eq!(animation_step_length(&step_rows(event), 10), 1000 + added);
        let alone = StepRows {
            killer: None,
            ..step_rows(event)
        };
        assert_eq!(animation_step_length(&alone, 10), 1000);
    }
}

/// 0x006957DE and 0x006957FA to 0x0069582B: a row with neither event, or with no node (its events then not asked),
/// sums its length and its TransitionTo's on to the first looping row, whose own length is not added.
#[test]
fn animation_step_length_0x006957a0_other_rows_sum_up_to_the_first_loop() {
    assert_eq!(animation_step_length(&step_rows(&no_events), 10), 1000 + 300);
    assert_eq!(animation_step_length(&step_rows(&no_events), 11), 300);
    let no_node = StepRows {
        has_node: &|_| false,
        ..step_rows(&never_asked)
    };
    assert_eq!(animation_step_length(&no_node, 10), 1000 + 300);
}

/// 0x0069581C, 0x00695828: a chain that never reaches a loop sums five rows and no more.
#[test]
fn animation_step_length_0x006957a0_sums_at_most_five_rows() {
    let rows = StepRows {
        length_ms: &|r| r,
        has_node: &|_| false,
        loops: &|_| false,
        transition_to: &|r| r * 10,
        event_ms: &never_asked,
        killer: None,
    };
    assert_eq!(animation_step_length(&rows, 1), 1 + 10 + 100 + 1000 + 10000);
    // A loop reached sooner ends it there, its own length not added.
    let rows = StepRows {
        loops: &|r| r == 10000,
        ..rows
    };
    assert_eq!(animation_step_length(&rows, 1), 1 + 10 + 100 + 1000);
}

/// 0x006957E9, 0x006957F7: only -1 (none, `GetEventTimeMs` 0x00A38780) is no event; an event at time 0 counts.
#[test]
fn animation_step_length_0x006957a0_an_event_at_time_zero_counts() {
    let at_zero = |r: i32, id: i32| {
        if r == 10 {
            event_time_ms([(id as u32, 0.0)], 0x1f)
        } else {
            None
        }
    };
    assert_eq!(at_zero(10, 0x1f), Some(0));
    assert_eq!(animation_step_length(&step_rows(&at_zero), 10), 1000 + 500);
    let missing = |r: i32, id: i32| {
        if r == 10 {
            event_time_ms([(5, 0.0)], id as u32)
        } else {
            None
        }
    };
    assert_eq!(animation_step_length(&step_rows(&missing), 10), 1000 + 300);
}

/// The rows of the state-loop tests: 10 to 13 are of state 4, 20 of state 5, 30 and 31 of none (0), -1 of a row
/// with no State; 12 loops, and each row's TransitionTo is the next row.
fn skip_state(r: i32) -> i32 {
    match r {
        10..=13 => 4,
        20 => 5,
        40..=41 => -1,
        _ => 0,
    }
}
fn skip_loops(r: i32) -> bool {
    r == 12 || r == 42
}
fn skip_next(r: i32) -> i32 {
    r + 1
}
fn skip_rows() -> StateRows<'static> {
    StateRows {
        state: &skip_state,
        loops: &skip_loops,
        transition_to: &skip_next,
    }
}

/// `CCCreature::SkipToStateLoop` (0x00696060): an effect row of another state than the current row's is returned as
/// it is (0x00696080); two rows of state 0 are not skipped, a shared state of -1 is non-zero and is (0x00696084);
/// an effect row that loops is returned as it is, whatever its TransitionTo (0x00696089 to 0x00696090); a one-shot
/// of the current row's state goes on to the first looping row along TransitionTo, whichever row of the state is
/// current (0x00696094 to 0x006960A9), and a chain that never loops ends at the row reached by the fifth step
/// (0x006960AB to 0x006960B1).
#[test]
fn skip_to_state_loop_0x00696060() {
    for (current, effect, to) in [
        (10, 20, 20),
        (20, 10, 10),
        (30, 10, 10),
        (30, 31, 31),
        (41, 40, 42),
        (10, 12, 12),
        (10, 10, 12),
        (13, 11, 12),
    ] {
        assert_eq!(
            skip_to_state_loop(&skip_rows(), current, effect),
            to,
            "{current} {effect}"
        );
    }
    // 0x00696089 asks the tree once for the initial row, then once for each successor.
    let visited = std::cell::RefCell::new(Vec::new());
    let counted = StateRows {
        loops: &|row| {
            visited.borrow_mut().push(row);
            skip_loops(row)
        },
        ..skip_rows()
    };
    assert_eq!(skip_to_state_loop(&counted, 13, 10), 12);
    assert_eq!(*visited.borrow(), [10, 11, 12]);
    // A loop one step past the fifth is not reached; one at the fourth step is.
    let rows = StateRows {
        state: &|_| 4,
        loops: &|r| r == 106 || r == 204,
        transition_to: &skip_next,
    };
    assert_eq!(skip_to_state_loop(&rows, 100, 100), 105);
    assert_eq!(skip_to_state_loop(&rows, 200, 200), 204);
}

/// `ChooseAmbientIdle`'s walk (0x006A2750): a looping row is itself, else the first loop along TransitionTo, five
/// steps at most.
#[test]
fn first_looping_row_walks_at_most_five_steps() {
    assert_eq!(first_looping_row(&skip_rows(), 12), 12);
    assert_eq!(first_looping_row(&skip_rows(), 10), 12);
    let rows = StateRows {
        loops: &|_| false,
        ..skip_rows()
    };
    assert_eq!(first_looping_row(&rows, 10), 15);
}

/// A figure is held after two frames unseen, let go the frame it is seen, and nothing changes in between.
#[test]
fn a_figure_is_held_after_two_unseen_frames_and_let_go_when_seen() {
    assert_eq!(pose_gate_step(0, false, false), (1, None));
    assert_eq!(pose_gate_step(1, false, false), (2, Some(true)));
    assert_eq!(pose_gate_step(2, false, true), (3, None));
    assert_eq!(pose_gate_step(7, true, true), (0, Some(false)));
    assert_eq!(pose_gate_step(0, true, false), (0, None));
}

/// `AnimBase::ClipEventsEntry::GetEventTimeMs` (0x00A38780): the list is walked from index 0 (0x00A387FE), an event
/// of another id passed over, its time unread (0x00A38802), and the first event of the id answers its seconds times
/// 1000.0, the fraction cut off (0x00A38848, 0x00A3884E), an event at time 0 answering 0 (0x00A3881D); no list, an
/// empty one, or no event of the id answers -1, none (0x00A3879A, 0x00A387A5, 0x00A38813).
#[test]
fn event_time_ms_0x00a38780() {
    for (events, id, ms) in [
        (vec![(7, 1.5)], 7, Some(1500)),
        (vec![(7, 0.2349)], 7, Some(234)),
        (vec![(7, 0.251)], 7, Some(251)), // rounding the file input first loses a millisecond
        (vec![(7, 1.001)], 7, Some(1001)), // truncating the unrounded product loses a millisecond
        (vec![(7, 2.0009)], 7, Some(2000)),
        (vec![(3, 0.5), (3, 0.25)], 3, Some(500)),
        (vec![(3, 0.9), (4, 0.1), (3, 0.05)], 3, Some(900)),
        (vec![(1, 0.1), (2, 0.2), (9, 0.75)], 9, Some(750)),
        (vec![(9, 0.75), (1, 0.1)], 1, Some(100)),
        (vec![(5, 0.0)], 5, Some(0)),
        (vec![(5, 0.0004)], 5, Some(0)),
        (Vec::new(), 5, None),
        (vec![(4, 1.0), (6, 2.0)], 5, None),
    ] {
        assert_eq!(event_time_ms(events.clone(), id), ms, "{events:?} {id}");
    }
}
