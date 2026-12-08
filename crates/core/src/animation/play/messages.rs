//! Animation plays requested of the host.

/// A creature made active with an appear animation (`SetObjectActive` with nAnimation, 0x006618B0): the row it plays at
/// once (slot 0xB0), told to the host ([`crate::world::World::tell`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct AppearClip {
    /// The creature made active.
    pub creature: u32,
    /// The animation table's row.
    pub row: i32,
}

/// The idle row a pooled creature's reset plays at once (`ResetPooledCreature`'s slot 0xB0 call `Play(1, 1.0, -1.0,
/// 1)`, 0x006ABA30): the host plays row 1 on the creature at the blend code -1.0. Told to the host
/// ([`crate::world::World::tell`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct IdlePlay {
    /// The creature reset.
    pub creature: u32,
}

/// The pause a jump to a location plays at once (`CSSubActionHandler::JumpToLocation` 0x007A4100's slot 0xB0 call
/// `Play(1, 1.0, -2.0, 1)` at 0x007A41F5): the host plays row 1 on the creature at the blend code -2.0, a fade over a
/// fifth of its length. Told to the host ([`crate::world::World::tell`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct PausePlay {
    /// The creature that jumped.
    pub creature: u32,
}

/// An animation a script asked a creature to play over what it does (`PlayAdditiveAnimation`, `PLAYOVERLAYANIMATION`
/// 0x00659300, which finds the object at 0x00659375): the host plays it on the object's body, where the playing
/// animation and the clip allow (`CCObject::PlayOverlayAnimation` 0x00696B50). Told to the host
/// ([`crate::world::World::tell`]) in the order of the calls.
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct AdditivePlay {
    /// The object asked.
    pub creature: u32,
    /// The animation table's row.
    pub row: i32,
    /// bForceRestart: played over a clip of the row that has weight (0x0065938C, any int not 0).
    pub force: bool,
}

/// What the host was told to play over what a creature does ([`AdditivePlay`]), kept, not taken, in order: (object,
/// row, forced).
#[cfg(test)]
pub(crate) fn additive_plays_told(world: &crate::world::World) -> Vec<(u32, i32, bool)> {
    world
        .told_iter::<AdditivePlay>()
        .map(|a| (a.creature, a.row, a.force))
        .collect()
}

/// The creatures the host was told to play the pause on as a jump's ([`PausePlay`]), kept, not taken, in order.
#[cfg(test)]
pub(crate) fn pause_plays_told(world: &crate::world::World) -> Vec<u32> {
    world.told_iter::<PausePlay>().map(|p| p.creature).collect()
}
