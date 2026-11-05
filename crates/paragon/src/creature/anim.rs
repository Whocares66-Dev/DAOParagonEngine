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
//! Root motion: a clip's channels are bound to the model's nodes by name and played as they are, the root's
//! with them (`ModelAnimation::BindTracks` 0x008164C0, read for #353): nothing of its travel is taken out. A
//! walk or run loop's root does not travel (the creature is moved at apr_base's Game_*Speed, the loop played
//! at speed / Anim_*Speed); a start, stop or turn moves the creature by its `.gad`'s gob channels (#353).

use bevy::animation::{AnimationTargetId, animated_field};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use daolib_sys::Clip;

/// The two layers of a creature's animation graph: its base clips blended as the exe's normal tree is (`base`, a blend, the
/// ratio of their weights), and over them the clips whose own flag, AnimationIsAdditive (4011, ModelAnimation +0x2D), puts
/// them in the additive list (`add`: the sampler 0x00544620 puts each key on as slerp(identity, key, weight) x pose, DAOLib
/// dev/ANIMATION.md "Additive and override clips"). A clip with the flag holds deltas near the identity, not a pose: played as
/// a base clip its few keys would replace the bones they name with the identity and turn the body over (the mabari's
/// hit, `c_dog.dmg_v1`; #414). The flag is the clip's, not its row's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layers {
    pub add: AnimationNodeIndex,
    pub base: AnimationNodeIndex,
}

impl Layers {
    /// The layers of a new graph, under its root.
    pub fn new(graph: &mut AnimationGraph) -> Self {
        let add = graph.add_additive_blend(1.0, graph.root);
        let base = graph.add_blend(1.0, add);
        Self { add, base }
    }

    /// Where a clip of the flag hangs.
    pub fn parent(&self, additive: bool) -> AnimationNodeIndex {
        if additive { self.add } else { self.base }
    }

    /// The layers over a graph whose clips all hang from its root, as `AnimationGraph::from_clips` makes it: each clip moved
    /// under the layer its flag names.
    pub fn over(graph: &mut AnimationGraph, clips: impl Iterator<Item = (AnimationNodeIndex, bool)>) -> Self {
        let layers = Self::new(graph);
        for (node, additive) in clips {
            graph.remove_edge(graph.root, node);
            graph.add_edge(layers.parent(additive), node);
        }
        layers
    }
}

/// What `CCCreature::AnimationStepLength` (0x006957A0) asks of a creature's animation set, row by row. Lengths are
/// milliseconds (`AnimBase::GetNodeLengthById` 0x00A5F7A0: 0 for a row with no clip).
pub struct StepRows<'a> {
    /// The row's clip length in ms; 0 where the creature has none.
    pub length_ms: &'a dyn Fn(i32) -> i32,
    /// Whether the creature's trees have a node for the row (`FindNodeByAnimationId`).
    pub has_node: &'a dyn Fn(i32) -> bool,
    /// Whether the row loops (`IsAnimationLooping`).
    pub loops: &'a dyn Fn(i32) -> bool,
    /// The row's TransitionTo (`GdaTables::GetAnimTransitionTo`).
    pub transition_to: &'a dyn Fn(i32) -> i32,
    /// The time in ms of the row's clip event with this id (`ClipEventsEntry::GetEventTimeMs`), if it has one.
    pub event_ms: &'a dyn Fn(i32, i32) -> Option<i32>,
    /// The killer's deathblow attack row (`GetDeathblowAttackAnimationId`) and death row (`GetKillerDeathAnimation`), where
    /// the creature has a killer.
    pub killer: Option<(i32, i32)>,
}

/// `CCCreature::AnimationStepLength` (0x006957A0), for a creature with a model (none: 0): a looping row is its node's
/// length; a row with the clip event 0x1F adds the killer's deathblow attack row's length, with 0x20 the killer's death
/// row's; any other sums the lengths along TransitionTo up to the first looping row, at most 5 steps. Milliseconds.
pub fn animation_step_length(rows: &StepRows, row: i32) -> i32 {
    if (rows.loops)(row) {
        return (rows.length_ms)(row);
    }
    if (rows.has_node)(row) {
        let other = if (rows.event_ms)(row, 0x1f).is_some() {
            Some(true)
        } else if (rows.event_ms)(row, 0x20).is_some() {
            Some(false)
        } else {
            None
        };
        if let Some(attack) = other {
            let own = (rows.length_ms)(row);
            return match rows.killer {
                None => own,
                Some((attack_row, death_row)) => own + (rows.length_ms)(if attack { attack_row } else { death_row }),
            };
        }
    }
    let (mut sum, mut at) = (0, row);
    for _ in 0..5 {
        sum += (rows.length_ms)(at);
        at = (rows.transition_to)(at);
        if (rows.loops)(at) {
            break;
        }
    }
    sum
}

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

/// A game clip as a Bevy one for a model whose nodes rest at `rest` (their translations, by name in lower case).
pub fn bevy_clip(clip: &Clip, rest: &HashMap<String, Vec3>) -> AnimationClip {
    let mut out = AnimationClip::default();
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
            let points: Vec<(f32, Vec3)> = keys
                .iter()
                .map(|(t, v)| (*t, base + Vec3::new(v[0], v[1], v[2])))
                .collect();
            if let Ok(curve) = UnevenSampleAutoCurve::new(points) {
                out.add_curve_to_target(
                    target,
                    AnimatableCurve::new(animated_field!(Transform::translation), curve),
                );
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use daolib_sys::ClipChannel;

    /// A clip flagged additive hangs on the additive layer, the others on the base's, and none from the root (#414).
    #[test]
    fn a_flagged_clip_is_on_the_additive_layer() {
        let mut graph = AnimationGraph::new();
        let handles = [Handle::<AnimationClip>::default(), Handle::<AnimationClip>::default()];
        let nodes: Vec<_> = graph.add_clips(handles, 1.0, graph.root).collect();
        let layers = Layers::over(&mut graph, [(nodes[0], false), (nodes[1], true)].into_iter());
        let edges: Vec<_> = graph
            .graph
            .edge_indices()
            .filter_map(|e| graph.graph.edge_endpoints(e))
            .collect();
        assert!(edges.contains(&(layers.base, nodes[0])) && edges.contains(&(layers.add, nodes[1])));
        assert!(!edges.contains(&(graph.root, nodes[0])) && !edges.contains(&(graph.root, nodes[1])));
        assert!(edges.contains(&(graph.root, layers.add)) && edges.contains(&(layers.add, layers.base)));
    }

    /// The mabari's hit (anim_base 103, `c_dog.dmg_v1`) is flagged additive and its keys are deltas: a spine bone of it is
    /// within a few degrees of the identity, which a base clip would read as the bone's pose (the dog turned over). (sampler 0x00544620).
    #[test]
    fn the_dogs_hit_clip_is_additive_deltas() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let clip = read_clip(&install, "c_dog.dmg_v1.ani").expect("clip");
        assert!(clip.additive, "c_dog.dmg_v1 is flagged additive");
        for c in clip.channels.iter().filter(|c| c.is_rotation) {
            for (_, k) in &c.keys {
                let angle = 2.0 * k[3].abs().clamp(0.0, 1.0).acos().to_degrees();
                assert!(angle < 60.0, "{} turns {angle} degrees: a delta, not a pose", c.node);
            }
        }
    }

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

    /// `AnimationStepLength`: a death row's length is its own when its TransitionTo loops; a chain sums to the first loop, at
    /// most 5 rows; a looping row is its own; a row with event 0x1F adds the killer's attack row.
    #[test]
    fn the_step_length_sums_to_the_first_loop() {
        let length = |r: i32| match r {
            250 => 2700,
            3 => 900,
            10 => 1000,
            11 => 2000,
            12 => 4000,
            90 => 1500,
            91 => 700,
            _ => 0,
        };
        let transition = |r: i32| match r {
            250 => 3,
            10 => 11,
            11 => 12,
            r => r + 1000,
        };
        let loops = |r: i32| matches!(r, 3 | 12 | 1000..);
        let events = |r: i32, id: i32| (r == 90 && id == 0x1f).then_some(100);
        let rows = StepRows {
            length_ms: &length,
            has_node: &|r| r != 0,
            loops: &loops,
            transition_to: &transition,
            event_ms: &events,
            killer: Some((91, 0)),
        };
        assert_eq!(animation_step_length(&rows, 250), 2700);
        assert_eq!(animation_step_length(&rows, 3), 900);
        assert_eq!(animation_step_length(&rows, 10), 3000);
        assert_eq!(animation_step_length(&rows, 90), 2200);
        let alone = StepRows { killer: None, ..rows };
        assert_eq!(animation_step_length(&alone, 90), 1500);
    }
}
