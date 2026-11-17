//! What is asked of an `SEffectsHolder`'s effects as a whole. To go to `game/effects/`.

/// What the exe asks of a holder's effects as a whole ([`World::effects_requests`]): `SEffectsHolder::ApplyAllEffects` (0x007A17D0,
/// holder slot 0x14, the events off), `SEffectsHolder::RemoveAllEffects` (0x007A1710, slot 0x18, the effects kept) or
/// `CCObject::ResumeEffects` (0x006978F0), the apply and what follows it, or `EffectsHolder::RemoveSyncEffects` (0x007A0DC0,
/// `CCObject::SetActive` 0x00698CD0's deactivation, CALL at 0x00698E3A, from a caller without the effects' tables), or
/// the stop of a placeable's type 2 effects' visuals at a conversation's or a cutscene's enter
/// (`GameModes::ClearType2EffectVisualsInArea` 0x007F2FF0: its slot 0x94, `CCPlaceable::ShouldShowInteractiveEffect` 0x0074E940,
/// reads the placeable state table, then `StopEffectVisualsMatching` 0x007A07F0 with `TypeIs` 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HolderEffects {
    Apply,
    Remove,
    Resume,
    RemoveSync,
    StopType2Visuals,
}
