//! The script commands of a creature's command queue, locations and event scripts: their table (by command number, a handler each) and the handlers' files.

use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    ADD_COMMAND, CLEAR_ALL_COMMANDS, CLEAR_CURRENT_COMMAND, COMMAND_ATTACK, COMMAND_DEATH_BLOW, COMMAND_EQUIP_ITEM,
    COMMAND_FLY, COMMAND_JUMP_TO_LOCATION, COMMAND_JUMP_TO_OBJECT, COMMAND_MOVE_AWAY_FROM_OBJECT,
    COMMAND_MOVE_TO_LOCATION, COMMAND_MOVE_TO_MULTI_LOCATIONS, COMMAND_MOVE_TO_OBJECT, COMMAND_PLAY_ANIMATION,
    COMMAND_SHEATHE_WEAPONS, COMMAND_START_CONVERSATION, COMMAND_SWITCH_WEAPON_SET, COMMAND_TURN, COMMAND_UNEQUIP_ITEM,
    COMMAND_UNSHEATHE_WEAPONS, COMMAND_USE_ABILITY, COMMAND_USE_OBJECT, COMMAND_WAIT, ENABLEV_EVENT,
    GET_AREA_FROM_LOCATION, GET_COMMAND_BY_INDEX, GET_COMMAND_FLOAT, GET_COMMAND_INT, GET_COMMAND_IS_PLAYER_ISSUED,
    GET_COMMAND_OBJECT, GET_COMMAND_PRIORITY, GET_COMMAND_QUEUE_SIZE, GET_COMMAND_TYPE, GET_CURRENT_COMMAND,
    GET_CURRENT_SCRIPT_NAME, GET_CURRENT_SCRIPT_RESOURCE, GET_EVENT_LOCATION, GET_EVENT_RESOURCE, GET_FACING,
    GET_FACING_FROM_LOCATION, GET_LOCAL_COMMAND, GET_LOCATION, GET_POSITION, GET_POSITION_FROM_LOCATION,
    GET_PREVIOUS_COMMAND, HANDLE_EVENT_STRING, INTERACT_WITH_OBJECT, IS_LOCATION_VALID, LOCATION as LOCATION_COMMAND,
    REGISTER_EVENT_LISTENER, REMOVE_COMMAND, REMOVE_COMMAND_BY_INDEX, SET_COMMAND_FLOAT, SET_COMMAND_INT,
    SET_COMMAND_OBJECT, SET_COMMAND_RESULT, SET_EVENT_LOCATION, SET_EVENT_RESOURCE, SET_EVENT_SCRIPT, SET_FACING,
    SET_LOCAL_COMMAND, SET_LOCATION, UNREGISTER_EVENT_LISTENER, VECTOR,
};
use crate::scripting::machine::Machine;

mod command_queue;
mod constructors;
mod events;
mod locations;

impl Functions<'_> {
    /// A command or location function, by its number (one `handles` lists), called with `args` arguments.
    pub(crate) fn command_function(&mut self, m: &mut Machine, command: u16, args: u8) -> Result<(), String> {
        match command {
            GET_FACING => self.get_facing(m, args),
            SET_FACING => self.set_facing(m, args),
            GET_POSITION => self.get_position(m),
            VECTOR => self.vector(m),
            LOCATION_COMMAND => self.location(m),
            IS_LOCATION_VALID => self.is_location_valid(m),
            GET_LOCATION => self.get_location(m),
            SET_LOCATION => self.set_location_command(m),
            GET_POSITION_FROM_LOCATION => self.get_position_from_location(m),
            GET_AREA_FROM_LOCATION => self.get_area_from_location(m),
            GET_FACING_FROM_LOCATION => self.get_facing_from_location(m),
            ADD_COMMAND => self.add_command(m, args),
            REMOVE_COMMAND => self.remove_command(m),
            CLEAR_ALL_COMMANDS => self.clear_all_commands(m),
            GET_COMMAND_QUEUE_SIZE => self.get_command_queue_size(m),
            GET_CURRENT_COMMAND | GET_COMMAND_BY_INDEX => self.get_current_command(m, command),
            GET_COMMAND_TYPE => self.get_command_type(m),
            GET_COMMAND_INT | GET_COMMAND_FLOAT | GET_COMMAND_OBJECT => self.get_command_int(m, command),
            SET_COMMAND_RESULT => self.set_command_result(m),
            COMMAND_PLAY_ANIMATION => self.command_play_animation(m, args),
            COMMAND_WAIT => self.command_wait(m),
            COMMAND_MOVE_TO_LOCATION | COMMAND_JUMP_TO_LOCATION => self.command_move_to_location(m, command, args),
            COMMAND_MOVE_TO_OBJECT => self.command_move_to_object(m),
            COMMAND_JUMP_TO_OBJECT => self.command_jump_to_object(m),
            SET_COMMAND_INT => self.set_command_int(m),
            SET_COMMAND_FLOAT | SET_COMMAND_OBJECT => self.set_command_float(m, command),
            COMMAND_MOVE_TO_MULTI_LOCATIONS => self.command_move_to_multi_locations(m),
            COMMAND_ATTACK => self.command_attack(m, args),
            COMMAND_TURN => self.command_turn(m),
            COMMAND_USE_ABILITY => self.command_use_ability(m),
            COMMAND_USE_OBJECT => self.command_use_object(m),
            COMMAND_MOVE_AWAY_FROM_OBJECT => self.command_move_away_from_object(m),
            COMMAND_FLY => self.command_fly(m, args),
            COMMAND_SWITCH_WEAPON_SET => self.command_switch_weapon_set(m),
            COMMAND_SHEATHE_WEAPONS | COMMAND_UNSHEATHE_WEAPONS => self.command_sheathe_weapons(m, command),
            COMMAND_DEATH_BLOW => self.command_death_blow(m, args),
            COMMAND_START_CONVERSATION => self.command_start_conversation(m, args),
            INTERACT_WITH_OBJECT => self.interact_with_object_command(m),
            GET_PREVIOUS_COMMAND => self.get_previous_command(m),
            REMOVE_COMMAND_BY_INDEX => self.remove_command_by_index(m),
            CLEAR_CURRENT_COMMAND => self.clear_current_command(m),
            COMMAND_EQUIP_ITEM | COMMAND_UNEQUIP_ITEM => self.command_equip_item(m, command),
            GET_COMMAND_IS_PLAYER_ISSUED => self.get_command_is_player_issued(m),
            GET_COMMAND_PRIORITY => self.get_command_priority(m),
            GET_LOCAL_COMMAND => self.get_local_command(m),
            SET_LOCAL_COMMAND => self.set_local_command(m),
            ENABLEV_EVENT => self.enablev_event(m),
            REGISTER_EVENT_LISTENER | UNREGISTER_EVENT_LISTENER => self.register_event_listener(m, command),
            HANDLE_EVENT_STRING => self.handle_event_string(m),
            GET_CURRENT_SCRIPT_NAME => self.get_current_script_name(m),
            GET_CURRENT_SCRIPT_RESOURCE => self.get_current_script_resource(m),
            GET_EVENT_LOCATION | GET_EVENT_RESOURCE => self.get_event_location(m, command),
            SET_EVENT_LOCATION | SET_EVENT_RESOURCE => self.set_event_location(m, command),
            SET_EVENT_SCRIPT => self.set_event_script(m),
            _ => unreachable!("handles() lists only these"),
        }
    }
}
