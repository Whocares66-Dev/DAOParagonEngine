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
//! Here: a copy of the member's figure (as the portraits' studio makes one, gui_portrait.rs: meshes, bones and materials, put
//! 1000 m aside on a render layer of its own) is lit by the portrait's rig and seen by a camera into an image. The movie draws
//! the picture `paperdoll.dds` as the atlas has it, green, and the figure is drawn where the movie's picture is that green:
//! on the vanilla path, where the movies are drawn in turn into the frame (#179), by the render world right after the page's
//! movie and before the next (`FigurePass`); else by a UI node over the page's movie's node, under the movies after it. The
//! camera looks at the figure from the front, turned by the turn buttons and a drag (the messages
//! `Paperdoll.RotatePaperdoll*`, gui_stage.rs's `Stage::yaw`). The copy is made again whenever the figure is (an item
//! equipped changes its meshes).
//!
//! Inferred, not read: the framing (mode 0's camera constants were not read: the figure's whole height with a margin, from a
//! 20 degree view); the black backdrop (as the running game shows it, in the inventory and the character record alike, #166;
//! Setup gives the renderer 0, 0, 0, 1 through 0x004597B0, taken to be its clear colour); the target's size (the
//! paperdoll's +0x2D4 and +0x2D8, whose writer was not read).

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
use bevy::render::{Extract, ExtractSchedule, RenderApp};
use bevy::shader::ShaderRef;
use bevy::window::PrimaryWindow;
use paragon_gui::player::wgpu;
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
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            render.add_systems(ExtractSchedule, extract_window);
        }
    }
}

/// On the vanilla path (#189): the figure's window, for the render world, which draws the figure into the movies' picture
/// after the page's movie (gui.rs's `interface_over_frame`).
#[derive(Resource, Clone)]
pub(crate) struct FigureWindow {
    /// The page's movie's place among the movies.
    pub(crate) place: usize,
    pub(crate) figure: AssetId<Image>,
    /// The window in the frame's pixels: left, top, width, height.
    pub(crate) rect: Vec4,
}

fn extract_window(mut commands: Commands, window: Extract<Option<Res<FigureWindow>>>) {
    match window.as_deref() {
        Some(window) => commands.insert_resource(window.clone()),
        None => commands.remove_resource::<FigureWindow>(),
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
    names: Res<crate::gui::MovieNames>,
    figures: Figures,
) {
    let (page, member) = {
        let tree = tree.0.lock().unwrap();
        let page = tree.front_end == 2 && matches!(tree.screen, Screen::Inventory | Screen::CharacterRecord);
        (page, tree.members.get(tree.selected).map(|m| m.id).filter(|_| page))
    };
    if !page {
        // No page with a paperdoll up: nothing is kept.
        commands.remove_resource::<FigureWindow>();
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
    let rect = Vec4::new(
        (w - STAGE.0) / 2.0 + WINDOW.0,
        (h - STAGE.1) / 2.0 + WINDOW.1,
        WINDOW.2,
        WINDOW.3,
    );
    if let Ok(mut node) = nodes.get_mut(made.node) {
        node.left = Val::Px(rect.x / scale);
        node.top = Val::Px(rect.y / scale);
        node.width = Val::Px(rect.z / scale);
        node.height = Val::Px(rect.w / scale);
    }
    // Which of the movies the screen is, whose picture the figure is drawn into.
    let screen_movie = if tree.0.lock().unwrap().screen == Screen::CharacterRecord {
        "characterrecord"
    } else {
        "inventory"
    };
    // The movies drawn over the frame (#179): the render world draws the figure after the page's movie, the node shows
    // nothing.
    let over = over_frame.as_deref().is_some_and(|frame| frame.on);
    commands.entity(made.node).insert(if over {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    });
    match names.place(screen_movie).filter(|_| over) {
        Some(place) => commands.insert_resource(FigureWindow {
            place,
            figure: materials_ui
                .get(&made.material)
                .map_or_else(AssetId::default, |m| m.figure.id()),
            rect,
        }),
        None => commands.remove_resource::<FigureWindow>(),
    }
    if let Some((movie, z)) = movies
        .iter()
        .find(|(m, _, _)| m.0 == screen_movie)
        .map(|(_, i, z)| (i.image.clone(), *z))
        && let Some(mut material) = materials_ui.get_mut(&made.material)
    {
        // On the screen's own movie: over it, under the movies after it (the tooltips).
        commands.entity(made.node).insert(z);
        material.movie = movie;
        material.rect = Vec4::new(rect.x / w, rect.y / h, rect.z / w, rect.w / h);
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

/// In the render world, on the vanilla path: the figure drawn into the movies' picture after the page's movie (#189), with
/// wgpu as the movies themselves are. The window's part of the picture is copied aside, and the figure is drawn where that
/// copy has the key green (shaders/dao_paperdoll_over.wgsl).
pub(crate) struct FigurePass {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    window: wgpu::Buffer,
    /// The picture as the page's movie left it, the picture's size.
    under: Option<wgpu::Texture>,
}

impl FigurePass {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let label = Some("paragon paperdoll over the movie");
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label,
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/dao_paperdoll_over.wgsl").into()),
        });
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        };
        let texture = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label,
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                entry(1, texture),
                entry(2, texture),
                entry(3, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label,
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fragment"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let window = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("paragon paperdoll's window"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            pipeline,
            layout,
            sampler,
            window,
            under: None,
        }
    }

    /// The figure drawn into `picture` at `rect` (the frame's pixels: left, top, width, height), where the picture is the
    /// key green.
    pub(crate) fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        picture: &wgpu::Texture,
        figure: &wgpu::TextureView,
        rect: Vec4,
    ) {
        let size = picture.size();
        // The window's pixels within the picture (a window smaller than the stage cuts it).
        let x0 = rect.x.max(0.0) as u32;
        let y0 = rect.y.max(0.0) as u32;
        let x1 = ((rect.x + rect.z).max(0.0) as u32).min(size.width);
        let y1 = ((rect.y + rect.w).max(0.0) as u32).min(size.height);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        if self.under.as_ref().is_none_or(|u| u.size() != size) {
            self.under = Some(device.create_texture(&wgpu::TextureDescriptor {
                label: Some("paragon paperdoll's window as the movie left it"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            }));
        }
        let under = self.under.as_ref().expect("made above");
        let origin = wgpu::Origin3d { x: x0, y: y0, z: 0 };
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                origin,
                ..picture.as_image_copy()
            },
            wgpu::TexelCopyTextureInfo {
                origin,
                ..under.as_image_copy()
            },
            wgpu::Extent3d {
                width: x1 - x0,
                height: y1 - y0,
                depth_or_array_layers: 1,
            },
        );
        let bytes: Vec<u8> = rect.to_array().iter().flat_map(|v| v.to_le_bytes()).collect();
        queue.write_buffer(&self.window, 0, &bytes);
        let under = under.create_view(&Default::default());
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("paragon paperdoll over the movie"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.window.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&under),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(figure),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        let target = picture.create_view(&Default::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("paragon paperdoll over the movie"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.set_scissor_rect(x0, y0, x1 - x0, y1 - y0);
        pass.draw(0..3, 0..1);
    }
}
