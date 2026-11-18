//! `CombatAnimTable` over table 102: the key's packing and the random row.

use crate::game::swing;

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
            swing::column_bit_width(rows.iter().map(|(_, k)| column(k)).max().unwrap_or(0))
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
