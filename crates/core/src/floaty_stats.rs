//! When a creature has its stats floaty (the name plate with its health bar): the test `CCCreature::UpdateInteractionMarker`
//! (0x006A52C0) makes each explore frame, with the slots it asks of the creature (0x006A52EA, 0x006A5309, 0x006A5319,
//! 0x006A5329, 0x006A5351). The app gathers what it reads; the rule is here.

/// What `CCCreature::UpdateInteractionMarker` reads of a creature.
#[derive(Clone, Copy, Debug, Default)]
pub struct StatsInputs {
    /// The party's target byte (+0xA10, set by `UpdateSelectedTargetMarker` 0x00712700), the hover byte (+0x42D,
    /// `SetHighlighted`) and the `force` argument (the highlight key held, 0x0070D340): the first test, 0x006A52CA to 0x006A52DA.
    pub target: bool,
    pub hover: bool,
    pub force: bool,
    /// Slot 0x6C (`CCObject::IsActive` 0x00699FA0) true and the byte +0x421 clear (0x006A52EE, 0x006A52F7).
    pub active: bool,
    /// Slot 0x1D0 (`CCCreature::IsDead` 0x006A3660) answers 0 (0x006A530D).
    pub alive: bool,
    /// Interactive (+0x42C), stealthed (+0x7F0 non-zero) and in the active party (+0x4F8), which `CCCreature::IsPickable`
    /// (0x006BA810) reads.
    pub interactive: bool,
    pub stealthed: bool,
    pub in_party: bool,
    /// Slot 0x19C (`CCCreature::CanGlow` 0x006AD200) true (0x006A532D).
    pub can_glow: bool,
    /// In the world (+0x1AC, 0x006A5345).
    pub in_world: bool,
    /// `CCObject::IsWithinCameraRange` (0x00694DF0, 60 m), a party present (`CCCreature::GetParty` 0x006A2CC0) and the byte +0xB80
    /// (seen by the party): slot 0x1A0 (`CCCreature::IsWithinCameraRange` 0x006A3E80, 0x006A3E9B).
    pub camera_range: bool,
    pub party_present: bool,
    pub seen_by_party: bool,
    /// `IsObjectNearCameraFocus` (0x007C4AE0) true (0x006A5362).
    pub near_focus: bool,
}

/// `CCCreature::IsPickable` (0x006BA810): interactive and not stealthed, or in the party (0x006BA82F).
pub fn is_pickable(interactive: bool, stealthed: bool, in_party: bool) -> bool {
    (interactive && !stealthed) || in_party
}

/// Whether `UpdateInteractionMarker` makes the stats floaty (at 0x006A5362's fall-through) or destroys it (0x006A536D).
pub fn creature_stats_floaty(i: StatsInputs) -> bool {
    (i.target || i.hover || i.force) // 0x006A52CA, 0x006A52D3, 0x006A52DA
        && i.active // 0x006A5338
        && i.alive // 0x006A530D
        && is_pickable(i.interactive, i.stealthed, i.in_party) // 0x006A531D
        && i.can_glow // 0x006A532D
        && i.in_world // 0x006A5345
        && i.camera_range
        && i.party_present
        && i.seen_by_party // 0x006A5355
        && i.near_focus // 0x006A5362
}
