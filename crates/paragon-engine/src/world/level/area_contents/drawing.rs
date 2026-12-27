//! Draw the shown area and attach its rules objects after they are created.

use crate::movement::walk::LevelGrid;
use crate::save::savegame::SavedObject;
use crate::world::area::Area;
use crate::world::level::ShownArea;
use crate::world::level::creature_spawn::Creature;
use crate::world::level::drawing::{DrawBatch, Drawing, walk_grid_light_subset};
use crate::world::level::prepared::ModelChunkFlags;
use bevy::ecs::system::SystemParam;
use bevy::ecs::world::CommandQueue;
use bevy::prelude::*;
use paragon_assets::Index;
use paragon_core::ai::pathfinding::{area_grids::AreaGrids, grid::WalkGrid};
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object_table::Objects;
use std::sync::Arc;

/// What the area's load draws with: the commands, the install's materials, the level's light and the asset stores.
#[derive(SystemParam)]
pub struct AreaDraw<'w, 's> {
    batch: DrawBatch<'w, 's>,
    settings: Option<Res<'w, crate::settings::Settings>>,
}

/// The drawing of the area shown carried between its turns, the rules changed between them: the loader's files read and
/// made ready, its pictures and clips under way on the pool, the level's lamps and probes.
pub(super) struct Pen {
    root: Entity,
    // These commands must wait until the rules have built the entire list.
    queue: CommandQueue,
    pending: Vec<crate::world::level::pictures::Pending>,
    made_clips: Vec<(Handle<AnimationClip>, crate::world::pool::Waiting<AnimationClip>)>,
    lamps: Vec<crate::world::level::lights::LevelLamp>,
    probes: Vec<crate::world::level::lights::LevelProbe>,
    fills_from: usize,
}

impl Pen {
    /// Prepare the level's lamps, probes, placeable models, and creature files, and start a fresh clip cache for the
    /// list.
    pub(super) fn begin(
        (In(root), InRef(area), InRef(creature_looks), InRef(placeable_models)): (
            In<Entity>,
            InRef<Area>,
            InRef<[Option<paragon_assets::Look>]>,
            InRef<[Option<String>]>,
        ),
        install: Res<super::Install>,
        mut params: AreaDraw,
    ) -> Self {
        // The list's clips made anew: the cache's are let go with the areas whose figures held them.
        let clips = &mut params.batch.figures.clips;
        clips.cache.clear();
        clips.names.retain_live(&clips.assets);
        let (lamps, fills_from, probes) = params.batch.figures.level_lights.as_ref().map_or_else(
            || (Vec::new(), 0, Vec::new()),
            |lights| {
                let (lamps, fills_from) = lights.lamps_and_fills();
                (lamps, fills_from, lights.probes.clone())
            },
        );
        let definitions = params.batch.definitions.0.clone();
        let load_sync = params.settings.as_ref().is_some_and(|s| s.load_sync);
        let mut pen = Self {
            root,
            queue: CommandQueue::default(),
            pending: Vec::new(),
            made_clips: Vec::new(),
            lamps,
            probes,
            fills_from,
        };
        pen.turn(params, &install.0, false, |d| {
            let missing_placeables: Vec<_> = placeable_models
                .iter()
                .flatten()
                .filter(|model| !d.loader.cache.prepared.models.contains_key(&model.to_ascii_lowercase()))
                .map(|model| (model.clone(), ModelChunkFlags::PLAIN))
                .collect();
            d.loader
                .prepare_models_async(&definitions, load_sync, missing_placeables);
            d.loader.prepare_creatures_with(
                Some(&definitions),
                load_sync,
                area.creatures
                    .iter()
                    .zip(creature_looks)
                    .map(|(placed, look)| (placed.template.clone(), look.clone())),
            );
        });
        pen
    }

    /// Wait for the pool's clips and pictures and put them in the assets.
    pub(super) fn finish(InMut(pen): InMut<Self>, install: Res<super::Install>, params: AreaDraw) {
        pen.turn(params, &install.0, true, |_| ());
    }

    pub(super) fn into_commands(self) -> CommandQueue {
        self.queue
    }

    /// One turn of the drawing; at the `last`, what is under way on the pool is put in the assets as the drawing and
    /// its loader end (their `Drop`s).
    fn turn<T>(
        &mut self,
        params: AreaDraw<'_, '_>,
        install: &Arc<Index>,
        last: bool,
        call: impl FnOnce(&mut Drawing<'_, '_, '_, '_>) -> T,
    ) -> T {
        let mut batch = params.batch;
        let mut commands = batch.commands.rebound_to(&mut self.queue);
        let (mut loader, _) = batch
            .assets
            .loader(install, &batch.definitions.0, &batch.defaults, *batch.look, None);
        loader.stream_async = true;
        loader.lamps = std::mem::take(&mut self.lamps);
        loader.probes = std::mem::take(&mut self.probes);
        loader.pending = std::mem::take(&mut self.pending);
        let mut d = batch
            .figures
            .drawing(&mut loader, &mut commands, self.root, self.fills_from);
        d.made_clips = std::mem::take(&mut self.made_clips);
        let answer = call(&mut d);
        if !last {
            self.made_clips = std::mem::take(&mut d.made_clips);
            drop(d);
            self.pending = std::mem::take(&mut loader.pending);
            self.lamps = std::mem::take(&mut loader.lamps);
            self.probes = std::mem::take(&mut loader.probes);
        }
        answer
    }
}

/// What the drawing of the area shown made before its objects are: each placeable's entity (none for one not placed)
/// and each creature's figure (none for one not made), with the meshes drawn.
pub(super) struct AreaDrawn {
    pub(super) placeables: Vec<Option<Entity>>,
    pub(super) creatures: Vec<Option<(Entity, Creature)>>,
    pub(super) drawn: usize,
}

/// Draw the figures first, reserving entities in the queue until their rules objects are built.
pub(super) fn draw(
    (InMut(pen), InRef(area), InRef(models), InRef(looks)): (
        InMut<Pen>,
        InRef<Area>,
        InRef<[Option<String>]>,
        InRef<[Option<paragon_assets::Look>]>,
    ),
    install: Res<super::Install>,
    params: AreaDraw,
    level_grid: Option<Res<LevelGrid>>,
    area_grids: Option<Res<AreaGrids>>,
    shown_area: Option<Res<ShownArea>>,
    table: Res<Objects>,
    objects: Query<&Object>,
) -> AreaDrawn {
    let grid = level_grid
        .as_deref()
        .and_then(|g| g.0.as_ref())
        .or_else(|| crate::movement::walk::grid_for_area_opt(area_grids.as_deref(), shown_area.as_deref()));
    pen.turn(params, &install.0, false, |d| {
        draw_area(d, area, models, looks, grid, |id| {
            table.entity(id).is_some_and(|entity| objects.get(entity).is_ok())
        })
    })
}

/// Queue the links, visibility, and animation now that the rules objects exist.
pub(super) fn attach(
    (InMut(pen), InRef(area), In((drawn, finished))): (InMut<Pen>, InRef<Area>, In<(AreaDrawn, Vec<Finish>)>),
    install: Res<super::Install>,
    params: AreaDraw,
) {
    pen.turn(params, &install.0, false, |d| finish_area(d, area, drawn, finished));
}

/// The area shown drawn, in its load's order: its placeables by their models (one with none as an entity with no mesh),
/// then its creatures not made already.
fn draw_area(
    d: &mut Drawing,
    area: &Area,
    models: &[Option<String>],
    creature_looks: &[Option<paragon_assets::Look>],
    walk_grid: Option<&WalkGrid>,
    object_exists: impl Fn(u32) -> bool,
) -> AreaDrawn {
    d.loader.wait_prepared_models();
    let mut drawn = 0;
    let mut placeables = Vec::with_capacity(area.placeables.len());
    for (placed, model) in area.placeables.iter().zip(models) {
        placeables.push(match model {
            Some(model) => {
                let subset = walk_grid_light_subset(walk_grid, placed.at);
                let (entity, count) = d.draw_placeable_as(placed, model, subset);
                drawn += count;
                Some(entity)
            }
            None => Some(d.place(format!("placeable {}", placed.template), placed)),
        });
    }
    let mut creatures = Vec::with_capacity(area.creatures.len());
    for (placed, look) in area.creatures.iter().zip(creature_looks) {
        // A saved creature already in the world (such as a party member) needs no duplicate drawing.
        let skip = matches!(&placed.saved, Some(SavedObject::Creature(c)) if c.id.is_some_and(&object_exists));
        creatures.push((!skip).then(|| {
            let (entity, built) = d.draw_creature(placed, look.as_ref());
            drawn += built.drawn;
            (entity, built)
        }));
    }
    AreaDrawn {
        placeables,
        creatures,
        drawn,
    }
}

/// What the drawing of the area shown is given once its objects are made: each drawn object's link to its object, a
/// placeable's hiding and use, a creature's first row, hiding and clips.
pub(super) enum Finish {
    Placeable {
        entity: Entity,
        object: u32,
        hidden: bool,
        usable: bool,
    },
    Creature {
        /// Its index among the area's creatures.
        index: usize,
        object: u32,
        hidden: bool,
        row: Option<i32>,
        /// What its figure was drawn in ([`DrawnIn`](crate::world::level::redraw::DrawnIn)): what its template's read
        /// equipped it with, or, for one a save or an area left before restores, what it was restored in.
        worn: Option<Vec<paragon_assets::LookItem>>,
    },
}

/// The drawing of the area shown given what its objects are ([`Finish`]), in the order they were made.
fn finish_area(d: &mut Drawing, area: &Area, drawn: AreaDrawn, finish: Vec<Finish>) {
    let mut creatures = drawn.creatures;
    for f in finish {
        match f {
            Finish::Placeable {
                entity,
                object,
                hidden,
                usable,
            } => {
                if hidden {
                    d.commands.entity(entity).insert(Visibility::Hidden);
                }
                d.commands
                    .entity(entity)
                    .queue(crate::scripting::objects::drawing_of(object));
                // One with no model is not drawn as a placeable is: a body bag whose corpse has decayed is drawn by
                // `draw_made` once the save's LootableCreatureAppearanceType (+0x668) names its model
                // (`corpse_model_of`), which it does for an entity that is not `Usable`.
                if usable {
                    d.commands.entity(entity).insert(crate::world::interact::Usable);
                }
            }
            Finish::Creature {
                index,
                object,
                hidden,
                row,
                worn,
            } => {
                let (Some((entity, built)), Some(placed)) = (creatures[index].take(), area.creatures.get(index)) else {
                    continue;
                };
                if let Some(worn) = worn {
                    d.commands
                        .entity(entity)
                        .insert(crate::world::level::redraw::DrawnIn(worn));
                }
                d.commands
                    .entity(entity)
                    .queue(crate::scripting::objects::drawing_of(object));
                if hidden {
                    d.commands.entity(entity).insert(Visibility::Hidden);
                }
                d.animate_body(
                    entity,
                    placed.at,
                    placed.turn,
                    &built,
                    Some(row.unwrap_or(crate::creature::clipset::PAUSE_ROW)),
                );
            }
        }
    }
}

#[test]
fn pen_retains_work_across_turns_and_defers_commands_until_the_list_is_built() {
    use crate::audio::creature_sound::ClipNames;
    use crate::creature::anim::ClipCache;
    use crate::render::render_path::{AreaLight, AreaLook};
    use crate::world::level::material_object::resolve_material_object_tests::loader_world;
    use crate::world::level::pictures::{Pending, Work};
    use bevy::ecs::system::SystemState;
    use bevy::mesh::skinning::SkinnedMeshInverseBindposes;

    let Some(install) = crate::test_support::install() else {
        return;
    };
    let definitions = Arc::new(paragon_assets::Materials::open(&crate::test_support::game().unwrap()).unwrap());
    let mut world = loader_world(install.clone(), definitions);
    world.init_resource::<AreaLight>();
    world.init_resource::<AreaLook>();
    world.init_resource::<Assets<SkinnedMeshInverseBindposes>>();
    world.init_resource::<Assets<AnimationClip>>();
    world.init_resource::<Assets<AnimationGraph>>();
    world.init_resource::<ClipNames>();
    world.init_resource::<ClipCache>();
    let root = world.spawn(crate::world::level::LevelRoot).id();
    world.clear_trackers();
    world
        .run_system_cached(crate::world::level::figures::draw_figures)
        .unwrap();
    assert!(!world.is_resource_changed::<Assets<AnimationClip>>());
    assert!(!world.is_resource_changed::<Assets<AnimationGraph>>());
    assert!(!world.is_resource_changed::<ClipNames>());
    assert!(!world.is_resource_changed::<ClipCache>());

    let mut pen = world
        .run_system_cached_with(Pen::begin, (root, &Area::default(), &[][..], &[][..]))
        .unwrap();
    assert!(world.is_resource_changed::<Assets<AnimationClip>>());
    assert!(world.is_resource_changed::<Assets<AnimationGraph>>());
    assert!(world.is_resource_changed::<ClipNames>());
    assert!(world.is_resource_changed::<ClipCache>());
    let mut state = SystemState::<AreaDraw>::new(&mut world);
    let (entity, image, clip) = pen.turn(state.get_mut(&mut world).unwrap(), &install, false, |d| {
        let entity = d.commands.spawn(Name::new("first")).id();
        let image = d.loader.images.reserve_handle();
        d.loader.pending.push(Pending {
            handles: vec![image.clone()],
            cache_key: None,
            task: Work::Done(Ok(vec![Image::default()])),
        });
        let clip = d.clips.reserve_handle();
        d.made_clips
            .push((clip.clone(), crate::world::pool::spawn(AnimationClip::default)));
        (entity, image, clip)
    });
    pen.turn(state.get_mut(&mut world).unwrap(), &install, false, |d| {
        assert_eq!(d.made_clips[0].0, clip);
        assert_eq!(d.loader.pending[0].handles[0], image);
        d.commands.entity(entity).insert(Name::new("second"));
    });
    state.apply(&mut world);
    assert!(!world.resource::<Assets<Image>>().contains(&image));
    assert!(!world.resource::<Assets<AnimationClip>>().contains(&clip));
    world.run_system_cached_with(Pen::finish, &mut pen).unwrap();
    assert!(world.resource::<Assets<Image>>().contains(&image));
    assert!(world.resource::<Assets<AnimationClip>>().contains(&clip));
    assert!(world.get::<Name>(entity).is_none());
    pen.into_commands().apply(&mut world);
    assert_eq!(world.get::<Name>(entity).unwrap().as_str(), "second");
}
