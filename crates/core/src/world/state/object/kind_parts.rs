//! An object's kind part: the fields its class adds to `CCObject` (a creature's `CCCreature`, a placeable's
//! `CCPlaceable`, a trigger's, a sound object's, a waypoint's, a store's, an area of effect's, an item's, a
//! projectile's), each a component of the object's entity of its own, on an object of that kind and no other (#532, the
//! objects' plan, section 3). A reader asks the class by asking for the part (`World::creature`, `World::placeable`,
//! ...), as `CServerExoAppInternal::GetCreatureById` (0x005D58C0) answers null for an object of another class; a query
//! over one kind filters by its part, with no marker for the kind besides.

use crate::game::combat::CreatureData;
use crate::game::combat::aoe::AoeData;
use crate::game::effects::projectiles::Projectile;
use crate::game::items::ItemData;
use crate::game::store::Store;
use crate::world::World;
use crate::world::objects::placeable::Placeable;
use crate::world::objects::sound::Sound;
use crate::world::objects::trigger::Trigger;
use crate::world::objects::waypoint::Waypoint;
use crate::world::state::object::Lifecycle;
use crate::world::state::object::ObjectType;
use crate::world::state::record;
use bevy_ecs::change_detection::Mut;
use bevy_ecs::component::{Component, Mutable};
use bevy_ecs::world::EntityWorldMut;

/// The kind parts one entity holds, taken off it to be put on another's ([`World::replace_objects`]): an object holds
/// its own kind's part, or none.
pub(crate) struct KindParts {
    creature: Option<CreatureData>,
    item: Option<ItemData>,
    projectile: Option<Projectile>,
    store: Option<Store>,
    aoe: Option<AoeData>,
    placeable: Option<Placeable>,
    trigger: Option<Trigger>,
    sound: Option<Sound>,
    waypoint: Option<Waypoint>,
}

impl KindParts {
    /// The parts taken off `entity`.
    pub(crate) fn take(entity: &mut EntityWorldMut) -> Self {
        Self {
            creature: entity.take(),
            item: entity.take(),
            projectile: entity.take(),
            store: entity.take(),
            aoe: entity.take(),
            placeable: entity.take(),
            trigger: entity.take(),
            sound: entity.take(),
            waypoint: entity.take(),
        }
    }

    /// The parts put on `entity`.
    pub(crate) fn put(self, entity: &mut EntityWorldMut) {
        fn put<T: Component>(entity: &mut EntityWorldMut, part: Option<T>) {
            if let Some(part) = part {
                entity.insert(part);
            }
        }
        put(entity, self.creature);
        put(entity, self.item);
        put(entity, self.projectile);
        put(entity, self.store);
        put(entity, self.aoe);
        put(entity, self.placeable);
        put(entity, self.trigger);
        put(entity, self.sound);
        put(entity, self.waypoint);
    }
}

impl World {
    /// The part `T` of the object of id `id`: none for an id naming no object and for an object of another kind.
    pub(crate) fn part<T: Component>(&self, id: u32) -> Option<&T> {
        let entity = self.entity_of(id)?;
        self.0.get::<T>(entity)
    }

    /// [`World::part`], to change it: the part is marked changed, not the object.
    pub(crate) fn part_mut<T: Component<Mutability = Mutable>>(&mut self, id: u32) -> Option<&mut T> {
        let entity = self.entity_of(id)?;
        self.0.get_mut::<T>(entity).map(Mut::into_inner)
    }

    /// The part `part` given to the object of id `id`, in place of the one of its type it held: what a maker of an
    /// object whose part comes after the object does (an item's values, a projectile's, an area of effect's as its
    /// effect or a save gives them). None, with nothing given, for an id naming no object.
    pub fn insert_part<T: Component<Mutability = Mutable>>(&mut self, id: u32, part: T) -> Option<&mut T> {
        let entity = self.entity_of(id)?;
        self.0.entity_mut(entity).insert(part);
        self.part_mut(id)
    }

    /// The part `T` taken off the object of id `id`: the object is then of no kind that part makes it.
    pub fn remove_part<T: Component>(&mut self, id: u32) -> Option<T> {
        let entity = self.entity_of(id)?;
        self.0.entity_mut(entity).take::<T>()
    }

    /// The part of an object made of kind `kind` as its class's constructor makes it ([`World::add_as`]): a creature's,
    /// a store's, an area of effect's, a placeable's, a trigger's, a sound object's and a waypoint's from their
    /// defaults. An item's and a projectile's are given by their makers once their template or shot is read
    /// ([`World::insert_part`]).
    pub(crate) fn make_kind_part(&mut self, id: u32, kind: ObjectType) {
        match kind {
            ObjectType::Creature => {
                self.insert_part(id, CreatureData::default());
                self.insert_part(id, crate::world::creature::minimap::MapIcon::default());
            }
            ObjectType::Store => {
                self.insert_part(id, Store::default());
            }
            ObjectType::AreaOfEffect => {
                self.insert_part(id, AoeData::default());
            }
            ObjectType::Placeable => {
                self.insert_part(id, Placeable::default());
            }
            ObjectType::Trigger => {
                self.insert_part(id, Trigger::default());
            }
            ObjectType::Sound => {
                self.insert_part(id, Sound::default());
            }
            ObjectType::Waypoint => {
                self.insert_part(id, Waypoint::default());
            }
            _ => {}
        }
    }

    /// The kind part of the object of id `id` as `World`'s `Debug` prints it: none, or its one part.
    pub(crate) fn kind_parts_debug(&self, id: u32) -> Vec<&dyn std::fmt::Debug> {
        fn of<T: Component + std::fmt::Debug>(w: &World, id: u32) -> Option<&dyn std::fmt::Debug> {
            w.part::<T>(id).map(|p| p as &dyn std::fmt::Debug)
        }
        [
            of::<CreatureData>(self, id),
            of::<ItemData>(self, id),
            of::<Projectile>(self, id),
            of::<Store>(self, id),
            of::<AoeData>(self, id),
            of::<Placeable>(self, id),
            of::<Trigger>(self, id),
            of::<Sound>(self, id),
            of::<Waypoint>(self, id),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    /// The first-entry record of the object of id `id` where its class has one: a creature's, a placeable's or a
    /// trigger's; none for any other (their add-to-area, slot +0xF8, is the class's own: `CCCreature::SetLocation`
    /// 0x006B6BC0, `CCPlaceable::SetLocation` 0x00750B10, `CCTrigger::SetLocation` 0x0079B6B0).
    pub fn lifecycle(&self, id: u32) -> Option<&Lifecycle> {
        match self.get(id)?.kind {
            ObjectType::Creature => self.creature(id).map(|c| &c.lifecycle),
            ObjectType::Placeable => self.placeable(id).map(|p| &p.lifecycle),
            ObjectType::Trigger => self.trigger(id).map(|t| &t.lifecycle),
            _ => None,
        }
    }

    /// [`World::lifecycle`], to change it.
    pub fn lifecycle_mut(&mut self, id: u32) -> Option<&mut Lifecycle> {
        let kind = self.get(id)?.kind;
        match kind {
            ObjectType::Creature => self.creature_mut(id).map(|c| &mut c.lifecycle),
            ObjectType::Placeable => self.placeable_mut(id).map(|p| &mut p.lifecycle),
            ObjectType::Trigger => self.trigger_mut(id).map(|t| &mut t.lifecycle),
            _ => None,
        }
    }

    /// The records of the kind part of the object of id `id` by their name, as the remote control prints them after the
    /// object's own ([`Object::records`](crate::world::state::object::Object::records)): a placeable's, a creature's, a
    /// trigger's, a sound object's, a waypoint's; none for another kind.
    pub fn kind_part_records(&self, id: u32) -> Vec<(&'static str, record::Value)> {
        use record::{Value::Record as R, view};
        [
            self.placeable(id).map(|p| ("placeable", R(p.records()))),
            self.creature(id).map(|c| ("creature", R(c.records()))),
            self.trigger(id).map(|t| ("trigger", R(t.records()))),
            self.sound(id).map(|s| ("sound", R(view(s)))),
            self.waypoint(id).map(|w| ("waypoint", R(w.records()))),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    /// One field of the kind part's records of the object of id `id` stored by its path, `part.field`, as
    /// [`Object::set_field`](crate::world::state::object::Object::set_field) stores the object's own: nothing for an
    /// object that has no such part, as `GetCreatureById` and `GetPlaceableById` answer for it. False, with nothing
    /// stored, for a path no part of the object has.
    pub fn set_kind_part_field(&mut self, id: u32, path: &str, value: record::Value) -> bool {
        let Some((name, rest)) = path.split_once('.') else {
            return false;
        };
        match name {
            "creature" => self.creature_mut(id).is_some_and(|c| c.set_field(rest, value)),
            "placeable" => self.placeable_mut(id).is_some_and(|p| p.set_field(rest, value)),
            "trigger" => self.trigger_mut(id).is_some_and(|t| t.set_field(rest, value)),
            "sound" => self.sound_mut(id).is_some_and(|s| record::set(s, rest, value)),
            "waypoint" => self.waypoint_mut(id).is_some_and(|w| w.set_field(rest, value)),
            _ => false,
        }
    }

    /// The value of a field of the kind part's records of the object of id `id` by its path, as
    /// [`World::set_kind_part_field`] names it; none for a path no part of the object has.
    pub fn kind_part_field(&self, id: u32, path: &str) -> Option<record::Value> {
        let (name, rest) = path.split_once('.')?;
        match name {
            "creature" => self.creature(id)?.field(rest),
            "placeable" => self.placeable(id)?.field(rest),
            "trigger" => self.trigger(id)?.field(rest),
            "sound" => record::get(self.sound(id)?, rest),
            "waypoint" => self.waypoint(id)?.field(rest),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::game::combat::CreatureData;
    use crate::game::items::ItemData;
    use crate::math::Vec3;
    use crate::world::World;
    use crate::world::objects::placeable::Placeable;
    use crate::world::state::object::ObjectType;

    /// An object's kind part is on its entity exactly while it is of that kind: a creature has a creature's and no
    /// placeable's, a placeable the reverse, and either is found by the object's id until the object is gone.
    #[test]
    fn an_objects_kind_part_is_found_by_its_id_until_it_is_gone() {
        let (mut w, area) = crate::test_support::world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        assert!(
            w.creature(c).is_some() && w.placeable(c).is_none(),
            "a creature's part alone"
        );
        assert!(
            w.placeable(p).is_some() && w.creature(p).is_none(),
            "a placeable's part alone"
        );
        let entity = w.entity_of(c).unwrap();
        assert!(w.ecs().get::<CreatureData>(entity).is_some(), "on its entity");
        w.destroy(c);
        assert!(w.creature(c).is_none(), "gone with the object");
    }

    /// An item's values are given after the item is made, as its template is read: none before, found by its id after.
    #[test]
    fn an_items_part_is_given_after_the_item_is_made() {
        let (mut w, _) = crate::test_support::world();
        let i = w.add(
            ObjectType::Item,
            "i",
            "i",
            crate::scripting::value::OBJECT_INVALID,
            Vec3::ZERO,
        );
        assert!(w.item(i).is_none(), "made without its values");
        let data = ItemData::of(&crate::game::items::ItemTemplate::default());
        w.insert_part(i, data.clone());
        assert_eq!(w.item(i), Some(&data));
    }

    /// The kind parts come with a world moved in, each on its own object's entity.
    #[test]
    fn the_kind_parts_come_with_a_world_moved_in() {
        let (mut made, area) = crate::test_support::world();
        let p = made.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        made.placeable_mut(p).unwrap().turning = true;
        let hero = made.hero();
        made.creature_mut(hero).unwrap().roam_radius = 6.0;
        let mut w = World::default();
        w.replace_objects(&mut made);
        assert!(w.placeable(p).is_some_and(|x: &Placeable| x.turning));
        assert_eq!(w.creature(hero).map(|c| c.roam_radius), Some(6.0));
        assert!(w.creature(p).is_none() && w.placeable(hero).is_none());
    }
}
