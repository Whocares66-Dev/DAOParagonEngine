//! `CCObject`'s activity: whether an object is active or going inactive, whether its destruction is pending, its AI
//! level and its own update timer, the [`Activity`] component of its entity, found by the object's id
//! ([`World::activity`], [`World::activity_mut`]).

use crate::world::World;
use crate::world::state::object::AiLevel;
use crate::world::state::record;
use crate::world::state::timer::ObjectTimer;

/// What decides whether and when an object is updated (`CCObject`): its active byte, a deactivation pending, its
/// destroy flag, its AI level and its own update timer; a component of the object's entity beside its
/// [`Object`](crate::world::state::object::Object) (#532, the objects' plan, step B5). Every object is made with the
/// default one, active ([`World::add_as`]), as every object held these fields while they were `Object`'s.
///
/// The rules reach it by the object's id ([`World::activity`], [`World::activity_mut`]); a host through
/// `Query<&Activity>` on the object's entity, which a drawing's `Draws` names. A write marks this component changed,
/// not the object.
#[derive(Clone, Debug, PartialEq, Eq, bevy_ecs::component::Component)]
pub struct Activity {
    /// The active byte (+0x2C5): on as made; `CCObject::SetActive` (0x00698CD0) writes it
    /// ([`crate::world::state::object::set_object_active`]), a load gives it the saved one
    /// ([`World::set_loaded_active`]).
    pub active: bool,
    /// A deactivation pending: the exe's creature byte +0x421, set by a CommandMoveToLocation with
    /// bDeactivateAtEnd when it starts (0x00745770, lib-agent-2's reading) and cleared by
    /// SetActive. While set the object answers inactive ([`Activity::is_active`]); the move's end, however it
    /// ends, deactivates it (commands.rs). The exe's animated SetObjectActive(FALSE) sets it too
    /// (0x00661B1F); that animation is not played here, so nothing else sets it.
    pub deactivating: bool,
    /// The destroy-pending flag (+0x2BD), set by `DestroyObject` (0x00696A60) with its event 0xB in the queue
    /// ([`destroy`](crate::world::destroy)).
    pub destroy_pending: bool,
    /// Its AI level and the script's pin on it.
    pub ai_level: AiLevel,
    /// Its update timer (`CCObject` +0x2B8; an area's own): the world time of its last update and the step that update
    /// took, which is the time its effects count ([`crate::world::World::update_object_timer`]).
    pub timer: ObjectTimer,
}

impl Default for Activity {
    /// As `CCObject::CCObject` (0x00699670) makes them: active, nothing pending, no AI level, the timer unset.
    fn default() -> Self {
        Self {
            active: true,
            deactivating: false,
            destroy_pending: false,
            ai_level: AiLevel::default(),
            timer: ObjectTimer::default(),
        }
    }
}

impl Activity {
    /// Whether it is active as the exe's test answers (0x00699FA0: +0x2C5 set and +0x421 clear,
    /// dev/PARTY.md): active and no deactivation pending. `GetObjectActive` and the searches'
    /// filter (0x0067FEC0) ask it.
    pub fn is_active(&self) -> bool {
        self.active && !self.deactivating
    }

    /// Its records by their name, as [`Object::records`](crate::world::state::object::Object::records) gives the
    /// object's: the AI level.
    pub fn records(&self) -> Vec<(&'static str, record::Value)> {
        vec![("ai_level", record::Value::Record(record::view(&self.ai_level)))]
    }

    /// One field of its records stored by its path, `record.field`, as
    /// [`Object::set_field`](crate::world::state::object::Object::set_field) stores the object's. False, with nothing
    /// stored, for a path none of its records has.
    pub fn set_field(&mut self, path: &str, value: record::Value) -> bool {
        match path.split_once('.') {
            Some(("ai_level", rest)) => record::set(&mut self.ai_level, rest, value),
            _ => false,
        }
    }

    /// The value of a field of its records by its path, as [`Self::set_field`] names it; none for a path none of its
    /// records has.
    pub fn field(&self, path: &str) -> Option<record::Value> {
        match path.split_once('.')? {
            ("ai_level", rest) => record::get(&self.ai_level, rest),
            _ => None,
        }
    }
}

impl World {
    /// The activity of the object of id `id`, whatever its kind; none for an id naming no object.
    pub fn activity(&self, id: u32) -> Option<&Activity> {
        let entity = self.entity_of(id)?;
        self.0.get::<Activity>(entity)
    }

    /// [`World::activity`], to change it.
    pub fn activity_mut(&mut self, id: u32) -> Option<&mut Activity> {
        let entity = self.entity_of(id)?;
        self.0
            .get_mut::<Activity>(entity)
            .map(bevy_ecs::change_detection::Mut::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::world::state::object::ObjectType;

    /// Fixture: the AI level given.
    const LEVEL: i32 = 2;

    /// An item made, turned inactive and given the AI level [`LEVEL`].
    fn set_down(w: &mut World) -> u32 {
        let item = w.add(ObjectType::Item, "i", "", OBJECT_INVALID, Vec3::ZERO);
        let a = w.activity_mut(item).unwrap();
        a.active = false;
        a.ai_level.level = LEVEL;
        item
    }

    /// What the object of id `id` holds of its activity: (active, AI level); none for an id naming no object.
    fn held(w: &World, id: u32) -> Option<(bool, i32)> {
        w.activity(id).map(|a| (a.active, a.ai_level.level))
    }

    /// When an object is made it shall be active with no deactivation or destruction pending; its activity shall be
    /// found by the object's id, on the object's own entity; once the object is destroyed its id shall find none.
    #[test]
    fn an_objects_activity_is_found_by_its_id_until_it_is_gone() {
        let mut w = World::default();
        let made = w.add(ObjectType::Item, "made", "", OBJECT_INVALID, Vec3::ZERO);
        assert_eq!(w.activity(made), Some(&Activity::default()), "made active");
        assert!(w.activity(made).unwrap().is_active());
        let item = set_down(&mut w);
        assert_eq!(held(&w, item), Some((false, LEVEL)));
        let entity = w.entity_of(item).unwrap();
        assert_eq!(
            w.ecs().get::<Activity>(entity).map(|a| a.active),
            Some(false),
            "on its entity"
        );
        w.destroy(item);
        assert_eq!(held(&w, item), None, "gone with the object");
    }

    /// When a world made beside is moved into a Bevy world (a host's start, a test's), each object shall bring its
    /// activity.
    #[test]
    fn a_world_moved_in_brings_each_objects_activity() {
        let mut made = World::default();
        let item = set_down(&mut made);
        let mut ecs = bevy_ecs::world::World::new();
        World::install(&mut ecs);
        let world = made.move_into(&mut ecs);
        assert_eq!(held(world, item), Some((false, LEVEL)));
    }
}
