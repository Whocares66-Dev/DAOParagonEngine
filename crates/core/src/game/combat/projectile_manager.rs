//! The projectile manager (`CProjectileManager`, vtable 0x00B0D928): every projectile updated each frame of game time, and
//! the hook of its target an arrow sticks to. The projectiles are world objects
//! ([`crate::game::effects::projectiles::Projectile`]); the exe keeps their active ids in a list (+0x1C) and a set of those
//! still loading (+0x2C), which the world's objects stand for.
//!
//! Its update (`CProjectileManager::Update` 0x00679D20, the last step of `ClientAIMaster::Update` 0x0064A2D0, given the world
//! timer's frame when positive and never while paused, [`crate::world::WorldState::projectile_update_secs`]) runs each
//! projectile's own ([`update_projectiles`]); a projectile's object goes at its arrival, its stay and fade being its
//! drawing's.

/// A creature whose stuck projectiles go (`CProjectileManager::RemoveProjectilesStuckInTarget` 0x00679A00, which
/// `CCCreature::SetAppearance` calls at 0x006C15AA when the appearance changes), as [`crate::world::WorldState::unstuck`] holds
/// it: the host removes each projectile stuck in the target. The host reads it as a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct StuckRemoval {
    pub target: u32,
}

/// `CProjectileManager::Update` (0x00679D20): each projectile's update (its slot 0x1C4, `CProjectile::Update` 0x007E9630,
/// [`crate::game::effects::projectiles::update_projectile`]), in the order of their ids, over the host's level. The host
/// runs it in each frame [`crate::world::WorldState::projectile_update_secs`] gives time to, before the world's events are taken.
use crate::game::Game;
use crate::game::effects::projectiles;

pub fn update_projectiles(game: &mut Game<'_>, host: &mut dyn crate::game::effects::projectiles::ProjectileHost) {
    let mut ids: Vec<u32> = game
        .world
        .ids()
        .into_iter()
        .filter(|&id| game.world.get(id).is_some_and(|o| o.projectile.is_some()))
        .collect();
    ids.sort_unstable();
    for id in ids {
        projectiles::update_projectile(game, host, id);
    }
}

/// The hooks a hit's arrow may stick to, by the attack's result (`InitTargetHookTables`, 0x00679840): the node ids of the
/// target's model. Most results choose among ten; result 3 has the one, 5; result 4 has 5 and 6.
const HOOKS_DEFAULT: [u32; 10] = [1, 8, 9, 4, 10, 14, 11, 15, 18, 21];
const HOOKS_RESULT_3: [u32; 1] = [5];
const HOOKS_RESULT_4: [u32; 2] = [5, 6];

/// `CProjectileManager::PickTargetHook` (0x006797D0): the hook an arrow of this attack result sticks to. `roll` is the C
/// runtime's `rand()`: a table of one is answered without it, a longer one by `roll % len`.
pub fn pick_target_hook(result: i32, roll: impl FnOnce() -> u32) -> u32 {
    let table: &[u32] = match result {
        3 => &HOOKS_RESULT_3,
        4 => &HOOKS_RESULT_4,
        _ => &HOOKS_DEFAULT,
    };
    if table.len() == 1 {
        return table[0];
    }
    table[roll() as usize % table.len()]
}

/// `CProjectileManager::StartProjectile` (0x00679B10), at the end of a projectile's load (`ProjectileInitTask::Execute`
/// 0x00679BE0 takes the id out of the loading set, lets go the cache entry and calls it; the load on a worker thread
/// is `ProjectileLoadTask::Execute` 0x00679720, which Paragon has no use for): whether it starts (its id is still
/// active) or is destroyed; and, once started with a target, the hook it sticks to (+0x4A8): a cast record's own hook when it
/// has one (its +0x40, non-zero), else [`pick_target_hook`] of the attack record's result.
pub fn start_hook(active: bool, has_target: bool, cast_hook: Option<u32>, hook: impl FnOnce() -> u32) -> Option<u32> {
    if !active || !has_target {
        return None;
    }
    Some(cast_hook.filter(|h| *h != 0).unwrap_or_else(hook))
}
