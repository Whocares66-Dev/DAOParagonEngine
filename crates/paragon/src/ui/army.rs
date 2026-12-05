//! The plot-action bar (#282): the game's armycontrol.gfx (the HUD scene `ArmyControl`, 0x1C, layer 1), five buttons that
//! show the plot actions of the current set: the Fade's shapeshift forms (plotactiondefines set 2, ids 9 to 12) and the
//! Landsmeet's army actions.
//!
//! What was taken from where:
//! - The data the movie reads is the engine's ArmyControl object (constructor 0x006FD5C2, registered by name): `Armies`
//!   (its list of ArmyInfo, whose constructor reads ArmyId, State, Health (default -1), Updated, CooldownTime and
//!   CooldownPercent), `Enabled` (true until a script says otherwise), `ActionSet` and `NewActionSet`. The movie
//!   (FFDec export) picks its frame from `ActionSet` (1 or 10 army, 2 or 11 shapeshift, else hidden), and reads each
//!   button's icon, name and description from plotactiondefines by `ArmyId`.
//! - Which actions are in the five slots, and in what order: `ScriptBackend::ForScript_SetPlotActionSet` 0x006FDB40 and
//!   `ForScript_SetPlotActionState` 0x006FD150, kept by the script world's `PlotActions` (`set_set`, `set_state`). A saved
//!   game's load (0x006FDCF0, `army_control_read_from_save`) calls SetPlotActionSet with the saved set.
//! - `Health` is the action's count (ArmyInfo +0x7C, which SetPlotActionCount writes), -1 unless a script sets it, so the
//!   movie shows no counter. `CooldownTime` and `CooldownPercent` are what the action's cooldown has left
//!   (SetPlotActionCooldown, 0x006FCF40: +0xA0 and +0xB0, counted down by UpdateCooldowns 0x006FC7B0), 0 with none.
//! - The click: the movie sends `ArmyControl.UsePlotAction <slot>`; `ArmyControl::HandleMessage_UsePlotActionMessage`
//!   0x006FC480 takes the shown list's entry at the slot, and if it holds an action delivers event 68 (0x44) with int0 =
//!   the action's id to the area at once (`AIMaster::DeliverNow`). The target is the area of the controlled creature
//!   (`GetControlledCreature` 0x005D5CC0 gives the controlled creature, whose area, creature+0x254, is the delivery's receiver, 0x006FC480); the event's creator is the controlled creature and its target is left invalid (0x006FC535).
//! - The movie clears `NewActionSet` (after its intro) and an action's `Updated` (a rollover) by writing them; the writes
//!   are taken back into the script world by core's `take_movie_writes`, and the view is core's `ArmyView::of`.

use crate::scripting::rules;
use crate::ui::gui::SharedTree;
use bevy::prelude::*;

use paragon_core::gui::panels::army::{ArmyView, take_movie_writes};

/// The bar's data from the script world each frame: the action table read where it is not yet, the movie's writes
/// taken back, the view for the tokens.
pub(crate) fn sync(tree: Res<SharedTree>, mut state: rules::StateMut, install: Res<crate::world::level::Install>) {
    // The state is borrowed to write only for a load or a movie's write: a frame with neither leaves it unchanged.
    if state.plot_actions.table.is_empty() {
        let data = crate::scripting::install_data::InstallData::new(&install.0, None);
        state.plot_actions.load_army_infos_from_gda(&data);
    }
    let mut t = tree.0.lock().unwrap();
    // What the movie wrote: NewActionSet once its intro has played, an action's Updated at a rollover.
    if take_movie_writes(&mut t, &mut state.bypass_change_detection().plot_actions) {
        state.set_changed();
    }
    let view = ArmyView::of(&state.plot_actions);
    if t.army.as_ref() != Some(&view) {
        t.army = Some(view);
    }
}

/// `ArmyControl.UsePlotAction <slot>` (0x006FC480): event 68 with the slot's action id, to the area. True where it was one.
pub fn message(
    message: &str,
    world: &mut paragon_core::world::World,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: &crate::conversation::dialogue::talks::Talks,
) -> bool {
    let Some(args) = message.strip_prefix("ArmyControl.UsePlotAction") else {
        return false;
    };
    let slot = args.trim().parse::<usize>().ok();
    let Some((area, e)) = slot
        .and_then(|s| paragon_core::world::objects::plot_actions::handle_message_use_plot_action_message(&*world, s))
    else {
        return true;
    };
    let id = e.data.ints()[0];
    info!("gui: plot action {id} (slot {slot:?}) used");
    if let Err(err) = crate::scripting::event_now_with(world, install, cache, Some(talks), area, e, None) {
        warn!("gui: plot action {id}: {err}");
    }
    true
}
