//! The level's lamps, probes and ambient light as its rooms' layouts give them, and the lights an object of the
//! level is given.

use crate::render::lamp_flicker::{LampFlicker, LampSlot};
use crate::render::render_path::AreaLook;
use crate::vector::ToCore;
use crate::world::level::quat;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use daolib_sys::{Index, Layout, LevelLayout, Room};
use paragon_core::rendering::light_group::LightLimits;

/// The level's lamps and probes, kept for what is placed on it after (an area's objects), which
/// the vanilla path's prop shader lights as it does the level's own props.
#[derive(Resource)]
pub struct LevelLights {
    pub(super) lamps: Vec<LevelLamp>,
    pub(crate) probes: Vec<LevelProbe>,
    /// The area's figure lights (its rooms' _lc layouts, affect domain 1): what lights a figure.
    pub(crate) fills: Vec<LevelLamp>,
    /// Each room's EnvRoomLightVisList (3164), which CRoom::vfunction4 (0x005D3C73) reads into the room's +0xC0:
    /// the rooms its lights reach besides its own (the room test, 0x0053D210).
    pub(crate) light_vis: HashMap<i32, Vec<i32>>,
    /// Each room's dynamic shadow (EnvRoomDynShadowEnabled, DynamicShadowVectorGame), which a room level's shadows
    /// follow from the controlled creature's room (render/shadow.rs `steer_sun`).
    pub(crate) shadow_rooms: HashMap<i32, paragon_core::rendering::light::DynShadow>,
    /// Whether the figures' sun follows the cell's light subset (EnvAreaSunlightCanBeOccludedChar, 3148), and
    /// the subsets (LvlLightSubsetList, 3800), one that lets the sun in starting with -1 (`set_sun_of`, 0x00462470).
    pub(crate) sun_occluded_char: bool,
    pub(crate) sun_subsets: Vec<Vec<u32>>,
    /// The sun's colour on figures (EnvAreaSunlightColorChar), which their share of it scales; none in a room level.
    /// and its direction (the figures' sun direction, manager +0xF0).
    pub(crate) sun_char: Option<(Vec3, Vec3)>,
    /// Each probe's reflection cube, as the loader made it; the black cube for one with none.
    pub(crate) probe_cubes: Vec<Handle<Image>>,
    /// default_blackcubemap.dds, the cube a light state falls back to with no probe (0x0046B80F-0x0046B8F9).
    pub(crate) black_cube: Handle<Image>,
    /// Each light list's limit by the graphics detail (`ApplyQuality` 0x00462210, from the manager's constructor 0x00464BE0).
    pub(crate) limits: LightLimits,
}

impl LevelLights {
    /// A level lit by figure lamps alone, with no probe, sun or room list: what a test of the figures' light choice
    /// stands its meshes in.
    #[cfg(test)]
    pub(crate) fn of_fills(fills: Vec<LevelLamp>, limits: LightLimits) -> Self {
        Self {
            lamps: Vec::new(),
            probes: Vec::new(),
            fills,
            light_vis: HashMap::default(),
            shadow_rooms: HashMap::default(),
            sun_occluded_char: false,
            sun_subsets: Vec::new(),
            sun_char: None,
            probe_cubes: Vec::new(),
            black_cube: Handle::default(),
            limits,
        }
    }

    /// A lamp of the level by its index.
    pub(crate) fn lamp(&self, i: usize) -> Option<&LevelLamp> {
        self.lamps.get(i)
    }

    /// The lamps a loader takes for figures: the level's, then the fills, from `fills_from`.
    pub(super) fn lamps_and_fills(&self) -> (Vec<LevelLamp>, usize) {
        let mut all = self.lamps.clone();
        let from = all.len();
        all.extend(self.fills.iter().cloned());
        (all, from)
    }

    /// What lights a figure at a place (the game's space) as it is first drawn: the fills and the probe
    /// ChooseForMoving would give a body of a metre and a half there in its room (figure_light.rs, which
    /// chooses them again each frame as it moves), their indices from `fills_from` in the loader's lamps;
    /// the ambient.
    pub(super) fn for_figure(&self, at: Vec3, ambient: Vec3, fills_from: usize) -> ObjectLighting {
        let room = crate::movement::ground::current().and_then(|g| g.room_at(at.to_array()));
        let mut lamps: Vec<usize> = crate::render::figure_light::best_fills(self, at, 1.5, room)
            .into_iter()
            .map(|i| fills_from + i)
            .collect();
        lamps.sort_unstable();
        ObjectLighting {
            lamps,
            ambient,
            probe: crate::render::figure_light::best_probe(self, at, room),
            owner_prop: false,
        }
    }

    /// What lights an object of that centre and radius (the game's space): the lamps that reach
    /// it and the probe, as ChooseForLevel gives a level's prop them in the object's room, and the
    /// ambient. A game object's room is `CCObject::UpdateRoom` (0x00695D70): `RoomAt` of its place raised by its height
    /// (`GetHeight`, vtable 0x1B0: a placeable's +0x6C8, a creature's appearance height); the callers give a metre above the place.
    /// INFERRED: the object's room (its slot +0x6C) is the room under its middle, as a
    /// figure's is cast.
    pub(super) fn for_object(&self, centre: Vec3, radius: f32, ambient: Vec3) -> ObjectLighting {
        let room = crate::movement::ground::current().and_then(|g| g.room_at(centre.to_array()));
        let (lamps, probe) = level_choice(
            &self.lamps,
            &self.probes,
            &self.light_vis,
            LevelBody {
                centre,
                radius,
                room,
                kind: paragon_core::rendering::light_choice::RENDERABLE_MESH,
                owner_prop: false,
            },
            self.limits,
        );
        ObjectLighting {
            lamps,
            ambient,
            probe,
            owner_prop: false,
        }
    }
}

/// A lamp of the level, from a room's layout, in the level's space (the game's, Z up); the room whose layout
/// placed it, where the layout's room list names that room.
#[derive(Clone)]
pub(crate) struct LevelLamp {
    pub(crate) name: String,
    pub(crate) at: Vec3,
    pub(crate) colour: Vec3,
    pub(crate) radius: f32,
    /// The blueprint's Version (+0x197), the second key of the choosing sort.
    pub(crate) version: u8,
    pub(crate) room: Option<i32>,
    /// The blueprint's IntensityVariation, period and period delta (bp+0x148, +0x14C, +0x150): it flickers only when the
    /// variation is above 0 (render/lamp_flicker.rs).
    pub(crate) variation: f32,
    pub(crate) period: f32,
    pub(crate) period_delta: f32,
}

impl LevelLamp {
    /// A layout's lamp placed at `at` (the level's space) by the room `room`: the blueprint's colour, radius
    /// (bp+0x140), Version (bp+0x15D) and flicker values (bp+0x148, +0x14C, +0x150), as
    /// `ObjectNodePointLightBlueprint::Instantiate` (0x0055FAC0) copies them to its node (0x0055FB0C-0x0055FB47).
    pub(crate) fn of(lamp: &daolib_sys::Lamp, at: Vec3, room: Option<i32>) -> Self {
        Self {
            name: lamp.name.clone(),
            at,
            colour: Vec3::from_array(lamp.colour),
            radius: lamp.radius,
            version: lamp.version,
            room,
            variation: lamp.variation,
            period: lamp.period,
            period_delta: lamp.period_delta,
        }
    }
}

/// A light probe of the level, from a room's layout, in the level's space, and the room whose layout placed it.
#[derive(Clone)]
pub(crate) struct LevelProbe {
    pub(crate) at: Vec3,
    pub(crate) irradiance: [f32; 48],
    /// Its reflection cube's file.
    pub(super) cube: String,
    pub(crate) room: Option<i32>,
}

/// The light the engine gives one object: up to three lamps of the level's, its room's ambient, and
/// for a prop the nearest probe's irradiance.
pub(super) struct ObjectLighting {
    pub(super) lamps: Vec<usize>,
    pub(super) ambient: Vec3,
    pub(super) probe: Option<usize>,
    /// The owner object's flag 0x10000 (ChooseLightsOf 0x004654E0 hands ChooseForLevel the ambient group only for an
    /// owner that has it, 0x00465533): set on an Object by each of its mesh nodes whose material's render class has
    /// "prop" (0x0055A050, class bit 0x10000000 -> flag 0x10000 through slot 0x9C of the Object), which only prop.mat's
    /// semantics have. A static shader's `ambient` is the area's only where this is set, for every mesh of the model:
    /// [`Loader::owner_prop`], set by the model's spawn.
    pub(super) owner_prop: bool,
}

/// A level renderable as [`level_choice`] lights it: its bounding sphere and room, its kind (the renderable's slot
/// +0x1C, core's `RENDERABLE_MESH` or `RENDERABLE_CLOTH`) and whether its model's Object has the prop flag
/// (`ObjectLighting::owner_prop`), the last two what `ChooseLightsOf` (0x004654E0) reads.
pub(super) struct LevelBody {
    pub(super) centre: Vec3,
    pub(super) radius: f32,
    pub(super) room: Option<i32>,
    pub(super) kind: u32,
    pub(super) owner_prop: bool,
}

/// The lamps and the probe the engine gives an object whose bounds are a sphere: what its new light state holds after
/// its first `ChooseForLevel` (0x00464310, core's `choose_for_level`), at once as a new state has seen no layout stamp.
/// The lamps are those that reach it, `limits.statics` at most: the level's static list's limit (+0x24, `ApplyQuality`
/// 0x00462210), three above graphics detail 0 and one at it (the captured Static1 draws bind three, b1 to b3; [9] to [12]
/// are the two dynamic lights, an effect's, switched by b0); the probe the best scored of those in its room.
///
/// Chosen once, as the object is drawn: a later frame's choice (afresh where the manager's lights or layout stamp
/// changes, or each frame for an object whose slot +0x78 answers false) is from the same layout lamps and probes for
/// the same bounds, to the same. Its dynamic group is
/// vfx/lights.rs's, its ambient group [`best_ambient`]; the sun share it eases is not kept here, the Static1 material
/// holding the whole sun.
pub(super) fn level_choice(
    lamps: &[LevelLamp],
    probes: &[LevelProbe],
    light_vis: &HashMap<i32, Vec<i32>>,
    body: LevelBody,
    limits: LightLimits,
) -> (Vec<usize>, Option<usize>) {
    let LevelBody {
        centre,
        radius,
        room,
        kind,
        owner_prop,
    } = body;
    // `ChooseLightsOf` (0x004654E0): a level's mesh or cloth carries no moving flag (a figure's meshes are
    // figure_light.rs's), so it is the level's choice, a prop's where its model's Object has the flag.
    let owner_flags = if owner_prop {
        paragon_core::rendering::light_choice::OWNER_PROP
    } else {
        0
    };
    let Some(paragon_core::rendering::light_choice::LightsChoice::Level { prop }) =
        paragon_core::rendering::light_choice::choose_lights_of(kind, 0, owner_flags)
    else {
        return (Vec::new(), None);
    };
    // Reach = the lamp's radius + the chunk's MeshBoundsSphere radius (unscaled), the room test of the object's room (its
    // slot +0x6C). The visible-light table only filters CanBeOccluded lamps, which no vanilla layout lamp is.
    let statics = crate::render::figure_light::candidates(lamps, light_vis, centre, radius, room);
    let probes = paragon_core::rendering::light_choice::probe_candidates(
        probes.iter().map(|p| (p.at.core(), p.room)),
        |r| light_vis.get(&r).map(Vec::as_slice),
        centre.core(),
        room,
    );
    let mut state = paragon_core::rendering::light_choice::LevelLight::new(limits);
    paragon_core::rendering::light_choice::choose_for_level(
        &mut state,
        Default::default(),
        paragon_core::rendering::light_choice::LevelCandidates {
            statics: &statics,
            probes: &probes,
            ..Default::default()
        },
        paragon_core::rendering::light_choice::LevelSun {
            occludable: false,
            subset: None,
            direction: paragon_core::math::Vec3::ZERO,
            colour: paragon_core::math::Vec3::ZERO,
        },
        true,
        prop,
        0.0,
    );
    let mut chosen: Vec<usize> = state.statics.slots().iter().map(|slot| slot.id).collect();
    chosen.sort_unstable();
    (chosen, state.probes.slots().first().map(|slot| slot.id))
}

/// A room's layout: its lamps, ambient light and probes, in the level's space; and its figures'
/// lights (`fills`): a room's `_lc` layout, the far-off lights of a reach of 1000 m that light
/// figures alone (playerlight1 to 3 in the Circle, MMHNodeLightAffectDomain 1; elgara-agent's
/// notes: the level's lamps never light figures, these do), told apart by that domain (2 the
/// level's; lib-agent-2: amn100d's _lc has a figures' light of 8 m too).
pub(super) fn room_lights(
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
    for placed in room.models().iter().filter(|m| {
        let file = m.file.to_ascii_lowercase();
        file.ends_with("_ll") || file.ends_with("_lc")
    }) {
        let Ok(layout) = install
            .read(&format!("{}.mmh", placed.file))
            .and_then(|b| Layout::parse(&b))
        else {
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
        for probe in &layout.probes {
            probes.push(LevelProbe {
                at: matrix.transform_point3(Vec3::from_array(probe.at)),
                irradiance: probe.irradiance,
                cube: probe.cube.clone(),
                room: room_id,
            });
        }
        ambient = ambient.or(layout.ambient.map(Vec3::from_array));
    }
    ambient
}

/// What a level's layout says of its look: its sun (a terrain level's), its fog (the
/// atmosphere's AtmoFogColor, AtmoFogIntensity and AtmoFogCap, where the intensity is not 0) and its
/// sky and water.
pub(super) fn area_look(layout: &LevelLayout) -> AreaLook {
    // The sun as the engine's LightManager gives it (core's `ShadowDirection::get_sun`, GetSun 0x004625D0, which
    // `BeginUpdate` 0x00462800 calls each frame; lib-agent-2, #78): a terrain level's direction as stored, SunlightColor
    // on level meshes and SunlightColorChar on figures, black or not. A room level's is black on both, whatever its .arl
    // stores, so it is none here; its way, the manager's shadow way, is shadow.rs's. The figures' fade to 0.1 in a
    // terrain level's rooms that occlude characters (CanBeOccludedChar) is figure_light.rs's.
    let sun_layout = paragon_core::rendering::light::SunLayout::Terrain(paragon_core::rendering::light::LayoutSun {
        direction: layout.sun_direction,
        level_colour: layout.sun_colour,
        // Where the file has no SunlightColorChar (3149, layout +0xC4) it is a copy of SunlightColor (DAOLib dev/EFFECTS.md:1194).
        figure_colour: paragon_core::world::rooms::area_layout_load_sunlight_color_char(
            layout.sun_colour,
            layout.sun_colour_char,
        ),
        occludable: layout.sun_occluded_char == Some(true),
    });
    let (sun, sun_char) = if layout.chunked {
        let (_, got) = paragon_core::rendering::light::ShadowDirection::default().get_sun(&sun_layout);
        let [x, y, z, _] = got.direction;
        let direction = Vec3::new(x, y, z);
        let rgb = |c: [f32; 4]| Vec3::new(c[0], c[1], c[2]);
        (
            Some((direction, rgb(got.level_colour))),
            Some((direction, rgb(got.figure_colour))),
        )
    } else {
        (None, None)
    };
    let fog = match (
        layout.atmosphere("AtmoFogColor"),
        layout.atmosphere("AtmoFogIntensity"),
        layout.atmosphere("AtmoFogCap"),
    ) {
        (Some([r, g, b, ..]), Some([intensity, ..]), cap) if *intensity > 0.0 => Some((
            Vec3::new(*r, *g, *b),
            *intensity,
            cap.and_then(|c| c.first().copied()).unwrap_or(1.0),
        )),
        _ => None,
    };
    // mml_vWaterFogParams (lib-agent-2, 0x005D03A0): AtmoFogWaterIntensity squared and one less
    // AtmoFogWaterCap, each the plain fog's where the file lacks it.
    let first = |name: &str| layout.atmosphere(name).and_then(|v| v.first().copied());
    let water_intensity = first("AtmoFogWaterIntensity")
        .or_else(|| first("AtmoFogIntensity"))
        .unwrap_or(0.0);
    let water_cap = first("AtmoFogWaterCap").or_else(|| first("AtmoFogCap")).unwrap_or(1.0);
    let water_fog = Vec4::new(water_intensity * water_intensity, 1.0 - water_cap, 0.0, 0.0);
    let atmosphere = |name: &str| layout.atmosphere(name).map(<[f32]>::to_vec);
    let water_sky = crate::render::material::sky::sky_params(&atmosphere, Vec3::from_array(layout.sun_direction));
    let sky = (!layout.sky_dome.is_empty()).then(|| {
        let value = |name: &str| layout.atmosphere(name).map(<[f32]>::to_vec);
        crate::render::material::sky::sky_params(&value, Vec3::from_array(layout.sun_direction))
    });
    let clouds = sky.map(|sky| crate::render::material::sky::clouds_params(&atmosphere, sky));
    AreaLook {
        sun,
        sun_char,
        fog,
        sky,
        clouds,
        water_sky,
        water_fog,
    }
}

/// The flicker a lamp has, if it has one (IntensityVariation above 0, 0x0055FC08).
pub(super) fn lamp_flicker(
    slot: LampSlot,
    lamp: &LevelLamp,
    seed: &mut crate::render::lamp_flicker::RandomWaveSeed,
) -> Option<LampFlicker> {
    LampFlicker::of(slot, lamp.variation, lamp.period, lamp.period_delta, seed)
}

/// The ambient light a flagged object takes, from the level's ambient lights ([`paragon_core::rendering::light_group::best_ambient`],
/// `ChooseForLevel` 0x00464310).
pub(crate) fn best_ambient(lights: impl IntoIterator<Item = Vec3>) -> Option<Vec3> {
    paragon_core::rendering::light_group::best_ambient(lights.into_iter().map(|c| c.to_array())).map(Vec3::from_array)
}

/// PARAGON_AMBIENT="r,g,b": the ambient colour in place of the room layouts' own.
pub fn ambient_override() -> Vec3 {
    std::env::var("PARAGON_AMBIENT")
        .ok()
        .and_then(|s| {
            let v: Vec<f32> = s.split(',').filter_map(|v| v.trim().parse().ok()).collect();
            (v.len() == 3).then(|| Vec3::new(v[0], v[1], v[2]))
        })
        .unwrap_or(Vec3::ZERO)
}

#[cfg(test)]
mod lamp_tests {
    use super::LevelLamp;
    use bevy::prelude::*;

    /// `Instantiate` (0x0055FAC0) gives the node the blueprint's colour (`SetColor`, 0x0055FB0C), radius (0x0055FB11) and
    /// Version (0x0055FB41), and the lamp keeps its flicker values for the controller (0x0055FC31-0x0055FC50).
    #[test]
    fn a_layout_lamp_takes_its_blueprints_colour_radius_version_and_flicker() {
        let layout = daolib_sys::Lamp {
            name: "torch".into(),
            at: [1.0, 2.0, 3.0],
            colour: [0.8, 0.4, 0.2],
            radius: 6.5,
            variation: 0.3,
            period: 0.075,
            period_delta: 0.025,
            is_static: false,
            affect_domain: 2,
            can_be_occluded: true,
            version: 1,
        };
        let at = Vec3::new(10.0, 20.0, 30.0);
        let lamp = LevelLamp::of(&layout, at, Some(4));
        assert_eq!(lamp.colour, Vec3::new(0.8, 0.4, 0.2));
        assert_eq!(lamp.radius, 6.5);
        assert_eq!(lamp.version, 1);
        assert_eq!((lamp.variation, lamp.period, lamp.period_delta), (0.3, 0.075, 0.025));
        assert_eq!((lamp.at, lamp.room), (at, Some(4)));
    }
}
