//! The idle twitch's countdown, as `CCCreature::ResetTwitchCountdown` (0x006A59D0) sets it (DAOLib dev/ANIMATION.md 1.2).
//!
//! The countdown (+0x7E0, milliseconds) is `v + rand() % ftol(v * 0.5) + initial`, `v` a `globals.gda` row's `Value`: the
//! GUI game mode's row 15 (`IDLE_TIME_GUI_MS`) whoever the creature is, else a party member's row 12, a creature hostile
//! to the controlled one's row 13 and any other's row 14. It is set at the creature's load (`CCCreature::OnCreated`,
//! 0x006C2118, with [`load_offset_ms`]), at every command's end (`EndShared` 0x00746900, initial 0) and when it has run out
//! (`CCCreature::UpdateIdleTwitch` 0x006AB6E0 at 0x006AB8E0, initial 0, on every path out of the expired countdown).

use crate::commands::{CommandData, PLAY_ANIMATION};
use crate::interface::GameMode;

/// `IDLE_TIME_PARTY_MEMBERS_MS`, `IDLE_TIME_HOSTILES_MS`, `IDLE_TIME_FRIENDLIES_MS` and `IDLE_TIME_GUI_MS`, globals.gda
/// rows 12 to 15 (12000, 6000, 10000, 5000 in the shipped table).
pub const PARTY_MS: i32 = 12_000;
pub const HOSTILE_MS: i32 = 6_000;
pub const FRIENDLY_MS: i32 = 10_000;
pub const GUI_MS: i32 = 5_000;

/// The row's value the countdown starts from: mode 3 (GUI) first, then party membership, then hostility to the
/// controlled creature (0x006A5A02 to 0x006A5A77).
pub fn base_ms(mode: GameMode, in_party: bool, hostile_to_controlled: bool) -> i32 {
    if mode == GameMode::Gui {
        GUI_MS
    } else if in_party {
        PARTY_MS
    } else if hostile_to_controlled {
        HOSTILE_MS
    } else {
        FRIENDLY_MS
    }
}

/// `v + rand() % ftol(v * 0.5) + initial`; a row that is not above 0 gives `initial` alone. `rand` is the draw.
pub fn countdown_ms(base: i32, rand: u32, initial: i32) -> i32 {
    let spread = (base as f32 * 0.5) as i32;
    if base > 0 && spread > 0 {
        base + (rand % spread as u32) as i32 + initial
    } else {
        initial + base.max(0)
    }
}

/// The `initial` of a creature's load (0x006C2118): `rand() % 5000` for one not hostile to the controlled creature, so
/// the friendlies of an area do not twitch together; the hostile row's value, negated (-6000), for a hostile, so a
/// spawned hostile twitches within 0 to 3 s.
pub fn load_offset_ms(hostile_to_controlled: bool, rand: u32) -> i32 {
    if hostile_to_controlled {
        -HOSTILE_MS
    } else {
        (rand % 5000) as i32
    }
}

/// abi_base, the abilities' table (`CRules::GetString(1, ...)`, 0x0071A530).
pub const ABILITIES_TABLE: i32 = 1;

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

/// What an expired countdown queues for a creature that passes `UpdateIdleTwitch`'s tests (0x006AB7E2 to 0x006AB8C5), at
/// the back of its queue, in order:
/// - while the combat trees are on (the mover's byte +0xF9, creature +0xB29, which `SetCombatTrees` sets through
///   `MovementController::SetCombatSpeed` 0xA631D0), a PlayAnimation 111 `unarmed_exit` with flag 3 set;
/// - the twitch, `PickPauseTwitchAnimation` (0x006A01E0) giving row 640 + `pick` % 5 in the explore, combat and GUI modes
///   and 0 (nothing queued) in any other: a PlayAnimation with int 2 (nLoops) -1, int 5 (the lead) 400 ms, flag 4 (play
///   next) and flag 7 (interruptible) set. Here the commands' ints are [animation, nLoops, play next, blend in, next,
///   lead] (`PlayingAnimation::new`).
pub fn queued_commands(combat_trees: bool, mode: GameMode, pick: u32) -> Vec<CommandData> {
    let mut queued = Vec::new();
    if combat_trees {
        let mut flags = vec![false; 4];
        flags[3] = true;
        queued.push(CommandData {
            kind: PLAY_ANIMATION,
            ints: vec![UNARMED_EXIT],
            flags,
            ..CommandData::default()
        });
    }
    if matches!(mode, GameMode::Explore | GameMode::Combat | GameMode::Gui) {
        let mut flags = vec![false; 8];
        flags[crate::commands::queue::PLAY_INTERRUPTIBLE_FLAG] = true;
        queued.push(CommandData {
            kind: PLAY_ANIMATION,
            ints: vec![TWITCH_FIRST + (pick % 5) as i32, -1, 1, 1, 0, 400],
            flags,
            ..CommandData::default()
        });
    }
    queued
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The wait is never shorter than its row and never longer than half again (0x006A59D0), for every kind of creature.
    #[test]
    fn a_countdown_is_its_row_plus_up_to_half_again() {
        for rand in [0, 1, 4_999, 32_767, u32::MAX] {
            for (mode, party, hostile) in [
                (GameMode::Explore, true, false),
                (GameMode::Explore, false, true),
                (GameMode::Combat, false, false),
                (GameMode::Gui, false, false),
            ] {
                let base = base_ms(mode, party, hostile);
                let t = countdown_ms(base, rand, 0);
                assert!(t >= base && t < base + base / 2, "{mode:?} {party} {hostile}: {t}");
            }
        }
    }

    /// The GUI mode shortens everyone's wait, a party member's included; out of it a party member waits longest and a
    /// hostile shortest.
    #[test]
    fn the_gui_mode_overrides_who_the_creature_is() {
        assert_eq!(base_ms(GameMode::Gui, true, false), GUI_MS);
        assert_eq!(base_ms(GameMode::Gui, false, true), GUI_MS);
        assert!(base_ms(GameMode::Explore, true, true) > base_ms(GameMode::Explore, false, false));
        assert!(base_ms(GameMode::Explore, false, false) > base_ms(GameMode::Explore, false, true));
    }

    /// A hostile that has just loaded is due within 0 to 3 s (its first wait less its own row), a friendly later than a
    /// plain wait by up to 5 s, so the area's friendlies are staggered (0x006C2118).
    #[test]
    fn a_load_staggers_the_friendlies_and_hurries_the_hostiles() {
        let hostile = countdown_ms(HOSTILE_MS, 2_999, load_offset_ms(true, 123));
        assert!((0..3_000).contains(&hostile), "{hostile}");
        let a = countdown_ms(FRIENDLY_MS, 0, load_offset_ms(false, 0));
        let b = countdown_ms(FRIENDLY_MS, 0, load_offset_ms(false, 4_999));
        assert_eq!(b - a, 4_999);
    }

    /// An ability with a blend tree stops the twitch; one with none, or no active ability, does not (0x0071A530).
    #[test]
    fn only_an_active_ability_with_a_blend_tree_stops_the_twitch() {
        let tree = |a: i32| (a == 7).then(|| "x.anb".to_string()).or(Some(String::new()));
        assert!(has_blend_tree_ability(&[3, 7], tree));
        assert!(!has_blend_tree_ability(&[3, 4], tree));
        assert!(!has_blend_tree_ability(&[], tree));
    }

    /// The twitch is one of the five rows, a one-shot that gives way to a clear and ends once its play-next step starts;
    /// it is queued only in the modes that have one; and a creature still in its combat trees first plays the unarmed exit
    /// (0x006AB7E2 to 0x006AB8C5, 0x006A01E0).
    #[test]
    fn a_twitch_is_queued_in_its_modes_after_the_unarmed_exit_where_the_combat_trees_are_on() {
        for pick in 0..40 {
            let q = queued_commands(false, GameMode::Explore, pick);
            assert_eq!(q.len(), 1);
            assert!((640..645).contains(&q[0].ints[0]));
            assert!(q[0].flag(crate::commands::queue::PLAY_INTERRUPTIBLE_FLAG));
            assert_eq!(q[0].ints[1], -1);
        }
        let q = queued_commands(true, GameMode::Gui, 3);
        assert_eq!(q.iter().map(|c| c.ints[0]).collect::<Vec<_>>(), [UNARMED_EXIT, 643]);
        for mode in [GameMode::Dead, GameMode::Dialog, GameMode::Cutscene, GameMode::Invalid] {
            assert!(queued_commands(false, mode, 0).is_empty());
        }
    }

    /// A row at 0 or less gives no wait of its own: the offset alone (the function's other branch).
    #[test]
    fn a_row_not_above_zero_waits_only_the_offset() {
        assert_eq!(countdown_ms(0, 77, 250), 250);
    }
}
