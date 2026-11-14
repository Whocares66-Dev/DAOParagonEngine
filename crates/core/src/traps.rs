//! Traps and placeable collisions: the two events a placeable
//! raises of its own, EVENT_TYPE_TRAP_TRIGGERED (16) by a use and EVENT_TYPE_PLACEABLE_COLLISION (77) by a creature
//! walking into its trigger boxes.
//!
//! Not here: the physics sender of event 16 (`CCPlaceable::RaiseTrapTriggeredEvent` 0x0074F900, the creature
//! controller's trigger shape (mask 0x10) entering a placeable's box (mask 0x04)). Its masks' meaning is not clear
//! (`CCPlaceable::RaiseTrapTriggeredEvent` 0x0074F900), so nothing raises it; it would sit beside [`PlaceableCollisions`] as a second enter
//! test with the roles turned, and queue the same event (type 0x10, creator the placeable, object 0 the creature,
//! no ints).

use std::collections::HashSet;

use crate::vm::events::{EventData, Queued, gated};
use crate::world::{ObjectType, World};

/// script.ldf's `EVENT_TYPE_TRAP_TRIGGERED`.
pub const TRAP_TRIGGERED: i32 = 16;
/// script.ldf's `EVENT_TYPE_PLACEABLE_COLLISION`.
pub const PLACEABLE_COLLISION: i32 = 77;
/// The state key of a placeable's TrapFlag (+0x628), from its template.
pub const TRAP_FLAG: &str = "trap_flag";

/// How far the engine grows each box of a placeable's `.phy` for its trigger twin: `CCPlaceable::AddToScene`
/// (0x0074F7A0) calls `PhysicsObject::CreateTriggerShapes` (0x00839140) with 0.2f, and
/// `PhysicsActor::CreateTriggerShapes` (0x00820120) adds it to each half-extent.
pub const TRIGGER_MARGIN: f32 = 0.2;
/// The groups-mask bit a trigger box needs for the collision branch of `CPhysicsTriggerReport::OnTrigger`
/// (0x007E96B0): the trigger shape is the placeable's (mask 0x04, the `.phy` box's own).
pub const PLACEABLE_MASK: u32 = 0x04;

/// `CSSubActionHandler::UseObject` (0x007A78F0), the trap's part: a creature using a placeable whose TrapFlag is 1
/// queues EVENT_TYPE_TRAP_TRIGGERED (creator the user, no object, int or vector) where the event is enabled on the
/// placeable, and sends nothing where it is not; either way the use returns without sending USE. True where the use
/// is taken so (the caller sends no USE). A user that is not a creature, or a placeable with TrapFlag 0, is left to
/// the use.
pub fn trap_on_use(world: &mut World, target: u32, user: u32) -> bool {
    let trapped = world.get(target).is_some_and(|p| p.state.get(TRAP_FLAG) == Some(&1));
    let creature = world.get(user).is_some_and(|u| u.kind == ObjectType::Creature);
    if !trapped || !creature {
        return false;
    }
    if !gated(world, target, TRAP_TRIGGERED) {
        let mut e = EventData::new(TRAP_TRIGGERED);
        e.target = target;
        e.creator = user;
        // `AIMaster::AddEventDeltaTime(0, 0, user, target, 10)`: delivered by the AI master's update only.
        let at = world.now;
        world.queue_delayed(Queued {
            at,
            event: e,
            script: None,
        });
    }
    true
}

/// The enter edges of the controlled creature's controller into the placeables' trigger boxes
/// (`CPhysicsTriggerReport::OnTrigger` 0x007E96B0 -> `CCPlaceable::RaisePlaceableCollisionEvent` 0x0074DAA0). The host
/// measures the overlaps; this keeps the engine's rule for them.
///
/// The engine's rule: PhysX reports a trigger on enter, leave and stay and OnTrigger acts on the
/// enter alone, so a creature standing in a box raises the event once until it leaves and enters again. Only the
/// controlled creature counts, and only while its movement controller's state is not 0 (walking, running, stopping,
/// turning in place: creature +0xB20 = controller +0xF0). The placeable is tested for nothing but the repeat byte
/// (+0x6CD), which the raise sets and `ClientAIMaster::Update` (0x0064A2D0) clears, through `UpdateRoomVisibility`
/// (0x0074D8C0), every unpaused frame: so one placeable raises once a frame, though two of its boxes are entered
/// together.
///
/// The reports come from PhysX 2.8.1's simulation, a DLL the exe only loads (`PhysXLoader.dll!NxCreatePhysicsSDK`, called at
/// 0x008194A6 in `PhysicsManager::Initialize` 0x00819420), and reach `CPhysicsTriggerReport::OnTrigger` 0x007E96B0 as its
/// flags say (enter 0x10 or 0x4 of the shape flags, 1 the status's enter bit); the rule that makes them is the DLL's.
///
/// Inferred: the physics scene's trigger reports stand for a per-frame overlap test between the creature's capsule
/// and each box (the host's), and the first sample after the controlled creature changes is a baseline, with no
/// enter.
#[derive(Debug, Default)]
pub struct PlaceableCollisions {
    /// Whose overlaps `inside` holds.
    who: u32,
    /// The (placeable, box) pairs the creature overlapped at the last sample.
    inside: HashSet<(u32, u32)>,
}

impl PlaceableCollisions {
    /// One frame's sample: `overlapping` is every (placeable, box) pair the controlled creature `who` overlaps now,
    /// over the placeables that have trigger boxes (AddToScene's EnableCollisionEvent test is the host's); `moving`
    /// whether its movement state is not 0. The placeables to raise the event on, each once. Paused, nothing is
    /// sampled (the physics does not step, and the byte is not cleared).
    pub fn step(&mut self, paused: bool, who: u32, moving: bool, overlapping: &HashSet<(u32, u32)>) -> Vec<u32> {
        if paused {
            return Vec::new();
        }
        let baseline = who != self.who;
        let mut raised = Vec::new();
        if !baseline && moving {
            for pair in overlapping.difference(&self.inside) {
                if !raised.contains(&pair.0) {
                    raised.push(pair.0);
                }
            }
            raised.sort_unstable();
        }
        self.who = who;
        self.inside.clone_from(overlapping);
        raised
    }
}

/// `RaisePlaceableCollisionEvent` (0x0074DAA0): the event, queued as `AIMaster::AddEventDeltaTime(0, 0, id, id, 10,
/// ev)` (0x0064ACE0) does, to wait for the next drain: type 77, the placeable its creator and target, the creature
/// object 0, no ints and no vector.
pub fn raise_placeable_collision_event(world: &mut World, placeable: u32, creature: u32) {
    let mut e = EventData::new(PLACEABLE_COLLISION);
    e.target = placeable;
    e.creator = placeable;
    e.objects = vec![creature];
    let at = world.now;
    world.queue_delayed(Queued {
        at,
        event: e,
        script: None,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;

    fn world() -> (World, u32, u32) {
        let mut world = World::default();
        let placeable = world.add(ObjectType::Placeable, "plc", "plc", 0, Vec3::ZERO);
        let hero = world.hero();
        (world, placeable, hero)
    }

    #[test]
    fn a_trapped_placeable_used_by_a_creature_triggers_its_trap_and_is_not_used() {
        let (mut world, p, hero) = world();
        world.get_mut(p).unwrap().state.insert(TRAP_FLAG, 1);
        assert!(trap_on_use(&mut world, p, hero));
        assert_eq!(world.waiting(), 1);
        assert!(world.has_queued(TRAP_TRIGGERED));
    }

    #[test]
    fn a_trap_switched_off_sends_nothing_and_the_use_still_ends() {
        let (mut world, p, hero) = world();
        let o = world.get_mut(p).unwrap();
        o.state.insert(TRAP_FLAG, 1);
        o.disabled_events.insert(TRAP_TRIGGERED);
        assert!(trap_on_use(&mut world, p, hero));
        assert_eq!(world.waiting(), 0);
    }

    #[test]
    fn a_placeable_with_no_trap_is_used_as_before() {
        let (mut world, p, hero) = world();
        assert!(!trap_on_use(&mut world, p, hero), "no flag");
        world.get_mut(p).unwrap().state.insert(TRAP_FLAG, 0);
        assert!(!trap_on_use(&mut world, p, hero), "flag 0");
        // A user that is no creature leaves the use alone.
        world.get_mut(p).unwrap().state.insert(TRAP_FLAG, 1);
        let other = world.add(ObjectType::Placeable, "o", "o", 0, Vec3::ZERO);
        assert!(!trap_on_use(&mut world, p, other));
        assert_eq!(world.waiting(), 0);
    }

    #[test]
    fn the_trap_event_carries_the_user_as_creator_and_nothing_else() {
        let (mut world, p, hero) = world();
        world.get_mut(p).unwrap().state.insert(TRAP_FLAG, 1);
        trap_on_use(&mut world, p, hero);
        let queued = world.take_last_queued(p, TRAP_TRIGGERED).expect("queued");
        assert_eq!((queued.event.creator, queued.event.target), (hero, p));
        assert!(queued.event.objects.is_empty() && queued.event.ints.is_empty() && queued.event.locations.is_empty());
    }

    fn set(pairs: &[(u32, u32)]) -> HashSet<(u32, u32)> {
        pairs.iter().copied().collect()
    }

    #[test]
    fn only_an_enter_of_the_controlled_creature_moving_raises_the_event_once() {
        let mut c = PlaceableCollisions::default();
        let (hero, none) = (1, set(&[]));
        assert!(c.step(false, hero, true, &none).is_empty());
        assert_eq!(c.step(false, hero, true, &set(&[(7, 0)])), [7], "the enter");
        assert!(c.step(false, hero, true, &set(&[(7, 0)])).is_empty(), "standing in it");
        assert!(c.step(false, hero, true, &none).is_empty(), "the leave");
        assert_eq!(c.step(false, hero, true, &set(&[(7, 0)])), [7], "entered again");
    }

    #[test]
    fn a_creature_that_stands_still_or_is_not_controlled_raises_nothing() {
        let mut c = PlaceableCollisions::default();
        c.step(false, 1, true, &set(&[]));
        assert!(c.step(false, 1, false, &set(&[(7, 0)])).is_empty(), "not moving");
        assert!(
            c.step(false, 1, true, &set(&[(7, 0)])).is_empty(),
            "already in it: no new enter"
        );
        // Control moves to a creature already inside: its first sample is the baseline.
        assert!(c.step(false, 2, true, &set(&[(7, 0), (8, 0)])).is_empty());
        assert_eq!(c.step(false, 2, true, &set(&[(7, 0), (8, 0), (9, 1)])), [9]);
    }

    #[test]
    fn two_boxes_of_one_placeable_entered_together_raise_one_event_and_paused_nothing() {
        let mut c = PlaceableCollisions::default();
        c.step(false, 1, true, &set(&[]));
        assert!(c.step(true, 1, true, &set(&[(7, 0)])).is_empty(), "paused");
        assert_eq!(c.step(false, 1, true, &set(&[(7, 0), (7, 1), (8, 0)])), [7, 8]);
        // A second box entered while standing in the first is an enter of its own.
        assert_eq!(c.step(false, 1, true, &set(&[(7, 0), (7, 1), (8, 0), (8, 1)])), [8]);
    }

    #[test]
    fn the_collision_event_is_the_placeables_with_the_creature_as_object_zero() {
        let (mut world, p, hero) = world();
        raise_placeable_collision_event(&mut world, p, hero);
        let queued = world.take_last_queued(p, PLACEABLE_COLLISION).expect("queued");
        assert_eq!((queued.event.creator, queued.event.target), (p, p));
        assert_eq!(queued.event.objects, [hero]);
        assert!(queued.event.ints.is_empty() && queued.event.locations.is_empty());
    }
}
