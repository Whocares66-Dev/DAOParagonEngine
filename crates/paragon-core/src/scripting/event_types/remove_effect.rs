//! script.ldf's `EVENT_TYPE_REMOVE_EFFECT`: an effect is being removed, run at once on its holder's script.

use crate::game::effects::EffectData;
use crate::scripting::events::EventData;

/// Its type number (0x22).
pub const KIND: i32 = 34;

/// Part of `EffectsManager::RaiseRemoveEffect` (0x007A0840, 0x007A0892..0x007A08AD) (the event it raises): the effect
/// as the event's effect 0 (`CScriptEvent::SetEffect` 0x0069D120), no creator, no target field, no slot.
pub fn removing(effect: EffectData) -> EventData {
    let mut e = EventData::new(KIND);
    e.effects = vec![effect];
    e
}
