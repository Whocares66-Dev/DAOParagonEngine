//! The combat record's bounded queue of impact effects.

use super::CombatData;
use crate::game::effects::EffectData;

/// How many impact effects the record keeps: `CCCombatData::StoreImpactEffect` (0x007C3840) drops the oldest once a
/// push leaves more than 5.
pub const KEPT_IMPACT_EFFECTS: usize = 5;

impl CombatData {
    /// `CCCombatData::StoreImpactEffect` (0x007C3840): a copy of the effect `SetAttackResult` was given, kept by its
    /// id; the oldest goes once that makes more than [`KEPT_IMPACT_EFFECTS`].
    pub fn store_impact_effect(&mut self, effect: EffectData) {
        if self.impact_effects.len() == KEPT_IMPACT_EFFECTS {
            self.impact_effects.remove(0);
        }
        self.impact_effects.push((effect.id, effect));
    }

    /// GetAttackImpactDamageEffect's take (`ForScript_GetAttackImpactDamageEffect` 0x007C3770): the first kept effect
    /// of the id (`FindImpactEffect` 0x007C36E0, walking up from the oldest) removed and handed over; none where none
    /// is kept.
    pub fn take_impact_effect(&mut self, id: i32) -> Option<EffectData> {
        let at = self.impact_effects.iter().position(|(i, _)| *i == id)?;
        Some(self.impact_effects.remove(at).1)
    }

    /// The kept impact effects, the oldest first.
    pub fn impact_effects(&self) -> impl Iterator<Item = &EffectData> {
        self.impact_effects.iter().map(|(_, e)| e)
    }
}
