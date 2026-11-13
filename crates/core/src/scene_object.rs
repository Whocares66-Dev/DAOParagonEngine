//! The rules of the renderer's scene object (`GraphicsStructures::Object`, 0x310 bytes) and its nodes that need no engine,
//! read in the GOG exe (DAOLib dev/SCENE.md for the layout): what a change of the object's flag bits does to its nodes,
//! how its tint is made of a colour and an alpha, and its bounds from its mesh nodes. Paragon's Bevy side draws; these are
//! the rules it follows.
//!
//! - `Object::SetFlagBits` (0x00549640) and `ClearFlagBits` (0x00549660) change the flag word (+0x3C; SCENE.md's +0x260 of the
//!   interface) and call `OnFlagsChanged` (0x005489A0) with the old word. Setting calls it always; clearing only when the
//!   word changed.
//! - `OnFlagsChanged`: when flag 1 or flag 2 differs from before, every renderable node (the vector at +0x64) has its flag
//!   0x200 cleared when the object has 1 and not 2, set otherwise, and a node whose word changed has Umbra's properties
//!   synced (`IRenderableNode::SyncUmbraProperties` 0x0053AD40); then the object's Umbra proxy visibility is synced
//!   (`SyncUmbraProxyVisibility` 0x00543B40). Else when flag 0x4000 differs, only the proxy is synced.
//! - `Object::SetTintColor` (0x00546920) and `SetTintAlpha` (0x00546970) each build a four-float tint from the one given and
//!   the other half of the object's own, and hand it to `ApplyTintColor` (0x005452C0) for every mesh node.
//! - `Object::ComputeBoundsFromMeshNodes` (0x00549140): the box of the mesh nodes that have bounds, each box moved by its
//!   node's world translation and by minus the object's place; none gives zeros.

/// The object's flag 1: shown (SCENE.md; 0x00543B40's proxy and the node flag read it).
pub const SHOWN: u32 = 0x1;
/// The object's flag 2: the second half of the node-visible test of `OnFlagsChanged` (set, the nodes are hidden).
pub const SUPPRESSED: u32 = 0x2;
/// The object's flag 0x4000: only its Umbra proxy follows it.
pub const PROXY_ONLY: u32 = 0x4000;
/// A renderable node's own flag word's bit 0x200: hidden (the object's flags 1 and 2 decide it).
pub const NODE_HIDDEN: u32 = 0x200;

/// What `OnFlagsChanged` (0x005489A0) asks of the nodes and the proxy after a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlagsChanged {
    /// Set when flag 1 or 2 changed: the nodes are to be hidden (true) or shown (false).
    pub nodes_hidden: Option<bool>,
    /// The Umbra proxy's visibility is to be synced (`SyncUmbraProxyVisibility`).
    pub sync_proxy: bool,
}

/// What a change of the object's flags from `old` to `new` does (`OnFlagsChanged`).
pub fn on_flags_changed(old: u32, new: u32) -> FlagsChanged {
    if (old ^ new) & (SHOWN | SUPPRESSED) != 0 {
        FlagsChanged {
            nodes_hidden: Some(!(new & SHOWN != 0 && new & SUPPRESSED == 0)),
            sync_proxy: true,
        }
    } else {
        FlagsChanged {
            nodes_hidden: None,
            sync_proxy: (old ^ new) & PROXY_ONLY != 0,
        }
    }
}

/// A node's flag word with the object's verdict on it: the new word, and whether it changed (a change syncs the node's
/// Umbra properties, 0x0053AD40).
pub fn node_flags_after(node: u32, hidden: bool) -> (u32, bool) {
    let new = if hidden {
        node | NODE_HIDDEN
    } else {
        node & !NODE_HIDDEN
    };
    (new, new != node)
}

/// An object's flag word.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ObjectFlags(pub u32);

impl ObjectFlags {
    /// `GraphicsStructures::Object::GetFlags` (0x0054F850): the whole flag word, as it stands (the same word `SetFlagBits`
    /// and `ClearFlagBits` change).
    pub const fn get_flags(&self) -> u32 {
        self.0
    }

    /// `SetFlagBits` (0x00549640): the bits on, and what to do (always asked, as the exe calls it whether or not the word
    /// changed; the answer is then empty).
    pub fn set_flag_bits(&mut self, mask: u32) -> FlagsChanged {
        let old = self.0;
        self.0 |= mask;
        on_flags_changed(old, self.0)
    }

    /// `ClearFlagBits` (0x00549660): the bits off; nothing is asked when the word did not change.
    pub fn clear_flag_bits(&mut self, mask: u32) -> Option<FlagsChanged> {
        let old = self.0;
        self.0 &= !mask;
        (self.0 != old).then(|| on_flags_changed(old, self.0))
    }
}

/// An object's tint, as the colour and alpha `ApplyTintColor` (0x005452C0) is given: each setter keeps the other half.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ObjectTint {
    pub rgb: [f32; 3],
    pub alpha: f32,
}

impl ObjectTint {
    /// `SetTintColor` (0x00546920): the colour from the caller, the alpha the object's. Returns the four floats applied.
    pub fn set_tint_color(&mut self, rgb: [f32; 3]) -> [f32; 4] {
        self.rgb = rgb;
        self.applied()
    }

    /// `SetTintAlpha` (0x00546970): the alpha from the caller, the colour the object's. Returns the four floats applied.
    pub fn set_tint_alpha(&mut self, alpha: f32) -> [f32; 4] {
        self.alpha = alpha;
        self.applied()
    }

    fn applied(&self) -> [f32; 4] {
        [self.rgb[0], self.rgb[1], self.rgb[2], self.alpha]
    }
}

/// A mesh node's contribution to the object's bounds: its own box (None: the node has none, as its slot 0x84 answers) and its
/// world translation.
#[derive(Debug, Clone, Copy)]
pub struct NodeBox {
    pub bounds: Option<([f32; 3], [f32; 3])>,
    pub world_translation: [f32; 3],
}

/// `ComputeBoundsFromMeshNodes` (0x00549140): the least box holding every node's box moved to the node's place, relative to
/// the object's `place`. No node with a box gives (0, 0, 0) both. Only the place's position is taken off (no rotation).
pub fn bounds_from_mesh_nodes(place: [f32; 3], nodes: &[NodeBox]) -> ([f32; 3], [f32; 3]) {
    let mut out: Option<([f32; 3], [f32; 3])> = None;
    for node in nodes {
        let Some((lo, hi)) = node.bounds else { continue };
        let mut nlo = [0.0; 3];
        let mut nhi = [0.0; 3];
        for i in 0..3 {
            nlo[i] = lo[i] + node.world_translation[i] - place[i];
            nhi[i] = hi[i] + node.world_translation[i] - place[i];
        }
        out = Some(match out {
            None => (nlo, nhi),
            Some((mut min, mut max)) => {
                for i in 0..3 {
                    min[i] = min[i].min(nlo[i]);
                    max[i] = max[i].max(nhi[i]);
                }
                (min, max)
            }
        });
    }
    out.unwrap_or(([0.0; 3], [0.0; 3]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A shown object's nodes are drawn; either hiding it or flagging it suppressed takes them off, and a change that
    /// touches neither flag leaves the nodes alone (`OnFlagsChanged` 0x005489A0).
    #[test]
    fn nodes_follow_the_shown_and_suppressed_flags_only() {
        let mut f = ObjectFlags(0);
        assert_eq!(f.set_flag_bits(SHOWN).nodes_hidden, Some(false));
        assert_eq!(f.set_flag_bits(SUPPRESSED).nodes_hidden, Some(true));
        assert_eq!(f.clear_flag_bits(SUPPRESSED).unwrap().nodes_hidden, Some(false));
        let other = f.set_flag_bits(0x20);
        assert_eq!(other.nodes_hidden, None);
        assert!(!other.sync_proxy);
        assert!(f.set_flag_bits(PROXY_ONLY).sync_proxy);
    }

    /// Clearing a bit that is not set asks for nothing; setting one that is set asks, and gets an empty answer
    /// (0x00549660 tests the change, 0x00549640 does not).
    #[test]
    fn clearing_an_unset_bit_is_silent() {
        let mut f = ObjectFlags(SHOWN);
        assert_eq!(f.clear_flag_bits(SUPPRESSED), None);
        let again = f.set_flag_bits(SHOWN);
        assert_eq!(
            again,
            FlagsChanged {
                nodes_hidden: None,
                sync_proxy: false
            }
        );
    }

    /// `GetFlags` (0x0054F850) gives the whole word, unmasked, bits Paragon does not name included, and reading it
    /// changes nothing.
    #[test]
    fn get_flags_returns_the_whole_word() {
        let f = ObjectFlags(0x8000_4023);
        assert_eq!(f.get_flags(), 0x8000_4023);
        assert_eq!(f.get_flags(), 0x8000_4023);
        assert_eq!(f, ObjectFlags(0x8000_4023));
    }

    /// The word `GetFlags` (0x0054F850) reads is the one `SetFlagBits` (0x00549640) ORs into and `ClearFlagBits`
    /// (0x00549660) takes bits from (all at +0x258).
    #[test]
    fn get_flags_reads_the_word_set_and_clear_change() {
        let mut f = ObjectFlags(0x100);
        f.set_flag_bits(SHOWN | PROXY_ONLY);
        assert_eq!(f.get_flags(), 0x100 | SHOWN | PROXY_ONLY);
        f.clear_flag_bits(SHOWN);
        assert_eq!(f.get_flags(), 0x100 | PROXY_ONLY);
        f.clear_flag_bits(SUPPRESSED);
        assert_eq!(f.get_flags(), 0x100 | PROXY_ONLY);
    }

    /// A node is synced with Umbra only when the verdict changes its flag word (0x005489A0).
    #[test]
    fn a_node_changes_only_by_the_hidden_bit() {
        assert_eq!(node_flags_after(0x5, true), (0x205, true));
        assert_eq!(node_flags_after(0x205, true), (0x205, false));
        assert_eq!(node_flags_after(0x205, false), (0x5, true));
    }

    /// The two tint setters each keep the object's other half (0x00546920, 0x00546970).
    #[test]
    fn tint_color_and_alpha_are_set_apart() {
        let mut t = ObjectTint {
            rgb: [0.1, 0.2, 0.3],
            alpha: 0.5,
        };
        assert_eq!(t.set_tint_color([1.0, 0.0, 0.0]), [1.0, 0.0, 0.0, 0.5]);
        assert_eq!(t.set_tint_alpha(0.25), [1.0, 0.0, 0.0, 0.25]);
    }

    /// The object's bounds hold every mesh node's box, measured from the object's place; nodes with no box are passed over
    /// (0x00549140).
    #[test]
    fn bounds_hold_every_box_from_the_place() {
        let nodes = [
            NodeBox {
                bounds: Some(([-1.0, -1.0, 0.0], [1.0, 1.0, 2.0])),
                world_translation: [10.0, 0.0, 0.0],
            },
            NodeBox {
                bounds: None,
                world_translation: [99.0, 99.0, 99.0],
            },
            NodeBox {
                bounds: Some(([0.0, 0.0, 0.0], [1.0, 3.0, 1.0])),
                world_translation: [10.0, 0.0, 1.0],
            },
        ];
        let (min, max) = bounds_from_mesh_nodes([10.0, 0.0, 0.0], &nodes);
        assert_eq!(min, [-1.0, -1.0, 0.0]);
        assert_eq!(max, [1.0, 3.0, 2.0]);
        assert_eq!(bounds_from_mesh_nodes([0.0; 3], &[]), ([0.0; 3], [0.0; 3]));
    }
}
