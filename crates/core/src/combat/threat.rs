//! A creature's threat table: each enemy's threat, kept in order, raised and decayed each frame.

use crate::vm::functions::Functions;
use crate::world::ObjectType;
use crate::world::properties::TOTAL;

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
const PROXIMITY_RANGE: f32 = 60.0;
const PROXIMITY_BONUS: f32 = 100.0;

/// The engine's per-frame threat update, 0x00741AC0 (called from 0x006AB620, from `CCCreature::Update` at
/// 0x006BE7EE; DAOLib dev/script_commands/threatsystem.md, "The engine's per-frame update"): for a creature that is
/// updated in its statue block (its turn's [`crate::world_update::Turn::statue_block`]: `Combatant` +0xBD4 and the statue
/// byte +0xC94 both 0 (`SetCreatureIsStatue`), which the turn decides) and is in combat (state non-zero), dead or alive (`UpdateThreatTable` 0x006AB620 asks only the
/// combat state), each entry's stored threat becomes max(threat + ms * 0.001 * rate, 0) (entries at 0 stay), its
/// proximity term becomes 100 * (60 - d) / 60 for the flat distance d to that enemy under 60 (0 otherwise, or if it
/// is not a creature), and the table is sorted again by stored plus proximity, stably (see `sort_threat`). One creature,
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
                .map_or(0.0, |x| {
                    let (dx, dy) = (x.position.x - at.x, x.position.y - at.y);
                    let d = (dx * dx + dy * dy).sqrt();
                    if d < PROXIMITY_RANGE {
                        PROXIMITY_BONUS * (PROXIMITY_RANGE - d) / PROXIMITY_RANGE
                    } else {
                        0.0
                    }
                })
        })
        .collect();
    // `UpdateThreatTable` (0x006AB620) hands 0x00741AC0 the update's seconds (`secs_of_ms`, 0x006AB6A3) times the rate,
    // rounded to a float (0x006AB6BB-0x006AB6BF).
    let by = crate::ai_slice::secs_of_ms(ms) * rate;
    let Some(o) = world.get_mut(id) else { return };
    for (e, near) in o.creature.threat.iter_mut().zip(near) {
        e.1 = (e.1 + by).max(0.0);
        e.2 = near;
    }
    sort_threat(&mut o.creature.threat);
}

/// Every creature's threat in the pass's order so far, then the rest by id: what a test of the threat runs in place of the
/// whole loop ([`crate::world_update`]).
#[cfg(test)]
pub(crate) fn decay_threat(f: &mut Functions<'_>, ms: f32) {
    for id in f.world.update_order() {
        if crate::world_update::turn_of(f.world, id).is_some_and(|t| t.statue_block) {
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

/// An enemy's threat changed, as `UpdateThreatTable` (0x00741D80, DAOLib
/// dev/script_commands/threatsystem.md) changes the table: an entry's threat never below 0; a
/// new enemy appended with its change (at least 0) and no proximity yet, but at 5 entries only if its change is at
/// least the fifth's stored plus proximity; then sorted, most hated (stored plus proximity) first, and, if there were
/// more than 5 before, the entry at the old size's last index erased (the exe's cap, off by one: the table reaches 6,
/// and a 7th newcomer erases the 6th-ranked, not itself).
pub(crate) fn update_threat(table: &mut Vec<(u32, f32, f32)>, enemy: u32, change: f32) {
    let n = table.len();
    match table.iter().rposition(|e| e.0 == enemy) {
        Some(i) => table[i].1 = (table[i].1 + change).max(0.0),
        None if n == 5 && change < threat_total(&table[4]) => return,
        None => table.push((enemy, change.max(0.0), 0.0)),
    }
    sort_threat(table);
    if n > 5 {
        table.remove(n - 1);
    }
}

#[cfg(test)]
mod tests {
    use super::update_threat;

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
}
