use super::clip_placement::DEFAULT_PERCENTAGE;
use super::{ClipRequest, Placement, compute_clip_placement};
use crate::world::World;
use crate::world::game::Data;

/// The end time of the root motion's lerp in milliseconds (`ApplyAnimationPlacement` 0x007A3370): `ftol(percentage x
/// the clip's length in ms)`, at least 101 (0x65), which it hands to `CCCreature::SetRootMotionEndTime` (0x00695780:
/// the animation's +0xE4, the root motion's end time +0x64, [`crate::ai::movement::root_motion::RootMotion::end_ms`]).
pub fn end_ms(percentage: f32, clip_ms: i32) -> i32 {
    ((percentage * clip_ms as f32) as i32).max(101)
}

/// The share from which `PlayClipTimed` (0x007A4D50) fades a placed clip in: the double 0.01 at 0x00B1B7D8, which the
/// record's float share is compared with as a double (`FCOMP double ptr` at 0x007A4D75), so the float nearest 0.01,
/// just under it, does not reach it.
pub const PLACED_FADE_SHARE: f32 = 0.01_f32.next_up();

/// Whether `PlayClipTimed` (0x007A4D50, the play of `PlayEffectOneShotPlaced` 0x007A7290) fades a placed clip in: at
/// blend 3.0 (the float at 0x00AE7130) where its placement's share is [`PLACED_FADE_SHARE`] or more, else at -1.0
/// (0x00AE2E00), at once (a grab's 0.001). The share decides, not the effect's kind (0x007A4D72..0x007A4D8D).
pub fn placed_clip_fades(p: &Placement) -> bool {
    share_fades(p.percentage)
}

/// The compare of [`placed_clip_fades`] on a record's share (+0x24 of the record, 0x007A4D72..0x007A4D83).
fn share_fades(share: f32) -> bool {
    share >= PLACED_FADE_SHARE
}

/// How `PlayEffectOneShotPlaced` plays an effect's clip: [`super::play_effect_one_shot_placed`]'s answer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlacedPlay {
    /// Where the holder is put and turned as the clip begins; none where the record asks neither (its bytes 0 and 1
    /// clear: `ApplyAnimationPlacement` 0x007A3370 then sets no target).
    pub placement: Option<Placement>,
    /// Whether the clip fades in at blend 3.0 (else it comes at once, -1.0): the record's share against
    /// [`PLACED_FADE_SHARE`].
    pub fades: bool,
}

impl From<Option<Placement>> for PlacedPlay {
    /// The play of a clip placed so or not at all: `ComputeClipPlacement` writes the share whatever it places, the
    /// default where no sync row gives one.
    fn from(placement: Option<Placement>) -> Self {
        let share = placement.map_or(DEFAULT_PERCENTAGE, |p| p.percentage);
        Self {
            placement,
            fades: share_fades(share),
        }
    }
}

/// The table and row of `PlayClipOnce`'s record (0x007A5E80: zero at +0x8 and +0xC, 0x007A5F05 and 0x007A5F09): no sync
/// row, so a partner only turns the actor to it and the share is the default.
const CLIP_ONCE_NO_TABLE: i32 = 0;

/// `CSSubActionHandler::PlayClipOnce` (0x007A5E80): how sub-action 51 (`ExecuteEffect` 0x007AAC10) plays a clip once,
/// its first tick (its flag 0 clear, then set: 0x007A5E9F..0x007A5EB1). Its record holds the partner (+0, its fourth
/// argument), the role (+4, its fifth) and the ground-height byte (+0x10, its sixth) and nothing else: no table nor
/// row, no float 2, no facing asked and a share of 0 (0x007A5EB6..0x007A5F28). `ComputeClipPlacement` (0x007A5A30 at
/// 0x007A5F2C, [`compute_clip_placement`]) places the actor by it, and `PlayClipTimed` (0x007A4D50 at 0x007A5F43) plays
/// the clip faded in by the record's share, which, with no sync row, is the default 0.25: always at blend 3.0.
/// `ExecuteEffect`'s end clip (0x007AB77B) asks no partner and the ground height, which puts its holder on the ground
/// under it; its INSTANT effect's clip (0x007AB605) the effect's creator as the partner, not as initiator, and no
/// ground.
///
/// Not ported: the -3 for a sub-action with no data arrays (0x007A5E96), as its only caller has returned before for one
/// (0x007AAC76); the record's byte +0x28 (slot 0xB0's last argument, its seventh, 0x007A5F3F), which both calls pass 0
/// (0x007AB5F7, 0x007AB76C). The answer, 1 once the sub-action's step is out (`[+0x14] - [+0xC] <= 0`,
/// 0x007A5F4B..0x007A5F53) and 0 before, is the host's timing of the clip's step length (`AnimationStepLength`
/// 0x006957A0, which `PlayClipTimed` adds to the step's start).
pub fn play_clip_once(
    world: &World,
    data: &dyn Data,
    actor: u32,
    partner: u32,
    initiator: bool,
    ground_height: bool,
) -> PlacedPlay {
    let request = ClipRequest {
        ground_height,
        ..ClipRequest::new(partner, initiator, CLIP_ONCE_NO_TABLE, 0)
    };
    PlacedPlay::from(compute_clip_placement(world, data, actor, &request))
}

/// `CSSubActionHandler::PlayClipTimed` (0x007A4D50) of `row` on `object`: the row's step (`AnimationStepLength`
/// 0x006957A0, [`Data::animation_step_length`]), the placement applied over it where the record places anything
/// ([`apply_animation_placement`]), then `Play(row, 1.0, 3.0 or -1.0, resetSyncRate)` by the record's share
/// ([`PlacedPlay::fades`]) through the creature's one play ([`crate::animation::play::played`]); its fourth argument is
/// the record's byte +0x28, which the record's constructor (0x007A23F0) clears and only `PlayClipOnce`'s callers set, so
/// 0 for every call made here. Answers the step's milliseconds, which the sub-action's end time is (`durationMs =
/// elapsedMs + ms`).
pub fn play_clip_timed(world: &mut World, data: &dyn Data, object: u32, row: i32, placed: PlacedPlay) -> i32 {
    let ms = data.animation_step_length(world, object, row);
    if let Some(placement) = placed.placement {
        apply_animation_placement(world, object, ms, &placement);
    }
    // The floats 0x00AE7130 (3.0) and 0x00AE2E00 (-1.0) at 0x007A4D83.
    let blend = if placed.fades {
        3.0
    } else {
        crate::animation::play::BLEND_AT_ONCE
    };
    crate::animation::play::played(world, data, object, row, 1.0, blend, false);
    ms
}

/// `CSSubActionHandler::ApplyAnimationPlacement` (0x007A3370): the root motion's target place where the placement gives
/// one (`SetRootMotionTargetPosition`), its target yaw where it gives one (`SetRootMotionTargetYaw`) with the movement
/// controller's desired facing cleared (`SetDesiredFacing` of the zero vector at 0x007A33CB: the ask kept on the
/// creature, [`crate::game::combat::CreatureData::facing_asked`], which the host's controller carries out), and the
/// end time `max(101, share x ms)` ([`end_ms`]).
pub fn apply_animation_placement(world: &mut World, object: u32, ms: i32, placement: &Placement) {
    if let Some(c) = world.creature_mut(object) {
        c.root_motion
            .place_toward(placement.position, placement.facing, end_ms(placement.percentage, ms));
        if placement.facing.is_some() {
            c.facing_asked = Some(crate::math::Vec3::ZERO);
        }
    }
}
