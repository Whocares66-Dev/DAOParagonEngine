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

/// Which of the sampler's three lists a clip's entry goes to, by the clip's own flags (`ModelAnimationTree::CollectActiveClips`
/// 0x008149D0, the lists `GraphicsStructures::Object` slot 49 0x0054D4B0 clears: normal +0x208, override +0x218, additive
/// +0x228). The flags are the clip's, not its row's (`AnimationManager::IsAdditive` 0x0080FEC0 and `IsOverride` 0x0080FFA0
/// read the same bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sampling {
    /// Neither flag: the normal tree, its weights a ratio (divided by their sum, 0x0054D6C1..0x0054D70E).
    #[default]
    Normal,
    /// AnimationIsOverride (4012, ModelAnimation +0x2C, tested at 0x00814B84): the override list.
    Override,
    /// AnimationIsAdditive (4011, ModelAnimation +0x2D, tested first, at 0x00814B00): the additive list, whatever +0x2C says.
    Additive,
}

impl Sampling {
    /// The list a clip's entry goes to (0x008149D0: +0x2D tested before +0x2C).
    pub fn of(clip: &Clip) -> Self {
        if clip.additive {
            Self::Additive
        } else if clip.is_override {
            Self::Override
        } else {
            Self::Normal
        }
    }

    /// The weight Bevy plays a clip of this list at for the exe's entry weight `weight` (the entry's +0xC, its tween's weight
    /// unscaled, 0x008149D0). The override layer ([`Layers`]) blends its clips after the normal layer, which comes in at
    /// [`NORMAL_LAYER_WEIGHT`]: Bevy's running mean gives an override clip of weight `w'` the share `w' / (1 + w')`, so the
    /// exe's `slerp(normal, override, w)` (the sampler 0x00545020, its step 0x00811130) wants `w' = w / (1 - w)`, and a
    /// weight of 1 or more the override alone (`paragon_core::animation::clip_set::override_weight`). The other lists take
    /// the weight as it is.
    pub fn bevy_weight(self, weight: f32) -> f32 {
        match self {
            Self::Override => paragon_core::animation::clip_set::override_weight(weight, NORMAL_LAYER_WEIGHT),
            Self::Normal | Self::Additive => weight,
        }
    }
}

/// The weight the normal layer's blend comes into the override layer at: the exe's normal tree is a ratio of its weights
/// (divided by their sum, `GraphicsStructures::Object` slot 49 at 0x0054D6C1..0x0054D70E), so it is the whole, 1, whatever
/// its clips' weights.
pub const NORMAL_LAYER_WEIGHT: f32 = 1.0;

/// The three layers of a creature's animation graph, the sampler's three lists (`GraphicsStructures::Object` slot 51
/// 0x00549E30, its rotation 0x00545020, vec3 0x00544E20 and float 0x00544F30; DAOLib dev/ANIMATION.md "Additive and override
/// clips"), each clip on its own flags' layer ([`Sampling`]):
///
/// - `base`, a blend: the normal clips as the exe's normal tree blends them, the ratio of their weights (0x00544700).
/// - `over`, a blend of `base` (at [`NORMAL_LAYER_WEIGHT`]) and then the override clips: the exe's override pass (0x00544510)
///   is a running weighted mean of its entries, `W' = W + w`, `acc = slerp(acc, q, w / W')` (0x00811130), as Bevy's blend is,
///   and its result `Qo` of total weight `Wo` replaces the normal blend `Qn` by `Wo` (`slerp(Qn, Qo, Wo)`, `Qo` alone at 1 or
///   more). Bevy blends a node's children in the order of their indices, and `base` is made before any clip, so it comes
///   first; each override clip is played at [`Sampling::bevy_weight`] of its weight. An override clip replaces only the bones
///   it keys (the equip overlays the arm chain, `mh_o.arms` the shoulders): a bone it does not key is the normal blend's.
/// - `add`, an additive blend of `over` and then the additive clips: the sampler puts each key on as
///   slerp(identity, key, weight) x pose (0x00544620). A clip with the flag holds deltas near the identity, not a pose:
///   played as a base clip its few keys would replace the bones they name with the identity and turn the body over (the
///   mabari's hit, `c_dog.dmg_v1`; #414).
///
/// Where several override clips play at once over different bones, `Wo` is per bone in the exe (the sum of the weights of
/// those that key it), while Bevy's blend passes `over` the one weight each clip is played at: each override clip's weight
/// is reckoned against the whole of the normal layer as if it alone keyed the bone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layers {
    pub add: AnimationNodeIndex,
    pub over: AnimationNodeIndex,
    pub base: AnimationNodeIndex,
}

impl Layers {
    /// The layers of a new graph, under its root.
    pub fn new(graph: &mut AnimationGraph) -> Self {
        let add = graph.add_additive_blend(1.0, graph.root);
        let over = graph.add_blend(1.0, add);
        let base = graph.add_blend(NORMAL_LAYER_WEIGHT, over);
        Self { add, over, base }
    }

    /// Where a clip of the list hangs.
    pub fn parent(&self, sampling: Sampling) -> AnimationNodeIndex {
        match sampling {
            Sampling::Normal => self.base,
            Sampling::Override => self.over,
            Sampling::Additive => self.add,
        }
    }

    /// The node for a row the creature's trees don't have: a blend with nothing under it, so playing it poses nothing. The
    /// exe's creature takes such a row as any other (`AnimBase::SetCurrentAnimation` 0x00A5FCC0 records it as the current
    /// animation), finds no clip of its name in the trees, and the row before is weighted out over the blend
    /// (`AnimBase::PlayCurrentAnimation` 0x00A5F9C0's `SetWeightById` of the previous row to 0); its step length is still
    /// counted (`CCCreature::AnimationStepLength` 0x006957A0).
    pub fn missing_row(&self, graph: &mut AnimationGraph) -> AnimationNodeIndex {
        graph.add_blend(1.0, self.base)
    }
}

/// Which of a graph's clip nodes are not the normal tree's ([`Sampling`]): the additive clips and the override clips, by
/// their clips' own flags. A node not in either is a normal one.
#[derive(Clone, Debug, Default)]
pub struct ClipKinds {
    additive: std::collections::HashSet<AnimationNodeIndex>,
    overriding: std::collections::HashSet<AnimationNodeIndex>,
}

impl ClipKinds {
    /// Records a node's list.
    pub fn insert(&mut self, node: AnimationNodeIndex, sampling: Sampling) {
        match sampling {
            Sampling::Normal => {}
            Sampling::Override => _ = self.overriding.insert(node),
            Sampling::Additive => _ = self.additive.insert(node),
        }
    }

    /// A node's list: normal where it was recorded as neither.
    pub fn of(&self, node: AnimationNodeIndex) -> Sampling {
        if self.additive.contains(&node) {
            Sampling::Additive
        } else if self.overriding.contains(&node) {
            Sampling::Override
        } else {
            Sampling::Normal
        }
    }

    /// The weight Bevy plays a node at for the exe's entry weight (its list's [`Sampling::bevy_weight`]).
    pub fn bevy_weight(&self, node: AnimationNodeIndex, weight: f32) -> f32 {
        self.of(node).bevy_weight(weight)
    }
}

/// A creature's animation graph: the node its pause (anim_base row 1) plays, and its other clips' nodes in the order given,
/// each under the layer its flags name, and which of them are not the normal tree's.
pub struct CreatureGraph {
    pub graph: AnimationGraph,
    pub layers: Layers,
    pub pause: AnimationNodeIndex,
    pub nodes: Vec<AnimationNodeIndex>,
    pub kinds: ClipKinds,
}

/// Builds a creature's graph from its pause clip, where its trees have one, and its other clips, each with its list.
/// A creature with a model plays its rows whatever its trees hold: `CCCreature::AnimationStepLength` 0x006957A0 tests only
/// for the model's AnimBase (+0x154, at 0x006957A6), never for a pause. So a creature whose trees have no pause still gets
/// its graph and every other row; its pause is a row it lacks ([`Layers::missing_row`]).
pub fn creature_graph(
    pause: Option<(Handle<AnimationClip>, Sampling)>,
    clips: impl IntoIterator<Item = (Handle<AnimationClip>, Sampling)>,
) -> CreatureGraph {
    let mut graph = AnimationGraph::new();
    let layers = Layers::new(&mut graph);
    let mut kinds = ClipKinds::default();
    let mut hang = |graph: &mut AnimationGraph, clip: Handle<AnimationClip>, sampling: Sampling| {
        let node = graph.add_clip(clip, 1.0, layers.parent(sampling));
        kinds.insert(node, sampling);
        node
    };
    let pause = match pause {
        Some((clip, sampling)) => hang(&mut graph, clip, sampling),
        None => layers.missing_row(&mut graph),
    };
    let nodes = clips
        .into_iter()
        .map(|(clip, sampling)| hang(&mut graph, clip, sampling))
        .collect();
    CreatureGraph {
        graph,
        layers,
        pause,
        nodes,
        kinds,
    }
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

    fn edges(graph: &AnimationGraph) -> Vec<(AnimationNodeIndex, AnimationNodeIndex)> {
        graph
            .graph
            .edge_indices()
            .filter_map(|e| graph.graph.edge_endpoints(e))
            .collect()
    }

    /// A clip flagged additive hangs on the additive layer, the others on the base's, and none from the root (#414).
    #[test]
    fn a_flagged_clip_is_on_the_additive_layer() {
        let clips = [
            (Handle::<AnimationClip>::default(), Sampling::Normal),
            (Handle::<AnimationClip>::default(), Sampling::Additive),
        ];
        let CreatureGraph {
            graph, layers, nodes, ..
        } = creature_graph(Some((Handle::<AnimationClip>::default(), Sampling::Normal)), clips);
        let edges = edges(&graph);
        assert!(edges.contains(&(layers.base, nodes[0])) && edges.contains(&(layers.add, nodes[1])));
        assert!(!edges.contains(&(graph.root, nodes[0])) && !edges.contains(&(graph.root, nodes[1])));
        assert!(edges.contains(&(graph.root, layers.add)) && edges.contains(&(layers.add, layers.over)));
        assert!(edges.contains(&(layers.over, layers.base)));
    }

    /// A clip flagged override (AnimationIsOverride, ModelAnimation +0x2C) is the override list's (0x008149D0), not the
    /// normal tree's: it hangs on the override layer, over the normal layer and blended after it (Bevy blends a node's
    /// children by index, and the normal layer is made first), so its weight replaces the normal pose rather than being a
    /// ratio of it (#473). Its node is recorded as an override's, whose weight the clip set plays as the override share.
    #[test]
    fn a_clip_flagged_override_is_on_the_override_layer_after_the_normal_one() {
        let clips = [
            (Handle::<AnimationClip>::default(), Sampling::Override),
            (Handle::<AnimationClip>::default(), Sampling::Normal),
            (Handle::<AnimationClip>::default(), Sampling::Additive),
        ];
        let CreatureGraph {
            graph,
            layers,
            nodes,
            kinds,
            ..
        } = creature_graph(Some((Handle::<AnimationClip>::default(), Sampling::Normal)), clips);
        let edges = edges(&graph);
        assert!(
            edges.contains(&(layers.over, nodes[0])),
            "the override clip on the override layer"
        );
        assert!(
            !edges.contains(&(layers.base, nodes[0])),
            "not in the normal tree's ratio"
        );
        assert!(edges.contains(&(layers.base, nodes[1])));
        assert!(
            layers.base.index() < nodes[0].index(),
            "the normal layer is blended before the override clips"
        );
        assert_eq!(
            nodes.iter().map(|&n| kinds.of(n)).collect::<Vec<_>>(),
            [Sampling::Override, Sampling::Normal, Sampling::Additive]
        );
    }

    /// The override clip's weight against the normal layer's: Bevy's blend gives a clip played at `w'` after a layer at
    /// [`NORMAL_LAYER_WEIGHT`] the share `w' / (NORMAL_LAYER_WEIGHT + w')` (its running mean), which is the exe's override
    /// weight `w` itself (`slerp(Qn, Qo, Wo)`, the sampler 0x00545020), and all but the whole at a weight of 1 (`Qo` alone).
    /// The other lists play the weight as it is.
    #[test]
    fn an_override_clips_share_of_the_pose_is_its_weight() {
        let share = |w: f32| {
            let played = Sampling::Override.bevy_weight(w);
            played / (NORMAL_LAYER_WEIGHT + played)
        };
        for w in [0.0, 0.25, 0.5, 0.9] {
            assert!((share(w) - w).abs() < 1e-5, "{w}: {}", share(w));
        }
        assert!(
            share(1.0) > 0.999 && share(2.0) > 0.999,
            "at 1 or more the override alone"
        );
        assert_eq!(Sampling::Normal.bevy_weight(0.25), 0.25);
        assert_eq!(Sampling::Additive.bevy_weight(0.25), 0.25);
    }

    fn flagged(additive: bool, is_override: bool) -> Clip {
        Clip {
            length: 1.0,
            additive,
            is_override,
            channels: Vec::new(),
        }
    }

    /// `CollectActiveClips` (0x008149D0) tests the additive flag (+0x2D, at 0x00814B00) before the override flag (+0x2C, at
    /// 0x00814B84): a clip with both is the additive list's; one with neither the normal tree's.
    #[test]
    fn collect_active_clips_0x008149d0_tests_additive_before_override() {
        assert_eq!(Sampling::of(&flagged(false, false)), Sampling::Normal);
        assert_eq!(Sampling::of(&flagged(false, true)), Sampling::Override);
        assert_eq!(Sampling::of(&flagged(true, false)), Sampling::Additive);
        assert_eq!(Sampling::of(&flagged(true, true)), Sampling::Additive);
    }

    /// The install's override clips are read as such (AnimationIsOverride 4012): the humanoid body overlay `mh_o.arms`, the
    /// overlay flinch `mh_o.rct_odmg_v1` and the sword's combat-enter overlay `mh_c.sw_o_ent`; the eyelids' clip is additive
    /// (DAOLib dev/ANIMATION.md, the mh_o.* table).
    #[test]
    fn the_overlay_clips_are_override_by_their_flag() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        for name in ["mh_o.arms.ani", "mh_o.rct_odmg_v1.ani", "mh_c.sw_o_ent.ani"] {
            let clip = read_clip(&install, name).expect("clip");
            assert_eq!(Sampling::of(&clip), Sampling::Override, "{name}");
        }
        let eyelids = read_clip(&install, "mh_o.eyelids.ani").expect("clip");
        assert_eq!(Sampling::of(&eyelids), Sampling::Additive);
    }

    /// A creature whose trees have no pause clip still has its graph: every other clip has its node under its layer, and
    /// its pause is a node with no clip under the base layer, so playing it poses nothing. The exe's creature plays its rows
    /// whatever its trees hold (`CCCreature::AnimationStepLength` 0x006957A0 tests only for the model's AnimBase); #504.
    #[test]
    fn a_creature_without_a_pause_clip_keeps_its_other_rows() {
        let clips = [
            (Handle::<AnimationClip>::default(), Sampling::Normal),
            (Handle::<AnimationClip>::default(), Sampling::Additive),
        ];
        let made = creature_graph(None, clips);
        assert_eq!(made.nodes.len(), 2, "a node for each of its other clips");
        let edges = edges(&made.graph);
        assert!(edges.contains(&(made.layers.base, made.nodes[0])));
        assert!(edges.contains(&(made.layers.add, made.nodes[1])));
        assert!(
            edges.contains(&(made.layers.base, made.pause)),
            "the pause hangs on the base layer"
        );
        assert!(!made.nodes.contains(&made.pause), "the pause is its own node");
        assert!(
            matches!(
                made.graph.get(made.pause).map(|n| &n.node_type),
                Some(bevy::animation::graph::AnimationNodeType::Blend)
            ),
            "the missing pause plays no clip"
        );
        assert!(
            !edges.iter().any(|&(from, _)| from == made.pause),
            "nothing hangs under the missing pause"
        );
    }

    /// A creature whose trees have a pause clip plays that clip as its pause, on its flag's layer.
    #[test]
    fn a_creatures_pause_clip_is_its_pause() {
        let made = creature_graph(
            Some((Handle::<AnimationClip>::default(), Sampling::Normal)),
            std::iter::empty(),
        );
        assert!(made.nodes.is_empty());
        assert!(matches!(
            made.graph.get(made.pause).map(|n| &n.node_type),
            Some(bevy::animation::graph::AnimationNodeType::Clip(_))
        ));
        let edges = edges(&made.graph);
        assert!(edges.contains(&(made.layers.base, made.pause)));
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
            is_override: false,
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
}
