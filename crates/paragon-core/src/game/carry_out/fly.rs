//! Flight clip selection and distance/angle rules (`CSSubActionHandler::Fly` 0x007A2B60).

use crate::math::Vec3;
use crate::world::World;

/// `s_flyMaxDistance` (0x00C0F6AC, a float in the exe's data: 30.0): the furthest `Fly` (sub-action 47) goes.
pub(crate) const FLY_MAX_DISTANCE: f32 = 30.0;
/// `s_flyTurnMaxDistance` (0x00C0F6A8: 15.0): within it the clip is the turn's (251), else the flight's (252).
pub(crate) const FLY_TURN_MAX_DISTANCE: f32 = 15.0;
/// `s_flySmallTurnMaxDegrees` (0x00C0F6B4: 45.0) and `s_flyMediumTurnMaxDegrees` (0x00C0F6B8: 120.0): where the turn
/// clips change.
pub(crate) const FLY_SMALL_TURN_DEGREES: f32 = 45.0;
pub(crate) const FLY_MEDIUM_TURN_DEGREES: f32 = 120.0;
/// `s_flyDefaultEventFraction` (0x00C0F6B0: 0.7): where in the clip the flight's impact falls when it has no event 36.
pub(crate) const FLY_DEFAULT_EVENT_FRACTION: f32 = 0.7;
/// The clips `Fly` plays: 252 (flight), 251 (turn in place), and the turns by angle.
pub(crate) const FLY_CLIP: i32 = 0xFC;
pub(crate) const FLY_TURN_CLIP: i32 = 0xFB;

/// What a flight clip's events say (`AnimBase::ClipEventsEntry::GetEventTimeMs`, events 35 and 36), in milliseconds, -1
/// for none, and the clip's length.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlyClip {
    pub collision_ms: i32,
    pub impact_ms: i32,
    pub length_ms: i32,
}

/// What `CSSubActionHandler::Fly` (sub-action 47, 0x007A2B60) decides.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fly {
    /// Already there and facing it: done, 1.
    Done,
    /// Fails with this answer (-1 not a creature, -4 too far or no straight way).
    Failed(i32),
    /// Plays the clip (a new sub-action 37 of it, flags 1 and 2, the point, `facing` and the impact's `fraction` of the
    /// clip), answer 1; `no_collision` where the clip has no event 35, when the creature's controller collision is
    /// switched off.
    Play {
        clip: i32,
        facing: f32,
        fraction: f32,
        no_collision: bool,
    },
}

/// `CSSubActionHandler::Fly`: `distance` is from the creature to the point and `angle` the signed difference of its
/// facing from the point's `to_facing` (degrees; the exe's `SignedAngleBetween` of the facing vector against the
/// target's, sign a.x b.y - a.y b.x, which is sin(facing - to_facing)). The first step (`first`, flag 0 unset) asks the
/// host if the way is straight (`CanWalkStraight`, `walks`). Within the creature's `personal_space` and under 15 m the
/// turn clips by angle (`has_clip` is `HasAnimation`): over 120 degrees 367/368, from 45 to 120 288/289, else 370/369,
/// the facing turned with them.
pub fn fly(
    distance: f32,
    angle: f32,
    to_facing: f32,
    personal_space: f32,
    first: bool,
    walks: bool,
    has_clip: &dyn Fn(i32) -> bool,
    clip_events: &dyn Fn(i32) -> Option<FlyClip>,
) -> Fly {
    if distance < 1e-6 && angle.abs() < 1e-6 {
        return Fly::Done;
    }
    if distance > FLY_MAX_DISTANCE || (first && !walks) {
        return Fly::Failed(-4);
    }
    let mut clip = FLY_CLIP;
    let mut facing = to_facing;
    if distance < FLY_TURN_MAX_DISTANCE {
        clip = FLY_TURN_CLIP;
        if distance < personal_space {
            // (clip, turn): the right turns are the positive angles.
            let pick = if angle <= 0.0 {
                if angle <= -FLY_SMALL_TURN_DEGREES {
                    if angle < -FLY_MEDIUM_TURN_DEGREES {
                        (0x170, -180.0)
                    } else {
                        (0x121, -90.0)
                    }
                } else {
                    (0x172, -30.0)
                }
            } else if angle >= FLY_SMALL_TURN_DEGREES {
                if angle > FLY_MEDIUM_TURN_DEGREES {
                    (0x16f, 180.0)
                } else {
                    (0x120, 90.0)
                }
            } else {
                (0x171, 30.0)
            };
            if has_clip(pick.0) {
                clip = pick.0;
                facing += pick.1;
            }
        }
    }
    let events = clip_events(clip);
    let mut fraction = FLY_DEFAULT_EVENT_FRACTION;
    if let Some(e) = events
        && e.impact_ms != -1
        && e.length_ms > 0
    {
        fraction = e.impact_ms as f32 / e.length_ms as f32;
    }
    Fly::Play {
        clip,
        facing,
        fraction,
        no_collision: events.is_none_or(|e| e.collision_ms == -1),
    }
}

/// The answer `CSSubActionHandler::Fly` gives an owner that is not a creature (slot 0x10's cast null, 0x007A2BA3): `OR
/// EAX, -1` at 0x007A3075.
const FLY_NOT_A_CREATURE: i32 = -1;

/// `CSSubActionHandler::Fly` (sub-action 47, 0x007A2B60) of `creature` toward `place`, the command's location as
/// `FlyStart` (0x00742C30) copies it into the sub-action: vector 0 the point, vector 1 the orientation
/// ([`Location::vector`](crate::game::commands::Location::vector)). A creature missing from the world, or an object
/// that is not one, answers [`FLY_NOT_A_CREATURE`]. Otherwise the inputs of [`fly`]:
///
/// - the distance on the ground: the creature's position less the point (`SUBPS` at 0x007A2BFF), its x and y squared
///   and summed, its z multiplied out as `0 * 0` (`FLDZ; FMUL` at 0x007A2C1A), the sum's square root (`_CIsqrt` at
///   0x007A2C28);
/// - `to_facing`, the orientation's bearing (`ToAngle` at 0x007A2BEA, [`Vec3::to_angle`]);
/// - the angle, `SignedAngleBetween` (0x004D4D10, at 0x007A2C8D) of the flat direction of that bearing, (sin -a, cos
///   -a, 0) with a in radians by the double 0x00AF14C0 rounded to a float (0x007A2C4F to 0x007A2C89), against the
///   creature's orientation vector (+0x130);
/// - the straight-walk test, asked only where the data's flag 0 (`skip_walk_test`, `CommandFly`'s second int) is clear
///   (0x007A2D19): `walks(from, to)` is `Pathfinding::World::CanWalkStraight` (0x00A46710, flags 1 and 1) from the
///   creature's position to the point;
/// - `personal_space`, the creature's slot 0x9C (`CCCreature::PersonalSpace` 0x006A21A0), and the clips (`has_clip`,
///   `clip_events`), the host's.
pub(crate) fn fly_at(
    world: &World,
    creature: u32,
    place: &crate::game::commands::Location,
    skip_walk_test: bool,
    personal_space: f32,
    walks: &dyn Fn(Vec3, Vec3) -> bool,
    has_clip: &dyn Fn(i32) -> bool,
    clip_events: &dyn Fn(i32) -> Option<FlyClip>,
) -> Fly {
    let (Some(_), Some(o)) = (
        world
            .get(creature)
            .filter(|o| o.kind == crate::world::state::object::ObjectType::Creature),
        world.place(creature),
    ) else {
        return Fly::Failed(FLY_NOT_A_CREATURE); // 0x007A3075
    };
    let point = place.position;
    let to_facing = place.vector().to_angle(); // CALL 0x004EE570 at 0x007A2BEA
    let (dx, dy) = (o.position.x - point.x, o.position.y - point.y);
    let distance = (dx * dx + dy * dy + 0.0 * 0.0).sqrt(); // 0x007A2C12 to 0x007A2C28
    // FCHS, FMUL double [0x00AF14C0]
    let radians = crate::math::angle::degrees_to_radians(-to_facing);
    let (sin, cos) = f64::from(radians).sin_cos(); // FSINCOS at 0x007A2C5D
    let angle = Vec3::new(sin as f32, cos as f32, 0.0).signed_angle_between(o.orientation); // CALL 0x004D4D10 at 0x007A2C8D
    let walk_test = !skip_walk_test; // CALL 0x00A5A280 (GetFlag(0)) at 0x007A2D19
    let straight = walk_test && walks(o.position, point); // CALL 0x00A46710 at 0x007A2D84
    fly(
        distance,
        angle,
        to_facing,
        personal_space,
        walk_test,
        straight,
        has_clip,
        clip_events,
    )
}
