use crate::math::{Quat, Vec3};
use crate::world::World;
use crate::world::game::Data;

/// Where a creature that begins to show an effect's one-shot clip is put and turned: sub-action 51 starts the clip
/// through `0x007A7290` when the effect's int 3 (`EFFECT_INTEGER_DONT_INTERPOLATE`, the +0x54 array) and its flag 0 are
/// 0 (0x007AB1A5..0x007AB1BC; DAOLib dev/ANIMATION.md, "Sync abilities"), and so does the effects holder's slot 29
/// (`CCCreature` 0x006B9170, at 0x006B9251) for an effect it is handed (with int 3 set, slot 29 plays the clip through
/// slot 0xB0 instead, unplaced); `0x007A7290` makes the record (`0x007A6DA0`), `0x007A5A30` computes the result from it
/// and `0x007A4D50` (PlayClipTimed) plays the clip with it through `ApplyAnimationPlacement` 0x007A3370: the place is
/// the root-motion object's target and the facing its target yaw, which its update (0x00A65ED0) lerps to over
/// `percentage` of the clip's length ([`super::end_ms`]); only a clip with a gob track then moves its holder. Paragon keeps no
/// engine flags, so flag 0 is 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// The game's coordinates, where it is moved; none where it stays.
    pub position: Option<Vec3>,
    /// The engine's facing (degrees, 0 along +y, `Place::facing`), where it is turned; none where it is not.
    pub facing: Option<f32>,
    /// The share of the clip's length the lerp takes: the sync row's `Percentage` (0.001 for a grab, 0.1 for an
    /// overwhelm), else the record's 0.25 (0x00AFF3E8). A share, not seconds (0x007A33D0..0x007A33E5, DAOLib
    /// dev/ANIMATION.md at b38ce35).
    pub percentage: f32,
}

/// The record's share when no sync row gives one (0x007A5A30, 0x00AFF3E8).
pub(super) const DEFAULT_PERCENTAGE: f32 = 0.25;
/// The epsilon 0x007A5A30 compares the effect's float 2 with.
pub(super) const EPSILON: f32 = 1e-6;

/// `a + k * unit(b - a)`'s step: a point at k along the unit vector from `from` to `to`, from `to`.
pub(super) fn along_from(to: Vec3, from: Vec3, k: f32) -> Vec3 {
    // `Vector3::Normalized` (the calls past 0x007A5A30's two `< -1e-6` compares): (1, 0, 0) for no difference.
    to + (to - from).normalized() * k
}

/// The request `ComputeClipPlacement` (0x007A5A30) is handed: the record of a clip's placement, which three callers
/// fill. A sync effect's (`SyncEffectPlacement` 0x007A6DA0, [`super::placement`]), an interaction's (sub-action 53,
/// `InteractWithObject` 0x007A6EA0 through `PlayClipWithPlacement` 0x007A6C10, zeroed but for its partner, its role,
/// its table (123 or 124) and its row:
/// [`ClipRequest::new`]) and a deathblow's (`DeathblowParams`, the constructor
/// 0x00742D60 zeroing all of it; its fields set by `Commands::DeathblowStart` 0x00745E10: [`super::deathblow_request`]). The
/// offsets are the exe's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClipRequest {
    /// +0: the partner's object id (-1, [`OBJECT_INVALID`](crate::scripting::value::OBJECT_INVALID), for none).
    pub partner: u32,
    /// +4: the actor is the initiator of the pair (the attacker, the holder that made the effect).
    pub initiator: bool,
    /// +8: the sync placement table (0 for none: its row then holds no `Percentage`, `GdaTables::GetSyncPlacement`
    /// 0x005CA7B0).
    pub table: i32,
    /// +0xC: its row.
    pub row: i32,
    /// +0x10: put the actor on the ground last (`CCArea::GetGroundHeight` 0x0073D520 of its area, slot 0xA0, at
    /// 0x007A5E62). Zero in the sync effect's, the interaction's and the deathblow's records; `PlayClipOnce`
    /// (0x007A5E80) stores its sixth argument here (0x007A5F1C), which `ExecuteEffect` (0x007AAC10) passes as 1, with
    /// no partner, at 0x007AB76E and as 0 at 0x007AB5F9.
    pub ground_height: bool,
    /// +0x14: the effect's float 2 (`EFFECT_FLOAT_KNOCKBACK_DISTANCE`); below 0 pulls the actor to that distance from
    /// the partner, above 0 moves it that far back along its facing.
    pub float2: f32,
    /// +0x18: the facing, in degrees, [`Self::face_float0`] asks for.
    pub float0: f32,
    /// +0x20: the point [`Self::face_point`] asks for.
    pub point: Vec3,
    /// +0x30: face float 0 (the effect's int 1 is 1).
    pub face_float0: bool,
    /// +0x31: face the point, and skip the partner's row (the effect's int 1 is 2).
    pub face_point: bool,
    /// +0x38: the share of the clip's length the lerp takes; 0 or less is [`DEFAULT_PERCENTAGE`].
    pub percentage: f32,
}

impl ClipRequest {
    /// A request with everything but the partner, the role, the table and the row zero, as `PlayClipWithPlacement`'s
    /// (0x007A6C10) and `DeathblowParams`' (0x00742D60) are.
    pub fn new(partner: u32, initiator: bool, table: i32, row: i32) -> Self {
        Self {
            partner,
            initiator,
            table,
            row,
            ground_height: false,
            float2: 0.0,
            float0: 0.0,
            point: Vec3::ZERO,
            face_float0: false,
            face_point: false,
            percentage: 0.0,
        }
    }
}

/// `CSSubActionHandler::ComputeClipPlacement` (0x007A5A30): where the actor is put and which way it is turned as it
/// plays a clip, by `req` (the rule is the pseudo-code of DAOLib dev/ANIMATION.md, "The placement", read again here
/// against the disassembly), `None` where it is neither (the exe's two flags, bytes 0 and 1 of its output, both clear).
/// - With a partner other than the actor (`GetObjectById` 0x005D5BE0, any object; the actor's own id compared,
///   0x007A5AC3, and the +0x31 byte, 0x007A5ACB) and no point to face (+0x31): where the table has a row
///   (`GetSyncPlacement`: `Percentage` above 0) the actor goes to the partner's place plus `Distance` along the
///   partner's orientation turned by -`AngleTarg` (the initiator) or `AngleATK`, and faces the partner's orientation
///   reversed plus `AngleATK` (the initiator) or `AngleTarg`, over the row's `Percentage` (`GetSyncPlacement` is called
///   at 0x007A5B1C); else it only turns to the partner. A float 2 below -1e-6 then puts it |float 2| from the partner
///   on the line between them.
/// - Facing float 0 (+0x30), or the point (+0x31: or away from it and |float 2| from it with a float 2 below -1e-6).
/// - A float 2 above 1e-6 moves it that far back along its facing.
/// - The ground-height byte (+0x10) then puts it on the ground ([`Data::ground_height`]).
///
/// The partner's orientation vector (0, 1, 0) at rest is `Vector3::UnitY` (0x00C30260). The angles are in degrees
/// (`FromYawPitchRoll` 0x004EE200). A yaw of +a turns a facing by +a: `FromYawPitchRoll` (0x004EE200) is
/// `FromAxisAngle` (0x004CBC40, cos and sin of half the angle) about +z of the angle in degrees, and `RotateVector`
/// (0x004CB6D0) of such a quaternion takes (x, y) to (x cos a - y sin a, x sin a + y cos a).
pub fn compute_clip_placement(world: &World, data: &dyn Data, actor: u32, req: &ClipRequest) -> Option<Placement> {
    let me = world.place(actor)?;
    let float2 = req.float2;
    let (mut position, mut facing, mut percentage) = (
        me.position,
        me.facing(),
        if req.percentage <= 0.0 {
            DEFAULT_PERCENTAGE
        } else {
            req.percentage
        },
    );
    let (mut turned, mut moved) = (false, false);
    if let (Some(p), Some(p_place)) = (world.get(req.partner), world.place(req.partner))
        && p.id != actor
        && !req.face_point
    {
        let float = |column: &str| data.m2da_float(req.table, column, req.row, "");
        // `GetSyncPlacement` (0x005CA7B0) writes the share only where it answers true, and reads the three other
        // columns into zeroes (the locals are set 0.0 before the call).
        let row = float("Percentage").filter(|&x| x > 0.0).map(|pct| {
            (
                pct,
                float("AngleATK").unwrap_or(0.0),
                float("AngleTarg").unwrap_or(0.0),
                float("Distance").unwrap_or(0.0),
            )
        });
        if let Some((pct, atk, targ, distance)) = row {
            percentage = pct;
            let (turn, then) = if req.initiator { (-targ, atk) } else { (atk, targ) };
            // The partner's orientation vector (+0x130) as it is, turned by `Quaternion::FromYawPitchRoll` of the row's
            // angle in degrees through `RotateVector`, times the distance, from the partner's place.
            position =
                p_place.position + Quat::from_yaw_pitch_roll(turn, 0.0, 0.0).rotate(p_place.orientation) * distance;
            moved = true;
            // The partner's orientation reversed (`Vector::ToAngle` 0x004EE570 of its negated +0x130), turned by
            // `then`.
            facing = crate::game::commands::facing_from((-p_place.orientation).to_angle() + then);
        } else {
            facing = (p_place.position - position).to_angle();
        }
        turned = true;
        if float2 < -EPSILON {
            position = along_from(p_place.position, position, float2);
            moved = true;
        }
    }
    if req.face_float0 {
        facing = req.float0;
        turned = true;
    } else if req.face_point {
        if float2 >= -EPSILON {
            facing = (req.point - position).to_angle();
        } else {
            facing = (position - req.point).to_angle();
            position = along_from(req.point, position, float2);
            moved = true;
        }
        turned = true;
    }
    if float2 > EPSILON {
        // `Vector3::UnitY` turned by `FromYawPitchRoll` of the facing in degrees (`RotateVector`), times float 2, taken
        // off.
        position -= Quat::from_yaw_pitch_roll(facing, 0.0, 0.0).rotate(Vec3::Y) * float2;
        moved = true;
    }
    if req.ground_height {
        // The place's z the ground's under it (`GetGroundHeight` 0x0073D520 at 0x007A5E62, stored at +0x18), where the
        // host has a ground; moved either way (byte 1 at 0x007A5E6A).
        if let Some(z) = data.ground_height(position) {
            position.z = z;
        }
        moved = true;
    }
    (turned || moved).then_some(Placement {
        position: moved.then_some(position),
        facing: turned.then_some(facing),
        percentage,
    })
}
