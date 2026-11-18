//! The script commands' handlers that apply, remove and list the effects an object holds, each a slot of the exe's `CVirtualMachineCommands` table.

use crate::game::effects::record::prepare;
use crate::game::effects::script_commands::CREATOR_ANY;
use crate::game::effects::{
    DURATION_DEATH, DURATION_INNATE, EffectData, TYPE_DEATH, TYPE_DECREASE_PROPERTY, TYPE_MODIFY_PROPERTY,
    TYPE_VISUAL_EFFECT, creator_of,
};
use crate::game::effects::{death::has_top_death_effect, queries::effects_flags};
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{GET_EFFECTS, REMOVE_EFFECT_MODIFY_PROPERTY};
use crate::scripting::machine::Machine;
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::state::object::ObjectType;

impl Functions<'_> {
    pub(crate) fn engine_apply_effect_on_object(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let duration_type = m.pop_int()?;
        let e = crate::game::effects::script_commands::pop_effect_or_null(self.game.world, m)?;
        let target = m.pop_object()?;
        let duration = m.pop_float()?;
        let creator = m.pop_object()?;
        // The ability is popped for more than 5 arguments alone (`5 < argc` at 0x0065CAB5), else it stays 0.
        let ability = if args >= 6 { m.pop_int()? } else { 0 };
        // A null effect: nothing applied (effect_access.md).
        let Some(mut e) = e else { return Ok(()) };
        // Only an object whose type byte (+0x14) is 6 (a creature), 10 (a placeable), 12 (an area of effect) or 4 (an
        // area, which GetObjectById 0x005D5BE0 never answers) takes it; for any other, or none, the effect is freed
        // (0x0065CAFB-0x0065CB07, 0x0065CB6B).
        if !self.game.world.get(target).is_some_and(|o| {
            matches!(
                o.kind,
                ObjectType::Creature | ObjectType::Placeable | ObjectType::AreaOfEffect
            )
        }) {
            return Ok(());
        }
        // A death effect on any target taken (type 7, `CMP [local_18+0x24],7` at 0x0065CB34) whose slot 0x168
        // (`is_immortal`: a creature's, immortal or in a deathblow; another kind's stored int) answers non-zero
        // has slot 0x16C(0) called (0x0065CB52: `set_immortal` 0, whose Health minimum write is the exe's
        // property 7 write) so it dies. The exe does it after Prepare; Prepare reads neither the immortal flag
        // nor the health minimum, so the order shows nothing.
        let immortal = crate::world::creature::immortal::is_immortal(self.game.world, target) != 0; // slot 0x168 at 0x0065CB40
        if e.kind == TYPE_DEATH && immortal {
            crate::world::creature::immortal::set_immortal(self.game.world, target, 0);
        }
        prepare(self.game.world, &mut e, duration_type, duration, creator, ability);
        crate::game::effects::life::apply_effect_on_object(&mut self.game, target, e); // CALL 0x007A1A20 at 0x0065CB5C
        Ok(())
    }

    pub(crate) fn engine_apply_effect_at_location(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // Engine_ApplyEffectAtLocation (0x0065C830, effect_access.md): on the location's
        // area, the effect prepared, its vector 0 the position and 1 the orientation. The
        // creator none makes the area the creator; any other must be the area or an object
        // in it, else the effect is dropped. An area of effect made there is the world's (aoe.rs); a visual
        // effect is kept on the area for the host to draw.
        let duration_type = m.pop_int()?;
        let e = crate::game::effects::script_commands::pop_effect_or_null(self.game.world, m)?;
        let l = crate::game::commands::script_commands::pop_location(self.game.world, m)?;
        let duration = m.pop_float()?;
        let creator = m.pop_object()?;
        let ability = if args > 5 { m.pop_int()? } else { 0 };
        // A null effect copy: nothing (effect_access.md).
        let Some(mut e) = e else { return Ok(()) };
        if self.game.world.get(l.area).is_none_or(|a| a.kind != ObjectType::Area) {
            return Ok(());
        }
        let creator = if creator == OBJECT_INVALID { l.area } else { creator };
        let in_area = creator == l.area
            || self
                .game
                .world
                .get(creator)
                .is_some_and(|o| o.kind != ObjectType::Module && o.area == l.area);
        if !in_area {
            return Ok(());
        }
        prepare(self.game.world, &mut e, duration_type, duration, creator, ability);
        // The location's two vectors as they are: its position (+0x0, `SetVector(0)` at 0x0065C986) and its orientation
        // (+0x10, `SetVector(1)` at 0x0065C9AF), (0, 0, 0) for a location whose orientation was never set.
        e.script.set_vectors(vec![l.position, l.vector()]);
        crate::game::effects::life::hold_effect(&mut self.game, l.area, e);
        Ok(())
    }

    pub(crate) fn remove_effect_command(&mut self, m: &mut Machine) -> Result<(), String> {
        // RemoveEffect (ScriptCommand::REMOVEEFFECT 0x00674590): a null effect does nothing, and one whose own
        // duration type (+0x28) is 5 or 6, innate or death, is never removed (both skip to the free); else
        // what matches its id (+0x20) goes, through the holder's 0x007A0C90 with its flag 0 (pushed at
        // 0x00674635), which adds the matchers "duration type != 6, 5, 4" (0x00695400 negated,
        // 0x007A0CA2-0x007A0D0C) on the holder's own effects, and skips an already invalid one (0x007A0A90):
        // `removable`. So an equipped item's effect (4) stays, as when effect_death_h's
        // Effects_RemoveAllEffects (core_h) walks GetEffects and removes each at death (#305).
        let target = m.pop_object()?;
        if let Some(e) = crate::game::effects::script_commands::pop_effect_or_null(self.game.world, m)?
            && e.duration_type != DURATION_INNATE
            && e.duration_type != DURATION_DEATH
        {
            let id = e.id;
            crate::game::effects::life::remove_effects_where(&mut self.game, target, |held| held.id == id);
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
        crate::game::effects::life::remove_effects_where(&mut self.game, target, |e| {
            (kind == 0 || e.kind == kind)
                && (ability <= 0 || e.ability == ability)
                && (creator == CREATOR_ANY || e.creator == creator)
        });
        Ok(())
    }

    pub(crate) fn remove_all_effects(&mut self, m: &mut Machine) -> Result<(), String> {
        // RemoveAllEffects (0x00673AB0, effect_access.md; `EffectMatcher::AbilityIsInjury` 0x00651850 is an ability above 500000 and below 0x7A184, `IgnoreDeathIs` 0x00651830 the effect's IgnoreDeath against the asked value): bIgnoreInjuries leaves the
        // injuries (abilities 500001 to 500099, `EffectMatcher::AbilityIsInjury` 0x00651850: above 500000 and below
        // 0x7A184); bDeath takes only the types whose
        // effects.gda (136) IgnoreDeath is 0 (`EffectMatcher::IgnoreDeathIs` 0x00651830; all, with no tables at hand;
        // `CGameEffect::GetIgnoreDeath` 0x00A653A0 reads
        // the column through `GetEffectsTableInt` 0x00A65260, whose default is 0).
        let target = m.pop_object()?;
        let ignore_injuries = m.pop_int()? != 0;
        let death = m.pop_int()? != 0;
        let data = self.game.tables;
        let ignores_death = |kind: i32| data.and_then(|d| d.m2da_int(136, "IgnoreDeath", kind, "")).unwrap_or(0) != 0;
        crate::game::effects::life::remove_effects_where(&mut self.game, target, |e| {
            !(ignore_injuries && (500_001..=500_099).contains(&e.ability)) && !(death && ignores_death(e.kind))
        });
        Ok(())
    }

    pub(crate) fn remove_effects_by_creator(&mut self, m: &mut Machine) -> Result<(), String> {
        // RemoveEffectsByCreator (0x00674690, effect_access.md): the creator's effects, of
        // the ability unless 0 (a negative one is a filter too), on the objects of the
        // creator's area alone: not the area's own, nor any elsewhere. A creator in no area
        // makes the exe read through a null list (a crash); here nothing is done.
        let creator = m.pop_object()?;
        let ability = m.pop_int()?;
        let Some(area) = self
            .game
            .world
            .get(creator)
            .filter(|o| !matches!(o.kind, ObjectType::Area | ObjectType::Module))
            .map(|o| o.area)
            .filter(|&a| self.game.world.get(a).is_some_and(|a| a.kind == ObjectType::Area))
        else {
            return Ok(());
        };
        // The area's list (+0x690, `LEA ESI,[EAX+0x690]` at 0x0067471F) walked in its order, by x (`World::objects_by_x`), so
        // the holders' removals, and the REMOVE_EFFECT events they raise, come in that order.
        let here = self.game.world.objects_by_x(area);
        for id in here {
            crate::game::effects::life::remove_effects_where(&mut self.game, id, |e| {
                e.creator == creator && (ability == 0 || e.ability == ability)
            });
        }
        Ok(())
    }

    pub(crate) fn get_effects_by_creator(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // GetEffectsByCreator (COMMAND_GETEFFECTSBYCREATOR 0x00673FB0): pops the creator, nAbilityID and, with
        // three arguments, nType (0 any). The effects of every object in the creator's area (an area as
        // creator: itself) and then the area's own, each holder's list in order, collected by
        // `EffectList::CollectMatchingEffects` 0x00A64950: valid ones only, the type (0 any), the creator
        // (invalid any), the ability (+0x44; 0 any, any other value exactly, -1 too).
        // The area: the creator itself where it is one (slot +0x8 at 0x00674073), else a `CCObject`'s (slot +0x18 at
        // 0x00674087) area id +0x254 through `GetAreaById` (0x005D5960 at 0x0067409E), which answers only an area; the
        // module, or an object in no area, has none and the array is empty (`JZ` at 0x0067408B, 0x006740A7). The
        // area's objects are walked in its list's order (+0x690 at 0x006740AD, `World::objects_by_x`), its own holder (+0xCC
        // at 0x00674135) last.
        // nType is popped only with more than 2 arguments (`JLE` at 0x00674044), else 0. A creator that is no game object is called through
        // unchecked (0x0067406C), a crash; here the array is empty. The -0x27F and -0x27E of a failed pop or
        // push (0x0067401D, 0x00674184): `?` here, `Machine::push` cannot fail.
        let creator = m.pop_object()?;
        let ability = m.pop_int()?;
        let kind = if args > 2 { m.pop_int()? } else { 0 };
        let area = self
            .game
            .world
            .get(creator)
            .and_then(|c| match c.kind {
                ObjectType::Area => Some(creator),
                k if k.is_object() => Some(c.area),
                _ => None,
            })
            .filter(|&a| self.game.world.get(a).is_some_and(|a| a.kind == ObjectType::Area));
        let mut holders: Vec<u32> = area.map_or_else(Vec::new, |area| self.game.world.objects_by_x(area));
        holders.extend(area);
        let found: Vec<EffectData> = holders
            .into_iter()
            .flat_map(|id| crate::game::effects::queries::effects_on(self.game.world, id, kind, 0, creator))
            .filter(|e| !e.invalid && (ability == 0 || e.ability == ability))
            .collect();
        let handles = found
            .into_iter()
            .map(|e| crate::game::effects::script_commands::keep_effect(self.game.world, e))
            .collect();
        m.push(Value::array(0x53, handles));
        Ok(())
    }

    pub(crate) fn has_death_effect(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // HasDeathEffect (0x00668A20, case 0x00668B85; DAOLib dev/script_commands/stats.md): the creature's top
        // effect a valid death-duration one (`HasTopDeathEffect` 0x0079F4A0, called at 0x00668B90 on the holder,
        // `ADD ECX,0x70`), and with the first int above 0 (`SETG`, 0x00668B89) its flag 3 set too; dead by health alone,
        // or anything not a creature, FALSE.
        let (object, flag, _) = Self::pop_object_property(m, args)?; // CALL 0x00A2F6D0 at 0x00668A2E
        let require_flag3 = flag > 0; // CALL 0x00A2F3C0 at 0x00668A5F
        let dying = self
            .game
            .world
            .get(object)
            .is_some_and(|o| o.kind == ObjectType::Creature && has_top_death_effect(o, require_flag3)); // CALL 0x0079F4A0 at 0x00668B90
        m.push(Value::Int(dying.into()));
        Ok(())
    }

    pub(crate) fn get_effects_flags(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // GetEffectsFlags (0x00668A20, effect_access.md): the flags of its valid effects
        // together with a creature's base flags (0x006A9000, apr_base's DefaultEffectFlags, 0x00748434); 0 for an
        // area or the module.
        let (object, _, _) = Self::pop_object_property(m, args)?;
        m.push(Value::Int(effects_flags(self.game.world, self.game.tables, object)));
        Ok(())
    }

    pub(crate) fn apply_effect_visual_effect(&mut self, m: &mut Machine) -> Result<(), String> {
        // ApplyEffectVisualEffect (ScriptCommand::EFFECTVISUALEFFECT 0x0065D300, effect_access.md): a new visual
        // effect (`CGameEffect(4)` at 0x0065D3D2), no Prepare: the duration type its low byte (`MOVZX` at
        // 0x0065D3ED, any value kept), the row in int 0 (`SetInteger(0)` at 0x0065D3FE), the duration in whole
        // milliseconds for any duration type (times the double 1000.0 at 0x00AEBC00, `FISTP` truncating at
        // 0x0065D423), the creator through `SetCreatorFromObjectId` (0x0079F410 at 0x0065D438, [`creator_of`]), the
        // ability as given (0x0065D441). It goes on whatever `GetObjectById` (0x005D5BE0 at 0x0065D452) answers,
        // anything but an area, the module or the party (`ObjectType::is_object`), through the holder's AddEffect
        // (0x007A1A20 at 0x0065D45F, [`Self::hold_effect`]), its type not tested; for any other id it is freed
        // (0x0065D481), made all the same: the constructor took the game's next effect id (0x00A65334) before
        // the target was looked up, so the effect made after has the id past it. The visual's own start, an
        // innate one under a death made no picture, is the type-4 handler's (`visuals::make`,
        // 0x007A00A0). The host draws it from the list.
        // Not ported: the VM's error code for a failed pop (0x0065D338), which is `?` here; `operator new`
        // answering null (0x0065D3CC), which Rust's allocation never does; the free (0x0065D481), which
        // ownership does. Left: the duration's low dword alone stored (0x0065D427), which differs from the
        // whole only past 2^31 ms, some 24 days, a length no script gives a visual.
        let creator = m.pop_object()?;
        let target = m.pop_object()?;
        let vfx = m.pop_int()?;
        let duration_type = i32::from(m.pop_int()? as u8);
        let duration = m.pop_float()?;
        let ability = m.pop_int()?;
        let creator = creator_of(self.game.world, creator);
        let mut e =
            crate::game::effects::record::new_effect(self.game.world, self.game.tables, TYPE_VISUAL_EFFECT, creator);
        e.duration_type = duration_type;
        e.duration_ms = crate::ai::ai_slice::ms_of(duration) as i32;
        e.ability = ability;
        e.script.set_ints(vec![vfx]);
        if self.game.world.get(target).is_some_and(|o| o.kind.is_object()) {
            crate::game::effects::life::hold_effect(&mut self.game, target, e);
        }
        Ok(())
    }

    /// The handler of `APPLY_EFFECT_MODIFY_PROPERTY | REMOVE_EFFECT_MODIFY_PROPERTY`.
    pub(crate) fn apply_effect_modify_property(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        // On OBJECT_SELF, the creature whose effect script runs, not the effect's target;
        // any other effect, or an OBJECT_SELF not a creature, is ignored (0x0066B3C0,
        // effect_access.md). Validity is not checked; twice applied is twice added.
        let e = crate::game::effects::script_commands::pop_effect(self.game.world, m)?;
        let creature = self
            .game
            .world
            .get(m.caller)
            .is_some_and(|o| o.kind == ObjectType::Creature);
        if creature && (e.kind == TYPE_MODIFY_PROPERTY || e.kind == TYPE_DECREASE_PROPERTY) {
            let sign = if command == REMOVE_EFFECT_MODIFY_PROPERTY {
                -1.0
            } else {
                1.0
            };
            crate::game::effects::modify_property::modify_properties(&mut self.game, m.caller, &e, sign);
        }
        Ok(())
    }

    pub(crate) fn engine_apply_effect_on_party(&mut self, m: &mut Machine) -> Result<(), String> {
        // Engine_ApplyEffectOnParty (0x00672200, effect_access.md): prepared once, then a
        // copy (one id for all) to each member of the active party, the creator left out
        // if asked; the pool outside the party gets none. No dead or area test.
        let duration_type = m.pop_int()?;
        let e = crate::game::effects::script_commands::pop_effect_or_null(self.game.world, m)?;
        let duration = m.pop_float()?;
        let creator = m.pop_object()?;
        let ability = m.pop_int()?;
        let exclude_creator = m.pop_int()? != 0;
        // A null effect (an `effect` variable never assigned): nothing prepared, nothing applied (`JZ` at
        // 0x006722D4, past the members' walk).
        let Some(mut e) = e else { return Ok(()) };
        prepare(self.game.world, &mut e, duration_type, duration, creator, ability);
        for member in crate::game::party::membership::members(self.game.world) {
            if self.game.world.get(member).is_some() && !(exclude_creator && member == creator) {
                crate::game::effects::life::apply_effect_on_object(&mut self.game, member, e.clone()); // ApplyEffectOnParty: CALL 0x007A1A20 at 0x006723C5
            }
        }
        Ok(())
    }

    pub(crate) fn signal_damage(&mut self, m: &mut Machine) -> Result<(), String> {
        // SignalDamage (oDamager, oTarget), 0x00662310: popped in that order, both creatures (`GetCreatureById`,
        // 0x0066235B-0x0066236D) or nothing; the rest of its gates (the target in the party, the damager hostile,
        // the one on screen and the other not) and the off-screen arrow are the host's floaty layer's
        // (`FloatyRequest::Damage`).
        let damager = m.pop_object()?;
        let target = m.pop_object()?;
        let creature = |o: u32| {
            self.game
                .world
                .get(o)
                .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature)
        };
        if creature(damager) && creature(target) {
            self.game
                .world
                .interface
                .floaties
                .push(crate::gui::FloatyRequest::Damage { damager, target });
        }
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
    pub(crate) fn get_effects_or_has_effects(&mut self, m: &mut Machine, command: u16, args: u8) -> Result<(), String> {
        let object = m.pop_object()?;
        let kind = m.pop_int()?;
        let ability = m.pop_int()?;
        let ability = if ability == -1 { 0 } else { ability };
        let creator = if args > 3 { m.pop_object()? } else { OBJECT_INVALID };
        let duration_type = if args > 4 { m.pop_int()? } else { 0 };
        let id = if args > 5 { m.pop_int()? } else { -1 };
        let found: Vec<EffectData> = self.game.world.get(object).map_or_else(Vec::new, |o| {
            o.effects
                .list
                .iter()
                .filter(|e| {
                    !e.invalid
                        && (kind == 0 || e.kind == kind)
                        && (creator == OBJECT_INVALID || e.creator == creator)
                        && (ability == 0 || e.ability == ability)
                        && (id == -1 || e.id == id)
                        && (duration_type == 0 || e.duration_type == duration_type)
                })
                .cloned()
                .collect()
        });
        if command == GET_EFFECTS {
            let handles = found
                .into_iter()
                .map(|e| crate::game::effects::script_commands::keep_effect(self.game.world, e))
                .collect();
            m.push(Value::array(0x53, handles));
        } else {
            m.push(Value::Int((!found.is_empty()).into()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {

    /// `ScriptCommand::ApplyOrRemoveEffectModifyProperty` (0x0066B3C0): ApplyEffectModifyProperty and
    /// RemoveEffectModifyProperty (eEffect), on OBJECT_SELF.
    mod apply_or_remove_effect_modify_property {

        use crate::game::combat::HEALTH;
        use crate::game::effects::modify_property::ALL_ATTRIBUTES;
        use crate::game::effects::script_commands::null_effect;
        use crate::game::effects::{EFFECT, EffectData, TYPE_DAMAGE, TYPE_DECREASE_PROPERTY, TYPE_MODIFY_PROPERTY};
        use crate::math::Vec3;
        use crate::scripting::commands::names::{APPLY_EFFECT_MODIFY_PROPERTY, REMOVE_EFFECT_MODIFY_PROPERTY};
        use crate::scripting::value::Engine;
        use crate::scripting::value::Value;
        use crate::test_support::call;
        use crate::world::World;
        use crate::world::properties::definitions::Row;
        use crate::world::properties::definitions::Rows;
        use crate::world::properties::property::Kind;
        use crate::world::properties::{BASE, CURRENT, MODIFIER};
        use crate::world::state::engine_structures::EngineData;
        use crate::world::state::object::ObjectType;

        /// A creature in an area with the hero.
        fn creature(w: &mut World) -> u32 {
            let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
            let hero = w.hero();
            w.put_in_area(hero, area);
            let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            w.get_mut(c).unwrap().allegiance.group = 0;
            c
        }

        fn effect(w: &mut World, kind: i32, ints: &[i32], floats: &[f32]) -> Value {
            let e = EffectData {
                kind,
                script: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
                    ints: ints.to_vec(),
                    floats: floats.to_vec(),
                    ..crate::game::data_arrays::Lists::default()
                }),
                ..EffectData::default()
            };
            Value::Engine(Engine {
                kind: EFFECT,
                id: w.keep(EngineData::Effect(e)),
            })
        }

        fn modifier(w: &World, o: u32, p: i32) -> f32 {
            w.property(o, p, MODIFIER)
        }

        /// AddModifier (0x0066B55E): float 0 added to int 0's modifier on OBJECT_SELF.
        #[test]
        fn applyorremoveeffectmodifyproperty_0x0066b3c0_applies_the_first_pair_to_self() {
            let mut w = World::default();
            let c = creature(&mut w);
            let e = effect(&mut w, TYPE_MODIFY_PROPERTY, &[5], &[2.0]);
            call(&mut w, c, APPLY_EFFECT_MODIFY_PROPERTY, &[e]);
            assert_eq!(modifier(&w, c, 5), 2.0);
        }

        /// `CMP [ESP+0x28],0x357` at 0x0066B4BE, FCHS at 0x0066B4CC..0x0066B4E0: the remove adds each change negated, so
        /// it takes back what the apply added, all three pairs.
        #[test]
        fn applyorremoveeffectmodifyproperty_0x0066b3c0_remove_adds_the_changes_negated() {
            let mut w = World::default();
            let c = creature(&mut w);
            let e = effect(&mut w, TYPE_MODIFY_PROPERTY, &[5, 6, 9], &[2.0, 3.0, 4.0]);
            call(&mut w, c, REMOVE_EFFECT_MODIFY_PROPERTY, std::slice::from_ref(&e));
            assert_eq!(
                [modifier(&w, c, 5), modifier(&w, c, 6), modifier(&w, c, 9)],
                [-2.0, -3.0, -4.0]
            );
            call(&mut w, c, APPLY_EFFECT_MODIFY_PROPERTY, &[e]);
            assert_eq!(
                [modifier(&w, c, 5), modifier(&w, c, 6), modifier(&w, c, 9)],
                [0.0, 0.0, 0.0]
            );
        }

        /// 0x0066B3EE and 0x0066B3F7..0x0066B403: a null effect, or one of any type but 0x3F4 or 0x422, changes nothing.
        #[test]
        fn applyorremoveeffectmodifyproperty_0x0066b3c0_ignores_other_effects_and_the_null() {
            let mut w = World::default();
            let c = creature(&mut w);
            for kind in [TYPE_DAMAGE, 0, 1013] {
                let e = effect(&mut w, kind, &[5], &[2.0]);
                assert!(call(&mut w, c, APPLY_EFFECT_MODIFY_PROPERTY, &[e]).is_empty());
            }
            call(&mut w, c, APPLY_EFFECT_MODIFY_PROPERTY, &[null_effect()]);
            call(&mut w, c, REMOVE_EFFECT_MODIFY_PROPERTY, &[null_effect()]);
            assert_eq!(modifier(&w, c, 5), 0.0);
        }

        /// `CMP EAX,0x422` at 0x0066B3FE: a decrease-property effect is applied as stored, its change not negated.
        #[test]
        fn applyorremoveeffectmodifyproperty_0x0066b3c0_takes_a_decrease_property_effect() {
            let mut w = World::default();
            let c = creature(&mut w);
            let e = effect(&mut w, TYPE_DECREASE_PROPERTY, &[5], &[-3.0]);
            call(&mut w, c, APPLY_EFFECT_MODIFY_PROPERTY, &[e]);
            assert_eq!(modifier(&w, c, 5), -3.0);
        }

        /// The creature cast (slot 0x10 at 0x0066B448) and its stats (+0x7C4 at 0x0066B452): a placeable, an area or no
        /// object as OBJECT_SELF changes nothing, and the creature it would be meant for is not touched either.
        #[test]
        fn applyorremoveeffectmodifyproperty_0x0066b3c0_only_a_creature_self_is_changed() {
            let mut w = World::default();
            let c = creature(&mut w);
            let area = w.get(c).unwrap().area;
            let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
            for caller in [p, area, 9999] {
                let e = effect(&mut w, TYPE_MODIFY_PROPERTY, &[5], &[2.0]);
                call(&mut w, caller, APPLY_EFFECT_MODIFY_PROPERTY, &[e]);
            }
            assert_eq!((modifier(&w, p, 5), modifier(&w, c, 5)), (0.0, 0.0));
        }

        /// `TEST EBX,EBX` at 0x0066B563 and `TEST EBP,EBP` at 0x0066B5E8: the second pair while int 1 is not 0 (a negative
        /// one passes the test); the third only after the second, while int 2 is not 0.
        #[test]
        fn applyorremoveeffectmodifyproperty_0x0066b3c0_later_pairs_while_their_property_is_not_0() {
            let mut w = World::default();
            let c = creature(&mut w);
            let e = effect(&mut w, TYPE_MODIFY_PROPERTY, &[5, 0, 9], &[1.0, 2.0, 4.0]);
            call(&mut w, c, APPLY_EFFECT_MODIFY_PROPERTY, &[e]);
            assert_eq!((modifier(&w, c, 5), modifier(&w, c, 9)), (1.0, 0.0));
            let e = effect(&mut w, TYPE_MODIFY_PROPERTY, &[5, 6, 0], &[1.0, 2.0, 4.0]);
            call(&mut w, c, APPLY_EFFECT_MODIFY_PROPERTY, &[e]);
            assert_eq!((modifier(&w, c, 5), modifier(&w, c, 6)), (2.0, 2.0));
            let e = effect(&mut w, TYPE_MODIFY_PROPERTY, &[5, -6, 9], &[1.0, 2.0, 4.0]);
            call(&mut w, c, APPLY_EFFECT_MODIFY_PROPERTY, &[e]);
            // A negative second property is not 0: its call is made and the third pair follows.
            assert_eq!((modifier(&w, c, 5), modifier(&w, c, 9)), (3.0, 4.0));
        }

        /// 0x0066B4FA..0x0066B55B: -1000 adds the change to properties 1 to 6 alone, in any of the three slots.
        #[test]
        fn applyorremoveeffectmodifyproperty_0x0066b3c0_all_attributes_is_properties_1_to_6() {
            let mut w = World::default();
            let c = creature(&mut w);
            let e = effect(
                &mut w,
                TYPE_MODIFY_PROPERTY,
                &[ALL_ATTRIBUTES, 9, ALL_ATTRIBUTES],
                &[1.0, 4.0, 2.0],
            );
            call(&mut w, c, APPLY_EFFECT_MODIFY_PROPERTY, &[e]);
            let got: Vec<f32> = (0..=7).map(|p| modifier(&w, c, p)).collect();
            assert_eq!(got, [0.0, 3.0, 3.0, 3.0, 3.0, 3.0, 3.0, 0.0]);
            assert_eq!(modifier(&w, c, 9), 4.0);
            assert_eq!(modifier(&w, c, ALL_ATTRIBUTES), 0.0);
        }

        /// No validity test and no record of an earlier apply: the same effect twice adds twice, an invalid one too.
        #[test]
        fn applyorremoveeffectmodifyproperty_0x0066b3c0_twice_applied_is_twice_added() {
            let mut w = World::default();
            let c = creature(&mut w);
            let e = effect(&mut w, TYPE_MODIFY_PROPERTY, &[5], &[2.0]);
            call(&mut w, c, APPLY_EFFECT_MODIFY_PROPERTY, std::slice::from_ref(&e));
            call(&mut w, c, APPLY_EFFECT_MODIFY_PROPERTY, &[e]);
            assert_eq!(modifier(&w, c, 5), 4.0);
            let invalid = EffectData {
                kind: TYPE_MODIFY_PROPERTY,
                invalid: true,
                script: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
                    ints: vec![6],
                    floats: vec![1.0],
                    ..crate::game::data_arrays::Lists::default()
                }),
                ..EffectData::default()
            };
            let v = Value::Engine(Engine {
                kind: EFFECT,
                id: w.keep(EngineData::Effect(invalid)),
            });
            call(&mut w, c, APPLY_EFFECT_MODIFY_PROPERTY, &[v]);
            assert_eq!(modifier(&w, c, 6), 1.0);
        }

        /// `PUSH 0x1` at 0x0066B4F0: AddModifier's flag 1 reaches OnHealthChanged (0x006BC4B0), so a health modifier that
        /// takes a creature that is not immortal from above 0 to 0 kills it with its death effect.
        #[test]
        fn applyorremoveeffectmodifyproperty_0x0066b3c0_a_killing_health_modifier_applies_the_death_effect() {
            let row = |kind| Row {
                kind,
                min: 0.0,
                max: 999.0,
                link: 0,
                regen: 0,
                regen_combat: 0,
            };
            let mut rows = Rows::new();
            rows.insert(HEALTH, row(Kind::Depletable));
            let mut w = World::default();
            w.set_property_rows(rows);
            let c = creature(&mut w);
            {
                let props = &mut w.get_mut(c).unwrap().properties;
                props.store(HEALTH, BASE, 50.0);
                props.store(HEALTH, CURRENT, 50.0);
            }
            let e = effect(&mut w, TYPE_MODIFY_PROPERTY, &[HEALTH], &[-50.0]);
            call(&mut w, c, APPLY_EFFECT_MODIFY_PROPERTY, &[e]);
            assert!(w.creature_dead(c));
            let deaths = w
                .get(c)
                .unwrap()
                .effects
                .iter()
                .filter(|e| e.duration_type == crate::game::effects::DURATION_DEATH)
                .count();
            assert_eq!(deaths, 1);
        }

        /// No test of int 0 before its call (0x0066B55E): a first property of 0 does not stop the second pair, which is
        /// tested on int 1 alone (0x0066B563).
        #[test]
        fn applyorremoveeffectmodifyproperty_0x0066b3c0_a_first_property_of_0_does_not_stop_the_second() {
            let mut w = World::default();
            let c = creature(&mut w);
            let e = effect(&mut w, TYPE_MODIFY_PROPERTY, &[0, 5, 6], &[1.0, 2.0, 3.0]);
            call(&mut w, c, APPLY_EFFECT_MODIFY_PROPERTY, &[e]);
            assert_eq!((modifier(&w, c, 5), modifier(&w, c, 6)), (2.0, 3.0));
        }
    }

    /// `ScriptCommand::SIGNALDAMAGE` (0x00662310): SignalDamage (oDamager, oTarget).
    mod signal_damage {
        use crate::gui::FloatyRequest;
        use crate::math::Vec3;
        use crate::scripting::commands::names::SIGNAL_DAMAGE;
        use crate::scripting::value::OBJECT_INVALID;
        use crate::scripting::value::Value::Object as O;
        use crate::test_support::{call, world};
        use crate::world::state::object::ObjectType;

        /// 0x00662327 then 0x00662346: the damager, then the target; nothing pushed (0x006623CE), and the request names
        /// each as popped.
        #[test]
        fn signaldamage_0x00662310_pops_damager_then_target_and_pushes_nothing() {
            let (mut w, area) = world();
            let foe = w.add(ObjectType::Creature, "foe", "", area, Vec3::ZERO);
            let hero = w.hero();
            assert!(call(&mut w, hero, SIGNAL_DAMAGE, &[O(foe), O(hero)]).is_empty());
            assert_eq!(
                w.interface.floaties,
                [FloatyRequest::Damage {
                    damager: foe,
                    target: hero
                }]
            );
        }

        /// GetCreatureById (0x005D58C0) at 0x0066235B and 0x0066236D, `JZ` at 0x00662376 and 0x0066237A: unless both are
        /// creatures nothing is signalled, either way round.
        #[test]
        fn signaldamage_0x00662310_signals_nothing_unless_both_are_creatures() {
            let (mut w, area) = world();
            let hero = w.hero();
            let chest = w.add(ObjectType::Placeable, "chest", "", area, Vec3::ZERO);
            let module = w.module();
            for other in [chest, area, module, 9999, OBJECT_INVALID] {
                assert!(call(&mut w, hero, SIGNAL_DAMAGE, &[O(other), O(hero)]).is_empty());
                assert!(call(&mut w, hero, SIGNAL_DAMAGE, &[O(hero), O(other)]).is_empty());
            }
            assert!(w.interface.floaties.is_empty());
        }
    }

    /// `CGameEffect::Prepare` (0x0065C760), as the `Engine_Apply*` commands run it.
    mod prepare {
        use crate::game::combat::aoe::AoeData;
        use crate::game::commands::Location;
        use crate::game::effects::EffectData;
        use crate::game::effects::{DURATION_INNATE, DURATION_PERMANENT, DURATION_TEMPORARY, EFFECT};
        use crate::math::Vec3;
        use crate::scripting::commands::names::{
            ENGINE_APPLY_EFFECT_AT_LOCATION, ENGINE_APPLY_EFFECT_ON_OBJECT, ENGINE_APPLY_EFFECT_ON_PARTY,
        };
        use crate::scripting::value::Engine;
        use crate::scripting::value::OBJECT_INVALID;
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Engine as E, Float as F, Int as I, Object as O};
        use crate::test_support::{call, world};
        use crate::world::World;
        use crate::world::state::engine_structures::EngineData;
        use crate::world::state::object::ObjectType;

        /// Fixture: an effect type with no engine handler of its own.
        const KIND: i32 = 1000;

        fn handle(w: &mut World, e: EffectData) -> Value {
            let id = w.keep(EngineData::Effect(e));
            E(Engine { kind: EFFECT, id })
        }

        /// The effect `Engine_ApplyEffectAtLocation` puts on `area` from `e`, prepared with the rest.
        fn at_location(
            w: &mut World,
            area: u32,
            e: EffectData,
            duration_type: i32,
            duration: f32,
            creator: u32,
            ability: i32,
        ) -> EffectData {
            let effect = handle(w, e);
            let l = crate::game::commands::script_commands::keep_location(
                crate::scripting::delivery::functions(w).game.world,
                Location {
                    area,
                    position: Vec3::ZERO,
                    facing: 0.0,
                    orientation: None,
                },
            );
            let hero = w.hero();
            call(
                w,
                hero,
                ENGINE_APPLY_EFFECT_AT_LOCATION,
                &[I(duration_type), effect, l, F(duration), O(creator), I(ability)],
            );
            w.get(area).unwrap().effects.last().cloned().unwrap()
        }

        fn kind() -> EffectData {
            EffectData {
                kind: KIND,
                ..EffectData::default()
            }
        }

        /// An area of effect in `area` whose own creator is `creator`.
        fn aoe(w: &mut World, area: u32, creator: u32) -> u32 {
            let a = w.add(ObjectType::Placeable, "aoe", "aoe", area, Vec3::ZERO);
            w.get_mut(a).unwrap().aoe = Some(AoeData {
                creator,
                ..AoeData::default()
            });
            a
        }

        /// 0x0065C767-0x0065C77A: a duration type of 1, 2, 3, 4 or 6 is stored as given.
        #[test]
        fn prepare_0x0065c760_keeps_duration_types_one_to_four_and_six() {
            for t in [1, 2, 3, 4, 6] {
                let (mut w, area) = world();
                let e = at_location(&mut w, area, kind(), t, 1.0, area, 0);
                assert_eq!(e.duration_type, t);
            }
        }

        /// 0x0065C783: any other duration type (0 or below, 5, 7 or above) is made PERMANENT.
        #[test]
        fn prepare_0x0065c760_makes_any_other_duration_type_permanent() {
            for t in [-1, 0, DURATION_INNATE, 7, 100] {
                let (mut w, area) = world();
                let e = at_location(&mut w, area, kind(), t, 1.0, area, 0);
                assert_eq!(e.duration_type, DURATION_PERMANENT, "type {t}");
            }
        }

        /// 0x0065C78F-0x0065C7AA: a TEMPORARY effect's duration is its seconds times 1000.0 (0x00AEBC00) truncated toward
        /// zero to whole milliseconds; a negative one is kept.
        #[test]
        fn prepare_0x0065c760_stores_a_temporary_duration_in_whole_milliseconds() {
            for (given, stored) in [(1.5, 1500), (1.0009, 1000), (0.0004, 0), (-0.0025, -2)] {
                let (mut w, area) = world();
                let e = at_location(&mut w, area, kind(), DURATION_TEMPORARY, given, area, 0);
                assert_eq!(e.duration_ms, stored, "{given} seconds");
            }
        }

        /// 0x0065C78D: for a type other than TEMPORARY the duration given is not stored; the effect's own stays.
        #[test]
        fn prepare_0x0065c760_leaves_the_duration_of_any_other_type() {
            for t in [1, 3, 4, 6, 9] {
                let (mut w, area) = world();
                let e = EffectData {
                    duration_ms: 7000,
                    ..kind()
                };
                let e = at_location(&mut w, area, e, t, 2.0, area, 0);
                assert_eq!(e.duration_ms, 7000, "type {t}");
            }
        }

        /// 0x0065C7B4: the creator goes through SetCreatorFromObjectId (0x0079F410): an area of effect stands for its own
        /// creator, anything else is stored as given.
        #[test]
        fn prepare_0x0065c760_puts_an_area_of_effects_creator_in_its_place() {
            let (mut w, area) = world();
            let caster = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let a = aoe(&mut w, area, caster);
            assert_eq!(at_location(&mut w, area, kind(), 3, 0.0, a, 0).creator, caster);
            assert_eq!(at_location(&mut w, area, kind(), 3, 0.0, caster, 0).creator, caster);
            assert_eq!(at_location(&mut w, area, kind(), 3, 0.0, area, 0).creator, area);
        }

        /// 0x0065C7C0: the ability is stored as given.
        #[test]
        fn prepare_0x0065c760_stores_the_ability_as_given() {
            let (mut w, area) = world();
            assert_eq!(at_location(&mut w, area, kind(), 3, 0.0, area, 77).ability, 77);
            assert_eq!(at_location(&mut w, area, kind(), 3, 0.0, area, -5).ability, -5);
        }

        /// `Engine_ApplyEffectOnParty` (0x00672200) passes its creator to Prepare as given (0x00672312), so an area of effect
        /// is replaced by its own creator there too; the creator it leaves out is still compared as given (0x0067238C).
        #[test]
        fn prepare_0x0065c760_on_the_party_puts_an_area_of_effects_creator_in_its_place() {
            let (mut w, area) = world();
            let hero = w.hero();
            let a = aoe(&mut w, area, hero);
            let effect = handle(&mut w, kind());
            call(
                &mut w,
                hero,
                ENGINE_APPLY_EFFECT_ON_PARTY,
                &[I(3), effect, F(0.0), O(a), I(0), I(1)],
            );
            let on = &w.get(hero).unwrap().effects;
            let e = on
                .iter()
                .find(|e| e.kind == KIND)
                .expect("the hero is not the creator given, so is not left out");
            assert_eq!(e.creator, hero);
        }

        /// `Engine_ApplyEffectOnObject` (0x0065CA20) leaves the creator to Prepare, whose SetCreatorFromObjectId (0x0079F410)
        /// reads +0x4AC once: an area of effect made by another area of effect stands for that one, not for its creator in
        /// turn; an id of no object (GetObjectById null, `JZ` at 0x0079F426) is stored as given.
        #[test]
        fn prepare_0x0065c760_on_an_object_replaces_an_area_of_effect_once_and_keeps_an_unknown_id() {
            let (mut w, area) = world();
            let hero = w.hero();
            let caster = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let inner = aoe(&mut w, area, caster);
            let outer = aoe(&mut w, area, inner);
            let unknown = 0x7654_3210;
            assert!(w.get(unknown).is_none());
            for (given, stored) in [(outer, inner), (unknown, unknown), (OBJECT_INVALID, OBJECT_INVALID)] {
                let effect = handle(&mut w, kind());
                call(
                    &mut w,
                    hero,
                    ENGINE_APPLY_EFFECT_ON_OBJECT,
                    &[I(3), effect, O(caster), F(0.0), O(given), I(0)],
                );
                let e = w.get(caster).unwrap().effects.last().cloned().unwrap();
                assert_eq!((e.kind, e.creator), (KIND, stored));
            }
        }
    }

    /// `ScriptCommand::APPLYEFFECTONOBJECT` (0x0065CA20): Engine_ApplyEffectOnObject.
    mod apply_effect_on_object {
        use crate::game::effects::EffectData;
        use crate::game::effects::script_commands::null_effect;
        use crate::game::effects::{DURATION_TEMPORARY, EFFECT, TYPE_DEATH};
        use crate::math::Vec3;
        use crate::scripting::commands::names::ENGINE_APPLY_EFFECT_ON_OBJECT;
        use crate::scripting::machine::Machine;
        use crate::scripting::machine::Op;
        use crate::scripting::machine::Script;
        use crate::scripting::value::Engine;
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Engine as E, Float as F, Int as I, Object as O};
        use crate::test_support::{call, call_counted, creature, world};
        use crate::world::World;
        use crate::world::creature::immortal::is_immortal;
        use crate::world::creature::immortal::set_immortal;
        use crate::world::state::engine_structures::EngineData;
        use crate::world::state::object::ObjectType;
        use std::sync::Arc;

        /// Fixture: an effect type with no engine handler of its own.
        const KIND: i32 = 1000;

        fn handle(w: &mut World, kind: i32) -> Value {
            let id = w.keep(EngineData::Effect(EffectData {
                kind,
                ..EffectData::default()
            }));
            E(Engine { kind: EFFECT, id })
        }

        /// The command run with `args` by the hero: the run's result, its stack where it ran through.
        fn run(w: &mut World, args: &[Value]) -> Result<Vec<Value>, crate::scripting::machine::Error> {
            let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
            ops.push(Op::Action {
                command: ENGINE_APPLY_EFFECT_ON_OBJECT,
                args: args.len() as u8,
            });
            ops.push(Op::Retn);
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = w.hero();
            machine.run(&script, &mut crate::scripting::delivery::functions(w))?;
            Ok(machine.stack().to_vec())
        }

        /// The fixture effects on `o`, by kind.
        fn kinds(w: &World, o: u32) -> Vec<i32> {
            w.get(o)
                .unwrap()
                .effects
                .iter()
                .map(|e| e.kind)
                .filter(|&k| k == KIND)
                .collect()
        }

        /// 0x0065CA41-0x0065CAAA: the duration type, the effect, the target, the duration and the creator popped in that
        /// order; a pop that fails (a value of another type) fails the command (0xFFFFFD81 at 0x0065CB85), nothing applied.
        #[test]
        fn apply_effect_on_object_0x0065ca20_a_failed_pop_fails_the_command() {
            let (mut w, area) = world();
            let hero = w.hero();
            let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
            let effect = handle(&mut w, KIND);
            let good = [I(1), effect, O(c), F(0.0), O(hero), I(0)];
            assert!(run(&mut w, &good).is_ok());
            assert_eq!(kinds(&w, c), [KIND]);
            for at in 0..good.len() {
                let mut bad = good.to_vec();
                // A string where each argument stands: no pop takes one.
                bad[at] = Value::String(Arc::from("x"));
                assert!(run(&mut w, &bad).is_err(), "argument {at}");
                assert_eq!(kinds(&w, c), [KIND], "argument {at}");
            }
        }

        /// 0x0065CAB0: the ability is popped only for more than 5 arguments; a call of 5 leaves it 0 (0x0065CA39) and leaves
        /// the value under its arguments, while one of 6 stores the ability given.
        #[test]
        fn apply_effect_on_object_0x0065ca20_pops_the_ability_only_for_six_arguments() {
            let (mut w, area) = world();
            let hero = w.hero();
            let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
            let effect = handle(&mut w, KIND);
            let left = call_counted(
                &mut w,
                hero,
                ENGINE_APPLY_EFFECT_ON_OBJECT,
                &[I(1), effect, O(c), F(0.0), O(hero), I(9)],
                5,
            );
            assert_eq!(left, [I(9)]);
            assert_eq!(w.get(c).unwrap().effects.last().unwrap().ability, 0);
            let effect = handle(&mut w, KIND);
            let left = call(
                &mut w,
                hero,
                ENGINE_APPLY_EFFECT_ON_OBJECT,
                &[I(1), effect, O(c), F(0.0), O(hero), I(9)],
            );
            assert!(left.is_empty());
            assert_eq!(w.get(c).unwrap().effects.last().unwrap().ability, 9);
        }

        /// 0x0065CACF: a null effect returns 0 with nothing applied, after every argument is popped.
        #[test]
        fn apply_effect_on_object_0x0065ca20_a_null_effect_applies_nothing_after_the_pops() {
            let (mut w, area) = world();
            let hero = w.hero();
            let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
            let before = w.get(c).unwrap().effects.len();
            let left = call_counted(
                &mut w,
                hero,
                ENGINE_APPLY_EFFECT_ON_OBJECT,
                &[I(1), null_effect(), O(c), F(0.0), O(hero), I(0), I(9)],
                6,
            );
            assert_eq!(left, [I(9)]);
            assert_eq!(w.get(c).unwrap().effects.len(), before);
        }

        /// 0x0065CAF4-0x0065CB07: a creature (6), a placeable (10) and an area of effect (12) take the effect; an item (7),
        /// an area (which GetObjectById 0x005D5BE0 never answers) and an id of no object have it freed (0x0065CB6B).
        #[test]
        fn apply_effect_on_object_0x0065ca20_only_a_creature_placeable_or_area_of_effect_takes_it() {
            let (mut w, area) = world();
            let hero = w.hero();
            let at = Vec3::new(1.0, 0.0, 0.0);
            let c = creature(&mut w, area, 0, at);
            let p = w.add(ObjectType::Placeable, "p", "p", area, at);
            let a = w.add(ObjectType::AreaOfEffect, "a", "a", area, at);
            let item = w.add(ObjectType::Item, "i", "i", area, at);
            let apply = |w: &mut World, target: u32| {
                let effect = handle(w, KIND);
                call(
                    w,
                    hero,
                    ENGINE_APPLY_EFFECT_ON_OBJECT,
                    &[I(1), effect, O(target), F(0.0), O(hero), I(0)],
                )
            };
            for taker in [c, p, a] {
                assert!(apply(&mut w, taker).is_empty());
                assert_eq!(kinds(&w, taker), [KIND], "{taker}");
            }
            for refused in [item, area] {
                assert!(apply(&mut w, refused).is_empty());
                assert!(!kinds(&w, refused).contains(&KIND), "{refused}");
            }
            let unknown = 0x7654_3210;
            assert!(w.get(unknown).is_none());
            assert!(apply(&mut w, unknown).is_empty());
        }

        /// 0x0065CB27 then 0x0065CB5C: a taken effect is prepared with the duration type, duration, creator and ability
        /// popped (Prepare 0x0065C760), and is then on the target.
        #[test]
        fn apply_effect_on_object_0x0065ca20_prepares_the_effect_it_adds() {
            let (mut w, area) = world();
            let hero = w.hero();
            let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
            let effect = handle(&mut w, KIND);
            call(
                &mut w,
                hero,
                ENGINE_APPLY_EFFECT_ON_OBJECT,
                &[I(DURATION_TEMPORARY), effect, O(c), F(2.0), O(hero), I(42)],
            );
            let e = w.get(c).unwrap().effects.last().cloned().unwrap();
            assert_eq!(
                (e.kind, e.duration_type, e.duration_ms, e.creator, e.ability),
                (KIND, DURATION_TEMPORARY, 2000, hero, 42)
            );
        }

        /// 0x0065CB34-0x0065CB52: a death effect on a taken target whose slot 0x168 answers non-zero has slot 0x16C(0)
        /// called, a creature's (Health's minimum back to 0) and a placeable's alike, so it is mortal when the death lands.
        #[test]
        fn apply_effect_on_object_0x0065ca20_a_death_effect_clears_an_immortal_target() {
            let (mut w, area) = world();
            let hero = w.hero();
            let at = Vec3::new(1.0, 0.0, 0.0);
            let c = creature(&mut w, area, 0, at);
            let p = w.add(ObjectType::Placeable, "p", "p", area, at);
            set_immortal(&mut w, c, 1);
            w.get_mut(p).unwrap().protection.immortal = 5;
            for target in [c, p] {
                let effect = handle(&mut w, TYPE_DEATH);
                call(
                    &mut w,
                    hero,
                    ENGINE_APPLY_EFFECT_ON_OBJECT,
                    &[I(1), effect, O(target), F(0.0), O(hero), I(0)],
                );
                assert_eq!(is_immortal(&w, target), 0, "{target}");
            }
            assert_eq!(
                w.get(c)
                    .unwrap()
                    .properties
                    .minimum_current(crate::game::combat::HEALTH),
                0.0
            );
        }

        /// 0x0065CB34 `JNZ` and 0x0065CB44 `JZ`: another effect on an immortal target leaves it immortal, and a death effect
        /// on a mortal one calls no slot 0x16C (nothing is written).
        #[test]
        fn apply_effect_on_object_0x0065ca20_leaves_the_immortal_flag_otherwise() {
            let (mut w, area) = world();
            let hero = w.hero();
            let at = Vec3::new(1.0, 0.0, 0.0);
            let immortal = w.add(ObjectType::Placeable, "p", "p", area, at);
            let mortal = w.add(ObjectType::Placeable, "q", "q", area, at);
            w.get_mut(immortal).unwrap().protection.immortal = 5;
            for (target, kind) in [(immortal, KIND), (mortal, TYPE_DEATH)] {
                let effect = handle(&mut w, kind);
                call(
                    &mut w,
                    hero,
                    ENGINE_APPLY_EFFECT_ON_OBJECT,
                    &[I(1), effect, O(target), F(0.0), O(hero), I(0)],
                );
            }
            assert_eq!(Some(w.get(immortal).unwrap().protection.immortal), Some(5));
            assert_eq!(w.get(mortal).unwrap().protection.immortal, 0);
        }

        /// 0x0065CB62, 0x0065CB7C, 0x0065CAD6: the command pushes nothing on any path that does not fail, a taken effect,
        /// a refused target and a null effect alike.
        #[test]
        fn apply_effect_on_object_0x0065ca20_pushes_nothing() {
            let (mut w, area) = world();
            let hero = w.hero();
            let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
            let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
            for (effect, target) in [(Some(c), c), (Some(item), item), (None, c)] {
                let effect = match effect {
                    Some(_) => handle(&mut w, KIND),
                    None => null_effect(),
                };
                let left = call(
                    &mut w,
                    hero,
                    ENGINE_APPLY_EFFECT_ON_OBJECT,
                    &[I(1), effect, O(target), F(0.0), O(hero), I(0)],
                );
                assert!(left.is_empty(), "{target}");
            }
        }
    }

    /// `ScriptCommand::APPLYEFFECTATLOCATION` (0x0065C830): Engine_ApplyEffectAtLocation.
    mod apply_effect_at_location {
        use crate::game::commands::Location;
        use crate::game::effects::EffectData;
        use crate::game::effects::script_commands::null_effect;
        use crate::game::effects::{DURATION_TEMPORARY, EFFECT};
        use crate::math::Vec3;
        use crate::scripting::commands::names::ENGINE_APPLY_EFFECT_AT_LOCATION;
        use crate::scripting::value::Engine;
        use crate::scripting::value::OBJECT_INVALID;
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Engine as E, Float as F, Int as I, Object as O};
        use crate::test_support::{call, world};
        use crate::world::World;
        use crate::world::state::engine_structures::EngineData;
        use crate::world::state::object::ObjectType;

        /// Fixture: an effect type with no engine handler of its own.
        const KIND: i32 = 1000;

        fn effect(w: &mut World) -> Value {
            let id = w.keep(EngineData::Effect(EffectData {
                kind: KIND,
                ..EffectData::default()
            }));
            E(Engine { kind: EFFECT, id })
        }

        fn location(w: &mut World, area: u32, position: Vec3, orientation: Vec3) -> Value {
            crate::game::commands::script_commands::keep_location(
                crate::scripting::delivery::functions(w).game.world,
                Location {
                    area,
                    position,
                    facing: 0.0,
                    orientation: Some(orientation),
                },
            )
        }

        /// Calls the command with `effect` at a location in `area`, TEMPORARY for 1.5 seconds, ability 7; the stack after.
        fn apply(w: &mut World, effect: Value, area: u32, creator: u32) -> Vec<Value> {
            let l = location(w, area, Vec3::new(1.0, 2.0, 3.0), Vec3::new(0.0, 1.0, 0.0));
            let hero = w.hero();
            call(
                w,
                hero,
                ENGINE_APPLY_EFFECT_AT_LOCATION,
                &[I(DURATION_TEMPORARY), effect, l, F(1.5), O(creator), I(7)],
            )
        }

        /// Every effect of type KIND held by any object or area of the world.
        fn held(w: &World) -> Vec<(u32, EffectData)> {
            w.ids()
                .into_iter()
                .flat_map(|id| {
                    w.get(id)
                        .unwrap()
                        .effects
                        .iter()
                        .filter(|e| e.kind == KIND)
                        .map(move |e| (id, e.clone()))
                        .collect::<Vec<_>>()
                })
                .collect()
        }

        /// 0x0065C858-0x0065C8DA: duration type, effect, location, duration, creator, ability popped in that order;
        /// nothing pushed.
        #[test]
        fn applyeffectatlocation_0x0065c830_pops_its_six_arguments_in_order_and_pushes_nothing() {
            let (mut w, area) = world();
            let e = effect(&mut w);
            assert!(apply(&mut w, e, area, area).is_empty());
            let on = held(&w);
            assert_eq!(on.len(), 1);
            let (holder, e) = &on[0];
            assert_eq!(*holder, area);
            assert_eq!(
                (e.duration_type, e.duration_ms, e.creator, e.ability),
                (DURATION_TEMPORARY, 1500, area, 7)
            );
        }

        /// TEST ECX,ECX / JZ at 0x0065C8EB: a null effect, nothing applied anywhere.
        #[test]
        fn applyeffectatlocation_0x0065c830_does_nothing_for_a_null_effect() {
            let (mut w, area) = world();
            assert!(apply(&mut w, null_effect(), area, area).is_empty());
            assert!(w.get(area).unwrap().effects.is_empty());
            assert!(held(&w).is_empty());
        }

        /// GetAreaById (0x005D5960) null, `JZ` at 0x0065C912: a location whose area id is a placeable's or no object's
        /// drops the effect.
        #[test]
        fn applyeffectatlocation_0x0065c830_drops_the_effect_where_the_location_names_no_area() {
            let (mut w, area) = world();
            let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
            for not_area in [chest, 9999, OBJECT_INVALID] {
                let e = effect(&mut w);
                apply(&mut w, e, not_area, OBJECT_INVALID);
            }
            assert!(held(&w).is_empty());
        }

        /// `CMP EAX,-1` at 0x0065C91C: OBJECT_INVALID as creator makes the area's own id (0x0065C924) the creator.
        #[test]
        fn applyeffectatlocation_0x0065c830_makes_the_area_the_creator_of_none() {
            let (mut w, area) = world();
            let e = effect(&mut w);
            apply(&mut w, e, area, OBJECT_INVALID);
            let on = held(&w);
            assert_eq!(on.len(), 1);
            assert_eq!((on[0].0, on[0].1.creator), (area, area));
        }

        /// IsObjectInArea (0x0065C7D0): the area itself is accepted as creator.
        #[test]
        fn applyeffectatlocation_0x0065c830_accepts_the_area_itself_as_creator() {
            let (mut w, area) = world();
            let e = effect(&mut w);
            apply(&mut w, e, area, area);
            let on = held(&w);
            assert_eq!(on.len(), 1);
            assert_eq!((on[0].0, on[0].1.creator), (area, area));
        }

        /// IsObjectInArea (0x0065C7D0): an object whose area is the location's is accepted as creator.
        #[test]
        fn applyeffectatlocation_0x0065c830_accepts_an_object_in_the_area_as_creator() {
            let (mut w, area) = world();
            let caster = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let e = effect(&mut w);
            apply(&mut w, e, area, caster);
            let on = held(&w);
            assert_eq!(on.len(), 1);
            assert_eq!((on[0].0, on[0].1.creator), (area, caster));
        }

        /// `JZ` at 0x0065C93A: a creator in another area, another area, the module or no object drops the effect.
        #[test]
        fn applyeffectatlocation_0x0065c830_drops_the_effect_for_a_creator_not_in_the_area() {
            let (mut w, area) = world();
            let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
            let stranger = w.add(ObjectType::Creature, "s", "s", elsewhere, Vec3::ZERO);
            let module = w.module();
            for creator in [stranger, elsewhere, module, 9999] {
                let e = effect(&mut w);
                apply(&mut w, e, area, creator);
            }
            assert!(held(&w).is_empty());
        }

        /// Prepare (0x0065C760, called at 0x0065C95E) gets the duration type, duration, creator and ability popped.
        #[test]
        fn applyeffectatlocation_0x0065c830_prepares_the_effect_with_the_arguments() {
            let (mut w, area) = world();
            let caster = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let e = effect(&mut w);
            let l = location(&mut w, area, Vec3::ZERO, Vec3::ZERO);
            let hero = w.hero();
            call(
                &mut w,
                hero,
                ENGINE_APPLY_EFFECT_AT_LOCATION,
                &[I(DURATION_TEMPORARY), e, l, F(2.25), O(caster), I(-3)],
            );
            let e = w.get(area).unwrap().effects.last().cloned().unwrap();
            assert_eq!(
                (e.duration_type, e.duration_ms, e.creator, e.ability),
                (DURATION_TEMPORARY, 2250, caster, -3)
            );
        }

        /// SetVector(0) at 0x0065C986 and SetVector(1) at 0x0065C9AF: the location's position and orientation.
        #[test]
        fn applyeffectatlocation_0x0065c830_sets_vectors_to_the_position_and_orientation() {
            let (mut w, area) = world();
            let e = effect(&mut w);
            let l = location(&mut w, area, Vec3::new(4.0, 5.0, 6.0), Vec3::new(0.6, -0.8, 0.0));
            let hero = w.hero();
            call(
                &mut w,
                hero,
                ENGINE_APPLY_EFFECT_AT_LOCATION,
                &[I(DURATION_TEMPORARY), e, l, F(1.0), O(area), I(0)],
            );
            let e = w.get(area).unwrap().effects.last().cloned().unwrap();
            assert_eq!(
                e.script.vectors(),
                vec![Vec3::new(4.0, 5.0, 6.0), Vec3::new(0.6, -0.8, 0.0)]
            );
        }

        /// AddEffect on the area's holder (area+0xCC, 0x0065C9BF): listed on the area, not on the creator.
        #[test]
        fn applyeffectatlocation_0x0065c830_lists_the_effect_on_the_area_not_the_creator() {
            let (mut w, area) = world();
            let caster = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let e = effect(&mut w);
            apply(&mut w, e, area, caster);
            assert!(w.get(caster).unwrap().effects.iter().all(|e| e.kind != KIND));
            assert_eq!(
                w.get(area).unwrap().effects.iter().filter(|e| e.kind == KIND).count(),
                1
            );
        }
    }

    mod remove_effects_by_parameters {
        use crate::math::Vec3;
        /// The command's creator argument of -1 (`CMP EAX,-1` at 0x00673A5C) is the only one that adds no `CreatorIs`.
        const NO_CREATOR: u32 = u32::MAX;
        use crate::game::effects::{
            DURATION_DEATH, DURATION_EQUIPPED, DURATION_INNATE, DURATION_PERMANENT, DURATION_TEMPORARY,
        };
        use crate::scripting::commands::names::REMOVE_EFFECTS_BY_PARAMETERS;
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, creature, world};
        use crate::{game::effects::EffectData, scripting::value::OBJECT_INVALID};

        fn effect(id: i32, creator: u32) -> EffectData {
            EffectData {
                id,
                kind: 1013,
                duration_type: 3,
                creator,
                ..EffectData::default()
            }
        }

        /// The object's valid effects, what a script sees: an ended one stays listed, invalid, until the holder's update.
        fn ids(w: &crate::world::World, o: u32) -> Vec<i32> {
            w.get(o)
                .unwrap()
                .effects
                .iter()
                .filter(|e| !e.invalid)
                .map(|e| e.id)
                .collect()
        }

        /// 0x00673A5C: a creator of -1 matches any effect, and OBJECT_INVALID is -1 (0x00A301B0 case 4: CONST 1 pushes -1), which the
        /// game's scripts pass 38 times to mean any creator; another creator is a `CreatorIs`.
        #[test]
        fn remove_effects_by_parameters_0x00673940_skips_the_creator_filter_only_for_minus_one() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            /// Fixture: the id of the effect the creature made.
            const BY_C: i32 = 1;
            /// Fixture: the id of the effect with no creator.
            const BY_NONE: i32 = 2;
            w.get_mut(c).unwrap().effects = vec![effect(BY_C, c), effect(BY_NONE, OBJECT_INVALID)].into();
            call(&mut w, c, REMOVE_EFFECTS_BY_PARAMETERS, &[O(c), I(0), I(0), O(c)]);
            assert_eq!(
                ids(&w, c),
                [BY_NONE],
                "only the effect whose creator is the one given goes"
            );
            w.get_mut(c).unwrap().effects = vec![effect(BY_C, c), effect(BY_NONE, OBJECT_INVALID)].into();
            call(
                &mut w,
                c,
                REMOVE_EFFECTS_BY_PARAMETERS,
                &[O(c), I(0), I(0), O(NO_CREATOR)],
            );
            assert!(ids(&w, c).is_empty());
        }

        fn with(id: i32, kind: i32, ability: i32, creator: u32, duration_type: i32) -> EffectData {
            EffectData {
                id,
                kind,
                ability,
                creator,
                duration_type,
                ..EffectData::default()
            }
        }

        /// `TypeIs` pushed at 0x00673A2A only for a type not 0: a type removes its own effects alone, 0 any type.
        #[test]
        fn removeeffectsbyparameters_0x00673940_type_0_is_any_else_that_type() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let both = || vec![with(1, 1013, 0, OBJECT_INVALID, 3), with(2, 1014, 0, OBJECT_INVALID, 3)];
            w.get_mut(c).unwrap().effects = both().into();
            call(
                &mut w,
                c,
                REMOVE_EFFECTS_BY_PARAMETERS,
                &[O(c), I(1014), I(0), O(NO_CREATOR)],
            );
            assert_eq!(ids(&w, c), [1]);
            w.get_mut(c).unwrap().effects = both().into();
            call(
                &mut w,
                c,
                REMOVE_EFFECTS_BY_PARAMETERS,
                &[O(c), I(0), I(0), O(NO_CREATOR)],
            );
            assert!(ids(&w, c).is_empty());
        }

        /// `JLE` at 0x00673A35: an ability above 0 is an `AbilityIs`; 0 and a negative one match any ability.
        #[test]
        fn removeeffectsbyparameters_0x00673940_ability_above_0_filters_else_any() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let both = || {
                vec![
                    with(1, 1013, 5, OBJECT_INVALID, 3),
                    with(2, 1013, -2, OBJECT_INVALID, 3),
                ]
            };
            w.get_mut(c).unwrap().effects = both().into();
            call(
                &mut w,
                c,
                REMOVE_EFFECTS_BY_PARAMETERS,
                &[O(c), I(0), I(5), O(NO_CREATOR)],
            );
            assert_eq!(ids(&w, c), [2]);
            for any in [0, -2] {
                w.get_mut(c).unwrap().effects = both().into();
                call(
                    &mut w,
                    c,
                    REMOVE_EFFECTS_BY_PARAMETERS,
                    &[O(c), I(0), I(any), O(NO_CREATOR)],
                );
                assert!(ids(&w, c).is_empty(), "ability {any} matches any");
            }
        }

        /// `CreatorIs` pushed at 0x00673A77 for any creator but -1: only that creator's effects go.
        #[test]
        fn removeeffectsbyparameters_0x00673940_a_creator_filters_by_creator() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let d = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().effects = vec![with(1, 1013, 0, c, 3), with(2, 1013, 0, d, 3)].into();
            call(&mut w, c, REMOVE_EFFECTS_BY_PARAMETERS, &[O(c), I(0), I(0), O(d)]);
            assert_eq!(ids(&w, c), [1]);
        }

        /// The matchers together (0x00670A80 pushes each into one vector): an effect goes only when every given one matches.
        #[test]
        fn removeeffectsbyparameters_0x00673940_all_filters_must_match() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let d = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().effects = vec![
                with(1, 1013, 5, d, 3),
                with(2, 1014, 5, d, 3),
                with(3, 1013, 6, d, 3),
                with(4, 1013, 5, c, 3),
            ]
            .into();
            call(&mut w, c, REMOVE_EFFECTS_BY_PARAMETERS, &[O(c), I(1013), I(5), O(d)]);
            assert_eq!(ids(&w, c), [2, 3, 4]);
        }

        /// includeProtected 0 (`PUSH EBX` at 0x00673A7C into 0x007A0C90): an equipped, innate or death effect stays, though
        /// it matches; a temporary or permanent one goes.
        #[test]
        fn removeeffectsbyparameters_0x00673940_protected_durations_stay() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().effects = vec![
                with(1, 1013, 0, c, DURATION_TEMPORARY),
                with(2, 1013, 0, c, DURATION_PERMANENT),
                with(3, 1013, 0, c, DURATION_EQUIPPED),
                with(4, 1013, 0, c, DURATION_INNATE),
                with(5, 1013, 0, c, DURATION_DEATH),
            ]
            .into();
            call(
                &mut w,
                c,
                REMOVE_EFFECTS_BY_PARAMETERS,
                &[O(c), I(1013), I(0), O(NO_CREATOR)],
            );
            assert_eq!(ids(&w, c), [3, 4, 5]);
        }

        /// EndEffect (0x007A0A90, under RemoveMatchingEffects) passes over an effect already invalid: it is not ended again
        /// and stays listed until its holder's age.
        #[test]
        fn removeeffectsbyparameters_0x00673940_an_invalid_effect_is_passed_over() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let ended = EffectData {
                invalid: true,
                ..with(1, 1013, 0, c, 3)
            };
            w.get_mut(c).unwrap().effects = vec![ended, with(2, 1013, 0, c, 3)].into();
            call(
                &mut w,
                c,
                REMOVE_EFFECTS_BY_PARAMETERS,
                &[O(c), I(1013), I(0), O(NO_CREATOR)],
            );
            assert!(ids(&w, c).is_empty());
        }

        /// The target's own holder alone (slot 0x3C at 0x006739EF): another object's matching effects stay.
        #[test]
        fn removeeffectsbyparameters_0x00673940_only_the_targets_effects_go() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let d = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().effects = vec![with(1, 1013, 0, c, 3)].into();
            w.get_mut(d).unwrap().effects = vec![with(2, 1013, 0, c, 3)].into();
            call(&mut w, c, REMOVE_EFFECTS_BY_PARAMETERS, &[O(c), I(1013), I(0), O(c)]);
            assert_eq!((ids(&w, c), ids(&w, d)), (vec![], vec![2]));
        }

        /// `JZ` at 0x006739E2: no such target, nothing removed anywhere and the command still succeeds.
        #[test]
        fn removeeffectsbyparameters_0x00673940_no_target_removes_nothing() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().effects = vec![with(1, 1013, 0, c, 3)].into();
            for target in [9999, OBJECT_INVALID] {
                assert!(
                    call(
                        &mut w,
                        c,
                        REMOVE_EFFECTS_BY_PARAMETERS,
                        &[O(target), I(0), I(0), O(NO_CREATOR)]
                    )
                    .is_empty()
                );
            }
            assert_eq!(ids(&w, c), [1]);
        }
    }

    mod remove_all_effects {
        use crate::game::effects::{
            DURATION_DEATH, DURATION_EQUIPPED, DURATION_INNATE, DURATION_PERMANENT, DURATION_TEMPORARY,
        };
        use crate::math::Vec3;
        use crate::scripting::commands::names::REMOVE_ALL_EFFECTS;
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, creature, world};
        use crate::{game::effects::EffectData, scripting::value::OBJECT_INVALID};

        /// Fixture: an ability inside the injury range (500001..=500099, `AbilityIsInjury` 0x00651850).
        const INJURY: i32 = 500_050;

        fn with(id: i32, ability: i32, duration_type: i32) -> EffectData {
            EffectData {
                id,
                kind: 1013,
                ability,
                duration_type,
                ..EffectData::default()
            }
        }

        /// The object's valid effects, what a script sees: an ended one stays listed, invalid, until the holder's update.
        fn ids(w: &crate::world::World, o: u32) -> Vec<i32> {
            w.get(o)
                .unwrap()
                .effects
                .iter()
                .filter(|e| !e.invalid)
                .map(|e| e.id)
                .collect()
        }

        /// The object popped first (0x00673ADF), bIgnoreInjuries second (0x00673B13), bDeath third (0x00673B2F); nothing
        /// pushed. With no tables bDeath removes all, so only the second argument spares the injury.
        #[test]
        fn remove_all_effects_0x00673ab0_pops_object_then_ignore_injuries_then_death() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().effects =
                vec![with(1, INJURY, DURATION_PERMANENT), with(2, 7, DURATION_PERMANENT)].into();
            assert!(call(&mut w, c, REMOVE_ALL_EFFECTS, &[O(c), I(1), I(0)]).is_empty());
            assert_eq!(ids(&w, c), [1], "the second argument is bIgnoreInjuries");
            w.get_mut(c).unwrap().effects =
                vec![with(1, INJURY, DURATION_PERMANENT), with(2, 7, DURATION_PERMANENT)].into();
            assert!(call(&mut w, c, REMOVE_ALL_EFFECTS, &[O(c), I(0), I(1)]).is_empty());
            assert!(ids(&w, c).is_empty(), "the third argument is bDeath");
        }

        /// No flags: the empty matcher vector, and RemoveMatchingEffects' flag 0 (PUSH 0 at 0x00673BB1) alone: every
        /// temporary and permanent effect goes, whatever its ability.
        #[test]
        fn remove_all_effects_0x00673ab0_without_flags_removes_every_unprotected_effect() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().effects = vec![
                with(1, 0, DURATION_TEMPORARY),
                with(2, INJURY, DURATION_PERMANENT),
                with(3, -1, DURATION_PERMANENT),
            ]
            .into();
            call(&mut w, c, REMOVE_ALL_EFFECTS, &[O(c), I(0), I(0)]);
            assert!(ids(&w, c).is_empty());
        }

        /// RemoveMatchingEffects with flag 0 (0x007A0CA2-0x007A0D0C): equipped, innate and death effects stay under any flags.
        #[test]
        fn remove_all_effects_0x00673ab0_protected_durations_stay_under_any_flags() {
            for (ignore_injuries, death) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let (mut w, area) = world();
                let c = creature(&mut w, area, 0, Vec3::ZERO);
                w.get_mut(c).unwrap().effects = vec![
                    with(1, 7, DURATION_TEMPORARY),
                    with(2, 7, DURATION_EQUIPPED),
                    with(3, 7, DURATION_INNATE),
                    with(4, 7, DURATION_DEATH),
                    with(5, 7, DURATION_PERMANENT),
                ]
                .into();
                call(&mut w, c, REMOVE_ALL_EFFECTS, &[O(c), I(ignore_injuries), I(death)]);
                assert_eq!(ids(&w, c), [2, 3, 4], "flags ({ignore_injuries}, {death})");
            }
        }

        /// `AbilityIsInjury` pushed with expected byte 1 (0x00673BA7): with bIgnoreInjuries an injury stays, the rest go;
        /// any non-zero value is the flag (`CMP [ESP+0xC],0` at 0x00673B87).
        #[test]
        fn remove_all_effects_0x00673ab0_ignore_injuries_spares_injuries_only() {
            for flag in [1, -1, 2] {
                let (mut w, area) = world();
                let c = creature(&mut w, area, 0, Vec3::ZERO);
                w.get_mut(c).unwrap().effects = vec![
                    with(1, INJURY, DURATION_PERMANENT),
                    with(2, 7, DURATION_PERMANENT),
                    with(3, 500_001, DURATION_TEMPORARY),
                ]
                .into();
                call(&mut w, c, REMOVE_ALL_EFFECTS, &[O(c), I(flag), I(0)]);
                assert_eq!(ids(&w, c), [1, 3], "flag {flag}");
            }
        }

        /// JLE 0x7A120 at 0x0065185C and JGE 0x7A184 at 0x00651863: 500000 and 500100 are no injuries and go; 500001 and
        /// 500099 stay.
        #[test]
        fn remove_all_effects_0x00673ab0_injury_range_is_exclusive_at_both_ends() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().effects = vec![
                with(1, 500_000, DURATION_PERMANENT),
                with(2, 500_001, DURATION_PERMANENT),
                with(3, 500_099, DURATION_PERMANENT),
                with(4, 500_100, DURATION_PERMANENT),
            ]
            .into();
            call(&mut w, c, REMOVE_ALL_EFFECTS, &[O(c), I(1), I(0)]);
            assert_eq!(ids(&w, c), [2, 3]);
        }

        /// `JZ` at 0x00673B4A: an id that is no object removes nothing anywhere, and the command succeeds with nothing pushed.
        #[test]
        fn remove_all_effects_0x00673ab0_no_target_removes_nothing() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().effects = vec![with(1, 7, DURATION_PERMANENT)].into();
            for target in [9999, OBJECT_INVALID] {
                assert!(call(&mut w, c, REMOVE_ALL_EFFECTS, &[O(target), I(0), I(0)]).is_empty());
            }
            assert_eq!(ids(&w, c), [1]);
        }

        /// The target's own holder alone (slot 0x3C at 0x00673B53): the caller's and another object's effects stay.
        #[test]
        fn remove_all_effects_0x00673ab0_only_the_targets_effects_go() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let d = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().effects = vec![with(1, 7, DURATION_PERMANENT)].into();
            w.get_mut(d).unwrap().effects = vec![with(2, 7, DURATION_PERMANENT)].into();
            call(&mut w, c, REMOVE_ALL_EFFECTS, &[O(d), I(0), I(0)]);
            assert_eq!((ids(&w, c), ids(&w, d)), (vec![1], vec![]));
        }

        /// EndEffect (0x007A0A90, under RemoveMatchingEffects 0x007A0C90): a valid effect is ended and leaves the list; one
        /// already invalid is passed over and stays listed.
        #[test]
        fn remove_all_effects_0x00673ab0_ends_valid_effects_and_passes_over_invalid_ones() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let ended = EffectData {
                invalid: true,
                ..with(1, 7, DURATION_PERMANENT)
            };
            w.get_mut(c).unwrap().effects = vec![ended, with(2, 7, DURATION_PERMANENT)].into();
            call(&mut w, c, REMOVE_ALL_EFFECTS, &[O(c), I(0), I(0)]);
            assert!(ids(&w, c).is_empty());
        }
    }

    mod get_effects_or_has_effects {
        use crate::math::Vec3;
        use crate::scripting::commands::names::{GET_EFFECTS, GET_HAS_EFFECTS};
        use crate::scripting::value::Engine;
        use crate::scripting::value::Value::{self, Int as I, Object as O};
        use crate::test_support::{call, creature, world};
        use crate::world::state::engine_structures::EngineData;
        use crate::{game::effects::EffectData, scripting::value::OBJECT_INVALID, world::World};

        /// `ScriptArray::ScriptArray` (0x00A2E689): the array's type word is the element type 3 (an effect) plus 0x50.
        const EFFECT_ARRAY: u8 = 0x53;

        fn with(id: i32, kind: i32, ability: i32, creator: u32, duration_type: i32) -> EffectData {
            EffectData {
                id,
                kind,
                ability,
                creator,
                duration_type,
                ..EffectData::default()
            }
        }

        /// GetEffects(object, type, ability, creator, duration type, id): the ids of the effects it gives back, in order.
        fn get(
            w: &mut World,
            object: u32,
            kind: i32,
            ability: i32,
            creator: u32,
            duration_type: i32,
            id: i32,
        ) -> Vec<i32> {
            let caller = w.module();
            let stack = call(
                w,
                caller,
                GET_EFFECTS,
                &[O(object), I(kind), I(ability), O(creator), I(duration_type), I(id)],
            );
            match &stack[..] {
                [Value::Array(t, held)] => {
                    assert_eq!(*t, EFFECT_ARRAY);
                    held.to_vec()
                        .iter()
                        .map(|v| match v {
                            Value::Engine(Engine { id, .. }) => match w.engine(*id) {
                                Some(EngineData::Effect(e)) => e.id,
                                other => panic!("{other:?}"),
                            },
                            other => panic!("{other:?}"),
                        })
                        .collect()
                }
                other => panic!("{other:?}"),
            }
        }

        /// GetHasEffects(object, type, ability): the int pushed.
        fn has(w: &mut World, object: u32, kind: i32, ability: i32) -> Vec<Value> {
            let caller = w.module();
            call(w, caller, GET_HAS_EFFECTS, &[O(object), I(kind), I(ability)])
        }

        fn holder(effects: Vec<EffectData>) -> (World, u32) {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().effects = effects.into();
            (w, c)
        }

        /// Pops 0x00673DA1 to 0x00673E57: object, type, ability, creator, duration type, id; each argument lands on its own
        /// field (pushed into 0x00A64D10 and on to 0x00A64950 as type, creator, ability, id, duration type).
        #[test]
        fn get_effects_0x00673d70_pops_its_six_arguments_in_order() {
            let d = 77;
            let (mut w, c) = holder(vec![
                with(1, 1013, 5, d, 3),
                with(2, 1014, 5, d, 3),
                with(3, 1013, 6, d, 3),
                with(4, 1013, 5, 78, 3),
                with(5, 1013, 5, d, 2),
                with(6, 1013, 5, d, 3),
            ]);
            assert_eq!(get(&mut w, c, 1013, 5, d, 3, 6), [6]);
            assert_eq!(get(&mut w, c, 1013, 5, d, 3, -1), [1, 6]);
        }

        /// GetHasEffects pops object, type, ability and pushes one int.
        #[test]
        fn get_has_effects_0x00673d70_pops_object_type_ability_and_pushes_an_int() {
            let (mut w, c) = holder(vec![with(1, 1013, 5, OBJECT_INVALID, 3)]);
            assert_eq!(has(&mut w, c, 1013, 5), [I(1)]);
            assert_eq!(has(&mut w, c, 1013, 6), [I(0)]);
            assert_eq!(has(&mut w, c, 1014, 5), [I(0)]);
        }

        /// 0x00673DEC-0x00673DF5: an ability of -1 is taken as 0, which matches any (0x00A649EA); -2 is matched exactly.
        #[test]
        fn get_effects_0x00673d70_ability_minus_one_and_zero_are_any_else_exact() {
            let (mut w, c) = holder(vec![
                with(1, 1013, 5, OBJECT_INVALID, 3),
                with(2, 1013, -2, OBJECT_INVALID, 3),
                with(3, 1013, -1, OBJECT_INVALID, 3),
            ]);
            assert_eq!(get(&mut w, c, 0, -1, OBJECT_INVALID, 0, -1), [1, 2, 3]);
            assert_eq!(get(&mut w, c, 0, 0, OBJECT_INVALID, 0, -1), [1, 2, 3]);
            assert_eq!(get(&mut w, c, 0, -2, OBJECT_INVALID, 0, -1), [2]);
            assert_eq!(has(&mut w, c, 0, -1), [I(1)]);
            let (mut w, c) = holder(vec![with(1, 1013, 5, OBJECT_INVALID, 3)]);
            assert_eq!(has(&mut w, c, 0, -2), [I(0)]);
        }

        /// TEST EBP at 0x00A649B9: type 0 matches any type, another only its own.
        #[test]
        fn get_effects_0x00673d70_type_zero_is_any_else_exact() {
            let (mut w, c) = holder(vec![
                with(1, 1013, 0, OBJECT_INVALID, 3),
                with(2, 1014, 0, OBJECT_INVALID, 3),
            ]);
            assert_eq!(get(&mut w, c, 0, 0, OBJECT_INVALID, 0, -1), [1, 2]);
            assert_eq!(get(&mut w, c, 1014, 0, OBJECT_INVALID, 0, -1), [2]);
        }

        /// 0x00A649D1: a creator of -1 (OBJECT_INVALID) matches any creator, another only its own.
        #[test]
        fn get_effects_0x00673d70_creator_invalid_is_any_else_exact() {
            let (mut w, c) = holder(vec![with(1, 1013, 0, 7, 3), with(2, 1013, 0, 8, 3)]);
            assert_eq!(get(&mut w, c, 0, 0, OBJECT_INVALID, 0, -1), [1, 2]);
            assert_eq!(get(&mut w, c, 0, 0, 8, 0, -1), [2]);
        }

        /// 0x00A64A02: an id of -1 matches any id, another only its own.
        #[test]
        fn get_effects_0x00673d70_id_minus_one_is_any_else_exact() {
            let (mut w, c) = holder(vec![
                with(1, 1013, 0, OBJECT_INVALID, 3),
                with(2, 1013, 0, OBJECT_INVALID, 3),
            ]);
            assert_eq!(get(&mut w, c, 0, 0, OBJECT_INVALID, 0, -1), [1, 2]);
            assert_eq!(get(&mut w, c, 0, 0, OBJECT_INVALID, 0, 1), [1]);
        }

        /// TEST EBX at 0x00A64A17: a duration type of 0 matches any, another only its own.
        #[test]
        fn get_effects_0x00673d70_duration_type_zero_is_any_else_exact() {
            let (mut w, c) = holder(vec![
                with(1, 1013, 0, OBJECT_INVALID, 2),
                with(2, 1013, 0, OBJECT_INVALID, 3),
            ]);
            assert_eq!(get(&mut w, c, 0, 0, OBJECT_INVALID, 0, -1), [1, 2]);
            assert_eq!(get(&mut w, c, 0, 0, OBJECT_INVALID, 3, -1), [2]);
        }

        /// includeInvalid 0 (PUSH 0 at 0x00A64D39): an effect marked invalid (+0x48) is left out of both answers, even asked
        /// for by its id.
        #[test]
        fn get_effects_0x00673d70_skips_invalid_effects() {
            let ended = EffectData {
                invalid: true,
                ..with(1, 1013, 0, OBJECT_INVALID, 3)
            };
            let (mut w, c) = holder(vec![ended, with(2, 1014, 0, OBJECT_INVALID, 3)]);
            assert_eq!(get(&mut w, c, 0, 0, OBJECT_INVALID, 0, -1), [2]);
            assert!(get(&mut w, c, 0, 0, OBJECT_INVALID, 0, 1).is_empty());
            assert_eq!(has(&mut w, c, 1013, 0), [I(0)]);
        }

        /// The AND chain 0x00A649B7-0x00A64A29: one filter that fails leaves the effect out, whatever the others.
        #[test]
        fn get_effects_0x00673d70_all_filters_must_match() {
            let (mut w, c) = holder(vec![
                with(1, 1013, 5, 7, 3),
                with(2, 1014, 5, 7, 3),
                with(3, 1013, 5, 8, 3),
                with(4, 1013, 5, 7, 2),
            ]);
            assert_eq!(get(&mut w, c, 1013, 5, 7, 3, -1), [1]);
        }

        /// The walk from index 0 up (0x00A64960): the list's order, and an array of type 0x53.
        #[test]
        fn get_effects_0x00673d70_keeps_the_holders_order() {
            let (mut w, c) = holder(vec![
                with(3, 1013, 0, OBJECT_INVALID, 3),
                with(1, 1013, 0, OBJECT_INVALID, 3),
                with(2, 1013, 0, OBJECT_INVALID, 3),
            ]);
            assert_eq!(get(&mut w, c, 0, 0, OBJECT_INVALID, 0, -1), [3, 1, 2]);
        }

        /// SBB/NEG at 0x00673F68: 1 for one match or more, 0 for none.
        #[test]
        fn get_has_effects_0x00673d70_is_one_for_any_match_zero_for_none() {
            let (mut w, c) = holder(vec![
                with(1, 1013, 0, OBJECT_INVALID, 3),
                with(2, 1013, 0, OBJECT_INVALID, 3),
            ]);
            assert_eq!(has(&mut w, c, 1013, 0), [I(1)]);
            assert_eq!(has(&mut w, c, 1015, 0), [I(0)]);
            let (mut w, c) = holder(vec![]);
            assert_eq!(has(&mut w, c, 0, 0), [I(0)]);
        }

        /// The pops at 0x00673DE5 to 0x00673E57 are made for GetHasEffects as for GetEffects, and the one
        /// `CollectMatchingEffects` call (0x00673E8F) takes them: the creator, the duration type and the id filter
        /// GetHasEffects' answer too.
        #[test]
        fn get_has_effects_0x00673d70_filters_by_creator_duration_type_and_id() {
            let (mut w, c) = holder(vec![with(1, 1013, 0, 77, 3), with(2, 1013, 0, 88, 2)]);
            let caller = w.module();
            let mut asks = |creator: u32, duration_type: i32, id: i32| {
                call(
                    &mut w,
                    caller,
                    GET_HAS_EFFECTS,
                    &[O(c), I(1013), I(0), O(creator), I(duration_type), I(id)],
                )
            };
            assert_eq!(asks(77, 0, -1), [I(1)]);
            assert_eq!(asks(99, 0, -1), [I(0)]);
            assert_eq!(asks(OBJECT_INVALID, 2, -1), [I(1)]);
            assert_eq!(asks(OBJECT_INVALID, 4, -1), [I(0)]);
            assert_eq!(asks(OBJECT_INVALID, 0, 2), [I(1)]);
            assert_eq!(asks(OBJECT_INVALID, 0, 5), [I(0)]);
            assert_eq!(asks(77, 2, -1), [I(0)]);
        }

        /// JZ at 0x00673E78: no such object, an empty array and 0, the command succeeding.
        #[test]
        fn get_effects_0x00673d70_no_target_gives_nothing() {
            let (mut w, c) = holder(vec![with(1, 1013, 0, OBJECT_INVALID, 3)]);
            for target in [9999, OBJECT_INVALID] {
                assert!(get(&mut w, target, 0, 0, OBJECT_INVALID, 0, -1).is_empty());
                assert_eq!(has(&mut w, target, 0, 0), [I(0)]);
            }
            assert_eq!(
                get(&mut w, c, 0, 0, OBJECT_INVALID, 0, -1),
                [1],
                "the effects held elsewhere stay unread"
            );
        }

        /// The target's own holder (slot 0x3C at 0x00673E81): another object's effects are not given.
        #[test]
        fn get_effects_0x00673d70_reads_only_the_targets_effects() {
            let (mut w, c) = holder(vec![with(1, 1013, 0, OBJECT_INVALID, 3)]);
            let area = w.get(c).unwrap().area;
            let d = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(d).unwrap().effects = vec![with(2, 1013, 0, OBJECT_INVALID, 3)].into();
            assert_eq!(get(&mut w, c, 0, 0, OBJECT_INVALID, 0, -1), [1]);
            assert_eq!(get(&mut w, d, 0, 0, OBJECT_INVALID, 0, -1), [2]);
        }
    }

    mod get_effects_by_creator {
        use crate::game::effects::{DURATION_DEATH, DURATION_EQUIPPED, DURATION_INNATE, DURATION_TEMPORARY};
        use crate::math::Vec3;
        use crate::scripting::commands::names::GET_EFFECTS_BY_CREATOR;
        use crate::scripting::value::Engine;
        use crate::scripting::value::Value::{self, Int as I, Object as O};
        use crate::test_support::{call, creature, world};
        use crate::world::state::engine_structures::EngineData;
        use crate::world::state::object::ObjectType;
        use crate::{game::effects::EffectData, scripting::value::OBJECT_INVALID, world::World};

        /// `ScriptArray::ScriptArray(3)` (0x00674161; 0x00A2E689 adds 0x50): an effect array.
        const EFFECT_ARRAY: u8 = 0x53;

        fn by(id: i32, creator: u32) -> EffectData {
            EffectData {
                id,
                kind: 1013,
                creator,
                duration_type: DURATION_TEMPORARY,
                ..EffectData::default()
            }
        }

        fn put(w: &mut World, o: u32, effects: Vec<EffectData>) {
            w.get_mut(o).unwrap().effects = effects.into();
        }

        /// GetEffectsByCreator(creator, ability, type): the ids given back, in order.
        fn get(w: &mut World, creator: u32, ability: i32, kind: i32) -> Vec<i32> {
            let caller = w.module();
            let stack = call(w, caller, GET_EFFECTS_BY_CREATOR, &[O(creator), I(ability), I(kind)]);
            match &stack[..] {
                [Value::Array(t, held)] => {
                    assert_eq!(*t, EFFECT_ARRAY);
                    held.to_vec()
                        .iter()
                        .map(|v| match v {
                            Value::Engine(Engine { id, .. }) => match w.engine(*id) {
                                Some(EngineData::Effect(e)) => e.id,
                                other => panic!("{other:?}"),
                            },
                            other => panic!("{other:?}"),
                        })
                        .collect()
                }
                other => panic!("{other:?}"),
            }
        }

        /// Pops at 0x00674014, 0x00674032, 0x00674051: the creator, then the ability, then the type; one array pushed.
        #[test]
        fn get_effects_by_creator_0x00673fb0_pops_creator_then_ability_then_type() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let a = EffectData { ability: 5, ..by(1, c) };
            let b = EffectData { kind: 1014, ..by(2, c) };
            put(&mut w, c, vec![a, b]);
            assert_eq!(get(&mut w, c, 5, 0), [1]);
            assert_eq!(get(&mut w, c, 0, 1014), [2]);
        }

        /// Slot +0x8 at 0x00674073: an area as creator searches itself, its objects and its own effects.
        #[test]
        fn get_effects_by_creator_0x00673fb0_an_area_creator_searches_itself() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            put(&mut w, c, vec![by(1, area)]);
            put(&mut w, area, vec![by(2, area)]);
            assert_eq!(get(&mut w, area, 0, 0), [1, 2]);
        }

        /// +0x254 through `GetAreaById` (0x0067409E): an object searches its own area alone, its list (+0x690) and its own
        /// holder (+0xCC); another area's objects and that area's own effects are left out.
        #[test]
        fn get_effects_by_creator_0x00673fb0_an_object_searches_its_own_area_alone() {
            let (mut w, area) = world();
            let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let near = creature(&mut w, area, 0, Vec3::ZERO);
            let far = creature(&mut w, elsewhere, 0, Vec3::ZERO);
            put(&mut w, near, vec![by(1, c)]);
            put(&mut w, far, vec![by(2, c)]);
            put(&mut w, elsewhere, vec![by(3, c)]);
            assert_eq!(get(&mut w, c, 0, 0), [1]);
        }

        /// `JZ` at 0x0067408B and 0x006740A7: the module, or an object whose area id is no area, finds no area and gives an
        /// empty array, though effects by it are held in the world.
        #[test]
        fn get_effects_by_creator_0x00673fb0_no_area_gives_an_empty_array() {
            let (mut w, area) = world();
            let module = w.module();
            let held = creature(&mut w, area, 0, Vec3::ZERO);
            let lost = creature(&mut w, area, 0, Vec3::ZERO);
            let other = creature(&mut w, area, 0, Vec3::ZERO);
            w.put_in_area(lost, OBJECT_INVALID);
            w.put_in_area(other, OBJECT_INVALID);
            put(&mut w, held, vec![by(1, module), by(2, lost)]);
            put(&mut w, other, vec![by(3, lost)]);
            put(&mut w, area, vec![by(4, module)]);
            assert!(get(&mut w, module, 0, 0).is_empty());
            assert!(get(&mut w, lost, 0, 0).is_empty());
        }

        /// The walk of +0x690 (0x006740AD): the area's list, by x, each holder's effects in its own order; the one at the
        /// lower x first though it joined later.
        #[test]
        fn get_effects_by_creator_0x00673fb0_walks_the_area_list_in_x_order() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::new(9.0, 0.0, 0.0));
            let right = creature(&mut w, area, 0, Vec3::new(5.0, 0.0, 0.0));
            let left = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
            put(&mut w, right, vec![by(1, c), by(2, c)]);
            put(&mut w, left, vec![by(4, c), by(3, c)]);
            put(&mut w, c, vec![by(5, c)]);
            assert_eq!(get(&mut w, c, 0, 0), [4, 3, 1, 2, 5]);
        }

        /// The area's own holder (+0xCC, 0x00674135) after every object's, whatever the objects' x.
        #[test]
        fn get_effects_by_creator_0x00673fb0_takes_the_areas_own_effects_last() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::new(-50.0, 0.0, 0.0));
            put(&mut w, area, vec![by(1, c)]);
            put(&mut w, c, vec![by(2, c)]);
            assert_eq!(get(&mut w, c, 0, 0), [2, 1]);
        }

        /// The creator passed at 0x00674109: another creator's effects, and those with no creator, are not taken.
        #[test]
        fn get_effects_by_creator_0x00673fb0_takes_only_the_creators_effects() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let d = creature(&mut w, area, 0, Vec3::ZERO);
            put(&mut w, d, vec![by(1, c), by(2, d), by(3, OBJECT_INVALID)]);
            assert_eq!(get(&mut w, c, 0, 0), [1]);
        }

        /// 0x00A649EA: ability 0 is any; -1 is not taken as 0 here and is matched exactly, as any other value.
        #[test]
        fn get_effects_by_creator_0x00673fb0_ability_zero_is_any_minus_one_exact() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            put(
                &mut w,
                c,
                vec![
                    by(1, c),
                    EffectData { ability: 7, ..by(2, c) },
                    EffectData {
                        ability: -1,
                        ..by(3, c)
                    },
                ],
            );
            assert_eq!(get(&mut w, c, 0, 0), [1, 2, 3]);
            assert_eq!(get(&mut w, c, 7, 0), [2]);
            assert_eq!(get(&mut w, c, -1, 0), [3]);
        }

        /// 0x00A649B9: type 0 is any, another exactly.
        #[test]
        fn get_effects_by_creator_0x00673fb0_type_zero_is_any_else_exact() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            put(&mut w, c, vec![by(1, c), EffectData { kind: 1014, ..by(2, c) }]);
            assert_eq!(get(&mut w, c, 0, 0), [1, 2]);
            assert_eq!(get(&mut w, c, 0, 1013), [1]);
        }

        /// includeInvalid 0 (0x00A64D39): an effect marked invalid is left out.
        #[test]
        fn get_effects_by_creator_0x00673fb0_skips_invalid_effects() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            put(
                &mut w,
                c,
                vec![
                    EffectData {
                        invalid: true,
                        ..by(1, c)
                    },
                    by(2, c),
                ],
            );
            assert_eq!(get(&mut w, c, 0, 0), [2]);
        }

        /// PUSH -1 and PUSH 0 (0x00674100, 0x0067412D): no id or duration filter, so the protected durations come too.
        #[test]
        fn get_effects_by_creator_0x00673fb0_any_id_and_duration_type() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            put(
                &mut w,
                c,
                vec![
                    by(-1, c),
                    EffectData {
                        duration_type: DURATION_EQUIPPED,
                        ..by(2, c)
                    },
                    EffectData {
                        duration_type: DURATION_INNATE,
                        ..by(3, c)
                    },
                    EffectData {
                        duration_type: DURATION_DEATH,
                        ..by(4, c)
                    },
                ],
            );
            assert_eq!(get(&mut w, c, 0, 0), [-1, 2, 3, 4]);
        }
    }

    mod remove_effect {
        use crate::game::effects::script_commands::null_effect;
        use crate::game::effects::{
            DURATION_DEATH, DURATION_EQUIPPED, DURATION_INNATE, DURATION_PERMANENT, DURATION_TEMPORARY, EFFECT,
        };
        use crate::math::Vec3;
        use crate::scripting::commands::names::REMOVE_EFFECT;
        use crate::scripting::value::Engine;
        use crate::scripting::value::Value::{self, Object as O};
        use crate::test_support::{call, creature, world};
        use crate::world::state::engine_structures::EngineData;
        use crate::{game::effects::EffectData, world::World};

        fn held(id: i32, duration_type: i32) -> EffectData {
            EffectData {
                id,
                kind: 1013,
                duration_type,
                ..EffectData::default()
            }
        }

        /// A script's handle on a copy of `e`.
        fn handle(w: &mut World, e: EffectData) -> Value {
            Value::Engine(Engine {
                kind: EFFECT,
                id: w.keep(EngineData::Effect(e)),
            })
        }

        /// The object's valid effects, what a script sees: an ended one stays listed, invalid, until the holder's update.
        fn ids(w: &World, o: u32) -> Vec<i32> {
            w.get(o)
                .unwrap()
                .effects
                .iter()
                .filter(|e| !e.invalid)
                .map(|e| e.id)
                .collect()
        }

        /// The object popped first (0x006745C7), the effect second (0x006745F5); nothing pushed.
        #[test]
        fn remove_effect_0x00674590_pops_the_object_then_the_effect() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().effects = vec![held(1, DURATION_TEMPORARY), held(2, DURATION_TEMPORARY)].into();
            let h = handle(&mut w, held(1, DURATION_TEMPORARY));
            assert!(call(&mut w, c, REMOVE_EFFECT, &[O(c), h]).is_empty());
            assert_eq!(ids(&w, c), [2]);
        }

        /// `JZ` at 0x00674623: the null effect removes nothing.
        #[test]
        fn remove_effect_0x00674590_a_null_effect_removes_nothing() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().effects = vec![held(0, DURATION_TEMPORARY), held(1, DURATION_TEMPORARY)].into();
            assert!(call(&mut w, c, REMOVE_EFFECT, &[O(c), null_effect()]).is_empty());
            assert_eq!(ids(&w, c), [0, 1]);
        }

        /// 0x00674628-0x00674630: a handle whose own duration type is death (6) or innate (5) removes nothing, though the
        /// effect held under its id is temporary.
        #[test]
        fn remove_effect_0x00674590_an_innate_or_death_handle_removes_nothing() {
            for duration_type in [DURATION_DEATH, DURATION_INNATE] {
                let (mut w, area) = world();
                let c = creature(&mut w, area, 0, Vec3::ZERO);
                w.get_mut(c).unwrap().effects = vec![held(1, DURATION_TEMPORARY)].into();
                let h = handle(&mut w, held(1, duration_type));
                call(&mut w, c, REMOVE_EFFECT, &[O(c), h]);
                assert_eq!(ids(&w, c), [1], "duration type {duration_type}");
            }
        }

        /// `IdIs` (0x006517B0 through MakeEffectFilter at 0x00674641): the id alone is compared; the held effect goes though
        /// its type, ability and duration type differ from the handle's, and an effect of another id stays.
        #[test]
        fn remove_effect_0x00674590_matches_by_id_alone() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().effects = vec![
                EffectData {
                    kind: 1014,
                    ability: 9,
                    ..held(1, DURATION_PERMANENT)
                },
                held(2, DURATION_TEMPORARY),
            ]
            .into();
            let h = handle(&mut w, held(1, DURATION_TEMPORARY));
            call(&mut w, c, REMOVE_EFFECT, &[O(c), h]);
            assert_eq!(ids(&w, c), [2]);
        }

        /// Flag 0 into RemoveMatchingEffects (PUSH 0 at 0x00674646): a held effect of the id whose own duration type is
        /// equipped (4), innate (5) or death (6) stays, the handle being temporary.
        #[test]
        fn remove_effect_0x00674590_a_protected_held_effect_stays() {
            for duration_type in [DURATION_EQUIPPED, DURATION_INNATE, DURATION_DEATH] {
                let (mut w, area) = world();
                let c = creature(&mut w, area, 0, Vec3::ZERO);
                w.get_mut(c).unwrap().effects = vec![held(1, duration_type)].into();
                let h = handle(&mut w, held(1, DURATION_TEMPORARY));
                call(&mut w, c, REMOVE_EFFECT, &[O(c), h]);
                assert_eq!(ids(&w, c), [1], "duration type {duration_type}");
            }
        }

        /// EndEffect (0x007A0A90): a valid effect is ended and leaves the list; one already invalid is passed over and stays.
        #[test]
        fn remove_effect_0x00674590_ends_a_valid_effect_and_passes_over_an_invalid_one() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let ended = EffectData {
                invalid: true,
                ..held(1, DURATION_TEMPORARY)
            };
            w.get_mut(c).unwrap().effects = vec![ended, held(2, DURATION_TEMPORARY)].into();
            for id in [1, 2] {
                let h = handle(&mut w, held(id, DURATION_TEMPORARY));
                call(&mut w, c, REMOVE_EFFECT, &[O(c), h]);
            }
            assert!(ids(&w, c).is_empty());
        }

        /// Slot +0x3C at 0x00674615: the target's own holder alone; another object's effect of that id stays.
        #[test]
        fn remove_effect_0x00674590_only_the_targets_holder() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let d = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().effects = vec![held(1, DURATION_TEMPORARY)].into();
            w.get_mut(d).unwrap().effects = vec![held(1, DURATION_TEMPORARY)].into();
            let h = handle(&mut w, held(1, DURATION_TEMPORARY));
            call(&mut w, c, REMOVE_EFFECT, &[O(d), h]);
            assert_eq!((ids(&w, c), ids(&w, d)), (vec![1], vec![]));
        }
    }

    mod remove_effects_by_creator {
        use crate::game::effects::{
            DURATION_DEATH, DURATION_EQUIPPED, DURATION_INNATE, DURATION_PERMANENT, DURATION_TEMPORARY,
        };
        use crate::math::Vec3;
        use crate::scripting::commands::names::REMOVE_EFFECTS_BY_CREATOR;
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, creature, world};
        use crate::world::state::object::ObjectType;
        use crate::{game::effects::EffectData, scripting::value::OBJECT_INVALID, world::World};

        fn by(id: i32, creator: u32) -> EffectData {
            EffectData {
                id,
                kind: 1013,
                creator,
                duration_type: DURATION_TEMPORARY,
                ..EffectData::default()
            }
        }

        fn put(w: &mut World, o: u32, effects: Vec<EffectData>) {
            w.get_mut(o).unwrap().effects = effects.into();
        }

        /// The object's valid effects, what a script sees: an ended one stays listed, invalid, until the holder's update.
        fn ids(w: &World, o: u32) -> Vec<i32> {
            w.get(o)
                .unwrap()
                .effects
                .iter()
                .filter(|e| !e.invalid)
                .map(|e| e.id)
                .collect()
        }

        /// The creator popped first (0x006746C2), the ability second (0x006746E6); nothing pushed.
        #[test]
        fn remove_effects_by_creator_0x00674690_pops_creator_then_ability() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            put(&mut w, c, vec![EffectData { ability: 5, ..by(1, c) }, by(2, c)]);
            assert!(call(&mut w, c, REMOVE_EFFECTS_BY_CREATOR, &[O(c), I(5)]).is_empty());
            assert_eq!(ids(&w, c), [2]);
        }

        /// The creator's area id (+0x254) through `GetAreaById` (0x00674716): objects in another area keep their effects.
        #[test]
        fn remove_effects_by_creator_0x00674690_searches_the_creators_area_alone() {
            let (mut w, area) = world();
            let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let near = creature(&mut w, area, 0, Vec3::ZERO);
            let far = creature(&mut w, elsewhere, 0, Vec3::ZERO);
            put(&mut w, near, vec![by(1, c)]);
            put(&mut w, far, vec![by(2, c)]);
            call(&mut w, c, REMOVE_EFFECTS_BY_CREATOR, &[O(c), I(0)]);
            assert_eq!((ids(&w, near), ids(&w, far)), (vec![], vec![2]));
        }

        /// Only the listed objects' holders (+0x70 at 0x006747AD) are called: the area's own effects by the creator stay.
        #[test]
        fn remove_effects_by_creator_0x00674690_leaves_the_areas_own_effects() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            put(&mut w, area, vec![by(1, c)]);
            put(&mut w, c, vec![by(2, c)]);
            call(&mut w, c, REMOVE_EFFECTS_BY_CREATOR, &[O(c), I(0)]);
            assert_eq!((ids(&w, area), ids(&w, c)), (vec![1], vec![]));
        }

        /// `CreatorIs` (0x006517D0 at 0x00674778): another creator's effects, and those with none, stay.
        #[test]
        fn remove_effects_by_creator_0x00674690_removes_only_the_creators_effects() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let d = creature(&mut w, area, 0, Vec3::ZERO);
            put(&mut w, d, vec![by(1, c), by(2, d), by(3, OBJECT_INVALID)]);
            call(&mut w, c, REMOVE_EFFECTS_BY_CREATOR, &[O(c), I(0)]);
            assert_eq!(ids(&w, d), [2, 3]);
        }

        /// `JZ` at 0x00674787: an ability of 0 adds no filter; any other, -1 too, is matched exactly (`AbilityIs` 0x006517F0).
        #[test]
        fn remove_effects_by_creator_0x00674690_ability_zero_is_any_else_exact() {
            let all = |c: u32| {
                vec![
                    by(1, c),
                    EffectData { ability: 7, ..by(2, c) },
                    EffectData {
                        ability: -1,
                        ..by(3, c)
                    },
                ]
            };
            for (ability, left) in [(0, vec![]), (7, vec![1, 3]), (-1, vec![1, 2])] {
                let (mut w, area) = world();
                let c = creature(&mut w, area, 0, Vec3::ZERO);
                put(&mut w, c, all(c));
                call(&mut w, c, REMOVE_EFFECTS_BY_CREATOR, &[O(c), I(ability)]);
                assert_eq!(ids(&w, c), left, "ability {ability}");
            }
        }

        /// RemoveMatchingEffects with flag 0 (PUSH EBX at 0x006747A7): equipped, innate and death effects stay.
        #[test]
        fn remove_effects_by_creator_0x00674690_protected_durations_stay() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            put(
                &mut w,
                c,
                vec![
                    by(1, c),
                    EffectData {
                        duration_type: DURATION_PERMANENT,
                        ..by(2, c)
                    },
                    EffectData {
                        duration_type: DURATION_EQUIPPED,
                        ..by(3, c)
                    },
                    EffectData {
                        duration_type: DURATION_INNATE,
                        ..by(4, c)
                    },
                    EffectData {
                        duration_type: DURATION_DEATH,
                        ..by(5, c)
                    },
                ],
            );
            call(&mut w, c, REMOVE_EFFECTS_BY_CREATOR, &[O(c), I(0)]);
            assert_eq!(ids(&w, c), [3, 4, 5]);
        }

        /// EndEffect (0x007A0A90): a valid effect is ended and leaves its holder; one already invalid is passed over.
        #[test]
        fn remove_effects_by_creator_0x00674690_ends_valid_effects_and_passes_over_invalid_ones() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            put(
                &mut w,
                c,
                vec![
                    EffectData {
                        invalid: true,
                        ..by(1, c)
                    },
                    by(2, c),
                ],
            );
            call(&mut w, c, REMOVE_EFFECTS_BY_CREATOR, &[O(c), I(0)]);
            assert!(ids(&w, c).is_empty());
        }

        /// `JZ` at 0x00674701: a creator `GetObjectById` does not answer (no object, an area, the module, the party)
        /// removes nothing, and the command succeeds.
        #[test]
        fn remove_effects_by_creator_0x00674690_a_creator_not_a_game_object_removes_nothing() {
            let (mut w, area) = world();
            let module = w.module();
            let party = w.add(ObjectType::Party, "", "", OBJECT_INVALID, Vec3::ZERO);
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            for creator in [9999, area, module, party] {
                put(&mut w, c, vec![by(1, creator)]);
                assert!(call(&mut w, c, REMOVE_EFFECTS_BY_CREATOR, &[O(creator), I(0)]).is_empty());
                assert_eq!(ids(&w, c), [1], "creator {creator}");
            }
        }
    }
}
