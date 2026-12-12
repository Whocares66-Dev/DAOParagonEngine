use super::frame::{Creature, Drawings};
use super::placement::{Move, Placement, Sweep, turn_walker};
use crate::creature::model_parts::CrustHook;
use crate::movement::ground::Ground;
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
use paragon_core::ai::movement::plain_placement;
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
pub(super) struct SyncRootMotionOut(pub(super) HashMap<u32, (Option<Vec3>, Option<CoreVec3>)>);

pub(super) fn sync_running(sync: &SyncAlign) -> bool {
    sync.is_rate_positive() || sync.is_rate_negative()
}

/// Move the sync alignments in drawing order, retaining the frame's starting pose of each participant.
pub(super) fn apply_sync(
    time: Option<Res<Time>>,
    clock: Res<WorldClock>,
    mut output: ResMut<SyncRootMotionOut>,
    mut frame: Placement,
    mut walkers: Query<&mut Walker>,
    mut aligns: Query<&mut SyncAlign>,
    drawings: Drawings,
    poses: SyncPoses,
    models: Query<(&ModelState, &CreatureData)>,
    ids: Query<&ObjectId>,
    mut sync_requests: ResMut<SyncRequests>,
    mut creatures: Local<Vec<Creature>>,
    mut sweep: Local<Sweep>,
) {
    let Some(time) = time else {
        if !output.0.is_empty() {
            output.0.clear();
        }
        return;
    };
    if clock.world_held() || clock.paused() || !aligns.iter().any(sync_running) {
        if !output.0.is_empty() {
            output.0.clear();
        }
        return;
    }
    let to_level = poses.to_level();
    let install = frame.install.take();
    let data = InstallData::of(install.as_deref().map(|i| i.0.as_ref()));
    let tables = as_data(data.as_ref()).unwrap_or(&paragon_core::game::NoTables);
    creatures.clear();
    sweep.positions.clear();
    for (entity, drawn, draws, gate) in &drawings {
        let Ok(place) = frame.places.get(draws.0) else { continue };
        let Ok(id) = ids.get(draws.0) else { continue };
        let creature = Creature::snapshot(
            (entity, drawn, draws, gate),
            place,
            *id,
            walkers.get(entity).ok(),
            time.delta_secs(),
        );
        sweep.positions.insert(creature.object, creature.at.translation.core());
        creatures.push(creature);
    }
    // Deterministic sequential collision order independent of ECS archetype layout.
    creatures.sort_unstable_by_key(|c| (c.object, c.entity));
    for c in &*creatures {
        let (Some(dt), Ok(mut sync)) = (c.dt, aligns.get_mut(c.held)) else {
            continue;
        };
        let Some(bound) = sync.record().and_then(|r| r.creature) else {
            continue;
        };
        let mut walker = walkers.get_mut(c.entity).ok();
        let start = c.at.translation;
        let model = (start.core(), c.at.rotation.core());
        let (left, facing) = output.0.get(&c.object).copied().unwrap_or_default();
        let left = left.unwrap_or(start).core();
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
        let goal = goal.glam();
        let ground = frame.ground.as_deref().and_then(Ground::walk);
        let placed = if frame.plain(c.object, c.held) {
            let z = ground.map_or(start.z, |g| g.walk_height(start.to_array(), [goal.x, goal.y]));
            plain_placement(goal.core(), z).glam()
        } else if let (Some(ground), Some(walker)) = (ground, walker.as_deref_mut()) {
            Move {
                ground,
                tables,
                object: c.object,
                at: start,
                dt,
            }
            .feet(&frame, &mut sweep, walker, goal.truncate())
        } else {
            goal
        };
        let turned = paragon_core::ai::movement::root_motion::applied_orientation(CoreVec3::from_angle(rotation.yaw()));
        turn_walker(walker.as_mut(), turned);
        sweep.positions.insert(c.object, placed.core());
        let ground_z = reverse.then(|| ground.map_or(placed.z, |g| g.height(placed.to_array())));
        frame.write(c.held, Some(placed), turned);
        if let Some(ground_z) = ground_z
            && sync
                .step_to_goal(dt, model, (CoreVec3::new(left.x, left.y, ground_z), turn), -1.0)
                .2
        {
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
    if !output.0.is_empty() {
        output.0.clear();
    }
}
