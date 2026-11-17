//! Which clip a melee swing plays.
//!
//! When the scripts have decided a blow, the swing merges the two hands' results into one and looks for the rows of the
//! combat animation table (table 104) made for that result and for the hands that struck. Where several rows fit, the
//! attacker plays one at random, but never the one it played last for the same result and hands: a fighter trading
//! blows does not repeat one swing.
//!
//! In order, for one swing ([`CombatAnimPicker::pick`]):
//! 1. the table is read, once, the first time any creature swings;
//! 2. the rows that fit the swing's result and hands are listed in the table's order;
//! 3. one row is drawn from the list, past the attacker's last pick for the same key, and kept as its last pick;
//! 4. the row's animation is answered; the swing plays it where the creature has the clip, else Attack v1.
//!
//! The exe keeps the table and every attacker's last pick in one object of the sub-action handler
//! (`CombatAnimPicker::CombatAnimPicker` 0x007AAA50: a `CombatAnimTable` and a map by attacker id), loaded by
//! `CSSubActionHandler::Initialize` (0x007AB8D0) and asked by `CSSubActionHandler::Swing` (0x007A87C0) through
//! `CombatAnimTable::PickNonRepeating` (0x00A3AFE0). Here it is the world's [`crate::world::World::swing_rows`]: the
//! last picks are the game's, by attacker id, and outlive a creature's figure being built again.

use crate::game::performing::SwingPick;
use crate::game::swing::CombatAnimTable;
use crate::random::Randoms;
use crate::world::game::Data;
use std::collections::BTreeMap;

/// The swings' animation table and each attacker's last pick from it (`CombatAnimPicker`, 0x007AAA50).
#[derive(Clone, Debug, Default)]
pub struct CombatAnimPicker {
    /// Table 104 as `CombatAnimTable::Load` (0x00A3B240) read it; none until the first swing.
    table: Option<CombatAnimTable>,
    /// Each attacker's last pick, by its id (the map `PickNonRepeating` reads and writes, 0x00A3B01C and 0x00A3B093).
    last: BTreeMap<u32, SwingPick>,
}

impl CombatAnimPicker {
    /// The animation `attacker`'s swing plays for its merged `result` and the `hands` that struck
    /// (`CombatAnimTable::PickNonRepeating` 0x00A3AFE0, called by `CSSubActionHandler::Swing` at 0x007A8A2D): a row of the
    /// table for that key, never the attacker's last for the same key where the key has more than one row. The draws are
    /// the C runtime's `rand()`, `random`'s shared stream. With no tables at hand nothing fits and the table's row 0
    /// answers, as for any key with no rows.
    pub fn pick(
        &mut self,
        data: Option<&dyn Data>,
        attacker: u32,
        result: i32,
        hands: u8,
        random: &mut Randoms,
    ) -> i32 {
        let unread = CombatAnimTable::default();
        let table = match data {
            Some(data) => &*self.table.get_or_insert_with(|| CombatAnimTable::load(data)),
            None => self.table.as_ref().unwrap_or(&unread),
        };
        self.last
            .entry(attacker)
            .or_default()
            .pick_non_repeating(table, result, hands, || random.crt_rand())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::swing::{NO_LIST_ANSWER, SWING_TABLE};
    use crate::test_support::TableRows;

    /// A main hand's hit and the mask of a creature that holds one weapon, as the swing gives them.
    const HIT: i32 = 1;
    const MAIN_HAND: u8 = 1;
    /// The animations of the fixture's three rows for a main hand's hit.
    const HIT_ROWS: [i32; 3] = [10, 11, 12];

    /// Table 104 with three rows for a main hand's hit.
    fn three_hits() -> TableRows {
        let mut table = TableRows::default();
        let mut ids = vec![NO_LIST_ANSWER];
        for (index, animation) in HIT_ROWS.into_iter().enumerate() {
            let row = index as i32 + 1;
            ids.push(row);
            table = table
                .int(SWING_TABLE, "WeaponWield", row, i32::from(MAIN_HAND))
                .int(SWING_TABLE, "AttackerResult", row, HIT)
                .int(SWING_TABLE, "AttackerAnimation", row, animation);
        }
        table.ids(SWING_TABLE, &ids)
    }

    /// `PickNonRepeating` (0x00A3AFE0) keeps the last pick by attacker id (0x00A3B01C): one attacker's swings never
    /// repeat a row, while another attacker's pick between them changes nothing for the first.
    #[test]
    fn each_attacker_keeps_its_own_last_pick() {
        let data = three_hits();
        let mut picker = CombatAnimPicker::default();
        let mut random = Randoms::default();
        let (first, second) = (7, 8);
        let mut last = picker.pick(Some(&data), first, HIT, MAIN_HAND, &mut random);
        for _ in 0..50 {
            picker.pick(Some(&data), second, HIT, MAIN_HAND, &mut random);
            let next = picker.pick(Some(&data), first, HIT, MAIN_HAND, &mut random);
            assert!(HIT_ROWS.contains(&next));
            assert_ne!(next, last, "the first attacker repeats a row");
            last = next;
        }
    }

    /// The table is read once (`CombatAnimTable::Load` 0x00A3B240, from the handler's `Initialize` 0x007AB8D0): a later
    /// swing picks from the rows first read.
    #[test]
    fn the_table_is_read_at_the_first_swing_and_kept() {
        let data = three_hits();
        let mut picker = CombatAnimPicker::default();
        let mut random = Randoms::default();
        picker.pick(Some(&data), 7, HIT, MAIN_HAND, &mut random);
        let later = picker.pick(Some(&TableRows::default()), 7, HIT, MAIN_HAND, &mut random);
        assert!(HIT_ROWS.contains(&later));
    }
}
