//! The combat page's requirements: a creature's threat table (`ThreatTable`, the vector at `CCCombatData` +0xC), as the
//! scripts write and read it and as the creature's update cools and sorts it.

use super::*;
use crate::game::combat::combat_data::CombatState;
use crate::game::combat::threat::{ThreatTable, threat_update};
use crate::scripting::commands::names::{
    CLEAR_ENEMY_THREAT, CLEAR_THREAT_TABLE, GET_THREAT_ENEMY, GET_THREAT_TABLE_SIZE, GET_THREAT_VALUE_BY_INDEX,
    GET_THREAT_VALUE_BY_OBJECT_ID, UPDATE_THREAT_TABLE,
};
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::properties::{BASE, MODIFIER};

/// The threat commands' short names, for the tables.
const UPDATE: u16 = UPDATE_THREAT_TABLE;
const CLEAR_ONE: u16 = CLEAR_ENEMY_THREAT;
const BY_INDEX: u16 = GET_THREAT_VALUE_BY_INDEX;
const BY_ENEMY: u16 = GET_THREAT_VALUE_BY_OBJECT_ID;

/// A table's entries: (enemy, threat, proximity).
type Entries = Vec<(u32, f32, f32)>;

/// A table written short, for the case rows: entries apart by spaces, each `enemy:threat` or `enemy:threat+proximity`,
/// the enemy an id or `none` (OBJECT_INVALID), the threat any float `f32` reads (`NaN` too).
fn entries(table: &str) -> Entries {
    let float = |s: &str| s.parse::<f32>().expect("a float");
    let entry = |e: &str| {
        let (enemy, hatred) = e.split_once(':').expect("enemy:threat");
        let enemy = if enemy == "none" {
            OBJECT_INVALID
        } else {
            enemy.parse().expect("an id")
        };
        let (threat, proximity) = hatred.split_once('+').unwrap_or((hatred, "0"));
        (enemy, float(threat), float(proximity))
    };
    table.split_whitespace().map(entry).collect()
}

/// `PROPERTY_SIMPLE_THREAT_DECREASE_RATE`, the property whose total each second adds to every threat (the update's read
/// at 0x006AB679).
const THREAT_DECREASE_RATE: i32 = 40;
/// `ThreatTable::s_proximityRange` (the float at 0x00C0CA70): the flat distance inside which an enemy is hated for
/// being close.
const PROXIMITY_RANGE: f32 = 60.0;
/// `ThreatTable::s_proximityMax` (the float at 0x00C0CA6C): what an enemy at no distance adds.
const PROXIMITY_BONUS: f32 = 100.0;

/// The proximity of an enemy `d` m away, flat, under the range, as the update works it.
fn term(d: f32) -> f32 {
    (PROXIMITY_RANGE - d) / PROXIMITY_RANGE * PROXIMITY_BONUS
}

/// `c`'s table put as `rows` (a creature's: an object of another class has no table).
fn set(w: &mut World, c: u32, rows: &[(u32, f32, f32)]) {
    *crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
        .combat
        .threat_mut() = ThreatTable::from_rows(rows);
}

/// `c`'s table as it stands; an object of another class has none.
fn table(w: &World, c: u32) -> Entries {
    w.get(c)
        .unwrap()
        .creature_data()
        .map_or_else(Entries::default, |c| c.combat.threat().rows())
}

/// A script's change to a table.
struct Change {
    case: &'static str,
    before: Entries,
    enemy: u32,
    change: f32,
    after: Entries,
}

/// A script's change to a table: the case, the table before and after in [`entries`]' notation, the enemy and its
/// change.
fn change(case: &'static str, before: &str, enemy: u32, by: f32, after: &str) -> Change {
    Change {
        case,
        before: entries(before),
        enemy,
        change: by,
        after: entries(after),
    }
}

/// The creature whose table a script changes: the case's enemies are bare ids, which the command does not check.
fn with_ids(w: &mut World) -> u32 {
    in_area(w, Vec3::ZERO)
}

/// When a script updates an enemy's threat, the threat table shall immediately move a listed enemy's threat by the
/// change or append the enemy with it, floored at 0, and sort by hatred, ties kept. [ForScript_UpdateThreatTable
/// 0x00741D80, FindEntryIndex 0x00740D70, the insertion sort 0x00741610]
#[test]
fn a_scripts_change_moves_or_lists_the_enemy_and_sorts_the_table() {
    #[rustfmt::skip]
    let cases = [
        change("a listed enemy moves by the change, its proximity kept", "1:10+7 2:1", 1, 3.0, "1:13+7 2:1"),
        change("of an enemy listed twice the later entry is changed", "1:10 1:5", 1, 2.0, "1:10 1:7"),
        change("a threat lowered below 0 is 0 (0x00741DF8)", "1:10+4 2:3", 1, -25.0, "1:0+4 2:3"),
        change("a new enemy is appended with no proximity", "1:50 2:20+5", 3, 4.0, "1:50 2:20+5 3:4"),
        change("a new enemy's negative change lists it at 0", "1:5", 2, -4.0, "1:5 2:0"),
        change("the first enemy of an empty table is its only entry", "", 7, 2.0, "7:2"),
        change("the enemy is not checked: OBJECT_INVALID is an entry", "", OBJECT_INVALID, 2.0, "none:2"),
        change("a raised enemy moves ahead (0x00741E8F, 0x00741E9A)", "1:10 2:5", 2, 6.0, "2:11 1:10"),
        change("a new enemy is sorted into place", "1:10 2:5", 3, 7.0, "1:10 3:7 2:5"),
        change("the order is by threat plus proximity", "1:10 2:5+30 3:20 4:0+1", 4, 0.0, "2:5+30 3:20 1:10 4:0+1"),
        change("equal hatreds keep their order", "1:5+5 2:10 3:1 4:0+10", 3, 0.0, "1:5+5 2:10 4:0+10 3:1"),
        change("a single entry stays as it is", "9:3+4", 9, 0.0, "9:3+4"),
        change("two script changes add up and the larger leads", "1:5 2:3", 2, 4.0, "2:7 1:5"),
        change("equal changes keep the order listed", "3:4 1:4", 2, 4.0, "3:4 1:4 2:4"),
    ];
    for Change {
        case,
        before,
        enemy,
        change,
        after,
    } in cases
    {
        let mut w = World::default();
        let c = with_ids(&mut w);
        set(&mut w, c, &before);
        call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(enemy), F(change)]);
        assert_eq!(table(&w, c), after, "{case}");
    }
}

/// If a script updates a new enemy's threat at a table of five, then the threat table shall immediately refuse it below
/// the fifth's hatred, and at six lose its last-ranked entry after the sort. [ForScript_UpdateThreatTable 0x00741D80:
/// 0x00741E13-0x00741E3A, 0x00741E9F-0x00741EAA]
#[test]
fn a_table_of_five_takes_a_sixth_only_at_the_fifths_hatred_and_keeps_six_at_most() {
    // The tables the rows start from, in [`entries`]' notation.
    const FIVE: &str = "1:50 2:40 3:30 4:20 5:2+8";
    const UNSORTED_FIVE: &str = "1:10 2:40 3:30 4:20 5:2+8";
    const SIX: &str = "1:50 2:40 3:30 4:20 5:2+8 6:1";
    const RANKED_SIX: &str = "1:60 2:50 3:40 4:30 5:20 6:10";
    const FIFTH_CLOSE: &str = "1:90 2:80 3:70 4:60 5:1+50";
    #[rustfmt::skip]
    let cases = [
        change("below the fifth's hatred: refused, the table left unsorted", UNSORTED_FIVE, 6, 9.5, UNSORTED_FIVE),
        change("at the fifth's hatred: listed sixth (0x00741E37)", FIVE, 6, 10.0, "1:50 2:40 3:30 4:20 5:2+8 6:10"),
        change("below five any newcomer is listed", "1:50 2:40 3:30 4:20", 5, 0.0, "1:50 2:40 3:30 4:20 5:0"),
        change("at six a change erases the last-ranked after the sort", SIX, 1, -100.0, "2:40 3:30 4:20 5:2+8 6:1"),
        change("at six a newcomer leads, the sixth goes", RANKED_SIX, 7, 100.0, "7:100 1:60 2:50 3:40 4:30 6:10"),
        change("at five the fifth's threat plus proximity refuses", FIFTH_CLOSE, 6, 10.0, FIFTH_CLOSE),
        change("at five a newcomer at it is listed", FIFTH_CLOSE, 6, 51.0, "1:90 2:80 3:70 4:60 5:1+50 6:51"),
        change("a newcomer ranked last stays", "1:5 2:4 3:3 4:2 5:1 6:1", 7, 0.1, "1:5 2:4 3:3 4:2 5:1 7:0.1"),
        change("at five a change erases nothing (0x00741EA2)", FIVE, 1, 1.0, "1:51 2:40 3:30 4:20 5:2+8"),
    ];
    for Change {
        case,
        before,
        enemy,
        change,
        after,
    } in cases
    {
        let mut w = World::default();
        let c = with_ids(&mut w);
        set(&mut w, c, &before);
        call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(enemy), F(change)]);
        assert_eq!(table(&w, c), after, "{case}");
    }
}

/// If a script's change to an enemy's threat is not a number, then the threat table shall immediately store it, for a
/// listed enemy, a newcomer and a sixth alike, never refused. [ForScript_UpdateThreatTable 0x00741D80: FCOM 0x00741DF8,
/// TEST AH, 5 at 0x00741E6E, the unordered FCOMPP at five]
#[test]
fn a_change_that_is_not_a_number_is_kept_and_never_refused() {
    // (case, the table before, the enemy, the table's size after)
    #[rustfmt::skip]
    let cases = [
        ("a listed enemy", entries("1:10"), 1, 1),
        ("a newcomer to an empty table", entries(""), 2, 1),
        ("a sixth", entries("1:50 2:40 3:30 4:20 5:2+8"), 6, 6),
    ];
    for (case, before, enemy, size) in cases {
        let mut w = World::default();
        let c = with_ids(&mut w);
        set(&mut w, c, &before);
        call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(enemy), F(f32::NAN)]);
        let after = table(&w, c);
        assert_eq!(after.len(), size, "{case}");
        let entry = after.iter().find(|e| e.0 == enemy).expect(case);
        assert!(entry.1.is_nan(), "{case}: {after:?}");
    }
}

/// When a script clears one enemy's threat, the threat table shall immediately erase that enemy's last entry and keep
/// the others in their order, unsorted. [ClearEnemyThreat 0x00741900, RemoveAt 0x00741840]
#[test]
fn a_scripts_clear_of_one_enemy_erases_its_entry() {
    // (case, the table before, the enemy, the table after)
    #[rustfmt::skip]
    let cases: [(&str, Entries, u32, Entries); 6] = [
        ("the enemy's entry is erased", entries("1:6 2:5+2 3:4"), 3, entries("1:6 2:5+2")),
        ("none's entry is erased as any other", entries("1:6 none:5 3:4"), OBJECT_INVALID, entries("1:6 3:4")),
        ("nothing sorts the table after", entries("1:1 2:9 3:2 4:8"), 2, entries("1:1 3:2 4:8")),
        ("of an enemy listed twice only the later goes", entries("7:5 2:4 7:3+1 9:1"), 7, entries("7:5 2:4 9:1")),
        ("an enemy not listed changes nothing (JZ at 0x00741910)", entries("1:1 2:9"), 3, entries("1:1 2:9")),
        ("an empty table stays empty", entries(""), 3, entries("")),
    ];
    for (case, before, enemy, after) in cases {
        let mut w = World::default();
        let c = with_ids(&mut w);
        set(&mut w, c, &before);
        call(&mut w, c, CLEAR_ENEMY_THREAT, &[O(c), O(enemy)]);
        assert_eq!(table(&w, c), after, "{case}");
    }
}

/// When a script clears the threat table, the threat table shall immediately hold no entry, so every index and every
/// enemy reads no enemy and a threat of 0. [ClearThreatTable 0x00673030, ThreatTable::Resize 0x00670BA0, the shared
/// entry 0x00C0CA74]
#[test]
fn a_cleared_threat_table_holds_no_entry() {
    let mut w = World::default();
    let c = in_area(&mut w, Vec3::ZERO);
    let [a, b] = [Vec3::ZERO; 2].map(|at| beside(&mut w, c, at));
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(a), F(5.0)]);
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(b), F(3.0)]);
    call(&mut w, c, CLEAR_THREAT_TABLE, &[O(c)]);
    assert_eq!(call(&mut w, c, GET_THREAT_TABLE_SIZE, &[O(c)]), [I(0)]);
    for i in [0, 1] {
        assert_eq!(
            call(&mut w, c, GET_THREAT_ENEMY, &[O(c), I(i)]),
            [O(OBJECT_INVALID)],
            "index {i}"
        );
        assert_eq!(
            call(&mut w, c, GET_THREAT_VALUE_BY_INDEX, &[O(c), I(i)]),
            [F(0.0)],
            "index {i}"
        );
    }
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_OBJECT_ID, &[O(c), O(a)]), [F(0.0)]);
    let never = beside(&mut w, c, Vec3::ZERO);
    for i in [0, 1, -1] {
        assert_eq!(
            call(&mut w, c, GET_THREAT_ENEMY, &[O(never), I(i)]),
            [O(OBJECT_INVALID)],
            "never filled, {i}"
        );
        assert_eq!(
            call(&mut w, c, GET_THREAT_VALUE_BY_INDEX, &[O(never), I(i)]),
            [F(0.0)],
            "never filled, {i}"
        );
    }
    assert_eq!(
        call(&mut w, c, GET_THREAT_VALUE_BY_OBJECT_ID, &[O(never), O(a)]),
        [F(0.0)],
        "never filled"
    );
}

/// When a script asks the table at an index, the threat table shall immediately answer that entry's enemy and threat
/// plus proximity, index 0 the most hated, and no object and 0 out of range. [GetThreatEnemy 0x00740CC0,
/// GetThreatValueByIndex 0x00740D10, GetThreatValueByObjectID 0x00740FA0; 0x00C0CA74]
#[test]
fn a_script_reads_the_table_by_index_and_by_enemy() {
    let mut w = World::default();
    let c = in_area(&mut w, Vec3::ZERO);
    let [a, b] = [Vec3::new(90.0, 0.0, 0.0); 2].map(|at| beside(&mut w, c, at));
    // (case, the index, the enemy, the hatred)
    let cases = [
        ("index 0 is the most hated", 0, b, 7.0),
        ("index 1 the next", 1, a, 5.0),
        ("an index at the end", 2, OBJECT_INVALID, 0.0),
        ("an index past the end", 5, OBJECT_INVALID, 0.0),
        ("an index far past the end", 100, OBJECT_INVALID, 0.0),
        ("a negative index, compared unsigned", -1, OBJECT_INVALID, 0.0),
        ("the least index", i32::MIN, OBJECT_INVALID, 0.0),
    ];
    set(&mut w, c, &[(b, 4.0, 3.0), (a, 5.0, 0.0)]);
    for (case, index, enemy, hatred) in cases {
        assert_eq!(
            call(&mut w, c, GET_THREAT_ENEMY, &[O(c), I(index)]),
            [O(enemy)],
            "{case}"
        );
        assert_eq!(
            call(&mut w, c, GET_THREAT_VALUE_BY_INDEX, &[O(c), I(index)]),
            [F(hatred)],
            "{case}"
        );
    }
    /// An id no object has.
    const GONE: u32 = 0x7777;
    // (case, the table, the enemy asked, its threat plus proximity)
    #[rustfmt::skip]
    let by_enemy: [(&str, Entries, u32, f32); 7] = [
        ("the enemy's entry wherever it sits", vec![(b, 4.0, 3.0), (a, 5.0, 0.0)], b, 7.0),
        ("an enemy not listed", vec![(b, 4.0, 3.0), (a, 5.0, 0.0)], c, 0.0),
        ("of an enemy listed twice, the later entry", vec![(a, 10.0, 1.0), (b, 4.0, 0.0), (a, 2.0, 0.5)], a, 2.5),
        ("the later entry, whichever is larger", vec![(a, 2.0, 0.5), (b, 4.0, 0.0), (a, 10.0, 1.0)], a, 11.0),
        ("an id no object has, matched as it is", vec![(a, 5.0, 0.0), (GONE, 3.0, 0.25)], GONE, 3.25),
        ("an entry for OBJECT_INVALID", entries("none:2"), OBJECT_INVALID, 2.0),
        ("an empty table", entries(""), a, 0.0),
    ];
    assert!(w.get(GONE).is_none(), "fixture");
    for (case, rows, enemy, hatred) in by_enemy {
        set(&mut w, c, &rows);
        assert_eq!(
            call(&mut w, c, GET_THREAT_VALUE_BY_OBJECT_ID, &[O(c), O(enemy)]),
            [F(hatred)],
            "{case}"
        );
    }
}

/// When a script asks the size of a creature's table, the threat table shall immediately answer its count of entries,
/// one per enemy listed, and 0 for anything not a creature. [GetThreatTableSize 0x0066CBA0: 0x0066CBD9, 0x0066CBEF]
#[test]
fn a_script_reads_the_tables_size() {
    let mut w = World::default();
    let c = in_area(&mut w, Vec3::ZERO);
    let [a, b] = [Vec3::ZERO; 2].map(|at| beside(&mut w, c, at));
    let p = beside(&mut w, c, Vec3::ZERO);
    w.get_mut(p).unwrap().kind = ObjectType::Placeable;
    w.get_mut(p).unwrap().creature = None;
    let size = |w: &mut World, o: u32| call(w, c, GET_THREAT_TABLE_SIZE, &[O(o)]);
    assert_eq!(size(&mut w, c), [I(0)], "never filled");
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(a), F(5.0)]);
    assert_eq!(size(&mut w, c), [I(1)], "one enemy");
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(a), F(2.0)]);
    assert_eq!(size(&mut w, c), [I(1)], "the same enemy again");
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(b), F(1.0)]);
    assert_eq!(size(&mut w, c), [I(2)], "a second enemy");
    call(&mut w, c, CLEAR_ENEMY_THREAT, &[O(c), O(a)]);
    assert_eq!(size(&mut w, c), [I(1)], "an enemy cleared");
    call(&mut w, c, CLEAR_THREAT_TABLE, &[O(c)]);
    assert_eq!(size(&mut w, c), [I(0)], "the table cleared");
    assert_eq!(size(&mut w, p), [I(0)], "a placeable");
    assert_eq!(size(&mut w, OBJECT_INVALID), [I(0)], "no object");
    assert_eq!(size(&mut w, p + 1000), [I(0)], "an id naming nothing");
}

/// A creature at the origin in combat, its decrease rate's base `rate`, holding one enemy 90 m away at threat 20: the
/// creature and the enemy.
fn in_combat(w: &mut World, rate: f32) -> (u32, u32) {
    let c = in_area(w, Vec3::ZERO);
    let e = beside(w, c, Vec3::new(90.0, 0.0, 0.0));
    let o = w.get_mut(c).unwrap();
    crate::test_support::creature_data_mut(o)
        .combat
        .set_state(CombatState::InCombat);
    w.properties_mut(c).unwrap().store(THREAT_DECREASE_RATE, BASE, rate);
    set(w, c, &[(e, 20.0, 0.0)]);
    (c, e)
}

/// `c`'s update of the threat table over `ms` frame milliseconds.
fn update(w: &mut World, c: u32, ms: f32) {
    threat_update(&mut crate::scripting::delivery::functions(w).game, c, ms);
}

/// Whenever a creature's combat state is not 0, at each of its updates the threat table shall move every threat by
/// property 40's total times the seconds, floored at 0; at state 0 nothing. [UpdateThreatTable 0x006AB620: 0x006AB62C,
/// 0x006AB679, 0x006AB68F-0x006AB6C7; UpdateAndSort 0x00741B20]
#[test]
fn threat_moves_by_the_rate_times_the_seconds_at_each_update_in_combat() {
    /// An id no object has.
    const GONE: u32 = 0x7FFF_0000;
    // (case, the rate's base, its modifier, the creature's state, dead, the update's ms, the threats before, after)
    type Case = (&'static str, f32, f32, CombatState, bool, f32, f32, f32);
    #[rustfmt::skip]
    let cases: [Case; 9] = [
        ("half a point a second", -0.5, 0.0, CombatState::InCombat, false, 1000.0, 20.0, 19.5),
        ("a frame's 16 ms at a rate of 3", 3.0, 0.0, CombatState::InCombat, false, 16.0, 20.0, 20.0 + 0.016 * 3.0),
        ("the total counts the modifier", -0.5, -1.5, CombatState::InCombat, false, 1000.0, 20.0, 18.0),
        ("a positive rate adds", 0.1, 0.0, CombatState::InCombat, false, 1000.0, 20.0, 20.0 + 0.1),
        ("floored at 0", -0.5, 0.0, CombatState::InCombat, false, 1000.0, 0.25, 0.0),
        ("at 0 it stays 0", -0.5, 0.0, CombatState::InCombat, false, 1000.0, 0.0, 0.0),
        ("a state of 2 is not 0: updated", -0.5, 0.0, CombatState::from_script(2), false, 1000.0, 20.0, 19.5),
        ("a dead creature in combat is updated", -0.5, 0.0, CombatState::InCombat, true, 1000.0, 20.0, 19.5),
        ("at state 0 the table stands", -0.5, 0.0, CombatState::Out, false, 1000.0, 20.0, 20.0),
    ];
    for (case, rate, modifier, state, dead, ms, before, after) in cases {
        let mut w = World::default();
        let (c, e) = in_combat(&mut w, rate);
        w.properties_mut(c)
            .unwrap()
            .store(THREAT_DECREASE_RATE, MODIFIER, modifier);
        let o = w.get_mut(c).unwrap();
        crate::test_support::creature_data_mut(o).combat.set_state(state);
        set(&mut w, c, &[(e, before, 0.0), (GONE, before, 0.0)]);
        if dead {
            w.set_dead_for_test(c, true);
        }
        update(&mut w, c, ms);
        let threats: Vec<f32> = table(&w, c).iter().map(|e| e.1).collect();
        assert_eq!(threats, [after, after], "{case}: an enemy, and an id no object has");
    }
}

/// If a creature holds no property 40, then at each of its updates in combat the threat table shall keep every threat
/// and still work out the proximities and sort. [UpdateThreatTable 0x006AB651-0x006AB66A]
#[test]
fn without_the_rate_property_the_threats_stand_and_the_table_is_still_sorted() {
    let mut w = World::default();
    let (c, far) = in_combat(&mut w, -0.5);
    let mut rows = crate::world::properties::definitions::Rows::new();
    rows.insert(
        1,
        crate::world::properties::definitions::Row {
            kind: crate::world::properties::property::Kind::Attribute,
            min: 0.0,
            max: 100.0,
            link: 0,
            regen: 0,
            regen_combat: 0,
        },
    );
    w.set_property_rows(rows);
    let near = beside(&mut w, c, Vec3::new(30.0, 0.0, 0.0));
    set(&mut w, c, &[(far, 20.0, 0.0), (near, 10.0, 0.0)]);
    update(&mut w, c, 1000.0);
    assert_eq!(table(&w, c), [(near, 10.0, term(30.0)), (far, 20.0, 0.0)]);
}

/// When the world's pass has given a creature its time, at its next update the threat table shall cool by the
/// creature's own milliseconds, not the frame's. [UpdateThreatTable 0x006AB68C: the timer +0x2B8's +8]
#[test]
fn the_creatures_own_milliseconds_cool_its_table() {
    let mut w = World::default();
    w.slice.set_clock(|| 0);
    let (c, e) = in_combat(&mut w, -1.0);
    let o = w.activity_mut(c).unwrap();
    o.active = true;
    o.ai_level.level = 1;
    crate::ai::ai_slice::run_pass(&mut w, 16.0, false, &mut |_, _| {});
    crate::ai::ai_slice::run_pass(&mut w, 500.0, false, &mut |_, _| {});
    update(&mut w, c, 1000.0);
    assert_eq!(table(&w, c), [(e, 19.5, 0.0)]);
}

/// Whenever a creature's combat state is not 0, at each of its updates the threat table shall set an enemy creature's
/// proximity to 100 x (60 - d) / 60 under 60 m flat, else 0. [UpdateAndSort 0x00741AC0: 0x00741B7E, 0x00741BA7,
/// 0x00741C1E-0x00741C39]
#[test]
fn an_enemy_close_by_is_hated_more() {
    // (case, the creature's place, the enemy's place or none for a placeable, the proximity after)
    #[rustfmt::skip]
    let cases = [
        ("at no distance the whole bonus", Vec3::ZERO, Some(Vec3::ZERO), PROXIMITY_BONUS),
        ("a third of the range away", Vec3::ZERO, Some(Vec3::new(-20.0, 0.0, 0.0)), term(20.0)),
        ("just inside the range", Vec3::ZERO, Some(Vec3::new(0.0, PROXIMITY_RANGE - 1.0, 0.0)), term(59.0)),
        ("at the range none (0x00741C28)", Vec3::ZERO, Some(Vec3::X * PROXIMITY_RANGE), 0.0),
        ("beyond the range none", Vec3::ZERO, Some(Vec3::new(0.0, -61.0, 0.0)), 0.0),
        ("flat: 30 m off and 50 m up is half", Vec3::ZERO, Some(Vec3::new(30.0, 0.0, 50.0)), PROXIMITY_BONUS / 2.0),
        ("from the creature's own place", Vec3::X * 60.0, Some(Vec3::X * 90.0), PROXIMITY_BONUS / 2.0),
        ("a placeable is no creature: none", Vec3::ZERO, None, 0.0),
    ];
    for (case, at, enemy_at, proximity) in cases {
        let mut w = World::default();
        let (c, _) = in_combat(&mut w, 0.0);
        w.place_mut(c).unwrap().position = at;
        let e = beside(&mut w, c, enemy_at.unwrap_or(Vec3::ZERO));
        if enemy_at.is_none() {
            w.get_mut(e).unwrap().kind = ObjectType::Placeable;
            w.get_mut(e).unwrap().creature = None;
        }
        set(&mut w, c, &[(e, 1.0, 9.0)]);
        update(&mut w, c, 1000.0);
        assert_eq!(
            table(&w, c),
            [(e, 1.0, proximity)],
            "{case}: the old proximity written over"
        );
    }
    let mut w = World::default();
    let (c, _) = in_combat(&mut w, 0.0);
    /// An id no object has.
    const GONE: u32 = 0x7FFF_0000;
    set(&mut w, c, &[(GONE, 4.0, 9.0)]);
    update(&mut w, c, 1000.0);
    assert_eq!(table(&w, c), [(GONE, 4.0, 0.0)], "an id no object has is not near");
}

/// Whenever a creature's combat state is not 0, at each of its updates the threat table shall sort its entries by the
/// new threat plus proximity, most hated first, equal hatreds in their old order. [UpdateAndSort 0x00741AC0,
/// 0x00741CDF]
#[test]
fn the_update_sorts_by_the_new_hatred_stably() {
    let mut w = World::default();
    let (c, far) = in_combat(&mut w, 0.0);
    let near = beside(&mut w, c, Vec3::new(30.0, 0.0, 0.0));
    let tie = beside(&mut w, c, Vec3::new(90.0, 0.0, 0.0));
    set(&mut w, c, &[(far, 20.0, 0.0), (tie, 20.0, 0.0), (near, 10.0, 0.0)]);
    update(&mut w, c, 1000.0);
    assert_eq!(
        table(&w, c),
        [(near, 10.0, term(30.0)), (far, 20.0, 0.0), (tie, 20.0, 0.0)]
    );
    set(&mut w, c, &[]);
    update(&mut w, c, 1000.0);
    assert!(table(&w, c).is_empty(), "an empty table stays empty");
}

/// Whenever a creature's combat state is not 0, at each update of the world's pass the threat table shall give a script
/// its entries cooled, nearer enemies raised, sorted most hated first; at state 0, as it stood. [UpdateThreatTable
/// 0x006AB620, UpdateAndSort 0x00741AC0, GetThreatValueByIndex 0x00740D10; a proximity to 1e-3]
#[test]
fn threat_cools_and_nears_at_each_update_in_combat_and_the_most_hated_is_first() {
    let mut w = World::default();
    let c = in_area(&mut w, Vec3::ZERO);
    let far = beside(&mut w, c, Vec3::new(90.0, 0.0, 0.0));
    let near = beside(&mut w, c, Vec3::new(30.0, 0.0, 5.0));
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(far), F(20.0)]);
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(near), F(10.0)]);
    w.properties_mut(c).unwrap().store(THREAT_DECREASE_RATE, BASE, -0.5);
    let pass = |w: &mut World, ms: f32| {
        crate::game::combat::threat::decay_threat(&mut crate::scripting::delivery::functions(w), ms)
    };
    pass(&mut w, 1000.0);
    assert_eq!(
        call(&mut w, c, GET_THREAT_ENEMY, &[O(c), I(0)]),
        [O(far)],
        "out of combat the table stands"
    );
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_INDEX, &[O(c), I(0)]), [F(20.0)]);
    crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
        .combat
        .set_state(CombatState::from_script(2));
    pass(&mut w, 2000.0);
    assert_eq!(
        call(&mut w, c, GET_THREAT_ENEMY, &[O(c), I(0)]),
        [O(near)],
        "the near enemy now leads"
    );
    let [F(hatred)] = call(&mut w, c, GET_THREAT_VALUE_BY_OBJECT_ID, &[O(c), O(near)])[..] else {
        panic!("one float")
    };
    assert!(
        (hatred - (9.0 + PROXIMITY_BONUS / 2.0)).abs() < 1e-3,
        "threat 10 - 1 plus half the bonus at 30 m: {hatred}"
    );
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_INDEX, &[O(c), I(1)]), [F(19.0)]);
    let before = table(&w, c);
    crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
        .profile
        .combatant = 1;
    pass(&mut w, 2000.0);
    assert_eq!(
        table(&w, c),
        before,
        "a creature whose turn runs no statue block is not updated"
    );
    crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
        .profile
        .combatant = 0;
    pass(&mut w, 100_000.0);
    assert_eq!(
        call(&mut w, c, GET_THREAT_VALUE_BY_INDEX, &[O(c), I(1)]),
        [F(0.0)],
        "never below 0"
    );
}

/// A creature with the table [(a, 5), (b, 4), (d, 3)], a holding [(c, 1.5)] and b [(c, 1.0)] as UpdateThreatTable
/// leaves them: c, a, b, d.
fn three_threats(w: &mut World) -> (u32, u32, u32, u32) {
    let c = in_area(w, Vec3::ZERO);
    let [a, b, d] = [Vec3::ZERO; 3].map(|at| beside(w, c, at));
    for (enemy, change) in [(a, 5.0), (b, 4.0), (d, 3.0)] {
        call(w, c, UPDATE_THREAT_TABLE, &[O(c), O(enemy), F(change)]);
    }
    call(w, c, UPDATE_THREAT_TABLE, &[O(a), O(c), F(1.5)]);
    call(w, c, UPDATE_THREAT_TABLE, &[O(b), O(c), F(1.0)]);
    (c, a, b, d)
}

/// A cell left beneath a command's arguments, to show what the command leaves on the stack.
const BENEATH: Value = I(7);

/// When a script runs a threat command, the script command shall immediately pop the creature, then its other arguments
/// in order, act on that creature's own table, and push its one answer or nothing. [UpdateThreatTable 0x00659EE0,
/// ClearEnemyThreat 0x00659F80, ClearThreatTable 0x00673030, GetThreatEnemy 0x0065A000, GetThreatValueByIndex
/// 0x0065A0A0, GetThreatValueByObjectID 0x0065A140]
#[test]
fn each_threat_command_pops_its_creature_first_and_pushes_its_answer() {
    let (_, c, a, b, d) = {
        let mut w = World::default();
        let (c, a, b, d) = three_threats(&mut w);
        (w, c, a, b, d)
    };
    // The two tables three_threats leaves, and what the two changes leave of c's.
    let c_table: Entries = vec![(a, 5.0, 0.0), (b, 4.0, 0.0), (d, 3.0, 0.0)];
    let a_table: Entries = vec![(c, 1.5, 0.0)];
    let a_raised: Entries = vec![(a, 6.0, 0.0), (b, 4.0, 0.0), (d, 3.0, 0.0)];
    let b_cleared: Entries = vec![(a, 5.0, 0.0), (d, 3.0, 0.0)];
    /// A threat command run on `cells` (top first): the stack it leaves and c's and a's tables after.
    struct Case {
        case: &'static str,
        command: u16,
        cells: Vec<Value>,
        stack: Vec<Value>,
        c_after: Entries,
        a_after: Entries,
    }
    let row = |case, command, cells: &[Value], stack: &[Value], c_after: &Entries, a_after: &Entries| Case {
        case,
        command,
        cells: cells.to_vec(),
        stack: stack.to_vec(),
        c_after: c_after.clone(),
        a_after: a_after.clone(),
    };
    let none = Entries::new();
    #[rustfmt::skip]
    let cases = [
        row("UpdateThreatTable", UPDATE, &[O(c), O(a), F(1.0), BENEATH], &[BENEATH], &a_raised, &a_table),
        row("ClearEnemyThreat", CLEAR_ONE, &[O(c), O(b), BENEATH], &[BENEATH], &b_cleared, &a_table),
        row("ClearThreatTable: the creature alone", CLEAR_THREAT_TABLE, &[O(a), BENEATH], &[BENEATH], &c_table, &none),
        row("GetThreatEnemy", GET_THREAT_ENEMY, &[O(c), I(1), BENEATH], &[BENEATH, O(b)], &c_table, &a_table),
        row("GetThreatEnemy reads the creature's table", GET_THREAT_ENEMY, &[O(a), I(0)], &[O(c)], &c_table, &a_table),
        row("GetThreatValueByIndex", BY_INDEX, &[O(c), I(1), BENEATH], &[BENEATH, F(4.0)], &c_table, &a_table),
        row("ByIndex of the other", BY_INDEX, &[O(a), I(0)], &[F(1.5)], &c_table, &a_table),
        row("GetThreatValueByObjectID", BY_ENEMY, &[O(c), O(b), BENEATH], &[BENEATH, F(4.0)], &c_table, &a_table),
        row("ByObjectID of the other", BY_ENEMY, &[O(b), O(c)], &[F(1.0)], &c_table, &a_table),
    ];
    for Case {
        case,
        command,
        cells,
        stack,
        c_after,
        a_after,
    } in cases
    {
        let mut w = World::default();
        three_threats(&mut w);
        let args = cells.iter().filter(|v| **v != BENEATH).count() as u8;
        assert_eq!(
            crate::test_support::call_counted(&mut w, c, command, &cells, args),
            stack,
            "{case}"
        );
        assert_eq!((table(&w, c), table(&w, a)), (c_after, a_after), "{case}");
    }
}

/// If a threat command pops a cell of the wrong type, then the script command shall immediately fail the script and
/// change no table. [UpdateThreatTable 0x00659EFC, 0x00659F23, 0x00659F3D; ClearEnemyThreat 0x00659F9C, 0x00659FC3;
/// GetThreatEnemy 0x0065A01D, 0x0065A045; GetThreatValueByIndex 0x0065A0BC, 0x0065A0E3; GetThreatValueByObjectID
/// 0x0065A15C, 0x0065A183: each -639]
#[test]
fn a_threat_command_given_a_cell_of_the_wrong_type_fails_the_script() {
    let mut w = World::default();
    let (c, a, _, _) = three_threats(&mut w);
    let before = (table(&w, c), table(&w, a));
    // (case, the command, its cells, top first)
    #[rustfmt::skip]
    let cases: [(&str, u16, Vec<Value>); 11] = [
        ("UpdateThreatTable's change an int", UPDATE, vec![O(c), O(a), I(5)]),
        ("UpdateThreatTable's enemy an int", UPDATE, vec![O(c), I(1), F(5.0)]),
        ("UpdateThreatTable's creature an int", UPDATE, vec![I(1), O(a), F(5.0)]),
        ("ClearEnemyThreat's enemy an int", CLEAR_ONE, vec![O(c), I(1)]),
        ("ClearEnemyThreat's creature an int", CLEAR_ONE, vec![I(1), O(a)]),
        ("GetThreatEnemy's index a float", GET_THREAT_ENEMY, vec![O(c), F(0.0)]),
        ("GetThreatEnemy's creature an int", GET_THREAT_ENEMY, vec![I(0), I(0)]),
        ("GetThreatValueByIndex's index a float", BY_INDEX, vec![O(c), F(0.0)]),
        ("GetThreatValueByIndex's creature an int", BY_INDEX, vec![I(0), I(0)]),
        ("GetThreatValueByObjectID's enemy an int", BY_ENEMY, vec![O(c), I(0)]),
        ("GetThreatValueByObjectID's creature an int", BY_ENEMY, vec![I(0), O(a)]),
    ];
    for (case, command, cells) in cases {
        assert!(run_script(&mut w, c, command, &cells).is_err(), "{case}");
        assert_eq!((table(&w, c), table(&w, a)), before, "{case}: the tables kept");
    }
}

/// If a threat command's object is no creature, then the script command shall immediately change no table and answer no
/// object or 0, the script going on. [GetCreatureById 0x005D58C0 at 0x00659F49, 0x00659FCF, 0x00673066, 0x0065A052,
/// 0x0065A0F5, 0x0065A195]
#[test]
fn a_threat_command_on_anything_not_a_creature_changes_and_reads_nothing() {
    let mut w = World::default();
    let (c, a, _, _) = three_threats(&mut w);
    let area = w.place(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let (c_before, p_before) = (table(&w, c), table(&w, p));
    // (case, the command, the object, its other cells, the stack after)
    #[rustfmt::skip]
    let cases: [(&str, u16, u32, Vec<Value>, Vec<Value>); 12] = [
        ("UpdateThreatTable on a placeable", UPDATE, p, vec![O(c), F(2.0)], vec![]),
        ("UpdateThreatTable on no object", UPDATE, OBJECT_INVALID, vec![O(c), F(2.0)], vec![]),
        ("ClearEnemyThreat on a placeable", CLEAR_ONE, p, vec![O(c)], vec![]),
        ("ClearEnemyThreat on no object", CLEAR_ONE, OBJECT_INVALID, vec![O(a)], vec![]),
        ("ClearThreatTable on a placeable", CLEAR_THREAT_TABLE, p, vec![], vec![]),
        ("ClearThreatTable on no object", CLEAR_THREAT_TABLE, OBJECT_INVALID, vec![], vec![]),
        ("GetThreatEnemy of a placeable", GET_THREAT_ENEMY, p, vec![I(0)], vec![O(OBJECT_INVALID)]),
        ("GetThreatEnemy of no object", GET_THREAT_ENEMY, OBJECT_INVALID, vec![I(0)], vec![O(OBJECT_INVALID)]),
        ("GetThreatValueByIndex of a placeable", BY_INDEX, p, vec![I(0)], vec![F(0.0)]),
        ("GetThreatValueByIndex of no object", BY_INDEX, OBJECT_INVALID, vec![I(0)], vec![F(0.0)]),
        ("GetThreatValueByObjectID of a placeable", BY_ENEMY, p, vec![O(c)], vec![F(0.0)]),
        ("GetThreatValueByObjectID of no object", BY_ENEMY, OBJECT_INVALID, vec![O(c)], vec![F(0.0)]),
    ];
    for (case, command, object, rest, stack) in cases {
        let cells: Vec<Value> = std::iter::once(O(object)).chain(rest).collect();
        assert_eq!(call(&mut w, c, command, &cells), stack, "{case}");
        assert_eq!(
            (table(&w, c), table(&w, p)),
            (c_before.clone(), p_before.clone()),
            "{case}: no table changed"
        );
    }
}
