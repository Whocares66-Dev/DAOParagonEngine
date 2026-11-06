//! The effects holder's own functions (`SEffectsHolder`, `EffectsHolder`: the effect list every object keeps), read from
//! the exe: what a holder asks of its list. The removals by filter are `Functions::remove_effects_where`; this is what
//! the holder passes to them and what it keeps for a save.
//!
//! Bevy and the engine's shape: the exe's holder is a mixin of every object (the vtable thunks `SEffectsHolder::GetObjectType`
//! 0x006898D0, `CreateVisual` 0x00689AA0, `RunEventScript` 0x00689B20, `CallAttributeVfunction15` 0x00699F20, `PlayAnimation`
//! 0x00699F30, `SetFadeScale` 0x00699F60 only forward to the object's own slots), which `World` does as one object type.

use super::{DURATION_INSTANT, EffectData};
use crate::vm::functions::Functions;

impl Functions<'_> {
    /// `EffectsHolder::RemoveSyncEffects` (0x007A0DC0): the holder's sync effects ([`crate::sync::is_sync`], the
    /// matcher `IsSync` 0x00A653D0) ended, each with its REMOVE_EFFECT, through `RemoveMatchingEffects` with the
    /// protection on (0x007A0D30's twin with `includeProtected` false): the matchers for duration types 6, 5 and 4 are
    /// added as exclusions, so a sync death (duration type 6), an innate or an equipped effect stays. The exe calls it
    /// as an object is deactivated (`CCObject::SetActive` 0x00698E3A) and before a safe `SetPosition` moves a creature
    /// (0x00655643), so a grab does not outlast the creature's place. No data to say what is sync: nothing is.
    pub(crate) fn remove_sync_effects(&mut self, holder: u32) {
        let Some(data) = self.data else { return };
        self.remove_effects_where(holder, |e| crate::sync::is_sync(data, e));
    }
}

/// `SEffectsHolder::HasEffectOfType` (0x0079F6C0): whether the list holds an effect of the type (`EffectMatcher::TypeIs` as
/// the only matcher, through `EffectList::CollectEffectsMatchingPattern`). Whether that collection passes over an
/// invalid effect is not read: INFERRED that it does, as the apply's "already held" test (0x007A0E30 at 0x007A11DC) has
/// always been taken here.
pub fn has_effect_of_type(effects: &[EffectData], kind: i32) -> bool {
    effects.iter().any(|e| e.kind == kind && !e.invalid)
}

/// The effects a save writes for a holder (`EffectsHolder::WriteToSave` 0x00A64E20, from `SEffectsHolder::WriteToSave`
/// 0x0079F200; the list is `SavegameEffectList`, 16623 = 0x40EF, `AddEffectListField` 0x00A64CE0). The writer sizes the
/// save's list at the effects held less those whose invalid word is 1, then walks all the effects in order writing each
/// whose duration type is not INSTANT (+0x28 != 1) into the next slot, until the slots are full. So an invalid effect
/// still listed (a screen shake, kept invalid by its apply) is not written but takes the place of one at the end of the
/// list: the last effect is dropped for each, as vanilla's own save does.
pub fn saved_effects(effects: &[EffectData]) -> Vec<&EffectData> {
    let slots = effects.len() - effects.iter().filter(|e| e.invalid).count();
    effects
        .iter()
        .filter(|e| e.duration_type != DURATION_INSTANT)
        .take(slots)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn effect(id: i32, kind: i32, duration_type: i32, invalid: bool) -> EffectData {
        EffectData {
            id,
            kind,
            duration_type,
            invalid,
            ..EffectData::default()
        }
    }

    #[test]
    fn a_held_type_is_found_unless_the_effect_is_invalid() {
        let list = [effect(1, 4, 3, false), effect(2, 1014, 2, true)];
        assert!(has_effect_of_type(&list, 4));
        assert!(!has_effect_of_type(&list, 1014));
        assert!(!has_effect_of_type(&list, 9));
    }

    #[test]
    fn a_save_skips_instant_effects_and_loses_one_at_the_end_for_each_invalid_one() {
        let list = [
            effect(1, 4, 3, false),
            effect(2, 5, 1, false),
            effect(3, 1040, 3, true),
            effect(4, 1014, 2, false),
        ];
        let ids: Vec<i32> = saved_effects(&list).iter().map(|e| e.id).collect();
        // Three slots (four held, one invalid); the instant is passed over; the invalid one is written in its turn.
        assert_eq!(ids, vec![1, 3, 4]);
        let plain = [effect(1, 4, 3, false), effect(2, 6, 2, false)];
        assert_eq!(saved_effects(&plain).len(), 2);
    }
}
