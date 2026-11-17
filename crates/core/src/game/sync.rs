//! Sync abilities: two creatures held in one animation, the grabs and the overwhelms (read 2026-10-24 in the GOG exe for
//! the monsters' talents; DAOLib dev/ANIMATION.md, "Monsters' attack trees", has the clips). The scripts make each one
//! of two effects: the attacker's (`EFFECT_TYPE_GRABBING` 1029, `OVERWHELMING` 1043, put on itself at the ability's
//! first impact, its object 1 the victim, with `EFFECT_INTEGER_DONT_INTERPOLATE`) and the victim's (`GRABBED` 1028,
//! `OVERWHELMED` 1042, put on it at the next impact, its creator the attacker). The engine knows them as sync effects
//! by their ability's row in `syncabilityanimations` (m2da 101: Percentage, Distance, AngleATK, AngleTarg), shows each
//! as any effect with an animation is shown (ExecuteEffect's sub-action 51), refuses one at its apply when its holder
//! already shows as strong an effect or stands too far from its partner, and places the creature that shows one next
//! to its partner by the row. The attacker's clip's impacts are the ability's (`ability::effect_shown`,
//! `ability::animation_impact`). An effect's animation and priority are the effects' own (`EffectData::animation`, set
//! when the effect is made, and `effects::animation_priority`, 0x00A65380).

use crate::game::effects::EffectData;
use crate::game::effects::animation::{animation_priority, top_animation_effect};
use crate::math::{Quat, Vec3};
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::game::Data;

/// m2da_base's `Sync Ability Animations` (syncabilityanimations.gda): by ability, the pair's placement.
pub const TABLE_SYNC_ABILITIES: i32 = 101;
/// script.ldf's grab and overwhelm effects (effect_constants_h.nss).
pub const TYPE_GRABBED: i32 = 1028;
pub const TYPE_GRABBING: i32 = 1029;
pub const TYPE_OVERWHELMED: i32 = 1042;
pub const TYPE_OVERWHELMING: i32 = 1043;
/// The native types with an apply handler of their own (1 to 11): the sync rules of the apply are not theirs.
const LAST_NATIVE: i32 = 11;
/// EFFECT_TYPE_DEATH: its sync test is its int 0 (0x00A653D0).
const TYPE_DEATH: i32 = 7;
/// `EFFECT_INTEGER_DONT_INTERPOLATE` (effect_constants_h.nss: 3), the engine int sub-action 51 reads before it places
/// a creature (the unsync death sets it too, effects.rs).
const DONT_INTERPOLATE: usize = 3;
/// What the apply allows beyond the row's Distance before it refuses a sync effect (0x007A107A: `Distance + 1.0`).
const DISTANCE_SLACK: f32 = 1.0;

/// Whether an effect is a sync effect (`0x00A653D0`; its matcher `EffectMatcher::IsSync` 0x0079F2C0 answers this): a death by its int 0 above 0 (a deathblow's sync death); any
/// other with an ability, a priority above 0 and an animation, whose ability has a `syncabilityanimations` row with
/// `Percentage` above 0 (column hash 0x414A699C).
pub fn is_sync(data: &dyn Data, e: &EffectData) -> bool {
    if e.kind == TYPE_DEATH {
        return e.ints.first().copied().unwrap_or(0) > 0;
    }
    e.ability != 0
        && animation_priority(e) > 0
        && e.animation != 0
        && data
            .m2da_float(TABLE_SYNC_ABILITIES, "Percentage", e.ability, "")
            .is_some_and(|p| p > 0.0)
}

/// A sync effect's partner (`0x0079F510`): the effect's object 1 when its holder made it (`0x0079F4F0`: the creator
/// +0x40 is the holder; the attacker's GRABBING), else its creator (the victim's GRABBED: the attacker).
pub fn partner(holder: u32, e: &EffectData) -> u32 {
    if e.creator == holder {
        e.objects.get(1).copied().unwrap_or(OBJECT_INVALID)
    } else {
        e.creator
    }
}

/// Why the apply (`0x007A0E30`, 0x007A0F21..0x007A10FA) refuses a sync effect of a type with no handler of its own, or
/// none: its holder's top effect is at least as strong (its priority not below the new one's), or the holder stands
/// farther from the effect's partner than the ability's `Distance` (hash 0x909085DA) and a metre. A refused effect is
/// made invalid (0x00424030), raises no APPLY_EFFECT and is not kept, and its creator's effects of its ability by it
/// are removed (the filters `AbilityIs` and `CreatorIs`, read in 0x007A0E30).
///
/// The second answer says which: true when outranked (the creator's effects go), false when too far (the partner's).
pub fn refusal(world: &World, data: &dyn Data, holder: u32, e: &EffectData) -> Option<(&'static str, bool)> {
    if (1..=LAST_NATIVE).contains(&e.kind) || !is_sync(data, e) {
        return None;
    }
    // The holder's top effect (creature +0x158 through 0x004621C0, `effects::top_animation_effect`).
    let top = world.get(holder).and_then(top_animation_effect).map(animation_priority);
    if top.is_some_and(|top| top >= animation_priority(e)) {
        return Some(("its holder shows an effect as strong", true));
    }
    let distance = data.m2da_float(TABLE_SYNC_ABILITIES, "Distance", e.ability, "")?;
    let (a, b) = (world.get(holder)?, world.get(partner(holder, e))?);
    let d = a.position.distance(b.position);
    (d > distance + DISTANCE_SLACK).then_some(("its holder is too far from its partner", false))
}

/// Where a creature that begins to show an effect's one-shot clip is put and turned: sub-action 51 starts the clip through
/// `0x007A7290` when the effect's int 3 (`EFFECT_INTEGER_DONT_INTERPOLATE`, the +0x54 array) and its flag 0 are 0
/// (0x007AB1A5..0x007AB1BC; DAOLib dev/ANIMATION.md, "Sync abilities"), and so does the effects holder's slot 29
/// (`CCCreature` 0x006B9170, at 0x006B9251) for an effect it is handed (with int 3 set, slot 29 plays the clip through
/// slot 0xB0 instead, unplaced); `0x007A7290` makes the record (`0x007A6DA0`), `0x007A5A30` computes the result
/// from it and `0x007A4D50` (PlayClipTimed) plays the clip with it through `ApplyAnimationPlacement` 0x007A3370: the
/// place is the root-motion object's target and the facing its target yaw, which its update (0x00A65ED0) lerps to over
/// `percentage` of the clip's length ([`end_ms`]); only a clip with a gob track then moves its holder. Paragon keeps no
/// engine flags, so flag 0 is 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// The game's coordinates, where it is moved; none where it stays.
    pub position: Option<Vec3>,
    /// The engine's facing (degrees, 0 along +y, `Object::facing`), where it is turned; none where it is not.
    pub facing: Option<f32>,
    /// The share of the clip's length the lerp takes: the sync row's `Percentage` (0.001 for a grab, 0.1 for an
    /// overwhelm), else the record's 0.25 (0x00AFF3E8). A share, not seconds (0x007A33D0..0x007A33E5, DAOLib
    /// dev/ANIMATION.md at b38ce35).
    pub percentage: f32,
}

/// The effect's engine ints, floats and vector the record (`SyncEffectPlacement` 0x007A6DA0) reads: `GetInteger(1)` (0x007A6E38 and 0x007A6E58,
/// how to face), `GetFloat(2)` (0x007A6E2B, the knockback distance) and `GetVector(2)` (0x007A6E6B, the point).
const RECORD_INT_FACING: usize = 1;
/// `GetFloat(2)` at 0x007A6E2B.
const RECORD_FLOAT_DISTANCE: usize = 2;
/// `GetVector(2)` at 0x007A6E6B.
const RECORD_VECTOR_POINT: usize = 2;
/// The values of the effect's int 1 that ask to face float 0 (`CMP EAX, 0x1` at 0x007A6E3D) and the point (`CMP EAX, 0x2` at 0x007A6E5D).
const FACE_FLOAT0: i32 = 1;
/// `CMP EAX, 0x2` at 0x007A6E5D.
const FACE_POINT: i32 = 2;
/// The record's share when no sync row gives one (0x007A5A30, 0x00AFF3E8).
const DEFAULT_PERCENTAGE: f32 = 0.25;
/// The epsilon 0x007A5A30 compares the effect's float 2 with.
const EPSILON: f32 = 1e-6;

/// `a + k * unit(b - a)`'s step: a point at k along the unit vector from `from` to `to`, from `to`.
fn along_from(to: Vec3, from: Vec3, k: f32) -> Vec3 {
    // `Vector3::Normalized` (the calls past 0x007A5A30's two `< -1e-6` compares): (1, 0, 0) for no difference.
    to + (to - from).normalized() * k
}

/// The end time of the root motion's lerp in milliseconds (`ApplyAnimationPlacement` 0x007A3370): `ftol(percentage x the
/// clip's length in ms)`, at least 101 (0x65), which it hands to `CCCreature::SetRootMotionEndTime` (0x00695780: the animation's +0xE4,
/// the root motion's end time +0x64, [`crate::game::end_shared::RootHold::end_ms`]).
pub fn end_ms(percentage: f32, clip_ms: i32) -> i32 {
    ((percentage * clip_ms as f32) as i32).max(101)
}

/// The share from which `PlayClipTimed` (0x007A4D50) fades a placed clip in: the double 0.01 at 0x00B1B7D8, which the record's
/// float share is compared with as a double (`FCOMP double ptr` at 0x007A4D75), so the float nearest 0.01, just under it, does not
/// reach it.
pub const PLACED_FADE_SHARE: f64 = 0.01;

/// Whether `PlayClipTimed` (0x007A4D50, the play of `PlayEffectOneShotPlaced` 0x007A7290) fades a placed clip in: at blend 3.0
/// (the float at 0x00AE7130) where its placement's share is [`PLACED_FADE_SHARE`] or more, else at -1.0 (0x00AE2E00), at once (a
/// grab's 0.001). The share decides, not the effect's kind (0x007A4D72..0x007A4D8D).
pub fn placed_clip_fades(p: &Placement) -> bool {
    share_fades(p.percentage)
}

/// The compare of [`placed_clip_fades`] on a record's share (+0x24 of the record, 0x007A4D72..0x007A4D83).
fn share_fades(share: f32) -> bool {
    f64::from(share) >= PLACED_FADE_SHARE
}

/// How `PlayEffectOneShotPlaced` plays an effect's clip: [`play_effect_one_shot_placed`]'s answer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlacedPlay {
    /// Where the holder is put and turned as the clip begins; none where the record asks neither (its bytes 0 and 1 clear:
    /// `ApplyAnimationPlacement` 0x007A3370 then sets no target).
    pub placement: Option<Placement>,
    /// Whether the clip fades in at blend 3.0 (else it comes at once, -1.0): the record's share against [`PLACED_FADE_SHARE`].
    pub fades: bool,
}

/// `CSSubActionHandler::PlayEffectOneShotPlaced` (0x007A7290): an effect's one-shot clip (its animation, +0x34 at 0x007A72DD)
/// played placed. It fills the placement's record through `SyncEffectPlacement` (0x007A6DA0 at 0x007A72CE: [`placement`]; the
/// record's side that writes the creature, the maker's dwarf offset, is [`sync_effect_record`]) and plays the clip with it through
/// `PlayClipTimed` (0x007A4D50 at 0x007A72E8), which fades it in by the record's share whether or not the record places the
/// holder: `ComputeClipPlacement` (0x007A5A30) stores the share before it looks for a partner, so a holder with no partner and
/// nothing else to face is played at the default share's blend, 3.0, not at its callers' own. `None` where the effect's int 3 is
/// set: neither caller plays such an effect through here (`ExecuteEffect` 0x007AAC10 at 0x007AB1BE, `OnSyncEffectApplied`
/// 0x006B9170 at 0x006B924A).
///
/// Not ported, as nothing can tell them apart: the record's starting values (zeros at +0x10..+0x20, 1.0 at +0x24:
/// 0x007A729E..0x007A72BF) are all overwritten by `ComputeClipPlacement` before the play reads them, and its byte +0x28
/// (0x007A72C3), slot 0xB0's last argument in `PlayClipTimed` (0x007A4D93), is written by nothing else, so it is always 0.
pub fn play_effect_one_shot_placed(world: &World, data: &dyn Data, holder: u32, e: &EffectData) -> Option<PlacedPlay> {
    if dont_interpolate(e) {
        return None;
    }
    let placement = placement(world, data, holder, e);
    // The effect's record asks no share of its own (0 at 0x007A6DA0), so one that places nothing holds the default.
    let share = placement.map_or(DEFAULT_PERCENTAGE, |p| p.percentage);
    Some(PlacedPlay {
        placement,
        fades: share_fades(share),
    })
}

/// The table and row of `PlayClipOnce`'s record (0x007A5E80: zero at +0x8 and +0xC, 0x007A5F05 and 0x007A5F09): no sync row, so a
/// partner only turns the actor to it and the share is the default.
const CLIP_ONCE_NO_TABLE: i32 = 0;

/// `CSSubActionHandler::PlayClipOnce` (0x007A5E80): how sub-action 51 (`ExecuteEffect` 0x007AAC10) plays a clip once, its first tick
/// (its flag 0 clear, then set: 0x007A5E9F..0x007A5EB1). Its record holds the partner (+0, its fourth argument), the role (+4, its
/// fifth) and the ground-height byte (+0x10, its sixth) and nothing else: no table nor row, no float 2, no facing asked and a
/// share of 0 (0x007A5EB6..0x007A5F28). `ComputeClipPlacement` (0x007A5A30 at 0x007A5F2C, [`compute_clip_placement`]) places the
/// actor by it, and `PlayClipTimed` (0x007A4D50 at 0x007A5F43) plays the clip faded in by the record's share, which, with no sync
/// row, is the default 0.25: always at blend 3.0. `ExecuteEffect`'s end clip (0x007AB77B) asks no partner and the ground
/// height, which puts its holder on the ground under it; its INSTANT effect's clip (0x007AB605) the effect's creator as the
/// partner, not as initiator, and no ground.
///
/// Not ported: the -3 for a sub-action with no data arrays (0x007A5E96), as its only caller has returned before for one
/// (0x007AAC76); the record's byte +0x28 (slot 0xB0's last argument, its seventh, 0x007A5F3F), which both calls pass 0
/// (0x007AB5F7, 0x007AB76C). The answer, 1 once the sub-action's step is out (`[+0x14] - [+0xC] <= 0`, 0x007A5F4B..0x007A5F53)
/// and 0 before, is the host's timing of the clip's step length (`AnimationStepLength` 0x006957A0, which `PlayClipTimed` adds to
/// the step's start).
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
    let placement = compute_clip_placement(world, data, actor, &request);
    // `ComputeClipPlacement` writes the share whatever it places (the default where no sync row gives one).
    let share = placement.map_or(DEFAULT_PERCENTAGE, |p| p.percentage);
    PlacedPlay {
        placement,
        fades: share_fades(share),
    }
}

/// The request `ComputeClipPlacement` (0x007A5A30) is handed: the record of a clip's placement, which three callers fill. A sync
/// effect's (`SyncEffectPlacement` 0x007A6DA0, [`placement`]), an interaction's (`PlayClipWithPlacement` 0x007A6C10, zeroed but for
/// its partner, its role, its table and its row: [`clip_placement`]) and a deathblow's (`DeathblowParams`, the constructor
/// 0x00742D60 zeroing all of it; its fields set by `Commands::DeathblowStart` 0x00745E10: [`deathblow_request`]). The offsets are
/// the exe's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClipRequest {
    /// +0: the partner's object id (-1, [`OBJECT_INVALID`], for none).
    pub partner: u32,
    /// +4: the actor is the initiator of the pair (the attacker, the holder that made the effect).
    pub initiator: bool,
    /// +8: the sync placement table (0 for none: its row then holds no `Percentage`, `GdaTables::GetSyncPlacement` 0x005CA7B0).
    pub table: i32,
    /// +0xC: its row.
    pub row: i32,
    /// +0x10: put the actor on the ground last (`CCArea::GetGroundHeight` 0x0073D520 of its area, slot 0xA0, at 0x007A5E62).
    /// Zero in the sync effect's, the interaction's and the deathblow's records; `PlayClipOnce` (0x007A5E80) stores its sixth
    /// argument here (0x007A5F1C), which `ExecuteEffect` (0x007AAC10) passes as 1, with no partner, at 0x007AB76E and as 0 at
    /// 0x007AB5F9.
    pub ground_height: bool,
    /// +0x14: the effect's float 2 (`EFFECT_FLOAT_KNOCKBACK_DISTANCE`); below 0 pulls the actor to that distance from the partner,
    /// above 0 moves it that far back along its facing.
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
    /// A request with everything but the partner, the role, the table and the row zero, as `PlayClipWithPlacement`'s (0x007A6C10) and
    /// `DeathblowParams`' (0x00742D60) are.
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

/// `CSSubActionHandler::ComputeClipPlacement` (0x007A5A30): where the actor is put and which way it is turned as it plays a
/// clip, by `req` (the rule is the pseudo-code of DAOLib dev/ANIMATION.md, "The placement", read again here against the
/// disassembly), `None` where it is neither (the exe's two flags, bytes 0 and 1 of its output, both clear).
/// - With a partner other than the actor (`GetObjectById` 0x005D5BE0, any object; the actor's own id compared, 0x007A5AC3, and the +0x31 byte, 0x007A5ACB) and
///   no point to face (+0x31): where the table has a row (`GetSyncPlacement`: `Percentage` above 0) the actor goes to the partner's
///   place plus `Distance` along the partner's orientation turned by -`AngleTarg` (the initiator) or `AngleATK`, and faces the
///   partner's orientation reversed plus `AngleATK` (the initiator) or `AngleTarg`, over the row's `Percentage` (`GetSyncPlacement` is called at 0x007A5B1C);
///   else it only turns to the partner. A float 2 below -1e-6 then puts it |float 2| from the partner on the line between them.
/// - Facing float 0 (+0x30), or the point (+0x31: or away from it and |float 2| from it with a float 2 below -1e-6).
/// - A float 2 above 1e-6 moves it that far back along its facing.
/// - The ground-height byte (+0x10) then puts it on the ground ([`Data::ground_height`]).
///
/// The partner's orientation vector (0, 1, 0) at rest is `Vector3::UnitY` (0x00C30260). The angles are in degrees
/// (`FromYawPitchRoll` 0x004EE200).
/// A yaw of +a turns a facing by +a: `FromYawPitchRoll` (0x004EE200) is `FromAxisAngle` (0x004CBC40, cos and sin of half the angle) about
/// +z of the angle in degrees, and `RotateVector` (0x004CB6D0) of such a quaternion takes (x, y) to (x cos a - y sin a, x sin a + y cos a).
pub fn compute_clip_placement(world: &World, data: &dyn Data, actor: u32, req: &ClipRequest) -> Option<Placement> {
    let me = world.get(actor)?;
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
    if let Some(p) = world.get(req.partner)
        && p.id != actor
        && !req.face_point
    {
        let float = |column: &str| data.m2da_float(req.table, column, req.row, "");
        // `GetSyncPlacement` (0x005CA7B0) writes the share only where it answers true, and reads the three other columns into
        // zeroes (the locals are set 0.0 before the call).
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
            position = p.position + Quat::from_yaw_pitch_roll(turn, 0.0, 0.0).rotate(p.orientation) * distance;
            moved = true;
            // The partner's orientation reversed (`Vector::ToAngle` 0x004EE570 of its negated +0x130), turned by `then`.
            facing = crate::game::commands::facing_from((-p.orientation).to_angle() + then);
        } else {
            facing = (p.position - position).to_angle();
        }
        turned = true;
        if float2 < -EPSILON {
            position = along_from(p.position, position, float2);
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
        // `Vector3::UnitY` turned by `FromYawPitchRoll` of the facing in degrees (`RotateVector`), times float 2, taken off.
        position -= Quat::from_yaw_pitch_roll(facing, 0.0, 0.0).rotate(Vec3::Y) * float2;
        moved = true;
    }
    if req.ground_height {
        // The place's z the ground's under it (`GetGroundHeight` 0x0073D520 at 0x007A5E62, stored at +0x18), where the host
        // has a ground; moved either way (byte 1 at 0x007A5E6A).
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

/// The placement of an effect's holder as it begins to show the effect's one-shot clip ([`Placement`]); none where the
/// effect has `EFFECT_INTEGER_DONT_INTERPOLATE` (its int 3) or nothing is placed. Each of a pair holds its own effect
/// and is placed by its own int 3 and role; the shipped grab and overwhelm scripts happen to set int 3 on the attacker's
/// effect only (monster_singletarget.nss, monster_talent_overwhelm.nss). The record (`SyncEffectPlacement` 0x007A6DA0, from the
/// effect's own +0x54 array): the partner ([`partner`]), whether the holder made the effect, table 101 and the effect's ability as its
/// row, the effect's float 2 (`EFFECT_FLOAT_KNOCKBACK_DISTANCE`), int 1 (1: face float 0; 2: vector 2 is the point), float 0 and
/// vector 2 and a share of 0, then [`compute_clip_placement`].
///
/// [I: that the scripts' DONT_INTERPOLATE on the attacker's effect is the int 3 the engine reads there; slot 29's callers.]
pub fn placement(world: &World, data: &dyn Data, holder: u32, e: &EffectData) -> Option<Placement> {
    if dont_interpolate(e) {
        return None;
    }
    let int1 = e.engine.ints.get(RECORD_INT_FACING).copied().unwrap_or(0);
    let request = ClipRequest {
        float2: e.engine.floats.get(RECORD_FLOAT_DISTANCE).copied().unwrap_or(0.0),
        float0: e.engine.floats.first().copied().unwrap_or(0.0),
        point: e.engine.vectors.get(RECORD_VECTOR_POINT).copied().unwrap_or(Vec3::ZERO),
        face_float0: int1 == FACE_FLOAT0,
        face_point: int1 == FACE_POINT,
        ..ClipRequest::new(partner(holder, e), e.creator == holder, TABLE_SYNC_ABILITIES, e.ability)
    };
    compute_clip_placement(world, data, holder, &request)
}

/// The placement `ComputeClipPlacement` (0x007A5A30) gives an interaction's clip (sub-action 53, `InteractWithObject` 0x007A6EA0
/// through `PlayClipWithPlacement` 0x007A6C10; its record is the one `DeathblowParams` zeroes, so no float 2, no point and no
/// ground height): the sync row `row` of `table` (123 or 124) by [`compute_clip_placement`], the initiator being the record's byte
/// +4. None where the actor is its own partner or the partner is gone, as the exe's two flags stay clear (0x007A5AC3).
pub fn clip_placement(
    world: &World,
    data: &dyn Data,
    actor: u32,
    partner: u32,
    initiator: bool,
    table: i32,
    row: i32,
) -> Option<Placement> {
    compute_clip_placement(world, data, actor, &ClipRequest::new(partner, initiator, table, row))
}

/// What `CSSubActionHandler::ExecuteEffect` (0x007AAC10) does as it shows the holder's top effect of `kind` (0x007AB171 `effect_shown`,
/// then): for a sync effect ([`is_sync`], the `IsSync` flag the sub-action keeps in a local, tested at 0x007AB176) the holder is
/// bound to the effect's partner (`SyncPartner` 0x0079F510, stored at creature +0x744: 0x007AB181-0x007AB186), so the pair's clips
/// can align it ([`crate::animation::sync_align`]).
pub fn sync_effect_shown(world: &mut World, data: &dyn Data, holder: u32, kind: i32) {
    let Some(e) = world
        .get(holder)
        .and_then(|o| o.effects.valid().find(|e| e.kind == kind))
        .cloned()
    else {
        return;
    };
    if is_sync(data, &e) {
        world.sync_bind(holder, partner(holder, &e));
    }
}

/// The record side of `SyncEffectPlacement` (0x007A6DA0, before `ComputeClipPlacement`), for the holder's effect of `kind` as the
/// sub-action places it (its int 3 clear, [`placement`]'s gate): where the holder made the effect (`IsHolderCreator`), the
/// creator's dwarf offset ([`creator_dwarf_offset`], 0x007A6E12 and 0x007A6E1F).
pub fn sync_effect_record(world: &mut World, data: &dyn Data, holder: u32, kind: i32) {
    let Some(e) = world
        .get(holder)
        .and_then(|o| o.effects.valid().find(|e| e.kind == kind))
        .cloned()
    else {
        return;
    };
    if dont_interpolate(&e) || e.creator != holder {
        return;
    }
    creator_dwarf_offset(world, data, holder, &e);
}

/// Whether the effect has `EFFECT_INTEGER_DONT_INTERPOLATE` (its engine int 3) set: its holder is not placed as its clip begins
/// (`GetInteger(3)` at 0x006B9242 in `OnSyncEffectApplied`, and sub-action 51's at 0x007AB1A5).
pub fn dont_interpolate(e: &EffectData) -> bool {
    e.engine.ints.get(DONT_INTERPOLATE).copied().unwrap_or(0) != 0
}

/// The dwarf offset of a sync effect's creator, as its clip begins: its record's dwarf offset set back to 1.0 where it has one
/// (0x007A6E12 in the placed one-shot's record; 0x006B9279 in `OnSyncEffectApplied`'s unplaced branch) and
/// `SetDwarfOffsetFromTable` asked of table 0x65, the effect's ability row and the partner's id (0x007A6E1F; 0x006B9291): the
/// offset is set where the partner is a creature (`GetCreatureById` 0x005D58C0 at 0x007C160E: any other object answers null)
/// whose appearance row is [`crate::game::combat::deathblow::DWARF_APPEARANCE`] and the row has a `DwarfOffset` above 1e-6.
pub fn creator_dwarf_offset(world: &mut World, data: &dyn Data, holder: u32, e: &EffectData) {
    if let Some(r) = world.sync_aligns.get_mut(&holder).and_then(|s| s.record_mut_if_made()) {
        r.dwarf_offset = 1.0;
    }
    let other = partner(holder, e);
    let kind_three = world.get(other).is_some_and(|o| {
        o.kind == crate::world::state::object::ObjectType::Creature
            && o.appearance == crate::game::combat::deathblow::DWARF_APPEARANCE
    });
    let value = data
        .m2da_float(
            TABLE_SYNC_ABILITIES,
            crate::game::combat::deathblow::COLUMN_DWARF_OFFSET,
            e.ability,
            "",
        )
        .unwrap_or(0.0);
    world
        .sync_align_mut(holder)
        .set_dwarf_offset_from_table(kind_three, value);
}

/// A sync death shown by sub-action 51 (a deathblow's, `PlayEffectOneShotPlaced` 0x007A7290 at 0x007AB1C7): the holder bound to its
/// partner ([`sync_effect_shown`]) and the record side of its placement ([`sync_effect_record`]).
pub fn sync_death_shown(world: &mut World, data: &dyn Data, holder: u32) {
    sync_effect_shown(world, data, holder, TYPE_DEATH);
    sync_effect_record(world, data, holder, TYPE_DEATH);
}

/// The share of a deathblow's cast the attacker's slide takes: the float at 0x00ADEEA8 (0.15), which `DeathblowStart` stores at
/// the request's +0x38 (0x0074639D) where the blow has no large creature's spot.
pub const DEATHBLOW_SLIDE_SHARE: f32 = 0.15;
/// The distance past both personal spaces a deathblow's attacker stands from its target: the double at 0x00AFEBC0 (1.2), which
/// `DeathblowStart` adds to `PersonalSpaces` and negates into the request's float 2 (0x0074638F-0x00746398).
pub const DEATHBLOW_STAND_OFF: f32 = 1.2;
/// The first of the large creatures' sync tables (118 to 122, "Sync Large Creatures 1 to 5"): `DeathblowStart` makes a placement `p`
/// the table `p + 0x75` (0x00746375).
pub const TABLE_LARGE_CREATURES_BASE: i32 = 0x75;
/// The table `DeathblowStart` reads the dwarf offset from when the request names none (0x007463AB).
pub const TABLE_DEATHBLOW_DEFAULT: i32 = 0x76;

/// `DeathblowParams` as `Commands::DeathblowStart` (0x00745E10) fills them (0x00746325-0x0074639D): the target as the partner, the
/// attacker byte (+4) set; with a placement above 0 and a target that has an appearance, the table `placement + 0x75` and the
/// target's apr_base id as its row (`appearance`, the creature's `+0x7B0` row id, +0x58); with none, the float 2 the negated sum of
/// the two personal spaces (`PersonalSpaces` 0x00695320, `spaces`) and [`DEATHBLOW_STAND_OFF`], and the share
/// [`DEATHBLOW_SLIDE_SHARE`].
pub fn deathblow_request(target: u32, placement: i32, appearance: Option<i32>, spaces: f32) -> ClipRequest {
    let mut request = ClipRequest::new(target, true, 0, 0);
    if placement > 0 {
        if let Some(row) = appearance {
            request.table = placement + TABLE_LARGE_CREATURES_BASE;
            request.row = row;
        }
    } else {
        request.float2 = -(spaces + DEATHBLOW_STAND_OFF);
        request.percentage = DEATHBLOW_SLIDE_SHARE;
    }
    request
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Fixture: how far along +x the target stands in the stand-off test.
    const TARGET_X: f32 = 4.0;
    /// Fixture: the two personal spaces' sum.
    const SPACES: f32 = 1.0;
    /// Fixture: how far in front of the target the table's spot is, and where a point lies.
    const SPOT: f32 = 2.0;
    /// Fixture: the share of the clip the table's row gives.
    const ROW_SHARE: f32 = 0.5;
    /// Fixture: where the attacker stands, on both axes, away from its target.
    const FAR: f32 = 5.0;
    /// Fixture: a point to face, along +x.
    const POINT_X: f32 = 3.0;
    /// Fixture: half a quarter turn, in quarter turns (a facing of 45 degrees).
    const EIGHTH: f32 = 0.5;
    /// Fixture: how close two floats of a test must be to be the same.
    const TOLERANCE: f32 = 1e-5;

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() <= TOLERANCE
    }

    /// An angle in degrees, in quarter turns, as `Vector3::ToAngle` (0x004EE570) gives it: by the exe's factor (the double
    /// at 0x00AF0E50, a little over 180 / pi), so a quarter turn is 90.00008.
    fn degrees(quarter_turns: f32) -> f32 {
        (f64::from(std::f32::consts::FRAC_PI_2 * quarter_turns) * crate::math::angle::DEGREES_PER_RADIAN) as f32
    }
    use crate::world::state::object::ObjectType;

    /// effects.gda (m2da 136).
    const TABLE_EFFECTS: i32 = 136;
    /// EFFECT_TYPE_PARALYZE, a native type.
    const TYPE_PARALYZE: i32 = 8;

    struct Rows;

    impl Data for Rows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _file: &str) -> Option<i32> {
            match (table, column, row) {
                (TABLE_EFFECTS, "Priority", TYPE_GRABBED) => Some(989),
                (TABLE_EFFECTS, "Priority", TYPE_GRABBING) => Some(990),
                (TABLE_EFFECTS, "Priority", TYPE_OVERWHELMED | TYPE_OVERWHELMING) => Some(10),
                (TABLE_EFFECTS, "Priority", 1014) => Some(981),
                (TABLE_EFFECTS, "Animation", TYPE_GRABBED) => Some(2012),
                (TABLE_EFFECTS, "Animation", TYPE_GRABBING) => Some(2009),
                (TABLE_EFFECTS, "Animation", TYPE_OVERWHELMED) => Some(2055),
                (TABLE_EFFECTS, "Animation", TYPE_OVERWHELMING) => Some(2019),
                (TABLE_EFFECTS, "Animation", 1014) => Some(148),
                _ => None,
            }
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _file: &str) -> Option<f32> {
            // syncabilityanimations.gda's ogre grab and giant spider's overwhelm.
            match (table, row, column) {
                (TABLE_SYNC_ABILITIES, 90036, "Percentage") => Some(0.001),
                (TABLE_SYNC_ABILITIES, 90036, "Distance") => Some(2.33),
                (TABLE_SYNC_ABILITIES, 90036, "AngleATK") => Some(1.75),
                (TABLE_SYNC_ABILITIES, 90036, "AngleTarg") => Some(-1.9),
                (TABLE_SYNC_ABILITIES, 90133, "Percentage") => Some(0.1),
                (TABLE_SYNC_ABILITIES, 90133, "Distance") => Some(2.1),
                (TABLE_SYNC_ABILITIES, 90133, "AngleATK" | "AngleTarg") => Some(0.0),
                _ => None,
            }
        }
        fn m2da_string(&self, _table: i32, _column: &str, _row: i32, _file: &str) -> Option<String> {
            None
        }
    }

    fn creature(world: &mut World, at: Vec3, facing: f32) -> u32 {
        let id = world.add(ObjectType::Creature, "c", "c", OBJECT_INVALID, at);
        world.get_mut(id).unwrap().set_facing(facing);
        id
    }

    /// An effect as made (0x00A650C0): its animation (+0x34) and priority (+0x38) from effects.gda's row for its type.
    fn effect(kind: i32, creator: u32, ability: i32, victim: u32) -> EffectData {
        EffectData {
            kind,
            creator,
            ability,
            animation: Rows.m2da_int(TABLE_EFFECTS, "Animation", kind, "").unwrap_or(0),
            priority: Rows.m2da_int(TABLE_EFFECTS, "Priority", kind, "").unwrap_or(0),
            objects: vec![OBJECT_INVALID, victim],
            ..EffectData::default()
        }
    }

    #[test]
    fn the_lerp_ends_at_a_share_of_the_clip_and_never_before_101_ms() {
        assert_eq!(end_ms(0.25, 1367), 341);
        assert_eq!(end_ms(0.001, 1367), 101);
        assert_eq!(end_ms(0.1, 2000), 200);
    }

    #[test]
    fn grabs_and_overwhelms_are_sync_by_their_rows() {
        let e = effect(TYPE_GRABBING, 1, 90036, 2);
        assert!(is_sync(&Rows, &e));
        assert_eq!(animation_priority(&e), 990);
        // The ability makes it: a knockdown of no ability is none, one of the grab's would be.
        assert!(!is_sync(&Rows, &effect(1014, 1, 0, 2)));
        assert!(is_sync(&Rows, &effect(1014, 1, 90036, 2)));
        // An ability with no row.
        assert!(!is_sync(&Rows, &effect(TYPE_GRABBING, 1, 90037, 2)));
        // The partner: object 1 for the maker, the creator for the other.
        assert_eq!(partner(1, &e), 2);
        assert_eq!(partner(2, &effect(TYPE_GRABBED, 1, 90036, 2)), 1);
    }

    #[test]
    fn the_apply_refuses_a_sync_effect_shown_over_or_out_of_reach() {
        let mut w = World::default();
        let ogre = creature(&mut w, Vec3::new(0.0, 0.0, 0.0), 0.0);
        let hero = creature(&mut w, Vec3::new(0.0, 2.0, 0.0), 180.0);
        let grabbed = effect(TYPE_GRABBED, ogre, 90036, hero);
        assert_eq!(refusal(&w, &Rows, hero, &grabbed), None);
        // Knocked down (981) she can still be grabbed (989); an overwhelm (10) is refused.
        w.get_mut(hero)
            .unwrap()
            .effects
            .push(effect(1014, ogre, 0, OBJECT_INVALID));
        assert_eq!(refusal(&w, &Rows, hero, &grabbed), None);
        assert!(refusal(&w, &Rows, hero, &effect(TYPE_OVERWHELMED, ogre, 90133, hero)).is_some());
        // Farther than Distance and a metre (3.33 m) from the ogre.
        w.get_mut(hero).unwrap().effects.clear();
        w.get_mut(hero).unwrap().position = Vec3::new(0.0, 3.4, 0.0);
        assert!(refusal(&w, &Rows, hero, &grabbed).is_some());
        // A native type is never the sync rules'.
        assert_eq!(
            refusal(&w, &Rows, hero, &effect(TYPE_PARALYZE, ogre, 90036, hero)),
            None
        );
    }

    #[test]
    fn the_victim_is_placed_in_front_of_its_partner_and_an_effect_with_int_3_not_at_all() {
        let mut w = World::default();
        let spider = creature(&mut w, Vec3::new(10.0, 10.0, 1.0), 90.0);
        let hero = creature(&mut w, Vec3::new(8.0, 11.0, 1.0), 0.0);
        // Facing 90 is along -x (orientation (-sin a, cos a)).
        let p = placement(&w, &Rows, hero, &effect(TYPE_OVERWHELMED, spider, 90133, hero)).unwrap();
        let at = p.position.unwrap();
        assert!((at.x - 7.9).abs() < 1e-4 && (at.y - 10.0).abs() < 1e-4);
        assert_eq!(at.z, 1.0);
        assert!((p.facing.unwrap() - -90.0).abs() < 1e-3);
        assert!((p.percentage - 0.1).abs() < 1e-6);
        // The overwhelmer's own effect carries DONT_INTERPOLATE: it stays where it is.
        let mut own = effect(TYPE_OVERWHELMING, spider, 90133, hero);
        own.engine.ints = vec![0, 0, 0, 1];
        assert_eq!(placement(&w, &Rows, spider, &own), None);
    }

    #[test]
    fn the_grab_rows_angles_go_by_role() {
        // The ogre grab's row: AngleATK 1.75, AngleTarg -1.9, Distance 2.33 (DAOLib ANIMATION.md's pseudo-code).
        let mut w = World::default();
        let ogre = creature(&mut w, Vec3::new(0.0, 0.0, 0.0), 0.0);
        let hero = creature(&mut w, Vec3::new(0.0, 2.0, 0.0), 0.0);
        // The victim: turned +AngleATK from the ogre's facing, facing back plus AngleTarg.
        let p = placement(&w, &Rows, hero, &effect(TYPE_GRABBED, ogre, 90036, hero)).unwrap();
        let a = 1.75f32.to_radians();
        let at = p.position.unwrap();
        assert!((at.x - -a.sin() * 2.33).abs() < 1e-4 && (at.y - a.cos() * 2.33).abs() < 1e-4);
        assert!((p.facing.unwrap() - crate::game::commands::facing_from(180.0 - 1.9)).abs() < 1e-3);
        assert_eq!(p.percentage, 0.001);
        // The attacker, were its effect without int 3: turned -AngleTarg from the victim's facing, facing back plus AngleATK.
        let p = placement(&w, &Rows, ogre, &effect(TYPE_GRABBING, ogre, 90036, hero)).unwrap();
        let a = 1.9f32.to_radians();
        let at = p.position.unwrap();
        assert!((at.x - -a.sin() * 2.33).abs() < 1e-4 && (at.y - (2.0 + a.cos() * 2.33)).abs() < 1e-4);
        assert!((p.facing.unwrap() - crate::game::commands::facing_from(180.0 + 1.75)).abs() < 1e-3);
    }

    /// 0x007A5A30 turns the partner's orientation vector (+0x130) as it is held, by `RotateVector`: one of length 2 puts the
    /// victim at twice the row's distance, and its z carries.
    #[test]
    fn the_partners_orientation_vector_is_turned_as_it_is_held() {
        let mut w = World::default();
        let ogre = creature(&mut w, Vec3::new(0.0, 0.0, 0.0), 0.0);
        let hero = creature(&mut w, Vec3::new(0.0, 2.0, 0.0), 0.0);
        let held = Vec3::new(0.0, 2.0, 0.5);
        w.get_mut(ogre).unwrap().orientation = held;
        let p = placement(&w, &Rows, hero, &effect(TYPE_GRABBED, ogre, 90036, hero)).unwrap();
        let at = p.position.unwrap();
        let turned = Quat::from_yaw_pitch_roll(1.75, 0.0, 0.0).rotate(held) * 2.33;
        assert!((at - turned).length() < 1e-4, "{at:?}");
        assert!((at.z - 0.5 * 2.33).abs() < 1e-4, "{at:?}");
    }

    /// `Vector3::Normalized` of no difference is (1, 0, 0): a pull to the partner's own spot goes along +x.
    #[test]
    fn a_step_along_no_difference_goes_along_plus_x() {
        let at = Vec3::new(1.0, 2.0, 3.0);
        assert_eq!(along_from(at, at, 0.5), Vec3::new(1.5, 2.0, 3.0));
    }

    #[test]
    fn a_knockdown_turns_its_victim_to_the_knocker_and_its_distance_moves_it() {
        let mut w = World::default();
        let ogre = creature(&mut w, Vec3::new(0.0, 0.0, 0.0), 0.0);
        let hero = creature(&mut w, Vec3::new(0.0, 3.0, 0.0), 0.0);
        // No distance: turned to face the ogre (along -y, 180), not moved, over the record's 0.25 s.
        let mut knock = effect(1014, ogre, 90066, OBJECT_INVALID);
        let p = placement(&w, &Rows, hero, &knock).unwrap();
        assert_eq!(p.position, None);
        assert!((p.facing.unwrap().abs() - 180.0).abs() < 1e-3);
        assert_eq!(p.percentage, DEFAULT_PERCENTAGE);
        // EFFECT_FLOAT_KNOCKBACK_DISTANCE 2.0: 2 m back from the ogre, along +y.
        knock.engine.floats = vec![0.0, 0.0, 2.0];
        let at = placement(&w, &Rows, hero, &knock).unwrap().position.unwrap();
        assert!(at.x.abs() < 1e-4 && (at.y - 5.0).abs() < 1e-4);
        // The revenant's pull, -0.5: half a metre from it, on the line between them.
        knock.engine.floats = vec![0.0, 0.0, -0.5];
        let at = placement(&w, &Rows, hero, &knock).unwrap().position.unwrap();
        assert!(at.x.abs() < 1e-4 && (at.y - 0.5).abs() < 1e-4);
        // Its own effect with no partner places nothing.
        assert_eq!(placement(&w, &Rows, ogre, &effect(1014, ogre, 0, OBJECT_INVALID)), None);
    }

    #[test]
    fn an_interaction_clip_is_placed_by_the_partners_row_and_the_role() {
        struct Table123;
        impl Data for Table123 {
            fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
                None
            }
            fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
                match (table, row, column) {
                    (123, 7, "Percentage") => Some(0.5),
                    (123, 7, "Distance") => Some(1.0),
                    (123, 7, "AngleATK" | "AngleTarg") => Some(0.0),
                    _ => None,
                }
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
        }
        let mut w = World::default();
        let placeable = creature(&mut w, Vec3::new(0.0, 0.0, 0.0), 0.0);
        let hero = creature(&mut w, Vec3::new(3.0, 3.0, 0.0), 0.0);
        // A row: one metre along the partner's facing (+y), facing back at it, over half the clip.
        let p = clip_placement(&w, &Table123, hero, placeable, true, 123, 7).unwrap();
        let at = p.position.unwrap();
        assert!(at.x.abs() < 1e-4 && (at.y - 1.0).abs() < 1e-4);
        assert!((p.facing.unwrap().abs() - 180.0).abs() < 1e-3);
        assert_eq!(p.percentage, 0.5);
        // No row: only turned to face the partner, over the record's 0.25.
        let p = clip_placement(&w, &Table123, hero, placeable, true, 123, 8).unwrap();
        assert_eq!((p.position, p.percentage), (None, DEFAULT_PERCENTAGE));
        // Its own partner, or one that is gone: nothing.
        assert_eq!(clip_placement(&w, &Table123, hero, hero, true, 123, 7), None);
        assert_eq!(clip_placement(&w, &Table123, hero, 0x7ffe_0001, true, 123, 7), None);
    }

    /// A deathblow's record (`DeathblowParams`, filled by `DeathblowStart` 0x0074632F-0x0074639D): no table, so the attacker only turns to its
    /// target, and the float 2 (the negated personal spaces and 1.2) pulls it to that distance from the target on the line between them,
    /// over 0.15 of the clip.
    #[test]
    fn a_deathblows_attacker_stands_off_its_target_on_the_line_between_them() {
        let mut w = World::default();
        let attacker = creature(&mut w, Vec3::ZERO, 0.0);
        let target = creature(&mut w, Vec3::new(TARGET_X, 0.0, 0.0), 0.0);
        let spaces = SPACES;
        let request = deathblow_request(target, 0, Some(1), spaces);
        assert_eq!(request.float2, -(spaces + DEATHBLOW_STAND_OFF));
        assert_eq!(request.percentage, DEATHBLOW_SLIDE_SHARE);
        assert!(request.initiator && request.table == 0);
        let p = compute_clip_placement(&w, &Rows, attacker, &request).unwrap();
        let at = p.position.unwrap();
        assert!(
            near(at.x, TARGET_X - (spaces + DEATHBLOW_STAND_OFF)) && near(at.y, 0.0),
            "{at:?}"
        );
        assert!(near(p.facing.unwrap(), -degrees(1.0)), "faces +x: {:?}", p.facing);
        assert_eq!(p.percentage, DEATHBLOW_SLIDE_SHARE);
    }

    /// With a large creature's spot (a placement `p` above 0 and a target with an appearance) the record names table `p + 0x75` and the
    /// target's appearance row, and no float 2 or share: the spot is the table row's, over its `Percentage`.
    #[test]
    fn a_placed_deathblow_takes_the_large_creatures_spot_from_its_table() {
        const PLACEMENT: i32 = 1;
        const ROW: i32 = 1;
        struct Large;
        impl Data for Large {
            fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
                None
            }
            fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
                // The table the placement names, at the target's row: the spot `SPOT` in front of the target, no turn.
                if table != TABLE_LARGE_CREATURES_BASE + PLACEMENT || row != ROW {
                    return None;
                }
                Some(match column {
                    "Percentage" => ROW_SHARE,
                    "Distance" => SPOT,
                    _ => 0.0,
                })
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
        }
        let mut w = World::default();
        let attacker = creature(&mut w, Vec3::new(FAR, FAR, 0.0), 0.0);
        let target = creature(&mut w, Vec3::ZERO, 0.0);
        let request = deathblow_request(target, PLACEMENT, Some(ROW), SPACES);
        assert_eq!(
            (request.table, request.row, request.float2),
            (TABLE_LARGE_CREATURES_BASE + PLACEMENT, ROW, 0.0)
        );
        let p = compute_clip_placement(&w, &Large, attacker, &request).unwrap();
        let at = p.position.unwrap();
        assert!(near(at.x, 0.0) && near(at.y, SPOT), "{at:?}");
        assert_eq!(p.percentage, ROW_SHARE);
        // A target with no appearance leaves the table and the row zero (0x00746371-0x00746373).
        assert_eq!(deathblow_request(target, PLACEMENT, None, SPACES).table, 0);
    }

    /// The record's facing request (+0x30) turns the actor to float 0; its point (+0x31) skips the partner and turns it to the point, or
    /// away and to |float 2| from it with a float 2 below 0.
    #[test]
    fn a_record_can_face_a_degree_or_a_point() {
        let mut w = World::default();
        let actor = creature(&mut w, Vec3::ZERO, 0.0);
        let other = creature(&mut w, Vec3::new(FAR, FAR, 0.0), 0.0);
        let mut r = ClipRequest::new(other, false, 0, 0);
        r.face_float0 = true;
        r.float0 = degrees(EIGHTH);
        let p = compute_clip_placement(&w, &Rows, actor, &r).unwrap();
        assert_eq!((p.facing, p.position), (Some(r.float0), None));
        let mut r = ClipRequest::new(other, false, 0, 0);
        r.face_point = true;
        r.point = Vec3::new(POINT_X, 0.0, 0.0);
        let p = compute_clip_placement(&w, &Rows, actor, &r).unwrap();
        assert!(near(p.facing.unwrap(), -degrees(1.0)) && p.position.is_none());
        r.float2 = -1.0;
        let p = compute_clip_placement(&w, &Rows, actor, &r).unwrap();
        let at = p.position.unwrap();
        assert!(near(p.facing.unwrap(), degrees(1.0)), "away from the point");
        assert!(
            near(at.x, POINT_X - 1.0),
            "1 m from the point, on the actor's side: {at:?}"
        );
        // No partner, no flags: no placement.
        assert_eq!(
            compute_clip_placement(&w, &Rows, actor, &ClipRequest::new(OBJECT_INVALID, false, 0, 0)),
            None
        );
    }

    /// `ExecuteEffect` (0x007AB171-0x007AB186): a sync effect shown binds its holder to the partner (its creator for a victim); a plain one binds none.
    #[test]
    fn a_sync_effect_shown_binds_its_holder_to_its_partner() {
        /// Every ability has a sync row.
        struct EveryRow;
        impl Data for EveryRow {
            fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
                Rows.m2da_int(table, column, row, file)
            }
            fn m2da_float(&self, table: i32, column: &str, _: i32, _: &str) -> Option<f32> {
                (table == TABLE_SYNC_ABILITIES && column == "Percentage").then_some(1.0)
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
        }
        const ABILITY: i32 = 1;
        let mut w = World::default();
        let ogre = creature(&mut w, Vec3::ZERO, 0.0);
        let hero = creature(&mut w, Vec3::new(1.0, 0.0, 0.0), 0.0);
        let grabbed = effect(TYPE_GRABBED, ogre, ABILITY, hero);
        w.get_mut(hero).unwrap().effects.push(grabbed);
        sync_effect_shown(&mut w, &EveryRow, hero, TYPE_GRABBED);
        assert_eq!(w.sync_align(hero).unwrap().bound, Some(ogre));
        // An effect of an ability with no row is no sync effect.
        let plain = effect(TYPE_GRABBING, ogre, 0, hero);
        w.get_mut(ogre).unwrap().effects.push(plain);
        sync_effect_shown(&mut w, &Rows, ogre, TYPE_GRABBING);
        assert!(w.sync_align(ogre).is_none());
    }

    /// `PlayEffectOneShotPlaced` (0x007A7290) at 0x007A72CE: the record of `SyncEffectPlacement` (0x007A6DA0) names table 101 and the
    /// effect's ability as its row, and the holder's role (`IsHolderCreator`, 0x007A6DCB) picks the row's angles; the ogre grab's row
    /// (AngleATK 1.75, AngleTarg -1.9, Distance 2.33, Percentage 0.001).
    #[test]
    fn play_effect_one_shot_placed_0x007a72ce_places_the_holder_by_its_sync_row_and_role() {
        let mut w = World::default();
        let ogre = creature(&mut w, Vec3::ZERO, 0.0);
        let hero = creature(&mut w, Vec3::new(0.0, 2.0, 0.0), 0.0);
        // The victim (not the maker): AngleATK from the ogre's facing, facing back plus AngleTarg.
        let victim = placement(&w, &Rows, hero, &effect(TYPE_GRABBED, ogre, 90036, hero)).unwrap();
        let at = victim.position.unwrap();
        let a = 1.75f32.to_radians();
        assert!(near(at.x, -a.sin() * 2.33) && near(at.y, a.cos() * 2.33), "{at:?}");
        assert!((victim.facing.unwrap() - crate::game::commands::facing_from(180.0 - 1.9)).abs() < 1e-3);
        assert_eq!(victim.percentage, 0.001);
        // The maker, from the same row: -AngleTarg from the victim's facing, facing back plus AngleATK.
        let maker = placement(&w, &Rows, ogre, &effect(TYPE_GRABBING, ogre, 90036, hero)).unwrap();
        let at = maker.position.unwrap();
        let a = 1.9f32.to_radians();
        assert!(
            near(at.x, -a.sin() * 2.33) && near(at.y, 2.0 + a.cos() * 2.33),
            "{at:?}"
        );
        assert!((maker.facing.unwrap() - crate::game::commands::facing_from(180.0 + 1.75)).abs() < 1e-3);
        // An ability of another row is placed by that row: the overwhelm's 0.1.
        assert_eq!(
            placement(&w, &Rows, hero, &effect(TYPE_OVERWHELMED, ogre, 90133, hero))
                .unwrap()
                .percentage,
            0.1
        );
    }

    /// With no sync row for the ability (`GetSyncPlacement` false in 0x007A5A30) the holder is only turned to its partner, not moved,
    /// over the default share (the record's share 0 at 0x007A6DA0).
    #[test]
    fn play_effect_one_shot_placed_0x007a72ce_without_a_row_only_turns_to_the_partner() {
        let mut w = World::default();
        let ogre = creature(&mut w, Vec3::ZERO, 0.0);
        let hero = creature(&mut w, Vec3::new(0.0, 3.0, 0.0), 0.0);
        let p = placement(&w, &Rows, hero, &effect(TYPE_GRABBED, ogre, 1, hero)).unwrap();
        assert_eq!(p.position, None);
        assert!(
            (p.facing.unwrap().abs() - 180.0).abs() < 1e-3,
            "faces the ogre, along -y: {p:?}"
        );
        assert_eq!(p.percentage, DEFAULT_PERCENTAGE);
    }

    /// The effect's int 1, float 0, float 2 and vector 2 (0x007A6E24..0x007A6E6B): int 1 at 1 faces float 0, at 2 faces vector 2
    /// and skips the partner's row; float 2 above 0 moves the holder back along its facing.
    #[test]
    fn play_effect_one_shot_placed_0x007a6e24_faces_and_pushes_by_the_effects_own_values() {
        let mut w = World::default();
        let ogre = creature(&mut w, Vec3::ZERO, 0.0);
        let hero = creature(&mut w, Vec3::new(0.0, 2.0, 0.0), 0.0);
        // Facing float 0 replaces the row's facing; the row still places it.
        let mut e = effect(TYPE_GRABBED, ogre, 90036, hero);
        e.engine.ints = vec![0, FACE_FLOAT0];
        e.engine.floats = vec![degrees(EIGHTH)];
        let p = placement(&w, &Rows, hero, &e).unwrap();
        assert_eq!(p.facing, Some(degrees(EIGHTH)));
        assert!(p.position.is_some());
        assert_eq!(p.percentage, 0.001);
        // Facing the point: the row is skipped, so not moved, over the default share.
        let mut e = effect(TYPE_GRABBED, ogre, 90036, hero);
        e.engine.ints = vec![0, FACE_POINT];
        e.engine.vectors = vec![Vec3::ZERO, Vec3::ZERO, Vec3::new(POINT_X, 2.0, 0.0)];
        let p = placement(&w, &Rows, hero, &e).unwrap();
        assert!(near(p.facing.unwrap(), -degrees(1.0)), "faces +x: {p:?}");
        assert_eq!((p.position, p.percentage), (None, DEFAULT_PERCENTAGE));
        // Float 2 of 2.0 with no row: turned to the ogre (along -y), then 2 m back, along +y.
        let mut e = effect(TYPE_GRABBED, ogre, 1, hero);
        e.engine.floats = vec![0.0, 0.0, SPOT];
        let at = placement(&w, &Rows, hero, &e).unwrap().position.unwrap();
        assert!(near(at.x, 0.0) && near(at.y, 2.0 + SPOT), "{at:?}");
    }

    /// The record's dwarf offset (0x007A6E05..0x007A6E1F): where the holder made the effect, the offset goes back to 1.0 and the
    /// table's `DwarfOffset` (table 101, the ability's row) is taken for a dwarf partner; where another creature made it, it is left.
    #[test]
    fn play_effect_one_shot_placed_0x007a6e1f_sets_the_makers_dwarf_offset() {
        /// The table's offset for every row.
        const TABLE_OFFSET: f32 = 0.75;
        /// An offset the holder already holds.
        const HELD: f32 = 0.5;
        struct DwarfRows;
        impl Data for DwarfRows {
            fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
                Rows.m2da_int(table, column, row, file)
            }
            fn m2da_float(&self, table: i32, column: &str, _: i32, _: &str) -> Option<f32> {
                (table == TABLE_SYNC_ABILITIES && column == crate::game::combat::deathblow::COLUMN_DWARF_OFFSET)
                    .then_some(TABLE_OFFSET)
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
        }
        let offset = |w: &World, id: u32| w.sync_align(id).and_then(|s| s.record()).map(|r| r.dwarf_offset);
        let mut w = World::default();
        let ogre = creature(&mut w, Vec3::ZERO, 0.0);
        let human = creature(&mut w, Vec3::new(1.0, 0.0, 0.0), 0.0);
        let dwarf = creature(&mut w, Vec3::new(2.0, 0.0, 0.0), 0.0);
        w.get_mut(dwarf).unwrap().appearance = crate::game::combat::deathblow::DWARF_APPEARANCE;
        // The maker of a grab on a human: back to 1.0, no table value.
        w.get_mut(ogre).unwrap().effects = vec![effect(TYPE_GRABBING, ogre, 1, human)].into();
        w.sync_align_mut(ogre).set_dwarf_offset(HELD);
        sync_effect_record(&mut w, &DwarfRows, ogre, TYPE_GRABBING);
        assert_eq!(offset(&w, ogre), Some(1.0));
        // On a dwarf: the table's offset.
        w.get_mut(ogre).unwrap().effects = vec![effect(TYPE_GRABBING, ogre, 1, dwarf)].into();
        w.sync_align_mut(ogre).set_dwarf_offset(HELD);
        sync_effect_record(&mut w, &DwarfRows, ogre, TYPE_GRABBING);
        assert_eq!(offset(&w, ogre), Some(TABLE_OFFSET));
        // The victim did not make its effect: its offset is left, its partner a dwarf or not.
        w.get_mut(human).unwrap().effects = vec![effect(TYPE_GRABBED, dwarf, 1, human)].into();
        w.sync_align_mut(human).set_dwarf_offset(HELD);
        sync_effect_record(&mut w, &DwarfRows, human, TYPE_GRABBED);
        assert_eq!(offset(&w, human), Some(HELD));
    }

    /// The clip played is the effect's animation (+0x34, `Stub::GetDword_0x34` at 0x007A72DD): a sync death, which `ExecuteEffect`
    /// (0x007AAC10) plays through 0x007A7290, shows its effect's animation and is placed against its killer.
    #[test]
    fn play_effect_one_shot_placed_0x007a72dd_plays_the_effects_animation_placed() {
        /// A death clip's row.
        const DEATH_ROW: i32 = 7;
        let mut w = World::default();
        let killer = creature(&mut w, Vec3::ZERO, 0.0);
        let victim = creature(&mut w, Vec3::new(0.0, 3.0, 0.0), 0.0);
        let mut death = effect(TYPE_DEATH, killer, 0, OBJECT_INVALID);
        death.animation = DEATH_ROW;
        // Int 0 above 0 (a deathblow's) and script int 1 set: a sync death, its engine int 3 clear.
        death.ints = vec![1, 1];
        w.get_mut(victim).unwrap().effects.push(death);
        assert_eq!(
            crate::game::effects::death::death_shown(&w, victim),
            Some((DEATH_ROW, true))
        );
        let p = crate::game::effects::death::death_placement(&w, &Rows, victim).unwrap();
        assert!(
            (p.facing.unwrap().abs() - 180.0).abs() < 1e-3,
            "turned to the killer: {p:?}"
        );
        assert!(placed_clip_fades(&p));
    }

    /// `PlayClipTimed` (0x007A4D72..0x007A4D8D) fades the placed clip in at 3.0 from the share 0.01, at -1.0 below it: the grab's
    /// 0.001 comes in at once, the overwhelm's 0.1 and the default 0.25 fade. The share is compared as a double with the double
    /// 0.01 (`FCOMP double ptr [0x00B1B7D8]` at 0x007A4D75): the float nearest 0.01 lies under it and does not fade, the next does.
    #[test]
    fn play_effect_one_shot_placed_0x007a4d83_fades_in_by_the_placements_share() {
        let share = |percentage| Placement {
            position: None,
            facing: None,
            percentage,
        };
        let nearest = PLACED_FADE_SHARE as f32;
        assert!(!placed_clip_fades(&share(nearest)));
        assert!(placed_clip_fades(&share(f32::from_bits(nearest.to_bits() + 1))));
        assert!(!placed_clip_fades(&share(nearest * 0.5)));
        let mut w = World::default();
        let ogre = creature(&mut w, Vec3::ZERO, 0.0);
        let hero = creature(&mut w, Vec3::new(0.0, 2.0, 0.0), 0.0);
        let grab = placement(&w, &Rows, hero, &effect(TYPE_GRABBED, ogre, 90036, hero)).unwrap();
        assert!(!placed_clip_fades(&grab), "the grab's 0.001");
        let overwhelm = placement(&w, &Rows, hero, &effect(TYPE_OVERWHELMED, ogre, 90133, hero)).unwrap();
        assert!(placed_clip_fades(&overwhelm), "the overwhelm's 0.1");
        let plain = placement(&w, &Rows, hero, &effect(TYPE_GRABBED, ogre, 1, hero)).unwrap();
        assert!(placed_clip_fades(&plain), "the default share");
    }

    /// `PlayClipTimed` (0x007A72E8) reads the record's share whether or not the record places the holder: `ComputeClipPlacement`
    /// (0x007A5A30) stores the default share before it looks for a partner, so an effect with no partner and nothing to face
    /// places nothing and still fades in at 3.0. One placed fades by its row's share. An effect whose int 3 is set is not played
    /// through 0x007A7290 (0x007AB1BE, 0x006B924A).
    #[test]
    fn play_effect_one_shot_placed_0x007a72e8_fades_by_the_share_placed_or_not() {
        let mut w = World::default();
        let ogre = creature(&mut w, Vec3::ZERO, 0.0);
        let hero = creature(&mut w, Vec3::new(0.0, 2.0, 0.0), 0.0);
        // No partner: its creator is no object.
        let alone = effect(TYPE_GRABBED, OBJECT_INVALID, 90036, hero);
        assert_eq!(
            play_effect_one_shot_placed(&w, &Rows, hero, &alone),
            Some(PlacedPlay {
                placement: None,
                fades: true
            })
        );
        // Placed by the grab's row: its 0.001 comes at once.
        let grabbed = effect(TYPE_GRABBED, ogre, 90036, hero);
        let play = play_effect_one_shot_placed(&w, &Rows, hero, &grabbed).unwrap();
        assert_eq!(play.placement, placement(&w, &Rows, hero, &grabbed));
        assert!(play.placement.is_some() && !play.fades);
        // By the overwhelm's: its 0.1 fades.
        let overwhelmed = effect(TYPE_OVERWHELMED, ogre, 90133, hero);
        let play = play_effect_one_shot_placed(&w, &Rows, hero, &overwhelmed).unwrap();
        assert!(play.placement.is_some() && play.fades);
        // Int 3 set: not this function's play.
        let mut own = effect(TYPE_GRABBING, ogre, 90036, hero);
        own.engine.ints = vec![0, 0, 0, 1];
        assert_eq!(play_effect_one_shot_placed(&w, &Rows, ogre, &own), None);
    }

    /// `ApplyAnimationPlacement` (0x007A3370, from 0x007A4D6D): the root motion lerps to the placement over its share of the clip,
    /// never less than 101 ms.
    #[test]
    fn play_effect_one_shot_placed_0x007a4d6d_lerps_over_the_placements_share_of_the_clip() {
        let mut w = World::default();
        let ogre = creature(&mut w, Vec3::ZERO, 0.0);
        let hero = creature(&mut w, Vec3::new(0.0, 2.0, 0.0), 0.0);
        let overwhelm = placement(&w, &Rows, hero, &effect(TYPE_OVERWHELMED, ogre, 90133, hero)).unwrap();
        assert_eq!(end_ms(overwhelm.percentage, 2000), 200);
        let plain = placement(&w, &Rows, hero, &effect(TYPE_GRABBED, ogre, 1, hero)).unwrap();
        assert_eq!(end_ms(plain.percentage, 2000), 500);
        let grab = placement(&w, &Rows, hero, &effect(TYPE_GRABBED, ogre, 90036, hero)).unwrap();
        assert_eq!(end_ms(grab.percentage, 2000), 101);
    }

    /// A host whose ground lies at the height of a point's y (a slope), so a test can tell which x and y it was asked at.
    struct Slope;

    impl Data for Slope {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn ground_height(&self, at: Vec3) -> Option<f32> {
            Some(at.y)
        }
    }

    /// 0x007A5A3B..0x007A5A6F: the request's share (+0x38) where it is above 0, else 0.25 (0x00AFF3E8).
    #[test]
    fn compute_clip_placement_takes_the_requests_share_above_0_else_the_default() {
        let mut w = World::default();
        let actor = creature(&mut w, Vec3::ZERO, 0.0);
        let mut r = ClipRequest::new(OBJECT_INVALID, false, 0, 0);
        r.face_float0 = true;
        r.percentage = ROW_SHARE;
        assert_eq!(
            compute_clip_placement(&w, &Rows, actor, &r).unwrap().percentage,
            ROW_SHARE
        );
        r.percentage = 0.0;
        assert_eq!(
            compute_clip_placement(&w, &Rows, actor, &r).unwrap().percentage,
            DEFAULT_PERCENTAGE
        );
        r.percentage = -1.0;
        assert_eq!(
            compute_clip_placement(&w, &Rows, actor, &r).unwrap().percentage,
            DEFAULT_PERCENTAGE
        );
    }

    /// 0x007A5CE4..0x007A5CED: facing float 0 (+0x30) wins over the point (+0x31): no turn to the point and no pull to it.
    #[test]
    fn compute_clip_placement_faces_float_0_over_the_point() {
        let mut w = World::default();
        let actor = creature(&mut w, Vec3::ZERO, 0.0);
        let mut r = ClipRequest::new(OBJECT_INVALID, false, 0, 0);
        r.face_float0 = true;
        r.face_point = true;
        r.float0 = degrees(EIGHTH);
        r.point = Vec3::new(POINT_X, 0.0, 0.0);
        r.float2 = -1.0;
        let p = compute_clip_placement(&w, &Rows, actor, &r).unwrap();
        assert_eq!((p.facing, p.position), (Some(degrees(EIGHTH)), None));
    }

    /// 0x007A5D9E..0x007A5E44: a float 2 above 1e-6 with nothing else asked moves the actor that far back along its own facing
    /// (UnitY turned by it), without turning it; one of 1e-6 itself does nothing.
    #[test]
    fn compute_clip_placement_pushes_back_along_the_actors_own_facing() {
        let mut w = World::default();
        // Facing 90 degrees is along -x.
        let actor = creature(&mut w, Vec3::new(0.0, 0.0, 1.0), 90.0);
        let mut r = ClipRequest::new(OBJECT_INVALID, false, 0, 0);
        r.float2 = SPOT;
        let p = compute_clip_placement(&w, &Rows, actor, &r).unwrap();
        let at = p.position.unwrap();
        assert!(near(at.x, SPOT) && near(at.y, 0.0) && near(at.z, 1.0), "{at:?}");
        assert_eq!(p.facing, None);
        r.float2 = EPSILON;
        assert_eq!(compute_clip_placement(&w, &Rows, actor, &r), None);
    }

    /// 0x007A5E48..0x007A5E6A: the ground byte (+0x10) puts the placement's z on the ground under its final x and y, after the
    /// push, and moves the actor even where nothing else does; a host with no ground leaves z and still moves it.
    #[test]
    fn compute_clip_placement_puts_the_actor_on_the_ground_last() {
        let mut w = World::default();
        let actor = creature(&mut w, Vec3::new(0.0, FAR, 1.0), 0.0);
        let mut r = ClipRequest::new(OBJECT_INVALID, false, 0, 0);
        r.ground_height = true;
        let p = compute_clip_placement(&w, &Slope, actor, &r).unwrap();
        assert_eq!(p.position, Some(Vec3::new(0.0, FAR, FAR)));
        assert_eq!((p.facing, p.percentage), (None, DEFAULT_PERCENTAGE));
        // Pushed back along +y's opposite first, then put on the ground there.
        r.float2 = SPOT;
        let at = compute_clip_placement(&w, &Slope, actor, &r).unwrap().position.unwrap();
        assert!(near(at.y, FAR - SPOT) && near(at.z, FAR - SPOT), "{at:?}");
        // No ground: z as it was, moved still.
        r.float2 = 0.0;
        let p = compute_clip_placement(&w, &Rows, actor, &r).unwrap();
        assert_eq!(p.position, Some(Vec3::new(0.0, FAR, 1.0)));
        // The byte clear (`JZ` at 0x007A5E4C): `GetGroundHeight` is skipped and byte 1 stays clear.
        r.ground_height = false;
        assert_eq!(compute_clip_placement(&w, &Slope, actor, &r), None);
    }

    /// `PlayClipOnce` 0x007A5F1C (its sixth argument, 1 at 0x007AB76E) with no partner (-1 at 0x007AB772): the end clip's holder
    /// is put on the ground under its own x and y, not turned, at the default share.
    #[test]
    fn play_clip_once_puts_an_end_clips_holder_on_the_ground_under_it() {
        let mut w = World::default();
        let actor = creature(&mut w, Vec3::new(1.0, FAR, 1.0), 0.0);
        let once = play_clip_once(&w, &Slope, actor, OBJECT_INVALID, false, true);
        let p = once.placement.unwrap();
        assert_eq!(p.position, Some(Vec3::new(1.0, FAR, FAR)));
        assert_eq!(p.facing, None);
        assert_eq!(p.percentage, DEFAULT_PERCENTAGE);
    }

    /// `PlayClipOnce` with no partner and the ground byte clear places nothing, and the clip still fades in: the share
    /// `ComputeClipPlacement` writes is the default 0.25 (`PlayClipTimed` 0x007A4D83 then blends at 3.0).
    #[test]
    fn play_clip_once_with_nothing_asked_places_nothing_and_fades_in() {
        let mut w = World::default();
        let actor = creature(&mut w, Vec3::new(1.0, FAR, 1.0), 0.0);
        let once = play_clip_once(&w, &Slope, actor, OBJECT_INVALID, false, false);
        assert_eq!(once.placement, None);
        assert!(once.fades);
    }

    /// `PlayClipOnce` with a partner (the INSTANT effect's call, 0x007AB605: object 1, not initiator, no ground): table and row
    /// 0 (0x007A5F05, 0x007A5F09), so no sync row: the actor only turns to its partner, is not moved, at the default share.
    #[test]
    fn play_clip_once_with_a_partner_only_turns_to_it() {
        let mut w = World::default();
        let actor = creature(&mut w, Vec3::ZERO, 0.0);
        let partner = creature(&mut w, Vec3::new(POINT_X, 0.0, 0.0), 0.0);
        let once = play_clip_once(&w, &Rows, actor, partner, false, false);
        let p = once.placement.unwrap();
        assert_eq!(p.position, None);
        assert!(
            near(p.facing.unwrap(), Vec3::new(POINT_X, 0.0, 0.0).to_angle()),
            "{p:?}"
        );
        assert_eq!(p.percentage, DEFAULT_PERCENTAGE);
        assert!(once.fades);
    }

    /// `PlayClipOnce`'s record holds no float 2, float 0 nor point (0x007A5EB6..0x007A5F28): an effect the actor stands under
    /// with a knockback distance and a facing asked neither moves nor turns it.
    #[test]
    fn play_clip_once_reads_no_effects_distance_or_facing() {
        let mut w = World::default();
        let actor = creature(&mut w, Vec3::new(0.0, FAR, 1.0), 0.0);
        let mut e = effect(1014, actor, 1, OBJECT_INVALID);
        e.engine.floats = vec![degrees(EIGHTH), 0.0, SPOT];
        e.engine.ints = vec![0, FACE_FLOAT0];
        w.get_mut(actor).unwrap().effects.push(e);
        assert_eq!(
            play_clip_once(&w, &Rows, actor, OBJECT_INVALID, false, false).placement,
            None
        );
        let p = play_clip_once(&w, &Rows, actor, OBJECT_INVALID, false, true)
            .placement
            .unwrap();
        assert_eq!((p.position, p.facing), (Some(Vec3::new(0.0, FAR, 1.0)), None));
    }

    /// Every `PlayClipOnce` fades in (`PlayClipTimed` 0x007A4D83 at blend 3.0, never -1.0): with no sync row its share is the
    /// default, at least [`PLACED_FADE_SHARE`], with or without a partner, placed or not.
    #[test]
    fn play_clip_once_always_fades_in() {
        let mut w = World::default();
        let actor = creature(&mut w, Vec3::ZERO, 0.0);
        let partner = creature(&mut w, Vec3::new(POINT_X, 0.0, 0.0), 0.0);
        for (with, ground) in [
            (OBJECT_INVALID, false),
            (OBJECT_INVALID, true),
            (partner, false),
            (partner, true),
        ] {
            for initiator in [false, true] {
                let once = play_clip_once(&w, &Slope, actor, with, initiator, ground);
                assert!(once.fades, "{with} {initiator} {ground}");
                if let Some(p) = once.placement {
                    assert!(placed_clip_fades(&p));
                }
            }
        }
    }

    /// `PlayClipOnce` with a partner and the ground byte (+0x10, 0x007A5F1C): the actor turns to its partner (no sync row:
    /// table 0 at 0x007A5F05) and is put on the ground under its own place (`ComputeClipPlacement` 0x007A5E62, after the
    /// turn), whichever its role (+4, 0x007A5ED8), at the default share.
    #[test]
    fn play_clip_once_with_a_partner_and_the_ground_turns_and_grounds_the_actor() {
        let mut w = World::default();
        let actor = creature(&mut w, Vec3::new(1.0, FAR, 1.0), 0.0);
        let partner = creature(&mut w, Vec3::new(1.0 + POINT_X, FAR, 1.0), 0.0);
        for initiator in [false, true] {
            let once = play_clip_once(&w, &Slope, actor, partner, initiator, true);
            let p = once.placement.unwrap();
            assert_eq!(p.position, Some(Vec3::new(1.0, FAR, FAR)));
            assert!(
                near(p.facing.unwrap(), Vec3::new(POINT_X, 0.0, 0.0).to_angle()),
                "{p:?}"
            );
            assert_eq!(p.percentage, DEFAULT_PERCENTAGE);
            assert!(once.fades);
        }
    }

    /// `SyncEffectPlacement` (0x007A6DBE) zeroes the record's ground byte: a pushed holder keeps its own z, whatever the ground.
    #[test]
    fn sync_effect_placement_asks_no_ground_height() {
        let mut w = World::default();
        let ogre = creature(&mut w, Vec3::ZERO, 0.0);
        let hero = creature(&mut w, Vec3::new(0.0, FAR, 1.0), 0.0);
        let mut e = effect(TYPE_GRABBED, ogre, 1, hero);
        e.engine.floats = vec![0.0, 0.0, SPOT];
        let at = placement(&w, &Slope, hero, &e).unwrap().position.unwrap();
        assert!(near(at.y, FAR + SPOT) && at.z == 1.0, "{at:?}");
    }

    /// `SetDwarfOffsetFromTable` (0x007C1600, from 0x007A6E1F) finds the partner with `GetCreatureById` (0x005D58C0): a placeable
    /// partner of appearance row 3 is no dwarf, so the maker's offset stays at the 1.0 its record was reset to.
    #[test]
    fn sync_effect_placement_takes_a_dwarf_offset_only_against_a_creature() {
        /// The table's offset for every row.
        const TABLE_OFFSET: f32 = 0.75;
        /// An offset the holder already holds.
        const HELD: f32 = 0.5;
        struct DwarfRows;
        impl Data for DwarfRows {
            fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
                None
            }
            fn m2da_float(&self, table: i32, column: &str, _: i32, _: &str) -> Option<f32> {
                (table == TABLE_SYNC_ABILITIES && column == crate::game::combat::deathblow::COLUMN_DWARF_OFFSET)
                    .then_some(TABLE_OFFSET)
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
        }
        let mut w = World::default();
        let ogre = creature(&mut w, Vec3::ZERO, 0.0);
        let thing = w.add(
            ObjectType::Placeable,
            "p",
            "p",
            OBJECT_INVALID,
            Vec3::new(1.0, 0.0, 0.0),
        );
        w.get_mut(thing).unwrap().appearance = crate::game::combat::deathblow::DWARF_APPEARANCE;
        w.get_mut(ogre).unwrap().effects = vec![effect(TYPE_GRABBING, ogre, 1, thing)].into();
        w.sync_align_mut(ogre).set_dwarf_offset(HELD);
        sync_effect_record(&mut w, &DwarfRows, ogre, TYPE_GRABBING);
        assert_eq!(
            w.sync_align(ogre).and_then(|s| s.record()).map(|r| r.dwarf_offset),
            Some(1.0)
        );
    }

    /// `SyncEffectPlacement` (0x007A6E38..0x007A6E47): the record's byte +0x30 is `GetInteger(1) == 1`, so only an int 1 of 1 turns
    /// the holder to the effect's float 0; with any other value it turns to its partner.
    #[test]
    fn sync_effect_placement_faces_float_0_only_where_int_1_is_1() {
        let mut w = World::default();
        let ogre = creature(&mut w, Vec3::ZERO, 0.0);
        let hero = creature(&mut w, Vec3::new(0.0, 2.0, 0.0), 0.0);
        let facing = |int1: i32| {
            let mut e = effect(TYPE_GRABBED, ogre, 1, hero);
            e.engine.ints = vec![0, int1];
            e.engine.floats = vec![degrees(EIGHTH)];
            placement(&w, &Rows, hero, &e).unwrap().facing.unwrap()
        };
        assert_eq!(facing(FACE_FLOAT0), degrees(EIGHTH));
        for other in [0, 3, -1] {
            assert!(
                (facing(other).abs() - 180.0).abs() < 1e-3,
                "int 1 of {other} faces the ogre, along -y"
            );
        }
    }

    /// `SyncEffectPlacement` (0x007A6E58..0x007A6E7D): the record's byte +0x31 is `GetInteger(1) == 2` and its point the effect's
    /// vector 2, so only an int 1 of 2 turns the holder to the point; with any other value it turns to its partner.
    #[test]
    fn sync_effect_placement_faces_the_point_only_where_int_1_is_2() {
        let mut w = World::default();
        let ogre = creature(&mut w, Vec3::ZERO, 0.0);
        let hero = creature(&mut w, Vec3::new(0.0, 2.0, 0.0), 0.0);
        let facing = |int1: i32| {
            let mut e = effect(TYPE_GRABBED, ogre, 1, hero);
            e.engine.ints = vec![0, int1];
            e.engine.vectors = vec![Vec3::ZERO, Vec3::ZERO, Vec3::new(POINT_X, 2.0, 0.0)];
            placement(&w, &Rows, hero, &e).unwrap().facing.unwrap()
        };
        assert!(near(facing(FACE_POINT), -degrees(1.0)), "faces the point, along +x");
        for other in [0, 3, -1] {
            assert!(
                (facing(other).abs() - 180.0).abs() < 1e-3,
                "int 1 of {other} faces the ogre, along -y"
            );
        }
    }

    /// `SyncEffectPlacement` (0x007A6E0B..0x007A6E10): the 1.0 is stored only into a record the maker already has, and
    /// `SetDwarfOffsetFromTable` (0x007C1600) makes none for a partner that is no dwarf, so a maker with no record ends with none.
    #[test]
    fn sync_effect_placement_resets_no_record_the_maker_lacks() {
        let mut w = World::default();
        let ogre = creature(&mut w, Vec3::ZERO, 0.0);
        let human = creature(&mut w, Vec3::new(1.0, 0.0, 0.0), 0.0);
        w.get_mut(ogre).unwrap().effects = vec![effect(TYPE_GRABBING, ogre, 1, human)].into();
        sync_effect_record(&mut w, &Rows, ogre, TYPE_GRABBING);
        assert!(w.sync_align(ogre).and_then(|s| s.record()).is_none());
    }

    /// 0x007A5ACB: a partner with the point to face skips the partner's step, so the partner neither turns nor pulls the actor.
    #[test]
    fn compute_clip_placement_skips_the_partner_where_a_point_is_faced() {
        let mut w = World::default();
        let actor = creature(&mut w, Vec3::ZERO, 0.0);
        let other = creature(&mut w, Vec3::new(0.0, FAR, 0.0), 0.0);
        let mut r = ClipRequest::new(other, false, 0, 0);
        r.face_point = true;
        r.point = Vec3::new(POINT_X, 0.0, 0.0);
        r.float2 = -1.0;
        let p = compute_clip_placement(&w, &Rows, actor, &r).unwrap();
        let at = p.position.unwrap();
        assert!(near(p.facing.unwrap(), degrees(1.0)), "away from the point: {p:?}");
        assert!(near(at.x, POINT_X - 1.0) && near(at.y, 0.0), "{at:?}");
    }

    /// 0x007A5A64..0x007A5A6C, 0x007A5A9F, 0x007A5AC3: both flags start clear, and a partner that is the actor itself or is no
    /// object sets neither; nor does a float 2 within 1e-6 of 0 (0x007A5C8A, 0x007A5DAC).
    #[test]
    fn compute_clip_placement_places_nothing_where_nothing_is_asked() {
        let mut w = World::default();
        let actor = creature(&mut w, Vec3::ZERO, 0.0);
        let mut r = ClipRequest::new(OBJECT_INVALID, false, 0, 0);
        assert_eq!(compute_clip_placement(&w, &Rows, actor, &r), None);
        r.float2 = -EPSILON;
        assert_eq!(compute_clip_placement(&w, &Rows, actor, &r), None);
        // Its own partner, with a pull that a partner would take.
        r.partner = actor;
        r.float2 = -1.0;
        assert_eq!(compute_clip_placement(&w, &Rows, actor, &r), None);
    }

    /// 0x007A5C7C..0x007A5CE0: with a partner taken, a float 2 below -1e-6 puts the actor |float 2| from the partner on the line
    /// from the place it has by then (the row's spot where the row gave one, 0x007A5C8C reading the record's +0x10) to the
    /// partner; one of -1e-6 itself leaves it only turned.
    #[test]
    fn compute_clip_placement_pulls_to_the_partner_only_below_minus_epsilon() {
        let mut w = World::default();
        let actor = creature(&mut w, Vec3::ZERO, 0.0);
        let other = creature(&mut w, Vec3::new(0.0, FAR, 0.0), 0.0);
        // No row: from where the actor stands.
        let mut r = ClipRequest::new(other, false, 0, 0);
        r.float2 = -1.0;
        let p = compute_clip_placement(&w, &Rows, actor, &r).unwrap();
        let at = p.position.unwrap();
        assert!(near(at.x, 0.0) && near(at.y, FAR - 1.0), "{at:?}");
        assert!(near(p.facing.unwrap(), 0.0), "faces the partner, along +y: {p:?}");
        r.float2 = -EPSILON;
        let p = compute_clip_placement(&w, &Rows, actor, &r).unwrap();
        assert!(p.position.is_none() && p.facing.is_some(), "{p:?}");
        // A row (the fixture's 90133: 2.1 along the partner's +y, no angles) puts the actor past the partner first, so the
        // pull leaves it 1 m past it, not 1 m short.
        let mut r = ClipRequest::new(other, false, TABLE_SYNC_ABILITIES, 90133);
        r.float2 = -1.0;
        let at = compute_clip_placement(&w, &Rows, actor, &r).unwrap().position.unwrap();
        assert!(near(at.x, 0.0) && near(at.y, FAR + 1.0), "{at:?}");
    }

    /// Fixture: the sync placement table and row of the `GetSyncPlacement` tests.
    const SYNC_TABLE: i32 = crate::game::commands::interact::TABLE_SYNC_PLACEABLE;
    const SYNC_ROW: i32 = 7;
    /// Fixture: the row's AngleATK and AngleTarg, degrees, and its Distance.
    const ATK: f32 = 90.0;
    const TARG: f32 = 30.0;
    const DISTANCE: f32 = 2.0;

    /// One row of one sync placement table, each column present or not.
    struct SyncTable {
        percentage: Option<f32>,
        angle_atk: Option<f32>,
        angle_targ: Option<f32>,
        distance: Option<f32>,
    }

    impl SyncTable {
        fn full(percentage: f32) -> Self {
            Self {
                percentage: Some(percentage),
                angle_atk: Some(ATK),
                angle_targ: Some(TARG),
                distance: Some(DISTANCE),
            }
        }
    }

    impl Data for SyncTable {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            if table != SYNC_TABLE || row != SYNC_ROW {
                return None;
            }
            match column {
                "Percentage" => self.percentage,
                "AngleATK" => self.angle_atk,
                "AngleTarg" => self.angle_targ,
                "Distance" => self.distance,
                _ => None,
            }
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// A partner at the origin facing 0 (orientation +y), an actor at (3, 3) asking for `table`'s `SYNC_ROW`.
    fn sync_placed(data: &dyn Data, initiator: bool, table: i32) -> Placement {
        let mut w = World::default();
        let partner = creature(&mut w, Vec3::ZERO, 0.0);
        let actor = creature(&mut w, Vec3::new(3.0, 3.0, 0.0), 0.0);
        compute_clip_placement(&w, data, actor, &ClipRequest::new(partner, initiator, table, SYNC_ROW)).unwrap()
    }

    /// What a false answer leaves the caller: only turned to the partner (from (3, 3) toward the origin), unmoved, over the
    /// default share.
    fn assert_no_row(p: &Placement) {
        assert_eq!(p.position, None, "{p:?}");
        assert_eq!(p.percentage, DEFAULT_PERCENTAGE, "{p:?}");
        assert!(near(p.facing.unwrap(), Vec3::new(-3.0, -3.0, 0.0).to_angle()), "{p:?}");
    }

    /// The facing the row gives: the partner's orientation (+0x130, as `sync_placed`'s partner holds it, its x the sign
    /// `FromAngle` of 0 gives) reversed, turned by `then` degrees.
    fn back_turned(then: f32) -> f32 {
        let mut w = World::default();
        let partner = creature(&mut w, Vec3::ZERO, 0.0);
        let held = w.get(partner).unwrap().orientation;
        crate::game::commands::facing_from((-held).to_angle() + then)
    }

    /// 0x005CA7CB: `FindTable` answering null returns false with no column read and no output written.
    #[test]
    fn get_sync_placement_without_the_table_answers_false() {
        assert_no_row(&sync_placed(&SyncTable::full(ROW_SHARE), false, SYNC_TABLE + 1));
    }

    /// 0x005CA7EE: a row whose Percentage cannot be read answers false, whatever its other columns hold.
    #[test]
    fn get_sync_placement_without_a_percentage_answers_false() {
        let data = SyncTable {
            percentage: None,
            ..SyncTable::full(ROW_SHARE)
        };
        assert_no_row(&sync_placed(&data, false, SYNC_TABLE));
        assert_no_row(&sync_placed(&data, true, SYNC_TABLE));
    }

    /// 0x005CA7F0..0x005CA7FF: a Percentage of 0, below 0 or NaN answers false (FCOM, TEST AH 0x41), the row as if absent.
    #[test]
    fn get_sync_placement_answers_false_unless_the_percentage_is_above_0() {
        for pct in [0.0, -0.0, -1.0, f32::NAN] {
            assert_no_row(&sync_placed(&SyncTable::full(pct), false, SYNC_TABLE));
        }
        // The least above 0 is a row.
        let tiny = f32::MIN_POSITIVE;
        assert_eq!(sync_placed(&SyncTable::full(tiny), false, SYNC_TABLE).percentage, tiny);
    }

    /// 0x005CA807: a Percentage above 0 is written out and answers true: the clip is placed over that share.
    #[test]
    fn get_sync_placement_writes_a_percentage_above_0() {
        let p = sync_placed(&SyncTable::full(ROW_SHARE), false, SYNC_TABLE);
        assert_eq!(p.percentage, ROW_SHARE);
        assert!(p.position.is_some() && p.facing.is_some(), "{p:?}");
    }

    /// 0x005CA819, 0x005CA82D, 0x005CA841: AngleATK goes to the 4th argument, AngleTarg to the 5th and Distance to the 6th,
    /// as `ComputeClipPlacement` uses them: the other one turns by +AngleATK and faces back plus AngleTarg, the initiator
    /// turns by -AngleTarg and faces back plus AngleATK, both `Distance` from the partner.
    #[test]
    fn get_sync_placement_reads_angle_atk_angle_targ_and_distance_into_their_own_outputs() {
        let data = SyncTable::full(ROW_SHARE);
        // +90 from +y is -x.
        let p = sync_placed(&data, false, SYNC_TABLE);
        let at = p.position.unwrap();
        assert!(near(at.x, -DISTANCE) && near(at.y, 0.0), "{at:?}");
        assert!(near(p.facing.unwrap(), back_turned(TARG)), "{p:?}");
        // -30 from +y is (sin 30, cos 30).
        let p = sync_placed(&data, true, SYNC_TABLE);
        let at = p.position.unwrap();
        let a = TARG.to_radians();
        assert!(
            near(at.x, a.sin() * DISTANCE) && near(at.y, a.cos() * DISTANCE),
            "{at:?}"
        );
        assert!(near(p.facing.unwrap(), back_turned(ATK)), "{p:?}");
    }

    /// 0x005CA819..0x005CA841: a column after Percentage that cannot be read leaves its output as the caller set it, which
    /// `ComputeClipPlacement` sets to 0: the row still answers true and places the actor.
    #[test]
    fn get_sync_placement_leaves_an_unread_column_at_the_callers_zero() {
        let full = SyncTable::full(ROW_SHARE);
        // No Distance: at the partner's own place, still turned by the row.
        let p = sync_placed(&SyncTable { distance: None, ..full }, false, SYNC_TABLE);
        assert_eq!(p.position, Some(Vec3::ZERO));
        assert!(near(p.facing.unwrap(), back_turned(TARG)), "{p:?}");
        assert_eq!(p.percentage, ROW_SHARE);
        // No AngleATK: the other one straight along +y, the initiator facing straight back.
        let no_atk = SyncTable {
            angle_atk: None,
            ..SyncTable::full(ROW_SHARE)
        };
        let at = sync_placed(&no_atk, false, SYNC_TABLE).position.unwrap();
        assert!(near(at.x, 0.0) && near(at.y, DISTANCE), "{at:?}");
        assert!(near(
            sync_placed(&no_atk, true, SYNC_TABLE).facing.unwrap(),
            back_turned(0.0)
        ));
        // No AngleTarg: the other one facing straight back, the initiator straight along +y.
        let no_targ = SyncTable {
            angle_targ: None,
            ..SyncTable::full(ROW_SHARE)
        };
        assert!(near(
            sync_placed(&no_targ, false, SYNC_TABLE).facing.unwrap(),
            back_turned(0.0)
        ));
        let at = sync_placed(&no_targ, true, SYNC_TABLE).position.unwrap();
        assert!(near(at.x, 0.0) && near(at.y, DISTANCE), "{at:?}");
    }

    /// `ComputeSyncPlacement`'s caller (0x005CA860) reads table 123 through it: a row only where Percentage is above 0, its
    /// columns each in their own field.
    #[test]
    fn get_sync_placement_gates_the_interaction_row_on_its_percentage() {
        use crate::game::commands::interact::{SyncPlacement, sync_placement};
        assert_eq!(
            sync_placement(&SyncTable::full(ROW_SHARE), SYNC_ROW),
            Some(SyncPlacement {
                angle_atk: ATK,
                angle_targ: TARG,
                distance: DISTANCE,
            })
        );
        for pct in [0.0, -1.0, f32::NAN] {
            assert_eq!(sync_placement(&SyncTable::full(pct), SYNC_ROW), None);
        }
        let none = SyncTable {
            percentage: None,
            ..SyncTable::full(ROW_SHARE)
        };
        assert_eq!(sync_placement(&none, SYNC_ROW), None);
    }
}
