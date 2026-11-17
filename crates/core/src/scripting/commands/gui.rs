//! The interface's script commands: their tables (by command number, a handler each) and the handlers' files.

use crate::gui::script_commands::{GUIS, NOTHING_YET, play_or_stop_music};
use crate::gui::sound::SOUNDS;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    ADD_GENERAL_SCOREBOARD_ENTRY, BEGIN_SLIDESHOW, BEGIN_TRAINING_STEP, BUY_DOWNLOAD, CHAR_GEN_CLEAR_ABILITY_LIST,
    CLOSE_QUEST_GROUP, CREATE_POOL, DEBUG_CONSOLE_COMMAND, DISPLAY_FLOATY_MESSAGE, DISPLAY_PORTRAIT_MESSAGE,
    DISPLAY_STATUS_MESSAGE, DO_AUTO_SAVE, ENABLE_WEAPON_TRAIL, FB_SET_EFFECT_ENABLED, FB_SET_EFFECT_RESOURCE,
    GET_ACHIEVEMENT_COUNT_BY_ID, GET_AUTO_LEVEL_UP, GET_AUTO_PAUSE_COMBAT_STATUS, GET_CAN_LEVEL_UP,
    GET_DEBUG_HELPERS_ENABLED, GET_GAME_PLOT_ASSIST, GET_GRAPHICS_DETAIL_LEVEL, GET_HAS_ACHIEVEMENT,
    GET_HAS_ACHIEVEMENT_BY_ID, GET_MAP_PATCH_STATE, GET_MAP_PIN_STATE, GET_MAX_LEVEL, GET_ONLINE_STATISTIC,
    GET_PARTY_PICKER_GUI_STATUS, GET_PLATFORM, GET_PLAY_TIME, GET_PLAYER_MAP_PATCH, GET_PLAYER_MAP_PIN,
    GET_PRC_ENABLED, GET_QUICKSLOT, GET_SHOW_SPECIAL_MOVE_FLOATIES, GET_STRING_BY_STRING_ID, GET_TIME,
    HIGHLIGHT_GUI_ELEMENT, INCREMENT_ACHIEVEMENT_COUNT_BY_ID, IS_PRC, IS_PRC_AVAILABLE, LINK_AREA_MINI_MAPS,
    LOAD_CUTSCENE, LOCK_QUICKSLOT_BAR, LOG_STORY_EVENT, OPEN_FADE_MAP, OPEN_INVENTORY, OPEN_ITEM_UPGRADE_GUI,
    OPEN_STORE, PLAY_MOVIE, PLAY_MUSIC, READ_INI_ENTRY, REMOVE_QUEST, RESET_ATMOSPHERE, REVEAL_CURRENT_MAP,
    SAVE_GAME_POST_CAMPAIGN, SET_ATMOSPHERE, SET_ATMOSPHERE_RGB, SET_AUTO_LEVEL_UP, SET_CAN_LEVEL_UP,
    SET_CHAMPIONSHIP_SCOREBOARD_ENTRY, SET_CHEAT_USED_FLAG, SET_DEATH_HINT, SET_GAME_COMPLETION_PERCENTAGE,
    SET_GAME_MODE, SET_LOAD_HINT, SET_LOC_NAME, SET_LOOK_AT_ENABLED, SET_MAP_PATCH_STATE, SET_MAP_PIN_STATE,
    SET_PARTY_PICKER_GUI_STATUS, SET_PARTY_PICKER_STAGE, SET_PHYSICS_CONTROLLER, SET_QUICKSLOT, SET_QUICKSLOT_BAR,
    SET_SOUND_SET, SET_STORY_PLOT, SET_TOURNAMENT_SCOREBOARD_ENTRY, SET_TRAINING_MODE, SET_ZOOM_LEVEL,
    SHOW_AREA_UNLOCKED_NOTIFICATION, SHOW_CHANTERS_GUI, SHOW_CRAFTING_GUI, SHOW_DEATH_SCREEN, SHOW_FLOATY_ICON,
    SHOW_PARTY_PICKER_GUI, SHOW_POPUP, SHOW_SPEC_UNLOCKED_NOTIFICATION, SHOW_START_MENU, SHOW_TUTORIAL, START_CHAR_GEN,
    STOP_MUSIC, TOGGLE_GAME_PAUSE, UNLOCK_ACHIEVEMENT, UNLOCK_ACHIEVEMENT_BY_ID,
};
use crate::scripting::machine::Machine;

mod achievements;
mod atmosphere;
mod creatures;
mod journal;
mod levelling;
mod maps;
mod messages;
mod quickslots;
mod saving;
mod scoreboard;
mod screens;
#[cfg(test)]
pub(crate) mod sound_tests_support;
mod sounds;
mod system;
#[cfg(test)]
pub(crate) mod tests_support;
mod training;
mod world_map;
#[cfg(test)]
pub(crate) mod worldmap_tests_support;

impl Functions<'_> {
    pub(crate) fn interface_function(&mut self, m: &mut Machine, command: u16, args: u8) -> Result<(), String> {
        if command == SET_ATMOSPHERE_RGB {
            return self.set_atmosphere_rgb(m);
        }
        if command == ADD_GENERAL_SCOREBOARD_ENTRY {
            return self.add_general_scoreboard_entry(m);
        }
        if matches!(
            command,
            SET_CHAMPIONSHIP_SCOREBOARD_ENTRY | SET_TOURNAMENT_SCOREBOARD_ENTRY
        ) {
            return self.set_championship_scoreboard_entry(m, command);
        }
        if command == REVEAL_CURRENT_MAP {
            return self.reveal_current_map();
        }
        if command == LOG_STORY_EVENT {
            return self.log_story_event(m);
        }
        if command == FB_SET_EFFECT_RESOURCE {
            return self.fb_set_effect_resource(m);
        }
        if command == FB_SET_EFFECT_ENABLED {
            return self.fb_set_effect_enabled(m);
        }
        if command == BEGIN_TRAINING_STEP {
            return self.begin_training_step(m, args);
        }
        if command == HIGHLIGHT_GUI_ELEMENT {
            return self.highlight_gui_element(m, args);
        }
        if command == SET_ATMOSPHERE {
            return self.set_atmosphere_command(m);
        }
        if command == RESET_ATMOSPHERE {
            return self.reset_atmosphere();
        }
        if command == SET_AUTO_LEVEL_UP {
            return self.set_auto_level_up(m);
        }
        if command == GET_MAX_LEVEL {
            return self.get_max_level(m);
        }
        if command == SET_GAME_COMPLETION_PERCENTAGE {
            return self.set_game_completion_percentage(m);
        }
        if command == CHAR_GEN_CLEAR_ABILITY_LIST {
            return self.char_gen_clear_ability_list(m, args);
        }
        if command == ENABLE_WEAPON_TRAIL {
            return self.enable_weapon_trail(m);
        }
        if matches!(
            command,
            SET_QUICKSLOT | GET_QUICKSLOT | SET_QUICKSLOT_BAR | LOCK_QUICKSLOT_BAR
        ) {
            return self.quickslot_command(m, command, args);
        }
        if command == SET_PHYSICS_CONTROLLER {
            return self.set_physics_controller(m, args);
        }
        if command == SET_SOUND_SET {
            return self.set_sound_set(m);
        }
        if command == SET_LOOK_AT_ENABLED {
            return self.set_look_at_enabled(m, args);
        }
        if command == SET_LOAD_HINT {
            return self.set_load_hint(m, args);
        }
        if matches!(command, CLOSE_QUEST_GROUP | REMOVE_QUEST) {
            return self.close_quest_group(m, command);
        }
        if command == SET_ZOOM_LEVEL {
            return self.set_zoom_level(m);
        }
        if matches!(command, PLAY_MUSIC | STOP_MUSIC) {
            return play_or_stop_music(m);
        }
        if let Some(&(_, cells)) = NOTHING_YET.iter().find(|n| n.0 == command) {
            return self.take_screenshot(m, command, cells, args);
        }
        if command == SET_GAME_MODE {
            return self.set_game_mode(m);
        }
        if command == LOAD_CUTSCENE {
            return self.load_cutscene(m);
        }
        if command == START_CHAR_GEN {
            return self.start_char_gen(m);
        }
        if command == SHOW_START_MENU {
            return self.show_start_menu(m, args);
        }
        if command == OPEN_INVENTORY {
            return self.open_inventory(m, args);
        }
        if command == OPEN_ITEM_UPGRADE_GUI {
            return self.open_item_upgrade_gui();
        }
        if command == OPEN_FADE_MAP {
            return self.open_fade_map();
        }
        if command == BEGIN_SLIDESHOW {
            return self.begin_slideshow(m);
        }
        if command == PLAY_MOVIE {
            return self.play_movie(m);
        }
        if command == SHOW_CRAFTING_GUI {
            return self.show_crafting_gui(m);
        }
        if command == SHOW_SPEC_UNLOCKED_NOTIFICATION {
            return self.show_spec_unlocked_notification(m);
        }
        if command == SHOW_AREA_UNLOCKED_NOTIFICATION {
            return self.show_area_unlocked_notification(m, args);
        }
        if command == SHOW_CHANTERS_GUI {
            return self.show_chanters_gui(m);
        }
        if let Some(&(_, args, name)) = GUIS.iter().find(|g| g.0 == command) {
            return self.play_cutscene(m, args, name);
        }
        if SOUNDS.contains(&command) {
            return self.sound_function(m, command, args);
        }
        if command == SET_DEATH_HINT {
            return self.set_death_hint(m, args);
        }
        if command == SHOW_DEATH_SCREEN {
            return self.show_death_screen(m);
        }
        if command == SAVE_GAME_POST_CAMPAIGN {
            return self.save_game_post_campaign();
        }
        if command == DO_AUTO_SAVE {
            return self.do_auto_save();
        }
        if command == SHOW_PARTY_PICKER_GUI {
            return self.show_party_picker_gui();
        }
        if command == OPEN_STORE {
            return self.open_store(m);
        }
        if command == SET_PARTY_PICKER_STAGE {
            return self.set_party_picker_stage(m);
        }
        if command == SET_STORY_PLOT {
            return self.set_story_plot(m);
        }
        if command == SET_LOC_NAME {
            return self.set_loc_name(m);
        }
        if self.world_map_command(command, m, args)? {
            return Ok(());
        }
        if command == DEBUG_CONSOLE_COMMAND {
            return self.debug_console_command(m);
        }
        if command == SHOW_FLOATY_ICON {
            return self.show_floaty_icon(m);
        }
        if command == SET_CAN_LEVEL_UP {
            return self.set_can_level_up(m, args);
        }
        match command {
            GET_STRING_BY_STRING_ID => self.get_string_by_string_id(m),
            DISPLAY_FLOATY_MESSAGE => self.display_floaty_message(m, args),
            DISPLAY_PORTRAIT_MESSAGE => self.display_portrait_message(m),
            DISPLAY_STATUS_MESSAGE => self.display_status_message(m),
            SHOW_POPUP => self.show_popup(m, args),
            READ_INI_ENTRY => self.read_ini_entry(m),
            SET_TRAINING_MODE => self.set_training_mode_command(m),
            GET_CAN_LEVEL_UP => self.get_can_level_up(m),
            GET_AUTO_LEVEL_UP => self.get_auto_level_up(m),
            SET_PARTY_PICKER_GUI_STATUS => self.set_party_picker_gui_status(m),
            GET_PARTY_PICKER_GUI_STATUS => self.get_party_picker_gui_status(m),
            SET_MAP_PIN_STATE => self.set_map_pin_state(m),
            GET_MAP_PIN_STATE => self.get_map_pin_state(m),
            UNLOCK_ACHIEVEMENT_BY_ID => self.unlock_achievement_by_id(m),
            GET_HAS_ACHIEVEMENT_BY_ID => self.get_has_achievement_by_id(m),
            INCREMENT_ACHIEVEMENT_COUNT_BY_ID => self.increment_achievement_count_by_id(m),
            UNLOCK_ACHIEVEMENT => self.unlock_achievement(m),
            GET_HAS_ACHIEVEMENT => self.get_has_achievement(m),
            SET_CHEAT_USED_FLAG => self.set_cheat_used_flag(),
            TOGGLE_GAME_PAUSE => self.toggle_game_pause(m),
            GET_TIME => self.get_time(m),
            GET_PLAY_TIME => self.get_play_time(m),
            GET_PRC_ENABLED => self.get_prc_enabled(m),
            LINK_AREA_MINI_MAPS => self.link_area_mini_maps(m),
            CREATE_POOL => self.create_pool_command(m),
            SHOW_TUTORIAL => self.show_tutorial(m),
            // SetMapPatchState, GetMapPatchState: the exe registers a null function for 649 and
            // 650 (as COMMAND_SETAREAPROPERTIES and COMMAND_SETMAXITEMSTACKSIZE), so its
            // ExecuteCommand (0x0064DD60) answers -642 before popping anything and the calling
            // script aborts, whatever the arguments (DAOLib dev/script_commands/waypatches.md).
            // No shipped script calls them; there are no map patches.
            SET_MAP_PATCH_STATE | GET_MAP_PATCH_STATE => Err(format!(
                "script function {command} has no implementation in the game (-642): the script aborts"
            )),
            GET_PLAYER_MAP_PATCH | GET_PLAYER_MAP_PIN => self.get_player_map_patch(m),
            GET_ACHIEVEMENT_COUNT_BY_ID => self.get_achievement_count_by_id(m),
            GET_PLATFORM => self.get_platform(m),
            GET_ONLINE_STATISTIC => self.get_online_statistic(m),
            BUY_DOWNLOAD => self.buy_download(m),
            IS_PRC => self.is_prc(m),
            GET_GRAPHICS_DETAIL_LEVEL => self.get_graphics_detail_level(m),
            GET_AUTO_PAUSE_COMBAT_STATUS => self.get_auto_pause_combat_status(m),
            GET_SHOW_SPECIAL_MOVE_FLOATIES => self.get_show_special_move_floaties(m),
            GET_GAME_PLOT_ASSIST => self.get_game_plot_assist(m),
            GET_DEBUG_HELPERS_ENABLED => self.get_debug_helpers_enabled(m),
            IS_PRC_AVAILABLE => self.is_prc_available(m),
            _ => unreachable!("handles() lists only these"),
        }
    }

    /// SetQuickslot (748), GetQuickslot (330), SetQuickslotBar (328) and LockQuickslotBar (329), as DAOLib
    /// dev/script_commands/inventory.md reads them; a creature that never joined the pool (no party data) is ignored.
    pub(super) fn quickslot_command(&mut self, m: &mut Machine, command: u16, args: u8) -> Result<(), String> {
        match command {
            SET_QUICKSLOT => self.set_quickslot(m, args),
            GET_QUICKSLOT => self.get_quickslot(m),
            SET_QUICKSLOT_BAR => self.set_quickslot_bar(m, args),
            _ => self.lock_quickslot_bar(m, args),
        }
    }
}
