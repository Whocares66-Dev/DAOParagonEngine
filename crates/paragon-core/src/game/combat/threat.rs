//! A creature's threat table: whom it hates in a fight, and how much.
//!
//! The scripts decide who is hated: a blow, a spell or a taunt adds to an enemy's threat, and the AI attacks the enemy
//! at the head of the table. The engine adds two things of its own: hatred cools with time, and an enemy close by is
//! hated more. The table is the creature's (`CCCombatData`'s vector at +0xC, entries of 12 bytes); a save holds none of
//! it.
//!
//! An entry is an enemy's id, its threat (the scripts', never below 0) and its proximity (the engine's, rewritten at
//! each update). What every reader and the order see is the two added: [`ThreatEntry::hatred`].
//!
//! What happens, in order:
//! 1. a script changes an enemy's threat ([`ThreatTable::change`], `UpdateThreatTable` 0x00741D80): a listed enemy's
//!    threat moves by the change; a new enemy is listed, but a table of five takes a sixth only when its change is at
//!    least the fifth's hatred, and a table of six loses one at once; the table is sorted;
//! 2. at each update of a creature in combat ([`threat_update`], `CCCreature::UpdateThreatTable` 0x006AB620 and
//!    `ThreatTable::UpdateAndSort` 0x00741AC0) every threat moves by the creature's decrease rate (property 40,
//!    negative) times the update's seconds, floored at 0, every proximity is worked out again from where the enemy
//!    stands, and the table is sorted;
//! 3. the scripts read it: the size, the enemy and the hatred at an index (0 the most hated), the hatred of an enemy
//!    (`ScriptBackend::ForScript_GetThreatEnemy` 0x00740CC0, `GetThreatValueByIndex` 0x00740D10,
//!    `GetThreatValueByObjectID` 0x00740FA0);
//! 4. a script clears one enemy ([`ThreatTable::clear_enemy`], 0x00741900) or the whole table ([`ThreatTable::clear`],
//!    `ClearThreatTable` 0x00673030).
//!
//! An enemy is found by `ThreatTable::FindEntryIndex` (0x00740D70), which walks the whole table and answers the last
//! match: the scripts never list one enemy twice, but where a table does, the later entry is the one changed, read and
//! cleared.

use crate::ai::ai_slice;
use crate::game::Game;
use crate::game::combat::CreatureData;
use crate::world::properties::TOTAL;
use crate::world::properties::set::CreatureProperties;
use crate::world::state::object::place::Place;
use crate::world::state::object::{Object, ObjectType};
use crate::world::state::object_table::Objects;

/// `PROPERTY_SIMPLE_THREAT_DECREASE_RATE`: the threat every entry gains each second, negative (-0.5 by the scripts'
/// `AS_SetCommonStats`); the property's total, its modifier counted (`UpdateThreatTable` 0x006AB679).
const THREAT_DECREASE_RATE: i32 = 40;
/// `ThreatTable::s_proximityRange` (the float at 0x00C0CA70, read at 0x00741C1E): the flat distance inside which an
/// enemy is hated for being close.
const PROXIMITY_RANGE: f32 = 60.0;
/// `ThreatTable::s_proximityMax` (the float at 0x00C0CA6C, `FMUL` at 0x00741C33): what an enemy at no distance adds.
const PROXIMITY_BONUS: f32 = 100.0;
/// The table's size at which a new enemy must outweigh the last-ranked to be listed (`UpdateThreatTable` 0x00741E13).
const FULL: usize = 5;

/// One enemy's entry: who, the scripts' threat (+4) and the engine's proximity term (+8).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThreatEntry {
    enemy: u32,
    threat: f32,
    proximity: f32,
}

impl ThreatEntry {
    /// The enemy's object id, matched as a number: an id no object has, or OBJECT_INVALID, is an entry like any other.
    pub fn enemy(&self) -> u32 {
        self.enemy
    }

    /// What every reader and the sort take: the threat plus the proximity (0x00740D45, 0x00740FE2, the sort's less).
    pub fn hatred(&self) -> f32 {
        self.threat + self.proximity
    }
}

/// A creature's threat table, most hated first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ThreatTable {
    entries: Vec<ThreatEntry>,
}

impl ThreatTable {
    /// How many enemies are listed (`GetThreatTableSize` 0x0066CBA0).
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The entry at `index`, 0 the most hated; none past the end (the exe's reads give the shared empty entry
    /// 0x00C0CA74 then, {-1, 0, 0}).
    pub fn at(&self, index: usize) -> Option<&ThreatEntry> {
        self.entries.get(index)
    }

    /// The hatred of `enemy`, 0 where it is not listed (`ForScript_GetThreatValueByObjectID` 0x00740FA0).
    pub fn hatred_of(&self, enemy: u32) -> f32 {
        self.find(enemy).map_or(0.0, |i| self.entries[i].hatred())
    }

    /// The entries in order, for the remote control's view.
    pub fn entries(&self) -> &[ThreatEntry] {
        &self.entries
    }

    /// A script's change to an enemy's threat (`ScriptBackend::ForScript_UpdateThreatTable` 0x00741D80).
    ///
    /// The cap is the exe's, one past what it means: a table of five takes a newcomer only when its change is at least
    /// the fifth's hatred (refused, the table is left unsorted), so the table reaches six; from six the entry at index
    /// count - 1, of the count before the change, is erased after the sort (`ThreatTable::RemoveAt` 0x00741840): the
    /// last-ranked where a listed enemy's threat changed, but the second-to-last where a newcomer made the table seven
    /// (no test of the fifth's hatred stops it at six), so the last-ranked of seven stays and the table keeps six.
    pub fn change(&mut self, enemy: u32, change: f32) {
        let before = self.entries.len();
        match self.find(enemy) {
            Some(i) => {
                let entry = &mut self.entries[i];
                entry.threat = floor_at_zero(entry.threat + change);
            }
            // 0x00741E33 `FCOMPP`, `TEST AH, 0x41`: refused only when the fifth's hatred is strictly above the change.
            None if before == FULL && change < self.entries[FULL - 1].hatred() => return,
            // `ThreatTable::Resize` (0x00670BA0) appends {-1, 0, 0}; the id and the threat are written over it.
            None => self.entries.push(ThreatEntry {
                enemy,
                threat: floor_at_zero(change),
                proximity: 0.0,
            }),
        }
        self.sort();
        if before > FULL {
            self.entries.remove(before - 1);
        }
    }

    /// One enemy's entry erased, the others kept in their order and not sorted again (`ForScript_ClearEnemyThreat`
    /// 0x00741900, `ThreatTable::RemoveAt` 0x00741840); an enemy not listed, nothing.
    pub fn clear_enemy(&mut self, enemy: u32) {
        if let Some(i) = self.find(enemy) {
            self.entries.remove(i);
        }
    }

    /// Every entry erased (`ClearThreatTable` 0x00673030: `ThreatTable::Resize` to 0).
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// `ThreatTable::UpdateAndSort` (0x00741AC0): every threat moved by `by`, floored at 0, and every proximity
    /// recomputed for its enemy before sorting the table.
    fn cool_and_sort(&mut self, by: f32, mut enemy_proximity: impl FnMut(u32) -> f32) {
        for entry in &mut self.entries {
            entry.threat = floor_at_zero(entry.threat + by);
            entry.proximity = enemy_proximity(entry.enemy);
        }
        self.sort();
    }

    /// `ThreatTable::FindEntryIndex` (0x00740D70): the last entry of the enemy.
    fn find(&self, enemy: u32) -> Option<usize> {
        self.entries.iter().rposition(|e| e.enemy == enemy)
    }

    /// Most hated first (`ThreatTable::Sort` 0x00741A60: 0x00741920 to MSVC's `std::sort`, which below 33 entries is
    /// the insertion sort 0x00741610 alone): an entry moves ahead of another only when its hatred is strictly greater,
    /// so equal entries keep their order.
    fn sort(&mut self) {
        self.entries.sort_by(|a, b| b.hatred().total_cmp(&a.hatred()));
    }

    /// A table of {enemy, threat, proximity} entries as given, for a test's setup.
    #[cfg(test)]
    pub(crate) fn from_rows(rows: &[(u32, f32, f32)]) -> Self {
        Self {
            entries: rows
                .iter()
                .map(|&(enemy, threat, proximity)| ThreatEntry {
                    enemy,
                    threat,
                    proximity,
                })
                .collect(),
        }
    }

    /// The entries as {enemy, threat, proximity}, for a test's assertion.
    #[cfg(test)]
    pub(crate) fn rows(&self) -> Vec<(u32, f32, f32)> {
        self.entries.iter().map(|e| (e.enemy, e.threat, e.proximity)).collect()
    }
}

/// 0x00741DF8, 0x00741E6E, 0x00741B20 (`FCOM` with 0.0, `TEST AH, 5`): a value below 0 is 0; a NaN is kept.
fn floor_at_zero(v: f32) -> f32 {
    if v < 0.0 { 0.0 } else { v }
}

/// A creature's threat table at its update (`CCCreature::UpdateThreatTable` 0x006AB620, called at 0x006BE7EE in the
/// update's statue block, which the creature's turn decides): only while its combat state is not 0, dead or alive (the
/// one test, 0x006AB62C); `update_ms` is the creature's update milliseconds (`ObjectTimer` +8, computed once at the head
/// of `statue_block`).
pub fn threat_update(game: &mut Game<'_>, id: u32, update_ms: f32) {
    crate::world::properties::read_property_tables(game.world, game.tables);
    let world = &mut *game.world;
    let Some(entity) = world.entity_of(id) else { return };
    let ecs = world.ecs_mut();
    let (Some(_), Some(place), Some(properties), Some(c)) = (
        ecs.get::<Object>(entity),
        ecs.get::<Place>(entity),
        ecs.get::<CreatureProperties>(entity),
        ecs.get::<CreatureData>(entity),
    ) else {
        return;
    };
    if c.combat.threat().is_empty() || c.combat.state().is_out() {
        return;
    }
    // The seconds (`secs_of_ms`, 0x006AB6A3) times the rate, a float (0x006AB6BB-0x006AB6BF).
    let by = ai_slice::secs_of_ms(update_ms) * properties.value(THREAT_DECREASE_RATE, TOTAL);
    let at = place.position;
    // Keep the entries' allocation while releasing the creature borrow for the enemy lookups.
    let mut table = std::mem::take(ecs.get_mut::<CreatureData>(entity).unwrap().combat.threat_mut());
    // Only a creature (`GetCreatureById` at 0x00741B7E) is hated for being close; anything else, and an id no object
    // has, gets 0.
    let ecs = world.ecs();
    let objects = ecs.resource::<Objects>();
    table.cool_and_sort(by, |enemy| {
        objects
            .entity(enemy)
            .filter(|&enemy| ecs.get::<Object>(enemy).is_some_and(|o| o.kind == ObjectType::Creature))
            .and_then(|enemy| ecs.get::<Place>(enemy))
            .map_or(0.0, |place| proximity(at, place.position))
    });
    *world
        .ecs_mut()
        .get_mut::<CreatureData>(entity)
        .unwrap()
        .combat
        .threat_mut() = table;
}

/// How much an enemy at `enemy` is hated for being close to a creature at `at` (0x00741B90-0x00741C39): the flat
/// distance (z takes no part, `FLDZ` squared at 0x00741BA7); under the range, (range - d) / range of the bonus, falling
/// in a line from the whole bonus at no distance; at the range or beyond, and for a NaN distance, 0. The exe's floor of
/// the term at 0 (0x00741C73) and its second root where the first is not below 0 change nothing a root under the range
/// can give.
fn proximity(at: crate::math::Vec3, enemy: crate::math::Vec3) -> f32 {
    let (dx, dy) = (at.x - enemy.x, at.y - enemy.y);
    let d = (dx * dx + dy * dy).sqrt();
    if d < PROXIMITY_RANGE {
        (PROXIMITY_RANGE - d) / PROXIMITY_RANGE * PROXIMITY_BONUS
    } else {
        0.0
    }
}

/// Every creature's threat update through the production world-pass driver (`frame::update_creatures` ->
/// `statue_block` -> `threat_update`), so tests follow the same AI-slice stage order as production.
/// Holds the slice clock at 0 so debug wall-clock time never slices creatures out of their level budget.
#[cfg(test)]
pub(crate) fn decay_threat(game: &mut Game<'_>, ms: f32) {
    game.world.slice_mut().set_clock(|| 0);
    crate::frame::update_creatures(game, ms, false, &crate::frame::OpenHost, &mut |_, _| {});
}
