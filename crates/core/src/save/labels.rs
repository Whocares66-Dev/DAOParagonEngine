//! The labels of the save's struct templates, one constant each, named as DAOLib's dev/gff4_fields.csv names
//! them without their "Savegame" prefix: what a record's declaration names a saved field by.
//! Written by tools/save_labels.py from DAOLib 30584339 (433 labels); do not edit.

/// Tag.
pub const TAG: u32 = 1;
/// TemplateResRef.
pub const TEMPLATE_RES_REF: u32 = 3;
/// Position.
pub const POSITION: u32 = 4;
/// Orientation.
pub const ORIENTATION: u32 = 5;
/// ObjectID.
pub const OBJECT_ID: u32 = 23;
/// ItemCost.
pub const ITEM_COST: u32 = 1001;
/// ItemStackSize.
pub const ITEM_STACK_SIZE: u32 = 1002;
/// ItemAbilityID.
pub const ITEM_ABILITY_ID: u32 = 1011;
/// ItemProperties.
pub const ITEM_PROPERTIES: u32 = 1013;
/// ItemPropertyPowers.
pub const ITEM_PROPERTY_POWERS: u32 = 1014;
/// ItemPropertyEffectID.
pub const ITEM_PROPERTY_EFFECT_ID: u32 = 1015;
/// ItemPropertyVFXID.
pub const ITEM_PROPERTY_VFXID: u32 = 1018;
/// ItemSubitemsResRefs.
pub const ITEM_SUBITEMS_RES_REFS: u32 = 1019;
/// ItemCraftingRecipeID.
pub const ITEM_CRAFTING_RECIPE_ID: u32 = 1020;
/// ItemBaseCost.
pub const ITEM_BASE_COST: u32 = 1021;
/// SavegameCampaign.
pub const CAMPAIGN: u32 = 16000;
/// SavegameAreaList.
pub const AREA_LIST: u32 = 16001;
/// SavegamePlayerchar.
pub const PLAYERCHAR: u32 = 16002;
/// SavegamePartyList.
pub const PARTY_LIST: u32 = 16003;
/// SavegameVersion.
pub const VERSION: u32 = 16004;
/// SavegameGameState.
pub const GAME_STATE: u32 = 16005;
/// SavegameAddinsList.
pub const ADDINS_LIST: u32 = 16006;
/// SavegameCheatUsed.
pub const CHEAT_USED: u32 = 16007;
/// SavegameStorySoFar.
pub const STORY_SO_FAR: u32 = 16008;
/// SavegameAreaPlaceables.
pub const AREA_PLACEABLES: u32 = 16010;
/// SavegameAreaCreatures.
pub const AREA_CREATURES: u32 = 16011;
/// SavegameAreaTriggers.
pub const AREA_TRIGGERS: u32 = 16012;
/// SavegameAreaAOEs.
pub const AREA_AO_ES: u32 = 16013;
/// SavegameCampaignResource.
pub const CAMPAIGN_RESOURCE: u32 = 16014;
/// SavegameAreaWaypoints.
pub const AREA_WAYPOINTS: u32 = 16015;
/// SavegameAreaMap.
pub const AREA_MAP: u32 = 16016;
/// SavegameAreaStores.
pub const AREA_STORES: u32 = 16017;
/// SavegameAreaRoomsViewed.
pub const AREA_ROOMS_VIEWED: u32 = 16018;
/// SavegameAreaSounds.
pub const AREA_SOUNDS: u32 = 16019;
/// SavegameAreaMinCreatureImportance.
pub const AREA_MIN_CREATURE_IMPORTANCE: u32 = 16020;
/// SavegameAreaPlaceableState.
pub const AREA_PLACEABLE_STATE: u32 = 16100;
/// SavegameAreaTriggerGeometry.
pub const AREA_TRIGGER_GEOMETRY: u32 = 16101;
/// SavegameAreaPlaceableUseable.
pub const AREA_PLACEABLE_USEABLE: u32 = 16102;
/// SavegameAreaTriggerDetectable.
pub const AREA_TRIGGER_DETECTABLE: u32 = 16103;
/// SavegameAreaTriggerDisarmable.
pub const AREA_TRIGGER_DISARMABLE: u32 = 16104;
/// SavegameAreaTriggerDCDetectCheck.
pub const AREA_TRIGGER_DC_DETECT_CHECK: u32 = 16105;
/// SavegameAreaTriggerDCDisarmCheck.
pub const AREA_TRIGGER_DC_DISARM_CHECK: u32 = 16106;
/// SavegameAreaTriggerLastDisarmed.
pub const AREA_TRIGGER_LAST_DISARMED: u32 = 16107;
/// SavegameAreaTriggerReverbPreset.
pub const AREA_TRIGGER_REVERB_PRESET: u32 = 16108;
/// SavegameAreaTriggerLoadScreen.
pub const AREA_TRIGGER_LOAD_SCREEN: u32 = 16110;
/// SavegameAreaTriggerSounds.
pub const AREA_TRIGGER_SOUNDS: u32 = 16111;
/// SavegameAreaTriggerType.
pub const AREA_TRIGGER_TYPE: u32 = 16112;
/// SavegameAreaTriggerMusicVolumeEnterState.
pub const AREA_TRIGGER_MUSIC_VOLUME_ENTER_STATE: u32 = 16113;
/// SavegameAreaTriggerMusicVolumeExitState.
pub const AREA_TRIGGER_MUSIC_VOLUME_EXIT_STATE: u32 = 16114;
/// SavegameAreaTriggerMusicVolumeEnterStateDelay.
pub const AREA_TRIGGER_MUSIC_VOLUME_ENTER_STATE_DELAY: u32 = 16115;
/// SavegameAreaTriggerMusicVolumeExitStateDelay.
pub const AREA_TRIGGER_MUSIC_VOLUME_EXIT_STATE_DELAY: u32 = 16116;
/// SavegameStoreMarkDown.
pub const STORE_MARK_DOWN: u32 = 16150;
/// SavegameStoreMarkUp.
pub const STORE_MARK_UP: u32 = 16151;
/// SavegameStoreGold.
pub const STORE_GOLD: u32 = 16152;
/// SavegameStoreMaxBuyPrice.
pub const STORE_MAX_BUY_PRICE: u32 = 16153;
/// SavegameStoreWillNotBuy.
pub const STORE_WILL_NOT_BUY: u32 = 16154;
/// SavegameStoreWillOnlyBuy.
pub const STORE_WILL_ONLY_BUY: u32 = 16155;
/// SavegameStoreItemList.
pub const STORE_ITEM_LIST: u32 = 16156;
/// SavegameObjectActive.
pub const OBJECT_ACTIVE: u32 = 16201;
/// SavegamePartyMembers.
pub const PARTY_MEMBERS: u32 = 16203;
/// SavegamePartyPoolMembers.
pub const PARTY_POOL_MEMBERS: u32 = 16204;
/// SavegamePlayerCharChar.
pub const PLAYER_CHAR_CHAR: u32 = 16208;
/// SavegameCreatureStats.
pub const CREATURE_STATS: u32 = 16209;
/// SavegameBackpack.
pub const BACKPACK: u32 = 16210;
/// SavegamePlotItems.
pub const PLOT_ITEMS: u32 = 16211;
/// SavegameMoney.
pub const MONEY: u32 = 16212;
/// SavegameEquipmentActiveSet.
pub const EQUIPMENT_ACTIVE_SET: u32 = 16218;
/// SavegameEquipmentItems.
pub const EQUIPMENT_ITEMS: u32 = 16219;
/// SavegameObjectImmortal.
pub const OBJECT_IMMORTAL: u32 = 16220;
/// SavegameObjectEventScript.
pub const OBJECT_EVENT_SCRIPT: u32 = 16221;
/// SavegameObjectTag.
pub const OBJECT_TAG: u32 = 16222;
/// SavegameItems.
pub const ITEMS: u32 = 16223;
/// SavegameItemDroppable.
pub const ITEM_DROPPABLE: u32 = 16224;
/// SavegameItemDamaged.
pub const ITEM_DAMAGED: u32 = 16225;
/// SavegameMaxItems.
pub const MAX_ITEMS: u32 = 16226;
/// SavegameCraftingRecipeList.
pub const CRAFTING_RECIPE_LIST: u32 = 16227;
/// SavegameItemIrremovable.
pub const ITEM_IRREMOVABLE: u32 = 16228;
/// SavegameItemIndestructible.
pub const ITEM_INDESTRUCTIBLE: u32 = 16229;
/// SavegameItemMaterialType.
pub const ITEM_MATERIAL_TYPE: u32 = 16230;
/// SavegameItemStealable.
pub const ITEM_STEALABLE: u32 = 16231;
/// SavegameItemInfinite.
pub const ITEM_INFINITE: u32 = 16232;
/// SavegameItemCurrentVFXPropertyID.
pub const ITEM_CURRENT_VFX_PROPERTY_ID: u32 = 16233;
/// SavegameItemCurrentVFXPropertyPower.
pub const ITEM_CURRENT_VFX_PROPERTY_POWER: u32 = 16234;
/// No name in dev/gff4_fields.csv.
pub const LABEL_16237: u32 = 16237;
/// SavegameObjectPlot.
pub const OBJECT_PLOT: u32 = 16250;
/// SavegameObjectHealth.
pub const OBJECT_HEALTH: u32 = 16251;
/// SavegameObjectMaxHealth.
pub const OBJECT_MAX_HEALTH: u32 = 16252;
/// SavegameObjectRank.
pub const OBJECT_RANK: u32 = 16253;
/// SavegameObjectTreasureGroup.
pub const OBJECT_TREASURE_GROUP: u32 = 16254;
/// SavegameObjectName.
pub const OBJECT_NAME: u32 = 16255;
/// SavegameObjectLoopingAnimation.
pub const OBJECT_LOOPING_ANIMATION: u32 = 16256;
/// SavegameObjectLootableCreatureAppearanceType.
pub const OBJECT_LOOTABLE_CREATURE_APPEARANCE_TYPE: u32 = 16257;
/// SavegameObjectPickLock.
pub const OBJECT_PICK_LOCK: u32 = 16258;
/// SavegameObjectTrapDetected.
pub const OBJECT_TRAP_DETECTED: u32 = 16259;
/// SavegameObjectDCDetectCheck.
pub const OBJECT_DC_DETECT_CHECK: u32 = 16260;
/// SavegameObjectDCDisarmCheck.
pub const OBJECT_DC_DISARM_CHECK: u32 = 16261;
/// SavegameObjectInteractionRadius.
pub const OBJECT_INTERACTION_RADIUS: u32 = 16262;
/// SavegameObjectImportance.
pub const OBJECT_IMPORTANCE: u32 = 16263;
/// SavegameSelectedCharacter.
pub const SELECTED_CHARACTER: u32 = 16270;
/// SavegamePartyPickerGUIStatus.
pub const PARTY_PICKER_GUI_STATUS: u32 = 16274;
/// SavegamePartyApprovalList.
pub const PARTY_APPROVAL_LIST: u32 = 16275;
/// SavegamePartyApprovalID.
pub const PARTY_APPROVAL_ID: u32 = 16276;
/// SavegamePartyApprovalLevel.
pub const PARTY_APPROVAL_LEVEL: u32 = 16277;
/// SavegamePartyLeader.
pub const PARTY_LEADER: u32 = 16278;
/// SavegameNonPartyMembers.
pub const NON_PARTY_MEMBERS: u32 = 16279;
/// SavegamePartyMemberSubstate.
pub const PARTY_MEMBER_SUBSTATE: u32 = 16280;
/// SavegamePartyMemberLocked.
pub const PARTY_MEMBER_LOCKED: u32 = 16281;
/// SavegamePartyMemberFollow.
pub const PARTY_MEMBER_FOLLOW: u32 = 16282;
/// SavegamePartyItemStorageItem.
pub const PARTY_ITEM_STORAGE_ITEM: u32 = 16284;
/// SavegamePartyItemStorageOwner.
pub const PARTY_ITEM_STORAGE_OWNER: u32 = 16285;
/// SavegamePartyItemStorageSlot.
pub const PARTY_ITEM_STORAGE_SLOT: u32 = 16286;
/// SavegamePartyItemStorageWeaponset.
pub const PARTY_ITEM_STORAGE_WEAPONSET: u32 = 16287;
/// SavegamePartyItemStorageList.
pub const PARTY_ITEM_STORAGE_LIST: u32 = 16288;
/// SavegamePartyNewItemID.
pub const PARTY_NEW_ITEM_ID: u32 = 16289;
/// SavegamePartyNewItemList.
pub const PARTY_NEW_ITEM_LIST: u32 = 16290;
/// SavegamePartyAutoLevelDefault.
pub const PARTY_AUTO_LEVEL_DEFAULT: u32 = 16291;
/// SavegamePartyQuickbarLocked.
pub const PARTY_QUICKBAR_LOCKED: u32 = 16292;
/// SavegamePartyHoldPositions.
pub const PARTY_HOLD_POSITIONS: u32 = 16293;
/// SavegamePartyRunInDriveMode.
pub const PARTY_RUN_IN_DRIVE_MODE: u32 = 16294;
/// SavegamePlayerMapZoom.
pub const PLAYER_MAP_ZOOM: u32 = 16295;
/// SavegamePlayerMapLegend.
pub const PLAYER_MAP_LEGEND: u32 = 16296;
/// SavegamePartyApprovalDesc.
pub const PARTY_APPROVAL_DESC: u32 = 16297;
/// SavegamePlayerTimePlayed.
pub const PLAYER_TIME_PLAYED: u32 = 16298;
/// SavegamePartyBackpackSort.
pub const PARTY_BACKPACK_SORT: u32 = 16299;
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
/// SavegameWorldDatabase.
pub const WORLD_DATABASE: u32 = 16500;
/// SavegameWorldDBIDgroup.
pub const WORLD_DBI_DGROUP: u32 = 16501;
/// SavegameWorldDBLastID.
pub const WORLD_DB_LAST_ID: u32 = 16502;
/// SavegamePartySeenLines.
pub const PARTY_SEEN_LINES: u32 = 16503;
/// SavegameJournal.
pub const JOURNAL: u32 = 16504;
/// SavegameJournalActiveList.
pub const JOURNAL_ACTIVE_LIST: u32 = 16505;
/// SavegameJournalCompleteList.
pub const JOURNAL_COMPLETE_LIST: u32 = 16506;
/// SavegameJournalTitle.
pub const JOURNAL_TITLE: u32 = 16507;
/// SavegameJournalText.
pub const JOURNAL_TEXT: u32 = 16508;
/// SavegameJournalParentPlot.
pub const JOURNAL_PARENT_PLOT: u32 = 16509;
/// SavegameJournalResRef.
pub const JOURNAL_RES_REF: u32 = 16510;
/// SavegameJournalStoryText.
pub const JOURNAL_STORY_TEXT: u32 = 16511;
/// SavegameJournalAreaTag.
pub const JOURNAL_AREA_TAG: u32 = 16512;
/// SavegameJournalPlotDestinationList.
pub const JOURNAL_PLOT_DESTINATION_LIST: u32 = 16513;
/// SavegameJournalPlotDestinationTag.
pub const JOURNAL_PLOT_DESTINATION_TAG: u32 = 16514;
/// SavegameJournalPlotDestinationGuidList.
pub const JOURNAL_PLOT_DESTINATION_GUID_LIST: u32 = 16515;
/// SavegameJournalConversationList.
pub const JOURNAL_CONVERSATION_LIST: u32 = 16516;
/// SavegameJournalConversationLineList.
pub const JOURNAL_CONVERSATION_LINE_LIST: u32 = 16517;
/// SavegameJournalConversationLineSpeaker.
pub const JOURNAL_CONVERSATION_LINE_SPEAKER: u32 = 16518;
/// SavegameJournalConversationLineText.
pub const JOURNAL_CONVERSATION_LINE_TEXT: u32 = 16519;
/// SavegameJournalConversationLineReply.
pub const JOURNAL_CONVERSATION_LINE_REPLY: u32 = 16520;
/// SavegameJournalUnreadCodexList.
pub const JOURNAL_UNREAD_CODEX_LIST: u32 = 16521;
/// SavegameJournalOrphanList.
pub const JOURNAL_ORPHAN_LIST: u32 = 16522;
/// SavegameJournalQuestCompleted.
pub const JOURNAL_QUEST_COMPLETED: u32 = 16523;
/// SavegameJournalQuestGroup.
pub const JOURNAL_QUEST_GROUP: u32 = 16524;
/// SavegameJournalGroupList.
pub const JOURNAL_GROUP_LIST: u32 = 16525;
/// SavegameJournalGroupResRef.
pub const JOURNAL_GROUP_RES_REF: u32 = 16526;
/// SavegameJournalGroupOpenInCurrent.
pub const JOURNAL_GROUP_OPEN_IN_CURRENT: u32 = 16527;
/// SavegameJournalGroupOpenInCompleted.
pub const JOURNAL_GROUP_OPEN_IN_COMPLETED: u32 = 16528;
/// SavegameJournalGroupPriority.
pub const JOURNAL_GROUP_PRIORITY: u32 = 16529;
/// SavegameAmbientDialogList.
pub const AMBIENT_DIALOG_LIST: u32 = 16530;
/// SavegameAmbientDialogOwner.
pub const AMBIENT_DIALOG_OWNER: u32 = 16531;
/// SavegameAmbientDialogSpeaker.
pub const AMBIENT_DIALOG_SPEAKER: u32 = 16532;
/// SavegameAmbientDialogResRef.
pub const AMBIENT_DIALOG_RES_REF: u32 = 16533;
/// SavegameAmbientDialogLine.
pub const AMBIENT_DIALOG_LINE: u32 = 16534;
/// SavegameJournalQuestUpdated.
pub const JOURNAL_QUEST_UPDATED: u32 = 16540;
/// SavegameJournalOfferID.
pub const JOURNAL_OFFER_ID: u32 = 16541;
/// SavegameBodybagID.
pub const BODYBAG_ID: u32 = 16600;
/// SavegameIsBodybag.
pub const IS_BODYBAG: u32 = 16601;
/// SavegameLootableObjectID.
pub const LOOTABLE_OBJECT_ID: u32 = 16602;
/// SavegameAOEID.
pub const AOEID: u32 = 16603;
/// SavegameAOEShape.
pub const AOE_SHAPE: u32 = 16604;
/// SavegameAOERadius.
pub const AOE_RADIUS: u32 = 16605;
/// SavegameAOEWidth.
pub const AOE_WIDTH: u32 = 16606;
/// SavegameAOELength.
pub const AOE_LENGTH: u32 = 16607;
/// SavegameAOECreator.
pub const AOE_CREATOR: u32 = 16608;
/// SavegameAOEDuration.
pub const AOE_DURATION: u32 = 16609;
/// SavegameAOEDurationType.
pub const AOE_DURATION_TYPE: u32 = 16610;
/// SavegameAOELinked.
pub const AOE_LINKED: u32 = 16611;
/// SavegameCreatureRank.
pub const CREATURE_RANK: u32 = 16612;
/// SavegameEffectID.
pub const EFFECT_ID: u32 = 16613;
/// SavegameEffectType.
pub const EFFECT_TYPE: u32 = 16614;
/// SavegameEffectDurationType.
pub const EFFECT_DURATION_TYPE: u32 = 16615;
/// SavegameEffectDuration.
pub const EFFECT_DURATION: u32 = 16616;
/// SavegameEffectTimeIndex.
pub const EFFECT_TIME_INDEX: u32 = 16618;
/// SavegameEffectAnimation.
pub const EFFECT_ANIMATION: u32 = 16619;
/// SavegameEffectPriority.
pub const EFFECT_PRIORITY: u32 = 16620;
/// SavegameEffectCreator.
pub const EFFECT_CREATOR: u32 = 16621;
/// SavegameEffectAbilityID.
pub const EFFECT_ABILITY_ID: u32 = 16622;
/// SavegameEffectList.
pub const EFFECT_LIST: u32 = 16623;
/// SavegameEffectEngineData.
pub const EFFECT_ENGINE_DATA: u32 = 16624;
/// SavegameEffectResource2.
pub const EFFECT_RESOURCE2: u32 = 16625;
/// SavegameEffectStartingID.
pub const EFFECT_STARTING_ID: u32 = 16626;
/// SavegameEffectFlags.
pub const EFFECT_FLAGS: u32 = 16627;
/// SavegameEventQueue.
pub const EVENT_QUEUE: u32 = 16630;
/// SavegameEventDay.
pub const EVENT_DAY: u32 = 16631;
/// SavegameEventTime.
pub const EVENT_TIME: u32 = 16632;
/// SavegameEventCallerID.
pub const EVENT_CALLER_ID: u32 = 16633;
/// SavegameEventTargetID.
pub const EVENT_TARGET_ID: u32 = 16634;
/// SavegameEventID.
pub const EVENT_ID: u32 = 16635;
/// SavegameAIMaster.
pub const AI_MASTER: u32 = 16636;
/// SavegameDataarray.
pub const DATAARRAY: u32 = 16640;
/// SavegameDataarrayInt.
pub const DATAARRAY_INT: u32 = 16641;
/// SavegameDataarrayFloat.
pub const DATAARRAY_FLOAT: u32 = 16642;
/// SavegameDataarrayBool.
pub const DATAARRAY_BOOL: u32 = 16643;
/// SavegameDataarrayOID.
pub const DATAARRAY_OID: u32 = 16644;
/// SavegameDataarrayString.
pub const DATAARRAY_STRING: u32 = 16645;
/// SavegameDataarrayVector.
pub const DATAARRAY_VECTOR: u32 = 16646;
/// SavegameDataarrayQuaternion.
pub const DATAARRAY_QUATERNION: u32 = 16647;
/// SavegameEventScript.
pub const EVENT_SCRIPT: u32 = 16650;
/// SavegameScriptEventType.
pub const SCRIPT_EVENT_TYPE: u32 = 16670;
/// SavegameScriptEventCreator.
pub const SCRIPT_EVENT_CREATOR: u32 = 16671;
/// SavegameScriptEventTarget.
pub const SCRIPT_EVENT_TARGET: u32 = 16672;
/// SavegameScriptEventData.
pub const SCRIPT_EVENT_DATA: u32 = 16673;
/// SavegameScriptEventScriptName.
pub const SCRIPT_EVENT_SCRIPT_NAME: u32 = 16674;
/// SavegameScriptEventResourceList.
pub const SCRIPT_EVENT_RESOURCE_LIST: u32 = 16675;
/// SavegameWorldTimer.
pub const WORLD_TIMER: u32 = 16700;
/// SavegameWorldTimerDay.
pub const WORLD_TIMER_DAY: u32 = 16701;
/// SavegameWorldTimerTime.
pub const WORLD_TIMER_TIME: u32 = 16702;
/// SavegameWaypointMapNote.
pub const WAYPOINT_MAP_NOTE: u32 = 16710;
/// SavegameWaypointMapNoteEnabled.
pub const WAYPOINT_MAP_NOTE_ENABLED: u32 = 16711;
/// SavegameWaypointMapNoteText.
pub const WAYPOINT_MAP_NOTE_TEXT: u32 = 16712;
/// SavegameWaypointMapNoteType.
pub const WAYPOINT_MAP_NOTE_TYPE: u32 = 16713;
/// SavegameWaypointMapNoteLocText.
pub const WAYPOINT_MAP_NOTE_LOC_TEXT: u32 = 16714;
/// SavegameCurrentCommand.
pub const CURRENT_COMMAND: u32 = 16720;
/// SavegameCommandList.
pub const COMMAND_LIST: u32 = 16721;
/// SavegameCommandCommandid.
pub const COMMAND_COMMANDID: u32 = 16722;
/// SavegameCommandID.
pub const COMMAND_ID: u32 = 16723;
/// SavegameCommandStatic.
pub const COMMAND_STATIC: u32 = 16724;
/// SavegameCommandData.
pub const COMMAND_DATA: u32 = 16725;
/// SavegameCommandPlayerIssued.
pub const COMMAND_PLAYER_ISSUED: u32 = 16726;
/// SavegameSubactionList.
pub const SUBACTION_LIST: u32 = 16730;
/// SavegameSubactionID.
pub const SUBACTION_ID: u32 = 16731;
/// SavegameSubactionCoreSubaction.
pub const SUBACTION_CORE_SUBACTION: u32 = 16732;
/// SavegameSubactionCoreInterruptable.
pub const SUBACTION_CORE_INTERRUPTABLE: u32 = 16733;
/// SavegameSubactionTimeIndex.
pub const SUBACTION_TIME_INDEX: u32 = 16734;
/// SavegameSubactionLastTimeIndex.
pub const SUBACTION_LAST_TIME_INDEX: u32 = 16735;
/// SavegameSubactionLength.
pub const SUBACTION_LENGTH: u32 = 16736;
/// SaveNameSubactionStartTime.
pub const SAVE_NAME_SUBACTION_START_TIME: u32 = 16737;
/// SavegameSubactionData.
pub const SUBACTION_DATA: u32 = 16738;
/// SavegameCurrentActionQueue.
pub const CURRENT_ACTION_QUEUE: u32 = 16740;
/// SavegameAOEAbilityID.
pub const AOE_ABILITY_ID: u32 = 16750;
/// SavegameAOEFlags.
pub const AOE_FLAGS: u32 = 16751;
/// SavegameAOEStationary.
pub const AOE_STATIONARY: u32 = 16752;
/// SavegameBuildNumber.
pub const BUILD_NUMBER: u32 = 16770;
/// SavegameSaveVersionInternal.
pub const SAVE_VERSION_INTERNAL: u32 = 16771;
/// SavegameWorldmap.
pub const WORLDMAP: u32 = 16780;
/// SavegameWorldmapPrimaryMap.
pub const WORLDMAP_PRIMARY_MAP: u32 = 16781;
/// SavegameWorldmapSecondaryMap.
pub const WORLDMAP_SECONDARY_MAP: u32 = 16782;
/// SavegameWorldmapMapList.
pub const WORLDMAP_MAP_LIST: u32 = 16783;
/// SavegameWorldmapMapTag.
pub const WORLDMAP_MAP_TAG: u32 = 16784;
/// SavegameWorldmapMapPlayerLoc.
pub const WORLDMAP_MAP_PLAYER_LOC: u32 = 16785;
/// SavegameWorldmapMapPinList.
pub const WORLDMAP_MAP_PIN_LIST: u32 = 16786;
/// SavegameWorldmapMapPinTag.
pub const WORLDMAP_MAP_PIN_TAG: u32 = 16787;
/// SavegameWorldmapMapPinState.
pub const WORLDMAP_MAP_PIN_STATE: u32 = 16788;
/// SavegameWorldmapMapPinRecentlyActivated.
pub const WORLDMAP_MAP_PIN_RECENTLY_ACTIVATED: u32 = 16789;
/// SavegameWorldmapGUIStatus.
pub const WORLDMAP_GUI_STATUS: u32 = 16790;
/// SavegameWorldmapLastPinClicked.
pub const WORLDMAP_LAST_PIN_CLICKED: u32 = 16791;
/// SavegameWorldmapMapPinActivatedPreviously.
pub const WORLDMAP_MAP_PIN_ACTIVATED_PREVIOUSLY: u32 = 16792;
/// SavegameWorldmapMapPinLastState.
pub const WORLDMAP_MAP_PIN_LAST_STATE: u32 = 16793;
/// SavegameWorldmapTravelPointPosX.
pub const WORLDMAP_TRAVEL_POINT_POS_X: u32 = 16794;
/// SavegameWorldmapTravelPointPosY.
pub const WORLDMAP_TRAVEL_POINT_POS_Y: u32 = 16795;
/// SavegameWorldmapMapTravelPathBefore.
pub const WORLDMAP_MAP_TRAVEL_PATH_BEFORE: u32 = 16796;
/// SavegameWorldmapMapTravelPathAfter.
pub const WORLDMAP_MAP_TRAVEL_PATH_AFTER: u32 = 16797;
/// SavegameWorldmapMapPinName.
pub const WORLDMAP_MAP_PIN_NAME: u32 = 16798;
/// SavegameTacticEntryTargetObjectID.
pub const TACTIC_ENTRY_TARGET_OBJECT_ID: u32 = 16818;
/// SavegameTacticEntryConditionObjectID.
pub const TACTIC_ENTRY_CONDITION_OBJECT_ID: u32 = 16819;
/// SavegameTacticsHasTable.
pub const TACTICS_HAS_TABLE: u32 = 16821;
/// SavegameTacticsTable.
pub const TACTICS_TABLE: u32 = 16822;
/// SavegameTacticsEnabled.
pub const TACTICS_ENABLED: u32 = 16823;
/// SavegameTacticsList.
pub const TACTICS_LIST: u32 = 16824;
/// SavegameTacticEntryEnabled.
pub const TACTIC_ENTRY_ENABLED: u32 = 16825;
/// SavegameTacticEntryTarget.
pub const TACTIC_ENTRY_TARGET: u32 = 16826;
/// SavegameTacticEntryCondition.
pub const TACTIC_ENTRY_CONDITION: u32 = 16827;
/// SavegameTacticEntryCommand.
pub const TACTIC_ENTRY_COMMAND: u32 = 16828;
/// SavegameTacticEntryCommandParam.
pub const TACTIC_ENTRY_COMMAND_PARAM: u32 = 16829;
/// SavegameTacticsDirty.
pub const TACTICS_DIRTY: u32 = 16832;
/// SavegameTacticsPresetType.
pub const TACTICS_PRESET_TYPE: u32 = 16833;
/// SavegameTacticsPresetIndex.
pub const TACTICS_PRESET_INDEX: u32 = 16834;
/// SavegameTacticsPresetList.
pub const TACTICS_PRESET_LIST: u32 = 16835;
/// SavegameTacticsCustomList.
pub const TACTICS_CUSTOM_LIST: u32 = 16836;
/// SavegameTacticEntryCommandItemTag.
pub const TACTIC_ENTRY_COMMAND_ITEM_TAG: u32 = 16837;
/// SavegameTacticEntryCommandItemResRef.
pub const TACTIC_ENTRY_COMMAND_ITEM_RES_REF: u32 = 16838;
/// SavegamePlotActions.
pub const PLOT_ACTIONS: u32 = 16840;
/// SavegamePlotActionsEnabled.
pub const PLOT_ACTIONS_ENABLED: u32 = 16841;
/// SavegamePlotActionsCurrentSet.
pub const PLOT_ACTIONS_CURRENT_SET: u32 = 16842;
/// SavegamePlotActionsList.
pub const PLOT_ACTIONS_LIST: u32 = 16843;
/// SavegamePlotActionID.
pub const PLOT_ACTION_ID: u32 = 16844;
/// SavegamePlotActionState.
pub const PLOT_ACTION_STATE: u32 = 16845;
/// SavegamePlotActionCount.
pub const PLOT_ACTION_COUNT: u32 = 16846;
/// SavegamePlotActionUpdated.
pub const PLOT_ACTION_UPDATED: u32 = 16847;
/// SavegameSoundTag.
pub const SOUND_TAG: u32 = 16900;
/// SavegameSoundActive.
pub const SOUND_ACTIVE: u32 = 16901;
/// SavegameSoundName.
pub const SOUND_NAME: u32 = 16902;
/// SavegameSoundXPosition.
pub const SOUND_X_POSITION: u32 = 16903;
/// SavegameSoundYPosition.
pub const SOUND_Y_POSITION: u32 = 16904;
/// SavegameSoundZPosition.
pub const SOUND_Z_POSITION: u32 = 16905;
/// SavegameSoundXOrientation.
pub const SOUND_X_ORIENTATION: u32 = 16906;
/// SavegameSoundYOrientation.
pub const SOUND_Y_ORIENTATION: u32 = 16907;
/// SavegameSoundZOrientation.
pub const SOUND_Z_ORIENTATION: u32 = 16908;
/// SavegameSoundWOrientation.
pub const SOUND_W_ORIENTATION: u32 = 16909;
/// SavegameSoundVolume.
pub const SOUND_VOLUME: u32 = 16910;
/// SavegameSoundPitch.
pub const SOUND_PITCH: u32 = 16911;
/// SavegameSoundFadeIn.
pub const SOUND_FADE_IN: u32 = 16912;
/// SavegameSoundFadeOut.
pub const SOUND_FADE_OUT: u32 = 16913;
/// SavegameSoundMaxDistanceMult.
pub const SOUND_MAX_DISTANCE_MULT: u32 = 16914;
/// SavegameSoundConeInside.
pub const SOUND_CONE_INSIDE: u32 = 16915;
/// SavegameSoundConeOutside.
pub const SOUND_CONE_OUTSIDE: u32 = 16916;
/// SavegameSoundConeVolume.
pub const SOUND_CONE_VOLUME: u32 = 16917;
/// SavegameSoundPriority.
pub const SOUND_PRIORITY: u32 = 16918;
/// SavegameSoundOccludable.
pub const SOUND_OCCLUDABLE: u32 = 16919;
/// SavegamePlayerMorph.
pub const PLAYER_MORPH: u32 = 16950;
/// SavegamePlayerSoundSet.
pub const PLAYER_SOUND_SET: u32 = 16951;
/// SavegameDefaultSoundSet.
pub const DEFAULT_SOUND_SET: u32 = 16952;
/// SavegameStorySoFarEventList.
pub const STORY_SO_FAR_EVENT_LIST: u32 = 16970;
/// SavegameStorySoFarEventID.
pub const STORY_SO_FAR_EVENT_ID: u32 = 16971;
/// SavegameStorySoFarGameTime.
pub const STORY_SO_FAR_GAME_TIME: u32 = 16972;
/// SavegameStorySoFarUTC.
pub const STORY_SO_FAR_UTC: u32 = 16973;
/// SavegameStorySoFarScreenshot.
pub const STORY_SO_FAR_SCREENSHOT: u32 = 16974;
/// SavegameStorySoFarLevelUpList.
pub const STORY_SO_FAR_LEVEL_UP_LIST: u32 = 16975;
/// SavegameStorySoFarArea.
pub const STORY_SO_FAR_AREA: u32 = 16976;
/// SavegameStorySoFarLevel.
pub const STORY_SO_FAR_LEVEL: u32 = 16977;
/// SavegameStorySoFarMoney.
pub const STORY_SO_FAR_MONEY: u32 = 16978;
/// SavegameStorySoFarCurrentHealth.
pub const STORY_SO_FAR_CURRENT_HEALTH: u32 = 16979;
/// SavegameStorySoFarTotalHealth.
pub const STORY_SO_FAR_TOTAL_HEALTH: u32 = 16980;
/// SavegameStorySoFarCurrentStamina.
pub const STORY_SO_FAR_CURRENT_STAMINA: u32 = 16981;
/// SavegameStorySoFarTotalStamina.
pub const STORY_SO_FAR_TOTAL_STAMINA: u32 = 16982;
/// SavegameStorySoFarCurrentXP.
pub const STORY_SO_FAR_CURRENT_XP: u32 = 16983;
/// SavegameStorySoFarSpellList.
pub const STORY_SO_FAR_SPELL_LIST: u32 = 16984;
/// SavegameStorySoFarTalentList.
pub const STORY_SO_FAR_TALENT_LIST: u32 = 16985;
/// SavegameStorySoFarSkillList.
pub const STORY_SO_FAR_SKILL_LIST: u32 = 16986;
/// SavegameStorySoFarAttributeList.
pub const STORY_SO_FAR_ATTRIBUTE_LIST: u32 = 16987;
/// SavegameStorySoFarAttributeBase.
pub const STORY_SO_FAR_ATTRIBUTE_BASE: u32 = 16988;
/// SavegameStorySoFarAttributeModifier.
pub const STORY_SO_FAR_ATTRIBUTE_MODIFIER: u32 = 16989;
/// SavegameStorySoFarEquipmentList.
pub const STORY_SO_FAR_EQUIPMENT_LIST: u32 = 16990;
/// SavegameStorySoFarEquipmentSlotID.
pub const STORY_SO_FAR_EQUIPMENT_SLOT_ID: u32 = 16991;
/// SavegameStorySoFarEquipmentResRef.
pub const STORY_SO_FAR_EQUIPMENT_RES_REF: u32 = 16992;
/// SavegameStorySoFarEquipmentStackSize.
pub const STORY_SO_FAR_EQUIPMENT_STACK_SIZE: u32 = 16993;
/// SavegameStorySoFarItemProperty.
pub const STORY_SO_FAR_ITEM_PROPERTY: u32 = 16994;
/// SavegameStorySoFarItemPower.
pub const STORY_SO_FAR_ITEM_POWER: u32 = 16995;
/// SavegameStorySoFarItemData.
pub const STORY_SO_FAR_ITEM_DATA: u32 = 16996;
/// ScriptVarTable.
pub const SCRIPT_VAR_TABLE: u32 = 17000;
/// ScriptVarTableName.
pub const SCRIPT_VAR_TABLE_NAME: u32 = 17001;
/// ScriptVarTableValue.
pub const SCRIPT_VAR_TABLE_VALUE: u32 = 17003;
/// CampaignCIFEntryAreaList.
pub const CAMPAIGN_CIF_ENTRY_AREA_LIST: u32 = 17100;
/// CampaignCIFEntryArea.
pub const CAMPAIGN_CIF_ENTRY_AREA: u32 = 17101;
/// CampaignCIFEntryPosition.
pub const CAMPAIGN_CIF_ENTRY_POSITION: u32 = 17102;
/// CampaignCIFEntryOrientation.
pub const CAMPAIGN_CIF_ENTRY_ORIENTATION: u32 = 17103;
