//! The drawing of placed objects: a placeable's model and a creature's figure where they are placed, a creature's
//! clips, and what the scripts make after the load.

use super::MaterialDefinitions;
use crate::render::material::{
    DefaultTextures,
    static_mesh::{DaoStatic, SceneLights, StaticInstances},
};
use crate::render::render_path::{AreaLight, AreaLook};
use crate::vector::ToCore;
use crate::world::level::creature_spawn::{Creature, DrawnAs};
use crate::world::level::lights::{LevelLamp, LevelLights, LevelProbe, ObjectLighting, PropLight};
use crate::world::level::loader::{AreaRenderCache, Loader};
use crate::world::level::model_tree::{Assembly, spawn_model_tree};
use bevy::mesh::skinning::SkinnedMeshInverseBindposes;
use bevy::prelude::*;
use paragon_core::ai::pathfinding::grid::WalkGrid;
use std::sync::Arc;

mod animation;
mod runtime;

pub(super) use animation::{BodyOptions, build_creature_body};
pub use runtime::{DrawModel, corpse_model_of, draw_made, draw_models};

/// The stores shared by area, runtime, cutscene and paperdoll drawing.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct DrawBatch<'w, 's> {
    pub(super) commands: Commands<'w, 's>,
    pub(super) definitions: Res<'w, MaterialDefinitions>,
    pub(super) defaults: Res<'w, DefaultTextures>,
    pub(super) look: Res<'w, AreaLook>,
    pub(super) assets: DrawAssets<'w>,
    pub(super) figures: FigureAssets<'w>,
}

impl DrawBatch<'_, '_> {
    /// Builds a [`Loader`] and [`Drawing`] over this batch's stores for `root` and runs `call`.
    pub(super) fn with_drawing<R>(
        &mut self,
        install: &Arc<paragon_assets::Index>,
        root: Entity,
        call: impl FnOnce(&mut Drawing<'_, '_, '_, '_>) -> R,
    ) -> R {
        let (mut loader, fills_from) = self.assets.loader(
            install,
            &self.definitions.0,
            &self.defaults,
            *self.look,
            self.figures.level_lights.as_deref(),
        );
        let mut d = self.figures.drawing(&mut loader, &mut self.commands, root, fills_from);
        call(&mut d)
    }
}

/// Separate from DrawAssets so the loader and the drawing can borrow their stores together.
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct FigureAssets<'w> {
    light: Res<'w, AreaLight>,
    settings: Option<Res<'w, crate::settings::Settings>>,
    pub(super) level_lights: Option<Res<'w, LevelLights>>,
    pub(super) ground: Option<Res<'w, crate::movement::ground::Ground>>,
    bindposes: ResMut<'w, Assets<SkinnedMeshInverseBindposes>>,
    pub(super) clips: crate::audio::creature_sound::NamedClips<'w>,
    graphs: ResMut<'w, Assets<AnimationGraph>>,
}

impl FigureAssets<'_> {
    pub(super) fn drawing<'l, 'a, 'w, 's>(
        &'l mut self,
        loader: &'l mut Loader<'a>,
        commands: &'l mut Commands<'w, 's>,
        root: Entity,
        fills_from: usize,
    ) -> Drawing<'l, 'a, 'w, 's> {
        Drawing {
            loader,
            commands,
            root,
            fills_from,
            bindposes: &mut self.bindposes,
            clips: &mut self.clips.assets,
            names: &mut self.clips.names,
            graphs: &mut self.graphs,
            cache: &mut self.clips.cache,
            lights: self.level_lights.as_deref(),
            ground: self.ground.as_deref(),
            ambient: self.light.ambient,
            ambient_override: ambient_override(self.settings.as_deref(), &self.light),
            made_clips: Vec::new(),
        }
    }
}

/// What drawing a placed object takes: the loader, the commands and assets, the creatures' clips
/// made so far, the level's lights and the root (spawn_area at an area's load, draw_made after).
pub(super) struct Drawing<'l, 'a, 'w, 's> {
    pub(super) loader: &'l mut Loader<'a>,
    pub(super) commands: &'l mut Commands<'w, 's>,
    pub(super) bindposes: &'l mut Assets<SkinnedMeshInverseBindposes>,
    pub(super) clips: &'l mut Assets<AnimationClip>,
    pub(super) names: &'l mut crate::audio::creature_sound::ClipNames,
    pub(super) graphs: &'l mut Assets<AnimationGraph>,
    /// The area's figure clips made so far, shared with what a creature fetches later (`creature::anim::ClipCache`).
    pub(super) cache: &'l mut crate::creature::anim::ClipCache,
    pub(super) lights: Option<&'l LevelLights>,
    pub(super) ground: Option<&'l crate::movement::ground::Ground>,
    pub(super) ambient: Vec3,
    /// PARAGON_AMBIENT's colour where it is set ([`ambient_override`]).
    ambient_override: Option<Vec3>,
    pub(super) fills_from: usize,
    pub(super) root: Entity,
    /// Clips being made on the pool, under handles reserved in `clips` and filled when the drawing ends (issue #93).
    pub(super) made_clips: Vec<(Handle<AnimationClip>, crate::world::pool::Waiting<AnimationClip>)>,
}

/// Hands pending pool animation clips to the world's non-blocking [`super::pending::PendingAssets`]
/// queue when asynchronous streaming is active, or drains synchronously when `load_sync` is enabled
/// or no queue resource exists.
impl Drop for Drawing<'_, '_, '_, '_> {
    fn drop(&mut self) {
        if self.loader.stream_async
            && !self.loader.picture_stats.load_sync()
            && let Some(queue) = self.loader.pending_assets.as_deref_mut()
        {
            queue.push_clips(std::mem::take(&mut self.made_clips));
            return;
        }
        let _phase = paragon_assets::profile::phase("waiting for the pool's clips");
        for (handle, waiting) in std::mem::take(&mut self.made_clips) {
            if let Some(clip) = waiting.wait() {
                _ = self.clips.insert(handle.id(), clip);
            } else {
                warn!("a clip was not made");
            }
        }
    }
}

impl Drawing<'_, '_, '_, '_> {
    pub(super) fn place(&mut self, name: String, at: &crate::world::area::Placed) -> Entity {
        let entity = self.commands.spawn_empty().id();
        self.place_into(entity, name, Transform::from_translation(at.at).with_rotation(at.turn))
    }

    /// An entity made already put where an object is placed, under the root.
    fn place_into(&mut self, entity: Entity, name: String, transform: Transform) -> Entity {
        self.commands
            .entity(entity)
            .insert((Name::new(name), transform, Visibility::default(), ChildOf(self.root)));
        entity
    }

    /// An object's light: the lamps reaching a ball of a metre and a half about its middle (a metre
    /// above its place), its nearest probe, the area's ambient.
    fn lighting_at(&self, at: Vec3) -> ObjectLighting {
        object_lighting(self.lights, self.ground, at, self.ambient, None, None, None)
    }

    /// A placeable drawn as the model named (a body bag's corpse model, `draw_made`). It is lit once, as it is drawn
    /// ([`object_lighting`], including both linked rooms and the walk-grid cell's light subset), and as a prop where
    /// its model's Object has the prop flag ([`prop_light`]).
    pub(super) fn draw_placeable_as(
        &mut self,
        placed: &crate::world::area::Placed,
        model: &str,
        light_subset: Option<usize>,
    ) -> (Entity, usize) {
        let entity = self.commands.spawn_empty().id();
        self.draw_placeable_into(
            entity,
            &placed.template,
            Transform::from_translation(placed.at).with_rotation(placed.turn),
            model,
            Some(placed.rooms),
            light_subset,
        )
    }

    fn draw_placeable_into(
        &mut self,
        entity: Entity,
        template: &str,
        transform: Transform,
        model: &str,
        rooms: Option<(i32, i32)>,
        light_subset: Option<usize>,
    ) -> (Entity, usize) {
        let entity = self.place_into(entity, format!("placeable {template}"), transform);
        let prop = prop_light(self.loader, model, self.ambient_override);
        let lighting = object_lighting(
            self.lights,
            self.ground,
            transform.translation,
            self.ambient,
            rooms,
            prop,
            light_subset,
        );
        let mut own = Assembly::default();
        // Its nodes animated by it (a door's leaf, a chest's lid: rigid nodes its state's clips move,
        // doors.rs), their rest translations kept for the clips' offsets.
        let _phase = paragon_assets::profile::phase("draw_placeable (self)");
        let drawn = spawn_model_tree(
            self.loader,
            self.commands,
            self.bindposes,
            entity,
            model,
            &lighting,
            Some(entity),
            &mut own,
            true,
        );
        self.commands.entity(entity).insert(placeable_parts(
            entity,
            model,
            crate::world::doors::PlaceableRest(own.translations),
        ));
        (entity, drawn)
    }

    /// A creature assembled from its template where it is placed.
    pub(super) fn draw_creature(
        &mut self,
        placed: &crate::world::area::Placed,
        look: Option<&paragon_assets::Look>,
    ) -> (Entity, Creature) {
        let entity = self.commands.spawn_empty().id();
        self.draw_creature_into(entity, placed, look)
    }

    /// The same into an entity made already (a cutscene's figure).
    pub(super) fn draw_creature_into(
        &mut self,
        entity: Entity,
        placed: &crate::world::area::Placed,
        look: Option<&paragon_assets::Look>,
    ) -> (Entity, Creature) {
        self.draw_figure(
            entity,
            &placed.template,
            Transform::from_translation(placed.at).with_rotation(placed.turn),
            look,
        )
    }

    pub(super) fn draw_figure(
        &mut self,
        entity: Entity,
        template: &str,
        transform: Transform,
        look: Option<&paragon_assets::Look>,
    ) -> (Entity, Creature) {
        self.draw_figure_with(entity, template, transform, look, false)
    }

    pub(super) fn draw_figure_with(
        &mut self,
        entity: Entity,
        template: &str,
        transform: Transform,
        look: Option<&paragon_assets::Look>,
        skip_vfx_meshes: bool,
    ) -> (Entity, Creature) {
        let entity = self.place_into(entity, format!("creature {template}"), transform);
        let at = transform.translation;
        let lighting = match self.lights {
            Some(lights) => lights.for_figure(self.ground, at + Vec3::Z, self.ambient, self.fills_from),
            None => self.lighting_at(at),
        };
        let built = super::creature_spawn::spawn_creature_with(
            self.loader,
            self.commands,
            self.bindposes,
            entity,
            template,
            look,
            &lighting,
            Some(entity),
            skip_vfx_meshes,
        );
        self.commands
            .entity(entity)
            .insert(DrawnAs(built.appearance.unwrap_or(0)));
        (entity, built)
    }
}

/// A placeable has a single model. Its effect emitters use that model's physics shapes on
/// the same animated nodes as its state clips (for example, the body and lid of a chest).
pub(crate) fn placeable_parts(owner: Entity, model: &str, rest: crate::world::doors::PlaceableRest) -> impl Bundle {
    (
        rest,
        crate::creature::model_parts::PhysicsPart {
            model: model.to_owned(),
            scope: owner,
            order: 0,
            item: false,
        },
    )
}

/// The first GPU `SceneLights` index of the current level's lamps, shared with models drawn after
/// load and the flicker updater.
#[derive(Resource)]
pub(crate) struct StaticLevelLamps {
    pub(crate) first: u32,
}

/// PARAGON_AMBIENT's colour where the switch is set: the area's ambient is then that colour (layout.rs), and it is drawn
/// in place of the level's ambient light, a prop's included.
fn ambient_override(settings: Option<&crate::settings::Settings>, light: &AreaLight) -> Option<Vec3> {
    settings
        .is_some_and(|settings| settings.graphics.ambient.is_some())
        .then_some(light.ambient)
}

/// What the light's choice takes of `model` where its Object has the prop flag (some mesh of it is drawn with a
/// prop-class material, [`ObjectLighting::owner_prop`]): known before the model is lit, so that the choice made for it
/// is a prop's. None for any other model, and for one that does not load.
fn prop_light(loader: &mut Loader, model: &str, ambient_override: Option<Vec3>) -> Option<PropLight> {
    let model = loader.draw_model(model)?;
    model.owner_prop(loader).then_some(PropLight {
        ambient: ambient_override,
    })
}

/// Walk-grid cell light subset at a game-space position (`CCPlaceable::AddToScene` 0x0074F7A0 ->
/// `Pathfinding::World::GetCellData` 0x00A46870 -> `WalkGrid::light_subset`); `None` (`-1`) without a walk grid.
pub(super) fn walk_grid_light_subset(grid: Option<&WalkGrid>, at: Vec3) -> Option<usize> {
    grid?.light_subset(at.truncate().core())
}

/// An object's light at its place: the choice made for a ball of a metre and a half about a point a metre above it
/// ([`LevelLights::for_object`]), as a prop's where `prop` is given (with its walk-grid cell's `light_subset`);
/// with no level lights, the ambient alone and full sun (`1.0`).
fn object_lighting(
    lights: Option<&LevelLights>,
    ground: Option<&crate::movement::ground::Ground>,
    at: Vec3,
    ambient: Vec3,
    rooms: Option<(i32, i32)>,
    prop: Option<PropLight>,
    light_subset: Option<usize>,
) -> ObjectLighting {
    let centre = at + Vec3::Z;
    let radius = 1.5;
    lights.map_or_else(
        || ObjectLighting {
            lamps: Vec::new(),
            figure_roles: Vec::new(),
            ambient,
            probe: None,
            owner_prop: prop.is_some(),
            sun_scale: 1.0,
        },
        |lights| lights.for_object(ground, centre, radius, ambient, rooms, prop, light_subset),
    )
}

/// The asset stores a level's drawing adds to, as one system parameter.
#[derive(bevy::ecs::system::SystemParam)]
pub struct DrawAssets<'w> {
    pub(super) meshes: ResMut<'w, Assets<Mesh>>,
    pub(super) standard: ResMut<'w, Assets<StandardMaterial>>,
    pub(super) statics: ResMut<'w, Assets<DaoStatic>>,
    pub(super) instances: ResMut<'w, StaticInstances>,
    pub(super) scene_lights: ResMut<'w, SceneLights>,
    pub(super) level_static_lamps: Option<Res<'w, StaticLevelLamps>>,
    pub(super) terrains: ResMut<'w, Assets<crate::render::material::terrain::DaoTerrain>>,
    pub(super) skies: ResMut<'w, Assets<crate::render::material::sky::DaoSky>>,
    pub(super) clouds: ResMut<'w, Assets<crate::render::material::sky::DaoClouds>>,
    pub(super) vistas: ResMut<'w, Assets<crate::render::material::terrain::DaoVista>>,
    pub(super) distortions: ResMut<'w, Assets<crate::render::material::distortion::DaoDistortion>>,
    pub(super) waters: ResMut<'w, Assets<crate::render::material::water::DaoWater>>,
    pub(super) flows: ResMut<'w, Assets<crate::render::material::water::DaoFlowingWater>>,
    pub(super) lavas: ResMut<'w, Assets<crate::render::material::water::DaoLava>>,
    pub(super) characters: ResMut<'w, Assets<crate::render::material::character::DaoCharacter>>,
    pub(super) images: ResMut<'w, Assets<Image>>,
    pub(super) picture_stats: ResMut<'w, super::pictures::PictureStats>,
    pub(super) pending_assets: Option<ResMut<'w, super::pending::PendingAssets>>,
    pub(super) area_cache: ResMut<'w, AreaRenderCache>,
    pub(super) hero_morphs: Option<Res<'w, crate::creature::character::HeroMorphs>>,
}

impl DrawAssets<'_> {
    /// A loader adding to these stores over `install`'s files, with the level's `look` and, from `lights`, every room's
    /// lamps and fills and its baked probes; and where in the lamps the fills begin (none without lights).
    pub(super) fn loader<'a>(
        &'a mut self,
        install: &'a std::sync::Arc<paragon_assets::Index>,
        definitions: &'a paragon_assets::Materials,
        defaults: &'a DefaultTextures,
        look: AreaLook,
        lights: Option<&LevelLights>,
    ) -> (Loader<'a>, usize) {
        let (lamps, fills_from) = lights.map_or((Vec::new(), 0), LevelLights::lamps_and_fills);
        let probes = lights.map_or_default(|l| l.probes.clone());
        (
            self.loader_with_lights(install, definitions, defaults, look, lamps, probes),
            fills_from,
        )
    }

    fn loader_with_lights<'a>(
        &'a mut self,
        install: &'a Arc<paragon_assets::Index>,
        definitions: &'a paragon_assets::Materials,
        defaults: &'a DefaultTextures,
        look: AreaLook,
        lamps: Vec<LevelLamp>,
        probes: Vec<LevelProbe>,
    ) -> Loader<'a> {
        let first = self.level_static_lamps.as_deref().map(|level| level.first);
        let mut loader = self.scene_loader(install, definitions, defaults, look);
        loader.first_scene_light = first;
        loader.lamps = lamps;
        loader.probes = probes;
        loader
    }

    pub(super) fn scene_loader<'a>(
        &'a mut self,
        install: &'a Arc<paragon_assets::Index>,
        definitions: &'a paragon_assets::Materials,
        defaults: &'a DefaultTextures,
        look: AreaLook,
    ) -> Loader<'a> {
        self.area_cache.cache.material_context = None;
        Loader {
            install,
            shared: install.clone(),
            definitions,
            meshes: &mut self.meshes,
            standard: &mut self.standard,
            statics: &mut self.statics,
            instances: &mut self.instances,
            scene_lights: &mut self.scene_lights,
            first_scene_light: None,
            terrains: &mut self.terrains,
            skies: &mut self.skies,
            clouds: &mut self.clouds,
            vistas: &mut self.vistas,
            distortions: &mut self.distortions,
            waters: &mut self.waters,
            flows: &mut self.flows,
            lavas: &mut self.lavas,
            characters: &mut self.characters,
            images: &mut self.images,
            picture_stats: &mut self.picture_stats,
            defaults,
            hero_morphs: self.hero_morphs.as_deref(),
            lamps: Vec::new(),
            probes: Vec::new(),
            look,
            cache: &mut self.area_cache.cache,
            pending: Vec::new(),
            pending_assets: self.pending_assets.as_deref_mut(),
            stream_async: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ambient_override, object_lighting};
    use crate::world::level::lights::{LevelLamp, LevelLights, PropLight};
    use bevy::prelude::*;

    fn test_lamps() -> Vec<LevelLamp> {
        let lamp = |x: f32, colour: f32, radius: f32, is_static: bool| LevelLamp {
            at: Vec3::new(x, 0.0, 1.0),
            colour: Vec3::splat(colour),
            radius,
            version: 0,
            is_static,
            room: None,
            flicker: Default::default(),
        };
        vec![
            lamp(5.0, 0.2, 10.0, true),  // 0: dim & far
            lamp(2.0, 0.7, 10.0, true),  // 1: top 3 (#3)
            lamp(4.0, 0.3, 10.0, true),  // 2: dimmer
            lamp(0.5, 1.0, 10.0, true),  // 3: brightest & closest (#1)
            lamp(1.0, 0.9, 10.0, true),  // 4: second (#2)
            lamp(20.0, 2.0, 3.0, true),  // 5: out of range
            lamp(0.0, 2.0, 10.0, false), // 6: dynamic lamp
        ]
    }

    #[test]
    fn a_placeable_between_rooms_ranks_both_sides_together_and_excludes_unrelated_rooms() {
        let mut lamps = test_lamps();
        // The closest and farthest are outside the pair. Four eligible lamps compete for three slots.
        for (lamp, room) in lamps.iter_mut().zip([1, 1, 2, 3, 2, 3, 2]) {
            lamp.room = Some(room);
        }
        let lights = LevelLights::of_lamps(lamps, Vec::new(), 2);
        for pair in [(1, 2), (2, 1)] {
            let lighting = object_lighting(Some(&lights), None, Vec3::ZERO, Vec3::ZERO, Some(pair), None, None);
            assert_eq!(lighting.lamps, [1, 2, 4]);
        }
    }

    #[test]
    fn object_lighting_keeps_only_ranked_static_lamps_from_level_choice() {
        let ambient = Vec3::splat(0.25);
        let high = LevelLights::of_lamps(test_lamps(), Vec::new(), 2);
        let lighting = object_lighting(Some(&high), None, Vec3::ZERO, ambient, None, None, None);
        assert_eq!(lighting.lamps, vec![1, 3, 4]);
        assert_eq!(lighting.ambient, ambient);

        let low = LevelLights::of_lamps(test_lamps(), Vec::new(), 0);
        let lighting = object_lighting(Some(&low), None, Vec3::ZERO, ambient, None, None, None);
        assert_eq!(lighting.lamps, vec![3]);
        assert_eq!(lighting.ambient, ambient);
    }

    /// A model whose Object has the prop flag is lit as a prop from the first (`ChooseLightsOf` 0x004654E0): with the
    /// level's lights it takes the ambient group's light, both linked rooms given; with none it is flagged still and
    /// keeps the ambient it was given.
    #[test]
    fn a_prop_placeable_is_lit_as_a_prop_when_it_is_drawn() {
        let (area, chosen) = (Vec3::splat(0.25), Vec3::new(0.2, 0.3, 0.4));
        let lights = LevelLights::of_ambients(&[(chosen, None)], 2);
        let prop = Some(PropLight::default());
        let lit = object_lighting(Some(&lights), None, Vec3::ZERO, area, Some((1, 2)), prop, None);
        assert_eq!((lit.ambient, lit.owner_prop, lit.sun_scale), (chosen, true, 1.0));
        let plain = object_lighting(Some(&lights), None, Vec3::ZERO, area, Some((1, 2)), None, None);
        assert_eq!((plain.ambient, plain.owner_prop, plain.sun_scale), (area, false, 1.0));
        let unlit = object_lighting(None, None, Vec3::ZERO, area, None, prop, None);
        assert_eq!((unlit.ambient, unlit.owner_prop, unlit.sun_scale), (area, true, 1.0));
    }

    /// `CCPlaceable::AddToScene` (0x0074F7A0) reads the walk-grid cell's light subset (`WalkGrid::light_subset`),
    /// shading a prop on an occluded cell to `SHADED_SUN` (`0.1`) while keeping `1.0` for sunlit cells and non-props.
    #[test]
    fn prop_on_occluded_walk_grid_cell_gets_shaded_sun_share() {
        use super::walk_grid_light_subset;
        use paragon_core::ai::pathfinding::grid::{Grid, WalkGrid};
        use paragon_core::rendering::lights::manager::SHADED_SUN;
        use paragon_core::rendering::lights::sun::{LayoutSun, SceneLayout};

        let grid = WalkGrid::new(Grid {
            columns: 2,
            rows: 1,
            cell_size: 2.0,
            cells: vec![0, 0],
            light_subsets: vec![0, 1],
            ..Default::default()
        });
        let layout = SceneLayout::Terrain(LayoutSun {
            direction: paragon_core::math::Vec3::new(0.0, 0.0, -1.0),
            level_colour: [1.0, 1.0, 1.0, 1.0],
            figure_colour: [1.0, 1.0, 1.0, 1.0],
            occludable: true,
        });
        let lights = LevelLights::of_sun_subsets(layout, vec![vec![], vec![-1]], &[], 3);
        let under_roof = Vec3::new(0.5, 0.5, 0.0);
        let in_open = Vec3::new(2.5, 0.5, 0.0);

        let shaded_subset = walk_grid_light_subset(Some(&grid), under_roof);
        let sunlit_subset = walk_grid_light_subset(Some(&grid), in_open);
        assert_eq!(shaded_subset, Some(0));
        assert_eq!(sunlit_subset, Some(1));
        assert_eq!(walk_grid_light_subset(None, under_roof), None);

        let prop_under_roof = object_lighting(
            Some(&lights),
            None,
            under_roof,
            Vec3::ZERO,
            Some((1, 2)),
            Some(PropLight::default()),
            shaded_subset,
        );
        assert_eq!(prop_under_roof.sun_scale, SHADED_SUN);

        let prop_in_open = object_lighting(
            Some(&lights),
            None,
            in_open,
            Vec3::ZERO,
            Some((1, 2)),
            Some(PropLight::default()),
            sunlit_subset,
        );
        assert_eq!(prop_in_open.sun_scale, 1.0);

        let non_prop_under_roof = object_lighting(
            Some(&lights),
            None,
            under_roof,
            Vec3::ZERO,
            Some((1, 2)),
            None,
            shaded_subset,
        );
        assert_eq!(non_prop_under_roof.sun_scale, 1.0);
    }

    /// PARAGON_AMBIENT set makes the area's ambient the colour drawn in place of the level's ambient light; unset, or
    /// with no settings, the level's own is drawn.
    #[test]
    fn the_ambient_switch_overrides_only_when_it_is_set() {
        use crate::render::render_path::AreaLight;
        use crate::settings::Settings;

        let light = AreaLight {
            ambient: Vec3::new(0.5, 0.25, 0.125),
        };
        let mut settings = Settings::default();
        assert_eq!(ambient_override(None, &light), None);
        assert_eq!(ambient_override(Some(&settings), &light), None);
        settings.graphics.ambient = Some(light.ambient);
        assert_eq!(ambient_override(Some(&settings), &light), Some(light.ambient));
    }
}
