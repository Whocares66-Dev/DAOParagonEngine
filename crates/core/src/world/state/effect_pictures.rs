//! The events the host's effect pictures follow. To go to `game/effects/`.

/// The events the host's effect pictures follow, as the exe makes and stops them at the moment (no walk of the held effects each
/// frame): each picture stopped, each object's activity changed and each held picture started. The host takes every list.
#[derive(Clone, Debug, Default)]
pub struct Pictures {
    /// Objects whose activity changed while the game runs (`CCObject::SetActive` 0x00698CD0): an object made inactive has its
    /// effects' pictures taken off at once (slot +0x8C, 0x0079EC20, no cessation), one made active has them made again
    /// (`ResumeEffects` 0x006978F0).
    pub activity: Vec<ActivityChange>,
}

/// An object's activity changed while the game runs (`CCObject::SetActive` 0x00698CD0), as [`Pictures::activity`] hands it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActivityChange {
    /// The object.
    pub object: u32,
    /// Whether it was made active.
    pub active: bool,
}

/// An object destroyed whose visual effects the host removes (`VfxManager::RemoveEffectsOfObject` 0x0079EC20), as
/// [`crate::world::WorldState::vfx_removals`] hands it.
///
/// [`crate::world::WorldState::vfx_removals`]: crate::world::WorldState::vfx_removals
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VfxRemoval {
    /// The object destroyed.
    pub object: u32,
    /// The call's `stopGracefully`: each effect stopped, its cessation played; false, destroyed at once.
    pub gracefully: bool,
}
