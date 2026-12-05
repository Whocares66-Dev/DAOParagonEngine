//! The walk's start and stop transitions: their clips entered, cleared, and the locks and offsets they set.

use crate::creature::clipset::ClipSet;
use crate::creature::root_motion::{GadTotals, RecordView, TransitionPlay};
use crate::movement::transition::{ClipMotions, MvmtLock, SetOffset, SetTransition};
use crate::movement::walk::walk_system::reaches_walker;
use crate::scripting::rules;
use crate::world::level::{ClipTree, Install, Walker};
use bevy::ecs::system::SystemState;
use bevy::prelude::*;
use paragon_core::ai::movement::transition::{Held, Kind, start_translation_scale, stop_translation_scale};
use paragon_core::animation::playing::PlayingRows;
use std::sync::Arc;

/// A transition row's clip for a creature (its node in its graph, its `.gad` and the root motion's totals): none in
/// combat (the combat tree's `Transition` node is empty), none where its trees have no node for the row
/// (`PlayTransition` 0x00A6A300 falls back, `EndTransition` 0x00A6BF70), and none for a clip whose `.gad` moves nothing.
/// INFERRED (#169): such a clip would play without root motion in the game; none of the human tree's ten does.
pub(super) fn transition_clip(
    motions: &mut ClipMotions,
    install: Option<&Install>,
    performer: Option<&crate::scripting::performer::Performer>,
    tree: Option<&ClipTree>,
    row: i32,
) -> Option<(AnimationNodeIndex, Arc<daolib_sys::Gad>, GadTotals)> {
    let performer = performer.filter(|p| !p.in_combat())?;
    let &(node, _) = performer.clips.get(&row)?;
    let tree = tree?;
    let (gad, totals) = motions.of(&install?.0, tree.appearance, tree.gender, row)?;
    Some((node, gad, totals))
}

/// A walker's movement clips in its animation graph, apart from its controller: the walk and run cycles, the pause and
/// the run's lean pair (the `Walker`'s handles).
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct MoveClips {
    pub walk: Option<AnimationNodeIndex>,
    pub run: Option<AnimationNodeIndex>,
    pub pause: Option<AnimationNodeIndex>,
    pub run_lean: Option<(AnimationNodeIndex, AnimationNodeIndex)>,
}

/// A transition clip found for a creature: its node, its `.gad` and its totals.
type TransitionClip = (AnimationNodeIndex, Arc<daolib_sys::Gad>, GadTotals);

/// The nodes the move plays as the main clip or beside it: the walk and run cycles, the run's lean pair (`clips`) and the
/// transition clip that ended this frame (a start whose path ended under it, with no stop clip named, leaves it the main
/// clip, played out and held on its last pose).
pub(super) fn move_nodes(clips: &MoveClips, ended: Option<AnimationNodeIndex>) -> Vec<AnimationNodeIndex> {
    let lean = clips.run_lean.into_iter().flat_map(|(l, r)| [l, r]);
    [clips.walk, clips.run]
        .into_iter()
        .chain([ended])
        .flatten()
        .chain(lean)
        .collect()
}

/// Whether a move that has ended with no clip held leaves the pause to be played: the main clip is one of the move's own
/// (a cycle that is no longer played, so that the pose would stay where it was), not the pause already nor a clip a command
/// plays (a cast, a scripted animation), which the creature's commands hand back from.
pub(super) fn hands_back_to_pause(
    main: Option<AnimationNodeIndex>,
    pause: AnimationNodeIndex,
    moves: &[AnimationNodeIndex],
) -> bool {
    main.is_some_and(|m| m != pause && moves.contains(&m))
}

/// `MovementAnimController::ClearTransition` (0x00A6A2B0) for the clip `held`, which the controller has let go of (with
/// none held, +0x5C 0, nothing is done, 0x00A6A2B8: core's update does not call this). The root motion is reset only when its clip is the held row (0x00A6A2CA; a root motion of another clip, a
/// swing's or a victim's, is left to run), and the held clip's weight fades to 0 over the blend (`AnimBase::SetWeightById`
/// 0x00A5C840 with the blend time +0x50, [`MOVE_BLEND`](crate::scripting::performer::MOVE_BLEND)), by [`ClipSet::let_go`].
/// The clip that is the main one is faded by the play that follows each call here (`PlayTransition` 0x00A6A300, `EnterStop`:
/// [`ClipSet::play_transition`] lets the clip before it go, over the same blend or the left animation's), so `let_go`, which
/// leaves the main clip to that play, is all the fade the other clips need.
pub(super) fn clear_transition(
    commands: &mut Commands,
    entity: Entity,
    held: &Held<AnimationNodeIndex>,
    root: &mut RecordView,
    player: Option<&AnimationPlayer>,
    transitions: Option<&mut ClipSet>,
) {
    // The root motion's clip is the held row (0x00A6A2C7 loads the animation set's +0xC0, 0x00A6A2CA compares its +0xC with
    // the held row +0x5C: not equal jumps past the reset to the fade).
    if root.clip_row() == Some(held.row) {
        root.reset(commands, entity);
    }
    if let (Some(player), Some(transitions)) = (player, transitions) {
        transitions.let_go(player, held.node, crate::scripting::performer::MOVE_BLEND);
    }
}

/// The clip of a creature's next animation (AnimBase +0x140, its body's `rows`), whose weight `PlayTransition`
/// (0x00A6A300) reads at 0x00A6A3A9 and sets to 0 at 0x00A6A6CE ([`ClipSet::play_transition`]): none for a row the
/// creature has no clip of.
pub(super) fn next_animation_clip(
    rows: &PlayingRows,
    performer: Option<&crate::scripting::performer::Performer>,
) -> Option<AnimationNodeIndex> {
    let row = rows.next();
    performer?.clips.get(&row).map(|&(node, _)| node)
}

/// The stop clip's row the chooser gives (`GetTransitionClipId` 0x00A69BA0), 0 for none.
pub(super) fn stop_row_of(
    controller: &paragon_core::ai::movement::movement_controller::MovementController<AnimationNodeIndex>,
) -> i32 {
    paragon_core::ai::movement::transition::stop_row(controller.anim.stop_row()).unwrap_or(0)
}

/// The stop's clip begun (`EnterStop` 0x00A6AD50, mode 8): the clip named, its translation made the distance left (a
/// quarter of its travel at least), at rate 1, with its root motion. With none, the stop ends at once and the pause fades
/// in (`EndTransition`, mode 1). The clip begun. Core's update forgets the clip named after it (+0x60 zeroed).
pub(super) fn enter_stop(
    commands: &mut Commands,
    entity: Entity,
    walker: &paragon_core::ai::movement::movement_controller::MovementController<AnimationNodeIndex>,
    at: &Transform,
    root: &mut RecordView,
    stop: Option<(TransitionClip, f32)>,
    performer: Option<&crate::scripting::performer::Performer>,
    player: Option<&mut AnimationPlayer>,
    transitions: Option<(&mut ClipSet, &mut PlayingRows)>,
) -> Option<Held<AnimationNodeIndex>> {
    let row = stop_row_of(walker);
    let (Some(((node, gad, totals), remaining)), Some(player), Some((transitions, rows))) = (stop, player, transitions)
    else {
        return None;
    };
    let scale = stop_translation_scale(remaining, totals.travel);
    debug!(
        "stop at {:.3?}: {remaining:.3} m left, travel {:.4}, translation x{scale:.3}",
        at.translation, totals.travel
    );
    root.play(
        commands,
        entity,
        TransitionPlay {
            gad,
            row,
            place: at.translation,
            orientation: walker.orientation,
            translation_scale: scale,
            yaw_scale: 1.0,
            rate: 1.0,
        },
    );
    let next = next_animation_clip(rows, performer);
    transitions.play_transition(rows, player, node, crate::scripting::performer::MOVE_BLEND, next);
    Some(Held {
        kind: Kind::Stop,
        row,
        node,
    })
}

/// How far a clip has played, seconds (`AnimBase::GetAnimationTime` 0x00A5F1E0 asks the animation for it): none for a
/// clip the player is not playing.
pub(super) fn played_seconds(player: Option<&AnimationPlayer>, node: AnimationNodeIndex) -> Option<f32> {
    player?.animation(node).map(|a| a.seek_time())
}

/// The start entered (`EnterStart` 0x00A6AE30, mode 4): the clip core's `start_clip` chooses by the move direction this
/// frame's step has left and the facing, played with its root motion, its translation shortened to the distance left; with
/// no clip (a walk, a fight: `PlayTransition` 0x00A6A300 falls to `EndTransition` 0x00A6BF70, mode 2) the cycle, taken up
/// where a clip's `MvmtSetOffset` said. The run's start or the walk's by `IsRunSpeed` (0x00A69C70, called at 0x00A6AEA4) of
/// `target_speed`, the frame's target speed the anim controller's input holds (+0x138: the pace, a follower's catch-up
/// included), not by the run flag. `remaining` is the distance to the path's end as the frame's step began (the input's
/// +0x130, `FollowPath` 0x00A64350's `DistanceToEnd`). The clip begun.
pub(super) fn enter_start(
    commands: &mut Commands,
    entity: Entity,
    walker: &mut paragon_core::ai::movement::movement_controller::MovementController<AnimationNodeIndex>,
    at: &Transform,
    root: &mut RecordView,
    remaining: f32,
    target_speed: f32,
    clip_of: &mut impl FnMut(i32) -> Option<TransitionClip>,
    performer: Option<&crate::scripting::performer::Performer>,
    player: Option<&mut AnimationPlayer>,
    transitions: Option<(&mut ClipSet, &mut PlayingRows)>,
) -> Option<Held<AnimationNodeIndex>> {
    let running = paragon_core::ai::movement::is_run_speed(target_speed, walker.run_speed);
    let start = walker.start_clip(running);
    let (row, yaw_scale) = start.unwrap_or_default();
    match (start.and_then(|_| clip_of(row)), player, transitions) {
        (Some((node, gad, totals)), Some(player), Some((transitions, rows))) => {
            let scale = start_translation_scale(remaining, totals.travel);
            debug!(
                "start row {row} at {:.3?}: translation x{scale:.3}, yaw x{yaw_scale:.3}",
                at.translation,
            );
            root.play(
                commands,
                entity,
                TransitionPlay {
                    gad,
                    row,
                    place: at.translation,
                    orientation: walker.orientation,
                    translation_scale: scale,
                    yaw_scale,
                    rate: 1.0,
                },
            );
            let next = next_animation_clip(rows, performer);
            transitions.play_transition(rows, player, node, crate::scripting::performer::MOVE_BLEND, next);
            Some(Held {
                kind: Kind::Start,
                row,
                node,
            })
        }
        (None, Some(player), Some((transitions, rows))) => {
            if let Some((cycle, rate)) = performer.and_then(|p| p.cycle(walker.running)) {
                let phase = walker.anim.restart_loops_phase();
                transitions
                    .play_movement(rows, player, cycle, crate::scripting::performer::MOVE_BLEND)
                    .repeat()
                    .set_speed(rate)
                    .set_seek_time(phase);
            }
            None
        }
        _ => None,
    }
}

/// Each clip's event 25 (`MvmtSetTransition`, `OnAnimEvent` 0x00A6BFA0 case 0x19) names the stop clip to play next
/// (`MovementAnimController` +0x60), as core's `MovementController::on_set_transition` lets the clip raising it: its row
/// found in the creature's trees ([`crate::movement::transition::raising_row`], kept once found), 0 for a creature with no tree.
/// Exclusive, as the client pass's systems are: whether the event reaches the walker is the rules' (the creature drawn).
pub(super) fn set_transitions(
    world: &mut World,
    reached: &mut SystemState<MessageReader<SetTransition>>,
    mut rows: Local<std::collections::HashMap<(i32, i32, Arc<str>), i32>>,
) {
    if !rules::has_rules(world) {
        return;
    }
    let events: Vec<SetTransition> = match reached.get_mut(world) {
        Ok(mut reader) => reader.read().cloned().collect(),
        Err(_) => return,
    };
    let install = world.get_resource::<Install>().cloned();
    for e in events {
        if !reaches_walker(world, e.entity) {
            continue;
        }
        let raising = match (world.get::<ClipTree>(e.entity), install.as_ref()) {
            (Some(tree), Some(install)) => *rows
                .entry((tree.appearance, tree.gender, e.clip.clone()))
                .or_insert_with(|| crate::movement::transition::raising_row(&install.0, tree, &e.clip)),
            _ => 0,
        };
        if let Some(mut walker) = world.get_mut::<Walker>(e.entity) {
            walker.anim.on_set_transition(raising, e.row);
        }
    }
}

/// A start clip's event 23 or 24 (`MvmtLock`, `MvmtUnlock`) sets whether the start is locked (`OnAnimEvent` 0x00A6BFA0,
/// core's `MovementController::on_mvmt_lock`): only as the clip held, the raising clip's file the one the creature's trees
/// give the row held (the transition clips' own lookup, `ClipMotions::of`). Exclusive, as [`set_transitions`].
pub(super) fn set_locks(world: &mut World, reached: &mut SystemState<MessageReader<MvmtLock>>) {
    if !rules::has_rules(world) {
        return;
    }
    let events: Vec<MvmtLock> = match reached.get_mut(world) {
        Ok(mut reader) => reader.read().cloned().collect(),
        Err(_) => return,
    };
    let install = world.get_resource::<Install>().cloned();
    for e in events {
        if !reaches_walker(world, e.entity) {
            continue;
        }
        let (Some(tree), Some(install)) = (world.get::<ClipTree>(e.entity), install.as_ref()) else {
            continue;
        };
        let (appearance, gender) = (tree.appearance, tree.gender);
        let Some(mut walker) = world.get_mut::<Walker>(e.entity) else {
            continue;
        };
        walker.anim.on_mvmt_lock(e.locked, |row| {
            install
                .0
                .anim_clip(appearance, gender, row)
                .is_some_and(|file| file.eq_ignore_ascii_case(&e.clip))
        });
    }
}

/// Each clip's event 26 (`MvmtSetOffset`, `OnAnimEvent` 0x00A6BFA0 case 0x1A) sets the phase the walk and run loops next
/// restart at (`MovementAnimController` +0x64), whichever clip raises it. Exclusive, as [`set_transitions`].
pub(super) fn set_offsets(world: &mut World, reached: &mut SystemState<MessageReader<SetOffset>>) {
    if !rules::has_rules(world) {
        return;
    }
    let events: Vec<SetOffset> = match reached.get_mut(world) {
        Ok(mut reader) => reader.read().cloned().collect(),
        Err(_) => return,
    };
    for e in events {
        if reaches_walker(world, e.entity)
            && let Some(mut walker) = world.get_mut::<Walker>(e.entity)
        {
            walker.anim.on_set_offset(&e.text);
        }
    }
}

#[cfg(test)]
mod physics_tests {

    use super::*;

    /// A move that ends with its cycle the main clip hands to the pause; a pause already, a command's clip or no clip do not.
    #[test]
    fn a_move_ending_on_its_cycle_hands_back_to_the_pause() {
        let n = AnimationNodeIndex::new;
        let (pause, walk, run, lean, cast) = (n(1), n(2), n(3), n(4), n(5));
        let moves = [walk, run, lean];
        assert!(hands_back_to_pause(Some(walk), pause, &moves));
        assert!(hands_back_to_pause(Some(lean), pause, &moves));
        assert!(!hands_back_to_pause(Some(pause), pause, &moves));
        assert!(!hands_back_to_pause(Some(cast), pause, &moves));
        assert!(!hands_back_to_pause(None, pause, &moves));
        // A start clip whose path ended under it, no stop clip named: the clip that ended is the main one, held on its last pose.
        let start = n(6);
        let clips = MoveClips::default();
        assert!(move_nodes(&clips, Some(start)).contains(&start));
        assert!(hands_back_to_pause(
            Some(start),
            pause,
            &move_nodes(&clips, Some(start))
        ));
        assert!(!hands_back_to_pause(Some(start), pause, &move_nodes(&clips, None)));
    }
}

#[cfg(test)]
mod clear_transition_tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use paragon_core::ai::movement::root_motion::{Clip, GobClip, Record};
    use paragon_core::ai::movement::transition::{Held, Kind};

    /// Fixture: the row of the transition clip held.
    const HELD_ROW: i32 = 7;
    /// Fixture: the row of a swing's clip, another clip's root motion.
    const OTHER_ROW: i32 = 9;
    /// Fixture: the node of the held clip.
    const HELD_NODE: u32 = 1;
    /// Fixture: the lunge's rate.
    const RATE: f32 = 1.0;

    /// What a `ClearTransition` left: whether the root motion runs, whether a clip is held, and whether the held clip's node
    /// is being faded out (let go over the blend).
    #[derive(Debug, PartialEq)]
    struct Cleared {
        root_motion: bool,
        held: bool,
        fading: bool,
    }

    /// Runs `clear_transition` on a walker holding `held` as core's update runs it (the clip taken from the controller and
    /// handed over; none held, nothing is), with `motion` as its root motion (none for no root motion) and a
    /// player playing the held clip's node beside no main clip.
    fn clear(held: Option<Held<AnimationNodeIndex>>, motion: Option<Record>) -> Cleared {
        let mut world = World::new();
        let mut made = paragon_core::world::World::default();
        let module = made.module();
        let object = made.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "c",
            "c",
            module,
            paragon_core::math::Vec3::ZERO,
        );
        if let Some(motion) = motion {
            made.get_mut(object).unwrap().creature_data_mut().unwrap().root_motion = motion;
        }
        rules::rules_into(&mut world, made);
        let mut player = AnimationPlayer::default();
        player.start(node());
        let mut walker = Walker::default();
        if let Some(held) = held {
            walker
                .anim
                .set_mode(paragon_core::ai::movement::anim_controller::Mode::Transition(held));
        }
        let entity = crate::scripting::objects::spawn_drawing(&mut world, object, (walker, player, ClipSet::new()));
        // The record as the system takes it: what the world holds as it runs.
        let record = RecordView::of(
            &rules::rules(&world)
                .get(object)
                .unwrap()
                .creature_data()
                .unwrap()
                .root_motion,
        );
        world
            .run_system_once(
                move |mut commands: Commands, mut walkers: Query<(&mut Walker, &AnimationPlayer, &mut ClipSet)>| {
                    let (mut walker, player, mut transitions) = walkers.get_mut(entity).unwrap();
                    let mut root = record;
                    if let Some(held) = walker.anim.let_go() {
                        clear_transition(
                            &mut commands,
                            entity,
                            &held,
                            &mut root,
                            Some(player),
                            Some(&mut transitions),
                        );
                    }
                },
            )
            .unwrap();
        let runs = rules::rules(&world)
            .get(object)
            .unwrap()
            .creature_data()
            .unwrap()
            .root_motion
            .runs();
        let entity = world.entity(entity);
        Cleared {
            root_motion: runs,
            held: entity.get::<Walker>().unwrap().anim.held().is_some(),
            fading: entity.get::<ClipSet>().unwrap().is_releasing(node()),
        }
    }

    fn node() -> AnimationNodeIndex {
        AnimationNodeIndex::new(HELD_NODE as usize)
    }

    fn held() -> Held<AnimationNodeIndex> {
        Held {
            kind: Kind::Stop,
            row: HELD_ROW,
            node: node(),
        }
    }

    /// A gob track that stands still for a second: a clip the record holds.
    struct Still;

    impl GobClip for Still {
        fn length(&self) -> f32 {
            1.0
        }
        fn translation_at(&self, _: f32) -> Option<paragon_core::math::Vec3> {
            Some(paragon_core::math::Vec3::ZERO)
        }
        fn rotation_at(&self, _: f32) -> Option<paragon_core::math::Quat> {
            Some(paragon_core::math::Quat::IDENTITY)
        }
    }

    /// The record holding a clip of `row`, or, with none, a lunge's (no clip held).
    fn motion(row: Option<i32>) -> Record {
        let (here, facing) = (paragon_core::math::Vec3::ZERO, paragon_core::math::Vec3::Y);
        match row {
            Some(row) => Record::start(Clip(std::sync::Arc::new(Still)), here, facing, 1.0, 1.0, RATE).of_row(row),
            None => Record::lunge(
                here,
                facing,
                paragon_core::math::Vec3::X,
                paragon_core::game::combat::attack::swing::LUNGE_MS,
                RATE,
            ),
        }
    }

    /// `MovementAnimController::ClearTransition` 0x00A6A2B0 with no clip held (+0x5C 0, the JZ at 0x00A6A2B8): nothing is
    /// done, not even to a root motion of the row, and no clip is faded.
    #[test]
    fn clear_transition_with_no_clip_held_does_nothing() {
        let left = clear(None, Some(motion(Some(HELD_ROW))));
        assert_eq!(
            left,
            Cleared {
                root_motion: true,
                held: false,
                fading: false
            }
        );
    }

    /// 0x00A6A2C7, 0x00A6A2CA: the root motion whose clip is the held row is reset (`RootMotion::Reset` at 0x00A6A2D2).
    #[test]
    fn clear_transition_resets_the_root_motion_of_the_held_row() {
        assert!(!clear(Some(held()), Some(motion(Some(HELD_ROW)))).root_motion);
    }

    /// 0x00A6A2CA: a root motion of another clip (a swing's), or one with no clip (a lunge's), is not the held row's and is
    /// left to run; with no root motion (+0xC0 null, 0x00A6A2C5) nothing is reset.
    #[test]
    fn clear_transition_leaves_another_clips_root_motion_running() {
        assert!(clear(Some(held()), Some(motion(Some(OTHER_ROW)))).root_motion);
        assert!(clear(Some(held()), Some(motion(None))).root_motion);
        assert!(!clear(Some(held()), None).root_motion);
    }

    /// 0x00A6A2EF, 0x00A6A2F4: the held clip's weight goes to 0 over the blend and +0x5C is zeroed, whether or not the root
    /// motion was reset.
    #[test]
    fn clear_transition_fades_the_held_clip_and_forgets_it() {
        let let_go = Cleared {
            root_motion: false,
            held: false,
            fading: true,
        };
        assert_eq!(clear(Some(held()), Some(motion(Some(HELD_ROW)))), let_go);
        assert_eq!(
            clear(Some(held()), Some(motion(Some(OTHER_ROW)))),
            Cleared {
                root_motion: true,
                ..let_go
            }
        );
        assert_eq!(clear(Some(held()), None), let_go);
    }
}

#[cfg(test)]
mod play_transition_tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    /// What a transition entered with no clip left: whether it reports a clip begun, whether one is held, and the clip
    /// set's main clip.
    #[derive(Debug, PartialEq)]
    struct Entered {
        began: bool,
        held: bool,
        main: Option<AnimationNodeIndex>,
    }

    /// Fixture: nothing begun, held or played.
    const NOTHING: Entered = Entered {
        began: false,
        held: false,
        main: None,
    };

    /// Enters a stop (`stop` true) or a start on a walker whose trees have no clip for the row, with a player and a clip set
    /// that have played nothing.
    fn enter_with_no_clip(stop: bool) -> Entered {
        let mut world = World::new();
        let entity = world
            .spawn((Walker::default(), AnimationPlayer::default(), ClipSet::new()))
            .id();
        let began = world
            .run_system_once(
                move |mut commands: Commands, mut walkers: Query<(&mut Walker, &mut AnimationPlayer, &mut ClipSet)>| {
                    let (mut walker, mut player, transitions) = walkers.get_mut(entity).unwrap();
                    let mut rows = PlayingRows::default();
                    let at = Transform::default();
                    let mut root = RecordView::default();
                    if stop {
                        enter_stop(
                            &mut commands,
                            entity,
                            &walker,
                            &at,
                            &mut root,
                            None,
                            None,
                            Some(&mut player),
                            Some((transitions.into_inner(), &mut rows)),
                        )
                    } else {
                        enter_start(
                            &mut commands,
                            entity,
                            &mut walker,
                            &at,
                            &mut root,
                            0.0,
                            0.0,
                            &mut |_| None,
                            None,
                            Some(&mut player),
                            Some((transitions.into_inner(), &mut rows)),
                        )
                    }
                },
            )
            .unwrap();
        let entity = world.entity(entity);
        Entered {
            began: began.is_some(),
            held: entity.get::<Walker>().unwrap().anim.held().is_some(),
            main: entity.get::<ClipSet>().unwrap().main(),
        }
    }

    /// `PlayTransition` 0x00A6A300 with no clip of the row in the `Transition` tree (the `JNZ` at 0x00A6A359, or the play's
    /// false at 0x00A6A38C) goes to `EndTransition` (0x00A6A390): no row is held (+0x5C is stored only at 0x00A6A39D), no clip
    /// is played and row 0 is not made current. A stop's mode 8 falls to the idle.
    #[test]
    fn play_transition_0x00a6a300_with_no_stop_clip_holds_and_plays_nothing() {
        assert_eq!(enter_with_no_clip(true), NOTHING);
    }

    /// The same from a start (mode 4, `EndTransition` 0x00A6BF70 to mode 2): nothing held, no root motion, no transition clip
    /// played.
    #[test]
    fn play_transition_0x00a6a300_with_no_start_clip_holds_and_plays_nothing() {
        assert_eq!(enter_with_no_clip(false), NOTHING);
    }
}
