//! The ability script commands' handlers (cooldowns, the ability lists, IsConjuring, SetAbilityResult), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::game::combat::script_commands::{SKILLS, TALENTS};
use crate::game::combat::{CONJURING, INTS};
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::state::object::ObjectType;
use std::sync::Arc;

impl Functions<'_> {
    // Cooldowns, against the world's clock.
    // GetRemainingCooldown 0x0066A280: handler (DAOLib dev/script_commands)
    pub(super) fn get_remaining_cooldown(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let o = m.pop_object()?;
        let ability = m.pop_int()?;
        // GETREMAININGCOOLDOWN 0x0066A280 (COMMAND_GETREMAININGCOOLDOWN 195): the tag for 3 or more arguments alone
        // (`CMP argc,3 / JL` at 0x0066A2FC).
        let tag = if args >= 3 { m.pop_string()? } else { Arc::from("") };
        let now = self.world.now;
        // `GetCreatureById` (0x005D58C0, called at 0x0066A337): anything not a creature keeps the 0.0 (0x0066A32A).
        let left = self.creature_data(o).filter(|_| self.is_creature(o)).map_or(0.0, |c| {
            crate::game::combat::for_script_get_remaining_cooldown(c, ability, &tag, now)
        });
        m.push(Value::Float(left as f32));
        Ok(())
    }

    // SetCooldown 0x0066A150: handler (DAOLib dev/script_commands)
    pub(super) fn set_cooldown(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let o = m.pop_object()?;
        let ability = m.pop_int()?;
        let seconds = m.pop_float()?;
        // SETCOOLDOWN 0x0066A150 (COMMAND_SETCOOLDOWN 194): the tag is popped for 4 or more arguments alone, else it is
        // the empty string (`CMP argc,4 / JL` at 0x0066A1E6).
        let tag = if args >= 4 { m.pop_string()? } else { Arc::from("") };
        // `CCCreatureStats::SetCooldown` (0x0071DCE0, CALL at 0x0066A247) goes to `CooldownManager::SetCooldown`.
        crate::game::combat::set_cooldown(self.world, o, ability, &tag, seconds);
        Ok(())
    }

    // Abilities.
    pub(super) fn get_ability_list(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetAbilityList (oCreature, nAbilityType, bOnCooldownOnly; ScriptCommand::GETABILITYLIST
        // 0x00673080 over 0x0071D920, not declared in script.ldf): a creature's (GetStats) type vectors
        // (abilities.rs), for type 0 talents, spells and skills appended in turn (0x0071D410 for 0x007199D0's
        // 1, 2, 3), for 1 to 3 that one, for 4 or another none. With the third, the list is walked from its
        // end and an ability whose ForScript_GetRemainingCooldown(ability, "") is not above 0 is taken out by
        // moving the last into its place (0x0071D580), so the order left is the exe's swap-removal's.
        let o = m.pop_object()?;
        let kind = m.pop_int()?;
        let cooling = m.pop_int()? != 0;
        let data = self.data;
        let type_of = |a: i32| data.and_then(|d| d.m2da_int(1, "AbilityType", a, ""));
        let now = self.world.now;
        let found: Vec<i32> = self
            .world
            .get(o)
            .filter(|c| c.kind == ObjectType::Creature)
            // GetStats is 0 without the party data (stats+0x1B4), and no list is built (0x00673144).
            .filter(|_| crate::gui::quickbar::has_party_data(self.world, o)) // GetStats called at 0x0067313D
            .map_or(Vec::new(), |c| {
                let mut found = match kind {
                    0 => c.abilities.talents_spells_skills(type_of), // GetAbilityList called at 0x00673157
                    TALENTS..=SKILLS => c.abilities.of_type(kind, type_of), // GetAbilityList called at 0x00673157
                    _ => Vec::new(),
                };
                if cooling {
                    let left = |a: i32| crate::game::combat::for_script_get_remaining_cooldown(&c.creature, a, "", now);
                    for i in (0..found.len()).rev() {
                        if left(found[i]) <= 0.0 {
                            found.swap_remove(i);
                        }
                    }
                }
                found
            });
        m.push(Value::array(INTS, found.into_iter().map(Value::Int).collect()));
        Ok(())
    }

    pub(super) fn is_ability_available(&mut self, m: &mut Machine) -> Result<(), String> {
        // IsAbilityAvailable (0x0065A690 over 0x0071BEF0, stats.md): 0 for a creature without the party's
        // per-member data (stats+0x1B4, made by 0x0071CCD0 as it joins the pool; the getter 0x0069FE20).
        let o = m.pop_object()?;
        let ability = m.pop_int()?;
        let yes = self.is_creature(o)
            && crate::gui::quickbar::has_party_data(self.world, o)
            && self.ability_available(o, ability);
        m.push(Value::Int(yes.into()));
        Ok(())
    }

    pub(super) fn get_ability_count(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetAbilityCount (GetObjectProperty 0x00668A20 over `CCCreatureStats::CountAbilities`
        // 0x0071A2F0, stats.md): the stats' type vectors (abilities.rs); nType 0 counts the
        // four (+0x150 to +0x180), 1 to 4 one, any other the talents (0x007199D0's fallback).
        // Anything not a creature, 0.
        let o = m.pop_object()?;
        let kind = m.pop_int()?;
        let gui = m.pop_int()?;
        m.push(Value::Int(self.count_abilities(o, kind, gui)));
        Ok(())
    }

    pub(super) fn get_abilities_due_to_aoes(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetAbilitiesDueToAOEs (0x006734B0, DAOLib dev/script_commands.csv): the creature's +0xBA8 list walked in
        // order, the triggers skipped, each area of effect's ability (+0x4D4) pushed when it is not 0; an
        // array. Empty for anything not a creature (`GetCreatureById` 0x005D58C0, the `JZ` at 0x00673529). Each id
        // is looked up with `GetAreaOfEffectObjectById` (0x005D5B90, called at 0x00673568): an id that names no
        // area of effect, a trigger or one gone, is skipped (0x0067356F).
        let o = m.pop_object()?;
        let abilities: Vec<Value> = self
            .creature_data(o)
            .filter(|_| self.is_creature(o))
            .map(|c| c.regions.clone())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|r| {
                self.world
                    .get(r)
                    .filter(|r| r.kind == ObjectType::AreaOfEffect)
                    .and_then(|r| r.aoe.as_ref())
                    .map(|a| a.ability)
            })
            .filter(|&a| a != 0)
            .map(Value::Int)
            .collect();
        m.push(Value::array(INTS, abilities));
        Ok(())
    }

    pub(super) fn get_conditioned_abilities(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetConditionedAbilities (0x006743A0 over `ScriptBackend::ForScript_GetConditionedAbilities`
        // 0x0071DD10): the creature's modal abilities switched on (the stats' +0xF8 list) whose asked
        // conditions fail now (`ForScript_CanUseConditionedAbility` 0x0071C310 not 1); empty for an invalid
        // or non-creature. player_core's UNEQUIP asks 0xC7 and removes their upkeep (#321).
        // The exe walks the list in the order the modes were switched on (0x0071DD20), which `modal` keeps.
        let o = m.pop_object()?;
        let conditions = m.pop_int()?;
        let mut modes: Vec<i32> = self
            .world
            .get(o)
            .filter(|o| o.kind == ObjectType::Creature)
            .map_or(Vec::new(), |o| o.creature.modal.to_vec());
        modes.retain(|&a| !self.conditions_met(o, a, conditions));
        m.push(Value::array(INTS, modes.into_iter().map(Value::Int).collect()));
        Ok(())
    }

    pub(super) fn is_conjuring(&mut self, m: &mut Machine) -> Result<(), String> {
        // IsConjuring (ScriptCommand 0x00659CC0): 1 when ForScript_IsConjuring (0x0073C7B0) gives sub-action type 7,
        // the current command's first, which is the conjure of an ability's use. The host files it on the creature
        // (`CONJURING`) as its cast enters and leaves the conjure phase; rules_core's damage test of a caster asks it.
        let o = m.pop_object()?;
        // `GetCreatureById` (0x005D58C0, called at 0x00659CEA): anything not a creature answers 0, unasked.
        let yes = self.is_creature(o)
            && self
                .world
                .get(o)
                .is_some_and(|c| c.state.get(CONJURING).is_some_and(|v| *v != 0));
        m.push(Value::Int(yes.into()));
        Ok(())
    }

    pub(super) fn can_use_conditioned_ability(&mut self, m: &mut Machine) -> Result<(), String> {
        // CanUseConditionedAbility (0x0066C1F0 over 0x0071C310, DAOLib
        // dev/script_commands/abilities.md); no shipped script calls it.
        let o = m.pop_object()?;
        let ability = m.pop_int()?;
        let conditions = m.pop_int()?;
        let yes = self.is_creature(o) && self.conditions_met(o, ability, conditions);
        m.push(Value::Int(yes.into()));
        Ok(())
    }

    pub(super) fn set_ability_result(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // SetAbilityResult (0x0065E050, spells_combat.md): the creature's cast record
        // takes its current command's ability and the two results, which the impact's
        // ABILITY_CAST_IMPACT gives back (ability.rs's cast_impact). Nothing for anything
        // not a creature or a creature with no command under way.
        let o = m.pop_object()?;
        let resistance = m.pop_int()?;
        // SetAbilityResult (handler 0x0065E050): the projectile target is popped only for more than
        // 2 arguments (`CMP [EBP+0xc],2` at 0x0065E09D, `JLE` at 0x0065E0A9); a call with fewer leaves it 0 (0x0065E0A1).
        let projectile_target = if args > 2 { m.pop_int()? } else { 0 };
        if let Some(x) = self.world.get_mut(o).filter(|x| x.kind == ObjectType::Creature)
            && let Some(current) = x.current.as_ref()
        {
            // +0 the command's int 0, +4 its object 0, +0x10 its vector 0, +0x3C its object 1 (the item), +8
            // and +0x40 the arguments; the counter (+0xC) is kept (spells_combat.md, corrected 2026-10-24).
            let ability = current.ints.first().copied().unwrap_or(0);
            let target = current.objects.first().copied().unwrap_or(OBJECT_INVALID);
            let item = current.objects.get(1).copied().unwrap_or(OBJECT_INVALID);
            let point = current.location.map_or(Vec3::ZERO, |l| l.position);
            let record = &mut x.creature.cast;
            record.ability = ability;
            record.target = target;
            record.point = point;
            record.item = item;
            record.resistance = resistance;
            record.projectile_target = projectile_target;
        }
        Ok(())
    }
}
