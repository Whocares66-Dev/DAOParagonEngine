use crate::game::combat::melee_ring::ring_facing;
use crate::math::Vec3;
use crate::scripting::commands::names::SET_FACING;
use crate::scripting::value::Value;
use crate::test_support::{creature, world};
use crate::world::objects::placeables::placeable_update_turn;
use crate::world::state::object::ObjectType;

/// `CCCreature::RefreshMeleeRing` (0x006AC510): the ring's facing is `SignedAngleBetween(+0x130, UnitY)`, whose size
/// is `AngleBetweenUnit` (0x004D4B80: acos of the 3-D dot, not normalized, clamped at 0x004D4B88..0x004D4BCC), so
/// acos(y). It is the yaw only for a horizontal unit vector: a tilted one reads wider, a short one wider, a long
/// one as straight ahead, and (0, 0, 0) as +90 (east of the nose).
#[test]
fn refresh_melee_ring_takes_its_facing_from_the_vector_in_3d() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let (s, k) = 45f32.to_radians().sin_cos();
    for (case, vector, angle) in [
        ("horizontal", Vec3::new(s, k, 0.0), 45.0),
        ("tilted", Vec3::new(s * k, k * k, s), 60.0),
        ("short", Vec3::new(0.0, 0.5, 0.0), 60.0),
        ("long", Vec3::new(0.0, 2.0, 0.0), 0.0),
        ("zero", Vec3::ZERO, 90.0),
        ("negative x", Vec3::new(-1.0, 0.0, 0.0), -90.0),
    ] {
        w.place_mut(c).unwrap().orientation = vector;
        let facing = ring_facing(w.place(c).unwrap());
        assert!((facing - angle).abs() < 1e-3, "{case}: {facing}");
    }
}

/// `CCCreature::OnOrientationChanged` 0x006A0190 runs `CCObject::OnOrientationChanged` 0x006955C0 first
/// (0x006A0193): a creature turned to a new facing, tilted or not, has a model that takes that facing's yaw alone
/// and stays level.
#[test]
fn creature_save_rotation_keeps_only_the_orientation_yaw() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    // SaveToStruct (0x00697EE0) writes the model rotation. Bearings are measured from +Y toward -X.
    for (v, yaw) in [
        (Vec3::new(0.6, 0.0, 0.8), -90.0),
        (Vec3::new(-0.6, -0.6, 0.5), 135.0),
        (Vec3::new(0.6, -0.8, 0.0), -143.1301),
    ] {
        w.place_mut(c).unwrap().orientation = v;
        let q = w.place(c).unwrap().saved_rotation(w.get(c).unwrap(), w.placeable(c));
        assert!((q.yaw() - yaw).abs() < 1e-3, "{v:?}: yaw {}", q.yaw());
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
        let cells = [Value::Object(p), Value::Float(90.0), Value::Int(0)];
        let (ran, stack) = crate::test_support::call_with_data(&mut w, Some(&data), p, SET_FACING, &cells, 3);
        ran.unwrap();
        assert!(stack.is_empty());
        placeable_update_turn(&mut w, &data, p, 1.0);
        let turned = w.place(p).unwrap().facing();
        assert!((turned - after_one_second).abs() < 1e-3, "rate {rate}: {turned}");
        for _ in 0..10 {
            placeable_update_turn(&mut w, &data, p, 1.0);
        }
        assert!((w.place(p).unwrap().facing() - 90.0).abs() < 1e-3, "rate {rate}");
    }
}
