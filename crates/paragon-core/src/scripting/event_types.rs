//! The events the engine raises to scripts, each declared once: its type number, what each of its slots carries, and
//! one constructor for each place in the exe that raises it.
//!
//! An event is the exe's `CScriptEvent` (0x0069BAC0): a type, a creator, a target, and as its base a `CDataArrays`
//! ([`crate::game::data_arrays::DataArrays`]) whose lists a raise site fills by index and a script reads back by the
//! same index (`GetEventInteger` 0x00650740, `GetEventObject` 0x00650990). An event is not a struct a type, because a
//! script may change any slot of an event it was handed and send it on (`SetEventInteger`, then `SignalEvent`,
//! `DelayEvent` or `HandleEvent`), and a queued event is saved as its lists (`CScriptEvent::WriteToSave` 0x0069BF70);
//! so the lists are the event, and the typing is at its making, in a constructor's parameters and in the slots' names
//! its readers use (`event.data.get(attack_impact::RESULT)`).
//!
//! A module a type (or one for the few types one exe function raises with one layout), named as script.ldf names the
//! type without its `EVENT_TYPE_` prefix. Each holds:
//! - `KIND`, the type's number (the layouts hold one a type);
//! - its slots, one `const` each, named for what the raise site puts there, the doc giving the setter's address; a
//!   type's slots are one list whatever raises it, and where one index carries two things for two raisers it has two
//!   names, each raiser's;
//! - one constructor a raise site, named for who raises it, its doc the exe's raise site: the function, its address,
//!   and what it leaves unset. Its body is that site's setters in the exe's order; a constructor whose order is the
//!   existing code's, not yet read, says so in its doc.
//!
//! No rule is here: whether an event is raised, with which values, to whom and when stays at the raise site. Delivery
//! is `crate::scripting::delivery`'s and the world's queue's.

pub mod ability_acquired;
pub mod ability_cast_impact;
pub mod ability_cast_start;
pub mod ambient_continue;
pub mod apply_effect;
pub mod area_load;
pub mod attack_impact;
pub mod char_record_opened;
pub mod codex_updated;
pub mod command_complete;
pub mod command_pending;
pub mod craft_item;
pub mod creature_enters_dialogue;
pub mod death;
pub mod dialogue;
pub mod enter;
pub mod equip;
pub mod gift_item;
pub mod gui_opened;
pub mod heartbeat;
pub mod heartbeat2;
pub mod import_hero;
pub mod inventory_added;
pub mod inventory_full;
pub mod inventory_removed;
pub mod item_onhit;
pub mod item_ontest_usable;
pub mod load_tactics_preset;
pub mod mana_stam_depleted;
pub mod module_event;
pub mod module_load;
pub mod module_presave;
pub mod multi_move_reached;
pub mod on_select;
pub mod options_changed;
pub mod order_received;
pub mod party_money_changed;
pub mod perception;
pub mod placeable_collision;
pub mod placeable_onclick;
pub mod plain;
pub mod player_command_added;
pub mod plot_action;
pub mod plot_completed;
pub mod plot_flag;
pub mod popup_result;
pub mod process_with_event;
pub mod projectile_launched;
pub mod region;
pub mod remove_effect;
pub mod roam_dist_exceeded;
pub mod script_target;
pub mod spawn;
pub mod training;
pub mod trap_triggered;
pub mod unequip;
pub mod use_object;
pub mod world_map;
