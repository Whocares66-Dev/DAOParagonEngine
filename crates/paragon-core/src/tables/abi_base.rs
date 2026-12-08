//! abi_base (m2da_base 1, Abilities): one row an ability (a talent, spell, skill or item ability), read by its id.

use super::table;

table! { abi_base = 1 {
    /// The ability's type (1 talent, 2 spell, 3 skill, 4 item ability). Its exe readers differ where it is absent:
    /// `ScriptBackend::GetAbilityType` 0x00719990 returns 0, no type, where the row or the cell is missing
    /// (0x007199BC), and `CCCreatureStats::AddAbility` 0x0071EAC0 gives no ability of type 0 (0x0071EB07); the script
    /// commands' `HasAddOrRemoveAbility` 0x00669AB0 does nothing for a row without it, the read's answer tested
    /// (0x00669B57). So it answers none, and each reader's port says what it does then.
    ability_type: Int "AbilityType" 0xE1A8F4EA, absent by reader;
    /// The mana or stamina a use costs before fatigue; 0.0 where absent: `CCCreatureStats::CanUseAbility` 0x0071CE90
    /// stores 0.0 in its out before the read.
    cost: Float "Cost" 0xF03D763E, absent 0.0;
    /// The use conditions, a mask; 0 where absent, none: `ForScript_CanUseConditionedAbility` 0x0071C310 stores 0
    /// before the read.
    conditions: Int "Conditions" 0xB1CAEE1D, absent 0;
    /// The appearance groups the ability may be used in, a mask; 0 where absent, none (0x0071C310, its out set to 0
    /// before the read).
    condition_app_group: Int "Condition_AppGroup" 0xC7E5BB24, absent 0;
    /// The mode the ability needs on; 0 where absent, none (0x0071C310: an unanswered read and a 0 both
    /// pass).
    condition_mode: Int "Condition_Mode" 0x07342EA2, absent 0;
    /// The ability's guitypes row; 0 where absent, the row whose BlendTree it then asks for
    /// (`CCCreatureStats::AddAbility` 0x0071EAC0 stores 0 before the read, 0x0071EBB0..0x0071EBC8).
    gui_type: Int "GUIType" 0xDE32796D, absent 0;
    /// The ability's passive_abilities row; 0 where absent, no passive (`CCCreatureStats::ApplyPassive` 0x0071B600
    /// stores 0 before the read and does nothing for 0).
    passive_id: Int "Passive_ID" 0xC4EE8EE0, absent 0;
    /// The modes of one group switch each other off. Its exe readers differ where it is absent: the asked ability's
    /// read holds 0, no group (`CCCreatureStats::CheckModalAbilities` 0x0071DEE0 stores 0 first), and the walk over the
    /// modes on keeps the value the last mode read gave (the out `local_24` set to 0 once before the walk). So it
    /// answers none, and each reader's port says its own.
    condition_group: Int "Condition_Group" 0xE443ACF6, absent by reader;
    /// Bit 0: a move or an approach switches the mode off. Its one exe reader, the walk over the modes on, keeps the
    /// value the last mode read gave where it is absent (0x0071DEE0: the out is the walk's reused `ability`, set to 0
    /// once before it), so it answers none and that reader's port says what it keeps.
    auto_cancel: Int "AutoCancel" 0x56625C69, absent by reader;
    /// The animation tree a mode plays while on; empty where absent, none (`Engine_SetModalAbilityGUI` 0x0071DA90 and
    /// `CCCreature::SwitchModalAbilityOff` 0x006B9970 read it into an empty string).
    blend_tree: Text "BlendTree" 0x70F463FA, absent "";
    /// The persistent row of the ability's area of effect, 0 for none; 0 where absent:
    /// `ScriptCommand::GETCLUSTERCENTER` 0x00671980 stores 0 in the out before the read (`local_e8`, the `GetInt` at
    /// 0x006719CF).
    aoe_idx: Int "AOE_Idx" 0x5D3E0787, absent 0;
    /// The area of effect's shape, 1 a circle whose radius is doubled in the cluster's search; 0 where absent
    /// (0x00671980: `local_e0` stored 0 first, the `GetInt` at 0x006719C1).
    aoe_type: Int "AOE_Type" 0x2EB7565C, absent 0;
    /// The area of effect's radius where it has no persistent row; 0.0 where absent (0x00671980: `local_120` stored 0
    /// first, the `GetFloat` at 0x006719F9).
    aoe_param1: Float "AOE_Param1" 0x5E269FD0, absent 0.0;
} }
