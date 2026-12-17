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

impl ModuleLoaded {
    /// Save restoration already sent MODULE_LOAD and ran MODULE_GETCHARSTAGE before it read the party
    /// (`CCModule::Load` 0x00605430). The first area must not run the module scripts again.
    pub(crate) const RESTORED: Self = Self {
        sent: true,
        held: false,
    };
}

/// Supply the installed script machine to [`paragon_core::world::area::send_module_events`].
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
    paragon_core::world::area::send_module_events(world, from_save, |world, module, stage| {
        crate::scripting::with_world_functions(world, install, cache, talks, |f| {
            f.run_event_script(module, stage); // CALL 0x005FEB00 at 0x0060576E
        });
    });
}
