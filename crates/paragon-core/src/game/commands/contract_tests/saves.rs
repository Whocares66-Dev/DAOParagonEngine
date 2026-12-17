//! The command chain's requirements: a save of the owner's queue and of the command under way with its sub-action list
//! (`CCObject::SaveToStruct` 0x00697EE0, `Command::Write` 0x007439C0, `SubAction::Write` 0x00743C70), and what a load
//! makes of them (`CCObject::LoadFromStruct` 0x00698ED0, `Command::Read` 0x00744DF0, `CurrentActionQueue::Read`
//! 0x00747100, `SubAction::Read` 0x00744FC0).

use super::*;
use crate::game::carry_out::sub_actions::{loaded, started};
use crate::game::carry_out::{Entry, SubAction, SubActionList, Toward, Turning};
use crate::game::commands::animation::{BLOCK_BLEND_FOLLOW_ON, PlayingAnimation, block_ints};
use crate::game::commands::saved::SavedCommand;
use crate::game::commands::{
    ATTACK, CommandData, FLAG_RUN, FLY, JUMP_TO_LOCATION, Location, MOVE_TO_LOCATION, MOVE_TO_OBJECT, MOVE_TO_POINTS,
    PLAY_ANIMATION, SHEATHING, START_CONVERSATION, SUBACTION_ANIMATION, SUBACTION_APPROACH_MELEE,
    SUBACTION_APPROACH_OBJECT, SUBACTION_APPROACH_POINT, SUBACTION_CONJURE, SUBACTION_EXECUTE_EFFECT,
    SUBACTION_MOVE_POINTS, SUBACTION_PENDING, SUBACTION_SWING, SUBACTION_WAIT, SUCCESSFUL, SWITCH_WEAPON_SETS,
    Subaction, TURN, USE_ABILITY, USE_OBJECT, WAIT,
};
use crate::game::data_arrays::{DataArrays, Lists};
use crate::game::swing::AttackOrder;
use crate::game::swing::carry_out::{Strike, StrikeKind};
use crate::math::Vec3;
use crate::scripting::commands::names::{COMMAND_ATTACK, COMMAND_TURN};
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// Fixture: a jump's area.
const AREA: u32 = 77;

/// A command written as a save writes it and read back.
fn round_trip(c: CommandData) -> CommandData {
    CommandData::from_saved(&c.to_saved())
}

/// A place with a facing and no orientation vector of its own.
fn at(position: [f32; 3], facing: f32) -> Location {
    Location {
        area: AREA,
        position: Vec3::from_array(position),
        facing,
        orientation: None,
    }
}

/// A saved record of `kind` with `data`, not static, not the player's.
fn record(kind: i32, data: DataArrays) -> SavedCommand {
    SavedCommand {
        kind: kind as u8,
        data,
        ..SavedCommand::default()
    }
}

/// A wait as a save holds it, its milliseconds int 0.
fn saved_wait(ms: i32) -> SavedCommand {
    record(
        WAIT,
        DataArrays::from(Lists {
            ints: vec![ms],
            ..Lists::default()
        }),
    )
}

fn of(kind: i32) -> CommandData {
    CommandData {
        kind,
        ..CommandData::default()
    }
}

/// A sub-action record of `kind` with its time spent and its length.
fn sub(kind: u32, elapsed_ms: i32, length_ms: i32) -> Subaction {
    Subaction {
        kind,
        elapsed_ms,
        length_ms,
        ..Subaction::default()
    }
}

/// A list saved and read back.
fn saved_and_read(command: &CommandData, entries: Vec<Entry>) -> Vec<Entry> {
    loaded(command, SubActionList::of(entries).saved(command))
}

/// When a saved queue is loaded, the owner shall have its commands in their saved order with their type, static and
/// player-issued words and bag, under new sequence numbers, the signal set, none started. [CCObject::SaveToStruct
/// 0x00697EE0 (0x00698245..0x006982AB, the blank action queue 0x006982F1), Command::Write 0x007439C0, Command::Read
/// 0x00744DF0 (no SetSequence, no +8)]
#[test]
fn a_saved_queue_comes_back_in_order_under_new_sequence_numbers() {
    let (mut s, c) = alone();
    let wait = s.wait(c, 2.5);
    let turn = s.cmd(c, COMMAND_TURN, &[F(30.0)]).remove(0);
    s.add(c, &wait, 0, 1, 0);
    s.add(c, &turn, 0, 0, 0);
    assert!(queue_player_command(
        &mut s.functions().game,
        c,
        CommandData {
            kind: WAIT,
            ints: vec![7500],
            silent: true,
            ..CommandData::default()
        },
        false,
    ));
    s.queued();
    let before: Vec<CommandData> = s.w.orders(c).unwrap().commands.iter().cloned().collect();
    let (queue, current, subs) = s.w.saved_commands(c, &|_, _| None);
    assert!(
        current.is_none() && subs.is_none(),
        "none under way: a blank action queue"
    );
    let (mut loaded, d) = alone();
    loaded.w.load_commands(d, None, &queue, None);
    let after: Vec<CommandData> = loaded.w.orders(d).unwrap().commands.iter().cloned().collect();
    assert_eq!(after.len(), 3);
    for (a, b) in after.iter().zip(&before) {
        assert_eq!(
            (a.kind, a.is_static, a.player_issued, &a.floats, &a.ints),
            (b.kind, b.is_static, b.player_issued, &b.floats, &b.ints)
        );
        assert!(!a.silent, "the signal word is 1 after a load");
    }
    let ids: std::collections::BTreeSet<u64> = after.iter().map(|a| a.id).collect();
    assert_eq!(ids.len(), 3, "each has a sequence number of its own");
    assert_eq!(loaded.waiting(d), [WAIT, TURN, WAIT]);
    assert_eq!(loaded.current(d), 0, "no start handler runs in the load");
    loaded.frame(FRAME_MS);
    assert_eq!(
        (loaded.current(d), loaded.waiting(d)),
        (WAIT, vec![TURN, WAIT]),
        "the front starts at the next step"
    );
    // Loaded back into the same world, each command has a number it did not have.
    s.w.load_commands(c, None, &queue, None);
    let again = &s.w.orders(c).unwrap().commands;
    assert_eq!(again.len(), 3);
    assert!(
        again
            .iter()
            .all(|a| a.id != 0 && before.iter().all(|old| old.id != a.id)),
        "new sequence numbers"
    );
}

/// QueueMoveToLocation stores delay in int 0 and run in flag 1 (0x0069EFC8, 0x0069EF8D).
/// A save before MoveToLocationStart must feed that same delay to the wait at 0x007456B5.
#[test]
fn queued_group_move_delay_survives_save_restore_independently_of_run() {
    for (delay, run) in [(300, false), (0, true), (150, true)] {
        let (mut s, c) = alone();
        let spot = at([12.0, 3.0, 0.0], 0.0);
        crate::game::party::follow::issue_move(&mut s.functions().game, c, spot, run, true, delay);
        let (queue, current, steps) = s.w.saved_commands(c, &|_, _| None);
        assert!(current.is_none() && steps.is_none());
        assert_eq!(queue[0].data.ints(), &[delay]);
        let (mut loaded, d) = alone();
        loaded.w.load_commands(d, None, &queue, None);
        let command = &loaded.w.orders(d).unwrap().commands[0];
        assert_eq!(command.get_integer(0), delay);
        assert_eq!(crate::game::performing::run_flag(command), run);
        let list = started(&loaded.w, &crate::game::NoTables, d, command);
        assert!(matches!(list[0].action, SubAction::Wait { ms } if ms == delay));
    }
}

/// When a load reads a command's record, it shall take its type, its static byte, its player-issued word (0 for a
/// record without the field) and its data block whole or none, and set its signal. [Command::Read 0x00744DF0 (SetType
/// 0x00744E3E, +0xC 0x00744E62, HasField 0x00744E65, field 0x4156 0x00744E6C, CDataArrays::ReadFromSave 0x00744F97)]
#[test]
fn a_load_takes_a_commands_type_words_and_block_as_saved() {
    let block = DataArrays::from(Lists {
        ints: vec![3, -7],
        floats: vec![0.5],
        flags: vec![0, 1],
        objects: vec![4, 9],
        strings: vec!["a".into(), "b".into()],
        vectors: Vec::new(),
        ..Lists::default()
    });
    // (case, the record, the type, static, the player's)
    #[rustfmt::skip]
    let cases = [
        ("a Wait", record(WAIT, DataArrays::default()), WAIT, false, false),
        ("a UseObject", record(USE_OBJECT, DataArrays::default()), USE_OBJECT, false, false),
        ("a StartConversation", record(START_CONVERSATION, DataArrays::default()), START_CONVERSATION, false, false),
        ("a Sheathing", record(SHEATHING, DataArrays::default()), SHEATHING, false, false),
        ("a static one", SavedCommand { is_static: true, ..record(USE_OBJECT, DataArrays::default()) }, USE_OBJECT,
            true, false),
        ("the player's", SavedCommand { player_issued: true, ..record(WAIT, DataArrays::default()) }, WAIT, false,
            true),
    ];
    for (case, saved, kind, is_static, player) in cases {
        let c = CommandData::from_saved(&saved);
        assert_eq!(
            (c.kind, c.is_static, c.player_issued, c.silent),
            (kind, is_static, player, false),
            "{case}"
        );
    }
    // The block whole, and none for a record with none.
    let c = CommandData::from_saved(&record(USE_OBJECT, block));
    assert_eq!((c.ints, c.floats, c.flags), (vec![3, -7], vec![0.5], vec![false, true]));
    assert_eq!(
        (c.objects, c.strings),
        (vec![4, 9], vec!["a".to_string(), "b".to_string()])
    );
    let bare = CommandData::from_saved(&record(USE_OBJECT, DataArrays::default()));
    assert!(bare.ints.is_empty() && bare.floats.is_empty() && bare.flags.is_empty());
    assert!(bare.objects.is_empty() && bare.strings.is_empty() && bare.vectors.is_empty());
    // Written by Paragon: the player's word is the record's own field, no data flag; a silent command loads with its
    // signal set.
    let order = CommandData {
        kind: WAIT,
        ints: vec![1000],
        player_issued: true,
        ..CommandData::default()
    };
    let saved = order.to_saved();
    assert!(saved.player_issued && saved.data.flags().is_empty());
    assert!(round_trip(order).player_issued);
    let quiet = CommandData {
        kind: SHEATHING,
        ints: vec![1, 1500],
        silent: true,
        ..CommandData::default()
    };
    assert!(!round_trip(quiet).silent);
}

/// When a save writes a Wait, it shall write its time as int 0 in whole milliseconds and no float, and a load shall
/// read int 0 back as it is. [Command::Write 0x007439C0; CommandWait 0x0066FDB0 keeps milliseconds]
#[test]
fn a_saved_wait_holds_its_whole_milliseconds() {
    let wait = CommandData {
        kind: WAIT,
        ints: vec![1500],
        ..CommandData::default()
    };
    let saved = wait.to_saved();
    assert_eq!(saved.data.ints(), [1500]);
    assert!(saved.data.floats().is_empty());
    assert_eq!(round_trip(wait.clone()), wait);
    // A save of the original: a hero's Wait with int 0 = 1000.
    assert_eq!(CommandData::from_saved(&saved_wait(1000)).ints, [1000]);
}

/// When a save writes a PlayAnimation, it shall write the exe's layout (the row at int 0, the loops at 2, the blend
/// code at 7), and a load shall read that layout back as the script's ints. [PlayAnimationStart 0x00744870's ints 0, 2,
/// 4, 5, 7 and flag 4; Command::Write 0x007439C0]
#[test]
fn a_saved_animation_holds_the_exes_layout() {
    // A creature of a real save plays animation 800, 15 loops, play next off, blend on.
    let original = record(
        PLAY_ANIMATION,
        DataArrays::from(Lists {
            ints: vec![800, 0, 15, 0, 0, 0, 0, 0],
            flags: vec![0, 0, 0, 0, 1],
            ..Lists::default()
        }),
    );
    assert_eq!(CommandData::from_saved(&original).ints, [800, 15, 1, 1]);
    let played = CommandData {
        kind: PLAY_ANIMATION,
        ints: vec![640, -1, 0, 0],
        ..CommandData::default()
    };
    let saved = played.to_saved();
    assert_eq!(
        (saved.data.ints()[0], saved.data.ints()[2], saved.data.ints()[7]),
        (640, -1, 2)
    );
    assert_eq!(round_trip(played.clone()).ints, played.ints);
}

/// When a play's record is written before its first run, it shall hold the command's row, loops, next, lead and blend
/// where the play's handler reads them, its flag 0 clear. [PlayAnimationStart 0x00744870 (0x007448E5..0x0074496A), the
/// idle twitch's lead `SetInteger(5, 0x190)` 0x006AB890]
#[test]
fn a_new_plays_record_holds_the_commands_loops_next_lead_and_blend() {
    let written = |c: &CommandData| {
        let mut r = Subaction::default();
        PlayingAnimation::new(c).encode_play(&mut r.data);
        r
    };
    let twitch = crate::animation::idle_twitch::queued_commands(false, 640).remove(0);
    let r = written(&twitch);
    assert_eq!(r.data.ints(), [640, 0, -1, 0, 0, 400, 0, 0]);
    assert!(!r.data.is_flag_set(0) && r.data.is_flag_set(4), "not set up, play next");
    let block = CommandData {
        kind: PLAY_ANIMATION,
        ints: block_ints(181, 1, BLOCK_BLEND_FOLLOW_ON),
        ..CommandData::default()
    };
    assert_eq!(
        written(&block).data.ints(),
        [181, 0, 0, 0, 0, 0, 0, BLOCK_BLEND_FOLLOW_ON]
    );
    let mut instant = block;
    instant.set_int(3, 0);
    assert_eq!(instant.to_saved().data.ints(), [181, 1, 0, 0, 0, 0, 0, 2]);
    assert_eq!(written(&instant).data.ints(), [181, 0, 0, 0, 0, 0, 0, 2]);

    let script = |blend_in: i32| CommandData {
        kind: PLAY_ANIMATION,
        ints: vec![5, 3, 0, blend_in],
        ..CommandData::default()
    };
    let mut default_blend = script(0);
    default_blend.ints.truncate(3);
    assert_eq!(default_blend.to_saved().data.ints(), [5, 0, 3, 0, 0, 0, 0, 0]);
    assert_eq!(written(&default_blend).data.ints(), [5, 0, 3, 0, 0, 0, 0, 0]);
    // (case, the script's blend in, the record's ints)
    let cases = [
        ("a blend in", 1, [5, 0, 3, 0, 0, 0, 0, 0]),
        ("no blend in", 0, [5, 0, 3, 0, 0, 0, 0, 2]),
    ];
    for (case, blend_in, ints) in cases {
        assert_eq!(written(&script(blend_in)).data.ints(), ints, "{case}");
    }
}

/// When a save writes a move, a jump or a walk through places, it shall write each place's position and orientation
/// vector raw (a jump's area as object 0), and a load give back the same bits. [COMMANDMOVETOLOCATION SetVector(1)
/// 0x0066F1D2, 0x00670010, CDataArrays::WriteToSave 0x00A5AA60, ReadFromSave 0x00A5BAD0, Vector3::FromAngle 0x004EAE30]
#[test]
fn a_saved_moves_places_come_back_as_written() {
    // A tilted orientation vector that is not unit, which a facing could not carry, for each command with a place.
    const TILTED: Vec3 = Vec3::new(0.6, 0.0, 1.6);

    // A move with its run and deactivate flags.
    let mut flags = vec![false; 11];
    flags[1] = true;
    flags[10] = true;
    let go = CommandData {
        kind: MOVE_TO_LOCATION,
        flags,
        vectors: at([1.0, 2.0, 3.0], 90.0).command_vectors(),
        ..CommandData::default()
    };
    let back = round_trip(go.clone());
    assert_eq!((&back.ints, &back.flags), (&go.ints, &go.flags));
    let l = back.location().expect("a place");
    assert_eq!(l.position.to_array(), [1.0, 2.0, 3.0]);
    assert!((l.facing - 90.0).abs() < 1e-3);
    // A facing is written as its direction, and a second save writes the same bits.
    let first = go.to_saved();
    assert_eq!(
        first.data.vectors(),
        vec![Vec3::new(1.0, 2.0, 3.0), Vec3::from_angle(90.0)]
    );
    assert_eq!(CommandData::from_saved(&first).to_saved(), first);
    // A jump: its area is its object 0 in the save.
    let jump = CommandData {
        kind: JUMP_TO_LOCATION,
        objects: vec![AREA],
        vectors: at([4.0, 5.0, 6.0], -45.0).command_vectors(),
        ..CommandData::default()
    };
    assert_eq!(jump.to_saved().data.objects(), [AREA]);
    assert_eq!(round_trip(jump).object(0), AREA);
    // A walk through places: seven vectors, its places back as they were.
    let points = CommandData {
        kind: MOVE_TO_POINTS,
        ints: vec![0, 0, 0, 0, 2, 0, 0],
        vectors: crate::game::commands::points_vectors([Vec3::new(1.0, 1.0, 0.0), Vec3::new(2.0, 2.0, 0.0)]),
        flags: vec![false; 16],
        ..CommandData::default()
    };
    assert_eq!(points.to_saved().data.vectors().len(), 7);
    assert_eq!(round_trip(points.clone()).points(), points.points());
    let position = Vec3::new(1.0, 2.0, 3.0);
    for kind in [MOVE_TO_LOCATION, FLY, JUMP_TO_LOCATION] {
        let original = record(
            kind,
            DataArrays::from(Lists {
                objects: vec![AREA],
                vectors: vec![position, TILTED],
                ..Lists::default()
            }),
        );
        let c = CommandData::from_saved(&original);
        let l = c.location().expect("a place");
        assert_eq!((l.orientation, l.vector()), (Some(TILTED), TILTED), "kind {kind}");
        // Its facing is the vector's as GetFacingFromLocation (0x0065B630) reads it.
        assert_eq!(l.facing, TILTED.normalized().to_angle(), "kind {kind}");
        assert_eq!(c.to_saved().data.vectors(), vec![position, TILTED], "kind {kind}");
    }
    // One straight up is kept, and is a turn (TurnToward 0x007A51F0 measures it in 3-D).
    let up = record(
        MOVE_TO_LOCATION,
        DataArrays::from(Lists {
            vectors: vec![position, Vec3::Z],
            ..Lists::default()
        }),
    );
    let c = CommandData::from_saved(&up);
    assert_eq!(c.location().and_then(|l| l.turn()), Some(Vec3::Z));
    assert_eq!(c.to_saved().data.vectors(), vec![position, Vec3::Z]);
}

/// If a saved move holds no orientation vector, then the load shall give it none and no turn, and a save write its one
/// vector again. [real saves: a party member's move with vector 0 alone; QueueMoveToLocation 0x0069EF30]
#[test]
fn a_saved_move_with_no_orientation_keeps_none_and_does_not_turn() {
    let original = record(
        MOVE_TO_LOCATION,
        DataArrays::from(Lists {
            ints: vec![0],
            floats: vec![1e-6],
            flags: vec![0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1],
            vectors: vec![Vec3::new(16.25, 233.3, 31.0)],
            ..Lists::default()
        }),
    );
    let c = CommandData::from_saved(&original);
    assert_eq!(c.vectors, [Vec3::new(16.25, 233.3, 31.0)]);
    assert_eq!(c.location().and_then(|l| l.turn()), None);
    assert_eq!(c.to_saved().data.vectors(), vec![Vec3::new(16.25, 233.3, 31.0)]);
    assert!(c.flag(FLAG_RUN) && c.flag(12));
}

/// When a save writes any other command, a load shall give back its type, ints, objects, strings, static word and flags
/// as written, and its floats within 0.001. [Command::Write 0x007439C0, Command::Read 0x00744DF0]
#[test]
fn every_other_command_comes_back_as_it_was_saved() {
    #[rustfmt::skip]
    let cases = [
        ("a turn", crate::game::commands::command_turn(120.0)),
        ("an attack", CommandData { kind: ATTACK, ints: vec![2], objects: vec![9], ..CommandData::default() }),
        (
            "a use of an ability",
            CommandData {
                kind: USE_ABILITY,
                ints: vec![30001],
                floats: vec![-1.0],
                vectors: vec![Vec3::new(1.0, 2.0, 3.0)],
                objects: vec![5],
                strings: vec!["tag".into()],
                ..CommandData::default()
            },
        ),
        (
            "a move to an object",
            CommandData {
                kind: MOVE_TO_OBJECT,
                floats: vec![2.0, 1.0],
                objects: vec![4],
                flags: vec![false, true, false, false, false, true],
                ..CommandData::default()
            },
        ),
        ("a use of an object",
            CommandData { kind: USE_OBJECT, ints: vec![3], objects: vec![4], ..CommandData::default() }),
        (
            "a conversation",
            CommandData {
                kind: START_CONVERSATION,
                objects: vec![4],
                strings: vec!["dlg".into()],
                ..CommandData::default()
            },
        ),
        ("a Sheathing", CommandData { kind: SHEATHING, ints: vec![1, 1500], ..CommandData::default() }),
        (
            "a flight, static",
            CommandData {
                kind: FLY,
                flags: vec![false],
                is_static: true,
                vectors: at([1.0, 0.0, 0.0], 10.0).command_vectors(),
                ..CommandData::default()
            },
        ),
    ];
    for (case, c) in cases {
        let back = round_trip(c.clone());
        assert_eq!(back.kind, c.kind, "{case}");
        assert_eq!(
            (&back.ints, &back.objects, &back.strings, &back.vectors),
            (&c.ints, &c.objects, &c.strings, &c.vectors),
            "{case}"
        );
        assert_eq!((back.is_static, &back.flags), (c.is_static, &c.flags), "{case}");
        assert_eq!(back.floats.len(), c.floats.len(), "{case}");
        for (a, b) in back.floats.iter().zip(&c.floats) {
            assert!((a - b).abs() < 1e-3, "{case}: {:?} and {:?}", back.floats, c.floats);
        }
    }
}

/// When a save holds a command under way with its list, the load shall make it current at once, the queue behind it,
/// each step as saved in order (type, byte, times), no start run. [CurrentActionQueue::Read 0x00747100 (Command::Read
/// 0x0074716B, push_back 0x00747209), SubAction::Read 0x00744FC0 (field 0x415C SETNZ 0x00745024, 0x415E, 0x4160)]
#[test]
fn a_saved_command_under_way_comes_back_under_way_with_its_list() {
    let mut world = World::default();
    let hero = world.hero();
    world.load_commands(
        hero,
        Some(&saved_wait(900)),
        &[saved_wait(100)],
        Some(vec![sub(SUBACTION_WAIT, 200, 900)]),
    );
    let o = world.orders(hero).unwrap();
    assert_eq!(
        o.current.as_ref().map(|c| (c.kind, c.ints.clone())),
        Some((WAIT, vec![900])),
        "under way"
    );
    assert_eq!(
        o.commands.iter().map(|c| c.ints.clone()).collect::<Vec<_>>(),
        [vec![100]],
        "the queue behind it"
    );
    let ids: Vec<u64> = o.current.iter().chain(&o.commands).map(|c| c.id).collect();
    assert!(ids.iter().all(|&i| i != 0) && ids[0] != ids[1], "new sequence numbers");
    assert!(!world.finished(hero), "nothing marks it finished");
    // Each step's byte and times as saved, none rebased, a negative one included: (byte, time spent, length).
    let cases = [(true, 7, 0), (false, -3, 900), (true, 1200, 3000)];
    for (flag, elapsed_ms, length_ms) in cases {
        let mut world = World::default();
        let hero = world.hero();
        let saved = Subaction {
            flag,
            data: Lists {
                ints: vec![3000],
                ..Lists::default()
            }
            .into(),
            ..sub(SUBACTION_WAIT, elapsed_ms, length_ms)
        };
        world.load_commands(hero, Some(&saved_wait(3000)), &[], Some(vec![saved]));
        let e = &world.orders(hero).unwrap().sub_actions.entries()[0];
        assert_eq!(
            (e.uninterruptible, e.spent_ms, e.length_ms),
            (flag, elapsed_ms, length_ms),
            "{flag} {elapsed_ms}"
        );
    }
    // Every step, in the list's order; and written back out as it came.
    let animation = record(PLAY_ANIMATION, DataArrays::default());
    let mut world = World::default();
    let hero = world.hero();
    let list = [36, 37, 42].map(|kind| sub(kind, 0, 500)).to_vec();
    world.load_commands(hero, Some(&animation), &[], Some(list));
    let numbers: Vec<u32> = world
        .orders(hero)
        .unwrap()
        .sub_actions
        .entries()
        .iter()
        .map(|e| e.action.number())
        .collect();
    assert_eq!(numbers, [36, 37, 42]);
    let mut fresh = World::default();
    let hero = fresh.hero();
    fresh.load_commands(hero, Some(&animation), &[], Some(vec![sub(42, 0, 500)]));
    let (_, current, subs) = fresh.saved_commands(hero, &|_, _| None);
    assert_eq!(current.map(|c| c.kind), Some(PLAY_ANIMATION as u8));
    assert_eq!(subs.map(|l| (l[0].kind, l[0].length_ms)), Some((42, 500)));
}

/// When a save is made of a wait under way and loaded, the wait shall go on for what was left of it and end with
/// success after the owner's timer steps reach it. [SubAction::Write 0x00743C70 (time spent and length),
/// CurrentActionQueue::Read 0x00747100, RunCurrentCommand 0x0073CB60]
#[test]
fn a_wait_saved_under_way_goes_on_for_what_was_left_of_it() {
    let (mut s, c) = alone();
    let wait = s.wait(c, 1.0);
    s.give(c, &wait);
    s.frame(100.0);
    s.frame(300.0);
    s.frame(300.0);
    let (queue, current, subs) = s.w.saved_commands(c, &|_, _| None);
    let subs = subs.expect("the list of the command under way");
    assert!(queue.is_empty());
    let written: Vec<(u32, i32, i32)> = subs.iter().map(|s| (s.kind, s.elapsed_ms, s.length_ms)).collect();
    assert_eq!(written, [(SUBACTION_WAIT, 600, 1000)]);
    let (mut back_in, d) = alone();
    back_in.w.load_commands(d, current.as_ref(), &queue, Some(subs));
    assert_eq!(back_in.current(d), WAIT, "current at once, with no step");
    // 400 ms are left: two steps of 100 and 300 ms reach them at most, and the end comes at a step after.
    back_in.frame(100.0);
    back_in.frame(300.0);
    assert!(back_in.completes(d).is_empty(), "not ended within two steps");
    back_in.frame(100.0);
    back_in.frame(100.0);
    assert_eq!(back_in.completes(d), [(WAIT, SUCCESSFUL)]);
    // A wait saved before its first run (untimed, its int 0 the milliseconds) comes back untimed with all of them;
    // one saved mid-way comes back with its time spent and length.
    let wait = CommandData {
        kind: WAIT,
        ints: vec![2000],
        ..CommandData::default()
    };
    let back = loaded(
        &wait,
        vec![Subaction {
            data: Lists {
                ints: vec![3000],
                ..Lists::default()
            }
            .into(),
            ..sub(SUBACTION_WAIT, 0, 0)
        }],
    );
    assert!(matches!(back[0].action, SubAction::Wait { ms: 3000 }));
    assert_eq!(back[0].length_ms, 0, "untimed until its first run");
    let mut steps = started(&World::default(), &crate::game::NoTables, 0, &wait);
    steps[0].length_ms = 2000;
    steps[0].spent_ms = 500;
    let back = saved_and_read(&wait, steps);
    let [front] = &back[..] else {
        panic!("one wait: {back:?}")
    };
    assert_eq!(
        (front.spent_ms, front.length_ms, front.remaining_ms()),
        (500, 2000, 1500)
    );
    assert!(!front.uninterruptible, "a wait gives way to a soft clear");
}

/// If a save holds a command under way with no sub-action list, then the load shall make it the command under way with
/// an empty list, so that the owner's next step ends it with success. [CurrentActionQueue::Read 0x00747100 (the list
/// read apart, 0x00747183, 0x00747199), StepCommands 0x0073D360]
#[test]
fn a_saved_command_under_way_with_no_list_ends_at_the_next_step() {
    let animation = record(
        PLAY_ANIMATION,
        DataArrays::from(Lists {
            ints: vec![800, 0, 15, 0, 0, 0, 0, 0],
            flags: vec![0, 0, 0, 0, 1],
            ..Lists::default()
        }),
    );
    for (case, current) in [("a wait", saved_wait(500)), ("an animation", animation)] {
        let (mut s, c) = alone();
        s.w.load_commands(c, Some(&current), &[saved_wait(1000), saved_wait(2000)], None);
        let o = s.w.orders(c).unwrap();
        assert_eq!(
            o.current.as_ref().map(|q| q.kind as u8),
            Some(current.kind),
            "{case}: under way"
        );
        assert_eq!(o.commands.len(), 2, "{case}: not queued again");
        assert!(s.w.finished(c), "{case}: its list is empty");
        // Written back out: the command under way with its empty list, the queue behind it.
        let (queued, written, subs) = s.w.saved_commands(c, &|_, _| None);
        let written = (queued.len(), written.map(|w| w.kind), subs.map(|l| l.len()));
        assert_eq!(written, (2, Some(current.kind), Some(0)), "{case}");
        s.frame(FRAME_MS);
        assert_eq!(s.completes(c), [(i32::from(current.kind), SUCCESSFUL)], "{case}");
    }
}

/// If a save holds no command under way, then the load shall make none current, the saved queue all the owner has, and
/// drop a list saved with no command. [CurrentActionQueue::Read 0x00747100 (a null reference 0x0074712C)]
#[test]
fn a_save_with_no_command_under_way_loads_none() {
    let mut world = World::default();
    let hero = world.hero();
    world.load_commands(hero, None, &[saved_wait(100), saved_wait(200)], None);
    assert!(world.orders(hero).unwrap().current.is_none());
    assert_eq!(
        world
            .orders(hero)
            .unwrap()
            .commands
            .iter()
            .map(|c| c.ints[0])
            .collect::<Vec<_>>(),
        [100, 200]
    );
    assert!(world.restore_commands(hero, None, Vec::new(), Some(vec![Subaction::default()])));
    let o = world.orders(hero).unwrap();
    assert!(
        o.current.is_none() && o.sub_actions.is_empty(),
        "a list with no command is dropped"
    );
    assert!(
        !world.restore_commands(OBJECT_INVALID, None, Vec::new(), None),
        "no object, nothing loaded"
    );
}

/// When a save writes a walk's sub-action (types 4, 14, 15, 52), it shall write its flag 0 as 0 (made if missing), the
/// live flag left set; other flags, and every other type's, are written as they are. [SubAction::Write 0x00743C70
/// (0x00743D1E..0x00743D31, SetFlag(0, 0) 0x00743D49, put back 0x00743D6A)]
#[test]
fn a_save_writes_a_walks_flag_0_clear() {
    const WALKS: [u32; 4] = [
        SUBACTION_APPROACH_POINT,
        SUBACTION_APPROACH_OBJECT,
        SUBACTION_APPROACH_MELEE,
        SUBACTION_MOVE_POINTS,
    ];
    let saved_subaction_flags = |kind, flags: &[i32]| {
        let mut record = sub(kind, 0, 0);
        record.data.set_flags(flags.to_vec());
        record.for_save().data.flags().to_vec()
    };
    for kind in WALKS {
        let live = [true, true, false, true];
        assert_eq!(
            saved_subaction_flags(kind, &live.map(i32::from)),
            [0, 1, 0, 1],
            "type {kind}"
        );
        assert_eq!(live, [true, true, false, true], "type {kind}: the live flags stay");
        assert_eq!(saved_subaction_flags(kind, &[]), [0], "type {kind}: flag 0 made");
    }
    for kind in [
        SUBACTION_WAIT,
        SUBACTION_ANIMATION,
        SUBACTION_EXECUTE_EFFECT,
        SUBACTION_PENDING,
        0,
    ] {
        assert_eq!(
            saved_subaction_flags(kind, &[true, false, true].map(i32::from)),
            [1, 0, 1],
            "type {kind}"
        );
        assert!(
            saved_subaction_flags(kind, &[]).is_empty(),
            "type {kind}: no flag added"
        );
    }
}

/// When a load reads a swing (1) or a conjure (7) saved set up, the step shall count down what was left of its length
/// (length less time spent, none below 0), and one saved before its set-up shall be set up again: an attack's swing
/// as a step that counts down, a use's conjure as the use's step a load put back, its flag 0 and time kept for its
/// first run. [SubAction::RemainingMs 0x007A1AE0 (the signed `JLE` 0x007A1AED), CurrentActionQueue::Read 0x00747100,
/// DAOLib dev/SAVES.md]
#[test]
fn a_swing_or_conjure_saved_set_up_counts_down_what_was_left() {
    let flagged = |s: Subaction| Subaction {
        data: Lists {
            flags: vec![i32::from(true)],
            ..Lists::default()
        }
        .into(),
        ..s
    };
    // (case, the command, the saved list, what is left of the list's last step: none where it is not counting down)
    #[rustfmt::skip]
    let cases: [(&str, i32, Vec<Subaction>, Option<i32>); 9] = [
        ("a swing with 300 of 1000 gone", ATTACK, vec![flagged(sub(SUBACTION_SWING, 300, 1000))], Some(700)),
        ("a conjure past its length", USE_ABILITY, vec![flagged(sub(SUBACTION_CONJURE, 2500, 2000))], Some(0)),
        ("a conjure with none gone", USE_ABILITY, vec![flagged(sub(SUBACTION_CONJURE, 0, 1500))], Some(1500)),
        ("an untimed swing", ATTACK, vec![flagged(sub(SUBACTION_SWING, 0, 0))], Some(0)),
        ("an untimed conjure with time spent", USE_ABILITY, vec![flagged(sub(SUBACTION_CONJURE, 700, 0))], Some(0)),
        ("a negative length", ATTACK, vec![flagged(sub(SUBACTION_SWING, -500, -100))], Some(0)),
        ("the swing behind a step of one tick", ATTACK,
            vec![sub(SUBACTION_PENDING, 0, 0), flagged(sub(SUBACTION_SWING, 100, 400))], Some(300)),
        ("a swing saved before its set-up", ATTACK, vec![sub(SUBACTION_SWING, 0, 0)], None),
        ("a step of one tick alone", USE_ABILITY, vec![sub(SUBACTION_PENDING, 0, 0)], None),
    ];
    for (case, kind, saved, left) in cases {
        let back = loaded(&of(kind), saved);
        let Some(last) = back.last() else {
            panic!("{case}: a step: {back:?}")
        };
        match left {
            Some(left) => {
                let counted = if kind == ATTACK {
                    matches!(last.action, SubAction::CountedDown { .. })
                } else {
                    matches!(
                        last.action,
                        SubAction::Resume {
                            kind: SUBACTION_CONJURE
                        }
                    ) && last.record.data.is_flag_set(0)
                };
                assert!(counted, "{case}");
                assert_eq!(last.remaining_ms().max(0), left, "{case}");
            }
            None => assert!(!matches!(last.action, SubAction::CountedDown { .. }), "{case}"),
        }
    }
}

/// When a load reads a walk's or a turn's saved step, a walk shall search its path again from where the owner stands
/// and a turn go on; a walk through places goes on to the place it was walking to, in its saved mode. [SubAction::Write
/// 0x00743C70 (flag 0 at 0x00743C9F), CurrentActionQueue::Read 0x00747100]
#[test]
fn a_loaded_walk_searches_again_and_a_loaded_turn_goes_on() {
    let begun = |kind: u32, command: i32| -> Option<bool> {
        let saved = Subaction {
            data: Lists {
                flags: vec![i32::from(true)],
                ..Lists::default()
            }
            .into(),
            ..sub(kind, 700, 0)
        };
        let list = loaded(&of(command), vec![saved]);
        Some(match &list.first()?.action {
            SubAction::MoveToLocation(step) => step.walk.begun,
            SubAction::ApproachMelee(step) => step.walk.begun,
            SubAction::ApproachRanged(step) => step.walk.begun,
            SubAction::Turn(turning) => turning.begun,
            _ => return None,
        })
    };
    // (case, the command, the step's type, whether it comes back begun)
    #[rustfmt::skip]
    let cases = [
        ("a walk to a place", MOVE_TO_LOCATION, SUBACTION_APPROACH_POINT, Some(false)),
        ("a walk to a use spot", MOVE_TO_OBJECT, SUBACTION_APPROACH_MELEE, Some(false)),
        ("a walk to an object", MOVE_TO_OBJECT, SUBACTION_APPROACH_OBJECT, Some(false)),
        ("a turn", TURN, 42, Some(true)),
    ];
    for (case, command, kind, expected) in cases {
        assert_eq!(begun(kind, command), expected, "{case}");
    }
    let mut through = of(MOVE_TO_POINTS);
    through.vectors = crate::game::commands::points_vectors([Vec3::ZERO; 3]);
    let points = Subaction {
        data: Lists {
            ints: vec![0, 0, 1, 0, 0, 2],
            ..Lists::default()
        }
        .into(),
        ..sub(SUBACTION_MOVE_POINTS, 0, 0)
    };
    let list = loaded(&through, vec![points]);
    let Some(SubAction::MoveToMultiLocations(walk)) = list.first().map(|e| &e.action) else {
        panic!("the walk through places comes back as its step");
    };
    assert_eq!((walk.points.walk.current, walk.points.mode), (2, 1));
}

/// When a load reads a play saved mid-way, the play shall come back set up at its animation and phase, with its loops,
/// next, lead, blend, byte, time spent and length, and make no play call again. [SubAction::Write 0x00743C70 of
/// sub-action 37, CSSubActionHandler::PlayAnimation 0x007A4390]
#[test]
fn a_play_saved_mid_way_comes_back_at_its_phase_and_time() {
    use crate::game::carry_out::PlayAddedBy;
    let play = CommandData {
        kind: PLAY_ANIMATION,
        ints: vec![5, 3, 1, 1],
        ..CommandData::default()
    };
    let saved_record = Subaction {
        data: Lists {
            ints: vec![9, 0, 3, 2, 0, 0, 0, 0],
            flags: [true, false, false, false, true, false].map(i32::from).to_vec(),
            ..Lists::default()
        }
        .into(),
        ..sub(SUBACTION_ANIMATION, 0, 0)
    };
    let playing = PlayingAnimation::decode_play(&saved_record.data);
    assert_eq!(playing.phase(), Some(2));
    let mut steps = started(&World::default(), &crate::game::NoTables, 0, &play);
    let SubAction::PlayAnimation(step) = &mut steps[0].action else {
        panic!("the play first");
    };
    step.playing = playing.clone();
    steps[0].spent_ms = 1250;
    steps[0].length_ms = 2000;
    let back = saved_and_read(&play, steps);
    let SubAction::PlayAnimation(step) = &back[0].action else {
        panic!("the play back: {back:?}");
    };
    assert_eq!((&step.playing, &step.added_by), (&playing, &PlayAddedBy::Command));
    assert_eq!((back[0].spent_ms, back[0].length_ms), (1250, 2000));
    assert!(back[0].uninterruptible, "a script's play keeps its byte");
}

/// MoveToLocationStart (0x007456DE) and MoveToObjectStart (0x0074703F) copy the command block.
/// SubAction::Write (0x00743D1E) clears only the walk's setup flag in that copy.
#[test]
fn fresh_walk_saves_keep_the_destination_facing_and_run_flag() {
    let (mut stage, actor, target) = duel();
    let mut point = of(MOVE_TO_LOCATION);
    point.vectors = vec![Vec3::new(8.0, 10.0, 0.0), -Vec3::X];
    point.set_flag(FLAG_RUN, true);
    point.set_flag(crate::game::commands::FLAG_PLAYER, true);
    let steps = started(&stage.w, &crate::game::NoTables, actor, &point);
    let saved = SubActionList::of(steps).saved(&point);
    let walk = &saved[1];
    assert_eq!(walk.kind, SUBACTION_APPROACH_POINT);
    assert_eq!(walk.data.vectors(), point.vectors);
    assert!(walk.data.is_flag_set(FLAG_RUN));
    assert!(walk.data.is_flag_set(crate::game::commands::FLAG_PLAYER));
    assert!(!walk.data.is_flag_set(0));

    let placeable = stage.w.add(ObjectType::Placeable, "p", "p", stage.area, Vec3::ZERO);
    for (target, action) in [
        (target, SUBACTION_APPROACH_OBJECT),
        (placeable, SUBACTION_APPROACH_MELEE),
    ] {
        let mut object = of(MOVE_TO_OBJECT);
        object.objects = vec![target];
        object.set_flag(FLAG_RUN, true);
        let steps = started(&stage.w, &crate::game::NoTables, actor, &object);
        let saved = SubActionList::of(steps).saved(&object);
        assert_eq!(saved[0].kind, action);
        assert_eq!(saved[0].data.objects(), [target]);
        assert!(saved[0].data.is_flag_set(FLAG_RUN));
        assert!(!saved[0].data.is_flag_set(0));
    }
}

/// When a load reads a list a start made (a move's wait, walk and turn; a drawn owner's switch and draw), it shall give
/// back the same steps in order with their times, the walk not begun, the switch uninterruptible. [MoveToLocationStart
/// 0x00745630, SwitchWeaponSetsStart 0x00743570, SubAction::Write 0x00743C70, CurrentActionQueue::Read 0x00747100]
#[test]
fn a_starts_saved_list_comes_back_as_its_steps() {
    // A move to a location saved in its delay's wait.
    let way = Vec3::Y;
    let command = CommandData {
        kind: MOVE_TO_LOCATION,
        vectors: vec![Vec3::ZERO, way],
        ..CommandData::default()
    };
    let mut world = World::default();
    let hero = world.hero();
    world.get_mut(hero).unwrap().kind = ObjectType::Creature;
    let mut steps = started(&world, &crate::game::NoTables, hero, &command);
    assert_eq!(steps[0].action.number(), SUBACTION_WAIT, "the delay's wait first");
    steps[0].action = SubAction::Wait { ms: 300 };
    steps[0].spent_ms = 120;
    steps[0].length_ms = 300;
    let back = saved_and_read(&command, steps);
    let [first, walk, turn] = &back[..] else {
        panic!("three steps: {back:?}");
    };
    assert_eq!(
        (first.action.number(), first.spent_ms, first.length_ms),
        (SUBACTION_WAIT, 120, 300)
    );
    let SubAction::MoveToLocation(walk) = &walk.action else {
        panic!("the walk second");
    };
    assert!(!walk.walk.begun);
    assert_eq!(walk.place, Some(Vec3::ZERO));
    assert_eq!(walk.mode, crate::ai::drive::creature_movement_mode(&world, hero));
    assert!(matches!(
        turn.action,
        SubAction::Turn(Turning {
            toward: Toward::Facing(v),
            begun: false,
        }) if v == way
    ));
    // A switch with the weapons drawn: the switch and the draw, both uninterruptible.
    world
        .creature_data_mut(hero)
        .combat
        .set_weapons_drawn(true, crate::game::combat::combat_data::DrawnHand::Both);
    let switch = CommandData {
        kind: SWITCH_WEAPON_SETS,
        ints: vec![1],
        ..CommandData::default()
    };
    let steps = started(&world, &crate::game::NoTables, hero, &switch);
    assert!(steps[0].uninterruptible, "the switch");
    let back = saved_and_read(&switch, steps);
    assert!(matches!(back[0].action, SubAction::SwitchWeaponSet { set: 1 }));
    assert!(matches!(
        back[1].action,
        SubAction::DrawOrSheathe {
            on: crate::game::carry_out::DrawOn::Draw,
            ..
        }
    ));
}

/// When a load reads an attack saved mid-way, it shall give back its approach (the walks' own: a ranged one's range,
/// spaces and sight from its floats and flag 7, with no run), its preparation, its turn and its blow in order, the blow
/// uninterruptible. [AttackStart 0x00742FD0, SubAction::Write 0x00743C70, CurrentActionQueue::Read 0x00747100]
#[test]
fn an_attack_saved_mid_way_comes_back_as_its_steps() {
    let ranged = AttackOrder {
        target: 7,
        ranged: Some(20.0),
        spaces: 0.8,
    };
    let melee = AttackOrder {
        ranged: None,
        spaces: 0.35,
        ..ranged
    };
    let shot = crate::game::carry_out::ApproachRanged {
        mode: 1,
        sight: true,
        ..crate::game::carry_out::ApproachRanged::new(7, (20.0, 0.8), false)
    };
    let blow = crate::game::carry_out::ApproachMelee::new(7, None, 1);
    #[rustfmt::skip]
    let steps = vec![
        Entry::giving_way(SubAction::ApproachRanged(shot)),
        Entry::giving_way(SubAction::ApproachMelee(blow)),
        Entry::giving_way(SubAction::AttackPrepare(ranged)),
        Entry::giving_way(SubAction::AttackTurn { order: melee, turning: true }),
        Entry::new(SubAction::Strike(Box::new(Strike { kind: StrikeKind::Swing, order: melee, swing: None })), true),
    ];
    let mut attack = of(ATTACK);
    attack.ints = vec![3];
    attack.floats = vec![2.5];
    let back = saved_and_read(&attack, steps);
    assert_eq!(back[2].record.data.ints(), [ATTACK, 1, 3]);
    assert_eq!(back[2].record.data.floats(), [2.5]);
    assert_eq!(back[4].record.data.ints(), [0, 0, 3]);
    let numbers: Vec<u32> = back.iter().map(|e| e.action.number()).collect();
    assert_eq!(numbers, [15, 4, 50, 39, 1]);
    assert!(matches!(&back[0].action, SubAction::ApproachRanged(a)
        if a.target == 7 && a.range == (20.0, 0.8) && a.sight && a.mode == 1 && a.walk.run == Some(false)));
    assert!(matches!(&back[1].action, SubAction::ApproachMelee(a) if a.target == 7 && a.mode == 1));
    assert!(matches!(&back[2].action, SubAction::AttackPrepare(o) if o.ranged.is_some() && o.target == 7));
    assert!(matches!(back[3].action, SubAction::AttackTurn { turning: true, .. }));
    assert!(back[4].uninterruptible);
}

/// When an attack saved on its approach is loaded, the load shall make the attack the command under way with a list.
/// [SaveToStruct 0x00697EE0 writes the action queue whole; CurrentActionQueue::Read 0x00747100]
#[test]
fn an_attack_saved_on_its_approach_is_saved_under_way_with_its_list() {
    let (mut s, c, target) = duel();
    let attack = s.cmd(c, COMMAND_ATTACK, &[O(target), I(1)]).remove(0);
    s.give(c, &attack);
    s.frames(2);
    assert_eq!(s.current(c), ATTACK);
    let (queue, current, subs) = s.w.saved_commands(c, &|_, _| None);
    assert!(queue.is_empty(), "the command under way is not a queued one");
    assert_eq!(current.map(|c| i32::from(c.kind)), Some(ATTACK));
    let steps = subs.unwrap();
    assert_eq!(steps[0].kind, SUBACTION_APPROACH_MELEE);
    assert!(steps[0].data.is_flag_set(FLAG_RUN));
    // One whose start has not run (its list empty) is saved under way with that empty list, the queue behind it.
    let mut world = World::default();
    let hero = world.hero();
    for kind in [ATTACK, WAIT] {
        world.add_command(hero, of(kind));
    }
    world.start_next(hero, &crate::game::NoTables);
    let (queue, current, subs) = world.saved_commands(hero, &|_, _| None);
    assert_eq!(current.map(|c| i32::from(c.kind)), Some(ATTACK));
    assert_eq!(subs.map(|l| l.len()), Some(0));
    assert_eq!(queue.iter().map(|c| i32::from(c.kind)).collect::<Vec<_>>(), [WAIT]);
}

#[test]
fn queued_ability_timeout_survives_save_restore() {
    use crate::game::approach::{Approach, approach_timeout};
    let (mut s, c) = alone();
    let mut command = CommandData {
        kind: USE_ABILITY,
        ints: vec![30001, 7],
        floats: vec![-1.0, 1.0, 2.0, 3.0, 4.0, 0.25],
        objects: vec![c, 9, 11],
        ..Default::default()
    };
    s.w.add_command(c, command.clone());
    let (queue, current, subs) = s.w.saved_commands(c, &|_, _| None);
    s.w.load_commands(c, current.as_ref(), &queue, subs);
    let loaded = &s.w.orders(c).unwrap().commands[0];
    for order in [&command, loaded] {
        let timeout = approach_timeout(order);
        let mut approach = Approach::new(timeout.unwrap());
        assert!(!approach.timed_out(timeout));
        approach.tick_approach_timer(250.0);
        assert!(approach.timed_out(timeout), "the approach expires at 250 ms");
    }
    assert_eq!(loaded.floats, command.floats);
    assert_eq!(loaded.objects, command.objects);
    assert_eq!(loaded.ints, command.ints);
    command.floats.clear();
    command.objects = vec![c, OBJECT_INVALID];
    let defaults = round_trip(command);
    assert_eq!(defaults.floats, [-1.0]);
    assert_eq!(defaults.objects, [c, OBJECT_INVALID]);
}

#[test]
fn audit_save_subaction_fields_survive_a_load_without_a_tick() {
    // SubAction::Read 0x00744FC0 and Write 0x00743C70 preserve these fields
    // independently. CurrentActionQueue::Read 0x00747100 does not run the step.
    let command = of(WAIT);
    let mut wait = sub(SUBACTION_WAIT, 100, 2000);
    wait.interruptable = 3;
    wait.last_ms = 90;
    wait.delay_ms = 50;
    wait.data.set_ints(vec![2000, 7]);
    let list = SubActionList::of(loaded(&command, vec![wait]));
    let out = &list.saved(&command)[0];
    assert_eq!(
        (out.interruptable, out.last_ms, out.delay_ms, out.data.ints().to_vec()),
        (3, 90, 50, vec![2000, 7])
    );
}

#[test]
fn audit_save_ability_queue_keeps_all_saved_steps() {
    // CurrentActionQueue::Read 0x00747100 appends each SubAction::Read 0x00744FC0
    // success, including the remaining steps after the first conjure.
    let command = of(USE_ABILITY);
    let mut conjure = sub(SUBACTION_CONJURE, 50, 1200);
    conjure.data.set_flags(vec![1]);
    let steps = loaded(&command, vec![conjure, sub(SUBACTION_PENDING, 0, 100)]);
    assert_eq!(steps.len(), 2);
}

#[test]
fn audit_ai_load_keeps_the_ability_steps_after_conjure() {
    // CurrentActionQueue::Read 0x00747100 appends every saved step in order.
    let mut conjure = sub(SUBACTION_CONJURE, 200, 800);
    conjure.data.set_flag(0, 1);
    let entries = loaded(
        &of(USE_ABILITY),
        vec![conjure, sub(crate::game::commands::SUBACTION_CAST, 0, 0)],
    );
    assert_eq!(entries.len(), 2);
}

#[test]
fn audit_ai_saved_wait_keeps_last_time_separate() {
    // SubAction::Write 0x00743C70 writes field 415F separately from elapsed time.
    let mut step = Entry::wait(1000);
    step.spent_ms = 300;
    let saved = SubActionList::of(vec![step]).saved(&of(WAIT));
    assert_eq!((saved[0].elapsed_ms, saved[0].last_ms), (300, 0));
}

#[test]
fn audit_ai_restoring_an_attack_does_not_run_attack_start() {
    // CurrentActionQueue::Read 0x00747100 restores the records without AttackStart 0x00742FD0's target write.
    let (mut original, attacker, enemy) = duel();
    let attack = original.cmd(attacker, COMMAND_ATTACK, &[O(enemy), I(1)]).remove(0);
    original.give(attacker, &attack);
    original.frames(2);
    let (queue, current, steps) = original.w.saved_commands(attacker, &|_, _| None);
    let mut restored = Stage::new();
    let hero = restored.w.hero();
    crate::test_support::set_health(&mut restored.w, hero, 10.0);
    restored.w.load_commands(hero, current.as_ref(), &queue, steps);
    restored.w.hold_for_game_load(Vec::new(), hero);
    let area = restored.area;
    restored
        .w
        .add_as(Some(enemy), ObjectType::Creature, "enemy", "enemy", area, Vec3::X);
    restored.w.place_party_after_load(area, |w| {
        crate::world::transition::place_party(w, area, crate::world::transition::PartyPlacing::Loaded);
    });
    assert_eq!(restored.w.creature(hero).unwrap().combat.attack_target(), None);
}

#[test]
fn audit_ai_wait_retains_script_float() {
    // CDataArrays::SetFloat 0x00A5B7D0 stores the float independently of the command's type.
    let mut wait = of(WAIT);
    wait.set_float(0, 2.25);
    assert_eq!(wait.get_float(0), 2.25);
}

#[test]
fn audit_ai_use_step_saves_the_asked_action() {
    // UseObjectStart 0x00745920 copies the command data into step 21, including UseObject 0x007A78F0's
    // integer 0. SubAction::Write 0x00743C70 serializes that copy.
    let (s, user, target) = duel();
    let mut command = of(USE_OBJECT);
    command.ints = vec![2];
    command.objects = vec![target];
    let entries = started(&s.w, &crate::game::NoTables, user, &command);
    let saved = SubActionList::of(entries).saved(&command);
    let use_step = saved.last().unwrap();
    assert_eq!(use_step.kind, 21);
    assert_eq!(use_step.data.ints(), [2]);
}

#[test]
fn audit_ai_play_retains_script_float() {
    // SetCommandFloat 0x0066EE60 and GetCommandFloat 0x0066EDB0 operate on the same untyped array.
    let mut play = of(PLAY_ANIMATION);
    play.set_float(2, 0.75);
    assert_eq!(play.get_float(2), 0.75);
}

/// CurrentActionQueue::Read (0x00747100) appends all records. Handler lookup is deferred until dispatch.
#[test]
fn an_unknown_saved_step_is_not_replaced_with_a_fresh_wait_or_sheathing() {
    for kind in [WAIT, SHEATHING] {
        let mut command = of(kind);
        command.ints = vec![450, 100];
        let mut unknown = sub(0xfeed, 40, 100);
        unknown.data.set_ints(vec![91]);
        let steps = loaded(&command, vec![unknown.clone()]);
        assert_eq!(SubActionList::of(steps).saved(&command), [unknown]);
    }
}

/// An immediate resave preserves sparse arrays, including slots that a typed step does not consume.
#[test]
fn resaving_a_loaded_queue_only_clears_walk_setup() {
    let command = of(PLAY_ANIMATION);
    let mut walk = sub(SUBACTION_APPROACH_OBJECT, 3, 40);
    walk.data.set_flags(vec![1, 3, 2]);
    walk.data.set_ints(vec![17, 19]);
    walk.data.set_floats(vec![1.0, 0.25, 36.0, 99.0]);
    let mut play = sub(SUBACTION_ANIMATION, 500, 700);
    play.data.set_flags(vec![2, 0, 0, 7]);
    play.data.set_ints(vec![9, 33, 1, 2, 0, 0, 17, 1]);
    play.data.set_floats(vec![42.0]);
    play.data.set_vectors(vec![Vec3::Z]);
    let steps = loaded(&command, vec![walk.clone(), play.clone()]);
    let list = SubActionList::of(steps);
    walk.data.set_flag(0, 0);
    assert_eq!(list.saved(&command), [walk, play]);
    assert!(list.entries()[0].record.data.is_flag_set(0));
}

#[test]
fn retargeting_a_loaded_walk_saves_the_new_goal() {
    let (mut stage, c) = alone();
    let mut point = of(MOVE_TO_LOCATION);
    point.vectors = vec![Vec3::X, Vec3::Y];
    let steps = started(&stage.w, &crate::game::NoTables, c, &point);
    let saved = SubActionList::of(steps).saved(&point);
    stage.w.restore_commands(c, Some(point), vec![], Some(saved));
    let goal = at([3.0, 4.0, 0.0], 0.0);
    crate::game::party::follow::issue_move(&mut stage.functions().game, c, goal, true, true, 300);
    let (_, current, saved) = stage.w.saved_commands(c, &|_, _| None);
    assert_eq!(current.unwrap().data.vectors(), [goal.position, Vec3::Y]);
    let steps = saved.unwrap();
    assert_eq!(steps[1].data.vectors()[0], goal.position);
    assert!(steps[1].data.is_flag_set(FLAG_RUN));
    assert_eq!(steps[1].data.ints()[0], 300);
}
