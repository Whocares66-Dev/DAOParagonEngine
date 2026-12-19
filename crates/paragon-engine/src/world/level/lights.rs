//! The level's lights: its rooms' layouts' lamps, probes and ambient lights, given to the scene's light manager (core's
//! `rendering::lights::manager`) as the level loads, and what the draw binds of them by index (a lamp's row in the
//! static meshes' instance buffer, a probe's irradiance and cube).
//!
//! A room's layout models (`_ll` the level's, `_lc` the figures') are the models whose lights the level brings; each
//! lamp joins the manager's list by its domain and staticness. The lights a level mesh is drawn with are chosen as it
//! loads ([`SceneLights::level_choice`]), and a figure's first ones likewise ([`LevelLights::for_figure`]); the frame's
//! choices after that are render/lights.rs's.

mod atmosphere;
mod layout;
mod scene;

pub(crate) use atmosphere::area_look_live;
pub(super) use atmosphere::{area_look, scene_layout};
pub(crate) use layout::{LevelLamp, LevelProbe};
pub(super) use layout::{draw_lamp, light_subsets, room_lights};
pub(crate) use scene::{FigureLightRole, SceneLights};
pub(super) use scene::{LevelBody, LevelChoice, RoomsLights};

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
#[cfg(test)]
use paragon_core::rendering::lights::sun::SceneLayout;

/// A new manager can reuse all the previous scene's numeric light IDs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct LightSceneId(u64);

impl LightSceneId {
    pub(super) fn new() -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

/// The level's lights, kept for what is placed on it after (an area's objects) and for the frame's choices.
#[derive(Resource)]
pub struct LevelLights {
    pub(crate) id: LightSceneId,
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
        Self::of_lamps_and_probes(lamps, fills, [], detail)
    }

    #[cfg(test)]
    pub(crate) fn of_lamps_and_probes(
        lamps: Vec<LevelLamp>,
        fills: Vec<LevelLamp>,
        probes: impl IntoIterator<Item = (Vec3, [f32; 48])>,
        detail: i32,
    ) -> Self {
        Self::of_room_lights(lamps, fills, probes, &[], detail)
    }

    /// A test level lit by its rooms' layouts' ambient lights alone, each with the room that placed it.
    #[cfg(test)]
    pub(crate) fn of_ambients(ambients: &[(Vec3, Option<i32>)], detail: i32) -> Self {
        Self::of_room_lights(Vec::new(), Vec::new(), [], ambients, detail)
    }

    /// A test level with explicit layout sun, light subsets, and room ambient lights.
    #[cfg(test)]
    pub(crate) fn of_sun_subsets(
        layout: SceneLayout,
        subsets: Vec<Vec<i32>>,
        ambients: &[(Vec3, Option<i32>)],
        detail: i32,
    ) -> Self {
        Self::of_scene(layout, subsets, Vec::new(), Vec::new(), [], ambients, detail)
    }

    #[cfg(test)]
    fn of_room_lights(
        lamps: Vec<LevelLamp>,
        fills: Vec<LevelLamp>,
        probes: impl IntoIterator<Item = (Vec3, [f32; 48])>,
        ambients: &[(Vec3, Option<i32>)],
        detail: i32,
    ) -> Self {
        Self::of_scene(SceneLayout::None, Vec::new(), lamps, fills, probes, ambients, detail)
    }

    #[cfg(test)]
    fn of_scene(
        layout: SceneLayout,
        subsets: Vec<Vec<i32>>,
        lamps: Vec<LevelLamp>,
        fills: Vec<LevelLamp>,
        probes: impl IntoIterator<Item = (Vec3, [f32; 48])>,
        ambients: &[(Vec3, Option<i32>)],
        detail: i32,
    ) -> Self {
        let probes: Vec<_> = probes
            .into_iter()
            .map(|(at, irradiance)| LevelProbe {
                at,
                irradiance,
                cube: String::new(),
                room: None,
            })
            .collect();
        let rooms = RoomsLights {
            lamps: &lamps,
            fills: &fills,
            probes: &probes,
            ambients,
            light_vis: Default::default(),
        };
        Self {
            id: LightSceneId::new(),
            scene: SceneLights::new(detail, layout, subsets, rooms),
            lamps,
            probes,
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

    /// Appends the level's lamps followed by its figure fills into `all`, returning `fills_from`.
    pub(super) fn extend_into(&self, all: &mut Vec<LevelLamp>) -> usize {
        all.reserve(self.lamps.len() + self.fills.len());
        all.extend_from_slice(&self.lamps);
        let from = all.len();
        all.extend_from_slice(&self.fills);
        from
    }

    /// The lamps a loader takes for figures: the level's, then the fills, from `fills_from`.
    pub(super) fn lamps_and_fills(&self) -> (Vec<LevelLamp>, usize) {
        let mut all = Vec::new();
        let from = self.extend_into(&mut all);
        (all, from)
    }

    /// A figure's first lights at a place in game space: the layout lamps and probe that reach its body.
    /// Figure lamp indices start at `fills_from` in the loader's lamps.
    pub(super) fn for_figure(
        &self,
        ground: Option<&crate::movement::ground::Ground>,
        at: Vec3,
        ambient: Vec3,
        fills_from: usize,
    ) -> ObjectLighting {
        let room = ground.and_then(|g| g.room_at(at.to_array()));
        let (lamps, figure_roles, probe) = self.scene.figure_choice(at, room, fills_from);
        ObjectLighting {
            lamps,
            figure_roles,
            ambient,
            probe,
            owner_prop: false,
            sun_scale: 1.0,
        }
    }

    /// What lights an object of that centre and radius (the game's space): the lamps and the probe its first choice
    /// gives it in its room, and the ambient. A game object's room is `CCObject::UpdateRoom` (0x00695D70): `RoomAt` of
    /// its place raised by its height; the callers give a metre above the place.
    ///
    /// `prop` is given for a model whose Object has the prop flag ([`ObjectLighting::owner_prop`]): `ChooseLightsOf`
    /// (0x004654E0) then sets both `chooseAmbient` and `useSubset` for `ChooseForLevel` (0x00464310), so the object's
    /// ambient is the ambient group's light in place of `ambient`, and `subset` — the walk-grid cell's light subset
    /// from `CCPlaceable::AddToScene` (0x0074F7A0, `Pathfinding::World::GetCellData` 0x00A46870, core's
    /// `WalkGrid::light_subset`; `None` / `-1` with no area or walk grid) — feeds `SetSunOf` (0x00462470), scaling
    /// `ObjectLighting::sun_scale` to `SHADED_SUN` (`0.1`) where the subset occludes the sun, which static materials
    /// apply to their sun uniform (`surface_materials/static_surface.rs`).
    pub(super) fn for_object(
        &self,
        ground: Option<&crate::movement::ground::Ground>,
        centre: Vec3,
        radius: f32,
        ambient: Vec3,
        rooms: Option<(i32, i32)>,
        prop: Option<PropLight>,
        subset: Option<usize>,
    ) -> ObjectLighting {
        let (room, second_room) = match rooms {
            Some((a, b)) if a >= 0 && b >= 0 && a != b => (Some(a), Some(b)),
            _ => (ground.and_then(|g| g.room_at(centre.to_array())), None),
        };
        let owner_prop = prop.is_some();
        let body = LevelBody {
            centre,
            radius,
            room,
            kind: paragon_core::rendering::lights::manager::RENDERABLE_MESH,
            owner_prop,
        };
        let (choice, sun_scale) = self.scene.level_choice_with_subset(body, second_room, subset);
        ObjectLighting {
            lamps: choice.lamps,
            figure_roles: Vec::new(),
            ambient: prop.map_or(ambient, |prop| prop.ambient.unwrap_or(choice.ambient)),
            probe: choice.probe,
            owner_prop,
            sun_scale,
        }
    }
}

/// What the light's choice takes of a model whose Object has the prop flag ([`ObjectLighting::owner_prop`]).
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(super) struct PropLight {
    /// PARAGON_AMBIENT's colour, which is drawn in place of the level's ambient light.
    pub(super) ambient: Option<Vec3>,
}

/// A renderable's layout lamp indices, ambient colour, probe, and per-object sun share.
#[derive(Clone)]
pub(super) struct ObjectLighting {
    pub(super) lamps: Vec<usize>,
    /// Per-lamp base-vs-extra split for figure materials (`for_figure`); empty for static level meshes.
    pub(super) figure_roles: Vec<FigureLightRole>,
    pub(super) ambient: Vec3,
    pub(super) probe: Option<usize>,
    /// The owner object's flag 0x10000 (ChooseLightsOf 0x004654E0 hands ChooseForLevel the ambient group only for an
    /// owner that has it, 0x00465533): set on an Object by each of its mesh nodes whose material's render class has
    /// "prop" (0x0055A050, class bit 0x10000000 -> flag 0x10000 through slot 0x9C of the Object), which only prop.mat's
    /// semantics have. A static shader's `ambient` is the area's only where this is set, for every mesh of the model:
    /// [`super::loader::DrawModel::owner_prop`], set by the model's spawn.
    pub(super) owner_prop: bool,
    /// Per-object sun share (`LightManagerDefault::SetSunOf` 0x00462470): `1.0` in open sun or on non-prop meshes,
    /// `SHADED_SUN` (`0.1`) for a prop whose walk-grid cell's light subset occludes the sun.
    pub(super) sun_scale: f32,
}

impl Default for ObjectLighting {
    fn default() -> Self {
        Self {
            lamps: Vec::new(),
            figure_roles: Vec::new(),
            ambient: Vec3::ZERO,
            probe: None,
            owner_prop: false,
            sun_scale: 1.0,
        }
    }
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
            // Level-domain lamps (including exact twins at the same positions) must NOT be applied to figures.
            vec![
                lamp(1.0, Some(1), true),
                lamp(2.0, Some(1), false),
                lamp(4.0, None, true),
                lamp(5.0, None, false),
            ],
            // >4 reaching figure-domain lamps (static + dynamic), plus one wrong-room and one out-of-range lamp.
            vec![
                lamp(1.0, Some(1), true),
                lamp(2.0, Some(1), true),
                lamp(3.0, Some(2), true),
                lamp(4.0, None, true),
                lamp(5.0, None, true),
                lamp(6.0, None, false),
                lamp(20.0, None, true),
            ],
            3,
        );
        let (lamps, fills_from) = lights.lamps_and_fills();
        let (chosen, figure_roles, probe) = lights.scene.figure_choice(Vec3::ZERO, Some(1), fills_from);
        assert!(
            chosen.iter().all(|&index| index >= fills_from),
            "level lamps must not be double-applied to figures: {chosen:?} (fills_from={fills_from})",
        );
        let lighting = super::ObjectLighting {
            lamps: chosen,
            figure_roles,
            ambient: Vec3::ZERO,
            probe,
            owner_prop: false,
            sun_scale: 1.0,
        };
        let mut params = DaoCharacterParams::default();
        set_character_lamps(&mut params, &lamps, &lighting);
        assert_eq!(params.misc.z, 5.0);
        // Top-3 FigureStatic lamps stay base-authored (`w == 0.0`); rank 4 static and dynamic are linear-extra (`w == 1.0`).
        assert_eq!(params.light_color[0].w, 0.0);
        assert_eq!(params.light_color[1].w, 0.0);
        assert_eq!(params.light_color[2].w, 0.0);
        assert_eq!(params.light_color[3].w, 1.0);
        assert_eq!(params.extra_lights.len(), 1);
        assert_eq!(params.extra_lights[0].pos_reach, Vec4::new(6.0, 0.0, 0.0, 10.0));
        assert_eq!(
            params.extra_lights[0].color,
            crate::render::lights::figure_light_colour(
                lamps[fills_from + 5].colour,
                1.0,
                super::FigureLightRole::LinearExtra,
            )
        );
    }

    /// `ChooseLightsOf` (0x004654E0) has `ChooseForLevel` (0x00464310) choose the ambient group only for an Object
    /// with the prop flag (0x00465533): such an object shall be drawn with the one ambient light the group holds, the
    /// brightest of the level's whatever its room (`ObjectNodeAmbientLight::Score` 0x0053D040), and any other object
    /// with the ambient it was given. PARAGON_AMBIENT's colour is drawn in place of the group's light.
    #[test]
    fn choose_lights_of_0x004654e0_gives_only_a_prop_the_ambient_groups_light() {
        use super::{LevelLights, PropLight};

        let (dim, bright) = (Vec3::new(0.1, 0.1, 0.1), Vec3::new(0.2, 0.3, 0.4));
        let lights = LevelLights::of_ambients(&[(dim, Some(1)), (bright, Some(7))], 3);
        let area = Vec3::splat(0.25);
        // Its two rooms given, so no room is asked of the level's ground.
        let lit = |prop| lights.for_object(None, Vec3::ZERO, 1.5, area, Some((1, 2)), prop, None);

        let plain = lit(None);
        assert_eq!((plain.ambient, plain.owner_prop, plain.sun_scale), (area, false, 1.0));
        let prop = lit(Some(PropLight::default()));
        assert_eq!((prop.ambient, prop.owner_prop, prop.sun_scale), (bright, true, 1.0));
        let overridden = lit(Some(PropLight { ambient: Some(area) }));
        assert_eq!(
            (overridden.ambient, overridden.owner_prop, overridden.sun_scale),
            (area, true, 1.0)
        );

        // A level with no ambient light leaves a prop's group empty: no ambient at all.
        let dark = LevelLights::of_ambients(&[], 3);
        let unlit = dark.for_object(
            None,
            Vec3::ZERO,
            1.5,
            area,
            Some((1, 2)),
            Some(PropLight::default()),
            None,
        );
        assert_eq!(
            (unlit.ambient, unlit.owner_prop, unlit.sun_scale),
            (Vec3::ZERO, true, 1.0)
        );
    }

    /// `LightManagerDefault::ChooseLightsOf` (0x004654E0) sets `useSubset = true` only for an Object flagged
    /// `0x10000` (prop), and `SetSunOf` (0x00462470) scales sun to `SHADED_SUN` (`0.1`) when `sunOccludable` is true
    /// and the subset is empty or does not begin with `-1`. A non-prop or an unoccluded / no-subset prop keeps `1.0`.
    #[test]
    fn set_sun_of_0x00462470_occludes_only_props_on_shaded_walk_grid_subsets() {
        use super::{LevelLights, PropLight};
        use paragon_core::rendering::lights::manager::SHADED_SUN;
        use paragon_core::rendering::lights::sun::{LayoutSun, SceneLayout};

        let layout = SceneLayout::Terrain(LayoutSun {
            direction: paragon_core::math::Vec3::new(0.0, 0.0, -1.0),
            level_colour: [1.0, 1.0, 1.0, 1.0],
            figure_colour: [1.0, 1.0, 1.0, 1.0],
            occludable: true,
        });
        // Subset 0 = shaded under roof (does not begin with -1); subset 1 = open sun (begins with -1).
        let lights = LevelLights::of_sun_subsets(layout, vec![vec![], vec![-1]], &[], 3);

        let shaded_prop = lights.for_object(
            None,
            Vec3::ZERO,
            1.5,
            Vec3::ZERO,
            Some((1, 2)),
            Some(PropLight::default()),
            Some(0),
        );
        assert_eq!(shaded_prop.sun_scale, SHADED_SUN);

        let sunlit_prop = lights.for_object(
            None,
            Vec3::ZERO,
            1.5,
            Vec3::ZERO,
            Some((1, 2)),
            Some(PropLight::default()),
            Some(1),
        );
        assert_eq!(sunlit_prop.sun_scale, 1.0);

        let off_grid_prop = lights.for_object(
            None,
            Vec3::ZERO,
            1.5,
            Vec3::ZERO,
            Some((1, 2)),
            Some(PropLight::default()),
            None,
        );
        assert_eq!(off_grid_prop.sun_scale, 1.0);

        let non_prop_on_shaded = lights.for_object(None, Vec3::ZERO, 1.5, Vec3::ZERO, Some((1, 2)), None, Some(0));
        assert_eq!(non_prop_on_shaded.sun_scale, 1.0);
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
