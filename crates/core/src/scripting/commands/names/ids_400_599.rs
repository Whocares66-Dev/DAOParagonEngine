//! Script commands 400–599.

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
