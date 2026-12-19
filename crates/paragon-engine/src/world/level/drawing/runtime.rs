//! Draws objects and standalone models that enter a level after load.

use super::{DrawAssets, DrawBatch, ambient_override, object_lighting, prop_light, walk_grid_light_subset};
use crate::render::material::DefaultTextures;
use crate::render::render_path::{AreaLight, AreaLook};
use crate::scripting::objects::Drawings;
use crate::vector::ToGlam;
use crate::world::level::creature_spawn::creature_look;
use crate::world::level::lights::{LevelLamp, LevelLights, LevelProbe};
use crate::world::level::loader::Loader;
use crate::world::level::model_tree::{Assembly, spawn_model_tree};
use crate::world::level::{AreaToShow, Install, LevelRoot, MaterialDefinitions, ShownArea};
use bevy::ecs::system::SystemParam;
use bevy::mesh::skinning::SkinnedMeshInverseBindposes;
use bevy::prelude::*;
use paragon_core::ai::pathfinding::area_grids::AreaGrids;
use paragon_core::world::ActiveHero;
use paragon_core::world::objects::placeable::Placeable;
use paragon_core::world::objects::placeables::on_model_ready;
use paragon_core::world::state::object::{Object, ObjectType, place::Place};
use paragon_core::world::state::object_table::{ObjectId, Objects};
use std::collections::{HashMap, HashSet};

/// A body bag's model once its corpse has decayed (`InitBodyBagFromCreature` 0x007526F0 names it, 0x0074CB80, and loads
/// it as the bag stops being a body bag, `SetIsBodyBag(0)` at 0x0075276D; a body bag still, +0x600, has none):
/// apr_base's CorpseModel of the appearance cached on it (+0x668), or PLC_BonePile_01_0 where it is empty. The bag is
/// drawn and met (ground.rs `placeable_shapes`: the model's `.phy`, plc_corpsehmn_01_0's Items box) by it.
pub fn corpse_model_of(
    install: &paragon_assets::Index,
    placeable: Option<&paragon_core::world::objects::placeable::Placeable>,
) -> Option<String> {
    corpse_appearance(placeable).map(|appearance| corpse_model(install, appearance))
}

fn corpse_model(install: &paragon_assets::Index, appearance: i32) -> String {
    let data = crate::scripting::install_data::InstallData::new(install, None);
    paragon_core::world::doors::body_bag_model_name(&data, appearance)
}

fn corpse_appearance(placeable: Option<&paragon_core::world::objects::placeable::Placeable>) -> Option<i32> {
    placeable?.container.decayed_appearance()
}

/// Whether drawing a placeable's model is its model's load, which calls `CCPlaceable::OnModelReady` (0x00751FB0) back:
/// not for one whose model was made ready already (`loadFinished`, +0x6D4, [`Placeable::load_finished`]). The exe makes
/// a model ready once, as the area list loads (`CSAreaList::LoadAreas` 0x006FABB0) or as the object is made, and a
/// change of the area shown within the list (`GameModeLoading::UpdateLightLoading` 0x006C8420) loads nothing; here a
/// kept area's placeables are drawn again each time it is shown, and making them ready again would set each one's
/// state at once over a change its area's load scripts began. One still to be made ready is one made since
/// (`CreateObject`), or a body bag whose corpse has decayed: its readiness also clears the mark of having no model.
fn model_ready_due(placeable: Option<&Placeable>) -> bool {
    placeable.is_none_or(|placeable| !placeable.load_finished())
}

/// The creatures and placeables the scripts made in the area shown after its load (CreateObject,
/// a body bag), and those of a kept area shown again: each drawn where the script world has it, with its clips, once.
pub fn draw_made(
    install: Option<Res<Install>>,
    mut tried: Local<TriedModels>,
    mut params: ParamSet<(Option<MadeRead>, Option<DrawBatch>)>,
) {
    let Some(install) = install else {
        tried.corpse_models.clear();
        return;
    };
    if install.is_changed() {
        tried.corpse_models.clear();
    }
    let Some(read) = params.p0() else {
        return;
    };
    let MadeRead {
        world,
        hero,
        shown,
        shown_area,
        roots,
        table,
        changed_objects,
        mut removed_drawings,
    } = read;
    let (Some(_), Some(area_object), Ok(root)) = (&shown.0, shown_area.0, roots.single()) else {
        return;
    };
    let TriedModels {
        root: tried_root,
        area: tried_area,
        models,
        candidates,
        gone,
        made,
        corpse_models,
        lighting,
    } = &mut *tried;
    let root_changed = *tried_root != Some(root);
    let area_changed = *tried_area != Some(area_object);
    let full_scan = root_changed || area_changed || hero.is_changed();
    if !full_scan && removed_drawings.is_empty() && changed_objects.is_empty() {
        return;
    }
    let w = paragon_core::world::World::from_ecs(world);
    let install = &install.0;
    // A level shown again (a new root) has everything to draw anew.
    if root_changed {
        *tried_root = Some(root);
        models.clear();
    }
    *tried_area = Some(area_object);
    candidates.clear();
    gone.clear();
    made.clear();
    let hero = hero.0;
    let walk_grid = crate::movement::walk::grid_for_area_opt(world.get_resource::<AreaGrids>(), Some(&shown_area));
    let mut consider = |id: u32, entity: Entity, lost_drawing: bool| {
        if id == hero {
            return;
        }
        let mut is_drawn = false;
        let mut replaced_corpse = false;
        if let Some(drawings) = world.get::<Drawings>(entity) {
            let decaying_corpse = w.get(id).is_some() && corpse_appearance(w.placeable(id)).is_some();
            for &drawing in drawings.collection() {
                // Such a bag drawn as nothing before (no model while its corpse lay there) is drawn again with it.
                if decaying_corpse && world.get::<crate::world::interact::Usable>(drawing).is_none() {
                    gone.push(drawing);
                    replaced_corpse = true;
                } else {
                    is_drawn = true;
                }
            }
        }
        if is_drawn {
            // An object drawn now is not "tried": when it is let go (redraw_changed: a shape taken, and taken back) it
            // is drawn again. Only an object that came out as nothing stays tried, so as not to be tried every frame.
            models.remove(&id);
            return;
        }
        if lost_drawing || replaced_corpse {
            models.remove(&id);
        }
        let Some(o) = w.get(id) else {
            return;
        };
        let Some(place) = w.place(id) else {
            return;
        };
        if place.area != area_object || o.resref.is_empty() {
            return;
        }
        let creature = match o.kind {
            ObjectType::Creature => true,
            ObjectType::Placeable => false,
            _ => return,
        };
        let model = if creature {
            None
        } else {
            corpse_appearance(w.placeable(id)).map(|appearance| {
                corpse_models
                    .entry(appearance)
                    .or_insert_with(|| corpse_model(install, appearance))
                    .as_str()
            })
        };
        let name = model.unwrap_or(&o.resref);
        let tried = models.entry(id).or_default();
        if tried.contains(name) {
            return;
        }
        tried.insert(name.to_owned());
        let rotation = made_rotation(creature, o, place, w.placeable(id));
        let light_subset = (!creature)
            .then(|| walk_grid.and_then(|g| g.light_subset(place.position.xy())))
            .flatten();
        made.push(MadeObject {
            id,
            template: o.resref.clone(),
            transform: Transform::from_translation(place.position.glam()).with_rotation(rotation),
            active: w.activity(id).is_some_and(|a| a.active),
            creature,
            model: model.map(str::to_owned),
            model_ready_due: !creature && model_ready_due(w.placeable(id)),
            rooms: w.placeable(id).map(|p| (p.rooms.room_1, p.rooms.room_2)),
            light_subset,
            look: creature.then(|| creature_look(install, w, id)).flatten(),
        });
    };
    if full_scan {
        removed_drawings.clear();
        for (id, entity) in table.iter() {
            consider(id, entity, false);
        }
    } else {
        for entity in removed_drawings.read() {
            if let Some(id) = world.get::<ObjectId>(entity).map(|id| id.0)
                && candidates.insert(id)
            {
                consider(id, entity, true);
            }
        }
        for (entity, object_id) in &changed_objects {
            if candidates.insert(object_id.0) {
                consider(object_id.0, entity, false);
            }
        }
    }
    if gone.is_empty() && made.is_empty() {
        return;
    }
    let Some(mut batch) = params.p1() else { return };
    for entity in gone.drain(..) {
        batch.commands.entity(entity).despawn();
    }
    if made.is_empty() {
        return;
    }
    // OnModelReady can deliver scripts. Queue it after all of this pass's drawings and their bindings.
    let mut modelled = Vec::new();
    let creatures_made = made.iter().any(|o| o.creature);
    {
        let fills_from = lighting.refresh(batch.figures.level_lights.as_deref());
        let (lamps, probes) = lighting.take();
        let mut loader = batch.assets.loader_with_lights(
            install,
            &batch.definitions.0,
            &batch.defaults,
            *batch.look,
            lamps,
            probes,
        );
        // Each creature's files made ready on the pool while those before it are drawn.
        loader.prepare_creatures(
            made.iter()
                .filter(|object| object.creature)
                .map(|object| (object.template.clone(), object.look.clone())),
        );
        let mut d = batch
            .figures
            .drawing(&mut loader, &mut batch.commands, root, fills_from);
        for MadeObject {
            id,
            template,
            transform,
            active,
            creature,
            model,
            model_ready_due,
            rooms,
            light_subset,
            look,
        } in made.drain(..)
        {
            let entity = d.commands.spawn_empty().id();
            if creature {
                let (_, built) = d.draw_figure(entity, &template, transform, look.as_ref());
                d.animate_body(
                    entity,
                    transform.translation,
                    transform.rotation,
                    &built,
                    Some(crate::creature::clipset::PAUSE_ROW),
                );
            } else if let Some(model) = model.or_else(|| crate::world::area::placeable_model(install, &template)) {
                d.draw_placeable_into(entity, &template, transform, &model, rooms, light_subset);
                d.commands.entity(entity).insert(crate::world::interact::Usable);
                if model_ready_due {
                    modelled.push(id);
                }
            } else {
                // Drawn as nothing, but known, so as not to be tried again.
                d.place_into(entity, format!("placeable {template}"), transform);
            }
            d.commands
                .entity(entity)
                .queue(crate::scripting::objects::drawing_of(id));
            if !active {
                d.commands.entity(entity).insert(Visibility::Hidden);
            }
            info!(
                "drawn as made: {} {}",
                if creature { "creature" } else { "placeable" },
                template
            );
        }
        drop(d);
        lighting.reclaim(&mut loader);
    }
    if creatures_made {
        batch
            .commands
            .queue(crate::scripting::performer::play_rows::start_drawn_bodies);
    }
    if !modelled.is_empty() {
        let install = install.clone();
        batch.commands.queue(move |world: &mut World| {
            crate::scripting::install_data::with_install_data(
                paragon_core::world::World::from_ecs_mut(world),
                &install,
                |f| {
                    for id in modelled {
                        on_model_ready(&mut f.game, id, false);
                    }
                },
            );
        });
    }
}

/// Each model tried since the current level root was drawn, including those that could not be read.
#[derive(Default)]
pub struct TriedModels {
    root: Option<Entity>,
    area: Option<u32>,
    models: HashMap<u32, HashSet<String>>,
    candidates: HashSet<u32>,
    gone: Vec<Entity>,
    made: Vec<MadeObject>,
    corpse_models: HashMap<i32, String>,
    lighting: DrawLighting,
}

struct MadeObject {
    id: u32,
    template: String,
    transform: Transform,
    active: bool,
    creature: bool,
    model: Option<String>,
    /// Whether drawing its model makes the model ready ([`model_ready_due`]).
    model_ready_due: bool,
    rooms: Option<(i32, i32)>,
    light_subset: Option<usize>,
    look: Option<paragon_assets::Look>,
}

/// What [`draw_made`] reads before it draws: the level shown, its area's object and the objects changed or losing a
/// drawing.
#[derive(SystemParam)]
pub struct MadeRead<'w, 's> {
    world: &'w World,
    hero: Res<'w, ActiveHero>,
    table: Res<'w, Objects>,
    shown: Res<'w, AreaToShow>,
    shown_area: Res<'w, ShownArea>,
    roots: Query<'w, 's, Entity, With<LevelRoot>>,
    changed_objects:
        Query<'w, 's, (Entity, &'static ObjectId), Or<(Added<Object>, Changed<Place>, Changed<Placeable>)>>,
    removed_drawings: RemovedComponents<'w, 's, Drawings>,
}

/// A model drawn whole under its entity once it is added, lit as an object at `at` (the game's space): an arrow's
/// (arrows.rs, prj_base's ModelName), whose mesh an effect's model (render/vfx/start.rs's ModelEffect: its emitters and
/// lights) does not draw.
#[derive(Component, Clone, Debug)]
pub struct DrawModel {
    pub model: String,
    pub at: Vec3,
}

/// Each `DrawModel` added: its model's tree spawned under it, as a placeable's is.
pub fn draw_models(
    mut commands: Commands,
    install: Res<Install>,
    definitions: Res<MaterialDefinitions>,
    defaults: Res<DefaultTextures>,
    light: Res<AreaLight>,
    look: Res<AreaLook>,
    level_lights: Option<Res<LevelLights>>,
    area_grids: Option<Res<AreaGrids>>,
    shown_area: Option<Res<ShownArea>>,
    settings: Option<Res<crate::settings::Settings>>,
    mut assets: DrawAssets,
    mut bindposes: ResMut<Assets<SkinnedMeshInverseBindposes>>,
    added: Query<(Entity, &DrawModel), Added<DrawModel>>,
    mut lighting: Local<DrawLighting>,
) {
    if added.is_empty() {
        return;
    }
    lighting.refresh(level_lights.as_deref());
    let (lamps, probes) = lighting.take();
    let mut loader = assets.loader_with_lights(&install.0, &definitions.0, &defaults, *look, lamps, probes);
    let overridden = ambient_override(settings.as_deref(), &light);
    let grid = crate::movement::walk::grid_for_area_opt(area_grids.as_deref(), shown_area.as_deref());
    for (entity, drawn) in &added {
        let prop = prop_light(&mut loader, &drawn.model, overridden);
        let subset = walk_grid_light_subset(grid, drawn.at);
        let lighting = object_lighting(level_lights.as_deref(), drawn.at, light.ambient, None, prop, subset);
        let mut own = Assembly {
            skip_vfx_meshes: true,
            ..Assembly::default()
        };
        spawn_model_tree(
            &mut loader,
            &mut commands,
            &mut bindposes,
            entity,
            &drawn.model,
            &lighting,
            None,
            &mut own,
            true,
        );
    }
    lighting.reclaim(&mut loader);
}

/// Keep the loader's light arrays across runtime drawing batches.
#[derive(Default)]
pub struct DrawLighting {
    lamps: Vec<LevelLamp>,
    probes: Vec<LevelProbe>,
}

impl DrawLighting {
    fn refresh(&mut self, lights: Option<&LevelLights>) -> usize {
        self.lamps.clear();
        self.probes.clear();
        let Some(lights) = lights else { return 0 };
        self.lamps.extend_from_slice(&lights.lamps);
        let fills_from = self.lamps.len();
        self.lamps.extend_from_slice(&lights.fills);
        self.probes.extend_from_slice(&lights.probes);
        fills_from
    }

    fn take(&mut self) -> (Vec<LevelLamp>, Vec<LevelProbe>) {
        (std::mem::take(&mut self.lamps), std::mem::take(&mut self.probes))
    }

    fn reclaim(&mut self, loader: &mut Loader<'_>) {
        std::mem::swap(&mut self.lamps, &mut loader.lamps);
        std::mem::swap(&mut self.probes, &mut loader.probes);
    }
}

/// Initial model rotation for an object drawn on demand by [`draw_made`]: creatures stand level at
/// their facing yaw (`CCCreature::OnModelLoaded` 0x006C04C0), while placeables preserve their full
/// 3-D placement quaternion (`CCPlaceable::OnModelReady` 0x00751FB0 -> `AnimBase::SetOrientation`
/// at 0x00752015), so tilted props like Redcliffe's overturned barricades stay tipped when re-entering
/// a kept area or entering an unshown area of the list.
fn made_rotation(creature: bool, object: &Object, place: &Place, placeable: Option<&Placeable>) -> Quat {
    if creature {
        Quat::from_rotation_z(place.facing().to_radians())
    } else {
        let q = place.saved_rotation(object, placeable).glam();
        if q.length_squared() > 1e-12 {
            q.normalize()
        } else {
            Quat::IDENTITY
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{made_rotation, model_ready_due};
    use bevy::prelude::Quat;
    use paragon_core::math::{Quat as CoreQuat, Vec3 as CoreVec3};
    use paragon_core::world::objects::placeables::on_model_ready;
    use paragon_core::world::{World as RulesWorld, state::object::ObjectType};

    /// `CCPlaceable::OnModelReady` (0x00751FB0) is called once for a model's load: a placeable as made, with no model
    /// marked (a body bag), is due it when its model is drawn; a model that failed to load leaves it due; once made
    /// ready it is marked as having a model and is not due again, however often its area is shown.
    #[test]
    fn on_model_ready_0x00751fb0_is_due_once_for_a_placeable_drawn_again() {
        let dir = std::env::temp_dir().join(format!("paragon-made-fixtures-{}", std::process::id()));
        let install = paragon_assets::Index::build(&dir, None, None).unwrap();
        let mut world = RulesWorld::default();
        let area = world.add(ObjectType::Area, "yard", "", 0, CoreVec3::ZERO);
        let bag = world.add(ObjectType::Placeable, "bag", "gen_ip_bodybag", area, CoreVec3::ZERO);
        world.placeable_mut(bag).expect("a placeable's part").no_model = true;
        assert!(model_ready_due(world.placeable(bag)));

        let ready = |world: &mut RulesWorld, failed| {
            crate::scripting::install_data::with_install_data(world, &install, |f| {
                on_model_ready(&mut f.game, bag, failed);
            });
        };
        ready(&mut world, true);
        assert!(model_ready_due(world.placeable(bag)));
        assert!(world.placeable(bag).unwrap().no_model);

        ready(&mut world, false);
        assert!(!model_ready_due(world.placeable(bag)));
        assert!(!world.placeable(bag).unwrap().no_model);

        // An object with no placeable's part has nothing marked: drawing a model for it is its load.
        assert!(model_ready_due(None));
    }

    #[test]
    fn draw_made_preserves_placeable_pitch_and_roll_while_keeping_creatures_level() {
        let mut world = RulesWorld::default();
        let area = world.add(ObjectType::Area, "arl100ar_redcliffe_village", "", 0, CoreVec3::ZERO);
        // Redcliffe barricade armoire quaternion (~88° pitch onto its side).
        let tipped = CoreQuat::from_xyzw(0.693, 0.040, -0.023, 0.719);
        let at = CoreVec3::new(268.4, 297.6, 1.6);

        let prop = world.add(ObjectType::Placeable, "genip_armoire", "genip_armoire", area, at);
        world.place_mut(prop).unwrap().load_rotation(tipped);
        let prop_rot = made_rotation(
            false,
            world.get(prop).unwrap(),
            world.place(prop).unwrap(),
            world.placeable(prop),
        );
        let expected = Quat::from_xyzw(0.693, 0.040, -0.023, 0.719).normalize();
        assert!(
            prop_rot.dot(expected).abs() > 0.9999,
            "placeable lost pitch/roll: got {prop_rot:?}, expected {expected:?}"
        );

        let npc = world.add(ObjectType::Creature, "npc", "npc", area, at);
        world.place_mut(npc).unwrap().load_rotation(tipped);
        let creature_rot = made_rotation(
            true,
            world.get(npc).unwrap(),
            world.place(npc).unwrap(),
            world.placeable(npc),
        );
        let expected_yaw = Quat::from_rotation_z(world.place(npc).unwrap().facing().to_radians());
        assert!(
            creature_rot.dot(expected_yaw).abs() > 0.9999,
            "creature should stay upright yaw-only: got {creature_rot:?}, expected {expected_yaw:?}"
        );
    }
}
