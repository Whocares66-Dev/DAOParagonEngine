//! The command queue's script commands' handlers (AddCommand, RemoveCommand, GetCurrentCommand, a command's fields), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::game::commands::queue;
use crate::game::commands::queue::queue_index;
use crate::game::commands::script_commands;
use crate::game::commands::script_commands::ADD_COMMAND_FRONT;
use crate::scripting::commands;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    GET_COMMAND_BY_INDEX, GET_COMMAND_FLOAT, GET_COMMAND_INT, SET_COMMAND_FLOAT, SET_COMMAND_OBJECT,
};
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;

impl Functions<'_> {
    // The queue.
    // AddCommand 0x0066E0E0: handler (DAOLib dev/script_commands). All four pops come first (0x0066E10C..0x0066E172),
    // then the object, `GetObjectById`'s (0x005D5BE0 at 0x0066E186, `World::object`): an id not found, or the
    // module's, an area's or the party's, queues nothing, as the null command does (`JZ`s at 0x0066E191,
    // 0x0066E195), the command released (0x0066E1C8, its drop here) and 0 pushed (EDI cleared at 0x0066E0EA). Else
    // `QueueCommand` (0x0073CD10 at 0x0066E1AF, `queue::queue_command`) with the command as the script holds it, its
    // id kept and a player's order raising PLAYER_COMMAND_ADDED again, and its 1 pushed.
    // Left: the -0x27E of a push out of memory (0x0066E1D4): `Machine::push` cannot fail.
    pub(crate) fn add_command(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let object = m.pop_object()?;
        let mut c = script_commands::pop_command(m)?;
        // QueueCommand, called at 0x0066E1AF with the raw int, tests it against 1 (`0073ce93`), so 2 queues at the back.
        let front = m.pop_int()? == ADD_COMMAND_FRONT; // CALL StackPopInteger at 0x0066E143
        // The handler overwrites the command's static word with bStatic (0x0066E19B,
        // commands.md): a constructor's static (Deathblow's, Fly's) holds only when the
        // script passes TRUE, and UT_ExitDestroy's walk-out is static by it.
        c.is_static = m.pop_int()? != 0;
        // The behaviour is popped for more than 4 arguments, else -1 (0x0066E165): the call's default, scripting/commands.rs.
        // ADDCOMMAND 0x0066E0E0 (COMMAND_ADDCOMMAND 533): the behaviour for more than 4 arguments alone, else -1
        // (`0066e165 CMP argc,4 / JLE`).
        let behaviour = if args > 4 {
            m.pop_int()?
        } else {
            crate::scripting::commands::BEHAVIOUR_UNSET
        }; // CALL StackPopInteger at 0x0066E172
        let added = self.game.world.object(object).is_some()
            && c.kind != 0
            && queue::queue_command(&mut self.game, object, c, behaviour, front);
        m.push(Value::Int(added.into()));
        Ok(())
    }

    pub(crate) fn remove_command(&mut self, m: &mut Machine) -> Result<(), String> {
        // RemoveCommand (0x0066EB20, commands.md): by the command's sequence number. The
        // command under way with it is cleared (COMMAND_COMPLETE with -2) unless static;
        // else the first queued with it is taken out silently. The exe faults on a null
        // command with a valid object (it reads its number through a null pointer); here
        // nothing is done. Both pops come first (0x0066EB31, 0x0066EB53), then the object,
        // `GetObjectById`'s (0x005D5BE0 at 0x0066EB67, `World::object`): an id not found, or the
        // module's, an area's or the party's, is changed in nothing (`JZ` at 0x0066EB6E). The
        // command is released either way (`CommandPool::ReleaseCommand` 0x0066E3A0 at 0x0066EB86,
        // the drop here) and nothing is pushed (0x0066EB8B returns 0).
        let object = m.pop_object()?;
        let c = script_commands::pop_command(m)?;
        if c.id == 0 || self.game.world.object(object).is_none() {
            return Ok(());
        }
        let tables = self.game.tables();
        self.game.world.for_script_remove_command(tables, object, c.id); // CALL 0x0073C9E0 at 0x0066EB7A
        Ok(())
    }

    // ClearAllCommands 0x0065BDE0: handler (DAOLib dev/script_commands). Hard is the int being exactly 1
    // (0x0065BE3E `CMP [ESP+0x8], 0x1; SETZ`); the result is 1 whenever the object exists (0x0065BE3C, 0x0065BE50
    // `MOV ESI, 0x1`), whatever the clear did, else 0. The object is `GetObjectById`'s (0x005D5BE0 at 0x0065BE35,
    // `World::object`): an id not found, or the module's, an area's or the party's, is cleared of nothing and answers 0.
    pub(crate) fn clear_all_commands(&mut self, m: &mut Machine) -> Result<(), String> {
        let object = m.pop_object()?;
        let hard = m.pop_int()? == 1;
        let exists = self.game.world.object(object).is_some();
        if exists {
            queue::clear(&mut self.game, object, hard);
        }
        m.push(Value::Int(exists.into()));
        Ok(())
    }

    // GetCommandQueueSize 0x0066D1C0: handler (DAOLib dev/script_commands). The size (the list's count, its +0x8 read
    // at 0x0066D1FC) of the object's queue (+0x2CC), the commands waiting, not the one under way (`current`). The
    // object is `GetObjectById`'s (0x005D5BE0 at 0x0066D1ED, `World::object`): an id not found, or the module's, an
    // area's or the party's, answers 0 (ESI cleared at 0x0066D1CD).
    // Left: the -0x27E of a push out of memory (0x0066D20A): `Machine::push` cannot fail.
    pub(crate) fn get_command_queue_size(&mut self, m: &mut Machine) -> Result<(), String> {
        let object = m.pop_object()?;
        m.push(Value::Int(
            self.game
                .world
                .object(object)
                .and(self.game.world.orders(object))
                .map_or(0, |o| o.commands.len() as i32),
        ));
        Ok(())
    }

    // GetCurrentCommand 0x0065BEF0: handler (DAOLib dev/script_commands)
    /// The handler of `GET_CURRENT_COMMAND | GET_COMMAND_BY_INDEX`.
    pub(crate) fn get_current_command(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        // GetCurrentCommand; GetCommandByIndex (0x0065BFA0, commands.md): the queue alone,
        // index 0 the next waiting, read as its low 16 bits unsigned; a null command past
        // the end, for a negative index or an invalid object.
        let object = m.pop_object()?;
        let index = if command == GET_COMMAND_BY_INDEX {
            Some(m.pop_int()?)
        } else {
            None
        };
        let c = match index {
            // `CCObject::GetCurrentCommand` (0x0073C5F0, at 0x0065BF28): the command under way, the pointer at +0 of
            // the record at +0x2DC that `CSCommandHandler::Start` writes (0x00742DCD) with the command
            // `StartNextCommand` (0x0073C7D0) popped off the queue (+0x2CC); null with none begun, whatever is queued.
            // The object is `GetObjectById`'s (0x005D5BE0 at 0x0065BF1D, `World::object`): an id not found, or the
            // module's, an area's or the party's, pushes the null command (ESI cleared at 0x0065BEFD).
            // Left: the -0x27E of a push out of memory (0x0065BF46): `Machine::push` cannot fail.
            None => self
                .game
                .world
                .object(object)
                .and(self.game.world.orders(object))
                .and_then(|o| o.current.clone()),
            // `CCObject::GetCommandByIndex` (0x0073C6D0, at 0x0065C009): the queue (+0x2CC) walked from its front,
            // the index compared as its low 16 bits (`MOVZX` at 0x0073C6FB, `queue_index`), null past the end. The
            // object is `GetObjectById`'s (0x005D5BE0 at 0x0065BFD6, `World::object`): an id not found, or the
            // module's, an area's or the party's, pushes the null command (EDI cleared at 0x0065BFAE, `JZ` at
            // 0x0065C000). Both pops come first (0x0065BFB5, 0x0065BFE8), the object looked up between them.
            // Left: the -0x27E of a push out of memory (0x0065C028): `Machine::push` cannot fail.
            Some(i) => self
                .game
                .world
                .object(object)
                .and(self.game.world.orders(object))
                .and_then(|o| o.commands.get(queue_index(i)).cloned()),
        };
        let v = script_commands::command_value(self.game.world, c.unwrap_or_default());
        m.push(v);
        Ok(())
    }

    // GetCommandType 0x0066EBA0: handler (DAOLib dev/script_commands)
    pub(crate) fn get_command_type(&mut self, m: &mut Machine) -> Result<(), String> {
        let c = script_commands::pop_command(m)?;
        m.push(Value::Int(c.kind));
        Ok(())
    }

    // GetCommandInt 0x0066EC70, GetCommandFloat 0x0066EDB0, GetCommandObject 0x0066EF20 (a null command or an index
    // past the list answers OBJECT_INVALID): handler (DAOLib dev/script_commands)
    /// The handler of `GET_COMMAND_INT | GET_COMMAND_FLOAT | GET_COMMAND_OBJECT`.
    pub(crate) fn get_command_int(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        // GetCommandObject is 550 (0x0066EF20: -1 for a null command)
        // GetCommandInt (0x0066EC70): both pops first (0x0066EC8E, 0x0066ECAF), then the command's int by
        // `CDataArrays::GetInteger` (0x00A5A220 at 0x0066ECC8, `CommandData::get_integer`) over the exe's layout:
        // a wait's int 0 its milliseconds. A null command skips the read and pushes 0 (ESI cleared at
        // 0x0066EC82, `JZ` at 0x0066ECBE); so does an index past the list or negative. The handler's copy is
        // released after the push (`CommandPool::ReleaseCommand` 0x0066E3A0 at 0x0066ECF3, the drop here).
        // GetCommandFloat (0x0066EDB0): the same, both pops first (0x0066EDD9, 0x0066EDF9), the float by
        // `CDataArrays::GetFloat` (0x00A5A250 at 0x0066EE12, `CommandData::get_float`) over the exe's layout, where
        // a wait keeps none; a null command skips the read (`JZ` at 0x0066EE08) and pushes the 0.0 stored first
        // (0x0066EDBA), and the copy is released after the push (0x0066EE45).
        // Left: the -0x27E of a push out of memory (0x0066ECE0, 0x0066EE32): `Machine::push` cannot fail.
        let c = script_commands::pop_command(m)?;
        let index = usize::try_from(m.pop_int()?).unwrap_or(usize::MAX);
        m.push(match command {
            GET_COMMAND_INT => Value::Int(c.get_integer(index)),
            GET_COMMAND_FLOAT => Value::Float(c.get_float(index)),
            // A jump to a location's object 0 is its area (0x00670010, `CommandData::object`).
            _ => Value::Object(c.object(index)),
        });
        Ok(())
    }

    // SetCommandResult 0x0065C0B0: handler (DAOLib dev/script_commands). Both pops come first (0x0065C0BD,
    // 0x0065C0DC), then the object, `GetObjectById`'s (0x005D5BE0 at 0x0065C0EF, `World::object_mut`), whose +0x3D4
    // (`command_result`) takes the int as it is (0x0065C0FC); an id not found, or the module's, an area's or the
    // party's, keeps nothing (`JZ` at 0x0065C0F6). Nothing is pushed (0x0065C102 returns 0).
    pub(crate) fn set_command_result(&mut self, m: &mut Machine) -> Result<(), String> {
        let object = m.pop_object()?;
        let result = m.pop_int()?;
        if self.game.world.object(object).is_some()
            && let Some(o) = self.game.world.orders_mut(object)
        {
            o.command_result = result;
        }
        Ok(())
    }

    pub(crate) fn set_command_int(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetCommandInt (0x0066ED10, commands.md): set on the handler's own copy, which it
        // then frees, returning nothing: it changes no command at all.
        script_commands::pop_command(m)?;
        m.pop_int()?;
        m.pop_int()?;
        Ok(())
    }

    // SetCommandFloat (0x0066EE60, commands.md), SetCommandObject (0x0066EFC0): the command with an
    // argument set, returned. All three pops come first (0x0066EE89, 0x0066EEA9, 0x0066EEBD; SetCommandObject's
    // command, object, int at 0x0066EFEB, 0x0066F00B, 0x0066F01F); a null command skips the set (`JZ` at
    // 0x0066EECC, 0x0066F02E) and is returned as it is; the set is on the handler's copy, pushed
    // (`StackPushEngineStructure` 0x00A2D920 at 0x0066EEF0, a new command here) and then released (0x0066EF0C,
    // the drop), so the command the script passed is not changed. A negative index
    // clears the floats and the value is lost (CDataArrays::SetFloat 0x00A5B7D0 compares the index
    // unsigned with the size and resizes to index + 1, 0x00534B10 → the vector resize 0x00533920, a size
    // of 0 for -1: commands.md).
    // Left: the -0x27E of a push out of memory (0x0066EEF9, 0x0066F058): `Machine::push` cannot fail. The set
    // on a command that is there with type 0 (the exe skips only a null pointer, 0x0066F02C): `command_value`
    // and `pop_command` hold type 0 as the null command, and only CommandStartConversation run for an invalid
    // OBJECT_SELF (0x0066E1F0) makes one. SetCommandObject's index below -1 (`CommandData::clear_objects`).
    /// The handler of `SET_COMMAND_FLOAT | SET_COMMAND_OBJECT`.
    pub(crate) fn set_command_float(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        let mut c = script_commands::pop_command(m)?;
        let value = m.pop()?;
        let index = m.pop_int()?;
        if c.kind != 0 {
            match (command, value, usize::try_from(index)) {
                // 0x0066EEDE: CDataArrays::SetFloat on the command's data (`CommandData::set_float`).
                (SET_COMMAND_FLOAT, Value::Float(v), _) => c.set_float(index, v),
                // 0x0066F03D: CDataArrays::SetObject (0x00A5B950) resizes the objects to index + 1 (0 for -1)
                // and loses the value; past the end the gap is the id 0 (`CommandData::set_object`).
                (SET_COMMAND_OBJECT, Value::Object(_), Err(_)) => c.clear_objects(),
                (SET_COMMAND_OBJECT, Value::Object(v), Ok(i)) => c.set_object(i, v),
                (_, v, _) => return Err(format!("SetCommand ({command}) given {v:?}")),
            }
        }
        let v = script_commands::command_value(self.game.world, c);
        m.push(v);
        Ok(())
    }

    // GetPreviousCommand 0x0065BE80: handler (DAOLib dev/script_commands). The object is `GetObjectById`'s
    // (0x005D5BE0 at 0x0065BEB2, `World::object`), and its +0x2C8 (`CCObject::GetPreviousCommand` 0x0073C5E0 at
    // 0x0065BEBD) the command its last end kept; an id not found, or the module's, an area's or the party's, pushes
    // the null command (ESI cleared at 0x0065BEB0), type 0, which `command_value` makes no id for.
    // Left: the -0x27E of a push out of memory (0x0065BEDB): `Machine::push` cannot fail.
    pub(crate) fn get_previous_command(&mut self, m: &mut Machine) -> Result<(), String> {
        let object = m.pop_object()?;
        let c = self
            .game
            .world
            .object(object)
            .and(self.game.world.orders(object))
            .and_then(|o| o.previous.clone())
            .unwrap_or_default();
        let v = script_commands::command_value(self.game.world, c);
        m.push(v);
        Ok(())
    }

    pub(crate) fn remove_command_by_index(&mut self, m: &mut Machine) -> Result<(), String> {
        // RemoveCommandByIndex (0x0065C040, commands.md): the queue alone (index 0 the next
        // waiting), its low 16 bits unsigned; taken out silently, with no end.
        // `CCObject::ForScript_RemoveCommandByIndex` (0x0073CA90, at 0x0065C0A2): the queue (+0x2CC) walked from its
        // front, the index its low 16 bits (`MOVZX` at 0x0073CABF, `queue_index`); the entry erased (0x0073CAF6) and
        // released (`CommandPool::Release` 0x0066DE30, the drop here), nothing past the end. Both pops come first
        // (0x0065C056, 0x0065C074), then the object, `GetObjectById`'s (0x005D5BE0 at 0x0065C093, `World::object_mut`):
        // an id not found, or the module's, an area's or the party's, is changed in nothing (`JZ` at 0x0065C09A).
        // Nothing is pushed (0x0065C0A7 returns 0).
        let object = m.pop_object()?;
        let index = queue_index(m.pop_int()?);
        if self.game.world.object(object).is_some()
            && let Some(o) = self.game.world.orders_mut(object)
            && index < o.commands.len()
        {
            o.commands.remove(index);
        }
        Ok(())
    }

    // ClearCurrentCommand 0x0065BF50: handler (DAOLib dev/script_commands). The object is `GetObjectById`'s
    // (0x005D5BE0 at 0x0065BF77, `World::object`): an id not found, or the module's, an area's or the party's, is
    // cleared of nothing (`JZ` at 0x0065BF7E). Nothing is pushed (0x0065BF8F returns 0).
    pub(crate) fn clear_current_command(&mut self, m: &mut Machine) -> Result<(), String> {
        // `ClearCurrentCommand(-2, 0, 1, 0)` (0x0065BF8A): the command under way ends as cleared
        // (COMMAND_FAILED_COMMAND_CLEARED) unless static (0x0073C759), whatever its step.
        let object = m.pop_object()?;
        if self.game.world.object(object).is_some() {
            let tables = self.game.tables();
            self.game.world.clear_current_command(tables, object, true, false);
        }
        Ok(())
    }

    // GetCommandIsPlayerIssued (0x00651090): the command's +0x10 (read at 0x006510C0), which QueuePlayerCommand sets
    // (`player_issued`), 0 for a script's own and for the null command.
    pub(crate) fn get_command_is_player_issued(&mut self, m: &mut Machine) -> Result<(), String> {
        let c = script_commands::pop_command(m)?;
        m.push(Value::Int(c.player_issued.into())); // CALL 0x006510CA
        Ok(())
    }

    // GetCommandPriority (0x0066EC10): always 0, nothing read.
    pub(crate) fn get_command_priority(&mut self, m: &mut Machine) -> Result<(), String> {
        script_commands::pop_command(m)?;
        m.push(Value::Int(0));
        Ok(())
    }

    // GetLocalCommand 0x00657500: handler (DAOLib dev/script_commands)
    pub(crate) fn get_local_command(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetLocalCommand (`ScriptBackend::ForScript_GetLocalCommand` 0x00703170).
        let object = m.pop_object()?;
        let name = m.pop_string()?;
        // A missing object, table (the party, a map and a pin have none, 0x00657500) or variable pushes the null command
        // (0x00657620: EDI stays 0 on every failure path): type 0, which `command_value` makes no id for.
        let c = self
            .game
            .world
            .kept_script_state(object)
            .and_then(|o| o.locals.commands.get(&*name))
            .cloned()
            .unwrap_or_default();
        let v = script_commands::command_value(self.game.world, c);
        m.push(v);
        Ok(())
    }

    // SetLocalCommand 0x0066E3F0: handler (DAOLib dev/script_commands). All three pops come first (0x0066E43E,
    // 0x0066E469, 0x0066E49A), then the object, `GetGameObjectById`'s (0x005D5840 at 0x0066E4AE): only three classes
    // keep a table, an area by its type byte (4, +0x260 at 0x0066E4C9), the module (3, +0x394 at 0x0066E4DA) and a
    // `CCObject` by its cast (slot +0x18, +0x2E0 at 0x0066E4F4); the party, a world map or a pin, as an id not
    // found, keeps nothing (`ObjectType::has_script_state`). Nothing is pushed (0x0066E54C returns 0).
    pub(crate) fn set_local_command(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetLocalCommand (`ScriptBackend::ForScript_SetLocalCommand` 0x00704020).
        let object = m.pop_object()?;
        let name = m.pop_string()?.to_string();
        let c = script_commands::pop_command(m)?;
        // ForScript_SetLocalCommand (0x00704020): a declared name only (`FindOrCreateVariable` 0x00703BF0 with
        // create 0, `PUSH 0x0` at 0x0066E520), as the other setters; the command stored as a copy (`Command_copy`
        // 0x00741F30 into a new record, `CopyFrom` 0x00741FC0 over one already there).
        let declared_first = self.game.tables().locals_declared_first();
        if let Some(o) = self.game.world.kept_script_state_mut(object) {
            commands::store(&mut o.locals.commands, name, c, declared_first);
        }
        Ok(())
    }
}
