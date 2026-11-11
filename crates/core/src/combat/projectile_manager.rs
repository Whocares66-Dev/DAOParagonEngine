//! `CProjectileManager`'s rules (vtable 0x00B0D928), as functions over what the host keeps of its projectiles: which hook of a
//! target an arrow sticks to, which projectiles a pass removes, and which are removed with the target they stick in. The exe
//! keeps the active ids in a list (+0x1C) and a set of those still loading (+0x2C); here the world owns the projectile objects
//! and the host builds the small views these functions read.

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

/// `CProjectileManager::Update` (0x00679D20): what one pass over the active ids removes after the others have flown. An id no
/// object answers to is removed; a projectile in a phase other than 0 is flown (`flown` is told, for the host to call its
/// update with dt), and one whose phase is 2 afterwards (the flight ended) is removed in the same pass. `view` answers
/// None for an id with no projectile; `fly` runs the projectile's update (vtable slot 113) and answers its phase after.
pub fn update_pass(ids: &[u32], mut view: impl FnMut(u32) -> Option<u32>, mut fly: impl FnMut(u32) -> u32) -> Vec<u32> {
    let mut remove = Vec::new();
    for &id in ids {
        match view(id) {
            None => remove.push(id),
            Some(phase) => {
                let phase = if phase != 0 { fly(id) } else { phase };
                if phase == 2 {
                    remove.push(id);
                }
            }
        }
    }
    remove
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
    fn a_pass_removes_what_is_gone_or_finished_and_arrows_stuck_in_a_target_go_with_it() {
        // 0x00679D20 and 0x00679A00: nothing flies that is not loaded; a flight that ends is removed in the same pass.
        let removed = update_pass(
            &[1, 2, 3, 4],
            |id| match id {
                1 => Some(0),
                2 => Some(1),
                3 => Some(1),
                _ => None,
            },
            |id| if id == 3 { 2 } else { 1 },
        );
        assert_eq!(removed, [3, 4]);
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
}
