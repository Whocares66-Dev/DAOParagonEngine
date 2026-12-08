use crate::game::combat::melee_ring::ring_facing;
use crate::math::Vec3;
use crate::scripting::commands::names::SET_FACING;
use crate::scripting::machine::Machine;
use crate::scripting::machine::Op;
use crate::scripting::machine::Script;
use crate::scripting::value::Value;
use crate::test_support::{creature, world};
use crate::world::objects::placeables::placeable_update_turn;
use crate::world::state::object::ObjectType;
use std::sync::Arc;

/// `CCCreature::RefreshMeleeRing` 0x006AC5BF: the ring's facing is `SignedAngleBetween(+0x130, UnitY)`, whose size
/// is `AngleBetweenUnit` (0x004D4B80: acos of the 3-D dot, not normalized, clamped at 0x004D4B88..0x004D4BCC), so
/// acos(y). It is the yaw only for a horizontal unit vector: a tilted one reads wider, a short one wider, a long
/// one as straight ahead, and (0, 0, 0) as +90 (east of the nose).
#[test]
fn refresh_melee_ring_takes_its_facing_from_the_vector_in_3d() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let mut facing = |v: Vec3| {
        w.place_mut(c).unwrap().orientation = v;
        ring_facing(w.place(c).unwrap())
    };
    let (s, k) = 45f32.to_radians().sin_cos();
    assert!(
        (facing(Vec3::new(s, k, 0.0)) - 45.0).abs() < 1e-3,
        "horizontal and unit: the yaw"
    );
    // Yawed 45 to +x and pitched 45 up: its yaw is still 45, the ring's angle acos(cos 45 cos 45) = 60.
    assert!((facing(Vec3::new(s * k, k * k, s)) - 60.0).abs() < 1e-3, "tilted");
    assert!(
        (facing(Vec3::new(0.0, 0.5, 0.0)) - 60.0).abs() < 1e-3,
        "short: acos(0.5), where the yaw is 0"
    );
    assert!(
        facing(Vec3::new(0.0, 2.0, 0.0)).abs() < 1e-3,
        "long: the dot clamped at 1"
    );
    assert!(
        (facing(Vec3::ZERO) - 90.0).abs() < 1e-3,
        "zero: acos(0), the sign's cross 0 so positive"
    );
    assert!(
        (facing(Vec3::new(-1.0, 0.0, 0.0)) + 90.0).abs() < 1e-3,
        "to -x: -90 as the exe passes it to MarkDisabledArc (0x006AC5BF), not 270"
    );
}

/// `CCCreature::OnOrientationChanged` 0x006A0190 runs `CCObject::OnOrientationChanged` 0x006955C0 first
/// (0x006A0193): a creature turned to a new facing, tilted or not, has a model that takes that facing's yaw alone
/// and stays level.
#[test]
fn cccreature_on_orientation_changed_turns_the_model_by_the_yaw_alone() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    for v in [
        Vec3::new(0.6, 0.0, 0.8),
        Vec3::new(-0.6, -0.6, 0.5),
        Vec3::new(0.6, -0.8, 0.0),
    ] {
        w.place_mut(c).unwrap().orientation = v;
        let q = w.place(c).unwrap().saved_rotation(w.get(c).unwrap(), w.placeable(c));
        assert!((q.yaw() - v.to_angle()).abs() < 1e-3, "{v:?}: yaw {}", q.yaw());
        assert!(
            q.pitch().abs() < 1e-3 && q.roll().abs() < 1e-3,
            "{v:?}: {} {}",
            q.pitch(),
            q.roll()
        );
    }
}

/// `placeable_types` with one row's `TurnRate` (hash 0x5F75A070, read by `CCPlaceable::ReadFields` 0x00750370 at
/// 0x007508BF).
fn turner(rate: f32) -> crate::test_support::TableRows {
    crate::test_support::TableRows::default().float(93, "TurnRate", crate::test_support::ANY, rate)
}

/// `ScriptBackend::SetFacing` (0x00655170) on an active placeable gives it `CCPlaceable::SetFacingAngle`
/// (0x0074BB10), and `CCPlaceable::UpdateTurn` (0x0074CE50, from `CCPlaceable::AIUpdate` 0x0074D8C0 at 0x0074DA28)
/// turns it each update at its placeable_types TurnRate (Ballista 2's 20 degrees a second): not at once, never past
/// the angle. A type with no rate takes the angle at once (0x0074CEF2).
#[test]
fn set_facing_turns_a_placeable_over_time_at_its_turn_rate() {
    for (rate, after_one_second) in [(20.0, 20.0), (0.0, 90.0)] {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let data = turner(rate);
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(Value::Int(0)),
                Op::Const(Value::Float(90.0)),
                Op::Const(Value::Object(p)),
                Op::Action {
                    command: SET_FACING,
                    args: 3,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.caller = p;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        machine.run(&script, &mut f).unwrap();
        placeable_update_turn(&mut w, Some(&data), p, 1.0);
        let turned = w.place(p).unwrap().facing();
        assert!((turned - after_one_second).abs() < 1e-3, "rate {rate}: {turned}");
        for _ in 0..10 {
            placeable_update_turn(&mut w, Some(&data), p, 1.0);
        }
        assert!((w.place(p).unwrap().facing() - 90.0).abs() < 1e-3, "rate {rate}");
    }
}
