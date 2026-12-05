//! What is asked of an `SEffectsHolder`'s effects as a whole. To go to `game/effects/`.

/// What the exe asks of a holder's effects as a whole ([`crate::world::WorldState::effects_requests`](crate::world::WorldState::effects_requests)): `SEffectsHolder::ApplyAllEffects` (0x007A17D0,
/// holder slot 0x14, the events off), `SEffectsHolder::RemoveAllEffects` (0x007A1710, slot 0x18, the effects kept) or
/// `CCObject::ResumeEffects` (0x006978F0), the apply and what follows it, or `EffectsHolder::RemoveSyncEffects` (0x007A0DC0,
/// `CCObject::SetActive` 0x00698CD0's deactivation, CALL at 0x00698E3A, from a caller without the effects' tables).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HolderEffects {
    Apply,
    Remove,
    Resume,
    RemoveSync,
}
