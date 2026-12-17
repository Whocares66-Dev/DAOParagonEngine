//! The projectile manager (`CProjectileManager`, vtable 0x00B0D928): every projectile updated each frame of game time,
//! and the hook of its target an arrow sticks to. The projectiles are world objects
//! ([`crate::game::effects::projectiles::Projectile`]); the exe keeps their active ids in a list (+0x1C) and a set of
//! those still loading (+0x2C), which the world's objects stand for.
//!
//! Its update (`CProjectileManager::Update` 0x00679D20, the last step of `ClientAIMaster::Update` 0x0064A2D0, given the
//! world timer's frame when positive and never while paused, [`crate::world::World::projectile_update_secs`]) runs each
//! projectile's own ([`update_projectiles`]); a projectile's object goes at its arrival, its stay and fade being its
//! drawing's.

use crate::game::Game;
use crate::game::combat::attack::{RESULT_DEATHBLOW, RESULT_MISS};
use crate::game::effects::projectiles;
use crate::world::World;
use crate::world::state::object_table::ObjectId;
use bevy_ecs::change_detection::Mut;
use bevy_ecs::query::{QueryState, With};
use bevy_ecs::resource::Resource;
use bevy_ecs::world::FromWorld;
use std::sync::Arc;

#[derive(Resource)]
struct ProjectilePass {
    query: QueryState<&'static ObjectId, With<projectiles::Projectile>>,
    ids: Arc<Vec<u32>>,
}

impl FromWorld for ProjectilePass {
    fn from_world(ecs: &mut bevy_ecs::world::World) -> Self {
        Self {
            query: ecs.query_filtered(),
            ids: Arc::default(),
        }
    }
}

/// A creature whose stuck projectiles go (`CProjectileManager::RemoveProjectilesStuckInTarget` 0x00679A00, which
/// `CCCreature::SetAppearance` calls at 0x006C15AA when the appearance changes), told to the host
/// ([`crate::world::World::tell`]): the host removes each projectile stuck in the target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct StuckRemoval {
    pub target: u32,
}

/// Every projectile gone at once, told to the host ([`crate::world::World::tell`]) by [`clear_projectiles`]: each
/// drawing of a projectile goes with no fade, a stuck or ceasing one too (states 3 and 4 are still the manager's
/// projectiles).
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct ProjectilesCleared;

/// `CProjectileManager::ClearProjectiles` (0x00442940), which is `RemoveAllProjectiles` (0x006799A0): every active id
/// handed to `RemoveProjectile` (0x00679B90), which deletes it with no impact, held, flying, stuck or ceasing alike.
/// Its callers: a cut's start (`CutscenePlayer::Update` 0x007E3D30, state 2 with the flags' bit 2 clear), the light
/// loading's reset (`GameModeLoading::ResetWorldForLoad` 0x006C5E40,
/// [`crate::game_modes::game_mode_loading::reset_world_for_load`]) and an area's destruction (`CCArea::DestroyContents`
/// 0x00684760, [`crate::world::transition::drop_area_list`]). The world objects go here (a projectile is on no area's
/// list, so nothing else takes them); the arrived ones, whose stay is the host's drawing, go with the
/// [`ProjectilesCleared`] told.
pub fn clear_projectiles(world: &mut World) {
    let ids = projectile_ids(world);
    world.unload(&ids);
    world.tell(ProjectilesCleared);
}

/// Replaces the output with the projectile ids in ascending order. The input can come
/// from a host query over `&ObjectId` filtered by the `Projectile` component.
pub fn collect_projectile_ids<'a>(ids: impl IntoIterator<Item = &'a ObjectId>, out: &mut Vec<u32>) {
    out.clear();
    out.extend(ids.into_iter().map(|id| id.0));
    out.sort_unstable();
}

fn projectile_ids(world: &mut World) -> Arc<Vec<u32>> {
    let ecs = world.ecs_mut();
    ecs.init_resource::<ProjectilePass>();
    ecs.resource_scope(|ecs, pass: Mut<ProjectilePass>| {
        let ProjectilePass { query, ids } = pass.into_inner();
        // A nested pass needs its own snapshot while the outer pass is still reading these IDs.
        if Arc::get_mut(ids).is_none() {
            *ids = Arc::default();
        }
        collect_projectile_ids(query.iter(ecs), Arc::make_mut(ids));
        Arc::clone(ids)
    })
}

/// `CProjectileManager::Update` (0x00679D20): each projectile's update (its slot 0x1C4, `CProjectile::Update`
/// 0x007E9630, [`crate::game::effects::projectiles::update_projectile`]), in the order of their ids, over the host's
/// level. The host runs it in each frame [`World::projectile_update_secs`] gives time to, before the world's events are
/// taken.
pub fn update_projectiles(game: &mut Game<'_>, host: &mut dyn projectiles::ProjectileHost) {
    let ids = projectile_ids(game.world);
    update_projectile_ids(game, host, &ids);
}

/// Runs the projectile update over a snapshot in ascending id order.
pub fn update_projectile_ids(game: &mut Game<'_>, host: &mut dyn projectiles::ProjectileHost, ids: &[u32]) {
    for &id in ids {
        projectiles::update_projectile(game, host, id);
    }
}

/// The hooks a hit's arrow may stick to, by the attack's result (`InitTargetHookTables`, 0x00679840): the node ids of
/// the target's model. Most results choose among ten; result 3 has the one, 5; result 4 has 5 and 6.
const HOOKS_DEFAULT: [u32; 10] = [1, 8, 9, 4, 10, 14, 11, 15, 18, 21];
const HOOKS_RESULT_3: [u32; 1] = [5];
const HOOKS_RESULT_4: [u32; 2] = [5, 6];

/// `CProjectileManager::PickTargetHook` (0x006797D0): the hook an arrow of this attack result sticks to. `roll` is the
/// C runtime's `rand()`: a table of one is answered without it, a longer one by `roll % len`.
pub fn pick_target_hook(result: i32, roll: impl FnOnce() -> u32) -> u32 {
    let table: &[u32] = match result {
        RESULT_MISS => &HOOKS_RESULT_3,
        RESULT_DEATHBLOW => &HOOKS_RESULT_4,
        _ => &HOOKS_DEFAULT,
    };
    if table.len() == 1 {
        return table[0];
    }
    table[roll() as usize % table.len()]
}

/// `CProjectileManager::StartProjectile` (0x00679B10), at the end of a projectile's load (`ProjectileInitTask::Execute`
/// 0x00679BE0 takes the id out of the loading set, lets go the cache entry and calls it; the load on a worker thread is
/// `ProjectileLoadTask::Execute` 0x00679720, which Paragon has no use for): the hook of its target it sticks to
/// (+0x4A8), none (0, the constructor's) for a projectile made with no target (+0x4C0 -1), else [`pick_target_hook`] of
/// its attack record's result. A shot's record is its shooter's main hand's; an ability's is the constructor's, result
/// 0, so its hook is one of the ten by `rand() % 10`. The `fromAbility` branch before the pick takes the cast record's
/// own hook (+0x40) where it is not 0, and it never is: only the record's constructor, `Reset` and copy write it, each
/// with 0, so the branch is dead. The start runs at once, a projectile's model being loaded with it (`AddProjectile`
/// 0x00679EA0's synchronous path).
pub fn start_hook(target: u32, result: i32, roll: impl FnOnce() -> u32) -> u32 {
    if target == crate::scripting::value::OBJECT_INVALID {
        return 0;
    }
    pick_target_hook(result, roll)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::scripting::delivery;
    use crate::world::state::object::ObjectType;

    /// The manager (0x00679D20) must finish the current pass when an update removes a projectile.
    #[test]
    fn removal_during_update_keeps_the_remaining_projectiles_in_order() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "area", "area", world.module(), Vec3::ZERO);
        for id in [100, 99] {
            let id = world.add_as(Some(id), ObjectType::Projectile, "", "", area, Vec3::ZERO);
            world.insert_part(id, projectiles::Projectile::default());
        }
        world.projectile_mut(99).unwrap().phase = projectiles::Phase::Removed;

        let snapshot = projectile_ids(&mut world);
        assert_eq!(&*snapshot, &[99, 100]);
        update_projectile_ids(
            &mut delivery::functions(&mut world).game,
            &mut projectiles::NoLevel,
            &snapshot,
        );
        assert!(world.projectile(99).is_none());
        assert_eq!(&*projectile_ids(&mut world), &[100]);
        assert_eq!(&*snapshot, &[99, 100], "a caller can finish the earlier pass");
        world.projectile_mut(100).unwrap().phase = projectiles::Phase::Removed;
        update_projectiles(&mut delivery::functions(&mut world).game, &mut projectiles::NoLevel);
        assert!(world.projectile(100).is_none());
    }
}
