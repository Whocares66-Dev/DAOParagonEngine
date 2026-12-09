//! The ability script commands' handlers (cooldowns, the ability lists, IsConjuring, SetAbilityResult), each a slot of
//! the exe's `CVirtualMachineCommands` table.

use crate::game::combat;
use crate::game::combat::script_commands::{SKILLS, TALENTS};
use crate::gui::quickbar;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::commands::machine::helpers::{ints_array, opt_int, opt_string};
use crate::scripting::machine::Machine;
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::state::object::ObjectType;

impl Functions<'_> {
    // GetRemainingCooldown 0x0066A280 (COMMAND_GETREMAININGCOOLDOWN 195): the seconds left on the creature's timer of
    // the ability and the tag (`ForScript_GetRemainingCooldown` 0x0071CE60), 0 for anything not a creature
    // (`GetCreatureById` 0x005D58C0 at 0x0066A337).
    pub(crate) fn get_remaining_cooldown(&self, m: &mut Machine, args: u8) -> Result<(), String> {
        let o = m.pop_object()?;
        let ability = m.pop_int()?;
        // The tag for 3 or more arguments alone (`CMP argc,3 / JL` at 0x0066A2FC).
        let tag = opt_string(m, args, 3)?;
        let world = &*self.game.world;
        let left = world
            .get(o)
            .filter(|c| c.kind == ObjectType::Creature)
            .and(world.abilities(o))
            .map_or(0.0, |c| c.cooldowns().remaining(ability, &tag));
        m.push(Value::Float(left));
        Ok(())
    }

    // SetCooldown 0x0066A150 (COMMAND_SETCOOLDOWN 194): the creature's timer of the ability and the tag started
    // (`CCCreatureStats::SetCooldown` 0x0071DCE0, CALL at 0x0066A247, to `CooldownManager::SetCooldown` 0x0071D630);
    // nothing for anything not a creature.
    pub(crate) fn set_cooldown(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let o = m.pop_object()?;
        let ability = m.pop_int()?;
        let seconds = m.pop_float()?;
        // The tag for 4 or more arguments alone, else the empty string (`CMP argc,4 / JL` at 0x0066A1E6).
        let tag = opt_string(m, args, 4)?;
        let took = combat::is_creature(self.game.world, o)
            && self
                .game
                .world
                .abilities_mut(o)
                .is_some_and(|c| c.cooldowns_mut().set(ability, &tag, seconds));
        if took {
            self.game
                .world
                .mod_core_events_mut()
                .push_cooldown_set(crate::modding::CooldownSetRecord {
                    creature: o,
                    ability,
                    item_tag: (*tag).to_owned(),
                    duration: seconds.max(0.0),
                });
        }
        Ok(())
    }

    // GetAbilityList (oCreature, nAbilityType, bOnCooldownOnly; ScriptCommand::GETABILITYLIST 0x00673080 over
    // `CCCreatureStats::GetAbilityList` 0x0071D920): type 0 the talents, spells and skills in turn, 1 to 3 that list, 4
    // or any other none. With the third, the result is walked from its end and an ability with no time left under the
    // empty tag is taken out by moving the last into its place, so only those cooling stay, in the swap-removal's
    // order. An empty array for a creature without the party's data (`GetStats` 0x0069FE20 is null, 0x00673144).
    pub(crate) fn get_ability_list(&self, m: &mut Machine) -> Result<(), String> {
        use crate::game::abilities::held::AbilityType;
        let o = m.pop_object()?;
        let kind = m.pop_int()?;
        let cooling = m.pop_int()? != 0;
        let world = &*self.game.world;
        let found: Vec<i32> = world
            .get(o)
            .filter(|c| c.kind == ObjectType::Creature)
            .filter(|_| quickbar::has_party_data(world, o)) // GetStats called at 0x0067313D
            .and(world.abilities(o))
            .map_or(Vec::new(), |c| {
                let mut found = match kind {
                    0 => c.talents_spells_skills(),
                    TALENTS..=SKILLS => AbilityType::of_number(kind).map_or(Vec::new(), |k| c.of_type(k).to_vec()),
                    _ => Vec::new(),
                };
                if cooling {
                    for i in (0..found.len()).rev() {
                        if c.cooldowns().remaining(found[i], "") <= 0.0 {
                            found.swap_remove(i);
                        }
                    }
                }
                found
            });
        m.push(ints_array(found));
        Ok(())
    }

    pub(crate) fn is_ability_available(&mut self, m: &mut Machine) -> Result<(), String> {
        // IsAbilityAvailable (0x0065A690 over 0x0071BEF0, stats.md): 0 for a creature without the party's
        // per-member data (stats+0x1B4, made by 0x0071CCD0 as it joins the pool; the getter 0x0069FE20).
        let o = m.pop_object()?;
        let ability = m.pop_int()?;
        let yes = combat::is_creature(self.game.world, o)
            && quickbar::has_party_data(self.game.world, o)
            && combat::ability_available(self.game.world, self.game.tables(), o, ability);
        m.push(Value::Int(yes.into()));
        Ok(())
    }

    pub(crate) fn get_ability_count(&self, m: &mut Machine, args: u8) -> Result<(), String> {
        // GetAbilityCount (GetObjectProperty 0x00668A20 over `CCCreatureStats::CountAbilities` 0x0071A2F0, stats.md):
        // the stats' type vectors (abilities.rs); nType 0 counts the four (+0x150 to +0x180), 1 to 4 one, any other the
        // talents (0x007199D0's fallback). Anything not a creature, 0.
        let (o, kind, gui) = Self::pop_object_property(m, args)?;
        m.push(Value::Int(combat::count_abilities(
            self.game.world,
            self.game.tables(),
            o,
            kind,
            gui,
        )));
        Ok(())
    }

    pub(crate) fn get_abilities_due_to_aoes(&self, m: &mut Machine) -> Result<(), String> {
        // GetAbilitiesDueToAOEs (0x006734B0, DAOLib dev/script_commands.csv): the creature's +0xBA8 list walked in
        // order, the triggers skipped, each area of effect's ability (+0x4D4) pushed when it is not 0; an
        // array. Empty for anything not a creature (`GetCreatureById` 0x005D58C0, the `JZ` at 0x00673529). Each id
        // is looked up with `GetAreaOfEffectObjectById` (0x005D5B90, called at 0x00673568): an id that names no
        // area of effect, a trigger or one gone, is skipped (0x0067356F).
        let o = m.pop_object()?;
        let abilities = self
            .game
            .world
            .creature(o)
            .filter(|_| combat::is_creature(self.game.world, o))
            .map_or_default(|c| c.regions.clone())
            .into_iter()
            .filter_map(|r| {
                self.game
                    .world
                    .get(r)
                    .filter(|o| o.kind == ObjectType::AreaOfEffect)
                    .and(self.game.world.aoe(r))
                    .map(|a| a.ability)
            })
            .filter(|&a| a != 0);
        m.push(ints_array(abilities));
        Ok(())
    }

    pub(crate) fn get_conditioned_abilities(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetConditionedAbilities (0x006743A0 over `ScriptBackend::ForScript_GetConditionedAbilities`
        // 0x0071DD10): the creature's modal abilities switched on (the stats' +0xF8 list) whose asked
        // conditions fail now (`ForScript_CanUseConditionedAbility` 0x0071C310 not 1); empty for an invalid
        // or non-creature. player_core's UNEQUIP asks 0xC7 and removes their upkeep (#321).
        // The exe walks the list in the order the modes were switched on (0x0071DD20), which `modal` keeps.
        let o = m.pop_object()?;
        let conditions = m.pop_int()?;
        let mut modes: Vec<i32> = self.game.world.creature(o).map_or(Vec::new(), |c| c.modal.clone());
        modes.retain(|&a| !combat::conditions_met(self.game.world, self.game.tables(), o, a, conditions));
        m.push(ints_array(modes));
        Ok(())
    }

    pub(crate) fn is_conjuring(&self, m: &mut Machine) -> Result<(), String> {
        // IsConjuring (ScriptCommand 0x00659CC0): 1 when ForScript_IsConjuring (0x0073C7B0) gives sub-action type 7
        // (the compare at 0x00659CFA), the front step of the current command's list, which is the conjure of an
        // ability's use; rules_core's damage test of a caster asks it.
        let o = m.pop_object()?;
        // `GetCreatureById` (0x005D58C0, called at 0x00659CEA): anything not a creature answers 0, unasked.
        let yes = combat::is_creature(self.game.world, o)
            && self.game.world.orders(o).and_then(|c| c.sub_actions.front_type())
                == Some(crate::game::commands::SUBACTION_CONJURE);
        m.push(Value::Int(yes.into()));
        Ok(())
    }

    pub(crate) fn can_use_conditioned_ability(&mut self, m: &mut Machine) -> Result<(), String> {
        // CanUseConditionedAbility (0x0066C1F0 over 0x0071C310, DAOLib
        // dev/script_commands/abilities.md); no shipped script calls it.
        let o = m.pop_object()?;
        let ability = m.pop_int()?;
        let conditions = m.pop_int()?;
        let yes = combat::is_creature(self.game.world, o)
            && combat::conditions_met(self.game.world, self.game.tables(), o, ability, conditions);
        m.push(Value::Int(yes.into()));
        Ok(())
    }

    pub(crate) fn set_ability_result(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // SetAbilityResult (0x0065E050, spells_combat.md): the creature's cast record takes its current command's
        // ability and the two results, which the impact's ABILITY_CAST_IMPACT gives back (ability.rs's cast_impact).
        // Nothing for anything not a creature or a creature with no command under way.
        let o = m.pop_object()?;
        let resistance = m.pop_int()?;
        // SetAbilityResult (handler 0x0065E050): the projectile target is popped only for more than 2 arguments (`CMP
        // [EBP+0xc],2` at 0x0065E09D, `JLE` at 0x0065E0A9); a call with fewer leaves it 0 (0x0065E0A1).
        let projectile_target = opt_int(m, args, 3, 0)?;
        if let Some(current) = self.game.world.orders(o).and_then(|q| q.current.clone()) {
            // +0 the command's int 0, +4 its object 0, +0x10 its vector 0, +0x3C its object 1 (the item), +8
            // and +0x40 the arguments; the counter (+0xC) is kept (spells_combat.md, corrected 2026-10-24).
            let ability = current.ints.first().copied().unwrap_or(0);
            let target = current.objects.first().copied().unwrap_or(OBJECT_INVALID);
            let item = current.objects.get(1).copied().unwrap_or(OBJECT_INVALID);
            let point = current.location.map_or(Vec3::ZERO, |l| l.position);
            let Some(c) = self.game.world.creature_mut(o) else {
                return Ok(());
            };
            let record = &mut c.cast;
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
