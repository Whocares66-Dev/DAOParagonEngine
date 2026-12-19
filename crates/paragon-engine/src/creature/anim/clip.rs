use bevy::animation::{AnimationTargetId, animated_field};
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use paragon_assets::Clip;

/// Tiny weight on `layers.base` for the rest-pose baseline clip: normalized to 1.0 on any bone no
/// normal clip keys (so additive clips always add onto the skeleton's rest pose instead of
/// `Vec3::ZERO`/`Quat::IDENTITY`), while negligible (< 0.001%) wherever a normal clip is active.
pub const REST_BASELINE_WEIGHT: f32 = 1e-5;

/// The skeleton's canonical bone name and rest translation.
fn rest_entry<'a>(rest: &'a HashMap<String, Vec3>, node: &str) -> Option<(&'a str, Vec3)> {
    let (name, &v) = if node.bytes().any(|b| b.is_ascii_uppercase()) {
        rest.get_key_value(&node.to_ascii_lowercase())?
    } else {
        rest.get_key_value(node)?
    };
    Some((name, v))
}

pub(super) fn rest_for(rest: &HashMap<String, Vec3>, node: &str) -> Vec3 {
    rest_entry(rest, node).map_or(Vec3::ZERO, |(_, v)| v)
}

/// `BlendTreeVector3` (`0x00544140`) defaults any unkeyed leaf to a zero translation delta.
/// Bevy normalizes each property separately, so a fading clip would otherwise supply the entire
/// translation whenever the incoming normal clip omits a translation channel on a bone it rotates.
/// Filling constant rest translations for rotated bones handles those tracks cleanly while leaving
/// additive and override clips sparse.
pub(super) fn default_translations<'a>(
    clip: &'a Clip,
    rest: &'a HashMap<String, Vec3>,
) -> impl Iterator<Item = (&'a str, Vec3)> {
    let channels = if clip.additive || clip.is_override || rest.is_empty() {
        &[][..]
    } else {
        clip.channels.as_slice()
    };
    let translated: HashSet<_> = channels
        .iter()
        .filter(|c| !c.keys.is_empty() && c.what == "translation")
        .filter_map(|c| rest_entry(rest, &c.node).map(|(name, _)| name))
        .collect();
    channels
        .iter()
        .filter(|c| c.is_rotation && !c.keys.is_empty())
        .filter_map(move |c| rest_entry(rest, &c.node))
        .filter(move |(name, _)| !translated.contains(*name))
}

/// A clip's node's target, the same for the clip's channel and the model's node of that name.
pub fn target_of(node: &str) -> AnimationTargetId {
    if !node.bytes().any(|b| b.is_ascii_uppercase()) {
        return std::iter::once(node).collect();
    }
    if node.len() <= 64 {
        let mut buf = [0u8; 64];
        let slice = &mut buf[..node.len()];
        slice.copy_from_slice(node.as_bytes());
        slice.make_ascii_lowercase();
        if let Ok(lower) = std::str::from_utf8(slice) {
            return std::iter::once(lower).collect();
        }
    }
    let lower = node.to_ascii_lowercase();
    std::iter::once(lower.as_str()).collect()
}

/// A game clip as a Bevy one for a model whose nodes rest at `rest` (their translations, by name in lower case), on
/// an object with no animation scale: a placeable's, a room's.
pub fn bevy_clip(clip: &Clip, rest: &HashMap<String, Vec3>) -> AnimationClip {
    authored_clip(clip, rest, Vec3::ONE)
}

/// A game clip as a Bevy one for a figure whose nodes rest at `rest` and whose animation scale is `scale` (apr_base's
/// ModelScaleX/Y/Z, `Vec3::ONE` where its row gives none): each translation key, a delta from the node's rest, is
/// multiplied by the scale axis by axis before it is added to the rest, unless the clip ignores the scale (core's
/// `clip_translation_scale`: `SampleVector3Track` 0x00811A60 multiplies the sampled key, 0x00811AFE-0x00811B10, by the
/// vector `CollectActiveClips` 0x008149D0 gave the clip). The exe scales each sample as it is blended; a key scaled and
/// then blended straight between its neighbours is the same value. Rotations are not scaled.
pub fn bevy_clip_scaled(clip: &Clip, rest: &HashMap<String, Vec3>, scale: Vec3) -> AnimationClip {
    let mut out = authored_clip(clip, rest, scale);
    for (node, value) in default_translations(clip, rest) {
        out.add_curve_to_target(
            target_of(node),
            AnimatableCurve::new(
                animated_field!(Transform::translation),
                ConstantCurve::new(Interval::EVERYWHERE, value),
            ),
        );
    }
    out
}

fn authored_clip(clip: &Clip, rest: &HashMap<String, Vec3>, scale: Vec3) -> AnimationClip {
    let scale = Vec3::from_array(paragon_core::animation::character::clip_translation_scale(
        scale.to_array(),
        clip.ignore_scale,
    ));
    let mut out = AnimationClip::default();
    for channel in &clip.channels {
        if channel.keys.is_empty() {
            continue;
        }
        // A curve wants two samples at least: a single key holds through the clip.
        let extra = (channel.keys.len() == 1).then(|| (clip.length.max(channel.keys[0].0 + 1e-3), channel.keys[0].1));
        if channel.is_rotation {
            let target = target_of(&channel.node);
            let samples = channel
                .keys
                .iter()
                .copied()
                .chain(extra)
                .map(|(t, q)| (t, Quat::from_xyzw(q[0], q[1], q[2], q[3]).normalize()));
            if let Ok(curve) = UnevenSampleAutoCurve::new(samples) {
                out.add_curve_to_target(
                    target,
                    AnimatableCurve::new(animated_field!(Transform::rotation), curve),
                );
            }
        } else if channel.what == "translation" {
            let target = target_of(&channel.node);
            // Additive clips store pure translation deltas added on top of the base/rest pose by
            // `layers.add`; adding `base` here would double-count rest when a base clip keys the
            // bone, or collapse toward origin at partial weight when none does.
            let base = if clip.additive {
                Vec3::ZERO
            } else {
                rest_for(rest, &channel.node)
            };
            let samples = channel
                .keys
                .iter()
                .copied()
                .chain(extra)
                .map(|(t, v)| (t, base + scale * Vec3::new(v[0], v[1], v[2])));
            if let Ok(curve) = UnevenSampleAutoCurve::new(samples) {
                out.add_curve_to_target(
                    target,
                    AnimatableCurve::new(animated_field!(Transform::translation), curve),
                );
            }
        }
    }
    // The same ANI duration drives the game and Bevy, even for a held pose.
    out.set_duration(clip.length);
    out
}

/// Builds a constant rest-pose clip for the named skeleton bones (case-insensitive) so `layers.base`
/// always seeds Bevy's blend register with `(rest_translation, rest_rotation)` when an additive clip
/// drives bones that no active normal/override clip keys.
pub fn rest_baseline_clip(
    nodes: impl IntoIterator<Item = String>,
    translations: &HashMap<String, Vec3>,
    rotations: &HashMap<String, Quat>,
) -> Option<AnimationClip> {
    let mut seen = HashSet::new();
    let mut out = AnimationClip::default();
    let mut added = false;
    for node in nodes {
        let lower = if node.bytes().any(|b| b.is_ascii_uppercase()) {
            node.to_ascii_lowercase()
        } else {
            node
        };
        if !seen.insert(lower.clone()) {
            continue;
        }
        let target = target_of(&lower);
        if let Some(&t) = translations.get(&lower)
            && let Ok(curve) = UnevenSampleAutoCurve::new([(0.0, t), (1.0, t)])
        {
            out.add_curve_to_target(
                target,
                AnimatableCurve::new(animated_field!(Transform::translation), curve),
            );
            added = true;
        }
        if let Some(&r) = rotations.get(&lower)
            && let Ok(curve) = UnevenSampleAutoCurve::new([(0.0, r), (1.0, r)])
        {
            out.add_curve_to_target(
                target,
                AnimatableCurve::new(animated_field!(Transform::rotation), curve),
            );
            added = true;
        }
    }
    added.then_some(out)
}
