//! The seam between the app and the rules' world (#532, plan-b2c step S1): every way a system or a helper of the app
//! reaches core's world, named once. Today the rules' world is a second Bevy world kept in [`ScriptWorld`]; once it is
//! the app's own world (the plan's switch), only the bodies here change, not their callers:
//!
//! - [`State`] and [`StateMut`], the rules' state (`WorldState`) read or written by a system that touches no object:
//!   `Res<WorldState>` and `ResMut<WorldState>` after the switch.
//! - [`Rules`], the read view a system that reads objects by id takes: the state, the object table and the objects.
//! - [`rules`] and [`rules_mut`], core's world in an exclusive system or a `&World` reader (the cast of
//!   `World::from_ecs` after the switch), [`with_rules_unmarked`] for the app's own bookkeeping,
//!   [`with_rules_beside`] for the movies' drive, which holds the app's parts while it lends the rules, and
//!   [`has_rules`], whether there is one.
//! - [`with_scripts`] and [`with_game`], the one maker of a script call's parts and of core's `Functions` over them: the
//!   install, the scripts read so far ([`ScriptCache`]) and the talk tables, scoped out of the world for the call.
//! - [`rules_into`], a world made beside (a test's, a load's) made the app's.
//! - [`body_scope`], one of a creature's components held across a core call that needs the whole world.

use super::{ScriptCache, ScriptWorld, with_world_functions};
use crate::conversation::dialogue::talks::Talks;
use bevy::ecs::component::Mutable;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::world::WorldState;
use paragon_core::world::state::object::Object;

/// The rules' state read, for a system that reads no object.
#[derive(SystemParam)]
pub(crate) struct State<'w> {
    world: Res<'w, ScriptWorld>,
}

impl std::ops::Deref for State<'_> {
    type Target = WorldState;

    fn deref(&self) -> &WorldState {
        &self.world.0
    }
}

/// The rules' state written, for a system that touches no object. Written through `DerefMut`, the state is marked
/// changed, as a `ResMut` is.
#[derive(SystemParam)]
pub(crate) struct StateMut<'w> {
    world: ResMut<'w, ScriptWorld>,
}

impl StateMut<'_> {
    /// The state written without marking it changed: the app's own bookkeeping (a list drained, the input's gate), which
    /// no reader of the world's changes waits on.
    pub(crate) fn bypass_change_detection(&mut self) -> &mut WorldState {
        &mut self.world.bypass_change_detection().0
    }

    /// The state marked changed, as a `ResMut`'s `set_changed` does: after a write made through
    /// [`Self::bypass_change_detection`] that turned out to change it (a movie's write taken back).
    pub(crate) fn set_changed(&mut self) {
        self.world.set_changed();
    }
}

impl std::ops::Deref for StateMut<'_> {
    type Target = WorldState;

    fn deref(&self) -> &WorldState {
        &self.world.0
    }
}

impl std::ops::DerefMut for StateMut<'_> {
    fn deref_mut(&mut self) -> &mut WorldState {
        &mut self.world.0
    }
}

/// The rules read by a system that reads objects by their id and calls no rule: the state (through `Deref`), and each
/// object found by its id or walked in ascending id, the order every pass over the objects takes.
// Its users come with the subsystems' steps (plan-b2c step 5).
#[allow(dead_code)]
#[derive(SystemParam)]
pub(crate) struct Rules<'w> {
    world: Res<'w, ScriptWorld>,
}

// Its users come with the subsystems' steps (plan-b2c step 5).
#[allow(dead_code)]
impl Rules<'_> {
    /// The object of id `id`, whatever its kind.
    pub(crate) fn get(&self, id: u32) -> Option<&Object> {
        self.world.0.get(id)
    }

    /// The object of id `id` as `CClientExoApp::GetObjectById` (0x005D5BE0) finds it (core's `World::object`).
    pub(crate) fn object(&self, id: u32) -> Option<&Object> {
        self.world.0.object(id)
    }

    /// A creature's own fields by its id (core's `World::creature`).
    pub(crate) fn creature(&self, id: u32) -> Option<&paragon_core::game::combat::CreatureData> {
        self.world.0.creature(id)
    }

    /// The hero's id (core's `World::hero`): the object a reader of the rules looks up most.
    pub(crate) fn hero(&self) -> u32 {
        self.world.0.hero()
    }

    /// Every object's id, ascending.
    pub(crate) fn ids(&self) -> Vec<u32> {
        self.world.0.ids()
    }

    /// Every object, in ascending id order.
    pub(crate) fn objects(&self) -> impl Iterator<Item = &Object> + '_ {
        self.world.0.objects()
    }

    /// Whether the rules changed since the system last ran: the whole world's change, which the redraws wait on until
    /// they read each object's (plan-b2c step C2).
    pub(crate) fn is_changed(&self) -> bool {
        self.world.is_changed()
    }
}

impl std::ops::Deref for Rules<'_> {
    type Target = WorldState;

    fn deref(&self) -> &WorldState {
        &self.world.0
    }
}

/// Whether the app holds a rules' world (a test's app may have none).
pub(crate) fn has_rules(world: &World) -> bool {
    world.contains_resource::<ScriptWorld>()
}

/// The components through which a system has access to the rules' world, for the frame's order check
/// (`frame::unordered_world_writers`); none before the rules' world is registered.
pub(crate) fn rules_components(world: &World) -> Vec<bevy::ecs::component::ComponentId> {
    world.component_id::<ScriptWorld>().into_iter().collect()
}

/// When the rules' state was last marked changed: for a test that the app's own bookkeeping (a clock's step, a drain)
/// marks nothing a reader of the world's changes would wake on.
#[cfg(test)]
pub(crate) fn state_last_changed(world: &World) -> bevy::ecs::change_detection::Tick {
    world.resource_ref::<ScriptWorld>().last_changed()
}

/// Core's world, read: for a system that takes `&World` and calls core's rules over it.
pub(crate) fn rules(world: &World) -> &paragon_core::world::World {
    &world.resource::<ScriptWorld>().0
}

/// Core's world, to change it: for an exclusive system. It is marked changed, as a `ResMut` written is.
pub(crate) fn rules_mut(world: &mut World) -> &mut paragon_core::world::World {
    &mut world.resource_mut::<ScriptWorld>().into_inner().0
}

/// `call` given core's world to change as the app's own bookkeeping (a drain, the input's gate, the pick's highlight),
/// not marked changed: no reader of the world's changes (`redraw_changed`, `redraw_worn`) waits on it.
pub(crate) fn with_rules_unmarked<T>(world: &mut World, call: impl FnOnce(&mut paragon_core::world::World) -> T) -> T {
    call(&mut world.resource_mut::<ScriptWorld>().bypass_change_detection().0)
}

/// `call` given core's world beside the rest of the app's, for an exclusive system that holds the app's parts while
/// core's rules run: the movies' drive, which lends the rules to the movies' hooks for the time it steps the movies
/// (ui/gui's `Lend`). Marked changed, as [`rules_mut`]. None where there is no rules' world. After the switch the rules'
/// world is the app's own and cannot sit beside it: the caller's parts then leave the world for the call instead
/// (plan-b2c step SW).
pub(crate) fn with_rules_beside<T>(
    world: &mut World,
    call: impl FnOnce(&mut World, &mut paragon_core::world::World) -> T,
) -> Option<T> {
    world.try_resource_scope(|app, mut rules: Mut<ScriptWorld>| call(app, &mut rules.0))
}

/// `world` made the app's rules' world, in place of the one it held.
// Its users come with the subsystems' steps (plan-b2c step 5) and the tests.
#[allow(dead_code)]
pub(crate) fn rules_into(app: &mut World, world: paragon_core::world::World) {
    app.insert_resource(ScriptWorld(world));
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

/// [`body_scope`] for a component with no default of its own: `placeholder` left in its place for the call.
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

/// [`body_scope`] for a component with no default: `placeholder` stands in its place for the call (a creature's
/// performer, held while the steering's drive changes its weapons).
pub(crate) fn body_scope_as<C, T>(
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

    /// When objects were made under ids out of order (a save's), the rules' view shall walk them in ascending id, the order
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
                walked.0 = rules.objects().map(|o| o.id).collect();
            });
        app.update();
        let walked = &app.world().resource::<Walked>().0;
        assert!(walked.is_sorted(), "{walked:?}");
        assert_eq!(*walked, rules(app.world()).ids());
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
        app.init_resource::<ScriptWorld>().init_resource::<ScriptCache>();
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
