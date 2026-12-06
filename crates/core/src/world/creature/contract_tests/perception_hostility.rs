//! The creature's requirements: perception and hostility, the APPEAR announced again when a change of group or of group
//! hostility changes how two creatures stand (`OnGroupChanged` 0x006B8250, `RefreshPerceptionForGroupChange`
//! 0x0064B750, `QueuePerceivedOfGroup` 0x006B8470, the pending list +0xC28), and the hostility APPEAR carries.

use super::*;
use crate::scripting::commands::names::SET_REACTION_OVERRIDE;

const FRAME: [f32; 1] = [16.0];

/// Whether a creature is told another again.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Heard {
    Again,
    Not,
}

/// An override of 1 given to the perceiver before the change, or none.
#[derive(Clone, Copy, PartialEq)]
enum Override {
    None,
    OfOne,
}

/// The APPEARs told again (int 2 = 1) since the last look, taken for every creature at once: (to, of), in the order
/// told.
struct ToldAgain(Vec<(u32, u32)>);

impl ToldAgain {
    fn take(w: &mut World) -> Self {
        Self(
            crate::test_support::events(w)
                .into_iter()
                .filter(|e| e.1 == APPEAR && e.3.get(2) == Some(&1))
                .map(|e| (e.0, e.2))
                .collect(),
        )
    }

    /// Whom `to` was told again, in the order told.
    fn to(&self, to: u32) -> Vec<u32> {
        self.0.iter().filter(|e| e.0 == to).map(|e| e.1).collect()
    }
}

/// After a change of group hostility, perception shall queue in this order at the next update: APPEAR again (int 2 = 1)
/// for each one concerned, then the DISAPPEARs. [UpdatePerception 0x006B89B0: the pending list 0x006B8AAF, 0x006B8AB8,
/// then the lost walk 0x006B8B0A]
#[test]
fn a_change_of_hostility_is_announced_again_before_the_lost() {
    let (mut w, me, other, _) = three_perceiving(2);
    call(&mut w, me, SET_GROUP_HOSTILITY, &[I(0), I(2), I(1)]);
    set(&mut w, other, HEALTH, CURRENT, 0.0);
    frames(&mut w, &Sight::default(), &FRAME);
    let kinds: Vec<(i32, Vec<i32>)> = told(&mut w, me)
        .into_iter()
        .filter(|e| e.1 == other)
        .map(|e| (e.0, e.2))
        .collect();
    // DISAPPEAR carries no int: its hostility is its flag 0 (0x006B8BD4).
    assert_eq!(kinds, [(APPEAR, vec![1, 0, 1, 0]), (DISAPPEAR, vec![])]);
}

/// When a script gives a perceived creature a new group, perception shall tell it and each perceiver of its area the
/// other again at the next update, where the matrix's hostility changed. [ForScript_SetGroupId 0x006B8450,
/// OnGroupChanged 0x006B8250: its own 0x006B82F1-0x006B830D, the area's 0x006B83D5-0x006B841A, by GetGroupHostility
/// 0x0064B9A0 alone]
#[test]
fn a_new_group_is_announced_again_where_the_matrix_changes() {
    use Heard::*;
    // (case, the other's new group, an override on `me`, told again: me of the other, the other of me, the third of it)
    const CASES: [(&str, i32, Override, [Heard; 3]); 3] = [
        ("the group it has", 0, Override::None, [Not, Not, Not]),
        ("a group hostile to group 0", 1, Override::None, [Again, Again, Not]),
        ("group 5, an override of 1 aside", 5, Override::OfOne, [Not, Not, Not]),
    ];
    for (name, group, over, [mine, its, thirds]) in CASES {
        let (mut w, me, other, third) = three_perceiving(0);
        if over == Override::OfOne {
            call(&mut w, me, SET_REACTION_OVERRIDE, &[O(me), I(1)]);
        }
        call(&mut w, other, SET_GROUP_ID, &[O(other), I(group)]);
        frames(&mut w, &Sight::default(), &FRAME);
        let again = ToldAgain::take(&mut w);
        let heard = |yes: bool| if yes { Again } else { Not };
        assert_eq!(heard(again.to(me).contains(&other)), mine, "{name}");
        assert_eq!(heard(again.to(other).contains(&me)), its, "{name}");
        assert_eq!(heard(again.to(third).contains(&other)), thirds, "{name}");
    }
}

/// When a creature's group changes, perception shall at its next update announce those it perceives again in this
/// order: ascending id, whatever the order they were taken in. [OnGroupChanged 0x006B8250, its set's walk 0x006B82B7,
/// 0x006B8336]
#[test]
fn a_creature_announces_its_own_again_in_ascending_id() {
    let (mut w, area) = world();
    let other = creature(&mut w, area, 0, Vec3::ZERO);
    let low = creature(&mut w, area, 0, Vec3::new(50.0, 0.0, 0.0));
    let high = creature(&mut w, area, 2, Vec3::new(5.0, 0.0, 0.0));
    perception_range(&mut w, other, 10.0);
    assert!(low < high, "fixture: the ids");
    frames(&mut w, &Sight::default(), &FRAME);
    w.place_mut(low).unwrap().position = Vec3::new(0.0, 5.0, 0.0);
    frames(&mut w, &Sight::default(), &FRAME);
    told(&mut w, other);
    // Groups 0 and 2 are each hostile to 1 and not to 0.
    call(&mut w, other, SET_GROUP_ID, &[O(other), I(1)]);
    frames(&mut w, &Sight::default(), &FRAME);
    let again = ToldAgain::take(&mut w);
    assert_eq!(again.to(other), [low, high]);
}

/// When a creature in no area is given a new group, perception shall immediately put on its own pending list each
/// creature it perceives whose hostility changed, and walk no area's perceivers. [OnGroupChanged 0x006B8250: its own
/// walk 0x006B82B7-0x006B8336, made before `GetArea` and whatever it answers; the area's walk only for an area, 0x006B8352]
#[test]
fn a_creature_in_no_area_still_queues_its_own_on_a_new_group() {
    let (mut w, area) = world();
    let lost = w.add(ObjectType::Creature, "lost", "", OBJECT_INVALID, Vec3::ZERO);
    w.standing_mut(lost).unwrap().allegiance.group = 0;
    let other = creature(&mut w, area, 0, Vec3::ZERO);
    w.creature_data_mut(lost).perception.insert(other);
    w.creature_data_mut(other).perception.insert(lost);
    // Group 1 is hostile to the other's 0, the lost one's own 0 is not.
    call(&mut w, lost, SET_GROUP_ID, &[O(lost), I(1)]);
    assert_eq!(w.creature(lost).unwrap().perception.pending(), [other], "its own walk");
    assert!(
        w.creature(other).unwrap().perception.pending().is_empty(),
        "no area: no perceiver told"
    );
}

/// When a creature's group changes twice before an update, perception shall tell each creature concerned the other
/// again twice at the next update. [the pending list's push_back with no contains check, 0x006B8326, 0x006B841A]
#[test]
fn a_change_made_twice_is_announced_again_twice() {
    let (mut w, me, other, _) = three_perceiving(0);
    call(&mut w, other, SET_GROUP_ID, &[O(other), I(1)]);
    call(&mut w, other, SET_GROUP_ID, &[O(other), I(0)]);
    frames(&mut w, &Sight::default(), &FRAME);
    let again = ToldAgain::take(&mut w);
    assert_eq!(again.to(me), [other, other]);
    assert_eq!(again.to(other), [me, me]);
}

/// When a script changes groups A and B's hostility, perception shall tell each creature of A in the controlled
/// creature's area again at its next update those it perceives of B, and B's of A. [SetGroupHostility 0x0064C060:
/// nothing for a group with itself or the value held, the raw int compared; RefreshPerceptionForGroupChange 0x0064B750:
/// 0x0064B7DC, 0x0064B7E3, 0x0064B7E5; QueuePerceivedOfGroup 0x006B8470]
#[test]
fn a_group_hostility_change_is_announced_again_between_the_two_groups() {
    // (case, the other's group, SetGroupHostility's groups and value, how often each is told again: me of the other, the
    // other of me, the third of either)
    const CASES: [(&str, i32, [i32; 3], usize, usize, usize); 5] = [
        ("between groups 0 and 2", 2, [0, 2, 1], 1, 1, 0),
        ("the groups the other way round", 2, [2, 0, 1], 1, 1, 0),
        ("a group with itself", 0, [0, 0, 1], 0, 0, 0),
        ("a value of 2, which is not hostile", 2, [0, 2, 2], 1, 1, 0),
        ("groups no creature here has", 2, [7, 8, 1], 0, 0, 0),
    ];
    for (name, group, [a, b, value], mine, its, thirds) in CASES {
        let (mut w, me, other, third) = three_perceiving(group);
        call(&mut w, me, SET_GROUP_HOSTILITY, &[I(a), I(b), I(value)]);
        frames(&mut w, &Sight::default(), &FRAME);
        let again = ToldAgain::take(&mut w);
        assert_eq!(again.to(me).iter().filter(|&&o| o == other).count(), mine, "{name}");
        assert_eq!(again.to(other).iter().filter(|&&o| o == me).count(), its, "{name}");
        assert_eq!(again.to(third).len(), thirds, "{name}");
    }
}

/// When a script changes a group hostility twice before an update, perception shall tell each one concerned again twice
/// at the next update; with nobody controlled, none. [RefreshPerceptionForGroupChange 0x0064B750: the controlled
/// creature 0x0064B75D; QueuePerceivedOfGroup's push_back 0x006B84CF]
#[test]
fn each_group_hostility_change_is_announced_again() {
    let (mut w, me, other, _) = three_perceiving(2);
    call(&mut w, me, SET_GROUP_HOSTILITY, &[I(0), I(2), I(1)]);
    call(&mut w, me, SET_GROUP_HOSTILITY, &[I(0), I(2), I(0)]);
    frames(&mut w, &Sight::default(), &FRAME);
    let again = ToldAgain::take(&mut w);
    assert_eq!(again.to(me), [other, other]);
    let (mut w, me, _, _) = three_perceiving(2);
    control_none(&mut w);
    call(&mut w, me, SET_GROUP_HOSTILITY, &[I(0), I(2), I(1)]);
    frames(&mut w, &Sight::default(), &FRAME);
    let again = ToldAgain::take(&mut w);
    assert!(again.to(me).is_empty(), "nobody controlled");
}

/// When a script sets a reaction override, perception shall never tell anyone again for it. [SetReactionOverride
/// 0x0065BB70 queues nothing]
#[test]
fn a_reaction_override_is_announced_to_no_one() {
    let (mut w, me, other, _) = three_perceiving(1);
    call(&mut w, me, SET_REACTION_OVERRIDE, &[O(other), I(0)]);
    frames(&mut w, &Sight::default(), &[16.0, 16.0]);
    let again = ToldAgain::take(&mut w);
    assert!(again.to(me).is_empty() && again.to(other).is_empty());
}

/// When a creature first perceives another, perception shall immediately queue APPEAR with int 0 the hostility: between
/// two groups an override on either side decides (1 hostile), else the matrix. [SendPerceptionAppear 0x006AFDAE;
/// IsObjectHostile 0x006A2B80 to 0x0064BB40]
#[test]
fn appear_carries_the_perceivers_hostility() {
    // (case, the other's group, an override on `me`, an override on the other, int 0)
    const CASES: [(&str, i32, Option<i32>, Option<i32>, i32); 6] = [
        ("a hostile group", 1, None, None, 1),
        ("a friendly group", 5, None, None, 0),
        ("a hostile group, the perceiver's override 0", 1, Some(0), None, 0),
        ("a friendly group, the other's override 1", 5, None, Some(1), 1),
        ("a friendly group, the other's override 2", 5, None, Some(2), 0),
        ("its own group, the other's override 1", 0, None, Some(1), 0),
    ];
    for (name, group, mine, theirs, hostile) in CASES {
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::ZERO);
        let other = creature(&mut w, area, group, Vec3::new(5.0, 0.0, 0.0));
        perception_range(&mut w, me, 10.0);
        for (c, over) in [(me, mine), (other, theirs)] {
            if let Some(v) = over {
                call(&mut w, me, SET_REACTION_OVERRIDE, &[O(c), I(v)]);
            }
        }
        frames(&mut w, &Sight::default(), &FRAME);
        let ints: Vec<i32> = told(&mut w, me)
            .into_iter()
            .filter(|e| e.0 == APPEAR && e.1 == other)
            .map(|e| e.2[0])
            .collect();
        assert_eq!(ints, [hostile], "{name}");
    }
}

/// The interface's IsHostile of `c` (+0x4E8).
fn is_hostile(w: &World, c: u32) -> Option<i32> {
    Some(i32::from(w.creature_data(c).hostility.is_hostile))
}

/// When a creature's group, or its group's hostility to the party's, changes, perception shall immediately cache
/// IsHostile as the party's hostility to it, its override counted at the latter. [OnGroupChanged 0x006B8250:
/// 0x006B827E-0x006B82A1; QueuePerceivedOfGroup 0x006B84F0, 0x006B8531 with IsCreatureHostileToGroup 0x0064B9E0]
#[test]
fn the_interfaces_is_hostile_follows_the_partys_hostility() {
    let (mut w, me, other, _) = three_perceiving(0);
    call(&mut w, other, SET_GROUP_ID, &[O(other), I(1)]);
    assert_eq!(is_hostile(&w, other), Some(1), "to group 1");
    call(&mut w, other, SET_GROUP_ID, &[O(other), I(0)]);
    assert_eq!(is_hostile(&w, other), Some(0), "to the party's group");
    call(&mut w, other, SET_GROUP_ID, &[O(other), I(2)]);
    call(&mut w, me, SET_REACTION_OVERRIDE, &[O(other), I(1)]);
    call(&mut w, me, SET_GROUP_HOSTILITY, &[I(0), I(2), I(2)]);
    assert_eq!(
        is_hostile(&w, other),
        Some(1),
        "the override of 1 counted, the matrix not hostile"
    );
    call(&mut w, me, SET_REACTION_OVERRIDE, &[O(other), I(0)]);
    call(&mut w, me, SET_GROUP_HOSTILITY, &[I(0), I(2), I(1)]);
    assert_eq!(
        is_hostile(&w, other),
        Some(0),
        "the override of 0 beats the hostile matrix"
    );
}

/// When a handler at a creature's turn changes its group, perception shall tell a creature whose turn comes later in
/// the same frame at that turn, and the first at its next frame's turn. [StepCommands 0x0073D320 runs COMMAND_COMPLETE
/// at its step's head; World_Update 0x0064B010 runs each creature whole in turn; ForScript_SetGroupId 0x006B8450]
#[test]
fn a_change_in_an_earlier_turn_is_announced_by_a_later_turn_of_the_same_frame() {
    use crate::scripting::machine::{Op, Script};
    struct Handler(std::sync::Arc<Script>);
    impl crate::scripting::events::Scripts for Handler {
        fn load(&mut self, name: &str) -> Option<std::sync::Arc<Script>> {
            (name == "a_handler").then(|| self.0.clone())
        }
    }
    let (mut w, area) = world();
    let b = creature(&mut w, area, 0, Vec3::ZERO);
    let a = creature(&mut w, area, 0, Vec3::new(5.0, 0.0, 0.0));
    perception_range(&mut w, b, 10.0);
    perception_range(&mut w, a, 10.0);
    // A's turn comes before B's: the higher AI level first.
    crate::ai::ai_level::store_ai_level(&mut w, a, 4);
    crate::ai::ai_level::store_ai_level(&mut w, b, 3);
    w.script_state_mut(a).unwrap().script = "a_handler".into();
    fn frame<'a>(w: &'a mut World, scripts: Option<&'a mut (dyn crate::scripting::events::Scripts + 'a)>) {
        let mut f = crate::scripting::delivery::functions(w);
        f.game.scripts = scripts;
        update_creatures(&mut f, 16.0, false, &Sight::default(), &mut |_, _| {});
    }
    frame(&mut w, None);
    assert!(perceives(&mut w, b, a) && perceives(&mut w, a, b));
    call(&mut w, b, SET_GROUP_HOSTILITY, &[I(0), I(2), I(1)]);
    told(&mut w, a);
    told(&mut w, b);
    // A's WAIT finished at an earlier step; its handler: SetGroupId(A, 2).
    queue_command(&mut w, a, crate::game::commands::WAIT);
    w.start_next(a, &crate::game::NoTables);
    w.complete(&crate::game::NoTables, a, crate::game::commands::SUCCESSFUL);
    let ops = vec![
        Op::Const(I(2)),
        Op::Const(O(a)),
        Op::Action {
            command: SET_GROUP_ID,
            args: 2,
        },
        Op::Retn,
    ];
    let handler = Handler(std::sync::Arc::new(Script::assemble("a_handler", ops)));
    let installed = crate::test_support::install_scripts(&mut w, handler, None);
    frame(&mut w, Some(&mut installed.scripts()));
    let again = ToldAgain::take(&mut w);
    assert_eq!(again.to(b), [a], "B's later turn");
    assert!(again.to(a).is_empty(), "A's turn came first");
}
