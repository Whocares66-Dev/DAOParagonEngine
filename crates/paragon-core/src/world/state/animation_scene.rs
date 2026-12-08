//! What the world kept beside its objects by their ids for their animation and their scene, each now a component of the
//! object's entity (#532, the objects' plan, section 3: the side tables keyed by id become components of the object
//! they describe): a creature's sync-align ([`SyncAlign`]), its idle twitch's countdown ([`TwitchCountdown`]) and the
//! roll its next twitch pass owes it ([`TwitchReset`]), what its look-at was told since its last update
//! ([`LookAtWrites`]), the animation requests queued on an object ([`Requests`]), the model level an object is drawn
//! at ([`ModelLevel`]), where a creature's map icon is drawn ([`MapIcon`]), and the markers of an object a
//! conversation holds ([`Frozen`]) and of one the running cutscene player has bound ([`SceneBound`]). Each is found by
//! the object's id through its own accessors and goes with the object's entity; a pass that keeps the id order walks
//! [`Objects`] and reads the component (`World::ids_holding`), never a bare query.

use crate::animation::idle_twitch::{TwitchCountdown, TwitchReset};
use crate::animation::looking::LookAtWrites;
use crate::animation::play::Requests;
use crate::animation::sync_align::SyncAlign;
use crate::conversation::dialog_participant::{Frozen, SceneBound};
use crate::rendering::model_lod_level::ModelLevel;
use crate::world::World;
use crate::world::creature::minimap::MapIcon;
use crate::world::state::object_table::Objects;
use bevy_ecs::component::{Component, Mutable};
use bevy_ecs::entity::Entity;
use bevy_ecs::query::With;
use bevy_ecs::world::EntityWorldMut;

/// The animation and scene components one entity holds, taken off it to be put on another's
/// ([`World::replace_objects`]).
pub(crate) struct AnimationSceneParts {
    sync_align: Option<SyncAlign>,
    twitch_countdown: Option<TwitchCountdown>,
    twitch_reset: Option<TwitchReset>,
    look_at: Option<LookAtWrites>,
    requests: Option<Requests>,
    model_level: Option<ModelLevel>,
    map_icon: Option<MapIcon>,
    frozen: Option<Frozen>,
    scene_bound: Option<SceneBound>,
}

impl AnimationSceneParts {
    /// The components taken off `entity`.
    pub(crate) fn take(entity: &mut EntityWorldMut) -> Self {
        Self {
            sync_align: entity.take(),
            twitch_countdown: entity.take(),
            twitch_reset: entity.take(),
            look_at: entity.take(),
            requests: entity.take(),
            model_level: entity.take(),
            map_icon: entity.take(),
            frozen: entity.take(),
            scene_bound: entity.take(),
        }
    }

    /// The components put on `entity`.
    pub(crate) fn put(self, entity: &mut EntityWorldMut) {
        fn put<T: Component>(entity: &mut EntityWorldMut, part: Option<T>) {
            if let Some(part) = part {
                entity.insert(part);
            }
        }
        put(entity, self.sync_align);
        put(entity, self.twitch_countdown);
        put(entity, self.twitch_reset);
        put(entity, self.look_at);
        put(entity, self.requests);
        put(entity, self.model_level);
        put(entity, self.map_icon);
        put(entity, self.frozen);
        put(entity, self.scene_bound);
    }
}

impl World {
    /// The component `T` of the object of id `id`, made by `make` and given to it where it holds none: what the exe
    /// makes at its first use (a sync-align, a look-at's record of writes, an object's requests). None for an id naming
    /// no object.
    pub(crate) fn made_part<T: Component<Mutability = Mutable>>(
        &mut self,
        id: u32,
        make: impl FnOnce() -> T,
    ) -> Option<&mut T> {
        let Some(entity) = self.entity_of(id) else {
            // Keep the maker's evaluation even when the id names no object, as insert_part did.
            make();
            return None;
        };
        let mut entity = self.0.entity_mut(entity);
        entity.entry::<T>().or_insert_with(make);
        entity.into_mut::<T>().map(bevy_ecs::change_detection::Mut::into_inner)
    }

    /// The ids of the objects holding the component `T`, in ascending id order ([`Objects`]' order, which every pass
    /// over the objects keeps).
    pub(crate) fn ids_holding<T: Component>(&self) -> Vec<u32> {
        let ecs = &self.0;
        ecs.resource::<Objects>()
            .iter()
            .filter(|&(_, entity)| ecs.get::<T>(entity).is_some())
            .map(|(id, _)| id)
            .collect()
    }

    /// The component `T` taken off every entity holding it.
    pub(crate) fn remove_from_all<T: Component>(&mut self) {
        let holders: Vec<Entity> = match self.0.try_query_filtered::<Entity, With<T>>() {
            Some(mut query) => query.iter(&self.0).collect(),
            None => Vec::new(),
        };
        for entity in holders {
            self.0.entity_mut(entity).remove::<T>();
        }
    }

    /// The animation and scene components of the object of id `id` as `World`'s `Debug` prints them: those it holds.
    pub(crate) fn animation_scene_debug(&self, id: u32) -> Vec<&dyn std::fmt::Debug> {
        fn of<T: Component + std::fmt::Debug>(w: &World, id: u32) -> Option<&dyn std::fmt::Debug> {
            w.part::<T>(id).map(|p| p as &dyn std::fmt::Debug)
        }
        [
            of::<SyncAlign>(self, id),
            of::<TwitchCountdown>(self, id),
            of::<TwitchReset>(self, id),
            of::<LookAtWrites>(self, id),
            of::<Requests>(self, id),
            of::<ModelLevel>(self, id),
            of::<MapIcon>(self, id),
            of::<Frozen>(self, id),
            of::<SceneBound>(self, id),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::world::state::object::ObjectType;

    /// Fixture: the countdown, model level and map icon place given.
    const COUNTDOWN_MS: i32 = 1500;
    const LEVEL: i32 = 2;
    const ICON_AT: (f32, f32) = (3.0, 4.0);

    /// A creature given every animation and scene component.
    fn given_all(w: &mut World) -> u32 {
        let c = w.add(ObjectType::Creature, "c", "c", OBJECT_INVALID, Vec3::ZERO);
        w.sync_bind(c, c);
        w.insert_twitch_countdown(c, COUNTDOWN_MS);
        w.look_at(c).unwrap().disable();
        w.made_part(c, Requests::default);
        w.insert_model_level(c, LEVEL);
        w.map_icon_mut(c).unwrap().0 = Some(ICON_AT);
        w.insert_frozen(c);
        w.insert_scene_bound(c);
        c
    }

    /// What of the components the creature holds: its sync-align's binding, its countdown, its look-at's switches,
    /// whether it holds requests, its model level, its icon's place, frozen, bound.
    fn held(
        w: &World,
        c: u32,
    ) -> (
        Option<Option<u32>>,
        Option<i32>,
        Option<Vec<bool>>,
        bool,
        Option<i32>,
        Option<Option<(f32, f32)>>,
        bool,
        bool,
    ) {
        (
            w.sync_align(c).map(|s| s.bound),
            w.twitch_countdown(c).map(|t| t.0),
            w.look_at_written(c).map(|l| l.switches().to_vec()),
            w.animation_requests(c).is_some(),
            w.model_level(c).map(|l| l.0),
            w.map_icon(c).map(|i| i.0),
            w.is_frozen(c),
            w.is_scene_bound(c),
        )
    }

    /// When an object is given its animation and scene state, each part shall be found by the object's id, on its
    /// entity, until the object is destroyed, and none after.
    ///
    /// When a world made beside is moved into a Bevy world (a host's start, a test's), each object shall bring its
    /// animation and scene state.
    #[test]
    fn an_objects_animation_and_scene_parts_are_found_by_its_id_until_it_is_gone() {
        let mut w = World::default();
        let c = given_all(&mut w);
        assert_eq!(
            held(&w, c),
            (
                Some(Some(c)),
                Some(COUNTDOWN_MS),
                Some(vec![false]),
                true,
                Some(LEVEL),
                Some(Some(ICON_AT)),
                true,
                true
            )
        );
        let entity = w.entity_of(c).unwrap();
        assert!(w.ecs().get::<Frozen>(entity).is_some(), "on its entity");
        w.destroy(c);
        assert_eq!(
            held(&w, c),
            (None, None, None, false, None, None, false, false),
            "gone with the object"
        );
        let mut made = World::default();
        let c = given_all(&mut made);
        let before = held(&made, c);
        let mut ecs = bevy_ecs::world::World::new();
        World::install(&mut ecs);
        let world = made.move_into(&mut ecs);
        assert_eq!(held(world, c), before);
    }

    /// Lazy component creation must keep an existing value and evaluate the maker only when absent,
    /// including the legacy evaluation for a missing object id.
    #[test]
    fn making_a_part_preserves_existing_values_and_maker_evaluation() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", OBJECT_INVALID, Vec3::ZERO);
        let calls = std::cell::Cell::new(0);
        let make = || {
            calls.set(calls.get() + 1);
            ModelLevel(LEVEL)
        };
        w.made_part(c, make).unwrap().0 = LEVEL + 1;
        assert_eq!(w.made_part(c, make).unwrap().0, LEVEL + 1);
        assert_eq!(calls.get(), 1);
        assert!(w.made_part(OBJECT_INVALID, make).is_none());
        assert_eq!(calls.get(), 2);
    }

    /// When the objects holding a part are listed, they shall come in ascending id order, whatever order the parts were
    /// given in.
    #[test]
    fn the_objects_holding_a_part_are_listed_in_ascending_id() {
        let mut w = World::default();
        let ids: Vec<u32> = (0..3)
            .map(|_| w.add(ObjectType::Creature, "c", "c", OBJECT_INVALID, Vec3::ZERO))
            .collect();
        for &c in ids.iter().rev() {
            w.sync_bind(c, c);
        }
        assert_eq!(w.sync_aligned(), ids);
    }
}
