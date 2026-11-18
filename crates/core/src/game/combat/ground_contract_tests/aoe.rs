//! The ground's requirements: the area-of-effect object (`CCAreaOfEffectObject`, the ground page's properties 6 to 10),
//! a file a mechanism: its making and placing by the effect's apply (`placement`), its scan and its shapes (`scan`), a
//! creature's regions and the area effects it carries (`regions`), its update and its end (`end`), and a load
//! (`load`). A test applies the effect as the effects manager does, moves creatures as the position slot does, runs the
//! object's update and its destroy event, and reads what a script is given: the lists IsInAOE and GetCreaturesInAOE
//! answer, and the ENTER, EXIT and HEARTBEAT events, queued or run at once on the object's own script.

use crate::game::combat::aoe::{AoeData, AreaOfEffectApplied, ENTER, EXIT, HEARTBEAT, listed};
use crate::game::combat::tests::call;
use crate::game::effects::EffectData;
use crate::game::effects::life::Notify;
use crate::gui::GameMode;
use crate::math::{Vec2, Vec3};
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    EFFECT_AREA_OF_EFFECT, ENGINE_APPLY_EFFECT_ON_OBJECT, GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_INTEGER,
    GET_EVENT_OBJECT, GET_EVENT_TARGET, GET_EVENT_TYPE, IS_IN_AOE, PRINT_INTEGER, PRINT_OBJECT,
};
use crate::scripting::events::{EventData, Scripts};
use crate::scripting::machine::{Machine, Op, Script};
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value;
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::test_support::Tables;
use crate::world::World;
use crate::world::state::object::ObjectType;
use std::sync::Arc;

mod end;
mod load;
mod placement;
mod regions;
mod scan;

/// m2da_base's `VFX PERSISTENT`, `persistent.gda`: an area effect's row of shape and sizes.
const TABLE_PERSISTENT: i32 = 96;

/// persistent.gda's rows the requirements use: 10 the dwarven pressure plate (a 1.5 by 1.5 rectangle), 1 a sphere of 3.
const PERSISTENT: Tables = Tables {
    floats: &[
        (TABLE_PERSISTENT, "Width", 10, 1.5),
        (TABLE_PERSISTENT, "Length", 10, 1.5),
        (TABLE_PERSISTENT, "Radius", 1, 3.0),
    ],
    strings: &[
        (TABLE_PERSISTENT, "Shape", 10, "R"),
        (TABLE_PERSISTENT, "Shape", 1, "C"),
        (TABLE_PERSISTENT, "Label", 10, "AOE_PRESSURE_PLATE_SQR_DWF"),
    ],
    ..Tables::NONE
};

/// The row of [`PERSISTENT`] that is a sphere of radius 3.
const SPHERE_ROW: i32 = 1;
/// The row of [`PERSISTENT`] that is the dwarven pressure plate.
const PLATE_ROW: i32 = 10;
/// The effect's ability in [`aoe_effect`].
const ABILITY: i32 = 7;
/// The effect's id in [`aoe_effect`].
const EFFECT_ID: i32 = 41;
/// The visual row the effect's engine int 2 names in [`aoe_effect`].
const VISUAL_ROW: i32 = 5;
/// objects.rs's array of objects (`object[]`), the type GetCreaturesInAOE answers.
const OBJECTS: u8 = 0x43;

/// The area effect's script, "plate": prints its event's type, creator, target, int 0 and object 0, and whether the
/// target is listed in OBJECT_SELF (IsInAOE).
fn plate_script() -> Arc<Script> {
    let int = |i| Op::Const(Value::Int(i));
    let ev = || Op::Action {
        command: GET_CURRENT_EVENT,
        args: 0,
    };
    let action = |command, args| Op::Action { command, args };
    let print = |command: u16, mut get: Vec<Op>| {
        let mut ops = vec![int(0)];
        ops.append(&mut get);
        ops.push(Op::Action { command, args: 2 });
        ops
    };
    let mut ops = Vec::new();
    ops.extend(print(PRINT_INTEGER, vec![ev(), action(GET_EVENT_TYPE, 1)]));
    ops.extend(print(PRINT_OBJECT, vec![ev(), action(GET_EVENT_CREATOR, 1)]));
    ops.extend(print(PRINT_OBJECT, vec![ev(), action(GET_EVENT_TARGET, 1)]));
    ops.extend(print(PRINT_INTEGER, vec![int(0), ev(), action(GET_EVENT_INTEGER, 2)]));
    ops.extend(print(PRINT_OBJECT, vec![int(0), ev(), action(GET_EVENT_OBJECT, 2)]));
    ops.extend(print(
        PRINT_INTEGER,
        vec![Op::SelfObject, ev(), action(GET_EVENT_TARGET, 1), action(IS_IN_AOE, 2)],
    ));
    ops.push(Op::Retn);
    Arc::new(Script::assemble("plate", ops))
}

struct Table;

impl Scripts for Table {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        (name == "plate").then(plate_script)
    }
}

/// What one event printed on the plate's script: type, creator, target, int 0, object 0, IsInAOE(target, self).
fn printed(kind: i32, creator: u32, target: u32, ability: i32, aoe: u32, listed: bool) -> Vec<String> {
    vec![
        kind.to_string(),
        format!("{creator:x}"),
        format!("{target:x}"),
        ability.to_string(),
        format!("{aoe:x}"),
        i32::from(listed).to_string(),
    ]
}

/// A script of `ops` run by `caller`: what the scripts printed.
fn run(world: &mut World, caller: u32, ops: Vec<Op>) -> Vec<String> {
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    let mut scripts = Table;
    let mut functions = Functions::new(world);
    functions.scripts = Some(&mut scripts);
    functions.data = Some(&PERSISTENT);
    machine.run(&script, &mut functions).unwrap();
    functions.log
}

/// A [`Functions`] over `world` with the plate's script and [`PERSISTENT`], given to `body`: what the scripts printed.
fn with_scripts(world: &mut World, body: impl FnOnce(&mut Functions<'_>)) -> Vec<String> {
    let mut scripts = Table;
    let mut f = Functions::new(world);
    f.scripts = Some(&mut scripts);
    f.data = Some(&PERSISTENT);
    body(&mut f);
    std::mem::take(&mut f.log)
}

/// One update of the world: the area effects' updates, the creatures' crossings, then the events due: what ran.
fn frame(world: &mut World, ms: u32) -> Vec<String> {
    let mut log = with_scripts(world, |f| crate::game::combat::aoe::update_areas_of_effect(f, ms));
    crate::game::combat::aoe::creatures_moved(world);
    log.extend(crate::scripting::events::dispatch(world, &mut Table, Some(&PERSISTENT)).log);
    log
}

/// The events queued so far, run on their scripts: what they printed.
fn drain(world: &mut World) -> Vec<String> {
    crate::scripting::events::dispatch(world, &mut Table, Some(&PERSISTENT)).log
}

/// `ApplyEffectOnObject(duration_type, EffectAreaOfEffect(row, "plate.ncs"), target, duration)` run by `caller`.
fn apply_on(world: &mut World, caller: u32, target: u32, row: i32, duration_type: i32, duration: f32) -> Vec<String> {
    run(
        world,
        caller,
        vec![
            Op::Const(I(0)),
            Op::SelfObject,
            Op::Const(Value::Float(duration)),
            Op::Const(O(target)),
            Op::Const(I(0)),
            Op::Const(Value::Resource(Arc::from("plate.ncs"))),
            Op::Const(I(row)),
            Op::Action {
                command: EFFECT_AREA_OF_EFFECT,
                args: 3,
            },
            Op::Const(I(duration_type)),
            Op::Action {
                command: ENGINE_APPLY_EFFECT_ON_OBJECT,
                args: 6,
            },
            Op::Retn,
        ],
    )
}

/// The first area of effect of the world.
fn the_aoe(world: &World) -> Option<u32> {
    world
        .ids()
        .into_iter()
        .find(|&id| world.get(id).is_some_and(|o| o.kind == ObjectType::AreaOfEffect))
}

/// How many areas of effect the world holds.
fn areas_of_effect(w: &World) -> usize {
    w.ids()
        .into_iter()
        .filter(|&id| w.get(id).is_some_and(|o| o.kind == ObjectType::AreaOfEffect))
        .count()
}

/// An EFFECT_TYPE_AOE effect of persistent.gda row `row`, ability [`ABILITY`], no creator, its script "plate", its
/// visual marked stopped so a run of `StartEffectVisual` (0x0079FC10, which starts it) shows.
fn aoe_effect(row: i32) -> EffectData {
    EffectData {
        id: EFFECT_ID,
        kind: crate::game::effects::TYPE_AOE,
        duration_type: crate::game::effects::DURATION_TEMPORARY,
        creator: OBJECT_INVALID,
        ability: ABILITY,
        engine: crate::game::effects::Arguments {
            ints: vec![0, 0, VISUAL_ROW],
            ..Default::default()
        },
        visual: crate::game::effects::Visual::None,
        script: crate::game::effects::Arguments {
            ints: vec![row],
            strings: vec!["plate".into()],
            ..crate::game::effects::Arguments::default()
        },
        ..Default::default()
    }
}

/// The type-5 apply handler (`ApplyAreaOfEffect` 0x007A0230) on `holder` over `tables`, its scripts told or not.
fn apply_with(w: &mut World, tables: &Tables, holder: u32, e: &mut EffectData, notify: Notify) -> AreaOfEffectApplied {
    let mut f = Functions::new(w);
    f.data = Some(tables);
    f.apply_area_of_effect(holder, e, notify)
}

/// [`apply_with`] over [`PERSISTENT`], the holder's scripts told.
fn apply(w: &mut World, holder: u32, e: &mut EffectData) -> AreaOfEffectApplied {
    apply_with(w, &PERSISTENT, holder, e, Notify::Told)
}

/// A world with one area of its own: (world, area).
fn scan_world() -> (World, u32) {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    (w, area)
}

/// An object of `kind` put in `area` at `at` (joining its lists now, `AddToObjectLists` 0x00682450), alive.
fn joined_at(w: &mut World, kind: ObjectType, area: u32, at: Vec3) -> u32 {
    let id = w.add(kind, "o", "o", OBJECT_INVALID, at);
    w.put_in_area(id, area);
    w.set_dead_for_test(id, false);
    id
}

/// A living creature in `area` at (`x`, 0, 0).
fn creature_at(w: &mut World, area: u32, x: f32) -> u32 {
    joined_at(w, ObjectType::Creature, area, Vec3::new(x, 0.0, 0.0))
}

/// A sphere area of effect of `radius` at (`x`, 0, 0) in `area`, its script "plate".
fn sphere_at(w: &mut World, area: u32, x: f32, radius: f32) -> u32 {
    let aoe = w.add(ObjectType::AreaOfEffect, "e", "e", area, Vec3::new(x, 0.0, 0.0));
    w.get_mut(aoe).unwrap().script = "plate".into();
    w.get_mut(aoe).unwrap().aoe = Some(AoeData {
        shape: b'S',
        radius,
        ..AoeData::default()
    });
    aoe
}

/// A rectangle 2 by 2 of radius 5 at (`x`, 0, 0) in `area`, facing 0, its corners laid.
fn rectangle_at(w: &mut World, area: u32, x: f32) -> u32 {
    let at = Vec3::new(x, 0.0, 0.0);
    let aoe = w.add(ObjectType::AreaOfEffect, "e", "e", area, at);
    let mut a = AoeData {
        shape: b'R',
        radius: 5.0,
        width: 2.0,
        length: 2.0,
        ..AoeData::default()
    };
    a.place_corners(at, 0.0);
    w.get_mut(aoe).unwrap().aoe = Some(a);
    aoe
}

/// `c` listed in `aoe` with no event, as a scan left it.
fn list_on(w: &mut World, c: u32, aoe: u32) {
    w.get_mut(c).unwrap().creature.regions.push(aoe);
}

/// `c`'s regions (+0xBA8), in their order.
fn regions(w: &World, c: u32) -> Vec<u32> {
    w.get(c).unwrap().creature.regions.clone()
}

/// The area effect's own record.
fn record(w: &World, aoe: u32) -> &AoeData {
    w.get(aoe).unwrap().aoe.as_ref().unwrap()
}

/// Every event queued, taken in order: (to whom, the event).
fn queued(w: &mut World) -> Vec<(u32, EventData)> {
    std::iter::from_fn(|| w.next_due_to())
        .map(|(to, q)| (to, q.event))
        .collect()
}

/// The ENTER and EXIT events queued, taken in order: (the object told, kind, the creature it is about).
fn crossings(w: &mut World) -> Vec<(u32, i32, u32)> {
    queued(w)
        .into_iter()
        .filter(|(_, e)| e.kind == ENTER || e.kind == EXIT)
        .map(|(to, e)| (to, e.kind, e.target))
        .collect()
}

/// IsInAOE(`c`, `aoe`) as a script asks it.
fn is_in_aoe(w: &mut World, c: u32, aoe: u32) -> bool {
    call(w, c, IS_IN_AOE, &[O(c), O(aoe)]) == [I(1)]
}

/// A trigger in `area` the host walks, its outline the square (-1..1, -1..1), its script "plate".
fn square_trigger(w: &mut World, area: u32) -> u32 {
    let trigger = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
    w.get_mut(trigger).unwrap().script = "plate".into();
    let square = vec![
        Vec2::new(-1.0, -1.0),
        Vec2::new(1.0, -1.0),
        Vec2::new(1.0, 1.0),
        Vec2::new(-1.0, 1.0),
    ];
    w.triggers.push((trigger, square));
    trigger
}

/// `world`'s game mode the running conversation's, with `creatures` its participants.
fn in_conversation(world: &mut World, creatures: &[u32]) {
    world.game_mode_controller.set_mode_for_test(GameMode::Dialog);
    world.frozen.extend(creatures.iter().copied());
}
