//! A creature's threat table: each enemy's threat, kept in order, raised and decayed each frame.

use crate::scripting::functions::Functions;
use crate::world::properties::TOTAL;
use crate::world::state::object::ObjectType;

/// A threat entry's value to every reader and to the sort: the stored threat (+4, the scripts') plus the proximity
/// bonus (+8, the engine's, rewritten each frame by `decay_threat`) (DAOLib dev/script_commands/threatsystem.md,
/// "The engine's per-frame update").
pub(crate) fn threat_total(e: &(u32, f32, f32)) -> f32 {
    e.1 + e.2
}

/// The creature's property 40 total is the threat the engine takes from every entry each second
/// (`PROPERTY_SIMPLE_THREAT_DECREASE_RATE`, -0.5 by the scripts' `AS_SetCommonStats`); inside 60 m (flat) an enemy
/// adds up to 100 to its entry.
const THREAT_DECREASE_RATE: i32 = 40;
/// `ThreatTable::s_proximityRange` (the float at 0x00C0CA70, read at 0x00741C1E): the flat distance inside which an enemy
/// adds to its entry.
const PROXIMITY_RANGE: f32 = 60.0;
/// `ThreatTable::s_proximityMax` (the float at 0x00C0CA6C, `FMUL` at 0x00741C33): what an enemy at no distance adds.
const PROXIMITY_BONUS: f32 = 100.0;

/// The engine's per-frame threat update, 0x00741AC0 (called from 0x006AB620, from `CCCreature::Update` at
/// 0x006BE7EE; DAOLib dev/script_commands/threatsystem.md, "The engine's per-frame update"): for a creature that is
/// updated in its statue block (its turn's [`crate::world_update::Turn::statue_block`]: `Combatant` +0xBD4 and the statue
/// byte +0xC94 both 0 (`SetCreatureIsStatue`), which the turn decides) and is in combat (state non-zero), dead or alive (`UpdateThreatTable` 0x006AB620 asks only the
/// combat state), each entry's stored threat becomes max(threat + ms * 0.001 * rate, 0) (entries at 0 stay), its
/// proximity term becomes (60 - d) / 60 * 100 for the flat distance d to that enemy under 60 (0 otherwise, or if it
/// is not a creature: see `proximity`), and the table is sorted again by stored plus proximity, stably (see `sort_threat`). One creature,
/// at its turn in the world pass: the others are where their updates this frame left them.
pub fn threat_update(f: &mut Functions<'_>, id: u32, ms: f32) {
    let rows = f.property_rows();
    let world = &mut *f.world;
    // Called at 0x006BE7EE in the statue block, which the turn runs; `UpdateThreatTable` tests only `[[ESI+0xC60]] != 0`,
    // the combat state, not the death.
    let ms = world.update_ms(id, ms);
    let Some(o) = world.get(id) else { return };
    if o.kind != ObjectType::Creature
        || o.creature.threat.is_empty()
        || o.state.get("combat_state").copied().unwrap_or(0) == 0
    {
        return;
    }
    let rate = crate::world::properties::get(&rows, o, THREAT_DECREASE_RATE, TOTAL);
    let at = o.position;
    let near: Vec<f32> = o
        .creature
        .threat
        .iter()
        .map(|e| {
            world
                .get(e.0)
                .filter(|x| x.kind == ObjectType::Creature)
                .map_or(0.0, |x| proximity(at, x.position))
        })
        .collect();
    // `UpdateThreatTable` (0x006AB620) hands 0x00741AC0 the update's seconds (`secs_of_ms`, 0x006AB6A3) times the rate,
    // rounded to a float (0x006AB6BB-0x006AB6BF).
    let by = crate::ai::ai_slice::secs_of_ms(ms) * rate;
    let Some(o) = world.get_mut(id) else { return };
    for (e, near) in o.creature.threat.iter_mut().zip(near) {
        // 0x00741B12-0x00741B39: the sum rounded to a float, replaced by 0 only where it is below 0 (`FCOM`, `TEST AH, 5`).
        let stored = e.1 + by;
        e.1 = if stored < 0.0 { 0.0 } else { stored };
        e.2 = near;
    }
    sort_threat(&mut o.creature.threat);
}

/// The proximity term `ThreatTable::UpdateAndSort` (0x00741AC0) gives an enemy creature at `enemy` for the creature at
/// `at`. The distance is flat: the z term is `FLDZ` squared (0x00741BA7). The squares are summed on the x87 stack and
/// rounded to a float (0x00741BBD), and the square root (`_CIsqrt` 0x008E6240) is rounded to a float again (0x00741BCA).
/// The term is ((range - d) / range) * max, worked on the x87 stack and rounded once to a float (0x00741C2D-0x00741C39),
/// for d strictly under the range (`TEST AH, 0x41` at 0x00741C28); otherwise, a NaN distance too (unordered), 0.
///
/// Not ported, as nothing reaches them: the exe's floor of the term at 0 (0x00741C73-0x00741C82), since a root is never
/// below 0 and a d under the range gives a term above 0; and its second working of the same root where the first is not
/// below 0 (0x00741BD2-0x00741C12), which gives the same float.
fn proximity(at: crate::math::Vec3, enemy: crate::math::Vec3) -> f32 {
    let (dx, dy) = (f64::from(at.x - enemy.x), f64::from(at.y - enemy.y));
    let d = ((dx * dx + dy * dy) as f32).sqrt();
    if d >= PROXIMITY_RANGE || d.is_nan() {
        return 0.0;
    }
    let range = f64::from(PROXIMITY_RANGE);
    ((range - f64::from(d)) / range * f64::from(PROXIMITY_BONUS)) as f32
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

/// The table sorted most hated first, as 0x00741920 sorts it: MSVC's `std::sort`, which below 33 entries is the
/// insertion sort 0x00741610 alone, moving an entry before another only when its stored plus proximity is strictly
/// greater; so equal entries keep their order, a stable sort. The table never holds more than 7.
fn sort_threat(table: &mut [(u32, f32, f32)]) {
    table.sort_by(|a, b| threat_total(b).total_cmp(&threat_total(a)));
}

/// `ScriptBackend::ForScript_ClearEnemyThreat` (0x00741900): the enemy's entry found by `ThreatTable::FindEntryIndex`
/// (0x00740D70, which walks the whole table and answers the last match) erased by `ThreatTable::RemoveAt` (0x00741840),
/// the rest kept in their order, not sorted again; an enemy with no entry, nothing. Only the one entry goes: of two for
/// one enemy, the later.
pub(crate) fn clear_enemy_threat(table: &mut Vec<(u32, f32, f32)>, enemy: u32) {
    if let Some(i) = table.iter().rposition(|e| e.0 == enemy) {
        table.remove(i);
    }
}

/// An enemy's threat changed, as `UpdateThreatTable` (0x00741D80, DAOLib
/// dev/script_commands/threatsystem.md) changes the table: an entry's threat never below 0; a
/// new enemy appended with its change (at least 0) and no proximity yet, but at 5 entries only if its change is at
/// least the fifth's stored plus proximity; then sorted, most hated (stored plus proximity) first, and, if there were
/// more than 5 before, the entry at the old size's last index erased (the exe's cap, off by one: the table reaches 6,
/// and a 7th newcomer erases the 6th-ranked, not itself).
pub(crate) fn update_threat(table: &mut Vec<(u32, f32, f32)>, enemy: u32, change: f32) {
    // 0x00741DF8 and 0x00741E6E: `FCOM` with 0.0, `TEST AH, 5`: only a value below 0 is replaced, a NaN is kept.
    let floor = |v: f32| if v < 0.0 { 0.0 } else { v };
    let n = table.len();
    // `ThreatTable::FindEntryIndex` (0x00740D70) walks the whole table and answers the last match.
    match table.iter().rposition(|e| e.0 == enemy) {
        Some(i) => table[i].1 = floor(table[i].1 + change),
        // 0x00741E33 `FCOMPP`, `TEST AH, 0x41`: refused only when the fifth's total is strictly above the change.
        None if n == 5 && change < threat_total(&table[4]) => return,
        // `ThreatTable::Resize` (0x00670BA0) appends {-1, 0.0, 0.0}; the id and the threat are written over it.
        None => table.push((enemy, floor(change), 0.0)),
    }
    sort_threat(table);
    if n > 5 {
        table.remove(n - 1);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        PROXIMITY_BONUS, PROXIMITY_RANGE, THREAT_DECREASE_RATE, clear_enemy_threat, threat_update, update_threat,
    };
    use crate::ai::ai_slice::SECONDS_PER_MS;
    use crate::math::Vec3;
    use crate::scripting::functions::Functions;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::world::World;
    use crate::world::properties::{BASE, Kind, MODIFIER, Row, Rows};
    use crate::world::state::object::ObjectType;

    /// `ThreatTable::FindEntryIndex` at 0x00741908, `ThreatTable::RemoveAt` at 0x00741915: the enemy's entry is gone, the
    /// table one entry shorter.
    #[test]
    fn clear_enemy_threat_0x00741900_erases_the_enemys_entry() {
        let mut table = vec![(1, 6.0, 0.0), (2, 5.0, 2.0), (3, 4.0, 0.0)];
        clear_enemy_threat(&mut table, 3);
        assert_eq!(table.len(), 2);
        assert!(table.iter().all(|e| e.0 != 3));
        clear_enemy_threat(&mut table, 1);
        assert_eq!(table, [(2, 5.0, 2.0)]);
        clear_enemy_threat(&mut table, 2);
        assert!(table.is_empty());
    }

    /// `FindEntryIndex` compares the id as a number with each entry's first field (0x00740DE1) and looks no object up:
    /// an entry held for OBJECT_INVALID is erased like any other.
    #[test]
    fn clear_enemy_threat_0x00741900_erases_an_invalid_ids_entry() {
        let mut table = vec![(1, 6.0, 0.0), (OBJECT_INVALID, 5.0, 0.0), (3, 4.0, 0.0)];
        clear_enemy_threat(&mut table, OBJECT_INVALID);
        assert_eq!(table, [(1, 6.0, 0.0), (3, 4.0, 0.0)]);
    }

    /// 0x00741915: `ThreatTable::RemoveAt` erases the enemy's entry and shifts the later ones down; nothing sorts the table
    /// after, so a table out of order stays out of order.
    #[test]
    fn clear_enemy_threat_0x00741900_erases_the_entry_and_does_not_sort() {
        let mut table = vec![(1, 1.0, 0.0), (2, 9.0, 0.0), (3, 2.0, 0.0), (4, 8.0, 0.0)];
        clear_enemy_threat(&mut table, 2);
        assert_eq!(table, [(1, 1.0, 0.0), (3, 2.0, 0.0), (4, 8.0, 0.0)]);
    }

    /// `ThreatTable::FindEntryIndex` (0x00740D70) keeps the last match: of two entries for one enemy only the later is
    /// erased, the earlier kept where it was.
    #[test]
    fn clear_enemy_threat_0x00741900_erases_only_the_last_of_two_entries() {
        let mut table = vec![(7, 5.0, 0.0), (2, 4.0, 0.0), (7, 3.0, 1.0), (9, 1.0, 0.0)];
        clear_enemy_threat(&mut table, 7);
        assert_eq!(table, [(7, 5.0, 0.0), (2, 4.0, 0.0), (9, 1.0, 0.0)]);
        clear_enemy_threat(&mut table, 7);
        assert_eq!(table, [(2, 4.0, 0.0), (9, 1.0, 0.0)]);
    }

    /// FindEntryIndex's -1 (the `JZ` at 0x00741910): an enemy with no entry, or an empty table, is left as it was.
    #[test]
    fn clear_enemy_threat_0x00741900_without_an_entry_changes_nothing() {
        let mut table = vec![(1, 1.0, 0.0), (2, 9.0, 0.0)];
        clear_enemy_threat(&mut table, 3);
        assert_eq!(table, [(1, 1.0, 0.0), (2, 9.0, 0.0)]);
        let mut empty = Vec::new();
        clear_enemy_threat(&mut empty, 3);
        assert!(empty.is_empty());
    }

    /// A world with a creature at the origin, in combat, its threat decrease rate's base `rate`, holding one enemy 90 m
    /// away (no proximity) at stored threat 20: the creature, the enemy.
    fn in_combat(w: &mut World, rate: f32) -> (u32, u32) {
        let area = w.get(w.hero()).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let e = w.add(ObjectType::Creature, "e", "e", area, Vec3::new(90.0, 0.0, 0.0));
        let o = w.get_mut(c).unwrap();
        o.state.insert("combat_state", 1);
        o.properties.insert((THREAT_DECREASE_RATE, BASE), rate);
        o.creature.threat = vec![(e, 20.0, 0.0)];
        (c, e)
    }

    fn update(w: &mut World, id: u32, ms: f32) {
        threat_update(&mut Functions::new(w), id, ms);
    }

    /// 0x006AB626-0x006AB62F: a combat state of 0 jumps to the return; the table is not decayed, its proximity not
    /// rewritten, nor is it sorted.
    #[test]
    fn update_threat_table_0x006ab620_leaves_the_table_of_a_creature_out_of_combat() {
        let mut w = World::default();
        let (c, e) = in_combat(&mut w, -0.5);
        let near = w.add(ObjectType::Creature, "n", "n", w.get(c).unwrap().area, Vec3::ZERO);
        let table = vec![(e, 20.0, 7.0), (near, 1.0, 0.0)];
        let o = w.get_mut(c).unwrap();
        o.state.insert("combat_state", 0);
        o.creature.threat = table.clone();
        update(&mut w, c, 1000.0);
        assert_eq!(w.get(c).unwrap().creature.threat, table);
    }

    /// 0x006AB62C is the only gate: a dead creature in combat has its table updated as a living one's.
    #[test]
    fn update_threat_table_0x006ab620_updates_a_dead_creature_in_combat() {
        let mut w = World::default();
        let (c, e) = in_combat(&mut w, -0.5);
        w.set_dead_for_test(c, true);
        update(&mut w, c, 1000.0);
        assert_eq!(w.get(c).unwrap().creature.threat, [(e, 19.5, 0.0)]);
    }

    /// 0x006AB68F-0x006AB6C7: the milliseconds times the double 0.001, rounded to a float, times the rate, rounded to a
    /// float, is what each stored threat is changed by.
    #[test]
    fn update_threat_table_0x006ab620_changes_threat_by_the_seconds_times_the_rate() {
        let mut w = World::default();
        let (c, e) = in_combat(&mut w, -0.5);
        update(&mut w, c, 1000.0);
        assert_eq!(w.get(c).unwrap().creature.threat, [(e, 19.5, 0.0)]);
        // A rate and time whose product shows the two roundings: (16 * 0.001) as a float, times 3 as a float.
        w.get_mut(c)
            .unwrap()
            .properties
            .insert((THREAT_DECREASE_RATE, BASE), 3.0);
        update(&mut w, c, 16.0);
        let by = (16.0 * SECONDS_PER_MS) as f32 * 3.0_f32;
        assert_eq!(w.get(c).unwrap().creature.threat, [(e, 19.5 + by, 0.0)]);
    }

    /// The rate is the property's total (slot +0xC of the property, 0x006AB679), its modifier counted, not its base alone.
    #[test]
    fn update_threat_table_0x006ab620_takes_the_rates_total_with_its_modifier() {
        let mut w = World::default();
        let (c, e) = in_combat(&mut w, -0.5);
        w.get_mut(c)
            .unwrap()
            .properties
            .insert((THREAT_DECREASE_RATE, MODIFIER), -1.5);
        update(&mut w, c, 1000.0);
        assert_eq!(w.get(c).unwrap().creature.threat, [(e, 18.0, 0.0)]);
    }

    /// 0x006AB651-0x006AB66A -> FLDZ at 0x006AB680: a creature holding no property 40 has a rate of 0, so stored threat
    /// stands, but UpdateAndSort still runs: proximity is rewritten and the table sorted.
    #[test]
    fn update_threat_table_0x006ab620_without_the_rate_property_still_updates_proximity_and_sorts() {
        let mut w = World::default();
        let (c, far) = in_combat(&mut w, -0.5);
        // A table read that has rows but none for property 40.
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
        w.property_rows = Some(std::sync::Arc::new(rows));
        let area = w.get(c).unwrap().area;
        let near = w.add(ObjectType::Creature, "n", "n", area, Vec3::new(30.0, 0.0, 0.0));
        w.get_mut(c).unwrap().creature.threat = vec![(far, 20.0, 0.0), (near, 10.0, 0.0)];
        update(&mut w, c, 1000.0);
        assert_eq!(
            w.get(c).unwrap().creature.threat,
            [(near, 10.0, 50.0), (far, 20.0, 0.0)]
        );
    }

    /// [[this+0x2B8]+8] (0x006AB68C): the milliseconds are the creature's own timer's, not the frame's, once the pass has
    /// given it its time.
    #[test]
    fn update_threat_table_0x006ab620_takes_the_creatures_own_milliseconds() {
        let mut w = World::default();
        w.slice.set_clock(|| 0);
        let (c, e) = in_combat(&mut w, -1.0);
        let o = w.get_mut(c).unwrap();
        o.active = true;
        o.state.insert("ai_level", 1);
        // The first update only sets the timer; the second is given the 500 ms since.
        crate::ai::ai_slice::run_pass(&mut w, 16.0, false, &mut |_, _| {});
        crate::ai::ai_slice::run_pass(&mut w, 500.0, false, &mut |_, _| {});
        update(&mut w, c, 1000.0);
        assert_eq!(w.get(c).unwrap().creature.threat, [(e, 19.5, 0.0)]);
    }

    /// A creature at `at` in `c`'s area: an enemy for the tests of UpdateAndSort.
    fn enemy(w: &mut World, c: u32, at: Vec3) -> u32 {
        let area = w.get(c).unwrap().area;
        w.add(ObjectType::Creature, "n", "n", area, at)
    }

    /// The term 0x00741C2D-0x00741C39 makes for a flat distance `d` under the range: ((range - d) / range) * max on the x87
    /// stack, rounded once to a float.
    fn term(d: f32) -> f32 {
        let range = f64::from(PROXIMITY_RANGE);
        ((range - f64::from(d)) / range * f64::from(PROXIMITY_BONUS)) as f32
    }

    /// 0x00741B12-0x00741B18: the stored threat plus the amount, rounded to a float.
    #[test]
    fn update_and_sort_0x00741ac0_adds_the_amount_to_the_stored_threat() {
        let mut w = World::default();
        let (c, e) = in_combat(&mut w, 0.1);
        update(&mut w, c, 1000.0);
        assert_eq!(w.get(c).unwrap().creature.threat, [(e, 20.0_f32 + 0.1_f32, 0.0)]);
    }

    /// 0x00741B20-0x00741B2F: a sum below 0 becomes 0, one at 0 stays 0, an entry already at 0 stays there.
    #[test]
    fn update_and_sort_0x00741ac0_floors_the_stored_threat_at_zero() {
        let mut w = World::default();
        let (c, a) = in_combat(&mut w, -0.5);
        let far = Vec3::new(90.0, 0.0, 0.0);
        let (b, z) = (enemy(&mut w, c, far), enemy(&mut w, c, far));
        w.get_mut(c).unwrap().creature.threat = vec![(a, 0.25, 0.0), (b, 0.5, 0.0), (z, 0.0, 0.0)];
        update(&mut w, c, 1000.0);
        assert_eq!(
            w.get(c).unwrap().creature.threat,
            [(a, 0.0, 0.0), (b, 0.0, 0.0), (z, 0.0, 0.0)]
        );
    }

    /// 0x00741B41-0x00741B43 and 0x00741C92: the proximity term is written anew each update; a far enemy's stale term is 0.
    #[test]
    fn update_and_sort_0x00741ac0_rewrites_every_proximity_term() {
        let mut w = World::default();
        let (c, e) = in_combat(&mut w, 0.0);
        w.get_mut(c).unwrap().creature.threat = vec![(e, 20.0, 7.0)];
        update(&mut w, c, 1000.0);
        assert_eq!(w.get(c).unwrap().creature.threat, [(e, 20.0, 0.0)]);
    }

    /// 0x00741B7E: an id GetCreatureById (0x005D58C0) finds no creature for, a placeable beside the creature or no object
    /// at all, gets no proximity; its stored threat is changed all the same (0x00741B39 comes before the lookup).
    #[test]
    fn update_and_sort_0x00741ac0_gives_no_proximity_to_an_entry_that_is_no_creature() {
        let mut w = World::default();
        let (c, _) = in_combat(&mut w, -0.5);
        let area = w.get(c).unwrap().area;
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        /// Fixture: an id no object has.
        const NONE: u32 = 0x7FFF_0000;
        w.get_mut(c).unwrap().creature.threat = vec![(p, 5.0, 9.0), (NONE, 4.0, 9.0)];
        update(&mut w, c, 1000.0);
        assert_eq!(w.get(c).unwrap().creature.threat, [(p, 4.5, 0.0), (NONE, 3.5, 0.0)]);
    }

    /// 0x00741BA7: z is no part of the distance (FLDZ squared); the squares' sum is rounded to a float and so is its root.
    #[test]
    fn update_and_sort_0x00741ac0_measures_a_flat_distance() {
        let mut w = World::default();
        let (c, _) = in_combat(&mut w, 0.0);
        let at = Vec3::new(13.7, 21.3, 50.0);
        let e = enemy(&mut w, c, at);
        w.get_mut(c).unwrap().creature.threat = vec![(e, 1.0, 0.0)];
        update(&mut w, c, 1000.0);
        let (dx, dy) = (f64::from(at.x), f64::from(at.y));
        let d = ((dx * dx + dy * dy) as f32).sqrt();
        assert_eq!(w.get(c).unwrap().creature.threat, [(e, 1.0, term(d))]);
        // And a whole case: 30 m flat, 50 up, is half the range: half the maximum.
        let mut w = World::default();
        let (c, _) = in_combat(&mut w, 0.0);
        let e = enemy(&mut w, c, Vec3::new(30.0, 0.0, 50.0));
        w.get_mut(c).unwrap().creature.threat = vec![(e, 1.0, 0.0)];
        update(&mut w, c, 1000.0);
        assert_eq!(w.get(c).unwrap().creature.threat, [(e, 1.0, PROXIMITY_BONUS / 2.0)]);
    }

    /// 0x00741C2D-0x00741C39: under the range the term is ((range - d) / range) * max, the maximum at no distance and
    /// falling in a line toward 0 at the range.
    #[test]
    fn update_and_sort_0x00741ac0_gives_proximity_in_a_line_under_the_range() {
        let mut w = World::default();
        let (c, _) = in_combat(&mut w, 0.0);
        let inside = enemy(&mut w, c, Vec3::new(0.0, PROXIMITY_RANGE - 1.0, 0.0));
        let third = enemy(&mut w, c, Vec3::new(-20.0, 0.0, 0.0));
        let touching = enemy(&mut w, c, Vec3::ZERO);
        w.get_mut(c).unwrap().creature.threat = vec![(inside, 300.0, 0.0), (third, 200.0, 0.0), (touching, 50.0, 0.0)];
        update(&mut w, c, 1000.0);
        assert_eq!(
            w.get(c).unwrap().creature.threat,
            [
                (inside, 300.0, term(PROXIMITY_RANGE - 1.0)),
                (third, 200.0, term(20.0)),
                (touching, 50.0, PROXIMITY_BONUS)
            ]
        );
    }

    /// 0x00741C28-0x00741C2B (TEST AH, 0x41, JNZ): at the range exactly, and beyond it, the term is 0.
    #[test]
    fn update_and_sort_0x00741ac0_gives_no_proximity_at_the_range_or_beyond() {
        let mut w = World::default();
        let (c, _) = in_combat(&mut w, 0.0);
        let at_range = enemy(&mut w, c, Vec3::new(PROXIMITY_RANGE, 0.0, 0.0));
        let beyond = enemy(&mut w, c, Vec3::new(0.0, -(PROXIMITY_RANGE + 1.0), 0.0));
        w.get_mut(c).unwrap().creature.threat = vec![(at_range, 3.0, 9.0), (beyond, 2.0, 9.0)];
        update(&mut w, c, 1000.0);
        assert_eq!(
            w.get(c).unwrap().creature.threat,
            [(at_range, 3.0, 0.0), (beyond, 2.0, 0.0)]
        );
    }

    /// 0x00741CDF: the table is sorted after every entry is updated, by stored plus proximity; equal totals keep their order.
    #[test]
    fn update_and_sort_0x00741ac0_sorts_by_stored_plus_new_proximity_stably() {
        let mut w = World::default();
        let (c, far) = in_combat(&mut w, 0.0);
        let near = enemy(&mut w, c, Vec3::new(30.0, 0.0, 0.0));
        let tie = enemy(&mut w, c, Vec3::new(90.0, 0.0, 0.0));
        // Totals after: far 20, near 10 + 50, tie 20 (after far, as it started).
        w.get_mut(c).unwrap().creature.threat = vec![(far, 20.0, 0.0), (tie, 20.0, 0.0), (near, 10.0, 0.0)];
        update(&mut w, c, 1000.0);
        assert_eq!(
            w.get(c).unwrap().creature.threat,
            [(near, 10.0, 50.0), (far, 20.0, 0.0), (tie, 20.0, 0.0)]
        );
    }

    /// 0x00741ADE: an empty table is left empty.
    #[test]
    fn update_and_sort_0x00741ac0_leaves_an_empty_table_empty() {
        let mut w = World::default();
        let (c, _) = in_combat(&mut w, -0.5);
        w.get_mut(c).unwrap().creature.threat.clear();
        update(&mut w, c, 1000.0);
        assert!(w.get(c).unwrap().creature.threat.is_empty());
    }

    /// 0x006AB694-0x006AB69A: UpdateAndSort is given the creature's own position (+0x120), from which each enemy's
    /// proximity is measured.
    #[test]
    fn update_threat_table_0x006ab620_measures_proximity_from_the_creatures_position() {
        let mut w = World::default();
        let (c, e) = in_combat(&mut w, 0.0);
        w.get_mut(c).unwrap().position = Vec3::new(60.0, 0.0, 0.0);
        update(&mut w, c, 1000.0);
        assert_eq!(w.get(c).unwrap().creature.threat, [(e, 20.0, 50.0)]);
    }

    #[test]
    fn a_new_enemy_is_appended_with_its_id_and_change_and_no_proximity() {
        // `UpdateThreatTable` grows the table by one and `GetLastEntry` hands back that new last entry, which gets the
        // enemy's id and the change; its proximity is the resize's 0.
        let mut table = vec![(1, 50.0, 0.0), (2, 20.0, 5.0)];
        update_threat(&mut table, 3, 4.0);
        assert_eq!(table, [(1, 50.0, 0.0), (2, 20.0, 5.0), (3, 4.0, 0.0)]);
    }

    #[test]
    fn a_new_enemy_with_a_negative_change_is_appended_at_zero() {
        let mut table = vec![(1, 5.0, 0.0)];
        update_threat(&mut table, 2, -4.0);
        assert_eq!(table, [(1, 5.0, 0.0), (2, 0.0, 0.0)]);
    }

    #[test]
    fn the_first_enemy_of_an_empty_table_is_its_only_entry() {
        // The resize to 1 comes before `GetLastEntry`, so the empty table's out-of-range entry is never the one written.
        let mut table = Vec::new();
        update_threat(&mut table, 7, 2.0);
        assert_eq!(table, [(7, 2.0, 0.0)]);
    }

    // `ThreatTable::Sort` (0x00741A60), reached as `UpdateThreatTable` (0x00741D80) reaches it at 0x00741E9A: a change of 0
    // to an enemy already listed leaves its threat as it is and sorts the table.

    #[test]
    fn sort_0x00741a60_orders_the_whole_table_most_hated_first_by_stored_plus_proximity() {
        // Totals 10, 35, 20, 1: enemy 2's proximity puts it first though its stored threat is the second lowest.
        let mut table = vec![(1, 10.0, 0.0), (2, 5.0, 30.0), (3, 20.0, 0.0), (4, 0.0, 1.0)];
        update_threat(&mut table, 4, 0.0);
        assert_eq!(table, [(2, 5.0, 30.0), (3, 20.0, 0.0), (1, 10.0, 0.0), (4, 0.0, 1.0)]);
    }

    #[test]
    fn sort_0x00741a60_keeps_entries_of_equal_totals_in_their_order() {
        // Enemies 1, 2 and 4 all total 10, made of stored and proximity differently: the insertion sort (0x00741610) moves
        // an entry ahead only when its total is strictly greater, so they stay 1, 2, 4.
        let mut table = vec![(1, 5.0, 5.0), (2, 10.0, 0.0), (3, 1.0, 0.0), (4, 0.0, 10.0)];
        update_threat(&mut table, 3, 0.0);
        assert_eq!(table, [(1, 5.0, 5.0), (2, 10.0, 0.0), (4, 0.0, 10.0), (3, 1.0, 0.0)]);
    }

    #[test]
    fn sort_0x00741a60_moves_each_entry_whole_and_keeps_the_size() {
        let mut table = vec![(1, 1.0, 2.0), (2, 3.0, 4.0), (3, 0.0, 0.0)];
        update_threat(&mut table, 1, 0.0);
        assert_eq!(table, [(2, 3.0, 4.0), (1, 1.0, 2.0), (3, 0.0, 0.0)]);
    }

    #[test]
    fn sort_0x00741a60_leaves_a_single_entry_as_it_is() {
        let mut table = vec![(9, 3.0, 4.0)];
        update_threat(&mut table, 9, 0.0);
        assert_eq!(table, [(9, 3.0, 4.0)]);
    }

    #[test]
    fn update_threat_sorts_after_raising_an_entry_so_it_moves_ahead() {
        // 0x00741E8F stores the raised threat before the sort at 0x00741E9A.
        let mut table = vec![(1, 10.0, 0.0), (2, 5.0, 0.0)];
        update_threat(&mut table, 2, 6.0);
        assert_eq!(table, [(2, 11.0, 0.0), (1, 10.0, 0.0)]);
    }

    #[test]
    fn update_threat_sorts_a_new_enemy_into_place() {
        let mut table = vec![(1, 10.0, 0.0), (2, 5.0, 0.0)];
        update_threat(&mut table, 3, 7.0);
        assert_eq!(table, [(1, 10.0, 0.0), (3, 7.0, 0.0), (2, 5.0, 0.0)]);
    }

    #[test]
    fn update_threat_sorts_before_it_erases_the_old_last_index() {
        // Six entries: the newcomer is appended and sorted first (0x00741E9A), then index 5 is erased (0x00741EAA), which
        // after the sort holds enemy 5, not the newcomer nor the least hated.
        let mut table = vec![
            (1, 60.0, 0.0),
            (2, 50.0, 0.0),
            (3, 40.0, 0.0),
            (4, 30.0, 0.0),
            (5, 20.0, 0.0),
            (6, 10.0, 0.0),
        ];
        update_threat(&mut table, 7, 100.0);
        assert_eq!(
            table,
            [
                (7, 100.0, 0.0),
                (1, 60.0, 0.0),
                (2, 50.0, 0.0),
                (3, 40.0, 0.0),
                (4, 30.0, 0.0),
                (6, 10.0, 0.0)
            ]
        );
    }

    /// 0x00741DE9-0x00741E8F: an enemy already listed has the change added to its stored threat (+4); its proximity (+8)
    /// is not touched.
    #[test]
    fn update_threat_table_0x00741d80_adds_the_change_to_the_stored_threat_and_keeps_the_proximity() {
        let mut table = vec![(1, 10.0, 7.0), (2, 1.0, 0.0)];
        update_threat(&mut table, 1, 3.0);
        assert_eq!(table, [(1, 13.0, 7.0), (2, 1.0, 0.0)]);
    }

    /// `ThreatTable::FindEntryIndex` (0x00740D70) keeps the last match: of two entries for one enemy, the later is updated.
    #[test]
    fn update_threat_table_0x00741d80_updates_the_last_entry_of_an_enemy_listed_twice() {
        let mut table = vec![(1, 10.0, 0.0), (1, 5.0, 0.0)];
        update_threat(&mut table, 1, 2.0);
        assert_eq!(table, [(1, 10.0, 0.0), (1, 7.0, 0.0)]);
    }

    /// 0x00741DF8-0x00741E07: a stored threat brought below 0 is 0.
    #[test]
    fn update_threat_table_0x00741d80_floors_a_lowered_threat_at_zero() {
        let mut table = vec![(1, 10.0, 4.0), (2, 3.0, 0.0)];
        update_threat(&mut table, 1, -25.0);
        assert_eq!(table, [(1, 0.0, 4.0), (2, 3.0, 0.0)]);
    }

    /// `FCOM` with 0.0 and `TEST AH, 5` (0x00741DF8, 0x00741E6E): an unordered comparison jumps past the 0, so a NaN is
    /// stored as it is, for a listed enemy and a newcomer alike.
    #[test]
    fn update_threat_table_0x00741d80_keeps_a_nan_threat() {
        let mut table = vec![(1, 10.0, 0.0)];
        update_threat(&mut table, 1, f32::NAN);
        assert!(table[0].1.is_nan());
        let mut table = Vec::new();
        update_threat(&mut table, 2, f32::NAN);
        assert_eq!(table.len(), 1);
        assert_eq!(table[0].0, 2);
        assert!(table[0].1.is_nan());
        assert_eq!(table[0].2, 0.0);
    }

    /// The enemy is not checked: OBJECT_INVALID becomes an entry as any id does.
    #[test]
    fn update_threat_table_0x00741d80_takes_an_invalid_enemy_as_an_entry() {
        let mut table = Vec::new();
        update_threat(&mut table, crate::scripting::value::OBJECT_INVALID, 2.0);
        assert_eq!(table, [(crate::scripting::value::OBJECT_INVALID, 2.0, 0.0)]);
    }

    fn five() -> Vec<(u32, f32, f32)> {
        vec![
            (1, 50.0, 0.0),
            (2, 40.0, 0.0),
            (3, 30.0, 0.0),
            (4, 20.0, 0.0),
            (5, 2.0, 8.0),
        ]
    }

    /// 0x00741E13-0x00741E3A: at exactly 5, a newcomer whose change is below the fifth's stored plus proximity is refused
    /// and the table returned at once, not sorted.
    #[test]
    fn update_threat_table_0x00741d80_refuses_a_newcomer_below_the_fifth_at_five_unsorted() {
        let mut table = vec![
            (1, 10.0, 0.0),
            (2, 40.0, 0.0),
            (3, 30.0, 0.0),
            (4, 20.0, 0.0),
            (5, 2.0, 8.0),
        ];
        let before = table.clone();
        update_threat(&mut table, 6, 9.5);
        assert_eq!(table, before);
    }

    /// `TEST AH, 0x41` at 0x00741E37: a change equal to the fifth's total is taken, the table growing to 6.
    #[test]
    fn update_threat_table_0x00741d80_takes_a_newcomer_equal_to_the_fifth_at_five() {
        let mut table = five();
        update_threat(&mut table, 6, 10.0);
        assert_eq!(table.len(), 6);
        assert_eq!(table[4..], [(5, 2.0, 8.0), (6, 10.0, 0.0)]);
    }

    /// An unordered `FCOMPP` (a NaN change) sets C0 and C3, so the newcomer at 5 is not refused.
    #[test]
    fn update_threat_table_0x00741d80_takes_a_nan_newcomer_at_five() {
        let mut table = five();
        update_threat(&mut table, 6, f32::NAN);
        assert_eq!(table.len(), 6);
        assert!(table.iter().any(|e| e.0 == 6 && e.1.is_nan()));
    }

    /// 0x00741E16: below 5 entries no threshold is asked; any newcomer is appended.
    #[test]
    fn update_threat_table_0x00741d80_takes_any_newcomer_below_five() {
        let mut table = vec![(1, 50.0, 0.0), (2, 40.0, 0.0), (3, 30.0, 0.0), (4, 20.0, 0.0)];
        update_threat(&mut table, 5, 0.0);
        assert_eq!(table.len(), 5);
        assert_eq!(table[4], (5, 0.0, 0.0));
    }

    /// 0x00741E9F-0x00741EAA: at 6 an update of a listed enemy erases index 5 after the sort, the last-ranked, so the
    /// table is back to 5.
    #[test]
    fn update_threat_table_0x00741d80_erases_the_last_ranked_on_an_update_at_six() {
        let mut table = five();
        table.push((6, 1.0, 0.0));
        update_threat(&mut table, 1, -100.0);
        assert_eq!(
            table,
            [
                (2, 40.0, 0.0),
                (3, 30.0, 0.0),
                (4, 20.0, 0.0),
                (5, 2.0, 8.0),
                (6, 1.0, 0.0)
            ]
        );
    }

    /// At 5 the erase is not reached (`JBE` at 0x00741EA2): an accepted newcomer leaves 6 entries.
    #[test]
    fn update_threat_table_0x00741d80_erases_nothing_at_five() {
        let mut table = five();
        update_threat(&mut table, 1, 1.0);
        assert_eq!(table.len(), 5);
        update_threat(&mut table, 6, 60.0);
        assert_eq!(table.len(), 6);
        assert_eq!(table[0], (6, 60.0, 0.0));
    }
}
