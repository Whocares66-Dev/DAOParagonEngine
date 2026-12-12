use super::*;
use crate::game::commands::LOCATION;
use crate::game::effects::projectiles::NoLevel;
use crate::scripting::commands::names::{EVENT as EVENT_COMMAND, GET_EVENT_LOCATION, SET_PROJECTILE_IMPACT_EVENT};
use crate::scripting::value::Engine;
use crate::world::state::engine_structures::EngineData;

/// The position of an event's location `index` as a script reads it: GetEventLocation (0x00658470) of the event, which
/// answers the event's vector at the index.
fn script_location(e: EventData, index: i32) -> Vec3 {
    let mut w = World::default();
    let caller = w.module();
    let event = crate::scripting::commands::Functions::event_value(e);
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
    let id = added_projectile(&mut w, 3, area, Vec3::new(1.0, 2.0, 3.0), |p| {
        p.event_target = receiver;
        p.base_item = base_item;
    });
    (w, id, receiver, area)
}

/// The projectile's arrival where it is, as its flight's end runs it (`Arrive` 0x007E90B0): the events it raised.
fn land(w: &mut World, id: u32) -> Vec<(u32, i64, EventData)> {
    let p = w.projectile(id).cloned().unwrap();
    rule(w, None, |f| {
        crate::game::effects::projectiles::arrive(&mut f.game, &mut NoLevel, id, p);
    });
    assert!(
        w.projectile(id).is_some_and(|proj| proj.phase == Phase::Removed),
        "arrival enters Removed phase so impact handlers can query the projectile's location"
    );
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

/// When a projectile's attack impact has a result other than 0, 3 and 5, the projectile shall queue the on-hit events
/// its load built, to the impact's receiver, after the ATTACK_IMPACT, and then hold none: a sweep's impact sends them,
/// the arrival's after it sends none; with a result of 0, 3 or 5 it sends none and keeps them.
/// [CProjectile::RaiseAttackImpact 0x007E87C0: the test of the result, the walk over +0x4F8 queued by
/// `AddEventDeltaTime(0, 0, receiver, receiver, 10, ..)`, the list cleared]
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
            &[(receiver, attack_impact::KIND), (receiver, ON_HIT)]
        } else {
            &[(receiver, attack_impact::KIND)]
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
    assert!(w.projectile(id).unwrap().on_hit.is_empty(), "and the list is emptied");
}

/// When a script has set a projectile's impact event, the projectile shall raise that event at its arrival in place of
/// ATTACK_IMPACT, from itself. [SetProjectileImpactEvent; CProjectile::RaiseImpact 0x007E89F0, 0x007E71C0]
#[test]
fn a_projectiles_own_impact_event_is_raised_in_place_of_the_attack_impact() {
    let (mut w, p, me) = fired_by_placeable(|f, me| fire_at(f, 3, Vec3::new(0.0, 20.0, 0.0), me));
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

/// When a projectile lands or its sweep strikes, the projectile shall immediately queue ATTACK_IMPACT (29), from
/// itself, to its event target alone, due at that time. [RaiseAttackImpact 0x007E87C0: 0x007E8829, 0x007E8830,
/// 0x007E8935, 0x007E8940..0x007E894C]
#[test]
fn the_impact_is_queued_from_the_projectile_to_its_event_target_due_now() {
    struct Case {
        case: &'static str,
        found: Vec<(u32, i64, EventData)>,
        p: u32,
        to: u32,
        at: i64,
    }

    let (mut w, id, receiver, _) = impacting(7);
    w.clock_mut().now = 5.0;
    let landed = w.world_ms();
    let landing = land(&mut w, id);
    let (sw, sid, sreceiver, sweep) = swept(&[40, 41]);
    #[rustfmt::skip]
    let cases: [Case; 2] = [
        Case { case: "a landing", found: landing, p: id, to: receiver, at: landed },
        Case { case: "a sweep", found: sweep, p: sid, to: sreceiver, at: sw.world_ms() },
    ];
    for Case { case, found, p, to, at } in cases {
        let sent: Vec<(u32, i64, i32, u32)> = found.iter().map(|(t, a, e)| (*t, *a, e.kind, e.creator)).collect();
        assert_eq!(sent, [(to, at, attack_impact::KIND, p)], "{case}");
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
        Some((receiver, attack_impact::KIND))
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
    let (mut w, _, _) = fired_by_placeable(|f, _| fire_at(f, 3, Vec3::new(0.0, 20.0, 0.0), OBJECT_INVALID));
    frames_to(&mut w, 10.0);
    assert!(due(&mut w).is_empty(), "a script's fired with none");
}

/// When a projectile raises ATTACK_IMPACT, the projectile shall immediately give it as its ints the attack record's
/// born 0 and -1, then the projectile's base item. [RaiseAttackImpact 0x007E87C0: 0x007E8848..0x007E886C; the record's
/// birth 0x00697258..0x00697264]
#[test]
fn the_impacts_ints_are_the_records_and_the_base_item() {
    struct Case {
        case: &'static str,
        event: EventData,
        expect: [i32; 3],
        named: [(Int, i32); 3],
    }

    use crate::game::data_arrays::Int;
    use crate::scripting::event_types::attack_impact::{BASE_ITEM, EFFECT, RESULT};
    let (mut w, id, _, _) = impacting(7);
    let a = land(&mut w, id).remove(0).2;
    let (mut w, id, _, _) = impacting(0);
    let b = land(&mut w, id).remove(0).2;
    let c = swept(&[40]).3.remove(0).2;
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
    struct Case {
        case: &'static str,
        event: EventData,
        expect: Vec<u32>,
        striker: u32,
        struck: Vec<u32>,
    }

    use crate::scripting::event_types::attack_impact::{STRIKER, STRUCK};
    let (mut w, id, receiver, _) = impacting(0);
    let landing = land(&mut w, id).remove(0).2;
    let (_, _, sreceiver, mut found) = swept(&[42, 40, 41]);
    let sweep = found.remove(0).2;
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

/// When a projectile raises ATTACK_IMPACT, the projectile shall immediately give it as its vector 0 where the
/// projectile is as it raises it: for a sweep the place its step began. [RaiseAttackImpact 0x007E87C0: SetVector(0) of
/// +0x120 at 0x007E8871, no area; SweepCollision 0x007E900D before SetPosition 0x007E94BA]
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
    struct Case {
        case: &'static str,
        heading: Vec3,
        expect: Vec3,
        tolerance: f32,
    }

    let along_x = script_location(swept(&[40]).3.remove(0).2, 1);
    let turning = script_location(turning_strike().2, 1);
    let (mut w, _, _) = fired_by_placeable(|f, me| fire_at(f, 3, Vec3::new(0.0, 20.0, 0.0), me));
    frames_to(&mut w, 5.0);
    let landing = script_location(due(&mut w).remove(0).2, 1);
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

/// A landed projectile stays valid in `Phase::Removed` at its landing spot while queued impact handlers run
/// `GetLocation(GetEventCreator(ev))` (e.g. `placeable_core.ncs::Trap_HandleImpact` for Fireball traps), and is
/// destroyed on the next projectile update.
#[test]
fn an_arrived_projectile_keeps_its_location_until_the_next_update() {
    use crate::scripting::commands::names::GET_LOCATION;

    let (mut w, id, receiver, area) = impacting(0);
    let events = land(&mut w, id);
    let (_, _, impact) = events
        .into_iter()
        .find(|(to, _, e)| *to == receiver && e.kind == attack_impact::KIND)
        .expect("landing raises ATTACK_IMPACT");
    assert_eq!(impact.creator, id);
    let place = w.place(id).expect("arrived projectile stays placed");
    assert_eq!(place.area, area);
    assert_eq!(place.position, Vec3::new(1.0, 2.0, 3.0));
    let (answer, _) = cmd(&mut w, None, receiver, GET_LOCATION, &[Value::Object(impact.creator)]);
    match &answer[..] {
        [
            Value::Engine(Engine {
                kind: LOCATION,
                data: Some(data),
            }),
        ] => match data.as_ref() {
            EngineData::Location(loc) => {
                assert_eq!(loc.area, area);
                assert_eq!(loc.position, Vec3::new(1.0, 2.0, 3.0));
            }
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
    clear_frame(&mut w);
    assert!(
        w.get(id).is_none(),
        "removed projectile is destroyed on the next update"
    );
}
