//! Script commands 200–399.

/// Script command 200, GetThreatEnemy.
pub const GET_THREAT_ENEMY: u16 = 200;
/// Script command 201, GetThreatTableSize.
pub const GET_THREAT_TABLE_SIZE: u16 = 201;
/// Script command 202, ClearThreatTable.
pub const CLEAR_THREAT_TABLE: u16 = 202;
/// Script command 203, ClearEnemyThreat.
pub const CLEAR_ENEMY_THREAT: u16 = 203;
/// Script command 204, UpdateThreatTable.
pub const UPDATE_THREAT_TABLE: u16 = 204;
/// Script command 205, GetCreaturesInMeleeRing.
pub const GET_CREATURES_IN_MELEE_RING: u16 = 205;
/// Script command 206, IsObjectValid.
pub const IS_OBJECT_VALID: u16 = 206;
/// Script command 207, GetObjectType.
pub const GET_OBJECT_TYPE: u16 = 207;
/// Script command 208, GetResRef.
pub const GET_RES_REF: u16 = 208;
/// Script command 209, GetTag.
pub const GET_TAG: u16 = 209;
/// Script command 210, SetTag.
pub const SET_TAG: u16 = 210;
/// Script command 211, GetObjectByTag.
pub const GET_OBJECT_BY_TAG: u16 = 211;
/// Script command 212, CreateItemOnObject.
pub const CREATE_ITEM_ON_OBJECT: u16 = 212;
/// Script command 213, CreatePool.
pub const CREATE_POOL: u16 = 213;
/// Script command 214, DestroyObject.
pub const DESTROY_OBJECT: u16 = 214;
/// Script command 215, IsDestroyable.
pub const IS_DESTROYABLE: u16 = 215;
/// Script command 216, SetDestroyable.
pub const SET_DESTROYABLE: u16 = 216;
/// Script command 217, IsPlot.
pub const IS_PLOT: u16 = 217;
/// Script command 218, SetPlot.
pub const SET_PLOT: u16 = 218;
/// Script command 219, IsImmortal.
pub const IS_IMMORTAL: u16 = 219;
/// Script command 220, Engine_SetImmortal.
pub const ENGINE_SET_IMMORTAL: u16 = 220;
/// Script command 221, GetAILevel.
pub const GET_AI_LEVEL: u16 = 221;
/// Script command 222, SetAILevel.
pub const SET_AI_LEVEL: u16 = 222;
/// Script command 223, GetArea.
pub const GET_AREA: u16 = 223;
/// Script command 224, GetModule.
pub const GET_MODULE: u16 = 224;
/// Script command 233, GetHealth.
pub const GET_HEALTH: u16 = 233;
/// Script command 234, SetPlaceableHealth.
pub const SET_PLACEABLE_HEALTH: u16 = 234;
/// Script command 235, Deprecated_GetMaxHealth.
pub const DEPRECATED_GET_MAX_HEALTH: u16 = 235;
/// Script command 236, SetMaxHealth.
pub const SET_MAX_HEALTH: u16 = 236;
/// Script command 237, IsDead.
pub const IS_DEAD: u16 = 237;
/// Script command 238, GetCreatureStamina.
pub const GET_CREATURE_STAMINA: u16 = 238;
/// Script command 239, SetCreatureStamina.
pub const SET_CREATURE_STAMINA: u16 = 239;
/// Script command 240, GetCreatureMaxStamina.
pub const GET_CREATURE_MAX_STAMINA: u16 = 240;
/// Script command 241, SetCreatureMaxStamina.
pub const SET_CREATURE_MAX_STAMINA: u16 = 241;
/// Script command 242, GetCreatureMana.
pub const GET_CREATURE_MANA: u16 = 242;
/// Script command 243, SetCreatureMana.
pub const SET_CREATURE_MANA: u16 = 243;
/// Script command 244, GetCreatureMaxMana.
pub const GET_CREATURE_MAX_MANA: u16 = 244;
/// Script command 245, SetCreatureMaxMana.
pub const SET_CREATURE_MAX_MANA: u16 = 245;
/// Script command 246, CommandDeathBlow.
pub const COMMAND_DEATH_BLOW: u16 = 246;
/// Script command 248, GetCreatureAttribute.
pub const GET_CREATURE_ATTRIBUTE: u16 = 248;
/// Script command 252, HasAbility.
pub const HAS_ABILITY: u16 = 252;
/// Script command 253, AddAbility.
pub const ADD_ABILITY: u16 = 253;
/// Script command 254, RemoveAbility.
pub const REMOVE_ABILITY: u16 = 254;
/// Script command 263, GetCreatureGender.
pub const GET_CREATURE_GENDER: u16 = 263;
/// Script command 264, SetCreatureGender.
pub const SET_CREATURE_GENDER: u16 = 264;
/// Script command 269, GetCreatureRacialType.
pub const GET_CREATURE_RACIAL_TYPE: u16 = 269;
/// Script command 270, SetCreatureRacialType.
pub const SET_CREATURE_RACIAL_TYPE: u16 = 270;
/// Script command 273, SwitchWeaponSet.
pub const SWITCH_WEAPON_SET: u16 = 273;
/// Script command 275, GetName.
pub const GET_NAME: u16 = 275;
/// Script command 276, SetName.
pub const SET_NAME: u16 = 276;
/// Script command 286, GetPlaceableState.
pub const GET_PLACEABLE_STATE: u16 = 286;
/// Script command 287, SetPlaceableState.
pub const SET_PLACEABLE_STATE: u16 = 287;
/// Script command 291, GetItemValue.
pub const GET_ITEM_VALUE: u16 = 291;
/// Script command 295, IsItemDroppable.
pub const IS_ITEM_DROPPABLE: u16 = 295;
/// Script command 296, SetItemDroppable.
pub const SET_ITEM_DROPPABLE: u16 = 296;
/// Script command 299, GetMaxItemStackSize.
pub const GET_MAX_ITEM_STACK_SIZE: u16 = 299;
/// Script command 300, GetItemStackSize.
pub const GET_ITEM_STACK_SIZE: u16 = 300;
/// Script command 301, SetItemStackSize.
pub const SET_ITEM_STACK_SIZE: u16 = 301;
/// Script command 303, AddItemProperty.
pub const ADD_ITEM_PROPERTY: u16 = 303;
/// Script command 304, RemoveItemProperty.
pub const REMOVE_ITEM_PROPERTY: u16 = 304;
/// Script command 305, GetItemStat.
pub const GET_ITEM_STAT: u16 = 305;
/// Script command 306, CreateObject.
pub const CREATE_OBJECT: u16 = 306;
/// Script command 307, SetLocName.
pub const SET_LOC_NAME: u16 = 307;
/// Script command 308, GetCurrentScriptResource.
pub const GET_CURRENT_SCRIPT_RESOURCE: u16 = 308;
/// Script command 309, OpenFadeMap.
pub const OPEN_FADE_MAP: u16 = 309;
/// Script command 310, ShowTutorial.
pub const SHOW_TUTORIAL: u16 = 310;
/// Script command 311, SetPartyPickerGUIStatus.
pub const SET_PARTY_PICKER_GUI_STATUS: u16 = 311;
/// Script command 312, GetPartyPickerGUIStatus.
pub const GET_PARTY_PICKER_GUI_STATUS: u16 = 312;
/// Script command 313, GetStoreMarkDown.
pub const GET_STORE_MARK_DOWN: u16 = 313;
/// Script command 314, SetStoreMarkDown.
pub const SET_STORE_MARK_DOWN: u16 = 314;
/// Script command 315, GetCreatureTreasureCategory.
pub const GET_CREATURE_TREASURE_CATEGORY: u16 = 315;
/// Script command 316, GetItemProperties.
pub const GET_ITEM_PROPERTIES: u16 = 316;
/// Script command 317, GetPackage.
pub const GET_PACKAGE: u16 = 317;
/// Script command 318, GetPackageAI.
pub const GET_PACKAGE_AI: u16 = 318;
/// Script command 319, SetTacticEntry.
pub const SET_TACTIC_ENTRY: u16 = 319;
/// Script command 320, CharGen_ClearAbilityList.
pub const CHAR_GEN_CLEAR_ABILITY_LIST: u16 = 320;
/// Script command 321, SetDeathHint.
pub const SET_DEATH_HINT: u16 = 321;
/// Script command 322, SetLoadHint.
pub const SET_LOAD_HINT: u16 = 322;
/// Script command 323, ShowPopup.
pub const SHOW_POPUP: u16 = 323;
/// Script command 324, AdjustFollowerApproval.
pub const ADJUST_FOLLOWER_APPROVAL: u16 = 324;
/// Script command 325, SetClassRank.
pub const SET_CLASS_RANK: u16 = 325;
/// Script command 326, HasDeathEffect.
pub const HAS_DEATH_EFFECT: u16 = 326;
/// Script command 327, CommandTurn.
pub const COMMAND_TURN: u16 = 327;
/// Script command 328, SetQuickslotBar.
pub const SET_QUICKSLOT_BAR: u16 = 328;
/// Script command 329, LockQuickslotBar.
pub const LOCK_QUICKSLOT_BAR: u16 = 329;
/// Script command 330, GetQuickslot.
pub const GET_QUICKSLOT: u16 = 330;
/// Script command 331, GetDebugHelpersEnabled.
pub const GET_DEBUG_HELPERS_ENABLED: u16 = 331;
/// Script command 332, RevealCurrentMap.
pub const REVEAL_CURRENT_MAP: u16 = 332;
/// Script command 333, ClearCreatureProperties.
pub const CLEAR_CREATURE_PROPERTIES: u16 = 333;
/// Script command 334, GetAOEFlags.
pub const GET_AOE_FLAGS: u16 = 334;
/// Script command 335, SetAOEFlags.
pub const SET_AOE_FLAGS: u16 = 335;
/// Script command 336, IsInAOE.
pub const IS_IN_AOE: u16 = 336;
/// Script command 337, GetCreaturesInAOE.
pub const GET_CREATURES_IN_AOE: u16 = 337;
/// Script command 338, DEBUG_SendRawInputEvent.
pub const DEBUG_SEND_RAW_INPUT_EVENT: u16 = 338;
/// Script command 339, DEBUG_SetCursorPosition.
pub const DEBUG_SET_CURSOR_POSITION: u16 = 339;
/// Script command 340, LoadItemsFromTemplate.
pub const LOAD_ITEMS_FROM_TEMPLATE: u16 = 340;
/// Script command 341, GetAutoLevelFollowers.
pub const GET_AUTO_LEVEL_FOLLOWERS: u16 = 341;
/// Script command 342, InitHeartbeat.
pub const INIT_HEARTBEAT: u16 = 342;
/// Script command 343, EndHeartbeat.
pub const END_HEARTBEAT: u16 = 343;
/// Script command 344, DialogIsAmbient.
pub const DIALOG_IS_AMBIENT: u16 = 344;
/// Script command 345, StorePartyInventory.
pub const STORE_PARTY_INVENTORY: u16 = 345;
/// Script command 346, StoreFollowerInventory.
pub const STORE_FOLLOWER_INVENTORY: u16 = 346;
/// Script command 347, RestorePartyInventory.
pub const RESTORE_PARTY_INVENTORY: u16 = 347;
/// Script command 348, RestoreFollowerInventory.
pub const RESTORE_FOLLOWER_INVENTORY: u16 = 348;
/// Script command 349, MoveItem.
pub const MOVE_ITEM: u16 = 349;
/// Script command 350, MoveAllItems.
pub const MOVE_ALL_ITEMS: u16 = 350;
/// Script command 351, AddNonPartyFollower.
pub const ADD_NON_PARTY_FOLLOWER: u16 = 351;
/// Script command 352, RemoveNonPartyFollower.
pub const REMOVE_NON_PARTY_FOLLOWER: u16 = 352;
/// Script command 353, SetAttackDuration.
pub const SET_ATTACK_DURATION: u16 = 353;
/// Script command 354, GetWeaponStyle.
pub const GET_WEAPON_STYLE: u16 = 354;
/// Script command 355, ShowCraftingGUI.
pub const SHOW_CRAFTING_GUI: u16 = 355;
/// Script command 356, GetPlaceablePopupText.
pub const GET_PLACEABLE_POPUP_TEXT: u16 = 356;
/// Script command 357, LinkAreaMiniMaps.
pub const LINK_AREA_MINI_MAPS: u16 = 357;
/// Script command 358, GetItemEquipSlot.
pub const GET_ITEM_EQUIP_SLOT: u16 = 358;
/// Script command 359, SignalDamage.
pub const SIGNAL_DAMAGE: u16 = 359;
/// Script command 360, UT_GetNearestObjectByTag.
pub const UT_GET_NEAREST_OBJECT_BY_TAG: u16 = 360;
/// Script command 361, SetLoadImage.
pub const SET_LOAD_IMAGE: u16 = 361;
/// Script command 362, ShowStartMenu.
pub const SHOW_START_MENU: u16 = 362;
/// Script command 363, IsHumanoid.
pub const IS_HUMANOID: u16 = 363;
/// Script command 364, ShowAsAllyOnMap.
pub const SHOW_AS_ALLY_ON_MAP: u16 = 364;
/// Script command 365, GetTacticPresetID.
pub const GET_TACTIC_PRESET_ID: u16 = 365;
/// Script command 366, SetTacticPresetID.
pub const SET_TACTIC_PRESET_ID: u16 = 366;
/// Script command 367, AddTacticPresetID.
pub const ADD_TACTIC_PRESET_ID: u16 = 367;
/// Script command 368, GetItemUnique.
pub const GET_ITEM_UNIQUE: u16 = 368;
/// Script command 369, GetItemMaterialProgression.
pub const GET_ITEM_MATERIAL_PROGRESSION: u16 = 369;
/// Script command 370, FireHomingProjectile.
pub const FIRE_HOMING_PROJECTILE: u16 = 370;
/// Script command 371, SetProjectileImpactEvent.
pub const SET_PROJECTILE_IMPACT_EVENT: u16 = 371;
/// Script command 372, GetTacticTargetObject.
pub const GET_TACTIC_TARGET_OBJECT: u16 = 372;
/// Script command 373, GetTacticConditionObject.
pub const GET_TACTIC_CONDITION_OBJECT: u16 = 373;
/// Script command 374, GetTacticCommandItemTag.
pub const GET_TACTIC_COMMAND_ITEM_TAG: u16 = 374;
/// Script command 375, SetItemIrremovable.
pub const SET_ITEM_IRREMOVABLE: u16 = 375;
/// Script command 376, IsItemIrremovable.
pub const IS_ITEM_IRREMOVABLE: u16 = 376;
/// Script command 377, SetItemIndestructible.
pub const SET_ITEM_INDESTRUCTIBLE: u16 = 377;
/// Script command 378, IsItemIndestructible.
pub const IS_ITEM_INDESTRUCTIBLE: u16 = 378;
/// Script command 379, RemoveItemsByTag.
pub const REMOVE_ITEMS_BY_TAG: u16 = 379;
/// Script command 380, CountItemsByTag.
pub const COUNT_ITEMS_BY_TAG: u16 = 380;
/// Script command 381, GetPlotSummary.
pub const GET_PLOT_SUMMARY: u16 = 381;
/// Script command 382, SetFollowerApprovalEnabled.
pub const SET_FOLLOWER_APPROVAL_ENABLED: u16 = 382;
/// Script command 383, ECSplitString.
pub const EC_SPLIT_STRING: u16 = 383;
/// Script command 384, GetAutoLevelUp.
pub const GET_AUTO_LEVEL_UP: u16 = 384;
/// Script command 385, SetAutoLevelUp.
pub const SET_AUTO_LEVEL_UP: u16 = 385;
/// Script command 386, ScaleEquippedItems.
pub const SCALE_EQUIPPED_ITEMS: u16 = 386;
/// Script command 387, ClosePrimaryWorldMap.
pub const CLOSE_PRIMARY_WORLD_MAP: u16 = 387;
/// Script command 388, IsMoving.
pub const IS_MOVING: u16 = 388;
/// Script command 389, GetAbilitiesDueToAOEs.
pub const GET_ABILITIES_DUE_TO_AOES: u16 = 389;
/// Script command 390, PreloadCharGen.
pub const PRELOAD_CHAR_GEN: u16 = 390;
/// Script command 391, SetCanChangeEquipment.
pub const SET_CAN_CHANGE_EQUIPMENT: u16 = 391;
/// Script command 392, EquipItem.
pub const EQUIP_ITEM: u16 = 392;
/// Script command 393, UnequipItem.
pub const UNEQUIP_ITEM: u16 = 393;
/// Script command 394, SetAimLoopDuration.
pub const SET_AIM_LOOP_DURATION: u16 = 394;
/// Script command 395, GetPartyPoolList.
pub const GET_PARTY_POOL_LIST: u16 = 395;
/// Script command 396, AddToParty, registered by the exe, not in script.ldf.
pub const ADD_TO_PARTY: u16 = 396;
/// Script command 397, RemoveFromParty, registered by the exe, not in script.ldf.
pub const REMOVE_FROM_PARTY: u16 = 397;
/// Script command 398, GetPartySize, registered by the exe, not in script.ldf.
pub const GET_PARTY_SIZE: u16 = 398;
/// Script command 399, GetFollowerState.
pub const GET_FOLLOWER_STATE: u16 = 399;
