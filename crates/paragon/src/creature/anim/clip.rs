use bevy::animation::{AnimationTargetId, animated_field};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_assets::Clip;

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
    bevy_clip_scaled(clip, rest, Vec3::ONE)
}

/// A game clip as a Bevy one for a figure whose nodes rest at `rest` and whose animation scale is `scale` (apr_base's
/// ModelScaleX/Y/Z, `Vec3::ONE` where its row gives none): each translation key, a delta from the node's rest, is
/// multiplied by the scale axis by axis before it is added to the rest, unless the clip ignores the scale (core's
/// `clip_translation_scale`: `SampleVector3Track` 0x00811A60 multiplies the sampled key, 0x00811AFE-0x00811B10, by the
/// vector `CollectActiveClips` 0x008149D0 gave the clip). The exe scales each sample as it is blended; a key scaled and
/// then blended straight between its neighbours is the same value. Rotations are not scaled.
pub fn bevy_clip_scaled(clip: &Clip, rest: &HashMap<String, Vec3>, scale: Vec3) -> AnimationClip {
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
            let base = rest.get(&channel.node).copied().unwrap_or(Vec3::ZERO);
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
    out
}
