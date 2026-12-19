//! Core object, item, campaign, area, placeable, trigger, store, and party save labels (IDs 1..=16299).
//! Written by tools/save_labels.py from DAOLib daa5266c (124 labels); do not edit.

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
