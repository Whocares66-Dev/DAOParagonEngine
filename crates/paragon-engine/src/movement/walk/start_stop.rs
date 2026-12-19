//! The walk's start and stop transitions: their clips entered, cleared, and the locks and offsets they set.

use crate::creature::clipset::ClipSet;
use crate::creature::root_motion::{GadTotals, RecordView, TransitionPlay};
use crate::movement::transition::{ClipMotions, MovementAnimEvent};
use crate::scripting::performer::{MOVE_BLEND, Performer};
use crate::world::level::{ClipTree, Install, Walker};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::ai::movement::movement_controller::MovementController;
use paragon_core::ai::movement::transition::{Held, Kind, start_translation_scale, stop_translation_scale};
use paragon_core::animation::playing::PlayingRows;
use paragon_core::world::state::object_table::Objects;
use std::sync::Arc;

/// A transition row's clip for a creature (its node in its active movement tree — `MovementTree` while exploring or
/// `CombatMoveTree` in combat — and its optional `.gad` and non-zero root-motion totals): none where the active tree
/// has no node for the row (`PlayTransition` 0x00A6A300 falls back, `EndTransition` 0x00A6BF70). Clips whose `.gad`
/// has zero travel still play without root motion (`EnterStart` 0x00A6AE30, `EnterStop` 0x00A6AD50).
pub(super) fn transition_clip(
    motions: &mut ClipMotions,
    install: Option<&Install>,
    performer: Option<&Performer>,
    tree: Option<&ClipTree>,
    row: i32,
) -> Option<TransitionClip> {
    let performer = performer?;
    if performer.movement.is_some() {
        let (node, file) = performer.active_transition(row)?;
        let motion = install.and_then(|i| motions.of_file(&i.0, file));
        return Some((node, motion));
    }
    if performer.in_combat() {
        return None;
    }
    let &(node, _) = performer.clips.get(&row)?;
    let tree = tree?;
    let install = &install?.0;
    let file = install.anim_clip(tree.appearance, tree.gender, row)?;
    let motion = motions.of_file(install, &file);
    Some((node, motion))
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

/// A transition clip found for a creature: its graph node and optional `.gad` + non-zero root-motion totals.
pub(super) type TransitionClip = (
    AnimationNodeIndex,
    Option<(Arc<paragon_assets::Gad>, Option<GadTotals>)>,
);

/// Part of `MovementAnimController::ClearTransition` (0x00A6A2B0) (the host's fade) for the clip `held`, which the
/// controller has let go of (with none held, +0x5C 0, nothing is done, 0x00A6A2B8: core's update does not call this).
/// The root motion is reset only when its clip is the held row (0x00A6A2CA; a root motion of another clip, a swing's or
/// a victim's, is left to run), and the held clip's weight fades to 0 over the blend (`AnimBase::SetWeightById`
/// 0x00A5C840 with the blend time +0x50, [`MOVE_BLEND`](crate::scripting::performer::MOVE_BLEND)), by
/// [`ClipSet::let_go`]. The clip that is the main one is faded by the play that follows each call here
/// (`PlayTransition` 0x00A6A300, `EnterStop`: [`ClipSet::play_transition`] lets the clip before it go, over the same
/// blend or the left animation's), so `let_go`, which leaves the main clip to that play, is all the fade the other
/// clips need.
pub(super) fn clear_transition(
    commands: &mut Commands,
    entity: Entity,
    held: &Held<AnimationNodeIndex>,
    root: &mut RecordView,
    player: Option<&AnimationPlayer>,
    transitions: Option<&mut ClipSet>,
) {
    // The root motion's clip is the held row (0x00A6A2C7 loads the animation set's +0xC0, 0x00A6A2CA compares its +0xC
    // with the held row +0x5C: not equal jumps past the reset to the fade).
    if root.clip_row() == Some(held.row) {
        root.reset(commands, entity);
    }
    if let (Some(player), Some(transitions)) = (player, transitions) {
        transitions.let_go(player, held.node, MOVE_BLEND);
    }
}

/// The clip of a creature's next animation (AnimBase +0x140, its body's `rows`), whose weight `PlayTransition`
/// (0x00A6A300) reads at 0x00A6A3A9 and sets to 0 at 0x00A6A6CE ([`ClipSet::play_transition`]): none for a row the
/// creature has no clip of.
pub(super) fn next_animation_clip(rows: &PlayingRows, performer: Option<&Performer>) -> Option<AnimationNodeIndex> {
    let row = rows.next();
    performer?.clips.get(&row).map(|&(node, _)| node)
}

/// The stop clip's row the chooser gives (`GetTransitionClipId` 0x00A69BA0), 0 for none.
pub(super) fn stop_row_of(controller: &MovementController<AnimationNodeIndex>) -> i32 {
    paragon_core::ai::movement::transition::stop_row(controller.anim.stop_row()).unwrap_or(0)
}

/// Part of `EnterStop` (0x00A6AD50) (the host's play): the stop's clip begun (mode 8), the clip named, its translation
/// made the distance left (a quarter of its travel at least), at rate 1, with its root motion. With none, the stop ends
/// at once and the pause fades in (`EndTransition`, mode 1). The clip begun. Core's update forgets the clip named after
/// it (+0x60 zeroed).
pub(super) fn enter_stop(
    commands: &mut Commands,
    entity: Entity,
    walker: &MovementController<AnimationNodeIndex>,
    at: &Transform,
    root: &mut RecordView,
    stop: Option<(TransitionClip, f32)>,
    performer: Option<&Performer>,
    player: Option<&mut AnimationPlayer>,
    transitions: Option<(&mut ClipSet, &mut PlayingRows)>,
) -> Option<Held<AnimationNodeIndex>> {
    let row = stop_row_of(walker);
    let (Some(((node, motion), remaining)), Some(player), Some((transitions, rows))) = (stop, player, transitions)
    else {
        return None;
    };
    if let Some((gad, Some(totals))) = motion {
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
    }
    let next = next_animation_clip(rows, performer);
    transitions.play_transition(rows, player, node, MOVE_BLEND, next);
    Some(Held {
        kind: Kind::Stop,
        row,
        node,
    })
}

/// How far a clip has played, seconds (`AnimBase::GetAnimationTime` 0x00A5F1E0 asks the animation for it): none for a
/// clip the player is not playing.
pub(super) fn played_seconds(player: Option<&AnimationPlayer>, node: AnimationNodeIndex) -> Option<f32> {
    player?.animation(node).map(bevy::animation::ActiveAnimation::seek_time)
}

/// Part of `EnterStart` (0x00A6AE30) (the host's play): the start entered (mode 4), the clip core's `start_clip`
/// chooses by the move direction this frame's step has left and the facing, played with its root motion, its
/// translation shortened to the distance left; with no clip (a walk, a fight: `PlayTransition` 0x00A6A300 falls to
/// `EndTransition` 0x00A6BF70, mode 2) core requests the cycle via `resume_loops`. The run's start or the
/// walk's by `IsRunSpeed` (0x00A69C70, called at 0x00A6AEA4) of `target_speed`, the frame's target speed the anim
/// controller's input holds (+0x138: the pace, a follower's catch-up included), not by the run flag. `remaining` is the
/// distance to the path's end as the frame's step began (the input's +0x130, `FollowPath` 0x00A64350's
/// `DistanceToEnd`). The clip begun.
pub(super) fn enter_start(
    commands: &mut Commands,
    entity: Entity,
    walker: &MovementController<AnimationNodeIndex>,
    at: &Transform,
    root: &mut RecordView,
    remaining: f32,
    target_speed: f32,
    clip_of: &mut impl FnMut(i32) -> Option<TransitionClip>,
    performer: Option<&Performer>,
    player: Option<&mut AnimationPlayer>,
    transitions: Option<(&mut ClipSet, &mut PlayingRows)>,
) -> Option<Held<AnimationNodeIndex>> {
    let running = paragon_core::ai::movement::is_run_speed(target_speed, walker.run_speed);
    let start = walker.start_clip(running);
    let (row, yaw_scale) = start.unwrap_or_default();
    match (start.and_then(|_| clip_of(row)), player, transitions) {
        (Some((node, motion)), Some(player), Some((transitions, rows))) => {
            if let Some((gad, Some(totals))) = motion {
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
            }
            let next = next_animation_clip(rows, performer);
            transitions.play_transition(rows, player, node, MOVE_BLEND, next);
            Some(Held {
                kind: Kind::Start,
                row,
                node,
            })
        }
        _ => None,
    }
}

/// The clip files a creature's trees play for a row (its own node in either order of the trees, or its replacement's:
/// `Index::anim_clip`, `anim_clip_exact`, `anim_clip_combat`), by appearance, gender and row.
type RowClips = HashMap<(i32, i32, i32), Vec<String>>;

/// The clip events the movement animation hears (core's hand-out passed each on, the creature drawn), each made of
/// the creature's anim controller by core's
/// [`on_anim_event`](paragon_core::ai::movement::anim_controller::MovementAnimController::on_anim_event)
/// (`MovementAnimController::OnAnimEvent` 0x00A6BFA0), the host answering which clip raised it: a row's is the raising
/// one where its clip in the creature's trees is the event's file (the exe compares names, the event's +0x18 with the
/// row's `GetAnimName` 0x005CB720; a creature with no trees has no row's clip), and an event 25's text names the row of
/// that name (`GetAnimId` 0x005CB780, 0 for none). The rows' files are read once a run.
pub(super) fn hear_anim_events(
    events: Option<(Res<Objects>, MessageReader<MovementAnimEvent>)>,
    mut walkers: Query<(Option<&ClipTree>, &mut Walker)>,
    install: Option<Res<Install>>,
    mut clips: Local<RowClips>,
) {
    if install.as_ref().is_some_and(DetectChanges::is_changed) {
        clips.clear();
    }
    let Some((_, mut heard)) = events else { return };
    for MovementAnimEvent { entity, event } in heard.read() {
        let Ok((tree, mut walker)) = walkers.get_mut(*entity) else {
            continue;
        };
        let install = install.as_deref().map(|i| &*i.0);
        let raised_by = |row: i32| {
            let (Some(tree), Some(install)) = (tree, install) else {
                return false;
            };
            clips
                .entry((tree.appearance, tree.gender, row))
                .or_insert_with(|| {
                    let (a, g) = (tree.appearance, tree.gender);
                    [
                        install.anim_clip(a, g, row),
                        install.anim_clip_exact(a, g, row),
                        install.anim_clip_combat(a, g, row),
                    ]
                    .into_iter()
                    .flatten()
                    .collect()
                })
                .iter()
                .any(|file| file.eq_ignore_ascii_case(&event.clip))
        };
        let named = |text: &str| {
            install.map_or(0, |install| {
                crate::movement::transition::row_named(install, text.trim())
            })
        };
        walker
            .bypass_change_detection()
            .anim
            .on_anim_event(event.kind, &event.text, raised_by, named);
    }
}

#[cfg(test)]
mod clear_transition_tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use paragon_core::ai::movement::root_motion::{Clip, GobClip, Record};
    use paragon_core::ai::movement::transition::{Held, Kind};
    use paragon_core::math::Vec3 as CoreVec3;

    /// Fixture: the row of the transition clip held.
    const HELD_ROW: i32 = 7;
    /// Fixture: the row of a swing's clip, another clip's root motion.
    const OTHER_ROW: i32 = 9;
    /// Fixture: the node of the held clip.
    const HELD_NODE: u32 = 1;
    /// Fixture: the lunge's rate.
    const RATE: f32 = 1.0;

    /// What a `ClearTransition` left: whether the root motion runs, whether a clip is held, and whether the held clip's
    /// node is being faded out (let go over the blend).
    #[derive(Debug, PartialEq)]
    struct Cleared {
        root_motion: bool,
        held: bool,
        fading: bool,
    }

    /// Runs `clear_transition` on a walker holding `held` as core's update runs it (the clip taken from the controller
    /// and handed over; none held, nothing is), with `motion` as its root motion (none for no root motion) and a player
    /// playing the held clip's node beside no main clip.
    fn clear(held: Option<Held<AnimationNodeIndex>>, motion: Option<Record>) -> Cleared {
        use crate::scripting::Draws;
        use paragon_core::game::combat::CreatureData;
        use paragon_core::world::state::object_table::ObjectId;

        let mut world = World::new();
        world.init_resource::<Objects>();
        let mut creature_data = CreatureData::default();
        if let Some(motion) = motion {
            creature_data.root_motion = motion;
        }
        let creature = world.spawn((ObjectId(1), creature_data)).id();
        let mut player = AnimationPlayer::default();
        player.start(node());
        let mut walker = Walker::default();
        if let Some(held) = held {
            walker
                .anim
                .set_mode(paragon_core::ai::movement::anim_controller::Mode::Transition(held));
        }
        let entity = world.spawn((Draws(creature), walker, player, ClipSet::new())).id();
        // The record as the system takes it: what the world holds as it runs.
        let record = RecordView::of(&world.get::<CreatureData>(creature).unwrap().root_motion);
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
        let runs = world.get::<CreatureData>(creature).unwrap().root_motion.runs();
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
        fn translation_at(&self, _: f32) -> Option<CoreVec3> {
            Some(CoreVec3::ZERO)
        }
        fn rotation_at(&self, _: f32) -> Option<paragon_core::math::Quat> {
            Some(paragon_core::math::Quat::IDENTITY)
        }
    }

    /// The record holding a clip of `row`, or, with none, a lunge's (no clip held).
    fn motion(row: Option<i32>) -> Record {
        let (here, facing) = (CoreVec3::ZERO, CoreVec3::Y);
        match row {
            Some(row) => Record::start(Clip(std::sync::Arc::new(Still)), here, facing, 1.0, 1.0, RATE).of_row(row),
            None => Record::lunge(
                here,
                facing,
                CoreVec3::X,
                paragon_core::game::combat::attack::swing::LUNGE_MS,
                RATE,
            ),
        }
    }

    /// `MovementAnimController::ClearTransition` 0x00A6A2B0 with no clip held (+0x5C 0, the JZ at 0x00A6A2B8): nothing
    /// is done, not even to a root motion of the row, and no clip is faded.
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

    /// ClearTransition (0x00A6A2B0) resets only root motion belonging to the held row.
    #[test]
    fn clear_transition_resets_only_matching_motion() {
        for (record, remains) in [
            (Some(motion(Some(HELD_ROW))), false),
            (Some(motion(Some(OTHER_ROW))), true),
            (Some(motion(None)), true),
            (None, false),
        ] {
            assert_eq!(clear(Some(held()), record).root_motion, remains);
        }
    }

    /// 0x00A6A2EF, 0x00A6A2F4: the held clip's weight goes to 0 over the blend and +0x5C is zeroed, whether or not the
    /// root motion was reset.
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

    /// Enters a stop (`stop` true) or a start on a walker whose trees have no clip for the row, with a player and a
    /// clip set that have played nothing.
    fn enter_with_no_clip(stop: bool) -> Entered {
        let mut world = World::new();
        let entity = world
            .spawn((Walker::default(), AnimationPlayer::default(), ClipSet::new()))
            .id();
        let began = world
            .run_system_once(
                move |mut commands: Commands, mut walkers: Query<(&Walker, &mut AnimationPlayer, &mut ClipSet)>| {
                    let (walker, mut player, transitions) = walkers.get_mut(entity).unwrap();
                    let mut rows = PlayingRows::default();
                    let at = Transform::default();
                    let mut root = RecordView::default();
                    if stop {
                        enter_stop(
                            &mut commands,
                            entity,
                            walker,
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
                            walker,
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

    /// PlayTransition (0x00A6A300) ends a start or stop with no clip before holding or playing a row.
    #[test]
    fn missing_transition_clips_leave_nothing_held_or_playing() {
        for stop in [false, true] {
            assert_eq!(enter_with_no_clip(stop), NOTHING, "stop={stop}");
        }
    }
}
