use crate::game::Game;
use crate::game::combat::modal;
use crate::game::commands::{CommandData, PLAYER_COMMAND_ADDED, USE_ABILITY};
use crate::scripting::delivery;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// The add behaviours `CCObject::QueueCommand` (0x0073CD10) switches on, by its chain of decrements from the value
/// (`0073ce64 MOV EAX,[ESP+0x30] / SUB EAX,0x1 / JZ 0x0073ce85` soft, `SUB EAX,0x1 / JZ 0x0073ce7f` hard, `SUB EAX,0x1
/// / JNZ 0x0073ce90` the attack target's, any other nothing); script.ldf names the first three `COMMAND_ADDBEHAVIOR_*`
/// (DONTCLEAR, SOFTCLEAR, HARDCLEAR; DONTCLEAR, 0, clears nothing, as an absent cell does:
/// [`crate::tables::commands::add_behavior`]). No row of commands.gda has the fourth ([`apply_add_behaviour`]).
const ADD_SOFT_CLEAR: i32 = 1;
pub(crate) const ADD_HARD_CLEAR: i32 = ADD_SOFT_CLEAR + 1;
// 0x0073CD10: `0073ce38 CMP dword ptr [ESP+0x30],0x3`, the creature's test of the fourth.
const ADD_BY_TARGET: i32 = 3;

/// QueueCommand's override that reads commands.gda instead of being the behaviour itself (`CMP` -1 before the `JNZ` at
/// 0x0073CDF4): AddCommand's default nOverrideAddBehavior.
const OVERRIDE_FROM_TABLE: i32 = -1;

impl World {
    /// `CCObject::QueueCommand`'s PLAYER_COMMAND_ADDED (0x0073CD10: `RunEventScript` 0x00698960 at 0x0073CDD1) for an
    /// add made with no script machine in hand ([`World::add_command`]): [`player_command_event`] run on the object's
    /// script inside this call ([`World::deliver_now`]).
    pub(crate) fn player_command_added(&mut self, object: u32, kind: i32) {
        self.deliver_now(object, player_command_event(object, kind), None);
    }
}

/// `ClearAllCommands(hard, 0)` (0x0073C930; DAOLib dev/TURN_BASED.md, "A soft
/// ClearAllCommands mid-swing"): the queued commands not static freed, with no
/// COMMAND_COMPLETE; the command under way cleared (`ClearCurrentCommand(-2, 0, hard, 0)`,
/// 0x0073C730: COMMAND_COMPLETE with COMMAND_FAILED_COMMAND_CLEARED) unless static, and, a
/// soft clear, only where its running step is interruptible (`interruptible`) or there is none, a finished command's
/// list being empty (ClearCurrentCommand(result, immediate, a3, a4): cleared where the list is empty, or a3 is 1, or a3
/// is 0 and the first sub-action's +4 is 0; ClearAllCommands(x, y) passes (-2, 0, x, y); DAOLib 7713a03 commands.md).
/// Whether there was anything to clear ([`World::clear_all_commands_with`]).
pub(crate) fn clear(game: &mut Game<'_>, object: u32, hard: bool) -> bool {
    let tables = game.tables();
    game.world.clear_all_commands_with(tables, object, hard, false)
}

/// The add behaviour of a command of `kind` given to an object (QueueCommand, 0x0073CD10):
/// AddCommand's nOverrideAddBehavior unless it is exactly -1 (WR_AddCommand passes -1, its
/// default, so the table's; any other value, a negative one too, is the behaviour, and one
/// other than 1, 2 or 3 clears nothing: `JNZ` at 0x0073CDF4); for -1, commands.gda's (table 94)
/// row of the kind, its `AddBehaviorSelf` where the command under way is of the same kind, else
/// `AddBehavior`; a table with no such row, 0 (`param_4 = 0` before the read, 0x0073CDF5).
fn add_behaviour(world: &World, tables: &dyn Data, object: u32, kind: i32, overridden: i32) -> i32 {
    if overridden != OVERRIDE_FROM_TABLE {
        return overridden; // 0x0073CDF4
    }
    let same = world
        .orders(object)
        .and_then(|o| o.current.as_ref())
        .is_some_and(|c| c.kind == kind);
    if same {
        crate::tables::commands::add_behavior_self(tables, kind)
    } else {
        crate::tables::commands::add_behavior(tables, kind)
    }
}

/// `QueueCommand`'s PLAYER_COMMAND_ADDED (0x0073CD10, `0073cd57 MOV EAX,[EBP+0x10] / TEST EAX,EAX / JZ 0x0073cdd6`, the
/// player-issued word): [`player_command_event`] run at once on the object's script (`RunEventScript` at 0x0073CDD1,
/// [`crate::scripting::commands::Functions::run_event_script`]), before the add behaviour's clear.
fn player_command_added(game: &mut Game<'_>, object: u32, kind: i32) {
    delivery::through_functions(game, |f| f.run_event_script(object, player_command_event(object, kind)));
}

/// `CCObject::QueueCommand`'s clear (0x0073CD10, read 2026-11-06), before the command is added: the add behaviour
/// ([`add_behaviour`]) 1 is `ClearAllCommands(0, 0)`, a soft clear; 2 `ClearAllCommands(1, 0)`, a hard one; 3 a hard
/// clear for a creature whose new command's object 0 is not its attack target (the combat data's +4; decompiled:
/// `if (creature != 0 && param_4 == 3) local_10 = GetObject(0) != *(*(creature + 0xc60) + 4)`, 0x0073CE39..0x0073CE56),
/// else, and for anything not a creature, a soft one; any other value nothing.
fn apply_add_behaviour(game: &mut Game<'_>, object: u32, command: &CommandData, overridden: i32) {
    let hard = match add_behaviour(game.world, game.tables(), object, command.kind, overridden) {
        ADD_SOFT_CLEAR => false,
        ADD_HARD_CLEAR => true,
        ADD_BY_TARGET => game.world.creature(object).is_some_and(|o| {
            let target = o.combat.attack_target().unwrap_or(OBJECT_INVALID);
            command.objects.first().copied().unwrap_or(OBJECT_INVALID) != target
        }),
        _ => return,
    };
    clear(game, object, hard);
}

/// EVENT_TYPE_PLAYER_COMMAND_ADDED (94, `0073cd94 MOV dword ptr [EAX+0x20],0x5e`) for a player's command of `kind`:
/// creator the object, object 0 the object, int 0 the command's type (0x0073CD9B..0x0073CDC5).
fn player_command_event(object: u32, kind: i32) -> crate::scripting::events::EventData {
    let mut event = crate::scripting::events::EventData::new(PLAYER_COMMAND_ADDED);
    event.creator = object;
    event.target = object;
    event.data.set_objects(vec![object]);
    event.data.set_ints(vec![kind]);
    event
}

/// A command queued at the front with an add behaviour given, as the engine's own `QueueNewCommand` does it
/// (`0x0073D000`, then `QueueCommand` `0x0073CD10`): the behaviour's clear first, by the same `ClearAllCommands` the
/// scripts' commands go through ([`clear`]: soft 1, hard 2; static commands stay), then the command in front. The
/// evade's (`0x0073D150`: front, not static, override 2) is one. With no game data an override of -1 reads no row (0,
/// nothing cleared); a caller whose exe passes -1 queues through [`queue_new_command`] with the data. False where there
/// is no such object.
pub fn queue_command_front(world: &mut World, object: u32, command: CommandData, behaviour: i32) -> bool {
    world.with_installed_tables(|f| queue_new_command(&mut f.game, object, command, behaviour, true))
}

/// A command queued at the back with an add behaviour given, as `QueueNewCommand` (`0x0073D000`) with front 0 does it:
/// the behaviour's clear first, then the command at the back (see [`queue_command_front`]). False where there is no
/// such object.
pub(crate) fn queue_command_back(world: &mut World, object: u32, command: CommandData, behaviour: i32) -> bool {
    world.with_installed_tables(|f| queue_new_command(&mut f.game, object, command, behaviour, false))
}

/// The player's order of `kind`, as `CCObject::QueuePlayerCommand` (0x0073D060) queues it: `QueueNewCommand(type,
/// params, front, static 0, player issued 1, override -1)` (`0073d068 PUSH 0x1 / PUSH -0x1 / PUSH 0x1 / PUSH 0x0 / PUSH
/// EAX`) marks it the player's (+0x10, `player_issued`) and hands it to `QueueCommand` (0x0073CD10) with the override
/// -1, so commands.gda's add behaviour of its type, read through the game's tables, is applied before it goes in the
/// queue ([`queue_new_command`]). An ability order (`Orders::UseAbility` 0x007F6690; row 25, Use Ability) so
/// hard-clears what the creature was doing, the Wait the party's AI gives an idle controlled creature among it
/// (`AI_SetPartyAllowedToAttack`, ai_main_h_2.nss:3357-3378), and behind an ability under way soft-clears the queue and
/// waits for it (DAOLib 09f508f dev/PARTY.md, "The order clears what the creature is doing"); `Orders::Attack`
/// (0x007F6410) passes front 1, its row 1 soft-clearing. PLAYER_COMMAND_ADDED (94) is raised ahead of the clear. False
/// where there is no such object.
pub fn queue_player_command(game: &mut Game<'_>, object: u32, mut command: CommandData, front: bool) -> bool {
    command.player_issued = true;
    queue_new_command_from(game, object, command, -1, front, crate::modding::CommandSource::Player)
}

/// A test fixture of commands.gda's (table 94) add behaviour columns, the install's 43 rows as Ghilana reads them
/// (core's 2da.erf, commands.gda): AddBehavior and AddBehaviorSelf both 2 for rows 9, 10, 18, 20, 21, 22, 32, 33, 37,
/// 38 and 40; 2 and 1 for rows 25 and 31; 0 for row 0; 1 for every other.
#[cfg(test)]
pub(crate) struct CommandsGda;

#[cfg(test)]
impl crate::world::game::Data for CommandsGda {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        if table != crate::tables::commands::ID || !(0..=42).contains(&row) {
            return None;
        }
        let (add, own) = match row {
            0 => (0, 0),
            9 | 10 | 18 | 20 | 21 | 22 | 32 | 33 | 37 | 38 | 40 => (2, 2),
            25 | 31 => (2, 1),
            _ => (1, 1),
        };
        match column {
            "AddBehavior" => Some(add),
            "AddBehaviorSelf" => Some(own),
            _ => None,
        }
    }
}

/// `CCObject::QueueNewCommand` (0x0073D000): the command made new, with a new id (`player_issued` its fifth argument),
/// and handed to [`queue_command`]. False where there is no such object.
pub fn queue_new_command(game: &mut Game<'_>, object: u32, command: CommandData, behaviour: i32, front: bool) -> bool {
    let source = if command.player_issued {
        crate::modding::CommandSource::Player
    } else {
        crate::modding::CommandSource::Engine
    };
    queue_new_command_from(game, object, command, behaviour, front, source)
}

fn queue_new_command_from(
    game: &mut Game<'_>,
    object: u32,
    mut command: CommandData,
    behaviour: i32,
    front: bool,
    source: crate::modding::CommandSource,
) -> bool {
    if game.world.get(object).is_none() {
        return false;
    }
    command.id = game.world.next_command_id();
    enqueue(game, object, command, behaviour, front, source)
}

/// `AddCommand` script command entry point: marks non-player commands with [`CommandSource::Script`].
pub(crate) fn queue_script_command(
    game: &mut Game<'_>,
    object: u32,
    command: CommandData,
    behaviour: i32,
    front: bool,
) -> bool {
    if game.world.get(object).is_none() {
        return false;
    }
    let source = if command.player_issued {
        crate::modding::CommandSource::Player
    } else {
        crate::modding::CommandSource::Script
    };
    enqueue(game, object, command, behaviour, front, source)
}

fn enqueue(
    game: &mut Game<'_>,
    object: u32,
    command: CommandData,
    behaviour: i32,
    front: bool,
    source: crate::modding::CommandSource,
) -> bool {
    let decision = {
        let tables = game.tables();
        game.world.evaluate_command_gates(tables, object, &command, source)
    };
    match decision {
        crate::modding::CommandDecision::Allow => {}
        crate::modding::CommandDecision::Block => return false,
        crate::modding::CommandDecision::HoldConjure => {
            game.world.effect_clock_mut().set_conjure_held(object, true);
        }
    }
    if command.player_issued {
        player_command_added(game, object, command.kind);
    }
    apply_add_behaviour(game, object, &command, behaviour);
    let Some(o) = game.world.get(object) else {
        return false;
    };
    let ability = (command.kind == USE_ABILITY && o.kind == ObjectType::Creature).then(|| command.int(0));
    let Some(o) = game.world.orders_mut(object) else {
        return false;
    };
    if front {
        o.commands.push_front(command);
    } else {
        o.commands.push_back(command);
    }
    if let Some(ability) = ability {
        modal::queued_ability_check(game, object, ability); // CALL 0x0073CEF3
    }
    true
}
