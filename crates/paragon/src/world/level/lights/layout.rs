use crate::render::frame_space::vanilla_gamma_enabled;
use crate::render::lights::{uniform_rgb, uniform_rgb_in_mode};
use crate::vector::ToCore;
use crate::world::level::quat;
use bevy::prelude::*;
use paragon_assets::{Index, Layout, LevelLayout, Room};
use paragon_core::rendering::lights::manager::{Flicker, NewLight};
use paragon_core::rendering::lights::node::{Domain, LightKind, PointLight, SceneLight};

/// A lamp of the level, from a room's layout, in the level's space (the game's, Z up); the room whose layout placed it.
#[derive(Clone)]
pub(crate) struct LevelLamp {
    pub(crate) at: Vec3,
    pub(crate) colour: Vec3,
    pub(crate) radius: f32,
    /// The blueprint's Version (+0x197), the second key of the choosing rank.
    pub(crate) version: u8,
    /// Whether the blueprint is static: a static lamp competes for the static places, any other for the dynamic ones.
    pub(crate) is_static: bool,
    pub(crate) room: Option<i32>,
    /// The blueprint's IntensityVariation, period and period delta (bp+0x148, +0x14C, +0x150): it flickers only when
    /// the variation is above 0.
    pub(crate) flicker: Flicker,
}

impl LevelLamp {
    /// A layout's lamp placed at `at` (the level's space) by the room `room`: the blueprint's colour, radius
    /// (bp+0x140), Version (bp+0x15D), staticness and flicker values (bp+0x148, +0x14C, +0x150), as
    /// `ObjectNodePointLightBlueprint::Instantiate` (0x0055FAC0) copies them to its node (0x0055FB0C-0x0055FB47).
    pub(crate) fn of(lamp: &paragon_assets::Lamp, at: Vec3, room: Option<i32>) -> Self {
        Self {
            at,
            colour: Vec3::from_array(lamp.colour),
            radius: lamp.radius,
            version: lamp.version,
            is_static: lamp.is_static,
            room,
            flicker: Flicker {
                variation: lamp.variation,
                period: lamp.period,
                period_delta: lamp.period_delta,
            },
        }
    }

    /// The lamp's node as its layout model brings it into the scene. Not occludable: the reader gives no lamp's MMHID,
    /// which a light subset lists, and no shipped layout lamp is occludable (DAOLib's census of the install's room
    /// layouts).
    pub(super) fn node(&self, domain: Domain) -> NewLight {
        let colour = self.colour.extend(1.0).to_array();
        NewLight {
            light: SceneLight::new(
                LightKind::Point(PointLight::new(colour, self.radius, self.is_static, self.version)),
                self.at.core(),
                domain,
                self.room,
            ),
            flicker: self.flicker,
        }
    }
}

/// A layout lamp at the GPU boundary. The manager keeps the authored colour for scoring.
pub(in crate::world::level) fn draw_lamp(lamp: &LevelLamp) -> crate::render::material::static_mesh::PointLight {
    let mut light = crate::world::level::loader::gpu_lamp(lamp);
    light.colour = uniform_rgb(light.colour);
    light
}

/// DAO stores one quadratic form per channel, evaluated on (normal.xyz, 1). Decode each
/// channel's spherical mean (Mww + trace(Mxyz)/3) and preserve its relative directional lobes.
/// The gamma-era bake has no colour-space metadata, and decoding each signed coefficient
/// independently would change the directions and cancellation represented by the matrix.
pub(super) fn probe_irradiance(mut coefficients: [f32; 48], vanilla_gamma: bool) -> [f32; 48] {
    if !vanilla_gamma {
        let (rgb, _) = coefficients.as_chunks_mut::<16>();
        let mean = Vec3::from_array(std::array::from_fn(|i| {
            let m = &rgb[i];
            m[15] + (m[0] + m[5] + m[10]) / 3.0
        }));
        let linear = uniform_rgb_in_mode(mean, false);
        for (m, (mean, linear)) in rgb.iter_mut().zip(mean.to_array().into_iter().zip(linear.to_array())) {
            let scale = if mean == 0.0 { 1.0 / 12.92 } else { linear / mean };
            for coefficient in m {
                *coefficient *= scale;
            }
        }
    }
    coefficients
}

/// A light probe of the level, from a room's layout, in the level's space, and the room whose layout placed it.
#[derive(Clone)]
pub(crate) struct LevelProbe {
    pub(crate) at: Vec3,
    pub(crate) irradiance: [f32; 48],
    /// Its reflection cube's file.
    pub(in crate::world::level) cube: String,
    pub(crate) room: Option<i32>,
}

/// The layout's light subsets (`LvlLightSubsetList`, field 3800) as the manager reads them: light ids, -1 the sun's way
/// in.
pub(in crate::world::level) fn light_subsets(layout: &LevelLayout) -> Vec<Vec<i32>> {
    let id = |entry: &u32| i32::from_ne_bytes(entry.to_ne_bytes());
    layout
        .light_subsets
        .iter()
        .map(|subset| subset.iter().map(id).collect())
        .collect()
}

/// A room's layout: its lamps, ambient light and probes, in the level's space; and its figures'
/// lights (`fills`): a room's `_lc` layout, the far-off lights of a reach of 1000 m that light
/// figures alone (playerlight1 to 3 in the Circle, MMHNodeLightAffectDomain 1; elgara-agent's
/// notes: the level's lamps never light figures, these do), told apart by that domain (2 the
/// level's; lib-agent-2: amn100d's _lc has a figures' light of 8 m too).
pub(in crate::world::level) fn room_lights(
    install: &Index,
    room: &Room,
    room_id: Option<i32>,
    lamps: &mut Vec<LevelLamp>,
    fills: &mut Vec<LevelLamp>,
    probes: &mut Vec<LevelProbe>,
) -> Option<Vec3> {
    let (at, turn) = room.transform();
    let room_matrix = Mat4::from_rotation_translation(quat(turn), Vec3::from_array(at));
    let mut ambient = None;
    let mut file = String::new();
    for placed in room.models().iter().filter(|m| {
        m.file
            .as_bytes()
            .last_chunk::<3>()
            .is_some_and(|suffix| suffix.eq_ignore_ascii_case(b"_ll") || suffix.eq_ignore_ascii_case(b"_lc"))
    }) {
        placed.file.as_str().clone_into(&mut file);
        file.push_str(".mmh");
        let Ok(layout) = install.read(&file).and_then(|b| Layout::parse(&b)) else {
            continue;
        };
        let matrix = room_matrix
            * Mat4::from_scale_rotation_translation(
                Vec3::splat(placed.scale),
                quat(placed.turn),
                Vec3::from_array(placed.at),
            );
        for lamp in &layout.lamps {
            let at = matrix.transform_point3(Vec3::from_array(lamp.at));
            debug!(
                "{}: lamp {} (domain {}) at {at:?}, colour {:?}, radius {}",
                placed.file, lamp.name, lamp.affect_domain, lamp.colour, lamp.radius
            );
            (if lamp.affect_domain == 1 {
                &mut *fills
            } else {
                &mut *lamps
            })
            .push(LevelLamp::of(lamp, at, room_id));
        }
        // Every probe stays (0x0058E725): an inline list is taken as it is, even all zeros (a cube and a black
        // ambient). A probe without one (the .mtx it names, 0x0055FCB0) is not read yet: no shipped layout has one.
        let vanilla_gamma = vanilla_gamma_enabled();
        probes.reserve(layout.probes.len());
        for probe in layout.probes {
            probes.push(LevelProbe {
                at: matrix.transform_point3(Vec3::from_array(probe.at)),
                irradiance: probe_irradiance(probe.irradiance, vanilla_gamma),
                cube: probe.cube,
                room: room_id,
            });
        }
        ambient = ambient.or(layout.ambient.map(Vec3::from_array));
    }
    ambient
}

/// PARAGON_AMBIENT="r,g,b": the ambient colour in place of the room layouts' own.
pub fn ambient_override() -> Vec3 {
    std::env::var("PARAGON_AMBIENT")
        .ok()
        .and_then(|s| {
            let mut channels = s.split(',').filter_map(|v| v.trim().parse().ok());
            let colour = Vec3::new(channels.next()?, channels.next()?, channels.next()?);
            channels.next().is_none().then_some(colour)
        })
        .unwrap_or(Vec3::ZERO)
}
