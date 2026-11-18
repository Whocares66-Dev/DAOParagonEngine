//! A summoned creature's link to its summoner, as an effect carries it (type 0x3F1): the creature and party code that reads
//! a holder's effects for it (`CCCreature::GetSummonEffectObject` 0x006BCE50, `RefreshPoolMemberState` 0x006BBCB0), and
//! the interface's choice of the creature its screens open on (`SelectDefaultCharacter` 0x0060C890).

use super::EffectData;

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
            .script
            .objects()
            .first()
            .copied()
            .unwrap_or(crate::scripting::value::OBJECT_INVALID),
        _ => crate::scripting::value::OBJECT_INVALID,
    }
}

/// The creature's `SummonedCreatureID` attribute (+0x614), as `CCCreature::RefreshPoolMemberState` 0x006BBCB0 sets it: with exactly
/// one effect of type [`SUMMON_LINK`] whose first object is the creature itself (0x006BBE74, `JNZ` 0x006BBE7C not taken), that
/// effect's second object (`GetObject(1)`, CALL 0x006BBEA2); else none, the attribute's -1 (`PUSH -1` at 0x006BBED1), whether the
/// effect names another creature (0x006BBEAF) or there is not exactly one (0x006BBEB3).
pub fn summoned_creature_id(effects: &[EffectData], creature: u32) -> Option<u32> {
    let mut links = effects.iter().filter(|e| e.kind == SUMMON_LINK);
    match (links.next(), links.next()) {
        (Some(only), None)
            if only
                .script
                .objects()
                .first()
                .copied()
                .unwrap_or(crate::scripting::value::OBJECT_INVALID)
                == creature =>
        {
            Some(
                only.script
                    .objects()
                    .get(1)
                    .copied()
                    .unwrap_or(crate::scripting::value::OBJECT_INVALID),
            )
        }
        _ => None,
    }
}

/// The creature's `IsSummonedCreature` attribute (+0x604), as `CCCreature::RefreshPoolMemberState` 0x006BBCB0 sets it for a
/// creature in the party pool: exactly one effect of type [`SUMMON_LINK`] (0x006BBDF8 pushes the matcher, 0x006BBE5B counts one)
/// whose first object is not the creature itself (0x006BBE89); else 0.
pub fn is_summoned_creature(effects: &[EffectData], creature: u32) -> bool {
    let mut links = effects.iter().filter(|e| e.kind == SUMMON_LINK);
    matches!((links.next(), links.next()), (Some(only), None)
        if only.script.objects().first().copied().unwrap_or(crate::scripting::value::OBJECT_INVALID) != creature)
}

/// The creature the screens select by default instead of the controlled one (`GUI::DragonAgeGUISystem::SelectDefaultCharacter`
/// 0x0060C890, 0x0060C906): in the GUI game mode (3), a controlled creature in the party pool that [`is_summoned_creature`]
/// answers for the object of its summon link ([`summon_effect_object`]) unless that is -1; none otherwise.
pub fn summon_redirect(effects: &[EffectData], creature: u32, in_pool: bool, gui_mode: bool) -> Option<u32> {
    if !(gui_mode && in_pool && is_summoned_creature(effects, creature)) {
        return None;
    }
    Some(summon_effect_object(effects)).filter(|&o| o != crate::scripting::value::OBJECT_INVALID)
}
