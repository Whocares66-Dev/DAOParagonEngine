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

pub mod ai;
pub mod app;
pub mod game;
pub mod game_modes;
pub mod math;
pub mod physics;
pub mod rendering;
pub mod video;
// Stand-ins: each module moved into a folder, under its old flat name until every use is rewritten.
pub use {
    ai::ai_slice, ai::drive, ai::grid_cell, ai::in_way, ai::move_update, ai::movement, ai::multi_move, ai::strafe,
    animation::idle_twitch, app::language, app::time_scale, audio::reverb, audio::sound_set, camera::camera_rig,
    conversation::cutscene, game::approach, game::carrier, game::carry_out, game::cast, game::chanters, game::crafting,
    game::creature_throttle, game::end_shared, game::move_marker, game::performing, game::store, game::swing,
    game::sync, game::traps, game_modes::chargen, game_modes::screens, game_modes::staging, gui::floaty_stats,
    gui::tutorials, physics::object_node, physics::physics_actor, physics::physics_scene, rendering::cloth_wind,
    rendering::display_gamma, rendering::effect_light, rendering::emitter, rendering::emitter_update,
    rendering::frame_effects, rendering::frame_target, rendering::geodesic, rendering::gore, rendering::light,
    rendering::light_camera, rendering::light_choice, rendering::light_group, rendering::material_instance,
    rendering::mesh_particle, rendering::model_node, rendering::particle_orientation, rendering::particle_pull,
    rendering::pillarbox, rendering::random_wave, rendering::remote_material, rendering::scene_object,
    rendering::screenshot, rendering::selection_ring, rendering::shadow_maps, rendering::shadow_partition,
    rendering::speedtree_wind, rendering::splat_object_vertex_pool, rendering::texture_manager, rendering::tree_lod,
    rendering::vignette, rendering::visual_effect, rendering::weapon_trail, video::movie_player,
};
pub(crate) use {game::combat, game::commands, game::creature_update, game::effects, game::items, game::party};
#[cfg(test)]
pub(crate) mod test_support;
pub use math::angle::wrap_degrees;

pub mod animation;
pub mod audio;
pub mod camera;
pub mod ec_string;
mod gui;
pub mod input;
pub mod msvc_sort;
pub mod random;
pub use items::runes;
pub use items::{clear_newly_acquired, get_inventory_size};
pub mod conversation;
pub mod frame;
mod scripting;
mod tables;
mod world;

pub use ai_slice::{MS_PER_SECOND, get_microseconds, secs_of_ms};
pub use chanters::{ChanterBoard, ChanterEntry};
pub use combat::abilities::{
    Abilities, NO_TEMPLATE_ABILITY, SKILL as SKILL_ABILITY, SPELL as SPELL_ABILITY, TALENT as TALENT_ABILITY,
    load_from_struct, load_template_ability_list, load_template_ability_lists,
};
pub use combat::ability::{
    ABILITY_CAST_IMPACT, ABILITY_CAST_START, ABILITY_CORE, ANIMATION_EVENT_ABILITY_IMPACT, AbilityRow, CURRENT_CLASS,
    DISABLED, Flight, ITEM_TYPE, MAX_RANGE, NOT_A_CREATURE, PROJECTILE_LAUNCHED, PROJECTILES_TABLE, REASON_CASTING,
    REASON_DISABLED, REASON_NO_ITEM, REASON_NO_MANA, REASON_NO_STAMINA, RESULT_SUCCESS, Refusal, UseMoves,
    ability_pending, ability_stance, animation_impact, approach_kind, can_use_ability, cast_impact, cast_start,
    check_use_why, conjure_disabled, conjure_effect_ms, conjure_first_run, conjure_seconds, conjure_speed,
    disabled_mask, effect_shown, find_instance, get_ability_gui_info, item_for_use, launch_record, projectile_launched,
    queue_ability_cast_impact, queue_aim_fire_if_seen, reset_cast_record, target_valid, turn_kind, usable, use_item,
    use_moves, use_target, uses_mana,
};
pub use combat::aoe::{
    AoeData, creatures_moved, enter_regions, read_fields as aoe_read_fields, regions_at,
    sync_walk_grid as aoe_sync_walk_grid, update_area_of_effect, walk_grid_stale as aoe_walk_grid_stale,
};
pub use combat::attack::{
    APPEARANCE_RADIUS, ARROW_MASK, ATTACK_IMPACT, ArrowStop, AttackRecord, COMMAND_PENDING, CREATURE_SIGHT_MASK,
    DEATHBLOW_REFUSED, DEFAULT_HEAD, DeathblowChoice, FAILED, Flying, Hand, LEFT_SWING, LONGEST_FLIGHT, MELEE_REACH,
    NO_IGNORE, PLACEABLE_SIGHT_MASK, PLC_AT_DEST_AREA_TAG, RESULT_BLOCKED, RESULT_DEATHBLOW, RESULT_MISS,
    SIGHT_BLOCKING_BASE_TYPE, SIGHT_BLOCKING_DOOR, SightRay, Struck, Swing, SwingTiming, SyncRow, TARGET_DESTROYED,
    TURN_DISABLED, TURN_TOWARD_DONE, TurnRun, ability_projectile, arrow_stopped_by, arrow_sweep_skip, attack_end,
    attack_impact, attack_pending, attack_sight_ray, block_arrow, combat_humanoid, combat_humanoid_look,
    deathblow_choice, deathblow_position, has_los_mask, has_ranged_weapon, head_height, impact_hand, in_ranged_reach,
    in_striking_reach, line_of_sight_passes, line_of_sight_raised, miss_destination, per_space, per_space_of,
    placeable_blocks_sight, placeable_strike_point, point_sight_ray, ranged_flight, ranged_flight_seconds,
    ranged_projectile, ranged_projectile_crust, ranged_range, ranged_run, ranged_sight_offset, ranged_spaces, reach,
    script_placement, sight_cut, sight_ray, sight_ray_from, struck_by_static_ray, swing_is_main_hand,
    swing_run_failure, swing_timing, turn_disabled, turn_toward_run,
};
pub use combat::attack::{
    LUNGE_MS, NO_SHOOTER, PENDING_TURN_BLEND, PENDING_TURN_LEFT, PENDING_TURN_RIGHT, PLAY_REFUSED, PendingTurn,
    attack_pending_turn, forced_result, merge_attack_results, movement_disabled, swing_key, swing_lunge, swing_results,
    turn_attack_wanted, turn_goal, turn_to_object_way, turn_to_point_way,
};
pub use combat::deathblow::{DeathblowHost, DeathblowStarted, deathblow_bind, deathblow_start};
pub use combat::decay::{CorpseDecay, Decays, corpse_fade, decay_corpse_hidden, decay_corpses_shown, get_corpse_limit};
pub use combat::melee_ring::{
    RingAnchor, RingWalls, Rings, Stall, creatures_in_ring, in_melee_reach, melee_place, melee_ring_spot, on_place,
    place_covered_by_circle, point_in_triangle, refresh_melee_ring as refresh_melee_rings, ring_facing, ring_fits,
    sweep as sweep_melee_rings, update_melee_ring_centre, width_in_places, with_own_stamp_lifted, within_band,
};
pub use combat::modal::{
    AbilityGuiAttribute, BlendTreeChange, MODE_NO_INSTANCE, MODE_ON, TYPE_SHAPECHANGE, is_mode_on, order_modal_off,
    order_sees_mode_on, queue_player_command_now,
};
pub use combat::perception::cache_hostility;
pub use combat::perception::creatures_near;
pub use combat::perception::distance_2d;
pub use combat::perception::{APPEAR, DEFAULT_RANGE, DISAPPEAR, EYE_HEIGHT, HERO_RANGE, KEEP_RANGE};
pub use combat::perception::{
    PerceptionFrame, RoomsSeen, Survival, SurvivalTables, begin_perception, blocks_sight, perceive_one,
    rebuild_creature_trees, refresh_survival, survival,
};
pub use combat::projectile_manager;
pub use combat::tactics::{TACTIC_USE_ITEM, Tactic, TacticsData, refresh_tactic_items, restore_tactics, tactics_of};
pub use combat::threat::threat_update;
pub use combat::{CastRecord, Cooldown, set_cooldown};
pub use combat::{
    REASON_APPEARANCE_GROUP, REASON_DUAL, REASON_MELEE, REASON_MODE, REASON_RANGED, REASON_SHIELD, REASON_TWO_HANDED,
};
pub use combat::{ability_open, hostile_to, hostile_to_group, prereq_root, read_int, read_unsigned, set_conjuring};
pub use combat::{gui_ability_record_exists, gui_ability_record_use_type};
pub use commands::animation::{AnimationStep, Blend, PlayRows, PlayingAnimation};
pub use commands::interact;
pub use commands::queue::{
    filter_move_result, move_blocked_by_hold_position, queue_command_back, queue_command_front, queue_new_command,
    queue_player_command,
};
pub use commands::{
    ATTACK, CLEARED, COMMAND_COMPLETE, COMMAND_TURN_Y_SCALE, CommandData, DEATHBLOW, EXECUTE_EFFECT, FLAG_PLAYER,
    FLAG_REGOAL, FLAG_RUN, FLY, INTERACT, INVALID_DATA, JUMP_TO_LOCATION, JUMP_TO_OBJECT, LOOPING, Location,
    MOVE_AWAY_FROM_OBJECT, MOVE_TO_LOCATION, MOVE_TO_OBJECT, MOVE_TO_POINTS, PATH_ACTION_REQUIRED, PLAY_ANIMATION,
    PLAYER_COMMAND_ADDED, SHEATHING, START_CONVERSATION, START_REFUSED_END, SUBACTION_ANIMATION,
    SUBACTION_APPROACH_MELEE, SUBACTION_APPROACH_OBJECT, SUBACTION_APPROACH_POINT, SUBACTION_CAST, SUBACTION_CONJURE,
    SUBACTION_EXECUTE_EFFECT, SUBACTION_MOVE_POINTS, SUBACTION_PENDING, SUBACTION_SWING, SUBACTION_TURN_OBJECT,
    SUBACTION_TURN_POINT, SUBACTION_WAIT, SUCCESSFUL, SWITCH_WEAPON_SETS, Subaction, TURN, USE_ABILITY, USE_OBJECT,
    WAIT, command_turn, current_command_type, mirror_facing,
};
#[cfg(test)]
pub(crate) use creature_update::raise_update_events;
pub use creature_update::{HEARTBEAT2, ROAM_DIST_EXCEEDED};
pub use creature_update::{
    Rustle, ambient_branch, ambient_idle_row, build_foot_down_sound_key, movement_sound_gait, party_byte,
    refresh_hand_item_stealth, refresh_input_effect_groups, refresh_pool_member_state,
    refresh_pool_member_state_in_update, should_play_movement_sound, update_vegetation_sound,
};
pub use effects::animation::{
    DEATH_EFFECTS, EFFECT_KNOCKDOWN, EFFECT_PARALYZE, PoseClip, begin_execute_effect, effect_start_row,
    end_execute_effect, execute_effect_subaction, executing_effect, executing_effect_subactions,
    object_animation_loops, pending_effect, pose_end_row, shows_an_effect, top_effect,
};
pub use effects::animation::{
    SYNC_FLAG_STARTED, SYNC_FLAG_TREE_ADDED, SYNC_FLAG_UNCOLLIDED, SyncEffectRemoved, animation_priority,
    execute_effect_takes_sync_flags, top_animation_effect, try_start_effect_animation, update_execute_effect,
};
pub use effects::death::has_simulate_death;
pub use effects::death::{
    DeathPlay, SPAWN_DEAD, TYPE_SIMULATE_DEATH, death_placement, death_shown, death_step, execute_effect_holds_dead,
    finish_death, get_death_animation, killer_rows, play_death,
};
pub use effects::holder::{
    SUMMON_LINK, has_effect_of_type, is_summoned_creature, saved_effects, summon_effect_object, summon_redirect,
};
pub use effects::paperdoll::{
    FIRE_CRUST_APPEARANCE, FIRE_CRUST_ROW, PAPER_COPY_FLAGS, PAPER_PRESIMULATE, PaperEmitter, paper_copy_flags,
    paper_emitter, paperdoll_effect_rows,
};
pub use effects::projectiles::{
    Projectile, ProjectileArrival, StickHooks, arrive, attach_to_hold_node, drawn_projectile, fly_projectiles,
    stick_in_target,
};
pub use effects::{
    DEATH_DELAY, DURATION_DEATH, DURATION_INNATE, DURATION_INSTANT, DURATION_TEMPORARY, EFFECT as ENGINE_EFFECT,
    EffectData, EngineArguments, FLAG_DISABLE_COMBAT, FLAG_DISABLE_INPUT, FLAG_DISABLE_ITEMS, FLAG_DISABLE_SKILLS,
    FLAG_DISABLE_SPELLS, FLAG_DISABLE_TALENTS, HELD, KeptArrays, TYPE_VISUAL_EFFECT, add_conjure_effect, age_effects,
    apply_requested_effects, apply_visual_effect, common_effect_flags, considers_hostile, effect_counter,
    effects_flags, hold_inactive_effects, on_anim_event_deathblow_damage, on_anim_event_decapitate_vfx,
    remove_visual_effects, restore_effect_counter, select_top_effect_visual, set_effects_active,
    should_start_effect_visual, start_held_visual_effect,
};
pub use end_shared::{CommandEnd, LOADED_LOOK_PARTS, LoadedShots, RootHold};
pub use gui::chains::{
    ChainEntry, SHOW_HEADER_SKILL_TYPE, ability_chains, handle_message_find_ability_chains_message,
    handle_message_hide_ability_header_message, handle_message_show_ability_header_message,
};
pub use gui::levelup::{
    ATTRIBUTE_POINTS, ATTRIBUTES, CHARGEN_ASSIGN_ABILITIES, CHARGEN_ASSIGN_ATTRIBUTES, CHARGEN_AUTOLEVEL, CHARGEN_END,
    Points, SKILL_POINTS, SPECIALIZATION_POINTS, Spending, Step, TALENT_POINTS, plan as plan_level_up,
    points as level_up_points,
};
pub use gui::load_slot::{LOAD_FAILED_TEXT, LoadedSlot, SlotLoad, failed_popup, load_add_in_names};
pub use gui::panels;
pub use gui::system::{
    CellAsk, CellColumn, GUI_FS_COMMAND_ADVANCE_FRAME_DT, GUI_MOVIE_TIME_SCALE, GUI_OPENED, M2daCell, M2daValue,
    go_to_gui_with_follower, gui_closed, gui_external_ability_exists, gui_external_get_current_module_name,
    gui_external_get_number, gui_external_get_value, gui_external_id, gui_external_replace_designer_tags,
    gui_fs_command_advance_frame, gui_fs_command_cell_ask, gui_fs_command_get_2da_value, gui_fs_command_get_item_stat,
    gui_fs_command_get_m2da_value, gui_fs_command_get_num_2da_rows, gui_fs_command_get_tlk_string,
    gui_fs_command_has_ability, gui_fs_command_is_modal_ability_active, gui_fs_command_set_time_scale,
    gui_fs_command_set_value, gui_fs_command_set_value_unicode, gui_fs_command_stop_movie, gui_movie_set_time_scale,
    gui_opened, movie_record_step_dt,
};
pub use party::PARTY_GROUP;
pub use party::is_pickable;
pub use party::restore_state;
pub use party::scene_controlled_list;
pub use party::take_input_group_refreshes;
// The game modes' tables and the fly-cam, fixed and movie modes (GameModes triage): the app's wiring calls them.
pub use gui::mode_effects::{LoadKind, LoadRequest, accepts_load_request};
pub use gui::{FlyCam, ModeSlots, MovieMode, MovieStep, fixed_camera_pose};
// CCArea's X-sorted object list, nearest objects, teams, door pairs and id pool (World triage): the app's wiring
// calls them.
pub use effects::{EFFECT_TYPE_AOE, held_pictures, s_effects_holder_create_visual, visual_of};
// A saved game's rules over plain records (#392): the app copies the shim's records into them and back.
pub use combat::tactics::SAVED_NO_OBJECT;
pub use commands::saved::{DataArrays, LiveSubactions, SavedCommand};
pub use gui::explore_actions::{
    AbilityOrder, ActionHost, CURSOR_ATTACK, CURSOR_CHEST, CURSOR_CONVERSE, CURSOR_EXAMINE, CURSOR_INVALID,
    CURSOR_STANDARD, KIND_ATTACK, KIND_DESELECT, KIND_INVALID, KIND_ITEM, KIND_NONE, KIND_SELECT, KIND_TALK, KIND_USE,
    creature_cursor_name, game_mode_explore_use_ability, get_object_cursor_name, get_primary_action_kind,
    get_secondary_action_kind, hostile_target_of_creature, is_hostile, perform_action_on_target,
    perform_primary_action, perform_secondary_action, perform_use_object, select_hostile_under_cursor, use_ability,
};
pub use gui::explore_targeting::{ScriptTarget, auto_level_up_party};
pub use gui::functions::set_load_hint;
pub use gui::quickbar::{
    QUICKBARS, QUICKSLOTS, QuickSlot, Quickbar, game_mode_explore_handle_message_set_quickslot_message,
    handle_message_set_quickslot_message, handle_message_switch_weapon_set_message, quickslot_usable,
    rebuild_movie_quick_slots, set_quickslot, set_selected_char, update_quickbar_usable, update_quickbars,
    update_quickbars_in_client_update,
};
pub use gui::quickbar::{SavedQuickbarState, SavedQuickslot, load_quickbars, save_quickbars, save_quickbars_state};
pub use gui::sound::{
    MUSIC_VOLUME_TRIGGER, SOUND_ACTIVE, SOUND_PLAYING, SoundRequest, gui_fs_command_play_gui_sound,
    gui_fs_command_play_sound, gui_fs_command_stop_gui_sound, play_gui_sound,
};
pub use gui::target_cycle::{
    AreaObjectsIterator, Candidate, TARGET_RADIUS, TargetRule, get_targeting_start_object_id,
    handle_message_activate_analog_target_mode_message, handle_message_activate_linear_target_mode_message,
    handle_message_select_next_creature_target_message, handle_message_select_next_hostile_target_message,
    handle_message_select_next_usable_object_message, handle_message_select_previous_creature_target_message,
    handle_message_select_previous_hostile_target_message, handle_message_select_previous_usable_object_message,
    select_target, step_sorted_target,
};
pub use gui::views;
pub use gui::worldmap::{
    LOCATION_ACTIVE, LOCATION_NOT_ACTIVE, Map, MapDef, PinDef, SavedPinDetails, TRAVEL_STATE_EVENT, TrailDef, WorldMap,
    merge_loaded_maps,
};
pub use gui::{
    AlertRequest, ConversationRequest, FloatyRequest, GameMode, Interface, Popup, QuestBanner, QuestNotice,
    may_autosave,
};
pub use gui::{explore_targeting as targeting_rules, portrait, system as gui_rules, worldmap as worldmap_rules};
pub use gui::{floaty as floaty_layer, scenes, tree as gui_tree};
pub use gui::{hero_stats, paperdoll as gui_paperdoll, screens as gui_screens};
pub use items::can_use::{
    EquipmentLayout, NO_ITEM_ABILITY, RESTRICTION, RequirementsCreature, equipment_layout, get_item_requirements,
    get_item_requirements_ids, has_item_ability, ignores_requirements, item_requirement, item_restriction_answer,
    meets_item_property_condition, meets_item_requirement, quickbar_locked_out, requirement_count,
};
pub use items::item_props::landed_blow;
pub use items::loot::{
    BACKPACK_MAX, Loot, acquire_all_items, acquire_item, close_container, container_acquire_item, create_items_in,
    fill_body_bag, lootable_body_bag,
};
pub use items::saved::{
    Holding, SavedInventory, SavedItem, inventory_load, position_to_location, restore_item, tag_of,
};
pub use items::saved::{saved_property_vfx, saved_subitems};
pub use items::{
    GuiItemMove, ItemData, ItemProps, ItemTemplate, NO_ON_HIT_PROPERTY, PropertyVfx, SLOT_MAIN, SLOT_OFFHAND,
    TemplateItem, TemplateItems, destroy_item, drop_item_gui, equip_item, equip_item_gui, equip_sound_row,
    give_placeable_items, give_template_items, make_ammo, move_lone_off_hands, repair_item_gui, shot_fired,
    switch_weapon_set, unequip_item, unequip_item_gui, unequip_sound_row,
};
pub use party::flee::{choose_away_goal, fan_step, flee_goal};
pub use party::follow::{
    ARRIVAL, CLICK_SOUND, CLICK_SOUND_INDEX, FollowState, Ground, MOVE_DELAY, Motion, MovePressed, SLOTS, WALKING,
    flip_sides, follow_update, get_follower_would_be_location, group_move, issue_move, jump_spot, move_click,
    move_destination, party_after_conversation, party_follow, place_in_party_formation,
    place_near_controlled_in_formation, replan, should_move, slot_of, slot_offset, would_be,
};
pub use party::item_abilities::{ItemInstance, has_ability_source};
pub use party::names::{
    BACKGROUND_DEFAULTS, DOG_NAME_COLUMN, PartyNames, background_defaults_index, set_hero as set_party_hero,
};
pub use party::selection::{
    CHAR_RECORD_OPENED, DEFAULT_PLAYER, DRAG_SELECT_BEGIN, DragSelect, NO_DRAG_START, PARTY_MONEY_CHANGED,
    PICKER_TINT_COLOUR, PICKER_UNAVAILABLE_TINT, PickerEntry, STAGE_NO_ROW_KEY, StoredItem, adjacent_member,
    announce_money, append_to_selection, attack_target, begin_drag_select, char_record_opened, common_attack_target,
    controlled_area, create_hero, crust_step, current_area, drag_select_corners, event_passed, forget_stored_item,
    gui_character_record_on_show, hero_template, is_object_in_member_room, load_from_savegame, member_rooms,
    order_stage_entries, party_picker_entries, raise_entry_events, rebuild_drag_selection, refresh_tint,
    select_adjacent_character, select_all_controllable, selection_filtered, set_opening_poses, set_selection_list,
    set_tint, take_money_changed, update_selected_target_marker,
};
pub use party::{
    BAND_PERIOD, CYCLE_NEXT, CYCLE_PREVIOUS, GIFT_ITEM, ON_SELECT, PartyBar, PartyWritten, SELECTION_CLICK,
    add_non_party_follower, ai_level, away as scene_away, band, band_of, client_listed, controlled, controller_drawn,
    creature_show_distance, deselect, draw_alpha, drawn, follower_state as follower_state_of,
    for_script_get_follower_approval, for_script_set_controllable, for_script_set_follow_party_leader,
    for_script_set_follower_locked, for_script_set_follower_sub_state, in_camp, in_pool, in_scene,
    is_non_party_follower, join_new_game, leader, load_from_struct_active, members as party_members, members_in_order,
    on_death, party_ai, party_bar, pool as party_pool, restore_follower_state, restore_selected, scene_alpha, select,
    select_all, select_next, selection, set_ai_level, set_band, set_follower_state, set_party_ai, set_selection,
    set_visible, shown_at, tick_scene, update_ai_level, update_all_ai_levels, updated as ai_updated,
    write_to_save as party_write_to_save,
};
pub use party::{
    adopt_party, handle_message_select_party_member_index_message,
    handle_message_select_party_member_under_cursor_message, handle_message_toggle_hold_party_message,
    handle_message_toggle_run_walk_message, travelling,
};
pub use party::{
    approval_records, gift_item, restore_approval, take_alert_requests, take_approval_notices, take_autosave,
    take_items_alert, take_level_up_notices, take_post_campaign_save,
};
pub use scripting::commands as script_commands;
pub use scripting::decode::{Fields, op_of};
pub use scripting::events::{
    Dispatched, EventData, Queued, Scripts, controlled_exits_area, dispatch, dispatch_budgeted, end_finished_command,
    run_event,
};
pub use scripting::functions::{Functions, NO_PERM_DEATH_CLEAR, arity_of};
pub use scripting::list_scripts::list_scripts_of;
pub use scripting::machine::{Error, Host, Instruction, Machine, Op, Pair, SavedState, Script};
pub use scripting::strings::{atol, wcstod_f32, wcstol};
pub use scripting::value::{Engine, Kind, OBJECT_INVALID, Value};
pub use store::{Refused, SavedStoreState, StoreData, StoreStock, StoreTemplate, store_load_from_struct};
pub use tables::{TABLE_APPEARANCE, TABLE_GLOBAL, global_float, gui_get_2da_cell_as_string, number_text};
pub use world::NO_MODEL;
pub use world::area as area_rules;
pub use world::area_index;
pub use world::properties::{saved_base, saved_own_properties};
pub use world::{Pictures, set_object_active};
pub use world::{SavedVar, set_gender};
// The game modes' enter, leave and load rules (GameModes triage, second pass): the app's mode hosts call them.
pub use gui::mode_effects;

pub use combat::{HEALTH, MANA_STAMINA};
pub use world::codex::{
    CODEX_GROUP_NAME_COLUMN, CODEX_GROUP_SET_COLUMN, CODEX_GROUP_TABLE, CODEX_UPDATED_EVENT, Codex, CodexAlert,
    CodexUpdate,
};
pub use world::creature::{
    DEFAULT_SOUND_SET, DrawnHand, IGNORES_2DA_PROBABILITIES, MODEL_LEVEL_SWAPPED, MODEL_LOADED, Recheck, SOUND_SET,
    TEMPLATE_DRAWN, WEAPON_RECORD, equip_animation_event, hand_drawn, handle_message_set_sound_set_message,
    ignores_2da_probabilities, load_sound_set, on_created, on_model_loaded, recheck_instant, recheck_weapons_drawn,
    refresh_wielded_weapons, restore_immortal, set_ignores_2da_probabilities, set_immortal, set_sound_set,
    set_weapons_drawn, sound_set, state_key, update_weapon_trees, weapon_style, weapons_drawn,
};
pub use world::creature::{
    appearance_has_turn_attacks, area_by_x, can_bleed, creature_should_show_interactive_effect, get_minimap_flags,
    has_paralyze_effect, has_poison_effect, holder_emits, refresh_shown_in_room, resume_after_cutscene,
    set_animation_paused, set_class_rank, set_is_statue, set_shown_in_room, shown_in_its_room, shown_in_room,
    suspend_for_cutscene, within_camera_range,
};
pub use world::destroy;
pub use world::doors;
pub use world::game::{Data, ObjectTemplate, PlaceableTransition};
pub use world::interact as use_rules;
pub use world::level_files;
pub use world::objects::placeables::{
    DOOR_OPEN_MASK, Shapes, is_pickable as placeable_is_pickable, is_usable_now, placeable_animation_done,
    placeable_shapes, set_collision_blocking, shapes_of,
};
pub use world::objects::placeables::{
    IS_BODY_BAG, ModelNode, USE_POINT_NODE, action_unless_plot, can_perform_placeable_action, jump_point_of_placeable,
    model_top_height, node_point, patch_covers, placeable_ai_update, placeable_set_facing_angle,
    placeable_should_show_interactive_effect, placeable_update_turn, read_fields as placeable_read_fields,
    set_is_body_bag, update_ai_level as placeable_update_ai_level, use_points_of_model,
};
pub use world::objects::plot_actions::{
    ARMY_INFO_DEFAULT_COUNT, USE_PLOT_ACTION, handle_message_use_plot_action_message, use_plot_action_event,
};
pub use world::objects::shapes::in_cone_2d;
pub use world::objects::{
    PLACEABLE_ACTION, PLACEABLE_STATE, PLACEABLE_STATE_BEFORE, PLACEABLE_TRANSITION, creature_get_height, get_height,
};
pub use world::placement::{
    Contact, Controller, Disc, Placed, RAY_LIFT, SafeProbe, SafeSearch, segment_clear_of_creatures,
};
pub use world::plots::PLOT_GROUP_TYPE;
pub use world::plots::read_from_save as read_journal_from_save;
pub use world::plots::stored as plot_stored;
pub use world::plots::{
    FIRST_DEFINED, GET_PLOT, PLOT_COMPLETED, PLOT_RESOURCE_EXTENSION, PlotData, PlotFlagData, SET_PLOT, find_plot,
    load_plot_resources, load_plot_resources_takes, plot_manager_load, root_plot_of, sorted,
};
pub use world::properties::TreeOrder;
pub use world::properties::{
    CreatureAttribute, SavedProperties, SavedProperty, health_of, heroic_properties_saved, is_own_property,
    load as load_properties, load_property_rows, party_properties_saved, property, property_ids, property_kind,
    refresh_creature_attribute, regenerate_one, regeneration_of, restore_dead, restore_heroic_property,
    restore_party_property, restore_passives, restore_property, restore_regeneration, save_to_struct, tick_cooldowns,
    update_can_level_up, write_to_save as properties_write_to_save,
};
pub use world::properties::{property_current, property_total, saved_current, saved_modifier};
pub use world::rooms as room_rules;
pub use world::rooms::RoomMask;
pub use world::transition;
pub use world::{
    CHAR_TYPE, COPPERS_PER_GOLD, COPPERS_PER_SILVER, ConversationGlobals, DAY_MS, DAY_SECONDS, Denominations,
    EngineData, HolderEffects, Journal, JournalEntry, JournalWritten, LEVEL_1_UNAVAILABLE, LOCATION_EVENT,
    LOD_CLASS_CONSTRUCTED, LOD_CLASS_LEFT, LOD_CLASS_PARTY, LocalKind, Locals, MODEL_LEVELS, Object, ObjectTimer,
    ObjectType, PLOT_GROUP_UNSET, PlotGroup, ReadEvent, ReadScriptEvent, SAVED_DATA_EVENTS, SAVED_PLAIN_EVENTS,
    SCRIPT_EVENT, UNSORTED_QUESTS_NAME, Vars, World, WrittenEvent, add_to_object_lists, forced_unavailable_levels,
    seconds_to_day_milliseconds, seconds_to_days, subtract_times, update_denominations, world_timer,
};
