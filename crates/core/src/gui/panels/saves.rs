//! The save and load screens' lists (issue #19, #20): a slot's file names, a save's name in the list, the original's
//! folders' kinds and the lists' order. Moved from the app's ui/saves.rs (#392), which reads the folders and the talk
//! table.

mod files;
mod lists;
mod modules;
mod paths;
mod slots;

pub use files::{
    SAVE_FILE_FALLBACK, SaveGameRead, SaveGameWrite, create_character_folder, create_slot_folder, has_pc_v40_header,
    hero_folder, make_new_hero_folder_name, save_file_stem, save_game_read, save_game_write, screenshot_path,
};
pub use lists::{
    MODE_LOAD, MODE_NONE, MODE_SAVE, ModeEffect, add_hero, find_newest_save_of_kind, hero_folders, kind_word,
    list_name, mode_effect, newest_first, story_listed,
};
pub use modules::{
    get_module_list_with_current, import_enabled_after_refresh, import_leaves_out, module_override_tag,
    save_quickbars_module_lists,
};
pub use slots::{
    AUTOSAVE_SLOTS, FOLDER_KINDS, MANUAL_SLOT_END, autosave_name, autosave_slot_of, free_manual_slot, next_slot,
    original_folder, own_slot, post_campaign_name, quicksave_name, slot_folder_of, slot_prefix, stem,
};

#[cfg(test)]
mod tests;
