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
//! A figure's animation scale (apr_base's ModelScaleX/Y/Z) multiplies that delta, axis by axis, unless the clip's file
//! says to ignore it (core's `animation::character::clip_translation_scale`, from `CollectActiveClips` 0x008149D0 and
//! `SampleVector3Track` 0x00811A60): [`bevy_clip_scaled`]. Nothing else of the figure is scaled by it.
//!
//! Root motion: a clip's channels are bound to the model's nodes by name and played as they are, the root's
//! with them (`ModelAnimation::BindTracks` 0x008164C0, read for #353): nothing of its travel is taken out. A
//! walk or run loop's root does not travel (the creature is moved at apr_base's Game_*Speed, the loop played
//! at speed / Anim_*Speed); a start, stop or turn moves the creature by its `.gad`'s gob channels (#353).

use bevy::animation::{AnimationTargetId, animated_field};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use daolib_sys::Clip;
use paragon_core::animation::clip_set::{NORMAL_LAYER_WEIGHT, Sampling};

/// The three layers of a creature's animation graph, the sampler's three lists (`GraphicsStructures::Object` slot 51
/// 0x00549E30, its rotation 0x00545020, vec3 0x00544E20 and float 0x00544F30; DAOLib dev/ANIMATION.md "Additive and
/// override clips"), each clip on its own flags' layer ([`Sampling`]):
///
/// - `base`, a blend: the normal clips as the exe's normal tree blends them, the ratio of their weights (0x00544700).
/// - `over`, a blend of `base` (at [`NORMAL_LAYER_WEIGHT`]) and then the override clips: the exe's override pass
///   (0x00544510) is a running weighted mean of its entries, `W' = W + w`, `acc = slerp(acc, q, w / W')` (0x00811130),
///   as Bevy's blend is, and its result `Qo` of total weight `Wo` replaces the normal blend `Qn` by `Wo` (`slerp(Qn,
///   Qo, Wo)`, `Qo` alone at 1 or more). Bevy blends a node's children in the order of their indices, and `base` is
///   made before any clip, so it comes first; each override clip is played at [`Sampling::layer_weight`] of its weight.
///   An override clip replaces only the bones it keys (the equip overlays the arm chain, `mh_o.arms` the shoulders): a
///   bone it does not key is the normal blend's.
/// - `add`, an additive blend of `over` and then the additive clips: the sampler puts each key on as slerp(identity,
///   key, weight) x pose (0x00544620). A clip with the flag holds deltas near the identity, not a pose: played as a
///   base clip its few keys would replace the bones they name with the identity and turn the body over (the mabari's
///   hit, `c_dog.dmg_v1`; #414).
///
/// Where several override clips play at once over different bones, `Wo` is per bone in the exe (the sum of the weights
/// of those that key it), while Bevy's blend passes `over` the one weight each clip is played at: each override clip's
/// weight is reckoned against the whole of the normal layer as if it alone keyed the bone.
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

    /// The node for a row the creature's trees don't have: a blend with nothing under it, so playing it poses nothing.
    /// The exe's creature takes such a row as any other (`AnimBase::SetCurrentAnimation` 0x00A5FCC0 records it as the
    /// current animation), finds no clip of its name in the trees, and the row before is weighted out over the blend
    /// (`AnimBase::PlayCurrentAnimation` 0x00A5F9C0's `SetWeightById` of the previous row to 0); its step length is
    /// still counted (`CCCreature::AnimationStepLength` 0x006957A0).
    pub fn missing_row(&self, graph: &mut AnimationGraph) -> AnimationNodeIndex {
        graph.add_blend(1.0, self.base)
    }
}

/// Which of a graph's clip nodes are not the normal tree's ([`Sampling`]): the additive clips and the override clips,
/// by their clips' own flags. A node not in either is a normal one.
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

    /// The weight Bevy plays a node at for the exe's entry weight (its list's [`Sampling::layer_weight`]).
    pub fn layer_weight(&self, node: AnimationNodeIndex, weight: f32) -> f32 {
        self.of(node).layer_weight(weight)
    }
}

/// A creature's animation graph: the node its pause (anim_base row 1) plays, and its other clips' nodes in the order
/// given, each under the layer its flags name, and which of them are not the normal tree's.
pub struct CreatureGraph {
    pub graph: AnimationGraph,
    pub layers: Layers,
    pub pause: AnimationNodeIndex,
    pub nodes: Vec<AnimationNodeIndex>,
    pub kinds: ClipKinds,
}

/// Builds a creature's graph from its pause clip, where its trees have one, and its other clips, each with its list. A
/// creature with a model plays its rows whatever its trees hold: `CCCreature::AnimationStepLength` 0x006957A0 tests
/// only for the model's AnimBase (+0x154, at 0x006957A6), never for a pause. So a creature whose trees have no pause
/// still gets its graph and every other row; its pause is a row it lacks ([`Layers::missing_row`]).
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

/// [`rest_key`] for a figure whose animation scale is `scale`: the key of the clip as [`bevy_clip_scaled`] makes it,
/// equal for two figures that rest alike where the clip moves them and scale its keys alike (a clip that ignores the
/// scale is made the same whatever the figure's).
pub fn fit_key(clip: &Clip, rest: &HashMap<String, Vec3>, scale: Vec3) -> String {
    let scale = paragon_core::animation::character::clip_translation_scale(scale.to_array(), clip.ignore_scale);
    let [x, y, z] = scale.map(f32::to_bits);
    format!("{}/{x:08x}{y:08x}{z:08x}", rest_key(clip, rest))
}

/// Whether a clip made for a figure carries its file's marks: a creature's rows raise theirs as Bevy's player crosses
/// them (`audio::creature_sound::add_events`, which puts in the game's marks and the sounds'); a cut's clips and the
/// party picker's poses are sought by their own players, which take their marks' times from the file themselves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Marks {
    Raised,
    Left,
}

/// What makes a clip's Bevy form differ for a figure: its file (in lower case), [`fit_key`] of the figure's rest and
/// animation scale, and whether it carries its marks.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ClipKey(String, String, Marks);

impl ClipKey {
    /// The key of `file`'s clip `clip` made for a figure resting at `rest` with the animation scale `scale`.
    pub fn new(file: &str, clip: &Clip, rest: &HashMap<String, Vec3>, scale: Vec3, marks: Marks) -> Self {
        Self(file.to_ascii_lowercase(), fit_key(clip, rest, scale), marks)
    }
}

/// The area's creature clips as Bevy's, each made once for every figure it is made the same for ([`ClipKey`]) and
/// shared by them, whether made as the area is drawn or as a creature fetches a row later: its handle and its length in
/// seconds. Emptied as an area list is loaded (world/level/area_contents.rs), so a clip is kept no longer than a graph
/// holds it.
#[derive(Resource, Default)]
pub struct ClipCache(HashMap<ClipKey, (Handle<AnimationClip>, f32)>);

impl ClipCache {
    /// Every clip let go: the next figure makes its own.
    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// The clip of `key`, of `length` seconds, `make` called to make it where none is made yet.
    pub fn get_or_make(
        &mut self,
        key: ClipKey,
        length: f32,
        make: impl FnOnce() -> Handle<AnimationClip>,
    ) -> (Handle<AnimationClip>, f32) {
        self.0.entry(key).or_insert_with(|| (make(), length)).clone()
    }
}

/// The clip of `file` (read as `clip`) for a figure resting at `rest` with the animation scale `scale`: the one the
/// area made already for such a figure, else made here ([`bevy_clip_scaled`], its marks put in where `marks` says) and
/// put into the assets under its name.
pub fn figure_clip(
    clips: &mut crate::audio::creature_sound::NamedClips,
    install: &daolib_sys::Index,
    file: &str,
    clip: &Clip,
    rest: &HashMap<String, Vec3>,
    scale: Vec3,
    marks: Marks,
) -> Handle<AnimationClip> {
    let crate::audio::creature_sound::NamedClips { assets, names, cache } = clips;
    figure_clip_in(assets, names, cache, install, file, clip, rest, scale, marks)
}

/// [`figure_clip`] over the clips' assets, names and cache held apart from the app's world (a creature's command step
/// holds them across a rule over the whole world: scripting/commands.rs).
pub fn figure_clip_in(
    assets: &mut impl std::ops::DerefMut<Target = Assets<AnimationClip>>,
    names: &mut impl std::ops::DerefMut<Target = crate::audio::creature_sound::ClipNames>,
    cache: &mut impl std::ops::DerefMut<Target = ClipCache>,
    install: &daolib_sys::Index,
    file: &str,
    clip: &Clip,
    rest: &HashMap<String, Vec3>,
    scale: Vec3,
    marks: Marks,
) -> Handle<AnimationClip> {
    let key = ClipKey::new(file, clip, rest, scale, marks);
    let made = cache.get_or_make(key, clip.length, || {
        let mut made = bevy_clip_scaled(clip, rest, scale);
        if marks == Marks::Raised {
            crate::audio::creature_sound::add_events(install, file, &mut made);
        }
        let handle = assets.add(made);
        names.insert(&handle, file, clip.length);
        handle
    });
    made.0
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
                .map(|(t, v)| (*t, base + scale * Vec3::new(v[0], v[1], v[2])))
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
    /// children by index, and the normal layer is made first), so its weight replaces the normal pose rather than being
    /// a ratio of it (#473). Its node is recorded as an override's, whose weight the clip set plays as the override
    /// share.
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

    /// A creature whose trees have no pause clip still has its graph: every other clip has its node under its layer,
    /// and its pause is a node with no clip under the base layer, so playing it poses nothing. The exe's creature plays
    /// its rows whatever its trees hold (`CCCreature::AnimationStepLength` 0x006957A0 tests only for the model's
    /// AnimBase); #504.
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

    /// The additive layer on plain values, as Bevy's additive blend node combines its children (the `add` of
    /// [`Layers`]): the pose (`over`, at its node's weight of 1) first, then each entry's key at its weight, one after
    /// another.
    fn add_layer(pose: Quat, entries: &[(Quat, f32)]) -> Quat {
        use bevy::animation::prelude::{Animatable, BlendInput};
        let start = BlendInput {
            weight: 1.0,
            value: pose,
            additive: true,
        };
        let mut value = <Quat as Animatable>::blend(std::iter::once(start));
        for &(key, weight) in entries {
            let inputs = [
                BlendInput {
                    weight: 1.0,
                    value,
                    additive: true,
                },
                BlendInput {
                    weight,
                    value: key,
                    additive: true,
                },
            ];
            value = <Quat as Animatable>::blend(inputs.into_iter());
        }
        value
    }

    /// The same rotation within rounding, by component (`q` and `-q` alike). Not by `angle_between`: its arccosine of a
    /// dot within an f32 step of 1 is already some 5e-4, so one step of rounding failed a 1e-4 bound (train 184643).
    fn near(a: Quat, b: Quat) -> bool {
        a.abs_diff_eq(b, 1e-5) || a.abs_diff_eq(-b, 1e-5)
    }

    /// `Animation::ApplyAdditiveRotation` (0x00544620) puts an entry's key on the left of the pose
    /// (0x008111E0: `slerp(identity, key, weight) * pose`), not on its right.
    #[test]
    fn an_additive_key_turns_the_pose_on_its_left() {
        let pose = Quat::from_rotation_y(0.6);
        let key = Quat::from_rotation_x(0.8);
        let out = add_layer(pose, &[(key, 1.0)]);
        assert!(near(out, key * pose), "{out:?}");
        assert!(!near(out, pose * key), "the order matters for these two");
    }

    /// An entry's weight is how much of its key's turn it adds (0x008111E0's slerp from the identity): half at 0.5.
    #[test]
    fn an_additive_keys_weight_scales_its_turn() {
        let pose = Quat::from_rotation_y(0.6);
        let out = add_layer(pose, &[(Quat::from_rotation_x(0.8), 0.5)]);
        assert!(near(out, Quat::from_rotation_x(0.4) * pose), "{out:?}");
    }

    /// An entry of no weight adds nothing (0x00544677-0x00544682 apply only a weight above 0); the clip set's floor for
    /// an additive clip (`MIN_WEIGHT`) adds no turn to be seen either.
    #[test]
    fn an_additive_entry_at_no_weight_leaves_the_pose() {
        let pose = Quat::from_rotation_y(0.6);
        let key = Quat::from_rotation_x(0.8);
        assert!(near(add_layer(pose, &[(key, 0.0)]), pose));
        let floor = paragon_core::animation::clip_set::MIN_WEIGHT;
        assert!(near(add_layer(pose, &[(key, floor)]), pose));
    }

    /// The entries go on in list order, each on the left of what came before (0x005446e0-0x005446e8).
    #[test]
    fn additive_entries_go_on_in_list_order() {
        let pose = Quat::from_rotation_y(0.6);
        let first = Quat::from_rotation_x(0.8);
        let second = Quat::from_rotation_z(0.5);
        let out = add_layer(pose, &[(first, 1.0), (second, 0.5)]);
        let expected = Quat::from_rotation_z(0.25) * first * pose;
        assert!(near(out, expected), "{out:?} {expected:?}");
        assert!(!near(out, first * Quat::from_rotation_z(0.25) * pose));
    }

    /// With no entry the pose comes back as it was handed in (0x0054464c).
    #[test]
    fn no_additive_entries_leave_the_pose() {
        let pose = Quat::from_rotation_y(0.6);
        assert!(near(add_layer(pose, &[]), pose));
    }

    /// A clip whose track for a bone has no keys adds nothing to it (0x00544689-0x00544693): its Bevy form has no curve
    /// for the bone, so the bone is not among the clip's inputs.
    #[test]
    fn a_track_without_keys_adds_nothing_to_its_bone() {
        let mut empty = channel("bone_a", "rotation", true);
        empty.keys.clear();
        let clip = Clip {
            length: 1.0,
            additive: true,
            is_override: false,
            ignore_scale: false,
            channels: vec![empty, channel("bone_b", "rotation", true)],
        };
        let made = bevy_clip(&clip, &HashMap::default());
        assert!(made.curves_for_target(target_of("bone_a")).is_none());
        assert!(made.curves_for_target(target_of("bone_b")).is_some());
    }

    /// A clip of rotation tracks holding `turns` (by bone) the whole of a second.
    fn held_clip(turns: &[(&str, Quat)]) -> AnimationClip {
        let channels = turns
            .iter()
            .map(|(node, q)| ClipChannel {
                node: (*node).into(),
                what: "rotation".into(),
                is_rotation: true,
                keys: vec![(0.0, q.to_array()), (1.0, q.to_array())],
            })
            .collect();
        let clip = Clip {
            length: 1.0,
            additive: false,
            is_override: false,
            ignore_scale: false,
            channels,
        };
        bevy_clip(&clip, &HashMap::default())
    }

    /// A creature's graph played through Bevy's player: a normal clip poses two bones, and two additive clips that key
    /// only the first go on its pose in their order, each at its weight on the left (0x00544620 called by 0x00545020 on
    /// the normal layer's result); the bone they do not key keeps the normal pose.
    #[test]
    fn the_additive_layer_puts_its_clips_on_the_pose_in_order() {
        use bevy::animation::{AnimatedBy, AnimationPlugin};
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), AnimationPlugin));
        let pose = Quat::from_rotation_y(0.6);
        let first = Quat::from_rotation_x(0.8);
        let second = Quat::from_rotation_z(0.5);
        let mut clips = app.world_mut().resource_mut::<Assets<AnimationClip>>();
        let base = clips.add(held_clip(&[("bone", pose), ("other", pose)]));
        let a = clips.add(held_clip(&[("bone", first)]));
        let b = clips.add(held_clip(&[("bone", second)]));
        let made = creature_graph(
            Some((base, Sampling::Normal)),
            [(a, Sampling::Additive), (b, Sampling::Additive)],
        );
        let graph = app.world_mut().resource_mut::<Assets<AnimationGraph>>().add(made.graph);
        let mut player = AnimationPlayer::default();
        player.play(made.pause).repeat();
        player.play(made.nodes[0]).repeat().set_weight(1.0);
        player.play(made.nodes[1]).repeat().set_weight(0.5);
        let creature = app.world_mut().spawn((player, AnimationGraphHandle(graph))).id();
        let mut bone = |name: &str| {
            app.world_mut()
                .spawn((target_of(name), AnimatedBy(creature), Transform::default()))
                .id()
        };
        let (keyed, other) = (bone("bone"), bone("other"));
        for _ in 0..3 {
            app.update();
        }
        let rotation = |e: Entity| app.world().get::<Transform>(e).unwrap().rotation;
        let expected = Quat::from_rotation_z(0.25) * first * pose;
        assert!(near(rotation(keyed), expected), "{:?} {expected:?}", rotation(keyed));
        assert!(near(rotation(other), pose), "{:?}", rotation(other));
    }

    /// A track holding `value` (a rotation, or a translation's delta) the whole of a second.
    fn held(node: &str, rotation: bool, value: [f32; 4]) -> ClipChannel {
        ClipChannel {
            node: node.into(),
            what: if rotation { "rotation" } else { "translation" }.into(),
            is_rotation: rotation,
            keys: vec![(0.0, value), (1.0, value)],
        }
    }

    /// The model's nodes `bones` (name and transform) after the clip of `channels`, made for the rest `rest`, plays on
    /// them through Bevy's player, as level.rs binds a model's nodes (by [`target_of`] their name).
    fn bind_and_play(
        channels: Vec<ClipChannel>,
        rest: &HashMap<String, Vec3>,
        bones: &[(&str, Transform)],
    ) -> Vec<Transform> {
        play_on_figure(channels, rest, bones, Vec3::ONE, false)
    }

    /// [`bind_and_play`] on a figure whose animation scale is `scale`, the clip's file saying to ignore the scale or
    /// not.
    fn play_on_figure(
        channels: Vec<ClipChannel>,
        rest: &HashMap<String, Vec3>,
        bones: &[(&str, Transform)],
        scale: Vec3,
        ignore_scale: bool,
    ) -> Vec<Transform> {
        use bevy::animation::{AnimatedBy, AnimationPlugin};
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), AnimationPlugin));
        let clip = Clip {
            length: 1.0,
            additive: false,
            is_override: false,
            ignore_scale,
            channels,
        };
        let handle = app
            .world_mut()
            .resource_mut::<Assets<AnimationClip>>()
            .add(bevy_clip_scaled(&clip, rest, scale));
        let made = creature_graph(Some((handle, Sampling::Normal)), []);
        let graph = app.world_mut().resource_mut::<Assets<AnimationGraph>>().add(made.graph);
        let mut player = AnimationPlayer::default();
        player.play(made.pause).repeat();
        let creature = app.world_mut().spawn((player, AnimationGraphHandle(graph))).id();
        let entities: Vec<Entity> = bones
            .iter()
            .map(|(name, transform)| {
                app.world_mut()
                    .spawn((target_of(name), AnimatedBy(creature), *transform))
                    .id()
            })
            .collect();
        for _ in 0..3 {
            app.update();
        }
        entities
            .iter()
            .map(|e| *app.world().get::<Transform>(*e).unwrap())
            .collect()
    }

    /// Each bone plays the track of its name (0x008165D2: an equal compare binds the track to the bone's slot),
    /// whatever the order of the clip's tracks.
    #[test]
    fn a_bone_plays_the_track_of_its_name() {
        let a = Quat::from_rotation_x(0.7);
        let b = Quat::from_rotation_y(0.4);
        let out = bind_and_play(
            vec![held("bone_b", true, b.to_array()), held("bone_a", true, a.to_array())],
            &HashMap::default(),
            &[("bone_a", Transform::default()), ("bone_b", Transform::default())],
        );
        assert!(near(out[0].rotation, a), "{:?}", out[0].rotation);
        assert!(near(out[1].rotation, b), "{:?}", out[1].rotation);
    }

    /// A bone no track names gets no track (0x00816605, and 0x00816630 past the clip's last track) and keeps its pose.
    #[test]
    fn a_bone_no_track_names_keeps_its_pose() {
        let own = Transform::from_translation(Vec3::new(1.0, 2.0, 3.0)).with_rotation(Quat::from_rotation_z(0.3));
        let out = bind_and_play(
            vec![held("bone_a", true, Quat::from_rotation_x(0.7).to_array())],
            &HashMap::default(),
            &[("bone_a", Transform::default()), ("bone_z", own), ("aaa", own)],
        );
        assert_eq!(out[1], own);
        assert_eq!(out[2], own);
    }

    /// A track that names no bone is passed over (0x008165F7) and drives no bone, while the tracks around it still
    /// bind.
    #[test]
    fn a_track_naming_no_bone_drives_nothing() {
        let a = Quat::from_rotation_x(0.7);
        let c = Quat::from_rotation_y(0.2);
        let out = bind_and_play(
            vec![
                held("bone_a", true, a.to_array()),
                held("bone_b", true, Quat::from_rotation_z(1.1).to_array()),
                held("bone_c", true, c.to_array()),
            ],
            &HashMap::default(),
            &[
                ("bone_a", Transform::default()),
                ("bone_c", Transform::default()),
                ("other", Transform::default()),
            ],
        );
        assert!(near(out[0].rotation, a), "{:?}", out[0].rotation);
        assert!(near(out[1].rotation, c), "{:?}", out[1].rotation);
        assert_eq!(out[2], Transform::default());
    }

    /// While a figure has an animation scale, a bone a clip translates shall go to its rest plus the clip's key
    /// multiplied by the scale axis by axis, its rest and its rotation unscaled; where the clip's file says to ignore
    /// the scale, to its rest plus the key as it is. [ApplyModelScale 0x006A13C0; CollectActiveClips 0x008149D0:
    /// 0x00814AC6; SampleVector3Track 0x00811A60: 0x00811AFE-0x00811B10]
    #[test]
    fn a_figures_scale_is_on_its_clips_translation_keys_alone() {
        let at = Vec3::new(0.0, 1.0, 0.0);
        let rest = HashMap::from_iter([("pelvis".to_owned(), at)]);
        let turn = Quat::from_rotation_y(0.9);
        let scale = Vec3::new(0.5, 2.0, 0.25);
        let play = |ignore: bool| {
            play_on_figure(
                vec![
                    held("pelvis", false, [2.0, 3.0, 4.0, 0.0]),
                    held("pelvis", true, turn.to_array()),
                ],
                &rest,
                &[("pelvis", Transform::from_translation(at))],
                scale,
                ignore,
            )[0]
        };
        let scaled = play(false);
        // The rest (0, 1, 0) is kept whole; the key (2, 3, 4) is taken at (0.5, 2, 0.25): (1, 6, 1).
        assert!(
            scaled.translation.abs_diff_eq(Vec3::new(1.0, 7.0, 1.0), 1e-4),
            "{:?}",
            scaled.translation
        );
        assert!(near(scaled.rotation, turn), "{:?}", scaled.rotation);
        assert_eq!(scaled.scale, Vec3::ONE);
        let ignored = play(true);
        assert!(
            ignored.translation.abs_diff_eq(Vec3::new(2.0, 4.0, 4.0), 1e-4),
            "{:?}",
            ignored.translation
        );
    }

    /// The root's track is bound as it is (0x008165D8-0x008165E5 store the track and nothing else): the root goes to
    /// its rest plus the track's key and turns to its rotation, none of its travel taken out.
    #[test]
    fn the_root_plays_its_track_with_its_travel() {
        let rest = HashMap::from_iter([("root".to_owned(), Vec3::new(0.0, 1.0, 0.0))]);
        let turn = Quat::from_rotation_y(0.9);
        let out = bind_and_play(
            vec![
                held("root", false, [2.0, 0.0, 3.0, 0.0]),
                held("root", true, turn.to_array()),
            ],
            &rest,
            &[("root", Transform::from_translation(Vec3::new(0.0, 1.0, 0.0)))],
        );
        assert!(
            out[0].translation.abs_diff_eq(Vec3::new(2.0, 1.0, 3.0), 1e-4),
            "{:?}",
            out[0].translation
        );
        assert!(near(out[0].rotation, turn), "{:?}", out[0].rotation);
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
            ignore_scale: false,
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

    /// While two figures rest alike where a clip translates them, they shall share the clip made for one exactly when
    /// their animation scales are equal, or when the clip's file says to ignore the scale. [CollectActiveClips
    /// 0x008149D0: 0x00814AC6; SampleVector3Track 0x00811A60: 0x00811AFE-0x00811B10]
    #[test]
    fn figures_share_a_clip_only_where_its_keys_are_scaled_alike() {
        let clip = |ignore_scale: bool| Clip {
            length: 1.0,
            additive: false,
            is_override: false,
            ignore_scale,
            channels: vec![channel("pelvis", "translation", false)],
        };
        let rest = HashMap::from_iter([("pelvis".to_owned(), Vec3::Y)]);
        let (small, large) = (Vec3::splat(0.9), Vec3::new(1.1, 1.1, 1.0));
        let scaled = clip(false);
        assert_eq!(fit_key(&scaled, &rest, small), fit_key(&scaled, &rest, small));
        assert_ne!(fit_key(&scaled, &rest, small), fit_key(&scaled, &rest, large));
        let ignoring = clip(true);
        assert_eq!(fit_key(&ignoring, &rest, small), fit_key(&ignoring, &rest, large));
    }

    /// A clip a figure asks for after another of the same rest and animation scale made it, whenever it asks, shall be
    /// the clip made then; a figure of another scale, or a player that takes no marks from it, shall have its own.
    #[test]
    fn the_areas_cache_gives_a_figure_the_clip_made_for_one_like_it() {
        let clip = Clip {
            length: 1.0,
            additive: false,
            is_override: false,
            ignore_scale: false,
            channels: vec![channel("pelvis", "translation", false)],
        };
        let rest = HashMap::from_iter([("pelvis".to_owned(), Vec3::Y)]);
        let assets = Assets::<AnimationClip>::default();
        let mut cache = ClipCache::default();
        let made = std::cell::Cell::new(0);
        let ask = |cache: &mut ClipCache, file: &str, scale: Vec3, marks: Marks| {
            let key = ClipKey::new(file, &clip, &rest, scale, marks);
            cache
                .get_or_make(key, clip.length, || {
                    made.set(made.get() + 1);
                    assets.reserve_handle()
                })
                .0
        };
        let first = ask(&mut cache, "mh_m.walk.ani", Vec3::ONE, Marks::Raised);
        assert_eq!(ask(&mut cache, "MH_M.WALK.ANI", Vec3::ONE, Marks::Raised), first);
        assert_ne!(ask(&mut cache, "mh_m.walk.ani", Vec3::splat(1.1), Marks::Raised), first);
        assert_ne!(ask(&mut cache, "mh_m.walk.ani", Vec3::ONE, Marks::Left), first);
        assert_eq!(made.get(), 3, "one clip made for each figure unlike the others");
        cache.clear();
        assert_ne!(ask(&mut cache, "mh_m.walk.ani", Vec3::ONE, Marks::Raised), first);
    }
}
