//! `CCObject::Play` (0x0069B3D0): what a play call of a row does before the animation base is handed it, and what it
//! does after; the animation requests it queues for the rows whose Type has bit 2 (the look rows), which
//! `CCObject::UpdateMovement` (0x00697C90) starts and ends.

mod messages;
mod requests;
#[cfg(test)]
mod tests;

pub use messages::{AdditivePlay, AppearClip, IdlePlay, PausePlay};
#[cfg(test)]
pub(crate) use messages::{additive_plays_told, pause_plays_told};
pub use requests::{Request, RequestStep, Requests};

use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// The pause row, whose speed `Play` moves by `(rand() % 90) / 100 - 0.45` (0x0069B476).
const PAUSE: i32 = 1;

/// The draws a pause's speed move is taken from, `rand() % 90`: the 0x5A of `CCObject::Play` at 0x0069B47E.
const PAUSE_SPEED_DRAWS: u32 = 90;

/// What the pause's speed move is lowered by, so it spans -0.45 to 0.44: the double 0.45 at 0x00B0F120 (0x0069B493).
const PAUSE_SPEED_OFFSET: f64 = 0.45;

/// A row whose Type has bit 2 (`GdaTables::AnimTypeHasFlag(row, 2)`, the look rows lookcenter, lookup and the like).
pub fn is_request_row(data: &dyn Data, row: i32) -> bool {
    // `AnimTypeHasFlag(row, 2)`: the mask is pushed in `CCObject::Play` 0x0069B3D0.
    data.m2da_int(crate::tables::anim_base::ID, "Type", row, "")
        .unwrap_or(0)
        & 2
        != 0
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
