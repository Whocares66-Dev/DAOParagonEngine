//! The level's lights: its rooms' layouts' lamps, probes and ambient lights, given to the scene's light manager (core's
//! `rendering::lights::manager`) as the level loads, and what the draw binds of them by index (a lamp's row in the
//! static meshes' instance buffer, a probe's irradiance and cube).
//!
//! A room's layout models (`_ll` the level's, `_lc` the figures') are the models whose lights the level brings; each
//! lamp joins the manager's list by its domain and staticness. The lights a level mesh is drawn with are chosen as it
//! loads ([`SceneLights::level_choice`]), and a figure's first ones likewise ([`LevelLights::for_figure`]); the frame's
//! choices after that are render/lights.rs's.

use crate::render::frame_space::vanilla_gamma_enabled;
use crate::render::lights::{uniform_rgb, uniform_rgb_in_mode};
use crate::render::render_path::AreaLook;
use crate::vector::ToCore;
use crate::world::level::quat;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_assets::{Index, Layout, LevelLayout, Room};
use paragon_core::rendering::lights::LightId;
use paragon_core::rendering::lights::choice::{Candidate, ranks_before};
use paragon_core::rendering::lights::manager::{Flicker, LightManager, LightsChoice, ListKind, NewLight, choice_for};
use paragon_core::rendering::lights::node::{Body, Domain, LightKind, PointLight, RoomLights, SceneLight};
use paragon_core::rendering::lights::state::{LightState, SunRegister};
use paragon_core::rendering::lights::sun::{LayoutSun, STRAIGHT_DOWN, SceneLayout, sun_of};

/// The scene's light manager for a level, and which of its lights each of the level's lamps, figure lamps and probes
/// is, by the index the draw binds it by.
pub(crate) struct SceneLights {
    pub(crate) manager: LightManager,
    lamp_ids: Vec<LightId>,
    fill_ids: Vec<LightId>,
    probe_ids: Vec<LightId>,
    // The manager exposes its lists but keeps the level's visibility data private.
    rooms: RoomLights,
    subsets: Vec<Vec<i32>>,
}

/// What a level's rooms' layouts hold of lights, as the loader gathered them.
pub(super) struct RoomsLights<'a> {
    pub(super) lamps: &'a [LevelLamp],
    pub(super) fills: &'a [LevelLamp],
    pub(super) probes: &'a [LevelProbe],
    /// Each room layout's ambient light, with the room that placed it.
    pub(super) ambients: &'a [(Vec3, Option<i32>)],
    /// Each room's `EnvRoomLightVisList` (field 3164): the rooms its lights reach besides its own.
    pub(super) light_vis: HashMap<i32, Vec<i32>>,
}

/// The ambient light's place: an ambient light is scored by its colour alone (`ObjectNodeAmbientLight::Score`
/// 0x0053D040).
const AMBIENT_PLACE: paragon_core::math::Vec3 = paragon_core::math::Vec3::ZERO;

impl SceneLights {
    /// The manager of a level at the graphics `detail`, its layout's sun and subsets, and the rooms' lights joined as
    /// the rooms' layout models enter the scene (`AddLights` 0x00464E30): the lamps, then the figure lamps, then the
    /// probes and the ambient lights (the lamps' waves drawn in that order).
    pub(super) fn new(detail: i32, layout: SceneLayout, subsets: Vec<Vec<i32>>, rooms: RoomsLights<'_>) -> Self {
        let mut manager = LightManager::new(detail);
        let room_lights = RoomLights::new(rooms.light_vis.into_iter().collect());
        manager.set_layout(layout, room_lights.clone(), subsets.clone());
        let lamp_ids = manager.add_model(rooms.lamps.iter().map(|lamp| lamp.node(Domain::Level)));
        let fill_ids = manager.add_model(rooms.fills.iter().map(|lamp| lamp.node(Domain::Figures)));
        let probe_ids = manager.add_model(rooms.probes.iter().map(|probe| NewLight {
            light: SceneLight::new(LightKind::Probe, probe.at.core(), Domain::Level, probe.room),
            flicker: Flicker::default(),
        }));
        manager.add_model(rooms.ambients.iter().map(|&(colour, room)| NewLight {
            light: SceneLight::new(
                LightKind::Ambient {
                    colour: colour.extend(1.0).to_array(),
                },
                AMBIENT_PLACE,
                Domain::Level,
                room,
            ),
            flicker: Flicker::default(),
        }));
        Self {
            manager,
            lamp_ids,
            fill_ids,
            probe_ids,
            rooms: room_lights,
            subsets,
        }
    }

    /// Which of the level's lamps a light is, by its index in the static rows' lamps.
    pub(crate) fn lamp_index(&self, id: LightId) -> Option<usize> {
        self.lamp_ids.iter().position(|&l| l == id)
    }

    /// Which probe a light is.
    pub(crate) fn probe_index(&self, id: LightId) -> Option<usize> {
        self.probe_ids.iter().position(|&l| l == id)
    }

    /// The light of the level's lamp of that index.
    pub(crate) fn lamp_id(&self, index: usize) -> Option<LightId> {
        self.lamp_ids.get(index).copied()
    }

    /// The lights a level renderable is drawn with: what its new light state holds after its first `ChooseForLevel`
    /// (0x00464310), at once: the static lamps that reach it (their indices, ascending, as its instance row binds
    /// them), its probe, and for a prop the ambient light (`ChooseLightsOf` 0x004654E0 makes it a prop by its owner's
    /// flag).
    ///
    /// Chosen once, as it loads: a later frame's choice of its static, probe and ambient groups (afresh where the
    /// manager's lights or layout stamp changes) is from the same lamps, probes and ambient lights for the same bounds,
    /// to the same: the level's static lights join only as it loads. Its dynamic group is chosen each frame
    /// (render/lights.rs).
    pub(super) fn level_choice(&self, body: LevelBody) -> LevelChoice {
        let owner_flags = if body.owner_prop {
            paragon_core::rendering::lights::manager::OWNER_PROP
        } else {
            0
        };
        let Some(LightsChoice::Level { prop }) = choice_for(body.kind, 0, owner_flags) else {
            return LevelChoice::default();
        };
        let mut state = LightState::default();
        let at = Body {
            centre: body.centre.core(),
            radius: body.radius,
            room: body.room,
        };
        self.manager.choose_for_level(&mut state, &at, None, true, prop, 0.0);
        let registers = state.registers(|id| self.manager.light(id));
        let [_, statics, _, _] = state.held();
        let mut lamps: Vec<usize> = statics
            .slots()
            .iter()
            .filter_map(|s| self.lamp_index(s.light))
            .collect();
        lamps.sort_unstable();
        LevelChoice {
            lamps,
            probe: registers.probe.and_then(|id| self.probe_index(id)),
            ambient: Vec3::from_array(registers.ambient),
        }
    }

    pub(crate) fn figure_subset(&self, index: Option<usize>) -> Option<&[i32]> {
        let index = index.filter(|_| self.manager.light_occlusion())?;
        Some(self.subsets.get(index).map_or(&[], Vec::as_slice))
    }

    /// All point lights that reach the figure, in list order. Apply room, range, visibility and
    /// subset tests before passing lights to the character material.
    pub(crate) fn figure_points<'a>(
        &'a self,
        body: &'a Body,
        subset: Option<&'a [i32]>,
    ) -> impl Iterator<Item = (LightId, &'a SceneLight)> + 'a {
        [
            (ListKind::FigureStatic, false),
            (ListKind::LevelStatic, false),
            (ListKind::FigureDynamic, true),
            (ListKind::LevelDynamic, true),
        ]
        .into_iter()
        .flat_map(move |(list, dynamic)| {
            self.manager.list(list).iter().filter_map(move |&id| {
                let light = self.manager.light(id)?;
                let reaches = if dynamic {
                    light.shown
                } else {
                    !light.occludable || subset.is_none_or(|ids| ids.contains(&light.id))
                };
                (reaches && light.score(body, &self.rooms) > 0.0).then_some((id, light))
            })
        })
    }

    /// At the lowest detail, DAO uses the second-ranked figure lamp as a directional fill
    /// when the layout sun is black. Preserve that register independently of the point lights.
    pub(crate) fn low_detail_figure_sun(&self, body: &Body, subset: Option<&[i32]>) -> Option<SunRegister> {
        if self.manager.graphics_detail() != 0 || self.manager.sun().figure_colour[..3] != [0.0; 3] {
            return None;
        }
        let mut first = None;
        let mut second = None;
        for &id in self.manager.list(ListKind::FigureStatic) {
            let Some(light) = self.manager.light(id) else { continue };
            let score = if light.occludable && subset.is_some_and(|ids| !ids.contains(&light.id)) {
                0.0
            } else {
                light.score(body, &self.rooms)
            };
            let candidate = Candidate {
                light: id,
                priority: light.priority,
                version: light.point().map_or(0, |point| point.version),
                score,
            };
            if first.is_none_or(|other| ranks_before(&candidate, &other)) {
                second = first;
                first = Some(candidate);
            } else if second.is_none_or(|other| ranks_before(&candidate, &other)) {
                second = Some(candidate);
            }
        }
        let light = self.manager.light(second?.light)?;
        let way = body.centre - light.place;
        let apart = [way.x, way.y, way.z].iter().any(|axis| axis.abs() > 0.001);
        let [r, g, b, _] = light.colour();
        Some(SunRegister {
            direction: if apart {
                way.normalized()
            } else {
                paragon_core::math::Vec3::Y
            },
            colour: [r, g, b, 1.0],
        })
    }

    pub(crate) fn figure_probe(&self, body: &Body) -> Option<LightId> {
        self.manager
            .list(ListKind::Probes)
            .iter()
            .filter_map(|&id| {
                let light = self.manager.light(id)?;
                let score = light.score(body, &self.rooms);
                (score > 0.0).then_some((id, light.priority, score))
            })
            .reduce(|a, b| if (b.1, b.2) > (a.1, a.2) { b } else { a })
            .map(|(id, _, _)| id)
    }

    /// The layout lamps and probe a figure starts with before its mesh bounds are known.
    fn figure_choice(&self, at: Vec3, room: Option<i32>, fills_from: usize) -> (Vec<usize>, Option<usize>) {
        let body = Body {
            centre: at.core(),
            radius: FIGURE_RADIUS,
            room,
        };
        let lamps = self
            .figure_points(&body, None)
            .filter_map(|(id, _)| {
                self.lamp_ids
                    .binary_search(&id)
                    .ok()
                    .or_else(|| self.fill_ids.binary_search(&id).ok().map(|i| fills_from + i))
            })
            .collect();
        let probe = self.figure_probe(&body).and_then(|id| self.probe_index(id));
        (lamps, probe)
    }
}

/// The radius of the body a figure is first lit as, before its meshes' bounds are known (render/lights.rs chooses again
/// each frame from them).
const FIGURE_RADIUS: f32 = 1.5;

/// The lights a level renderable is drawn with ([`SceneLights::level_choice`]).
#[derive(Default)]
pub(super) struct LevelChoice {
    pub(super) lamps: Vec<usize>,
    pub(super) probe: Option<usize>,
    /// The ambient light a prop holds (none for any other).
    pub(super) ambient: Vec3,
}

/// The level's lights, kept for what is placed on it after (an area's objects) and for the frame's choices.
#[derive(Resource)]
pub struct LevelLights {
    pub(crate) scene: SceneLights,
    pub(super) lamps: Vec<LevelLamp>,
    pub(crate) probes: Vec<LevelProbe>,
    /// The area's figure lamps (its rooms' _lc layouts, affect domain 1).
    pub(crate) fills: Vec<LevelLamp>,
    /// Each room's dynamic shadow (EnvRoomDynShadowEnabled, DynamicShadowVectorGame), which a room level's shadows
    /// follow from the focus room (render/lights.rs).
    pub(crate) shadow_rooms: HashMap<i32, paragon_core::rendering::lights::sun::DynShadow>,
    /// Each probe's reflection cube, as the loader made it; the black cube for one with none.
    pub(crate) probe_cubes: Vec<Handle<Image>>,
    /// default_blackcubemap.dds, the cube a light state falls back to with no probe (0x0046B80F-0x0046B8F9).
    pub(crate) black_cube: Handle<Image>,
}

impl LevelLights {
    /// A test level lit by layout lamps, with no probe, sun or room list.
    #[cfg(test)]
    pub(crate) fn of_fills(fills: Vec<LevelLamp>, detail: i32) -> Self {
        Self::of_lamps(Vec::new(), fills, detail)
    }

    #[cfg(test)]
    pub(crate) fn of_lamps(lamps: Vec<LevelLamp>, fills: Vec<LevelLamp>, detail: i32) -> Self {
        let rooms = RoomsLights {
            lamps: &lamps,
            fills: &fills,
            probes: &[],
            ambients: &[],
            light_vis: HashMap::default(),
        };
        Self {
            scene: SceneLights::new(detail, SceneLayout::None, Vec::new(), rooms),
            lamps,
            probes: Vec::new(),
            fills,
            shadow_rooms: HashMap::default(),
            probe_cubes: Vec::new(),
            black_cube: Handle::default(),
        }
    }

    /// A lamp of the level by its index.
    pub(crate) fn lamp(&self, i: usize) -> Option<&LevelLamp> {
        self.lamps.get(i)
    }

    /// How many lamps the level has.
    pub(crate) fn lamp_count(&self) -> usize {
        self.lamps.len()
    }

    /// The lamps a loader takes for figures: the level's, then the fills, from `fills_from`.
    pub(super) fn lamps_and_fills(&self) -> (Vec<LevelLamp>, usize) {
        let mut all = self.lamps.clone();
        let from = all.len();
        all.extend(self.fills.iter().cloned());
        (all, from)
    }

    /// A figure's first lights at a place in game space: the layout lamps and probe that reach its body.
    /// Figure lamp indices start at `fills_from` in the loader's lamps.
    pub(super) fn for_figure(&self, at: Vec3, ambient: Vec3, fills_from: usize) -> ObjectLighting {
        let room = crate::movement::ground::walk_scene().map(|g| g.room_at(at.to_array()));
        let (lamps, probe) = self.scene.figure_choice(at, room, fills_from);
        ObjectLighting {
            lamps,
            ambient,
            probe,
            owner_prop: false,
        }
    }

    /// What lights an object of that centre and radius (the game's space): the lamps and the probe its first choice
    /// gives it in its room, and the ambient. A game object's room is `CCObject::UpdateRoom` (0x00695D70): `RoomAt` of
    /// its place raised by its height; the callers give a metre above the place.
    pub(super) fn for_object(&self, centre: Vec3, radius: f32, ambient: Vec3) -> ObjectLighting {
        let room = crate::movement::ground::walk_scene().map(|g| g.room_at(centre.to_array()));
        let LevelChoice { lamps, probe, .. } = self.scene.level_choice(LevelBody {
            centre,
            radius,
            room,
            kind: paragon_core::rendering::lights::manager::RENDERABLE_MESH,
            owner_prop: false,
        });
        ObjectLighting {
            lamps,
            ambient,
            probe,
            owner_prop: false,
        }
    }
}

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
    fn node(&self, domain: Domain) -> NewLight {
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
pub(super) fn draw_lamp(lamp: &LevelLamp) -> crate::render::material::static_mesh::PointLight {
    let mut light = super::loader::gpu_lamp(lamp);
    light.colour = uniform_rgb(light.colour);
    light
}

/// DAO stores one quadratic form per channel, evaluated on (normal.xyz, 1). Decode each
/// channel's spherical mean (Mww + trace(Mxyz)/3) and preserve its relative directional lobes.
/// The gamma-era bake has no colour-space metadata, and decoding each signed coefficient
/// independently would change the directions and cancellation represented by the matrix.
fn probe_irradiance(mut coefficients: [f32; 48], vanilla_gamma: bool) -> [f32; 48] {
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
    pub(super) cube: String,
    pub(crate) room: Option<i32>,
}

/// A renderable's layout lamp indices, ambient colour and probe.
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

/// A level renderable as [`SceneLights::level_choice`] lights it: its bounding sphere and room, its kind (the
/// renderable's slot +0x1C) and whether its model's Object has the prop flag.
pub(super) struct LevelBody {
    pub(super) centre: Vec3,
    pub(super) radius: f32,
    pub(super) room: Option<i32>,
    pub(super) kind: u32,
    pub(super) owner_prop: bool,
}

/// The scene's layout as the light manager reads it: a terrain level's sun (direction, `EnvAreaSunlightColor` on the
/// level, `EnvAreaSunlightColorChar` on figures, a copy of the first where the file lacks it, and whether a figure's
/// share follows its subset), or a room level.
pub(super) fn scene_layout(layout: &LevelLayout) -> SceneLayout {
    if !layout.chunked {
        return SceneLayout::Rooms;
    }
    SceneLayout::Terrain(LayoutSun {
        direction: paragon_core::math::Vec3::from_array(layout.sun_direction),
        level_colour: layout.sun_colour,
        figure_colour: paragon_core::world::rooms::area_layout_load_sunlight_color_char(
            layout.sun_colour,
            layout.sun_colour_char,
        ),
        occludable: layout.sun_occluded_char == Some(true),
    })
}

/// The layout's light subsets (`LvlLightSubsetList`, field 3800) as the manager reads them: light ids, -1 the sun's way
/// in.
pub(super) fn light_subsets(layout: &LevelLayout) -> Vec<Vec<i32>> {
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
                irradiance: probe_irradiance(probe.irradiance, vanilla_gamma_enabled()),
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
    area_look_live(layout, &[])
}

/// [`area_look`] with a script's sets written over the layout's atmosphere (`SetAtmosphere` 0x00664A10,
/// `SetAtmosphereRGB` 0x00664D60: core's `rendering::atmosphere::live_value`), as the area's live block is what its
/// sky, clouds and fog are drawn from. The sun on the level's meshes and on figures is the light manager's, from the
/// layout's sunlight fields, which no script id writes; the water's own fog intensity and cap are floats the fog's do
/// not reach after the load.
pub(crate) fn area_look_live(layout: &LevelLayout, sets: &[(i32, [f32; 3])]) -> AreaLook {
    area_look_in_mode(layout, sets, vanilla_gamma_enabled())
}

fn area_look_in_mode(layout: &LevelLayout, sets: &[(i32, [f32; 3])], vanilla_gamma: bool) -> AreaLook {
    let live = |name: &str| paragon_core::rendering::atmosphere::live_value(name, layout.atmosphere(name), sets);
    // The sun as the light manager gives it (`GetSun` 0x004625D0): a terrain level's direction as stored, its colour on
    // level meshes and on figures, black or not. A room level's is black on both, whatever its .arl stores, so it is
    // none here; its way, the shadows', is render/lights.rs's.
    let (sun, sun_char) = match scene_layout(layout) {
        terrain @ SceneLayout::Terrain(_) => {
            let got = sun_of(&terrain, STRAIGHT_DOWN);
            let direction = Vec3::from_array(got.direction.to_array());
            let rgb = |c: [f32; 4]| uniform_rgb_in_mode(Vec4::from_array(c).truncate(), vanilla_gamma);
            (
                Some((direction, rgb(got.level_colour))),
                Some((direction, rgb(got.figure_colour))),
            )
        }
        _ => (None, None),
    };
    // AreaLook is shared by initial draws and live atmosphere updates. Store its fog RGB in the draw space.
    let fog = match (
        live("AtmoFogColor").as_deref(),
        live("AtmoFogIntensity").as_deref(),
        live("AtmoFogCap"),
    ) {
        (Some([r, g, b, ..]), Some([intensity, ..]), cap) if *intensity > 0.0 => Some((
            uniform_rgb_in_mode(Vec3::new(*r, *g, *b), vanilla_gamma),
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
    let (water_sky, clouds) = crate::render::sky::atmosphere_uniforms(
        &live,
        Vec3::from_array(layout.sun_direction),
        !layout.sky_dome.is_empty(),
        vanilla_gamma,
    );
    let sky = (!layout.sky_dome.is_empty()).then_some(water_sky);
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

    #[test]
    fn first_character_material_gets_all_reaching_layout_lamps() {
        use super::LevelLights;
        use crate::render::material::character::DaoCharacterParams;
        use crate::world::level::figure_materials::set_character_lamps;
        use paragon_core::rendering::lights::manager::Flicker;

        let lamp = |x, room, is_static| LevelLamp {
            at: Vec3::new(x, 0.0, 0.0),
            colour: Vec3::splat(0.5),
            radius: 10.0,
            version: 0,
            is_static,
            room,
            flicker: Flicker::default(),
        };
        let lights = LevelLights::of_lamps(
            vec![
                lamp(1.0, Some(1), true),
                lamp(2.0, Some(1), false),
                lamp(3.0, Some(2), true),
            ],
            vec![
                lamp(4.0, None, true),
                lamp(5.0, None, true),
                lamp(6.0, None, false),
                lamp(20.0, None, true),
            ],
            3,
        );
        let (lamps, fills_from) = lights.lamps_and_fills();
        let (chosen, probe) = lights.scene.figure_choice(Vec3::ZERO, Some(1), fills_from);
        let lighting = super::ObjectLighting {
            lamps: chosen,
            ambient: Vec3::ZERO,
            probe,
            owner_prop: false,
        };
        let mut params = DaoCharacterParams::default();
        set_character_lamps(&mut params, &lamps, &lighting);
        assert_eq!(params.misc.z, 5.0);
        assert_eq!(params.extra_lights.len(), 1);
        assert_eq!(params.extra_lights[0].pos_reach, Vec4::new(2.0, 0.0, 0.0, 10.0));
        assert_eq!(
            params.extra_lights[0].color,
            super::draw_lamp(&lamps[1]).colour.extend(1.0)
        );
    }

    /// `Instantiate` (0x0055FAC0) gives the node the blueprint's colour (`SetColor`, 0x0055FB0C), radius (0x0055FB11),
    /// Version (0x0055FB41) and staticness, and the lamp keeps its flicker values for its wave (0x0055FC31-0x0055FC50).
    #[test]
    fn a_layout_lamp_takes_its_blueprints_colour_radius_version_staticness_and_flicker() {
        let layout = paragon_assets::Lamp {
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
        assert_eq!((lamp.radius, lamp.version, lamp.is_static), (6.5, 1, false));
        let flicker = lamp.flicker;
        assert_eq!(
            (flicker.variation, flicker.period, flicker.period_delta),
            (0.3, 0.075, 0.025)
        );
        assert_eq!((lamp.at, lamp.room), (at, Some(4)));
    }
}

#[cfg(test)]
mod live_atmosphere_tests {
    use super::{area_look_in_mode, area_look_live, probe_irradiance};
    use crate::world::level::surface_materials::{fog_uniforms, sun_uniforms};
    use bevy::prelude::*;
    use paragon_assets::LevelLayout;

    #[test]
    fn circle_tower_fog_decodes_only_rgb_in_hdr() {
        let layout = LevelLayout {
            atmosphere: vec![
                ("AtmoFogColor".to_owned(), vec![0.35, 0.25, 0.28]),
                ("AtmoFogIntensity".to_owned(), vec![0.5]),
                ("AtmoFogCap".to_owned(), vec![0.75]),
            ],
            ..Default::default()
        };
        let (legacy, legacy_fog) = fog_uniforms(area_look_in_mode(&layout, &[], true).fog).unwrap();
        let (hdr, hdr_fog) = fog_uniforms(area_look_in_mode(&layout, &[], false).fog).unwrap();
        assert_eq!(
            legacy.to_array().map(f32::to_bits),
            [0.35_f32, 0.25, 0.28, 0.25].map(f32::to_bits)
        );
        assert!(
            hdr.truncate()
                .abs_diff_eq(Vec3::new(0.100482, 0.050876, 0.063724), 1e-6)
        );
        assert_eq!(hdr.w, legacy.w);
        assert_eq!(hdr_fog, legacy_fog);
    }

    #[test]
    fn level_and_figure_sun_uniforms_decode_their_own_colour() {
        let layout = LevelLayout {
            chunked: true,
            sun_direction: [0.0, 0.0, -1.0],
            sun_colour: [0.5, 0.25, 2.0, 1.0],
            sun_colour_char: Some([0.25, 0.5, 1.0, 1.0]),
            ..Default::default()
        };
        let legacy = area_look_in_mode(&layout, &[], true);
        let hdr = area_look_in_mode(&layout, &[], false);
        let (legacy_direction, legacy_colour) = sun_uniforms(legacy.sun).unwrap();
        let (direction, colour) = sun_uniforms(hdr.sun).unwrap();
        assert_eq!(direction, legacy_direction);
        assert_eq!(legacy_colour, Vec4::new(0.5, 0.25, 2.0, 1.0));
        assert!(
            colour.abs_diff_eq(Vec4::new(0.21404114, 0.05087609, 4.953846, 1.0), 1e-5),
            "{colour:?}"
        );
        let (_, figure) = sun_uniforms(hdr.sun_char).unwrap();
        assert!(figure.abs_diff_eq(Vec4::new(0.05087609, 0.21404114, 1.0, 1.0), 1e-6));
    }

    #[test]
    fn probe_mean_is_decoded_with_a_common_scale_for_its_signed_lobes() {
        let mut baked = [0.0; 48];
        baked[0] = 0.3;
        baked[3] = -0.15;
        baked[15] = 0.4;
        baked[31] = 0.25;
        assert_eq!(probe_irradiance(baked, true), baked);
        let hdr = probe_irradiance(baked, false);
        let mean = hdr[15] + hdr[0] / 3.0;
        assert!((mean - 0.21404114).abs() < 1e-6);
        assert!((hdr[3] / hdr[0] + 0.5).abs() < 1e-6);
        assert!((hdr[31] - 0.05087609).abs() < 1e-6);
        assert!(hdr[32..].iter().all(|&coefficient| coefficient == 0.0));
    }

    /// The layout's fog intensity and the one a script sets.
    const LAYOUT_INTENSITY: f32 = 0.25;
    const SCRIPT_INTENSITY: f32 = 0.5;
    /// SetAtmosphere's id of the fog's intensity (block +0x0C, 0x00664A10's case 24).
    const FOG_INTENSITY_ID: i32 = 24;

    /// While a script has set the area's fog intensity, the area's fog shall be drawn at the script's intensity with
    /// the layout's colour and cap, and the water's own fog, a float of its own the load filled, shall keep the
    /// layout's. [SETATMOSPHERE 0x00664A10 case 24 writes the live block's +0x0C; the area's load 0x005D00B0 copies the
    /// fog's intensity to the water's (+0x1C) only then, where the layout lacks AtmoFogWaterIntensity]
    #[test]
    fn a_scripts_fog_intensity_is_the_areas_fog_and_not_the_waters() {
        let layout = LevelLayout {
            atmosphere: vec![
                ("AtmoFogColor".to_owned(), vec![0.1, 0.2, 0.3]),
                ("AtmoFogIntensity".to_owned(), vec![LAYOUT_INTENSITY]),
                ("AtmoFogCap".to_owned(), vec![0.75]),
            ],
            ..Default::default()
        };
        let plain = area_look_live(&layout, &[]);
        let set = area_look_live(&layout, &[(FOG_INTENSITY_ID, [SCRIPT_INTENSITY, 0.0, 0.0])]);
        let (colour, intensity, cap) = set.fog.expect("a fog");
        assert_eq!((intensity, cap), (SCRIPT_INTENSITY, 0.75));
        assert_eq!(Some(colour), plain.fog.map(|f| f.0));
        assert_eq!(plain.fog.map(|f| f.1), Some(LAYOUT_INTENSITY));
        assert_eq!(set.water_fog, plain.water_fog);
    }
}
