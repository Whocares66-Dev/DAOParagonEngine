//! Traps and placeable collisions: the two events a placeable
//! raises of its own, EVENT_TYPE_TRAP_TRIGGERED (16) by a use and EVENT_TYPE_PLACEABLE_COLLISION (77) by a creature
//! walking into its trigger boxes.
//!
//! The physics report (`CPhysicsTriggerReport::OnTrigger` 0x007E96B0, called by `PhysicsTriggerReport::onTrigger`
//! 0x00838EB0 with the trigger shape's groups mask, the other shape's and the status: enter 1, stay 2, leave 4,
//! `FromNxTriggerFlags`) has two halves, and the exe's shapes reach both:
//! - **The placeable's twin as the trigger, a controller the other** (masks 0x04 and 0x10, on enter; the tests at
//!   0x007E97CC to 0x007E97DA): event 77 ([`raise_placeable_collision`]). The twins are in shape group 3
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

use crate::math::Vec3;
use crate::scripting::event_types::{placeable_collision, trap_triggered};
use crate::scripting::events::gated;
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
    if !world.placeable(target).is_some_and(|h| h.trap.flag == 1)
        || !world.get(user).is_some_and(|u| u.kind == ObjectType::Creature)
    {
        return false;
    }
    if !gated(world, target, TRAP_TRIGGERED) {
        let e = trap_triggered::on_use(user, target);
        // `AIMaster::AddEventDeltaTime(0, 0, user, target, 10)`: delivered by the AI master's update only.
        world.add_event_now(e.target, e);
    }
    true
}

/// The share of a controller's radius and height its kinematic actor's capsule has, the capsule PhysX's trigger
/// reports are made for (NxCharacter 2.8.1, `CapsuleController`'s constructor: `capsuleDesc.radius = radius * 0.8f`,
/// `capsuleDesc.height = height * 0.8f`; `setRadius` and `setHeight` keep the share).
pub const REPORT_CAPSULE_SCALE: f32 = 0.8;

/// Which shape of a placeable a creature's report capsule overlaps, the box numbered among the placeable's boxes: the
/// box itself (the controller the trigger shape, the report's first branch) or its trigger twin (the twin the trigger
/// shape, the second branch). The two are shapes of their own to PhysX, reported apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PlaceableShape {
    /// A box of the placeable's own (group 8), which the controller's capsule, a trigger shape, overlaps.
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
/// the overlaps, each creature's report capsule ([`REPORT_CAPSULE_SCALE`]) against each placeable's boxes and their
/// twins; this keeps the edges, a pair entered at the first step that finds it, stayed in at each step after while it
/// lasts, and entered again once left, and [`on_trigger`] acts on them. One report for both branches, so the two share
/// the capsule and the step.
///
/// Inferred, as before the report was one: an overlap test at each substep stands for the physics step's reports, and a
/// pair already overlapping at the first sample of an area is entered at that sample (what PhysX 2.8.1 reports for a
/// capsule made inside a shape is unread; its probe showed only that a capsule set down by `setGlobalPosition` reports
/// nothing and one moved by `moveGlobalPosition`, as the controller's is, does).
#[derive(Debug, Default)]
pub struct TriggerReport {
    /// The pairs overlapping at the last step.
    inside: HashSet<ShapePair>,
}

impl TriggerReport {
    /// One substep of the scene ([`crate::physics::physics_scene::SceneClock`]): `overlapping` is every pair whose
    /// shapes overlap now. A frame on which the scene takes no substep (a pause among them) samples nothing and keeps
    /// what was inside: the host asks only on a substep.
    pub fn step(&mut self, overlapping: &HashSet<ShapePair>) -> TriggerReports {
        if overlapping.is_empty() {
            self.inside.clear();
            return TriggerReports::default();
        }
        if self.inside.is_empty() {
            let mut entered: Vec<ShapePair> = overlapping.iter().copied().collect();
            if entered.len() > 1 {
                entered.sort_unstable();
            }
            self.inside.clone_from(overlapping);
            return TriggerReports {
                entered,
                staying: Vec::new(),
                entered_velocities: HashMap::new(),
            };
        }
        let mut reports = TriggerReports::default();
        for &pair in overlapping {
            if self.inside.contains(&pair) {
                reports.staying.push(pair);
            } else {
                reports.entered.push(pair);
            }
        }
        if reports.entered.len() > 1 {
            reports.entered.sort_unstable();
        }
        if reports.staying.len() > 1 {
            reports.staying.sort_unstable();
        }
        if self.inside.len() != reports.staying.len() {
            self.inside.retain(|pair| overlapping.contains(pair));
        }
        if !reports.entered.is_empty() {
            self.inside.extend(reports.entered.iter().copied());
        }
        reports
    }
}

/// Inline buffer for placeables that raised a collision event during a single step, avoiding heap allocations for the
/// typical case of a few overlapped placeables per substep.
#[derive(Default)]
struct RaisedPlaceables {
    inline: [u32; 8],
    inline_len: usize,
    overflow: Vec<u32>,
}

impl RaisedPlaceables {
    fn contains(&self, id: u32) -> bool {
        self.inline[..self.inline_len].contains(&id) || self.overflow.contains(&id)
    }

    fn push(&mut self, id: u32) {
        if self.inline_len < self.inline.len() {
            self.inline[self.inline_len] = id;
            self.inline_len += 1;
        } else {
            self.overflow.push(id);
        }
    }
}

/// `CPhysicsTriggerReport::OnTrigger` (0x007E96B0) for one step's reports, the entered before the stayed:
/// - a box entered (the controller the trigger, 0x007E96B4, 0x007E96C3): its placeable's trap ([`controller_entered`]);
/// - a box stayed in: a still door's put-back of the creature ([`controller_stays`]);
/// - a twin entered (0x007E97CC to 0x007E97DA): the placeable's collision event, as `RaisePlaceableCollisionEvent`
///   (0x0074DAA0) lets it through ([`raise_placeable_collision`]);
/// - a twin stayed in, and any leave: nothing.
pub fn on_trigger(world: &mut World, tables: &dyn Data, reports: &TriggerReports) {
    let mut raised = RaisedPlaceables::default();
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
            PlaceableShape::Twin(_) => raise_placeable_collision(world, placeable, creature, &mut raised),
        }
    }
    for &(creature, placeable, shape) in &reports.staying {
        if let PlaceableShape::Own(_) = shape {
            controller_stays(world, tables, creature, placeable);
        }
    }
}

/// `CCPlaceable::RaisePlaceableCollisionEvent` (0x0074DAA0): the event is raised for the controlled creature alone
/// (`GetControlledCreatureId`), only while the placeable's repeat byte (+0x6CD) is clear and only while the creature's
/// movement controller's state is not 0 (walking, running, stopping, turning in place: creature +0xB20); the raise sets
/// the byte ([`raise_placeable_collision_event`]). `CCPlaceable::AIUpdate` (0x0074D8C0) clears the byte each unpaused
/// frame (`ClientAIMaster::Update` 0x0064A2D0), so within one step's reports a placeable raises once though two of its
/// twins are entered together: `raised` holds the placeables whose byte this step set.
fn raise_placeable_collision(world: &mut World, placeable: u32, creature: u32, raised: &mut RaisedPlaceables) {
    let controlled = crate::game::party::selection::controlled(world.party_state());
    if creature != controlled || raised.contains(placeable) || !world.moving(creature) {
        return;
    }
    raised.push(placeable);
    raise_placeable_collision_event(world, placeable, creature);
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
    let byte = placeable_data.and_then(|h| h.base_type).unwrap_or_else(|| {
        let appearance = entity_ref.get::<ModelState>().map_or(0, |m| m.appearance);
        crate::tables::placeable_types::base_type(data, appearance)
    });
    (byte & 0xFF) == crate::world::objects::door::DOOR_BASE_TYPE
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
    if !still_door(world, tables, placeable) || !placement::on_position_changed(world, tables, creature, at, at, true) {
        return false;
    }
    let landed = placement::snap_placement(world, tables, creature, at);
    if landed != at {
        if let Some(mut c) = world.ecs_mut().get_mut::<Place>(entity) {
            c.position = landed;
        }
        world.after_set_location(creature); // kept for the host to move what shows it
        crate::game::combat::aoe::position_set(world, creature, at);
    }
    true
}

/// `RaisePlaceableCollisionEvent` (0x0074DAA0): the event, queued as `AIMaster::AddEventDeltaTime(0, 0, id, id, 10,
/// ev)` (0x0064ACE0) does, to wait for the next drain: type 77, the placeable its creator and target, the creature
/// object 0, no ints and no vector.
pub fn raise_placeable_collision_event(world: &mut World, placeable: u32, creature: u32) {
    let e = placeable_collision::collision(placeable, creature);
    world.add_event_now(e.target, e);
}

/// `CCPlaceable::RaiseTrapTriggeredEvent` (0x0074F900): the trap's count taken off the walk grid first
/// (`UnstampTrapPatch` 0x0074E640 at 0x0074F925, [`World::count_trap_patch`]: the placeable's current patch at its
/// place and facing now; nothing where its area has no grid or its state no patch), its detected flag left as it is;
/// then EVENT_TYPE_TRAP_TRIGGERED queued as `AIMaster::AddEventDeltaTime(0, 0, id, id, 10, ev)` (0x0064ACE0 at
/// 0x0074F9B0) does, to wait for the next drain, with no gate on the event: the placeable its creator and target
/// (0x0074F96E), `object` its object 0 (`SetObject(0)` 0x00A5B950 at 0x0074F97A) and `position` its vector 0
/// (`SetVector(0)` 0x00A5A9B0 at 0x0074F988), no ints.
pub fn raise_trap_triggered_event(world: &mut World, placeable: u32, object: u32, position: Vec3) {
    world.count_trap_patch(placeable, crate::world::objects::walk_patch::PatchWrite::Lift);
    let e = trap_triggered::triggered(placeable, object, position);
    world.add_event_now(e.target, e);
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
    fn raised_placeables_handles_inline_and_overflow_entries() {
        let mut raised = RaisedPlaceables::default();
        for id in 0..12 {
            assert!(!raised.contains(id));
            raised.push(id);
            assert!(raised.contains(id));
        }
        assert!(!raised.contains(99));
    }
}
