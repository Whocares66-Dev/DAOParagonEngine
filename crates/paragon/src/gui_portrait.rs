//! The portraits of the game's interface (issue #19): a picture of each party member's head, which the portraits movie
//! loads as `img://<token>.dds?Width=..&Height=..` (lib-agent-2's reading, `gui3-portrait`; the camera is
//! `PortraitRenderer::PlaceCamera` as DAOTurnBased's `dev/UI.md` has it from the exe).
//!
//! The engine renders a creature into a 146 by 146 target, registers it under the name `portrait_<tag><counter>` (one
//! global counter, a new name for a new renderer) and then sets that name as the creature's `Portrait` token, so the
//! picture is there when the movie asks. A creature whose appearance has an `Override` in the portraits table (table 7:
//! a bear, a wolf, a golem) has a static texture instead (`portrait_09`) and no render.
//!
//! Here: a second camera, on a render layer that only the creature is also on, looks at the creature's `head` node
//! (the table's Tag row, else the Default row) into a 146 by 146 image, which is read back once the frame has drawn and
//! kept as a picture the movie's `img://` finds by that name. The camera: 10 degrees of view, three times the row's
//! distance from the head, turned by the row's rotation and pitch from the way the creature faces, the Z and X adjusts
//! moving camera and aim together in metres, near 0.15 and far 40. The figure is drawn in the game's own character
//! materials (the area's lighting in them replaced for the picture by a key light and an ambient of ours; the engine's
//! portrait light rig, and the table's light columns, are not reproduced). PlaceCamera reads only the head node's place
//! and turns the clone by the rotation (lib-agent-2), so the face is as the body faces. It is made again when a cutscene or a conversation ends (they turn the head), as the engine
//! does when a model is rebuilt.
//!
//! Inferred, not read: the clear (transparent), the light, which way a positive rotation turns the camera and a pitch's
//! sign. Not done: a creature with no head node (a row from the root), DAOTurnBased's per-kind framing table, and
//! which of the X and Z adjusts is which (unsettled against the game).

use crate::gui_tree::Tree;
use crate::level::{Install, Paperdoll};
use crate::material::{DaoCharacter, DaoCharacterParams};
use crate::scripting::ScriptObject;
use bevy::camera::RenderTarget;
use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy::render::gpu_readback::{ReadbackComplete, ReadbackOnce};
use bevy::render::render_resource::PipelineCache;
use bevy::render::render_resource::{TextureFormat, TextureUsages};
use bevy::render::{Render, RenderApp, RenderSystems};
use daolib_sys::Clip;
use paragon_gui::gfx::Image as Picture;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// The render layer the portrait camera sees (the creature is on it as well as layer 0).
const LAYER: usize = 1;
const SIZE: u32 = 146;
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
    /// The creature's own figure (in the scene), and the copy of it that is photographed: posed as the engine's clone is
    /// (the portrait expression clip at the row's Expression time), on the portrait layer alone, in materials of its own
    /// lit by the portrait's rig, so nothing that moves or lights the creature in the scene reaches the picture, and the
    /// picture does not change the creature.
    source: Entity,
    clone: Entity,
    pose: Pose,
    light: Entity,
    /// The copy's bones by name (lower case), once it is built.
    bones: HashMap<String, Entity>,
    /// The copy's own character materials, which the rig lights.
    materials: Vec<Handle<DaoCharacter>>,
    dressed: bool,
    /// The pose clip, and the creature's rest translations for its translation keys.
    clip: Option<Clip>,
    image: Handle<Image>,
    frames: u32,
    /// The frames in a row no pipeline has been waiting.
    quiet: u32,
    read: bool,
}

pub struct PortraitPlugin;

impl Plugin for PortraitPlugin {
    fn build(&self, app: &mut App) {
        let compiling = Compiling::default();
        app.init_resource::<Registered>()
            .init_resource::<PortraitNames>()
            .init_resource::<Studio>()
            .insert_resource(compiling.clone())
            .add_systems(Update, (ask, make));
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
    /// LightXAdjust, LightYAdjust, LightZAdjust: where the light is from the head, in the camera's right, back and up
    /// (inferred: the columns are not read in the exe; the default row is a light from the camera's side, mostly behind it).
    pub(crate) light: Vec3,
    /// The Expression column: the time, in seconds, the portrait expression clip is held at.
    pub(crate) expression: f32,
    /// The PortraitTint column: the backdrop's tint (`PortraitProperties.PortraitTint`).
    pub(crate) tint: i32,
}

/// The backdrop tint of a creature's row (the Default row's, 1, for the paperdoll: CharGenStartAppearanceScene copies it).
pub fn tint_of(install: &daolib_sys::Index, tag: &str) -> i32 {
    row_of(install, tag, 0).0.tint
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

/// The table's row for a creature: its tag's, else the default's; the override texture for its appearance.
fn row_of(install: &daolib_sys::Index, tag: &str, appearance: i32) -> (Pose, Option<String>) {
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
    // A static portrait, for the appearances that have one.
    let overridden = rows
        .iter()
        .filter(|&&r| number(r, "Appearance").is_some_and(|a| a as i32 == appearance && appearance != 0))
        .find_map(|&r| text(r, "Override").filter(|o| !o.is_empty()));
    let by_tag = rows
        .iter()
        .copied()
        .find(|&r| text(r, "Tag").is_some_and(|t| t.eq_ignore_ascii_case(tag)));
    let row = by_tag.or_else(|| {
        rows.iter()
            .copied()
            .find(|&r| text(r, "Tag").is_some_and(|t| t == "default"))
    });
    let pick = |column: &str, fallback: f32| {
        row.and_then(|r| number(r, column))
            .filter(|n| *n < 60000.0)
            .unwrap_or(fallback)
    };
    let d = Pose::DEFAULT;
    // The hero and the paperdoll are framed by the creature's own record (Render 0x007F46E0, lib-agent-2), not the table's
    // row: it starts as the Default row's values, with X given the other way (the record's H, times -1); the lights stay the
    // row's. A save keeps its own (SavegamePlayerPortrait*), which is not read yet (#20).
    let own = tag.eq_ignore_ascii_case("player") || tag.eq_ignore_ascii_case("paperdoll");
    let sign = if own { -1.0 } else { 1.0 };
    (
        Pose {
            pitch: pick("CameraPitch", d.pitch),
            rotation: pick("CameraRotation", d.rotation),
            distance: pick("CameraDistance", d.distance),
            z: pick("CameraZAdjust", d.z),
            x: sign * pick("CameraXAdjust", d.x),
            light: Vec3::new(
                pick("LightXAdjust", d.light.x),
                pick("LightYAdjust", d.light.y),
                pick("LightZAdjust", d.light.z),
            ),
            expression: pick("Expression", d.expression),
            tint: pick("PortraitTint", d.tint as f32) as i32,
        },
        overridden,
    )
}

/// The party's members that have no portrait yet are asked for, in the party's order.
fn ask(
    tree: Res<crate::gui::SharedTree>,
    install: Res<Install>,
    world: Res<crate::scripting::ScriptWorld>,
    mut studio: ResMut<Studio>,
    mut names: ResMut<PortraitNames>,
    cutscenes: Res<crate::cutscene::Cutscenes>,
    dialogue: Res<crate::dialogue::Dialogue>,
    mut busy: Local<bool>,
    objects: Query<(Entity, &ScriptObject)>,
    paper: Query<(Entity, &Paperdoll)>,
    children: Query<&Children>,
    meshes: Query<(), With<Mesh3d>>,
    mut figures: Local<HashMap<u32, (Entity, usize)>>,
) {
    // A model rebuilt (the figure made again, its meshes made again: an appearance or equipment change) is photographed
    // again, as the engine does at the end of a model rebuild.
    let subjects = objects
        .iter()
        .map(|(e, o)| (e, o.0))
        .chain(paper.iter().map(|(e, _)| (e, PAPERDOLL)));
    for (entity, object) in subjects {
        let count = children
            .iter_descendants(entity)
            .filter(|d| meshes.get(*d).is_ok())
            .count();
        if count == 0 {
            continue;
        }
        match figures.insert(object, (entity, count)) {
            Some(before) if before != (entity, count) => {
                studio.asked.remove(&object);
            }
            _ => {}
        }
    }
    // A cutscene or a conversation poses the figure (its head turned to the speaker): when it ends the pictures are made
    // again, as the engine does when a model is rebuilt.
    let now = cutscenes.playing.is_some() || dialogue.is_playing();
    if *busy && !now {
        studio.asked.clear();
    }
    *busy = now;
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
    if paper.iter().next().is_some() && tree.0.lock().unwrap().front_end == 1 {
        members.push((PAPERDOLL, "paperdoll".into()));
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
        if let (_, Some(name)) = row_of(&install.0, &tag, appearance) {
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
    layered: Query<'w, 's, &'static RenderLayers>,
    visible: Query<'w, 's, &'static bevy::camera::visibility::VisibleEntities>,
    characters: ResMut<'w, Assets<DaoCharacter>>,
    locals: Query<'w, 's, &'static mut Transform, Without<Rig>>,
    rests: Query<'w, 's, &'static crate::level::ClipRest>,
    materials: Query<'w, 's, &'static MeshMaterial3d<DaoCharacter>>,
    skins: Query<'w, 's, &'static bevy::mesh::skinning::SkinnedMesh>,
    standards: Query<'w, 's, (), With<MeshMaterial3d<StandardMaterial>>>,
}

/// The studio: one portrait at a time, a camera until the copy is drawn, then the readback.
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
    // The entity that is a subject's figure, and what it is called by, its appearance and its gender.
    let figure_of = |member: u32| -> Option<Entity> {
        if member == PAPERDOLL {
            paper.iter().next().map(|(e, _)| e)
        } else {
            objects.iter().find(|(_, o)| o.0 == member).map(|(e, _)| e)
        }
    };
    let who = |member: u32| -> (String, i32, bool) {
        if member == PAPERDOLL {
            let p = paper.iter().next().map(|(_, p)| (p.appearance, p.gender));
            ("paperdoll".into(), p.map_or(0, |p| p.0), p.is_some_and(|p| p.1 == 2))
        } else {
            let o = world.0.get(member);
            (
                o.map_or_else(String::new, |o| o.tag.clone()),
                o.map_or(0, |o| o.appearance),
                o.and_then(|o| o.state.get("gender").copied()) == Some(2),
            )
        }
    };
    let Figures {
        children,
        named,
        transforms,
        meshes,
        layered,
        visible,
        mut characters,
        mut locals,
        rests,
        materials,
        skins,
        standards,
    } = figures;
    // A figure is ready to copy when it has meshes and every one has its material (a figure just built has none yet, and
    // the render path gives them after).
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
            commands.entity(c.clone).despawn();
        }
    }
    // The one under way: the frames it needs to draw (the pipelines may still be compiling), then the readback.
    let studio = &mut *studio;
    if let Some(current) = studio.current.as_mut() {
        // A figure rebuilt meanwhile (the entity made again, its meshes made again) is copied again, the frames counted from
        // there.
        if let Some(root) = figure_of(current.member)
            && root != current.source
            && settled(root)
        {
            commands.entity(current.clone).despawn();
            current.clone = copy_of(&mut commands, root, &locals);
            current.source = root;
            current.bones.clear();
            current.materials.clear();
            current.dressed = false;
            current.frames = 0;
            current.quiet = 0;
        }
        if let Some(a) = aim(current.clone, &current.pose, &children, &named, &transforms) {
            if let Ok(mut t) = rigs.get_mut(current.camera) {
                *t = Transform::from_translation(a.target + a.direction * a.distance).looking_at(a.target, a.up);
            }
            if let Ok(mut t) = rigs.get_mut(current.light) {
                *t = Transform::from_translation(a.target + a.direction * 2.0 + a.up).looking_at(a.target, a.up);
            }
            if current.bones.is_empty() {
                current.bones = children
                    .iter_descendants(current.clone)
                    .filter_map(|d| named.get(d).ok().map(|(n, _)| (n.as_str().to_ascii_lowercase(), d)))
                    .collect();
            }
            if !current.dressed {
                current.dressed = true;
                // On the portrait layer alone, and each character material its own.
                commands.entity(current.clone).insert(RenderLayers::layer(LAYER));
                // The copy's skins name the joints of the creature, not of the copy (the cloner does not map them): by the
                // two trees' common shape, each joint's counterpart.
                let of: HashMap<Entity, Entity> = children
                    .iter_descendants(current.source)
                    .zip(children.iter_descendants(current.clone))
                    .collect();
                for d in children.iter_descendants(current.clone) {
                    if let Ok(skin) = skins.get(d) {
                        let mut skin = skin.clone();
                        for joint in &mut skin.joints {
                            if let Some(&own) = of.get(joint) {
                                *joint = own;
                            }
                        }
                        commands.entity(d).insert(skin);
                    }
                }
                for d in children.iter_descendants(current.clone) {
                    if meshes.get(d).is_err() {
                        continue;
                    }
                    let mut entity = commands.entity(d);
                    entity.insert(RenderLayers::layer(LAYER));
                    if let Ok(MeshMaterial3d(handle)) = materials.get(d)
                        && let Some(material) = characters.get(handle).cloned()
                    {
                        let own = characters.add(material);
                        entity.insert(MeshMaterial3d(own.clone()));
                        current.materials.push(own);
                    }
                }
            }
            for handle in &current.materials {
                if let Some(mut material) = characters.get_mut(handle) {
                    light(&mut material.params, &a);
                }
            }
            if let Some(clip) = &current.clip {
                let rest = rests.get(current.source).ok();
                pose(clip, current.pose.expression, rest, &current.bones, &mut locals);
            }
        }
        // Counted once the copy is dressed: its pipelines compile from then.
        if current.dressed {
            current.frames += 1;
            current.quiet = if compiling.0.load(Ordering::Relaxed) == 0 {
                current.quiet + 1
            } else {
                0
            };
        }
        let ready = current.frames >= FRAMES || (current.frames >= SETTLE && current.quiet >= QUIET);
        if ready && !current.read {
            let total = children
                .iter_descendants(current.clone)
                .filter(|d| meshes.get(*d).is_ok())
                .count();
            let on_layer = children
                .iter_descendants(current.clone)
                .filter(|d| layered.get(*d).is_ok())
                .count();
            debug!(
                "portrait: the figure has {total} meshes, {on_layer} on the layer, {} character materials lit",
                current.materials.len()
            );
            {
                let inside: HashSet<Entity> = children.iter_descendants(current.clone).collect();
                let (mut own, mut foreign) = (0, 0);
                for d in children.iter_descendants(current.clone) {
                    if let Ok(skin) = skins.get(d) {
                        for j in &skin.joints {
                            if inside.contains(j) {
                                own += 1;
                            } else {
                                foreign += 1;
                            }
                        }
                    }
                }
                debug!("portrait: the copy's skins have {own} joints in the copy and {foreign} outside it");
            }
            debug!(
                "portrait: the camera sees {} meshes",
                visible
                    .get(current.camera)
                    .map_or(0, |v| v.len(std::any::TypeId::of::<Mesh3d>()))
            );
            debug!("portrait: read after {} frames", current.frames);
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
    // Its figure: the entity of the object, its head node.
    let Some(root) = figure_of(member) else {
        // Not in the scene (yet): ask again later.
        studio.queue.remove(0);
        studio.asked.remove(&member);
        return;
    };
    let (tag, appearance, female) = who(member);
    let (pose, _) = row_of(&install.0, &tag, appearance);
    let Some(a) = aim(root, &pose, &children, &named, &transforms).filter(|_| settled(root)) else {
        // No head found, or its meshes have no materials: the figure is not built yet. The others in the queue go first
        // meanwhile, so one figure that is not built does not hold every portrait back.
        if studio.queue.len() > 1 {
            let waiting = studio.queue.remove(0);
            studio.queue.push(waiting);
        }
        return;
    };
    let Aim {
        target,
        direction,
        up,
        distance,
        ..
    } = a;
    studio.queue.remove(0);
    // The copy that is photographed, and the clip it is posed by (anim_base 677 male, 678 female, the portrait expression;
    // for the appearance as it stands, the clip behind it by the name pattern if the table's row has no file).
    let clone = copy_of(&mut commands, root, &locals);
    let clip = install
        .0
        .anim_clip(appearance, if female { 2 } else { 1 }, if female { 678 } else { 677 })
        .or_else(|| Some(format!("default.{}_exp.ani", if female { "hf" } else { "hm" })))
        .and_then(|file| install.0.read(&file).ok())
        .and_then(|b| Clip::parse(&b).ok());
    if clip.is_none() {
        warn!("portrait: no expression clip for {tag}: the copy keeps the pose it was copied in");
    }
    // A light from the camera's side, above, on the camera's layer alone.
    let light = commands
        .spawn((
            DirectionalLight {
                illuminance: 22000.0,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_translation(target + direction * 2.0 + up).looking_at(target, up),
            RenderLayers::layer(LAYER),
            Rig,
        ))
        .id();
    let mut image = Image::new_target_texture(SIZE, SIZE, TextureFormat::Rgba8UnormSrgb, None);
    image.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    let handle = images.add(image);
    let camera = commands
        .spawn((
            Camera3d::default(),
            Camera {
                order: -2,
                clear_color: Color::NONE.into(),
                ..default()
            },
            RenderTarget::Image(handle.clone().into()),
            Projection::Perspective(PerspectiveProjection {
                fov: env_f32("PARAGON_PORTRAIT_FOV", 10.0).to_radians(),
                near: 0.15,
                far: 40.0,
                ..default()
            }),
            Transform::from_translation(target + direction * distance).looking_at(target, up),
            RenderLayers::layer(LAYER),
            Rig,
        ))
        .id();
    studio.current = Some(Current {
        member,
        camera,
        source: root,
        clone,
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

/// A number from the environment, for trying the camera.
fn env_f32(name: &str, default: f32) -> f32 {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

/// A copy of a figure for the picture: its meshes, bones and materials, none of what moves it (no animation player, no
/// look-at, no script object), put 1000 m aside, shown, on the portrait layer.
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
    rest: Option<&crate::level::ClipRest>,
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
pub(crate) fn light(params: &mut DaoCharacterParams, aim: &Aim) {
    params.ambient = Vec4::new(0.0, 0.0, 0.0, params.ambient.w);
    params.sun_color = Vec4::ZERO;
    params.irradiance = [Vec4::ZERO; 12];
    params.light_position_reach = [Vec4::ZERO; 4];
    params.light_color = [Vec4::ZERO; 4];
    for (i, (at, radius, colour)) in aim.lights.iter().enumerate() {
        params.light_position_reach[i] = at.extend(*radius);
        params.light_color[i] = colour.extend(1.0);
    }
    params.misc.z = aim.lights.len() as f32;
    params.dynamic_light[1].w = 0.0;
}

/// The rig's figure lights (domain 1) in its own frame, from its place: colour, radius and place (el_lr_new_day2.mmh).
const RIG: [(Vec3, f32, Vec3); 3] = [
    (Vec3::new(1.25, 1.10, 1.00), 200.0, Vec3::new(-0.3, -2.5, 3.5)),
    (Vec3::new(0.52, 0.54, 0.84), 197.0, Vec3::new(1.8, 2.4, 1.45)),
    (Vec3::new(0.60, 0.40, 0.30), 195.0, Vec3::new(-2.2, 2.0, 0.0)),
];

/// Where the camera and its light go for a figure: the target (its head, offset), the direction from the target to the
/// camera, up, and the distance.
pub(crate) struct Aim {
    pub(crate) target: Vec3,
    pub(crate) direction: Vec3,
    pub(crate) up: Vec3,
    pub(crate) distance: f32,
    /// The portrait's lights: place (Bevy's space), radius, colour.
    pub(crate) lights: [(Vec3, f32, Vec3); 3],
}

pub(crate) fn aim(
    root: Entity,
    pose: &Pose,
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
    let turn = Quat::from_axis_angle(up, env_f32("PARAGON_PORTRAIT_ROTATION", pose.rotation).to_radians());
    let direction =
        turn * Quat::from_axis_angle(right, env_f32("PARAGON_PORTRAIT_PITCH", pose.pitch).to_radians()) * face;
    let camera_right = direction.cross(up).normalize_or_zero();
    let camera_up = camera_right.cross(direction).normalize_or_zero();
    Some(Aim {
        target: head.translation() + camera_up * env_f32("PARAGON_PORTRAIT_Z", pose.z) - camera_right * pose.x,
        direction,
        up,
        distance: env_f32("PARAGON_PORTRAIT_DISTANCE", pose.distance * 3.0),
        // The scene's frame has +Y the way the clone faces and the camera sits, X to the clone's right, Z up, its origin
        // where the clone stands; the camera goes round the figure here instead of the figure round, so the lights go with it.
        lights: RIG.map(|(colour, radius, at)| {
            let scene = pose.light + at;
            (
                origin + turn * (face * scene.y + right * scene.x + up * scene.z),
                radius,
                colour,
            )
        }),
    })
}
