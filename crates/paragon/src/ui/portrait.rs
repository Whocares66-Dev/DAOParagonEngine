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
//! 0x00747D50, so the hair a helmet hides is there), in a scene of its own: a root of the studio's, the game's axes, the
//! figure at its origin turned by the row's rotation (`SetOrientation` with (sin(-rot), cos(-rot), 0), 0x007F35CD), held in
//! the portrait expression clip at the row's Expression (anim_base 677 or 678, 0x007F4440's SetTime), nothing else moving
//! it. The camera is PlaceCamera's (0x007F3130): from the figure's `head` node, (0, 3 d, 0) turned by the pitch about X,
//! the X and Z adjusts along the camera's own right and up, looking back along the pitched line; 10 degrees of view, near
//! 0.15 and far 40. The lights are the rig's (el_lr_new_day2.mmh's three figure lights) at the row's LightX/Y/Z in the
//! scene's frame, no ambient, no sun, no fog. The hero and the paperdoll are framed by the creature's own record (Render
//! 0x007F4950-0x007F4A14): the save's SavegamePlayerPortrait* where the game was loaded from one, else the Default row's
//! as character creation copies it (0x00739D20), X given the other way; the lights are the row's. Another creature takes
//! its Tag's row, else the row of its appearance (but appearance 15), else the Default row (PlaceCamera's table forcing,
//! 0x007F3175-0x007F31D1). The picture is written as the game's shaders write it, gamma values stored as they are (the
//! game's target is 8-bit, its shaders apply no tone map; the movie reads the pixels as stored).
//!
//! The clear is transparent black (`Setup` 0x007F3E20 gives `SetClearColor` 0x004597B0 four zeros); the figure's level of detail
//! is its level 0 (`Setup` gives `CCObject::SetUnavailableLevels` 0x00695220 the mask 0xE: levels 1 to 3 released,
//! `AnimBase::SetUnavailableLevels` 0x00A5CAE0).
//!
//! The target is a plain texture of one level in format index 3 of `s_formatToD3D` (0x00B2DD70: 0x15, A8R8G8B8), made by
//! `CreateRenderTarget` (0x00847330, through `CreateTexture` 0x00846460 and `CreateTexture2D` 0x00868FB0), so it is not multisampled: the camera is `Msaa::Off`.
//! A hero's record field a save lacks is the unset marker 65505.0 (`PlaceCamera`), which the row's value replaces.
//!
//! Inferred (#169): the record of a hero whose appearance type (+0x58) differs from its original (+0x5A; compared at 0x007F3193 and 0x007F3197) is used as it is, where PlaceCamera takes the appearance's row for the paperdoll creature then.
//!
//! Not done: the light's place for a creature with no head node (the engine aims at the scene's origin; here no picture is made).

use crate::render::material::{DaoCharacter, DaoCharacterParams};
use crate::scripting::ScriptObject;
use crate::ui::tree::Tree;
use crate::world::level::{Install, Paperdoll};
use bevy::camera::RenderTarget;
use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy::render::gpu_readback::{ReadbackComplete, ReadbackOnce};
use bevy::render::render_resource::PipelineCache;
use bevy::render::render_resource::{TextureFormat, TextureUsages};
use bevy::render::view::{Msaa, Tonemapping};
use bevy::render::{Render, RenderApp, RenderSystems};
use daolib_sys::Clip;
use paragon_gui::gfx::Image as Picture;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// The render layer the portrait camera sees (the creature is on it as well as layer 0).
const LAYER: usize = 1;
const SIZE: u32 = 146;
/// The portrait's scene keeps its alpha: `Setup` sets the scene's flag (`ISceneInstance` +0x8C, 0x007F41A4), so each
/// blended pass's alpha is the larger of the pixel's and the target's (`Draw::apply_state`, 0x004FBFF0).
const KEEPS_ALPHA: bool = true;
/// The engine makes a portrait at once (CCCreature::UpdatePortrait 0x006AE2D0 calls PortraitRenderer::Render 0x007F46E0 and
/// returns), so a member is never seen without one. Here the copy is drawn by Bevy, which compiles the pipelines a new view
/// or a new material needs in the background and draws nothing with them meanwhile: the picture is read once the copy has
/// been drawn for `SETTLE` frames and no pipeline has been waiting for `QUIET` frames running (seen at Ostagar: 8 to 10
/// frames, where a fixed 200 kept a recruit's ring grey for 12 s and more, #166), and after `FRAMES` whatever the pipelines.
const SETTLE: u32 = 8;
const QUIET: u32 = 4;
const FRAMES: u32 = 200;

/// The id the paperdoll of character creation (tag "paperdoll", a creature of its own with no object in the script world)
/// has as a portrait's subject.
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
    /// The global counter of renderers made, as the engine's.
    counter: u32,
    /// Finished pictures, from the readback.
    done: Arc<Mutex<Vec<(u32, Vec<u8>)>>>,
}

/// The pipelines the render world has waiting to compile, as its last frame left them.
#[derive(Resource, Clone, Default)]
struct Compiling(Arc<AtomicUsize>);

fn count_compiling(cache: Res<PipelineCache>, compiling: Res<Compiling>) {
    compiling.0.store(cache.waiting_pipelines().count(), Ordering::Relaxed);
}

struct Current {
    member: u32,
    camera: Entity,
    /// The portrait's own scene (a root in the game's axes) and the figure in it, drawn from the creature's looks
    /// (level.rs's `Sitter`): posed as the engine's clone is (the portrait expression clip at the row's Expression), on the
    /// portrait layer alone, in materials of its own lit by the portrait's rig, so nothing that moves or lights the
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

/// The scripts' calls into a movie (`Interface::movie_calls`, the `InvokeCallbackMessage`s `DisplayPortraitMessage` sends,
/// 0x00662050) given to the movies' players through the interface tree's `invokes`; the GUI system takes them and the movie
/// they name runs them (the GUI system's InvokeCallback handler; gui.rs runs the tree's `invokes`).
fn script_messages(mut world: ResMut<crate::scripting::ScriptWorld>, tree: Res<crate::ui::gui::SharedTree>) {
    if world.0.interface.movie_calls.is_empty() {
        return;
    }
    let calls = std::mem::take(&mut world.0.interface.movie_calls);
    tree.0.lock().unwrap().invokes.extend(calls);
}

pub struct PortraitPlugin;

impl Plugin for PortraitPlugin {
    fn build(&self, app: &mut App) {
        let compiling = Compiling::default();
        app.init_resource::<Registered>()
            .init_resource::<PortraitNames>()
            .init_resource::<Studio>()
            .insert_resource(compiling.clone())
            .insert_resource(super::PortraitsPlayed)
            .add_systems(Update, (read_rig, ask, make).chain())
            .add_systems(Update, script_messages);
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app
                .insert_resource(compiling)
                .add_systems(Render, count_compiling.in_set(RenderSystems::Cleanup));
        }
    }
}

/// A portraits-table row's camera: pitch, rotation (degrees), distance (metres), up and sideways offsets.
pub(crate) struct Pose {
    pub(crate) pitch: f32,
    pub(crate) rotation: f32,
    pub(crate) distance: f32,
    pub(crate) z: f32,
    pub(crate) x: f32,
    /// LightXAdjust, LightYAdjust, LightZAdjust: where the lights' rig and the probe stand in the scene's frame (`PlaceCamera`
    /// gives both nodes, +0x10 and +0x14, the position of its last three parameters whatever the camera does).
    pub(crate) light: Vec3,
    /// The Expression column: the time, in seconds, the portrait expression clip is held at.
    pub(crate) expression: f32,
    /// The PortraitTint column: the backdrop's tint (`PortraitProperties.PortraitTint`).
    pub(crate) tint: i32,
}

/// The backdrop tint of a creature's row (the Default row's, 1, for the paperdoll: CharGenStartAppearanceScene copies it;
/// 1 for the hero, 0x007F3740).
pub fn tint_of(install: &daolib_sys::Index, tag: &str) -> i32 {
    row_of(install, tag, 0, None).0.tint
}

impl Pose {
    pub(crate) const DEFAULT: Pose = Pose {
        pitch: -7.5,
        rotation: 23.5,
        distance: 0.675,
        z: 0.038,
        x: 0.007,
        light: Vec3::new(-5.0, 80.0, 5.0),
        expression: 0.0,
        tint: 1,
    };
}

/// The portrait renderer's row index before any tag matches, and where its tag search starts: `PortraitRenderer` +0xD48
/// is set to 1 by the constructor (0x007F3D80) and `ReadPortraitRow` (0x007F3740) counts from `EDI = 1` (0x007F3780).
const RENDERER_START_INDEX: usize = 1;

/// The row index Render's static-portrait search starts at: `MOV EBP, 0x1` (0x007F47A7), so row 0 is never examined.
const OVERRIDE_START_INDEX: usize = 1;

/// A creature's static portrait, the override check of `PortraitRenderer::Render` (0x007F46E0, 0x007F4775-0x007F4803): the
/// first of the table's rows from index 1 (`EBP = 1`, 0x007F47A7) whose Appearance is the creature's appearance type (+0x58,
/// 0x007F47D4) gives its Override (0x007F47FC), and a non-empty one is the portrait (0x007F47FE). The search stops at that
/// row whatever its Override, and no appearance type is left out.
pub(crate) fn static_portrait<R: Copy>(
    rows: &[R],
    appearance_of: impl Fn(R) -> Option<i32>,
    override_of: impl Fn(R) -> Option<String>,
    appearance: i32,
) -> Option<String> {
    rows.iter()
        .skip(OVERRIDE_START_INDEX)
        .copied()
        .find(|&r| appearance_of(r) == Some(appearance))
        .and_then(override_of)
        .filter(|o| !o.is_empty())
}

/// The portrait expression clip of a male figure: anim_base 677 (`MOV EBP, 0x2A5`, 0x007F48D3).
pub(crate) const EXPRESSION_CLIP_MALE: i32 = 0x2A5;
/// The portrait expression clip of a female figure (gender 2): anim_base 678 (`MOV EBP, 0x2A6`, 0x007F48E1).
pub(crate) const EXPRESSION_CLIP_FEMALE: i32 = 0x2A6;
/// The gender byte that takes the female clip (`CMP AL, 0x2`, 0x007F48DD).
pub(crate) const GENDER_FEMALE: i32 = 2;

/// The expression clip Render (0x007F46E0) poses a figure of `gender` by (0x007F48D3-0x007F48E1): the female one for gender 2,
/// the male one for any other.
pub(crate) fn expression_clip(gender: i32) -> i32 {
    if gender == GENDER_FEMALE {
        EXPRESSION_CLIP_FEMALE
    } else {
        EXPRESSION_CLIP_MALE
    }
}

/// Whether Render (0x007F46E0) frames a creature of `tag` by its own record: the paperdoll's (`g_TagPaperdoll` 0x00C3907C,
/// 0x007F494F) and the hero's (`g_TagPlayer` 0x00C39060, 0x007F4969); any other is framed by its row (every parameter the
/// unset marker, 0x007F4977).
pub(crate) fn framed_by_record(tag: &str) -> bool {
    tag.eq_ignore_ascii_case("player") || tag.eq_ignore_ascii_case("paperdoll")
}

/// The camera Render (0x007F46E0) gives PlaceCamera from a creature's record (0x007F499E-0x007F4A14): (pitch +0x58, turn
/// +0x5C, distance +0x60, up / down +0x68, left / right +0x64 times -1.0, the double at 0x00AF0E48).
pub(crate) fn record_camera(r: &daolib_sys::save::SavedPortrait) -> (f32, f32, f32, f32, f32) {
    (r.pitch, r.yaw, r.distance, r.position_v, -r.position_h)
}

/// The table's row for a creature: its tag's, else its appearance's (but for appearance 15), else the default's, as
/// PlaceCamera forces it (0x007F3175-0x007F31D1); the override texture for its appearance. The hero and the paperdoll take
/// their camera from `record` (the save's), else the Default row's as character creation copies it, and the row's lights.
fn row_of(
    install: &daolib_sys::Index,
    tag: &str,
    appearance: i32,
    record: Option<daolib_sys::save::SavedPortrait>,
) -> (Pose, Option<String>) {
    const TABLE: i32 = 7;
    let rows = install.worksheet_rows(TABLE).unwrap_or_default();
    let text = |row: i32, column: &str| {
        install
            .worksheet_cell(TABLE, row, column)
            .ok()
            .and_then(|c| c.text().map(str::to_owned))
    };
    let number = |row: i32, column: &str| {
        install
            .worksheet_cell(TABLE, row, column)
            .ok()
            .and_then(|c| c.number())
            .map(|n| n as f32)
    };
    let overridden = static_portrait(
        &rows,
        |r| number(r, "Appearance").map(|a| a as i32),
        |r| text(r, "Override"),
        appearance,
    );
    // The renderer's row (+0xD48), found when it is made (0x007F3740, from PortraitRenderer's constructor 0x007F3D80):
    // the first row whose Tag is the creature's, else row 1, the Default row; the hero's (tag `player`, the global
    // 0x00C39060 0x00AD3570 makes from 0x00AECCB0) is never looked up, so it keeps the Default row whatever the table
    // has (Darkspawn Chronicles' portraits_drk has a `player` row, PortraitTint 20, #210).
    let hero = tag.eq_ignore_ascii_case("player");
    // The search starts at row index 1 and never reads row 0 (0x007F3780: EDI = 1; the loop ends below the row count).
    let by_tag = (!hero)
        .then(|| {
            rows.iter()
                .skip(RENDERER_START_INDEX)
                .copied()
                // 0x007F3780: the search's index starts at 1, so row 0 is never examined.
                .skip(1)
                .find(|&r| text(r, "Tag").is_some_and(|t| t.eq_ignore_ascii_case(tag)))
        })
        .flatten();
    let own = framed_by_record(tag);
    let by_appearance = || {
        (!own && appearance != 0 && appearance != 15)
            .then(|| {
                rows.iter()
                    .copied()
                    .find(|&r| number(r, "Appearance").is_some_and(|a| a as i32 == appearance))
            })
            .flatten()
    };
    let default = || {
        rows.iter()
            .copied()
            .find(|&r| text(r, "Tag").is_some_and(|t| t == "default"))
    };
    let row = by_tag.or_else(by_appearance).or_else(default);
    let first = default();
    let pick = |column: &str, fallback: f32| {
        row.and_then(|r| number(r, column))
            .filter(|n| *n < 60000.0)
            .unwrap_or(fallback)
    };
    // The renderer's own row (`ReadPortraitRow` 0x007F3740): a tag match or else row 1, never the appearance's; the
    // tint and the expression come from it, and the hero keeps tint 1 and expression 0.0 with no read (0x007F379B).
    // Its row index is +0xD48, which the constructor sets to 1 (0x007F3D80) and only a tag match changes (0x007F37F0).
    let own_row = by_tag.or_else(|| rows.get(RENDERER_START_INDEX).copied());
    let renderer = |column: &str, fallback: f32| {
        own_row
            .and_then(|r| number(r, column))
            .filter(|n| *n < 60000.0)
            .unwrap_or(fallback)
    };
    let d = Pose::DEFAULT;
    let from_default = |column: &str, fallback: f32| {
        first
            .and_then(|r| number(r, column))
            .filter(|n| *n < 60000.0)
            .unwrap_or(fallback)
    };
    // The hero and the paperdoll: the record's camera, X given the other way (Render pushes the record's H times -1.0, the
    // double at 0x00AF0E48).
    let (pitch, rotation, distance, z, x) = match (own, record) {
        (true, Some(r)) => record_camera(&r),
        (true, None) => (
            from_default("CameraPitch", d.pitch),
            from_default("CameraRotation", d.rotation),
            from_default("CameraDistance", d.distance),
            from_default("CameraZAdjust", d.z),
            -from_default("CameraXAdjust", d.x),
        ),
        (false, _) => (
            pick("CameraPitch", d.pitch),
            pick("CameraRotation", d.rotation),
            pick("CameraDistance", d.distance),
            pick("CameraZAdjust", d.z),
            pick("CameraXAdjust", d.x),
        ),
    };
    (
        Pose {
            pitch,
            rotation,
            distance,
            z,
            x,
            light: Vec3::new(
                pick("LightXAdjust", d.light.x),
                pick("LightYAdjust", d.light.y),
                pick("LightZAdjust", d.light.z),
            ),
            expression: if hero {
                d.expression
            } else {
                renderer("Expression", d.expression)
            },
            // The record's PortraitTint (+0x6C), set by 0x007F3740 from the renderer's row, but 1 for the hero, whose row is not read.
            tint: if hero {
                d.tint
            } else {
                renderer("PortraitTint", d.tint as f32) as i32
            },
        },
        overridden,
    )
}

/// The paper creature's portrait settings the appearance page's portrait sliders have moved (0x32 to 0x39): the values the
/// movie wrote, as `GUIPaperdoll::SetPortrait*` store them in the creature's +0x598 record (LookUpDown 0x007FF310, TurnLeftRight
/// 0x007FF350, CameraDistance 0x007FF390, MoveLeftRight 0x007FF3D0, MoveUpDown 0x007FF410, Background 0x007FF450, Expression
/// 0x007FF4E0), each ending in `CCCreature::RenderPortrait`. The Background setter also writes the party hero's own
/// record (0x007FF450): [`background_set`].
pub(crate) fn paper_moves(tree: &Tree) -> Vec<(u8, f32)> {
    crate::ui::appearance::moved(&tree.appearance.sliders, &tree.written)
        .into_iter()
        .filter(|(id, _)| (0x32..=0x39).contains(id))
        .collect()
}

/// The Background slider's id, as `CharGenStartAppearanceScene` adds it to the screen (`PUSH 0x38`, 0x0073A438).
const BACKGROUND_SLIDER: u8 = 0x38;

/// The message a set of the Background slider sends the main thread, with the value: there
/// `GUIPaperdoll::SetPortraitBackground` (0x007FF450) puts it in the party hero's record
/// (`paragon_core::chargen::set_portrait_background`), the paper creature's being the slider's own value ([`apply_moves`]).
pub(crate) const BACKGROUND_SET: &str = "GUICharGen.PortraitBackground";

/// The value the movie sets at `path` where that is the Background slider's (`GUICharGen.AppearanceSliders.<n>.Value` of
/// the slider 0x38): what its setter, `GUIPaperdoll::SetPortraitBackground` (0x007FF450), is called with, at each set and
/// not only a changed one.
pub(crate) fn background_set(tree: &Tree, path: &str, value: &str) -> Option<f32> {
    let at: usize = path
        .strip_prefix("GUICharGen.AppearanceSliders.")?
        .strip_suffix(".Value")?
        .parse()
        .ok()?;
    (tree.appearance.sliders.get(at)?.id == BACKGROUND_SLIDER)
        .then(|| value.parse().ok())
        .flatten()
}

/// Of the paper moves, those whose setters end in `CCCreature::RenderPortrait` (0x0069ED50), so the paper creature's
/// portrait is made again when they change: every portrait slider's but the Background's, whose setter
/// (`SetPortraitBackground` 0x007FF450) calls no render.
pub(crate) fn rendering_moves(mut moves: Vec<(u8, f32)>) -> Vec<(u8, f32)> {
    moves.retain(|(id, _)| *id != BACKGROUND_SLIDER);
    moves
}

/// The backdrop a party member's portrait shows (`PortraitProperties.PortraitTint`, its record's +0x6C): what
/// `SetPortraitBackground` (0x007FF450) wrote the hero's record, else its row's ([`tint_of`], `ReadPortraitRow` 0x007F3740).
pub(crate) fn member_tint(background: Option<f32>, row: impl FnOnce() -> i32) -> i32 {
    background.map_or_else(row, |b| b.round() as i32)
}

/// The record's fields the sliders write, as the setters and getters have them (0x007FE900 to 0x007FE9C0): the pitch (Look Up /
/// Down, +0x58), the turn (+0x5C), the camera's distance (+0x60), the move left / right (+0x64, which Render gives the camera
/// the other way: `x`), the move up / down (+0x68, `z`), the backdrop (+0x6C, `PortraitTint`) and the expression (+0x7C).
pub(crate) fn apply_moves(pose: &mut Pose, moves: &[(u8, f32)]) {
    for &(id, v) in moves {
        match id {
            0x32 => pose.pitch = v,
            0x33 => pose.rotation = v,
            0x34 => pose.distance = v,
            0x35 => pose.x = -v,
            0x36 => pose.z = v,
            0x38 => pose.tint = v.round() as i32,
            0x39 => pose.expression = v,
            _ => {}
        }
    }
}

/// The camera the paper creature begins with: the Default row's, which CharGenStartAppearanceScene (0x00739D20) copies into its
/// +0x598 record (0x00739FDB to 0x0073A042), and so the portrait sliders' first values (their getters, 0x007FE900 to 0x007FE9C0,
/// read the record).
pub(crate) fn paper_default(install: &daolib_sys::Index) -> Pose {
    row_of(install, "paperdoll", 0, None).0
}

/// A portrait slider's value as the record holds it, the inverse of [`apply_moves`]: the getters 0x007FE900 (pitch), 0x007FE920
/// (turn), 0x007FE940 (distance), 0x007FE960 (left / right), 0x007FE980 (up / down), 0x007FE9A0 (background), 0x007FE9C0
/// (expression).
pub(crate) fn slider_value(pose: &Pose, id: u8) -> Option<f32> {
    Some(match id {
        0x32 => pose.pitch,
        0x33 => pose.rotation,
        0x34 => pose.distance,
        0x35 => -pose.x,
        0x36 => pose.z,
        0x38 => pose.tint as f32,
        0x39 => pose.expression,
        _ => return None,
    })
}

/// The party's members that have no portrait yet are asked for, in the party's order.
fn ask(
    tree: Res<crate::ui::gui::SharedTree>,
    install: Res<Install>,
    world: Res<crate::scripting::ScriptWorld>,
    mut studio: ResMut<Studio>,
    mut names: ResMut<PortraitNames>,
    objects: Query<(Entity, &ScriptObject)>,
    paper: Query<(Entity, &Paperdoll)>,
    models: crate::creature::figure::Figured<&crate::creature::model_lod::ModelLods>,
    children: Query<&Children>,
    meshes: Query<(), With<Mesh3d>>,
    mut figures: Local<HashMap<u32, (Entity, Option<Entity>, usize)>>,
    mut last_moves: Local<Vec<(u8, f32)>>,
    stage: Option<ResMut<crate::ui::stage::Stage>>,
) {
    // A model rebuilt (the figure made again, its meshes made again: an appearance or equipment change, a new area's
    // figure) is photographed again, as the engine's model rebuild (0x006BDC70) ends in Render(1, 1, 1) where the creature
    // has a renderer (0x006BE2A0-0x006BE2C0; DAOLib dev/GUI.md, "Triggers"). The model is known by its own meshes
    // (ModelLods, made with it): what else hangs under the creature (an effect's meshes, an arrow stuck in it, a weapon's
    // trail) comes and goes without a rebuild. Nothing else re-renders a portrait: no timer, and not a cutscene's or a
    // conversation's end (the picture is of the renderer's own clone, which neither poses).
    let subjects = objects
        .iter()
        .map(|(e, o)| (e, o.0))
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
        let tree: std::sync::MutexGuard<Tree> = tree.0.lock().unwrap();
        let mut subjects: Vec<(u32, String)> = tree.members.iter().map(|m| (m.id, m.tag.clone())).collect();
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
    let paper_up = paper.iter().next().is_some() && tree.0.lock().unwrap().front_end == 1;
    if paper_up {
        members.push((PAPERDOLL, "paperdoll".into()));
    }
    // `Paperdoll.UpdatePortrait` (0x007BC6C0): the paper creature's portrait is rendered again, where there is one.
    if let Some(mut stage) = stage
        && stage.reportrait
        && paragon_core::chargen::handle_message_update_portrait_message(&mut stage.reportrait, paper_up)
    {
        studio.asked.remove(&PAPERDOLL);
    }
    // A portrait slider moved: the paper creature's portrait is rendered again (each SetPortrait* ends in
    // CCCreature::RenderPortrait; the Background's does not, 0x007FF450).
    let moves = rendering_moves(paper_moves(&tree.0.lock().unwrap()));
    if *last_moves != moves {
        *last_moves = moves;
        studio.asked.remove(&PAPERDOLL);
    }
    for (id, tag) in members {
        if studio.asked.contains(&id) {
            continue;
        }
        studio.asked.insert(id);
        let appearance = paper
            .iter()
            .find(|_| id == PAPERDOLL)
            .map_or_else(|| world.0.get(id).map_or(0, |o| o.appearance), |(_, p)| p.appearance);
        // A static portrait needs no render.
        if let (_, Some(name)) = row_of(&install.0, &tag, appearance, None) {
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
    named: Query<'w, 's, (&'static Name, &'static GlobalTransform)>,
    transforms: Query<'w, 's, &'static GlobalTransform>,
    meshes: Query<'w, 's, (), With<Mesh3d>>,
    characters: ResMut<'w, Assets<DaoCharacter>>,
    locals: Query<'w, 's, &'static mut Transform, Without<Rig>>,
    rests: Query<'w, 's, &'static crate::world::level::ClipRest>,
    materials: Query<'w, 's, &'static MeshMaterial3d<DaoCharacter>>,
    standards: Query<'w, 's, (), With<MeshMaterial3d<StandardMaterial>>>,
    loaded: Option<Res<'w, crate::save::savegame::LoadedGame>>,
    rig: Option<Res<'w, PortraitRig>>,
    tree: Res<'w, crate::ui::gui::SharedTree>,
}

/// The studio: one portrait at a time, a camera until the figure is drawn, then the readback.
#[allow(clippy::too_many_arguments)]
fn make(
    mut commands: Commands,
    mut studio: ResMut<Studio>,
    mut images: ResMut<Assets<Image>>,
    install: Res<Install>,
    world: Res<crate::scripting::ScriptWorld>,
    registered: Res<Registered>,
    mut names: ResMut<PortraitNames>,
    objects: Query<(Entity, &ScriptObject)>,
    paper: Query<(Entity, &Paperdoll)>,
    figures: Figures,
    mut rigs: Query<&mut Transform, With<Rig>>,
    compiling: Res<Compiling>,
) {
    // Whether a subject has a figure in the scene (one not drawn yet, or not in the area, has no portrait yet), and what
    // it is called by, its appearance and its gender.
    let in_scene = |member: u32| -> bool {
        if member == PAPERDOLL {
            paper.iter().next().is_some()
        } else {
            objects.iter().any(|(_, o)| o.0 == member)
        }
    };
    let who = |member: u32| -> (String, i32, i32) {
        if member == PAPERDOLL {
            let p = paper.iter().next().map(|(_, p)| (p.appearance, p.gender));
            ("paperdoll".into(), p.map_or(0, |p| p.0), p.map_or(0, |p| p.1))
        } else {
            let o = world.0.get(member);
            (
                o.map_or_else(String::new, |o| o.tag.clone()),
                o.map_or(0, |o| o.appearance),
                o.and_then(|o| o.state.get("gender").copied()).unwrap_or(0),
            )
        }
    };
    let Figures {
        children,
        named,
        transforms,
        meshes,
        mut characters,
        mut locals,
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
    // A figure is drawn when it has meshes and every one has its material (the render path gives them after).
    let settled = |root: Entity| {
        let all: Vec<Entity> = children
            .iter_descendants(root)
            .filter(|d| meshes.get(*d).is_ok())
            .collect();
        !all.is_empty()
            && all
                .iter()
                .all(|d| materials.get(*d).is_ok() || standards.get(*d).is_ok())
    };
    // A finished picture: registered under a new name, which is the token.
    let finished: Vec<(u32, Vec<u8>)> = std::mem::take(&mut *studio.done.lock().unwrap());
    for (member, padded) in finished {
        // The rows are padded to the GPU's alignment (256 bytes): cut to the picture's.
        let stride = padded.len() / SIZE as usize;
        let rgba: Vec<u8> = padded
            .chunks(stride.max(1))
            .flat_map(|row| row[..(SIZE as usize * 4).min(row.len())].iter().copied())
            .collect();
        let tag = who(member).0.to_ascii_lowercase();
        let name = format!("portrait_{tag}{}", studio.counter);
        studio.counter += 1;
        registered.0.lock().unwrap().insert(
            name.clone(),
            Picture {
                width: SIZE,
                height: SIZE,
                rgba,
            },
        );
        info!("portrait: {name} made");
        // PARAGON_PORTRAIT_DUMP=<folder>: each picture as a PNG, for a look.
        if let (Some(dir), Some(picture)) = (
            std::env::var_os("PARAGON_PORTRAIT_DUMP"),
            registered.0.lock().unwrap().get(&name),
        ) {
            let _ = std::fs::write(std::path::Path::new(&dir).join(format!("{name}.png")), picture.png());
        }
        names.0.insert(member, name);
        if let Some(c) = studio.current.take() {
            commands.entity(c.camera).despawn();
            commands.entity(c.light).despawn();
            commands.entity(c.scene).despawn();
        }
    }
    // The one under way: the figure drawn and dressed, the frames it needs to draw (the pipelines may still be
    // compiling), then the readback.
    let studio = &mut *studio;
    if let Some(current) = studio.current.as_mut() {
        if !current.dressed && settled(current.sitter) {
            current.dressed = true;
            current.bones = children
                .iter_descendants(current.sitter)
                .filter_map(|d| named.get(d).ok().map(|(n, _)| (n.as_str().to_ascii_lowercase(), d)))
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
                    material.state = material.state.apply_state(KEEPS_ALPHA);
                    let own = characters.add(material);
                    entity.insert(MeshMaterial3d(own.clone()));
                    current.materials.push(own);
                }
            }
        }
        if current.dressed {
            if let Some(clip) = &current.clip {
                let rest = rests.get(current.sitter).ok();
                pose(clip, current.pose.expression, rest, &current.bones, &mut locals);
            }
            let head = children.iter_descendants(current.sitter).find_map(|d| {
                named
                    .get(d)
                    .ok()
                    .filter(|(n, _)| n.as_str().eq_ignore_ascii_case("head"))
                    .map(|(_, t)| t.translation())
            });
            if let (Some(head), Ok(scene)) = (head, transforms.get(current.scene)) {
                let shot = place_camera(scene, head, &current.pose, rig);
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
            current.quiet = if compiling.0.load(Ordering::Relaxed) == 0 {
                current.quiet + 1
            } else {
                0
            };
        }
        let ready = current.frames >= FRAMES || (current.frames >= SETTLE && current.quiet >= QUIET);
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
    studio.queue.remove(0);
    if !in_scene(member) {
        // Not in the scene (yet): asked again later.
        studio.asked.remove(&member);
        return;
    }
    let (tag, appearance, gender) = who(member);
    let female = gender == GENDER_FEMALE;
    let record = loaded.as_ref().and_then(|l| l.save.hero.portrait);
    let (mut pose, _) = row_of(&install.0, &tag, appearance, record);
    if member == PAPERDOLL {
        apply_moves(&mut pose, &paper_moves(&tree.0.lock().unwrap()));
    }
    // The figure's looks, without the weapons and the helmet (0x007F4440: the appearance's slots 3, 4 and 5, which the
    // inventory's MAIN, OFFHAND, RANGEDAMMO and HEAD fill).
    let (file, look) = sitter_look(&install.0, &world.0, member, paper.iter().next().map(|(_, p)| p));
    let look = look.map(|mut look| {
        look.equipment.retain(|item| !matches!(item.slot, 0 | 1 | 2 | 5));
        look
    });
    // The portrait's scene: the game's axes (Z up), far under the level, the figure at its origin turned by the rotation.
    let scene = commands
        .spawn((
            Name::new(format!("portrait scene {tag}")),
            Transform::from_translation(Vec3::new(0.0, -2000.0, 0.0))
                .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
            Visibility::default(),
        ))
        .id();
    let sitter = commands
        .spawn((
            Name::new(format!("portrait figure {tag}")),
            Transform::from_rotation(Quat::from_rotation_z(pose.rotation.to_radians())),
            Visibility::default(),
            RenderLayers::layer(LAYER),
            crate::world::level::Sitter {
                file,
                look,
                cube: rig.cube.clone(),
                drawn: false,
            },
            ChildOf(scene),
        ))
        .id();
    // The clip it is posed by (anim_base 677 male, 678 female, the portrait expression; for the appearance as it stands,
    // the clip behind it by the name pattern if the table's row has no file).
    let clip = install
        .0
        .anim_clip(appearance, gender, expression_clip(gender))
        .or_else(|| Some(format!("default.{}_exp.ani", if female { "hf" } else { "hm" })))
        .and_then(|file| install.0.read(&file).ok())
        .and_then(|b| Clip::parse(&b).ok());
    if clip.is_none() {
        warn!("portrait: no expression clip for {tag}: the figure keeps its bind pose");
    }
    // For the materials Bevy lights (the stand-ins): a light from the camera, on the camera's layer alone.
    let light = commands
        .spawn((
            DirectionalLight {
                illuminance: 22000.0,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::default(),
            RenderLayers::layer(LAYER),
            Rig,
        ))
        .id();
    // The game's shaders write gamma values, stored as they are: an 8-bit target that is not sRGB, and no tone map.
    let mut image = Image::new_target_texture(SIZE, SIZE, TextureFormat::Rgba8Unorm, None);
    image.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    let handle = images.add(image);
    let camera = commands
        .spawn((
            Camera3d::default(),
            // A render target made by `CreateRenderTarget` (0x00847330) is a plain texture (`CreateTexture2D` 0x00868FB0, one level,
            // the render-target usage 8, format index 3 = A8R8G8B8): not multisampled.
            Msaa::Off,
            Camera {
                order: -2,
                clear_color: Color::NONE.into(),
                ..default()
            },
            RenderTarget::Image(handle.clone().into()),
            Tonemapping::None,
            bevy::render::view::DebandDither::Disabled,
            Projection::Perspective(PerspectiveProjection {
                fov: 10f32.to_radians(),
                near: 0.15,
                far: 40.0,
                ..default()
            }),
            Transform::default(),
            RenderLayers::layer(LAYER),
            Rig,
        ))
        .id();
    studio.current = Some(Current {
        member,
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

/// What a subject's figure is drawn from: its template or model, and its looks (the hero's as the scripts have them, the
/// paperdoll's own, another's as the world draws it, else its template's in what it wears).
fn sitter_look(
    install: &daolib_sys::Index,
    world: &paragon_core::World,
    member: u32,
    paper: Option<&Paperdoll>,
) -> (String, Option<daolib_sys::Look>) {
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
        crate::world::level::creature_look(install, world, member)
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

/// Where PlaceCamera (0x007F3130) puts the camera and the rig for a figure whose `head` node is at `head` (Bevy's space),
/// in a scene whose root is `scene` (the game's axes, the figure at its origin).
struct Shot {
    camera: Transform,
    /// The rig's figure lights: place (Bevy's space), radius, colour.
    lights: [(Vec3, f32, Vec3); 3],
}

fn place_camera(scene: &GlobalTransform, head: Vec3, pose: &Pose, rig: &PortraitRig) -> Shot {
    let (_, turn, _) = scene.to_scale_rotation_translation();
    let to_scene = scene.affine().inverse();
    let head = to_scene.transform_point3(head);
    // D = (distance + 0) * 30 / 10; R = Qx(pitch) (0, D, 0); the camera looks along -R, its axes those of
    // Qz(heading(-R)) Qx(-pitch) (0x004EE200: Qz(a1) Qx(a2) Qy(a3), degrees); the adjusts along its right (X) and up (Z).
    let back = Quat::from_rotation_x(pose.pitch.to_radians()) * Vec3::new(0.0, 3.0 * pose.distance, 0.0);
    let look = -back;
    let heading = (-look.x).atan2(look.y);
    let axes = Quat::from_rotation_z(heading) * Quat::from_rotation_x(-pose.pitch.to_radians());
    let (right, up) = (axes * Vec3::X, axes * Vec3::Z);
    let eye = head + back + right * pose.x + up * pose.z;
    let at = scene.transform_point(eye);
    // The rig at (LightX, LightY, LightZ) in the scene's frame, each figure light at its own place from it.
    let lights = rig
        .lights
        .map(|(colour, radius, local)| (scene.transform_point(pose.light + local), radius, colour));
    Shot {
        camera: Transform::from_translation(at).looking_to(turn * look, turn * up),
        lights,
    }
}

/// A copy of a figure for the book's paperdoll (gui_paperdoll.rs): its meshes, bones and materials, none of what moves it
/// (no animation player, no look-at, no script object), put 1000 m aside, shown, on the portrait layer.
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
    rest: Option<&crate::world::level::ClipRest>,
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
            local.translation = base + v(before.1).lerp(v(after.1), f);
        }
    }
}

/// The portrait's lights on a character material, as the engine has them (lib-agent-2, the rig el_lr_new_day2.mmh and the
/// row's LightX/Y/Z as the rig's place in the portrait scene): three static point lights in the material's three slots, no
/// ambient (the probe el_lp_outside_day has none), no sun, no lamps of the room.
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
    // No fog in the portrait's scene: `Setup` (0x007F3E20) calls no fog setter on it, so its fog list is the constructor's empty one,
    // which `ISceneInstance::GetFogParameters` (0x00539810) answers as no data.
    params.fog.y = 0.0;
    params.dynamic_light = [Vec4::ZERO; 2];
}

/// The portrait scene's rig and probe, read from the files its Setup (0x007F3E20) loads them from: `portrait_lightrig`
/// from el_lr_new_day2.mmh, whose figure lights (affect domain 1, three) light the figure, each at its place in the
/// rig's frame (colour, radius, place); `portrait_lightprobe` from el_lp_outside_day.mmh, whose reflection cube gives the
/// specular (its irradiance is zero: no ambient).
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
            .and_then(|b| daolib_sys::Layout::parse(&b))
            .map_err(|e| warn!("portrait: {file}: {e}"))
            .ok()
    };
    let mut lights = [(Vec3::ZERO, 0.0, Vec3::ZERO); 3];
    if let Some(rig) = layout("el_lr_new_day2.mmh") {
        for (slot, lamp) in lights.iter_mut().zip(rig.lamps.iter().filter(|l| l.affect_domain == 1)) {
            *slot = (Vec3::from_array(lamp.colour), lamp.radius, Vec3::from_array(lamp.at));
        }
    }
    let cube = layout("el_lp_outside_day.mmh")
        .and_then(|probe| probe.probes.first().map(|p| p.cube.clone()))
        .unwrap_or_default();
    info!("portrait: the rig's figure lights {lights:?}, the probe's cube {cube:?}");
    commands.insert_resource(PortraitRig { lights, cube });
}

/// Where the paperdoll's camera and its light go for a figure (paperdoll.rs, which frames it from it): the direction the figure
/// faces, which the camera stands along, and up.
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
    let head = children.iter_descendants(root).find_map(|d| {
        named
            .get(d)
            .ok()
            .filter(|(n, _)| n.as_str().eq_ignore_ascii_case("head"))
            .map(|(_, t)| *t)
    })?;
    // The figure's axes (the game's: +z up), in the world; its front is where its eyes look (the "eyeLookAt" node is
    // before the face), else its body's +y.
    let rotation = transforms.get(root).ok()?.rotation();
    let up = rotation * Vec3::Z;
    let eyes = children.iter_descendants(root).find_map(|d| {
        named
            .get(d)
            .ok()
            .filter(|(n, _)| n.as_str().eq_ignore_ascii_case("eyeLookAt"))
            .map(|(_, t)| t.translation())
    });
    let flat = |v: Vec3| (v - up * v.dot(up)).try_normalize();
    let forward = eyes
        .and_then(|e| flat(e - head.translation()))
        .or_else(|| flat(rotation * Vec3::Y))?;
    // The figure faces as its body does: its pelvis node's own +Z (the nodes' axes are the loader's; the pelvis turns with
    // the body in an animation, which the walker's own turn does not show), else the creature's +y. (PlaceCamera reads
    // only the head node's place; the clone it turns is in the pose of its own.)
    let pelvis = children.iter_descendants(root).find_map(|d| {
        named
            .get(d)
            .ok()
            .filter(|(n, _)| n.as_str().eq_ignore_ascii_case("pelvis"))
            .map(|(_, t)| t.rotation())
    });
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
        // The scene's frame has +Y the way the clone faces and the camera sits, X to the clone's right, Z up, its origin
        // where the clone stands; the camera goes round the figure here instead of the figure round, so the lights go with it.
        lights: rig.lights.map(|(colour, radius, at)| {
            let scene = pose.light + at;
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

    /// PortraitRenderer::Setup sets the scene's flag (0x007F41A4), so the figure's blended passes keep the larger alpha:
    /// a hair pass blending SRCALPHA over INVSRCALPHA blends its alpha ONE and ONE by MAX in the portrait.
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
        let blend = hair.apply_state(KEEPS_ALPHA).blend.expect("blended");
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

    /// The appearance page's portrait sliders write the paper creature's portrait settings (SetPortrait*, 0x007FF310 to
    /// 0x007FF4E0): a slider moved changes its own field of the camera and no other, and the sideways one reaches the camera
    /// the other way (Render, 0x007F46E0).
    #[test]
    fn a_portrait_slider_moves_its_own_field() {
        let before = Pose::DEFAULT;
        let mut pose = Pose::DEFAULT;
        apply_moves(&mut pose, &[(0x34, 0.7), (0x35, 0.01), (0x38, 4.0)]);
        assert_eq!(pose.distance, 0.7);
        assert_eq!(pose.x, -0.01);
        assert_eq!(pose.tint, 4);
        for id in [0x32, 0x33, 0x34, 0x35, 0x36, 0x38, 0x39] {
            assert!(slider_value(&pose, id).is_some());
        }
        assert_eq!(
            slider_value(&pose, 0x35),
            Some(0.01),
            "a slider reads back what it was given"
        );
        assert_eq!(
            (pose.pitch, pose.rotation, pose.z, pose.expression),
            (before.pitch, before.rotation, before.z, before.expression)
        );
        // A head slider's id is not a portrait one.
        let mut pose = Pose::DEFAULT;
        apply_moves(&mut pose, &[(0x22, 3.0), (0x37, 3.0)]);
        assert_eq!(pose.distance, before.distance);
    }

    /// GetPortraitLookUpDown (0x007FE900) returns the record's pitch (+0x58) as stored: no conversion, no clamp, no sign
    /// change (0x007FE915).
    #[test]
    fn the_look_up_down_slider_reads_the_pitch_as_stored() {
        for pitch in [-7.5, 0.0, 12.25, -400.0, 65505.0] {
            let mut pose = Pose::DEFAULT;
            pose.pitch = pitch;
            assert_eq!(slider_value(&pose, 0x32), Some(pitch));
        }
    }

    /// The Look Up / Down getter (0x007FE900) reads the +0x58 that its setter (0x007FF310) writes: a value moved in reads
    /// back unchanged, and moving any other portrait slider leaves it as it was.
    #[test]
    fn the_look_up_down_slider_reads_back_what_its_setter_wrote() {
        let mut pose = Pose::DEFAULT;
        apply_moves(&mut pose, &[(0x32, 3.5)]);
        assert_eq!(slider_value(&pose, 0x32), Some(3.5));
        apply_moves(
            &mut pose,
            &[
                (0x33, 9.0),
                (0x34, 1.0),
                (0x35, 2.0),
                (0x36, 4.0),
                (0x38, 5.0),
                (0x39, 6.0),
            ],
        );
        assert_eq!(slider_value(&pose, 0x32), Some(3.5));
        assert_eq!(pose.pitch, 3.5);
    }

    /// SetPortraitLookUpDown (0x007FF310) stores the value it is given as the record's pitch (+0x58) as it is (FLD at
    /// 0x007FF328, FSTP at 0x007FF330): no rounding, no clamp, no scale, no sign change.
    #[test]
    fn the_look_up_down_setter_stores_the_value_as_given() {
        for v in [-7.25, 0.0, 0.333, 12.5, -400.0, 65505.0] {
            let mut pose = Pose::DEFAULT;
            apply_moves(&mut pose, &[(0x32, v)]);
            assert_eq!(pose.pitch, v);
        }
    }

    /// SetPortraitLookUpDown (0x007FF310) writes the pitch and nothing else of the record (its one store, 0x007FF330).
    #[test]
    fn the_look_up_down_setter_writes_only_the_pitch() {
        let before = Pose::DEFAULT;
        let mut pose = Pose::DEFAULT;
        apply_moves(&mut pose, &[(0x32, before.pitch + 11.0)]);
        assert_eq!(pose.pitch, before.pitch + 11.0);
        assert_eq!(
            (
                pose.rotation,
                pose.distance,
                pose.x,
                pose.z,
                pose.tint,
                pose.expression,
                pose.light
            ),
            (
                before.rotation,
                before.distance,
                before.x,
                before.z,
                before.tint,
                before.expression,
                before.light
            )
        );
    }

    /// SetPortraitLookUpDown (0x007FF310) ends in CCCreature::RenderPortrait (0x007FF33A): the paper creature's portrait is
    /// made again whenever the movie moves the slider. The moves the portrait is made again for are the paper moves; the
    /// slider moved shows in them with its new value, and moved again it shows the next one.
    #[test]
    fn moving_the_look_up_down_slider_has_the_portrait_made_again() {
        let mut tree = Tree::default();
        tree.appearance.sliders = vec![crate::ui::appearance::Slider {
            id: 0x32,
            name: String::new(),
            group: 0,
            value: 1.0,
            stored: 1.0,
            min: -10.0,
            max: 10.0,
            integral: false,
        }];
        assert!(paper_moves(&tree).is_empty(), "not moved: nothing to render again");
        tree.written
            .insert("GUICharGen.AppearanceSliders.0.Value".into(), "2.5".into());
        let first = paper_moves(&tree);
        assert_eq!(first, vec![(0x32, 2.5)]);
        tree.written
            .insert("GUICharGen.AppearanceSliders.0.Value".into(), "-3".into());
        let second = paper_moves(&tree);
        assert_ne!(first, second, "a new value is a new render");
        let mut pose = Pose::DEFAULT;
        apply_moves(&mut pose, &second);
        assert_eq!(pose.pitch, -3.0);
    }

    /// GetPortraitTurnLeftRight (0x007FE920) returns the record's turn (+0x5C) as stored: no conversion, no wrap, no clamp,
    /// no sign change (0x007FE935).
    #[test]
    fn the_turn_left_right_slider_reads_the_turn_as_stored() {
        for turn in [23.5, 0.0, -90.0, 370.0, 65505.0] {
            let mut pose = Pose::DEFAULT;
            pose.rotation = turn;
            assert_eq!(slider_value(&pose, 0x33), Some(turn));
        }
    }

    /// The Turn Left / Right getter (0x007FE920) reads the +0x5C that its setter (0x007FF350) writes: a turn moved in reads
    /// back unchanged, and moving any other portrait slider leaves it as it was.
    #[test]
    fn the_turn_left_right_slider_reads_back_what_its_setter_wrote() {
        let mut pose = Pose::DEFAULT;
        apply_moves(&mut pose, &[(0x33, 45.0)]);
        assert_eq!(slider_value(&pose, 0x33), Some(45.0));
        apply_moves(
            &mut pose,
            &[
                (0x32, 9.0),
                (0x34, 1.0),
                (0x35, 2.0),
                (0x36, 4.0),
                (0x38, 5.0),
                (0x39, 6.0),
            ],
        );
        assert_eq!(slider_value(&pose, 0x33), Some(45.0));
        assert_eq!(pose.rotation, 45.0);
    }

    /// SetPortraitTurnLeftRight (0x007FF350) stores the value it is given as the record's turn (+0x5C) as it is (FLD at
    /// 0x007FF368, FSTP at 0x007FF370): no rounding, no wrap, no clamp, no scale, no sign change.
    #[test]
    fn the_turn_left_right_setter_stores_the_value_as_given() {
        for v in [-90.0, 0.0, 0.333, 359.5, 720.25, -1000.0, 65505.0] {
            let mut pose = Pose::DEFAULT;
            apply_moves(&mut pose, &[(0x33, v)]);
            assert_eq!(pose.rotation, v);
        }
    }

    /// SetPortraitTurnLeftRight (0x007FF350) writes the turn and nothing else of the record (its one store, 0x007FF370).
    #[test]
    fn the_turn_left_right_setter_writes_only_the_turn() {
        let before = Pose::DEFAULT;
        let mut pose = Pose::DEFAULT;
        apply_moves(&mut pose, &[(0x33, before.rotation + 30.0)]);
        assert_eq!(pose.rotation, before.rotation + 30.0);
        assert_eq!(
            (
                pose.pitch,
                pose.distance,
                pose.x,
                pose.z,
                pose.tint,
                pose.expression,
                pose.light
            ),
            (
                before.pitch,
                before.distance,
                before.x,
                before.z,
                before.tint,
                before.expression,
                before.light
            )
        );
    }

    /// SetPortraitTurnLeftRight (0x007FF350) ends in CCCreature::RenderPortrait (0x007FF37A): the paper creature's portrait
    /// is made again whenever the movie moves the slider. The moves the portrait is made again for are the paper moves; the
    /// slider moved shows in them with its new value, and moved again it shows the next one.
    #[test]
    fn moving_the_turn_left_right_slider_has_the_portrait_made_again() {
        let mut tree = Tree::default();
        tree.appearance.sliders = vec![crate::ui::appearance::Slider {
            id: 0x33,
            name: String::new(),
            group: 0,
            value: 0.0,
            stored: 0.0,
            min: -180.0,
            max: 180.0,
            integral: false,
        }];
        assert!(paper_moves(&tree).is_empty(), "not moved: nothing to render again");
        tree.written
            .insert("GUICharGen.AppearanceSliders.0.Value".into(), "30".into());
        let first = paper_moves(&tree);
        assert_eq!(first, vec![(0x33, 30.0)]);
        tree.written
            .insert("GUICharGen.AppearanceSliders.0.Value".into(), "-45.5".into());
        let second = paper_moves(&tree);
        assert_ne!(first, second, "a new value is a new render");
        let mut pose = Pose::DEFAULT;
        apply_moves(&mut pose, &second);
        assert_eq!(pose.rotation, -45.5);
    }

    /// GetPortraitCameraDistance (0x007FE940) returns the record's distance (+0x60) as stored: no clamp, no sign change, not
    /// PlaceCamera's scaled distance (0x007FE955).
    #[test]
    fn the_camera_distance_slider_reads_the_distance_as_stored() {
        for distance in [0.675, 0.0, -1.5, 30.0, 65505.0] {
            let mut pose = Pose::DEFAULT;
            pose.distance = distance;
            assert_eq!(slider_value(&pose, 0x34), Some(distance));
        }
    }

    /// The Camera Distance getter (0x007FE940) reads the +0x60 that its setter (0x007FF390) writes: a distance moved in
    /// reads back unchanged, and moving any other portrait slider leaves it as it was.
    #[test]
    fn the_camera_distance_slider_reads_back_what_its_setter_wrote() {
        let mut pose = Pose::DEFAULT;
        apply_moves(&mut pose, &[(0x34, 1.25)]);
        assert_eq!(slider_value(&pose, 0x34), Some(1.25));
        apply_moves(
            &mut pose,
            &[
                (0x32, 9.0),
                (0x33, 1.0),
                (0x35, 2.0),
                (0x36, 4.0),
                (0x38, 5.0),
                (0x39, 6.0),
            ],
        );
        assert_eq!(slider_value(&pose, 0x34), Some(1.25));
        assert_eq!(pose.distance, 1.25);
    }

    /// SetPortraitCameraDistance (0x007FF390) stores the value it is given as the record's distance (+0x60) as it is (FLD
    /// at 0x007FF3A8, FSTP at 0x007FF3B0): no rounding, no clamp, no scale, no sign change.
    #[test]
    fn the_camera_distance_setter_stores_the_value_as_given() {
        for v in [-0.5, 0.0, 0.333, 1.75, 40.0, 65505.0] {
            let mut pose = Pose::DEFAULT;
            apply_moves(&mut pose, &[(0x34, v)]);
            assert_eq!(pose.distance, v);
        }
    }

    /// SetPortraitCameraDistance (0x007FF390) writes the distance and nothing else of the record (its one store,
    /// 0x007FF3B0).
    #[test]
    fn the_camera_distance_setter_writes_only_the_distance() {
        let before = Pose::DEFAULT;
        let mut pose = Pose::DEFAULT;
        apply_moves(&mut pose, &[(0x34, before.distance + 2.0)]);
        assert_eq!(pose.distance, before.distance + 2.0);
        assert_eq!(
            (
                pose.pitch,
                pose.rotation,
                pose.x,
                pose.z,
                pose.tint,
                pose.expression,
                pose.light
            ),
            (
                before.pitch,
                before.rotation,
                before.x,
                before.z,
                before.tint,
                before.expression,
                before.light
            )
        );
    }

    /// SetPortraitCameraDistance (0x007FF390) ends in CCCreature::RenderPortrait (0x007FF3BA): the paper creature's portrait
    /// is made again whenever the movie moves the slider. The moves the portrait is made again for are the paper moves; the
    /// slider moved shows in them with its new value, and moved again it shows the next one.
    #[test]
    fn moving_the_camera_distance_slider_has_the_portrait_made_again() {
        let mut tree = Tree::default();
        tree.appearance.sliders = vec![crate::ui::appearance::Slider {
            id: 0x34,
            name: String::new(),
            group: 0,
            value: 1.0,
            stored: 1.0,
            min: 0.0,
            max: 5.0,
            integral: false,
        }];
        assert!(paper_moves(&tree).is_empty(), "not moved: nothing to render again");
        tree.written
            .insert("GUICharGen.AppearanceSliders.0.Value".into(), "1.5".into());
        let first = paper_moves(&tree);
        assert_eq!(first, vec![(0x34, 1.5)]);
        tree.written
            .insert("GUICharGen.AppearanceSliders.0.Value".into(), "2.25".into());
        let second = paper_moves(&tree);
        assert_ne!(first, second, "a new value is a new render");
        let mut pose = Pose::DEFAULT;
        apply_moves(&mut pose, &second);
        assert_eq!(pose.distance, 2.25);
    }

    /// GetPortraitMoveLeftRight (0x007FE960) returns the record's left / right move (+0x64) as stored (0x007FE975), not the
    /// value Render gives the camera, which is that move times -1.0 (0x007F49C9): a record's move framed into a camera reads
    /// back with its own sign.
    #[test]
    fn the_move_left_right_slider_reads_the_record_not_the_camera() {
        for h in [0.007, 0.0, -0.02, 65505.0] {
            let record = daolib_sys::save::SavedPortrait {
                position_h: h,
                ..Default::default()
            };
            let mut pose = Pose::DEFAULT;
            pose.x = record_camera(&record).4;
            assert_eq!(pose.x, -h, "the camera takes the move the other way");
            assert_eq!(slider_value(&pose, 0x35), Some(h));
        }
    }

    /// The Move Left / Right getter (0x007FE960) reads the +0x64 that its setter (0x007FF3D0) writes: a value moved in reads
    /// back unchanged with its sign, and moving any other portrait slider leaves it as it was.
    #[test]
    fn the_move_left_right_slider_reads_back_what_its_setter_wrote() {
        let mut pose = Pose::DEFAULT;
        apply_moves(&mut pose, &[(0x35, -0.03)]);
        assert_eq!(slider_value(&pose, 0x35), Some(-0.03));
        apply_moves(
            &mut pose,
            &[
                (0x32, 9.0),
                (0x33, 1.0),
                (0x34, 2.0),
                (0x36, 4.0),
                (0x38, 5.0),
                (0x39, 6.0),
            ],
        );
        assert_eq!(slider_value(&pose, 0x35), Some(-0.03));
    }

    /// SetPortraitMoveLeftRight (0x007FF3D0) stores the value it is given as the record's left / right move (+0x64) as it is
    /// (FLD at 0x007FF3E8, FSTP at 0x007FF3F0): no rounding, no clamp, no scale, no sign change. The camera takes that move
    /// the other way (Render, 0x007F49C9), so `x` holds it negated.
    #[test]
    fn the_move_left_right_setter_stores_the_value_as_given() {
        for v in [-0.036, -0.001, 0.0, 0.0123, 0.036, 65505.0] {
            let mut pose = Pose::DEFAULT;
            apply_moves(&mut pose, &[(0x35, v)]);
            assert_eq!(slider_value(&pose, 0x35), Some(v));
            assert_eq!(pose.x, -v);
        }
    }

    /// SetPortraitMoveLeftRight (0x007FF3D0) writes the left / right move and nothing else of the record (its one store,
    /// 0x007FF3F0).
    #[test]
    fn the_move_left_right_setter_writes_only_the_left_right_move() {
        let before = Pose::DEFAULT;
        let mut pose = Pose::DEFAULT;
        apply_moves(&mut pose, &[(0x35, -before.x + 0.02)]);
        assert_eq!(slider_value(&pose, 0x35), Some(-before.x + 0.02));
        assert_eq!(
            (
                pose.pitch,
                pose.rotation,
                pose.distance,
                pose.z,
                pose.tint,
                pose.expression,
                pose.light
            ),
            (
                before.pitch,
                before.rotation,
                before.distance,
                before.z,
                before.tint,
                before.expression,
                before.light
            )
        );
    }

    /// SetPortraitMoveLeftRight (0x007FF3D0) ends in CCCreature::RenderPortrait (0x007FF3FA): the paper creature's portrait
    /// is made again whenever the movie moves the slider. The moves the portrait is made again for are the paper moves; the
    /// slider moved shows in them with its new value, and moved again it shows the next one.
    #[test]
    fn moving_the_move_left_right_slider_has_the_portrait_made_again() {
        let mut tree = Tree::default();
        tree.appearance.sliders = vec![crate::ui::appearance::Slider {
            id: 0x35,
            name: String::new(),
            group: 0,
            value: 0.0,
            stored: 0.0,
            min: -0.036,
            max: 0.036,
            integral: false,
        }];
        assert!(paper_moves(&tree).is_empty(), "not moved: nothing to render again");
        tree.written
            .insert("GUICharGen.AppearanceSliders.0.Value".into(), "0.01".into());
        let first = paper_moves(&tree);
        assert_eq!(first, vec![(0x35, 0.01)]);
        tree.written
            .insert("GUICharGen.AppearanceSliders.0.Value".into(), "-0.02".into());
        let second = paper_moves(&tree);
        assert_ne!(first, second, "a new value is a new render");
        assert_eq!(second, vec![(0x35, -0.02)]);
        let mut pose = Pose::DEFAULT;
        apply_moves(&mut pose, &second);
        assert_eq!(slider_value(&pose, 0x35), Some(-0.02));
    }

    /// GetPortraitMoveUpDown (0x007FE980) returns the record's up / down move (+0x68) as stored (0x007FE995): no clamp,
    /// no scale, and unlike left / right no sign change, so a record's move framed into a camera reads back as it was.
    #[test]
    fn the_move_up_down_slider_reads_the_record_as_stored() {
        for v in [0.038, 0.0, -0.02, 65505.0] {
            let record = daolib_sys::save::SavedPortrait {
                position_v: v,
                ..Default::default()
            };
            let mut pose = Pose::DEFAULT;
            pose.z = record_camera(&record).3;
            assert_eq!(pose.z, v);
            assert_eq!(slider_value(&pose, 0x36), Some(v));
        }
    }

    /// The Move Up / Down getter (0x007FE980) reads the +0x68 that its setter writes: a value moved in reads back
    /// unchanged with its sign, and moving any other portrait slider leaves it as it was.
    #[test]
    fn the_move_up_down_slider_reads_back_what_its_setter_wrote() {
        let mut pose = Pose::DEFAULT;
        apply_moves(&mut pose, &[(0x36, -0.04)]);
        assert_eq!(slider_value(&pose, 0x36), Some(-0.04));
        apply_moves(
            &mut pose,
            &[
                (0x32, 9.0),
                (0x33, 1.0),
                (0x34, 2.0),
                (0x35, 3.0),
                (0x38, 5.0),
                (0x39, 6.0),
            ],
        );
        assert_eq!(slider_value(&pose, 0x36), Some(-0.04));
    }

    /// SetPortraitMoveUpDown (0x007FF410) stores the value it is given as the record's up / down move (+0x68) as it is (FLD
    /// at 0x007FF428, FSTP at 0x007FF430): no rounding, no clamp, no scale, and unlike left / right no sign change, so the
    /// camera's `z` holds it as given.
    #[test]
    fn the_move_up_down_setter_stores_the_value_as_given() {
        for v in [-0.038, -0.001, 0.0, 0.0123, 0.038, 65505.0] {
            let mut pose = Pose::DEFAULT;
            apply_moves(&mut pose, &[(0x36, v)]);
            assert_eq!(pose.z, v);
            assert_eq!(slider_value(&pose, 0x36), Some(v));
        }
    }

    /// SetPortraitMoveUpDown (0x007FF410) writes the up / down move and nothing else of the record (its one store,
    /// 0x007FF430).
    #[test]
    fn the_move_up_down_setter_writes_only_the_up_down_move() {
        let before = Pose::DEFAULT;
        let mut pose = Pose::DEFAULT;
        apply_moves(&mut pose, &[(0x36, before.z + 0.02)]);
        assert_eq!(pose.z, before.z + 0.02);
        assert_eq!(
            (
                pose.pitch,
                pose.rotation,
                pose.distance,
                pose.x,
                pose.tint,
                pose.expression,
                pose.light
            ),
            (
                before.pitch,
                before.rotation,
                before.distance,
                before.x,
                before.tint,
                before.expression,
                before.light
            )
        );
    }

    /// SetPortraitMoveUpDown (0x007FF410) ends in CCCreature::RenderPortrait (0x007FF43A): the paper creature's portrait is
    /// made again whenever the movie moves the slider. The moves the portrait is made again for are the paper moves; the
    /// slider moved shows in them with its new value, and moved again it shows the next one.
    #[test]
    fn moving_the_move_up_down_slider_has_the_portrait_made_again() {
        let mut tree = Tree::default();
        tree.appearance.sliders = vec![crate::ui::appearance::Slider {
            id: 0x36,
            name: String::new(),
            group: 0,
            value: 0.0,
            stored: 0.0,
            min: -0.038,
            max: 0.038,
            integral: false,
        }];
        assert!(paper_moves(&tree).is_empty(), "not moved: nothing to render again");
        tree.written
            .insert("GUICharGen.AppearanceSliders.0.Value".into(), "0.01".into());
        let first = paper_moves(&tree);
        assert_eq!(first, vec![(0x36, 0.01)]);
        tree.written
            .insert("GUICharGen.AppearanceSliders.0.Value".into(), "-0.02".into());
        let second = paper_moves(&tree);
        assert_ne!(first, second, "a new value is a new render");
        assert_eq!(second, vec![(0x36, -0.02)]);
        let mut pose = Pose::DEFAULT;
        apply_moves(&mut pose, &second);
        assert_eq!(pose.z, -0.02);
    }

    /// GetPortraitExpression (0x007FE9C0) returns the record's expression (+0x7C) as stored (0x007FE9D5): no rounding, no
    /// clamp, no scale, no sign change.
    #[test]
    fn the_expression_slider_reads_the_record_as_stored() {
        for e in [2.75, 0.0, -1.5, 65505.0] {
            let mut pose = Pose::DEFAULT;
            pose.expression = e;
            assert_eq!(slider_value(&pose, 0x39), Some(e));
        }
    }

    /// The Expression getter (0x007FE9C0) reads the +0x7C that its setter writes: a value moved in reads back unchanged, and
    /// moving any other portrait slider leaves it as it was.
    #[test]
    fn the_expression_slider_reads_back_what_its_setter_wrote() {
        let mut pose = Pose::DEFAULT;
        apply_moves(&mut pose, &[(0x39, 3.25)]);
        assert_eq!(slider_value(&pose, 0x39), Some(3.25));
        apply_moves(
            &mut pose,
            &[
                (0x32, 9.0),
                (0x33, 1.0),
                (0x34, 2.0),
                (0x35, 3.0),
                (0x36, 4.0),
                (0x38, 5.0),
            ],
        );
        assert_eq!(slider_value(&pose, 0x39), Some(3.25));
    }

    /// SetPortraitExpression (0x007FF4E0) stores the value it is given as the record's expression (+0x7C) as it is (FLD at
    /// 0x007FF4F8, FSTP at 0x007FF500): no rounding, no clamp, no scale, no sign change.
    #[test]
    fn the_expression_setter_stores_the_value_as_given() {
        for v in [-0.5, 0.0, 0.0333, 0.133_333, 2.75, 65505.0] {
            let mut pose = Pose::DEFAULT;
            apply_moves(&mut pose, &[(0x39, v)]);
            assert_eq!(pose.expression, v);
            assert_eq!(slider_value(&pose, 0x39), Some(v));
        }
    }

    /// SetPortraitExpression (0x007FF4E0) writes the expression and nothing else of the record (its one store, 0x007FF500).
    #[test]
    fn the_expression_setter_writes_only_the_expression() {
        let before = Pose::DEFAULT;
        let mut pose = Pose::DEFAULT;
        apply_moves(&mut pose, &[(0x39, before.expression + 0.1)]);
        assert_eq!(pose.expression, before.expression + 0.1);
        assert_eq!(
            (
                pose.pitch,
                pose.rotation,
                pose.distance,
                pose.x,
                pose.z,
                pose.tint,
                pose.light
            ),
            (
                before.pitch,
                before.rotation,
                before.distance,
                before.x,
                before.z,
                before.tint,
                before.light
            )
        );
    }

    /// SetPortraitExpression (0x007FF4E0) ends in CCCreature::RenderPortrait (0x007FF50A): the paper creature's portrait is
    /// made again whenever the movie moves the slider. The moves the portrait is made again for are the paper moves; the
    /// slider moved shows in them with its new value, and moved again it shows the next one.
    #[test]
    fn moving_the_expression_slider_has_the_portrait_made_again() {
        let mut tree = Tree::default();
        tree.appearance.sliders = vec![crate::ui::appearance::Slider {
            id: 0x39,
            name: String::new(),
            group: 0,
            value: 0.0,
            stored: 0.0,
            min: 0.0,
            max: 0.133_333,
            integral: false,
        }];
        assert!(paper_moves(&tree).is_empty(), "not moved: nothing to render again");
        tree.written
            .insert("GUICharGen.AppearanceSliders.0.Value".into(), "0.05".into());
        let first = paper_moves(&tree);
        assert_eq!(first, vec![(0x39, 0.05)]);
        tree.written
            .insert("GUICharGen.AppearanceSliders.0.Value".into(), "0.1".into());
        let second = paper_moves(&tree);
        assert_ne!(first, second, "a new value is a new render");
        assert_eq!(second, vec![(0x39, 0.1)]);
        let mut pose = Pose::DEFAULT;
        apply_moves(&mut pose, &second);
        assert_eq!(pose.expression, 0.1);
    }

    /// A slider of the appearance page with the id given, standing at `value`.
    fn slider(id: u8, value: f32) -> crate::ui::appearance::Slider {
        crate::ui::appearance::Slider {
            id,
            name: String::new(),
            group: 8,
            value,
            stored: value,
            min: 1.0,
            max: 20.0,
            integral: true,
        }
    }

    /// SetPortraitBackground (0x007FF450) stores the value it is given as the paper creature's backdrop (record +0x6C; FLD
    /// at 0x007FF465, the attribute's Set at 0x007FF477), which the Background slider's getter (0x007FE9A0) reads back.
    #[test]
    fn the_background_setter_stores_the_value_as_given() {
        for v in [1.0, 2.0, 7.0, 20.0] {
            let mut pose = Pose::DEFAULT;
            apply_moves(&mut pose, &[(BACKGROUND_SLIDER, v)]);
            assert_eq!(pose.tint as f32, v);
            assert_eq!(slider_value(&pose, BACKGROUND_SLIDER), Some(v));
        }
    }

    /// SetPortraitBackground (0x007FF450) writes the backdrop and nothing else of the paper creature's record (its one
    /// store on it, 0x007FF477).
    #[test]
    fn the_background_setter_writes_only_the_backdrop() {
        let before = Pose::DEFAULT;
        let mut pose = Pose::DEFAULT;
        apply_moves(&mut pose, &[(BACKGROUND_SLIDER, 9.0)]);
        assert_eq!(pose.tint, 9);
        assert_eq!(
            (
                pose.pitch,
                pose.rotation,
                pose.distance,
                pose.x,
                pose.z,
                pose.expression,
                pose.light
            ),
            (
                before.pitch,
                before.rotation,
                before.distance,
                before.x,
                before.z,
                before.expression,
                before.light
            )
        );
    }

    /// SetPortraitBackground (0x007FF450) calls no CCCreature::RenderPortrait (0x0069ED50), unlike the six other portrait
    /// setters: the Background slider moved alone asks for no new picture, and moved with another only that other does.
    #[test]
    fn moving_the_background_slider_alone_does_not_render_the_portrait_again() {
        let mut tree = Tree::default();
        tree.appearance.sliders = vec![slider(BACKGROUND_SLIDER, 1.0), slider(0x39, 0.0)];
        tree.written
            .insert("GUICharGen.AppearanceSliders.0.Value".into(), "5".into());
        assert_eq!(
            paper_moves(&tree),
            vec![(BACKGROUND_SLIDER, 5.0)],
            "the backdrop is still a paper move"
        );
        assert!(rendering_moves(paper_moves(&tree)).is_empty());
        let before = rendering_moves(paper_moves(&tree));
        tree.written
            .insert("GUICharGen.AppearanceSliders.0.Value".into(), "6".into());
        assert_eq!(
            rendering_moves(paper_moves(&tree)),
            before,
            "another backdrop: still no render"
        );
        tree.written
            .insert("GUICharGen.AppearanceSliders.1.Value".into(), "0.1".into());
        assert_eq!(rendering_moves(paper_moves(&tree)), vec![(0x39, 0.1)]);
    }

    /// The Background slider's setter (0x007FF450) runs at each set of that slider's value, with the value set, and for no
    /// other slider or path: the slider is the one added with id 0x38 (0x0073A438), wherever it stands in the list.
    #[test]
    fn a_set_of_the_background_slider_is_its_setters_call() {
        let mut tree = Tree::default();
        tree.appearance.sliders = vec![slider(0x39, 0.0), slider(BACKGROUND_SLIDER, 1.0)];
        assert_eq!(
            background_set(&tree, "GUICharGen.AppearanceSliders.1.Value", "4"),
            Some(4.0)
        );
        assert_eq!(
            background_set(&tree, "GUICharGen.AppearanceSliders.1.Value", "1"),
            Some(1.0),
            "a set of the value it stands at is a call too"
        );
        assert_eq!(background_set(&tree, "GUICharGen.AppearanceSliders.0.Value", "4"), None);
        assert_eq!(background_set(&tree, "GUICharGen.AppearanceSliders.2.Value", "4"), None);
        assert_eq!(background_set(&tree, "GUICharGen.AppearanceSliders.1.Min", "4"), None);
        assert_eq!(background_set(&tree, "GUI.TooltipText", "4"), None);
    }

    /// The hero's portrait shows the backdrop SetPortraitBackground (0x007FF450) wrote its record (0x007FF4D5) in place of
    /// its row's; a creature whose record the setter never wrote shows its row's (ReadPortraitRow 0x007F3740).
    #[test]
    fn a_written_backdrop_is_the_one_the_portrait_shows() {
        assert_eq!(member_tint(Some(12.0), || 1), 12);
        assert_eq!(member_tint(Some(1.0), || 17), 1);
        assert_eq!(member_tint(None, || 17), 17);
    }

    /// A table of rows (appearance, override), each row its own index.
    fn table(
        rows: &[(Option<i32>, &str)],
    ) -> (
        Vec<usize>,
        impl Fn(usize) -> Option<i32>,
        impl Fn(usize) -> Option<String>,
    ) {
        let appearances: Vec<Option<i32>> = rows.iter().map(|r| r.0).collect();
        let overrides: Vec<String> = rows.iter().map(|r| r.1.to_owned()).collect();
        (
            (0..rows.len()).collect(),
            move |r| appearances[r],
            move |r| Some(overrides[r].clone()),
        )
    }

    /// Render (0x007F46E0) searches the portraits table from row index 1 (0x007F47A7): row 0 is never examined, even when its
    /// Appearance is the creature's.
    #[test]
    fn the_static_portrait_search_never_reads_row_0() {
        let (rows, app, over) = table(&[(Some(30), "portrait_bear"), (None, ""), (Some(31), "portrait_wolf")]);
        assert_eq!(static_portrait(&rows, &app, &over, 30), None);
        assert_eq!(
            static_portrait(&rows, &app, &over, 31).as_deref(),
            Some("portrait_wolf")
        );
        // A table of one row has nothing from index 1 on (`CMP EBX, EBP`, `JLE`, 0x007F47AC).
        let (rows, app, over) = table(&[(Some(30), "portrait_bear")]);
        assert_eq!(static_portrait(&rows, &app, &over, 30), None);
    }

    /// Render stops at the first row whose Appearance matches (0x007F47DF), and reads only that row's Override: a later
    /// matching row with an Override is not reached when the first match's is empty.
    #[test]
    fn the_first_matching_row_settles_the_static_portrait() {
        let (rows, app, over) = table(&[(None, ""), (Some(30), "first"), (Some(30), "second")]);
        assert_eq!(static_portrait(&rows, &app, &over, 30).as_deref(), Some("first"));
        let (rows, app, over) = table(&[(None, ""), (Some(30), ""), (Some(30), "second")]);
        assert_eq!(static_portrait(&rows, &app, &over, 30), None);
    }

    /// A non-empty Override is the creature's portrait and nothing is rendered (0x007F47FE-0x007F4847).
    #[test]
    fn a_non_empty_override_is_the_portrait() {
        let (rows, app, over) = table(&[(None, ""), (Some(12), "portrait_09")]);
        assert_eq!(static_portrait(&rows, &app, &over, 12).as_deref(), Some("portrait_09"));
    }

    /// No row of the appearance, or a matching row's empty Override, leaves the creature to be rendered (0x007F4803 to
    /// 0x007F485D).
    #[test]
    fn no_override_falls_through_to_the_render() {
        let (rows, app, over) = table(&[(None, ""), (Some(12), ""), (Some(13), "portrait_09")]);
        assert_eq!(static_portrait(&rows, &app, &over, 12), None);
        assert_eq!(static_portrait(&rows, &app, &over, 14), None);
        let none: Vec<usize> = Vec::new();
        assert_eq!(static_portrait(&none, &app, &over, 12), None);
    }

    /// Appearance type 0 is searched like any other (0x007F47D4-0x007F47DB compare the cell with the type alone).
    #[test]
    fn appearance_0_is_searched_like_any_other() {
        let (rows, app, over) = table(&[(None, ""), (Some(0), "portrait_00")]);
        assert_eq!(static_portrait(&rows, &app, &over, 0).as_deref(), Some("portrait_00"));
    }

    /// A row whose Appearance cell read (slot +0x48, 0x007F47C2) does not return 1 is passed over (`CMP AL, 0x1`, `JNZ`,
    /// 0x007F47C4), and the search goes on to the next row.
    #[test]
    fn a_row_with_no_appearance_never_matches() {
        let (rows, app, over) = table(&[(None, ""), (None, "portrait_x"), (Some(5), "portrait_05")]);
        assert_eq!(static_portrait(&rows, &app, &over, 5).as_deref(), Some("portrait_05"));
    }

    /// Render poses a figure by anim_base 678 for gender 2 and 677 for any other (0x007F48D3-0x007F48E1).
    #[test]
    fn the_expression_clip_follows_the_gender() {
        assert_eq!(expression_clip(GENDER_FEMALE), EXPRESSION_CLIP_FEMALE);
        assert_eq!(EXPRESSION_CLIP_FEMALE, 678);
        assert_eq!(expression_clip(1), EXPRESSION_CLIP_MALE);
        assert_eq!(EXPRESSION_CLIP_MALE, 677);
        assert_eq!(expression_clip(0), EXPRESSION_CLIP_MALE);
        assert_eq!(expression_clip(3), EXPRESSION_CLIP_MALE);
    }

    /// The paperdoll and the hero are framed by their own record (0x007F4954, 0x007F496E); every other creature by its row.
    #[test]
    fn the_paperdoll_and_the_hero_are_framed_by_their_record() {
        assert!(framed_by_record("paperdoll"));
        assert!(framed_by_record("player"));
        assert!(!framed_by_record("gen00fl_alistair"));
        assert!(!framed_by_record(""));
    }

    /// From the record Render passes pitch +0x58, turn +0x5C, distance +0x60, up / down +0x68 and left / right +0x64 times
    /// -1.0 (0x007F499E-0x007F4A14), in PlaceCamera's order.
    #[test]
    fn the_record_camera_turns_the_sideways_move_round() {
        let r = daolib_sys::save::SavedPortrait {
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
}
