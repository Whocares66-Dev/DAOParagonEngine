use super::sampling::{NORMAL_LAYER_WEIGHT, layer_weight};
use bevy::prelude::*;
use paragon_core::animation::clip_set::Sampling;

/// The three layers of a creature's animation graph, the sampler's three lists (`GraphicsStructures::Object` slot 51
/// 0x00549E30, its rotation 0x00545020, vec3 0x00544E20 and float 0x00544F30; DAOLib dev/ANIMATION.md "Additive and
/// override clips"), each clip on its own flags' layer ([`Sampling`]):
///
/// - `base`, a blend: the normal clips as the exe's normal tree blends them, the ratio of their weights (0x00544700).
/// - `over`, a blend of `base` (at `NORMAL_LAYER_WEIGHT`) and then the override clips: the exe's override pass
///   (0x00544510) is a running weighted mean of its entries, `W' = W + w`, `acc = slerp(acc, q, w / W')` (0x00811130),
///   as Bevy's blend is, and its result `Qo` of total weight `Wo` replaces the normal blend `Qn` by `Wo` (`slerp(Qn,
///   Qo, Wo)`, `Qo` alone at 1 or more). Bevy blends a node's children in the order of their indices, and `base` is
///   made before any clip, so it comes first; each override clip is played at `layer_weight` of its weight.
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
    entries: Vec<(AnimationNodeIndex, Sampling)>,
}

impl ClipKinds {
    /// Records a node's list.
    pub fn insert(&mut self, node: AnimationNodeIndex, sampling: Sampling) {
        if sampling == Sampling::Normal {
            return;
        }
        match self.entries.binary_search_by_key(&node.index(), |&(n, _)| n.index()) {
            Ok(i) => {
                if sampling == Sampling::Additive {
                    self.entries[i].1 = Sampling::Additive;
                }
            }
            Err(i) => self.entries.insert(i, (node, sampling)),
        }
    }

    /// A node's list: normal where it was recorded as neither.
    pub fn of(&self, node: AnimationNodeIndex) -> Sampling {
        if self.entries.is_empty() {
            return Sampling::Normal;
        }
        self.entries
            .binary_search_by_key(&node.index(), |&(n, _)| n.index())
            .map_or(Sampling::Normal, |i| self.entries[i].1)
    }

    /// The weight Bevy plays a node at for the exe's entry weight (its list's `layer_weight`).
    pub fn layer_weight(&self, node: AnimationNodeIndex, weight: f32) -> f32 {
        layer_weight(self.of(node), weight)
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
