//! The dispatch's requirements: a command's number to its handler and the cells the handler pops, as
//! `CVirtualMachine::RunScriptChunk`'s ACTION (0x00A301B0, the call at 0x00A30994) hands
//! `CVirtualMachineCommands::ExecuteCommand` (0x0064DD60) the number and the instruction's count byte, which calls the
//! handler with both and checks neither; the handler pops what its own code pops with the typed pops (`StackPopInteger`
//! 0x00A2F3C0 and its like: a cell of another type, or none, answers 0) and answers -639 on a failed pop, which ends the
//! run (`JL` at 0x00A30998). Each row's cells and push are its handler's own calls in order, from the stored disassembly
//! at the address given. The command families of other areas are rows here only for their pops, which are the
//! dispatch's contract; what each command does is its area's.

use super::*;

use crate::scripting::commands::names as n;
use crate::scripting::commands::names::{
    ADD_GENERAL_SCOREBOARD_ENTRY, ADD_ITEM_VISUAL_EFFECT, BEGIN_TRAINING_STEP, CLEAR_ALL_COMMANDS,
    CLEAR_AMBIENT_DIALOGS, DESTROY_OBJECT, DO_AREA_TRANSITION, ENABLE_WEAPON_TRAIL, ENABLEV_EVENT, EVENT,
    GET_ATTACK_IMPACT_DAMAGE_EFFECT, GET_LOCAL_EVENT, GET_LOCAL_RESOURCE, GET_M2DA_ROW_ID_FROM_ROW_INDEX,
    GET_OBJECT_BY_TAG, GET_PLOT_FLAG_NAME, GET_TEAM, GET_TLK_TABLE_STRING, INCREMENT_ACHIEVEMENT_COUNT_BY_ID,
    INSERT_STRING, INT_TO_FLOAT, INTERACT_WITH_OBJECT, IS_HERO, LOAD_ITEMS_FROM_TEMPLATE, LOG_TRACE, POW, PRINT_FLOAT,
    PRINT_STRING, READ_INI_ENTRY, REQUEST_TARGET, SET_APPEARANCE_TYPE, SET_ATMOSPHERE_RGB, SET_AUTO_LEVEL_UP,
    SET_COOLDOWN, SET_CREATURE_PROPERTY, SET_FACING_OBJECT, SET_LOAD_HINT, SET_LOC_NAME, SET_PLACEABLE_ACTION_RESULT,
    SET_PLOT_ACTION_COOLDOWN, SET_QUICKSLOT, SET_STORY_PLOT, SET_TACTIC_ENTRY, SHOW_POPUP, SWITCH_WEAPON_SET,
    TRIGGER_PERCEPTION, UPDATE_CREATURE_PROPERTY, UPDATE_THREAT_TABLE, UT_GET_NEAREST_OBJECT_BY_TAG, VECTOR,
};
use crate::scripting::commands::{OBJECT_PROPERTY_GETTERS, OBJECT_PROPERTY_SETTERS};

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

/// The two numbers `InitializeCommands` never registers that Paragon's table gives a handler (GetPlayerMapPatch 651,
/// GetPlayerMapPin 654): the root's open item 11, left out of the -642 rows until it is settled.
const HANDLED_HERE: [u16; 2] = [n::GET_PLAYER_MAP_PATCH, n::GET_PLAYER_MAP_PIN];

/// The numbers below 863 that `InitializeCommands` never registers, their slots null as the table was made: 36.
const NEVER_REGISTERED: [u16; 36] = [
    10, 65, 68, 71, 74, 77, 80, 86, 89, 92, 95, 142, 163, 225, 247, 279, 527, 528, 556, 557, 651, 654, 668, 670, 671,
    678, 679, 692, 709, 710, 711, 717, 718, 729, 785, 786,
];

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

/// The command run at `count` over the cell [`BELOW`] and `cells` (the last on top), in `w`: how the run ended and what
/// it left.
fn over_below_in(w: &mut World, command: u16, cells: Vec<Value>, count: u8) -> Ran {
    let mut ops = vec![i(BELOW)];
    ops.extend(cells.into_iter().map(Op::Const));
    ops.push(action(command, count));
    ops.push(Op::Retn);
    run(w, OBJECT_INVALID, ops)
}

/// [`over_below_in`] in a world of its own.
fn over_below(command: u16, cells: Vec<Value>, count: u8) -> Ran {
    over_below_in(&mut world(), command, cells, count)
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

/// What a full run of the handler leaves: the caller's cell and the handler's push.
fn ran_whole(c: &Contract, ran: &Ran) -> Result<(), String> {
    ran.result.as_ref().map_err(|e| e.to_string())?;
    if ran.stack.len() == 1 + c.pushes && ran.stack[0] == I(BELOW) {
        Ok(())
    } else {
        Err(format!("left {:?}", ran.stack))
    }
}

/// A machine command called on cells one of its pops refuses: the command, its count, the cells (the first on top).
struct Refused {
    command: u16,
    count: u8,
    cells: Vec<Value>,
}

/// If a handler's pop finds a cell of another type or none, then the dispatch shall immediately end the run. [ExecuteCommand
/// 0x0064DD60; StackPopInteger 0x00A2F3C0 and its like, the type tested before Truncate; -639 and `JL` at 0x00A30998;
/// StackPopString 0x00A2F4C0 refuses a resource's 0x60 and StackPopResource 0x00A2F5F0 a string's 5]
#[test]
fn a_cell_of_the_wrong_type_ends_the_run() {
    let failures = failing(|c| {
        let mut given = cells(c);
        *given.last_mut().unwrap() = c.pops[0].other();
        let ran = over_below(c.command, given, c.pops.len() as u8);
        match ran.result {
            Err(_) => Ok(()),
            Ok(()) => Err(format!("ran, leaving {:?}", ran.stack)),
        }
    });
    assert!(failures.is_empty(), "{failures:#?}");
    let floats = |top: Value| vec![top, F(0.0), F(0.0)];
    #[rustfmt::skip]
    let refused = [
        Refused { command: n::INT_TO_FLOAT, count: 1, cells: vec![] },
        Refused { command: n::INT_TO_FLOAT, count: 1, cells: vec![F(1.0)] },
        Refused { command: n::INT_TO_FLOAT, count: 1, cells: vec![st("1")] },
        Refused { command: n::FLOAT_TO_INT, count: 1, cells: vec![] },
        Refused { command: n::FLOAT_TO_INT, count: 1, cells: vec![I(1)] },
        Refused { command: n::INT_TO_STRING, count: 1, cells: vec![] },
        Refused { command: n::INT_TO_STRING, count: 1, cells: vec![F(1.0)] },
        Refused { command: n::STRING_TO_INT, count: 1, cells: vec![I(1)] },
        Refused { command: n::STRING_TO_INT, count: 1, cells: vec![F(1.0)] },
        Refused { command: n::STRING_TO_FLOAT, count: 1, cells: vec![I(1)] },
        Refused { command: n::GET_STRING_LENGTH, count: 1, cells: vec![I(4)] },
        Refused { command: n::GET_STRING_LENGTH, count: 1, cells: vec![O(7)] },
        Refused { command: n::GET_STRING_LENGTH, count: 1, cells: vec![] },
        Refused { command: n::FLOAT_TO_STRING, count: 3, cells: vec![I(3), I(6), I(1)] },
        Refused { command: n::FLOAT_TO_STRING, count: 3, cells: vec![F(2.0), F(6.0), I(1)] },
        Refused { command: n::FLOAT_TO_STRING, count: 3, cells: vec![F(2.0), I(6), F(1.0)] },
        Refused { command: n::OBJECT_TO_STRING, count: 1, cells: vec![I(5)] },
        Refused { command: n::OBJECT_TO_STRING, count: 1, cells: vec![F(5.0)] },
        Refused { command: n::VECTOR_TO_STRING, count: 1, cells: floats(I(3)) },
        Refused { command: n::VECTOR_TO_STRING, count: 1, cells: floats(O(7)) },
        Refused { command: n::STRING_TO_VECTOR, count: 1, cells: vec![res("1 2 3")] },
        Refused { command: n::STRING_TO_VECTOR, count: 1, cells: vec![I(1)] },
        Refused { command: n::INT_TO_HEX_STRING, count: 1, cells: vec![F(1.0)] },
        Refused { command: n::INT_TO_HEX_STRING, count: 1, cells: vec![O(1)] },
        Refused { command: n::INT_TO_CHAR, count: 1, cells: vec![F(65.0)] },
        Refused { command: n::INT_TO_CHAR, count: 1, cells: vec![O(65)] },
        Refused { command: n::CHAR_TO_INT, count: 1, cells: vec![I(65)] },
        Refused { command: n::CHAR_TO_INT, count: 1, cells: vec![res("A")] },
        Refused { command: n::FEET_TO_METERS, count: 1, cells: vec![I(10)] },
        Refused { command: n::FEET_TO_METERS, count: 1, cells: vec![O(10)] },
        Refused { command: n::EC_SPLIT_STRING, count: 1, cells: vec![I(1)] },
        Refused { command: n::EC_SPLIT_STRING, count: 1, cells: vec![res("a,b")] },
        Refused { command: n::RESOURCE_TO_STRING, count: 1, cells: vec![st("a")] },
        Refused { command: n::RESOURCE_TO_STRING, count: 1, cells: vec![I(1)] },
        Refused { command: n::STRING_LEFT, count: 2, cells: vec![I(2), st("abc")] },
        Refused { command: n::STRING_LEFT, count: 2, cells: vec![st("abc")] },
        Refused { command: n::INSERT_STRING, count: 3, cells: vec![I(1), st("cd"), I(1)] },
        Refused { command: n::INSERT_STRING, count: 3, cells: vec![st("ab"), I(1), I(2)] },
        Refused { command: n::INSERT_STRING, count: 3, cells: vec![st("ab"), st("cd"), F(1.0)] },
        Refused { command: n::FIND_SUB_STRING, count: 3, cells: vec![I(1), st("b"), I(0)] },
        Refused { command: n::FIND_SUB_STRING, count: 3, cells: vec![st("ab"), I(1), I(0)] },
        Refused { command: n::FIND_SUB_STRING, count: 3, cells: vec![st("ab"), st("b"), F(1.0)] },
        Refused { command: n::SUB_STRING, count: 3, cells: vec![I(1), I(0), I(1)] },
        Refused { command: n::SUB_STRING, count: 3, cells: vec![st("ab"), F(1.0), I(1)] },
        Refused { command: n::SUB_STRING, count: 3, cells: vec![st("ab"), I(0), F(1.0)] },
        Refused { command: n::STRING_UPPER_CASE, count: 1, cells: vec![I(1)] },
        Refused { command: n::STRING_UPPER_CASE, count: 1, cells: vec![] },
        Refused { command: n::STRING_LOWER_CASE, count: 1, cells: vec![I(1)] },
        Refused { command: n::STRING_LOWER_CASE, count: 1, cells: vec![] },
        Refused { command: n::GET_DISTANCE_BETWEEN_LOCATIONS, count: 2, cells: vec![I(1), I(1)] },
        Refused { command: n::ABS, count: 1, cells: vec![F(-3.0)] },
        Refused { command: n::FABS, count: 1, cells: vec![I(3)] },
        Refused { command: n::COS, count: 1, cells: vec![I(0)] },
        Refused { command: n::COS, count: 1, cells: vec![] },
        Refused { command: n::SIN, count: 1, cells: vec![I(0)] },
        Refused { command: n::TAN, count: 1, cells: vec![I(0)] },
        Refused { command: n::ACOS, count: 1, cells: vec![I(0)] },
        Refused { command: n::ASIN, count: 1, cells: vec![I(0)] },
        Refused { command: n::ATAN, count: 1, cells: vec![I(0)] },
        Refused { command: n::LOG, count: 1, cells: vec![I(0)] },
        Refused { command: n::SQRT, count: 1, cells: vec![I(0)] },
        Refused { command: n::POW, count: 2, cells: vec![I(3), F(2.0)] },
        Refused { command: n::POW, count: 2, cells: vec![F(3.0), I(2)] },
        Refused { command: n::IS_VECTOR_EMPTY, count: 1, cells: floats(I(0)) },
        Refused { command: n::GET_VECTOR_MAGNITUDE, count: 1, cells: floats(I(0)) },
        Refused { command: n::GET_VECTOR_NORMALIZE, count: 1, cells: floats(I(0)) },
        Refused { command: n::ANGLE_TO_VECTOR, count: 1, cells: vec![I(0)] },
        Refused { command: n::VECTOR_TO_ANGLE, count: 1, cells: floats(I(0)) },
        Refused { command: n::IS_PACKAGE_LOADED, count: 1, cells: vec![I(1)] },
    ];
    for Refused { command, count, cells } in refused {
        let ran = call_counted(&mut world(), OBJECT_INVALID, command, count, &cells);
        assert!(!ran.ok(), "command {command} on {cells:?} ran, leaving {:?}", ran.stack);
    }
}

/// When a script calls a command with a count above its handler's pops, the dispatch shall immediately run the handler on
/// its own cells and push, the cells under them left. [ExecuteCommand 0x0064DD60: no count compared, the handler called
/// at 0x0064DD81]
#[test]
fn a_count_above_the_handlers_pops_is_not_looked_at() {
    let failures = failing(|c| ran_whole(c, &over_below(c.command, cells(c), c.pops.len() as u8 + 1)));
    assert!(failures.is_empty(), "{failures:#?}");
}

/// When a script calls a command that tests no count with a count below its pops, the dispatch shall immediately run the
/// handler on all its cells, as at the full count. [ExecuteCommand 0x0064DD60]
#[test]
fn a_count_below_the_handlers_pops_is_not_looked_at() {
    let failures = failing(|c| {
        if COUNT_READERS.contains(&c.command) {
            return Ok(());
        }
        ran_whole(c, &over_below(c.command, cells(c), c.pops.len() as u8 - 1))
    });
    assert!(failures.is_empty(), "{failures:#?}");
}

/// If a script pushes fewer cells than a handler pops, then the handler shall immediately pop the caller's cell beneath,
/// ending the run where its type differs. [ExecuteCommand 0x0064DD60; PrintString 0x0064E0F0's second pop]
#[test]
fn a_handler_short_of_cells_pops_the_callers() {
    let failures = failing(|c| {
        if COUNT_READERS.contains(&c.command) {
            return Ok(());
        }
        let mut given = cells(c);
        given.remove(0); // the last popped is missing: that pop meets BELOW, an int
        let ran = over_below(c.command, given, c.pops.len() as u8 - 1);
        match (*c.pops.last().unwrap() == Int, &ran.result) {
            (true, Ok(())) if ran.stack.len() == c.pushes => Ok(()),
            (false, Err(_)) => Ok(()),
            (_, result) => Err(format!("{result:?}, leaving {:?}", ran.stack)),
        }
    });
    assert!(failures.is_empty(), "{failures:#?}");
    // Named situation: PrintString given its text alone on an empty stack, its second pop finding no cell.
    let alone = call_alone(PRINT_STRING, &[st("hello")]);
    assert!(!alone.ok(), "{alone:?}");
}

/// When a command that tests its count is called one short, the handler shall immediately leave its last cell unpopped
/// and run, at the full count pop it. [`CMP count,N` and the jump over the pop in each handler of COUNT_READERS]
#[test]
fn a_handler_that_tests_the_count_leaves_its_last_cell_at_a_shorter_count() {
    let failures = failing(|c| {
        if !COUNT_READERS.contains(&c.command) {
            return Ok(());
        }
        ran_whole(c, &over_below(c.command, cells(c), c.pops.len() as u8))?;
        let ran = over_below(c.command, cells(c), c.pops.len() as u8 - 1);
        ran.result.as_ref().map_err(|e| e.to_string())?;
        let last = c.pops.last().unwrap().value();
        if ran.stack.len() == 2 + c.pushes && ran.stack[0] == I(BELOW) && ran.stack[1] == last {
            Ok(())
        } else {
            Err(format!("left {:?}", ran.stack))
        }
    });
    assert!(failures.is_empty(), "{failures:#?}");
}

/// When a script calls a number whose slot is null or at or past 0x35F, the dispatch shall immediately end the run with
/// -642. [ExecuteCommand 0x0064DD60: `JGE` at 0x0064DD64, `JZ` at 0x0064DD76; InitializeCommands 0x00675210]
#[test]
fn a_number_with_no_handler_ends_the_run_with_642() {
    let table_bound = 0x35F;
    let mut wrong = Vec::new();
    for &command in NULL_HANDLERS
        .iter()
        .chain(&NEVER_REGISTERED)
        .chain(&[table_bound, u16::MAX])
        .filter(|command| !HANDLED_HERE.contains(*command))
    {
        let ran = call(&mut world(), OBJECT_INVALID, command, &[O(OBJECT_INVALID), I(1)]);
        if !ran.result.as_ref().is_err_and(|e| e.what.contains("-642")) {
            wrong.push(command);
        }
    }
    assert!(wrong.is_empty(), "handled here, null in the exe: {wrong:?}");
}

/// The cell of a count reader's row: a resource where the row's command pops one, else the plain cell.
fn reader_value(cell: Cell, resource: bool) -> Value {
    if resource { res("") } else { cell.value() }
}

/// The command run at `count` over [`BELOW`] and exactly the cells its handler pops at that count: what is wrong, if
/// the run failed or left the caller's cell touched or a cell of its own behind.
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
    let given: Vec<Value> = popped
        .iter()
        .enumerate()
        .rev()
        .map(|(i, cell)| reader_value(*cell, resource_at(i)))
        .collect();
    let ran = over_below(r.command, given, count);
    let whole = ran.ok() && ran.stack.len() <= 2 && ran.stack.first() == Some(&I(BELOW));
    (!whole).then(|| {
        format!(
            "command {} at count {count}: {:?}, left {:?}",
            r.command, ran.result, ran.stack
        )
    })
}

/// Every count a row distinguishes: the fixed cells alone, and one past each number a cell is popped above.
fn counts(r: &Reader) -> Vec<u8> {
    let mut counts = vec![r.fixed.len() as u8];
    counts.extend(r.above.iter().map(|(above, _)| above + 1));
    counts.sort_unstable();
    counts.dedup();
    counts
}

/// When a command that tests its count is called at a count, the handler shall immediately pop its fixed cells and those
/// the count is above, and no other. [`CMP count,N` and a jump over the pop, in the handler at each row's address]
#[test]
fn a_handler_pops_the_cells_its_count_calls_for_and_no_other() {
    let wrong: Vec<String> = READERS
        .iter()
        .flat_map(|r| counts(r).into_iter().filter_map(move |count| check(r, count)))
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// When a script calls one of GetObjectProperty's 19 commands, the handler shall immediately pop the object, an int for a
/// count above 1 and another above 2. [`ScriptCommand::GetObjectProperty` 0x00668A20]
#[test]
fn get_object_property_pops_by_the_count_for_each_of_its_commands() {
    let wrong: Vec<String> = OBJECT_PROPERTY_GETTERS
        .iter()
        .map(|&command| reader(command, &[Object], &[(1, Int), (2, Int)]))
        .flat_map(|r| [1, 2, 3].into_iter().filter_map(move |count| check(&r, count)))
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// When a script calls one of SetObjectProperty's 15 commands, the handler shall immediately pop the object and, for a
/// count above 1, the value. [`ScriptCommand::SetObjectProperty` 0x0066BE50]
#[test]
fn set_object_property_pops_by_the_count_for_each_of_its_commands() {
    let wrong: Vec<String> = OBJECT_PROPERTY_SETTERS
        .iter()
        .map(|&command| reader(command, &[Object], &[(1, Int)]))
        .flat_map(|r| [1, 2].into_iter().filter_map(move |count| check(&r, count)))
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A cell of a world reader's row, made in `w`.
fn made(cell: Made, w: &mut World) -> Value {
    match cell {
        Plain(cell) => cell.value(),
        Resource => res(""),
        Location => crate::test_support::location_cell(w),
        Effect => crate::test_support::effect_cell(w),
        Objects => crate::test_support::objects_cell(),
    }
}

/// A reader of [`WORLD_READERS`] run at `count` over [`BELOW`] and exactly the cells its handler pops at that count:
/// what is wrong, if the run failed or left the caller's cell touched or a cell of its own behind.
fn check_in_world(r: &WorldReader, count: u8) -> Option<String> {
    let mut w = world();
    let popped: Vec<Made> = r
        .fixed
        .iter()
        .copied()
        .chain(r.above.iter().filter(|(above, _)| count > *above).map(|(_, c)| *c))
        .collect();
    let given: Vec<Value> = popped.iter().rev().map(|cell| made(*cell, &mut w)).collect();
    let ran = over_below_in(&mut w, r.command, given, count);
    let whole = ran.ok() && ran.stack.len() <= 2 && ran.stack.first() == Some(&I(BELOW));
    (!whole).then(|| {
        format!(
            "command {} at count {count}: {:?}, left {:?}",
            r.command, ran.result, ran.stack
        )
    })
}

/// When a command whose cells hold a location, an effect, a resource or an array is called at a count, the handler shall
/// immediately pop its fixed cells and the one that count is above, and no other. [each row's handler, at its address]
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
