//! apr_base (m2da_base 2, Appearances): one row a creature's appearance.

use super::table;

table! { apr_base = 2 {
    /// The appearance's combat animation tree; empty where absent, which names no humanoid's tree
    /// (`CCCreature::HasRangedWeapon` 0x006A2AD0 at 0x006A2ADE, the weapon style's recompute 0x006B8D40).
    combat_model_tree: Text "CombatModelTree" 0xDE80B418, absent "";
} }
