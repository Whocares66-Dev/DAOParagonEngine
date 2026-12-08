//! Script commands 600–799.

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
