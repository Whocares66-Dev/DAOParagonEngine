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

optional_parts! {
    AnimationSceneParts {
        sync_align: SyncAlign,
        twitch_countdown: TwitchCountdown,
        twitch_reset: TwitchReset,
        look_at: LookAtWrites,
        requests: Requests,
        model_level: ModelLevel,
        map_icon: MapIcon,
        frozen: Frozen,
        scene_bound: SceneBound,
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

    /// The host must retain each pending animation and scene change from the campaign world.
    /// Repeated look-at writes use the same queue and must arrive in order.
    #[test]
    fn animation_and_scene_changes_survive_world_transfer_until_destruction() {
        let mut made = World::default();
        let c = made.add(ObjectType::Creature, "c", "c", OBJECT_INVALID, Vec3::ZERO);
        made.sync_bind(c, c);
        made.insert_twitch_countdown(c, COUNTDOWN_MS);
        made.look_at(c).unwrap().disable();
        made.look_at(c).unwrap().enable();
        made.made_part(c, Requests::default);
        made.insert_model_level(c, LEVEL);
        made.map_icon_mut(c).unwrap().0 = Some(ICON_AT);
        made.insert_frozen(c);
        made.insert_scene_bound(c);

        let mut ecs = bevy_ecs::world::World::new();
        World::install(&mut ecs);
        let w = made.move_into(&mut ecs);
        assert_eq!(w.sync_align(c).unwrap().bound, Some(c));
        assert_eq!(w.twitch_countdown(c).unwrap().0, COUNTDOWN_MS);
        assert_eq!(w.look_at_written(c).unwrap().switches(), &[false, true]);
        assert!(w.animation_requests(c).is_some());
        assert_eq!(w.get_model_lod_level(c), LEVEL);
        assert_eq!(w.map_icon(c).unwrap().0, Some(ICON_AT));
        assert!(w.is_frozen(c) && w.is_scene_bound(c));

        w.destroy(c).unwrap();
        assert!(w.sync_align(c).is_none() && w.twitch_countdown(c).is_none());
        assert!(w.look_at_written(c).is_none() && w.animation_requests(c).is_none());
        assert!(w.model_level(c).is_none() && w.map_icon(c).is_none());
        assert!(!w.is_frozen(c) && !w.is_scene_bound(c));
        assert!(w.look_at(c).is_none());
    }
}
