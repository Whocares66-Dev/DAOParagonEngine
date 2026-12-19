use super::sampling::{NORMAL_LAYER_WEIGHT, SILENT_WEIGHT, layer_weight};
use bevy::platform::collections::HashMap;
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
///   made before any clip, so it comes first.
///   An override clip replaces only the bones it keys (the equip overlays the arm chain, `mh_o.arms` the shoulders): a
///   bone it does not key is the normal blend's.
/// - `add`, an additive blend of `over` and then the additive clips: the sampler puts each key on as slerp(identity,
///   key, weight) x pose (0x00544620). A clip with the flag holds deltas near the identity, not a pose: played as a
///   base clip its few keys would replace the bones they name with the identity and turn the body over (the mabari's
///   hit, `c_dog.dmg_v1`; #414).
///
/// `Wo` is per bone in the exe: the sum of the weights of the override entries that key it (the track test in
/// 0x00544510). Bevy's blend counts for a bone only the children of `over` that key it, so the override clips hang
/// under `over` itself, beside `base`, and what each is weighed at decides the bone's share:
/// - on a creature's own graph ([`Layers::new_for_creature`]) a clip is played at its entry's own weight and its graph
///   node weighs it, by the total of the override clips playing on its bones (the clip set's `sync_overrides_mix`);
/// - on a cut's layers ([`Layers::new`]) each clip is played at `layer_weight` of its weight, reckoned against the
///   normal layer as if it alone keyed the bone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layers {
    pub add: AnimationNodeIndex,
    pub over: AnimationNodeIndex,
    pub base: AnimationNodeIndex,
    /// The blend a creature's own override clips are mixed in, weighed by their graph nodes: `over`, where they hang
    /// beside `base` and Bevy totals a bone at a time (`ExportValue::BlendRotations` 0x00544510). `None` for a cut's
    /// layers, whose override clips are played at `layer_weight` and have no weight of their nodes' set.
    pub overrides_mix: Option<AnimationNodeIndex>,
}

impl Layers {
    /// The layers of a new graph, under its root: a cut's, whose override clips are each weighed alone.
    pub fn new(graph: &mut AnimationGraph) -> Self {
        let add = graph.add_additive_blend(1.0, graph.root);
        let over = graph.add_blend(1.0, add);
        let base = graph.add_blend(NORMAL_LAYER_WEIGHT, over);
        Self {
            add,
            over,
            base,
            overrides_mix: None,
        }
    }

    /// The layers of a creature's own graph: the same three blends, the override clips under `over` weighed together
    /// by their graph nodes so those that key the same bones total there and those that key others do not.
    pub fn new_for_creature(graph: &mut AnimationGraph) -> Self {
        let layers = Self::new(graph);
        Self {
            overrides_mix: Some(layers.over),
            ..layers
        }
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

/// Real Bevy `AnimationNodeType::Blend` groups mirroring a `.anb` movement tree (`MovementTree` or `CombatMoveTree`):
/// `root -> { motion -> { walk -> { walk_forward, walk_backward }, run }, transition }`.
///
/// Group weights are written to the graph asset in place (`Assets::get_mut_untracked`, which raises no
/// `AssetEvent::Modified`), so Bevy blends the hierarchy natively without re-threading the graph: the blend reads a
/// node's weight from the asset as it evaluates, and only the graph's shape is threaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MovementTreeGroups {
    pub root: AnimationNodeIndex,
    pub motion: AnimationNodeIndex,
    pub walk: AnimationNodeIndex,
    pub walk_forward: AnimationNodeIndex,
    pub walk_backward: AnimationNodeIndex,
    pub run: AnimationNodeIndex,
    pub transition: AnimationNodeIndex,
}

impl MovementTreeGroups {
    /// Creates a movement tree's hierarchical `AnimationNodeType::Blend` nodes under `base`.
    pub fn new(graph: &mut AnimationGraph, base: AnimationNodeIndex) -> Self {
        let root = graph.add_blend(SILENT_WEIGHT, base);
        let motion = graph.add_blend(1.0, root);
        let walk = graph.add_blend(1.0, motion);
        let walk_forward = graph.add_blend(1.0, walk);
        let walk_backward = graph.add_blend(SILENT_WEIGHT, walk);
        let run = graph.add_blend(SILENT_WEIGHT, motion);
        let transition = graph.add_blend(SILENT_WEIGHT, root);
        Self {
            root,
            motion,
            walk,
            walk_forward,
            walk_backward,
            run,
            transition,
        }
    }
}

/// One movement tree's Bevy blend groups and leaf clip nodes (exploring or combat).
#[derive(Clone, Debug)]
pub struct MovementTreeNodes {
    pub groups: MovementTreeGroups,
    pub walk_forward: Option<AnimationNodeIndex>,
    pub walk_backward: Option<AnimationNodeIndex>,
    /// Combat/exploring strafe leaves `[walkf, walkfl, walkfr, walkb, walkbl, walkbr]`, supporting partial trees.
    pub strafe: [Option<AnimationNodeIndex>; 6],
    pub run: Option<AnimationNodeIndex>,
    pub run_lean: Option<(AnimationNodeIndex, AnimationNodeIndex)>,
    /// Transition clips in this tree's `Transition` group (`row -> (node, clip_file)`).
    pub transitions: HashMap<i32, (AnimationNodeIndex, String)>,
}

impl MovementTreeNodes {
    /// Creates an empty tree node map for `groups`.
    pub fn new(groups: MovementTreeGroups) -> Self {
        Self {
            groups,
            walk_forward: None,
            walk_backward: None,
            strafe: [None; 6],
            run: None,
            run_lean: None,
            transitions: HashMap::default(),
        }
    }

    /// Whether any strafe/walk leaf is present in this movement tree.
    pub fn has_strafe(&self) -> bool {
        self.strafe.iter().any(Option::is_some)
    }

    /// Whether `node` is a motion leaf of this tree (walk, backpedal, strafe, run, or lean).
    pub fn contains_motion_leaf(&self, node: AnimationNodeIndex) -> bool {
        self.walk_forward == Some(node)
            || self.walk_backward == Some(node)
            || self.run == Some(node)
            || self.run_lean.is_some_and(|(l, r)| l == node || r == node)
            || self.strafe.contains(&Some(node))
    }

    /// Appends every motion leaf node of this tree into `out` without duplicates.
    pub fn push_motion_leaves(&self, out: &mut Vec<AnimationNodeIndex>) {
        let mut push = |node: AnimationNodeIndex| {
            if !out.contains(&node) {
                out.push(node);
            }
        };
        for node in [self.walk_forward, self.walk_backward, self.run]
            .into_iter()
            .flatten()
            .chain(self.run_lean.into_iter().flat_map(|(l, r)| [l, r]))
            .chain(self.strafe.into_iter().flatten())
        {
            push(node);
        }
    }

    /// Appends every transition clip node of this tree into `out` without duplicates.
    pub fn push_transitions(&self, out: &mut Vec<AnimationNodeIndex>) {
        for &(node, _) in self.transitions.values() {
            if !out.contains(&node) {
                out.push(node);
            }
        }
    }
}

/// Both movement trees (`MovementTree` and optional `CombatMoveTree`) built into a creature's Bevy `AnimationGraph`.
#[derive(Clone, Debug)]
pub struct MovementGraph {
    pub exploring: MovementTreeNodes,
    pub combat: Option<MovementTreeNodes>,
    pub strafe_speed: Option<f32>,
    pub strafe_clip_speed: f32,
}

impl MovementGraph {
    /// Active tree nodes for `in_combat`, falling back to exploring when the creature has no combat movement tree.
    pub fn active(&self, in_combat: bool) -> &MovementTreeNodes {
        if in_combat {
            self.combat.as_ref().unwrap_or(&self.exploring)
        } else {
            &self.exploring
        }
    }

    /// Every locomotion leaf and transition node across both exploring and combat trees.
    pub fn all_locomotion_nodes(&self) -> Vec<AnimationNodeIndex> {
        let mut out = Vec::new();
        self.exploring.push_motion_leaves(&mut out);
        self.exploring.push_transitions(&mut out);
        if let Some(combat) = &self.combat {
            combat.push_motion_leaves(&mut out);
            combat.push_transitions(&mut out);
        }
        out
    }

    /// Every motion leaf (excluding transitions) across both trees.
    pub fn all_motion_leaves(&self) -> Vec<AnimationNodeIndex> {
        let mut out = Vec::new();
        self.exploring.push_motion_leaves(&mut out);
        if let Some(combat) = &self.combat {
            combat.push_motion_leaves(&mut out);
        }
        out
    }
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
    let layers = Layers::new_for_creature(&mut graph);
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
