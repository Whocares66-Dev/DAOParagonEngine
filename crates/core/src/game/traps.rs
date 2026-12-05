//! Traps and placeable collisions: the two events a placeable
//! raises of its own, EVENT_TYPE_TRAP_TRIGGERED (16) by a use and EVENT_TYPE_PLACEABLE_COLLISION (77) by a creature
//! walking into its trigger boxes.
//!
//! The physics report (`CPhysicsTriggerReport::OnTrigger` 0x007E96B0, called by `PhysicsTriggerReport::onTrigger`
//! 0x00838EB0 with the trigger shape's groups mask, the other shape's and the status: enter 1, stay 2, leave 4,
//! `FromNxTriggerFlags`) has two halves, and the exe's shapes reach both:
//! - **The placeable's twin as the trigger, a controller the other** (masks 0x04 and 0x10, on enter; the tests at
//!   0x007E97CC to 0x007E97DA): event 77, [`PlaceableCollisions`]. The twins are in shape group 3
//!   (`PhysicsActor::CreateTriggerShapes` 0x00820120).
//! - **A controller as the trigger, a placeable's shape the other** (masks 0x10 and 0x04; 0x007E96B4, 0x007E96C3): on
//!   enter event 16 ([`controller_entered`]), on stay a still door's put-back of the creature ([`controller_stays`]),
//!   on leave nothing. [`ControllerTriggers`] keeps the enter and stay edges.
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

use std::collections::HashSet;

use crate::math::Vec3;
use crate::scripting::events::{EventData, Queued, gated};
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// script.ldf's `EVENT_TYPE_TRAP_TRIGGERED`.
pub const TRAP_TRIGGERED: i32 = 16;
/// script.ldf's `EVENT_TYPE_PLACEABLE_COLLISION`.
pub const PLACEABLE_COLLISION: i32 = 77;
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
    let trapped = world
        .get(target)
        .is_some_and(|p| p.placeable.as_ref().map(|h| h.trap.flag).as_ref() == Some(&1));
    let creature = world.get(user).is_some_and(|u| u.kind == ObjectType::Creature);
    if !trapped || !creature {
        return false;
    }
    if !gated(world, target, TRAP_TRIGGERED) {
        let mut e = EventData::new(TRAP_TRIGGERED);
        e.target = target;
        e.creator = user;
        // `AIMaster::AddEventDeltaTime(0, 0, user, target, 10)`: delivered by the AI master's update only.
        let at = world.world_ms();
        world.queue_delayed(Queued {
            at,
            event: e,
            script: None,
        });
    }
    true
}

/// The share of a controller's radius and height its kinematic actor's capsule has, the capsule PhysX's trigger
/// reports are made for (NxCharacter 2.8.1, `CapsuleController`'s constructor: `capsuleDesc.radius = radius * 0.8f`,
/// `capsuleDesc.height = height * 0.8f`; `setRadius` and `setHeight` keep the share).
pub const REPORT_CAPSULE_SCALE: f32 = 0.8;

/// What one sample of the controllers' overlaps reports ([`ControllerTriggers::step`]): (creature, placeable) for each
/// shape entered and each shape stayed in, as PhysX reports a pair of shapes once a step.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TriggerReports {
    /// `NX_TRIGGER_ON_ENTER` (the report's status bit 1): a shape the capsule did not overlap at the last sample.
    pub entered: Vec<(u32, u32)>,
    /// `NX_TRIGGER_ON_STAY` (status bit 2): a shape it overlapped then and overlaps still.
    pub staying: Vec<(u32, u32)>,
}

/// The enter and stay edges of the creatures' controller capsules against the placeables' own shapes, the first branch
/// of `CPhysicsTriggerReport::OnTrigger` (0x007E96B0: the trigger shape's mask has 0x10, the other's 0x04). The host
/// measures the overlaps (each creature's report capsule, [`REPORT_CAPSULE_SCALE`], against each placeable shape whose
/// own groups mask has [`PLACEABLE_MASK`]); this keeps the report's edges: a pair of shapes is entered at the first
/// sample that finds it, stayed in at each sample after while it lasts, and can be entered again once left. Every
/// creature counts, moving or not, controlled or not: the branch tests nothing of the creature but that its
/// controller has a user (0x007E9716, 0x007E9766).
///
/// Inferred, as [`PlaceableCollisions`]' reports are: a per-frame overlap test stands for the physics step's reports,
/// and a pair already overlapping at the first sample of an area is entered at that sample (what PhysX 2.8.1 reports
/// for a capsule made inside a shape is unread; its probe showed only that a capsule set down by `setGlobalPosition`
/// reports nothing and one moved by `moveGlobalPosition`, as the controller's is, does).
#[derive(Debug, Default)]
pub struct ControllerTriggers {
    /// The (creature, placeable, shape) triples overlapping at the last sample.
    inside: HashSet<(u32, u32, u32)>,
}

impl ControllerTriggers {
    /// One frame's sample: `overlapping` is every (creature, placeable, shape) whose shapes overlap now. Paused,
    /// nothing is sampled (the physics does not step) and what was inside is kept. The reports are in the order of
    /// the ids, a pair of one creature and one placeable once for each of the placeable's shapes.
    pub fn step(&mut self, paused: bool, overlapping: &HashSet<(u32, u32, u32)>) -> TriggerReports {
        if paused {
            return TriggerReports::default();
        }
        let mut now: Vec<(u32, u32, u32)> = overlapping.iter().copied().collect();
        now.sort_unstable();
        let mut reports = TriggerReports::default();
        for triple in now {
            let pair = (triple.0, triple.1);
            if self.inside.contains(&triple) {
                reports.staying.push(pair);
            } else {
                reports.entered.push(pair);
            }
        }
        self.inside.clone_from(overlapping);
        reports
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
pub fn still_door(world: &World, data: Option<&dyn Data>, placeable: u32) -> bool {
    crate::world::objects::placeable::base_type_is_door(world, data, placeable)
        && !world
            .get(placeable)
            .and_then(|p| p.placeable.as_ref())
            .is_some_and(crate::world::objects::placeable::Placeable::door_moving)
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
    let Some(at) = world
        .get(creature)
        .filter(|c| c.kind == ObjectType::Creature)
        .and(world.place(creature))
        .map(|c| c.position)
    else {
        return false;
    };
    if !still_door(world, Some(tables), placeable)
        || !placement::on_position_changed(world, tables, creature, at, at, true)
        || world.game_mode_controller.mode() == crate::gui::GameMode::Loading
    {
        return false;
    }
    let landed = placement::snap_placement(world, tables, creature, at);
    if landed != at {
        if let Some(c) = world.place_mut(creature) {
            c.position = landed;
        }
        world.after_set_location(creature); // kept for the host to move what shows it
        crate::game::combat::aoe::position_set(world, creature, at);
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
    e.data.set_objects(vec![creature]);
    let at = world.world_ms();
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
    e.data.set_objects(vec![object]);
    // An event's vector is a location's position alone (`SetEventLocation` 0x006585F0 keeps no area or facing).
    e.data.set_vectors(vec![position]);
    let at = world.world_ms();
    world.queue_delayed(Queued {
        at,
        event: e,
        script: None,
    });
}
