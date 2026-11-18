//! The attack's requirements: a deathblow's start, its row of table 102 and a large creature's sync place
//! (`Commands::DeathblowStart` 0x00745E10, `CombatAnimTable::Load` 0x00A3B240 over table 102, `PickRandomAnimation`
//! 0x00A3A510, `PickRandomRow` 0x00A3A4A0, `FindDeathblowSyncPlacement` 0x006A3780, `ForScript_IsHumanoid` 0x006A25A0).

use super::*;
use crate::TABLE_APPEARANCE;
use crate::game::combat::attack::combat_anim_table::{SyncDeathKey, pick_random_animation};
use crate::game::combat::attack::deathblow_start::{TABLE_SYNC_DEATH, combat_humanoid, deathblow_choice};
use crate::game::combat::attack::deathblow_sync_position::{SyncRow, deathblow_position};
use crate::math::Quat;
use crate::scripting::commands::Functions;
use crate::scripting::value::OBJECT_INVALID;
use crate::test_support::{creature, world};
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// The first of the five sync tables, 118 to 122 (`GetSyncPlacement(i + 0x75)` at 0x006A37D3).
const FIRST_SYNC_TABLE: i32 = 118;
/// How near the attacker a sync spot must be (`s_deathblowSyncMaxDistance`, 0x00C02208).
const SYNC_REACH: f32 = 1.5;

/// When a script asks whether a creature is a humanoid, the creature shall immediately answer true only where its
/// appearance's CombatModelTree, as it stands now, contains "combat_humanoid", case matched. [ForScript_IsHumanoid
/// 0x006A25A0, 0x006A25AC; IsCombatHumanoid 0x0069F030: 0x0069F07D, 0x0069F097, 0x0069F0B7]
#[test]
fn a_humanoid_is_a_creature_whose_combat_tree_names_combat_humanoid() {
    /// apr_base's CombatModelTree by row: 1 a humanoid, 2 the same name with capitals, 3 a dragon, 4 an empty cell; 5
    /// has no cell.
    const COMBAT_TREES: Tables = Tables {
        strings: &[
            (TABLE_APPEARANCE, "CombatModelTree", 1, "combat_humanoid.anb"),
            (TABLE_APPEARANCE, "CombatModelTree", 2, "Combat_Humanoid.anb"),
            (TABLE_APPEARANCE, "CombatModelTree", 3, "c_dragona_cbt.anb"),
            (TABLE_APPEARANCE, "CombatModelTree", 4, ""),
        ],
        ..Tables::NONE
    };
    // (case, tables, appearance, a humanoid)
    let cases: [(&str, Option<&dyn Data>, i32, bool); 6] = [
        ("combat_humanoid", Some(&COMBAT_TREES), 1, true),
        ("Combat_Humanoid", Some(&COMBAT_TREES), 2, false),
        ("a dragon's tree", Some(&COMBAT_TREES), 3, false),
        ("an empty cell", Some(&COMBAT_TREES), 4, false),
        ("no cell", Some(&COMBAT_TREES), 5, false),
        ("no tables", None, 1, false),
    ];
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    for (case, data, appearance, humanoid) in cases {
        w.get_mut(c).unwrap().appearance = appearance;
        let mut f = Functions::new(&mut w);
        f.data = data;
        assert_eq!(combat_humanoid(&f, c), humanoid, "{case}");
    }
}

/// Table 102 as plain cells: its row count, and each row's ID with its PiercingType, Position, Appearance, WeaponWield
/// and Partsbased, `None` a cell the getter does not answer.
struct Table102 {
    count: i32,
    rows: Vec<(i32, [Option<i32>; 5])>,
}

impl Data for Table102 {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        (table == TABLE_SYNC_DEATH).then_some(())?;
        let column = ["PiercingType", "Position", "Appearance", "WeaponWield", "Partsbased"]
            .iter()
            .position(|c| *c == column)?;
        self.rows.iter().find(|(id, _)| *id == row)?.1[column]
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
        (table == TABLE_SYNC_DEATH).then_some(self.count)
    }
}

/// A row of table 102 of a blade (PiercingType 1) in one weapon (WeaponWield 1), every other column 0.
fn blade_row(id: i32) -> (i32, [Option<i32>; 5]) {
    (id, [Some(1), Some(0), Some(0), Some(1), Some(0)])
}

/// A row of table 102 of `piercing` and `wield`, every other column 0.
fn weapon_row(id: i32, piercing: i32, wield: i32) -> (i32, [Option<i32>; 5]) {
    (id, [Some(piercing), Some(0), Some(0), Some(wield), Some(0)])
}

/// The row a deathblow with no target, of the attacker's (PiercingType, WeaponWield) `weapon`, picks from `table` with
/// each rand() answering `roll`, and how many were drawn.
fn picked_from(table: &dyn Data, weapon: (i32, i32), roll: u32) -> (i32, u32) {
    let mut w = World::default();
    let a = w.add(ObjectType::Creature, "a", "a", 0, Vec3::ZERO);
    let mut f = Functions::new(&mut w);
    f.data = Some(table);
    let mut drawn = 0;
    let choice = deathblow_choice(&f, a, OBJECT_INVALID, 0, false, Some(weapon), None, None, &mut || {
        drawn += 1;
        roll
    });
    (choice.row, drawn)
}

/// When a deathblow's row is looked up the first time, the attack shall immediately file table 102's rows from ID 1 to
/// below its count by their IDs, a row missing any of the five cells left out. [Load 0x00A3B240: 0x00A3B321,
/// 0x00A3B3A6, 0x00A3B3B5, 0x00A3B3B7, 0x00A3B493, 0x00A3B4D4]
#[test]
fn table_102_is_filed_from_row_1_below_its_count_by_id() {
    const BLADE: (i32, i32) = (1, 1);
    let first_four = vec![blade_row(0), blade_row(1), blade_row(2), blade_row(3)];
    let mut gappy = vec![blade_row(1)];
    for missing in 0..5 {
        let (id, mut cells) = blade_row(2 + missing as i32);
        cells[missing] = None;
        gappy.push((id, cells));
    }
    gappy.push(blade_row(7));
    // (case, the table, the roll, (the row, the draws))
    let cases = [
        (
            "rows 1 and 2 of a count of 3: the first",
            Table102 {
                count: 3,
                rows: first_four.clone(),
            },
            0,
            (1, 1),
        ),
        (
            "rows 1 and 2 of a count of 3: the second",
            Table102 {
                count: 3,
                rows: first_four.clone(),
            },
            1,
            (2, 1),
        ),
        (
            "two rows filed: rand() % 2",
            Table102 {
                count: 3,
                rows: first_four.clone(),
            },
            2,
            (1, 1),
        ),
        (
            "a count of 1 files nothing",
            Table102 {
                count: 1,
                rows: first_four.clone(),
            },
            0,
            (0, 0),
        ),
        (
            "a count of 0 files nothing",
            Table102 {
                count: 0,
                rows: first_four,
            },
            0,
            (0, 0),
        ),
        (
            "a missing cell: rows 1 and 7 alone",
            Table102 {
                count: 8,
                rows: gappy.clone(),
            },
            1,
            (7, 1),
        ),
        (
            "a missing cell, rolled 3",
            Table102 { count: 8, rows: gappy },
            3,
            (7, 1),
        ),
        (
            "the IDs, not their places: 4",
            Table102 {
                count: 10,
                rows: vec![blade_row(4), blade_row(9)],
            },
            0,
            (4, 1),
        ),
        (
            "the IDs, not their places: 9",
            Table102 {
                count: 10,
                rows: vec![blade_row(4), blade_row(9)],
            },
            1,
            (9, 1),
        ),
    ];
    for (case, table, roll, expected) in cases {
        assert_eq!(picked_from(&table, BLADE, roll), expected, "{case}");
    }
}

/// When a deathblow's row is picked from its key's rows, the attack shall immediately answer 0 for none and one alone
/// without a draw, else the row at rand() % n, drawing once. [PickRandomRow 0x00A3A4A0: 0x00A3A4B0..0x00A3A4C4,
/// 0x00A3A4CC, 0x00A3A4CE, 0x00A3A4D5, 0x00A3A505]
#[test]
fn a_deathblows_row_is_rand_mod_n_of_its_keys_rows() {
    const BLADE: (i32, i32) = (1, 1);
    let table = |ids: &[i32]| Table102 {
        count: 24,
        rows: ids.iter().map(|&id| blade_row(id)).collect(),
    };
    // (case, the key's rows, the roll, (the row, the draws))
    let cases: [(&str, Vec<i32>, u32, (i32, u32)); 5] = [
        ("no rows: 0, no draw", vec![], 5, (0, 0)),
        ("one row: no draw", vec![7], 5, (7, 0)),
        ("three rows, rolled 4", vec![3, 9, 15], 4, (9, 1)),
        ("three rows, rolled 5", vec![3, 9, 15], 5, (15, 1)),
        ("three rows, rolled 6", vec![3, 9, 15], 6, (3, 1)),
    ];
    for (case, ids, roll, expected) in cases {
        assert_eq!(picked_from(&table(&ids), BLADE, roll), expected, "{case}");
    }
}

/// When a deathblow's key is matched, the attack shall immediately take the rows whose PiercingType is within the key's
/// bits, Position, Appearance and WeaponWield equal, Partsbased sharing a bit or 0. [Load 0x00A3B5F4, 0x00A3B5FB,
/// 0x00A3B6AA..0x00A3B726; PickRandomAnimation 0x00A3A510, 0x00A3A52C]
#[test]
fn a_deathblows_key_matches_its_rows_column_by_column() {
    let key = |piercing, position, look, wield, partsbased| SyncDeathKey {
        piercing,
        position,
        look,
        wield,
        partsbased,
    };
    let pick = |rows: &[(i32, SyncDeathKey)], k: SyncDeathKey, roll: u32| {
        let mut drawn = 0;
        let (row, n) = pick_random_animation(rows, k, &mut || {
            drawn += 1;
            roll
        });
        (row, n, drawn)
    };
    let blade = key(1, 0, 0, 1, 0);
    let mixed = [(5, blade), (6, blade), (7, blade), (8, key(1, 1, 1, 0, 0))];
    let piercing = [(1, key(0, 0, 0, 1, 0)), (2, key(1, 0, 0, 1, 0))];
    let second = [
        (1, key(1, 0, 0, 1, 0)),
        (2, key(1, 0, 0, 2, 0)),
        (3, key(1, 1, 1, 0, 0)),
    ];
    let gore = [
        (1, key(1, 0, 0, 1, 0)),
        (2, key(1, 0, 0, 1, 1)),
        (3, key(1, 0, 0, 1, 2)),
    ];
    let spill = [(5, key(0, 0, 1, 0, 0)), (6, key(1, 0, 0, 1, 1))];
    // (case, the rows, the key, the roll, (the row, the key's row count, the draws))
    let cases: [(&str, &[(i32, SyncDeathKey)], SyncDeathKey, u32, (i32, usize, u32)); 15] = [
        ("one row of its key", &mixed, key(1, 1, 1, 0, 0), 4, (8, 1, 0)),
        ("three rows of its key", &mixed, blade, 4, (6, 3, 1)),
        ("no row of its key", &mixed, key(1, 1, 0, 0, 0), 4, (0, 0, 0)),
        (
            "a blade finds the blunt rows too",
            &piercing,
            key(1, 0, 0, 1, 0),
            0,
            (1, 2, 1),
        ),
        ("a blade finds its own", &piercing, key(1, 0, 0, 1, 0), 1, (2, 2, 1)),
        ("a blunt key only its own", &piercing, key(0, 0, 0, 1, 0), 1, (1, 1, 0)),
        ("a wield of 1", &second, key(1, 0, 0, 1, 0), 1, (1, 1, 0)),
        (
            "a wield of 3 finds neither 1 nor 2",
            &second,
            key(1, 0, 0, 3, 0),
            1,
            (0, 0, 0),
        ),
        (
            "another Position finds nothing",
            &second,
            key(1, 1, 0, 0, 0),
            1,
            (0, 0, 0),
        ),
        (
            "Position and Appearance equal",
            &second,
            key(1, 1, 1, 0, 0),
            1,
            (3, 1, 0),
        ),
        (
            "gore finds the rows of 0 and 1",
            &gore,
            key(1, 0, 0, 1, 1),
            1,
            (2, 2, 1),
        ),
        ("no gore finds the rows of 0", &gore, key(1, 0, 0, 1, 0), 1, (1, 1, 0)),
        (
            "a key of 2 finds 0 and 2, not 1",
            &gore,
            key(1, 0, 0, 1, 2),
            1,
            (3, 2, 1),
        ),
        (
            "a wield too wide spills into Appearance",
            &spill,
            key(0, 0, 0, 2, 0),
            1,
            (5, 1, 0),
        ),
        (
            "a PiercingType past the key's width finds nothing",
            &spill,
            key(2, 0, 0, 1, 1),
            1,
            (0, 0, 0),
        ),
    ];
    for (case, rows, k, roll, expected) in cases {
        assert_eq!(pick(rows, k, roll), expected, "{case}");
    }
    // A key's rows in the order of their own packed keys, the table's order within one.
    let ordered = [
        (1, key(1, 0, 0, 1, 1)),
        (2, key(0, 0, 0, 1, 0)),
        (3, key(1, 0, 0, 1, 0)),
        (4, key(0, 0, 0, 1, 0)),
    ];
    let picks: Vec<i32> = (0..4).map(|roll| pick(&ordered, key(1, 0, 0, 1, 1), roll).0).collect();
    assert_eq!(picks, [2, 4, 3, 1]);
}

/// When a deathblow has no target, the attack shall immediately look its row up by the attacker's PiercingType and
/// weapon style alone, a blade finding the blunt rows before its own. [DeathblowStart 0x007460DB..0x0074613F]
#[test]
fn a_deathblow_with_no_target_is_looked_up_by_its_weapon() {
    // Rows 2 blunt (PiercingType 0) in one weapon, 4 a blade in one weapon, 6 a blade in WeaponWield 2.
    let table = Table102 {
        count: 8,
        rows: vec![weapon_row(2, 0, 1), weapon_row(4, 1, 1), weapon_row(6, 1, 2)],
    };
    // (case, the item's piercing and wield, the roll, (the row, the draws))
    const CASES: [(&str, (i32, i32), u32, (i32, u32)); 4] = [
        ("a blade in one weapon, rolled 0: the blunt row", (1, 1), 0, (2, 1)),
        ("a blade in one weapon, rolled 1: its own", (1, 1), 1, (4, 1)),
        ("a blunt weapon (the item's 2): the blunt row alone", (2, 1), 1, (2, 0)),
        ("a blade in WeaponWield 2: that row alone", (1, 2), 1, (6, 0)),
    ];
    for (case, weapon, roll, expected) in CASES {
        assert_eq!(picked_from(&table, weapon, roll), expected, "{case}");
    }
}

/// A sync row of Percentage 1 whose spot is `distance` along the target's orientation turned by `angle_targ`.
fn sync_row(distance: f32, angle_targ: f32) -> Option<SyncRow> {
    Some(SyncRow {
        percentage: 1.0,
        distance,
        angle_targ,
    })
}

/// When a deathblow seeks a large creature's sync place, the attack shall immediately answer the table of the nearest
/// spot under 1.5 m, the earlier on a tie, one inside the attacker's space at once. [FindDeathblowSyncPlacement
/// 0x006A3780: 0x006A379B, 0x006A37A5, 0x006A37D3, 0x006A37E1, 0x006A3865..0x006A38F4, 0x006A3909]
#[test]
fn a_large_creatures_sync_place_is_its_nearest_spot_within_reach() {
    let none = Some(SyncRow {
        percentage: 0.0,
        distance: 2.0,
        angle_targ: 0.0,
    });
    let negative = Some(SyncRow {
        percentage: -1.0,
        distance: 2.0,
        angle_targ: 0.0,
    });
    let far = sync_row(-2.0, 0.0);
    let two_up = Vec3::new(0.0, 2.0, 0.0);
    // The target at the origin looking along +y. (case, the attacker's place, its space, the five rows, the answer)
    let cases: [(&str, Vec3, f32, [Option<SyncRow>; 5], u8); 22] = [
        (
            "the nearest of three",
            two_up,
            0.1,
            [sync_row(1.0, 0.0), sync_row(1.8, 0.0), sync_row(2.2, 0.0), None, None],
            2,
        ),
        (
            "within its own space: at once",
            two_up,
            0.3,
            [sync_row(1.0, 0.0), sync_row(1.99, 0.0), sync_row(2.0, 0.0), None, None],
            2,
        ),
        (
            "every spot too far",
            two_up,
            0.3,
            [sync_row(0.1, 0.0), sync_row(0.2, 0.0), None, None, None],
            0,
        ),
        (
            "a missing row ends the search",
            two_up,
            0.3,
            [
                sync_row(0.1, 0.0),
                None,
                sync_row(2.0, 0.0),
                sync_row(2.0, 0.0),
                sync_row(2.0, 0.0),
            ],
            0,
        ),
        (
            "a Percentage of 0 ends it with the best so far",
            two_up,
            0.3,
            [
                sync_row(1.0, 0.0),
                none,
                sync_row(2.0, 0.0),
                sync_row(2.0, 0.0),
                sync_row(2.0, 0.0),
            ],
            1,
        ),
        (
            "a missing row after the first",
            two_up,
            0.1,
            [sync_row(1.5, 0.0), None, sync_row(2.0, 0.0), None, None],
            1,
        ),
        (
            "a Percentage of 0 after the first",
            two_up,
            0.1,
            [sync_row(1.5, 0.0), none, sync_row(2.0, 0.0), None, None],
            1,
        ),
        (
            "a Percentage below 0 after the first",
            two_up,
            0.1,
            [sync_row(1.5, 0.0), negative, sync_row(2.0, 0.0), None, None],
            1,
        ),
        (
            "a missing first row",
            two_up,
            0.1,
            [None, sync_row(2.0, 0.0), None, None, None],
            0,
        ),
        (
            "a first Percentage of 0",
            two_up,
            0.1,
            [none, sync_row(2.0, 0.0), None, None, None],
            0,
        ),
        (
            "the third table",
            two_up,
            0.1,
            [far, far, sync_row(2.0, 0.0), None, None],
            3,
        ),
        (
            "the fifth table",
            two_up,
            0.1,
            [far, far, far, far, sync_row(2.0, 0.0)],
            5,
        ),
        (
            "the first table",
            two_up,
            0.1,
            [sync_row(2.0, 0.0), far, far, far, far],
            1,
        ),
        (
            "AngleTarg -90 puts the spot along -x",
            Vec3::new(-1.0, 0.0, 0.0),
            0.1,
            [sync_row(1.0, -90.0), None, None, None, None],
            1,
        ),
        (
            "AngleTarg -90, the attacker along +x",
            Vec3::new(1.0, 0.0, 0.0),
            0.1,
            [sync_row(1.0, -90.0), None, None, None, None],
            0,
        ),
        (
            "AngleTarg 90 puts the spot along +x",
            Vec3::new(1.0, 0.0, 0.0),
            0.5,
            [sync_row(1.0, 90.0), None, None, None, None],
            1,
        ),
        (
            "AngleTarg 90, the attacker along -x",
            Vec3::new(-1.0, 0.0, 0.0),
            0.5,
            [sync_row(1.0, 90.0), None, None, None, None],
            0,
        ),
        (
            "exactly 1.5 m off: out",
            Vec3::new(0.0, SYNC_REACH, 0.0),
            0.1,
            [sync_row(0.0, 0.0), None, None, None, None],
            0,
        ),
        (
            "1.4 m up: height counts",
            Vec3::new(0.0, 0.0, SYNC_REACH - 0.1),
            0.1,
            [sync_row(0.0, 0.0), None, None, None, None],
            1,
        ),
        (
            "a tie keeps the earlier",
            two_up,
            0.1,
            [sync_row(1.5, 0.0), sync_row(2.5, 0.0), None, None, None],
            1,
        ),
        (
            "the later and nearer",
            two_up,
            0.1,
            [sync_row(1.5, 0.0), sync_row(1.75, 0.0), None, None, None],
            2,
        ),
        (
            "on a 0.5 space's edge: not within, the exact one",
            two_up,
            0.5,
            [sync_row(1.5, 0.0), sync_row(2.0, 0.0), None, None, None],
            2,
        ),
    ];
    for (case, at, radius, rows, expected) in cases {
        assert_eq!(
            deathblow_position(at, radius, Vec3::ZERO, Vec3::Y, rows),
            expected,
            "{case}"
        );
    }
    // The spot is from the target's own place, along FromYawPitchRoll(-AngleTarg, 0, 0) of its orientation.
    let target = Vec3::new(10.0, 20.0, 0.0);
    let straight = [sync_row(1.0, 0.0), None, None, None, None];
    assert_eq!(
        deathblow_position(Vec3::new(10.0, 21.0, 0.0), 0.1, target, Vec3::Y, straight),
        1
    );
    assert_eq!(
        deathblow_position(Vec3::new(0.0, 1.0, 0.0), 0.1, target, Vec3::Y, straight),
        0
    );
    let turned = Quat::from_yaw_pitch_roll(-90.0, 0.0, 0.0).rotate(Vec3::Y);
    assert!((turned.x - 1.0).abs() < 1e-5 && turned.y.abs() < 1e-5, "{turned:?}");
}

/// When a deathblow starts at a creature of ValidDeathBlows 2, the attack shall immediately seek its sync place by the
/// target's row of tables 118 to 122 and the attacker's space, 1 for none. [DeathblowStart 0x00745E10;
/// FindDeathblowSyncPlacement 0x006A3780; PersonalSpace 0x006A21A0]
#[test]
fn a_large_targets_sync_place_reads_its_row_and_the_attackers_space() {
    /// Fixture: the target's apr_base row, the one the sync tables hold; another large creature's with no sync rows;
    /// the attacker's.
    const LARGE: i32 = 7;
    const OTHER: i32 = 8;
    const ATTACKER_ROW: i32 = 2;
    /// The attacker's and the target's `PerSpace` 0.6, any other row 0.35; the sync tables' rows of the target: table
    /// 118's spot 1.5 m out, 119's 2.0 and so on by 0.5: the attacker 2 m out is 0.5 m from the first.
    const LARGE_TABLES: Tables = Tables {
        ints: &[
            (TABLE_APPEARANCE, "ValidDeathBlows", LARGE, 2),
            (TABLE_APPEARANCE, "ValidDeathBlows", OTHER, 2),
        ],
        floats: &[
            (TABLE_APPEARANCE, "PerSpace", ATTACKER_ROW, 0.6),
            (TABLE_APPEARANCE, "PerSpace", LARGE, 0.6),
            (TABLE_APPEARANCE, "PerSpace", ANY, 0.35),
            (FIRST_SYNC_TABLE, "Percentage", LARGE, 1.0),
            (FIRST_SYNC_TABLE, "AngleTarg", LARGE, 0.0),
            (FIRST_SYNC_TABLE, "Distance", LARGE, 1.5),
            (FIRST_SYNC_TABLE + 1, "Percentage", LARGE, 1.0),
            (FIRST_SYNC_TABLE + 1, "AngleTarg", LARGE, 0.0),
            (FIRST_SYNC_TABLE + 1, "Distance", LARGE, 2.0),
            (FIRST_SYNC_TABLE + 2, "Percentage", LARGE, 1.0),
            (FIRST_SYNC_TABLE + 2, "AngleTarg", LARGE, 0.0),
            (FIRST_SYNC_TABLE + 2, "Distance", LARGE, 2.5),
            (FIRST_SYNC_TABLE + 3, "Percentage", LARGE, 1.0),
            (FIRST_SYNC_TABLE + 3, "AngleTarg", LARGE, 0.0),
            (FIRST_SYNC_TABLE + 3, "Distance", LARGE, 3.0),
            (FIRST_SYNC_TABLE + 4, "Percentage", LARGE, 1.0),
            (FIRST_SYNC_TABLE + 4, "AngleTarg", LARGE, 0.0),
            (FIRST_SYNC_TABLE + 4, "Distance", LARGE, 3.5),
        ],
        ..Tables::NONE
    };
    // (case, the target's row, the attacker's row, the placement)
    const CASES: [(&str, i32, i32, i32); 3] = [
        ("within the attacker's 0.6: the first at once", LARGE, ATTACKER_ROW, 1),
        (
            "an attacker of 0.35: on to the exact second",
            LARGE,
            ATTACKER_ROW + 1,
            2,
        ),
        (
            "a target row with no sync rows: none, made the first",
            OTHER,
            ATTACKER_ROW,
            1,
        ),
    ];
    for (case, target_row, attacker_row, placement) in CASES {
        let mut w = World::default();
        let a = w.add(ObjectType::Creature, "a", "a", 0, Vec3::new(0.0, 2.0, 0.0));
        w.get_mut(a).unwrap().appearance = attacker_row;
        let t = w.add(ObjectType::Creature, "t", "t", 0, Vec3::ZERO);
        w.get_mut(t).unwrap().appearance = target_row;
        w.get_mut(t).unwrap().set_facing(0.0);
        let mut f = Functions::new(&mut w);
        f.data = Some(&LARGE_TABLES);
        let choice = deathblow_choice(&f, a, t, 0, false, Some((1, 1)), None, None, &mut || 0);
        assert_eq!(choice.placement, placement, "{case}");
    }
}
