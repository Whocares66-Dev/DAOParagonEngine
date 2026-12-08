//! The GUI host’s scene lifecycle, movie commands, and game queries.

mod attributes;
mod movies;
mod objects;
mod scenes;
mod tables;

pub use attributes::{
    gui_external_get_current_module_name, gui_external_get_number, gui_external_get_value,
    gui_external_replace_designer_tags, gui_fs_command_get_tlk_string, gui_fs_command_set_value,
    gui_fs_command_set_value_unicode, unescape,
};
pub use movies::{
    GUI_MOVIE_TIME_SCALE, gui_fs_command_advance_frame, gui_fs_command_set_time_scale, gui_fs_command_stop_movie,
    movie_record_step_dt, movies_under_point,
};
pub use objects::{
    bar_value, bar_value_of, first_prereq_of, gui_external_ability_exists, gui_external_id,
    gui_fs_command_get_item_stat, gui_fs_command_has_ability, gui_fs_command_is_modal_ability_active, gui_item_examine,
    pick_skips, targeted_player,
};
pub use scenes::{
    GUI_OPENED, changes_hero, edges, go_to_gui_with_follower, gui_closed, gui_opened,
    handle_message_show_container_gui_message, keeps_world_map_up, levelup_target,
};
pub use tables::{
    CellAsk, CellColumn, M2daCell, M2daValue, gui_fs_command_cell_ask, gui_fs_command_get_2da_value,
    gui_fs_command_get_m2da_value, gui_fs_command_get_num_2da_rows,
};

pub(super) use scenes::{gui_opened_int, training_event};

#[cfg(test)]
mod tests;
