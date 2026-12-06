//! The creature's requirements: its group's standing to the others (the AI master's hostility table, one
//! `HostilityRow` a group, and its save), the reaction override, and its team.

use super::*;
use crate::scripting::commands::names::{
    GET_GROUP_HOSTILITY, GET_TEAM, IS_OBJECT_HOSTILE, SET_REACTION_OVERRIDE, SET_TEAM_ID,
};

/// script.ldf's GROUP_PC, GROUP_HOSTILE and GROUP_FRIENDLY.
const GROUP_PC: i32 = 0;
const GROUP_HOSTILE: i32 = 1;
const GROUP_FRIENDLY: i32 = 2;

/// The groups whose every pair a requirement reads: 0 to 30, two negative groups and three far ones.
fn groups() -> Vec<i32> {
    let mut g: Vec<i32> = (0..=30).collect();
    g.extend([-5, -2, 40, 250]);
    g
}

/// Something a case does first: nothing, scripts' SetGroupHostility calls, or a save's rows loaded.
type Given = fn(&mut World);

fn nothing(_: &mut World) {}

/// SetGroupHostility(a, b, value) as a script calls it; what it left on the stack.
fn set_hostility(w: &mut World, a: i32, b: i32, value: i32) -> Vec<Value> {
    let hero = w.hero();
    call(w, hero, SET_GROUP_HOSTILITY, &[I(a), I(b), I(value)])
}

/// GetGroupHostility(a, b) as a script calls it; what it left on the stack.
fn hostility(w: &mut World, a: i32, b: i32) -> Vec<Value> {
    let hero = w.hero();
    call(w, hero, GET_GROUP_HOSTILITY, &[I(a), I(b)])
}

/// The pairs of [`groups`] GetGroupHostility answers 1 for, each lower first.
fn hostile_pairs(w: &mut World) -> Vec<(i32, i32)> {
    let g = groups();
    let mut out = Vec::new();
    for (i, &a) in g.iter().enumerate() {
        for &b in &g[i + 1..] {
            if hostility(w, a, b) == [I(1)] {
                out.push((a.min(b), a.max(b)));
            }
        }
    }
    out.sort_unstable();
    out
}

/// GetGroupHostility's answer for every ordered pair of [`groups`].
fn answers(w: &mut World) -> Vec<(i32, i32, Vec<Value>)> {
    let g = groups();
    let mut out = Vec::new();
    for &a in &g {
        for &b in &g {
            out.push((a, b, hostility(w, a, b)));
        }
    }
    out
}

/// The group rows a save writes (SavegameGroupList, `GroupHostility::Save` 0x0064C260): each group and the lower groups
/// its row holds.
fn saved(w: &World) -> Vec<(i32, Vec<i32>)> {
    w.saved_hostility_rows()
}

/// A save's group rows loaded (`GroupHostility::Load` 0x0064C310).
fn load(w: &mut World, rows: &[(i32, &[i32])]) {
    let rows: Vec<(i32, Vec<i32>)> = rows.iter().map(|(g, l)| (*g, l.to_vec())).collect();
    w.restore_hostility(&rows);
}

/// What rows a test expects a save to write.
fn rows_of(rows: &[(i32, &[i32])]) -> Vec<(i32, Vec<i32>)> {
    rows.iter().map(|(g, l)| (*g, l.to_vec())).collect()
}

/// A case of GetGroupHostility: what is done first, the two groups asked, the answer.
struct Ask {
    case: &'static str,
    given: Given,
    a: i32,
    b: i32,
    answer: i32,
}

/// When a script asks GetGroupHostility of two groups, the creature shall immediately answer one int: 1 if the higher
/// group's row holds the lower, else 0, whichever is given first. [GETGROUPHOSTILITY 0x0065B920: 0x0065B931,
/// 0x0065B951, 0x0065B982; ForScript_GetGroupHostility 0x0064B9A0: itself 0x0064B9AA, the higher's row
/// 0x0064B9AE-0x0064B9C2, no row 0x0064B9BC; HostilityRow::IsHostileTo 0x0064B810; FindGroupIndex 0x0064B5B0]
#[test]
fn group_hostility_answers_whether_the_higher_groups_row_holds_the_lower() {
    #[rustfmt::skip]
    let cases = [
        Ask { case: "a pair set hostile, asked as set", given: |w| _ = set_hostility(w, 12, 4, 1), a: 12, b: 4, answer: 1 },
        Ask { case: "a pair set hostile, asked the other way", given: |w| _ = set_hostility(w, 12, 4, 1), a: 4, b: 12, answer: 1 },
        Ask { case: "a pair never set", given: nothing, a: 20, b: 21, answer: 0 },
        Ask { case: "the higher group's row held for another pair", given: |w| _ = set_hostility(w, 3, 10, 1), a: 4, b: 10, answer: 0 },
        Ask { case: "group -1 with the player's", given: nothing, a: -1, b: GROUP_PC, answer: 0 },
        Ask { case: "the player's group with GROUP_FRIENDLY", given: nothing, a: GROUP_PC, b: GROUP_FRIENDLY, answer: 0 },
        Ask { case: "a group a script set hostile to itself", given: |w| _ = set_hostility(w, 5, 5, 1), a: 5, b: 5, answer: 0 },
        Ask { case: "the player's group with itself", given: nothing, a: GROUP_PC, b: GROUP_PC, answer: 0 },
        Ask { case: "GROUP_HOSTILE with itself", given: nothing, a: GROUP_HOSTILE, b: GROUP_HOSTILE, answer: 0 },
        Ask { case: "a group a loaded row lists as its own", given: |w| load(w, &[(5, &[5, 2])]), a: 5, b: 5, answer: 0 },
        Ask { case: "the other group of that row", given: |w| load(w, &[(5, &[5, 2])]), a: 2, b: 5, answer: 1 },
        Ask { case: "a loaded row's first group", given: |w| load(w, &[(10, &[7, 3, 5])]), a: 3, b: 10, answer: 1 },
        Ask { case: "a loaded row's middle group", given: |w| load(w, &[(10, &[7, 3, 5])]), a: 10, b: 5, answer: 1 },
        Ask { case: "a loaded row's last group", given: |w| load(w, &[(10, &[7, 3, 5])]), a: 7, b: 10, answer: 1 },
        Ask { case: "a group between a loaded row's", given: |w| load(w, &[(10, &[3, 5, 7])]), a: 4, b: 10, answer: 0 },
        Ask { case: "a group below a loaded row's", given: |w| load(w, &[(10, &[3, 5, 7])]), a: 2, b: 10, answer: 0 },
        Ask { case: "a group above a loaded row's", given: |w| load(w, &[(10, &[3, 5, 7])]), a: 10, b: 9, answer: 0 },
        Ask { case: "a lower group's row listing a higher one", given: |w| load(w, &[(3, &[10])]), a: 3, b: 10, answer: 0 },
        Ask { case: "the higher group with no row after a load", given: |w| load(w, &[(10, &[3])]), a: 11, b: 3, answer: 0 },
        Ask { case: "a loaded unordered list's lowest group", given: |w| load(w, &[(20, &[9, 2, 15, 4, 11, 0])]), a: 0, b: 20, answer: 1 },
        Ask { case: "a loaded unordered list's highest group", given: |w| load(w, &[(20, &[9, 2, 15, 4, 11, 0])]), a: 20, b: 15, answer: 1 },
        Ask { case: "set hostile, then not", given: |w| { set_hostility(w, 10, 3, 1); set_hostility(w, 10, 3, 0); }, a: 3, b: 10, answer: 0 },
        Ask { case: "set before a loaded row's group", given: |w| { load(w, &[(10, &[5])]); set_hostility(w, 10, 3, 1); }, a: 3, b: 10, answer: 1 },
        Ask { case: "set after a loaded row's group", given: |w| { load(w, &[(10, &[5])]); set_hostility(w, 7, 10, 1); }, a: 10, b: 7, answer: 1 },
        Ask { case: "set into a row loaded empty", given: |w| { load(w, &[(10, &[])]); set_hostility(w, 10, 3, 1); }, a: 10, b: 3, answer: 1 },
        Ask { case: "set into a row of its own", given: |w| _ = set_hostility(w, 30, 20, 1), a: 20, b: 30, answer: 1 },
        Ask { case: "a group among a row's set ones", given: |w| { for g in [8, 1, 6] { set_hostility(w, 30, g, 1); } }, a: 30, b: 7, answer: 0 },
    ];
    for case in cases {
        let (mut w, _) = world();
        (case.given)(&mut w);
        let rows = saved(&w);
        assert_eq!(hostility(&mut w, case.a, case.b), [I(case.answer)], "{}", case.case);
        assert_eq!(
            hostility(&mut w, case.a, case.b),
            [I(case.answer)],
            "{}: asked again",
            case.case
        );
        assert_eq!(saved(&w), rows, "{}: asking files no row", case.case);
    }
}

/// In a new game, the creature shall immediately answer GetGroupHostility 1 for GROUP_HOSTILE with GROUP_PC and with
/// GROUP_FRIENDLY, and 0 for every other pair. [AIMaster::InitHostilityTable 0x0064BDE0: group 0's row empty,
/// 0x0064BE4E; module_core's MODULE_LOAD sets the two pairs through ForScript_SetGroupHostility 0x0064C060]
#[test]
fn a_new_game_holds_the_module_loads_two_hostile_pairs() {
    let (mut w, _) = world();
    assert_eq!(
        hostile_pairs(&mut w),
        [(GROUP_PC, GROUP_HOSTILE), (GROUP_HOSTILE, GROUP_FRIENDLY)]
    );
}

/// A case of SetGroupHostility: what is done first, the call's groups and value, the answer after for the pair.
struct Set {
    case: &'static str,
    given: Given,
    a: i32,
    b: i32,
    value: i32,
    answer: i32,
}

/// When a script sets two different groups' hostility, the creature shall immediately answer them hostile for the value
/// 1 and not hostile for any other, asked either way round. [ForScript_SetGroupHostility 0x0064C060: the higher group's
/// row 0x0064C092-0x0064C0C9, AddHostileGroup 0x0064BC00 at 0x0064C0D3, RemoveHostileGroup 0x0064BB10 at 0x0064C0DA]
#[test]
fn setting_group_hostility_makes_the_pair_hostile_for_1_alone() {
    #[rustfmt::skip]
    let cases = [
        Set { case: "1 makes two groups hostile", given: nothing, a: 3, b: 6, value: 1, answer: 1 },
        Set { case: "the higher group given first", given: nothing, a: 9, b: 4, value: 1, answer: 1 },
        Set { case: "0 after 1", given: |w| _ = set_hostility(w, 3, 6, 1), a: 3, b: 6, value: 0, answer: 0 },
        Set { case: "2 after 1", given: |w| _ = set_hostility(w, 3, 6, 1), a: 3, b: 6, value: 2, answer: 0 },
        Set { case: "-1 after 1", given: |w| _ = set_hostility(w, 3, 6, 1), a: 3, b: 6, value: -1, answer: 0 },
        Set { case: "0 the other way round after 1", given: |w| _ = set_hostility(w, 9, 4, 1), a: 4, b: 9, value: 0, answer: 0 },
        Set { case: "0 takes the module load's pair out", given: nothing, a: GROUP_HOSTILE, b: GROUP_PC, value: 0, answer: 0 },
        Set { case: "2 takes the module load's pair out", given: nothing, a: GROUP_PC, b: GROUP_HOSTILE, value: 2, answer: 0 },
        Set { case: "-1 takes the other module load's pair out", given: nothing, a: GROUP_FRIENDLY, b: GROUP_HOSTILE, value: -1, answer: 0 },
        Set { case: "a group a load listed twice, set not hostile once", given: |w| load(w, &[(10, &[3, 3])]), a: 10, b: 3, value: 0, answer: 0 },
        Set { case: "1 on a loaded pair", given: |w| load(w, &[(10, &[3])]), a: 3, b: 10, value: 1, answer: 1 },
        Set { case: "1 again after a not-hostile set", given: |w| { load(w, &[(10, &[3])]); set_hostility(w, 10, 3, 0); }, a: 3, b: 10, value: 1, answer: 1 },
        Set { case: "1 into a row loaded empty", given: |w| load(w, &[(10, &[])]), a: 10, b: 3, value: 1, answer: 1 },
    ];
    for case in cases {
        let (mut w, _) = world();
        (case.given)(&mut w);
        assert!(
            set_hostility(&mut w, case.a, case.b, case.value).is_empty(),
            "{}: nothing pushed",
            case.case
        );
        assert_eq!(hostility(&mut w, case.a, case.b), [I(case.answer)], "{}", case.case);
        assert_eq!(
            hostility(&mut w, case.b, case.a),
            [I(case.answer)],
            "{}, the other way",
            case.case
        );
    }
}

/// A case of one pair set with others held: what is held first, the call's groups and value.
struct Other {
    case: &'static str,
    given: Given,
    a: i32,
    b: i32,
    value: i32,
}

/// When a script sets one pair's hostility, the creature shall immediately answer every other pair as before.
/// [HostilityRow::AddHostileGroup 0x0064BC00: the one insert 0x0064BCD8, a held group left at 0x0064BCDF;
/// RemoveHostileGroup 0x0064BB10: the one index removed 0x0064BB2C, a group not held 0x0064BB23-0x0064BB3A]
#[test]
fn setting_one_pairs_hostility_leaves_every_other_pair() {
    #[rustfmt::skip]
    let cases = [
        Other { case: "a middle group taken out of its row", given: |w| load(w, &[(10, &[3, 5, 7]), (20, &[5])]), a: 10, b: 5, value: 0 },
        Other { case: "a group its row does not hold set not hostile", given: |w| load(w, &[(10, &[3, 7])]), a: 10, b: 5, value: 0 },
        Other { case: "a group with no row set not hostile", given: |w| load(w, &[(10, &[3, 7])]), a: 30, b: 4, value: 0 },
        Other { case: "a group added to a row", given: |w| load(w, &[(10, &[5]), (20, &[5])]), a: 10, b: 3, value: 1 },
        Other { case: "a pair set in a new game", given: nothing, a: 10, b: 3, value: 1 },
        Other { case: "the module load's first pair taken out", given: nothing, a: GROUP_PC, b: GROUP_HOSTILE, value: 0 },
        Other { case: "the module load's second pair taken out", given: nothing, a: GROUP_FRIENDLY, b: GROUP_HOSTILE, value: 0 },
    ];
    for case in cases {
        let (mut w, _) = world();
        (case.given)(&mut w);
        let pair = |a: i32, b: i32| (a == case.a && b == case.b) || (a == case.b && b == case.a);
        let before: Vec<_> = answers(&mut w).into_iter().filter(|(a, b, _)| !pair(*a, *b)).collect();
        set_hostility(&mut w, case.a, case.b, case.value);
        let after: Vec<_> = answers(&mut w).into_iter().filter(|(a, b, _)| !pair(*a, *b)).collect();
        assert_eq!(after, before, "{}", case.case);
    }
}

/// If a script sets a group's hostility with itself, then the creature shall never answer the group hostile to itself
/// nor file a row for it. [ForScript_SetGroupHostility 0x0064C060: the return 0x0064C06B]
#[test]
fn a_group_set_with_itself_changes_nothing() {
    // (case, the group, the value)
    #[rustfmt::skip]
    let cases = [
        ("the player's group set hostile to itself", GROUP_PC, 1),
        ("a group set hostile to itself", 5, 1),
        ("a group set to 2 with itself", 5, 2),
    ];
    for (case, group, value) in cases {
        let (mut w, _) = world();
        let rows = saved(&w);
        assert!(
            set_hostility(&mut w, group, group, value).is_empty(),
            "{case}: nothing pushed"
        );
        assert_eq!(hostility(&mut w, group, group), [I(0)], "{case}");
        assert_eq!(saved(&w), rows, "{case}: no row filed");
    }
}

/// A case of a pair set to the hostility it already has: the third creature's group, the call.
struct Held {
    case: &'static str,
    other_group: i32,
    a: i32,
    b: i32,
    value: i32,
}

/// If a script sets a pair's hostility to the 0 or 1 it already answers, then the creature shall never file a row for
/// it nor tell a perceiver of either group anything at the next update. [ForScript_SetGroupHostility 0x0064C060: the
/// raw compare with GetGroupHostility 0x0064C085, the return 0x0064C087 before RefreshPerceptionForGroupChange
/// 0x0064C0DF]
#[test]
fn the_hostility_held_files_no_row_and_tells_no_one() {
    #[rustfmt::skip]
    let cases = [
        Held { case: "0 on a pair not hostile", other_group: GROUP_FRIENDLY, a: GROUP_PC, b: GROUP_FRIENDLY, value: 0 },
        Held { case: "1 on the module load's pair", other_group: GROUP_HOSTILE, a: GROUP_PC, b: GROUP_HOSTILE, value: 1 },
        Held { case: "0 on a pair of groups no creature has", other_group: GROUP_FRIENDLY, a: 4, b: 9, value: 0 },
    ];
    for case in cases {
        let (mut w, _, _, _) = three_perceiving(case.other_group);
        let rows = saved(&w);
        set_hostility(&mut w, case.a, case.b, case.value);
        frames(&mut w, &Sight::default(), &[16.0]);
        let again: Vec<_> = events(&mut w)
            .into_iter()
            .filter(|(_, kind, _, ints)| *kind == APPEAR && ints.get(2) == Some(&1))
            .collect();
        assert!(again.is_empty(), "{}: {again:?}", case.case);
        assert_eq!(saved(&w), rows, "{}: no row filed", case.case);
    }
}

/// A case of a row filed: what is done first, the call, the rows the save writes after.
struct Filed {
    case: &'static str,
    given: Given,
    a: i32,
    b: i32,
    value: i32,
    rows: &'static [(i32, &'static [i32])],
}

/// When a script sets a pair's hostility to a value it does not answer, the creature shall immediately file the pair in
/// the higher group's row, made at the first set, which every save after it lists. [ForScript_SetGroupHostility
/// 0x0064C060: 0x0064C092-0x0064C0C9; AIMaster::FindOrCreateHostilityRow 0x0064BF00: a new row 0x0064BF58, a row held
/// 0x0064BFDC]
#[test]
fn another_value_files_the_pair_in_the_higher_groups_row() {
    #[rustfmt::skip]
    let cases = [
        Filed { case: "1 files the lower group in the higher's row, none for the lower", given: nothing, a: 4, b: 9, value: 1, rows: &[(0, &[]), (1, &[0]), (2, &[1]), (9, &[4])] },
        Filed { case: "the higher group given second", given: nothing, a: 3, b: 40, value: 1, rows: &[(0, &[]), (1, &[0]), (2, &[1]), (40, &[3])] },
        Filed { case: "2 on a pair not hostile makes the row, empty", given: nothing, a: 4, b: 9, value: 2, rows: &[(0, &[]), (1, &[0]), (2, &[1]), (9, &[])] },
        Filed { case: "the row kept, empty, when the pair is set not hostile", given: |w| _ = set_hostility(w, 4, 9, 1), a: 9, b: 4, value: 0, rows: &[(0, &[]), (1, &[0]), (2, &[1]), (9, &[])] },
        Filed { case: "the module load's pair set not hostile", given: |w| _ = set_hostility(w, 4, 9, 1), a: GROUP_HOSTILE, b: GROUP_PC, value: 0, rows: &[(0, &[]), (1, &[]), (2, &[1]), (9, &[4])] },
        Filed { case: "a second pair joins the group's one row", given: |w| { set_hostility(w, 10, 3, 1); set_hostility(w, 5, 10, 1); }, a: 10, b: 7, value: 0, rows: &[(0, &[]), (1, &[0]), (2, &[1]), (10, &[3, 5])] },
    ];
    for case in cases {
        let (mut w, _) = world();
        (case.given)(&mut w);
        set_hostility(&mut w, case.a, case.b, case.value);
        assert_eq!(saved(&w), rows_of(case.rows), "{}", case.case);
    }
}

/// A case of the rows a save writes: what is done first, the rows.
struct Saved {
    case: &'static str,
    given: Given,
    rows: &'static [(i32, &'static [i32])],
}

/// When a game is saved, the creature shall immediately write every row its table holds, each whole and listing its groups
/// in ascending order: a new game's rows of groups 0, 1 and 2, each group a script filed as the higher of a pair, and
/// after a load the loaded rows alone, a group a row lists above its own kept. [GroupHostility::Save 0x0064C260;
/// HostilityRow::Save 0x0064B690: the group 0x0064B6A4, the list sized 0x0064B6E3-0x0064B6F4, element i 0x0064B718, an
/// empty row 0x0064B6FD; GroupHostility::Load 0x0064C310: ClearHostility 0x0064BE80 lets group 0's row go too;
/// HostilityRow::Load 0x0064BD20 adds every element by AddHostileGroup 0x0064BC00]
#[test]
fn a_save_holds_every_row_of_the_table_whole() {
    #[rustfmt::skip]
    let cases = [
        Saved { case: "a new game", given: nothing, rows: &[(0, &[]), (1, &[0]), (2, &[1])] },
        Saved { case: "the Wilds' darkspawn, group 18 (#186)", given: |w| { set_hostility(w, 18, 0, 1); set_hostility(w, 4, 18, 1); set_hostility(w, 18, 7, 0); }, rows: &[(0, &[]), (1, &[0]), (2, &[1]), (18, &[0, 4])] },
        Saved { case: "a group of 250", given: |w| _ = set_hostility(w, 0, 250, 1), rows: &[(0, &[]), (1, &[0]), (2, &[1]), (250, &[0])] },
        Saved { case: "lower groups in ascending order, set in another", given: |w| { set_hostility(w, 30, 12, 1); set_hostility(w, 4, 30, 1); set_hostility(w, 30, 7, 1); }, rows: &[(0, &[]), (1, &[0]), (2, &[1]), (30, &[4, 7, 12])] },
        Saved { case: "a group set to 2, not hostile, its row empty", given: |w| _ = set_hostility(w, 9, 3, 2), rows: &[(0, &[]), (1, &[0]), (2, &[1]), (9, &[])] },
        Saved { case: "a cleared table and a new set", given: |w| { set_hostility(w, 18, 4, 1); load(w, &[]); set_hostility(w, 12, 6, 1); }, rows: &[(12, &[6])] },
        Saved { case: "a load's row holding nothing kept", given: |w| load(w, &[(9, &[]), (14, &[4])]), rows: &[(9, &[]), (14, &[4])] },
        Saved { case: "a load with no rows", given: |w| { set_hostility(w, 18, 4, 1); load(w, &[]); }, rows: &[] },
        Saved { case: "a loaded row listing a higher group, unordered", given: |w| load(w, &[(5, &[9, 2, 9])]), rows: &[(5, &[2, 9])] },
    ];
    for case in cases {
        let (mut w, _) = world();
        (case.given)(&mut w);
        assert_eq!(saved(&w), rows_of(case.rows), "{}", case.case);
    }
}

/// When a game is saved, the creature shall immediately write its group rows in ascending order of the group read as
/// unsigned, a negative group's last. [AIMaster::FindOrCreateHostilityRow 0x0064BF00: JNC and JBE at 0x0064BFD6,
/// 0x0064BFDC; the push after the last 0x0064C00A, the insert before the first greater 0x0064C041]
#[test]
fn a_saves_group_rows_are_in_unsigned_order() {
    let (mut w, _) = world();
    for (a, b) in [(30, 4), (-5, -2), (9, 7), (20, 3)] {
        set_hostility(&mut w, a, b, 1);
    }
    let order: Vec<i32> = saved(&w).iter().map(|(g, _)| *g).collect();
    assert_eq!(order, [0, 1, 2, 9, 20, 30, -2]);
}

/// A case of a load: what was held before it, the rows loaded, the pairs hostile after.
struct Loaded {
    case: &'static str,
    given: Given,
    rows: &'static [(i32, &'static [i32])],
    hostile: &'static [(i32, i32)],
}

/// When a save's group rows are loaded, the creature shall immediately answer hostile exactly the pairs whose higher
/// group's row lists the lower, nothing held before kept. [GroupHostility::Load 0x0064C310: ClearHostility 0x0064BE80
/// at 0x0064C343, a row each element 0x0064C3AA; HostilityRow::Load 0x0064BD20: 0x0064BD53, AddHostileGroup at
/// 0x0064BD80; AIMaster::IsCreatureHostileToGroup 0x0064B9E0]
#[test]
fn a_load_makes_the_matrix_of_the_saved_rows_alone() {
    #[rustfmt::skip]
    let cases = [
        Loaded { case: "the higher groups' rows alone, what was held gone", given: |w| _ = set_hostility(w, 3, 5, 1), rows: &[(0, &[9]), (28, &[0, 22, 27])], hostile: &[(0, 28), (22, 28), (27, 28)] },
        Loaded { case: "each group a row lists", given: nothing, rows: &[(12, &[1, 4, 9])], hostile: &[(1, 12), (4, 12), (9, 12)] },
        Loaded { case: "an unordered list with repeats", given: nothing, rows: &[(12, &[9, 4, 9, 1, 4])], hostile: &[(1, 12), (4, 12), (9, 12)] },
        Loaded { case: "each row on its own", given: nothing, rows: &[(10, &[3]), (20, &[5])], hostile: &[(3, 10), (5, 20)] },
        Loaded { case: "two rows of two", given: nothing, rows: &[(8, &[2, 6]), (15, &[0, 9])], hostile: &[(0, 15), (2, 8), (6, 8), (9, 15)] },
        Loaded { case: "a row holding no group", given: nothing, rows: &[(12, &[])], hostile: &[] },
        Loaded { case: "a row listing its own group", given: nothing, rows: &[(5, &[5, 2])], hostile: &[(2, 5)] },
        Loaded { case: "no rows, the module load's pairs gone", given: |w| _ = set_hostility(w, 18, 4, 1), rows: &[], hostile: &[] },
        Loaded { case: "a pair set before and not listed", given: |w| { set_hostility(w, 10, 3, 1); set_hostility(w, 20, 5, 1); }, rows: &[(20, &[5])], hostile: &[(5, 20)] },
    ];
    for case in cases {
        let (mut w, _) = world();
        (case.given)(&mut w);
        load(&mut w, case.rows);
        assert_eq!(hostile_pairs(&mut w), case.hostile, "{}", case.case);
    }
}

/// When a script sets a negative group hostile to another, the group table shall immediately file the pair in the
/// negative group's row, the groups ordered unsigned, so a save writes that row with the other group in it and a load
/// answers the pair as before. [ForScript_SetGroupHostility 0x0064C060: `a > b` on unsigned ints chooses the row;
/// IsCreatureHostileToGroup 0x0064B9E0 the same; FindOrCreateHostilityRow 0x0064BF00 sorts the rows unsigned]
#[test]
fn a_negative_group_is_the_higher_of_its_pair_and_keeps_its_hostility_across_a_save() {
    let (mut w, _) = world();
    set_hostility(&mut w, -2, 7, 1);
    set_hostility(&mut w, 3, -5, 1);
    set_hostility(&mut w, -5, -2, 1);
    let rows = saved(&w);
    let (mut loaded, _) = world();
    loaded.restore_hostility(&rows);
    for (a, b) in [(-2, 7), (3, -5), (-5, -2)] {
        assert_eq!(hostility(&mut w, a, b), [I(1)], "{a} and {b} as set");
        assert_eq!(
            hostility(&mut loaded, b, a),
            [I(1)],
            "{a} and {b} after the save and the load"
        );
    }
}

/// When a game saved is loaded and saved again, the creature shall immediately write the same group rows and answer
/// every pair as before. [HostilityRow::Save 0x0064B690, HostilityRow::Load 0x0064BD20, GroupHostility::Load
/// 0x0064C310: a row holding nothing pushed at 0x0064C3AA]
#[test]
fn a_game_saved_and_loaded_saves_the_same_rows() {
    // (case, what the game held)
    #[rustfmt::skip]
    let cases: [(&str, Given); 2] = [
        ("hostile pairs and a row set back to none", |w| { set_hostility(w, 18, 0, 1); set_hostility(w, 4, 18, 1); set_hostility(w, 11, 6, 1); set_hostility(w, 11, 6, 0); }),
        ("the module load's pair set not hostile", |w| { set_hostility(w, 18, 0, 1); set_hostility(w, 4, 18, 1); set_hostility(w, 1, 2, 0); set_hostility(w, 9, 3, 0); }),
    ];
    for (case, given) in cases {
        let (mut w, _) = world();
        given(&mut w);
        let rows = saved(&w);
        let pairs = hostile_pairs(&mut w);
        let (mut loaded, _) = world();
        loaded.restore_hostility(&rows);
        assert_eq!(saved(&loaded), rows, "{case}");
        assert_eq!(hostile_pairs(&mut loaded), pairs, "{case}");
    }
}

/// IsObjectHostile(a, b) as a script calls it.
fn object_hostile(w: &mut World, a: u32, b: u32) -> i32 {
    let hero = w.hero();
    int(w, hero, IS_OBJECT_HOSTILE, &[O(a), O(b)])
}

/// SetReactionOverride(o, value) run by `caller`; what it left on the stack.
fn set_override(w: &mut World, caller: u32, o: u32, value: i32) -> Vec<Value> {
    call(w, caller, SET_REACTION_OVERRIDE, &[O(o), I(value)])
}

/// The reaction override an object holds (+0x3BC, which `IsObjectHostile` 0x0064B900 reads where +0x3B8 is set).
fn override_of(w: &World, o: u32) -> Option<i32> {
    w.standing(o).unwrap().allegiance.reaction_override()
}

/// A case of an override: the other creature's group, the overrides given it in order, IsObjectHostile after.
struct Override {
    case: &'static str,
    group: i32,
    overrides: &'static [i32],
    hostile: i32,
}

/// When a script gives a creature a reaction override, the creature shall immediately answer IsObjectHostile of it 1
/// for a last override of 1 and 0 for any other, whatever the groups. [SETREACTIONOVERRIDE 0x0065BB70: the flag at
/// 0x0065BBB8, the raw value at 0x0065BBC6; IsObjectHostile 0x0064B900]
#[test]
fn a_reaction_override_of_1_is_hostile_and_any_other_value_not() {
    #[rustfmt::skip]
    let cases = [
        Override { case: "1 on a creature of a group not hostile", group: GROUP_FRIENDLY, overrides: &[1], hostile: 1 },
        Override { case: "0 on a creature of a hostile group", group: GROUP_HOSTILE, overrides: &[0], hostile: 0 },
        Override { case: "2 on a creature of a hostile group", group: GROUP_HOSTILE, overrides: &[2], hostile: 0 },
        Override { case: "1 then 0", group: GROUP_FRIENDLY, overrides: &[1, 0], hostile: 0 },
        Override { case: "1, 0 and 1 again", group: GROUP_FRIENDLY, overrides: &[1, 0, 1], hostile: 1 },
    ];
    for case in cases {
        let (mut w, area) = world();
        let me = creature(&mut w, area, GROUP_PC, Vec3::ZERO);
        let other = creature(&mut w, area, case.group, Vec3::new(5.0, 0.0, 0.0));
        for &v in case.overrides {
            set_override(&mut w, me, other, v);
        }
        assert_eq!(object_hostile(&mut w, me, other), case.hostile, "{}", case.case);
        assert_eq!(
            object_hostile(&mut w, other, me),
            case.hostile,
            "{}, asked the other way",
            case.case
        );
    }
}

/// When either of two creatures of different groups has its override's set word at 1, IsObjectHostile shall answer from
/// both value words, a creature whose set word is 0 counting too; a set word other than 1 (an instance's GroupOverridden
/// of 2) leaves IsObjectHostile to the groups, while the group test takes any set word but 0. [IsCreatureHostile 0x0064B900:
/// `reactionOverrideSet == 1` of either, then `reactionOverrideValue == 1` of either; IsCreatureHostileToGroup 0x0064B9E0:
/// `!= 0`; ReadFields 0x0069AAD0 reads the two bytes apart]
#[test]
fn either_set_word_of_1_asks_both_value_words() {
    let (mut w, area) = world();
    let me = creature(&mut w, area, GROUP_PC, Vec3::ZERO);
    let other = creature(&mut w, area, GROUP_FRIENDLY, Vec3::new(5.0, 0.0, 0.0));
    w.standing_mut(other).unwrap().allegiance.reaction_value = 1;
    assert_eq!(object_hostile(&mut w, me, other), 0, "no set word: the groups");
    set_override(&mut w, me, me, 0);
    assert_eq!(
        object_hostile(&mut w, me, other),
        1,
        "my set word, the other's value word"
    );
    set_override(&mut w, me, me, 0);
    w.standing_mut(me).unwrap().allegiance.reaction_set = 2;
    assert_eq!(
        object_hostile(&mut w, me, other),
        0,
        "a set word of 2 is not 1: the groups"
    );
    w.standing_mut(other).unwrap().allegiance.reaction_set = 2;
    assert!(
        crate::game::combat::hostile_to_group(&w, GROUP_PC, other),
        "the group test takes a set word of 2, value 1"
    );
}

/// When a script sets a reaction override, the creature shall immediately store the value raw on the object its id
/// names, any kind found, and on no other, pushing nothing. [SETREACTIONOVERRIDE 0x0065BB70: the object popped
/// 0x0065BB7D, the int 0x0065BB9C, GetObjectById 0x005D5BE0 and no object 0x0065BBB6, the stores 0x0065BBB8,
/// 0x0065BBC6]
#[test]
fn a_reaction_override_is_stored_on_the_object_named() {
    let (mut w, area) = world();
    let me = creature(&mut w, area, GROUP_PC, Vec3::ZERO);
    let other = creature(&mut w, area, GROUP_FRIENDLY, Vec3::new(5.0, 0.0, 0.0));
    let chest = placeable(&mut w, area, Vec3::ZERO);
    let (module, party) = (w.module(), w.party());
    let gone = gone(&mut w, area);
    // (case, the object named, the value, what it holds after)
    let cases = [
        ("another creature, not the caller", other, 2, Some(2)),
        ("a placeable", chest, 3, Some(3)),
        ("an area: no object", area, 1, None),
        ("the module: no object", module, 1, None),
        ("the party: no object", party, 1, None),
    ];
    for (case, o, value, held) in cases {
        assert!(set_override(&mut w, me, o, value).is_empty(), "{case}: nothing pushed");
        assert_eq!(override_of(&w, o), held, "{case}");
    }
    assert!(set_override(&mut w, me, gone, 1).is_empty(), "an id naming nothing");
    assert_eq!(override_of(&w, me), None, "the caller holds none");
}

/// GetTeam(team)'s creatures, in its list's order.
fn team(w: &mut World, team: i32) -> Vec<u32> {
    let hero = w.hero();
    match &call(w, hero, GET_TEAM, &[I(team), I(ObjectType::Creature.bit())])[..] {
        [Value::Array(_, members)] => members
            .to_vec()
            .into_iter()
            .map(|m| match m {
                O(o) => o,
                other => panic!("{other:?}"),
            })
            .collect(),
        other => panic!("{other:?}"),
    }
}

/// A step of SetTeamID: who (0 or 1 of two creatures), the team, GetTeam of 7 and of 8 after, as those indices.
struct Join {
    case: &'static str,
    who: usize,
    team: i32,
    seven: &'static [usize],
    eight: &'static [usize],
}

/// When a script sets a creature's team, the creature shall immediately be listed last by GetTeam under that team and
/// under no other. [SetTeamID 0x0065BC30: RemoveObjectFromTeam 0x00687A50 at 0x0065BCA0, AddObjectToTeam 0x00687980 at
/// 0x0065BCAD, the current team +0x3C4 at 0x0065BCB6]
#[test]
fn a_creature_set_a_team_is_listed_last_under_it_alone() {
    #[rustfmt::skip]
    let steps = [
        Join { case: "the first joins", who: 0, team: 7, seven: &[0], eight: &[] },
        Join { case: "the second joins after it", who: 1, team: 7, seven: &[0, 1], eight: &[] },
        Join { case: "the first set again goes to the back", who: 0, team: 7, seven: &[1, 0], eight: &[] },
        Join { case: "the first leaves for another team", who: 0, team: 8, seven: &[1], eight: &[0] },
    ];
    let (mut w, area) = world();
    let pair = [0, 1].map(|_| template_creature(&mut w, area, 0, Vec3::ZERO));
    for step in steps {
        let c = pair[step.who];
        assert!(
            call(&mut w, c, SET_TEAM_ID, &[O(c), I(step.team)]).is_empty(),
            "{}",
            step.case
        );
        let ids = |of: &[usize]| of.iter().map(|&i| pair[i]).collect::<Vec<_>>();
        assert_eq!(team(&mut w, 7), ids(step.seven), "{}: team 7", step.case);
        assert_eq!(team(&mut w, 8), ids(step.eight), "{}: team 8", step.case);
    }
}

/// If a script sets the team of an id GetObjectById does not find (an area, a destroyed creature), then the creature
/// shall immediately list nothing under the team and push nothing. [SetTeamID 0x0065BC30: GetObjectById 0x005D5BE0 at
/// 0x0065BC78, the JZ at 0x0065BC81]
#[test]
fn a_team_set_on_no_object_changes_nothing() {
    let (mut w, area) = world();
    let gone = gone(&mut w, area);
    let hero = w.hero();
    for (case, o) in [("an area", area), ("a destroyed creature", gone)] {
        assert!(call(&mut w, hero, SET_TEAM_ID, &[O(o), I(7)]).is_empty(), "{case}");
        assert!(team(&mut w, 7).is_empty(), "{case}");
    }
    assert_eq!(w.standing(area).unwrap().allegiance.team, -1, "the area holds no team");
}
