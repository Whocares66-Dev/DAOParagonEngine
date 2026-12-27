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
pub(super) use crate::ui::gui::drive_movies::quickbar_key;
use crate::ui::gui::frame::{
    copy_frames, extract_layers, finish_layers, interface_over_frame, over_frame, share_device, sync_blank_frame,
};
use crate::ui::gui::lend::Lend;
use crate::ui::gui::movies::{Movies, convert_ahead, spawn_nodes, sync_mod_movies};
use crate::ui::gui::remote_hooks::{GuiInput, release_remote_pointer};
use crate::ui::gui::scene_host::{
    QuickSaveKey, book_blur, book_scene, chargen_left, explore_select_default, front_end, hud_on_mode_change,
    pop_full_screens_on_leave, quit_asked, saving_scene, scene_events, screen_pause, screens,
};
use crate::ui::gui::screen_messages::{levelup_chains, screen_keys, script_screen_asks};
use crate::ui::gui::tree_refresh::{
    quickbars_update, refresh_tree, refreshed, selection_changed, sync_controller_tree, write_back_newly_acquired,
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

/// A chain already knows its GUI type. A quickbar reads it through the movie's float column.
fn ability_columns(
    install: &paragon_assets::Index,
    ability: i32,
    chain_gui_type: Option<i32>,
) -> std::collections::HashMap<&'static str, f32> {
    use paragon_data::tables::Tables;
    let cell = |column: &str| {
        install
            .worksheet_cell(1, ability, column)
            .ok()
            .and_then(|c| c.number())
            .map(|n| n as f32)
    };
    let mut columns = std::collections::HashMap::new();
    for (name, column) in [
        ("AbilityType", "AbilityType"),
        ("Conditions", "Conditions"),
        ("ConditionMode", "Condition_Mode"),
        ("Cooldown", "Cooldown"),
        ("Cost", "Cost"),
        ("CostUpkeep", "CostUpkeep"),
        ("PrereqLevel", "PrereqLevel"),
        ("PrereqAttributeID", "PrereqAttribute"),
        ("PrereqAttributeValue", "PrereqAttValue"),
        ("Speed", "Speed"),
        ("NameStrRef", "NameStrRef"),
        ("DescStrRef", "DescStrRef"),
        ("TooltipStrRef", "ToolTipStrRef"),
    ] {
        if let Some(v) = cell(column) {
            columns.insert(name, v);
        }
    }
    let requires_combat_training = chain_gui_type
        .or_else(|| cell("GUIType").map(|n| n as i32))
        .and_then(|gui_type| {
            install
                .worksheet_cell(111, gui_type, "CombatTraining")
                .ok()
                .and_then(|c| c.number())
        })
        .is_some_and(|n| n as i32 != 0);
    columns.insert("RequiresCombatTraining", f32::from(u8::from(requires_combat_training)));
    columns
}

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

pub(crate) use movies::{MovieCache, MovieNames, convert_ahead as preconvert_movies};
/// The data tree, shared with the movies' hooks and exposed directly to Bevy mods.
pub use paragon_plugin::gui::SharedTree;

pub struct GuiPlugin(pub Vec<String>);

/// The data tree's refresh, [`refresh_tree`] piped to [`refreshed`]: a piped system is named by a set, as a system with
/// an input or an output is no set of its own.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
struct TreeRefreshSet;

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
        app.add_plugins(crate::ui::text_entry::TextEntryPlugin);
        if !app.world().contains_resource::<paragon_plugin::gui::UiScale>() {
            let scale = crate::settings::Settings::in_world(app.world())
                .gui
                .scale
                .unwrap_or_default();
            app.insert_resource(scale);
        }
        if !app.world().contains_resource::<paragon_plugin::gui::UiFontScale>() {
            app.init_resource::<paragon_plugin::gui::UiFontScale>();
        }
        app.init_non_send::<Movies>()
            .init_non_send::<Lend>()
            .insert_resource(shared.clone())
            .insert_resource(movie_cache)
            .init_resource::<crate::creature::character::HeroMorphs>()
            .insert_resource(MovieNames(names.clone()))
            .init_resource::<GuiCalls>()
            .init_resource::<Messages>()
            .init_resource::<QuickSaveKey>()
            .init_resource::<crate::audio::gamesound::InterfaceSounds>()
            .init_resource::<GuiInput>()
            .init_resource::<SharedTree>()
            .init_resource::<tree_refresh::quickbar::RadialConsumableCache>()
            .init_resource::<paragon_core::gui::panels::item_list::NewlyAcquiredShown>()
            // drive's Shares and the movies' names read the portraits' registry whatever movies are played; the
            // portrait plugin, added only with the portraits movie, fills them (PARAGON_GUI=mainmenu alone panicked).
            .init_resource::<crate::ui::portrait::Registered>()
            .init_resource::<crate::ui::portrait::PortraitNames>()
            // `OnlineFeatures::Initialize` (0x0048AA40): refresh installed add-ins and local offers.
            .add_systems(Startup, (spawn_nodes, crate::ui::content::start))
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
                    .after(crate::conversation::dialogue::DialogueSystems)
                    .before(crate::ui::approval::refresh),
            )
            .add_systems(
                Update,
                (
                    crate::ui::ui_scale::sync_ui_scale,
                    crate::ui::scenes::hooks,
                    crate::ui::achievement_popup::notify,
                    crate::ui::approval::refresh,
                    crate::ui::tutorials::refresh,
                    quickbars_update,
                )
                    .chain()
                    .in_set(crate::frame::InterfacePhase::Views),
            )
            // The selection's changes the world's frame made, before any screen sets its creature.
            .add_systems(
                Update,
                selection_changed
                    .in_set(crate::frame::InterfaceUpdateSet)
                    .before(crate::frame::InterfacePhase::LoadScreen),
            )
            .add_systems(
                Update,
                refresh_tree
                    .pipe(refreshed)
                    .in_set(TreeRefreshSet)
                    .in_set(crate::frame::InterfacePhase::TreeRefresh)
                    .after(super::loadscreen::LoadScreenUpdate),
            )
            .add_systems(
                Update,
                (
                    write_back_newly_acquired,
                    sync_controller_tree,
                    sync_mod_movies,
                    over_frame,
                    // `UpdateGUI` (0x0052A470, F5) is after the world pass and the mode's update (F3).
                    drive
                        .after(crate::frame::ModeUpdateSet)
                        .after(crate::ui::floaty::FloatyUpdate),
                )
                    .chain()
                    .in_set(crate::frame::InterfacePhase::Present),
            )
            // Deferred `PopAllFullScreens` requests (such as `~CCPlaceable` 0x00751160 destroying an open container),
            // carried out before the interface's update. `GameModeGUI::Leave` (0x007188C0) pops synchronously in
            // `ModeHost::leave_gui`.
            .add_systems(
                Update,
                pop_full_screens_on_leave
                    .after(crate::frame::WorldPassSet)
                    .before(crate::frame::InterfaceUpdateSet),
            )
            .add_message::<crate::ui::scenes::SceneChange>()
            .init_resource::<CharGenState>()
            .init_resource::<crate::ui::death::DeathScreenUp>()
            .init_resource::<crate::ui::stage::Stage>()
            .init_resource::<crate::ui::saves::SaveJob>()
            .add_systems(
                Update,
                (
                    crate::ui::journal::journal_view,
                    crate::ui::map::map_view
                        .pipe(crate::ui::map::world_map_view)
                        .after(script_screen_asks),
                    crate::ui::map::script_open,
                    crate::ui::map::label_keys,
                    crate::ui::options_menu::alt_enter,
                    crate::ui::options_menu::apply,
                    crate::ui::options_menu::key_remap,
                    crate::ui::credits::pregame,
                    crate::ui::credits::show,
                )
                    .chain()
                    .in_set(crate::frame::InterfacePhase::Views),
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
                        (crate::ui::party::keys, crate::ui::party::close_step)
                            .chain()
                            .run_if(|tree: Res<SharedTree>| tree.lock().picker.is_some()),
                    )
                        .chain(),
                    (
                        crate::ui::death::sync_captured,
                        crate::ui::death::tell.pipe(crate::ui::death::leave),
                    )
                        .chain(),
                )
                    .chain()
                    .in_set(crate::frame::InterfacePhase::Views),
            )
            .add_systems(
                Update,
                (
                    actions,
                    appearance_head,
                    screens,
                    scene_events.after(write_back_newly_acquired),
                    (book_scene, book_blur).chain(),
                    selection_changed,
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
                    .in_set(crate::frame::InterfacePhase::PostDrive),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation::dialogue::talks::Talks;
    use crate::scripting::{ScriptCache, rules};
    use crate::world::level::Install;
    use paragon_core::gui::{Interface, full_screen::Screen, panels::openers::ScreenAsk};

    fn script_app() -> (App, SharedTree, u32) {
        let mut app = App::new();
        let world = paragon_core::world::World::default();
        let hero = world.hero();
        rules::rules_into(app.world_mut(), world);
        let tree = SharedTree::default();
        tree.lock().front_end = 2;
        let index =
            paragon_assets::Index::build(&std::env::temp_dir().join("paragon-screen-asks"), None, None).unwrap();
        app.insert_resource(tree.clone())
            .insert_resource(Install(Arc::new(index)))
            .init_resource::<ScriptCache>()
            .init_resource::<Talks>();
        (app, tree, hero)
    }

    #[test]
    fn fade_map_opens_with_the_primary_map_player_marker() {
        use crate::ui::map::{map_view, world_map_view};
        use paragon_core::game_modes::game_mode_controller::GameModeController;
        use paragon_core::world::worldmap::maps::{MapDef, PinDef};

        let (mut app, tree, _) = script_app();
        // Outside GUI mode a screen request waits for the mode switch.
        app.world_mut()
            .resource_mut::<GameModeController>()
            .set_mode_for_test(paragon_core::gui::GameMode::Gui);
        let mut world = paragon_core::world::World::default();
        world.add_world_maps(vec![MapDef {
            name: "fade_map.map".into(),
            tag: "fade".into(),
            pins: vec![PinDef {
                tag: "raw".into(),
                area: "cir300ar_fade".into(),
                name: 0,
                tooltip: 0,
                waypoint: String::new(),
                terrain: 0,
                icon: 0,
                state: 1,
                x: 0,
                y: 0,
            }],
            ..default()
        }]);
        let map = world.world_map().map_tagged("fade").unwrap();
        let pin = world.world_map().pin_tagged(map, "raw").unwrap();
        world.set_world_map_primary(map);
        world.world_map_mut().set_player_location(map, pin);
        app.insert_resource(world.world_map().clone())
            .insert_resource(crate::world::level::LevelName("cir300".into()))
            .init_resource::<crate::ui::portrait::Registered>()
            .init_resource::<Time<Real>>()
            .add_systems(
                Update,
                (
                    script_screen_asks,
                    map_view.pipe(world_map_view).after(script_screen_asks),
                    crate::ui::fademap::refresh.after(script_screen_asks),
                ),
            );
        app.world_mut()
            .resource_mut::<Interface>()
            .screen_asks
            .push(ScreenAsk::FullScreen(Screen::FadeMap));
        app.update();
        let t = tree.lock();
        assert_eq!(t.top(), Screen::FadeMap);
        for path in [
            "WorldMap.FadeMap.PlayerLocation.AreaTag",
            "WorldMap.PrimaryMap.PlayerLocation.AreaTag",
        ] {
            assert_eq!(t.get(path).as_deref(), Some("cir300ar_fade"), "{path}");
        }
    }

    #[test]
    fn pending_screen_and_selection_requests_wait_for_script_resources() {
        let (mut app, tree, hero) = script_app();
        app.add_systems(Update, (script_screen_asks, quickbars_update).chain());
        let asks = [
            ScreenAsk::FullScreen(Screen::Inventory),
            ScreenAsk::FullScreen(Screen::Store),
        ];
        app.world_mut().resource_mut::<Interface>().screen_asks.extend(asks);
        tree.lock().set_selected_char(Some(hero));
        let pending = |app: &mut App| {
            assert!(!rules::ScriptResources::available(app.world()));
            app.update();
            assert_eq!(app.world().resource::<Interface>().screen_asks, asks);
            assert_eq!(tree.lock().selected_asks, [hero]);
        };
        let talks = app.world_mut().remove_resource::<Talks>().unwrap();
        pending(&mut app);
        app.insert_resource(talks);
        let cache = app.world_mut().remove_resource::<ScriptCache>().unwrap();
        pending(&mut app);
        app.insert_resource(cache);
        let install = app.world_mut().remove_resource::<Install>().unwrap();
        pending(&mut app);
        app.insert_resource(install);
        let module = app
            .world_mut()
            .remove_resource::<paragon_core::world::ActiveModule>()
            .unwrap();
        pending(&mut app);
        app.insert_resource(module);
        assert!(rules::ScriptResources::available(app.world()));
        app.update();
        let interface = app.world().resource::<Interface>();
        assert!(interface.screen_asks.is_empty() && tree.lock().selected_asks.is_empty());
        // Outside the GUI mode the last screen asked is kept as the mode's, for its enter to show
        // (`GameModeGUI::SetScreen` 0x007183C0).
        assert_eq!(tree.lock().full_screens.take_waiting(), Some(Screen::Store));
        assert_eq!(interface.selected_char, Some(hero));
    }

    #[test]
    fn levelup_reopened_without_scripts_rebuilds_when_the_install_returns() {
        let (mut app, tree, hero) = script_app();
        app.add_systems(Update, levelup_chains);
        tree.lock().levelup = hero;
        tree.lock().full_screens.show_only(Screen::LevelUp);
        app.update();
        assert_eq!(tree.lock().chains.len(), 3);
        tree.lock().chains.clear();
        app.update();
        assert!(tree.lock().chains.is_empty());
        let install = app.world_mut().remove_resource::<Install>().unwrap();
        tree.lock().full_screens.pop_all();
        app.update();
        tree.lock().full_screens.show_only(Screen::LevelUp);
        app.update();
        assert!(tree.lock().chains.is_empty());
        app.insert_resource(install);
        app.update();
        assert_eq!(tree.lock().chains.len(), 3);
    }

    #[test]
    fn requires_combat_training_uses_guitypes_column_regardless_of_ability_type() {
        use crate::scripting::install_data::test_table;
        use paragon_formats::gda::Cell::{Int, Text};

        let dir = std::env::temp_dir().join(format!("paragon-gui-combat-training-{}", std::process::id()));
        let install = paragon_assets::Index::build(&dir, None, None).unwrap();
        install.add_virtual_file(
            "test",
            "m2da_base.gda",
            test_table(
                &["ID", "Worksheet"],
                &[&[Int(1), Text("abi_base".into())], &[Int(111), Text("guitypes".into())]],
            ),
        );
        install.add_virtual_file(
            "test",
            "abi_base.gda",
            test_table(
                &["ID", "AbilityType", "GUIType"],
                &[&[Int(10), Int(2), Int(5)], &[Int(11), Int(2), Int(6)]],
            ),
        );
        install.add_virtual_file(
            "test",
            "guitypes.gda",
            test_table(&["ID", "CombatTraining"], &[&[Int(5), Int(1)], &[Int(6), Int(0)]]),
        );

        let cols_yes = ability_columns(&install, 10, None);
        let cols_no = ability_columns(&install, 11, None);
        assert_eq!(cols_yes.get("RequiresCombatTraining").copied(), Some(1.0));
        assert_eq!(cols_no.get("RequiresCombatTraining").copied(), Some(0.0));
    }
}
