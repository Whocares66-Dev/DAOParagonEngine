//! A creature's animation trees, in the order the animation set searches them, and the tree-name facade over them
//! (#368, from the readings of `AnimBase` and `GraphicsStructures::Object`; DAOLib dev/ANIMATION.md).
//!
//! - **The order is the priority.** `AnimBase` keeps its trees' names in a list (+0x64) and finds a node
//!   (`GetNodeById`, 0x00A5E3F0, and `HasAnimation`'s test, 0x00A5E390) in the first tree, from index 0, that has it.
//!   `MoveTree` (0x00A60810) takes a name (its `.anb` cut off, then found with case) and a position: 0 puts it first,
//!   `0x7FFFFFFF` last (the combat set's mark: lowest, not highest), any other the index; a name the list lacks, or one
//!   already where it is asked to be, does nothing (0x00A608D4, 0x00A608E9, 0x00A60907, 0x00A60923).
//! - **The facade** (`Object` slots 9 to 32, 0x00546EB0 to 0x00547FC0) takes a tree name and a node name. A tree name
//!   is found without case. An empty one asks each tree in order and takes the first that says yes, for `HasNode`, the
//!   `Is*` queries and `GetClipLength` ([`TreeSet::ask`]); the setters and the getters need a named tree, and answer
//!   false, time 0.0, weight 0.0, flags 0 or length -1.0 without one (0x00546F93, 0x005471FE, 0x00547210): no setter or
//!   getter is ported, for none of the per-node weights, speeds and seeks is Paragon's (Bevy's graph holds them; #385).

mod appearance;
mod orders;
mod set;
mod weapons;

pub use appearance::{AppearanceTrees, built_trees, mode_trees};
pub use orders::{APPLY, APPLY_FIRST, REMOVE, apply_animation_tree_restarts_look_at};
pub use set::{
    LAST, NO_CLIP_LENGTH, NO_TREES, NODE_PLAYS_ONCE, Playing, Replay, TreeSet, is_looping,
    model_animation_tree_get_clip_length,
};
pub use weapons::{
    WieldApplied, WieldModel, WieldTrees, add_weapon_animation_trees, apply_wield_model_trees,
    refresh_weapon_style_trees, wield_trees_of,
};

#[cfg(test)]
mod ability_animation_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod weapon_tree_tests;
