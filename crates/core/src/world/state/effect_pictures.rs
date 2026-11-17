//! The events the host's effect pictures follow. To go to `game/effects/`.

/// The events the host's effect pictures follow, as the exe makes and stops them at the moment (no walk of the held effects each
/// frame): each picture stopped, each object's activity changed and each held picture started. The host takes every list.
#[derive(Clone, Debug, Default)]
pub struct Pictures {
    /// Visual effects whose picture stops while the effect is taken off or kept (the holder and the effect's id): the remove
    /// handler of types 2 and 4 (`RemoveVisualEffect` 0x007A0150, which kills the handle at +0x74), the death's stop of the
    /// innate ones, the holder's `StopAllEffectVisuals` (0x007A0750), and an effect removed from its holder with its visual
    /// made (`EffectsManager::RemoveEffect` 0x007A08E0). The host stops each picture, its cessation played, unless the stop
    /// is immediate (the third field: the holder's keep byte, which `RemoveVisualEffect` hands to `CCObject::RemoveVfx`
    /// 0x00695360, slot 0x44, and `VfxManager::StopEffect` 0x0079E3E0 takes as a destroy at once, 0x0079E3FC).
    pub stops: Vec<(u32, i32, bool)>,
    /// Objects whose activity changed while the game runs (`CCObject::SetActive` 0x00698CD0): an object made inactive has its
    /// effects' pictures taken off at once (slot +0x8C, 0x0079EC20, no cessation), one made active has them made again
    /// (`ResumeEffects` 0x006978F0).
    pub activity: Vec<(u32, bool)>,
}

impl Pictures {
    /// The stop of an effect's picture (`RemoveVisualEffect` 0x007A0150), for the host: `immediate`, destroyed with no cessation.
    pub(crate) fn stop(&mut self, holder: u32, id: i32, immediate: bool) {
        self.stops.push((holder, id, immediate));
    }
}
