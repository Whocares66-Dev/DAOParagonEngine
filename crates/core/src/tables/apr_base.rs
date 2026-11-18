//! apr_base (m2da_base 2, Appearances): one row a creature's appearance.

use super::table;

table! { apr_base = 2 {
    /// The appearance's combat animation tree; empty where absent, which names no humanoid's tree
    /// (`CCCreature::HasRangedWeapon` 0x006A2AD0 at 0x006A2ADE, the weapon style's recompute 0x006B8D40).
    combat_model_tree: Text "CombatModelTree" 0xDE80B418, absent "";
    /// The appearance's restriction groups, a mask an ability's `Condition_AppGroup` must share a bit with
    /// (`ForScript_CanUseConditionedAbility` 0x0071C310 through `CCCreatureAppearance::GetRestrictionGroup` 0x0071A210,
    /// the appearance cache's entry at +0x9C); 0 where absent, no group.
    appearance_restriction_group: Int "AppearanceRestrictionGroup" 0x9274062D, absent 0;
} }
