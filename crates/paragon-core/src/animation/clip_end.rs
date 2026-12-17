//! A clip ends: what the game does when a body's clip is done, or begins to blend out.
//!
//! A one-shot clip (an attack, a gesture, a getting up) does not leave the body standing in its last frame: when it is
//! done the body hands on to the row it was told to play next, a third of a second's blend, and whatever the clip's own
//! motion was easing towards is let go. A clip played over the body (a flinch, a weapon drawn) does not hand on: it is
//! taken off at once. A clip may also carry a BlendStart mark before its end: the hand-on then begins there.
//!
//! What happens, in order, when a clip of a body ends ([`clip_done`]; `CCObject::OnAnimEventAnimationDone` 0x00696C50):
//! 1. A looping clip never ends: nothing.
//! 2. A clip played over the body (its tree flags it override or additive) is faded out at once and stopped
//!    ([`AnimationDone::FadeOut`], the host's `FadeOutFinishedAnimation` 0x00694E90), whatever the body plays now.
//! 3. A clip that is no longer the row playing ([`crate::animation::playing::PlayingRows`]) does nothing: the body has
//!    moved on.
//! 4. Else, if the body's deactivation is pending it is deactivated in place of the hand-on; if not, the next row the
//!    body has as the clip ends is played at speed 1 and the blend 3.0 ([`AnimationDone::PlayNext`]). Either way the
//!    root motion's end time and its three flags are cleared after.
//!
//! A BlendStart ([`blend_start`]; `CCObject::OnAnimEventBlendStart` 0x00696BD0) fades a clip played over the body down
//! to a millionth at the blend 3.0, where it stays alive until its Done; on any other clip it is that clip's Done, so a
//! one-shot that still plays hands on at its mark, the old clip blending out under the new.
//!
//! Both arrive as marks crossed by the body's playhead, handed out with every other clip event
//! ([`crate::animation::clip_events`]): BlendStart from a clip's `.evt`, Done from the clip's end.

use crate::animation::clip_set::Sampling;
use crate::game::Game;

/// The mark a clip's `.evt` holds for its BlendStart (events.gda row 11). `SweepEvents` 0x00815990 would also make one
/// at the clip's end less the entry's notify time, but the notify time is set only behind a `.tbi` curve, and no pair
/// of the shipped `.tbi` files names two clips of a readable tree: the `.evt` mark is the only BlendStart.
pub const EVENT_BLEND_START: i32 = 11;

/// The weight a BlendStart sends a clip played over the body to (`SetWeightById(id, 1e-6, 3.0)` at 0x00696C22): a
/// trace above 0, so the clip stays alive and its Done still comes.
pub const BLEND_START_WEIGHT: f32 = 1e-6;

/// The blend Done plays the next row at, the code 3.0: a third of a second (0x00696CEB).
pub const DONE_BLEND: f32 = 3.0;

/// The clip that ended, as the body knows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EndedClip {
    /// Its Animations row (the event's clip name made a row, `AnimationEvent::GetAnimationId` 0x00694C40).
    pub row: i32,
    /// It loops (`IsAnimationLooping` 0x00695390).
    pub looping: bool,
    /// How its tree plays it (`AnimBase::GetAnimationState` 0x00A5E8A0).
    pub sampling: Sampling,
}

/// What a clip's end leaves the host to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimationDone {
    /// Nothing: the clip loops, or it is not the row playing.
    Handled,
    /// A clip played over the body: its weight to 0 at once and the clip stopped (the object's slot 0xD0,
    /// `FadeOutFinishedAnimation`).
    FadeOut,
    /// The body's pending deactivation carried out in place of the hand-on; the root motion's targets cleared (its end
    /// time and three flags, 0x00696CF3 to 0x00696D0B, as for [`Self::PlayNext`]).
    Deactivated,
    /// The next row played at speed 1 and the blend 3.0 (`CCObject::Play`, slot 0xB0, at 0x00696CEB, with its fourth
    /// argument 0); the root motion's targets cleared.
    PlayNext,
}

/// The end of `object`'s clip `clip` while it plays `playing` (`CCObject::OnAnimEventAnimationDone` 0x00696C50), in the
/// order the module's head gives. The deactivation is carried out here (slot 0x140 with 0: a creature's
/// `CCCreature::SetActive` 0x006B5D90, which keeps an active party member active; its effects' visuals and sync effects
/// taken off inside the call, with the game's tables), or the next row played (`GetNextAnimation` 0x00695700 as the
/// clip ends, [`crate::animation::play::played`], the pause for an object with no body), then the run-without-clip
/// flag of the root motion's flags (`CreatureData::root_motion`) is cleared; the fade of a clip played over the body is
/// the host's.
pub fn clip_done(game: &mut Game<'_>, object: u32, clip: EndedClip, playing: i32) -> AnimationDone {
    if clip.looping {
        return AnimationDone::Handled;
    }
    if matches!(clip.sampling, Sampling::Override | Sampling::Additive) {
        return AnimationDone::FadeOut;
    }
    if clip.row != playing {
        return AnimationDone::Handled;
    }
    let pending = game.world.activity(object).is_some_and(|o| o.deactivating);
    if pending {
        crate::world::objects::script_commands::set_active(game, object, false);
    } else {
        let next = game
            .world
            .playing_rows(object)
            .map_or(super::playing::PAUSE, super::playing::PlayingRows::next);
        crate::animation::play::played(game.world, game.tables, object, next, 1.0, DONE_BLEND, false);
    }
    if let Some(o) = game.world.creature_mut(object) {
        o.root_motion.clear_root_motion_flags();
    }
    if pending {
        AnimationDone::Deactivated
    } else {
        AnimationDone::PlayNext
    }
}

/// What a clip's BlendStart does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlendStart {
    /// A clip played over the body: its weight to [`BLEND_START_WEIGHT`] at the blend 3.0.
    Fade,
    /// Any other clip: its Done ([`clip_done`]), which hands on only the row playing.
    Done,
}

/// A clip's BlendStart, by how its tree plays it (`CCObject::OnAnimEventBlendStart` 0x00696BD0).
pub fn blend_start(sampling: Sampling) -> BlendStart {
    match sampling {
        Sampling::Override | Sampling::Additive => BlendStart::Fade,
        Sampling::Normal => BlendStart::Done,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// The row of the clip that ends, and another row the body may be playing.
    const ENDED: i32 = 250;
    const OTHER: i32 = 251;

    /// A creature, active, its deactivation pending or not, with a lunge under way (the root motion's run-without-clip
    /// flag).
    fn creature(pending: bool) -> (World, u32) {
        let mut w = World::default();
        let module = w.module();
        let c = w.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
        let a = w.activity_mut(c).unwrap();
        a.active = true;
        a.deactivating = pending;
        w.creature_data_mut(c).root_motion.run_without_clip();
        (w, c)
    }

    /// What every kind of clip's end does, and what it leaves of the body: (case, loops, sampling, the row playing,
    /// deactivation pending, the answer, still active, still lunging).
    #[test]
    fn a_clips_end_does_what_its_kind_and_the_row_playing_say() {
        let cases = [
            (
                "a loop never ends",
                true,
                Sampling::Normal,
                ENDED,
                true,
                AnimationDone::Handled,
                true,
                true,
            ),
            (
                "a loop over the body is still a loop",
                true,
                Sampling::Override,
                ENDED,
                false,
                AnimationDone::Handled,
                true,
                true,
            ),
            (
                "an override clip fades out",
                false,
                Sampling::Override,
                OTHER,
                true,
                AnimationDone::FadeOut,
                true,
                true,
            ),
            (
                "an additive clip fades out",
                false,
                Sampling::Additive,
                ENDED,
                false,
                AnimationDone::FadeOut,
                true,
                true,
            ),
            (
                "a clip no longer playing does nothing",
                false,
                Sampling::Normal,
                OTHER,
                true,
                AnimationDone::Handled,
                true,
                true,
            ),
            (
                "the row playing hands on",
                false,
                Sampling::Normal,
                ENDED,
                false,
                AnimationDone::PlayNext,
                true,
                false,
            ),
            (
                "a pending deactivation is carried out instead",
                false,
                Sampling::Normal,
                ENDED,
                true,
                AnimationDone::Deactivated,
                false,
                false,
            ),
        ];
        for (case, looping, sampling, playing, pending, answer, active, lunging) in cases {
            let (mut w, c) = creature(pending);
            let clip = EndedClip {
                row: ENDED,
                looping,
                sampling,
            };
            let done = clip_done(
                &mut crate::scripting::delivery::functions(&mut w).game,
                c,
                clip,
                playing,
            );
            assert_eq!(done, answer, "{case}");
            assert_eq!(w.activity(c).unwrap().active, active, "{case}");
            assert_eq!(w.creature_data(c).root_motion.is_lunging(), lunging, "{case}");
        }
    }

    /// A member of the active party is not deactivated by its pending deactivation (`CCCreature::SetActive`
    /// 0x006B5D90 clears the mark only); its root motion is still let go.
    #[test]
    fn a_party_member_stays_active_at_its_clips_end() {
        let (mut w, c) = creature(false);
        crate::game::party::membership::set_follower_state(&mut w, c, crate::game::party::membership::ACTIVE);
        w.activity_mut(c).unwrap().deactivating = true;
        let clip = EndedClip {
            row: ENDED,
            looping: false,
            sampling: Sampling::Normal,
        };
        assert_eq!(
            clip_done(&mut crate::scripting::delivery::functions(&mut w).game, c, clip, ENDED),
            AnimationDone::Deactivated
        );
        let a = w.activity(c).unwrap();
        assert!(a.active && !a.deactivating && !w.creature_data(c).root_motion.is_lunging());
    }

    /// A BlendStart fades a clip played over the body and is any other clip's Done.
    #[test]
    fn a_blend_start_fades_a_clip_over_the_body_and_ends_any_other() {
        assert_eq!(blend_start(Sampling::Override), BlendStart::Fade);
        assert_eq!(blend_start(Sampling::Additive), BlendStart::Fade);
        assert_eq!(blend_start(Sampling::Normal), BlendStart::Done);
    }
}
