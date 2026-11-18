//! The effects requirements' shared fixtures: worlds, holders, scripts that print their events, and the tables they read.

use crate::game::effects::life::Notify;
use crate::math::Vec3;
use crate::scripting::commands::names::{
    EFFECT as EFFECT_COMMAND, EFFECT_AREA_OF_EFFECT, ENGINE_APPLY_EFFECT_ON_OBJECT, FIRE_HOMING_PROJECTILE,
    FIRE_PROJECTILE, GET_CURRENT_EFFECT, GET_CURRENT_EVENT, GET_EFFECT_ID, GET_EFFECT_INTEGER, GET_EFFECT_TYPE,
    GET_EFFECTS, GET_EVENT_TYPE, GET_HAS_EFFECTS, PRINT_INTEGER, SET_EFFECT_INTEGER, SET_EFFECT_OBJECT,
    SET_IS_CURRENT_EFFECT_VALID,
};
use std::sync::Arc;

use super::*;
use crate::game::commands::EXECUTE_EFFECT;
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::machine::{Op, Script};
use crate::scripting::value::{Engine, OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::state::engine_structures::EngineData;
use crate::world::state::object::ObjectType;

/// Runs a script for a caller and returns what it left on the stack.
pub(crate) fn run(world: &mut World, caller: u32, ops: Vec<Op>) -> Vec<Value> {
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    machine.run(&script, &mut Functions::new(world)).unwrap();
    machine.stack().to_vec()
}

pub(crate) fn effect(world: &World, v: &Value) -> EffectData {
    match v {
        Value::Engine(Engine { kind: EFFECT, id }) => match world.engine(*id) {
            Some(EngineData::Effect(e)) => e.clone(),
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

/// EffectAreaOfEffect(1, script, 0) on a creature and the script name its effect keeps in string 0: the name lower-cased,
/// then ECString::ReplaceFirst (0x004C2FC0, called at 0x00662765 with ".ncs", "" and start 0) on it.
pub(crate) fn aoe_script_kept(script: &str) -> String {
    let mut world = World::default();
    let c = world.add(ObjectType::Creature, "c", "c", world.module(), Vec3::ZERO);
    let stack = run(
        &mut world,
        c,
        vec![
            Op::Const(Value::Int(0)),
            Op::Const(Value::Resource(Arc::from(script))),
            Op::Const(Value::Int(1)),
            Op::Action {
                command: EFFECT_AREA_OF_EFFECT,
                args: 3,
            },
            Op::Retn,
        ],
    );
    let e = effect(&world, &stack[0]);
    assert_eq!(e.script.strings.len(), 1);
    e.script.strings[0].clone()
}

use crate::game::combat::tests::call;
use Value::{Int as I, Object as O};

/// The effects a script sees on an object: those not invalid (`CollectMatchingEffects` 0x00A64950, includeInvalid 0). An
/// ended one stays listed, invalid, until its holder's next update (`EndEffect` 0x007A0A90 answers 3).
pub(crate) fn effect_on(world: &World, o: u32) -> Vec<EffectData> {
    let listed = &world.get(o).unwrap().effects;
    listed.iter().filter(|e| !e.invalid).cloned().collect()
}

pub(crate) fn held(kind: i32, duration_type: i32, ability: i32, creator: u32, id: i32) -> EffectData {
    EffectData {
        id,
        kind,
        duration_type,
        ability,
        creator,
        ..EffectData::default()
    }
}

/// The ids `GetEffects` gives back for one holder, its filters in the order the script command pops them: type, ability,
/// creator, duration type, id (`EffectsHolder::CollectMatchingEffects` 0x00A64D10 into `EffectList::CollectMatchingEffects`
/// 0x00A64950, includeInvalid 0).
pub(crate) fn collected(
    w: &mut World,
    o: u32,
    kind: i32,
    ability: i32,
    creator: u32,
    duration_type: i32,
    id: i32,
) -> Vec<i32> {
    let v = call(
        w,
        o,
        GET_EFFECTS,
        &[O(o), I(kind), I(ability), O(creator), I(duration_type), I(id)],
    );
    let [Value::Array(_, handles)] = &v[..] else {
        panic!("{v:?}")
    };
    handles.to_vec().iter().map(|h| effect(w, h).id).collect()
}

/// A creature in its own area holding the given effects.
pub(crate) fn holding(effects: Vec<EffectData>) -> (World, u32) {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
    w.get_mut(c).unwrap().effects = effects.into();
    (w, c)
}

/// A visual effect of the ability whose engine int 2 and script int 0 are the given rows.
pub(crate) fn visual(id: i32, ability: i32, engine_row: i32, script_row: i32) -> EffectData {
    let mut e = held(TYPE_VISUAL_EFFECT, DURATION_PERMANENT, ability, OBJECT_INVALID, id);
    e.engine.ints = vec![0, 0, engine_row];
    e.script.ints = vec![script_row];
    e
}

/// The ids a holder lists.
pub(crate) fn listed_ids(w: &World, o: u32) -> Vec<i32> {
    w.get(o).unwrap().effects.iter().map(|e| e.id).collect()
}

/// An effects table answering `IgnoreDeath` 1 for type 1014 alone, and other cells elsewhere that must not be read for it.
pub(crate) struct IgnoreDeathRows;
impl crate::world::game::Data for IgnoreDeathRows {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column, row) {
            (TABLE_EFFECTS, "IgnoreDeath", 1014) => Some(1),
            (TABLE_EFFECTS, "BConsiderHostile", 1013) => Some(1),
            (_, "IgnoreDeath", 1013) if table != TABLE_EFFECTS => Some(1),
            _ => None,
        }
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// `RemoveAllEffects` (594) with bDeath 1 on `c`, the effects table read through `GetIgnoreDeath` (0x00A653A0 into
/// `CGameEffect::GetEffectsTableInt` 0x00A65260); the ids left on `c`.
pub(crate) fn left_after_death_removal(w: &mut World, c: u32, data: Option<&dyn crate::world::game::Data>) -> Vec<i32> {
    let ops = vec![
        Op::Const(Value::Int(1)),
        Op::Const(Value::Int(0)),
        Op::Const(Value::Object(c)),
        Op::Action {
            command: crate::scripting::commands::names::REMOVE_ALL_EFFECTS,
            args: 3,
        },
        Op::Retn,
    ];
    run_with_data(w, c, ops, data);
    effect_on(w, c).iter().map(|e| e.id).collect()
}

pub(super) struct Table(std::collections::HashMap<String, Arc<Script>>);

impl crate::scripting::events::Scripts for Table {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        self.0.get(name).cloned()
    }
}

/// An object's event script: prints its event's type, the current effect's type, integer 0
/// and id, and whether OBJECT_SELF has any effect (`GetHasEffects`); with `reject`, it then
/// marks the effect invalid (`SetIsCurrentEffectValid(FALSE)`).
pub(crate) fn handler(reject: bool) -> Arc<Script> {
    let int = |i| Op::Const(Value::Int(i));
    let print = |mut get: Vec<Op>| {
        let mut ops = vec![int(0)];
        ops.append(&mut get);
        ops.push(Op::Action {
            command: PRINT_INTEGER,
            args: 2,
        });
        ops
    };
    let current = Op::Action {
        command: GET_CURRENT_EFFECT,
        args: 0,
    };
    let mut ops = Vec::new();
    ops.extend(print(vec![
        Op::Action {
            command: GET_CURRENT_EVENT,
            args: 0,
        },
        Op::Action {
            command: GET_EVENT_TYPE,
            args: 1,
        },
    ]));
    ops.extend(print(vec![
        current.clone(),
        Op::Action {
            command: GET_EFFECT_TYPE,
            args: 1,
        },
    ]));
    ops.extend(print(vec![
        int(0),
        current.clone(),
        Op::Action {
            command: GET_EFFECT_INTEGER,
            args: 2,
        },
    ]));
    ops.extend(print(vec![
        current,
        Op::Action {
            command: GET_EFFECT_ID,
            args: 1,
        },
    ]));
    ops.extend(print(vec![
        int(0),
        int(0),
        Op::SelfObject,
        Op::Action {
            command: GET_HAS_EFFECTS,
            args: 3,
        },
    ]));
    if reject {
        ops.extend([
            int(0),
            Op::Action {
                command: SET_IS_CURRENT_EFFECT_VALID,
                args: 1,
            },
        ]);
    }
    ops.push(Op::Retn);
    Arc::new(Script::assemble("handler", ops))
}

pub(crate) fn table() -> Table {
    Table(
        [("keeper", handler(false)), ("rejecter", handler(true))]
            .into_iter()
            .map(|(n, s)| (n.to_string(), s))
            .collect(),
    )
}

/// `ApplyEffectOnObject(duration_type, e, target, duration)` by `caller`, `e` an `Effect(kind)`
/// with integer 0 42; what the scripts printed.
pub(crate) fn apply(
    world: &mut World,
    caller: u32,
    target: u32,
    kind: i32,
    duration_type: i32,
    duration: f32,
) -> Vec<String> {
    apply_with_data(world, caller, target, kind, duration_type, duration, None)
}

pub(crate) fn apply_with_data(
    world: &mut World,
    caller: u32,
    target: u32,
    kind: i32,
    duration_type: i32,
    duration: f32,
    data: Option<&dyn crate::world::game::Data>,
) -> Vec<String> {
    let ops = vec![
        Op::Const(Value::Int(0)),
        Op::SelfObject,
        Op::Const(Value::Float(duration)),
        Op::Const(Value::Object(target)),
        Op::Const(Value::Int(42)),
        Op::Const(Value::Int(0)),
        Op::Const(Value::Int(kind)),
        Op::Action {
            command: EFFECT_COMMAND,
            args: 1,
        },
        Op::Action {
            command: SET_EFFECT_INTEGER,
            args: 3,
        },
        Op::Const(Value::Int(duration_type)),
        Op::Action {
            command: ENGINE_APPLY_EFFECT_ON_OBJECT,
            args: 6,
        },
        Op::Retn,
    ];
    run_with_data(world, caller, ops, data)
}

pub(crate) fn run_with(world: &mut World, caller: u32, ops: Vec<Op>) -> Vec<String> {
    run_with_data(world, caller, ops, None)
}

pub(crate) fn run_with_data(
    world: &mut World,
    caller: u32,
    ops: Vec<Op>,
    data: Option<&dyn crate::world::game::Data>,
) -> Vec<String> {
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    let mut scripts = table();
    let mut functions = Functions::new(world);
    functions.scripts = Some(&mut scripts);
    functions.data = data;
    machine.run(&script, &mut functions).unwrap();
    functions.log
}

pub(crate) fn expire(world: &mut World) -> Vec<String> {
    let mut scripts = table();
    let mut functions = Functions::new(world);
    functions.scripts = Some(&mut scripts);
    age::expire_effects(&mut functions);
    functions.log
}

pub(crate) fn creature(world: &mut World, script: &str) -> u32 {
    // The hero in the same area: the creature is at an AI level, so its update runs and ages its effects.
    let (hero, module) = (world.hero(), world.module());
    world.put_in_area(hero, module);
    let c = world.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
    world.get_mut(c).unwrap().script = script.into();
    c
}

/// effects.gda's knockdown, overwhelm rows and the giant spider's syncabilityanimations row (Distance 2.1).
pub(crate) const SYNC_ROWS: crate::test_support::Tables = crate::test_support::Tables {
    ints: &[
        (136, "Priority", 1014, 981),
        (136, "Animation", 1014, 148),
        (136, "Priority", 1042, 10),
        (136, "Priority", 1043, 10),
        (136, "Animation", 1042, 2055),
        (136, "Animation", 1043, 2019),
    ],
    floats: &[(101, "Percentage", 90133, 0.1), (101, "Distance", 90133, 2.1)],
    ..crate::test_support::Tables::NONE
};

/// ApplyEffectOnObject(duration type, SetEffectObject(Effect(kind), 1, victim), target, duration, OBJECT_SELF, ability).
pub(crate) fn apply_sync(
    world: &mut World,
    caller: u32,
    target: u32,
    kind: i32,
    victim: u32,
    duration_type: i32,
) -> Vec<String> {
    let ops = vec![
        Op::Const(Value::Int(90133)),
        Op::Const(Value::Object(caller)),
        Op::Const(Value::Float(10.0)),
        Op::Const(Value::Object(target)),
        Op::Const(Value::Object(victim)),
        Op::Const(Value::Int(1)),
        Op::Const(Value::Int(kind)),
        Op::Action {
            command: EFFECT_COMMAND,
            args: 1,
        },
        Op::Action {
            command: SET_EFFECT_OBJECT,
            args: 3,
        },
        Op::Const(Value::Int(duration_type)),
        Op::Action {
            command: ENGINE_APPLY_EFFECT_ON_OBJECT,
            args: 6,
        },
        Op::Retn,
    ];
    run_with_data(world, caller, ops, Some(&SYNC_ROWS))
}

/// effects.gda's knockdown (priority 981, animation 148) and damage rows; the clip of row 148 is 7/6 s in appearance 27's tree
/// (Eluvian read it on the Harrowing's demon) and 1.367 s in the others'.
pub(crate) const KNOCKDOWN: crate::test_support::Tables = crate::test_support::Tables {
    ints: &[
        (136, "Priority", 1014, 981),
        (136, "Animation", 1014, 148),
        // The stun: priority 1, the looping 'dazed' (anim_base 271, Type 1).
        (136, "Priority", 1027, 1),
        (136, "Animation", 1027, 271),
        (0, "Type", 271, 1),
        (104, "Type", 148, 4096),
    ],
    ..crate::test_support::Tables::NONE
};

/// The clips of [`KNOCKDOWN`]'s row 148.
pub(crate) fn knockdown_clips() -> crate::test_support::Clips {
    crate::test_support::Clips::default()
        .length(27, 148, 7.0 / 6.0)
        .length(crate::test_support::ANY, 148, 1.367)
}

pub(crate) fn knockdown_rows() -> crate::test_support::Fixture {
    crate::test_support::Fixture::default()
        .tables(crate::test_support::TableRows::default().with(&KNOCKDOWN))
        .clips(knockdown_clips())
}

/// effects.gda's EFFECT_TYPE_OVERWHELMING (1043: Priority 10, Animation 2019 `talent_overwhelm`, a one-shot of 3.567 s in
/// the shadow werewolf's tree, `c_shka.tal_ovlm_en_w`) beside the knockdown's and the stun's rows.
pub(crate) const OVERWHELMING: i32 = 1043;

/// The overwhelming effect's rows after `first`'s, then the knockdown's and the stun's.
pub(crate) fn overwhelm_tables(first: crate::test_support::TableRows) -> crate::test_support::TableRows {
    first
        .int(136, "Priority", OVERWHELMING, 10)
        .int(136, "Animation", OVERWHELMING, 2019)
        .int(104, "Type", 2019, 4096)
        .with(&KNOCKDOWN)
}

pub(crate) fn overwhelm_rows() -> crate::test_support::Fixture {
    let mut clips = crate::test_support::Clips::default().length(crate::test_support::ANY, 2019, 3.567);
    clips.0.extend(knockdown_clips().0);
    crate::test_support::Fixture::default()
        .tables(overwhelm_tables(crate::test_support::TableRows::default()))
        .clips(clips)
}

/// effects.gda's EFFECT_TYPE_CONECASTING (1030: Priority 2, Animation 258 `ua_dcast_loop`, anim_base Type 4097: a loop;
/// read in the GOG install through Eluvian's GetM2DAInt, 2026-10-30).
pub(crate) fn cone_rows() -> crate::test_support::Fixture {
    crate::test_support::Fixture::default()
        .tables(
            crate::test_support::TableRows::default()
                .int(136, "Priority", 1030, 2)
                .int(136, "Animation", 1030, 258)
                .int(0, "Type", 258, 4097),
        )
        .clips(crate::test_support::Clips::default().length(crate::test_support::ANY, crate::test_support::ANY, 0.8))
}

/// prj_base's row 3: 10 m/s, no acceleration.
pub(crate) struct Projectiles;

use crate::game::combat::ability::PROJECTILES_TABLE;

impl crate::world::game::Data for Projectiles {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        // Row 5 is ballistic, swept; row 3 straight.
        matches!(
            (table, column, row),
            (1006, "Simulation" | "StaticCollisions", 5 | 6) | (1006, "DynamicCollisions", 7)
        )
        .then_some(1)
        .or_else(|| (table == PROJECTILES_TABLE && column == "DynamicCollisions" && row == WIDE_ROW).then_some(1))
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
        match (table, column, row) {
            (1006, "InitialSpeed" | "TopSpeed", 3 | 7) => Some(10.0),
            (1006, "Acceleration" | "Mass", 3 | 7) => Some(0.0),
            (PROJECTILES_TABLE, "InitialSpeed" | "TopSpeed", WIDE_ROW) => Some(WIDE_SPEED),
            (PROJECTILES_TABLE, "Acceleration" | "Mass", WIDE_ROW) => Some(0.0),
            (1006, "Mass", 5) => Some(1.0),
            (1006, "InitialSpeed", 5) => Some(40.0),
            (1006, "InitialSpeed", 6) => Some(10.0),
            (1006, "Mass", 6) => Some(1.0),
            _ => None,
        }
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn projectile_width(&self, projectile: i32) -> Option<f32> {
        (projectile == WIDE_ROW).then_some(WIDE)
    }
    fn projectile_model_loads(&self, projectile: i32) -> Option<bool> {
        Some(projectile != BROKEN_ROW)
    }
}

/// Fixture: the prj_base row whose model does not load.
pub(crate) const BROKEN_ROW: i32 = 9;

/// Fixture for `CProjectile::LoadModel` (0x007E7390): prj_base's rows 0, `MEASURED_ROW` and `BROKEN_ROW`, each flying at
/// 10 m/s. The measured row's model loads with a box 0.9 long and 0.2 wide; the others' models do not load and have no box.
pub(crate) struct ModelRows;

/// Fixture: the row whose model loads and is measured.
pub(crate) const MEASURED_ROW: i32 = 4;

impl crate::world::game::Data for ModelRows {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, table: i32, column: &str, _: i32, _: &str) -> Option<f32> {
        (table == PROJECTILES_TABLE && matches!(column, "InitialSpeed" | "TopSpeed")).then_some(10.0)
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn projectile_length(&self, projectile: i32) -> Option<f32> {
        (projectile == MEASURED_ROW).then_some(0.9)
    }
    fn projectile_width(&self, projectile: i32) -> Option<f32> {
        (projectile == MEASURED_ROW).then_some(0.2)
    }
    fn projectile_model_loads(&self, projectile: i32) -> Option<bool> {
        Some(projectile == MEASURED_ROW)
    }
}

/// Fires a projectile of `row` from a placeable in an area, with [`ModelRows`] at hand.
pub(crate) fn fire_model_row(world: &mut World, row: i32) -> u32 {
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let me = world.add(ObjectType::Placeable, "catapult", "c", area, Vec3::ZERO);
    let mut f = Functions::new(world);
    f.data = Some(&ModelRows);
    f.fire_projectile(row, Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0), OBJECT_INVALID, 0, false, me)
}

/// A world with two areas and the hero controlled, in the area `hero_in` indexes (in none for `None`).
pub(crate) fn start_world(hero_in: Option<usize>) -> (World, [u32; 2]) {
    let mut w = World::default();
    let areas = [
        w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO),
        w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO),
    ];
    let hero = w.hero();
    w.party_state.selection.put(&[hero]);
    w.put_in_area(hero, hero_in.map_or(OBJECT_INVALID, |i| areas[i]));
    (w, areas)
}

/// Fixture: the prj_base row of a model wider than the side rays' limit.
pub(crate) const WIDE_ROW: i32 = 8;
/// Fixture: that model's width, m.
pub(crate) const WIDE: f32 = 2.0;
/// Fixture: that row's speed, m/s.
pub(crate) const WIDE_SPEED: f32 = 10.0;
/// Fixture: the least squared length a segment's step is divided by, so a point has no direction.
pub(crate) const MIN_SPAN: f32 = 1e-9;
/// Fixture: how near a segment passes the test scene's shape of a creature for the scene to report it, m.
pub(crate) const SHAPE_RADIUS: f32 = 0.5;

/// The host's `RaycastObjectIds` over a test scene of one round shape for each creature of `world` (alive or not): the ids of
/// those a segment passes within [`SHAPE_RADIUS`] of in the plane, nearest the start first, and the masks and segments asked.
pub(crate) fn creature_shapes(
    asked: &std::cell::RefCell<Vec<(Vec3, Vec3, u32)>>,
) -> impl FnMut(&World, Vec3, Vec3, u32) -> Vec<u32> {
    move |world, from, to, mask| {
        let shapes: Vec<(u32, Vec3)> = world
            .ids()
            .into_iter()
            .filter_map(|id| {
                world
                    .get(id)
                    .filter(|o| o.kind == ObjectType::Creature)
                    .map(|o| (id, o.position))
            })
            .collect();
        asked.borrow_mut().push((from, to, mask));
        let mut met: Vec<(f32, u32)> = shapes
            .iter()
            .filter_map(|&(id, at)| {
                let d = [to.x - from.x, to.y - from.y];
                let along = (((at.x - from.x) * d[0] + (at.y - from.y) * d[1])
                    / (d[0] * d[0] + d[1] * d[1]).max(MIN_SPAN))
                .clamp(0.0, 1.0);
                let nearest = [from.x + d[0] * along, from.y + d[1] * along];
                ((nearest[0] - at.x).hypot(nearest[1] - at.y) <= SHAPE_RADIUS).then_some((along, id))
            })
            .collect();
        met.sort_by(|a, b| a.0.total_cmp(&b.0));
        met.into_iter().map(|(_, id)| id).collect()
    }
}

/// Pushes `v` as a script does a vector: x, y, z, so the VM's pop takes z first (`StackPopVector` 0x00A2F460).
pub(crate) fn push_vector(ops: &mut Vec<Op>, v: Vec3) {
    ops.extend([v.x, v.y, v.z].map(|c| Op::Const(Value::Float(c))));
}

/// A script calling FireProjectile (0xC1) with these arguments: pushed last to first, so nType is popped first.
pub(crate) fn fire_projectile_ops(
    kind: i32,
    source: Vec3,
    point: Vec3,
    crust: i32,
    wide: i32,
    event_target: u32,
) -> Vec<Op> {
    let mut ops = vec![
        Op::Const(Value::Object(event_target)),
        Op::Const(Value::Int(wide)),
        Op::Const(Value::Int(crust)),
    ];
    push_vector(&mut ops, point);
    push_vector(&mut ops, source);
    ops.extend([
        Op::Const(Value::Int(kind)),
        Op::Action {
            command: FIRE_PROJECTILE,
            args: 6,
        },
        Op::Retn,
    ]);
    ops
}

/// A script calling FireHomingProjectile (0x172) with these arguments, nType popped first.
pub(crate) fn fire_homing_ops(kind: i32, source: Vec3, target: u32, crust: i32, event_target: u32) -> Vec<Op> {
    let mut ops = vec![
        Op::Const(Value::Object(event_target)),
        Op::Const(Value::Int(crust)),
        Op::Const(Value::Object(target)),
    ];
    push_vector(&mut ops, source);
    ops.extend([
        Op::Const(Value::Int(kind)),
        Op::Action {
            command: FIRE_HOMING_PROJECTILE,
            args: 5,
        },
        Op::Retn,
    ]);
    ops
}

/// Runs `ops` for `caller` and gives the one object it leaves, and that object's projectile.
pub(crate) fn fired(world: &mut World, caller: u32, ops: Vec<Op>) -> (u32, Option<super::projectiles::Projectile>) {
    let got = run(world, caller, ops);
    let [Value::Object(id)] = got[..] else {
        panic!("{got:?}")
    };
    (id, world.get(id).and_then(|o| o.projectile.clone()))
}

/// A world with an area, a placeable in it that fires, and a creature in it to aim at.
pub(crate) fn firing_world() -> (World, u32, u32) {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let me = world.add(ObjectType::Placeable, "catapult", "c", area, Vec3::ZERO);
    let them = world.add(ObjectType::Creature, "t", "t", area, Vec3::new(3.0, 4.0, 0.0));
    (world, me, them)
}

/// A scripted effect (type 1013, permanent) by `holder` with `row` in its engine int 2 (`EFFECT_INTEGER_VFX`), held through
/// the add (0x007A1920 -> 0x007A0E30 -> `RaiseApplyEffect` 0x0079FE90) with the holder's events byte on; the scripts' log.
pub(crate) fn hold_scripted(world: &mut World, holder: u32, row: i32) -> Vec<String> {
    let mut scripts = table();
    let mut f = Functions::new(world);
    f.scripts = Some(&mut scripts);
    let mut e = f.new_effect(TYPE_DAMAGE, holder);
    e.duration_type = DURATION_PERMANENT;
    e.engine.ints = vec![0, 0, row];
    f.hold_effect(holder, e);
    std::mem::take(&mut f.log)
}

/// `Functions::remove_effect` (`EndEffect` 0x007A0A90) on the holder's effect `id`, the handler scripts on: what they printed.
pub(crate) fn remove_logged(world: &mut World, holder: u32, id: i32) -> Vec<String> {
    let mut scripts = table();
    let mut functions = Functions::new(world);
    functions.scripts = Some(&mut scripts);
    functions.remove_effect(holder, id);
    functions.log
}

/// A listed effect of `kind` whose visual is made (engine int 2 above 0, the handle +0x74 not -1).
pub(crate) fn listed_with_visual(kind: i32, creator: u32, id: i32) -> EffectData {
    let mut e = held(kind, DURATION_PERMANENT, 0, creator, id);
    e.engine.ints = vec![0, 0, 7];
    e.visual = crate::game::effects::Visual::Made;
    e
}

/// `EffectsManager::AddEffect`'s apply of one effect, the handler scripts on and `data` given: what the scripts printed.
pub(crate) fn hold_logged(
    world: &mut World,
    target: u32,
    e: EffectData,
    data: Option<&dyn crate::world::game::Data>,
) -> Vec<String> {
    let mut scripts = table();
    let mut functions = Functions::new(world);
    functions.scripts = Some(&mut scripts);
    functions.data = data;
    functions.hold_effect(target, e);
    functions.log
}

/// `ApplyAllEffects` over a holder with the events byte given, the handler scripts on: what they printed.
pub(crate) fn apply_all_logged(world: &mut World, holder: u32, notify: Notify) -> Vec<String> {
    let mut scripts = table();
    let mut functions = Functions::new(world);
    functions.scripts = Some(&mut scripts);
    crate::game::effects::suspend::apply_all_effects(&mut functions, holder, notify);
    functions.log
}

/// effects.gda's CameraFollow, set on rows 1014 and 10.
pub(crate) const FOLLOW_ROWS: crate::test_support::Tables = crate::test_support::Tables {
    ints: &[(136, "CameraFollow", 1014, 1), (136, "CameraFollow", 10, 1)],
    ..crate::test_support::Tables::NONE
};

/// The animation table's rows the first tick of a death reads: Die (250) and Dead (3) of one lying state, Dead looping, Die
/// going on to it; the pause (1) of none, and a row (10) of state 1.
pub(crate) const DEATH_STATES: crate::test_support::Tables = crate::test_support::Tables {
    ints: &[
        (0, "State", 250, 2),
        (0, "State", 3, 2),
        (0, "State", 10, 1),
        (0, "Type", 3, 1),
        (0, "TransitionTo", 250, 3),
    ],
    ..crate::test_support::Tables::NONE
};

/// Fixture: the id of the first effect a visual test holds.
pub(crate) const FIRST_ID: i32 = 1;
/// Fixture: the id of the second effect a visual test holds.
pub(crate) const SECOND_ID: i32 = 2;

/// A creature that has had its first update, holding a temporary effect of 4 s (ability 7) none of which has elapsed.
pub(crate) fn timed_holder(world: &mut World) -> u32 {
    let c = creature(world, "");
    expire(world);
    let mut timed = held(1014, DURATION_TEMPORARY, 7, c, 1);
    timed.duration_ms = 4000;
    world.get_mut(c).unwrap().effects = vec![timed].into();
    c
}

/// A permanent visual effect (type 4) of row 77 on a holder, made as its add makes it.
pub(crate) fn hold_visual(world: &mut World, holder: u32, id: i32) {
    let mut vfx = held(TYPE_VISUAL_EFFECT, DURATION_PERMANENT, 0, holder, id);
    vfx.script.ints = vec![77];
    Functions::new(world).hold_effect(holder, vfx);
}

/// Whether the visual of a holder's first effect is stopped.
pub(crate) fn stopped(world: &World, holder: u32) -> bool {
    !world.get(holder).unwrap().effects[0].visual.is_made()
}

pub(crate) fn drain(world: &mut World) {
    crate::game::effects::suspend::apply_requested_effects(&mut Functions::new(world));
}

/// A creature wearing items in slots 1 and 4 (2 and 3 empty), each with a visual effect of its own (ids 1 and 2).
pub(crate) fn wearing_two(world: &mut World) -> (u32, u32, u32) {
    let c = creature(world, "");
    let area = world.get(c).unwrap().area;
    let a = world.add(ObjectType::Item, "a", "a", area, Vec3::ZERO);
    let b = world.add(ObjectType::Item, "b", "b", area, Vec3::ZERO);
    world.get_mut(c).unwrap().equipped.extend([(4, b), (1, a)]);
    hold_visual(world, a, 1);
    hold_visual(world, b, 2);
    world.visuals.forget_shown();
    (c, a, b)
}

/// Looping animation rows for `ReplayEffectAnimation`: the Animations table's `Type` bit 0 (worksheet 0, `AnimTypeHasFlag`
/// 0x005CA610).
pub(crate) const LOOPS: crate::test_support::Tables = crate::test_support::Tables {
    ints: &[(0, "Type", 148, 1)],
    ..crate::test_support::Tables::NONE
};

/// How many ExecuteEffect commands an object has, current or queued.
pub(crate) fn execute_effects(world: &World, object: u32) -> usize {
    let o = world.get(object).unwrap();
    o.current
        .iter()
        .chain(o.commands.iter())
        .filter(|x| x.kind == EXECUTE_EFFECT)
        .count()
}

/// Fixture: a visual row `StartEffectVisual`'s tests carry in engine int 2.
pub(crate) const START_ROW: i32 = 90139;

/// A paralysis held as `hold_effect` (`EffectsManager::AddEffect` 0x007A1920) lists it, after the handler's apply.
pub(crate) fn held_paralysis(e: EffectData) -> (World, u32) {
    let mut world = World::default();
    let c = creature(&mut world, "");
    Functions::new(&mut world).hold_effect(c, e);
    (world, c)
}

/// Fixture: where the wide-model test's creature stands along the path, the path's end, the frame and the time flown, in m, m, s, s.
pub(crate) const HALFWAY: f32 = 10.0;
/// Fixture: where the path ends, m.
pub(crate) const PATH_END: f32 = 20.0;
/// Fixture: one frame, s.
pub(crate) const FRAME: f64 = 0.05;
/// Fixture: how long the flight is run, s.
pub(crate) const FLOWN: f64 = 3.0;
/// Fixture: where the hero stands, clear of the path.
pub(crate) const APART: Vec3 = Vec3::new(100.0, 100.0, 0.0);
/// Fixture: the prj_base row of a model as narrow as a script's.
pub(crate) const NARROW_ROW: i32 = 7;
/// Fixture: the rays a step casts for a narrow model and for a wide one (the step's own and a pair across it).
pub(crate) const NARROW_RAYS: usize = 1;
/// Fixture: the same for a wide model.
pub(crate) const WIDE_RAYS: usize = 3;

/// An item in the creature's area holding visual effects (type 4, permanent) of the ids given.
pub(crate) fn item_holding_visuals(world: &mut World, ids: &[i32]) -> u32 {
    let c = creature(world, "");
    let area = world.get(c).unwrap().area;
    let item = world.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    world.get_mut(item).unwrap().item = Some(crate::game::items::ItemData::of(
        &crate::game::items::ItemTemplate::default(),
    ));
    for &id in ids {
        hold_visual(world, item, id);
    }
    item
}

pub(crate) fn ids_on(world: &World, holder: u32) -> Vec<i32> {
    world.get(holder).unwrap().effects.iter().map(|e| e.id).collect()
}

/// Fixture: a scripted effect type (above the native ones), whose apply reaches `StartEffectVisual` (0x0079FC10).
pub(crate) const SCRIPTED_TYPE: i32 = 1017;

/// Lists on `holder` a permanent effect of `kind` whose visual `StartEffectVisual` made of [`START_ROW`] (engine int 2).
pub(crate) fn hold_started_visual(world: &mut World, holder: u32, kind: i32, id: i32) {
    let mut e = held(kind, DURATION_PERMANENT, 0, holder, id);
    e.engine.ints = vec![0, 0, START_ROW];
    e.visual = crate::game::effects::Visual::Made;
    world.get_mut(holder).unwrap().effects.push(e);
}

/// Fixture: vfx_base's Priority by row ID, read by its column hash (`CCVisualEffect::GetRowPriority` 0x007E9CA0).
pub(crate) fn priorities(rows: &[(i32, i32)]) -> crate::test_support::TableRows {
    use crate::rendering::emitter::{PRIORITY_HASH, VISUAL_EFFECTS};
    rows.iter()
        .fold(crate::test_support::TableRows::default(), |t, &(id, priority)| {
            t.int_hashed(VISUAL_EFFECTS, PRIORITY_HASH as i32, id, priority)
        })
}

/// A visual effect of this id whose visual is made from `row` (its engine int 2, the one `VfxIs` and the Priority read).
pub(crate) fn top_candidate(id: i32, row: i32) -> EffectData {
    let mut e = held(TYPE_VISUAL_EFFECT, DURATION_PERMANENT, 0, OBJECT_INVALID, id);
    e.engine.ints = vec![0, 0, row];
    e.visual = crate::game::effects::Visual::Made;
    e
}

/// A creature listing these effects, in this order.
pub(crate) fn listing(world: &mut World, effects: Vec<EffectData>) -> u32 {
    let c = creature(world, "");
    world.get_mut(c).unwrap().effects = effects.into();
    c
}

/// The effect of `id` on the holder's list.
pub(crate) fn listed_effect(world: &World, holder: u32, id: i32) -> EffectData {
    world
        .get(holder)
        .unwrap()
        .effects
        .iter()
        .find(|e| e.id == id)
        .unwrap()
        .clone()
}

/// An effect of a scripted type (1014) with an animation row and `priority`, as `GetAnimationPriority` (0x00A65380) reads it.
pub(crate) fn animated(duration_type: i32, priority: i32) -> EffectData {
    EffectData {
        animation: 148,
        priority,
        ..held(1014, duration_type, 0, OBJECT_INVALID, FIRST_ID)
    }
}

/// An ExecuteEffect (32), static, so a hard clear leaves it.
pub(crate) fn execute_effect_command() -> crate::game::commands::CommandData {
    crate::game::commands::CommandData {
        kind: EXECUTE_EFFECT,
        is_static: true,
        ..Default::default()
    }
}

/// The holder's slot 0x1C (`QueueEffectAnimation` 0x006977C0) for `e` on `object`.
pub(crate) fn queue_effect_animation(world: &mut World, object: u32, e: &EffectData) {
    Functions::new(world).execute_effect(object, e);
}
