//! `PartyMemberApproval`: the party's approval records.

use crate::game::party::membership::is_creature;
use crate::world::World;

/// Approval's range in the game's interface, -100 to 100.
pub(super) const APPROVAL: i32 = 100;

/// The notice AdjustFollowerApproval(bNotify) queues on the party (party+0x330, type 8, 0x006298F0; Party.md): the raw
/// amount asked for, not the change made after the clamp. Each call is queued as it came, in order: the merging with the
/// follower's alert is `Notifications::AddApprovalChange`'s (`Alerts::add_approval_change`), which the host applies to each.
pub(super) fn queue_approval_notice(world: &mut World, follower: u32, amount: i32) {
    world.interface.approval_notices.push((follower, amount));
}

/// The party's approval records as a save keeps them (PRTY's SavegamePartyApprovalList 16275, one APRV each: the follower's
/// object id and its Approval), those of the creatures SetFollowerApprovalEnabled made one for, by id, each with its
/// Desc (SavegamePartyApprovalDesc 16297, the string reference SetFollowerApprovalDescription gave; none until then).
pub fn approval_records(world: &World) -> Vec<(i32, i32, Option<u32>)> {
    let found: Vec<(i32, i32, Option<u32>)> = world
        .ids()
        .into_iter()
        .filter(|&o| {
            world
                .get(o)
                .is_some_and(|c| c.state.get("approval_enabled").copied().unwrap_or(0) != 0)
        })
        .map(|o| {
            let state = |k: &str| world.get(o).and_then(|c| c.state.get(k).copied());
            (
                o as i32,
                state("approval").unwrap_or(0),
                state("approval_description").map(|d| d as u32),
            )
        })
        .collect();
    // In the order the records were made (a file's own order on a load), then by id.
    let seq = |id: i32| {
        world
            .get(id as u32)
            .and_then(|c| c.state.get("approval_seq").copied())
            .unwrap_or(i32::MAX)
    };
    // Those a load had no creature for stand in their places, unless a creature has taken one since.
    let mut placed: Vec<(i32, (i32, i32, Option<u32>))> = found.iter().map(|r| (seq(r.0), *r)).collect();
    placed.sort_unstable();
    let unplaced = world
        .party_state
        .approval_unplaced
        .iter()
        .filter(|(_, r)| !found.iter().any(|f| f.0 == r.0));
    placed.extend(unplaced.copied());
    placed.sort_by_key(|(seq, r)| (*seq, r.0));
    placed.into_iter().map(|(_, r)| r).collect()
}

/// The next place in the approval list: one past the highest a record holds.
fn next_approval_seq(world: &World) -> i32 {
    world
        .ids()
        .into_iter()
        .filter_map(|o| world.get(o)?.state.get("approval_seq").copied())
        .chain(world.party_state.approval_unplaced.iter().map(|(s, _)| *s))
        .max()
        .map_or(0, |m| m + 1)
}

/// `ScriptBackend::ForScript_SetFollowerApprovalEnabled` (0x00635960): the party's approval list (+0x300) is searched for
/// the first record whose follower id (+0x58) is `follower` (`CMP` at 0x006359E8). Found, disabling deletes it (removed
/// from the list, 0x00635A32, and destroyed, slot +0x10 at 0x00635A40: its approval and description go with it) and
/// enabling leaves it; not found, enabling makes a new record (`PartyMemberApproval`, 0x00630580: approval 0, no
/// description) with that id (slot +0x54 at 0x00635A60) at the list's end (0x00635A69) and disabling does nothing. The id
/// need not be a creature's: one that is not keeps its record unplaced, as [`restore_approval`] keeps a load's. The list's
/// closing call (slot +0x24 on +0x300, 0x00635A77) keeps no state Paragon has.
pub fn for_script_set_follower_approval_enabled(world: &mut World, follower: u32, enabled: bool) {
    let mut own = is_creature(world, follower)
        && world
            .get(follower)
            .is_some_and(|c| c.state.get("approval_enabled").copied().unwrap_or(0) != 0);
    let mut unplaced = world
        .party_state
        .approval_unplaced
        .iter()
        .position(|(_, r)| r.0 as u32 == follower);
    // The exe's list has one record an id, whoever has the id: a record kept unplaced whose id a creature has since
    // taken is that creature's record (the match at 0x006359E8), so it is placed on it, in its place in the list.
    if !own
        && is_creature(world, follower)
        && let Some(at) = unplaced
    {
        let (seq, (_, approval, description)) = world.party_state.approval_unplaced.remove(at);
        if let Some(c) = world.get_mut(follower) {
            c.state.insert("approval_enabled", 1);
            c.state.insert("approval_seq", seq);
            c.state.insert("approval", approval);
            match description {
                Some(d) => c.state.insert("approval_description", d as i32),
                None => c.state.remove("approval_description"),
            };
        }
        own = true;
        unplaced = None;
    }
    if own || unplaced.is_some() {
        if !enabled {
            // The record deleted (0x00635A32, 0x00635A40).
            if own {
                if let Some(c) = world.get_mut(follower) {
                    for key in ["approval_enabled", "approval_seq", "approval", "approval_description"] {
                        c.state.remove(key);
                    }
                }
            } else if let Some(at) = unplaced {
                world.party_state.approval_unplaced.remove(at);
            }
        } else if !own
            && is_creature(world, follower)
            && let Some(at) = unplaced
        {
            // The record a load kept for this id is the one found (0x006359EC) and kept as it is: now that a creature has the
            // id it is held on the creature, its place, approval and description unchanged, so the creature's approval
            // changes (ModifyFollowerApproval 0x006311A0) reach it.
            let (seq, (_, approval, desc)) = world.party_state.approval_unplaced.remove(at);
            if let Some(c) = world.get_mut(follower) {
                c.state.insert("approval_enabled", 1);
                c.state.insert("approval_seq", seq);
                c.state.insert("approval", approval);
                match desc {
                    Some(d) => c.state.insert("approval_description", d as i32),
                    None => c.state.remove("approval_description"),
                };
            }
        }
        return; // 0x00635A29: enabled, the record is kept as it is
    }
    if !enabled {
        return; // 0x006359FC
    }
    // A new record at the list's end (0x00630580, 0x00635A60, 0x00635A69).
    let seq = next_approval_seq(world);
    if is_creature(world, follower)
        && let Some(c) = world.get_mut(follower)
    {
        c.state.insert("approval_enabled", 1);
        c.state.insert("approval_seq", seq);
        c.state.insert("approval", 0);
        c.state.remove("approval_description");
    } else {
        world
            .party_state
            .approval_unplaced
            .push((seq, (follower as i32, 0, None)));
    }
}

/// An approval changed by `amount`, held within -100..100: the 32-bit sum, wrapping as the exe's `ADD` does, at or
/// below -100 is -100, at or above 100 is 100 (`CMP EAX,-0x64` 0x0063122C, `CMP EAX,0x64` 0x0063123A).
fn approval_after(approval: i32, amount: i32) -> i32 {
    approval.wrapping_add(amount).clamp(-APPROVAL, APPROVAL)
}

/// `CCParty::ModifyFollowerApproval` (0x006311A0): the first approval record of the follower (the party's list +0x300,
/// matched on its id +0x58) has its approval (+0x68) changed by `amount` (`approval_after`); with no record nothing is
/// changed. The list's own call that ends it (slot +0x24 on +0x300, 0x00631279) keeps no state Paragon has.
pub(super) fn modify_follower_approval(world: &mut World, follower: u32, amount: i32) {
    if let Some(c) = world.get_mut(follower)
        && c.state.get("approval_enabled").copied().unwrap_or(0) != 0
    {
        let v = approval_after(c.state.get("approval").copied().unwrap_or(0), amount);
        c.state.insert("approval", v);
    }
}

/// `ScriptBackend::ForScript_GetFollowerApproval` (0x006341C0): the approval (+0x68, 0x00634243) of the first record in the
/// party's approval list (+0x300) whose follower id (+0x58) is the one asked (`CMP` at 0x0063421E); 0 where none is
/// (0x00634237). The list holds the records SetFollowerApprovalEnabled made (a creature's own) and those a load kept for an
/// id no creature has (`approval_unplaced`), one record an id: a creature's taken over an unplaced one, as
/// [`approval_records`] lists them.
pub fn for_script_get_follower_approval(world: &World, follower: u32) -> i32 {
    if let Some(c) = world.get(follower)
        && c.state.get("approval_enabled").copied().unwrap_or(0) != 0
    {
        return c.state.get("approval").copied().unwrap_or(0); // 0x00634243
    }
    world
        .party_state
        .approval_unplaced
        .iter()
        .find(|(_, r)| r.0 as u32 == follower)
        .map_or(0, |(_, r)| r.1) // 0x00634237: no record, 0
}

/// `ScriptBackend::ForScript_SetFollowerApprovalDescription` (0x00631290): the first record in the party's approval list
/// (+0x300) whose follower id (+0x58) is `follower` (`CMP` at 0x0063130C) has its description (+0x78) replaced by the
/// string reference's LocString (0x0063134B..0x00631382), its approval and place kept; with no record nothing is written
/// and none is made (0x00631319). The list holds a creature's own record and those kept unplaced for an id no creature has
/// (`approval_unplaced`), one record an id, as [`for_script_get_follower_approval`] finds them. The list's closing call
/// (slot +0x24 on +0x300, 0x0063138E) keeps no state Paragon has.
pub fn for_script_set_follower_approval_description(world: &mut World, follower: u32, strref: u32) {
    if let Some(c) = world.get_mut(follower)
        && c.state.get("approval_enabled").copied().unwrap_or(0) != 0
    {
        c.state.insert("approval_description", strref as i32);
        return;
    }
    if let Some((_, record)) = world
        .party_state
        .approval_unplaced
        .iter_mut()
        .find(|(_, r)| r.0 as u32 == follower)
    {
        record.2 = Some(strref);
    }
}

/// A load's approvals (the PRTY step 16275 of dev/SAVES.md, after the pool is placed), as `CCParty::Load` (0x00637D50)
/// makes them: each record's follower has SetFollowerApprovalEnabled(id, 1) (0x0063835C: a record, approval 0, made
/// where it has none), then `ModifyFollowerApproval(id, saved)` (0x00638365: the saved approval added to it, held to
/// -100..100), then its description (0x00638375). A record for an id no creature has is kept unplaced, as the exe's list
/// would hold it; the list holds one record an id (SetFollowerApprovalEnabled makes none where one is, 0x006359EC), so a
/// save has no second record of an unplaced id to add to the first.
pub fn restore_approval(world: &mut World, records: &[(i32, i32, Option<u32>)]) {
    for &(id, level, desc) in records {
        let o = id as u32;
        if !is_creature(world, o) {
            // The new record's 0 changed by the saved approval (0x00638365).
            let seq = next_approval_seq(world);
            let record = (id, approval_after(0, level), desc);
            world.party_state.approval_unplaced.push((seq, record));
            continue;
        }
        for_script_set_follower_approval_enabled(world, o, true); // CALL 0x00635960 at 0x0063835C
        modify_follower_approval(world, o, level); // CALL 0x006311A0 at 0x00638365
        if let Some(c) = world.get_mut(o) {
            match desc {
                Some(d) => c.state.insert("approval_description", d as i32),
                None => c.state.remove("approval_description"),
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::combat::tests::call;
    use crate::game::party::tests_support::approval_of;
    use crate::game::party::tests_support::approving;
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
        assert!(approval_records(&w).is_empty());
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(-40), I(0)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(1234)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(g), I(1)]);
        assert_eq!(approval_records(&w), [(f as i32, -40, Some(1234)), (g as i32, 0, None)]);
        let saved = approval_records(&w);
        let mut fresh = World::default();
        let f2 = fresh.add(ObjectType::Creature, "f", "", fresh.module(), Vec3::ZERO);
        assert_eq!(f2, f);
        restore_approval(&mut fresh, &saved);
        let hero2 = fresh.hero();
        assert_eq!(call(&mut fresh, hero2, GET_FOLLOWER_APPROVAL, &[O(f2)]), [I(-40)]);
        // The record exists again, so the approval moves; the one with no creature yet is kept as saved, to be written again
        // (a follower of an area not entered).
        call(&mut fresh, hero2, ADJUST_FOLLOWER_APPROVAL, &[O(f2), I(10), I(0)]);
        assert_eq!(call(&mut fresh, hero2, GET_FOLLOWER_APPROVAL, &[O(f2)]), [I(-30)]);
        assert_eq!(
            approval_records(&fresh),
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
        w.get_mut(never).unwrap().state.insert("approval", 25);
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
        restore_approval(&mut w, &[(none, -20, None)]);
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
        w.party_state.approval_unplaced.push((0, (f as i32, -20, None)));
        assert_eq!(for_script_get_follower_approval(&w, f), -20);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        assert_eq!(for_script_get_follower_approval(&w, f), -20);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(7), I(0)]);
        assert_eq!(for_script_get_follower_approval(&w, f), -13);
        assert_eq!(approval_of(&mut w, hero, f), [I(-13)]);
        assert_eq!(approval_records(&w), [(f as i32, -13, None)]);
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
        assert_eq!(approval_records(&w), [(f as i32, 12, Some(77))]);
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
        assert!(approval_records(&w).is_empty());
        for_script_set_follower_approval_enabled(&mut w, f, true);
        assert_eq!(for_script_get_follower_approval(&w, f), 0);
        assert_eq!(approval_records(&w), [(f as i32, 0, None)]);
    }

    /// The new record's Desc is PartyMemberApproval's empty LocString (0x00630604): a description the creature carried
    /// before is not the record's.
    #[test]
    fn for_script_set_follower_approval_enabled_0x00635960_a_new_record_has_no_description() {
        let mut w = World::default();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        w.get_mut(f).unwrap().state.insert("approval_description", 55);
        w.get_mut(f).unwrap().state.insert("approval", 30);
        for_script_set_follower_approval_enabled(&mut w, f, true);
        assert_eq!(approval_records(&w), [(f as i32, 0, None)]);
    }

    /// Enabled with a record (`JNZ` at 0x00635A29): the record stays as it was, approval and description kept.
    #[test]
    fn for_script_set_follower_approval_enabled_0x00635960_enabling_again_keeps_the_record() {
        let (mut w, hero, f) = approving(-35);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(88)]);
        for_script_set_follower_approval_enabled(&mut w, f, true);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        assert_eq!(approval_records(&w), [(f as i32, -35, Some(88))]);
        assert_eq!(approval_of(&mut w, hero, f), [I(-35)]);
    }

    /// Disabled with a record (0x00635A32, 0x00635A40): the record is deleted; the approval answers 0 and no longer
    /// moves, and a description finds no record.
    #[test]
    fn for_script_set_follower_approval_enabled_0x00635960_disabling_deletes_the_record() {
        let (mut w, hero, f) = approving(60);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(9)]);
        for_script_set_follower_approval_enabled(&mut w, f, false);
        assert!(approval_records(&w).is_empty());
        assert_eq!(for_script_get_follower_approval(&w, f), 0);
        call(&mut w, hero, ADJUST_FOLLOWER_APPROVAL, &[O(f), I(20), I(0)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(10)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(0)]);
        assert!(approval_records(&w).is_empty());
    }

    /// Disabled then enabled: a fresh record, approval 0 and no description, the deleted one's lost.
    #[test]
    fn for_script_set_follower_approval_enabled_0x00635960_reenabling_starts_afresh() {
        let (mut w, hero, f) = approving(45);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(3)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(0)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        assert_eq!(approval_records(&w), [(f as i32, 0, None)]);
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
        assert_eq!(approval_records(&w), [(f as i32, 15, None)]);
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
        let ids = |w: &World| approval_records(w).iter().map(|r| r.0 as u32).collect::<Vec<_>>();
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
        assert_eq!(approval_records(&w), [(f as i32, 0, None), (9999, 0, None)]);
        assert_eq!(approval_of(&mut w, hero, 9999), [I(0)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(9999), I(0)]);
        assert_eq!(approval_records(&w), [(f as i32, 0, None)]);
    }

    /// A record a load kept for an id no creature has is found (0x006359EC): enabling keeps its saved approval, and
    /// disabling deletes it.
    #[test]
    fn for_script_set_follower_approval_enabled_0x00635960_finds_a_loaded_unplaced_record() {
        let mut w = World::default();
        let none = 9999;
        restore_approval(&mut w, &[(none, -20, Some(4))]);
        for_script_set_follower_approval_enabled(&mut w, none as u32, true);
        assert_eq!(for_script_get_follower_approval(&w, none as u32), -20);
        assert_eq!(approval_records(&w), [(none, -20, Some(4))]);
        for_script_set_follower_approval_enabled(&mut w, none as u32, false);
        assert!(approval_records(&w).is_empty());
        assert_eq!(for_script_get_follower_approval(&w, none as u32), 0);
    }

    /// CCParty::Load's enable (0x0063835C) on a follower that already has a record makes no new one: the saved approval
    /// is added to the one there (0x00638365).
    #[test]
    fn for_script_set_follower_approval_enabled_0x00635960_a_load_adds_to_an_existing_record() {
        let (mut w, hero, f) = approving(10);
        restore_approval(&mut w, &[(f as i32, 25, None)]);
        assert_eq!(approval_of(&mut w, hero, f), [I(35)]);
        assert_eq!(approval_records(&w), [(f as i32, 35, None)]);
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
            approval_records(&w),
            [(a as i32, 10, Some(71)), (c as i32, 30, Some(73))]
        );
        // Enabling one that has a record leaves the others too.
        for_script_set_follower_approval_enabled(&mut w, c, true);
        assert_eq!(
            approval_records(&w),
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
        assert!(approval_records(&w).is_empty());
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(0)]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_DESCRIPTION, &[O(f), I(1234)]);
        assert!(approval_records(&w).is_empty());
        // Enabled again, the record has no description from the calls made without one.
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        assert_eq!(approval_records(&w), [(f as i32, 0, None)]);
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
        assert_eq!(approval_records(&w), [(f as i32, -15, Some(500))]);
    }

    /// A load's unplaced record whose creature then appears keeps the description written to it while unplaced
    /// (SetFollowerApprovalEnabled 0x00635960 places the same record on the creature).
    #[test]
    fn set_follower_approval_description_0x00631290_on_an_unplaced_record_survives_its_placing() {
        let mut w = World::default();
        let hero = w.hero();
        let f = w.add(ObjectType::Creature, "f", "", w.module(), Vec3::ZERO);
        w.party_state.approval_unplaced.push((0, (f as i32, -20, None)));
        for_script_set_follower_approval_description(&mut w, f, 31);
        assert_eq!(approval_records(&w), [(f as i32, -20, Some(31))]);
        call(&mut w, hero, SET_FOLLOWER_APPROVAL_ENABLED, &[O(f), I(1)]);
        assert_eq!(approval_records(&w), [(f as i32, -20, Some(31))]);
        assert!(w.party_state.approval_unplaced.is_empty());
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
        assert!(approval_records(&w).is_empty());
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
        restore_approval(
            &mut w,
            &[(f as i32, 150, None), (g as i32, 20, None), (g as i32, 30, Some(7))],
        );
        assert_eq!(approval_of(&mut w, hero, f), [I(APPROVAL)]);
        assert_eq!(approval_of(&mut w, hero, g), [I(50)]);
        assert_eq!(
            approval_records(&w),
            [(f as i32, APPROVAL, None), (g as i32, 50, Some(7))]
        );
        // An id no creature has yet: the same rule on the record kept for it, a new record's 0 changed by the saved value.
        let none = 9999;
        restore_approval(&mut w, &[(none, -150, None)]);
        assert!(approval_records(&w).contains(&(none, -APPROVAL, None)));
    }
}
