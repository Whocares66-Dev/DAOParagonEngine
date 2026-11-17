//! What other rules ask of a holder's effects, and which of them a save writes.
//!
//! Nothing here changes an effect. Each answer reads the holder's list as it stands: the flags its valid effects lay on
//! it (which disable its combat, talents, spells, skills, items or input), whether an effect type counts as hostile,
//! whether the list holds an effect of a type, the effects a script's filter picks, and the effects a save writes. An
//! effect refused or ended and still listed (until its holder's next update drops it) is passed over by every answer but
//! one: [`has_effect_of_type`], whose one caller in the exe asks no validity.
//!
//! In the exe: `EffectsHolder::GetEffectsFlags` 0x00A64740 with `EffectList::GetEffectFlags` 0x00A646E0,
//! `CCParty::GetCommonEffectFlags` 0x0062FFC0, `CGameEffect::ConsidersHostile` 0x00A653B0,
//! `SEffectsHolder::HasEffectOfType` 0x0079F6C0, `EffectsHolder::WriteToSave` 0x00A64E20.

use super::{EffectData, EffectList, TABLE_EFFECTS};
use crate::TABLE_APPEARANCE;
use crate::scripting::commands::Functions;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// `CGameEffect::ConsidersHostile` (0x00A653B0): whether an effect of type `kind` counts as hostile, its effects.gda
/// (table 0x88) `BConsiderHostile` (column hash 0x1F420294) at the type's row not 0, through `GetEffectsTableInt`
/// (0x00A65260) with the default 0: false with no tables, no row or no cell.
pub fn considers_hostile(data: Option<&dyn crate::world::game::Data>, kind: i32) -> bool {
    data.and_then(|d| d.m2da_int(TABLE_EFFECTS, "BConsiderHostile", kind, ""))
        .unwrap_or(0)
        != 0
}

/// The flags of an object's valid effects together (`EffectsHolder::GetEffectsFlags` 0x00A64740, `EffectList::GetEffectFlags`
/// 0x00A646E0 OR-ing each listed effect's +0x3C and skipping the invalid ones, +0x48 not 0) with, for a creature, its base
/// flags (0x006A9000: apr_base's `DefaultEffectFlags`, which the appearance entry's loader reads into +0xA0 at
/// 0x0074842D-0x0074843C): 0 for an area, the module or an object not there.
pub fn effects_flags(world: &World, data: Option<&dyn crate::world::game::Data>, object: u32) -> i32 {
    world
        .get(object)
        .filter(|o| !matches!(o.kind, ObjectType::Area | ObjectType::Module))
        .map_or(0, |o| {
            let base = if o.kind == ObjectType::Creature {
                data.and_then(|d| d.m2da_int(TABLE_APPEARANCE, "DefaultEffectFlags", o.appearance, ""))
                    .unwrap_or(0)
            } else {
                0
            };
            o.effects.valid().fold(base, |f, e| f | e.flags)
        })
}

/// `CCParty::GetCommonEffectFlags` (0x0062FFC0): the flags every selected creature has, the AND of each one's
/// [`effects_flags`] over the selection (`CCParty` +0x194), from 0xFFFFFFFF: with nobody selected it is all ones (DAOLib
/// dev/GUI.md, "The cursor"). The attack cursor tests its bit 4 ([`super::FLAG_DISABLE_COMBAT`], `test bl, 4` at
/// 0x0070CE4A).
pub fn common_effect_flags(world: &World, data: Option<&dyn crate::world::game::Data>) -> i32 {
    crate::game::party::selection::selection(world)
        .into_iter()
        .fold(-1, |all, o| all & effects_flags(world, data, o))
}

/// `SEffectsHolder::HasEffectOfType` (0x0079F6C0): whether the list holds an effect of the type (`EffectMatcher::TypeIs`
/// as the only matcher, through `EffectList::CollectEffectsMatchingPattern` 0x00A64A80). That collection keeps every
/// effect the matchers accept and has no test of the invalid word, so an effect ended or refused and still listed, until
/// its holder's next update drops it, counts as held. Its one caller is the apply's test for an instant effect with an
/// animation (`ApplyEffect` 0x007A0E30 at 0x007A120D).
pub fn has_effect_of_type(effects: &EffectList, kind: i32) -> bool {
    effects.with_invalid().iter().any(|e| e.kind == kind)
}

/// The effects a save writes for a holder (`EffectsHolder::WriteToSave` 0x00A64E20, from `SEffectsHolder::WriteToSave`
/// 0x0079F200; the list is `SavegameEffectList`, 16623 = 0x40EF): every effect whose invalid word (+0x48) is not 1 (`CMP
/// dword ptr [ESI + 0x48], 1` at 0x00A64F33), in order, with no test of the duration type, so an instant effect still held
/// is written and none is dropped.
pub fn saved_effects(effects: &EffectList) -> impl Iterator<Item = &EffectData> {
    effects.valid()
}

impl Functions<'_> {
    /// The effects on an object a script's filter takes (GetEffects and its kin: a type of 0, an ability of 0 or below and
    /// an invalid creator each take any), the invalid ones too.
    pub(crate) fn effects_on(&self, object: u32, kind: i32, ability: i32, creator: u32) -> Vec<EffectData> {
        self.world.get(object).map_or(Vec::new(), |o| {
            o.effects
                .with_invalid()
                .iter()
                .filter(|e| kind == 0 || e.kind == kind)
                .filter(|e| ability <= 0 || e.ability == ability)
                .filter(|e| creator == OBJECT_INVALID || e.creator == creator)
                .cloned()
                .collect()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::effects::{DURATION_INSTANT, DURATION_TEMPORARY, TYPE_VISUAL_EFFECT};

    fn effect(id: i32, kind: i32, duration_type: i32, invalid: bool) -> EffectData {
        EffectData {
            id,
            kind,
            duration_type,
            invalid,
            ..EffectData::default()
        }
    }

    /// `SEffectsHolder::HasEffectOfType` (0x0079F6C0): `TypeIs` is its only matcher and `CollectEffectsMatchingPattern`
    /// (0x00A64A80) tests nothing else, so a listed effect of the type is found whether or not it is invalid.
    #[test]
    fn a_listed_effect_of_the_type_is_held_invalid_or_not() {
        let list: EffectList = vec![effect(1, 4, 3, false), effect(2, 1014, 2, true)].into();
        assert!(has_effect_of_type(&list, 4));
        assert!(has_effect_of_type(&list, 1014), "an invalid effect still listed counts");
        assert!(!has_effect_of_type(&list, 9));
    }

    /// `EffectsHolder::WriteToSave` 0x00A64E20 (0x00A64F33): every effect whose invalid word is not 1 is written, in order,
    /// an instant one too; the invalid ones are left out and nothing else is dropped.
    #[test]
    fn a_save_writes_every_effect_that_is_not_invalid_in_order() {
        let held: EffectList = vec![
            effect(1, TYPE_VISUAL_EFFECT, DURATION_TEMPORARY, false),
            effect(2, TYPE_VISUAL_EFFECT, DURATION_INSTANT, false),
            effect(3, 1040, DURATION_TEMPORARY, true),
            effect(4, 1014, DURATION_TEMPORARY, false),
        ]
        .into();
        let ids: Vec<i32> = saved_effects(&held).map(|e| e.id).collect();
        assert_eq!(ids, [1, 2, 4]);
    }
}
