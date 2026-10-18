//! The game's animation clips (`.ani`, lib-agent's clip::ClipOf, DAOLib #157) as
//! Bevy's: each channel a curve on the node it names (matched without case: the
//! clips name "root", the models "Root"), rotations on the node's rotation and
//! translations on its translation.
//!
//! A translation key is a delta: the node goes to its rest translation plus the key (lib-agent,
//! 2026-10-17, exact to four decimals at three nodes of mov.walkf against hm_arm_hvya_0, the
//! clip's god_rotation replacing the model's turned GOD as any rotation channel replaces its
//! node's rotation). A rotation key is the node's rotation outright.
//!
//! Root motion: a clip's root carries the creature forward as it plays, while
//! Paragon moves the creature itself along its path, so the root's travel in the
//! ground's plane is taken out of the curve and kept as the clip's speed (metres
//! a second), at which the creature is then moved: the feet keep to the ground.
//! (The game's own speeds, apr_base.gda's Game_WalkSpeed against Anim_WalkSpeed,
//! are lib-agent's lead, not yet read in the exe.) A cutscene's clips keep their root's travel
//! (`bevy_clip_travelling`): there the clip carries the figure from where its track puts it (a
//! templar thrown back, Jowan running off; inferred, how the cutscene player composes the two is
//! not read).

use bevy::animation::{AnimationTargetId, animated_field};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use daolib_sys::Clip;

/// The node the clips' root motion is on.
const ROOT: &str = "root";

/// A clip's node's target, the same for the clip's channel and the model's node of that name.
pub fn target_of(node: &str) -> AnimationTargetId {
    AnimationTargetId::from_name(&Name::new(node.to_ascii_lowercase()))
}

/// A game clip as a Bevy one for a model whose nodes rest at `rest` (their translations, by name in
/// lower case), and its root's speed over the ground (metres a second; 0 for a clip that doesn't
/// travel).
pub fn bevy_clip(clip: &Clip, rest: &HashMap<String, Vec3>) -> (AnimationClip, f32) {
    clip_of(clip, rest, false)
}

/// A game clip as a Bevy one with its root's travel kept (a cutscene's).
pub fn bevy_clip_travelling(clip: &Clip, rest: &HashMap<String, Vec3>) -> AnimationClip {
    clip_of(clip, rest, true).0
}

fn clip_of(clip: &Clip, rest: &HashMap<String, Vec3>, travelling: bool) -> (AnimationClip, f32) {
    let mut out = AnimationClip::default();
    let mut speed = 0.0;
    for channel in &clip.channels {
        if channel.keys.is_empty() {
            continue;
        }
        let target = target_of(&channel.node);
        // A curve wants two samples at least: a single key holds through the clip.
        let mut keys = channel.keys.clone();
        if keys.len() == 1 {
            keys.push((clip.length.max(keys[0].0 + 1e-3), keys[0].1));
        }
        if channel.is_rotation {
            let samples = keys
                .iter()
                .map(|(t, q)| (*t, Quat::from_xyzw(q[0], q[1], q[2], q[3]).normalize()));
            if let Ok(curve) = UnevenSampleAutoCurve::new(samples) {
                out.add_curve_to_target(
                    target,
                    AnimatableCurve::new(animated_field!(Transform::rotation), curve),
                );
            }
        } else if channel.what == "translation" {
            let base = rest.get(&channel.node).copied().unwrap_or(Vec3::ZERO);
            let mut points: Vec<(f32, Vec3)> = keys
                .iter()
                .map(|(t, v)| (*t, base + Vec3::new(v[0], v[1], v[2])))
                .collect();
            if channel.node == ROOT && !travelling {
                let (first, last) = (points[0], points[points.len() - 1]);
                let travel = (last.1 - first.1).truncate();
                let span = (last.0 - first.0).max(1e-3);
                speed = travel.length() / span;
                // Taken out as the clip goes: the root stays over its first place in the plane.
                for (t, p) in &mut points {
                    let along = travel * ((*t - first.0) / span);
                    *p -= along.extend(0.0);
                }
            }
            if let Ok(curve) = UnevenSampleAutoCurve::new(points) {
                out.add_curve_to_target(
                    target,
                    AnimatableCurve::new(animated_field!(Transform::translation), curve),
                );
            }
        }
    }
    (out, speed)
}
