//! The exe's contract for a command's arguments, a command a family: `CVirtualMachine::RunScriptChunk`'s ACTION
//! (0x00A301B0, the call at 0x00A30994) hands `CVirtualMachineCommands::ExecuteCommand` (0x0064DD60) the command's number
//! and the instruction's count byte, which calls the handler with both and checks neither; the handler pops what its own
//! code pops with the typed pops (`StackPopInteger` 0x00A2F3C0 and its like: a cell of another type, or no cell, answers
//! 0 and leaves the stack as it was) and answers -639 on a failed pop, which stops the script (`JL` at 0x00A30998).
//! Each row's cells and push are its handler's own calls in order, from the stored disassembly at the address given.

use crate::scripting::commands::Functions;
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
    let result = Host::call(&mut Functions::new(&mut world), &mut machine, c.command, count);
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
        let mut f = Functions::new(&mut world);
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
