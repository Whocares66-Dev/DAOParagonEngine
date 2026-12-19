//! Corpse decay (DAOLib dev/COMBAT.md "The body bag", lib-agent-2's reading of 0x006BC670, 0x006A3AD0, 0x0069F360 and
//! 0x006A3A80): a dead creature that may decay counts the time since its death, fades over the last two seconds of
//! [`Decays::total_ms`], moves its loot into its body bag 1.5 s before the end and is destroyed (a `DestroyObject`
//! queued 1.5 s ahead) as the fade ends. The host calls `decay_corpses` each frame and draws the fade from
//! `CreatureData::decay.fade` (the creature's alpha, +0x190); it draws nothing here.
//!
//! The constants are lib-agent-2's (2026-10-20): 60000 ms in all (`SetCreaturesGlobalMaxTimeBeforeDecay`), the fade
//! 2000 ms, the step at 1500 ms left (lib-agent-2's notes, part 2). The engine's two calls `Decay(self, 0)` and
//! `Decay(self, 1)` (the end) are one `step` with `atEnd` false or true.
//!
//! The corpse clock and its deadlines retain millisecond precision over long script-set delays.

use crate::world::World;

mod bag;
mod eligibility;
mod update;

#[cfg(test)]
mod corpse_tests;
#[cfg(test)]
mod tests;

pub use eligibility::get_corpse_limit;
pub(crate) use eligibility::{behaviour, behaviour_of, decayable, pooled};
#[cfg(test)]
pub(crate) use tests::decay_corpses;
pub(crate) use update::decay_corpse_hidden_ms;
pub use update::{decay_corpse_hidden, decay_corpses_shown};

/// `DecayBehaviour` values that decay: default (0) and short body-bag delay (3, e.g. Rage Demon, Shade, Ash Wraith).
pub(crate) const BEHAVIOUR_DEFAULT: i32 = 0;
pub(crate) const BEHAVIOUR_SHORT_DELAY: i32 = 3;

/// `[0x00C021C8]`: the fade's length.
pub const FADE_MS: f64 = 2000.0;
/// `[0x00C021CC]`: the time left at which the decay step runs.
pub const STEP_LEFT_MS: f64 = 1500.0;
/// `[0x00C021C4]`'s default: the time from death to decay.
pub const TOTAL_MS: f64 = 60000.0;

/// The decay's globals, kept in the world.
#[derive(Clone, Debug)]
pub struct Decays {
    /// Milliseconds from death to decay (saved by the game as SavegameCreatureTimeBeforeDecay).
    pub total_ms: f64,
    /// Every decayable corpse not yet fading (the engine's list at 0x00C3552C).
    pending: Vec<u32>,
}

impl Default for Decays {
    fn default() -> Self {
        Self {
            total_ms: TOTAL_MS,
            pending: Vec::new(),
        }
    }
}

impl Decays {
    /// The total time a save keeps (SavegameCreatureTimeBeforeDecay, field 16499, whole milliseconds): written by every
    /// save, the default ([`TOTAL_MS`]) too (`CCModule::WriteToSave` 0x005FEC00 sets the global's int unconditionally).
    pub fn saved_total(&self) -> i32 {
        self.total_ms as i32
    }

    /// A creature destroyed leaves the pending list (`~CCCreature` 0x006BAFE0: `VectorRemoveValue` 0x004E9640 at
    /// 0x006BB15D, every copy of its id erased).
    pub(crate) fn forget(&mut self, creature: u32) {
        self.pending.retain(|&p| p != creature);
    }
}

/// One creature's decay: what the host reads to draw the fade.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CorpseDecay {
    /// The milliseconds since its death (+0xC88); 0 while it lives.
    pub dead_ms: f64,
    /// Whether a delay was set (+0xC8C): it decays whatever its behaviour.
    pub delay_set: bool,
    /// Whether the step has run (+0x794).
    pub stepped: bool,
    /// The fade's alpha (+0x190) from 1 to 0 while it fades, and 0 from its end (`SetFade(0.0, false)`, 0x006BC6F9)
    /// until the creature is destroyed; none before it starts. The end's flag (+0x1A4, cleared) has no reader but the
    /// model's opacity (`ApplyFade` 0x00695080, `AnimBase::ApplyModelOpacity` 0x00A61280: a node bit, 0x80000, with
    /// it), which is 0 with the flag set or clear: the corpse is not drawn.
    pub fade: Option<f32>,
}

/// The alpha a creature's model is drawn at by the fade `SetFade` (0x00695060) last stored (+0x190,
/// [`CorpseDecay::fade`]): none before any was stored. It follows the stored fade, not the creature's death: a revive
/// (`OnHealthChanged` 0x006BC4B0, the branch at 0x006BC586) resets the clock but calls no `SetFade`, so a creature
/// revived during its fade keeps the alpha it had until another writer sets it (`ApplyFade` 0x00695080 reads it on
/// every full update, dead or alive).
pub fn corpse_fade(world: &World, creature: u32) -> Option<f32> {
    world.creature(creature).and_then(|o| o.decay.fade)
}

/// `SetDecayDelay` (0x0069F360): with 2000 ms or more left before the fade starts, the clock is set so that it
/// starts `ms` + 1 later; a delay set at all lets the corpse decay whatever its behaviour.
pub fn set_decay_delay(world: &mut World, creature: u32, ms: f64) {
    let total = world.deaths().decay.total_ms;
    if let Some(o) = world.creature_mut(creature) {
        if total - o.decay.dead_ms >= FADE_MS {
            o.decay.dead_ms = total - FADE_MS - ms - 1.0;
        }
        o.decay.delay_set = true;
    }
}
