//! Effects: what is on an object, an item or an area now (a visual, a paralysis, a death, a scripted rule's marker), and
//! the life of each such record on its holder. The area owns that life: taking an effect in or refusing it, telling the
//! holder's script, starting and stopping what goes with it, ageing it, ending it, and saving it. What an effect means is
//! not the area's: for the engine's own eleven types it starts or ends something another part of the game runs, and for
//! every other type the meaning is the scripts', reached through the APPLY_EFFECT and REMOVE_EFFECT events.
//!
//! The mechanisms, a module each:
//! - [`record`]: what an effect is and how one is made; the holder's list.
//! - [`life`]: an effect handed over, applied or refused, listed, ended and dropped.
//! - [`age`]: a holder's update of its effects, the only place an effect's time passes.
//! - [`visuals`]: the visual an effect shows.
//! - [`shimmer`]: the interactive marker's glitter.
//! - [`totals`]: the movement rate, fade and upkeep that are the totals of a holder's effects.
//! - [`sync_pair`]: a sync effect's animation played with its partner's.
//! - [`animation`]: the effect that owns its holder's animation, and the execute-effect command that plays it.
//! - [`death`]: a creature's death as an effect that outranks every other.
//! - [`suspend`]: a holder's effects taken off and put back as a whole, its scripts not told.
//! - [`queries`]: what other rules and a save ask of a holder's effects.
//! - [`manager`]: the walk over a holder's effects that the removals, the update and the suspension share.
//!
//! The rest are other classes' that call the holder: [`engine_adds`] (the visual effects the engine adds on its own),
//! [`modify_property`], [`projectiles`], `hand_items`, [`property_vfx`], [`paperdoll`], [`holder`] (the summon link) and
//! [`script_commands`] (the script machine's effect cells).

pub mod age;
pub mod animation;
pub mod death;
pub mod engine_adds;
mod hand_items;
pub mod holder;
pub(crate) mod life;
pub(crate) mod manager;
pub(crate) mod modify_property;
pub mod paperdoll;
pub mod projectiles;
pub(crate) mod property_vfx;
pub mod queries;
pub mod record;
pub(crate) mod script_commands;
pub(crate) mod shimmer;
pub mod suspend;
pub mod sync_pair;
pub(crate) mod totals;
pub mod visuals;

#[cfg(test)]
pub(crate) use hand_items::{GHOST_ABILITY, STEALTH_ABILITY};
pub(crate) use hand_items::{
    build_model_effects, reapply_hand_item_effects, refresh_hand_item_stealth, set_stealth_enabled,
};
pub use record::{
    Arguments, DURATION_DEATH, DURATION_INNATE, DURATION_INSTANT, DURATION_TEMPORARY, EFFECT, EffectData, EffectList,
    FLAG_DISABLE_COMBAT, FLAG_DISABLE_INPUT, FLAG_DISABLE_ITEMS, FLAG_DISABLE_SKILLS, FLAG_DISABLE_SPELLS,
    FLAG_DISABLE_TALENTS, TYPE_VISUAL_EFFECT, effect_counter, restore_effect_counter,
};
pub(crate) use record::{
    DURATION_EQUIPPED, DURATION_PERMANENT, LAST_NATIVE, TABLE_EFFECTS, TYPE_AOE, TYPE_DAMAGE, TYPE_DEATH,
    TYPE_DECREASE_PROPERTY, TYPE_IMPACT, TYPE_MODIFY_PROPERTY, TYPE_UPKEEP, creator_of, put,
};
pub(crate) use visuals::stop_all_effect_visuals;
pub use visuals::{
    HELD, INSTANT_VISUAL_LAST_LEVEL, Visual, covering_visual, draws_its_visuals, held_pictures, near_enough_to_show,
    start_held_visual_effect,
};

#[cfg(test)]
mod contract_tests;
#[cfg(test)]
mod tests_support;
