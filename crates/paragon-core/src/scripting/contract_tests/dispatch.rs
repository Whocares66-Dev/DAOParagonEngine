//! The dispatch's requirements: a command's number to its handler and the cells the handler pops, as
//! `CVirtualMachine::RunScriptChunk`'s ACTION (0x00A301B0, the call at 0x00A30994) hands
//! `CVirtualMachineCommands::ExecuteCommand` (0x0064DD60) the number and the instruction's count byte, which calls the
//! handler with both and checks neither; the handler pops what its own code pops with the typed pops (`StackPopInteger`
//! 0x00A2F3C0 and its like: a cell of another type, or none, answers 0) and answers -639 on a failed pop, which ends
//! the run (`JL` at 0x00A30998). Each row's cells and push are its handler's own calls in order, from the stored
//! disassembly at the address given. The command families of other areas are rows here only for their pops, which are
//! the dispatch's contract; what each command does is its area's.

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

/// A cell a handler pops: the typed pop it calls, or a structure or array the world keeps.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Cell {
    Int,
    Float,
    Str,
    Object,
    Resource,
    Location,
    Effect,
    Objects,
}

impl Cell {
    /// A cell of this type that names nothing: 0, 0.0, the empty string or name, OBJECT_INVALID, an empty location, a
    /// type-0 effect, an empty object array.
    fn value(self) -> Value {
        match self {
            Self::Int => Value::Int(0),
            Self::Float => Value::Float(0.0),
            Self::Str => st(""),
            Self::Object => Value::Object(OBJECT_INVALID),
            Self::Resource => res(""),
            Self::Location => crate::test_support::location_cell(),
            Self::Effect => crate::test_support::effect_cell(),
            Self::Objects => crate::test_support::objects_cell(),
        }
    }

    /// A cell of another type than this one.
    fn other(self) -> Value {
        match self {
            Self::Int => Value::Float(0.0),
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

const fn contract(family: &'static str, command: u16, pops: &'static [Cell], pushes: usize) -> Contract {
    Contract {
        family,
        command,
        pops,
        pushes,
    }
}

use Cell::{Effect, Float, Int, Location, Object, Objects, Resource, Str};

#[rustfmt::skip]
const CONTRACTS: &[Contract] = &[
    contract("machine/scripts", REQUEST_TARGET, &[Int, Float, Float, Int, Object, Str], 0), // 0x00664840
    contract("machine/printing", PRINT_FLOAT, &[Float, Int, Int, Int], 0), // 0x0064DFA0
    contract("machine/conversions", INT_TO_FLOAT, &[Int], 1), // 0x0064F3A0
    contract("machine/local_variables", GET_LOCAL_EVENT, &[Object, Str], 1), // 0x006571F0
    contract("machine/object_identity", GET_OBJECT_BY_TAG, &[Str, Int], 1), // 0x006597E0
    contract("machine/events", EVENT, &[Int], 1), // 0x006580D0
    contract("world/plots", SET_PLOT_ACTION_COOLDOWN, &[Int, Float, Int, Object, Str], 0), // 0x00665B20
    contract("world/placeable_fields", SET_PLACEABLE_ACTION_RESULT, &[Object, Int, Int, Int], 0), // 0x0065EEC0
    contract("world/search", UT_GET_NEAREST_OBJECT_BY_TAG, &[Object, Str, Int], 1), // 0x0066DB20
    contract("world/identity", GET_TEAM, &[Int, Int], 1), // 0x0066E570
    contract("world/creation", DESTROY_OBJECT, &[Object, Int], 0), // 0x006599E0
    contract("world/position", SET_FACING_OBJECT, &[Object, Object, Int], 0), // 0x00655790
    contract("world/area_transition", DO_AREA_TRANSITION, &[Str, Str], 1), // 0x0065F5F0
    contract("world/conversation", CLEAR_AMBIENT_DIALOGS, &[Object], 1), // 0x006510F0
    contract("world/variables", GET_LOCAL_RESOURCE, &[Object, Str], 1), // 0x00657980
    contract("world/tables", GET_M2DA_ROW_ID_FROM_ROW_INDEX, &[Int, Int, Str], 1), // 0x006543B0
    contract("gui/atmosphere", SET_ATMOSPHERE_RGB, &[Int, Float, Float, Float], 0), // 0x00664D60
    contract("gui/scoreboard", ADD_GENERAL_SCOREBOARD_ENTRY, &[Str, Int, Int, Int, Int, Int], 0), // 0x00663210
    contract("gui/maps", SET_LOC_NAME, &[Object, Int], 0), // 0x00664440
    contract("gui/journal", SET_STORY_PLOT, &[Str], 0), // 0x00663DA0
    contract("gui/training", BEGIN_TRAINING_STEP, &[Int, Int, Int], 0), // 0x00663760
    contract("gui/levelling", SET_AUTO_LEVEL_UP, &[Object, Int], 0), // 0x0066B900
    contract("gui/achievements", INCREMENT_ACHIEVEMENT_COUNT_BY_ID, &[Int, Int], 1), // 0x00651E20
    contract("gui/creatures", ENABLE_WEAPON_TRAIL, &[Object, Int], 0), // 0x0065E420
    contract("gui/screens", SET_LOAD_HINT, &[Int, Int], 0), // 0x00660EE0
    contract("gui/system", READ_INI_ENTRY, &[Str, Str], 1), // 0x00674E90
    contract("gui/messages", SHOW_POPUP, &[Int, Int, Object, Int, Int], 0), // 0x00663810
    // one StackPushVector (0x00A2D6D0): three float cells
    contract("creature_commands/locations", VECTOR, &[Float, Float, Float], 3), // 0x0064F0A0
    contract("creature_commands/command_queue", CLEAR_ALL_COMMANDS, &[Object, Int], 1), // 0x0065BDE0
    // 0x0065C110
    contract("creature_commands/constructors", INTERACT_WITH_OBJECT, &[Object, Object, Int, Int, Int, Int, Int], 0),
    contract("creature_commands/events", ENABLEV_EVENT, &[Object, Int, Int], 0), // 0x00658CC0
    contract("combat/properties", UPDATE_CREATURE_PROPERTY, &[Object, Int, Float, Int], 0), // 0x006699C0
    contract("combat/threat", UPDATE_THREAT_TABLE, &[Object, Object, Float], 0), // 0x00659EE0
    contract("combat/perception", TRIGGER_PERCEPTION, &[Object, Object], 1), // 0x0065A7B0
    contract("combat/abilities", SET_COOLDOWN, &[Object, Int, Float, Str], 0), // 0x0066A150
    contract("combat/tactics", SET_TACTIC_ENTRY, &[Object, Int, Int, Int, Int, Int, Int], 0), // 0x006615F0
    contract("combat/weapons", SWITCH_WEAPON_SET, &[Object, Int], 0), // 0x0065CCC0
    contract("combat/creature_state", SET_APPEARANCE_TYPE, &[Object, Int, Int], 0), // 0x00674C80
    contract("items/properties", ADD_ITEM_VISUAL_EFFECT, &[Object, Int], 0), // 0x0065D4A0
    contract("items/inventory", LOAD_ITEMS_FROM_TEMPLATE, &[Object, Str, Int], 0), // 0x0065D8A0
    contract("combat/attacks", GET_ATTACK_IMPACT_DAMAGE_EFFECT, &[Object, Int], 1), // 0x0065E180
    contract("gui/quickslots", SET_QUICKSLOT, &[Object, Int, Int, Str], 0), // 0x0066B690
    contract("machine/maths", POW, &[Float, Float], 1), // 0x0064EF00
    contract("machine/strings", INSERT_STRING, &[Str, Str, Int], 1), // 0x006502B0
    contract("world/party_members", IS_HERO, &[Object], 1), // 0x00660A20
    contract("world/creature_values", SET_CREATURE_PROPERTY, &[Object, Int, Float, Int], 0), // 0x00669890
    contract("world/game_state", LOG_TRACE, &[Int, Str, Object], 0), // 0x006688A0
    contract("world/plot_flags", GET_PLOT_FLAG_NAME, &[Str, Int], 1), // 0x0065FFB0
    contract("world/table_cells", GET_TLK_TABLE_STRING, &[Int, Int], 1), // 0x00654B50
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

/// The numbers `CVirtualMachineCommands::InitializeCommands` (0x00675210) registers with a null handler (`PUSH 0x0`
/// before the number's push and the call of 0x0064DD40): 135.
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

/// A count reader: the command, the cells its handler pops whatever the count, then each cell it pops only for a count
/// above the number beside it.
struct Reader {
    command: u16,
    fixed: &'static [Cell],
    above: &'static [(u8, Cell)],
}

const fn reader(command: u16, fixed: &'static [Cell], above: &'static [(u8, Cell)]) -> Reader {
    Reader { command, fixed, above }
}

#[rustfmt::skip]
const READERS: &[Reader] = &[
    reader(n::GET_FACING, &[Object], &[(1, Int)]), // 0x00655090
    reader(n::SET_FACING, &[Object, Float], &[(2, Int)]), // 0x006551D0
    reader(n::SET_OBJECT_ACTIVE, &[Object, Int], &[(2, Int), (3, Int)]), // 0x006618B0
    reader(n::SET_APPEARANCE_TYPE, &[Object, Int], &[(2, Int)]), // 0x00674C80
    reader(n::SHOW_POPUP, &[Int, Int, Object], &[(3, Int), (4, Int)]), // 0x00663810
    reader(n::OPEN_INVENTORY, &[Object, Object], &[(2, Int)]), // 0x0065FA40
    reader(n::HAS_ABILITY, &[Object, Int], &[(2, Int)]), // 0x00669AB0
    reader(n::ADD_ABILITY, &[Object, Int], &[(2, Int)]), // 0x00669AB0
    reader(n::REMOVE_ABILITY, &[Object, Int], &[(2, Int)]), // 0x00669AB0
    reader(n::GET_NEAREST_OBJECT, &[Object, Int, Int, Int, Int], &[(5, Int)]), // 0x00671510
    reader(n::GET_NEAREST_OBJECT_BY_TAG, &[Object, Str, Int, Int, Int, Int], &[(6, Int)]), // 0x00671510
    reader(n::GET_NEAREST_OBJECT_BY_GROUP, &[Object, Int, Int, Int, Int, Int], &[(6, Int)]), // 0x00671510
    reader(n::GET_NEAREST_OBJECT_BY_HOSTILITY, &[Object, Int, Int, Int, Int, Int], &[(6, Int)]), // 0x00671510
    reader(n::COMMAND_ATTACK, &[Object], &[(1, Int)]), // 0x0066E710
    reader(n::COMMAND_PLAY_ANIMATION, &[Int], &[(1, Int), (2, Int), (3, Int)]), // 0x0066FC20
    reader(n::COMMAND_START_CONVERSATION, &[Object], &[(1, Resource)]), // 0x0066E1F0
    reader(n::SET_NUM_TACTICS, &[Object, Int], &[(2, Int)]), // 0x0066D600
    reader(n::GET_EFFECTS, &[Object, Int, Int], &[(3, Object), (4, Int), (5, Int)]), // 0x00673D70
    reader(n::GET_HAS_EFFECTS, &[Object, Int, Int], &[(3, Object), (4, Int), (5, Int)]), // 0x00673D70
    reader(n::GET_EFFECTS_BY_CREATOR, &[Object, Int], &[(2, Int)]), // 0x00673FB0
    reader(n::BEGIN_CONVERSATION, &[], &[(0, Object), (0, Object), (0, Resource)]), // 0x0065D9A0
    reader(n::TAKE_SCREENSHOT, &[], &[(0, Int), (0, Int), (0, Int), (0, Int), (0, Str)]), // 0x00653700
    reader(n::SCREENSHOT, &[Str, Str], &[(2, Int)]), // 0x0064E7B0
    reader(n::OPEN_JOURNAL_PRC_TAB, &[], &[(0, Str)]), // 0x00666CB0
];

/// The count readers whose cells include a location, an effect, a resource or an object array, in the handler at the
/// address given.
#[rustfmt::skip]
const WORLD_READERS: &[Reader] = &[
    // GetObjectsInShape, 0x00670EB0: the exclude-dead flag above 6 (`6 < count` for 0x2A1).
    reader(n::GET_OBJECTS_IN_SHAPE, &[Int, Int, Location, Float, Float, Float], &[(6, Int)]),
    // FilterObjectsInShape, 0x00670EB0: the array first, the flag above 7 (`7 < count` for 0xC5).
    reader(n::FILTER_OBJECTS_IN_SHAPE, &[Objects, Int, Int, Location, Float, Float, Float], &[(7, Int)]),
    // CreateObject, 0x00669550: bNoPermDeath above 5.
    reader(n::CREATE_OBJECT, &[Int, Resource, Location, Str, Int], &[(5, Int)]),
    // CreateItemOnObject, 0x00673630: bDroppable above 5.
    reader(n::CREATE_ITEM_ON_OBJECT, &[Resource, Object, Int, Str, Int], &[(5, Int)]),
    // CommandMoveToLocation, 0x0066F080: bDeactivateAtEnd above 2.
    reader(n::COMMAND_MOVE_TO_LOCATION, &[Location, Int], &[(2, Int)]),
    // Engine_ApplyEffectAtLocation, 0x0065C830: the ability above 5.
    reader(n::ENGINE_APPLY_EFFECT_AT_LOCATION, &[Int, Effect, Location, Float, Object], &[(5, Int)]),
    // SetIndividualImpactAOEEvent, 0x0065C580: the delay above 4.
    reader(n::SET_INDIVIDUAL_IMPACT_AOE_EVENT, &[Object, Object, Int, Location], &[(4, Int)]),
];

/// The command run at `count` over the cell [`BELOW`] and `cells` (the last on top), in a world of its own: how the run
/// ended and what it left.
fn over_below(command: u16, cells: Vec<Value>, count: u8) -> Ran {
    let mut ops = vec![i(BELOW)];
    ops.extend(cells.into_iter().map(Op::Const));
    ops.push(action(command, count));
    ops.push(Op::Retn);
    run(&mut world(), OBJECT_INVALID, ops)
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
    ran.result.as_ref().map_err(ToString::to_string)?;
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

/// If a handler's pop finds a cell of another type or none, then the dispatch shall immediately end the run.
/// [ExecuteCommand 0x0064DD60; StackPopInteger 0x00A2F3C0 and its like, the type tested before Truncate; -639 and `JL`
/// at 0x00A30998; StackPopString 0x00A2F4C0 refuses a resource's 0x60 and StackPopResource 0x00A2F5F0 a string's 5]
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

/// When a script calls a command with a count above its handler's pops, the dispatch shall immediately run the handler
/// on its own cells and push, the cells under them left. [ExecuteCommand 0x0064DD60: no count compared, the handler
/// called at 0x0064DD81]
#[test]
fn a_count_above_the_handlers_pops_is_not_looked_at() {
    let failures = failing(|c| ran_whole(c, &over_below(c.command, cells(c), c.pops.len() as u8 + 1)));
    assert!(failures.is_empty(), "{failures:#?}");
}

/// When a script calls a command that tests no count with a count below its pops, the dispatch shall immediately run
/// the handler on all its cells, as at the full count. [ExecuteCommand 0x0064DD60]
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

/// If a script pushes fewer cells than a handler pops, then the handler shall immediately pop the caller's cell
/// beneath, ending the run where its type differs. [ExecuteCommand 0x0064DD60; PrintString 0x0064E0F0's second pop]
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
        ran.result.as_ref().map_err(ToString::to_string)?;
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
    {
        let ran = call(&mut world(), OBJECT_INVALID, command, &[O(OBJECT_INVALID), I(1)]);
        if !ran.result.as_ref().is_err_and(|e| e.what.contains("-642")) {
            wrong.push(command);
        }
    }
    assert!(wrong.is_empty(), "handled here, null in the exe: {wrong:?}");
}

/// The command run at `count` over [`BELOW`] and exactly the cells its handler pops at that count: what is wrong, if
/// the run failed or left the caller's cell touched or a cell of its own behind.
fn check(r: &Reader, count: u8) -> Option<String> {
    let popped: Vec<Cell> = r
        .fixed
        .iter()
        .copied()
        .chain(r.above.iter().filter(|(above, _)| count > *above).map(|(_, c)| *c))
        .collect();
    let given: Vec<Value> = popped.iter().rev().map(|cell| cell.value()).collect();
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

/// When a command that tests its count is called at a count, the handler shall immediately pop its fixed cells and
/// those the count is above, and no other. [`CMP count,N` and a jump over the pop, in the handler at each row's
/// address]
#[test]
fn a_handler_pops_the_cells_its_count_calls_for_and_no_other() {
    let wrong: Vec<String> = READERS
        .iter()
        .flat_map(|r| counts(r).into_iter().filter_map(move |count| check(r, count)))
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn ordinary_getters_leave_extra_integers_on_the_stack_at_count_three() {
    for command in [
        n::GET_GROUP_ID,
        n::GET_BASE_ITEM_TYPE,
        n::GET_CREATURE_RANK,
        n::GET_PLACEABLE_STATE,
    ] {
        let ran = over_below(command, vec![I(7), I(8), O(OBJECT_INVALID)], 3);
        assert!(ran.ok(), "command {command}");
        assert!(
            matches!(ran.stack.as_slice(), [I(BELOW), I(7), I(8), I(_)]),
            "command {command}"
        );
    }
    let ran = over_below(n::GET_OBJECT_INTERACTIVE, vec![I(7), I(8), O(OBJECT_INVALID)], 3);
    assert!(ran.ok());
    assert_eq!(ran.stack, [I(BELOW), I(0)]);
}

#[test]
fn ordinary_setters_still_pop_the_value_at_count_one() {
    for command in [n::SET_CREATURE_RANK, n::SET_ITEM_MATERIAL_TYPE] {
        let ran = over_below(command, vec![I(7), O(OBJECT_INVALID)], 1);
        assert!(ran.ok(), "command {command}");
        assert_eq!(ran.stack, [I(BELOW)], "command {command}");
    }
}

/// When a script calls one of GetObjectProperty's 19 commands, the handler shall immediately pop the object, an int for
/// a count above 1 and another above 2. [`ScriptCommand::GetObjectProperty` 0x00668A20]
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

/// When a command whose cells hold a location, an effect, a resource or an array is called at a count, the handler
/// shall immediately pop its fixed cells and the one that count is above, and no other. [each row's handler, at its
/// address]
#[test]
fn a_handler_with_a_location_or_an_effect_pops_the_cells_its_count_calls_for_and_no_other() {
    let wrong: Vec<String> = WORLD_READERS
        .iter()
        .flat_map(|r| counts(r).into_iter().filter_map(move |count| check(r, count)))
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// InitializeCommands (0x00675210) registers IgnoreCommand (0x00A21F90) for all seven slots.
#[test]
fn legacy_slots_preserve_stack_and_continue() {
    for command in 226..=232 {
        let ran = run(
            &mut world(),
            OBJECT_INVALID,
            vec![i(7), s("kept"), action(command, 2), i(9), Op::Retn],
        );
        assert!(ran.ok(), "{command}: {ran:?}");
        assert_eq!(ran.stack, [I(7), st("kept"), I(9)]);
    }
}
