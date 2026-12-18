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
            ambients: &[],
            light_vis: Default::default(),
        };
        Self {
            id: LightSceneId::new(),
            scene: SceneLights::new(detail, SceneLayout::None, Vec::new(), rooms),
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

    /// The lamps a loader takes for figures: the level's, then the fills, from `fills_from`.
    pub(super) fn lamps_and_fills(&self) -> (Vec<LevelLamp>, usize) {
        let from = self.lamps.len();
        let mut all = Vec::with_capacity(from + self.fills.len());
        all.extend_from_slice(&self.lamps);
        all.extend_from_slice(&self.fills);
        (all, from)
    }

    /// A figure's first lights at a place in game space: the layout lamps and probe that reach its body.
    /// Figure lamp indices start at `fills_from` in the loader's lamps.
    pub(super) fn for_figure(&self, at: Vec3, ambient: Vec3, fills_from: usize) -> ObjectLighting {
        let room = crate::movement::ground::current().and_then(|g| g.room_at(at.to_array()));
        let (lamps, figure_roles, probe) = self.scene.figure_choice(at, room, fills_from);
        ObjectLighting {
            lamps,
            figure_roles,
            ambient,
            probe,
            owner_prop: false,
        }
    }

    /// What lights an object of that centre and radius (the game's space): the lamps and the probe its first choice
    /// gives it in its room, and the ambient. A game object's room is `CCObject::UpdateRoom` (0x00695D70): `RoomAt` of
    /// its place raised by its height; the callers give a metre above the place.
    pub(super) fn for_object(
        &self,
        centre: Vec3,
        radius: f32,
        ambient: Vec3,
        rooms: Option<(i32, i32)>,
    ) -> ObjectLighting {
        let (room, second_room) = match rooms {
            Some((a, b)) if a >= 0 && b >= 0 && a != b => (Some(a), Some(b)),
            _ => (
                crate::movement::ground::current().and_then(|g| g.room_at(centre.to_array())),
                None,
            ),
        };
        let body = LevelBody {
            centre,
            radius,
            room,
            kind: paragon_core::rendering::lights::manager::RENDERABLE_MESH,
            owner_prop: false,
        };
        let LevelChoice { lamps, probe, .. } = self.scene.level_choice_with_second_room(body, second_room);
        ObjectLighting {
            lamps,
            figure_roles: Vec::new(),
            ambient,
            probe,
            owner_prop: false,
        }
    }
}

/// A renderable's layout lamp indices, ambient colour and probe.
#[derive(Clone, Default)]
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
