//! Tests of the general and championship scoreboards.

use super::*;

/// AddGeneralScoreboardEntry(sName, nVictories, nDefeats, nFatalities, bQualified, bDead), pushed last argument first:
/// `cells` in the order the command pops them.
fn scoreboard_call(cells: [Op; 6]) -> Vec<Op> {
    let mut ops: Vec<Op> = cells.into_iter().rev().collect();
    ops.push(action(
        crate::scripting::commands::names::ADD_GENERAL_SCOREBOARD_ENTRY,
        6,
    ));
    ops.push(Op::Retn);
    ops
}

/// A general scoreboard call with every cell of its kind.
fn scoreboard_entry_call(name: &str, ints: [i32; 5]) -> Vec<Op> {
    let [v, d, f, q, x] = ints;
    scoreboard_call([s(name), int(v), int(d), int(f), int(q), int(x)])
}

/// ADDGENERALSCOREBOARDENTRY 0x00663210 pops the name (0x00663259), then the victories, the defeats and the fatalities
/// (0x0066328C, 0x006632A4, 0x006632BC), and hands them in that order to ForScript_AddGeneralScoreboardEntry
/// (0x0072D860, the pushes at 0x00663323 to 0x00663338): each lands in its own field, as given. The fourth int is the
/// qualified flag and the fifth the dead flag, each any non-zero (`SETNZ DL` at 0x00663320 over the fourth, `SETNZ CL`
/// at 0x00663319 over the fifth).
#[test]
fn add_general_scoreboard_entry_0x00663210_adds_the_name_counts_and_flags_in_pop_order() {
    let mut world = World::default();
    run_status(
        &mut world,
        scoreboard_entry_call(" Ser Blackstone ", [7, -2, 300, 0, 0]),
    )
    .unwrap();
    assert_eq!(
        world.interface().general_scoreboard,
        [ScoreboardEntry {
            name: " Ser Blackstone ".into(),
            victories: 7,
            defeats: -2,
            fatalities: 300,
            qualified: false,
            dead: false,
        }]
    );
    let mut world = World::default();
    for (q, x) in [(1, 0), (0, 1), (-1, 0), (0, 256), (0, 0), (5, -7)] {
        run_status(&mut world, scoreboard_entry_call("a", [0, 0, 0, q, x])).unwrap();
    }
    let flags: Vec<(bool, bool)> = world
        .interface()
        .general_scoreboard
        .iter()
        .map(|e| (e.qualified, e.dead))
        .collect();
    assert_eq!(
        flags,
        [
            (true, false),
            (false, true),
            (true, false),
            (false, true),
            (false, false),
            (true, true)
        ]
    );
}

/// ADDGENERALSCOREBOARDENTRY 0x00663210: ForScript_AddGeneralScoreboardEntry (0x0072D860) makes a new entry each call
/// and pushes it at the list's end (`push_back` 0x006F1340 at 0x0072D947) with no search and no cap: a name given twice
/// is two entries, the earlier ones as they were. There is no compare before the `push_back`: every call adds one entry
/// however long the list is, the entries in call order.
#[test]
fn add_general_scoreboard_entry_0x00663210_appends_without_merging_or_cap() {
    let mut world = World::default();
    run_status(&mut world, scoreboard_entry_call("first", [1, 2, 3, 1, 0])).unwrap();
    run_status(&mut world, scoreboard_entry_call("second", [4, 5, 6, 0, 1])).unwrap();
    run_status(&mut world, scoreboard_entry_call("first", [9, 9, 9, 0, 0])).unwrap();
    let board = &world.interface().general_scoreboard;
    let names: Vec<&str> = board.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["first", "second", "first"]);
    assert_eq!((board[0].victories, board[2].victories), (1, 9));
    let mut world = World::default();
    for i in 0..1000 {
        run_status(&mut world, scoreboard_entry_call("x", [i, -i, 0, 0, 0])).unwrap();
        assert_eq!(world.interface().general_scoreboard.len(), (i + 1) as usize);
    }
    let board = &world.interface().general_scoreboard;
    assert!(
        board
            .iter()
            .enumerate()
            .all(|(i, e)| e.victories == i as i32 && e.defeats == -(i as i32))
    );
}

/// ADDGENERALSCOREBOARDENTRY 0x00663210: a first cell that is no string fails the command (-639, `JNZ` at 0x00663260
/// not taken, 0x00663273) and nothing is added. A cell that is no int at any of the five int pops fails it too (-639,
/// the `JZ`s to 0x00663262 at 0x00663293, 0x006632AB, 0x006632C3, 0x006632DB and 0x006632F3), the cells before it of
/// their kind or not.
#[test]
fn add_general_scoreboard_entry_0x00663210_a_cell_of_the_wrong_kind_fails_and_adds_nothing() {
    let mut world = World::default();
    for first in [int(1), Op::Const(Value::Float(1.0)), Op::Const(Value::Object(1))] {
        let call = scoreboard_call([first, int(1), int(2), int(3), int(0), int(0)]);
        assert!(run_status(&mut world, call).is_err());
    }
    for bad in 1..6 {
        for wrong in [s("x"), Op::Const(Value::Float(2.0))] {
            let mut cells = [s("name"), int(1), int(2), int(3), int(1), int(1)];
            cells[bad] = wrong;
            assert!(run_status(&mut world, scoreboard_call(cells)).is_err(), "cell {bad}");
        }
    }
    assert!(world.interface().general_scoreboard.is_empty());
}

/// ADDGENERALSCOREBOARDENTRY 0x00663210 answers a status alone (`XOR EAX,EAX` at 0x00663351, no StackPush call): the
/// six cells are gone and what lay under them is left.
#[test]
fn add_general_scoreboard_entry_0x00663210_pushes_nothing() {
    let mut world = World::default();
    let mut ops = vec![int(42)];
    ops.extend(scoreboard_entry_call("name", [1, 2, 3, 1, 0]));
    assert_eq!(run_status(&mut world, ops).unwrap(), [Value::Int(42)]);
    assert_eq!(world.interface().general_scoreboard.len(), 1);
}

/// SetChampionshipScoreboardEntry(nId, sName, bWinner, bIsPlayer), pushed last argument first: `cells` in the order the
/// command pops them.
fn championship_call(cells: [Op; 4]) -> Vec<Op> {
    let mut ops: Vec<Op> = cells.into_iter().rev().collect();
    ops.push(action(SET_CHAMPIONSHIP_SCOREBOARD_ENTRY, 4));
    ops.push(Op::Retn);
    ops
}

/// A championship call with every cell of its kind.
fn championship_entry_call(id: i32, name: &str, winner: i32, is_player: i32) -> Vec<Op> {
    championship_call([int(id), s(name), int(winner), int(is_player)])
}

/// The championship slots that are not as the scene makes them, with their ids.
fn championship_set(world: &World) -> Vec<(usize, BracketEntry)> {
    let slots = world.interface().championship_scoreboard.iter().cloned().enumerate();
    slots.filter(|(_, e)| *e != BracketEntry::default()).collect()
}

/// SETCHAMPIONSHIPSCOREBOARDENTRY 0x00663380 pops the id (0x006633C1), the name (0x006633E6), the winner flag
/// (0x00663419) and the is-player flag (0x00663435) and hands them in that order to
/// ForScript_SetChampionshipScoreboardEntry (0x0072C210, the pushes at 0x0066346B to 0x00663476), which writes the
/// slot's three attributes (0x0072C25B, 0x0072C292, 0x0072C2C9). Each flag is any non-zero (`SETNZ DL` at 0x00663468
/// over the winner int, `SETNZ CL` at 0x00663460 over the is-player int).
#[test]
fn set_championship_scoreboard_entry_0x00663380_writes_the_slots_name_and_flags_in_pop_order() {
    let mut world = World::default();
    run_status(&mut world, championship_entry_call(4, " Ser Blackstone ", 1, 0)).unwrap();
    run_status(&mut world, championship_entry_call(9, "Hero", 0, 1)).unwrap();
    let entry = |name: &str, flag, is_player| BracketEntry {
        name: name.into(),
        flag,
        is_player,
    };
    assert_eq!(
        championship_set(&world),
        [
            (4, entry(" Ser Blackstone ", true, false)),
            (9, entry("Hero", false, true))
        ]
    );
    assert!(
        world
            .interface()
            .tournament_scoreboard
            .iter()
            .all(|e| *e == BracketEntry::default())
    );
    let mut world = World::default();
    let cases = [(1, 0), (0, 1), (-1, 0), (0, 256), (0, 0), (5, -7)];
    for (id, (winner, is_player)) in (0..).zip(cases) {
        run_status(&mut world, championship_entry_call(id, "a", winner, is_player)).unwrap();
    }
    let flags: Vec<(bool, bool)> = world.interface().championship_scoreboard[..cases.len()]
        .iter()
        .map(|e| (e.flag, e.is_player))
        .collect();
    assert_eq!(
        flags,
        [
            (true, false),
            (false, true),
            (true, false),
            (false, true),
            (false, false),
            (true, true)
        ]
    );
}

/// SETCHAMPIONSHIPSCOREBOARDENTRY 0x00663380: ForScript_SetChampionshipScoreboardEntry compares the id unsigned with
/// 0x1F (`CMP EDI,0x1F / JNC` at 0x0072C215): 0 and 30 are slots, 31, a larger id and a negative one write nothing, and
/// the command still answers 0 (0x0066348B).
#[test]
fn set_championship_scoreboard_entry_0x00663380_drops_an_id_outside_0_to_30() {
    let mut world = World::default();
    let last = i32::try_from(CHAMPIONSHIP_SLOTS).expect("a small count") - 1;
    assert_eq!(last, 30);
    for id in [0, last, last + 1, 1000, -1, i32::MIN, i32::MAX] {
        run_status(&mut world, championship_entry_call(id, &format!("n{id}"), 1, 1)).unwrap();
    }
    let set: Vec<(usize, String)> = championship_set(&world).into_iter().map(|(i, e)| (i, e.name)).collect();
    assert_eq!(set, [(0, "n0".to_owned()), (30, "n30".to_owned())]);
    assert_eq!(world.interface().championship_scoreboard.len(), CHAMPIONSHIP_SLOTS);
}

/// SETCHAMPIONSHIPSCOREBOARDENTRY 0x00663380: the slot's three attributes are set anew each call (0x0072C25B,
/// 0x0072C292, 0x0072C2C9), so a later call on an id replaces its name and both flags, an empty name and 0 flags
/// included; the other slots stay.
#[test]
fn set_championship_scoreboard_entry_0x00663380_a_later_set_replaces_the_slot_alone() {
    let mut world = World::default();
    run_status(&mut world, championship_entry_call(2, "kept", 1, 1)).unwrap();
    run_status(&mut world, championship_entry_call(3, "first", 1, 1)).unwrap();
    run_status(&mut world, championship_entry_call(3, "second", 0, 1)).unwrap();
    let board = &world.interface().championship_scoreboard;
    assert_eq!(
        (board[3].name.as_str(), board[3].flag, board[3].is_player),
        ("second", false, true)
    );
    assert_eq!(
        (board[2].name.as_str(), board[2].flag, board[2].is_player),
        ("kept", true, true)
    );
    run_status(&mut world, championship_entry_call(3, "", 0, 0)).unwrap();
    assert_eq!(world.interface().championship_scoreboard[3], BracketEntry::default());
    assert_eq!(championship_set(&world).len(), 1);
}

/// SETCHAMPIONSHIPSCOREBOARDENTRY 0x00663380: a cell of another kind at any of the four pops fails the command (-639,
/// 0x006633FC: the `JZ` at 0x006633C8, the `JNZ` at 0x006633ED not taken, the `JZ`s at 0x00663420 and 0x0066343C) and
/// no slot is written, the cells before it of their kind or not.
#[test]
fn set_championship_scoreboard_entry_0x00663380_a_cell_of_another_kind_fails_at_each_of_the_four() {
    let mut world = World::default();
    for bad in 0..4 {
        let wrongs = if bad == 1 {
            [int(7), Op::Const(Value::Float(2.0))]
        } else {
            [s("x"), Op::Const(Value::Float(2.0))]
        };
        for wrong in wrongs {
            let mut cells = [int(5), s("name"), int(1), int(1)];
            cells[bad] = wrong;
            assert!(run_status(&mut world, championship_call(cells)).is_err(), "cell {bad}");
        }
    }
    assert!(championship_set(&world).is_empty());
}

/// SETCHAMPIONSHIPSCOREBOARDENTRY 0x00663380 answers a status alone (`XOR EAX,EAX` at 0x0066348B, no StackPush call):
/// the four cells are gone and what lay under them is left, for a slot written or an id dropped.
#[test]
fn set_championship_scoreboard_entry_0x00663380_pushes_nothing() {
    let mut world = World::default();
    for id in [6, 31] {
        let mut ops = vec![int(42)];
        ops.extend(championship_entry_call(id, "name", 1, 0));
        assert_eq!(run_status(&mut world, ops).unwrap(), [Value::Int(42)]);
    }
    assert_eq!(championship_set(&world).len(), 1);
}
