//! The script commands' handlers that make a command (CommandMoveToLocation to CommandStartConversation, InteractWithObject), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::ai::ai_slice;
use crate::game::commands;
use crate::game::commands::script_commands;
use crate::game::commands::script_commands::DEATHBLOW_DECLARED_ARGUMENTS;
use crate::game::commands::{
    ATTACK, CommandData, DEATHBLOW, EQUIP_ITEM, FLAG_DEACTIVATE, FLAG_RUN, FLY, JUMP_TO_LOCATION, JUMP_TO_OBJECT,
    Location, MOVE_TO_LOCATION, MOVE_TO_OBJECT, MOVE_TO_POINTS, PLAY_ANIMATION, SHEATHING, START_CONVERSATION,
    SWITCH_WEAPON_SETS, UNEQUIP_ITEM, USE_ABILITY, USE_OBJECT, WAIT,
};
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{COMMAND_EQUIP_ITEM, COMMAND_MOVE_TO_LOCATION, COMMAND_UNSHEATHE_WEAPONS};
use crate::scripting::machine::Machine;
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::World;

/// The least product of seconds and 1000 that no int holds (2^31), from which `_ftol2_sse`'s CVTTSD2SI (0x008E3505)
/// answers the lowest int, as it does for a NaN.
const WAIT_MS_PAST_AN_INT: f64 = 2_147_483_648.0;

impl Functions<'_> {
    // The constructors.
    pub(crate) fn command_play_animation(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // CommandPlayAnimation 0x0066FC20: the animation, then one integer each for more than 1, 2 and 3 arguments,
        // which else stay 0, 0 and 1.
        let mut ints = vec![m.pop_int()?, 0, 0, 1];
        for (i, slot) in ints.iter_mut().enumerate().skip(1) {
            if usize::from(args) > i {
                *slot = m.pop_int()?;
            }
        }
        let v = script_commands::command_value(
            self.game.world,
            CommandData {
                kind: PLAY_ANIMATION,
                ints,
                ..CommandData::default()
            },
        );
        m.push(v);
        Ok(())
    }

    pub(crate) fn command_wait(&mut self, m: &mut Machine) -> Result<(), String> {
        // CommandWait (0x0066FDB0): a time at or below 0 is 0 (`FLDZ; FCOM; TEST AH, 1` at 0x0066FE52..0x0066FE62: the
        // time is kept where 0 is below it or the two do not compare, so a NaN is kept), and the command keeps whole
        // milliseconds, the seconds times the double 1000.0 at 0x00AEBC00 truncated (`_ftol2_sse` at 0x0066FE79)
        // into int 0 (`SetInteger(0, ..)` at 0x0066FE83). The truncation is CVTTSD2SI's (0x008E3505): the lowest int
        // for a NaN and for a product past an int, a time of 2,147,483.648 s or more. Paragon keeps the wait as
        // seconds in float 0: those milliseconds over 1000, which a save writes back as the same int (`to_saved`).
        let seconds = m.pop_float()?;
        let seconds = if seconds <= 0.0 { 0.0 } else { seconds };
        let product = f64::from(seconds) * f64::from(ai_slice::MS_PER_SECOND);
        let ms = if product < WAIT_MS_PAST_AN_INT {
            product as i32
        } else {
            i32::MIN
        };
        let v = script_commands::command_value(
            self.game.world,
            CommandData {
                kind: WAIT,
                floats: vec![ms as f32 / ai_slice::MS_PER_SECOND],
                ..CommandData::default()
            },
        );
        m.push(v);
        Ok(())
    }

    /// The handler of `COMMAND_MOVE_TO_LOCATION | COMMAND_JUMP_TO_LOCATION`.
    pub(crate) fn command_move_to_location(&mut self, m: &mut Machine, command: u16, args: u8) -> Result<(), String> {
        // CommandMoveToLocation (0x0066F080, lib-agent-2's reading): flag 1 bRunToLocation,
        // flag 10 bDeactivateAtEnd, no ints in the exe; int 0 holds the run too, where the
        // host reads it (Paragon's own).
        let l = script_commands::pop_location(m)?;
        let (ints, flags) = if command == COMMAND_MOVE_TO_LOCATION {
            let run = m.pop_int()? != 0;
            let deactivate = (if args > 2 { m.pop_int()? } else { 0 }) != 0; // 0x0066F104
            let mut flags = vec![false; FLAG_DEACTIVATE + 1];
            (flags[FLAG_RUN], flags[FLAG_DEACTIVATE]) = (run, deactivate);
            (vec![i32::from(run)], flags)
        } else {
            // CommandJumpToLocation (0x00670010): flag 0 set, the jump's GetSafeLocation asked reachable
            // (`SetFlag(0, 1)`; 0x007A4100 reads it with GetFlag(0), DAOLib PATHFINDING.md a91beef). Vector 0
            // the position, vector 1 the raw orientation and object 0 the area are the location's, kept in it
            // (`CommandData::object`).
            (Vec::new(), vec![true])
        };
        let v = script_commands::command_value(
            self.game.world,
            CommandData {
                kind: if command == COMMAND_MOVE_TO_LOCATION {
                    MOVE_TO_LOCATION
                } else {
                    JUMP_TO_LOCATION
                },
                ints,
                flags,
                location: Some(l),
                ..CommandData::default()
            },
        );
        m.push(v);
        Ok(())
    }

    pub(crate) fn command_move_to_object(&mut self, m: &mut Machine) -> Result<(), String> {
        // CommandMoveToObject (ScriptCommand::COMMANDMOVETOOBJECT 0x0066F260, commands.md): the pops are the
        // target (0x0066F299), the run (0x0066F2C7), the minimum range (0x0066F2DB), bUseOriginalPosition
        // (0x0066F2EF) and the maximum range (0x0066F309). The maximum is raised to the minimum only when the
        // minimum is strictly above it (`FCOM` of the minimum against the maximum at 0x0066F31A, the store at
        // 0x0066F325 skipped by `TEST AH, 0x41; JNZ` when it is below, equal or unordered): an equal or NaN
        // pair keeps the maximum as given. Then type 0x15 (`Command::SetType` at 0x0066F3CE) with object 0
        // the target (0x0066F387), flag 1 the run (0x0066F395), float 0 the maximum (0x0066F3A6), float 1 the
        // minimum (0x0066F3B7) and flag 5 bUseOriginalPosition (0x0066F3C5). The handler looks the target up
        // nowhere: any id, OBJECT_INVALID too, is stored as it is.
        // Left: the null command pushed without a command pool (`JZ` at 0x0066F33E): the pool is made with
        // the game, and `command_value` always has the world. The -0x27E of a push out of memory (0x0066F3E8):
        // `Machine::push` cannot fail. The data's failed operator new (0x0066F374) and the release of the
        // handler's reference (`CommandPool::ReleaseCommand` 0x0066E3A0 at 0x0066F409): memory management,
        // the command a value here. The flags' raw ints (`CDataArrays::SetFlag` 0x00A5B890 is handed the int
        // as popped): `CommandData::flags` are bools, their readers test them against 0 alone and shipped
        // scripts pass TRUE or FALSE.
        let target = m.pop_object()?;
        let run = m.pop_int()? != 0;
        let min = m.pop_float()?;
        let original = m.pop_int()? != 0;
        let max = m.pop_float()?;
        let mut flags = vec![false; 6];
        (flags[1], flags[5]) = (run, original);
        let v = script_commands::command_value(
            self.game.world,
            CommandData {
                kind: MOVE_TO_OBJECT,
                floats: vec![if min > max { min } else { max }, min],
                objects: vec![target],
                flags,
                ..CommandData::default()
            },
        );
        m.push(v);
        Ok(())
    }

    // CommandJumpToObject 0x0066FEF0: handler (DAOLib dev/script_commands)
    pub(crate) fn command_jump_to_object(&mut self, m: &mut Machine) -> Result<(), String> {
        let target = m.pop_object()?;
        let v = script_commands::command_value(
            self.game.world,
            CommandData {
                kind: JUMP_TO_OBJECT,
                objects: vec![target],
                ..CommandData::default()
            },
        );
        m.push(v);
        Ok(())
    }

    pub(crate) fn command_move_to_multi_locations(&mut self, m: &mut Machine) -> Result<(), String> {
        let places = match m.pop()? {
            Value::Array(_, elements) => elements.to_vec(),
            v => return Err(format!("a location[] wanted, {v:?} found")),
        };
        let mut locations = Vec::new();
        for p in places {
            m.push(p);
            locations.push(script_commands::pop_location(m)?);
        }
        // CommandMoveToMultiLocations (0x00673280, commands.md): type 22, int 4 the count,
        // ints 5 and 6 the first place (lowered to the last when past it, never raised:
        // -1 for none), flag 1 run, flag 15 loop; each place's position alone (vector
        // 5 + i in the exe; here the locations, their facing and area unread). Int 1 also
        // holds the first place, where the host reads it (Paragon's own).
        let run = m.pop_int()? != 0;
        let first = m.pop_int()?;
        let looped = m.pop_int()? != 0;
        let count = locations.len() as i32;
        let first = if first >= count { count - 1 } else { first };
        let mut flags = vec![false; 16];
        (flags[1], flags[15]) = (run, looped);
        let v = script_commands::command_value(
            self.game.world,
            CommandData {
                kind: MOVE_TO_POINTS,
                ints: vec![0, first, 0, 0, count, first, first],
                locations,
                flags,
                ..CommandData::default()
            },
        );
        m.push(v);
        Ok(())
    }

    pub(crate) fn command_attack(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let target = m.pop_object()?;
        let forced = if args > 1 { m.pop_int()? } else { 0 };
        let v = script_commands::command_value(
            self.game.world,
            CommandData {
                kind: ATTACK,
                ints: vec![forced],
                objects: vec![target],
                ..CommandData::default()
            },
        );
        m.push(v);
        Ok(())
    }

    pub(crate) fn command_turn(&mut self, m: &mut Machine) -> Result<(), String> {
        let facing = m.pop_float()?;
        let v = script_commands::command_value(self.game.world, commands::command_turn(facing));
        m.push(v);
        Ok(())
    }

    // CommandUseAbility (ScriptCommand::COMMANDUSEABILITY 0x006701B0): the pops are the ability (0x00670227), the
    // target (0x0067023B), the point (0x0067024F), the conjure time (0x0067026D) and the item's tag (0x0067028E),
    // any failing pop ending the script. Type 0x19 (`Command::SetType` at 0x00670348) with int 0 the ability
    // (0x006702F9), object 0 the target as popped (0x00670307, looked up nowhere), vector 0 the point
    // (0x00670315), float 0 the conjure time (0x00670326), object 1 OBJECT_INVALID (`SetObject(1, -1)` at
    // 0x00670331: the item a player's order puts there, `explore_actions::use_ability`) and string 0 the tag
    // (0x0067033F).
    // Left: the -1.0 stored before the float's pop (0x00670258): a failed pop ends the handler (0x00670274)
    // before it is read. The null command pushed without a command pool (`JZ` at 0x006702B4): the pool is made
    // with the game, and `command_value` always has the world. The -0x27E of a push out of memory (0x00670373):
    // `Machine::push` cannot fail. The data's failed operator new (0x006702E9) and the release of the
    // handler's reference (`CommandPool::ReleaseCommand` 0x0066E3A0 at 0x00670383): memory management, the
    // command a value here.
    pub(crate) fn command_use_ability(&mut self, m: &mut Machine) -> Result<(), String> {
        let ability = m.pop_int()?;
        let target = m.pop_object()?;
        let point = m.pop_vector()?;
        let conjure = m.pop_float()?;
        let item = m.pop_string()?.to_string();
        let v = script_commands::command_value(
            self.game.world,
            CommandData {
                kind: USE_ABILITY,
                ints: vec![ability],
                // The engine's layout: float 0 the conjure time, vector 0 the point (here the location).
                floats: vec![conjure],
                location: Some(Location {
                    position: point,
                    ..Location::default()
                }),
                objects: vec![target, OBJECT_INVALID],
                strings: vec![item],
                ..CommandData::default()
            },
        );
        m.push(v);
        Ok(())
    }

    // CommandUseObject 0x0066F770: handler (DAOLib dev/script_commands)
    pub(crate) fn command_use_object(&mut self, m: &mut Machine) -> Result<(), String> {
        let target = m.pop_object()?;
        let action = m.pop_int()?;
        let v = script_commands::command_value(
            self.game.world,
            CommandData {
                kind: USE_OBJECT,
                ints: vec![action],
                objects: vec![target],
                ..CommandData::default()
            },
        );
        m.push(v);
        Ok(())
    }

    pub(crate) fn command_move_away_from_object(&mut self, m: &mut Machine) -> Result<(), String> {
        // CommandMoveAwayFromObject (0x0066F430, commands.md): a MoveToObject (type 21), its
        // range 0.5 and 0, float 4 the distance away, flag 1 run, flag 5 set.
        let target = m.pop_object()?;
        let away = m.pop_float()?;
        let run = m.pop_int()? != 0;
        let mut flags = vec![false; 6];
        (flags[1], flags[5]) = (run, true);
        let v = script_commands::command_value(
            self.game.world,
            CommandData {
                kind: MOVE_TO_OBJECT,
                floats: vec![0.5, 0.0, 0.0, 0.0, away],
                objects: vec![target],
                flags,
                ..CommandData::default()
            },
        );
        m.push(v);
        Ok(())
    }

    pub(crate) fn command_fly(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // CommandFly (ScriptCommand::COMMANDFLY 0x0066F5C0, commands.md): the place to fly to, and
        // static as CommandDeathBlow's is; flag 0 is a second int script.ldf does not declare, popped after
        // the location only when the call gives more than one argument (`if (1 < paramCount)`). The
        // shipped scripts give it: rules_core and ai_main_h_2's users push FALSE then the location.
        let l = script_commands::pop_location(m)?;
        let flag = if args > 1 { m.pop_int()? != 0 } else { false };
        let v = script_commands::command_value(
            self.game.world,
            CommandData {
                kind: FLY,
                location: Some(l),
                flags: vec![flag],
                is_static: true,
                ..CommandData::default()
            },
        );
        m.push(v);
        Ok(())
    }

    // CommandSwitchWeaponSet 0x0066FA20: handler (DAOLib dev/script_commands)
    pub(crate) fn command_switch_weapon_set(&mut self, m: &mut Machine) -> Result<(), String> {
        let set = m.pop_int()?;
        let v = script_commands::command_value(
            self.game.world,
            CommandData {
                kind: SWITCH_WEAPON_SETS,
                ints: vec![set],
                ..CommandData::default()
            },
        );
        m.push(v);
        Ok(())
    }

    /// The handler of `COMMAND_SHEATHE_WEAPONS | COMMAND_UNSHEATHE_WEAPONS`.
    pub(crate) fn command_sheathe_weapons(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        // Sheathing (0x0066FB30, commands.md), int 0 whether it sheathes (0) or draws (1).
        let v = script_commands::command_value(
            self.game.world,
            CommandData {
                kind: SHEATHING,
                ints: vec![i32::from(command == COMMAND_UNSHEATHE_WEAPONS)],
                ..CommandData::default()
            },
        );
        m.push(v);
        Ok(())
    }

    // CommandDeathBlow 0x0066E860: handler (DAOLib dev/script_commands). Type 0x26 (`Command::SetType` at 0x0066E96E),
    // int 0 the death flag (`SetInteger(0, ..)` at 0x0066E954), object 0 the target (`SetObject(0, ..)` at
    // 0x0066E962), and static (+0xC = 1 at 0x0066E973), which AddCommand then overwrites with its bStatic.
    pub(crate) fn command_death_blow(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let mut target = m.pop_object()?;
        let death = m.pop_int()?;
        // A third argument is an object that replaces the target (`0066E8DF CMP argc,2 / JLE`).
        if args > DEATHBLOW_DECLARED_ARGUMENTS {
            target = m.pop_object()?;
        }
        let v = script_commands::command_value(
            self.game.world,
            CommandData {
                kind: DEATHBLOW,
                ints: vec![death],
                objects: vec![target],
                is_static: true,
                ..CommandData::default()
            },
        );
        m.push(v);
        Ok(())
    }

    pub(crate) fn command_start_conversation(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // CommandStartConversation (0x0066E1F0, commands.md): filled only when the script
        // runs for a valid OBJECT_SELF (the implementer's flag, `selfValid == 1`, not whether
        // that id still names an object); else a command of no type and no arguments. The
        // exe faults when one is started with an invalid target; here the host fails it.
        let target = m.pop_object()?;
        let dialog = if args > 1 {
            m.stack_pop_resource()?.to_string() // StackPopResource, 0x0066E274
        } else {
            String::new()
        };
        let c = if m.self_valid() {
            CommandData {
                kind: START_CONVERSATION,
                objects: vec![target],
                strings: vec![dialog],
                ..CommandData::default()
            }
        } else {
            CommandData::default()
        };
        let v = script_commands::command_value(self.game.world, c);
        m.push(v);
        Ok(())
    }

    pub(crate) fn interact_with_object_command(&mut self, m: &mut Machine) -> Result<(), String> {
        // InteractWithObject (0x0065C110, commands.md): for a creature only, then for the
        // target too if it is a creature (its other party the creature, not the initiator).
        let creature = m.pop_object()?;
        let target = m.pop_object()?;
        let ints = (0..5).map(|_| m.pop_int()).collect::<Result<Vec<_>, _>>()?;
        let is_creature = |w: &World, o: u32| {
            w.get(o)
                .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature)
        };
        if is_creature(self.game.world, creature) {
            script_commands::interact_with_object(&mut self.game, creature, target, true, &ints);
            if is_creature(self.game.world, target) {
                script_commands::interact_with_object(&mut self.game, target, creature, false, &ints);
            }
        }
        Ok(())
    }

    // CommandEquipItem 0x00651150, CommandEquipItem 0x0066F8B0: handler (DAOLib dev/script_commands)
    /// The handler of `COMMAND_EQUIP_ITEM | COMMAND_UNEQUIP_ITEM`.
    pub(crate) fn command_equip_item(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        let item = m.pop_object()?;
        let (kind, ints) = if command == COMMAND_EQUIP_ITEM {
            (EQUIP_ITEM, vec![m.pop_int()?, m.pop_int()?])
        } else {
            (UNEQUIP_ITEM, Vec::new())
        };
        let v = script_commands::command_value(
            self.game.world,
            CommandData {
                kind,
                ints,
                objects: vec![item],
                ..CommandData::default()
            },
        );
        m.push(v);
        Ok(())
    }
}
