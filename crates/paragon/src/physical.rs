//! The enhanced path lit physically (`PARAGON_LIGHTING=physical`): a spike. The user,
//! 2026-10-17: "Fills & tone mapping are hacks that the OG game relies on too hard"; "We should
//! start with practicals like candles and lamps and windows, but that's probably not enough
//! because these levels were not designed to be physically accurately lit. We may need to add
//! some extra [lights] ourselves, take some artistic liberty to make things look decent".
//!
//! Light is ray traced (Bevy Solari: direct light and its bounces, every frame), so nothing of the
//! game's lighting is kept: no lightmaps, no probes, no fills, no lamps of the level's files, no
//! colour grade. What gives light is what would: the level's fittings (a candle's flame, a
//! lantern, a torch), each a small glowing ball by its kind, and the moon through the windows.
//! The fittings' table and the Circle's moon are elgara-agent's relit levels' (DAOElgaraShaders
//! data/relight.ini at b9bbac0, each number a judgement of the user's in the game): a fitting's
//! light is what a surface a metre off gets of it, falling off as L / (d^2 + r^2), so it is a
//! point of pi L candela here (a surface's colour takes E / pi of the light E falling on it).

use bevy::asset::RenderAssetUsages;
use bevy::camera::CameraMainTextureUsages;
use bevy::mesh::{Indices, VertexAttributeValues};
use bevy::prelude::*;
use bevy::render::render_resource::TextureUsages;
use bevy::solari::prelude::{RaytracingMesh3d, SolariLighting, SolariPlugins};
use std::sync::OnceLock;

/// Whether the enhanced path is lit physically: PARAGON_LIGHTING=physical.
pub fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("PARAGON_LIGHTING").is_ok_and(|v| v.eq_ignore_ascii_case("physical")))
}

pub struct PhysicalPlugin;

impl Plugin for PhysicalPlugin {
    fn build(&self, app: &mut App) {
        if enabled() {
            app.add_plugins(SolariPlugins);
            // In the frame the camera is made Solari's: Solari makes the textures ray
            // reconstruction reads only when it first makes the view's resources (or the view's
            // size changes), so a camera given DLSS a frame later is never denoised.
            #[cfg(feature = "dlss")]
            app.add_systems(Update, denoise.after(crate::render_path::set_up_cameras));
        }
    }
}

/// DLSS's project id for Paragon, made once (NVIDIA asks each application for its own); with the
/// `dlss` feature off, a resource of nothing.
#[cfg(feature = "dlss")]
pub fn dlss_project() -> bevy::anti_alias::dlss::DlssProjectId {
    bevy::anti_alias::dlss::DlssProjectId(bevy::asset::uuid::uuid!("91ec5df1-8ffd-4bbf-8e38-ac6c68ff5443"))
}

#[cfg(not(feature = "dlss"))]
#[derive(Resource)]
pub struct NoDlss;

#[cfg(not(feature = "dlss"))]
pub fn dlss_project() -> NoDlss {
    NoDlss
}

/// The traced light denoised by DLSS's ray reconstruction, where the GPU has it (Solari is made
/// for it: "highly recommended"); it anti-aliases too, so SMAA goes.
#[cfg(feature = "dlss")]
fn denoise(
    mut commands: Commands,
    supported: Option<Res<bevy::anti_alias::dlss::DlssRayReconstructionSupported>>,
    cameras: Query<Entity, Added<SolariLighting>>,
) {
    use bevy::anti_alias::dlss::{Dlss, DlssRayReconstructionFeature, DlssSuperResolutionFeature};
    // PARAGON_DLSS=sr for super resolution alone, =off for none: for finding faults.
    let choice = std::env::var("PARAGON_DLSS").unwrap_or_default();
    for camera in &cameras {
        if choice == "off" {
            continue;
        }
        if choice == "sr" {
            commands
                .entity(camera)
                .remove::<bevy::anti_alias::smaa::Smaa>()
                .insert(Dlss::<DlssSuperResolutionFeature>::default());
            info!("DLSS super resolution on");
            continue;
        }
        if supported.is_some() {
            commands
                .entity(camera)
                .remove::<bevy::anti_alias::smaa::Smaa>()
                .insert(Dlss::<DlssRayReconstructionFeature>::default());
            info!("DLSS ray reconstruction on");
        } else {
            warn!("DLSS ray reconstruction is not supported here; the traced light is not denoised");
        }
    }
}

/// A kind of fitting: a model a room places, known by a part of its name; its light (red, green,
/// blue: what a surface a metre off gets), how far above its place it burns, and the glowing
/// ball's radius. Fire is a wood fire's colour, 1 : 0.475 : 0.15; the lantern and the candle are
/// the Circle's as the user approved it, in the first colour.
pub struct Fitting {
    pub name: &'static str,
    pub light: [f32; 3],
    pub height: f32,
    pub radius: f32,
}

/// The first that matches a model's name is its kind (the candle inside a lantern is the
/// lantern's).
pub const FITTINGS: [Fitting; 7] = [
    Fitting {
        name: "fire_lrg",
        light: [9.6, 4.56, 1.44],
        height: 2.0,
        radius: 0.25,
    },
    Fitting {
        name: "fire_small",
        light: [6.0, 2.85, 0.9],
        height: 0.7,
        radius: 0.12,
    },
    Fitting {
        name: "fire_medium",
        light: [7.2, 3.42, 1.08],
        height: 1.0,
        radius: 0.18,
    },
    Fitting {
        name: "fire_m_ns",
        light: [7.2, 3.42, 1.08],
        height: 1.0,
        radius: 0.18,
    },
    Fitting {
        name: "fire_trch",
        light: [3.6, 1.71, 0.54],
        height: 0.3,
        radius: 0.06,
    },
    Fitting {
        name: "ferlamp",
        light: [3.5, 2.3, 1.0],
        height: 0.0,
        radius: 0.05,
    },
    Fitting {
        name: "fire_cnd",
        light: [0.8, 0.48, 0.2],
        height: 0.0,
        radius: 0.02,
    },
];

/// A light's colour from the table, whose hues were judged by eye in the game's gamma space
/// (elgara-agent: "every number was judged by eye as a gamma-space multiplier"), as linear light
/// of the same strength: its hue turned linear, its brightest channel kept. Taken as linear, the
/// candle's 1 : 0.6 : 0.25 came out yellow ("lamps / candles should be warmer, not this piss
/// yellow", the user, 2026-10-17); linear it is 1 : 0.32 : 0.05, a flame's orange.
pub fn hue_to_linear(light: [f32; 3]) -> [f32; 3] {
    let peak = light.iter().copied().fold(0.0f32, f32::max).max(1e-6);
    let f = |c: f32| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    light.map(|c| f(c / peak) * peak)
}

/// The kind of fitting a model is, as its place in FITTINGS.
pub fn kind_of(model: &str) -> Option<usize> {
    let lower = model.to_ascii_lowercase();
    FITTINGS.iter().position(|f| lower.contains(f.name))
}

/// One kind's fittings in a room as one glowing mesh: a ball at each place (in the room's space),
/// its emissive radiance such that a ball (a sphere of radius r sends pi r^2 L candela) is a point
/// of pi L candela, L the fitting's light. One mesh a kind and room, not one a flame: with a
/// light a flame (the Circle's 259 and its 24 windows) Solari under DLSS lost the GPU (issue #1).
pub fn fittings_mesh(
    fitting: &Fitting,
    places: &[Vec3],
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) -> (Mesh3d, MeshMaterial3d<StandardMaterial>, RaytracingMesh3d) {
    let ball = Sphere::new(fitting.radius)
        .mesh()
        .ico(1)
        .expect("an icosphere of one subdivision")
        .with_generated_tangents()
        .expect("a sphere's tangents");
    let mut mesh = ball.clone().translated_by(places[0]);
    for at in &places[1..] {
        mesh.merge(&ball.clone().translated_by(*at))
            .expect("balls of one layout");
    }
    let mesh = meshes.add(mesh);
    let [r, g, b] = hue_to_linear(fitting.light).map(|l| l / (fitting.radius * fitting.radius));
    let material = materials.add(StandardMaterial {
        base_color: Color::BLACK,
        emissive: LinearRgba::rgb(r, g, b),
        unlit: true,
        ..default()
    });
    (Mesh3d(mesh.clone()), MeshMaterial3d(material), RaytracingMesh3d(mesh))
}

/// The night sky seen through a window's glass, as radiance behind its emissive mask: the user's
/// silver-blue (elgara-agent's tint of the Circle's glass, 0.78 : 0.9 : 1.15; "window should also
/// be silver-blue"), at a strength first set by eye, a few candles' light a window.
pub const WINDOW_SKY: LinearRgba = LinearRgba::rgb(0.78 * 6.0, 0.9 * 6.0, 1.15 * 6.0);

/// A level's own light where the fittings do not make it: the Circle's moon through its windows
/// (elgara-agent's beam, in its colour as a light and the way it travels, in the game's space).
pub fn moon(level: &str) -> Option<(Vec3, Vec3)> {
    match level.to_ascii_lowercase().as_str() {
        "lak303d" => Some((Vec3::new(0.2, 0.25, 0.36), Vec3::new(0.7, 0.4, -0.4))),
        _ => None,
    }
}

/// The moon as Solari's directional light, under the level's root (the game's axes): its
/// illuminance pi times its brightest channel, so a surface takes E / pi of it as the light.
pub fn moon_light(colour: Vec3, travels: Vec3) -> (DirectionalLight, Transform) {
    let peak = colour.max_element().max(1e-4);
    let hue = colour / peak;
    (
        DirectionalLight {
            color: Color::linear_rgb(hue.x, hue.y, hue.z),
            illuminance: std::f32::consts::PI * peak,
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::default().looking_to(travels.normalize(), Vec3::Z),
    )
}

/// The level's mesh as Solari takes it for tracing: exactly a position, a normal, a first set of
/// coordinates and a tangent, as a list of triangles by u32 indices. None for one that cannot be
/// (a skinned part's joints and weights, a mesh without tangents).
pub fn traceable(mesh: &Mesh) -> Option<Mesh> {
    let mut out = Mesh::new(mesh.primitive_topology(), RenderAssetUsages::RENDER_WORLD);
    for attribute in [
        Mesh::ATTRIBUTE_POSITION,
        Mesh::ATTRIBUTE_NORMAL,
        Mesh::ATTRIBUTE_UV_0,
        Mesh::ATTRIBUTE_TANGENT,
    ] {
        out.insert_attribute(attribute, mesh.attribute(attribute)?.clone());
    }
    if mesh.attribute(Mesh::ATTRIBUTE_JOINT_INDEX).is_some() {
        return None;
    }
    let indices = match mesh.indices()? {
        Indices::U32(i) => i.clone(),
        Indices::U16(i) => i.iter().map(|&i| u32::from(i)).collect(),
    };
    out.insert_indices(Indices::U32(indices));
    if !matches!(
        mesh.attribute(Mesh::ATTRIBUTE_POSITION),
        Some(VertexAttributeValues::Float32x3(_))
    ) {
        return None;
    }
    Some(out)
}

/// The enhanced camera's parts for Solari: it draws into a texture it can write, with no
/// multisampling.
pub fn camera_parts() -> (SolariLighting, CameraMainTextureUsages, Msaa) {
    (
        // ReSTIR (samples reused between pixels and frames) where PARAGON_RESTIR says so: Bevy's
        // example leaves it off under DLSS's ray reconstruction.
        SolariLighting {
            restir: std::env::var_os("PARAGON_RESTIR").is_some(),
            ..default()
        },
        CameraMainTextureUsages::default().with(TextureUsages::STORAGE_BINDING),
        Msaa::Off,
    )
}
