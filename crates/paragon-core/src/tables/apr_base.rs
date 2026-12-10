//! apr_base (m2da_base 2, Appearances): one row a creature's appearance.

use super::table;

table! { apr_base = 2 {
    /// The appearance's combat animation tree. DeathblowStart (0x00745E10) checks the name
    /// when present. HasRangedWeapon (0x006A2ADE) reads into an empty string.
    combat_model_tree: Text "CombatModelTree" 0xDE80B418, absent by reader;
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
    /// The creature's own effect flags (0x006A9000), 0 where absent.
    default_effect_flags: Int "DefaultEffectFlags" 0x88D2A3E7, absent 0;
    /// GetSyncTreeName (0x006A51C0) lends no tree when the name is missing or empty; `AppearanceEntry::Load`
    /// (0x00748370) leaves the override tree name empty when absent.
    override_tree: Text "OverrideTree" 0xD56E6E09, absent by reader;
    /// CreateMeleeRings (0x006AC2A0) reads the first ring's offset into a zeroed local.
    melee_ring_offset: Float "MeleeRingOffset" 0xED58B0C9, absent 0.0;
    /// CreateMeleeRings (0x006AC2A0) starts the first ring's disabled arc at 0 where absent.
    melee_ring_disabled_start: Float "MeleeRingDisabledStart" 0x6B668B36, absent 0.0;
    /// CreateMeleeRings (0x006AC2A0) ends the first ring's disabled arc at 0 where absent.
    melee_ring_disabled_end: Float "MeleeRingDisabledEnd" 0x126D9F8A, absent 0.0;
    /// CreateMeleeRings (0x006AC2A0) starts with the first ring's update flag clear.
    melee_ring_update_always: Bool via Float "MeleeRingUpdateAlways" 0x7ACD13EE, absent false;
    /// DeathblowStart (0x00745E10) requires a neck model for the parts-based animation.
    neck_model: Text "Neck_Model" 0xDC9C928D, absent "";
    /// DeathblowStart (0x00745E10) refuses a nonhumanoid target where the cell is missing.
    valid_death_blows: Int "ValidDeathBlows" 0x8A442AFE, absent -1;
    /// SizeFromAprBase (0x00748A40) presets 0.6. GetBodyBagPersonalSpace (0x0074CC30) presets 0.0.
    per_space: Float "PerSpace" 0xB04DB298, absent by reader;
    /// The model kind. The model resolver uses its row-based fallback when the cell is absent.
    model_type: Text "ModelType", absent by reader;
    /// `AppearanceEntry::Load` (0x00748370) leaves the model tree name empty when the cell is absent.
    model_tree: Text "ModelTree" 0x500976EC, absent "";
    /// `AppearanceEntry::Load` (0x00748370) leaves the ambient override name empty when the cell is absent.
    ambient_override: Text "AmbientOverride" 0x367842F0, absent "";
    /// `AppearanceEntry::Load` (0x00748370) leaves the overlay tree name empty when the cell is absent.
    overlay_tree: Text "OverlayTree" 0x4375DAC6, absent "";
    /// `SetSoundMaterials` 0x006A0910 starts with the footstep label Unknown.
    sound_footstep_type: Text "Sound_Footstep_Type" via file, absent "Unknown";
    /// `SetSoundMaterials` 0x006A0910 starts with the size label Unknown.
    sound_monster_size: Text "Sound_Monster_Size" via file, absent "Unknown";
    /// `SetSoundMaterials` 0x006A0910 starts each hand's sound material at -1.
    sound_unarmed: Int "Sound_Unarmed" via file, absent -1;
    /// Use unarmed sounds for held weapons when set. `SetSoundMaterials` 0x006A0910 defaults to false.
    disabled_weapon_sounds: Bool "Disabled_Weapon_Sounds" via file, absent false;
    /// Use the appearance's default armour sound when set. `SetSoundMaterials` 0x006A0910 defaults to false.
    disabled_armor_sounds: Bool "Disabled_Armor_Sounds" via file, absent false;
    /// `SetSoundMaterials` 0x006A0910 starts the armour sound material at 0.
    sound_default_armor: Int "Sound_Default_Armor" via file, absent 0;
    /// Whether the appearance can bleed; 1 where absent (`CCCreature::CanBleed` 0x006A3A30).
    b_can_bleed: Int "BCanBleed" 0x423AD260, absent 1;
    /// Whether the appearance has turn attacks; false where absent (`CCCreature::GetAppearanceHasTurnAttacks`
    /// 0x006A8AA0).
    has_turn_attacks: Bool "HasTurnAttacks" 0xB0EAC96B, absent false;
    /// The sound set a creature takes when rebuilt into an appearance other than its own (`CCCreature::BuildModel`
    /// 0x006BDC70 at 0x006BE063): leaves the sound set unchanged where absent, so it answers none where absent.
    default_sound_set: Text "Default_Sound_Set" 0x1F6B90F1, absent by reader;
    /// The body bag model for a creature of this appearance; empty where absent, falling back to `PLC_BonePile_01_0`
    /// (`CCPlaceable::GetBodyBagModelName` 0x0074CB80).
    corpse_model: Text "CorpseModel" 0xCE39BFCD, absent "";
} }
