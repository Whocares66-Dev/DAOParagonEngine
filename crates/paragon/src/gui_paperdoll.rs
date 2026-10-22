//! The paperdoll of the book's screens (issue #19): the figure of the selected party member in the left page of the
//! inventory and the character record, which the game draws behind the movie's window (GUIPaperdoll in mode 0, lib-agent-2's
//! reading in DAOLib dev/GUI.md and the note cgstage-scene: its own scene, `SceneCamera`, the rig `el_lr_new_day2` and the
//! probe `el_lp_outside_day`, the portrait renderer's).
//!
//! Here: a copy of the member's figure (as the portraits' studio makes one, gui_portrait.rs: meshes, bones and materials, put
//! 1000 m aside on a render layer of its own) is lit by the portrait's rig and seen by a camera into an image, which a UI node
//! shows under the movies at the window the page has for it (the picture `paperdoll.dds` is green there, which the atlas
//! reads as transparent). The camera looks at the figure from the front, turned by the turn buttons and a drag (the messages
//! `Paperdoll.RotatePaperdoll*`, gui_stage.rs's `Stage::yaw`). The copy is made again whenever the figure is (an item
//! equipped changes its meshes).
//!
//! Inferred, not read: the framing (mode 0's camera constants were not read: the figure's whole height with a margin, from a
//! 20 degree view) and the black backdrop (as the running game shows it, in the inventory and the character record alike,
//! #166).

use crate::gui::SharedTree;
use crate::gui_portrait::{Pose, Rig, aim, copy_of, light};
use crate::gui_tree::Screen;
use crate::material::DaoCharacter;
use crate::scripting::ScriptObject;
use bevy::asset::embedded_asset;
use bevy::camera::RenderTarget;
use bevy::camera::visibility::RenderLayers;
use bevy::mesh::skinning::SkinnedMesh;
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, TextureFormat};
use bevy::shader::ShaderRef;
use bevy::window::PrimaryWindow;
use std::collections::HashMap;

/// The render layer of the copy (the portraits' is 1).
const LAYER: usize = 2;
/// The picture's size in pixels: twice the window the page has for it (270 by 459 in the movie's own pixels).
const SIZE: (u32, u32) = (540, 918);
/// Where the movie has the window, and how big, in its own pixels (the PaperDoll clip of the inventory and the record,
/// read from the running movies), and the size of the stage they are centred in.
const WINDOW: (f32, f32, f32, f32) = (143.0, 138.0, 270.0, 459.0);
const STAGE: (f32, f32) = (1024.0, 768.0);
/// The camera's vertical view in degrees, and the margin round the figure's height.
const FOV: f32 = 20.0;
const MARGIN: f32 = 1.12;
/// The turn the chargen stage starts its figure with, which is none here.
const STAGE_TURN: f32 = 30.0;

pub struct PaperdollPlugin;

impl Plugin for PaperdollPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "shaders/dao_paperdoll.wesl");
        app.add_plugins(UiMaterialPlugin::<PaperdollMaterial>::default())
            .init_resource::<View>()
            .add_systems(Update, paperdoll);
    }
}

/// The window's node: the figure's picture where the movie's own picture is green.
#[derive(AsBindGroup, Asset, TypePath, Debug, Clone)]
struct PaperdollMaterial {
    /// The node's rectangle in the movie's picture (left, top, width, height as fractions of it).
    #[uniform(0)]
    rect: Vec4,
    #[texture(1)]
    #[sampler(2)]
    figure: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    movie: Handle<Image>,
}

impl UiMaterial for PaperdollMaterial {
    fn fragment_shader() -> ShaderRef {
        "embedded://paragon/shaders/dao_paperdoll.wesl".into()
    }
}

/// What the view has made: the camera, its light, the node, and the copy with what it was made from.
#[derive(Resource, Default)]
struct View {
    made: Option<Made>,
    clone: Option<Copied>,
}

struct Made {
    material: Handle<PaperdollMaterial>,
    camera: Entity,
    light: Entity,
    node: Entity,
}

struct Copied {
    member: u32,
    source: Entity,
    /// The figure's meshes when it was copied: another count is a figure built again.
    meshes: usize,
    entity: Entity,
    dressed: bool,
    aimed: bool,
    materials: Vec<Handle<DaoCharacter>>,
}

/// What the view reads of the figures (a system takes sixteen parameters).
#[derive(bevy::ecs::system::SystemParam)]
struct Figures<'w, 's> {
    objects: Query<'w, 's, (Entity, &'static ScriptObject)>,
    children: Query<'w, 's, &'static Children>,
    named: Query<'w, 's, (&'static Name, &'static GlobalTransform)>,
    transforms: Query<'w, 's, &'static GlobalTransform>,
    meshes: Query<'w, 's, (), With<Mesh3d>>,
    materials: Query<'w, 's, &'static MeshMaterial3d<DaoCharacter>>,
    standards: Query<'w, 's, (), With<MeshMaterial3d<StandardMaterial>>>,
    skins: Query<'w, 's, &'static SkinnedMesh>,
    locals: Query<'w, 's, &'static mut Transform, Without<Rig>>,
    rigs: Query<'w, 's, &'static mut Transform, With<Rig>>,
}

#[allow(clippy::too_many_arguments)]
fn paperdoll(
    mut commands: Commands,
    tree: Res<SharedTree>,
    mut view: ResMut<View>,
    mut images: ResMut<Assets<Image>>,
    mut characters: ResMut<Assets<DaoCharacter>>,
    stage: Res<crate::gui_stage::Stage>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut nodes: Query<&mut Node>,
    mut materials_ui: ResMut<Assets<PaperdollMaterial>>,
    movies: Query<(&crate::gui::MovieNode, &ImageNode, &GlobalZIndex)>,
    over_frame: Option<Res<crate::gui::InterfaceFrame>>,
    figures: Figures,
) {
    let (page, member) = {
        let tree = tree.0.lock().unwrap();
        let page = tree.front_end == 2 && matches!(tree.screen, Screen::Inventory | Screen::CharacterRecord);
        (page, tree.members.get(tree.selected).map(|m| m.id).filter(|_| page))
    };
    if !page {
        // No page with a paperdoll up: nothing is kept.
        if let Some(made) = view.made.take() {
            for e in [made.camera, made.light, made.node] {
                commands.entity(e).despawn();
            }
        }
        if let Some(c) = view.clone.take() {
            commands.entity(c.entity).despawn();
        }
        return;
    }
    let Ok(window) = windows.single() else { return };
    let Figures {
        objects,
        children,
        named,
        transforms,
        meshes,
        materials,
        standards,
        skins,
        locals,
        mut rigs,
    } = figures;
    // The camera, its light and the node that shows the picture, made once.
    if view.made.is_none() {
        let image = Image::new_target_texture(SIZE.0, SIZE.1, TextureFormat::Rgba8UnormSrgb, None);
        let handle = images.add(image);
        let camera = commands
            .spawn((
                Camera3d::default(),
                Camera {
                    order: -3,
                    clear_color: Color::BLACK.into(),
                    ..default()
                },
                RenderTarget::Image(handle.clone().into()),
                Projection::Perspective(PerspectiveProjection {
                    fov: FOV.to_radians(),
                    near: 0.2,
                    far: 60.0,
                    ..default()
                }),
                Transform::default(),
                RenderLayers::layer(LAYER),
                Rig,
            ))
            .id();
        let light_entity = commands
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
        // Under every movie (1000 and up), over the world.
        let material = materials_ui.add(PaperdollMaterial {
            rect: Vec4::ZERO,
            figure: handle.clone(),
            movie: Handle::default(),
        });
        // Over the screen's movie (its index is taken as it is known), as it was spawned after it.
        let node = commands
            .spawn((
                MaterialNode(material.clone()),
                Node {
                    position_type: PositionType::Absolute,
                    width: Val::Px(WINDOW.2),
                    height: Val::Px(WINDOW.3),
                    ..default()
                },
                GlobalZIndex(1000),
            ))
            .id();
        view.made = Some(Made {
            material,
            camera,
            light: light_entity,
            node,
        });
    }
    let view = &mut *view;
    let made = view.made.as_ref().expect("made above");
    // The window the page has for it, in the window's pixels (the stage is centred, NoScale).
    let scale = window.scale_factor();
    let (w, h) = (window.physical_width() as f32, window.physical_height() as f32);
    if let Ok(mut node) = nodes.get_mut(made.node) {
        node.left = Val::Px(((w - STAGE.0) / 2.0 + WINDOW.0) / scale);
        node.top = Val::Px(((h - STAGE.1) / 2.0 + WINDOW.1) / scale);
        node.width = Val::Px(WINDOW.2 / scale);
        node.height = Val::Px(WINDOW.3 / scale);
    }
    // Which of the movies the screen is, whose picture the node reads.
    let screen_movie = if tree.0.lock().unwrap().screen == Screen::CharacterRecord {
        "characterrecord"
    } else {
        "inventory"
    };
    if let Some((movie, z)) = movies
        .iter()
        .find(|(m, _, _)| m.0 == screen_movie)
        .map(|(_, i, z)| (i.image.clone(), *z))
        && let Some(mut material) = materials_ui.get_mut(&made.material)
    {
        // On the screen's own movie: over it, under the movies after it (the tooltips).
        commands.entity(made.node).insert(z);
        // The movies drawn over the frame (#179), the movie's picture is the frame's with the movies on it.
        material.movie = match over_frame.as_deref() {
            Some(frame) if frame.on => frame.image.clone(),
            _ => movie,
        };
        material.rect = Vec4::new(
            ((w - STAGE.0) / 2.0 + WINDOW.0) / w,
            ((h - STAGE.1) / 2.0 + WINDOW.1) / h,
            WINDOW.2 / w,
            WINDOW.3 / h,
        );
    }
    // The figure of the member, and whether it is built (every mesh has its material). With no member selected (nobody
    // controlled) or no figure, the window is the camera's clear, not the green of the movie's picture (inferred: the
    // engine's paperdoll target with nothing in it was not read).
    let Some((member, root)) = member.and_then(|m| objects.iter().find(|(_, o)| o.0 == m).map(|(e, _)| (m, e))) else {
        if let Some(c) = view.clone.take() {
            commands.entity(c.entity).despawn();
        }
        return;
    };
    let all: Vec<Entity> = children
        .iter_descendants(root)
        .filter(|d| meshes.get(*d).is_ok())
        .collect();
    let settled = !all.is_empty()
        && all
            .iter()
            .all(|d| materials.get(*d).is_ok() || standards.get(*d).is_ok());
    let stale = view
        .clone
        .as_ref()
        .is_none_or(|c| c.member != member || c.source != root || c.meshes != all.len());
    if stale && settled {
        if let Some(c) = view.clone.take() {
            commands.entity(c.entity).despawn();
        }
        let entity = copy_of(&mut commands, root, &locals);
        commands.entity(entity).insert(RenderLayers::layer(LAYER));
        view.clone = Some(Copied {
            member,
            source: root,
            meshes: all.len(),
            entity,
            dressed: false,
            aimed: false,
            materials: Vec::new(),
        });
        info!("paperdoll: copy of {member}'s figure, {} meshes", all.len());
        return;
    }
    let Some(copy) = view.clone.as_mut() else { return };
    // Its bones need a frame to exist before they are dressed.
    if !copy.dressed {
        if children.iter_descendants(copy.entity).count() < children.iter_descendants(root).count() {
            return;
        }
        copy.dressed = true;
        info!("paperdoll: copy dressed");
        // The copy's skins name the joints of the creature, not of the copy: by the two trees' common shape, each joint's
        // counterpart (the portraits' studio does the same).
        let of: HashMap<Entity, Entity> = children
            .iter_descendants(root)
            .zip(children.iter_descendants(copy.entity))
            .collect();
        for d in children.iter_descendants(copy.entity) {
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
        for d in children.iter_descendants(copy.entity) {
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
                copy.materials.push(own);
            }
        }
        return;
    }
    // The camera in front of the figure, turned by the buttons and the drag, looking at the middle of its height.
    let pose = Pose {
        pitch: 0.0,
        rotation: stage.yaw - STAGE_TURN,
        distance: 0.0,
        z: 0.0,
        x: 0.0,
        light: Pose::DEFAULT.light,
        expression: 0.0,
        tint: 1,
    };
    let Some(a) = aim(copy.entity, &pose, &children, &named, &transforms) else {
        if !copy.aimed {
            debug!("paperdoll: no head to aim at yet");
        }
        return;
    };
    let origin = transforms
        .get(copy.entity)
        .map_or(Vec3::ZERO, GlobalTransform::translation);
    let height = ((a.target - origin).dot(a.up) + 0.2).max(0.5);
    let centre = origin + a.up * height / 2.0;
    let distance = height * MARGIN / 2.0 / (FOV.to_radians() / 2.0).tan();
    if !copy.aimed {
        copy.aimed = true;
        info!(
            "paperdoll: camera at {:?} on {centre:?}, figure {height} m",
            centre + a.direction * distance
        );
    }
    if let Ok(mut t) = rigs.get_mut(made.camera) {
        *t = Transform::from_translation(centre + a.direction * distance).looking_at(centre, a.up);
    }
    if let Ok(mut t) = rigs.get_mut(made.light) {
        *t = Transform::from_translation(centre + a.direction * 2.0 + a.up).looking_at(centre, a.up);
    }
    for handle in &copy.materials {
        if let Some(mut material) = characters.get_mut(handle) {
            light(&mut material.params, &a);
        }
    }
}
