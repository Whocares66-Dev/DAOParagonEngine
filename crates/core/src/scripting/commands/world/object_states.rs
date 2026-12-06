//! The script commands' handlers of an object's own states (its group, team, combat state, rank, plot and immortal
//! flags, AI level, gender and race), each a slot of the exe's `CVirtualMachineCommands` table.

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
        // The object found by `GetObjectById` (CALL 0x005D5BE0 at 0x00659E0B): an area, the module or the party is
        // none, and so is an id not there; the answer then stays -1 (`OR ESI, -1` at 0x00659E08, `JZ` at 0x00659E12).
        // Any other object answers the level its `CCObject` holds at +0x2B0 (0x00659E14), a placeable's, a trigger's or
        // an area of effect's as well as a creature's (`ai_level`).
        let v = if self.game.world.object(o).is_some() {
            ai_level::ai_level(self.game.world, o)
        } else {
            -1
        };
        m.push(Value::Int(v));
        Ok(())
    }

    pub(crate) fn set_ai_level(&mut self, m: &mut Machine) -> Result<(), String> {
        let o = m.pop_object()?;
        let v = m.pop_int()?;
        // SETAILEVEL (0x00659E40) finds its object with `GetObjectById` (CALL 0x005D5BE0 at 0x00659E80): any class but
        // an area, the module or the party, which `set_ai_level` tests.
        ai_level::set_ai_level(self.game.world, o, v);
        Ok(())
    }

    pub(crate) fn set_object_interactive_command(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // SetObjectInteractive (case 0x2A4 of `ScriptCommand::SetObjectProperty` 0x0066BE50, 0x0066C163): any object
        // `GetObjectById` (0x005D5BE0, `JZ` at 0x0066BEA9) finds, an area, the module and the party none, given whether
        // the int is not 0 (`SETNZ` at 0x0066C172) through `CCObject::SetObjectInteractive` (CALL 0x0069BA70 at
        // 0x0066C176).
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
            Some(x) if x.kind == ObjectType::Creature => appearance::gender(self.game.world.creature(o)),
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
        let v = self.game.world.object_standing(o).map_or(-1, |s| s.allegiance.team);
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
    /// (0x005D5BE0) finds the object and its area (slot 0xA0) is found (`JZ` at 0x0065BC94: with none, no removal, no
    /// add and no store): the object is taken out of its area's team and put at the end of the new team's list
    /// (`CCArea::RemoveObjectFromTeam` 0x00687A50, `AddObjectToTeam` 0x00687980, the CALL at 0x0065BCAD), which GetTeam
    /// lists in that order. It writes the current team (+0x3C4) and not the original (+0x3C8), which a pooled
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
        if self.game.world.get(o).is_none() {
            return Ok(());
        }
        let held = appearance::gender(self.game.world.creature(o));
        let Some(c) = self.game.world.creature_mut(o) else {
            return Ok(());
        };
        if held == v {
            return Ok(());
        }
        let stored = appearance::set_gender(v);
        c.identity.gender = stored;
        // CALL 0x006C1400 at 0x0065A562
        crate::game::items::equipment::set_appearance(&mut self.game, o, held != stored);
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
        let loading = self.game.world.game_mode_controller().mode() == GameMode::Loading;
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
        let tables = self.game.tables();
        set_is_statue(self.game.world, tables, o, v != 0);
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
            x.allegiance.set_reaction_override(v);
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
    use super::super::locations::tests::{BENEATH, over};
    use crate::math::Vec3;
    use crate::scripting::commands::names::{
        ENGINE_SET_IMMORTAL, GET_ACTIVE_WEAPON_SET, GET_AI_LEVEL, GET_COMBAT_STATE, GET_COMBATANT_TYPE,
        GET_CREATURE_CAN_BE_TRACKED, GET_CREATURE_GENDER, GET_CREATURE_RACIAL_TYPE, GET_CREATURE_RANK,
        GET_CREATURE_TREASURE_CATEGORY, GET_GROUP_ID, GET_OBJECT_INTERACTIVE, GET_PACKAGE_AI, GET_STEALTH_ENABLED,
        GET_TEAM_ID, IS_IMMORTAL, IS_PLOT, SET_COMBAT_STATE, SET_CREATURE_CAN_BE_TRACKED, SET_CREATURE_GENDER,
        SET_CREATURE_PROPERTY, SET_CREATURE_RACIAL_TYPE, SET_CREATURE_RANK, SET_GROUP_ID, SET_OBJECT_ALWAYS_VISIBLE,
        SET_OBJECT_INTERACTIVE, SET_PLOT, SET_STEALTH_ENABLED, SET_TEAM_ID, SHOW_AS_ALLY_ON_MAP, SWITCH_WEAPON_SET,
    };
    use crate::scripting::commands::world::creature_tests_support::tests::{
        creature_elsewhere, regenerating_creature, team, team_world,
    };
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
    use crate::test_support::{call, creature, world};
    use crate::world::World;
    use crate::world::creature::tests_support::{health_thirty_of_fifty, set_health_current};
    use crate::world::state::object::ObjectType;

    /// A getter's answer for `o`, run by the hero above [`BENEATH`]: one int pushed, the stack below kept.
    fn answer(w: &mut World, getter: u16, o: u32) -> i32 {
        match over(w, getter, 1, &[O(o)]).as_deref() {
            Some(&[I(BENEATH), I(v)]) => v,
            other => panic!("getter {getter} of {o}: {other:?}"),
        }
    }

    /// A getter that finds its object with `GetCreatureById` (0x005D58C0, null for any other kind and for an id naming
    /// nothing): its command, its creature's field written, the answer it starts with and pushes for anything else, and
    /// what a creature never written answers, where a test reads it.
    type CreatureGetter = (u16, fn(&mut World, u32, i32), i32, Option<i32>);

    /// Each getter pops one object and pushes one int whatever the object is, the cell under its argument staying under
    /// the answer; a creature answers its field as written, raw, 0 written too (a creature holding a treasure category
    /// of 0 answers 0), and anything else, the module, an area, a placeable, an item or a trigger, a creature destroyed
    /// after its field was written, an id never made and OBJECT_INVALID, answers the getter's start.
    #[test]
    fn creature_getters_answer_a_creatures_field_and_their_start_for_anything_else() {
        let getters: [CreatureGetter; 9] = [
            // GetActiveWeaponSet (0x0065CD20): the equipment's active set (`ForScript_GetActiveWeaponSet` 0x00797410,
            // +0x10); 0, the start (`XOR EDI, EDI` at 0x0065CD2D), past the `JZ` at 0x0065CD54; pushed at 0x0065CD80.
            (
                GET_ACTIVE_WEAPON_SET,
                |w, c, v| w.creature_data_mut(c).gear.active_weapon_set = v,
                0,
                Some(0),
            ),
            // GetCreatureRank (0x0066BB30): the rank attribute (+0x4B0, read at 0x0066BB74) as it stands (`MOV ESI,
            // EAX` at 0x0066BB79, `PUSH ESI` at 0x0066BB81), no clamp; the 0 ESI holds (0x0066BB45) past the `JZ` at
            // 0x0066BB6C after `GetCreatureById` (CALL 0x005D58C0 at 0x0066BB65).
            (
                GET_CREATURE_RANK,
                |w, c, v| w.creature_data_mut(c).profile.rank = v,
                0,
                Some(0),
            ),
            // GetCombatState (0x0065DDD0): the combat word (`[[+0xC60]]`, read at 0x0065DE14) as SetCombatState stored
            // it; 0 (`XOR ESI, ESI` at 0x0065DDDD) past the `JZ` at 0x0065DE0C; pushed at 0x0065DE1D.
            (
                GET_COMBAT_STATE,
                |w, c, v| {
                    let hero = w.hero();
                    call(w, hero, SET_COMBAT_STATE, &[O(c), I(v)]);
                },
                0,
                Some(0),
            ),
            // GetCreatureTreasureCategory (0x0065F430, command 315): +0xBD0, read at 0x0065F466; 0 (0x0065F43D) past
            // the `JZ` at 0x0065F464.
            (
                GET_CREATURE_TREASURE_CATEGORY,
                |w, c, v| w.creature_data_mut(c).profile.treasure_category = v,
                0,
                None,
            ),
            // GetPackageAI (0x00661490): +0x7EC; popped at 0x0066149F, pushed at 0x006614D3.
            (
                GET_PACKAGE_AI,
                |w, c, v| w.creature_data_mut(c).profile.package_ai = v,
                0,
                None,
            ),
            // GetCombatantType (0x00664640): +0xBD4; popped at 0x00664657, pushed at 0x0066468B.
            (
                GET_COMBATANT_TYPE,
                |w, c, v| w.creature_data_mut(c).profile.combatant = v,
                0,
                None,
            ),
            // GetCreatureRacialType (0x0065A590): the answer starts at -1 (`OR ESI,-1` at 0x0065A59D) and only a
            // creature (slot +0x10 at 0x0065A5CE non-null) replaces it; an id `GetGameObjectById` (0x005D5840) does not
            // find goes straight to the push (`JZ` at 0x0065A5C5, the push at 0x0065A5E4).
            (
                GET_CREATURE_RACIAL_TYPE,
                |w, c, v| w.creature_data_mut(c).identity.race = v,
                -1,
                Some(0),
            ),
            // GetStealthEnabled and GetCreatureCanBeTracked (cases 0x2F7 and 0x2FD of
            // `ScriptCommand::GetObjectProperty` 0x00668A20), which starts its answer at 0 and reads a creature's alone
            // (the `JZ` at 0x00668A8E to the push); the trackable word 1 until a script says otherwise.
            (
                GET_STEALTH_ENABLED,
                |w, c, v| w.creature_data_mut(c).concealment.stealth_mode = v,
                0,
                None,
            ),
            (
                GET_CREATURE_CAN_BE_TRACKED,
                |w, c, v| w.creature_data_mut(c).concealment.trackable = v,
                0,
                Some(1),
            ),
        ];
        for (getter, write, start, fresh) in getters {
            let (mut w, area) = world();
            let c = creature_elsewhere(&mut w);
            let never = creature_elsewhere(&mut w);
            let gone = creature_elsewhere(&mut w);
            for v in [7, -3, 1000, 0] {
                write(&mut w, c, v);
                assert_eq!(answer(&mut w, getter, c), v, "getter {getter}");
            }
            if let Some(fresh) = fresh {
                assert_eq!(answer(&mut w, getter, never), fresh, "getter {getter}");
            }
            write(&mut w, gone, 7);
            w.destroy(gone);
            let mut others = vec![w.module(), area, gone, gone + 100, OBJECT_INVALID];
            for kind in [ObjectType::Placeable, ObjectType::Item, ObjectType::Trigger] {
                others.push(w.add(kind, "o", "o", area, Vec3::ZERO));
            }
            for o in others {
                assert_eq!(answer(&mut w, getter, o), start, "getter {getter} of {o}");
            }
        }
    }

    /// A getter that finds its object with `GetObjectById` (0x005D5BE0: any object, none for an area, the module or the
    /// party): its command, the field written, a value to write, the answer it starts with and pushes where none is
    /// found, what an object never written answers, where a test reads it, and the kinds of object read.
    type ObjectGetter = (
        u16,
        fn(&mut World, u32, i32),
        i32,
        i32,
        Option<i32>,
        &'static [ObjectType],
    );

    /// Each getter answers the field of any object it finds as it stands, whoever wrote it; an area, the module and the
    /// party, though their state holds one, an object destroyed after it was written, an id never made and
    /// OBJECT_INVALID answer the getter's start.
    #[test]
    fn object_getters_answer_any_objects_field_and_their_start_where_none_is_found() {
        use ObjectType::{AreaOfEffect, Creature, Item, Placeable, Trigger};
        let getters: [ObjectGetter; 5] = [
            // GetGroupId (0x0065BAA0): +0x3C0 of whatever `GetObjectById` finds (0x0065BAD4), the constructor's -1
            // (0x00699670) never written; -1 (`OR ESI, -1` at 0x0065BAC8) past the `JZ` at 0x0065BAD2.
            (
                GET_GROUP_ID,
                |w, o, v| w.standing_mut(o).unwrap().allegiance.group = v,
                4,
                -1,
                Some(-1),
                &[Creature, Placeable, Item, Trigger],
            ),
            // GetTeamId (0x0065BCD0): the current team (+0x3C4, read at 0x0065BD0F, not the original +0x3C8), the
            // constructor's -1 never written; the -1 loaded at 0x0065BCF9 past the `JZ` at 0x0065BD0D (`GetObjectById`
            // CALL 0x005D5BE0 at 0x0065BD06); pushed at 0x0065BD1C.
            (
                GET_TEAM_ID,
                |w, o, v| w.standing_mut(o).unwrap().allegiance.team = v,
                6,
                -1,
                Some(-1),
                &[Creature, Placeable],
            ),
            // IsPlot (0x00659B10, 0x00659B43): the plot byte (+0x2C4), a template's loaded too; 0 (0x00659B38,
            // 0x00659B41) where `GetObjectById` (CALL at 0x00659B3A) finds none.
            (
                IS_PLOT,
                |w, o, v| w.standing_mut(o).unwrap().protection.plot = v != 0,
                1,
                0,
                Some(0),
                &[Creature, Placeable, Item, Trigger],
            ),
            // GetAILevel (0x00659DE0): the level a CCObject holds at +0x2B0 (0x00659E14), as stored; -1 (`OR ESI, -1`
            // at 0x00659E08) past the `JZ` at 0x00659E12 after `GetObjectById` (CALL 0x005D5BE0 at 0x00659E0B).
            (
                GET_AI_LEVEL,
                crate::ai::ai_level::ccobject_set_ai_level,
                3,
                -1,
                None,
                &[Creature, Placeable, Trigger, AreaOfEffect],
            ),
            // GetObjectInteractive (case 0x2A5 of `ScriptCommand::GetObjectProperty` 0x00668A20, over
            // `CCObject::GetObjectInteractive` 0x0069A020): the byte +0x42C, the constructor's 1 (0x00699670) never
            // written; the answer's 0 set before the lookup, the `JZ` at 0x00668A8E to the push.
            (
                GET_OBJECT_INTERACTIVE,
                |w, o, v| w.standing_mut(o).unwrap().interaction.interactive = v != 0,
                0,
                0,
                Some(1),
                &[Creature, Placeable],
            ),
        ];
        for (getter, write, value, start, fresh, kinds) in getters {
            let (mut w, area) = world();
            let party = w.party();
            w.put_in_area(party, area);
            let objects: Vec<u32> = kinds.iter().map(|&k| w.add(k, "o", "o", area, Vec3::ZERO)).collect();
            if let Some(fresh) = fresh {
                for &o in &objects {
                    assert_eq!(answer(&mut w, getter, o), fresh, "getter {getter} of {o}");
                }
            }
            let gone = w.add(Placeable, "g", "g", area, Vec3::ZERO);
            let none = [area, w.module(), party, gone];
            for o in objects.iter().chain(&none).copied() {
                write(&mut w, o, value);
            }
            for &o in &objects {
                assert_eq!(answer(&mut w, getter, o), value, "getter {getter} of {o}");
            }
            w.destroy(gone);
            for o in none.into_iter().chain([gone + 100, OBJECT_INVALID]) {
                assert_eq!(answer(&mut w, getter, o), start, "getter {getter} of {o}");
            }
        }
    }

    /// A value that is not an object fails StackPopObject and the command, -639 (-0x27F): GetAILevel (0x00659DF4),
    /// GetCreatureRacialType (`JNZ` at 0x0065A5A7 not taken, 0x0065A5A9), GetGroupId (`JNZ` at 0x0065BAB2 not taken,
    /// 0x0065BAB4).
    #[test]
    fn object_getters_fail_on_a_cell_that_is_no_object() {
        let mut w = World::default();
        for getter in [GET_AI_LEVEL, GET_CREATURE_RACIAL_TYPE, GET_GROUP_ID] {
            for bad in [I(2), F(2.0)] {
                assert!(over(&mut w, getter, 1, &[bad]).is_none(), "getter {getter}");
            }
        }
    }

    /// A creature no level was ever stored on holds the constructor's -1; a placeable, a trigger and an area of effect
    /// hold 0 from their making (`AIMaster::SetAILevel(this, 0)` in their constructors) and answer it. A creature
    /// pushes the level its CCObject holds at +0x2B0 (0x00659E14), as stored, each level given; a destroyed creature
    /// is not found and pushes -1.
    #[test]
    fn get_ai_level_0x00659de0_answers_the_level_an_object_is_made_with() {
        // An area the hero does not stand in: its objects are not asked their level as they are added.
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        assert_eq!(answer(&mut w, GET_AI_LEVEL, c), -1);
        for kind in [ObjectType::Placeable, ObjectType::Trigger, ObjectType::AreaOfEffect] {
            let o = w.add(kind, "o", "o", area, Vec3::ZERO);
            assert_eq!(answer(&mut w, GET_AI_LEVEL, o), 0, "{kind:?}");
        }
        for level in [0, 2, 4] {
            crate::ai::ai_level::ccobject_set_ai_level(&mut w, c, level);
            assert_eq!(answer(&mut w, GET_AI_LEVEL, c), level, "{level}");
        }
        crate::ai::ai_level::ccobject_set_ai_level(&mut w, c, 2);
        w.destroy(c);
        assert_eq!(answer(&mut w, GET_AI_LEVEL, c), -1, "a destroyed creature");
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

    /// SetTeamID (0x0065BC30): an object in an area has the int stored raw as its team (+0x3C4, 0x0065BCB6), and the
    /// handler pushes nothing; GetTeamId answers the last team given.
    #[test]
    fn set_team_id_stores_the_team_raw() {
        let (mut w, area) = team_world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.standing_mut(c).unwrap().allegiance.team = 3;
        for team in [-7, 12, i32::MIN, 0] {
            assert!(call(&mut w, c, SET_TEAM_ID, &[O(c), I(team)]).is_empty());
            assert_eq!(call(&mut w, c, GET_TEAM_ID, &[O(c)]), [I(team)]);
        }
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

    /// When an object's read gives it a TeamId, the object shall hold it as its team and its original team; a team a
    /// save then gives it and SetTeamId's shall change its team alone, so the original stays the read one.
    /// [CCObject::ReadFields 0x0069AAD0: 0x0069B154, 0x0069B15A; CCObject::LoadFromStruct 0x00698ED0: +0x3C4 alone at
    /// 0x006993BC; SETTEAMID 0x0065BC30: +0x3C4 alone]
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

    /// GetActiveWeaponSet (0x0065CD20): a creature's equipment's active set (`ForScript_GetActiveWeaponSet` 0x00797410,
    /// +0x10), the one SwitchWeaponSet made active last. The read (the tail call to `SmartData::Attribute::Get` at
    /// 0x00797413) stores nothing, so reading twice answers the same set and the set the last switch stored stays
    /// active. A placeable switched to a set answers 0 (`JZ` at 0x0065CD54).
    #[test]
    fn get_active_weapon_set_answers_the_set_switched_to() {
        let (mut w, area) = team_world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        for set in [1, 0, 1] {
            call(&mut w, c, SWITCH_WEAPON_SET, &[O(c), I(set)]);
            assert_eq!(call(&mut w, c, GET_ACTIVE_WEAPON_SET, &[O(c)]), [I(set)]);
            assert_eq!(call(&mut w, c, GET_ACTIVE_WEAPON_SET, &[O(c)]), [I(set)]);
            assert_eq!(w.creature_data(c).gear.active_weapon_set, set);
        }
        call(&mut w, c, SWITCH_WEAPON_SET, &[O(p), I(1)]);
        assert_eq!(call(&mut w, c, GET_ACTIVE_WEAPON_SET, &[O(p)]), [I(0)]);
    }

    /// A creature with a stats object (a property set on it: +0x7C4 not null).
    fn creature_with_stats(w: &mut World) -> u32 {
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        call(
            w,
            c,
            SET_CREATURE_PROPERTY,
            &[O(c), I(crate::game::combat::HEALTH), F(10.0), I(1)],
        );
        assert!(!w.properties(c).unwrap().is_empty());
        c
    }

    /// `CCCreature::GetRacialType` (0x006A7D90): a creature with a stats object (+0x7C4) answers the stats' racial type
    /// (`CCCreatureStats::GetRacialType` 0x00719EA0), one without its appearance record's (+0x7B0, dword +0x54 at
    /// 0x006A7DBF), not -1. `SetRacialType` (0x006A7D50 -> 0x00719EB0) writes both places (0x006A7D84), the race passed
    /// through unchecked (`PUSH EBX` at 0x006A7D6A and 0x006A7D83): each value set, a number no race table has, a
    /// negative one, a change back to an earlier race, is the value read back.
    #[test]
    fn get_racial_type_reads_back_each_race_set_with_or_without_stats() {
        let mut w = World::default();
        let with = creature_with_stats(&mut w);
        let without = w.add(ObjectType::Creature, "d", "d", w.module(), Vec3::ZERO);
        assert!(w.properties(without).unwrap().is_empty());
        for c in [with, without] {
            for race in [3, 1, 4, 0, 1, 250, -7, 2] {
                call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(c), I(race)]);
                assert_eq!(call(&mut w, c, GET_CREATURE_RACIAL_TYPE, &[O(c)]), [I(race)]);
            }
        }
    }

    /// `ScriptCommand::SETCREATURERACIALTYPE` (0x0065A600) pops the object first (0x0065A60D) and the int second
    /// (0x0065A62C): the race goes to the creature named by the first argument, not to the caller, and
    /// `CCCreature::SetRacialType` (0x006A7D50) writes only its own creature's stats (+0x7C4) and appearance (+0x7B0).
    #[test]
    fn setcreatureracialtype_0x0065a600_writes_the_object_named_alone() {
        let mut w = World::default();
        let caller = w.add(ObjectType::Creature, "a", "a", w.module(), Vec3::ZERO);
        let c = creature_with_stats(&mut w);
        let b = w.add(ObjectType::Creature, "b", "b", w.module(), Vec3::ZERO);
        call(&mut w, b, SET_CREATURE_RACIAL_TYPE, &[O(b), I(1)]);
        call(&mut w, caller, SET_CREATURE_RACIAL_TYPE, &[O(c), I(3)]);
        assert_eq!(call(&mut w, caller, GET_CREATURE_RACIAL_TYPE, &[O(c)]), [I(3)]);
        assert_eq!(call(&mut w, caller, GET_CREATURE_RACIAL_TYPE, &[O(b)]), [I(1)]);
        assert_eq!(call(&mut w, caller, GET_CREATURE_RACIAL_TYPE, &[O(caller)]), [I(0)]);
    }

    /// `ScriptCommand::SETCREATURERACIALTYPE` (0x0065A600): the race the creature already has (`CMP` at 0x0065A663,
    /// `JZ` 0x0065A665) skips both `SetRacialType` and `SetAppearance`: the LOD class is not touched.
    #[test]
    fn setcreatureracialtype_0x0065a600_the_same_race_does_nothing() {
        use crate::rendering::model_lod_level::LOD_CLASS_PARTY;
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(c), I(3)]);
        w.model_state_mut(c).unwrap().lod_class = LOD_CLASS_PARTY;
        call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(c), I(3)]);
        assert_eq!(w.model_state(c).unwrap().lod_class, LOD_CLASS_PARTY);
        assert_eq!(call(&mut w, c, GET_CREATURE_RACIAL_TYPE, &[O(c)]), [I(3)]);
        // A creature never given a race answers 0 (`GetCreatureRacialType`), so 0 is no change either.
        let d = w.add(ObjectType::Creature, "d", "d", w.module(), Vec3::ZERO);
        w.model_state_mut(d).unwrap().lod_class = LOD_CLASS_PARTY;
        call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(d), I(0)]);
        assert_eq!(w.model_state(d).unwrap().lod_class, LOD_CLASS_PARTY);
    }

    /// `ScriptCommand::SETCREATURERACIALTYPE` (0x0065A600): an id `GetGameObjectById` (0x005D5840) does not find (`JZ`
    /// at 0x0065A646) does nothing: a creature destroyed, an id never made, the invalid id; the caller's race is as it
    /// was.
    #[test]
    fn setcreatureracialtype_0x0065a600_an_id_naming_nothing_does_nothing() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let gone = w.add(ObjectType::Creature, "g", "g", w.module(), Vec3::ZERO);
        w.destroy(gone);
        for o in [gone, gone + 100, OBJECT_INVALID] {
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
        assert!(w.model_state(p).unwrap().scene.always_visible);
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
            w.property(c, crate::game::combat::HEALTH, crate::world::properties::CURRENT),
            0.0
        );
        assert_eq!(set_health_current(&mut w, c, 0.0), 1.0);
    }

    /// The immortal int an object holds, 0 where none was stored.
    fn stored_immortal(w: &World, o: u32) -> i32 {
        w.standing(o).unwrap().protection.immortal
    }

    /// `ScriptCommand::SETIMMORTAL` (0x00659C50) pops the object first (0x00659C5D) and the int second (0x00659C7C), so
    /// the value goes to the object named by the first argument, not to the caller running the script. On a found
    /// object that is not a creature, slot +0x16C (0x00659CAF) stores the int as given, each call over the last, so
    /// IsImmortal reads back exactly that value, not cut to 0 or 1; it returns 0 with nothing pushed (0x00659CB1).
    #[test]
    fn setimmortal_0x00659c50_an_object_stores_the_int_as_given() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        for kind in [ObjectType::Placeable, ObjectType::Item] {
            let o = w.add(kind, "o", "o", area, Vec3::ZERO);
            for v in [5, -3, 1, 0] {
                assert!(call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(o), I(v)]).is_empty());
                assert_eq!(stored_immortal(&w, o), v, "{v}");
                assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(o)]), [I(v)], "{v}");
            }
        }
        assert_eq!(stored_immortal(&w, c), 0);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
    }

    /// `ScriptCommand::SETIMMORTAL` (0x00659C50) on a creature (slot +0x16C, 0x006AD130): a non-zero int makes it
    /// immortal (IsImmortal 1) and its Health's minimum 1, so a set of its current to 0 stops at 1; zero clears both,
    /// and the same set then takes it to 0. It returns 0 with nothing pushed (0x00659CB1) for a creature too.
    #[test]
    fn setimmortal_0x00659c50_a_creature_is_made_immortal_or_mortal() {
        let mut w = World::default();
        let c = health_thirty_of_fifty(&mut w);
        assert!(call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(3)]).is_empty());
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(1)]);
        assert_eq!(set_health_current(&mut w, c, 0.0), 1.0);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(0)]);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
        assert_eq!(set_health_current(&mut w, c, 0.0), 0.0);
    }

    /// `ScriptCommand::SETIMMORTAL` (0x00659C50): an id `GetObjectById` (0x005D5BE0) does not find skips the call (`JZ`
    /// at 0x00659C99): the module, an area and the party keep no state, and an id naming nothing (destroyed, never
    /// made, the invalid id) changes no other object. It returns 0 with nothing pushed (0x00659CB1), whether the object
    /// is found or not: the stack is left empty.
    #[test]
    fn setimmortal_0x00659c50_an_id_not_found_stores_nothing() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let party = w.add(ObjectType::Party, "party", "party", w.module(), Vec3::ZERO);
        for o in [w.module(), area, party] {
            let before = w.object_records(o).unwrap();
            assert!(call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(o), I(1)]).is_empty(), "{o}");
            assert_eq!(w.object_records(o).unwrap(), before, "{o}");
        }
        let gone = w.add(ObjectType::Placeable, "g", "g", area, Vec3::ZERO);
        w.destroy(gone);
        for o in [gone, gone + 100, OBJECT_INVALID] {
            assert!(call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(o), I(1)]).is_empty(), "{o}");
        }
        assert_eq!(stored_immortal(&w, c), 0);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
    }

    /// `ScriptCommand::SETIMMORTAL` (0x00659C50): a failed pop of the object (0x00659C64) or of the int (0x00659C83)
    /// fails the command (-639, 0x00659C66) before anything is found, so nothing is stored.
    #[test]
    fn setimmortal_0x00659c50_a_failed_pop_fails_and_stores_nothing() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        for cells in [[I(1), I(1)], [O(p), F(1.0)], [O(c), F(1.0)]] {
            assert!(over(&mut w, ENGINE_SET_IMMORTAL, 2, &cells).is_none(), "{cells:?}");
        }
        assert_eq!(stored_immortal(&w, p), 0);
        assert_eq!(stored_immortal(&w, c), 0);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
    }

    /// SetPlot (0x00659B70) hands slot +0x164 the int != 0 (SETNZ at 0x00659BC5), stored as the plot byte (+0x2C4),
    /// which IsPlot (0x00659B10) reads back: on a creature (`CCCreature::ForScript_SetPlot` 0x006AD1A0, 0x006AD1A5), a
    /// placeable, a trigger or an item (`CCObject::ForScript_SetPlot` 0x00699FD0) any non-zero int, negative or large,
    /// stores 1, and 0 stores 0. IsPlot (0x00659B10) reads a creature's plot byte as any object's, 1 set and 0 not, and
    /// only its own: another creature's stays 0.
    #[test]
    fn set_plot_0x00659b70_stores_whether_the_int_is_not_0() {
        let (mut w, c) = regenerating_creature();
        let area = w.place(c).unwrap().area;
        let other = w.add(ObjectType::Creature, "d", "d", area, Vec3::ZERO);
        let mut objects = vec![c];
        for kind in [ObjectType::Placeable, ObjectType::Trigger, ObjectType::Item] {
            objects.push(w.add(kind, "o", "o", area, Vec3::ZERO));
        }
        for o in objects {
            for v in [3, 0, 1, -2, 0, 256, 0] {
                call(&mut w, c, SET_PLOT, &[O(o), I(v)]);
                assert_eq!(w.standing(o).unwrap().protection.plot, v != 0, "{o} {v}");
                assert_eq!(call(&mut w, c, IS_PLOT, &[O(o)]), [I((v != 0).into())], "{o} {v}");
            }
        }
        call(&mut w, c, SET_PLOT, &[O(c), I(1)]);
        assert_eq!(call(&mut w, c, IS_PLOT, &[O(c)]), [I(1)]);
        assert_eq!(call(&mut w, c, IS_PLOT, &[O(other)]), [I(0)], "another creature's byte");
    }

    /// `CCObject::ForScript_SetPlot` (0x00699FD0) is a single byte store: setting 0 on a plot object makes IsPlot
    /// answer 0 again, and nothing else of the object changes.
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

    /// `CCObject::GetObjectInteractive` (0x0069A020) answers the object's interactive byte (+0x42C) as it stands: the
    /// constructor's 1 (0x00699670) on any object not yet set, a creature or a placeable alike, then what was last set,
    /// whether the int is not 0 (`ScriptCommand::SetObjectProperty` 0x0066BE50, case 0x2A4, `SETNZ` at 0x0066C172). One
    /// object's flag set leaves another's at its own.
    #[test]
    fn get_object_interactive_0x0069a020_answers_the_flag_last_set_default_1() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        for o in [c, p] {
            assert_eq!(call(&mut w, c, GET_OBJECT_INTERACTIVE, &[O(o)]), [I(1)]);
            for v in [0, 1, 0, 5, 0, -3] {
                call(&mut w, c, SET_OBJECT_INTERACTIVE, &[O(o), I(v)]);
                assert_eq!(
                    call(&mut w, c, GET_OBJECT_INTERACTIVE, &[O(o)]),
                    [I((v != 0).into())],
                    "{v}"
                );
            }
        }
        call(&mut w, c, SET_OBJECT_INTERACTIVE, &[O(p), I(0)]);
        assert_eq!(call(&mut w, c, GET_OBJECT_INTERACTIVE, &[O(c)]), [I(1)]);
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
    /// (`ShouldShowInteractiveEffect` 0x006BA840: dead, interactive and with loot) answers no, so its innate type 2
    /// effects are removed (0x0069B830 at 0x0069BA96), even when it is made interactive.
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

    /// A dead creature with loot shows the sparkle while interactive: made interactive it is given one innate type 2
    /// effect (`AddInteractiveEffect` 0x0069B900 at 0x0069BA8D), made not interactive it loses it.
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

    /// The shared setters do nothing for a placeable (Party.md, spells_combat.md); a creature's are kept as given, raw.
    /// SetGroupId writes any object's group.
    #[test]
    fn stealth_tracking_and_rank_are_a_creatures_alone() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        for (set, get) in [
            (SET_STEALTH_ENABLED, GET_STEALTH_ENABLED),
            (SET_CREATURE_CAN_BE_TRACKED, GET_CREATURE_CAN_BE_TRACKED),
        ] {
            call(&mut w, c, set, &[O(p), I(3)]);
            assert_eq!(call(&mut w, c, get, &[O(p)]), [I(0)]);
            call(&mut w, c, set, &[O(c), I(3)]);
            assert_eq!(call(&mut w, c, get, &[O(c)]), [I(3)]);
        }
        call(&mut w, c, SET_GROUP_ID, &[O(p), I(5)]);
        assert_eq!(call(&mut w, c, GET_GROUP_ID, &[O(p)]), [I(5)]);
    }

    /// SetCreatureRank (0x00664520): a creature's rank attribute (+0x4B0) takes the int as given through its setter
    /// (slot +0x54, CALL at 0x00664588), no flag and no clamp, each call over the last; GetCreatureRank (0x0066BB30)
    /// reads it back, the object popped being the one read, not the caller.
    #[test]
    fn setcreaturerank_0x00664520_stores_the_int_raw_on_a_creature() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let other = w.add(ObjectType::Creature, "d", "d", w.module(), Vec3::ZERO);
        for v in [0, 1, 2, 5, -3, 1000, 0] {
            call(&mut w, c, SET_CREATURE_RANK, &[O(c), I(v)]);
            assert_eq!(call(&mut w, other, GET_CREATURE_RANK, &[O(c)]), [I(v)], "{v}");
            assert_eq!(w.creature_data(c).profile.rank, v);
        }
    }

    /// SetCreatureRank (0x00664520): `GetCreatureById` (0x005D58C0) answers null for anything not a creature, and the
    /// `JZ` at 0x00664576 writes nothing; GetCreatureRank answers 0 for it.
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

    /// ShowAsAllyOnMap (0x006665C0) pops the object (0x006665D5) and then the int (0x0066660E), pushes nothing, and
    /// leaves what is under them; the flag goes on the object named, not the caller.
    #[test]
    fn showasallyonmap_0x006665c0_pops_object_then_int_and_pushes_nothing() {
        let mut w = World::default();
        let hero = w.hero();
        let d = w.add(ObjectType::Creature, "d", "d", w.module(), Vec3::ZERO);
        assert_eq!(
            over(&mut w, SHOW_AS_ALLY_ON_MAP, 2, &[O(d), I(1)]),
            Some(vec![I(BENEATH)])
        );
        assert!(w.creature_data(d).ally_marker.show_as_ally_on_map);
        assert!(!w.creature_data(hero).ally_marker.show_as_ally_on_map);
    }

    /// `SetCombatState` (0x0065DD60, command 525) and `GetCombatState` (0x0065DDD0, 526): GetCreatureById answers null
    /// for a placeable (0x0065DDB6, 0x0065DE0C), so nothing is stored and the getter answers 0.
    #[test]
    fn set_get_combat_state_0x0065dd60_leave_a_non_creature_alone() {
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

    /// `SetCombatState` (0x006AE0A0) returns at once for the value held (`JZ` at 0x006AE0B0): no `UpdateAILevel`, so a
    /// level the state does not choose stays; nor an enter or a leave.
    #[test]
    fn set_combat_state_0x006ae0a0_runs_nothing_for_the_value_held() {
        let mut w = World::default();
        let hero = w.hero();
        let c = creature_elsewhere(&mut w);
        w.activity_mut(c).unwrap().ai_level.level = 3;
        w.creature_data_mut(c).combat.set_attack_target(Some(7));
        // The state a creature starts with is 0.
        call(&mut w, hero, SET_COMBAT_STATE, &[O(c), I(0)]);
        assert_eq!(call(&mut w, hero, GET_COMBAT_STATE, &[O(c)]), [I(0)]);
        assert_eq!(crate::ai::ai_level::ai_level(&w, c), 3);
        assert_eq!(w.creature_data(c).combat.attack_target(), Some(7));
        assert!(w.combat_body.is_empty());
    }

    /// SetCombatState (0x0065DD60) pops the object, then the int, and hands the int to `CCCreature::SetCombatState`
    /// (CALL 0x006AE0A0 at 0x0065DDBF) as given, pushing nothing (returns 0 at 0x0065DDC4): GetCombatState answers it
    /// raw.
    #[test]
    fn set_combat_state_0x0065dd60_stores_the_int_raw() {
        let mut w = World::default();
        let hero = w.hero();
        let c = creature_elsewhere(&mut w);
        for v in [5, -3, 1, 0, -9, 2] {
            assert!(call(&mut w, hero, SET_COMBAT_STATE, &[O(c), I(v)]).is_empty());
            assert_eq!(call(&mut w, hero, GET_COMBAT_STATE, &[O(c)]), [I(v)]);
        }
    }

    /// `CCCreature::GetGender` (0x006A3650): a creature's gender is the one stored on its appearance (the record's byte
    /// +0x50, 0x006A3656), answered as stored; `GetCreatureGender` (0x0065A400) reads it, a gender set later too:
    /// `SetCreatureGender` (0x0065A470) stores it on the appearance (CAppearance::SetGender, called at 0x0065A52F).
    #[test]
    fn get_gender_0x006a3650_answers_the_stored_gender() {
        use crate::gui::portrait::GENDER_FEMALE;
        let (mut w, area) = world();
        let hero = w.hero();
        let woman = creature(&mut w, area, 0, Vec3::ZERO);
        w.creature_data_mut(woman).identity.gender = GENDER_FEMALE;
        let man = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        w.creature_data_mut(man).identity.gender = 1;
        assert_eq!(call(&mut w, hero, GET_CREATURE_GENDER, &[O(woman)]), [I(GENDER_FEMALE)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_GENDER, &[O(man)]), [I(1)]);
        call(&mut w, hero, SET_CREATURE_GENDER, &[O(man), I(GENDER_FEMALE)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_GENDER, &[O(man)]), [I(GENDER_FEMALE)]);
        call(&mut w, hero, SET_CREATURE_GENDER, &[O(man), I(1)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_GENDER, &[O(man)]), [I(1)]);
    }
}
