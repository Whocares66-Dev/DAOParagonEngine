//! `CCObject`'s activity: whether an object is active or going inactive, whether its destruction is pending, its AI
//! level and its own update timer, the [`Activity`] component of its entity, found by the object's id
//! ([`World::activity`], [`World::activity_mut`]).

use crate::world::World;
use crate::world::state::object::AiLevel;
use crate::world::state::record;
use crate::world::state::timer::ObjectTimer;
use bevy_ecs::reflect::ReflectComponent;

/// What decides whether and when an object is updated (`CCObject`): its active byte, a deactivation pending, its
/// destroy flag, its AI level and its own update timer; a component of the object's entity beside its
/// [`Object`](crate::world::state::object::Object) (#532, the objects' plan, step B5). Every object is made with the
/// default one, active ([`World::add_as`]), as every object held these fields while they were `Object`'s.
///
/// The rules reach it by the object's id ([`World::activity`], [`World::activity_mut`]); a host through
/// `Query<&Activity>` on the object's entity, which a drawing's `Draws` names. A write marks this component changed,
/// not the object.
#[derive(Clone, Debug, PartialEq, Eq, bevy_ecs::component::Component, bevy_reflect::Reflect)]
#[reflect(Component)]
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
    #[reflect(ignore)]
    pub ai_level: AiLevel,
    /// Its update timer (`CCObject` +0x2B8; an area's own): the world time of its last update and the step that update
    /// took, which is the time its effects count ([`crate::world::World::update_object_timer`]).
    #[reflect(ignore)]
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
        self.part(id)
    }

    /// [`World::activity`], to change it.
    pub fn activity_mut(&mut self, id: u32) -> Option<&mut Activity> {
        self.part_mut(id)
    }
}
