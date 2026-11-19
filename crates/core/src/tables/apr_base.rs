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
    /// The appearance's height for a man. Its exe reader, `CAppearance::SizeFromAprBase` 0x00748A40, keeps the preset 1.8
    /// where it is absent (0x00748A5D) and takes a found cell whatever it holds, so it answers none and that reader's port
    /// says what it keeps.
    height: Float "Height" 0x0DD1F4C1, absent by reader;
    /// The appearance's height for a woman (the gender byte 2, 0x00748A7C); absent, as `height`.
    height_f: Float "Height_F" 0x1B23D645, absent by reader;
} }
