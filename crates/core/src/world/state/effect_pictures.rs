//! The events the host's effect pictures follow. To go to `game/effects/`.

/// The events the host's effect pictures follow, as the exe makes and stops them at the moment (no walk of the held effects each
/// frame): each picture stopped, each object's activity changed and each held picture started. The host takes every list.
#[derive(Clone, Debug, Default)]
pub struct Pictures {
    /// Objects whose activity changed while the game runs (`CCObject::SetActive` 0x00698CD0): an object made inactive has its
    /// effects' pictures taken off at once (slot +0x8C, 0x0079EC20, no cessation), one made active has them made again
    /// (`ResumeEffects` 0x006978F0).
    pub activity: Vec<(u32, bool)>,
}
