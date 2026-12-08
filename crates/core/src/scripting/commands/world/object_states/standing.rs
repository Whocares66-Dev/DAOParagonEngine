use crate::game::effects::shimmer;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{GET_GROUP_ID, GET_OBJECT_INTERACTIVE, GET_TEAM_ID};
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::world::creature::immortal::{is_immortal, set_immortal};
use crate::world::interact;
use crate::world::state::object::ObjectType;

impl Functions<'_> {
    /// Reads an object standing field (`GetGroupId`, `GetTeamId`, `IsPlot`, `GetObjectInteractive`).
    pub(crate) fn get_standing_int(&self, m: &mut Machine, command: u16, args: u8) -> Result<(), String> {
        let o = if command == GET_OBJECT_INTERACTIVE {
            Self::pop_object_property(m, args)?.0
        } else {
            m.pop_object()?
        };
        let default = if matches!(command, GET_GROUP_ID | GET_TEAM_ID) {
            -1
        } else {
            0
        };
        let v = self.game.world.object_standing(o).map_or(default, |s| match command {
            GET_GROUP_ID => s.allegiance.group,
            GET_TEAM_ID => s.allegiance.team,
            GET_OBJECT_INTERACTIVE => i32::from(interact::interactive(s)),
            _ => i32::from(s.protection.plot),
        });
        m.push(Value::Int(v));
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

    pub(crate) fn is_immortal(&self, m: &mut Machine) -> Result<(), String> {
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
}
