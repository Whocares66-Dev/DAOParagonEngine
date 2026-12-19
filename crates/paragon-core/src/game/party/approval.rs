//! Approval: how much each follower approves of the hero. The party keeps one record an id (`PartyMemberApproval`, in
//! the list `CCParty` +0x300, in the order made): the follower's id, its approval held within -100..100, and a
//! description, a talk-table string the approval screen shows. A script enables approval for a follower (a record at
//! 0), adjusts it, reads it and describes it; disabling deletes the record with its value. The record is keyed by the
//! raw id, a creature's or not, so a save's records come back whether or not their followers are loaded yet.

use crate::world::World;

/// Approval's range in the game's interface, -100 to 100.
pub(crate) const APPROVAL: i32 = 100;

/// One approval record (`PartyMemberApproval` 0x00630580: `ObjectID` +0x58, `Approval` +0x68, `Desc` +0x78).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ApprovalRecord {
    pub follower: u32,
    pub approval: i32,
    /// The description's string reference, none until `SetFollowerApprovalDescription` gives one. The exe's `Desc` is
    /// a whole `LocString`, a string reference with a text of its own beside it; a script gives a reference alone
    /// (0x00631290 is handed one made from a string id), so only a save's record can have the text. It is not held
    /// here: a save written over the one loaded keeps it beside the reference it came with (`paragon_formats::save`'s
    /// `approval_desc_text`).
    pub description: Option<u32>,
}

/// The party's approval records in the list's order, as the approval screen and a save read them (PRTY's
/// SavegamePartyApprovalList 16275: each record's id, approval and description).
pub fn approval_records(world: &World) -> &[ApprovalRecord] {
    &world.party_state().approval
}

fn record_mut(world: &mut World, follower: u32) -> Option<&mut ApprovalRecord> {
    world
        .party_state_mut()
        .approval
        .iter_mut()
        .find(|r| r.follower == follower)
}

/// The notice AdjustFollowerApproval(bNotify) queues on the party (party+0x330, type 8, 0x006298F0): the raw amount
/// asked for, not the change made after the clamp. Each call is queued as it came, in order: the merging with the
/// follower's alert is `Notifications::AddApprovalChange`'s (`Alerts::add_approval_change`), which the host applies to
/// each.
pub(crate) fn queue_approval_notice(world: &mut World, follower: u32, amount: i32) {
    world.tell(crate::gui::ApprovalNotice { follower, amount });
}

/// `ScriptBackend::ForScript_SetFollowerApprovalEnabled` (0x00635960): the list is searched for the record of the id
/// (`CMP` at 0x006359E8). Found, disabling deletes it (0x00635A32, its approval and description with it) and enabling
/// leaves it; not found, enabling appends a new record (0x00630580: approval 0, no description; 0x00635A69) and
/// disabling does nothing. Any id gets a record, a creature's or not.
pub fn for_script_set_follower_approval_enabled(world: &mut World, follower: u32, enabled: bool) {
    let list = &mut world.party_state_mut().approval;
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

/// An approval changed by `amount`, held within -100..100: the 32-bit sum, wrapping as the exe's `ADD` does, at or
/// below -100 is -100, at or above 100 is 100 (`CMP EAX,-0x64` 0x0063122C, `CMP EAX,0x64` 0x0063123A).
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

/// `ScriptBackend::ForScript_GetFollowerApproval` (0x006341C0): the approval of the id's record (0x00634243), 0 with
/// none (0x00634237).
pub fn for_script_get_follower_approval(world: &World, follower: u32) -> i32 {
    approval_records(world)
        .iter()
        .find(|r| r.follower == follower)
        .map_or(0, |r| r.approval)
}

/// `ScriptBackend::ForScript_SetFollowerApprovalDescription` (0x00631290): the id's record has its description replaced
/// by the string reference (0x0063134B..0x00631382), its approval and place kept; with no record nothing is written and
/// none is made (0x00631319).
pub fn for_script_set_follower_approval_description(world: &mut World, follower: u32, strref: u32) {
    if let Some(r) = record_mut(world, follower) {
        r.description = Some(strref);
    }
}

/// A load's approvals (`CCParty::Load` 0x00637D50, after the pool is placed): for each saved record, in the file's
/// order, approval enabled for its id (0x0063835C: a record at 0 made where it has none), then changed by the saved
/// approval (0x00638365, held to -100..100), then its description set to the saved one, none where the save has none
/// (0x00638375).
pub fn restore_approval(world: &mut World, records: &[ApprovalRecord]) {
    for r in records {
        for_script_set_follower_approval_enabled(world, r.follower, true); // CALL 0x00635960 at 0x0063835C
        modify_follower_approval(world, r.follower, r.approval); // CALL 0x006311A0 at 0x00638365
        if let Some(record) = record_mut(world, r.follower) {
            record.description = r.description; // 0x00638375
        }
    }
}
