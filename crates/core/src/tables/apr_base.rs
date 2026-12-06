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
    /// The appearance's height for a man. Its exe reader, `CAppearance::SizeFromAprBase` 0x00748A40, keeps the preset
    /// 1.8 where it is absent (0x00748A5D) and takes a found cell whatever it holds, so it answers none and that
    /// reader's port says what it keeps.
    height: Float "Height" 0x0DD1F4C1, absent by reader;
    /// The appearance's height for a woman (the gender byte 2, 0x00748A7C); absent, as `height`.
    height_f: Float "Height_F" 0x1B23D645, absent by reader;
    /// The appearance's movement tree (`MovementAnimController::LoadAppearance` 0x00A6B2B0 into +0x140, `PUSH` at
    /// 0x00A6B394). Its exe readers branch on the answer: `LoadAppearance` reads `CombatMoveTree` only where this was
    /// found (0x00A6B3A3), and `AnimBase::LoadAppearanceTree` 0x006A1470 (from `CCCreature::BuildModel` 0x006BDC70)
    /// asks a female tree only of a cell found, so it answers none and each reader's port says what it does.
    movement_tree: Text "MovementTree" 0xEB48D02A, absent by reader;
    /// The appearance's combat movement tree (+0x15C, `PUSH` at 0x00A6B3B0); absent, as `movement_tree`, its readers
    /// the same two.
    combat_move_tree: Text "CombatMoveTree" 0x75F492EC, absent by reader;
    /// The speed the walk cycle covers at its own rate; where absent, `anim_walk_speed` shall answer 1.0:
    /// `LoadAppearance` 0x00A6B2B0, its one exe reader, stores 1 before its read (`FLD1` at 0x00A6B4C6, `PUSH` at
    /// 0x00A6B533).
    anim_walk_speed: Float "Anim_WalkSpeed" 0xCD9CC343, absent 1.0;
    /// The speed the run cycle covers; absent 1.0, as `anim_walk_speed` (`PUSH` at 0x00A6B554).
    anim_run_speed: Float "Anim_RunSpeed" 0xBD6D4446, absent 1.0;
    /// The speed the strafe leaves cover; absent 1.0, as `anim_walk_speed` (`PUSH` at 0x00A6B4F6).
    anim_cbt_str_f_speed: Float "Anim_CbtStrFSpeed" 0x7FB8C4E9, absent 1.0;
    /// The speed the combat move covers; absent 1.0, as `anim_walk_speed` (`PUSH` at 0x00A6B521).
    anim_cbt_speed: Float "Anim_CbtSpeed" 0x10727878, absent 1.0;
    /// The walk speed. Its exe readers hold different values where it is absent: `LoadAppearance` 0x00A6B2B0 1
    /// (0x00A6B4C6, `PUSH` at 0x00A6B56F), `MovementController::GetSpeed` 0x00A63120 5 (its local stored at its head,
    /// the hash at 0x00A63158), so it answers none and each reader's port says what it keeps.
    game_walk_speed: Float "Game_WalkSpeed" 0x958F23C8, absent by reader;
    /// The run speed; absent, as `game_walk_speed` (`PUSH` at 0x00A6B584; `GetSpeed`'s at 0x00A6315F).
    game_run_speed: Float "Game_RunSpeed" 0xA0DCD78C, absent by reader;
    /// The combat speed; absent, as `game_walk_speed` (`PUSH` at 0x00A6B5A5; `GetSpeed`'s in combat with no move
    /// target, 0x00A6314C).
    game_cbt_speed: Float "Game_CbtSpeed" 0x0DC3EBB2, absent by reader;
    /// The combat speed with a move target. Where absent, `game_cbt_str_f_speed` shall answer 5.0: its one exe reader,
    /// `GetSpeed` 0x00A63120 (the hash made at 0x00A63147 and 0x00A6314C), keeps the 5 it stored at its head.
    game_cbt_str_f_speed: Float "Game_CbtStrFSpeed" 0x03186054, absent crate::ai::movement::GET_SPEED_PRESET;
    /// The appearance's bump level, which decides whether a walker of no party pushes a party member aside
    /// (`HandleCreaturesInTheWay` 0x007A3810 reads the appearance entry's +0xA4). Where absent, `bump_level` shall
    /// answer 100: the entry's constructor `AppearanceCache::AppearanceEntry::AppearanceEntry` 0x0074A260 stores 100 at
    /// +0xA4 (0x0074A2F0), which `AppearanceEntry::Load` 0x00748370, the column's one exe reader, leaves where the cell
    /// is absent.
    bump_level: Int "BumpLevel" 0x744DFB70, absent 100;
} }
