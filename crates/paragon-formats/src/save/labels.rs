//! The numeric labels of a saved game's fields: the names xoreos gives them without "Savegame" (DAOLib's
//! `dev/gff4_fields.csv`, its `SavegameLabels.h` and `SaveMeta.h` at daa5266), in decimal as those files have them; the
//! exe's own names (`Gff4::FieldId::Savegame...`) are the same numbers.

// The top struct (SAVE)
pub const CAMPAIGN: u32 = 16000;
pub const AREA_LIST: u32 = 16001;
pub const PLAYERCHAR: u32 = 16002;
pub const PARTY_LIST: u32 = 16003;
pub const VERSION: u32 = 16004;
pub const GAME_STATE: u32 = 16005;
pub const ADD_INS_LIST: u32 = 16006;
pub const STORY_SO_FAR: u32 = 16008;
pub const WORLD_DATABASE: u32 = 16500;

// Shared by the objects
pub const TAG: u32 = 1;
pub const TEMPLATE_RESREF: u32 = 3;
pub const POSITION: u32 = 4;
pub const ORIENTATION: u32 = 5;
pub const OBJECT_ID: u32 = 23;
pub const OBJECT_ACTIVE: u32 = 16201;
pub const OBJECT_IMMORTAL: u32 = 16220;
pub const OBJECT_EVENT_SCRIPT: u32 = 16221;
pub const OBJECT_TAG: u32 = 16222;
pub const ITEMS: u32 = 16223;
pub const MAX_ITEMS: u32 = 16226;
pub const OBJECT_PLOT: u32 = 16250;
pub const OBJECT_HEALTH: u32 = 16251;
pub const OBJECT_MAX_HEALTH: u32 = 16252;
pub const OBJECT_RANK: u32 = 16253;
pub const OBJECT_TREASURE_GROUP: u32 = 16254;
pub const OBJECT_NAME: u32 = 16255;
pub const OBJECT_LOOPING_ANIMATION: u32 = 16256;
pub const LOOTABLE_APPEARANCE: u32 = 16257;
pub const OBJECT_PICK_LOCK: u32 = 16258;
pub const TRAP_DETECTED: u32 = 16259;
pub const DETECT_CHECK: u32 = 16260;
pub const DISARM_CHECK: u32 = 16261;
pub const INTERACTION_RADIUS: u32 = 16262;
pub const TEAM_ID: u32 = 16453;
pub const IS_PLOT_GIVER: u32 = 16455;
pub const EFFECT_LIST: u32 = 16623;
pub const COMMAND_LIST: u32 = 16721;
pub const CURRENT_ACTION_QUEUE: u32 = 16740;
pub const VARIABLES: u32 = 17000;

// Script variables
pub const VAR_NAME: u32 = 17001;
pub const VAR_VALUE: u32 = 17003;

// Data arrays and effects
pub const ARR_INT: u32 = 16641;
pub const ARR_FLOAT: u32 = 16642;
pub const ARR_BOOL: u32 = 16643;
pub const ARR_OID: u32 = 16644;
pub const ARR_STRING: u32 = 16645;
pub const ARR_VECTOR: u32 = 16646;
pub const ARR_QUATERNION: u32 = 16647;
pub const EFF_ID: u32 = 16613;
pub const EFF_TYPE: u32 = 16614;
pub const EFF_DURATION_TYPE: u32 = 16615;
pub const EFF_DURATION: u32 = 16616;
pub const EFF_TIME_INDEX: u32 = 16618;
pub const EFF_ANIMATION: u32 = 16619;
pub const EFF_PRIORITY: u32 = 16620;
pub const EFF_CREATOR: u32 = 16621;
pub const EFF_ABILITY: u32 = 16622;
pub const EFF_ENGINE_DATA: u32 = 16624;
pub const EFF_RESOURCE2: u32 = 16625;
pub const EFF_FLAGS: u32 = 16627;
pub const EFF_DATAARRAY: u32 = 16640;

// Commands and the action queue
pub const CURRENT_COMMAND: u32 = 16720;
pub const CMD_COMMAND_ID: u32 = 16722;
pub const CMD_STATIC: u32 = 16724;
pub const CMD_DATA: u32 = 16725;
pub const CMD_PLAYER_ISSUED: u32 = 16726;
pub const SUBACTION_LIST: u32 = 16730;
pub const SUB_ID: u32 = 16731;
pub const SUB_CORE: u32 = 16732;
pub const SUB_INTERRUPTABLE: u32 = 16733;
pub const SUB_TIME_INDEX: u32 = 16734;
pub const SUB_LAST_TIME_INDEX: u32 = 16735;
pub const SUB_LENGTH: u32 = 16736;
pub const SUB_START_TIME: u32 = 16737;
pub const SUB_DATA: u32 = 16738;

// Items
pub const ITEM_COST: u32 = 1001;
pub const ITEM_STACK_SIZE: u32 = 1002;
pub const ITEM_ABILITY_ID: u32 = 1011;
pub const ITEM_PROPERTIES: u32 = 1013;
pub const ITEM_POWERS: u32 = 1014;
pub const ITEM_EFFECT_IDS: u32 = 1015;
pub const ITEM_VFX_IDS: u32 = 1018;
pub const ITEM_SUBITEMS: u32 = 1019;
pub const ITEM_RECIPE: u32 = 1020;
pub const ITEM_BASE_COST: u32 = 1021;
pub const ITEM_DROPPABLE: u32 = 16224;
pub const ITEM_DAMAGED: u32 = 16225;
pub const ITEM_IRREMOVABLE: u32 = 16228;
pub const ITEM_INDESTRUCTIBLE: u32 = 16229;
pub const ITEM_MATERIAL: u32 = 16230;
pub const ITEM_STEALABLE: u32 = 16231;
pub const ITEM_INFINITE: u32 = 16232;
pub const ITEM_VFX_PROPERTY_ID: u32 = 16233;
pub const ITEM_VFX_PROPERTY_POWER: u32 = 16234;
/// Unnamed in xoreos; the item's heraldry byte (item +0x46C, read as 0x3F6D by `CCItem::LoadFromStruct` 0x00758340).
pub const ITEM_HERALDRY: u32 = 16237;

// A creature's stats and quick bar
pub const STAT_BASE: u32 = 16300;
pub const STAT_MODIFIER: u32 = 16301;
pub const STAT_CURRENT: u32 = 16302;
pub const STAT_COM_REGEN: u32 = 16303;
pub const STAT_REGEN: u32 = 16304;
pub const SPELL_LIST: u32 = 16305;
pub const TALENT_LIST: u32 = 16306;
pub const SKILL_LIST: u32 = 16307;
pub const QUICKSLOTS: u32 = 16308;
pub const QS_ABILITY: u32 = 16311;
pub const QS_ITEM_TAG: u32 = 16312;
pub const QUICKSLOTS_1: u32 = 16313;
pub const QUICKSLOTS_2: u32 = 16314;
pub const QUICKSLOTS_3: u32 = 16315;
pub const QUICKSLOTS_4: u32 = 16316;
pub const CURRENT_QBAR: u32 = 16317;
pub const LOCK_QBAR: u32 = 16318;
pub const QS_TEMPLATE: u32 = 16319;
pub const AUTO_LEVEL_UP: u32 = 16329;
pub const QS_NUMBER: u32 = 16331;
pub const PORTRAIT_PITCH: u32 = 16332;
pub const PORTRAIT_YAW: u32 = 16333;
pub const PORTRAIT_TINT: u32 = 16334;
pub const PORTRAIT_EXPRESSION: u32 = 16335;
pub const PORTRAIT_DISTANCE: u32 = 16336;
pub const PORTRAIT_POSITION_H: u32 = 16337;
pub const PORTRAIT_POSITION_V: u32 = 16338;
/// Unnamed in xoreos: the hero's module history (`GetModuleListWithCurrent` 0x0062A3B0 writes it).
pub const MODULE_NAMES: u32 = 16339;
/// Unnamed in xoreos: the module overrides beside it (`GetModuleOverrideListWithCurrent` 0x0062A560).
pub const MODULE_OVERRIDES: u32 = 16340;
pub const STAT_LIST: u32 = 16350;
pub const HEROIC_STAT_LIST: u32 = 16351;
pub const HEROIC_PARTY_STAT_LIST: u32 = 16352;
pub const STAT_INDEX: u32 = 16353;

// Appearance
pub const APPEARANCE: u32 = 16320;
pub const APP_TYPE: u32 = 16321;
pub const APP_GENDER: u32 = 16322;
pub const APP_GORE: u32 = 16324;
pub const APP_DECAPITATED: u32 = 16325;
pub const APP_HERALDRY: u32 = 16326;
pub const APP_ORIGINAL_TYPE: u32 = 16327;
pub const APP_MORPH_NAME: u32 = 16328;

// Creatures
pub const PARTY_MEMBERS: u32 = 16203;
pub const CREATURE_STATS: u32 = 16209;
pub const BACKPACK: u32 = 16210;
pub const PLOT_ITEMS: u32 = 16211;
pub const MONEY: u32 = 16212;
pub const EQUIPMENT_ACTIVE_SET: u32 = 16218;
pub const EQUIPMENT_ITEMS: u32 = 16219;
pub const CRAFTING_RECIPES: u32 = 16227;
pub const IMPORTANCE: u32 = 16263;
pub const NON_PARTY_MEMBERS: u32 = 16279;
pub const PARTY_SUBSTATE: u32 = 16280;
pub const PARTY_LOCKED: u32 = 16281;
pub const PARTY_FOLLOW: u32 = 16282;
pub const GROUP_ID: u32 = 16451;
pub const STEALTH: u32 = 16454;
pub const CAN_LEVEL_UP: u32 = 16456;
pub const TRACKABLE: u32 = 16457;
pub const CONTROLLABLE: u32 = 16458;
pub const INTERACTIVE: u32 = 16459;
pub const RACE: u32 = 16460;
pub const CAN_CHANGE_EQUIPMENT: u32 = 16463;
pub const CLASS_RANK_LIST: u32 = 16464;
pub const CLASS_ID: u32 = 16465;
pub const CLASS_RANK: u32 = 16466;
pub const IS_GHOST: u32 = 16467;
pub const MODAL_ABILITIES: u32 = 16468;
pub const SHOW_AS_ALLY_ON_MAP: u32 = 16469;
pub const IS_STATUE: u32 = 16470;
pub const MINIMIZED_SKILL_HEADERS: u32 = 16471;
pub const MINIMIZED_TALENT_HEADERS: u32 = 16472;
pub const ABILITY_HEADER_ID: u32 = 16473;
pub const ITEMS_SCALED: u32 = 16474;
pub const HEARTBEAT_INTERVAL: u32 = 16475;
pub const ROAM_RADIUS: u32 = 16476;
pub const ROAM_CENTER: u32 = 16477;
pub const POOL_NAME: u32 = 16478;
pub const POOL_AVAILABLE: u32 = 16479;
pub const NO_PERM_DEATH: u32 = 16480;
pub const TIME_SINCE_DEATH: u32 = 16481;
pub const BODYBAG_ID: u32 = 16600;
pub const CREATURE_RANK: u32 = 16612;
pub const TACTICS_HAS_TABLE: u32 = 16821;
pub const TACTICS_TABLE: u32 = 16822;
pub const PLAYER_MORPH: u32 = 16950;
pub const PLAYER_SOUND_SET: u32 = 16951;
pub const DEFAULT_SOUND_SET: u32 = 16952;

// Tactics
pub const TE_TARGET_OBJECT: u32 = 16818;
pub const TE_CONDITION_OBJECT: u32 = 16819;
pub const TACTICS_ENABLED: u32 = 16823;
pub const TACTICS_LIST: u32 = 16824;
pub const TE_ENABLED: u32 = 16825;
pub const TE_TARGET: u32 = 16826;
pub const TE_CONDITION: u32 = 16827;
pub const TE_COMMAND: u32 = 16828;
pub const TE_PARAM: u32 = 16829;
pub const TACTICS_DIRTY: u32 = 16832;
pub const TACTICS_PRESET_TYPE: u32 = 16833;
pub const TACTICS_PRESET_INDEX: u32 = 16834;
pub const TACTICS_PRESET_LIST: u32 = 16835;
pub const TACTICS_CUSTOM_LIST: u32 = 16836;
pub const TE_ITEM_TAG: u32 = 16837;
pub const TE_ITEM_RESREF: u32 = 16838;

// Placeables
pub const PLACEABLE_STATE: u32 = 16100;
pub const PLACEABLE_USEABLE: u32 = 16102;
pub const IS_BODYBAG: u32 = 16601;
pub const LOOTABLE_OBJECT: u32 = 16602;

// Triggers
pub const TRIG_GEOMETRY: u32 = 16101;
pub const TRIG_DETECT_CHECK: u32 = 16105;
pub const TRIG_DISARM_CHECK: u32 = 16106;
pub const TRIG_REVERB: u32 = 16108;
pub const TRIG_SOUNDS: u32 = 16111;
pub const TRIG_TYPE: u32 = 16112;
pub const TRIG_MUSIC_ENTER: u32 = 16113;
pub const TRIG_MUSIC_EXIT: u32 = 16114;
pub const TRIG_MUSIC_ENTER_DELAY: u32 = 16115;
pub const TRIG_MUSIC_EXIT_DELAY: u32 = 16116;

// Areas of effect
pub const AOE_ID: u32 = 16603;
pub const AOE_SHAPE: u32 = 16604;
pub const AOE_RADIUS: u32 = 16605;
pub const AOE_WIDTH: u32 = 16606;
pub const AOE_LENGTH: u32 = 16607;
pub const AOE_CREATOR: u32 = 16608;
pub const AOE_DURATION: u32 = 16609;
pub const AOE_DURATION_TYPE: u32 = 16610;
pub const AOE_LINKED: u32 = 16611;
pub const AOE_ABILITY: u32 = 16750;
pub const AOE_FLAGS: u32 = 16751;
pub const AOE_STATIONARY: u32 = 16752;

// Waypoints
pub const WP_MAP_NOTE: u32 = 16710;
pub const WP_ENABLED: u32 = 16711;
pub const WP_TEXT: u32 = 16712;
pub const WP_TYPE: u32 = 16713;
pub const WP_LOC_TEXT: u32 = 16714;

// Stores
pub const STORE_MARK_DOWN: u32 = 16150;
pub const STORE_MARK_UP: u32 = 16151;
pub const STORE_GOLD: u32 = 16152;
pub const STORE_MAX_BUY: u32 = 16153;
pub const STORE_WILL_NOT_BUY: u32 = 16154;
pub const STORE_WILL_ONLY_BUY: u32 = 16155;
pub const STORE_ITEM_LIST: u32 = 16156;

// Sound objects
pub const SOUND_TAG: u32 = 16900;
pub const SOUND_ACTIVE: u32 = 16901;
pub const SOUND_NAME: u32 = 16902;
pub const SOUND_X: u32 = 16903;
pub const SOUND_Y: u32 = 16904;
pub const SOUND_Z: u32 = 16905;
pub const SOUND_OX: u32 = 16906;
pub const SOUND_OY: u32 = 16907;
pub const SOUND_OZ: u32 = 16908;
pub const SOUND_OW: u32 = 16909;
pub const SOUND_VOLUME: u32 = 16910;
pub const SOUND_PITCH: u32 = 16911;
pub const SOUND_FADE_IN: u32 = 16912;
pub const SOUND_FADE_OUT: u32 = 16913;
pub const SOUND_MAX_DISTANCE: u32 = 16914;
pub const SOUND_CONE_INSIDE: u32 = 16915;
pub const SOUND_CONE_OUTSIDE: u32 = 16916;
pub const SOUND_CONE_VOLUME: u32 = 16917;
pub const SOUND_PRIORITY: u32 = 16918;
pub const SOUND_OCCLUDABLE: u32 = 16919;

// An area's lists
pub const AREA_PLACEABLES: u32 = 16010;
pub const AREA_CREATURES: u32 = 16011;
pub const AREA_TRIGGERS: u32 = 16012;
pub const AREA_AOES: u32 = 16013;
pub const AREA_WAYPOINTS: u32 = 16015;
pub const AREA_MAP: u32 = 16016;
pub const AREA_STORES: u32 = 16017;
pub const AREA_ROOMS_VIEWED: u32 = 16018;
pub const AREA_SOUNDS: u32 = 16019;
pub const AREA_MIN_IMPORTANCE: u32 = 16020;

// The campaign (MODU)
pub const CAMPAIGN_RESOURCE: u32 = 16014;
pub const GROUP_LIST: u32 = 16450;
pub const GROUP_HOSTILES: u32 = 16452;
pub const TIME_BEFORE_DECAY: u32 = 16499;
pub const JOURNAL: u32 = 16504;
pub const AMBIENT_DIALOGS: u32 = 16530;
pub const AMB_OWNER: u32 = 16531;
pub const AMB_SPEAKER: u32 = 16532;
pub const AMB_RESREF: u32 = 16533;
pub const AMB_LINE: u32 = 16534;
pub const WORLDMAP: u32 = 16780;
pub const PLOT_ACTIONS: u32 = 16840;
pub const PA_ENABLED: u32 = 16841;
pub const PA_CURRENT_SET: u32 = 16842;
pub const PA_LIST: u32 = 16843;
pub const PA_ID: u32 = 16844;
pub const PA_STATE: u32 = 16845;
pub const PA_COUNT: u32 = 16846;
pub const PA_UPDATED: u32 = 16847;
pub const ENTRY_AREA_LIST: u32 = 17100;
pub const ENTRY_AREA: u32 = 17101;
pub const ENTRY_POSITION: u32 = 17102;
pub const ENTRY_ORIENTATION: u32 = 17103;

// The journal (JRNL) and its quests (QEST)
pub const J_ACTIVE: u32 = 16505;
pub const J_COMPLETE: u32 = 16506;
pub const Q_TITLE: u32 = 16507;
pub const Q_TEXT: u32 = 16508;
pub const Q_PARENT: u32 = 16509;
pub const J_RESREF: u32 = 16510;
pub const J_STORY_TEXT: u32 = 16511;
pub const Q_AREA_TAG: u32 = 16512;
pub const J_PLOT_DESTINATIONS: u32 = 16513;
pub const PD_TAG: u32 = 16514;
pub const PD_GUIDS: u32 = 16515;
pub const J_CONVERSATIONS: u32 = 16516;
pub const CONV_LINES: u32 = 16517;
pub const CL_SPEAKER: u32 = 16518;
pub const CL_TEXT: u32 = 16519;
pub const CL_REPLY: u32 = 16520;
pub const UNREAD_CODEX: u32 = 16521;
pub const J_ORPHANS: u32 = 16522;
pub const Q_COMPLETED: u32 = 16523;
pub const Q_GROUP: u32 = 16524;
pub const J_GROUPS: u32 = 16525;
pub const JG_RESREF: u32 = 16526;
pub const JG_CURRENT: u32 = 16527;
pub const JG_COMPLETED: u32 = 16528;
pub const JG_PRIORITY: u32 = 16529;
pub const Q_UPDATED: u32 = 16540;
pub const Q_OFFER: u32 = 16541;

// The world map (WRLD)
pub const WM_PRIMARY: u32 = 16781;
pub const WM_SECONDARY: u32 = 16782;
pub const WM_MAPS: u32 = 16783;
pub const WM_TAG: u32 = 16784;
pub const WM_PLAYER_LOC: u32 = 16785;
pub const WM_PINS: u32 = 16786;
pub const WM_PIN_TAG: u32 = 16787;
pub const WM_PIN_STATE: u32 = 16788;
pub const WM_PIN_RECENT: u32 = 16789;
pub const WM_GUI: u32 = 16790;
pub const WM_LAST_PIN: u32 = 16791;
pub const WM_PIN_PREVIOUS: u32 = 16792;
pub const WM_PIN_LAST: u32 = 16793;
pub const WM_POS_X: u32 = 16794;
pub const WM_POS_Y: u32 = 16795;
pub const WM_PATH_BEFORE: u32 = 16796;
pub const WM_PATH_AFTER: u32 = 16797;
pub const WM_PIN_NAME: u32 = 16798;

// The party (PRTY)
pub const POOL_MEMBERS: u32 = 16204;
pub const SELECTED: u32 = 16270;
pub const PICKER_GUI: u32 = 16274;
pub const APPROVALS: u32 = 16275;
pub const APPROVAL_ID: u32 = 16276;
pub const APPROVAL_LEVEL: u32 = 16277;
pub const LEADER: u32 = 16278;
pub const ST_ITEM: u32 = 16284;
pub const ST_OWNER: u32 = 16285;
pub const ST_SLOT: u32 = 16286;
pub const ST_WEAPONSET: u32 = 16287;
pub const ITEM_STORAGE: u32 = 16288;
pub const NEW_ITEM_ID: u32 = 16289;
pub const NEW_ITEMS: u32 = 16290;
pub const AUTO_LEVEL_DEFAULT: u32 = 16291;
pub const QUICKBAR_LOCKED: u32 = 16292;
pub const HOLD_POSITIONS: u32 = 16293;
pub const RUN_IN_DRIVE_MODE: u32 = 16294;
pub const APPROVAL_DESC: u32 = 16297;
pub const BACKPACK_SORT: u32 = 16299;
pub const QBAR_EXPANSION: u32 = 16310;
pub const PLOT_MANAGER: u32 = 16400;
pub const PLOT_LIST: u32 = 16401;
pub const PLOT_GUID: u32 = 16402;
/// The first of a plot's four flag words, 16403 to 16406.
pub const PLOT_FLAGS_1: u32 = 16403;
pub const SEEN_LINES: u32 = 16503;

// The player (PLYR)
pub const PLAYER_CHAR: u32 = 16208;
pub const MAP_ZOOM: u32 = 16295;
pub const MAP_LEGEND: u32 = 16296;
pub const TIME_PLAYED: u32 = 16298;

// The game's state (GMST) and its event queue
pub const EFFECT_STARTING_ID: u32 = 16626;
pub const EVENT_QUEUE: u32 = 16630;
pub const EVENT_DAY: u32 = 16631;
pub const EVENT_TIME: u32 = 16632;
pub const EVENT_CALLER: u32 = 16633;
pub const EVENT_TARGET: u32 = 16634;
pub const EVENT_ID: u32 = 16635;
pub const AI_MASTER: u32 = 16636;
pub const EVENT_SCRIPT: u32 = 16650;
pub const SE_TYPE: u32 = 16670;
pub const SE_CREATOR: u32 = 16671;
pub const SE_TARGET: u32 = 16672;
pub const SE_DATA: u32 = 16673;
pub const SE_SCRIPT_NAME: u32 = 16674;
pub const SE_RESOURCE_LIST: u32 = 16675;
pub const WORLD_TIMER: u32 = 16700;
pub const WORLD_DAY: u32 = 16701;
pub const WORLD_TIME: u32 = 16702;

// The world database, the version and the add-ins
pub const WD_GROUP: u32 = 16501;
pub const WD_LAST_ID: u32 = 16502;
pub const CHEAT_USED: u32 = 16007;
pub const BUILD_NUMBER: u32 = 16770;
pub const SAVE_VERSION: u32 = 16771;
pub const ADD_IN_UID: u32 = 16420;
/// The first of an add-in's ten names, 16421 to 16430, one a language.
pub const ADD_IN_FIRST_NAME: u32 = 16421;

// The story so far (SSF1) and its records: an event (SSFE), a level-up (SSFL) with its attributes (SSFA), equipment
// (SEQP) and an item's properties (SSFI)
pub const SSF_EVENT_LIST: u32 = 16970;
pub const SSF_EVENT_ID: u32 = 16971;
pub const SSF_GAME_TIME: u32 = 16972;
pub const SSF_UTC: u32 = 16973;
pub const SSF_SCREENSHOT: u32 = 16974;
pub const SSF_LEVEL_UP_LIST: u32 = 16975;
pub const SSF_AREA: u32 = 16976;
pub const SSF_LEVEL: u32 = 16977;
pub const SSF_MONEY: u32 = 16978;
pub const SSF_CURRENT_HEALTH: u32 = 16979;
pub const SSF_TOTAL_HEALTH: u32 = 16980;
pub const SSF_CURRENT_STAMINA: u32 = 16981;
pub const SSF_TOTAL_STAMINA: u32 = 16982;
pub const SSF_CURRENT_XP: u32 = 16983;
pub const SSF_SPELL_LIST: u32 = 16984;
pub const SSF_TALENT_LIST: u32 = 16985;
pub const SSF_SKILL_LIST: u32 = 16986;
pub const SSF_ATTRIBUTE_LIST: u32 = 16987;
pub const SSF_ATTRIBUTE_BASE: u32 = 16988;
pub const SSF_ATTRIBUTE_MODIFIER: u32 = 16989;
pub const SSF_EQUIPMENT_LIST: u32 = 16990;
pub const SSF_EQUIPMENT_SLOT_ID: u32 = 16991;
pub const SSF_EQUIPMENT_RESREF: u32 = 16992;
pub const SSF_EQUIPMENT_STACK_SIZE: u32 = 16993;
pub const SSF_ITEM_PROPERTY: u32 = 16994;
pub const SSF_ITEM_POWER: u32 = 16995;
pub const SSF_ITEM_DATA: u32 = 16996;

// The metadata (.das.met, SVMT)
pub const META_STORY: u32 = 16511;
pub const META_AREA: u32 = 16800;
pub const META_TIME_PLAYED: u32 = 16801;
pub const META_LEVEL: u32 = 16802;
pub const META_CLASS: u32 = 16803;
pub const META_GENDER: u32 = 16804;
pub const META_RACE: u32 = 16805;
pub const META_BACKGROUND: u32 = 16806;
pub const META_CHARACTER: u32 = 16807;
pub const META_NAME: u32 = 16808;
pub const META_MODULES: u32 = 16809;
pub const META_MODULE_OVERRIDES: u32 = 16810;
