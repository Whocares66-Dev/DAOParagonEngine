//! A figure that is not seen is not posed.
//!
//! The animation task runs an object's phases in turn (`Animation::AnimationTask::Execute` 0x008154D0, read by
//! addr-lib-agent, fc51cc5): the tree weights (phase 0x100, `UpdateTreeWeights` 0x00547640) and the controllers (phase
//! 1, `UpdateControllers` 0x00547580) every frame, but the clip lists (0x10000, `BuildClipLists`), the skeleton's pose
//! (0x10, `UpdateAnimationControllers` 0x00549E30) and the bounds (0x1000) only when `Object::IsVisible` (slot 0x94,
//! 0x0054F6B0: the flag 0x20 that Umbra's visibility sets, as the emitters read it, render/vfx/emitter.rs
//! `effect_seen`) or `TakeNewOrSwappedFlag` (slot 0x98, 0x00542A70: flag 0x80000, consumed) says so; the pose and the
//! lists need the array at +0x1D4 not empty (0x00546850). So an unseen creature's clocks, weights and what the
//! controllers move go on, and its bones are left where they were until it is seen again.
//!
//! Here the clip player's clocks and weights are Bevy's `advance_animations` and the clip set's own, which go on; the
//! pose is `animate_targets`, which poses every entity that is `AnimatedBy` a player. A figure none of whose meshes was
//! seen (Bevy's `ViewVisibility`, the frustum, last frame's, as the exe's flag is the last draw's) for two frames has
//! its bones' `AnimatedBy` taken off, and put back when one is seen again, so that the pose is made the frame after: as
//! in the exe, the first frame in view can show the old pose (inferred: the flag is set by the draw, after the update).
//! Umbra's occlusion is not read here (the frustum alone, inferred, #169), and the new-or-swapped flag is the two
//! frames' grace.
//!
//! Left alone, not posed with the bones: the face and the look-at, which write over the animated pose and take their
//! own writes back (face.rs `restore`, lookat.rs `written`), so a pose that does not change does not compound.

use crate::creature::clipset::ClipSet;
use crate::creature::figure::FigureOf;
use bevy::animation::{AnimatedBy, AnimationPlayer};
use bevy::app::{AnimationSystems, PostUpdate};
use bevy::ecs::relationship::RelationshipTarget;
use bevy::prelude::*;
use paragon_core::animation::pose_gate_step;
use std::collections::VecDeque;

/// A figure's pose state: a component of the figure's entity (figure.rs: it holds the figure's bones and meshes).
#[derive(Component, Default)]
pub(crate) struct PoseGate {
    /// Frames unseen in a row.
    unseen: u8,
    /// The bones whose `AnimatedBy` is off.
    held: Vec<Entity>,
    /// The figure's meshes, found by walking its bones and kept: a walk of a hundred entities each frame for each
    /// figure cost 0.75 ms of Eamon's hall. Made again when one is gone, or after [`REFRESH`] frames, for what is put
    /// on.
    meshes: Vec<Entity>,
    age: u8,
}

/// Frames a figure's list of meshes is kept.
const REFRESH: u8 = 30;

pub struct PoseGatePlugin;

impl Plugin for PoseGatePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PostUpdate,
            gate_poses
                .before(bevy::animation::animate_targets)
                .in_set(AnimationSystems),
        );
    }
}

fn gate_poses(
    mut commands: Commands,
    mut figures: Query<(Entity, &FigureOf, Option<&mut PoseGate>)>,
    players: Query<Has<crate::conversation::cutscene::Acting>, (With<AnimationPlayer>, With<ClipSet>)>,
    children: Query<&Children>,
    meshes: Query<&ViewVisibility, With<Mesh3d>>,
    targets: Query<&AnimatedBy>,
    mut pending: Local<VecDeque<Entity>>,
) {
    for (figure, of, gate) in &mut figures {
        // The creature's player poses the bones of its figure.
        let player = of.0;
        let Ok(acting) = players.get(player) else {
            continue;
        };
        let Some(mut gate) = gate else {
            commands.entity(figure).insert(PoseGate::default());
            continue;
        };
        gate.age = gate.age.saturating_add(1);
        let mut seen = acting;
        let mut stale = !acting && (gate.meshes.is_empty() || gate.age >= REFRESH);
        if !acting && !stale {
            for &e in &gate.meshes {
                if let Ok(v) = meshes.get(e) {
                    seen |= v.get();
                } else {
                    stale = true;
                    break;
                }
            }
        }
        if stale {
            gate.meshes.clear();
            seen = false;
            for e in descendants(&children, &mut pending, figure) {
                if let Ok(v) = meshes.get(e) {
                    seen |= v.get();
                    gate.meshes.push(e);
                }
            }
            gate.age = 0;
        }
        let held = !gate.held.is_empty();
        let (unseen, change) = pose_gate_step(gate.unseen, seen, held);
        if gate.unseen != unseen {
            gate.unseen = unseen;
        }
        match change {
            Some(true) => {
                for bone in descendants(&children, &mut pending, figure)
                    .filter(|&e| targets.get(e).is_ok_and(|by| by.0 == player))
                {
                    commands.entity(bone).remove::<AnimatedBy>();
                    gate.held.push(bone);
                }
            }
            Some(false) => {
                for bone in gate.held.drain(..) {
                    if let Ok(mut e) = commands.get_entity(bone) {
                        e.insert(AnimatedBy(player));
                    }
                }
            }
            None => {}
        }
    }
}

/// Breadth-first traversal with one queue reused for every figure.
fn descendants<'a>(
    children: &'a Query<&Children>,
    pending: &'a mut VecDeque<Entity>,
    root: Entity,
) -> impl Iterator<Item = Entity> + 'a {
    pending.clear();
    pending.extend(children.get(root).into_iter().flat_map(RelationshipTarget::iter));
    std::iter::from_fn(move || {
        let entity = pending.pop_front()?;
        if let Ok(children) = children.get(entity) {
            pending.extend(children.iter());
        }
        Some(entity)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    use bevy::animation::{ActiveAnimation, AnimationClip, AnimationPlugin, AnimationTargetId};
    use bevy::time::TimeUpdateStrategy;
    use std::time::Duration;

    /// The frame's dt the tests' app advances by.
    const DT: f32 = 0.1;

    /// Marks the creature whose clip's event was reached.
    #[derive(Component)]
    struct Fired(u32);

    /// An app with Bevy's clip player and the gate, its frames `DT` long.
    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            AnimationPlugin,
            crate::creature::clipset::ClipSetPlugin,
            PoseGatePlugin,
        ))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(DT)));
        app
    }

    /// A clip ten seconds long, with an event at `at` seconds that counts on the entity it is reached on.
    fn clip(app: &mut App, at: f32) -> Handle<AnimationClip> {
        let mut clip = AnimationClip::default();
        clip.add_event_fn(at, |commands, entity, _time, _weight| {
            commands.queue(move |world: &mut World| {
                let n = world.get::<Fired>(entity).map_or(0, |f| f.0);
                world.entity_mut(entity).insert(Fired(n + 1));
            });
        });
        clip.set_duration(10.0);
        app.world_mut().resource_mut::<Assets<AnimationClip>>().add(clip)
    }

    /// A creature playing `clips` (one tree each, in order), with a figure of one bone posed by it and one mesh never
    /// seen. Gives the creature, the clips' nodes and the bone.
    fn creature(
        app: &mut App,
        clips: &[Handle<AnimationClip>],
        player: bool,
    ) -> (Entity, Vec<AnimationNodeIndex>, Entity) {
        let mut graph = AnimationGraph::new();
        let nodes: Vec<_> = clips
            .iter()
            .map(|c| graph.add_clip(c.clone(), 1.0, graph.root))
            .collect();
        let graph = app.world_mut().resource_mut::<Assets<AnimationGraph>>().add(graph);
        let creature = if player {
            let mut p = AnimationPlayer::default();
            for &n in &nodes {
                p.play(n);
            }
            app.world_mut()
                .spawn((p, AnimationGraphHandle(graph), ClipSet::new()))
                .id()
        } else {
            app.world_mut().spawn(AnimationGraphHandle(graph)).id()
        };
        let figure = app.world_mut().spawn((FigureOf(creature), Transform::default())).id();
        let bone = app
            .world_mut()
            .spawn((
                AnimationTargetId::from_name(&Name::new("bone")),
                AnimatedBy(creature),
                Transform::default(),
                ChildOf(figure),
            ))
            .id();
        app.world_mut().spawn((
            Mesh3d::default(),
            ViewVisibility::HIDDEN,
            Transform::default(),
            ChildOf(figure),
        ));
        (creature, nodes, bone)
    }

    /// The creature's play of `node`.
    fn active(app: &App, creature: Entity, node: AnimationNodeIndex) -> &ActiveAnimation {
        let player = app.world().get::<AnimationPlayer>(creature).unwrap();
        player.animation(node).unwrap()
    }

    fn seek(app: &App, creature: Entity, node: AnimationNodeIndex) -> f32 {
        active(app, creature, node).seek_time()
    }

    /// Whether the figure's `bone` is held unposed: no player poses it.
    fn is_held(app: &App, bone: Entity) -> bool {
        app.world().get::<AnimatedBy>(bone).is_none()
    }

    /// Runs `n` frames.
    fn frames(app: &mut App, n: usize) {
        for _ in 0..n {
            app.update();
        }
    }

    /// `UpdateControllers` (0x00547580) advances each of the Object's trees by dt every frame
    /// (`ModelAnimationTree::Advance` 0x00814260, slot 0x24): a figure unseen long enough to be held unposed still has
    /// its clip's clock go on, a dt a frame.
    #[test]
    fn an_unseen_figure_s_trees_still_advance_by_dt_each_frame() {
        let mut app = app();
        let c = clip(&mut app, 9.0);
        let (creature, nodes, bone) = creature(&mut app, &[c], true);
        frames(&mut app, 5);
        assert!(is_held(&app, bone), "the unseen figure is held");
        let before = seek(&app, creature, nodes[0]);
        frames(&mut app, 3);
        let after = seek(&app, creature, nodes[0]);
        assert!((after - before - 3.0 * DT).abs() < 1e-4, "{before} -> {after}");
        assert!(!active(&app, creature, nodes[0]).is_paused());
    }

    /// The trees fire their clip events as they advance when the Object's byte +0x2A0 is set (0x005475C4), as it is
    /// from construction (0x0054FD04): an event reached while the figure is held unposed still fires, once.
    #[test]
    fn a_clip_event_reached_while_unseen_fires_once() {
        let mut app = app();
        let c = clip(&mut app, 0.75);
        let (creature, _, bone) = creature(&mut app, &[c], true);
        frames(&mut app, 4);
        assert!(is_held(&app, bone), "the unseen figure is held");
        assert!(app.world().get::<Fired>(creature).is_none(), "not reached yet");
        frames(&mut app, 8);
        assert_eq!(app.world().get::<Fired>(creature).map(|f| f.0), Some(1));
        assert!(is_held(&app, bone), "still held when it fired");
    }

    /// Every tree of the list is advanced by the same dt in the same frame (the loop over +0x180, 0x00547586 to
    /// 0x005475DC), the first and the last alike, unseen or not.
    #[test]
    fn every_tree_of_the_list_advances_by_the_same_dt() {
        let mut app = app();
        let a = clip(&mut app, 9.0);
        let b = clip(&mut app, 9.0);
        let (creature, nodes, _) = creature(&mut app, &[a, b], true);
        frames(&mut app, 4);
        let before: Vec<f32> = nodes.iter().map(|&n| seek(&app, creature, n)).collect();
        app.update();
        for (&n, b) in nodes.iter().zip(before) {
            let after = seek(&app, creature, n);
            assert!((after - b - DT).abs() < 1e-4, "{b} -> {after}");
        }
    }

    /// What the controllers move goes on (the loop over +0x1B0, slot 4, 0x00547629): holding a figure unposed takes the
    /// pose of its own bones alone, and leaves anything posed by another player as it was.
    #[test]
    fn holding_a_figure_leaves_what_another_player_moves() {
        let mut app = app();
        let c = clip(&mut app, 9.0);
        let (_, _, bone) = creature(&mut app, std::slice::from_ref(&c), true);
        let (other, _, _) = creature(&mut app, &[c], true);
        let figure = app.world().get::<ChildOf>(bone).unwrap().parent();
        let moved = app
            .world_mut()
            .spawn((AnimatedBy(other), Transform::default(), ChildOf(figure)))
            .id();
        frames(&mut app, 4);
        assert!(is_held(&app, bone));
        assert_eq!(app.world().get::<AnimatedBy>(moved).map(|b| b.0), Some(other));
    }

    /// An Object with no trees (a null +0x180, the JZ at 0x0054758E) advances nothing: a creature with no clip player
    /// has its figure left as it is.
    #[test]
    fn a_creature_with_no_player_has_nothing_done() {
        let mut app = app();
        let c = clip(&mut app, 9.0);
        let (creature, _, bone) = creature(&mut app, &[c], false);
        frames(&mut app, 5);
        assert_eq!(app.world().get::<AnimatedBy>(bone).map(|b| b.0), Some(creature));
        assert!(app.world().get::<Fired>(creature).is_none());
    }

    /// Plays `node` through the creature's clip set, the one before faded out over `blend`.
    fn play(app: &mut App, creature: Entity, node: AnimationNodeIndex, blend: Duration) {
        let mut set = app.world().get::<ClipSet>(creature).unwrap().clone();
        let mut rows = crate::creature::clipset::rows_in(app.world(), creature)
            .cloned()
            .unwrap_or_default();
        let mut player = app.world_mut().get_mut::<AnimationPlayer>(creature).unwrap();
        set.play(&mut rows, &mut player, 3, node, blend);
        app.world_mut().entity_mut(creature).insert((set, rows));
    }

    fn weight(app: &App, creature: Entity, node: AnimationNodeIndex) -> f32 {
        active(app, creature, node).weight()
    }

    /// `UpdateTreeWeights` (0x00547640) moves each tree's weight tweens on a frame every frame
    /// (`ModelAnimationTree::UpdateWeights` 0x00814340, slot 0x28): a fade from one clip to another goes on while the
    /// figure is held unposed, a frame's worth each frame, and ends.
    #[test]
    fn an_unseen_figure_s_fade_goes_on_a_frame_at_a_time() {
        let mut app = app();
        let a = clip(&mut app, 9.0);
        let b = clip(&mut app, 9.0);
        let (creature, nodes, bone) = creature(&mut app, &[a, b], true);
        play(&mut app, creature, nodes[0], Duration::ZERO);
        frames(&mut app, 4);
        assert!(is_held(&app, bone), "the unseen figure is held");
        assert!((weight(&app, creature, nodes[0]) - 1.0).abs() < 1e-4);
        play(&mut app, creature, nodes[1], Duration::from_secs(1));
        app.update();
        assert!((weight(&app, creature, nodes[0]) - (1.0 - DT)).abs() < 1e-4);
        app.update();
        assert!((weight(&app, creature, nodes[0]) - (1.0 - 2.0 * DT)).abs() < 1e-4);
        frames(&mut app, 10);
        assert!(
            (weight(&app, creature, nodes[1]) - 1.0).abs() < 1e-4,
            "the fade in ended"
        );
        assert!(is_held(&app, bone), "held all along");
    }

    /// Every tree is updated once a frame, the first and the last alike (the loop over +0x180, 0x00547646 to
    /// 0x00547684): the clip faded out and the clip faded in each move by one frame's worth in the same frame, not two.
    #[test]
    fn each_tree_s_weight_moves_once_a_frame() {
        let mut app = app();
        let a = clip(&mut app, 9.0);
        let b = clip(&mut app, 9.0);
        let (creature, nodes, _) = creature(&mut app, &[a, b], true);
        play(&mut app, creature, nodes[0], Duration::ZERO);
        frames(&mut app, 4);
        play(&mut app, creature, nodes[1], Duration::from_secs(1));
        for frame in 1..=3 {
            app.update();
            let t = frame as f32 * DT;
            assert!(
                (weight(&app, creature, nodes[0]) - (1.0 - t)).abs() < 1e-4,
                "frame {frame}"
            );
            assert!((weight(&app, creature, nodes[1]) - t).abs() < 1e-4, "frame {frame}");
        }
    }

    /// An Object with no trees has nothing updated (the JZ at 0x0054764E): a clip set nothing was played through leaves
    /// the weights of its player's clips as they are, held or not.
    #[test]
    fn a_clip_set_with_nothing_played_changes_no_weight() {
        let mut app = app();
        let c = clip(&mut app, 9.0);
        let (creature, nodes, _) = creature(&mut app, &[c], true);
        app.world_mut()
            .get_mut::<AnimationPlayer>(creature)
            .unwrap()
            .animation_mut(nodes[0])
            .unwrap()
            .set_weight(0.5);
        frames(&mut app, 5);
        assert!((weight(&app, creature, nodes[0]) - 0.5).abs() < 1e-6);
    }

    /// A cutscene actor (`Acting`) is never pose-gated off-screen, and immediately restores `AnimatedBy`
    /// if it was held before entering a cutscene, so sudden camera cuts never catch it in T-pose.
    #[test]
    fn acting_cutscene_figure_is_never_pose_gated_off_screen() {
        let mut app = app();
        let c = clip(&mut app, 9.0);
        let (creature, nodes, bone) = creature(&mut app, &[c], true);
        play(&mut app, creature, nodes[0], Duration::ZERO);
        frames(&mut app, 4);
        assert!(is_held(&app, bone), "unseen non-cutscene creature is held");

        app.world_mut()
            .entity_mut(creature)
            .insert(crate::conversation::cutscene::Acting);
        frames(&mut app, 4);
        assert!(!is_held(&app, bone), "cutscene actor stays posed even off-screen");
    }
}
