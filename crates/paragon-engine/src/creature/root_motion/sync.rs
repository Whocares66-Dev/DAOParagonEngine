use super::frame::{Creature, Drawings};
use super::placement::{Placement, Sweep};
use crate::creature::figure::HasFigure;
use crate::creature::model_parts::CrustHook;
use crate::creature::tilt::Body;
use crate::scripting::ObjectDrawings;
use crate::scripting::install_data::{InstallData, as_data};
use crate::scripting::performer::places::NamedNode;
use crate::vector::{ToCore, ToGlam};
use crate::world::level::LevelRoot;
use crate::world::level::hero::Walker;
use bevy::ecs::system::SystemParam;
use bevy::math::Affine3A;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::ai::movement::root_motion::Pose;
use paragon_core::animation::sync_align::{HOOK_ID, NodePlace, SyncAlign, SyncRequest};
use paragon_core::game::combat::CreatureData;
use paragon_core::math::{Quat as CoreQuat, Vec3 as CoreVec3};
use paragon_core::world::resources::SyncRequests;
use paragon_core::world::state::{object::model_state::ModelState, object_table::ObjectId, timer::WorldClock};

/// Live transform access for active sync-align pairs, computing current-frame level-space node poses
/// directly from `Transform`s so `SyncAlign::goal_pose` never reads a 1-frame-stale `GlobalTransform`
/// from `places_to_world` (which otherwise feeds back as an undamped period-6 oscillation
/// `e_t = e_{t-1} - e_{t-2}` whenever `own_root` has a nonzero animated offset, such as an ogre deathblow).
#[derive(SystemParam)]
pub(super) struct SyncPoses<'w, 's> {
    transforms: bevy::transform::helper::TransformHelper<'w, 's>,
    children: Query<'w, 's, &'static Children>,
    named: Query<'w, 's, &'static NamedNode>,
    hooks: Query<'w, 's, &'static CrustHook>,
    roots: Query<'w, 's, Entity, With<LevelRoot>>,
    drawings: ObjectDrawings<'w, 's>,
}

impl SyncPoses<'_, '_> {
    fn to_level(&self) -> Affine3A {
        self.roots
            .single()
            .ok()
            .and_then(|root| crate::transforms::world_transform(&self.transforms, root))
            .map_or(Affine3A::IDENTITY, |global| global.affine().inverse())
    }

    fn node_place(&self, node: Entity, to_level: Affine3A) -> Option<NodePlace> {
        let global = crate::transforms::world_transform(&self.transforms, node)?;
        let at = to_level.transform_point3(global.translation());
        let (_, turn, _) = (to_level * global.affine()).to_scale_rotation_translation();
        Some(NodePlace {
            position: at.core(),
            rotation: turn.core(),
        })
    }

    fn own_root(&self, drawing: Entity, to_level: Affine3A) -> Option<NodePlace> {
        let node = self
            .children
            .iter_descendants(drawing)
            .find(|&e| matches!(self.named.get(e), Ok(NamedNode::Root)))?;
        self.node_place(node, to_level)
    }

    fn partner_hook(&self, partner_id: u32, to_level: Affine3A) -> Option<NodePlace> {
        let drawing = self.drawings.entity(partner_id)?;
        let node = self
            .children
            .iter_descendants(drawing)
            .find(|&e| self.hooks.get(e).is_ok_and(|h| i32::from(h.0) == HOOK_ID))?;
        self.node_place(node, to_level)
    }
}

/// What `RootMotion::Update` (0x00A65ED0, the call at 0x006A3298) gave this frame to a creature whose sync-align has a
/// rate, handed from [`super::frame::apply`] to [`apply_sync`] by the creature's id: the place (its first out-parameter,
/// `[ESP+0x10]`) and the orientation vector (its second, `[ESP+0x90]`), each none where the update wrote none. The
/// reverse steps toward them (0x006A33C7-0x006A33F7, 0x006A3532-0x006A3574); a creature not here had no update that
/// frame, so its own place and orientation (the copies of +0x120 and +0x130 the update would have written over) stand.
#[derive(Resource, Default)]
pub(super) struct SyncRootMotionOut(pub(super) HashMap<u32, (Pose, CoreVec3)>);

pub(super) fn sync_running(sync: &SyncAlign) -> bool {
    sync.is_rate_positive() || sync.is_rate_negative()
}

/// Move the sync alignments in object order, retaining the frame's starting 3D visual model pose of each participant and
/// applying `currentModel->SetPlace` / `SetOrientation` (`CCCreature::ApplyRootMotion` 0x006A3150) onto the figure root
/// separate from the ground-snapped, yaw-only capsule `Place`.
pub(super) fn apply_sync(
    time: Option<Res<Time>>,
    clock: Res<WorldClock>,
    mut output: ResMut<SyncRootMotionOut>,
    mut frame: Placement,
    mut walkers: Query<&mut Walker>,
    mut aligns: Query<&mut SyncAlign>,
    mut tf_access: ParamSet<((Drawings, SyncPoses), Query<(&mut Transform, Option<&mut Body>)>)>,
    has_figure: Query<&HasFigure>,
    models: Query<(&ModelState, &CreatureData)>,
    ids: Query<&ObjectId>,
    mut sync_requests: ResMut<SyncRequests>,
    mut creatures: Local<Vec<Creature>>,
    mut visual_writes: Local<Vec<(Entity, Vec3, Quat, bool)>>,
    mut sweep: Local<Sweep>,
) {
    let Some(time) = time else {
        if !output.0.is_empty() {
            output.0.clear();
        }
        return;
    };
    // `ApplyRootMotion` is the client pass's (slot 0x160 of `ClientAIMaster::Update` 0x0064A2D0), which the stopped byte
    // (app +0x100, the test at 0x0064A2FC) holds whole, as it holds [`super::frame::step_records`].
    if clock.world_clocks_stopped() || !aligns.iter().any(sync_running) {
        if !output.0.is_empty() {
            output.0.clear();
        }
        return;
    }
    let install = frame.install.take();
    let data = InstallData::of(install.as_deref().map(|i| i.0.as_ref()));
    let tables = as_data(data.as_ref()).unwrap_or(&paragon_core::game::NoTables);
    creatures.clear();
    visual_writes.clear();
    {
        let (drawings, _) = tf_access.p0();
        for (entity, drawn, draws, gate) in &drawings {
            if !aligns.get(draws.0).is_ok_and(sync_running) {
                continue;
            }
            let Ok(place) = frame.places.get(draws.0) else { continue };
            let Ok(id) = ids.get(draws.0) else { continue };
            if let Some(creature) = Creature::snapshot(
                (entity, drawn, draws, gate),
                place,
                *id,
                walkers.get(entity).ok(),
                time.delta_secs(),
            ) {
                creatures.push(creature);
            }
        }
    }
    // Deterministic sequential collision order independent of ECS archetype layout.
    creatures.sort_unstable_by_key(|c| (c.object, c.entity));
    // Snapshot each participant's current 3D visual model offset on its figure (`Body`) before stepping.
    let figure_locals: Vec<Option<(Entity, Vec3, Quat)>> = {
        let figures = tf_access.p1();
        creatures
            .iter()
            .map(|c| {
                let figure = has_figure.get(c.entity).ok()?.entity();
                let (tf, _) = figures.get(figure).ok()?;
                Some((figure, tf.translation, tf.rotation))
            })
            .collect()
    };
    {
        let (_, poses) = tf_access.p0();
        let to_level = poses.to_level();
        for (c, figure_local) in creatures.iter().zip(figure_locals) {
            let Ok(mut sync) = aligns.get_mut(c.held) else {
                continue;
            };
            let dt = c.dt;
            let Some(bound) = sync.record().and_then(|r| r.creature) else {
                continue;
            };
            let walker = walkers.get_mut(c.entity).ok();
            // `CCCreature::ApplyRootMotion` (0x006A3150, lines 2886-2890): reads `currentModel->GetPlace()` and
            // `currentModel->GetOrientation()` (full 3D visual pose, combining capsule + figure local offset).
            let (model_pos, model_rot) = match figure_local {
                Some((_, local_pos, local_rot)) => {
                    (c.at.translation + c.at.rotation * local_pos, c.at.rotation * local_rot)
                }
                None => (c.at.translation, c.at.rotation),
            };
            let model = (model_pos.core(), model_rot.core());
            let (left, facing, origin) = output.0.get(&c.object).map_or(
                (c.at.translation.core(), None, c.at.translation.core()),
                |(pose, origin)| (pose.place.unwrap_or(c.at.translation.core()), pose.orientation, *origin),
            );
            let facing = facing
                .or(c.facing)
                .unwrap_or_else(|| crate::vector::orientation_of(c.at.rotation));
            let reverse = sync.is_rate_negative();
            let turn = CoreQuat::from_yaw_pitch_roll(facing.to_angle(), 0.0, 0.0);
            let (goal, rotation) = if sync.is_rate_positive() {
                let Some(partner) = frame.objects.entity(bound) else {
                    continue;
                };
                let (Ok((own, _)), Ok((other, _)), Ok(partner_place)) =
                    (models.get(c.held), models.get(partner), frame.places.get(partner))
                else {
                    continue;
                };
                let Some(own_root) = poses.own_root(c.entity, to_level).or_else(|| {
                    own.posed
                        .root_node
                        .map(|(position, rotation)| NodePlace { position, rotation })
                }) else {
                    continue;
                };
                let Some(hook) = poses.partner_hook(bound, to_level).or_else(|| {
                    let idx = other.posed.crust_nodes.iter().position(|(id, _)| *id == HOOK_ID)?;
                    Some(NodePlace {
                        position: other.posed.crust_nodes[idx].1,
                        rotation: other.posed.crust_turns.get(idx).copied().unwrap_or(CoreQuat::IDENTITY),
                    })
                }) else {
                    continue;
                };
                sync.adjust_root_motion(dt, model, hook, own_root, partner_place.orientation)
            } else if reverse {
                let (goal, rotation, _) = sync.step_to_goal(dt, model, (left, turn), -1.0);
                (goal, rotation)
            } else {
                continue;
            };
            let turned =
                paragon_core::ai::movement::root_motion::applied_orientation(CoreVec3::from_angle(rotation.yaw()));
            let placed = frame.place_motion(c, walker, tables, &mut sweep, origin, goal.glam(), turned);
            let (adjusted_pos, adjusted_rot, reached_goal) = if reverse {
                let ground_z = frame
                    .ground
                    .as_deref()
                    .map_or(placed.z, |g| g.height(placed.to_array()));
                sync.step_to_goal(dt, model, (CoreVec3::new(left.x, left.y, ground_z), turn), -1.0)
            } else {
                (goal, rotation, false)
            };
            // `currentModel->SetPlace(&vectors.adjusted)` / `SetOrientation(&adjustedRotation)` (0x006A3150,
            // lines 2968-2979): preserve full 3D visual elevation and orientation on the figure root relative to the
            // ground-snapped, yaw-only capsule transform that `draw_places` writes to `c.entity`.
            if let Some((figure, _, _)) = figure_local {
                if reached_goal {
                    visual_writes.push((figure, Vec3::ZERO, Quat::IDENTITY, false));
                } else {
                    let capsule_rot_inv = crate::vector::yaw_rotation(turned).inverse();
                    let local_pos = capsule_rot_inv * (adjusted_pos.glam() - placed);
                    let local_rot = capsule_rot_inv * adjusted_rot.glam();
                    visual_writes.push((figure, local_pos, local_rot, true));
                }
            }
            if reached_goal {
                let effects = sync.set_rate(0.0);
                if effects.clear_root_motion_flags {
                    sync_requests.0.push(SyncRequest::ClearRootMotionFlags(c.object));
                }
                if let Some(partner) = effects.unlink.and_then(|id| frame.objects.entity(id))
                    && let Ok(mut partner) = aligns.get_mut(partner)
                {
                    partner.partner = None;
                }
            }
        }
    }
    if !visual_writes.is_empty() {
        let mut figures = tf_access.p1();
        for &(figure, local_pos, local_rot, sync_posed) in &*visual_writes {
            if let Ok((mut tf, body)) = figures.get_mut(figure) {
                if tf.translation != local_pos {
                    tf.translation = local_pos;
                }
                if tf.rotation != local_rot {
                    tf.rotation = local_rot;
                }
                if let Some(mut body) = body {
                    body.set_sync_posed(sync_posed);
                }
            }
        }
    }
    if !output.0.is_empty() {
        output.0.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::super::frame::{SteppedRecords, apply, step_records};
    use super::super::placement::{CapsuleBodies, read_capsules};
    use super::{SyncRootMotionOut, apply_sync};
    use crate::creature::model_parts::CrustHook;
    use crate::scripting::performer::places::{NamedNode, draw_places};
    use bevy::prelude::*;
    use paragon_core::animation::sync_align::{HOOK_ID, SyncAlign};
    use paragon_core::math::Vec3 as CoreVec3;
    use paragon_core::world::state::object::{ObjectType, place::Place};
    use paragon_core::world::state::{object_table::Objects, timer::WorldClock};

    /// Fixture: the least move of the attacker that counts as following its partner's hook.
    const FOLLOWED: f32 = 1e-3;
    /// Fixture: the most the attacker's place may differ by and still count as left where it was.
    const HELD: f32 = 1e-4;

    /// The sync alignment is `ApplyRootMotion`'s (0x006A3150, the client pass's slot 0x160 of `ClientAIMaster::Update`
    /// 0x0064A2D0), which the stopped byte (app +0x100, the test at 0x0064A2FC) holds: an attacker does not follow its
    /// partner's hook while the pause stops the clocks, and follows it once a cut's leave has let them go
    /// (`GameModeCutscene::Leave` 0x00692450 at 0x006925F5) with the pause flag still set.
    #[test]
    fn the_sync_moves_by_the_stopped_byte_and_not_by_the_pause_flag() {
        let mut core = paragon_core::world::World::default();
        let area = core.add(ObjectType::Area, "area", "", core.module(), CoreVec3::ZERO);
        let attacker = core.add(ObjectType::Creature, "attacker", "", area, CoreVec3::ZERO);
        let victim = core.add(ObjectType::Creature, "victim", "", area, CoreVec3::new(2.0, 0.0, 0.0));
        let mut sync = SyncAlign::new(attacker);
        sync.bound = Some(victim);
        {
            let r = sync.record_mut();
            r.creature = Some(victim);
            r.attacker = true;
            r.rate = 100.0;
            r.reached = true;
            r.dwarf_offset = 1.0;
        }
        core.insert_part(attacker, sync);

        let mut world = World::new();
        crate::scripting::rules::rules_into(&mut world, core);
        let attacker_object = world.resource::<Objects>().entity(attacker).unwrap();
        let attacker_drawing = crate::scripting::objects::spawn_drawing(&mut world, attacker, Transform::IDENTITY);
        world.spawn((
            ChildOf(attacker_drawing),
            NamedNode::Root,
            Transform::from_xyz(0.6, 0.25, 0.0),
            GlobalTransform::IDENTITY,
        ));
        let victim_drawing =
            crate::scripting::objects::spawn_drawing(&mut world, victim, Transform::from_xyz(2.0, 0.0, 0.0));
        world.spawn((
            ChildOf(victim_drawing),
            CrustHook(u8::try_from(HOOK_ID).expect("the hook's id is a byte")),
            Transform::from_xyz(0.1, 0.2, 0.0),
            GlobalTransform::IDENTITY,
        ));
        let mut time = Time::<()>::default();
        time.advance_by(std::time::Duration::from_millis(16));
        world.insert_resource(time);
        world.init_resource::<SteppedRecords>();
        world.init_resource::<CapsuleBodies>();
        world.init_resource::<SyncRootMotionOut>();
        let mut schedule = Schedule::default();
        schedule.add_systems((step_records, read_capsules, apply, apply_sync, draw_places).chain());

        let place = |world: &World| world.get::<Place>(attacker_object).unwrap().position;
        // The partner's drawing, and its hook with it, carried off along -x, away from the attacker; the drawing is
        // put back at its place by `draw_places` at each frame's end, so it is carried before each frame.
        let carry = |world: &mut World| world.get_mut::<Transform>(victim_drawing).unwrap().translation.x = -6.0;
        schedule.run(&mut world);
        let settled = place(&world);

        assert!(paragon_core::world::World::from_ecs_mut(&mut world).set_paused(true, false));
        carry(&mut world);
        schedule.run(&mut world);
        assert!(
            (place(&world) - settled).length() < HELD,
            "paused: the stopped clocks hold the sync"
        );

        // A cut entered and left under the pause: its leave starts the clocks, the pause flag standing.
        let mut clock = world.resource_mut::<WorldClock>();
        clock.set_held(true);
        clock.set_held(false);
        assert!(clock.paused() && !clock.world_clocks_stopped());
        carry(&mut world);
        schedule.run(&mut world);
        assert!(
            (place(&world) - settled).length() > FOLLOWED,
            "the clocks run under the pause flag: the attacker follows the hook"
        );
    }
}
