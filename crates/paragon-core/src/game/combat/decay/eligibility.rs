use super::{BEHAVIOUR_DEFAULT, BEHAVIOUR_SHORT_DELAY};
use crate::game::party::membership;
use crate::world::World;
use crate::world::game::Data;

/// `GetCorpseLimit`'s answers for GraphicsDetailLevel 0 to 3 (0x007C4BF0, 0x007C4BF9, 0x007C4C02, 0x007C4C0B; the jump
/// table at 0x007C4C14).
const CORPSE_LIMITS: [usize; 4] = [5, 10, 15, 20];

/// `CClientOptions::GetCorpseLimit` (0x007C4BD0): the most corpses that may wait to fade, by the graphics detail
/// (`VideoOptions.GraphicsDetailLevel`, the ClientOptions attribute at +0x4F0): 5, 10, 15 or 20 for 0 to 3, and 0 for
/// any other level (the unsigned `CMP EAX, 3; JA` at 0x007C4BE7 to `ESI`, cleared at 0x007C4BDD), a negative one
/// included.
pub fn get_corpse_limit(graphics_detail_level: i32) -> usize {
    usize::try_from(graphics_detail_level)
        .ok()
        .and_then(|level| CORPSE_LIMITS.get(level).copied())
        .unwrap_or(0)
}

/// A creature's `DecayBehaviour` (0x006A3A80) from its model state, 0 where the host cannot say.
pub(crate) fn behaviour_of(
    tables: &dyn Data,
    model: Option<&crate::world::state::object::model_state::ModelState>,
) -> i32 {
    let appearance = model.map_or(0, |o| o.appearance & 0xFFFF);
    tables.decay_behaviour(appearance).unwrap_or(0)
}

/// A creature's `DecayBehaviour` (0x006A3A80), 0 where the host cannot say.
pub(crate) fn behaviour(world: &World, tables: &dyn Data, creature: u32) -> i32 {
    behaviour_of(tables, world.model_state(creature))
}

/// Whether the creature came from an area pool (+0xB60, `SavegameCreaturePoolName`): such a creature escapes the
/// NoPermDeath refusal, is never decayed (`Decay`, 0x006B98E0) and gets no body bag unforced: its pool reference
/// (`creature.pool`, the area pool of `world::pool`).
pub(crate) fn pooled(world: &World, creature: u32) -> bool {
    world.creature(creature).is_some_and(|c| c.pool.is_some())
}

/// Whether a dead creature may decay (`CanCorpseDecay` 0x006A3AD0, in the exe's order): yes if a delay was set
/// (+0xC8C); no for a NoPermDeath creature (+0xBD8) that is not pooled (+0xB60), or a non-combatant (the template's
/// Combatant, +0xBD4, nonzero); no for one in the party's pool (`IsInPartyPool`, not the active party), or one placed
/// dead (CREATURE_SPAWN_DEAD above 0); else only DecayBehaviour 0 and 3. No effect is consulted. No for an object that
/// is no creature (the test is `CCCreature`'s).
pub(crate) fn decayable(world: &World, tables: &dyn Data, creature: u32) -> bool {
    let Some(c) = world.creature(creature) else {
        return false;
    };
    if c.decay.delay_set {
        return true;
    }
    if (c.profile.no_permanent_death && c.pool.is_none())
        || c.profile.combatant != 0
        || membership::in_pool(world, creature)
        || world.script_state(creature).is_some_and(|s| {
            s.locals
                .ints
                .get(crate::game::effects::death::SPAWN_DEAD)
                .is_some_and(|&v| v > 0)
        })
    {
        return false;
    }
    matches!(
        behaviour(world, tables, creature),
        BEHAVIOUR_DEFAULT | BEHAVIOUR_SHORT_DELAY
    )
}
