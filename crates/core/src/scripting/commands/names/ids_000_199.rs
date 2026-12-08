//! Script commands 0–199.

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
