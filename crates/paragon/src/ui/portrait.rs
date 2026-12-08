//! The portraits of the game's interface (issue #19): a picture of each party member's head, which the portraits movie
//! loads as `img://<token>.dds?Width=..&Height=..` (lib-agent-2's reading, `gui3-portrait`; the camera is
//! `PortraitRenderer::PlaceCamera` as DAOTurnBased's `dev/UI.md` has it from the exe).
//!
//! The engine renders a creature into a 146 by 146 target, registers it under the name `portrait_<tag><counter>` (one
//! global counter, a new name for a new renderer) and then sets that name as the creature's `Portrait` token, so the
//! picture is there when the movie asks. A creature whose appearance has an `Override` in the portraits table (table 7:
//! a bear, a wolf, a golem) has a static texture instead (`portrait_09`) and no render.
//!
//! Here, as PortraitRenderer does it (DAOLib dev/GUI.md, "gui3d: portraits" and the readings after it, lib-agent-2): a
//! figure of its own (the engine's clone, renderer +0x20) is drawn from the creature's looks with its main and off-hand
//! weapons and its helmet taken off (0x007F4440 sets the appearance's slots 3, 4 and 5 to none, 0x00747D10 and
//! 0x00747D50, so the hair a helmet hides is there), in a scene of its own: a root of the studio's, the game's axes,
//! the figure at its origin turned by the row's rotation (`SetOrientation` with (sin(-rot), cos(-rot), 0), 0x007F35CD),
//! held in the portrait expression clip at the row's Expression (anim_base 677 or 678, 0x007F4440's SetTime) where its
//! appearance is its original one and a humanoid's (`refresh_clone`), nothing else moving it. The camera is
//! PlaceCamera's (0x007F3130): from the figure's `head` node, (0, 3 d, 0) turned by the pitch about X, the X and Z
//! adjusts along the camera's own right and up, looking back along the pitched line; 10 degrees of view, near 0.15 and
//! far 40. The lights are the rig's (el_lr_new_day2.mmh's three figure lights) at the row's LightX/Y/Z in the scene's
//! frame, no ambient, no sun, no fog. The hero and the paperdoll are framed by the creature's own record (Render
//! 0x007F4950-0x007F4A14): the save's SavegamePlayerPortrait* where the game was loaded from one, else the Default
//! row's as character creation copies it (0x00739D20), X given the other way; the lights are the row's. The engine
//! keeps two rows (`row_of`): the renderer's, its Tag's or else index 1 (the hero's always index 1), gives the tint and
//! the expression; PlaceCamera's is forced to the appearance type's row where the type is not the original one, or
//! where the renderer's row is index 1, the type is not Human (15) and the creature not the hero
//! (0x007F3175-0x007F322D; never the paperdoll), and a forced row gives every value, the record's camera too. The
//! picture is written as the game's shaders write it, gamma values stored as they are (the game's target is 8-bit, its
//! shaders apply no tone map; the movie reads the pixels as stored).
//!
//! The clear is transparent black (`Setup` 0x007F3E20 gives `SetClearColor` 0x004597B0 four zeros); the figure's level
//! of detail is its level 0 (`Setup` gives `CCObject::SetUnavailableLevels` 0x00695220 the mask 0xE: levels 1 to 3
//! released, `AnimBase::SetUnavailableLevels` 0x00A5CAE0).
//!
//! The target is a plain texture of one level in format index 3 of `s_formatToD3D` (0x00B2DD70: 0x15, A8R8G8B8), made
//! by `CreateRenderTarget` (0x00847330, through `CreateTexture` 0x00846460 and `CreateTexture2D` 0x00868FB0), so it is
//! not multisampled: the camera is `Msaa::Off`. A hero's record field a save lacks is the unset marker 65505.0
//! (`PlaceCamera`), which the row's value replaces.
//!
//! A creature with no head node is framed from the scene's origin, as PlaceCamera leaves the head's place there
//! (0x007F356C).

use crate::render::material::{character::DaoCharacter, character::DaoCharacterParams};
use crate::scripting::{Draws, rules};
use crate::transforms::head_transform;
use crate::vector::{ToCore, ToGlam};
use crate::world::level::{Install, figures::Paperdoll};
use bevy::camera::RenderTarget;
use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy::render::gpu_readback::{ReadbackComplete, ReadbackOnce};
use bevy::render::render_resource::PipelineCache;
use bevy::render::render_resource::{TextureFormat, TextureUsages};
use bevy::render::view::{Msaa, Tonemapping};
use bevy::render::{Render, RenderApp, RenderSystems};
use bevy::transform::helper::TransformHelper;
use paragon_assets::Clip;
use paragon_core::gui::PortraitRender;
use paragon_core::gui::portrait::paper_moves;
use paragon_core::gui::portrait::{
    GENDER_FEMALE, PORTRAIT_CLEAR_COLOR, PORTRAIT_FAR, PORTRAIT_FOV, PORTRAIT_LIGHT_PROBE, PORTRAIT_LIGHT_RIG,
    PORTRAIT_NEAR, PORTRAIT_SCENE_KEEPS_ALPHA, PORTRAIT_SIZE, Pose, TAG_PAPERDOLL, refresh_clone, rendering_moves,
    static_portrait,
};
use paragon_core::gui::views::Invoke;
use paragon_data::tables::Tables;
use paragon_gui::gfx::Image as Picture;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// The render layer the portrait camera sees (the creature is on it as well as layer 0).
const LAYER: usize = 1;
/// Where the portrait's scene stands: far under the level.
const SCENE_AT: Vec3 = Vec3::new(0.0, -2000.0, 0.0);
/// The engine makes a portrait at once (CCCreature::UpdatePortrait 0x006AE2D0 calls PortraitRenderer::Render 0x007F46E0
/// and returns), so a member is never seen without one. Here the copy is drawn by Bevy, which compiles the pipelines a
/// new view or a new material needs in the background and draws nothing with them meanwhile: the picture is read once
/// the copy has been drawn for `SETTLE` frames and no pipeline has been waiting for `QUIET` frames running (seen at
/// Ostagar: 8 to 10 frames, where a fixed 200 kept a recruit's ring grey for 12 s and more, #166), and after `FRAMES`
/// whatever the pipelines.
const SETTLE: u32 = 8;
const QUIET: u32 = 4;
const FRAMES: u32 = 200;

/// The id the paperdoll of character creation (tag "paperdoll", a creature of its own with no object in the script
/// world) has as a portrait's subject.
pub const PAPERDOLL: u32 = u32::MAX - 1;

/// The pictures made, by the name the token gives (lower case, no extension): what `img://` finds first.
#[derive(Resource, Clone, Default)]
pub struct Registered(pub Arc<Mutex<HashMap<String, Picture>>>);

/// Each party member's `Portrait` token, by object, once there is a picture (or a static one) to ask for.
#[derive(Resource, Default)]
pub struct PortraitNames(pub HashMap<u32, String>);

#[derive(Resource, Default)]
struct Studio {
    /// Members to make a portrait of, in turn.
    queue: Vec<u32>,
    /// Members asked for already (made, being made, or queued).
    asked: HashSet<u32>,
    /// The one under way.
    current: Option<Current>,
    /// The count of the renderers set up, as the engine's (`Setup::s_counter` 0x00C3905C).
    counter: u32,
    /// Finished pictures, from the readback.
    done: Arc<Mutex<Vec<(u32, Vec<u8>)>>>,
}

/// The pipelines the render world has waiting to compile, as its last frame left them.
#[derive(Resource, Clone, Default)]
pub(crate) struct Compiling(Arc<AtomicUsize>);

impl Compiling {
    /// The pipelines waiting to compile as the render world's last frame left them.
    pub(crate) fn waiting(&self) -> usize {
        self.0.load(Ordering::Relaxed)
    }
}

/// Whether a copy dressed `frames` frames ago, the last `quiet` of them with no pipeline waiting, has been drawn
/// ([`SETTLE`], [`QUIET`], [`FRAMES`]).
pub(crate) fn drawn(frames: u32, quiet: u32) -> bool {
    frames >= FRAMES || (frames >= SETTLE && quiet >= QUIET)
}

/// A figure's meshes, and whether it is drawn: it has meshes and every one has its material (the render path gives them
/// after).
pub(crate) fn figure_meshes(
    root: Entity,
    children: &Query<&Children>,
    meshes: &Query<(), With<Mesh3d>>,
    materials: &Query<&MeshMaterial3d<DaoCharacter>>,
    standards: &Query<(), With<MeshMaterial3d<StandardMaterial>>>,
) -> (Vec<Entity>, bool) {
    let all: Vec<Entity> = children
        .iter_descendants(root)
        .filter(|d| meshes.contains(*d))
        .collect();
    let settled = !all.is_empty() && all.iter().all(|d| materials.contains(*d) || standards.contains(*d));
    (all, settled)
}

/// A target a figure's camera draws into, read back or copied from: the game's shaders write gamma values, stored as
/// they are, so an 8-bit target that is not sRGB.
pub(crate) fn gamma_target(images: &mut Assets<Image>, width: u32, height: u32) -> Handle<Image> {
    let mut image = Image::new_target_texture(width, height, TextureFormat::Rgba8Unorm, None);
    image.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    images.add(image)
}

/// A figure's camera into its [`gamma_target`] `image`, `fov` degrees of view: no tone map and no dither, the gamma
/// values stored as the shaders write them.
pub(crate) fn figure_camera(image: &Handle<Image>, fov: f32, near: f32, far: f32) -> impl Bundle {
    (
        Camera3d::default(),
        RenderTarget::Image(image.clone().into()),
        Tonemapping::None,
        bevy::render::view::DebandDither::Disabled,
        Projection::Perspective(PerspectiveProjection {
            fov: fov.to_radians(),
            near,
            far,
            ..default()
        }),
    )
}

/// The light from a figure's camera for the materials Bevy lights (the stand-ins), on the camera's layer alone.
pub(crate) fn stand_in_light(layer: usize) -> impl Bundle {
    (
        DirectionalLight {
            illuminance: 22000.0,
            shadow_maps_enabled: false,
            ..default()
        },
        RenderLayers::layer(layer),
    )
}

/// A picture read back from the GPU, its rows padded to the GPU's alignment (256 bytes), cut to `width` pixels a row of
/// `height` rows.
pub(crate) fn unpadded(padded: &[u8], width: u32, height: u32) -> Vec<u8> {
    let stride = (padded.len() / height as usize).max(1);
    let row = width as usize * 4;
    padded
        .chunks(stride)
        .flat_map(|padded_row| padded_row[..row.min(padded_row.len())].iter().copied())
        .collect()
}

fn count_compiling(cache: Res<PipelineCache>, compiling: Res<Compiling>) {
    compiling.0.store(cache.waiting_pipelines().count(), Ordering::Relaxed);
}

struct Current {
    member: u32,
    /// The target's name, which becomes the member's `Portrait` token (`paragon_core::gui::portrait::setup`).
    name: String,
    camera: Entity,
    /// The portrait's own scene (a root in the game's axes) and the figure in it, drawn from the creature's looks
    /// (level.rs's `Sitter`): posed as the engine's clone is (the portrait expression clip at the row's Expression), on
    /// the portrait layer alone, in materials of its own lit by the portrait's rig, so nothing that moves or lights the
    /// creature in the scene reaches the picture.
    scene: Entity,
    sitter: Entity,
    pose: Pose,
    light: Entity,
    /// The figure's bones by name (lower case), once it is drawn.
    bones: HashMap<String, Entity>,
    /// The figure's own character materials, which the rig lights.
    materials: Vec<Handle<DaoCharacter>>,
    dressed: bool,
    /// The pose clip.
    clip: Option<Clip>,
    image: Handle<Image>,
    frames: u32,
    /// The frames in a row no pipeline has been waiting.
    quiet: u32,
    read: bool,
}

/// The scripts' calls into a movie (the [`Invoke`]s the rules tell, the `InvokeCallbackMessage`s
/// `DisplayPortraitMessage` sends, 0x00662050) given to the movies' players through the interface tree's `invokes`; the
/// GUI system takes them and the movie they name runs them (the GUI system's InvokeCallback handler; gui.rs runs the
/// tree's `invokes`).
fn script_messages(mut calls: MessageReader<Invoke>, tree: Res<crate::ui::gui::SharedTree>) {
    if calls.is_empty() {
        return;
    }
    tree.lock().invokes.extend(calls.read().cloned());
}

pub struct PortraitPlugin;

impl Plugin for PortraitPlugin {
    fn build(&self, app: &mut App) {
        let compiling = Compiling::default();
        app.init_resource::<Registered>()
            .add_message::<Invoke>()
            .add_message::<PortraitRender>()
            .init_resource::<PortraitNames>()
            .init_resource::<Studio>()
            .insert_resource(compiling.clone())
            .init_resource::<crate::save::savewrite::HeroFolder>()
            .add_systems(
                Update,
                (
                    read_rig,
                    ask,
                    subject.pipe(make),
                    save_info_steps.pipe(char_gen_save_info),
                    update_character_portrait,
                    hero_stats_xml.pipe(hero_stats_taken),
                )
                    .chain()
                    .in_set(crate::frame::InterfaceUpdateSet),
            )
            .add_systems(Update, script_messages.in_set(crate::frame::InterfaceUpdateSet));
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app
                .insert_resource(compiling)
                .add_systems(Render, count_compiling.in_set(RenderSystems::Cleanup));
        }
    }
}

/// `GUICharGen::HandleMessage_CharGenSaveInfoMessage` (0x007371C0, core's
/// [`paragon_core::game_modes::chargen::gui_char_gen::handle_message_char_gen_save_info_message`]) where the review
/// page's Save has come (`CharGenState::save_info_due`): the steps carried out with the game's hero folder
/// ([`crate::save::savewrite::HeroFolder`]) in Paragon's own characters folder. The mode controller has its creation
/// mode while the game is in it. The Saving scene is shown and closed within the one call, so it goes straight to its
/// Outro (saving.rs: the scene's hide plays it and the movie closes itself), and only where its movie is played. The
/// paperdoll's pictures are [`update_character_portrait`]'s, which runs next.
///
/// Not done: the character file itself. `GUIPaperdoll::WriteCharFile` (0x007BE490) makes a GFF4 `CHAR` file with the
/// head's recipe, and Paragon has no GFF4 writer nor the recipe whole (core's `CharData::for_writing`), so the step
/// only says where the file would go. The steps are [`save_info_steps`]'s, made over the rules.
fn char_gen_save_info(
    In(made): In<Option<(SaveInfoSteps, Option<String>)>>,
    mut chargen: ResMut<crate::ui::gui::chargen_messages::CharGenState>,
    mut folder: ResMut<crate::save::savewrite::HeroFolder>,
    mut saving: Option<ResMut<crate::save::saving::Saving>>,
) {
    use paragon_core::game_modes::chargen::gui_char_gen::SaveInfoStep;
    let Some((steps, named)) = made else {
        return;
    };
    chargen.save_info_due = false;
    folder.0 = named;
    for step in steps {
        match step {
            SaveInfoStep::ShowScene(_) => {
                if let Some(saving) = saving.as_mut().filter(|s| s.screen.movie) {
                    saving.screen.up = true;
                }
            }
            SaveInfoStep::RefreshPaperdoll => chargen.character_portrait_due = true,
            SaveInfoStep::WriteCharFile(path) => {
                if let Some(path) = path {
                    info!("character file: {} is not written (no GFF4 writer)", path.display());
                } else {
                    warn!("character file: the hero's name cannot name a file");
                }
            }
            SaveInfoStep::CloseScene(_) => {
                if let Some(saving) = saving.as_mut().filter(|s| s.screen.movie) {
                    saving.screen.outro = true;
                }
            }
        }
    }
}

/// The hero's name as the scripts have it, empty where it has none: what a new hero folder is named from.
fn name_of(hero: Option<&paragon_core::world::state::object::Object>) -> String {
    hero.and_then(|h| h.name.text.clone()).unwrap_or_default()
}

/// The hero's folder made where it is new, its failure logged under `what`: whether it is there.
fn make_folder(path: &std::path::Path, what: &str) -> bool {
    std::fs::create_dir_all(path)
        .map_err(|e| warn!("{what}: {}: {e}", path.display()))
        .is_ok()
}

/// The steps of creation's save, in order (core's `handle_message_char_gen_save_info_message`).
type SaveInfoSteps = Vec<paragon_core::game_modes::chargen::gui_char_gen::SaveInfoStep>;

/// [`char_gen_save_info`]'s steps, made over the rules where the review page's Save has come: the hero's folder as the
/// steps name it (made in the characters folder where it is new) answered with them, for the caller to keep.
fn save_info_steps(
    chargen: Res<crate::ui::gui::chargen_messages::CharGenState>,
    world: &World,
    folder: Res<crate::save::savewrite::HeroFolder>,
) -> Option<(SaveInfoSteps, Option<String>)> {
    if !chargen.save_info_due {
        return None;
    }
    let players = paragon_assets::save::own_characters_dir();
    let w = rules::rules(world);
    let hero_name = name_of(w.get(w.hero()));
    let mut named = folder.0.clone();
    let steps = paragon_core::game_modes::chargen::gui_char_gen::handle_message_char_gen_save_info_message(
        w,
        w.game_mode_controller().mode() == paragon_core::gui::GameMode::CharGen,
        &mut named,
        &players,
        || crate::save::savewrite::make_new_hero_folder_name(&players, &hero_name),
        |path| make_folder(path, "character file"),
    );
    Some((steps, named))
}

/// `GUIPaperdoll::UpdateCharacterPortrait` (0x007B2AF0, [`paragon_core::gui::paperdoll::update_character_portrait`])
/// where creation's end has asked for it (`CharGenState::character_portrait_due`, 0x007FCD02): the hero's folder named
/// where the game has none yet ([`crate::save::savewrite::HeroFolder`], the name the save writer would give it) and
/// made in Paragon's own characters folder, and the paper creature's portrait written there as a PNG. The portrait
/// renderer's surface is the picture the studio registered for the paperdoll, written as it stands, as the exe writes
/// its target (`SaveQueuedScreenshots` 0x0045A500 with the renderer's own surface); the creation screen had its paper
/// creature when the end came. Where the paperdoll has its screenshot paperdoll (+0x30C: `UpdateCharGenScreenshot`
/// 0x007C0190 has made it, the stage's `screenshot`), the figure's `<folder>.jpg` is written from that paperdoll's
/// renderer's target (ui/paperdoll.rs, `CharGenScreenshot::save`).
fn update_character_portrait(
    mut commands: Commands,
    mut chargen: ResMut<crate::ui::gui::chargen_messages::CharGenState>,
    rules: rules::Rules,
    mut folder: ResMut<crate::save::savewrite::HeroFolder>,
    names: Res<PortraitNames>,
    registered: Res<Registered>,
    stage: Res<crate::ui::stage::Stage>,
    screenshot: Option<Res<crate::ui::paperdoll::CharGenScreenshot>>,
) {
    if !chargen.character_portrait_due {
        return;
    }
    chargen.character_portrait_due = false;
    let players = paragon_assets::save::own_characters_dir();
    let picture = names.0.get(&PAPERDOLL).and_then(|name| {
        registered
            .0
            .lock()
            .unwrap()
            .get(&name.to_ascii_lowercase())
            .map(Picture::png)
    });
    let hero_name = name_of(rules.get(rules.hero()));
    let written = paragon_core::gui::paperdoll::update_character_portrait(
        &mut folder.0,
        &players,
        || crate::save::savewrite::make_new_hero_folder_name(&players, &hero_name),
        |path| make_folder(path, "character portrait"),
        true,
        picture.is_some(),
        stage.screenshot.is_some(),
    );
    if let (Some(request), Some(png)) = (written.portrait, picture) {
        match std::fs::write(&request.path, png) {
            Ok(()) => info!("character portrait: {}", request.path.display()),
            Err(e) => warn!("character portrait: {}: {e}", request.path.display()),
        }
    }
    if let Some(request) = written.screenshot
        && !screenshot.is_some_and(|s| s.save(&mut commands, request))
    {
        warn!("character portrait: the screenshot paperdoll has no target to write");
    }
}

/// `GUI::WriteHeroStatsXml` (0x007B8ED0, [`paragon_core::gui::hero_stats::write_hero_stats_xml`]) where creation's end
/// has asked for it (`CharGenState::hero_stats_due`, 0x007FCD0D, right after the pictures at 0x007FCD02): the hero's
/// stats saved as `<folder>.xml` in the hero's folder of Paragon's own characters folder. It runs after
/// [`update_character_portrait`], which names and makes that folder, so the stats are read when the pictures are
/// written. The file is opened as the exe opens it, with no folder made for it (`fopen_s` at 0x004B53E0): where that
/// fails nothing is written. Whether it was asked for is answered for [`hero_stats_taken`], which takes the ask.
fn hero_stats_xml(
    chargen: Res<crate::ui::gui::chargen_messages::CharGenState>,
    world: &World,
    install: Option<Res<Install>>,
    talks: Option<Res<crate::conversation::dialogue::talks::Talks>>,
    folder: Res<crate::save::savewrite::HeroFolder>,
) -> bool {
    if !chargen.hero_stats_due {
        return false;
    }
    // The tables name the stats' elements: a run without the install has no creation screen to end.
    let Some(install) = install else { return true };
    let players = paragon_assets::save::own_characters_dir();
    let data = crate::scripting::install_data::InstallData::new(&install.0, talks.as_deref());
    let folder = folder.0.as_deref().unwrap_or_default();
    let stats = paragon_core::gui::hero_stats::write_hero_stats_xml(rules::rules(world), Some(&data), &players, folder);
    let Some(stats) = stats else { return true };
    match std::fs::write(&stats.path, stats.file_bytes()) {
        Ok(()) => info!("hero stats: {}", stats.path.display()),
        Err(e) => warn!("hero stats: {}: {e}", stats.path.display()),
    }
    true
}

/// The hero stats' ask taken where [`hero_stats_xml`] answered it.
fn hero_stats_taken(In(taken): In<bool>, mut chargen: ResMut<crate::ui::gui::chargen_messages::CharGenState>) {
    if taken {
        chargen.hero_stats_due = false;
    }
}

/// The backdrop tint of a creature's row (the Default row's, 1, for the paperdoll: CharGenStartAppearanceScene copies
/// it; 1 for the hero, 0x007F3740).
pub fn tint_of(install: &paragon_assets::Index, tag: &str) -> i32 {
    // The tint is the renderer's row's, which the appearance does not choose: any type will do.
    row_of(install, tag, 0, 0, None).tint
}

/// The camera Render (0x007F46E0) gives PlaceCamera from a creature's record (0x007F499E-0x007F4A14): (pitch +0x58,
/// turn +0x5C, distance +0x60, up / down +0x68, left / right +0x64 times -1.0, the double at 0x00AF0E48).
pub(crate) fn record_camera(r: &paragon_assets::save::SavedPortrait) -> (f32, f32, f32, f32, f32) {
    (r.pitch, r.yaw, r.distance, r.position_v, -r.position_h)
}

/// The portraits table (m2da_base's table 7).
const PORTRAITS_TABLE: i32 = 7;

/// A text cell of the portraits table's row of that ID.
fn portraits_text(install: &paragon_assets::Index, row: i32, column: &str) -> Option<String> {
    install
        .worksheet_cell(PORTRAITS_TABLE, row, column)
        .ok()
        .and_then(|c| c.text().map(str::to_owned))
}

/// A number cell of the portraits table's row of that ID.
fn portraits_number(install: &paragon_assets::Index, row: i32, column: &str) -> Option<f32> {
    install
        .worksheet_cell(PORTRAITS_TABLE, row, column)
        .ok()
        .and_then(|c| c.number())
        .map(|n| n as f32)
}

/// The static portrait of a creature of that appearance type, where the table gives one (Render's override check,
/// [`static_portrait`]).
fn override_of(install: &paragon_assets::Index, appearance: i32) -> Option<String> {
    let rows = install.worksheet_rows(PORTRAITS_TABLE).unwrap_or_default();
    static_portrait(
        &rows,
        |r| portraits_number(install, r, "Appearance").map(|a| a as i32),
        |r| portraits_text(install, r, "Override"),
        appearance,
    )
}

/// A creature's portrait pose ([`Pose::of_rows`]) over the install's portraits table, the record's camera Render passes
/// for the hero and the paper creature ([`record_camera`]) where one is kept.
fn row_of(
    install: &paragon_assets::Index,
    tag: &str,
    appearance: i32,
    original: i32,
    record: Option<paragon_assets::save::SavedPortrait>,
) -> Pose {
    let rows = install.worksheet_rows(PORTRAITS_TABLE).unwrap_or_default();
    Pose::of_rows(
        rows.len(),
        |index, column| rows.get(index).and_then(|&r| portraits_text(install, r, column)),
        |index, column| rows.get(index).and_then(|&r| portraits_number(install, r, column)),
        tag,
        (appearance, original),
        record.as_ref().map(record_camera),
    )
}

/// The camera the paper creature begins with: the Default row's, which CharGenStartAppearanceScene (0x00739D20) copies
/// into its +0x598 record (0x00739FDB to 0x0073A042), and so the portrait sliders' first values (their getters,
/// 0x007FE900 to 0x007FE9C0, read the record).
pub(crate) fn paper_default(install: &paragon_assets::Index) -> Pose {
    // The paper creature is never forced (`camera_forced`), so its appearance does not choose the row.
    row_of(install, TAG_PAPERDOLL, 0, 0, None)
}

/// The party's members that have no portrait yet are asked for, in the party's order.
fn ask(
    tree: Res<crate::ui::gui::SharedTree>,
    install: Res<Install>,
    rules: rules::Rules,
    mut renders: MessageReader<PortraitRender>,
    mut studio: ResMut<Studio>,
    mut names: ResMut<PortraitNames>,
    objects: Query<(Entity, &Draws)>,
    paper: Query<(Entity, &Paperdoll)>,
    models: crate::creature::figure::Figured<&crate::creature::model_lod::ModelLods>,
    children: Query<&Children>,
    meshes: Query<(), With<Mesh3d>>,
    mut figures: Local<HashMap<u32, (Entity, Option<Entity>, usize)>>,
    mut last_moves: Local<Vec<(u8, f32)>>,
    stage: Option<ResMut<crate::ui::stage::Stage>>,
) {
    // A model rebuilt (the figure made again, its meshes made again: an appearance or equipment change, a new area's
    // figure) is photographed again, as the engine's model rebuild (0x006BDC70) ends in Render(1, 1, 1) where the
    // creature has a renderer (0x006BE2A0-0x006BE2C0; DAOLib dev/GUI.md, "Triggers"). The model is known by its own
    // meshes (ModelLods, made with it): what else hangs under the creature (an effect's meshes, an arrow stuck in it, a
    // weapon's trail) comes and goes without a rebuild. Nothing else re-renders a portrait: no timer, and not a
    // cutscene's or a conversation's end (the picture is of the renderer's own clone, which neither poses).
    let subjects = objects
        .iter()
        .filter_map(|(e, d)| Some((e, rules.drawn(*d)?.id)))
        .chain(paper.iter().map(|(e, _)| (e, PAPERDOLL)));
    for (entity, object) in subjects {
        // A figure with no model of its own yet (or none: the paperdoll's) by the count of its meshes.
        let model = models
            .of(entity)
            .and_then(crate::creature::model_lod::ModelLods::first_mesh);
        let count = if model.is_some() {
            0
        } else {
            children
                .iter_descendants(entity)
                .filter(|d| meshes.get(*d).is_ok())
                .count()
        };
        if model.is_none() && count == 0 {
            continue;
        }
        let now = (entity, model, count);
        if figures.insert(object, now).is_some_and(|before| before != now) {
            studio.asked.remove(&object);
        }
    }
    let mut members: Vec<(u32, String)> = {
        let tree = tree.lock();
        // The bar's members and their summons, each joining the active party rendered (`CCParty::Add` 0x00637560 calls
        // `UpdatePortrait`), and in camp the rest of the pool (`UpdatePortraitsForArea` 0x00631EB0 ->
        // `UpdateInactivePortraits` 0x00631710), whose portraits the camp's screens show.
        let pool = tree.pool_members.iter().filter(|_| tree.in_camp);
        let mut subjects: Vec<(u32, String)> = Vec::new();
        for m in tree.members.iter().chain(tree.summons.iter().flatten()).chain(pool) {
            if !subjects.iter().any(|s| s.0 == m.id) {
                subjects.push((m.id, m.tag.clone()));
            }
        }
        // The party picker's followers, whose portraits its slots show (#147).
        if let Some(p) = &tree.picker {
            subjects.extend(
                p.names
                    .iter()
                    .filter(|(id, _)| !subjects.iter().any(|s| s.0 == **id))
                    .map(|(id, n)| (*id, n.1.clone()))
                    .collect::<Vec<_>>(),
            );
        }
        subjects
    };
    // Character creation's paperdoll, while it is up (a figure of its own, the portrait circle of its pages).
    let paper_up = paper.iter().next().is_some() && tree.lock().front_end == 1;
    if paper_up {
        members.push((PAPERDOLL, "paperdoll".into()));
    }
    // `Paperdoll.UpdatePortrait` (0x007BC6C0): the paper creature's portrait is rendered again, where there is one.
    if let Some(mut stage) = stage
        && stage.reportrait
        && paragon_core::game_modes::chargen::gui_paperdoll::handle_message_update_portrait_message(
            &mut stage.reportrait,
            paper_up,
        )
    {
        studio.asked.remove(&PAPERDOLL);
    }
    // `CCCreature::UpdatePortrait` (0x006AE2D0) asked of the core (a follower chosen in the party picker away from
    // camp, `SelectEntry` 0x00766040): each creature's portrait is rendered again.
    for render in renders.read() {
        studio.asked.remove(&render.creature);
    }
    // A portrait slider moved: the paper creature's portrait is rendered again (each SetPortrait* ends in
    // CCCreature::RenderPortrait; the Background's does not, 0x007FF450).
    let moves = rendering_moves(paper_moves(&tree.lock()));
    if *last_moves != moves {
        *last_moves = moves;
        studio.asked.remove(&PAPERDOLL);
    }
    for (id, _) in members {
        if studio.asked.contains(&id) {
            continue;
        }
        studio.asked.insert(id);
        let appearance = paper.iter().find(|_| id == PAPERDOLL).map_or_else(
            || rules.model_state(id).map_or(0, |o| o.appearance),
            |(_, p)| p.appearance,
        );
        // A static portrait needs no render.
        if let Some(name) = override_of(&install.0, appearance) {
            names.0.insert(id, name.to_ascii_lowercase());
        } else if names.0.contains_key(&id) {
            studio.queue.push(id);
        } else {
            // One with no picture yet (a member just joined) before the pictures made again, which have one to show
            // meanwhile.
            let at = studio
                .queue
                .iter()
                .position(|q| names.0.contains_key(q))
                .unwrap_or(studio.queue.len());
            studio.queue.insert(at, id);
        }
    }
}

/// The portrait camera and its light, which follow the figure's head.
#[derive(Component)]
pub(crate) struct Rig;

/// What the studio reads of the figures and the camera (a system takes sixteen parameters).
#[derive(bevy::ecs::system::SystemParam)]
struct Figures<'w, 's> {
    children: Query<'w, 's, &'static Children>,
    names: Query<'w, 's, &'static Name>,
    meshes: Query<'w, 's, (), With<Mesh3d>>,
    characters: ResMut<'w, Assets<DaoCharacter>>,
    /// The figures' local transforms (the pose written), the camera's and its light's, and the places made from the
    /// locals ([`TransformHelper`], which reads every `Transform`): one at a time.
    transforms: ParamSet<
        'w,
        's,
        (
            Query<'w, 's, &'static mut Transform, Without<Rig>>,
            Query<'w, 's, &'static mut Transform, With<Rig>>,
            TransformHelper<'w, 's>,
        ),
    >,
    rests: Query<'w, 's, &'static crate::world::level::creature_spawn::ClipRest>,
    materials: Query<'w, 's, &'static MeshMaterial3d<DaoCharacter>>,
    standards: Query<'w, 's, (), With<MeshMaterial3d<StandardMaterial>>>,
    loaded: Option<Res<'w, crate::save::savegame::LoadedGame>>,
    rig: Option<Res<'w, PortraitRig>>,
    tree: Res<'w, crate::ui::gui::SharedTree>,
}

/// What [`make`] reads of the rules for the portrait it begins: the subject, what it is called by, its appearance and
/// its gender, its appearance's original type where one is kept, and its looks.
struct Subject {
    member: u32,
    who: (String, i32, i32),
    original: Option<i32>,
    looks: (String, Option<paragon_assets::Look>),
}

/// The rules [`make`] reads for the next portrait in the queue, where the studio comes to begin one this frame: none
/// under way, or the one under way finished (its picture read back).
fn subject(
    world: &World,
    install: Res<Install>,
    studio: Res<Studio>,
    paper: Query<(Entity, &Paperdoll)>,
) -> Option<Subject> {
    let begins = studio.current.is_none() || !studio.done.lock().unwrap().is_empty();
    let member = studio.queue.first().copied().filter(|_| begins)?;
    let world = rules::rules(world);
    let who = if member == PAPERDOLL {
        let p = paper.iter().next().map(|(_, p)| (p.appearance, p.gender));
        ("paperdoll".into(), p.map_or(0, |p| p.0), p.map_or(0, |p| p.1))
    } else {
        let o = world.get(member);
        (
            o.map_or_else(String::new, |o| o.tag.clone()),
            world.model_state(member).map_or(0, |m| m.appearance),
            paragon_core::world::creature::appearance::gender(world.creature(member)),
        )
    };
    Some(Subject {
        member,
        who,
        original: world.creature(member).and_then(|c| c.original_appearance),
        looks: sitter_look(&install.0, world, member, paper.iter().next().map(|(_, p)| p)),
    })
}

/// The studio: one portrait at a time, a camera until the figure is drawn, then the readback. The rules of the portrait
/// it begins are [`subject`]'s.
fn make(
    In(subject): In<Option<Subject>>,
    mut commands: Commands,
    mut studio: ResMut<Studio>,
    mut images: ResMut<Assets<Image>>,
    install: Res<Install>,
    registered: Res<Registered>,
    mut names: ResMut<PortraitNames>,
    objects: crate::scripting::ObjectDrawings,
    paper: Query<(Entity, &Paperdoll)>,
    figures: Figures,
    compiling: Res<Compiling>,
) {
    // Whether a subject has a figure in the scene (one not drawn yet, or not in the area, has no portrait yet).
    let in_scene = |member: u32| -> bool {
        if member == PAPERDOLL {
            paper.iter().next().is_some()
        } else {
            objects.entity(member).is_some()
        }
    };
    let Figures {
        children,
        names: node_names,
        meshes,
        mut characters,
        mut transforms,
        rests,
        materials,
        standards,
        loaded,
        rig,
        tree,
    } = figures;
    let Some(rig) = rig.as_deref() else {
        return;
    };
    // A finished picture: registered under the name its target was set up with, which is the token. `Setup`
    // (0x007F3E20) hands the token over before the render (0x007F3FD5), the target being live; here it is given once
    // the copy is there to be asked for. The registry finds a picture by its name in lower case (the texture cache's
    // names have no case).
    let finished: Vec<(u32, Vec<u8>)> = std::mem::take(&mut *studio.done.lock().unwrap());
    for (member, padded) in finished {
        // The one under way is the one read (one portrait at a time).
        let Some(c) = studio.current.take() else {
            continue;
        };
        let rgba = unpadded(&padded, PORTRAIT_SIZE, PORTRAIT_SIZE);
        let name = c.name;
        let key = name.to_ascii_lowercase();
        registered.0.lock().unwrap().insert(
            key.clone(),
            Picture {
                width: PORTRAIT_SIZE,
                height: PORTRAIT_SIZE,
                rgba,
            },
        );
        info!("portrait: {name} made");
        // PARAGON_PORTRAIT_DUMP=<folder>: each picture as a PNG, for a look.
        if let (Some(dir), Some(picture)) = (
            std::env::var_os("PARAGON_PORTRAIT_DUMP"),
            registered.0.lock().unwrap().get(&key),
        ) {
            let _ = std::fs::write(std::path::Path::new(&dir).join(format!("{name}.png")), picture.png());
        }
        names.0.insert(member, name);
        commands.entity(c.camera).despawn();
        commands.entity(c.light).despawn();
        commands.entity(c.scene).despawn();
    }
    // The one under way: the figure drawn and dressed, the frames it needs to draw (the pipelines may still be
    // compiling), then the readback.
    let studio = &mut *studio;
    if let Some(current) = studio.current.as_mut() {
        if !current.dressed && figure_meshes(current.sitter, &children, &meshes, &materials, &standards).1 {
            current.dressed = true;
            current.bones = children
                .iter_descendants(current.sitter)
                .filter_map(|d| node_names.get(d).ok().map(|n| (n.as_str().to_ascii_lowercase(), d)))
                .collect();
            // On the portrait layer alone, and each character material its own, which the rig lights.
            for d in children.iter_descendants(current.sitter) {
                if meshes.get(d).is_err() {
                    continue;
                }
                let mut entity = commands.entity(d);
                entity.insert(RenderLayers::layer(LAYER));
                if let Ok(MeshMaterial3d(handle)) = materials.get(d)
                    && let Some(mut material) = characters.get(handle).cloned()
                {
                    material.state = material.state.apply_state(PORTRAIT_SCENE_KEEPS_ALPHA);
                    let own = characters.add(material);
                    entity.insert(MeshMaterial3d(own.clone()));
                    current.materials.push(own);
                }
            }
        }
        if current.dressed {
            if let Some(clip) = &current.clip {
                let rest = rests.get(current.sitter).ok();
                pose(
                    clip,
                    current.pose.expression,
                    rest,
                    &current.bones,
                    &mut transforms.p0(),
                );
            }
            let shot = shoot(
                current.sitter,
                current.scene,
                &current.pose,
                rig,
                &children,
                &node_names,
                &transforms.p2(),
            );
            if let Some(shot) = shot {
                let mut rigs = transforms.p1();
                if let Ok(mut t) = rigs.get_mut(current.camera) {
                    *t = shot.camera;
                }
                if let Ok(mut t) = rigs.get_mut(current.light) {
                    *t = shot.camera;
                }
                for handle in &current.materials {
                    if let Some(mut material) = characters.get_mut(handle) {
                        light(&mut material.params, &shot.lights);
                    }
                }
            }
            // Counted once the figure is dressed: its pipelines compile from then.
            current.frames += 1;
            current.quiet = if compiling.waiting() == 0 { current.quiet + 1 } else { 0 };
        }
        let ready = drawn(current.frames, current.quiet);
        if ready && !current.read {
            debug!(
                "portrait: read after {} frames, {} character materials lit",
                current.frames,
                current.materials.len()
            );
            current.read = true;
            let (member, done) = (current.member, studio.done.clone());
            commands
                .spawn(ReadbackOnce::texture(current.image.clone()))
                .observe(move |event: On<ReadbackComplete>| {
                    done.lock().unwrap().push((member, event.data.clone()));
                });
        }
        return;
    }
    let Some(member) = studio.queue.first().copied() else {
        return;
    };
    // Read for this member by [`subject`], which saw the same queue and the same picture finished.
    let Some(Subject {
        who: (tag, appearance, gender),
        original,
        looks: (file, mut look),
        ..
    }) = subject.filter(|s| s.member == member)
    else {
        return;
    };
    studio.queue.remove(0);
    if !in_scene(member) {
        // Not in the scene (yet): asked again later.
        studio.asked.remove(&member);
        return;
    }
    // `PortraitRenderer::Setup` (0x007F3E20): the target's name, and the clone's appearance type and gender, by which
    // its clips are found.
    let setup = paragon_core::gui::portrait::setup(&mut studio.counter, &tag, appearance, gender);
    let female = setup.gender == GENDER_FEMALE;
    let record = loaded.as_ref().and_then(|l| l.save.hero.portrait);
    // The appearance's original type (+0x5A), which PlaceCamera compares with the type: none kept is the type itself
    // (`SetAppearanceType` records one when it first changes the type).
    let original = original.unwrap_or(appearance);
    let mut pose = row_of(&install.0, &tag, appearance, original, record);
    if member == PAPERDOLL {
        pose.apply_moves(&paper_moves(&tree.lock()));
    }
    // The appearance's type as a humanoid's or not (`ForScript_IsHumanoid` 0x006A25A0).
    let humanoid = paragon_data::install_data::is_combat_humanoid(&install.0, appearance);
    // The figure's looks, without the weapons and the helmet, and the clip it is held in (`refresh_clone`, 0x007F4440).
    let worn = look.as_mut().map(|look| std::mem::take(&mut look.equipment));
    let clone = refresh_clone(
        worn.unwrap_or_default(),
        |item| item.slot,
        appearance,
        original,
        humanoid,
        gender,
    );
    let posed = clone.clip;
    if let Some(look) = look.as_mut() {
        look.equipment = clone.wears;
    }
    // The portrait's scene: the game's axes (Z up), far under the level, the figure at its origin turned by the
    // rotation.
    let scene = commands
        .spawn((
            Name::new(format!("portrait scene {tag}")),
            Transform::from_translation(SCENE_AT).with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
            Visibility::default(),
        ))
        .id();
    let sitter = commands
        .spawn((
            Name::new(format!("portrait figure {tag}")),
            // Turned about Z to face as PlaceCamera's SetOrientation has it (its bearing, `Vector3::ToAngle`, in
            // degrees).
            Transform::from_rotation(Quat::from_rotation_z(
                paragon_core::gui::portrait::figure_facing(pose.rotation)
                    .to_angle()
                    .to_radians(),
            )),
            Visibility::default(),
            RenderLayers::layer(LAYER),
            crate::world::level::figures::Sitter {
                file,
                look,
                cube: rig.cube.clone(),
                drawn: false,
                posed: false,
            },
            ChildOf(scene),
        ))
        .id();
    // The clip it is posed by (`refresh_clone`'s: anim_base 677 male, 678 female, the portrait expression, where the
    // appearance is its original one and a humanoid's; for the appearance as it stands, the clip behind it by the name
    // pattern if the table's row has no file).
    let clip = posed
        .and_then(|id| {
            install
                .0
                .anim_clip(setup.appearance, setup.gender, id)
                .or_else(|| Some(format!("default.{}_exp.ani", if female { "hf" } else { "hm" })))
        })
        .and_then(|file| install.0.read(&file).ok())
        .and_then(|b| Clip::parse(&b).ok());
    if posed.is_some() && clip.is_none() {
        warn!("portrait: no expression clip for {tag}: the figure keeps its bind pose");
    }
    let light = commands.spawn((stand_in_light(LAYER), Transform::default(), Rig)).id();
    let handle = gamma_target(&mut images, PORTRAIT_SIZE, PORTRAIT_SIZE);
    let [red, green, blue, alpha] = PORTRAIT_CLEAR_COLOR;
    let camera = commands
        .spawn((
            figure_camera(&handle, PORTRAIT_FOV, PORTRAIT_NEAR, PORTRAIT_FAR),
            // A render target made by `CreateRenderTarget` (0x00847330) is a plain texture (`CreateTexture2D`
            // 0x00868FB0, one level, the render-target usage 8, format index 3 = A8R8G8B8): not multisampled.
            Msaa::Off,
            Camera {
                order: -2,
                clear_color: Color::linear_rgba(red, green, blue, alpha).into(),
                ..default()
            },
            Transform::default(),
            RenderLayers::layer(LAYER),
            Rig,
        ))
        .id();
    studio.current = Some(Current {
        member,
        name: setup.name,
        camera,
        scene,
        sitter,
        pose,
        light,
        bones: HashMap::new(),
        materials: Vec::new(),
        dressed: false,
        clip,
        image: handle,
        frames: 0,
        quiet: 0,
        read: false,
    });
}

/// What a subject's figure is drawn from: its template or model, and its looks (the hero's as the scripts have them,
/// the paperdoll's own, another's as the world draws it, else its template's in what it wears).
pub(crate) fn sitter_look(
    install: &paragon_assets::Index,
    world: &paragon_core::world::World,
    member: u32,
    paper: Option<&Paperdoll>,
) -> (String, Option<paragon_assets::Look>) {
    if member == PAPERDOLL {
        return match paper.and_then(|p| p.look.clone()) {
            Some(look) => ("paperdoll".into(), Some(look)),
            None => (
                "default_player".into(),
                crate::creature::character::template_look(install, "default_player", Vec::new()),
            ),
        };
    }
    let resref = world.get(member).map_or_else(String::new, |o| o.resref.clone());
    let look = if member == world.hero() {
        crate::creature::character::hero_look(world)
    } else {
        crate::world::level::creature_spawn::creature_look(install, world, member)
    }
    .or_else(|| {
        let o = world.get(member)?;
        crate::creature::character::template_look(
            install,
            &o.resref,
            crate::creature::character::worn_items(world, member),
        )
    });
    (resref, look)
}

/// `PlaceCamera` (0x007F3130) for the studio's figure `sitter` in its scene `scene`: the head read as
/// `CCCreature::HeadTransform` (0x006A1EF0) reads it, after the clone's pose and turn are set (`RefreshClone`'s clip
/// time, then `SetOrientation` at 0x007F35CD), its transforms brought up to date ([`head_transform`]). The studio runs
/// before the frame's propagation: the sitter's nodes, drawn earlier in the frame (`draw_sitters`), and the pose
/// [`pose`] has just written are not in their `GlobalTransform`s yet. None where the scene is gone.
fn shoot(
    sitter: Entity,
    scene: Entity,
    pose: &Pose,
    rig: &PortraitRig,
    children: &Query<&Children>,
    names: &Query<&Name>,
    transforms: &TransformHelper,
) -> Option<Shot> {
    let scene = crate::transforms::world_transform(transforms, scene)?;
    let head = head_transform(sitter, children, names, transforms);
    Some(place_camera(&scene, head, pose, rig))
}

/// Where PlaceCamera (0x007F3130) puts the camera and the rig for a figure whose `head` node is at `head` (Bevy's
/// space; none for a figure with no such node), in a scene whose root is `scene` (the game's axes, the figure at its
/// origin).
struct Shot {
    camera: Transform,
    /// The rig's figure lights: place (Bevy's space), radius, colour.
    lights: [(Vec3, f32, Vec3); 3],
}

fn place_camera(scene: &GlobalTransform, head: Option<Vec3>, pose: &Pose, rig: &PortraitRig) -> Shot {
    let (_, turn, _) = scene.to_scale_rotation_translation();
    let to_scene = scene.affine().inverse();
    let head = head.map(|head| to_scene.transform_point3(head).core());
    // The camera's place and turn in the scene's frame; the camera is handed the conjugate of its turn, whose -Z it
    // looks along and whose +Y is up, as Bevy's camera.
    let place = paragon_core::gui::portrait::place_camera(pose, head);
    // The rig at (LightX, LightY, LightZ) in the scene's frame, each figure light at its own place from it.
    let lights = rig
        .lights
        .map(|(colour, radius, local)| (scene.transform_point(pose.light.glam() + local), radius, colour));
    Shot {
        camera: Transform::from_translation(scene.transform_point(place.eye.glam()))
            .with_rotation(turn * place.view.conjugate().glam()),
        lights,
    }
}

/// A copy of a figure for the book's paperdoll (gui::paperdoll.rs): its meshes, bones and materials, none of what moves
/// it (no animation player, no look-at, no script object), put 1000 m aside, shown, on the portrait layer.
pub(crate) fn copy_of(commands: &mut Commands, root: Entity, locals: &Query<&mut Transform, Without<Rig>>) -> Entity {
    let clone = commands
        .entity(root)
        .clone_and_spawn_with_opt_in(|b| {
            b.linked_cloning(true).allow::<(
                Transform,
                Visibility,
                Name,
                Mesh3d,
                bevy::mesh::skinning::SkinnedMesh,
                MeshMaterial3d<DaoCharacter>,
                MeshMaterial3d<StandardMaterial>,
                ChildOf,
                Children,
            )>();
        })
        .id();
    let at = locals.get(root).map_or(Transform::IDENTITY, |t| *t);
    commands.entity(clone).insert((
        Transform {
            translation: at.translation + Vec3::new(1000.0, 0.0, 0.0),
            ..at
        },
        Visibility::Inherited,
        RenderLayers::layer(LAYER),
    ));
    clone
}

/// The bones of the copy as a clip has them at a time (the portrait expression clip held at the row's Expression):
/// rotations sampled, translations from the creature's rest.
fn pose(
    clip: &Clip,
    time: f32,
    rest: Option<&crate::world::level::creature_spawn::ClipRest>,
    bones: &HashMap<String, Entity>,
    locals: &mut Query<&mut Transform, Without<Rig>>,
) {
    let time = time.clamp(0.0, clip.length);
    for channel in &clip.channels {
        let Some(&bone) = bones.get(&channel.node) else {
            continue;
        };
        if channel.keys.is_empty() {
            continue;
        }
        let at = channel
            .keys
            .iter()
            .position(|(t, _)| *t >= time)
            .unwrap_or(channel.keys.len() - 1);
        let (before, after) = (channel.keys[at.saturating_sub(1)], channel.keys[at]);
        let span = after.0 - before.0;
        let f = if span > 1e-6 {
            ((time - before.0) / span).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let Ok(mut local) = locals.get_mut(bone) else { continue };
        if channel.is_rotation {
            let q = |k: [f32; 4]| Quat::from_xyzw(k[0], k[1], k[2], k[3]).normalize();
            local.rotation = q(before.1).slerp(q(after.1), f);
        } else if channel.what == "translation" {
            let v = |k: [f32; 4]| Vec3::new(k[0], k[1], k[2]);
            let base = rest.and_then(|r| r.0.get(&channel.node)).copied().unwrap_or(Vec3::ZERO);
            // The figure's animation scale on the key, as on any clip it plays (`anim::bevy_clip_scaled`).
            let scale = Vec3::from_array(paragon_core::animation::character::clip_translation_scale(
                rest.map_or(Vec3::ONE, |r| r.1).to_array(),
                clip.ignore_scale,
            ));
            local.translation = base + scale * v(before.1).lerp(v(after.1), f);
        }
    }
}

/// The portrait's lights on a character material, as the engine has them (lib-agent-2, the rig el_lr_new_day2.mmh and
/// the row's LightX/Y/Z as the rig's place in the portrait scene): three static point lights in the material's three
/// slots, no ambient (the probe el_lp_outside_day has none), no sun, no lamps of the room.
pub(crate) fn light(params: &mut DaoCharacterParams, lights: &[(Vec3, f32, Vec3); 3]) {
    params.ambient = Vec4::new(0.0, 0.0, 0.0, params.ambient.w);
    params.sun_color = Vec4::ZERO;
    params.irradiance = [Vec4::ZERO; 12];
    params.light_position_reach = [Vec4::ZERO; 4];
    params.light_color = [Vec4::ZERO; 4];
    for (i, (at, radius, colour)) in lights.iter().enumerate() {
        params.light_position_reach[i] = at.extend(*radius);
        params.light_color[i] = colour.extend(1.0);
    }
    params.misc.z = lights.len() as f32;
    // No fog in the portrait's scene: `Setup` (0x007F3E20) calls no fog setter on it, so its fog list is the
    // constructor's empty one, which `ISceneInstance::GetFogParameters` (0x00539810) answers as no data.
    params.fog.y = 0.0;
    params.dynamic_light = [Vec4::ZERO; 2];
}

/// The portrait scene's rig and probe, read from the files its Setup (0x007F3E20) loads them from: `portrait_lightrig`
/// from el_lr_new_day2.mmh, whose figure lights (affect domain 1, three) light the figure, each at its place in the
/// rig's frame (colour, radius, place); `portrait_lightprobe` from el_lp_outside_day.mmh, whose reflection cube gives
/// the specular (its irradiance is zero: no ambient).
#[derive(Resource, Clone, Default)]
pub(crate) struct PortraitRig {
    pub(crate) lights: [(Vec3, f32, Vec3); 3],
    pub(crate) cube: String,
}

/// The rig read once the install is there.
pub(crate) fn read_rig(mut commands: Commands, install: Option<Res<Install>>, rig: Option<Res<PortraitRig>>) {
    let (None, Some(install)) = (rig, install) else {
        return;
    };
    let layout = |file: &str| {
        install
            .0
            .read(file)
            .and_then(|b| paragon_assets::Layout::parse(&b))
            .map_err(|e| warn!("portrait: {file}: {e}"))
            .ok()
    };
    let mut lights = [(Vec3::ZERO, 0.0, Vec3::ZERO); 3];
    if let Some(rig) = layout(&format!("{PORTRAIT_LIGHT_RIG}.mmh")) {
        for (slot, lamp) in lights.iter_mut().zip(rig.lamps.iter().filter(|l| l.affect_domain == 1)) {
            *slot = (Vec3::from_array(lamp.colour), lamp.radius, Vec3::from_array(lamp.at));
        }
    }
    let cube = layout(&format!("{PORTRAIT_LIGHT_PROBE}.mmh"))
        .and_then(|probe| probe.probes.first().map(|p| p.cube.clone()))
        .unwrap_or_default();
    info!("portrait: the rig's figure lights {lights:?}, the probe's cube {cube:?}");
    commands.insert_resource(PortraitRig { lights, cube });
}

/// Where the paperdoll's camera and its light go for a figure (paperdoll.rs, which frames it from it): the direction
/// the figure faces, which the camera stands along, and up.
pub(crate) struct Aim {
    pub(crate) direction: Vec3,
    pub(crate) up: Vec3,
    /// The portrait's lights: place (Bevy's space), radius, colour.
    pub(crate) lights: [(Vec3, f32, Vec3); 3],
}

pub(crate) fn aim(
    root: Entity,
    pose: &Pose,
    rig: &PortraitRig,
    children: &Query<&Children>,
    named: &Query<(&Name, &GlobalTransform)>,
    transforms: &Query<&GlobalTransform>,
) -> Option<Aim> {
    // A node of the figure by its name, in any case.
    let node = |name: &str| {
        children.iter_descendants(root).find_map(|d| {
            named
                .get(d)
                .ok()
                .filter(|(n, _)| n.as_str().eq_ignore_ascii_case(name))
                .map(|(_, t)| *t)
        })
    };
    let head = node("head")?;
    // The figure's axes (the game's: +z up), in the world; its front is where its eyes look (the "eyeLookAt" node is
    // before the face), else its body's +y.
    let rotation = transforms.get(root).ok()?.rotation();
    let up = rotation * Vec3::Z;
    let eyes = node("eyeLookAt").map(|t| t.translation());
    let flat = |v: Vec3| (v - up * v.dot(up)).try_normalize();
    let forward = eyes
        .and_then(|e| flat(e - head.translation()))
        .or_else(|| flat(rotation * Vec3::Y))?;
    // The figure faces as its body does: its pelvis node's own +Z (the nodes' axes are the loader's; the pelvis turns
    // with the body in an animation, which the walker's own turn does not show), else the creature's +y. (PlaceCamera
    // reads only the head node's place; the clone it turns is in the pose of its own.)
    let pelvis = node("pelvis").map(|t| t.rotation());
    let face = pelvis.and_then(|r| flat(r * Vec3::Z)).unwrap_or(forward);
    let right = face.cross(up).normalize_or_zero();
    // The engine's camera (PlaceCamera, as DAOTurnBased read it in the exe): 10 degrees of view, so three times the
    // table's distance from the head node; the clone is turned by the rotation (the camera goes round it the other way)
    // and the camera pitched; the Z and X adjusts move the camera and its aim together, in metres, up and right.
    let origin = transforms.get(root).map_or(Vec3::ZERO, GlobalTransform::translation);
    let turn = Quat::from_axis_angle(up, pose.rotation.to_radians());
    let direction = turn * Quat::from_axis_angle(right, pose.pitch.to_radians()) * face;
    Some(Aim {
        direction,
        up,
        // The scene's frame has +Y the way the clone faces and the camera sits, X to the clone's right, Z up, its
        // origin where the clone stands; the camera goes round the figure here instead of the figure round, so the
        // lights go with it.
        lights: rig.lights.map(|(colour, radius, at)| {
            let scene = pose.light.glam() + at;
            (
                origin + turn * (face * scene.y + right * scene.x + up * scene.z),
                radius,
                colour,
            )
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::SystemState;

    /// PortraitRenderer::Setup sets the scene's flag (0x007F41A4), so the figure's blended passes keep the larger
    /// alpha: a hair pass blending SRCALPHA over INVSRCALPHA blends its alpha ONE and ONE by MAX in the portrait.
    #[test]
    fn the_portrait_scene_keeps_its_alpha() {
        use crate::render::state::Draw;
        use bevy::render::render_resource::{BlendComponent, BlendFactor, BlendOperation, BlendState, CompareFunction};
        let hair = Draw {
            depth_test: true,
            depth_write: false,
            depth_compare: CompareFunction::GreaterEqual,
            cull: None,
            blend: Some(BlendState::ALPHA_BLENDING),
            color_write_mask: 15,
            depth_bias: 0,
            slope_bias: 0,
            alpha_test: None,
        };
        let blend = hair.apply_state(PORTRAIT_SCENE_KEEPS_ALPHA).blend.expect("blended");
        assert_eq!(
            blend.alpha,
            BlendComponent {
                src_factor: BlendFactor::One,
                dst_factor: BlendFactor::One,
                operation: BlendOperation::Max,
            }
        );
        assert_eq!(blend.color, BlendState::ALPHA_BLENDING.color);
    }

    /// GetPortraitMoveLeftRight (0x007FE960) returns the record's left / right move (+0x64) as stored (0x007FE975), not
    /// the value Render gives the camera, which is that move times -1.0 (0x007F49C9): a record's move framed into a
    /// camera reads back with its own sign.
    #[test]
    fn the_move_left_right_slider_reads_the_record_not_the_camera() {
        for h in [0.007, 0.0, -0.02, 65505.0] {
            let record = paragon_assets::save::SavedPortrait {
                position_h: h,
                ..Default::default()
            };
            let mut pose = Pose::DEFAULT;
            pose.x = record_camera(&record).4;
            assert_eq!(pose.x, -h, "the camera takes the move the other way");
            assert_eq!(pose.slider_value(0x35), Some(h));
        }
    }

    /// GetPortraitMoveUpDown (0x007FE980) returns the record's up / down move (+0x68) as stored (0x007FE995): no clamp,
    /// no scale, and unlike left / right no sign change, so a record's move framed into a camera reads back as it was.
    #[test]
    fn the_move_up_down_slider_reads_the_record_as_stored() {
        for v in [0.038, 0.0, -0.02, 65505.0] {
            let record = paragon_assets::save::SavedPortrait {
                position_v: v,
                ..Default::default()
            };
            let mut pose = Pose::DEFAULT;
            pose.z = record_camera(&record).3;
            assert_eq!(pose.z, v);
            assert_eq!(pose.slider_value(0x36), Some(v));
        }
    }

    /// From the record Render passes pitch +0x58, turn +0x5C, distance +0x60, up / down +0x68 and left / right +0x64
    /// times -1.0 (0x007F499E-0x007F4A14), in PlaceCamera's order.
    #[test]
    fn the_record_camera_turns_the_sideways_move_round() {
        let r = paragon_assets::save::SavedPortrait {
            pitch: 1.0,
            yaw: 2.0,
            tint: 3.0,
            expression: 4.0,
            distance: 5.0,
            position_h: 6.0,
            position_v: 7.0,
        };
        assert_eq!(record_camera(&r), (1.0, 2.0, 5.0, 7.0, -6.0));
    }

    /// Fixture: the head node's height over the sitter's feet, metres, as two nodes give it.
    const NECK: f32 = 1.5;
    const HEAD_OVER_NECK: f32 = 0.2;

    /// `PlaceCamera` (0x007F3130) frames the clone from its head as `CCCreature::HeadTransform` (0x006A1EF0) reads it,
    /// the node's transforms brought up to date: a sitter drawn this frame, nothing of it propagated, is framed from
    /// its head where it stands in the portrait's scene, not from the origin.
    #[test]
    fn a_sitter_drawn_this_frame_is_framed_from_where_its_head_stands() {
        let mut world = World::new();
        // The scene in the game's axes, as the studio turns it: the game's z up under Bevy's y up.
        let scene_at =
            Transform::from_translation(SCENE_AT).with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2));
        let scene = world.spawn(scene_at).id();
        let sitter = world.spawn((Transform::IDENTITY, ChildOf(scene))).id();
        let neck = world
            .spawn((Name::new("neck"), Transform::from_xyz(0.0, 0.0, NECK), ChildOf(sitter)))
            .id();
        let head = world
            .spawn((
                Name::new("head"),
                Transform::from_xyz(0.0, 0.0, HEAD_OVER_NECK),
                ChildOf(neck),
            ))
            .id();
        // Nothing has propagated: the head's and the scene's GlobalTransforms are still at the origin.
        assert_eq!(world.get::<GlobalTransform>(head).unwrap().translation(), Vec3::ZERO);
        assert_eq!(world.get::<GlobalTransform>(scene).unwrap().translation(), Vec3::ZERO);
        let mut state: SystemState<(Query<&Children>, Query<&Name>, TransformHelper)> = SystemState::new(&mut world);
        let (children, names, transforms) = state.get(&world).unwrap();
        let rig = PortraitRig::default();
        let shot = shoot(sitter, scene, &Pose::DEFAULT, &rig, &children, &names, &transforms).unwrap();
        // The head stands its height up the scene's z, Bevy's y.
        let head_at = SCENE_AT + Vec3::Y * (NECK + HEAD_OVER_NECK);
        let expected = place_camera(&GlobalTransform::from(scene_at), Some(head_at), &Pose::DEFAULT, &rig);
        assert!(
            shot.camera.translation.distance(expected.camera.translation) < 1e-3,
            "{:?} against {:?}",
            shot.camera.translation,
            expected.camera.translation
        );
    }
}
