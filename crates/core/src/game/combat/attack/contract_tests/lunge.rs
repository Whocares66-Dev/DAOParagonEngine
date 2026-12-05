//! The attack's requirements: the swing's lunge to its ring place, and a large creature's strike to the side
//! (`CSSubActionHandler::Swing` 0x007A8A8E..0x007A8BA7, `StartRootMotionLunge` 0x006A3C50, `AttackPrepare` 0x007A6150).

use super::*;
use crate::game::combat::attack::swing::{FLAG_MOVEMENT_DISABLED, LUNGE_CONE, swing_lunge, turn_attack_wanted};
use crate::game::combat::attack::tests_support::fight as scripted;
use crate::game::combat::melee_ring::{RingFit, striking_point};
use crate::game::effects::EffectData;
use crate::game::swing::NO_SPACE;
use crate::math::{Quat, Vec2};
use crate::world::World;
use crate::world::game::human_spaces;
use crate::world::state::object::ObjectType;

/// Where the scripted scene's attacker stands for a lunge: 1.9 m off along -x from the origin, its target 2 m along +x
/// from the origin, so 3.9 m apart; facing +x (the engine angle -90).
const OFF_THE_PLACE: Vec3 = Vec3::new(-1.9, 0.0, 0.0);
const FACING_THE_TARGET: f32 = -90.0;

/// Every point fits, at the ground's height `height`.
fn ground(height: f32) -> impl Fn(Vec2, f32) -> Option<f32> {
    move |_, _| Some(height)
}

/// The scripted scene with its attacker off its ring place facing the target.
fn lunger() -> (World, u32, u32) {
    let (mut w, _, a, t) = scripted(HIT, 0);
    w.place_mut(a).unwrap().position = OFF_THE_PLACE;
    w.place_mut(a).unwrap().set_facing(FACING_THE_TARGET);
    (w, a, t)
}

/// The swing's lunge of `a` at `t` over ground that fits everywhere at `height`.
fn lunge_over(w: &mut World, a: u32, t: u32, height: f32) -> Result<Option<Vec3>, i32> {
    let fits = ground(height);
    swing_lunge(w, &crate::world::game::HUMAN_SPACES, a, t, RingFit::By(&fits))
}

/// When a swing's clip begins at a creature not lunging back, the attack command shall immediately lunge to the ring
/// place if the attacker is over 0.25 m off it, facing within 30 degrees, not rooted. [Swing 0x007A8AA7, 0x007A8AB4,
/// 0x007A8AC7, 0x007A8AD2, 0x007A8B31, 0x007A8B41, 0x007A8B8E, 0x007A8B9C; StartRootMotionLunge 0x006A3C50, 0x006A3C64]
#[test]
fn a_swing_lunges_to_its_ring_place_when_off_it_and_facing_it() {
    /// What a case changes from the lunger's scene.
    #[derive(Clone, Copy, Debug)]
    enum Case {
        AsIs,
        TargetLungingBack,
        TargetAttackingAnother,
        AtAPlaceable,
        FacingAway,
        Off(f32),
        Flags(i32),
        HighTarget,
    }
    /// Fixture: a flag of the effects other than DISABLE_MOVEMENT.
    const OTHER_FLAG: i32 = FLAG_MOVEMENT_DISABLED << 1;
    /// Fixture: a target high enough that the way from the ring place to its striking point is steeper than the cone.
    const HIGH: f32 = 3.0;
    // (case, what changes, lunges)
    #[rustfmt::skip]
    let cases = [
        ("off its place, facing the target", Case::AsIs, true),
        ("the target lunging back at it", Case::TargetLungingBack, false),
        ("the target attacking another", Case::TargetAttackingAnother, true),
        ("at a placeable", Case::AtAPlaceable, false),
        ("facing away", Case::FacingAway, false),
        ("29 degrees off", Case::Off(29.0), true),
        ("29 degrees off the other way", Case::Off(-29.0), true),
        ("31 degrees off", Case::Off(31.0), false),
        ("31 degrees off the other way", Case::Off(-31.0), false),
        ("rooted", Case::Flags(FLAG_MOVEMENT_DISABLED), false),
        ("rooted among other flags", Case::Flags(FLAG_MOVEMENT_DISABLED | OTHER_FLAG), false),
        ("another flag alone", Case::Flags(OTHER_FLAG), true),
        ("a target high above: the cone on the ground", Case::HighTarget, true),
    ];
    for (case, change, lunges) in cases {
        let (mut w, a, mut t) = lunger();
        match change {
            Case::AsIs => {}
            Case::TargetLungingBack => {
                crate::test_support::creature_data_mut(w.get_mut(t).unwrap())
                    .combat
                    .set_attack_target(Some(a));
                crate::test_support::creature_data_mut(w.get_mut(t).unwrap())
                    .root_motion
                    .run_without_clip();
            }
            Case::TargetAttackingAnother => {
                crate::test_support::creature_data_mut(w.get_mut(t).unwrap())
                    .root_motion
                    .run_without_clip();
            }
            Case::AtAPlaceable => {
                let area = w.place(a).unwrap().area;
                t = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::new(2.0, 0.0, 0.0));
            }
            Case::FacingAway => w.place_mut(a).unwrap().set_facing(-FACING_THE_TARGET),
            Case::Off(degrees) => {
                let spot = lunge_over(&mut w, a, t, 0.0).unwrap().expect("a lunge");
                let way = striking_point(human_spaces(&mut w).game.world, t, OFF_THE_PLACE) - spot;
                crate::test_support::creature_data_mut(w.get_mut(a).unwrap())
                    .root_motion
                    .clear_flags();
                w.place_mut(a).unwrap().set_facing(way.to_angle() + degrees);
            }
            Case::Flags(flags) => w.effects_mut(a).unwrap().push(EffectData {
                flags,
                ..EffectData::default()
            }),
            Case::HighTarget => {
                w.place_mut(t).unwrap().position.z = HIGH;
                let at = w.place(a).unwrap().position;
                let spot = lunge_over(&mut w, a, t, 0.0).unwrap().expect("a lunge");
                let way = striking_point(human_spaces(&mut w).game.world, t, at) - spot;
                let steep = Vec3::X.angle_between_unit_degrees(way.normalized());
                assert!(steep > LUNGE_CONE, "{case}: the way is {steep} degrees off the level");
                crate::test_support::creature_data_mut(w.get_mut(a).unwrap())
                    .root_motion
                    .clear_flags();
            }
        }
        let got = lunge_over(&mut w, a, t, 0.0);
        assert_eq!(got.unwrap().is_some(), lunges, "{case}");
        assert_eq!(
            crate::test_support::creature_data(w.get(a).unwrap())
                .root_motion
                .is_lunging(),
            lunges,
            "{case}"
        );
        if matches!(change, Case::AsIs) {
            let spot = got.unwrap().unwrap();
            assert!(
                (spot.x - 2.0).hypot(spot.y) < 2.0,
                "{case}: the place is on the target's ring: {spot:?}"
            );
        }
    }
}

/// When a swing's clip begins with the attacker within 0.25 m of its ring place in all three axes, the attack command
/// shall never lunge; one under its place by a metre is off it. [Swing 0x007A8B31, 0x007A8B41]
#[test]
fn a_swing_never_lunges_from_its_ring_place() {
    /// Fixture: the ground's height where every ring place stands.
    const RAISED: f32 = 1.0;
    let (mut w, a, t) = lunger();
    let spot = lunge_over(&mut w, a, t, 0.0).unwrap().expect("a lunge");
    crate::test_support::creature_data_mut(w.get_mut(a).unwrap())
        .root_motion
        .clear_flags();
    w.place_mut(a).unwrap().position = spot;
    assert_eq!(lunge_over(&mut w, a, t, 0.0), Ok(None), "on its place");
    // The place stands on the cell's height: an attacker a metre under it is off it.
    let (mut w, a, t) = lunger();
    let spot = lunge_over(&mut w, a, t, RAISED).unwrap().expect("a lunge");
    assert!((spot.z - RAISED).abs() < 1e-6, "the place stands on the cell: {spot:?}");
    let under = Vec3::new(spot.x, spot.y, 0.0);
    w.place_mut(a).unwrap().position = under;
    crate::test_support::creature_data_mut(w.get_mut(a).unwrap())
        .root_motion
        .clear_flags();
    let way = striking_point(human_spaces(&mut w).game.world, t, under) - spot;
    w.place_mut(a).unwrap().orientation = Vec3::new(way.x, way.y, 0.0).normalized();
    assert!(
        lunge_over(&mut w, a, t, RAISED).unwrap().is_some(),
        "a metre under its place"
    );
}

/// If the target's rings give the lunging attacker no place, then the attack command shall immediately fail the swing
/// with -5. [Swing 0x007A8B0C]
#[test]
fn a_swing_with_no_ring_place_fails_with_minus_five() {
    let (mut w, a, t) = lunger();
    let nowhere = |_: Vec2, _: f32| -> Option<f32> { None };
    assert_eq!(
        swing_lunge(&mut w, &crate::world::game::HUMAN_SPACES, a, t, RingFit::By(&nowhere)),
        Err(NO_SPACE)
    );
}

/// After a swing's lunge starts, the attack command shall keep the attacker lunging until its command ends. [Swing
/// 0x007A8B9C; Commands::EndShared 0x00746900 clearing +0xEA]
#[test]
fn a_lunge_lasts_until_its_command_ends() {
    let (mut w, a, t) = lunger();
    assert!(lunge_over(&mut w, a, t, 0.0).unwrap().is_some());
    assert!(
        crate::test_support::creature_data(w.get(a).unwrap())
            .root_motion
            .is_lunging()
    );
    let done = w.orders_mut(a).unwrap().current.take().unwrap();
    w.end_shared_creature(a, &done, SUCCESSFUL);
    assert!(
        !crate::test_support::creature_data(w.get(a).unwrap())
            .root_motion
            .is_lunging()
    );
}

/// When an attack prepares its swing, the attack command shall immediately strike to the side, not turn, only for a
/// creature with turn attacks whose target is 45 to 135 degrees off its orientation. [AttackPrepare 0x007A6150:
/// 0x007A62C4, 0x007A62CB, 0x007A630F, 0x007A6342]
#[test]
fn only_a_creature_with_turn_attacks_strikes_to_the_side() {
    /// Fixture: the ogre's appearance row, the one with turn attacks.
    const OGRE: i32 = 47;
    const TURN_ATTACKS: Tables = Tables {
        ints: &[
            (crate::TABLE_APPEARANCE, "HasTurnAttacks", OGRE, 1),
            (crate::TABLE_APPEARANCE, "HasTurnAttacks", ANY, 0),
        ],
        ..Tables::NONE
    };
    // The target at (2, 0) from the attacker at the origin. (case, appearance, the attacker's orientation, a side
    // attack)
    let pitched = Quat::from_yaw_pitch_roll(-90.0, 60.0, 0.0).y_axis();
    assert!(
        (pitched.to_angle() + 90.0).abs() < 1e-3,
        "its bearing is still the target's"
    );
    /// How a case turns the attacker.
    #[derive(Clone, Copy, Debug)]
    enum Turned {
        Facing(f32),
        Orientation(Vec3),
    }
    #[rustfmt::skip]
    let cases = [
        ("90 degrees off", OGRE, Turned::Facing(0.0), true),
        ("ahead: a turn", OGRE, Turned::Facing(-90.0), false),
        ("behind: a turn", OGRE, Turned::Facing(90.0), false),
        ("45.5 degrees off", OGRE, Turned::Facing(-44.5), true),
        ("43 degrees off: a turn", OGRE, Turned::Facing(-47.0), false),
        ("pitched 60 degrees up at a target dead ahead", OGRE, Turned::Orientation(pitched), true),
        ("dead ahead, level", OGRE, Turned::Orientation(Vec3::X), false),
        ("no turn attacks", 1, Turned::Facing(0.0), false),
    ];
    for (case, appearance, turned, side) in cases {
        let (mut w, _, a, t) = scripted(HIT, 0);
        w.model_state_mut(a).unwrap().appearance = appearance;
        let o = w.place_mut(a).unwrap();
        match turned {
            Turned::Facing(degrees) => o.set_facing(degrees),
            Turned::Orientation(v) => o.orientation = v,
        }
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&TURN_ATTACKS);
        assert_eq!(turn_attack_wanted(f.game.world, f.game.tables(), a, t), side, "{case}");
    }
}
