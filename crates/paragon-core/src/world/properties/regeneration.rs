//! Health and mana or stamina coming back over time: each creature's regeneration in its world update.
//!
//! What happens, in order (`CCCreatureStats::UpdateRegeneration` 0x0071B0E0, from the statue block of
//! `CCCreature::Update` 0x006BE4B0): health's and mana's currents are noted; the update's milliseconds (all the time
//! since the creature's last update) are added to its accumulator; while that is strictly past the period (2000 ms
//! while the combat state is exactly 1, else 3000) the period is taken off and, if health's current is above 0, every
//! depletable gains the total of its rate property ([`super::set::CreatureProperties::regenerate_all`]); then, every
//! call, health and mana are notified with the currents noted, which raises MANA_STAM_DEPLETED for a step that took
//! mana from above 0.

use crate::game::Game;
use crate::game::combat::{CreatureData, HEALTH, MANA_STAMINA};
use crate::world::creature::life;
use crate::world::properties;
use crate::world::properties::set::CreatureProperties;
use crate::world::state::object::Object;

/// The milliseconds between two regeneration steps, out of combat and in it (0x0071B0F5, 0x0071B101).
const PERIOD_MS: f32 = 3000.0;
const PERIOD_IN_COMBAT_MS: f32 = 2000.0;

/// One creature's regeneration at its turn in the world pass, given its update milliseconds (`ObjectTimer` +8,
/// computed once at the head of `statue_block`). In a held world (a cutscene) nothing runs.
pub fn regenerate_one(game: &mut Game<'_>, id: u32, update_ms: f32) {
    properties::read_property_tables(game.world, game.tables);
    if game.world.world_held() {
        return;
    }
    let world = &mut *game.world;
    let own_ms = world.effect_clock_mut().take_regen_step_ms(id, update_ms);
    let Some(entity) = world.entity_of(id) else { return };
    if world.ecs().get::<Object>(entity).is_none() {
        return;
    }
    let Some(mut c) = world.ecs_mut().get_mut::<CreatureData>(entity) else {
        return;
    };
    // In combat is the combat state equal to 1, not merely set (0x006BE80A to 0x006BE81A, `CMP dword [EAX],1; SETZ`).
    let in_combat = c.combat.state().is_in_combat();
    let period = if in_combat { PERIOD_IN_COMBAT_MS } else { PERIOD_MS };
    c.regenerate_ms += own_ms;
    let mut steps = 0_u32;
    while c.regenerate_ms > period {
        c.regenerate_ms -= period;
        steps += 1;
    }
    let (old_health, old_mana) = if steps == 0 {
        let Some(p) = world.ecs().get::<CreatureProperties>(entity) else {
            return;
        };
        (p.current(HEALTH), p.current(MANA_STAMINA))
    } else {
        let Some(mut p) = world.ecs_mut().get_mut::<CreatureProperties>(entity) else {
            return;
        };
        let old_health = p.current(HEALTH);
        let old_mana = p.current(MANA_STAMINA);
        for _ in 0..steps {
            // Only a current strictly above 0 steps (`FLDZ; FCOMP; TEST AH, 0x5; JP` at 0x0071B1D2 to 0x0071B1DD): a
            // NaN is skipped as 0 is.
            if p.current(HEALTH) > 0.0 {
                p.regenerate_all(in_combat);
            }
        }
        (old_health, old_mana)
    };
    life::notify_property_changed(game, id, HEALTH, old_health, true); // 0x0071B201
    life::notify_property_changed(game, id, MANA_STAMINA, old_mana, true); // 0x0071B214
}
