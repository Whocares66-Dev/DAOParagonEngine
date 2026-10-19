//! The sun's shadows on the vanilla path (issue: shadows). What the game does, as read in
//! DAOElgaraShaders (dev/NOTES.md, src/LevelShadows.h's head, and elgara-agent's trace of the
//! engine's shadow pass, relayed 2026-10-19):
//!
//! - Two parallel-split maps of the sun, a near one to 10 m and a far one to 30 m
//!   (kShadowMaps_SetPartitions 0x00455580), 512 or 1024 a side by the shadow quality.
//! - Only figures and what they carry (weapons) are drawn into them (pssmmesh.vsh and
//!   pssmskinmesh.vsh, pssm.psh writing the depth). The level, buildings and trees are not (the
//!   pssmtree* shaders exist and never draw); what a building shades is in the lightmaps' alpha.
//! - They are read by the level's shaders (static1 and its variants, prop1, terrain1 to 3,
//!   spt_branch and spt_fronds, the face's bssrdf), not by the figures' own (ch1*, hair, eyes:
//!   no sampler for them in the listings), which is why a figure shades the ground and a wall but
//!   not itself or another figure.
//!
//! Stand-ins, until the engine's fit and filter are read (asked of elgara-agent and lib-agent-2):
//! the maps are Bevy's cascades of a shadow-only sun (two of them, to 10 m and 30 m from the
//! eye, fitted to the view and not to the figures), 1024 a side, filtered by Bevy's 2x2 hardware
//! compare in place of the game's four and five taps, and the far map fades out over the last
//! quarter of its reach as g_vShadowData[7].w and [8] do. The shaders' use of the result (the
//! shadow factor, the lightmap's darkening) is the listings'.
//!
//! The enhanced path keeps Bevy's own shadows: its sun is a cascaded directional light casting
//! from every mesh, with the PBR materials.

use crate::level::{DrawnAs, Player};
use crate::render_path::RenderPath;
use bevy::light::{CascadeShadowConfigBuilder, DirectionalLightShadowMap, NotShadowCaster};
use bevy::prelude::*;

/// The vanilla path's near and far maps reach, in metres (kShadowMaps_SetPartitions).
pub const NEAR_REACH: f32 = 10.0;
pub const FAR_REACH: f32 = 30.0;
/// The map's side in texels (the engine's global 0x00BF20C4: 512 or 1024 by quality).
const MAP_SIZE: usize = 1024;

pub struct SunShadowPlugin;

impl Plugin for SunShadowPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PostUpdate, (classify, apply).chain());
    }
}

/// The sun of the vanilla path: a light that gives no light, there for its shadow maps, which the
/// level's shaders read.
#[derive(Component)]
pub struct VanillaSun;

/// A mesh that is a figure or carried by one: it casts the sun's shadow on the vanilla path.
#[derive(Component)]
struct Figure;

/// A mesh that is not: on the vanilla path it casts none.
#[derive(Component)]
struct Scenery;

/// A mesh of the sky dome, which casts on neither path (it is about the eye, and would shade the world).
#[derive(Component)]
struct Dome;

/// The sun that casts the vanilla path's shadows, pointing along `direction` (the game's axes).
pub fn vanilla_sun(direction: Vec3) -> impl Bundle {
    (
        Name::new("sun (shadows)"),
        DirectionalLight {
            color: Color::BLACK,
            illuminance: 1.0,
            shadow_maps_enabled: true,
            ..default()
        },
        CascadeShadowConfigBuilder {
            num_cascades: 2,
            first_cascade_far_bound: NEAR_REACH,
            maximum_distance: FAR_REACH,
            overlap_proportion: 0.1,
            ..default()
        }
        .build(),
        Transform::default().looking_to(direction.normalize_or(Vec3::NEG_Z), Vec3::Z),
        VanillaSun,
    )
}

/// Sorts each new mesh into figures and scenery, by whether a creature (or the hero) is above it.
fn classify(
    mut commands: Commands,
    meshes: Query<Entity, (With<Mesh3d>, Without<Figure>, Without<Scenery>)>,
    parents: Query<&ChildOf>,
    figures: Query<(), Or<(With<DrawnAs>, With<Player>)>>,
    domes: Query<(), With<crate::sky::SkyDome>>,
) {
    for mesh in &meshes {
        let figure = figures.contains(mesh) || parents.iter_ancestors(mesh).any(|a| figures.contains(a));
        if figure {
            commands.entity(mesh).insert(Figure);
        } else if parents.iter_ancestors(mesh).any(|a| domes.contains(a)) {
            commands.entity(mesh).insert((Scenery, Dome, NotShadowCaster));
        } else {
            commands.entity(mesh).insert(Scenery);
        }
    }
}

/// On the vanilla path the scenery casts nothing; on the enhanced, everything does.
fn apply(
    mut commands: Commands,
    path: Res<RenderPath>,
    mut map: ResMut<DirectionalLightShadowMap>,
    all: Query<Entity, (With<Scenery>, Without<Dome>)>,
    added: Query<Entity, (Added<Scenery>, Without<Dome>)>,
) {
    if path.is_changed() {
        map.size = match *path {
            RenderPath::Vanilla => MAP_SIZE,
            RenderPath::Enhanced => 2048,
        };
    }
    let targets: Vec<Entity> = if path.is_changed() {
        all.iter().collect()
    } else {
        added.iter().collect()
    };
    for entity in targets {
        match *path {
            RenderPath::Vanilla => commands.entity(entity).insert(NotShadowCaster),
            RenderPath::Enhanced => commands.entity(entity).remove::<NotShadowCaster>(),
        };
    }
}
