//! The game's own interface, played (issue #19, the Ruffle experiment): the install's Flash movies drawn over the frame,
//! with the engine's side of them. Built with the `gui` feature; `PARAGON_GUI=<movie>[,<movie>...]` plays those
//! (`mainmenu`, `quickbar`, `conversation`, ...), `hud` the quickbar, the portraits and the minimap, which then take
//! the place of the placeholder in hud.rs.
//!
//! A movie is Scaleform's `.gfx` (Flash 8, ActionScript 2) made a plain SWF (paragon-gui's `gfx`: its pictures cut from
//! the install's atlases) and played by Ruffle on Bevy's own GPU device. On the vanilla path the movies are drawn in turn
//! over the game's frame, after its effects and grade, as the engine draws them into its back buffer (#179, paragon-gui's
//! layers.rs), so their blend modes act on the scene; else each into a texture of Ruffle's, which a render-world system
//! copies into the image a UI node shows. The window's pointer is the movie's, in pixels, and the movie is given
//! the window's size (NoScale, centred, as the engine does: `Stage.width` is the window's).
//!
//! The engine's side: the movie's `fscommand`s and `ExternalInterface` calls read the data tree (gui_tree.rs: the party,
//! the quickbar), and the token observers it queues are served every frame as the engine serves them
//! (`Gui::pump_tokens`), so the bars, the names and the slots show live values. `img://` pictures are served from the
//! install's atlases and textures, the game's missing-texture picture for a name not found.

use crate::conversation::dialogue::Talks;
use crate::scripting::ScriptWorld;
use crate::ui::hud::GuiTaken;
use crate::ui::tree::{Hud, Invoke, Member, Screen, Slot, Tree, effect_icons};
use crate::world::level::Install;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::core_pipeline::upscaling::upscaling;
use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::renderer::{RenderAdapter, RenderContext, RenderDevice, RenderInstance, RenderQueue, ViewQuery};
use bevy::render::texture::GpuImage;
use bevy::render::view::ViewTarget;
use bevy::render::{ExtractSchedule, Render, RenderApp, RenderSystems};
use bevy::window::PrimaryWindow;
use daolib_sys::{Creature, Item, ItemLoc, ItemText, Placeable, PlaceableLoc, Store};
use paragon_core::GameMode;
use paragon_core::chargen::{AssignAbility, AssignAttribute, Select, SelectKind, SelectStep};
use paragon_gui::atlas::Atlases;
use paragon_gui::gfx;
use paragon_gui::keys::{self, RawKey};
use paragon_gui::layers::{Layer, Layers};
use paragon_gui::player::{Device, ExternalValue, Gui, Host, InitValue, Reply};
use paragon_gui::pointer::{self, ButtonCall, Call, HideCall, MovieInfo, Pointer, Viewport, ViewportCache};
use std::cell::RefCell;
use std::sync::{Arc, Mutex};

/// What the render world and the main world share.
#[derive(Resource, Clone, Default)]
pub(crate) struct Shared(Arc<SharedInner>);

#[derive(Default)]
struct SharedInner {
    /// Bevy's GPU, taken from the render world once it exists.
    device: Mutex<Option<Device>>,
    /// Each movie's frame (Ruffle's texture) and the image it is copied to, when the movies are not drawn over the frame.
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

/// The messages the movies send the engine (`SendMessage GameModeController.PerformAbility ...`) that no one answered as they
/// were sent, taken by `actions`.
#[derive(Resource, Default, Clone)]
struct Messages(Arc<Mutex<Vec<String>>>);

/// What a movie's call may reach while the movies run. The engine's `SendMessage` is `Messages::Send`, synchronous, inside the
/// ActionScript call (`GuiExternal::SendMessage` 0x0051C83B → 0x004D20C0; DAOLib dev/GUI.md), and the movies are written for it:
/// they send, and read back on the next line. `drive` lends the script world and what the handlers write to its hooks for the
/// time it steps the movies ([`Lending`]); a hook then answers a message at once ([`dispatch`]), and queues it for `actions`
/// only where nothing is lent or the message needs the Bevy side.
#[derive(Clone, Default)]
struct Lend(std::rc::Rc<std::cell::RefCell<Option<Lent>>>);

/// The parts lent: the script world and its scripts, the save screens' job and character creation's state.
struct Lent {
    world: ScriptWorld,
    cache: crate::scripting::ScriptCache,
    job: crate::ui::saves::SaveJob,
    chargen: CharGenState,
}

impl Lend {
    /// `call` over the lent parts, none where nothing is lent (or the lend is in use: a handler does not call a movie).
    fn with<R>(&self, call: impl FnOnce(&mut Lent) -> R) -> Option<R> {
        self.0.try_borrow_mut().ok()?.as_mut().map(call)
    }
}

/// The parts lent for as long as it lives, and put back when it goes.
struct Lending<'a> {
    lend: &'a Lend,
    world: &'a mut ScriptWorld,
    cache: &'a mut crate::scripting::ScriptCache,
    job: &'a mut crate::ui::saves::SaveJob,
    chargen: &'a mut CharGenState,
}

impl<'a> Lending<'a> {
    fn new(
        lend: &'a Lend,
        world: &'a mut ScriptWorld,
        cache: &'a mut crate::scripting::ScriptCache,
        job: &'a mut crate::ui::saves::SaveJob,
        chargen: &'a mut CharGenState,
    ) -> Self {
        *lend.0.borrow_mut() = Some(Lent {
            world: std::mem::take(world),
            cache: std::mem::take(cache),
            job: std::mem::take(job),
            chargen: std::mem::take(chargen),
        });
        Self {
            lend,
            world,
            cache,
            job,
            chargen,
        }
    }
}

impl Drop for Lending<'_> {
    fn drop(&mut self) {
        if let Some(lent) = self.lend.0.borrow_mut().take() {
            *self.world = lent.world;
            *self.cache = lent.cache;
            *self.job = lent.job;
            *self.chargen = lent.chargen;
        }
    }
}

/// What the remote control gives the movies in place of a person at the window (paragon/gui).
#[derive(Resource, Default)]
pub struct GuiInput {
    /// The remote control's pointer, in the window's physical pixels: read before the window's until a person moves the
    /// real mouse ([`release_remote_pointer`]), so a test's last point does not take the player's clicks.
    pub cursor: Option<(f64, f64)>,
    /// Where the window's own cursor was when the remote's pointer took over (none until the next frame looks).
    real_at: Option<Option<(f64, f64)>>,
    /// The remote control's last left press, for what the world takes of it (the party picker's scene).
    pub last_press: Option<(f64, f64)>,
    events: Vec<RemoteEvent>,
    /// The remote control's buttons as they stand (left, right, middle: the engine's numbers), what `Input::IsDown` answers of them.
    down: [bool; 3],
}

#[cfg_attr(not(feature = "remote"), allow(dead_code))] // the remote control's (remote.rs)
enum RemoteEvent {
    Button(u8, bool),
    Wheel(f32),
    Text(String),
}

#[cfg_attr(not(feature = "remote"), allow(dead_code))] // the remote control's (remote.rs)
impl GuiInput {
    /// The remote control's pointer set: it stands for the window's until the real mouse moves.
    pub fn point(&mut self, x: f64, y: f64) {
        self.cursor = Some((x, y));
        self.real_at = None;
    }

    /// A test's pointer move, press, release or wheel notch.
    /// A test's typing: the text, as keys.
    pub fn type_text(&mut self, text: &str) {
        self.events.push(RemoteEvent::Text(text.to_owned()));
    }

    pub fn push(&mut self, action: &str, x: f64, y: f64, button: u8, amount: f32) -> Result<(), String> {
        self.point(x, y);
        match action {
            "move" => {}
            "press" => {
                if button == 0 {
                    self.last_press = Some((x, y));
                }
                self.events.push(RemoteEvent::Button(button, true));
            }
            "release" => self.events.push(RemoteEvent::Button(button, false)),
            "wheel" => self.events.push(RemoteEvent::Wheel(amount)),
            // A double click in one frame (a test's calls a frame each can be further apart than a double click's 0.4 s).
            "double" => {
                for down in [true, false, true, false] {
                    self.events.push(RemoteEvent::Button(button, down));
                }
            }
            "type" => {}
            other => return Err(format!("no gui action {other}")),
        }
        Ok(())
    }
}

/// The remote control's pointer given up once a person moves the window's real mouse: the first frame after it is set
/// records where the real cursor is, and any later frame that finds it elsewhere drops the remote's, so the window's is
/// read again. (A remote-control rule; the game has no such pointer.)
fn release_remote_pointer(windows: Query<&Window, With<PrimaryWindow>>, mut remote: ResMut<GuiInput>) {
    if remote.cursor.is_none() {
        return;
    }
    let real = windows
        .single()
        .ok()
        .and_then(|w| w.physical_cursor_position())
        .map(|c| (f64::from(c.x), f64::from(c.y)));
    match remote.real_at {
        None => remote.real_at = Some(real),
        Some(at) if at != real => {
            remote.cursor = None;
            remote.real_at = None;
        }
        Some(_) => {}
    }
}

/// The data tree, shared with the movies' hooks.
#[derive(Resource, Clone, Default)]
pub(crate) struct SharedTree(pub(crate) Arc<Mutex<Tree>>);

pub struct GuiPlugin(pub Vec<String>);

/// A movie made plain SWF, or why it could not be.
type Converted = Result<Arc<Vec<u8>>, String>;

/// Each movie made plain SWF once a run (issue #93: every open converted it again, about 0.15 s a movie and 6 s for the
/// crafting screen's, #216, on the main thread), by its file name. The conversion is a function of the install's files
/// alone (the movie and the atlases' pictures its tags name), so the copy is the same as a conversion at the open.
///
/// This is the exe's map of movie definitions (`ScaleformManager` +0x18, filled by `GetMovieDef` 0x005146E0), kept for the
/// whole run where the exe lets a definition go. Left unported, for that reason, is the exe's choice of when one goes:
/// `GUIScene::OnNotified` 0x00A55A70, on a change of the scene's "Cached" attribute (scene +0xA8), asks the GUI system
/// for the scene's id by its name (slot 0x30, `SceneIdByName` 0x00523ED0) and has it `CacheScene` (slot 0x50,
/// 0x00524140: the id joins the list at system +0x6C and the definition is loaded ahead) when the attribute is set, or
/// `UncacheScene` (slot 0x54, 0x00524070: the id leaves the list and the definition is erased unless the movie is up)
/// when it is clear; the list's one reader, `CloseScreen` 0x00523FF0, erases a closed scene's definition unless its id
/// is listed (`RemoveMovie` 0x005151C0). A scene opened makes its view anew from the definition either way
/// (`CreateMovieView` 0x00514940), and a definition erased is read again from the same file, so the attribute decides
/// only when the file is read: here every definition is held, as though every scene were cached, and no scene has the
/// attribute.
static CONVERTED: std::sync::LazyLock<Mutex<std::collections::HashMap<String, Arc<std::sync::OnceLock<Converted>>>>> =
    std::sync::LazyLock::new(Default::default);

/// The atlases' lists, read once a run.
static ATLASES: std::sync::OnceLock<Atlases> = std::sync::OnceLock::new();

fn atlases(index: &Arc<daolib_sys::Index>) -> &'static Atlases {
    ATLASES.get_or_init(|| Atlases::new(index.clone()))
}

/// The movie `file` (`quickbar.gfx`) as plain SWF, converted the first time it is asked for; a second asker while it is
/// being converted waits for that conversion.
fn converted(index: &Arc<daolib_sys::Index>, file: &str) -> Converted {
    kept_movie(file, || {
        let _phase = daolib_sys::profile::phase("gui to_swf");
        let mut at = atlases(index).fresh();
        let bytes = index.read(file).map_err(|e| e.to_string())?;
        let (swf, report) = gfx::to_swf(&bytes, &mut |n| at.image(n))?;
        info!(
            "gui: {file}: {} tags, {}/{} pictures from the atlases, {} missing",
            report.tags,
            report.resolved,
            report.external,
            report.missing.len()
        );
        Ok(Arc::new(swf))
    })
}

/// `ScaleformManager::PlayOutro` 0x005119F0 on a movie that is played: the call `paragon_core::views::play_outro` answers,
/// made into its player, and its outro byte set.
fn play_outro_now(gui: &mut Gui, name: &str, outro_played: &mut bool) {
    if let Some(call) = paragon_core::views::play_outro(name, Some(outro_played)) {
        let args: Vec<_> = call.argument.into_iter().map(ExternalValue::String).collect();
        gui.invoke(&call.object, &call.method, &args);
    }
}

/// What `ScaleformManager::CreateMovieView` 0x00514940 gives for a movie's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MovieView {
    /// The view already made for the name, returned as it is (the map at +0x44, 0x005149D2-0x00514A04).
    Kept,
    /// A new view to make; made, it is the movie's (`Movie::gui`), so the next ask is `Kept` (the insert at 0x00514AC0).
    Made,
    /// None: the movie's definition could not be got (0x00514A2A), and that is kept (`kept_movie`).
    NoView,
    /// None: the manager is not up (+0x15 zero, 0x00514984), here no GPU device to play a movie on.
    NoManager,
}

/// `ScaleformManager::CreateMovieView` 0x00514940, for a movie whose view is made (`made`) or failed to be (`failed`), with the
/// manager up or not (`manager_on`). The manager is up once the GPU device is shared and stays so, so a made view is kept
/// whatever is asked first.
fn create_movie_view(made: bool, failed: bool, manager_on: bool) -> MovieView {
    if made {
        MovieView::Kept
    } else if failed {
        MovieView::NoView
    } else if !manager_on {
        MovieView::NoManager
    } else {
        MovieView::Made
    }
}

/// The movie `file` as `make` makes it, the first time it is asked for, then the one kept, a failure too: the definitions'
/// map of `ScaleformManager::GetMovieDef` 0x005146E0 (+0x10), which keeps what `GFxLoader::CreateMovie` gave, none
/// included, so that `CreateMovieView` 0x00514940 loads a movie once however many views are made of it.
fn kept_movie(file: &str, make: impl FnOnce() -> Converted) -> Converted {
    let cell = CONVERTED
        .lock()
        .unwrap()
        .entry(file.to_ascii_lowercase())
        .or_default()
        .clone();
    cell.get_or_init(make).clone()
}

/// The movies played converted ahead, in their order, on a thread of their own while the first area loads, so that the
/// first frames and the screens' first opens find them made.
fn convert_ahead(index: Arc<daolib_sys::Index>, movies: Vec<String>) {
    let spawned = std::thread::Builder::new()
        .name("gui movies converted ahead".into())
        .spawn(move || {
            for movie in movies {
                let _ = daolib_sys::profile::on_pool(|| converted(&index, &format!("{movie}.gfx")));
            }
        });
    if let Err(e) = spawned {
        warn!("gui: the movies are converted as they open: {e}");
    }
}

impl Plugin for GuiPlugin {
    fn build(&self, app: &mut App) {
        // The movies in the manager's set's order, by their scenes' layers: drawn and hit in that order.
        let mut names = self.0.clone();
        pointer::in_layer_order(&mut names);
        let shared = Shared::default();
        shared.0.frames.lock().unwrap().resize(names.len(), None);
        if let Some(install) = app.world().get_resource::<crate::world::level::Install>() {
            convert_ahead(install.0.clone(), names.clone());
        }
        app.init_non_send::<Movies>()
            .init_non_send::<Lend>()
            .insert_resource(shared.clone())
            .add_plugins(crate::ui::picture::PicturePlugin)
            .insert_resource(MovieNames(names.clone()))
            .init_resource::<GuiCalls>()
            .add_message::<SelectionChanged>()
            .init_resource::<Messages>()
            .init_resource::<QuickSaveKey>()
            .init_resource::<crate::audio::gamesound::InterfaceSounds>()
            .init_resource::<GuiInput>()
            .init_resource::<SharedTree>()
            // drive's Shares and the movies' names read the portraits' registry whatever movies are played; the
            // portrait plugin, added only with the portraits movie, fills them (PARAGON_GUI=mainmenu alone panicked).
            .init_resource::<crate::ui::portrait::Registered>()
            .init_resource::<crate::ui::portrait::PortraitNames>()
            .add_systems(Startup, spawn_nodes)
            // Before every reader of the pointer: the GUI's frame and the world's (controls.rs `Pointer`).
            .add_systems(PreUpdate, release_remote_pointer)
            .add_systems(
                Update,
                (
                    crate::ui::scenes::hooks,
                    crate::ui::approval::refresh,
                    crate::ui::tutorials::refresh,
                    crate::ui::tactics::sync,
                    quickbars_update,
                    announce_selection_change,
                    refresh_tree,
                    over_frame,
                    // `UpdateGUI` (0x0052A470, F5) is after the world pass and the mode's update (F3).
                    drive
                        .after(crate::frame::ModeUpdateSet)
                        .before(crate::ui::hud::pick)
                        .after(crate::ui::floaty::FloatyUpdate),
                    crate::ui::party::pointer.before(crate::ui::hud::pick),
                )
                    .chain(),
            )
            .init_resource::<TalkAsked>()
            .init_resource::<CharGenState>()
            .init_resource::<crate::ui::stage::Stage>()
            .add_plugins(crate::ui::picker_stage::PickerStagePlugin)
            .init_resource::<crate::ui::saves::SaveJob>()
            .add_systems(
                Update,
                (
                    crate::ui::journal::journal_view,
                    crate::ui::requirements::ask_item_property_conditions,
                    crate::ui::map::map_view,
                    crate::ui::map::script_open,
                    crate::ui::map::travel,
                    crate::ui::options_menu::alt_enter,
                    crate::ui::options_menu::apply,
                    crate::ui::credits::pregame,
                    crate::ui::credits::show,
                )
                    .chain(),
            )
            // A save or a load needs the whole world; it runs where an area transition does (transition.rs), after the frame.
            .add_systems(Last, crate::ui::saves::run_jobs)
            // The mode switch's HUD is made in the frame of the switch, before the movies advance: the engine's mode enter hides
            // it as the switch is made (CloseHud 0x00606CF0, HideHud 0x00606D50). A conversation's opening lines run before the
            // switch (GameModeDialog::AcceptData 0x0068FDA0 calls Conversation::Start first), and an alert they raise must find
            // the notifications already down, as it does in the engine, where no frame is drawn between.
            .add_systems(
                Update,
                hud_on_mode_change
                    .after(crate::conversation::dialogue::DialogueSystems)
                    .before(crate::ui::approval::refresh),
            )
            .add_systems(
                Update,
                (
                    screen_keys,
                    levelup_chains,
                    crate::ui::popup::show,
                    crate::ui::store::open,
                    crate::ui::chanters::open,
                    (
                        crate::ui::crafting::open,
                        crate::ui::upgrade::open,
                        crate::ui::fademap::open,
                        crate::ui::army::sync,
                    )
                        .chain(),
                    (
                        crate::ui::party::open,
                        crate::ui::party::open_step,
                        crate::ui::party::keys,
                        crate::ui::party::hold,
                        crate::ui::party::close_step,
                    )
                        .chain(),
                    (crate::ui::death::tell,),
                    actions,
                    appearance_head,
                    portrait_talk,
                    screens,
                    scene_events,
                    (book_scene, book_blur).chain(),
                    screen_pause,
                    saving_scene,
                    quit_asked,
                    front_end,
                )
                    .chain(),
            );
        // Where the front end starts: the start menu if it is played, else creation if that is, else the game.
        let front = if self.0.iter().any(|m| m == "startmenu2") {
            0
        } else {
            u8::from(!self.0.iter().any(|m| m == "chargen")) + 1
        };
        {
            let mut tree = app.world().resource::<SharedTree>().0.lock().unwrap();
            tree.front_end = front;
            tree.map_movie = self.0.iter().any(|m| m == "worldmap");
        }
        if self.0.iter().any(|m| m == "load_town" || m == "load_light") {
            app.init_resource::<crate::ui::loadscreen::LoadScreen>()
                .world_mut()
                .resource_mut::<crate::ui::loadscreen::LoadScreen>()
                .movie = true;
        }
        if self.0.iter().any(|m| m == "portraits") {
            app.add_plugins(crate::ui::portrait::PortraitPlugin);
        }
        if self.0.iter().any(|m| m == "inventory" || m == "characterrecord") {
            app.add_plugins(crate::ui::paperdoll::PaperdollPlugin);
        }
        if self.0.iter().any(|m| m == "chargen") {
            app.add_plugins(crate::ui::stage::StagePlugin);
        }
        if self.0.iter().any(|m| m == "quickbar") {
            app.insert_resource(crate::ui::hud::RealHud);
        }
        if self.0.iter().any(|m| m == "conversation") {
            app.insert_resource(crate::conversation::dialogue::RealConversation);
        }
        if self.0.iter().any(|m| m == "floatylayer") {
            app.add_plugins(crate::ui::floaty::FloatyPlugin);
        }
        if self.0.iter().any(|m| m == "savescreen") {
            app.init_resource::<crate::save::saving::Saving>()
                .world_mut()
                .resource_mut::<crate::save::saving::Saving>()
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
                    // The order of the frame's last steps (render/frame_space.rs): the UI nodes, these movies, the Gamma ramp.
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

#[derive(Resource)]
pub(crate) struct MovieNames(Vec<String>);

/// In the render world: Bevy's GPU handles, once, for the main world's players.
fn share_device(
    shared: Res<Shared>,
    device: Option<Res<RenderDevice>>,
    queue: Option<Res<RenderQueue>>,
    adapter: Option<Res<RenderAdapter>>,
    instance: Option<Res<RenderInstance>>,
) {
    let mut slot = shared.0.device.lock().unwrap();
    if slot.is_some() {
        return;
    }
    if let (Some(device), Some(queue), Some(adapter), Some(instance)) = (device, queue, adapter, instance) {
        *slot = Some(Device {
            instance: (**instance).clone(),
            adapter: (**adapter).clone(),
            device: device.wgpu_device().clone(),
            queue: (**queue).clone(),
        });
    }
}

/// In the render world: each movie's frame into the image of its UI node (the formats differ only by sRGB).
fn copy_frames(
    shared: Res<Shared>,
    images: Res<RenderAssets<GpuImage>>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    let frames = shared.0.frames.lock().unwrap().clone();
    let mut encoder = None;
    for (source, id) in frames.into_iter().flatten() {
        let Some(target) = images.get(id) else { continue };
        let size = source.size();
        if target.texture.size() != size {
            continue;
        }
        encoder
            .get_or_insert_with(|| device.create_command_encoder(&Default::default()))
            .copy_texture_to_texture(source.as_image_copy(), target.texture.as_image_copy(), size);
    }
    if let Some(encoder) = encoder {
        queue.submit([encoder.finish()]);
    }
}

/// At extraction: the movies' frames recorded this frame, for the render world (layers.rs).
fn extract_layers(shared: Res<Shared>) {
    shared.0.layers.extract();
}

/// After the frame is submitted: the movies' frames handed on are done, their staging belts free again.
fn finish_layers(shared: Res<Shared>) {
    shared.0.layers.finish_frame();
}

/// Whether the movies are drawn over the game's frame this frame (#179): with the vanilla path's view up, whose frame is
/// the game's 8-bit gamma back buffer (frame_space.rs). Else (no view) each movie is laid over the frame
/// by its node.
fn over_frame(
    shared: Res<Shared>,
    views: Query<&Camera, With<crate::render::frame::GameFrameEffects>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    load: Option<ResMut<crate::ui::loadscreen::LoadScreen>>,
    pillarbox: Res<crate::render::pillarbox::Pillarbox>,
    mut frame: ResMut<InterfaceFrame>,
    mut nodes: Query<(&mut ImageNode, &mut Node), With<MovieNode>>,
) {
    let Some(device) = shared.0.device.lock().unwrap().clone() else {
        return;
    };
    let Ok(window) = windows.single() else { return };
    let size = (window.physical_width(), window.physical_height());
    let on = views.iter().any(|camera| camera.is_active);
    let blank = load.as_ref().is_some_and(|l| l.world_hidden());
    if let Some(mut load) = load
        && load.over_frame != on
    {
        load.over_frame = on;
    }
    let (x, view) = pillarbox.interface(size);
    shared.0.layers.set(on, blank, &device.device, view, x);
    if frame.on != on {
        frame.on = on;
        for (mut node, _) in &mut nodes {
            node.color = if on { Color::NONE } else { Color::WHITE };
        }
    }
    // A movie with a picture of its own (not drawn over the frame) lies in the interface's rectangle too.
    let left = Val::Percent(x as f32 / size.0.max(1) as f32 * 100.0);
    let width = Val::Percent(view.0 as f32 / size.0.max(1) as f32 * 100.0);
    for (_, mut node) in &mut nodes {
        if node.left != left || node.width != width {
            node.left = left;
            node.width = width;
        }
    }
}

/// In the vanilla view, after its frame effects and grade: the movies drawn over the frame, in their order, as the
/// engine's GUI pass draws each movie's view into the back buffer (paragon-gui's layers.rs). The frame is copied into the
/// movies' picture (black while a loading screen keeps the world from being drawn), their command buffers follow, and the
/// picture is copied back into the frame, which Bevy's last blit then takes to the window as it is.
pub(crate) fn interface_over_frame(
    view: ViewQuery<&ViewTarget, With<crate::render::frame::GameFrameEffects>>,
    shared: Res<Shared>,
    mut ctx: RenderContext,
) {
    use paragon_gui::player::wgpu;
    let target = view.into_inner();
    let Some(over) = shared.0.layers.take() else { return };
    let frame: &wgpu::Texture = target.main_texture();
    let size = over.picture.size();
    if over.origin + size.width > frame.width()
        || size.height > frame.height()
        || frame.format() != wgpu::TextureFormat::Rgba8Unorm
    {
        return;
    }
    // The kept pictures' command buffers draw into their movies' own textures, nothing of the picture: all go first, so
    // that the blends after them share one encoder (a command buffer costs its finish and its place in the submission).
    let mut over = over;
    for (_, layer) in &mut over.buffers {
        if let Layer::Kept { buffer, .. } = layer
            && let Some(buffer) = buffer.take()
        {
            ctx.add_command_buffer(buffer);
        }
    }
    // The interface's rectangle of the frame: all of it unless pillarboxed (0x005273B0).
    let mut place = frame.as_image_copy();
    place.origin.x = over.origin;
    let encoder = ctx.command_encoder();
    if over.blank {
        let view = over.picture.create_view(&Default::default());
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("paragon interface: black under the loading screen"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
    } else {
        encoder.copy_texture_to_texture(place, over.picture.as_image_copy(), size);
    }
    for (_, layer) in over.buffers {
        match layer {
            Layer::Replay(buffer) => ctx.add_command_buffer(buffer),
            Layer::Kept { picture, .. } => over.blend.lay(ctx.command_encoder(), &over.picture, &picture),
        }
    }
    let encoder = ctx.command_encoder();
    encoder.copy_texture_to_texture(over.picture.as_image_copy(), place, size);
}

/// A movie's picture: a texture of the window's size with no bytes of its own, which wgpu clears to zero (transparent
/// black) before its first use; the movie's frames are copied into it on the GPU. One filled on the CPU was 8 MB a movie
/// at 1920 by 1080, 33 movies made and uploaded at every start (issue #93).
fn blank_image(size: (u32, u32)) -> Image {
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages};
    let mut image = Image::new_uninit(
        Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        TextureFormat::Rgba8UnormSrgb,
        bevy::asset::RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.usage = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST;
    image
}

/// The most a frame steps the interface, in seconds: `IGraphicsInternal::UpdateFrame` (0x0052A470) gives `UpdateGUI` the game's
/// frame time where it is at most the double 0.10000000149011612 at 0x00AE7D70 (the compare at 0x0052A4B5), else the float 0.1
/// at 0x00AE7BD8. The rest of UpdateFrame (the loading task's wait, the scenes' ticks, the physics step and the render
/// thread's) is Bevy's schedule.
const GUI_FRAME_STEP_LIMIT: f32 = 0.1;

/// The node a movie's picture is on.
#[derive(Component)]
pub(crate) struct MovieNode(pub(crate) String);

/// Movies that are up only while the engine has their screen open (a scene shown, hidden again): the inventory's, for the
/// loot panel, while a container is.
pub(crate) fn screen_open(name: &str, tree: &Tree) -> bool {
    if tree.interface_hidden && MAIN_INTERFACE.contains(&name) {
        return false;
    }
    match name {
        "inventory" => tree.front_end == 2 && (tree.container.is_some() || tree.screen == Screen::Inventory),
        "characterrecord" => tree.front_end == 2 && tree.screen == Screen::CharacterRecord,
        "levelup" => tree.front_end == 2 && tree.screen == Screen::LevelUp,
        "store" => tree.front_end == 2 && tree.screen == Screen::Store,
        "partypicker" => tree.front_end == 2 && tree.screen == Screen::PartyPicker,
        "chanters" => tree.front_end == 2 && tree.screen == Screen::Chanters,
        "tactics" => tree.front_end == 2 && tree.screen == Screen::Tactics,
        "crafting" => tree.front_end == 2 && tree.screen == Screen::Crafting,
        "abilities" => tree.front_end == 2 && tree.abilities_up(),
        "itemexamine" => tree.front_end == 2 && tree.up(Screen::ItemExamine),
        "itemupgrade" => tree.front_end == 2 && tree.up(Screen::ItemUpgrade),
        "fademap" => tree.front_end == 2 && tree.up(Screen::FadeMap),
        "load_fade" => tree.front_end == 2 && tree.up(Screen::FadeToBlackLoading),
        // Pushed over the start menu by the pregame mode's enter or the menu's Credits (gui_credits.rs).
        "credits" => tree.front_end == 0 && tree.up(Screen::Credits),
        // GameModeDead's scene, up while the mode lasts.
        "deathscreen" => tree.front_end == 2 && tree.game_mode == GameMode::Dead,
        // The start menu pushes the load screen and the options over itself (StartMenu.as's LoadGame and Options).
        "saveload" | "optionsmenu" => matches!(tree.front_end, 0 | 2) && tree.up(screen_of(name)),
        "mainmenu" | "journal" | "map" | "worldmap" => tree.front_end == 2 && tree.up(screen_of(name)),
        // Scenes 0x3C and 0x3B, each its own movie (BookBack under the book's pages by its layer, BookFront over them).
        "bookfront" => tree.bookback.front_up,
        "bookback" => tree.bookback.back_up,
        // After the start-up movies (video.rs).
        "startmenu2" => tree.front_end == 0 && !tree.movie_playing,
        "chargen" => tree.front_end == 1,
        // The conversation's scene is up in the conversation and cutscene modes alone (GM_CONVERSATION 4, GM_CUTSCENE 5),
        // and the HUD's scenes are not shown then. A script's cutscene shows the Conversation scene, not the Cutscene one
        // (0x05, cutscene.gfx): GameModeCutscene's enter calls the GUI's slot 0x88 (0x00692BE7), which is
        // `ShowScene(4)` (0x00610860), and its leave slot 0x8C, `HideScene(4)` (0x00610870); seen in play (Eluvian's `gui`
        // in a script's cutscene lists Conversation, id 4, and no Cutscene). The movie's subtitle is the cut's line
        // (`Cutscene.SubtitleText`, Conversation.as's observer).
        "conversation" => {
            tree.game_mode.is_dialog_or_cutscene() && !tree.conversation.as_ref().is_some_and(|c| c.slideshow)
        }
        // BeginSlideshow's conversation shows the Slideshow scene (0x30) in its place (dialogue mode's enter 0x006913E0:
        // the force byte +0x20D takes GUI slot 0x90, 0x00610880 = ShowScene(0x30)); the movie reads the line
        // (`Conversation.NPCLine`) and its picture (`Conversation.Picture`).
        "slideshow" => tree.game_mode == GameMode::Dialog && tree.conversation.as_ref().is_some_and(|c| c.slideshow),
        // The loading screen's scene, over the rest while the area is built (loadscreen.rs).
        "load_town" => tree.loading_up && !tree.loading_light && !tree.loading_map,
        "load_light" => tree.loading_up && tree.loading_light && !tree.loading_map,
        // The Saving scene, from the save's mode's enter until its movie's outro has ended (saving.rs).
        "savescreen" => tree.saving_up,
        // The HUD's scenes as the last mode change left them (`paragon_core::views::hud_on_mode`), and in GM_DEAD not at all: seen in play (Eluvian's
        // `gui` in the mode lists Tooltips, PopupLayer and DeathScreen alone).
        // The alerts (an approval's change among them) are not shown in a conversation: Eluvian's `gui` in dialogue mode lists
        // Tooltips, PopupLayer and Conversation alone, and an approval noticed there is shown, merged with the later ones, once
        // the HUD is back (Shale's line 191, +4, then a reply's -5: one "-1" in explore).
        // In explore and combat a training mode under way hides them (the mode change's HUD: the tutorial
        // control's +0x88 != 0, then `HideScene(0x2C)`).
        "notifications" => {
            tree.front_end == 2
                && tree.game_mode != GameMode::Dead
                && tree.hud == Hud::Up
                && !(tree.training && matches!(tree.game_mode, GameMode::Explore | GameMode::Combat))
        }
        "quickbar" | "portraits" | "minimap" | "navbar" => tree.front_end == 2 && tree.hud != Hud::Down,
        "armycontrol" => tree.game_mode != GameMode::Dead && tree.hud != Hud::Down,
        // Not in dialogue mode either (the same list), nor in a cutscene: the mode switch (OnGameModeChanged 0x0060BC60) sends
        // any mode but explore, combat, the GUI, creation, loading and the party picker's to slot 0x70, `CloseHud` (0x00606CF0,
        // vtable 0x00B03574), which closes the seven main-interface scenes, the alerts (0x2C) and the floaty layer (0x2F) among them.
        "floatylayer" => tree.game_mode != GameMode::Dead && tree.hud == Hud::Up,
        _ => true,
    }
}

/// The scenes the engine hides and shows rather than closes (`ShowScene`/`HideScene`, slots 0x34 and 0x3C): the main
/// interface's (`ShowHud`/`HideHud` below; but `CloseHud` 0x00606CF0 closes its seven by slot 0x38, [`paragon_core::views::hud_closed_on_mode`]), the
/// conversation's (GameModeCutscene's enter and leave, `ShowScene(4)` and `HideScene(4)`, 0x00610860, 0x00610870) and the
/// slideshow's (0x30, 0x00610880). The tooltips' layer (0x2D) is up the whole game, never closed: no function of the
/// exe calls a scene's show, hide or close with 0x2D (every decompile searched).
const HIDDEN_NOT_CLOSED: [&str; 9] = [
    "floatylayer",
    "navbar",
    "armycontrol",
    "minimap",
    "portraits",
    "quickbar",
    "notifications",
    // Not "conversation": its show closes the old movie first (GUIConversation::OnShow 0x00733840 calls
    // GUISystem::CloseScreen("conversation") before the base show; #351's gui-29), so each show is a fresh movie.
    "slideshow",
    "tooltips",
];

/// The scenes `ToggleMainInterfaceMessage` takes down and puts back (`DragonAgeGUISystem::HandleMessage` 0x00606720:
/// with +0x1F8 clear (vtable 0x00B03504's slot 0x6C) `ShowHud` 0x00606CA0 shows 0x2F, 0x28, 0x1C, 0x2A, 0x2B, 0x29 and 0x2C by
/// slot 0x34, ShowScene; else (slot 0x74) `HideHud` 0x00606D50 hides them by slot 0x3C, HideScene (the scene's hide-keep,
/// `GUIScene::Hide` 0x00A55990), after its slot 0xA4, `CloseContextMenu` 0x006108D0 = `CloseScene(3)`: the context menu
/// (scene 3), which this host has no movie for; see [`Tree::toggle_main_interface`]).
const MAIN_INTERFACE: [&str; 7] = [
    "floatylayer",
    "navbar",
    "armycontrol",
    "minimap",
    "portraits",
    "quickbar",
    "notifications",
];

/// The world behind a full-screen screen blurred and desaturated (da_blurdesaturate, switched on by the scene's book-frame
/// bit): in over 0.25 s, out over 1 s (lib-agent-2).
fn book_blur(
    tree: Res<SharedTree>,
    mut was_up: Local<bool>,
    effects: Option<ResMut<crate::render::frame::FrameEffects>>,
) {
    let Some(mut effects) = effects else { return };
    let up = tree.0.lock().unwrap().book_up();
    if up != *was_up {
        *was_up = up;
        // SetShowBookBack's on or off (0x0060B1EF): ScreenFade's mode 0 or 1.
        effects.set_blur_state(u8::from(!up));
    }
}

fn screens(tree: Res<SharedTree>, mut nodes: Query<(&MovieNode, &mut Visibility)>) {
    let tree = tree.0.lock().unwrap();
    for (node, mut visibility) in &mut nodes {
        let want = if screen_open(&node.0, &tree) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *visibility != want {
            *visibility = want;
        }
    }
}

/// What `OnGameModeChanged` (0x0060BC60) asks of the screens, told to core before a switch: one of the twelve panels up
/// (`IsFullScreenPanelShown` 0x00606DB0) and a box up (+0x1FA).
fn report_screens(t: &Tree, ui: &mut paragon_core::Interface) {
    ui.full_screen_panel = t.is_full_screen_panel_shown();
    ui.popup_up = t.popup_gui || t.popup;
}

/// The HUD for the movies (`Tree::hud`), as core's mode switch left it ([`paragon_core::Interface::on_game_mode_changed`],
/// `OnGameModeChanged` 0x0060BC60), with what that switch asks of the screens reported first: whether one of the twelve panels
/// is up (`IsFullScreenPanelShown` 0x00606DB0) and whether a box is. A training mode's change runs the rule again (`SetTrainingMode`
/// 0x00692E90 calls `OnGameModeChanged` after every change, 0x0069316A). The Escape menu's show hides the HUD whatever the mode's
/// change left (`GUIMainMenu::OnShow` 0x0072E130 → HideHud), and nothing undoes that until the next change; the same show turns
/// the tutorials off first ([`paragon_core::World::gui_main_menu_on_show`]).
fn hud_on_mode_change(
    tree: Res<SharedTree>,
    mut world: ResMut<ScriptWorld>,
    mut last_training: Local<Option<i32>>,
    mut menu_was_up: Local<bool>,
) {
    let training = world.0.interface.training_mode;
    let mut t = tree.0.lock().unwrap();
    t.training = training != 0;
    let ui = &mut world.0.interface;
    report_screens(&t, ui);
    if last_training.is_some_and(|last| last != training) {
        ui.on_game_mode_changed();
    }
    *last_training = Some(training);
    let menu = t.up(Screen::MainMenu);
    if menu && !*menu_was_up {
        world.0.gui_main_menu_on_show();
        world.0.interface.hide_hud();
    }
    *menu_was_up = menu;
    t.hud = world.0.interface.hud;
}

/// The scenes up in the game, by script.ldf's `GUI_*` id, each with whether it is the inventory as a container's view: the
/// full-screen screens, the loot panel (the inventory's scene, 8), the death screen (19) and the conversation (4). (The
/// HUD's scenes and the loading screens are not counted.)
fn scenes_up(tree: &Tree) -> Vec<(i32, bool)> {
    if tree.front_end != 2 {
        return Vec::new();
    }
    let id = |s: Screen| crate::ui::scenes::def(s).id;
    let mut up: Vec<(i32, bool)> = std::iter::once(tree.screen)
        .chain(tree.pushed.iter().copied())
        .map(|s| (id(s), false))
        .filter(|&(i, _)| i >= 0)
        .collect();
    if tree.container.is_some() && tree.screen != Screen::Inventory {
        up.push((8, true));
    }
    if tree.game_mode == GameMode::Dead {
        up.push((19, false));
    }
    if tree.game_mode.is_dialog_or_cutscene() {
        let slideshow = tree.conversation.as_ref().is_some_and(|c| c.slideshow);
        up.push((if slideshow { 0x30 } else { 4 }, false));
    }
    up
}

/// The engine's ShowScene and its hide, told to the scripts: a scene that has come up raises EVENT_TYPE_GUI_OPENED (and the
/// inventory's, the level-up's and the tactics' their training events; paragon_core::gui_opened), a scene gone lets go of
/// its shown flag (gui_closed). The rules' `gui_shown` is the one record of what is up as the scripts know it.
fn scene_events(
    tree: Res<SharedTree>,
    mut world: ResMut<ScriptWorld>,
    install: Res<Install>,
    mut cache: ResMut<crate::scripting::ScriptCache>,
    talks: Res<Talks>,
) {
    let up = scenes_up(&tree.0.lock().unwrap());
    let gone: Vec<i32> = world
        .0
        .interface
        .gui_shown
        .iter()
        .copied()
        .filter(|s| !up.iter().any(|&(u, _)| u == *s))
        .collect();
    for scene in gone {
        paragon_core::gui_closed(&mut world.0, scene);
        debug!("gui: scene {scene} hidden");
    }
    for (scene, container) in up {
        if world.0.interface.gui_shown.contains(&scene) {
            continue;
        }
        crate::scripting::with_functions(&mut world, &install.0, &mut cache, Some(&talks), |f| {
            paragon_core::gui_opened(f, scene, container)
        });
        info!("gui: scene {scene} shown (GUI_OPENED)");
    }
}

/// One movie: its player (once the GPU is there), the picture its node shows.
struct Movie {
    name: String,
    image: Handle<Image>,
    gui: Option<Gui>,
    size: (u32, u32),
    /// The movie's own stage size, which its layout code is told (`_root.OriginalStageWidth`).
    own: (u32, u32),
    elapsed: f32,
    /// The movie's time scale (`GuiMovie` +0x30), its player's [`Hook`]'s: set by its `SetTimeScale`, its step's dt times it.
    time_scale: Arc<Mutex<f32>>,
    /// The steps its `AdvanceFrame`s asked for (their times), its player's [`Hook`]'s: taken after its step (`drive`).
    advances: Arc<Mutex<Vec<f32>>>,
    started: bool,
    /// The last press of each button: when (the movie's clock), where; and whether the press under way was a double click.
    last_press: [Option<(f32, (f64, f64))>; 3],
    double: [bool; 3],
    /// The buttons this movie was sent the press of and not yet the release (see `drive`: the release is the movie's whatever
    /// the pointer does meanwhile, as the manager's capture movie gets it, 0x00512340).
    held: [bool; 3],
    /// The paperdoll's frame art has been hidden (see `PAPERDOLL_ART`).
    art_hidden: bool,
    /// The movie's picture the engine renders into has been given its target (the paperdoll's, gui_paperdoll.rs).
    picture_bound: bool,
    /// The movie has been drawn once, so its picture holds something to keep while nothing changes.
    drawn: bool,
    /// Whether the movies were drawn over the frame when it was (its picture is made for one or the other).
    drawn_over: bool,
    /// The loading screen's Outro has been played.
    outro_played: bool,
    /// The movie was told `_root.FinishSceneFromGame` (a screen closed): not told again as it is dropped.
    finished: bool,
    /// The scene is hidden (HideMovie done): frozen until shown again.
    hid: bool,
    /// The movie is in the manager's hit list this frame: a visible shape of it is under the pointer (`MoviesUnderPoint`).
    over: bool,
    /// The screen the movie was made for, where two scenes share it (the skills' and the spells', `abilities`): the other's
    /// show closes it and makes it again, as the engine's full-screen switch pops the one and shows the other.
    shown_for: Screen,
}

/// Movies that are always up over the game: the wheel and the keys are the game's while only these are shown, the front
/// movie's (the engine's: "the front movie only") when a screen is up.
const HUD: [&str; 15] = [
    "load_town",
    "load_light",
    "savescreen",
    "conversation",
    "bookback",
    "bookfront",
    "quickbar",
    "portraits",
    "minimap",
    "navbar",
    "notifications",
    "tooltips",
    "floatylayer",
    "armycontrol",
    "popuplayer",
];

/// The clip over each page movie's paperdoll window that holds the window's frame art (365 by 485 round the 270 by 459 window;
/// the movies name no clip, so by the instance names Ruffle gives them, which are the file's). The game's picture shows the figure
/// on black between the page's own frame, the art being no part of what is drawn there (the figure's window is the movie's
/// picture `paperdoll`, given the figure's render target, gui_paperdoll.rs), so it is hidden. These are also the movies whose
/// picture `paperdoll` is that target.
const PAPERDOLL_ART: [(&str, &str); 2] = [
    ("inventory", "_root.instance29"),
    ("characterrecord", "_root.instance37"),
];

/// The players, on the main thread (Ruffle's is not Send).
#[derive(Default)]
struct Movies(Vec<Movie>);

fn spawn_nodes(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    names: Res<MovieNames>,
    mut movies: NonSendMut<Movies>,
    windows: Query<&Window, With<PrimaryWindow>>,
) {
    let size = windows
        .single()
        .map_or((1024, 768), |w| (w.physical_width(), w.physical_height()));
    commands.init_resource::<InterfaceFrame>();
    for (i, name) in names.0.iter().enumerate() {
        let handle = images.add(blank_image(size));
        commands.spawn((
            MovieNode(name.clone()),
            ImageNode::new(handle.clone()),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            // Over the frame, in the order the movies are named.
            GlobalZIndex(1000 + i as i32),
        ));
        movies.0.push(Movie {
            name: name.clone(),
            image: handle,
            gui: None,
            size,
            own: size,
            elapsed: 0.0,
            time_scale: Arc::new(Mutex::new(paragon_core::GUI_MOVIE_TIME_SCALE)),
            advances: Arc::default(),
            started: false,
            last_press: [None; 3],
            double: [false; 3],
            held: [false; 3],
            art_hidden: false,
            picture_bound: false,
            drawn: false,
            drawn_over: false,
            outro_played: false,
            finished: false,
            hid: false,
            shown_for: Screen::None,
            over: false,
        });
    }
}

/// A creature's name: the scripts' (SetName), else its template's (.utc LocName, a string reference), as GetName gives it
/// (a follower hired by script, Ostagar's recruits, has no name of its own), else its tag; the templates' kept by resref.
fn creature_name(
    o: &paragon_core::Object,
    install: &daolib_sys::Index,
    talks: &Talks,
    names: &mut std::collections::HashMap<String, Option<String>>,
) -> String {
    o.strings
        .get("name")
        .cloned()
        .or_else(|| {
            names
                .entry(o.resref.to_ascii_lowercase())
                .or_insert_with(|| {
                    let g = install
                        .read(&format!("{}.utc", o.resref))
                        .ok()
                        .and_then(|b| Creature::parse(&b).ok())?;
                    talks.text_of(|strings| g.name_text(strings))
                })
                .clone()
        })
        .unwrap_or_else(|| o.tag.clone())
}

/// The party as the script world holds it, as the interface's tree.
/// The party's per-frame quickbar step (`CCParty::UpdateMemberGuiStats` 0x0062FD60, from the explore, combat, GUI and
/// creation modes' updates): `paragon_core::update_quickbars`, one slot of each member's bar asked `CanUseAbility` and the
/// reasons published once a bar's cycle ends (0x0071D4A0), before the tree reads them. The interface's selected character,
/// which the step also refreshes, is the screens' creature (the tree's), handed to the world first.
fn quickbars_update(
    tree: Res<SharedTree>,
    mut world: ResMut<ScriptWorld>,
    install: Res<Install>,
    talks: Res<Talks>,
    mut cache: ResMut<crate::scripting::ScriptCache>,
) {
    let selected = tree.0.lock().unwrap().selected_char;
    let w = &mut world.0;
    w.interface.selected_char = Some(selected.unwrap_or_else(|| paragon_core::controlled(w)));
    use paragon_core::GameMode;
    if !matches!(
        w.interface.game_mode,
        GameMode::Explore | GameMode::Combat | GameMode::Gui | GameMode::CharGen
    ) {
        return;
    }
    crate::scripting::with_functions(
        &mut world,
        &install.0,
        &mut cache,
        Some(&talks),
        paragon_core::update_quickbars,
    );
}

/// The party's selection changed (`CCParty::OnSelectionChanged` 0x00637220, which ends by resetting the screens' selected
/// character, 0x00637430): sent by [`announce_selection_change`] from core's flag, read by [`refresh_tree`].
#[derive(Message)]
struct SelectionChanged;

/// Sends [`SelectionChanged`] once for the selection edits core has made since the last frame.
fn announce_selection_change(mut world: ResMut<ScriptWorld>, mut changed: MessageWriter<SelectionChanged>) {
    if std::mem::take(&mut world.0.party_state.selection_changed) {
        changed.write(SelectionChanged);
    }
}

/// `GUI::DragonAgeGUISystem::HandleMessage_ShowContainerGUIMessage` 0x0060C670: OpenInventory's container message
/// becomes a ShowInventoryGUIMessage with its container flag set (0x0060C6B3), so the inventory (scene 8) opens as the
/// container's view. The panel gets the message's own canAdd byte (+8, copied to +0xC at 0x0060C6BC, which 0x0060C530
/// hands scene 8's +0x24C) for any container, a creature or a store as well as a placeable, and not the placeable's
/// +0x618. Here: the container OpenInventory opened, while it is still there, with that byte.
pub(crate) fn handle_message_show_container_gui_message(w: &paragon_core::World) -> Option<(u32, bool)> {
    w.interface
        .open_container
        .filter(|c| w.get(*c).is_some())
        .map(|c| (c, w.interface.open_container_can_add))
}

fn refresh_tree(
    mut selection_changes: MessageReader<SelectionChanged>,
    tree: Res<SharedTree>,
    mut world: ResMut<ScriptWorld>,
    install: Res<Install>,
    talks: Res<Talks>,
    mut cache: Local<std::collections::HashMap<i32, Slot>>,
    mut area_names: Local<(String, String)>,
    portraits: Res<crate::ui::portrait::PortraitNames>,
    dialogue: Res<crate::conversation::dialogue::Dialogue>,
    held: Res<crate::conversation::dialogue::RepliesHeld>,
    cutscenes: Res<crate::conversation::cutscene::Cutscenes>,
    mut item_names: Local<ItemCache>,
    mut last_container: Local<Option<u32>>,
    time: Res<Time>,
    mut load_screen: ResMut<crate::ui::loadscreen::LoadScreen>,
    mut names: Local<(
        std::collections::HashMap<String, Option<String>>,
        std::collections::HashMap<i32, String>,
        std::collections::HashMap<String, i32>,
        std::collections::HashMap<i32, String>,
    )>,
) {
    let (creature_names, class_names, tints, race_names) = &mut *names;
    let w = &world.0;
    let mut tree = tree.0.lock().unwrap();
    tree.hero = w.hero();
    tree.partyless = w.get(w.party()).is_none();
    if tree.names != w.party_state.names {
        tree.names.clone_from(&w.party_state.names);
    }
    // The area's display name: the .are's own Name field, a strref in the talk table (lib-agent-2); -1, 0 or a failed
    // lookup is "", with no fallback to the tag.
    // (A level shown alone has the hero in no area: the last one made is the area shown.)
    let hero_area = w.get(w.get(w.hero()).map_or(0, |h| h.area));
    let area = hero_area.or_else(|| {
        w.ids()
            .into_iter()
            .rev()
            .find_map(|id| w.get(id).filter(|o| o.kind == paragon_core::ObjectType::Area))
    });
    if let Some(area) = area
        && area_names.0 != area.tag.to_ascii_lowercase()
    {
        let name = install
            .0
            .read(&format!("{}.are", area.tag.to_ascii_lowercase()))
            .ok()
            .and_then(|b| daolib_sys::Area::parse(&b).ok())
            .and_then(|a| a.name)
            .filter(|id| *id > 0)
            .and_then(|id| talks.string(id))
            .unwrap_or_default();
        *area_names = (area.tag.to_ascii_lowercase(), name);
    }
    tree.area = area_names.1.clone();
    tree.game_mode = w.interface.game_mode;
    tree.saving_enabled = paragon_core::screens::saving_enabled(w);
    tree.completion = w.interface.completion;
    tree.loading_up = load_screen.up;
    tree.loading_text.clone_from(&load_screen.text);
    tree.loading_outro = load_screen.outro;
    tree.loading_light = load_screen.kind == crate::ui::loadscreen::Kind::Light;
    tree.loading_map = load_screen.kind == crate::ui::loadscreen::Kind::WorldMap;
    load_screen.world_map = tree.map_movie && tree.up(Screen::WorldMap);
    if tree.loading_closed {
        load_screen.closed = true;
    }
    if !load_screen.up {
        tree.loading_closed = false;
    }
    let cut_runs_on = cutscenes.playing.as_ref().is_some_and(|p| p.runs_on_past_voice());
    tree.conversation = dialogue.shown(&talks, held.0, cut_runs_on, time.elapsed_secs());
    if let Some(c) = &tree.conversation
        && c.responses.iter().any(|(_, icon)| *icon != 0)
    {
        debug!("gui: reply icons {:?}", c.responses);
    }
    // The loot panel's container and its canAdd: what OpenInventory opened, while it is still there.
    let shown = handle_message_show_container_gui_message(w);
    let open = shown.map(|(c, _)| c);
    // A container opened anew: the movie's own write of GUIInventory.ShowContainer 0 at its last close (Container.as:88)
    // is the engine's to replace, as OpenInventory sets it again; kept, it hid every later container (the equipment page,
    // no Take All).
    if open.is_some() && tree.container.as_ref().map(|c| c.id) != open {
        tree.written.remove("GUIInventory.ShowContainer");
    }
    tree.container = shown.map(|(c, can_add)| {
        let o = w.get(c);
        // GUIInventory's ContainerView is a FilteredGroupedItemView too (+0x21C): no tab's filter, the container's own
        // location's sort 0 (0x007FB570).
        let items = paragon_core::panels::item_list::refresh(
            w.backpack(c)
                .iter()
                .filter_map(|&i| item_view(w, &install.0, &talks, &mut item_names, i))
                .collect(),
            paragon_core::panels::item_list::ItemFilter::All,
            &w.recipes,
            0,
            false,
        );
        crate::ui::tree::ContainerView {
            id: c,
            tag: o.map_or_else(String::new, |o| o.tag.clone()),
            // Its name: the scripts' (SetName), else its template's (.utp LocName, as the game shows it).
            name: o
                .and_then(|o| {
                    o.strings.get("name").cloned().or_else(|| {
                        Some(item_names.placed_name(
                            &o.resref,
                            "utp",
                            |b| {
                                let g = Placeable::parse(b).ok()?;
                                talks.text_of(|strings| g.loc_text(PlaceableLoc::LocName, strings))
                            },
                            &install.0,
                        ))
                    })
                })
                .unwrap_or_default(),
            items,
            can_add,
        }
    });
    // PARAGON_GUI_FAKE_LOOT: a chest of two items and a backpack of two, for looking at the loot panel without a world.
    if fake_loot() && tree.container.is_none() {
        let item = |id: u32, name: &str, icon: &str| crate::ui::tree::ItemView {
            id,
            tag: name.to_owned(),
            name: name.to_owned(),
            icon: icon.to_owned(),
            base_item: 29,
            stack: 1,
            ..Default::default()
        };
        tree.container = Some(crate::ui::tree::ContainerView {
            id: 1,
            tag: "chest".into(),
            name: "Chest".into(),
            items: vec![item(10, "Shaper's Amulet", "ico_amulet"), item(11, "Belt", "ico_belt")],
            can_add: true,
        });
    }
    // The backpack's entries against its limit (Party.BackpackSize and BackpackMaxSize, 0x0063AEA8, 0x0063AF2B): the
    // plot items and copper are in locations of their own, and SetMaxInventorySize moves the limit.
    tree.backpack = (
        w.backpack_entries(w.party()),
        usize::try_from(w.max_slots(w.party())).unwrap_or(0),
    );
    tree.backpack_items = if fake_loot() {
        (0..9)
            .map(|i| crate::ui::tree::ItemView {
                id: 100 + i,
                name: format!("Item {i}"),
                icon: "ico_amulet".into(),
                base_item: 29,
                stack: 1,
                ..Default::default()
            })
            .collect()
    } else if tree.container.is_some() || matches!(tree.screen, Screen::Inventory | Screen::Store) {
        let category = tree.category;
        let store_up = tree.screen == Screen::Store;
        let items: Vec<crate::ui::tree::ItemView> = w
            .backpack(w.party())
            .iter()
            .filter_map(|&i| item_view(w, &install.0, &talks, &mut item_names, i))
            // A store buys no plot item (its pack list is the backpack's other items).
            .filter(|i| !(store_up && i.plot))
            .collect();
        paragon_core::panels::item_list::refresh(
            items,
            paragon_core::panels::item_list::ItemFilter::from_key(category),
            &w.recipes,
            tree.sort,
            false,
        )
    } else {
        Vec::new()
    };
    // The store screen's store: what OpenStore opened, its stock under the same tabs.
    let (store_up, category) = (tree.screen == Screen::Store, tree.category);
    tree.store = w.interface.store.filter(|s| w.get(*s).is_some() && store_up).map(|s| {
        let (markup, markdown) = paragon_core::store::marks(w, s);
        let o = w.get(s);
        let name = o
            .and_then(|o| {
                o.strings.get("name").cloned().or_else(|| {
                    Some(item_names.placed_name(
                        &o.resref,
                        "utm",
                        |b| {
                            let g = Store::parse(b).ok()?;
                            talks.text_of(|strings| g.name_text(strings))
                        },
                        &install.0,
                    ))
                })
            })
            .unwrap_or_default();
        crate::ui::tree::StoreView {
            id: s,
            name,
            markup,
            markdown,
            // A store's own location keeps the sort mode 0 (no message sets it), so its list is always by type.
            items: paragon_core::panels::item_list::refresh(
                w.backpack(s)
                    .iter()
                    .filter_map(|&i| item_view(w, &install.0, &talks, &mut item_names, i))
                    .collect(),
                paragon_core::panels::item_list::ItemFilter::from_key(category),
                &w.recipes,
                0,
                false,
            ),
        }
    });
    // GUIItemUpgrade::OnShow (0x00730280) fills the two lists, the members' stored (inactive weapon set) item ids, and Close
    // (0x00730440) empties them; here they are made while the screen is up and dropped with it.
    // The item upgrade's lists (upgrade.rs): the backpack in its own order, and the items of the weapon sets of each creature of the
    // party pool, in the pool's order (`OnShow` walks CCParty +0x244), each with its owner.
    tree.upgrade = tree.up(Screen::ItemUpgrade).then(|| {
        let backpack = w
            .backpack(w.party())
            .iter()
            .filter_map(|&i| item_view(w, &install.0, &talks, &mut item_names, i))
            .collect();
        let mut inactive = Vec::new();
        for id in paragon_core::party_pool(w) {
            let Some(o) = w.get(id) else { continue };
            let active = o.state.get("weapon_set").copied().unwrap_or(0);
            for (&(set, _), &item) in &o.weapon_sets {
                if set != active
                    && let Some(v) = item_view(w, &install.0, &talks, &mut item_names, item)
                {
                    inactive.push((v, id));
                }
            }
        }
        crate::ui::upgrade::UpgradeView { backpack, inactive }
    });
    tree.money = w
        .get(w.party())
        .and_then(|p| p.state.get("money").copied())
        .unwrap_or(0);
    if fake_loot() {
        tree.money = 50_425;
    }
    if let Some(c) = &tree.container
        && *last_container != Some(c.id)
    {
        info!(
            "gui: loot panel: {} {:?}, {} items, {} in the backpack",
            c.tag,
            c.name,
            c.items.len(),
            tree.backpack_items.len()
        );
    }
    *last_container = tree.container.as_ref().map(|c| c.id);
    tree.subtitle = cutscenes
        .subtitle(tree.subtitles)
        .and_then(|id| talks.string(id))
        .unwrap_or_default();
    // PARAGON_GUI_TEXT=<text, with \r and \n written out>: the fixed tooltip's text, for looking at how a movie draws one.
    if let Ok(text) = std::env::var("PARAGON_GUI_TEXT") {
        tree.written
            .insert("GUI.TooltipText".into(), text.replace("\\r", "\r").replace("\\n", "\n"));
    }
    let screen_up = tree.any_screen() || tree.container.is_some();
    // What the party bar says a command is (`Party.Members.<n>.CurrentAction` and `CurrentActionIcon`, the portraits'
    // party action beside each portrait in combat, Portrait.as `UpdateCurrentCommand`), as the engine makes them:
    // `CCCreature::RefreshCommandDisplayStrings` (0x006AE550, called at 0x0062FF67 by `CCParty::UpdateMemberGuiStats`)
    // gives the current command's `Command::GetDisplayName` (0x00744A80) and `GetIconName` (0x00743B20), the first
    // waiting one's (the front of the queue list at +0x2CC) for `PendingAction`, and blank (the empty string) for none.
    // Both answer blank unless commands.gda's row (table 0x5E) of the command's type has DisplayInGUI (0x749A882A,
    // 0x00744AD0, 0x00743B5A). An ability's use (type 0x19, with its data) gives its abi_base row's name (NameStrRef,
    // 0x3273F70D, else "?(" and its Label, ")") and, with an item (the command's object 1, `GetItemById`), the item's
    // icon (`CCItem::GetIconName` 0x00743990, the +0x570 attribute) in place of the ability's Icon (0xBCDDB871); another
    // command its row's StrRef (0x406341BE, else "?(" Label ")") and Icon.
    let shown = |command: Option<&paragon_core::CommandData>, items: &mut ItemCache| -> (String, String) {
        let Some(c) = command else { return Default::default() };
        let cell = |table: i32, row: i32, column: &str| install.0.worksheet_cell(table, row, column).ok();
        let number = |table, row, column: &str| cell(table, row, column).and_then(|c| c.number());
        let text = |table, row, column: &str| cell(table, row, column).and_then(|c| c.text().map(str::to_owned));
        let mut icon = |item| item_view(w, &install.0, &talks, items, item).map(|item| item.icon);
        paragon_core::views::command_strings(c, &number, &text, &|string| talks.string(string), &mut icon) // 0x006AE58A, 0x006AE5C0, 0x00743BC8
    };
    // The bar `CCParty::RebuildBar` builds (0x00635B60), called at 0x0063623B by `SetPartyLeader` and at 0x006373B5 by `OnSelectionChanged`.
    let bar = paragon_core::party_bar(w); // 0x0063623B, 0x006373B5
    let ids = bar.members.clone();
    let data = crate::scripting::install_data::InstallData::new(&install.0, Some(&talks));
    let mut view = |id: u32| -> Option<Member> {
        let o = w.get(id)?;
        let mut attributes = std::collections::HashMap::new();
        let mut bases = std::collections::HashMap::new();
        // Every property the creature has, and the two bars (7 health, 8 mana or stamina).
        let mut properties: Vec<i32> = o.properties.keys().map(|(p, _)| *p).collect();
        properties.extend([7, 8]);
        properties.extend(paragon_core::property_ids(w));
        properties.sort_unstable();
        properties.dedup();
        // As the engine's producer fills each property's mirror (CCreatureStats 0x0071E300, DAOLib dev/GUI.md "A
        // creature's Attributes.<id>.<field> tokens"): Total for every kind; an attribute's Base and Modifier; a
        // depletable's Current and Modifier; a field it does not write reads 0.
        for p in properties {
            let value = |kind| paragon_core::property(w, id, p, kind);
            let total = value(1);
            let (current, base, modifier) = match paragon_core::property_kind(w, p) {
                1 => (0.0, value(2), value(4)),
                3 => (value(3), 0.0, value(4)),
                2 => (0.0, 0.0, 0.0),
                // A property with no row in properties.gda (the rows are read at the world's start, as
                // `CreatureProperties::LoadDefinitions` 0x007964F0 reads them): the getters' own answers.
                _ => (value(3), value(2), value(4)),
            };
            attributes.insert(p, (current, total));
            bases.insert(p, (base, modifier));
        }
        let equipment = if screen_up {
            o.equipped
                .iter()
                .filter_map(|(slot, item)| Some((*slot, item_view(w, &install.0, &talks, &mut item_names, *item)?)))
                .collect()
        } else {
            Default::default()
        };
        // CCCreature 0x006ACBC0, which GuiExternal::CanLevelUpFromCharacterSheet 0x00713FE0 answers: attribute, skill or
        // talent points (properties 34, 35, 36), or a specialisation point (38) with a specialisation open (#302).
        let points: f32 = [34, 35, 36].iter().map(|p| paragon_core::property(w, id, *p, 1)).sum();
        let can_level_up =
            points > 0.0 || (paragon_core::property(w, id, 38, 1) > 0.0 && specialisation_open(w, &data, id));
        let layout = paragon_core::equipment_layout(&data, &o.tag); // 0x006A3EB0, called at 0x006AC064
        Some(Member {
            bases,
            quickbar_locked_out: paragon_core::quickbar_locked_out(w, id),
            // The command under way, and the first that waits (`PendingAction`: the game's showed an ability ordered
            // while the creature was knocked down; the queue's first, `std::list::front` of +0x2CC, 0x006AE550).
            action: shown(o.current.as_ref(), &mut item_names),
            pending: shown(o.commands.front(), &mut item_names),
            race: o.state.get("race").copied().unwrap_or(0),
            race_name: race_names
                .entry(o.state.get("race").copied().unwrap_or(0))
                .or_insert_with_key(|race| {
                    let name = install
                        .0
                        .worksheet_cell(paragon_core::views::RACES_TABLE, *race, "Name")
                        .ok()
                        .and_then(|c| c.number());
                    paragon_core::views::race_name(name, |strref| talks.string(strref)) // CALL 0x006A7D74 (CCCreature::SetRacialType)
                })
                .clone(),
            gender: o.state.get("gender").copied().unwrap_or(1),
            // `[[+0xC60]] == 1` (CCCombatData's state) as the floaty layer reads `IsInCombat` (floaty.rs): `combat_state` 1.
            // The token `InCombat` is the attribute at +0x624 (`CCCreature::InitMembers` 0x006B4DB4, named at 0x006B5297), which `SetCombatState`
            // (0x006AE0A0) sets to `state == 1` (0x006AE0D7 to 0x006AE0E9) with the state's own write.
            in_combat: o.state.get("combat_state").copied() == Some(1),
            ability_upkeep_cost: o.creature.ability_upkeep_cost,
            equipment_locked: o.state.get("can_change_equipment").copied() == Some(0),
            equipment_layout: layout.layout,
            can_switch_weapon_sets: layout.can_switch_weapon_sets,
            auto_level: o.state.get("auto_level").copied().unwrap_or(0) != 0,
            can_level_up,
            portrait_level_up: w.interface.can_level_up.contains(&id),
            equipment,
            weapon_set: o.state.get("weapon_set").copied().unwrap_or(0),
            abilities: o.abilities.clone(),
            tactics: paragon_core::tactics_of(w, id),
            effects: effect_icons(&o.effects, w.now, |kind| {
                use paragon_core::Data;
                data.m2da_int(136, "BConsiderHostile", kind, "").unwrap_or(0) != 0
            }),
            quickbar_locked: w.interface.quickbars.get(&id).is_some_and(|b| b.locked),
            id,
            name: creature_name(o, &install.0, &talks, creature_names),
            tag: o.tag.clone(),
            portrait: portraits.0.get(&id).cloned(),
            portrait_tint: crate::ui::portrait::member_tint(o.creature.portrait_background, || {
                *tints
                    .entry(o.tag.clone())
                    .or_insert_with_key(|tag| crate::ui::portrait::tint_of(&install.0, tag))
            }),
            attributes,
            // `Stats.ClassHasMana`: the stats' attribute +0x6C, which CCCreatureStats::SetClassHasMana (0x0071A070)
            // sets to cla_ (table 3) BUsesMana != 0 at the class's row whenever the class is set: the script crate's
            // rule (CanUseAbility's mana or stamina), the class being property 27's base.
            class_has_mana: paragon_core::uses_mana(Some(&data), paragon_core::property(w, id, 27, 2) as i32),
            // `Stats.ClassName`: the class's name, cla_ (table 3) NameStrRef of the class (property 27, its total) in the
            // talk table, set by CCCreatureStats's producer (0x0071E300) when the class changes (0x00719FC0).
            class_name: class_names
                .entry(paragon_core::property(w, id, 27, 1) as i32)
                .or_insert_with_key(|class| {
                    install
                        .0
                        .worksheet_cell(3, *class, "NameStrRef")
                        .ok()
                        .and_then(|c| c.number())
                        .and_then(|n| talks.string(n as u32))
                        .unwrap_or_default()
                })
                .clone(),
        })
    };
    tree.members = ids.iter().filter_map(|&id| view(id)).collect();
    tree.selectable_members = bar.selectable;
    tree.selected_count = bar.selected;
    // The creature the creation screen works on, which StartCharGen publishes as `CharGenCreature` (0x0066B0E0, its +0x18
    // under that token; DAOLib dev/CHARGEN.md, "The creature"): the hero, whom each of the screen's events changes at once.
    // Its tokens are a creature's own, read live, so the pages read the points the scripts left (`Attributes.34`, `35`,
    // `36`) and the attributes as each assignment changes them (AttributeAdjuster observes `Attributes.<n>.Total`).
    tree.chargen_creature = if tree.front_end == 1 { view(w.hero()) } else { None };
    let module_name = paragon_core::gui_external_get_current_module_name(w);
    if tree.module_name != module_name {
        tree.module_name = module_name;
    }
    let controlled = paragon_core::controlled(w);
    tree.in_camp = paragon_core::in_camp(w);
    // A selection's change makes the screens' creature the controlled one (`CCParty::OnSelectionChanged` 0x00637220 →
    // `SetSelectedChar`).
    // Every selection change does it, whether or not it moves control: the observer sets the `SelectedChar` token and
    // calls `SetSelectedChar(controlled)` at its end (0x00637430), so a follower picked with the arrows is dropped for the
    // controlled creature even where the first selected is the same.
    let selection_now = paragon_core::selection(w);
    let selection_changed = selection_changes.read().count() > 0;
    if tree.last_controlled != controlled || selection_changed {
        tree.last_controlled = controlled;
        tree.selected_char = None;
    }
    // Nobody controlled: no member is the selected one.
    let selected_id = tree.selected_char.unwrap_or(controlled);
    tree.selected = ids.iter().position(|&i| i == selected_id).unwrap_or(usize::MAX);
    tree.outsider = if tree.selected == usize::MAX {
        view(selected_id)
    } else {
        None
    };
    // The party's pool (+0x244), the tactics screen's per-follower targets and conditions, with their names.
    tree.pool = paragon_core::party_pool(w)
        .into_iter()
        .filter_map(|id| Some((id, creature_name(w.get(id)?, &install.0, &talks, creature_names))))
        .collect();
    // `GuiFSCommand::GetObjectNameByID` (0x007160B0) answers any object's name (`GetObjectById`, its +0xD4 attribute): the movie asks
    // for the objects a row's TargetID and ConditionID name, which a follower that left the pool may still be.
    tree.object_names = tree.pool.clone();
    for member in paragon_core::party_pool(w) {
        for e in w
            .get(member)
            .map_or_else(Vec::new, |o| o.creature.tactics.values().cloned().collect())
        {
            for id in [e.target_object, e.condition_object].into_iter().flatten() {
                if !tree.object_names.iter().any(|(n, _)| *n == id)
                    && let Some(o) = w.get(id)
                {
                    tree.object_names
                        .push((id, creature_name(o, &install.0, &talks, creature_names)));
                }
            }
        }
    }
    // The party's inventory, for the item list and `IsCommandValid`'s.
    tree.party_items = paragon_core::panels::tactics::party_items(w); // ListItems 0x007AF6C0, called at 0x007B0116
    tree.selection = selection_now;
    tree.hold = w.party_state.hold;
    tree.quickbar_locked = w.party_state.quickbar_locked;
    tree.quickbar_expand = w.party_state.quickbar_expand;
    tree.map_zoom = w.map_zoom;
    tree.legend_visible = w.legend_visible;
    tree.sort = w.party_state.backpack_sort;
    // The selected creature's quickbar (`SetSelectedChar` 0x0060C830 rebuilds it, 0x0071D4A0; the controlled one but for the
    // screens' arrows): its current bar's slots, as the party data's QuickSlots list is rebuilt from the
    // bar (0x0062E680: entry n of the list is the current bar's slot n, none for an empty one; read for #196), each slot's
    // ability row read once. An item slot shows its item (0x0062D760: SourceItem, its tag, name and template, and the item's
    // own icon in place of the ability's).
    let mut slots = vec![Slot::default(); paragon_core::QUICKSLOTS as usize];
    if let Some(bar) = w.interface.quickbars.get(&selected_id) {
        for (&(b, n), record) in &bar.slots {
            let (ability, item) = (record.ability, record.item);
            if b != bar.current || !(0..paragon_core::QUICKSLOTS).contains(&n) || ability == 0 {
                continue;
            }
            let mut slot = cache
                .entry(ability)
                .or_insert_with(|| ability_slot(&install.0, &talks, ability))
                .clone();
            // A gone item's slot keeps its copies (0x0062D760 rewrites them only while the item exists): the template's
            // icon and name, and a stack of 0, which the movie shows as a red "x0" (DAOLib dev/GUI.md:1714).
            let view = item_view(w, &install.0, &talks, &mut item_names, item).or_else(|| {
                let copy = record.is_item().then_some(record)?;
                Some(gone_item_view(&install.0, &talks, &mut item_names, item, copy))
            });
            if let Some(view) = view {
                slot.icon = view.icon.clone();
                slot.ref_template = w
                    .get(item)
                    .map(|o| o.resref.clone())
                    .or_else(|| record.is_item().then(|| record.template.clone()))
                    .unwrap_or_default();
                slot.source = Some(view);
            }
            slots[n as usize] = slot;
        }
    }
    // How much of its cooldown each ability has left (0 ready, (0,1] cooling), against the row's Cooldown seconds.
    let now = w.now;
    let cooling = |ability: i32, total: f32| -> f32 {
        let left = w.get(selected_id).map_or(0.0, |o| {
            o.creature
                .cooldowns
                .iter()
                .filter(|((a, _), _)| *a == ability)
                .map(|(_, end)| (end - now).max(0.0))
                .fold(0.0, f64::max)
        });
        if left <= 0.0 {
            0.0
        } else {
            (left as f32 / total.max(left as f32).max(0.001)).clamp(0.001, 1.0)
        }
    };
    tree.slots = slots
        .into_iter()
        .enumerate()
        .map(|(n, mut slot)| {
            slot.cooling = cooling(slot.ability, slot.columns.get("Cooldown").copied().unwrap_or(0.0));
            // The slot's ability instance's IsError and Error, as the quickbar's step last published them
            // (`PublishQuickslotReasons` 0x0071D2B0 through `SetInstanceError` 0x0062AFD0: IsError is Error other than -1).
            let error = w
                .interface
                .quickbars
                .get(&selected_id)
                .and_then(|bar| {
                    let record = bar.slots.get(&(bar.current, n as i32))?;
                    Some(bar.error(record.ability, &record.tag))
                })
                .unwrap_or(-1);
            slot.unusable = slot.ability != 0 && error != -1;
            slot.error = error;
            // The instance's Status, which Engine_SetModalAbilityGUI sets (the slot's ActiveHighlight).
            slot.status = w
                .get(selected_id)
                .filter(|_| slot.ability != 0)
                .map_or(0, |o| o.creature.ability_status(slot.ability));
            slot
        })
        .collect();
    // GUIInventory's backpack view's entries' `AbilityInstance` (`Refresh` 0x007FB9CB): the selected character's instance
    // (`GetAbilityGuiInfo` 0x00719A70) for each entry's ability and tag, read as the quickbar's slots read theirs.
    let instances = tree
        .backpack_items
        .iter()
        .map(|e| {
            let (ability, tag) = (e.instance_key.0, e.instance_key.1.as_str());
            let source = paragon_core::get_ability_gui_info(
                w,
                Some(&data as &dyn paragon_core::Data),
                selected_id,
                ability,
                tag,
            )?;
            let mut slot = cache
                .entry(ability)
                .or_insert_with(|| ability_slot(&install.0, &talks, ability))
                .clone();
            if let Some(view) = item_view(w, &install.0, &talks, &mut item_names, source) {
                slot.icon = view.icon.clone();
                slot.ref_template = w.get(source).map(|o| o.resref.clone()).unwrap_or_default();
                slot.source = Some(view);
            }
            slot.cooling = cooling(ability, slot.columns.get("Cooldown").copied().unwrap_or(0.0));
            let error = w
                .interface
                .quickbars
                .get(&selected_id)
                .map_or(-1, |bar| bar.error(ability, tag));
            slot.unusable = error != -1;
            slot.error = error;
            slot.status = w.get(selected_id).map_or(0, |o| o.creature.ability_status(ability));
            Some(slot)
        })
        .collect();
    tree.backpack_instances = instances;
    // `Refresh`'s write back (0x007FB8CF): an entry newly acquired through an item folded into it makes its own item so.
    let marked: Vec<crate::ui::tree::ItemView> = tree
        .backpack_items
        .iter()
        .chain(tree.container.iter().flat_map(|c| &c.items))
        .chain(tree.store.iter().flat_map(|s| &s.items))
        .filter(|e| {
            e.newly_acquired
                && w.get(e.id)
                    .and_then(|o| o.item.as_ref())
                    .is_some_and(|i| !i.newly_acquired)
        })
        .cloned()
        .collect();
    if !marked.is_empty() && !fake_loot() {
        paragon_core::panels::item_list::mark_newly_acquired(&mut world.0, &marked);
    }
}

/// A quickbar slot of an ability: its abi_base row's name, icon and the columns the movie reads.
fn ability_slot(install: &daolib_sys::Index, talks: &Talks, ability: i32) -> Slot {
    let number = |column: &str| {
        install
            .worksheet_cell(1, ability, column)
            .ok()
            .and_then(|c| c.number())
            .map(|n| n as f32)
    };
    let mut columns = std::collections::HashMap::new();
    for column in [
        "UseType",
        "AbilityType",
        "NameStrRef",
        "DescStrRef",
        "TooltipStrRef",
        "Cost",
        "CostUpkeep",
        "Cooldown",
    ] {
        if let Some(n) = number(column) {
            columns.insert(column, n);
        }
    }
    Slot {
        ability,
        name: number("NameStrRef")
            .and_then(|n| talks.string(n as u32))
            .unwrap_or_default(),
        icon: install
            .worksheet_cell(1, ability, "Icon")
            .ok()
            .and_then(|c| c.text().map(str::to_owned))
            .unwrap_or_default(),
        columns,
        ..Slot::default()
    }
}

/// PARAGON_GUI_FAKE_LOOT, read once.
fn fake_loot() -> bool {
    static FAKE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FAKE.get_or_init(|| std::env::var_os("PARAGON_GUI_FAKE_LOOT").is_some())
}

/// What an item template (`.uti`) gives the views: its name, icon and description.
#[derive(Clone, Default)]
struct TemplateTexts {
    name: Option<String>,
    icon: String,
    description: Option<String>,
}

/// What a base item (bitm_base) gives the views: the name and icon an item without its own has, the equipment slots'
/// mask, the store panel and the slots a rune fits.
#[derive(Clone, Default)]
struct BaseTexts {
    name: Option<String>,
    icon: String,
    slots: i32,
    panel: i32,
    rune_mask: i32,
}

/// What the views read from the archives and the tables, kept by template and by base item (each read once, not once a
/// frame for every item shown), and the names of containers and stores read from their templates.
#[derive(Default)]
pub(crate) struct ItemCache {
    templates: std::collections::HashMap<String, TemplateTexts>,
    bases: std::collections::HashMap<i32, BaseTexts>,
    placed: std::collections::HashMap<String, String>,
    restriction: std::collections::HashMap<i32, bool>,
}

impl ItemCache {
    fn template(&mut self, install: &daolib_sys::Index, talks: &Talks, resref: &str) -> &TemplateTexts {
        self.templates.entry(resref.to_owned()).or_insert_with(|| {
            let file = install
                .read(&format!("{resref}.uti"))
                .ok()
                .and_then(|b| Item::parse(&b).ok());
            TemplateTexts {
                name: file
                    .as_ref()
                    .and_then(|g| talks.text_of(|strings| g.loc_text(ItemLoc::LocalizedName, strings))),
                icon: file
                    .as_ref()
                    .and_then(|g| g.text(ItemText::Icon))
                    .map(|i| i.trim_end_matches(".dds").to_owned())
                    .unwrap_or_default(),
                description: file
                    .as_ref()
                    .and_then(|g| talks.text_of(|strings| g.loc_text(ItemLoc::Description, strings))),
            }
        })
    }

    /// Whether an item property is a restriction (itemprps `IPType`, hash 0x4FE5E973).
    fn is_restriction(&mut self, install: &daolib_sys::Index, property: i32) -> bool {
        *self.restriction.entry(property).or_insert_with(|| {
            install
                .worksheet_cell_hashed(107, property, 0x4FE5_E973)
                .ok()
                .and_then(|c| c.number())
                .is_some_and(|n| n as i32 == paragon_core::RESTRICTION)
        })
    }

    fn base(&mut self, install: &daolib_sys::Index, talks: &Talks, base_item: i32) -> &BaseTexts {
        self.bases.entry(base_item).or_insert_with(|| {
            let cell = |column: &str| install.worksheet_cell(6, base_item, column).ok();
            let number = |column: &str| cell(column).and_then(|c| c.number()).map_or(0, |n| n as i32);
            BaseTexts {
                name: cell("NameStrRef")
                    .and_then(|c| c.number())
                    .and_then(|n| talks.string(n as u32)),
                icon: cell("DefaultIcon")
                    .and_then(|c| c.text().map(str::to_owned))
                    .unwrap_or_default(),
                slots: number("EquippableSlots"),
                panel: number("StorePanel"),
                rune_mask: number("RuneSlots"),
            }
        })
    }

    /// The name a container or store's template gives it (`.utp` LocName, `.utm` name), read once; `read` makes it from
    /// the template's bytes.
    fn placed_name(
        &mut self,
        resref: &str,
        extension: &str,
        read: impl FnOnce(&[u8]) -> Option<String>,
        install: &daolib_sys::Index,
    ) -> String {
        self.placed
            .entry(format!("{resref}.{extension}"))
            .or_insert_with(|| {
                install
                    .read(&format!("{resref}.{extension}"))
                    .ok()
                    .and_then(|b| read(&b))
                    .unwrap_or_default()
            })
            .clone()
    }
}

/// An item as the inventory movie reads it: its name and icon from its template (`.uti`: Name, Icon), else its base item's
/// (bitm_base's NameStrRef and DefaultIcon).
fn item_view(
    w: &paragon_core::World,
    install: &daolib_sys::Index,
    talks: &Talks,
    cache: &mut ItemCache,
    id: u32,
) -> Option<crate::ui::tree::ItemView> {
    let o = w.get(id)?;
    let data = o.item.as_ref()?;
    let template = cache.template(install, talks, &o.resref).clone();
    let base = cache.base(install, talks, data.base_item).clone();
    let name = template.name.or(base.name).unwrap_or_else(|| o.tag.clone());
    let icon = if template.icon.is_empty() {
        base.icon
    } else {
        template.icon
    };
    let restrictions = data
        .props
        .properties
        .iter()
        .copied()
        .filter(|&p| cache.is_restriction(install, p))
        .collect();
    Some(crate::ui::tree::ItemView {
        id,
        tag: o.tag.clone(),
        name,
        description: template.description.unwrap_or_default(),
        slots: base.slots,
        panel: base.panel,
        sub_group: data.sub_group,
        material: data.material,
        properties: data.props.properties.clone(),
        powers: data.props.powers.clone(),
        restrictions,
        indestructible: data.indestructible,
        default_ammo: data.made,
        ability: data.ability,
        irremovable: data.irremovable,
        icon,
        base_item: data.base_item,
        stack: data.stack,
        cost: data.value,
        unique: data.unique,
        damaged: data.damaged,
        plot: data.plot,
        store_flag: data.trade,
        newly_acquired: data.newly_acquired,
        stacking_group: data.props.stacking_group as i32,
        recipe: data.props.crafting_recipe,
        group_size: 0,
        instance_key: Default::default(),
        infinite: data.props.infinite,
        rune_mask: base.rune_mask,
        runes: data
            .runes
            .iter()
            .map(|&r| item_view(w, install, talks, cache, r))
            .collect(),
    })
}

/// A quickbar slot's item that is gone, from the copies the slot keeps (its tag and template): the template's icon and
/// name, a stack of 0.
fn gone_item_view(
    install: &daolib_sys::Index,
    talks: &Talks,
    cache: &mut ItemCache,
    id: u32,
    copy: &paragon_core::QuickSlot,
) -> crate::ui::tree::ItemView {
    let template = cache.template(install, talks, &copy.template).clone();
    crate::ui::tree::ItemView {
        id,
        tag: copy.tag.clone(),
        name: template.name.unwrap_or_else(|| copy.tag.clone()),
        icon: template.icon,
        stack: 0,
        ability: -1,
        ..Default::default()
    }
}

/// A take that did not fit tells the inventory movie to flash its full overlay (`Inventory.FlashFullOverlay`, the
/// strings 0xB0F4C8 and 0xB0F4B4 sent by 0x004D20C0 from `CCCreature::HandleMessage` 0x006A1FD0 and 0x006A70E0; the
/// movie ignores the message argument). The container's own take (0x0074FCC0) sends none.
fn flash_if_full(tree: &SharedTree, failed: bool) {
    if failed {
        tree.0
            .lock()
            .unwrap()
            .invokes
            .push(Invoke::new("inventory", "Inventory", "FlashFullOverlay"));
    }
}

/// A table cell as the interface's `Gui_Get2DACellAsString` (0x0051C580) writes it, by its column's type: an int (type 1,
/// `IntToString`, `%d`) or a bool (type 3, 0 or 1) in decimal, a float (type 2, `FloatToString`,
/// `%f`, 0x0051C603; type 2 reads the float through the M2DA's float slot, 0x0051C5DF) with six decimals, a string or resource (types 0 and 4) as it is; the M2DA forms
/// (`GetM2DAValue*`, `number`) answer a number as a number. The type is the cell's own, as the table's rows hold it; a cell of
/// no type (the exe's "any other type", 0x0051C646) writes nothing.
fn cell_as_string(
    install: &daolib_sys::Index,
    table: i32,
    row: i32,
    column: u32,
    cell: &daolib_sys::Cell,
    number: bool,
) -> Option<ExternalValue> {
    match (cell.number(), cell.text()) {
        (Some(v), _) if number => Some(ExternalValue::Number(v)),
        (Some(v), _) => Some(ExternalValue::String(paragon_core::number_text(
            v,
            install.worksheet_cell_is_float(table, row, column),
        ))),
        (_, Some(t)) => Some(ExternalValue::String(t.to_owned())),
        _ => None,
    }
}

/// The steps `FirstPrereqOf` gives `FindPrereqRoot` (`PUSH 0x14` at 0x00716029).
const FIRST_PREREQ_OF_STEPS: i32 = 20;

/// `GuiFSCommand::FirstPrereqOf` 0x00715F70, "<ability>": the base of the ability's line,
/// `GuiAbilityRecords::FindPrereqRoot(id, 20)` 0x0062CD20 ([`paragon_core::prereq_root`]), the unsigned id the movie gets
/// back as a number (0x0071603A..0x00716040). The id comes from a stream's `operator>>` as an unsigned int (0x00716020),
/// which leaves its preset 0 (0x00716018) when it finds no number, so it answers 0's line.
pub(crate) fn first_prereq_of(data: &dyn paragon_core::Data, args: &str) -> u32 {
    let id = paragon_core::read_unsigned(&mut { args }).unwrap_or(0);
    paragon_core::prereq_root(data, id, FIRST_PREREQ_OF_STEPS)
}

/// `GuiFSCommand::SetCursor` 0x0051C420: the movie's cursor (+0xE4, 0x0051C474) becomes the command's whole argument as it
/// is, empty included, in place of what it last asked for; no other movie's is touched and nothing is answered.
pub(crate) fn gui_fs_command_set_cursor(tree: &mut Tree, movie: &str, args: &str) {
    tree.cursors.insert(movie.to_owned(), args.to_owned());
}

/// `GuiFSCommand::QuitGame` 0x0051BB50: `EclipseGame::Shutdown` (0x004031F0) on the game, whatever the arguments, nothing
/// answered. The exit is asked for ([`quit_asked`] sends the app's exit, with the exit code 0 `s_exitCode` holds,
/// 0x004031FF), and the profile is written on it (`profile::write_at_exit`, 0x004031FA → 0x0048A030).
pub(crate) fn gui_fs_command_quit_game(tree: &mut Tree) {
    tree.quit = true;
}

/// `GuiExternal::SendMessage` 0x0051C800: with a value and the first a string (0x0051C829, 0x0051C832), the message
/// `BuildSendMessage` makes of them (0x0051C83B; messages.rs `from_values`), if it makes one (0x0051C855, 0x0051C859), is
/// handed to `send` before the call returns (`Messages::Send` 0x004D20C0 at 0x0051C85D, which runs the handler inside the
/// call); the function is void, so nothing is answered. Left: the release of the exe's message (0x0051C87C; the text is
/// dropped here), and `BuildSendMessage`'s token for the path before the last dot (0x00524EEB..0x00524F08: no message
/// without a token and its target), which Paragon's handlers do not have: they take their target from the text.
pub(crate) fn gui_external_send_message(args: &[ExternalValue], send: impl FnOnce(&str)) -> ExternalValue {
    if let Some(message) = crate::ui::messages::from_values(args) {
        send(&message);
    }
    ExternalValue::Undefined
}

/// `GuiFSCommand::SetValue` 0x0051BD40: the path up to the first space, the rest the value (with no space both the whole
/// argument; core's `gui_fs_command_set_value`), set on the attribute (nothing for a path the tree lacks); nothing is
/// answered. What a player's or party's attribute needs on the main thread is the message returned (`message`).
pub(crate) fn gui_fs_command_set_value(tree: &mut Tree, args: &str) -> Option<String> {
    let (path, value) = paragon_core::gui_fs_command_set_value(args);
    set_attribute(tree, path, value)
}

/// `GuiFSCommand::SetValueUnicode` 0x0051F6E0: the UTF-8 argument, to its first NUL, cut as `SetValue` cuts it and the
/// value decoded to 16-bit units (core's `gui_fs_command_set_value_unicode`), set on the attribute as
/// [`gui_fs_command_set_value`] sets it (slot +0x28, 0x0051F872; nothing for a path the tree lacks); nothing is answered.
pub(crate) fn gui_fs_command_set_value_unicode(tree: &mut Tree, args: &str) -> Option<String> {
    let (path, value) = paragon_core::gui_fs_command_set_value_unicode(args);
    set_attribute(tree, path, &value)
}

/// The attribute the path names set from the value (the slot +0x28 that `SetValue` 0x0051BD40 calls at 0x0051BDED and
/// `SetValueUnicode` 0x0051F6E0 at 0x0051F872). What a player's or party's attribute needs on the main thread is the
/// message returned (`message`).
fn set_attribute(tree: &mut Tree, path: &str, value: &str) -> Option<String> {
    // A number attribute takes NaN (a layout not yet made) as 0.
    let value = if value == "NaN" { "0" } else { value };
    // The tactics screen's rows are the creature's own (gui_tactics.rs), written through.
    if let Some(rest) = path.strip_prefix("GUI.SelectedChar.Tactics.") {
        let rest: Vec<&str> = rest.split('.').collect();
        let selected = tree.selected;
        let id = tree.members.get(selected).map(|m| m.id);
        if let Some(t) = tree.members.get_mut(selected).and_then(|m| m.tactics.as_mut())
            && crate::ui::tactics::set(t, &rest, value)
        {
            tree.tactics_written = id;
            return None;
        }
    }
    if matches!(path, "Player.MapZoom" | "Player.LegendVisible") {
        // The player's attributes (CCPlayer +0x64 and +0x74, saved as 16295 and 16296), which the map's
        // movie sets (Map.as), set on the main thread (`message`) and read back through the tree.
        if path == "Player.MapZoom" {
            tree.map_zoom = value.parse().unwrap_or(tree.map_zoom);
        } else {
            tree.legend_visible = matches!(value, "true" | "1");
        }
        return Some(format!("{path} {value}"));
    }
    if matches!(path, "Party.QuickbarLocked" | "Party.QuickbarExpandValue") {
        // The party's attributes (CCParty +0x94 and +0xB4, saved as 16292 and 16310), set on the main
        // thread (`message`) and read back through the tree.
        if path == "Party.QuickbarLocked" {
            tree.quickbar_locked = matches!(value, "true" | "1");
        } else {
            tree.quickbar_expand = value.parse().unwrap_or(0.0);
        }
        return Some(format!("{path} {value}"));
    }
    if path == "Party.HoldPositions" {
        // The party's own value, set on the main thread (`message`), read back through the tree.
        tree.hold = matches!(value, "true" | "1");
        return Some(format!("Party.HoldPositions {value}"));
    }
    if let Some(name) = path.strip_prefix("GUIJournal.") {
        // The scene's own attributes; a name it has not is the engine's missing path, which takes nothing.
        tree.journal_scene.set(name, value);
    } else if !crate::ui::approval::set(&mut tree.alerts, path, value) {
        // The Background slider's setter also writes the party hero (0x007FF450), on the main thread (`message`).
        let message = crate::ui::portrait::background_set(tree, path, value)
            .map(|v| format!("{} {v}", crate::ui::portrait::BACKGROUND_SET));
        tree.written.insert(path.to_owned(), value.to_owned());
        return message;
    }
    None
}

/// A new movie's cursor: `GuiMovie::GuiMovie` 0x0051A040 makes +0xE4 the string L"standard" (0x00AE01F0, pushed at
/// 0x0051A15C).
pub(crate) const GUI_MOVIE_CURSOR: &str = "standard";

/// `GuiMovie::GuiMovie` 0x0051A040, the record `OpenMovie` 0x00514B10 makes around a view it has just made. The movie's
/// cursor (+0xE4) starts as [`GUI_MOVIE_CURSOR`] (0x0051A15C), whatever a movie of that name closed before had asked for,
/// and the view is told three things before its first frame, in this order: `_root.Filename`, the movie's name as a string
/// (0x0051A24E), then `_root.OriginalStageWidth` and `_root.OriginalStageHeight` as numbers (0x0051A28D, 0x0051A2AF),
/// the movie's own stage size, which `OpenMovie` reads from the movie's definition (0x00514BAA, 0x00514BB9), not the
/// window's. The answer is those three, for the view's making.
///
/// Left to Rust and to what Paragon already has: the view's reference count (0x0051A091, 0x0051A2C7), which `Movie::gui`
/// owns; the fields only other functions read (0x0051A098..0x0051A0C3, 0x0051A109, 0x0051A17A..0x0051A186) and the empty
/// containers (0x0051A0C6..0x0051A157); the screen-sized render target of a movie whose flags have bit 0 (0x0051A1C6),
/// where every movie here draws into its own image of the view's size (`Movie::image`); the view's user data and the
/// call after it (0x0051A1FD, 0x0051A207), for which `Hook` carries the movie's name; and the name's narrowing
/// (0x0051A212).
pub(crate) fn gui_movie(tree: &mut Tree, name: &str, stage: (u32, u32)) -> [(String, InitValue); 3] {
    tree.cursors.insert(name.to_owned(), GUI_MOVIE_CURSOR.to_owned());
    [
        ("_root.Filename".to_owned(), InitValue::Str(name.to_owned())),
        ("_root.OriginalStageWidth".to_owned(), InitValue::Int(stage.0 as i32)),
        ("_root.OriginalStageHeight".to_owned(), InitValue::Int(stage.1 as i32)),
    ]
}

/// The engine's side of a movie.
struct Hook {
    install: Arc<daolib_sys::Index>,
    talks: Talks,
    tree: Arc<Mutex<Tree>>,
    calls: Arc<Mutex<Vec<String>>>,
    messages: Arc<Mutex<Vec<String>>>,
    /// The interface sounds the movie asked for (`PlayGUISound`).
    sounds: crate::audio::gamesound::InterfaceSounds,
    /// The movie's context fscommands, for the input's groups (input/contexts.rs).
    contexts: crate::input::contexts::ContextCommands,
    movie: String,
    /// `dialog_tags` (table 143): DialogTag, MarkupTag, in row order.
    tags: Vec<(String, String)>,
    /// The tactics tables the tactics screen's lists are made from, read on its first ask.
    tactics: crate::ui::tactics::Tables,
    /// What the movie's call may reach (see [`Lend`]).
    lend: Lend,
    /// The movie's time scale (`GuiMovie` +0x30), shared with its [`Movie`], whose step runs at it.
    time_scale: Arc<Mutex<f32>>,
    /// How many `AdvanceFrame`s have stepped the movie (`GuiMovie` +0x104, 0 as it is made: a new player, a new hook).
    advanced: i32,
    /// The steps its `AdvanceFrame`s asked for, shared with its [`Movie`], which takes them after its step.
    advances: Arc<Mutex<Vec<f32>>>,
}

impl Hook {
    fn log(&self, line: String) {
        debug!("gui {}: {line}", self.movie);
        self.calls.lock().unwrap().push(line);
    }

    /// The text of the attribute a `GetValue`/`GetString`/`GetNumber` path names (`TokenManager::Find` 0x005C6E80), none
    /// for a path the tree lacks, which is logged the first time it is asked for.
    fn tree_value(&self, name: &str, path: &str) -> Option<String> {
        let mut tree = self.tree.lock().unwrap();
        let text = tree.get(path);
        if text.is_none() && tree.missing.insert(path.to_owned()) {
            drop(tree);
            self.log(format!("{name} {path}: nothing"));
        }
        text
    }

    /// A movie's message sent (`Messages::Send` 0x004D20C0), by the fscommand's text or `GuiExternal::SendMessage`'s
    /// values (0x0051C800) made into the same text.
    fn send_message(&mut self, message: &str) {
        // The tactics screen's own messages, taken as they are sent: the movie reads the rows straight after.
        crate::ui::tactics::make(&mut self.tactics, &self.install);
        if crate::ui::tactics::hook_message(
            &mut self.tree.lock().unwrap(),
            &self.tactics,
            Some(&self.install),
            message,
        ) {
            return;
        }
        // Answered as it is sent, as the engine's `Messages::Send` is: the movie reads the result on its next line.
        let tree = SharedTree(self.tree.clone());
        let handled = self.lend.with(|lent| {
            dispatch(
                &mut Cx {
                    tree: &tree,
                    world: &mut lent.world,
                    install: &self.install,
                    cache: &mut lent.cache,
                    talks: &self.talks,
                    job: &mut lent.job,
                    chargen: &mut lent.chargen,
                },
                message,
            )
        });
        if handled != Some(true) {
            self.messages.lock().unwrap().push(message.to_owned());
        }
    }
}

impl Host for Hook {
    fn fscommand(&mut self, name: &str, args: &str) -> Option<Reply> {
        match name {
            // "<id> ...": the talk table's string, empty for an id it lacks (`GuiFSCommand::GetTlkString` 0x0051EAE0, core's
            // `gui_fs_command_get_tlk_string`: the id up to the first space, the rest unread).
            "GetTlkString" => {
                let mut id = 0;
                let text = paragon_core::gui_fs_command_get_tlk_string(args, |i| {
                    id = i;
                    self.talks.string(i)
                });
                // The options movie's labels of what Paragon does not act on say so.
                let text = if self.movie == "optionsmenu" {
                    paragon_core::panels::options::annotate(id, text)
                } else {
                    text
                };
                Some(ExternalValue::String(text).into())
            }
            // "<table>": how many rows the table has, 0 with no such table (the table is its m2da number;
            // `GuiFSCommand::GetNum2DARows` 0x0051C4B0, core's `gui_fs_command_get_num_2da_rows`; `GetNumM2DARows`
            // shares its code).
            "GetNum2DARows" | "GetNumM2DARows" => {
                let rows = paragon_core::gui_fs_command_get_num_2da_rows(args, |table| {
                    self.install.worksheet_rows(table).ok().map(|r| r.len())
                });
                Some(ExternalValue::Number(rows).into())
            }
            // "<table> <row> <column>" as core reads each form (`gui_fs_command_cell_ask`: `Get2DAValueByColumnName` 0x00521320,
            // `ByRowIndexColumnName` 0x00521120, `ByRowIndexColumnHash` 0x00520F80, `GetM2DAValueByIndex` 0x00520870). The
            // cell is written by its column's type ([`cell_as_string`]); a table, row or column not found answers the empty
            // string (type 5 always: 0x005210B4), the M2DA form null (type 1, preset at 0x00520945).
            "Get2DAValueByColumnName"
            | "Get2DAValueByRowIndexColumnHash"
            | "Get2DAValueByRowIndexColumnName"
            | "GetM2DAValueByIndex" => {
                let ask = paragon_core::gui_fs_command_cell_ask(name, args)?;
                let found = (|| {
                    let row = if ask.row_is_index {
                        *self
                            .install
                            .worksheet_rows(ask.table)
                            .ok()?
                            .get(usize::try_from(ask.row).ok()?)?
                    } else {
                        ask.row
                    };
                    let hash = match ask.column {
                        paragon_core::CellColumn::Name(name) => daolib_sys::gda_column_hash(name),
                        paragon_core::CellColumn::Hash(hash) => hash,
                    };
                    let cell = self.install.worksheet_cell_hashed(ask.table, row, hash).ok()?;
                    cell_as_string(&self.install, ask.table, row, hash, &cell, ask.typed)
                })();
                let missing = if ask.typed {
                    ExternalValue::Null
                } else {
                    ExternalValue::String(String::new())
                };
                Some(found.unwrap_or(missing).into())
            }
            // "<table> <row index> <column index or name>" (`Get2DAValueByIndex` 0x005215D0, through
            // `Gui_Get2DACellAsString` 0x0051C580). The cell is written by its column's type ([`cell_as_string`]).
            "Get2DAValueByIndex" => {
                let mut p = args.split_whitespace();
                let table: i32 = p.next()?.parse().ok()?;
                let row: i64 = p.next()?.parse().ok()?;
                let column = p.next()?;
                let row = *self
                    .install
                    .worksheet_rows(table)
                    .ok()?
                    .get(usize::try_from(row).ok()?)?;
                let hash = match column.parse::<i64>() {
                    Ok(i) => *self
                        .install
                        .worksheet_columns(table)
                        .ok()?
                        .get(usize::try_from(i).ok()?)?,
                    Err(_) => daolib_sys::gda_column_hash(column),
                };
                let cell = self.install.worksheet_cell_hashed(table, row, hash).ok()?;
                // The exe's call of `Gui_Get2DACellAsString` (from `Get2DAValueByIndex`).
                let text = cell_as_string(&self.install, table, row, hash, &cell, false); // 0x005216CC
                Some(text?.into())
            }
            // "<table> <row> <column hash>": a cell of the table (a worksheet), its text; the numbers as the game writes them
            // (`Get2DAValue` 0x00520D30, `GetM2DAValue` 0x00520AD0, [`cell_as_string`]).
            "Get2DAValue" | "GetM2DAValue" => {
                let n: Vec<i64> = args.split_whitespace().filter_map(|a| a.parse().ok()).collect();
                let [table, row, column] = n.as_slice() else {
                    return None;
                };
                let (table, row, column) = (*table as i32, *row as i32, *column as u32);
                let cell = self.install.worksheet_cell_hashed(table, row, column).ok()?;
                // `Get2DAValue` writes the float with `FloatToString` itself.
                let text = cell_as_string(&self.install, table, row, column, &cell, name == "GetM2DAValue"); // 0x00520EA5
                Some(text?.into())
            }
            // The markup the designers wrote (`<header>`, `<b>`...; FS `ReplaceDesignerTags` 0x0051F410, EI 0x0051F2F0) turned into what a text field takes: left as it is,
            // the text fields' own HTML takes it.
            "ReplaceDesignerTags" => {
                let text = self
                    .tree
                    .lock()
                    .unwrap()
                    .replace_designer_tags(args, &self.tags, |id| self.talks.string(id));
                self.log(format!("ReplaceDesignerTags {args:?} -> {text:?}"));
                // The `<img>` the tooltips' header ends with (FloatingTooltip.as: HTML_HEADER_CLOSE) stays: Paragon's Ruffle (the
                // fork Whocares66-Dev/ruffle, branch paragon-gfx-img: ea24ef78 and our commits) lays it out in the line as
                // Scaleform does (#73).
                Some(ExternalValue::String(text).into())
            }
            // "<decimals> <number>": the number's text formatted as GetNumberFormatW does (core's `format_float`, 0x0051D4B0).
            "FormatFloat" => {
                let text = paragon_core::panels::datetime::format_float(args);
                Some(ExternalValue::String(text).into())
            }
            // `GuiFSCommand::GetItemStat` 0x007152F0, "<item> <stat>" (core's `gui_fs_command_get_item_stat`): the world's
            // item of that id answers its GetItemStat, the number; no such item, or nothing lent, no answer.
            "GetItemStat" => {
                let data = crate::scripting::install_data::InstallData::new(&self.install, None);
                let stat = self
                    .lend
                    .with(|lent| paragon_core::gui_fs_command_get_item_stat(&lent.world.0, &data, args))??;
                Some(ExternalValue::Number(f64::from(stat)).into())
            }
            // A specialization's achievement (HasAchievement 0x007163D0 → `OnlineFeatures::HasAchievementByName` 0x0047A610:
            // the name exact, its record's +0x10C; a name not listed is false), core's `Interface::has_achievement_by_name`
            // asked of the script world's records, which start from the player's profile (scripting.rs `seed_achievements`;
            // see `specialisation_open`). Nothing lent, no answer.
            "HasAchievement" => {
                let data = crate::scripting::install_data::InstallData::new(&self.install, Some(&self.talks));
                let has = self
                    .lend
                    .with(|lent| lent.world.0.interface.has_achievement_by_name(Some(&data), args))?;
                Some(ExternalValue::Bool(has).into())
            }
            // "<creature> <ability>": `GuiFSCommand::HasAbilityPreRequisites` 0x00715E10, asked of the world's creature
            // (`paragon_core::Functions::has_ability_pre_requisites`); no such creature, no answer.
            "HasAbilityPreRequisites" => {
                let open = self.lend.with(|lent| {
                    crate::scripting::with_functions(
                        &mut lent.world,
                        &self.install,
                        &mut lent.cache,
                        Some(&self.talks),
                        |f| f.has_ability_pre_requisites(args),
                    )
                })??;
                Some(ExternalValue::Bool(open).into())
            }
            // "<ability>" (FirstPrereqOf 0x00715F70): [`first_prereq_of`], answered as a number.
            "FirstPrereqOf" => {
                let data = crate::scripting::install_data::InstallData::new(&self.install, Some(&self.talks));
                Some(ExternalValue::Number(f64::from(first_prereq_of(&data, args))).into())
            }
            // "<creature> <item>": `GuiFSCommand::CreatureCanUseItem` 0x00715180, asked of the world's creature and item
            // (`paragon_core::Functions::creature_can_use_item`), the number 1 or 0; either missing, no answer.
            "CreatureCanUseItem" => {
                let can = self.lend.with(|lent| {
                    crate::scripting::with_functions(
                        &mut lent.world,
                        &self.install,
                        &mut lent.cache,
                        Some(&self.talks),
                        |f| f.creature_can_use_item(args),
                    )
                })??;
                Some(ExternalValue::Number(f64::from(u8::from(can))).into())
            }
            // "<item> <creature>" (0x00715440): requirements.rs. An item that is not there answers the empty string. Both ids
            // come in turn from one wide stringstream's `operator>>` (`read_unsigned`, 0x00715518 and 0x0071552D), each preset
            // 0xFFFFFFFF (0x00715501), which is no object; after a failed read nothing more is read.
            "GetItemRequirements" => {
                let (item, creature) = paragon_core::get_item_requirements_ids(args);
                let creature = i64::from(creature);
                let tree = self.tree.lock().unwrap();
                let answer = crate::ui::requirements::answer(&tree, &self.install, &self.talks, item, creature);
                Some(ExternalValue::String(answer).into())
            }
            // "<ability>": whether abi_base has the row (the crafting screen hides its runes' tab without Awakening's
            // RUNECRAFTING, 410000). `GuiExternal::AbilityExists` 0x0051D130 answers the number 1 or 0 by whether
            // `GuiAbilityRecords::Find` (0x0062C730) holds the ability: its map, else a record made from the row of table 1
            // (abi_base, `CRules::GetInt(1, id, ...)`) when each of its columns reads and its GUIType's row of table 111
            // (guitypes) has CombatTraining (0x0062C7C4 to 0x0062C9A7). (A bool here, 0 == false in the movie's comparison.)
            "AbilityExists" => Some(
                ExternalValue::Bool(args.trim().parse::<i32>().is_ok_and(|id| {
                    let data = crate::scripting::install_data::InstallData::new(&self.install, None);
                    paragon_core::gui_ability_record_exists(&data, id) // 0x0051D186
                }))
                .into(),
            ),
            // `GuiFSCommand::HasAbility` 0x00715CA0, "<creature> <ability>" (core's `gui_fs_command_has_ability`): whether
            // the world's creature of that id has the ability (`CCCreatureStats::HasAbility` 0x0071BEC0, its own list), the
            // number 1 or 0; no such creature, or nothing lent, no answer.
            "HasAbility" => {
                let has = self.lend.with(|lent| {
                    paragon_core::gui_fs_command_has_ability(args, |creature, ability| {
                        lent.world
                            .0
                            .get(creature)
                            .map(|o| o.abilities.contains(&(ability as i32)))
                    })
                })??;
                Some(ExternalValue::Number(f64::from(u8::from(has))).into())
            }
            // `GuiFSCommand::IsModalAbilityActive` 0x00716250, "<creature> <ability>" (core's
            // `gui_fs_command_is_modal_ability_active`): whether the ability is in the creature's active modal list, the number
            // 1 or 0; no such creature, the bool false. Nothing lent, no answer.
            "IsModalAbilityActive" => {
                let active = self.lend.with(|lent| {
                    paragon_core::gui_fs_command_is_modal_ability_active(args, |creature, ability| {
                        lent.world
                            .0
                            .get(creature)
                            .map(|o| o.creature.modal.contains(&(ability as i32)))
                    })
                })?;
                Some(
                    match active {
                        Some(active) => ExternalValue::Number(f64::from(u8::from(active))),
                        None => ExternalValue::Bool(false),
                    }
                    .into(),
                )
            }
            // The tactics screen's lists (gui_tactics.rs): `_root.fsc_retval`, and for targets and conditions `fsc_retval2`.
            "ListTacticTargets"
            | "ListTacticBaseConditions"
            | "ListTacticConditions"
            | "ListTacticActions"
            | "ListTacticAbilities"
            | "ListTacticModalAbilities"
            | "ListTacticItems" => {
                crate::ui::tactics::make(&mut self.tactics, &self.install);
                let tree = self.tree.lock().unwrap();
                let ability = |a| crate::ui::tactics::ability_columns(&self.tactics, &self.install, a);
                let lists = crate::ui::tactics::Lists {
                    ability: &ability,
                    tables: &self.tactics,
                    members: &tree.members,
                    pool: &tree.pool,
                    hero: tree.hero,
                    party_items: &tree.party_items,
                };
                let (a, b) = match name {
                    // `GuiFSCommand::ListTacticTargets` 0x00714860: target types as `_root.fsc_retval`, ids as `fsc_retval2`.
                    "ListTacticTargets" => {
                        let (t, ids) = lists.list_tactic_targets(args);
                        (t, Some(ids))
                    }
                    // `GuiFSCommand::ListTacticBaseConditions` 0x00714A00: the base conditions as `_root.fsc_retval`.
                    "ListTacticBaseConditions" => (lists.list_tactic_base_conditions(args), None),
                    // `GuiFSCommand::ListTacticConditions` 0x00714AF0: conditions as `_root.fsc_retval`, ids as
                    // `fsc_retval2`.
                    "ListTacticConditions" => {
                        let (c, ids) = lists.list_tactic_conditions(args);
                        (c, Some(ids))
                    }
                    // `GuiFSCommand::ListTacticActions` 0x00714E20: the command types as `_root.fsc_retval`.
                    "ListTacticActions" => (lists.list_tactic_actions(args), None),
                    "ListTacticAbilities" => (lists.list_tactic_abilities(args), None),
                    // `GuiFSCommand::ListTacticModalAbilities` 0x00714D30: the modes as `_root.fsc_retval`.
                    "ListTacticModalAbilities" => (lists.list_tactic_modal_abilities(args), None),
                    // `GuiFSCommand::ListTacticItems` 0x00714770: `atol` of the whole argument (0x007147AE), the
                    // target type `ListItems` (0x007AF6C0) is given; the ids set as `_root.fsc_retval`'s int array.
                    _ => (lists.items(paragon_core::atol(args)), None),
                };
                drop(tree);
                self.log(format!("{name} {args} -> {a:?} {b:?}"));
                let list = |v: Vec<i32>| {
                    ExternalValue::List(v.into_iter().map(|x| ExternalValue::Number(f64::from(x))).collect())
                };
                Some(Reply(list(a), b.map(list)))
            }
            // "<id>": an object's name (the per-follower targets' and conditions').
            // `GuiFSCommand::GetObjectNameByID` 0x007160B0: the object's name, "" with none.
            "GetObjectNameByID" => {
                let id = args.trim().parse::<f64>().map_or(-1, |v| v as i64);
                // The name lookup of 0x007160B0: `GetObjectById`, then the +0xD4 text (0x007160B0 reads it at 0x00716194)
                let name = crate::ui::tactics::name_of(&self.tree.lock().unwrap().object_names, id); // 0x00716194
                Some(ExternalValue::String(name).into())
            }
            // `GuiFSCommand::GetNumMembers` 0x0051BE40: the attribute's child count (for a path the tree lacks the exe sets no answer and the movie keeps its preset; here 0).
            "GetNumMembers" => Some(ExternalValue::Number(self.tree.lock().unwrap().count(args.trim()) as f64).into()),
            // `GuiFSCommand::SetValue` 0x0051BD40 and `SetValueUnicode` 0x0051F6E0: the path up to the first space, the rest the
            // value (with no space both the whole argument), set on the attribute (nothing for a path the tree lacks);
            // SetValueUnicode's value is decoded to 16-bit units ([`gui_fs_command_set_value_unicode`]).
            "SetValue" | "SetValueUnicode" => {
                debug!("gui {}: {name} {args}", self.movie);
                let set = if name == "SetValueUnicode" {
                    gui_fs_command_set_value_unicode
                } else {
                    gui_fs_command_set_value
                };
                let message = set(&mut self.tree.lock().unwrap(), args);
                if let Some(message) = message {
                    self.messages.lock().unwrap().push(message);
                }
                None
            }
            // The menu's New Game (the engine: GUIScene's LoadModule, then the module's creation): `LoadModule <module>`,
            // handed on with the movie that sent it (`GuiFSCommand::LoadModule` 0x0051B8D0's first argument).
            "LoadModule" => {
                self.log(format!("LoadModule {args}"));
                self.messages
                    .lock()
                    .unwrap()
                    .push(format!("LoadModule {} {args}", self.movie));
                None
            }
            // The start menu's Quit (StartMenu.as:150): the game quits (0x0051BB50).
            "QuitGame" => {
                info!("gui {}: QuitGame", self.movie);
                gui_fs_command_quit_game(&mut self.tree.lock().unwrap());
                None
            }
            // "<event path>": the whole argument, untrimmed, is the event's path, played in 2-D (`GuiFSCommand::PlaySound`
            // 0x0051D300, core's `gui_fs_command_play_sound`, → 0x00522BF0); an empty one plays nothing.
            "PlaySound" => {
                if let Some(path) = paragon_core::gui_fs_command_play_sound(args) {
                    self.sounds.event(path);
                }
                None
            }
            // As PlayGUISound, stopping the event (`GuiFSCommand::StopGUISound` 0x0051BC50, core's
            // `gui_fs_command_stop_gui_sound`, → 0x00522DC0). The column trimmed is `GUIManager::StopGUISound`'s
            // `ECString::Trim` (0x00522E49).
            "StopGUISound" => {
                let (row, column) = paragon_core::gui_fs_command_stop_gui_sound(args);
                self.sounds.stop(row, column.trim());
                None
            }
            "SendMessage" => {
                info!("gui {}: SendMessage {args}", self.movie);
                self.send_message(args);
                None
            }
            // "<row of sound_gui> <column>": the interface's sound (`GuiFSCommand::PlayGUISound` 0x0051BB60, core's
            // `gui_fs_command_play_gui_sound`; gamesound.rs plays it). The column trimmed is `GUIManager::PlayGUISound`'s
            // `ECString::Trim` (0x00522C30).
            "PlayGUISound" => {
                let (row, column) = paragon_core::gui_fs_command_play_gui_sound(args);
                self.sounds.push(row, column.trim());
                None
            }
            // The input's groups: the movie's contexts and the messages each lets through (input/contexts.rs).
            "CreateContext"
            | "PushContext"
            | "PopContext"
            | "ActivateContext"
            | "DeactivateContext"
            | "EnableGameMessage"
            | "BlockGameMessage"
            | "BlockGameMessagesByDefault" => {
                if let Some(command) = crate::input::contexts::ContextCommand::parse(name, args) {
                    self.contexts.send(command);
                }
                None
            }
            // `ScaleformManager::Update` (0x00516760) gives the movie's cursor to the interface's default each frame
            // (cursor.rs `interface_default`).
            "SetCursor" => {
                gui_fs_command_set_cursor(&mut self.tree.lock().unwrap(), &self.movie, args);
                None
            }
            // The load screens' `FinishIntro` and `FinishOutro` (LoadScreen.as): `GuiFSCommand::StopMovie` 0x0051CBF0 posts a
            // StopMovieMessage for the movie named, as it is, this movie's own when the name is empty (core's
            // `gui_fs_command_stop_movie`), and the manager's handler
            // (0x00511A50 -> 0x00511940) lets go of the buttons and runs `_root.FinishSceneFromGame`, whose `EndMovie` ends the
            // scene and clears the movie's intervals (SceneManager.as). The post is delivered in the GUI update, after the
            // movies' step: the call waits in `invokes` for the movie's next turn.
            "StopMovie" => {
                let movie = paragon_core::gui_fs_command_stop_movie(&self.movie, args);
                self.tree
                    .lock()
                    .unwrap()
                    .invokes
                    .push(Invoke::new(movie, "_root", "FinishSceneFromGame"));
                None
            }
            // "<scale>": the movie's playback speed (`GuiFSCommand::SetTimeScale` 0x0051BEE0, core's
            // `gui_fs_command_set_time_scale`), which its step runs at (`drive`).
            "SetTimeScale" => {
                *self.time_scale.lock().unwrap() = paragon_core::gui_fs_command_set_time_scale(args);
                None
            }
            // `GuiFSCommand::AdvanceFrame` 0x0051CCC0 (core's `gui_fs_command_advance_frame`): the movie's first two are
            // each a step of it by no time. The exe advances the view inside the call; Ruffle's player cannot be stepped
            // from within its own call, so the step waits in `advances` and is taken straight after the movie's step.
            "AdvanceFrame" => {
                if let Some(dt) = paragon_core::gui_fs_command_advance_frame(&mut self.advanced) {
                    self.advances.lock().unwrap().push(dt);
                }
                None
            }
            // Nothing the shipped movies need: `Warning` 0x0051B3A0 (the exe's own is empty) and `MoveToFront` (registered
            // by no one).
            "MoveToFront" | "Warning" => None,
            _ => {
                self.log(format!("fscommand {name} {args}"));
                None
            }
        }
    }

    fn external(&mut self, name: &str, args: &[ExternalValue]) -> ExternalValue {
        let path = match args.first() {
            Some(ExternalValue::String(p)) => p.as_str(),
            _ => "",
        };
        match name {
            // The typed route (`ExternalCommands.SendMessageValues`, [`gui_external_send_message`]): the message the values
            // make is sent as the fscommand's is, answered as it is sent. No shipped movie calls it.
            "SendMessage" => {
                let movie = self.movie.clone();
                gui_external_send_message(args, |message| {
                    info!("gui {movie}: SendMessage (values) {message}");
                    self.send_message(message);
                })
            }
            // `GuiExternal::GetNumber` 0x0051CFD0 (core's `gui_external_get_number`): one string argument, its attribute's
            // number; anything else null.
            "GetNumber" => {
                let string = match args.first() {
                    Some(ExternalValue::String(p)) => Some(p.as_str()),
                    _ => None,
                };
                paragon_core::gui_external_get_number(args.len(), string, |path| {
                    self.tree_value(name, path).map(|text| text.parse().unwrap_or(0.0))
                })
                .map_or(ExternalValue::Null, ExternalValue::Number)
            }
            // `GuiExternal::GetValue` 0x0051EC60 (`GetString` 0x0051EE00 is its jump; core's `gui_external_get_value`): one
            // string argument, its attribute's text; anything else null.
            "GetValue" | "GetString" => {
                let string = match args.first() {
                    Some(ExternalValue::String(p)) => Some(p.as_str()),
                    _ => None,
                };
                paragon_core::gui_external_get_value(args.len(), string, |path| self.tree_value(name, path))
                    .map_or(ExternalValue::Null, ExternalValue::String)
            }
            // `GuiExternal::ReplaceDesignerTags` 0x0051F2F0 (core's `gui_external_replace_designer_tags`): the first
            // argument's string through ReplaceDesignerTags (0x0051F110, [`crate::ui::tree::Tree::replace_designer_tags`]),
            // always answered as a string.
            "ReplaceDesignerTags" => {
                let first = match args.first() {
                    Some(ExternalValue::String(p)) => Some(p.as_str()),
                    _ => None,
                };
                let text = paragon_core::gui_external_replace_designer_tags(first, |text| {
                    self.tree
                        .lock()
                        .unwrap()
                        .replace_designer_tags(text, &self.tags, |id| self.talks.string(id))
                });
                self.log(format!("external ReplaceDesignerTags {args:?} -> {text:?}"));
                ExternalValue::String(text)
            }
            // The characters the front movie's text field refuses (the popups' name entry): `GuiExternal::FilterKeyboardInput`
            // 0x0051C760: with exactly one argument (0x0051C78F), its string to `ScaleformManager::SetKeyboardFilter` 0x005110F0,
            // which pushes the text field's input group for a filter and pops it for none; any other count changes nothing.
            "FilterKeyboardInput" => {
                if let Some((filter, command)) = paragon_core::input::contexts::filter_keyboard_input(args.len(), path)
                {
                    self.contexts.send(command);
                    self.tree.lock().unwrap().illegal = filter;
                }
                ExternalValue::Undefined
            }
            // `GuiExternal::CanLevelUpFromCharacterSheet` 0x00713FE0: with exactly one argument (0x00714003), its creature
            // (core's `gui_external_id`) answers whether it can level up (`CCCreature::CanLevelUp`), a bool; any other count,
            // or no such creature (0x00714045), sets no value.
            "CanLevelUpFromCharacterSheet" => {
                let [ExternalValue::Number(n)] = args else {
                    return ExternalValue::Undefined;
                };
                let id = paragon_core::gui_external_id(*n);
                let tree = self.tree.lock().unwrap();
                tree.members
                    .iter()
                    .find(|m| m.id == id)
                    .map_or(ExternalValue::Undefined, |m| ExternalValue::Bool(m.can_level_up))
            }
            // (GuiExternal::GetGender 0x007140C0): the creature's byte, 0 for no creature; any argument count but none (`JC` at
            // 0x007140E8). The id is core's `gui_external_id`, truncated.
            "GetGender" => {
                let id = match args.first() {
                    Some(ExternalValue::Number(n)) => i64::from(paragon_core::gui_external_id(*n)),
                    _ => return ExternalValue::Undefined,
                };
                let tree = self.tree.lock().unwrap();
                let gender = tree
                    .members
                    .iter()
                    .chain(tree.chargen_creature.iter())
                    .find(|m| i64::from(m.id) == id)
                    .map_or(0, |m| m.gender);
                ExternalValue::Number(f64::from(gender))
            }
            // (GuiExternal::IgnoreItemRequirements 0x00713F00): one numeric argument (0x00713F23) and an item (0x00713F65), else no
            // answer; the id is core's `gui_external_id`, truncated.
            "IgnoreItemRequirements" => {
                let [ExternalValue::Number(id)] = args else {
                    return ExternalValue::Undefined;
                };
                let tree = self.tree.lock().unwrap();
                tree.item(paragon_core::gui_external_id(*id))
                    .map_or(ExternalValue::Undefined, |item| {
                        ExternalValue::Bool(crate::ui::requirements::ignore_item_requirements(item))
                    })
            }
            // The module's name (GuiExternal::GetCurrentModuleName 0x0051EE10, core's
            // `gui_external_get_current_module_name`, read into the tree): module +0x230 as a string, null with no module.
            // Character creation's first page shows its backgrounds box only in the campaign's module (CharGen.as
            // MakeNewCharacter: `== "single player"`, DAConstants.DAO_MODULE_NAME).
            "GetCurrentModuleName" => {
                let tree = self.tree.lock().unwrap();
                tree.module_name
                    .clone()
                    .map_or(ExternalValue::Null, ExternalValue::String)
            }
            // The level-up's ability of a list member (a token path; `GuiExternal::GetAbilityAttributes` 0x00714570): [ID, UseType, Icon, GUIType, PrereqAbilityID,
            // DisplayState], which the bridge puts in `_root.ReturnedAbilityAttributes` as the engine does.
            "GetAbilityAttributes" => {
                let tree = self.tree.lock().unwrap();
                let parts: Vec<&str> = path.split('.').collect();
                debug!("gui: GetAbilityAttributes {path}");
                match parts.as_slice() {
                    // The level-up's lists, and the skills' and the spells' (under the creature selected, gui_abilities.rs).
                    ["CharGenCreature", "Stats", list, n] | ["GUI", "SelectedChar", "Stats", list, n] => tree
                        .chain(list, n.parse().unwrap_or(usize::MAX))
                        .map_or(ExternalValue::Undefined, |c| {
                            ExternalValue::List(vec![
                                ExternalValue::Number(f64::from(c.entry.id)),
                                ExternalValue::Number(f64::from(c.entry.use_type)),
                                ExternalValue::String(c.entry.icon.clone()),
                                ExternalValue::Number(f64::from(c.entry.gui_type)),
                                ExternalValue::Number(f64::from(c.entry.prereq)),
                                ExternalValue::Number(f64::from(c.entry.state)),
                            ])
                        }),
                    _ => ExternalValue::Undefined,
                }
            }
            _ => {
                self.log(format!("external {name} {args:?}"));
                ExternalValue::Undefined
            }
        }
    }
}

/// ActionScript's `escape` undone: `%XX` and `%uXXXX`.
fn unescape(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let hex = |from: usize, n: usize| -> Option<u32> {
            let s: String = chars.get(from..from + n)?.iter().collect();
            u32::from_str_radix(&s, 16).ok()
        };
        if chars[i] == '%' {
            if chars.get(i + 1) == Some(&'u')
                && let Some(c) = hex(i + 2, 4).and_then(char::from_u32)
            {
                out.push(c);
                i += 6;
                continue;
            }
            if let Some(c) = hex(i + 1, 2).and_then(char::from_u32) {
                out.push(c);
                i += 3;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// The screen a movie is the scene of (none for a HUD movie).
fn screen_of(movie: &str) -> Screen {
    crate::ui::scenes::of_movie(movie)
}

fn names_have(names: &[String], wanted: &str) -> bool {
    names.iter().any(|n| n == wanted)
}

/// The window's raw input and the manager's pointer state, in one parameter (a system takes sixteen).
#[derive(bevy::ecs::system::SystemParam)]
struct Raw<'w, 's> {
    wheel: MessageReader<'w, 's, MouseWheel>,
    keys: MessageReader<'w, 's, bevy::input::keyboard::KeyboardInput>,
    ime: MessageReader<'w, 's, bevy::window::Ime>,
    focus: MessageReader<'w, 's, bevy::window::WindowFocused>,
    pointer: Local<'s, Pointer>,
    /// The GUI system's viewport cache, made with the system (`GUISystem::GUISystem` 0x00524240) on the first frame the
    /// window has a size.
    viewport: Local<'s, Option<ViewportCache>>,
    /// The time gathered toward the minimap's next batch (`DragonAgeGUISystem` +0x158): the GUI system's, so a map movie made
    /// again starts on it as it stands.
    map_batch: Local<'s, f32>,
}

/// What the movies share with the engine's side, in one parameter (a system takes sixteen).
#[derive(bevy::ecs::system::SystemParam)]
struct Shares<'w> {
    tree: Res<'w, SharedTree>,
    calls: Res<'w, GuiCalls>,
    messages: Res<'w, Messages>,
    sounds: Res<'w, crate::audio::gamesound::InterfaceSounds>,
    contexts: Res<'w, crate::input::contexts::ContextCommands>,
    registered: Res<'w, crate::ui::portrait::Registered>,
    world: ResMut<'w, ScriptWorld>,
    cache: ResMut<'w, crate::scripting::ScriptCache>,
    job: ResMut<'w, crate::ui::saves::SaveJob>,
    chargen: ResMut<'w, CharGenState>,
    lend: NonSend<'w, Lend>,
    paperdoll: Option<Res<'w, crate::ui::paperdoll::FigureTarget>>,
    pillarbox: Res<'w, crate::render::pillarbox::Pillarbox>,
}

#[allow(clippy::too_many_arguments)]
fn drive(
    mut movies: NonSendMut<Movies>,
    time: Res<Time<Real>>,
    shared: Res<Shared>,
    install: Res<Install>,
    shares: Shares,
    talks: Res<Talks>,
    mut images: ResMut<Assets<Image>>,
    mut taken: ResMut<GuiTaken>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut remote: ResMut<GuiInput>,
    mut raw: Raw,
    keyboard: Res<ButtonInput<KeyCode>>,
    mut asked: ResMut<TalkAsked>,
    mut pointer_over: ResMut<crate::ui::hud::PointerOverGui>,
) {
    let Shares {
        tree,
        calls,
        messages,
        sounds,
        contexts,
        registered,
        mut world,
        mut cache,
        mut job,
        mut chargen,
        lend,
        paperdoll,
        pillarbox,
    } = shares;
    // `CloseHud` closed the HUD's seven (core's `Interface::hud_closed`), read before the world is lent to the movies.
    let hud_was_closed = world.0.interface.hud_closed;
    // From here to the end of the movies' step the world is theirs to answer with.
    let lending = Lending::new(&lend, &mut world, &mut cache, &mut job, &mut chargen);
    // The party member whose portrait a left click landed on: the portrait's rollover wrote its id to
    // `GameModeExplore.GUITargetedPlayer` (Portrait.as:69-82), which the engine reads as the cursor's target; the click
    // selects it (Party::Select, Shift adds).
    let mut portrait_clicked: Option<u32> = None;
    let mut talk_asked: Option<u32> = None;
    taken.0 = false;
    let Ok(window) = windows.single() else { return };
    let size = (window.physical_width(), window.physical_height());
    if size.0 == 0 || size.1 == 0 {
        return;
    }
    // After a long frame the interface's animation runs slower than real time rather than jumping.
    let dt = time.delta_secs().min(GUI_FRAME_STEP_LIMIT);
    // The views are the interface's rectangle (ResizeView 0x005111B0); the data the movies observe stays the window's.
    let (view_x, view) = pillarbox.interface(size);
    // The pointer: the window's, or what the remote control set (a test with no window to point at), in the interface's
    // rectangle (`MouseToViewport` 0x00510850); outside it, or with the pointer out of the window, there is none.
    let raw_pointer = remote.cursor.or_else(|| {
        window
            .physical_cursor_position()
            .map(|c| (f64::from(c.x), f64::from(c.y)))
    });
    let viewport = Viewport {
        enabled: true,
        left: view_x as i32,
        top: 0,
        width: view.0 as i32,
        height: view.1 as i32,
    };
    let at = raw_pointer.map_or(pointer::OUTSIDE, |(x, y)| {
        pointer::mouse_to_viewport((x as i32, y as i32), Some(viewport))
    });
    let cursor = (at != pointer::OUTSIDE).then_some((f64::from(at.0), f64::from(at.1)));
    // `HasViewportChanged` 0x00523A80: the screen's rectangle or the fullscreen flag differs from the last frame's.
    // The screen's rectangle is the back buffer's, the window's (`GUIManager::GetScreenRect` 0x00522BB0).
    let screen_rect = [0, 0, size.0 as i32, size.1 as i32];
    let viewport_changed = raw
        .viewport
        .get_or_insert_with(|| ViewportCache::gui_system(screen_rect))
        .changed(screen_rect, window.mode != bevy::window::WindowMode::Windowed);
    let mut notches: f32 = raw
        .wheel
        .read()
        .map(|e| {
            if e.unit == MouseScrollUnit::Line {
                e.y
            } else {
                e.y / 40.0
            }
        })
        .sum();
    let mut button_events: Vec<(u8, bool)> = Vec::new();
    let mut remote_typed: Vec<char> = Vec::new();
    for (button, id) in [
        (MouseButton::Left, 0u8),
        (MouseButton::Right, 1),
        (MouseButton::Middle, 2),
    ] {
        if mouse.just_pressed(button) {
            button_events.push((id, true));
        }
        if mouse.just_released(button) {
            button_events.push((id, false));
        }
    }
    for event in std::mem::take(&mut remote.events) {
        match event {
            RemoteEvent::Button(id, down) => {
                button_events.push((id, down));
                if let Some(state) = remote.down.get_mut(usize::from(id)) {
                    *state = down;
                }
            }
            RemoteEvent::Wheel(n) => notches += n,
            RemoteEvent::Text(t) => remote_typed.extend(t.chars()),
        }
    }
    // The raw input `SendKeysAndText` 0x00514C90 reads: the typed characters (the keys' text, an input method's commits, a test's
    // typing) and the key records, the modifiers being what is held as each key goes.
    let held = |a: KeyCode, b: KeyCode| keyboard.pressed(a) || keyboard.pressed(b);
    let modifiers = keys::modifier_flags(
        held(KeyCode::ShiftLeft, KeyCode::ShiftRight),
        held(KeyCode::ControlLeft, KeyCode::ControlRight),
        held(KeyCode::AltLeft, KeyCode::AltRight),
    );
    let mut typed: Vec<char> = remote_typed;
    let mut records: Vec<RawKey> = Vec::new();
    for k in raw.keys.read() {
        if let Some(code) = vk_of(k.key_code) {
            records.push(RawKey {
                code,
                state: if k.state.is_pressed() { keys::KEY_DOWN } else { 0 },
                flags: modifiers,
            });
        }
        if k.state.is_pressed()
            && let Some(text) = &k.text
        {
            typed.extend(text.chars());
        }
    }
    // The window's focus, as `HandleEvent` 0x009503F0 is told it: SetFocus (type 8) and KillFocus (type 9), to every movie.
    let focus_events: Vec<bool> = raw.focus.read().map(|f| f.focused).collect();
    // An input method's events. Under the Korean layout they are the exe's IME messages (type 14, `FUN_009D64C0`: a composition shows in
    // the text field and a result string is inserted); under another the exe leaves them (answers 0) and a result is typed text.
    let layout = keyboard_layout();
    let korean = layout == paragon_gui::ime::KOREAN;
    let mut ime_messages: Vec<(paragon_gui::ime::Message, paragon_gui::ime::ResultString)> = Vec::new();
    for event in raw.ime.read() {
        use paragon_gui::ime::{self, Message, ResultString};
        let message = |message, wparam, lparam| Message {
            kind: 0,
            message,
            wparam,
            lparam,
        };
        match event {
            bevy::window::Ime::Enabled { .. } if korean => {
                ime_messages.push((
                    message(ime::WM_IME_STARTCOMPOSITION, 0, 0),
                    ResultString::Text(String::new()),
                ));
            }
            bevy::window::Ime::Preedit { value, .. } if korean => {
                if let Some(unit) = value.encode_utf16().next() {
                    let lparam = ime::CS_INSERTCHAR | ime::CS_NOMOVECARET;
                    ime_messages.push((
                        message(ime::WM_IME_COMPOSITION, u32::from(unit), lparam),
                        ResultString::Text(String::new()),
                    ));
                }
            }
            bevy::window::Ime::Commit { value, .. } if korean => {
                ime_messages.push((
                    message(ime::WM_IME_COMPOSITION, 0, ime::GCS_RESULTSTR),
                    ResultString::Text(value.clone()),
                ));
            }
            bevy::window::Ime::Disabled { .. } if korean => {
                ime_messages.push((
                    message(ime::WM_IME_ENDCOMPOSITION, 0, 0),
                    ResultString::Text(String::new()),
                ));
            }
            bevy::window::Ime::Commit { value, .. } => typed.extend(value.chars()),
            _ => {}
        }
    }
    // A press begins: whether the interface takes it is told below, by the movie it is over.
    for &(id, down) in &button_events {
        if down && let Some(took) = taken.1.get_mut(usize::from(id)) {
            *took = false;
        }
    }
    let movie_names: Vec<String> = movies.0.iter().map(|m| m.name.clone()).collect();
    let device = shared.0.device.lock().unwrap().clone();
    // The front screen: the last of the movies up that is not one of the HUD's; the message box's while one is up.
    let popup = tree.0.lock().unwrap().popup;
    let front = if popup {
        movies.0.iter().position(|m| m.name == "popuplayer")
    } else {
        let t = tree.0.lock().unwrap();
        movies
            .0
            .iter()
            .rposition(|m| !HUD.contains(&m.name.as_str()) && screen_open(&m.name, &t))
    };
    // The characters the front movie's text field cannot take (`FilterKeyboardInput`).
    let illegal = tree.0.lock().unwrap().illegal.clone();
    // `ScaleformManager::Update` 0x00516760: the keys go to the movie in front under the pointer as it stood at the last update,
    // then the moves (`SendMouseMoves` 0x00515680), then the movies are stepped.
    let keys_to = raw.pointer.front();
    let infos: Vec<MovieInfo> = movies
        .0
        .iter()
        .map(|m| MovieInfo {
            flags: pointer::scene_flags(&m.name),
            state: if m.finished {
                pointer::STATE_FINISHED
            } else if m.gui.is_some() && !m.hid {
                pointer::STATE_SHOWN
            } else {
                0
            },
        })
        .collect();
    let active: Vec<bool> = {
        let t = tree.0.lock().unwrap();
        movies.0.iter().map(|m| !m.hid && screen_open(&m.name, &t)).collect()
    };
    // `MoviesUnderPoint` 0x00515560: the movies whose view has a visible shape at the point, in the list's order.
    let under: Vec<usize> = match cursor {
        Some((x, y)) => movies
            .0
            .iter_mut()
            .enumerate()
            .filter_map(|(i, m)| {
                let gui = m.gui.as_mut().filter(|g| active[i] && g.is_ready())?;
                gui.hit_test(x as i32, y as i32).then_some(i) // the view's HitTest, CALL at 0x00515621
            })
            .collect(),
        None => Vec::new(),
    };
    // `Input::IsDown` of the three mouse inputs (0x36 left, 0x37 middle, 0x38 right).
    let [remote_left, remote_right, remote_middle] = remote.down;
    let buttons = [
        mouse.pressed(MouseButton::Left) || remote_left,
        mouse.pressed(MouseButton::Middle) || remote_middle,
        mouse.pressed(MouseButton::Right) || remote_right,
    ];
    // The manager's drag list (`StartDragging` 0x005159A0 adds Tooltips, `StopDragging` 0x005129F0 removes it): a movie that
    // joins has the capture's buttons brought to the input's first (0x00515A33).
    let dragging: Vec<usize> = if tree.0.lock().unwrap().drag.active {
        movies
            .0
            .iter()
            .enumerate()
            .filter(|(_, m)| m.name == "tooltips")
            .map(|(i, _)| i)
            .collect()
    } else {
        Vec::new()
    };
    let mut moves: Vec<Call> = Vec::new();
    for &movie in &dragging {
        if !raw.pointer.drag.contains(&movie) {
            moves.extend(raw.pointer.start_dragging(movie, buttons)); // 0x0060F5A3
        }
    }
    raw.pointer.drag = dragging;
    moves.extend(raw.pointer.send_mouse_moves(at, under, &infos, buttons)); // 0x0051679A
    for (i, m) in movies.0.iter_mut().enumerate() {
        m.over = raw.pointer.hits().contains(&i);
    }
    // The movies each press and release of the frame goes to (`DispatchMouseDown` 0x00512340, `DispatchMouseUp` 0x00512480); a
    // press also makes the front the capture, which the next event then sees.
    let outside = cursor.is_none();
    let event_targets: Vec<Vec<usize>> = button_events
        .iter()
        .map(|&(_, down)| {
            if down {
                raw.pointer.mouse_down_targets(outside) // 0x00512964
            } else {
                raw.pointer.mouse_up_targets(outside) // 0x00512972
            }
        })
        .collect();
    // A popped screen whose movie is not played has nothing to tell.
    tree.0
        .lock()
        .unwrap()
        .finishing
        .retain(|s| names_have(&movie_names, s.movie()));
    // The external drag's begin and end (`StartDraggingMessage` 0x0060F3D0, `StopDraggingMessage` 0x0060F5E0) are settled with
    // the movie in front now: the last movie the pointer is over.
    {
        let front = movies
            .0
            .iter()
            .rfind(|m| m.gui.is_some() && m.over)
            .map(|m| m.name.clone());
        tree.0.lock().unwrap().drag.settle(front);
    }
    // The loading task is the loading screen up, from the load's start until its outro begins.
    let loading_task = {
        let t = tree.0.lock().unwrap();
        t.loading_up && !t.loading_outro
    };
    for (i, movie) in movies.0.iter_mut().enumerate() {
        // A screen being closed is told so first, as `GUISystem::CloseScreen` tells it (0x00511940 → 0x00518CD0,
        // `_root.FinishSceneFromGame`): the movie's `SceneManager.EndMovie` runs its scene's `FinishScene_<label>`, where
        // it pops its input contexts (PopContext), then its class's `FinishScene` (a level-up sends its end there, an
        // abort its refunds).
        {
            let mut t = tree.0.lock().unwrap();
            let top = t.top();
            if t.closing && !t.finished && top != Screen::None {
                if movie.name == top.movie() {
                    t.finished = true;
                    drop(t);
                    stop_movie(movie);
                } else if !names_have(&movie_names, top.movie()) {
                    // The screen's movie is not among those played: nothing to tell.
                    t.finished = true;
                }
            }
        }
        // A screen a mode's leave popped is told so as it goes (`_root.FinishSceneFromGame`, as a hide by message tells
        // it): the world map's `FinishScene` sends `WorldMapClosed`, which ends the travel (0x00700610).
        {
            let mut t = tree.0.lock().unwrap();
            if let Some(at) = t.finishing.iter().position(|s| s.movie() == movie.name) {
                t.finishing.remove(at);
                if !screen_open(&movie.name, &t) {
                    drop(t);
                    stop_movie(movie);
                }
            }
        }
        // Which movies are drawn is `IGraphicsInternal::DisplayMovies` (0x00528640): nothing while the screenshot's hide-the-interface
        // flag (+0x154, set only by `RequestScreenshot` 0x00527F90) or `s_suppressMovies` (0x00C31646, never written) is set, and a
        // movie only with its view's slot 0x24 true and slot 0xBC(1) true or the entry's flag set. Covered here: each movie's
        // shown-or-hidden state (`open` and `hid` below, the engine's HideMovie/CloseScreen) and the HUD hide key (`interface_hidden`).
        // No counterpart: the screenshot's hide flag (Paragon's screenshot keeps the interface, render/screenshot.rs), and the
        // reference set and slots 0x24/0xBC, which are Scaleform view state that a Ruffle player has no separate copy of.
        // A scene the engine hides is frozen, not closed (`GUISystem::HideScreen` 0x00523CB0, `HideMovie` 0x00511990): the
        // pointer moved off it to (-999, -999) so every rollover lets go (0x00518860, 0x005188FD), one zero-time frame
        // for the roll-outs to land, then it is neither drawn nor stepped, its contexts staying pushed, and not started
        // again when shown. A screen the engine closes is gone (`CloseScreen` 0x00523FF0): its movie told
        // `_root.FinishSceneFromGame` if nothing has told it yet, then its player dropped, and made again when it is
        // opened.
        let (open, screen_now) = {
            let t = tree.0.lock().unwrap();
            (screen_open(&movie.name, &t), t.screen)
        };
        let switched = movie.name == "abilities" && movie.started && movie.shown_for != screen_now;
        // `CloseHud` closed the HUD's seven: their movies are dropped, made again when the HUD is shown.
        let hud_closed = MAIN_INTERFACE.contains(&movie.name.as_str()) && hud_was_closed;
        if !open && !switched && !hud_closed && HIDDEN_NOT_CLOSED.contains(&movie.name.as_str()) && movie.gui.is_some()
        {
            if !movie.hid {
                movie.held = [false; 3];
                for call in pointer::hide_movie(movie.gui.is_some()) {
                    match (call, movie.gui.as_mut()) {
                        (HideCall::Move(to), Some(gui)) => gui.mouse_move(f64::from(to.0), f64::from(to.1)),
                        // The player's step is in milliseconds.
                        (HideCall::Step(seconds), Some(gui)) => {
                            gui.tick(std::time::Duration::from_secs_f32(seconds).as_millis() as f64);
                        }
                        (HideCall::Inactive, _) => movie.hid = true,
                        (HideCall::Move(_) | HideCall::Step(_), None) => {}
                    }
                }
            }
            shared.0.frames.lock().unwrap()[i] = None;
            continue;
        }
        movie.hid = false;
        if !open || switched {
            if movie.gui.is_some() || movie.started {
                if movie.started && !movie.finished {
                    stop_movie(movie);
                }
                movie.finished = false;
                movie.gui = None;
                // The manager's lists let the destroyed movie go (`RemoveUnshownMovies` 0x00515320).
                raw.pointer.forget(i);
                movie.started = false;
                movie.elapsed = 0.0;
                // The new movie has been sent no press: a press of the old one, timed on the old clock, is no first half of
                // a double click on the new one, and it holds no button.
                movie.last_press = [None; 3];
                movie.double = [false; 3];
                movie.held = [false; 3];
                movie.art_hidden = false;
                movie.picture_bound = false;
                movie.drawn = false;
                movie.outro_played = false;
                shared.0.frames.lock().unwrap()[i] = None;
            }
            if !switched {
                continue;
            }
        }
        movie.shown_for = screen_now;
        let failed = movie.gui.is_none() && movie.started;
        let asked = create_movie_view(movie.gui.is_some(), failed, device.is_some());
        if asked == MovieView::NoManager {
            return;
        }
        if asked == MovieView::Made {
            let Some(device) = device.clone() else { return };
            let index = install.0.clone();
            let file = format!("{}.gfx", movie.name.trim_end_matches(".gfx"));
            let mut movie_size = view;
            // A new movie's scale is real speed (`GuiMovie::GuiMovie` 0x0051A040).
            let time_scale = Arc::new(Mutex::new(paragon_core::GUI_MOVIE_TIME_SCALE));
            let advances: Arc<Mutex<Vec<f32>>> = Arc::default();
            let result = (|| {
                let swf = converted(&index, &file)?;
                // What a movie loads: other movies (the fonts), and pictures by `img://`.
                let pictures = RefCell::new(atlases(&index).fresh().with_registered(registered.0.clone()));
                let install = index.clone();
                let files = Box::new(move |url: &str| {
                    let rest = url.strip_prefix("img://").or_else(|| url.strip_prefix("imgps://"));
                    if let Some(name) = rest {
                        debug!("gui: img://{name}");
                        // A file's picture (`FILE:<path>`, the bridge having escaped it into a path).
                        let named;
                        let name = match name.strip_prefix("file/") {
                            Some(escaped) => {
                                named = format!("FILE:{}", unescape(escaped));
                                named.as_str()
                            }
                            None => name,
                        };
                        return pictures
                            .borrow_mut()
                            .picture(name.trim_end_matches('/'))
                            .map(|p| p.png());
                    }
                    let file = url.rsplit('/').next().unwrap_or("");
                    // A movie loaded into a movie (the fonts'): its pictures resolved too.
                    converted(&install, &file.replace(".swf", ".gfx"))
                        .ok()
                        .map(|s| s.as_ref().clone())
                });
                let hook = Hook {
                    time_scale: time_scale.clone(),
                    advanced: 0,
                    advances: advances.clone(),
                    tactics: Default::default(),
                    install: index.clone(),
                    talks: talks.clone(),
                    tree: tree.0.clone(),
                    calls: calls.0.clone(),
                    messages: messages.0.clone(),
                    sounds: sounds.clone(),
                    contexts: contexts.clone(),
                    movie: movie.name.clone(),
                    tags: crate::conversation::dialogue::dialog_tags(&index),
                    lend: lend.clone(),
                };
                // As the engine makes a view (lib-agent-2): the view is the window's, NoScale, centred; the movie is told its
                // authored size (`_root.OriginalStageWidth`, from its header); the layouts are made against the window.
                let own = gfx::stage_size(&swf).unwrap_or((1024, 768));
                movie_size = own;
                // `gui_movie` (0x0051A040) gives it its own name too (the engine's record name, which a message box's callbacks
                // name the movie by) and starts its cursor again.
                let init = gui_movie(&mut tree.0.lock().unwrap(), &movie.name, own);
                let _device_phase = daolib_sys::profile::phase("gui Gui::on_device");
                let mut gui = Gui::on_device(
                    device,
                    &swf,
                    &file.replace(".gfx", ".swf"),
                    view,
                    files,
                    Some(Box::new(hook)),
                    &init,
                    (shared.0.layers.clone(), i),
                )?;
                // The game's two fonts, as its GFxFontMap names them.
                if let (Ok(text), Ok(title)) = (index.read("nogard_text.ttf"), index.read("nogard.ttf")) {
                    gui.register_font(&["$BodyFont", "Dragon Text"], &text);
                    gui.register_font(&["$TitleFont", "Nogard"], &title);
                }
                Ok::<_, String>(gui)
            })();
            match result {
                Ok(gui) => {
                    movie.gui = Some(gui);
                    movie.time_scale = time_scale;
                    movie.advances = advances;
                    movie.size = view;
                    movie.own = movie_size;
                }
                Err(e) => {
                    error!("gui {}: {e}", movie.name);
                    movie.started = true;
                    if movie.name == "worldmap" {
                        tree.0.lock().unwrap().map_movie = false;
                    }
                    continue;
                }
            }
        }
        let Some(gui) = movie.gui.as_mut() else { continue };
        movie.elapsed += dt;
        // The manager's moves for this movie (`SendMouseMoves`), before it is stepped as the update does (0x00516760).
        if gui.is_ready() {
            for call in moves.iter() {
                if let Call::Move { movie: m, to } = call
                    && *m == i
                {
                    gui.mouse_move(f64::from(to.0), f64::from(to.1));
                }
            }
        }
        // `MovieRecord::Step` 0x0051ADA0 and `DeliverTokens` 0x00519B00: while the loading task runs only the loading movies
        // are stepped and given their tokens.
        let runs = pointer::runs_in_load(loading_task, pointer::scene_flags(&movie.name));
        if runs {
            let _span = bevy::log::info_span!("gui tick").entered();
            // The movie's advance is the dt times its time scale (`MovieRecord::Step`'s `FMUL` of +0x30, 0x0051AE26).
            let scaled = paragon_core::movie_record_step_dt(dt, *movie.time_scale.lock().unwrap());
            gui.tick(f64::from(scaled) * f64::from(paragon_core::MS_PER_SECOND));
            // The steps its `AdvanceFrame`s asked for (the view's `Advance`, 0x0051CD11), each by its own time.
            let advances = std::mem::take(&mut *movie.advances.lock().unwrap());
            for dt in advances {
                gui.tick(f64::from(dt) * f64::from(paragon_core::MS_PER_SECOND));
            }
        }
        if !gui.is_ready() {
            continue;
        }
        // The page's paperdoll, given its movie as the engine gives it (0x007BC600 -> 0x0051A5D0): the movie's picture
        // `paperdoll` is the figure's render target, before the movie's first frame is drawn (gui_paperdoll.rs).
        if !movie.picture_bound {
            movie.picture_bound = true;
            if let Some(target) = paperdoll
                .as_deref()
                .filter(|_| PAPERDOLL_ART.iter().any(|(m, _)| *m == movie.name))
                && let Some(device) = device.as_ref()
                && !gui.bind_bitmap(crate::ui::paperdoll::PICTURE, target.texture(&device.device))
            {
                warn!(
                    "gui {}: no picture {} for the paperdoll",
                    movie.name,
                    crate::ui::paperdoll::PICTURE
                );
            }
        }
        // The window changed: the view is the new size and the movie is laid out again, as the engine does.
        if movie.size != view || viewport_changed {
            gui.resize(view);
            movie.size = view;
            if let Some(mut image) = images.get_mut(&movie.image) {
                *image = blank_image(view);
            }
            gui.invoke("MovieUtils", "UpdateAllLayouts", &[]);
        }
        if !movie.started {
            movie.started = true;
            // PARAGON_GUI_TRACE_MOUSE: each mouse event the movie is sent, and what it lands on, in the log.
            if std::env::var_os("PARAGON_GUI_TRACE_MOUSE").is_some() {
                gui.set_variable("_global.daoTrace", ExternalValue::Bool(true));
            }
            // As the engine shows a screen: `_root.StartSceneFromGame()` (the movie asks for its platform, sets
            // `GUISystem.RunningInGame` and begins), then the layouts, against the stage's size.
            // `GUIScene::OnShow` (0x00A55820) plays the interface sound row 2, "Click" (the book opening), for a scene whose `b`
            // has bit 2 (the test at 0x00A55883): `pointer::scene_b`, the character record, the journal, the map, the store and
            // the skills' and spells' `abilities` (b = 10), the saving screen (b = 6) and the achievement popup (b = 2). Closing a screen resets `started`, so it is
            // every show of the scene, as the exe's.
            if pointer::scene_b(&movie.name) & pointer::SCENE_B_CLICK != 0 {
                sounds.push(2, "Click");
            }
            gui.invoke("_root", "StartSceneFromGame", &[]);
            gui.invoke("MovieUtils", "UpdateAllLayouts", &[]);
        }
        // The loading screen's end: the engine plays the movie's Outro (`_root.PlayScene("Outro")`, 0x005119F0) and closes the
        // scene when the movie names it in `_root.WaitingToBeStopped` (0x0051AE72).
        if matches!(movie.name.as_str(), "load_town" | "load_light") {
            let outro = tree.0.lock().unwrap().loading_outro;
            if outro && !movie.outro_played {
                play_outro_now(gui, &movie.name, &mut movie.outro_played);
            } else if movie.outro_played
                && matches!(gui.get_variable("_root.WaitingToBeStopped"), ExternalValue::String(s) if !s.is_empty())
            {
                tree.0.lock().unwrap().loading_closed = true;
            }
        }
        // The Saving scene's end likewise: its hide plays the Outro (its scene flags' bit 4, 0x00A55910), and the movie's frame
        // 31 names the scene to close (saving.rs).
        if movie.name == "savescreen" {
            let outro = tree.0.lock().unwrap().saving_outro;
            if outro && !movie.outro_played {
                play_outro_now(gui, &movie.name, &mut movie.outro_played);
            } else if movie.outro_played
                && matches!(gui.get_variable("_root.WaitingToBeStopped"), ExternalValue::String(s) if !s.is_empty())
            {
                tree.0.lock().unwrap().saving_closed = true;
            }
        }
        if !movie.art_hidden
            && movie.elapsed > 0.5
            && let Some((_, clip)) = PAPERDOLL_ART.iter().find(|(m, _)| *m == movie.name)
        {
            movie.art_hidden = true;
            gui.set_variable(&format!("{clip}._visible"), ExternalValue::Bool(false));
        }
        // The data the movie observes, delivered as the engine delivers it.
        tree.0.lock().unwrap().resolution = size;
        // (The tree is locked per lookup: the callbacks the batch runs ask the hook for more.)
        if runs {
            gui.pump_tokens(time.delta_secs(), &mut |path| tree.0.lock().unwrap().observed(path));
        }
        // A travel's leg: the engine's load step 7 asks the world map's movie whether it is still travelling and animating its
        // route (GUIWorldMap 0x0072EDC0, WorldMap.as's `GetTravelling` and `GetAnimating`); gui_map.rs's `travel` holds the load.
        if movie.name == "worldmap" && tree.0.lock().unwrap().map_leg != crate::ui::map::Leg::None {
            let travelling = matches!(gui.invoke("WorldMap", "GetTravelling", &[]), ExternalValue::Bool(true));
            let animating = matches!(gui.invoke("WorldMap", "GetAnimating", &[]), ExternalValue::Bool(true));
            tree.0.lock().unwrap().map_motion = Some((travelling, animating));
        }
        // The conversation movie is told when a line's voice ends (`Conversation.OnNPCLineFinished`, the engine's call from
        // the dialogue mode): with subtitles at 0 it shows a voiced line's text, if replies are to come, 5 s after.
        if movie.name == "conversation" {
            let over = tree
                .0
                .lock()
                .unwrap()
                .conversation
                .as_ref()
                .is_some_and(|c| c.voice_over);
            // Each frame the voice is finished, as the exe calls it (0x0068DDD0 -> 0x0068CC60); the movie's own `m_bDoCallback`
            // lets the first call do its work (Conversation.as's OnNPCLineFinished).
            if over {
                gui.invoke("Conversation", "OnNPCLineFinished", &[]);
            }
        }
        // The floaty layer's lists, given once a frame as the engine's update gives them (0x0063E5B0, floaty.rs), kept while
        // the movie cannot take them.
        if movie.name == "floatylayer" {
            let batch = {
                let mut t = tree.0.lock().unwrap();
                t.floaty_ready = true;
                std::mem::take(&mut t.floaty)
            };
            batch.deliver(gui);
        }
        // The area map's batch of creatures, as the engine pushes it (`SharedMap.Batch*`), then the movie's update.
        //
        // The minimap's is built at most 15 times a second (`UpdateSharedMapCreatures` 0x00610D50 lets the Minimap scene's through once
        // 1/15 s has gathered in the GUI system's +0x158, 0x00610DB8), with the rim's rule on its creatures (map.rs `rim`). The
        // exe's only other gate is that the scene's movie is found (`ScaleformManager::FindMovie`): a movie that has started.
        if matches!(movie.name.as_str(), "minimap" | "map")
            && movie.started
            && paragon_core::panels::map::shared_map_batch_due(&mut raw.map_batch, dt, movie.name == "minimap")
        {
            let (ids, positions, flags, fogged) = {
                let t = tree.0.lock().unwrap();
                if movie.name == "minimap" {
                    (
                        t.mapview.ids.clone(),
                        t.mapview.minimap_positions.clone(),
                        t.mapview.minimap_flags.clone(),
                        t.mapview.fogged,
                    )
                } else {
                    (
                        t.mapview.ids.clone(),
                        t.mapview.positions.clone(),
                        t.mapview.flags.clone(),
                        t.mapview.fogged,
                    )
                }
            };
            // The area map's fog: the clip for `mapmask` holds the picture through the explored ground (gui_map.rs, fog.rs), shown
            // as it is, in the place of the three layers' `alpha` and `erase` blends, which Ruffle does not make of them what the
            // game's Scaleform does: that clip is drawn normally and the two copies of the picture are hidden.
            if movie.name == "map" && fogged {
                let map = "Map.cm_MapContainer.Map_mc";
                gui.set_variable(
                    &format!("{map}.MapMask_mc.blendMode"),
                    ExternalValue::String("normal".into()),
                );
                for clip in ["MapImage_mc", "MapImageAlpha_mc"] {
                    gui.set_variable(&format!("{map}.{clip}._visible"), ExternalValue::Bool(false));
                }
            }
            let list = |v: Vec<f64>| ExternalValue::List(v.into_iter().map(ExternalValue::Number).collect());
            gui.set_variable(
                "SharedLibrary.SharedMap.BatchCreatureIDs",
                list(ids.iter().map(|i| f64::from(*i)).collect()),
            );
            gui.set_variable(
                "SharedLibrary.SharedMap.BatchCreaturePositionsOrientations",
                list(positions.iter().map(|f| f64::from(*f)).collect()),
            );
            gui.set_variable(
                "SharedLibrary.SharedMap.BatchCreatureFlags",
                list(flags.iter().map(|i| f64::from(*i)).collect()),
            );
            if movie.name == "minimap" {
                gui.invoke("MiniMap.Instance", "UpdateMinimap", &[]);
            } else {
                gui.invoke("Map", "UpdateAreaMap", &[]);
            }
        }
        // The engine's calls into this movie (`InvokeCallbackMessage`, the message box's buttons, a screen's show).
        let calls: Vec<Invoke> = {
            let mut t = tree.0.lock().unwrap();
            for row in std::mem::take(&mut t.gui_sounds) {
                sounds.push(row, "Click");
            }
            let (mine, rest) = std::mem::take(&mut t.invokes)
                .into_iter()
                .partition(|c| c.movie == movie.name);
            t.invokes = rest;
            mine
        };
        let stopped = calls.iter().any(Invoke::is_stop_movie);
        for call in calls {
            if call.is_stop_movie() {
                continue;
            }
            let args: Vec<_> = call.argument.into_iter().map(ExternalValue::String).collect();
            gui.invoke(&call.object, &call.method, &args);
        }
        if stopped {
            stop_movie(movie);
        }
        let Some(gui) = movie.gui.as_mut() else { continue };
        // The external drag's calls into the movies: Tooltips follows the pointer (`Tooltips.StartDragging(x, y)` after a move
        // to it, 0x0060F3D0), and the movie the drag began in is told it is over (0x0060F5E0).
        {
            let mut t = tree.0.lock().unwrap();
            let start = movie.name == "tooltips" && std::mem::take(&mut t.drag.tell_tooltips);
            let stop = t.drag.end.as_deref() == Some(movie.name.as_str());
            let end_value = t.drag.end_value;
            if stop {
                t.drag.end = None;
            }
            drop(t);
            if start {
                let (x, y) = cursor.unwrap_or((0.0, 0.0));
                gui.mouse_move(x, y);
                gui.invoke(
                    "Tooltips",
                    "StartDragging",
                    &[ExternalValue::Number(x), ExternalValue::Number(y)],
                );
            }
            if stop {
                // With the message's bool, its one argument (0x0060F648-0x0060F669).
                gui.invoke(
                    "Behaviour.DragAndDropable",
                    "StopExternalDrag",
                    &[ExternalValue::Bool(end_value)],
                );
            }
        }
        // The pointer is the movie's whenever the manager's frame step (`SendMouseMoves`, above) gave it a move; a press, a
        // release or a turn of the wheel is the engine's own event, sent at the point where the movie takes it.
        let live = cursor;
        if let Some((x, y)) = live
            && (!button_events.is_empty() || notches != 0.0)
        {
            for (&(id, down), targets) in button_events.iter().zip(&event_targets) {
                let slot = usize::from(id);
                // The front, the drag list's other movies (0x0051243C, 0x00512573, 0x0051258A) and the capture other than the
                // front (0x0051245F, 0x005125AB); a release outside the viewport goes to none (0x005124E4).
                if !targets.contains(&i) {
                    continue;
                }
                gui.mouse_move(x, y);
                if down {
                    // The engine's: a second press near the first within 0.4 s is a double click, button + 4.
                    let double = movie.last_press[slot].is_some_and(|(at, (px, py))| {
                        movie.elapsed - at < 0.4 && (x - px).abs() < 4.0 && (y - py).abs() < 4.0
                    });
                    movie.double[slot] = double;
                    movie.last_press[slot] = (!double).then_some((movie.elapsed, (x, y)));
                    // Whether the interface or the world takes the click: the topmost thing of the movie that takes the
                    // mouse is under it.
                    let over = gui.over();
                    debug!(
                        "gui {}: press {id} at {x:.0},{y:.0}: {}",
                        movie.name,
                        if over { "taken" } else { "not taken" }
                    );
                    taken.0 |= over;
                    if let Some(took) = taken.1.get_mut(slot) {
                        *took |= over;
                    }
                    if id == 1 && taken.0 {
                        talk_asked = tree
                            .0
                            .lock()
                            .unwrap()
                            .written
                            .get("GameModeExplore.GUITargetedPlayer")
                            .and_then(|v| v.trim().parse::<u32>().ok())
                            .filter(|&c| c != 0 && c != u32::MAX);
                    }
                    if id == 0 && taken.0 {
                        portrait_clicked = tree
                            .0
                            .lock()
                            .unwrap()
                            .written
                            .get("GameModeExplore.GUITargetedPlayer")
                            .and_then(|v| v.trim().parse::<u32>().ok())
                            .filter(|&c| c != 0 && c != u32::MAX);
                    }
                    // Left goes to Ruffle's own hit areas (the movies' `onPress`), the listeners are told by the
                    // engine's event for every button.
                    if id == 0 {
                        gui.mouse_button(x, y, 0, true);
                    }
                    gui.mouse_event("onMouseDown", if double { id + 4 } else { id });
                    movie.held[slot] = true;
                }
                if !down {
                    button_up(gui, &mut movie.held, &mut movie.double, id, x, y);
                }
            }
            // The wheel goes to the front screen only, the HUD's movies are not it.
            if front == Some(i) && notches != 0.0 {
                gui.mouse_move(x, y);
                gui.mouse_wheel(f64::from(notches) * 3.0);
            }
        }
        // `SyncButtons` on the capture, brought to the input's buttons (`SendMouseMoves`' last step).
        for call in moves.iter() {
            if let Call::Sync { movie: m, down } = call
                && *m == i
            {
                let mask = pointer::held_mask(movie.held, movie.double);
                let (x, y) = cursor.unwrap_or((0.0, 0.0));
                for call in pointer::sync_buttons(mask, *down) {
                    match call {
                        ButtonCall::Down(id) => {
                            if id == 0 {
                                gui.mouse_button(x, y, 0, true);
                            }
                            gui.mouse_event("onMouseDown", id);
                            movie.held[usize::from(id)] = true;
                        }
                        ButtonCall::Up(id) => button_up(gui, &mut movie.held, &mut movie.double, id, x, y),
                    }
                }
            }
        }
        for &focused in &focus_events {
            gui.set_focus(focused);
        }
        // The keys and the typed characters go to the movie in front under the pointer (`SendKeysAndText` 0x00514C90).
        if keys_to == Some(i) {
            for (message, result) in &ime_messages {
                gui.ime(*message, layout, result.clone());
            }
            for c in keys::typed_characters(&typed, &illegal) {
                gui.text_input(c);
            }
            for event in keys::key_events(&records) {
                gui.key(event);
            }
        }
        for line in gui.take_traces() {
            debug!("gui {} trace: {line}", movie.name);
        }
        // The movie's picture is kept while it is unchanged: Ruffle walks and draws the whole stage at each call, and nine
        // movies of the HUD did that every frame (5 ms of a 13 ms update). A movie with a picture of the engine's own
        // (the paperdoll's figure, drawn by the world) changes without the movie knowing.
        //
        // Over the frame (the vanilla path's layers, paragon-gui layers.rs) a movie that blends with nothing under it keeps
        // its picture in a texture of its own, laid over the scene each frame, and is drawn again only when it changes. One
        // whose blend modes act on the scene (the death screen's) is replayed over it, so drawn each frame: a command buffer
        // can be submitted once, and a movie not drawn would be missing from that frame (the conversation's bars and text
        // alternated with the bare scene, #400).
        let outside = PAPERDOLL_ART.iter().any(|(m, _)| *m == movie.name);
        let over = shared.0.layers.is_on();
        if !movie.drawn || outside || movie.drawn_over != over || gui.needs_render() || (over && gui.replays()) {
            let _span = bevy::log::info_span!("gui render").entered();
            gui.render();
            movie.drawn = true;
            movie.drawn_over = over;
        }
        if over {
            gui.show_kept();
        }
        // Drawn over the frame, the movie has no picture of its own.
        let own = gui.texture().filter(|_| !shared.0.layers.is_on());
        shared.0.frames.lock().unwrap()[i] = own.map(|texture| (texture, movie.image.id()));
    }
    drop(lending);
    // For the cursor's pick (controls.rs `update_cursor`): MouseOverInterface (0x00511420) and GUITargetedPlayer.
    pointer_over.over = raw.pointer.over_interface(true);
    // The default cursor (`ScaleformManager::Update` 0x00516760): the capture movie's, else the topmost one under the pointer's.
    {
        let mut t = tree.0.lock().unwrap();
        let cursor_of = |m: &Movie| {
            t.cursors
                .get(&m.name)
                .map_or(GUI_MOVIE_CURSOR, String::as_str)
                .to_owned()
        };
        let live = |m: &&Movie| m.gui.is_some();
        let of = |at: Option<usize>| at.and_then(|i| movies.0.get(i)).filter(live).map(cursor_of);
        let capture = of(raw.pointer.capture);
        let topmost = of(raw.pointer.front());
        // `GUI.Dragging` (StartDraggingMessage 0x0060F3D0 sets it, StopDragging clears it).
        pointer_over.asked.append(&mut t.cursor_asks);
        let kept = std::mem::take(&mut pointer_over.cursor);
        pointer_over.cursor =
            paragon_core::input::cursor::interface_default(pointer_over.over, capture, topmost, t.drag.active, kept);
    }
    pointer_over.targeted_player = tree
        .0
        .lock()
        .unwrap()
        .written
        .get("GameModeExplore.GUITargetedPlayer")
        .and_then(|v| v.trim().parse::<i64>().ok())
        .filter(|&c| c != 0 && c != -1 && c != i64::from(u32::MAX))
        .and_then(|c| u32::try_from(c).ok());
    if talk_asked.is_some() {
        asked.0 = talk_asked;
    }
    if let Some(member) = portrait_clicked {
        let add = keyboard.pressed(KeyCode::ShiftLeft) || keyboard.pressed(KeyCode::ShiftRight);
        if paragon_core::party_members(&world.0).contains(&member) {
            let changed = paragon_core::select(&mut paragon_core::Functions::new(&mut world.0), member, add);
            info!(
                "portrait click: {} {}",
                world.0.get(member).map_or("?", |o| o.tag.as_str()),
                if changed { "selected" } else { "kept" }
            );
        }
    }
    // `HandleMessage_InvokeCallbackMessage` (0x0060ED40) finds the movie by name and calls it now, hidden or not, and comes to
    // nothing with none loaded: what the loop above has left of the callbacks.
    let left = {
        let mut t = tree.0.lock().unwrap();
        let (callbacks, rest): (Vec<Invoke>, Vec<Invoke>) = std::mem::take(&mut t.invokes)
            .into_iter()
            .partition(|c| c.argument.is_some());
        t.invokes = rest;
        callbacks
    };
    for call in left {
        match movies
            .0
            .iter_mut()
            .find(|m| m.name == call.movie)
            .and_then(|m| m.gui.as_mut())
        {
            Some(gui) => {
                let args: Vec<_> = call.argument.into_iter().map(ExternalValue::String).collect();
                gui.invoke(&call.object, &call.method, &args);
            }
            None => debug!("gui: no movie {} for {}.{}", call.movie, call.object, call.method),
        }
    }
    // The posted stops the loop above has left (`HandleMessage_StopMovieMessage` 0x00511A50, delivered in the GUI update
    // after the movies' step): each stops the loaded movie of its name, hidden or not, and is dropped with none loaded.
    let stops = {
        let mut t = tree.0.lock().unwrap();
        let (stops, rest): (Vec<Invoke>, Vec<Invoke>) = std::mem::take(&mut t.invokes)
            .into_iter()
            .partition(Invoke::is_stop_movie);
        t.invokes = rest;
        stops
    };
    for stop in stops {
        let loaded: Vec<usize> = (0..movies.0.len()).filter(|i| movies.0[*i].gui.is_some()).collect();
        let names: Vec<&str> = loaded.iter().map(|i| movies.0[*i].name.as_str()).collect();
        let (found, _handled) = paragon_core::views::handle_message_stop_movie_message(&stop.movie, &names);
        match found {
            Some(at) => stop_movie(&mut movies.0[loaded[at]]),
            None => debug!("gui: no movie {} to stop", stop.movie),
        }
    }
    scripted(&mut movies);
}

/// Scripted input for pictures and tests: `PARAGON_GUI_CLICK="x,y[,seconds]"` clicks the first movie.
fn scripted(movies: &mut Movies) {
    let Ok(spec) = std::env::var("PARAGON_GUI_CLICK") else {
        return;
    };
    let v: Vec<f64> = spec.split(',').filter_map(|s| s.trim().parse().ok()).collect();
    let [x, y, rest @ ..] = v.as_slice() else { return };
    let at = rest.first().copied().unwrap_or(3.0) as f32;
    let Some(movie) = movies.0.first_mut() else { return };
    let (elapsed, started) = (movie.elapsed, movie.started);
    let Some(gui) = movie.gui.as_mut() else { return };
    if !started {
        return;
    }
    // The frame the time is crossed in: 20 ms either side is the same frame at any rate worth having.
    if (elapsed - at).abs() < 0.02 {
        gui.mouse_move(*x, *y);
        gui.mouse_button(*x, *y, 0, true);
    } else if (elapsed - at - 0.1).abs() < 0.02 {
        gui.mouse_button(*x, *y, 0, false);
    }
}

/// What character creation has been given so far, by the movie's messages, until its end makes the hero (the engine's
/// GUICharGen sends each to the module as the CHARGEN_* events; make_character is what those events come to).
#[derive(Resource, Default)]
pub(crate) struct CharGenState {
    /// What the player has spent, as the paperdoll keeps it for the character file (0x007B70C0, 0x007B8900).
    picks: paragon_core::chargen::Picks,
    gender: i32,
    race: i32,
    class: i32,
    background: i32,
    /// chargenmorphcfg.xml's lists (the appearance sliders' ranges), read once.
    morph_config: Option<daolib_sys::MorphConfig>,
    /// The head preset the sliders stand on: the Preset slider's value as the paperdoll keeps it (+0x298, 0x0080ACA8), whose
    /// whole part is its place in the race and gender's `heads` (0x0080AC50), and its file.
    preset_at: f32,
    preset: Vec<u8>,
    /// What the editor's reset and the preset's load add to it (appearance::loaded_edits), made as the preset is loaded.
    loaded: Vec<crate::ui::appearance::Edit>,
    /// What the head was last made from (the preset and the sliders moved), so that it is made again only on a change.
    head_made: Option<(f32, Vec<(u8, f32)>)>,
}

/// The appearance page's groups and sliders made again for the race and gender chosen (GUIPaperdoll builds them for the
/// hero's, 0x0080ADA0), their first values read back from the head preset at `state.preset_at` (0x0080AC50,
/// gui_appearance.rs). The movie's values written for the old ones are let go.
fn appearance_sliders(state: &mut CharGenState, tree: &mut Tree, install: &daolib_sys::Index, talks: &Talks) {
    if state.race == 0 {
        return;
    }
    if state.morph_config.is_none() {
        // `Load` (0x00802290) makes the lists whether or not the file is found: with none, each only its empty entry.
        let bytes = install.read("chargenmorphcfg.xml").unwrap_or_else(|e| {
            warn!("character creation: chargenmorphcfg.xml: {e}");
            Vec::new()
        });
        state.morph_config = Some(daolib_sys::MorphConfig::load(&bytes));
    }
    let Some(config) = &state.morph_config else { return };
    let gender = if state.gender == 2 { 2 } else { 1 };
    let rg = crate::ui::appearance::race_gender(state.race, gender);
    let lists = crate::ui::appearance::lists(config, rg);
    state.preset = crate::ui::appearance::preset(&lists, state.preset_at)
        .and_then(|name| install.read(&name.to_ascii_lowercase()).ok())
        .filter(|file| crate::ui::appearance::load_head_preset_by_name(Some(file)).is_some())
        .unwrap_or_default();
    state.loaded =
        crate::ui::appearance::loaded_edits(install, &state.preset, state.race, gender, state.background, config);
    let mut loaded = daolib_sys::HeadPreset::parse(&state.preset).ok();
    if let Some(p) = loaded.as_mut() {
        for edit in &state.loaded {
            edit.apply(p);
        }
    }
    let preset = loaded.as_ref().and_then(|p| p.compose(install).ok());
    let models = loaded.as_mut().map(|p| p.models()).unwrap_or_default();
    let name = |id: u32| talks.string(id).unwrap_or_default();
    tree.appearance = crate::ui::appearance::AppearanceView {
        groups: crate::ui::appearance::groups(&name),
        sliders: crate::ui::appearance::sliders(
            &lists,
            state.race,
            gender,
            state.background,
            preset.as_ref().map(crate::ui::appearance::preset_head).as_ref(),
            &models,
            state.preset_at,
            &name,
        ),
        beard: false,
    };
    // The portrait sliders read the paper creature's portrait record, which the appearance scene's start filled from the
    // Default row (0x00739D20, getters 0x007FE900 to 0x007FE9C0).
    let pose = crate::ui::portrait::paper_default(install);
    for s in &mut tree.appearance.sliders {
        if let Some(v) = crate::ui::portrait::slider_value(&pose, s.id) {
            s.value = v;
            s.stored = v;
        }
    }
    tree.written
        .retain(|path, _| !path.starts_with("GUICharGen.AppearanceSliders."));
    state.head_made = None;
}

/// The head the appearance sliders make, made again when the movie moves one (GUIPaperdoll's setters queue
/// CommandCreateMorph, 0x00802BF0) and given to the paperdoll's figure (character::make_head). A new place of the Preset
/// slider loads that preset and reads the sliders back from it (0x0080AC50).
fn appearance_head(tree: Res<SharedTree>, install: Res<Install>, talks: Res<Talks>, mut state: ResMut<CharGenState>) {
    let mut t = tree.0.lock().unwrap();
    make_appearance_head(&mut state, &mut t, &install.0, &talks);
}

/// [`appearance_head`]'s work, which `CommitHeadMorph` (0x00803000) also has done before it takes the head: the
/// paperdoll's queued commands run (0x00803060 to 0x00803116), so the head is the one the sliders stand on.
fn make_appearance_head(state: &mut CharGenState, t: &mut Tree, install: &daolib_sys::Index, talks: &Talks) {
    if t.front_end != 1 || state.race == 0 || t.appearance.sliders.is_empty() {
        return;
    }
    // The sliders the movie has moved, with their values.
    let moved = |t: &Tree| crate::ui::appearance::moved(&t.appearance.sliders, &t.written);
    let mut now = moved(t);
    if let Some(&(_, at)) = now.iter().find(|(id, _)| *id == 0x28) {
        // `SetHeadPreset` (0x0080AD80) gives the value as the movie sets it to `LoadHeadPreset`, which keeps it (+0x298).
        state.preset_at = at;
        appearance_sliders(state, t, install, talks);
        now = moved(t);
    }
    let key = (state.preset_at, now);
    if state.head_made.as_ref() == Some(&key) {
        return;
    }
    let Some(config) = &state.morph_config else { return };
    let gender = if state.gender == 2 { 2 } else { 1 };
    let head = crate::ui::appearance::HeadOf {
        config,
        race: state.race,
        background: state.background,
        gender,
        preset: &state.preset,
        loaded: &state.loaded,
        sliders: &t.appearance.sliders,
        moved: &key.1,
    };
    let beard = crate::ui::appearance::head_bearded(&head);
    match crate::ui::appearance::compose(install, &head) {
        Ok(morph) => crate::creature::character::make_head(Some(morph)),
        Err(e) => warn!("character creation: the head: {e}"),
    }
    t.appearance.beard = beard;
    // A beard sets the mouth's, the cheeks', the chin's and the jaw's sliders to 0 in the editor (0x00809980's setters),
    // which the movie is shown (seen in the game: they stay 0 when the beard is taken off again). The build's own setters
    // ask for no other head (`CommandCreateMorph::Execute` 0x007C11D0's building byte): the head stands made from the
    // sliders as they are left.
    let rg = crate::ui::appearance::race_gender(state.race, gender);
    let Tree {
        appearance, written, ..
    } = t;
    let left = crate::ui::appearance::command_create_morph_execute(&mut appearance.sliders, written, rg, beard);
    state.head_made = Some((key.0, left));
}

/// The party member a right click on a portrait is for: the portrait's rollover made it the cursor's target
/// (`GameModeExplore.GUITargetedPlayer`), and the engine's primary action on another member of the party is to talk to it
/// (0x0070CAD0's kind 3, lib-agent-2's reading of 0x00712830; DAOLib dev/GUI.md).
#[derive(Resource, Default)]
struct TalkAsked(Option<u32>);

fn portrait_talk(
    mut asked: ResMut<TalkAsked>,
    world: Res<ScriptWorld>,
    dialogue: Res<crate::conversation::dialogue::Dialogue>,
    mut starts: MessageWriter<crate::conversation::dialogue::StartConversation>,
) {
    let Some(member) = asked.0.take() else { return };
    // Another member than the one controlled, the controlled creature having no order (the engine's rule), and no
    // conversation playing.
    if dialogue.is_playing()
        || member == paragon_core::controlled(&world.0)
        || !world.0.idle(paragon_core::controlled(&world.0))
        || !paragon_core::party_members(&world.0).contains(&member)
    {
        return;
    }
    if let Some(dialog) = paragon_core::conversation::conversation_resref(&world.0, member) {
        let tag = world.0.get(member).map_or_else(String::new, |o| o.tag.clone());
        info!("portrait right click: talk to {tag}");
        starts.write(crate::conversation::dialogue::StartConversation {
            owner: member,
            tag,
            file: dialog.to_owned(),
            forced: false,
        });
    }
}

/// The creation screen's name (`TempCharName`, +0xE8, filed by `GUICharGen`'s constructor 0x0073B460), which the movie writes
/// before it sends `CharGenSelectName`.
const TEMP_CHAR_NAME: &str = "GUICharGen.TempCharName";

/// Whether a creation screen's message raises an event that changes the hero (its choices, points and abilities).
fn changes_hero(message: &str) -> bool {
    matches!(
        message.split_once(' ').map_or(message, |(name, _)| name),
        "GUICharGen.CharGenStart"
            | "GUICharGen.CharGenSelectGender"
            | "GUICharGen.CharGenSelectRace"
            | "GUICharGen.CharGenSelectClass"
            | "GUICharGen.CharGenSelectSpecialization"
            | "GUICharGen.CharGenSelectBackground"
            | "GUICharGen.CharGenAssignAttribute"
            | "GUICharGen.CharGenAssignAbility"
    )
}

/// The tree's `front_end` once creation is over and the game is under way (tree.rs): what the loading mode creation's end
/// asks for (`SetGameMode(9, ..)` at 0x007FCB35, in `HandleMessage_CharGenEndMessage` 0x007FCA90) leaves the front end in.
const FRONT_END_GAME: u8 = 2;

/// The front end's and character creation's messages. True where it was one.
fn chargen_message(
    message: &str,
    state: &mut CharGenState,
    tree: &SharedTree,
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: &Talks,
) -> bool {
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    let tokens: Vec<&str> = args.split_whitespace().collect();
    let select = name
        .strip_prefix("GUICharGen.")
        .and_then(SelectKind::from_name)
        .map(|kind| Select::parse(kind, &tokens));
    let shared = tree;
    let mut tree = shared.0.lock().unwrap();
    // CharGenSelectGender/Race/Class/Specialization/Background `<creature> <old> <new> <update appearance>`
    // (0x00736760, 0x00736860, 0x007369F0, 0x00736B80, 0x00736C80): the steps of `Select::handle_message`. The events
    // run at once on the module with the message's creature as object 0. Then, only where the message's update flag is
    // set, the paper creature is rebuilt (the figure follows the hero, stage.rs) and the head's first preset loaded (the
    // sliders go back to it). Creation's screen always has its paperdoll.
    if let Some(select) = select {
        let chosen = select.new;
        match select.kind {
            SelectKind::Gender => state.gender = chosen,
            SelectKind::Race => {
                state.race = chosen;
                tree.chargen_race = chosen;
            }
            SelectKind::Class => {
                state.class = chosen;
                tree.chargen_class = chosen;
            }
            SelectKind::Background => {
                state.background = chosen;
                tree.chargen_background = chosen;
            }
            SelectKind::Specialization => {}
        }
        drop(tree);
        let module = world.0.module();
        for step in select.handle_message(module, true) {
            match step {
                SelectStep::DeliverNow(event) => {
                    let kind = event.kind;
                    if let Err(e) = crate::scripting::event_now(world, install, cache, Some(talks), module, event) {
                        warn!("character creation: event {kind}: {e}");
                    }
                }
                SelectStep::RebuildPaperCreature(_) => {}
                SelectStep::LoadHeadPreset => {
                    state.preset_at = 0.0;
                    appearance_sliders(state, &mut shared.0.lock().unwrap(), install, talks);
                }
            }
        }
        return true;
    }
    match name {
        // New Game (`LoadModule <movie> single player`, `GuiFSCommand::LoadModule` 0x0051B8D0, `load_module`): the module is
        // loaded and its start events sent (front_end below); its start script plays the intro, whose end opens creation
        // (StartCharGen). The load itself (`CClientExoApp::LoadModule` 0x005D95C0) is the single player campaign's alone: no
        // other module is made (scripting::world_of_campaign).
        //
        // Left: the add-in asked of is never enabled here. `AddInsManager::IsEnabled` (0x005EF260) reads the add-in record's
        // enabled byte (+0x15D), which the install's index does not give (its add-in records are a name and a title), and
        // the screen the branch pushes, NewGame (scene 0x3F, the add-in campaigns' choice), is one Paragon has not: taking the
        // branch would only leave the start menu with no way into a game. Should it be taken, the message goes to its handler.
        "LoadModule" => {
            if tree.front_end == 0 {
                use paragon_core::panels::messages::{LoadModuleStep, SINGLE_PLAYER_MODULE, load_module};
                let (movie, module) = args.split_once(' ').unwrap_or((args, ""));
                let module = match load_module(movie, module.trim(), |_| false) {
                    LoadModuleStep::PushGuiScreen(screen) => {
                        drop(tree);
                        // The message sent, 0x004D20C0 at 0x0051BA27.
                        let push = format!("PushGUIScreenMessage {screen}");
                        return screen_message(&push, shared, world, install, cache, talks);
                    }
                    LoadModuleStep::Load(module) => module,
                };
                if module.eq_ignore_ascii_case(SINGLE_PLAYER_MODULE) {
                    tree.front_end = 3;
                    tree.module_asked = true;
                    tree.pushed.clear();
                    tree.screen = Screen::None;
                    info!("front end: new game, the module loaded");
                } else {
                    warn!("front end: no campaign {module} but the single player one");
                }
            }
        }
        // The voice page's pick and audition. With the creation screen up and its paper creature made, `SetSoundSet <name>`
        // gives the paper creature that set without making it the default (`HandleMessage_SetSoundSetMessage` 0x0060B9C0 →
        // `ForScript_SetSoundSet(name, 0)` 0x006BD0E0), and `TestSoundSet <entry>` plays that entry of its set, forced, at
        // probability 1.0 (0x0060BA20 → `ForScript_PlaySoundSet` 0x006B5740); anywhere else both are unhandled. The hero's
        // own set is the script's, from CharGenSelectAppearanceAndSoundSet's event below. The paper creature (the paperdoll's
        // +0x5C attribute, +0x110 of the screen) is the hero, which the screen gives it with
        // `GUIPaperdoll::Refresh(hero, ...)` at 0x007384C4 and 0x00738785 (below; CHARGEN.md lists the callers).
        // The message's string (+4) is the set's name whole; with no paper creature the message is unhandled.
        "GUI.SetSoundSet" => {
            let hero = world.0.hero();
            let paper = world.0.get(hero).is_some().then_some(hero);
            let screen = tree.front_end == 1;
            return paragon_core::chargen::handle_message_set_sound_set(&mut world.0, screen, paper, args.trim());
        }
        "GUI.TestSoundSet" => {
            let hero = world.0.hero();
            let paper = world.0.get(hero).is_some().then_some(hero);
            let screen = tree.front_end == 1;
            let entry = tokens.first().and_then(|t| t.parse::<i32>().ok()).unwrap_or_default();
            return paragon_core::chargen::handle_message_test_sound_set(&mut world.0, screen, paper, entry);
        }
        // `CharGenStartAppearanceScene <forward> <seeded>` (0x00739D20): whichever page it begins, the head is reset
        // (`CAppearance::ResetHead` 0x0074BA60, called at 0x00739E44, and the head saved before is forgotten,
        // `ClearPlayerCharMorph` 0x007FEED0 at 0x00739E4F) before the message's words are read (0x00739E54). Going forward
        // (the first word 1) with the second 0 the paperdoll loads its first head preset (`LoadHeadPreset(0)`, 0x00739E7A), so
        // the sliders go back to its values; otherwise the preset stays. The sliders are made again either way (0x0073A0C6 on),
        // from the head as it then is.
        "GUICharGen.CharGenStartAppearanceScene" => {
            crate::creature::character::clear_player_char_morph();
            if tokens.first() == Some(&"1") && tokens.get(1).is_none_or(|seeded| *seeded == "0") {
                state.preset_at = 0.0;
            }
            appearance_sliders(state, &mut tree, install, talks);
        }
        // `CharGenResetCreature` (HandleMessage_CharGenResetCreatureMessage 0x00738410), which the movie sends as its first
        // scene, the choice between a new hero and an imported one, starts (CharGen.as StartScene_CharacterGeneration):
        // `CharGenCreature` cleared, the player reset for creation (`ResetForCharGen` 0x0069E120, the player there always,
        // 0x0073848A not taken), and the new hero kept as the screen's creature (+0xC0, the world's hero) and given to the
        // paperdoll (`GUIPaperdoll::Refresh(hero, 1, 1)` at 0x007384C4: its preset reloaded, the slider at 0, so the sliders
        // go back to the first preset's values; the figure follows the hero's looks, stage.rs), then `CharGenCreature`
        // published again as the new hero (0x007384CB: the tree's `chargen_creature`, the world's hero each frame).
        "GUICharGen.CharGenResetCreature" => {
            let hero = paragon_core::chargen::reset_for_char_gen(&mut world.0, |w, hero| {
                crate::scripting::hero_template_script(w, install, hero, "default_player");
                crate::ui::stage::dress_as_default_player(w, install, hero);
            });
            tree.chargen_creature = None;
            state.preset_at = 0.0;
            appearance_sliders(state, &mut tree, install, talks);
            info!("character creation: the hero made again ({hero})");
        }
        // The import page's two (HeroImportScene.as): `ImportHero <hero> <save>` as the page is left with Import
        // (HandleMessage_ImportHeroMessage 0x007386B0: the whole hero, the saves listed again, the call at 0x00738744) and
        // `UpdateHeroAppearance <hero> <save> <refresh>` as a hero or a save is picked (0x00738550: the looks alone, the saves
        // listed again where the message's third is 1, `cmp [eax+0xC],1; setz` at 0x007385C0, the call at 0x007385DE).
        // `CharGenCreature` is cleared first; a failed import leaves it so (0x0073874B, 0x007385E5). Else the party's hero
        // is the creature (0x00738774: none fails the whole import), given to the paperdoll without the preset reload
        // (`Refresh(hero, 0, 1)` at 0x00738785 and 0x00738624: the figure follows its looks, stage.rs), and published as
        // `CharGenCreature` again (the world's hero each frame). The whole import's online telemetry ('GAME' 'PIMP',
        // 0x0073880E) is the online service's.
        "GUICharGen.ImportHero" | "GUICharGen.UpdateHeroAppearance" => {
            let mut n = tokens.iter().map(|t| t.parse::<usize>().unwrap_or(0));
            let (hero, save, third) = (n.next().unwrap_or(0), n.next().unwrap_or(0), n.next());
            let whole = name == "GUICharGen.ImportHero";
            let refresh = whole || third == Some(1);
            tree.chargen_creature = None;
            let class_id = tree
                .members
                .iter()
                .find(|m| m.id == tree.hero)
                .and_then(|m| m.attributes.get(&paragon_core::CURRENT_CLASS))
                .map_or(0, |a| a.1 as i32);
            let play_time = world.0.play_time();
            let imported = tree.saves.import_hero_from_save(
                hero,
                save,
                refresh,
                |saves| crate::ui::saves::list_saves(saves, class_id, play_time, install, talks),
                |entry| {
                    let save = crate::save::savegame::open(&entry.load)
                        .map_err(|e| warn!("character creation: import: {e}"))
                        .ok()?;
                    crate::save::savegame::import_hero(&mut world.0, install, talks, &save, !whole).then(|| {
                        let w = &world.0;
                        let name = w
                            .get(w.hero())
                            .and_then(|h| h.strings.get("name").cloned())
                            .unwrap_or_default();
                        crate::save::savewrite::hero_folder(&name)
                    })
                },
            );
            if imported && whole {
                info!("character creation: the hero imported from save {save} of hero {hero}");
            }
        }
        // The screen's other events, each raised at once on the module with the hero as object 0, as the engine raises them
        // (AIMaster::DeliverNow; DAOLib dev/CHARGEN.md, "The events"): sys_chargen applies each to the hero, whose tokens
        // the pages read back (the attribute page shows `Attributes.<n>.Total` as the assignment changed it, the skills'
        // and the talents' lists come from FindAbilityChains over what the hero has learned). `CharGenStart <creature>
        // <mode>` (0x00736680, core's `handle_message_char_gen_start_message`): CHARGEN_START for the message's creature,
        // int 0 the mode. Creation's screen always has its paperdoll; its refresh of the source creature is the figure's
        // own following of the hero here (stage.rs), so that step has nothing to do.
        "GUICharGen.CharGenStart" => {
            let creature = tokens.first().and_then(|t| t.parse::<u32>().ok()).unwrap_or(0);
            let mode = tokens.get(1).and_then(|t| t.parse::<i32>().ok()).unwrap_or(0);
            drop(tree);
            use paragon_core::chargen::CharGenStartStep;
            for step in paragon_core::chargen::handle_message_char_gen_start_message(&world.0, creature, mode, true) {
                if let CharGenStartStep::DeliverNow(event) = step {
                    let module = event.creator;
                    if let Err(e) = crate::scripting::event_now(world, install, cache, Some(talks), module, event) {
                        warn!("character creation: event 44: {e}");
                    }
                }
            }
        }
        // `CharGenAssignAttribute <creature> <attribute> <points>` (0x007FCD90, `AssignAttribute::handle_message`):
        // ASSIGN_ATTRIBUTES at once on the module, one per change, with the message's creature as object 0; the paperdoll
        // keeps the points for the character file (0x007B70C0).
        "GUICharGen.CharGenAssignAttribute" => {
            drop(tree);
            let assign = AssignAttribute::parse(&tokens);
            state.picks.assign_attribute(assign.attribute as u32, assign.points);
            let module = world.0.module();
            let event = assign.handle_message(module);
            let kind = event.kind;
            if let Err(e) = crate::scripting::event_now(world, install, cache, Some(talks), module, event) {
                warn!("character creation: event {kind}: {e}");
            }
        }
        // `CharGenAssignAbility <creature> <ability> <specialization>` (0x007FCE60, `AssignAbility::handle_message`):
        // ASSIGN_ABILITIES at once on the module with the message's creature as object 0, the ability negative where it is
        // taken back; with no module nothing is raised and the message is not handled. The paperdoll keeps the abilities
        // for the character file (0x007B8900).
        "GUICharGen.CharGenAssignAbility" => {
            drop(tree);
            let assign = AssignAbility::parse(&tokens);
            state.picks.assign_ability(assign.ability);
            let module = world.0.module();
            let Some(event) = assign.handle_message(&world.0) else {
                return false;
            };
            let kind = event.kind;
            if let Err(e) = crate::scripting::event_now(world, install, cache, Some(talks), module, event) {
                warn!("character creation: event {kind}: {e}");
            }
        }
        // `CharGenSelectAppearanceAndSoundSet <creature> 0 <sound set>` (0x00736E10,
        // `handle_message_char_gen_select_appearance_and_sound_set`): SELECT_SOUNDSET at once on the module, object 0 the
        // message's creature, string 0 the set; then the screen's paperdoll (always there) saves the portrait and commits
        // the head (`CommitHeadMorph` 0x00803000 at 0x00736EDA): the paper creature is the hero's figure (stage.rs) and
        // the paperdoll's hero the world's. The portrait's save (0x007FECF0) writes the save's hero record, which a game
        // made at creation has none of (a new game lets the `LoadedGame` go, savegame.rs), so it writes nothing.
        "GUICharGen.CharGenSelectAppearanceAndSoundSet" => {
            drop(tree);
            let message = paragon_core::chargen::SelectAppearanceAndSoundSet::parse(&tokens);
            let steps = paragon_core::chargen::handle_message_char_gen_select_appearance_and_sound_set(
                &world.0, &message, true,
            );
            for step in steps {
                match step {
                    paragon_core::chargen::AppearanceAndSoundSetStep::DeliverNow(event) => {
                        let (kind, target) = (event.kind, event.target);
                        if let Err(e) = crate::scripting::event_now(world, install, cache, Some(talks), target, event) {
                            warn!("character creation: event {kind}: {e}");
                        }
                    }
                    paragon_core::chargen::AppearanceAndSoundSetStep::SavePortraitSettingsToPlayerChar => {}
                    paragon_core::chargen::AppearanceAndSoundSetStep::CommitHeadMorph => {
                        let hero = world.0.hero();
                        let hero = world.0.get(hero).map(|_| hero);
                        crate::scripting::with_functions(world, install, cache, Some(talks), |f| {
                            crate::creature::character::commit_head_morph(
                                f,
                                hero.is_some(),
                                || make_appearance_head(state, &mut shared.0.lock().unwrap(), install, talks),
                                hero,
                            );
                        });
                    }
                }
            }
        }
        // `CharGenSelectName <creature>` (0x00736F00, core's `handle_message_char_gen_select_name_message`): the name the
        // screen keeps (`GUICharGen.TempCharName`, which the movie writes first), "Hero" written back where it is empty;
        // SELECT_NAME for the message's creature; that creature made the party's hero.
        "GUICharGen.CharGenSelectName" => {
            let creature = tokens.first().and_then(|t| t.parse::<u32>().ok()).unwrap_or(0);
            let temp = tree.written.get(TEMP_CHAR_NAME).cloned().unwrap_or_default();
            drop(tree);
            use paragon_core::chargen::SelectNameStep;
            for step in paragon_core::chargen::handle_message_char_gen_select_name_message(&world.0, creature, &temp) {
                match step {
                    SelectNameStep::WriteTempCharName(name) => {
                        shared.0.lock().unwrap().written.insert(TEMP_CHAR_NAME.to_owned(), name);
                    }
                    SelectNameStep::DeliverNow(event) => {
                        let module = event.creator;
                        if let Err(e) = crate::scripting::event_now(world, install, cache, Some(talks), module, event) {
                            warn!("character creation: event 49: {e}");
                        }
                    }
                    SelectNameStep::SetHero(hero) => {
                        let data = crate::scripting::install_data::InstallData::new(install, Some(talks));
                        paragon_core::set_party_hero(&mut world.0, Some(&data), hero);
                    }
                }
            }
        }
        // Creation's screen hidden (Quick Play's or Play's difficulty asked, CharGen.PromptDifficulty, or the review's Play):
        // the engine closes the movie, which is told so (`FinishSceneFromGame`, SceneManager.EndMovie), and the movie's
        // FinishScene sends CharGenEnd with its exit point when the player ended it (CharGen.bUserExit; DAOLib
        // dev/CHARGEN.md, "CharGenEnd's int 1").
        "GUI.HideFullScreenGUI" if tree.front_end == 1 => {
            tree.invokes
                .push(Invoke::new("chargen", "_root", "FinishSceneFromGame"));
        }
        // `CharGenEnd <creature> 0 <exit point>` (CharGenEndMessage, 0x007FCA90): the end of creation, CHARGEN_END in
        // create mode with the movie's exit point (1 Quick Play, 2 every page), the events due drained, and
        // `CharGenCreature` cleared. Creation's screen is up, with its paperdoll.
        "GUICharGen.CharGenEnd" if tree.front_end == 1 => {
            // The message's three words as they are (+4, +8, +0xC), the movie's exit point among them.
            let end = paragon_core::chargen::CharGenEnd::parse(&tokens);
            drop(tree);
            // The screen's steps at their turn: the loading mode asked for (`SetGameMode(9, ..)` at 0x007FCB35, only with a
            // module and in mode 0) is the front end left for the game, and the token cleared last (0x007FCD5B).
            let host = |step: &paragon_core::chargen::CharGenEndStep| {
                let mut tree = shared.0.lock().unwrap();
                match step {
                    paragon_core::chargen::CharGenEndStep::SetGameModeLoading => tree.front_end = FRONT_END_GAME,
                    paragon_core::chargen::CharGenEndStep::ClearCharGenCreature => tree.chargen_creature = None,
                    _ => {}
                }
            };
            // Every choice was run as it was made: only the end is left.
            match crate::scripting::chargen::end_character(world, install, cache, Some(talks), &end, true, host) {
                Ok(_) => info!(
                    "front end: the hero made (race {}, class {}, background {}, exit {})",
                    state.race, state.class, state.background, end.exit
                ),
                Err(e) => warn!("front end: {e}"),
            }
        }
        // `CharGenGoBack` (GameModeCharGen, 0x007192A0): `CharGen.GoBack` on the creation movie, if it is up.
        "GameModeCharGen.CharGenGoBack" | "CharGenGoBackMessage" if tree.front_end == 1 => {
            tree.invokes.push(Invoke::new("chargen", "CharGen", "GoBack"));
        }
        // Creation's exit to the start menu: the game made again from the start (gui_saves::run_jobs).
        "GameModeController.ExitToStartMenu" | "GameModeController.ExitToStartMenuMessage" => {
            tree.to_start_menu = true;
        }
        _ => return false,
    }
    true
}

/// `SetFullScreenGUIMessage` (GOG 0x0060B260) does nothing for the world map (scene 0x10) while the world map's GUI status
/// (`SetWorldMapGuiStatus`, which 0x00700150 reads) is 0. Hiding the one up is not an open.
pub(crate) fn world_map_refused(asked: Option<Screen>, up: Screen, gui_status: i32) -> bool {
    asked == Some(Screen::WorldMap) && up != Screen::WorldMap && gui_status == 0
}

/// `DragonAgeGUISystem::HandleMessage_HideGUIScreenMessage` (0x0060FAF0): a name that is no scene does nothing (the id -1,
/// 0x0060FB04); else `HideAndUnstack` (0x0060FAC0): the scene closed and taken off the full-screen stack. The screen on top
/// is closed through `closing` (its `FinishScene` first, then the pop); one under it is taken out at once. The GUI mode's
/// finish when the stack is left empty (`GameModeGUI::SetFinished` 0x00717BA0, at 0x0060FB35) is `screen_pause`'s leave.
pub(crate) fn handle_message_hide_gui_screen_message(tree: &mut Tree, name: &str) {
    if let Some(screen) = Screen::named(name) {
        if tree.top() == screen {
            tree.closing = true;
        } else {
            tree.pushed.retain(|s| *s != screen);
            if tree.screen == screen {
                tree.screen = Screen::None;
            }
        }
    }
}

/// The book screens' messages (the inventory, the character record, the level-up): which is up, and what the inventory's
/// equip, unequip, drop, tabs, sort and character arrows do. True where it was one.
fn screen_message(
    message: &str,
    tree: &SharedTree,
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: &Talks,
) -> bool {
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    let name = name.strip_prefix("GUI.").unwrap_or(name);
    let n: Vec<i32> = args.split_whitespace().filter_map(|a| a.parse().ok()).collect();
    // The creature a `GUI.SelectedChar` message goes to.
    let controlled = paragon_core::controlled(&world.0);
    let who = tree.0.lock().unwrap().selected_char.unwrap_or(controlled);
    match name {
        // `ToggleFullScreenGUI <scene>` (HandleMessage_ToggleFullScreenGUIMessage 0x0060F2A0): the scene's id from its name
        // (an unknown name is not handled); hides the full-screen stack (`HideFullScreenGUIMessage`'s handler 0x0060B2E0:
        // `FinishFullScreenGUIForMode` 0x0060B200, then the pop of every id) if the scene is the top of it, else shows it
        // as `SetFullScreenGUIMessage` does (any other full-screen GUI is hidden first).
        "ToggleFullScreenGUI" | "ToggleFullScreenGUIMessage" | "SetFullScreenGUIMessage" | "SetFullScreenGUI" => {
            let shared = tree;
            let mut tree = shared.0.lock().unwrap();
            // Not in a conversation or a cutscene (the key is not bound there, and the navbar is not shown). A script's
            // `SetFullScreenGUI` there is the exe's `SetGameMode(3)` request (0x0060B260 → 0x005D5E90), which the controller keeps
            // until the mode is over (`World::mode_request_waits`); it is shown then ([`screen_keys`] sends it again). The last
            // one asked wins: the handler calls `GameModeGUI::SetScreen` (0x0060B2B7) at each request, though the mode request
            // waits, and it only overwrites the mode's screen field (+0x14, 0x007183C0).
            if tree.game_mode.is_dialog_or_cutscene() && tree.front_end == 2 && name.starts_with("SetFullScreenGUI") {
                tree.pending_screen = Some(args.trim().to_owned());
                return true;
            }
            if tree.game_mode.is_dialog_or_cutscene() || tree.front_end != 2 {
                return true;
            }
            // The key N and a script's open alike (`world_map_refused`).
            if world_map_refused(Screen::named(args), tree.screen, world.0.interface.world_map.gui_status) {
                debug!("gui: the world map's GUI status is 0: no world map");
                return true;
            }
            match Screen::named(args) {
                // The screen up is hidden (its `FinishScene` first, as a hide does).
                Some(screen) if tree.top() == screen && !name.starts_with("SetFullScreenGUI") => {
                    tree.closing = true;
                }
                Some(screen) => {
                    tree.show_screen(screen);
                    world.0.interface.open_container = None;
                    // The skills' and the spells' list is there before the movie's first read of it.
                    let selected = tree.members.get(tree.selected).map(|m| m.id);
                    drop(tree);
                    if let Some(creature) = selected {
                        abilities_chains(shared, world, install, cache, talks, creature);
                    }
                    // The journal's show fills its groups (0x00708280) before the movie reads them.
                    if screen == Screen::Journal {
                        crate::ui::journal::on_show(shared, world, install, talks);
                    }
                }
                None => debug!("gui: no screen {args} yet"),
            }
        }
        // Tab and Shift+Tab in a menu: the next or previous of the ring, only while exactly one full-screen GUI is up (the
        // stack +0x1E8..+0x1EC holds one id, 0x006118AC), shown as SetFullScreenGUI shows it (ShowOnlyFullScreen
        // 0x00611740); a screen not in the ring does not cycle.
        // `DisplayLastFullScreenGUIMessage` (0x00611780): the game into the GUI mode (`SetGameMode(3, 0, 0)`), and the last menu
        // of the ring shown again by `ShowOnlyFullScreen` (0x00611740), the inventory before any was.
        "DisplayLastFullScreenGUIMessage" => {
            let last = tree.0.lock().unwrap().last_ring();
            return screen_message(
                &format!("SetFullScreenGUI {}", last.name()),
                tree,
                world,
                install,
                cache,
                talks,
            );
        }
        "CycleFullScreenGUIRightMessage" | "CycleFullScreenGUILeftMessage" => {
            let next = tree.0.lock().unwrap().cycle_full_screen_gui(name.contains("Right"));
            if let Some(next) = next {
                return screen_message(
                    &format!("SetFullScreenGUI {}", next.name()),
                    tree,
                    world,
                    install,
                    cache,
                    talks,
                );
            }
        }
        // A screen over the one up (the Escape menu's Save Game and Load Game), and a hide of one by its name.
        "GameModeController.PushGUIScreen" | "PushGUIScreenMessage" => {
            let mut tree = tree.0.lock().unwrap();
            match Screen::named(args) {
                Some(screen) => tree.handle_message_push_gui_screen_message(screen),
                // A screen Paragon has not (the start menu's downloadable content and player profile): the menu, which hid
                // its buttons for it, has them back, as if it had been closed at once.
                None if tree.front_end == 0 => {
                    debug!("gui: no screen {args}: the start menu's buttons back");
                    tree.invokes
                        .push(Invoke::new("startmenu2", "StartMenu", "ShowContents"));
                }
                None => warn!("gui: no screen {args} to push"),
            }
        }
        // (The item examined's Close sends `GUI.HideGUIScreen ItemExamine`, ItemExamine.as.) A hide of one screen by its name is
        // `HideAndUnstack` (0x0060FAC0): the scene closed by id and taken off the full-screen stack; `PopGUIScreenMessage`
        // (0x0060F270) is the stack's top popped, and the mode finished (`FinishFullScreenGUIForMode`) when the stack is empty
        // (screen_keys' Escape).
        "GameModeController.HideGUIScreen" | "HideGuiScene" | "HideGUIScreen" => {
            handle_message_hide_gui_screen_message(&mut tree.0.lock().unwrap(), args);
        }
        // The message box (`Popups.ShowDialogBox` has set its text and buttons under GUIPopupLayer): the popup movie is told to
        // show it, and takes the pointer and the keys until a button is pressed (`HandleMessage_ShowDialogBoxMessage` 0x0060BB60:
        // the popup layer made sure of, then `PopupLayer.ShowDialogBoxFromGame` if its movie is found).
        "ShowDialogBox" => {
            let mut tree = tree.0.lock().unwrap();
            tree.popup = true;
            tree.invokes
                .push(Invoke::new("popuplayer", "PopupLayer", "ShowDialogBoxFromGame"));
        }
        // `<movie> <function path> <argument>`: a button's callback (`_root.DialogBoxCallback0` of the movie that asked) or
        // a movie's own call, made as HandleMessage_InvokeCallbackMessage (0x0060ED40) makes it (`Invoke::invoke_callback`).
        "InvokeCallback" | "GameModeController.InvokeCallbackMessage" | "InvokeCallbackMessage" => {
            let mut tree = tree.0.lock().unwrap();
            if let Some(call) = Invoke::invoke_callback(args) {
                tree.invokes.push(call);
            }
            if name == "InvokeCallback" {
                tree.handle_message_dialog_box_closed_message();
            }
        }
        // The Escape menu's Quit (MainMenu.as:170): back to the start menu, the game let go (gui_saves::run_jobs).
        "GameModeController.ExitToStartMenuMessage" | "GameModeController.ShutDownToStartMenuMessage" => {
            tree.0.lock().unwrap().to_start_menu = true;
        }
        // Spending the points (`GoToLevelUp <creature> <flag>`: the record's button 0, a level-up alert's 1). The handler
        // (0x0060C700) opens nothing: it runs PLAYERLEVELUP (0x18) at once on the module with object 0 the creature, whose
        // sys_chargen asks StartCharGen(creature, 1) out of combat in explore or the GUI (DAOLib dev/CHARGEN.md; `front_end`
        // answers). The creature is the controlled one where the flag is set and it may level up by its +0xB84, else the
        // message's where CCCreature::CanLevelUp (0x006ACBC0) says so, else nobody.
        "GoToLevelUp" => {
            let asked = n.first().and_then(|c| u32::try_from(*c).ok());
            let flagged = n.get(1).is_some_and(|f| *f != 0);
            let can = |c: u32| {
                tree.0
                    .lock()
                    .unwrap()
                    .members
                    .iter()
                    .any(|m| m.id == c && m.can_level_up)
            };
            let target = levelup_target(
                controlled,
                world.0.interface.can_level_up.contains(&controlled),
                flagged,
                asked,
                can,
            );
            if let Some(creature) = target {
                run_chargen(world, install, cache, talks, creature, 24, vec![]);
            }
        }
        // `GoToItem <item>` (handler 0x00606A70): the Inventory full screen: the handler (decompiled) builds `SetFullScreenGUIMessage "Inventory"` and sends it, and reads nothing
        // of the message, the item included.
        "GoToItem" => return screen_message("SetFullScreenGUI Inventory", tree, world, install, cache, talks),
        // `GoToGuiWithFollowerMessage <screen> <follower>` (handler 0x0060B430): a follower of the party's pool only
        // (`CCParty::IsInPartyPool`), then its screen full screen; the next GUI mode opens on it (0x00606C60, `screen_pause`).
        "GoToGuiWithFollower" | "GoToGuiWithFollowerMessage" => {
            let pool = paragon_core::party_pool(&world.0);
            let Some((screen, follower)) = paragon_core::go_to_gui_with_follower(args, &pool) else {
                return true;
            };
            tree.0.lock().unwrap().gui_follower = Some(follower);
            return screen_message(
                &format!("SetFullScreenGUI {screen}"),
                tree,
                world,
                install,
                cache,
                talks,
            );
        }
        // Every dialog result's (0x0060FB50).
        "DialogBoxClosed" | "DialogBoxClosedMessage" => {
            tree.0.lock().unwrap().handle_message_dialog_box_closed_message()
        }
        // The level-up screen's events, as the engine raises them from its messages (DAOLib dev/CHARGEN.md): each is run at once
        // on the module with the creature as object 0, and sys_chargen applies it. `GUILevelUp::HandleMessage_CharGenStartMessage`
        // 0x00733D10 raises event 0x2C with the message's creature (+4) as object 0 and its int (+8) as int 0, and
        // `HandleMessage_CharGenSelectLevelupClassMessage` 0x00733DD0 event 0x34 the same way, both through `AIMaster::DeliverNow`.
        // `CharGenEnd <creature> <mode> <exit point>` (`GUICharGenBase::HandleMessage_CharGenEndMessage` 0x007FCA90): a
        // level-up's end, CHARGEN_END with the message's mode and exit point, and `CharGenCreature` cleared; the creation
        // screen is not up, so no paperdoll.
        "GUILevelUp.CharGenEnd" => {
            // The message's three words as they are (+4, +8, +0xC).
            let words: Vec<&str> = args.split_whitespace().collect();
            let end = paragon_core::chargen::CharGenEnd::parse(&words);
            let paperdoll = tree.0.lock().unwrap().front_end == 1;
            // The token cleared at its turn, last (0x007FCD5B). The level-up movie ends in its own mode, never creation's 0,
            // so no loading mode is asked for from here.
            let host = |step: &paragon_core::chargen::CharGenEndStep| {
                if *step == paragon_core::chargen::CharGenEndStep::ClearCharGenCreature {
                    tree.0.lock().unwrap().chargen_creature = None;
                }
            };
            match crate::scripting::chargen::char_gen_end(
                world,
                install,
                cache,
                Some(talks),
                &end,
                paperdoll,
                |_| {},
                host,
            ) {
                Ok(_) => info!("level-up: the end {end:?}"),
                Err(e) => warn!("level-up: {e}"),
            }
        }
        "GUILevelUp.CharGenStart"
        | "GUILevelUp.AutoLevelUp"
        | "GUILevelUp.CharGenAssignAbility"
        | "GUILevelUp.CharGenSelectLevelupClass" => {
            let Some(&creature) = n.first() else { return true };
            let creature = creature as u32;
            let module = world.0.module();
            // A message's field the movie left out keeps its default, 0 (ui/messages.rs).
            let int = |i: usize| n.get(i).copied().unwrap_or(0);
            let event = match name {
                // 0x00733D10.
                "GUILevelUp.CharGenStart" => {
                    paragon_core::chargen::level_up_handle_message_char_gen_start_message(module, creature, int(1))
                }
                // 0x007FCF60.
                "GUILevelUp.AutoLevelUp" => {
                    paragon_core::chargen::handle_message_auto_level_up_message(module, creature)
                }
                // The base's handler, as creation's (0x007FCE60): with no module nothing is raised.
                "GUILevelUp.CharGenAssignAbility" => {
                    let tokens: Vec<&str> = args.split_whitespace().collect();
                    let Some(e) = AssignAbility::parse(&tokens).handle_message(&world.0) else {
                        return true;
                    };
                    e
                }
                // 0x00733DD0.
                _ => paragon_core::chargen::level_up_handle_message_char_gen_select_levelup_class_message(
                    module,
                    creature,
                    int(1),
                ),
            };
            run_event(world, install, cache, talks, event);
        }
        "GUICharGen.CharGenAssignAttribute" | "GUICharGen.CharGenAssignAbility"
            if tree.0.lock().unwrap().screen == Screen::LevelUp =>
        {
            let (Some(&creature), Some(&a), Some(&b)) = (n.first(), n.get(1), n.get(2)) else {
                return true;
            };
            let kind = if name == "GUICharGen.CharGenAssignAttribute" {
                paragon_core::CHARGEN_ASSIGN_ATTRIBUTES
            } else {
                paragon_core::CHARGEN_ASSIGN_ABILITIES
            };
            let module = world.0.module();
            let mut event = paragon_core::EventData::new(kind);
            event.creator = module;
            event.target = module;
            event.objects = vec![creature as u32];
            event.ints = vec![a, b];
            run_event(world, install, cache, talks, event);
        }
        // The portraits' select-all toggle (Portraits.as SelectAllToggle_mc: both buttons send it), as `=` does
        // (follow.rs): ToggleFullPartySelectMessage (0x00636E40).
        "Party.ToggleFullPartySelectMessage" | "ToggleFullPartySelectMessage" => {
            paragon_core::select_all(&mut world.0);
        }
        // The portraits' hold toggle writes the party's HoldPositions (Portraits.as HoldPositionToggle_mc: SetValue
        // Party.HoldPositions true, the second button false; party +0xA4, as H toggles it, 0x0062F1F0).
        // `HideMainInterface` (V, Alt+Z; keymap.rs): the HUD's scenes down, or back (0x00606720 flips +0x1F8).
        "ToggleMainInterfaceMessage" => {
            tree.0.lock().unwrap().toggle_main_interface();
        }
        "Party.HoldPositions" => {
            world.0.party_state.hold = matches!(args.trim(), "true" | "1");
        }
        // The quickbar movie's lock and expansion (Quickbar.as: SetValue after a click on the lock, after a drag of the
        // handle): the party's attributes, which the save keeps (`CCParty::WriteToSave` 0x006343A0).
        "Party.QuickbarLocked" => {
            world.0.party_state.quickbar_locked = matches!(args.trim(), "true" | "1");
        }
        "Party.QuickbarExpandValue" => {
            world.0.party_state.quickbar_expand = args.trim().parse().unwrap_or(0.0);
        }
        // The map movie's zoom and legend (Map.as: SetValue as the map closes): the player's attributes, which the save
        // keeps with the player (16295, 16296).
        "Player.MapZoom" => {
            if let Ok(zoom) = args.trim().parse() {
                world.0.map_zoom = zoom;
            }
        }
        "Player.LegendVisible" => {
            world.0.legend_visible = matches!(args.trim(), "true" | "1");
        }
        // The appearance page's Background slider set (`GUIPaperdoll::SetPortraitBackground` 0x007FF450): the party hero's
        // record takes the value the paper creature's took.
        crate::ui::portrait::BACKGROUND_SET => {
            if let Ok(value) = args.trim().parse() {
                paragon_core::chargen::set_portrait_background(&mut world.0, value);
            }
        }
        // `SelectAdjacentCharacter` (0x0060EE60; next 0x0060F3B0, previous 0x0060F3C0): the screens' creature steps through the
        // active party from the one selected, wrapping, and the controlled creature stays who it is (`SetSelectedChar`
        // 0x0060C830). With the record up the module is told at once: event 95, CHAR_RECORD_OPENED, object 0 the new one.
        //
        // In camp (`IsInCamp` 0x0062F250, the controlled area's AREA_PARTY_CAMP) the walk is the party's pool (+0x244), else the
        // active party's (+0x234).
        //
        // INFERRED (#169): the party's +0x100 list of ids is taken as empty; `CCParty::RebuildBar` writes it (call at 0x00635F2E)
        // from the bar members' SummonedCreatureID (+0x614; 0x006BBCB0 sets it at 0x006BBED3 from a lone matching effect's
        // object 1, else -1), and that effect is not modelled.
        "SelectNextCharacterMessage"
        | "SelectPreviousCharacterMessage"
        | "SelectNextCharacter"
        | "SelectPreviousCharacter" => {
            let members = if tree.0.lock().unwrap().in_camp {
                paragon_core::party_pool(&world.0)
            } else {
                paragon_core::members_in_order(&world.0)
            };
            let summons: &[u32] = &[];
            let state = |c: u32| paragon_core::follower_state_of(&world.0, c);
            // The call at 0x0060F3B2 (the next one's handler).
            let next = paragon_core::adjacent_member(&members, who, name.starts_with("SelectNext"), summons, state); // 0x0060F3B2
            if let Some(next) = next {
                let record_up = {
                    let mut t = tree.0.lock().unwrap();
                    t.set_selected_char(Some(next));
                    t.up(Screen::CharacterRecord)
                };
                if record_up {
                    run_chargen(world, install, cache, talks, next, 95, vec![]);
                }
                // The skills' and the spells' screen reads the new creature's list as soon as it is told of it.
                abilities_chains(tree, world, install, cache, talks, next);
            }
        }
        // `RepairItemMessage` (CCItem's handler 0x00752CD0): the click (`PlayGUISound` row 0x4D, "Click") and the item's
        // slot 0x54 called with 0. A text reaches it through the text registry (`RegisterText` 0x006130A0), as a movie's
        // `SendMessage` does; no code of the exe sends it (the handler has no callers, DAOLib's dev notes), so no
        // shipped movie is known to (ledger_notes.csv).
        "RepairItem" | "RepairItemMessage" => {
            let Some(&item) = n.first() else { return true };
            let moved = crate::scripting::with_functions(world, install, cache, Some(talks), |f| {
                paragon_core::repair_item_gui(f, item as u32)
            });
            tree.0.lock().unwrap().gui_sounds.extend(moved.sound_row);
        }
        "SelectedChar.EquipItem" | "SelectedChar.UnequipItem" | "SelectedChar.DropItem" => {
            let Some(&item) = n.first() else { return true };
            let item = item as u32;
            let slot = n.get(1).copied().unwrap_or(255);
            // EquipItemMessage (0x006BE330) and UnequipItemMessage (0x006BC050): the click by the item's type, and
            // the inventory's full overlay for an unequip the backpack refused.
            let moved = crate::scripting::with_functions(world, install, cache, Some(talks), |f| match name {
                "SelectedChar.EquipItem" => paragon_core::equip_item_gui(f, who, item, slot),
                "SelectedChar.UnequipItem" => paragon_core::unequip_item_gui(f, who, item),
                _ => paragon_core::drop_item_gui(f, who, item),
            });
            {
                let mut t = tree.0.lock().unwrap();
                t.gui_sounds.extend(moved.sound_row);
            }
            flash_if_full(tree, moved.flash_full);
            info!("gui: {name} {item} {slot}: {}", moved.done);
        }
        // The quickbar's swap button (EffectBar.as `OnButtonAction`) and the swap key through it (keymap.rs
        // `SwapWeaponSets` → `Quickbar.SwitchWeaponSet` → the button's push): `CCCreature::HandleMessage` for
        // SwitchWeaponSetMessage (0x006AB380) clears the creature's commands (ClearAllCommands(1)) when the one it is
        // doing (+0x2DC's first, its byte +2, 0x0073C600) is an attack (1) or an ability (0x19), switches to the next set
        // (ForScript_SwitchWeaponSet(-1): the set the movie sends is not read) and refreshes its quickbar (0x0071D4A0).
        // The movie's `GUI.SelectedChar.SwitchWeaponSet` reaches that handler as `SetQuickslot` does (DAOLib dev/GUI.md): `BuildSendMessage`
        // (0x00524E30) cuts the text at its last dot, finds the object `GUI.SelectedChar` in the data tree and sends the message
        // to its receiver (slot +0x4C, the creature the attribute holds).
        "SelectedChar.SwitchWeaponSet" => {
            let busy = matches!(
                paragon_core::current_command_type(&world.0, who),
                paragon_core::ATTACK | paragon_core::USE_ABILITY
            );
            if busy {
                world.0.clear_all_commands_hard(who);
            }
            crate::scripting::with_functions(world, install, cache, Some(talks), |f| {
                paragon_core::switch_weapon_set(f, who, -1);
                paragon_core::update_quickbar_usable(f, who);
            });
        }
        "SelectedChar.SwitchWeaponSetNow" => {
            if let Some(&set) = n.first() {
                crate::scripting::with_functions(world, install, cache, Some(talks), |f| {
                    paragon_core::switch_weapon_set(f, who, set);
                });
            }
        }
        // `FindAbilityChains <creature> <type> <mode>`: the level-up's list of that type for the creature, made by
        // paragon-core's `ability_chains` (the one rule of what it has and can learn) and served under `CharGenCreature.Stats`.
        "GameModeController.FindAbilityChains" => {
            let (Some(&c), Some(&kind), Some(&mode)) = (n.first(), n.get(1), n.get(2)) else {
                return true;
            };
            make_chains(tree, world, install, cache, talks, c as u32, kind, mode);
        }
        // The inventory's gift (its radial menu's Gift, or a gift dropped on the paperdoll): `GiftItem <follower> <item>`, the
        // follower the one selected in the party bar (gui_approval.rs).
        "GameModeController.GiftItem" => {
            let (Some(&follower), Some(&item)) = (n.first(), n.get(1)) else {
                return true;
            };
            info!("gui: gift {item} to {follower}");
            // The gift screen's GiftItemMessage handler (0x00718210, run by the message, no CALL of it); its DeliverNow CALL is 0x007182A6.
            crate::scripting::with_functions(world, install, cache, Some(talks), |f| {
                paragon_core::gift_item(f, follower as u32, item as u32) // the handler's work, 0x007182A6
            });
        }
        // An alert faded out or clicked (notifications.gfx's `Alert.Hide`).
        "Party.HideAlert" => {
            if let Some(&kind) = n.first() {
                tree.0.lock().unwrap().alerts.hide(kind);
            }
        }
        // A banner played to its end (UberNotificationArea's `ClearHeadAlert`): CCParty's HideUberAlertMessage (0x0062F240).
        "Party.HideUberAlert" => crate::ui::approval::hide_uber(&mut tree.0.lock().unwrap().alerts, &world.0),
        // A quest alert's click (Alert.as `OnButtonAction`): `GoToQuest <resref> <completed>` (GoToQuestMessage, handler
        // 0x00606860): the Journal's NotificationQuest and NotificationQuestIsCompleted set (0x00707DB0), then
        // `SetFullScreenGUIMessage("Journal")`
        // (0x00605DB0, sent at 0x006068A7). The completed flag comes as the movie read `.QuestCompleted`, "0" or "1" here
        // (the engine's message takes a byte from a Boolean, gui-09: Paragon's tree answers the member as a number).
        "GoToQuest" => {
            let mut words = args.split_whitespace();
            let quest = words.next().unwrap_or_default().to_owned();
            let completed = words
                .next()
                .is_some_and(|c| c == "true" || c.parse::<f64>().is_ok_and(|v| v != 0.0));
            info!("gui: go to quest {quest} (completed {completed})");
            tree.0.lock().unwrap().journal_scene.go_to_quest(quest, completed);
            return screen_message("SetFullScreenGUI Journal", tree, world, install, cache, talks);
        }
        // `GoToCodex <entry>` (handler 0x00606910): 0x00707E30 points the journal at it, then the Journal full screen.
        "GoToCodex" => {
            let entry = args.split_whitespace().next().unwrap_or_default().to_owned();
            tree.0.lock().unwrap().journal_scene.go_to_codex(entry);
            return screen_message("SetFullScreenGUI Journal", tree, world, install, cache, talks);
        }
        // `GoToJournalPRCTab [<content>]` (handler 0x006069C0): 0x00707EA0 opens on the content tab, then the Journal.
        "GoToJournalPRCTab" => {
            let content = args.split_whitespace().next().unwrap_or_default().to_owned();
            tree.0.lock().unwrap().journal_scene.go_to_journal_prc_tab(content);
            return screen_message("SetFullScreenGUI Journal", tree, world, install, cache, talks);
        }
        // The tutorial box's Next or Close (popuplayer's `Tutorials.ConsumeTutorial`, 0 the head, else all).
        "Tutorials.ConsumeTutorial" => crate::ui::tutorials::consume(world, n.first().copied().unwrap_or(0)),
        "GUIItemExamine.ShowItemExamine" => crate::ui::examine::show(&mut tree.0.lock().unwrap(), args),
        // `SetItemListFilterMessage` (GUIInventory's handler 0x00731B10): the backpack view's filter by the tab's key
        // (`FilteredGroupedItemView::SetFilterByKey`), and the screen keeps the tab (+0x1F4).
        "GUIInventory.SetItemListFilter" => tree.0.lock().unwrap().category = n.first().copied().unwrap_or(0),
        // `SetBackpackSortMessage` (GUIInventory's handler 0x00731D60): `CCParty::SetBackpackSort` (0x00630380) sets the
        // backpack location's sort, the party's (saved as 16299), then the views are refreshed.
        "GUIInventory.SetBackpackSort" => {
            let sort = n.first().copied().unwrap_or(0);
            world.0.party_state.backpack_sort = sort;
            tree.0.lock().unwrap().sort = sort;
        }
        "GUIInventory.ClearNewlyAcquiredFlag" => {
            if let Some(&id) = n.first() {
                paragon_core::clear_newly_acquired(&mut world.0, id as u32);
            }
        }
        _ => return false,
    }
    true
}

/// The creature `GoToLevelUp` (0x0060C700) raises its event for: the controlled one where the message's flag is set and that
/// creature's +0xB84 says it may, else the message's where it can level up.
fn levelup_target(
    controlled: u32,
    controlled_may: bool,
    flagged: bool,
    asked: Option<u32>,
    can_level_up: impl Fn(u32) -> bool,
) -> Option<u32> {
    if controlled_may && flagged {
        return Some(controlled);
    }
    asked.filter(|c| can_level_up(*c))
}

/// The level-up's list of a type for a creature, made by paragon-core's `ability_chains` (the one rule of what it has and can
/// learn) and served under `CharGenCreature.Stats`. The handlers' `GetCreatureById` (0x005D58C0) is called at 0x007180A0
/// (`GameModeGUI::HandleMessage_FindAbilityChainsMessage` 0x00718090) and at 0x0071945F (`GameModeCharGen`'s 0x00719450).
#[allow(clippy::too_many_arguments)]
fn make_chains(
    tree: &SharedTree,
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: &Talks,
    creature: u32,
    kind: i32,
    mode: i32,
) {
    // 0x007180A9 / 0x00719466: an id that is no creature makes no list and leaves the served ones.
    let Some(entries) = crate::scripting::with_functions(world, install, cache, Some(talks), |f| {
        paragon_core::handle_message_find_ability_chains_message(f, creature, kind, mode)
    }) else {
        return;
    };
    let views = entries
        .into_iter()
        .map(|entry| {
            let cell = |column: &str| {
                install
                    .worksheet_cell(1, entry.id, column)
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
            let name = install
                .worksheet_cell(1, entry.id, "Label")
                .ok()
                .and_then(|c| c.text().map(str::to_owned))
                .unwrap_or_default();
            crate::ui::tree::ChainView { entry, name, columns }
        })
        .collect::<Vec<_>>();
    debug!(
        "level-up: {} abilities of type {kind} listed for {creature} (mode {mode})",
        views.len()
    );
    let mut t = tree.0.lock().unwrap();
    t.chains.insert(kind, views);
    t.chains_made = t.chains_made.wrapping_add(1);
}

/// The skills' or the spells' list for a creature, made now where that screen is up (gui_abilities.rs).
fn abilities_chains(
    tree: &SharedTree,
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: &Talks,
    creature: u32,
) {
    let kind = {
        let t = tree.0.lock().unwrap();
        match t.screen {
            Screen::Skills => 3,
            Screen::SpellsTalents => match t.members.iter().find(|m| m.id == creature) {
                Some(m) if m.class_has_mana => 2,
                Some(_) => 1,
                None => return,
            },
            _ => return,
        }
    };
    make_chains(
        tree,
        world,
        install,
        cache,
        talks,
        creature,
        kind,
        crate::ui::abilities::SPELLBOOK,
    );
}

/// While the level-up screen is up its three lists are kept for the creature (the engine answers `FindAbilityChains` as the
/// message is sent, before the movie's next statement reads the list, which a message taken a frame later cannot do): made again
/// when the creature's abilities, level or attributes change. The skills' and the spells' screen likewise, for the creature
/// selected, in the book's mode (gui_abilities.rs).
#[allow(clippy::too_many_arguments)]
fn levelup_chains(
    tree: Res<SharedTree>,
    mut world: ResMut<ScriptWorld>,
    install: Res<Install>,
    mut cache: ResMut<crate::scripting::ScriptCache>,
    talks: Res<Talks>,
    mut last: Local<Option<(u32, u64)>>,
) {
    let (creature, mode, kinds) = {
        let tree = tree.0.lock().unwrap();
        if tree.screen == Screen::LevelUp {
            (tree.levelup, 2, vec![1, 2, 3])
        } else if let Some(kind) = crate::ui::abilities::kind(&tree)
            && let Some(m) = tree.members.get(tree.selected)
        {
            (m.id, crate::ui::abilities::SPELLBOOK, vec![kind])
        } else {
            *last = None;
            return;
        }
    };
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    if let Some(o) = world.0.get(creature) {
        let mut abilities: Vec<i32> = o.abilities.iter().copied().collect();
        abilities.sort_unstable();
        abilities.hash(&mut h);
        for p in 1..=6 {
            paragon_core::property(&world.0, creature, p, 1).to_bits().hash(&mut h);
        }
        paragon_core::property(&world.0, creature, 15, 1).to_bits().hash(&mut h);
    }
    mode.hash(&mut h);
    kinds.hash(&mut h);
    let now = (creature, h.finish());
    if *last == Some(now) {
        return;
    }
    *last = Some(now);
    for kind in kinds {
        make_chains(&tree, &mut world, &install.0, &mut cache, &talks, creature, kind, mode);
    }
}

/// One of the level-up screen's events on the module, its errors logged.
fn run_chargen(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: &Talks,
    creature: u32,
    kind: i32,
    ints: Vec<i32>,
) {
    match crate::scripting::chargen::chargen_event_on(
        world,
        install,
        cache,
        Some(talks),
        creature,
        kind,
        ints.clone(),
        Vec::new(),
    ) {
        Ok(_) => info!("level-up: event {kind} {ints:?} for {creature}"),
        Err(e) => warn!("level-up: event {kind}: {e}"),
    }
}

/// A screen's event a core rule made, run at once on its module, its errors logged.
fn run_event(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: &Talks,
    event: paragon_core::EventData,
) {
    let (kind, ints, module) = (event.kind, event.ints.clone(), event.creator);
    match crate::scripting::event_now(world, install, cache, Some(talks), module, event) {
        Ok(_) => info!("level-up: event {kind} {ints:?}"),
        Err(e) => warn!("level-up: event {kind}: {e}"),
    }
}

/// The keys' messages of the screens and of the explore and combat modes (input.rs; `Input::RegisterActions`
/// 0x006E30D0), each let through only by the groups on (`RegisterInputMessages` 0x006DC900): a `Toggle<Screen>`
/// action's `ToggleFullScreenGUIMessage <Screen>`, `ToggleMainMenu`'s `ToggleFullScreenGUIMessage MainMenu` (Escape,
/// barred while an ability is aimed), Escape's fixed `PopGUIScreenMessage` (the screen and death modes'),
/// `QuickLoad`'s `LoadGameMessage -1 2`, `SwapWeaponSets`' `InvokeCallbackMessage Quickbar Quickbar.SwitchWeaponSet`
/// and `HideMainInterface`'s `ToggleMainInterfaceMessage`.
///
/// INFERRED (#169), until the interface pushes its own contexts (`PushContext` 0x005205A0): a popup, a pushed screen, the
/// Escape menu and the world map's travel keep the screens' keys from opening another, as the movies' contexts would.
/// (A movie's `PushContext` fscommand, 0x005205A0, pushes its context on the input stack, 0x00890CA0: which messages
/// a pushed context lets through is the movie's own `EnableGameMessage` and `BlockGameMessage` calls.)
fn screen_keys(
    mut keys: MessageReader<crate::input::KeyMessage>,
    tree: Res<SharedTree>,
    messages: Res<Messages>,
    world: Res<ScriptWorld>,
    mut quicksave: ResMut<QuickSaveKey>,
) {
    use crate::input::KeyMessage;
    let mut tree = tree.0.lock().unwrap();
    // A screen asked for during a conversation or a cutscene is shown when the mode that held its request is over.
    if tree.front_end == 2
        && !tree.game_mode.is_dialog_or_cutscene()
        && let Some(screen) = tree.pending_screen.take()
    {
        messages
            .0
            .lock()
            .unwrap()
            .push(format!("GUI.SetFullScreenGUI {screen}"));
    }
    // The creation screen's key for going back a page (`CharGenGoBackMessage`, GameModeCharGen's group): the mode's handler
    // (0x007192A0) invokes `CharGen.GoBack` on the creation movie.
    if tree.front_end == 1 {
        let mut out = messages.0.lock().unwrap();
        for m in keys.read() {
            if let KeyMessage::Other(text) = m
                && text.split(' ').next() == Some("CharGenGoBackMessage")
            {
                out.push("GameModeCharGen.CharGenGoBack".into());
            }
        }
        return;
    }
    if tree.front_end != 2 {
        return;
    }
    let mut out = messages.0.lock().unwrap();
    let playing = world.0.interface.game_mode.is_explore_or_combat()
        && !tree.popup
        && !tree.any_screen()
        && tree.container.is_none();
    let mut escape = false;
    let mut menu = false;
    for m in keys.read() {
        match *m {
            KeyMessage::PopGUIScreen => escape = true,
            KeyMessage::ToggleScreen("MainMenu") => menu = true,
            // No navbar button for the world map: the navbar's are CharacterRecord to MainMenu, Map the area's.
            KeyMessage::ToggleScreen(scene) => {
                if !tree.popup && tree.screen != Screen::MainMenu && tree.pushed.is_empty() {
                    out.push(format!("GUI.ToggleFullScreenGUI {scene}"));
                }
            }
            KeyMessage::CycleScreen(right) => out.push(
                if right {
                    "CycleFullScreenGUIRightMessage"
                } else {
                    "CycleFullScreenGUILeftMessage"
                }
                .into(),
            ),
            KeyMessage::ToggleMainInterface => out.push("ToggleMainInterfaceMessage".into()),
            KeyMessage::QuickLoad if playing => out.push("LoadGameMessage -1 2".into()),
            KeyMessage::QuickSave if playing => quicksave.0 = true,
            KeyMessage::SwitchWeaponSet if playing => {
                out.push("InvokeCallbackMessage Quickbar Quickbar.SwitchWeaponSet".into())
            }
            // The one GUI message a binding may make (0x00611A20); the groups have let its text through.
            KeyMessage::Other(text) if text.starts_with("InvokeCallbackMessage ") => out.push(text.into()),
            KeyMessage::Other(text) if !crate::ui::messages::bindable(text) => {
                debug!("gui: a binding may not make {text}");
            }
            _ => {}
        }
    }
    // Dead, the one binding is PopGUIScreenMessage: Escape closes the load screen pushed over the death screen.
    if tree.game_mode == GameMode::Dead {
        if escape && let Some(top) = tree.pushed.last() {
            out.push(format!("GameModeController.HideGUIScreen {}", top.class()));
        }
        return;
    }
    // (Nor while the world map animates a travel: its movie has pushed the DisableAll context.)
    if (escape || menu)
        && !tree.closing
        && !tree.popup
        && tree.screen != Screen::PartyPicker
        && tree.map_leg == crate::ui::map::Leg::None
    {
        if let Some(top) = tree.pushed.last() {
            out.push(format!("GameModeController.HideGUIScreen {}", top.class()));
        } else if tree.screen == Screen::MainMenu {
            out.push("GameModeController.HideGUIScreen MainMenu".into());
        } else if tree.screen != Screen::None || tree.container.is_some() {
            out.push("GUI.HideFullScreenGUI".into());
        } else if menu {
            // The explore context's own binding: the Escape menu.
            out.push("GUI.ToggleFullScreenGUI MainMenu".into());
        }
    }
}

/// `QuickSave`'s `SaveGameMessage -1 2` (F5), which only the explore mode's group lets through
/// (`Input::RegisterInputMessages` 0x006DC900: the explore group and the training tutorial's, not combat's), asked
/// with no screen or message box up (`screen_keys`), for the save, which needs the whole world.
#[derive(Resource, Default)]
pub struct QuickSaveKey(bool);

/// The Saving scene's state between the save (saving.rs) and the tree the movie is shown by, and the quicksave key.
fn saving_scene(world: &mut World) {
    let tree = world.resource::<SharedTree>().clone();
    if std::mem::take(&mut world.resource_mut::<QuickSaveKey>().0) {
        crate::save::saving::quicksave(world);
    }
    let mut saving = world.resource_mut::<crate::save::saving::Saving>();
    let mut t = tree.0.lock().unwrap();
    if std::mem::take(&mut t.saving_key_frame) {
        saving.key_frame = true;
    }
    if std::mem::take(&mut t.saving_closed) {
        saving.scene_up = false;
        saving.outro = false;
    }
    t.saving_up = saving.scene_up;
    t.saving_outro = saving.outro;
}

/// The book's show and hide on `GUIBookback`'s switches: going up or going away it starts with its contents hidden (OnShow
/// 0x007169D0, `SetShowBookBack(false)` 0x0060B1CD, Close 0x00717090), until its frame 2 asks for them ([`book_message`]). The
/// world map serving as the loading screen (`GameModeLoading::UseWorldMapAsScreen` 0x006C60D5) turns the black backing on, its
/// close (0x0072EF61) off.
fn book_scene(tree: Res<SharedTree>, mut was_up: Local<bool>, mut was_map: Local<bool>) {
    let mut t = tree.0.lock().unwrap();
    let up = t.book_up();
    if up != *was_up {
        *was_up = up;
        t.bookback.show_contents = false;
        // `SetShowBookBack` (0x0060B1A0): the book's scenes shown with the screen, closed when it goes.
        if up {
            t.bookback.book_shown();
        } else {
            t.bookback.book_hidden();
        }
    }
    let map = t.up(Screen::WorldMap);
    if t.loading_map && t.loading_up && map {
        t.bookback.show_black = true;
    }
    if *was_map && !map {
        t.bookback.show_black = false;
    }
    *was_map = map;
}

/// The book's messages, which bookback.gfx and bookfront.gfx send: `GUIBookback.ShowBookContents` (0x00716A40: the pages
/// may show), `ShowBookFront` (0x007170C0), `HideBookFront` (0x00717100) and `HideBookBack` (0x00717120, at the end of
/// the book's outro). True where it was one of them.
///
/// `GUI::GUIBookback::RegisterHandler_ShowBookContentsMessage` (0x007172A0) is this routing for its message: the class
/// `ShowBookContentsMessage` (its name, `GetName` 0x00716C90) is registered to GUIBookback's `HandleMessage` (0x00716A40).
/// `GUI::GUIBookback::RegisterHandler_ShowBookFrontMessage` (0x00717320) is the same for `ShowBookFrontMessage`: it is
/// registered to GUIBookback's `HandleMessage` (0x007170C0, [`paragon_core::views::BookBack::show_book_front`]).
/// `GUI::GUIBookback::RegisterHandler_HideBookFrontMessage` (0x007173A0) is the same for `HideBookFrontMessage`: it is
/// registered to GUIBookback's `HandleMessage` (0x00717100, [`paragon_core::views::BookBack::hide_book_front`]).
/// `GUI::GUIBookback::RegisterHandler_HideBookBackMessage` (0x00717420) is the same for `HideBookBackMessage`: it is
/// registered to GUIBookback's `HandleMessage` (0x00717120, [`paragon_core::views::BookBack::hide_book_back`]).
fn book_message(message: &str, tree: &SharedTree, world: &ScriptWorld) -> bool {
    let name = message.trim();
    let name = name.strip_prefix("GUIBookback.").unwrap_or(name);
    let mut t = tree.0.lock().unwrap();
    match name {
        "ShowBookContents" | "ShowBookContentsMessage" => t.bookback.show_contents = true,
        "ShowBookFront" | "ShowBookFrontMessage" => {
            let state = Some(world.0.interface.world_map.travel.state);
            t.bookback.show_book_front(state);
        }
        "HideBookFront" | "HideBookFrontMessage" => t.bookback.hide_book_front(),
        "HideBookBack" | "HideBookBackMessage" => {
            let shown = t.book_up();
            t.bookback.hide_book_back(shown);
        }
        _ => return false,
    }
    true
}

/// Exit Game (the Escape menu's): the application quits.
fn quit_asked(tree: Res<SharedTree>, mut exit: MessageWriter<AppExit>) {
    if tree.0.lock().unwrap().quit {
        exit.write(AppExit::Success);
    }
}

/// GameModeGUI's leave (0x007188C0) popping every full-screen screen (the GUI's slot 0x40), behind the mode's byte +0x95:
/// the enter sets it (0x0071880C), and GameModeLoading clears it (0x006C60A8, in 0x006C6060) when the world map serves as
/// the loading screen (loading kinds 4, 5 and 7), so a travel's map stays up (DAOLib dev/GUI.md, c9091d3).
///
/// Each is closed (0x0060F240 pops the stack top first, 0x0060F1E0 → the GUI's slot 14, `DragonAgeGUISystem::CloseScene`
/// 0x00606650 → the scene's slot 6, Close): `GUIScene`'s Close (0x00A55910) drops a scene whose mask has no outro bit through
/// `GUISystem::CloseScreen`, and so its movie is finished (`FinishSceneFromGame` → its `FinishScene`). The world map's
/// Close is `GUIWorldMap::Close` (0x0072EF40), the base's and more; its mask is 8 (0x0072ECE0), and its
/// `FinishScene` sends `WorldMapClosed`, which ends the travel (0x00700610). The screens are taken away here at once; each
/// is told by its movie before the movie is dropped (`finishing`). A screen already being told (`closing`) is not told again.
pub(crate) fn pop_full_screens(t: &mut Tree) {
    let told = (t.closing && t.finished).then(|| t.top());
    let popped: Vec<Screen> = t
        .pushed
        .iter()
        .rev()
        .copied()
        .chain(std::iter::once(t.screen))
        .filter(|s| *s != Screen::None && Some(*s) != told)
        .collect();
    t.finishing.extend(popped);
    t.hide_all();
    t.store = None;
    t.chanters = None;
    t.crafting = None;
}

/// Whether a load leaves GameModeGUI's `+0x95` cleared: `GameModeLoading::SetLoadKind` (0x006C63F0, for the kinds 4, 5 and 7 at
/// 0x006C647A, 0x006C64AC and 0x006C64CF) calls `UseWorldMapAsScreen` (0x006C6060), which clears it only with the world map's
/// scene shown (+0xBC, 0x006C607C) and a travel state (`WorldMap::GetTravelState`) that is not 0 (0x006C608E): then the leave
/// pops nothing. Any other load's pops every screen.
fn keeps_world_map_up(world_map_kind: bool, map_shown: bool, travel_state: u8) -> bool {
    world_map_kind && map_shown && travel_state != 0
}

/// A full-screen screen up runs GameModeGUI (3, #202): its coming enters the mode (`World::enter_gui_mode`, 0x007187D0,
/// which pauses, recording whether the game was paused already) and its going leaves it for the standing base mode
/// (`World::leave_gui_mode`, 0x007188C0: the tutorial box goes off, #200), unpausing unless the game was paused at the
/// entry (0x007189A4). A mode that takes 3 away by itself (a conversation, a cutscene, a load) is that leave too: the
/// screens popped ([`pop_full_screens`]) and the pause let go, but for a load whose loading screen is the world map
/// (kinds 4, 5, 7), which keeps the map up and the pause its own.
fn screen_pause(
    tree: Res<SharedTree>,
    mut time: ResMut<Time<Virtual>>,
    mut world: ResMut<ScriptWorld>,
    mut ours: Local<bool>,
    mut was_up: Local<bool>,
    mut entered: Local<bool>,
) {
    let up = {
        let tree = tree.0.lock().unwrap();
        // The party picker is its own mode (12, gui_party.rs), not GameModeGUI. A script's box switches to this mode to be
        // shown (`ShowPendingDialogBox` 0x0060BA80).
        tree.front_end == 2
            && (tree.popup_gui
                || (tree.screen != Screen::PartyPicker && (tree.any_screen() || tree.container.is_some())))
    };
    // The screens as they stand now, which the switch the enter or the leave below makes asks of them (`OnGameModeChanged`
    // runs after the scene is shown: the exe's show comes first, its mode request is taken at the controller's next update).
    report_screens(&tree.0.lock().unwrap(), &mut world.0.interface);
    if std::mem::replace(&mut *was_up, up) == up {
        let interface = &world.0.interface;
        if up && *entered && interface.game_mode != GameMode::Gui {
            *entered = false;
            // GameModeGUI::Leave (0x007188C0) unpauses what entering paused in every case; a world map's load (loading
            // kinds 4, 5, 7) only keeps its screens up for the load's own steps.
            let mut t = tree.0.lock().unwrap();
            let map_loading = interface.game_mode == GameMode::Loading
                && paragon_core::LoadKind::uses_world_map_as_screen(interface.loading_kind);
            let map_loading = keeps_world_map_up(
                map_loading,
                t.screen == Screen::WorldMap,
                interface.world_map.travel.state,
            );
            if !map_loading {
                pop_full_screens(&mut t);
            }
            drop(t);
            if *ours && !interface.gui_was_paused {
                time.unpause();
            }
            *ours = false;
        }
        return;
    }
    if up {
        *entered = true;
        world.0.enter_gui_mode(time.is_paused());
        // The enter's `SelectDefaultCharacter` (0x0060C890, at 0x007188A3): the follower asked for, once, else the controlled
        // creature.
        {
            let mut t = tree.0.lock().unwrap();
            let follower = t.gui_follower.take();
            // With none asked for, the controlled creature unless it is a summon (0x0060C906: `GetSummonEffectObject`).
            let controlled = paragon_core::controlled(&world.0);
            let redirect = world.0.get(controlled).and_then(|o| {
                paragon_core::summon_redirect(
                    &o.effects,
                    controlled,
                    paragon_core::in_pool(&world.0, controlled),
                    world.0.interface.game_mode == GameMode::Gui,
                )
            });
            t.set_selected_char(follower.or(redirect));
        }
        if !time.is_paused() {
            time.pause();
            *ours = true;
        }
    } else {
        *entered = false;
        // A mode that took 3 away in the frame the screen went (Take All's acquire starting a conversation, the Shield of
        // Aeducan's UT_Talk) has made the leave already (`World::switch_mode`), and that leave unpauses as this one would
        // (0x007189A4): without this the pause outlived the screen and froze the conversation.
        let unpause = if world.0.interface.game_mode == GameMode::Gui {
            world.0.leave_gui_mode()
        } else {
            !world.0.interface.gui_was_paused
        };
        if unpause && std::mem::take(&mut *ours) {
            time.unpause();
        } else {
            *ours = false;
        }
    }
}

/// The front end's steps the engine takes outside the movies: the module's load New Game asked for (MODULE_LOAD and
/// MODULE_START sent to the module, whose start plays the intro), creation opened when a script starts it (StartCharGen,
/// mode 0, at the intro's end: sp_module_start's `GEN_START_CHARGEN`, DAOLib dev/CHARGEN.md), and the hero list the menu's
/// Load Game and Resume are enabled by. (The screens the menu pushes show its buttons again themselves as they close:
/// SaveLoad.as:295, the options' likewise.)
#[allow(clippy::too_many_arguments)]
fn front_end(
    tree: Res<SharedTree>,
    mut world: ResMut<ScriptWorld>,
    mut module: ResMut<crate::world::level::ModuleLoaded>,
    video: Res<crate::ui::video::Movies>,
    install: Res<Install>,
    talks: Res<Talks>,
    mut state: ResMut<CharGenState>,
    mut listed: Local<bool>,
    mut cache: ResMut<crate::scripting::ScriptCache>,
) {
    let request = world.0.interface.start_chargen.take();
    let front = {
        let mut t = tree.0.lock().unwrap();
        t.movie_playing = video.busy();
        if std::mem::take(&mut t.module_asked) && module.held {
            module.held = false;
            module.sent = true;
            // The game load's first step resets the play time (`GameModeLoading::UpdateGameLoad` 0x006C76F0, its call to
            // `ResetPlayTime` at 0x006C7892, the total put to 0 at 0x0069D2B3), so the menus and the start-up movies
            // before New Game are not played time.
            world.0.reset_play_time();
            crate::world::level::send_module_events(&mut world.0, false, &install.0, &mut cache, Some(&talks)); // CALL 0x00605430 at 0x006C7B83
        }
        match request {
            Some((_, 0)) if t.front_end == 3 => {
                t.front_end = 1;
                t.chargen_import = world.0.interface.chargen_import_enabled;
                *state = CharGenState::default();
                crate::creature::character::make_head(None);
                state.gender = 1;
                info!("front end: character creation");
            }
            // The level-up (0x0066B0E0, mode 1, no gate): a creature with auto level-up on is sent AutoLevelUpMessage (event
            // 56 on the module, 0x007FCF60); else scene 0x2E on it. (`auto` below, the lock let go first.)
            Some((creature, 1)) if !world.0.interface.auto_level_up.get(&creature).is_some_and(|a| *a != 0) => {
                t.levelup = creature;
                t.show_screen(Screen::LevelUp);
                world.0.interface.open_container = None;
            }
            Some((_, 1)) => {}
            Some((creature, mode)) => debug!("front end: StartCharGen {creature} mode {mode} not answered"),
            None => {}
        }
        t.front_end
    };
    if let Some((creature, 1)) = request
        && world.0.interface.auto_level_up.get(&creature).is_some_and(|a| *a != 0)
    {
        let module = world.0.module();
        let event = paragon_core::chargen::handle_message_auto_level_up_message(module, creature);
        run_event(&mut world, &install.0, &mut cache, &talks, event);
    }
    // The hero list, and its first character chosen, as the start menu comes up (GameModePregame's start, 0x0064CB50 →
    // 0x006D0720).
    if front == 0 && !*listed {
        let reset = crate::ui::saves::Choose::ResetForPregame;
        crate::ui::saves::refresh(&tree, &world, &install.0, &talks, reset); // CALL 0x0064CC20
    }
    *listed = front == 0;
}

/// A message as a movie sends it, for a test (the remote control's `gui` action `send`).
#[cfg_attr(not(feature = "remote"), allow(dead_code))] // the remote control's (remote.rs)
pub fn send(world: &mut World, text: &str) {
    world.resource::<Messages>().0.lock().unwrap().push(text.to_owned());
}

/// What the handlers of a message reach: the interface's data, the script world and its scripts, the talk table, and the two
/// pieces of state the save screens and character creation keep.
pub(crate) struct Cx<'a> {
    pub(crate) tree: &'a SharedTree,
    pub(crate) world: &'a mut ScriptWorld,
    pub(crate) install: &'a daolib_sys::Index,
    pub(crate) cache: &'a mut crate::scripting::ScriptCache,
    pub(crate) talks: &'a Talks,
    pub(crate) job: &'a mut crate::ui::saves::SaveJob,
    pub(crate) chargen: &'a mut CharGenState,
}

/// A message a movie sent (`<path>.<name> <arguments>`) answered by the handler that has it, True where one did. Run as the movie
/// sends it (a hook, [`Lend`]) or, for one sent where nothing was lent, with the frame's messages (`actions`). What needs the
/// Bevy side (the paperdoll's stage, the aim, the dialogue's input) is not here and is queued.
/// The external drag's messages, as `DragonAgeGUISystem` registers them: `StartDraggingMessage` to its handler 0x0060F3D0
/// (`RegisterHandler_StartDraggingMessage` 0x0060F9A0) and `StopDraggingMessage` to 0x0060F5E0. `GUI.Dragging` is set or
/// cleared; the movies' side (Tooltips told, the front movie recorded and told) is done in the movie loop, where the pointer
/// is. True where the message was one of them.
pub(crate) fn drag_message(message: &str, tree: &SharedTree) -> bool {
    let mut words = message.split_whitespace();
    match words.next() {
        Some("GUI.StartDragging" | "StartDragging") => {
            tree.0.lock().unwrap().drag.start();
            true
        }
        Some("GUI.StopDragging" | "StopDragging") => {
            // The message's bool, the byte its field holds (false where it has none, as `CreateDefault` 0x00607F10 makes it).
            let value = words.next().and_then(|w| w.parse::<u8>().ok()).is_some_and(|b| b != 0);
            tree.0.lock().unwrap().drag.stop(value);
            true
        }
        _ => false,
    }
}

fn dispatch(cx: &mut Cx, message: &str) -> bool {
    let Cx {
        tree,
        world,
        install,
        cache,
        talks,
        job,
        chargen,
    } = cx;
    // The paperdoll's, which `actions` takes with the stage.
    if message.starts_with("Paperdoll.") {
        return false;
    }
    if crate::ui::options_menu::message(message, tree)
        || crate::ui::map::message(message, tree, world)
        || crate::ui::popup::message(message, tree, world, install, cache, talks)
        || crate::ui::store::message(message, tree, world, install, cache, talks)
        || crate::ui::party::message(message, tree, world)
        || crate::ui::party::fade_message(message, tree)
        || crate::ui::credits::message(message, tree, install, talks) // the text message built and sent, 0x004D20C0
        || crate::ui::chanters::message(message, tree, world, install, cache, talks)
        || crate::ui::tactics::message(message, tree, world, install, cache, talks)
        || crate::ui::crafting::message(message, tree, world, install, cache, talks)
        || crate::ui::upgrade::message(message, tree, world, install, cache, talks)
        || crate::ui::army::message(message, world, install, cache, talks)
        || crate::ui::death::message(message, world)
        || book_message(message, tree, world)
        || crate::ui::journal::message(message, world)
        || crate::ui::saves::message(message, tree, world, install, talks, job)
        || screen_message(message, tree, world, install, cache, talks)
    {
        return true;
    }
    // `GUI.UpdateFloatyLayerStageSize <width> <height>`, the floaty movie's own message (0x00606840).
    if message.starts_with("GUI.UpdateFloatyLayerStageSize ") {
        crate::ui::floaty::stage_size(&mut tree.0.lock().unwrap(), message);
        return true;
    }
    // `SetCursorMessage` (`GUISystem::HandleMessage_SetCursorMessage` 0x00523940): the name to `SetCursor`, the frame's cursor.
    if let Some(name) = paragon_core::panels::messages::set_cursor_name(message) {
        tree.0.lock().unwrap().cursor_asks.push(name);
        return true;
    }
    if drag_message(message, tree) {
        return true;
    }
    if chargen_message(message, chargen, tree, world, install, cache, talks) {
        // The pages read the hero's lists in the same call that asks for them (SkillsScene's list, and
        // AlmightyContainer.LoadAbilityContainers, read `CharGenCreature.Stats.*Chains` straight after their
        // FindAbilityChains), which the engine answers at once: the lists are made again as each of the screen's events
        // changes the hero.
        if changes_hero(message) && tree.0.lock().unwrap().front_end == 1 {
            let hero = world.0.hero();
            // FindAbilityChains' types (3 skills, 1 talents, 2 spells) in DISPLAYMODE_CHARGEN (1).
            for kind in [3, 1, 2] {
                make_chains(tree, world, install, cache, talks, hero, kind, 1);
            }
        }
        return true;
    }
    if let Some(id) = message
        .strip_prefix("GUI.SelectedChar.AcquireAllItems ")
        .or_else(|| message.strip_prefix("SelectedChar.AcquireAllItems "))
        .and_then(|n| n.trim().parse::<u32>().ok())
    {
        // The loot panel's Take All: everything the container holds into the selected creature's backpack.
        let to = tree
            .0
            .lock()
            .unwrap()
            .selected_char
            .unwrap_or_else(|| paragon_core::controlled(&world.0));
        let loot = crate::scripting::with_functions(world, install, cache, Some(talks), |f| {
            paragon_core::acquire_all_items(f, to, id)
        });
        flash_if_full(tree, loot.failed);
    } else if let Some(id) = message
        .strip_prefix("GUI.SelectedChar.AcquireItem ")
        .or_else(|| message.strip_prefix("SelectedChar.AcquireItem "))
        .and_then(|n| n.trim().parse::<u32>().ok())
    {
        let to = tree
            .0
            .lock()
            .unwrap()
            .selected_char
            .unwrap_or_else(|| paragon_core::controlled(&world.0));
        let loot = crate::scripting::with_functions(world, install, cache, Some(talks), |f| {
            paragon_core::acquire_item(f, to, id)
        });
        tree.0.lock().unwrap().gui_sounds.extend(loot.sound_row);
        flash_if_full(tree, loot.failed);
    } else if let Some(id) = message
        .strip_prefix("Container.AcquireItem ")
        .and_then(|n| n.trim().parse::<u32>().ok())
    {
        if let Some(container) = world.0.interface.open_container {
            crate::scripting::with_functions(world, install, cache, Some(talks), |f| {
                paragon_core::container_acquire_item(f, container, id)
            });
        }
    } else if message == "Container.InventoryClosedMessage" || message == "GUI.HideFullScreenGUI" {
        // The panel closed runs the container's emptied check (an empty body bag is no more interactive).
        if let Some(container) = world.0.interface.open_container.take() {
            crate::scripting::with_functions(world, install, cache, Some(talks), |f| {
                paragon_core::close_container(f, container)
            });
        }
        // The screen is told it is closing (its `FinishScene`, where a level-up sends its end) before it is taken away.
        let mut tree = tree.0.lock().unwrap();
        if tree.any_screen() {
            tree.closing = true;
        }
    } else if let Some(args) = message.strip_prefix("GUI.SelectedChar.SetQuickslot ") {
        // "<creature> <slot> <ability> [<item tag> <template>]" (QuickBarIconSlot.as's SetQuickslot): the creature's
        // SetQuickslotMessage, whose handler (0x006A74B0) runs SetQuickslot's rule (0x0071F230: ability 0 empties the
        // slot, the item found by its tag) and rebuilds the bar shown (0x00719AB0).
        let mut p = args.split_whitespace();
        let creature = p.next().and_then(|a| a.parse::<u32>().ok());
        let slot = p.next().and_then(|a| a.parse::<i32>().ok());
        let ability = p.next().and_then(|a| a.parse::<i32>().ok());
        let tag = p.next().unwrap_or_default();
        let template = p.next().unwrap_or_default();
        if let (Some(creature), Some(slot), Some(ability)) = (creature, slot, ability) {
            crate::scripting::with_functions(world, install, cache, Some(talks), |f| {
                paragon_core::set_quickslot(f, creature, slot, ability, tag, template);
                // Then the handler's rebuild (0x006A74B0 calls 0x00719AB0) and usable step (0x0071D4A0).
                paragon_core::rebuild_movie_quick_slots(f.world, creature);
                paragon_core::update_quickbar_usable(f, creature);
            });
        }
    } else {
        return false;
    }
    true
}

/// What the movies asked the engine to do. A click on a quickbar slot is `GameModeController.PerformAbility <ability>
/// <creature> <item>`: aim.rs `perform_ability`, as the engine's `PerformAbilityMessage` handler (0x00711B50).
fn actions(
    messages: Res<Messages>,
    install: Res<Install>,
    (casts, mut targeting, selected): (
        Query<(&crate::scripting::ScriptObject, &crate::scripting::abilities::Casting)>,
        ResMut<crate::input::aim::AbilityTargeting>,
        Res<crate::input::target_cycle::SelectedTarget>,
    ),
    mut world: ResMut<ScriptWorld>,
    mut input: ResMut<crate::conversation::dialogue::DialogueInput>,
    mut cache: ResMut<crate::scripting::ScriptCache>,
    talks: Res<Talks>,
    tree: Res<SharedTree>,
    mut chargen: ResMut<CharGenState>,
    mut stage: ResMut<crate::ui::stage::Stage>,
    time: Res<Time>,
    mut job: ResMut<crate::ui::saves::SaveJob>,
    mut camera: MessageWriter<crate::camera::CameraTarget>,
    mut logged: Local<std::collections::HashSet<String>>,
    inputs: Res<crate::input::Inputs>,
) {
    let was_finished = tree.0.lock().unwrap().finished;
    // `MessageRegistry::DeliverPosted` 0x004D8380: the oldest first, and what is posted while one is delivered is delivered in the
    // same pass.
    while let Some(message) = paragon_gui::pointer::next_posted(&messages.0) {
        if stage.message(&message, time.delta_secs()) {
            continue;
        }
        let handled = dispatch(
            &mut Cx {
                tree: &tree,
                world: &mut world,
                install: &install.0,
                cache: &mut cache,
                talks: &talks,
                job: &mut job,
                chargen: &mut chargen,
            },
            &message,
        );
        if handled {
            continue;
        }
        if let Some(args) = message.strip_prefix("GameModeController.PerformAbility ")
            && let Some(ability) = args.split_whitespace().next().and_then(|a| a.parse::<i32>().ok())
        {
            // `PerformAbilityMessage` (ability, caster, item: the slot's SourceItem.ID, -1 or 0 for none), aim.rs.
            let word = |n: usize| args.split_whitespace().nth(n).and_then(|a| a.parse::<i64>().ok());
            let caster = word(1)
                .map(|c| c as u32)
                .filter(|c| world.0.get(*c).is_some())
                .unwrap_or_else(|| paragon_core::controlled(&world.0));
            let item = word(2)
                .map(|i| i as u32)
                .filter(|i| world.0.get(*i).is_some_and(|o| o.item.is_some()))
                .unwrap_or(paragon_core::OBJECT_INVALID);
            let conjuring = crate::scripting::abilities::conjuring_of(&casts, caster);
            crate::input::aim::perform_ability(
                &mut world,
                &install.0,
                &mut cache,
                Some(&talks),
                &mut targeting,
                ability,
                caster,
                item,
                conjuring,
                inputs.is_down(crate::input::NumberedInput::ForceSelfTarget),
                selected.0,
            );
            // `GameModeGUI::PerformAbility` (0x00718110): in the GUI mode the order goes to the base mode, and where that then
            // aims (`IsInTargetingMode`, slot 0x64 of the explore mode's vtable 0x00B16374, 0x00B163D8 → 0x0070B4E0), the screen's selected character is selected
            // and the screens are hidden, back to the world to pick the target.
            if world.0.interface.game_mode == paragon_core::GameMode::Gui && targeting.is_in_targeting_mode() {
                if let Some(selected) = tree.0.lock().unwrap().selected_char {
                    paragon_core::select(&mut paragon_core::Functions::new(&mut world.0), selected, false);
                }
                messages.0.lock().unwrap().push("GUI.HideFullScreenGUI".into());
            }
        } else if let Some(args) = message.strip_prefix("GameModeController.PerformUseObject ") {
            // `PerformUseObjectMessage` (0x0070BC60): `Orders::UseObject(user, object, action)` as sent (the loot panel's Close
            // sends action 2), the core's `perform_use_object`.
            let word = |n: usize| args.split_whitespace().nth(n).and_then(|a| a.parse::<i64>().ok());
            if let (Some(user), Some(object), Some(action)) = (word(0), word(1), word(2)) {
                let (user, object) = (user as u32, object as u32);
                // The handler forwards the message unchecked (0x0070BC83 `CALL Orders::UseObject`, its result ignored): an object
                // that is not in the world is `UseObject`'s own to refuse (-1) or to order on, the user's creature test being its.
                crate::input::controls::order_functions(&mut world, &install.0, &mut cache, Some(&talks), |f| {
                    paragon_core::perform_use_object(f, user, object, action as i32)
                });
            }
        } else if let Some(id) = message
            .strip_prefix("GameModeController.PerformAbilityOnPlayer ")
            .and_then(|a| a.split_whitespace().next())
            .and_then(|a| a.parse::<i64>().ok())
        {
            // `PerformAbilityOnPlayerMessage` (0x00711940): the aim picks the party member (a portrait's click).
            crate::input::aim::perform_on_object(
                &mut world,
                &install.0,
                &mut cache,
                Some(&talks),
                &mut targeting,
                id as u32,
            );
        } else if let Some(id) = message
            .strip_prefix("GameModeController.CenterOnObject ")
            .and_then(|a| a.split_whitespace().next())
            .and_then(|a| a.parse::<i64>().ok())
        {
            // `CenterOnObjectMessage` (0x0070C140): the object selected, the camera snapped to the controlled creature.
            crate::ui::hud::center_on_object(&mut world.0, id as u32, &mut camera);
        } else if message.trim() == "GameModeController.SkipDialogMessage" {
            // The slideshow's click, Enter or Space (Slideshow.as's listener): `SkipDialogMessage`, the message the Space binding
            // sends (input_actions R140, 0x00892820), whose handler is `GameModeDialog::HandleMessage_SkipDialogMessage`
            // 0x0068DC10 (DAOLib dev/AUDIO.md): the line skipped, as Space skips one.
            input.0 = Some(0);
        } else if let Some(n) = message
            .strip_prefix("Conversation.SelectResponse ")
            .and_then(|n| n.trim().parse::<usize>().ok())
        {
            // A reply by its index; the movie's continue is the first of a line that has no reply (the vector's -1), which the mode's
            // `SelectResponseMessage` handler ignores unless the line shows "(Continue.)" (dialogue.rs `choose`).
            input.0 = Some(n + 1);
        } else {
            // As the exe a message it has no class or receiver for comes to nothing; the log says which, once each.
            let name = crate::ui::messages::name_of(&message).to_owned();
            if logged.insert(name.clone()) {
                match crate::ui::messages::find(&name) {
                    Some(known) => info!("gui: {name} ({}): no handler in Paragon: {message}", known.name),
                    None => info!("gui: unknown message {message}"),
                }
            }
        }
    }
    // The screen told it is closing has had its messages taken: it is gone.
    // (Not if a message taken above has switched screens meanwhile: that cleared `finished`, and the pop would take the new one.)
    if was_finished && tree.0.lock().unwrap().finished {
        let mut tree = tree.0.lock().unwrap();
        // The top one goes; what is under it (the Escape menu under the save screen) shows again.
        if tree.pushed.pop().is_none() {
            tree.screen = Screen::None;
        }
        tree.closing = false;
        tree.finished = false;
    }
}

/// A button released on a movie: the up reaches Ruffle's hit areas (left) and the movie's listeners, a double click's up as
/// button + 4 and then the plain one.
fn button_up(gui: &mut Gui, held: &mut [bool; 3], double: &mut [bool; 3], id: u8, x: f64, y: f64) {
    let slot = usize::from(id);
    if id == 0 {
        gui.mouse_button(x, y, 0, false);
    }
    if double[slot] {
        gui.mouse_event("onMouseUp", id + pointer::DOUBLE_CLICK);
    }
    gui.mouse_event("onMouseUp", id);
    // `MouseUp` 0x00518A50 forgets every button's mask.
    (*held, *double) = pointer::after_mouse_up(*held, *double);
}

/// `StopMovie` 0x00511940 on a movie: the buttons it holds are released at the pointer, then `FinishSceneFromGame` 0x00518CD0
/// lets the rollovers go (a move to the off-screen point), invokes `_root.FinishSceneFromGame` and marks the movie finished (its
/// state 1: the manager's moves let it go from then on).
fn stop_movie(movie: &mut Movie) {
    let mask = pointer::held_mask(movie.held, movie.double);
    let (ups, leave) = pointer::finish_scene(mask);
    let Some(gui) = movie.gui.as_mut() else { return };
    for call in ups {
        if let ButtonCall::Up(id) = call {
            button_up(gui, &mut movie.held, &mut movie.double, id, 0.0, 0.0);
        }
    }
    // The move off the movie comes before the invoke (0x00518CE7), and the state 1 set after it (0x00518D06) is `finished`, which
    // the manager's moves read as the off-screen point.
    gui.mouse_move(f64::from(leave.0), f64::from(leave.1));
    gui.invoke("_root", "FinishSceneFromGame", &[]);
    movie.finished = true;
}

/// The language of the keyboard layout in use (`GetKeyboardLayout(0)`'s low word, 0x009D655F): 0 where there is none to ask.
fn keyboard_layout() -> u16 {
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn GetKeyboardLayout(thread: u32) -> isize;
        }
        // SAFETY: a plain query of the calling thread's layout; no pointer is passed or kept.
        (unsafe { GetKeyboardLayout(0) } & 0xFFFF) as u16
    }
    #[cfg(not(windows))]
    {
        0
    }
}

/// The engine's key code (the Windows virtual key) of a key, for the raw input's key records.
fn vk_of(key: KeyCode) -> Option<u32> {
    use KeyCode::*;
    const LETTERS: [KeyCode; 26] = [
        KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO, KeyP, KeyQ, KeyR,
        KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ,
    ];
    const DIGITS: [KeyCode; 10] = [
        Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9,
    ];
    const PADS: [KeyCode; 10] = [
        Numpad0, Numpad1, Numpad2, Numpad3, Numpad4, Numpad5, Numpad6, Numpad7, Numpad8, Numpad9,
    ];
    const FUNCTION: [KeyCode; 15] = [F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12, F13, F14, F15];
    if let Some(i) = LETTERS.iter().position(|k| *k == key) {
        return Some(0x41 + i as u32);
    }
    if let Some(i) = DIGITS.iter().position(|k| *k == key) {
        return Some(0x30 + i as u32);
    }
    if let Some(i) = PADS.iter().position(|k| *k == key) {
        return Some(0x60 + i as u32);
    }
    if let Some(i) = FUNCTION.iter().position(|k| *k == key) {
        return Some(0x70 + i as u32);
    }
    Some(match key {
        Backspace => 0x08,
        Tab => 0x09,
        Enter | NumpadEnter => 0x0D,
        ShiftLeft | ShiftRight => 0x10,
        ControlLeft | ControlRight => 0x11,
        AltLeft | AltRight => 0x12,
        Pause => 0x13,
        CapsLock => 0x14,
        Escape => 0x1B,
        Space => 0x20,
        PageUp => 0x21,
        PageDown => 0x22,
        End => 0x23,
        Home => 0x24,
        ArrowLeft => 0x25,
        ArrowUp => 0x26,
        ArrowRight => 0x27,
        ArrowDown => 0x28,
        Insert => 0x2D,
        Delete => 0x2E,
        NumpadMultiply => 0x6A,
        NumpadAdd => 0x6B,
        NumpadSubtract => 0x6D,
        NumpadDecimal => 0x6E,
        NumpadDivide => 0x6F,
        NumLock => 0x90,
        ScrollLock => 0x91,
        Semicolon => 0xBA,
        Equal => 0xBB,
        Comma => 0xBC,
        Minus => 0xBD,
        Period => 0xBE,
        Slash => 0xBF,
        Backquote => 0xC0,
        BracketLeft => 0xDB,
        Backslash => 0xDC,
        BracketRight => 0xDD,
        Quote => 0xDE,
        _ => return None,
    })
}

/// What each movie's `Mouse.getTopMostEntity` answers at the pointer: (movie, any clip, a clip that takes the mouse), as
/// target paths; for a test to see the pointer is where it thinks.
/// A variable of a movie, read by its path in the movie (`_root.ButtonContainer_mc._visible`), for a test.
#[cfg_attr(not(feature = "remote"), allow(dead_code))] // the remote control's (remote.rs)
pub fn variable(world: &mut World, movie: &str, path: &str) -> String {
    let mut movies = world.non_send_mut::<Movies>();
    movies
        .0
        .iter_mut()
        .find(|m| m.name == movie)
        .and_then(|m| m.gui.as_mut())
        .map_or_else(
            || "(no such movie)".to_owned(),
            |gui| format!("{:?}", gui.get_variable(path)),
        )
}

/// A method of an object in a movie called, for a test (the remote control's `gui` action `invoke`).
#[cfg_attr(not(feature = "remote"), allow(dead_code))] // the remote control's (remote.rs)
pub fn invoke(world: &mut World, movie: &str, object: &str, method: &str, args: &[ExternalValue]) -> String {
    let mut movies = world.non_send_mut::<Movies>();
    movies
        .0
        .iter_mut()
        .find(|m| m.name == movie)
        .and_then(|m| m.gui.as_mut())
        .map_or_else(
            || "(no such movie)".to_owned(),
            |gui| format!("{:?}", gui.invoke(object, method, args)),
        )
}

/// A variable of a movie set by its path, for a test (the remote control's `gui` action `set`): a number, a bool or a string.
#[cfg_attr(not(feature = "remote"), allow(dead_code))] // the remote control's (remote.rs)
pub fn set_variable(world: &mut World, movie: &str, path: &str, value: ExternalValue) -> bool {
    let mut movies = world.non_send_mut::<Movies>();
    movies
        .0
        .iter_mut()
        .find(|m| m.name == movie)
        .and_then(|m| m.gui.as_mut())
        .map(|gui| gui.set_variable(path, value))
        .is_some()
}

#[cfg_attr(not(feature = "remote"), allow(dead_code))] // the remote control's (remote.rs)
pub fn probe(world: &mut World) -> Vec<(String, String, String)> {
    let mut movies = world.non_send_mut::<Movies>();
    movies
        .0
        .iter_mut()
        .filter_map(|m| {
            let gui = m.gui.as_mut()?;
            Some((m.name.clone(), gui.top_entity(true), gui.top_entity(false)))
        })
        .collect()
}

/// Whether a specialisation is open to the creature (0x006ACBC0's second branch, DAOLib dev/GUI.md): a row of the classes
/// table (3, `cla_`) whose BaseClass is the creature's class (property 27, 0x0071B010), whose StartingAbility1 the
/// creature lacks (0x0071BEC0) and whose Achievement is unlocked (0x0047A610, the OnlineFeatures list's +0x10C, filled
/// from the profile and by `UnlockAchievement`; Paragon's is the script world's `achievement_names`). A base class's
/// Achievement is empty, so it never counts. The set is seeded from the
/// player's profile at the world's start (scripting.rs `seed_achievements`).
fn specialisation_open(w: &paragon_core::World, data: &crate::scripting::install_data::InstallData, id: u32) -> bool {
    use paragon_core::Data;
    const TABLE_CLASSES: i32 = 3;
    let Some(o) = w.get(id) else { return false };
    let class = paragon_core::property(w, id, 27, 1) as i32;
    let rows = data.m2da_rows(TABLE_CLASSES, "").unwrap_or(0);
    (0..rows)
        .filter_map(|i| data.m2da_row_id(TABLE_CLASSES, i, ""))
        .any(|row| {
            data.m2da_int(TABLE_CLASSES, "BaseClass", row, "") == Some(class)
                && data
                    .m2da_string(TABLE_CLASSES, "Achievement", row, "")
                    .is_some_and(|a| !a.is_empty() && w.interface.has_achievement_by_name(Some(data), &a)) // 0x0047A610
                && data
                    .m2da_int(TABLE_CLASSES, "StartingAbility1", row, "")
                    .is_some_and(|a| !o.abilities.contains(&a))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `GUIConversation::OnShow` (0x00733840) closes the conversation's movie (the GUI system's slot 0x48, CloseScreen, at
    /// 0x0073385B, with the scene's filename +0x74) before the base show: the conversation is closed, not hidden and kept,
    /// so each show is a fresh movie. The main interface's seven are hidden and kept.
    #[test]
    fn the_conversation_is_closed_on_its_show_not_kept() {
        assert!(!HIDDEN_NOT_CLOSED.contains(&"conversation"));
        assert!(MAIN_INTERFACE.iter().all(|m| HIDDEN_NOT_CLOSED.contains(m)));
    }

    /// `GuiExternal::SendMessage` 0x0051C800 sends the message it builds inside the call (`Messages::Send` 0x004D20C0 at
    /// 0x0051C85D, before the RET): the send has run, once, with the message's text, when the call answers.
    #[test]
    fn gui_external_send_message_0x0051c800_sends_the_built_message_once_before_it_returns() {
        let mut sent = Vec::new();
        let args = [
            ExternalValue::String("GUI.GoToCodex".into()),
            ExternalValue::String("a".into()),
        ];
        gui_external_send_message(&args, |m| sent.push(m.to_owned()));
        assert_eq!(sent, ["GUI.GoToCodex a"]);
    }

    /// With no message built (no values, 0x0051C829; a first value not a string, 0x0051C832) `Messages::Send` is not
    /// called (the JZs at 0x0051C855 and 0x0051C859).
    #[test]
    fn gui_external_send_message_0x0051c800_sends_nothing_where_no_message_is_built() {
        let mut sent = 0;
        gui_external_send_message(&[], |_| sent += 1);
        gui_external_send_message(&[ExternalValue::Number(1.0)], |_| sent += 1);
        gui_external_send_message(
            &[ExternalValue::Bool(true), ExternalValue::String("GUI.GoToCodex".into())],
            |_| sent += 1,
        );
        assert_eq!(sent, 0);
    }

    /// `GuiExternal::SendMessage` 0x0051C800 is void (nothing answered up to the RET at 0x0051C88D), whether it sends or
    /// not.
    #[test]
    fn gui_external_send_message_0x0051c800_answers_nothing() {
        let answer = gui_external_send_message(&[ExternalValue::String("GUI.GoToCodex".into())], |_| {});
        assert!(matches!(answer, ExternalValue::Undefined));
        let answer = gui_external_send_message(&[], |_| {});
        assert!(matches!(answer, ExternalValue::Undefined));
        let answer = gui_external_send_message(&[ExternalValue::Number(1.0)], |_| {});
        assert!(matches!(answer, ExternalValue::Undefined));
    }

    /// A world with the hero, a chest (placeable) and a store, none of them opened.
    fn containers() -> (paragon_core::World, u32, u32, u32) {
        let mut w = paragon_core::World::default();
        let hero = w.hero();
        let chest = w.add(paragon_core::ObjectType::Placeable, "chest", "", 0, [0.0; 3]);
        let store = w.add(paragon_core::ObjectType::Store, "store", "", 0, [0.0; 3]);
        (w, hero, chest, store)
    }

    /// The app with the frame's quit check alone, over `tree`.
    fn quit_app(tree: &SharedTree) -> App {
        let mut app = App::new();
        app.add_message::<AppExit>()
            .insert_resource(tree.clone())
            .add_systems(Update, quit_asked);
        app
    }

    /// `GuiFSCommand::QuitGame` 0x0051BB50 → `EclipseGame::Shutdown` 0x004031F0: the command asks the game to exit
    /// (`RequestExit` 0x00401BD0 at 0x00403207), and the frame's check sends a successful exit, `s_exitCode`'s 0.
    #[test]
    fn quit_game_0x0051bb50_asks_the_application_to_exit_successfully() {
        let tree = SharedTree::default();
        gui_fs_command_quit_game(&mut tree.0.lock().unwrap());
        assert!(tree.0.lock().unwrap().quit);
        let mut app = quit_app(&tree);
        app.update();
        assert_eq!(app.should_exit(), Some(AppExit::Success));
    }

    /// Without QuitGame no exit is asked for: the frame's check leaves the game running.
    #[test]
    fn quit_game_0x0051bb50_no_exit_without_the_command() {
        let tree = SharedTree::default();
        let mut app = quit_app(&tree);
        app.update();
        assert_eq!(app.should_exit(), None);
    }

    /// QuitGame takes nothing from the rest of the tree: what the movies wrote stays as it was when the exit is asked for
    /// (0x0051BB50 reads no argument and calls only Shutdown).
    #[test]
    fn quit_game_0x0051bb50_touches_nothing_else() {
        let mut t = Tree::default();
        t.written.insert("GUI.X".into(), "1".into());
        t.front_end = 2;
        gui_fs_command_quit_game(&mut t);
        assert!(t.quit);
        assert_eq!(t.written.get("GUI.X").map(String::as_str), Some("1"));
        assert_eq!(t.front_end, 2);
    }

    /// `GuiFSCommand::SetValue` 0x0051BD40 sets the attribute the path names from the value's text (slot +0x28,
    /// 0x0051BDED): the tree reads it back.
    #[test]
    fn set_value_0x0051bd40_sets_the_attribute_from_the_value() {
        let mut t = Tree::default();
        assert_eq!(gui_fs_command_set_value(&mut t, "GUI.X Two Words"), None);
        assert_eq!(t.get("GUI.X").as_deref(), Some("Two Words"));
        assert_eq!(
            gui_fs_command_set_value(&mut t, "GUIJournal.LastSelectedQuest q1"),
            None
        );
        assert_eq!(t.get("GUIJournal.LastSelectedQuest").as_deref(), Some("q1"));
    }

    /// With no space the path and the value are both the whole argument (npos + 1 wraps to 0, 0x0051BDA7).
    #[test]
    fn set_value_0x0051bd40_with_no_space_sets_the_whole_argument_on_itself() {
        let mut t = Tree::default();
        assert_eq!(gui_fs_command_set_value(&mut t, "GUI.X"), None);
        assert_eq!(t.get("GUI.X").as_deref(), Some("GUI.X"));
    }

    /// A path naming no attribute (`Find` null or `g_nullAttribute`, 0x0051BDD6 to 0x0051BDDF) takes nothing.
    #[test]
    fn set_value_0x0051bd40_a_missing_attribute_takes_nothing() {
        let mut t = Tree::default();
        let before = t.journal_scene.clone();
        assert_eq!(gui_fs_command_set_value(&mut t, "GUIJournal.NoSuch 1"), None);
        assert_eq!(t.journal_scene, before);
        assert_eq!(t.get("GUIJournal.NoSuch"), None);
        assert!(t.written.is_empty());
    }

    /// `GuiFSCommand::SetValueUnicode` 0x0051F6E0 sets the attribute the path names (slot +0x28, 0x0051F872) from the value
    /// decoded to 16-bit units (`DecodeString` 0x0090ED00 at 0x0051F811): the basic plane's characters reach the attribute
    /// as they are, one beyond it as U+FFFD (0x0090ED27); with no space the attribute takes the whole argument.
    #[test]
    fn set_value_unicode_0x0051f6e0_sets_the_attribute_from_the_decoded_value() {
        let mut t = Tree::default();
        assert_eq!(gui_fs_command_set_value_unicode(&mut t, "GUI.Name Ça ß Two"), None);
        assert_eq!(t.get("GUI.Name").as_deref(), Some("Ça ß Two"));
        assert_eq!(gui_fs_command_set_value_unicode(&mut t, "GUI.Y a\u{1F600}b"), None);
        assert_eq!(t.get("GUI.Y").as_deref(), Some("a\u{FFFD}b"));
        assert_eq!(gui_fs_command_set_value_unicode(&mut t, "GUI.X"), None);
        assert_eq!(t.get("GUI.X").as_deref(), Some("GUI.X"));
    }

    /// 0x0051F6E0 sets what `SetValue` 0x0051BD40 sets where the value holds nothing to replace: the same slot +0x28
    /// (0x0051F872, 0x0051BDED) of the same attribute.
    #[test]
    fn set_value_unicode_0x0051f6e0_sets_as_set_value_does() {
        let (mut a, mut b) = (Tree::default(), Tree::default());
        for args in ["GUI.X Two Words", "GUIJournal.LastSelectedQuest q1"] {
            assert_eq!(
                gui_fs_command_set_value_unicode(&mut a, args),
                gui_fs_command_set_value(&mut b, args)
            );
        }
        assert_eq!(a.get("GUI.X").as_deref(), Some("Two Words"));
        assert_eq!(a.get("GUIJournal.LastSelectedQuest").as_deref(), Some("q1"));
        for path in ["GUI.X", "GUIJournal.LastSelectedQuest"] {
            assert_eq!(a.get(path), b.get(path));
        }
    }

    /// 0x0051F6E0: a path naming no attribute (`Find` null or `g_nullAttribute`, 0x0051F857 and 0x0051F85B) takes nothing.
    #[test]
    fn set_value_unicode_0x0051f6e0_a_missing_attribute_takes_nothing() {
        let mut t = Tree::default();
        let before = t.journal_scene.clone();
        assert_eq!(gui_fs_command_set_value_unicode(&mut t, "GUIJournal.NoSuch Ça"), None);
        assert_eq!(t.journal_scene, before);
        assert_eq!(t.get("GUIJournal.NoSuch"), None);
        assert!(t.written.is_empty());
    }

    /// 0x0051F6E0 sets no return value: nothing is answered, and only the attribute named changes.
    #[test]
    fn set_value_unicode_0x0051f6e0_answers_nothing_and_touches_nothing_else() {
        let mut t = Tree::default();
        t.written.insert("GUI.Y".into(), "2".into());
        assert_eq!(gui_fs_command_set_value_unicode(&mut t, "GUI.X é"), None);
        assert_eq!(t.written.len(), 2);
        assert_eq!(t.get("GUI.Y").as_deref(), Some("2"));
        assert!(!t.quit);
    }

    /// SetValue answers nothing and touches only the attribute named: no other attribute changes.
    #[test]
    fn set_value_0x0051bd40_answers_nothing_and_touches_nothing_else() {
        let mut t = Tree::default();
        t.written.insert("GUI.Y".into(), "2".into());
        assert_eq!(gui_fs_command_set_value(&mut t, "GUI.X 1"), None);
        assert_eq!(t.written.len(), 2);
        assert_eq!(t.get("GUI.Y").as_deref(), Some("2"));
        assert!(!t.quit);
    }

    /// `GUIStore::Close` (0x00729820) releases its list attributes (0x0072992F, 0x0072993A): once the store screen is closed
    /// its StoreView lists nothing.
    #[test]
    fn gui_store_close_0x00729820_releases_the_store_list() {
        let mut t = crate::ui::tree::Tree::default();
        t.show_screen(Screen::Store);
        t.store = Some(crate::ui::tree::StoreView {
            id: 1,
            items: vec![crate::ui::tree::ItemView::default()],
            ..Default::default()
        });
        assert_eq!(t.count("GUIStore.StoreView"), 1);
        pop_full_screens(&mut t);
        assert_eq!(t.count("GUIStore.StoreView"), 0);
    }

    /// 0x0060C670 sets the container flag (0x0060C6B3): the inventory opens as the view of the message's object.
    #[test]
    fn handle_message_show_container_gui_message_0x0060c670_shows_the_messages_container() {
        let (mut w, _, chest, _) = containers();
        assert_eq!(handle_message_show_container_gui_message(&w), None);
        w.interface.open_container = Some(chest);
        w.interface.open_container_can_add = true;
        assert_eq!(handle_message_show_container_gui_message(&w), Some((chest, true)));
    }

    /// The panel's canAdd is the message's byte (+8 to +0xC, 0x0060C6BC) for a creature or a store too, not only a
    /// placeable: a store or the hero opened read-only shows read-only.
    #[test]
    fn handle_message_show_container_gui_message_0x0060c670_hands_the_messages_can_add_for_any_container() {
        let (mut w, hero, _, store) = containers();
        for c in [store, hero] {
            w.interface.open_container = Some(c);
            w.interface.open_container_can_add = false;
            assert_eq!(handle_message_show_container_gui_message(&w), Some((c, false)));
            w.interface.open_container_can_add = true;
            assert_eq!(handle_message_show_container_gui_message(&w), Some((c, true)));
        }
    }

    /// The byte is the message's, not the placeable's +0x618: a chest marked cannot-add (a body bag's decay) opened with
    /// canAdd 1 shows can-add, and one marked can-add opened with 0 shows read-only.
    #[test]
    fn handle_message_show_container_gui_message_0x0060c670_ignores_the_placeables_own_flag() {
        let (mut w, _, chest, _) = containers();
        w.get_mut(chest).unwrap().state.insert("cannot_add_items", 1);
        w.interface.open_container = Some(chest);
        w.interface.open_container_can_add = true;
        assert_eq!(handle_message_show_container_gui_message(&w), Some((chest, true)));
        w.get_mut(chest).unwrap().state.insert("cannot_add_items", 0);
        w.interface.open_container_can_add = false;
        assert_eq!(handle_message_show_container_gui_message(&w), Some((chest, false)));
    }

    /// A later message replaces the earlier one: the same container opened again with another canAdd shows the latest.
    #[test]
    fn handle_message_show_container_gui_message_0x0060c670_takes_the_latest_can_add() {
        let (mut w, _, chest, store) = containers();
        w.interface.open_container = Some(chest);
        w.interface.open_container_can_add = true;
        assert_eq!(handle_message_show_container_gui_message(&w), Some((chest, true)));
        w.interface.open_container_can_add = false;
        assert_eq!(handle_message_show_container_gui_message(&w), Some((chest, false)));
        w.interface.open_container = Some(store);
        assert_eq!(handle_message_show_container_gui_message(&w), Some((store, false)));
    }

    /// `RegisterHandler_StartDraggingMessage` 0x0060F9A0: `StartDraggingMessage` is registered to
    /// `HandleMessage_StartDraggingMessage` 0x0060F3D0 (stored at 0x0060F9BF, registered at 0x0060FA25), so the message is
    /// handled and the external drag begins: `GUI.Dragging` set and the host asked to begin.
    #[test]
    fn register_handler_start_dragging_message_0x0060f9a0_routes_the_message_to_its_handler() {
        let tree = SharedTree::default();
        assert!(drag_message("GUI.StartDragging 1.5 2", &tree));
        let drag = tree.0.lock().unwrap().drag.clone();
        assert!(drag.active, "GUI.Dragging set");
        assert!(drag.beginning, "the host asked to begin");
        assert!(!drag.ending);
    }

    /// 0x0060F9A0 registers the handler for `StartDraggingMessage` alone: another message is not routed to it.
    #[test]
    fn register_handler_start_dragging_message_0x0060f9a0_routes_no_other_message() {
        let tree = SharedTree::default();
        assert!(!drag_message("GUI.StartDraggingX 1 2", &tree));
        assert!(!drag_message("GUI.SetCursor hand2", &tree));
        assert!(!tree.0.lock().unwrap().drag.active);
    }

    /// `RegisterHandler_StopDraggingMessage` 0x0060FA30: `StopDraggingMessage` is registered to
    /// `HandleMessage_StopDraggingMessage` 0x0060F5E0 (stored at 0x0060FA4F, registered at 0x0060FAB5), so the message is
    /// handled and the external drag ends: `GUI.Dragging` cleared and the host asked to end it.
    #[test]
    fn register_handler_stop_dragging_message_0x0060fa30_routes_the_message_to_its_handler() {
        let tree = SharedTree::default();
        tree.0.lock().unwrap().drag.active = true;
        assert!(drag_message("GUI.StopDragging", &tree));
        let drag = tree.0.lock().unwrap().drag.clone();
        assert!(!drag.active, "GUI.Dragging cleared");
        assert!(drag.ending, "the host asked to end");
        assert!(!drag.beginning);
    }

    /// 0x0060FA30 registers the handler for `StopDraggingMessage` alone: another message does not end a drag in progress.
    #[test]
    fn register_handler_stop_dragging_message_0x0060fa30_routes_no_other_message() {
        let tree = SharedTree::default();
        tree.0.lock().unwrap().drag.active = true;
        assert!(!drag_message("GUI.StopDraggingX", &tree));
        assert!(!drag_message("GUI.SetCursor hand2", &tree));
        let drag = tree.0.lock().unwrap().drag.clone();
        assert!(drag.active, "the drag still runs");
        assert!(!drag.ending);
    }

    /// The two registrations (0x0060F9A0, 0x0060FA30) go to separate handlers: a drag started and then stopped before the
    /// host's turn is left ended, not still beginning.
    #[test]
    fn register_handler_stop_dragging_message_0x0060fa30_ends_a_drag_the_start_handler_began() {
        let tree = SharedTree::default();
        assert!(drag_message("GUI.StartDragging 1 2", &tree));
        assert!(drag_message("GUI.StopDragging", &tree));
        let drag = tree.0.lock().unwrap().drag.clone();
        assert!(!drag.active);
        assert!(drag.ending);
        assert!(!drag.beginning, "the begin is withdrawn");
    }

    /// `HandleMessage_StopDraggingMessage` 0x0060F5E0 passes the message's bool byte (+4, 0x0060F64C) as the GFx bool of
    /// `StopExternalDrag`: a byte not 0 is true, and a message with no value (`CreateDefault` 0x00607F10) false.
    #[test]
    fn handle_message_stop_dragging_message_passes_the_messages_bool() {
        for (message, value) in [
            ("GUI.StopDragging 1", true),
            ("GUI.StopDragging 0", false),
            ("GUI.StopDragging 37", true),
            ("GUI.StopDragging", false),
        ] {
            let tree = SharedTree::default();
            assert!(drag_message("GUI.StartDragging 1 2", &tree));
            assert!(drag_message(message, &tree), "{message} handled");
            let drag = tree.0.lock().unwrap().drag.clone();
            assert_eq!(drag.end_value, value, "{message}");
            assert!(!drag.active);
        }
    }

    /// 0x0060F5E0 takes Tooltips off the manager's drag list (`StopDragging` 0x005129F0): the list is made from
    /// `GUI.Dragging`, which the stop clears whatever its bool, and the message is handled either way (returns 1).
    #[test]
    fn handle_message_stop_dragging_message_ends_the_tooltips_drag() {
        for message in ["GUI.StopDragging 0", "GUI.StopDragging 1"] {
            let tree = SharedTree::default();
            assert!(drag_message("GUI.StartDragging 1 2", &tree));
            assert!(tree.0.lock().unwrap().drag.active);
            assert!(drag_message(message, &tree));
            assert!(!tree.0.lock().unwrap().drag.active);
        }
    }

    /// `ScaleformManager::CreateMovieView` 0x00514940: with the manager off (+0x15 zero) no view is made (0x00514984).
    #[test]
    fn create_movie_view_0x00514940_makes_nothing_with_the_manager_off() {
        assert_eq!(create_movie_view(false, false, false), MovieView::NoManager);
        assert_eq!(create_movie_view(false, false, true), MovieView::Made);
    }

    /// `ScaleformManager::CreateMovieView` 0x00514940: a view already made for the name is returned as it is, no second one
    /// made (0x005149D2-0x00514A04).
    #[test]
    fn create_movie_view_0x00514940_returns_the_view_made_for_the_name() {
        assert_eq!(create_movie_view(true, false, true), MovieView::Kept);
    }

    /// `ScaleformManager::CreateMovieView` 0x00514940: a view made is stored under its name (0x00514AC0), so the next ask
    /// for it returns that view; a movie that failed is not made again.
    #[test]
    fn create_movie_view_0x00514940_stores_the_view_it_makes() {
        assert_eq!(create_movie_view(false, false, true), MovieView::Made);
        // Made: the movie's view is there.
        assert_eq!(create_movie_view(true, false, true), MovieView::Kept);
        assert_eq!(create_movie_view(false, true, true), MovieView::NoView);
    }

    /// `ScaleformManager::CreateMovieView` 0x00514940 gets the definition through `GetMovieDef` 0x005146E0, whose map (+0x10)
    /// keeps it by name: a movie is loaded once however many views are made of it.
    #[test]
    fn create_movie_view_0x00514940_loads_a_movie_once() {
        let made = std::cell::Cell::new(0);
        let make = || {
            made.set(made.get() + 1);
            Ok(Arc::new(vec![1, 2, 3]))
        };
        let first = kept_movie("create_movie_view_once.gfx", make).unwrap();
        let second = kept_movie("create_movie_view_once.gfx", || {
            made.set(made.get() + 1);
            Ok(Arc::new(vec![4]))
        })
        .unwrap();
        assert_eq!(made.get(), 1);
        assert!(Arc::ptr_eq(&first, &second), "the definition kept is the one given");
        kept_movie("create_movie_view_other.gfx", make).unwrap();
        assert_eq!(made.get(), 2, "another movie is loaded of its own");
    }

    /// `ScaleformManager::CreateMovieView` 0x00514940: a definition that cannot be got makes no view (0x00514A2A), and
    /// `GetMovieDef` 0x005146E0 keeps the none it was given (the insert at 0x005148D0 follows `CreateMovie` 0x0051488C with no test of its result), so asking again makes none
    /// either and does not load the movie again.
    #[test]
    fn create_movie_view_0x00514940_makes_no_view_of_a_movie_that_failed() {
        let made = std::cell::Cell::new(0);
        let fail = || {
            made.set(made.get() + 1);
            Err::<Arc<Vec<u8>>, _>("no movie".to_owned())
        };
        assert!(kept_movie("create_movie_view_failed.gfx", fail).is_err());
        assert!(kept_movie("create_movie_view_failed.gfx", fail).is_err());
        assert_eq!(made.get(), 1);
    }

    /// `UseWorldMapAsScreen` 0x006C6060: only a map shown with a travel state clears GameModeGUI's +0x95 for a load of kind 4, 5 or 7;
    /// a load of any other kind, or with no travel, is popped by the leave.
    #[test]
    fn a_load_keeps_the_world_map_up_only_with_a_travel() {
        use paragon_core::TRAVEL_STATE_EVENT;
        assert!(keeps_world_map_up(true, true, TRAVEL_STATE_EVENT));
        assert!(!keeps_world_map_up(true, true, 0), "no travel: popped");
        assert!(!keeps_world_map_up(true, false, TRAVEL_STATE_EVENT), "map not shown");
        assert!(!keeps_world_map_up(false, true, TRAVEL_STATE_EVENT), "another kind");
    }

    /// The front end run for one frame on a StartCharGen level-up request (mode 1) for `creature`, with the creature's
    /// auto level-up as `auto` (none: never set): the screen up and the creature it works on after. None without the install.
    fn level_up_request(creature: u32, auto: Option<i32>) -> Option<(Screen, u32)> {
        let install = crate::test_support::install()?;
        let mut world = paragon_core::World::default();
        world.interface.start_chargen = Some((creature, 1));
        if let Some(a) = auto {
            world.interface.auto_level_up.insert(creature, a);
        }
        let tree = SharedTree::default();
        // Past the start menu (0 lists the heroes) and not waiting on creation (3).
        tree.0.lock().unwrap().front_end = 2;
        let mut app = App::new();
        app.insert_resource(tree.clone())
            .insert_resource(ScriptWorld(world))
            .insert_resource(crate::world::level::Install(install))
            .init_resource::<crate::world::level::ModuleLoaded>()
            .init_resource::<crate::ui::video::Movies>()
            .init_resource::<Talks>()
            .init_resource::<CharGenState>()
            .init_resource::<crate::scripting::ScriptCache>()
            .add_systems(Update, front_end);
        app.update();
        assert_eq!(
            app.world().resource::<ScriptWorld>().0.interface.start_chargen,
            None,
            "the request is taken"
        );
        let t = tree.0.lock().unwrap();
        Some((t.screen, t.levelup))
    }

    /// `General::Token::GetValue` 0x00650F70, as STARTCHARGEN (0x0066B0E0) uses it: a level-up of a creature with auto
    /// level-up on resolves the name "GUILevelUp" to the level-up screen's object and sends it AutoLevelUpMessage, whose
    /// handler (0x007FCF60) raises the chargen event on the module; the level-up screen is not shown for it.
    #[test]
    fn get_value_0x00650f70_sends_the_auto_level_up_to_the_level_up_screens_handler() {
        let Some((screen, levelup)) = level_up_request(7, Some(1)) else {
            return;
        };
        assert_ne!(screen, Screen::LevelUp);
        assert_ne!(levelup, 7);
    }

    /// STARTCHARGEN (0x0066B0E0) takes the GetValue path only with auto level-up on (`GetAutoLevelUp` not 0): with it off,
    /// or never set, the level-up screen is shown on the creature instead.
    #[test]
    fn get_value_0x00650f70_is_not_reached_with_auto_level_up_off() {
        for auto in [Some(0), None] {
            let Some((screen, levelup)) = level_up_request(7, auto) else {
                return;
            };
            assert_eq!(screen, Screen::LevelUp, "auto {auto:?}");
            assert_eq!(levelup, 7, "auto {auto:?}");
        }
    }

    /// The remote control's pointer stands for the window's only until a person moves the real mouse: a test's last point
    /// must not take the player's clicks in the same window.
    #[test]
    fn the_remote_pointer_gives_way_once_the_real_mouse_moves() {
        let mut app = App::new();
        let mut window = Window::default();
        window.set_physical_cursor_position(Some(bevy::math::DVec2::new(100.0, 100.0)));
        app.world_mut().spawn((window, PrimaryWindow));
        app.init_resource::<GuiInput>()
            .add_systems(Update, release_remote_pointer);
        app.world_mut().resource_mut::<GuiInput>().point(912.0, 16.0);
        app.update();
        app.update();
        assert_eq!(
            app.world().resource::<GuiInput>().cursor,
            Some((912.0, 16.0)),
            "kept while the mouse is still"
        );
        let mut windows = app.world_mut().query::<&mut Window>();
        windows
            .single_mut(app.world_mut())
            .unwrap()
            .set_physical_cursor_position(Some(bevy::math::DVec2::new(300.0, 200.0)));
        app.update();
        assert_eq!(
            app.world().resource::<GuiInput>().cursor,
            None,
            "the person's mouse is read again"
        );
        // A new point from the remote takes over again.
        app.world_mut().resource_mut::<GuiInput>().point(5.0, 5.0);
        app.update();
        assert_eq!(app.world().resource::<GuiInput>().cursor, Some((5.0, 5.0)));
    }

    /// `GUIMainMenu::OnShow` 0x0072E130: the Escape menu's show turns the tutorials off (0x0072E169) and hides the HUD
    /// (0x0072E179, HideHud) whatever the mode's change left: here explore's shown HUD, the mode not yet switched.
    #[test]
    fn the_escape_menus_show_hides_the_hud_and_turns_the_tutorials_off() {
        let mut world = paragon_core::World::default();
        world.switch_mode(GameMode::Combat, false);
        world.switch_mode(GameMode::Explore, false);
        assert!(world.interface.tutorials.enabled);
        let tree = SharedTree::default();
        let mut app = App::new();
        app.insert_resource(tree.clone())
            .insert_resource(ScriptWorld(world))
            .add_systems(Update, hud_on_mode_change);
        app.update();
        assert_eq!(tree.0.lock().unwrap().hud, Hud::Up);
        assert!(app.world().resource::<ScriptWorld>().0.interface.tutorials.enabled);
        tree.0.lock().unwrap().pushed.push(Screen::MainMenu);
        app.update();
        {
            let t = tree.0.lock().unwrap();
            assert_eq!(t.hud, Hud::Down);
            assert!(
                !app.world().resource::<ScriptWorld>().0.interface.hud_closed,
                "hidden, not closed"
            );
        }
        assert!(!app.world().resource::<ScriptWorld>().0.interface.tutorials.enabled);
        // Only the show does it: the menu left up, a tutorial switched back on stays on.
        app.world_mut()
            .resource_mut::<ScriptWorld>()
            .0
            .interface
            .tutorials
            .enabled = true;
        app.update();
        assert!(app.world().resource::<ScriptWorld>().0.interface.tutorials.enabled);
    }

    /// A script's cutscene, like a conversation, closes the HUD (OnGameModeChanged 0x0060BC60 → CloseHud 0x00606CF0): no
    /// approval notice and no floaty text is up in it, and both come back with the explore mode.
    #[test]
    fn a_cutscene_closes_the_notices_and_the_floaty_layer() {
        let hud = |mode| Tree {
            front_end: 2,
            game_mode: mode,
            hud: paragon_core::views::hud_on_mode(mode, false, false, 0),
            ..Tree::default()
        };
        for mode in [GameMode::Cutscene, GameMode::Dialog] {
            let t = hud(mode);
            assert!(!screen_open("notifications", &t), "{mode:?}");
            assert!(!screen_open("floatylayer", &t), "{mode:?}");
        }
        let t = hud(GameMode::Explore);
        assert!(screen_open("notifications", &t) && screen_open("floatylayer", &t));
    }

    #[test]
    fn the_twelve_panels_keep_the_hud() {
        let mut t = Tree::default();
        for s in [Screen::MainMenu, Screen::Options, Screen::SaveLoad, Screen::PartyPicker] {
            t.screen = s;
            assert!(!t.is_full_screen_panel_shown(), "{s:?}");
        }
        for s in [
            Screen::CharacterRecord,
            Screen::LevelUp,
            Screen::Inventory,
            Screen::Journal,
            Screen::SpellsTalents,
            Screen::Skills,
            Screen::Map,
            Screen::WorldMap,
            Screen::Chanters,
            Screen::Tactics,
            Screen::Store,
            Screen::Crafting,
        ] {
            t.screen = s;
            assert!(t.is_full_screen_panel_shown(), "{s:?}");
        }
    }

    #[test]
    fn a_level_up_goes_to_who_the_handler_says() {
        let yes = |_| true;
        let no = |_| false;
        // The alert's flag and the controlled creature's own may: the controlled one.
        assert_eq!(levelup_target(1, true, true, Some(2), no), Some(1));
        // The record's button, or a controlled creature that may not: the message's, if it can.
        assert_eq!(levelup_target(1, true, false, Some(2), yes), Some(2));
        assert_eq!(levelup_target(1, false, true, Some(2), yes), Some(2));
        assert_eq!(levelup_target(1, true, false, Some(2), no), None);
        assert_eq!(levelup_target(1, false, false, None, yes), None);
    }

    #[test]
    fn the_lend_gives_the_world_while_it_lasts_and_takes_it_back() {
        let lend = Lend::default();
        let mut world = ScriptWorld::default();
        let mut cache = crate::scripting::ScriptCache::default();
        let mut job = crate::ui::saves::SaveJob::default();
        let mut chargen = CharGenState::default();
        let hero = world.0.hero();
        // Nothing lent: a hook queues the message for the frame.
        assert!(lend.with(|_| ()).is_none());
        {
            let _lending = Lending::new(&lend, &mut world, &mut cache, &mut job, &mut chargen);
            assert_eq!(lend.with(|l| l.world.0.hero()), Some(hero));
            // A handler is not in a handler: the lend in use is none.
            assert_eq!(lend.with(|_| lend.with(|_| ()).is_none()), Some(true));
        }
        assert!(lend.with(|_| ()).is_none());
        assert_eq!(world.0.hero(), hero);
    }

    /// A game past the start menu with these screens up, its GUI mode entered (`screen_pause`, GameModeGUI's enter
    /// 0x007187D0), the app that runs the mode's enter and leave.
    fn screens_up(screen: Screen, pushed: &[Screen]) -> (SharedTree, App) {
        let tree = SharedTree::default();
        {
            let mut t = tree.0.lock().unwrap();
            t.front_end = 2;
            t.screen = screen;
            t.pushed = pushed.to_vec();
        }
        let mut app = App::new();
        app.insert_resource(tree.clone())
            .insert_resource(ScriptWorld::default())
            .init_resource::<Time<Virtual>>()
            .add_systems(Update, screen_pause);
        app.update();
        assert_eq!(
            app.world().resource::<ScriptWorld>().0.interface.game_mode,
            GameMode::Gui
        );
        (tree, app)
    }

    /// The hide of a name, as the message gives it.
    fn hide(tree: &SharedTree, name: &str) {
        handle_message_hide_gui_screen_message(&mut tree.0.lock().unwrap(), name);
    }

    fn mode(app: &App) -> GameMode {
        app.world().resource::<ScriptWorld>().0.interface.game_mode
    }

    /// A name that is no scene (`SceneIdByName` -1, 0x0060FB04) comes to nothing: no screen closed or taken off, and the GUI
    /// mode stays.
    #[test]
    fn handle_message_hide_gui_screen_message_0x0060faf0_a_name_that_is_no_scene_does_nothing() {
        let (tree, mut app) = screens_up(Screen::MainMenu, &[Screen::SaveLoad]);
        hide(&tree, "NoSuchScene");
        hide(&tree, "");
        {
            let t = tree.0.lock().unwrap();
            assert_eq!((t.screen, t.pushed.clone()), (Screen::MainMenu, vec![Screen::SaveLoad]));
            assert!(!t.closing);
        }
        app.update();
        assert_eq!(mode(&app), GameMode::Gui);
    }

    /// The scene on top is closed (`HideAndUnstack` 0x0060FAC0: the GUI's slot 0x38): told its `FinishScene` as it goes, then
    /// taken off, the one under it on top again.
    #[test]
    fn handle_message_hide_gui_screen_message_0x0060faf0_closes_the_scene_on_top() {
        let (tree, _app) = screens_up(Screen::MainMenu, &[Screen::SaveLoad]);
        hide(&tree, Screen::SaveLoad.name());
        let mut t = tree.0.lock().unwrap();
        assert!(t.closing, "the top screen is closed");
        assert_eq!(t.top(), Screen::SaveLoad, "told its FinishScene before it goes");
        // Its movie told, the frame's pop (`actions`): what was under it is on top.
        t.pushed.pop();
        t.closing = false;
        assert_eq!(t.top(), Screen::MainMenu);
    }

    /// A scene under the top is taken off the stack wherever it is (`Core::VectorRemoveValue` on +0x1E4, 0x0060FADC); the
    /// screen on top stays up and is not closed.
    #[test]
    fn handle_message_hide_gui_screen_message_0x0060faf0_takes_a_scene_below_the_top_off() {
        let (tree, _app) = screens_up(Screen::MainMenu, &[Screen::SaveLoad, Screen::Options]);
        hide(&tree, Screen::SaveLoad.name());
        {
            let t = tree.0.lock().unwrap();
            assert_eq!((t.screen, t.pushed.clone()), (Screen::MainMenu, vec![Screen::Options]));
            assert!(!t.closing);
        }
        hide(&tree, Screen::MainMenu.name());
        let t = tree.0.lock().unwrap();
        assert!(!t.up(Screen::MainMenu));
        assert_eq!(t.top(), Screen::Options);
        assert!(!t.closing);
    }

    /// A hide that leaves the full-screen stack empty finishes GameModeGUI (0x0060FB17 the stack's empty test, 0x0060FB35
    /// `SetFinished`): the game leaves the GUI mode.
    #[test]
    fn handle_message_hide_gui_screen_message_0x0060faf0_an_empty_stack_finishes_the_gui_mode() {
        let (tree, mut app) = screens_up(Screen::Inventory, &[]);
        hide(&tree, Screen::Inventory.name());
        assert!(tree.0.lock().unwrap().closing);
        // Its movie told, the frame's pop (`actions`): nothing is left on the stack.
        {
            let mut t = tree.0.lock().unwrap();
            t.screen = Screen::None;
            t.closing = false;
        }
        app.update();
        assert_ne!(mode(&app), GameMode::Gui);
    }

    /// While a scene is still on the stack after the hide, GameModeGUI is not finished (0x0060FB1E jumps past `SetFinished`).
    #[test]
    fn handle_message_hide_gui_screen_message_0x0060faf0_a_scene_left_keeps_the_gui_mode() {
        let (tree, mut app) = screens_up(Screen::MainMenu, &[Screen::SaveLoad]);
        hide(&tree, Screen::MainMenu.name());
        assert!(tree.0.lock().unwrap().any_screen());
        app.update();
        assert_eq!(mode(&app), GameMode::Gui);
    }

    /// A fresh tree, shared as the book's messages are given it.
    fn book_tree() -> SharedTree {
        SharedTree(Arc::new(Mutex::new(Tree::default())))
    }

    /// `GUIBookback::RegisterMessageHandlers` (0x00717530) registers ShowBookContents to its handler 0x00716A40
    /// (0x007172A0): the message is taken and the pages may show.
    #[test]
    fn register_message_handlers_0x00717530_routes_show_book_contents() {
        let tree = book_tree();
        let world = ScriptWorld::default();
        assert!(!tree.0.lock().unwrap().bookback.show_contents);
        assert!(book_message("GUIBookback.ShowBookContents", &tree, &world));
        assert!(tree.0.lock().unwrap().bookback.show_contents);
    }

    /// ShowBookFront is registered to 0x007170C0 (0x00717320): the front is shown.
    #[test]
    fn register_message_handlers_0x00717530_routes_show_book_front() {
        let tree = book_tree();
        let world = ScriptWorld::default();
        assert!(book_message("GUIBookback.ShowBookFront", &tree, &world));
        assert!(tree.0.lock().unwrap().bookback.front_up);
    }

    /// The ShowBookFront handler (0x007170C0) takes the message even when it does not show the front, while the world map
    /// travels to an event.
    #[test]
    fn register_message_handlers_0x00717530_show_book_front_is_taken_while_travelling() {
        use paragon_core::TRAVEL_STATE_EVENT;
        let tree = book_tree();
        let mut world = ScriptWorld::default();
        world.0.interface.world_map.travel.state = TRAVEL_STATE_EVENT;
        assert!(book_message("GUIBookback.ShowBookFront", &tree, &world));
        assert!(!tree.0.lock().unwrap().bookback.front_up);
    }

    /// HideBookFront is registered to 0x00717100 (0x007173A0): the front is hidden.
    #[test]
    fn register_message_handlers_0x00717530_routes_hide_book_front() {
        let tree = book_tree();
        let world = ScriptWorld::default();
        tree.0.lock().unwrap().bookback.front_up = true;
        assert!(book_message("GUIBookback.HideBookFront", &tree, &world));
        assert!(!tree.0.lock().unwrap().bookback.front_up);
    }

    /// HideBookBack is registered to 0x00717120 (0x00717420): with no book screen up, the back is hidden.
    #[test]
    fn register_message_handlers_0x00717530_routes_hide_book_back() {
        let tree = book_tree();
        let world = ScriptWorld::default();
        tree.0.lock().unwrap().bookback.back_up = true;
        assert!(book_message("GUIBookback.HideBookBack", &tree, &world));
        assert!(!tree.0.lock().unwrap().bookback.back_up);
    }

    /// Only those four are registered for GUIBookback: any other message is not the book's, and leaves it as it was.
    #[test]
    fn register_message_handlers_0x00717530_registers_only_the_four() {
        let tree = book_tree();
        let world = ScriptWorld::default();
        assert!(!book_message("GUIBookback.SetShowBlack", &tree, &world));
        assert!(!book_message("ShowBookBack", &tree, &world));
        assert_eq!(tree.0.lock().unwrap().bookback, crate::ui::tree::BookBack::default());
    }

    /// `GUIBookback::RegisterClass` (0x00717560) ends in RegisterMessageHandlers (0x0071759D): once the class is
    /// registered, each of the book's four messages is taken by its handler.
    #[test]
    fn register_class_0x00717560_leaves_the_four_messages_routed() {
        let tree = book_tree();
        let world = ScriptWorld::default();
        assert!(book_message("GUIBookback.ShowBookContents", &tree, &world));
        assert!(book_message("GUIBookback.ShowBookFront", &tree, &world));
        {
            let t = tree.0.lock().unwrap();
            assert!(t.bookback.show_contents);
            assert!(t.bookback.front_up);
        }
        assert!(book_message("GUIBookback.HideBookFront", &tree, &world));
        assert!(!tree.0.lock().unwrap().bookback.front_up);
        tree.0.lock().unwrap().bookback.back_up = true;
        assert!(book_message("GUIBookback.HideBookBack", &tree, &world));
        assert!(!tree.0.lock().unwrap().bookback.back_up);
    }

    /// The registration is done once (s_classInfo checked at 0x00717580): a message sent again goes to the same one
    /// handler, and leaves the book as the first one did.
    #[test]
    fn register_class_0x00717560_registers_each_handler_once() {
        let once = book_tree();
        let twice = book_tree();
        let world = ScriptWorld::default();
        for name in ["GUIBookback.ShowBookContents", "GUIBookback.ShowBookFront"] {
            assert!(book_message(name, &once, &world));
            assert!(book_message(name, &twice, &world));
            assert!(book_message(name, &twice, &world));
        }
        assert_eq!(once.0.lock().unwrap().bookback, twice.0.lock().unwrap().bookback);
        for name in ["GUIBookback.HideBookFront", "GUIBookback.HideBookBack"] {
            assert!(book_message(name, &once, &world));
            assert!(book_message(name, &twice, &world));
            assert!(book_message(name, &twice, &world));
        }
        assert_eq!(once.0.lock().unwrap().bookback, twice.0.lock().unwrap().bookback);
    }

    #[test]
    fn the_world_map_opens_only_with_a_gui_status() {
        assert!(world_map_refused(Some(Screen::WorldMap), Screen::None, 0));
        assert!(!world_map_refused(Some(Screen::WorldMap), Screen::None, 1));
        assert!(!world_map_refused(Some(Screen::WorldMap), Screen::WorldMap, 0));
        assert!(!world_map_refused(Some(Screen::Map), Screen::None, 0));
    }

    use super::*;

    use paragon_core::views::BookBack;

    /// A fresh tree behind the lock the message routing takes.
    fn shared_tree() -> SharedTree {
        SharedTree(Arc::new(Mutex::new(Tree::default())))
    }

    /// `GuiFSCommand::SetCursor` 0x0051C420 stores the whole argument as the movie's cursor (+0xE4): its case, spaces and
    /// ".cur" kept, nothing trimmed.
    #[test]
    fn gui_fs_command_set_cursor_0x0051c420_keeps_the_argument_as_given() {
        let mut tree = Tree::default();
        for name in ["Hand", " ibeam ", "hand2.CUR", "a b"] {
            gui_fs_command_set_cursor(&mut tree, "quickbar", name);
            assert_eq!(tree.cursors["quickbar"], name);
        }
    }

    /// 0x0051C420 assigns (0x0051C474): each call replaces the last, and the empty argument leaves the cursor empty, not
    /// "standard".
    #[test]
    fn gui_fs_command_set_cursor_0x0051c420_replaces_the_last_and_keeps_an_empty_one() {
        let mut tree = Tree::default();
        gui_fs_command_set_cursor(&mut tree, "quickbar", "Hand");
        gui_fs_command_set_cursor(&mut tree, "quickbar", "ibeam");
        assert_eq!(tree.cursors["quickbar"], "ibeam");
        gui_fs_command_set_cursor(&mut tree, "quickbar", "");
        assert_eq!(tree.cursors["quickbar"], "");
        assert_eq!(tree.cursors.len(), 1);
    }

    /// 0x0051C420 writes the calling movie's cursor alone (ESI the movie, 0x0051C453).
    #[test]
    fn gui_fs_command_set_cursor_0x0051c420_writes_only_the_calling_movies_cursor() {
        let mut tree = Tree::default();
        gui_fs_command_set_cursor(&mut tree, "quickbar", "Hand");
        gui_fs_command_set_cursor(&mut tree, "inventory", "ibeam");
        assert_eq!(tree.cursors["quickbar"], "Hand");
        assert_eq!(tree.cursors["inventory"], "ibeam");
    }

    /// 0x0051C420 writes nothing but the movie's cursor and answers nothing: no value, invoke or message follows.
    #[test]
    fn gui_fs_command_set_cursor_0x0051c420_touches_nothing_else() {
        let mut tree = Tree::default();
        let () = gui_fs_command_set_cursor(&mut tree, "quickbar", "Hand");
        assert!(tree.written.is_empty());
        assert!(tree.invokes.is_empty());
        assert_eq!(tree.cursors.len(), 1);
    }

    /// What `gui_movie` gives `path`, by its kind: a string's text or a number's digits.
    fn init_of(init: &[(String, InitValue)], path: &str) -> String {
        match &init.iter().find(|(p, _)| p == path).expect(path).1 {
            InitValue::Str(s) => format!("str {s}"),
            InitValue::Int(n) => format!("num {n}"),
            InitValue::Bool(b) => format!("bool {b}"),
        }
    }

    /// 0x0051A040 makes a new movie's cursor (+0xE4) "standard" (0x0051A15C): a movie made again does not keep what the
    /// one before it asked for, and no other movie's cursor is touched.
    #[test]
    fn gui_movie_0x0051a040_starts_the_movies_cursor_standard() {
        let mut tree = Tree::default();
        assert_eq!(GUI_MOVIE_CURSOR, "standard");
        gui_movie(&mut tree, "quickbar", (800, 600));
        assert_eq!(tree.cursors["quickbar"], "standard");
        gui_fs_command_set_cursor(&mut tree, "quickbar", "Hand");
        gui_fs_command_set_cursor(&mut tree, "inventory", "ibeam");
        gui_movie(&mut tree, "quickbar", (800, 600));
        assert_eq!(tree.cursors["quickbar"], "standard");
        assert_eq!(tree.cursors["inventory"], "ibeam");
    }

    /// 0x0051A040 gives the view three variables and no more, in order: Filename (0x0051A24E), OriginalStageWidth
    /// (0x0051A28D), OriginalStageHeight (0x0051A2AF).
    #[test]
    fn gui_movie_0x0051a040_sets_filename_then_width_then_height() {
        let mut tree = Tree::default();
        let paths: Vec<String> = gui_movie(&mut tree, "x", (1, 2)).into_iter().map(|(p, _)| p).collect();
        assert_eq!(
            paths,
            [
                "_root.Filename",
                "_root.OriginalStageWidth",
                "_root.OriginalStageHeight"
            ]
        );
    }

    /// 0x0051A040 sets `_root.Filename` to the movie's own name, as a string (type 4 at 0x0051A246).
    #[test]
    fn gui_movie_0x0051a040_names_the_movie_in_root_filename() {
        let mut tree = Tree::default();
        let init = gui_movie(&mut tree, "inventory", (800, 600));
        assert_eq!(init_of(&init, "_root.Filename"), "str inventory");
        let init = gui_movie(&mut tree, "load_town", (800, 600));
        assert_eq!(init_of(&init, "_root.Filename"), "str load_town");
    }

    /// 0x0051A040 sets `_root.OriginalStageWidth` and `_root.OriginalStageHeight` as numbers (type 3, 0x0051A27E and
    /// 0x0051A2A0): the width and height it was passed, the movie's own stage size (`OpenMovie` 0x00514BAA, 0x00514BB9),
    /// not swapped.
    #[test]
    fn gui_movie_0x0051a040_gives_the_movies_own_stage_size() {
        let mut tree = Tree::default();
        let init = gui_movie(&mut tree, "inventory", (1024, 768));
        assert_eq!(init_of(&init, "_root.OriginalStageWidth"), "num 1024");
        assert_eq!(init_of(&init, "_root.OriginalStageHeight"), "num 768");
        let init = gui_movie(&mut tree, "inventory", (300, 900));
        assert_eq!(init_of(&init, "_root.OriginalStageWidth"), "num 300");
        assert_eq!(init_of(&init, "_root.OriginalStageHeight"), "num 900");
    }

    /// A movie's `SetCursor` fscommand (0x0051C420) replaces the cursor 0x0051A040 gave it, and an empty argument stays
    /// empty instead of going back to "standard".
    #[test]
    fn gui_movie_0x0051a040_cursor_gives_way_to_set_cursor() {
        let mut tree = Tree::default();
        gui_movie(&mut tree, "quickbar", (800, 600));
        gui_fs_command_set_cursor(&mut tree, "quickbar", "Hand");
        assert_eq!(tree.cursors["quickbar"], "Hand");
        gui_fs_command_set_cursor(&mut tree, "quickbar", "");
        assert_eq!(tree.cursors["quickbar"], "");
        assert_eq!(tree.cursors.len(), 1);
    }

    /// The movie's cursor as 0x0051C420 left it is what `ScaleformManager::Update` (0x00516760) makes the interface's
    /// default from: an empty one stays empty there, and so reaches `GUISystem::SetCursor` (0x00523960) as the empty name.
    #[test]
    fn gui_fs_command_set_cursor_0x0051c420_reaches_the_interfaces_cursor_as_it_is() {
        use crate::input::cursor::{STANDARD, set_cursor};
        use paragon_core::input::cursor::interface_default;
        let mut tree = Tree::default();
        gui_fs_command_set_cursor(&mut tree, "quickbar", "Hand");
        let asked = Some(tree.cursors["quickbar"].clone());
        assert_eq!(interface_default(true, None, asked, false, STANDARD.to_owned()), "Hand");
        gui_fs_command_set_cursor(&mut tree, "quickbar", "");
        let asked = Some(tree.cursors["quickbar"].clone());
        let interface = interface_default(true, None, asked, false, STANDARD.to_owned());
        assert_eq!(set_cursor("", &interface), "");
    }

    /// `GUIBookback::GUIBookback` (0x007178B0) registers the texts ShowBookContentsMessage, ShowBookFrontMessage,
    /// HideBookFrontMessage and HideBookBackMessage (0x00717ACF, 0x00717B03, 0x00717B37, 0x00717B6B): each, by that name,
    /// reaches its handler and is taken; text it did not register is not.
    #[test]
    fn gui_bookback_0x007178b0_registers_the_four_book_messages_by_text() {
        let world = ScriptWorld::default();
        let tree = shared_tree();
        assert!(book_message("ShowBookContentsMessage", &tree, &world));
        assert!(tree.0.lock().unwrap().bookback.show_contents, "0x00716A40 ran");

        let tree = shared_tree();
        assert!(book_message("ShowBookFrontMessage", &tree, &world));
        assert!(tree.0.lock().unwrap().bookback.front_up, "0x007170C0 ran");

        let tree = shared_tree();
        tree.0.lock().unwrap().bookback.front_up = true;
        assert!(book_message("HideBookFrontMessage", &tree, &world));
        assert!(!tree.0.lock().unwrap().bookback.front_up, "0x00717100 ran");

        let tree = shared_tree();
        tree.0.lock().unwrap().bookback.back_up = true;
        assert!(book_message("HideBookBackMessage", &tree, &world));
        assert!(!tree.0.lock().unwrap().bookback.back_up, "0x00717120 ran");

        for other in ["ShowBookBackMessage", "SetShowBlackMessage", "BookBack", ""] {
            let tree = shared_tree();
            assert!(!book_message(other, &tree, &world), "{other:?} is not registered");
            assert_eq!(
                tree.0.lock().unwrap().bookback,
                BookBack::default(),
                "{other:?} changes nothing"
            );
        }
    }

    /// `RegisterHandler_ShowBookContentsMessage` (0x007172A0) binds the class `ShowBookContentsMessage` (its name from
    /// `GetName` 0x00716C90) to GUIBookback's `HandleMessage` (0x00716A40, stored at 0x007172BF), which sets ShowContents:
    /// the message under that name shows the book's contents, read back as the `GUIBookback.ShowContents` attribute.
    #[test]
    fn register_handler_show_book_contents_message_0x007172a0_routes_the_message_to_show_contents() {
        let world = ScriptWorld::default();
        for message in ["ShowBookContentsMessage", "GUIBookback.ShowBookContentsMessage"] {
            let tree = shared_tree();
            assert_eq!(
                tree.0.lock().unwrap().get("GUIBookback.ShowContents").as_deref(),
                Some("0")
            );
            book_message(message, &tree, &world);
            let t = tree.0.lock().unwrap();
            assert!(
                t.bookback.show_contents,
                "{message}: HandleMessage 0x00716A40 sets ShowContents"
            );
            assert_eq!(t.get("GUIBookback.ShowContents").as_deref(), Some("1"), "{message}");
        }
    }

    /// 0x007172A0 registers the message to GUIBookback's class (0x00C082CC): the book backing takes it, and its handler
    /// (0x00716A40) sets ShowContents alone, leaving the scenes shown and ShowBlack as they were.
    #[test]
    fn register_handler_show_book_contents_message_0x007172a0_is_taken_by_the_book_and_touches_nothing_else() {
        let world = ScriptWorld::default();
        for (front_up, back_up, show_black) in [(false, false, false), (true, true, true), (true, false, true)] {
            let tree = shared_tree();
            tree.0.lock().unwrap().bookback = BookBack {
                show_contents: false,
                show_black,
                front_up,
                back_up,
            };
            assert!(
                book_message("ShowBookContentsMessage", &tree, &world),
                "the book backing takes the message"
            );
            let expected = BookBack {
                show_contents: true,
                show_black,
                front_up,
                back_up,
            };
            assert_eq!(tree.0.lock().unwrap().bookback, expected);
        }
    }

    /// `RegisterHandler_ShowBookFrontMessage` (0x00717320) binds the class `ShowBookFrontMessage` to GUIBookback's
    /// `HandleMessage` (0x007170C0, stored at 0x0071733F): away from travel to the destination, the front scene shows.
    #[test]
    fn register_handler_show_book_front_message_0x00717320_routes_the_message_to_show_the_front() {
        for state in [0, 1] {
            let mut world = ScriptWorld::default();
            world.0.interface.world_map.travel.state = state;
            for message in ["ShowBookFrontMessage", "GUIBookback.ShowBookFrontMessage"] {
                let tree = shared_tree();
                assert!(!tree.0.lock().unwrap().bookback.front_up);
                assert!(
                    book_message(message, &tree, &world),
                    "{message}: the book backing takes it"
                );
                assert!(
                    tree.0.lock().unwrap().bookback.front_up,
                    "{message}, travel state {state}: 0x007170C0 shows scene 0x3C"
                );
            }
        }
    }

    /// While the world map travels to its destination (`TRAVEL_STATE_EVENT`), the handler 0x007170C0 still takes the
    /// message but leaves the front scene as it was.
    #[test]
    fn register_handler_show_book_front_message_0x00717320_is_taken_but_shows_nothing_while_travelling() {
        use paragon_core::TRAVEL_STATE_EVENT;
        let mut world = ScriptWorld::default();
        world.0.interface.world_map.travel.state = TRAVEL_STATE_EVENT;
        for front_up in [false, true] {
            let tree = shared_tree();
            tree.0.lock().unwrap().bookback.front_up = front_up;
            assert!(
                book_message("ShowBookFrontMessage", &tree, &world),
                "the message is handled"
            );
            assert_eq!(tree.0.lock().unwrap().bookback.front_up, front_up);
        }
    }

    /// 0x00717320 registers the message to GUIBookback's class (0x00C082EC): the book backing takes it, and its handler
    /// (0x007170C0) touches the front scene alone, leaving the contents, ShowBlack and the back scene as they were.
    #[test]
    fn register_handler_show_book_front_message_0x00717320_is_taken_by_the_book_and_touches_nothing_else() {
        let world = ScriptWorld::default();
        for (show_contents, show_black, back_up) in [(false, false, false), (true, true, true), (true, false, true)] {
            let tree = shared_tree();
            tree.0.lock().unwrap().bookback = BookBack {
                show_contents,
                show_black,
                front_up: false,
                back_up,
            };
            assert!(
                book_message("ShowBookFrontMessage", &tree, &world),
                "the book backing takes the message"
            );
            let expected = BookBack {
                show_contents,
                show_black,
                front_up: true,
                back_up,
            };
            assert_eq!(tree.0.lock().unwrap().bookback, expected);
        }
    }

    /// `RegisterHandler_HideBookFrontMessage` (0x007173A0) binds the class `HideBookFrontMessage` to GUIBookback's
    /// `HandleMessage` (0x00717100, stored at 0x007173BF), which hides scene 0x3C. Unlike the show handler (0x007170C0),
    /// it does not check the world map's travel state.
    #[test]
    fn register_handler_hide_book_front_message_0x007173a0_routes_the_message_to_hide_the_front() {
        use paragon_core::TRAVEL_STATE_EVENT;
        for state in [0, 1, TRAVEL_STATE_EVENT] {
            let mut world = ScriptWorld::default();
            world.0.interface.world_map.travel.state = state;
            for message in ["HideBookFrontMessage", "GUIBookback.HideBookFrontMessage"] {
                let tree = shared_tree();
                tree.0.lock().unwrap().bookback.front_up = true;
                book_message(message, &tree, &world);
                assert!(
                    !tree.0.lock().unwrap().bookback.front_up,
                    "{message}, travel state {state}: 0x00717100 hides scene 0x3C"
                );
            }
        }
    }

    /// 0x007173A0 registers the message to GUIBookback's class (0x00C082EC): the book backing takes it, and the handler
    /// returns 1 (0x00717114), whether or not the front scene was up.
    #[test]
    fn register_handler_hide_book_front_message_0x007173a0_is_taken_by_the_book() {
        let world = ScriptWorld::default();
        for front_up in [false, true] {
            let tree = shared_tree();
            tree.0.lock().unwrap().bookback.front_up = front_up;
            assert!(
                book_message("HideBookFrontMessage", &tree, &world),
                "front_up {front_up}: the book backing takes the message"
            );
            assert!(!tree.0.lock().unwrap().bookback.front_up);
        }
    }

    /// The handler 0x00717100 hides only scene 0x3C: the contents, ShowBlack and the back scene (0x3B) stay as they were.
    #[test]
    fn register_handler_hide_book_front_message_0x007173a0_touches_nothing_else() {
        let world = ScriptWorld::default();
        for (show_contents, show_black, back_up) in [(false, false, false), (true, true, true), (true, false, true)] {
            let tree = shared_tree();
            tree.0.lock().unwrap().bookback = BookBack {
                show_contents,
                show_black,
                front_up: true,
                back_up,
            };
            book_message("HideBookFrontMessage", &tree, &world);
            let expected = BookBack {
                show_contents,
                show_black,
                front_up: false,
                back_up,
            };
            assert_eq!(tree.0.lock().unwrap().bookback, expected);
        }
    }

    /// `RegisterHandler_HideBookBackMessage` (0x00717420) binds the class `HideBookBackMessage` to GUIBookback's
    /// `HandleMessage` (0x00717120, stored at 0x0071743F). With no book screen up, `GetShowBookBack` (slot 0x68, called
    /// at 0x00717130) is false, so the handler hides scene 0x3B (slot 0x38 with 0x3B at 0x00717147).
    #[test]
    fn register_handler_hide_book_back_message_0x00717420_hides_the_back_with_no_book_screen_up() {
        let world = ScriptWorld::default();
        for (front_end, screen) in [(2, Screen::None), (2, Screen::MainMenu), (0, Screen::Journal)] {
            for message in ["HideBookBackMessage", "GUIBookback.HideBookBackMessage"] {
                let tree = shared_tree();
                {
                    let mut t = tree.0.lock().unwrap();
                    t.front_end = front_end;
                    t.screen = screen;
                    t.bookback.back_up = true;
                }
                book_message(message, &tree, &world);
                assert!(
                    !tree.0.lock().unwrap().bookback.back_up,
                    "{message}, front end {front_end}, {screen:?}: 0x00717120 hides scene 0x3B"
                );
            }
        }
    }

    /// While a book screen is up, `GetShowBookBack` is true and 0x00717120 jumps past the hide (0x00717134): the back
    /// scene 0x3B stays up, and the book backing still takes the message.
    #[test]
    fn register_handler_hide_book_back_message_0x00717420_keeps_the_back_while_a_book_screen_is_up() {
        let world = ScriptWorld::default();
        for screen in [Screen::Journal, Screen::Inventory, Screen::WorldMap] {
            let tree = shared_tree();
            {
                let mut t = tree.0.lock().unwrap();
                t.front_end = 2;
                t.screen = screen;
                t.bookback.back_up = true;
            }
            assert!(
                book_message("HideBookBackMessage", &tree, &world),
                "{screen:?}: the book backing takes the message"
            );
            assert!(
                tree.0.lock().unwrap().bookback.back_up,
                "{screen:?}: GetShowBookBack is true, so 0x3B stays up"
            );
        }
    }

    /// 0x00717420 registers the message to GUIBookback's class (0x00C082EC): the book backing takes it, since the handler
    /// returns 1 (0x0071714B). The handler 0x00717120 touches only scene 0x3B: the contents, ShowBlack and the front scene
    /// (0x3C) stay as they were.
    #[test]
    fn register_handler_hide_book_back_message_0x00717420_is_taken_and_touches_nothing_else() {
        let world = ScriptWorld::default();
        for (show_contents, show_black, front_up) in [(false, false, false), (true, true, true), (true, false, true)] {
            let tree = shared_tree();
            tree.0.lock().unwrap().bookback = BookBack {
                show_contents,
                show_black,
                front_up,
                back_up: true,
            };
            assert!(
                book_message("HideBookBackMessage", &tree, &world),
                "the book backing takes the message"
            );
            let expected = BookBack {
                show_contents,
                show_black,
                front_up,
                back_up: false,
            };
            assert_eq!(tree.0.lock().unwrap().bookback, expected);
        }
    }

    #[test]
    fn a_mode_leave_pops_every_screen_and_tells_each_to_finish() {
        let mut t = Tree {
            front_end: 2,
            screen: Screen::WorldMap,
            pushed: vec![Screen::MainMenu],
            ..Tree::default()
        };
        pop_full_screens(&mut t);
        assert_eq!((t.screen, t.pushed.len()), (Screen::None, 0));
        // The stack's top first, as 0x0060F240 pops it.
        assert_eq!(t.finishing, [Screen::MainMenu, Screen::WorldMap]);
    }

    /// The app that runs the book's switches ([`book_scene`]) over `tree`.
    fn book_app(tree: &SharedTree) -> App {
        let mut app = App::new();
        app.insert_resource(tree.clone()).add_systems(Update, book_scene);
        app
    }

    /// `GUIWorldMap::Close` (0x0072EF40) first runs `GUIScene`'s Close (0x00A55910): the map has no outro, so it is taken
    /// away at once and its movie told to finish (whose `FinishScene` sends `WorldMapClosed`).
    #[test]
    fn close_0x0072ef40_takes_the_world_map_away_at_once_and_finishes_it() {
        let mut t = Tree {
            front_end: 2,
            screen: Screen::WorldMap,
            ..Tree::default()
        };
        pop_full_screens(&mut t);
        assert!(!t.up(Screen::WorldMap));
        assert!(!t.closing, "no outro to wait for");
        assert_eq!(t.finishing, [Screen::WorldMap]);
    }

    /// `GUIWorldMap::Close` (0x0072EF40) then sets the book backing's ShowBlack false (0x0072EF5D, 0x00716A00): the black the
    /// map as the loading screen turned on (0x006C60D5) stays while the map is up and is off once it is closed; off stays off.
    #[test]
    fn close_0x0072ef40_turns_the_black_backing_off() {
        let tree = book_tree();
        {
            let mut t = tree.0.lock().unwrap();
            t.front_end = 2;
            t.screen = Screen::WorldMap;
            t.loading_map = true;
            t.loading_up = true;
        }
        let mut app = book_app(&tree);
        app.update();
        assert!(tree.0.lock().unwrap().bookback.show_black, "on under the load");
        tree.0.lock().unwrap().loading_up = false;
        app.update();
        assert!(tree.0.lock().unwrap().bookback.show_black, "the map still up");
        pop_full_screens(&mut tree.0.lock().unwrap());
        app.update();
        assert!(!tree.0.lock().unwrap().bookback.show_black, "off at the close");

        // Already off: the close leaves it off.
        let tree = book_tree();
        {
            let mut t = tree.0.lock().unwrap();
            t.front_end = 2;
            t.screen = Screen::WorldMap;
        }
        let mut app = book_app(&tree);
        app.update();
        assert!(!tree.0.lock().unwrap().bookback.show_black);
        pop_full_screens(&mut tree.0.lock().unwrap());
        app.update();
        assert!(!tree.0.lock().unwrap().bookback.show_black);
    }

    /// SetShowBlack (0x00716A00) writes ShowBlack (+0xD0) alone: the world map closed off a book screen still up leaves
    /// ShowContents and the two book scenes (0x3B, 0x3C) as they were.
    #[test]
    fn close_0x0072ef40_changes_only_show_black() {
        let tree = book_tree();
        {
            let mut t = tree.0.lock().unwrap();
            t.front_end = 2;
            t.screen = Screen::Journal;
            t.pushed = vec![Screen::WorldMap];
        }
        let mut app = book_app(&tree);
        app.update();
        let before = {
            let mut t = tree.0.lock().unwrap();
            t.bookback.show_contents = true;
            t.bookback.show_black = true;
            (t.bookback.show_contents, t.bookback.front_up, t.bookback.back_up)
        };
        app.update();
        tree.0.lock().unwrap().pushed.clear();
        app.update();
        let t = tree.0.lock().unwrap();
        assert!(!t.bookback.show_black);
        assert_eq!(
            (t.bookback.show_contents, t.bookback.front_up, t.bookback.back_up),
            before
        );
    }

    #[test]
    fn a_screen_already_told_is_not_told_again() {
        let mut t = Tree {
            front_end: 2,
            screen: Screen::WorldMap,
            closing: true,
            finished: true,
            ..Tree::default()
        };
        pop_full_screens(&mut t);
        assert!(t.finishing.is_empty());
        // Being closed but not yet told: told by the pop.
        let mut t = Tree {
            front_end: 2,
            screen: Screen::Store,
            closing: true,
            ..Tree::default()
        };
        pop_full_screens(&mut t);
        assert_eq!(t.finishing, [Screen::Store]);
        assert!(!t.closing);
    }

    /// Fixture: one ability line, rows `from..=to` of abi_base each with a GUI record (GUIType 1, whose guitypes row has
    /// CombatTraining), each row's PrereqAbility the one before it, `from` the root.
    struct Line {
        from: i32,
        to: i32,
    }

    impl paragon_core::Data for Line {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _file: &str) -> Option<i32> {
            let held = (self.from..=self.to).contains(&row);
            match (table, column) {
                (1, "GUIType") if held => Some(1),
                (1, "PrereqAbility") if held => Some(if row == self.from { 0 } else { row - 1 }),
                (0x6F, "CombatTraining") if row == 1 => Some(0),
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// 0x00715F70: the root of the ability's prerequisite line.
    #[test]
    fn first_prereq_of_0x00715f70_answers_the_root_of_the_line() {
        let d = Line { from: 100, to: 103 };
        assert_eq!(first_prereq_of(&d, "103"), 100);
        assert_eq!(first_prereq_of(&d, "101"), 100);
        assert_eq!(first_prereq_of(&d, "100"), 100);
    }

    /// 0x00716029: at most 20 steps up the line.
    #[test]
    fn first_prereq_of_0x00715f70_walks_at_most_twenty_steps() {
        let d = Line { from: 100, to: 130 };
        assert_eq!(first_prereq_of(&d, "130"), 130 - FIRST_PREREQ_OF_STEPS as u32);
        assert_eq!(first_prereq_of(&d, "120"), 100);
    }

    /// 0x00716018: an argument with no number leaves the id 0, so 0's line is answered, whatever follows.
    #[test]
    fn first_prereq_of_0x00715f70_unread_id_answers_zeros_line() {
        let d = Line { from: 0, to: 3 };
        assert_eq!(first_prereq_of(&d, ""), 0);
        assert_eq!(first_prereq_of(&d, "abc 3"), 0);
        let d = Line { from: 100, to: 103 };
        assert_eq!(first_prereq_of(&d, "abc 103"), 0);
    }

    /// 0x00454190: blanks skipped, the digits up to the first other character.
    #[test]
    fn first_prereq_of_0x00715f70_reads_the_id_as_a_stream() {
        let d = Line { from: 100, to: 103 };
        assert_eq!(first_prereq_of(&d, "  103"), 100);
        assert_eq!(first_prereq_of(&d, "103xyz"), 100);
    }

    /// 0x0071603A..0x00716040: the answer is unsigned; an id past 2^31 (or "-1", read as 0xFFFFFFFF) is answered as it is.
    #[test]
    fn first_prereq_of_0x00715f70_answers_unsigned() {
        let d = Line { from: 100, to: 103 };
        assert_eq!(first_prereq_of(&d, "2147483648"), 2_147_483_648);
        assert_eq!(first_prereq_of(&d, "-1"), u32::MAX);
    }
}
