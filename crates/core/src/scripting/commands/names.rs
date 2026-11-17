//! The script commands by number, named as the game's script.ldf names them (its function table).
//!
//! Generated: `cargo run -p paragon-data --example command_names` writes this file; do not edit it. A name is the
//! ldf's, CamelCase turned to SCREAMING_SNAKE; where two commands come to one name, each has its number appended.
//! A command number in code is one of these, never a bare number.

/// Script command 0, PrintInteger.
pub const PRINT_INTEGER: u16 = 0;
/// Script command 1, PrintFloat.
pub const PRINT_FLOAT: u16 = 1;
/// Script command 2, PrintString.
pub const PRINT_STRING: u16 = 2;
/// Script command 3, PrintObject.
pub const PRINT_OBJECT: u16 = 3;
/// Script command 4, PrintVector.
pub const PRINT_VECTOR: u16 = 4;
/// Script command 5, PrintToLog.
pub const PRINT_TO_LOG: u16 = 5;
/// Script command 8, Deprecated_ExecuteScript.
pub const DEPRECATED_EXECUTE_SCRIPT: u16 = 8;
/// Script command 9, GetM2DAString.
pub const GET_M2DA_STRING: u16 = 9;
/// Script command 11, GetM2DARows.
pub const GET_M2DA_ROWS: u16 = 11;
/// Script command 12, GetM2DAColumns.
pub const GET_M2DA_COLUMNS: u16 = 12;
/// Script command 13, GetM2DAResource.
pub const GET_M2DA_RESOURCE: u16 = 13;
/// Script command 14, GetTlkTableString.
pub const GET_TLK_TABLE_STRING: u16 = 14;
/// Script command 15, GetGameDifficulty.
pub const GET_GAME_DIFFICULTY: u16 = 15;
/// Script command 16, DebugSpawnScriptDebugger.
pub const DEBUG_SPAWN_SCRIPT_DEBUGGER: u16 = 16;
/// Script command 17, GetFacing.
pub const GET_FACING: u16 = 17;
/// Script command 18, SetFacing.
pub const SET_FACING: u16 = 18;
/// Script command 19, Effect.
pub const EFFECT: u16 = 19;
/// Script command 20, GetPreviousCommand.
pub const GET_PREVIOUS_COMMAND: u16 = 20;
/// Script command 21, GetPosition.
pub const GET_POSITION: u16 = 21;
/// Script command 22, SetPosition.
pub const SET_POSITION: u16 = 22;
/// Script command 23, SetFacingPosition.
pub const SET_FACING_POSITION: u16 = 23;
/// Script command 24, SetFacingObject.
pub const SET_FACING_OBJECT: u16 = 24;
/// Script command 25, Random.
pub const RANDOM: u16 = 25;
/// Script command 26, abs.
pub const ABS: u16 = 26;
/// Script command 27, fabs.
pub const FABS: u16 = 27;
/// Script command 28, cos.
pub const COS: u16 = 28;
/// Script command 29, sin.
pub const SIN: u16 = 29;
/// Script command 30, tan.
pub const TAN: u16 = 30;
/// Script command 31, acos.
pub const ACOS: u16 = 31;
/// Script command 32, asin.
pub const ASIN: u16 = 32;
/// Script command 33, atan.
pub const ATAN: u16 = 33;
/// Script command 34, log.
pub const LOG: u16 = 34;
/// Script command 35, pow.
pub const POW: u16 = 35;
/// Script command 36, sqrt.
pub const SQRT: u16 = 36;
/// Script command 37, GetDistanceBetween.
pub const GET_DISTANCE_BETWEEN: u16 = 37;
/// Script command 38, GetDistanceBetweenLocations.
pub const GET_DISTANCE_BETWEEN_LOCATIONS: u16 = 38;
/// Script command 39, IsInTrigger.
pub const IS_IN_TRIGGER: u16 = 39;
/// Script command 40, IsVectorEmpty.
pub const IS_VECTOR_EMPTY: u16 = 40;
/// Script command 41, Vector.
pub const VECTOR: u16 = 41;
/// Script command 42, GetVectorMagnitude.
pub const GET_VECTOR_MAGNITUDE: u16 = 42;
/// Script command 43, GetVectorNormalize.
pub const GET_VECTOR_NORMALIZE: u16 = 43;
/// Script command 44, AngleToVector.
pub const ANGLE_TO_VECTOR: u16 = 44;
/// Script command 45, VectorToAngle.
pub const VECTOR_TO_ANGLE: u16 = 45;
/// Script command 46, CheckLineOfSightObject.
pub const CHECK_LINE_OF_SIGHT_OBJECT: u16 = 46;
/// Script command 47, CheckLineOfSightVector.
pub const CHECK_LINE_OF_SIGHT_VECTOR: u16 = 47;
/// Script command 48, IntToFloat.
pub const INT_TO_FLOAT: u16 = 48;
/// Script command 49, FloatToInt.
pub const FLOAT_TO_INT: u16 = 49;
/// Script command 50, IntToString.
pub const INT_TO_STRING: u16 = 50;
/// Script command 51, StringToInt.
pub const STRING_TO_INT: u16 = 51;
/// Script command 52, FloatToString.
pub const FLOAT_TO_STRING: u16 = 52;
/// Script command 53, StringToFloat.
pub const STRING_TO_FLOAT: u16 = 53;
/// Script command 54, ObjectToString.
pub const OBJECT_TO_STRING: u16 = 54;
/// Script command 55, VectorToString.
pub const VECTOR_TO_STRING: u16 = 55;
/// Script command 56, StringToVector.
pub const STRING_TO_VECTOR: u16 = 56;
/// Script command 57, IntToHexString.
pub const INT_TO_HEX_STRING: u16 = 57;
/// Script command 58, HexStringToInt.
pub const HEX_STRING_TO_INT: u16 = 58;
/// Script command 59, CharToInt.
pub const CHAR_TO_INT: u16 = 59;
/// Script command 60, IntToChar.
pub const INT_TO_CHAR: u16 = 60;
/// Script command 61, FeetToMeters.
pub const FEET_TO_METERS: u16 = 61;
/// Script command 62, YardsToMeters.
pub const YARDS_TO_METERS: u16 = 62;
/// Script command 63, GetLocalInt.
pub const GET_LOCAL_INT: u16 = 63;
/// Script command 64, SetLocalInt.
pub const SET_LOCAL_INT: u16 = 64;
/// Script command 66, GetLocalFloat.
pub const GET_LOCAL_FLOAT: u16 = 66;
/// Script command 67, SetLocalFloat.
pub const SET_LOCAL_FLOAT: u16 = 67;
/// Script command 69, GetLocalString.
pub const GET_LOCAL_STRING: u16 = 69;
/// Script command 70, SetLocalString.
pub const SET_LOCAL_STRING: u16 = 70;
/// Script command 72, GetLocalObject.
pub const GET_LOCAL_OBJECT: u16 = 72;
/// Script command 73, SetLocalObject.
pub const SET_LOCAL_OBJECT: u16 = 73;
/// Script command 75, GetLocalLocation.
pub const GET_LOCAL_LOCATION: u16 = 75;
/// Script command 76, SetLocalLocation.
pub const SET_LOCAL_LOCATION: u16 = 76;
/// Script command 78, GetLocalPlayer.
pub const GET_LOCAL_PLAYER: u16 = 78;
/// Script command 79, SetLocalPlayer.
pub const SET_LOCAL_PLAYER: u16 = 79;
/// Script command 81, DEBUG_PrintToScreen.
pub const DEBUG_PRINT_TO_SCREEN: u16 = 81;
/// Script command 82, PrintToLogWindow.
pub const PRINT_TO_LOG_WINDOW: u16 = 82;
/// Script command 83, GetParty.
pub const GET_PARTY: u16 = 83;
/// Script command 84, GetLocalEvent.
pub const GET_LOCAL_EVENT: u16 = 84;
/// Script command 85, SetLocalEvent.
pub const SET_LOCAL_EVENT: u16 = 85;
/// Script command 87, GetLocalCommand.
pub const GET_LOCAL_COMMAND: u16 = 87;
/// Script command 88, SetLocalCommand.
pub const SET_LOCAL_COMMAND: u16 = 88;
/// Script command 90, GetLocalEffect.
pub const GET_LOCAL_EFFECT: u16 = 90;
/// Script command 91, SetLocalEffect.
pub const SET_LOCAL_EFFECT: u16 = 91;
/// Script command 93, GetLocalItemProperty.
pub const GET_LOCAL_ITEM_PROPERTY: u16 = 93;
/// Script command 94, SetLocalItemProperty.
pub const SET_LOCAL_ITEM_PROPERTY: u16 = 94;
/// Script command 96, GetStringLength.
pub const GET_STRING_LENGTH: u16 = 96;
/// Script command 97, StringUpperCase.
pub const STRING_UPPER_CASE: u16 = 97;
/// Script command 98, StringLowerCase.
pub const STRING_LOWER_CASE: u16 = 98;
/// Script command 99, StringRight.
pub const STRING_RIGHT: u16 = 99;
/// Script command 100, StringLeft.
pub const STRING_LEFT: u16 = 100;
/// Script command 101, InsertString.
pub const INSERT_STRING: u16 = 101;
/// Script command 102, SubString.
pub const SUB_STRING: u16 = 102;
/// Script command 103, FindSubString.
pub const FIND_SUB_STRING: u16 = 103;
/// Script command 104, IsStringEmpty.
pub const IS_STRING_EMPTY: u16 = 104;
/// Script command 105, SignalEvent.
pub const SIGNAL_EVENT: u16 = 105;
/// Script command 106, Event.
pub const EVENT: u16 = 106;
/// Script command 107, IsEventValid.
pub const IS_EVENT_VALID: u16 = 107;
/// Script command 108, GetCurrentEvent.
pub const GET_CURRENT_EVENT: u16 = 108;
/// Script command 109, GetEventCreator.
pub const GET_EVENT_CREATOR: u16 = 109;
/// Script command 110, SetEventCreator.
pub const SET_EVENT_CREATOR: u16 = 110;
/// Script command 111, GetEventType.
pub const GET_EVENT_TYPE: u16 = 111;
/// Script command 112, SetEventType.
pub const SET_EVENT_TYPE: u16 = 112;
/// Script command 113, GetEventInteger.
pub const GET_EVENT_INTEGER: u16 = 113;
/// Script command 114, SetEventInteger.
pub const SET_EVENT_INTEGER: u16 = 114;
/// Script command 115, GetEventFloat.
pub const GET_EVENT_FLOAT: u16 = 115;
/// Script command 116, SetEventFloat.
pub const SET_EVENT_FLOAT: u16 = 116;
/// Script command 117, GetEventObject.
pub const GET_EVENT_OBJECT: u16 = 117;
/// Script command 118, SetEventObject.
pub const SET_EVENT_OBJECT: u16 = 118;
/// Script command 119, GetEventString.
pub const GET_EVENT_STRING: u16 = 119;
/// Script command 120, SetEventString.
pub const SET_EVENT_STRING: u16 = 120;
/// Script command 121, HandleEvent.
pub const HANDLE_EVENT: u16 = 121;
/// Script command 122, SetEventScript.
pub const SET_EVENT_SCRIPT: u16 = 122;
/// Script command 123, EnablevEvent.
pub const ENABLEV_EVENT: u16 = 123;
/// Script command 124, RegisterEventListener.
pub const REGISTER_EVENT_LISTENER: u16 = 124;
/// Script command 125, UnregisterEventListener.
pub const UNREGISTER_EVENT_LISTENER: u16 = 125;
/// Script command 126, GetEventTarget.
pub const GET_EVENT_TARGET: u16 = 126;
/// Script command 127, GetNearestObjectByHostility.
pub const GET_NEAREST_OBJECT_BY_HOSTILITY: u16 = 127;
/// Script command 128, DelayEvent.
pub const DELAY_EVENT: u16 = 128;
/// Script command 129, IsFollower.
pub const IS_FOLLOWER: u16 = 129;
/// Script command 130, PrintToLogAndFlush.
pub const PRINT_TO_LOG_AND_FLUSH: u16 = 130;
/// Script command 131, GetEventLocation.
pub const GET_EVENT_LOCATION: u16 = 131;
/// Script command 132, SetEventLocation.
pub const SET_EVENT_LOCATION: u16 = 132;
/// Script command 133, HandleEvent_String.
pub const HANDLE_EVENT_STRING: u16 = 133;
/// Script command 134, GetItemAttackRating.
pub const GET_ITEM_ATTACK_RATING: u16 = 134;
/// Script command 135, GetBaseItemType.
pub const GET_BASE_ITEM_TYPE: u16 = 135;
/// Script command 136, GetItemMaterialType.
pub const GET_ITEM_MATERIAL_TYPE: u16 = 136;
/// Script command 137, SetItemMaterialType.
pub const SET_ITEM_MATERIAL_TYPE: u16 = 137;
/// Script command 138, GetM2DAFloat.
pub const GET_M2DA_FLOAT: u16 = 138;
/// Script command 139, RemoveEffectsByCreator.
pub const REMOVE_EFFECTS_BY_CREATOR: u16 = 139;
/// Script command 140, SetObjectActive.
pub const SET_OBJECT_ACTIVE: u16 = 140;
/// Script command 141, GetObjectActive.
pub const GET_OBJECT_ACTIVE: u16 = 141;
/// Script command 143, LogTrace.
pub const LOG_TRACE: u16 = 143;
/// Script command 144, SetFollowerSubState.
pub const SET_FOLLOWER_SUB_STATE: u16 = 144;
/// Script command 145, GetCurrentScriptName.
pub const GET_CURRENT_SCRIPT_NAME: u16 = 145;
/// Script command 146, IsFollowerLocked.
pub const IS_FOLLOWER_LOCKED: u16 = 146;
/// Script command 147, SetFollowerLocked.
pub const SET_FOLLOWER_LOCKED: u16 = 147;
/// Script command 148, Engine_ApplyEffectOnParty.
pub const ENGINE_APPLY_EFFECT_ON_PARTY: u16 = 148;
/// Script command 149, ToString.
pub const TO_STRING: u16 = 149;
/// Script command 150, GetAppearanceType.
pub const GET_APPEARANCE_TYPE: u16 = 150;
/// Script command 151, SetPlaceableActionResult.
pub const SET_PLACEABLE_ACTION_RESULT: u16 = 151;
/// Script command 152, GetPlaceableAction.
pub const GET_PLACEABLE_ACTION: u16 = 152;
/// Script command 153, GetPlaceableBaseType.
pub const GET_PLACEABLE_BASE_TYPE: u16 = 153;
/// Script command 154, GetPlaceableAutoRemoveKey.
pub const GET_PLACEABLE_AUTO_REMOVE_KEY: u16 = 154;
/// Script command 155, GetPlaceableKeyRequired.
pub const GET_PLACEABLE_KEY_REQUIRED: u16 = 155;
/// Script command 156, GetPlaceableKeyTag.
pub const GET_PLACEABLE_KEY_TAG: u16 = 156;
/// Script command 157, GetPlaceablePickLockLevel.
pub const GET_PLACEABLE_PICK_LOCK_LEVEL: u16 = 157;
/// Script command 158, CommandSheatheWeapons.
pub const COMMAND_SHEATHE_WEAPONS: u16 = 158;
/// Script command 159, CommandUnsheatheWeapons.
pub const COMMAND_UNSHEATHE_WEAPONS: u16 = 159;
/// Script command 160, GetWeaponsUnsheathedStatus.
pub const GET_WEAPONS_UNSHEATHED_STATUS: u16 = 160;
/// Script command 161, GetAngleBetweenObjects.
pub const GET_ANGLE_BETWEEN_OBJECTS: u16 = 161;
/// Script command 162, CommandSwitchWeaponSet.
pub const COMMAND_SWITCH_WEAPON_SET: u16 = 162;
/// Script command 164, IsPerceivingHostiles.
pub const IS_PERCEIVING_HOSTILES: u16 = 164;
/// Script command 165, IsPartyPerceivingHostiles.
pub const IS_PARTY_PERCEIVING_HOSTILES: u16 = 165;
/// Script command 166, TriggerPerception.
pub const TRIGGER_PERCEPTION: u16 = 166;
/// Script command 167, GetActiveWeaponSet.
pub const GET_ACTIVE_WEAPON_SET: u16 = 167;
/// Script command 168, GetMainControlled.
pub const GET_MAIN_CONTROLLED: u16 = 168;
/// Script command 169, GetPerceivedCreatureList.
pub const GET_PERCEIVED_CREATURE_LIST: u16 = 169;
/// Script command 170, IsPerceiving.
pub const IS_PERCEIVING: u16 = 170;
/// Script command 171, GetItemHeraldry.
pub const GET_ITEM_HERALDRY: u16 = 171;
/// Script command 172, SetItemHeraldry.
pub const SET_ITEM_HERALDRY: u16 = 172;
/// Script command 173, PlayMovie.
pub const PLAY_MOVIE: u16 = 173;
/// Script command 174, SendToRunDatabase.
pub const SEND_TO_RUN_DATABASE: u16 = 174;
/// Script command 175, SendGameEventRunDatabase.
pub const SEND_GAME_EVENT_RUN_DATABASE: u16 = 175;
/// Script command 176, GetLowResTimer.
pub const GET_LOW_RES_TIMER: u16 = 176;
/// Script command 177, GetHasEffects.
pub const GET_HAS_EFFECTS: u16 = 177;
/// Script command 178, SetAppearanceType.
pub const SET_APPEARANCE_TYPE: u16 = 178;
/// Script command 179, GetStringByStringId.
pub const GET_STRING_BY_STRING_ID: u16 = 179;
/// Script command 180, GetItemsInInventory.
pub const GET_ITEMS_IN_INVENTORY: u16 = 180;
/// Script command 181, GetPlotFlagRewardId.
pub const GET_PLOT_FLAG_REWARD_ID: u16 = 181;
/// Script command 182, SetSoundSet.
pub const SET_SOUND_SET: u16 = 182;
/// Script command 183, GetCreatureRank.
pub const GET_CREATURE_RANK: u16 = 183;
/// Script command 184, GetCanDiePermanently.
pub const GET_CAN_DIE_PERMANENTLY: u16 = 184;
/// Script command 185, EnableWeaponTrail.
pub const ENABLE_WEAPON_TRAIL: u16 = 185;
/// Script command 186, GetVisualEffectLocation.
pub const GET_VISUAL_EFFECT_LOCATION: u16 = 186;
/// Script command 187, SetObjectAlwaysVisible.
pub const SET_OBJECT_ALWAYS_VISIBLE: u16 = 187;
/// Script command 188, ToggleGamePause.
pub const TOGGLE_GAME_PAUSE: u16 = 188;
/// Script command 189, GetAutoPauseCombatStatus.
pub const GET_AUTO_PAUSE_COMBAT_STATUS: u16 = 189;
/// Script command 190, GetItemAbilityId.
pub const GET_ITEM_ABILITY_ID: u16 = 190;
/// Script command 191, SetItemAbilityId.
pub const SET_ITEM_ABILITY_ID: u16 = 191;
/// Script command 192, GetEffectsFlags.
pub const GET_EFFECTS_FLAGS: u16 = 192;
/// Script command 193, FireProjectile.
pub const FIRE_PROJECTILE: u16 = 193;
/// Script command 194, SetCooldown.
pub const SET_COOLDOWN: u16 = 194;
/// Script command 195, GetRemainingCooldown.
pub const GET_REMAINING_COOLDOWN: u16 = 195;
/// Script command 196, PlayAdditiveAnimation.
pub const PLAY_ADDITIVE_ANIMATION: u16 = 196;
/// Script command 197, FilterObjectsInShape.
pub const FILTER_OBJECTS_IN_SHAPE: u16 = 197;
/// Script command 198, GetThreatValueByObjectID.
pub const GET_THREAT_VALUE_BY_OBJECT_ID: u16 = 198;
/// Script command 199, GetThreatValueByIndex.
pub const GET_THREAT_VALUE_BY_INDEX: u16 = 199;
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
/// Script command 400, GetFollowerSubState.
pub const GET_FOLLOWER_SUB_STATE: u16 = 400;
/// Script command 401, GetItemInEquipSlot.
pub const GET_ITEM_IN_EQUIP_SLOT: u16 = 401;
/// Script command 403, RemoveItem.
pub const REMOVE_ITEM: u16 = 403;
/// Script command 404, GetMaxInventorySize.
pub const GET_MAX_INVENTORY_SIZE: u16 = 404;
/// Script command 405, SetMaxInventorySize.
pub const SET_MAX_INVENTORY_SIZE: u16 = 405;
/// Script command 406, AddCreatureMoney.
pub const ADD_CREATURE_MONEY: u16 = 406;
/// Script command 408, GetCreatureMoney.
pub const GET_CREATURE_MONEY: u16 = 408;
/// Script command 409, SetCreatureMoney.
pub const SET_CREATURE_MONEY: u16 = 409;
/// Script command 410, OpenInventory.
pub const OPEN_INVENTORY: u16 = 410;
/// Script command 411, GetTrapDetectionDifficulty.
pub const GET_TRAP_DETECTION_DIFFICULTY: u16 = 411;
/// Script command 413, GetTrapDisarmDifficulty.
pub const GET_TRAP_DISARM_DIFFICULTY: u16 = 413;
/// Script command 416, SetTrapDetected.
pub const SET_TRAP_DETECTED: u16 = 416;
/// Script command 433, GetNearestObject.
pub const GET_NEAREST_OBJECT: u16 = 433;
/// Script command 434, GetNearestObjectToLocation.
pub const GET_NEAREST_OBJECT_TO_LOCATION: u16 = 434;
/// Script command 435, GetNearestObjectByTag.
pub const GET_NEAREST_OBJECT_BY_TAG: u16 = 435;
/// Script command 436, GetNearestObjectByGroup.
pub const GET_NEAREST_OBJECT_BY_GROUP: u16 = 436;
/// Script command 438, GetPCSpeaker.
pub const GET_PC_SPEAKER: u16 = 438;
/// Script command 440, BeginConversation.
pub const BEGIN_CONVERSATION: u16 = 440;
/// Script command 443, GetConversationEntryParameter, registered by the exe, not in script.ldf.
pub const GET_CONVERSATION_ENTRY_PARAMETER: u16 = 443;
/// Script command 444, HasConversation.
pub const HAS_CONVERSATION: u16 = 444;
/// Script command 445, GetClusterCenter.
pub const GET_CLUSTER_CENTER: u16 = 445;
/// Script command 446, ClearPerceptionList.
pub const CLEAR_PERCEPTION_LIST: u16 = 446;
/// Script command 447, OpenStore.
pub const OPEN_STORE: u16 = 447;
/// Script command 448, GetStoreMoney.
pub const GET_STORE_MONEY: u16 = 448;
/// Script command 449, SetStoreMoney.
pub const SET_STORE_MONEY: u16 = 449;
/// Script command 450, GetStoreMaxBuyPrice.
pub const GET_STORE_MAX_BUY_PRICE: u16 = 450;
/// Script command 451, SetStoreMaxBuyPrice.
pub const SET_STORE_MAX_BUY_PRICE: u16 = 451;
/// Script command 452, GetStoreMarkUp.
pub const GET_STORE_MARK_UP: u16 = 452;
/// Script command 453, SetStoreMarkUp.
pub const SET_STORE_MARK_UP: u16 = 453;
/// Script command 454, Location.
pub const LOCATION: u16 = 454;
/// Script command 455, IsLocationValid.
pub const IS_LOCATION_VALID: u16 = 455;
/// Script command 456, IsLocationSafe.
pub const IS_LOCATION_SAFE: u16 = 456;
/// Script command 457, GetLocation.
pub const GET_LOCATION: u16 = 457;
/// Script command 458, SetLocation.
pub const SET_LOCATION: u16 = 458;
/// Script command 459, GetPositionFromLocation.
pub const GET_POSITION_FROM_LOCATION: u16 = 459;
/// Script command 460, SetLocationPosition.
pub const SET_LOCATION_POSITION: u16 = 460;
/// Script command 461, GetAreaFromLocation.
pub const GET_AREA_FROM_LOCATION: u16 = 461;
/// Script command 462, SetLocationArea.
pub const SET_LOCATION_AREA: u16 = 462;
/// Script command 463, GetFacingFromLocation.
pub const GET_FACING_FROM_LOCATION: u16 = 463;
/// Script command 464, GetOrientationFromLocation.
pub const GET_ORIENTATION_FROM_LOCATION: u16 = 464;
/// Script command 465, SetLocationOrientation.
pub const SET_LOCATION_ORIENTATION: u16 = 465;
/// Script command 466, GetGroupHostility.
pub const GET_GROUP_HOSTILITY: u16 = 466;
/// Script command 467, SetGroupHostility.
pub const SET_GROUP_HOSTILITY: u16 = 467;
/// Script command 468, IsObjectHostile.
pub const IS_OBJECT_HOSTILE: u16 = 468;
/// Script command 469, GetGroupId.
pub const GET_GROUP_ID: u16 = 469;
/// Script command 470, SetGroupId.
pub const SET_GROUP_ID: u16 = 470;
/// Script command 471, SetReactionOverride.
pub const SET_REACTION_OVERRIDE: u16 = 471;
/// Script command 477, PlaySound.
pub const PLAY_SOUND: u16 = 477;
/// Script command 478, StopSound.
pub const STOP_SOUND: u16 = 478;
/// Script command 479, PlaySoundSet.
pub const PLAY_SOUND_SET: u16 = 479;
/// Script command 480, PlaySoundObject.
pub const PLAY_SOUND_OBJECT: u16 = 480;
/// Script command 481, StopSoundObject.
pub const STOP_SOUND_OBJECT: u16 = 481;
/// Script command 484, PlayMusic.
pub const PLAY_MUSIC: u16 = 484;
/// Script command 485, StopMusic.
pub const STOP_MUSIC: u16 = 485;
/// Script command 486, SetMusicIntensity.
pub const SET_MUSIC_INTENSITY: u16 = 486;
/// Script command 487, ActivateSoundByTag.
pub const ACTIVATE_SOUND_BY_TAG: u16 = 487;
/// Script command 488, SetMusicVolumeStateByTag.
pub const SET_MUSIC_VOLUME_STATE_BY_TAG: u16 = 488;
/// Script command 500, IsHero.
pub const IS_HERO: u16 = 500;
/// Script command 502, GetHero.
pub const GET_HERO: u16 = 502;
/// Script command 504, GetPartyList.
pub const GET_PARTY_LIST: u16 = 504;
/// Script command 513, DoAutoSave.
pub const DO_AUTO_SAVE: u16 = 513;
/// Script command 522, GetAttackTarget.
pub const GET_ATTACK_TARGET: u16 = 522;
/// Script command 525, SetCombatState.
pub const SET_COMBAT_STATE: u16 = 525;
/// Script command 526, GetCombatState.
pub const GET_COMBAT_STATE: u16 = 526;
/// Script command 529, GetGameMode.
pub const GET_GAME_MODE: u16 = 529;
/// Script command 530, SetGameMode.
pub const SET_GAME_MODE: u16 = 530;
/// Script command 533, AddCommand.
pub const ADD_COMMAND: u16 = 533;
/// Script command 534, RemoveCommandByIndex.
pub const REMOVE_COMMAND_BY_INDEX: u16 = 534;
/// Script command 535, RemoveCommand.
pub const REMOVE_COMMAND: u16 = 535;
/// Script command 536, GetCommandByIndex.
pub const GET_COMMAND_BY_INDEX: u16 = 536;
/// Script command 538, ClearAllCommands.
pub const CLEAR_ALL_COMMANDS: u16 = 538;
/// Script command 539, GetCurrentCommand.
pub const GET_CURRENT_COMMAND: u16 = 539;
/// Script command 540, ClearCurrentCommand.
pub const CLEAR_CURRENT_COMMAND: u16 = 540;
/// Script command 541, GetCommandType.
pub const GET_COMMAND_TYPE: u16 = 541;
/// Script command 544, GetCommandInt.
pub const GET_COMMAND_INT: u16 = 544;
/// Script command 545, SetCommandInt.
pub const SET_COMMAND_INT: u16 = 545;
/// Script command 546, GetCommandFloat.
pub const GET_COMMAND_FLOAT: u16 = 546;
/// Script command 547, SetCommandFloat.
pub const SET_COMMAND_FLOAT: u16 = 547;
/// Script command 550, GetCommandObject.
pub const GET_COMMAND_OBJECT: u16 = 550;
/// Script command 551, SetCommandObject.
pub const SET_COMMAND_OBJECT: u16 = 551;
/// Script command 559, CommandMoveToLocation.
pub const COMMAND_MOVE_TO_LOCATION: u16 = 559;
/// Script command 560, CommandMoveToObject.
pub const COMMAND_MOVE_TO_OBJECT: u16 = 560;
/// Script command 561, CommandMoveAwayFromObject.
pub const COMMAND_MOVE_AWAY_FROM_OBJECT: u16 = 561;
/// Script command 562, CommandEquipItem.
pub const COMMAND_EQUIP_ITEM: u16 = 562;
/// Script command 563, CommandUnequipItem.
pub const COMMAND_UNEQUIP_ITEM: u16 = 563;
/// Script command 566, CommandAttack.
pub const COMMAND_ATTACK: u16 = 566;
/// Script command 569, CommandPlayAnimation.
pub const COMMAND_PLAY_ANIMATION: u16 = 569;
/// Script command 578, CommandWait.
pub const COMMAND_WAIT: u16 = 578;
/// Script command 579, CommandStartConversation.
pub const COMMAND_START_CONVERSATION: u16 = 579;
/// Script command 580, CommandJumpToObject.
pub const COMMAND_JUMP_TO_OBJECT: u16 = 580;
/// Script command 581, CommandJumpToLocation.
pub const COMMAND_JUMP_TO_LOCATION: u16 = 581;
/// Script command 582, CommandUseAbility.
pub const COMMAND_USE_ABILITY: u16 = 582;
/// Script command 586, CommandUseObject.
pub const COMMAND_USE_OBJECT: u16 = 586;
/// Script command 587, InteractWithObject.
pub const INTERACT_WITH_OBJECT: u16 = 587;
/// Script command 593, RemoveEffectsByParameters.
pub const REMOVE_EFFECTS_BY_PARAMETERS: u16 = 593;
/// Script command 594, RemoveAllEffects.
pub const REMOVE_ALL_EFFECTS: u16 = 594;
/// Script command 595, IsEffectValid.
pub const IS_EFFECT_VALID: u16 = 595;
/// Script command 596, Engine_ApplyEffectAtLocation.
pub const ENGINE_APPLY_EFFECT_AT_LOCATION: u16 = 596;
/// Script command 597, Engine_ApplyEffectOnObject.
pub const ENGINE_APPLY_EFFECT_ON_OBJECT: u16 = 597;
/// Script command 598, RemoveEffect.
pub const REMOVE_EFFECT: u16 = 598;
/// Script command 599, TakeScreenshot.
pub const TAKE_SCREENSHOT: u16 = 599;
/// Script command 600, SetWorldMapLocationLocName.
pub const SET_WORLD_MAP_LOCATION_LOC_NAME: u16 = 600;
/// Script command 601, GetShowSpecialMoveFloaties.
pub const GET_SHOW_SPECIAL_MOVE_FLOATIES: u16 = 601;
/// Script command 602, GetGamePlotAssist.
pub const GET_GAME_PLOT_ASSIST: u16 = 602;
/// Script command 603, GetHasAchievementByID.
pub const GET_HAS_ACHIEVEMENT_BY_ID: u16 = 603;
/// Script command 604, GetEffectType.
pub const GET_EFFECT_TYPE: u16 = 604;
/// Script command 605, GetEffectFlags.
pub const GET_EFFECT_FLAGS: u16 = 605;
/// Script command 606, GetMeleeRingPosition.
pub const GET_MELEE_RING_POSITION: u16 = 606;
/// Script command 607, GetEffectAnimation.
pub const GET_EFFECT_ANIMATION: u16 = 607;
/// Script command 608, GetEffectDurationType.
pub const GET_EFFECT_DURATION_TYPE: u16 = 608;
/// Script command 609, SetEffectFlags.
pub const SET_EFFECT_FLAGS: u16 = 609;
/// Script command 610, IsAbilityAvailable.
pub const IS_ABILITY_AVAILABLE: u16 = 610;
/// Script command 611, SetEffectAnimation.
pub const SET_EFFECT_ANIMATION: u16 = 611;
/// Script command 612, GetEffectCreator.
pub const GET_EFFECT_CREATOR: u16 = 612;
/// Script command 613, SetEffectCreator.
pub const SET_EFFECT_CREATOR: u16 = 613;
/// Script command 614, GetEffectID.
pub const GET_EFFECT_ID: u16 = 614;
/// Script command 615, GetAbilityCount.
pub const GET_ABILITY_COUNT: u16 = 615;
/// Script command 616, UnlockAchievementByID.
pub const UNLOCK_ACHIEVEMENT_BY_ID: u16 = 616;
/// Script command 617, IncrementAchievementCountByID.
pub const INCREMENT_ACHIEVEMENT_COUNT_BY_ID: u16 = 617;
/// Script command 618, GetAchievementCountByID.
pub const GET_ACHIEVEMENT_COUNT_BY_ID: u16 = 618;
/// Script command 619, ShowAllCodexEntries.
pub const SHOW_ALL_CODEX_ENTRIES: u16 = 619;
/// Script command 620, GetEffectAbilityID.
pub const GET_EFFECT_ABILITY_ID: u16 = 620;
/// Script command 621, SetEffectAbilityID.
pub const SET_EFFECT_ABILITY_ID: u16 = 621;
/// Script command 622, GetFollowerApproval.
pub const GET_FOLLOWER_APPROVAL: u16 = 622;
/// Script command 623, GetClassRank.
pub const GET_CLASS_RANK: u16 = 623;
/// Script command 624, GetPartyLeader.
pub const GET_PARTY_LEADER: u16 = 624;
/// Script command 625, SetPartyLeader.
pub const SET_PARTY_LEADER: u16 = 625;
/// Script command 626, ClearAmbientDialogs.
pub const CLEAR_AMBIENT_DIALOGS: u16 = 626;
/// Script command 627, SetCheatUsedFlag.
pub const SET_CHEAT_USED_FLAG: u16 = 627;
/// Script command 628, GetCommandIsPlayerIssued.
pub const GET_COMMAND_IS_PLAYER_ISSUED: u16 = 628;
/// Script command 629, GetHasAchievement.
pub const GET_HAS_ACHIEVEMENT: u16 = 629;
/// Script command 630, SendOnlineTelemetry.
pub const SEND_ONLINE_TELEMETRY: u16 = 630;
/// Script command 631, SendOnlineScreenShot.
pub const SEND_ONLINE_SCREEN_SHOT: u16 = 631;
/// Script command 632, BeginSlideshow.
pub const BEGIN_SLIDESHOW: u16 = 632;
/// Script command 633, GetCanLevelUp.
pub const GET_CAN_LEVEL_UP: u16 = 633;
/// Script command 634, EffectAreaOfEffect.
pub const EFFECT_AREA_OF_EFFECT: u16 = 634;
/// Script command 635, ApplyEffectVisualEffect.
pub const APPLY_EFFECT_VISUAL_EFFECT: u16 = 635;
/// Script command 636, OpenItemUpgradeGUI.
pub const OPEN_ITEM_UPGRADE_GUI: u16 = 636;
/// Script command 637, GetBackgroundDefaultsIndex.
pub const GET_BACKGROUND_DEFAULTS_INDEX: u16 = 637;
/// Script command 638, UnlockAchievement.
pub const UNLOCK_ACHIEVEMENT: u16 = 638;
/// Script command 639, UpdateOnlineStatistic.
pub const UPDATE_ONLINE_STATISTIC: u16 = 639;
/// Script command 640, GetOnlineStatistic.
pub const GET_ONLINE_STATISTIC: u16 = 640;
/// Script command 641, IsItemStealable.
pub const IS_ITEM_STEALABLE: u16 = 641;
/// Script command 642, SetCreatureIsStatue.
pub const SET_CREATURE_IS_STATUE: u16 = 642;
/// Script command 643, SetCreatureIsGhost.
pub const SET_CREATURE_IS_GHOST: u16 = 643;
/// Script command 644, CommandMoveToMultiLocations.
pub const COMMAND_MOVE_TO_MULTI_LOCATIONS: u16 = 644;
/// Script command 645, SetItemDamaged.
pub const SET_ITEM_DAMAGED: u16 = 645;
/// Script command 646, GetItemDamaged.
pub const GET_ITEM_DAMAGED: u16 = 646;
/// Script command 647, LoadCutscene.
pub const LOAD_CUTSCENE: u16 = 647;
/// Script command 648, PlayCutscene.
pub const PLAY_CUTSCENE: u16 = 648;
/// Script command 649, SetMapPatchState.
pub const SET_MAP_PATCH_STATE: u16 = 649;
/// Script command 650, GetMapPatchState.
pub const GET_MAP_PATCH_STATE: u16 = 650;
/// Script command 651, GetPlayerMapPatch.
pub const GET_PLAYER_MAP_PATCH: u16 = 651;
/// Script command 652, SetMapPinState.
pub const SET_MAP_PIN_STATE: u16 = 652;
/// Script command 653, GetMapPinState.
pub const GET_MAP_PIN_STATE: u16 = 653;
/// Script command 654, GetPlayerMapPin.
pub const GET_PLAYER_MAP_PIN: u16 = 654;
/// Script command 655, SetEffectEngineInteger.
pub const SET_EFFECT_ENGINE_INTEGER: u16 = 655;
/// Script command 656, GetOrientation.
pub const GET_ORIENTATION: u16 = 656;
/// Script command 657, SetOrientation.
pub const SET_ORIENTATION: u16 = 657;
/// Script command 658, SetLocationFacing.
pub const SET_LOCATION_FACING: u16 = 658;
/// Script command 659, GetSafeLocation.
pub const GET_SAFE_LOCATION: u16 = 659;
/// Script command 660, GetPartyPlotFlag.
pub const GET_PARTY_PLOT_FLAG: u16 = 660;
/// Script command 661, SetPartyPlotFlag.
pub const SET_PARTY_PLOT_FLAG: u16 = 661;
/// Script command 665, GetPlotEntryName.
pub const GET_PLOT_ENTRY_NAME: u16 = 665;
/// Script command 667, GetM2DAInt.
pub const GET_M2DA_INT: u16 = 667;
/// Script command 669, ResetReaction.
pub const RESET_REACTION: u16 = 669;
/// Script command 672, SpawnBodyBag.
pub const SPAWN_BODY_BAG: u16 = 672;
/// Script command 673, GetObjectsInShape.
pub const GET_OBJECTS_IN_SHAPE: u16 = 673;
/// Script command 674, Warning.
pub const WARNING: u16 = 674;
/// Script command 675, GetItemPossessedBy.
pub const GET_ITEM_POSSESSED_BY: u16 = 675;
/// Script command 676, SetObjectInteractive.
pub const SET_OBJECT_INTERACTIVE: u16 = 676;
/// Script command 677, GetObjectInteractive.
pub const GET_OBJECT_INTERACTIVE: u16 = 677;
/// Script command 680, Probe.
pub const PROBE: u16 = 680;
/// Script command 681, GetCurrentEffect.
pub const GET_CURRENT_EFFECT: u16 = 681;
/// Script command 682, SetIsCurrentEffectValid.
pub const SET_IS_CURRENT_EFFECT_VALID: u16 = 682;
/// Script command 683, GetEffectInteger.
pub const GET_EFFECT_INTEGER: u16 = 683;
/// Script command 684, SetEffectInteger.
pub const SET_EFFECT_INTEGER: u16 = 684;
/// Script command 685, GetEffectFloat.
pub const GET_EFFECT_FLOAT: u16 = 685;
/// Script command 686, SetEffectFloat.
pub const SET_EFFECT_FLOAT: u16 = 686;
/// Script command 687, GetEffectObject.
pub const GET_EFFECT_OBJECT: u16 = 687;
/// Script command 688, SetEffectObject.
pub const SET_EFFECT_OBJECT: u16 = 688;
/// Script command 689, GetEffectString.
pub const GET_EFFECT_STRING: u16 = 689;
/// Script command 690, SetEffectString.
pub const SET_EFFECT_STRING: u16 = 690;
/// Script command 691, SetAttackResult.
pub const SET_ATTACK_RESULT: u16 = 691;
/// Script command 693, GetWeaponAttackRating.
pub const GET_WEAPON_ATTACK_RATING: u16 = 693;
/// Script command 694, GetPlatform.
pub const GET_PLATFORM: u16 = 694;
/// Script command 695, GetAttackImpactDamageEffect.
pub const GET_ATTACK_IMPACT_DAMAGE_EFFECT: u16 = 695;
/// Script command 696, WorldMapStartTravelling.
pub const WORLD_MAP_START_TRAVELLING: u16 = 696;
/// Script command 697, WorldMapCompleteRandomEncounter.
pub const WORLD_MAP_COMPLETE_RANDOM_ENCOUNTER: u16 = 697;
/// Script command 698, SetBodybagDecayDelay.
pub const SET_BODYBAG_DECAY_DELAY: u16 = 698;
/// Script command 699, GetWeaponBaseDamage.
pub const GET_WEAPON_BASE_DAMAGE: u16 = 699;
/// Script command 700, DEPRECATED_GetCreatureStrengthModifier.
pub const DEPRECATED_GET_CREATURE_STRENGTH_MODIFIER: u16 = 700;
/// Script command 701, GetWeaponStrengthModifier.
pub const GET_WEAPON_STRENGTH_MODIFIER: u16 = 701;
/// Script command 702, SetCreaturesGlobalMaxTimeBeforeDecay.
pub const SET_CREATURES_GLOBAL_MAX_TIME_BEFORE_DECAY: u16 = 702;
/// Script command 703, GetWeaponArmorPenetration.
pub const GET_WEAPON_ARMOR_PENETRATION: u16 = 703;
/// Script command 704, DEBUG_ConsoleCommand.
pub const DEBUG_CONSOLE_COMMAND: u16 = 704;
/// Script command 705, GetTime.
pub const GET_TIME: u16 = 705;
/// Script command 706, SetFollowerState.
pub const SET_FOLLOWER_STATE: u16 = 706;
/// Script command 707, GetObjectsInArea.
pub const GET_OBJECTS_IN_AREA: u16 = 707;
/// Script command 708, GetArraySize.
pub const GET_ARRAY_SIZE: u16 = 708;
/// Script command 712, GetEffects.
pub const GET_EFFECTS: u16 = 712;
/// Script command 713, GetEffectsByCreator.
pub const GET_EFFECTS_BY_CREATOR: u16 = 713;
/// Script command 714, IsControlled.
pub const IS_CONTROLLED: u16 = 714;
/// Script command 715, SetAbilityResult.
pub const SET_ABILITY_RESULT: u16 = 715;
/// Script command 716, SetCommandResult.
pub const SET_COMMAND_RESULT: u16 = 716;
/// Script command 719, GetCreatureGoreLevel.
pub const GET_CREATURE_GORE_LEVEL: u16 = 719;
/// Script command 720, SetCreatureGoreLevel.
pub const SET_CREATURE_GORE_LEVEL: u16 = 720;
/// Script command 722, ShowSpecUnlockedNotification.
pub const SHOW_SPEC_UNLOCKED_NOTIFICATION: u16 = 722;
/// Script command 723, ShowAreaUnlockedNotification.
pub const SHOW_AREA_UNLOCKED_NOTIFICATION: u16 = 723;
/// Script command 724, GetCommandQueueSize.
pub const GET_COMMAND_QUEUE_SIZE: u16 = 724;
/// Script command 725, Engine_SetModalAbilityGUI.
pub const ENGINE_SET_MODAL_ABILITY_GUI: u16 = 725;
/// Script command 726, IsModalAbilityActive.
pub const IS_MODAL_ABILITY_ACTIVE: u16 = 726;
/// Script command 727, SetEffectEngineVector.
pub const SET_EFFECT_ENGINE_VECTOR: u16 = 727;
/// Script command 728, GetFollowerWouldBeLocation.
pub const GET_FOLLOWER_WOULD_BE_LOCATION: u16 = 728;
/// Script command 729, SetDead.
pub const SET_DEAD: u16 = 729;
/// Script command 730, GetCommandPriority.
pub const GET_COMMAND_PRIORITY: u16 = 730;
/// Script command 731, IsConjuring.
pub const IS_CONJURING: u16 = 731;
/// Script command 732, ResourceToString.
pub const RESOURCE_TO_STRING: u16 = 732;
/// Script command 733, PrintResource.
pub const PRINT_RESOURCE: u16 = 733;
/// Script command 734, SetEventResource.
pub const SET_EVENT_RESOURCE: u16 = 734;
/// Script command 735, GetEventResource.
pub const GET_EVENT_RESOURCE: u16 = 735;
/// Script command 736, GetLocalResource.
pub const GET_LOCAL_RESOURCE: u16 = 736;
/// Script command 737, SetLocalResource.
pub const SET_LOCAL_RESOURCE: u16 = 737;
/// Script command 738, GetCreatureProperty.
pub const GET_CREATURE_PROPERTY: u16 = 738;
/// Script command 739, GetCreaturePropertyType.
pub const GET_CREATURE_PROPERTY_TYPE: u16 = 739;
/// Script command 740, SetCreatureProperty.
pub const SET_CREATURE_PROPERTY: u16 = 740;
/// Script command 741, UpdateCreatureProperty.
pub const UPDATE_CREATURE_PROPERTY: u16 = 741;
/// Script command 742, GetPlotResRef.
pub const GET_PLOT_RES_REF: u16 = 742;
/// Script command 743, GetPlotFlagName.
pub const GET_PLOT_FLAG_NAME: u16 = 743;
/// Script command 744, DisplayFloatyMessage.
pub const DISPLAY_FLOATY_MESSAGE: u16 = 744;
/// Script command 745, DoAreaTransition.
pub const DO_AREA_TRANSITION: u16 = 745;
/// Script command 746, StartCharGen.
pub const START_CHAR_GEN: u16 = 746;
/// Script command 747, DisplayStatusMessage.
pub const DISPLAY_STATUS_MESSAGE: u16 = 747;
/// Script command 748, SetQuickslot.
pub const SET_QUICKSLOT: u16 = 748;
/// Script command 749, ShowFloatyIcon.
pub const SHOW_FLOATY_ICON: u16 = 749;
/// Script command 750, SetStoryPlot.
pub const SET_STORY_PLOT: u16 = 750;
/// Script command 751, SetPlotGiver.
pub const SET_PLOT_GIVER: u16 = 751;
/// Script command 752, SetWorldMapGuiStatus.
pub const SET_WORLD_MAP_GUI_STATUS: u16 = 752;
/// Script command 753, SetWorldMapLocationStatus.
pub const SET_WORLD_MAP_LOCATION_STATUS: u16 = 753;
/// Script command 754, SetWorldMapPlayerLocation.
pub const SET_WORLD_MAP_PLAYER_LOCATION: u16 = 754;
/// Script command 755, SetWorldMapPrimary.
pub const SET_WORLD_MAP_PRIMARY: u16 = 755;
/// Script command 756, SetWorldMapSecondary.
pub const SET_WORLD_MAP_SECONDARY: u16 = 756;
/// Script command 757, OpenPrimaryWorldMap.
pub const OPEN_PRIMARY_WORLD_MAP: u16 = 757;
/// Script command 758, SetStealthEnabled.
pub const SET_STEALTH_ENABLED: u16 = 758;
/// Script command 759, GetStealthEnabled.
pub const GET_STEALTH_ENABLED: u16 = 759;
/// Script command 760, SetCanLevelUp.
pub const SET_CAN_LEVEL_UP: u16 = 760;
/// Script command 761, SetEffectEngineFloat.
pub const SET_EFFECT_ENGINE_FLOAT: u16 = 761;
/// Script command 762, SetEffectEngineObject.
pub const SET_EFFECT_ENGINE_OBJECT: u16 = 762;
/// Script command 763, GetCombatantType.
pub const GET_COMBATANT_TYPE: u16 = 763;
/// Script command 764, SetCreatureCanBeTracked.
pub const SET_CREATURE_CAN_BE_TRACKED: u16 = 764;
/// Script command 765, GetCreatureCanBeTracked.
pub const GET_CREATURE_CAN_BE_TRACKED: u16 = 765;
/// Script command 766, SetCreatureRank.
pub const SET_CREATURE_RANK: u16 = 766;
/// Script command 767, RandomFloat.
pub const RANDOM_FLOAT: u16 = 767;
/// Script command 768, GetFollowPartyLeader.
pub const GET_FOLLOW_PARTY_LEADER: u16 = 768;
/// Script command 769, SetFollowPartyLeader.
pub const SET_FOLLOW_PARTY_LEADER: u16 = 769;
/// Script command 770, DisplayPortraitMessage.
pub const DISPLAY_PORTRAIT_MESSAGE: u16 = 770;
/// Script command 771, ShowDeathScreen.
pub const SHOW_DEATH_SCREEN: u16 = 771;
/// Script command 772, GetNumTactics.
pub const GET_NUM_TACTICS: u16 = 772;
/// Script command 773, SetNumTactics.
pub const SET_NUM_TACTICS: u16 = 773;
/// Script command 774, IsTacticEnabled.
pub const IS_TACTIC_ENABLED: u16 = 774;
/// Script command 775, GetTacticTargetType.
pub const GET_TACTIC_TARGET_TYPE: u16 = 775;
/// Script command 776, GetTacticCondition.
pub const GET_TACTIC_CONDITION: u16 = 776;
/// Script command 777, GetTacticCommand.
pub const GET_TACTIC_COMMAND: u16 = 777;
/// Script command 778, GetTacticCommandParam.
pub const GET_TACTIC_COMMAND_PARAM: u16 = 778;
/// Script command 779, ShowChantersGUI.
pub const SHOW_CHANTERS_GUI: u16 = 779;
/// Script command 780, AddItemVisualEffect.
pub const ADD_ITEM_VISUAL_EFFECT: u16 = 780;
/// Script command 781, GetItemVisualEffectsIDs.
pub const GET_ITEM_VISUAL_EFFECTS_IDS: u16 = 781;
/// Script command 782, RemoveItemVisualEffect.
pub const REMOVE_ITEM_VISUAL_EFFECT: u16 = 782;
/// Script command 783, RemoveAllItemVisualEffects.
pub const REMOVE_ALL_ITEM_VISUAL_EFFECTS: u16 = 783;
/// Script command 784, GetItemPropertyPower.
pub const GET_ITEM_PROPERTY_POWER: u16 = 784;
/// Script command 787, IsPartyAIEnabled.
pub const IS_PARTY_AI_ENABLED: u16 = 787;
/// Script command 788, ShowGeneralScoreboardGUI.
pub const SHOW_GENERAL_SCOREBOARD_GUI: u16 = 788;
/// Script command 789, ShowChampionshipScoreboardGUI.
pub const SHOW_CHAMPIONSHIP_SCOREBOARD_GUI: u16 = 789;
/// Script command 790, ShowTournamentScoreboardGUI.
pub const SHOW_TOURNAMENT_SCOREBOARD_GUI: u16 = 790;
/// Script command 791, AddGeneralScoreboardEntry.
pub const ADD_GENERAL_SCOREBOARD_ENTRY: u16 = 791;
/// Script command 792, SetChampionshipScoreboardEntry.
pub const SET_CHAMPIONSHIP_SCOREBOARD_ENTRY: u16 = 792;
/// Script command 793, SetTournamentScoreboardEntry.
pub const SET_TOURNAMENT_SCOREBOARD_ENTRY: u16 = 793;
/// Script command 794, ShowPartyPickerGUI.
pub const SHOW_PARTY_PICKER_GUI: u16 = 794;
/// Script command 795, SetPlotActionsEnabled.
pub const SET_PLOT_ACTIONS_ENABLED: u16 = 795;
/// Script command 796, SetPlotActionState.
pub const SET_PLOT_ACTION_STATE: u16 = 796;
/// Script command 797, GetPlotActionState.
pub const GET_PLOT_ACTION_STATE: u16 = 797;
/// Script command 798, SetPlotActionCount.
pub const SET_PLOT_ACTION_COUNT: u16 = 798;
/// Script command 799, GetPlotActionCount.
pub const GET_PLOT_ACTION_COUNT: u16 = 799;
/// Script command 800, SetAtmosphere.
pub const SET_ATMOSPHERE: u16 = 800;
/// Script command 801, SetAtmosphereRGB.
pub const SET_ATMOSPHERE_RGB: u16 = 801;
/// Script command 802, ResetAtmosphere.
pub const RESET_ATMOSPHERE: u16 = 802;
/// Script command 803, FB_SetEffectResource.
pub const FB_SET_EFFECT_RESOURCE: u16 = 803;
/// Script command 804, FB_SetEffectEnabled.
pub const FB_SET_EFFECT_ENABLED: u16 = 804;
/// Script command 805, SetLookAtEnabled.
pub const SET_LOOK_AT_ENABLED: u16 = 805;
/// Script command 806, SetTeamId.
pub const SET_TEAM_ID: u16 = 806;
/// Script command 807, GetTeamId.
pub const GET_TEAM_ID: u16 = 807;
/// Script command 808, GetTeam.
pub const GET_TEAM: u16 = 808;
/// Script command 809, ReadIniEntry.
pub const READ_INI_ENTRY: u16 = 809;
/// Script command 810, SetPlotActionSet.
pub const SET_PLOT_ACTION_SET: u16 = 810;
/// Script command 811, CommandFly.
pub const COMMAND_FLY: u16 = 811;
/// Script command 812, CanUseItem.
pub const CAN_USE_ITEM: u16 = 812;
/// Script command 813, SetCanUseItem.
pub const SET_CAN_USE_ITEM: u16 = 813;
/// Script command 814, SetControllable.
pub const SET_CONTROLLABLE: u16 = 814;
/// Script command 815, SetPrimaryControlled.
pub const SET_PRIMARY_CONTROLLED: u16 = 815;
/// Script command 816, GetConditionedAbilities.
pub const GET_CONDITIONED_ABILITIES: u16 = 816;
/// Script command 817, GetPlaceableTreasureCategory.
pub const GET_PLACEABLE_TREASURE_CATEGORY: u16 = 817;
/// Script command 818, GetPlaceableTreasureRank.
pub const GET_PLACEABLE_TREASURE_RANK: u16 = 818;
/// Script command 819, CanUseConditionedAbility.
pub const CAN_USE_CONDITIONED_ABILITY: u16 = 819;
/// Script command 820, Screenshot.
pub const SCREENSHOT: u16 = 820;
/// Script command 821, GetItemSubItems.
pub const GET_ITEM_SUB_ITEMS: u16 = 821;
/// Script command 822, AddItemSubItem, registered by the exe, not in script.ldf.
pub const ADD_ITEM_SUB_ITEM: u16 = 822;
/// Script command 823, RemoveItemSubItem, registered by the exe, not in script.ldf.
pub const REMOVE_ITEM_SUB_ITEM: u16 = 823;
/// Script command 824, SetRoamLocation.
pub const SET_ROAM_LOCATION: u16 = 824;
/// Script command 825, SetRoamRadius.
pub const SET_ROAM_RADIUS: u16 = 825;
/// Script command 826, GetRoamLocation.
pub const GET_ROAM_LOCATION: u16 = 826;
/// Script command 827, GetCreatureBodyBag.
pub const GET_CREATURE_BODY_BAG: u16 = 827;
/// Script command 828, GetPRCEnabled.
pub const GET_PRC_ENABLED: u16 = 828;
/// Script command 829, SetFollowerApprovalDescription.
pub const SET_FOLLOWER_APPROVAL_DESCRIPTION: u16 = 829;
/// Script command 830, GetPlayTime.
pub const GET_PLAY_TIME: u16 = 830;
/// Script command 831, BuyDownload.
pub const BUY_DOWNLOAD: u16 = 831;
/// Script command 832, SaveGamePostCampaign.
pub const SAVE_GAME_POST_CAMPAIGN: u16 = 832;
/// Script command 833, EffectDamage.
pub const EFFECT_DAMAGE: u16 = 833;
/// Script command 834, EffectImpact.
pub const EFFECT_IMPACT: u16 = 834;
/// Script command 835, EffectModifyProperty.
pub const EFFECT_MODIFY_PROPERTY: u16 = 835;
/// Script command 836, IsPRCAvailable.
pub const IS_PRC_AVAILABLE: u16 = 836;
/// Script command 837, LogStoryEvent.
pub const LOG_STORY_EVENT: u16 = 837;
/// Script command 838, GetNameStrref.
pub const GET_NAME_STRREF: u16 = 838;
/// Script command 839, SetPhysicsController.
pub const SET_PHYSICS_CONTROLLER: u16 = 839;
/// Script command 840, GetMaxLevel.
pub const GET_MAX_LEVEL: u16 = 840;
/// Script command 841, GetHashedM2DAInt.
pub const GET_HASHED_M2DA_INT: u16 = 841;
/// Script command 842, SetTrainingMode.
pub const SET_TRAINING_MODE: u16 = 842;
/// Script command 843, BeginTrainingStep.
pub const BEGIN_TRAINING_STEP: u16 = 843;
/// Script command 844, SetGameCompletionPercentage.
pub const SET_GAME_COMPLETION_PERCENTAGE: u16 = 844;
/// Script command 845, SetIndividualImpactAOEEvent.
pub const SET_INDIVIDUAL_IMPACT_AOE_EVENT: u16 = 845;
/// Script command 846, CloseQuestGroup.
pub const CLOSE_QUEST_GROUP: u16 = 846;
/// Script command 847, EffectModifyPropertyHostile.
pub const EFFECT_MODIFY_PROPERTY_HOSTILE: u16 = 847;
/// Script command 848, HighlightGuiElement.
pub const HIGHLIGHT_GUI_ELEMENT: u16 = 848;
/// Script command 849, SetZoomLevel.
pub const SET_ZOOM_LEVEL: u16 = 849;
/// Script command 850, RemoveQuest.
pub const REMOVE_QUEST: u16 = 850;
/// Script command 851, GetGraphicsDetailLevel.
pub const GET_GRAPHICS_DETAIL_LEVEL: u16 = 851;
/// Script command 852, OpenJournalPRCTab.
pub const OPEN_JOURNAL_PRC_TAB: u16 = 852;
/// Script command 853, GetPlotGUID.
pub const GET_PLOT_GUID: u16 = 853;
/// Script command 854, ApplyEffectModifyProperty.
pub const APPLY_EFFECT_MODIFY_PROPERTY: u16 = 854;
/// Script command 855, RemoveEffectModifyProperty.
pub const REMOVE_EFFECT_MODIFY_PROPERTY: u16 = 855;
/// Script command 856, GetM2DARowIdFromRowIndex.
pub const GET_M2DA_ROW_ID_FROM_ROW_INDEX: u16 = 856;
/// Script command 857, IsPRC.
pub const IS_PRC: u16 = 857;
/// Script command 858, SetPartyPickerStage.
pub const SET_PARTY_PICKER_STAGE: u16 = 858;
/// Script command 859, GetAbilityList, registered by the exe, not in script.ldf.
pub const GET_ABILITY_LIST: u16 = 859;
/// Script command 860, RequestTarget, registered by the exe, not in script.ldf.
pub const REQUEST_TARGET: u16 = 860;
/// Script command 861, SetPlotActionCooldown, registered by the exe, not in script.ldf.
pub const SET_PLOT_ACTION_COOLDOWN: u16 = 861;
/// Script command 862, IsPackageLoaded, registered by the exe, not in script.ldf.
pub const IS_PACKAGE_LOADED: u16 = 862;
