//! The twitch row and the commands queued when an idle countdown expires.

use crate::game::commands::{CommandData, PLAY_ANIMATION};
use crate::gui::GameMode;

/// abi_base, the abilities' table (`CRules::GetString(1, ...)`, 0x0071A530).
pub use crate::tables::abi_base::ID as ABILITIES_TABLE;

/// The first twitch row, anim_base 640 (`pausetwitch_v1`); the pick adds `rand() % 5` (`PickPauseTwitchAnimation`,
/// 0x006A01E0).
pub const TWITCH_FIRST: i32 = 640;
/// anim_base 111 `unarmed_exit`, queued before a twitch while the combat trees are on (0x006AB7EC).
pub const UNARMED_EXIT: i32 = 111;

/// Whether any of a creature's active modal abilities has an abi_base `BlendTree` (hash 0x70F463FA) that is not empty
/// (`CCreatureStats::HasActiveBlendTreeAbility`, 0x0071A530, over the stats' modal list at +0xF8): such a creature does
/// not twitch, as its blend tree is on. `blend_tree` reads the column of an ability.
pub fn has_blend_tree_ability(modal: &[i32], blend_tree: impl Fn(i32) -> Option<String>) -> bool {
    modal.iter().any(|&a| blend_tree(a).is_some_and(|t| !t.is_empty()))
}

/// Whether `PickPauseTwitchAnimation` (0x006A01E0) gives a twitch: in the explore, combat and GUI modes, 0 (none) in
/// any other.
pub fn picks_twitch(mode: GameMode) -> bool {
    matches!(mode, GameMode::Explore | GameMode::Combat | GameMode::Gui)
}

/// What an expired countdown queues for a creature that passes `UpdateIdleTwitch`'s tests (0x006AB7E2 to 0x006AB8C5),
/// at the back of its queue, in order:
/// - while the combat trees are on (the mover's byte +0xF9, creature +0xB29, which `SetCombatTrees` sets through
///   `MovementController::SetCombatSpeed` 0xA631D0), a PlayAnimation 111 `unarmed_exit` with flag 3 set;
/// - the twitch `row`, `pick_pause_twitch`'s, where it is not 0 (0x006AB848): a PlayAnimation with int 2 (nLoops) -1,
///   int 5 (the lead) 400 ms, flag 4 (play next) and flag 7 (interruptible) set. Here the commands' ints are
///   [animation, nLoops, play next, blend in, next, lead] (`PlayingAnimation::new`).
pub fn queued_commands(combat_trees: bool, row: i32) -> Vec<CommandData> {
    iter_commands(combat_trees, row).collect()
}

pub(super) fn iter_commands(combat_trees: bool, row: i32) -> impl Iterator<Item = CommandData> {
    let exit = combat_trees.then(|| CommandData {
        kind: PLAY_ANIMATION,
        ints: vec![UNARMED_EXIT],
        flags: vec![false, false, false, true],
        // `QueueNewCommand`'s last argument 0 (`PUSH 0x0` before 0x006AB838): its end sends no COMMAND_COMPLETE.
        silent: true,
        ..CommandData::default()
    });
    let twitch = (row != 0).then(|| {
        let mut flags = vec![false; 8];
        flags[crate::game::commands::queue::PLAY_INTERRUPTIBLE_FLAG] = true;
        CommandData {
            kind: PLAY_ANIMATION,
            // `UpdateIdleTwitch` 0x006AB6E0 (0x006AB866-0x006AB8C5): int 2 -1, int 5 400.
            ints: vec![row, -1, 1, 1, 0, 400],
            flags,
            // `QueueNewCommand`'s last argument 0 (`PUSH 0x0` before 0x006AB8C5): its end sends no COMMAND_COMPLETE.
            silent: true,
            ..CommandData::default()
        }
    });
    exit.into_iter().chain(twitch)
}

/// `PickPauseTwitchAnimation` (0x006A01E0): in the explore, combat and GUI modes (0, 1 and 3) row 640 + `rand() % 5`,
/// the C runtime's draw taken only then; 0 in any other mode, with no draw.
pub fn pick_pause_twitch_animation(mode: GameMode, random: &mut crate::random::Randoms) -> i32 {
    if picks_twitch(mode) {
        // 0x006A01E0: `rand() % 5 + 0x280`.
        TWITCH_FIRST + (random.crt_rand() % 5) as i32
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The BlendTree of ability 7 is "x.anb"; every other row's is empty (a test's own column).
    fn tree_on_seven(a: i32) -> String {
        if a == 7 { "x.anb".to_string() } else { String::new() }
    }

    /// An active ability whose BlendTree is not empty makes it true (the length's test 0x0071A5C7, AL = 1 at
    /// 0x0071A5E4), wherever it stands in the list (0x0071A575 to 0x0071A5D1); with every BlendTree empty the loop runs
    /// off the list's end, false (0x0071A5CE, 0x0071A5F9); with no active modal ability it is false without reading the
    /// table (0x0071A57D, 0x0071A58C); and an ability abi_base has no cell for (GetString 0x00A2CC40 returns 0, the
    /// string stays empty) has no blend tree, one after it that has a tree still counting.
    #[test]
    fn has_active_blend_tree_ability_finds_a_named_tree_anywhere_in_the_list() {
        let tree = |a: i32| if a == 9 { None } else { Some(tree_on_seven(a)) };
        let lists: [(&[i32], bool); 8] = [
            (&[7], true),
            (&[7, 3, 4], true),
            (&[3, 7, 4], true),
            (&[3, 4, 7], true),
            (&[3, 4, 5], false),
            (&[9], false),
            (&[9, 3], false),
            (&[9, 7], true),
        ];
        for (list, has) in lists {
            assert_eq!(has_blend_tree_ability(list, tree), has, "{list:?}");
        }
        assert!(!has_blend_tree_ability(&[], |_| panic!("no ability is read")));
    }

    /// PickPauseTwitchAnimation (0x006A01E0) draws only in modes 0, 1 and 3. The CRT
    /// stream (0x008E6A8E) begins with 41, 18467, 6334, 26500 for seed 1.
    #[test]
    fn twitch_modes_draw_from_the_crt_only_when_picking() {
        let mut random = crate::random::Randoms::default();
        for (mode, row) in [
            (GameMode::Dead, 0),
            (GameMode::Explore, 641),
            (GameMode::Cutscene, 0),
            (GameMode::Combat, 642),
            (GameMode::Invalid, 0),
            (GameMode::Dialog, 0),
            (GameMode::Gui, 644),
        ] {
            assert_eq!(pick_pause_twitch_animation(mode, &mut random), row, "{mode:?}");
        }
        assert_eq!(random.crt_rand(), 26_500);
    }

    /// UpdateIdleTwitch (0x006AB7EC-0x006AB8C5) queues an unarmed exit first on combat trees.
    /// Both PlayAnimation calls suppress COMMAND_COMPLETE. The twitch plays next, with a 400 ms lead.
    #[test]
    fn twitch_queue_preserves_play_flags_and_optional_exit_order() {
        for combat in [false, true] {
            for row in [0, 640, 641, 642, 643, 644] {
                let commands = queued_commands(combat, row);
                let mut iter = commands.iter();
                if combat {
                    let exit = iter.next().unwrap();
                    assert_eq!(exit.kind, PLAY_ANIMATION);
                    assert_eq!(exit.ints, [111]);
                    assert!(exit.flag(3) && exit.silent);
                }
                if row != 0 {
                    let twitch = iter.next().unwrap();
                    assert_eq!(twitch.kind, PLAY_ANIMATION);
                    assert_eq!(twitch.ints, [row, -1, 1, 1, 0, 400]);
                    assert!(twitch.flag(7) && twitch.silent);
                }
                assert!(iter.next().is_none());
            }
        }
    }
}
