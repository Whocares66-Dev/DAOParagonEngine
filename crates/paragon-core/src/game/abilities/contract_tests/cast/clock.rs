//! Live ability steps and the records an immediate save would write.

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
fn update(world: &mut World, caster: u32, host: &mut Bare, rows: &TableRows, now: f64) {
    let frame_ms = ((now - world.clock().now) * 1000.0) as f32;
    world.clock_mut().now = now;
    let update_ms = world.update_object_timer(caster);
    rule_with(world, rows, |f| {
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
}

/// PlayAnimation tests RemainingMs after RunCurrentCommand counts the owner's grant
/// (0x007A464E, 0x0073CC1A). The stamps differ by 125 ms despite only 124.2 ms of elapsed time.
#[test]
fn a_cast_finishes_on_its_last_granted_millisecond() {
    let (mut world, caster, mut host, rows) = ready(false);
    host.carrier.clips.insert(CAST_ROW, 0.156);
    host.carrier.step_ms = 156; // Flag 3 subtracts 31 ms of blend.
    update(&mut world, caster, &mut host, &rows, 10.0009);
    let (_, _, steps) = world.saved_commands(caster, &|_, _| None);
    let cast = &steps.as_ref().unwrap()[0];
    assert_eq!(
        (cast.kind, cast.elapsed_ms, cast.length_ms),
        (SUBACTION_ANIMATION, 0, 125)
    );

    update(&mut world, caster, &mut host, &rows, 10.1251);
    assert!(world.finished(caster), "the 125/125 ms play must leave the queue");
}

/// CanUseAbility (0x0071D155) checks for 7 or 37 at the front. The wait between Aim
/// and Fire is 6, so saving and reloading during it must leave that test unchanged.
#[test]
fn aim_wait_does_not_count_as_conjuring_before_or_after_load() {
    let (mut world, caster, mut host, rows) = ready(true);
    world.creature_data_mut(caster).combat.set_aim_loop_duration(1.0);
    host.clips.extend([(AIM, 1.0), (FIRE, 1.0)]);
    host.carrier.clips.clone_from(&host.clips);
    update(&mut world, caster, &mut host, &rows, 10.0);
    assert_eq!(world.orders(caster).unwrap().sub_actions.conjuring(), Some(1));
    for tick in 1..=5 {
        update(&mut world, caster, &mut host, &rows, 10.0 + f64::from(tick) * 0.25);
    }
    let live = world.orders(caster).unwrap().sub_actions.conjuring();
    let (queue, command, steps) = world.saved_commands(caster, &|_, _| None);
    let wait = &steps.as_ref().unwrap()[0];
    assert_eq!(wait.kind, SUBACTION_AIM_WAIT);
    assert!(wait.data.is_flag_set(0));

    let mut after = World::default();
    let (restored, _, _) = casting(&mut after, CastPhase::Approach);
    after.load_commands(restored, command.as_ref(), &queue, steps);
    let loaded = after.orders(restored).unwrap().sub_actions.conjuring();
    assert_eq!((live, loaded), (None, None));
}

/// A save during Aim retains the script's attack speed. The wait takes its duration
/// at dispatch and keeps it on subsequent loads, even after losing the target.
#[test]
fn a_saved_aimed_ability_resumes_the_shot_at_its_current_step() {
    let (mut world, caster, mut host, rows) = ready(true);
    host.clips.extend([(AIM, 1.0), (FIRE, 0.75)]);
    host.carrier.clips.clone_from(&host.clips);
    host.step_lengths.insert(FIRE, 1.0); // Includes the 250 ms Withdraw.
    world.creature_data_mut(caster).combat.set_attack_duration(0.5);
    update(&mut world, caster, &mut host, &rows, 10.0);
    let (queue, command, steps) = world.saved_commands(caster, &|_, _| None);
    let [aim, wait, fire] = steps.as_deref().unwrap() else {
        panic!("missing shot {steps:?}")
    };
    assert_eq!([aim.kind, wait.kind, fire.kind], [37, 6, 37]);
    assert_eq!(aim.data.ints()[0], AIM);
    assert_eq!(aim.data.floats()[3], 2.0);
    assert_eq!(aim.length_ms, 500);
    assert_eq!(wait.data.vectors(), [RECORD_POINT]);
    assert!(!wait.data.is_flag_set(0));
    let target = wait.data.objects()[0];
    assert_eq!(fire.data.ints()[0], FIRE);
    world.load_commands(caster, command.as_ref(), &queue, steps);
    world.creature_data_mut(caster).combat.set_aim_loop_duration(1.0);
    world.creature_data_mut(caster).combat.set_attack_duration(2.0);
    world.destroy(target).unwrap();
    for tick in 1..=4 {
        update(&mut world, caster, &mut host, &rows, 10.0 + f64::from(tick) * 0.25);
    }
    let (queue, command, steps) = world.saved_commands(caster, &|_, _| None);
    let [wait, fire] = steps.as_deref().unwrap() else {
        panic!("expected wait then fire {steps:?}")
    };
    assert_eq!((wait.kind, wait.elapsed_ms, wait.length_ms), (6, 250, 1000));
    assert_eq!(fire.elapsed_ms, 0);
    world.load_commands(caster, command.as_ref(), &queue, steps);
    world.creature_data_mut(caster).combat.set_aim_loop_duration(0.0);
    for tick in 1..=5 {
        update(&mut world, caster, &mut host, &rows, 11.0 + f64::from(tick) * 0.25);
    }
    let (_, _, steps) = world.saved_commands(caster, &|_, _| None);
    let [fire] = steps.as_deref().unwrap() else {
        panic!("expected fire {steps:?}")
    };
    assert_eq!((fire.kind, fire.elapsed_ms, fire.length_ms), (37, 250, 1000));
    assert_eq!(world.orders(caster).unwrap().sub_actions.conjuring(), Some(1));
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

/// Pending has already chosen the draw speed before Conjure. Reloading #7 and
/// #8 must neither rebuild the shot from new combat data nor discard it.
#[test]
fn loading_before_aim_keeps_the_queued_speed() {
    let (mut world, caster, mut host, rows) = ready(true);
    let list = &mut world.orders_mut(caster).unwrap().sub_actions;
    let SubAction::Use(pending) = &mut list.entries_mut()[0].action else {
        unreachable!()
    };
    pending.casting.row.conjure_anim = CONJURE_ANIM;
    pending.casting.conjure = 0.125;
    host.clips.extend([(AIM, 1.0), (FIRE, 0.75)]);
    host.carrier.clips.clone_from(&host.clips);
    world.creature_data_mut(caster).combat.set_attack_duration(2.0);
    update(&mut world, caster, &mut host, &rows, 10.0);
    let (queue, command, steps) = world.saved_commands(caster, &|_, _| None);
    let queued = steps.as_deref().unwrap();
    assert_eq!(queued.iter().map(|s| s.kind).collect::<Vec<_>>(), [7, 8, 37, 6, 37]);
    assert_eq!(queued[2].data.floats()[3], 0.5);
    world.load_commands(caster, command.as_ref(), &queue, steps);
    world.creature_data_mut(caster).combat.set_attack_duration(1.0);
    update(&mut world, caster, &mut host, &rows, 10.25);
    let (_, _, steps) = world.saved_commands(caster, &|_, _| None);
    let [aim, wait, fire] = steps.as_deref().unwrap() else {
        panic!("missing shot {steps:?}")
    };
    assert_eq!([aim.kind, wait.kind, fire.kind], [37, 6, 37]);
    assert_eq!((aim.data.ints()[0], aim.length_ms), (AIM, 2000));
}
