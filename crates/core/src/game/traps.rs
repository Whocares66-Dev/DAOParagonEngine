//! Traps and placeable collisions: the two events a placeable
//! raises of its own, EVENT_TYPE_TRAP_TRIGGERED (16) by a use and EVENT_TYPE_PLACEABLE_COLLISION (77) by a creature
//! walking into its trigger boxes.
//!
//! Not here: the physics sender of event 16's other raise ([`raise_trap_triggered_event`], from
//! `CPhysicsTriggerReport::OnTrigger` 0x007E96B0: the creature controller's trigger shape (mask 0x10) entering a
//! placeable's box (mask 0x04)). Its masks' meaning is not clear, so nothing calls the raise yet; the sender would sit
//! beside [`PlaceableCollisions`] as a second enter test with the roles turned.

use std::collections::HashSet;

use crate::game::commands::Location;
use crate::math::Vec3;
use crate::scripting::events::{EventData, Queued, gated};
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::object::ObjectType;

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
/// (+0x6CD), which the raise sets and `ClientAIMaster::Update` (0x0064A2D0) clears, through `CCPlaceable::AIUpdate`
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

/// `CCPlaceable::RaiseTrapTriggeredEvent` (0x0074F900): the trap's count taken off the walk grid first
/// (`UnstampTrapPatch` 0x0074E640 at 0x0074F925, [`World::count_trap_patch`]: the placeable's current patch at its place
/// and facing now; nothing where its area has no grid or its state no patch), its detected flag left as it is; then
/// EVENT_TYPE_TRAP_TRIGGERED queued as `AIMaster::AddEventDeltaTime(0, 0, id, id, 10, ev)` (0x0064ACE0 at 0x0074F9B0)
/// does, to wait for the next drain, with no gate on the event: the placeable its creator and target (0x0074F96E),
/// `object` its object 0 (`SetObject(0)` 0x00A5B950 at 0x0074F97A) and `position` its vector 0 (`SetVector(0)` 0x00A5A9B0
/// at 0x0074F988), no ints.
pub fn raise_trap_triggered_event(world: &mut World, placeable: u32, object: u32, position: Vec3) {
    world.count_trap_patch(placeable, crate::world::objects::walk_patch::PatchWrite::Lift);
    let mut e = EventData::new(TRAP_TRIGGERED);
    e.target = placeable;
    e.creator = placeable;
    e.objects = vec![object];
    // An event's vector is a location's position alone (`SetEventLocation` 0x006585F0 keeps no area or facing).
    e.locations = vec![Location {
        area: OBJECT_INVALID,
        position,
        facing: 0.0,
        orientation: None,
    }];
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
    use crate::ai::pathfinding::grid::WalkGrid;
    use crate::ai::pathfinding::placeable_patch::WalkPatch;

    fn world() -> (World, u32, u32) {
        let mut world = World::default();
        let placeable = world.add(ObjectType::Placeable, "plc", "plc", 0, Vec3::ZERO);
        let hero = world.hero();
        (world, placeable, hero)
    }

    /// `CCPlaceable::AddToScene` (0x0074F7A0) hands `PhysicsObject::CreateTriggerShapes` (slot 0x5C, CALL 0x0074F841) the
    /// float at 0x00AE7524, 0.2 (the decompile's 0x3E4CCCCD): what each trigger twin's half-extents are grown by.
    #[test]
    fn add_to_scene_0x0074f7a0_grows_the_trigger_twins_by_a_fifth_of_a_metre() {
        assert_eq!(TRIGGER_MARGIN.to_bits(), 0x3E4C_CCCD);
        assert_eq!(TRIGGER_MARGIN, 0.2);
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

    /// A placeable standing at (2, 2) over cell (4, 4) of a ten by ten grid of half-metre cells, its type's one patch for
    /// state 0 and none past it, and the hero.
    fn trap() -> (World, u32, u32) {
        let mut world = World::default();
        let patch = WalkPatch {
            columns: 1,
            rows: 1,
            cell: 0.5,
            base: crate::math::Vec2::ZERO,
            padding: 0.25,
            cells: vec![1],
        };
        let types = crate::world::objects::walk_patch::test_types::OneType {
            patches: vec![patch],
            ..Default::default()
        };
        let area = crate::world::objects::walk_patch::test_types::area_with_grid(
            &mut world,
            WalkGrid::test_grid(vec![0u8; 100], 10),
            types,
        );
        let placeable = world.add(ObjectType::Placeable, "plc", "plc", area, Vec3::new(2.0, 2.0, 0.0));
        let hero = world.hero();
        (world, placeable, hero)
    }

    /// The grid of the trap's area.
    fn grid(world: &World, placeable: u32) -> &WalkGrid {
        world.walk_grid_of(placeable).expect("the trap's area has a grid")
    }

    /// `RaiseTrapTriggeredEvent` (0x0074F900) first takes the trap's count off the grid (`UnstampTrapPatch` 0x0074E640 at
    /// 0x0074F925), at the placeable's current patch, place and facing: a detected trap's count is gone before the call
    /// returns. With no patch for its state nothing comes off.
    #[test]
    fn a_sprung_trap_takes_its_count_off_the_grid_in_the_call() {
        let (mut world, p, hero) = trap();
        let clean = grid(&world, p).clone();
        world.for_script_set_trap_detected(p, 1, false);
        assert!(!grid(&world, p).same_bytes(&clean), "counted");
        let counted = grid(&world, p).clone();
        world.get_mut(p).unwrap().placeable.as_mut().unwrap().load(1);
        raise_trap_triggered_event(&mut world, p, hero, Vec3::ZERO);
        assert!(
            grid(&world, p).same_bytes(&counted),
            "no patch for state 1: nothing off"
        );
        world.get_mut(p).unwrap().placeable.as_mut().unwrap().load(0);
        raise_trap_triggered_event(&mut world, p, hero, Vec3::ZERO);
        assert!(grid(&world, p).same_bytes(&clean));
    }

    /// `RaiseTrapTriggeredEvent` (0x0074F900) leaves the trap's detected flag as it is, so an undetect (0x0074FBD0) is a
    /// change and takes the count off again, to the floor of 0.
    #[test]
    fn a_sprung_trap_keeps_its_detected_flag() {
        let (mut world, p, hero) = trap();
        world.for_script_set_trap_detected(p, 1, false);
        raise_trap_triggered_event(&mut world, p, hero, Vec3::ZERO);
        assert_eq!(world.get(p).unwrap().placeable.as_ref().unwrap().trap_detected(), 1);
        let sprung = grid(&world, p).clone();
        world.for_script_set_trap_detected(p, 0, false);
        assert!(grid(&world, p).same_bytes(&sprung), "the count is at its floor already");
    }

    /// `RaiseTrapTriggeredEvent` (0x0074F900): the event is type 16, EVENT_TYPE_TRAP_TRIGGERED (0x0074F962), the placeable
    /// its creator (0x0074F96E) and its target (AddEventDeltaTime 0x0064ACE0, the id twice).
    #[test]
    fn raise_trap_triggered_event_0x0074f900_is_the_placeables_own_event_16() {
        let (mut world, p, hero) = trap();
        raise_trap_triggered_event(&mut world, p, hero, Vec3::ZERO);
        let queued = world.take_last_queued(p, TRAP_TRIGGERED).expect("queued");
        assert_eq!(queued.event.kind, TRAP_TRIGGERED);
        assert_eq!((queued.event.creator, queued.event.target), (p, p));
    }

    /// `RaiseTrapTriggeredEvent` (0x0074F900): object 0 is the object given (`SetObject(0)` at 0x0074F97A), vector 0 the
    /// position given (`SetVector(0)` at 0x0074F988), and there are no ints.
    #[test]
    fn raise_trap_triggered_event_0x0074f900_carries_the_object_and_the_position() {
        let (mut world, p, hero) = trap();
        let at = Vec3::new(1.0, 2.0, 3.0);
        raise_trap_triggered_event(&mut world, p, hero, at);
        let queued = world.take_last_queued(p, TRAP_TRIGGERED).expect("queued");
        assert_eq!(queued.event.objects, [hero]);
        assert_eq!(
            queued.event.locations.iter().map(|l| l.position).collect::<Vec<_>>(),
            [at]
        );
        assert!(queued.event.ints.is_empty());
    }

    /// `RaiseTrapTriggeredEvent` (0x0074F900) queues the event for the AI master's drain (AddEventDeltaTime 0x0064ACE0, delta
    /// 0), not run at once, and tests no gate: an event switched off on the placeable is queued all the same.
    #[test]
    fn raise_trap_triggered_event_0x0074f900_queues_the_event_ungated() {
        let (mut world, p, hero) = trap();
        world.get_mut(p).unwrap().disabled_events.insert(TRAP_TRIGGERED);
        raise_trap_triggered_event(&mut world, p, hero, Vec3::ZERO);
        assert_eq!(world.waiting(), 1);
        assert!(world.has_queued(TRAP_TRIGGERED));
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

    /// `RaisePlaceableCollisionEvent` (0x0074DAA0) queues event 77 (0x0074DB45) for the AI master's drain
    /// (`AddEventDeltaTime` 0x0064ACE0 at 0x0074DB80, delta 0), not run at once, and tests no gate: an event switched off
    /// on the placeable is queued all the same.
    #[test]
    fn raise_placeable_collision_event_0x0074daa0_queues_event_77_ungated() {
        let (mut world, p, hero) = world();
        world.get_mut(p).unwrap().disabled_events.insert(PLACEABLE_COLLISION);
        raise_placeable_collision_event(&mut world, p, hero);
        assert_eq!(world.waiting(), 1);
        assert!(world.has_queued(PLACEABLE_COLLISION));
        let queued = world
            .take_last_queued(p, PLACEABLE_COLLISION)
            .expect("queued to the placeable");
        assert_eq!(queued.at, world.now, "delta 0");
        assert!(queued.script.is_none());
    }
}
