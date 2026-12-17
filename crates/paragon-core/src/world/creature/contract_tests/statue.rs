//! The creature's requirements: the statue byte (+0xC94) as a script sets it (`SetCreatureIsStatue`, case 0x282 of
//! `ScriptCommand::SetObjectProperty` 0x0066BE50, calling `CCCreature::SetIsStatue` 0x0069F4A0): what the creature
//! stops doing, and what it tells the host.

use super::*;
use crate::game::commands::{PLAY_ANIMATION, SHEATHING, WAIT};
use crate::scripting::commands::names::SET_CREATURE_IS_STATUE;

/// SetCreatureIsStatue of `o` to each of `values`, in order.
fn statue(w: &mut World, o: u32, values: &[i32]) {
    for &v in values {
        call(w, o, SET_CREATURE_IS_STATUE, &[O(o), I(v)]);
    }
}

/// The kinds of `c`'s command under way and of its queue, in order.
fn commands_of(w: &World, c: u32) -> (Option<i32>, Vec<i32>) {
    let o = w.orders(c).unwrap();
    (
        o.current.as_ref().map(|c| c.kind),
        o.commands.iter().map(|c| c.kind).collect(),
    )
}

/// SetIsStatue (0x0069F4A0) calls ClearAllCommands(1, 1) on each freeze, even a repeated one.
/// The current command always ends and only static queued commands survive (0x0073C985).
/// Thawing bypasses the clear (0x0069F4AF).
#[test]
fn freezing_a_creature_clears_its_commands_and_thawing_preserves_them() {
    for (case, before, value, current_static, after) in [
        ("first freeze", &[][..], 1, false, (None, vec![SHEATHING])),
        ("nonzero", &[], 7, false, (None, vec![SHEATHING])),
        ("static in progress", &[], 1, true, (None, vec![SHEATHING])),
        ("repeat freeze", &[1], 1, false, (None, vec![SHEATHING])),
        ("thaw", &[1], 0, false, (Some(PLAY_ANIMATION), vec![WAIT, SHEATHING])),
    ] {
        let (mut w, area) = world();
        let it = creature(&mut w, area, 0, Vec3::ZERO);
        statue(&mut w, it, before);
        doing(&mut w, it, PLAY_ANIMATION, current_static);
        queue_command(&mut w, it, WAIT);
        queue_static_command(&mut w, it, SHEATHING);
        statue(&mut w, it, &[value]);
        assert_eq!(commands_of(&w, it), after, "{case}");
    }
}

/// SetIsStatue (0x0069F4A0) pauses or resumes animation on every call. SetAnimationPaused
/// (0x0069F590) also disables or enables look-at on that creature.
#[test]
fn each_statue_change_tells_the_host_and_switches_look_at_in_order() {
    // (calls, freezes, look-at enabled)
    for (calls, freezes, look_at) in [
        (&[1][..], &[true][..], &[false][..]),
        (&[0], &[false], &[true]),
        (&[1, 0], &[true, false], &[false, true]),
        (&[1, 1], &[true, true], &[false, false]),
        (&[0, 1], &[false, true], &[true, false]),
    ] {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        statue(&mut w, c, calls);
        let changes = |values: &[bool]| values.iter().map(|&v| (c, v)).collect::<Vec<_>>();
        assert_eq!(statues_told(&w), changes(freezes), "{calls:?}");
        assert_eq!(crate::test_support::switches_written(&w), changes(look_at), "{calls:?}");
    }
    let (mut w, area) = world();
    let a = creature(&mut w, area, 0, Vec3::ZERO);
    let b = creature(&mut w, area, 0, Vec3::ZERO);
    statue(&mut w, a, &[1]);
    statue(&mut w, b, &[0]);
    assert_eq!(statues_told(&w), [(a, true), (b, false)]);
    assert_eq!(
        crate::test_support::switches_written(&w),
        crate::test_support::as_heard(&[(a, false), (b, true)])
    );
}

/// If SetCreatureIsStatue names an object that is no creature, then the creature shall never change it: its commands
/// kept, no byte, nothing queued for the host. [SetObjectProperty 0x0066BE50: the cast at 0x0066BEB8, the JZ at
/// 0x0066BEC2]
#[test]
fn a_statue_of_no_creature_changes_nothing() {
    let (mut w, area) = world();
    let p = placeable(&mut w, area, Vec3::ZERO);
    queue_command(&mut w, p, PLAY_ANIMATION);
    w.clear_look_at_writes();
    statue(&mut w, p, &[1, 0]);
    assert_eq!(commands_of(&w, p), (None, vec![PLAY_ANIMATION]));
    assert!(w.creature(p).is_none_or(|c| !c.statue.is_statue));
    assert!(statues_told(&w).is_empty() && crate::test_support::switches_written(&w).is_empty());
}
