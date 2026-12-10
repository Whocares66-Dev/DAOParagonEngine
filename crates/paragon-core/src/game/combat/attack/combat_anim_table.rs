//! `CombatAnimTable` (0x00A3B240 `Load`): a combat animation table's rows filed once under every key they serve, and
//! the random row of a key. The exe keeps two, each loaded once by its handler's `Initialize`: the sub-action handler's
//! over table 104 for the swings, with each attacker's last pick beside it (`CombatAnimPicker`,
//! [`crate::game::combat::attack::swing_row::CombatAnimPicker`]), and the command handler's over table 102 for the
//! deathblows (`CSCommandHandler::Initialize` 0x00747480, [`DeathblowAnimTable`]).
//!
//! A key is three fields packed one above the other (`PackKey` 0x00A3A340), each field one or more columns of the table
//! packed the same way (`PackBitList` 0x00A3A3B0), every column as wide as its values need (`GetColumnBitWidth`
//! 0x00A3A260). `Load` files each row under every concrete key of the fields' widths whose first field holds all the
//! row's first bits, whose second field is the row's exactly, and whose third field's columns each share a bit with the
//! row's, equal it, or are set where the row's is 0; a key's rows come in the order of the rows' own packed keys, the
//! table's order within one.

use crate::tables::{combat_anim_row_count, syncdeathanimations};
use crate::world::game::Data;
use std::collections::BTreeMap;

/// The column getters of a table's three key fields, as `Load` (0x00A3B240) is handed their ids: the first, the second
/// and the third field's, each in its packing order.
pub type ReadColumn = fn(&dyn Data, i32) -> Option<i32>;
pub type Columns<'a> = [&'a [ReadColumn]; 3];

/// A combat animation table as `CombatAnimTable::Load` (0x00A3B240) leaves it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CombatAnimTable {
    /// Each field's columns' widths in bits, in the columns' order (+0x14 the first's, +0x34 the second's, +0x24 the
    /// third's: `ComputeColumnWidths` 0x00A3AE10).
    widths: [Vec<u32>; 3],
    /// Each field's width, its columns' summed (+0x48, +0x4C, +0x44); 0 for a field of no columns (0x00A3AE23).
    bits: [u32; 3],
    /// The rows filed under each concrete key (+0x00, a map by the key as an int), in the order `Load` appended them.
    rows_by_key: BTreeMap<i32, Vec<i32>>,
}

/// A combat animation table column's width in bits (`GetColumnBitWidth` 0x00A3A260) from its values ORed together
/// ([`column_bits`]): `(int)(log((double)(int)bits) / log(2.0)) + 1`, the place of the highest bit set. With no bit set
/// the logarithm is minus infinity, and with the top one set (a negative int) it is not a number: either way the cast
/// gives the least int, and the width, that plus 1, is used only as a count of x86 shifts (`PackKey` 0x00A3A340,
/// `UnpackKey` 0x00A3A2E0, `SplitKey` 0x00A3AD20, the masks `(1 << width) - 1`), which take its low five bits: 1. So 1
/// here.
fn column_bit_width(bits: u32) -> u32 {
    if bits as i32 <= 0 {
        return 1;
    }
    bits.ilog2() + 1
}

/// A column's values ORed as `GetColumnBitWidth` (0x00A3A260) gathers them: for each number from 0 up to the table's
/// row count (the row 0 too, which `Load` files under no key), the cell of the row with that ID where the table's
/// getter reads it (`GetIntByRowId`, the `OR` only on its true answer), whatever the row's other columns do.
fn column_bits(data: &dyn Data, table: i32, column: ReadColumn) -> u32 {
    let count = combat_anim_row_count(data, table);
    (0..count)
        .filter_map(|row| column(data, row))
        .fold(0, |bits, value| bits | value as u32)
}

/// `CombatAnimTable::ReadRowColumns` (0x00A3AEF0): the values of a field's `columns` in the table's row `row`, read by
/// the table's getter (its slot 10, `CALL EDX` at 0x00A3AF5D: `GetIntByRowId` 0x004ED0A0, which finds the row by its
/// ID, so `Load`'s counter is a row ID, not a position). Every column is read, and the row reads only if all of them do
/// (`AND` at 0x00A3AF5F; a field of no columns reads, with no values: the flag starts true, 0x00A3AEFB); a value is the
/// getter's int kept as unsigned bits (0x00A3AF8D), a negative one too, in the columns' order.
///
/// Left: the exe clears the value's slot before each call (0x00A3AF25) and appends it whatever the getter answers, so a
/// column the getter fails adds a 0 while the function answers false; `Load` drops the row on that answer (0x00A3B3B7)
/// before any value is used, so here there are no values at all.
pub fn read_row_columns(data: &dyn Data, row: i32, columns: &[ReadColumn]) -> Option<Vec<u32>> {
    columns
        .iter()
        .map(|column| column(data, row).map(|v| v as u32))
        .collect()
}

/// `(1 << bits) - 1` as the exe works it: the shift x86's, by the count's low five bits.
fn low_mask(bits: u32) -> u32 {
    1u32.wrapping_shl(bits).wrapping_sub(1)
}

impl CombatAnimTable {
    /// `CombatAnimTable::Load` (0x00A3B240) of `table`, its fields' `columns`: each column's width over every row from
    /// 0 up to the row count ([`column_bits`], `ComputeColumnWidths` 0x00A3AE10 before the row loop), then the rows
    /// from 1 up to, not including, the row count (the counter from 1, `JL` at 0x00A3B4D4), a row filed only where
    /// [`read_row_columns`] reads all three fields (0x00A3B3A6, 0x00A3B3B5, 0x00A3B3B7). A table not found
    /// (`FindTable`) files nothing.
    pub fn load(data: &dyn Data, table: i32, columns: Columns<'_>) -> Self {
        let widths = columns.map(|field| {
            field
                .iter()
                .map(|column| column_bit_width(column_bits(data, table, *column)))
                .collect()
        });
        let count = combat_anim_row_count(data, table);
        let rows = (1..count).filter_map(|row| {
            let [first, second, third] = columns.map(|field| read_row_columns(data, row, field));
            Some((row, [first?, second?, third?]))
        });
        Self::filed(widths, rows)
    }

    /// A table of these rows (row ID and each field's values) and no others, each column as wide as these rows' values
    /// need: what [`Self::load`] makes of a table that holds them alone.
    pub fn of_rows(rows: &[(i32, [Vec<u32>; 3])]) -> Self {
        let widths = std::array::from_fn(|field| {
            let columns = rows.first().map_or(0, |(_, values)| values[field].len());
            (0..columns)
                .map(|column| {
                    let bits = rows.iter().fold(0, |bits, (_, values)| {
                        bits | values[field].get(column).copied().unwrap_or(0)
                    });
                    column_bit_width(bits)
                })
                .collect()
        });
        Self::filed(
            widths,
            rows.iter()
                .map(|(row, values)| (*row, values.each_ref().map(Vec::as_slice))),
        )
    }

    /// `Load`'s filing (0x00A3B240, from its row loop on): each row under its own packed key (the requirements' map,
    /// its rows in the table's order), then, for every concrete key of the fields' widths (the third field outermost,
    /// the first innermost, each counted from 0 while it is not above `(1 << bits) - 1` as an int), the rows of each
    /// requirement it meets, the requirements walked in their keys' signed order (a `std::map<int, ..>`). A key meets a
    /// requirement read back by `UnpackKey` (0x00A3A2E0) where
    /// - its first field holds all the requirement's bits (`(first & required) == required`, 0x00A3B5F4),
    /// - its second field is the requirement's exactly (0x00A3B5FB),
    /// - each of its third field's columns (`SplitKey` 0x00A3AD20) shares a bit with the requirement's, the AND above 0
    ///   as an int (`TEST` / `JG` at 0x00A3B6AA), or equals it, or is set where the requirement's is 0
    ///   (0x00A3B6AA..0x00A3B726).
    fn filed<T: AsRef<[u32]>>(widths: [Vec<u32>; 3], rows: impl IntoIterator<Item = (i32, [T; 3])>) -> Self {
        let bits = std::array::from_fn(|field| widths[field].iter().fold(0u32, |sum, w| sum.wrapping_add(*w)));
        let mut table = Self {
            widths,
            bits,
            rows_by_key: BTreeMap::new(),
        };
        let mut by_requirement: BTreeMap<i32, Vec<i32>> = BTreeMap::new();
        for (row, values) in rows {
            let key = table.pack_key_from_lists(values.each_ref().map(AsRef::as_ref)) as i32;
            by_requirement.entry(key).or_default().push(row);
        }
        let keys = |field: usize| {
            // A signed bound: a mask past i32's range is negative, and the loop runs no key.
            let max = low_mask(table.bits[field]) as i32;
            (0..=max).map(|key| key as u32)
        };
        let mut filed: BTreeMap<i32, Vec<i32>> = BTreeMap::new();
        for third in keys(2) {
            for second in keys(1) {
                for first in keys(0) {
                    for (&required, rows) in &by_requirement {
                        let [req_first, req_second, req_third] = table.unpack_key(required as u32);
                        if first & req_first == req_first
                            && req_second == second
                            && table
                                .split_key(2, third)
                                .zip(table.split_key(2, req_third))
                                .all(|(c, r)| (c & r) as i32 > 0 || r == c || (c != 0 && r == 0))
                        {
                            filed
                                .entry(table.pack_key(first, second, third) as i32)
                                .or_default()
                                .extend(rows);
                        }
                    }
                }
            }
        }
        table.rows_by_key = filed;
        table
    }

    /// `CombatAnimTable::PackBitList` (0x00A3A3B0) of field `field`: each value shifted by the field's bits left after
    /// its column's width, ORed in unmasked (0x00A3A41D), the shifts x86's; an empty list is 0
    /// (0x00A3A3CE..0x00A3A436).
    fn pack_bit_list(&self, field: usize, values: &[u32]) -> u32 {
        let mut bits = self.bits[field];
        let mut packed = 0u32;
        for (value, width) in values.iter().zip(&self.widths[field]) {
            bits = bits.wrapping_sub(*width);
            packed |= value.wrapping_shl(bits);
        }
        packed
    }

    /// `CombatAnimTable::PackKey` (0x00A3A340): the first field above the second above the third (`first << (second's
    /// bits + third's) | second << third's | third`), unmasked (the `OR`s at 0x00A3A357 and 0x00A3A359), so a value too
    /// wide for its field runs into the field above; the shifts x86's (0x00A3A351, 0x00A3A355).
    fn pack_key(&self, first: u32, second: u32, third: u32) -> u32 {
        first.wrapping_shl(self.bits[1].wrapping_add(self.bits[2])) | second.wrapping_shl(self.bits[2]) | third
    }

    /// `CombatAnimTable::UnpackKey` (0x00A3A2E0): the three fields of `key`, each shifted down as an int (`SAR`) and
    /// masked to its own width (0x00A3A303, 0x00A3A31F).
    fn unpack_key(&self, key: u32) -> [u32; 3] {
        let down = |by: u32| (key as i32).wrapping_shr(by) as u32;
        [
            down(self.bits[2].wrapping_add(self.bits[1])) & low_mask(self.bits[0]),
            down(self.bits[2]) & low_mask(self.bits[1]),
            key & low_mask(self.bits[2]),
        ]
    }

    /// `CombatAnimTable::SplitKey` (0x00A3AD20): field `field`'s `value` split back into its columns' values, each
    /// shifted down as an int and masked to its column's width.
    fn split_key(&self, field: usize, value: u32) -> impl Iterator<Item = u32> + '_ {
        let mut bits = self.bits[field];
        self.widths[field].iter().map(move |&width| {
            bits = bits.wrapping_sub(width);
            (value as i32).wrapping_shr(bits) as u32 & low_mask(width)
        })
    }

    /// `CombatAnimTable::PackKeyFromLists` (0x00A3A440): each field's values packed by its own widths
    /// ([`Self::pack_bit_list`]) and the three packed into a key ([`Self::pack_key`]), the first list's the highest.
    pub fn pack_key_from_lists(&self, lists: [&[u32]; 3]) -> u32 {
        let [first, second, third] = [0, 1, 2].map(|field| self.pack_bit_list(field, lists[field]));
        self.pack_key(first, second, third)
    }

    /// The rows `Load` filed under `key`, in their order; none for a key it filed nothing under (`Map::FindValue`).
    pub fn rows(&self, key: i32) -> &[i32] {
        self.rows_by_key.get(&key).map_or(&[], Vec::as_slice)
    }

    /// `CombatAnimTable::PickRandomRow` (0x00A3A4A0): of `key`'s rows, none answers 0 (0x00A3A505); one, that row with
    /// no draw (`CMP ESI,0x1 / JBE` at 0x00A3A4CC skips the `rand()` call); more, the row at `rand() % n` (`DIV ESI`
    /// 0x00A3A4D5).
    pub fn pick_random_row(&self, key: i32, rand: &mut dyn FnMut() -> u32) -> i32 {
        Self::pick_from_rows(self.rows(key), rand)
    }

    pub(super) fn pick_from_rows(rows: &[i32], rand: &mut dyn FnMut() -> u32) -> i32 {
        match rows {
            [] => 0,
            [row] => *row,
            list => list[rand() as usize % list.len()],
        }
    }
}

/// Table 102's columns as `CSCommandHandler::Initialize` (0x00747480) hands them to `Load`: the first field
/// PiercingType (0x97F088C1), the second Position (0x0868DFA9), Appearance (0x052BEA01) and WeaponWield (0x1DE44006) in
/// that order, the third Partsbased (0x79D3E5B1). `Commands::DeathblowStart` (0x00745E10) fills its three lists the
/// same way round.
const DEATHBLOW_COLUMNS: Columns<'static> = [
    &[syncdeathanimations::piercing_type],
    &[
        syncdeathanimations::position,
        syncdeathanimations::appearance,
        syncdeathanimations::weapon_wield,
    ],
    &[syncdeathanimations::partsbased],
];

/// The command handler's deathblow table (`CSCommandHandler`'s `combatAnimTable`, loaded by `Initialize` 0x00747480
/// over table 102 with [`DEATHBLOW_COLUMNS`]), a resource of the rules' world: read at the first deathblow (the tables
/// are the game's, the same at every read) and kept.
#[derive(Clone, Debug, Default, bevy_ecs::resource::Resource)]
pub struct DeathblowAnimTable(Option<CombatAnimTable>);

impl crate::world::World {
    /// The command handler's deathblow table ([`DeathblowAnimTable`]), a resource of the rules' world.
    pub fn deathblow_anims_mut(&mut self) -> &mut DeathblowAnimTable {
        self.ecs_mut().resource_mut::<DeathblowAnimTable>().into_inner()
    }
}

impl DeathblowAnimTable {
    /// The table, read from `data` the first time it is asked for.
    pub fn table(&mut self, data: &dyn Data) -> &CombatAnimTable {
        self.0
            .get_or_insert_with(|| CombatAnimTable::load(data, syncdeathanimations::ID, DEATHBLOW_COLUMNS))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tables::nosynccombatanims;

    /// A row of one-column first and second fields and no third, as table 104's swings: (ID, [first], [second], []).
    fn swing(id: i32, first: u32, second: u32) -> (i32, [Vec<u32>; 3]) {
        (id, [vec![first], vec![second], Vec::new()])
    }

    /// `Load` (0x00A3B240) files the rows once: a key's list is what it filed under that key, read back by `rows` with
    /// no further reading of the table; the first field's bits are a subset (0x00A3B5F4), the second exact
    /// (0x00A3B5FB), and the rows come in their own packed keys' order (the map walked in key order), the table's
    /// within one.
    #[test]
    fn load_0x00a3b240_files_each_row_under_every_key_it_serves() {
        let t = CombatAnimTable::of_rows(&[
            swing(1, 2, 1),
            swing(2, 1, 1),
            swing(3, 0, 1),
            swing(4, 1, 3),
            swing(5, 1, 1),
        ]);
        let key = |first, second| t.pack_key_from_lists([&[first], &[second], &[]]) as i32;
        assert_eq!(t.rows(key(3, 1)), [3, 2, 5, 1]);
        assert_eq!(t.rows(key(1, 1)), [3, 2, 5]);
        assert_eq!(t.rows(key(2, 1)), [3, 1]);
        assert_eq!(t.rows(key(1, 3)), [4]);
        assert!(t.rows(key(2, 3)).is_empty());
        // Hands past the first field's width pack past every key filed.
        assert!(t.rows(key(4, 1)).is_empty());
    }

    /// The third field's columns are met where they share a bit (as an int above 0), are equal, or the key's is set
    /// where the row's is 0 (0x00A3B6AA..0x00A3B726).
    #[test]
    fn load_0x00a3b240_a_third_column_shares_a_bit_or_takes_a_row_of_0() {
        let row = |id: i32, third: u32| (id, [vec![1], vec![0], vec![third]]);
        let t = CombatAnimTable::of_rows(&[row(1, 0), row(2, 1), row(3, 2)]);
        let key = |third| t.pack_key_from_lists([&[1], &[0], &[third]]) as i32;
        assert_eq!(t.rows(key(0)), [1]);
        assert_eq!(t.rows(key(1)), [1, 2]);
        assert_eq!(t.rows(key(2)), [1, 3]);
        assert_eq!(t.rows(key(3)), [1, 2, 3]);
    }

    /// Table 104's key columns (`CSSubActionHandler::Initialize` 0x007AB8D0): WeaponWield, AttackerResult, none.
    const SWING: Columns<'static> = [
        &[nosynccombatanims::weapon_wield],
        &[nosynccombatanims::attacker_result],
        &[],
    ];
    /// Fixture: the swings' table id.
    const TABLE: i32 = 104;

    /// A table 104 of these row IDs and (ID, column, value) cells.
    fn cells(ids: &[i32], cells: &[(i32, &str, i32)]) -> crate::test_support::TableRows {
        let mut table = crate::test_support::TableRows::default().ids(TABLE, ids);
        for &(id, column, value) in cells {
            table = table.int(TABLE, column, id, value);
        }
        table
    }

    /// While a table is loaded, each column's width counts every row numbered from 0 up to the row count that has the
    /// column, row 0 and a row whose other column is missing included: a result that fits the field so sized is looked
    /// up as itself, one too wide for it runs into the hands' bits. [`GetColumnBitWidth` 0x00A3A260 through
    /// `ComputeColumnWidths` 0x00A3AE10, before `Load`'s (0x00A3B240) row loop from 1; `PackKey` 0x00A3A340]
    #[test]
    fn load_0x00a3b240_sizes_a_column_by_row_0_and_half_read_rows_too() {
        let filed = [(1, "WeaponWield", 1), (1, "AttackerResult", 1)];
        let plain = cells(&[0, 1], &filed);
        let row_0 = cells(&[0, 1], &[filed.as_slice(), &[(0, "AttackerResult", 8)]].concat());
        let half_read = cells(&[0, 1, 2], &[filed.as_slice(), &[(2, "AttackerResult", 4)]].concat());
        for (case, data, found_by_3) in [
            ("plain", plain, vec![1]),
            ("row 0's 8", row_0, vec![]),
            ("row 2's 4", half_read, vec![]),
        ] {
            let t = CombatAnimTable::load(&data, TABLE, SWING);
            let key = |result: u32| t.pack_key_from_lists([&[1], &[result], &[]]) as i32;
            assert_eq!(t.rows(key(1)), [1], "{case}");
            assert_eq!(t.rows(key(3)), found_by_3.as_slice(), "{case}");
        }
    }

    /// `Load` (0x00A3B240) reads by row ID, its counter from 1 below the row count: in a table of IDs 0, 2 and 5 it
    /// reads IDs 1 (none) and 2, never 5.
    #[test]
    fn load_0x00a3b240_reads_rows_by_id_below_the_count() {
        let data = cells(
            &[0, 2, 5],
            &[
                (2, "WeaponWield", 1),
                (2, "AttackerResult", 1),
                (5, "WeaponWield", 1),
                (5, "AttackerResult", 1),
            ],
        );
        let t = CombatAnimTable::load(&data, TABLE, SWING);
        assert_eq!(t.rows(t.pack_key_from_lists([&[1], &[1], &[]]) as i32), [2]);
    }

    /// `PickRandomRow` (0x00A3A4A0): no rows 0 and no draw, one row it with no draw, more `rand() % n`.
    #[test]
    fn pick_random_row_0x00a3a4a0_draws_only_among_two_or_more() {
        let t = CombatAnimTable::of_rows(&[swing(1, 1, 1), swing(2, 1, 1), swing(3, 1, 3)]);
        let key = |second| t.pack_key_from_lists([&[1], &[second], &[]]) as i32;
        let mut none = || -> u32 { panic!("no draw") };
        assert_eq!(t.pick_random_row(key(2), &mut none), 0);
        assert_eq!(t.pick_random_row(key(3), &mut none), 3);
        assert_eq!(t.pick_random_row(key(1), &mut || 5), 2);
    }

    /// `ReadRowColumns` (0x00A3AEF0) reads every column, the row only where all read, the values in the columns' order
    /// and a negative one as its bits; a field of no columns reads with none.
    #[test]
    fn read_row_columns_0x00a3aef0_reads_all_or_nothing() {
        let data = crate::test_support::TableRows::default()
            .int(TABLE, "WeaponWield", 1, 2)
            .int(TABLE, "AttackerResult", 1, -1)
            .ids(TABLE, &[0, 1]);
        assert_eq!(
            read_row_columns(
                &data,
                1,
                &[nosynccombatanims::attacker_result, nosynccombatanims::weapon_wield]
            ),
            Some(vec![0xFFFF_FFFF, 2])
        );
        assert_eq!(
            read_row_columns(
                &data,
                1,
                &[nosynccombatanims::weapon_wield, syncdeathanimations::position]
            ),
            None
        );
        assert_eq!(read_row_columns(&data, 1, &[]), Some(Vec::new()));
    }
}
