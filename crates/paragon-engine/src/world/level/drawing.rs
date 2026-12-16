//! The drawing of placed objects: a placeable's model and a creature's figure where they are placed, a creature's
//! clips, and what the scripts make after the load.

use super::MaterialDefinitions;
use crate::render::material::{
    DefaultTextures,
    static_mesh::{DaoStatic, SceneLights, StaticInstances},
};
use crate::render::render_path::{AreaLight, AreaLook};
use crate::world::level::creature_spawn::{Creature, DrawnAs};
use crate::world::level::lights::{LevelLamp, LevelLights, LevelProbe, ObjectLighting};
use crate::world::level::loader::{AreaRenderCache, Loader};
use crate::world::level::model_tree::{Assembly, spawn_model_tree};
use bevy::mesh::skinning::SkinnedMeshInverseBindposes;
use bevy::prelude::*;
use std::sync::Arc;

mod animation;
mod runtime;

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

/// Separate from DrawAssets so the loader and the drawing can borrow their stores together.
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct FigureAssets<'w> {
    light: Res<'w, AreaLight>,
    pub(super) level_lights: Option<Res<'w, LevelLights>>,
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
            ambient: self.light.ambient,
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
    pub(super) ambient: Vec3,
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
        object_lighting(self.lights, at, self.ambient, None)
    }

    /// A placeable drawn as the model named (a body bag's corpse model, `draw_made`).
    ///
    /// Left: the model's light subset. `CCPlaceable::AddToScene` (0x0074F7A0, 0x0074F86C to 0x0074F8EA) hands the model
    /// (its slot 0x38, `AnimBase::SetFlaggedMeshValue` 0x00A61920) the light subset of the walk grid's cell under the
    /// placeable's place (`Pathfinding::World::GetCellData` 0x00A46870, core's `WalkGrid::light_subset`; -1 with no
    /// area or no pathfinding world), which `AnimBase::SetMeshes28` (0x00A61500) writes into each mesh where the
    /// model's Object is flagged 0x10000 (`ObjectLighting::owner_prop`) or the mesh itself 0x4000. Its only reader is
    /// the light manager's choice for a drawn mesh, each frame (`LightSubsetOf` 0x004622C0, from `ChooseForLevel`
    /// 0x00464310 for such an Object and from `ChooseForMoving` 0x00464560): the share of the sun (`SetSunOf`
    /// 0x00462470) and the subset given to the static lights' choice. A placeable here is lit once, as it is drawn
    /// (`object_lighting`, including both linked rooms), by a material that holds the whole sun for every object drawn with
    /// it: the state's eased share of the sun is not kept, so the index that would shade it is not either.
    pub(super) fn draw_placeable_as(&mut self, placed: &crate::world::area::Placed, model: &str) -> (Entity, usize) {
        let entity = self.commands.spawn_empty().id();
        self.draw_placeable_into(
            entity,
            &placed.template,
            Transform::from_translation(placed.at).with_rotation(placed.turn),
            model,
            Some(placed.rooms),
        )
    }

    fn draw_placeable_into(
        &mut self,
        entity: Entity,
        template: &str,
        transform: Transform,
        model: &str,
        rooms: Option<(i32, i32)>,
    ) -> (Entity, usize) {
        let entity = self.place_into(entity, format!("placeable {template}"), transform);
        let lighting = object_lighting(self.lights, transform.translation, self.ambient, rooms);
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
            Some(lights) => lights.for_figure(at + Vec3::Z, self.ambient, self.fills_from),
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

fn object_lighting(lights: Option<&LevelLights>, at: Vec3, ambient: Vec3, rooms: Option<(i32, i32)>) -> ObjectLighting {
    let centre = at + Vec3::Z;
    let radius = 1.5;
    lights.map_or_else(
        || ObjectLighting {
            lamps: Vec::new(),
            figure_roles: Vec::new(),
            ambient,
            probe: None,
            owner_prop: false,
        },
        |lights| lights.for_object(centre, radius, ambient, rooms),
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
    use super::object_lighting;
    use crate::world::level::lights::{LevelLamp, LevelLights};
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
            let lighting = object_lighting(Some(&lights), Vec3::ZERO, Vec3::ZERO, Some(pair));
            assert_eq!(lighting.lamps, [4, 1, 2]);
        }
    }

    #[test]
    fn object_lighting_keeps_only_ranked_static_lamps_from_level_choice() {
        let ambient = Vec3::splat(0.25);
        let high = LevelLights::of_lamps(test_lamps(), Vec::new(), 2);
        let lighting = object_lighting(Some(&high), Vec3::ZERO, ambient, None);
        assert_eq!(lighting.lamps, vec![3, 4, 1]);
        assert_eq!(lighting.ambient, ambient);

        let low = LevelLights::of_lamps(test_lamps(), Vec::new(), 0);
        let lighting = object_lighting(Some(&low), Vec3::ZERO, ambient, None);
        assert_eq!(lighting.lamps, vec![3]);
        assert_eq!(lighting.ambient, ambient);
    }
}
