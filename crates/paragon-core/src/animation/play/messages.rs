//! Animation plays requested of the host.

/// A row the host asks played on an object's body through its slot 0xB0 (`CCCreature::Play(row, 1.0, blend, 1)`,
/// core's [`super::played`]), at its call: the conversation's line and reply, the barks, `BeginConversation`,
/// `PlaceParty`, `SetIsStatue`, `ApplyAnimationTree`, `SetCombatTrees` and `BuildModel`'s next row. The host plays them
/// in the order they were made, each in turn.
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

/// The objects the host was told to show the pause on ([`super::Played`] of row 1), kept, not taken, in order.
#[cfg(test)]
pub(crate) fn pause_plays_told(world: &crate::world::World) -> Vec<u32> {
    world
        .told_iter::<super::Played>()
        .filter(|p| p.row == 1)
        .map(|p| p.object)
        .collect()
}

/// `AnimBase::StopVoice(true, cancelFade)` (0x00A5D360) asked of an object: the voice it gives stopped (its event
/// deleted, which ends it by its own fade-out) and its face stopped, reset at once where `cancel_fade`
/// (`CancelFadeOut` 0x0084E790), else eased to rest. Told by the dialogue mode, which stops its last speaker's voice as a
/// reply is taken (`TakeReply` 0x0068D8F0) and as the next line is shown (`ShowLine` 0x0068E250).
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct StopVoice {
    pub object: u32,
    pub cancel_fade: bool,
}
