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

/// When a script makes a creature a statue, the creature shall immediately end its command under way, a static one too,
/// and drop each queued command that is not static, whatever the byte held before. [SetIsStatue 0x0069F4A0:
/// ClearAllCommands(1, 1) 0x0073C930 at 0x0069F4B3, the static kept 0x0073C985, no read of +0xC94 before 0x0069F4AF]
#[test]
fn a_statue_ends_what_the_creature_was_doing() {
    struct Case {
        name: &'static str,
        before: &'static [i32],
        value: i32,
        under_way_static: bool,
    }
    let case = |name, before, value, under_way_static| Case {
        name,
        before,
        value,
        under_way_static,
    };
    let cases = [
        case("a creature made a statue", &[], 1, false),
        case("any int not 0", &[], 7, false),
        case("a static command under way ended too", &[], 1, true),
        case("a statue made one again: cleared again", &[1], 1, false),
    ];
    for c in cases {
        let (mut w, area) = world();
        let it = creature(&mut w, area, 0, Vec3::ZERO);
        statue(&mut w, it, c.before);
        doing(&mut w, it, PLAY_ANIMATION, c.under_way_static);
        queue_command(&mut w, it, WAIT);
        queue_static_command(&mut w, it, SHEATHING);
        statue(&mut w, it, &[c.value]);
        assert_eq!(commands_of(&w, it), (None, vec![SHEATHING]), "{}", c.name);
    }
}

/// When a script makes a statue a creature again, the creature shall immediately keep its command under way and its
/// queue. [SetIsStatue 0x0069F4A0: the JZ at 0x0069F4AF over ClearAllCommands]
#[test]
fn a_statue_made_a_creature_again_keeps_its_commands() {
    let (mut w, area) = world();
    let it = creature(&mut w, area, 0, Vec3::ZERO);
    statue(&mut w, it, &[1]);
    doing(&mut w, it, PLAY_ANIMATION, false);
    queue_command(&mut w, it, WAIT);
    statue(&mut w, it, &[0]);
    assert_eq!(commands_of(&w, it), (Some(PLAY_ANIMATION), vec![WAIT]));
}

/// When a script sets a creature's statue byte, the creature shall immediately queue the host one change a call, a
/// freeze for a statue and a thaw for a creature, in the order of the calls. [SetIsStatue 0x0069F4A0: pause 0x0069F4C9,
/// replay 0x0069F4F1, speed 0 0x0069F500; unpause 0x0069F515, speed 1 0x0069F524]
#[test]
fn each_statue_change_is_queued_for_the_host_in_order() {
    struct Case {
        name: &'static str,
        values: &'static [i32],
        changes: &'static [bool],
    }
    let case = |name, values, changes| Case { name, values, changes };
    let cases = [
        case("a statue: a freeze", &[1], &[true]),
        case("a creature again: a thaw", &[1, 0], &[true, false]),
        case("a statue again: a second freeze", &[1, 1], &[true, true]),
        case("a creature made a creature: a thaw", &[0], &[false]),
    ];
    for c in cases {
        let (mut w, area) = world();
        let it = creature(&mut w, area, 0, Vec3::ZERO);
        statue(&mut w, it, c.values);
        let changes: Vec<(u32, bool)> = c.changes.iter().map(|&s| (it, s)).collect();
        assert_eq!(statues_told(&w), changes, "{}", c.name);
    }
}

/// When a script sets a creature's statue byte, the creature shall immediately switch that creature's look-at for the
/// host, off for a statue and on for a creature, in the order of the calls. [SetIsStatue 0x0069F4A0 through slot 0x4C,
/// SetAnimationPaused 0x0069F590: LookAt::Disable 0x006C9E60 at 0x0069F5AC, LookAt::Enable 0x006CAB00 at 0x0069F5B6]
#[test]
fn a_statue_change_switches_the_look_at_in_order() {
    /// Which of the two creatures a call is on.
    #[derive(Clone, Copy)]
    enum Who {
        A,
        B,
    }
    struct Case {
        name: &'static str,
        calls: &'static [(Who, i32)],
        switches: &'static [(Who, bool)],
    }
    let case = |name, calls, switches| Case { name, calls, switches };
    let cases = [
        case("a statue: off", &[(Who::A, 1)], &[(Who::A, false)]),
        case("a creature: on", &[(Who::A, 0)], &[(Who::A, true)]),
        case(
            "on then off: off last",
            &[(Who::A, 0), (Who::A, 1)],
            &[(Who::A, true), (Who::A, false)],
        ),
        case(
            "each creature its own",
            &[(Who::A, 1), (Who::B, 0)],
            &[(Who::A, false), (Who::B, true)],
        ),
    ];
    for c in cases {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let b = creature(&mut w, area, 0, Vec3::ZERO);
        w.clear_look_at_writes();
        let id = |who| match who {
            Who::A => a,
            Who::B => b,
        };
        for &(who, v) in c.calls {
            statue(&mut w, id(who), &[v]);
        }
        let switches: Vec<(u32, bool)> = c.switches.iter().map(|&(who, on)| (id(who), on)).collect();
        assert_eq!(
            crate::test_support::switches_written(&w),
            crate::test_support::as_heard(&switches),
            "{}",
            c.name
        );
    }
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
