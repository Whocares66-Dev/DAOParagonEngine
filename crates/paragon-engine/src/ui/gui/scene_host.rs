//! The host's side of the scenes' and screens' rules: the HUD's set on a mode change, the scenes' events, the
//! book, the pause of a full-screen screen, the front end and character creation's mode.

mod front_end;
mod mode;
mod scenes;
#[cfg(test)]
mod tests;

use crate::conversation::dialogue::talks::Talks;
use crate::ui::gui::chargen_messages::CharGenState;
use crate::world::level::Install;
use bevy::prelude::*;
use paragon_core::game::party::PartyData;
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::gui::Interface;
use paragon_core::world::state::object_table::Objects;

pub(super) use front_end::{chargen_left, front_end};
pub(crate) use mode::main_menu_on_show;
pub(super) use mode::{explore_select_default, hud_on_mode_change, screen_pause};
pub(super) use scenes::{book_blur, book_message, book_scene, quit_asked, saving_scene, scene_events, screens};

/// `QuickSave`'s `SaveGameMessage -1 2` (F5), which only the explore mode's group lets through
/// (`Input::RegisterInputMessages` 0x006DC900: the explore group and the training tutorial's, not combat's), asked
/// with no screen or message box up (`screen_keys`), for the save, which needs the whole world.
#[derive(Resource, Default)]
pub struct QuickSaveKey(pub(super) bool);

#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct FrontEndState<'w, 's> {
    object_table: Option<Res<'w, Objects>>,
    objects: Query<'w, 's, &'static paragon_core::world::state::object::Object>,
    install: Option<Res<'w, Install>>,
    talks: Option<Res<'w, Talks>>,
    mode: Option<ResMut<'w, GameModeController>>,
    interface: Option<ResMut<'w, Interface>>,
    party: Option<Res<'w, PartyData>>,
    chargen: Option<ResMut<'w, CharGenState>>,
    hero_morphs: Option<ResMut<'w, crate::creature::character::HeroMorphs>>,
    events: Option<Res<'w, paragon_core::world::resources::EventQueue>>,
    lists: Option<Res<'w, paragon_core::world::area_list::ModuleLists>>,
    shown_area: Option<Res<'w, crate::world::level::ShownArea>>,
    active_module: Option<Res<'w, paragon_core::world::ActiveModule>>,
}

/// What the screens asked of the GUI mode, and whether that mode has entered since the request.
#[derive(Default)]
pub(super) struct GuiModeFollow {
    asked: bool,
    entered: bool,
    over_death: bool,
}
