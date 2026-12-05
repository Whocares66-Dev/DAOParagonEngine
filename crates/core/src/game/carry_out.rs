//! A creature's current command carried out: the command step itself ([`step_commands`], `CCObject::StepCommands` 0x0073D320)
//! over the list of its sub-actions ([`SubActionList`]), the body's fields its commands share ([`Carrying`]) and
//! the walks' state and path search ([`Walk`]), and the rules it applies: the starts of the commands that walk (a
//! conversation, a use, a move to an object, a jump, a turn, a move through points), the events a conversation and a use send, a wait's end, and the sub-actions a save keeps of a
//! command under way and what a load makes of them. What the step asks of the creature's body (its clips, its root motion,
//! its drawn place) and of the level is its [`CommandHost`]'s, which the app answers with Bevy's players and the install.
//!
//! The rules were moved from the app as they were; each keeps the reading it was ported from.

use crate::game::Game;
use crate::world::game::Data;

mod carrying;
mod step;
pub(crate) mod sub_actions;
mod walk;

pub use carrying::Carrying;
pub use step::approach_ranged::ApproachRanged;
pub use step::deathblow::DeathblowFigures;
pub use step::move_to_location::MoveToLocation;
pub use step::move_to_points::PointsWalk;
pub use step::play_animation::{PlayAddedBy, PlayAnimationStep};
pub use step::turn::{Toward, Turning};
pub use step::use_object::ApproachMelee;
pub use step::{CommandHost, StepCx, step_commands, step_object_commands};
pub use sub_actions::{Answer, DrawOn, Entry, SubAction, SubActionList};
pub use walk::{Growing, Search, Searching, Walk};

use crate::game::combat::melee_ring;
use crate::game::traps;
use crate::math::Vec2;
use crate::math::Vec3;
use crate::scripting::delivery;
use crate::world::objects::placeables;
use crate::{
    game::commands::{
        CommandData, JUMP_TO_LOCATION, MOVE_TO_LOCATION, MOVE_TO_OBJECT, SUBACTION_MOVE_POINTS, SUCCESSFUL, WAIT,
    },
    scripting::events::{EventData, Queued},
    world::World,
};

/// The least reach of a conversation's walk to an object with no interaction radius ([`talk_approach`]: max(3, PerSpace + 1)).
pub const TALK_REACH: f32 = 3.0;

/// What a conversation's start walks before it speaks (`Commands::StartConversationStart` 0x007452A0).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TalkApproach {
    /// The target has no interaction radius: sub-action 15 (move to the object) within `reach`, max(3, the speaker's
    /// PerSpace + 1) (the double 0x00AF0C38 = 3.0, the float 0x00B0F268 = 1.0).
    Follow { reach: f32 },
    /// The target has one, and the speaker is farther from it than its spot: sub-action 14 to `spot`, the target's place
    /// plus its facing times (radius + the speaker's PerSpace, `CCCreature::PersonalSpace`, slot 0x9C), float 0 the speaker's
    /// PerSpace (`range`); then sub-action 40, the speaker turned to face the target's place (`face`).
    ToSpot { spot: Vec3, range: f32, face: Vec3 },
    /// The target has one and the speaker is no farther from it than its spot: no walk and no turn, it speaks where it
    /// stands.
    Here,
}

/// [`TalkApproach`] from the target's interaction radius (`GetInteractionRadius` 0x006953D0), the speaker's PerSpace, the
/// target's place and facing (its orientation vector as it stands, +0x130..+0x138, normalised here as the exe does it at
/// 0x00745414), and the speaker's place. The distances compared are squared and in 3D.
pub fn talk_approach(radius: f32, personal_space: f32, target: Vec3, facing: Vec3, speaker: Vec3) -> TalkApproach {
    // 0x00745357 `call GetInteractionRadius`; 0x00745368 `test ah, 0x44; jp radius_branch`: a radius of 0 follows.
    // 0x0074537A `fld [0x00b0f268]` (1.0) `fadd` PerSpace (+0x7B0 -> +0x60); 0x00745386 `fld double [0x00af0c38]` (3.0),
    // `fcom`, 0x00745392 `test ah, 0x41`: the larger is float 0.
    if radius == 0.0 {
        return TalkApproach::Follow {
            reach: TALK_REACH.max(personal_space + 1.0),
        };
    }
    // `Vector3::Normalized` of the facing (+0x130..+0x138), times (radius + PersonalSpace), from the target's place.
    // A facing too short to have a direction is (1, 0, 0) (0x00451A64), not zero.
    let way = facing.normalized();
    let out = radius + personal_space;
    let spot = target + way * out;
    // 0x00745512 `fcompp`, 0x00745516 `test ah, 5; jp 0x007455ae` (no walk): the spot's squared distance to the target
    // below the speaker's walks (sub-action 14, then 0x28).
    let far = |p: Vec3| p.distance_squared(target);
    if far(spot) < far(speaker) {
        TalkApproach::ToSpot {
            spot,
            range: personal_space,
            face: target,
        }
    } else {
        TalkApproach::Here
    }
}

/// `CSSubActionHandler::Talk` (sub-action 12, 0x007A3700), first step: the target must exist and be alive (else -1, the command
/// fails); the step sets flag 0 and answers 0, so the command waits one step before it speaks. True where it must wait now
/// (`started` is the sub-action's flag 0, set here).
pub fn talk_waits(world: &World, target: u32, started: &mut bool) -> Result<bool, i32> {
    if world.get(target).is_none() || world.is_dead(target) {
        return Err(crate::game::combat::attack::FAILED);
    }
    Ok(!std::mem::replace(started, true))
}

/// script.ldf's `EVENT_TYPE_DIALOGUE`, the type `CSSubActionHandler::Talk` (0x007A3700) gives its event (`MOV dword ptr
/// [EAX+0x20],0x12` at 0x007A37C0).
pub const EVENT_TYPE_DIALOGUE: i32 = 18;

/// `CSSubActionHandler::Talk` (sub-action 12, 0x007A3700), second step: EVENT_TYPE_DIALOGUE run on the target's script. The
/// event is built on a copy of the sub-action's data (`CScriptEvent::CScriptEvent` 0x0069BB30 over `CDataArrays_copy`
/// 0x00A5B4A0), which is the command's (`StartConversationStart` 0x007452A0): object 0 the target, string 0 the dialog
/// named (`COMMANDSTARTCONVERSATION` 0x0066E1F0: `SetObject(0)`, `SetString(0)`), and whatever ints and floats the scripts
/// set on it. Its creator is the speaker (`+0x24` from the owner's id, 0x007A37D4). Its resources are none: the constructor
/// leaves the list null (+0x48, 0x0069BB83), which `GetEventResource` reads (`CScriptEvent::GetResource` 0x0069C0F0), so
/// resource 0 reads empty. The event runs at once on the target's script (`CCObject::RunEventScript`, the call at
/// 0x007A37DA), and the step is then done with success (1, 0x007A37DF). A target gone or dead by now fails it (-1,
/// `JZ`/`JNZ 0x007a37f8` at 0x007A3741 and 0x007A3750) and nothing is said. Answers the status. The data's flag 0, set by the first step
/// ([`talk_waits`]), is not kept: an event's flags are read by no script command. Nor are the data's two vector lists (+0x18,
/// +0x1C), which the copy takes too: a start-conversation command has none (its constructor sets object 0 and string 0 alone).
pub fn speak_to(game: &mut Game<'_>, target: u32, speaker: u32, command: &CommandData) -> i32 {
    if game.world.get(target).is_none() || game.world.is_dead(target) {
        return crate::game::combat::attack::FAILED;
    }
    let mut e = EventData::new(EVENT_TYPE_DIALOGUE);
    e.target = target;
    e.creator = speaker;
    e.data.set_ints(command.ints.clone());
    e.data.set_floats(command.floats.clone());
    e.data.set_objects(command.objects.clone());
    e.data.set_strings(command.strings.clone());
    delivery::through_functions(game, |f| f.run_event_script(target, e));
    SUCCESSFUL
}

/// `s_flyMaxDistance` (0x00C0F6AC, a float in the exe's data: 30.0): the furthest `Fly` (sub-action 47) goes.
pub const FLY_MAX_DISTANCE: f32 = 30.0;
/// `s_flyTurnMaxDistance` (0x00C0F6A8: 15.0): within it the clip is the turn's (251), else the flight's (252).
pub const FLY_TURN_MAX_DISTANCE: f32 = 15.0;
/// `s_flySmallTurnMaxDegrees` (0x00C0F6B4: 45.0) and `s_flyMediumTurnMaxDegrees` (0x00C0F6B8: 120.0): where the turn clips change.
pub const FLY_SMALL_TURN_DEGREES: f32 = 45.0;
pub const FLY_MEDIUM_TURN_DEGREES: f32 = 120.0;
/// `s_flyDefaultEventFraction` (0x00C0F6B0: 0.7): where in the clip the flight's impact falls when it has no event 36.
pub const FLY_DEFAULT_EVENT_FRACTION: f32 = 0.7;
/// The clips `Fly` plays: 252 (flight), 251 (turn in place), and the turns by angle.
pub const FLY_CLIP: i32 = 0xFC;
pub const FLY_TURN_CLIP: i32 = 0xFB;

/// What a flight clip's events say (`AnimBase::ClipEventsEntry::GetEventTimeMs`, events 35 and 36), in milliseconds, -1 for none, and
/// the clip's length.
#[derive(Clone, Copy, Debug, PartialEq)]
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
    /// Plays the clip (a new sub-action 37 of it, flags 1 and 2, the point, `facing` and the impact's `fraction` of the clip), answer 1;
    /// `no_collision` where the clip has no event 35, when the creature's controller collision is switched off.
    Play {
        clip: i32,
        facing: f32,
        fraction: f32,
        no_collision: bool,
    },
}

/// `CSSubActionHandler::Fly`: `distance` is from the creature to the point and `angle` the signed difference of its facing from the
/// point's `to_facing` (degrees; the exe's `SignedAngleBetween` of the facing vector against the target's, sign a.x b.y - a.y b.x,
/// which is sin(facing - to_facing)). The first step (`first`, flag 0 unset) asks the host if the way is straight
/// (`CanWalkStraight`, `walks`). Within the creature's `personal_space` and under 15 m the turn clips by angle (`has_clip` is
/// `HasAnimation`): over 120 degrees 367/368, from 45 to 120 288/289, else 370/369, the facing turned with them.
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

/// The answer `CSSubActionHandler::Fly` gives an owner that is not a creature (slot 0x10's cast null, 0x007A2BA3): `OR EAX, -1`
/// at 0x007A3075.
pub const FLY_NOT_A_CREATURE: i32 = -1;

/// `CSSubActionHandler::Fly` (sub-action 47, 0x007A2B60) of `creature` toward `place`, the command's location as `FlyStart`
/// (0x00742C30) copies it into the sub-action: vector 0 the point, vector 1 the orientation ([`Location::vector`](crate::game::commands::Location::vector)). A creature
/// missing from the world, or an object that is not one, answers [`FLY_NOT_A_CREATURE`]. Otherwise the inputs of [`fly`]:
///
/// - the distance on the ground: the creature's position less the point (`SUBPS` at 0x007A2BFF), its x and y squared and
///   summed, its z multiplied out as `0 * 0` (`FLDZ; FMUL` at 0x007A2C1A), the sum's square root (`_CIsqrt` at 0x007A2C28);
/// - `to_facing`, the orientation's bearing (`ToAngle` at 0x007A2BEA, [`Vec3::to_angle`]);
/// - the angle, `SignedAngleBetween` (0x004D4D10, at 0x007A2C8D) of the flat direction of that bearing, (sin -a, cos -a, 0)
///   with a in radians by the double 0x00AF14C0 rounded to a float (0x007A2C4F to 0x007A2C89), against the creature's
///   orientation vector (+0x130);
/// - the straight-walk test, asked only where the data's flag 0 (`skip_walk_test`, `CommandFly`'s second int) is clear
///   (0x007A2D19): `walks(from, to)` is `Pathfinding::World::CanWalkStraight` (0x00A46710, flags 1 and 1) from the creature's
///   position to the point;
/// - `personal_space`, the creature's slot 0x9C (`CCCreature::PersonalSpace` 0x006A21A0), and the clips (`has_clip`,
///   `clip_events`), the host's.
pub fn fly_at(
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
    let radians = (-f64::from(to_facing) * crate::math::angle::RADIANS_PER_DEGREE) as f32; // FCHS, FMUL double [0x00AF14C0]
    let (sin, cos) = radians.sin_cos(); // FSINCOS at 0x007A2C5D
    let angle = Vec3::new(sin, cos, 0.0).signed_angle_between(o.orientation); // CALL 0x004D4D10 at 0x007A2C8D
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

/// What `CSSubActionHandler::RemoveTemporaryTrees` (sub-action 5, 0x007A2110) asks of a creature's animation trees.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TreeChange {
    /// `RemoveTemporaryAnimationTrees`: the temporary trees go (flag 0 of the data set).
    RemoveTemporary,
    /// `ApplyAnimationTree(kind, name, flag 1)`.
    Apply { kind: i32, name: String, flag: bool },
}

/// `RemoveTemporaryTrees` (0x007A2110): for a creature, flag 0 removes the trees (`RemoveTemporaryAnimationTrees`) and otherwise the tree named is
/// applied, and the sub-action answers done (1, `MOV EAX,1` at 0x007A21DD); any other owner has nothing done and the
/// sub-action fails (-1, `OR EAX,-1` at 0x007A2157).
pub fn remove_temporary_trees(
    creature: bool,
    kind: i32,
    name: &str,
    remove: bool,
    flag: bool,
) -> Result<TreeChange, i32> {
    if !creature {
        return Err(crate::game::combat::attack::FAILED);
    }
    Ok(if remove {
        TreeChange::RemoveTemporary
    } else {
        TreeChange::Apply {
            kind,
            name: name.to_owned(),
            flag,
        }
    })
}

/// `COMMAND_FAILED_INVALID_DATA`: the use's target gone or dead (0x007A78F0: `007a7be4 MOV EAX,0xfffffffd`).
pub const USE_INVALID_DATA: i32 = -3;

/// The head of `CSSubActionHandler::UseObject` (sub-action 21, 0x007A78F0), before the body bag's fill: the target gone, or the
/// user (-3, COMMAND_FAILED_INVALID_DATA: `007a7948 TEST EDI,EDI / JZ 0x007a7be4`, `007a7961 TEST ESI,ESI / JZ 0x007a7be4`); a
/// dead target (`ForScript_IsDead`, health at or below 0: `007a798a CALL 0x00695300 / CMP EAX,0x1 / JNZ 0x007a79ab`) -3 unless it
/// is a placeable whose inventory is not empty (`007a7994 TEST ESI,ESI / JZ 0x007a7be4 / ... / CALL 0x006a4500 / TEST AL,AL /
/// JNZ 0x007a7be4`: a corpse's bag); `sees` false (`Combat::LineOfSight(user, target)`, `007a79bc CALL 0x0067c750 / TEST AL,AL /
/// JNZ 0x007a79e0`, else `OR EAX,0xffffffff`; the host's ray) -1. Then a target that is not a placeable (`007a79e0 CMP byte ptr
/// [EBX+0x14],0xa / JNZ 0x007a7bca`, the answer 1) is done with no event: `Ok(false)`. `Ok(true)` goes on to [`use_object`].
pub fn use_check(world: &World, target: u32, user: u32, sees: bool) -> Result<bool, i32> {
    let (Some(t), Some(_)) = (world.get(target), world.get(user)) else {
        return Err(USE_INVALID_DATA);
    };
    let placeable = t.kind == crate::world::state::object::ObjectType::Placeable;
    let holds = world
        .holdings(target)
        .is_some_and(|h| !placeables::is_inventory_empty(h));
    if world.is_dead(target) && !(placeable && holds) {
        return Err(USE_INVALID_DATA);
    }
    if !sees {
        return Err(crate::game::combat::attack::FAILED);
    }
    Ok(placeable)
}

/// The rest of `CSSubActionHandler::UseObject` (0x007A78F0), after the body bag's fill (`007a79ea CMP dword ptr [ESI+0x600],0x0`
/// .. `CALL 0x006b9620`, the host's): the command's `action` (int 0, compared as a short) must be one the placeable's state
/// offers, its Action0 or Action1 (`CCPlaceable::GetAction` 0x0074C720: `007a7a2d CMP BX,AX / JZ 0x007a7a45`, `007a7a40 CMP BX,AX
/// / JNZ 0x007a79c8`), else -1 with no event and nothing written; then it is kept as the placeable's +0x68C (`007a7a45 MOV word
/// ptr [ESI+0x68c],BX`, `GetPlaceableAction`'s, [`crate::world::objects::placeable::Placeable::action_in_use`]); a creature using a placeable whose TrapFlag is 1
/// (`007a7a4c CMP byte ptr [EDI+0x14],0x6 / JNZ` and `CMP dword ptr [ESI+0x628],0x1 / JNZ 0x007a7af8`) springs the trap and is
/// done (1) with no USE ([`crate::game::traps::trap_on_use`]); else, where the placeable has EVENT_TYPE_USE (14) enabled
/// (`007a7af8 PUSH 0xe / CALL 0x00698490 / CMP EAX,0x1 / JNZ 0x007a7bca`), USE is queued to it through
/// `AIMaster::AddEventDeltaTime(0, 0, user, target, 10)` (`007a7bc5 CALL 0x0064ace0`), its user the creator, int 0 1 where the user
/// is on its front side (`007a7b3b CALL 0x008d8b60 (Dot3 of +0x130 and the normalised user - placeable) / FCOMP float ptr
/// [0x00b190a4] (0.0) / TEST AH,0x1 / JNZ`, so 1 for a dot not below 0: the scripts' bVariation, a door swings away from its
/// user). The dot is in 3-D: the placeable's orientation vector as stored (+0x130, tilted or not unit as it was loaded) with
/// the user's place less the placeable's (`SUBPS` of +0x120 at 0x007A7B21) normalised by `Vector3::Normalized` (0x00451A30,
/// (1, 0, 0) for no direction), so a NaN or a dot below 0 is 0. The answer: 1, or -1.
pub fn use_object(world: &mut World, tables: &dyn Data, target: u32, user: u32, action: i32) -> i32 {
    let offered = |n| crate::world::objects::placeable::placeable_action(world, Some(tables), target, n) as i16;
    let asked = action as i16;
    if asked != offered(0) && asked != offered(1) {
        return crate::game::combat::attack::FAILED;
    }
    if let Some(p) = world.get_mut(target).and_then(|p| p.placeable.as_mut()) {
        p.begin_use(i32::from(asked));
    }
    if traps::trap_on_use(world, target, user) {
        return SUCCESSFUL;
    }
    if crate::scripting::events::gated(world, target, USE) {
        return SUCCESSFUL;
    }
    let front = match (world.place(target), world.place(user)) {
        // `Vector3::Dot3` (0x008D8B60) of +0x130 and the normalised way to the user (0x007A7B2A).
        (Some(p), Some(u)) => p.orientation.dot((u.position - p.position).normalized()) >= 0.0,
        _ => true,
    };
    let mut e = EventData::new(USE);
    e.target = target;
    e.creator = user;
    e.data.set_ints(vec![i32::from(front)]);
    let at = world.world_ms();
    world.queue_delayed(Queued {
        at,
        event: e,
        script: None,
    });
    SUCCESSFUL
}

/// script.ldf's `EVENT_TYPE_USE` (0x007A78F0: `007a7b8d MOV dword ptr [ESI+0x20],0xe`).
const USE: i32 = 14;

/// The status of a move or a jump with no target to go to: CommandMoveToObject's start (0x00746F00) with an id that names no object
/// adds no sub-action, and a command with none ends in success (DAOLib dev/script_commands/commands.md); the others fail.
pub fn no_target_status(kind: i32) -> i32 {
    if kind == MOVE_TO_OBJECT {
        SUCCESSFUL
    } else {
        crate::game::combat::attack::FAILED
    }
}

/// Whether a move to an object that is no placeable searches for its way at its start: unless the creature is in range already or
/// flees (0x007A5450's straight walk: the goal's RequestPath answers 1 at once). Its approach (sub-action 15, `MoveToObjectStart`
/// 0x00746F00; a placeable's is sub-action 4, the use spot's walk) runs the move update 0x007A9130 from its first run (0x007AA200).
pub fn approach_searches(flees: bool, here: Vec2, there: Vec2, range: f32, least: f32) -> bool {
    !flees && !melee_ring::within_band(here, there, range, least)
}

/// A jump's reach, GetSafeLocation's largest radius: `CSSubActionHandler::JumpToLocation` 0x007A4100's 20 m (the float at
/// 0xAE72FC), JumpToObject's 5 m (0xAE7308, pushed at 0x007A3F29; DAOLib dev/PATHFINDING.md, "B. CommandJumpToObject").
pub fn jump_reach(kind: i32) -> f32 {
    if kind == JUMP_TO_LOCATION {
        JUMP_TO_LOCATION_REACH
    } else {
        JUMP_TO_OBJECT_REACH
    }
}

/// JumpToLocation's GetSafeLocation radius, metres: the float at 0xAE72FC (0x007A4100).
const JUMP_TO_LOCATION_REACH: f32 = 20.0;

/// JumpToObject's GetSafeLocation radius, metres: the float at 0xAE7308 (pushed at 0x007A3F29).
const JUMP_TO_OBJECT_REACH: f32 = 5.0;

/// Whether a jump's safe spot must be reachable: a jump to a location asks its command's flag 0 (0x007A4166, kept 0x007A4178,
/// pushed 0x007A4272..0x007A427D), which CommandJumpToLocation sets (0x00670010); a jump to an object asks 0 (`push 0` at
/// 0x007A3F20). DAOLib PATHFINDING.md a91beef.
pub fn jump_reachable(command: &CommandData) -> bool {
    command.kind == JUMP_TO_LOCATION && command.flag(0)
}

/// A turn to a facing: the way it turns to, CommandTurn's vector 0 (0x0066E9D0 builds (-sin a, -cos a) of the script facing,
/// [`crate::game::commands::command_turn`]), as `TurnToward` (0x007A51F0) takes it; the zero vector where the command has none.
pub fn turn_to(command: &CommandData) -> Vec3 {
    command.vectors.first().copied().unwrap_or_default()
}

/// When a Wait ends, or None for a command not carried out here.
pub fn wait_end(command: &CommandData, now: f32) -> Option<f32> {
    match command.kind {
        WAIT => Some(now + command.floats.first().copied().unwrap_or(0.0)),
        _ => None,
    }
}

/// PARAGON_MOVE="tag,x,y": the tag and the place, none where the spec is not that.
pub fn parse_move(spec: &str) -> Option<(&str, f32, f32)> {
    let parts: Vec<&str> = spec.split(',').collect();
    let (Some(tag), Some(x), Some(y)) = (
        parts.first(),
        parts.get(1).and_then(|v| v.trim().parse::<f32>().ok()),
        parts.get(2).and_then(|v| v.trim().parse::<f32>().ok()),
    ) else {
        return None;
    };
    Some((tag, x, y))
}

/// The CommandMoveToLocation PARAGON_MOVE gives the creature, for trying moves where no script asks for one.
pub fn test_move_command(area: u32, x: f32, y: f32) -> CommandData {
    CommandData {
        kind: MOVE_TO_LOCATION,
        ints: vec![0, 0],
        location: Some(crate::game::commands::Location {
            area,
            position: Vec3::new(x, y, 0.0),
            facing: 0.0,
            orientation: Some(Vec3::ZERO),
        }),
        ..CommandData::default()
    }
}

/// The types whose flag 0 `SubAction::Write` (0x00743C70) writes cleared (0x00743C9F..0x00743CB9: `iVar1 == 0xE, 0xF, 4 or 0x34`,
/// then `SetFlag(0, 0)` before `WriteToSave` and the old value put back after, 0x00743D6A): a move to an object (4), the
/// animation (14, 15) and the move through places (52, [`SUBACTION_MOVE_POINTS`]) are set up again on a load.
const FLAG_0_CLEARED_ON_SAVE: [u32; 4] = [0xE, 0xF, 4, SUBACTION_MOVE_POINTS];

/// A sub-action's flags as `SubAction::Write` (0x00743C70) writes them, as the save's ints: flag 0 cleared for a type of
/// [`FLAG_0_CLEARED_ON_SAVE`], the live sub-action keeping it.
pub fn saved_subaction_flags(kind: u32, flags: &[i32]) -> Vec<i32> {
    let mut bools: Vec<i32> = flags.to_vec();
    if FLAG_0_CLEARED_ON_SAVE.contains(&kind) {
        // `CDataArrays::SetFlag(0, 0)`: the array reaches flag 0 if it did not, as every setter of the arrays does.
        match bools.first_mut() {
            Some(flag) => *flag = 0,
            None => bools.push(0),
        }
    }
    bools
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::ai::movement::movement_controller::MovementController;
    use crate::ai::pathfinding::Mover;
    use crate::ai::pathfinding::grid::WalkGrid;
    use crate::world::World;

    /// A body that has no clips, poses or level: the step's rule alone.
    #[derive(Default)]
    pub(crate) struct Bare {
        pub(crate) carrying: Carrying,
        /// The clock's time of the harness's last step of it ([`tests::step`]): its next step is told the time since, as
        /// the owner's timer tells it.
        pub(crate) stepped_at: Option<f32>,
        pub(crate) controller: MovementController<()>,
        /// Where it is drawn: the origin by default.
        pub(crate) here: Vec3,
        /// The draws or sheathes (sub-action 48) it was asked: the command's ints and the time.
        pub(crate) sheathed: Vec<(Vec<i32>, f32)>,
        /// The data each draw or sheathe was handed, with the object's active weapon set when it was asked.
        pub(crate) drew: Vec<(CommandData, Option<i32>)>,
        /// The use spot it finds for any placeable: none by default.
        pub(crate) spot: Option<Vec2>,
        /// The radius the last use spot was asked with.
        pub(crate) asked_radius: std::cell::Cell<Option<f32>>,
        /// Whether it has the combat movement tree's strafe leaves.
        pub(crate) strafes: bool,
        /// The modes its weapon state was set with (`SetWeaponState`'s second argument), in order.
        pub(crate) weapon_modes: Vec<i32>,
        /// The safe spot it finds for a jump: none by default.
        pub(crate) landing: Option<Vec3>,
        /// What the last jump's safe spot was asked: the centre, the reach, whether reachable, and the creatures' discs.
        pub(crate) jump_asked: std::cell::RefCell<Option<(Vec3, f32, bool, Vec<u32>)>>,
        /// The rows it has clips for, and their seconds: its own nodes' lengths and its rows' step lengths.
        pub(crate) clips: std::collections::HashMap<i32, f32>,
        /// The rows it was asked to play, each with its blend and whether looping.
        pub(crate) played: Vec<(i32, crate::game::commands::animation::Blend, bool)>,
        /// The rows whose clips it was asked to let run out.
        pub(crate) ran_out: Vec<Option<i32>>,
        /// A row's step length where its clip runs on into another: longer than the clip's own seconds.
        pub(crate) step_lengths: std::collections::HashMap<i32, f32>,
        /// The clips it was asked to place: the row, the seconds and the placement.
        pub(crate) placed: Vec<(i32, f32, crate::game::sync::Placement)>,
        /// What a deathblow's start reads of its figure and its target's.
        pub(crate) figures: super::DeathblowFigures,
        /// The row it shows: 0 by default.
        pub(crate) showing: i32,
        /// The clips it was asked to play on a partner: the partner, the row, the blend, whether looping, the placement.
        pub(crate) partner_played: Vec<(
            u32,
            i32,
            crate::game::commands::animation::Blend,
            bool,
            Option<crate::game::sync::Placement>,
        )>,
        /// What an attack's and a use's steps asked of the body (their hosts' questions, recorded), told the step's clock
        /// and standing where the body is drawn.
        pub(crate) carrier: crate::game::carrier::recorded::Recorded,
        /// The projectiles its uses launched, as the world objects made for them.
        pub(crate) launched: Vec<u32>,
        /// How often `AttackEnd`'s pause was played.
        pub(crate) paused_at_end: usize,
    }

    impl Bare {
        /// The recorded carrier body at this step's clock, where the body stands.
        fn carrier_at(&mut self, now: f32) -> &mut crate::game::carrier::recorded::Recorded {
            self.carrier.now = now;
            self.carrier.here = self.here;
            &mut self.carrier
        }
    }

    impl CommandHost<()> for Bare {
        fn parts(&mut self) -> (&mut Carrying, &mut MovementController<()>) {
            (&mut self.carrying, &mut self.controller)
        }
        fn here(&self) -> Vec3 {
            self.here
        }
        fn forward(&self) -> Vec3 {
            Vec3::Y
        }
        fn posed(&self) -> bool {
            false
        }
        fn strafes(&self) -> bool {
            self.strafes
        }
        fn has_clip(&self, _: i32) -> bool {
            false
        }
        fn fly_clip(&self, _: i32) -> Option<FlyClip> {
            None
        }
        fn step_seconds(&self, _: &World, _: u32, row: i32) -> f32 {
            let seconds = self.step_lengths.get(&row).or_else(|| self.clips.get(&row));
            seconds.copied().unwrap_or(0.0)
        }
        fn clip_seconds(&self, row: i32) -> Option<f32> {
            self.clips.get(&row).copied()
        }
        fn played_clip_seconds(&self, row: i32) -> Option<f32> {
            self.clips.get(&row).copied()
        }
        fn playing_row(&self) -> i32 {
            self.showing
        }
        fn stop_left(&self, _: &World, _: u32) -> f32 {
            0.0
        }
        fn use_spot(
            &self,
            _: &WalkGrid,
            _: &crate::world::state::object::Object,
            _: &crate::world::state::object::place::Place,
            _: &crate::world::state::object::model_state::ModelState,
            _: &crate::world::state::script_variables::Locals,
            _: Vec3,
            radius: f32,
            _: f32,
            _: bool,
            _: &crate::world::placement::SafeProbe,
        ) -> Option<Vec2> {
            self.asked_radius.set(Some(radius));
            self.spot
        }
        fn jump_spot(
            &self,
            _: &WalkGrid,
            at: Vec3,
            reach: f32,
            reachable: bool,
            probe: &crate::world::placement::SafeProbe,
        ) -> Option<Vec3> {
            let discs = probe.discs.iter().map(|d| d.id).collect();
            *self.jump_asked.borrow_mut() = Some((at, reach, reachable, discs));
            self.landing
        }
        fn sees(&self, _: Option<crate::game::combat::attack::line_of_sight::SightRay>, _: u32) -> bool {
            true
        }
        fn views(&self, _: &World, _: u32, _: u32) -> bool {
            true
        }
        fn play_pause(&mut self) {}
        fn enter_idle(&mut self) {}
        fn begin_move(&mut self) {}
        fn set_weapon_state(&mut self, _: &mut World, _: u32, mode: i32, _: f32) {
            self.weapon_modes.push(mode);
        }
        fn let_clip_run_out(&mut self, row: Option<i32>) {
            self.ran_out.push(row);
        }
        fn play_looping(&mut self, _: i32) {}
        fn play_row(&mut self, row: i32, blend: crate::game::commands::animation::Blend, looping: bool) {
            self.played.push((row, blend, looping));
        }
        fn clip_placed(&mut self, row: i32, seconds: f32, placement: crate::game::sync::Placement) {
            self.placed.push((row, seconds, placement));
        }
        fn play_on_partner(
            &mut self,
            partner: u32,
            row: i32,
            blend: crate::game::commands::animation::Blend,
            looping: bool,
            placement: Option<crate::game::sync::Placement>,
        ) {
            self.partner_played.push((partner, row, blend, looping, placement));
        }
        fn fetch_clips(&mut self, _: i32) {}
        fn deathblow_figures(&self, _: u32) -> super::DeathblowFigures {
            self.figures
        }
        fn random(&mut self) -> u32 {
            0
        }
        fn sheathing(&mut self, world: &mut World, object: u32, command: &CommandData, now: f32) -> Option<f32> {
            self.sheathed.push((command.ints.clone(), now));
            let set = world
                .get(object)
                .map(|o| crate::test_support::creature_data(o).gear.active_weapon_set);
            self.drew.push((command.clone(), set));
            // The draw's clip runs a second.
            Some(DRAW_SECONDS)
        }
        fn controller_off_at(&mut self, _: f32) {}
        fn end_commands(&mut self, _: &mut World, _: u32) {}
        fn pause_at_end(&mut self) {
            self.paused_at_end += 1;
        }
        fn attacking(
            &mut self,
            now: f32,
            _: f32,
            run: &mut dyn FnMut(&mut dyn crate::game::swing::carry_out::AttackHost),
        ) {
            run(self.carrier_at(now));
        }
        fn using(&mut self, now: f32, _: f32, run: &mut dyn FnMut(&mut dyn crate::game::cast::use_ability::UseHost)) {
            run(self.carrier_at(now));
        }
        fn launched(&mut self, projectile: u32, _: &crate::game::cast::use_ability::Launched) {
            self.launched.push(projectile);
        }
        fn place(&mut self, _: Vec3, _: Option<Vec3>) {}
        fn say(&mut self, _: String) {}
        fn log(&mut self, _: &str) {}
        fn info(&mut self, _: &str) {}
        fn debug(&mut self, _: &str) {}
    }

    /// The seconds of the [`Bare`] body's draw or sheathe clip.
    const DRAW_SECONDS: f32 = 1.0;

    pub(crate) fn nowhere(
        _: &WalkGrid,
        _: Vec3,
        _: f32,
        _: Option<Vec2>,
        _: &crate::world::placement::SafeProbe,
        _: Mover,
    ) -> Option<Vec3> {
        None
    }

    /// [`step`] with the game's tables as `data` gives them.
    pub(crate) fn step_with_tables(
        w: &mut World,
        host: &mut Bare,
        c: u32,
        now: f32,
        data: Option<&dyn crate::world::game::Data>,
    ) {
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = data;
        // The owner's timer step: the time since its last step here, a frame's for its first.
        let update_ms = host
            .stepped_at
            .replace(now)
            .map_or(FRAME_MS, |then| (now - then) * 1000.0);
        let mut cx = StepCx {
            game: &mut f.game,
            ctx: crate::ai::move_update::PathContext {
                scene: None,
                focus: None,
                safe_spot: &nowhere,
            },
            object: c,
            now,
            frame_ms: FRAME_MS,
            update_ms,
        };
        step_commands(&mut cx, host)
    }

    /// The harness's frame, milliseconds: a creature's first step is told it.
    const FRAME_MS: f32 = 50.0;
}
