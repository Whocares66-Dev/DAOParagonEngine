//! Script commands 800–999.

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
