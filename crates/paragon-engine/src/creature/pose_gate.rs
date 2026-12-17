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
use crate::render::render_path::PathCamera;
use crate::scripting::Draws;
use bevy::animation::{AnimatedBy, AnimationPlayer};
use bevy::app::{AnimationSystems, PostUpdate};
use bevy::ecs::relationship::RelationshipTarget;
use bevy::prelude::*;
use paragon_core::animation::{POSE_GATE_GRACE, pose_gate_step};
use paragon_core::game::party::PartyData;
use paragon_core::world::state::activity::Activity;
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::object_table::ObjectId;
use std::collections::VecDeque;

/// Squared distance (metres²) within which occluded non-party creatures keep posing so nearby
/// off-screen or around-the-corner shadow casters stay animated cleanly.
const OCCLUDED_POSE_NEAR_DIST_SQ: f32 = 20.0 * 20.0;

/// An out-of-scene model has no animation task until it returns. Cutscenes drive
/// their own actors independently of the gameplay scene.
#[derive(Component, Clone, Copy, Debug, Default)]
pub(crate) struct DormantAnimation;

/// A figure's pose state: a component of the figure's entity (figure.rs: it holds the figure's bones and meshes).
#[derive(Component, Default)]
pub(crate) struct PoseGate {
    /// Frames unseen in a row.
    unseen: u8,
    /// The bones whose `AnimatedBy` is off.
    held: Vec<Entity>,
    /// Held because the creature root is explicitly `Visibility::Hidden` or [`DormantAnimation`].
    /// Clearing this wakes `AnimatedBy` immediately on the frame the creature becomes visible or
    /// enters a cutscene instead of waiting for next frame's `ViewVisibility`.
    hidden_held: bool,
    /// The figure's meshes, found by walking its bones and kept: a walk of a hundred entities each frame for each
    /// figure cost 0.75 ms of Eamon's hall. Made again when one is gone, or after [`REFRESH`] frames, for what is put
    /// on.
    meshes: Vec<Entity>,
    age: u8,
}

impl PoseGate {
    /// Whether this figure's bones currently have `AnimatedBy` stripped.
    pub(crate) fn is_held(&self) -> bool {
        !self.held.is_empty()
    }
}

/// Frames a figure's list of meshes is kept.
const REFRESH: u8 = 30;

pub(crate) fn register(app: &mut App) {
    app.add_systems(
        PostUpdate,
        (
            sync_dormant_animations
                .before(crate::creature::clipset::advance)
                .in_set(AnimationSystems),
            gate_poses
                .after(sync_dormant_animations)
                .before(bevy::animation::animate_targets)
                .in_set(AnimationSystems),
        ),
    );
}

/// ResetVisualState removes the animation task once a hide finishes fading
/// (0x00696F50, 0x00810E27). An active creature can still be out of the scene.
/// Camera occlusion alone only gates the pose, leaving the event clock running.
fn sync_dormant_animations(
    mut commands: Commands,
    scene: Query<(Option<&Activity>, Option<&ModelState>)>,
    creatures: Query<&paragon_core::game::combat::CreatureData>,
    mut players: Query<
        (
            Entity,
            &mut AnimationPlayer,
            Option<&Visibility>,
            Option<&Draws>,
            Has<crate::conversation::cutscene::Acting>,
            Has<crate::scripting::performer::play_rows::Statue>,
            Has<DormantAnimation>,
        ),
        With<ClipSet>,
    >,
) {
    for (entity, mut player, visibility, draws, acting, statue, dormant) in &mut players {
        let should_be_dormant = !acting
            && draws
                .and_then(|d| scene.get(d.0).ok())
                .is_some_and(|(activity, model)| match model {
                    Some(model) => !model.scene.in_scene(),
                    None => visibility == Some(&Visibility::Hidden) && !activity.is_some_and(|a| a.active),
                });
        if should_be_dormant {
            if !dormant {
                commands.entity(entity).insert(DormantAnimation);
            }
            if player.playing_animations().any(|(_, anim)| !anim.is_paused()) {
                player.pause_all();
            }
        } else if dormant {
            commands.entity(entity).remove::<DormantAnimation>();
            // Rejoining the scene releases only the distance pause. ExecuteEffect
            // keeps a paralyzed creature frozen until its own release (0x0069F590).
            let paused = !acting
                && draws
                    .and_then(|d| creatures.get(d.0).ok())
                    .is_some_and(|creature| creature.animation_paused);
            if !statue && !paused {
                player.resume_all();
            }
        }
    }
}

#[expect(clippy::too_many_arguments, reason = "Bevy system parameters")]
pub(crate) fn gate_poses(
    mut commands: Commands,
    mut figures: Query<(
        Entity,
        &FigureOf,
        Option<&mut PoseGate>,
        Option<&crate::creature::model_lod::ModelLods>,
    )>,
    players: Query<
        (
            Has<crate::conversation::cutscene::Acting>,
            Has<DormantAnimation>,
            Option<&Visibility>,
            Option<&Draws>,
            Option<&GlobalTransform>,
        ),
        (With<AnimationPlayer>, With<ClipSet>),
    >,
    ids: Query<&ObjectId>,
    cameras: Query<&GlobalTransform, With<PathCamera>>,
    occlusion: Option<Res<crate::render::occlusion::CreatureOcclusion>>,
    party: Option<Res<PartyData>>,
    children: Query<&Children>,
    meshes: Query<&ViewVisibility, With<Mesh3d>>,
    targets: Query<&AnimatedBy>,
    mut pending: Local<VecDeque<Entity>>,
) {
    let camera_pos = cameras.iter().next().map(GlobalTransform::translation);
    let active_party = party.as_deref().map(|p| p.membership.active());
    for (figure, of, gate, lods) in &mut figures {
        // The creature's player poses the bones of its figure.
        let player = of.0;
        let Ok((acting, dormant, visibility, draws, player_transform)) = players.get(player) else {
            continue;
        };
        let hidden = !acting && (dormant || visibility == Some(&Visibility::Hidden));
        let Some(mut gate) = gate else {
            if hidden {
                let mut held = Vec::new();
                for bone in descendants(&children, &mut pending, figure)
                    .filter(|&e| targets.get(e).is_ok_and(|by| by.0 == player))
                {
                    commands.entity(bone).remove::<AnimatedBy>();
                    held.push(bone);
                }
                commands.entity(figure).insert(PoseGate {
                    unseen: POSE_GATE_GRACE,
                    held,
                    hidden_held: true,
                    meshes: Vec::new(),
                    age: 0,
                });
            } else {
                commands.entity(figure).insert(PoseGate {
                    age: (figure.index_u32() % u32::from(REFRESH)) as u8,
                    ..PoseGate::default()
                });
            }
            continue;
        };
        if hidden {
            if !gate.hidden_held {
                gate.hidden_held = true;
                if gate.unseen < POSE_GATE_GRACE {
                    gate.unseen = POSE_GATE_GRACE;
                }
                if gate.held.is_empty() {
                    for bone in descendants(&children, &mut pending, figure)
                        .filter(|&e| targets.get(e).is_ok_and(|by| by.0 == player))
                    {
                        commands.entity(bone).remove::<AnimatedBy>();
                        gate.held.push(bone);
                    }
                }
            }
            continue;
        }
        if gate.hidden_held {
            gate.hidden_held = false;
            gate.unseen = 0;
            for bone in gate.held.drain(..) {
                if let Ok(mut e) = commands.get_entity(bone) {
                    e.insert(AnimatedBy(player));
                }
            }
            continue;
        }
        let in_party = active_party.is_some_and(|members| {
            draws
                .and_then(|d| ids.get(d.0).ok())
                .is_some_and(|id| members.contains(&id.0))
        });
        let mut seen = acting || in_party;
        if !seen {
            if let Some(lods) = lods {
                seen = lods.mesh_entities().any(|e| meshes.get(e).is_ok_and(|v| v.get()));
            } else {
                let gate_mut = gate.bypass_change_detection();
                gate_mut.age = gate_mut.age.saturating_add(1);
                let mut stale = gate_mut.meshes.is_empty() || gate_mut.age >= REFRESH;
                if !stale {
                    for &e in &gate_mut.meshes {
                        if let Ok(v) = meshes.get(e) {
                            seen |= v.get();
                        } else {
                            stale = true;
                            break;
                        }
                    }
                }
                if stale {
                    gate_mut.meshes.clear();
                    seen = false;
                    for e in descendants(&children, &mut pending, figure) {
                        if let Ok(v) = meshes.get(e) {
                            seen |= v.get();
                            gate_mut.meshes.push(e);
                        }
                    }
                    gate_mut.age = 0;
                }
            }
            // Match vanilla's Umbra flag `0x20` (`Object::IsVisible`): distant non-party creatures
            // occluded behind hills/walls or outside the game camera's frustum (visible only to
            // directional shadow cascades) skip per-frame skeleton posing while near-camera
            // creatures keep animating smoothly for close shadows.
            if seen
                && let Some(gpu_vis) = occlusion.as_deref().and_then(|occ| occ.visibility_for(player))
                && !gpu_vis.model_visible
            {
                let near_camera = camera_pos
                    .zip(player_transform)
                    .is_some_and(|(eye, at)| at.translation().distance_squared(eye) <= OCCLUDED_POSE_NEAR_DIST_SQ);
                if !near_camera {
                    seen = false;
                }
            }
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
        ))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(DT)));
        register(&mut app);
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

    fn animated_clip(app: &mut App) -> Handle<AnimationClip> {
        use bevy::animation::{animated_field, animation_curves::AnimatableCurve};

        let mut c = AnimationClip::default();
        let target = AnimationTargetId::from_name(&Name::new("bone"));
        let curve = UnevenSampleAutoCurve::new([
            (0.0_f32, Vec3::new(0.0, 0.0, 0.0)),
            (1.0_f32, Vec3::new(10.0, 0.0, 0.0)),
        ])
        .unwrap();
        c.add_curve_to_target(
            target,
            AnimatableCurve::new(animated_field!(Transform::translation), curve),
        );
        c.set_duration(10.0);
        app.world_mut().resource_mut::<Assets<AnimationClip>>().add(c)
    }

    fn spawn_script_object(app: &mut App, drawing: Entity, active: bool) -> Entity {
        let activity = Activity {
            active,
            ..Default::default()
        };
        let model = ModelState {
            scene: if active {
                paragon_core::world::objects::scene::Scene::default()
            } else {
                paragon_core::world::objects::scene::Scene::gone()
            },
            ..Default::default()
        };
        let obj = app.world_mut().spawn((activity, model)).id();
        app.world_mut().entity_mut(drawing).insert((
            Draws(obj),
            if active {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            },
        ));
        obj
    }

    /// At the end of a distance fade, ResetVisualState (0x00696F50) removes the model from
    /// the scene even though its creature stays active. Its clip can reach the mark only on return.
    #[test]
    fn active_creature_defers_clip_event_until_back_in_scene() {
        use paragon_core::world::objects::scene::Scene;

        let mut app = app();
        let c = clip(&mut app, 0.75);
        let (creature, nodes, _) = creature(&mut app, &[c], true);
        let obj = spawn_script_object(&mut app, creature, true);
        frames(&mut app, 5);
        let before = seek(&app, creature, nodes[0]);
        assert!(before > 0.0 && before < 0.75);

        app.world_mut().get_mut::<ModelState>(obj).unwrap().scene = Scene::gone();
        app.world_mut().entity_mut(creature).insert(Visibility::Hidden);
        frames(&mut app, 6);
        assert!(
            app.world().get::<Fired>(creature).is_none(),
            "mark lost off the client list"
        );
        assert_eq!(seek(&app, creature, nodes[0]), before);

        app.world_mut().get_mut::<ModelState>(obj).unwrap().scene = Scene::default();
        app.world_mut().entity_mut(creature).insert(Visibility::Inherited);
        frames(&mut app, 6);
        assert_eq!(app.world().get::<Fired>(creature).map(|f| f.0), Some(1));
    }

    /// ExecuteEffect pauses the clip once at paralysis onset. A distance fade can end
    /// before or after the effect. Neither pause alone can release the other.
    #[test]
    fn a_paralyzed_creature_waits_for_both_release_and_scene_reentry() {
        use paragon_core::game::combat::CreatureData;
        use paragon_core::world::objects::scene::Scene;

        for release_hidden in [false, true] {
            let mut app = app();
            let c = clip(&mut app, 0.15);
            let (drawing, nodes, _) = creature(&mut app, &[c], true);
            let obj = spawn_script_object(&mut app, drawing, true);
            app.world_mut().entity_mut(obj).insert(CreatureData {
                animation_paused: true,
                ..default()
            });
            app.world_mut().get_mut::<AnimationPlayer>(drawing).unwrap().pause_all();
            app.world_mut().get_mut::<ModelState>(obj).unwrap().scene = Scene::gone();
            frames(&mut app, 2);
            assert!(app.world().get::<DormantAnimation>(drawing).is_some());

            for release in [release_hidden, !release_hidden] {
                if release {
                    app.world_mut().get_mut::<CreatureData>(obj).unwrap().animation_paused = false;
                    app.world_mut()
                        .get_mut::<AnimationPlayer>(drawing)
                        .unwrap()
                        .resume_all();
                } else {
                    app.world_mut().get_mut::<ModelState>(obj).unwrap().scene = Scene::default();
                }
                frames(&mut app, 2);
                if release == release_hidden {
                    assert!(
                        app.world().get::<Fired>(drawing).is_none(),
                        "release hidden: {release_hidden}"
                    );
                    assert_eq!(seek(&app, drawing, nodes[0]), 0.0);
                }
            }
            assert_eq!(app.world().get::<Fired>(drawing).map(|f| f.0), Some(1));
        }
    }

    /// Inactive hidden creatures (`active = false`, out of scene) are paused and pose-gated
    /// immediately on frame 1 so neither `advance_animations` nor `animate_targets` runs on them,
    /// and dynamically activating them (`active: false -> true`) wakes and poses them on that exact frame.
    #[test]
    fn inactive_creature_is_dormant_until_activated() {
        let mut app = app();
        let c = animated_clip(&mut app);
        let (creature, nodes, bone) = creature(&mut app, &[c], true);
        let obj = spawn_script_object(&mut app, creature, false);

        // Frame 1: immediately marked dormant, AnimationPlayer paused, AnimatedBy stripped on frame 1.
        app.update();
        assert!(app.world().get::<DormantAnimation>(creature).is_some());
        assert!(active(&app, creature, nodes[0]).is_paused());
        assert!(is_held(&app, bone), "inactive creature is pose-gated immediately");
        let frozen_seek = seek(&app, creature, nodes[0]);
        assert_eq!(frozen_seek, 0.0);
        assert_eq!(app.world().get::<Transform>(bone).unwrap().translation, Vec3::ZERO);

        // Remains frozen across many frames (including past REFRESH = 30).
        frames(&mut app, 35);
        assert!(app.world().get::<DormantAnimation>(creature).is_some());
        assert!(active(&app, creature, nodes[0]).is_paused());
        assert!(is_held(&app, bone));
        assert_eq!(seek(&app, creature, nodes[0]), 0.0);
        assert_eq!(app.world().get::<Transform>(bone).unwrap().translation, Vec3::ZERO);

        // Dynamic activation (`SetObjectActive(c, TRUE)`): immediately wakes, resumes, restores
        // AnimatedBy, and poses the bone on that exact frame (even while ViewVisibility is still HIDDEN).
        app.world_mut().get_mut::<Activity>(obj).unwrap().active = true;
        app.world_mut().get_mut::<ModelState>(obj).unwrap().scene =
            paragon_core::world::objects::scene::Scene::default();
        app.world_mut().entity_mut(creature).insert(Visibility::Inherited);
        app.update();

        assert!(app.world().get::<DormantAnimation>(creature).is_none());
        assert!(!active(&app, creature, nodes[0]).is_paused());
        assert!(!is_held(&app, bone), "AnimatedBy restored on activation frame");
        assert!(
            (seek(&app, creature, nodes[0]) - DT).abs() < 1e-4,
            "clip advances immediately on activation"
        );
        assert!(
            app.world().get::<Transform>(bone).unwrap().translation.x > 0.5,
            "bone is posed immediately on activation frame"
        );
    }

    #[test]
    fn show_active_reveals_a_posed_creature_on_its_first_frame_back() {
        use crate::camera::CameraSystems;
        use paragon_core::math::Vec3 as CoreVec3;
        use paragon_core::world::objects::scene::Scene;
        use paragon_core::world::state::object::ObjectType;

        let mut app = app();
        app.add_plugins(crate::scripting::ScriptPlugin)
            .init_resource::<crate::world::rooms::RoomVisibility>()
            .init_resource::<Time<crate::frame::Animation>>()
            // Use the game camera's ordering without needing a camera or dialogue to drive it.
            .configure_sets(PostUpdate, CameraSystems::Write.after(AnimationSystems))
            .add_systems(PostUpdate, (|| {}).in_set(CameraSystems::Write));
        let clip = animated_clip(&mut app);
        let (drawing, nodes, bone) = creature(&mut app, &[clip], true);
        let world = app.world_mut();
        let rules = crate::scripting::rules::rules_mut(world);
        let area = rules.add(ObjectType::Area, "a", "a", rules.module(), CoreVec3::ZERO);
        let id = rules.add(ObjectType::Creature, "c", "", area, CoreVec3::ZERO);
        crate::scripting::objects::draw(&mut world.entity_mut(drawing), id);
        let object = world.get::<Draws>(drawing).unwrap().0;
        world.entity_mut(drawing).insert(Visibility::Inherited);
        world.get_mut::<Activity>(object).unwrap().active = false;
        let mut model = world.get_mut::<ModelState>(object).unwrap();
        model.shown_in_room = true;
        model.scene = Scene::gone();
        world.resource_mut::<Time>().advance_by(Duration::from_secs_f32(DT));
        world.run_schedule(PostUpdate);
        assert_eq!(world.get::<Visibility>(drawing), Some(&Visibility::Hidden));
        assert!(world.get::<AnimatedBy>(bone).is_none());

        // Only the rules state changes. The real show_active system owns the drawing's visibility.
        world.get_mut::<Activity>(object).unwrap().active = true;
        world.get_mut::<ModelState>(object).unwrap().scene = Scene::default();
        world.run_schedule(PostUpdate);
        assert_eq!(world.get::<Visibility>(drawing), Some(&Visibility::Inherited));
        assert!((seek(&app, drawing, nodes[0]) - DT).abs() < 1e-4);
        assert!(
            !is_held(&app, bone),
            "a visible creature must have its animation targets back"
        );
        assert!(app.world().get::<Transform>(bone).unwrap().translation.x > 0.5);
    }

    /// Binding an inactive hidden creature to a cutscene (`Acting`) wakes it immediately so
    /// cutscene tracks can drive it with zero delay.
    #[test]
    fn cutscene_acting_wakes_dormant_inactive_creature() {
        let mut app = app();
        let c = animated_clip(&mut app);
        let (creature, nodes, bone) = creature(&mut app, &[c], true);
        spawn_script_object(&mut app, creature, false);

        frames(&mut app, 3);
        assert!(app.world().get::<DormantAnimation>(creature).is_some());
        assert!(active(&app, creature, nodes[0]).is_paused());
        assert!(is_held(&app, bone));

        app.world_mut()
            .entity_mut(creature)
            .insert(crate::conversation::cutscene::Acting);
        app.update();

        assert!(app.world().get::<DormantAnimation>(creature).is_none());
        assert!(!active(&app, creature, nodes[0]).is_paused());
        assert!(!is_held(&app, bone));
        assert!(seek(&app, creature, nodes[0]) > 0.0);
    }

    /// An inactive `Statue` remains paused when activated so statue freezing is never broken.
    #[test]
    fn activating_inactive_statue_keeps_animation_paused() {
        let mut app = app();
        let c = clip(&mut app, 9.0);
        let (creature, nodes, bone) = creature(&mut app, &[c], true);
        let obj = spawn_script_object(&mut app, creature, false);
        app.world_mut()
            .entity_mut(creature)
            .insert(crate::scripting::performer::play_rows::Statue);

        frames(&mut app, 2);
        assert!(app.world().get::<DormantAnimation>(creature).is_some());
        assert!(active(&app, creature, nodes[0]).is_paused());

        app.world_mut().get_mut::<Activity>(obj).unwrap().active = true;
        app.world_mut().get_mut::<ModelState>(obj).unwrap().scene =
            paragon_core::world::objects::scene::Scene::default();
        app.world_mut().entity_mut(creature).insert(Visibility::Inherited);
        app.update();

        assert!(app.world().get::<DormantAnimation>(creature).is_none());
        assert!(!is_held(&app, bone));
        assert!(
            active(&app, creature, nodes[0]).is_paused(),
            "Statue must stay paused after activation"
        );
    }

    /// Distant non-party creatures occluded in the GPU Hi-Z snapshot strip `AnimatedBy` after
    /// `POSE_GATE_GRACE`, while nearby occluded creatures (`<= 20 m`) and party members keep
    /// posing and stale snapshots fall back cleanly to CPU `ViewVisibility`.
    #[test]
    fn gpu_occlusion_gates_distant_occluded_poses_and_preserves_near_and_fallback() {
        use crate::render::occlusion::{
            CreatureGpuVisibility, CreatureOcclusion, CreatureOcclusionSnapshot, MAX_OCCLUSION_LAG_FRAMES,
        };
        use bevy::ecs::entity::EntityHashMap;

        let mut app = app();
        let camera = app
            .world_mut()
            .spawn((PathCamera, GlobalTransform::from_translation(Vec3::ZERO)))
            .id();
        let c = animated_clip(&mut app);
        let (far_npc, _, far_bone) = creature(&mut app, std::slice::from_ref(&c), true);
        let (near_npc, _, near_bone) = creature(&mut app, &[c], true);
        // Mark both creatures' meshes CPU-frustum-visible so only GPU Hi-Z occlusion distinguishes them.
        let mut meshes = app.world_mut().query_filtered::<&mut ViewVisibility, With<Mesh3d>>();
        for mut vis in meshes.iter_mut(app.world_mut()) {
            *vis = ViewVisibility::VISIBLE;
        }
        app.world_mut()
            .entity_mut(far_npc)
            .insert(GlobalTransform::from_translation(Vec3::new(45.0, 0.0, 0.0)));
        app.world_mut()
            .entity_mut(near_npc)
            .insert(GlobalTransform::from_translation(Vec3::new(10.0, 0.0, 0.0)));

        let mut creatures = EntityHashMap::default();
        for entity in [far_npc, near_npc] {
            creatures.insert(
                entity,
                CreatureGpuVisibility {
                    model_visible: false,
                    ring_visible: None,
                },
            );
        }
        app.insert_resource(CreatureOcclusion {
            current_frame: 10,
            active_camera: Some(camera),
            latest: Some(CreatureOcclusionSnapshot {
                camera,
                frame: 9,
                creatures,
            }),
        });

        // Frame 1 inserts PoseGate; frames 2..=3 exhaust POSE_GATE_GRACE on the distant occluded NPC.
        frames(&mut app, usize::from(POSE_GATE_GRACE) + 1);
        assert!(is_held(&app, far_bone), "distant occluded NPC must stop posing");
        assert!(
            !is_held(&app, near_bone),
            "nearby occluded NPC must keep posing for close shadows"
        );

        // Stale GPU snapshot falls back to CPU ViewVisibility and resumes posing immediately.
        app.world_mut().resource_mut::<CreatureOcclusion>().current_frame = 10 + MAX_OCCLUSION_LAG_FRAMES;
        app.update();
        assert!(!is_held(&app, far_bone));
    }
}
