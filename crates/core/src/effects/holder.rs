//! The effects holder's own functions (`SEffectsHolder`, `EffectsHolder`: the effect list every object keeps), read from
//! the exe: what a holder asks of its list. The removals by filter are `Functions::remove_effects_where`; this is what
//! the holder passes to them and what it keeps for a save.
//!
//! Bevy and the engine's shape: the exe's holder is a mixin of every object (the vtable thunks `SEffectsHolder::GetObjectType`
//! 0x006898D0, `CreateVisual` 0x00689AA0, `RunEventScript` 0x00689B20, `CallAttributeVfunction15` 0x00699F20, `PlayAnimation`
//! 0x00699F30, `SetFadeScale` 0x00699F60 only forward to the object's own slots), which `World` does as one object type.

use super::EffectData;
use crate::vm::functions::Functions;

impl Functions<'_> {
    /// `EffectsHolder::RemoveSyncEffects` (0x007A0DC0): the holder's sync effects ([`crate::sync::is_sync`], the
    /// matcher `IsSync` 0x00A653D0) ended, each with its REMOVE_EFFECT, through `RemoveMatchingEffects` with the
    /// protection on (0x007A0D30's twin with `includeProtected` false): the matchers for duration types 6, 5 and 4 are
    /// added as exclusions, so a sync death (duration type 6), an innate or an equipped effect stays. The exe calls it
    /// as an object is deactivated (`CCObject::SetActive` 0x00698E3A) and before a safe `SetPosition` moves a creature
    /// (0x00655643), and as a jump finds its safe spot (`JumpToObject` at 0x007A3F48, `JumpToLocation` 0x007A4100 at
    /// 0x007A42AD), so a grab does not outlast the creature's place. No data to say what is sync: nothing is.
    pub fn remove_sync_effects(&mut self, holder: u32) {
        let Some(data) = self.data else { return };
        self.remove_effects_where(holder, |e| crate::sync::is_sync(data, e));
    }
}

/// `SEffectsHolder::HasEffectOfType` (0x0079F6C0): whether the list holds an effect of the type (`EffectMatcher::TypeIs` as
/// the only matcher, through `EffectList::CollectEffectsMatchingPattern` 0x00A64A80). That collection keeps every effect the matchers
/// accept (`CGameEffect::MatchesAll` 0x00A64770 runs only them) and does not itself skip an invalid one, which the exe keeps listed
/// until the next update pass; Paragon drops it at once (manager.rs), so nothing tells the two apart but a walk taken between,
/// and the test here passes over the invalid one the apply's "already held" test (0x007A0E30 at 0x007A11DC) has always passed.
pub fn has_effect_of_type(effects: &[EffectData], kind: i32) -> bool {
    effects.iter().any(|e| e.kind == kind && !e.invalid)
}

/// The type of the effect a summoned creature's link to its summoner is (0x3F1, `CCCreature::GetSummonEffectObject`).
pub const SUMMON_LINK: i32 = 0x3F1;

/// `CCCreature::GetSummonEffectObject` (0x006BCE50) for a creature that is summoned (the attribute at +0x604, the caller's to
/// say): the effects of type 0x3F1 on the creature are collected (`EffectMatcher::TypeIs` the one matcher); when exactly one is
/// held, its first object argument (`CDataArrays::GetObject(0)`) answers, else -1. Its one caller is the interface
/// (0x0060C906), the host's.
pub fn summon_effect_object(effects: &[EffectData]) -> u32 {
    let mut links = effects.iter().filter(|e| e.kind == SUMMON_LINK);
    match (links.next(), links.next()) {
        (Some(only), None) => only
            .objects
            .first()
            .copied()
            .unwrap_or(crate::vm::value::OBJECT_INVALID),
        _ => crate::vm::value::OBJECT_INVALID,
    }
}

/// The effects a save writes for a holder (`EffectsHolder::WriteToSave` 0x00A64E20, from `SEffectsHolder::WriteToSave`
/// 0x0079F200; the list is `SavegameEffectList`, 16623 = 0x40EF, `AddEffectListField` 0x00A64CE0). The writer sizes the
/// save's list at the effects held less those whose invalid word is 1 (collected at 0x00A64ECC), then walks all the effects in
/// order writing each whose invalid word (+0x48) is not 1 (`CMP dword ptr [ESI + 0x48], 1` at 0x00A64F33) into the next slot, the
/// forwarder's `JMP` at 0x0079F20D passing the holder on: the effects not invalid, in order, with no test of the duration type,
/// so an instant effect still held is written and none is dropped.
pub fn saved_effects(effects: &[EffectData]) -> Vec<&EffectData> {
    effects.iter().filter(|e| !e.invalid).collect()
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

    /// A summoned creature names its summoner through its one summon link; none, or two, name no one (0x006BCE50).
    #[test]
    fn a_summoned_creature_names_its_summoner_by_its_one_link() {
        let mut link = effect(1, SUMMON_LINK, 3, false);
        link.objects = vec![42];
        assert_eq!(summon_effect_object(&[link.clone(), effect(2, 4, 3, false)]), 42);
        assert_eq!(
            summon_effect_object(&[effect(2, 4, 3, false)]),
            crate::vm::value::OBJECT_INVALID
        );
        assert_eq!(
            summon_effect_object(&[link.clone(), link]),
            crate::vm::value::OBJECT_INVALID
        );
    }

    /// `EffectsHolder::WriteToSave` 0x00A64E20 (0x00A64F33): every effect whose invalid word is not 1 is written, in order, an instant
    /// one too; the invalid ones are left out and nothing else is dropped.
    #[test]
    fn a_save_writes_every_effect_that_is_not_invalid_in_order() {
        let list = [
            effect(1, 4, 3, false),
            effect(2, 5, 1, false),
            effect(3, 1040, 3, true),
            effect(4, 1014, 2, false),
        ];
        let ids: Vec<i32> = saved_effects(&list).iter().map(|e| e.id).collect();
        assert_eq!(ids, vec![1, 2, 4]);
        let plain = [effect(1, 4, 3, false), effect(2, 6, 2, false)];
        assert_eq!(saved_effects(&plain).len(), 2);
    }
}
