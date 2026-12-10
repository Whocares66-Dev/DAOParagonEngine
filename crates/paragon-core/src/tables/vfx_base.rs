//! vfx_base (m2da_base 8, Visual Effects): one row a visual effect (`CCVisualEffect::GetRowPriority` 0x007E9CA0).

use super::table;

table! { vfx_base = 8 {
    /// The visual effect's selection priority; 0 where absent (`CCVisualEffect::GetRowPriority` 0x007E9CA0).
    priority: Int "Priority" 0x76E5BBCB, absent 0;
} }
