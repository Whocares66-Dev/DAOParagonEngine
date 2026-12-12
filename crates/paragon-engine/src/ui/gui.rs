//! The game's own interface, played (issue #19, the Ruffle experiment): the install's Flash movies drawn over the
//! frame, with the engine's side of them. Built with the `gui` feature; `PARAGON_GUI=<movie>[,<movie>...]` plays those
//! (`mainmenu`, `quickbar`, `conversation`, ...), `hud` the quickbar, the portraits and the minimap, which then take
//! the place of the placeholder in hud.rs.
//!
//! A movie is Scaleform's `.gfx` (Flash 8, ActionScript 2) made a plain SWF (paragon-gui's `gfx`: its pictures cut from
//! the install's atlases) and played by Ruffle on Bevy's own GPU device. On the vanilla path the movies are drawn in
//! turn over the game's frame, after its effects and grade, as the engine draws them into its back buffer (#179,
//! paragon-gui's layers.rs), so their blend modes act on the scene; else each into a texture of Ruffle's, which a
//! render-world system copies into the image a UI node shows. The window's pointer is the movie's, in pixels, and the
//! movie is given the window's size (NoScale, centred, as the engine does: `Stage.width` is the window's).
//!
//! The engine's side: the movie's `fscommand`s and `ExternalInterface` calls read the data tree (gui::tree.rs: the
//! party, the quickbar), and the token observers it queues are served every frame as the engine serves them
//! (`Gui::pump_tokens`), so the bars, the names and the slots show live values. `img://` pictures are served from the
//! install's atlases and textures, the game's missing-texture picture for a name not found.

use crate::ui::gui::chargen_messages::{CharGenState, appearance_head};
use crate::ui::gui::dispatch::actions;
use crate::ui::gui::drive_movies::drive;
use crate::ui::gui::frame::{
    copy_frames, extract_layers, finish_layers, interface_over_frame, over_frame, share_device, sync_blank_frame,
};
use crate::ui::gui::lend::Lend;
use crate::ui::gui::movies::{MovieNames, Movies, convert_ahead, spawn_nodes, sync_mod_movies};
use crate::ui::gui::remote_hooks::{GuiInput, release_remote_pointer};
use crate::ui::gui::scene_host::{
    QuickSaveKey, book_blur, book_scene, chargen_left, explore_select_default, front_end, hud_on_mode_change,
    quit_asked, saving_scene, scene_events, screen_pause, screens,
};
use crate::ui::gui::screen_messages::{
    TalkAsked, levelup_chains, portrait_talk, screen_keys, script_screen_asks, talk_to,
};
use crate::ui::gui::tree_refresh::{
    SelectionChanged, announce_selection_change, quickbars_update, refresh_tree, refreshed, write_back_newly_acquired,
};
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::core_pipeline::upscaling::upscaling;
use bevy::prelude::*;
use bevy::render::{ExtractSchedule, Render, RenderApp, RenderSystems};
use paragon_core::gui::pointer;
use paragon_gui::layers::Layers;
use paragon_gui::player::Device;
use std::sync::{Arc, Mutex};

pub(crate) mod chargen_messages;
pub(crate) mod dispatch;
mod drive_movies;
pub(crate) mod frame;
mod hook;
mod item_views;
mod lend;
mod movies;
pub(crate) mod remote_hooks;
mod scene_host;
pub(crate) mod screen_messages;
mod tree_refresh;

/// What the render world and the main world share.
#[derive(Resource, Clone, Default)]
pub(crate) struct Shared(Arc<SharedInner>);

#[derive(Default)]
struct SharedInner {
    /// Bevy's GPU, taken from the render world once it exists.
    device: Mutex<Option<Device>>,
    /// Each movie's frame (Ruffle's texture) and the image it is copied to, when the movies are not drawn over the
    /// frame.
    frames: Mutex<Vec<Option<(paragon_gui::player::wgpu::Texture, AssetId<Image>)>>>,
    /// The movies drawn over the game's frame (#179).
    layers: Layers,
}

/// Whether the movies are drawn over the frame (the vanilla path, #179): the movies' own nodes then show nothing.
#[derive(Resource, Default)]
pub(crate) struct InterfaceFrame {
    pub(crate) on: bool,
}

/// What the movies asked the engine for that nothing answers, kept for the log and the remote control.
#[derive(Resource, Default)]
pub struct GuiCalls(pub Arc<Mutex<Vec<String>>>);

/// The messages the movies send the engine (`SendMessage GameModeController.PerformAbility ...`) that no one answered
/// as they were sent, taken by `actions`.
#[derive(Resource, Default, Clone)]
struct Messages(Arc<Mutex<Vec<String>>>);

pub(crate) use movies::MovieCache;
/// The data tree, shared with the movies' hooks and exposed directly to Bevy mods.
pub use paragon_plugin::gui::SharedTree;

pub struct GuiPlugin(pub Vec<String>);

/// The data tree's refresh, [`refresh_tree`] piped to [`refreshed`]: a piped system is named by a set, as a system with
/// an input or an output is no set of its own.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
struct TreeRefreshSet;

/// Whether the app has what a script call needs: the rules' world, the install, the scripts read so far and the talk
/// tables (the interface's systems that make one ran only with all four).
fn scripts_ready(world: &World) -> bool {
    crate::scripting::rules::has_rules(world)
        && world.contains_resource::<crate::world::level::Install>()
        && world.contains_resource::<crate::scripting::ScriptCache>()
        && world.contains_resource::<crate::conversation::dialogue::talks::Talks>()
}

/// The interface's hooks on the game mode's enters and leaves (crate::modes), run at the switch in its frame.
pub(crate) fn add_mode_hooks(app: &mut App) {
    app.add_systems(OnEnter(crate::modes::ExploreOrCombat), explore_select_default)
        .add_systems(OnExit(paragon_core::gui::GameMode::CharGen), chargen_left)
        .add_systems(
            OnEnter(paragon_core::gui::GameMode::PartyPicker),
            crate::ui::party::open,
        );
}

impl Plugin for GuiPlugin {
    fn build(&self, app: &mut App) {
        add_mode_hooks(app);
        // The movies in the manager's set's order, by their scenes' layers: drawn and hit in that order.
        let mut names = self.0.clone();
        pointer::in_layer_order(&mut names);
        let shared = Shared::default();
        shared.0.frames.lock().unwrap().resize(names.len(), None);
        let movie_cache = MovieCache::default();
        if let Some(install) = app.world().get_resource::<crate::world::level::Install>() {
            convert_ahead(movie_cache.clone(), install.0.clone(), names.clone());
        }
        crate::ui::approval::add_notices(app);
        if !app.world().contains_resource::<paragon_plugin::gui::UiScale>() {
            let scale = crate::settings::Settings::in_world(app.world())
                .gui
                .scale
                .unwrap_or_default();
            app.insert_resource(scale);
        }
        app.init_non_send::<Movies>()
            .init_non_send::<Lend>()
            .insert_resource(shared.clone())
            .insert_resource(movie_cache)
            .init_resource::<crate::creature::character::HeroMorphs>()
            .insert_resource(MovieNames(names.clone()))
            .init_resource::<GuiCalls>()
            .add_message::<SelectionChanged>()
            .init_resource::<Messages>()
            .init_resource::<QuickSaveKey>()
            .init_resource::<crate::audio::gamesound::InterfaceSounds>()
            .init_resource::<GuiInput>()
            .init_resource::<SharedTree>()
            .init_resource::<paragon_core::gui::panels::item_list::NewlyAcquiredShown>()
            // drive's Shares and the movies' names read the portraits' registry whatever movies are played; the
            // portrait plugin, added only with the portraits movie, fills them (PARAGON_GUI=mainmenu alone panicked).
            .init_resource::<crate::ui::portrait::Registered>()
            .init_resource::<crate::ui::portrait::PortraitNames>()
            // `OnlineFeatures::Initialize` (0x0048AA40): refresh installed add-ins and local offers.
            .add_systems(
                Startup,
                (
                    spawn_nodes,
                    crate::ui::content::start,
                    crate::ui::ui_scale::register_options,
                ),
            )
            // Before every reader of the pointer: the GUI's frame and the world's (controls.rs `Pick`), after Bevy's
            // input systems update window cursor positions for the frame.
            .add_systems(
                PreUpdate,
                release_remote_pointer
                    .after(bevy::input::InputSystems)
                    .before(crate::input::controls::Pick),
            )
            // The mode switch's HUD is made in the frame of the switch, before the movies advance: the engine's mode
            // enter hides it as the switch is made (CloseHud 0x00606CF0, HideHud 0x00606D50). A conversation's opening
            // lines run before the switch (GameModeDialog::AcceptData 0x0068FDA0 calls Conversation::Start first), and
            // an alert they raise must find the notifications already down, as it does in the engine, where no frame is
            // drawn between.
            .add_systems(
                Update,
                hud_on_mode_change
                    .in_set(crate::frame::InterfacePhase::Views)
                    .in_set(crate::frame::InterfaceUpdateSet)
                    .after(crate::conversation::dialogue::DialogueSystems)
                    .before(crate::ui::approval::refresh),
            )
            .add_systems(
                Update,
                (
                    crate::ui::ui_scale::sync_ui_scale,
                    crate::ui::scenes::hooks,
                    crate::ui::approval::refresh,
                    crate::ui::tutorials::refresh,
                    quickbars_update,
                    announce_selection_change,
                )
                    .chain()
                    .in_set(crate::frame::InterfacePhase::Views)
                    .in_set(crate::frame::InterfaceUpdateSet),
            )
            .add_systems(
                Update,
                refresh_tree
                    .pipe(refreshed)
                    .in_set(TreeRefreshSet)
                    .in_set(crate::frame::InterfacePhase::TreeRefresh)
                    .in_set(crate::frame::InterfaceUpdateSet)
                    .after(super::loadscreen::LoadScreenUpdate),
            )
            .add_systems(
                Update,
                (
                    write_back_newly_acquired,
                    sync_mod_movies,
                    over_frame,
                    // `UpdateGUI` (0x0052A470, F5) is after the world pass and the mode's update (F3).
                    drive
                        .after(crate::frame::ModeUpdateSet)
                        .after(crate::ui::floaty::FloatyUpdate),
                )
                    .chain()
                    .in_set(crate::frame::InterfacePhase::Present)
                    .in_set(crate::frame::InterfaceUpdateSet),
            )
            .init_resource::<TalkAsked>()
            .init_resource::<CharGenState>()
            .init_resource::<crate::ui::death::DeathScreenUp>()
            .init_resource::<crate::ui::stage::Stage>()
            .init_resource::<crate::ui::saves::SaveJob>()
            .add_systems(
                Update,
                (
                    crate::ui::journal::journal_view,
                    crate::ui::requirements::ask_item_property_conditions.run_if(|tree: Res<SharedTree>| {
                        let t = tree.lock();
                        t.any_screen() || t.container.is_some() || !t.item_conditions.is_empty()
                    }),
                    crate::ui::map::map_view
                        .pipe(crate::ui::map::world_map_view)
                        .after(super::loadscreen::LoadScreenUpdate),
                    crate::ui::map::script_open,
                    crate::ui::map::label_keys,
                    crate::ui::options_menu::alt_enter,
                    crate::ui::options_menu::apply,
                    crate::ui::options_menu::key_remap,
                    crate::ui::credits::pregame,
                    crate::ui::credits::show.run_if(|tree: Res<SharedTree>| {
                        let t = tree.lock();
                        t.up(paragon_core::gui::full_screen::Screen::Credits) || t.credits_text.is_some()
                    }),
                )
                    .chain()
                    .in_set(crate::frame::InterfacePhase::Views)
                    .in_set(crate::frame::InterfaceUpdateSet),
            )
            // A save or a load needs the whole world; it runs where an area transition does (transition.rs), after the
            // frame. The presentation gate runs strictly after both so any `Last`-schedule world swap or late transition
            // blanks cleanly before render extraction.
            .add_systems(
                Last,
                (
                    crate::ui::saves::run_jobs.in_set(crate::frame::LastPhase::Jobs),
                    sync_blank_frame
                        .in_set(crate::frame::LastPhase::PresentGate)
                        .after(crate::ui::saves::run_jobs)
                        .after(crate::world::transition::WorldLoadSet),
                ),
            )
            .add_systems(
                Update,
                (
                    screen_keys,
                    levelup_chains,
                    crate::ui::popup::show
                        .run_if(|interface: Res<paragon_core::gui::Interface>| interface.popup_pending.is_some()),
                    // The scripts' screens shown before the refresh builds their views: the loot panel's inventory
                    // has its container's view the frame it opens, which the scene's event reads.
                    script_screen_asks
                        .after(super::loadscreen::LoadScreenUpdate)
                        .before(TreeRefreshSet),
                    (
                        crate::ui::fademap::refresh.run_if(|tree: Res<SharedTree>| {
                            let t = tree.lock();
                            t.up(paragon_core::gui::full_screen::Screen::FadeMap) || t.fademap.is_some()
                        }),
                        crate::ui::army::sync,
                    )
                        .chain(),
                    (
                        crate::ui::party::open_step.run_if(in_state(paragon_core::gui::GameMode::PartyPicker)),
                        (
                            crate::ui::party::keys,
                            crate::ui::party::hold,
                            crate::ui::party::close_step,
                        )
                            .chain()
                            .run_if(
                                |tree: Res<SharedTree>, holds: Option<Res<crate::frame::ClockHolds>>| {
                                    holds.is_some_and(|h| h.picker) || tree.lock().picker.is_some()
                                },
                            ),
                    )
                        .chain(),
                    (
                        crate::ui::death::sync_captured,
                        crate::ui::death::tell.pipe(crate::ui::death::leave).run_if(
                            |mode: Res<State<paragon_core::gui::GameMode>>,
                             up: Res<crate::ui::death::DeathScreenUp>| {
                                *mode.get() == paragon_core::gui::GameMode::Dead || up.0
                            },
                        ),
                    )
                        .chain(),
                )
                    .chain()
                    .in_set(crate::frame::InterfacePhase::Views)
                    .in_set(crate::frame::InterfaceUpdateSet),
            )
            .add_systems(
                Update,
                (
                    actions,
                    appearance_head,
                    portrait_talk.pipe(talk_to),
                    screens,
                    scene_events.after(write_back_newly_acquired),
                    (book_scene, book_blur).chain(),
                    screen_pause,
                    saving_scene,
                    quit_asked,
                    front_end,
                    crate::ui::party::pointer.run_if(|tree: Res<SharedTree>, input: Res<GuiInput>| {
                        input.last_press.is_some() || tree.lock().picker.is_some()
                    }),
                    crate::ui::map::travel,
                )
                    .chain()
                    .in_set(crate::frame::InterfacePhase::PostDrive)
                    .in_set(crate::frame::InterfaceUpdateSet),
            );
        let plays = |movie: &str| self.0.iter().any(|m| m == movie);
        // Where the front end starts: the start menu if it is played, else creation if that is, else the game.
        let front = if plays("startmenu2") {
            0
        } else {
            u8::from(!plays("chargen")) + 1
        };
        {
            let mut tree = app.world().resource::<SharedTree>().lock();
            tree.front_end = front;
            tree.map_movie = plays("worldmap");
            // The popup layer's scene, up from the start for the whole run (`CClientExoApp::Initialize` 0x005DB7F0).
            tree.client_initialize_scenes();
        }
        if plays("load_town") || plays("load_light") {
            app.init_resource::<crate::ui::loadscreen::LoadScreen>()
                .world_mut()
                .resource_mut::<crate::ui::loadscreen::LoadScreen>()
                .movie = true;
        }
        crate::ui::picture::register(app);
        crate::ui::picker_stage::register(app);
        if plays("portraits") {
            crate::ui::portrait::register(app);
        }
        if plays("inventory") || plays("characterrecord") {
            crate::ui::paperdoll::register(app);
        }
        if plays("chargen") {
            crate::ui::stage::register(app);
        }
        if plays("quickbar") {
            app.insert_resource(crate::ui::hud::RealHud);
        }
        if plays("conversation") {
            app.insert_resource(crate::conversation::dialogue::RealConversation);
        }
        if plays("floatylayer") {
            crate::ui::floaty::register(app);
        }
        if plays("savescreen") {
            app.init_resource::<crate::save::saving::Saving>()
                .world_mut()
                .resource_mut::<crate::save::saving::Saving>()
                .screen
                .movie = true;
        }
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            render
                .insert_resource(shared)
                .add_systems(ExtractSchedule, (share_device, extract_layers))
                .add_systems(
                    Render,
                    (
                        copy_frames
                            .after(RenderSystems::PrepareAssets)
                            .in_set(RenderSystems::Queue),
                        finish_layers.in_set(RenderSystems::Cleanup),
                    ),
                )
                // After the vanilla view's frame effects and grade, before the frame goes to the window.
                .add_systems(
                    Core3d,
                    // The order of the frame's last steps (render/frame_space.rs): the UI nodes, these movies, the
                    // Gamma ramp.
                    interface_over_frame
                        .after(Core3dSystems::PostProcess)
                        .after(bevy::ui_render::ui_pass)
                        .before(
                            bevy::core_pipeline::fullscreen_material::fullscreen_material_system::<
                                crate::render::display_gamma::DisplayGamma,
                            >,
                        )
                        .before(upscaling),
                );
        }
    }
}
