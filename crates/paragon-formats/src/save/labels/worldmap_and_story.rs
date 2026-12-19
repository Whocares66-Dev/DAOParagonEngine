//! Build version, worldmap, tactics, plot actions, sound, story-so-far, script var table, and campaign CIF save labels (IDs 16770..=17103).
//! Written by tools/save_labels.py from DAOLib daa5266c (104 labels); do not edit.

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
