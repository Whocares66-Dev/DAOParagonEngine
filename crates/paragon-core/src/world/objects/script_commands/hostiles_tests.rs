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
    w.set_group_id(c, group);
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

/// BeginConversation (0x006913E0) sets began after deactivating the hostiles.
/// Leave (0x006910D0) reactivates the list only for a conversation that began.
fn begin_dialogue(w: &mut World) {
    w.ask_and_take(GameMode::Dialog, true);
    deactivate(w);
    w.mode_states_mut().dialog.began = true;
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

/// An id that resolves to no object any more (`GetObjectById` null, the JZ at 0x0068F7F4) is skipped and the walk
/// goes on: the listed object after it is activated.
#[test]
fn reactivate_hostiles_0x0068f7a0_skips_an_object_gone_and_goes_on() {
    let (mut w, area) = scene();
    let gone = grouped(&mut w, area, 1);
    let kept = grouped(&mut w, area, 1);
    begin_dialogue(&mut w);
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
    begin_dialogue(&mut w);
    assert!(!active(&w, c));
    w.leave_dialogue();
    assert!(active(&w, c));
    w.set_active(c, false);
    super::reactivate_hostiles(&mut crate::scripting::delivery::functions(&mut w).game);
    assert!(!active(&w, c));
}

/// DeactivateHostiles (0x0068F6B0) appends in ClientAIMaster order. ReactivateHostiles
/// (0x0068F7A0) follows that order as it resumes effects on leaving dialogue.
#[test]
fn dialogue_appends_and_reactivates_hostiles_in_the_masters_order() {
    use crate::game::effects::visuals::VisualOrder;
    let (mut w, area) = scene();
    let a = grouped(&mut w, area, 1);
    let b = grouped(&mut w, area, 1);
    let c = grouped(&mut w, area, 1);
    // Put a at the end so an ascending id walk would give a different order.
    w.visible_objects_mut().0.retain(|&id| id != a);
    w.visible_objects_mut().0.push(a);
    begin_dialogue(&mut w);
    assert_eq!(w.deactivated_dialog_objects().0, [b, c, a]);
    let d = grouped(&mut w, area, 1);
    deactivate(&mut w);
    let listed = [b, c, a, d];
    assert_eq!(w.deactivated_dialog_objects().0, listed);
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
    begin_dialogue(&mut w);
    assert!(!active(&w, hostile));
    assert!(active(&w, friend), "a friend is not deactivated, so not listed");
    w.set_active(friend, false);
    w.leave_dialogue();
    assert!(active(&w, hostile));
    assert!(!active(&w, friend));
}

/// The byte read is the cached IsHostile (+0x4E8, JZ at 0x0068F74C): a creature grouped friendly and then made
/// hostile in the matrix, its cache not refreshed, stays active and unlisted.
#[test]
fn deactivate_hostiles_0x0068f6b0_reads_the_cached_hostility_not_the_matrix() {
    let (mut w, area) = scene();
    let friend = grouped(&mut w, area, 2);
    // Restoring the matrix alone leaves the previous cache in place until RestoreState.
    w.restore_hostility(&[(2, vec![0])]);
    assert!(w.hostile(0, 2));
    assert!(!w.creature_data(friend).hostility.is_hostile);
    // A second member of the same group caches the new hostility.
    let enemy = grouped(&mut w, area, 2);
    deactivate(&mut w);
    assert!(active(&w, friend));
    assert!(!active(&w, enemy));
    assert_eq!(w.deactivated_dialog_objects().0, [enemy]);
}

/// DeactivateHostiles (0x0068F6B0) walks ClientAIMaster's list. Only a living, active
/// hostile is deactivated. IsActive (0x00699FA0) excludes a pending deactivation.
#[test]
fn dialogue_only_deactivates_living_active_hostiles_on_the_masters_list() {
    let (mut w, area) = scene();
    let dead = grouped(&mut w, area, 1);
    w.set_dead_for_test(dead, true);
    let inactive = grouped(&mut w, area, 1);
    w.set_active(inactive, false);
    let pending = grouped(&mut w, area, 1);
    w.activity_mut(pending).unwrap().deactivating = true;
    let off = grouped(&mut w, area, 1);
    w.visible_objects_mut().0.retain(|&v| v != off);
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    w.standing_mut(p).unwrap().allegiance.group = 1;
    let live = grouped(&mut w, area, 1);
    deactivate(&mut w);
    assert_eq!(w.deactivated_dialog_objects().0, [live]);
    for (case, id, expected) in [
        ("dead", dead, true),
        ("inactive", inactive, false),
        ("pending", pending, true),
        ("off the list", off, true),
        ("not a creature", p, true),
        ("live", live, false),
    ] {
        assert_eq!(active(&w, id), expected, "{case}");
    }
    assert!(w.activity(pending).unwrap().deactivating);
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
