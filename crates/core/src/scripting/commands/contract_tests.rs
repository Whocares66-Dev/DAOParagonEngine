//! The exe's contract for a command's arguments, a command a family: `CVirtualMachine::RunScriptChunk`'s ACTION
//! (0x00A301B0, the call at 0x00A30994) hands `CVirtualMachineCommands::ExecuteCommand` (0x0064DD60) the command's number
//! and the instruction's count byte, which calls the handler with both and checks neither; the handler pops what its own
//! code pops with the typed pops (`StackPopInteger` 0x00A2F3C0 and its like: a cell of another type, or no cell, answers
//! 0 and leaves the stack as it was) and answers -639 on a failed pop, which stops the script (`JL` at 0x00A30998).
//! Each row's cells and push are its handler's own calls in order, from the stored disassembly at the address given.

use crate::scripting::commands::names::{
    ADD_GENERAL_SCOREBOARD_ENTRY, ADD_ITEM_VISUAL_EFFECT, BEGIN_TRAINING_STEP, CLEAR_ALL_COMMANDS,
    CLEAR_AMBIENT_DIALOGS, DESTROY_OBJECT, DO_AREA_TRANSITION, ENABLE_WEAPON_TRAIL, ENABLEV_EVENT, EVENT,
    GET_ATTACK_IMPACT_DAMAGE_EFFECT, GET_LOCAL_EVENT, GET_LOCAL_RESOURCE, GET_M2DA_ROW_ID_FROM_ROW_INDEX,
    GET_OBJECT_BY_TAG, GET_PLOT_FLAG_NAME, GET_TEAM, GET_TLK_TABLE_STRING, INCREMENT_ACHIEVEMENT_COUNT_BY_ID,
    INSERT_STRING, INT_TO_FLOAT, INTERACT_WITH_OBJECT, IS_HERO, LOAD_ITEMS_FROM_TEMPLATE, LOG_TRACE, POW, PRINT_FLOAT,
    READ_INI_ENTRY, REQUEST_TARGET, SET_APPEARANCE_TYPE, SET_ATMOSPHERE_RGB, SET_AUTO_LEVEL_UP, SET_COOLDOWN,
    SET_CREATURE_PROPERTY, SET_FACING_OBJECT, SET_LOAD_HINT, SET_LOC_NAME, SET_PLACEABLE_ACTION_RESULT,
    SET_PLOT_ACTION_COOLDOWN, SET_QUICKSLOT, SET_STORY_PLOT, SET_TACTIC_ENTRY, SHOW_POPUP, SWITCH_WEAPON_SET,
    TRIGGER_PERCEPTION, UPDATE_CREATURE_PROPERTY, UPDATE_THREAT_TABLE, UT_GET_NEAREST_OBJECT_BY_TAG, VECTOR,
};
use crate::scripting::machine::{Host, Machine};
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::World;
use std::sync::Arc;

/// A cell a handler pops: the typed pop it calls.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Cell {
    Int,
    Float,
    Str,
    Object,
}

impl Cell {
    /// A cell of this type that names nothing: 0, 0.0, the empty string, OBJECT_INVALID.
    fn value(self) -> Value {
        match self {
            Cell::Int => Value::Int(0),
            Cell::Float => Value::Float(0.0),
            Cell::Str => Value::String(Arc::from("")),
            Cell::Object => Value::Object(OBJECT_INVALID),
        }
    }

    /// A cell of another type than this one.
    fn other(self) -> Value {
        match self {
            Cell::Int => Value::Float(0.0),
            _ => Value::Int(0),
        }
    }
}

/// A family's command: its folder and file under scripting/commands, the command, the cells its handler pops in order
/// (the first popped first) and how many cells it pushes.
struct Contract {
    family: &'static str,
    command: u16,
    pops: &'static [Cell],
    pushes: usize,
}

use Cell::{Float, Int, Object, Str};

const CONTRACTS: &[Contract] = &[
    // 0x00664840
    Contract {
        family: "machine/scripts",
        command: REQUEST_TARGET,
        pops: &[Int, Float, Float, Int, Object, Str],
        pushes: 0,
    },
    // 0x0064DFA0
    Contract {
        family: "machine/printing",
        command: PRINT_FLOAT,
        pops: &[Float, Int, Int, Int],
        pushes: 0,
    },
    // 0x0064F3A0
    Contract {
        family: "machine/conversions",
        command: INT_TO_FLOAT,
        pops: &[Int],
        pushes: 1,
    },
    // 0x006571F0
    Contract {
        family: "machine/local_variables",
        command: GET_LOCAL_EVENT,
        pops: &[Object, Str],
        pushes: 1,
    },
    // 0x006597E0
    Contract {
        family: "machine/object_identity",
        command: GET_OBJECT_BY_TAG,
        pops: &[Str, Int],
        pushes: 1,
    },
    // 0x006580D0
    Contract {
        family: "machine/events",
        command: EVENT,
        pops: &[Int],
        pushes: 1,
    },
    // 0x00665B20
    Contract {
        family: "world/plots",
        command: SET_PLOT_ACTION_COOLDOWN,
        pops: &[Int, Float, Int, Object, Str],
        pushes: 0,
    },
    // 0x0065EEC0
    Contract {
        family: "world/placeable_fields",
        command: SET_PLACEABLE_ACTION_RESULT,
        pops: &[Object, Int, Int, Int],
        pushes: 0,
    },
    // 0x0066DB20
    Contract {
        family: "world/search",
        command: UT_GET_NEAREST_OBJECT_BY_TAG,
        pops: &[Object, Str, Int],
        pushes: 1,
    },
    // 0x0066E570
    Contract {
        family: "world/identity",
        command: GET_TEAM,
        pops: &[Int, Int],
        pushes: 1,
    },
    // 0x006599E0
    Contract {
        family: "world/creation",
        command: DESTROY_OBJECT,
        pops: &[Object, Int],
        pushes: 0,
    },
    // 0x00655790
    Contract {
        family: "world/position",
        command: SET_FACING_OBJECT,
        pops: &[Object, Object, Int],
        pushes: 0,
    },
    // 0x0065F5F0
    Contract {
        family: "world/area_transition",
        command: DO_AREA_TRANSITION,
        pops: &[Str, Str],
        pushes: 1,
    },
    // 0x006510F0
    Contract {
        family: "world/conversation",
        command: CLEAR_AMBIENT_DIALOGS,
        pops: &[Object],
        pushes: 1,
    },
    // 0x00657980
    Contract {
        family: "world/variables",
        command: GET_LOCAL_RESOURCE,
        pops: &[Object, Str],
        pushes: 1,
    },
    // 0x006543B0
    Contract {
        family: "world/tables",
        command: GET_M2DA_ROW_ID_FROM_ROW_INDEX,
        pops: &[Int, Int, Str],
        pushes: 1,
    },
    // 0x00664D60
    Contract {
        family: "gui/atmosphere",
        command: SET_ATMOSPHERE_RGB,
        pops: &[Int, Float, Float, Float],
        pushes: 0,
    },
    // 0x00663210
    Contract {
        family: "gui/scoreboard",
        command: ADD_GENERAL_SCOREBOARD_ENTRY,
        pops: &[Str, Int, Int, Int, Int, Int],
        pushes: 0,
    },
    // 0x00664440
    Contract {
        family: "gui/maps",
        command: SET_LOC_NAME,
        pops: &[Object, Int],
        pushes: 0,
    },
    // 0x00663DA0
    Contract {
        family: "gui/journal",
        command: SET_STORY_PLOT,
        pops: &[Str],
        pushes: 0,
    },
    // 0x00663760
    Contract {
        family: "gui/training",
        command: BEGIN_TRAINING_STEP,
        pops: &[Int, Int, Int],
        pushes: 0,
    },
    // 0x0066B900
    Contract {
        family: "gui/levelling",
        command: SET_AUTO_LEVEL_UP,
        pops: &[Object, Int],
        pushes: 0,
    },
    // 0x00651E20
    Contract {
        family: "gui/achievements",
        command: INCREMENT_ACHIEVEMENT_COUNT_BY_ID,
        pops: &[Int, Int],
        pushes: 1,
    },
    // 0x0065E420
    Contract {
        family: "gui/creatures",
        command: ENABLE_WEAPON_TRAIL,
        pops: &[Object, Int],
        pushes: 0,
    },
    // 0x00660EE0
    Contract {
        family: "gui/screens",
        command: SET_LOAD_HINT,
        pops: &[Int, Int],
        pushes: 0,
    },
    // 0x00674E90
    Contract {
        family: "gui/system",
        command: READ_INI_ENTRY,
        pops: &[Str, Str],
        pushes: 1,
    },
    // 0x00663810
    Contract {
        family: "gui/messages",
        command: SHOW_POPUP,
        pops: &[Int, Int, Object, Int, Int],
        pushes: 0,
    },
    // 0x0064F0A0
    Contract {
        family: "creature_commands/locations",
        command: VECTOR,
        pops: &[Float, Float, Float],
        pushes: 3, // one StackPushVector (0x00A2D6D0): three float cells
    },
    // 0x0065BDE0
    Contract {
        family: "creature_commands/command_queue",
        command: CLEAR_ALL_COMMANDS,
        pops: &[Object, Int],
        pushes: 1,
    },
    // 0x0065C110
    Contract {
        family: "creature_commands/constructors",
        command: INTERACT_WITH_OBJECT,
        pops: &[Object, Object, Int, Int, Int, Int, Int],
        pushes: 0,
    },
    // 0x00658CC0
    Contract {
        family: "creature_commands/events",
        command: ENABLEV_EVENT,
        pops: &[Object, Int, Int],
        pushes: 0,
    },
    // 0x006699C0
    Contract {
        family: "combat/properties",
        command: UPDATE_CREATURE_PROPERTY,
        pops: &[Object, Int, Float, Int],
        pushes: 0,
    },
    // 0x00659EE0
    Contract {
        family: "combat/threat",
        command: UPDATE_THREAT_TABLE,
        pops: &[Object, Object, Float],
        pushes: 0,
    },
    // 0x0065A7B0
    Contract {
        family: "combat/perception",
        command: TRIGGER_PERCEPTION,
        pops: &[Object, Object],
        pushes: 1,
    },
    // 0x0066A150
    Contract {
        family: "combat/abilities",
        command: SET_COOLDOWN,
        pops: &[Object, Int, Float, Str],
        pushes: 0,
    },
    // 0x006615F0
    Contract {
        family: "combat/tactics",
        command: SET_TACTIC_ENTRY,
        pops: &[Object, Int, Int, Int, Int, Int, Int],
        pushes: 0,
    },
    // 0x0065CCC0
    Contract {
        family: "combat/weapons",
        command: SWITCH_WEAPON_SET,
        pops: &[Object, Int],
        pushes: 0,
    },
    // 0x00674C80
    Contract {
        family: "combat/creature_state",
        command: SET_APPEARANCE_TYPE,
        pops: &[Object, Int, Int],
        pushes: 0,
    },
    // 0x0065D4A0
    Contract {
        family: "items/properties",
        command: ADD_ITEM_VISUAL_EFFECT,
        pops: &[Object, Int],
        pushes: 0,
    },
    // 0x0065D8A0
    Contract {
        family: "items/inventory",
        command: LOAD_ITEMS_FROM_TEMPLATE,
        pops: &[Object, Str, Int],
        pushes: 0,
    },
    // 0x0065E180
    Contract {
        family: "combat/attacks",
        command: GET_ATTACK_IMPACT_DAMAGE_EFFECT,
        pops: &[Object, Int],
        pushes: 1,
    },
    // 0x0066B690
    Contract {
        family: "gui/quickslots",
        command: SET_QUICKSLOT,
        pops: &[Object, Int, Int, Str],
        pushes: 0,
    },
    // 0x0064EF00
    Contract {
        family: "machine/maths",
        command: POW,
        pops: &[Float, Float],
        pushes: 1,
    },
    // 0x006502B0
    Contract {
        family: "machine/strings",
        command: INSERT_STRING,
        pops: &[Str, Str, Int],
        pushes: 1,
    },
    // 0x00660A20
    Contract {
        family: "world/party_members",
        command: IS_HERO,
        pops: &[Object],
        pushes: 1,
    },
    // 0x00669890
    Contract {
        family: "world/creature_values",
        command: SET_CREATURE_PROPERTY,
        pops: &[Object, Int, Float, Int],
        pushes: 0,
    },
    // 0x006688A0
    Contract {
        family: "world/game_state",
        command: LOG_TRACE,
        pops: &[Int, Str, Object],
        pushes: 0,
    },
    // 0x0065FFB0
    Contract {
        family: "world/plot_flags",
        command: GET_PLOT_FLAG_NAME,
        pops: &[Str, Int],
        pushes: 1,
    },
    // 0x00654B50
    Contract {
        family: "world/table_cells",
        command: GET_TLK_TABLE_STRING,
        pops: &[Int, Int],
        pushes: 1,
    },
];

/// The rows whose handler tests the call's count before its last pop (`CMP argc,N` and a jump over the pop: the
/// addresses are at each handler's pop): that cell is taken at the full count alone.
const COUNT_READERS: &[u16] = &[
    SET_PLOT_ACTION_COOLDOWN,
    GET_TEAM,
    SET_FACING_OBJECT,
    GET_M2DA_ROW_ID_FROM_ROW_INDEX,
    BEGIN_TRAINING_STEP,
    SET_LOAD_HINT,
    SET_COOLDOWN,
    SET_QUICKSLOT,
    SHOW_POPUP,
    SET_APPEARANCE_TYPE,
];

/// The cell left under a command's arguments by the script that called it.
const BELOW: i32 = 77;

/// The command run with `count` as the instruction's count over the cell [`BELOW`] and `cells` (the last on top).
fn run(c: &Contract, cells: Vec<Value>, count: u8) -> (Result<(), String>, Vec<Value>) {
    let mut world = World::default();
    let mut machine = Machine::default();
    machine.push(Value::Int(BELOW));
    for v in cells {
        machine.push(v);
    }
    let result = Host::call(
        &mut crate::scripting::delivery::functions(&mut world),
        &mut machine,
        c.command,
        count,
    );
    (result, machine.stack().to_vec())
}

/// The handler's cells as a script pushes them: the first popped last, so on top.
fn cells(c: &Contract) -> Vec<Value> {
    c.pops.iter().rev().map(|p| p.value()).collect()
}

/// Every family that fails `holds`, with what it gave: a test names them all at once.
fn failing(holds: impl Fn(&Contract) -> Result<(), String>) -> Vec<String> {
    CONTRACTS
        .iter()
        .filter_map(|c| holds(c).err().map(|e| format!("{}: {e}", c.family)))
        .collect()
}

/// A first pop that finds a cell of another type fails the command: the typed pop answers 0 (0x00A2F3C0: the type
/// test) and the handler answers -639.
#[test]
fn a_cell_of_the_wrong_type_fails_the_command() {
    let failures = failing(|c| {
        let mut given = cells(c);
        *given.last_mut().unwrap() = c.pops[0].other();
        match run(c, given, c.pops.len() as u8) {
            (Err(_), _) => Ok(()),
            (Ok(()), stack) => Err(format!("ran, leaving {stack:?}")),
        }
    });
    assert!(failures.is_empty(), "{failures:#?}");
}

/// The typed pop that fails takes nothing: the type is tested before `CVirtualMachineStack::Truncate` (0x00A2F3C0), so
/// the cell of another type is still on the stack when the handler answers -639.
#[test]
fn a_cell_of_the_wrong_type_stays_on_the_stack() {
    let failures = failing(|c| {
        let mut given = cells(c);
        *given.last_mut().unwrap() = c.pops[0].other();
        let wanted = given.len() + 1;
        let (_, stack) = run(c, given, c.pops.len() as u8);
        if stack.len() == wanted {
            Ok(())
        } else {
            Err(format!("left {stack:?}"))
        }
    });
    assert!(failures.is_empty(), "{failures:#?}");
}

/// What a full run of the handler leaves: the caller's cell and the handler's push.
fn ran_whole(c: &Contract, result: Result<(), String>, stack: Vec<Value>) -> Result<(), String> {
    result?;
    if stack.len() == 1 + c.pushes && stack[0] == Value::Int(BELOW) {
        Ok(())
    } else {
        Err(format!("left {stack:?}"))
    }
}

/// A count above the handler's own pops changes nothing: the handler takes its cells and the rest stay where they were.
#[test]
fn a_count_above_the_handlers_pops_is_not_looked_at() {
    let failures = failing(|c| {
        let (result, stack) = run(c, cells(c), c.pops.len() as u8 + 1);
        ran_whole(c, result, stack)
    });
    assert!(failures.is_empty(), "{failures:#?}");
}

/// A count below the handler's own pops changes nothing either: the handler pops what its code pops, whatever the count.
#[test]
fn a_count_below_the_handlers_pops_is_not_looked_at() {
    let failures = failing(|c| {
        if COUNT_READERS.contains(&c.command) {
            return Ok(());
        }
        let (result, stack) = run(c, cells(c), c.pops.len() as u8 - 1);
        ran_whole(c, result, stack)
    });
    assert!(failures.is_empty(), "{failures:#?}");
}

/// With fewer cells than it pops, the handler takes the caller's cell beneath where its type fits and fails where it
/// does not: nothing guards the cells under a call.
#[test]
fn a_handler_short_of_cells_pops_the_callers() {
    let failures = failing(|c| {
        if COUNT_READERS.contains(&c.command) {
            return Ok(());
        }
        let mut given = cells(c);
        given.remove(0); // the last popped is missing: that pop meets BELOW, an int
        let (result, stack) = run(c, given, c.pops.len() as u8 - 1);
        match (*c.pops.last().unwrap() == Int, result) {
            (true, Ok(())) if stack.len() == c.pushes => Ok(()),
            (false, Err(_)) => Ok(()),
            (_, result) => Err(format!("{result:?}, leaving {stack:?}")),
        }
    });
    assert!(failures.is_empty(), "{failures:#?}");
}

/// A handler that tests the count takes its last cell at the full count and leaves it at one less, running whole
/// either way: the argument it did not pop keeps the value the handler began with.
#[test]
fn a_handler_that_tests_the_count_leaves_its_last_cell_at_a_shorter_count() {
    let failures = failing(|c| {
        if !COUNT_READERS.contains(&c.command) {
            return Ok(());
        }
        let (result, stack) = run(c, cells(c), c.pops.len() as u8);
        ran_whole(c, result, stack)?;
        let (result, stack) = run(c, cells(c), c.pops.len() as u8 - 1);
        result?;
        let last = c.pops.last().unwrap().value();
        if stack.len() == 2 + c.pushes && stack[0] == Value::Int(BELOW) && stack[1] == last {
            Ok(())
        } else {
            Err(format!("left {stack:?}"))
        }
    });
    assert!(failures.is_empty(), "{failures:#?}");
}

/// The numbers `CVirtualMachineCommands::InitializeCommands` (0x00675210) registers with a null handler (`PUSH 0x0` before
/// the number's push and the call of 0x0064DD40): 135.
const NULL_HANDLERS: [u16; 135] = [
    93, 94, 249, 250, 251, 255, 256, 257, 258, 259, 260, 261, 262, 265, 266, 267, 268, 271, 272, 274, 277, 278, 280,
    281, 282, 283, 284, 285, 288, 289, 290, 292, 293, 294, 297, 298, 302, 402, 407, 412, 414, 415, 417, 418, 419, 420,
    421, 422, 423, 424, 425, 426, 427, 428, 429, 430, 431, 432, 437, 439, 441, 442, 472, 473, 474, 475, 476, 482, 483,
    489, 490, 491, 492, 493, 494, 495, 496, 497, 498, 499, 501, 503, 505, 506, 507, 508, 509, 510, 511, 512, 514, 515,
    516, 517, 518, 519, 520, 521, 523, 524, 531, 532, 537, 542, 543, 548, 549, 552, 553, 554, 555, 558, 564, 565, 567,
    568, 570, 571, 572, 573, 574, 575, 576, 577, 583, 584, 588, 589, 590, 591, 592, 649, 650, 664, 666,
];

/// The numbers below 863 that `InitializeCommands` never registers, their slots null as the table was made: 36.
const NEVER_REGISTERED: [u16; 36] = [
    10, 65, 68, 71, 74, 77, 80, 86, 89, 92, 95, 142, 163, 225, 247, 279, 527, 528, 556, 557, 651, 654, 668, 670, 671,
    678, 679, 692, 709, 710, 711, 717, 718, 729, 785, 786,
];

/// `ExecuteCommand` (0x0064DD60) answers -642 for a null slot before the handler (`JZ` at 0x0064DD76), and for a number at
/// or past the table's bound 0x35F (`JGE` at 0x0064DD64): the script fails and no cell is taken.
#[test]
fn a_number_with_no_handler_fails_the_script_and_pops_nothing() {
    let cells = vec![
        Value::Int(0),
        Value::Object(OBJECT_INVALID),
        Value::Int(0),
        Value::Int(0),
    ];
    let table_bound = 0x35F;
    let mut wrong = Vec::new();
    for &command in NULL_HANDLERS
        .iter()
        .chain(&NEVER_REGISTERED)
        .chain(&[table_bound, u16::MAX])
    {
        let mut world = World::default();
        let mut f = crate::scripting::delivery::functions(&mut world);
        let mut m = Machine::default();
        for c in &cells {
            m.push(c.clone());
        }
        let result = f.call(&mut m, command, 2);
        if result.is_ok() || m.stack() != cells {
            wrong.push(command);
        }
    }
    assert!(wrong.is_empty(), "handled here, null in the exe: {wrong:?}");
}

/// The handlers that test the call's count before a pop, a row a command: the cells popped whatever the count, then
/// each cell popped only for a count above the number beside it (`CMP count,N` and a jump over the pop, in the handler
/// at the address given). Rows whose cells include a location, an effect, a resource or an array are `WORLD_READERS`, below.
mod count_readers {
    use super::{BELOW, Cell, Cell::Int, Cell::Object, Cell::Str};
    use crate::scripting::commands::names as n;
    use crate::scripting::commands::{OBJECT_PROPERTY_GETTERS, OBJECT_PROPERTY_SETTERS};
    use crate::scripting::machine::{Host, Machine};
    use crate::scripting::value::Value;
    use crate::world::World;
    use std::sync::Arc;

    struct Reader {
        command: u16,
        fixed: &'static [Cell],
        above: &'static [(u8, Cell)],
    }

    const fn reader(command: u16, fixed: &'static [Cell], above: &'static [(u8, Cell)]) -> Reader {
        Reader { command, fixed, above }
    }

    /// A resource cell, which [`Cell`] has no variant for: the rows that pop one name it here.
    const RESOURCE: Cell = Cell::Str;

    const READERS: &[Reader] = &[
        reader(n::GET_FACING, &[Object], &[(1, Int)]),              // 0x00655090
        reader(n::SET_FACING, &[Object, Cell::Float], &[(2, Int)]), // 0x006551D0
        reader(n::SET_OBJECT_ACTIVE, &[Object, Int], &[(2, Int), (3, Int)]), // 0x006618B0
        reader(n::SET_APPEARANCE_TYPE, &[Object, Int], &[(2, Int)]), // 0x00674C80
        reader(n::SHOW_POPUP, &[Int, Int, Object], &[(3, Int), (4, Int)]), // 0x00663810
        reader(n::OPEN_INVENTORY, &[Object, Object], &[(2, Int)]),  // 0x0065FA40
        reader(n::HAS_ABILITY, &[Object, Int], &[(2, Int)]),        // 0x00669AB0
        reader(n::ADD_ABILITY, &[Object, Int], &[(2, Int)]),        // 0x00669AB0
        reader(n::REMOVE_ABILITY, &[Object, Int], &[(2, Int)]),     // 0x00669AB0
        reader(n::GET_NEAREST_OBJECT, &[Object, Int, Int, Int, Int], &[(5, Int)]), // 0x00671510
        reader(
            n::GET_NEAREST_OBJECT_BY_TAG,
            &[Object, Str, Int, Int, Int, Int],
            &[(6, Int)],
        ), // 0x00671510
        reader(
            n::GET_NEAREST_OBJECT_BY_GROUP,
            &[Object, Int, Int, Int, Int, Int],
            &[(6, Int)],
        ), // 0x00671510
        reader(
            n::GET_NEAREST_OBJECT_BY_HOSTILITY,
            &[Object, Int, Int, Int, Int, Int],
            &[(6, Int)],
        ), // 0x00671510
        reader(n::COMMAND_ATTACK, &[Object], &[(1, Int)]),          // 0x0066E710
        reader(n::COMMAND_PLAY_ANIMATION, &[Int], &[(1, Int), (2, Int), (3, Int)]), // 0x0066FC20
        reader(n::COMMAND_START_CONVERSATION, &[Object], &[(1, RESOURCE)]), // 0x0066E1F0
        reader(n::SET_NUM_TACTICS, &[Object, Int], &[(2, Int)]),    // 0x0066D600
        reader(n::GET_EFFECTS, &[Object, Int, Int], &[(3, Object), (4, Int), (5, Int)]), // 0x00673D70
        reader(
            n::GET_HAS_EFFECTS,
            &[Object, Int, Int],
            &[(3, Object), (4, Int), (5, Int)],
        ), // 0x00673D70
        reader(n::GET_EFFECTS_BY_CREATOR, &[Object, Int], &[(2, Int)]), // 0x00673FB0
        reader(n::BEGIN_CONVERSATION, &[], &[(0, Object), (0, Object), (0, RESOURCE)]), // 0x0065D9A0
        reader(
            n::TAKE_SCREENSHOT,
            &[],
            &[(0, Int), (0, Int), (0, Int), (0, Int), (0, Str)],
        ), // 0x00653700
        reader(n::SCREENSHOT, &[Str, Str], &[(2, Int)]),            // 0x0064E7B0
        reader(n::OPEN_JOURNAL_PRC_TAB, &[], &[(0, Str)]),          // 0x00666CB0
    ];

    fn value(cell: Cell, resource: bool) -> Value {
        if resource {
            Value::Resource(Arc::from(""))
        } else {
            cell.value()
        }
    }

    /// The command run at `count` over [`BELOW`] and exactly the cells its handler pops at that count: what is wrong,
    /// if the handler fails or leaves the caller's cell touched or a cell of its own behind.
    fn check(r: &Reader, count: u8) -> Option<String> {
        let resource_at = |i: usize| {
            matches!(r.command, n::COMMAND_START_CONVERSATION if i == 1)
                || matches!(r.command, n::BEGIN_CONVERSATION if i == 2)
        };
        let popped: Vec<Cell> = r
            .fixed
            .iter()
            .copied()
            .chain(r.above.iter().filter(|(above, _)| count > *above).map(|(_, c)| *c))
            .collect();
        let mut world = World::default();
        let mut machine = Machine::default();
        machine.push(Value::Int(BELOW));
        for (i, cell) in popped.iter().enumerate().rev() {
            machine.push(value(*cell, resource_at(i)));
        }
        let result = Host::call(
            &mut crate::scripting::delivery::functions(&mut world),
            &mut machine,
            r.command,
            count,
        );
        let stack = machine.stack();
        let whole = result.is_ok() && stack.len() <= 2 && stack.first() == Some(&Value::Int(BELOW));
        (!whole).then(|| format!("command {} at count {count}: {result:?}, left {stack:?}", r.command))
    }

    /// Every count a row distinguishes: the fixed cells alone, and one past each number a cell is popped above.
    fn counts(r: &Reader) -> Vec<u8> {
        let mut counts = vec![r.fixed.len() as u8];
        counts.extend(r.above.iter().map(|(above, _)| above + 1));
        counts.sort_unstable();
        counts.dedup();
        counts
    }

    /// A handler that tests the count pops, at each count, its fixed cells and the cells that count is above, and no
    /// other: the caller's cell below them is where it was.
    #[test]
    fn a_handler_pops_the_cells_its_count_calls_for_and_no_other() {
        let wrong: Vec<String> = READERS
            .iter()
            .flat_map(|r| counts(r).into_iter().filter_map(move |count| check(r, count)))
            .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// `ScriptCommand::GetObjectProperty` (0x00668A20) pops the object, then an integer for more than 1 argument and
    /// another for more than 2, for every command it serves.
    #[test]
    fn get_object_property_0x00668a20_pops_by_the_count_for_each_of_its_commands() {
        let wrong: Vec<String> = OBJECT_PROPERTY_GETTERS
            .iter()
            .map(|&command| reader(command, &[Object], &[(1, Int), (2, Int)]))
            .flat_map(|r| [1, 2, 3].into_iter().filter_map(move |count| check(&r, count)))
            .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// `ScriptCommand::SetObjectProperty` (0x0066BE50) pops the object, then the value for more than 1 argument, for
    /// every command it serves.
    #[test]
    fn set_object_property_0x0066be50_pops_by_the_count_for_each_of_its_commands() {
        let wrong: Vec<String> = OBJECT_PROPERTY_SETTERS
            .iter()
            .map(|&command| reader(command, &[Object], &[(1, Int)]))
            .flat_map(|r| [1, 2].into_iter().filter_map(move |count| check(&r, count)))
            .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// A cell of a reader whose cells need a world: a plain one, or one the world keeps.
    #[derive(Clone, Copy)]
    enum Made {
        Plain(Cell),
        Resource,
        Location,
        Effect,
        Objects,
    }

    use Made::{Effect, Location, Objects, Plain, Resource};

    struct WorldReader {
        command: u16,
        fixed: &'static [Made],
        above: &'static [(u8, Made)],
    }

    /// The count readers whose cells include a location, an effect, a resource or an object array: the cells popped
    /// whatever the count, then the cell popped only for a count above the number beside it, in the handler at the
    /// address given.
    const WORLD_READERS: &[WorldReader] = &[
        // GetObjectsInShape, 0x00670EB0: the exclude-dead flag above 6 (`6 < count` for 0x2A1).
        WorldReader {
            command: n::GET_OBJECTS_IN_SHAPE,
            fixed: &[
                Plain(Int),
                Plain(Int),
                Location,
                Plain(Cell::Float),
                Plain(Cell::Float),
                Plain(Cell::Float),
            ],
            above: &[(6, Plain(Int))],
        },
        // FilterObjectsInShape, 0x00670EB0: the array first, the flag above 7 (`7 < count` for 0xC5).
        WorldReader {
            command: n::FILTER_OBJECTS_IN_SHAPE,
            fixed: &[
                Objects,
                Plain(Int),
                Plain(Int),
                Location,
                Plain(Cell::Float),
                Plain(Cell::Float),
                Plain(Cell::Float),
            ],
            above: &[(7, Plain(Int))],
        },
        // CreateObject, 0x00669550: bNoPermDeath above 5.
        WorldReader {
            command: n::CREATE_OBJECT,
            fixed: &[Plain(Int), Resource, Location, Plain(Str), Plain(Int)],
            above: &[(5, Plain(Int))],
        },
        // CreateItemOnObject, 0x00673630: bDroppable above 5.
        WorldReader {
            command: n::CREATE_ITEM_ON_OBJECT,
            fixed: &[Resource, Plain(Object), Plain(Int), Plain(Str), Plain(Int)],
            above: &[(5, Plain(Int))],
        },
        // CommandMoveToLocation, 0x0066F080: bDeactivateAtEnd above 2.
        WorldReader {
            command: n::COMMAND_MOVE_TO_LOCATION,
            fixed: &[Location, Plain(Int)],
            above: &[(2, Plain(Int))],
        },
        // Engine_ApplyEffectAtLocation, 0x0065C830: the ability above 5.
        WorldReader {
            command: n::ENGINE_APPLY_EFFECT_AT_LOCATION,
            fixed: &[Plain(Int), Effect, Location, Plain(Cell::Float), Plain(Object)],
            above: &[(5, Plain(Int))],
        },
        // SetIndividualImpactAOEEvent, 0x0065C580: the delay above 4.
        WorldReader {
            command: n::SET_INDIVIDUAL_IMPACT_AOE_EVENT,
            fixed: &[Plain(Object), Plain(Object), Plain(Int), Location],
            above: &[(4, Plain(Int))],
        },
    ];

    fn made(cell: Made, world: &mut World) -> Value {
        match cell {
            Plain(cell) => cell.value(),
            Resource => Value::Resource(Arc::from("")),
            Location => crate::test_support::location_cell(world),
            Effect => crate::test_support::effect_cell(world),
            Objects => crate::test_support::objects_cell(),
        }
    }

    /// A reader of [`WORLD_READERS`] run at `count` over [`BELOW`] and exactly the cells its handler pops at that
    /// count: what is wrong, if the handler fails or leaves the caller's cell touched or a cell of its own behind.
    fn check_in_world(r: &WorldReader, count: u8) -> Option<String> {
        let mut world = World::default();
        let mut machine = Machine::default();
        machine.push(Value::Int(BELOW));
        let popped: Vec<Made> = r
            .fixed
            .iter()
            .copied()
            .chain(r.above.iter().filter(|(above, _)| count > *above).map(|(_, c)| *c))
            .collect();
        for cell in popped.iter().rev() {
            let value = made(*cell, &mut world);
            machine.push(value);
        }
        let result = Host::call(
            &mut crate::scripting::delivery::functions(&mut world),
            &mut machine,
            r.command,
            count,
        );
        let stack = machine.stack();
        let whole = result.is_ok() && stack.len() <= 2 && stack.first() == Some(&Value::Int(BELOW));
        (!whole).then(|| format!("command {} at count {count}: {result:?}, left {stack:?}", r.command))
    }

    /// The readers with a location, an effect, a resource or an array among their cells pop, at the short count and
    /// at the full one, their fixed cells and the cell that count is above, and no other.
    #[test]
    fn a_handler_with_a_location_or_an_effect_pops_the_cells_its_count_calls_for_and_no_other() {
        let wrong: Vec<String> = WORLD_READERS
            .iter()
            .flat_map(|r| {
                let short = r.fixed.len() as u8;
                let mut counts = vec![short];
                counts.extend(r.above.iter().map(|(above, _)| above + 1));
                counts.dedup();
                counts.into_iter().filter_map(move |count| check_in_world(r, count))
            })
            .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }
}
