//! The script commands' handlers of an object's own states (its group, team, combat state, rank, plot and immortal flags, AI level, gender and race), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::ai::ai_level;
use crate::game::combat::attack::deathblow_start;
use crate::game::combat::combat_state;
use crate::game::effects;
use crate::game::effects::hand_items;
use crate::game::effects::shimmer;
use crate::game::party::names;
use crate::gui::GameMode;
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::world::creature::appearance;
use crate::world::creature::immortal::{is_immortal, set_immortal};
use crate::world::creature::setters::{set_gender, set_is_statue};
use crate::world::interact;
use crate::world::state::object::ObjectType;

impl Functions<'_> {
    pub(crate) fn get_background_defaults_index(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetBackgroundDefaultsIndex (0x0066C500 over 0x0071BE90): race * 1000 + class * 100 + background, as the
        // party's hero set-up computes it (party/names.rs); -1 for anything not a creature.
        let o = m.pop_object()?;
        // A creature without a stats object (no properties, the convention `set_hero` uses) leaves the result -1
        // (`JZ` at 0x0066C548, the +0x7C4 attribute's Get answering null).
        let world = &*self.game.world;
        let v = if world.get(o).is_some_and(|c| c.kind == ObjectType::Creature)
            && world.properties(o).is_some_and(|p| !p.is_empty())
        {
            names::background_defaults_index(self.game.world, o)
        } else {
            -1
        };
        m.push(Value::Int(v));
        Ok(())
    }

    pub(crate) fn is_immortal(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        m.push(Value::Int(is_immortal(self.game.world, o)));
        Ok(())
    }

    pub(crate) fn engine_set_immortal(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let v = m.pop_int()?;
        set_immortal(self.game.world, o, v);
        Ok(())
    }

    // GetWeaponsUnsheathedStatus (0x00668A20 case 0): `CCCombatData::WeaponsDrawn` on a creature's combat block, 0 for
    // anything else.
    pub(crate) fn get_weapons_unsheathed_status(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let (o, _, _) = Self::pop_object_property(m, args)?;
        let v = self
            .game
            .world
            .creature(o)
            .map_or(0, |c| i32::from(c.combat.weapons_drawn()));
        m.push(Value::Int(v));
        Ok(())
    }

    // GetAILevel (0x00659DE0) and SetAILevel (0x00659E40), DAOLib dev/PARTY.md:519, :525: the level as
    // the engine chooses it (or the one a script pinned), -1 unlocking.
    pub(crate) fn get_ai_level(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        // The object found by `GetObjectById` (CALL 0x005D5BE0 at 0x00659E0B): an area, the module or the party is none,
        // and so is an id not there; the answer then stays -1 (`OR ESI, -1` at 0x00659E08, `JZ` at 0x00659E12). Any
        // other object answers the level its `CCObject` holds at +0x2B0 (0x00659E14), a placeable's, a trigger's or an
        // area of effect's as well as a creature's (`held_ai_level`).
        let v = if self.game.world.object(o).is_some() {
            ai_level::held_ai_level(self.game.world, o)
        } else {
            -1
        };
        m.push(Value::Int(v));
        Ok(())
    }

    pub(crate) fn set_ai_level(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let v = m.pop_int()?;
        // SETAILEVEL (0x00659E40) finds its object with `GetObjectById` (CALL 0x005D5BE0 at 0x00659E80): any class but an
        // area, the module or the party, which `set_ai_level` tests.
        ai_level::set_ai_level(self.game.world, o, v);
        Ok(())
    }

    pub(crate) fn set_object_interactive_command(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // SetObjectInteractive (case 0x2A4 of `ScriptCommand::SetObjectProperty` 0x0066BE50, 0x0066C163): any object
        // `GetObjectById` (0x005D5BE0, `JZ` at 0x0066BEA9) finds, an area, the module and the party none, given whether the
        // int is not 0 (`SETNZ` at 0x0066C172) through `CCObject::SetObjectInteractive` (CALL 0x0069BA70 at 0x0066C176).
        let (o, on) = Self::pop_object_property_value(m, args)?;
        let on = on != 0;
        if self.game.world.object(o).is_some() {
            shimmer::set_object_interactive(&mut self.game, o, on);
        }
        Ok(())
    }

    /// A creature's state `key` as its getter answers it: the state where the object is a creature (`default` where
    /// it holds none yet), 0 for anything `GetCreatureById` (0x005D58C0) finds no creature for.
    fn creature_field(&self, o: u32, field: impl Fn(&crate::game::combat::CreatureData) -> i32) -> i32 {
        self.game.world.creature(o).map_or(0, field)
    }

    /// A creature's records written by `store`; nothing for an object that is no creature.
    fn set_creature_field(&mut self, o: u32, store: impl FnOnce(&mut crate::game::combat::CreatureData)) {
        if let Some(c) = self.game.world.creature_mut(o) {
            store(c);
        }
    }

    /// GetCreatureGender (`ScriptCommand::GETCREATUREGENDER` 0x0065A400): the object popped; a creature's gender (its
    /// appearance's byte +0x50, the constructor's 0 where none was given), -1 for anything else and for no object.
    pub(crate) fn get_creature_gender(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let v = match self.game.world.get(o) {
            Some(o) if o.kind == ObjectType::Creature => appearance::gender(o),
            _ => -1,
        };
        m.push(Value::Int(v));
        Ok(())
    }

    /// GetCreatureRacialType (`ScriptCommand::GETCREATURERACIALTYPE` 0x0065A590): the object popped; a creature's
    /// racial type (`CCCreature::GetRacialType` 0x006A7D90: the stats' value, the template's race here), -1 for
    /// anything else and for no object.
    pub(crate) fn get_creature_racial_type(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let v = self.game.world.creature(o).map_or(-1, |c| c.identity.race);
        m.push(Value::Int(v));
        Ok(())
    }

    /// IsHumanoid (`ScriptCommand::GETISHUMANOID` 0x00666450): the object popped; 1 where it is a creature whose
    /// appearance as it stands is a humanoid's (`ScriptBackend::ForScript_IsHumanoid` 0x006A25A0: apr_base's
    /// CombatModelTree contains "combat_humanoid"), so a hero whose race creation has just changed is answered for the
    /// new look.
    pub(crate) fn is_humanoid(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let v = i32::from(
            self.game.world.get(o).is_some()
                && deathblow_start::combat_humanoid(self.game.world, self.game.tables(), o),
        );
        m.push(Value::Int(v));
        Ok(())
    }

    /// GetActiveWeaponSet (`ScriptCommand::GETACTIVEWEAPONSET` 0x0065CD20): the object popped; a creature's active
    /// weapon set (`Equipment::GetActiveWeaponSet` on its +0xBE0), 0 for anything `GetCreatureById` finds no creature
    /// for.
    pub(crate) fn get_active_weapon_set(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        m.push(Value::Int(self.creature_field(o, |c| c.gear.active_weapon_set)));
        Ok(())
    }

    /// GetGroupId (`ScriptCommand::GETGROUPID` 0x0065BAA0): the object popped; its group (+0x3C0, the constructor's -1
    /// 0x00699670 until ReadFields 0x0069AAD0 reads GroupId over it), -1 where `GetObjectById` (0x005D5BE0) finds none:
    /// no object, an area, the module or the party.
    pub(crate) fn get_group_id(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let v = self.game.world.object_standing(o).map_or(-1, |x| x.allegiance.group);
        m.push(Value::Int(v));
        Ok(())
    }

    /// GetTeamId (`ScriptCommand::GETTEAMID` 0x0065BCD0): the object popped; its team (+0x3C4), -1 where
    /// `GetObjectById` (0x005D5BE0) finds none.
    pub(crate) fn get_team_id(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let v = self
            .game
            .world
            .object_standing(o)
            .map_or(-1, crate::world::area_objects::team_id);
        m.push(Value::Int(v));
        Ok(())
    }

    /// GetCombatState (`ScriptCommand::GETCOMBATSTATE` 0x0065DDD0): the object popped; a creature's combat state (the
    /// first word of its +0xC60), 0 for anything `GetCreatureById` finds no creature for.
    pub(crate) fn get_combat_state(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let state = self
            .game
            .world
            .creature(o)
            .map_or(0, |c| c.combat.state().script_value());
        m.push(Value::Int(state));
        Ok(())
    }

    /// GetObjectInteractive (case 0x2A5 of `ScriptCommand::GetObjectProperty` 0x00668A20): the shared pops, then the
    /// interactive byte (+0x42C, 1 until something clears it) of the object `GetObjectById` (0x005D5BE0) finds; 0
    /// where it finds none (no object, an area, the module or the party: the answer's 0 set before the lookup).
    pub(crate) fn get_object_interactive(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let (o, _, _) = Self::pop_object_property(m, args)?;
        let v = self
            .game
            .world
            .object_standing(o)
            .map_or(0, |x| i32::from(interact::interactive(x)));
        m.push(Value::Int(v));
        Ok(())
    }

    /// GetCreatureRank (`ScriptCommand::GETCREATURERANK` 0x0066BB30): the object popped; a creature's rank (the
    /// attribute at +0x4B0), 0 for anything `GetCreatureById` finds no creature for.
    pub(crate) fn get_creature_rank(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        m.push(Value::Int(self.creature_field(o, |c| c.profile.rank)));
        Ok(())
    }

    /// IsPlot (`ScriptCommand::ISPLOT` 0x00659B10): the object popped; its plot byte (+0x2C4), 0 where `GetObjectById`
    /// (0x005D5BE0) finds none.
    pub(crate) fn is_plot(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let v = self
            .game
            .world
            .object_standing(o)
            .map_or(0, |x| i32::from(x.protection.plot));
        m.push(Value::Int(v));
        Ok(())
    }

    /// GetPackage (`ScriptCommand::GETPACKAGE` 0x00661430): the object popped; a creature's package (+0x7E8), 0 for
    /// anything `GetCreatureById` finds no creature for.
    pub(crate) fn get_package(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        m.push(Value::Int(self.creature_field(o, |c| c.profile.package)));
        Ok(())
    }

    /// GetPackageAI (`ScriptCommand::GETPACKAGEAI` 0x00661490): the object popped; a creature's AI package (+0x7EC), 0
    /// for anything `GetCreatureById` finds no creature for.
    pub(crate) fn get_package_ai(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        m.push(Value::Int(self.creature_field(o, |c| c.profile.package_ai)));
        Ok(())
    }

    /// GetCombatantType (`ScriptCommand::GETCOMBATANTTYPE` 0x00664640): the object popped; a creature's `Combatant`
    /// (+0xBD4), 0 unless the template says otherwise and for anything `GetCreatureById` finds no creature for.
    pub(crate) fn get_combatant_type(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        m.push(Value::Int(self.creature_field(o, |c| c.profile.combatant)));
        Ok(())
    }

    /// GetStealthEnabled (case 0x2F7 of `ScriptCommand::GetObjectProperty` 0x00668A20): the shared pops, then a
    /// creature's stealth mode; 0 for any other object and for none.
    pub(crate) fn get_stealth_enabled(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let (o, _, _) = Self::pop_object_property(m, args)?;
        m.push(Value::Int(self.creature_field(o, |c| c.concealment.stealth_mode)));
        Ok(())
    }

    /// GetCreatureTreasureCategory (`ScriptCommand::GETCREATURETREASURECATEGORY` 0x0065F430): the object popped; a
    /// creature's TreasureCategory (+0xBD0, the template's where the host gives it), 0 for anything `GetCreatureById`
    /// finds no creature for.
    pub(crate) fn get_creature_treasure_category(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        m.push(Value::Int(self.creature_field(o, |c| c.profile.treasure_category)));
        Ok(())
    }

    /// GetCreatureCanBeTracked (case 0x2FD of `ScriptCommand::GetObjectProperty` 0x00668A20): the shared pops, then a
    /// creature's trackable word, 1 until a script says otherwise (whether the Survival skill can track it); 0 for any
    /// other object and for none.
    pub(crate) fn get_creature_can_be_tracked(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let (o, _, _) = Self::pop_object_property(m, args)?;
        m.push(Value::Int(self.creature_field(o, |c| c.concealment.trackable)));
        Ok(())
    }

    /// SetTeamId (`ScriptCommand::SETTEAMID` 0x0065BC30): the object and the int popped. Only where `GetObjectById`
    /// (0x005D5BE0) finds the object and its area (slot 0xA0) is found (`JZ` at 0x0065BC94: with none, no removal, no add and no store): the object is taken out
    /// of its area's team and put at the end of the new team's list (`CCArea::RemoveObjectFromTeam` 0x00687A50,
    /// `AddObjectToTeam` 0x00687980, the CALL at 0x0065BCAD), which GetTeam lists in that order. It writes the current team (+0x3C4) and not the original (+0x3C8), which a pooled
    /// creature's reset (0x006AB900) puts back: the team its last template or instance read gave it.
    pub(crate) fn set_team_id(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let team = m.pop_int()?;
        let in_area = self
            .game
            .world
            .object(o)
            .and(self.game.world.place(o))
            .is_some_and(|x| self.game.world.get(x.area).is_some_and(|a| a.kind == ObjectType::Area));
        if !in_area {
            return Ok(());
        }
        // SetTeamId writes the current team alone (+0x3C4): the original is the read's.
        self.game.world.change_team(o, team);
        Ok(())
    }

    /// SetCombatState (`ScriptCommand::SETCOMBATSTATE` 0x0065DD60): the object and the int popped; on a creature
    /// (`GetCreatureById`, `JZ` at 0x0065DDB6) `CCCreature::SetCombatState` (0x006AE0A0,
    /// [`crate::game::combat::combat_state::set_combat_state`]); anything else, nothing.
    pub(crate) fn set_combat_state(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let v = m.pop_int()?;
        combat_state::set_combat_state(&mut self.game, o, v);
        Ok(())
    }

    /// SetCreatureRank (`ScriptCommand::SETCREATURERANK` 0x00664520): the object and the int popped; a creature's
    /// rank attribute (+0x4B0) set to the int as given, nothing for anything `GetCreatureById` finds no creature for.
    pub(crate) fn set_creature_rank(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let v = m.pop_int()?;
        self.set_creature_field(o, |c| c.profile.rank = v);
        Ok(())
    }

    /// SetPlot (`ScriptCommand::SETPLOT` 0x00659B70): the object and the int popped; the object `GetObjectById`
    /// (0x005D5BE0) finds has its slot 0x164 called with whether the int is not 0. On a creature (0x006AD1A0) that
    /// also sets its Health's "don't regenerate" flag (+0x74), so a creature made plot by script stops regenerating
    /// health (properties.rs); a template's Plot does not (objects.md).
    pub(crate) fn set_plot(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let plot = i32::from(m.pop_int()? != 0);
        if let Some(x) = self.game.world.object_standing_mut(o) {
            x.protection.plot = plot != 0;
        }
        if self.game.world.get(o).is_some_and(|x| x.kind == ObjectType::Creature)
            && let Some(p) = self.game.world.properties_mut(o)
        {
            p.set_regenerates(crate::game::combat::HEALTH, plot == 0);
        }
        Ok(())
    }

    /// SetCreatureGender (`ScriptCommand::SETCREATUREGENDER` 0x0065A470): the object and the int popped; on a
    /// creature (its cast, slot 0x10, null for any other kind) whose gender differs from the int as given (0x0065A50B),
    /// a copy of its appearance is given the gender and handed to SetAppearance (0x006C1400 at 0x0065A562), which
    /// rebuilds the model, and then `CCCreature::SetGender` (0x006A68C0 at 0x0065A56E) runs. The gender stored is 1
    /// where the number is not 1 to 3 (`CAppearance::SetGender` 0x00747B50, called at 0x0065A554 on the copy and again
    /// at 0x006A68CF). SetAppearance's own compare (0x006C147F) is of the copy's gender, clamped, against the
    /// creature's: a number out of range for a creature of gender 1 rebuilds unchanged.
    pub(crate) fn set_creature_gender(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let v = m.pop_int()?;
        let Some(x) = self.game.world.get_mut(o) else {
            return Ok(());
        };
        let held = appearance::gender(x);
        let Some(c) = x.creature_data_mut() else {
            return Ok(());
        };
        if held == v {
            return Ok(());
        }
        let stored = appearance::set_gender(v);
        c.identity.gender = stored;
        crate::game::items::equipment::set_appearance(&mut self.game, o, held != stored); // CALL 0x006C1400 at 0x0065A562
        set_gender(self.game.world, o); // CALL 0x006A68C0 at 0x0065A56E
        Ok(())
    }

    /// SetCreatureRacialType (`ScriptCommand::SETCREATURERACIALTYPE` 0x0065A600): the object and the int popped; on a
    /// creature whose racial type differs, `CCCreature::SetRacialType` (0x006A7D50: any int, the stats' value, also
    /// written into the appearance record) and then SetAppearance with the creature's own appearance (CALL at
    /// 0x0065A67E): a new race keeps row and gender and is not a change of the model's parts; the model rebuilt from
    /// its own appearance is the host's, the scripts doing the rest (Chargen_SelectRace).
    pub(crate) fn set_creature_racial_type(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let v = m.pop_int()?;
        let Some(c) = self.game.world.creature_mut(o) else {
            return Ok(());
        };
        if c.identity.race == v {
            return Ok(());
        }
        c.identity.race = v;
        crate::game::items::equipment::set_appearance(&mut self.game, o, false); // CALL 0x006C1400 at 0x0065A67E
        Ok(())
    }

    /// SetStealthEnabled (case 0x2F6 of `ScriptCommand::SetObjectProperty` 0x0066BE50; script command 758,
    /// `ClientScriptCommand::SETSTEALTHENABLED` 0x006D7840): the shared pops, then on a creature
    /// `CCCreature::SetStealthEnabled` (0x006A2400), which acts on a change of the stored int alone, or on any value
    /// while the game mode is 9, loading (0x006A244C); its hand items' effects follow (effects/hand_items.rs, the
    /// CALL at 0x006D78B2).
    pub(crate) fn set_stealth_enabled(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let (o, v) = Self::pop_object_property_value(m, args)?;
        let loading = self.game.world.game_mode_controller.mode() == GameMode::Loading;
        let Some(c) = self.game.world.creature_mut(o) else {
            return Ok(());
        };
        let changed = loading || c.concealment.stealth_mode != v;
        c.concealment.stealth_mode = v;
        if changed {
            effects::set_stealth_enabled(self.game.world, o); // 0x006D78B2
        }
        Ok(())
    }

    /// SetCreatureIsStatue (case 0x282 of `ScriptCommand::SetObjectProperty` 0x0066BE50): the shared pops, then on a
    /// creature (the cast at 0x0066BEB8, `JZ` at 0x0066BEC2) `CCCreature::SetIsStatue` (0x0069F4A0) with whether the
    /// int is not 0: the byte +0xC94 (the update's statue block, creature_update.rs, is skipped), and on it the end of
    /// everything the creature is doing ([`set_is_statue`]).
    pub(crate) fn set_creature_is_statue(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let (o, v) = Self::pop_object_property_value(m, args)?;
        set_is_statue(self.game.world, o, v != 0);
        Ok(())
    }

    /// SetCreatureIsGhost (case 0x283 of `ScriptCommand::SetObjectProperty` 0x0066BE50): the shared pops, then on a
    /// creature `CCCreature::SetGhost` (0x006BBFC0) with the int as given, which acts on a change of the stored int
    /// alone; its hand items' effects follow (effects/hand_items.rs).
    pub(crate) fn set_creature_is_ghost(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let (o, v) = Self::pop_object_property_value(m, args)?;
        let Some(c) = self.game.world.creature_mut(o) else {
            return Ok(());
        };
        let changed = c.controller.ghost != v;
        c.controller.ghost = v;
        if changed {
            hand_items::ghost_changed(&mut self.game, o, v != 0);
        }
        Ok(())
    }

    /// SetCanUseItem (case 0x32D of `ScriptCommand::SetObjectProperty` 0x0066BE50): the shared pops, then a
    /// creature's item condition result set to the int as given: what an item's usability test answered. Any other
    /// object falls through to the item, area-of-effect and placeable cases, which do not take it.
    pub(crate) fn set_can_use_item(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let (o, v) = Self::pop_object_property_value(m, args)?;
        self.set_creature_field(o, |c| c.gear.item_condition_result = v);
        Ok(())
    }

    /// SetReactionOverride (`ScriptCommand::SETREACTIONOVERRIDE` 0x0065BB70): the object and the int popped; the
    /// object `GetObjectById` finds (CALL 0x005D5BE0 at 0x0065BBAF, `JZ` at 0x0065BBB6: an area, the module or the
    /// party is none) has +0x3B8 = 1 and +0x3BC = the int: hostile (1) or not (0) whatever its group (combat.rs's
    /// hostile_to), until ResetReaction removes it. No notification.
    pub(crate) fn set_reaction_override(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let v = m.pop_int()?;
        if let Some(x) = self.game.world.object_standing_mut(o) {
            x.allegiance.reaction_override = Some(v);
        }
        Ok(())
    }

    /// SetCreatureCanBeTracked (case 0x2FC of `ScriptCommand::SetObjectProperty` 0x0066BE50): the shared pops, then a
    /// creature's trackable word set to the int as given.
    pub(crate) fn set_creature_can_be_tracked(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let (o, v) = Self::pop_object_property_value(m, args)?;
        self.set_creature_field(o, |c| c.concealment.trackable = v);
        Ok(())
    }

    /// SetObjectAlwaysVisible (`ScriptCommand::SETFORCEVISIBLE` 0x00661C00): the object and the int popped; the
    /// object `GetObjectById` finds has its byte +0x2C6 set to whether the int is not 0. Nothing in the exe reads the
    /// byte, and it is not saved (DAOLib dev/script_commands/objects.md), so the host culls nothing by it.
    pub(crate) fn set_object_always_visible(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let v = i32::from(m.pop_int()? != 0);
        if self.game.world.object(o).is_some()
            && let Some(x) = self.game.world.model_state_mut(o)
        {
            x.scene.always_visible = v != 0;
        }
        Ok(())
    }

    /// SetCanChangeEquipment (`ScriptCommand::SETCANCHANGEEQUIPMENT` 0x00665C80): the object and the int popped; a
    /// creature's bool attribute at +0x5F4 set to whether the int is not 0 (whether the player may change its
    /// equipment: kept for the interface).
    pub(crate) fn set_can_change_equipment(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let v = m.pop_int()? != 0;
        self.set_creature_field(o, |c| c.gear.can_change_equipment = v);
        Ok(())
    }

    /// ShowAsAllyOnMap (`ScriptCommand::SHOWASALLYONMAP` 0x006665C0): the object popped and looked up
    /// (`GetCreatureById`, `JZ` at 0x00666625), then the int popped; a creature's bool attribute at +0xCB4 (slot
    /// +0x54, the `SETNZ` at 0x00666635) set to whether the int is not 0, which the map lists a perceived creature by
    /// (map.rs).
    pub(crate) fn show_as_ally_on_map(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let v = m.pop_int()? != 0;
        self.set_creature_field(o, |c| c.ally_marker.show_as_ally_on_map = v);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::game::combat::tests::call;
    use crate::math::Vec3;
    use crate::scripting::commands::names::{
        ENGINE_SET_IMMORTAL, GET_ACTIVE_WEAPON_SET, GET_CREATURE_CAN_BE_TRACKED, GET_CREATURE_RACIAL_TYPE,
        GET_CREATURE_RANK, GET_GROUP_ID, GET_OBJECT_INTERACTIVE, GET_TEAM_ID, IS_IMMORTAL, IS_PLOT,
        SET_CREATURE_CAN_BE_TRACKED, SET_CREATURE_PROPERTY, SET_CREATURE_RACIAL_TYPE, SET_CREATURE_RANK, SET_GROUP_ID,
        SET_OBJECT_ALWAYS_VISIBLE, SET_OBJECT_INTERACTIVE, SET_PLOT, SET_TEAM_ID, SWITCH_WEAPON_SET,
    };
    use crate::scripting::value::Value;
    use crate::scripting::value::Value::{Int as I, Object as O};
    use crate::world::World;
    use crate::world::creature::tests_support::health_thirty_of_fifty;

    use crate::world::creature::tests_support::set_health_current;
    use crate::world::state::object::ObjectType;

    use crate::scripting::commands::world::creature_tests_support::tests::{
        creature_elsewhere, regenerating_creature, team, team_world,
    };

    /// Runs `GetAILevel(object)` and answers the stack it leaves, or the script's failure.
    fn get_ai_level(world: &mut World, object: Value) -> Result<Vec<Value>, crate::scripting::machine::Error> {
        use crate::scripting::machine::{Machine, Op, Script};
        let script = std::sync::Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(object),
                Op::Action {
                    command: crate::scripting::commands::names::GET_AI_LEVEL,
                    args: 1,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.run(&script, &mut crate::scripting::delivery::functions(world))?;
        Ok(machine.stack().to_vec())
    }

    /// `ScriptCommand::GetObjectProperty` (0x00668A20) starts its answer at 0 and reads the interactive byte (case
    /// 0x2A5) or a creature's trackable word (case 0x2FD) only of an object `GetObjectById` finds (`JZ` at
    /// 0x00668A8E to the push): no object, and an area, answer 0, not the 1 an object starts with.
    #[test]
    fn get_object_property_0x00668a20_answers_0_for_no_object() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let none = crate::scripting::value::OBJECT_INVALID;
        assert_eq!(call(&mut w, c, GET_OBJECT_INTERACTIVE, &[O(c)]), [I(1)]);
        assert_eq!(call(&mut w, c, GET_OBJECT_INTERACTIVE, &[O(none)]), [I(0)]);
        assert_eq!(call(&mut w, c, GET_OBJECT_INTERACTIVE, &[O(area)]), [I(0)]);
        assert_eq!(call(&mut w, c, GET_CREATURE_CAN_BE_TRACKED, &[O(c)]), [I(1)]);
        assert_eq!(call(&mut w, c, GET_CREATURE_CAN_BE_TRACKED, &[O(none)]), [I(0)]);
        assert_eq!(call(&mut w, c, GET_CREATURE_CAN_BE_TRACKED, &[O(area)]), [I(0)]);
    }

    /// `ScriptCommand::SETTEAMID` (0x0065BC30) and `GETTEAMID` (0x0065BCD0) find their object with `GetObjectById`
    /// (0x005D5BE0), which answers none for the party: nothing is stored on it, though it stands in an area, and
    /// its team reads -1.
    #[test]
    fn set_team_id_0x0065bc30_stores_nothing_on_the_party() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let party = w.party();
        w.put_in_area(party, area);
        assert!(call(&mut w, c, SET_TEAM_ID, &[O(party), I(4)]).is_empty());
        assert_eq!(w.standing(party).unwrap().allegiance.team, -1);
        assert_eq!(call(&mut w, c, GET_TEAM_ID, &[O(party)]), [I(-1)]);
    }

    /// GetAILevel 0x00659DE0: a creature pushes the level its CCObject holds at +0x2B0 (0x00659E14), as stored.
    #[test]
    fn get_ai_level_0x00659de0_a_creature_answers_its_held_level() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        for level in [0, 2, 4] {
            crate::ai::ai_level::ccobject_set_ai_level(&mut w, c, level);
            assert_eq!(get_ai_level(&mut w, O(c)).unwrap(), [I(level)], "{level}");
        }
    }

    /// A creature no level was ever stored on holds the constructor's -1.
    #[test]
    fn get_ai_level_0x00659de0_a_creature_with_no_level_answers_minus_1() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        assert_eq!(get_ai_level(&mut w, O(c)).unwrap(), [I(-1)]);
    }

    /// A placeable, a trigger and an area of effect hold 0 from their making (`AIMaster::SetAILevel(this, 0)` in their
    /// constructors) and answer it, then any level stored on them.
    #[test]
    fn get_ai_level_0x00659de0_a_placeable_trigger_or_aoe_answers_its_level() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        for kind in [ObjectType::Placeable, ObjectType::Trigger, ObjectType::AreaOfEffect] {
            let o = w.add(kind, "o", "o", area, Vec3::ZERO);
            assert_eq!(get_ai_level(&mut w, O(o)).unwrap(), [I(0)], "{kind:?}");
            crate::ai::ai_level::ccobject_set_ai_level(&mut w, o, 3);
            assert_eq!(get_ai_level(&mut w, O(o)).unwrap(), [I(3)], "{kind:?}");
        }
    }

    /// An area, the module and the party are not answered by `GetObjectById` (0x005D5BE0): -1 (`OR ESI,-1` at 0x00659E08,
    /// `JZ` at 0x00659E12), whatever level is stored on them.
    #[test]
    fn get_ai_level_0x00659de0_an_area_the_module_or_the_party_answers_minus_1() {
        let mut w = World::default();
        let module = w.module();
        let area = w.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        let party = w.party();
        for o in [area, module, party] {
            crate::ai::ai_level::ccobject_set_ai_level(&mut w, o, 2);
            assert_eq!(get_ai_level(&mut w, O(o)).unwrap(), [I(-1)], "{o:x}");
        }
    }

    /// An id not there pushes -1: OBJECT_INVALID, an id never made, a destroyed object.
    #[test]
    fn get_ai_level_0x00659de0_an_id_not_there_answers_minus_1() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        crate::ai::ai_level::ccobject_set_ai_level(&mut w, c, 2);
        assert_eq!(
            get_ai_level(&mut w, O(crate::scripting::value::OBJECT_INVALID)).unwrap(),
            [I(-1)]
        );
        assert_eq!(get_ai_level(&mut w, O(c + 1000)).unwrap(), [I(-1)]);
        w.destroy(c);
        assert_eq!(get_ai_level(&mut w, O(c)).unwrap(), [I(-1)]);
    }

    /// A value that is not an object fails StackPopObject and the script (-639, 0x00659DF4).
    #[test]
    fn get_ai_level_0x00659de0_a_non_object_fails_the_script() {
        let mut w = World::default();
        assert!(get_ai_level(&mut w, I(2)).is_err());
        assert!(get_ai_level(&mut w, Value::Float(2.0)).is_err());
    }

    /// SetTeamID (0x0065BC30): an object in an area has the int stored raw as its team (+0x3C4, 0x0065BCB6), and the
    /// handler pushes nothing.
    #[test]
    fn set_team_id_stores_the_team_raw() {
        let (mut w, area) = team_world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        assert!(call(&mut w, c, SET_TEAM_ID, &[O(c), I(-7)]).is_empty());
        assert_eq!(call(&mut w, c, GET_TEAM_ID, &[O(c)]), [I(-7)]);
        assert!(call(&mut w, c, SET_TEAM_ID, &[O(c), I(12)]).is_empty());
        assert_eq!(call(&mut w, c, GET_TEAM_ID, &[O(c)]), [I(12)]);
    }

    /// SetTeamID (0x0065BC30): with no area found (slot 0xA0 null, `JZ` at 0x0065BC94) nothing is removed, added or
    /// stored: the object keeps its team and takes no place in a team's list.
    #[test]
    fn set_team_id_writes_only_in_an_area() {
        let (mut w, area) = team_world();
        let inside = w.add(ObjectType::Creature, "in", "in", area, Vec3::ZERO);
        let outside = w.add(ObjectType::Creature, "out", "out", w.module(), Vec3::ZERO);
        w.standing_mut(outside).unwrap().allegiance.team = 3;
        call(&mut w, inside, SET_TEAM_ID, &[O(inside), I(7)]);
        call(&mut w, outside, SET_TEAM_ID, &[O(outside), I(7)]);
        assert_eq!(call(&mut w, inside, GET_TEAM_ID, &[O(inside)]), [I(7)]);
        assert_eq!(call(&mut w, outside, GET_TEAM_ID, &[O(outside)]), [I(3)]);
        let module = w.module();
        assert!(
            w.area_lists(module)
                .is_none_or(|a| a.team(ObjectType::Creature.type_byte(), 7).is_empty())
        );
    }

    /// When an object's read gives it a TeamId, the object shall hold it as its team and its original team; a team a save
    /// then gives it and SetTeamId's shall change its team alone, so the original stays the read one. [CCObject::ReadFields
    /// 0x0069AAD0: 0x0069B154, 0x0069B15A; CCObject::LoadFromStruct 0x00698ED0: +0x3C4 alone at 0x006993BC; SETTEAMID
    /// 0x0065BC30: +0x3C4 alone]
    #[test]
    fn a_reads_team_is_the_original_that_a_save_and_set_team_id_leave() {
        let (mut w, area) = team_world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let read = crate::world::area::InstanceValues {
            team: Some(3),
            ..Default::default()
        };
        for (key, v) in crate::world::area::instance_state(&read, ObjectType::Creature) {
            w.set_object_field(c, key, crate::world::state::record::Value::Int(v));
        }
        assert_eq!(w.standing(c).unwrap().allegiance.original_team, 3);
        w.set_object_field(c, "allegiance.team", crate::world::state::record::Value::Int(5));
        call(&mut w, c, SET_TEAM_ID, &[O(c), I(6)]);
        let side = &w.standing(c).unwrap().allegiance;
        assert_eq!((side.team, side.original_team), (6, 3));
    }

    /// GetTeamId (0x0065BCD0): the object's current team (+0x3C4, read at 0x0065BD0F) as it is held, any int.
    #[test]
    fn get_team_id_answers_the_team_held() {
        let (mut w, area) = team_world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.standing_mut(c).unwrap().allegiance.team = i32::MIN;
        assert_eq!(call(&mut w, c, GET_TEAM_ID, &[O(c)]), [I(i32::MIN)]);
        w.standing_mut(c).unwrap().allegiance.team = 0;
        assert_eq!(call(&mut w, c, GET_TEAM_ID, &[O(c)]), [I(0)]);
    }

    /// GetTeamId (0x0065BCD0): an object never given a team answers -1, its constructor's current team, a creature or
    /// any other object.
    #[test]
    fn get_team_id_is_minus_one_for_an_object_never_given_a_team() {
        let (mut w, area) = team_world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        assert_eq!(call(&mut w, c, GET_TEAM_ID, &[O(c)]), [I(-1)]);
        assert_eq!(call(&mut w, c, GET_TEAM_ID, &[O(p)]), [I(-1)]);
    }

    /// GetTeamId (0x0065BCD0): an id `GetObjectById` (CALL 0x005D5BE0 at 0x0065BD06) does not find, an area, the module or
    /// one naming nothing, keeps the -1 loaded at 0x0065BCF9 (`JZ` at 0x0065BD0D).
    #[test]
    fn get_team_id_is_minus_one_for_an_id_get_object_by_id_does_not_find() {
        let (mut w, area) = team_world();
        let hero = w.hero();
        let gone = w.add(ObjectType::Creature, "gone", "gone", area, Vec3::ZERO);
        w.standing_mut(gone).unwrap().allegiance.team = 7;
        w.destroy(gone);
        let module = w.module();
        for id in [area, module, gone] {
            assert_eq!(call(&mut w, hero, GET_TEAM_ID, &[O(id)]), [I(-1)]);
        }
    }

    /// GetTeamId (0x0065BCD0) reads the current team (+0x3C4), not the original (+0x3C8): after SetTeamID's changes it
    /// answers the last team given.
    #[test]
    fn get_team_id_answers_the_current_team_not_the_original() {
        let (mut w, area) = team_world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.standing_mut(c).unwrap().allegiance.team = 3;
        call(&mut w, c, SET_TEAM_ID, &[O(c), I(7)]);
        call(&mut w, c, SET_TEAM_ID, &[O(c), I(8)]);
        assert_eq!(call(&mut w, c, GET_TEAM_ID, &[O(c)]), [I(8)]);
    }

    /// GetTeamId (0x0065BCD0) pops the object and pushes one int (StackPushInteger at 0x0065BD1C), nothing else left on
    /// the stack.
    #[test]
    fn get_team_id_pushes_one_int() {
        let (mut w, area) = team_world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        call(&mut w, c, SET_TEAM_ID, &[O(c), I(5)]);
        let stack = call(&mut w, c, GET_TEAM_ID, &[O(c)]);
        assert_eq!(stack.len(), 1);
        assert_eq!(stack[0], I(5));
    }

    /// GetActiveWeaponSet (0x0065CD20): a creature's equipment's active set (`ForScript_GetActiveWeaponSet` 0x00797410,
    /// +0x10), the one SwitchWeaponSet made active last.
    #[test]
    fn get_active_weapon_set_answers_the_set_switched_to() {
        let (mut w, area) = team_world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        call(&mut w, c, SWITCH_WEAPON_SET, &[O(c), I(1)]);
        assert_eq!(call(&mut w, c, GET_ACTIVE_WEAPON_SET, &[O(c)]), [I(1)]);
        call(&mut w, c, SWITCH_WEAPON_SET, &[O(c), I(0)]);
        assert_eq!(call(&mut w, c, GET_ACTIVE_WEAPON_SET, &[O(c)]), [I(0)]);
    }

    /// GetActiveWeaponSet (0x0065CD20): a creature that never switched answers 0, the answer it starts with
    /// (`XOR EDI, EDI` at 0x0065CD2D).
    #[test]
    fn get_active_weapon_set_is_zero_for_a_creature_never_switched() {
        let (mut w, area) = team_world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        assert_eq!(call(&mut w, c, GET_ACTIVE_WEAPON_SET, &[O(c)]), [I(0)]);
    }

    /// GetActiveWeaponSet (0x0065CD20) finds its object with GetCreatureById (CALL 0x005D58C0), null for any other kind:
    /// a placeable answers 0 (`JZ` at 0x0065CD54), even one switched to a set.
    #[test]
    fn get_active_weapon_set_is_zero_for_anything_not_a_creature() {
        let (mut w, area) = team_world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let hero = w.hero();
        call(&mut w, hero, SWITCH_WEAPON_SET, &[O(p), I(1)]);
        assert_eq!(call(&mut w, hero, GET_ACTIVE_WEAPON_SET, &[O(p)]), [I(0)]);
        assert_eq!(call(&mut w, hero, GET_ACTIVE_WEAPON_SET, &[O(area)]), [I(0)]);
    }

    /// GetActiveWeaponSet (0x0065CD20): an id naming nothing answers 0 (`JZ` at 0x0065CD54).
    #[test]
    fn get_active_weapon_set_is_zero_for_no_object() {
        let (mut w, area) = team_world();
        let hero = w.hero();
        let gone = w.add(ObjectType::Creature, "gone", "gone", area, Vec3::ZERO);
        call(&mut w, hero, SWITCH_WEAPON_SET, &[O(gone), I(1)]);
        w.destroy(gone);
        assert_eq!(call(&mut w, hero, GET_ACTIVE_WEAPON_SET, &[O(gone)]), [I(0)]);
    }

    /// GetActiveWeaponSet (0x0065CD20) pops the object and pushes one int (StackPushInteger at 0x0065CD80).
    #[test]
    fn get_active_weapon_set_pushes_one_int() {
        let (mut w, area) = team_world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        call(&mut w, c, SWITCH_WEAPON_SET, &[O(c), I(1)]);
        let stack = call(&mut w, c, GET_ACTIVE_WEAPON_SET, &[O(c)]);
        assert_eq!(stack.len(), 1);
        assert_eq!(stack[0], I(1));
    }

    /// `ScriptBackend::ForScript_GetActiveWeaponSet` (0x00797410): a read of the equipment's +0x10 attribute (the tail call
    /// to `SmartData::Attribute::Get` at 0x00797413) stores nothing, so reading twice answers the same set and the set the
    /// last switch stored stays active.
    #[test]
    fn for_script_get_active_weapon_set_0x00797410_a_read_changes_nothing() {
        let (mut w, area) = team_world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        call(&mut w, c, SWITCH_WEAPON_SET, &[O(c), I(1)]);
        assert_eq!(call(&mut w, c, GET_ACTIVE_WEAPON_SET, &[O(c)]), [I(1)]);
        assert_eq!(call(&mut w, c, GET_ACTIVE_WEAPON_SET, &[O(c)]), [I(1)]);
        assert_eq!(
            Some(
                crate::test_support::creature_data(w.get(c).unwrap())
                    .gear
                    .active_weapon_set
            ),
            Some(1)
        );
    }

    /// SetTeamID (0x0065BC30) with -1: `AddObjectToTeam` returns at once for team -1 (`CMP EBP, -1` at 0x006879AB), so
    /// the object is in no list, while -1 is stored as its team.
    #[test]
    fn set_team_id_minus_one_is_no_team() {
        let (mut w, area) = team_world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        call(&mut w, c, SET_TEAM_ID, &[O(c), I(7)]);
        call(&mut w, c, SET_TEAM_ID, &[O(c), I(-1)]);
        assert!(team(&mut w, 7).is_empty());
        assert!(team(&mut w, -1).is_empty());
        assert_eq!(call(&mut w, c, GET_TEAM_ID, &[O(c)]), [I(-1)]);
    }

    /// A creature with a stats object (a property set on it: +0x7C4 not null).
    fn creature_with_stats(w: &mut World) -> u32 {
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        call(
            w,
            c,
            SET_CREATURE_PROPERTY,
            &[O(c), I(crate::game::combat::HEALTH), Value::Float(10.0), I(1)],
        );
        assert!(!w.properties(c).unwrap().is_empty());
        c
    }

    /// `CCCreature::GetRacialType` (0x006A7D90): a creature with a stats object (+0x7C4) answers the stats' racial type
    /// (`CCCreatureStats::GetRacialType` 0x00719EA0), the one `SetRacialType` (0x006A7D50 -> 0x00719EB0) wrote.
    #[test]
    fn get_racial_type_answers_the_stats_race() {
        let mut w = World::default();
        let c = creature_with_stats(&mut w);
        call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(c), I(3)]);
        assert_eq!(call(&mut w, c, GET_CREATURE_RACIAL_TYPE, &[O(c)]), [I(3)]);
    }

    /// `CCCreature::GetRacialType` (0x006A7D90): a creature without a stats object answers its appearance record's racial
    /// type (+0x7B0, dword +0x54 at 0x006A7DBF), which `SetRacialType` writes too (0x006A7D84), not -1.
    #[test]
    fn get_racial_type_without_stats_answers_the_appearance_race() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        assert!(w.properties(c).unwrap().is_empty());
        call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(c), I(2)]);
        assert_eq!(call(&mut w, c, GET_CREATURE_RACIAL_TYPE, &[O(c)]), [I(2)]);
    }

    /// `SetRacialType` (0x006A7D50) writes both places `GetRacialType` (0x006A7D90) reads, so each value set is the value
    /// read back, with or without stats, a change back to an earlier race included.
    #[test]
    fn get_racial_type_reads_back_each_race_set() {
        let mut w = World::default();
        let with = creature_with_stats(&mut w);
        let without = w.add(ObjectType::Creature, "d", "d", w.module(), Vec3::ZERO);
        for c in [with, without] {
            for race in [1, 4, 0, 1] {
                call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(c), I(race)]);
                assert_eq!(call(&mut w, c, GET_CREATURE_RACIAL_TYPE, &[O(c)]), [I(race)]);
            }
        }
    }

    /// `ScriptCommand::GETCREATURERACIALTYPE` (0x0065A590): the answer starts at -1 (`OR ESI,-1` at 0x0065A59D) and only a
    /// creature (slot +0x10 at 0x0065A5CE non-null) replaces it, so a placeable, an item, an area or the module answers -1,
    /// a race in its state or not.
    #[test]
    fn getcreatureracialtype_0x0065a590_an_object_not_a_creature_answers_minus_one() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
        for o in [p, item, area, w.module()] {
            assert_eq!(call(&mut w, c, GET_CREATURE_RACIAL_TYPE, &[O(o)]), [I(-1)], "{o}");
        }
    }

    /// `ScriptCommand::GETCREATURERACIALTYPE` (0x0065A590): an id `GetGameObjectById` (0x005D5840) does not find goes straight
    /// to the push (`JZ` at 0x0065A5C5) with -1: a creature destroyed after its race was set, one never made, the invalid id.
    #[test]
    fn getcreatureracialtype_0x0065a590_an_id_naming_nothing_answers_minus_one() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let gone = w.add(ObjectType::Creature, "g", "g", w.module(), Vec3::ZERO);
        call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(gone), I(2)]);
        w.destroy(gone);
        for o in [gone, gone + 100, crate::scripting::value::OBJECT_INVALID] {
            assert_eq!(call(&mut w, c, GET_CREATURE_RACIAL_TYPE, &[O(o)]), [I(-1)], "{o}");
        }
    }

    /// `ScriptCommand::GETCREATURERACIALTYPE` (0x0065A590) pushes exactly one int (0x0065A5E4) on every path past the pop.
    #[test]
    fn getcreatureracialtype_0x0065a590_pushes_exactly_one_int() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = creature_with_stats(&mut w);
        let bare = w.add(ObjectType::Creature, "b", "b", area, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        for o in [c, bare, p, area, crate::scripting::value::OBJECT_INVALID] {
            let stack = call(&mut w, c, GET_CREATURE_RACIAL_TYPE, &[O(o)]);
            assert_eq!(stack.len(), 1, "{o}");
            assert!(matches!(stack[0], I(_)), "{o}");
        }
    }

    /// `ScriptCommand::GETCREATURERACIALTYPE` (0x0065A590): a failed object pop (`JNZ` at 0x0065A5A7 not taken) fails the
    /// command (-0x27F, 0x0065A5A9).
    #[test]
    fn getcreatureracialtype_0x0065a590_a_failed_pop_fails() {
        use crate::scripting::machine::{Machine, Op, Script};
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        for bad in [I(1), Value::Float(1.0)] {
            let ops = vec![
                Op::Const(bad),
                Op::Action {
                    command: GET_CREATURE_RACIAL_TYPE,
                    args: 1,
                },
                Op::Retn,
            ];
            let script = std::sync::Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = c;
            assert!(
                machine
                    .run(&script, &mut crate::scripting::delivery::functions(&mut w))
                    .is_err()
            );
        }
    }

    /// `CCCreature::SetRacialType` (0x006A7D50) passes the race through unchecked (`PUSH EBX` at 0x006A7D6A and 0x006A7D83):
    /// a number no race table has, a negative one included, is what `GetRacialType` (0x006A7D90) reads back.
    #[test]
    fn set_racial_type_stores_any_int_as_given() {
        let mut w = World::default();
        let with = creature_with_stats(&mut w);
        let without = w.add(ObjectType::Creature, "d", "d", w.module(), Vec3::ZERO);
        for c in [with, without] {
            for race in [250, -7, 2] {
                call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(c), I(race)]);
                assert_eq!(call(&mut w, c, GET_CREATURE_RACIAL_TYPE, &[O(c)]), [I(race)]);
            }
        }
    }

    /// `CCCreature::SetRacialType` (0x006A7D50) writes only its own creature's stats (+0x7C4) and appearance (+0x7B0): another
    /// creature's race is as it was.
    #[test]
    fn set_racial_type_leaves_other_creatures_race() {
        let mut w = World::default();
        let a = creature_with_stats(&mut w);
        let b = w.add(ObjectType::Creature, "b", "b", w.module(), Vec3::ZERO);
        call(&mut w, b, SET_CREATURE_RACIAL_TYPE, &[O(b), I(1)]);
        call(&mut w, a, SET_CREATURE_RACIAL_TYPE, &[O(a), I(4)]);
        assert_eq!(call(&mut w, a, GET_CREATURE_RACIAL_TYPE, &[O(b)]), [I(1)]);
        assert_eq!(call(&mut w, a, GET_CREATURE_RACIAL_TYPE, &[O(a)]), [I(4)]);
    }

    /// `ScriptCommand::GETGROUPID` (0x0065BAA0) reads +0x3C0 of whatever `GetObjectById` finds (0x0065BAD4): a placeable or an
    /// item answers its group as a creature does.
    #[test]
    fn getgroupid_0x0065baa0_any_object_answers_its_group() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        let i = w.add(ObjectType::Item, "i", "i", w.module(), Vec3::ZERO);
        w.standing_mut(p).unwrap().allegiance.group = 4;
        w.standing_mut(i).unwrap().allegiance.group = 6;
        assert_eq!(call(&mut w, c, GET_GROUP_ID, &[O(p)]), [I(4)]);
        assert_eq!(call(&mut w, c, GET_GROUP_ID, &[O(i)]), [I(6)]);
    }

    /// An object never given a group answers the constructor's -1 at +0x3C0 (0x00699670).
    #[test]
    fn getgroupid_0x0065baa0_an_object_without_a_group_answers_minus_one() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let t = w.add(ObjectType::Trigger, "t", "t", w.module(), Vec3::ZERO);
        assert_eq!(call(&mut w, c, GET_GROUP_ID, &[O(c)]), [I(-1)]);
        assert_eq!(call(&mut w, c, GET_GROUP_ID, &[O(t)]), [I(-1)]);
    }

    /// An id naming nothing answers -1 (`OR ESI, -1` at 0x0065BAC8, the `JZ` at 0x0065BAD2), OBJECT_INVALID included.
    #[test]
    fn getgroupid_0x0065baa0_an_id_naming_nothing_answers_minus_one() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        assert_eq!(call(&mut w, c, GET_GROUP_ID, &[O(0x7777_7777)]), [I(-1)]);
        assert_eq!(
            call(&mut w, c, GET_GROUP_ID, &[O(crate::scripting::value::OBJECT_INVALID)]),
            [I(-1)]
        );
    }

    /// `GetObjectById` (0x005D5BE0) finds no area, module or party: each answers -1 though a group is stored on it.
    #[test]
    fn getgroupid_0x0065baa0_an_area_the_module_or_the_party_answers_minus_one() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        for id in [area, w.module(), w.party()] {
            w.standing_mut(id).unwrap().allegiance.group = 5;
            assert_eq!(call(&mut w, c, GET_GROUP_ID, &[O(id)]), [I(-1)], "{id}");
        }
    }

    /// `ScriptCommand::GETGROUPID` (0x0065BAA0): a failed object pop (`JNZ` 0x0065BAB2 not taken) fails the command (-0x27F,
    /// 0x0065BAB4).
    #[test]
    fn getgroupid_0x0065baa0_a_failed_pop_fails() {
        use crate::scripting::machine::{Machine, Op, Script};
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let ops = vec![
            Op::Const(Value::Float(1.0)),
            Op::Action {
                command: GET_GROUP_ID,
                args: 1,
            },
            Op::Retn,
        ];
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = c;
        assert!(
            machine
                .run(&script, &mut crate::scripting::delivery::functions(&mut w))
                .is_err()
        );
    }

    /// `ScriptCommand::SETCREATURERACIALTYPE` (0x0065A600) pops the object first (0x0065A60D) and the int second (0x0065A62C):
    /// the race goes to the creature named by the first argument, not to the caller.
    #[test]
    fn setcreatureracialtype_0x0065a600_pops_the_object_then_the_int() {
        let mut w = World::default();
        let caller = w.add(ObjectType::Creature, "a", "a", w.module(), Vec3::ZERO);
        let c = creature_with_stats(&mut w);
        call(&mut w, caller, SET_CREATURE_RACIAL_TYPE, &[O(c), I(3)]);
        assert_eq!(call(&mut w, caller, GET_CREATURE_RACIAL_TYPE, &[O(c)]), [I(3)]);
        assert_eq!(call(&mut w, caller, GET_CREATURE_RACIAL_TYPE, &[O(caller)]), [I(0)]);
    }

    /// `ScriptCommand::SETCREATURERACIALTYPE` (0x0065A600): the race the creature already has (`CMP` at 0x0065A663, `JZ`
    /// 0x0065A665) skips both `SetRacialType` and `SetAppearance`: the LOD class is not touched.
    #[test]
    fn setcreatureracialtype_0x0065a600_the_same_race_does_nothing() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(c), I(3)]);
        w.model_state_mut(c).unwrap().lod_class = crate::rendering::model_lod_level::LOD_CLASS_PARTY;
        call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(c), I(3)]);
        assert_eq!(
            w.model_state(c).unwrap().lod_class,
            crate::rendering::model_lod_level::LOD_CLASS_PARTY
        );
        assert_eq!(call(&mut w, c, GET_CREATURE_RACIAL_TYPE, &[O(c)]), [I(3)]);
        // A creature never given a race answers 0 (`GetCreatureRacialType`), so 0 is no change either.
        let d = w.add(ObjectType::Creature, "d", "d", w.module(), Vec3::ZERO);
        w.model_state_mut(d).unwrap().lod_class = crate::rendering::model_lod_level::LOD_CLASS_PARTY;
        call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(d), I(0)]);
        assert_eq!(
            w.model_state(d).unwrap().lod_class,
            crate::rendering::model_lod_level::LOD_CLASS_PARTY
        );
    }

    /// `ScriptCommand::SETCREATURERACIALTYPE` (0x0065A600): an id `GetGameObjectById` (0x005D5840) does not find (`JZ` at
    /// 0x0065A646) does nothing: a creature destroyed, an id never made, the invalid id; the caller's race is as it was.
    #[test]
    fn setcreatureracialtype_0x0065a600_an_id_naming_nothing_does_nothing() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let gone = w.add(ObjectType::Creature, "g", "g", w.module(), Vec3::ZERO);
        w.destroy(gone);
        for o in [gone, gone + 100, crate::scripting::value::OBJECT_INVALID] {
            assert!(
                call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(o), I(3)]).is_empty(),
                "{o}"
            );
        }
        assert_eq!(call(&mut w, c, GET_CREATURE_RACIAL_TYPE, &[O(c)]), [I(0)]);
    }

    /// IsImmortal, Engine_SetImmortal, IsPlot, SetPlot and SetObjectAlwaysVisible (DAOLib
    /// dev/script_commands/objects.md): a placeable's immortal int as stored, a creature's 0 or 1
    /// and 1 in a deathblow; the flags kept as 0 or 1; nothing for an area.
    #[test]
    fn immortal_plot_and_always_visible_flags() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(p), I(5)]);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(p)]), [I(5)]);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(5)]);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(1)]);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(0)]);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
        w.orders_mut(c).unwrap().current = Some(crate::game::commands::CommandData {
            kind: crate::game::commands::DEATHBLOW,
            ..Default::default()
        });
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(1)]);
        for o in [area, w.module()] {
            let before = w.object_records(o).unwrap();
            call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(o), I(1)]);
            call(&mut w, c, SET_PLOT, &[O(o), I(1)]);
            call(&mut w, c, SET_OBJECT_ALWAYS_VISIBLE, &[O(o), I(1)]);
            assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(o)]), [I(0)]);
            assert_eq!(call(&mut w, c, IS_PLOT, &[O(o)]), [I(0)]);
            assert_eq!(w.object_records(o).unwrap(), before);
        }
        call(&mut w, c, SET_PLOT, &[O(p), I(9)]);
        assert_eq!(call(&mut w, c, IS_PLOT, &[O(p)]), [I(1)]);
        call(&mut w, c, SET_OBJECT_ALWAYS_VISIBLE, &[O(p), I(9)]);
        assert_eq!(i32::from(w.model_state(p).unwrap().scene.always_visible), 1);
    }

    /// `CreaturePropertyDepletable::SetMinimumCurrent` (0x0079C490): only the minimum is stored (`FSTP [ECX + 0x78]` at
    /// 0x0079C494), so a current already below the new minimum of 1 stays below it; only a later set of the current is
    /// clamped up to it.
    #[test]
    fn set_minimum_current_0x0079c490_a_current_below_the_new_minimum_stays_until_set() {
        let mut w = World::default();
        let c = health_thirty_of_fifty(&mut w);
        assert_eq!(set_health_current(&mut w, c, 0.0), 0.0);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(1)]);
        assert_eq!(
            crate::world::properties::property_current(&w, c, crate::game::combat::HEALTH),
            0.0
        );
        assert_eq!(set_health_current(&mut w, c, 0.0), 1.0);
    }

    /// Runs Engine_SetImmortal with `args` as a script's ACTION does; whether the run failed.
    fn set_immortal_fails(w: &mut World, caller: u32, args: &[Value]) -> bool {
        use crate::scripting::machine::{Machine, Op, Script};
        let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: ENGINE_SET_IMMORTAL,
            args: args.len() as u8,
        });
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = caller;
        machine
            .run(&script, &mut crate::scripting::delivery::functions(w))
            .is_err()
    }

    /// The immortal int an object holds, 0 where none was stored.
    fn stored_immortal(w: &World, o: u32) -> i32 {
        w.standing(o).unwrap().protection.immortal
    }

    /// `ScriptCommand::SETIMMORTAL` (0x00659C50) pops the object first (0x00659C5D) and the int second (0x00659C7C), so the
    /// value goes to the object named by the first argument, not to the caller running the script.
    #[test]
    fn setimmortal_0x00659c50_pops_the_object_then_the_int() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(p), I(5)]);
        assert_eq!(stored_immortal(&w, p), 5);
        assert_eq!(stored_immortal(&w, c), 0);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
    }

    /// `ScriptCommand::SETIMMORTAL` (0x00659C50): on a found object that is not a creature, slot +0x16C (0x00659CAF) stores the
    /// int as given, so IsImmortal reads back exactly that value, not cut to 0 or 1.
    #[test]
    fn setimmortal_0x00659c50_an_object_stores_the_int_as_given() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        for kind in [ObjectType::Placeable, ObjectType::Item] {
            let o = w.add(kind, "o", "o", area, Vec3::ZERO);
            for v in [5, -3, 1] {
                call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(o), I(v)]);
                assert_eq!(stored_immortal(&w, o), v, "{v}");
                assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(o)]), [I(v)], "{v}");
            }
        }
    }

    /// `ScriptCommand::SETIMMORTAL` (0x00659C50) on a creature (slot +0x16C, 0x006AD130): a non-zero int makes it immortal
    /// (IsImmortal 1) and its Health's minimum 1, so a set of its current to 0 stops at 1; zero clears both, and the same set
    /// then takes it to 0.
    #[test]
    fn setimmortal_0x00659c50_a_creature_is_made_immortal_or_mortal() {
        let mut w = World::default();
        let c = health_thirty_of_fifty(&mut w);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(3)]);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(1)]);
        assert_eq!(set_health_current(&mut w, c, 0.0), 1.0);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(0)]);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
        assert_eq!(set_health_current(&mut w, c, 0.0), 0.0);
    }

    /// `ScriptCommand::SETIMMORTAL` (0x00659C50): an id `GetObjectById` (0x005D5BE0) does not find skips the call (`JZ` at
    /// 0x00659C99): the module, an area and the party keep no state, and an id naming nothing (destroyed, never made, the
    /// invalid id) changes no other object.
    #[test]
    fn setimmortal_0x00659c50_an_id_not_found_stores_nothing() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let party = w.add(ObjectType::Party, "party", "party", w.module(), Vec3::ZERO);
        for o in [w.module(), area, party] {
            let before = w.object_records(o).unwrap();
            call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(o), I(1)]);
            assert_eq!(w.object_records(o).unwrap(), before, "{o}");
        }
        let gone = w.add(ObjectType::Placeable, "g", "g", area, Vec3::ZERO);
        w.destroy(gone);
        for o in [gone, gone + 100, crate::scripting::value::OBJECT_INVALID] {
            assert!(call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(o), I(1)]).is_empty(), "{o}");
        }
        assert_eq!(stored_immortal(&w, c), 0);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
    }

    /// `ScriptCommand::SETIMMORTAL` (0x00659C50) returns 0 with nothing pushed (0x00659CB1), whether the object is found or
    /// not: the stack is left empty.
    #[test]
    fn setimmortal_0x00659c50_pushes_nothing() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        for o in [c, p, area, crate::scripting::value::OBJECT_INVALID] {
            assert!(call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(o), I(1)]).is_empty(), "{o}");
        }
    }

    /// `ScriptCommand::SETIMMORTAL` (0x00659C50): a failed pop of the object (0x00659C64) or of the int (0x00659C83) fails the
    /// command (-639, 0x00659C66) before anything is found, so nothing is stored.
    #[test]
    fn setimmortal_0x00659c50_a_failed_pop_fails_and_stores_nothing() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        assert!(set_immortal_fails(&mut w, c, &[I(1), I(1)]));
        assert!(set_immortal_fails(&mut w, c, &[O(p), Value::Float(1.0)]));
        assert!(set_immortal_fails(&mut w, c, &[O(c), Value::Float(1.0)]));
        assert_eq!(stored_immortal(&w, p), 0);
        assert_eq!(stored_immortal(&w, c), 0);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
    }

    /// `ScriptCommand::SETIMMORTAL` (0x00659C50): each call stores over the last, so 5 then 0 leaves a placeable 0, and a
    /// creature set 1 then 0 is mortal again.
    #[test]
    fn setimmortal_0x00659c50_a_later_call_replaces_the_earlier() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(p), I(5)]);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(p), I(0)]);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(p)]), [I(0)]);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(1)]);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(0)]);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
    }

    /// `CCCreature::ForScript_SetPlot` (0x006AD1A0): the flag `ScriptCommand::SETPLOT` (0x00659B70) hands it, the int != 0
    /// (SETNZ at 0x00659BC5), is stored (+0x2C4, 0x006AD1A5): IsPlot answers 1 after any non-zero int and 0 after 0.
    #[test]
    fn set_plot_0x006ad1a0_stores_the_flag() {
        let (mut w, c) = regenerating_creature();
        for (v, plot) in [(3, 1), (0, 0), (1, 1), (-2, 1), (0, 0)] {
            call(&mut w, c, SET_PLOT, &[O(c), I(v)]);
            assert_eq!(call(&mut w, c, IS_PLOT, &[O(c)]), [I(plot)], "{v}");
        }
    }

    /// `CCObject::ForScript_SetPlot` (0x00699FD0): the flag goes into the object's plot byte (+0x2C4), which IsPlot
    /// (0x00659B10) reads back: a placeable, a trigger and an item set plot answer 1.
    #[test]
    fn for_script_set_plot_is_read_back_by_is_plot() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        for kind in [ObjectType::Placeable, ObjectType::Trigger, ObjectType::Item] {
            let o = w.add(kind, "o", "o", area, Vec3::ZERO);
            assert_eq!(call(&mut w, c, IS_PLOT, &[O(o)]), [I(0)]);
            call(&mut w, c, SET_PLOT, &[O(o), I(1)]);
            assert_eq!(call(&mut w, c, IS_PLOT, &[O(o)]), [I(1)]);
        }
    }

    /// `CCObject::ForScript_SetPlot` (0x00699FD0) is a single byte store: setting 0 on a plot object makes IsPlot answer
    /// 0 again, and nothing else of the object changes.
    #[test]
    fn for_script_set_plot_replaces_the_flag_and_nothing_else() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        call(&mut w, c, SET_PLOT, &[O(p), I(1)]);
        // The records but the plot byte's own (the immortal word beside it asked on its own).
        let others = |w: &World| {
            let rest: Vec<_> = w
                .object_records(p)
                .unwrap()
                .into_iter()
                .filter(|(name, _)| *name != "protection")
                .collect();
            (rest, w.standing(p).unwrap().protection.immortal)
        };
        let before = others(&w);
        call(&mut w, c, SET_PLOT, &[O(p), I(0)]);
        assert_eq!(call(&mut w, c, IS_PLOT, &[O(p)]), [I(0)]);
        assert_eq!(others(&w), before);
        call(&mut w, c, SET_PLOT, &[O(p), I(1)]);
        assert_eq!(call(&mut w, c, IS_PLOT, &[O(p)]), [I(1)]);
    }

    /// SetPlot (0x00659B70) hands slot +0x164 the int != 0 (SETNZ at 0x00659BC5): on a placeable or an item any non-zero
    /// int, negative or large, stores 1, and 0 stores 0.
    #[test]
    fn set_plot_0x00659b70_takes_the_int_as_a_flag() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        for kind in [ObjectType::Placeable, ObjectType::Item] {
            let o = w.add(kind, "o", "o", area, Vec3::ZERO);
            for (v, plot) in [(7, 1), (0, 0), (-1, 1), (256, 1), (0, 0)] {
                call(&mut w, c, SET_PLOT, &[O(o), I(v)]);
                assert_eq!(w.standing(o).unwrap().protection.plot, plot != 0, "{v}");
                assert_eq!(call(&mut w, c, IS_PLOT, &[O(o)]), [I(plot)], "{v}");
            }
        }
    }

    /// SetPlot finds its object with `GetObjectById` (0x005D5BE0, null for the module, an area and the party; the JZ at
    /// 0x00659BB6): none of the three is set, its state left empty, and IsPlot answers 0.
    #[test]
    fn set_plot_0x00659b70_sets_nothing_on_the_module_an_area_or_the_party() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let party = w.add(ObjectType::Party, "party", "party", w.module(), Vec3::ZERO);
        for o in [w.module(), area, party] {
            let before = w.object_records(o).unwrap();
            call(&mut w, c, SET_PLOT, &[O(o), I(1)]);
            assert_eq!(w.object_records(o).unwrap(), before, "{o}");
            assert_eq!(call(&mut w, c, IS_PLOT, &[O(o)]), [I(0)], "{o}");
        }
    }

    /// IsPlot (0x00659B10, 0x00659B43): the plot byte as it stands, whoever set it: a template's Plot loaded into the state
    /// answers 1 without SetPlot, and an object with none answers 0.
    #[test]
    fn is_plot_0x00659b10_reads_the_objects_plot_byte() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let loaded = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.standing_mut(loaded).unwrap().protection.plot = true;
        let plain = w.add(ObjectType::Placeable, "q", "q", area, Vec3::ZERO);
        assert_eq!(call(&mut w, c, IS_PLOT, &[O(loaded)]), [I(1)]);
        assert_eq!(call(&mut w, c, IS_PLOT, &[O(plain)]), [I(0)]);
    }

    /// IsPlot (0x00659B10): a creature's plot byte is read as any object's, 1 set and 0 not, and only its own.
    #[test]
    fn is_plot_0x00659b10_reads_a_creatures_byte_too() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let other = w.add(ObjectType::Creature, "d", "d", area, Vec3::ZERO);
        assert_eq!(call(&mut w, c, IS_PLOT, &[O(c)]), [I(0)]);
        call(&mut w, c, SET_PLOT, &[O(c), I(1)]);
        assert_eq!(call(&mut w, c, IS_PLOT, &[O(c)]), [I(1)]);
        assert_eq!(call(&mut w, c, IS_PLOT, &[O(other)]), [I(0)], "another creature's byte");
    }

    /// IsPlot (0x00659B38, 0x00659B41): an id naming no object pushes 0: one never made, one destroyed, the invalid id.
    #[test]
    fn is_plot_0x00659b10_is_0_for_an_id_naming_nothing() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let gone = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        call(&mut w, c, SET_PLOT, &[O(gone), I(1)]);
        w.destroy(gone);
        for o in [gone, gone + 100, crate::scripting::value::OBJECT_INVALID] {
            assert_eq!(call(&mut w, c, IS_PLOT, &[O(o)]), [I(0)], "{o}");
        }
    }

    /// IsPlot finds its object with `GetObjectById` (0x005D5BE0, CALL at 0x00659B3A), null for the module, an area and the
    /// party: each pushes 0 even with a plot flag in its state.
    #[test]
    fn is_plot_0x00659b10_is_0_for_the_module_an_area_or_the_party() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let party = w.add(ObjectType::Party, "party", "party", w.module(), Vec3::ZERO);
        for o in [w.module(), area, party] {
            w.standing_mut(o).unwrap().protection.plot = true;
            assert_eq!(call(&mut w, c, IS_PLOT, &[O(o)]), [I(0)], "{o}");
        }
    }

    /// `CCObject::GetObjectInteractive` (0x0069A020) answers the object's interactive byte (+0x42C) as it stands: the
    /// constructor's 1 (0x00699670) on any object not yet set, a creature or a placeable alike, then what was last set.
    #[test]
    fn get_object_interactive_0x0069a020_answers_the_flag_last_set_default_1() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        for o in [c, p] {
            assert_eq!(call(&mut w, c, GET_OBJECT_INTERACTIVE, &[O(o)]), [I(1)]);
            call(&mut w, c, SET_OBJECT_INTERACTIVE, &[O(o), I(0)]);
            assert_eq!(call(&mut w, c, GET_OBJECT_INTERACTIVE, &[O(o)]), [I(0)]);
            call(&mut w, c, SET_OBJECT_INTERACTIVE, &[O(o), I(1)]);
            assert_eq!(call(&mut w, c, GET_OBJECT_INTERACTIVE, &[O(o)]), [I(1)]);
        }
        // Setting one object's flag leaves another's at its own.
        call(&mut w, c, SET_OBJECT_INTERACTIVE, &[O(p), I(0)]);
        assert_eq!(call(&mut w, c, GET_OBJECT_INTERACTIVE, &[O(c)]), [I(1)]);
    }

    /// `ScriptCommand::SetObjectProperty` (0x0066BE50), case 0x2A4: the byte is whether the int is not 0 (`SETNZ` at
    /// 0x0066C172), so any non-zero reads back as 1.
    #[test]
    fn set_object_property_0x0066be50_set_object_interactive_stores_a_flag() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        call(&mut w, p, SET_OBJECT_INTERACTIVE, &[O(p), I(5)]);
        assert_eq!(call(&mut w, p, GET_OBJECT_INTERACTIVE, &[O(p)]), [I(1)]);
        call(&mut w, p, SET_OBJECT_INTERACTIVE, &[O(p), I(-3)]);
        assert!(w.standing(p).unwrap().interaction.interactive);
    }

    /// An id `GetObjectById` (0x005D5BE0, `JZ` at 0x0066BEA9) does not answer, an area, the module or the party, is
    /// given nothing by any case.
    #[test]
    fn set_object_property_0x0066be50_an_area_the_module_or_the_party_is_set_nothing() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        for o in [area, w.module(), w.party()] {
            call(&mut w, c, SET_OBJECT_INTERACTIVE, &[O(o), I(0)]);
            call(&mut w, c, SET_CREATURE_CAN_BE_TRACKED, &[O(o), I(0)]);
            let held = |key: &str| w.object_field(o, key).and_then(|v| v.word());
            assert_eq!(held("interaction.interactive"), Some(1), "{o}");
            assert_eq!(held("creature.concealment.trackable"), None, "{o}");
        }
    }

    /// `CCObject::SetObjectInteractive` (0x0069BA70): after the byte, a living creature's slot 0x94
    /// (`ShouldShowInteractiveEffect` 0x006BA840: dead, interactive and with loot) answers no, so its innate type 2 effects
    /// are removed (0x0069B830 at 0x0069BA96), even when it is made interactive.
    #[test]
    fn set_object_interactive_0x0069ba70_strips_the_sparkle_where_none_is_shown() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        crate::test_support::set_health(&mut w, c, 10.0);
        w.set_money(c, 10);
        for on in [1, 0] {
            *w.effects_mut(c).unwrap() = vec![crate::game::effects::EffectData {
                id: 1,
                kind: crate::game::effects::shimmer::TYPE_INTERACTIVE_MARKER,
                duration_type: crate::game::effects::DURATION_INNATE,
                ..Default::default()
            }]
            .into();
            call(&mut w, c, SET_OBJECT_INTERACTIVE, &[O(c), I(on)]);
            assert!(w.effects(c).unwrap().iter().all(|e| e.invalid), "{on}");
        }
    }

    /// A dead creature with loot shows the sparkle while interactive: made interactive it is given one innate type 2 effect
    /// (`AddInteractiveEffect` 0x0069B900 at 0x0069BA8D), made not interactive it loses it.
    #[test]
    fn set_object_interactive_0x0069ba70_adds_the_sparkle_to_a_lootable_corpse() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        crate::test_support::set_health(&mut w, c, 0.0);
        w.set_money(c, 10);
        let sparkles = |w: &World| {
            w.effects(c)
                .unwrap()
                .iter()
                .filter(|e| {
                    e.kind == crate::game::effects::shimmer::TYPE_INTERACTIVE_MARKER
                        && e.duration_type == crate::game::effects::DURATION_INNATE
                        && !e.invalid
                })
                .count()
        };
        call(&mut w, c, SET_OBJECT_INTERACTIVE, &[O(c), I(1)]);
        assert_eq!(sparkles(&w), 1);
        call(&mut w, c, SET_OBJECT_INTERACTIVE, &[O(c), I(0)]);
        assert_eq!(sparkles(&w), 0);
    }

    /// `GetPackageAI` (0x00661490): one object popped (0x0066149F) and one int pushed (0x006614D3) whatever the object
    /// is, so the cell under its argument stays where it was, under the answer.
    #[test]
    fn getpackageai_0x00661490_pops_one_object_and_pushes_one_int() {
        let (mut w, area) = crate::test_support::world();
        let hero = w.hero();
        let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .profile
            .package_ai = 9;
        let door = w.add(ObjectType::Placeable, "d", "d", area, Vec3::ZERO);
        for (o, answer) in [(c, 9), (door, 0), (crate::scripting::value::OBJECT_INVALID, 0)] {
            let stack = crate::test_support::call_counted(
                &mut w,
                hero,
                crate::scripting::commands::names::GET_PACKAGE_AI,
                &[O(o), I(77)],
                1,
            );
            assert_eq!(stack, [I(77), I(answer)], "{o}");
        }
    }

    /// `GetCombatantType` (0x00664640): one object popped (0x00664657) and one int pushed (0x0066468B) whatever the object
    /// is, so the cell under its argument stays where it was, under the answer.
    #[test]
    fn getcombatanttype_0x00664640_pops_one_object_and_pushes_one_int() {
        let (mut w, area) = crate::test_support::world();
        let hero = w.hero();
        let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .profile
            .combatant = 1;
        let door = w.add(ObjectType::Placeable, "d", "d", area, Vec3::ZERO);
        for (o, answer) in [(c, 1), (door, 0), (crate::scripting::value::OBJECT_INVALID, 0)] {
            let stack = crate::test_support::call_counted(
                &mut w,
                hero,
                crate::scripting::commands::names::GET_COMBATANT_TYPE,
                &[O(o), I(77)],
                1,
            );
            assert_eq!(stack, [I(77), I(answer)], "{o}");
        }
    }

    #[test]
    fn stealth_tracking_and_rank_are_a_creatures_alone() {
        // The shared getter answers 0 and the setter does nothing for a placeable (Party.md,
        // spells_combat.md); a creature's are kept as given, raw.
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        assert_eq!(call(&mut w, c, GET_CREATURE_CAN_BE_TRACKED, &[O(p)]), [I(0)]);
        for (set, get) in [(758, 759), (764, 765)] {
            call(&mut w, c, set, &[O(p), I(3)]);
            assert_eq!(call(&mut w, c, get, &[O(p)]), [I(0)]);
            call(&mut w, c, set, &[O(c), I(3)]);
            assert_eq!(call(&mut w, c, get, &[O(c)]), [I(3)]);
        }
        call(&mut w, c, SET_CREATURE_RANK, &[O(p), I(4)]);
        assert!(w.creature(p).is_none_or(|c| c.profile.rank == 0));
        call(&mut w, c, SET_CREATURE_RANK, &[O(c), I(4)]);
        assert_eq!(call(&mut w, c, GET_CREATURE_RANK, &[O(c)]), [I(4)]);
        // SetGroupId writes any object's group.
        call(&mut w, c, SET_GROUP_ID, &[O(p), I(5)]);
        assert_eq!(call(&mut w, c, GET_GROUP_ID, &[O(p)]), [I(5)]);
    }

    /// SetCreatureRank (0x00664520): a creature's rank attribute (+0x4B0) takes the int as given through its setter (slot
    /// +0x54, CALL at 0x00664588), no flag and no clamp; GetCreatureRank (0x0066BB30) reads it back.
    #[test]
    fn setcreaturerank_0x00664520_stores_the_int_raw_on_a_creature() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        for v in [0, 1, 2, 5, -3, 1000] {
            call(&mut w, c, SET_CREATURE_RANK, &[O(c), I(v)]);
            assert_eq!(call(&mut w, c, GET_CREATURE_RANK, &[O(c)]), [I(v)], "{v}");
            assert_eq!(crate::test_support::creature_data(w.get(c).unwrap()).profile.rank, v);
        }
    }

    /// GetCreatureRank (0x0066BB30): a creature's rank attribute (+0x4B0, read at 0x0066BB74) is pushed as it stands
    /// (`MOV ESI, EAX` at 0x0066BB79, `PUSH ESI` at 0x0066BB81), whoever wrote it and with no clamp: one int, and the
    /// attribute is left as it was.
    #[test]
    fn getcreaturerank_0x0066bb30_answers_a_creatures_rank_as_stored() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let other = w.add(ObjectType::Creature, "d", "d", w.module(), Vec3::ZERO);
        crate::test_support::creature_data_mut(w.get_mut(other).unwrap())
            .profile
            .rank = 2;
        for v in [3, 0, -7, 1000] {
            crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
                .profile
                .rank = v;
            assert_eq!(call(&mut w, other, GET_CREATURE_RANK, &[O(c)]), [I(v)], "{v}");
            assert_eq!(crate::test_support::creature_data(w.get(c).unwrap()).profile.rank, v);
        }
        // The object popped is the one read, not the caller.
        assert_eq!(call(&mut w, c, GET_CREATURE_RANK, &[O(other)]), [I(2)]);
    }

    /// GetCreatureRank (0x0066BB30): a creature whose rank was never set answers 0, and the answer is one int.
    #[test]
    fn getcreaturerank_0x0066bb30_is_0_for_a_creature_never_ranked() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        assert_eq!(call(&mut w, c, GET_CREATURE_RANK, &[O(c)]), [I(0)]);
    }

    /// GetCreatureRank (0x0066BB30): `GetCreatureById` (CALL 0x005D58C0 at 0x0066BB65) answers null for anything not a
    /// creature, and the `JZ` at 0x0066BB6C pushes the 0 ESI holds (0x0066BB45): a placeable or an item holding a rank
    /// answers 0, not it.
    #[test]
    fn getcreaturerank_0x0066bb30_is_0_for_a_non_creature_holding_a_rank() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        for kind in [ObjectType::Placeable, ObjectType::Item] {
            let o = w.add(kind, "o", "o", w.module(), Vec3::ZERO);
            assert_eq!(call(&mut w, c, GET_CREATURE_RANK, &[O(o)]), [I(0)], "{kind:?}");
        }
    }

    /// GetCreatureRank (0x0066BB30): an id naming no object is no creature (`JZ` at 0x0066BB6C): 0 is pushed.
    #[test]
    fn getcreaturerank_0x0066bb30_is_0_for_an_id_naming_nothing() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let none = c + 1000;
        assert!(w.get(none).is_none());
        assert_eq!(call(&mut w, c, GET_CREATURE_RANK, &[O(none)]), [I(0)]);
    }

    /// SetCreatureRank (0x00664520): each call writes the attribute again, the last value kept.
    #[test]
    fn setcreaturerank_0x00664520_a_later_call_replaces_the_rank() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        call(&mut w, c, SET_CREATURE_RANK, &[O(c), I(4)]);
        call(&mut w, c, SET_CREATURE_RANK, &[O(c), I(2)]);
        assert_eq!(call(&mut w, c, GET_CREATURE_RANK, &[O(c)]), [I(2)]);
        call(&mut w, c, SET_CREATURE_RANK, &[O(c), I(0)]);
        assert_eq!(call(&mut w, c, GET_CREATURE_RANK, &[O(c)]), [I(0)]);
    }

    /// SetCreatureRank (0x00664520): `GetCreatureById` (0x005D58C0) answers null for anything not a creature, and the `JZ`
    /// at 0x00664576 writes nothing; GetCreatureRank answers 0 for it.
    #[test]
    fn setcreaturerank_0x00664520_writes_nothing_on_a_non_creature() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let mut others: Vec<u32> = [ObjectType::Placeable, ObjectType::Item, ObjectType::Trigger]
            .into_iter()
            .map(|k| w.add(k, "o", "o", area, Vec3::ZERO))
            .collect();
        others.extend([area, w.module()]);
        for o in others {
            call(&mut w, c, SET_CREATURE_RANK, &[O(o), I(4)]);
            assert!(w.creature(o).is_none_or(|c| c.profile.rank == 0), "{o}");
            assert_eq!(call(&mut w, c, GET_CREATURE_RANK, &[O(o)]), [I(0)], "{o}");
        }
    }

    /// ShowAsAllyOnMap (0x006665C0) pops the object (0x006665D5) and then the int (0x0066660E), pushes nothing, and leaves
    /// what is under them; the flag goes on the object named, not the caller.
    #[test]
    fn showasallyonmap_0x006665c0_pops_object_then_int_and_pushes_nothing() {
        let mut w = World::default();
        let hero = w.hero();
        let d = w.add(ObjectType::Creature, "d", "d", w.module(), Vec3::ZERO);
        let stack = crate::test_support::call_counted(
            &mut w,
            hero,
            crate::scripting::commands::names::SHOW_AS_ALLY_ON_MAP,
            &[O(d), I(1), I(77)],
            2,
        );
        assert_eq!(stack, [I(77)]);
        assert!(
            crate::test_support::creature_data(w.get(d).unwrap())
                .ally_marker
                .show_as_ally_on_map
        );
        assert!(
            !crate::test_support::creature_data(w.get(hero).unwrap())
                .ally_marker
                .show_as_ally_on_map
        );
    }

    /// `SetCombatState` (0x0065DD60, command 525) and `GetCombatState` (0x0065DDD0, 526): GetCreatureById answers null for a
    /// placeable (0x0065DDB6, 0x0065DE0C), so nothing is stored and the getter answers 0.
    #[test]
    fn set_get_combat_state_0x0065dd60_leave_a_non_creature_alone() {
        use crate::scripting::commands::names::{GET_COMBAT_STATE, SET_COMBAT_STATE};
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, creature, world};
        use crate::world::state::object::ObjectType;
        let (mut w, area) = world();
        let hero = w.hero();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        call(&mut w, hero, SET_COMBAT_STATE, &[O(p), I(1)]);
        assert!(w.creature(p).is_none_or(|c| c.combat.state().is_out()));
        assert_eq!(call(&mut w, hero, GET_COMBAT_STATE, &[O(p)]), [I(0)]);
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        call(&mut w, hero, SET_COMBAT_STATE, &[O(c), I(1)]);
        assert_eq!(call(&mut w, hero, GET_COMBAT_STATE, &[O(c)]), [I(1)]);
    }

    /// `SetCombatState` (0x006AE0A0) returns at once for the value held (`JZ` at 0x006AE0B0): no `UpdateAILevel`, so a level
    /// the state does not choose stays; nor an enter or a leave.
    #[test]
    fn set_combat_state_0x006ae0a0_runs_nothing_for_the_value_held() {
        use crate::scripting::commands::names::{GET_COMBAT_STATE, SET_COMBAT_STATE};
        let mut w = World::default();
        let hero = w.hero();
        let c = creature_elsewhere(&mut w);
        w.activity_mut(c).unwrap().ai_level.level = 3;
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .combat
            .set_attack_target(Some(7));
        // The state a creature starts with is 0.
        call(&mut w, hero, SET_COMBAT_STATE, &[O(c), I(0)]);
        assert_eq!(call(&mut w, hero, GET_COMBAT_STATE, &[O(c)]), [I(0)]);
        assert_eq!(crate::ai::ai_level::ai_level(&w, c), 3);
        assert_eq!(
            crate::test_support::creature_data(w.get(c).unwrap())
                .combat
                .attack_target(),
            Some(7)
        );
        assert!(w.combat_body.is_empty());
    }

    /// SetCombatState (0x0065DD60) hands the int to `CCCreature::SetCombatState` (CALL 0x006AE0A0 at 0x0065DDBF) as given:
    /// GetCombatState answers it raw.
    #[test]
    fn set_combat_state_0x0065dd60_stores_the_int_raw() {
        use crate::scripting::commands::names::{GET_COMBAT_STATE, SET_COMBAT_STATE};
        let mut w = World::default();
        let hero = w.hero();
        let c = creature_elsewhere(&mut w);
        for v in [5, -3, 1, 0] {
            call(&mut w, hero, SET_COMBAT_STATE, &[O(c), I(v)]);
            assert_eq!(call(&mut w, hero, GET_COMBAT_STATE, &[O(c)]), [I(v)]);
        }
    }

    /// GetCombatState (0x0065DDD0): a creature's combat word (`[[+0xC60]]`, read at 0x0065DE14) as SetCombatState stored
    /// it, raw.
    #[test]
    fn get_combat_state_0x0065ddd0_answers_the_state_stored_raw() {
        use crate::scripting::commands::names::{GET_COMBAT_STATE, SET_COMBAT_STATE};
        let mut w = World::default();
        let hero = w.hero();
        let c = creature_elsewhere(&mut w);
        call(&mut w, hero, SET_COMBAT_STATE, &[O(c), I(-9)]);
        assert_eq!(call(&mut w, hero, GET_COMBAT_STATE, &[O(c)]), [I(-9)]);
        call(&mut w, hero, SET_COMBAT_STATE, &[O(c), I(2)]);
        assert_eq!(call(&mut w, hero, GET_COMBAT_STATE, &[O(c)]), [I(2)]);
    }

    /// GetCombatState (0x0065DDD0): a creature never given a combat state answers 0.
    #[test]
    fn get_combat_state_0x0065ddd0_is_zero_for_a_creature_never_set() {
        use crate::scripting::commands::names::GET_COMBAT_STATE;
        let mut w = World::default();
        let hero = w.hero();
        let c = creature_elsewhere(&mut w);
        assert_eq!(call(&mut w, hero, GET_COMBAT_STATE, &[O(c)]), [I(0)]);
    }

    /// GetCombatState (0x0065DDD0) finds its object with GetCreatureById (CALL 0x005D58C0): a placeable or an area answers
    /// 0 (`JZ` at 0x0065DE0C keeps `XOR ESI, ESI` at 0x0065DDDD), whatever it holds.
    #[test]
    fn get_combat_state_0x0065ddd0_is_zero_for_a_non_creature() {
        use crate::scripting::commands::names::GET_COMBAT_STATE;
        let mut w = World::default();
        let hero = w.hero();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        assert_eq!(call(&mut w, hero, GET_COMBAT_STATE, &[O(p)]), [I(0)]);
        assert_eq!(call(&mut w, hero, GET_COMBAT_STATE, &[O(area)]), [I(0)]);
    }

    /// GetCombatState (0x0065DDD0): an id naming nothing answers 0 (`JZ` at 0x0065DE0C).
    #[test]
    fn get_combat_state_0x0065ddd0_is_zero_for_no_object() {
        use crate::scripting::commands::names::{GET_COMBAT_STATE, SET_COMBAT_STATE};
        let mut w = World::default();
        let hero = w.hero();
        let gone = creature_elsewhere(&mut w);
        call(&mut w, hero, SET_COMBAT_STATE, &[O(gone), I(1)]);
        w.destroy(gone);
        assert_eq!(call(&mut w, hero, GET_COMBAT_STATE, &[O(gone)]), [I(0)]);
    }

    /// GetCombatState (0x0065DDD0) pops the object and pushes one int (StackPushInteger at 0x0065DE1D).
    #[test]
    fn get_combat_state_0x0065ddd0_pushes_one_int() {
        use crate::scripting::commands::names::{GET_COMBAT_STATE, SET_COMBAT_STATE};
        let mut w = World::default();
        let hero = w.hero();
        let c = creature_elsewhere(&mut w);
        call(&mut w, hero, SET_COMBAT_STATE, &[O(c), I(1)]);
        let stack = call(&mut w, hero, GET_COMBAT_STATE, &[O(c)]);
        assert_eq!(stack.len(), 1);
        assert_eq!(stack[0], I(1));
    }

    /// SetCombatState (0x0065DD60) pops the object, then the int, and pushes nothing (returns 0 at 0x0065DDC4).
    #[test]
    fn set_combat_state_0x0065dd60_pushes_nothing() {
        use crate::scripting::commands::names::{GET_COMBAT_STATE, SET_COMBAT_STATE};
        let mut w = World::default();
        let hero = w.hero();
        let c = creature_elsewhere(&mut w);
        assert!(call(&mut w, hero, SET_COMBAT_STATE, &[O(c), I(1)]).is_empty());
        assert_eq!(call(&mut w, hero, GET_COMBAT_STATE, &[O(c)]), [I(1)]);
    }

    /// `GetCreatureTreasureCategory` (0x0065F430, command 315): a creature answers the category it holds (+0xBD0, read at
    /// 0x0065F466).
    #[test]
    fn get_creature_treasure_category_0x0065f430_a_creature_answers_its_category() {
        use crate::scripting::commands::names::GET_CREATURE_TREASURE_CATEGORY;
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, creature, world};
        let (mut w, area) = world();
        let hero = w.hero();
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .profile
            .treasure_category = 7;
        assert_eq!(call(&mut w, hero, GET_CREATURE_TREASURE_CATEGORY, &[O(c)]), [I(7)]);
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .profile
            .treasure_category = 12;
        assert_eq!(call(&mut w, hero, GET_CREATURE_TREASURE_CATEGORY, &[O(c)]), [I(12)]);
    }

    /// `GetCreatureTreasureCategory` (0x0065F430): `GetCreatureById` answers null for any other kind, and the `JZ` at
    /// 0x0065F464 pushes the 0 it starts with (0x0065F43D), whatever category the object holds.
    #[test]
    fn get_creature_treasure_category_0x0065f430_answers_0_for_a_non_creature() {
        use crate::scripting::commands::names::GET_CREATURE_TREASURE_CATEGORY;
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, world};
        use crate::world::state::object::ObjectType;
        let (mut w, area) = world();
        let hero = w.hero();
        for kind in [ObjectType::Placeable, ObjectType::Item, ObjectType::Trigger] {
            let o = w.add(kind, "o", "o", area, Vec3::ZERO);
            assert_eq!(
                call(&mut w, hero, GET_CREATURE_TREASURE_CATEGORY, &[O(o)]),
                [I(0)],
                "{kind:?}"
            );
        }
        assert_eq!(call(&mut w, hero, GET_CREATURE_TREASURE_CATEGORY, &[O(area)]), [I(0)]);
    }

    /// `GetCreatureTreasureCategory` (0x0065F430): an id naming nothing (destroyed, never made, the invalid id) answers 0
    /// (`JZ` at 0x0065F464).
    #[test]
    fn get_creature_treasure_category_0x0065f430_an_id_naming_nothing_answers_0() {
        use crate::scripting::commands::names::GET_CREATURE_TREASURE_CATEGORY;
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, creature, world};
        let (mut w, area) = world();
        let hero = w.hero();
        let gone = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        crate::test_support::creature_data_mut(w.get_mut(gone).unwrap())
            .profile
            .treasure_category = 7;
        w.destroy(gone);
        for o in [gone, gone + 100, crate::scripting::value::OBJECT_INVALID] {
            assert_eq!(
                call(&mut w, hero, GET_CREATURE_TREASURE_CATEGORY, &[O(o)]),
                [I(0)],
                "{o}"
            );
        }
    }

    /// `GetCreatureTreasureCategory` (0x0065F430): a creature given no category answers 0.
    #[test]
    fn get_creature_treasure_category_0x0065f430_a_creature_without_one_answers_0() {
        use crate::scripting::commands::names::GET_CREATURE_TREASURE_CATEGORY;
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, creature, world};
        let (mut w, area) = world();
        let hero = w.hero();
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .profile
            .treasure_category = 0;
        assert_eq!(call(&mut w, hero, GET_CREATURE_TREASURE_CATEGORY, &[O(c)]), [I(0)]);
    }

    /// `CCCreature::GetGender` (0x006A3650): a creature's gender is the one stored on its appearance (the record's byte
    /// +0x50, 0x006A3656), answered as stored; `GetCreatureGender` (0x0065A400) reads it.
    #[test]
    fn get_gender_0x006a3650_answers_the_stored_gender() {
        use crate::gui::portrait::GENDER_FEMALE;
        use crate::scripting::commands::names::GET_CREATURE_GENDER;
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, creature, world};
        let (mut w, area) = world();
        let hero = w.hero();
        let woman = creature(&mut w, area, 0, Vec3::ZERO);
        crate::test_support::creature_data_mut(w.get_mut(woman).unwrap())
            .identity
            .gender = GENDER_FEMALE;
        let man = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        crate::test_support::creature_data_mut(w.get_mut(man).unwrap())
            .identity
            .gender = 1;
        assert_eq!(call(&mut w, hero, GET_CREATURE_GENDER, &[O(woman)]), [I(GENDER_FEMALE)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_GENDER, &[O(man)]), [I(1)]);
    }

    /// `CCCreature::GetGender` (0x006A3650) answers a gender set later: `SetCreatureGender` (0x0065A470) stores it on the
    /// appearance (CAppearance::SetGender, called at 0x0065A52F) and the getter reads the new value.
    #[test]
    fn get_gender_0x006a3650_follows_set_creature_gender() {
        use crate::gui::portrait::GENDER_FEMALE;
        use crate::scripting::commands::names::{GET_CREATURE_GENDER, SET_CREATURE_GENDER};
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, creature, world};
        let (mut w, area) = world();
        let hero = w.hero();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .identity
            .gender = 1;
        call(&mut w, hero, SET_CREATURE_GENDER, &[O(c), I(GENDER_FEMALE)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_GENDER, &[O(c)]), [I(GENDER_FEMALE)]);
        call(&mut w, hero, SET_CREATURE_GENDER, &[O(c), I(1)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_GENDER, &[O(c)]), [I(1)]);
    }
}
