//! Jump destinations for party members and other creatures.

use super::*;
use crate::game::combat::attack::reach::per_space;

/// When a party member is given a jump to the controlled creature, the commands shall immediately land it on its
/// arrival slot about it, keeping its own orientation, to within 1e-4 m. [JumpToObject 0x007A3C80: 0x007A3D57]
#[test]
fn a_members_jump_to_the_controlled_creature_lands_on_its_arrival_slot() {
    let (mut w, f) = party(2, BEHIND);
    let hero = w.hero();
    // (case, the member, its spot)
    for (case, o, want) in [
        ("slot 0", f[0], Vec3::new(-1.0, -0.5, 0.0)),
        ("slot 1", f[1], Vec3::new(1.0, -0.5, 0.0)),
    ] {
        party_byte(&mut w, o);
        let (spot, facing) = jump_spot(&mut functions(&mut w).game, o, hero).unwrap();
        assert!(near(spot, want), "{case}: {spot:?}");
        assert_eq!(facing, None, "{case}: its own orientation kept");
    }
}

/// When a creature is given a jump to another creature, the commands shall immediately land it at both their personal
/// spaces from it, to within 1e-3 m. [JumpToObject 0x007A3C80: 0x007A3D8E]
#[test]
fn a_jump_to_a_creature_lands_at_both_personal_spaces() {
    // (case, the setup giving the mover and the target)
    #[rustfmt::skip]
    let cases: [(&str, fn(&mut World, &[u32]) -> (u32, u32)); 2] = [
        ("a member without the party byte to the controlled creature", |w, f| { (f[0], w.hero()) }),
        ("the controlled creature to a member", |w, f| { party_byte(w, f[0]); (w.hero(), f[0]) }),
    ];
    for (case, setup) in cases {
        let (mut w, f) = party(1, BEHIND);
        let (mover, target) = setup(&mut w, &f);
        let to = w.place(target).unwrap().position;
        let mut fns = functions(&mut w);
        let want =
            per_space(fns.game.world, fns.game.tables(), target) + per_space(fns.game.world, fns.game.tables(), mover);
        let (spot, _) = jump_spot(&mut fns.game, mover, target).unwrap();
        let away = (spot.x - to.x).hypot(spot.y - to.y);
        assert!((away - want).abs() < 1e-3, "{case}: {away} against {want}");
    }
    // A creature not the controlled one: one draw of RandomSymmetric(360) degrees turns +x about z; it faces the
    // target.
    let (mut w, f) = party(1, Vec3::ZERO);
    let area = w.place(f[0]).unwrap().area;
    let at = Vec3::new(3.0, 4.0, 1.0);
    let target = w.add(ObjectType::Creature, "t", "", area, at);
    let mut stream = *w.random();
    let degrees = stream.symmetric(360);
    let mut fns = functions(&mut w);
    let away =
        per_space(fns.game.world, fns.game.tables(), target) + per_space(fns.game.world, fns.game.tables(), f[0]);
    let (spot, facing) = jump_spot(&mut fns.game, f[0], target).unwrap();
    let radians = (f64::from(degrees) * crate::math::angle::RADIANS_PER_DEGREE) as f32;
    let way = Vec3::X.rotate_about_axis(Vec3::Z, radians);
    assert!(near(spot, way * away + at), "{spot:?}");
    assert_eq!(spot.z, at.z, "the way has no height");
    assert!(near(facing.unwrap(), (at - spot).normalized()));
    assert_eq!(*fns.game.world.random(), stream, "one draw of the symmetric stream");
}

/// When a creature is given a jump to an object that is no creature, the commands shall immediately land it by the
/// object's type, facing it, to within 1e-4 m. [JumpToObject 0x007A3C80: 0x007A3DA6, 0x007A3E00, 0x007A3E2D]
#[test]
fn a_jump_to_an_object_lands_by_its_type() {
    // (case, the setup giving the target, the spot, the facing, given the area and the mover; whether nothing is drawn)
    let cases: [(&str, fn(&mut World, u32, u32) -> (u32, Vec3, Vec3), bool); 3] = [
        (
            "a placeable: its nearest use point",
            |w, area, _| {
                let p = w.add(ObjectType::Placeable, "p", "", area, Vec3::new(2.0, 0.0, 0.0));
                w.placeable_mut(p).unwrap().use_points = vec![Vec3::new(2.0, 2.0, 0.0), Vec3::new(9.0, 0.0, 0.0)];
                (p, Vec3::new(2.0, 2.0, 0.0), Vec3::new(0.0, -1.0, 0.0))
            },
            false,
        ),
        (
            "a waypoint: its place, its orientation",
            |w, area, _| {
                let at = Vec3::new(-4.0, 6.0, 0.5);
                let wp = w.add(ObjectType::Waypoint, "wp", "", area, at);
                w.place_mut(wp).unwrap().orientation = Vec3::new(0.6, -0.8, 0.0);
                (wp, at, Vec3::new(0.6, -0.8, 0.0))
            },
            true,
        ),
        (
            "an item: its personal space along its orientation",
            |w, area, mover| {
                let item = w.add(ObjectType::Item, "i", "", area, Vec3::new(1.0, 1.0, 0.0));
                w.place_mut(item).unwrap().orientation = Vec3::Y;
                let space = per_space(w, &crate::game::NoTables, mover);
                (item, Vec3::new(1.0, 1.0 + space, 0.0), Vec3::new(0.0, -1.0, 0.0))
            },
            false,
        ),
    ];
    for (case, setup, draws_nothing) in cases {
        let (mut w, f) = party(1, Vec3::ZERO);
        let area = w.place(f[0]).unwrap().area;
        let (target, want, facing) = setup(&mut w, area, f[0]);
        let stream = *w.random();
        let mut fns = functions(&mut w);
        let (spot, faces) = jump_spot(&mut fns.game, f[0], target).unwrap();
        assert!(near(spot, want), "{case}: {spot:?}");
        assert!(faces.is_some_and(|v| near(v, facing)), "{case}: {faces:?}");
        if draws_nothing {
            assert_eq!(*fns.game.world.random(), stream, "{case}: nothing drawn");
        }
    }
}
