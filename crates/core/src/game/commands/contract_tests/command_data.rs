//! The command chain's requirements: the script commands that make a command (the constructors) and those that read or
//! change one (GetCommandType, GetCommandInt, SetCommandFloat and their kin), the local commands, and the small script
//! commands beside them (Vector, GetCurrentScriptName, GetCurrentScriptResource). What a script sees of a command is
//! what these commands answer and the record a save writes of it (`Command::Write` 0x007439C0, [`CommandData::to_saved`]).

use crate::game::combat::tests::call;
use crate::game::commands::queue::queue_player_command;
use crate::game::commands::saved::SavedCommand;
use crate::game::commands::{
    ATTACK, COMMAND, CommandData, DEATHBLOW, EQUIP_ITEM, FLY, JUMP_TO_LOCATION, JUMP_TO_OBJECT, LOCATION, Location,
    MOVE_TO_LOCATION, MOVE_TO_OBJECT, MOVE_TO_POINTS, SHEATHING, START_CONVERSATION, SWITCH_WEAPON_SETS, TURN,
    UNEQUIP_ITEM, USE_ABILITY, USE_OBJECT, WAIT,
};
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    ADD_COMMAND, COMMAND_ATTACK, COMMAND_DEATH_BLOW, COMMAND_EQUIP_ITEM, COMMAND_FLY, COMMAND_JUMP_TO_LOCATION,
    COMMAND_JUMP_TO_OBJECT, COMMAND_MOVE_AWAY_FROM_OBJECT, COMMAND_MOVE_TO_LOCATION, COMMAND_MOVE_TO_MULTI_LOCATIONS,
    COMMAND_MOVE_TO_OBJECT, COMMAND_PLAY_ANIMATION, COMMAND_SHEATHE_WEAPONS, COMMAND_START_CONVERSATION,
    COMMAND_SWITCH_WEAPON_SET, COMMAND_TURN, COMMAND_UNEQUIP_ITEM, COMMAND_UNSHEATHE_WEAPONS, COMMAND_USE_ABILITY,
    COMMAND_USE_OBJECT, COMMAND_WAIT, EQUIP_ITEM as SCRIPT_EQUIP_ITEM, GET_COMMAND_BY_INDEX, GET_COMMAND_FLOAT,
    GET_COMMAND_INT, GET_COMMAND_IS_PLAYER_ISSUED, GET_COMMAND_OBJECT, GET_COMMAND_PRIORITY, GET_COMMAND_QUEUE_SIZE,
    GET_COMMAND_TYPE, GET_CURRENT_COMMAND, GET_CURRENT_SCRIPT_NAME, GET_CURRENT_SCRIPT_RESOURCE, GET_LOCAL_COMMAND,
    SET_COMMAND_FLOAT, SET_COMMAND_INT, SET_COMMAND_OBJECT, SET_LOCAL_COMMAND, VECTOR,
};
use crate::scripting::machine::{Host, Machine, Op, Script};
use crate::scripting::value::{Engine, OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::state::engine_structures::EngineData;
use crate::world::state::object::ObjectType;
use Value::{Float as F, Int as I, Object as O};
use std::sync::Arc;

/// Fixture: an id no object has.
const NO_OBJECT: u32 = 0x7FFF_0001;
/// Fixture: the area a location of the tests names.
const PLACE_AREA: u32 = 7;
/// Fixture: a location's position.
const PLACE: Vec3 = Vec3::new(4.0, -5.0, 6.5);
/// Fixture: a location's orientation vector, neither unit nor flat, which the constructors copy as it is.
const TOWARD: Vec3 = Vec3::new(0.0, 2.0, 1.0);
/// Fixture: a use of an ability's point.
const POINT: Vec3 = Vec3::new(1.5, -2.0, 3.25);
/// Fixture: the name of the scripts the runner assembles.
const SCRIPT: &str = "gen00pt_party";
/// The tolerance of a direction made by sine and cosine (`Vector::FromAngle` 0x004EAE30, single precision).
const DIRECTION_TOLERANCE: f32 = 1e-5;

/// A creature `c` in an area, a creature `t` and an item in the module, and three location values: `place` (no area,
/// at [`PLACE`] toward [`TOWARD`]), `jump_place` (the same in [`PLACE_AREA`]).
struct Fixture {
    w: World,
    c: u32,
    t: u32,
    item: u32,
    place: Value,
    jump_place: Value,
}

fn fixture() -> Fixture {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let t = w.add(ObjectType::Creature, "t", "t", w.module(), Vec3::ZERO);
    let item = w.add(ObjectType::Item, "i", "i", w.module(), Vec3::ZERO);
    let place = location(OBJECT_INVALID, PLACE, TOWARD);
    let jump_place = location(PLACE_AREA, PLACE, TOWARD);
    Fixture {
        w,
        c,
        t,
        item,
        place,
        jump_place,
    }
}

/// A location value: in `area`, at `position`, its orientation vector `toward` kept as it is.
fn location(area: u32, position: Vec3, toward: Vec3) -> Value {
    let l = Location {
        area,
        position,
        ..Location::default()
    }
    .with_vector(toward);
    Value::Engine(Engine::new(LOCATION, EngineData::Location(l)))
}

/// The command a value holds.
fn held(v: &Value) -> CommandData {
    match v {
        Value::Engine(Engine {
            kind: COMMAND,
            data: id,
        }) => match id.as_deref() {
            Some(EngineData::Command(c)) => c.clone(),
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

/// The record a save writes of the command a value holds (`Command::Write` 0x007439C0).
fn record(v: &Value) -> SavedCommand {
    held(v).to_saved()
}

/// The command a script command pushed alone.
fn made(w: &mut World, caller: u32, command: u16, args: &[Value]) -> Value {
    let mut stack = call(w, caller, command, args);
    assert_eq!(stack.len(), 1, "{stack:?}");
    stack.remove(0)
}

/// The one value a script command pushed.
fn answer(w: &mut World, caller: u32, command: u16, args: &[Value]) -> Value {
    made(w, caller, command, args)
}

/// The null command: GetCurrentCommand of a creature with none under way.
fn null(w: &mut World, c: u32) -> Value {
    made(w, c, GET_CURRENT_COMMAND, &[O(c)])
}

/// The null command.
const NO_COMMAND: Value = Value::Engine(Engine::null(COMMAND));

/// A script run by `caller` that pushes `below` (the deepest first), then `args` (the first popped first, as
/// [`call`] gives them), and calls `command` with `count` arguments: whether it ran, and the stack it left.
fn run(w: &mut World, caller: u32, below: &[Value], command: u16, args: &[Value], count: u8) -> (bool, Vec<Value>) {
    run_with(
        &mut crate::scripting::delivery::functions(w),
        caller,
        below,
        command,
        args,
        count,
    )
}

fn run_with(
    f: &mut Functions<'_>,
    caller: u32,
    below: &[Value],
    command: u16,
    args: &[Value],
    count: u8,
) -> (bool, Vec<Value>) {
    let mut ops: Vec<Op> = below.iter().cloned().map(Op::Const).collect();
    ops.extend(args.iter().rev().cloned().map(Op::Const));
    ops.push(Op::Action { command, args: count });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble(SCRIPT, ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    let ran = machine.run(&script, f).is_ok();
    (ran, machine.stack().to_vec())
}

/// The record a test expects, built field by field from a type's empty one.
#[derive(Clone)]
struct Rec(SavedCommand);

fn rec(kind: i32) -> Rec {
    Rec(SavedCommand {
        kind: kind as u8,
        ..SavedCommand::default()
    })
}

impl Rec {
    /// Static (+0xC).
    fn fixed(mut self) -> Self {
        self.0.is_static = true;
        self
    }
    fn ints(mut self, v: &[i32]) -> Self {
        self.0.data.set_ints(v.to_vec());
        self
    }
    fn floats(mut self, v: &[f32]) -> Self {
        self.0.data.set_floats(v.to_vec());
        self
    }
    /// `len` flags, those at `on` set.
    fn flags_on(mut self, len: usize, on: &[usize]) -> Self {
        self.0
            .data
            .set_flags((0..len).map(|i| i32::from(on.contains(&i))).collect());
        self
    }
    fn objects(mut self, v: &[u32]) -> Self {
        self.0.data.set_objects(v.to_vec());
        self
    }
    fn strings(mut self, v: &[&str]) -> Self {
        self.0.data.set_strings(v.iter().map(|s| (*s).to_owned()).collect());
        self
    }
    fn vectors(mut self, v: &[Vec3]) -> Self {
        self.0.data.set_vectors(v.to_vec());
        self
    }
}

/// CommandUseAbility(nAbility, oTarget, vTarget, fConjureTime, sItemTag)'s arguments, the first popped first: the
/// ability, the target, the point's z, y and x (`StackPopVector` pops z first), the conjure time and the tag.
fn use_ability_args(ability: i32, target: u32, point: Vec3, conjure: f32, tag: &str) -> Vec<Value> {
    vec![
        I(ability),
        O(target),
        F(point.z),
        F(point.y),
        F(point.x),
        F(conjure),
        Value::String(tag.into()),
    ]
}

/// A constructor's case: its name, the script command, its arguments (the first popped first) and the record it makes.
struct Made(&'static str, u16, Vec<Value>, Rec);

/// Every script constructor of a command, a case each of what it keeps.
fn constructor_cases(f: &Fixture) -> Vec<Made> {
    let (t, item, place, jump) = (f.t, f.item, f.place.clone(), f.jump_place.clone());
    let res = |s: &str| Value::Resource(s.into());
    vec![
        Made(
            "a wait keeps its whole milliseconds",
            COMMAND_WAIT,
            vec![F(1.5)],
            rec(WAIT).ints(&[1500]),
        ),
        Made(
            "a wait's milliseconds are truncated",
            COMMAND_WAIT,
            vec![F(1.2345)],
            rec(WAIT).ints(&[1234]),
        ),
        Made(
            "a wait under two milliseconds keeps one",
            COMMAND_WAIT,
            vec![F(0.0019)],
            rec(WAIT).ints(&[1]),
        ),
        Made(
            "a wait of no time keeps 0",
            COMMAND_WAIT,
            vec![F(0.0)],
            rec(WAIT).ints(&[0]),
        ),
        Made(
            "a negative wait keeps 0",
            COMMAND_WAIT,
            vec![F(-2.5)],
            rec(WAIT).ints(&[0]),
        ),
        Made(
            "a wait of no number keeps the lowest int",
            COMMAND_WAIT,
            vec![F(f32::NAN)],
            rec(WAIT).ints(&[i32::MIN]),
        ),
        Made(
            "a wait past an int's milliseconds keeps the lowest int",
            COMMAND_WAIT,
            vec![F(2_147_484.0)],
            rec(WAIT).ints(&[i32::MIN]),
        ),
        Made(
            "an attack keeps its target and, as int 2, its forced result",
            COMMAND_ATTACK,
            vec![O(t), I(7)],
            rec(ATTACK).ints(&[0, 0, 7]).objects(&[t]),
        ),
        Made(
            "an attack keeps an id of no object",
            COMMAND_ATTACK,
            vec![O(NO_OBJECT), I(0)],
            rec(ATTACK).ints(&[0, 0, 0]).objects(&[NO_OBJECT]),
        ),
        Made(
            "an attack keeps OBJECT_INVALID",
            COMMAND_ATTACK,
            vec![O(OBJECT_INVALID), I(0)],
            rec(ATTACK).ints(&[0, 0, 0]).objects(&[OBJECT_INVALID]),
        ),
        Made(
            "a sheathe keeps 0",
            COMMAND_SHEATHE_WEAPONS,
            vec![],
            rec(SHEATHING).ints(&[0]),
        ),
        Made(
            "an unsheathe keeps 1",
            COMMAND_UNSHEATHE_WEAPONS,
            vec![],
            rec(SHEATHING).ints(&[1]),
        ),
        Made(
            "a move to an object keeps its maximum range first",
            COMMAND_MOVE_TO_OBJECT,
            vec![O(t), I(0), F(1.0), I(0), F(3.0)],
            rec(MOVE_TO_OBJECT).floats(&[3.0, 1.0]).flags_on(6, &[]).objects(&[t]),
        ),
        Made(
            "equal ranges stay",
            COMMAND_MOVE_TO_OBJECT,
            vec![O(t), I(0), F(2.0), I(0), F(2.0)],
            rec(MOVE_TO_OBJECT).floats(&[2.0, 2.0]).flags_on(6, &[]).objects(&[t]),
        ),
        Made(
            "negative ranges stay",
            COMMAND_MOVE_TO_OBJECT,
            vec![O(t), I(0), F(-2.0), I(0), F(-1.0)],
            rec(MOVE_TO_OBJECT).floats(&[-1.0, -2.0]).flags_on(6, &[]).objects(&[t]),
        ),
        Made(
            "a minimum above the maximum is both ranges",
            COMMAND_MOVE_TO_OBJECT,
            vec![O(t), I(0), F(3.0), I(0), F(1.0)],
            rec(MOVE_TO_OBJECT).floats(&[3.0, 3.0]).flags_on(6, &[]).objects(&[t]),
        ),
        Made(
            "a minimum above a negative maximum is both ranges",
            COMMAND_MOVE_TO_OBJECT,
            vec![O(t), I(0), F(1.0), I(0), F(-4.0)],
            rec(MOVE_TO_OBJECT).floats(&[1.0, 1.0]).flags_on(6, &[]).objects(&[t]),
        ),
        Made(
            "a move to an object runs by flag 1",
            COMMAND_MOVE_TO_OBJECT,
            vec![O(t), I(1), F(1.0), I(0), F(3.0)],
            rec(MOVE_TO_OBJECT).floats(&[3.0, 1.0]).flags_on(6, &[1]).objects(&[t]),
        ),
        Made(
            "a move to an object keeps its original position by flag 5",
            COMMAND_MOVE_TO_OBJECT,
            vec![O(t), I(0), F(1.0), I(1), F(3.0)],
            rec(MOVE_TO_OBJECT).floats(&[3.0, 1.0]).flags_on(6, &[5]).objects(&[t]),
        ),
        Made(
            "a move to an object keeps an id of no object",
            COMMAND_MOVE_TO_OBJECT,
            vec![O(NO_OBJECT), I(1), F(1.0), I(1), F(3.0)],
            rec(MOVE_TO_OBJECT)
                .floats(&[3.0, 1.0])
                .flags_on(6, &[1, 5])
                .objects(&[NO_OBJECT]),
        ),
        Made(
            "a move away is a move to the object from half a metre to none, the distance its float 4",
            COMMAND_MOVE_AWAY_FROM_OBJECT,
            vec![O(t), F(4.0), I(0)],
            rec(MOVE_TO_OBJECT)
                .floats(&[0.5, 0.0, 0.0, 0.0, 4.0])
                .flags_on(6, &[5])
                .objects(&[t]),
        ),
        Made(
            "a move away runs for any int but 0",
            COMMAND_MOVE_AWAY_FROM_OBJECT,
            vec![O(NO_OBJECT), F(-3.0), I(7)],
            rec(MOVE_TO_OBJECT)
                .floats(&[0.5, 0.0, 0.0, 0.0, -3.0])
                .flags_on(6, &[1, 5])
                .objects(&[NO_OBJECT]),
        ),
        Made(
            "a flight is static, its place and its orientation vector as they are",
            COMMAND_FLY,
            vec![place.clone(), I(0)],
            rec(FLY).fixed().flags_on(1, &[]).vectors(&[PLACE, TOWARD]),
        ),
        Made(
            "a flight's flag 0 is any int but 0",
            COMMAND_FLY,
            vec![place.clone(), I(-1)],
            rec(FLY).fixed().flags_on(1, &[0]).vectors(&[PLACE, TOWARD]),
        ),
        Made(
            "a use keeps its action as int 0",
            COMMAND_USE_OBJECT,
            vec![O(t), I(7)],
            rec(USE_OBJECT).ints(&[7]).objects(&[t]),
        ),
        Made(
            "a use keeps any action and any id",
            COMMAND_USE_OBJECT,
            vec![O(OBJECT_INVALID), I(i32::MAX)],
            rec(USE_OBJECT).ints(&[i32::MAX]).objects(&[OBJECT_INVALID]),
        ),
        Made(
            "an equip keeps the slot as int 0 and the set as int 1",
            COMMAND_EQUIP_ITEM,
            vec![O(item), I(5), I(2)],
            rec(EQUIP_ITEM).ints(&[5, 2]).objects(&[item]),
        ),
        Made(
            "an equip keeps any slot and set",
            COMMAND_EQUIP_ITEM,
            vec![O(NO_OBJECT), I(-4), I(9)],
            rec(EQUIP_ITEM).ints(&[-4, 9]).objects(&[NO_OBJECT]),
        ),
        Made(
            "an unequip keeps the item alone",
            COMMAND_UNEQUIP_ITEM,
            vec![O(item)],
            rec(UNEQUIP_ITEM).objects(&[item]),
        ),
        Made(
            "a weapon-set switch keeps the set",
            COMMAND_SWITCH_WEAPON_SET,
            vec![I(1)],
            rec(SWITCH_WEAPON_SETS).ints(&[1]),
        ),
        Made(
            "a weapon-set switch keeps any set",
            COMMAND_SWITCH_WEAPON_SET,
            vec![I(-1)],
            rec(SWITCH_WEAPON_SETS).ints(&[-1]),
        ),
        Made(
            "a jump to an object keeps its target",
            COMMAND_JUMP_TO_OBJECT,
            vec![O(t)],
            rec(JUMP_TO_OBJECT).objects(&[t]),
        ),
        Made(
            "a jump to an object keeps OBJECT_INVALID",
            COMMAND_JUMP_TO_OBJECT,
            vec![O(OBJECT_INVALID)],
            rec(JUMP_TO_OBJECT).objects(&[OBJECT_INVALID]),
        ),
        Made(
            "a jump to a location keeps its area as object 0 and asks a reachable place by flag 0",
            COMMAND_JUMP_TO_LOCATION,
            vec![jump],
            rec(JUMP_TO_LOCATION)
                .flags_on(1, &[0])
                .objects(&[PLACE_AREA])
                .vectors(&[PLACE, TOWARD]),
        ),
        Made(
            "a move to a location runs by flag 1",
            COMMAND_MOVE_TO_LOCATION,
            vec![place.clone(), I(1), I(0)],
            rec(MOVE_TO_LOCATION).flags_on(11, &[1]).vectors(&[PLACE, TOWARD]),
        ),
        Made(
            "a move to a location deactivates its owner at its end by flag 10",
            COMMAND_MOVE_TO_LOCATION,
            vec![place, I(0), I(1)],
            rec(MOVE_TO_LOCATION).flags_on(11, &[10]).vectors(&[PLACE, TOWARD]),
        ),
        Made(
            "a deathblow is static with its death int and its target",
            COMMAND_DEATH_BLOW,
            vec![O(t), I(1)],
            rec(DEATHBLOW).fixed().ints(&[1]).objects(&[t]),
        ),
        Made(
            "a deathblow keeps any death int and any id",
            COMMAND_DEATH_BLOW,
            vec![O(NO_OBJECT), I(7)],
            rec(DEATHBLOW).fixed().ints(&[7]).objects(&[NO_OBJECT]),
        ),
        Made(
            "a conversation keeps its target and its dialog",
            COMMAND_START_CONVERSATION,
            vec![O(t), res("den_talk")],
            rec(START_CONVERSATION).objects(&[t]).strings(&["den_talk"]),
        ),
        Made(
            "a conversation keeps an empty dialog and any id",
            COMMAND_START_CONVERSATION,
            vec![O(NO_OBJECT), res("")],
            rec(START_CONVERSATION).objects(&[NO_OBJECT]).strings(&[""]),
        ),
        Made(
            "a use of an ability keeps the ability, the target, the point, the conjure time and the tag",
            COMMAND_USE_ABILITY,
            use_ability_args(3, t, POINT, 0.5, "tag"),
            rec(USE_ABILITY)
                .ints(&[3])
                .floats(&[0.5])
                .objects(&[t, OBJECT_INVALID])
                .strings(&["tag"])
                .vectors(&[POINT]),
        ),
        Made(
            "a use of an ability keeps a negative conjure time and an empty tag",
            COMMAND_USE_ABILITY,
            use_ability_args(-1, OBJECT_INVALID, POINT, -1.0, ""),
            rec(USE_ABILITY)
                .ints(&[-1])
                .floats(&[-1.0])
                .objects(&[OBJECT_INVALID, OBJECT_INVALID])
                .strings(&[""])
                .vectors(&[POINT]),
        ),
    ]
}

/// When a script calls a command's constructor, the script command shall immediately push one command whose saved
/// record holds the constructor's type, static word and arguments in the exe's layout. [COMMANDWAIT 0x0066FDB0,
/// COMMANDATTACK 0x0066E710, COMMANDSHEATHEORUNSHEATHEWEAPONS 0x0066FB30, COMMANDMOVETOOBJECT 0x0066F260,
/// COMMANDMOVEAWAYFROMOBJECT 0x0066F430, COMMANDFLY 0x0066F5C0, COMMANDUSEOBJECT 0x0066F770, CommandEquipOrUnequipItem
/// 0x0066F8B0, PopEquipSlotAndWeaponSet 0x00651150, COMMANDSWITCHWEAPONSET 0x0066FA20, COMMANDJUMPTOOBJECT 0x0066FEF0,
/// COMMANDJUMPTOLOCATION 0x00670010, COMMANDMOVETOLOCATION 0x0066F080, COMMANDDEATHBLOW 0x0066E860,
/// COMMANDSTARTCONVERSATION 0x0066E1F0, COMMANDUSEABILITY 0x006701B0; Command::Write 0x007439C0]
#[test]
fn a_constructor_pushes_a_command_holding_its_type_and_arguments_in_the_exes_layout() {
    let mut f = fixture();
    for Made(case, command, args, want) in constructor_cases(&f) {
        let v = made(&mut f.w, f.c, command, &args);
        assert_eq!(record(&v), want.0, "{case}");
    }
}

/// When a script calls a command's constructor, the script command shall immediately give the command a sequence number
/// not 0 and not the last call's, and queue it on no object. [CommandPool::New 0x007468C0, each constructor]
#[test]
fn each_constructor_call_makes_a_new_command_queued_nowhere() {
    let mut f = fixture();
    for Made(case, command, args, _) in constructor_cases(&f) {
        let first = made(&mut f.w, f.c, command, &args);
        let second = made(&mut f.w, f.c, command, &args);
        let (a, b) = (held(&first).id, held(&second).id);
        assert!(a != 0 && b != 0 && a != b, "{case}: {a} {b}");
        assert_eq!(answer(&mut f.w, f.c, GET_COMMAND_QUEUE_SIZE, &[O(f.c)]), I(0), "{case}");
        let current = null(&mut f.w, f.c);
        assert_eq!(answer(&mut f.w, f.c, GET_COMMAND_TYPE, &[current]), I(0), "{case}");
    }
}

/// When a script calls CommandTurn(a), the script command shall immediately push a turn (41), not static, whose record
/// holds vector 0 (-sin a, -cos a, 0) within 1e-5 and nothing else. [COMMANDTURN 0x0066E9D0: 0x0066EAA3, 0x0066EAC5,
/// 0x0066EACA; Vector::FromAngle 0x004EAE30]
#[test]
fn a_turn_keeps_the_script_facings_direction_as_its_vector_0() {
    // (case, script facing, direction)
    let cases = [
        ("0 points along -y", 0.0, Vec3::new(0.0, -1.0, 0.0)),
        ("90 points along -x", 90.0, Vec3::new(-1.0, 0.0, 0.0)),
        ("-90 points along +x", -90.0, Vec3::new(1.0, 0.0, 0.0)),
        ("180 points along +y", 180.0, Vec3::new(0.0, 1.0, 0.0)),
        ("30 is between", 30.0, Vec3::new(-0.5, -(0.75f32).sqrt(), 0.0)),
        (
            "past a full circle points the same way",
            390.0,
            Vec3::new(-0.5, -(0.75f32).sqrt(), 0.0),
        ),
        (
            "a negative turn past a circle the same",
            -330.0,
            Vec3::new(-0.5, -(0.75f32).sqrt(), 0.0),
        ),
    ];
    let mut f = fixture();
    for (case, facing, way) in cases {
        let v = made(&mut f.w, f.c, COMMAND_TURN, &[F(facing)]);
        let mut got = record(&v);
        assert_eq!((got.kind, got.is_static), (TURN as u8, false), "{case}");
        let vectors = got.data.vectors().to_vec();
        got.data.set_vectors(Vec::new());
        assert!(
            matches!(vectors[..], [d] if (d - way).length() <= DIRECTION_TOLERANCE),
            "{case}: {vectors:?}"
        );
        assert_eq!(got, rec(TURN).0, "{case}: nothing but vector 0");
    }
}

/// When a script calls CommandMoveToMultiLocations, the script command shall immediately push a type 22 command with
/// the count as int 4, the first place (at most the last) as ints 5, 6, place i as vector 5 + i.
/// [COMMANDMOVETOMULTILOCATIONS 0x00673280: 0x0067338F, 0x006733CF, 0x006733E0..0x00673407, 0x00673415, 0x00673423]
#[test]
fn a_move_through_places_keeps_its_count_its_first_place_and_each_position() {
    /// The record's ints 4 to 6 and its two flags.
    struct Case(&'static str, usize, i32, i32, i32, [i32; 3]);
    let cases = [
        Case("the first place as given", 3, 0, 0, 0, [3, 0, 0]),
        Case("a first place inside the list stays", 3, 2, 0, 0, [3, 2, 2]),
        Case("a first place at the count is the last", 3, 3, 1, 0, [3, 2, 2]),
        Case("a first place past the count is the last", 3, 9, 0, 1, [3, 2, 2]),
        Case("a negative first place is never raised", 3, -1, 1, 1, [3, -1, -1]),
        Case("a first place far below 0 stays", 3, -5, 0, 0, [3, -5, -5]),
        Case("no place at all is first place -1", 0, 0, 0, 0, [0, -1, -1]),
        Case("two places, the first past them", 2, 5, 1, 1, [2, 1, 1]),
    ];
    let places = [
        Vec3::new(1.0, 2.0, 3.0),
        Vec3::new(-4.0, 5.0, 0.0),
        Vec3::new(7.0, 0.0, -1.0),
    ];
    let mut f = fixture();
    for Case(case, count, first, run, looped, ints) in cases {
        let array: Vec<Value> = places[..count]
            .iter()
            .map(|p| location(PLACE_AREA, *p, TOWARD))
            .collect();
        let array = Value::array(0x41, array);
        let v = made(
            &mut f.w,
            f.c,
            COMMAND_MOVE_TO_MULTI_LOCATIONS,
            &[array, I(run), I(first), I(looped)],
        );
        let got = record(&v);
        assert_eq!(got.kind, MOVE_TO_POINTS as u8, "{case}");
        assert_eq!(got.data.ints()[4..7], ints, "{case}");
        let on = |i: usize| got.data.flags().get(i).copied().unwrap_or(0);
        assert_eq!((on(1), on(crate::ai::multi_move::LOOP_FLAG)), (run, looped), "{case}");
        let mut vectors = vec![Vec3::ZERO; 5];
        vectors.extend_from_slice(&places[..count]);
        assert_eq!(got.data.vectors(), vectors, "{case}");
        assert!(got.data.floats().is_empty() && got.data.objects().is_empty(), "{case}");
    }
}

/// If the script runs with no valid OBJECT_SELF, then CommandStartConversation shall immediately push a command of
/// type 0 holding nothing; a script run for an id, whether or not it still names an object, makes the conversation.
/// [COMMANDSTARTCONVERSATION 0x0066E1F0: the implementer's flag tested, `CMP [ESI+4], 1` at 0x0066E2A3, `JNZ` at
/// 0x0066E2AD; the flag is RunScript 0x00A31E70's, clear with the object -1]
#[test]
fn a_conversation_made_for_no_valid_self_is_a_command_of_no_type() {
    let mut f = fixture();
    let args = [O(f.t), Value::Resource("d".into())];
    let v = made(&mut f.w, OBJECT_INVALID, COMMAND_START_CONVERSATION, &args);
    assert_eq!(record(&v), rec(0).0, "OBJECT_INVALID");
    let v = made(&mut f.w, NO_OBJECT, COMMAND_START_CONVERSATION, &args);
    assert_eq!(
        record(&v),
        rec(START_CONVERSATION).objects(&[f.t]).strings(&["d"]).0,
        "an id of no object"
    );
}

/// When a script adds a command, the command queue shall immediately hold a copy whose record is the command's, its
/// static word AddCommand's bStatic. [ADDCOMMAND 0x0066E0E0: the static word written at 0x0066E19B; COMMANDDEATHBLOW
/// 0x0066E860 static at 0x0066E973; COMMANDFLY 0x0066F5C0 static at 0x0066F66C]
#[test]
fn a_queued_command_keeps_the_commands_record_with_add_commands_static_word() {
    let mut f = fixture();
    let (c, t, place) = (f.c, f.t, f.place.clone());
    // (case, the command, bStatic)
    let cases = [
        (
            "a turn keeps its direction",
            made(&mut f.w, c, COMMAND_TURN, &[F(30.0)]),
            0,
        ),
        (
            "a static deathblow added with 0 is not static",
            made(&mut f.w, c, COMMAND_DEATH_BLOW, &[O(t), I(1)]),
            0,
        ),
        (
            "a deathblow added with 1 is static",
            made(&mut f.w, c, COMMAND_DEATH_BLOW, &[O(t), I(1)]),
            1,
        ),
        (
            "a static flight added with 0 is not static",
            made(&mut f.w, c, COMMAND_FLY, &[place, I(0)]),
            0,
        ),
        (
            "a wait added with 1 is static",
            made(&mut f.w, c, COMMAND_WAIT, &[F(1.0)]),
            1,
        ),
    ];
    for (i, (case, v, is_static)) in cases.into_iter().enumerate() {
        call(&mut f.w, c, ADD_COMMAND, &[O(c), v.clone(), I(0), I(is_static), I(0)]);
        let queued = made(&mut f.w, c, GET_COMMAND_BY_INDEX, &[O(c), I(i as i32)]);
        let mut want = record(&v);
        want.is_static = is_static == 1;
        assert_eq!(record(&queued), want, "{case}");
    }
}

/// When a script asks GetCommandType of a command, the script command shall immediately answer the type its
/// constructor wrote, or 0 for a null command. [GETCOMMANDTYPE 0x0066EBA0: the read at 0x0066EBD4, `JZ` at 0x0066EBD2]
#[test]
fn get_command_type_answers_the_constructors_type_or_0() {
    let mut f = fixture();
    let (c, t, item, place) = (f.c, f.t, f.item, f.place.clone());
    let w = &mut f.w;
    // (case, the command, the answer)
    let cases = [
        ("a wait", made(w, c, COMMAND_WAIT, &[F(1.0)]), WAIT),
        ("an attack", made(w, c, COMMAND_ATTACK, &[O(c), I(0)]), ATTACK),
        ("a sheathe", made(w, c, COMMAND_SHEATHE_WEAPONS, &[]), SHEATHING),
        ("a turn", made(w, c, COMMAND_TURN, &[F(30.0)]), TURN),
        (
            "a jump to an object",
            made(w, c, COMMAND_JUMP_TO_OBJECT, &[O(t)]),
            JUMP_TO_OBJECT,
        ),
        (
            "a move away is a move to the object",
            made(w, c, COMMAND_MOVE_AWAY_FROM_OBJECT, &[O(t), F(4.0), I(0)]),
            MOVE_TO_OBJECT,
        ),
        (
            "a use of an ability",
            made(w, c, COMMAND_USE_ABILITY, &use_ability_args(3, c, POINT, 0.5, "")),
            USE_ABILITY,
        ),
        ("a flight", made(w, c, COMMAND_FLY, &[place, I(0)]), FLY),
        (
            "an equip",
            made(w, c, COMMAND_EQUIP_ITEM, &[O(item), I(5), I(2)]),
            EQUIP_ITEM,
        ),
        ("an unequip", made(w, c, COMMAND_UNEQUIP_ITEM, &[O(item)]), UNEQUIP_ITEM),
        ("a use", made(w, c, COMMAND_USE_OBJECT, &[O(t), I(0)]), USE_OBJECT),
        (
            "a weapon-set switch",
            made(w, c, COMMAND_SWITCH_WEAPON_SET, &[I(1)]),
            SWITCH_WEAPON_SETS,
        ),
        ("the null command", null(w, c), 0),
        ("a handle to no command", NO_COMMAND, 0),
    ];
    for (case, v, kind) in cases {
        assert_eq!(answer(w, c, GET_COMMAND_TYPE, &[v]), I(kind), "{case}");
    }
}

/// When a script asks GetCommandPriority of any command, the script command shall immediately answer 0.
/// [GETCOMMANDPRIORITY 0x0066EC10: `PUSH 0x0` at 0x0066EC42]
#[test]
fn get_command_priority_answers_0_for_any_command() {
    let mut f = fixture();
    let (c, place) = (f.c, f.place.clone());
    let fly = made(&mut f.w, c, COMMAND_FLY, &[place, I(0)]);
    call(&mut f.w, c, ADD_COMMAND, &[O(c), fly, I(0), I(1), I(0)]);
    f.w.start_next(c, &crate::game::NoTables);
    let order = CommandData {
        kind: WAIT,
        floats: vec![2.0],
        ..CommandData::default()
    };
    queue_player_command(
        &mut crate::scripting::delivery::functions(&mut f.w).game,
        c,
        order,
        false,
    );
    let w = &mut f.w;
    // (case, the command)
    let cases = [
        ("a constructor's wait", made(w, c, COMMAND_WAIT, &[F(1.0)])),
        ("a constructor's attack", made(w, c, COMMAND_ATTACK, &[O(c), I(1)])),
        ("a static command under way", made(w, c, GET_CURRENT_COMMAND, &[O(c)])),
        (
            "a player's order in the queue",
            made(w, c, GET_COMMAND_BY_INDEX, &[O(c), I(0)]),
        ),
        ("a handle to no command", NO_COMMAND),
    ];
    for (case, v) in cases {
        assert_eq!(answer(w, c, GET_COMMAND_PRIORITY, &[v]), I(0), "{case}");
    }
}

/// When a script asks GetCommandInt(command, i), the script command shall immediately answer the int at i of the exe's
/// layout, 0 past the end, for a negative i or for a null command. [GETCOMMANDINT 0x0066EC70; CDataArrays::GetInteger
/// 0x00A5A220; `JZ` at 0x0066ECBE]
#[test]
fn get_command_int_answers_the_int_at_the_index_of_the_exes_layout() {
    let mut f = fixture();
    let (c, t, item, place, jump) = (f.c, f.t, f.item, f.place.clone(), f.jump_place.clone());
    let w = &mut f.w;
    let wait = made(w, c, COMMAND_WAIT, &[F(1.5)]);
    let attack = made(w, c, COMMAND_ATTACK, &[O(t), I(7)]);
    let equip = made(w, c, COMMAND_EQUIP_ITEM, &[O(item), I(5), I(2)]);
    let none = null(w, c);
    // (case, the command, the index, the answer)
    let cases = [
        ("a wait's int 0 is its milliseconds", wait.clone(), 0, 1500),
        ("a quarter second is 250", made(w, c, COMMAND_WAIT, &[F(0.25)]), 0, 250),
        ("a wait has no int 1", wait.clone(), 1, 0),
        ("an attack's int 0 is 0", attack.clone(), 0, 0),
        ("an attack's int 1 is 0", attack.clone(), 1, 0),
        ("an attack's int 2 is its forced result", attack.clone(), 2, 7),
        ("an attack has no int 3", attack, 3, 0),
        (
            "a use of an ability's int 0 is the ability",
            made(w, c, COMMAND_USE_ABILITY, &use_ability_args(12, c, POINT, 0.5, "")),
            0,
            12,
        ),
        (
            "a move to a location keeps no int, run or not",
            made(w, c, COMMAND_MOVE_TO_LOCATION, &[place, I(1), I(0)]),
            0,
            0,
        ),
        (
            "a jump to a location keeps no int",
            made(w, c, COMMAND_JUMP_TO_LOCATION, &[jump]),
            0,
            0,
        ),
        (
            "a use's int 0 is its action",
            made(w, c, COMMAND_USE_OBJECT, &[O(t), I(7)]),
            0,
            7,
        ),
        (
            "a switch's int 0 is its set",
            made(w, c, COMMAND_SWITCH_WEAPON_SET, &[I(-1)]),
            0,
            -1,
        ),
        ("an equip's int 0 is its slot", equip.clone(), 0, 5),
        ("an equip's int 1 is its set", equip, 1, 2),
        ("a sheathe's int 0 is 0", made(w, c, COMMAND_SHEATHE_WEAPONS, &[]), 0, 0),
        (
            "an unsheathe's int 0 is 1",
            made(w, c, COMMAND_UNSHEATHE_WEAPONS, &[]),
            0,
            1,
        ),
        ("far past the end", wait.clone(), 1000, 0),
        ("index -1", wait.clone(), -1, 0),
        ("the lowest index", wait, i32::MIN, 0),
        ("the null command at 0", none.clone(), 0, 0),
        ("the null command at 2", none.clone(), 2, 0),
        ("the null command at -1", none, -1, 0),
        ("a handle to no command", NO_COMMAND, 0, 0),
    ];
    for (case, v, index, want) in cases {
        assert_eq!(answer(w, c, GET_COMMAND_INT, &[v, I(index)]), I(want), "{case}");
    }
}

/// When a script asks GetCommandFloat(command, i), the script command shall immediately answer the float at i of the
/// exe's layout, 0.0 past the end, for a negative i or for a null command. [GETCOMMANDFLOAT 0x0066EDB0;
/// CDataArrays::GetFloat 0x00A5A250: `JNC` at 0x00A5A26A, `FLDZ` at 0x00A5A279; `JZ` at 0x0066EE08]
#[test]
fn get_command_float_answers_the_float_at_the_index_of_the_exes_layout() {
    let mut f = fixture();
    let (c, t) = (f.c, f.t);
    let w = &mut f.w;
    let to = made(w, c, COMMAND_MOVE_TO_OBJECT, &[O(t), I(0), F(1.0), I(0), F(3.0)]);
    let away = made(w, c, COMMAND_MOVE_AWAY_FROM_OBJECT, &[O(t), F(6.0), I(1)]);
    let wait = made(w, c, COMMAND_WAIT, &[F(1.5)]);
    let none = null(w, c);
    // (case, the command, the index, the answer)
    let cases = [
        ("a move to an object's float 0 is its maximum", to.clone(), 0, 3.0),
        ("a move to an object's float 1 is its minimum", to.clone(), 1, 1.0),
        ("past the end", to.clone(), 2, 0.0),
        ("index -1", to, -1, 0.0),
        ("a move away's float 0 is a half", away.clone(), 0, 0.5),
        ("a move away's float 1 is 0", away.clone(), 1, 0.0),
        ("a move away's gap is 0", away.clone(), 3, 0.0),
        ("a move away's float 4 is its distance", away, 4, 6.0),
        ("a wait keeps no float 0", wait.clone(), 0, 0.0),
        ("a wait keeps no float 1", wait, 1, 0.0),
        ("a turn keeps no float", made(w, c, COMMAND_TURN, &[F(30.0)]), 0, 0.0),
        (
            "a use of an ability's float 0 is its conjure time",
            made(w, c, COMMAND_USE_ABILITY, &use_ability_args(3, c, POINT, 2.25, "")),
            0,
            2.25,
        ),
        (
            "a negative conjure time",
            made(w, c, COMMAND_USE_ABILITY, &use_ability_args(3, c, POINT, -1.0, "")),
            0,
            -1.0,
        ),
        ("the null command at 0", none.clone(), 0, 0.0),
        ("the null command at 3", none.clone(), 3, 0.0),
        ("the null command at -1", none, -1, 0.0),
    ];
    for (case, v, index, want) in cases {
        assert_eq!(answer(w, c, GET_COMMAND_FLOAT, &[v, I(index)]), F(want), "{case}");
    }
}

/// When a script asks GetCommandObject(command, i), the script command shall immediately answer the object at i,
/// OBJECT_INVALID past the end, for a negative i or for a null command. [GETCOMMANDOBJECT 0x0066EF20: `OR ESI, -1` at
/// 0x0066EF44, `JZ` at 0x0066EF77; CDataArrays::GetObject 0x00A5A2B0: `CMP`/`JNC` at 0x00A5A2CA]
#[test]
fn get_command_object_answers_the_object_at_the_index() {
    let mut f = fixture();
    let (c, t, jump) = (f.c, f.t, f.jump_place.clone());
    let w = &mut f.w;
    let attack = made(w, c, COMMAND_ATTACK, &[O(t), I(0)]);
    let ability = made(w, c, COMMAND_USE_ABILITY, &use_ability_args(3, t, POINT, 0.5, ""));
    let wait = made(w, c, COMMAND_WAIT, &[F(1.0)]);
    let none = null(w, c);
    // (case, the command, the index, the answer)
    let cases = [
        ("an attack's object 0 is its target", attack.clone(), 0, t),
        ("past the end", attack.clone(), 1, OBJECT_INVALID),
        ("far past the end", attack.clone(), 100, OBJECT_INVALID),
        ("index -1", attack, -1, OBJECT_INVALID),
        ("a wait keeps no object 0", wait.clone(), 0, OBJECT_INVALID),
        ("a wait keeps no object at -1", wait, -1, OBJECT_INVALID),
        (
            "a jump to a location's object 0 is its area",
            made(w, c, COMMAND_JUMP_TO_LOCATION, &[jump]),
            0,
            PLACE_AREA,
        ),
        (
            "a use's object 0 is its target",
            made(w, c, COMMAND_USE_OBJECT, &[O(NO_OBJECT), I(0)]),
            0,
            NO_OBJECT,
        ),
        (
            "a jump to an object's object 0 is its target",
            made(w, c, COMMAND_JUMP_TO_OBJECT, &[O(t)]),
            0,
            t,
        ),
        ("a use of an ability's object 0 is its target", ability.clone(), 0, t),
        (
            "a use of an ability's object 1 is OBJECT_INVALID",
            ability,
            1,
            OBJECT_INVALID,
        ),
        ("the null command at 0", none.clone(), 0, OBJECT_INVALID),
        ("the null command at 3", none.clone(), 3, OBJECT_INVALID),
        ("the null command at -1", none, -1, OBJECT_INVALID),
    ];
    for (case, v, index, want) in cases {
        assert_eq!(answer(w, c, GET_COMMAND_OBJECT, &[v, I(index)]), O(want), "{case}");
    }
}

/// When a script reads a command's type, priority, int, float, object or player's word, the script command shall never
/// change that command or its queued copy, so a second read answers the same.
/// [GETCOMMANDTYPE 0x0066EBA0, GETCOMMANDPRIORITY 0x0066EC10, GETCOMMANDINT 0x0066EC70, GETCOMMANDFLOAT 0x0066EDB0,
/// GETCOMMANDOBJECT 0x0066EF20, ISCOMMANDPLAYERISSUED 0x00651090: each reads the handler's own copy, then releases it]
#[test]
fn reading_a_command_changes_neither_it_nor_the_queued_copy() {
    // (case, the reader, its arguments after the command)
    let cases: [(&str, u16, Vec<Value>); 6] = [
        ("GetCommandType", GET_COMMAND_TYPE, vec![]),
        ("GetCommandPriority", GET_COMMAND_PRIORITY, vec![]),
        ("GetCommandInt", GET_COMMAND_INT, vec![I(0)]),
        ("GetCommandFloat", GET_COMMAND_FLOAT, vec![I(1)]),
        ("GetCommandObject", GET_COMMAND_OBJECT, vec![I(0)]),
        ("GetCommandIsPlayerIssued", GET_COMMAND_IS_PLAYER_ISSUED, vec![]),
    ];
    for (case, reader, rest) in cases {
        let mut f = fixture();
        let (c, t) = (f.c, f.t);
        let v = made(&mut f.w, c, COMMAND_MOVE_TO_OBJECT, &[O(t), I(1), F(1.0), I(0), F(3.0)]);
        call(&mut f.w, c, ADD_COMMAND, &[O(c), v.clone(), I(0), I(0), I(0)]);
        let queued = made(&mut f.w, c, GET_COMMAND_BY_INDEX, &[O(c), I(0)]);
        let (before, queued_before) = (record(&v), record(&queued));
        let args: Vec<Value> = std::iter::once(v.clone()).chain(rest).collect();
        let first = answer(&mut f.w, c, reader, &args);
        assert_eq!(answer(&mut f.w, c, reader, &args), first, "{case}");
        assert_eq!(record(&v), before, "{case}");
        let queued = made(&mut f.w, c, GET_COMMAND_BY_INDEX, &[O(c), I(0)]);
        assert_eq!(record(&queued), queued_before, "{case}");
        assert_eq!(
            held(&queued).id,
            held(&v).id,
            "{case}: the queued copy keeps its number"
        );
    }
}

/// When a script calls SetCommandInt on any command, the script command shall immediately change nothing: the command,
/// a queued one and the one under way read their old ints after. [SETCOMMANDINT 0x0066ED10: the set on the handler's
/// own copy at 0x0066ED8D, released at 0x0066ED99; `JZ` at 0x0066ED7E]
#[test]
fn set_command_int_changes_no_command() {
    let mut f = fixture();
    let c = f.c;
    for seconds in [1.0, 2.0, 3.0] {
        let wait = made(&mut f.w, c, COMMAND_WAIT, &[F(seconds)]);
        call(&mut f.w, c, ADD_COMMAND, &[O(c), wait, I(0), I(0), I(0)]);
    }
    f.w.start_next(c, &crate::game::NoTables);
    let w = &mut f.w;
    // (case, the command, the int, the index)
    let cases = [
        (
            "an attack's forced result",
            made(w, c, COMMAND_ATTACK, &[O(c), I(3)]),
            9,
            2,
        ),
        ("an attack's int 0", made(w, c, COMMAND_ATTACK, &[O(c), I(3)]), 9, 0),
        ("past the end", made(w, c, COMMAND_ATTACK, &[O(c), I(3)]), 4, 6),
        (
            "an animation's index -1",
            made(w, c, COMMAND_PLAY_ANIMATION, &[I(640), I(1), I(0), I(1)]),
            7,
            -1,
        ),
        ("the command under way", made(w, c, GET_CURRENT_COMMAND, &[O(c)]), 77, 0),
        (
            "a queued command",
            made(w, c, GET_COMMAND_BY_INDEX, &[O(c), I(1)]),
            77,
            0,
        ),
        ("the null command", null(w, c), 5, 0),
        ("a handle to no command", NO_COMMAND, 5, 0),
    ];
    let current = made(w, c, GET_CURRENT_COMMAND, &[O(c)]);
    let queue = |w: &mut World| -> Vec<SavedCommand> {
        (0..2)
            .map(|i| {
                let v = made(w, c, GET_COMMAND_BY_INDEX, &[O(c), I(i)]);
                record(&v)
            })
            .collect()
    };
    let (current_before, queue_before) = (record(&current), queue(w));
    for (case, v, value, index) in cases {
        let before = (v != NO_COMMAND).then(|| record(&v));
        let ints_before = answer(w, c, GET_COMMAND_INT, &[v.clone(), I(index)]);
        assert!(
            call(w, c, SET_COMMAND_INT, &[v.clone(), I(value), I(index)]).is_empty(),
            "{case}"
        );
        assert_eq!(
            answer(w, c, GET_COMMAND_INT, &[v.clone(), I(index)]),
            ints_before,
            "{case}"
        );
        if let Some(before) = before {
            assert_eq!(record(&v), before, "{case}");
        }
        let now = made(w, c, GET_CURRENT_COMMAND, &[O(c)]);
        assert_eq!(record(&now), current_before, "{case}");
        assert_eq!(queue(w), queue_before, "{case}");
    }
}

/// When a script calls SetCommandFloat(command, value, i), the script command shall immediately push a copy with the
/// same number and float i set, the floats before it kept or 0.0, and -1 clearing all. [SETCOMMANDFLOAT 0x0066EE60: the
/// set at 0x0066EEDE on the handler's copy, pushed at 0x0066EEF0; CDataArrays::SetFloat 0x00A5B7D0,
/// `std::vector<float>::resize`]
#[test]
fn set_command_float_pushes_a_copy_with_the_float_set() {
    // (case, the value, the index, the copy's floats)
    let cases: [(&str, f32, i32, &[f32]); 5] = [
        ("index 0 replaces float 0", 5.0, 0, &[5.0, 1.0]),
        ("an index inside replaces that float alone", 5.0, 1, &[3.0, 5.0]),
        ("an index at the end grows the list by one", 6.0, 2, &[3.0, 1.0, 6.0]),
        (
            "an index past the end fills the gap with 0.0",
            5.0,
            4,
            &[3.0, 1.0, 0.0, 0.0, 5.0],
        ),
        ("index -1 clears every float", 5.0, -1, &[]),
    ];
    let mut f = fixture();
    let (c, t) = (f.c, f.t);
    let v = made(&mut f.w, c, COMMAND_MOVE_TO_OBJECT, &[O(t), I(0), F(1.0), I(0), F(3.0)]);
    let before = record(&v);
    for (case, value, index, floats) in cases {
        let copy = made(&mut f.w, c, SET_COMMAND_FLOAT, &[v.clone(), F(value), I(index)]);
        let mut want = before.clone();
        want.data.set_floats(floats.to_vec());
        assert_eq!(record(&copy), want, "{case}");
        assert_eq!(held(&copy).id, held(&v).id, "{case}: the same number");
        assert_eq!(record(&v), before, "{case}: the command passed is unchanged");
        for (i, want) in floats.iter().chain([&0.0]).enumerate() {
            let got = answer(&mut f.w, c, GET_COMMAND_FLOAT, &[copy.clone(), I(i as i32)]);
            assert_eq!(got, F(*want), "{case}: float {i}");
        }
    }
    let none = null(&mut f.w, c);
    let copy = made(&mut f.w, c, SET_COMMAND_FLOAT, &[none, F(5.0), I(0)]);
    assert_eq!(
        answer(&mut f.w, c, GET_COMMAND_TYPE, std::slice::from_ref(&copy)),
        I(0),
        "a null command"
    );
    assert_eq!(
        answer(&mut f.w, c, GET_COMMAND_FLOAT, &[copy, I(0)]),
        F(0.0),
        "a null command"
    );
}

/// When a script calls SetCommandFloat on a wait at any index, the script command shall immediately push a wait whose
/// time, its int 0 in milliseconds, is the wait's own. [SETCOMMANDFLOAT 0x0066EE60; COMMANDWAIT 0x0066FDB0: the time
/// set as int 0 at 0x0066FE83]
#[test]
fn set_command_float_never_changes_a_waits_time() {
    let mut f = fixture();
    let c = f.c;
    let wait = made(&mut f.w, c, COMMAND_WAIT, &[F(1.0)]);
    for (case, index) in [("index 0", 0), ("past the end", 2), ("index -1", -1)] {
        let copy = made(&mut f.w, c, SET_COMMAND_FLOAT, &[wait.clone(), F(5.0), I(index)]);
        assert_eq!(record(&copy), rec(WAIT).ints(&[1000]).0, "{case}");
    }
}

/// When a script calls SetCommandObject(command, object, i), the script command shall immediately push a copy with
/// object i set, the gap before it id 0, and -1 emptying the list.
/// [SETCOMMANDOBJECT 0x0066EFC0: the set at 0x0066F03D, pushed at 0x0066F04F; CDataArrays::SetObject 0x00A5B950:
/// `resize` at 0x00A5B9CF, the store at 0x00A5B9F8; COMMANDJUMPTOLOCATION 0x00670010: object 0 at 0x0067012A]
#[test]
fn set_command_object_pushes_a_copy_with_the_object_set() {
    let mut f = fixture();
    let (c, t, jump) = (f.c, f.t, f.jump_place.clone());
    const SET: u32 = 0x0012_3456;
    let w = &mut f.w;
    let attack = made(w, c, COMMAND_ATTACK, &[O(t), I(7)]);
    let ability = made(w, c, COMMAND_USE_ABILITY, &use_ability_args(3, c, POINT, 0.5, ""));
    let jump = made(w, c, COMMAND_JUMP_TO_LOCATION, &[jump]);
    // (case, the command, the index, the copy's objects as GetCommandObject reads them)
    let cases: [(&str, Value, i32, Vec<u32>); 7] = [
        ("an index inside replaces that object", attack.clone(), 0, vec![SET]),
        (
            "an index past the end fills the gap with id 0",
            attack.clone(),
            3,
            vec![t, 0, 0, SET],
        ),
        ("index -1 empties the list", attack.clone(), -1, vec![]),
        (
            "an object 1 already there keeps OBJECT_INVALID",
            ability,
            2,
            vec![c, OBJECT_INVALID, SET],
        ),
        ("a jump's object 0 is its area", jump.clone(), 0, vec![SET]),
        ("a jump emptied loses its area", jump, -1, vec![]),
        ("a null command comes back null", null(w, c), 0, vec![]),
    ];
    for (case, v, index, objects) in cases {
        let before = record(&v);
        let copy = made(w, c, SET_COMMAND_OBJECT, &[v.clone(), O(SET), I(index)]);
        for (i, want) in objects.iter().chain([&OBJECT_INVALID]).enumerate() {
            let got = answer(w, c, GET_COMMAND_OBJECT, &[copy.clone(), I(i as i32)]);
            assert_eq!(got, O(*want), "{case}: object {i}");
        }
        let type_of = |w: &mut World, v: &Value| answer(w, c, GET_COMMAND_TYPE, std::slice::from_ref(v));
        assert_eq!(type_of(w, &copy), type_of(w, &v), "{case}: the type kept");
        assert_eq!(held(&copy).id, held(&v).id, "{case}: the same number");
        assert_eq!(record(&v), before, "{case}: the command passed is unchanged");
    }
    let copy = made(w, c, SET_COMMAND_OBJECT, &[attack, O(SET), I(0)]);
    assert_eq!(
        answer(w, c, GET_COMMAND_INT, &[copy, I(2)]),
        I(7),
        "the forced result kept"
    );
}

/// When a script asks GetCommandIsPlayerIssued of a command, the script command shall immediately answer 1 for an
/// order the player's command queued and 0 for a script's command or a null command. [ISCOMMANDPLAYERISSUED 0x00651090:
/// the word +0x10 read at 0x006510C0, 0 for a null command at 0x006510BA; QueuePlayerCommand 0x0073D060]
#[test]
fn get_command_is_player_issued_answers_whether_the_player_ordered_it() {
    let mut f = fixture();
    let c = f.c;
    let wait = made(&mut f.w, c, COMMAND_WAIT, &[F(1.0)]);
    call(&mut f.w, c, ADD_COMMAND, &[O(c), wait.clone(), I(0), I(0), I(0)]);
    let order = CommandData {
        kind: ATTACK,
        ..CommandData::default()
    };
    assert!(queue_player_command(
        &mut crate::scripting::delivery::functions(&mut f.w).game,
        c,
        order,
        false
    ));
    let size = match answer(&mut f.w, c, GET_COMMAND_QUEUE_SIZE, &[O(c)]) {
        I(n) => n,
        other => panic!("{other:?}"),
    };
    let mut seen = Vec::new();
    for i in 0..size {
        let v = made(&mut f.w, c, GET_COMMAND_BY_INDEX, &[O(c), I(i)]);
        let kind = answer(&mut f.w, c, GET_COMMAND_TYPE, std::slice::from_ref(&v));
        seen.push((kind, answer(&mut f.w, c, GET_COMMAND_IS_PLAYER_ISSUED, &[v])));
    }
    assert!(seen.contains(&(I(WAIT), I(0))), "a script's queued command: {seen:?}");
    assert!(seen.contains(&(I(ATTACK), I(1))), "the player's order: {seen:?}");
    let none = null(&mut f.w, c);
    let past = made(&mut f.w, c, GET_COMMAND_BY_INDEX, &[O(c), I(5)]);
    // (case, the command)
    for (case, v) in [
        ("a constructor's command", wait),
        ("the null command", none),
        ("past the queue", past),
    ] {
        assert_eq!(answer(&mut f.w, c, GET_COMMAND_IS_PLAYER_ISSUED, &[v]), I(0), "{case}");
    }
}

/// When a save's command is loaded, the load shall immediately make a command whose record, written again, is the
/// saved one. [Command::Read 0x00744DF0, Command::Write 0x007439C0]
#[test]
fn a_loaded_commands_record_is_the_saved_one() {
    let mut f = fixture();
    let (c, t, place, jump) = (f.c, f.t, f.place.clone(), f.jump_place.clone());
    /// The owner's area and facing a load hands on: not the jump's own area.
    const OWNER_AREA: u32 = 9;
    let array = Value::array(0x41, vec![place.clone(), jump.clone()]);
    let w = &mut f.w;
    // (case, the command)
    let cases = [
        (
            "a wait keeps its whole milliseconds",
            made(w, c, COMMAND_WAIT, &[F(1.2345)]),
        ),
        (
            "an attack keeps its forced result",
            made(w, c, COMMAND_ATTACK, &[O(t), I(7)]),
        ),
        (
            "a jump keeps its own area",
            made(w, c, COMMAND_JUMP_TO_LOCATION, &[jump]),
        ),
        (
            "a move keeps its place and orientation",
            made(w, c, COMMAND_MOVE_TO_LOCATION, &[place.clone(), I(1), I(1)]),
        ),
        (
            "a flight keeps its place and its static word",
            made(w, c, COMMAND_FLY, &[place, I(1)]),
        ),
        (
            "a move through places keeps their positions",
            made(w, c, COMMAND_MOVE_TO_MULTI_LOCATIONS, &[array, I(1), I(0), I(0)]),
        ),
        ("a turn keeps its direction", made(w, c, COMMAND_TURN, &[F(30.0)])),
    ];
    for (case, v) in cases {
        let saved = record(&v);
        assert_eq!(
            CommandData::from_saved(&saved, OWNER_AREA, 0.0).to_saved(),
            saved,
            "{case}"
        );
    }
}

/// A value on the stack as a test expects it: exactly this value, any command, or a command with this record.
enum Cell {
    Is(Value),
    Command,
    Record(Rec),
}

/// When a script command runs, the script command shall immediately pop its arguments in script.ldf's order and push
/// its one declared return, or none, the cells beneath its arguments left as they were. [each command's handler;
/// StackPushEngineStructure 0x00A2D920]
#[test]
fn a_script_command_pops_its_arguments_and_pushes_its_return_alone() {
    let mut f = fixture();
    let (c, t, u, item, place, jump) = (f.c, f.t, NO_OBJECT, f.item, f.place.clone(), f.jump_place.clone());
    let w = &mut f.w;
    let wait = made(w, c, COMMAND_WAIT, &[F(2.0)]);
    let attack = made(w, c, COMMAND_ATTACK, &[O(t), I(5)]);
    let to = made(w, c, COMMAND_MOVE_TO_OBJECT, &[O(t), I(0), F(1.0), I(0), F(3.0)]);
    let array = Value::array(0x41, vec![place.clone()]);
    let s = |x: &str| Value::String(x.into());
    let below = [I(9), F(2.0)];
    // (case, the cells beneath, the command, its arguments (the first popped first), the count, what it pushed)
    let cases: Vec<(&str, Vec<Value>, u16, Vec<Value>, u8, Vec<Cell>)> = vec![
        (
            "GetCommandType pushes one int",
            below.to_vec(),
            GET_COMMAND_TYPE,
            vec![wait.clone()],
            1,
            vec![Cell::Is(I(WAIT))],
        ),
        (
            "GetCommandPriority pushes one int",
            below.to_vec(),
            GET_COMMAND_PRIORITY,
            vec![wait.clone()],
            1,
            vec![Cell::Is(I(0))],
        ),
        (
            "GetCommandInt pops the command then the index",
            below.to_vec(),
            GET_COMMAND_INT,
            vec![attack.clone(), I(2)],
            2,
            vec![Cell::Is(I(5))],
        ),
        (
            "GetCommandFloat pops the command then the index",
            below.to_vec(),
            GET_COMMAND_FLOAT,
            vec![to.clone(), I(1)],
            2,
            vec![Cell::Is(F(1.0))],
        ),
        (
            "GetCommandObject pops the command then the index",
            below.to_vec(),
            GET_COMMAND_OBJECT,
            vec![attack.clone(), I(0)],
            2,
            vec![Cell::Is(O(t))],
        ),
        (
            "SetCommandInt pushes nothing",
            below.to_vec(),
            SET_COMMAND_INT,
            vec![wait.clone(), I(1), I(0)],
            3,
            vec![],
        ),
        (
            "SetCommandInt at index -1 pushes nothing",
            below.to_vec(),
            SET_COMMAND_INT,
            vec![wait.clone(), I(1), I(-1)],
            3,
            vec![],
        ),
        (
            "SetCommandFloat pushes one command",
            below.to_vec(),
            SET_COMMAND_FLOAT,
            vec![to.clone(), F(5.0), I(0)],
            3,
            vec![Cell::Command],
        ),
        (
            "SetCommandObject pushes one command",
            below.to_vec(),
            SET_COMMAND_OBJECT,
            vec![attack.clone(), O(u), I(1)],
            3,
            vec![Cell::Command],
        ),
        (
            "GetCommandIsPlayerIssued pushes one int",
            below.to_vec(),
            GET_COMMAND_IS_PLAYER_ISSUED,
            vec![wait.clone()],
            1,
            vec![Cell::Is(I(0))],
        ),
        (
            "CommandWait",
            below.to_vec(),
            COMMAND_WAIT,
            vec![F(1.0)],
            1,
            vec![Cell::Command],
        ),
        (
            "CommandAttack",
            below.to_vec(),
            COMMAND_ATTACK,
            vec![O(t), I(2)],
            2,
            vec![Cell::Record(rec(ATTACK).ints(&[0, 0, 2]).objects(&[t]))],
        ),
        (
            "CommandTurn",
            below.to_vec(),
            COMMAND_TURN,
            vec![F(30.0)],
            1,
            vec![Cell::Command],
        ),
        (
            "CommandMoveToObject pops five",
            below.to_vec(),
            COMMAND_MOVE_TO_OBJECT,
            vec![O(c), I(1), F(1.0), I(0), F(3.0)],
            5,
            vec![Cell::Command],
        ),
        (
            "CommandMoveAwayFromObject pops three",
            below.to_vec(),
            COMMAND_MOVE_AWAY_FROM_OBJECT,
            vec![O(c), F(4.0), I(1)],
            3,
            vec![Cell::Command],
        ),
        (
            "CommandFly pops the location and the int",
            below.to_vec(),
            COMMAND_FLY,
            vec![place.clone(), I(1)],
            2,
            vec![Cell::Record(
                rec(FLY).fixed().flags_on(1, &[0]).vectors(&[PLACE, TOWARD]),
            )],
        ),
        (
            "CommandFly with one argument pops the location alone",
            vec![I(1)],
            COMMAND_FLY,
            vec![place.clone()],
            1,
            vec![Cell::Record(
                rec(FLY).fixed().flags_on(1, &[]).vectors(&[PLACE, TOWARD]),
            )],
        ),
        (
            "CommandUseObject",
            below.to_vec(),
            COMMAND_USE_OBJECT,
            vec![O(c), I(3)],
            2,
            vec![Cell::Command],
        ),
        (
            "CommandEquipItem pops the item, the slot, the set",
            below.to_vec(),
            COMMAND_EQUIP_ITEM,
            vec![O(item), I(1), I(0)],
            3,
            vec![Cell::Command],
        ),
        (
            "CommandUnequipItem pops the item alone",
            vec![I(2), I(5)],
            COMMAND_UNEQUIP_ITEM,
            vec![O(item)],
            1,
            vec![Cell::Record(rec(UNEQUIP_ITEM).objects(&[item]))],
        ),
        (
            "CommandSwitchWeaponSet pops one int",
            below.to_vec(),
            COMMAND_SWITCH_WEAPON_SET,
            vec![I(1)],
            1,
            vec![Cell::Command],
        ),
        (
            "CommandSheatheWeapons pops nothing",
            below.to_vec(),
            COMMAND_SHEATHE_WEAPONS,
            vec![],
            0,
            vec![Cell::Command],
        ),
        (
            "CommandUnsheatheWeapons pops nothing",
            below.to_vec(),
            COMMAND_UNSHEATHE_WEAPONS,
            vec![],
            0,
            vec![Cell::Command],
        ),
        (
            "CommandJumpToObject pops one object",
            below.to_vec(),
            COMMAND_JUMP_TO_OBJECT,
            vec![O(c)],
            1,
            vec![Cell::Command],
        ),
        (
            "CommandJumpToLocation pops one location",
            below.to_vec(),
            COMMAND_JUMP_TO_LOCATION,
            vec![jump],
            1,
            vec![Cell::Command],
        ),
        (
            "CommandMoveToLocation pops three",
            below.to_vec(),
            COMMAND_MOVE_TO_LOCATION,
            vec![place.clone(), I(1), I(0)],
            3,
            vec![Cell::Command],
        ),
        (
            "CommandMoveToMultiLocations pops four",
            below.to_vec(),
            COMMAND_MOVE_TO_MULTI_LOCATIONS,
            vec![array, I(1), I(0), I(0)],
            4,
            vec![Cell::Command],
        ),
        (
            "CommandUseAbility pops five",
            below.to_vec(),
            COMMAND_USE_ABILITY,
            use_ability_args(3, c, POINT, 0.5, "tag"),
            5,
            vec![Cell::Command],
        ),
        (
            "CommandStartConversation",
            below.to_vec(),
            COMMAND_START_CONVERSATION,
            vec![O(t), Value::Resource("d".into())],
            2,
            vec![Cell::Command],
        ),
        (
            "CommandDeathBlow with two arguments leaves the object beneath",
            vec![I(7), O(u)],
            COMMAND_DEATH_BLOW,
            vec![O(t), I(1)],
            2,
            vec![Cell::Record(rec(DEATHBLOW).fixed().ints(&[1]).objects(&[t]))],
        ),
        (
            "CommandDeathBlow's third argument is the target",
            vec![I(7)],
            COMMAND_DEATH_BLOW,
            vec![O(t), I(1), O(u)],
            3,
            vec![Cell::Record(rec(DEATHBLOW).fixed().ints(&[1]).objects(&[u]))],
        ),
        (
            "Vector pushes x, y and z as given, z on top",
            vec![I(9)],
            VECTOR,
            vec![F(1.5), F(-2.25), F(1e7)],
            3,
            vec![Cell::Is(F(1.5)), Cell::Is(F(-2.25)), Cell::Is(F(1e7))],
        ),
        (
            "GetLocalCommand pushes one command",
            below.to_vec(),
            GET_LOCAL_COMMAND,
            vec![O(c), s("x")],
            2,
            vec![Cell::Command],
        ),
        (
            "SetLocalCommand pushes nothing",
            vec![I(7)],
            SET_LOCAL_COMMAND,
            vec![O(c), s("CMD"), wait.clone()],
            3,
            vec![],
        ),
        (
            "GetCurrentScriptName pops nothing",
            vec![I(7)],
            GET_CURRENT_SCRIPT_NAME,
            vec![],
            0,
            vec![Cell::Is(s(SCRIPT))],
        ),
        (
            "GetCurrentScriptResource pops nothing",
            vec![I(7)],
            GET_CURRENT_SCRIPT_RESOURCE,
            vec![],
            0,
            vec![Cell::Is(Value::Resource(format!("{SCRIPT}.ncs").into()))],
        ),
    ];
    for (case, under, command, args, count, pushed) in cases {
        let (ran, stack) = run(w, c, &under, command, &args, count);
        assert!(ran, "{case}");
        assert_eq!(stack.len(), under.len() + pushed.len(), "{case}: {stack:?}");
        assert_eq!(stack[..under.len()], under[..], "{case}: the cells beneath");
        for (got, want) in stack[under.len()..].iter().zip(pushed) {
            match want {
                Cell::Is(v) => assert_eq!(got, &v, "{case}"),
                Cell::Command => assert!(
                    matches!(got, Value::Engine(Engine { kind: COMMAND, .. })),
                    "{case}: {got:?}"
                ),
                Cell::Record(r) => assert_eq!(record(got), r.0, "{case}"),
            }
        }
    }
}

/// If a script command's argument is missing or of another type, then the script command shall immediately fail the
/// script, which is left with nothing pushed. [the handlers' failed pops: -0x27F; RunLoadedScript 0x00A31DFA]
#[test]
fn a_script_command_with_a_wrong_or_missing_argument_fails_the_script() {
    let mut f = fixture();
    let (c, item, place) = (f.c, f.item, f.place.clone());
    let s = |x: &str| Value::String(x.into());
    // (case, the command, its cells (the first popped first), the count)
    let mut cases: Vec<(String, u16, Vec<Value>, u8)> = [
        ("an attack's target no object", COMMAND_ATTACK, vec![I(5), I(0)], 2),
        ("an attack's int no int", COMMAND_ATTACK, vec![O(c), F(1.0)], 2),
        ("a move away with nothing", COMMAND_MOVE_AWAY_FROM_OBJECT, vec![], 3),
        (
            "a move away without its float",
            COMMAND_MOVE_AWAY_FROM_OBJECT,
            vec![O(c)],
            3,
        ),
        (
            "a move away without its int",
            COMMAND_MOVE_AWAY_FROM_OBJECT,
            vec![O(c), F(4.0)],
            3,
        ),
        ("a flight without a location", COMMAND_FLY, vec![], 1),
        ("a flight of two without a location", COMMAND_FLY, vec![], 2),
        ("a flight of two without its int", COMMAND_FLY, vec![place.clone()], 2),
        ("a use with nothing", COMMAND_USE_OBJECT, vec![], 2),
        ("a use without its int", COMMAND_USE_OBJECT, vec![O(c)], 2),
        ("an equip without its item", COMMAND_EQUIP_ITEM, vec![], 3),
        (
            "an equip whose slot is no int",
            COMMAND_EQUIP_ITEM,
            vec![O(item), F(1.0), I(0)],
            3,
        ),
        (
            "an equip whose set is no int",
            COMMAND_EQUIP_ITEM,
            vec![O(item), I(1), F(0.0)],
            3,
        ),
        ("an equip without its set", COMMAND_EQUIP_ITEM, vec![O(item), I(1)], 3),
        (
            "EquipItem whose slot is no int",
            SCRIPT_EQUIP_ITEM,
            vec![O(c), O(item), F(1.0), I(0)],
            4,
        ),
        (
            "EquipItem whose set is no int",
            SCRIPT_EQUIP_ITEM,
            vec![O(c), O(item), I(1), F(0.0)],
            4,
        ),
        (
            "EquipItem without its set",
            SCRIPT_EQUIP_ITEM,
            vec![O(c), O(item), I(1)],
            4,
        ),
        ("an unequip without its item", COMMAND_UNEQUIP_ITEM, vec![], 1),
        (
            "an unequip whose item is no object",
            COMMAND_UNEQUIP_ITEM,
            vec![I(4)],
            1,
        ),
        ("a switch without its set", COMMAND_SWITCH_WEAPON_SET, vec![], 1),
        (
            "a switch whose set is no int",
            COMMAND_SWITCH_WEAPON_SET,
            vec![F(1.0)],
            1,
        ),
        ("a jump to no object", COMMAND_JUMP_TO_OBJECT, vec![], 1),
        ("a jump to an int", COMMAND_JUMP_TO_OBJECT, vec![I(1)], 1),
        ("Vector's x no float", VECTOR, vec![I(7), F(2.0), F(3.0)], 3),
        ("Vector's y no float", VECTOR, vec![F(1.0), I(7), F(3.0)], 3),
        ("Vector's z no float", VECTOR, vec![F(1.0), F(2.0), I(7)], 3),
        ("Vector short of z", VECTOR, vec![F(1.0), F(2.0)], 3),
        (
            "IsCommandPlayerIssued of a location",
            GET_COMMAND_IS_PLAYER_ISSUED,
            vec![place.clone()],
            1,
        ),
        (
            "IsCommandPlayerIssued of an int",
            GET_COMMAND_IS_PLAYER_ISSUED,
            vec![I(1)],
            1,
        ),
        (
            "IsCommandPlayerIssued of an object",
            GET_COMMAND_IS_PLAYER_ISSUED,
            vec![O(c)],
            1,
        ),
        (
            "IsCommandPlayerIssued of nothing",
            GET_COMMAND_IS_PLAYER_ISSUED,
            vec![],
            1,
        ),
        (
            "GetLocalCommand of a string first",
            GET_LOCAL_COMMAND,
            vec![s("x"), O(c)],
            2,
        ),
        (
            "GetLocalCommand whose name is an int",
            GET_LOCAL_COMMAND,
            vec![O(c), I(1)],
            2,
        ),
        (
            "GetLocalCommand whose name is a resource",
            GET_LOCAL_COMMAND,
            vec![O(c), Value::Resource("x".into())],
            2,
        ),
        ("GetLocalCommand of nothing", GET_LOCAL_COMMAND, vec![], 2),
    ]
    .into_iter()
    .map(|(case, command, cells, count)| (case.to_owned(), command, cells, count))
    .collect();
    let good = use_ability_args(3, c, POINT, 0.5, "tag");
    for wrong in 0..good.len() {
        let mut cells = good.clone();
        cells[wrong] = match cells[wrong] {
            Value::Object(_) | Value::Float(_) | Value::String(_) => I(1),
            _ => F(1.0),
        };
        cases.push((
            format!("a use of an ability whose argument {wrong} is of another type"),
            COMMAND_USE_ABILITY,
            cells,
            5,
        ));
        cases.push((
            format!("a use of an ability short after {wrong} cells"),
            COMMAND_USE_ABILITY,
            good[..wrong].to_vec(),
            5,
        ));
    }
    for (case, command, cells, count) in cases {
        let (ran, stack) = run(&mut f.w, c, &[], command, &cells, count);
        assert!(!ran, "{case}");
        assert!(stack.is_empty(), "{case}: nothing pushed: {stack:?}");
    }
    assert!(f.w.holdings(c).unwrap().equipped.is_empty(), "nothing equipped");
}

/// Script data whose locals are declared first, as the shipped game's are not: each set writes a declared name only.
struct Declared;

impl crate::world::game::Data for Declared {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn locals_declared_first(&self) -> bool {
        true
    }
}

/// SetLocalCommand(object, name, command), run as `caller` with `data`.
fn set_local(
    w: &mut World,
    caller: u32,
    object: u32,
    name: &str,
    v: &Value,
    data: Option<&dyn crate::world::game::Data>,
) {
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = data;
    let args = [O(object), Value::String(name.into()), v.clone()];
    let (ran, stack) = run_with(&mut f, caller, &[], SET_LOCAL_COMMAND, &args, 3);
    assert!(ran && stack.is_empty(), "{stack:?}");
}

/// GetLocalCommand(object, name) run as `caller`: the command pushed.
fn get_local(w: &mut World, caller: u32, object: u32, name: &str) -> Value {
    made(w, caller, GET_LOCAL_COMMAND, &[O(object), Value::String(name.into())])
}

/// The record a save writes of `object`'s local command `name`, if it has one.
fn local_record(w: &World, object: u32, name: &str) -> Option<SavedCommand> {
    w.script_state(object)?
        .locals
        .commands
        .get(name)
        .map(CommandData::to_saved)
}

/// When a script sets a local command on a creature, an area or the module, GetLocalCommand of that name shall
/// immediately answer a copy of the last command set, with its number and player's word. [SETLOCALCOMMAND 0x0066E3F0:
/// the tables at 0x0066E4F4, 0x0066E4C9, 0x0066E4DA; ForScript_SetLocalCommand 0x00704020; GETLOCALCOMMAND 0x00657500;
/// ForScript_GetLocalCommand 0x00703170; Command_copy 0x00741F30]
#[test]
fn a_local_command_set_is_read_back_as_the_last_set() {
    let mut f = fixture();
    let c = f.c;
    let area = f.w.place(c).unwrap().area;
    let module = f.w.module();
    for (case, object) in [("a creature", c), ("an area", area), ("the module", module)] {
        let first = made(&mut f.w, c, COMMAND_WAIT, &[F(1.0)]);
        let second = made(&mut f.w, c, COMMAND_WAIT, &[F(4.0)]);
        set_local(&mut f.w, c, object, "CMD", &first, None);
        let got = get_local(&mut f.w, c, object, "CMD");
        assert_eq!(record(&got), record(&first), "{case}");
        assert_eq!(held(&got).id, held(&first).id, "{case}: its number");
        set_local(&mut f.w, c, object, "CMD", &second, None);
        let got = get_local(&mut f.w, c, object, "CMD");
        assert_eq!(record(&got), rec(WAIT).ints(&[4000]).0, "{case}: the last set");
    }
    // A command the player ordered keeps its word through the local (a load's stored command).
    let order = made(&mut f.w, c, COMMAND_WAIT, &[F(1.0)]);
    let mut stored = held(&order);
    stored.player_issued = true;
    let id = stored.id;
    f.w.script_state_mut(c)
        .unwrap()
        .locals
        .commands
        .insert("ORDER".into(), stored);
    let got = get_local(&mut f.w, c, c, "ORDER");
    assert_eq!(held(&got).id, id);
    assert_eq!(answer(&mut f.w, c, GET_COMMAND_IS_PLAYER_ISSUED, &[got]), I(1));
}

/// When a script changes a command after setting it as a local, or changes the copy GetLocalCommand gave, the local
/// command shall never change. [SETLOCALCOMMAND 0x0066E3F0 and GETLOCALCOMMAND 0x00657500: each a copy, Command_copy
/// 0x00741F30, CopyFrom 0x00741FC0; StackPushEngineStructure 0x00A2D920]
#[test]
fn a_local_command_is_a_copy_both_ways() {
    let mut f = fixture();
    let (c, t) = (f.c, f.t);
    let v = made(&mut f.w, c, COMMAND_MOVE_TO_OBJECT, &[O(t), I(0), F(1.0), I(0), F(3.0)]);
    set_local(&mut f.w, c, c, "CMD", &v, None);
    let stored = local_record(&f.w, c, "CMD");
    made(&mut f.w, c, SET_COMMAND_FLOAT, &[v, F(9.0), I(0)]);
    assert_eq!(local_record(&f.w, c, "CMD"), stored, "the script's command changed");
    let got = get_local(&mut f.w, c, c, "CMD");
    let changed = made(&mut f.w, c, SET_COMMAND_FLOAT, &[got.clone(), F(9.0), I(0)]);
    assert_eq!(answer(&mut f.w, c, GET_COMMAND_FLOAT, &[changed, I(0)]), F(9.0));
    assert_eq!(local_record(&f.w, c, "CMD"), stored, "the copy changed");
    let again = get_local(&mut f.w, c, c, "CMD");
    assert_eq!(answer(&mut f.w, c, GET_COMMAND_FLOAT, &[again, I(0)]), F(3.0));
}

/// If the object is the party, a map or no object, or its name holds no command, then GetLocalCommand shall
/// immediately answer the null command, type 0. [GETLOCALCOMMAND 0x00657500: the cast at 0x006575E1, the null command
/// at 0x00657626; FindVariable type 9 at 0x00703196]
#[test]
fn get_local_command_answers_the_null_command_where_none_is_found() {
    let mut f = fixture();
    let c = f.c;
    let area = f.w.place(c).unwrap().area;
    let module = f.w.module();
    let map = f.w.add(ObjectType::Map, "map", "map", area, Vec3::ZERO);
    let party = f.w.party();
    let wait = made(&mut f.w, c, COMMAND_WAIT, &[F(1.0)]);
    let stored = held(&wait);
    for o in [map, party, c, area] {
        if let Some(o) = f.w.script_state_mut(o) {
            o.locals.commands.insert("next".into(), stored.clone());
        }
    }
    let locals = &mut f.w.script_state_mut(c).unwrap().locals;
    locals.ints.insert("x".into(), 3);
    locals.floats.insert("x".into(), 2.0);
    locals.strings.insert("x".into(), "s".into());
    locals.objects.insert("x".into(), c);
    // (case, the object, the name)
    let cases = [
        ("a name never set", c, "never"),
        ("a name of other locals alone", c, "x"),
        ("an id of no object", NO_OBJECT, "next"),
        ("OBJECT_INVALID", OBJECT_INVALID, "next"),
        ("a map", map, "next"),
        ("the party", party, "next"),
        ("the module, whose table is not the area's", module, "next"),
    ];
    for (case, o, name) in cases {
        let v = get_local(&mut f.w, c, o, name);
        assert_eq!(answer(&mut f.w, c, GET_COMMAND_TYPE, &[v]), I(0), "{case}");
    }
}

/// If the object is the party or no object, then SetLocalCommand shall immediately keep nothing.
/// [SETLOCALCOMMAND 0x0066E3F0: `JZ` at 0x0066E4E9 for no CCObject, `JZ` at 0x0066E4B7 for an id not found]
#[test]
fn set_local_command_keeps_nothing_on_the_party_or_no_object() {
    let mut f = fixture();
    let c = f.c;
    let party = f.w.party();
    let wait = made(&mut f.w, c, COMMAND_WAIT, &[F(1.0)]);
    f.w.script_state_mut(party)
        .unwrap()
        .locals
        .commands
        .insert("CMD".into(), CommandData::default());
    set_local(&mut f.w, c, party, "CMD", &wait, Some(&Declared));
    set_local(&mut f.w, c, party, "OTHER", &wait, None);
    assert_eq!(
        local_record(&f.w, party, "CMD"),
        Some(rec(0).0),
        "the party's declared name"
    );
    assert_eq!(local_record(&f.w, party, "OTHER"), None, "the party's new name");
    set_local(&mut f.w, c, NO_OBJECT, "CMD", &wait, None);
    assert!(f.w.get(NO_OBJECT).is_none());
    assert!(
        f.w.script_state(c).unwrap().locals.commands.is_empty(),
        "nothing set elsewhere"
    );
}

/// If the locals are declared first, then SetLocalCommand shall immediately write a declared name only, an undeclared
/// one left unset; otherwise it shall make the name. [SETLOCALCOMMAND 0x0066E3F0: create 0 at 0x0066E520;
/// FindOrCreateVariable 0x00703BF0; ForScript_SetLocalCommand 0x00704020 at 0x00704080, 0x00704096]
#[test]
fn set_local_command_writes_only_a_declared_name_when_locals_are_declared_first() {
    // (case, declared first, the name, whether the name holds the wait after)
    let cases = [
        ("a declared name is written", true, "KNOWN", true),
        ("an undeclared name is left unset", true, "NEW", false),
        (
            "a name is made when the locals are not declared first",
            false,
            "NEW",
            true,
        ),
        ("a declared name is written over", false, "KNOWN", true),
    ];
    for (case, declared, name, kept) in cases {
        let mut f = fixture();
        let c = f.c;
        f.w.script_state_mut(c)
            .unwrap()
            .locals
            .commands
            .insert("KNOWN".into(), CommandData::default());
        let wait = made(&mut f.w, c, COMMAND_WAIT, &[F(1.0)]);
        let data: Option<&dyn crate::world::game::Data> = if declared { Some(&Declared) } else { None };
        set_local(&mut f.w, c, c, name, &wait, data);
        let want = kept.then(|| rec(WAIT).ints(&[1000]).0);
        assert_eq!(local_record(&f.w, c, name), want, "{case}");
    }
}

/// A host whose command [`NEST`] runs `inner` inside the script calling it, keeping what the inner run left; every
/// other command is the script functions'.
struct Nesting<'a> {
    functions: Functions<'a>,
    inner: Arc<Script>,
    inner_stack: Vec<Value>,
}

/// A command number no script function has, for [`Nesting`]'s nested run.
const NEST: u16 = u16::MAX;

impl Host for Nesting<'_> {
    fn call(&mut self, m: &mut Machine, command: u16, args: u8) -> Result<(), String> {
        if command != NEST {
            return Host::call(&mut self.functions, m, command, args);
        }
        let inner = self.inner.clone();
        let mut machine = Machine::default();
        machine.run(&inner, self).map_err(|e| e.to_string())?;
        self.inner_stack = machine.stack().to_vec();
        Ok(())
    }
}

/// When a script asks its own name, GetCurrentScriptName and GetCurrentScriptResource shall immediately answer the
/// running script's name, a nested script its own, the resource with ".ncs". [GETCURRENTSCRIPTNAME
/// 0x00654D40: VM +0x64 at 0x00654D46; GETCURRENTSCRIPTRESOURCE 0x00654D70: 0x00654DA4, ".ncs" at 0x00654DBE]
#[test]
fn a_script_reads_its_own_name_and_resource_nested_or_not() {
    let names = |n: &str| (Value::String(n.into()), Value::Resource(format!("{n}.ncs").into()));
    // (case, the command, the answer of a name)
    let cases: [(&str, u16, fn(Value, Value) -> Value); 2] = [
        ("GetCurrentScriptName", GET_CURRENT_SCRIPT_NAME, |name, _| name),
        (
            "GetCurrentScriptResource",
            GET_CURRENT_SCRIPT_RESOURCE,
            |_, resource| resource,
        ),
    ];
    for (case, command, pick) in cases {
        let ask = || Op::Action { command, args: 0 };
        let inner = Arc::new(Script::assemble("inner", vec![ask(), Op::Retn]));
        let outer = Arc::new(Script::assemble(
            "outer",
            vec![
                ask(),
                Op::Action { command: NEST, args: 0 },
                ask(),
                Op::Const(I(1)),
                Op::Retn,
            ],
        ));
        let mut w = World::default();
        let mut host = Nesting {
            functions: crate::scripting::delivery::functions(&mut w),
            inner,
            inner_stack: Vec::new(),
        };
        let mut machine = Machine::default();
        machine.run(&outer, &mut host).unwrap();
        let (inner_name, inner_resource) = names("inner");
        let (outer_name, outer_resource) = names("outer");
        assert_eq!(
            host.inner_stack,
            [pick(inner_name, inner_resource)],
            "{case}: the nested script"
        );
        let outer = pick(outer_name, outer_resource);
        assert_eq!(
            machine.stack(),
            [outer.clone(), outer, I(1)],
            "{case}: the caller, before and after, and on"
        );
    }
}
