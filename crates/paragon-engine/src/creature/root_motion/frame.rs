use super::placement::{CapsuleBodies, Placement, Sweep, read_capsules, turn_walker};
use super::sync::{SyncRootMotionOut, apply_sync, sync_running};
use crate::scripting::install_data::{InstallData, as_data};
use crate::vector::ToGlam;
use crate::world::level::hero::Walker;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::ai::movement::controller_ms;
use paragon_core::ai::movement::root_motion::Pose;
use paragon_core::animation::sync_align::{SyncAlign, SyncRequest};
use paragon_core::game::combat::CreatureData;
use paragon_core::math::Vec3 as CoreVec3;
use paragon_core::world::resources::SyncRequests;
use paragon_core::world::state::{
    object::place::Place,
    object_table::{ObjectId, Objects},
    timer::WorldClock,
};

/// The root motion's frame in `Update`: the movement controller runs before it (its stop or turn begun or cut, its
/// facing change written), and the creature's place and facing are final after it. The body tilt (`UpdateBodyTilt`
/// 0x006A7AE0, after the movement in `RefreshIsInParty` 0x006BD4D0) runs after it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct RootMotionSet;

pub struct RootMotionPlugin;

impl Plugin for RootMotionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SyncRootMotionOut>()
            .init_resource::<SteppedRecords>()
            .init_resource::<CapsuleBodies>();
        // `UpdateMovement`'s (slot 0x110 of the client pass), so in the client pass as the controller is.
        // Then the drawings follow the places the movement and the root motion left (`draw_places`), before the client
        // pass's readers of a drawing after them: the tilt, the look-at and the movement sounds.
        app.add_systems(
            crate::scripting::world_pass::ClientPass,
            (
                (step_records, read_capsules, apply, apply_sync)
                    .chain()
                    .run_if(resource_exists::<SyncRequests>),
                crate::scripting::performer::places::draw_places.after(apply_sync),
            )
                .in_set(RootMotionSet),
        );
    }
}

/// The records stepped with component access, ready for placement through the capsule controller.
#[derive(Resource, Default)]
pub(super) struct SteppedRecords {
    pub(super) creatures: Vec<(Creature, Pose, CoreVec3)>,
}

/// Step each record using its creature's gated time. Requests are consumed even on a throttled frame, while a world
/// whose clocks are stopped (the app's byte +0x100, which `ClientAIMaster::Update` 0x0064A2D0 tests at 0x0064A2FC before
/// any object's slot 0x160: the game's pause or a cut's hold) keeps both the requests and the records for the next
/// update.
pub(super) fn step_records(
    frame: Placed,
    clock: Option<Res<WorldClock>>,
    mut sync_requests: ResMut<SyncRequests>,
    mut records: Query<&mut CreatureData>,
    mut stepped_records: ResMut<SteppedRecords>,
    objects: Res<Objects>,
) {
    if !stepped_records.creatures.is_empty() {
        stepped_records.creatures.clear();
    }
    let Some(time) = frame.time else { return };
    if clock.as_ref().is_none_or(|clock| clock.world_clocks_stopped()) {
        return;
    }
    // The engine's own pair stops, applied to the persistent record in issue order.
    for request in sync_requests.0.drain(..) {
        let id = match request {
            SyncRequest::ClearRootMotionFlags(id) | SyncRequest::RebaseRootMotion(id) => id,
        };
        let Some(entity) = objects.entity(id) else { continue };
        let Ok(mut creature) = records.get_mut(entity) else {
            continue;
        };
        match request {
            SyncRequest::ClearRootMotionFlags(_) => creature.root_motion.clear_flags(),
            SyncRequest::RebaseRootMotion(_) => {
                if let Ok(place) = frame.places.get(entity) {
                    creature.root_motion.rebase(place.position);
                }
            }
        }
    }
    for (entity, drawn, draws, gate) in &frame.creatures {
        let Ok(mut c) = records.get_mut(draws.0) else { continue };
        if !c.root_motion.runs() {
            continue;
        }
        let Ok(place) = frame.places.get(draws.0) else { continue };
        let Ok(id) = frame.ids.get(draws.0) else { continue };
        let Some(creature) = Creature::snapshot(
            (entity, drawn, draws, gate),
            place,
            *id,
            frame.walkers.get(entity).ok(),
            time.delta_secs(),
        ) else {
            continue;
        };
        // `ApplyRootMotion` (0x006A3150) steps by the dt its caller `CCCreature::UpdateMovement` (0x006BB890, slot
        // 0x110 of `RefreshIsInParty` 0x006BD4D0) was given: the creature's own, after `ThrottleUpdate` (0x006A5200). A
        // throttled frame returns before the movement (0x006BD4D0 dispatches the clip events and ends), so the root
        // motion does not step.
        //
        // `ApplyRootMotion` (0x006A3150) gives `RootMotion::Update` (0x00A65ED0) `ftol(dt x 1000)` whole milliseconds,
        // which it takes `ftol(ms x rate x the pause factor)` of: a step under 1 does nothing at all, and the time
        // (+0x3C) is an integer. Its last frame is applied before it ends (the time held at `GetLengthMs` 0x00A38ED0),
        // so the clip's whole travel is made. A lunge holds no clip (0x00A65ED0 runs on +0x6A with +0x40 null, its time
        // never held): it ends with its flags, at its command's end.
        let record = &mut c.root_motion;
        if let Some(pose) = record.update(controller_ms(creature.dt)) {
            // MoveTo measures this step from the record's own place (+0).
            stepped_records.creatures.push((creature, pose, record.origin()));
        }
    }
    if stepped_records.creatures.len() > 1 {
        // Deterministic sequential collision order independent of ECS archetype layout.
        stepped_records
            .creatures
            .sort_unstable_by_key(|(c, ..)| (c.object, c.entity));
    }
}

/// Apply each clip's pose in object order so later capsules see earlier writes to Place.
pub(super) fn apply(
    stepped: Res<SteppedRecords>,
    mut frame: Placement,
    mut walkers: Query<&mut Walker>,
    aligns: Query<&SyncAlign>,
    mut output: ResMut<SyncRootMotionOut>,
    mut sweep: Local<Sweep>,
) {
    if stepped.creatures.is_empty() {
        return;
    }
    let install = frame.install.take();
    let data = InstallData::of(install.as_deref().map(|i| i.0.as_ref()));
    let tables = as_data(data.as_ref()).unwrap_or(&paragon_core::game::NoTables);
    for &(ref c, pose, origin) in &stepped.creatures {
        if aligns.get(c.held).is_ok_and(sync_running) {
            output.0.insert(c.object, (pose, origin));
            continue;
        }
        let mut walker = walkers.get_mut(c.entity).ok();
        let orientation = paragon_core::ai::movement::root_motion::applied_orientation(
            pose.orientation
                .or(c.facing)
                .unwrap_or_else(|| crate::vector::orientation_of(c.at.rotation)),
        );
        let Some(goal) = pose.place.map(ToGlam::glam) else {
            turn_walker(walker.as_mut(), orientation);
            frame.write(c.held, None, orientation);
            continue;
        };
        frame.place_motion(c, walker, tables, &mut sweep, origin, goal, orientation);
    }
}

type Drawing<'a> = (
    Entity,
    &'a Transform,
    &'a crate::scripting::Draws,
    Option<&'a crate::creature::update_gate::UpdateGate>,
);

pub(super) type Drawings<'w, 's> = Query<'w, 's, Drawing<'static>, Without<crate::conversation::cutscene::Acting>>;

/// What the root motion reads before stepping records.
#[derive(SystemParam)]
pub(super) struct Placed<'w, 's> {
    time: Option<Res<'w, Time>>,
    creatures: Drawings<'w, 's>,
    ids: Query<'w, 's, &'static ObjectId>,
    walkers: Query<'w, 's, &'static Walker>,
    places: Query<'w, 's, &'static Place>,
}

pub(super) struct Creature {
    pub(super) entity: Entity,
    pub(super) held: Entity,
    pub(super) object: u32,
    pub(super) at: Transform,
    pub(super) facing: Option<CoreVec3>,
    pub(super) dt: f32,
}

impl Creature {
    pub(super) fn snapshot(
        (entity, drawn, draws, gate): Drawing<'_>,
        place: &Place,
        id: ObjectId,
        walker: Option<&Walker>,
        frame_dt: f32,
    ) -> Option<Self> {
        let dt = crate::creature::update_gate::UpdateGate::dt(gate, frame_dt)?;
        Some(Self {
            entity,
            held: draws.0,
            object: id.0,
            at: drawn
                .with_translation(place.position.glam())
                .with_rotation(crate::vector::yaw_rotation(place.orientation)),
            facing: walker.map(|w| w.orientation),
            dt,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::moving_creature;
    use super::{SteppedRecords, step_records};
    use bevy::ecs::system::RunSystemOnce;
    use paragon_core::world::state::timer::WorldClock;

    /// The root motion is the client pass's (`CCCreature::UpdateMovement` 0x006BB890, slot 0x160 of
    /// `ClientAIMaster::Update` 0x0064A2D0), which the stopped byte (app +0x100, the test at 0x0064A2FC) holds: no
    /// record steps while the pause stops the clocks, and one steps once a cut's leave has let them go
    /// (`GameModeCutscene::Leave` 0x00692450 at 0x006925F5) with the pause flag still set.
    #[test]
    fn the_records_step_by_the_stopped_byte_and_not_by_the_pause_flag() {
        let (mut world, _, _) = moving_creature();
        assert!(paragon_core::world::World::from_ecs_mut(&mut world).set_paused(true, false));
        world.run_system_once(step_records).unwrap();
        assert!(
            world.resource::<SteppedRecords>().creatures.is_empty(),
            "paused: the stopped clocks hold the record"
        );

        // A cut entered and left under the pause: its leave starts the clocks, the pause flag standing.
        let mut clock = world.resource_mut::<WorldClock>();
        clock.set_held(true);
        clock.set_held(false);
        assert!(clock.paused() && !clock.world_clocks_stopped());
        world.run_system_once(step_records).unwrap();
        assert_eq!(
            world.resource::<SteppedRecords>().creatures.len(),
            1,
            "the clocks run under the pause flag: the record steps"
        );
    }
}
