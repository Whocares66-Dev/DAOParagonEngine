//! abi_base (m2da_base 1, Abilities): one row an ability (a talent, spell, skill or item ability), read by its id.

use super::table;
use crate::world::game::Data;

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
    /// The ability's guitypes row. `CCCreatureStats::AddAbility` (0x0071EBB0) uses row 0 where absent, while
    /// `GuiAbilityRecords::Find` (0x0062C730) and `AbilityChains::Build` (0x0062E050) require the cell.
    gui_type: Int "GUIType" 0xDE32796D, absent by reader;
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
    /// The area of effect's shape, 1 a circle whose radius is doubled in the cluster's search. Readers differ or branch
    /// on absence: `ScriptCommand::GETCLUSTERCENTER` 0x00671980 stores 0 first (`local_e0`, the `GetInt` at
    /// 0x006719C1), while `PartyTactics::ListAbilities` 0x007AED50 skips rows whose cell does not read; so it answers
    /// none where absent.
    aoe_type: Int "AOE_Type" 0x2EB7565C, absent by reader;
    /// The area of effect's radius where it has no persistent row; 0.0 where absent (0x00671980: `local_120` stored 0
    /// first, the `GetFloat` at 0x006719F9).
    aoe_param1: Float "AOE_Param1" 0x5E269FD0, absent 0.0;
    /// Cone length in meters when `AOE_Type == 2` (`AOE_Param1` holds the cone width/angle in degrees); 0.0 where absent.
    aoe_param2: Float "AOE_Param2", absent 0.0;
    /// UseAbilityStart (0x00743F50) ends the use when the target type cannot be read; explore targeting uses 0;
    /// PartyTactics skips absent cells.
    target_type: Int "TargetType" 0x0F642429, absent by reader;
    /// UseAbilityStart (0x00743F50) ends the use when its range row cannot be read.
    range: Int "Range" 0x81F2A384, absent by reader;
    /// UseAbilityStart (0x00743F50) distinguishes a missing conjure speed from row 0.
    speed: Int "Speed" 0x07F4F006, absent by reader;
    /// UseAbilityStart (0x00743F50) distinguishes a missing conjure animation from row 0.
    conjure_anim: Int "ConjureAnim" 0x9ABEAEF1, absent by reader;
    /// UseAbility (0x007A7440) fails -1 where it cannot be read, before its flags test.
    cast_anim: Int "CastAnim" 0xF95409F5, absent by reader;
    /// UseAbilityStart (0x00743F50) starts with no projectile (0x0074437F).
    projectile: Int "Projectile" 0x015032BB, absent 0;
    /// UseAbilityStart (0x00743F50) distinguishes a missing conjure effect from row 0.
    conjure_vfx: Int "ConjureVFX" 0x2B6BDC9F, absent by reader;
    /// UseAbilityStart (0x00743F50) uses no crust where absent.
    crust_id: Int "Crust_ID" 0xC4D9FED5, absent 0;
    /// UseAbilityStart (0x00743F50) queues no aim-and-fire sequence for absent flags.
    flags: Int "Flags" 0xD97C90C5, absent 0;
    /// The ability stance lookup (0x00742F20) leaves the weapon stance alone where absent.
    auto_draw: Int "AutoDraw" 0xE35112C1, absent 0;
    /// GuiAbilityRecords::Find (0x0062C730) supplies the level requirement, 0 where absent in the port.
    prereq_level: Int "PrereqLevel" 0xE17EF364, absent 0;
    /// The ability tree and availability checks use 0 for no prerequisite (0x0062CD20, 0x0071BEF0).
    prereq_ability: Int "PrereqAbility" 0x04D6C80A, absent 0;
    /// The availability check (0x0071BEF0) has no attribute requirement where absent.
    prereq_attribute: Int "PrereqAttribute" 0xB15C2B51, absent 0;
    /// The availability check (0x0071BEF0) uses 0 for a missing required value.
    prereq_att_value: Int "PrereqAttValue" 0x7CFE85D1, absent 0;
    /// GuiAbilityRecords::Find (0x0062C871), AbilityChains::Build (0x0062E050), and PartyTactics require the cell;
    /// quickbar/explore use 0.
    use_type: Int "UseType" 0xACEFC4C2, absent by reader;
    /// The modes in which the chain node is shown. The chain walker uses mask 7 where absent.
    show_in_char_gen: Int "ShowInCharGen", absent 7;
    /// The ability's icon name; empty where absent (`Notifications::AddUberAbilityAlert` 0x006291C0).
    icon: Text "Icon" 0xBCDDB871, absent "";
    /// Whether explore targeting may choose a target automatically. Defaults to false.
    auto_target: Int "AutoTarget", absent 0;
    /// The use event to dispatch. A missing cell gives 0, so ordinary ability use continues.
    process_with_event: Int "ProcessWithEvent", absent 0;
    /// The talk table's string of the ability's name; 0 where absent (`GuiAbilityRecords::Find` 0x0062C730 at
    /// 0x0062CA5B, `Notifications::AddUberAbilityAlert` 0x006291C0).
    name_str_ref: Int "NameStrRef" 0x3273F70D, absent 0;
    /// The talk table's string of the ability's description; 0 where absent.
    desc_str_ref: Int "DescStrRef" 0x50A903B6, absent 0;
    /// The talk table's string of the ability's short tooltip; 0 where absent.
    tooltip_str_ref: Int "TooltipStrRef" 0xCA603B31, absent 0;
    /// The sustained upkeep cost of a modal ability; 0.0 where absent.
    cost_upkeep: Float "CostUpkeep" 0x277E5E68, absent 0.0;
    /// The cooldown in seconds; 0.0 where absent.
    cooldown: Float "Cooldown" 0x17F393BA, absent 0.0;
    /// The fatigue penalty of a modal ability; 0.0 where absent.
    fatigue: Float "Fatigue" 0x77CFF3E3, absent 0.0;
    /// The compiled script handling this ability; empty where absent.
    spell_script: Text "SpellScript" 0x06296D47, absent "";
    /// Whether the ability is shown on the tactics screen; 0 where absent, hidden (`PartyTactics::ListItems`
    /// 0x007AF6C0, `ListAbilities` 0x007AED50, `ListModalAbilities` 0x007AEF50).
    show_in_tactics: Int "ShowInTactics" 0x50A30845, absent 0;
    /// Base threat multiplier applied on hostile effect impact (`rules_core.ncs` multiplies by `10.0`, or `20.0` for
    /// Walking Bomb on Hard/Nightmare); 0.0 where absent.
    threat_impact: Float "threat_impact", absent 0.0;
} }

/// Row ids in order, stopping if a row has no id, as in `AbilityChains::Build` 0x0062E050.
pub fn ordered_ids(tables: &dyn Data) -> impl Iterator<Item = i32> + '_ {
    (0..tables.m2da_rows(ID, "").unwrap_or(0)).map_while(|index| tables.m2da_row_id(ID, index, ""))
}

/// Whether the table is there (`GdaStore::FindTable(1)`).
pub fn present(tables: &dyn Data) -> bool {
    super::present(tables, ID)
}
