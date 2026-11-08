//! What a level's meshes are drawn with and how the camera is set up (dev/FEASIBILITY.md, "Decisions"): the game's shaders
//! ported family by family, each mesh carrying its [`Vanilla`] material ([`PathMaterials`]), which is put on the entity as
//! the mesh's `MeshMaterial3d` (the game's shader where its family is ported, a Bevy stand-in otherwise), and the camera
//! made the game's: its 8-bit gamma frame, forward, no tonemapping.

use crate::render::material::DaoStatic;
use bevy::camera::{CameraMainTextureUsages, CompositingSpace};
use bevy::light::ShadowFilteringMethod;
use bevy::prelude::*;
use bevy::render::render_resource::TextureUsages;
use bevy::render::view::{Msaa, Tonemapping};

pub struct RenderPathPlugin;

impl Plugin for RenderPathPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<AreaLight>()
            .init_resource::<AreaLook>()
            // The area's ambient light is given by the vanilla shader itself, so Bevy's own is only for the stand-in
            // materials.
            .insert_resource(GlobalAmbientLight {
                color: Color::WHITE,
                brightness: 0.3,
                affects_lightmapped_meshes: false,
            })
            .add_systems(Update, (apply_materials, set_up_cameras));
    }
}

/// The light an area gives every surface in it, as the game's files say: its ambient colour
/// (g_vLightParams[4], in the game's gamma space).
#[derive(Resource, Clone, Copy, Default, Debug)]
pub struct AreaLight {
    pub ambient: Vec3,
}

/// What a level's layout (`<level>.arl`) says of its look: the sun, the fog, the
/// sky and the water. In the game's terms: colours in its gamma space, the sun's direction the way its light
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

/// A mesh's material.
#[derive(Component, Clone, Debug)]
pub struct PathMaterials {
    pub vanilla: Vanilla,
    /// The mesh's row of the static materials' storage buffer (`StaticInstance`), set as its `MeshTag`.
    pub instance: Option<u32>,
}

/// A mesh's Bevy lightmap, on the entity as `Lightmap` only where Bevy reads it: the stand-in materials. The game's ported
/// shaders bind the lightmap themselves, and Bevy makes a mesh bind group per lightmap and metadata slab every frame
/// (`prepare_mesh_bind_groups`, 4 to 5 ms of the render thread in Eamon's hall).
#[derive(Component, Clone)]
pub struct PathLightmap(pub bevy::pbr::Lightmap);

/// The camera the game is drawn with (extracted: the distortion mask draws for it, distortion_mask.rs).
#[derive(Component, bevy::render::extract_component::ExtractComponent, Clone)]
#[extract_app(bevy::render::RenderApp)]
pub struct PathCamera;

/// Puts each mesh's material on its entity as the `MeshMaterial3d` of its kind, as it is given or changed.
fn apply_materials(
    mut commands: Commands,
    added: Query<(Entity, &PathMaterials), Changed<PathMaterials>>,
    lightmaps: Query<&PathLightmap>,
) {
    for (entity, materials) in &added {
        let lightmap = lightmaps.get(entity).ok();
        let mut entity = commands.entity(entity);
        match lightmap {
            Some(PathLightmap(lightmap)) if matches!(materials.vanilla, Vanilla::Standard(_)) => {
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
        match &materials.vanilla {
            Vanilla::Static(m) => entity.insert(MeshMaterial3d(m.clone())),
            Vanilla::Character(m) => entity.insert(MeshMaterial3d(m.clone())),
            Vanilla::Terrain(m) => entity.insert(MeshMaterial3d(m.clone())),
            Vanilla::Sky(m) => entity.insert(MeshMaterial3d(m.clone())),
            Vanilla::Clouds(m) => entity.insert(MeshMaterial3d(m.clone())),
            Vanilla::Vista(m) => entity.insert(MeshMaterial3d(m.clone())),
            Vanilla::Distortion(m) => entity.insert(crate::render::distortion_mask::DistortionDraw(m.clone())),
            Vanilla::Water(m) => entity.insert(MeshMaterial3d(m.clone())),
            Vanilla::FlowingWater(m) => entity.insert(MeshMaterial3d(m.clone())),
            Vanilla::Lava(m) => entity.insert(MeshMaterial3d(m.clone())),
            Vanilla::Tree(m) => entity.insert(MeshMaterial3d(m.clone())),
            Vanilla::Standard(m) => entity.insert(MeshMaterial3d(m.clone())),
        };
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

/// The game's LDR frame, forward, no tonemapping.
fn set_up_cameras(mut commands: Commands, added: Query<Entity, Added<PathCamera>>) {
    for camera in &added {
        // The game's 8-bit gamma back buffer: Rgba8Unorm, blended as stored (frame_space.rs); the interface's
        // movies are drawn over it and copied back into it (gui.rs, #179).
        commands.entity(camera).insert((
            CameraMainTextureUsages::default().with(TextureUsages::COPY_DST),
            Tonemapping::None,
            bevy::render::view::DebandDither::Disabled,
            CompositingSpace::Srgb,
            game_msaa(),
            ShadowFilteringMethod::Hardware2x2,
            // The game's frame effects, the grade among them (frame.rs).
            crate::render::frame::GameFrameEffects,
        ));
    }
}
