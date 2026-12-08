use super::PickerStageEntry;

/// One hit of the stage's ray as `World::Raycast` (0x006497A0) writes it into `PickEntryUnderCursor`'s buffer: the
/// shape's owner (the record's +0x14, none for -1) and the shape's groups (+0x24). The ray's mask is Creatures (`PUSH
/// 0x2` at 0x007676A6) with the selection group ORed in (`PUSH 0x1` at 0x007676A4), all of them object groups, so the
/// classifier (0x00648B70, [`crate::input::pick::classify`]) kinds a hit 2 exactly when its shape has an owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StageHit {
    pub owner: Option<u32>,
    pub groups: u32,
}

impl StageHit {
    /// A hit of kind 2 on a coarse selection actor (`CMP [ECX-0x14], 0x2` and `TEST [ECX], 0x20000` at 0x00767700).
    fn is_selection(&self) -> bool {
        self.owner.is_some() && self.groups & crate::input::pick::SELECTION != 0
    }
}

/// `GameModePartyPicker::PickEntryUnderCursor` (0x007675B0): the entry whose clone the pointer's ray through the
/// stage's camera meets, `hits` nearest the camera first (`_qsort` with `World::CompareHitsByCameraDistance`
/// 0x0070B1A0), each owner the entry's creature its clone stands for (the entry's +0x4, the clone, read by
/// `Attribute::Get` at 0x007677CB).
///
/// The walk (0x00767700..0x00767724): the first hit that is not a selection actor's ends it and names the creature, its
/// owner (none for an ownerless shape); selection hits before it are passed over, the first of them kept. A creature's
/// body is so taken over any selection volume in front of it; with no body met (or an ownerless one), the first
/// selection hit is (0x0076772D..0x0076774F). Then the first entry with that creature (0x00767760..0x007677DC); none
/// for no creature or one no entry has.
pub fn pick_entry_under_cursor(hits: &[StageHit], entries: &[PickerStageEntry]) -> Option<usize> {
    let mut first_selection = None;
    let mut ended = None;
    for hit in hits {
        if !hit.is_selection() {
            ended = hit.owner;
            break;
        }
        first_selection = first_selection.or(hit.owner);
    }
    let creature = ended.or(first_selection)?;
    entries.iter().position(|e| e.creature == creature)
}

#[cfg(test)]
#[path = "picking_tests.rs"]
mod tests;
