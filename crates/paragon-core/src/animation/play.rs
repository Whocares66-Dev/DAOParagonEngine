//! `CCObject::Play` (0x0069B3D0): what a play call of a row does before the animation base is handed it, and what it
//! does after; the animation requests it queues for the rows whose Type has bit 2 (the look rows), which
//! `CCObject::UpdateMovement` (0x00697C90) starts and ends.

mod messages;
mod requests;
#[cfg(test)]
mod tests;

pub use messages::{AdditivePlay, AppearClip, BLEND_AT_ONCE, RowPlay};
#[cfg(test)]
pub(crate) use messages::{additive_plays_told, pause_plays_told};
pub use requests::{Request, RequestStep, Requests};

use crate::tables::anim_base;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// The pause row, whose speed `Play` moves by `(rand() % 90) / 100 - 0.45` (0x0069B476).
const PAUSE: i32 = 1;

/// The draws a pause's speed move is taken from, `rand() % 90`: the 0x5A of `CCObject::Play` at 0x0069B47E.
const PAUSE_SPEED_DRAWS: u32 = 90;

/// What the pause's speed move is lowered by, so it spans -0.45 to 0.44: the double 0.45 at 0x00B0F120 (0x0069B493).
const PAUSE_SPEED_OFFSET: f64 = 0.45;

/// The speed every play the rules make of a creature's row is at, the rate `RootMotion::Start` (0x00A65BD0) keeps:
/// the 1.0 of `ResetPooledCreature`'s `Play(1, 1.0, -1.0, 1)` (0x006ABA30), `JumpToLocation`'s and a released sync
/// effect's `Play(1, 1.0, -2.0, 1)` (0x007A41F5, 0x006B944C), `ReplayEffectAnimation`'s `vfunction45(row, 1.0, -1.0)`
/// (0x006964D0), `SetObjectActive`'s `Play(animation, 1.0, -1.0, 1)` (0x006618B0) and the deathblow's second clips'
/// `Play(row, 1.0, -1.0, 0)` (0x006AABB0, 0x006BFC80). `CCObject::Play` (0x0069B3D0) first moves a pause's speed by a
/// draw of `rand()` (0x0069B478); that draw is the row player's, and shows in the record only for a pause clip holding
/// a gob track.
const PLAY_SPEED: f32 = 1.0;

/// Part of `CCCreature::Play` (0x006AA7E0): the half of a play of `row` at [`PLAY_SPEED`] on a creature that is the
/// rules',
/// the one path every play the rules make of a creature's row goes through, once the host is told which row to show
/// and how to blend it (each caller's own telling: the clip is the host's). In the exe's order:
/// - `CCObject::Play` (0x0069B3D0) hands the animation base the row with the root motion byte set (`PlayOnAnimBase`
///   0x006958F0, the 1 its `PlayNamed` pushes), so the root motion is begun anew on the row's clip
///   ([`begin_root_motion`]); a row whose Type has bit 2 ([`is_request_row`]) is queued as a request and the animation
///   base is not handed it (0x0069B3F4), so its root motion stays;
/// - with the fourth argument set, or the pause, the creature lets go of its pair
///   ([`crate::animation::sync_align::after_play`], 0x006AA83B and 0x006AA842), whatever the row.
///
/// The row's clip is asked of the host ([`Data::row_root_clip`]), which answers the clip the creature plays for it,
/// its Replacement's where its trees lack the row (`GetAnimReplacement`, 0x0069B4E5).
///
/// Not ported:
/// - A creature with neither the row nor its Replacement is played nothing (0x0069B4F4), so its root motion stays;
///   the host's answer does not tell that case from a clip with no gob track, and a clip held is let go here.
/// - `MarkPlacementDirty` (0x006AA8A6, for a row of state 1 or of another state than the one playing): the placement
///   is asked afresh wherever it is read.
pub(crate) fn played(world: &mut World, tables: &dyn Data, creature: u32, row: i32, fourth: bool) {
    if !is_request_row(tables, row) {
        let clip = tables.row_root_clip(world, creature, row);
        begin_root_motion(world, creature, row, clip, PLAY_SPEED);
    }
    crate::animation::sync_align::after_play(world, creature, row, fourth);
}

/// Part of `CCObject::PlayOnAnimBase` (0x006958F0) and of `AnimBase::PlayAnimationById` (0x00A5E670): the root motion
/// begun anew on a creature's record as the animation base's play of `row` begins it (`PlayCurrentAnimation`
/// 0x00A5F9C0 and `PlayAnimationById` with their root motion byte set run `RootMotion::Start` 0x00A65BD0,
/// [`crate::ai::movement::root_motion::RootMotion::play`]; `PlayOnAnimBase` then runs `RootMotion::Init` 0x00A65C80,
/// which writes the place and the turn the start just wrote): `clip` is the row's clip where it has a gob track
/// (`AnimClip::HasGobAnim` 0x00A38F20), else none, so a clip held before the play (a knockback's, a walk's stop, a
/// turn) is let go; the time is 0, the place and facing the creature's as the call is made, the rate `rate`, both
/// scales 1; the placement's targets, its end time and the flags +0x68..+0x6A stay as they were. A clip with a gob
/// track is named by its row, as the record's clip is (+0xC).
///
/// Not ported: `PlayCurrentAnimation`'s return before the start for a looping row that is already the base's current
/// animation in the same tree (0x00A5FA0D to 0x00A5FA21), which leaves the clip held and its time as they were and
/// runs `Init` alone. The base's current and previous rows are the host's (`PlayingRows`), not the rules'; the two
/// differ only where such a row's own clip holds a gob track.
pub(crate) fn begin_root_motion(
    world: &mut World,
    object: u32,
    row: i32,
    clip: Option<crate::ai::movement::root_motion::Clip>,
    rate: f32,
) {
    let Some(&crate::world::state::object::place::Place {
        position, orientation, ..
    }) = world.place(object)
    else {
        return;
    };
    let held = clip.is_some();
    if let Some(c) = world.creature_mut(object) {
        c.root_motion.play(clip, position, orientation, rate);
        if held {
            c.root_motion.name_row(row);
        }
    }
}

/// A row whose Type has bit 2 (`GdaTables::AnimTypeHasFlag(row, 2)`, the look rows lookcenter, lookup and the like).
pub fn is_request_row(data: &dyn Data, row: i32) -> bool {
    // `AnimTypeHasFlag(row, 2)`: the mask is pushed in `CCObject::Play` 0x0069B3D0.
    anim_base::type_(data, row) & 2 != 0
}

/// `CCObject::GetPlayingAnimation` (0x006956B0): the current animation (+0x13C) of the object's animation base,
/// `current` where it has one (+0x154, 0x006956BA), else 0 (0x006956C1). A base's current animation is 0, the movement
/// tree, until its first play (`AnimBase::AnimBase` 0x00A60B50 at 0x00A60C66).
pub fn get_playing_animation(current: Option<i32>) -> i32 {
    current.unwrap_or(0)
}

/// What a play call hands the animation base (`PlayOnAnimBase`): the row shown, its speed, and the blend (the rate 1000
/// over the fade's milliseconds where the call gave a code, else as given).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Played {
    pub row: i32,
    pub speed: f32,
    pub blend: f32,
}

/// What a creature's animation set answers a play call.
pub struct Animation<'a> {
    /// The object has an animation base (+0x154).
    pub base: bool,
    /// `CCCreature::HasAnimation` (0x00694E70) of a row.
    pub has: &'a dyn Fn(i32) -> bool,
    /// `CCCreature::AnimationStepLength` (0x006957A0) of a row, in ms, asked where the blend is a code.
    pub step_ms: &'a dyn Fn(i32) -> i32,
}

/// `CCObject::Play` (0x0069B3D0) of `row` on `object` at `speed` and `blend` (a blend at or under -2.0 is a code: the
/// fade of a share of the row's step, `Animation::BlendLength` 0x00694FE0, as the rate 1000 over its milliseconds). A
/// row whose Type has bit 2 is queued as an animation request and nothing is played. Otherwise the row, or for a
/// creature its replacement (`play_target`), is handed to the base, the pause row's speed first moved by one draw of
/// the C runtime's `rand()` (not on a replacement). A creature's look-at is resumed after it (slot 0x114, 0x006A53D0,
/// which also runs where there is no base to play on); nothing is done where neither the row nor its replacement
/// exists. Returns what the base is handed, if anything.
pub fn play(
    world: &mut World,
    data: &dyn Data,
    object: u32,
    row: i32,
    speed: f32,
    blend: f32,
    animation: &Animation,
) -> Option<Played> {
    let mut blend = blend;
    // The float 0x00AFF63C is -2.0 (0x0069B413); the fade is made from the step length at 0x0069B416.
    if blend <= -2.0 {
        let fade = crate::game::performing::blend_length((animation.step_ms)(row), blend);
        // The rate is the double 0x00AEBC00 (1000.0) over the fade's milliseconds.
        blend = 1000.0 / fade as f32;
    }
    if is_request_row(data, row) {
        // `CCObject::IsAnimationLooping` (0x00695390), which `Play` asks of a request row: the model's tree before the
        // table's Type bit.
        let looping = crate::game::effects::animation::object_animation_loops(world, data, object, row);
        if let Some(requests) = world.made_part(object, Requests::default) {
            requests.queue_play_request(row, looping, speed);
        }
        return None;
    }
    let creature = world.get(object).is_some_and(|o| o.kind == ObjectType::Creature);
    let mut played = None;
    if (animation.has)(row) {
        if animation.base {
            let mut speed = speed;
            if row == PAUSE {
                // The draw at 0x0069B478, over 100.0 (the double 0x00AED110) as a share: the move is made in doubles
                // and stored as a float (0x0069B499) before the speed is added to it.
                let share = f64::from(world.random_mut().crt_rand() % PAUSE_SPEED_DRAWS) / 100.0;
                speed += (share - PAUSE_SPEED_OFFSET) as f32;
            }
            played = Some(Played { row, speed, blend });
        }
    } else {
        let shown = super::rows::play_target(data, row, creature, animation.has)?;
        played = Some(Played {
            row: shown,
            speed,
            blend,
        });
    }
    // Slot 0x114 called at 0x0069B5F3 is `CCCreature::ClearByte_0x250` (0x006A53D0, its jump to the resume at
    // 0x006A53DB).
    if creature && let Some(look) = world.look_at(object) {
        look.resume();
    }
    played
}
