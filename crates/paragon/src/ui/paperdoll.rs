//! The paperdoll of the book's screens (issue #19): the figure of the selected party member in the left page of the
//! inventory and the character record, which the game draws behind the movie's window (GUIPaperdoll in mode 0, lib-agent-2's
//! reading in DAOLib dev/GUI.md and the note cgstage-scene: its own scene, `SceneCamera`, the rig `el_lr_new_day2` and the
//! probe `el_lp_outside_day`, the portrait renderer's).
//!
//! How the engine shows it (read in the exe, #189): the paperdoll's scene renders into a texture of its own, which the page's
//! movie draws as one of its pictures. When the paperdoll is given its movie (0x007BC600) it asks the movie for a target in
//! place of its picture named `paperdoll` (0x0051A5D0: the movie's image resource of that name is looked up, a render target
//! named `paperdoll<n>` is made, and the resource is given that texture at the picture's own size); Setup (0x007BB890, mode
//! 0) makes the scene's renderer over that target (0x0045AE70). So the figure is drawn at the picture's depth in the page's
//! movie: what the movie draws over the picture is over the figure, and the movies after the page's (the tooltips) are over
//! it too.
//!
//! Here as there: a copy of the member's figure (as the portraits' studio makes one, gui_portrait.rs: meshes, bones and
//! materials, put 1000 m aside on a render layer of its own) is lit by the portrait's rig and seen by a camera into an image
//! of the target's size, 270 by 459 (the paperdoll's +0x2D4 and +0x2D8, given its constructor 0x007BFE10 by the inventory's
//! OnShow 0x00731280 and the record's 0x0073C1D0). The page's movie is given a texture of that size as its picture
//! `paperdoll` when it is made (paragon-gui's `Gui::bind_bitmap`, the Ruffle fork's bitmap handle set from outside, #191),
//! and the render world copies the image into it each frame (`copy_figure`): so the figure is drawn in the movie's own
//! order, under the text over the window and the movies after it, on either render path. The camera looks at the figure
//! from the front, turned by the turn buttons and a drag (the messages `Paperdoll.RotatePaperdoll*`, gui_stage.rs's
//! `Stage::yaw`). The copy is made again whenever the figure is (an item equipped changes its meshes).
//!
//! The framing is `UpdateCamera`'s (0x007B38A0, preset 0, outside creation): a 40 degree view (0x00C0FD78), pitched down 10
//! degrees (0x00C0FD80), the subject the appearance's `Height` times 1.1 (Shale's 2.1, appearance type 0xE's 3.8), the camera back
//! by half of it over the tangent of half the view, times 1.1 (0x00C0FD64), from the point half the subject up ([`Framing`]). The
//! backdrop is the renderer's clear colour, black (0, 0, 0, 1 given `SetClearColor` 0x004597B0 by `Setup`; as the running game
//! shows it, in the inventory and the character record alike, #166).
//!
//! Inferred: the model box term of the distance, `GetWorldBoundingBoxCorners` 0x00543010 giving a character no extent (the figure
//! fills 85% of the window in the running game's inventory, which the distance without the box gives); the texture of a movie made
//! before the figure is drawn into it, and a page with no figure, show the camera's clear or nothing (the engine's target
//! with nothing in it was not read).

use crate::render::material::DaoCharacter;
use crate::scripting::ScriptObject;
use crate::ui::gui::SharedTree;
use crate::ui::portrait::{Rig, aim, copy_of, light};
use bevy::camera::RenderTarget;
use bevy::camera::visibility::RenderLayers;
use bevy::mesh::skinning::SkinnedMesh;
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{TextureFormat, TextureUsages};
use bevy::render::renderer::{RenderDevice, RenderQueue};
use bevy::render::texture::GpuImage;
use bevy::render::view::Tonemapping;
use bevy::render::{Render, RenderApp, RenderSystems};
use paragon_core::gui_tree::Screen;
use paragon_core::model_node::CLONE_UNAVAILABLE_LEVELS;
use paragon_core::model_node::lod_of_band_unavailable;
use paragon_core::portrait::Pose;
use paragon_core::portrait::{FOV, framing};
use paragon_gui::player::wgpu;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// The render layer of the copy (the portraits' is 1).
const LAYER: usize = 2;
/// The target's size in pixels, the inventory's and the record's (0x00731280 and 0x0073C1D0 push 0x10E and 0x1CB).
const SIZE: (u32, u32) = (270, 459);
/// The movies' picture the target is given as (0x007BC600's name).
pub(crate) const PICTURE: &str = "paperdoll";
/// The camera's pitch in degrees (`s_pitchDegrees` 0x00C0FD80): it looks down.
const PITCH_DEGREES: f32 = -10.0;
/// The camera's near and far planes, metres: what `UpdateCamera` (0x007B38A0, mode 0) gives its scene's camera
/// (`SceneCamera::SetNearFar` 0x00537780, the slot +0x18 called at 0x007B41A8 with the floats at 0x00AE7BD8 and 0x00B219B4).
const NEAR: f32 = 0.1;
const FAR: f32 = 200.0;
/// The appearance type with its own subject height (the compare with 0xE at 0x007B3B28).
const TYPE_E: i32 = 0xE;
/// The tag `UpdateCamera` compares the creature's with (`gen00fl_shale`).
const SHALE_TAG: &str = "gen00fl_shale";

pub struct PaperdollPlugin;

impl Plugin for PaperdollPlugin {
    fn build(&self, app: &mut App) {
        let target = FigureTarget::default();
        app.insert_resource(target.clone())
            .init_resource::<View>()
            .add_systems(Update, (crate::ui::portrait::read_rig, paperdoll).chain());
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            render.insert_resource(target).add_systems(
                Render,
                copy_figure
                    .after(RenderSystems::PrepareAssets)
                    .in_set(RenderSystems::Queue),
            );
        }
    }
}

/// The paperdoll's render target, which the page's movies are given as their picture `paperdoll` (gui.rs), shared by the
/// main world and the render world: the texture (Rgba8Unorm, gamma as the movies' pictures are), and the camera's image
/// copied into it while a page with a paperdoll is up.
#[derive(Resource, Clone, Default)]
pub(crate) struct FigureTarget(Arc<Mutex<Target>>);

#[derive(Default)]
struct Target {
    texture: Option<wgpu::Texture>,
    figure: Option<AssetId<Image>>,
}

impl FigureTarget {
    /// The texture, made on `device` the first time it is asked for (the one target serves both pages: one is up at a time).
    pub(crate) fn texture(&self, device: &wgpu::Device) -> wgpu::Texture {
        self.0
            .lock()
            .unwrap()
            .texture
            .get_or_insert_with(|| device.create_texture(&Self::descriptor()))
            .clone()
    }

    /// What the texture is made as: the paperdoll's size (+0x2D4, +0x2D8 passed to `GuiMovie::BindRenderTargetImage`
    /// 0x0051A5D0 at 0x007BC667), Rgba8Unorm, sampled by the movie and copied into.
    fn descriptor() -> wgpu::TextureDescriptor<'static> {
        wgpu::TextureDescriptor {
            label: Some("paragon paperdoll"),
            size: wgpu::Extent3d {
                width: SIZE.0,
                height: SIZE.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        }
    }

    fn set_figure(&self, figure: Option<AssetId<Image>>) {
        self.0.lock().unwrap().figure = figure;
    }
}

/// In the render world: the camera's image into the movies' texture, as stored (both Rgba8Unorm, the bytes gamma as the
/// movies' pictures are).
fn copy_figure(
    target: Res<FigureTarget>,
    images: Res<RenderAssets<GpuImage>>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    let (texture, figure) = {
        let target = target.0.lock().unwrap();
        (target.texture.clone(), target.figure)
    };
    let (Some(texture), Some(image)) = (texture, figure.and_then(|id| images.get(id))) else {
        return;
    };
    let size = texture.size();
    if image.texture.size() != size {
        return;
    }
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_texture(image.texture.as_image_copy(), texture.as_image_copy(), size);
    queue.submit([encoder.finish()]);
}

/// What the view has made: the camera, its light, the node, and the copy with what it was made from.
#[derive(Resource, Default)]
struct View {
    made: Option<Made>,
    clone: Option<Copied>,
    /// The page whose paperdoll is up: another page shown is a paperdoll made anew.
    page: Option<Screen>,
}

struct Made {
    camera: Entity,
    light: Entity,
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
    models: crate::creature::figure::Figured<'w, 's, &'static crate::creature::model_lod::ModelLods>,
    locals: Query<'w, 's, &'static mut Transform, Without<Rig>>,
    rigs: Query<'w, 's, &'static mut Transform, With<Rig>>,
    rig: Option<Res<'w, crate::ui::portrait::PortraitRig>>,
    world: ResMut<'w, crate::scripting::ScriptWorld>,
    install: Res<'w, crate::world::level::Install>,
}

fn paperdoll(
    mut commands: Commands,
    tree: Res<SharedTree>,
    mut view: ResMut<View>,
    mut images: ResMut<Assets<Image>>,
    mut characters: ResMut<Assets<DaoCharacter>>,
    mut stage: ResMut<crate::ui::stage::Stage>,
    target: Res<FigureTarget>,
    mut figures: Figures,
) {
    let (screen, member) = {
        let tree = tree.0.lock().unwrap();
        let page = tree.front_end == 2 && matches!(tree.screen, Screen::Inventory | Screen::CharacterRecord);
        (
            page.then_some(tree.screen),
            tree.members.get(tree.selected).map(|m| m.id).filter(|_| page),
        )
    };
    let page = screen.is_some();
    if view.page != screen {
        view.page = screen;
        // The page's `OnShow` (the inventory's 0x00731280, the record's 0x0073C1D0) makes its paperdoll anew (0x007BFE10).
        if page {
            let world = &mut figures.world;
            stage.construct(|| world.0.random.crt_rand());
        }
    }
    if !page {
        // No page with a paperdoll up: nothing is kept (the record's Close 0x0073BF30 deletes its paperdoll and its show 0x0073C1D0
        // makes it anew; `UpdatePaperdoll` 0x0073BF60, the per-frame `GUIPaperdoll::Update`, is this system's frame).
        target.set_figure(None);
        if let Some(made) = view.made.take() {
            for e in [made.camera, made.light] {
                commands.entity(e).despawn();
            }
        }
        if let Some(c) = view.clone.take() {
            commands.entity(c.entity).despawn();
        }
        return;
    }
    let Figures {
        objects,
        children,
        named,
        transforms,
        meshes,
        materials,
        standards,
        skins,
        models,
        locals,
        mut rigs,
        rig,
        world,
        install,
    } = figures;
    // The camera and its light, made once; the camera's image is copied into the movies' texture (`copy_figure`).
    if view.made.is_none() {
        // The game's shaders write gamma values, stored as they are (as the portraits' are, gui_portrait.rs): an 8-bit
        // target that is not sRGB, and no tone map. An sRGB target encoded them a second time, the figure washed out (#211).
        let mut image = Image::new_target_texture(SIZE.0, SIZE.1, TextureFormat::Rgba8Unorm, None);
        image.texture_descriptor.usage |= TextureUsages::COPY_SRC;
        let handle = images.add(image);
        target.set_figure(Some(handle.id()));
        let camera = commands
            .spawn((
                Camera3d::default(),
                Camera {
                    order: -3,
                    clear_color: Color::BLACK.into(),
                    ..default()
                },
                RenderTarget::Image(handle.clone().into()),
                Tonemapping::None,
                bevy::render::view::DebandDither::Disabled,
                Projection::Perspective(PerspectiveProjection {
                    fov: FOV.to_radians(),
                    near: NEAR,
                    far: FAR,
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
        view.made = Some(Made {
            camera,
            light: light_entity,
        });
    }
    let view = &mut *view;
    let made = view.made.as_ref().expect("made above");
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
        // The copy draws level 0 whatever the figure's band: `RefreshPaperCreature` gives its clone `SetUnavailableLevels(0xE)`
        // (0x007B86B3, CALL 0x00695220 at 0x007B86BE), where the figure in the world shows the meshes of its band's level.
        let clone_level = lod_of_band_unavailable(None, CLONE_UNAVAILABLE_LEVELS); // CALL 0x00A5D5D5
        if let Some(lods) = models.of(root) {
            for (&own, &copied) in &of {
                if meshes.get(copied).is_ok() {
                    let shown = lods.shows_at(own, clone_level);
                    commands.entity(copied).insert(if shown {
                        Visibility::Inherited
                    } else {
                        Visibility::Hidden
                    });
                }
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
        rotation: stage.yaw(),
        distance: 0.0,
        z: 0.0,
        x: 0.0,
        light: Pose::DEFAULT.light,
        expression: 0.0,
        tint: 1,
    };
    let Some(rig) = rig.as_deref() else { return };
    let Some(a) = aim(copy.entity, &pose, rig, &children, &named, &transforms) else {
        if !copy.aimed {
            debug!("paperdoll: no head to aim at yet");
        }
        return;
    };
    let origin = transforms
        .get(copy.entity)
        .map_or(Vec3::ZERO, GlobalTransform::translation);
    let who = world.0.get(member);
    let gender = who.and_then(|o| o.state.get("gender").copied()).unwrap_or(0);
    let appearance = who.map_or(0, |o| o.appearance);
    let apr_height = paragon_core::area_rules::height_from_apr_base(
        |column| {
            install
                .0
                .table_number("apr_base.gda", appearance, column)
                .ok()
                .map(|h| h as f32)
        },
        gender,
    );
    let shale = who.is_some_and(|o| o.tag.eq_ignore_ascii_case(SHALE_TAG));
    let framing = framing(apr_height, shale, appearance == TYPE_E);
    // The look point is half the subject up from the feet (`s_cameraHeightOffset` 0x00C38AF0 is 0 in the file); the camera is
    // `distance` back from it along the look, which points down `PITCH_DEGREES` from the figure's front.
    let centre = origin + a.up * (framing.half + framing.offset);
    let back = a.direction * PITCH_DEGREES.to_radians().cos() - a.up * PITCH_DEGREES.to_radians().sin();
    let place = centre + back * framing.distance;
    if !copy.aimed {
        copy.aimed = true;
        info!("paperdoll: camera at {place:?} on {centre:?}, {framing:?}");
    }
    if let Ok(mut t) = rigs.get_mut(made.camera) {
        *t = Transform::from_translation(place).looking_at(centre, a.up);
    }
    if let Ok(mut t) = rigs.get_mut(made.light) {
        *t = Transform::from_translation(centre + a.direction * 2.0 + a.up).looking_at(centre, a.up);
    }
    for handle in &copy.materials {
        if let Some(mut material) = characters.get_mut(handle) {
            light(&mut material.params, &a.lights);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `GUIPaperdoll::BindToMovie` 0x007BC600 asks `GuiMovie::BindRenderTargetImage` 0x0051A5D0 for a target of the
    /// paperdoll's size (+0x2D4, +0x2D8, 0x007BC667): the texture given the movie's picture is made that size. Checked on
    /// the descriptor, not on a device: a software adapter made on a test thread beside others crashed the test binary.
    #[test]
    fn bind_render_target_image_0x0051a5d0_makes_the_paperdolls_target_its_size() {
        let size = FigureTarget::descriptor().size;
        assert_eq!((size.width, size.height), SIZE);
        assert_eq!(size.depth_or_array_layers, 1);
    }

    /// `UpdateCamera` 0x007B38A0 in mode 0 gives the scene's camera `SetNearFar(0.1, 200)` (0x007B41A8: 0x3DCCCCCD and
    /// 0x43480000).
    #[test]
    fn update_camera_0x007b38a0_gives_the_scene_camera_its_near_and_far_planes() {
        assert_eq!(NEAR.to_bits(), 0x3DCC_CCCD);
        assert_eq!(FAR.to_bits(), 0x4348_0000);
    }

    /// `GUIPaperdoll::BindToMovie` 0x007BC600 binds the movie's picture named `paperdoll` (the wide string at 0x00AECC9C,
    /// pushed at 0x007BC659) as the render target.
    #[test]
    fn bind_to_movie_0x007bc600_binds_the_picture_named_paperdoll() {
        assert_eq!(PICTURE, "paperdoll");
    }

    /// `BindToMovie` 0x007BC600 with no movie gives `SetTextureHandle` 0x007BBF80 a null handle (0x007BC639, 0x007BC640):
    /// what the paperdoll held is let go.
    #[test]
    fn bind_to_movie_0x007bc600_with_no_movie_clears_the_paperdolls_texture() {
        let target = FigureTarget::default();
        target.set_figure(Some(AssetId::<Image>::default()));
        target.set_figure(None);
        assert!(target.0.lock().unwrap().figure.is_none());
        assert!(target.0.lock().unwrap().texture.is_none());
    }

    /// `BindToMovie` 0x007BC600 with a movie hands `SetTextureHandle` 0x007BBF80 the new target (0x007BC695), which replaces
    /// the one held before.
    #[test]
    fn bind_to_movie_0x007bc600_with_a_movie_replaces_the_held_texture() {
        let target = FigureTarget::default();
        let first = AssetId::<Image>::Uuid {
            uuid: bevy::asset::uuid::Uuid::from_u128(1),
        };
        let second = AssetId::<Image>::Uuid {
            uuid: bevy::asset::uuid::Uuid::from_u128(2),
        };
        target.set_figure(Some(first));
        target.set_figure(Some(second));
        assert_eq!(target.0.lock().unwrap().figure, Some(second));
    }
}
