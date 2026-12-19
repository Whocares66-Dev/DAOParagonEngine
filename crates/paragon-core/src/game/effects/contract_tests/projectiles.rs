//! The effects' requirements: projectiles (`CProjectile` and `CProjectileManager`), from a script's fire to the
//! arrival, and the individual impact a script queues (`SetIndividualImpactAOEEvent`). A test fires as a script does or
//! makes one as its maker does, flies the manager's update as the host's frame does ([`fly_projectiles`]), and reads
//! what a script is given, the events queued, or what the host is handed (what to draw, the rays it is asked, the stick
//! and the sound).

use super::*;
use crate::game::combat::ability::{Flight, TABLE_PROJECTILES};
use crate::game::combat::projectile::Struck;
use crate::game::effects::projectiles::{Arrived, Phase, Projectile, drawn_projectile, fly_projectiles};
use crate::math::Quat;
use crate::scripting::commands::names::FIRE_HOMING_PROJECTILE;
use crate::scripting::event_types::attack_impact;
use crate::scripting::events::EventData;
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::test_support::trace::Trace;
use std::f32::consts::FRAC_PI_2;

mod arrival;
mod attack_impacts;
mod collision;
mod creation;
mod flight;
mod individual_impact;

/// Fixture: a point a metre along each axis.
const ONES: Vec3 = Vec3::new(1.0, 1.0, 1.0);

fn near(a: Vec3, b: Vec3) -> bool {
    near_by(a, b, 1e-5)
}

fn near_by(a: Vec3, b: Vec3, tolerance: f32) -> bool {
    (a - b).length() < tolerance
}

/// A projectile of `row` added in `area` at `source` as `AddProjectile` adds it, `set` giving it the rest: its id.
fn added_projectile(w: &mut World, row: i32, area: u32, source: Vec3, set: impl FnOnce(&mut Projectile)) -> u32 {
    rule(w, None, |f| {
        crate::game::effects::projectiles::add_projectile(f.game.world, f.game.tables, row, area, source, set)
    })
    .0
}

/// `FireProjectile` of `row` from the origin toward `point` by `by`, with no target, no crust and no wide angle: its
/// id.
fn fire_at(f: &mut Functions<'_>, row: i32, point: Vec3, by: u32) -> u32 {
    crate::game::effects::projectiles::fire_projectile(
        f.game.world,
        f.game.tables,
        row,
        Vec3::ZERO,
        point,
        OBJECT_INVALID,
        0,
        false,
        by,
    )
}

/// A quarter turn about z.
fn quarter() -> Quat {
    Quat::from_rotation_z(FRAC_PI_2)
}

/// The events due, each with its receiver, its due time and the event, the queue emptied.
fn due(w: &mut World) -> Vec<(u32, i64, EventData)> {
    let mut found = Vec::new();
    while let Some((to, q)) = w.next_due_to() {
        found.push((to, q.at, q.event));
    }
    found
}

/// The attack impacts due, by (receiver, objects), the queue emptied.
fn impacts(w: &mut World) -> Vec<(u32, Vec<u32>)> {
    due(w)
        .into_iter()
        .filter(|(_, _, e)| e.kind == attack_impact::KIND)
        .map(|(to, _, e)| (to, e.data.objects().to_vec()))
        .collect()
}

/// One frame of the host: the game time moved by `secs` and the projectiles flown with the host's `ray` and `objects`.
fn frame_with(
    w: &mut World,
    secs: f64,
    ray: &mut dyn FnMut(Vec3, Vec3, u32) -> Option<(Vec3, Struck)>,
    objects: &mut dyn FnMut(&World, Vec3, Vec3, u32) -> Vec<u32>,
) -> Vec<(u32, Option<Arrived>)> {
    w.clock_mut().now += secs;
    fly_projectiles(w, ray, objects)
}

/// A frame of `secs` in which no ray meets anything.
fn clear_frame_of(w: &mut World, secs: f64) {
    frame_with(w, secs, &mut |_, _, _| None, &mut |_, _, _, _| Vec::new());
}

/// A frame of 0.1 s in which no ray meets anything.
fn clear_frame(w: &mut World) {
    clear_frame_of(w, 0.1);
}

/// A frame of 0.1 s whose object sweep passes through `struck`.
fn struck_frame(w: &mut World, struck: &[u32]) {
    frame_with(w, 0.1, &mut |_, _, _| None, &mut |_, _, _, _| struck.to_vec());
}

/// The launch frame (0x007E918A: nothing moves, nothing is swept).
fn launch(w: &mut World) {
    frame_with(
        w,
        0.1,
        &mut |_, _, _| panic!("the launch sweeps nothing"),
        &mut |_, _, _, _| panic!("the launch sweeps nothing"),
    );
}

/// The host's frames of [`FRAME`] up to the game time `to`, no ray meeting anything.
fn frames_to(w: &mut World, to: f64) {
    while w.clock().now + FRAME < to {
        clear_frame_of(w, FRAME);
    }
    let rest = to - w.clock().now;
    clear_frame_of(w, rest);
}

/// A world with an area and a placeable in it that fires, with the fixture's prj_base rows at hand for `fire`: (world,
/// what `fire` made, the placeable).
fn fired_by_placeable(fire: impl FnOnce(&mut Functions<'_>, u32) -> u32) -> (World, u32, u32) {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let me = w.add(ObjectType::Placeable, "catapult", "c", area, Vec3::ZERO);
    let id = rule(&mut w, Some(&Projectiles), |f| fire(f, me)).0;
    (w, id, me)
}

/// A straight flight of 10 m/s with the collisions and model width given.
fn sweeping(static_collisions: bool, dynamic_collisions: bool, width: f32) -> Flight {
    Flight {
        initial: 10.0,
        acceleration: 0.0,
        min: 10.0,
        top: 10.0,
        simulation: false,
        mass: 0.0,
        static_collisions,
        dynamic_collisions,
        length: 0.0,
        width,
    }
}

/// A world with an area, a receiver of the impact, a target creature at (20, 0, 0) and a flying projectile of `flight`
/// at the origin aimed at it, made by a placeable where `owned` (else by none, a script's): (world, projectile,
/// receiver, target).
fn sweep_world(flight: Flight, owned: bool) -> (World, u32, u32, u32) {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let receiver = w.add(ObjectType::Creature, "r", "", area, Vec3::new(0.0, 50.0, 0.0));
    let at = Vec3::new(20.0, 0.0, 0.0);
    let target = w.add(ObjectType::Creature, "t", "", area, at);
    let owner = if owned {
        w.add(ObjectType::Placeable, "p", "", area, Vec3::new(0.0, -50.0, 0.0))
    } else {
        OBJECT_INVALID
    };
    let id = added_projectile(&mut w, 3, area, Vec3::ZERO, |p| {
        p.flight = Some(flight);
        p.point = at;
        p.target = target;
        p.event_target = receiver;
        p.owner = owner;
        p.phase = Phase::Flying;
    });
    (w, id, receiver, target)
}

/// A world with an area, a receiver of the impact and a flying projectile at the origin, of no target or caster, with
/// DynamicCollisions alone, aimed at `point` at `speed` m/s with a model `width` wide: (world, projectile, receiver).
fn aimed_world(point: Vec3, speed: f32, width: f32) -> (World, u32, u32) {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let receiver = w.add(ObjectType::Creature, "r", "", area, Vec3::new(0.0, 50.0, 0.0));
    let flight = Flight {
        initial: speed,
        min: speed,
        top: speed,
        ..sweeping(false, true, width)
    };
    let id = added_projectile(&mut w, 3, area, Vec3::ZERO, |p| {
        p.flight = Some(flight);
        p.point = point;
        p.event_target = receiver;
        p.phase = Phase::Flying;
    });
    (w, id, receiver)
}

/// prj_base's row 3: 10 m/s, no acceleration.
struct Projectiles;

impl crate::world::game::Data for Projectiles {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        // Row 5 is ballistic, swept; row 3 straight.
        matches!(
            (table, column, row),
            (TABLE_PROJECTILES, "Simulation" | "StaticCollisions", 5 | 6) | (TABLE_PROJECTILES, "DynamicCollisions", 7)
        )
        .then_some(1)
        .or_else(|| (table == TABLE_PROJECTILES && column == "DynamicCollisions" && row == WIDE_ROW).then_some(1))
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
        match (table, column, row) {
            (TABLE_PROJECTILES, "InitialSpeed" | "TopSpeed", 3 | 7) => Some(10.0),
            (TABLE_PROJECTILES, "Acceleration" | "Mass", 3 | 7) => Some(0.0),
            (TABLE_PROJECTILES, "InitialSpeed" | "TopSpeed", WIDE_ROW) => Some(WIDE_SPEED),
            (TABLE_PROJECTILES, "Acceleration" | "Mass", WIDE_ROW) => Some(0.0),
            (TABLE_PROJECTILES, "Mass", 5) => Some(1.0),
            (TABLE_PROJECTILES, "InitialSpeed", 5) => Some(40.0),
            (TABLE_PROJECTILES, "InitialSpeed", 6) => Some(10.0),
            (TABLE_PROJECTILES, "Mass", 6) => Some(1.0),
            _ => None,
        }
    }
    fn projectile_width(&self, projectile: i32) -> Option<f32> {
        (projectile == WIDE_ROW).then_some(WIDE)
    }
    fn projectile_model_loads(&self, projectile: i32) -> Option<bool> {
        Some(projectile != BROKEN_ROW)
    }
}

/// Fixture: the prj_base row whose model does not load.
const BROKEN_ROW: i32 = 9;

/// Fixture: the prj_base row of a model wider than the side rays' limit.
const WIDE_ROW: i32 = 8;

/// Fixture: that model's width, m.
const WIDE: f32 = 2.0;

/// Fixture: that row's speed, m/s.
const WIDE_SPEED: f32 = 10.0;

/// Fixture: one frame, s.
const FRAME: f64 = 0.05;

/// A script calling FireHomingProjectile (0x172) with these arguments, nType popped first.
fn fire_homing_ops(kind: i32, source: Vec3, target: u32, crust: i32, event_target: u32) -> Vec<Op> {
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
fn fired(world: &mut World, caller: u32, ops: Vec<Op>) -> (u32, Option<Projectile>) {
    let got = run(world, None, caller, ops).0;
    let [Value::Object(id)] = got[..] else {
        panic!("{got:?}")
    };
    (id, world.projectile(id).cloned())
}

/// A world with an area, a placeable in it that fires, and a creature in it to aim at.
fn firing_world() -> (World, u32, u32) {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let me = world.add(ObjectType::Placeable, "catapult", "c", area, Vec3::ZERO);
    let them = world.add(ObjectType::Creature, "t", "t", area, Vec3::new(3.0, 4.0, 0.0));
    (world, me, them)
}

/// Pushes `v` as a script does a vector: x, y, z, so the VM's pop takes z first (`StackPopVector` 0x00A2F460).
fn push_vector(ops: &mut Vec<Op>, v: Vec3) {
    ops.extend([v.x, v.y, v.z].map(|c| Op::Const(Value::Float(c))));
}
