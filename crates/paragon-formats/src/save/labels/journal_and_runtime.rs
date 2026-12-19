//! World database, journal, ambient dialog, bodybag, AOE, effect, event, timer, waypoint, and command save labels (IDs 16500..=16752).
//! Written by tools/save_labels.py from DAOLib daa5266c (114 labels); do not edit.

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
