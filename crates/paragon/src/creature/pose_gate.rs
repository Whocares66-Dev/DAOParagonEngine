//! A figure that is not seen is not posed.
//!
//! The animation task runs an object's phases in turn (`Animation::AnimationTask::Execute` 0x008154D0, read by
//! addr-lib-agent, fc51cc5): the tree weights (phase 0x100, `UpdateTreeWeights` 0x00547640) and the controllers (phase 1,
//! `UpdateControllers` 0x00547580) every frame, but the clip lists (0x10000, `BuildClipLists`), the skeleton's pose (0x10,
//! `UpdateAnimationControllers` 0x00549E30) and the bounds (0x1000) only when `Object::IsVisible` (slot 0x94, 0x0054F6B0:
//! the flag 0x20 that Umbra's visibility sets, as the emitters read it, render/vfx/emitter.rs `effect_seen`) or
//! `TakeNewOrSwappedFlag` (slot 0x98, 0x00542A70: flag 0x80000, consumed) says so; the pose and the lists need the array at
//! +0x1D4 not empty (0x00546850). So an unseen creature's clocks, weights and what the controllers move go on, and its
//! bones are left where they were until it is seen again.
//!
//! Here the clip player's clocks and weights are Bevy's `advance_animations` and the clip set's own, which go on; the pose
//! is `animate_targets`, which poses every entity that is `AnimatedBy` a player. A figure none of whose meshes was seen
//! (Bevy's `ViewVisibility`, the frustum, last frame's, as the exe's flag is the last draw's) for two frames has its bones'
//! `AnimatedBy` taken off, and put back when one is seen again, so that the pose is made the frame after: as in the exe,
//! the first frame in view can show the old pose (inferred: the flag is set by the draw, after the update). Umbra's
//! occlusion is not read here (the frustum alone, inferred, #169), and the new-or-swapped flag is the two frames' grace.
//!
//! Left alone, not posed with the bones: the face and the look-at, which write over the animated pose and take their own
//! writes back (face.rs `restore`, lookat.rs `written`), so a pose that does not change does not compound.

use crate::creature::clipset::ClipSet;
use crate::creature::figure::FigureOf;
use bevy::animation::{AnimatedBy, AnimationPlayer};
use bevy::app::{AnimationSystems, PostUpdate};
use bevy::prelude::*;

/// Frames a figure goes unseen before it is let go unposed.
const GRACE: u8 = 2;

/// A figure's pose state: a component of the figure's entity (figure.rs: it holds the figure's bones and meshes).
#[derive(Component, Default)]
pub(crate) struct PoseGate {
    /// Frames unseen in a row.
    unseen: u8,
    /// The bones whose `AnimatedBy` is off.
    held: Vec<Entity>,
    /// The figure's meshes, found by walking its bones and kept: a walk of a hundred entities each frame for each figure
    /// cost 0.75 ms of Eamon's hall. Made again when one is gone, or after [`REFRESH`] frames, for what is put on.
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

/// What a gate does this frame, from whether the figure was seen: the frames unseen so far, and whether it holds (true),
/// lets go (false) or changes nothing (none).
fn step(unseen: u8, seen: bool, held: bool) -> (u8, Option<bool>) {
    if seen {
        (0, held.then_some(false))
    } else {
        let unseen = unseen.saturating_add(1);
        (unseen, (unseen >= GRACE && !held).then_some(true))
    }
}

fn gate_poses(
    mut commands: Commands,
    mut figures: Query<(Entity, &FigureOf, Option<&mut PoseGate>)>,
    players: Query<(), (With<AnimationPlayer>, With<ClipSet>)>,
    children: Query<&Children>,
    meshes: Query<&ViewVisibility, With<Mesh3d>>,
    targets: Query<&AnimatedBy>,
) {
    for (figure, of, gate) in &mut figures {
        // The creature's player poses the bones of its figure.
        let player = of.0;
        if !players.contains(player) {
            continue;
        }
        let Some(mut gate) = gate else {
            commands.entity(figure).insert(PoseGate::default());
            continue;
        };
        gate.age = gate.age.saturating_add(1);
        if gate.meshes.is_empty() || gate.age >= REFRESH || gate.meshes.iter().any(|&e| meshes.get(e).is_err()) {
            gate.meshes = children
                .iter_descendants(figure)
                .filter(|&e| meshes.get(e).is_ok())
                .collect();
            gate.age = 0;
        }
        let seen = gate.meshes.iter().any(|&e| meshes.get(e).is_ok_and(|v| v.get()));
        let held = !gate.held.is_empty();
        let (unseen, change) = step(gate.unseen, seen, held);
        gate.unseen = unseen;
        match change {
            Some(true) => {
                gate.held = children
                    .iter_descendants(figure)
                    .filter(|&e| targets.get(e).is_ok_and(|by| by.0 == player))
                    .collect();
                for &bone in &gate.held {
                    commands.entity(bone).remove::<AnimatedBy>();
                }
            }
            Some(false) => {
                for bone in std::mem::take(&mut gate.held) {
                    if let Ok(mut e) = commands.get_entity(bone) {
                        e.insert(AnimatedBy(player));
                    }
                }
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A figure is held after two frames unseen, let go the frame it is seen, and nothing changes in between.
    #[test]
    fn a_figure_is_held_after_two_unseen_frames_and_let_go_when_seen() {
        assert_eq!(step(0, false, false), (1, None));
        assert_eq!(step(1, false, false), (2, Some(true)));
        assert_eq!(step(2, false, true), (3, None));
        assert_eq!(step(7, true, true), (0, Some(false)));
        assert_eq!(step(0, true, false), (0, None));
    }
}
