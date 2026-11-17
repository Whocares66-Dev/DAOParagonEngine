//! Approval: how much each follower approves of the hero. The party keeps one record an id (`PartyMemberApproval`, in the
//! list `CCParty` +0x300, in the order made): the follower's id, its approval held within -100..100, and a description,
//! a talk-table string the approval screen shows. A script enables approval for a follower (a record at 0), adjusts it,
//! reads it and describes it; disabling deletes the record with its value. The record is keyed by the raw id, a creature's
//! or not, so a save's records come back whether or not their followers are loaded yet.

use crate::world::World;

/// Approval's range in the game's interface, -100 to 100.
pub(crate) const APPROVAL: i32 = 100;

/// One approval record (`PartyMemberApproval` 0x00630580: `ObjectID` +0x58, `Approval` +0x68, `Desc` +0x78).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ApprovalRecord {
    pub follower: u32,
    pub approval: i32,
    /// The description's string reference, none until `SetFollowerApprovalDescription` gives one.
    pub description: Option<u32>,
}

/// The party's approval records in the list's order, as the approval screen and a save read them (PRTY's
/// SavegamePartyApprovalList 16275: each record's id, approval and description).
pub fn approval_records(world: &World) -> &[ApprovalRecord] {
    &world.party_state.approval
}

fn record_mut(world: &mut World, follower: u32) -> Option<&mut ApprovalRecord> {
    world.party_state.approval.iter_mut().find(|r| r.follower == follower)
}

/// The notice AdjustFollowerApproval(bNotify) queues on the party (party+0x330, type 8, 0x006298F0): the raw amount asked
/// for, not the change made after the clamp. Each call is queued as it came, in order: the merging with the follower's
/// alert is `Notifications::AddApprovalChange`'s (`Alerts::add_approval_change`), which the host applies to each.
pub(crate) fn queue_approval_notice(world: &mut World, follower: u32, amount: i32) {
    world.interface.approval_notices.push((follower, amount));
}

/// `ScriptBackend::ForScript_SetFollowerApprovalEnabled` (0x00635960): the list is searched for the record of the id
/// (`CMP` at 0x006359E8). Found, disabling deletes it (0x00635A32, its approval and description with it) and enabling
/// leaves it; not found, enabling appends a new record (0x00630580: approval 0, no description; 0x00635A69) and disabling
/// does nothing. Any id gets a record, a creature's or not.
pub fn for_script_set_follower_approval_enabled(world: &mut World, follower: u32, enabled: bool) {
    let list = &mut world.party_state.approval;
    let found = list.iter().position(|r| r.follower == follower);
    match (found, enabled) {
        (Some(at), false) => {
            list.remove(at);
        }
        (None, true) => list.push(ApprovalRecord {
            follower,
            approval: 0,
            description: None,
        }),
        _ => {}
    }
}

/// An approval changed by `amount`, held within -100..100: the 32-bit sum, wrapping as the exe's `ADD` does, at or below
/// -100 is -100, at or above 100 is 100 (`CMP EAX,-0x64` 0x0063122C, `CMP EAX,0x64` 0x0063123A).
fn approval_after(approval: i32, amount: i32) -> i32 {
    approval.wrapping_add(amount).clamp(-APPROVAL, APPROVAL)
}

/// `CCParty::ModifyFollowerApproval` (0x006311A0): the record of the id has its approval changed by `amount`
/// ([`approval_after`]); with no record nothing changes.
pub(crate) fn modify_follower_approval(world: &mut World, follower: u32, amount: i32) {
    if let Some(r) = record_mut(world, follower) {
        r.approval = approval_after(r.approval, amount);
    }
}

/// `ScriptBackend::ForScript_GetFollowerApproval` (0x006341C0): the approval of the id's record (0x00634243), 0 with none
/// (0x00634237).
pub fn for_script_get_follower_approval(world: &World, follower: u32) -> i32 {
    approval_records(world)
        .iter()
        .find(|r| r.follower == follower)
        .map_or(0, |r| r.approval)
}

/// `ScriptBackend::ForScript_SetFollowerApprovalDescription` (0x00631290): the id's record has its description replaced by
/// the string reference (0x0063134B..0x00631382), its approval and place kept; with no record nothing is written and none
/// is made (0x00631319).
pub fn for_script_set_follower_approval_description(world: &mut World, follower: u32, strref: u32) {
    if let Some(r) = record_mut(world, follower) {
        r.description = Some(strref);
    }
}

/// A load's approvals (`CCParty::Load` 0x00637D50, after the pool is placed): for each saved record, in the file's order,
/// approval enabled for its id (0x0063835C: a record at 0 made where it has none), then changed by the saved approval
/// (0x00638365, held to -100..100), then its description set to the saved one, none where the save has none (0x00638375).
pub fn restore_approval(world: &mut World, records: &[ApprovalRecord]) {
    for r in records {
        for_script_set_follower_approval_enabled(world, r.follower, true); // CALL 0x00635960 at 0x0063835C
        modify_follower_approval(world, r.follower, r.approval); // CALL 0x006311A0 at 0x00638365
        if let Some(record) = record_mut(world, r.follower) {
            record.description = r.description; // 0x00638375
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::combat::tests::call;
    use crate::game::party::tests_support::approval_of;
    use crate::game::party::tests_support::approving;
    use crate::game::party::tests_support::restore_rows;
    use crate::gui::interface_queues::take_approval_notices;
    use crate::math::Vec3;
    use crate::scripting::commands::names::ADJUST_FOLLOWER_APPROVAL;
    use crate::scripting::commands::names::GET_FOLLOWER_APPROVAL;
    use crate::scripting::commands::names::SET_FOLLOWER_APPROVAL_DESCRIPTION;
    use crate::scripting::commands::names::SET_FOLLOWER_APPROVAL_ENABLED;
    use crate::scripting::commands::names::SET_FOLLOWER_STATE;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value::Int as I;
    use crate::scripting::value::Value::Object as O;
    use crate::world::state::object::ObjectType;

    /// A played approval alert given +3 then -3 between frames: AddApprovalChange (0x006298F0) takes each call alone, so
    /// the first makes it New with 3 (0x00629A5E) and the second sums it to 0 and removes it (0x00629A69).
    #[test]
    fn approval_notices_reach_the_alert_one_call_at_a_time() {
        use crate::gui::panels::approval::Alerts;
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(f), I(2)]);
        let mut alerts = Alerts::default();
        alerts.add_approval_change(f, String::new(), 5);
        alerts.list[0].new = false;
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(3), I(1)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(-3), I(1)]);
        for (follower, amount) in take_approval_notices(&mut w) {
            alerts.add_approval_change(follower, String::new(), amount);
        }
        assert!(alerts.list.is_empty());
    }

    /// A save's approval records are the creatures with approval enabled and their approval, and a load makes them again.
    #[test]
    fn approval_records_round_trip() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        assert!(crate::game::party::tests_support::approval_rows(&w).is_empty());
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(-40), I(0)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(1234)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(g), I(1)]);
        assert_eq!(
            crate::game::party::tests_support::approval_rows(&w),
            [(f as i32, -40, Some(1234)), (g as i32, 0, None)]
        );
        let saved = crate::game::party::tests_support::approval_rows(&w);
        let mut fresh = World::default();
        let f2 = fresh.add(ObjectType::Creature, "f", "", fresh.module(), Vec3::ZERO);
        assert_eq!(f2, f);
        restore_rows(&mut fresh, &saved);
        let hero2 = fresh.hero();
        assert_eq!(call(&mut fresh, hero2, GET_FOLLOWER_APPROVAL, &[O(f2)]), [I(-40)]);
        // The record exists again, so the approval moves; the one with no creature yet is kept as saved, to be written again
        // (a follower of an area not entered).
        call(&mut fresh, hero2, ADJUST_FOLLOWER_APPROVAL, &[O(f2), I(10), I(0)]);
        assert_eq!(call(&mut fresh, hero2, GET_FOLLOWER_APPROVAL, &[O(f2)]), [I(-30)]);
        assert_eq!(
            crate::game::party::tests_support::approval_rows(&fresh),
            [(f2 as i32, -30, Some(1234)), (g as i32, 0, None)]
        );
    }

    /// GetFollowerApproval (0x006341C0): a follower's record answers its approval (+0x68, 0x00634243), as adjusted and held
    /// to -100..100, through the function and the script command alike.
    #[test]
    fn for_script_get_follower_approval_0x006341c0_answers_the_records_approval() {
        let (mut w, hero, f) = approving(30);
        assert_eq!(for_script_get_follower_approval(&w, f), 30);
        assert_eq!(approval_of(&mut w, hero, f), [I(30)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(-45), I(0)]);
        assert_eq!(for_script_get_follower_approval(&w, f), -15);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(500), I(0)]);
        assert_eq!(for_script_get_follower_approval(&w, f), APPROVAL);
        assert_eq!(approval_of(&mut w, hero, f), [I(APPROVAL)]);
    }

    /// A record just made answers 0: SetFollowerApprovalEnabled makes it with approval 0.
    #[test]
    fn for_script_get_follower_approval_0x006341c0_a_new_record_answers_0() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        assert_eq!(for_script_get_follower_approval(&w, f), 0);
        assert_eq!(approval_of(&mut w, hero, f), [I(0)]);
    }

    /// No record with the id, 0 (`XOR EAX,EAX` at 0x00634237): never enabled though a value is stored on the creature, a
    /// record disabled since (deleted), a placeable and an id naming nothing.
    #[test]
    fn for_script_get_follower_approval_0x006341c0_no_record_answers_0() {
        let (mut w, hero, f) = approving(40);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(0)]);
        let never = w.add(ObjectType::Creature, "n", "", w.module(), Vec3::ZERO);
        let thing = w.add(ObjectType::Placeable, "p", "", w.module(), Vec3::ZERO);
        for o in [f, never, thing, OBJECT_INVALID, 9999] {
            assert_eq!(for_script_get_follower_approval(&w, o), 0, "{o}");
            assert_eq!(approval_of(&mut w, hero, o), [I(0)], "{o}");
        }
        // Enabled again, a new record: 0, not the deleted one's 40.
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        assert_eq!(for_script_get_follower_approval(&w, f), 0);
    }

    /// The match is the id alone (`CMP` at 0x0063421E): a record a load kept for an id no creature has answers its approval.
    #[test]
    fn for_script_get_follower_approval_0x006341c0_matches_a_loaded_records_id() {
        let mut w = World::default();
        let hero = w.hero();
        let none = 9999;
        restore_rows(&mut w, &[(none, -20, None)]);
        assert_eq!(for_script_get_follower_approval(&w, none as u32), -20);
        assert_eq!(approval_of(&mut w, hero, none as u32), [I(-20)]);
        assert_eq!(for_script_get_follower_approval(&w, 9998), 0);
    }

    /// One record an id, the first match answering (`JZ` at 0x00634222): a creature that has the id of a record a load kept
    /// unplaced answers that record, and enabling it finds that record and makes no second (`JZ` at 0x006359EC): an
    /// approval change is then added to the loaded approval (0x006311A0).
    #[test]
    fn for_script_get_follower_approval_0x006341c0_a_creatures_record_answers_before_an_unplaced_one() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        restore_rows(&mut w, &[(f as i32, -20, None)]);
        assert_eq!(for_script_get_follower_approval(&w, f), -20);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        assert_eq!(for_script_get_follower_approval(&w, f), -20);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(7), I(0)]);
        assert_eq!(for_script_get_follower_approval(&w, f), -13);
        assert_eq!(approval_of(&mut w, hero, f), [I(-13)]);
        assert_eq!(
            crate::game::party::tests_support::approval_rows(&w),
            [(f as i32, -13, None)]
        );
    }

    /// Asking reads only: the approval, its description and the records stay as they were.
    #[test]
    fn for_script_get_follower_approval_0x006341c0_is_a_pure_read() {
        let (mut w, hero, f) = approving(12);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(77)]);
        let other = w.add(ObjectType::Creature, "o", "", w.module(), Vec3::ZERO);
        for _ in 0..2 {
            assert_eq!(approval_of(&mut w, hero, f), [I(12)]);
            assert_eq!(approval_of(&mut w, hero, other), [I(0)]);
        }
        assert_eq!(
            crate::game::party::tests_support::approval_rows(&w),
            [(f as i32, 12, Some(77))]
        );
    }

    /// The script command (0x00661190) pushes the one int, record or none.
    #[test]
    fn for_script_get_follower_approval_0x006341c0_pushes_one_int() {
        let (mut w, hero, f) = approving(5);
        assert_eq!(approval_of(&mut w, hero, f).len(), 1);
        assert_eq!(approval_of(&mut w, hero, 9999).len(), 1);
    }

    /// Enabled with no record (0x006359FE..0x00635A69): a record is made, its approval 0.
    #[test]
    fn for_script_set_follower_approval_enabled_0x00635960_enabling_makes_a_record_at_0() {
        let mut w = World::default();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        assert!(crate::game::party::tests_support::approval_rows(&w).is_empty());
        for_script_set_follower_approval_enabled(&mut w, f, true);
        assert_eq!(for_script_get_follower_approval(&w, f), 0);
        assert_eq!(
            crate::game::party::tests_support::approval_rows(&w),
            [(f as i32, 0, None)]
        );
    }

    /// The new record's Desc is PartyMemberApproval's empty LocString (0x00630604): a description the creature carried
    /// before is not the record's.
    #[test]
    fn for_script_set_follower_approval_enabled_0x00635960_a_new_record_has_no_description() {
        let mut w = World::default();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        for_script_set_follower_approval_enabled(&mut w, f, true);
        assert_eq!(
            crate::game::party::tests_support::approval_rows(&w),
            [(f as i32, 0, None)]
        );
    }

    /// Enabled with a record (`JNZ` at 0x00635A29): the record stays as it was, approval and description kept.
    #[test]
    fn for_script_set_follower_approval_enabled_0x00635960_enabling_again_keeps_the_record() {
        let (mut w, hero, f) = approving(-35);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(88)]);
        for_script_set_follower_approval_enabled(&mut w, f, true);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        assert_eq!(
            crate::game::party::tests_support::approval_rows(&w),
            [(f as i32, -35, Some(88))]
        );
        assert_eq!(approval_of(&mut w, hero, f), [I(-35)]);
    }

    /// Disabled with a record (0x00635A32, 0x00635A40): the record is deleted; the approval answers 0 and no longer
    /// moves, and a description finds no record.
    #[test]
    fn for_script_set_follower_approval_enabled_0x00635960_disabling_deletes_the_record() {
        let (mut w, hero, f) = approving(60);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(9)]);
        for_script_set_follower_approval_enabled(&mut w, f, false);
        assert!(crate::game::party::tests_support::approval_rows(&w).is_empty());
        assert_eq!(for_script_get_follower_approval(&w, f), 0);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(20), I(0)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(10)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(0)]);
        assert!(crate::game::party::tests_support::approval_rows(&w).is_empty());
    }

    /// Disabled then enabled: a fresh record, approval 0 and no description, the deleted one's lost.
    #[test]
    fn for_script_set_follower_approval_enabled_0x00635960_reenabling_starts_afresh() {
        let (mut w, hero, f) = approving(45);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(3)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(0)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        assert_eq!(
            crate::game::party::tests_support::approval_rows(&w),
            [(f as i32, 0, None)]
        );
        assert_eq!(approval_of(&mut w, hero, f), [I(0)]);
    }

    /// Disabled with no record (`JZ` at 0x006359FC): nothing changes, the other records stay.
    #[test]
    fn for_script_set_follower_approval_enabled_0x00635960_disabling_without_a_record_changes_nothing() {
        let (mut w, hero, f) = approving(15);
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        for_script_set_follower_approval_enabled(&mut w, g, false);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(g), I(0)]);
        for_script_set_follower_approval_enabled(&mut w, 9999, false);
        assert_eq!(
            crate::game::party::tests_support::approval_rows(&w),
            [(f as i32, 15, None)]
        );
        assert_eq!(approval_of(&mut w, hero, g), [I(0)]);
    }

    /// A new record is pushed to the list's end (push_back 0x00635A69): after those there, a re-enabled one included.
    #[test]
    fn for_script_set_follower_approval_enabled_0x00635960_a_new_record_goes_last() {
        let mut w = World::default();
        let hero = w.hero();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        for o in [c, a, b] {
            call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(o), I(1)]);
        }
        let ids = |w: &World| {
            crate::game::party::tests_support::approval_rows(w)
                .iter()
                .map(|r| r.0 as u32)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&w), [c, a, b]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(c), I(0)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(c), I(1)]);
        assert_eq!(ids(&w), [a, b, c]);
        // Enabling one with a record does not move it.
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(a), I(1)]);
        assert_eq!(ids(&w), [a, b, c]);
    }

    /// The match is on the id alone (`CMP` at 0x006359E8): an id with no creature has a record made and deleted.
    #[test]
    fn for_script_set_follower_approval_enabled_0x00635960_any_id_has_a_record() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(9999), I(1)]);
        assert_eq!(
            crate::game::party::tests_support::approval_rows(&w),
            [(f as i32, 0, None), (9999, 0, None)]
        );
        assert_eq!(approval_of(&mut w, hero, 9999), [I(0)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(9999), I(0)]);
        assert_eq!(
            crate::game::party::tests_support::approval_rows(&w),
            [(f as i32, 0, None)]
        );
    }

    /// A record a load kept for an id no creature has is found (0x006359EC): enabling keeps its saved approval, and
    /// disabling deletes it.
    #[test]
    fn for_script_set_follower_approval_enabled_0x00635960_finds_a_loaded_unplaced_record() {
        let mut w = World::default();
        let none = 9999;
        restore_rows(&mut w, &[(none, -20, Some(4))]);
        for_script_set_follower_approval_enabled(&mut w, none as u32, true);
        assert_eq!(for_script_get_follower_approval(&w, none as u32), -20);
        assert_eq!(
            crate::game::party::tests_support::approval_rows(&w),
            [(none, -20, Some(4))]
        );
        for_script_set_follower_approval_enabled(&mut w, none as u32, false);
        assert!(crate::game::party::tests_support::approval_rows(&w).is_empty());
        assert_eq!(for_script_get_follower_approval(&w, none as u32), 0);
    }

    /// CCParty::Load's enable (0x0063835C) on a follower that already has a record makes no new one: the saved approval
    /// is added to the one there (0x00638365).
    #[test]
    fn for_script_set_follower_approval_enabled_0x00635960_a_load_adds_to_an_existing_record() {
        let (mut w, hero, f) = approving(10);
        restore_rows(&mut w, &[(f as i32, 25, None)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(35)]);
        assert_eq!(
            crate::game::party::tests_support::approval_rows(&w),
            [(f as i32, 35, None)]
        );
    }

    /// The loop leaves at the first match (0x006359EC) and removes that record alone (0x00635A32): the other followers'
    /// records keep their approvals, descriptions and order.
    #[test]
    fn for_script_set_follower_approval_enabled_0x00635960_touches_only_the_matching_record() {
        let mut w = World::default();
        let hero = w.hero();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        for (o, approval, desc) in [(a, 10, 71), (b, 20, 72), (c, 30, 73)] {
            for_script_set_follower_approval_enabled(&mut w, o, true);
            call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(o), I(approval), I(0)]);
            call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(o), I(desc)]);
        }
        for_script_set_follower_approval_enabled(&mut w, b, false);
        assert_eq!(
            crate::game::party::tests_support::approval_rows(&w),
            [(a as i32, 10, Some(71)), (c as i32, 30, Some(73))]
        );
        // Enabling one that has a record leaves the others too.
        for_script_set_follower_approval_enabled(&mut w, c, true);
        assert_eq!(
            crate::game::party::tests_support::approval_rows(&w),
            [(a as i32, 10, Some(71)), (c as i32, 30, Some(73))]
        );
    }

    /// With no record for the id (never enabled, or disabled since), nothing is written and no record is made
    /// (0x00631312..0x00631329).
    #[test]
    fn set_follower_approval_description_0x00631290_does_nothing_without_a_record() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(1234)]);
        assert!(crate::game::party::tests_support::approval_rows(&w).is_empty());
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(0)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(1234)]);
        assert!(crate::game::party::tests_support::approval_rows(&w).is_empty());
        // Enabled again, the record has no description from the calls made without one.
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        assert_eq!(
            crate::game::party::tests_support::approval_rows(&w),
            [(f as i32, 0, None)]
        );
    }

    /// The backend called directly: the record of the id gets the string reference, its approval kept; an id with no
    /// record makes none.
    #[test]
    fn for_script_set_follower_approval_description_0x00631290_writes_only_a_records_description() {
        let (mut w, _, f) = approving(-15);
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        for_script_set_follower_approval_description(&mut w, f, 500);
        for_script_set_follower_approval_description(&mut w, g, 600);
        for_script_set_follower_approval_description(&mut w, OBJECT_INVALID, 700);
        assert_eq!(
            crate::game::party::tests_support::approval_rows(&w),
            [(f as i32, -15, Some(500))]
        );
    }

    /// A load's unplaced record whose creature then appears keeps the description written to it while unplaced
    /// (SetFollowerApprovalEnabled 0x00635960 places the same record on the creature).
    #[test]
    fn set_follower_approval_description_0x00631290_on_an_unplaced_record_survives_its_placing() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        restore_rows(&mut w, &[(f as i32, -20, None)]);
        for_script_set_follower_approval_description(&mut w, f, 31);
        assert_eq!(
            crate::game::party::tests_support::approval_rows(&w),
            [(f as i32, -20, Some(31))]
        );
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        assert_eq!(
            crate::game::party::tests_support::approval_rows(&w),
            [(f as i32, -20, Some(31))]
        );
    }

    /// ModifyFollowerApproval (0x006311A0) adds the amount to the record's approval (`ADD EAX,EDI` at 0x0063122A).
    #[test]
    fn modify_follower_approval_0x006311a0_adds_the_amount() {
        let (mut w, hero, f) = approving(10);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(5), I(0)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(15)]);
        let (mut w, hero, f) = approving(-40);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(10), I(0)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(-30)]);
    }

    /// A sum at or past 100 is 100 (`CMP EAX,0x64; JGE` at 0x0063123A, 0x0063125F).
    #[test]
    fn modify_follower_approval_0x006311a0_holds_the_top_at_100() {
        let (mut w, hero, f) = approving(90);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(10), I(0)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(APPROVAL)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(50), I(0)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(APPROVAL)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(-1), I(0)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(99)]);
    }

    /// A sum at or below -100 is -100 (`CMP EAX,-0x64; JLE` at 0x0063122C, 0x00631258).
    #[test]
    fn modify_follower_approval_0x006311a0_holds_the_bottom_at_minus_100() {
        let (mut w, hero, f) = approving(-90);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(-10), I(0)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(-APPROVAL)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(-500), I(0)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(-APPROVAL)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(1), I(0)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(-99)]);
    }

    /// A follower with no record has none made and its approval stays 0: the search finds nothing (0x00631218).
    #[test]
    fn modify_follower_approval_0x006311a0_without_a_record_changes_nothing() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(25), I(0)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(0)]);
        assert!(crate::game::party::tests_support::approval_rows(&w).is_empty());
    }

    /// The sum is a 32-bit `ADD` (0x0063122A) compared signed: 1 + i32::MAX wraps negative, so it is -100, not 100.
    #[test]
    fn modify_follower_approval_0x006311a0_wraps_the_sum_as_32_bits() {
        let (mut w, hero, f) = approving(1);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(i32::MAX), I(0)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(-APPROVAL)]);
        let (mut w, hero, f) = approving(-1);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(i32::MIN), I(0)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(APPROVAL)]);
    }

    /// `CCParty::Load` (0x00637D50) enables the record, then ModifyFollowerApproval(id, saved) (0x00638365): a saved value
    /// past the range is held to it, and a second record of the same follower adds to the first.
    #[test]
    fn modify_follower_approval_0x006311a0_on_a_load_clamps_and_adds() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        let g = w.add(ObjectType::Creature, "g", "", w.module(), Vec3::ZERO);
        restore_rows(
            &mut w,
            &[(f as i32, 150, None), (g as i32, 20, None), (g as i32, 30, Some(7))],
        );
        assert_eq!(approval_of(&mut w, hero, f), [I(APPROVAL)]);
        assert_eq!(approval_of(&mut w, hero, g), [I(50)]);
        assert_eq!(
            crate::game::party::tests_support::approval_rows(&w),
            [(f as i32, APPROVAL, None), (g as i32, 50, Some(7))]
        );
        // An id no creature has yet: the same rule on the record kept for it, a new record's 0 changed by the saved value.
        let none = 9999;
        restore_rows(&mut w, &[(none, -150, None)]);
        assert!(crate::game::party::tests_support::approval_rows(&w).contains(&(none, -APPROVAL, None)));
    }
}
