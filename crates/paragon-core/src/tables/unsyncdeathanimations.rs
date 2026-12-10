//! The unsynchronized death animations.

use super::table;

table! { unsyncdeathanimations = 103 {
    /// GetDeathAnimation (0x005CA740) starts with 0 for the killer's animation.
    cast_anim: Int "CastAnim" 0xF95409F5, absent 0, not shipped;
    /// GetDeathAnimation (0x005CA740) starts with 0 for the target's animation.
    react: Int "React" 0x2855ABEC, absent 0;
} }
