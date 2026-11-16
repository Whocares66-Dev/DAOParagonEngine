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
pub mod gui;
pub mod input;
pub mod msvc_sort;
pub mod random;
pub use items::runes;
pub use items::{clear_newly_acquired, get_inventory_size};
pub mod conversation;
pub mod frame;
pub mod scripting;
pub mod world;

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

// --- tables
// The numbers of the m2da tables the rules read (DAOLib dev/gda_tables.csv), once.

/// abi_base (Abilities), m2da_base's table 1.
pub(crate) const TABLE_ABILITIES: i32 = 1;
/// apr_base (the appearances), table 2 (`PUSH 0x2` before `CRules::GetString` at 0x006A0990 in `SetSoundMaterials`).
pub const TABLE_APPEARANCE: i32 = 2;
/// The global table (`CRules::GetGlobalFloat` 0x00A2CD70 reads table 0x69, 105) as `Data` answers it.
pub const TABLE_GLOBAL: i32 = 105;

/// `CRules::GetGlobalFloat(row, column_hash, default)`: the float cell of the global table, the default where the table or the
/// cell is missing.
pub fn global_float(data: Option<&dyn crate::world::game::Data>, row: i32, column_hash: i32, default: f32) -> f32 {
    data.and_then(|d| d.m2da_float_hashed(TABLE_GLOBAL, column_hash, row))
        .unwrap_or(default)
}

/// A numeric cell's text: `%f` for a float column (0x0051C603), else `%d`.
pub fn number_text(value: f64, float: bool) -> String {
    if float {
        format!("{value:.6}")
    } else {
        format!("{}", value as i64)
    }
}

/// `Gui_Get2DACellAsString` 0x0051C580: a table cell's text, by its column's type. A number is an int (type 1,
/// `ForScript_IntToString` 0x004C2B10 at 0x0051C5D2), a bool (type 3, 0 or 1, 0x0051C631) or, with `float`, a float (type
/// 2, `ForScript_FloatToString` 0x004C2B80 at 0x0051C603, `%f`) ([`number_text`]). A text is a string or a resource (types 0
/// and 4, slot +0x30 at 0x0051C656), unchanged. A cell of neither, any other type, writes nothing (0x0051C646).
pub fn gui_get_2da_cell_as_string(number: Option<f64>, text: Option<&str>, float: bool) -> Option<String> {
    match (number, text) {
        (Some(v), _) => Some(number_text(v, float)),
        (_, Some(t)) => Some(t.to_owned()),
        _ => None,
    }
}

#[cfg(test)]
mod tables_tests {
    use super::*;
    use crate::world::game::Data;

    /// Tables holding the float cells given, by table, column hash and row; nothing else.
    struct Cells(Vec<(i32, i32, i32, f32)>);

    impl Data for Cells {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn m2da_float_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<f32> {
            self.0
                .iter()
                .find(|c| (c.0, c.1, c.2) == (table, column_hash, row))
                .map(|c| c.3)
        }
    }

    /// `CRules::GetGlobalFloat` (0x00A2CD70) reads table 0x69 alone (`PUSH 0x69` at 0x00A2CD78): another table's cell at the same
    /// row and column hash is not answered.
    #[test]
    fn get_global_float_0x00a2cd70_reads_the_global_table_alone() {
        assert_eq!(TABLE_GLOBAL, 0x69);
        let other = Cells(vec![(TABLE_GLOBAL + 1, 7, 3, 9.0)]);
        assert_eq!(global_float(Some(&other), 3, 7, 1.5), 1.5);
    }

    /// `CRules::GetGlobalFloat` (0x00A2CD70): the cell at the row and column hash given, written over the default by the table's
    /// getter (slot +0x24, 0x00A2CD99), is returned; the row and the hash are not swapped.
    #[test]
    fn get_global_float_0x00a2cd70_answers_the_cell() {
        let data = Cells(vec![(TABLE_GLOBAL, 7, 3, 9.0), (TABLE_GLOBAL, 3, 7, 4.0)]);
        assert_eq!(global_float(Some(&data), 3, 7, 1.5), 9.0);
        assert_eq!(global_float(Some(&data), 7, 3, 1.5), 4.0);
    }

    /// `CRules::GetGlobalFloat` (0x00A2CD70): with no global table (the JZ at 0x00A2CD81) or no such cell (the getter leaves the
    /// argument), the default as given.
    #[test]
    fn get_global_float_0x00a2cd70_answers_the_default_without_the_cell() {
        assert_eq!(global_float(None, 3, 7, 1.5), 1.5);
        let data = Cells(vec![(TABLE_GLOBAL, 7, 3, 9.0)]);
        assert_eq!(global_float(Some(&data), 4, 7, -2.0), -2.0);
        assert_eq!(global_float(Some(&data), 3, 8, 0.0), 0.0);
    }

    /// `Gui_Get2DACellAsString` 0x0051C580: an int cell (type 1) is written by `ForScript_IntToString` (0x0051C5D2) as plain
    /// signed decimal: no padding, no '+', no decimals.
    #[test]
    fn gui_get_2da_cell_as_string_writes_an_int_in_decimal() {
        assert_eq!(
            gui_get_2da_cell_as_string(Some(42.0), None, false).as_deref(),
            Some("42")
        );
        assert_eq!(
            gui_get_2da_cell_as_string(Some(-7.0), None, false).as_deref(),
            Some("-7")
        );
        assert_eq!(gui_get_2da_cell_as_string(Some(0.0), None, false).as_deref(), Some("0"));
    }

    /// `Gui_Get2DACellAsString` 0x0051C580: a float cell (type 2) is written by `ForScript_FloatToString` with `%f`
    /// (0x0051C603): '-' only when negative, exactly six decimals, a whole value included.
    #[test]
    fn gui_get_2da_cell_as_string_writes_a_float_with_six_decimals() {
        assert_eq!(
            gui_get_2da_cell_as_string(Some(1.5), None, true).as_deref(),
            Some("1.500000")
        );
        assert_eq!(
            gui_get_2da_cell_as_string(Some(2.0), None, true).as_deref(),
            Some("2.000000")
        );
        assert_eq!(
            gui_get_2da_cell_as_string(Some(-0.25), None, true).as_deref(),
            Some("-0.250000")
        );
    }

    /// `Gui_Get2DACellAsString` 0x0051C580: a bool cell (type 3) is written as "1" when set and "0" when not (SETNZ at
    /// 0x0051C631, then `ForScript_IntToString`).
    #[test]
    fn gui_get_2da_cell_as_string_writes_a_bool_as_one_or_zero() {
        assert_eq!(gui_get_2da_cell_as_string(Some(1.0), None, false).as_deref(), Some("1"));
        assert_eq!(gui_get_2da_cell_as_string(Some(0.0), None, false).as_deref(), Some("0"));
    }

    /// `Gui_Get2DACellAsString` 0x0051C580: a string or resource cell (types 0 and 4, slot +0x30 at 0x0051C656) is written as
    /// its own text, unchanged: spaces, case and a numeric-looking text kept.
    #[test]
    fn gui_get_2da_cell_as_string_writes_a_text_as_it_is() {
        assert_eq!(
            gui_get_2da_cell_as_string(None, Some("Gen_Im Sword"), false).as_deref(),
            Some("Gen_Im Sword")
        );
        assert_eq!(
            gui_get_2da_cell_as_string(None, Some("1.5"), false).as_deref(),
            Some("1.5")
        );
        assert_eq!(gui_get_2da_cell_as_string(None, Some(""), false).as_deref(), Some(""));
    }

    /// `Gui_Get2DACellAsString` 0x0051C580: the column's type, not the value, decides the text (0x0051C5AC, 0x0051C5DC): the
    /// same whole value is "3" in an int column and "3.000000" in a float column.
    #[test]
    fn gui_get_2da_cell_as_string_writes_by_the_column_type_not_the_value() {
        assert_eq!(gui_get_2da_cell_as_string(Some(3.0), None, false).as_deref(), Some("3"));
        assert_eq!(
            gui_get_2da_cell_as_string(Some(3.0), None, true).as_deref(),
            Some("3.000000")
        );
    }

    /// `Gui_Get2DACellAsString` 0x0051C580: a cell of no known type (preset -1 at 0x0051C59E, or past 4) writes nothing
    /// (the JNZ at 0x0051C646 to the return).
    #[test]
    fn gui_get_2da_cell_as_string_writes_nothing_for_another_type() {
        assert_eq!(gui_get_2da_cell_as_string(None, None, false), None);
        assert_eq!(gui_get_2da_cell_as_string(None, None, true), None);
    }
}

// --- ec_string
// The engine's wide string helpers (`ECBase::ECString`) that Paragon's text goes through as the exe's does.

/// The set most of `ECString::Trim`'s callers pass (the wide string at 0x00ADEE0C: a space and a tab), among them
/// `HandleMessage_InvokeCallbackMessage` (0x0060ED90), `GdaTables::LoadAnimNames` (0x005CB5C2),
/// `CCVisualEffect::LoadFromRow` (0x007EA809) and `SaveLoadProxy::RefreshHeroes` (0x006CFB60).
pub const SPACE_AND_TAB: [char; 2] = [' ', '\t'];

/// `ECBase::ECString::Trim` (0x004C3310): the text from its first character not in `chars` (`find_first_not_of(chars, 0)`,
/// 0x004C10C0 at 0x004C3325) through its last one (`find_last_not_of(chars, npos)`, 0x004C1120 at 0x004C3331), cut by
/// `substr(first, last + 1 - first)` (0x004C3250 at 0x004C3348). Only the ends are cut; what lies between is kept as it
/// is. An empty set cuts nothing (0x004C06E0 answers the first position when the set's length is 0, 0x004C0736).
///
/// Where every character is in the set (the empty text among them) both searches answer npos, and `substr(npos, 1)` is
/// past the text's end: the exe's `substr` throws `std::out_of_range` there. That is `None`. The first search alone
/// decides it (0x004C06E0 answers -1 at 0x004C0770, which no text's length reaches), whatever the second answers.
/// 0x004C3250 is `std::wstring::substr` by the decompile's name for the call at 0x004C3348, the one `console_execute`
/// meets at 0x00842678. [I: 0x004C1120 is known here by its shape only, 0x004C10C0's twenty instructions over
/// 0x004C0780 where that one is over 0x004C06E0, called with npos: the library's `find_last_not_of`.]
///
/// The exe compares UTF-16 units; the sets its callers pass are ASCII, which no surrogate pair or multi-byte character
/// holds, so cutting a `str` at chars gives the same text.
pub fn trim<'a>(text: &'a str, chars: &[char]) -> Option<&'a str> {
    let first = text.find(|c| !chars.contains(&c))?;
    let last = text.rfind(|c| !chars.contains(&c))?;
    let end = last + text[last..].chars().next().map_or(0, char::len_utf8);
    Some(&text[first..end])
}

/// The set `ECString::RemoveInvalidCharacters` (0x004C3CF0) keeps where it keeps the case: `A-Za-z0-9` (the wide string
/// at 0x00AF0300).
pub const CASED_CHARACTERS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

/// The set `ECString::RemoveInvalidCharacters` (0x004C3CF0) keeps where it lowercases: `a-z0-9'_-`, the wide string the
/// function copies into its own set when `lowercase` is set (the decompile's literal; [I: its address is not in the
/// packet's disassembly, which ends at 0x004C3D2E]).
pub const LOWERCASE_CHARACTERS: &str = "abcdefghijklmnopqrstuvwxyz0123456789'_-";

/// What `addAtDot` adds to the set of `ECString::RemoveInvalidCharacters` (0x004C3CF0): `@` and `.`, the dword 0x002E0040
/// the function stores at the set's end.
pub const AT_DOT_CHARACTERS: &str = "@.";

/// What `addPunctuation` adds to the set of `ECString::RemoveInvalidCharacters` (0x004C3CF0): `.`, `'`, `,`, `_`, `-` and a
/// space, the dwords 0x0027002E, 0x005F002C and 0x0020002D the function stores at the set's end.
pub const PUNCTUATION_CHARACTERS: &str = ".',_- ";

/// `ECBase::ECString::RemoveInvalidCharacters` (0x004C3CF0): the text with every character not in the set dropped. The
/// set is [`LOWERCASE_CHARACTERS`] where `lowercase` is set, else [`CASED_CHARACTERS`], with [`AT_DOT_CHARACTERS`] after
/// it for `add_at_dot` and [`PUNCTUATION_CHARACTERS`] after that for `add_punctuation`. With `lowercase`, each `A` to `Z`
/// (above 0x40 and below 0x5B) is first made its lowercase letter (+0x20); no other character's case is touched, so an
/// uppercase letter not ASCII is dropped. The rest keep their order.
///
/// The exe asks `wcschr(set, c)` of each character, and `wcschr` finds the set's terminator for a NUL: a NUL in the text
/// is kept. The exe goes over UTF-16 units; no set holds a surrogate, so a character beyond the BMP is dropped whole as
/// here. The bool it answers is no caller's: each one reads the edited text only (`ModuleInfo::LoadFromCif` 0x005D78BA,
/// `SaveGame::Write` 0x00646377, `SaveGame::MakeNewHeroFolderName` 0x00645B15).
pub fn remove_invalid_characters(text: &str, lowercase: bool, add_at_dot: bool, add_punctuation: bool) -> String {
    let base = if lowercase {
        LOWERCASE_CHARACTERS
    } else {
        CASED_CHARACTERS
    };
    text.chars()
        .map(|c| {
            if lowercase && c.is_ascii_uppercase() {
                c.to_ascii_lowercase()
            } else {
                c
            }
        })
        .filter(|&c| {
            c == '\0'
                || base.contains(c)
                || (add_at_dot && AT_DOT_CHARACTERS.contains(c))
                || (add_punctuation && PUNCTUATION_CHARACTERS.contains(c))
        })
        .collect()
}

#[cfg(test)]
mod ec_string_tests {
    use super::*;

    /// 0x004C3310: the start is cut up to the first character not in the set (`find_first_not_of(chars, 0)`, 0x004C10C0).
    #[test]
    fn trim_cuts_set_characters_at_the_start() {
        assert_eq!(trim("  \tname", &SPACE_AND_TAB), Some("name"));
    }

    /// 0x004C3310: the end is cut back to the last character not in the set (`find_last_not_of(chars, npos)`, 0x004C1120;
    /// the count `last + 1 - first`, 0x004C3336-0x004C333D).
    #[test]
    fn trim_cuts_set_characters_at_the_end() {
        assert_eq!(trim("name\t  ", &SPACE_AND_TAB), Some("name"));
        assert_eq!(trim(" \tn\t ", &SPACE_AND_TAB), Some("n"));
    }

    /// 0x004C3310: what lies between the first and the last character not in the set is kept as it is (substr 0x004C3250).
    #[test]
    fn trim_keeps_set_characters_between_the_ends() {
        assert_eq!(trim(" a \t b ", &SPACE_AND_TAB), Some("a \t b"));
    }

    /// 0x004C06E0 compares each character with every one of the set: any of them, in any order, is cut.
    #[test]
    fn trim_cuts_any_character_of_the_set_in_any_mix() {
        assert_eq!(trim("xyyxabcyx", &['x', 'y']), Some("abc"));
        assert_eq!(trim("\t \t a \t ", &SPACE_AND_TAB), Some("a"));
    }

    /// 0x004C3310 with the callers' set (0x00ADEE0C, a space and a tab): a newline or carriage return is not cut.
    #[test]
    fn trim_cuts_nothing_outside_the_set() {
        assert_eq!(trim("\n a \r", &SPACE_AND_TAB), Some("\n a \r"));
        assert_eq!(trim(" \r\na\n\t", &SPACE_AND_TAB), Some("\r\na\n"));
    }

    /// 0x004C3310: a text with no set character at either end comes back whole.
    #[test]
    fn trim_answers_the_whole_text_when_no_end_is_in_the_set() {
        assert_eq!(trim("a b", &SPACE_AND_TAB), Some("a b"));
    }

    /// 0x004C06E0 with a set of length 0 answers the start position (0x004C0736): an empty set cuts nothing.
    #[test]
    fn trim_with_an_empty_set_cuts_nothing() {
        assert_eq!(trim(" a ", &[]), Some(" a "));
    }

    /// 0x004C3310: a text of only set characters, or none, leaves both searches at npos, and `substr(npos, 1)` (0x004C3348)
    /// throws `std::out_of_range`.
    #[test]
    fn trim_of_only_set_characters_or_nothing_is_none() {
        assert_eq!(trim(" \t \t", &SPACE_AND_TAB), None);
        assert_eq!(trim("", &SPACE_AND_TAB), None);
        assert_eq!(trim("", &[]), None);
    }

    /// 0x004C3CF0 with (false, false, false): the set is `A-Za-z0-9` (0x00AF0300); a space, a mark and a letter not ASCII
    /// are dropped.
    #[test]
    fn cased_set_keeps_only_ascii_letters_and_digits() {
        assert_eq!(remove_invalid_characters("Blank two", false, false, false), "Blanktwo");
        assert_eq!(
            remove_invalid_characters("Lyna's save #3!", false, false, false),
            "Lynassave3"
        );
        assert_eq!(remove_invalid_characters("Zoë_-@.,é", false, false, false), "Zo");
        assert_eq!(
            remove_invalid_characters(CASED_CHARACTERS, false, false, false),
            CASED_CHARACTERS
        );
    }

    /// 0x004C3CF0: each removal shifts the rest down one place, so what is kept keeps its order and, without `lowercase`,
    /// its case.
    #[test]
    fn kept_characters_keep_their_order_and_case() {
        assert_eq!(remove_invalid_characters("a!B?c D", false, false, false), "aBcD");
        assert_eq!(remove_invalid_characters("!!x!!", false, false, false), "x");
    }

    /// 0x004C3CF0 with `lowercase`: each `A` to `Z` (above 0x40, below 0x5B) gets +0x20 before the set is asked.
    #[test]
    fn lowercase_lowers_ascii_capitals() {
        assert_eq!(remove_invalid_characters("ABCXYZ", true, false, false), "abcxyz");
        assert_eq!(remove_invalid_characters("MiXeD9", true, false, false), "mixed9");
        // '@' (0x40) and '[' (0x5B) lie just outside the range and are not shifted to '`' and '{'.
        assert_eq!(remove_invalid_characters("@[", true, false, false), "");
    }

    /// 0x004C3CF0 with `lowercase`: the set is `a-z0-9'_-`, so the apostrophe, underscore and hyphen are kept, which the
    /// cased set drops.
    #[test]
    fn lowercase_set_keeps_apostrophe_underscore_and_hyphen() {
        assert_eq!(
            remove_invalid_characters("O'Neil_x-1 .,", true, false, false),
            "o'neil_x-1"
        );
        assert_eq!(remove_invalid_characters("'_-", false, false, false), "");
        assert_eq!(
            remove_invalid_characters(LOWERCASE_CHARACTERS, true, false, false),
            LOWERCASE_CHARACTERS
        );
    }

    /// 0x004C3CF0 with `lowercase`: only ASCII capitals are lowered; `É` stays as it is, is in no set, and is dropped.
    #[test]
    fn lowercase_drops_capitals_not_ascii() {
        assert_eq!(remove_invalid_characters("ÉlanÄ", true, false, false), "lan");
    }

    /// 0x004C3CF0 with `addAtDot`: `@` and `.` (0x002E0040) join the set, with either base set.
    #[test]
    fn add_at_dot_keeps_at_and_dot() {
        assert_eq!(
            remove_invalid_characters("me@x.org, ok", false, true, false),
            "me@x.orgok"
        );
        assert_eq!(remove_invalid_characters("Me@X.cif", true, true, false), "me@x.cif");
        assert_eq!(
            remove_invalid_characters(AT_DOT_CHARACTERS, false, true, false),
            AT_DOT_CHARACTERS
        );
    }

    /// 0x004C3CF0 with `addPunctuation`: `.`, `'`, `,`, `_`, `-` and a space (0x0027002E, 0x005F002C, 0x0020002D) join
    /// the set; `@` does not.
    #[test]
    fn add_punctuation_keeps_its_marks_and_the_space() {
        assert_eq!(
            remove_invalid_characters("A b, c'd_e-f.g@!", false, false, true),
            "A b, c'd_e-f.g"
        );
        assert_eq!(
            remove_invalid_characters(PUNCTUATION_CHARACTERS, false, false, true),
            PUNCTUATION_CHARACTERS
        );
    }

    /// 0x004C3CF0: the additions stack, the base set then `@.` then the punctuation.
    #[test]
    fn both_additions_stack() {
        assert_eq!(remove_invalid_characters("A@b. c,d!#", false, true, true), "A@b. c,d");
        assert_eq!(remove_invalid_characters("A@B. C!", true, true, true), "a@b. c");
    }

    /// 0x004C3CF0 asks `wcschr(set, c)`, which finds the set's terminator for a NUL: a NUL in the text is kept.
    #[test]
    fn a_nul_is_kept() {
        assert_eq!(remove_invalid_characters("a\0b!", false, false, false), "a\0b");
        assert_eq!(remove_invalid_characters("\0", true, false, false), "\0");
    }

    /// 0x004C3CF0 puts nothing in place of what it drops: a text with nothing valid comes back empty, as does the empty
    /// text (the early return at 0x004C3D15).
    #[test]
    fn nothing_valid_leaves_the_text_empty() {
        assert_eq!(remove_invalid_characters("..!? ", false, false, false), "");
        assert_eq!(remove_invalid_characters("", false, false, false), "");
        assert_eq!(remove_invalid_characters("", true, true, true), "");
    }

    /// 0x004C3CF0 goes over UTF-16 units, and no set holds a surrogate: a character beyond the BMP is dropped whole.
    #[test]
    fn characters_beyond_the_bmp_are_dropped_whole() {
        assert_eq!(remove_invalid_characters("a😀b", false, false, true), "ab");
    }

    // `String::ToLowerAscii` (0x004C3970) is Paragon's `str::to_ascii_lowercase` at each of its callers' ports
    // (`load_anim_names`, `find_follower_ani_hack_entry`, `items`' column hash, `is_package_loaded`): these pin that rule.

    /// 0x004C39FB to 0x004C3A04: a unit from 'A' to 'Z' (unit - 0x41 at most 0x19) is lowered by 0x20.
    #[test]
    fn to_lower_ascii_0x004c3970_lowers_a_to_z() {
        assert_eq!(
            "ABCDEFGHIJKLMNOPQRSTUVWXYZ".to_ascii_lowercase(),
            "abcdefghijklmnopqrstuvwxyz"
        );
        assert_eq!("Gen00FL_Alistair".to_ascii_lowercase(), "gen00fl_alistair");
    }

    /// 0x004C3A02: the `JA` past the add leaves every other unit as it is: the neighbours '@' and '[', digits, lower case
    /// and letters that are not ASCII (an 'É' stays 'É').
    #[test]
    fn to_lower_ascii_0x004c3970_leaves_every_other_unit() {
        assert_eq!("@[`{09az_.".to_ascii_lowercase(), "@[`{09az_.");
        assert_eq!("\u{c9}T\u{c9}".to_ascii_lowercase(), "\u{c9}t\u{c9}");
        assert_eq!("\u{3a3}".to_ascii_lowercase(), "\u{3a3}");
    }

    /// 0x004C39AE to 0x004C3A2B: the result is sized to the source's length and each unit is written at its own index,
    /// so the empty text gives the empty text.
    #[test]
    fn to_lower_ascii_0x004c3970_keeps_length_and_order() {
        let source = "Lm.DDS\u{c9}x";
        let lowered = source.to_ascii_lowercase();
        assert_eq!(lowered.encode_utf16().count(), source.encode_utf16().count());
        assert_eq!(lowered, "lm.dds\u{c9}x");
        assert_eq!("".to_ascii_lowercase(), "");
    }

    /// 0x004C3A2D: the lowered text is a new string, `out`, which is returned; the source is only read (through EBX).
    #[test]
    fn to_lower_ascii_0x004c3970_leaves_the_source() {
        let source = String::from("NAME");
        let lowered = source.to_ascii_lowercase();
        assert_eq!(source, "NAME");
        assert_eq!(lowered, "name");
    }
}
