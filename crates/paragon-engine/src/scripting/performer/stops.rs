//! The performer's stops: a controller stopped hard, its state put to zero.

use bevy::prelude::*;

/// Part of `MovementController::HardStop` (0x00A63AF0) (core's `MovementController::hard_stop`): the host's clips and
/// root motion as the controller goes idle at once, with no clip left (`SetState(0)`, then
/// `MovementAnimController::HardStop` 0x00A6BE10: `SetMode(1, 0)`, tree weights zeroed, leaf clips stopped). Here: the
/// path retained, the motion idle, the start, stop or turn clip let go (`held`) and that clip's root motion ended:
/// `SetMode(1, 0)` enters idle from a transition, `OnEnterIdleMode` (0x00A6B6C0) calls `ClearTransition` (0x00A6B6ED),
/// which resets the root motion (`RootMotion::Reset` 0x00A65CF0, at 0x00A6A2D2) only where its held clip is the
/// controller's transition clip (0x00A6A2CA): a knockback's, a lunge's or a placed clip's root motion runs on. A
/// creature's death does the same: `SEffectsHolder_OnDeath` (0x006B3620) calls `MovementController::HardStop` at
/// 0x006B363B.
pub(crate) fn hard_stop(commands: &mut Commands, entity: Entity, walker: &mut crate::world::level::Walker) {
    let held = walker.anim.held().map(|h| (h.node, h.row));
    walker.hard_stop();
    let enter_idle = walker.anim.take_enter() == Some(paragon_core::ai::movement::transition::EndsIn::Idle);
    if let Some((_, row)) = held {
        crate::creature::root_motion::with_record(commands, entity, move |record| {
            if record.clip_row() == Some(row) {
                record.reset();
            }
        });
    }
    // `MovementAnimController::HardStop` (0x00A6BE10) -> `StopLeafClips` (0x00A69AA0) -> `AnimBase::StopClipGroup`
    // (0x00A60740): stop all active locomotion leaves immediately so a dead or bound creature never keeps playing a
    // walk, run, lean, or strafe leaf underneath `DIE`/`DEAD` or a cutscene pose.
    commands.entity(entity).queue_silenced(move |mut e: EntityWorldMut| {
        // A cut or death can stop a creature that gets no further movement updates. Apply the controller's
        // one idle enter here, before StopLeafClips. The existing row guard leaves a cast or death row alone.
        if enter_idle
            && let Some(pause) = e
                .get::<super::Performer>()
                .map(|p| {
                    p.clips
                        .get(&crate::creature::clipset::PAUSE_ROW)
                        .map_or(p.pause, |&(node, _)| node)
                })
                .or_else(|| e.get::<crate::world::level::Walker>()?.pause)
            && let Some(mut rows) = crate::creature::clipset::rows_in(e.world(), entity).cloned()
            && let Ok((mut player, mut set)) =
                e.get_components_mut::<(&mut AnimationPlayer, &mut crate::creature::clipset::ClipSet)>()
            && let Some(active) = set.enter_idle(&mut rows, &mut player, pause, super::MOVE_BLEND)
        {
            active.repeat();
            let holder = crate::creature::clipset::rows_holder(entity, e.get::<crate::scripting::Draws>());
            e.world_scope(|world| {
                world.entity_mut(holder).insert(rows);
            });
        }
        let mut nodes = e
            .get::<crate::world::level::Walker>()
            .map_or_default(|w| w.locomotion_nodes(e.get::<crate::scripting::performer::Performer>()));
        if let Some(movement) = e
            .get::<crate::scripting::performer::Performer>()
            .and_then(|p| p.movement.as_ref())
        {
            for node in movement.all_locomotion_nodes() {
                if !nodes.contains(&node) {
                    nodes.push(node);
                }
            }
        }
        if let Some((held, _)) = held
            && !nodes.contains(&held)
        {
            nodes.push(held);
        }
        if let Ok((mut player, mut set)) =
            e.get_components_mut::<(&mut AnimationPlayer, &mut crate::creature::clipset::ClipSet)>()
        {
            set.stop_movement_leaves(&mut player, &nodes);
        } else if let Some(mut player) = e.get_mut::<AnimationPlayer>() {
            for node in nodes {
                player.stop(node);
            }
        }
    });
}

/// `MovementController::SetState(0)` alone (0x00A63800): the controller idle with its target and speed zeroed, and the
/// animation controller told, which settles to its idle on its next update (`UpdateNoMotion` 0x00A6BCC0: a stop or turn
/// clip held is let go for the pause, a start not locked drops to a stop; `Walker::drop_walk`).
pub(crate) fn state_zero(walker: &mut crate::world::level::Walker) {
    walker.drop_walk();
}

#[cfg(test)]
mod run_tests {
    use super::*;
    use crate::scripting::performer::tests_support::figure_of_row;

    /// 0x00A63D28: a new row (a shape taken) asks the hard stop (`HardStop` 0x00A63AF0), which leaves the controller
    /// idle while retaining the path and current waypoint.
    #[test]
    fn only_a_new_appearance_row_stops_the_walk() {
        let mut performer = figure_of_row(1);
        assert!(
            performer.refigure(figure_of_row(9), |_, _| None),
            "a shape taken stops the walk"
        );
        let mut walker = crate::world::level::Walker {
            controller: paragon_core::ai::movement::movement_controller::MovementController {
                path: vec![paragon_core::math::Vec3::ZERO, paragon_core::math::Vec3::X],
                next: 1,
                motion: paragon_core::ai::movement::Motion::Moving,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut world = World::new();
        let entity = world.spawn_empty().id();
        hard_stop(&mut world.commands(), entity, &mut walker);
        world.flush();
        assert_eq!(
            walker.path,
            [paragon_core::math::Vec3::ZERO, paragon_core::math::Vec3::X]
        );
        assert_eq!(walker.next, 1);
        assert!(!walker.is_walking());
        assert_eq!(walker.motion, paragon_core::ai::movement::Motion::Idle);
    }

    /// `MovementController::HardStop` (0x00A63AF0) -> `MovementAnimController::HardStop` (0x00A6BE10) ->
    /// `StopLeafClips` (0x00A69AA0): stops active strafe/walk/run leaves on `AnimationPlayer` and clears movement
    /// shares so a dead creature never stays stuck in a walking loop underneath `DIE`/`DEAD`.
    #[test]
    fn hard_stop_stops_active_locomotion_leaves_and_clears_shares() {
        let mut app = App::new();
        let pause = AnimationNodeIndex::new(1);
        let walk = AnimationNodeIndex::new(2);
        let strafe_f = AnimationNodeIndex::new(10);
        let strafe_b = AnimationNodeIndex::new(13);
        let die = AnimationNodeIndex::new(30);

        let mut walker = crate::world::level::Walker {
            pause: Some(pause),
            walk: Some(walk),
            strafe: Some(crate::world::level::hero::StrafeClips {
                nodes: [
                    strafe_f,
                    AnimationNodeIndex::new(11),
                    AnimationNodeIndex::new(12),
                    strafe_b,
                    AnimationNodeIndex::new(14),
                    AnimationNodeIndex::new(15),
                ],
                speed: 2.5,
                clip_speed: 2.5,
            }),
            ..Default::default()
        };
        walker
            .anim
            .set_mode(paragon_core::ai::movement::anim_controller::Mode::Motion);
        walker
            .anim
            .add_share(walk, paragon_core::ai::movement::MoveShare::Walk { blended: false });

        let mut player = AnimationPlayer::default();
        let mut set = crate::creature::clipset::ClipSet::new();
        let mut rows = paragon_core::animation::playing::PlayingRows::default();
        set.play_movement(&mut rows, &mut player, strafe_f, std::time::Duration::ZERO)
            .repeat();
        player.play(strafe_b).repeat().set_weight(10_000.0);
        player.play(walk).repeat().set_weight(1.0);
        set.set_movement_leaves(&[strafe_f, strafe_b, walk]);
        set.set_strafe_shares(&[(strafe_f, 0.0), (strafe_b, 1.0)], true);

        let entity = app.world_mut().spawn((walker, player, set, rows)).id();
        app.add_systems(
            Update,
            move |mut commands: Commands, mut q: Query<&mut crate::world::level::Walker>| {
                if let Ok(mut w) = q.get_mut(entity) {
                    hard_stop(&mut commands, entity, &mut w);
                }
            },
        );
        app.update();

        let walker = app.world().get::<crate::world::level::Walker>(entity).unwrap();
        assert!(walker.anim.shares().is_empty(), "hard_stop clears movement shares");
        let player = app.world().get::<AnimationPlayer>(entity).unwrap();
        assert!(
            player.animation(pause).is_some(),
            "the stop plays its pause without a walk update"
        );
        assert!(player.animation(strafe_f).is_none(), "strafe_f stopped");
        assert!(player.animation(strafe_b).is_none(), "strafe_b stopped");
        assert!(player.animation(walk).is_none(), "walk stopped");

        // Now playing DIE starts cleanly with zero residual locomotion leaves.
        let (mut player, mut set, mut rows) = app
            .world_mut()
            .query::<(
                &mut AnimationPlayer,
                &mut crate::creature::clipset::ClipSet,
                &mut paragon_core::animation::playing::PlayingRows,
            )>()
            .get_mut(app.world_mut(), entity)
            .unwrap();
        set.play(&mut rows, &mut player, 2, die, std::time::Duration::from_millis(200));
        assert!(player.animation(die).is_some());
        assert!(player.animation(strafe_b).is_none());
    }

    /// Playing a non-movement row (`DIE`, `PAUSE`, etc.) while companion strafe leaves are active at share-scaled
    /// weights (e.g. `10000.0`) releases those leaves with clamped starting weight (`<= 1.0`) and clears `shares` so
    /// the incoming animation is never swamped.
    #[test]
    fn non_movement_play_fades_companion_strafe_leaves_without_share_weight_spike() {
        let strafe_f = AnimationNodeIndex::new(10);
        let strafe_b = AnimationNodeIndex::new(13);
        let die = AnimationNodeIndex::new(30);
        let mut player = AnimationPlayer::default();
        let mut set = crate::creature::clipset::ClipSet::new();
        let mut rows = paragon_core::animation::playing::PlayingRows::default();
        set.play_movement(&mut rows, &mut player, strafe_f, std::time::Duration::ZERO)
            .repeat();
        player.play(strafe_b).repeat().set_weight(10_000.0);
        set.set_movement_leaves(&[strafe_f, strafe_b]);
        set.set_strafe_shares(&[(strafe_f, 0.0), (strafe_b, 1.0)], true);

        set.play(&mut rows, &mut player, 2, die, std::time::Duration::from_millis(200));
        assert!(set.is_releasing(strafe_f), "main strafe leaf releasing");
        assert!(set.is_releasing(strafe_b), "companion strafe leaf releasing");
        assert!(set.shares().is_empty(), "movement shares cleared on non-movement play");

        // Advance past the 200ms blend: both strafe leaves must reach 0 and expire cleanly.
        let mut test_app = App::new();
        test_app.add_systems(
            Update,
            (crate::creature::clipset::advance, crate::creature::clipset::expire).chain(),
        );
        let mut time = Time::<()>::default();
        time.advance_by(std::time::Duration::from_millis(250));
        test_app.insert_resource(time);
        let entity = test_app.world_mut().spawn((player, set, rows)).id();
        test_app.update();
        let player = test_app.world().get::<AnimationPlayer>(entity).unwrap();
        assert!(player.animation(strafe_f).is_none(), "strafe_f expired after blend");
        assert!(player.animation(strafe_b).is_none(), "strafe_b expired after blend");
        assert!(player.animation(die).is_some(), "DIE remains active");
    }
}
