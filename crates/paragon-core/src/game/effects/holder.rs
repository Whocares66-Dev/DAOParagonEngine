//! A summoned creature's link to its summoner, as an effect carries it (type 0x3F1): the creature and party code that
//! reads a holder's effects for it (`CCCreature::GetSummonEffectObject` 0x006BCE50, `RefreshPoolMemberState`
//! 0x006BBCB0), and the interface's choice of the creature its screens open on (`SelectDefaultCharacter` 0x0060C890).

use super::EffectData;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::creature::records::SummonLink;

/// The type of the effect a summoned creature's link to its summoner is (0x3F1, `CCCreature::GetSummonEffectObject`).
pub const SUMMON_LINK: i32 = 0x3F1;

/// `CCCreature::GetSummonEffectObject` (0x006BCE50) for a creature that is summoned (the attribute at +0x604, the
/// caller's to say): the effects of type 0x3F1 on the creature are collected (`EffectMatcher::TypeIs` the one matcher);
/// when exactly one is held, its first object argument (`CDataArrays::GetObject(0)`) answers, else -1. Its one caller
/// is the interface (0x0060C906), the host's.
pub(crate) fn summon_effect_object(effects: &[EffectData]) -> u32 {
    only_link(effects).map_or(OBJECT_INVALID, |link| link_object(link, 0))
}

/// The one effect of type [`SUMMON_LINK`] among `effects`, none where there is not exactly one.
fn only_link(effects: &[EffectData]) -> Option<&EffectData> {
    let mut links = effects.iter().filter(|e| e.kind == SUMMON_LINK);
    match (links.next(), links.next()) {
        (Some(only), None) => Some(only),
        _ => None,
    }
}

/// A link's object argument at `index` (`CDataArrays::GetObject`), none (-1) where it has none.
fn link_object(link: &EffectData, index: usize) -> u32 {
    link.script.objects().get(index).copied().unwrap_or(OBJECT_INVALID)
}

/// Part of `RefreshPoolMemberState` (0x006BBCB0) (the summon link it reads) reads a lone link in either direction. A
/// refreshed `SummonedCreatureID` always has a value, even when the engine stores -1 (0x006BBED1).
pub(crate) fn summon_state(effects: &[EffectData], creature: u32) -> SummonLink {
    match only_link(effects) {
        Some(link) if link_object(link, 0) == creature => SummonLink {
            is_summoned: false,
            summoned_creature: Some(link_object(link, 1)),
        },
        other => SummonLink {
            is_summoned: other.is_some(),
            summoned_creature: Some(OBJECT_INVALID),
        },
    }
}

/// In GUI mode, redirect a controlled pool member to its summoner when the link names one
/// (`GUI::DragonAgeGUISystem::SelectDefaultCharacter` 0x0060C890, 0x0060C906).
pub(crate) fn summon_redirect(effects: &[EffectData], creature: u32, in_pool: bool, gui_mode: bool) -> Option<u32> {
    if !(gui_mode && in_pool) {
        return None;
    }
    let summoner = summon_effect_object(effects);
    (summoner != creature && summoner != OBJECT_INVALID).then_some(summoner)
}
