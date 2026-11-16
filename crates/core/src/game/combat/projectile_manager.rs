//! `CProjectileManager`'s rules (vtable 0x00B0D928), as functions over what the host keeps of its projectiles: which hook of a
//! target an arrow sticks to, and which are removed with the target they stick in. The exe keeps the active ids in a list
//! (+0x1C) and a set of those still loading (+0x2C); here the world owns the projectile objects and the host builds the small
//! views these functions read.
//!
//! The manager's per-frame pass, `CProjectileManager::Update` (0x00679D20, called by `ClientAIMaster::Update` 0x0064A2D0
//! with the world timer's frame when positive, never while paused), flies each loaded projectile (its slot 0x1C4) and drops
//! the ids whose object is gone or whose flight has ended (+0x444 2). Paragon keeps no list of ids to sweep: each projectile
//! drawn is an entity that ends itself. An arrived one is despawned at the end of its stay and fade (the app's
//! `land_projectiles`, `CProjectile`'s states 3 and 4), a script's whose object has gone lands where it was (the app's
//! `fired_frame`), and the flights and the stay run on the world's clock, which a pause stops, as the exe's pass does not run
//! then.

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

/// A projectile as the manager's passes see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Managed {
    pub id: u32,
    /// `+0x444`: 0 not yet loaded, 1 flying, 2 finished.
    pub phase: u32,
    /// `+0x441`: the projectile is stuck in its target.
    pub stuck: bool,
    /// `+0x4C0`: the target's id (-1, `OBJECT_INVALID`, for a place).
    pub target: u32,
}

/// `CProjectileManager::RemoveProjectilesStuckInTarget` (0x00679A00): the projectiles that are stuck in `target`, which go
/// with it.
pub fn remove_projectiles_stuck_in_target(projectiles: &[Managed], target: u32) -> Vec<u32> {
    projectiles
        .iter()
        .filter(|p| p.stuck && p.target == target)
        .map(|p| p.id)
        .collect()
}

/// `CProjectileManager::RemoveProjectile` (0x00679B90): an id leaves the active list; its projectile is destroyed unless the id
/// is still in the loading set, when `StartProjectile` (0x00679B10) destroys it as it finishes loading, finding the id gone from
/// the active list. True where the projectile is to be destroyed now.
pub fn remove_destroys_now(loading: bool) -> bool {
    !loading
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

    #[test]
    fn only_the_arrows_stuck_in_a_target_go_with_it() {
        // 0x00679A00: stuck (+0x441) and that target (+0x4C0), not one loose beside it nor one stuck in another.
        let all = [
            Managed {
                id: 1,
                phase: 1,
                stuck: true,
                target: 9,
            },
            Managed {
                id: 2,
                phase: 1,
                stuck: false,
                target: 9,
            },
            Managed {
                id: 3,
                phase: 1,
                stuck: true,
                target: 8,
            },
        ];
        assert_eq!(remove_projectiles_stuck_in_target(&all, 9), [1]);
    }

    #[test]
    fn a_projectile_not_loading_is_destroyed_at_its_removal() {
        // 0x00679BB0: not in the loading set (+0x2C), so on to the deleting destructor at 0x00679BD4.
        assert!(remove_destroys_now(false));
    }

    #[test]
    fn a_projectile_still_loading_is_not_destroyed_at_its_removal() {
        // 0x00679BB0 JNZ: in the loading set, RemoveProjectile returns without destroying it.
        assert!(!remove_destroys_now(true));
    }

    #[test]
    fn a_projectile_removed_while_loading_never_starts() {
        // 0x00679B9B takes the id out of the active list first, so StartProjectile (0x00679B10) finds it inactive at the end
        // of its load and destroys it: no hook is chosen, not even a cast record's own, and no dice are rolled.
        assert!(!remove_destroys_now(true));
        assert_eq!(
            start_hook(false, true, Some(5), || panic!("an inactive projectile rolls no hook")),
            None
        );
        assert_eq!(
            start_hook(false, true, None, || panic!("an inactive projectile rolls no hook")),
            None
        );
    }
}
