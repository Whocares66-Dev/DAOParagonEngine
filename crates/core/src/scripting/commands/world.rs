//! The script commands on the world's objects and the game's state: their tables (by command number, a handler each) and the handlers' files.

use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    BEGIN_CONVERSATION, CHECK_LINE_OF_SIGHT_OBJECT, CHECK_LINE_OF_SIGHT_VECTOR, CLEAR_AMBIENT_DIALOGS, CREATE_OBJECT,
    DEBUG_PRINT_TO_SCREEN, DEPRECATED_GET_MAX_HEALTH, DESTROY_OBJECT, DIALOG_IS_AMBIENT, DO_AREA_TRANSITION,
    FILTER_OBJECTS_IN_SHAPE, GET_ANGLE_BETWEEN_OBJECTS, GET_AOE_FLAGS, GET_APPEARANCE_TYPE, GET_ARRAY_SIZE,
    GET_CLUSTER_CENTER, GET_CONVERSATION_ENTRY_PARAMETER, GET_CREATURE_GORE_LEVEL, GET_CREATURE_PROPERTY,
    GET_CREATURE_PROPERTY_TYPE, GET_CREATURES_IN_AOE, GET_FOLLOWER_STATE, GET_GAME_DIFFICULTY, GET_GAME_MODE,
    GET_HASHED_M2DA_INT, GET_HERO, GET_LOCAL_ITEM_PROPERTY, GET_LOCAL_LOCATION, GET_LOCAL_PLAYER, GET_LOCAL_RESOURCE,
    GET_LOW_RES_TIMER, GET_M2DA_COLUMNS, GET_M2DA_FLOAT, GET_M2DA_INT, GET_M2DA_RESOURCE,
    GET_M2DA_ROW_ID_FROM_ROW_INDEX, GET_M2DA_ROWS, GET_M2DA_STRING, GET_MELEE_RING_POSITION, GET_NAME,
    GET_OBJECTS_IN_AREA, GET_OBJECTS_IN_SHAPE, GET_ORIENTATION, GET_ORIENTATION_FROM_LOCATION, GET_PARTY,
    GET_PARTY_LEADER, GET_PARTY_LIST, GET_PARTY_PLOT_FLAG, GET_PARTY_POOL_LIST, GET_PARTY_SIZE, GET_PC_SPEAKER,
    GET_PLACEABLE_BASE_TYPE, GET_PLOT_ACTION_COUNT, GET_PLOT_ACTION_STATE, GET_PLOT_ENTRY_NAME, GET_PLOT_FLAG_NAME,
    GET_PLOT_FLAG_REWARD_ID, GET_PLOT_GUID, GET_PLOT_RES_REF, GET_PLOT_SUMMARY, GET_SAFE_LOCATION, GET_TEAM,
    GET_TLK_TABLE_STRING, GET_VISUAL_EFFECT_LOCATION, IS_DEAD, IS_DESTROYABLE, IS_FOLLOWER, IS_HERO, IS_IN_AOE,
    IS_IN_TRIGGER, IS_LOCATION_SAFE, IS_OBJECT_HOSTILE, IS_STRING_EMPTY, LOG_TRACE, SET_AOE_FLAGS,
    SET_CREATURE_GORE_LEVEL, SET_CREATURE_PROPERTY, SET_CREATURES_GLOBAL_MAX_TIME_BEFORE_DECAY, SET_DESTROYABLE,
    SET_FACING_OBJECT, SET_FACING_POSITION, SET_LOCAL_ITEM_PROPERTY, SET_LOCAL_LOCATION, SET_LOCAL_PLAYER,
    SET_LOCAL_RESOURCE, SET_LOCATION_AREA, SET_LOCATION_FACING, SET_LOCATION_ORIENTATION, SET_LOCATION_POSITION,
    SET_NAME, SET_OBJECT_ACTIVE, SET_ORIENTATION, SET_PARTY_PLOT_FLAG, SET_PLACEABLE_ACTION_RESULT,
    SET_PLOT_ACTION_COOLDOWN, SET_PLOT_ACTION_COUNT, SET_PLOT_ACTION_SET, SET_PLOT_ACTION_STATE,
    SET_PLOT_ACTIONS_ENABLED, SET_PLOT_GIVER, SET_POSITION, SET_TAG, TO_STRING, UT_GET_NEAREST_OBJECT_BY_TAG, WARNING,
};
use crate::scripting::machine::Machine;
use crate::world::game::NOTHING_YET;
use crate::world::objects::script_commands::{FIELDS, TEXTS};

mod activation;
mod area_transition;
mod areas_of_effect;
mod conversation;
mod creation;
mod creature_abilities;
#[cfg(test)]
pub(crate) mod creature_tests_support;
mod creature_values;
mod game_state;
mod groups;
mod identity;
mod locations;
mod nearest;
mod object_states;
mod party_members;
mod placeable_fields;
mod plot_flags;
mod plots;
mod position;
mod roaming;
mod search;
mod table_cells;
mod tables;
#[cfg(test)]
pub(crate) mod tests_support;
mod variables;

impl Functions<'_> {
    /// An object, place and space function by its number (one `handles` lists).
    pub(crate) fn object_function(&mut self, m: &mut Machine, command: u16, args: u8) -> Result<(), String> {
        if command == SET_PLOT_GIVER {
            return self.set_plot_giver(m);
        }
        if let Some(&(_, _, key, default)) = FIELDS.iter().find(|f| f.0 != 0 && f.0 == command) {
            return self.get_placeable_state(m, command, key, default, args);
        }
        if let Some(&(_, _, key, _)) = FIELDS.iter().find(|f| f.1 != 0 && f.1 == command) {
            return self.set_placeable_state_command(m, command, key);
        }
        if let Some(&(_, key)) = TEXTS.iter().find(|t| t.0 == command) {
            return self.get_placeable_popup_text(m, command, key);
        }
        match command {
            UT_GET_NEAREST_OBJECT_BY_TAG => self.ut_get_nearest_object_by_tag(m),
            SET_OBJECT_ACTIVE => self.set_object_active(m, args),
            GET_TEAM => self.get_team(m, args),
            IS_OBJECT_HOSTILE => self.is_object_hostile(m),
            DESTROY_OBJECT => self.destroy_object(m),
            IS_DESTROYABLE => self.is_destroyable(m),
            SET_DESTROYABLE => self.set_destroyable(m),
            CREATE_OBJECT => self.create_object_command(m, args),
            GET_OBJECTS_IN_AREA => self.get_objects_in_area(m, args),
            SET_NAME => self.set_name(m),
            SET_TAG => self.set_tag(m),
            DEPRECATED_GET_MAX_HEALTH => self.deprecated_get_max_health(m),
            SET_POSITION => self.set_position_command(m),
            GET_ORIENTATION => self.get_orientation(m),
            SET_ORIENTATION => self.set_orientation(m),
            GET_ORIENTATION_FROM_LOCATION => self.get_orientation_from_location(m),
            GET_ANGLE_BETWEEN_OBJECTS => self.get_angle_between_objects(m),
            SET_FACING_POSITION => self.set_facing_position(m),
            SET_FACING_OBJECT => self.set_facing_object(m, args),
            SET_LOCATION_POSITION => self.set_location_position(m),
            SET_LOCATION_FACING => self.set_location_facing(m),
            SET_LOCATION_AREA => self.set_location_area(m),
            SET_LOCATION_ORIENTATION => self.set_location_orientation(m),
            IS_LOCATION_SAFE => self.is_location_safe(m),
            GET_SAFE_LOCATION => self.get_safe_location(m),
            GET_MELEE_RING_POSITION => self.get_melee_ring_position(m),
            GET_VISUAL_EFFECT_LOCATION => self.get_visual_effect_location(m),
            GET_CLUSTER_CENTER => self.get_cluster_center(m),
            GET_OBJECTS_IN_SHAPE | FILTER_OBJECTS_IN_SHAPE => self.get_objects_in_shape(m, command, args),
            CHECK_LINE_OF_SIGHT_OBJECT => self.check_line_of_sight_object(m),
            CHECK_LINE_OF_SIGHT_VECTOR => self.check_line_of_sight_vector(m),
            IS_IN_TRIGGER => self.is_in_trigger(m),
            GET_AOE_FLAGS => self.get_aoe_flags(m, args),
            SET_AOE_FLAGS => self.set_aoe_flags(m, args),
            GET_CREATURES_IN_AOE => self.get_creatures_in_aoe(m),
            IS_IN_AOE => self.is_in_aoe(m),
            DO_AREA_TRANSITION => self.do_area_transition(m),
            SET_PLACEABLE_ACTION_RESULT => self.set_placeable_action_result(m, command),
            GET_PLACEABLE_BASE_TYPE => self.get_placeable_base_type(m, command),
            SET_PLOT_ACTION_STATE => self.set_plot_action_state(m),
            GET_PLOT_ACTION_STATE => self.get_plot_action_state(m),
            SET_PLOT_ACTION_COUNT => self.set_plot_action_count(m),
            GET_PLOT_ACTION_COUNT => self.get_plot_action_count(m),
            SET_PLOT_ACTION_SET => self.set_plot_action_set(m),
            SET_PLOT_ACTIONS_ENABLED => self.set_plot_actions_enabled(m),
            SET_PLOT_ACTION_COOLDOWN => self.set_plot_action_cooldown(m, args),
            GET_PLOT_SUMMARY => self.get_plot_summary(m),
            GET_PLOT_GUID => self.get_plot_guid(m),
            GET_PLOT_FLAG_REWARD_ID => self.get_plot_flag_reward_id(m),
            DIALOG_IS_AMBIENT => self.dialog_is_ambient(m),
            GET_CONVERSATION_ENTRY_PARAMETER => self.get_conversation_entry_parameter(m),
            GET_PC_SPEAKER => self.get_pc_speaker(m),
            BEGIN_CONVERSATION => self.begin_conversation(m, args),
            CLEAR_AMBIENT_DIALOGS => self.clear_ambient_dialogs(m),
            GET_LOCAL_RESOURCE => self.get_local_resource(m),
            SET_LOCAL_RESOURCE => self.set_local_resource(m),
            GET_LOCAL_LOCATION => self.get_local_location(m),
            SET_LOCAL_LOCATION => self.set_local_location(m),
            GET_LOCAL_PLAYER => self.get_local_player(m),
            SET_LOCAL_PLAYER => self.set_local_player(m),
            // GetLocalItemProperty, SetLocalItemProperty: the exe registers a null function for 93 and 94 (`00675aa1 PUSH
            // 0x0 / PUSH 0x5d` and `00675ab1 PUSH 0x0 / PUSH 0x5e` in InitializeCommands 0x00675210), so ExecuteCommand
            // (0x0064DD60) answers -642 before anything is popped and the calling script aborts.
            GET_LOCAL_ITEM_PROPERTY | SET_LOCAL_ITEM_PROPERTY => Err(format!(
                "script function {command} has no implementation in the game (-642): the script aborts"
            )),
            GET_M2DA_ROWS => self.get_m2da_rows(m, args),
            GET_M2DA_ROW_ID_FROM_ROW_INDEX => self.get_m2da_row_id_from_row_index(m, args),
            GET_HASHED_M2DA_INT => self.get_hashed_m2da_int(m),
            _ => unreachable!("handles() lists only these"),
        }
    }

    /// A game-state function by its number (one `handles` lists).
    pub(crate) fn game_function(&mut self, m: &mut Machine, command: u16, args: u8) -> Result<(), String> {
        if let Some(&(_, args)) = NOTHING_YET.iter().find(|n| n.0 == command) {
            for _ in 0..args {
                m.pop()?;
            }
            return Ok(());
        }
        match command {
            GET_HERO => self.get_hero(m),
            SET_CREATURES_GLOBAL_MAX_TIME_BEFORE_DECAY => self.set_creatures_global_max_time_before_decay(m),
            GET_PARTY_LEADER => self.get_party_leader(m),
            GET_APPEARANCE_TYPE => self.get_appearance_type(m),
            GET_NAME => self.get_name(m),
            IS_HERO => self.is_hero(m),
            IS_FOLLOWER => self.is_follower(m),
            GET_FOLLOWER_STATE => self.get_follower_state(m),
            GET_PARTY => self.get_party(m),
            GET_PARTY_LIST => self.get_party_list(m),
            GET_PARTY_SIZE => self.get_party_size(m),
            GET_PARTY_POOL_LIST => self.get_party_pool_list(m),
            TO_STRING => self.command_to_string(m),
            LOG_TRACE => self.log_trace(m),
            DEBUG_PRINT_TO_SCREEN => self.debug_print_to_screen(m),
            WARNING => self.warning(m),
            IS_STRING_EMPTY => self.is_string_empty(m),
            GET_ARRAY_SIZE => self.get_array_size(m),
            GET_GAME_MODE => self.get_game_mode(m),
            GET_GAME_DIFFICULTY => self.get_game_difficulty(m),
            GET_CREATURE_GORE_LEVEL => self.get_creature_gore_level(m),
            SET_CREATURE_GORE_LEVEL => self.set_creature_gore_level(m),
            GET_LOW_RES_TIMER => self.get_low_res_timer(m),
            IS_DEAD => self.is_dead(m),
            GET_PLOT_RES_REF => self.get_plot_res_ref(m),
            GET_PLOT_ENTRY_NAME => self.get_plot_entry_name(m),
            GET_PLOT_FLAG_NAME => self.get_plot_flag_name(m),
            GET_PARTY_PLOT_FLAG => self.get_party_plot_flag(m, args),
            SET_PARTY_PLOT_FLAG => self.set_party_plot_flag(m, args),
            GET_CREATURE_PROPERTY => self.get_creature_property(m),
            GET_CREATURE_PROPERTY_TYPE => self.get_creature_property_type(m),
            SET_CREATURE_PROPERTY => self.set_creature_property(m),
            GET_M2DA_STRING | GET_M2DA_RESOURCE | GET_M2DA_FLOAT | GET_M2DA_INT => {
                self.get_m2da_string(m, command, args)
            }
            GET_M2DA_COLUMNS => self.get_m2da_columns(m),
            GET_TLK_TABLE_STRING => self.get_tlk_table_string(m),
            _ => unreachable!("handles() lists only these"),
        }
    }
}
