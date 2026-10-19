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
//! moving camera and aim together in metres, near 0.15 and far 40. The figure is drawn in Bevy's stand-in materials
//! (the game's are not drawn for a second view of another format) under a light of its own; the engine's portrait light
//! rig is not reproduced. It is made again when a cutscene or a conversation ends (they turn the head), as the engine
//! does when a model is rebuilt.
//!
//! Inferred, not read: the clear (transparent), the light, which way a positive rotation turns the camera and a pitch's
//! sign. Not done: a creature with no head node (a row from the root), the table's light columns, DAOTurnBased's
//! per-kind framing table, and the hero's own head, which the loader's morphs build a quarter turned from its body (the
//! picture of the hero shows it in profile).

use crate::gui_tree::Tree;
use crate::level::Install;
use crate::render_path::PathMaterials;
use crate::scripting::ScriptObject;
use bevy::camera::RenderTarget;
use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy::render::gpu_readback::{ReadbackComplete, ReadbackOnce};
use bevy::render::render_resource::{TextureFormat, TextureUsages};
use paragon_gui::gfx::Image as Picture;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

/// The render layer the portrait camera sees (the creature is on it as well as layer 0).
const LAYER: usize = 1;
const SIZE: u32 = 146;
/// The frames a portrait camera is left to draw before it is read: Bevy compiles the pipelines for a new view in the
/// background and draws nothing meanwhile (a render target of another format is a new view), which takes seconds.
const FRAMES: u32 = 200;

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

struct Current {
    member: u32,
    camera: Entity,
    /// The figure and its visibility before (a conversation hides the hero while its camera frames the speaker), shown
    /// while it is drawn.
    figure: Entity,
    pose: Pose,
    light: Entity,
    swapped: Vec<(Entity, PathMaterials)>,
    shown: Visibility,
    image: Handle<Image>,
    frames: u32,
    read: bool,
}

pub struct PortraitPlugin;

impl Plugin for PortraitPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Registered>()
            .init_resource::<PortraitNames>()
            .init_resource::<Studio>()
            .add_systems(Update, (ask, make));
    }
}

/// A portraits-table row's camera: pitch, rotation (degrees), distance (metres), up and sideways offsets.
struct Pose {
    pitch: f32,
    rotation: f32,
    distance: f32,
    z: f32,
    x: f32,
}

impl Pose {
    const DEFAULT: Pose = Pose {
        pitch: -7.5,
        rotation: 23.5,
        distance: 0.675,
        z: 0.038,
        x: 0.007,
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
    (
        Pose {
            pitch: pick("CameraPitch", d.pitch),
            rotation: pick("CameraRotation", d.rotation),
            distance: pick("CameraDistance", d.distance),
            z: pick("CameraZAdjust", d.z),
            x: pick("CameraXAdjust", d.x),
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
) {
    // A cutscene or a conversation poses the figure (its head turned to the speaker): when it ends the pictures are made
    // again, as the engine does when a model is rebuilt.
    let now = cutscenes.playing.is_some() || dialogue.is_playing();
    if *busy && !now {
        studio.asked.clear();
    }
    *busy = now;
    let members: Vec<(u32, String)> = {
        let tree: std::sync::MutexGuard<Tree> = tree.0.lock().unwrap();
        tree.members.iter().map(|m| (m.id, m.tag.clone())).collect()
    };
    for (id, tag) in members {
        if studio.asked.contains(&id) {
            continue;
        }
        studio.asked.insert(id);
        let appearance = world.0.get(id).map_or(0, |o| o.appearance);
        // A static portrait needs no render.
        if let (_, Some(name)) = row_of(&install.0, &tag, appearance) {
            names.0.insert(id, name.to_ascii_lowercase());
        } else {
            studio.queue.push(id);
        }
    }
}

/// The portrait camera and its light, which follow the figure's head.
#[derive(Component)]
struct Rig;

/// What the studio reads of the figures and the camera (a system takes sixteen parameters).
#[derive(bevy::ecs::system::SystemParam)]
struct Figures<'w, 's> {
    children: Query<'w, 's, &'static Children>,
    named: Query<'w, 's, (&'static Name, &'static GlobalTransform)>,
    transforms: Query<'w, 's, &'static GlobalTransform>,
    meshes: Query<'w, 's, (), With<Mesh3d>>,
    path_materials: Query<'w, 's, &'static PathMaterials>,
    layered: Query<'w, 's, &'static RenderLayers>,
    visible: Query<'w, 's, &'static bevy::camera::visibility::VisibleEntities>,
}

/// The studio: one portrait at a time, a camera for a few frames, then the readback.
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
    figures: Figures,
    mut visibilities: Query<&mut Visibility>,
    mut rigs: Query<&mut Transform, With<Rig>>,
) {
    let Figures {
        children,
        named,
        transforms,
        meshes,
        path_materials,
        layered,
        visible,
    } = figures;
    // A finished picture: registered under a new name, which is the token.
    let finished: Vec<(u32, Vec<u8>)> = std::mem::take(&mut *studio.done.lock().unwrap());
    for (member, padded) in finished {
        // The rows are padded to the GPU's alignment (256 bytes): cut to the picture's.
        let stride = padded.len() / SIZE as usize;
        let rgba: Vec<u8> = padded
            .chunks(stride.max(1))
            .flat_map(|row| row[..(SIZE as usize * 4).min(row.len())].iter().copied())
            .collect();
        let tag = world
            .0
            .get(member)
            .map_or_else(String::new, |o| o.tag.to_ascii_lowercase());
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
            if let Ok(mut v) = visibilities.get_mut(c.figure) {
                *v = c.shown;
            }
            commands.entity(c.light).despawn();
            // The figure's materials back as the render path has them (re-added, so the path puts them on).
            for (entity, materials) in c.swapped {
                if let Ok(mut entity) = commands.get_entity(entity) {
                    entity.remove::<PathMaterials>().insert(materials);
                }
            }
        }
    }
    // The one under way: the frames it needs to draw (the pipelines may still be compiling), then the readback.
    let studio = &mut *studio;
    if let Some(current) = studio.current.as_mut() {
        // A figure rebuilt meanwhile (the entity made again, its meshes made again) is followed: dressed again, the
        // camera put where its head is, the frames counted from there.
        if let Some(root) = objects.iter().find(|(_, o)| o.0 == current.member).map(|(e, _)| e)
            && root != current.figure
        {
            current.figure = root;
            current.swapped.clear();
            current.frames = 0;
            current.shown = visibilities.get(root).map_or(Visibility::Inherited, |v| *v);
        }
        if let Ok(mut v) = visibilities.get_mut(current.figure) {
            *v = Visibility::Inherited;
        }
        if let Some(a) = aim(current.figure, &current.pose, &children, &named, &transforms) {
            if let Ok(mut t) = rigs.get_mut(current.camera) {
                *t = Transform::from_translation(a.target + a.direction * a.distance).looking_at(a.target, a.up);
            }
            if let Ok(mut t) = rigs.get_mut(current.light) {
                *t = Transform::from_translation(a.target + a.direction * 2.0 + a.up).looking_at(a.target, a.up);
            }
        }
        dress(
            &mut commands,
            current.figure,
            &children,
            &meshes,
            &path_materials,
            &layered,
            &mut current.swapped,
        );
        current.frames += 1;
        if current.frames == 100 {
            let total = children
                .iter_descendants(current.figure)
                .filter(|d| meshes.get(*d).is_ok())
                .count();
            let on_layer = children
                .iter_descendants(current.figure)
                .filter(|d| layered.get(*d).is_ok())
                .count();
            debug!(
                "portrait: the figure has {total} meshes, {on_layer} on the layer, {} swapped",
                current.swapped.len()
            );
            debug!(
                "portrait: the camera sees {} meshes",
                visible
                    .get(current.camera)
                    .map_or(0, |v| v.len(std::any::TypeId::of::<Mesh3d>()))
            );
        }
        if current.frames >= FRAMES && !current.read {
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
    let Some((root, _)) = objects.iter().find(|(_, o)| o.0 == member) else {
        // Not in the scene (yet): ask again later.
        studio.queue.remove(0);
        studio.asked.remove(&member);
        return;
    };
    let tag = world.0.get(member).map_or_else(String::new, |o| o.tag.clone());
    let appearance = world.0.get(member).map_or(0, |o| o.appearance);
    let (pose, _) = row_of(&install.0, &tag, appearance);
    let Some(Aim {
        target,
        direction,
        up,
        distance,
    }) = aim(root, &pose, &children, &named, &transforms)
    else {
        // No head found: the figure is not built yet.
        return;
    };
    studio.queue.remove(0);
    // The figure is on the camera's layer too, and drawn in the stand-in (Bevy's) materials for the picture: the game's
    // own materials are not drawn for a second view of another format.
    let mut swapped = Vec::new();
    dress(
        &mut commands,
        root,
        &children,
        &meshes,
        &path_materials,
        &layered,
        &mut swapped,
    );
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
    let shown = visibilities.get(root).map_or(Visibility::Inherited, |v| *v);
    if let Ok(mut v) = visibilities.get_mut(root) {
        *v = Visibility::Inherited;
    }
    studio.current = Some(Current {
        member,
        camera,
        figure: root,
        pose,
        light,
        swapped,
        shown,
        image: handle,
        frames: 0,
        read: false,
    });
}

/// A number from the environment, for trying the camera.
fn env_f32(name: &str, default: f32) -> f32 {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

/// Puts a figure's meshes on the portrait camera's layer and, for the picture, in the stand-in materials; what has been
/// done already is left.
fn dress(
    commands: &mut Commands,
    root: Entity,
    children: &Query<&Children>,
    meshes: &Query<(), With<Mesh3d>>,
    path_materials: &Query<&PathMaterials>,
    layered: &Query<&RenderLayers>,
    swapped: &mut Vec<(Entity, PathMaterials)>,
) {
    for d in children.iter_descendants(root).chain(std::iter::once(root)) {
        if meshes.get(d).is_err() || layered.get(d).is_ok() {
            continue;
        }
        let mut entity = commands.entity(d);
        entity.insert(RenderLayers::layer(0).with(LAYER));
        if let Ok(materials) = path_materials.get(d) {
            entity
                .remove::<(
                    MeshMaterial3d<crate::material::DaoStatic>,
                    MeshMaterial3d<crate::material::DaoCharacter>,
                    MeshMaterial3d<crate::material::DaoTerrain>,
                    MeshMaterial3d<crate::material::DaoSky>,
                    MeshMaterial3d<crate::material::DaoTree>,
                    MeshMaterial3d<StandardMaterial>,
                )>()
                .insert(MeshMaterial3d(materials.enhanced.clone()));
            swapped.push((d, materials.clone()));
        }
    }
}

/// Where the camera and its light go for a figure: the target (its head, offset), the direction from the target to the
/// camera, up, and the distance.
struct Aim {
    target: Vec3,
    direction: Vec3,
    up: Vec3,
    distance: f32,
}

fn aim(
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
    // The figure faces as its body does (the creature's +y, here its eyes' look-at node's side), as the engine's clone does.
    // (The hero's head, made by the morphs, is turned a quarter against its body: a fault of the head's, not allowed for.)
    let face = forward;
    let right = face.cross(up).normalize_or_zero();
    // The engine's camera (PlaceCamera, as DAOTurnBased read it in the exe): 10 degrees of view, so three times the
    // table's distance from the head node; the clone is turned by the rotation (the camera goes round it the other way)
    // and the camera pitched; the Z and X adjusts move the camera and its aim together, in metres, up and right.
    let direction = Quat::from_axis_angle(up, -env_f32("PARAGON_PORTRAIT_ROTATION", pose.rotation).to_radians())
        * Quat::from_axis_angle(right, env_f32("PARAGON_PORTRAIT_PITCH", pose.pitch).to_radians())
        * face;
    let camera_right = direction.cross(up).normalize_or_zero();
    let camera_up = camera_right.cross(direction).normalize_or_zero();
    Some(Aim {
        target: head.translation() + camera_up * pose.z - camera_right * pose.x,
        direction,
        up,
        distance: env_f32("PARAGON_PORTRAIT_DISTANCE", pose.distance * 3.0),
    })
}
