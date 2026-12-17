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

use crate::game::combat::attack::combat_anim_table::{Columns, CombatAnimTable};
use crate::game::combat::attack::{RESULT_BACKSTAB, RESULT_HIT, RESULT_MISS};
use crate::game::swing::{NO_LIST_ANSWER, SWING_TABLE};
use crate::random::Randoms;
use crate::tables::{combat_anim_row_count, nosynccombatanims};
use crate::world::game::Data;
use std::collections::{BTreeMap, HashSet};

/// Table 104's columns as `CSSubActionHandler::Initialize` (0x007AB8D0, the `Load` call at 0x007ABC79) hands them: the
/// first field WeaponWield (0x1DE44006), the second AttackerResult (0xE4D64BCE), the third none (TargetResult is never
/// read). The swing (`CSSubActionHandler::Swing` 0x007A87C0) fills its lists the same way round: the hands' mask first,
/// the merged result second, the third empty (0x007A89CB..0x007A8A0A).
const SWING_COLUMNS: Columns<'static> = [
    &[nosynccombatanims::weapon_wield],
    &[nosynccombatanims::attacker_result],
    &[],
];

/// The swings' animation table and each attacker's last pick from it (`CombatAnimPicker`, 0x007AAA50).
#[derive(Clone, Debug, Default, bevy_ecs::resource::Resource)]
pub struct CombatAnimPicker {
    /// Table 104 as `CombatAnimTable::Load` (0x00A3B240) filed it; none until the first swing.
    table: Option<CombatAnimTable>,
    /// Each attacker's last pick, (index among its key's rows, the key), by its id (`lastPickByAttacker`, +0x50, which
    /// `PickNonRepeating` reads at 0x00A3B01C and writes at 0x00A3B093); an attacker with none reads the map's default
    /// (0, 0), the constructor's (0x007AAAAF..0x007AAAB2).
    last: BTreeMap<u32, (u32, u32)>,
}

impl crate::world::World {
    /// The swings' animation table and each attacker's last pick from it ([`CombatAnimPicker`]), a resource of the
    /// rules' world.
    pub fn swing_rows(&self) -> &CombatAnimPicker {
        self.ecs().resource::<CombatAnimPicker>()
    }

    /// [`Self::swing_rows`], to change it.
    pub fn swing_rows_mut(&mut self) -> &mut CombatAnimPicker {
        self.ecs_mut().resource_mut::<CombatAnimPicker>().into_inner()
    }
}

/// `CombatAnimTable::PickNonRepeating` (0x00A3AFE0): a row of `table`'s list for `key`, never `attacker`'s last for the
/// same key where the list holds more than one. No list, or an empty one, answers the table's row 0
/// ([`NO_LIST_ANSWER`], `XOR EAX, EAX` at 0x00A3B0C6) and one row that row, neither drawing nor keeping anything (`JBE`
/// at 0x00A3B047). With more, the attacker's kept (index, key) read: the same key steps on from the kept index by 1
/// with two rows and by `rand() % (n - 2) + 1` with more (0x00A3B04F..0x00A3B079), never the last nor, with more than
/// two, the one before it; another key takes `rand() % n` (0x00A3B06E); either way (index, key) is kept
/// (0x00A3B08B..0x00A3B093). The draws are `rand`'s, the C runtime's.
fn pick_non_repeating(
    table: &CombatAnimTable,
    last: &mut BTreeMap<u32, (u32, u32)>,
    key: i32,
    attacker: u32,
    mut rand: impl FnMut() -> u32,
) -> i32 {
    let list = table.rows(key);
    if list.is_empty() {
        return NO_LIST_ANSWER;
    }
    let count = list.len() as u32;
    if count == 1 {
        return list[0];
    }
    let key = key as u32;
    let kept = last.entry(attacker).or_default();
    let (kept_index, kept_key) = *kept;
    let index = if kept_key == key {
        let step = if count > 2 { rand() % (count - 2) + 1 } else { 1 };
        kept_index.wrapping_add(step) % count
    } else {
        rand() % count
    };
    *kept = (index, key);
    list[index as usize]
}

impl CombatAnimPicker {
    /// The animation `attacker`'s swing plays for its merged `result` and the `hands` that struck: `PickAnimation`
    /// (0x00A3B0D0, called by `CSSubActionHandler::Swing` at 0x007A8A2D) packs the lists into the key and hands it to
    /// [`pick_non_repeating`]; the swing reads the row's AttackerAnimation (0x007A8A47), 0 where it has none. The table
    /// is filed once, at the first pick (the exe's at the handler's `Initialize`; the tables are the game's, the same
    /// at every read); where the tables give it no rows nothing fits and row 0 answers, as for any key with no rows.
    pub fn pick(&mut self, data: &dyn Data, attacker: u32, result: i32, hands: u8, random: &mut Randoms) -> i32 {
        let table = &*self
            .table
            .get_or_insert_with(|| CombatAnimTable::load(data, SWING_TABLE, SWING_COLUMNS));
        let key = table.pack_key_from_lists([&[u32::from(hands)], &[result as u32], &[]]) as i32;
        let row = pick_non_repeating(table, &mut self.last, key, attacker, || random.crt_rand());
        nosynccombatanims::attacker_animation(data, row)
    }
}

/// The animations of the rows of table 104 a swing can play, in the table's order and once each: the rows `Load`
/// (0x00A3B240) files (both key columns read, [`super::combat_anim_table::read_row_columns`]) whose AttackerResult is one a swing is picked by
/// (1, 3 or 9, the results `CCCreature::GetSwingResults` 0x006A40D0 hands the pick, 0x006A4137..0x006A416C: a hit, a
/// miss, a backstab; a deathblow's 4 never is). Paragon's own reading, for the clips a creature is given for its
/// swings: no function of the exe gathers them.
pub fn swing_animations(data: &dyn Data) -> Vec<i32> {
    let count = combat_anim_row_count(data, SWING_TABLE);
    let mut animations = Vec::new();
    let mut seen = HashSet::new();
    for row in 1..count {
        if nosynccombatanims::weapon_wield(data, row).is_none() {
            continue;
        }
        if matches!(
            nosynccombatanims::attacker_result(data, row),
            Some(RESULT_HIT | RESULT_MISS | RESULT_BACKSTAB)
        ) {
            let animation = nosynccombatanims::attacker_animation(data, row);
            if seen.insert(animation) {
                animations.push(animation);
            }
        }
    }
    animations
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A draw that must not be made.
    fn no_draw() -> u32 {
        panic!("rand() is not called here")
    }

    /// A swing table's rows by ID: four for a main-hand hit (1, 3, 5, 7), two for a main-hand miss (2, 6), one for an
    /// off-hand hit (4), none for an off-hand miss.
    fn table() -> CombatAnimTable {
        let row = |id: i32, hands: u32, result: u32| (id, [vec![hands], vec![result], Vec::new()]);
        CombatAnimTable::of_rows(&[
            row(1, 1, 1),
            row(2, 1, 3),
            row(3, 1, 1),
            row(4, 2, 1),
            row(5, 1, 1),
            row(6, 1, 3),
            row(7, 1, 1),
        ])
    }

    /// The key of the hands and the result (`PackKeyFromLists` 0x00A3A440, the hands above).
    fn key(t: &CombatAnimTable, hands: u32, result: u32) -> i32 {
        t.pack_key_from_lists([&[hands], &[result], &[]]) as i32
    }

    /// `PickNonRepeating` (0x00A3AFE0): no rows answer row 0, one row that row, neither drawing nor keeping; the row is
    /// the one at the index in the key's list.
    #[test]
    fn pick_non_repeating_0x00a3afe0_no_rows_and_one_row_draw_nothing() {
        let t = table();
        let mut last = BTreeMap::new();
        assert_eq!(
            pick_non_repeating(&t, &mut last, key(&t, 2, 3), 7, no_draw),
            NO_LIST_ANSWER
        );
        assert_eq!(pick_non_repeating(&t, &mut last, key(&t, 2, 1), 7, no_draw), 4);
        assert!(last.is_empty(), "nothing kept");
        let rows: Vec<i32> = (0..4)
            .map(|draw| pick_non_repeating(&t, &mut BTreeMap::new(), key(&t, 1, 1), 7, || draw))
            .collect();
        assert_eq!(rows, [1, 3, 5, 7]);
    }

    /// `PickNonRepeating` (0x00A3AFE0): another key draws `rand() % n`; the same key with two rows alternates with no
    /// draw, with more steps by `rand() % (n - 2) + 1`, never the last nor the one before it; another key replaces the
    /// kept one.
    #[test]
    fn pick_non_repeating_0x00a3afe0_steps_past_the_last_of_the_same_key() {
        let t = table();
        let (hits, misses) = (key(&t, 1, 1), key(&t, 1, 3));
        let mut last = BTreeMap::new();
        assert_eq!(pick_non_repeating(&t, &mut last, misses, 7, || 1), 6);
        assert_eq!(pick_non_repeating(&t, &mut last, misses, 7, no_draw), 2);
        assert_eq!(pick_non_repeating(&t, &mut last, misses, 7, no_draw), 6);
        assert_eq!(pick_non_repeating(&t, &mut last, hits, 7, || 7), 7, "7 % 4: index 3");
        // (3 + 0 % 2 + 1) % 4 = 0, then (0 + 1 % 2 + 1) % 4 = 2.
        assert_eq!(pick_non_repeating(&t, &mut last, hits, 7, || 0), 1);
        assert_eq!(pick_non_repeating(&t, &mut last, hits, 7, || 1), 5);
        assert_eq!(last[&7], (2, hits as u32));
        assert_eq!(
            pick_non_repeating(&t, &mut last, misses, 7, || 0),
            2,
            "another key: drawn afresh"
        );
        assert_eq!(last[&7], (0, misses as u32));
    }

    /// `PickNonRepeating` (0x00A3AFE0) keeps a pick per attacker (the map at +0x50 by attacker id), the default entry
    /// (0, 0) for one with none, and draws from the shared C runtime stream.
    #[test]
    fn pick_non_repeating_0x00a3afe0_keeps_a_pick_per_attacker_and_draws_the_crt() {
        let t = table();
        let hits = key(&t, 1, 1);
        let mut last = BTreeMap::new();
        assert_eq!(pick_non_repeating(&t, &mut last, hits, 7, || 2), 5);
        assert_eq!(
            pick_non_repeating(&t, &mut last, hits, 8, || 2),
            5,
            "a fresh pick for another attacker"
        );
        let mut stream = Randoms::default();
        let mut expected = stream;
        expected.crt_rand();
        let row = pick_non_repeating(&t, &mut BTreeMap::new(), hits, 9, || stream.crt_rand());
        assert_eq!(row, 3, "seed 1 draws 41, selecting the second hit");
        assert_eq!(stream, expected, "one draw");
    }

    /// The swings' clips are the hit, miss and backstab rows' animations in the table's order, once each; a deathblow's
    /// row and a row whose key columns do not both read are not among them.
    #[test]
    fn a_creatures_swings_are_the_hit_miss_and_backstab_rows() {
        let mut data = crate::test_support::TableRows::default();
        for (row, hands, result, animation) in [
            (1, 1, 1, 107),
            (2, 2, 3, 105),
            (3, 1, 1, 107),
            (4, 0, 9, 2006),
            (5, 0, 4, 0),
        ] {
            data = data
                .int(SWING_TABLE, "WeaponWield", row, hands)
                .int(SWING_TABLE, "AttackerResult", row, result)
                .int(SWING_TABLE, "AttackerAnimation", row, animation);
        }
        let data = data
            .int(SWING_TABLE, "AttackerResult", 6, 1)
            .int(SWING_TABLE, "AttackerAnimation", 6, 300)
            .ids(SWING_TABLE, &[0, 1, 2, 3, 4, 5, 6]);
        assert_eq!(swing_animations(&data), [107, 105, 2006]);
    }
}
