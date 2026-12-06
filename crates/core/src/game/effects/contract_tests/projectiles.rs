//! The effects' requirements: projectiles (`CProjectile` and `CProjectileManager`), from a script's fire to the
//! arrival, and the individual impact a script queues (`SetIndividualImpactAOEEvent`). A test fires as a script does or
//! makes one as its maker does, flies the manager's update as the host's frame does ([`fly_projectiles`]), and reads
//! what a script is given, the events queued, or what the host is handed (what to draw, the rays it is asked, the stick
//! and the sound).

use super::*;
use crate::game::combat::ability::{Flight, PROJECTILES_TABLE};
use crate::game::combat::attack::ATTACK_IMPACT;
use crate::game::combat::projectile::{ARROW_MASK, Flying, LONGEST_FLIGHT, Struck};
use crate::game::commands::LOCATION;
use crate::game::effects::projectiles::{
    Arrived, DYNAMIC_MASK, NoLevel, Phase, Projectile, ProjectileArrival, StickHooks, arrival_on, attach_to_hold_node,
    drawn_projectile, fly_projectiles, stick_in_target,
};
use crate::math::Quat;
use crate::scripting::commands::names::{
    EVENT as EVENT_COMMAND, FIRE_HOMING_PROJECTILE, FIRE_PROJECTILE, GET_EVENT_LOCATION, GET_OBJECT_TYPE,
    SET_INDIVIDUAL_IMPACT_AOE_EVENT, SET_PROJECTILE_IMPACT_EVENT,
};
use crate::scripting::events::EventData;
use crate::scripting::value::Engine;
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::test_support::trace::Trace;
use crate::world::state::ai_master::NAMED_SCRIPT_EVENT;
use crate::world::state::engine_structures::EngineData;
use std::f32::consts::FRAC_PI_2;

/// GetObjectType's answer for a projectile (OBJECT_TYPE_PROJECTILE).
const OBJECT_TYPE_PROJECTILE: i32 = 256;
/// script.ldf's EVENT_TYPE_INDIVIDUAL_IMPACT_AOE, the event SetIndividualImpactAOEEvent queues.
const INDIVIDUAL_IMPACT: i32 = 1066;
/// The most SetIndividualImpactAOEEvent adds to its base delay: `rand() % 150` ms (0x0065C720..0x0065C72F), s.
const IMPACT_SPREAD: f64 = 0.15;
/// Fixture: a point a metre along each axis.
const ONES: Vec3 = Vec3::new(1.0, 1.0, 1.0);

fn near(a: Vec3, b: Vec3) -> bool {
    near_by(a, b, 1e-5)
}

fn near_by(a: Vec3, b: Vec3, tolerance: f32) -> bool {
    (a - b).length() < tolerance
}

fn near_turn(a: Quat, b: Quat) -> bool {
    a.to_array().iter().zip(b.to_array()).all(|(x, y)| (x - y).abs() < 1e-5)
}

/// A quarter turn about z.
fn quarter() -> Quat {
    Quat::from_rotation_z(FRAC_PI_2)
}

/// The projectile `id`'s record, while it is an object.
fn projectile(w: &World, id: u32) -> Option<&Projectile> {
    w.projectile(id)
}

/// The events due, each with its receiver, its due time and the event, the queue emptied.
fn due(w: &mut World) -> Vec<(u32, i64, EventData)> {
    let mut found = Vec::new();
    while let Some((to, q)) = w.next_due_to() {
        found.push((to, q.at, q.event));
    }
    found
}

/// The position of an event's location `index` as a script reads it: GetEventLocation (0x00658470) of the event, which
/// answers the event's vector at the index.
fn script_location(e: EventData, index: i32) -> Vec3 {
    let mut w = World::default();
    let caller = w.module();
    let event = crate::scripting::delivery::functions(&mut w).event_value(e);
    let (answer, _) = cmd(&mut w, None, caller, GET_EVENT_LOCATION, &[event, I(index)]);
    match &answer[..] {
        [
            Value::Engine(Engine {
                kind: LOCATION,
                data: id,
            }),
        ] => match id.as_deref() {
            Some(EngineData::Location(l)) => l.position,
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

/// The attack impacts due, by (receiver, objects), the queue emptied.
fn impacts(w: &mut World) -> Vec<(u32, Vec<u32>)> {
    due(w)
        .into_iter()
        .filter(|(_, _, e)| e.kind == ATTACK_IMPACT)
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
    let id = rule(&mut w, None, |f| {
        crate::game::effects::projectiles::add_projectile(f.game.world, f.game.tables, 3, area, Vec3::ZERO, |p| {
            p.flight = Some(flight);
            p.point = at;
            p.target = target;
            p.event_target = receiver;
            p.owner = owner;
            p.phase = Phase::Flying;
        })
    })
    .0;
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
    let id = rule(&mut w, None, |f| {
        crate::game::effects::projectiles::add_projectile(f.game.world, f.game.tables, 3, area, Vec3::ZERO, |p| {
            p.flight = Some(flight);
            p.point = point;
            p.event_target = receiver;
            p.phase = Phase::Flying;
        })
    })
    .0;
    (w, id, receiver)
}

/// The segments the first step of an [`aimed_world`] flight asks the host's `RaycastObjectIds` for.
fn rays_asked(point: Vec3, speed: f32, width: f32) -> Vec<(Vec3, Vec3)> {
    let (mut w, _, _) = aimed_world(point, speed, width);
    launch(&mut w);
    let mut asked = Vec::new();
    frame_with(&mut w, 0.1, &mut |_, _, _| None, &mut |_, a, b, _| {
        asked.push((a, b));
        Vec::new()
    });
    asked
}

/// [`aimed_world`] along +x, launched and flown one clear step, then re-aimed across its path, so its next step runs
/// from (1, 0, 0) to (1, 1, 0); that step's sweep strikes one object: (world, projectile, the impact).
fn turning_strike() -> (World, u32, EventData) {
    let (mut w, id, _) = aimed_world(Vec3::new(20.0, 0.0, 0.0), 10.0, 0.0);
    launch(&mut w);
    clear_frame(&mut w);
    w.projectile_mut(id).unwrap().point = Vec3::new(1.0, 20.0, 0.0);
    struck_frame(&mut w, &[31]);
    let e = due(&mut w).remove(0).2;
    (w, id, e)
}

/// A world with an area, a creature in it as the event target, and a projectile at (1, 2, 3) of base item `base_item`,
/// which [`land`] brings to its arrival with no hit list: (world, projectile, event target, area).
fn impacting(base_item: i32) -> (World, u32, u32, u32) {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let receiver = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
    let id = rule(&mut w, None, |f| {
        crate::game::effects::projectiles::add_projectile(
            f.game.world,
            f.game.tables,
            3,
            area,
            Vec3::new(1.0, 2.0, 3.0),
            |p| {
                p.event_target = receiver;
                p.base_item = base_item;
            },
        )
    })
    .0;
    (w, id, receiver, area)
}

/// The projectile's arrival where it is, as its flight's end runs it (`Arrive` 0x007E90B0): the events it raised.
fn land(w: &mut World, id: u32) -> Vec<(u32, i64, EventData)> {
    let p = projectile(w, id).cloned().unwrap();
    rule(w, None, |f| {
        crate::game::effects::projectiles::arrive(&mut f.game, &mut NoLevel, id, p)
    });
    assert!(w.get(id).is_none(), "the object goes at its arrival");
    due(w)
}

/// A projectile of [`sweep_world`] (a script's, DynamicCollisions) flown two clear frames, whose next step's sweep
/// passes through `struck`: (world, projectile, receiver, the events it raised).
fn swept(struck: &[u32]) -> (World, u32, u32, Vec<(u32, i64, EventData)>) {
    let (mut w, id, receiver, _) = sweep_world(sweeping(false, true, 0.0), false);
    clear_frame(&mut w);
    clear_frame(&mut w);
    struck_frame(&mut w, struck);
    let found = due(&mut w);
    (w, id, receiver, found)
}

/// A straight flight of 10 m/s, swept against nothing.
const STRAIGHT: Flight = Flight {
    initial: 10.0,
    acceleration: 0.0,
    min: 10.0,
    top: 10.0,
    simulation: false,
    mass: 0.0,
    static_collisions: false,
    dynamic_collisions: false,
    length: 0.0,
    width: 0.0,
};

/// A script's projectile at the origin aimed at `point`, its impact to the hero, flying or held, after the manager's
/// first update at 0.1 s (a flying one is launched by it, nothing moving): (world, projectile, hero).
fn straight(point: Vec3, flying: bool) -> (World, u32, u32) {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let hero = w.hero();
    let id = w.add(ObjectType::Projectile, "", "", area, Vec3::ZERO);
    w.insert_part(
        id,
        Projectile {
            kind: 1,
            point,
            event_target: hero,
            phase: if flying { Phase::Flying } else { Phase::Held },
            flight: Some(STRAIGHT),
            flying: Flying::new(Vec3::ZERO),
            ..Default::default()
        },
    );
    clear_frame(&mut w);
    (w, id, hero)
}

fn set_flown(w: &mut World, id: u32, flown: f32) {
    w.projectile_mut(id).unwrap().flying.flown = flown;
}

/// Cells by (worksheet number, or the table's file where it is read by name; row; column in lower case).
#[derive(Default)]
struct Cells {
    ints: std::collections::HashMap<(String, i32, String), i32>,
    floats: std::collections::HashMap<(String, i32, String), f32>,
    texts: std::collections::HashMap<(String, i32, String), String>,
}

impl Cells {
    fn key(table: i32, file: &str, row: i32, column: &str) -> (String, i32, String) {
        let table = if file.is_empty() {
            table.to_string()
        } else {
            file.to_owned()
        };
        (table, row, column.to_ascii_lowercase())
    }

    fn int(mut self, table: &str, row: i32, column: &str, v: i32) -> Self {
        self.ints.insert((table.into(), row, column.to_ascii_lowercase()), v);
        self
    }

    fn float(mut self, table: &str, row: i32, column: &str, v: f32) -> Self {
        self.floats.insert((table.into(), row, column.to_ascii_lowercase()), v);
        self
    }

    fn text(mut self, table: &str, row: i32, column: &str, v: &str) -> Self {
        self.texts
            .insert((table.into(), row, column.to_ascii_lowercase()), v.into());
        self
    }
}

impl Data for Cells {
    fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
        self.ints.get(&Self::key(table, file, row, column)).copied()
    }

    fn m2da_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<f32> {
        self.floats.get(&Self::key(table, file, row, column)).copied()
    }

    fn m2da_string(&self, table: i32, column: &str, row: i32, file: &str) -> Option<String> {
        self.texts.get(&Self::key(table, file, row, column)).cloned()
    }
}

/// Fixture: a prj_base row, its sound material, a chest's material type and the sound material that turns into, and a
/// placeable's appearance.
const ARRIVING_ROW: i32 = 4;
const SOUND_MATERIAL: i32 = 21;
const CHEST_MATERIAL: i32 = 5;
const CHAIN: i32 = 12;
const CRATE: i32 = 40;

/// The sound tables of the fixture, and prj_base's row with the `timeout` and the `material` given.
fn arriving(timeout: Option<f32>, material: Option<i32>) -> Cells {
    let prj = PROJECTILES_TABLE.to_string();
    let mut t = Cells::default()
        .int("materialtypes", CHEST_MATERIAL, "Sound_MatType", CHAIN)
        .text("sound_item_materials", CHAIN, "Label", "Armor-Chain")
        .text("sound_item_materials", SOUND_MATERIAL, "Label", "Arrow")
        .text("sound_weapon_hits", SOUND_MATERIAL, "Armor-Chain", "hits/arrow/chain")
        .text("sound_weapon_hits", SOUND_MATERIAL, "Unknown", "hits/arrow/unknown")
        .text("placeable_types", CRATE, "Arrow", "crate/arrow");
    if let Some(timeout) = timeout {
        t = t.float(&prj, ARRIVING_ROW, "ImpactTimeout", timeout);
    }
    if let Some(material) = material {
        t = t.int(&prj, ARRIVING_ROW, "SoundMatType", material);
    }
    t
}

/// A world with a creature in chain, a placeable of the fixture's appearance and a waypoint, in one area: (world,
/// creature, placeable, waypoint).
fn ended_on() -> (World, u32, u32, u32) {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let creature = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
    w.creature_data_mut(creature).slot_looks.material[0] = CHEST_MATERIAL;
    let placeable = w.add(ObjectType::Placeable, "p", "", area, Vec3::ZERO);
    w.model_state_mut(placeable).unwrap().appearance = CRATE;
    let waypoint = w.add(ObjectType::Waypoint, "w", "", area, Vec3::ZERO);
    (w, creature, placeable, waypoint)
}

/// A location as a script holds it, in `area` at `at`.
fn location(area: u32, at: Vec3) -> Value {
    crate::game::commands::script_commands::location_value(crate::game::commands::Location {
        area,
        position: at,
        facing: 0.0,
        orientation: None,
    })
}

/// A world with an area and a creature in it, the caller of SetIndividualImpactAOEEvent: (world, area, caller).
fn impact_caller() -> (World, u32, u32) {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let me = w.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
    (w, area, me)
}

// The script commands.

/// When a script fires a projectile of type 0, the effect commands shall immediately push OBJECT_INVALID and make no
/// projectile. [FireProjectile/FireHomingProjectile 0x00661C70: 0x00661D72; CProjectile::LoadModel 0x007E7390,
/// 0x007E73D9]
#[test]
fn a_projectile_of_type_0_is_none() {
    let (mut w, me, them) = firing_world();
    let (a, _) = fired(&mut w, me, fire_projectile_ops(0, Vec3::ZERO, ONES, 9, 1, me));
    let (b, _) = fired(&mut w, me, fire_homing_ops(0, Vec3::ZERO, them, 9, me));
    let c = fire_model_row(&mut w, 0);
    for (case, id) in [
        ("FireProjectile", a),
        ("FireHomingProjectile", b),
        ("row 0 with its models at hand", c),
    ] {
        assert_eq!(id, OBJECT_INVALID, "{case}");
    }
    let none = w.ids().into_iter().all(|id| kind_of(&w, id) != ObjectType::Projectile);
    assert!(none, "no projectile made");
}

/// When a script calls FireProjectile, the effect commands shall immediately push a new projectile holding its six
/// arguments as popped, the wide angle as any non-zero, and no target object. [0x00661C70 case 0xC1:
/// 0x00661C8D..0x00661D65, 0x00661D9D..0x00661DE3 (SETNZ 0x00661DD6), 0x00661CFC, 0x00661E33]
#[test]
fn fire_projectile_holds_its_arguments() {
    struct Case {
        case: &'static str,
        wide: i32,
        held: bool,
    }
    #[rustfmt::skip]
    const CASES: [Case; 4] = [
        Case { case: "one is wide", wide: 1, held: true },
        Case { case: "two is wide", wide: 2, held: true },
        Case { case: "a negative is wide", wide: -1, held: true },
        Case { case: "zero is narrow", wide: 0, held: false },
    ];
    for Case { case, wide, held } in CASES {
        let (mut w, me, them) = firing_world();
        let source = Vec3::new(1.0, 2.0, 3.0);
        let point = Vec3::new(4.0, 5.0, 6.0);
        let (id, p) = fired(&mut w, me, fire_projectile_ops(7, source, point, 9, wide, them));
        let p = p.expect(case);
        assert_eq!(
            cmd(&mut w, None, me, GET_OBJECT_TYPE, &[O(id)]).0,
            [I(OBJECT_TYPE_PROJECTILE)],
            "{case}"
        );
        assert_eq!((p.kind, p.flying.at, p.point), (7, source, point), "{case}");
        assert_eq!((p.crust, p.wide_angle, p.event_target), (9, held, them), "{case}");
        assert_eq!((p.target, position_of(&w, id)), (OBJECT_INVALID, source), "{case}");
    }
}

/// When a script calls FireHomingProjectile, the effect commands shall immediately push a new projectile holding its
/// five arguments as popped, the target unchecked, the point (0, 0, 0), and no wide angle. [0x00661C70 case 0x172:
/// 0x00661D0D, 0x00661CC6..0x00661CD9, 0x00661D38, 0x00661DC1]
#[test]
fn fire_homing_projectile_holds_its_arguments() {
    let (mut w, me, them) = firing_world();
    // (case, target given)
    for (case, target) in [("a creature", them), ("an id of no object", 12345)] {
        let source = Vec3::new(1.0, 2.0, 3.0);
        let (id, p) = fired(&mut w, me, fire_homing_ops(8, source, target, 11, me));
        let p = p.expect(case);
        assert_eq!(
            (p.kind, p.flying.at, position_of(&w, id)),
            (8, source, source),
            "{case}"
        );
        assert_eq!((p.target, p.point), (target, Vec3::ZERO), "{case}");
        assert_eq!((p.crust, p.wide_angle, p.event_target), (11, false, me), "{case}");
    }
}

/// When a script fires a projectile, the projectile shall immediately be flying from its source, with no owner.
/// [0x00661C70: 0x00661E22; AttachToHoldNode 0x007E6F70: 0x007E6FB2, 0x007E705D, 0x007E70C0]
#[test]
fn a_scripts_projectile_flies_from_its_making() {
    let (mut w, me, them) = firing_world();
    let source = Vec3::new(1.0, 2.0, 0.5);
    let point = Vec3::new(6.0, 2.0, 0.5);
    let shots = [
        (
            "FireProjectile",
            fire_projectile_ops(3, source, point, 1043, 0, OBJECT_INVALID),
        ),
        (
            "FireHomingProjectile",
            fire_homing_ops(3, source, them, 1043, OBJECT_INVALID),
        ),
    ];
    for (case, ops) in shots {
        let (id, p) = fired(&mut w, me, ops);
        let p = p.expect(case);
        assert_eq!(position_of(&w, id), source, "{case}");
        assert_eq!(
            (p.owner, p.crust, p.phase),
            (OBJECT_INVALID, 1043, Phase::Flying),
            "{case}"
        );
        assert!(p.in_flight(), "{case}");
    }
}

// Its making.

/// When a maker makes a projectile, the projectile manager shall immediately hold it at the source with the maker's row
/// and writes, and no owner, target or event target the maker leaves unwritten. [CProjectile 0x007E8410: 0x007E8516,
/// 0x007E84A6..0x007E84B9, 0x007E8574..0x007E8580; CProjectile::New 0x00679670]
#[test]
fn a_made_projectile_has_its_makers_row_source_and_writes() {
    let mut w = World::default();
    let source = Vec3::new(1.0, 2.0, 3.0);
    let bare = rule(&mut w, None, |f| {
        crate::game::effects::projectiles::add_projectile(
            f.game.world,
            f.game.tables,
            7,
            OBJECT_INVALID,
            source,
            |_| {},
        )
    })
    .0;
    let written = rule(&mut w, None, |f| {
        crate::game::effects::projectiles::add_projectile(
            f.game.world,
            f.game.tables,
            3,
            OBJECT_INVALID,
            Vec3::ZERO,
            |p| {
                p.owner = 9;
                p.crust = 2;
            },
        )
    })
    .0;
    let p = projectile(&w, bare).unwrap();
    assert_eq!(
        (position_of(&w, bare), p.kind),
        (source, 7),
        "the maker's row and source"
    );
    let unwritten = (p.owner, p.target, p.event_target, p.crust);
    assert_eq!(
        unwritten,
        (OBJECT_INVALID, OBJECT_INVALID, OBJECT_INVALID, 0),
        "the constructor's"
    );
    let p = projectile(&w, written).unwrap();
    assert_eq!(
        (p.owner, p.crust, p.target),
        (9, 2, OBJECT_INVALID),
        "the maker's writes stand over them"
    );
}

/// What makes the projectile of [`a_projectile_is_in_the_area_given_or_the_controlled_creatures`].
#[derive(Clone, Copy)]
enum Maker {
    /// A maker giving the area of that index, or none.
    Given(Option<usize>),
    /// FireProjectile.
    Script,
    /// FireHomingProjectile at a creature in the first area.
    Homing,
}

/// When a projectile is made, the projectile manager shall immediately put it in the area given, else in the controlled
/// creature's area, else in no area. [CProjectile::Start 0x007E8700: 0x007E8711..0x007E8728; 0x00661C70: 0x00661E18]
#[test]
fn a_projectile_is_in_the_area_given_or_the_controlled_creatures() {
    struct Case {
        case: &'static str,
        hero_in: Option<usize>,
        controlled: bool,
        maker: Maker,
        expect: Option<usize>,
    }
    #[rustfmt::skip]
    let cases = [
        Case { case: "the area given, not the controlled creature's", hero_in: Some(1), controlled: true, maker: Maker::Given(Some(0)), expect: Some(0) },
        Case { case: "none given: the controlled creature's", hero_in: Some(1), controlled: true, maker: Maker::Given(None), expect: Some(1) },
        Case { case: "a script's: the controlled creature's", hero_in: Some(1), controlled: true, maker: Maker::Script, expect: Some(1) },
        Case { case: "a homing one's: not its target's or caller's", hero_in: Some(1), controlled: true, maker: Maker::Homing, expect: Some(1) },
        Case { case: "the controlled creature in no area", hero_in: None, controlled: true, maker: Maker::Given(None), expect: None },
        Case { case: "nobody controlled", hero_in: Some(1), controlled: false, maker: Maker::Given(None), expect: None },
    ];
    for Case {
        case,
        hero_in,
        controlled,
        maker,
        expect,
    } in cases
    {
        let (mut w, areas) = start_world(hero_in);
        if !controlled {
            w.party_state_mut().selection.put(&[]);
        }
        let me = w.add(ObjectType::Placeable, "catapult", "c", areas[0], Vec3::ZERO);
        let them = w.add(ObjectType::Creature, "t", "t", areas[0], Vec3::ZERO);
        let id = match maker {
            Maker::Given(area) => {
                let area = area.map_or(OBJECT_INVALID, |i| areas[i]);
                rule(&mut w, None, |f| {
                    crate::game::effects::projectiles::add_projectile(
                        f.game.world,
                        f.game.tables,
                        5,
                        area,
                        Vec3::ZERO,
                        |_| {},
                    )
                })
                .0
            }
            Maker::Script => fired(&mut w, me, fire_projectile_ops(7, Vec3::ZERO, ONES, 0, 0, me)).0,
            Maker::Homing => fired(&mut w, me, fire_homing_ops(7, Vec3::ZERO, them, 0, me)).0,
        };
        assert_eq!(area_of(&w, id), expect.map_or(OBJECT_INVALID, |i| areas[i]), "{case}");
    }
}

/// When a projectile is made in an area, the projectile manager shall never put it on that area's object lists.
/// [CProjectile::Start 0x007E8700: 0x007E8728 writes the id alone; CCArea::AddObject 0x0068BF90 not called]
#[test]
fn a_projectile_is_on_no_areas_object_list() {
    let (mut w, [_, b]) = start_world(Some(1));
    let hero = w.hero();
    let chest = w.add(ObjectType::Placeable, "chest", "chest", b, Vec3::new(1.0, 0.0, 0.0));
    let given = rule(&mut w, None, |f| {
        crate::game::effects::projectiles::add_projectile(
            f.game.world,
            f.game.tables,
            5,
            b,
            Vec3::new(0.5, 0.0, 0.0),
            |_| {},
        )
    })
    .0;
    let taken = rule(&mut w, None, |f| {
        crate::game::effects::projectiles::add_projectile(
            f.game.world,
            f.game.tables,
            5,
            OBJECT_INVALID,
            Vec3::new(2.0, 0.0, 0.0),
            |_| {},
        )
    })
    .0;
    assert_eq!((area_of(&w, given), area_of(&w, taken)), (b, b));
    assert_eq!(w.objects_by_x(b), [hero, chest]);
}

/// When a projectile's row model loads, the projectile shall immediately fly with the model box's length and width.
/// [CProjectile::LoadModel 0x007E7390: 0x007E7494, 0x007E7610, 0x007E7633]
#[test]
fn a_loaded_model_gives_the_flight_its_length_and_width() {
    let mut w = World::default();
    let id = fire_model_row(&mut w, MEASURED_ROW);
    let p = projectile(&w, id).unwrap();
    assert!(p.in_flight());
    let flight = p.flight.as_ref().unwrap();
    assert_eq!((flight.length, flight.width), (0.9, 0.2));
}

/// If a projectile's row model does not load, then the projectile shall immediately be neither flying nor drawn, its
/// length and width 0. [LoadModel 0x007E7390: 0x007E746D; MarkForRemoval 0x007E6850 (+0x444 = 2)]
#[test]
fn a_projectile_whose_model_fails_is_not_flying() {
    let mut w = World::default();
    let broken = fire_model_row(&mut w, BROKEN_ROW);
    let good = fire_model_row(&mut w, MEASURED_ROW);
    let p = projectile(&w, broken).unwrap();
    assert!(!p.in_flight());
    assert!(drawn_projectile(&w, broken, None).is_none());
    let flight = p.flight.as_ref().unwrap();
    assert_eq!((flight.length, flight.width), (0.0, 0.0));
    assert!(
        drawn_projectile(&w, good, None).is_some(),
        "a loaded one, fired alike, is drawn"
    );
}

/// If a projectile's model does not load, then the projectile manager shall remove it at the first update of a frame
/// with game time and no pause, with no impact. [ClientAIMaster::Update 0x0064A2D0: 0x0064A314, 0x0064A4D2..0x0064A4DB;
/// CProjectileManager::Update 0x00679D20]
#[test]
fn a_projectile_whose_model_fails_goes_at_the_first_update_with_game_time() {
    let (mut w, broken, _) = fired_by_placeable(|f, me| {
        crate::game::effects::projectiles::fire_projectile(
            f.game.world,
            f.game.tables,
            BROKEN_ROW,
            Vec3::ZERO,
            Vec3::new(0.0, 1.0, 0.0),
            OBJECT_INVALID,
            0,
            false,
            me,
        )
    });
    // The host's frames: the first of no game time, the second paused, the third with time.
    let mut step = 0;
    let trace = Trace::run(
        &mut w,
        |w| {
            let mut seen: Vec<&str> = due(w).iter().map(|_| "an event").collect();
            if w.get(broken).is_none() {
                seen.push("gone");
            }
            seen
        },
        |_| {},
        3,
        |w| {
            step += 1;
            let secs: f32 = if step == 1 { 0.0 } else { 0.05 };
            w.set_paused(step == 2);
            w.clock_mut().now += f64::from(secs);
            if w.projectile_update_secs(secs).is_some() {
                fly_projectiles(w, &mut |_, _, _| None, &mut |_, _, _, _| Vec::new());
            }
        },
    );
    trace.within_updates(3, 3, &"gone");
    trace.never(&"an event");
}

// Drawing.

/// When the host asks what to draw, the projectile manager shall answer a flying projectile in no area under any area
/// shown, one in an area only while it is shown, and never a held one. [AddModelToArea 0x007E69B0 from Start
/// 0x007E8731]
#[test]
fn a_flying_projectile_is_drawn_in_its_area_or_in_none() {
    const ROW: i32 = 5;
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let other = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let me = w.add(ObjectType::Placeable, "catapult", "c", area, Vec3::ZERO);
    let to = Vec3::new(0.0, 1.0, 0.0);
    let scripts = rule(&mut w, None, |f| {
        crate::game::effects::projectiles::fire_projectile(
            f.game.world,
            f.game.tables,
            ROW,
            Vec3::ZERO,
            to,
            OBJECT_INVALID,
            0,
            false,
            me,
        )
    })
    .0;
    let placeables = rule(&mut w, None, |f| {
        crate::game::effects::projectiles::add_projectile(f.game.world, f.game.tables, ROW, area, Vec3::ZERO, |p| {
            p.phase = Phase::Flying
        })
    })
    .0;
    let held = rule(&mut w, None, |f| {
        crate::game::effects::projectiles::add_projectile(f.game.world, f.game.tables, ROW, area, Vec3::ZERO, |_| {})
    })
    .0;
    struct Case {
        case: &'static str,
        id: u32,
        shown: Option<u32>,
        drawn: bool,
    }
    #[rustfmt::skip]
    let cases: [Case; 7] = [
        Case { case: "a script's in no area, none shown", id: scripts, shown: None, drawn: true },
        Case { case: "a script's in no area, one shown", id: scripts, shown: Some(area), drawn: true },
        Case { case: "a script's in no area, another shown", id: scripts, shown: Some(other), drawn: true },
        Case { case: "one in its area shown", id: placeables, shown: Some(area), drawn: true },
        Case { case: "one in an area not shown", id: placeables, shown: Some(other), drawn: false },
        Case { case: "one held until its launch", id: held, shown: Some(area), drawn: false },
        Case { case: "an object that is no projectile", id: me, shown: Some(area), drawn: false },
    ];
    for Case { case, id, shown, drawn } in cases {
        assert_eq!(drawn_projectile(&w, id, shown).is_some(), drawn, "{case}");
    }
}

// The flight.

/// When the projectile manager updates, the projectile manager shall never move, launch or land a held projectile.
/// [CProjectile::Update 0x007E9630: the jump table at 0x007E9659]
#[test]
fn a_held_projectile_is_not_flown() {
    let (mut w, id, _) = straight(Vec3::new(0.6, 0.0, 0.0), false);
    for _ in 0..3 {
        clear_frame(&mut w);
    }
    let p = projectile(&w, id).unwrap();
    assert!(!p.flying.launched() && p.phase == Phase::Held);
    assert_eq!((p.flying.at, position_of(&w, id)), (Vec3::ZERO, Vec3::ZERO));
    assert!(impacts(&mut w).is_empty());
}

/// If a projectile has flown over 1000 m, then the projectile manager shall end it at its next update, before it flies,
/// with no impact. [CProjectile::Update 0x007E9630: 0x007E9641 (strict), BeginCessation 0x007E6B40; UpdateFlying
/// 0x007E9170 tests no distance]
#[test]
fn a_projectile_flown_over_1000_m_ends_with_no_impact() {
    struct Case {
        case: &'static str,
        flown: f32,
        x: f32,
        gone: bool,
        landed: usize,
        gone_after: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { case: "over: ended though the step would land it", flown: LONGEST_FLIGHT + 0.5, x: 0.6, gone: true, landed: 0, gone_after: true },
        Case { case: "exactly 1000 m: the step lands it", flown: LONGEST_FLIGHT, x: 0.6, gone: true, landed: 1, gone_after: true },
        Case { case: "exactly 1000 m flies its step, then ends", flown: LONGEST_FLIGHT, x: 5.0, gone: false, landed: 0, gone_after: true },
        Case { case: "the step past 1000 m lands it", flown: LONGEST_FLIGHT - 0.1, x: 0.6, gone: true, landed: 1, gone_after: true },
        Case { case: "the step past 1000 m is flown, then ends", flown: LONGEST_FLIGHT - 0.5, x: 100.0, gone: false, landed: 0, gone_after: true },
    ];
    for Case {
        case,
        flown,
        x,
        gone,
        landed,
        gone_after,
    } in cases
    {
        let (mut w, id, hero) = straight(Vec3::new(x, 0.0, 0.0), true);
        set_flown(&mut w, id, flown);
        clear_frame(&mut w);
        assert_eq!(w.get(id).is_none(), gone, "{case}");
        if !gone {
            let at = projectile(&w, id).unwrap().flying.at;
            assert!(near(at, Vec3::new(1.0, 0.0, 0.0)), "{case}: a whole step, {at:?}");
        }
        assert_eq!(
            impacts(&mut w).iter().filter(|(to, _)| *to == hero).count(),
            landed,
            "{case}"
        );
        clear_frame(&mut w);
        assert_eq!(w.get(id).is_none(), gone_after, "{case}: the next update");
        assert!(impacts(&mut w).is_empty(), "{case}: no impact at the next update");
    }
}

/// When a shooting placeable's loaded projectile is launched, the projectile shall leave from the placeable's crust hook 2
/// with that node's turn, the constructor's hook no placeable load writes; a creature's attack holds its arrow at `Prop01`
/// (hook 0). [CProjectile::CProjectile 0x007E8410: `mov [esi+0x4b4], 2` at 0x007E8540; CCPlaceable::OnAnimEventProjectileLoad
/// 0x00751410 writes no +0x4B4; GetCasterHoldNode 0x007E6DA0; Launch 0x007E80E0]
#[test]
fn a_placeables_projectile_leaves_from_its_crust_hook_2() {
    use crate::game::effects::projectiles::{caster_hold_node, launch_projectile};
    /// Fixture: the ballista's hook 2 node and its turn, and a hook 1 elsewhere.
    const HOOK_2: Vec3 = Vec3::new(1.0, -2.0, 1.15);
    const HOOK_1: Vec3 = Vec3::new(0.0, 0.0, 2.0);
    assert_eq!(Projectile::default().caster_hook, 2);
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let ballista = w.add(ObjectType::Placeable, "ballista", "b", area, Vec3::ZERO);
    {
        let posed = &mut w.model_state_mut(ballista).unwrap().posed;
        posed.crust_nodes = vec![(1, HOOK_1), (2, HOOK_2)];
        posed.crust_turns = vec![Quat::IDENTITY, quarter()];
    }
    let id = rule(&mut w, None, |f| {
        crate::game::effects::projectiles::add_projectile(f.game.world, f.game.tables, 7, area, Vec3::ZERO, |p| {
            p.owner = ballista;
        })
    })
    .0;
    assert_eq!(caster_hold_node(&w, ballista, 2), Some((HOOK_2, quarter())));
    rule(&mut w, None, |f| launch_projectile(&mut f.game, id));
    let p = projectile(&w, id).unwrap();
    assert_eq!(
        p.flying,
        Flying::released_from(HOOK_2, quarter(), 0.0),
        "the hook's place and turn"
    );
    assert!(near(position_of(&w, id), HOOK_2));
    assert_eq!(p.phase, Phase::Flying);
}

/// While a projectile is held its weapon trails shall be off, in flight on, from its arrival off; and a projectile with a
/// crust effect shall never trail. [CProjectile::SetWeaponTrailsActive 0x007E7FC0: nothing where the effect handle +0x484
/// is set (0x007E7FE2); Start 0x007E8700 pushes 0 (0x007E879B), Launch 0x007E80E0 1, Arrive 0x007E90B0 0]
#[test]
fn a_projectile_trails_in_flight_unless_it_carries_a_crust() {
    use crate::game::effects::projectiles::weapon_trails_on;
    /// Fixture: a crust effect row.
    const CRUST: i32 = 1043;
    assert!(!weapon_trails_on(false, false, 0), "held");
    assert!(weapon_trails_on(true, false, 0), "in flight");
    assert!(!weapon_trails_on(true, true, 0), "arrived");
    assert!(!weapon_trails_on(true, false, CRUST), "a crust: never");
}

/// When the projectiles are cleared (a cut's start, the light loading's reset, an area's destruction), the projectile
/// manager shall remove every projectile, held or flying, with no impact then or at any later update, and tell the host to
/// drop every drawing of one. [`ClearProjectiles` 0x00442940 = `RemoveAllProjectiles` 0x006799A0: `RemoveProjectile`
/// 0x00679B90 on each active id; called from `CutscenePlayer::Update` 0x007E3D30, `ResetWorldForLoad` 0x006C5E40 and
/// `CCArea::DestroyContents` 0x00684760]
#[test]
fn cleared_projectiles_go_with_no_impact() {
    use crate::game::combat::projectile_manager::{ProjectilesCleared, clear_projectiles};
    let (mut w, flying, _) = straight(Vec3::new(0.6, 0.0, 0.0), true);
    let area = w.place(flying).unwrap().area;
    let held = w.add(ObjectType::Projectile, "", "", area, Vec3::ZERO);
    w.insert_part(held, Projectile::default());
    clear_projectiles(&mut w);
    assert!(w.get(flying).is_none() && w.get(held).is_none(), "held and flying go");
    assert_eq!(w.told::<ProjectilesCleared>(), [ProjectilesCleared]);
    clear_frame(&mut w);
    assert!(impacts(&mut w).is_empty(), "no impact lands");
}

/// When a projectile's attack impact has a result other than 0, 3 and 5, the projectile shall queue the on-hit events its
/// load built, to the impact's receiver, after the ATTACK_IMPACT, and then hold none: a sweep's impact sends them, the
/// arrival's after it sends none; with a result of 0, 3 or 5 it sends none and keeps them. [CProjectile::RaiseAttackImpact
/// 0x007E87C0: the test of the result, the walk over +0x4F8 queued by `AddEventDeltaTime(0, 0, receiver, receiver, 10,
/// ..)`, the list cleared]
#[test]
fn a_shots_on_hit_events_go_to_the_receiver_once() {
    /// Fixture: an on-hit event of the load's, as `BuildOnHitEvents` makes it.
    const ON_HIT: i32 = crate::scripting::event_types::item_onhit::KIND;
    for (case, result, sent) in [
        ("a hit", 1, true),
        ("none", 0, false),
        ("a miss", 3, false),
        ("blocked", 5, false),
    ] {
        let (mut w, id, receiver, _) = impacting(0);
        {
            let p = w.projectile_mut(id).unwrap();
            p.record.result = result;
            p.on_hit = vec![EventData::new(ON_HIT)];
        }
        let raised: Vec<(u32, i32)> = land(&mut w, id).into_iter().map(|(to, _, e)| (to, e.kind)).collect();
        let want: &[(u32, i32)] = if sent {
            &[(receiver, ATTACK_IMPACT), (receiver, ON_HIT)]
        } else {
            &[(receiver, ATTACK_IMPACT)]
        };
        assert_eq!(raised, want, "{case}");
    }
    let (mut w, id, receiver, _) = sweep_world(sweeping(false, true, 0.0), false);
    {
        let p = w.projectile_mut(id).unwrap();
        p.record.result = 1;
        p.on_hit = vec![EventData::new(ON_HIT)];
    }
    clear_frame(&mut w);
    clear_frame(&mut w);
    struck_frame(&mut w, &[77]);
    let sent = |w: &mut World| {
        due(w)
            .into_iter()
            .filter(|(to, _, e)| *to == receiver && e.kind == ON_HIT)
            .count()
    };
    assert_eq!(sent(&mut w), 1, "the sweep's impact sends them");
    assert!(projectile(&w, id).unwrap().on_hit.is_empty(), "and the list is emptied");
}

/// When a script fires a straight projectile 20 m at 10 m/s, the projectile manager shall raise its ATTACK_IMPACT (29)
/// at the 41st update of 50 ms: the launch's update moves nothing, and forty steps of 0.5 m bring it the 20 m. [the
/// launch 0x007E80E0 moves nothing; Arrive 0x007E90B0]
#[test]
fn a_scripts_projectile_lands_when_its_flight_reaches_the_point() {
    let (mut w, _, me) = fired_by_placeable(|_, _| OBJECT_INVALID);
    let mut p = OBJECT_INVALID;
    let trace = Trace::run(
        &mut w,
        |w| due(w).into_iter().map(|(to, _, e)| (to, e.kind, e.creator)).collect(),
        |w| {
            let to = Vec3::new(0.0, 20.0, 0.0);
            p = rule(w, Some(&Projectiles), |f| {
                crate::game::effects::projectiles::fire_projectile(
                    f.game.world,
                    f.game.tables,
                    3,
                    Vec3::ZERO,
                    to,
                    OBJECT_INVALID,
                    0,
                    false,
                    me,
                )
            })
            .0;
        },
        42,
        |w| clear_frame_of(w, FRAME),
    );
    trace.within_updates(41, 41, &(me, ATTACK_IMPACT, p));
    assert_eq!(trace.count(&(me, ATTACK_IMPACT, p)), 1);
    assert!(w.get(p).is_none(), "the object goes at its arrival");
}

/// When a homing projectile arrives, the projectile shall raise its impact where its target stands. [UpdateFlying reads
/// the destination each update, 0x007E7120]
#[test]
fn a_homing_projectile_lands_on_its_target() {
    let (mut w, me, target) = firing_world();
    let (h, p) = fired(&mut w, me, fire_homing_ops(3, Vec3::ZERO, target, 0, me));
    assert_eq!(p.unwrap().target, target);
    frames_to(&mut w, 10.0);
    let found = due(&mut w);
    let [(to, _, e)] = &found[..] else { panic!("{found:?}") };
    assert_eq!((*to, e.kind, e.creator), (me, ATTACK_IMPACT, h));
    assert_eq!(
        e.data.get(crate::scripting::event_types::attack_impact::AT),
        position_of(&w, target)
    );
}

/// When a ballistic projectile is fired, the projectile shall land on its point, or, too slow to reach it, be removed
/// at its launch with no impact. [the launch 0x007E80E0; DAOLib dev/EFFECTS.md, "Flight integration"]
#[test]
fn a_ballistic_projectile_lands_on_its_point_or_is_removed_at_its_launch() {
    // (case, prj_base row: 5 at 40 m/s, 6 at 10 m/s with 10.2 m of range, lands)
    for (case, row, lands) in [("reaches its point", 5, true), ("too slow for its point", 6, false)] {
        let (mut w, shot, _) = fired_by_placeable(|f, me| {
            crate::game::effects::projectiles::fire_projectile(
                f.game.world,
                f.game.tables,
                row,
                Vec3::ZERO,
                Vec3::new(0.0, 20.0, 0.0),
                OBJECT_INVALID,
                0,
                false,
                me,
            )
        });
        frames_to(&mut w, if lands { 10.0 } else { FRAME });
        let found = due(&mut w);
        assert!(w.get(shot).is_none(), "{case}: gone");
        if lands {
            let [(_, _, e)] = &found[..] else {
                panic!("{case}: {found:?}")
            };
            assert_eq!((e.kind, e.creator), (ATTACK_IMPACT, shot), "{case}");
            assert!(
                near_by(
                    e.data.get(crate::scripting::event_types::attack_impact::AT),
                    Vec3::new(0.0, 20.0, 0.0),
                    1e-3
                ),
                "{case}: {e:?}"
            );
        } else {
            assert!(found.is_empty(), "{case}: no impact");
        }
    }
}

/// When a script has set a projectile's impact event, the projectile shall raise that event at its arrival in place of
/// ATTACK_IMPACT, from itself. [SetProjectileImpactEvent; CProjectile::RaiseImpact 0x007E89F0, 0x007E71C0]
#[test]
fn a_projectiles_own_impact_event_is_raised_in_place_of_the_attack_impact() {
    let (mut w, p, me) = fired_by_placeable(|f, me| {
        crate::game::effects::projectiles::fire_projectile(
            f.game.world,
            f.game.tables,
            3,
            Vec3::ZERO,
            Vec3::new(0.0, 20.0, 0.0),
            OBJECT_INVALID,
            0,
            false,
            me,
        )
    });
    let custom = cmd(&mut w, None, me, EVENT_COMMAND, &[I(1234)]).0;
    cmd(
        &mut w,
        None,
        me,
        SET_PROJECTILE_IMPACT_EVENT,
        &[O(p), custom[0].clone()],
    );
    frames_to(&mut w, 5.0);
    let found = due(&mut w);
    let [(to, _, e)] = &found[..] else { panic!("{found:?}") };
    assert_eq!((*to, e.kind, e.creator), (me, 1234, p));
}

// The impact.

/// When a projectile lands or its sweep strikes, the projectile shall immediately queue ATTACK_IMPACT (29), from
/// itself, to its event target alone, due at that time. [RaiseAttackImpact 0x007E87C0: 0x007E8829, 0x007E8830,
/// 0x007E8935, 0x007E8940..0x007E894C]
#[test]
fn the_impact_is_queued_from_the_projectile_to_its_event_target_due_now() {
    let (mut w, id, receiver, _) = impacting(7);
    w.clock_mut().now = 5.0;
    let landed = w.world_ms();
    let landing = land(&mut w, id);
    let (sw, sid, sreceiver, sweep) = swept(&[40, 41]);
    struct Case {
        case: &'static str,
        found: Vec<(u32, i64, EventData)>,
        p: u32,
        to: u32,
        at: i64,
    }
    #[rustfmt::skip]
    let cases: [Case; 2] = [
        Case { case: "a landing", found: landing, p: id, to: receiver, at: landed },
        Case { case: "a sweep", found: sweep, p: sid, to: sreceiver, at: sw.world_ms() },
    ];
    for Case { case, found, p, to, at } in cases {
        let sent: Vec<(u32, i64, i32, u32)> = found.iter().map(|(t, a, e)| (*t, *a, e.kind, e.creator)).collect();
        assert_eq!(sent, [(to, at, ATTACK_IMPACT, p)], "{case}");
    }
}

/// While the world is held, the projectile shall keep its impact queued until the world is released. [RaiseAttackImpact
/// 0x007E87C0: AIMaster::AddEventDeltaTime 0x0064ACE0 at 0x007E8935, 0x007E89A7]
#[test]
fn the_impact_waits_while_the_world_is_held() {
    let (mut w, _, receiver) = aimed_world(Vec3::new(20.0, 0.0, 0.0), 10.0, 0.0);
    launch(&mut w);
    w.set_held(true);
    struck_frame(&mut w, &[31]);
    assert!(w.next_due_to().is_none(), "held: the impact waits");
    w.set_held(false);
    assert_eq!(
        w.next_due_to().map(|(to, q)| (to, q.event.kind)),
        Some((receiver, ATTACK_IMPACT))
    );
}

/// If a projectile's event target is no object, then the projectile shall never raise its impact. [RaiseImpact
/// 0x007E89F0: GetObjectById 0x007E8A16, the JZ at 0x007E8A1F]
#[test]
fn no_impact_is_raised_without_an_event_target() {
    let (mut w, id, receiver, _) = impacting(0);
    w.destroy(receiver);
    assert!(land(&mut w, id).is_empty(), "a landing");
    let (mut w, _, receiver, _) = sweep_world(sweeping(false, true, 0.0), false);
    w.destroy(receiver);
    clear_frame(&mut w);
    struck_frame(&mut w, &[40]);
    assert!(due(&mut w).is_empty(), "a sweep");
    let (mut w, _, _) = fired_by_placeable(|f, _| {
        crate::game::effects::projectiles::fire_projectile(
            f.game.world,
            f.game.tables,
            3,
            Vec3::ZERO,
            Vec3::new(0.0, 20.0, 0.0),
            OBJECT_INVALID,
            0,
            false,
            OBJECT_INVALID,
        )
    });
    frames_to(&mut w, 10.0);
    assert!(due(&mut w).is_empty(), "a script's fired with none");
}

/// When a projectile raises ATTACK_IMPACT, the projectile shall immediately give it as its ints the attack record's
/// born 0 and -1, then the projectile's base item. [RaiseAttackImpact 0x007E87C0: 0x007E8848..0x007E886C; the record's
/// birth 0x00697258..0x00697264]
#[test]
fn the_impacts_ints_are_the_records_and_the_base_item() {
    use crate::game::data_arrays::Int;
    use crate::scripting::event_types::attack_impact::{BASE_ITEM, EFFECT, RESULT};
    let (mut w, id, _, _) = impacting(7);
    let a = land(&mut w, id).remove(0).2;
    let (mut w, id, _, _) = impacting(0);
    let b = land(&mut w, id).remove(0).2;
    let c = swept(&[40]).3.remove(0).2;
    struct Case {
        case: &'static str,
        event: EventData,
        expect: [i32; 3],
        named: [(Int, i32); 3],
    }
    #[rustfmt::skip]
    let cases: [Case; 3] = [
        Case { case: "base item 7", event: a, expect: [0, -1, 7], named: [(RESULT, 0), (EFFECT, -1), (BASE_ITEM, 7)] },
        Case { case: "base item 0", event: b, expect: [0, -1, 0], named: [(RESULT, 0), (EFFECT, -1), (BASE_ITEM, 0)] },
        Case { case: "a sweep's", event: c, expect: [0, -1, 0], named: [(RESULT, 0), (EFFECT, -1), (BASE_ITEM, 0)] },
    ];
    for Case {
        case,
        event,
        expect,
        named,
    } in cases
    {
        assert_eq!(event.data.ints(), expect, "{case}");
        for (slot, value) in named {
            assert_eq!(event.data.get(slot), value, "{case}: {slot:?}");
        }
    }
}

/// When a projectile raises ATTACK_IMPACT, the projectile shall immediately give it as its objects the event target,
/// then the hit list in order, or with no hit list the attack record's target (born -1). [RaiseAttackImpact 0x007E87C0:
/// 0x007E8838, 0x007E88A8, 0x007E88BD]
#[test]
fn the_impacts_objects_are_the_event_target_then_the_struck() {
    use crate::scripting::event_types::attack_impact::{STRIKER, STRUCK};
    let (mut w, id, receiver, _) = impacting(0);
    let landing = land(&mut w, id).remove(0).2;
    let (_, _, sreceiver, mut found) = swept(&[42, 40, 41]);
    let sweep = found.remove(0).2;
    struct Case {
        case: &'static str,
        event: EventData,
        expect: Vec<u32>,
        striker: u32,
        struck: Vec<u32>,
    }
    #[rustfmt::skip]
    let cases: [Case; 2] = [
        Case { case: "a landing: the record's target", event: landing, expect: vec![receiver, OBJECT_INVALID],
               striker: receiver, struck: vec![OBJECT_INVALID] },
        Case { case: "a sweep: the hit list in order", event: sweep, expect: vec![sreceiver, 42, 40, 41],
               striker: sreceiver, struck: vec![42, 40, 41] },
    ];
    for Case {
        case,
        event,
        expect,
        striker,
        struck,
    } in cases
    {
        assert_eq!(event.data.objects(), expect, "{case}");
        assert_eq!(event.data.get(STRIKER), striker, "{case}: the event target");
        assert_eq!(event.data.get(STRUCK), struck, "{case}: the struck");
    }
}

/// When a projectile raises ATTACK_IMPACT, the projectile shall immediately give it as its vector 0 where the projectile
/// is as it raises it: for a sweep the place its step began. [RaiseAttackImpact 0x007E87C0: SetVector(0) of +0x120 at
/// 0x007E8871, no area; SweepCollision 0x007E900D before SetPosition 0x007E94BA]
#[test]
fn the_impacts_place_is_where_the_projectile_is() {
    let (mut w, id, _, _) = impacting(0);
    let e = land(&mut w, id).remove(0).2;
    assert_eq!(
        e.data.get(crate::scripting::event_types::attack_impact::AT),
        Vec3::new(1.0, 2.0, 3.0),
        "a landing"
    );
    let (w, id, e) = turning_strike();
    assert!(near(position_of(&w, id), Vec3::new(1.0, 1.0, 0.0)), "it moved on");
    assert!(
        near(
            e.data.get(crate::scripting::event_types::attack_impact::AT),
            Vec3::new(1.0, 0.0, 0.0)
        ),
        "a sweep: {e:?}"
    );
}

/// When a projectile raises ATTACK_IMPACT, the projectile shall immediately make its vector 1 its model's Y axis, the
/// heading its step began with, which a script's GetEventLocation of location 1 answers. [RaiseAttackImpact 0x007E87C0:
/// GetModelRotation 0x007E6D80, GetYAxis 0x004CBD30 at 0x007E889E, SetVector(1); 0x007E95E0 after; GetEventLocation
/// 0x00658470: GetVector 0x00A59F10 at 0x00658503]
#[test]
fn the_impacts_direction_is_the_flights_heading() {
    let along_x = script_location(swept(&[40]).3.remove(0).2, 1);
    let turning = script_location(turning_strike().2, 1);
    let (mut w, _, _) = fired_by_placeable(|f, me| {
        crate::game::effects::projectiles::fire_projectile(
            f.game.world,
            f.game.tables,
            3,
            Vec3::ZERO,
            Vec3::new(0.0, 20.0, 0.0),
            OBJECT_INVALID,
            0,
            false,
            me,
        )
    });
    frames_to(&mut w, 5.0);
    let landing = script_location(due(&mut w).remove(0).2, 1);
    struct Case {
        case: &'static str,
        heading: Vec3,
        expect: Vec3,
        tolerance: f32,
    }
    #[rustfmt::skip]
    let cases: [Case; 3] = [
        Case { case: "a sweep along +x", heading: along_x, expect: Vec3::new(1.0, 0.0, 0.0), tolerance: 1e-5 },
        Case { case: "a sweep re-aimed: its step's start", heading: turning, expect: Vec3::new(1.0, 0.0, 0.0), tolerance: 1e-5 },
        Case { case: "a landing along +y", heading: landing, expect: Vec3::new(0.0, 1.0, 0.0), tolerance: 1e-3 },
    ];
    for Case {
        case,
        heading,
        expect,
        tolerance,
    } in cases
    {
        assert!(near_by(heading, expect, tolerance), "{case}: {heading:?}");
    }
}

// The sweep.

/// If a projectile's row has no StaticCollisions, then the projectile shall never ask the host's static ray, and flies
/// its step. [CProjectile::SweepCollision 0x007E8C10: the JZ at 0x007E8C6D]
#[test]
fn a_row_without_static_collisions_asks_no_static_ray() {
    let (mut w, id, _, _) = sweep_world(sweeping(false, false, 0.0), false);
    launch(&mut w);
    frame_with(
        &mut w,
        0.1,
        &mut |_, _, _| panic!("no static ray"),
        &mut |_, _, _, _| panic!("no object ray"),
    );
    assert!(projectile(&w, id).unwrap().in_flight());
    assert!(near(position_of(&w, id), Vec3::new(1.0, 0.0, 0.0)));
}

/// When the static ray of a step meets a wall, the projectile shall immediately end its flight at the hit point, and
/// ask no object ray that step. [SweepCollision 0x007E8C10: 0x007E8CB6; the mask ARROW_MASK]
#[test]
fn a_wall_ends_the_flight_at_the_hit_point() {
    let (mut w, id, _, _) = sweep_world(sweeping(true, true, 0.0), false);
    launch(&mut w);
    let mut masks = Vec::new();
    let ended = frame_with(
        &mut w,
        0.1,
        &mut |_, _, mask| {
            masks.push(mask);
            Some((Vec3::new(0.5, 0.0, 0.0), Struck::Wall { surface: None }))
        },
        &mut |_, _, _, _| panic!("a wall's step asks no object ray"),
    );
    assert_eq!(masks, [ARROW_MASK]);
    let [(gone, Some(arrived))] = &ended[..] else {
        panic!("{ended:?}")
    };
    assert_eq!(*gone, id);
    assert!(near(arrived.at, Vec3::new(0.5, 0.0, 0.0)), "{:?}", arrived.at);
}

/// When the static ray of a step meets an object, the projectile shall end its flight in that update unless the object
/// is its target or caster. [SweepCollision 0x007E8C10: 0x007E8CF2..0x007E8D0D, the JZs at 0x007E8CFF, 0x007E8D07]
#[test]
fn an_object_in_the_way_ends_the_flight_unless_it_is_the_target_or_caster() {
    let (w, id, _, target) = sweep_world(sweeping(true, true, 0.0), true);
    let caster = projectile(&w, id).unwrap().owner;
    struct Case {
        case: &'static str,
        hit: u32,
        flies_on: bool,
    }
    #[rustfmt::skip]
    let cases: [Case; 3] = [
        Case { case: "another object", hit: 77, flies_on: false },
        Case { case: "its target", hit: target, flies_on: true },
        Case { case: "its caster", hit: caster, flies_on: true },
    ];
    for Case { case, hit, flies_on } in cases {
        let (mut w, id, _, _) = sweep_world(sweeping(true, true, 0.0), true);
        launch(&mut w);
        let mut swept = 0;
        let mut ray = |_: Vec3, _: Vec3, _: u32| Some((Vec3::new(9.0, 0.0, 0.0), Struck::Object(hit)));
        frame_with(&mut w, 0.1, &mut ray, &mut |_, _, _, _| {
            swept += 1;
            Vec::new()
        });
        assert_eq!(
            projectile(&w, id).is_some_and(Projectile::in_flight),
            flies_on,
            "{case}"
        );
        if flies_on {
            assert_eq!(swept, 1, "{case}: the object sweep runs that step");
        }
    }
}

/// When a step ends the flight on a static stop, the projectile shall immediately draw the C runtime's rand once and no
/// other stream; a clear step draws none. [CProjectile::ComputeStuckPosition 0x007E6A80: rand 0x008E6A8E at 0x007E6A90]
#[test]
fn a_stop_draws_the_c_runtimes_rand_once() {
    // Row 5 is swept (StaticCollisions).
    let (mut w, p, _) = fired_by_placeable(|f, me| {
        crate::game::effects::projectiles::fire_projectile(
            f.game.world,
            f.game.tables,
            5,
            Vec3::ZERO,
            Vec3::new(0.0, 20.0, 0.0),
            OBJECT_INVALID,
            0,
            false,
            me,
        )
    });
    let before = *w.random();
    // The launch, then a step through clear air.
    for _ in 0..2 {
        clear_frame_of(&mut w, FRAME);
    }
    assert!(w.get(p).is_some());
    assert_eq!(*w.random(), before, "no stop, no draw");
    let mut wall = |_: Vec3, to: Vec3, _: u32| Some((to, Struck::Wall { surface: None }));
    frame_with(&mut w, FRAME, &mut wall, &mut |_, _, _, _| Vec::new());
    assert!(w.get(p).is_none());
    let mut after = before;
    after.crt_rand();
    assert_eq!(
        *w.random(),
        after,
        "one draw of the C runtime's rand, nothing else moved"
    );
}

/// If a projectile's row has no DynamicCollisions, then the projectile shall never ask an object ray nor raise an
/// impact on its way. [SweepCollision 0x007E8C10: the JZ at 0x007E8D3E]
#[test]
fn a_row_without_dynamic_collisions_strikes_nothing_on_its_way() {
    let (mut w, id, _, _) = sweep_world(sweeping(false, false, 0.0), false);
    launch(&mut w);
    frame_with(&mut w, 0.1, &mut |_, _, _| None, &mut |_, _, _, _| {
        panic!("no object ray")
    });
    assert!(projectile(&w, id).unwrap().hits.is_empty());
    assert!(impacts(&mut w).is_empty());
}

/// When a DynamicCollisions row steps, the projectile shall immediately ask the host's object ray under 0x20002 from
/// its old position to its new. [SweepCollision 0x007E8C10: 0x007E8D5A..0x007E8D71]
#[test]
fn the_object_ray_runs_along_the_step() {
    let (mut w, _, _, _) = sweep_world(sweeping(false, true, 0.0), false);
    launch(&mut w);
    let mut asked = Vec::new();
    frame_with(&mut w, 0.1, &mut |_, _, _| None, &mut |_, a, b, mask| {
        asked.push((a, b, mask));
        Vec::new()
    });
    let [(a, b, mask)] = asked[..] else { panic!("{asked:?}") };
    assert_eq!(mask, DYNAMIC_MASK);
    assert!(near(a, Vec3::ZERO) && near(b, Vec3::new(1.0, 0.0, 0.0)), "{a:?} {b:?}");
}

/// When a DynamicCollisions row's model is wider than the double 0.1, the projectile shall immediately ask two more
/// object rays a step, beside its own. [SweepCollision 0x007E8C10: the double 0x00AE7D70 compared at 0x007E8D7C]
#[test]
fn a_wide_model_asks_two_side_rays() {
    let point = Vec3::new(20.0, 0.0, 0.0);
    struct Case {
        case: &'static str,
        width: f32,
        rays: usize,
    }
    #[rustfmt::skip]
    const CASES: [Case; 5] = [
        Case { case: "half a metre", width: 0.5, rays: 3 },
        Case { case: "0.1f32, just above the double", width: 0.1, rays: 3 },
        Case { case: "under it", width: 0.099, rays: 1 },
        Case { case: "none", width: 0.0, rays: 1 },
        Case { case: "a NaN", width: f32::NAN, rays: 1 },
    ];
    for Case { case, width, rays } in CASES {
        assert_eq!(rays_asked(point, 10.0, width).len(), rays, "{case}");
    }
}

/// When a wide model asks its side rays, the projectile shall shift both ends by normalize(normalize(step) x UnitZ) x
/// width, added then taken off, (1, 0, 0) for a step of no direction. [SweepCollision 0x007E8C10:
/// 0x007E8DA5..0x007E8DFB; Vector3::Normalized 0x00451A30]
#[test]
fn the_side_rays_are_shifted_level_across_the_step() {
    struct Case {
        case: &'static str,
        point: Vec3,
        speed: f32,
        side: Vec3,
    }
    #[rustfmt::skip]
    let cases: [Case; 3] = [
        Case { case: "a step along (3, 4, 2)", point: Vec3::new(30.0, 40.0, 20.0), speed: 10.0, side: Vec3::new(0.4, -0.3, 0.0) },
        Case { case: "a vertical step", point: Vec3::new(0.0, 0.0, 20.0), speed: 10.0, side: Vec3::new(0.5, 0.0, 0.0) },
        Case { case: "half a millimetre along y", point: Vec3::new(0.0, 20.0, 0.0), speed: 0.005, side: Vec3::new(0.0, -0.5, 0.0) },
    ];
    for Case {
        case,
        point,
        speed,
        side,
    } in cases
    {
        let asked = rays_asked(point, speed, 0.5);
        let [(from, to), plus, minus] = asked[..] else {
            panic!("{case}: {asked:?}")
        };
        assert!(near(from, Vec3::ZERO), "{case}: {asked:?}");
        assert!(near(plus.0, side) && near(plus.1, to + side), "{case}: {asked:?}");
        assert!(near(minus.0, -side) && near(minus.1, to - side), "{case}: {asked:?}");
    }
}

/// When a step's object rays find objects, the projectile shall immediately raise its impact with them in the order
/// found, each once, less its target, its caster and those it struck before. [SweepCollision 0x007E8C10:
/// RaycastObjectIds 0x00648FC0; 0x007E8F90..0x007E8FF4, RaiseImpact 0x007E89F0 at 0x007E900D]
#[test]
fn the_objects_found_are_struck_once_in_order() {
    // Three rays' answers merged without repeats.
    let (mut w, _, receiver) = aimed_world(Vec3::new(20.0, 0.0, 0.0), 10.0, 0.5);
    launch(&mut w);
    let mut answers = vec![vec![905, 906], vec![906, 907], vec![908, 905]].into_iter();
    frame_with(&mut w, 0.1, &mut |_, _, _| None, &mut |_, _, _, _| {
        answers.next().expect("three rays")
    });
    let merged = impacts(&mut w);
    assert_eq!(
        merged,
        [(receiver, vec![receiver, 905, 906, 907, 908])],
        "the rays' ids merged in order"
    );
    // Those struck before, the target and the caster left out.
    let (mut w, id, receiver, target) = sweep_world(sweeping(false, true, 0.0), true);
    let caster = projectile(&w, id).unwrap().owner;
    w.projectile_mut(id).unwrap().hits = vec![902];
    launch(&mut w);
    struck_frame(&mut w, &[901, 902, target, caster, 903]);
    assert_eq!(
        impacts(&mut w),
        [(receiver, vec![receiver, 901, 903])],
        "the struck, target and caster left out"
    );
    // Over the flight: each struck once.
    let (mut w, id, receiver, _) = sweep_world(sweeping(false, true, 0.0), false);
    launch(&mut w);
    struck_frame(&mut w, &[31]);
    struck_frame(&mut w, &[31, 32]);
    assert_eq!(projectile(&w, id).unwrap().hits, [31, 32]);
    let over = impacts(&mut w);
    assert_eq!(
        over,
        [(receiver, vec![receiver, 31]), (receiver, vec![receiver, 32])],
        "once over the flight"
    );
}

/// If a step's object rays find no object once its target, caster and those struck before are left out, then the
/// projectile shall raise no impact. [SweepCollision 0x007E8C10: the empty test at 0x007E8FFD, JNZ 0x007E9004]
#[test]
fn no_object_left_raises_no_impact() {
    let (mut w, id, _, target) = sweep_world(sweeping(false, true, 0.0), false);
    launch(&mut w);
    struck_frame(&mut w, &[]);
    struck_frame(&mut w, &[target]);
    assert!(impacts(&mut w).is_empty());
    assert!(projectile(&w, id).unwrap().hits.is_empty());
}

/// When a step's object rays strike objects, the projectile shall fly its whole step on. [SweepCollision 0x007E8C10:
/// the dynamic part answers 0 at 0x007E9092]
#[test]
fn objects_struck_do_not_stop_the_flight() {
    let (mut w, id, _, _) = sweep_world(sweeping(false, true, 0.0), false);
    launch(&mut w);
    struck_frame(&mut w, &[31, 32]);
    assert!(projectile(&w, id).unwrap().in_flight());
    assert!(near(position_of(&w, id), Vec3::new(1.0, 0.0, 0.0)));
}

/// When a trap's bolt flies through a scene of creatures, the projectile shall strike, once each, the creatures the
/// host's object rays along its steps report, and never its own target on its way. [SweepCollision 0x007E8C10, part 2:
/// 0x007E8D71, 0x007E8D87, 0x007E8FE4]
#[test]
fn a_bolt_strikes_the_creatures_its_rays_pass_through() {
    struct Case {
        case: &'static str,
        row: i32,
        in_way: bool,
        beside: bool,
        aimed: bool,
        expect: &'static [&'static str],
    }
    #[rustfmt::skip]
    let cases = [
        Case { case: "a narrow bolt strikes the one in its path", row: NARROW_ROW, in_way: true, beside: true, aimed: false, expect: &["in the way"] },
        Case { case: "a narrow bolt misses the one beside", row: NARROW_ROW, in_way: false, beside: true, aimed: false, expect: &[] },
        Case { case: "a wide bolt's side ray strikes the one beside", row: WIDE_ROW, in_way: false, beside: true, aimed: false, expect: &["beside"] },
        Case { case: "the target is not struck on the way", row: NARROW_ROW, in_way: true, beside: false, aimed: true, expect: &[] },
    ];
    for Case {
        case,
        row,
        in_way,
        beside,
        aimed,
        expect,
    } in cases
    {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let hero = w.hero();
        w.put_in_area(hero, area);
        w.place_mut(hero).unwrap().position = APART;
        let trap = w.add(ObjectType::Placeable, "trap", "t", area, Vec3::ZERO);
        let mut names = Vec::new();
        let mut target = OBJECT_INVALID;
        if in_way {
            let c = w.add(ObjectType::Creature, "w", "w", area, Vec3::new(0.0, HALFWAY, 0.0));
            names.push((c, "in the way"));
            if aimed {
                target = c;
            }
        }
        if beside {
            let c = w.add(ObjectType::Creature, "b", "b", area, Vec3::new(WIDE, HALFWAY, 0.0));
            names.push((c, "beside"));
        }
        let to = Vec3::new(0.0, PATH_END, 0.0);
        rule(&mut w, Some(&Projectiles), |f| {
            crate::game::effects::projectiles::fire_projectile(
                f.game.world,
                f.game.tables,
                row,
                Vec3::ZERO,
                to,
                target,
                0,
                false,
                trap,
            )
        });
        let asked = std::cell::RefCell::new(Vec::new());
        while w.clock().now < FLOWN {
            let mut objects = creature_shapes(&asked);
            frame_with(&mut w, FRAME, &mut |_, _, _| None, &mut objects);
        }
        let rays = if row == WIDE_ROW { WIDE_RAYS } else { NARROW_RAYS };
        assert_eq!(asked.borrow().len() % rays, 0, "{case}: rays a step");
        assert!(asked.borrow().iter().all(|r| r.2 == DYNAMIC_MASK), "{case}");
        let mut struck = Vec::new();
        for (_, _, e) in due(&mut w) {
            // The landing's object 1 is the record's target, -1 (0x007E88A8), not one struck.
            struck.extend(
                e.data
                    .objects()
                    .iter()
                    .skip(1)
                    .copied()
                    .filter(|&o| o != OBJECT_INVALID),
            );
        }
        let name = |o: &u32| names.iter().find(|(c, _)| c == o).map_or("another", |(_, n)| *n);
        let struck: Vec<&str> = struck.iter().map(name).collect();
        assert_eq!(struck, expect, "{case}");
    }
}

// The arrival, as the host is told it.

/// When the host asks the arrival on the object a projectile ended on, the projectile shall answer nothing if no object
/// is there. [CProjectile::Arrive 0x007E90B0: GetObjectById at 0x007E90D9, the JZ 0x007E90E2]
#[test]
fn an_arrival_on_no_object_does_nothing() {
    let (mut w, creature, _, _) = ended_on();
    let t = arriving(Some(3.0), Some(SOUND_MATERIAL));
    assert_eq!(arrival_on(&t, &w, ARRIVING_ROW, OBJECT_INVALID), None, "no object");
    assert!(arrival_on(&t, &w, ARRIVING_ROW, creature).is_some(), "a creature");
    w.destroy(creature);
    assert_eq!(arrival_on(&t, &w, ARRIVING_ROW, creature), None, "an object gone");
}

/// When a projectile arrives on an object, the projectile shall stick in it exactly when its row's ImpactTimeout is
/// above 0. [CProjectile::Arrive 0x007E90B0: FLDZ / FCOMP / TEST AH,0x5 / JP at 0x007E90F5..0x007E90FF]
#[test]
fn an_arrival_sticks_where_the_impact_timeout_is_above_0() {
    let (w, creature, _, _) = ended_on();
    struct Case {
        case: &'static str,
        timeout: Option<f32>,
        sticks: bool,
    }
    #[rustfmt::skip]
    const CASES: [Case; 6] = [
        Case { case: "three seconds", timeout: Some(3.0), sticks: true },
        Case { case: "the least above 0", timeout: Some(f32::MIN_POSITIVE), sticks: true },
        Case { case: "0", timeout: Some(0.0), sticks: false },
        Case { case: "a negative", timeout: Some(-1.0), sticks: false },
        Case { case: "a NaN", timeout: Some(f32::NAN), sticks: false },
        Case { case: "no cell", timeout: None, sticks: false },
    ];
    for Case { case, timeout, sticks } in CASES {
        let arrival = arrival_on(&arriving(timeout, None), &w, ARRIVING_ROW, creature).expect(case);
        assert_eq!(arrival.stick, sticks, "{case}");
    }
}

/// When a projectile arrives on an object, the projectile shall hand the host the impact sound of the row's
/// SoundMatType on that object, a creature's or a placeable's, else none. [Arrive 0x007E90B0: 0x007E912A, 0x007E9131,
/// slot +0xD8 at 0x007E9147: PlayImpactSound 0x006A0220, CCPlaceable::PlayImpactSound 0x0074C110]
#[test]
fn an_arrival_sounds_the_rows_material_on_the_object() {
    let (w, creature, placeable, waypoint) = ended_on();
    struct Case {
        case: &'static str,
        timeout: f32,
        material: Option<i32>,
        on: u32,
        stick: bool,
        sound: Option<&'static str>,
    }
    #[rustfmt::skip]
    let cases: [Case; 5] = [
        Case { case: "a creature: its armour's label", timeout: 3.0, material: Some(SOUND_MATERIAL), on: creature, stick: true, sound: Some("hits/arrow/chain") },
        Case { case: "a placeable: its own cell", timeout: 3.0, material: Some(SOUND_MATERIAL), on: placeable, stick: true, sound: Some("crate/arrow") },
        Case { case: "another kind of object", timeout: 3.0, material: Some(SOUND_MATERIAL), on: waypoint, stick: true, sound: None },
        Case { case: "a row with no sound material", timeout: 3.0, material: None, on: creature, stick: true, sound: None },
        Case { case: "a row that does not stick", timeout: 0.0, material: Some(SOUND_MATERIAL), on: creature, stick: false, sound: Some("hits/arrow/chain") },
    ];
    for Case {
        case,
        timeout,
        material,
        on,
        stick,
        sound,
    } in cases
    {
        let arrival = arrival_on(&arriving(Some(timeout), material), &w, ARRIVING_ROW, on);
        let expect = ProjectileArrival {
            stick,
            impact_sound: sound.map(str::to_owned),
        };
        assert_eq!(arrival, Some(expect), "{case}");
    }
}

/// A model's two nodes, spawnhook a metre along +x of impacthook.
const HOOKS: StickHooks = StickHooks {
    spawn: Vec3::new(5.0, 2.0, 1.0),
    impact: Vec3::new(4.0, 2.0, 1.0),
};

/// One case of [`a_stuck_arrows_offset_is_its_hooks_in_the_hooks_frame`]: (case, the hook's turn, the nodes, blocked or
/// missed, position, destination, the offset).
struct Stuck {
    case: &'static str,
    hook: Quat,
    hooks: StickHooks,
    blocked: bool,
    position: Vec3,
    destination: Vec3,
    offset: Vec3,
}

/// When the host sticks an arrow in a hook with both nodes, the projectile shall place it at spawnhook less
/// impacthook, or position less destination if blocked or missed, turned back by the hook's turn. [StickInTarget
/// 0x007E79D0: 0x007E7B61..0x007E7C3B, the JNZ at 0x007E7C00]
#[test]
fn a_stuck_arrows_offset_is_its_hooks_in_the_hooks_frame() {
    let pos = Vec3::new(3.0, 4.0, 5.0);
    let x30 = Vec3::new(30.0, 0.0, 0.0);
    let x2 = Vec3::new(2.0, 0.0, 0.0);
    let two_x = StickHooks {
        spawn: x2,
        impact: Vec3::ZERO,
    };
    let (q, id, z) = (quarter(), Quat::IDENTITY, Vec3::ZERO);
    #[rustfmt::skip]
    let cases = [
        Stuck { case: "a hit: the nodes, turned back", hook: q, hooks: HOOKS, blocked: false, position: x30, destination: z, offset: Vec3::new(0.0, -1.0, 0.0) },
        Stuck { case: "a hit under an unturned hook", hook: id, hooks: HOOKS, blocked: false, position: z, destination: z, offset: HOOKS.spawn - HOOKS.impact },
        Stuck { case: "only the hook's turn is undone", hook: q, hooks: two_x, blocked: false, position: z, destination: z, offset: Vec3::new(0.0, -2.0, 0.0) },
        Stuck { case: "blocked: position less destination", hook: id, hooks: HOOKS, blocked: true, position: pos, destination: ONES, offset: Vec3::new(2.0, 3.0, 4.0) },
        Stuck { case: "blocked, turned back", hook: q, hooks: HOOKS, blocked: true, position: x2, destination: z, offset: Vec3::new(0.0, -2.0, 0.0) },
    ];
    for Stuck {
        case,
        hook,
        hooks,
        blocked,
        position,
        destination,
        offset,
    } in cases
    {
        let (at, _) = stick_in_target(hook, quarter(), Some(hooks), blocked, position, destination);
        assert!(near(at, offset), "{case}: {at:?}");
    }
}

/// If the arrow's model lacks either node, then the projectile shall put it at the hook's origin, unturned, whatever the
/// result. [StickInTarget 0x007E79D0: 0x007E7B1D, 0x007E7B28]
#[test]
fn an_arrow_without_both_nodes_sticks_at_the_hooks_origin() {
    // (case, blocked or missed)
    for (case, blocked) in [("a hit", false), ("a miss", true)] {
        let (at, turn) = stick_in_target(quarter(), quarter(), None, blocked, Vec3::new(3.0, 4.0, 5.0), ONES);
        assert_eq!((at, turn), (Vec3::ZERO, Quat::IDENTITY), "{case}");
    }
}

/// When the host sticks an arrow in a hook, the projectile shall turn it by the hook's conjugate times the arrow's own
/// turn, in that order. [StickInTarget 0x007E79D0: 0x007E7C6F]
#[test]
fn a_stuck_arrows_turn_is_the_hooks_inverse_times_its_own() {
    struct Case {
        case: &'static str,
        hook: Quat,
        own: Quat,
    }
    #[rustfmt::skip]
    let cases: [Case; 2] = [
        Case { case: "a quarter-turned hook", hook: quarter(), own: Quat::from_rotation_x(FRAC_PI_2) },
        Case { case: "an unturned hook", hook: Quat::IDENTITY, own: Quat::from_rotation_y(FRAC_PI_2) },
    ];
    for Case { case, hook, own } in cases {
        let (_, turn) = stick_in_target(hook, own, Some(HOOKS), false, Vec3::ZERO, Vec3::ZERO);
        assert!(near_turn(turn, hook.conjugate() * own), "{case}: {turn:?}");
        assert!(
            near_turn(hook * turn, own),
            "{case}: put back in the hook, its own world turn"
        );
    }
    let (hook, own) = (quarter(), Quat::from_rotation_x(FRAC_PI_2));
    let (_, turn) = stick_in_target(hook, own, Some(HOOKS), false, Vec3::ZERO, Vec3::ZERO);
    assert!(!near_turn(turn, own * hook.conjugate()), "the order matters");
}

/// When the host hangs a held projectile on its maker's hold node, the projectile shall sit at (0, 0, 1) scaled by its
/// offset, in the node's frame. [AttachToHoldNode 0x007E6F70: 0x007E7006..0x007E701B, ScaledXYZ 0x00462010]
#[test]
fn a_held_projectile_hangs_along_the_nodes_z_by_its_offset() {
    struct Case {
        case: &'static str,
        offset: f32,
        at: Vec3,
    }
    #[rustfmt::skip]
    let cases: [Case; 3] = [
        Case { case: "half a metre", offset: 0.5, at: Vec3::new(0.0, 0.0, 0.5) },
        Case { case: "a negative", offset: -2.0, at: Vec3::new(0.0, 0.0, -2.0) },
        Case { case: "none", offset: 0.0, at: Vec3::ZERO },
    ];
    for Case { case, offset, at } in cases {
        assert_eq!(attach_to_hold_node(offset), at, "{case}");
    }
}

// The individual impact a script queues.

/// When a script calls SetIndividualImpactAOEEvent, the effect commands shall immediately pop its five arguments and
/// push nothing. [SetIndividualImpactAOEEvent 0x0065C580: 0x0065C5BF..0x0065C631]
#[test]
fn set_individual_impact_aoe_event_pops_five_and_pushes_nothing() {
    let (mut w, area, me) = impact_caller();
    let l = location(area, Vec3::ZERO);
    let args = [O(me), O(me), I(12), l, I(0)];
    let mut ops = vec![Op::Const(I(7))];
    ops.extend(args.iter().rev().cloned().map(Op::Const));
    ops.push(Op::Action {
        command: SET_INDIVIDUAL_IMPACT_AOE_EVENT,
        args: 5,
    });
    ops.push(Op::Retn);
    assert_eq!(run(&mut w, None, me, ops).0, [I(7)]);
}

/// When a script calls SetIndividualImpactAOEEvent, the effect commands shall queue event 1066 to the caller, from it,
/// with the caster, target and area, the ability, the location's floats and the calling script. [0x0065C580:
/// 0x0065C71E, 0x0065C71F]
#[test]
fn the_individual_impact_is_queued_to_the_caller_with_its_arguments() {
    let (mut w, area, me) = impact_caller();
    let caster = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let them = w.add(ObjectType::Creature, "t", "t", area, Vec3::ZERO);
    let l = location(area, Vec3::new(1.0, 2.0, 3.0));
    cmd(
        &mut w,
        None,
        me,
        SET_INDIVIDUAL_IMPACT_AOE_EVENT,
        &[O(caster), O(them), I(12), l, I(0)],
    );
    w.clock_mut().now = IMPACT_SPREAD;
    let (to, q) = w.next_due_to().unwrap();
    assert_eq!(
        (to, q.event.kind, q.event.creator, q.event.target),
        (me, INDIVIDUAL_IMPACT, me, me)
    );
    assert_eq!(
        (q.event.data.objects(), q.event.data.ints()),
        (&[caster, them, area][..], &[12][..])
    );
    assert_eq!(q.event.data.floats(), [1.0, 2.0, 3.0]);
    assert_eq!(
        (q.event.data.strings(), q.script.as_deref()),
        (&["contract".to_owned()][..], Some("contract"))
    );
}

/// When a script calls SetIndividualImpactAOEEvent with a base delay of 1000 ms, the effect commands shall queue the
/// event due the base delay and the stream's draw below 150 ms later: from the launch state, 1000 ms and its first
/// draw. [0x0065C580: nBaseDelay + rand() % 150 at 0x0065C720..0x0065C72F]
#[test]
fn the_individual_impact_is_due_its_base_delay_and_one_draw_later() {
    /// The base delay a script gives, ms.
    const BASE_MS: i32 = 1000;
    /// The first draw below 150 of the world's stream from its launch state (`Randoms::default`), ms.
    const FIRST_DRAW_MS: i32 = 0;
    let (mut w, area, me) = impact_caller();
    let l = location(area, Vec3::ZERO);
    let (start, start_ms) = (w.clock().now, w.world_ms());
    cmd(
        &mut w,
        None,
        me,
        SET_INDIVIDUAL_IMPACT_AOE_EVENT,
        &[O(me), O(me), I(12), l, I(BASE_MS)],
    );
    w.clock_mut().now = start + 10.0;
    let queued = w.next_due().expect("queued");
    assert_eq!(queued.event.kind, INDIVIDUAL_IMPACT);
    let due_ms = (queued.at - start_ms) as i32;
    assert_eq!(
        due_ms,
        BASE_MS + FIRST_DRAW_MS,
        "the base delay and the stream's first draw"
    );
}

/// When a script queues the individual impact with a negative delay, the effect commands shall queue the event due
/// immediately, whether the time of day stays at or above 0 or the delay takes it below. [the due time 0x00A35B90;
/// below 0, CompareTimes 0x00A35BE0 answers -2 for it, so AddEventLater 0x0064A740 pushes it to the front (the CALL at
/// 0x0064A82E) and EventPending 0x0064A850 finds it due]
#[test]
fn a_negative_individual_impact_delay_is_due_at_once() {
    /// Fixture: a delay of twice the spread before now, ms.
    const EARLY: i32 = -2 * 150;
    // (case, the clock put at the day's start)
    for (case, at_start) in [("in the day", false), ("at the day's start", true)] {
        let (mut w, area, me) = impact_caller();
        let l = location(area, Vec3::new(1.0, 2.0, 3.0));
        if at_start {
            let (day, _) = w.world_timer();
            w.set_clocks(day, 0, 0.0);
        }
        cmd(
            &mut w,
            None,
            me,
            SET_INDIVIDUAL_IMPACT_AOE_EVENT,
            &[O(me), O(me), I(12), l, I(EARLY)],
        );
        assert!(w.next_due().is_some(), "{case}");
    }
}

/// When a save writes the queued individual impact, the world shall write it as the named script event (0x1D) with its
/// base fields alone, and deliver it as that event. [0x0065C580: PUSH 0x1d at 0x0065C71C; CCObject::EventHandler
/// 0x00698A50, 0x00698B2D; CAIEvent::WriteToSave 0x0079BF10]
#[test]
fn the_individual_impact_is_saved_and_given_as_the_named_script_event() {
    let (mut w, area, me) = impact_caller();
    let l = location(area, Vec3::ZERO);
    cmd(
        &mut w,
        None,
        me,
        SET_INDIVIDUAL_IMPACT_AOE_EVENT,
        &[O(me), O(me), I(12), l, I(0)],
    );
    let written = w.write_event_queue();
    let [one] = &written[..] else {
        panic!("one event written")
    };
    assert_eq!(
        (one.id, one.script_template, one.data.is_none()),
        (NAMED_SCRIPT_EVENT, false, true)
    );
    w.clock_mut().now = IMPACT_SPREAD;
    let q = w.next_due().expect("not spent as a plain event with no handler");
    assert_eq!(q.event.plain, Some(NAMED_SCRIPT_EVENT));
}

// The set-up and rows these requirements alone use.

/// prj_base's row 3: 10 m/s, no acceleration.
struct Projectiles;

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
const BROKEN_ROW: i32 = 9;

/// Fixture for `CProjectile::LoadModel` (0x007E7390): prj_base's rows 0, `MEASURED_ROW` and `BROKEN_ROW`, each flying at
/// 10 m/s. The measured row's model loads with a box 0.9 long and 0.2 wide; the others' models do not load and have no box.
struct ModelRows;

/// Fixture: the row whose model loads and is measured.
const MEASURED_ROW: i32 = 4;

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
fn fire_model_row(world: &mut World, row: i32) -> u32 {
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let me = world.add(ObjectType::Placeable, "catapult", "c", area, Vec3::ZERO);
    let to = Vec3::new(0.0, 1.0, 0.0);
    rule(world, Some(&ModelRows), |f| {
        crate::game::effects::projectiles::fire_projectile(
            f.game.world,
            f.game.tables,
            row,
            Vec3::ZERO,
            to,
            OBJECT_INVALID,
            0,
            false,
            me,
        )
    })
    .0
}

/// A world with two areas and the hero controlled, in the area `hero_in` indexes (in none for `None`).
fn start_world(hero_in: Option<usize>) -> (World, [u32; 2]) {
    let mut w = World::default();
    let areas = [
        w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO),
        w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO),
    ];
    let hero = w.hero();
    w.party_state_mut().selection.put(&[hero]);
    w.put_in_area(hero, hero_in.map_or(OBJECT_INVALID, |i| areas[i]));
    (w, areas)
}

/// Fixture: the prj_base row of a model wider than the side rays' limit.
const WIDE_ROW: i32 = 8;

/// Fixture: that model's width, m.
const WIDE: f32 = 2.0;

/// Fixture: that row's speed, m/s.
const WIDE_SPEED: f32 = 10.0;

/// Fixture: the least squared length a segment's step is divided by, so a point has no direction.
const MIN_SPAN: f32 = 1e-9;

/// Fixture: how near a segment passes the test scene's shape of a creature for the scene to report it, m.
const SHAPE_RADIUS: f32 = 0.5;

/// The host's `RaycastObjectIds` over a test scene of one round shape for each creature of `world` (alive or not): the ids of
/// those a segment passes within [`SHAPE_RADIUS`] of in the plane, nearest the start first, and the masks and segments asked.
fn creature_shapes(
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
                    .and(world.place(id))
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
fn push_vector(ops: &mut Vec<Op>, v: Vec3) {
    ops.extend([v.x, v.y, v.z].map(|c| Op::Const(Value::Float(c))));
}

/// A script calling FireProjectile (0xC1) with these arguments: pushed last to first, so nType is popped first.
fn fire_projectile_ops(kind: i32, source: Vec3, point: Vec3, crust: i32, wide: i32, event_target: u32) -> Vec<Op> {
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
fn fired(world: &mut World, caller: u32, ops: Vec<Op>) -> (u32, Option<super::projectiles::Projectile>) {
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

/// Fixture: where the wide-model test's creature stands along the path, the path's end, the frame and the time flown, in m, m, s, s.
const HALFWAY: f32 = 10.0;

/// Fixture: where the path ends, m.
const PATH_END: f32 = 20.0;

/// Fixture: one frame, s.
const FRAME: f64 = 0.05;

/// Fixture: how long the flight is run, s.
const FLOWN: f64 = 3.0;

/// Fixture: where the hero stands, clear of the path.
const APART: Vec3 = Vec3::new(100.0, 100.0, 0.0);

/// Fixture: the prj_base row of a model as narrow as a script's.
const NARROW_ROW: i32 = 7;

/// Fixture: the rays a step casts for a narrow model and for a wide one (the step's own and a pair across it).
const NARROW_RAYS: usize = 1;

/// Fixture: the same for a wide model.
const WIDE_RAYS: usize = 3;
