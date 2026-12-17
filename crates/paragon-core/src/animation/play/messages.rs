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

/// A row played on an object's body through its slot 0xB0 (`CCCreature::Play(row, 1.0, blend, ..)` 0x006AA7E0, over
/// `CCObject::Play` 0x0069B3D0), at its call: told by the rules ([`crate::world::World::tell`]) or written by the host,
/// one message for every such call so the host plays them in the order they were made, each in turn. The rules'
/// calls: `ResetPooledCreature`'s idle row (`Play(1, 1.0, -1.0, 1)`, 0x006ABA30), `JumpToLocation`'s pause (`Play(1,
/// 1.0, -2.0, 1)`, 0x007A41F5), `ReplayEffectAnimation`'s row (`vfunction45(row, 1.0, -1.0)`, 0x006964D0), a clip
/// event's deathblow rows (`Play(row, 1.0, -1.0, 0)`, 0x006AABB0 and 0x006BFC80).
#[derive(Clone, Copy, Debug, PartialEq, bevy_ecs::message::Message)]
pub struct RowPlay {
    /// The object that plays it.
    pub object: u32,
    /// The animation table's row.
    pub row: i32,
    /// The call's blend: a rate per second, or at or under -2.0 a code
    /// ([`crate::game::performing::BLEND_CODE_FIFTH`]), -1.0 the weight at once ([`BLEND_AT_ONCE`]).
    pub blend: f32,
}

/// The blend -1.0 of a play call: no fade, the clip's weight at once (`CCCreature::Play` with -1.0, DAOLib
/// dev/ANIMATION.md, "The blend").
pub const BLEND_AT_ONCE: f32 = -1.0;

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

/// The objects the host was told to play the pause on ([`RowPlay`] of row 1), kept, not taken, in order.
#[cfg(test)]
pub(crate) fn pause_plays_told(world: &crate::world::World) -> Vec<u32> {
    world
        .told_iter::<RowPlay>()
        .filter(|p| p.row == super::PAUSE)
        .map(|p| p.object)
        .collect()
}
