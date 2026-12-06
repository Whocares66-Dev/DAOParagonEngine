//! A saved game of the original (DAOLib dev/SAVES.md; issue #20): `<name>.das`, GFF4 of type SAVE. The plain Rust
//! structs here are Paragon's model of a save, the one its own JSON saves (capture.rs) share and DAOLib's typed writer
//! (`write`, core's `savegame::Write` through the shim's views, `dl_sv_*` in daolib_shim.h) writes. An original's save
//! is read into it by paragon-data's `savegame` over paragon-formats' reader (#565, stage 4's reading half); the model
//! stays here with the writer until the writing half moves too.
//!
//! A creature's stats are none (`has_stats` false) for a template whose Combatant flag is set: the writer saves
//! combatants' stats only, so none means the template keeps its stats, not that the creature was never active.

use std::ffi::{c_char, c_void};
use std::path::Path;

/// The shim's views of a saved game (`dl_sv_*` in daolib_shim.h), laid out as C has them.
#[allow(non_camel_case_types)]
mod sys {
    use super::{c_char, c_void};

    #[repr(C)]
    pub struct dl_sv_var {
        pub name: *const c_char,
        pub kind: i32,
        pub int_value: i32,
        pub float_value: f32,
        pub object_value: u32,
        pub text: *const c_char,
    }

    #[repr(C)]
    pub struct dl_sv_data {
        pub ints: *const i32,
        pub int_count: u32,
        pub floats: *const f32,
        pub float_count: u32,
        pub bools: *const u8,
        pub bool_count: u32,
        pub objects: *const u32,
        pub object_count: u32,
        pub strings: *const *const c_char,
        pub string_count: u32,
        pub vectors: *const f32,
        pub vector_count: u32,
        pub quaternions: *const f32,
        pub quaternion_count: u32,
    }

    #[repr(C)]
    pub struct dl_sv_command {
        pub kind: u8,
        pub is_static: u8,
        pub player_issued: u8,
        pub data: dl_sv_data,
    }

    #[repr(C)]
    pub struct dl_sv_subaction {
        pub id: u32,
        pub flag: u8,
        pub interruptable: u8,
        pub time_index: i32,
        pub last_time_index: i32,
        pub length: i32,
        pub start_time: i32,
        pub data: dl_sv_data,
    }

    #[repr(C)]
    pub struct dl_sv_tactic_entry {
        pub target_object: u32,
        pub condition_object: u32,
        pub enabled: u8,
        pub target: u8,
        pub condition: u16,
        pub command: i32,
        pub command_param: i32,
        pub item_tag: *const c_char,
        pub item_resref: *const c_char,
    }

    #[repr(C)]
    pub struct dl_sv_tactic_list {
        pub entries: *const dl_sv_tactic_entry,
        pub entry_count: u32,
    }

    #[repr(C)]
    pub struct dl_sv_tactics {
        pub enabled: u8,
        pub dirty: u8,
        pub preset_type: u8,
        pub preset_index: u8,
        pub entries: *const dl_sv_tactic_entry,
        pub entry_count: u32,
        pub preset_list: *const u8,
        pub preset_count: u32,
        pub custom: *const dl_sv_tactic_list,
        pub custom_count: u32,
    }

    #[repr(C)]
    pub struct dl_sv_effect {
        pub id: i32,
        pub kind: i32,
        pub duration_type: i32,
        pub duration: i32,
        pub time_index: i32,
        pub animation: i32,
        pub priority: i32,
        pub creator: u32,
        pub ability: i32,
        pub flags: i32,
        pub engine: dl_sv_data,
        pub data: dl_sv_data,
    }

    #[repr(C)]
    pub struct dl_sv_item {
        pub id: u32,
        pub template_resref: *const c_char,
        pub tag: *const c_char,
        pub position: [f32; 3],
        pub cost: i32,
        pub base_cost: i32,
        pub stack: i32,
        pub ability: i32,
        pub properties: *const i32,
        pub property_count: u32,
        pub powers: *const i32,
        pub power_count: u32,
        pub property_effects: *const i32,
        pub property_effect_count: u32,
        pub subitems: *const *const c_char,
        pub subitem_count: u32,
        pub crafting_recipe: i32,
        pub droppable: u8,
        pub damaged: u8,
        pub irremovable: u8,
        pub indestructible: u8,
        pub stealable: u8,
        pub infinite: u8,
        pub plot: u8,
        pub material: i32,
        pub vars: *const dl_sv_var,
        pub var_count: u32,
        pub effects: *const dl_sv_effect,
        pub effect_count: u32,
        pub property_vfx: *const i32,
        pub property_vfx_count: u32,
        pub has_current_vfx_property: i32,
        pub current_vfx_property: i32,
        pub has_current_vfx_power: i32,
        pub current_vfx_power: i32,
        pub has_heraldry: i32,
        pub heraldry: i32,
    }

    #[repr(C)]
    pub struct dl_sv_stat {
        pub property: i32,
        pub base: f32,
        pub modifier: f32,
        pub has_current: i32,
        pub current: f32,
        pub has_regen: i32,
        pub regen: i32,
        pub has_combat_regen: i32,
        pub combat_regen: i32,
    }

    #[repr(C)]
    pub struct dl_sv_quickslot {
        pub ability: i32,
        pub item_tag: *const c_char,
        pub template_resref: *const c_char,
        pub number: i32,
        pub has_number: u8,
        pub bar: i32,
    }

    #[repr(C)]
    pub struct dl_sv_creature {
        pub plot_giver: u8,
        pub id: u32,
        pub template_resref: *const c_char,
        pub tag: *const c_char,
        pub position: [f32; 3],
        pub orientation: [f32; 4],
        pub active: u8,
        pub follower_state: u8,
        pub event_script: *const c_char,
        pub has_name_strref: i32,
        pub name_strref: u32,
        pub name: *const c_char,
        pub immortal: u8,
        pub plot: u8,
        pub group: i32,
        pub team: i32,
        pub race: i32,
        pub rank: i32,
        pub importance: i32,
        pub no_perm_death: u8,
        pub time_since_death: i32,
        pub has_no_perm_death: u8,
        pub has_time_since_death: u8,
        pub body_bag_id: i32,
        pub stealth: i32,
        pub can_level_up: i32,
        pub controllable: u8,
        pub interactive: u8,
        pub trackable: u8,
        pub non_party: u8,
        pub follower_substate: i32,
        pub follower_locked: u8,
        pub follower_follow: u8,
        pub roam_radius: f32,
        pub roam_center: [f32; 3],
        pub pool_name: *const c_char,
        pub pool_available: i32,
        pub has_stats: i32,
        pub spells: *const i32,
        pub spell_count: u32,
        pub talents: *const i32,
        pub talent_count: u32,
        pub skills: *const i32,
        pub skill_count: u32,
        pub modal_abilities: *const i32,
        pub modal_ability_count: u32,
        pub stats: *const dl_sv_stat,
        pub stat_count: u32,
        pub heroic_stats: *const dl_sv_stat,
        pub heroic_stat_count: u32,
        pub heroic_party_stats: *const dl_sv_stat,
        pub heroic_party_stat_count: u32,
        pub quickslots: *const dl_sv_quickslot,
        pub quickslot_count: u32,
        pub has_quickbar: u8,
        pub current_quickbar: i32,
        pub quickbar_locked: u8,
        pub auto_level_up: u8,
        pub module_names: *const c_char,
        pub module_overrides: *const c_char,
        pub has_appearance_type: i32,
        pub appearance_type: i32,
        pub has_appearance_gender: i32,
        pub appearance_gender: i32,
        pub has_appearance_original: i32,
        pub appearance_original: i32,
        pub gore: f32,
        pub decapitated: u8,
        pub heraldry: *const u8,
        pub heraldry_count: u32,
        pub morph_name: *const c_char,
        pub equipment_set: i32,
        pub equipment: *const dl_sv_item,
        pub equipment_count: u32,
        pub backpack: *const dl_sv_item,
        pub backpack_count: u32,
        pub plot_items: *const dl_sv_item,
        pub plot_item_count: u32,
        pub money: i32,
        pub effects: *const dl_sv_effect,
        pub effect_count: u32,
        pub vars: *const dl_sv_var,
        pub var_count: u32,
        pub morph: *const u8,
        pub morph_size: u32,
        pub sound_set: *const c_char,
        pub class_ranks: *const i32,
        pub class_rank_count: u32,
        pub commands: *const dl_sv_command,
        pub command_count: u32,
        pub current_command: *const dl_sv_command,
        pub subactions: *const dl_sv_subaction,
        pub subaction_count: u32,
        pub has_action_queue: i32,
        pub tactics: *const dl_sv_tactics,
        pub items_scaled: u8,
        pub has_portrait: i32,
        pub portrait: [f32; 7],
    }

    #[repr(C)]
    pub struct dl_sv_placeable {
        pub plot_giver: u8,
        pub id: u32,
        pub template_resref: *const c_char,
        pub tag: *const c_char,
        pub position: [f32; 3],
        pub orientation: [f32; 4],
        pub state: i32,
        pub useable: u8,
        pub active: u8,
        pub immortal: u8,
        pub plot: u8,
        pub health: f32,
        pub max_health: f32,
        pub event_script: *const c_char,
        pub items: *const dl_sv_item,
        pub item_count: u32,
        pub has_max_items: i32,
        pub max_items: i32,
        pub treasure_group: i32,
        pub rank: i32,
        pub team: i32,
        pub pick_lock: i32,
        pub trap_detected: u8,
        pub has_detect_check: i32,
        pub detect_check: i32,
        pub has_disarm_check: i32,
        pub disarm_check: i32,
        pub has_name_strref: i32,
        pub name_strref: u32,
        pub body_bag: u8,
        pub lootable_object: i32,
        pub lootable_appearance: i32,
        pub has_interaction_radius: i32,
        pub interaction_radius: f32,
        pub effects: *const dl_sv_effect,
        pub effect_count: u32,
        pub vars: *const dl_sv_var,
        pub var_count: u32,
        pub commands: *const dl_sv_command,
        pub command_count: u32,
        pub current_command: *const dl_sv_command,
        pub subactions: *const dl_sv_subaction,
        pub subaction_count: u32,
        pub has_action_queue: i32,
    }

    #[repr(C)]
    pub struct dl_sv_sound {
        pub id: u32,
        pub tag: *const c_char,
        pub name: *const c_char,
        pub position: [f32; 3],
        pub orientation: [f32; 4],
        pub active: i32,
        pub volume: f32,
        pub pitch: f32,
        pub fade_in: i32,
        pub fade_out: i32,
        pub max_distance_mult: f32,
        pub cone_inside: f32,
        pub cone_outside: f32,
        pub cone_volume: f32,
        pub priority: i32,
        pub occludable: i32,
    }

    #[repr(C)]
    pub struct dl_sv_trigger {
        pub id: u32,
        pub kind: *const c_char,
        pub template_resref: *const c_char,
        pub tag: *const c_char,
        pub position: [f32; 3],
        pub orientation: [f32; 4],
        pub active: u8,
        pub event_script: *const c_char,
        pub geometry: *const [f32; 3],
        pub point_count: u32,
        pub vars: *const dl_sv_var,
        pub var_count: u32,
        pub commands: *const dl_sv_command,
        pub command_count: u32,
        pub current_command: *const dl_sv_command,
        pub subactions: *const dl_sv_subaction,
        pub subaction_count: u32,
        pub has_action_queue: i32,
        pub has_reverb: i32,
        pub reverb: *const c_char,
        pub sounds: *const dl_sv_sound,
        pub sound_count: u32,
        pub has_music: i32,
        pub music_enter_state: i32,
        pub music_exit_state: i32,
        pub music_enter_delay: f32,
        pub music_exit_delay: f32,
        pub r#type: i32,
    }

    #[repr(C)]
    pub struct dl_sv_aoe {
        pub id: u32,
        pub position: [f32; 3],
        pub orientation: [f32; 4],
        pub event_script: *const c_char,
        pub tag: *const c_char,
        pub row: i32,
        pub shape: u8,
        pub radius: f32,
        pub width: f32,
        pub length: f32,
        pub creator: i32,
        pub duration_ms: u32,
        pub duration_type: i32,
        pub linked: u8,
        pub ability: i32,
        pub flags: i32,
        pub stationary: u8,
    }

    #[repr(C)]
    pub struct dl_sv_waypoint {
        pub id: u32,
        pub tag: *const c_char,
        pub position: [f32; 3],
        pub orientation: [f32; 4],
        pub active: u8,
        pub has_map_note: i32,
        pub map_note_enabled: u8,
        pub map_note_type: i32,
        pub map_note_text: u32,
    }

    #[repr(C)]
    pub struct dl_sv_area {
        pub tag: *const c_char,
        pub id: u32,
        pub placeables: *const dl_sv_placeable,
        pub placeable_count: u32,
        pub creatures: *const dl_sv_creature,
        pub creature_count: u32,
        pub triggers: *const dl_sv_trigger,
        pub trigger_count: u32,
        pub waypoints: *const dl_sv_waypoint,
        pub waypoint_count: u32,
        pub rooms_viewed: *const u32,
        pub room_viewed_count: u32,
        pub effects: *const dl_sv_effect,
        pub effect_count: u32,
        pub vars: *const dl_sv_var,
        pub var_count: u32,
        pub aoe_count: u32,
        pub store_count: u32,
        pub sound_count: u32,
        pub explored: *const u8,
        pub explored_size: u32,
        pub stores: *const dl_sv_store,
        pub min_creature_importance: i32,
        pub sounds: *const dl_sv_sound,
        pub aoes: *const dl_sv_aoe,
        pub whole: i32,
        pub has_min_creature_importance: i32,
    }

    #[repr(C)]
    pub struct dl_sv_store {
        pub id: u32,
        pub template_resref: *const c_char,
        pub tag: *const c_char,
        pub position: [f32; 3],
        pub event_script: *const c_char,
        pub has_markup: i32,
        pub markup: i32,
        pub has_markdown: i32,
        pub markdown: i32,
        pub has_gold: i32,
        pub gold: i32,
        pub has_max_buy_price: i32,
        pub max_buy_price: i32,
        pub will_not_buy: *const u32,
        pub will_not_buy_count: u32,
        pub will_only_buy: *const u32,
        pub will_only_buy_count: u32,
        pub items: *const dl_sv_item,
        pub item_count: u32,
        pub has_max_items: i32,
        pub max_items: i32,
    }

    #[repr(C)]
    pub struct dl_sv_quest {
        pub resref: *const c_char,
        pub parent: *const c_char,
        pub group: *const c_char,
        pub completed: u8,
        pub has_title: i32,
        pub title: u32,
        pub has_text: i32,
        pub text: u32,
        pub updated: u8,
        pub area_tag: *const c_char,
        pub offer_id: *const c_char,
    }

    #[repr(C)]
    pub struct dl_sv_group {
        pub id: i32,
        pub hostiles: *const i32,
        pub hostile_count: u32,
    }

    #[repr(C)]
    pub struct dl_sv_plot_action {
        pub id: i32,
        pub state: i32,
        pub count: i32,
        pub updated: i32,
    }

    #[repr(C)]
    pub struct dl_sv_pin {
        pub map: *const c_char,
        pub tag: *const c_char,
        pub state: i32,
        pub activated: i32,
        pub flash: i32,
        pub name_strref: u32,
        pub last_state: i32,
    }

    #[repr(C)]
    pub struct dl_sv_point {
        pub x: f32,
        pub y: f32,
    }

    #[repr(C)]
    pub struct dl_sv_wm_map {
        pub tag: *const c_char,
        pub player: *const c_char,
        pub before: *const dl_sv_point,
        pub before_count: u32,
        pub after: *const dl_sv_point,
        pub after_count: u32,
    }

    #[repr(C)]
    pub struct dl_sv_destination {
        pub tag: *const c_char,
        pub guids: *const *const c_char,
        pub guid_count: u32,
    }

    #[repr(C)]
    pub struct dl_sv_journal_group {
        pub resref: *const c_char,
        pub priority: u16,
        pub open_in_current: u8,
        pub open_in_completed: u8,
    }

    #[repr(C)]
    pub struct dl_sv_conv_line {
        pub speaker: u32,
        pub text: u32,
        pub reply: u8,
    }

    #[repr(C)]
    pub struct dl_sv_conversation {
        pub lines: *const dl_sv_conv_line,
        pub line_count: u32,
    }

    #[repr(C)]
    pub struct dl_sv_ambient {
        pub owner: u32,
        pub speaker: u32,
        pub conversation: *const c_char,
        pub line: u32,
    }

    #[repr(C)]
    pub struct dl_sv_campaign {
        pub id: u32,
        pub resource: *const c_char,
        pub creature_time_before_decay: i32,
        pub vars: *const dl_sv_var,
        pub var_count: u32,
        pub entry_area: *const c_char,
        pub entry_area_list: *const c_char,
        pub entry_position: [f32; 3],
        pub entry_orientation: [f32; 3],
        pub groups: *const dl_sv_group,
        pub group_count: u32,
        pub active: *const dl_sv_quest,
        pub active_count: u32,
        pub completed: *const dl_sv_quest,
        pub completed_count: u32,
        pub bare: *const dl_sv_quest,
        pub bare_count: u32,
        pub journal_marked: *const c_char,
        pub journal_story_text: u32,
        pub destinations: *const dl_sv_destination,
        pub destination_count: u32,
        pub conversations: *const dl_sv_conversation,
        pub conversation_count: u32,
        pub journal_groups: *const dl_sv_journal_group,
        pub journal_group_count: u32,
        pub plot_actions: *const dl_sv_plot_action,
        pub plot_action_count: u32,
        pub plot_actions_enabled: u8,
        pub plot_actions_set: i32,
        pub world_map: *const c_char,
        pub world_map_gui: i32,
        pub pins: *const dl_sv_pin,
        pub pin_count: u32,
        pub maps: *const dl_sv_wm_map,
        pub map_count: u32,
        pub world_map_secondary: *const c_char,
        pub ambient: *const dl_sv_ambient,
        pub ambient_count: u32,
        pub world_map_last_pin: u32,
    }

    #[repr(C)]
    pub struct dl_sv_plot {
        pub guid: *const c_char,
        pub words: [u32; 4],
    }

    #[repr(C)]
    pub struct dl_sv_approval {
        pub id: i32,
        pub level: i32,
        pub desc_strref: u32,
    }

    #[repr(C)]
    pub struct dl_sv_party {
        pub id: u32,
        pub pool: *const dl_sv_creature,
        pub pool_count: u32,
        pub backpack: *const dl_sv_item,
        pub backpack_count: u32,
        pub plot_items: *const dl_sv_item,
        pub plot_item_count: u32,
        pub money: i32,
        pub has_max_items: i32,
        pub max_items: i32,
        pub recipes: *const i32,
        pub recipe_count: u32,
        pub selected: u32,
        pub leader: u32,
        pub approvals: *const dl_sv_approval,
        pub approval_count: u32,
        pub hold_positions: u8,
        pub run_in_drive_mode: u8,
        pub quickbar_locked: u8,
        pub auto_level_default: u8,
        pub has_hold_positions: u8,
        pub has_run_in_drive_mode: u8,
        pub has_quickbar_locked: u8,
        pub has_auto_level_default: u8,
        pub picker_gui_status: i32,
        pub plots: *const dl_sv_plot,
        pub plot_count: u32,
        pub seen_lines: *const u32,
        pub seen_line_count: u32,
        pub unread_codex: *const *const c_char,
        pub unread_codex_count: u32,
        pub backpack_sort: i32,
        pub quickbar_expand: f32,
        pub stored_items: *const dl_sv_stored_item,
        pub stored_item_count: u32,
        pub new_items: *const u32,
        pub new_item_count: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct dl_sv_stored_item {
        pub item: u32,
        pub owner: u32,
        pub slot: u32,
        pub weapon_set: u32,
    }

    #[repr(C)]
    pub struct dl_sv_event {
        pub kind: *const c_char,
        pub day: i32,
        pub time: i32,
        pub caller: u32,
        pub target: u32,
        pub id: i32,
        pub has_script: i32,
        pub script_type: i32,
        pub script_creator: u32,
        pub script_target: u32,
        pub script_name: *const c_char,
        pub script_data: dl_sv_data,
    }

    #[repr(C)]
    pub struct dl_sv_top {
        pub campaign: dl_sv_campaign,
        pub hero: dl_sv_creature,
        pub has_party: u8,
        pub party: dl_sv_party,
        pub seconds_played: i32,
        pub build: i32,
        pub area_tags: *const *const c_char,
        pub area_tag_count: u32,
        pub world_day: i32,
        pub world_time: i32,
        pub next_effect_id: i32,
        pub last_object_id: u32,
        pub events: *const dl_sv_event,
        pub event_count: u32,
        pub save_version: i32,
        pub cheat_used: u8,
        pub map_zoom: f32,
        pub map_legend: u8,
        // The add-ins and the id pools (dl_sv_add_in, dl_sv_id_pool), which the reader gave and the writer does not
        // take (it keeps the original's): null here.
        pub add_ins: *const c_void,
        pub add_in_count: u32,
        pub id_pools: *const c_void,
        pub id_pool_count: u32,
    }

    #[repr(C)]
    pub struct dl_save_meta {
        pub seconds_played: i32,
        pub level: i32,
        pub character_class: i32,
        pub gender: i32,
        pub race: i32,
        pub background: i32,
        pub area: *const c_char,
        pub character: *const c_char,
        pub name: *const c_char,
        pub story: *const c_char,
        pub modules: *const c_char,
        pub module_overrides: *const c_char,
    }

    /// A save written (`dl_save_write`): opaque.
    #[repr(C)]
    pub struct dl_save_written {
        _private: [u8; 0],
    }

    unsafe extern "C" {
        pub fn dl_save_write(
            original: *const u8,
            len: usize,
            top: *const dl_sv_top,
            areas: *const dl_sv_area,
            area_count: u32,
        ) -> *mut dl_save_written;
        pub fn dl_save_written_bytes(w: *const dl_save_written, len: *mut usize) -> *const u8;
        pub fn dl_save_written_report(w: *const dl_save_written) -> *const c_char;
        pub fn dl_save_written_duplicates(w: *const dl_save_written, count: *mut u32) -> *const u32;
        pub fn dl_save_written_counts(
            w: *const dl_save_written,
            created: *mut u32,
            removed: *mut u32,
            renumbered: *mut u32,
            unwritten: *mut u32,
        );
        pub fn dl_save_written_free(w: *mut dl_save_written);
        pub fn dl_save_blank() -> *mut dl_save_written;
        pub fn dl_save_meta_write(original: *const u8, len: usize, meta: *const dl_save_meta) -> *mut dl_save_written;
    }
}

mod write;
pub use write::{Written, blank};

/// A script variable of an object (`ScriptVarTable`): one struct per variable, the struct's
/// template saying its type (SVI1 int, SVF1 float, SVS1 string, SVO1 object, SVR1 resource).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum VarValue {
    Int(i32),
    Float(f32),
    Text(String),
    Object(u32),
    Resource(String),
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Var {
    pub name: String,
    pub value: VarValue,
}

/// A dataarray (`DTA1`): the typed lists an effect keeps its arguments in.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DataArrays {
    pub ints: Vec<i32>,
    pub floats: Vec<f32>,
    pub bools: Vec<i32>,
    pub objects: Vec<u32>,
    pub strings: Vec<String>,
    pub vectors: Vec<[f32; 3]>,
    #[serde(default)]
    pub quaternions: Vec<[f32; 4]>,
}

/// A command of an object's queue, or the one it has under way (`CMD1`; the `CAQ1`'s sub-actions are not carried).
/// `data` is the command's parameter block as the exe keeps it (`CDataArrays`: DAOLib dev/script_commands/commands.md).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedCommand {
    /// commands.gda's row (`COMMAND_TYPE_*`).
    pub kind: u8,
    pub is_static: bool,
    pub player_issued: bool,
    pub data: DataArrays,
}

/// A sub-action of the command under way (`SAC1`), as the engine puts it back on a load (raw, no rebasing): its type,
/// its flag and interruptable bytes, the elapsed and last-elapsed milliseconds, the duration (0 untimed) and the delay
/// still to spend, and its data.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedSubaction {
    pub kind: u32,
    pub flag: bool,
    pub interruptable: u8,
    pub elapsed_ms: i32,
    pub last_ms: i32,
    pub length_ms: i32,
    pub delay_ms: i32,
    pub data: DataArrays,
}

/// One row of a party member's tactics (`PTE1`).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SavedTacticEntry {
    pub target_object: u32,
    pub condition_object: u32,
    pub enabled: bool,
    pub target: u8,
    pub condition: u16,
    pub command: i32,
    pub command_param: i32,
    pub item_tag: String,
    pub item_resref: String,
}

/// A party member's tactics (`PTT1`): the rows, the preset in use and the custom presets.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SavedTactics {
    pub enabled: bool,
    pub dirty: bool,
    /// 0 none, 1 custom, 2 predefined (DAOLib dev/PARTY.md).
    pub preset_type: u8,
    pub preset_index: u8,
    pub entries: Vec<SavedTacticEntry>,
    /// The predefined presets added (tacticsuserpresets rows).
    pub preset_list: Vec<u8>,
    pub custom: Vec<Vec<SavedTacticEntry>>,
}

/// An event waiting in the AI master's queue (SavegameAIMaster's SavegameEventQueue: `EBAS`, or `ESCR`
/// for a script's), due at a day and milliseconds of the world timer. The game save writes the whole
/// queue (0x0064A9D0) and reads it back (0x0064AAD0; DAOLib dev/LOAD_EVENTS.md); the area's save
/// keeps none.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedEvent {
    /// Its template: "EBAS" or "ESCR".
    pub kind: String,
    pub day: i32,
    pub time: i32,
    pub caller: u32,
    pub target: u32,
    pub id: i32,
    /// A script's event (`SCE1`): its type, creator, target, script and data.
    pub script: Option<SavedScriptEvent>,
}

/// A script event in the queue (`SCE1`).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedScriptEvent {
    pub kind: i32,
    pub creator: u32,
    pub target: u32,
    pub script: String,
    pub data: DataArrays,
}

/// An effect on an object (`GME1`).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedEffect {
    pub id: i32,
    pub kind: i32,
    pub duration_type: i32,
    /// The duration and the time elapsed of it, in milliseconds as the save keeps them (0x40E8, 0x40EA).
    pub duration_ms: i32,
    pub elapsed_ms: i32,
    pub animation: i32,
    pub priority: i32,
    pub creator: u32,
    pub ability: i32,
    pub flags: i32,
    pub engine: DataArrays,
    pub data: DataArrays,
}

/// An item (`ITL1`) in a creature's equipment, a backpack or a container. In equipment its
/// position is (slot, weapon set, 0).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedItem {
    pub id: u32,
    pub template: String,
    pub tag: String,
    pub position: [f32; 3],
    pub cost: i32,
    pub base_cost: i32,
    pub stack: i32,
    pub ability: i32,
    /// ItemProperties, their powers, and the effect each added (ItemPropertyEffectID).
    pub properties: Vec<i32>,
    pub powers: Vec<i32>,
    pub property_effects: Vec<i32>,
    pub subitems: Vec<String>,
    pub crafting_recipe: i32,
    pub droppable: bool,
    pub damaged: bool,
    pub irremovable: bool,
    pub indestructible: bool,
    pub stealable: bool,
    pub infinite: bool,
    pub plot: bool,
    pub material: i32,
    pub vars: Vec<Var>,
    pub effects: Vec<SavedEffect>,
    /// ItemPropertyVFXID (1018): the visual effect each property put on its holder, parallel to `properties`.
    #[serde(default)]
    pub property_vfx: Vec<i32>,
    /// The on-hit property whose visual is shown (SavegameItemCurrentVFXPropertyID 16233 and ...Power 16234), none
    /// where the save lacks them.
    #[serde(default)]
    pub current_vfx: Option<i32>,
    #[serde(default)]
    pub current_vfx_power: Option<i32>,
    /// The item's heraldry byte (field 16237 = 0x3F6D, item +0x46C), none where the save lacks it.
    #[serde(default)]
    pub heraldry: Option<i32>,
}

/// One of a creature's properties (`ATTR`, `DPLT`, `SMPL`): by properties.gda's row.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Stat {
    pub property: i32,
    pub base: f32,
    pub modifier: f32,
    /// A depletable's current value (health, mana, stamina).
    pub current: Option<f32>,
    /// A depletable's regeneration properties out of combat and in it (SavegameStatRegen 16304, SavegameStatComRegen
    /// 16303).
    #[serde(default)]
    pub regen: Option<i32>,
    #[serde(default)]
    pub combat_regen: Option<i32>,
}

/// A quickbar slot (`CQS1`): its ability, the item it is used from (by tag and template, empty for none), its slot
/// (`SavegameQuickslotNumber`, the bar's map key; none for a slot without one, which the load 0x0062C3D0 keys by its
/// index in its list, DAOLib #248; the game's writer 0x0062B1E0 always writes one) and its bar (0 to 4: the list it was
/// in, SavegameQuickslots and SavegameQuickslots1 to 4; the load 0x0062C3D0).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Quickslot {
    pub ability: i32,
    pub item_tag: String,
    pub template: String,
    #[serde(default)]
    pub number: Option<i32>,
    #[serde(default)]
    pub bar: i32,
}

/// A follower state, or a bool as Paragon's first saves wrote it (true ACTIVE).
fn state_or_bool<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<i32, D::Error> {
    #[derive(serde::Deserialize)]
    #[serde(untagged)]
    enum Either {
        State(i32),
        Flag(bool),
    }
    Ok(match <Either as serde::Deserialize>::deserialize(d)? {
        Either::State(s) => s,
        Either::Flag(f) => i32::from(f),
    })
}

impl SavedCreature {
    /// In the party at the save: ACTIVE (1) or LOCKEDACTIVE (7).
    pub fn in_party(&self) -> bool {
        matches!(self.follower_state, 1 | 7)
    }
}

/// A creature: the hero (`CRP1`), a party pool member (`CRL1`) or one an area keeps (`CRE1`).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedCreature {
    /// SavegameIsPlotGiver (16455): SetPlotGiver's flag, which the map points to.
    #[serde(default)]
    pub plot_giver: bool,
    pub id: u32,
    pub template: String,
    pub tag: String,
    pub position: [f32; 3],
    /// A quaternion x, y, z, w.
    pub orientation: [f32; 4],
    pub active: bool,
    /// SavegamePartyMembers (16203): the follower state, GetFollowerState's answer (DAOLib SAVE_WRITER.md): 0 none,
    /// 1 ACTIVE, 2 AVAILABLE (the camp's), 3 UNAVAILABLE, 5 SUSPENDED, 7 LOCKEDACTIVE. Only ACTIVE and LOCKEDACTIVE are
    /// in the party (`in_party`); the others are in the pool alone. Paragon saves from before it was a state wrote
    /// `party_member`, a bool, read as ACTIVE or none.
    #[serde(default, alias = "party_member", deserialize_with = "state_or_bool")]
    pub follower_state: i32,
    pub event_script: String,
    pub name_strref: Option<u32>,
    /// The name the save gave it itself (the hero's, as typed in character creation).
    pub name: Option<String>,
    pub immortal: bool,
    pub plot: bool,
    pub group: i32,
    pub team: i32,
    pub race: i32,
    pub rank: i32,
    pub importance: i32,
    pub no_perm_death: bool,
    pub time_since_death: i32,
    /// Whether the save's struct lacked SavegameCreatureNoPermDeath (0x4060): the creature then keeps its template's
    /// (`CCCreature::LoadFromStruct` 0x006BE980 stores the field only where the struct has it, CCCreature.cpp:13541).
    /// False for a record made here and not loaded from a file: the game's own writer always writes the field.
    #[serde(default)]
    pub no_perm_death_absent: bool,
    /// The same for SavegameCreatureTimeSinceDeath (0x4061), the corpse's clock.
    #[serde(default)]
    pub time_since_death_absent: bool,
    /// SavegameCreatureBodybagId (16600, the creature's +0x790): the body bag its corpse's loot goes to.
    #[serde(default)]
    pub body_bag_id: Option<u32>,
    pub stealth: i32,
    /// SavegameCreatureItemsScaled (16474): the creature's ItemsScaled byte (+0xCC4), which makes a later
    /// `ScaleEquippedItems` at level 0 do nothing (DAOLib dev/ITEMS.md; saved 0x006B2825, loaded 0x006BEDE5).
    #[serde(default)]
    pub items_scaled: bool,
    pub can_level_up: i32,
    pub controllable: bool,
    pub interactive: bool,
    pub trackable: bool,
    pub non_party: bool,
    pub follower_substate: i32,
    pub follower_locked: bool,
    pub follower_follow: bool,
    pub roam_radius: f32,
    pub roam_center: [f32; 3],
    pub pool_name: String,
    /// A pool member's availability byte (0x405F, the pool object's +0x1C): none where the save has none.
    pub pool_available: Option<bool>,
    /// False where the save has no stats list for it (core's `stats` none: the template's Combatant flag is set, the
    /// writer saves combatants' stats only): the template's stats stay. Not "never active".
    pub has_stats: bool,
    pub spells: Vec<i32>,
    pub talents: Vec<i32>,
    pub skills: Vec<i32>,
    pub modal_abilities: Vec<i32>,
    pub stats: Vec<Stat>,
    pub heroic_stats: Vec<Stat>,
    /// SavegameHeroicPartyStatList (16352): the party-wide properties (ids 2000 and up), one shared set kept in the
    /// hero's record alone; `Stat::property` is the id less 2000.
    #[serde(default)]
    pub heroic_party_stats: Vec<Stat>,
    pub quickslots: Vec<Quickslot>,
    /// Whether it has the quick bars (a `CPS1`: the party's per-member data), the bar shown (SavegameCurentQbar) and
    /// the bar's lock (SavegameLockQbar).
    #[serde(default)]
    pub has_quickbar: bool,
    #[serde(default)]
    pub current_quickbar: i32,
    #[serde(default)]
    pub quickbar_locked: bool,
    /// Its auto level-up (SavegameAutoLevelUp 16329, party data +0x30, read as a signed byte by `LoadQuickbars`
    /// 0x0062C3D0): 0 off, 1 on, 2 forced (the scripts' value for a follower who levels itself). A save of Paragon's
    /// older JSON kept a bool, always false.
    #[serde(deserialize_with = "state_or_bool")]
    pub auto_level_up: i32,
    /// The hero's module history (the party creature's 16339 and 16340, writers `GetModuleListWithCurrent` 0x0062A3B0
    /// and `GetModuleOverrideListWithCurrent` 0x0062A560): ";"-ended names, "" where the creature has none. An imported
    /// hero brings the modules it has played; a write adds the current one to the first.
    #[serde(default)]
    pub module_names: String,
    #[serde(default)]
    pub module_overrides: String,
    pub appearance: SavedAppearance,
    pub equipment_set: i32,
    pub equipment: Vec<SavedItem>,
    pub backpack: Vec<SavedItem>,
    pub plot_items: Vec<SavedItem>,
    pub money: i32,
    pub effects: Vec<SavedEffect>,
    pub vars: Vec<Var>,
    /// The hero's head morph: a GFF4 file (MORP) embedded in the save.
    pub morph: Vec<u8>,
    pub sound_set: String,
    pub class_ranks: Vec<(i32, i32)>,
    /// The commands queued (SavegameCommandList) and the one under way (the action queue's current command).
    #[serde(default)]
    pub commands: Vec<SavedCommand>,
    #[serde(default)]
    pub current_command: Option<SavedCommand>,
    /// The sub-actions of the command under way: none where the save has no action queue struct (a save of Paragon's
    /// own does not keep them), a list, perhaps empty, where it has.
    #[serde(default)]
    pub current_subactions: Option<Vec<SavedSubaction>>,
    /// Its tactics, where the save has a table (SavegameTacticsHasTable).
    #[serde(default)]
    pub tactics: Option<SavedTactics>,
    /// The hero's portrait camera (SavegamePlayerPortrait*): none where the save has none, and for every other
    /// creature.
    #[serde(default)]
    pub portrait: Option<SavedPortrait>,
    /// SavegameObjectLoopingAnimation (16256, 0x3F80): the row its animation hands on to when saved (its next
    /// animation, +0x140, written by `CCObject::SaveToStruct` 0x00697EE0 at 0x00697FB2), which
    /// `CCObject::LoadFromStruct` (0x00698ED0) plays again: a creature saved sitting sits (#566). paragon-formats'
    /// reader gives it for the hero, the pool and an area's creatures alike, Paragon's capture gives it from the
    /// creature's body, and its write lays it over the file (paragon-data's `write_looping_animations`, #571: DAOLib's
    /// typed writer does not carry it). None where the struct has no such field and in a record of Paragon's own model
    /// from before it was kept.
    #[serde(default)]
    pub looping_animation: Option<u32>,
}

/// The hero's portrait camera as the save keeps it (SavegamePlayerPortraitPitch to PositionV, 16332 to 16338), the
/// creature's +0x598 record PortraitRenderer::Render (0x007F46E0) frames the hero by.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedPortrait {
    pub pitch: f32,
    pub yaw: f32,
    pub tint: f32,
    pub expression: f32,
    pub distance: f32,
    pub position_h: f32,
    pub position_v: f32,
}

/// A creature's appearance (`APP1`, `APL1`, `APC1`): its row of apr_base, gender, gore.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedAppearance {
    pub kind: Option<i32>,
    pub gender: Option<i32>,
    pub original: Option<i32>,
    pub gore: f32,
    pub decapitated: bool,
    pub heraldry: Vec<i32>,
    pub morph_name: String,
}

/// A placeable (`PLC1`).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedPlaceable {
    /// SavegameIsPlotGiver (16455).
    #[serde(default)]
    pub plot_giver: bool,
    pub id: u32,
    pub template: String,
    pub tag: String,
    pub position: [f32; 3],
    pub orientation: [f32; 4],
    /// The placeable's state, a row of its state controller (PLC_STATE_*).
    pub state: i32,
    pub useable: bool,
    pub active: bool,
    pub immortal: bool,
    pub plot: bool,
    pub health: f32,
    pub max_health: f32,
    pub event_script: String,
    pub items: Vec<SavedItem>,
    /// MaxItems (16226), None where the record has none: `ListItemLocation::LoadItemList` (0x007CA990) reads it with
    /// the current limit as the default and sets whatever it reads, 0 and below included (slot 0x54, no test at
    /// 0x007CA9C6).
    pub max_items: Option<i32>,
    pub treasure_group: i32,
    pub rank: i32,
    pub team: i32,
    pub pick_lock: i32,
    pub trap_detected: bool,
    /// SavegameObjectDCDetectCheck (16260, +0x644) and DCDisarmCheck (16261, +0x648): the trap's difficulties, kept
    /// where the record has them.
    #[serde(default)]
    pub detect_check: Option<i32>,
    #[serde(default)]
    pub disarm_check: Option<i32>,
    pub name_strref: Option<u32>,
    pub body_bag: bool,
    /// SavegamePlaceableLootableObject (16602, +0x664): a body bag's creature.
    #[serde(default)]
    pub lootable_object: Option<u32>,
    /// SavegameObjectLootableCreatureAppearanceType (16257, +0x668): the appearance a body bag keeps of its creature,
    /// which names its model once the corpse has decayed (0x0074CB30, 0x0074CB80).
    #[serde(default)]
    pub lootable_appearance: Option<u16>,
    /// SavegameObjectInteractionRadius (16262, +0x3CC): how near a user comes to use it, the instance's or the
    /// template's (`CCObject::LoadFromStruct` 0x00698ED0 reads it back where the record has it, 0x006993D5).
    #[serde(default)]
    pub interaction_radius: Option<f32>,
    pub effects: Vec<SavedEffect>,
    pub vars: Vec<Var>,
    #[serde(default)]
    pub commands: Vec<SavedCommand>,
    #[serde(default)]
    pub current_command: Option<SavedCommand>,
    #[serde(default)]
    pub current_subactions: Option<Vec<SavedSubaction>>,
    /// The PLC1 struct the record was read from, where it was read from an original's file: the fields a load reads by
    /// their labels (Paragon's `placeable::load_from_struct`). None for a record of Paragon's own model.
    #[serde(skip)]
    pub fields: Option<SavedStruct>,
}

/// A struct of an original's save held with the file's bytes, so that a record can keep the struct it was read from
/// between the save's read and the object's load: the place paragon-formats' GFF4 reader gives it back from
/// (`gff4::File::struct_at`, its template's index and its offset in the bytes). paragon-data's
/// `fields::with_saved_struct` reads it.
#[derive(Clone)]
pub struct SavedStruct {
    pub file: std::sync::Arc<[u8]>,
    pub template: usize,
    pub offset: usize,
}

impl std::fmt::Debug for SavedStruct {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SavedStruct(template {} at {})", self.template, self.offset)
    }
}

/// Two holders are equal by their own fields: the struct a record was read from is where it came from, not part of it.
impl PartialEq for SavedStruct {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// A trigger (`TRGR` and its kinds).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedTrigger {
    pub id: u32,
    pub kind: String,
    pub template: String,
    pub tag: String,
    pub position: [f32; 3],
    pub orientation: [f32; 4],
    pub active: bool,
    pub event_script: String,
    /// The outline (SavegameAreaTriggerGeometry 16101, a list of vec3): each point less the trigger's `position`, as
    /// the engine writes it (0x00799E10) and its load adds the position back (0x0079A7E0). A save of Paragon's from
    /// before its lists were whole kept x and y of each point in one list, absolute, which is read as none: its load
    /// takes the file's trigger (`overlay_area`).
    #[serde(deserialize_with = "points_or_older")]
    pub geometry: Vec<[f32; 3]>,
    pub vars: Vec<Var>,
    #[serde(default)]
    pub commands: Vec<SavedCommand>,
    #[serde(default)]
    pub current_command: Option<SavedCommand>,
    #[serde(default)]
    pub current_subactions: Option<Vec<SavedSubaction>>,
    /// A reverb or sounds region's preset (TRAR, TRAV; SavegameAreaTriggerReverbPreset 16108): none for the other
    /// kinds.
    #[serde(default)]
    pub reverb: Option<String>,
    /// A sounds region's sound objects (TRAV; 16111), as the region holds them.
    #[serde(default)]
    pub sounds: Vec<SavedSound>,
    /// A music region's states and delays (TRAM; 16113 to 16116).
    #[serde(default)]
    pub music: Option<SavedMusic>,
    /// SavegameAreaTriggerType (16112), the class the engine makes it by (`CCTrigger::Create` 0x0067A690): 0 a plain
    /// trigger, 1 a transition, 2 a trap (each from its template), 3 a reverb region, 4 a reverb region with sounds, 5
    /// a music region. None in a save of Paragon's from before the kinds were kept.
    #[serde(default)]
    pub trigger_type: Option<i32>,
}

/// A music region's states and delays as its save holds them (`CCTriggerAudioMusicVolume` +0x510 to +0x51C: the delays
/// are seconds once loaded, 0x0079AAA0 reads them as floats).
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedMusic {
    pub enter_state: i32,
    pub exit_state: i32,
    pub enter_delay_s: f32,
    pub exit_delay_s: f32,
}

/// A sound object (`SND1`, `CCSoundObject`) as its save holds it (0x007C2970 writes it, 0x007C2BE0 makes the object
/// from it alone): the fields of an area's `SoundList` entry, placed, with its Active flag as it was left. A script's
/// `ActivateSoundByTag` changes that flag.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedSound {
    pub id: u32,
    /// SoundTag (16900), the object's tag.
    pub tag: String,
    /// SoundName (16902), the FMOD event's path.
    pub event: String,
    pub position: [f32; 3],
    pub orientation: [f32; 4],
    pub active: bool,
    /// Decibels.
    pub volume: f32,
    pub pitch: f32,
    pub fade_in_ms: i32,
    pub fade_out_ms: i32,
    pub max_distance_mult: f32,
    pub cone_inside: f32,
    pub cone_outside: f32,
    pub cone_volume: f32,
    pub priority: i32,
    pub occludable: bool,
}

/// An area of effect (`CCAreaOfEffectObject`), as its save writes it (0x007E4C70 after the object's own fields; DAOLib
/// dev/script_commands/aoe.md): SavegameAOEID 16603 its row, 16604 its shape byte, 16605-16607 radius, width and
/// length, 16608 its creator, 16609 its duration left in ms, 16610 its duration type, 16611 linked, 16750 its ability,
/// 16751 its flags, 16752 stationary; an original save's read by core (`savegame::AreaOfEffect`).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedAoe {
    pub id: u32,
    pub position: [f32; 3],
    pub orientation: [f32; 4],
    /// The object's event script (SavegameObjectEventScript 16221, written as the apply's script set it).
    pub event_script: String,
    /// Its tag: its row's Label, which its load sets again (0x007E5060 through 0x00696590).
    #[serde(default)]
    pub tag: String,
    pub row: i32,
    pub shape: u8,
    pub radius: f32,
    pub width: f32,
    pub length: f32,
    pub creator: u32,
    pub duration_ms: u32,
    pub duration_type: i32,
    pub linked: bool,
    pub ability: i32,
    pub flags: i32,
    pub stationary: bool,
}

/// A waypoint (`WPT1`).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedWaypoint {
    pub id: u32,
    pub tag: String,
    pub position: [f32; 3],
    pub orientation: [f32; 4],
    pub active: bool,
    /// Its map note (SavegameWaypointMapNote 16710 and its enabled, type and text: 16711, 16713, 16714), none where
    /// it has none (16710 zero).
    #[serde(default)]
    pub map_note: Option<crate::MapNote>,
}

/// A store (`STO1`; exe 0x007EB510 writes it, 0x007EC0B0 reads it: DAOLib dev/SAVES.md). The engine reads no ObjectID
/// for a store (it gets a new one at each load) and the struct has no variables; a value the save lacks (none) is the
/// template's, and the buy lists are appended to the template's. Its items are its stock as left.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedStore {
    pub id: u32,
    pub template: String,
    pub tag: String,
    pub position: [f32; 3],
    pub event_script: String,
    /// SavegameStoreMarkUp (16151), percent.
    pub markup: Option<i32>,
    /// SavegameStoreMarkDown (16150), percent.
    pub markdown: Option<i32>,
    /// StoreGold (16152), copper; -1 infinite.
    pub gold: Option<i32>,
    /// MaxBuyPrice (16153); -1 no limit.
    pub max_buy_price: Option<i32>,
    /// WillNotBuy (16154) and WillOnlyBuy (16155): base item rows.
    pub will_not_buy: Vec<u32>,
    pub will_only_buy: Vec<u32>,
    /// SavegameStoreItemList (16156).
    pub items: Vec<SavedItem>,
    pub max_items: Option<i32>,
}

/// A trigger's points as a save of Paragon's keeps them: a list of points, or the one list of absolute x and y an older
/// one wrote (read as none; its load takes the file's trigger).
fn points_or_older<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Vec<[f32; 3]>, D::Error> {
    #[derive(serde::Deserialize)]
    #[serde(untagged)]
    enum Points {
        Points(Vec<[f32; 3]>),
        Older(#[allow(dead_code)] Vec<f32>),
    }
    Ok(match <Points as serde::Deserialize>::deserialize(d)? {
        Points::Points(p) => p,
        Points::Older(_) => Vec::new(),
    })
}

/// An area's stores as a save of Paragon's keeps them: a list, or the count an older one wrote (read as none).
fn stores_or_count<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Vec<SavedStore>, D::Error> {
    #[derive(serde::Deserialize)]
    #[serde(untagged)]
    enum Stores {
        List(Vec<SavedStore>),
        Count(#[allow(dead_code)] usize),
    }
    Ok(match <Stores as serde::Deserialize>::deserialize(d)? {
        Stores::List(l) => l,
        Stores::Count(_) => Vec::new(),
    })
}

/// An area the save keeps (`ARE1`): the objects in it as they were left.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedArea {
    pub tag: String,
    pub id: u32,
    pub placeables: Vec<SavedPlaceable>,
    pub creatures: Vec<SavedCreature>,
    pub triggers: Vec<SavedTrigger>,
    pub waypoints: Vec<SavedWaypoint>,
    pub rooms_viewed: Vec<u32>,
    pub effects: Vec<SavedEffect>,
    pub vars: Vec<Var>,
    /// How many areas of effect and sound objects it holds (kept for the saves of Paragon's that wrote these alone).
    pub aoes: usize,
    /// Its areas of effect (SavegameAreaAOEs 16013), the list the area's load takes (`CCArea::ReadAreaEffectList`
    /// 0x0067E0D0).
    #[serde(default)]
    pub aoe_objects: Vec<SavedAoe>,
    pub sounds: usize,
    /// Its sound objects (SavegameAreaSounds 16019) as the save holds them: `sounds` of them, or none in a save of
    /// Paragon's from before they were kept (the area's own then).
    #[serde(default)]
    pub sound_objects: Vec<SavedSound>,
    /// Its stores (SavegameAreaStores 16017).
    #[serde(default, deserialize_with = "stores_or_count")]
    pub stores: Vec<SavedStore>,
    /// SavegameAreaMap (16016): the explored grid, `W * H / 8 + 1` bytes, bit `y * W + x` (LSB first) of the cell in
    /// row y and column x of the 6 m cells over the area's map rectangle (exe 0x007C9620, 0x007C9580).
    #[serde(default)]
    pub explored: Vec<u8>,
    /// SavegameAreaMinImportance (AreaMinImportance, 16020): the creature filter the area was saved with (CCArea
    /// +0x23C), read by the creature loader (0x00683820). None for a save of Paragon's from before this was kept: it
    /// keeps every creature it holds.
    #[serde(default)]
    pub min_creature_importance: Option<i32>,
    /// Whether the struct holds every list of the area, as an original save's does: the area's load then takes each
    /// list from it and none from the .are (`CCArea::ReadFromSave` 0x006882C0; the creatures' importance aside). False
    /// in a save of Paragon's from before its lists were whole (no sound objects, no reverb regions, the stores as a
    /// count).
    #[serde(default)]
    pub whole: bool,
}

impl SavedArea {
    /// Whether the engine takes the struct (core's `Area::Used`): `CCArea::Load` 0x0068B1B0 reads its ObjectID
    /// (0x0068B341 `PUSH 0x17`, its default 0 from 0x0068B347) and at 0x0068B350 `CMP EAX,-0x1` / 0x0068B353 `JZ
    /// 0x0068b377` leaves the struct null for -1, so every list is read from the .are alone.
    pub fn used(&self) -> bool {
        self.id != u32::MAX
    }
}

/// The plot manager's flags of one plot: its GUID and the four words of 32 flags.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SavedPlot {
    pub guid: String,
    pub words: [u32; 4],
}

/// The picker's status of a save that has none: PP_GUI_STATUS_USE, the engine's default (DAOLib Savegame.h).
fn picker_default() -> i32 {
    2
}

/// The party (`PRTY`).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedParty {
    pub id: u32,
    /// The members of the pool other than the hero.
    pub pool: Vec<SavedCreature>,
    /// The one backpack, the plot items and the purse (copper).
    pub backpack: Vec<SavedItem>,
    pub plot_items: Vec<SavedItem>,
    pub money: i32,
    /// MaxItems (16226) of the backpack's list, None where the record has none (0x007CA990, as the placeable's).
    pub max_items: Option<i32>,
    pub recipes: Vec<i32>,
    pub selected: u32,
    pub leader: u32,
    pub approval: Vec<(i32, i32)>,
    /// Each approval record's description (APRV's Desc), a string reference, by follower id; a record without one is
    /// absent.
    #[serde(default)]
    pub approval_desc: Vec<(i32, u32)>,
    /// The party picker's status, the scripts' PP_GUI_STATUS (PRTY field 16274: 0 no use, 1 read only, 2 use), which
    /// the HUD's Change Party button reads; 2 where a save has none (the engine's default, DAOLib Savegame.h).
    #[serde(default = "picker_default")]
    pub picker_gui_status: i32,
    /// HoldPositions (16293) and RunInDriveMode (16294), None where the save lacks the field (`CCParty::Load`
    /// 0x00637D50 leaves the party's value then).
    #[serde(default)]
    pub hold_positions: Option<bool>,
    #[serde(default)]
    pub run_in_drive_mode: Option<bool>,
    /// The party's QuickbarLocked (16292) and AutoLevelDefault (16291), which `CCParty::Load` (0x00637D50) takes as
    /// true only for the byte 1, and only where the field is present.
    #[serde(default)]
    pub quickbar_locked: Option<bool>,
    #[serde(default)]
    pub auto_level_default: Option<bool>,
    /// The backpack's sort (SavegamePartyBackpackSort 16299: 0 by type, 1 by name, 2 newest first), 0 where absent.
    #[serde(default)]
    pub backpack_sort: i32,
    /// The quick bar's expansion (SavegameQbarExpansionValue 16310, the party's QuickbarExpandValue): the pixels its
    /// handle is dragged past the 14 slots, 0 where absent.
    #[serde(default)]
    pub quickbar_expand: f32,
    /// The stored items (SavegamePartyItemStorageList 16288, CCParty +0x434), by item id.
    #[serde(default)]
    pub stored_items: Vec<SavedStoredItem>,
    /// The ids of the items newly acquired (SavegamePartyNewItemList 16290: the backpack's and the plot items' with
    /// item +0x620 set, `CCParty::WriteToSave` 0x006343A0).
    #[serde(default)]
    pub new_items: Vec<u32>,
    pub plots: Vec<SavedPlot>,
    pub seen_lines: Vec<u32>,
    /// The journal's unread codex entries (SavegameJournalUnreadCodexList 16521, PLMR field 0x4089), as the plot
    /// manager writes them (0x0075CE00): wide strings, kept as the save has them.
    #[serde(default)]
    pub unread_codex: Vec<String>,
}

/// An item the party took from a member or from its backpack (`StoreFollowerInventory`, `StorePartyInventory`) and
/// where it goes back: a `PTIT` of 16288 (item 16284, owner 16285, slot 16286, weapon set 16287).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SavedStoredItem {
    pub item: u32,
    pub owner: u32,
    pub slot: u32,
    pub weapon_set: u32,
}

/// A journal entry (`QEST`).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SavedQuest {
    pub resref: String,
    pub parent: String,
    pub group: String,
    pub completed: bool,
    pub title: Option<u32>,
    pub text: Option<u32>,
    /// The Updated flag (changed since the player last looked); none in a JSON save from before it was kept.
    #[serde(default)]
    pub updated: Option<bool>,
    /// The tag of the area the quest sends the player to; none when the save has none.
    #[serde(default)]
    pub area: Option<String>,
    /// The quest's offer (`SavegameJournalOfferID` 16541, the entry's +0x180); none when the save has none.
    #[serde(default)]
    pub offer_id: Option<String>,
}

/// A world map's own saved state (`MAPO`, template 15): its tag, where the party is on it and the route being
/// travelled.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedWorldMapMap {
    /// `SavegameWorldmapMapTag` (16784).
    pub tag: String,
    /// `SavegameWorldmapMapPlayerLoc` (16785): the area string of the player's pin (the pin's +0x158, written by
    /// 0x007C639C), which the loader matches to the first pin of that area (0x007C5D60); "" for none.
    pub player: String,
    /// `SavegameWorldmapMapTravelPathBefore` (16796) and `...After` (16797): the route's points before a random
    /// encounter and after it (the map's +0xFC and +0x118), each point's x and y (16794, 16795).
    pub before: Vec<(f32, f32)>,
    pub after: Vec<(f32, f32)>,
}

/// No string id: core's `kNoStrref` (Savegame.h), what a TlkString with none reads and writes as.
pub(crate) const NO_STRREF: u32 = u32::MAX;

/// A group of the journal's PlotGroups as a save keeps it (16526 to 16529).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SavedJournalGroup {
    pub resref: String,
    /// The group's Priority (+0xD4, 0x4091).
    pub priority: u16,
    /// Whether it is open in the current list (+0xB4, 0x408F) and in the completed one (+0xC4, 0x4090).
    pub open_in_current: bool,
    pub open_in_completed: bool,
}

/// The module and its state (`MODU`).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedCampaign {
    pub id: u32,
    pub resource: String,
    /// SavegameCreatureTimeBeforeDecay (16499): the global time a corpse stays, in ms (core: 60000 where the save lacks
    /// it); none in Paragon's own saves, which keep none.
    #[serde(default)]
    pub creature_time_before_decay: Option<i32>,
    /// The module's variables.
    pub vars: Vec<Var>,
    /// Where the campaign starts, which a save's writing makes where the party is: the area's tag
    /// and its position and facing (the vector of a direction, not a quaternion).
    pub entry_area: String,
    pub entry_area_list: String,
    pub entry_position: [f32; 3],
    pub entry_orientation: [f32; 3],
    /// Group ids and the groups each is hostile to.
    pub groups: Vec<(i32, Vec<i32>)>,
    pub journal_active: Vec<SavedQuest>,
    pub journal_completed: Vec<SavedQuest>,
    /// The journal's third list (Journal +0x44, `SavegameJournalOrphans` 16522, 0x408A): parts `AddEntry` filed before
    /// their quest was in the journal. None in Paragon's saves from before it was kept.
    #[serde(default)]
    pub journal_bare: Vec<SavedQuest>,
    /// The plot actions (id, state, count, updated).
    pub plot_actions: Vec<[i32; 4]>,
    pub plot_actions_enabled: bool,
    /// The plot actions' current set (`SavegamePlotActionsCurrentSet`), 0 for none; the bar shows that set. None in a
    /// Paragon save from before the bar (d3300e0), whose `plot_actions_enabled` is only that build's default.
    #[serde(default)]
    pub plot_actions_set: Option<i32>,
    /// The world map's primary map, and where the party is on it.
    pub world_map: String,
    /// The world map's secondary map (`SavegameWorldmapSecondaryMap` 16782, read into `WorldMap` +0x78 by 0x00701250):
    /// the one the map's toggle swaps to, "" for none (and in a Paragon save from before it was kept).
    #[serde(default)]
    pub world_map_secondary: String,
    /// The world map's GUI status (0 no use, 1 read only, 2 use) and each pin's state by map tag and pin tag (the map
    /// pins: 1 not active, 2 active, 3 greyed out, 4 unlockable, 5 completed, 6 destroyed).
    #[serde(default)]
    pub world_map_gui: i32,
    #[serde(default)]
    pub world_map_pins: Vec<(String, String, i32)>,
    /// The pins whose "activated once" flag is set (field 16792, the engine's pin +0x1B8: DAOLib
    /// dev/script_commands/arrays.md, "A journey as the engine runs it"), by map tag and pin tag. `None` in a save of
    /// Paragon's older JSON, which kept no flag: the world takes a pin that is not "not active" as having been active.
    #[serde(default)]
    pub world_map_activated: Option<Vec<(String, String)>>,
    /// Each map's player pin and route (`MapObject`'s saver 0x007C61B0 and loader 0x007C7DD0: fields 16784, 16785,
    /// 16796, 16797). Empty in a save of Paragon's older JSON, which kept none.
    #[serde(default)]
    pub world_map_maps: Vec<SavedWorldMapMap>,
    /// The pins saved with their flash on (field 16789, 0x4195 == 1; `MapLocation::LoadFromSave` 0x007F7090), by map
    /// tag and pin tag. Empty in a save of Paragon's older JSON, which kept none.
    #[serde(default)]
    pub world_map_flashing: Vec<(String, String)>,
    /// The pins saved with a name of non-empty text (field 16798, 0x419E), by map tag and pin tag, with its string
    /// reference.
    #[serde(default)]
    pub world_map_pin_names: Vec<(String, String, u32)>,
    /// The pins saved with a non-zero `LastState` (field 16793, 0x4199, the pin's +0x98: read by
    /// `MapLocation::LoadFromSave` 0x007F7090 at 0x007F7198, written by `MapLocation::SaveToStruct` 0x007F6B60 at
    /// 0x007F6BF7), by map tag and pin tag, with the value. Empty in a save of Paragon's older JSON, which kept none.
    #[serde(default)]
    pub world_map_pin_last_states: Vec<(String, String, i32)>,
    /// The last pin clicked (`SavegameWorldmapLastPinClicked` 16791, read into `WorldMap` +0xB8 by 0x00701250).
    #[serde(default)]
    pub world_map_last_pin: u32,
    /// The journal's plot destinations (SavegameJournalPlotDestinationList 16513): each object tag the map points to,
    /// and the GUIDs of the plots naming it (16514, 16515).
    #[serde(default)]
    pub plot_destinations: Vec<(String, Vec<String>)>,
    /// The journal's PlotGroups (the GROU list, SavegameJournalGroupList 16525), each added on a load by
    /// `Journal::AddPlotGroup` (0x006F7290, 0x006F73B0).
    #[serde(default)]
    pub journal_groups: Vec<SavedJournalGroup>,
    /// The journal's conversations, the newest first (SavegameJournalConversationList 16516): each its lines in the
    /// order said, as [speaker's name strref (0 for the player's), line strref, reply (1 for the player's)] (16518 to
    /// 16520; `Journal::AddConversationLine` 0x006F25E0, `AddPlayerConversationLine` 0x006F26B0). The "story so far"
    /// the journal's screen shows.
    #[serde(default)]
    pub journal_conversations: Vec<Vec<[u32; 3]>>,
    /// The journal's active (marked) quest (SavegameJournal's own SavegameJournalResRef, 16510): its plot's resref, or
    /// "" for none (DAOLib dev/SAVES.md).
    #[serde(default)]
    pub journal_marked: String,
    /// The journal's story text (SavegameJournalStoryText 16511, 0x407F; Journal+0x1A4, `Journal::WriteToSave`
    /// 0x006ED770 and `ReadFromSave` 0x006F7290): its string id, none where the save has none (core's kNoStrref) or is
    /// a Paragon save from before it was kept.
    #[serde(default)]
    pub journal_story_text: Option<u32>,
    /// The barks the ambient dialogue manager had under way (`SavegameAmbientDialog*` 16530, 0x4093 to 0x4096;
    /// `CAmbientDialogManager::WriteToSave` 0x006FE900, `ReadFromSave` 0x006FED90): each its owner, its speaker, its
    /// conversation's resource and the strref of the line it is at. None in a Paragon save from before they were kept.
    #[serde(default)]
    pub ambient_dialogs: Vec<SavedBark>,
}

/// A bark of the campaign's ambient dialogue manager, as a save keeps it.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SavedBark {
    pub owner: u32,
    pub speaker: u32,
    pub conversation: String,
    pub line: u32,
}

/// A save's metadata (`.das.met`): what the load screen shows.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Meta {
    pub area: String,
    pub character: String,
    pub name: String,
    pub seconds_played: i32,
    pub level: i32,
    pub class: i32,
    pub gender: i32,
    pub race: i32,
    pub background: i32,
    /// The journal's story so far (SavegameMetaStoryText 16511), which the load screen shows beside the save; a write
    /// leaves the file's.
    #[serde(default)]
    pub story: String,
    /// The modules the save was made in (16809, "single player;") and their overrides (16810, "SP;"), which the hero
    /// import lists a hero by (`SaveLoadProxy::RefreshHeroes` 0x006CFB60); a write leaves the file's.
    #[serde(default)]
    pub modules: String,
    #[serde(default)]
    pub module_overrides: String,
}

/// A save: its campaign, the hero, the party, the plots and the areas it keeps, read whole (an original's by
/// paragon-data's `savegame`, over paragon-formats' reader) or made by Paragon's capture.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Save {
    /// The areas the save holds, each read whole.
    #[serde(default)]
    pub areas: Vec<SavedArea>,
    pub campaign: SavedCampaign,
    pub hero: SavedCreature,
    pub party: SavedParty,
    /// Whether the file had a PartyList (16003), which `GetPartyListStruct` (0x00642F60) answers no struct without: the
    /// hero import refuses such a save (`CreateHeroFromChargen` 0x0069DF70). A save of Paragon's own always has one.
    #[serde(default = "has_party_by_default")]
    pub has_party: bool,
    /// The seconds played (SavegamePlayerTimePlayed).
    pub seconds_played: i32,
    /// The build that wrote the save (SavegameVersion's BuildNumber 16770) and its SaveVersionInternal (16771), which a
    /// load checks (`SaveGame::IsSupportedVersion` 0x00645510: [`Save::supported`]); 0 for a save of Paragon's own.
    pub build: i32,
    #[serde(default)]
    pub save_version: i32,
    /// Whether a cheat was used (SavegameVersion's SavegameCheatUsed 16007 = 0x3E87): `SetCheatUsedFlag` (0x00643570)
    /// sets it on the game's save and nothing clears it, so a game loaded from a save that has it goes on having it. A
    /// save written before the field existed has none (the default), as an old save of the original does.
    #[serde(default)]
    pub cheat_used: bool,
    /// The player's area-map zoom and legend (PLYR's SavegamePlayerMapZoom 16295 and MapLegend 16296, `CCPlayer` +0x64
    /// and +0x74). A save written before they were kept has a new party's, 1.0 and false (`CreateParty` 0x0069D200),
    /// which is what the engine's load leaves where the fields are not there (0x0069DC53).
    #[serde(default = "new_party_map_zoom")]
    pub map_zoom: f32,
    #[serde(default)]
    pub map_legend: bool,
    /// The add-ins the save was made with (SavegameAddIns 16006), read from an original's file; Paragon's own keep
    /// none.
    #[serde(default)]
    pub add_ins: Vec<SavedAddIn>,
    /// The tags of the areas the save keeps.
    pub area_tags: Vec<String>,
    /// The world timer (SavegameWorldTimer): the day and the milliseconds into it.
    pub world_timer: (i32, i32),
    /// The effect counter (SavegameEffectStartingID): the id of the next effect made.
    pub next_effect_id: i32,
    /// The last id of the world database's group 0 (SavegameWorldDBLastID): where the game numbered the
    /// objects it made, so the next is one more.
    pub last_object_id: u32,
    /// Every id pool the save holds (SavegameWorldDatabase 16500, a WDBE each): the pool's number and its last id, in
    /// file order. Read from an original's file; a Paragon save from before they were kept has none, and its
    /// `last_object_id` stands for pool 0.
    #[serde(default)]
    pub id_pools: Vec<(u32, u32)>,
    /// The AI master's queue: the events still to come, by the world timer.
    #[serde(default)]
    pub events: Vec<SavedEvent>,
}

/// MapZoom's value in a new party (`CreateParty` 0x0069D200, `push 0x3f800000` to the attribute's Set).
fn new_party_map_zoom() -> f32 {
    1.0
}

fn has_party_by_default() -> bool {
    true
}

/// An add-in a save was made with (core's `AddIn`): its uid and its name in each of the ten languages, in core's
/// `AddInLanguage` order (English, French, Italian, German, Spanish, Polish, Russian, Pseudo, Czech, Hungarian).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SavedAddIn {
    pub uid: String,
    pub names: Vec<String>,
}

impl Save {
    /// A save made of its parts, with no file behind it (Paragon's own saves: Paragon's `capture.rs`).
    pub fn from_parts(
        campaign: SavedCampaign,
        hero: SavedCreature,
        party: SavedParty,
        areas: Vec<SavedArea>,
        area_tags: Vec<String>,
        seconds_played: i32,
        last_object_id: u32,
    ) -> Self {
        Self {
            areas,
            campaign,
            hero,
            party,
            has_party: true,
            seconds_played,
            build: 0,
            save_version: 0,
            cheat_used: false,
            map_zoom: new_party_map_zoom(),
            map_legend: false,
            add_ins: Vec::new(),
            area_tags,
            world_timer: (0, 0),
            events: Vec::new(),
            next_effect_id: 0,
            last_object_id,
            id_pools: Vec::new(),
        }
    }

    /// Whether the engine's load takes the save (`SaveGame::Read` 0x00645650 asks `SaveGame::IsSupportedVersion`
    /// 0x00645510, DAOLib dev/SAVES.md, "What a load refuses"): its SaveVersionInternal at 0 or more and its
    /// BuildNumber at 8183 or more (the byte at 0xC347A8 that would waive the build's test is never set).
    pub fn supported(&self) -> bool {
        const FIRST_BUILD: i32 = 8183;
        self.save_version >= 0 && self.build >= FIRST_BUILD
    }

    /// The area the save keeps under a tag (the case not minded, as `CSAreaList::FindArea` 0x006FA910 finds it); none
    /// if it keeps none, or keeps one whose ObjectID is -1, which the engine ignores whole (`CCArea::Load` 0x0068B1B0
    /// passes no struct then, and the area is built from its .are alone).
    pub fn area(&self, tag: &str) -> Option<SavedArea> {
        self.areas
            .iter()
            .find(|a| a.tag.eq_ignore_ascii_case(tag))
            .filter(|a| a.used())
            .cloned()
    }
}

/// A character's saves under the profile (`<documents>\BioWare\Dragon Age\Characters\<name>\Saves\<slot>`):
/// the slot's folder for a character and a slot name such as `Slot_4` or `AutoSave_1`.
pub fn slot_folder(characters: &Path, character: &str, slot: &str) -> std::path::PathBuf {
    characters.join(character).join("Saves").join(slot)
}

/// The `.das` of a slot's folder (its name is the save's, `savegame` for an autosave), as `SaveGame::FindSave`
/// (0x00645E00) takes it: `FindFiles` (0x00645EEC) lists the `*.das` entries sorted by `DirectoryEntry::operator<`
/// (name without regard to case, then size, then time), and the front alone is tested: none where it is a folder or
/// empty.
pub fn slot_file(folder: &Path) -> Option<std::path::PathBuf> {
    let mut entries: Vec<_> = std::fs::read_dir(folder)
        .ok()?
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("das")))
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            let key = (
                e.file_name().to_string_lossy().to_lowercase(),
                m.len(),
                m.modified().ok(),
            );
            Some((key, m, e.path()))
        })
        .collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    let (_, m, path) = entries.into_iter().next()?;
    (m.is_file() && m.len() > 0).then_some(path)
}

/// The folder the profile keeps its characters in, `Characters` of [`crate::profile_folder`]; none where it does not
/// exist.
pub fn characters_dir() -> Option<std::path::PathBuf> {
    crate::profile_folder()
        .map(|r| r.join("Characters"))
        .filter(|r| r.is_dir())
}

/// The `.das` of a saved game named `<character>/<slot>` (`Hero/Slot_4`, `Hero/AutoSave_1`) in the profile.
///
/// A name with `own:` before it (`own:Hero/Slot_4`) is one of Paragon's own saves, in [`own_characters_dir`]; any other
/// is the profile's.
pub fn find_save(name: &str) -> Option<std::path::PathBuf> {
    let (own, name) = match name.strip_prefix("own:") {
        Some(rest) => (true, rest),
        None => (false, name),
    };
    let (character, slot) = name.split_once(['/', '\\'])?;
    let dir = if own {
        Some(own_characters_dir())
    } else {
        characters_dir()
    }?;
    slot_file(&slot_folder(&dir, character, slot))
}

/// The folder Paragon keeps its own saves in: PARAGON_SAVES, else `%LOCALAPPDATA%\Paragon\saves`.
pub fn own_saves_dir() -> std::path::PathBuf {
    if let Some(dir) = std::env::var_os("PARAGON_SAVES") {
        return dir.into();
    }
    std::env::var_os("LOCALAPPDATA")
        .map_or_else(std::env::temp_dir, std::path::PathBuf::from)
        .join("Paragon")
        .join("saves")
}

/// Where Paragon's own saves of the original's format are kept, laid out as a profile's characters are
/// (`<character>/Saves/<Slot_n | AutoSave_n | QuickSave_1>/<name>.das`): `Characters` in [`own_saves_dir`]. Never the
/// profile's, which Paragon writes only where a test or the player asks.
pub fn own_characters_dir() -> std::path::PathBuf {
    own_saves_dir().join("Characters")
}

#[cfg(test)]
mod quest_tests {
    use super::SavedQuest;

    #[test]
    fn a_json_quest_without_the_flag_and_tag_loads() {
        let old = r#"{"resref":"q","parent":"p","group":"g","completed":false,"title":1,"text":null}"#;
        let q: SavedQuest = serde_json::from_str(old).unwrap();
        assert_eq!((q.updated, q.area), (None, None));
    }

    #[test]
    fn the_flag_and_tag_round_trip() {
        let q = SavedQuest {
            resref: "q".into(),
            updated: Some(true),
            area: Some("den200ar_alienage".into()),
            ..Default::default()
        };
        let back: SavedQuest = serde_json::from_str(&serde_json::to_string(&q).unwrap()).unwrap();
        assert_eq!(back, q);
    }
}

#[cfg(test)]
mod area_tests {
    use super::SavedArea;

    /// `CCArea::Load` (0x0068B1B0) leaves the area's struct only for an ObjectID of -1; core now reads an absent
    /// ObjectID as 0 (the engine's default, 0x0068B347), so such a struct is taken.
    #[test]
    fn a_saved_area_is_taken_unless_its_id_is_minus_one() {
        let area = |id| SavedArea {
            id,
            ..Default::default()
        };
        assert!(area(0).used());
        assert!(!area(u32::MAX).used());
    }
}

#[cfg(test)]
mod slot_folder_tests {
    use super::slot_folder;
    use std::path::Path;

    /// `SaveGame::SlotFolder` (0x00643DD0): `<characters>\<hero>\Saves\<slot>` (the format at 0x00B0684C).
    #[test]
    fn slot_folder_0x00643dd0_is_under_the_heros_saves() {
        let folder = slot_folder(Path::new("chars"), "Hero", "Slot_4");
        assert_eq!(folder, Path::new("chars").join("Hero").join("Saves").join("Slot_4"));
    }

    /// 0x00643DD0: the hero's folder name and the slot's go in as they are (`%ls`), nothing added or changed.
    #[test]
    fn slot_folder_0x00643dd0_keeps_the_names_as_given() {
        let folder = slot_folder(Path::new("chars"), "Ana Maria2", "AutoSave_1");
        let names: Vec<String> = folder.iter().map(|c| c.to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["chars", "Ana Maria2", "Saves", "AutoSave_1"]);
    }
}

#[cfg(test)]
mod supported_tests {
    use super::Save;

    fn save(build: i32, save_version: i32) -> Save {
        let mut save = Save::from_parts(
            Default::default(),
            Default::default(),
            Default::default(),
            Vec::new(),
            Vec::new(),
            0,
            0,
        );
        save.build = build;
        save.save_version = save_version;
        save
    }

    /// `SaveGame::IsSupportedVersion` (0x00645510): a SaveVersionInternal of 0 or more (`SETGE` at 0x00645610) with a
    /// BuildNumber of 8183 or more (0x0064561C) is a save the load takes.
    #[test]
    fn is_supported_version_0x00645510_takes_a_good_version_and_a_new_build() {
        assert!(save(8183, 0).supported());
        assert!(save(9000, 3).supported());
    }

    /// 0x00645605 to 0x00645610: a negative SaveVersionInternal is refused, -1 (an absent field's default, 0x006455B2)
    /// as any other, however new the build.
    #[test]
    fn is_supported_version_0x00645510_refuses_a_negative_version() {
        assert!(!save(9000, -1).supported(), "an absent SaveVersionInternal reads as -1");
        assert!(!save(9000, -5).supported());
    }

    /// 0x0064561C to 0x00645624: a BuildNumber below 8183 is refused with a good version, -1 (an absent field's
    /// default, 0x00645583) too.
    #[test]
    fn is_supported_version_0x00645510_refuses_an_old_build() {
        assert!(!save(8000, 3).supported());
        assert!(!save(-1, 3).supported(), "an absent BuildNumber reads as -1");
    }

    /// `JGE` at 0x00645622: 8183 itself passes the build's test, 8182 does not.
    #[test]
    fn is_supported_version_0x00645510_takes_build_8183_and_not_8182() {
        assert!(save(8183, 1).supported());
        assert!(!save(8182, 1).supported());
    }
}
