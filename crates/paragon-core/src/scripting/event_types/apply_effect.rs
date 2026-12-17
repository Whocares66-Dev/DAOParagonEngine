//! script.ldf's `EVENT_TYPE_APPLY_EFFECT`: an effect is being applied, run at once on its holder's script, which may
//! refuse it (`SetIsCurrentEffectValid`).

use crate::game::effects::EffectData;
use crate::scripting::events::EventData;

/// Its type number (0x21).
pub const KIND: i32 = 33;

/// Part of `EffectsManager::RaiseApplyEffect` (0x0079FE90, 0x007A005A..0x007A0061) (the event it raises): the effect as
/// the event's effect 0 (`CScriptEvent::SetEffect` 0x0069D120), no creator, no target field, no slot.
pub fn applying(effect: EffectData) -> EventData {
    let mut e = EventData::new(KIND);
    e.effects = vec![effect];
    e
}
