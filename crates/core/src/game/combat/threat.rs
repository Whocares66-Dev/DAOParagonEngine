//! A creature's threat table: whom it hates in a fight, and how much.
//!
//! The scripts decide who is hated: a blow, a spell or a taunt adds to an enemy's threat, and the AI attacks the enemy at
//! the head of the table. The engine adds two things of its own: hatred cools with time, and an enemy close by is hated
//! more. The table is the creature's (`CCCombatData`'s vector at +0xC, entries of 12 bytes); a save holds none of it.
//!
//! An entry is an enemy's id, its threat (the scripts', never below 0) and its proximity (the engine's, rewritten at each
//! update). What every reader and the order see is the two added: [`ThreatEntry::hatred`].
//!
//! What happens, in order:
//! 1. a script changes an enemy's threat ([`ThreatTable::change`], `UpdateThreatTable` 0x00741D80): a listed enemy's
//!    threat moves by the change; a new enemy is listed, but a table of five takes a sixth only when its change is at
//!    least the fifth's hatred, and a table of six loses one at once; the table is sorted;
//! 2. at each update of a creature in combat ([`threat_update`], `CCCreature::UpdateThreatTable` 0x006AB620 and
//!    `ThreatTable::UpdateAndSort` 0x00741AC0) every threat moves by the creature's decrease rate (property 40, negative)
//!    times the update's seconds, floored at 0, every proximity is worked out again from where the enemy stands, and the
//!    table is sorted;
//! 3. the scripts read it: the size, the enemy and the hatred at an index (0 the most hated), the hatred of an enemy
//!    (`ScriptBackend::ForScript_GetThreatEnemy` 0x00740CC0, `GetThreatValueByIndex` 0x00740D10,
//!    `GetThreatValueByObjectID` 0x00740FA0);
//! 4. a script clears one enemy ([`ThreatTable::clear_enemy`], 0x00741900) or the whole table ([`ThreatTable::clear`],
//!    `ClearThreatTable` 0x00673030).
//!
//! An enemy is found by `ThreatTable::FindEntryIndex` (0x00740D70), which walks the whole table and answers the last
//! match: the scripts never list one enemy twice, but where a table does, the later entry is the one changed, read and
//! cleared.

use crate::scripting::commands::Functions;
use crate::world::properties::TOTAL;
use crate::world::state::object::ObjectType;

/// `PROPERTY_SIMPLE_THREAT_DECREASE_RATE`: the threat every entry gains each second, negative (-0.5 by the scripts'
/// `AS_SetCommonStats`); the property's total, its modifier counted (`UpdateThreatTable` 0x006AB679).
const THREAT_DECREASE_RATE: i32 = 40;
/// `ThreatTable::s_proximityRange` (the float at 0x00C0CA70, read at 0x00741C1E): the flat distance inside which an enemy
/// is hated for being close.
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
    /// the fifth's hatred (refused, the table is left unsorted), so the table reaches six; at six the entry at the old
    /// last index is erased after the sort, which is the last-ranked, newcomer or not.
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

    /// `ThreatTable::UpdateAndSort` (0x00741AC0): every threat moved by `by`, floored at 0; every proximity the next of
    /// `proximities`, entry by entry; the table sorted.
    fn cool_and_sort(&mut self, by: f32, proximities: impl IntoIterator<Item = f32>) {
        for (entry, proximity) in self.entries.iter_mut().zip(proximities) {
            entry.threat = floor_at_zero(entry.threat + by);
            entry.proximity = proximity;
        }
        self.sort();
    }

    /// `ThreatTable::FindEntryIndex` (0x00740D70): the last entry of the enemy.
    fn find(&self, enemy: u32) -> Option<usize> {
        self.entries.iter().rposition(|e| e.enemy == enemy)
    }

    /// Most hated first (`ThreatTable::Sort` 0x00741A60: 0x00741920 to MSVC's `std::sort`, which below 33 entries is the insertion sort 0x00741610 alone):
    /// an entry moves ahead of another only when its hatred is strictly greater, so equal entries keep their order.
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
/// update's statue block, which the creature's turn decides): only while its combat state is not 0, dead or alive (the one
/// test, 0x006AB62C); the update's milliseconds are the creature's own timer's once the pass has given it its time.
pub fn threat_update(f: &mut Functions<'_>, id: u32, ms: f32) {
    f.read_property_tables();
    let world = &mut *f.world;
    let ms = world.update_ms(id, ms);
    let Some(o) = world.get(id) else { return };
    if o.kind != ObjectType::Creature || o.creature.combat.threat().is_empty() || o.creature.combat.state().is_out() {
        return;
    }
    // The seconds (`secs_of_ms`, 0x006AB6A3) times the rate, a float (0x006AB6BB-0x006AB6BF).
    let by = crate::ai::ai_slice::secs_of_ms(ms) * o.properties.value(THREAT_DECREASE_RATE, TOTAL);
    let at = o.position;
    // Only a creature (`GetCreatureById` at 0x00741B7E) is hated for being close; anything else, and an id no object has,
    // gets 0.
    let proximities: Vec<f32> = o
        .creature
        .combat
        .threat()
        .entries
        .iter()
        .map(|e| {
            world
                .get(e.enemy)
                .filter(|x| x.kind == ObjectType::Creature)
                .map_or(0.0, |x| proximity(at, x.position))
        })
        .collect();
    if let Some(o) = world.get_mut(id) {
        o.creature.combat.threat_mut().cool_and_sort(by, proximities);
    }
}

/// How much an enemy at `enemy` is hated for being close to a creature at `at` (0x00741B90-0x00741C39): the flat distance
/// (z takes no part, `FLDZ` squared at 0x00741BA7); under the range, (range - d) / range of the bonus, falling in a line
/// from the whole bonus at no distance; at the range or beyond, and for a NaN distance, 0. The exe's floor of the term at
/// 0 (0x00741C73) and its second root where the first is not below 0 change nothing a root under the range can give.
fn proximity(at: crate::math::Vec3, enemy: crate::math::Vec3) -> f32 {
    let (dx, dy) = (at.x - enemy.x, at.y - enemy.y);
    let d = (dx * dx + dy * dy).sqrt();
    if d < PROXIMITY_RANGE {
        (PROXIMITY_RANGE - d) / PROXIMITY_RANGE * PROXIMITY_BONUS
    } else {
        0.0
    }
}

/// Every creature's threat in the pass's order so far, then the rest by id: what a test of the threat runs in place of the
/// whole loop ([`crate::world_update`]).
#[cfg(test)]
pub(crate) fn decay_threat(f: &mut Functions<'_>, ms: f32) {
    for id in f.world.update_order() {
        if crate::frame::turn_of(f.world, id).is_some_and(|t| t.statue_block) {
            threat_update(f, id, ms);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{PROXIMITY_BONUS, PROXIMITY_RANGE, THREAT_DECREASE_RATE, ThreatTable, threat_update};
    use crate::ai::ai_slice::SECONDS_PER_MS;
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::world::World;
    use crate::world::properties::definitions::Row;
    use crate::world::properties::definitions::Rows;
    use crate::world::properties::property::Kind;
    use crate::world::properties::{BASE, MODIFIER};
    use crate::world::state::object::ObjectType;

    type Entries = Vec<(u32, f32, f32)>;

    /// A script's change to a table: (case, the table before, the enemy, the change, the table after).
    #[test]
    fn a_scripts_change_to_an_enemys_threat() {
        let five: Entries = vec![
            (1, 50.0, 0.0),
            (2, 40.0, 0.0),
            (3, 30.0, 0.0),
            (4, 20.0, 0.0),
            (5, 2.0, 8.0),
        ];
        let mut six = five.clone();
        six.push((6, 1.0, 0.0));
        let unsorted_five: Entries = vec![
            (1, 10.0, 0.0),
            (2, 40.0, 0.0),
            (3, 30.0, 0.0),
            (4, 20.0, 0.0),
            (5, 2.0, 8.0),
        ];
        let cases: Vec<(&str, Entries, u32, f32, Entries)> = vec![
            (
                "a listed enemy's threat moves by the change, its proximity kept (0x00741DE9-0x00741E8F)",
                vec![(1, 10.0, 7.0), (2, 1.0, 0.0)],
                1,
                3.0,
                vec![(1, 13.0, 7.0), (2, 1.0, 0.0)],
            ),
            (
                "of an enemy listed twice the later entry is changed (FindEntryIndex 0x00740D70)",
                vec![(1, 10.0, 0.0), (1, 5.0, 0.0)],
                1,
                2.0,
                vec![(1, 10.0, 0.0), (1, 7.0, 0.0)],
            ),
            (
                "a threat lowered below 0 is 0 (0x00741DF8)",
                vec![(1, 10.0, 4.0), (2, 3.0, 0.0)],
                1,
                -25.0,
                vec![(1, 0.0, 4.0), (2, 3.0, 0.0)],
            ),
            (
                "a new enemy is appended with its change and no proximity",
                vec![(1, 50.0, 0.0), (2, 20.0, 5.0)],
                3,
                4.0,
                vec![(1, 50.0, 0.0), (2, 20.0, 5.0), (3, 4.0, 0.0)],
            ),
            (
                "a new enemy's negative change lists it at 0",
                vec![(1, 5.0, 0.0)],
                2,
                -4.0,
                vec![(1, 5.0, 0.0), (2, 0.0, 0.0)],
            ),
            (
                "the first enemy of an empty table is its only entry",
                vec![],
                7,
                2.0,
                vec![(7, 2.0, 0.0)],
            ),
            (
                "the enemy is not checked: OBJECT_INVALID is an entry",
                vec![],
                OBJECT_INVALID,
                2.0,
                vec![(OBJECT_INVALID, 2.0, 0.0)],
            ),
            (
                "a raised enemy moves ahead (the store at 0x00741E8F before the sort at 0x00741E9A)",
                vec![(1, 10.0, 0.0), (2, 5.0, 0.0)],
                2,
                6.0,
                vec![(2, 11.0, 0.0), (1, 10.0, 0.0)],
            ),
            (
                "a new enemy is sorted into place",
                vec![(1, 10.0, 0.0), (2, 5.0, 0.0)],
                3,
                7.0,
                vec![(1, 10.0, 0.0), (3, 7.0, 0.0), (2, 5.0, 0.0)],
            ),
            (
                "the order is by threat plus proximity, most hated first",
                vec![(1, 10.0, 0.0), (2, 5.0, 30.0), (3, 20.0, 0.0), (4, 0.0, 1.0)],
                4,
                0.0,
                vec![(2, 5.0, 30.0), (3, 20.0, 0.0), (1, 10.0, 0.0), (4, 0.0, 1.0)],
            ),
            (
                "equal hatreds keep their order (the insertion sort 0x00741610 moves only the strictly greater)",
                vec![(1, 5.0, 5.0), (2, 10.0, 0.0), (3, 1.0, 0.0), (4, 0.0, 10.0)],
                3,
                0.0,
                vec![(1, 5.0, 5.0), (2, 10.0, 0.0), (4, 0.0, 10.0), (3, 1.0, 0.0)],
            ),
            (
                "a single entry stays as it is",
                vec![(9, 3.0, 4.0)],
                9,
                0.0,
                vec![(9, 3.0, 4.0)],
            ),
            (
                "at five a newcomer below the fifth's hatred is refused, the table left unsorted (0x00741E13-0x00741E3A)",
                unsorted_five.clone(),
                6,
                9.5,
                unsorted_five,
            ),
            (
                "at five a newcomer equal to the fifth's hatred is listed sixth (TEST AH, 0x41 at 0x00741E37)",
                five.clone(),
                6,
                10.0,
                [five.clone(), vec![(6, 10.0, 0.0)]].concat(),
            ),
            (
                "below five any newcomer is listed (0x00741E16)",
                five[..4].to_vec(),
                5,
                0.0,
                [five[..4].to_vec(), vec![(5, 0.0, 0.0)]].concat(),
            ),
            (
                "at six a change erases the last-ranked after the sort (0x00741E9F-0x00741EAA)",
                six,
                1,
                -100.0,
                vec![
                    (2, 40.0, 0.0),
                    (3, 30.0, 0.0),
                    (4, 20.0, 0.0),
                    (5, 2.0, 8.0),
                    (6, 1.0, 0.0),
                ],
            ),
            (
                "at six a newcomer is sorted first and the sixth-ranked erased, not the newcomer",
                vec![
                    (1, 60.0, 0.0),
                    (2, 50.0, 0.0),
                    (3, 40.0, 0.0),
                    (4, 30.0, 0.0),
                    (5, 20.0, 0.0),
                    (6, 10.0, 0.0),
                ],
                7,
                100.0,
                vec![
                    (7, 100.0, 0.0),
                    (1, 60.0, 0.0),
                    (2, 50.0, 0.0),
                    (3, 40.0, 0.0),
                    (4, 30.0, 0.0),
                    (6, 10.0, 0.0),
                ],
            ),
            (
                "at five a change erases nothing (JBE at 0x00741EA2)",
                five,
                1,
                1.0,
                vec![
                    (1, 51.0, 0.0),
                    (2, 40.0, 0.0),
                    (3, 30.0, 0.0),
                    (4, 20.0, 0.0),
                    (5, 2.0, 8.0),
                ],
            ),
        ];
        for (case, before, enemy, change, after) in cases {
            let mut table = ThreatTable::from_rows(&before);
            table.change(enemy, change);
            assert_eq!(table.rows(), after, "{case}");
        }
    }

    /// `FCOM` with 0.0 and `TEST AH, 5` (0x00741DF8, 0x00741E6E), and an unordered `FCOMPP` at five: a NaN change is
    /// stored as it is, for a listed enemy, a newcomer and a sixth alike.
    #[test]
    fn a_nan_change_is_kept_and_never_refused() {
        let mut table = ThreatTable::from_rows(&[(1, 10.0, 0.0)]);
        table.change(1, f32::NAN);
        assert!(table.rows()[0].1.is_nan());
        let mut table = ThreatTable::default();
        table.change(2, f32::NAN);
        let rows = table.rows();
        assert_eq!((rows.len(), rows[0].0, rows[0].2), (1, 2, 0.0));
        assert!(rows[0].1.is_nan());
        let mut table = ThreatTable::from_rows(&[
            (1, 50.0, 0.0),
            (2, 40.0, 0.0),
            (3, 30.0, 0.0),
            (4, 20.0, 0.0),
            (5, 2.0, 8.0),
        ]);
        table.change(6, f32::NAN);
        assert_eq!(table.len(), 6);
        assert!(table.rows().iter().any(|e| e.0 == 6 && e.1.is_nan()));
    }

    /// A script's clear of one enemy: (case, the table before, the enemy, the table after).
    #[test]
    fn a_scripts_clear_of_one_enemy() {
        let cases: Vec<(&str, Entries, u32, Entries)> = vec![
            (
                "the enemy's entry is erased",
                vec![(1, 6.0, 0.0), (2, 5.0, 2.0), (3, 4.0, 0.0)],
                3,
                vec![(1, 6.0, 0.0), (2, 5.0, 2.0)],
            ),
            (
                "an entry of OBJECT_INVALID is erased like any other (the id compared as a number, 0x00740DE1)",
                vec![(1, 6.0, 0.0), (OBJECT_INVALID, 5.0, 0.0), (3, 4.0, 0.0)],
                OBJECT_INVALID,
                vec![(1, 6.0, 0.0), (3, 4.0, 0.0)],
            ),
            (
                "nothing sorts the table after (RemoveAt 0x00741840)",
                vec![(1, 1.0, 0.0), (2, 9.0, 0.0), (3, 2.0, 0.0), (4, 8.0, 0.0)],
                2,
                vec![(1, 1.0, 0.0), (3, 2.0, 0.0), (4, 8.0, 0.0)],
            ),
            (
                "of an enemy listed twice only the later goes",
                vec![(7, 5.0, 0.0), (2, 4.0, 0.0), (7, 3.0, 1.0), (9, 1.0, 0.0)],
                7,
                vec![(7, 5.0, 0.0), (2, 4.0, 0.0), (9, 1.0, 0.0)],
            ),
            (
                "an enemy not listed changes nothing (JZ at 0x00741910)",
                vec![(1, 1.0, 0.0), (2, 9.0, 0.0)],
                3,
                vec![(1, 1.0, 0.0), (2, 9.0, 0.0)],
            ),
            ("an empty table stays empty", vec![], 3, vec![]),
        ];
        for (case, before, enemy, after) in cases {
            let mut table = ThreatTable::from_rows(&before);
            table.clear_enemy(enemy);
            assert_eq!(table.rows(), after, "{case}");
        }
    }

    /// A world with a creature at the origin, in combat, its threat decrease rate's base `rate`, holding one enemy 90 m
    /// away (no proximity) at threat 20: the creature, the enemy.
    fn in_combat(w: &mut World, rate: f32) -> (u32, u32) {
        let area = w.get(w.hero()).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let e = w.add(ObjectType::Creature, "e", "e", area, Vec3::new(90.0, 0.0, 0.0));
        let o = w.get_mut(c).unwrap();
        o.creature
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        o.properties.store(THREAT_DECREASE_RATE, BASE, rate);
        *o.creature.combat.threat_mut() = ThreatTable::from_rows(&[(e, 20.0, 0.0)]);
        (c, e)
    }

    fn update(w: &mut World, id: u32, ms: f32) {
        threat_update(&mut Functions::new(w), id, ms);
    }

    fn table(w: &World, c: u32) -> Entries {
        w.get(c).unwrap().creature.combat.threat().rows()
    }

    fn set(w: &mut World, c: u32, rows: &[(u32, f32, f32)]) {
        *w.get_mut(c).unwrap().creature.combat.threat_mut() = ThreatTable::from_rows(rows);
    }

    /// An enemy creature at `at` in `c`'s area.
    fn enemy(w: &mut World, c: u32, at: Vec3) -> u32 {
        let area = w.get(c).unwrap().area;
        w.add(ObjectType::Creature, "n", "n", area, at)
    }

    /// The proximity of an enemy `d` m away, flat, under the range.
    fn term(d: f32) -> f32 {
        (PROXIMITY_RANGE - d) / PROXIMITY_RANGE * PROXIMITY_BONUS
    }

    /// 0x006AB626-0x006AB62F: a combat state of 0 leaves the table as it is, neither cooled, nor its proximity rewritten,
    /// nor sorted; the combat state is the one test, so a dead creature in combat is updated.
    #[test]
    fn only_a_creature_in_combat_has_its_table_updated_dead_or_alive() {
        let mut w = World::default();
        let (c, e) = in_combat(&mut w, -0.5);
        let near = enemy(&mut w, c, Vec3::ZERO);
        let before = [(e, 20.0, 7.0), (near, 1.0, 0.0)];
        set(&mut w, c, &before);
        w.get_mut(c)
            .unwrap()
            .creature
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::Out);
        update(&mut w, c, 1000.0);
        assert_eq!(table(&w, c), before);

        let mut w = World::default();
        let (c, e) = in_combat(&mut w, -0.5);
        w.set_dead_for_test(c, true);
        update(&mut w, c, 1000.0);
        assert_eq!(table(&w, c), [(e, 19.5, 0.0)]);
    }

    /// 0x006AB68F-0x006AB6C7: the threat moves by the update's seconds times the rate, the property's total with its
    /// modifier (0x006AB679).
    #[test]
    fn threat_cools_by_the_seconds_times_the_rates_total() {
        let mut w = World::default();
        let (c, e) = in_combat(&mut w, -0.5);
        update(&mut w, c, 1000.0);
        assert_eq!(table(&w, c), [(e, 19.5, 0.0)]);
        w.get_mut(c).unwrap().properties.store(THREAT_DECREASE_RATE, BASE, 3.0);
        update(&mut w, c, 16.0);
        let by = (16.0 * SECONDS_PER_MS) as f32 * 3.0_f32;
        assert_eq!(table(&w, c), [(e, 19.5 + by, 0.0)]);

        let mut w = World::default();
        let (c, e) = in_combat(&mut w, -0.5);
        w.get_mut(c)
            .unwrap()
            .properties
            .store(THREAT_DECREASE_RATE, MODIFIER, -1.5);
        update(&mut w, c, 1000.0);
        assert_eq!(table(&w, c), [(e, 18.0, 0.0)]);

        let mut w = World::default();
        let (c, e) = in_combat(&mut w, 0.1);
        update(&mut w, c, 1000.0);
        assert_eq!(table(&w, c), [(e, 20.0_f32 + 0.1_f32, 0.0)]);
    }

    /// 0x00741B20-0x00741B2F: a threat cooled below 0 is 0, one at 0 stays there.
    #[test]
    fn a_cooled_threat_is_never_below_zero() {
        let mut w = World::default();
        let (c, a) = in_combat(&mut w, -0.5);
        let far = Vec3::new(90.0, 0.0, 0.0);
        let (b, z) = (enemy(&mut w, c, far), enemy(&mut w, c, far));
        set(&mut w, c, &[(a, 0.25, 0.0), (b, 0.5, 0.0), (z, 0.0, 0.0)]);
        update(&mut w, c, 1000.0);
        assert_eq!(table(&w, c), [(a, 0.0, 0.0), (b, 0.0, 0.0), (z, 0.0, 0.0)]);
    }

    /// 0x006AB651-0x006AB66A: a creature holding no property 40 has a rate of 0, its threats stand, but proximity is still
    /// worked out and the table sorted.
    #[test]
    fn without_the_rate_property_proximity_and_the_sort_still_run() {
        let mut w = World::default();
        let (c, far) = in_combat(&mut w, -0.5);
        let mut rows = Rows::new();
        rows.insert(
            1,
            Row {
                kind: Kind::Attribute,
                min: 0.0,
                max: 100.0,
                link: 0,
                regen: 0,
                regen_combat: 0,
            },
        );
        w.set_property_rows(rows);
        let near = enemy(&mut w, c, Vec3::new(30.0, 0.0, 0.0));
        set(&mut w, c, &[(far, 20.0, 0.0), (near, 10.0, 0.0)]);
        update(&mut w, c, 1000.0);
        assert_eq!(table(&w, c), [(near, 10.0, 50.0), (far, 20.0, 0.0)]);
    }

    /// The update's milliseconds are the creature's own timer's (+0x2B8's +8, 0x006AB68C) once the pass has given it its
    /// time, not the frame's.
    #[test]
    fn the_creatures_own_milliseconds_cool_its_table() {
        let mut w = World::default();
        w.slice.set_clock(|| 0);
        let (c, e) = in_combat(&mut w, -1.0);
        let o = w.get_mut(c).unwrap();
        o.active = true;
        o.state.insert("ai_level", 1);
        crate::ai::ai_slice::run_pass(&mut w, 16.0, false, &mut |_, _| {});
        crate::ai::ai_slice::run_pass(&mut w, 500.0, false, &mut |_, _| {});
        update(&mut w, c, 1000.0);
        assert_eq!(table(&w, c), [(e, 19.5, 0.0)]);
    }

    /// The proximity at an update, from the creature's own position: (case, the creature's place, the enemy's place or
    /// none for a placeable, the proximity after). Each entry starts at proximity 9, which the update writes over.
    #[test]
    fn an_enemy_close_by_is_hated_more() {
        let cases: [(&str, Vec3, Option<Vec3>, f32); 8] = [
            (
                "at no distance the whole bonus",
                Vec3::ZERO,
                Some(Vec3::ZERO),
                PROXIMITY_BONUS,
            ),
            (
                "a third of the range away",
                Vec3::ZERO,
                Some(Vec3::new(-20.0, 0.0, 0.0)),
                term(20.0),
            ),
            (
                "just inside the range",
                Vec3::ZERO,
                Some(Vec3::new(0.0, PROXIMITY_RANGE - 1.0, 0.0)),
                term(59.0),
            ),
            (
                "at the range none (TEST AH, 0x41 at 0x00741C28)",
                Vec3::ZERO,
                Some(Vec3::new(PROXIMITY_RANGE, 0.0, 0.0)),
                0.0,
            ),
            (
                "beyond the range none",
                Vec3::ZERO,
                Some(Vec3::new(0.0, -61.0, 0.0)),
                0.0,
            ),
            (
                "the distance is flat: 30 m off and 50 m up is half (FLDZ at 0x00741BA7)",
                Vec3::ZERO,
                Some(Vec3::new(30.0, 0.0, 50.0)),
                PROXIMITY_BONUS / 2.0,
            ),
            (
                "measured from the creature's own position (0x006AB694)",
                Vec3::new(60.0, 0.0, 0.0),
                Some(Vec3::new(90.0, 0.0, 0.0)),
                PROXIMITY_BONUS / 2.0,
            ),
            (
                "a placeable is no creature: none (GetCreatureById at 0x00741B7E)",
                Vec3::ZERO,
                None,
                0.0,
            ),
        ];
        for (case, at, enemy_at, proximity) in cases {
            let mut w = World::default();
            let (c, _) = in_combat(&mut w, 0.0);
            w.get_mut(c).unwrap().position = at;
            let area = w.get(c).unwrap().area;
            let e = match enemy_at {
                Some(p) => w.add(ObjectType::Creature, "n", "n", area, p),
                None => w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO),
            };
            set(&mut w, c, &[(e, 1.0, 9.0)]);
            update(&mut w, c, 1000.0);
            assert_eq!(table(&w, c), [(e, 1.0, proximity)], "{case}");
        }
    }

    /// An id no object has is cooled and gets no proximity: the threat is moved before the lookup (0x00741B39).
    #[test]
    fn an_entry_whose_object_is_gone_is_cooled_and_not_near() {
        let mut w = World::default();
        let (c, _) = in_combat(&mut w, -0.5);
        /// An id no object has.
        const GONE: u32 = 0x7FFF_0000;
        set(&mut w, c, &[(GONE, 4.0, 9.0)]);
        update(&mut w, c, 1000.0);
        assert_eq!(table(&w, c), [(GONE, 3.5, 0.0)]);
    }

    /// 0x00741CDF: the table is sorted after every entry is updated, by threat plus the new proximity; equal hatreds keep
    /// their order; an empty table stays empty.
    #[test]
    fn the_update_sorts_by_the_new_hatred_stably() {
        let mut w = World::default();
        let (c, far) = in_combat(&mut w, 0.0);
        let near = enemy(&mut w, c, Vec3::new(30.0, 0.0, 0.0));
        let tie = enemy(&mut w, c, Vec3::new(90.0, 0.0, 0.0));
        set(&mut w, c, &[(far, 20.0, 0.0), (tie, 20.0, 0.0), (near, 10.0, 0.0)]);
        update(&mut w, c, 1000.0);
        assert_eq!(table(&w, c), [(near, 10.0, 50.0), (far, 20.0, 0.0), (tie, 20.0, 0.0)]);
        set(&mut w, c, &[]);
        update(&mut w, c, 1000.0);
        assert!(w.get(c).unwrap().creature.combat.threat().is_empty());
    }
}
