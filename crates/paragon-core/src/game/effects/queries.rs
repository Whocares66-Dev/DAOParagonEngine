//! What other rules ask of a holder's effects, and which of them a save writes.
//!
//! Nothing here changes an effect. Each answer reads the holder's list as it stands: the flags its valid effects lay on
//! it (which disable its combat, talents, spells, skills, items or input), whether an effect type counts as hostile,
//! whether the list holds an effect of a type, the effects a script's filter picks, and the effects a save writes. An
//! effect refused or ended and still listed (until its holder's next update drops it) is passed over by every answer
//! but one: [`has_effect_of_type`], whose one caller in the exe asks no validity.
//!
//! In the exe: `EffectsHolder::GetEffectsFlags` 0x00A64740 with `EffectList::GetEffectFlags` 0x00A646E0,
//! `CCParty::GetCommonEffectFlags` 0x0062FFC0, `CGameEffect::ConsidersHostile` 0x00A653B0,
//! `SEffectsHolder::HasEffectOfType` 0x0079F6C0, `EffectsHolder::WriteToSave` 0x00A64E20.

use super::{EffectData, EffectList};
use crate::scripting::value::OBJECT_INVALID;
use crate::tables::{apr_base, effects};
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;
use crate::world::state::object::model_state::ModelState;

/// `CGameEffect::ConsidersHostile` (0x00A653B0): whether an effect of type `kind` counts as hostile, its effects.gda
/// (table 0x88) `BConsiderHostile` (column hash 0x1F420294) at the type's row not 0, through `GetEffectsTableInt`
/// (0x00A65260) with the default 0: false with no tables, no row or no cell.
pub fn considers_hostile(data: &dyn Data, kind: i32) -> bool {
    effects::b_consider_hostile(data, kind) != 0
}

/// The flags of an object's valid effects together (`EffectsHolder::GetEffectsFlags` 0x00A64740,
/// `EffectList::GetEffectFlags` 0x00A646E0 OR-ing each listed effect's +0x3C and skipping the invalid ones, +0x48 not
/// 0) with, for a creature, its base flags (0x006A9000: apr_base's `DefaultEffectFlags`, which the appearance entry's
/// loader reads into +0xA0 at 0x0074842D-0x0074843C): 0 for an area, the module or an object not there.
pub fn effects_flags(world: &World, data: &dyn Data, object: u32) -> i32 {
    let (Some(o), Some(effects)) = (world.get(object), world.effects(object)) else {
        return 0;
    };
    flags_from_parts(data, o.kind, world.model_state(object), effects)
}

/// GetEffectsFlags for both ECS queries and script calls.
pub fn flags_from_parts(data: &dyn Data, kind: ObjectType, model: Option<&ModelState>, effects: &EffectList) -> i32 {
    if matches!(kind, ObjectType::Area | ObjectType::Module) {
        return 0;
    }
    effects.valid().fold(base_flags(data, kind, model), |f, e| f | e.flags)
}

fn base_flags(data: &dyn Data, kind: ObjectType, model: Option<&ModelState>) -> i32 {
    model
        .filter(|_| kind == ObjectType::Creature)
        .map_or(0, |m| apr_base::default_effect_flags(data, m.appearance))
}

/// An object's own effect flags, with no effect's among them (`EffectsHolder`'s slot 3, +0xC, which `GetEffectsFlags`
/// 0x00A64740 calls first at 0x00A64749): for a creature its appearance's `DefaultEffectFlags` (0x006A9000, apr_base),
/// 0 for anything else or an object not there. `Commands::UseAbilityStart` (0x00743F50) asks this slot itself, not
/// `GetEffectsFlags`.
pub(crate) fn default_effect_flags(world: &World, data: &dyn Data, object: u32) -> i32 {
    world
        .get(object)
        .map_or(0, |o| base_flags(data, o.kind, world.model_state(object)))
}

/// `CCParty::GetCommonEffectFlags` (0x0062FFC0): the flags every selected creature has, the AND of each one's
/// [`effects_flags`] over the selection (`CCParty` +0x194), from 0xFFFFFFFF: with nobody selected it is all ones
/// (DAOLib dev/GUI.md, "The cursor"). The attack cursor tests its bit 4 ([`super::FLAG_DISABLE_COMBAT`], `test bl, 4`
/// at 0x0070CE4A).
pub(crate) fn common_effect_flags(world: &World, data: &dyn Data) -> i32 {
    crate::game::party::selection::selected_creatures(world).fold(-1, |all, o| all & effects_flags(world, data, o))
}

/// `SEffectsHolder::HasEffectOfType` (0x0079F6C0): whether the list holds an effect of the type
/// (`EffectMatcher::TypeIs` as the only matcher, through `EffectList::CollectEffectsMatchingPattern` 0x00A64A80). That
/// collection keeps every effect the matchers accept and has no test of the invalid word, so an effect ended or refused
/// and still listed, until its holder's next update drops it, counts as held. Its one caller is the apply's test for an
/// instant effect with an animation (`ApplyEffect` 0x007A0E30 at 0x007A120D).
pub(crate) fn has_effect_of_type(effects: &EffectList, kind: i32) -> bool {
    effects.with_invalid().iter().any(|e| e.kind == kind)
}

/// The effects a save writes for a holder (`EffectsHolder::WriteToSave` 0x00A64E20, from `SEffectsHolder::WriteToSave`
/// 0x0079F200; the list is `SavegameEffectList`, 16623 = 0x40EF): every effect whose invalid word (+0x48) is not 1
/// (`CMP dword ptr [ESI + 0x48], 1` at 0x00A64F33), in order, with no test of the duration type, so an instant effect
/// still held is written and none is dropped.
pub fn saved_effects(effects: &EffectList) -> impl Iterator<Item = &EffectData> {
    effects.valid()
}

/// The effects on an object a script's filter takes (GetEffects and its kin: a type of 0, an ability of 0 or below and
/// an invalid creator each take any), the invalid ones too.
pub(crate) fn effects_on(world: &World, object: u32, kind: i32, ability: i32, creator: u32) -> Vec<EffectData> {
    world.effects(object).map_or(Vec::new(), |o| {
        o.with_invalid()
            .iter()
            .filter(|e| kind == 0 || e.kind == kind)
            .filter(|e| ability <= 0 || e.ability == ability)
            .filter(|e| creator == OBJECT_INVALID || e.creator == creator)
            .cloned()
            .collect()
    })
}
