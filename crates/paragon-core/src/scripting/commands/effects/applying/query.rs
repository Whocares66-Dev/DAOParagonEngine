//! Query the effects an object holds and the flags they impose.

use super::EFFECTS;
use crate::game::combat::is_creature;
use crate::game::effects::queries::effects_flags;
use crate::game::effects::script_commands;
use crate::game::effects::{EffectList, death::has_top_death_effect, queries};
use crate::scripting::commands::Functions;
use crate::scripting::commands::machine::helpers::{opt_int, opt_object};
use crate::scripting::commands::names::GET_EFFECTS;
use crate::scripting::machine::Machine;
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::state::object::ObjectType;

impl Functions<'_> {
    pub(crate) fn get_effects_by_creator(&self, m: &mut Machine, args: u8) -> Result<(), String> {
        // GetEffectsByCreator (COMMAND_GETEFFECTSBYCREATOR 0x00673FB0): pops the creator, nAbilityID and, with three
        // arguments, nType (0 any). The effects of every object in the creator's area (an area as creator: itself) and
        // then the area's own, each holder's list in order, collected by `EffectList::CollectMatchingEffects`
        // 0x00A64950: valid ones only, the type (0 any), the creator (invalid any), the ability (+0x44; 0 any, any
        // other value exactly, -1 too). The area: the creator itself where it is one (slot +0x8 at 0x00674073), else a
        // `CCObject`'s (slot +0x18 at 0x00674087) area id +0x254 through `GetAreaById` (0x005D5960 at 0x0067409E),
        // which answers only an area; the module, or an object in no area, has none and the array is empty (`JZ` at
        // 0x0067408B, 0x006740A7). The area's objects are walked in its list's order (+0x690 at 0x006740AD,
        // `World::objects_by_x`), its own holder (+0xCC at 0x00674135) last. nType is popped only with more than 2
        // arguments (`JLE` at 0x00674044), else 0. A creator that is no game object is called through unchecked
        // (0x0067406C), a crash; here the array is empty. The -0x27F and -0x27E of a failed pop or push (0x0067401D,
        // 0x00674184): `?` here, `Machine::push` cannot fail.
        let creator = m.pop_object()?;
        let ability = m.pop_int()?;
        let kind = opt_int(m, args, 3, 0)?;
        let area = self
            .game
            .world
            .get(creator)
            .zip(self.game.world.place(creator))
            .and_then(|(c, c_place)| match c.kind {
                ObjectType::Area => Some(creator),
                k if k.is_object() => Some(c_place.area),
                _ => None,
            })
            .filter(|&a| self.is_area(a));
        let holders = area.map_or_else(Vec::new, |area| self.game.world.objects_by_x(area));
        let handles = holders
            .into_iter()
            .chain(area)
            .flat_map(|id| queries::effects_on(self.game.world, id, kind, 0, creator))
            .filter(|e| !e.invalid && (ability == 0 || e.ability == ability))
            .map(script_commands::effect_value)
            .collect();
        m.push(Value::array(EFFECTS, handles));
        Ok(())
    }

    pub(crate) fn has_death_effect(&self, m: &mut Machine, args: u8) -> Result<(), String> {
        // HasDeathEffect (0x00668A20, case 0x00668B85; DAOLib dev/script_commands/stats.md): the creature's top effect
        // a valid death-duration one (`HasTopDeathEffect` 0x0079F4A0, called at 0x00668B90 on the holder, `ADD
        // ECX,0x70`), and with the first int above 0 (`SETG`, 0x00668B89) its flag 3 set too; dead by health alone, or
        // anything not a creature, FALSE.
        let (object, flag, _) = Self::pop_object_property(m, args)?; // CALL 0x00A2F6D0 at 0x00668A2E
        let require_flag3 = flag > 0; // CALL 0x00A2F3C0 at 0x00668A5F
        let world = &*self.game.world;
        let dying = is_creature(world, object)
            && world
                .effects(object)
                .is_some_and(|e| has_top_death_effect(e, require_flag3)); // CALL 0x0079F4A0 at 0x00668B90
        m.push(Value::Int(dying.into()));
        Ok(())
    }

    pub(crate) fn get_effects_flags(&self, m: &mut Machine, args: u8) -> Result<(), String> {
        // GetEffectsFlags (0x00668A20, effect_access.md): the flags of its valid effects together with a creature's
        // base flags (0x006A9000, apr_base's DefaultEffectFlags, 0x00748434); 0 for an area or the module.
        let (object, _, _) = Self::pop_object_property(m, args)?;
        m.push(Value::Int(effects_flags(self.game.world, self.game.tables, object)));
        Ok(())
    }

    /// GetEffects (712) and GetHasEffects (177): one handler in the exe (`ScriptCommand::GetEffectsOrHasEffects`
    /// 0x00673D70), which pops for both and then switches on the number for what it pushes. The object, the type and
    /// the ability, an ability of -1 taken as 0 (0x00673DD0); then the creator for more than 3 arguments (else -1),
    /// the duration type for more than 4 (else 0) and the id for more than 5 (else -1). The holder (the game object's
    /// slot 0x3C) is asked `EffectsHolder::CollectMatchingEffects` (0x00A64D10), which asks
    /// `EffectList::CollectMatchingEffects` (0x00A64950) with includeInvalid 0: valid effects only, the type (0 any),
    /// the creator (-1 any), the ability (0 any, so an effect of ability 0 cannot be asked for alone), the id (-1
    /// any) and the duration type (0 any), each otherwise exactly. So an effect listed invalid, a refused one before
    /// its holder's next age among them, is not given back. GetEffects pushes the matches as an effect array;
    /// GetHasEffects pushes whether there is any, by the same filters, the creator, duration type and id among them.
    pub(crate) fn get_effects_or_has_effects(&self, m: &mut Machine, command: u16, args: u8) -> Result<(), String> {
        let object = m.pop_object()?;
        let kind = m.pop_int()?;
        let ability = m.pop_int()?;
        let ability = if ability == -1 { 0 } else { ability };
        let creator = opt_object(m, args, 4)?;
        let duration_type = opt_int(m, args, 5, 0)?;
        let id = opt_int(m, args, 6, -1)?;
        let mut found = self
            .game
            .world
            .effects(object)
            .into_iter()
            .flat_map(EffectList::valid)
            .filter(|e| {
                (kind == 0 || e.kind == kind)
                    && (creator == OBJECT_INVALID || e.creator == creator)
                    && (ability == 0 || e.ability == ability)
                    && (id == -1 || e.id == id)
                    && (duration_type == 0 || e.duration_type == duration_type)
            });
        if command == GET_EFFECTS {
            let handles = found.cloned().map(script_commands::effect_value).collect();
            m.push(Value::array(EFFECTS, handles));
        } else {
            m.push(Value::Int(found.next().is_some().into()));
        }
        Ok(())
    }
}
