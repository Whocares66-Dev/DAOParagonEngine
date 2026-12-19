use super::{LevelLamp, LevelProbe};
use crate::vector::ToCore;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::rendering::lights::LightId;
use paragon_core::rendering::lights::choice::{Candidate, ranks_before};
use paragon_core::rendering::lights::manager::{
    Flicker, LightManager, LightsChoice, ListKind, NewLight, SubsetRef, choice_for,
};
use paragon_core::rendering::lights::node::{Body, Domain, LightKind, RoomLights, SceneLight};
use paragon_core::rendering::lights::state::{LightState, SunRegister};
use paragon_core::rendering::lights::sun::SceneLayout;

/// How a reaching figure-domain point light is accumulated in character/moving-object shaders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FigureLightRole {
    /// Vanilla top-3 reaching `FigureStatic` light (ranked by `(priority, version, score)`):
    /// accumulated in authored root-irradiance space to match BioWare's authored rigs.
    BaseAuthored,
    /// Rank 4+ `FigureStatic` light or any `FigureDynamic` light: soft-compressed and accumulated
    /// directly in working linear HDR so uncapped local fires and VFX never super-linearly blow out.
    LinearExtra,
}

/// The scene's light manager for a level, and which of its lights each of the level's lamps, figure lamps and probes
/// is, by the index the draw binds it by.
pub(crate) struct SceneLights {
    pub(crate) manager: LightManager,
    lamp_ids: Vec<LightId>,
    fill_ids: Vec<LightId>,
    probe_ids: Vec<LightId>,
}

/// What a level's rooms' layouts hold of lights, as the loader gathered them.
pub(in crate::world::level) struct RoomsLights<'a> {
    pub(in crate::world::level) lamps: &'a [LevelLamp],
    pub(in crate::world::level) fills: &'a [LevelLamp],
    pub(in crate::world::level) probes: &'a [LevelProbe],
    /// Each room layout's ambient light, with the room that placed it.
    pub(in crate::world::level) ambients: &'a [(Vec3, Option<i32>)],
    /// Each room's `EnvRoomLightVisList` (field 3164): the rooms its lights reach besides its own.
    pub(in crate::world::level) light_vis: HashMap<i32, Vec<i32>>,
}

/// The ambient light's place: an ambient light is scored by its colour alone (`ObjectNodeAmbientLight::Score`
/// 0x0053D040).
const AMBIENT_PLACE: paragon_core::math::Vec3 = paragon_core::math::Vec3::ZERO;

impl SceneLights {
    /// The manager of a level at the graphics `detail`, its layout's sun and subsets, and the rooms' lights joined as
    /// the rooms' layout models enter the scene (`AddLights` 0x00464E30): the lamps, then the figure lamps, then the
    /// probes and the ambient lights (the lamps' waves drawn in that order).
    pub(in crate::world::level) fn new(
        detail: i32,
        layout: SceneLayout,
        subsets: Vec<Vec<i32>>,
        rooms: RoomsLights<'_>,
    ) -> Self {
        let mut manager = LightManager::new(detail);
        let room_lights = RoomLights::new(rooms.light_vis.into_iter().collect());
        manager.set_layout(layout, room_lights, subsets);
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
        }
    }

    // The initial batches come from an empty manager, so their IDs are in ascending order.
    /// Which of the level's lamps a light is, by its index in the static rows' lamps.
    pub(crate) fn lamp_index(&self, id: LightId) -> Option<usize> {
        self.lamp_ids.binary_search(&id).ok()
    }

    /// Which probe a light is.
    pub(crate) fn probe_index(&self, id: LightId) -> Option<usize> {
        self.probe_ids.binary_search(&id).ok()
    }

    /// The light of the level's lamp of that index.
    pub(crate) fn lamp_id(&self, index: usize) -> Option<LightId> {
        self.lamp_ids.get(index).copied()
    }

    /// The lights a level renderable is drawn with: what its new light state holds after its first `ChooseForLevel`
    /// (0x00464310), at once: the static lamps that reach it (the first register for terrain, otherwise
    /// the ascending indices for the instance row), its probe, and for a prop the ambient light (`ChooseLightsOf` 0x004654E0 makes it a prop by its owner's
    /// flag).
    ///
    /// Chosen once, as it loads: a later frame's choice of its static, probe and ambient groups (afresh where the
    /// manager's lights or layout stamp changes) is from the same lamps, probes and ambient lights for the same bounds,
    /// to the same: the level's static lights join only as it loads. Its dynamic group is chosen each frame
    /// (render/lights.rs).
    pub(in crate::world::level) fn level_choice(&self, body: LevelBody) -> LevelChoice {
        self.level_choice_with_second_room(body, None)
    }

    /// A placeable with two linked rooms supplies both to one choice. The lamps from
    /// both rooms compete for the same slots, and the closest eligible probe wins.
    pub(super) fn level_choice_with_second_room(&self, body: LevelBody, second_room: Option<i32>) -> LevelChoice {
        self.level_choice_with_subset(body, second_room, None).0
    }

    /// Chooses level lights (`ChooseForLevel` 0x00464310) with an optional walk-grid light subset index for
    /// prop/placeable sun shading and occludable-lamp filtering, returning the chosen lights/probe/ambient alongside
    /// `state.sun_share()`.
    pub(in crate::world::level) fn level_choice_with_subset(
        &self,
        body: LevelBody,
        second_room: Option<i32>,
        subset: Option<usize>,
    ) -> (LevelChoice, f32) {
        let owner_flags = if body.owner_prop {
            paragon_core::rendering::lights::manager::OWNER_PROP
        } else {
            0
        };
        let Some(LightsChoice::Level { prop }) = choice_for(body.kind, 0, owner_flags) else {
            return (LevelChoice::default(), 1.0);
        };
        let mut state = LightState::default();
        let at = Body {
            centre: body.centre.core(),
            radius: body.radius,
            room: body.room,
            second_room,
        };
        self.manager.choose_for_level(&mut state, &at, subset, true, prop, 0.0);
        // The draw binds lamp indices. Only the ambient group needs its colours resolved here.
        let [_, statics, probe, ambient] = state.held();
        let mut lamps: Vec<usize> = statics
            .slots()
            .iter()
            .filter_map(|s| self.lamp_index(s.light))
            .collect();
        if body.kind == paragon_core::rendering::lights::manager::RENDERABLE_KIND_8 {
            // LightGroup::Sort has already ranked the slots. Terrain2.vsh reads only c0/c1.
            lamps.truncate(1);
        } else {
            lamps.sort_unstable();
        }
        let ambient = ambient
            .slots()
            .iter()
            .filter_map(|slot| self.manager.light(slot.light))
            .fold([0.0; 3], |sum, light| {
                let [r, g, b, _] = light.colour();
                [sum[0] + r, sum[1] + g, sum[2] + b]
            });
        (
            LevelChoice {
                lamps,
                probe: probe.slots().first().and_then(|slot| self.probe_index(slot.light)),
                ambient: Vec3::from_array(ambient),
            },
            state.sun_share(),
        )
    }

    /// All figure-domain point lights (`FigureStatic` and `FigureDynamic`, matching vanilla
    /// `ChooseForMoving`) plus practical local fire/VFX lights (`LevelStatic` flickering flames and
    /// visible `LevelDynamic` VFX lights not already represented by a nearby figure-domain twin)
    /// that reach the figure, tagged with whether each is in the vanilla top-3 `FigureStatic` set
    /// (`BaseAuthored`, ranked by `ranks_before`) or an extra / dynamic light (`LinearExtra`).
    ///
    /// `promoted_sun` is the light [`Self::low_detail_figure_sun`] made the figure's directional sun for the same body
    /// and subset, which the caller reckons once a figure a frame: it is left out of the points, so it is not counted
    /// twice (`LightManagerDefault::ApplyQuality` 0x00462210 leaves the lowest detail one point light).
    pub(crate) fn figure_points_ranked<'a>(
        &'a self,
        body: &'a Body,
        subset: Option<SubsetRef<'a>>,
        promoted_sun: Option<LightId>,
    ) -> impl Iterator<Item = (LightId, &'a SceneLight, FigureLightRole)> + 'a {
        use crate::render::practical_lights::{MAX_LIGHT_REACH, MIN_LIGHT_REACH};
        const TWIN_DEDUP_DIST_SQ: f32 = 0.5 * 0.5;

        let rooms = self.manager.rooms();
        let mut top3: [Option<Candidate>; 3] = [None; 3];
        let mut emitted_places: Vec<paragon_core::math::Vec3> = Vec::new();
        for &id in self.manager.list(ListKind::FigureStatic) {
            let Some(light) = self.manager.light(id) else {
                continue;
            };
            let reaches = !light.occludable || subset.is_none_or(|ids| ids.contains(light.id));
            if !reaches {
                continue;
            }
            let score = light.score(body, rooms);
            if score <= 0.0 {
                continue;
            }
            emitted_places.push(light.place);
            let candidate = Candidate {
                light: id,
                priority: light.priority,
                version: light.point().map_or(0, |point| point.version),
                score,
            };
            if let Some(pos) = top3
                .iter()
                .position(|slot| slot.is_none_or(|other| ranks_before(&candidate, &other)))
            {
                top3[pos..].rotate_right(1);
                top3[pos] = Some(candidate);
            }
        }
        let base_ids = top3.map(|slot| slot.map(|c| c.light));

        let mut results = Vec::with_capacity(emitted_places.len() + 4);
        for (list, dynamic) in [(ListKind::FigureStatic, false), (ListKind::FigureDynamic, true)] {
            for &id in self.manager.list(list) {
                if !dynamic && Some(id) == promoted_sun {
                    continue;
                }
                let Some(light) = self.manager.light(id) else {
                    continue;
                };
                let reaches = if dynamic {
                    light.shown
                } else {
                    !light.occludable || subset.is_none_or(|ids| ids.contains(light.id))
                };
                if !reaches || light.score(body, rooms) <= 0.0 {
                    continue;
                }
                if dynamic {
                    emitted_places.push(light.place);
                }
                let role = if !dynamic && base_ids.contains(&Some(id)) {
                    FigureLightRole::BaseAuthored
                } else {
                    FigureLightRole::LinearExtra
                };
                results.push((id, light, role));
            }
        }

        // Practical flickering fire/flame lights (`LevelStatic` and `LevelDynamic`) that have no
        // figure-domain twin at the same spot (checking all figure lights including hidden ones so a
        // hidden dual-domain twin never leaks its level counterpart): these already light the floor
        // and cast character shadows (`practical_lights.rs`), so nearby characters catch their warm
        // firelight too without double-lighting `_ll`/`_lc` pairs.
        let figure_dynamic_places: Vec<paragon_core::math::Vec3> = self
            .manager
            .list(ListKind::FigureDynamic)
            .iter()
            .filter_map(|&id| Some(self.manager.light(id)?.place))
            .collect();
        for list in [ListKind::LevelStatic, ListKind::LevelDynamic] {
            for &id in self.manager.list(list) {
                let Some(light) = self.manager.light(id) else {
                    continue;
                };
                if !self.manager.is_flickering(id)
                    && !(list == ListKind::LevelStatic && is_practical_fire_color(light.colour()))
                {
                    continue;
                }
                if !light.shown {
                    continue;
                }
                let Some(point) = light.point() else {
                    continue;
                };
                if !(MIN_LIGHT_REACH..=MAX_LIGHT_REACH).contains(&point.radius) {
                    continue;
                }
                if light.score(body, rooms) <= 0.0 {
                    continue;
                }
                let has_twin = emitted_places.iter().chain(&figure_dynamic_places).any(|&p| {
                    let d = p - light.place;
                    d.x * d.x + d.y * d.y + d.z * d.z < TWIN_DEDUP_DIST_SQ
                });
                if has_twin {
                    continue;
                }
                emitted_places.push(light.place);
                results.push((id, light, FigureLightRole::LinearExtra));
            }
        }
        results.into_iter()
    }

    /// All figure-domain point lights (`FigureStatic` and `FigureDynamic`, matching vanilla
    /// `ChooseForMoving`) that reach the figure, in list order. Apply room, range, visibility and
    /// subset tests before passing lights to the character material.
    #[cfg(test)]
    pub(crate) fn figure_points<'a>(
        &'a self,
        body: &'a Body,
        subset: Option<SubsetRef<'a>>,
    ) -> impl Iterator<Item = (LightId, &'a SceneLight)> + 'a {
        let promoted_sun = self.low_detail_figure_sun(body, subset).map(|(id, _)| id);
        self.figure_points_ranked(body, subset, promoted_sun)
            .map(|(id, light, _)| (id, light))
    }

    /// At the lowest detail, DAO uses the second-ranked figure lamp as a directional fill
    /// when the layout sun is black. Returns both the promoted light's ID (so point-light emission
    /// avoids double-counting it) and its directional register.
    pub(crate) fn low_detail_figure_sun(
        &self,
        body: &Body,
        subset: Option<SubsetRef<'_>>,
    ) -> Option<(LightId, SunRegister)> {
        if self.manager.graphics_detail() != 0 || self.manager.sun().figure_colour[..3] != [0.0; 3] {
            return None;
        }
        let rooms = self.manager.rooms();
        let mut first = None;
        let mut second = None;
        for &id in self.manager.list(ListKind::FigureStatic) {
            let Some(light) = self.manager.light(id) else { continue };
            let score = if light.occludable && subset.is_some_and(|ids| !ids.contains(light.id)) {
                0.0
            } else {
                light.score(body, rooms)
            };
            let candidate = Candidate {
                light: id,
                priority: light.priority,
                version: light.point().map_or(0, |point| point.version),
                score,
            };
            if first.is_none_or(|(other, _)| ranks_before(&candidate, &other)) {
                second = first;
                first = Some((candidate, light));
            } else if second.is_none_or(|(other, _)| ranks_before(&candidate, &other)) {
                second = Some((candidate, light));
            }
        }
        let (candidate, light) = second?;
        let way = body.centre - light.place;
        let apart = [way.x, way.y, way.z].iter().any(|axis| axis.abs() > 0.001);
        let [r, g, b, _] = light.colour();
        Some((
            candidate.light,
            SunRegister {
                direction: if apart {
                    way.normalized()
                } else {
                    paragon_core::math::Vec3::Y
                },
                colour: [r, g, b, 1.0],
            },
        ))
    }

    pub(crate) fn figure_probe(&self, body: &Body) -> Option<LightId> {
        let rooms = self.manager.rooms();
        self.manager
            .list(ListKind::Probes)
            .iter()
            .filter_map(|&id| {
                let light = self.manager.light(id)?;
                let score = light.score(body, rooms);
                (score > 0.0).then_some((id, light.priority, score))
            })
            .reduce(|a, b| if (b.1, b.2) > (a.1, a.2) { b } else { a })
            .map(|(id, _, _)| id)
    }

    /// The figure layout lamps (with base-vs-extra roles) and probe a figure starts with before its mesh bounds are known.
    pub(super) fn figure_choice(
        &self,
        at: Vec3,
        room: Option<i32>,
        fills_from: usize,
    ) -> (Vec<usize>, Vec<FigureLightRole>, Option<usize>) {
        let body = Body {
            centre: at.core(),
            radius: FIGURE_RADIUS,
            room,
            second_room: None,
        };
        let mut lamps = Vec::new();
        let mut roles = Vec::new();
        let promoted_sun = self.low_detail_figure_sun(&body, None).map(|(id, _)| id);
        for (id, _, role) in self.figure_points_ranked(&body, None, promoted_sun) {
            if let Ok(i) = self.fill_ids.binary_search(&id) {
                lamps.push(fills_from + i);
                roles.push(role);
            }
        }
        let probe = self.figure_probe(&body).and_then(|id| self.probe_index(id));
        (lamps, roles, probe)
    }
}

/// Strong, saturated warm flame/firelight (`fireplace_001_RT`, `fireplace_002_RT`, wall sconces)
/// authored on `LevelStatic` without flicker variation (`variation == 0.0`), distinguished from
/// cool or neutral room bounce fills (`bounce_*`, `window_bounce_*`).
fn is_practical_fire_color(rgb: [f32; 4]) -> bool {
    let (r, g, b) = (rgb[0], rgb[1], rgb[2]);
    r >= 0.8 && r > g * 1.5 && r > b * 3.0
}

/// The radius of the body a figure is first lit as, before its meshes' bounds are known (render/lights.rs chooses again
/// each frame from them).
const FIGURE_RADIUS: f32 = 1.5;

/// The lights a level renderable is drawn with ([`SceneLights::level_choice`]).
#[derive(Default)]
pub(in crate::world::level) struct LevelChoice {
    pub(in crate::world::level) lamps: Vec<usize>,
    pub(in crate::world::level) probe: Option<usize>,
    /// The ambient light a prop holds (none for any other).
    pub(in crate::world::level) ambient: Vec3,
}

/// A level renderable as [`SceneLights::level_choice`] lights it: its bounding sphere and room, its kind (the
/// renderable's slot +0x1C) and whether its model's Object has the prop flag.
#[derive(Clone, Copy)]
pub(in crate::world::level) struct LevelBody {
    pub(in crate::world::level) centre: Vec3,
    pub(in crate::world::level) radius: f32,
    pub(in crate::world::level) room: Option<i32>,
    pub(in crate::world::level) kind: u32,
    pub(in crate::world::level) owner_prop: bool,
}

#[cfg(test)]
mod tests {
    use super::is_practical_fire_color;

    #[test]
    fn practical_fire_color_matches_fireplaces_and_sconces_but_excludes_bounces() {
        // Castle Cousland fireplace & wall sconces (`hrt201d_4_ll`, `hrt201d_14_ll`).
        assert!(is_practical_fire_color([1.50, 0.57, 0.09, 1.0]));
        assert!(is_practical_fire_color([0.91, 0.48, 0.15, 1.0]));
        assert!(is_practical_fire_color([1.82, 0.96, 0.30, 1.0]));
        // Neutral/cool bounce fills and window bounce must stay excluded.
        assert!(!is_practical_fire_color([0.18, 0.22, 0.37, 1.0]));
        assert!(!is_practical_fire_color([0.50, 0.41, 0.34, 1.0]));
        assert!(!is_practical_fire_color([1.00, 0.83, 0.67, 1.0]));
        assert!(!is_practical_fire_color([0.65, 0.60, 0.55, 1.0]));
    }

    #[test]
    fn low_detail_promoted_figure_sun_is_not_double_counted_as_point_light() {
        use super::{LevelLamp, RoomsLights, SceneLights};
        use bevy::prelude::*;
        use paragon_core::rendering::lights::manager::Flicker;
        use paragon_core::rendering::lights::node::Body;
        use paragon_core::rendering::lights::sun::SceneLayout;

        let lamp = |x, colour| LevelLamp {
            at: Vec3::new(x, 0.0, 0.0),
            colour,
            radius: 15.0,
            version: 0,
            is_static: true,
            room: None,
            flicker: Flicker::default(),
        };
        let fills = [lamp(2.0, Vec3::new(1.0, 0.2, 0.2)), lamp(4.0, Vec3::new(0.2, 1.0, 0.2))];
        let rooms = RoomsLights {
            lamps: &[],
            fills: &fills,
            probes: &[],
            ambients: &[],
            light_vis: Default::default(),
        };
        let scene = SceneLights::new(0, SceneLayout::Rooms, Vec::new(), rooms);
        let body = Body {
            centre: paragon_core::math::Vec3::ZERO,
            radius: 1.0,
            room: None,
            second_room: None,
        };
        let (promoted_id, sun) = scene
            .low_detail_figure_sun(&body, None)
            .expect("2nd-ranked lamp promoted at detail 0 indoors");
        assert_eq!(sun.colour, [0.2, 1.0, 0.2, 1.0]);
        let point_ids: Vec<_> = scene
            .figure_points_ranked(&body, None, Some(promoted_id))
            .map(|(id, _, _)| id)
            .collect();
        assert_eq!(point_ids.len(), 1);
        assert!(
            !point_ids.contains(&promoted_id),
            "promoted low-detail directional lamp must not also be emitted as a point light"
        );
    }

    #[test]
    fn level_choice_with_subset_applies_prop_sun_shading_and_ambient_selection() {
        use super::{LevelBody, RoomsLights, SceneLights};
        use bevy::prelude::*;
        use paragon_core::rendering::lights::manager::{RENDERABLE_MESH, SHADED_SUN};
        use paragon_core::rendering::lights::sun::{LayoutSun, SceneLayout};

        let ambients = [(Vec3::new(0.2, 0.3, 0.4), None)];
        let rooms = RoomsLights {
            lamps: &[],
            fills: &[],
            probes: &[],
            ambients: &ambients,
            light_vis: Default::default(),
        };
        let layout = SceneLayout::Terrain(LayoutSun {
            direction: paragon_core::math::Vec3::new(0.0, 0.0, -1.0),
            level_colour: [1.0, 1.0, 1.0, 1.0],
            figure_colour: [1.0, 1.0, 1.0, 1.0],
            occludable: true,
        });
        // Subset 0 = shaded (does not start with -1); subset 1 = sunlit (starts with -1).
        let scene = SceneLights::new(3, layout, vec![vec![], vec![-1]], rooms);
        let prop_body = LevelBody {
            centre: Vec3::ZERO,
            radius: 1.0,
            room: None,
            kind: RENDERABLE_MESH,
            owner_prop: true,
        };
        let (shaded_choice, shaded_share) = scene.level_choice_with_subset(prop_body, None, Some(0));
        assert_eq!(shaded_share, SHADED_SUN);
        assert_eq!(shaded_choice.ambient, Vec3::new(0.2, 0.3, 0.4));

        let (_, sunlit_share) = scene.level_choice_with_subset(prop_body, None, Some(1));
        assert_eq!(sunlit_share, 1.0);
    }
}
