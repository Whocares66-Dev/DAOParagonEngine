//! The game's script virtual machine (dev/plan.md, workstream 2; issue #9): a compiled script's
//! instructions run as the engine runs them, on a stack of the game's values, calling the engine
//! by command number through a [`Host`].
//!
//! The machine is NWN's, which Dragon Age's descends from: the `.ncs` header and opcodes are the
//! same (`NCS V1.0`; `RSADD`, `CONST`, `JSR`, `MOVSP`, `STORE_STATE`, ...), seen in
//! `rules_core.ncs`. Its stack is of 4-byte cells: an int, a float, an object id, or a handle for
//! a string or an engine structure, a vector three of them, and the instructions count stack
//! offsets in bytes. What Dragon Age added (its engine types, dynamic arrays) comes with core's
//! reader (DAOLib, issue #8) and a reading of the exe's VM; until then this is NWN's machine,
//! and every guess of NWN's is marked where it is made.
//!
//! The instructions come from core's decoder through the shim; [`Script::assemble`] lays out
//! instructions by hand, for tests.

mod abilities;
mod ability;
mod aoe;
mod attack;
mod chains;
pub mod chanters;
mod combat;
mod commands;
pub mod crafting;
mod creature;
mod decay;
mod decode;
mod effects;
mod events;
mod flee;
mod follow;
mod functions;
mod game;
pub mod in_way;
mod interface;
mod item_props;
mod items;
mod levelup;
mod list_scripts;
mod loot;
mod machine;
mod melee_ring;
mod modal;
mod objects;
mod party;
mod perception;
mod placement;
mod plots;
mod properties;
pub mod runes;
pub mod screens;
pub mod store;
mod strings;
pub mod sync;
pub mod tutorials;
mod value;
mod world;
mod worldmap;

pub use abilities::Abilities;
pub use ability::{
    ABILITY_CAST_IMPACT, ABILITY_CAST_START, ABILITY_CORE, ANIMATION_EVENT_ABILITY_IMPACT, AbilityRow, DISABLED,
    Flight, ITEM_TYPE, ItemFrom, MAX_RANGE, PROJECTILE_LAUNCHED, REASON_CASTING, REASON_DISABLED, REASON_NO_ITEM,
    REASON_NO_MANA, REASON_NO_STAMINA, RESULT_SUCCESS, Refusal, ability_pending, animation_impact, can_use,
    can_use_ability, can_use_item, cast_impact, cast_impact_with, cast_start, check_use, check_use_why,
    conjure_seconds, effect_shown, item_for_use, launch_record, projectile_launched, reset_cast_record, target_valid,
    usable, use_item, uses_mana,
};
pub use aoe::{AoeData, creatures_moved, enter_regions, regions_at, update_areas_of_effect};
pub use attack::{
    ARROW_MASK, ATTACK_IMPACT, Arrow, ArrowStop, AttackRecord, COMMAND_PENDING, DEFAULT_HEAD, DEFAULT_PER_SPACE, Hand,
    MELEE_REACH, RESULT_BLOCKED, RESULT_DEATHBLOW, RESULT_MISS, Struck, Swing, SwingTiming, TARGET_DESTROYED,
    ability_projectile, arrow_stopped_by, arrow_sweep_skip, attack_impact, attack_pending, attack_sight_ends,
    block_arrow, combat_humanoid, deathblow_row, impact_hand, in_ranged_reach, in_striking_reach, miss_destination,
    per_space, per_space_of, positional_row, ranged_flight, ranged_flight_seconds, ranged_projectile,
    ranged_projectile_crust, ranged_range, ranged_run, ranged_spaces, reach, sight_cut, swing_timing,
};
pub use chains::{ChainEntry, ability_chains};
pub use chanters::{ChanterBoard, ChanterEntry};
pub use combat::decay_threat;
pub use combat::{
    REASON_APPEARANCE_GROUP, REASON_DUAL, REASON_MELEE, REASON_MODE, REASON_RANGED, REASON_SHIELD, REASON_TWO_HANDED,
};
pub use combat::{TACTIC_USE_ITEM, Tactic, TacticsData, hostile_to, refresh_tactic_items, restore_tactics, tactics_of};
pub use commands::{
    ATTACK, AnimationStep, CLEARED, COMMAND_COMPLETE, CommandData, DEATHBLOW, EXECUTE_EFFECT, FLAG_PLAYER, FLAG_RUN,
    FLY, INTERACT, INVALID_DATA, JUMP_TO_LOCATION, JUMP_TO_OBJECT, LOOPING, Location, MOVE_AWAY_FROM_OBJECT,
    MOVE_TO_LOCATION, MOVE_TO_OBJECT, MOVE_TO_POINTS, PATH_ACTION_REQUIRED, PLAY_ANIMATION, PlayingAnimation,
    SHEATHING, START_CONVERSATION, SUBACTION_ANIMATION, SUBACTION_CONJURE, SUBACTION_MOVE_POINTS, SUBACTION_PENDING,
    SUBACTION_SWING, SUBACTION_WAIT, SUCCESSFUL, SWITCH_WEAPON_SETS, Subaction, TURN, USE_ABILITY, USE_OBJECT, WAIT,
    mirror_facing, queue_command_back, queue_command_front, queue_player_command,
};
pub use creature::{DEFAULT_SOUND_SET, SOUND_SET, load_sound_set, set_immortal, set_sound_set, sound_set, state_key};
pub use decay::{CorpseDecay, Decays, decay_corpses};
pub use decode::{Fields, op_of};
pub use effects::{
    DEATH_DELAY, DURATION_DEATH, DURATION_INNATE, DURATION_TEMPORARY, EffectData, EngineArguments, Projectile,
    SPAWN_DEAD, TYPE_SIMULATE_DEATH, TYPE_VISUAL_EFFECT, animation_priority, apply_visual_effect, death_shown,
    expire_effects, finish_death, play_death, remove_visual_effects, top_animation_effect, update_execute_effect,
};
pub use events::{
    Dispatched, EventData, Queued, Scripts, controlled_exits_area, dispatch, end_finished_commands, run_event,
};
pub use flee::{fan_step, flee_goal};
pub use follow::{
    ARRIVAL, FollowState, Ground, MOVE_DELAY, Motion, SLOTS, WALKING, flip_sides, follow_update, group_move,
    issue_move, jump_spot, party_after_conversation, party_attack, party_follow, replan, should_move, slot_of,
    would_be, would_be_location,
};
pub use functions::{Functions, arity_of};
pub use game::{Data, ObjectTemplate};
pub use interface::{
    GUI_OPENED, Interface, Popup, QUICKBARS, QUICKSLOTS, QuickSlot, Quickbar, SoundRequest, gui_closed, gui_opened,
    may_autosave, quickslot_usable, set_quickslot,
};
pub use item_props::landed_blow;
pub use items::{
    Holding, ItemData, ItemProps, ItemTemplate, SavedItem, TemplateItem, TemplateItems, destroy_item, equip_item,
    give_placeable_items, give_template_items, make_ammo, restore_item, shot_fired, switch_weapon_set, unequip_item,
};
pub use levelup::{
    ATTRIBUTE_POINTS, ATTRIBUTES, CHARGEN_ASSIGN_ABILITIES, CHARGEN_ASSIGN_ATTRIBUTES, CHARGEN_END, Points,
    SKILL_POINTS, SPECIALIZATION_POINTS, Spending, Step, TALENT_POINTS, plan as plan_level_up,
    points as level_up_points,
};
pub use list_scripts::list_scripts_of;
pub use loot::{
    BACKPACK_MAX, Loot, acquire_all_items, acquire_item, close_container, container_acquire_item, create_items_in,
    fill_body_bag, lootable_body_bag,
};
pub use machine::{Error, Host, Instruction, Machine, Op, Pair, SavedState, Script};
pub use melee_ring::{
    RingWalls, Rings, Stall, creatures_in_ring, in_melee_reach, melee_ring_spot, on_place,
    refresh_bodies as refresh_melee_bodies, sweep as sweep_melee_rings, within_band,
};
pub use modal::{TYPE_SHAPECHANGE, order_modal_off};
pub use objects::{PLACEABLE_ACTION, PLACEABLE_STATE, PLACEABLE_STATE_BEFORE};
pub use party::{
    BAND_PERIOD, GIFT_ITEM, ON_SELECT, ai_level, band, band_of, controlled, deselect, in_pool, join_new_game, leader,
    members as party_members, members_in_order, on_death, party_ai, pool as party_pool, restore_follower_state,
    restore_selected, select, select_all, select_next, selection, set_ai_level, set_band, set_follower_state,
    set_party_ai, set_selection, update_ai_level, update_all_ai_levels, updated as ai_updated,
};
pub use party::{
    approval_records, gift_item, restore_approval, take_approval_notices, take_autosave, take_items_alert,
};
pub use perception::{APPEAR, DEFAULT_RANGE, DISAPPEAR, EYE_HEIGHT, HERO_RANGE, KEEP_RANGE, perceive};
pub use perception::{Survival, SurvivalTables, blocks_sight, perceive_with, refresh_survival, survival};
pub use placement::{Controller, Placed, SafeProbe};
pub use plots::stored as plot_stored;
pub use plots::{FIRST_DEFINED, GET_PLOT, PlotData, PlotFlagData, SET_PLOT};
pub use properties::{
    health_of, property, property_kind, regenerate, restore_dead, restore_passives, restore_property,
};
pub use store::{Refused, StoreData, StoreStock, StoreTemplate};
pub use value::{Engine, Kind, OBJECT_INVALID, Value};
pub use world::{CHAR_TYPE, DAY_MS, GM_CUTSCENE, GM_DIALOG, Journal, JournalEntry, Locals, Object, ObjectType, World};
pub use worldmap::{LOCATION_ACTIVE, LOCATION_NOT_ACTIVE, MapDef, PinDef, TrailDef, WorldMap, merge_loaded_maps};
