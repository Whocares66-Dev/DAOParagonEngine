//! The projectile manager (`CProjectileManager`, vtable 0x00B0D928): every projectile updated each frame of game time, and
//! the hook of its target an arrow sticks to. The projectiles are world objects
//! ([`crate::game::effects::projectiles::Projectile`]); the exe keeps their active ids in a list (+0x1C) and a set of those
//! still loading (+0x2C), which the world's objects stand for.
//!
//! Its update (`CProjectileManager::Update` 0x00679D20, the last step of `ClientAIMaster::Update` 0x0064A2D0, given the world
//! timer's frame when positive and never while paused, [`crate::world::World::projectile_update_secs`]) runs each
//! projectile's own ([`update_projectiles`]); a projectile's object goes at its arrival, its stay and fade being its
//! drawing's.

/// `CProjectileManager::Update` (0x00679D20): each projectile's update (its slot 0x1C4, `CProjectile::Update` 0x007E9630,
/// [`crate::game::effects::projectiles::update_projectile`]), in the order of their ids, over the host's level. The host
/// runs it in each frame [`crate::world::World::projectile_update_secs`] gives time to, before the world's events are taken.
pub fn update_projectiles(
    f: &mut crate::scripting::commands::Functions<'_>,
    host: &mut dyn crate::game::effects::projectiles::ProjectileHost,
) {
    let mut ids: Vec<u32> = f
        .world
        .ids()
        .into_iter()
        .filter(|&id| f.world.get(id).is_some_and(|o| o.projectile.is_some()))
        .collect();
    ids.sort_unstable();
    for id in ids {
        crate::game::effects::projectiles::update_projectile(f, host, id);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hooks_table_follows_the_attack_result_and_a_single_entry_asks_no_dice() {
        // 0x006797D0: result 3 always sticks at hook 5, without a roll; the default may not choose beyond its table.
        assert_eq!(pick_target_hook(3, || panic!("a table of one needs no roll")), 5);
        assert!([5, 6].contains(&pick_target_hook(4, || 7)));
        for roll in 0..40 {
            assert!(HOOKS_DEFAULT.contains(&pick_target_hook(1, || roll)));
        }
    }

    #[test]
    fn the_default_hooks_table_is_the_ten_hooks_in_the_exes_order() {
        // 0x0067985D..0x00679935: the +0x4 table, resized to 10, is 1, 8, 9, 4, 10, 14, 11, 15, 18, 21; a roll picks by % 10.
        let expected = [1, 8, 9, 4, 10, 14, 11, 15, 18, 21];
        for (roll, hook) in expected.iter().enumerate() {
            assert_eq!(pick_target_hook(0, || roll as u32), *hook);
            assert_eq!(pick_target_hook(1, || roll as u32 + 10), *hook);
        }
        assert_eq!(pick_target_hook(2, || 23), 4);
    }

    #[test]
    fn result_3s_hooks_table_is_the_single_hook_5() {
        // 0x0067993E..0x00679956: the +0xC table, resized to 1, holds only 5.
        assert_eq!(pick_target_hook(3, || 0), 5);
        assert_eq!(pick_target_hook(3, || 12345), 5);
    }

    #[test]
    fn result_4s_hooks_table_is_5_then_6() {
        // 0x0067995F..0x00679995: the +0x14 table, resized to 2, is 5 at index 0 and 6 at index 1.
        assert_eq!(pick_target_hook(4, || 0), 5);
        assert_eq!(pick_target_hook(4, || 1), 6);
        assert_eq!(pick_target_hook(4, || 8), 5);
        assert_eq!(pick_target_hook(4, || 9), 6);
    }
}
