//! Each object's drawings: an entity that draws one of the rules' objects [`Draws`] the object's entity (a Bevy
//! relationship, whose target [`Drawings`] Bevy keeps on the object's entity), through which it reaches the object's
//! components and its id ([`Draws::id`], [`named`]). [`ObjectDrawings`] finds an object's drawing by its id through
//! core's object table; an object's entity despawned marks its drawings [`Gone`] ([`mark_gone`]), found by the id until
//! [`despawn_gone`] lets them go at the end of the frame.
//!
//! A drawing is its own entity, under the level's root (the game's Z-up turn, CLAUDE.md), not the object's: the root is
//! despawned at an area change and a load (world/transition.rs `change_area`, save/savegame/loading.rs) and takes its
//! drawings with it, while the objects it drew outlive it (the hero first). So the relationship is not linked: an
//! object's despawn leaves its drawings, and the drawings' despawn leaves the object. An object has one drawing: an
//! area's level and the hero's walked entity are despawned before the next area's are made, a creature drawn again is
//! despawned before it is drawn (`redraw_changed`, `draw_made`'s body bag), and the hero redrawn keeps its entity
//! (`redraw_hero`).

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::world::state::object_table::ObjectId;
use paragon_core::world::state::object_table::Objects as Table;

/// The object's entity a drawing draws (core's object table finds it by the object's id). Bevy keeps the other side,
/// [`Drawings`] on the object's entity, so that a drawing reaches its object's components and an object its drawings
/// with no id looked up. Not linked: see the module's head.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
#[relationship(relationship_target = Drawings)]
pub struct Draws(pub Entity);

impl Draws {
    /// The id of the object drawn (core's [`ObjectId`] on the object's entity), read in `world`, the app's, where the
    /// rules' objects are: what a drawing names its object by to core's rules and to a script.
    pub fn id(self, world: &World) -> Option<u32> {
        world.get::<ObjectId>(self.0).map(|id| id.0)
    }

    /// The id of the object drawn, resolved through a system's object-id query.
    pub(crate) fn id_in(self, ids: &Query<&ObjectId>) -> Option<u32> {
        ids.get(self.0).ok().map(|id| id.0)
    }
}

/// Every drawing, its object standing or not: an entity that [`Draws`] an object, and the walked entity, which is the
/// hero's drawing before the scripts have made a hero (a game begun directly in an area: `redraw_hero` makes it the
/// hero's once there is one) and draws no object then. For a reader that treats a drawing of no object as one out of
/// the scene, as it treats a drawing whose object it cannot find.
pub(crate) type Drawing = Or<(With<Draws>, With<crate::world::level::hero::Player>)>;

/// What a drawing's id is read from, its object standing or not ([`named`]): its [`Draws`], its [`Gone`], and whether
/// it is the walked entity.
pub(crate) type Naming = (
    Option<&'static Draws>,
    Option<&'static Gone>,
    Has<crate::world::level::hero::Player>,
);

/// The id a drawing was made to draw, its object standing or not: its object's ([`Draws`]); through the frame its
/// object's entity was despawned in, the one it had ([`Gone`]); for the walked entity before the scripts made a hero,
/// the hero's id then (OBJECT_INVALID). None for an entity that draws nothing. For a reader that tells a drawing whose
/// object is not there from an entity that is no drawing, as the id the drawing was made with told them.
pub(crate) fn named(world: &World, naming: (Option<&Draws>, Option<&Gone>, bool)) -> Option<u32> {
    name(naming, |draws| draws.id(world))
}

/// [`named`] for a system that reads the objects' ids through a query of its own.
pub(crate) fn named_in(ids: &Query<&ObjectId>, naming: (Option<&Draws>, Option<&Gone>, bool)) -> Option<u32> {
    name(naming, |draws| draws.id_in(ids))
}

/// [`named`]'s rule, the object's id read off its entity by `id_of`.
fn name(
    (draws, gone, walked): (Option<&Draws>, Option<&Gone>, bool),
    id_of: impl FnOnce(Draws) -> Option<u32>,
) -> Option<u32> {
    match (draws, gone) {
        (Some(draws), _) => id_of(*draws),
        (None, Some(gone)) => Some(gone.0),
        (None, None) => walked.then_some(paragon_core::scripting::value::OBJECT_INVALID),
    }
}

/// The id of the object `drawing` draws ([`Draws::id`]), for an exclusive system or a `&World` reader: none for an
/// entity that draws no object.
pub(crate) fn drawn_id(world: &World, drawing: Entity) -> Option<u32> {
    world.get::<Draws>(drawing)?.id(world)
}

/// The drawings of an object ([`Draws`]'s target, on the object's entity), in the order they came to draw it: the last
/// is the newest, the one found.
#[derive(Component, Debug, PartialEq, Eq)]
#[relationship_target(relationship = Draws)]
pub struct Drawings(Vec<Entity>);

/// A drawing whose object's entity was despawned this frame (destroyed by the rules, let go with its area, or put back
/// by a world moved in), by the object's id: found by it ([`ObjectDrawings::entity`]) until the frame's end, when
/// [`despawn_gone`] lets it go. The visual effects' stops look a destroyed owner up so in the frame of the destroy
/// (render/vfx/start.rs `plan_effects`; `RemoveEffectsOfObject` 0x0079EC20, called by `~CCObject` 0x0069A440).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gone(pub u32);

/// `entity` made the drawing of the object of id `id`: it [`Draws`] the object's entity where the rules' world has the
/// object (a drawing of another object moves to this one; a drawing of an id with no object draws no entity). A drawing
/// made to draw is no longer [`Gone`]. A body's rows go with its drawing to the object it draws now
/// (`creature::clipset::rows_holder`).
pub(crate) fn draw(entity: &mut EntityWorldMut, id: u32) {
    let object = entity
        .world()
        .get_resource::<Table>()
        .and_then(|table| table.entity(id));
    let rows = crate::creature::clipset::take_rows(entity);
    entity.remove::<Gone>();
    match object {
        Some(object) => {
            entity.insert(Draws(object));
        }
        None => {
            entity.remove::<Draws>();
        }
    }
    if let Some(rows) = rows {
        crate::creature::clipset::put_rows(entity, rows);
    }
}

/// [`draw`] as a command, for a drawing made through `Commands`: the object's entity is looked up as the command is
/// applied.
pub(crate) fn drawing_of(id: u32) -> impl EntityCommand {
    move |mut entity: EntityWorldMut| draw(&mut entity, id)
}

/// The newest of an object's drawings.
fn newest(drawings: &Drawings) -> Option<Entity> {
    drawings.collection().last().copied()
}

/// The drawings as a system finds them by an object's id: through core's object table to the object's entity and its
/// [`Drawings`], or the drawing an object despawned this frame left ([`Gone`]). A world with no rules has no object
/// drawn.
#[derive(SystemParam)]
pub struct ObjectDrawings<'w, 's> {
    table: Option<Res<'w, Table>>,
    drawings: Query<'w, 's, &'static Drawings>,
    gone: Query<'w, 's, (Entity, &'static Gone)>,
}

impl ObjectDrawings<'_, '_> {
    /// The entity drawing the object, if one does: its newest drawing, else, through the frame its entity was despawned
    /// in, the drawing it left.
    pub fn entity(&self, id: u32) -> Option<Entity> {
        let drawn = self
            .table
            .as_ref()
            .and_then(|table| table.entity(id))
            .and_then(|object| self.drawings.get(object).ok())
            .and_then(newest);
        drawn.or_else(|| {
            self.gone
                .iter()
                .find(|(_, gone)| gone.0 == id)
                .map(|(entity, _)| entity)
        })
    }
}

/// [`ObjectDrawings::entity`] for an exclusive system, over the whole world.
pub(crate) fn drawing_in(world: &World, id: u32) -> Option<Entity> {
    let drawn = world
        .get_resource::<Table>()
        .and_then(|table| table.entity(id))
        .and_then(|object| world.get::<Drawings>(object))
        .and_then(newest);
    drawn.or_else(|| {
        let mut gone = world.try_query::<(Entity, &Gone)>()?;
        gone.iter(world)
            .find(|(_, gone)| gone.0 == id)
            .map(|(entity, _)| entity)
    })
}

/// An object's entity despawned: each of its drawings marked [`Gone`] by the object's id, before Bevy takes their
/// [`Draws`] off as the target goes. The drawing stays to the end of the frame ([`despawn_gone`]): every system of the
/// frame sees it, none of a later frame does.
pub(crate) fn mark_gone(
    despawn: On<Despawn<ObjectId>>,
    objects: Query<(&ObjectId, &Drawings)>,
    mut commands: Commands,
) {
    let Ok((&ObjectId(id), drawings)) = objects.get(despawn.entity) else {
        return;
    };
    for drawing in drawings.iter() {
        commands.entity(drawing).try_insert(Gone(id));
    }
}

/// The drawings of objects despawned this frame ([`Gone`]) let go at its end, every system of the frame having seen
/// them (the visual effects' stops find the destroyed owner's drawing) and none of a later frame seeing them. The
/// drawings learn which from the despawn itself ([`mark_gone`]), the rules' one telling of an object destroyed.
///
/// The hero's walked entity ([`crate::world::level::hero::Player`]) is not let go, only unmarked: a hero destroyed is
/// made again at once (`ResetForCharGen` 0x0069E120, `CreateHeroFromChargen` 0x0069DF10: the old deleted and a new one
/// made), and the walked entity draws the new one (`redraw_hero` makes it the new hero's drawing).
pub(crate) fn despawn_gone(
    mut commands: Commands,
    gone: Query<(Entity, Has<crate::world::level::hero::Player>), With<Gone>>,
) {
    for (entity, walked) in &gone {
        if walked {
            commands.entity(entity).remove::<Gone>();
        } else {
            commands.entity(entity).despawn();
        }
    }
}

/// A drawing of the object of id `id` spawned with `bundle`, as the level's drawing makes one ([`draw`]).
#[cfg(test)]
pub(crate) fn spawn_drawing(world: &mut World, id: u32, bundle: impl Bundle) -> Entity {
    let mut entity = world.spawn(bundle);
    draw(&mut entity, id);
    entity.id()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scripting::rules;
    use paragon_core::math::Vec3;
    use paragon_core::world::objects::placeable::Placeable;
    use paragon_core::world::state::activity::Activity;
    use paragon_core::world::state::effects_holder::Effects;
    use paragon_core::world::state::object::ObjectType;
    use paragon_core::world::state::object::place::Place;

    /// An app with the rules' world installed, the despawn's observer and the end of the frame's let-go, as the script
    /// plugin has them.
    fn app<const N: usize>(objects: [(ObjectType, &str); N]) -> (App, [u32; N]) {
        let mut world = paragon_core::world::World::default();
        let ids = objects.map(|(kind, tag)| world.add(kind, tag, "", world.module(), Vec3::ZERO));
        let mut app = App::new();
        rules::rules_into(app.world_mut(), world);
        app.add_observer(mark_gone).add_systems(Last, despawn_gone);
        (app, ids)
    }

    fn destroy(ids: impl IntoIterator<Item = u32> + Send + 'static) -> impl bevy::ecs::system::Command {
        move |world: &mut World| {
            let rules = paragon_core::world::World::from_ecs_mut(world);
            for id in ids {
                rules.destroy(id);
            }
        }
    }

    /// The drawing a system finds for the object of id `id`.
    fn found(app: &mut App, id: u32) -> Option<Entity> {
        app.world_mut()
            .run_system_cached_with(|In(id): In<u32>, objects: ObjectDrawings| objects.entity(id), id)
            .expect("the lookup runs")
    }

    /// While an entity draws an object, the object's id shall find that entity, and the object's entity shall have it
    /// among its drawings; once the drawing is despawned the id shall find none, and a drawing made for the id after it
    /// shall be the one found.
    #[test]
    fn an_objects_drawing_is_found_by_its_id_while_it_draws_it() {
        let (mut app, [id]) = app([(ObjectType::Placeable, "drawn")]);
        let first = spawn_drawing(app.world_mut(), id, ());
        assert_eq!(found(&mut app, id), Some(first));
        let object = app.world().resource::<Table>().entity(id).expect("the object's entity");
        assert_eq!(app.world().get::<Draws>(first), Some(&Draws(object)));
        assert_eq!(app.world().get::<Drawings>(object).and_then(newest), Some(first));
        app.world_mut().despawn(first);
        assert_eq!(found(&mut app, id), None);
        let second = spawn_drawing(app.world_mut(), id, ());
        assert_eq!(found(&mut app, id), Some(second));
    }

    /// When a drawing is made the drawing of another object (the hero's walked entity drawing the hero made again), the
    /// new object's id shall find it and the old one's none; when it is made the drawing of an id with no object,
    /// neither shall, and it shall draw no entity.
    #[test]
    fn a_drawing_that_draws_another_object_is_found_by_the_new_id_only() {
        let (mut app, [old, new]) = app([(ObjectType::Placeable, "old"), (ObjectType::Placeable, "new")]);
        let walked = spawn_drawing(app.world_mut(), old, ());
        draw(&mut app.world_mut().entity_mut(walked), new);
        assert_eq!(found(&mut app, old), None);
        assert_eq!(found(&mut app, new), Some(walked));
        let new_object = app
            .world()
            .resource::<Table>()
            .entity(new)
            .expect("the new object's entity");
        assert_eq!(app.world().get::<Draws>(walked), Some(&Draws(new_object)));
        draw(
            &mut app.world_mut().entity_mut(walked),
            paragon_core::scripting::value::OBJECT_INVALID,
        );
        assert_eq!(found(&mut app, new), None);
        assert_eq!(app.world().get::<Draws>(walked), None);
    }

    /// When an object is destroyed in a frame, its entity shall be gone at that frame's end, and every other object's
    /// entity kept; the hero's walked entity shall be kept when the hero is destroyed, for the hero made again.
    #[test]
    fn a_destroyed_objects_entity_is_gone_in_the_frame_of_the_destroy() {
        let (mut app, [first, second, kept]) = app([
            (ObjectType::Placeable, "first"),
            (ObjectType::Placeable, "second"),
            (ObjectType::Placeable, "kept"),
        ]);
        let hero = rules::rules(app.world()).hero();
        let first_e = spawn_drawing(app.world_mut(), first, ());
        let second_e = spawn_drawing(app.world_mut(), second, ());
        let kept_e = spawn_drawing(app.world_mut(), kept, ());
        let hero_e = spawn_drawing(app.world_mut(), hero, crate::world::level::hero::Player);
        app.add_systems(Update, move |mut commands: Commands| {
            commands.queue(destroy([second, first, hero]));
        });
        app.update();
        assert!(app.world().get_entity(first_e).is_err());
        assert!(app.world().get_entity(second_e).is_err());
        assert!(app.world().get_entity(kept_e).is_ok());
        assert!(app.world().get_entity(hero_e).is_ok());
        assert_eq!(found(&mut app, kept), Some(kept_e));
    }

    /// What a system after the destroy found of the destroyed object's drawing, frame by frame.
    #[derive(Resource, Default)]
    struct Found(Vec<Option<Entity>>);

    /// When an object is destroyed in a frame, every system of that frame after the destroy shall still find its
    /// drawing by the object's id, and no system of the next frame shall: the visual effects' stops look the destroyed
    /// owner up so (render/vfx/start.rs `start_effects`; `RemoveEffectsOfObject` 0x0079EC20, called by `~CCObject`
    /// 0x0069A440).
    #[test]
    fn a_destroyed_owners_drawing_is_found_by_its_id_through_the_frame_of_the_destroy() {
        let (mut app, [owner]) = app([(ObjectType::Placeable, "owner")]);
        app.init_resource::<Found>();
        let drawing = spawn_drawing(app.world_mut(), owner, ());
        let destroy_once = move |mut commands: Commands, mut done: Local<bool>| {
            if !*done {
                *done = true;
                commands.queue(destroy([owner]));
            }
        };
        let look_up = move |objects: ObjectDrawings, mut found: ResMut<Found>| found.0.push(objects.entity(owner));
        app.add_systems(Update, (destroy_once, look_up).chain());
        app.update();
        app.update();
        assert_eq!(app.world().resource::<Found>().0, [Some(drawing), None]);
    }

    /// What a reader of the drawings read of their objects' effects in each frame: the ids listed, a drawing at a time.
    #[derive(Resource, Default)]
    struct EffectsRead(Vec<Vec<i32>>);

    /// When the rules list an effect on an object in a frame, a system after them in that frame shall read it through
    /// the object's drawing (its `Draws`, to the effects on the object's entity), with no lookup by the object's id.
    #[test]
    fn a_drawing_reads_its_objects_effects_in_the_frame_they_are_listed() {
        /// Fixture: the id of the effect listed.
        const LISTED: i32 = 7;
        let (mut app, [lit]) = app([(ObjectType::Placeable, "lit")]);
        app.init_resource::<EffectsRead>();
        spawn_drawing(app.world_mut(), lit, ());
        let entity = app.world().resource::<Table>().entity(lit).unwrap();
        let list_once = move |mut parts: Query<&mut Effects>, mut done: Local<bool>| {
            if !*done {
                *done = true;
                let listed = paragon_core::game::effects::EffectData {
                    id: LISTED,
                    ..Default::default()
                };
                if let Ok(mut effects) = parts.get_mut(entity) {
                    effects.with_invalid_mut().push(listed);
                }
            }
        };
        let read = |drawings: Query<&Draws>, effects: Query<&Effects>, mut seen: ResMut<EffectsRead>| {
            for draws in &drawings {
                if let Ok(listed) = effects.get(draws.0) {
                    seen.0.push(listed.with_invalid().iter().map(|e| e.id).collect());
                }
            }
        };
        app.add_systems(Update, (list_once, read).chain());
        app.update();
        assert_eq!(app.world().resource::<EffectsRead>().0, [vec![LISTED]]);
    }

    /// Where a reader of the drawings read their objects to stand in each frame, a drawing at a time.
    #[derive(Resource, Default)]
    struct PlacesRead(Vec<Vec3>);

    /// When the rules move an object in a frame, a system after them in that frame shall read the new place through the
    /// object's drawing (its `Draws`, to the place on the object's entity), with no lookup by the object's id.
    #[test]
    fn a_drawing_reads_its_objects_place_in_the_frame_it_is_moved() {
        /// Fixture: where the object is moved.
        const MOVED: Vec3 = Vec3::new(3.0, -4.0, 5.0);
        let (mut app, [moved]) = app([(ObjectType::Placeable, "moved")]);
        app.init_resource::<PlacesRead>();
        spawn_drawing(app.world_mut(), moved, ());
        let entity = app.world().resource::<Table>().entity(moved).unwrap();
        let move_once = move |mut parts: Query<&mut Place>, mut done: Local<bool>| {
            if !*done {
                *done = true;
                if let Ok(mut place) = parts.get_mut(entity) {
                    place.position = MOVED;
                }
            }
        };
        let read = |drawings: Query<&Draws>, places: Query<&Place>, mut seen: ResMut<PlacesRead>| {
            for draws in &drawings {
                if let Ok(place) = places.get(draws.0) {
                    seen.0.push(place.position);
                }
            }
        };
        app.add_systems(Update, (move_once, read).chain());
        app.update();
        assert_eq!(app.world().resource::<PlacesRead>().0, [MOVED]);
    }

    /// What a reader of the drawings read of their objects' placeable part in each frame: each placeable's health, and
    /// whether a drawing's object had no placeable part.
    #[derive(Resource, Default)]
    struct PlaceablesRead(Vec<Option<i32>>);

    /// When the rules change a placeable's own fields in a frame, a system after them in that frame shall read the
    /// change through the object's drawing (its `Draws`, to the placeable part on the object's entity), with no lookup
    /// by the object's id; and a drawing of an object of another kind shall find no placeable part there.
    #[test]
    fn a_drawing_reads_its_placeables_part_in_the_frame_it_changes() {
        /// Fixture: the health the rules give the placeable.
        const HEALTH: i32 = 12;
        let (mut app, [chest, other]) = app([(ObjectType::Placeable, "chest"), (ObjectType::Waypoint, "wp")]);
        app.init_resource::<PlaceablesRead>();
        spawn_drawing(app.world_mut(), chest, ());
        spawn_drawing(app.world_mut(), other, ());
        let entity = app.world().resource::<Table>().entity(chest).unwrap();
        let hurt_once = move |mut parts: Query<&mut Placeable>, mut done: Local<bool>| {
            if !*done {
                *done = true;
                if let Ok(mut p) = parts.get_mut(entity) {
                    p.durability.health = HEALTH;
                }
            }
        };
        let read = |drawings: Query<&Draws>, placeables: Query<&Placeable>, mut seen: ResMut<PlaceablesRead>| {
            for draws in &drawings {
                seen.0.push(placeables.get(draws.0).ok().map(|p| p.durability.health));
            }
        };
        app.add_systems(Update, (hurt_once, read).chain());
        app.update();
        let mut read = app.world().resource::<PlaceablesRead>().0.clone();
        read.sort_unstable();
        assert_eq!(read, [None, Some(HEALTH)]);
    }

    /// What a reader of the drawings read of their objects' activity in each frame: whether each is active.
    #[derive(Resource, Default)]
    struct ActivityRead(Vec<bool>);

    /// When the rules make an object inactive in a frame, a system after them in that frame shall read it inactive
    /// through the object's drawing (its `Draws`, to the activity on the object's entity), with no lookup by the
    /// object's id.
    #[test]
    fn a_drawing_reads_its_objects_activity_in_the_frame_it_changes() {
        let (mut app, [lever]) = app([(ObjectType::Placeable, "lever")]);
        app.init_resource::<ActivityRead>();
        spawn_drawing(app.world_mut(), lever, ());
        let entity = app.world().resource::<Table>().entity(lever).unwrap();
        let switch_off_once = move |mut parts: Query<&mut Activity>, mut done: Local<bool>| {
            if !*done {
                *done = true;
                if let Ok(mut activity) = parts.get_mut(entity) {
                    activity.active = false;
                }
            }
        };
        let read = |drawings: Query<&Draws>, activities: Query<&Activity>, mut seen: ResMut<ActivityRead>| {
            for draws in &drawings {
                if let Ok(activity) = activities.get(draws.0) {
                    seen.0.push(activity.active);
                }
            }
        };
        app.add_systems(Update, (switch_off_once, read).chain());
        app.update();
        assert_eq!(app.world().resource::<ActivityRead>().0, [false]);
    }

    /// What a reader of the drawings read of their objects' model state in each frame: each one's appearance row.
    #[derive(Resource, Default)]
    struct ModelStatesRead(Vec<i32>);

    /// When the rules give an object another appearance in a frame, a system after them in that frame shall read it
    /// through the object's drawing (its `Draws`, to the model state on the object's entity), with no lookup by the
    /// object's id.
    #[test]
    fn a_drawing_reads_its_objects_model_state_in_the_frame_it_changes() {
        use paragon_core::world::state::object::model_state::ModelState;
        /// Fixture: the appearance row the object is given.
        const GIVEN: i32 = 7;
        let (mut app, [crate_]) = app([(ObjectType::Placeable, "crate")]);
        app.init_resource::<ModelStatesRead>();
        spawn_drawing(app.world_mut(), crate_, ());
        let entity = app.world().resource::<Table>().entity(crate_).unwrap();
        let give_once = move |mut parts: Query<&mut ModelState>, mut done: Local<bool>| {
            if !*done {
                *done = true;
                if let Ok(mut model) = parts.get_mut(entity) {
                    model.appearance = GIVEN;
                }
            }
        };
        let read = |drawings: Query<&Draws>, models: Query<&ModelState>, mut seen: ResMut<ModelStatesRead>| {
            for draws in &drawings {
                if let Ok(model) = models.get(draws.0) {
                    seen.0.push(model.appearance);
                }
            }
        };
        app.add_systems(Update, (give_once, read).chain());
        app.update();
        assert_eq!(app.world().resource::<ModelStatesRead>().0, [GIVEN]);
    }

    /// What a reader of the drawings read of their objects' queued commands in each frame: the types queued, a drawing
    /// at a time.
    #[derive(Resource, Default)]
    struct OrdersRead(Vec<Vec<i32>>);

    /// When the rules queue a command on an object in a frame, a system after them in that frame shall read it through
    /// the object's drawing (its `Draws`, to the commands on the object's entity), with no lookup by the object's id.
    #[test]
    fn a_drawing_reads_its_objects_commands_in_the_frame_they_are_queued() {
        use paragon_core::game::commands::queue::Orders;
        use paragon_core::game::commands::{CommandData, WAIT};
        let (mut app, [waiter]) = app([(ObjectType::Placeable, "waiter")]);
        app.init_resource::<OrdersRead>();
        spawn_drawing(app.world_mut(), waiter, ());
        let entity = app.world().resource::<Table>().entity(waiter).unwrap();
        let queue_once = move |mut parts: Query<&mut Orders>, mut done: Local<bool>| {
            if !*done {
                *done = true;
                if let Ok(mut orders) = parts.get_mut(entity) {
                    orders.commands.push_back(CommandData {
                        kind: WAIT,
                        ..Default::default()
                    });
                }
            }
        };
        let read = |drawings: Query<&Draws>, orders: Query<&Orders>, mut seen: ResMut<OrdersRead>| {
            for draws in &drawings {
                if let Ok(queued) = orders.get(draws.0) {
                    seen.0.push(queued.commands.iter().map(|c| c.kind).collect());
                }
            }
        };
        app.add_systems(Update, (queue_once, read).chain());
        app.update();
        assert_eq!(app.world().resource::<OrdersRead>().0, [vec![WAIT]]);
    }
}
