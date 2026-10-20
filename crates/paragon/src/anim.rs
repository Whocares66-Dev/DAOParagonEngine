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

/// A clip of the install read and parsed once a run, by its name without case: the creatures of an area share most
/// of their clips (a walk, a pause, the swings), and the parse is a call into the core for every key (issue #93).
/// The install does not change while Paragon runs, so the clip does not either.
pub fn read_clip(install: &daolib_sys::Index, name: &str) -> daolib_sys::Result<std::sync::Arc<Clip>> {
    use std::sync::{Arc, Mutex, OnceLock};
    static CLIPS: OnceLock<Mutex<std::collections::HashMap<String, daolib_sys::Result<Arc<Clip>>>>> = OnceLock::new();
    let key = name.to_ascii_lowercase();
    let clips = CLIPS.get_or_init(Default::default);
    if let Some(found) = clips.lock().ok().and_then(|c| c.get(&key).cloned()) {
        return found;
    }
    let made = install.read(name).and_then(|b| Clip::parse(&b)).map(Arc::new);
    if let Ok(mut c) = clips.lock() {
        c.insert(key, made.clone());
    }
    made
}

/// The node the clips' root motion is on.
const ROOT: &str = "root";

/// A clip's node's target, the same for the clip's channel and the model's node of that name.
pub fn target_of(node: &str) -> AnimationTargetId {
    AnimationTargetId::from_name(&Name::new(node.to_ascii_lowercase()))
}

/// What of a skeleton's rest makes a clip's Bevy form differ ([`bevy_clip`] reads the rest only at the nodes the clip
/// translates): equal for two creatures that rest alike where the clip moves them, so that they share the clip made.
pub fn rest_key(clip: &Clip, rest: &HashMap<String, Vec3>) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::hash::DefaultHasher::new();
    let mut count = 0;
    for channel in clip
        .channels
        .iter()
        .filter(|c| !c.keys.is_empty() && !c.is_rotation && c.what == "translation")
    {
        channel.node.hash(&mut hasher);
        rest.get(&channel.node)
            .map(|v| v.to_array().map(f32::to_bits))
            .hash(&mut hasher);
        count += 1;
    }
    format!("{:016x}/{count}", hasher.finish())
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

#[cfg(test)]
mod tests {
    use super::*;
    use daolib_sys::ClipChannel;

    fn channel(node: &str, what: &str, rotation: bool) -> ClipChannel {
        ClipChannel {
            node: node.into(),
            what: what.into(),
            is_rotation: rotation,
            keys: vec![(0.0, [0.0, 0.0, 0.0, 1.0]), (1.0, [1.0, 0.0, 0.0, 1.0])],
        }
    }

    /// The clip made for a rest is the clip made for another rest that agrees with it where the clip translates, and
    /// only there: creatures share the clip as made, by the key.
    #[test]
    fn a_clips_key_follows_the_rest_where_it_translates() {
        let clip = Clip {
            length: 1.0,
            additive: false,
            channels: vec![
                channel("root", "translation", false),
                channel("bone_a", "rotation", true),
                channel("bone_b", "translation", false),
            ],
        };
        let rest = |a: Vec3, root: Vec3, b: Vec3| {
            HashMap::from_iter([
                ("bone_a".to_owned(), a),
                ("root".to_owned(), root),
                ("bone_b".to_owned(), b),
            ])
        };
        let base = rest(Vec3::X, Vec3::Y, Vec3::Z);
        // A node the clip only turns, or one it does not name, does not matter.
        let mut other = rest(Vec3::splat(9.0), Vec3::Y, Vec3::Z);
        other.insert("not_in_the_clip".into(), Vec3::ONE);
        assert_eq!(rest_key(&clip, &base), rest_key(&clip, &other));
        assert_eq!(
            bevy_clip(&clip, &base).1.to_bits(),
            bevy_clip(&clip, &other).1.to_bits()
        );
        // One it translates does.
        assert_ne!(
            rest_key(&clip, &base),
            rest_key(&clip, &rest(Vec3::X, Vec3::Y, Vec3::splat(2.0)))
        );
        // And a node with no rest is not a node with the zero rest in the key (as the clip takes it for both: equal
        // results, so either key is right, but the two keys are not mistaken for a third).
        let missing = HashMap::from_iter([("root".to_owned(), Vec3::Y)]);
        assert_ne!(rest_key(&clip, &base), rest_key(&clip, &missing));
    }
}
