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
#[derive(Clone, Debug, Default, bevy_ecs::resource::Resource)]
pub struct CombatAnimPicker {
    /// Table 104 as `CombatAnimTable::Load` (0x00A3B240) read it; none until the first swing.
    table: Option<CombatAnimTable>,
    /// Each attacker's last pick, by its id (the map `PickNonRepeating` reads and writes, 0x00A3B01C and 0x00A3B093).
    last: BTreeMap<u32, SwingPick>,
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

impl CombatAnimPicker {
    /// The animation `attacker`'s swing plays for its merged `result` and the `hands` that struck
    /// (`CombatAnimTable::PickNonRepeating` 0x00A3AFE0, called by `CSSubActionHandler::Swing` at 0x007A8A2D): a row of the
    /// table for that key, never the attacker's last for the same key where the key has more than one row. The draws are
    /// the C runtime's `rand()`, `random`'s shared stream. The table is read once, at the first pick; where the tables give it
    /// no rows nothing fits and row 0 answers, as for any key with no rows.
    pub fn pick(&mut self, data: &dyn Data, attacker: u32, result: i32, hands: u8, random: &mut Randoms) -> i32 {
        let table = &*self.table.get_or_insert_with(|| CombatAnimTable::load(data));
        self.last
            .entry(attacker)
            .or_default()
            .pick_non_repeating(table, result, hands, || random.crt_rand())
    }
}
