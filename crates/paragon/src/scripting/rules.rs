//! The seam between the app and the rules' world (#532, plan-b2c steps S1 and SW): every way a system or a helper of the
//! app reaches core's world, named once. The rules' world is the app's own Bevy world: `World::install` put its object
//! table and state there (the script plugin's build), each object an entity, and core's `World` is a cast of the whole
//! app world:
//!
//! - [`State`] and [`StateMut`], the rules' state (`Res<WorldState>`, `ResMut<WorldState>`) read or written by a system
//!   that touches no object.
//! - [`Rules`], the read view a system that reads objects by id takes: the state, the object table and the objects.
//! - [`rules`] and [`rules_mut`], core's world in an exclusive system or a `&World` reader (core's `World::from_ecs`),
//!   [`with_rules_unmarked`] for the app's own bookkeeping, and [`has_rules`], whether there is one.
//! - [`with_scripts`] and [`with_game`], the one maker of a script call's parts and of core's `Functions` over them: the
//!   install, the scripts read so far ([`ScriptCache`]) and the talk tables, scoped out of the world for the call.
//! - [`rules_into`], a world made beside (a test's, the campaign's at the start) made the app's.
//! - [`body_scope`] (and [`body_scope_or`] for a component with no default), one of a creature's components held across
//!   a core call that needs the whole world; [`bodies_scope`], one component of many creatures.

use super::{ScriptCache, with_world_functions};
use crate::conversation::dialogue::talks::Talks;
use bevy::ecs::component::Mutable;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::world::WorldState;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object_table::Objects;

/// The rules' state read, for a system that reads no object.
#[derive(SystemParam)]
pub(crate) struct State<'w> {
    state: Res<'w, WorldState>,
}

impl std::ops::Deref for State<'_> {
    type Target = WorldState;

    fn deref(&self) -> &WorldState {
        &self.state
    }
}

/// The rules' state written, for a system that touches no object. Written through `DerefMut`, the state is marked
/// changed, as a `ResMut` is.
#[derive(SystemParam)]
pub(crate) struct StateMut<'w> {
    state: ResMut<'w, WorldState>,
}

impl StateMut<'_> {
    /// The state written without marking it changed: the app's own bookkeeping (a list drained, the input's gate), which
    /// no reader of the world's changes waits on.
    pub(crate) fn bypass_change_detection(&mut self) -> &mut WorldState {
        self.state.bypass_change_detection()
    }

    /// The state marked changed, as a `ResMut`'s `set_changed` does: after a write made through
    /// [`Self::bypass_change_detection`] that turned out to change it (a movie's write taken back).
    pub(crate) fn set_changed(&mut self) {
        self.state.set_changed();
    }
}

impl std::ops::Deref for StateMut<'_> {
    type Target = WorldState;

    fn deref(&self) -> &WorldState {
        &self.state
    }
}

impl std::ops::DerefMut for StateMut<'_> {
    fn deref_mut(&mut self) -> &mut WorldState {
        &mut self.state
    }
}

/// The rules read by a system that reads objects by their id and calls no rule: the state (through `Deref`), and each
/// object found by its id through core's object table, or every id walked ascending, the order every pass over the
/// objects takes. It conflicts only with the objects' writers, which are exclusive.
#[derive(SystemParam)]
pub(crate) struct Rules<'w, 's> {
    state: Res<'w, WorldState>,
    table: Res<'w, Objects>,
    objects: Query<'w, 's, &'static Object>,
}

impl Rules<'_, '_> {
    /// The object of id `id`, whatever its kind (core's `World::get`).
    pub(crate) fn get(&self, id: u32) -> Option<&Object> {
        self.objects.get(self.table.entity(id)?).ok()
    }

    /// The object of id `id` as `CClientExoApp::GetObjectById` (0x005D5BE0) finds it (core's `World::object`): none for
    /// the module, an area, the party, a world map or a pin.
    pub(crate) fn object(&self, id: u32) -> Option<&Object> {
        self.get(id).filter(|o| o.kind.is_object())
    }

    /// A creature's own fields by its id (core's `World::creature`).
    pub(crate) fn creature(&self, id: u32) -> Option<&paragon_core::game::combat::CreatureData> {
        self.get(id).and_then(Object::creature_data)
    }

    /// The hero's id (core's `WorldState::hero`): the object a reader of the rules looks up most.
    pub(crate) fn hero(&self) -> u32 {
        self.state.hero()
    }

    /// Every object's id, ascending (the object table's order, never the query's).
    pub(crate) fn ids(&self) -> Vec<u32> {
        self.table.iter().map(|(id, _)| id).collect()
    }

    /// Whether the rules' state changed since the system last ran: every write through the seam's [`rules_mut`],
    /// [`with_game`] or a [`StateMut`] marks it, the app's own bookkeeping does not ([`with_rules_unmarked`]). The redraws
    /// wait on it until they read each object's change (plan-b2c step C2).
    pub(crate) fn is_changed(&self) -> bool {
        self.state.is_changed()
    }
}

impl std::ops::Deref for Rules<'_, '_> {
    type Target = WorldState;

    fn deref(&self) -> &WorldState {
        &self.state
    }
}

/// Whether the app holds a rules' world (a test's app may have none).
pub(crate) fn has_rules(world: &World) -> bool {
    world.contains_resource::<WorldState>()
}

/// The components through which a system has access to the rules' world, for the frame's order check
/// (`frame::unordered_world_writers`): the state, the object table and the objects; none before the rules' world is
/// registered.
pub(crate) fn rules_components(world: &World) -> Vec<bevy::ecs::component::ComponentId> {
    [
        world.component_id::<WorldState>(),
        world.component_id::<Objects>(),
        world.component_id::<Object>(),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// When the rules' state was last marked changed: for a test that the app's own bookkeeping (a clock's step, a drain)
/// marks nothing a reader of the world's changes would wake on.
#[cfg(test)]
pub(crate) fn state_last_changed(world: &World) -> bevy::ecs::change_detection::Tick {
    world.resource_ref::<WorldState>().last_changed()
}

/// Core's world, read: for a system that takes `&World` and calls core's rules over it.
pub(crate) fn rules(world: &World) -> &paragon_core::world::World {
    paragon_core::world::World::from_ecs(world)
}

/// Core's world, to change it: for an exclusive system. The rules' state is marked changed, as a `ResMut` written is.
pub(crate) fn rules_mut(world: &mut World) -> &mut paragon_core::world::World {
    world.resource_mut::<WorldState>().set_changed();
    paragon_core::world::World::from_ecs_mut(world)
}

/// `call` given core's world to change as the app's own bookkeeping (a drain, the input's gate, the pick's highlight),
/// not marked changed: no reader of the world's changes (`redraw_changed`, `redraw_worn`) waits on it. Core marks the
/// state changed as it writes it; the mark it had before the call is put back after.
pub(crate) fn with_rules_unmarked<T>(world: &mut World, call: impl FnOnce(&mut paragon_core::world::World) -> T) -> T {
    let marked = world.resource_ref::<WorldState>().last_changed();
    let answer = call(paragon_core::world::World::from_ecs_mut(world));
    world.resource_mut::<WorldState>().set_last_changed(marked);
    answer
}

/// `world` made the app's rules' world, in place of the one it held (core's `World::move_into`): its objects and state
/// moved in, the app's own entities and resources kept.
pub(crate) fn rules_into(app: &mut World, world: paragon_core::world::World) {
    world.move_into(app);
}

/// `call` given core's world with the parts a script call is made with: the install, the scripts read so far and the
/// talk tables where they are loaded (scoped out of the world for the call, and put back). None where the app has no
/// install, no script cache or no rules' world: no rule that needs them runs.
pub(crate) fn with_scripts<T>(
    world: &mut World,
    call: impl FnOnce(&mut paragon_core::world::World, &daolib_sys::Index, &mut ScriptCache, Option<&Talks>) -> T,
) -> Option<T> {
    let install = world.get_resource::<crate::world::level::Install>()?.0.clone();
    // A clone of the cache shares its scripts (one `Arc`): what the call reads is kept for the next.
    let mut cache = world.get_resource::<ScriptCache>()?.clone();
    if !has_rules(world) {
        return None;
    }
    let run = move |world: &mut World, talks: Option<&Talks>| call(rules_mut(world), &install, &mut cache, talks);
    if world.contains_resource::<Talks>() {
        world.try_resource_scope(|world, talks: Mut<Talks>| {
            let talks: &Talks = &talks;
            run(world, Some(talks))
        })
    } else {
        Some(run(world, None))
    }
}

/// Core's script functions over the rules' world with the install's scripts and data, for one call ([`with_scripts`]'s
/// parts): what the scripts print, logged.
pub(crate) fn with_game<T>(
    world: &mut World,
    call: impl FnOnce(&mut paragon_core::scripting::commands::Functions<'_>) -> T,
) -> Option<T> {
    with_scripts(world, |rules, install, cache, talks| {
        with_world_functions(rules, install, cache, talks, call)
    })
}

/// One component of `entity` held by `call` across a core call that needs the whole world: taken out in place (the
/// component's default left, change detection bypassed, so no archetype moves and nothing reads as added), handed to
/// `call` with the world, and put back after, marked changed as a `Mut` written is. Where `call` despawned the entity (a
/// creature destroyed by its own step), the component is dropped. None where the entity has none.
pub(crate) fn body_scope<C, T>(
    world: &mut World,
    entity: Entity,
    call: impl FnOnce(&mut World, &mut C) -> T,
) -> Option<T>
where
    C: Component<Mutability = Mutable> + Default,
{
    body_scope_or(world, entity, C::default(), call)
}

/// [`body_scope`] for a component with no default of its own: `placeholder` left in its place for the call (a creature's
/// performer, held while the command step or the steering's drive changes its weapons).
pub(crate) fn body_scope_or<C, T>(
    world: &mut World,
    entity: Entity,
    placeholder: C,
    call: impl FnOnce(&mut World, &mut C) -> T,
) -> Option<T>
where
    C: Component<Mutability = Mutable>,
{
    let mut held = std::mem::replace(world.get_mut::<C>(entity)?.bypass_change_detection(), placeholder);
    let answer = call(world, &mut held);
    if let Some(mut slot) = world.get_mut::<C>(entity) {
        *slot = held;
    }
    Some(answer)
}

/// One component of each of `entities` held by `call` across a core call that needs the whole world, as [`body_scope`]
/// holds one entity's: each taken out in place (its default left, change detection bypassed) and handed to `call` in the
/// order of `entities`, none for an entity that has none; put back after without marking it changed, the call's writes
/// being the host's own bookkeeping (the stamps' stops, the walk's frame). Where `call` despawned an entity, its component
/// is dropped.
pub(crate) fn bodies_scope<C, T>(
    world: &mut World,
    entities: &[Entity],
    call: impl FnOnce(&mut World, &mut [Option<C>]) -> T,
) -> T
where
    C: Component<Mutability = Mutable> + Default,
{
    let mut held: Vec<Option<C>> = entities
        .iter()
        .map(|&entity| {
            world
                .get_mut::<C>(entity)
                .map(|mut slot| std::mem::take(slot.bypass_change_detection()))
        })
        .collect();
    let answer = call(world, &mut held);
    for (&entity, held) in entities.iter().zip(held) {
        if let Some(held) = held
            && let Some(mut slot) = world.get_mut::<C>(entity)
        {
            *slot.bypass_change_detection() = held;
        }
    }
    answer
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::math::Vec3;
    use paragon_core::world::state::object::ObjectType;

    /// The ids the view walked.
    #[derive(Resource, Default)]
    struct Walked(Vec<u32>);

    /// When objects were made under ids out of order (a save's), the rules' view shall walk their ids ascending, the order
    /// every pass over the objects takes, whatever order they were made in.
    #[test]
    fn the_rules_view_walks_the_objects_in_ascending_id() {
        /// Fixture: ids a save gave, in the order its objects are read.
        const SAVED: [u32; 3] = [900, 300, 600];
        let mut made = paragon_core::world::World::default();
        let area = made.module();
        for id in SAVED {
            let object = made.add(ObjectType::Placeable, "saved", "", area, Vec3::ZERO);
            made.rekey(object, id);
        }
        let mut app = App::new();
        rules_into(app.world_mut(), made);
        app.init_resource::<Walked>()
            .add_systems(Update, |rules: Rules, mut walked: ResMut<Walked>| {
                walked.0 = rules.ids();
            });
        app.update();
        let walked = &app.world().resource::<Walked>().0;
        assert!(walked.is_sorted(), "{walked:?}");
        for id in SAVED {
            assert!(walked.contains(&id), "{id} walked");
        }
    }

    /// A creature's part held across a core call, with a value its own.
    #[derive(Component, Default, Debug, PartialEq)]
    struct Body(u32);

    /// Fixture: the value the creature's body has.
    const HELD: u32 = 3;

    /// When a creature's step destroys the creature's drawing while the step holds one of its parts, the call shall end
    /// with its answer, and the part shall be dropped with the drawing: nothing put back on an entity that is gone, nothing
    /// spawned in its place.
    #[test]
    fn a_creature_destroyed_by_its_own_step_drops_its_scoped_body() {
        let mut world = World::new();
        let creature = world.spawn(Body(HELD)).id();
        let answer = body_scope(&mut world, creature, |world, body: &mut Body| {
            assert_eq!(*body, Body(HELD), "the part held is the creature's");
            world.despawn(creature);
            body.0
        });
        assert_eq!(answer, Some(HELD));
        assert!(world.get_entity(creature).is_err());
        assert_eq!(world.query::<&Body>().iter(&world).count(), 0, "the part dropped");
    }

    /// Fixture: the time the call sets.
    const SET_AT: f64 = 5.0;

    /// A script call made through the seam shall change the app's own rules' world, with the install's tables, whether or
    /// not the talk tables are loaded, and leave the talk tables in the world after; with no install none is made.
    #[test]
    fn with_game_calls_on_the_apps_rules_with_or_without_the_talk_tables() {
        let mut app = App::new();
        rules_into(app.world_mut(), paragon_core::world::World::default());
        app.init_resource::<ScriptCache>();
        assert!(with_game(app.world_mut(), |_| ()).is_none(), "no install: no call");
        let Some(install) = crate::test_support::install() else {
            return;
        };
        app.insert_resource(crate::world::level::Install(install));
        let tables = with_game(app.world_mut(), |f| {
            f.game.world.now = SET_AT;
            f.game.tables.is_some()
        });
        assert_eq!(tables, Some(true));
        assert_eq!(rules(app.world()).now, SET_AT);
        app.init_resource::<Talks>();
        let tables = with_game(app.world_mut(), |f| {
            f.game.world.now = 2.0 * SET_AT;
            f.game.tables.is_some()
        });
        assert_eq!(tables, Some(true));
        assert_eq!(rules(app.world()).now, 2.0 * SET_AT);
        assert!(app.world().contains_resource::<Talks>(), "the talk tables put back");
    }
}
