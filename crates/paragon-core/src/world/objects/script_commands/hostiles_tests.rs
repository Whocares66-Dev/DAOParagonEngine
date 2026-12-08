//! `GameModeDialog::ReactivateHostiles` (0x0068F7A0), from dialogue mode's leave (0x006910D0): the objects the
//! conversation's begin deactivated (`DeactivateHostiles` 0x0068F6B0, at its first shown line) activated again, through
//! the mode switch as the game runs it.
//!
//! `GameModeDialog::DeactivateHostiles` (0x0068F6B0), from `BeginConversation` (0x006913E0): over `ClientAIMaster`'s id
//! list, each creature alive, cached hostile and active is deactivated (slot 0x140 with 0) and put on the +0x1B8 list.

use crate::gui::GameMode;
use crate::math::Vec3;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// A world whose controlled creature is in an area, and the area.
fn scene() -> (World, u32) {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "area", "area", w.module(), Vec3::ZERO);
    let hero = w.add(ObjectType::Creature, "hero", "hero", area, Vec3::new(500.0, 500.0, 0.0));
    crate::game::party::selection::select(&mut crate::scripting::delivery::functions(&mut w).game, hero, false);
    (w, area)
}

/// A living creature of `group` in `area`, its hostility cached as its grouping writes it (group 1 hostile to the
/// party's, group 2 not).
fn grouped(w: &mut World, area: u32, group: i32) -> u32 {
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    w.standing_mut(c).unwrap().allegiance.group = group;
    crate::game::combat::perception::cache_hostility(w, c);
    w.set_dead_for_test(c, false);
    c
}

fn active(w: &World, o: u32) -> bool {
    w.activity(o).unwrap().active
}

/// `DeactivateHostiles` over a game with no tables.
fn deactivate(w: &mut World) {
    super::deactivate_hostiles(&mut crate::scripting::delivery::functions(w).game);
}

/// `ReactivateHostiles` over a game with no tables.
fn reactivate(w: &mut World) {
    super::reactivate_hostiles(&mut crate::scripting::delivery::functions(w).game);
}

/// While the dialogue mode is entered and its conversation has shown no line, the hostiles shall stay active, and
/// the mode's leave shall activate none: only a conversation that begins (its first shown line) makes them
/// inactive. [GameModeDialog::Enter 0x0068FE40 has no call of DeactivateHostiles 0x0068F6B0, whose one caller is
/// BeginConversation 0x006913E0; Leave 0x006910D0 reactivates under the began byte]
#[test]
fn a_dialogue_mode_whose_conversation_shows_no_line_deactivates_no_hostile() {
    let (mut w, area) = scene();
    let hostile = grouped(&mut w, area, 1);
    w.ask_and_take(GameMode::Dialog, true);
    assert!(active(&w, hostile));
    w.set_active(hostile, false);
    w.leave_dialogue();
    assert!(
        !active(&w, hostile),
        "made inactive by another cause: the leave lists and activates none"
    );
}

/// Slot +0x140 with 1 (0x0068F800) for each listed object that exists, with no test of its death: one that died
/// during the conversation is activated as one alive.
#[test]
fn reactivate_hostiles_0x0068f7a0_activates_each_listed_object_dead_or_alive() {
    let (mut w, area) = scene();
    let alive = grouped(&mut w, area, 1);
    let dying = grouped(&mut w, area, 1);
    w.ask_and_take(GameMode::Dialog, true);
    deactivate(&mut w);
    assert!(!active(&w, alive) && !active(&w, dying));
    w.set_dead_for_test(dying, true);
    w.leave_dialogue();
    assert!(active(&w, alive));
    assert!(active(&w, dying));
}

/// An id that resolves to no object any more (`GetObjectById` null, the JZ at 0x0068F7F4) is skipped and the walk
/// goes on: the listed object after it is activated.
#[test]
fn reactivate_hostiles_0x0068f7a0_skips_an_object_gone_and_goes_on() {
    let (mut w, area) = scene();
    let gone = grouped(&mut w, area, 1);
    let kept = grouped(&mut w, area, 1);
    w.ask_and_take(GameMode::Dialog, true);
    deactivate(&mut w);
    assert!(!active(&w, gone) && !active(&w, kept));
    crate::world::destroy::queue(&mut w, gone, 0);
    w.destroy_due();
    assert!(w.get(gone).is_none());
    w.leave_dialogue();
    assert!(w.get(gone).is_none());
    assert!(active(&w, kept));
}

/// The list is emptied after the walk (0x005198D0 with 0 at 0x0068F80F): an object it held, made inactive again by
/// another cause after the leave, is not activated by a second walk.
#[test]
fn reactivate_hostiles_0x0068f7a0_empties_the_list() {
    let (mut w, area) = scene();
    let c = grouped(&mut w, area, 1);
    w.ask_and_take(GameMode::Dialog, true);
    deactivate(&mut w);
    w.leave_dialogue();
    assert!(active(&w, c));
    w.set_active(c, false);
    reactivate(&mut w);
    assert!(!active(&w, c));
}

/// The walk is the list's order, index 0 upward (ESI from 0 at 0x0068F7BF, stepped at 0x0068F804): the order the
/// enter listed the objects in, so each is activated, and its effects resumed inside its `SetActive`, in that
/// order.
#[test]
fn reactivate_hostiles_0x0068f7a0_activates_in_the_lists_order() {
    use crate::game::effects::visuals::VisualOrder;
    let (mut w, area) = scene();
    let listed = [
        grouped(&mut w, area, 1),
        grouped(&mut w, area, 1),
        grouped(&mut w, area, 1),
    ];
    w.ask_and_take(GameMode::Dialog, true);
    deactivate(&mut w);
    assert!(listed.iter().all(|&c| !active(&w, c)));
    w.visuals_mut().take(|o| matches!(o, VisualOrder::Activity(_)));
    w.leave_dialogue();
    let activated: Vec<u32> = w
        .visuals()
        .activity()
        .iter()
        .filter(|a| a.active && listed.contains(&a.object))
        .map(|a| a.object)
        .collect();
    assert_eq!(activated, listed);
}

/// Only the listed objects are activated: one made inactive during the conversation by another cause, not on the
/// list, stays inactive when the mode is left.
#[test]
fn reactivate_hostiles_0x0068f7a0_leaves_an_object_not_listed_inactive() {
    let (mut w, area) = scene();
    let hostile = grouped(&mut w, area, 1);
    let friend = grouped(&mut w, area, 2);
    w.ask_and_take(GameMode::Dialog, true);
    deactivate(&mut w);
    assert!(active(&w, friend), "a friend is not deactivated, so not listed");
    w.set_active(friend, false);
    w.leave_dialogue();
    assert!(active(&w, hostile));
    assert!(!active(&w, friend));
}

/// Alive (0x0068F734), cached hostile (0x0068F74C) and active (0x0068F75B): slot 0x140 with 0 (0x0068F769) and the
/// id pushed on +0x1B8 (0x0068F782).
#[test]
fn deactivate_hostiles_0x0068f6b0_deactivates_and_lists_a_living_active_hostile() {
    let (mut w, area) = scene();
    let c = grouped(&mut w, area, 1);
    assert!(w.creature_data(c).hostility.is_hostile);
    w.ask_and_take(GameMode::Dialog, true);
    deactivate(&mut w);
    assert!(!active(&w, c));
    assert_eq!(w.deactivated_dialog_objects().0, [c]);
}

/// The byte read is the cached IsHostile (+0x4E8, JZ at 0x0068F74C): a creature grouped friendly and then made
/// hostile in the matrix, its cache not refreshed, stays active and unlisted.
#[test]
fn deactivate_hostiles_0x0068f6b0_reads_the_cached_hostility_not_the_matrix() {
    let (mut w, area) = scene();
    let friend = grouped(&mut w, area, 2);
    w.set_group_hostility(0, 2, 1);
    assert!(!w.creature_data(friend).hostility.is_hostile);
    deactivate(&mut w);
    assert!(active(&w, friend));
    assert!(w.deactivated_dialog_objects().0.is_empty());
}

/// IsDead (slot 0x1D0) nonzero, the JNZ at 0x0068F734: a dead hostile is left active and unlisted.
#[test]
fn deactivate_hostiles_0x0068f6b0_skips_a_dead_hostile() {
    let (mut w, area) = scene();
    let dead = grouped(&mut w, area, 1);
    w.set_dead_for_test(dead, true);
    deactivate(&mut w);
    assert!(active(&w, dead));
    assert!(w.deactivated_dialog_objects().0.is_empty());
}

/// `CCObject::IsActive` false (JZ at 0x0068F75B): a hostile already inactive, or active with a deactivation
/// pending, is not deactivated again nor listed; the pending mark stays.
#[test]
fn deactivate_hostiles_0x0068f6b0_skips_a_hostile_not_active() {
    let (mut w, area) = scene();
    let inactive = grouped(&mut w, area, 1);
    let pending = grouped(&mut w, area, 1);
    w.set_active(inactive, false);
    w.activity_mut(pending).unwrap().deactivating = true;
    deactivate(&mut w);
    assert!(w.deactivated_dialog_objects().0.is_empty());
    assert!(!active(&w, inactive));
    let p = w.activity(pending).unwrap();
    assert!(p.active && p.deactivating);
}

/// Slot 0x10 null for what is not a creature (JZ at 0x0068F71B): a placeable carrying the hostile byte is left
/// alone.
#[test]
fn deactivate_hostiles_0x0068f6b0_skips_an_object_not_a_creature() {
    let (mut w, area) = scene();
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let c = grouped(&mut w, area, 1);
    deactivate(&mut w);
    assert!(active(&w, p));
    assert_eq!(w.deactivated_dialog_objects().0, [c], "the walk goes on past it");
}

/// The push follows slot 0x140 whatever it did: a hostile party member, kept active by `SetActive`'s party
/// exception, is listed all the same.
#[test]
fn deactivate_hostiles_0x0068f6b0_lists_a_party_member_it_could_not_deactivate() {
    let (mut w, area) = scene();
    let ally = grouped(&mut w, area, 1);
    crate::game::party::membership::set_follower_state(&mut w, ally, crate::game::party::membership::ACTIVE);
    // Joining put it in the party's group; a script's SetGroupId after makes it hostile again.
    w.standing_mut(ally).unwrap().allegiance.group = 1;
    crate::game::combat::perception::cache_hostility(&mut w, ally);
    deactivate(&mut w);
    assert!(active(&w, ally));
    assert_eq!(w.deactivated_dialog_objects().0, [ally]);
}

/// The walk is `ClientAIMaster`'s order (GetNext 0x0071C190), not the ids'; each push appends after what the list
/// holds, which is not emptied here.
#[test]
fn deactivate_hostiles_0x0068f6b0_lists_in_the_masters_order_after_what_is_held() {
    let (mut w, area) = scene();
    let a = grouped(&mut w, area, 1);
    let b = grouped(&mut w, area, 1);
    let c = grouped(&mut w, area, 1);
    w.visible_objects_mut().0.retain(|&v| v != a);
    w.visible_objects_mut().0.push(a);
    deactivate(&mut w);
    assert_eq!(w.deactivated_dialog_objects().0, [b, c, a]);
    let d = grouped(&mut w, area, 1);
    deactivate(&mut w);
    assert_eq!(w.deactivated_dialog_objects().0, [b, c, a, d]);
}

/// Only `ClientAIMaster`'s list (app+0xC4) is walked: a hostile not on it stays active and unlisted.
#[test]
fn deactivate_hostiles_0x0068f6b0_walks_only_the_masters_list() {
    let (mut w, area) = scene();
    let off = grouped(&mut w, area, 1);
    w.visible_objects_mut().0.retain(|&v| v != off);
    deactivate(&mut w);
    assert!(active(&w, off));
    assert!(w.deactivated_dialog_objects().0.is_empty());
}
