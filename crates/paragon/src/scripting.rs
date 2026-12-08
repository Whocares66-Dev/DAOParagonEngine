//! The game's behaviour, Paragon's side (dev/plan.md, workstreams 4 to 6): the script world
//! (`paragon-core`'s `World`), the app's own Bevy world with its objects as entities, its events dispatched each
//! frame, and each creature's current command carried out on its entity: an animation played
//! from its clips for its length and loops, a wait waited. A command Paragon cannot carry out yet
//! ends at once as failed (`COMMAND_FAILED`), so a queue never stalls on it.
//!
//! The scripts are the install's, decoded by core (DAOLib #166); while the script functions they
//! call are being filled in (#11), the ambient stand-in (`creature/ambient.rs`) gives the commands the
//! ambient system would.

pub(crate) mod abilities;
pub(crate) mod ambient;
pub(crate) mod approach;
pub(crate) mod attack;
pub(crate) mod body_overlay;
pub(crate) mod chargen;
pub(crate) mod commands;
pub(crate) mod death;
pub(crate) mod install_data;
pub(crate) mod objects;
pub(crate) mod performer;
pub(crate) mod plots;
pub(crate) mod route;
pub(crate) mod rules;
pub(crate) mod scene_model;
pub(crate) mod world_pass;
// The remote control's paragon/use_item and paragon/levelup call these (the interface will too).
#[cfg_attr(not(feature = "remote"), allow(dead_code))]
pub mod spending;

mod campaign;
mod client_options;
mod clocks;
mod dispatch;
mod idle_countdown;
mod plugin;
mod trace;

pub use campaign::{hero_template_script, lay_template_looks, module_file_opens, world_of_campaign};
pub use dispatch::{ScriptCache, event_now, event_now_with};
pub use objects::{Draws, ObjectDrawings};
pub use plugin::ScriptPlugin;
pub use trace::ScriptTrace;

pub(crate) use clocks::creature_clock;
use dispatch::InstallScripts;
#[cfg(feature = "remote")]
pub(crate) use dispatch::queue_player_order;
pub(crate) use dispatch::{InstallHost, exit_area, run_now_in, with_world_functions};
pub(crate) use plugin::ShowActiveSet;
pub(crate) use trace::{log_slice, script_trace, trace_ran};

/// The single player campaign's module name: the one module Paragon's module load makes ([`world_of_campaign`]).
pub const SINGLE_PLAYER_MODULE: &str = "single player";
