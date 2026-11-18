//! Health and mana or stamina coming back over time: each creature's regeneration in its world update.
//!
//! What happens, in order (`CCCreatureStats::UpdateRegeneration` 0x0071B0E0, from the statue block of
//! `CCCreature::Update` 0x006BE4B0): health's and mana's currents are noted; the update's milliseconds (all the time since
//! the creature's last update) are added to its accumulator; while that is strictly past the period (2000 ms while the
//! combat state is exactly 1, else 3000) the period is taken off and, if health's current is above 0, every depletable
//! gains the total of its rate property ([`super::set::CreatureProperties::regenerate_all`]); then, every call, health and
//! mana are notified with the currents noted, which raises MANA_STAM_DEPLETED for a step that took mana from above 0.

use crate::game::combat::{HEALTH, MANA_STAMINA};
use crate::scripting::commands::Functions;
use crate::world::state::object::ObjectType;

/// The milliseconds between two regeneration steps, out of combat and in it (0x0071B0F5, 0x0071B101).
const PERIOD_MS: f32 = 3000.0;
const PERIOD_IN_COMBAT_MS: f32 = 2000.0;

/// One creature's regeneration at its turn in the world pass, `seconds` the frame's. In a held world (a cutscene) nothing
/// runs.
pub fn regenerate_one(f: &mut Functions<'_>, id: u32, seconds: f32) {
    f.read_property_tables();
    if f.world.world_held() {
        return;
    }
    let world = &mut *f.world;
    let own_ms = world.update_ms(id, seconds * 1000.0);
    let Some(o) = world.get_mut(id) else { return };
    if o.kind != ObjectType::Creature {
        return;
    }
    // In combat is the combat state equal to 1, not merely set (0x006BE80A to 0x006BE81A, `CMP dword [EAX],1; SETZ`).
    let in_combat = o.creature.combat.is_in_combat();
    let period = if in_combat { PERIOD_IN_COMBAT_MS } else { PERIOD_MS };
    let old_health = o.properties.current(HEALTH);
    let old_mana = o.properties.current(MANA_STAMINA);
    o.creature.regenerate_ms += own_ms;
    while o.creature.regenerate_ms > period {
        o.creature.regenerate_ms -= period;
        // Only a current strictly above 0 steps (`FLDZ; FCOMP; TEST AH, 0x5; JP` at 0x0071B1D2 to 0x0071B1DD): a NaN is
        // skipped as 0 is.
        if o.properties.current(HEALTH) > 0.0 {
            o.properties.regenerate_all(in_combat);
        }
    }
    f.notify_property_changed(id, HEALTH, old_health, true); // 0x0071B201
    f.notify_property_changed(id, MANA_STAMINA, old_mana, true); // 0x0071B214
}

/// Every creature's regeneration in the pass's order, for a test of the regeneration in place of the frame.
#[cfg(test)]
pub(crate) fn regenerate(f: &mut Functions<'_>, seconds: f32) {
    super::tick_cooldowns(f.world, seconds);
    for id in f.world.update_order() {
        if crate::frame::turn_of(f.world, id).is_some_and(|t| t.statue_block) {
            regenerate_one(f, id, seconds);
        }
    }
}
