//! guitypes (m2da_base 111, GUI Types): one row a kind of ability as the interface groups them, an ability's abi_base
//! `GUIType` its row.

use super::table;

table! { guitypes = 111 {
    /// The animation tree an ability of the kind asks for; empty where absent (`CCCreatureStats::AddAbility` 0x0071EAC0
    /// reads it into an empty string, 0x0071EBB0..0x0071EBC8).
    blend_tree: Text "BlendTree" 0x70F463FA, absent "";
} }
