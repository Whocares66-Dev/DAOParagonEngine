use super::placement::{CapsuleBodies, Move, Placement, Sweep, read_capsules, turn_walker};
use super::sync::{SyncRootMotionOut, apply_sync, sync_running};
use crate::movement::ground::Ground;
use crate::scripting::install_data::{InstallData, as_data};
use crate::vector::{ToCore, ToGlam};
use crate::world::level::hero::Walker;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::ai::movement::controller_ms;
use paragon_core::ai::movement::root_motion::Pose;
use paragon_core::animation::sync_align::{SyncAlign, SyncRequest};
use paragon_core::game::combat::CreatureData;
use paragon_core::math::Vec3 as CoreVec3;
use paragon_core::world::resources::SyncRequests;
use paragon_core::world::state::{object::place::Place, object_table::ObjectId, timer::WorldClock};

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
    pub(super) creatures: Vec<(Creature, Option<(f32, Pose, CoreVec3)>)>,
    has_pose: bool,
}

impl SteppedRecords {
    pub(super) fn has_pose(&self) -> bool {
        self.has_pose
    }

    fn clear(&mut self) {
        self.creatures.clear();
        self.has_pose = false;
    }
}

/// Step each record using its creature's gated time. Requests are consumed even on a throttled frame, while a held
/// world keeps both the requests and the records for the next update.
pub(super) fn step_records(
    frame: Placed,
    clock: Option<Res<WorldClock>>,
    mut sync_requests: ResMut<SyncRequests>,
    mut records: Query<&mut CreatureData>,
    mut stepped_records: ResMut<SteppedRecords>,
    mut requests: Local<Vec<SyncRequest>>,
) {
    let Some(time) = frame.time else {
        if !stepped_records.creatures.is_empty() || stepped_records.has_pose {
            stepped_records.clear();
        }
        return;
    };
    if clock.as_ref().is_none_or(|clock| clock.world_held()) {
        if !stepped_records.creatures.is_empty() || stepped_records.has_pose {
            stepped_records.clear();
        }
        return;
    }
    // SyncAlign::SetRate requests flags, rebasing or a reset before RootMotion::Update.
    if !sync_requests.0.is_empty() {
        std::mem::swap(&mut *requests, &mut sync_requests.0);
    }
    if !stepped_records.creatures.is_empty() || stepped_records.has_pose {
        stepped_records.clear();
    }
    let mut has_pose = false;
    for (entity, drawn, draws, gate) in &frame.creatures {
        let Ok(place) = frame.places.get(draws.0) else { continue };
        let Ok(id) = frame.ids.get(draws.0) else { continue };
        let creature = Creature::snapshot(
            (entity, drawn, draws, gate),
            place,
            *id,
            frame.walkers.get(entity).ok(),
            time.delta_secs(),
        );
        let object = creature.object;
        let transform = creature.at;
        let dt = creature.dt;
        let held = creature.held;
        let has_request = !requests.is_empty()
            && requests.iter().any(|request| {
                matches!(
                    request,
                    SyncRequest::ClearRootMotionFlags(id)
                        | SyncRequest::RebaseRootMotion(id)
                        | SyncRequest::ResetRootMotion(id)
                        if *id == object
                )
            });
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
        let stepped = records.get_mut(held).ok().and_then(|mut c| {
            if !has_request && (!c.root_motion.runs() || dt.is_none()) {
                return None;
            }
            let record = &mut c.root_motion;
            if has_request {
                for request in &*requests {
                    match request {
                        SyncRequest::ClearRootMotionFlags(id) if *id == object => record.clear_flags(),
                        SyncRequest::RebaseRootMotion(id) if *id == object => {
                            record.rebase(transform.translation.core());
                        }
                        SyncRequest::ResetRootMotion(id) if *id == object => record.reset(),
                        _ => {}
                    }
                }
            }
            if !record.runs() {
                return None;
            }
            let dt = dt?;
            let pose = record.update(controller_ms(dt))?;
            // The root motion's own place (+0), which `MoveTo` (0x006BBB70) measures a walker's step from.
            Some((dt, pose, record.origin()))
        });
        has_pose |= stepped.is_some();
        stepped_records.creatures.push((creature, stepped));
    }
    if has_pose {
        // Deterministic sequential collision order independent of ECS archetype layout.
        stepped_records
            .creatures
            .sort_unstable_by_key(|(c, _)| (c.object, c.entity));
        stepped_records.has_pose = true;
    }
    requests.clear();
}

/// Apply each clip's pose in drawing order so a later capsule meets the positions left by earlier steps.
pub(super) fn apply(
    stepped: Res<SteppedRecords>,
    mut frame: Placement,
    mut walkers: Query<&mut Walker>,
    aligns: Query<&SyncAlign>,
    mut output: ResMut<SyncRootMotionOut>,
    mut sweep: Local<Sweep>,
) {
    if !stepped.has_pose() {
        return;
    }
    let install = frame.install.take();
    let data = InstallData::of(install.as_deref().map(|i| i.0.as_ref()));
    let tables = as_data(data.as_ref()).unwrap_or(&paragon_core::game::NoTables);
    sweep.positions.clear();
    sweep.positions.extend(
        stepped
            .creatures
            .iter()
            .map(|(c, _)| (c.object, c.at.translation.core())),
    );
    for (c, step) in &stepped.creatures {
        let Some((dt, pose, origin)) = *step else { continue };
        if aligns.get(c.held).is_ok_and(sync_running) {
            output
                .0
                .insert(c.object, (pose.place.map(ToGlam::glam), pose.orientation));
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
        let ground = frame.ground.as_deref().and_then(Ground::walk);
        let at = c.at.translation;
        let placed = if frame.plain(c.object, c.held) {
            if frame.spawn_dead(c.object) {
                if walker.is_some() {
                    turn_walker(walker.as_mut(), orientation);
                    frame.write(c.held, None, orientation);
                }
                continue;
            }
            let placed = frame.step_plain(c.object, c.held, at, goal);
            sweep.positions.insert(c.object, placed.core());
            Some(placed)
        } else if let (Some(ground), Some(walker)) = (ground, walker.as_deref_mut()) {
            let facing = walker.orientation;
            walker.move_to(origin, at.core(), goal.core(), facing).map(|target| {
                let step = Move {
                    ground,
                    tables,
                    object: c.object,
                    at,
                    dt,
                };
                let placed = step.feet(&frame, &mut sweep, walker, target.glam().truncate());
                sweep.positions.insert(c.object, placed.core());
                placed
            })
        } else {
            Some(goal)
        };
        turn_walker(walker.as_mut(), orientation);
        frame.write(c.held, placed, orientation);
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
    pub(super) dt: Option<f32>,
}

impl Creature {
    pub(super) fn snapshot(
        (entity, drawn, draws, gate): Drawing<'_>,
        place: &Place,
        id: ObjectId,
        walker: Option<&Walker>,
        frame_dt: f32,
    ) -> Self {
        Self {
            entity,
            held: draws.0,
            object: id.0,
            at: drawn
                .with_translation(place.position.glam())
                .with_rotation(crate::vector::yaw_rotation(place.orientation)),
            facing: walker.map(|w| w.orientation),
            dt: crate::creature::update_gate::UpdateGate::dt(gate, frame_dt),
        }
    }
}
