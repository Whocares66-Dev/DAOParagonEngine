//! The effects' requirements: a creature's death. The death effect (type 7) as the effects manager applies and removes
//! it (`ApplyDeathEffectHandler` 0x007A12E0, `RemoveDeathEffectHandler` 0x007A1410), the death sub-action that plays it
//! out (`CSSubActionHandler::ExecuteEffect` 0x007AAC10, its death branch), the creature's two hooks
//! (`SEffectsHolder_OnDeath` 0x006B3620, `SEffectsHolder_OnRevive` 0x006B3690), a spawn placed dead
//! (`CCCreature::ApplySpawnDead` 0x006BF710), the scripts' `HasDeathEffect` and the blood of the death animations'
//! events.

use super::*;
use crate::ai::ai_level::update_ai_level;
use crate::game::combat::aoe::refresh_trigger_membership;
use crate::game::commands::CommandData;
use crate::game::data_arrays::{DataArrays, Lists};
use crate::game::effects::TYPE_VISUAL_EFFECT;
use crate::game::effects::animation::DEATH_PRIORITY;
use crate::game::effects::death::SPAWN_DEAD;
use crate::math::Vec2;
use crate::scripting::commands::names::{
    GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_TYPE, HAS_DEATH_EFFECT, SET_LOCAL_INT, SET_LOCAL_OBJECT,
};
use crate::test_support::events;
use crate::test_support::trace::Trace;

mod animation;
mod application;
mod clip_events;
mod life_transitions;
mod queries;
mod removal;
mod spawning;
mod timeline;

/// The seconds of a world update in these tests' timelines.
const STEP: f64 = 0.5;

/// Table 102's row 3 (React 321, CastAnim 107) and table 103's row 1 (React 260): the death animations
/// `GetDeathAnimation` 0x005CA740 reads; each table has the other's row too (102's row 1, 103's row 3), so a read of
/// the wrong table shows.
const DEATH_ROWS: Tables = Tables {
    ints: &[
        (102, "React", 3, 321),
        (102, "CastAnim", 3, 107),
        (102, "React", 1, 322),
        (103, "React", 1, 260),
        (103, "React", 3, 261),
    ],
    ..Tables::NONE
};

/// "recorder": keeps its event's type as the local int "kind" and its creator as the local object "creator" on
/// OBJECT_SELF (GetCurrentEvent, GetEventType, GetEventCreator, SetLocalInt, SetLocalObject).
fn recorder() -> Table {
    let mut ops = Vec::new();
    for (get, name, store) in [
        (GET_EVENT_TYPE, "kind", SET_LOCAL_INT),
        (GET_EVENT_CREATOR, "creator", SET_LOCAL_OBJECT),
    ] {
        ops.push(Op::Action {
            command: GET_CURRENT_EVENT,
            args: 0,
        });
        ops.push(Op::Action { command: get, args: 1 });
        ops.push(Op::Const(Value::String(name.into())));
        ops.push(Op::SelfObject);
        ops.push(Op::Action {
            command: store,
            args: 3,
        });
    }
    ops.push(Op::Retn);
    Table([("recorder".to_owned(), Arc::new(Script::assemble("recorder", ops)))].into())
}

/// The recorder's locals declared on `o`, as its template declares them.
fn declare_heard(w: &mut World, o: u32) {
    crate::test_support::declare_ints(w, o, &["kind"]);
    crate::test_support::declare_objects(w, o, &["creator"]);
}

/// The world's update of effects, as each object's update runs it, [`STEP`] seconds on, the recorder's script at hand.
fn tick(w: &mut World, data: Option<&dyn Data>) {
    w.clock_mut().now += STEP;
    rule_with(w, data, &mut recorder(), |f| {
        crate::game::effects::age::expire_effects_in(&mut f.game);
    });
}

/// A world with a killer and a living victim whose script is the recorder, both where their updates run.
fn victim() -> (World, u32, u32) {
    let mut w = World::default();
    let killer = drawn(&mut w, "");
    let v = drawn(&mut w, "recorder");
    declare_heard(&mut w, v);
    (w, killer, v)
}

/// A death effect (type 7) given to `c` as a script gives one (permanent, priority 5, script ints `ints`), through the
/// effects manager's add with [`DEATH_ROWS`]: what the holders' scripts printed.
fn give_death(w: &mut World, c: u32, ints: Vec<i32>) -> Vec<String> {
    rule(w, Some(&DEATH_ROWS), |f| {
        let mut e = crate::game::effects::record::new_effect(f.game.world, f.game.tables, TYPE_DEATH, c);
        e.duration_type = DURATION_PERMANENT;
        e.priority = 5;
        e.script.set_ints(ints);
        crate::game::effects::life::hold_effect(&mut f.game, c, e);
    })
    .1
}

/// A placeable of health 10 whose script is the keeper.
fn placeable(w: &mut World) -> u32 {
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    w.script_state_mut(p).unwrap().script = "keeper".into();
    if let Some(h) = w.placeable_mut(p) {
        h.durability.health = 10;
    }
    p
}

/// The first death effect listed on `c`.
fn the_death(w: &World, c: u32) -> EffectData {
    list_of(w, c).iter().find(|e| e.kind == TYPE_DEATH).unwrap().clone()
}

fn invalid(mut e: EffectData) -> EffectData {
    e.invalid = true;
    e
}

/// A living creature in its area with CREATURE_SPAWN_DEAD set to `value`.
fn spawned(value: i32) -> (World, u32) {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    w.set_dead_for_test(c, false);
    w.script_state_mut(c)
        .unwrap()
        .locals
        .ints
        .insert(SPAWN_DEAD.into(), value);
    (w, c)
}

/// The engine's read of CREATURE_SPAWN_DEAD: its answer.
fn spawn_dead(w: &mut World, c: u32) -> bool {
    rule(w, None, |f| crate::game::effects::death::spawn_dead(&mut f.game, c)).0
}

/// A SimulateDeath listed on `c` as a load lists it, with id `id`.
fn simulating(w: &mut World, c: u32, id: i32) {
    w.effects_mut(c)
        .unwrap()
        .push(held(TYPE_SIMULATE_DEATH, DURATION_PERMANENT, 0, c, id));
}

/// A square trigger of side 2 about the origin, and a living creature, active or not, standing in it, its regions
/// refreshed and its AI level chosen, the events so far drained.
fn in_a_trigger(active: bool) -> (World, u32, u32) {
    let (mut w, area) = world();
    let trigger = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
    w.script_state_mut(trigger).unwrap().script = "plate".into();
    let square = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
    w.set_trigger_outlines(vec![(trigger, square.map(|(x, y)| Vec2::new(x, y)).to_vec())]);
    let c = creature(&mut w, area, 0, Vec3::new(0.5, 0.0, 0.0));
    w.set_dead_for_test(c, false);
    w.activity_mut(c).unwrap().active = active;
    refresh_trigger_membership(&mut w, c);
    update_ai_level(&mut w, c);
    events(&mut w);
    (w, c, trigger)
}

/// The kinds of the events queued for `to`, in order.
fn kinds_for(w: &mut World, to: u32) -> Vec<i32> {
    events(w).into_iter().filter(|e| e.0 == to).map(|e| e.1).collect()
}

/// `HasDeathEffect(o, flag)`: the script's answer.
fn has_death_effect(w: &mut World, o: u32, flag: i32) -> i32 {
    match cmd(w, None, o, HAS_DEATH_EFFECT, &[Value::Object(o), Value::Int(flag)]).0[..] {
        [Value::Int(answer)] => answer,
        ref other => panic!("{other:?}"),
    }
}

/// A death effect listed invalid.
fn invalid_death(w: &mut World, c: u32) {
    w.effects_mut(c)
        .unwrap()
        .push(invalid(held(TYPE_DEATH, DURATION_DEATH, 0, c, 1)));
}

/// The creature's own death at health 0 (`SEffectsHolder::ApplyDeathEffect` 0x007A1A40): the creature.
fn own_death(w: &mut World, v: u32) -> u32 {
    rule(w, None, |f| {
        crate::game::effects::death::apply_death_effect(&mut f.game, v);
    });
    v
}
