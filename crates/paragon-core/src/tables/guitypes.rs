//! guitypes (m2da_base 111, GUI Types): one row a kind of ability as the interface groups them, an ability's abi_base
//! `GUIType` its row.

use super::table;

table! { guitypes = 111 {
    /// The animation tree an ability of the kind asks for; empty where absent (`CCCreatureStats::AddAbility` 0x0071EAC0
    /// reads it into an empty string, 0x0071EBB0..0x0071EBC8).
    blend_tree: Text "BlendTree" 0x70F463FA, absent "";
    /// GuiAbilityRecords::Find (0x0062C730) requires the cell. The availability check treats absence as false.
    combat_training: Bool "CombatTraining" 0x9C01305E, absent by reader;
    /// The chain builder checks bit 0 for combat humanoids. No flags are set where absent.
    flags: Int "Flags", absent 0;
    /// The ability required by the chain node. A missing cell imposes no requirement.
    ability: Int "Ability", absent 0;
    /// Whether the chain node requires the ability itself to be held. A missing cell imposes no requirement.
    orphanage: Bool "Orphanage", absent false;
} }
