//! Traps and placeable collisions: the two events a placeable
//! raises of its own, EVENT_TYPE_TRAP_TRIGGERED (16) by a use and EVENT_TYPE_PLACEABLE_COLLISION (77) by a creature
//! walking into its trigger boxes.
//!
//! The physics report (`CPhysicsTriggerReport::OnTrigger` 0x007E96B0, called by `PhysicsTriggerReport::onTrigger`
//! 0x00838EB0 with the trigger shape's groups mask, the other shape's and the status: enter 1, stay 2, leave 4,
//! `FromNxTriggerFlags`) has two halves, and the exe's shapes reach both:
//! - **The placeable's twin as the trigger, a controller the other** (masks 0x04 and 0x10, on enter; the tests at
//!   0x007E97CC to 0x007E97DA): event 77 ([`raise_placeable_collision_event`]). The twins are in shape group 3
//!   (`PhysicsActor::CreateTriggerShapes` 0x00820120).
//! - **A controller as the trigger, a placeable's shape the other** (masks 0x10 and 0x04; 0x007E96B4, 0x007E96C3): on
//!   enter event 16 ([`controller_entered`]), on stay a still door's put-back of the creature ([`controller_stays`]),
//!   on leave nothing.
//!
//! One report keeps the edges of both ([`TriggerReport`]) and [`on_trigger`] dispatches them.
//!
//! How the second half is reached. A controller's capsule is a trigger shape (`SetTrigger(1)` 0x008385F0, the shape's
//! `setFlag(NX_TRIGGER_ENABLE)`, at `CreatePhysicsController` 0x006B1ED0), in shape group 4 with mask 0x10. A
//! placeable's own shapes are in shape group 8 whatever their `.phy` says: `PhysicsObject::CreateActor` (0x00839DA0)
//! hands `PhysicsActor::Create` (0x00820470) the group 8 where the object's owner is a placeable (`MOV EBX, 8` at
//! 0x00839EB9; 3 for a creature's, 0x00839EA2; 5 where its flag is set), and Create stores it in each shape. The scene
//! (`PhysicsScene`'s constructor 0x0082DA80) turns every group pair off and then on (1, 5), (6, 5), (3, 4) and (8, 4),
//! and its groups-mask filter passes every pair (constants 0, ops AND, the bool false), so a controller's capsule meets
//! every shape of every placeable, and the report's own mask tests choose. An earlier reading here took the
//! placeables' shapes for group 0, from the `.phy` field, and this half for unreached; the group is the owner's.
//!
//! The capsule PhysX reports for is not the controller's swept volume but its kinematic actor's, 0.8 of the radius and
//! of the height about the same centre (NxCharacter 2.8.1, `CapsuleController`'s constructor: `radius * 0.8f`,
//! `height * 0.8f`; [`REPORT_CAPSULE_SCALE`]), moved by `moveGlobalPosition` after each move and each `setPosition`.
//! The controller's own sweep keeps the whole capsule out of a placeable's shapes (shape group 8 is in its active
//! groups), so the smaller one comes to overlap a placeable's shape only where the shape comes onto the creature (a
//! door swinging, a placeable made or moved there) or the creature is put into it (a SetPosition, a spawn, a scene).

use std::collections::{HashMap, HashSet};

use crate::ai::movement::Motion;
use crate::math::Vec3;
use crate::scripting::event_types::{placeable_collision, trap_triggered};
use crate::world::World;
use crate::world::game::Data;
use crate::world::objects::placeable::Placeable;
use crate::world::state::object::model_state::ModelState;
use crate::world::state::object::place::Place;
use crate::world::state::object::{Object, ObjectType};

/// script.ldf's `EVENT_TYPE_TRAP_TRIGGERED`.
pub const TRAP_TRIGGERED: i32 = trap_triggered::KIND;
/// script.ldf's `EVENT_TYPE_PLACEABLE_COLLISION`.
pub const PLACEABLE_COLLISION: i32 = placeable_collision::KIND;
/// The state key of a placeable's TrapFlag (+0x628), from its template.
/// (Its path in the placeable's records, which the lists by name give.)
pub const TRAP_FLAG: &str = "placeable.trap.flag";

/// How far the engine grows each box of a placeable's `.phy` for its trigger twin: `CCPlaceable::AddToScene`
/// (0x0074F7A0, `CALL` at 0x0074F841) calls `PhysicsObject::CreateTriggerShapes` (0x00839140) with 0.2f (the float
/// at 0x00AE7524), and `PhysicsActor::CreateTriggerShapes` (0x00820120) adds it to each half-extent.
pub const TRIGGER_MARGIN: f32 = 0.2;
/// The groups-mask bit a trigger box needs for the collision branch of `CPhysicsTriggerReport::OnTrigger`
/// (0x007E96B0): the trigger shape is the placeable's (mask 0x04, the `.phy` box's own).
pub const PLACEABLE_MASK: u32 = 0x04;

/// The share of a controller's radius and height its kinematic actor's capsule has, the capsule PhysX's trigger
/// reports are made for (NxCharacter 2.8.1, `CapsuleController`'s constructor: `capsuleDesc.radius = radius * 0.8f`,
/// `capsuleDesc.height = height * 0.8f`; `setRadius` and `setHeight` keep the share).
pub const REPORT_CAPSULE_SCALE: f32 = 0.8;

/// Original shapes are numbered among all shapes. Only boxes have trigger twins,
/// numbered separately among the boxes. PhysX reports the two contacts independently.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PlaceableShape {
    /// A shape of the placeable's own (group 8), which the controller's capsule, a trigger shape, overlaps.
    Own(u32),
    /// The box's trigger twin (group 3, `CreateTriggerShapes` 0x00820120), which overlaps the controller's capsule.
    Twin(u32),
}

/// One pair of shapes the report is made for: (creature, placeable, the placeable's shape).
pub type ShapePair = (u32, u32, PlaceableShape);

/// What one step of the physics scene reports ([`TriggerReport::step`]): each pair of shapes entered and each stayed
/// in, in the order of the ids (PhysX's own order is unread).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TriggerReports {
    /// `NX_TRIGGER_ON_ENTER` (the report's status bit 1): a pair that did not overlap at the last step.
    pub entered: Vec<ShapePair>,
    /// `NX_TRIGGER_ON_STAY` (status bit 2): a pair that overlapped then and overlaps still.
    pub staying: Vec<ShapePair>,
    /// Linear velocities of moving placeable actors for entered `Own` shapes; absent pairs use [`Vec3::ZERO`].
    pub entered_velocities: HashMap<ShapePair, Vec3>,
}

/// The scene's trigger report (`CPhysicsTriggerReport`, `setUserTriggerReport` in `PhysicsScene`'s constructor
/// 0x0082DA80, delivered at the step's `FetchResults` 0x00822E20): the edges of every pair of a creature's controller
/// capsule and a placeable's shape. The host measures
/// the overlaps, each creature's report capsule ([`REPORT_CAPSULE_SCALE`]) against placeable shapes and their
/// box twins; this keeps the edges, a pair entered at the first step that finds it, stayed in at each step after while it
/// lasts, and entered again once left, and [`on_trigger`] acts on them. One report for both branches, so the two share
/// the capsule and the step.
///
/// Inferred, as before the report was one: an overlap test at each substep stands for the physics step's reports, and a
/// pair already overlapping at the first sample of an area is entered at that sample (what PhysX 2.8.1 reports for a
/// capsule made inside a shape is unread; its probe showed only that a capsule set down by `setGlobalPosition` reports
/// nothing and one moved by `moveGlobalPosition`, as the controller's is, does).
#[derive(Debug, Default)]
pub struct TriggerReport {
    inside: HashSet<ShapePair>,
    overlapping: HashSet<ShapePair>,
    swept: HashSet<ShapePair>,
    velocities: HashMap<ShapePair, Vec3>,
}

impl TriggerReport {
    /// Forget contacts when the collision scene or controlled area changes.
    pub fn reset(&mut self) {
        self.inside.clear();
        self.overlapping.clear();
        self.swept.clear();
        self.velocities.clear();
    }

    /// Observe one contact. A swept crossing ends outside the shape and cannot become a stay.
    pub fn contact(&mut self, pair: ShapePair, velocity: Vec3, at_end: bool) {
        if at_end {
            self.overlapping.insert(pair);
        } else {
            self.swept.insert(pair);
        }
        if velocity != Vec3::ZERO && matches!(pair.2, PlaceableShape::Own(_)) {
            self.velocities.insert(pair, velocity);
        }
    }

    /// One substep with endpoint overlaps alone.
    pub fn step(&mut self, overlapping: &HashSet<ShapePair>) -> TriggerReports {
        self.overlapping.extend(overlapping.iter().copied());
        self.finish_step()
    }

    /// Report each new pair once, including crossings missed by the endpoint sample.
    /// Only pairs present at the endpoint persist into the next physics substep.
    pub fn finish_step(&mut self) -> TriggerReports {
        let mut reports = TriggerReports::default();
        for &pair in &self.overlapping {
            if self.inside.contains(&pair) {
                reports.staying.push(pair);
            } else {
                reports.entered.push(pair);
            }
        }
        for &pair in &self.swept {
            if !self.inside.contains(&pair) && !self.overlapping.contains(&pair) {
                reports.entered.push(pair);
            }
        }
        if !self.velocities.is_empty() {
            for &pair in &reports.entered {
                if let Some(&velocity) = self.velocities.get(&pair) {
                    reports.entered_velocities.insert(pair, velocity);
                }
            }
            self.velocities.clear();
        }
        reports.entered.sort_unstable();
        reports.staying.sort_unstable();
        std::mem::swap(&mut self.inside, &mut self.overlapping);
        self.overlapping.clear();
        self.swept.clear();
        reports
    }
}

/// `CPhysicsTriggerReport::OnTrigger` (0x007E96B0) for one step's reports, the entered before the stayed:
/// - an original shape entered (the controller the trigger, 0x007E96B4, 0x007E96C3): its placeable's trap ([`controller_entered`]);
/// - an original shape stayed in: a still door's put-back of the creature ([`controller_stays`]);
/// - a twin entered (0x007E97CC to 0x007E97DA): the placeable's collision event, as `RaisePlaceableCollisionEvent`
///   (0x0074DAA0) lets it through ([`raise_placeable_collision_event`]);
/// - a twin stayed in, and any leave: nothing.
pub fn on_trigger(world: &mut World, tables: &dyn Data, reports: &TriggerReports) {
    for &(creature, placeable, shape) in &reports.entered {
        match shape {
            PlaceableShape::Own(_) => {
                let velocity = reports
                    .entered_velocities
                    .get(&(creature, placeable, shape))
                    .copied()
                    .unwrap_or(Vec3::ZERO);
                _ = controller_entered(world, creature, placeable, velocity);
            }
            PlaceableShape::Twin(_) => raise_placeable_collision_event(world, tables, placeable, creature),
        }
    }
    for &(creature, placeable, shape) in &reports.staying {
        if let PlaceableShape::Own(_) = shape {
            controller_stays(world, tables, creature, placeable);
        }
    }
}

/// The report's enter (`CPhysicsTriggerReport::OnTrigger` 0x007E96B0, status bit 1 at 0x007E96D0): where the other
/// shape's actor belongs to a placeable (`GetPlaceableById` 0x005D5B40 at 0x007E9703) and the capsule's controller has
/// a user (`GetControllerUser` 0x0081C490 at 0x007E9716), the placeable's trap is triggered
/// (`RaiseTrapTriggeredEvent` 0x0074F900 at 0x007E9735, [`raise_trap_triggered_event`]) with the creature its object 0.
/// Nothing else is asked: not the placeable's TrapFlag, not whether the event is enabled on it, not which creature it
/// is. `velocity` is the vector the report hands on (`TriggerEventObjImp` +0x20 of the placeable's side, the actor's
/// linear velocity as the report filled it: zero for a placeable that is not being moved); true where it was raised.
pub fn controller_entered(world: &mut World, creature: u32, placeable: u32, velocity: Vec3) -> bool {
    let is = |id: u32, kind: ObjectType| world.get(id).is_some_and(|o| o.kind == kind);
    if !is(placeable, ObjectType::Placeable) || !is(creature, ObjectType::Creature) {
        return false;
    }
    raise_trap_triggered_event(world, placeable, creature, velocity);
    true
}

/// Whether the report's stay acts for this placeable (0x007E979A, 0x007E97A7): its BaseType a door's (+0x638 is 1) and
/// its moving word clear (+0x6B0, [`crate::world::objects::placeable::Placeable::door_moving`]).
pub fn still_door(world: &World, data: &dyn Data, placeable: u32) -> bool {
    let Some(entity) = world.entity_of(placeable) else {
        return false;
    };
    let Ok(entity_ref) = world.ecs().get_entity(entity) else {
        return false;
    };
    if entity_ref
        .get::<Object>()
        .is_none_or(|p| p.kind != ObjectType::Placeable)
    {
        return false;
    }
    let placeable_data = entity_ref.get::<Placeable>();
    if placeable_data.is_some_and(Placeable::door_moving) {
        return false;
    }
    crate::world::objects::placeable::base_type_of(placeable_data, data, || {
        entity_ref.get::<ModelState>().map_or(0, |m| m.appearance)
    }) == Some(crate::world::objects::door::DOOR_BASE_TYPE)
}

/// The report's stay (0x007E96B0, status bit 2 at 0x007E9740): while a creature's capsule stays in a shape of a door
/// that is not moving ([`still_door`]), the creature's `OnPositionChanged(position, 1)` each report (slot 0x7C with
/// the creature's own place, +0x120, and the flag 1; 0x007E97BB to 0x007E97C4). For a creature that is
/// `CCCreature::OnPositionChanged` (0x006B5EF0): with a controller, not placed by hand, the flag takes the snap
/// whatever the distance (0x006B5F61): outside the loading mode `SnapToGround(false)` (0x006B1790,
/// [`crate::world::placement::snap_placement`]: the ground's height, and the nearest safe place where its capsule
/// overlaps something there), whose own SetPosition moves the creature and refreshes its regions; in the loading mode
/// only the controller is put at the creature's place, which is nothing here (one position is kept). True where the
/// snap ran.
pub fn controller_stays(world: &mut World, tables: &dyn Data, creature: u32, placeable: u32) -> bool {
    use crate::world::placement;
    if world.game_mode_controller().mode() == crate::gui::GameMode::Loading {
        return false;
    }
    let Some(entity) = world.entity_of(creature) else {
        return false;
    };
    let Ok(entity_ref) = world.ecs().get_entity(entity) else {
        return false;
    };
    if !entity_ref
        .get::<Object>()
        .is_some_and(|c| c.kind == ObjectType::Creature)
    {
        return false;
    }
    let Some(at) = entity_ref.get::<Place>().map(|c| c.position) else {
        return false;
    };
    if !still_door(world, tables, placeable)
        || !placement::should_snap_controller(world, tables, creature, at, at, true)
    {
        return false;
    }
    placement::put_with_snap(world, tables, creature, at);
    true
}

/// `CCPlaceable::RaisePlaceableCollisionEvent` (0x0074DAA0): raised for the controlled creature alone
/// (`GetControlledCreatureId`), only while the placeable's byte +0x6CD is clear and only while the creature's movement
/// controller's state is not 0 (walking, running, stopping, turning in place: creature +0xB20). The raise sets the byte,
/// which `CCPlaceable::AIUpdate` (0x0074D8C0) clears each unpaused frame, so a placeable raises once between two of its
/// updates though the controlled creature enters several of its twins. The event is queued as
/// `AIMaster::AddEventDeltaTime(0, 0, id, id, 10, ev)` (0x0064ACE0) does, to wait for the next drain: type 77 to the
/// placeable, its creator, the creature object 0, no ints and no vector.
pub fn raise_placeable_collision_event(world: &mut World, tables: &dyn Data, placeable: u32, creature: u32) {
    let controlled = crate::game::party::selection::controlled(world.party_state());
    if creature != controlled {
        return;
    }
    // 0x0074DAFD compares +0xB20 directly. IsMoving can still be true while the walk clip fades.
    let moving = tables
        .controller_motion(world, creature)
        .map_or_else(|| world.moving(creature), |state| state != Motion::Idle);
    if !moving {
        return;
    }
    let Some(p) = world.placeable_mut(placeable).filter(|p| !p.collision_event_raised) else {
        return;
    };
    p.collision_event_raised = true;
    world.add_event_now(placeable, placeable_collision::collision(placeable, creature));
}

/// `CCPlaceable::RaiseTrapTriggeredEvent` (0x0074F900): the trap's count taken off the walk grid first
/// (`UnstampTrapPatch` 0x0074E640 at 0x0074F925, [`World::count_trap_patch`]: the placeable's current patch at its
/// place and facing now; nothing where its area has no grid or its state no patch), its detected flag left as it is;
/// then EVENT_TYPE_TRAP_TRIGGERED queued as `AIMaster::AddEventDeltaTime(0, 0, id, id, 10, ev)` (0x0064ACE0 at
/// 0x0074F9B0) does, to wait for the next drain, with no gate on the event: to the placeable, its creator
/// (0x0074F96E), `object` its object 0 (`SetObject(0)` 0x00A5B950 at 0x0074F97A) and the velocity its vector 0
/// (`SetVector(0)` 0x00A5A9B0 at 0x0074F988), no ints. [`trap_triggered::triggered`] fills those slots.
pub fn raise_trap_triggered_event(world: &mut World, placeable: u32, object: u32, velocity: Vec3) {
    world.count_trap_patch(placeable, crate::world::objects::walk_patch::PatchWrite::Lift);
    world.add_event_now(placeable, trap_triggered::triggered(placeable, object, velocity));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trigger_report_step_tracks_enter_stay_leave_and_reenter_in_sorted_order() {
        let mut report = TriggerReport::default();
        let a: ShapePair = (2, 10, PlaceableShape::Own(0));
        let b: ShapePair = (1, 10, PlaceableShape::Twin(0));
        let c: ShapePair = (3, 12, PlaceableShape::Own(1));

        // Empty step on empty report.
        assert_eq!(report.step(&HashSet::new()), TriggerReports::default());

        // First non-empty step enters all in sorted order.
        let r1 = report.step(&HashSet::from([a, b]));
        assert_eq!(r1.entered, vec![b, a]);
        assert!(r1.staying.is_empty());

        // Steady-state step: all staying, none entered.
        let r2 = report.step(&HashSet::from([a, b]));
        assert!(r2.entered.is_empty());
        assert_eq!(r2.staying, vec![b, a]);

        // Partial leave + new enter.
        let r3 = report.step(&HashSet::from([a, c]));
        assert_eq!(r3.entered, vec![c]);
        assert_eq!(r3.staying, vec![a]);

        // Leave all, then re-enter.
        let r4 = report.step(&HashSet::new());
        assert_eq!(r4, TriggerReports::default());
        let r5 = report.step(&HashSet::from([b]));
        assert_eq!(r5.entered, vec![b]);
        assert!(r5.staying.is_empty());
    }

    #[test]
    fn swept_contacts_enter_once_and_only_endpoint_overlaps_persist() {
        let mut report = TriggerReport::default();
        let crossing = (1, 2, PlaceableShape::Own(0));
        let ending_inside = (1, 2, PlaceableShape::Own(1));
        report.contact(crossing, Vec3::X, false);
        report.contact(ending_inside, Vec3::Y, false);
        report.contact(ending_inside, Vec3::Y, true);
        let first = report.finish_step();
        assert_eq!(first.entered, [crossing, ending_inside]);
        assert_eq!(first.entered_velocities[&crossing], Vec3::X);
        report.contact(ending_inside, Vec3::X, true);
        let second = report.finish_step();
        assert_eq!(second.staying, [ending_inside]);
        assert!(second.entered.is_empty() && second.entered_velocities.is_empty());
        report.contact(ending_inside, Vec3::X, false);
        report.contact(crossing, Vec3::ZERO, false);
        let last = report.finish_step();
        assert_eq!(last.entered, [crossing]);
        assert!(last.staying.is_empty() && last.entered_velocities.is_empty());
    }

    #[test]
    fn collision_uses_the_controller_state_even_when_animation_motion_disagrees() {
        struct Host(Motion);
        impl Data for Host {
            fn controller_motion(&self, _: &World, _: u32) -> Option<Motion> {
                Some(self.0)
            }
        }
        let mut world = World::default();
        let hero = world.hero();
        crate::game::party::selection::set_selection(&mut world, hero, false);
        let door = world.add(ObjectType::Placeable, "door", "", 0, Vec3::ZERO);
        world.set_moving(hero, true);
        raise_placeable_collision_event(&mut world, &Host(Motion::Idle), door, hero);
        assert!(world.take_last_queued(door, PLACEABLE_COLLISION).is_none());
        world.set_moving(hero, false);
        raise_placeable_collision_event(&mut world, &Host(Motion::Turning), door, hero);
        assert!(world.take_last_queued(door, PLACEABLE_COLLISION).is_some());
    }

    /// RaisePlaceableCollisionEvent (0x0074DAA0) suppresses repeats for every
    /// placeable in one step, even when the controller overlaps many twins.
    #[test]
    fn entering_many_pairs_of_twins_queues_one_collision_per_placeable() {
        let mut w = World::default();
        let hero = w.hero();
        crate::game::party::selection::set_selection(&mut w, hero, false);
        w.set_moving(hero, true);
        let mut reports = TriggerReports::default();
        let mut places = Vec::new();
        for _ in 0..12 {
            let p = w.add(ObjectType::Placeable, "p", "", 0, Vec3::ZERO);
            places.push(p);
            reports.entered.push((hero, p, PlaceableShape::Twin(0)));
        }
        for &p in &places {
            reports.entered.push((hero, p, PlaceableShape::Twin(1)));
        }
        on_trigger(&mut w, &crate::game::NO_TABLES, &reports);
        let mut collisions = Vec::new();
        while let Some((to, q)) = w.next_due_to() {
            if q.event.kind == 77 {
                collisions.push(to);
            }
        }
        assert_eq!(collisions, places);
    }
}
