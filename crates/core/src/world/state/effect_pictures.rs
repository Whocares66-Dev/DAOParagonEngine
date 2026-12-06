//! What the host's effect pictures are told of objects, beside the effects' own visuals
//! ([`crate::game::effects::visuals::VisualOrder`]). To go to `game/effects/`.

/// An object's activity changed while the game runs (`CCObject::SetActive` 0x00698CD0), as
/// [`VisualOrder::Activity`](crate::game::effects::visuals::VisualOrder::Activity) tells it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActivityChange {
    /// The object.
    pub object: u32,
    /// Whether it was made active.
    pub active: bool,
}

/// An object destroyed whose visual effects the host removes (`VfxManager::RemoveEffectsOfObject` 0x0079EC20), as
/// [`VisualOrder::Removal`](crate::game::effects::visuals::VisualOrder::Removal) tells it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VfxRemoval {
    /// The object destroyed.
    pub object: u32,
    /// The call's `stopGracefully`: each effect stopped, its cessation played; false, destroyed at once.
    pub gracefully: bool,
}
