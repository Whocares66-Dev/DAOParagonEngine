//! The module's load events, sent once on the arrival in its first area.

use bevy::prelude::*;

/// Whether the module's own load events (MODULE_LOAD, MODULE_START) have been sent: once, with
/// the first area; an area entered later sends only its own.
#[derive(Resource, Default)]
pub struct ModuleLoaded {
    pub sent: bool,
    /// The start menu is up and no module is loaded yet (the engine's pregame mode): the events wait for New Game's
    /// `LoadModule` (gui.rs), which sends them with [`send_module_events`].
    pub held: bool,
}

/// The module's load, as `CCModule::Load` (0x00605430) raises it: MODULE_LOAD (20) and, for a new game, MODULE_START
/// (19), queued to the module ([`paragon_core::world::area::send_module_events`]), then MODULE_GETCHARSTAGE (63) run at
/// once on the module's script, as `RunEventScripts` (0x005FEB00) does it; a stage area it left empty takes the
/// defaults ([`paragon_core::world::area::default_char_stage_names`]).
pub fn send_module_events(
    world: &mut paragon_core::world::World,
    from_save: bool,
    install: &paragon_assets::Index,
    cache: &crate::scripting::ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
) {
    // Step 8 (`GameModeLoading::UpdateGameLoad` 0x006C7B7C): a new game sets male gender before `CCModule::Load`;
    // a save load set the saved hero's gender in `world_from_save_running` before reading module state.
    if !from_save && let Some(talks) = talks {
        talks.set_gender(false);
    }
    let stage = paragon_core::world::area::send_module_events(world, from_save);
    let module = world.module();
    crate::scripting::with_world_functions(world, install, cache, talks, |f| {
        f.run_event_script(module, stage); // CALL 0x005FEB00 at 0x0060576E
    });
    paragon_core::world::area::default_char_stage_names(world); // 0x006057DF
}
