//! The two render paths (dev/FEASIBILITY.md, "Decisions"): vanilla, the game's
//! shaders ported for parity, and enhanced, the same inputs drawn the Bevy way.
//! Every mesh carries both materials ([`PathMaterials`]); the active path's is on
//! the entity, and the camera is set up for it. Ctrl+F2 flips the path; PARAGON_PATH
//! ("vanilla" or "enhanced") chooses the first.

use crate::render::material::DaoStatic;
use bevy::anti_alias::smaa::Smaa;
use bevy::camera::{CameraMainTextureUsages, CompositingSpace, Hdr};
use bevy::core_pipeline::prepass::{DeferredPrepass, DepthPrepass};
use bevy::light::ShadowFilteringMethod;
use bevy::pbr::{DistanceFog, FogFalloff, ScreenSpaceAmbientOcclusion};
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::render_resource::TextureUsages;
use bevy::render::view::{Msaa, Tonemapping};

pub struct RenderPathPlugin;

impl Plugin for RenderPathPlugin {
    fn build(&self, app: &mut App) {
        let first = match std::env::var("PARAGON_PATH").as_deref() {
            Ok("enhanced") => RenderPath::Enhanced,
            _ => RenderPath::Vanilla,
        };
        crate::world::level::hold_for(first);
        app.insert_resource(first)
            .init_resource::<AreaLight>()
            .init_resource::<AreaLook>()
            .add_systems(
                Update,
                (
                    flip_on_key,
                    crate::world::level::note_path,
                    (swap_materials, swap_volumes, set_up_cameras, set_ambient, show_lights),
                )
                    .chain(),
            )
            .add_systems(PostUpdate, crate::world::level::show_held);
    }
}

#[derive(Resource, Clone, Copy, PartialEq, Eq, Debug)]
pub enum RenderPath {
    Vanilla,
    Enhanced,
}

/// The light an area gives every surface in it, as the game's files say: its ambient colour
/// (g_vLightParams[4], in the game's gamma space).
#[derive(Resource, Clone, Copy, Default, Debug)]
pub struct AreaLight {
    pub ambient: Vec3,
}

/// What a level's layout (`<level>.arl`) says of its look, for both paths: the sun, the fog and the
/// glow. In the game's terms: colours in its gamma space, the sun's direction the way its light
/// travels in the level's space (Z up).
#[derive(Resource, Clone, Copy, Default, Debug)]
pub struct AreaLook {
    /// The sun on level meshes (direction, the way the light travels, and colour): a chunked area's
    /// alone (LightManager's GetSun 0x004625D0; a room level's is black, lib-agent-2, #78).
    pub sun: Option<(Vec3, Vec3)>,
    /// The sun on figures: the same direction, its colour EnvAreaSunlightColorChar; none in a room level.
    pub sun_char: Option<(Vec3, Vec3)>,
    /// Colour, intensity (per metre) and cap.
    pub fog: Option<(Vec3, f32, f32)>,
    /// da_bloom's GlowIntensity.
    pub glow: f32,
    /// The sky's constants, where the level has a sky dome.
    pub sky: Option<crate::render::material::DaoSkyParams>,
    /// The clouds' constants, where the level has a sky dome.
    pub clouds: Option<crate::render::material::DaoCloudsParams>,
    /// The sky constants the water reads (mml_vSkyParams), whether or not the level has a dome.
    pub water_sky: crate::render::material::DaoSkyParams,
    /// mml_vWaterFogParams: x the density, y the least kept.
    pub water_fog: Vec4,
}

/// A mesh's vanilla material: the game's shader where its family is ported, a stand-in otherwise.
#[derive(Clone, Debug)]
pub enum Vanilla {
    Static(Handle<DaoStatic>),
    Character(Handle<crate::render::material::DaoCharacter>),
    Terrain(Handle<crate::render::material::DaoTerrain>),
    Sky(Handle<crate::render::material::DaoSky>),
    Clouds(Handle<crate::render::material::DaoClouds>),
    Vista(Handle<crate::render::material::DaoVista>),
    Distortion(Handle<crate::render::material::DaoDistortion>),
    Water(Handle<crate::render::material::DaoWater>),
    FlowingWater(Handle<crate::render::material::DaoFlowingWater>),
    Lava(Handle<crate::render::material::DaoLava>),
    Tree(Handle<crate::render::material::DaoTree>),
    Standard(Handle<StandardMaterial>),
}

/// Both paths' materials of a mesh.
#[derive(Component, Clone, Debug)]
pub struct PathMaterials {
    pub vanilla: Vanilla,
    pub enhanced: Handle<StandardMaterial>,
    /// The mesh's row of the static materials' storage buffer (`StaticInstance`), set as its `MeshTag`.
    pub instance: Option<u32>,
}

/// A mesh's Bevy lightmap, on the entity as `Lightmap` only where Bevy reads it: the enhanced path, and the vanilla path's
/// stand-in materials. The game's ported shaders bind the lightmap themselves, and Bevy makes a mesh bind group per
/// lightmap and metadata slab every frame (`prepare_mesh_bind_groups`, 4 to 5 ms of the render thread in Eamon's hall).
#[derive(Component, Clone)]
pub struct PathLightmap(pub bevy::pbr::Lightmap);

/// A light of the enhanced path's (a lamp as Bevy's PointLight): the vanilla path gives an
/// object its lamps itself.
#[derive(Component)]
pub struct PathLight;

/// The camera the paths set up (extracted: the distortion mask draws for it, distortion_mask.rs).
#[derive(Component, bevy::render::extract_component::ExtractComponent, Clone)]
#[extract_app(bevy::render::RenderApp)]
pub struct PathCamera;

fn flip_on_key(keys: Res<ButtonInput<KeyCode>>, mut path: ResMut<RenderPath>) {
    // Control with it: the game binds F2 alone to SelectPartyMember2 (keymap.gda), Paragon's own key must not take it.
    if keys.just_pressed(KeyCode::F2) && keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]) {
        *path = match *path {
            RenderPath::Vanilla => RenderPath::Enhanced,
            RenderPath::Enhanced => RenderPath::Vanilla,
        };
        info!("render path: {:?}", *path);
    }
}

/// The probes' irradiance volume (irradiance.rs), for the enhanced path's lit figures alone: the vanilla path's materials
/// are the game's own shaders (figure_light.rs's registers), which never sample Bevy's volume, so the volume is on the
/// entity only while the path is enhanced.
#[derive(Component)]
pub struct PathVolume(pub Handle<Image>);

fn swap_volumes(
    path: Res<RenderPath>,
    volumes: Query<(Entity, &PathVolume, Has<bevy::light::IrradianceVolume>)>,
    mut commands: Commands,
) {
    for (entity, volume, has) in &volumes {
        match (*path, has) {
            (RenderPath::Enhanced, false) => {
                commands.entity(entity).insert(bevy::light::IrradianceVolume {
                    voxels: volume.0.clone(),
                    intensity: 1.0,
                    affects_lightmapped_meshes: false,
                });
            }
            (RenderPath::Vanilla, true) => {
                commands.entity(entity).remove::<bevy::light::IrradianceVolume>();
            }
            _ => {}
        }
    }
}

fn swap_materials(
    mut commands: Commands,
    path: Res<RenderPath>,
    all: Query<(Entity, &PathMaterials)>,
    added: Query<(Entity, &PathMaterials), Changed<PathMaterials>>,
    lightmaps: Query<&PathLightmap>,
) {
    let mut put = |entity: Entity, materials: &PathMaterials| {
        let lightmap = lightmaps.get(entity).ok();
        let mut entity = commands.entity(entity);
        match lightmap {
            Some(PathLightmap(lightmap))
                if matches!(*path, RenderPath::Enhanced) || matches!(materials.vanilla, Vanilla::Standard(_)) =>
            {
                entity.insert(lightmap.clone());
            }
            _ => {
                entity.remove::<bevy::pbr::Lightmap>();
            }
        }
        entity.remove::<(
            MeshMaterial3d<DaoStatic>,
            MeshMaterial3d<crate::render::material::DaoCharacter>,
            MeshMaterial3d<crate::render::material::DaoTerrain>,
            MeshMaterial3d<crate::render::material::DaoSky>,
            MeshMaterial3d<crate::render::material::DaoClouds>,
            MeshMaterial3d<crate::render::material::DaoVista>,
            crate::render::distortion_mask::DistortionDraw,
            MeshMaterial3d<crate::render::material::DaoWater>,
            MeshMaterial3d<crate::render::material::DaoFlowingWater>,
            MeshMaterial3d<crate::render::material::DaoLava>,
            MeshMaterial3d<crate::render::material::DaoTree>,
            MeshMaterial3d<StandardMaterial>,
        )>();
        if let Some(row) = materials.instance {
            entity.insert(bevy::mesh::MeshTag::with_type::<crate::render::material::StaticInstance>(row));
        }
        match (*path, &materials.vanilla) {
            (RenderPath::Vanilla, Vanilla::Static(m)) => entity.insert(MeshMaterial3d(m.clone())),
            (RenderPath::Vanilla, Vanilla::Character(m)) => entity.insert(MeshMaterial3d(m.clone())),
            (RenderPath::Vanilla, Vanilla::Terrain(m)) => entity.insert(MeshMaterial3d(m.clone())),
            (RenderPath::Vanilla, Vanilla::Sky(m)) => entity.insert(MeshMaterial3d(m.clone())),
            (RenderPath::Vanilla, Vanilla::Clouds(m)) => entity.insert(MeshMaterial3d(m.clone())),
            (RenderPath::Vanilla, Vanilla::Vista(m)) => entity.insert(MeshMaterial3d(m.clone())),
            (RenderPath::Vanilla, Vanilla::Distortion(m)) => {
                entity.insert(crate::render::distortion_mask::DistortionDraw(m.clone()))
            }
            (RenderPath::Vanilla, Vanilla::Water(m)) => entity.insert(MeshMaterial3d(m.clone())),
            (RenderPath::Vanilla, Vanilla::FlowingWater(m)) => entity.insert(MeshMaterial3d(m.clone())),
            (RenderPath::Vanilla, Vanilla::Lava(m)) => entity.insert(MeshMaterial3d(m.clone())),
            (RenderPath::Vanilla, Vanilla::Tree(m)) => entity.insert(MeshMaterial3d(m.clone())),
            (RenderPath::Vanilla, Vanilla::Standard(m)) => entity.insert(MeshMaterial3d(m.clone())),
            (RenderPath::Enhanced, _) => entity.insert(MeshMaterial3d(materials.enhanced.clone())),
        };
    };
    if path.is_changed() {
        for (entity, materials) in &all {
            put(entity, materials);
        }
    } else {
        for (entity, materials) in &added {
            put(entity, materials);
        }
    }
}

/// The multisampling the game's device is made with: VideoOptions.AntialiasingLevel, the sample count of the back buffer
/// (DragonAge.ini; 0 or 1 none), as far as Bevy has it (2, 4, 8).
fn game_msaa() -> Msaa {
    match crate::ui::options::load().number("VideoOptions.AntialiasingLevel") as u32 {
        0 | 1 => Msaa::Off,
        2 | 3 => Msaa::Sample2,
        4..=7 => Msaa::Sample4,
        _ => Msaa::Sample8,
    }
}

/// Vanilla: the game's LDR frame, forward, no tonemapping. Enhanced: HDR, deferred, tonemapped,
/// with bloom, ambient occlusion and SMAA.
fn set_up_cameras(
    mut commands: Commands,
    path: Res<RenderPath>,
    look: Res<AreaLook>,
    cameras: Query<Entity, With<PathCamera>>,
    added: Query<Entity, Added<PathCamera>>,
) {
    let targets: Vec<Entity> = if path.is_changed() || look.is_changed() {
        cameras.iter().collect()
    } else {
        added.iter().collect()
    };
    for camera in targets {
        let mut camera = commands.entity(camera);
        match *path {
            RenderPath::Vanilla => {
                camera
                    .remove::<(
                        Hdr,
                        Bloom,
                        DepthPrepass,
                        DeferredPrepass,
                        ScreenSpaceAmbientOcclusion,
                        Smaa,
                        DistanceFog,
                    )>()
                    // The game's 8-bit gamma back buffer: Rgba8Unorm, blended as stored (frame_space.rs); the interface's
                    // movies are drawn over it and copied back into it (gui.rs, #179).
                    .insert((
                        CameraMainTextureUsages::default().with(TextureUsages::COPY_DST),
                        Tonemapping::None,
                        CompositingSpace::Srgb,
                        game_msaa(),
                        ShadowFilteringMethod::Hardware2x2,
                        // The game's frame effects, the grade among them (frame.rs).
                        crate::render::frame::GameFrameEffects,
                    ));
            }
            RenderPath::Enhanced => {
                // Bevy's own fog for the game's: the same colour and intensity, falling off as the
                // square of the distance as the game's does, and never more than the game's cap
                // (Bevy mixes in its colour's alpha times the falloff).
                match look.fog {
                    Some((colour, intensity, cap)) => camera.insert(DistanceFog {
                        color: Color::srgba(colour.x, colour.y, colour.z, cap),
                        falloff: FogFalloff::ExponentialSquared { density: intensity },
                        ..default()
                    }),
                    None => camera.remove::<DistanceFog>(),
                };
                camera.remove::<(crate::render::frame::GameFrameEffects, CompositingSpace)>();
                camera.insert((
                    Hdr,
                    // Written to outside a viewport (pillarbox.rs).
                    CameraMainTextureUsages::default().with(TextureUsages::COPY_DST),
                    Tonemapping::TonyMcMapface,
                    // The area's glow, its da_bloom's GlowIntensity, at Bevy's natural bloom for 0.25.
                    Bloom {
                        intensity: Bloom::NATURAL.intensity * (look.glow / 0.25).max(0.0),
                        ..Bloom::NATURAL
                    },
                    Msaa::Off,
                    ShadowFilteringMethod::default(),
                    DepthPrepass,
                    DeferredPrepass,
                    ScreenSpaceAmbientOcclusion::default(),
                    Smaa::default(),
                ));
            }
        }
    }
}

/// The area's ambient light: given by the vanilla shader itself, so Bevy's own is only for the
/// stand-in materials; in the enhanced path it is Bevy's, on lightmapped surfaces too, as the
/// game adds it there (until the room's probe lights the area instead).
fn set_ambient(path: Res<RenderPath>, area: Res<AreaLight>, mut ambient: ResMut<GlobalAmbientLight>) {
    if !path.is_changed() && !area.is_changed() {
        return;
    }
    *ambient = match *path {
        RenderPath::Vanilla => GlobalAmbientLight {
            color: Color::WHITE,
            brightness: 0.3,
            affects_lightmapped_meshes: false,
        },
        RenderPath::Enhanced => GlobalAmbientLight {
            color: Color::srgb(area.ambient.x, area.ambient.y, area.ambient.z),
            brightness: 1.0,
            affects_lightmapped_meshes: true,
        },
    };
}

fn show_lights(
    mut commands: Commands,
    path: Res<RenderPath>,
    all: Query<Entity, With<PathLight>>,
    added: Query<Entity, Added<PathLight>>,
    vanilla_suns: Query<Entity, With<crate::render::shadow::VanillaSun>>,
    added_suns: Query<Entity, Added<crate::render::shadow::VanillaSun>>,
) {
    let shown = match *path {
        RenderPath::Vanilla => Visibility::Hidden,
        RenderPath::Enhanced => Visibility::Inherited,
    };
    let targets: Vec<Entity> = if path.is_changed() {
        all.iter().collect()
    } else {
        added.iter().collect()
    };
    for light in targets {
        commands.entity(light).insert(shown);
    }
    // The vanilla path's sun, which only casts the shadows its shaders read, is there on that path alone.
    let shadow_sun = match *path {
        RenderPath::Vanilla => Visibility::Inherited,
        RenderPath::Enhanced => Visibility::Hidden,
    };
    let suns: Vec<Entity> = if path.is_changed() {
        vanilla_suns.iter().collect()
    } else {
        added_suns.iter().collect()
    };
    for sun in suns {
        commands.entity(sun).insert(shadow_sun);
    }
}
