use crate::math::Vec3;

/// The appearance slot `CreateStageClone` empties in the clone's copy of the source's appearance: the `PUSH 0x5` at
/// 0x007663AE (`CAppearance::SetSlotBaseItem` 0x00747D10 with 0xFFFF, no base item) and at 0x007663BE
/// (`SetSlotVariation` 0x00747D50 with 0xFF, no variation). Slot 5 is the head's
/// ([`crate::animation::character::slot_of_inventory_slot`]): the clone wears no helmet.
const STAGE_CLONE_BARE_SLOT: u8 = 5;

/// The look-at slot the stage's look target is put in on each clone: the `PUSH 0x2` at 0x0076646B, handed to
/// `CCCreature::SetLookAtTarget` (0x0069EAA0) at 0x00766478. Slot 2 is the player-select slot, tried within the
/// globals' player-select distance ([`crate::animation::look_at::Globals::slot_limits`]).
const STAGE_CLONE_LOOK_SLOT: usize = 2;

/// What `GameModePartyPicker::CreateStageClone` (0x007662A0) makes of a pool creature: the stage's own figure of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StageClone<T> {
    /// What the clone wears: the source's items but the one drawn in [`STAGE_CLONE_BARE_SLOT`].
    pub wears: Vec<T>,
    /// The visual effects rows the clone is given of the source's (`GUI::CopyEquipmentToPaperCreature` 0x007B8950).
    pub effects: Vec<i64>,
}

/// A stage clone's look-at candidates ([`crate::animation::look_at::pick`]'s four slots) as `CreateStageClone` leaves
/// them: the mode's look target (the object at the mode's +0xE0, which `GameModePartyPicker::Update` 0x0076C720 keeps
/// at its camera rig's place, the `SetPosition` at 0x0076CC08) in slot [`STAGE_CLONE_LOOK_SLOT`] (`SetLookAtTarget` at
/// 0x00766478), the others empty: nothing gives a clone an attack target or a conversation's partner.
pub fn stage_clone_look_slots(look_target: Option<Vec3>) -> [Option<Vec3>; 4] {
    let mut slots = [None; 4];
    slots[STAGE_CLONE_LOOK_SLOT] = look_target;
    slots
}

/// `GameModePartyPicker::CreateStageClone` (0x007662A0): the figure the picker's stage shows for a pool creature, a
/// creature of its own made from the source's appearance (`CAppearance::CopyFrom` 0x0074A610 at 0x0076638E, loaded by
/// `CCCreature::LoadAppearance` 0x006C1E00 with the source's player byte +0x7D4 set for the load, so the hero's clone
/// has the hero's own head), not the source's model.
///
/// - `worn` is what the source wears, each item's inventory slot given by `inventory_slot`. The item drawn in
///   appearance slot [`STAGE_CLONE_BARE_SLOT`] is taken off the copy (0x007663A9 to 0x007663C4), so the clone is
///   bare-headed with the hair its helmet hides; every other item stays, the weapons too.
/// - `held` is the source's visual effects' rows where the source has a model, none where it has not (the tests at
///   0x007664B7 and 0x007664BB skip `CopyEquipmentToPaperCreature` 0x007B8950 unless both the source and the clone have
///   one; the clone's is made by the load above). The clone is given those `shown` marks for the paperdoll
///   ([`crate::game::effects::paperdoll::paperdoll_effect_rows`]; `appearance` is the clone's appearance type, the
///   source's, 0x0076633E).
///
/// The clone's look-at is enabled (`LookAt::Enable` 0x006CAB00 at 0x0076645C) and aimed at the mode's look target
/// ([`stage_clone_look_slots`]); the entry's update runs it (`PartyPickerEntry::Update` 0x00765880, `UpdateLookAt`).
/// The clone's name and sound set are the source's (0x00766420, 0x00766488): the host asks the source for both. Its
/// model loads level 0 alone (`CCObject::SetUnavailableLevels` 0x00695220 with 0xE, the `PUSH 0xE` at 0x00766358: bits
/// 1 to 3 never load) and its fade is reset to opaque (`CCObject::ResetFade` 0x006951D0), as a figure just drawn is.
///
/// Left: the coarse selection actor (`CreateCoarseSelectionActor` 0x006A1730 at 0x0076644E): the host casts the stage's
/// pick ([`super::pick_entry_under_cursor`]) at a selection capsule of its own over each clone. And the arm at 0x007664F9 for
/// a source or a clone with no model, which copies the source's name into a string it then destroys. The clone's
/// virtual calls (`CCCreature`'s vtable 0x00B10484): `SetModelLodLevel` 0x0069F180 with band 0 (slot +0x144 at
/// 0x0076636D), the level the host draws it at; `SetHealth` 0x006AB5B0 with 1 (+0x12C at 0x0076643A) and
/// `SetCurrentHealth` 0x006A7DD0 with 1, 1 (+0x124 at 0x0076644A), a health of 1 for a creature with stats, where the
/// host's clone is no object of the world and its look-at runs as a live owner's; and `CCObject::AddToScene` 0x00696F00
/// with the stage's scene (the mode's +0x84, slot +0x104 at 0x0076649E), where the host draws it.
pub fn create_stage_clone<T>(
    worn: Vec<T>,
    inventory_slot: impl Fn(&T) -> i32,
    held: Option<&[i64]>,
    shown: impl Fn(i64) -> bool,
    appearance: i32,
) -> StageClone<T> {
    use crate::animation::character::slot_of_inventory_slot;
    StageClone {
        wears: worn
            .into_iter()
            .filter(|item| slot_of_inventory_slot(inventory_slot(item)) != STAGE_CLONE_BARE_SLOT)
            .collect(),
        effects: held.map_or_else(Vec::new, |held| {
            crate::game::effects::paperdoll::paperdoll_effect_rows(held, shown, appearance)
        }),
    }
}

#[cfg(test)]
#[path = "clone_tests.rs"]
mod tests;
