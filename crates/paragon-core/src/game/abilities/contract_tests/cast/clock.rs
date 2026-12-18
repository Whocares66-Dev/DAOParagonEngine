//! Live ability steps on the actor's timer.

use super::*;
use crate::ai::move_update::PathContext;
use crate::game::carry_out::sub_actions::{Entry, SubAction, SubActionList};
use crate::game::carry_out::tests::Bare;
use crate::game::carry_out::{StepCx, step_commands};
use crate::game::cast::use_ability::{UseAbility, UseStep};
use crate::game::commands::{SUBACTION_AIM_WAIT, SUBACTION_ANIMATION};

/// Start an aimed talent at Pending, or an ordinary spell at UseAbility.
fn ready(aimed: bool) -> (World, u32, Bare, TableRows) {
    let mut world = World::default();
    let (caster, target, mut state) = casting(&mut world, CastPhase::Approach);
    world.set_dead_for_test(caster, false);
    world.set_dead_for_test(target, false);
    world.orders_mut(caster).unwrap().command_result = 1;
    state.vector = RECORD_POINT;
    state.point = -Vec3::X;
    state.row.flags = i32::from(aimed);
    state.row.cast_anim = if aimed { 0 } else { CAST_ROW };
    let rows = TableRows::default()
        .int(abi_base::ID, "CastAnim", 1, state.row.cast_anim)
        .int(abi_base::ID, "Flags", 1, state.row.flags)
        .text(crate::tables::anim_base::ID, "AnimName", AIM, "aim")
        .text(crate::tables::anim_base::ID, "AnimName", FIRE, "fire")
        .with(&SPELL_ROW);
    let step = UseAbility {
        step: if aimed { UseStep::Pending } else { UseStep::Cast },
        casting: state,
    };
    world.orders_mut(caster).unwrap().sub_actions =
        SubActionList::of(vec![Entry::new(SubAction::Use(Box::new(step)), true)]);
    let mut host = Bare::default();
    host.carrier.orientation = Some(Vec3::X);
    world.clock_mut().now = 9.95;
    world.update_object_timer(caster);
    (world, caster, host, rows)
}

/// StepCommands consumes the grant from the actor's timer, measured between whole millisecond stamps.
fn update(world: &mut World, caster: u32, host: &mut Bare, rows: &dyn Data, now: f64) {
    let frame_ms = ((now - world.clock().now) * 1000.0) as f32;
    world.clock_mut().now = now;
    let update_ms = world.update_object_timer(caster);
    rule_on(world, Some(rows), None, |f| {
        let mut cx = StepCx {
            game: &mut f.game,
            ctx: PathContext {
                scene: None,
                focus: None,
            },
            object: caster,
            now: now as f32,
            frame_ms,
            update_ms,
        };
        step_commands(&mut cx, host);
    });
    host.carrier.hear_plays(world, caster);
}

/// MoveUpdate requests a stop on entering range (0x007A9770). When the caster already
/// faces its target, PlayAnimation (37) drops that walk in the same step (0x007A4636).
#[test]
fn the_cast_clip_drops_the_approach_stop_on_its_first_run() {
    use crate::ai::movement::Motion;
    use crate::ai::pathfinding::grid::WalkGrid;
    use crate::game::carry_out::use_approach;

    let (mut world, caster, mut host, rows) = ready(false);
    let list = &mut world.orders_mut(caster).unwrap().sub_actions;
    let SubAction::Use(step) = &list.entries()[0].action else {
        unreachable!()
    };
    let mut state = step.casting.clone();
    let target = state.target;
    state.moves = UseMoves {
        approach: true,
        turn: true,
    };
    let walk = Entry::giving_way(use_approach(&state).unwrap());
    *list = SubActionList::of(std::iter::once(walk).chain(UseAbility::started(state)).collect());
    crate::test_support::give_walk_grid(&mut world, caster, WalkGrid::test_grid(vec![0; 400], 20));
    host.carrier.clips.insert(CAST_ROW, 1.0);
    host.carrier.step_ms = 1000;
    host.here = Vec3::new(2.25, 2.25, 0.0);
    world.move_place(caster, Some(host.here), Some(Vec3::X));
    world.move_place(target, Some(host.here + Vec3::X * 4.0), None);
    update(&mut world, caster, &mut host, &rows, 10.0);
    assert_eq!(host.controller.motion, Motion::Moving);
    assert!(host.carrier.played.is_empty());

    // The drawn body has entered its one-metre band, still facing the target.
    host.here += Vec3::X * 3.25;
    world.move_place(caster, Some(host.here), None);
    update(&mut world, caster, &mut host, &rows, 10.05);
    assert_eq!(host.carrier.played, [CAST_ROW]);
    assert!(host.carrier.asked.contains(&"drop_walk"));
    host.carrier.asked.clear();
    update(&mut world, caster, &mut host, &rows, 10.1);
    assert!(!host.carrier.asked.contains(&"drop_walk"));
    assert_eq!(host.carrier.played, [CAST_ROW]);
}

/// PlayAnimation tests RemainingMs after RunCurrentCommand counts the owner's grant
/// (0x007A464E, 0x0073CC1A). The stamps differ by 125 ms despite only 124.2 ms of elapsed time.
#[test]
fn a_cast_finishes_on_its_last_granted_millisecond() {
    let (mut world, caster, mut host, rows) = ready(false);
    host.carrier.clips.insert(CAST_ROW, 0.156);
    host.carrier.step_ms = 156; // Flag 3 subtracts 31 ms of blend.
    update(&mut world, caster, &mut host, &rows, 10.0009);
    let cast = &world.orders(caster).unwrap().sub_actions.entries()[0];
    assert_eq!(
        (cast.action.number(), cast.spent_ms, cast.length_ms),
        (SUBACTION_ANIMATION, 0, 125)
    );

    update(&mut world, caster, &mut host, &rows, 10.1251);
    assert!(world.finished(caster), "the 125/125 ms play must leave the queue");
}

/// QueueAimFireIfSeen (0x007A4E95) scales Aim to the attack time before the wait begins.
#[test]
fn an_aim_plays_for_the_scripts_attack_time() {
    for (duration, speed, length_ms) in [(Some(2.0), 0.5, 2000), (None, 1.0, 1000), (Some(0.0), 1.0, 1000)] {
        let (mut world, caster, mut host, rows) = ready(true);
        let combat = &mut world.creature_data_mut(caster).combat;
        if let Some(seconds) = duration {
            combat.set_attack_duration(seconds);
        }
        combat.set_aim_loop_duration(0.5);
        host.clips.extend([(AIM, 1.0), (FIRE, 0.75)]);
        host.carrier.clips.clone_from(&host.clips);
        update(&mut world, caster, &mut host, &rows, 10.0);

        assert_eq!(host.carrier.speeds, [(AIM, speed)], "{duration:?}");
        let steps = world.orders(caster).unwrap().sub_actions.entries();
        let [aim, wait, fire] = steps else {
            panic!("expected Aim, AimWait and Fire")
        };
        assert_eq!((aim.spent_ms, aim.length_ms), (0, length_ms), "{duration:?}");
        assert_eq!(wait.action.number(), SUBACTION_AIM_WAIT);
        assert_eq!(fire.action.number(), SUBACTION_ANIMATION);
    }
}

/// A blocked ray prevents the entire shot (0x007A4E32).
#[test]
fn an_aimed_talent_cannot_fire_at_an_unseen_target() {
    use crate::test_support::{Collision, Fixture};

    let (mut world, caster, mut host, rows) = ready(true);
    host.clips.extend([(AIM, 1.0), (FIRE, 0.75)]);
    host.carrier.clips.clone_from(&host.clips);
    let blocked = Fixture::default().tables(rows).collision(Collision {
        attack_line_of_sight: Some(false),
        ..Default::default()
    });
    update(&mut world, caster, &mut host, &blocked, 10.0);
    assert!(host.carrier.played.is_empty());
    assert!(world.orders(caster).unwrap().sub_actions.entries().is_empty());
}

/// CanUseAbility (0x0071D155) checks for 7 or 37 at the front. The wait between Aim
/// and Fire is 6.
#[test]
fn aim_wait_does_not_count_as_conjuring() {
    let (mut world, caster, mut host, rows) = ready(true);
    world.creature_data_mut(caster).combat.set_aim_loop_duration(1.0);
    host.clips.extend([(AIM, 1.0), (FIRE, 1.0)]);
    host.carrier.clips.clone_from(&host.clips);
    update(&mut world, caster, &mut host, &rows, 10.0);
    assert_eq!(world.orders(caster).unwrap().conjuring(), Some(1));
    for tick in 1..=5 {
        update(&mut world, caster, &mut host, &rows, 10.0 + f64::from(tick) * 0.25);
    }
    let orders = world.orders(caster).unwrap();
    assert_eq!(orders.sub_actions.front_type(), Some(SUBACTION_AIM_WAIT));
    assert_eq!(orders.conjuring(), None);
}

/// PlayAnimation divides whole milliseconds and truncates (0x007A449F..0x007A44AC).
/// 1200 / 1.2f is just below 1000. The remaining millisecond starts AimWait in
/// the same update, so a target killed at this boundary must cancel the shot.
#[test]
fn a_scaled_draw_with_one_millisecond_left_checks_the_target_immediately() {
    let (mut world, caster, mut host, rows) = ready(true);
    host.clips.extend([(AIM, 1.2), (FIRE, 0.75)]);
    host.carrier.clips.clone_from(&host.clips);
    let combat = &mut world.creature_data_mut(caster).combat;
    combat.set_attack_duration(1.0);
    combat.set_aim_loop_duration(0.5);
    update(&mut world, caster, &mut host, &rows, 10.0);
    for tick in 1..=3 {
        update(&mut world, caster, &mut host, &rows, 10.0 + f64::from(tick) * 0.25);
    }
    let target = world.orders(caster).unwrap().current.as_ref().unwrap().object(0);
    world.set_dead_for_test(target, true);
    update(&mut world, caster, &mut host, &rows, 11.0);
    assert_eq!(
        world.command_ends(caster).last().map(|end| end.status),
        Some(crate::game::combat::attack::TARGET_DESTROYED)
    );
}
