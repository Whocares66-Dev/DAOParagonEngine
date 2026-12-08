//! Remove held effects by handle, filter or creator.

use crate::game::effects::script_commands::{self, CREATOR_ANY};
use crate::game::effects::{DURATION_DEATH, DURATION_INNATE, life};
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::tables::effects;
use crate::world::state::object::ObjectType;

/// The injuries' abilities: `EffectMatcher::AbilityIsInjury` (0x00651850) takes an ability above 500000 and below
/// 0x7A184.
const INJURIES: std::ops::RangeInclusive<i32> = 500_001..=500_099;

impl Functions<'_> {
    pub(crate) fn remove_effect_command(&mut self, m: &mut Machine) -> Result<(), String> {
        // RemoveEffect (ScriptCommand::REMOVEEFFECT 0x00674590): a null effect does nothing, and one whose own duration
        // type (+0x28) is 5 or 6, innate or death, is never removed (both skip to the free); else what matches its id
        // (+0x20) goes, through the holder's 0x007A0C90 with its flag 0 (pushed at 0x00674635), which adds the matchers
        // "duration type != 6, 5, 4" (0x00695400 negated, 0x007A0CA2-0x007A0D0C) on the holder's own effects, and skips
        // an already invalid one (0x007A0A90): `removable`. So an equipped item's effect (4) stays, as when
        // effect_death_h's Effects_RemoveAllEffects (core_h) walks GetEffects and removes each at death (#305).
        let target = m.pop_object()?;
        if let Some(e) = script_commands::pop_effect_or_null(m)?
            && e.duration_type != DURATION_INNATE
            && e.duration_type != DURATION_DEATH
        {
            let id = e.id;
            life::remove_effects_where(&mut self.game, target, |held| held.id == id);
        }
        Ok(())
    }

    pub(crate) fn remove_effects_by_parameters(&mut self, m: &mut Machine) -> Result<(), String> {
        // RemoveEffectsByParameters (0x00673940, effect_access.md): by type unless 0, by
        // ability where above 0, by creator unless none; on any holder, an area too.
        let target = m.pop_object()?;
        let kind = m.pop_int()?;
        let ability = m.pop_int()?;
        let creator = m.pop_object()?;
        // CMP EAX,-1 / JZ at 0x00673A5C: only -1 omits CreatorIs, and OBJECT_INVALID is -1.
        life::remove_effects_where(&mut self.game, target, |e| {
            (kind == 0 || e.kind == kind)
                && (ability <= 0 || e.ability == ability)
                && (creator == CREATOR_ANY || e.creator == creator)
        });
        Ok(())
    }

    pub(crate) fn remove_all_effects(&mut self, m: &mut Machine) -> Result<(), String> {
        // RemoveAllEffects (0x00673AB0, effect_access.md): bIgnoreInjuries leaves the injuries ([`INJURIES`]); bDeath
        // takes only the types whose effects.gda IgnoreDeath is 0 (`EffectMatcher::IgnoreDeathIs` 0x00651830 over
        // `CGameEffect::GetIgnoreDeath` 0x00A653A0, [`effects::ignore_death`]).
        let target = m.pop_object()?;
        let ignore_injuries = m.pop_int()? != 0;
        let death = m.pop_int()? != 0;
        let tables = self.game.tables();
        let ignores_death = |kind: i32| effects::ignore_death(tables, kind) != 0;
        life::remove_effects_where(&mut self.game, target, |e| {
            !(ignore_injuries && INJURIES.contains(&e.ability)) && !(death && ignores_death(e.kind))
        });
        Ok(())
    }

    pub(crate) fn remove_effects_by_creator(&mut self, m: &mut Machine) -> Result<(), String> {
        // RemoveEffectsByCreator (0x00674690, effect_access.md): the creator's effects, of the ability unless 0 (a
        // negative one is a filter too), on the objects of the creator's area alone: not the area's own, nor any
        // elsewhere. A creator in no area makes the exe read through a null list (a crash); here nothing is done.
        let creator = m.pop_object()?;
        let ability = m.pop_int()?;
        let Some(area) = self
            .game
            .world
            .get(creator)
            .filter(|o| !matches!(o.kind, ObjectType::Area | ObjectType::Module))
            .and(self.game.world.place(creator))
            .map(|o| o.area)
            .filter(|&a| self.is_area(a))
        else {
            return Ok(());
        };
        // The area's list (+0x690, `LEA ESI,[EAX+0x690]` at 0x0067471F) walked in its order, by x
        // (`World::objects_by_x`), so the holders' removals, and the REMOVE_EFFECT events they raise, come in that
        // order.
        let here = self.game.world.objects_by_x(area);
        for id in here {
            life::remove_effects_where(&mut self.game, id, |e| {
                e.creator == creator && (ability == 0 || e.ability == ability)
            });
        }
        Ok(())
    }
}
