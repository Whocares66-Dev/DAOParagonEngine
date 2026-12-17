use super::*;
use crate::game::combat::projectile::{Flying, LONGEST_FLIGHT};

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

/// When the host asks what to draw, the projectile manager shall answer a flying projectile in no area under any area
/// shown, one in an area only while it is shown, and never a held one. [AddModelToArea 0x007E69B0 from Start
/// 0x007E8731]
#[test]
fn a_flying_projectile_is_drawn_in_its_area_or_in_none() {
    struct Case {
        case: &'static str,
        id: u32,
        shown: Option<u32>,
        drawn: bool,
    }

    const ROW: i32 = 5;
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let other = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let me = w.add(ObjectType::Placeable, "catapult", "c", area, Vec3::ZERO);
    let to = Vec3::new(0.0, 1.0, 0.0);
    let scripts = rule(&mut w, None, |f| fire_at(f, ROW, to, me)).0;
    let placeables = added_projectile(&mut w, ROW, area, Vec3::ZERO, |p| p.phase = Phase::Flying);
    let held = added_projectile(&mut w, ROW, area, Vec3::ZERO, |_| {});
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
        let area = w.place(id).map_or(OBJECT_INVALID, |at| at.area);
        let by_creature = |p: &Projectile| w.get(p.owner).is_some_and(|o| o.kind == ObjectType::Creature);
        let asked = w
            .projectile(id)
            .is_some_and(|p| drawn_projectile(p, area, shown, by_creature(p)));
        assert_eq!(asked, drawn, "{case}");
    }
}

/// When the projectile manager updates, the projectile manager shall never move, launch or land a held projectile.
/// [CProjectile::Update 0x007E9630: the jump table at 0x007E9659]
#[test]
fn a_held_projectile_is_not_flown() {
    let (mut w, id, _) = straight(Vec3::new(0.6, 0.0, 0.0), false);
    for _ in 0..3 {
        clear_frame(&mut w);
    }
    let p = w.projectile(id).unwrap();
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
        if landed > 0 {
            assert!(
                w.projectile(id).is_some_and(|p| p.phase == Phase::Removed),
                "{case}: landed projectile enters Removed phase until the next update"
            );
        } else {
            assert_eq!(w.get(id).is_none(), gone, "{case}");
        }
        if !gone {
            let at = w.projectile(id).unwrap().flying.at;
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

/// When a shooting placeable's loaded projectile is launched, the projectile shall leave from the placeable's crust
/// hook 2 with that node's turn, the constructor's hook no placeable load writes; a creature's attack holds its arrow
/// at `Prop01` (hook 0). [CProjectile::CProjectile 0x007E8410: `mov [esi+0x4b4], 2` at 0x007E8540;
/// CCPlaceable::OnAnimEventProjectileLoad 0x00751410 writes no +0x4B4; GetCasterHoldNode 0x007E6DA0; Launch 0x007E80E0]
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
    let id = added_projectile(&mut w, 7, area, Vec3::ZERO, |p| {
        p.owner = ballista;
    });
    assert_eq!(caster_hold_node(&w, ballista, 2), Some((HOOK_2, quarter())));
    rule(&mut w, None, |f| launch_projectile(&mut f.game, id));
    let p = w.projectile(id).unwrap();
    assert_eq!(
        p.flying,
        Flying::released_from(HOOK_2, quarter(), 0.0),
        "the hook's place and turn"
    );
    assert!(near(position_of(&w, id), HOOK_2));
    assert_eq!(p.phase, Phase::Flying);
}

/// While a projectile is held its weapon trails shall be off, in flight on, from its arrival off; and a projectile with
/// a crust effect shall never trail. [CProjectile::SetWeaponTrailsActive 0x007E7FC0: nothing where the effect handle
/// +0x484 is set (0x007E7FE2); Start 0x007E8700 pushes 0 (0x007E879B), Launch 0x007E80E0 1, Arrive 0x007E90B0 0]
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
/// manager shall remove every projectile, held or flying, with no impact then or at any later update, and tell the host
/// to drop every drawing of one. [`ClearProjectiles` 0x00442940 = `RemoveAllProjectiles` 0x006799A0: `RemoveProjectile`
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
            p = rule(w, Some(&Projectiles), |f| fire_at(f, 3, to, me)).0;
        },
        42,
        |w| clear_frame_of(w, FRAME),
    );
    trace.within_updates(41, 41, &(me, attack_impact::KIND, p));
    assert_eq!(trace.count(&(me, attack_impact::KIND, p)), 1);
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
    assert_eq!((*to, e.kind, e.creator), (me, attack_impact::KIND, h));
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
        let (mut w, shot, _) = fired_by_placeable(|f, me| fire_at(f, row, Vec3::new(0.0, 20.0, 0.0), me));
        frames_to(&mut w, if lands { 10.0 } else { FRAME });
        let found = due(&mut w);
        assert!(w.get(shot).is_none(), "{case}: gone");
        if lands {
            let [(_, _, e)] = &found[..] else {
                panic!("{case}: {found:?}")
            };
            assert_eq!((e.kind, e.creator), (attack_impact::KIND, shot), "{case}");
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
