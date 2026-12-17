//! `CCObject::Play` (0x0069B3D0): what a play call of a row does before the animation base is handed it, and what it
//! does after; the animation requests it queues for the rows whose Type has bit 2 (the look rows), which
//! `CCObject::UpdateMovement` (0x00697C90) starts and ends.

mod messages;
mod requests;
#[cfg(test)]
mod tests;

pub use messages::{AdditivePlay, BLEND_AT_ONCE, RowPlay, StopVoice};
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

/// What the pause's speed move is lowered by, so it spans -0.45 to 0.44: the double at 0x00B0F120 (0x0069B493), the
/// float 0.45 widened (0x3FDCCCCCC0000000).
const PAUSE_SPEED_OFFSET: f32 = 0.45;

/// `CCCreature::Play` (0x006AA7E0) of `row` at `speed` and `blend`, every caller's, the rules' and the host's:
/// [`play`] (`CCObject::Play`) with the creature's
/// clips asked of the host (`HasAnimation` 0x00694E70 and `AnimationStepLength` 0x006957A0: [`Data::has_animation`], a
/// row the host cannot say of taken as had, and [`Data::animation_step_length`]), then, with the fourth argument set or
/// the pause, the pair let go ([`crate::animation::sync_align::after_play`], 0x006AA83B and 0x006AA842) whether or not
/// it had the row (the `HasAnimation` test comes after, 0x006AA84B). A creature that has the row then asks the combat
/// trees for the rows 100 and 110 or 101 and 111 (`SetCombatTrees`): the host that shows the play carries the ask out
/// ([`crate::game::performing::combat_trees_asked_by`]).
///
/// Not ported: `MarkPlacementDirty` (0x006AA8A6): the placement is asked afresh wherever it is read.
pub fn played(
    world: &mut World,
    tables: &dyn Data,
    object: u32,
    row: i32,
    speed: f32,
    blend: f32,
    fourth: bool,
) -> Option<Played> {
    let animation = Animation {
        base: true,
        has: &|world, r| tables.has_animation(world, object, r).unwrap_or(true),
        step_ms: &|world, r| tables.animation_step_length(world, object, r),
    };
    let played = play(world, tables, object, row, speed, blend, &animation);
    if world.get(object).is_some_and(|o| o.kind == ObjectType::Creature) {
        crate::animation::sync_align::after_play(world, object, row, fourth);
    }
    played
}

/// `CCObject::PlayOnAnimBase` (0x006958F0) of the row shown, with its root motion byte set (the 1 `CCObject::Play`
/// pushes): `AnimBase::SetCurrentAnimation` (0x00A5FCC0) records it in the body's rows
/// ([`PlayingRows::play`](crate::animation::playing::PlayingRows::play)), which say whether its clip starts again
/// (`PlayCurrentAnimation` 0x00A5F9C0); a clip started again begins the root motion anew (`RootMotion::Start`
/// 0x00A65BD0: the row's clip where it has a gob track, `AnimClip::HasGobAnim` 0x00A38F20, asked of the host,
/// [`Data::row_root_clip`]; else none, so a clip held before is let go; the time 0, the rate the play's); then
/// `RootMotion::Init` (0x00A65C80) puts its place and facing at the creature's, the looping row kept included. The
/// host is told what to show ([`Played`]). An object with no body records nothing, and its clip is taken as started.
fn play_on_anim_base(world: &mut World, data: &dyn Data, object: u32, row: i32, speed: f32, blend: f32) -> Played {
    let restart = world
        .entity_of(object)
        .and_then(|e| world.ecs_mut().get_mut::<crate::animation::playing::PlayingRows>(e))
        .is_none_or(|mut rows| rows.play(row, Some(data)));
    if restart {
        let clip = data.row_root_clip(world, object, row);
        begin_root_motion(world, object, row, clip, speed);
    } else if let Some(&crate::world::state::object::place::Place {
        position, orientation, ..
    }) = world.place(object)
        && let Some(c) = world.creature_mut(object)
    {
        c.root_motion.init(position, orientation);
    }
    let played = Played {
        object,
        row,
        speed,
        blend,
        restart,
    };
    world.tell(played);
    played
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
pub fn begin_root_motion(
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

/// What a play call hands the animation base (`PlayOnAnimBase` 0x006958F0), told to the host, which shows it: the
/// object, the row shown, its speed, the blend (the rate 1000 over the fade's milliseconds where the call gave a code,
/// else as given), and whether its clip starts again (`AnimBase::PlayCurrentAnimation` 0x00A5F9C0).
#[derive(Clone, Copy, Debug, PartialEq, bevy_ecs::message::Message)]
pub struct Played {
    pub object: u32,
    pub row: i32,
    pub speed: f32,
    pub blend: f32,
    pub restart: bool,
}

/// Part of `CCObject::Play` (0x0069B3D0): the blend code at 0x0069B413 and step length at 0x0069B416.
fn play_blend(blend: f32, step_ms: impl FnOnce() -> i32) -> f32 {
    if blend <= crate::game::performing::BLEND_CODE_FIFTH {
        // The rate is the double 0x00AEBC00 (1000.0) over the fade's milliseconds.
        1000.0 / crate::game::performing::blend_length(step_ms(), blend) as f32
    } else {
        blend
    }
}

fn play_speed(row: i32, speed: f32, draw: impl FnOnce() -> u32) -> f32 {
    if row != PAUSE {
        return speed;
    }
    // The draw at 0x0069B478 over 100.0 (the double 0x00AED110), less the offset, stored as a float
    // (0x0069B499) before the speed is added: each step a float's by the game thread's 24-bit x87.
    let share = (draw() % PAUSE_SPEED_DRAWS) as f32 / 100.0;
    speed + (share - PAUSE_SPEED_OFFSET)
}

/// The animation base's share of [`played`] for a figure with no world object (a stage clone or a paperdoll).
/// The host has found the row's clip. Its blend, pause speed and replay rule are the same as a creature's.
/// There is no object to notify, move or untie. A headless player with no random stream keeps the supplied speed.
pub fn play_body(
    rows: &mut super::playing::PlayingRows,
    data: Option<&dyn Data>,
    row: i32,
    speed: f32,
    blend: f32,
    step_ms: i32,
    random: Option<&mut crate::random::Randoms>,
) -> Played {
    Played {
        object: crate::scripting::value::OBJECT_INVALID,
        row,
        speed: random.map_or(speed, |random| play_speed(row, speed, || random.crt_rand())),
        blend: play_blend(blend, || step_ms),
        restart: rows.play(row, data),
    }
}

/// What a creature's animation set answers a play call.
pub struct Animation<'a> {
    /// The object has an animation base (+0x154).
    pub base: bool,
    /// `CCCreature::HasAnimation` (0x00694E70) of a row.
    pub has: &'a dyn Fn(&World, i32) -> bool,
    /// `CCCreature::AnimationStepLength` (0x006957A0) of a row, in ms, asked where the blend is a code.
    pub step_ms: &'a dyn Fn(&World, i32) -> i32,
}

/// `CCObject::Play` (0x0069B3D0) of `row` on `object` at `speed` and `blend` (a blend at or under -2.0 is a code: the
/// fade of a share of the row's step, `Animation::BlendLength` 0x00694FE0, as the rate 1000 over its milliseconds), the
/// host showing what it is told ([`Played`]). In the exe's order: a row whose Type has bit 2 is queued as an animation
/// request and nothing is played; otherwise the row, or for a creature its replacement (`play_target`), is handed to
/// the base ([`play_on_anim_base`]), the pause row's speed first moved by one draw of the C runtime's `rand()` (not on
/// a replacement); a creature's look-at is resumed after it (slot 0x114, 0x006A53D0, which also runs where there is no
/// base to play on); nothing is done where neither the row nor its replacement exists. Returns what the base is
/// handed, if anything. A creature's play is [`played`]'s.
pub fn play(
    world: &mut World,
    data: &dyn Data,
    object: u32,
    row: i32,
    speed: f32,
    blend: f32,
    animation: &Animation,
) -> Option<Played> {
    let creature = world.get(object).is_some_and(|o| o.kind == ObjectType::Creature);
    'object: {
        let blend = play_blend(blend, || (animation.step_ms)(world, row));
        if is_request_row(data, row) {
            // `CCObject::IsAnimationLooping` (0x00695390), which `Play` asks of a request row: the model's tree before
            // the table's Type bit.
            let looping = crate::game::effects::animation::object_animation_loops(world, data, object, row);
            if let Some(requests) = world.made_part(object, Requests::default) {
                requests.queue_play_request(row, looping, speed);
            }
            break 'object None;
        }
        let shown = super::rows::play_target(data, row, creature, |r| (animation.has)(world, r))?;
        let played = if shown != row {
            Some(play_on_anim_base(world, data, object, shown, speed, blend))
        } else if animation.base {
            let speed = play_speed(row, speed, || world.random_mut().crt_rand());
            Some(play_on_anim_base(world, data, object, row, speed, blend))
        } else {
            None
        };
        // Slot 0x114 called at 0x0069B5F3 is `CCCreature::ClearByte_0x250` (0x006A53D0, its jump to the resume at
        // 0x006A53DB).
        if creature && let Some(look) = world.look_at(object) {
            look.resume();
        }
        played
    }
}
