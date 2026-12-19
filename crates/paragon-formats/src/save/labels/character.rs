//! Character stats, abilities, quickbar, appearance, portrait, plot, addin, and creature save labels (IDs 16300..=16499).
//! Written by tools/save_labels.py from DAOLib daa5266c (91 labels); do not edit.

/// SavegameStatPropertyBase.
pub const STAT_PROPERTY_BASE: u32 = 16300;
/// SavegameStatPropertyModifier.
pub const STAT_PROPERTY_MODIFIER: u32 = 16301;
/// SavegameStatPropertyCurrent.
pub const STAT_PROPERTY_CURRENT: u32 = 16302;
/// SavegameStatPropertyComRegen.
pub const STAT_PROPERTY_COM_REGEN: u32 = 16303;
/// SavegameStatPropertyRegen.
pub const STAT_PROPERTY_REGEN: u32 = 16304;
/// SavegameSpellList.
pub const SPELL_LIST: u32 = 16305;
/// SavegameTalentList.
pub const TALENT_LIST: u32 = 16306;
/// SavegameSkillList.
pub const SKILL_LIST: u32 = 16307;
/// SavegameQuickslots.
pub const QUICKSLOTS: u32 = 16308;
/// SavegameQbarExpansionValue.
pub const QBAR_EXPANSION_VALUE: u32 = 16310;
/// SavegameQuickslotAbility.
pub const QUICKSLOT_ABILITY: u32 = 16311;
/// SavegameQuickslotItemTag.
pub const QUICKSLOT_ITEM_TAG: u32 = 16312;
/// SavegameQuickslots1.
pub const QUICKSLOTS1: u32 = 16313;
/// SavegameQuickslots2.
pub const QUICKSLOTS2: u32 = 16314;
/// SavegameQuickslots3.
pub const QUICKSLOTS3: u32 = 16315;
/// SavegameQuickslots4.
pub const QUICKSLOTS4: u32 = 16316;
/// SavegameCurentQbar.
pub const CURENT_QBAR: u32 = 16317;
/// SavegameLockQbar.
pub const LOCK_QBAR: u32 = 16318;
/// SavegameQuickslotTemplate.
pub const QUICKSLOT_TEMPLATE: u32 = 16319;
/// SavegameAppearance.
pub const APPEARANCE: u32 = 16320;
/// SavegameAppearanceType.
pub const APPEARANCE_TYPE: u32 = 16321;
/// SavegameAppearanceGender.
pub const APPEARANCE_GENDER: u32 = 16322;
/// SavegameAppearanceGore.
pub const APPEARANCE_GORE: u32 = 16324;
/// SavegameAppearanceDecapitated.
pub const APPEARANCE_DECAPITATED: u32 = 16325;
/// SavegameAppearanceItemHeraldryVariation.
pub const APPEARANCE_ITEM_HERALDRY_VARIATION: u32 = 16326;
/// SavegameAppearanceOriginalType.
pub const APPEARANCE_ORIGINAL_TYPE: u32 = 16327;
/// SavegameAppearanceMorphName.
pub const APPEARANCE_MORPH_NAME: u32 = 16328;
/// SavegameAutoLevelUp.
pub const AUTO_LEVEL_UP: u32 = 16329;
/// SavegameQuickslotNumber.
pub const QUICKSLOT_NUMBER: u32 = 16331;
/// SavegamePlayerPortraitPitch.
pub const PLAYER_PORTRAIT_PITCH: u32 = 16332;
/// SavegamePlayerPortraitYaw.
pub const PLAYER_PORTRAIT_YAW: u32 = 16333;
/// SavegamePlayerPortraitTint.
pub const PLAYER_PORTRAIT_TINT: u32 = 16334;
/// SavegamePlayerPortraitExpression.
pub const PLAYER_PORTRAIT_EXPRESSION: u32 = 16335;
/// SavegamePlayerPortraitDistance.
pub const PLAYER_PORTRAIT_DISTANCE: u32 = 16336;
/// SavegamePlayerPortraitPositionH.
pub const PLAYER_PORTRAIT_POSITION_H: u32 = 16337;
/// SavegamePlayerPortraitPositionV.
pub const PLAYER_PORTRAIT_POSITION_V: u32 = 16338;
/// No name in dev/gff4_fields.csv.
pub const LABEL_16339: u32 = 16339;
/// No name in dev/gff4_fields.csv.
pub const LABEL_16340: u32 = 16340;
/// SavegameStatList.
pub const STAT_LIST: u32 = 16350;
/// SavegameHeroicStatList.
pub const HEROIC_STAT_LIST: u32 = 16351;
/// SavegameHeroicPartyStatList.
pub const HEROIC_PARTY_STAT_LIST: u32 = 16352;
/// SavegameStatPropertyIndex.
pub const STAT_PROPERTY_INDEX: u32 = 16353;
/// SavegamePlotManager.
pub const PLOT_MANAGER: u32 = 16400;
/// SavegamePlotList.
pub const PLOT_LIST: u32 = 16401;
/// SavegamePlotGuid.
pub const PLOT_GUID: u32 = 16402;
/// SavegamePlotFlags1.
pub const PLOT_FLAGS1: u32 = 16403;
/// SavegamePlotFlags2.
pub const PLOT_FLAGS2: u32 = 16404;
/// SavegamePlotFlags3.
pub const PLOT_FLAGS3: u32 = 16405;
/// SavegamePlotFlags4.
pub const PLOT_FLAGS4: u32 = 16406;
/// StructSavegameAddinUID.
pub const STRUCT_SAVEGAME_ADDIN_UID: u32 = 16420;
/// StructSavegameAddinENUS.
pub const STRUCT_SAVEGAME_ADDIN_ENUS: u32 = 16421;
/// StructSavegameAddinFRFR.
pub const STRUCT_SAVEGAME_ADDIN_FRFR: u32 = 16422;
/// StructSavegameAddinITIT.
pub const STRUCT_SAVEGAME_ADDIN_ITIT: u32 = 16423;
/// StructSavegameAddinDEDE.
pub const STRUCT_SAVEGAME_ADDIN_DEDE: u32 = 16424;
/// StructSavegameAddinESES.
pub const STRUCT_SAVEGAME_ADDIN_ESES: u32 = 16425;
/// StructSavegameAddinPLPL.
pub const STRUCT_SAVEGAME_ADDIN_PLPL: u32 = 16426;
/// StructSavegameAddinRURU.
pub const STRUCT_SAVEGAME_ADDIN_RURU: u32 = 16427;
/// StructSavegameAddinPseudo.
pub const STRUCT_SAVEGAME_ADDIN_PSEUDO: u32 = 16428;
/// StructSavegameAddinCSCZ.
pub const STRUCT_SAVEGAME_ADDIN_CSCZ: u32 = 16429;
/// StructSavegameAddinHUHU.
pub const STRUCT_SAVEGAME_ADDIN_HUHU: u32 = 16430;
/// SavegameGroupList.
pub const GROUP_LIST: u32 = 16450;
/// SavegameGroupID.
pub const GROUP_ID: u32 = 16451;
/// SavegameGroupHostiles.
pub const GROUP_HOSTILES: u32 = 16452;
/// SavegameTeamID.
pub const TEAM_ID: u32 = 16453;
/// SavegameCreatureStealth.
pub const CREATURE_STEALTH: u32 = 16454;
/// SavegameIsPlotGiver.
pub const IS_PLOT_GIVER: u32 = 16455;
/// SavegameCanLevelUp.
pub const CAN_LEVEL_UP: u32 = 16456;
/// SavegameCreatureTrackable.
pub const CREATURE_TRACKABLE: u32 = 16457;
/// SavegameCreatureControllable.
pub const CREATURE_CONTROLLABLE: u32 = 16458;
/// SavegameCreatureInteractive.
pub const CREATURE_INTERACTIVE: u32 = 16459;
/// SavegameCreatureRace.
pub const CREATURE_RACE: u32 = 16460;
/// SavegameCreatureCanChangeEquipment.
pub const CREATURE_CAN_CHANGE_EQUIPMENT: u32 = 16463;
/// SavegameCreatureClassRankList.
pub const CREATURE_CLASS_RANK_LIST: u32 = 16464;
/// SavegameCreatureClassID.
pub const CREATURE_CLASS_ID: u32 = 16465;
/// SavegameCreatureClassRank.
pub const CREATURE_CLASS_RANK: u32 = 16466;
/// SavegameCreatureIsGhost.
pub const CREATURE_IS_GHOST: u32 = 16467;
/// SavegameCreatureModalAbilityList.
pub const CREATURE_MODAL_ABILITY_LIST: u32 = 16468;
/// SavegameCreatureShowAsAllyOnMap.
pub const CREATURE_SHOW_AS_ALLY_ON_MAP: u32 = 16469;
/// SavegameCreatureIsStatue.
pub const CREATURE_IS_STATUE: u32 = 16470;
/// SavegameCreatureMinimizedSkillHeaderList.
pub const CREATURE_MINIMIZED_SKILL_HEADER_LIST: u32 = 16471;
/// SavegameCreatureMinimizedTalentHeaderList.
pub const CREATURE_MINIMIZED_TALENT_HEADER_LIST: u32 = 16472;
/// SavegameCreatureAbilityHeaderID.
pub const CREATURE_ABILITY_HEADER_ID: u32 = 16473;
/// SavegameCreatureItemsScaled.
pub const CREATURE_ITEMS_SCALED: u32 = 16474;
/// SavegameCreatureHeartbeatInterval.
pub const CREATURE_HEARTBEAT_INTERVAL: u32 = 16475;
/// SavegameCreatureRoamRadius.
pub const CREATURE_ROAM_RADIUS: u32 = 16476;
/// SavegameCreatureRoamCenter.
pub const CREATURE_ROAM_CENTER: u32 = 16477;
/// SavegameCreaturePoolName.
pub const CREATURE_POOL_NAME: u32 = 16478;
/// SavegameCreaturePoolAvailable.
pub const CREATURE_POOL_AVAILABLE: u32 = 16479;
/// SavegameCreatureNoPermDeath.
pub const CREATURE_NO_PERM_DEATH: u32 = 16480;
/// SavegameCreatureTimeSinceDeath.
pub const CREATURE_TIME_SINCE_DEATH: u32 = 16481;
/// SavegameCreatureTimeBeforeDecay.
pub const CREATURE_TIME_BEFORE_DECAY: u32 = 16499;
