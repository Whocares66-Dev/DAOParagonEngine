//! `DestroyObject`'s pending destroy as the exe keeps it, in two places that do not copy one another: the object's flag
//! (`CCObject` +0x2BD, [`crate::world::Object::destroy_pending`]) and engine event 0xB in AIMaster's one queue, queued by
//! `CCObject` slot 0x198 (0x00696A60) through `AddEventDeltaTime(0, ms, self, self, 0xB, null)` (0x0064ACE0) and delivered
//! to the object by its id as `AIMaster::ProcessEvent` (0x0064A8C0) does: an event whose object is not there (an area let go,
//! or destroyed since) is freed when due (0x0064A9B5), and one not yet due waits for the object rebuilt under that id. The
//! save writes the event with the rest of the queue (`AIMaster::WriteEventQueue` 0x0064A9D0, `CAIEvent::WriteToSave`
//! 0x0079BF10); the flag is no field of the save (`CCObject`'s load, 0x00698ED0, reads none), so a loaded object has it clear.

use crate::scripting::events::{EventData, Queued};
use crate::world::{ObjectType, World};

/// The engine event `DestroyObject` queues (`AddEventDeltaTime(.., 0xB, null)` in 0x00696A60; handler 0xB, NWN's EVENT_DESTROY_OBJECT).
pub const DESTROY_EVENT: i32 = 0xB;

/// What `CCObject` slot 0x198 (0x00696A60) does for an object whose flag is clear: sets it and queues event 0xB to the object,
/// from itself, due `at`. An object already pending, or none, is left (the first delay wins).
pub fn queue(world: &mut World, id: u32, at: f64) {
    let Some(o) = world.get_mut(id) else { return };
    if std::mem::replace(&mut o.destroy_pending, true) {
        return;
    }
    let mut event = EventData::new(DESTROY_EVENT);
    event.creator = id;
    event.target = id;
    event.plain = Some(DESTROY_EVENT);
    world.queue_delayed_to(
        id,
        Queued {
            at,
            event,
            script: None,
        },
    );
}

/// When the first event 0xB queued for the object falls due, none if there is none (a destroy refused or already delivered
/// leaves the flag set and no event).
pub fn due_at(world: &World, id: u32) -> Option<f64> {
    world
        .queue
        .iter()
        .filter(|(to, q, _)| *to == id && q.event.plain == Some(DESTROY_EVENT))
        .map(|(_, q, _)| q.at)
        .min_by(f64::total_cmp)
}

/// The object's event 0xB taken off the queue when it is due (an area of effect's, which its own update delivers).
pub fn take_due(world: &mut World, id: u32) -> bool {
    let now = world.now;
    let Some(i) = world
        .queue
        .iter()
        .position(|(to, q, _)| *to == id && q.event.plain == Some(DESTROY_EVENT) && q.at <= now)
    else {
        return false;
    };
    world.queue.remove(i);
    true
}

/// The events 0xB due by now, delivered in the queue's order to `CCObject::EventHandler` (0x00698A50), which destroys a
/// destroyable object (`remove_before_destroy`, then the object's destructor) and never the hero (`CCCreature`'s handler,
/// 0x006A25C0, drops the event for CharType 1); one it does not destroy leaves the flag set, so no later `DestroyObject` takes
/// it. An event whose object is not there is freed (0x0064A9B5). An area of effect's stays queued for its own handler
/// ([`take_due`], run by `aoe::update_area_of_effect`).
pub fn deliver(world: &mut World) {
    let now = world.now;
    let (due, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut world.queue).into_iter().partition(|(to, q, _)| {
        q.event.plain == Some(DESTROY_EVENT)
            && q.at <= now
            && world.get(*to).is_none_or(|o| o.kind != ObjectType::AreaOfEffect)
    });
    world.queue = kept;
    for (id, ..) in due {
        let hero = world.is_hero(id);
        if world.get(id).is_some_and(|o| !hero && o.destroyable()) {
            crate::game::items::remove_before_destroy(world, id);
            _ = world.destroy(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::test_support::world;

    /// `CCObject::EventHandler` (0x00698A50): the destroy event (0xB, `CMP EAX, 0xb` at 0x00698B41) on a destroyable object
    /// (+0x2BC set, 0x00698B46) takes it from its area (slot +0xFC at 0x00698B5B) and destroys it (slot 0 at 0x00698B65).
    #[test]
    fn event_handler_0x00698a50_destroys_a_destroyable_object() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        queue(&mut w, p, 0.0);
        deliver(&mut w);
        assert!(w.get(p).is_none());
    }

    /// `CCObject::EventHandler` (0x00698A50): a target not destroyable (+0x2BC clear) is left (the `JZ` at 0x00698B4D), its
    /// event spent and its pending flag still set.
    #[test]
    fn event_handler_0x00698a50_leaves_an_object_not_destroyable() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.get_mut(p).unwrap().state.insert("destroyable", 0);
        queue(&mut w, p, 0.0);
        deliver(&mut w);
        assert!(w.get(p).is_some());
        assert!(w.get(p).unwrap().destroy_pending);
        assert_eq!(due_at(&w, p), None);
    }
}
