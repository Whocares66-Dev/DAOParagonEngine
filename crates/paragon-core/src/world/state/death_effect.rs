//! Unfinished deaths live on their effect holders. Corpse decay remains world-wide.

use super::object_table::ObjectId;
use crate::world::World;
use bevy_ecs::entity_disabling::Disabled;
use bevy_ecs::prelude::{Component, FromWorld, Mut, QueryState, Resource};
use bevy_ecs::query::Allow;

/// A death effect awaiting ExecuteEffect's sub-action 51. Placeables can hold one too.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
#[component(storage = "SparseSet")]
pub struct PendingDeath {
    /// The effect's creator, passed through verbatim to DEATH even if its object is gone.
    pub killer: u32,
    /// World time when the step ends. An interrupted command keeps its killer and waits for a restart.
    pub due: Option<f64>,
    /// Preserve application order for script traces across archetype changes and world replacement.
    order: u64,
}

#[derive(Clone, Debug, Default, Resource)]
pub struct Deaths {
    next_order: u64,
    #[cfg(test)]
    pub(crate) dying: fixtures::Snapshot,
    /// The corpses' decay globals and the corpses waiting to fade (decay.rs).
    pub decay: crate::game::combat::decay::Decays,
}

#[derive(Resource)]
struct DeathTrace(QueryState<(&'static ObjectId, &'static PendingDeath), Allow<Disabled>>);

impl FromWorld for DeathTrace {
    fn from_world(ecs: &mut bevy_ecs::world::World) -> Self {
        Self(ecs.query_filtered())
    }
}

impl World {
    pub fn deaths(&self) -> &Deaths {
        let deaths = self.ecs().resource::<Deaths>();
        #[cfg(test)]
        deaths.dying.read_from(self);
        deaths
    }

    #[cfg(not(test))]
    pub fn deaths_mut(&mut self) -> &mut Deaths {
        self.ecs_mut().resource_mut::<Deaths>().into_inner()
    }

    pub fn pending_death(&self, holder: u32) -> Option<&PendingDeath> {
        self.part(holder)
    }

    pub fn set_pending_death(&mut self, holder: u32, killer: u32, due: Option<f64>) {
        let Some(entity) = self.entity_of(holder) else { return };
        let deaths = self.ecs_mut().resource_mut::<Deaths>().into_inner();
        let order = deaths.next_order;
        deaths.next_order += 1;
        self.ecs_mut()
            .entity_mut(entity)
            .insert(PendingDeath { killer, due, order });
    }

    /// Trace-only snapshot in application order. A cancellation and a completion both disappear.
    pub fn snapshot_pending_deaths(&mut self, out: &mut Vec<(u64, u32)>) {
        out.clear();
        let ecs = self.ecs_mut();
        ecs.init_resource::<DeathTrace>();
        ecs.resource_scope(|ecs, mut trace: Mut<DeathTrace>| {
            out.extend(trace.0.iter(ecs).map(|(id, death)| (death.order, id.0)));
        });
        out.sort_unstable();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::state::object::ObjectType;

    #[test]
    fn pending_deaths_follow_holders_and_application_order_across_both_replacements() {
        let mut made = World::default();
        let hero = made.hero();
        let prop = made.add(ObjectType::Placeable, "p", "", made.module(), Default::default());
        made.set_pending_death(prop, hero, Some(1.25));
        made.set_pending_death(hero, prop, None);
        let mut ecs = bevy_ecs::world::World::new();
        World::install(&mut ecs);
        let host = ecs.spawn_empty().id();
        let world = made.move_into(&mut ecs);
        let mut snapshot = Vec::new();
        world.snapshot_pending_deaths(&mut snapshot);
        // The host traces the holders in application order, ignoring the sequence numbers.
        let holders = |snapshot: &[(u64, u32)]| snapshot.iter().map(|&(_, id)| id).collect::<Vec<_>>();
        assert_eq!(holders(&snapshot), [prop, hero]);
        assert_eq!(world.pending_death(prop).unwrap().due, Some(1.25));
        assert_eq!(world.pending_death(hero).unwrap().due, None);

        let mut next = World::default();
        next.set_pending_death(next.hero(), 99, Some(4.5));
        world.unload_module(next);
        world.snapshot_pending_deaths(&mut snapshot);
        assert_eq!(holders(&snapshot), [hero]);
        let pending = world.pending_death(hero).unwrap();
        assert_eq!((pending.killer, pending.due), (99, Some(4.5)));
        assert!(world.ecs().get_entity(host).is_ok());
    }

    #[test]
    fn rekey_keeps_the_pending_step_but_reusing_a_destroyed_id_does_not() {
        let mut w = World::default();
        let id = w.add(ObjectType::Creature, "", "", w.module(), Default::default());
        w.set_pending_death(id, w.hero(), Some(2.0));
        let new = id + 100;
        w.rekey(id, new);
        assert!(w.pending_death(id).is_none());
        let pending = w.pending_death(new).unwrap();
        assert_eq!((pending.killer, pending.due), (w.hero(), Some(2.0)));
        w.destroy(new).unwrap();
        assert_eq!(
            w.add_as(Some(new), ObjectType::Creature, "", "", w.module(), Default::default()),
            new
        );
        assert!(w.pending_death(new).is_none());
        assert!(w.mod_core_events_mut().take_creature_died().is_empty());
    }
}

// Legacy controller, activity, and effect fixtures use collection syntax. Reads are
// snapshots only, and fixture writes go straight to the same components as gameplay.
#[cfg(test)]
pub(crate) use fixtures::Dying;

#[cfg(test)]
mod fixtures {
    use super::*;
    use std::ops::{Deref, DerefMut};
    use std::sync::{Arc, Mutex};

    #[derive(Debug, Clone, Copy)]
    pub(crate) struct Dying {
        pub creature: u32,
        pub killer: u32,
        pub due: Option<f64>,
    }

    #[derive(Default, Debug, Clone)]
    pub(crate) struct Snapshot(Arc<Mutex<Vec<Dying>>>);

    impl Snapshot {
        pub(super) fn read_from(&self, world: &World) {
            let mut entries = self.0.lock().unwrap();
            entries.clear();
            let ecs = world.ecs();
            let Some(mut query) = ecs.try_query_filtered::<(&ObjectId, &PendingDeath), Allow<Disabled>>() else {
                return;
            };
            entries.extend(query.iter(ecs).map(|(id, death)| Dying {
                creature: id.0,
                killer: death.killer,
                due: death.due,
            }));
            entries.sort_unstable_by_key(|d| world.pending_death(d.creature).unwrap().order);
        }

        pub(crate) fn iter(&self) -> impl Iterator<Item = Dying> {
            self.0.lock().unwrap().clone().into_iter()
        }

        pub(crate) fn is_empty(&self) -> bool {
            self.0.lock().unwrap().is_empty()
        }
    }

    pub(crate) struct FixtureDeaths<'a> {
        pub dying: Holders<'a>,
    }

    pub(crate) struct Holders<'a>(&'a mut World);

    impl Holders<'_> {
        pub fn push(&mut self, d: Dying) {
            self.0.set_pending_death(d.creature, d.killer, d.due);
        }

        pub fn clear(&mut self) {
            self.0.remove_from_all::<PendingDeath>();
        }
    }

    impl Deref for FixtureDeaths<'_> {
        type Target = Deaths;
        fn deref(&self) -> &Deaths {
            self.dying.0.deaths()
        }
    }

    impl DerefMut for FixtureDeaths<'_> {
        fn deref_mut(&mut self) -> &mut Deaths {
            self.dying.0.ecs_mut().resource_mut::<Deaths>().into_inner()
        }
    }

    impl World {
        pub(crate) fn deaths_mut(&mut self) -> FixtureDeaths<'_> {
            FixtureDeaths { dying: Holders(self) }
        }
    }
}
