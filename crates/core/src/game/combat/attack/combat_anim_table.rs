//! `CombatAnimTable` over table 102: the key's packing and the random row.

/// A row's or a lookup's columns of table 102 in the deathblow handler's `CombatAnimTable` (`CSCommandHandler::Initialize`
/// 0x00747480 loads it, `Load` 0x00A3B240): the first field PiercingType (0x97F088C1), the second Position (0x0868DFA9),
/// Appearance (0x052BEA01) and WeaponWield (0x1DE44006) in that order, the third Partsbased (0x79D3E5B1).
/// `Commands::DeathblowStart` (0x00745E10) fills its three lists the same way round (0x007460DB to 0x0074613F).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SyncDeathKey {
    pub piercing: u32,
    pub position: u32,
    pub look: u32,
    pub wield: u32,
    pub partsbased: u32,
}

/// The fields' widths of the deathblow table (`ComputeColumnWidths` 0x00A3AE10, each column [`crate::game::swing::column_bit_width`]
/// of its largest value among the rows), and the packing by them.
struct SyncDeathWidths {
    piercing: u32,
    position: u32,
    look: u32,
    wield: u32,
    partsbased: u32,
}

impl SyncDeathWidths {
    fn of(rows: &[(i32, SyncDeathKey)]) -> Self {
        let width = |column: fn(&SyncDeathKey) -> u32| {
            crate::game::swing::column_bit_width(rows.iter().map(|(_, k)| column(k)).max().unwrap_or(0))
        };
        Self {
            piercing: width(|k| k.piercing),
            position: width(|k| k.position),
            look: width(|k| k.look),
            wield: width(|k| k.wield),
            partsbased: width(|k| k.partsbased),
        }
    }

    /// The second field's width, its three columns' summed (`ComputeColumnWidths`, 0x00A3AE10).
    fn second(&self) -> u32 {
        self.position + self.look + self.wield
    }

    /// `PackBitList` (0x00A3A3B0) of the second field: each column shifted by the field's bits left after it, unmasked.
    fn pack_second(&self, k: &SyncDeathKey) -> u32 {
        k.position.wrapping_shl(self.look + self.wield) | k.look.wrapping_shl(self.wield) | k.wield
    }

    /// `PackKeyFromLists` (0x00A3A440): `PackKey` (0x00A3A340) of the three fields, the first above the second above the
    /// third, unmasked and shifted by x86's low five bits.
    fn pack(&self, k: &SyncDeathKey) -> u32 {
        k.piercing.wrapping_shl(self.second() + self.partsbased)
            | self.pack_second(k).wrapping_shl(self.partsbased)
            | k.partsbased
    }
}

/// `CombatAnimTable::PickRandomAnimation` (0x00A3A510): the row of table 102 for `key` among `rows` (row number and
/// columns, in the table's order), and how many rows the key's list holds. The key is packed (`PackKeyFromLists`
/// 0x00A3A440) and its list picked from ([`pick_random_row`], 0x00A3A4A0). The list is the one `Load` (0x00A3B240) filed under
/// that packed key: it files each row under every key of the fields' widths where
/// - the row's PiercingType bits are all among the key's (`(row & key) == row`, 0x00A3B5F4), so a key of 1 takes the
///   rows of 0 too,
/// - its packed Position, Appearance and WeaponWield are the key's exactly (0x00A3B5FB),
/// - its Partsbased shares a bit with the key's, or is the key's, or is 0 under a key not 0 (0x00A3B6AA to 0x00A3B726), so
///   the rows of 0 serve a key of 1 too,
///
/// the rows in the order of their own packed keys (the map walked in key order) and the table's within one. A packed key
/// past every field's width (a value too wide spilling over the top) is none `Load` filed: no list, 0; one too wide for its
/// field but not the whole key runs into the field above and is looked up as the fields it reads back as.
pub fn pick_random_animation(
    rows: &[(i32, SyncDeathKey)],
    key: SyncDeathKey,
    rand: &mut dyn FnMut() -> u32,
) -> (i32, usize) {
    let widths = SyncDeathWidths::of(rows);
    let packed = widths.pack(&key);
    let low = |bits: u32| 1u32.checked_shl(bits).map_or(u32::MAX, |b| b - 1);
    let total = widths.piercing + widths.second() + widths.partsbased;
    if packed.checked_shr(total).unwrap_or(0) != 0 {
        return (pick_random_row(&[], rand), 0);
    }
    let parts = packed & low(widths.partsbased);
    let second = packed.checked_shr(widths.partsbased).unwrap_or(0) & low(widths.second());
    let piercing = packed.checked_shr(widths.second() + widths.partsbased).unwrap_or(0);
    let mut filed: Vec<&(i32, SyncDeathKey)> = rows
        .iter()
        .filter(|(_, r)| {
            // Signed: a shared top bit alone is not above 0 (`TEST` / `JG` at 0x00A3B6AA).
            let shared = ((r.partsbased & parts) as i32) > 0;
            r.piercing & piercing == r.piercing
                && widths.pack_second(r) == second
                && (shared || r.partsbased == parts || (parts != 0 && r.partsbased == 0))
        })
        .collect();
    // The row lists' map is a `std::map<int, ...>`: walked in the keys' signed order.
    filed.sort_by_key(|(_, r)| widths.pack(r) as i32);
    let list: Vec<i32> = filed.iter().map(|(row, _)| *row).collect();
    (pick_random_row(&list, rand), list.len())
}

/// `CombatAnimTable::PickRandomRow` (0x00A3A4A0): of a key's `list`, none answers 0 (0x00A3A505); one, its row with no draw
/// (`CMP ESI,0x1 / JBE` at 0x00A3A4CC skips the rand() call); more, the row at `rand() % n` (`DIV ESI` 0x00A3A4D5).
fn pick_random_row(list: &[i32], rand: &mut dyn FnMut() -> u32) -> i32 {
    match list.len() {
        0 => 0,
        1 => list[0],
        n => list[rand() as usize % n],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::combat::attack::deathblow_start::TABLE_SYNC_DEATH;
    use crate::game::combat::attack::deathblow_start::deathblow_choice;
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// Table 102 of 24 rows whose listed rows hold a blade (PiercingType 1) in one weapon (WeaponWield 1), every other column
    /// 0, and no other row reading: the key a deathblow with no target looks up when the host gives the attacker's
    /// PiercingType and WeaponWield as (1, 1).
    struct SyncRows(Vec<i32>);

    impl crate::world::game::Data for SyncRows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (table == TABLE_SYNC_DEATH && self.0.contains(&row))
                .then_some(i32::from(matches!(column, "PiercingType" | "WeaponWield")))
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
            (table == TABLE_SYNC_DEATH).then_some(24)
        }
    }

    /// Table 102 as plain cells: its row count, and each row's ID with its PiercingType, Position, Appearance, WeaponWield
    /// and Partsbased, `None` a cell the getter does not answer.
    struct Table102 {
        count: i32,
        rows: Vec<(i32, [Option<i32>; 5])>,
    }

    impl crate::world::game::Data for Table102 {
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

    /// The row a deathblow with no target, a blade in one weapon, picks from `table` with each rand() answering `roll`, and
    /// how many were drawn.
    fn picked_from(table: &Table102, roll: u32) -> (i32, u32) {
        let mut w = World::default();
        let a = w.add(ObjectType::Creature, "a", "a", 0, Vec3::ZERO);
        let mut f = Functions::new(&mut w);
        f.data = Some(table);
        let mut drawn = 0;
        let choice = deathblow_choice(&f, a, OBJECT_INVALID, 0, false, Some((1, 1)), None, None, &mut || {
            drawn += 1;
            roll
        });
        (choice.row, drawn)
    }

    /// `Load` (0x00A3B240) reads the row IDs from 1 up to, not including, the table's row count (the counter from 1, `JLE` at
    /// 0x00A3B321, `JL` at 0x00A3B4D4): row 0 and a row at the count are never filed, and a table of one row files nothing.
    #[test]
    fn load_0x00a3b240_reads_the_row_ids_from_1_below_the_tables_count() {
        let rows = vec![blade_row(0), blade_row(1), blade_row(2), blade_row(3)];
        let table = Table102 { count: 3, rows };
        assert_eq!(picked_from(&table, 0), (1, 1));
        assert_eq!(picked_from(&table, 1), (2, 1));
        // Two rows filed: rand() % 2.
        assert_eq!(picked_from(&table, 2), (1, 1));
        let one = Table102 {
            count: 1,
            rows: table.rows.clone(),
        };
        assert_eq!(picked_from(&one, 0), (0, 0));
        let none = Table102 {
            count: 0,
            rows: table.rows,
        };
        assert_eq!(picked_from(&none, 0), (0, 0));
    }

    /// `Load` (0x00A3B240) files a row only where `ReadRowColumns` reads every column of all three lists (`AND BL, AL` at
    /// 0x00A3B3A6 and 0x00A3B3B5, `JZ` at 0x00A3B3B7): a row missing any one of the five cells is never picked, not filed
    /// as 0 in that column.
    #[test]
    fn load_0x00a3b240_skips_a_row_missing_any_cell() {
        let mut rows = vec![blade_row(1)];
        for missing in 0..5 {
            let (id, mut cells) = blade_row(2 + missing as i32);
            cells[missing] = None;
            rows.push((id, cells));
        }
        rows.push(blade_row(7));
        let table = Table102 { count: 8, rows };
        assert_eq!(picked_from(&table, 0), (1, 1));
        assert_eq!(picked_from(&table, 1), (7, 1));
        assert_eq!(picked_from(&table, 2), (1, 1));
        assert_eq!(picked_from(&table, 3), (7, 1));
    }

    /// `Load` (0x00A3B240) files the row's ID (the counter pushed at 0x00A3B493): rows 4 and 9 of a table whose other rows
    /// have no cells, and so are skipped, are answered as 4 and 9, not as their places among the rows filed.
    #[test]
    fn load_0x00a3b240_files_the_row_ids() {
        let table = Table102 {
            count: 10,
            rows: vec![blade_row(4), blade_row(9)],
        };
        assert_eq!(picked_from(&table, 0), (4, 1));
        assert_eq!(picked_from(&table, 1), (9, 1));
    }

    /// The row a deathblow with no target picks from `rows` (`PickRandomAnimation` 0x00A3A510 asking `PickRandomRow`
    /// 0x00A3A4A0), each rand() answering `roll`, and how many were drawn.
    fn picked(rows: Vec<i32>, roll: u32) -> (i32, u32) {
        let table = SyncRows(rows);
        let mut w = World::default();
        let a = w.add(ObjectType::Creature, "a", "a", 0, Vec3::ZERO);
        let mut f = Functions::new(&mut w);
        f.data = Some(&table);
        let mut drawn = 0;
        let choice = deathblow_choice(&f, a, OBJECT_INVALID, 0, false, Some((1, 1)), None, None, &mut || {
            drawn += 1;
            roll
        });
        (choice.row, drawn)
    }

    /// `PickRandomRow` (0x00A3A4A0): a key with no rows answers 0 (0x00A3A4B0 to 0x00A3A4C4, `XOR EAX,EAX` at 0x00A3A505)
    /// and draws nothing.
    #[test]
    fn pick_random_row_0x00a3a4a0_no_rows_answers_zero_and_draws_nothing() {
        assert_eq!(picked(Vec::new(), 5), (0, 0));
    }

    /// One row is answered with no draw (`CMP ESI,0x1 / JBE` at 0x00A3A4CC jumps over the rand() call): the C runtime's
    /// stream is left where it stood.
    #[test]
    fn pick_random_row_0x00a3a4a0_one_row_is_answered_with_no_draw() {
        assert_eq!(picked(vec![7], 5), (7, 0));
    }

    /// Several rows draw rand() once (0x00A3A4CE) and answer the one at rand() % n (`DIV ESI` 0x00A3A4D5) in the table's
    /// order.
    #[test]
    fn pick_random_row_0x00a3a4a0_several_rows_answer_rand_mod_n() {
        assert_eq!(picked(vec![3, 9, 15], 4), (9, 1));
        assert_eq!(picked(vec![3, 9, 15], 5), (15, 1));
        assert_eq!(picked(vec![3, 9, 15], 6), (3, 1));
    }

    /// Table 102's columns: PiercingType, Position, Appearance, WeaponWield, Partsbased.
    fn sync_key(piercing: u32, position: u32, look: u32, wield: u32, partsbased: u32) -> SyncDeathKey {
        SyncDeathKey {
            piercing,
            position,
            look,
            wield,
            partsbased,
        }
    }

    /// `pick_random_animation` of `key` over `rows`, each rand() answering `roll`: the row, the list's length and the draws.
    fn animation_of(rows: &[(i32, SyncDeathKey)], key: SyncDeathKey, roll: u32) -> (i32, usize, u32) {
        let mut drawn = 0;
        let (row, n) = pick_random_animation(rows, key, &mut || {
            drawn += 1;
            roll
        });
        (row, n, drawn)
    }

    /// `PickRandomAnimation` (0x00A3A510) answers `PickRandomRow` (0x00A3A52C) of the packed key's list: none 0 with no
    /// draw, one its row with no draw, several the row at rand() % n with one draw.
    #[test]
    fn pick_random_animation_0x00a3a510_picks_from_the_keys_list() {
        let blade = sync_key(1, 0, 0, 1, 0);
        let rows = [(5, blade), (6, blade), (7, blade), (8, sync_key(1, 1, 1, 0, 0))];
        assert_eq!(animation_of(&rows, sync_key(1, 1, 1, 0, 0), 4), (8, 1, 0));
        assert_eq!(animation_of(&rows, blade, 4), (6, 3, 1));
        assert_eq!(animation_of(&rows, sync_key(1, 1, 0, 0, 0), 4), (0, 0, 0));
    }

    /// PiercingType (the first field) is filed by `(row & key) == row` (`Load` 0x00A3B5F4): a blade's key (1) finds the
    /// blunt rows (0) too, a blunt key only its own.
    #[test]
    fn pick_random_animation_0x00a3a510_a_blade_finds_the_blunt_rows_too() {
        let rows = [(1, sync_key(0, 0, 0, 1, 0)), (2, sync_key(1, 0, 0, 1, 0))];
        assert_eq!(animation_of(&rows, sync_key(1, 0, 0, 1, 0), 1), (2, 2, 1));
        assert_eq!(animation_of(&rows, sync_key(1, 0, 0, 1, 0), 0), (1, 2, 1));
        assert_eq!(animation_of(&rows, sync_key(0, 0, 0, 1, 0), 1), (1, 1, 0));
    }

    /// Position, Appearance and WeaponWield (the second field) are filed by equality (`Load` 0x00A3B5FB): a wield of 3
    /// finds neither the rows of 1 nor of 2, and another Position or Appearance finds nothing.
    #[test]
    fn pick_random_animation_0x00a3a510_position_appearance_and_wield_match_exactly() {
        let rows = [
            (1, sync_key(1, 0, 0, 1, 0)),
            (2, sync_key(1, 0, 0, 2, 0)),
            (3, sync_key(1, 1, 1, 0, 0)),
        ];
        assert_eq!(animation_of(&rows, sync_key(1, 0, 0, 1, 0), 1), (1, 1, 0));
        assert_eq!(animation_of(&rows, sync_key(1, 0, 0, 3, 0), 1), (0, 0, 0));
        assert_eq!(animation_of(&rows, sync_key(1, 1, 0, 0, 0), 1), (0, 0, 0));
        assert_eq!(animation_of(&rows, sync_key(1, 1, 1, 0, 0), 1), (3, 1, 0));
    }

    /// Partsbased (the third field) is filed by a shared bit, equality, or a row of 0 under a key not 0 (`Load`
    /// 0x00A3B6AA to 0x00A3B726): gore (1) finds the rows of 0 and 1 but not of 2; no gore (0) only the rows of 0.
    #[test]
    fn pick_random_animation_0x00a3a510_a_partsbased_row_of_0_serves_gore_too() {
        let rows = [
            (1, sync_key(1, 0, 0, 1, 0)),
            (2, sync_key(1, 0, 0, 1, 1)),
            (3, sync_key(1, 0, 0, 1, 2)),
        ];
        assert_eq!(animation_of(&rows, sync_key(1, 0, 0, 1, 1), 1), (2, 2, 1));
        assert_eq!(animation_of(&rows, sync_key(1, 0, 0, 1, 0), 1), (1, 1, 0));
        // A key of 2 finds the rows of 0 and 2, not 1 (no shared bit).
        assert_eq!(animation_of(&rows, sync_key(1, 0, 0, 1, 2), 0), (1, 2, 1));
        assert_eq!(animation_of(&rows, sync_key(1, 0, 0, 1, 2), 1), (3, 2, 1));
    }

    /// A key's rows are listed in the order of their own packed keys (the map `Load` walks, 0x00A3B240: PiercingType above
    /// the second field above Partsbased), and in the table's order within one packed key.
    #[test]
    fn pick_random_animation_0x00a3a510_lists_the_rows_by_their_packed_keys() {
        let rows = [
            (1, sync_key(1, 0, 0, 1, 1)),
            (2, sync_key(0, 0, 0, 1, 0)),
            (3, sync_key(1, 0, 0, 1, 0)),
            (4, sync_key(0, 0, 0, 1, 0)),
        ];
        let key = sync_key(1, 0, 0, 1, 1);
        let picks: Vec<i32> = (0..4).map(|roll| animation_of(&rows, key, roll).0).collect();
        assert_eq!(picks, [2, 4, 3, 1]);
    }

    /// The key is packed unmasked (`PackBitList` 0x00A3A3B0, `PackKey` 0x00A3A340), each column as wide as its largest
    /// value: a wield of 2 in a 1-bit field reads back as Appearance 1 with wield 0; a PiercingType past the whole key's
    /// width is a key `Load` filed nothing under.
    #[test]
    fn pick_random_animation_0x00a3a510_a_value_too_wide_spills_into_the_field_above() {
        let rows = [(5, sync_key(0, 0, 1, 0, 0)), (6, sync_key(1, 0, 0, 1, 1))];
        assert_eq!(animation_of(&rows, sync_key(0, 0, 0, 2, 0), 1), (5, 1, 0));
        assert_eq!(animation_of(&rows, sync_key(2, 0, 0, 1, 1), 1), (0, 0, 0));
    }

    /// Table 102 of eight rows, three of them reading, every other row reading nothing: row 2 blunt (PiercingType 0) in one
    /// weapon (WeaponWield 1), row 4 a blade (1) in one weapon, row 6 a blade in WeaponWield 2, their other columns 0.
    struct WeaponRows;

    impl crate::world::game::Data for WeaponRows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            if table != TABLE_SYNC_DEATH || !matches!(row, 2 | 4 | 6) {
                return None;
            }
            match (row, column) {
                (4 | 6, "PiercingType") => Some(1),
                (2 | 4, "WeaponWield") => Some(1),
                (6, "WeaponWield") => Some(2),
                _ => Some(0),
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
            (table == TABLE_SYNC_DEATH).then_some(8)
        }
    }

    /// `Commands::DeathblowStart` (the call at 0x0074613F) looks a deathblow with no target up by the attacker's
    /// PiercingType and weapon style, everything of the target's 0: a blade (the item's 1) in one weapon finds the blunt
    /// row before its own, a blunt weapon (the item's 2, the table's 0) only the blunt row with no draw, and a blade in
    /// WeaponWield 2 only that row.
    #[test]
    fn pick_random_animation_0x00a3a510_a_deathblow_with_no_target_is_looked_up_by_its_weapon() {
        let choice = |standin: (i32, i32), roll: u32| {
            let mut w = World::default();
            let a = w.add(ObjectType::Creature, "a", "a", 0, Vec3::ZERO);
            let mut f = Functions::new(&mut w);
            f.data = Some(&WeaponRows);
            let mut drawn = 0;
            let choice = deathblow_choice(&f, a, OBJECT_INVALID, 0, false, Some(standin), None, None, &mut || {
                drawn += 1;
                roll
            });
            (choice.row, drawn)
        };
        assert_eq!(choice((1, 1), 0), (2, 1));
        assert_eq!(choice((1, 1), 1), (4, 1));
        assert_eq!(choice((2, 1), 1), (2, 0));
        assert_eq!(choice((1, 2), 1), (6, 0));
    }
}

/// The attack command's contracts: how `Commands::AttackStart` (0x00742FD0) chooses the approach and its range
/// (`CCCreature::HasRangedWeapon` 0x006A2AD0), a creature's personal space (`CCCreature::PersonalSpace` 0x006A21A0), the turn to
/// face (`CSSubActionHandler::TurnToward` 0x007A51F0), the swing's every-run tests (`CSSubActionHandler::Swing` 0x007A87C0) and
/// the melee ring's claim (`CCCreature::MeleeRingSpot` 0x006A8EE0).
#[cfg(test)]
mod combat_tests {

    // An area of effect and the creatures in it: what a creature's placing does to the areas of effect attached to it (`CCCreature::ReattachAreasOfEffect` 0x006B3070).
    mod aoe {
        use crate::game::combat::aoe::AoeData;
        use crate::math::Vec3;
        use crate::scripting::commands::Functions;
        use crate::scripting::commands::names::GET_CREATURES_IN_AOE;
        use crate::test_support::{creature, set_health, world};
        use crate::world::World;
        use crate::world::state::object::ObjectType;

        /// An owner at the origin with a spherical area of effect of its own attached at `[0, 0, 0]`, the owner then standing at 10.
        fn owner_with_area_of_effect() -> (World, u32, u32) {
            let (mut w, area) = world();
            let owner = creature(&mut w, area, 0, Vec3::ZERO);
            set_health(&mut w, owner, 10.0);
            let aoe = w.add(ObjectType::AreaOfEffect, "", "", area, Vec3::ZERO);
            w.get_mut(aoe).unwrap().aoe = Some(AoeData {
                shape: b'S',
                radius: 3.0,
                owner,
                ..AoeData::default()
            });
            w.get_mut(owner).unwrap().position = Vec3::new(10.0, 0.0, 0.0);
            (w, owner, aoe)
        }

        /// 0x006B3070: the attached areas of effect are carried to the creature's place only for a creature that is active (slot 0x6C,
        /// 0x006B3114) and alive (slot 0x1D0, 0x006B3131); an inactive or dead one's stay where they were.
        #[test]
        fn reattach_areas_of_effect_0x006b3070_carries_only_for_an_active_living_creature() {
            let (mut w, owner, aoe) = owner_with_area_of_effect();
            w.get_mut(owner).unwrap().active = false;
            Functions::new(&mut w).carry_attached(owner);
            assert_eq!(w.get(aoe).unwrap().position, Vec3::ZERO, "inactive");
            w.get_mut(owner).unwrap().active = true;
            set_health(&mut w, owner, 0.0);
            Functions::new(&mut w).carry_attached(owner);
            assert_eq!(w.get(aoe).unwrap().position, Vec3::ZERO, "dead");
            set_health(&mut w, owner, 10.0);
            Functions::new(&mut w).carry_attached(owner);
            assert_eq!(w.get(aoe).unwrap().position, Vec3::new(10.0, 0.0, 0.0));
        }

        /// `CCCreature::RemoveFromArea` 0x006B6E60 (slot 0xFC, reached by a script's SetLocation to another area through
        /// `CCObject::SetLocation` 0x00696FB4): the creature's barks end (CALL 0x006B6E81), its movement path is cleared (CALL
        /// 0x006B6E93), and slot 0xFC of each area of effect it holds (CALL EAX at 0x006B6F32, `CCAreaOfEffectObject::RemoveFromArea`
        /// 0x007E5670) sends EXIT to the creatures listed in it and inside. A creature of no party goes through all of it.
        #[test]
        fn remove_from_area_0x006b6e60_ends_barks_clears_the_path_and_removes_its_areas_of_effect() {
            use crate::conversation::ambient::BarkClear;
            /// Fixture: the health of the creature inside the area of effect, any above 0.
            const HEALTH: f32 = 10.0;
            let (mut w, owner, aoe) = owner_with_area_of_effect();
            let area = w.get(aoe).unwrap().area;
            let inside = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
            set_health(&mut w, inside, HEALTH);
            crate::game::combat::aoe::enter_regions(&mut w, inside, vec![aoe]);
            assert!(w.get(inside).unwrap().creature.regions.contains(&aoe));
            let elsewhere = w.add(
                ObjectType::Area,
                "",
                "",
                crate::scripting::value::OBJECT_INVALID,
                Vec3::ZERO,
            );
            Functions::new(&mut w).set_location(owner, elsewhere, Vec3::ZERO, None);
            assert!(w.bark_clears.contains(&BarkClear::of(owner, true)));
            assert_eq!(w.path_clears, [owner]);
            // CALL 0x006B6F52: `ResetRootMotion` (0x006A2150), the host's to carry out for the creature.
            assert_eq!(
                w.sync_requests,
                [crate::animation::sync_align::SyncRequest::ResetRootMotion(owner)]
            );
            assert!(
                !w.get(inside).unwrap().creature.regions.contains(&aoe),
                "the creature inside the area of effect is taken off its list, with EXIT"
            );
        }

        /// 0x007E5E90 `CCAreaOfEffectObject::GetCreaturesInside` walks the area's +0x680 list by index: the creatures in the
        /// order they joined the area (0x00682420 pushes), not in id order; one that left and came back is last.
        #[test]
        fn get_creatures_inside_0x007e5e90_lists_in_the_order_the_creatures_joined_the_area() {
            use crate::scripting::value::Value;
            let (mut w, area) = world();
            let aoe = w.add(ObjectType::AreaOfEffect, "", "", area, Vec3::ZERO);
            w.get_mut(aoe).unwrap().aoe = Some(AoeData {
                shape: b'S',
                radius: 3.0,
                ..AoeData::default()
            });
            let first = creature(&mut w, area, 0, Vec3::ZERO);
            let second = creature(&mut w, area, 0, Vec3::ZERO);
            let elsewhere = w.add(
                ObjectType::Area,
                "",
                "",
                crate::scripting::value::OBJECT_INVALID,
                Vec3::ZERO,
            );
            crate::world::area_objects::add_to_object_lists(&mut w, first, elsewhere);
            crate::world::area_objects::add_to_object_lists(&mut w, first, area);
            for c in [first, second] {
                crate::game::combat::aoe::enter_regions(&mut w, c, vec![aoe]);
            }
            let inside = crate::test_support::call(&mut w, first, GET_CREATURES_IN_AOE, &[Value::Object(aoe)]);
            assert_eq!(
                inside,
                [Value::array(0x43, vec![Value::Object(second), Value::Object(first)])]
            );
        }

        /// 0x006969F0 `CCObject::MoveLinkedObjects`, called by `OnPositionChanged` at 0x00697AE3 for any position change:
        /// an attached area of effect follows a creature that walked, active or not, with no jump or area change.
        #[test]
        fn move_linked_objects_0x006969f0_carries_attached_with_every_position_change() {
            let (mut w, owner, aoe) = owner_with_area_of_effect();
            w.get_mut(owner).unwrap().active = false;
            crate::game::combat::aoe::creatures_moved(&mut w);
            assert_eq!(w.get(aoe).unwrap().position, Vec3::new(10.0, 0.0, 0.0));
        }
    }
}
