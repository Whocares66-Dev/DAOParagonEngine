//! A creature's current command carried out: the command step itself ([`step_commands`], `CCObject::StepCommands` 0x0073D320)
//! over the list of its sub-actions ([`SubActionList`]), the body's state of the commands carried there ([`Carrying`]) and
//! the walks' state and path search ([`Walk`]), and the rules it applies: the
//! stance a combat state asks for, the starts of the commands that walk (a conversation, a use, a move to an object, a jump, a
//! turn, a move through points), the events a conversation and a use send, a wait's end, and the sub-actions a save keeps of a
//! command under way and what a load makes of them. What the step asks of the creature's body (its clips, its root motion,
//! its drawn place) and of the level is its [`CommandHost`]'s, which the app answers with Bevy's players and the install.
//!
//! The rules were moved from the app as they were; each keeps the reading it was ported from.

mod carrying;
mod step;
pub(crate) mod sub_actions;
mod walk;

pub use carrying::Carrying;
pub use step::approach_ranged::ApproachRanged;
pub use step::deathblow::DeathblowFigures;
pub use step::move_to_location::MoveToLocation;
pub use step::move_to_points::PointsWalk;
pub use step::turn::{Toward, Turning};
pub use step::use_object::ApproachMelee;
pub use step::{CommandHost, Outcome, StepCx, step_commands, step_object_commands};
pub use sub_actions::{Answer, Entry, SubAction, SubActionList};
pub use walk::{Growing, Search, Searching, Walk};

use crate::game::commands::saved::DataArrays;
use crate::math::Vec2;
use crate::math::Vec3;
use crate::{
    game::commands::{
        ATTACK, CommandData, JUMP_TO_LOCATION, MOVE_TO_LOCATION, MOVE_TO_OBJECT, PLAY_ANIMATION, SHEATHING,
        SUBACTION_ANIMATION, SUBACTION_CONJURE, SUBACTION_MOVE_POINTS, SUBACTION_SWING, SUBACTION_WAIT, SUCCESSFUL,
        Subaction, USE_ABILITY, WAIT, animation::PlayingAnimation,
    },
    scripting::events::{EventData, Queued},
    world::World,
};

/// anim_combat 100 `enter`, a non-humanoid's start of combat (`CCCreature::EnterCombat` 0x006ABB9C: `SetInteger(0, 100)`).
pub const ENTER: i32 = 100;

/// The least reach of a conversation's walk to an object with no interaction radius ([`talk_approach`]: max(3, PerSpace + 1)).
pub const TALK_REACH: f32 = 3.0;

/// Whether the stance a creature is loaded with is the combat one (`stance` calls it once, at the first frame).
pub fn stance_at_load(combat_state: i32, template_drawn: bool, unsheathed: bool) -> bool {
    // The creature's load: 0x006BDC70 calls 0x006A7F30(combat state == 1), and a WeaponsDrawn instance's load
    // (0x006C04C0 -> 0x006A8580(1, 0)) 0x006A7F30(1).
    combat_state == 1 || (template_drawn && unsheathed)
}

/// anim_combat 101 `exit`, a non-humanoid's end of combat (`CCCreature::LeaveCombat` 0x006ABD5F: `SetInteger(0, 0x65)`).
pub const EXIT: i32 = 101;

/// The animation row of a humanoid's moving draw overlay (`EnterCombat` 0x006ABB30's `PlayOverlayAnimation(0x6C)`, which `LeaveCombat`
/// tests as active at 0x006ABC68: `PUSH 0x6C`; 108 `equip`).
pub const OVERLAY_DRAW: i32 = 108;
/// The animation row of a humanoid's moving sheathe overlay (`LeaveCombat`'s `PlayOverlayAnimation(0x6D)` at 0x006ABC85, 109).
pub const OVERLAY_SHEATHE: i32 = 109;

/// What a creature's change of combat state does besides the trees (`CCCreature::EnterCombat` 0x006ABA40, `LeaveCombat` 0x006ABBF0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Draw {
    /// Nothing queued or played.
    None,
    /// A non-humanoid's row 100 `enter` or 101 `exit` queued as a PlayAnimation in front ([`enter_command`], [`exit_command`]).
    Animation(i32),
    /// The upper-body overlay of a row played over the legs, `PlayOverlayAnimation(row, 0, 3.0)`, no command.
    Overlay(i32),
    /// A Sheathing command queued.
    Sheathing,
}

/// What a change of the combat state does: the command or overlay, and the stance (`SetCombatTrees`, 0x006A7F30) it asks, none
/// where the function returns without calling it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CombatChange {
    pub draw: Draw,
    pub trees: Option<bool>,
}

/// What a creature's state at a combat change is (the exe's own reads of it).
#[derive(Clone, Copy, Debug)]
pub struct CombatSeen {
    /// `ScriptBackend::ForScript_IsHumanoid` (0x006A25A0).
    pub humanoid: bool,
    /// `CCCombatData::WeaponsDrawn` (0x007C34C0).
    pub weapons_drawn: bool,
    /// `CCObject::GetCurrentCommandType` (0x0073C600) is not 0.
    pub has_current: bool,
    /// The mover's state (+0xB20) is not 0.
    pub moving: bool,
    /// The combat record's byte +0xA ([`crate::world::creature::drawn_weapons::TEMPLATE_DRAWN`]), which ends a humanoid's leave at once (0x006ABC3B).
    pub kept: bool,
}

/// `CCCreature::EnterCombat` (0x006ABA40) for the creature `seen` and the animation rows it has active (`active`,
/// `CCObject::IsAnimationActive` 0x00694E20).
pub fn enter_combat(seen: CombatSeen, active: impl Fn(i32) -> bool) -> CombatChange {
    if !seen.humanoid {
        // 0x006ABB73: with a command current the trees only; with none the row 100 queued and no trees (0x006ABBC9 to the
        // return at 0x006ABBE0).
        return if seen.has_current {
            CombatChange {
                draw: Draw::None,
                trees: Some(true),
            }
        } else {
            CombatChange {
                draw: Draw::Animation(ENTER),
                trees: None,
            }
        };
    }
    let draw = if seen.weapons_drawn {
        // 0x006ABA80: drawn, straight to the trees.
        Draw::None
    } else if !seen.has_current {
        // 0x006ABA8F: no command, the draw queued.
        Draw::Sheathing
    } else if seen.moving && !active(ENTER) && !active(OVERLAY_SHEATHE) {
        // 0x006ABB30: the flag (+0x448 of the object's body, the mover's +0xB20), then 100 and 0x6D inactive.
        Draw::Overlay(OVERLAY_DRAW)
    } else {
        Draw::None
    };
    CombatChange {
        draw,
        trees: Some(true),
    }
}

/// What `CCCreature::EnterCombat` (0x006ABA40) saw when `SetCombatState` (0x006AE0A0) called it (0x006AE0B9), kept with the
/// change for the host, which plays the overlay and asks the trees at the creature's turn as the enter would have then.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entered {
    /// `ScriptBackend::ForScript_IsHumanoid` (0x006A25A0).
    pub humanoid: bool,
    /// `CCObject::GetCurrentCommandType` (0x0073C600) was not 0: a command under way (one queued and not begun is not counted).
    pub had_current: bool,
}

/// The command half of `CCCreature::EnterCombat` (0x006ABA40), run where the exe runs it: inside `SetCombatState`
/// (0x006AE0A0, the CALL at 0x006AE0B9), so the script that set the state finds the command queued on its next line. A
/// humanoid with its weapons not drawn and no command (`GetCurrentCommandType` 0 at 0x006ABA8F) has the silent draw queued
/// at the back (`QueueNewCommand(0x27, data, 0, 0, 0, 0, 0)` at 0x006ABB0F, [`sheathing_command`]); a non-humanoid with no
/// command has row 100 put in front (`QueueNewCommand(0xE, data, 1, 1, 0, -1, 1)` at 0x006ABBC9, [`enter_command`]). The
/// overlay (0x006ABB30) and the trees are the host's ([`enter_combat`] with what this answers).
///
/// Run later, at the creature's turn, the draw came after `rules_core`'s own reply to the perception (`SetCombatState`, then
/// `WR_ClearAllCommands(OBJECT_SELF, TRUE)`, which frees it, then `AI_DetermineCombatRound`): it was queued behind the AI's
/// first command, the AI asked again at that command's end found it queued and chose nothing, and the draw, sending no
/// COMMAND_COMPLETE, ended without asking the AI again: hostiles that never acted (#521).
pub fn enter_combat_commands(f: &mut crate::scripting::commands::Functions<'_>, object: u32) -> Entered {
    let humanoid = if f.data.is_some() {
        crate::game::combat::attack::deathblow_start::combat_humanoid(f, object)
    } else {
        f.world
            .get(object)
            .is_some_and(|o| o.state.get("humanoid").copied().unwrap_or(0) != 0)
    };
    let had_current = crate::game::commands::current_command_type(f.world, object) != 0;
    let weapons_drawn = f
        .world
        .get(object)
        .is_some_and(crate::world::creature::drawn_weapons::weapons_drawn);
    let seen = CombatSeen {
        humanoid,
        weapons_drawn,
        has_current: had_current,
        // Read by the overlay's branch alone, which queues nothing.
        moving: false,
        kept: false,
    };
    match enter_combat(seen, |_| false).draw {
        Draw::Sheathing => {
            let command = sheathing_command(true, || f.world.random.crt_rand()); // `rand()` at 0x006ABAB2
            f.world.add_command(object, command); // CALL 0x006ABB0F
        }
        Draw::Animation(_) => {
            crate::game::commands::queue::queue_new_command(f, object, enter_command(), -1, true); // CALL 0x006ABBC9
        }
        Draw::None | Draw::Overlay(_) => {}
    }
    Entered { humanoid, had_current }
}

/// `CCCreature::LeaveCombat` (0x006ABBF0), as [`enter_combat`].
pub fn leave_combat(seen: CombatSeen, active: impl Fn(i32) -> bool) -> CombatChange {
    if !seen.humanoid {
        // 0x006ABD36: a command current, the trees; none, row 0x65 queued (`QueueNewCommand`, 0x006ABD8C) and no trees.
        return if seen.has_current {
            CombatChange {
                draw: Draw::None,
                trees: Some(false),
            }
        } else {
            CombatChange {
                draw: Draw::Animation(EXIT),
                trees: None,
            }
        };
    }
    let nothing = CombatChange {
        draw: Draw::None,
        trees: None,
    };
    if seen.kept {
        // 0x006ABC3B: the combat record's byte +0xA ends it.
        nothing
    } else if !seen.weapons_drawn {
        // 0x006ABC48: not drawn, the trees at 0x006ABDA4.
        CombatChange {
            draw: Draw::None,
            trees: Some(false),
        }
    } else if !seen.moving {
        // 0x006ABC55: standing, the sheathe queued.
        CombatChange {
            draw: Draw::Sheathing,
            trees: None,
        }
    } else if active(EXIT) || active(OVERLAY_DRAW) {
        // 0x006ABC62 and 0x006ABC73: row 0x65 or 0x6C active, nothing.
        nothing
    } else {
        // 0x006ABC85: the overlay of row 0x6D.
        CombatChange {
            draw: Draw::Overlay(OVERLAY_SHEATHE),
            trees: None,
        }
    }
}

/// Row 100 `enter` as the command a non-humanoid entering combat is given.
pub fn enter_command() -> CommandData {
    play_row_command(ENTER) // the data `EnterCombat` hands QueueNewCommand, its CALL at 0x006ABBC9
}

/// Row 101 `exit` as the command a non-humanoid leaving combat is given.
pub fn exit_command() -> CommandData {
    play_row_command(EXIT) // the data `LeaveCombat` hands QueueNewCommand, its CALL at 0x006ABD8C
}

/// A non-humanoid entering or leaving combat with no command under way plays row 100 `enter` or 101 `exit` (0x006ABBC9,
/// 0x006ABD8C: `QueueNewCommand(0xE, data, 1, 1, 0, -1, 1)` with `SetInteger(0, row)` and `SetInteger(3, 1)`): a PlayAnimation
/// put in front, static, with no add behaviour of its own (override -1), which holds it a clip's length before its first
/// attack (the wolf's 0.75 s in vanilla). A humanoid's draw is the Sheathing below.
///
/// The exe's data holds nothing else: its nLoops (int 2, as `COMMANDPLAYANIMATION` 0x0066FC20 sets it) and bBlendIn (int 7,
/// 2 for FALSE) stay 0 and flag 4 (play next) clear, so no loops, blending in, no play next. The int 3 set to 1 is one
/// `Commands::PlayAnimationStart` (0x00744870) neither copies to the play's sub-action (ints 0, 2, 4, 5, 7) nor reads, so it
/// has no slot here. As [`crate::game::commands::animation::PlayingAnimation::new`] reads them: `[row, nLoops 0, play next 0,
/// blend in 1]`.
fn play_row_command(row: i32) -> CommandData {
    CommandData {
        kind: PLAY_ANIMATION,
        ints: vec![row, 0, 0, 1],
        is_static: true,
        ..CommandData::default()
    }
}

/// The least delay of a humanoid's draw, ms (`EnterCombat::s_weaponDrawDelayMinMs`, the int at 0x00C353B8 read at 0x006ABA95).
pub const WEAPON_DRAW_DELAY_MIN_MS: i32 = 0;
/// The bound of a humanoid's draw delay, ms, never reached (`EnterCombat::s_weaponDrawDelayMaxMs`, the int at 0x00C021F0 read at
/// 0x006ABA9A).
pub const WEAPON_DRAW_DELAY_MAX_MS: i32 = 100;
/// The least delay of a humanoid's sheathe, ms (`LeaveCombat::s_weaponSheatheDelayMinMs`, the int at 0x00C021F4).
pub const WEAPON_SHEATHE_DELAY_MIN_MS: i32 = 1000;
/// The bound of a humanoid's sheathe delay, ms, never reached (`LeaveCombat::s_weaponSheatheDelayMaxMs`, the int at 0x00C021F8).
pub const WEAPON_SHEATHE_DELAY_MAX_MS: i32 = 3000;

/// A draw's or a sheathe's delay from its bounds, as `EnterCombat` (0x006ABA95..0x006ABABA) and `LeaveCombat` work it out: the least
/// where it is above 0, else 0 (`SETLE; SUB 1; AND`), plus `rand() % (max - min)` (`CDQ; IDIV`) where `max - min` is above 0, the
/// C runtime's `rand()` (0x008E6A8E) drawn then alone (`JLE` at 0x006ABAB0 passes the call).
fn weapon_delay(min: i32, max: i32, mut rand: impl FnMut() -> u32) -> i32 {
    let span = max.wrapping_sub(min);
    let least = if min > 0 { min } else { 0 };
    if span > 0 {
        // rand() is 0..=0x7FFF, so the signed remainder is the plain one.
        least.wrapping_add(rand() as i32 % span)
    } else {
        least
    }
}

/// The Sheathing command of a draw or a sheathe (`QueueNewCommand(0x27, data, 0, 0, 0, 0, 0)`, 0x006ABB0F): int 0 whether it
/// draws (`SetInteger(0, 1)` at 0x006ABAF1), int 1 its delay (`SetInteger(1, delay)` at 0x006ABAFB, [`weapon_delay`] over the
/// draw's or the sheathe's bounds), `rand` the C runtime's shared stream (`Randoms::crt_rand`).
pub fn sheathing_command(fighting: bool, rand: impl FnMut() -> u32) -> CommandData {
    let delay = if fighting {
        weapon_delay(WEAPON_DRAW_DELAY_MIN_MS, WEAPON_DRAW_DELAY_MAX_MS, rand)
    } else {
        weapon_delay(WEAPON_SHEATHE_DELAY_MIN_MS, WEAPON_SHEATHE_DELAY_MAX_MS, rand)
    };
    CommandData {
        kind: SHEATHING,
        ints: vec![i32::from(fighting), delay],
        // `QueueNewCommand`'s last argument 0 (0x006ABB0F, 0x006ABD15): its end sends no COMMAND_COMPLETE.
        silent: true,
        ..CommandData::default()
    }
}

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
pub fn speak_to(
    f: &mut crate::scripting::commands::Functions<'_>,
    target: u32,
    speaker: u32,
    command: &CommandData,
) -> i32 {
    if f.world.get(target).is_none() || f.world.is_dead(target) {
        return crate::game::combat::attack::FAILED;
    }
    let mut e = EventData::new(EVENT_TYPE_DIALOGUE);
    e.target = target;
    e.creator = speaker;
    e.ints = command.ints.clone();
    e.floats = command.floats.clone();
    e.objects = command.objects.clone();
    e.strings = command.strings.clone();
    f.run_event_script(target, e);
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
/// (0x00742C30) copies it into the sub-action: vector 0 the point, vector 1 the orientation ([`Location::vector`]). A creature
/// missing from the world, or an object that is not one, answers [`FLY_NOT_A_CREATURE`]. Otherwise the inputs of [`fly`]:
///
/// - the distance on the ground: the creature's position less the point (`SUBPS` at 0x007A2BFF), its x and y squared and
///   summed, its z multiplied out as `0 * 0` (`FLDZ; FMUL` at 0x007A2C1A), the sum's square root (`_CIsqrt` at 0x007A2C28);
/// - `to_facing`, the orientation's bearing (`ToAngle` at 0x007A2BEA, [`crate::math::angle::to_angle`]);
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
    let Some(o) = world
        .get(creature)
        .filter(|o| o.kind == crate::world::state::object::ObjectType::Creature)
    else {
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
    if world.is_dead(target) && !(placeable && !crate::world::objects::placeables::is_inventory_empty(t)) {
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
/// ptr [ESI+0x68c],BX`, `GetPlaceableAction`'s, the state "placeable_action"); a creature using a placeable whose TrapFlag is 1
/// (`007a7a4c CMP byte ptr [EDI+0x14],0x6 / JNZ` and `CMP dword ptr [ESI+0x628],0x1 / JNZ 0x007a7af8`) springs the trap and is
/// done (1) with no USE ([`crate::game::traps::trap_on_use`]); else, where the placeable has EVENT_TYPE_USE (14) enabled
/// (`007a7af8 PUSH 0xe / CALL 0x00698490 / CMP EAX,0x1 / JNZ 0x007a7bca`), USE is queued to it through
/// `AIMaster::AddEventDeltaTime(0, 0, user, target, 10)` (`007a7bc5 CALL 0x0064ace0`), its user the creator, int 0 1 where the user
/// is on its front side (`007a7b3b CALL 0x008d8b60 (Dot3 of +0x130 and the normalised user - placeable) / FCOMP float ptr
/// [0x00b190a4] (0.0) / TEST AH,0x1 / JNZ`, so 1 for a dot not below 0: the scripts' bVariation, a door swings away from its
/// user). The dot is in 3-D: the placeable's orientation vector as stored (+0x130, tilted or not unit as it was loaded) with
/// the user's place less the placeable's (`SUBPS` of +0x120 at 0x007A7B21) normalised by `Vector3::Normalized` (0x00451A30,
/// (1, 0, 0) for no direction), so a NaN or a dot below 0 is 0. The answer: 1, or -1.
pub fn use_object(
    world: &mut World,
    data: Option<&dyn crate::world::game::Data>,
    target: u32,
    user: u32,
    action: i32,
) -> i32 {
    let offered = |n| crate::world::objects::placeables::placeable_action(world, data, target, n) as i16;
    let asked = action as i16;
    if asked != offered(0) && asked != offered(1) {
        return crate::game::combat::attack::FAILED;
    }
    if let Some(p) = world.get_mut(target) {
        p.state
            .insert(crate::world::objects::PLACEABLE_ACTION, i32::from(asked));
    }
    if crate::game::traps::trap_on_use(world, target, user) {
        return SUCCESSFUL;
    }
    if crate::scripting::events::gated(world, target, USE) {
        return SUCCESSFUL;
    }
    let front = match (world.get(target), world.get(user)) {
        // `Vector3::Dot3` (0x008D8B60) of +0x130 and the normalised way to the user (0x007A7B2A).
        (Some(p), Some(u)) => p.orientation.dot((u.position - p.position).normalized()) >= 0.0,
        _ => true,
    };
    let mut e = EventData::new(USE);
    e.target = target;
    e.creator = user;
    e.ints = vec![i32::from(front)];
    let at = world.now;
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
    !flees && !crate::game::combat::melee_ring::within_band(here, there, range, least)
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

/// What a command put back by a load does at its first step. (A saved list that is empty ends the command with success
/// before the host sees it: `World::restore_commands`.)
#[derive(Debug, PartialEq)]
pub enum Resume {
    /// A wait with so many seconds left, or a swing or a conjure saved after its first step (flag 0 set): its set-up is
    /// skipped and only the time left counts down. No clip is restarted and the impact event is lost, as the exe's (DAOLib
    /// dev/SAVES.md :98); the creature stands in its pause for that time, the command then ending with success.
    Timed(f32),
    /// An animation set up (flag 0): the animation now playing (the record's int 0), its phase (int 3: 0 a one-shot, 1 a
    /// loop, 2 the play-next tail) and the record itself, whose TimeIndex and Length say where the step is (0x007A4390).
    Animation {
        animation: i32,
        phase: u8,
        saved: Subaction,
    },
    /// The handler's first step as for a new command: a swing or a conjure saved before its first step (flag 0 clear), a
    /// one-tick step still in the list (50, 8, 2, 48).
    Begin,
}

/// How a command with these saved sub-actions resumes. The waits' and animations' own time and phase are kept; the
/// others are the nearest behaviour, a fresh begin, which is said.
pub fn resume_of(command: &CommandData, subs: &[Subaction]) -> Resume {
    let find = |kind: u32| subs.iter().find(|s| s.kind == kind);
    match command.kind {
        WAIT => find(SUBACTION_WAIT).map_or(Resume::Begin, |s| {
            // The duration is Length, seeded from data int 0 only where Length is 0 (0x007A20C0); the runner counts
            // TimeIndex only for a timed sub-action, so an untimed one has all its duration left.
            let (total, elapsed) = if s.length_ms > 0 {
                (s.length_ms, s.elapsed_ms)
            } else {
                (s.ints.first().copied().unwrap_or(0), 0)
            };
            Resume::Timed((total - elapsed).max(0) as f32 / 1000.0)
        }),
        // Flag 0 is the set-up's: set, the handler only counts Length - TimeIndex down (a timed one, else nothing left).
        ATTACK | USE_ABILITY => subs
            .iter()
            .find(|s| {
                matches!(s.kind, SUBACTION_SWING | SUBACTION_CONJURE) && s.flags.first().copied().unwrap_or(false)
            })
            .map_or(Resume::Begin, |s| {
                let left = if s.length_ms > 0 { s.length_ms - s.elapsed_ms } else { 0 };
                Resume::Timed(left.max(0) as f32 / 1000.0)
            }),
        // Flag 0 clear: the set-up has not run, the handler plays the clip from its top.
        PLAY_ANIMATION => find(SUBACTION_ANIMATION)
            .filter(|s| s.flags.first().copied().unwrap_or(false))
            .map_or(Resume::Begin, |s| Resume::Animation {
                animation: s.ints.first().copied().unwrap_or(0),
                phase: s.ints.get(3).copied().unwrap_or(0).clamp(0, 2) as u8,
                saved: s.clone(),
            }),
        _ => Resume::Begin,
    }
}

/// The types whose flag 0 `SubAction::Write` (0x00743C70) writes cleared (0x00743C9F..0x00743CB9: `iVar1 == 0xE, 0xF, 4 or 0x34`,
/// then `SetFlag(0, 0)` before `WriteToSave` and the old value put back after, 0x00743D6A): a move to an object (4), the
/// animation (14, 15) and the move through places (52, [`SUBACTION_MOVE_POINTS`]) are set up again on a load.
const FLAG_0_CLEARED_ON_SAVE: [u32; 4] = [0xE, 0xF, 4, SUBACTION_MOVE_POINTS];

/// A sub-action's flags as `SubAction::Write` (0x00743C70) writes them, as the save's ints: flag 0 cleared for a type of
/// [`FLAG_0_CLEARED_ON_SAVE`], the live sub-action keeping it.
pub fn saved_subaction_flags(kind: u32, flags: &[bool]) -> Vec<i32> {
    let mut bools: Vec<i32> = flags.iter().map(|b| i32::from(*b)).collect();
    if FLAG_0_CLEARED_ON_SAVE.contains(&kind) {
        // `CDataArrays::SetFlag(0, 0)`: the array reaches flag 0 if it did not, as every setter of the arrays does.
        match bools.first_mut() {
            Some(flag) => *flag = 0,
            None => bools.push(0),
        }
    }
    bools
}

/// The data array index the play's speed is at, which `Commands::PlayAnimationStart` (0x00744870) copies (`GetFloat(3)` at
/// 0x00744949, `SetFloat(3, ..)` at 0x00744956) and `CSSubActionHandler::PlayAnimation` (0x007A4390) applies above 0.
const PLAY_SPEED_FLOAT: usize = 3;

/// The play-next flag's index in a PlayAnimation's data (`GetFlag(4)` at 0x00744960, `SetFlag(4, ..)` at 0x0074496A).
const PLAY_NEXT_FLAG: usize = 4;

/// The ints of a PlayAnimation command's data that `Commands::PlayAnimationStart` (0x00744870) copies to its sub-action 37, in
/// the order it copies them (0x007448E5 to 0x0074493F): the animation, nLoops, the explicit next, the lead and the blend.
const PLAY_COPIED_INTS: [usize; 5] = [0, 2, 4, 5, 7];

/// `Commands::PlayAnimationStart` (0x00744870): the data of the play's sub-action 37, a new `CDataArrays` (0x00A59E10, every
/// array empty) given the command data's ints 0, 2, 4, 5 and 7, its float 3 and its flag 4, each read as 0 past its array
/// (`GetInteger` 0x00A5A220, `GetFloat` 0x00A5A250, `GetFlag` 0x00A5A280) and each set growing its array to reach it
/// (`SetInteger` 0x00A5B710, `SetFloat` 0x00A5B7D0, `SetFlag` 0x00A5B890): so 8 ints, 4 floats and 5 flags, nothing else of
/// the command's. Its int 1 and string 0 are the tree's sub-action 5 ([`crate::game::performing::animation_tree_order`]), its flag 7
/// the sub-action's byte +4. `record` is the command's data in the save's layout ([`CommandData::to_saved`]); the answer is
/// the sub-action's ints, floats and flags. Left: a queued block's float 3 of 1.0 (`QueuePlayAnimation` 0x0073D150 at
/// 0x0073D1C1) is copied as 0, no command here keeping the speed, which at 1.0 changes nothing of the play (0x007A4390).
pub fn play_animation_start(record: &DataArrays) -> (Vec<i32>, Vec<f32>, Vec<i32>) {
    // Each set grows its array to the index (the last int's, 7, the highest).
    let mut ints = vec![0; PLAY_COPIED_INTS[PLAY_COPIED_INTS.len() - 1] + 1];
    for index in PLAY_COPIED_INTS {
        ints[index] = record.ints.get(index).copied().unwrap_or(0);
    }
    let mut floats = vec![0.0; PLAY_SPEED_FLOAT + 1];
    floats[PLAY_SPEED_FLOAT] = record.floats.get(PLAY_SPEED_FLOAT).copied().unwrap_or(0.0);
    let mut flags = vec![0; PLAY_NEXT_FLAG + 1];
    flags[PLAY_NEXT_FLAG] = record.flags.get(PLAY_NEXT_FLAG).copied().unwrap_or(0);
    (ints, floats, flags)
}

/// The sub-actions of the command under way that a save keeps (`SubAction::Write` 0x00743C70: type, flag, interruptible
/// byte, TimeIndex, LastTimeIndex, Length, StartTime, data; DAOLib dev/SAVES.md :158) for the two the host can say, read
/// back by `resume_of`: the wait (36), whose Length is the whole wait and TimeIndex what has gone (0x007A20C0), and the
/// animation (37) with its flag 0 set once its set-up is done, the animation now playing in int 0 and the phase in int 3
/// (0x007A4390), the rest of its data what `PlayAnimationStart` copied of the command's ([`play_animation_start`]). Any other
/// command is none here: the host gives an ExecuteEffect's from its own state, the list's own steps are saved by the list
/// ([`SubActionList::saved`]), and a save of any other begins it again. The animation's Length and TimeIndex are the step's own: the exe adds the
/// next step's length to the TimeIndex at each phase change (`PlayAnimation` 0x007A4390 sets +0x14 = +0xC + length), so it
/// accumulates them over the phases, and only what is left, Length - TimeIndex, is read (`SubAction::RemainingMs` 0x007A1AE0), the same.
/// The interruptible byte is 0 (`SubAction::SubAction` 0x00742120 clears it, and the animation's creators leave it).
/// `saved_data` gives a command's data in the save's layout, of which the animation's is [`play_animation_start`]'s copy.
pub fn live_subactions(
    command: &CommandData,
    until: Option<f32>,
    animating: Option<(&PlayingAnimation, (f32, f32))>,
    kept: Option<&Subaction>,
    now: f32,
    saved_data: &dyn Fn(&CommandData) -> DataArrays,
) -> Option<Vec<Subaction>> {
    let ms = |seconds: f32| (seconds * 1000.0).round() as i32;
    match command.kind {
        WAIT => {
            let total = ms(command.floats.first().copied().unwrap_or(0.0)).max(0);
            let left = ms((until? - now).max(0.0)).min(total);
            Some(vec![Subaction {
                kind: SUBACTION_WAIT,
                elapsed_ms: total - left,
                last_ms: total - left,
                length_ms: total,
                ints: vec![total],
                ..Subaction::default()
            }])
        }
        PLAY_ANIMATION => {
            let (playing, (began, seconds)) = animating?;
            let length = ms(seconds).max(0);
            let elapsed = ms((now - began).max(0.0)).min(length);
            let (mut ints, floats, bools) = play_animation_start(&saved_data(command));
            ints.resize(ints.len().max(6), 0);
            ints[0] = playing.animation;
            ints[3] = i32::from(playing.phase().unwrap_or(0));
            // The lead as the step holds it now: raised to 100 at the set-up, cleared once the next clip is taken up (0x007A4390).
            ints[5] = playing.lead();
            let mut flags: Vec<bool> = bools.iter().map(|b| *b != 0).collect();
            flags.resize(flags.len().max(1), false);
            flags[0] = true;
            Some(vec![Subaction {
                kind: SUBACTION_ANIMATION,
                elapsed_ms: elapsed,
                length_ms: length,
                ints,
                flags,
                // What a load put back stands as read, the sub-action's own bytes (CoreSubaction, the interruptible byte,
                // LastTimeIndex, the delay): nothing in the exe's runner (0x0073CB60) moves them.
                // A new one's CoreSubaction is the start's: `Commands::PlayAnimationStart` (0x00744870) passes GetFlag(7) == 0
                // (`SETZ` at 0x0074497B) to `AddSubAction` (0x0073D4D0, which stores it at +4): set for a script's command
                // (0x0066FC20 sets no flag 7), clear for the idle twitch's (0x006AB6E0 sets it).
                flag: kept.map_or(
                    !command.flag(crate::game::commands::queue::PLAY_INTERRUPTIBLE_FLAG),
                    |k| k.flag,
                ),
                interruptable: kept.map_or(0, |k| k.interruptable),
                last_ms: kept.map_or(0, |k| k.last_ms),
                delay_ms: kept.map_or(0, |k| k.delay_ms),
                // The data's other arrays (the four floats of an animation) as read, a new one's the start's.
                floats: kept.map_or(floats, |k| k.floats.clone()),
                objects: kept.map(|k| k.objects.clone()).unwrap_or_default(),
                strings: kept.map(|k| k.strings.clone()).unwrap_or_default(),
                vectors: kept.map(|k| k.vectors.clone()).unwrap_or_default(),
                quaternions: kept.map(|k| k.quaternions.clone()).unwrap_or_default(),
            }])
        }
        _ => None,
    }
}

/// Whether a resumed `PlayAnimation` step shows a clip: `CSSubActionHandler::PlayAnimation` (0x007A4390) makes no play call
/// for a step whose flag 0 is set, so the clip the creature shows after a load is the one the loader plays,
/// `CCObject::LoadFromStruct`'s ObjectLoopingAnimation (0x3F80, 0x00698F9D to 0x00699045: the saved id played from its start),
/// which is a loop's: the step's phase 1. A one-shot's or a tail's step runs out standing.
pub fn resumed_clip_plays(phase: u8) -> bool {
    phase == 1
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::game::commands::{
        MOVE_TO_POINTS, SUBACTION_APPROACH_MELEE, SUBACTION_APPROACH_OBJECT, SUBACTION_APPROACH_POINT,
        SUBACTION_PENDING,
    };
    use crate::world::state::object::ObjectType;

    /// The four types `SubAction::Write` (0x00743C70) compares at 0x00743D1E..0x00743D31: 0xE, 0xF, 4 and 0x34.
    const CLEARED_TYPES: [u32; 4] = [
        SUBACTION_APPROACH_POINT,
        SUBACTION_APPROACH_OBJECT,
        SUBACTION_APPROACH_MELEE,
        SUBACTION_MOVE_POINTS,
    ];

    /// `SubAction::Write` (0x00743C70): a sub-action of type 0xE, 0xF, 4 or 0x34 is written with flag 0 clear
    /// (`SetFlag(0, 0)` at 0x00743D49 before `WriteToSave`).
    #[test]
    fn subaction_write_0x00743c70_clears_flag_0_of_the_four_types() {
        for kind in CLEARED_TYPES {
            assert_eq!(saved_subaction_flags(kind, &[true])[0], 0, "type {kind}");
        }
    }

    /// `SubAction::Write` (0x00743C70) clears flag 0 alone: the other flags of the four types are written as they are.
    #[test]
    fn subaction_write_0x00743c70_writes_the_other_flags_as_they_are() {
        for kind in CLEARED_TYPES {
            assert_eq!(
                saved_subaction_flags(kind, &[true, true, false, true]),
                [0, 1, 0, 1],
                "type {kind}"
            );
        }
    }

    /// `SubAction::Write` (0x00743C70) puts the old flag 0 back after the write (0x00743D6A): the live sub-action keeps it.
    #[test]
    fn subaction_write_0x00743c70_the_live_flag_0_stays() {
        for kind in CLEARED_TYPES {
            let flags = vec![true, true];
            let _ = saved_subaction_flags(kind, &flags);
            assert_eq!(flags, [true, true], "type {kind}");
        }
    }

    /// `SubAction::Write` (0x00743C70): any other type skips the clear (0x00743D33) and is written with its flags as they
    /// are, flag 0 included.
    #[test]
    fn subaction_write_0x00743c70_other_types_keep_flag_0() {
        for kind in [
            SUBACTION_WAIT,
            SUBACTION_ANIMATION,
            crate::game::commands::SUBACTION_EXECUTE_EFFECT,
            SUBACTION_PENDING,
            0,
        ] {
            assert_eq!(
                saved_subaction_flags(kind, &[true, false, true]),
                [1, 0, 1],
                "type {kind}"
            );
        }
        assert!(
            saved_subaction_flags(SUBACTION_WAIT, &[]).is_empty(),
            "no flag is added"
        );
    }

    /// `SubAction::Write` (0x00743C70)'s `SetFlag(0, 0)` (0x00A5B890) grows an array that has no flag 0 to reach it.
    #[test]
    fn subaction_write_0x00743c70_an_empty_array_reaches_flag_0() {
        for kind in CLEARED_TYPES {
            assert_eq!(saved_subaction_flags(kind, &[]), [0], "type {kind}");
        }
    }

    /// A door whose state 0 (locked) offers Unlock (5) and Destroy (4), state 1 (closed) Open (1).
    fn door_data() -> crate::test_support::Placeables {
        crate::test_support::Placeables::default()
            .state(crate::test_support::ANY, 0, [5, 0, 0, 4, 0, 0, 0])
            .state(
                crate::test_support::ANY,
                crate::test_support::ANY,
                [1, 0, 0, 0, 0, 0, 0],
            )
    }

    fn door_and_user() -> (World, u32, u32) {
        let mut w = World::default();
        let area = w.module();
        let door = w.add(ObjectType::Placeable, "door", "door", area, Vec3::new(0.0, 1.0, 0.0));
        w.get_mut(door).unwrap().state.insert("health", 1);
        let user = w.add(ObjectType::Creature, "user", "user", area, Vec3::ZERO);
        w.set_dead_for_test(user, false);
        (w, door, user)
    }

    fn uses(w: &mut World) -> usize {
        w.take_due_for_test().iter().filter(|(_, e)| e.kind == 14).count()
    }

    /// Sub-action 21 (`CSSubActionHandler::UseObject` 0x007A78F0) uses only with an action the placeable's state offers: a script's
    /// Open on a locked door fails (-1) with no USE and leaves GetPlaceableAction alone; the Unlock it offers is used and kept.
    #[test]
    fn a_use_needs_an_action_the_state_offers() {
        let (mut w, door, user) = door_and_user();
        assert_eq!(
            use_object(&mut w, Some(&door_data()), door, user, 1),
            crate::game::combat::attack::FAILED
        );
        assert_eq!(uses(&mut w), 0);
        assert_eq!(
            w.get(door).unwrap().state.get(crate::world::objects::PLACEABLE_ACTION),
            None
        );
        assert_eq!(use_object(&mut w, Some(&door_data()), door, user, 5), SUCCESSFUL);
        assert_eq!(uses(&mut w), 1);
        assert_eq!(
            w.get(door).unwrap().state.get(crate::world::objects::PLACEABLE_ACTION),
            Some(&5)
        );
        // A plot door can't be destroyed: its Destroy reads as no action (0x0074C744).
        w.get_mut(door).unwrap().state.insert("plot", 1);
        assert_eq!(
            use_object(&mut w, Some(&door_data()), door, user, 4),
            crate::game::combat::attack::FAILED
        );
    }

    /// `CSSubActionHandler::UseObject` (0x007A78F0): the command's action is compared and kept as a short (`MOVZX EBX,AX` at
    /// 0x007A7A1C, `CMP BX,AX` at 0x007A7A2D, `MOV word ptr [ESI+0x68c],BX` at 0x007A7A45): an int whose low word is an
    /// offered action is used, and the low word is what the placeable keeps.
    #[test]
    fn use_object_0x007a78f0_the_action_is_compared_and_kept_as_a_short() {
        let (mut w, door, user) = door_and_user();
        assert_eq!(use_object(&mut w, Some(&door_data()), door, user, 0x1_0005), SUCCESSFUL);
        assert_eq!(uses(&mut w), 1);
        assert_eq!(
            w.get(door).unwrap().state.get(crate::world::objects::PLACEABLE_ACTION),
            Some(&5)
        );
    }

    /// The use's head: a target gone or dead fails with -3, unless it is a placeable with something inside (a corpse's bag); out
    /// of sight -1; a target that is no placeable is done with no event (0x007A78F0).
    #[test]
    fn a_use_fails_on_a_gone_dead_or_unseen_target() {
        let (mut w, door, user) = door_and_user();
        assert_eq!(use_check(&w, door, user, true), Ok(true));
        assert_eq!(
            use_check(&w, door, user, false),
            Err(crate::game::combat::attack::FAILED)
        );
        assert_eq!(use_check(&w, 9999, user, true), Err(USE_INVALID_DATA));
        assert_eq!(use_check(&w, user, user, true), Ok(false));
        w.get_mut(door).unwrap().state.insert("health", 0);
        assert_eq!(use_check(&w, door, user, true), Err(USE_INVALID_DATA));
        let area = w.module();
        let item = w.add(ObjectType::Item, "loot", "loot", area, Vec3::ZERO);
        w.get_mut(door).unwrap().inventory.push(item);
        assert_eq!(use_check(&w, door, user, true), Ok(true));
    }

    /// The events of `kind` queued, drained.
    fn queued(w: &mut World, kind: i32) -> Vec<EventData> {
        w.take_due_for_test()
            .into_iter()
            .map(|(_, e)| e)
            .filter(|e| e.kind == kind)
            .collect()
    }

    /// `CSSubActionHandler::UseObject` (0x007A78F0): a target that names no object (`GetGameObjectById` null, `JZ 0x007a7be4`
    /// at 0x007A794A) fails with -3, COMMAND_FAILED_INVALID_DATA.
    #[test]
    fn use_object_0x007a78f0_a_target_gone_fails_with_invalid_data() {
        let (w, _, user) = door_and_user();
        assert_eq!(use_check(&w, 9999, user, true), Err(USE_INVALID_DATA));
        assert_eq!(
            use_check(&w, 9999, user, false),
            Err(USE_INVALID_DATA),
            "before the sight is asked"
        );
    }

    /// `CSSubActionHandler::UseObject` (0x007A78F0): a dead target fails with -3 (0x007A798F) unless it is a placeable whose
    /// inventory is not empty (0x007A7994, `IsInventoryEmpty` 0x006A4500): a dead creature holding items is no placeable and
    /// fails, a dead placeable with nothing in it fails, one with loot goes on.
    #[test]
    fn use_object_0x007a78f0_a_dead_target_fails_unless_a_placeable_holds_items() {
        let (mut w, door, user) = door_and_user();
        let area = w.module();
        w.get_mut(door).unwrap().state.insert("health", 0);
        assert_eq!(use_check(&w, door, user, true), Err(USE_INVALID_DATA));
        let item = w.add(ObjectType::Item, "loot", "loot", area, Vec3::ZERO);
        w.get_mut(door).unwrap().inventory.push(item);
        assert_eq!(use_check(&w, door, user, true), Ok(true));
        let corpse = w.add(ObjectType::Creature, "corpse", "corpse", area, Vec3::ZERO);
        w.set_dead_for_test(corpse, true);
        let held = w.add(ObjectType::Item, "held", "held", area, Vec3::ZERO);
        w.get_mut(corpse).unwrap().inventory.push(held);
        assert_eq!(use_check(&w, corpse, user, true), Err(USE_INVALID_DATA));
    }

    /// `CSSubActionHandler::UseObject` (0x007A78F0): a live target out of the user's line of sight (`Combat::LineOfSight`
    /// 0x0067C750 false) fails with -1 (0x007A79C8), a placeable or not.
    #[test]
    fn use_object_0x007a78f0_a_target_out_of_sight_fails() {
        let (w, door, user) = door_and_user();
        assert_eq!(
            use_check(&w, door, user, false),
            Err(crate::game::combat::attack::FAILED)
        );
        let (mut w, _, user) = door_and_user();
        let area = w.module();
        let other = w.add(ObjectType::Creature, "other", "other", area, Vec3::ZERO);
        w.set_dead_for_test(other, false);
        assert_eq!(
            use_check(&w, other, user, false),
            Err(crate::game::combat::attack::FAILED)
        );
    }

    /// `CSSubActionHandler::UseObject` (0x007A78F0): a live target in sight that is not a placeable (type byte +0x14 not 0xA,
    /// 0x007A79E4) is done with no event: `Ok(false)`, the use not going on to the action.
    #[test]
    fn use_object_0x007a78f0_a_target_not_a_placeable_is_done_with_no_event() {
        let (mut w, _, user) = door_and_user();
        let area = w.module();
        let other = w.add(ObjectType::Creature, "other", "other", area, Vec3::ZERO);
        w.set_dead_for_test(other, false);
        assert_eq!(use_check(&w, other, user, true), Ok(false));
        assert!(w.take_due_for_test().is_empty());
    }

    /// `CSSubActionHandler::UseObject` (0x007A78F0): a creature using a placeable whose TrapFlag is 1 (+0x628) gets
    /// EVENT_TYPE_TRAP_TRIGGERED queued, creator the user, where it is enabled, nothing where it is not, and no USE either
    /// way, the use done (1). A user that is no creature (0x007A7A4C) uses the placeable as any.
    #[test]
    fn use_object_0x007a78f0_a_creature_springs_the_trap_and_sends_no_use() {
        use crate::game::traps::{TRAP_FLAG, TRAP_TRIGGERED};
        let (mut w, door, user) = door_and_user();
        w.get_mut(door).unwrap().state.insert(TRAP_FLAG, 1);
        assert_eq!(use_object(&mut w, Some(&door_data()), door, user, 5), SUCCESSFUL);
        let due = w.take_due_for_test();
        let sprung: Vec<_> = due.iter().filter(|(_, e)| e.kind == TRAP_TRIGGERED).collect();
        assert_eq!(sprung.len(), 1);
        assert_eq!((sprung[0].1.target, sprung[0].1.creator), (door, user));
        assert!(!due.iter().any(|(_, e)| e.kind == USE));
        w.get_mut(door).unwrap().disabled_events.insert(TRAP_TRIGGERED);
        assert_eq!(use_object(&mut w, Some(&door_data()), door, user, 5), SUCCESSFUL);
        assert!(
            w.take_due_for_test().is_empty(),
            "nothing where the trap's event is off"
        );
        let area = w.module();
        let lever = w.add(ObjectType::Placeable, "lever", "lever", area, Vec3::ZERO);
        assert_eq!(use_object(&mut w, Some(&door_data()), door, lever, 5), SUCCESSFUL);
        assert_eq!(queued(&mut w, USE).len(), 1, "a user that is no creature uses it");
    }

    /// `CSSubActionHandler::UseObject` (0x007A78F0): EVENT_TYPE_USE is queued to the placeable (`AddEventDeltaTime(0, 0, user,
    /// target, 10)` at 0x007A7BC5), its creator the user, where the placeable has it enabled (0x007A7AFC); where it is off
    /// the use is done (1) with no event.
    #[test]
    fn use_object_0x007a78f0_queues_use_to_the_placeable_where_enabled() {
        let (mut w, door, user) = door_and_user();
        assert_eq!(use_object(&mut w, Some(&door_data()), door, user, 5), SUCCESSFUL);
        let used = queued(&mut w, USE);
        assert_eq!(used.len(), 1);
        assert_eq!((used[0].target, used[0].creator), (door, user));
        w.get_mut(door).unwrap().disabled_events.insert(USE);
        assert_eq!(use_object(&mut w, Some(&door_data()), door, user, 5), SUCCESSFUL);
        assert!(queued(&mut w, USE).is_empty());
        assert_eq!(
            w.get(door).unwrap().state.get(crate::world::objects::PLACEABLE_ACTION),
            Some(&5),
            "the action still kept"
        );
    }

    /// `CSSubActionHandler::UseObject` (0x007A78F0): USE's int 0 is 1 where `Vector3::Dot3` (0x008D8B60) of the placeable's
    /// orientation (+0x130, as stored) and the normalised way to the user (`Vector3::Normalized` 0x00451A30) is not below 0,
    /// else 0. The dot is in 3-D: a tilted orientation counts its z; a zero one gives 0, so 1; a user on the placeable's
    /// place has no way to it, taken as +x.
    #[test]
    fn use_object_0x007a78f0_int_0_says_the_user_is_in_front_in_3d() {
        let front = |orientation: Vec3, user_at: Vec3| {
            let (mut w, door, user) = door_and_user();
            w.get_mut(door).unwrap().orientation = orientation;
            w.get_mut(user).unwrap().position = user_at;
            assert_eq!(use_object(&mut w, Some(&door_data()), door, user, 5), SUCCESSFUL);
            queued(&mut w, USE)[0].ints.clone()
        };
        // The door at (0, 1, 0) facing +y: a user beyond it is in front, one at the origin behind.
        assert_eq!(front(Vec3::Y, Vec3::new(0.0, 3.0, 0.0)), [1]);
        assert_eq!(front(Vec3::Y, Vec3::ZERO), [0]);
        // Tilted up: the way (0, -1, 1) meets (0, 0.1, 1) at a positive dot, though behind on the ground.
        assert_eq!(front(Vec3::new(0.0, 0.1, 1.0), Vec3::new(0.0, 0.0, 1.0)), [1]);
        // No orientation: the dot is 0, not below it.
        assert_eq!(front(Vec3::ZERO, Vec3::ZERO), [1]);
        // On the door's place: the way is +x, behind an orientation along -x.
        assert_eq!(front(Vec3::new(-1.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0)), [0]);
    }

    /// StartConversationStart (0x007452A0): an object with no interaction radius (0x00745368) is walked to within max(3,
    /// PerSpace + 1) (0x00745386, 0x00745392); one with a radius is approached at the spot before its face, radius + PerSpace
    /// out, only from farther than that spot (0x00745516), and faced after; from nearer the speaker talks where it stands.
    #[test]
    fn a_talk_walks_to_its_reach_or_to_the_spot_before_the_object() {
        assert_eq!(
            talk_approach(0.0, 0.5, Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0), Vec3::new(9.0, 0.0, 0.0)),
            TalkApproach::Follow { reach: 3.0 }
        );
        assert_eq!(
            talk_approach(0.0, 2.5, Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0), Vec3::new(9.0, 0.0, 0.0)),
            TalkApproach::Follow { reach: 3.5 }
        );
        let bookcase = Vec3::new(10.0, 0.0, 0.0);
        match talk_approach(1.0, 0.5, bookcase, Vec3::new(0.0, 2.0, 0.0), Vec3::new(10.0, 9.0, 0.0)) {
            TalkApproach::ToSpot { spot, range, face } => {
                assert!((spot.y - 1.5).abs() < 1e-6 && spot.x == 10.0, "{spot:?}");
                assert_eq!((range, face), (0.5, bookcase));
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(
            talk_approach(1.0, 0.5, bookcase, Vec3::new(0.0, 1.0, 0.0), Vec3::new(10.0, 1.0, 0.0)),
            TalkApproach::Here
        );
    }

    /// A conversation with `target`, its dialog "d".
    fn talk_to(target: u32) -> CommandData {
        CommandData {
            kind: crate::game::commands::START_CONVERSATION,
            objects: vec![target],
            strings: vec!["d".to_string()],
            ..CommandData::default()
        }
    }

    /// A live creature at the origin (the [`Bare`] body's place) with a conversation queued with a new placeable at `at`
    /// of interaction radius `radius` and orientation `orientation`.
    fn talker(at: Vec3, radius: f32, orientation: Vec3) -> (World, u32, u32) {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        set_health(&mut w, c, 10.0);
        let t = w.add(ObjectType::Placeable, "t", "t", area, at);
        // Alive: the talk's first step fails on a target with no health (`talk_waits`, 0x007A3700). A placeable's health is
        // its own (`health_of`'s state "health"), not a creature property.
        let o = w.get_mut(t).unwrap();
        o.state.insert("health", 10);
        o.interaction_radius = radius;
        o.orientation = orientation;
        w.add_command(c, talk_to(t));
        events(&mut w);
        (w, c, t)
    }

    /// Where the talk's walk is going after its first step: the band's goal once a path is walked, else the search's.
    fn talk_goal(w: &World, c: u32) -> Option<Vec2> {
        let k = front_walk(w, c)?;
        k.band
            .as_ref()
            .map(|b| b.goal)
            .or_else(|| k.searching.as_ref().map(|s| s.goal.xy()))
    }

    /// `Commands::StartConversationStart` (0x007452A0): a speaker whose creature cast (slot 0x10, 0x007452E6) is null
    /// adds no sub-action (JZ 0x00745606 at 0x00745309): no walk, no talk, and the command ends in success at the next
    /// step, not in its own.
    #[test]
    fn start_conversation_start_0x007452a0_adds_nothing_for_an_object_not_a_creature() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let t = creature(&mut w, area, 0, Vec3::new(6.0, 0.0, 0.0));
        set_health(&mut w, t, 10.0);
        w.add_command(p, talk_to(t));
        events(&mut w);
        let mut host = Bare::default();
        step(&mut w, &mut host, p, 0.0);
        assert!(w.finished(p));
        assert!(steps(&w, p).is_empty(), "no walk and no talk");
        assert!(ends(&mut w, p).is_empty(), "not ended in its own step");
        w.advance_step();
        assert_eq!(
            ends(&mut w, p),
            [(crate::game::commands::START_CONVERSATION, SUCCESSFUL)]
        );
    }

    /// 0x00745368..0x007453E7: a target of no interaction radius is followed (sub-action 15) within max(3.0, PerSpace + 1.0)
    /// (the double at 0x00AF0C38, the float at 0x00B0F268): the default PerSpace, 0.6 (1.6 with the 1.0), gives 3.0; 2.5 gives
    /// 3.5. No turn (sub-action 40) follows a follow.
    #[test]
    fn start_conversation_start_0x007452a0_follows_a_target_of_no_radius_within_its_reach() {
        assert_eq!(
            talk_approach(
                0.0,
                crate::game::combat::attack::reach::APPEARANCE_RADIUS,
                Vec3::ZERO,
                Vec3::Y,
                Vec3::new(9.0, 0.0, 0.0)
            ),
            TalkApproach::Follow { reach: TALK_REACH }
        );
        assert_eq!(
            talk_approach(0.0, 2.5, Vec3::ZERO, Vec3::Y, Vec3::new(9.0, 0.0, 0.0)),
            TalkApproach::Follow { reach: 3.5 }
        );
        let (mut w, c, t) = talker(Vec3::new(4.0, 0.0, 0.0), 0.0, Vec3::Y);
        let mut host = Bare::default();
        step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
        let follow = follow_walk(&w, c).expect("a follow of the target");
        assert_eq!((follow.target, follow.range), (t, (TALK_REACH, 0.0)));
        assert!(turn_point(&w, c).is_none(), "no turn after a follow");
        assert_eq!(talk_step(&w, c), Some((t, false)), "not yet within reach");
    }

    /// 0x007453B8 `SetFloat(0, reach)` is all the follow (sub-action 15) is given to stop by: the reach is the same wherever
    /// the speaker stands and however the target is turned, a speaker already within it is done with the follow at once and
    /// goes on to the talk (0x007455AE), and one beyond it walks first.
    #[test]
    fn start_conversation_start_0x007452a0_gives_the_follow_its_reach_alone() {
        for (facing, speaker) in [
            (Vec3::Y, Vec3::new(9.0, 0.0, 0.0)),
            (Vec3::ZERO, Vec3::new(0.5, 0.0, 0.0)),
            (Vec3::new(0.0, 3.0, 4.0), Vec3::new(0.0, 0.0, 7.0)),
        ] {
            assert_eq!(
                talk_approach(0.0, 0.5, Vec3::ZERO, facing, speaker),
                TalkApproach::Follow { reach: TALK_REACH },
                "{facing:?} {speaker:?}"
            );
        }
        let (mut w, c, t) = talker(Vec3::new(2.0, 0.0, 0.0), 0.0, Vec3::Y);
        let mut host = Bare::default();
        step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
        assert!(follow_walk(&w, c).is_none() && searching(&w, c).is_none());
        assert_eq!(talk_step(&w, c), Some((t, true)));

        let (mut w, c, _) = talker(Vec3::new(4.0, 0.0, 0.0), 0.0, Vec3::Y);
        let mut host = Bare::default();
        step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
        assert!(follow_walk(&w, c).is_some() && talk_step(&w, c).is_some_and(|(_, waited)| !waited));
    }

    /// 0x007455AE..0x00745601: sub-action 12 (Talk) is added on a copy of the command's data, flag 0 cleared
    /// (`SetFlag(0, 0)` at 0x007455F1): toward the command's object 0 with its string 0, and not yet started, so the talk's
    /// first step waits (`talk_waits`, 0x007A3700) and the start itself says nothing and ends nothing.
    #[test]
    fn start_conversation_start_0x007452a0_adds_the_talk_unstarted_on_the_commands_data() {
        let (mut w, c, t) = talker(Vec3::new(0.0, 1.0, 0.0), 1.0, Vec3::new(0.0, -1.0, 0.0));
        let mut host = Bare::default();
        step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
        assert_eq!(talk_step(&w, c), Some((t, true)));
        assert!(!w.finished(c));
        assert!(ends(&mut w, c).is_empty(), "nothing said or ended by the start");
        // Flag 0 clear: the talk's first step is the one that waits.
        let mut started = false;
        assert_eq!(talk_waits(&w, t, &mut started), Ok(true));
        assert!(started);
    }

    /// A conversation begun with a target in reach at once (the talk's first step run in the command's first step).
    fn talk_begun() -> (World, u32, u32, Bare) {
        let (mut w, c, t) = talker(Vec3::new(0.0, 1.0, 0.0), 1.0, Vec3::new(0.0, -1.0, 0.0));
        let mut host = Bare::default();
        step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
        assert!(talk_step(&w, c).is_some_and(|(_, waited)| waited), "the talk has begun");
        (w, c, t, host)
    }

    /// The EVENT_TYPE_DIALOGUEs queued, each with the object it goes to.
    fn dialogues(w: &mut World) -> Vec<(u32, EventData)> {
        w.take_due_for_test()
            .into_iter()
            .filter(|(_, e)| e.kind == EVENT_TYPE_DIALOGUE)
            .collect()
    }

    /// `CSSubActionHandler::Talk` (0x007A3700): a target gone (`GetObjectById` null, `JZ 0x007a37f8` at 0x007A3741) or dead
    /// (`ForScript_IsDead` 0x00695300, `JNZ 0x007a37f8` at 0x007A3750) fails the talk (-1) at either step, and nothing is said.
    #[test]
    fn talk_0x007a3700_fails_for_a_target_gone_or_dead() {
        let (mut w, _, t) = talker(Vec3::new(0.0, 1.0, 0.0), 1.0, Vec3::new(0.0, -1.0, 0.0));
        assert_eq!(talk_waits(&w, 9999, &mut false), Err(FAILED), "gone");
        w.get_mut(t).unwrap().state.insert("health", 0);
        assert_eq!(talk_waits(&w, t, &mut false), Err(FAILED), "dead at the first step");
        // Dead by the second step: the failure ends the command in that step (`StepCommands` 0x0073D320's
        // `ClearCurrentCommand(result)`), its COMMAND_COMPLETE sent at once, and nothing is said.
        let (mut w, c, t, mut host) = talk_begun();
        w.get_mut(t).unwrap().state.insert("health", 0);
        step_on(&mut w, &mut host, c, 0.1, &mut open_ground());
        assert!(w.get(c).unwrap().current.is_none(), "ended in its step");
        let due = w.take_due_for_test();
        assert!(
            !due.iter().any(|(_, e)| e.kind == EVENT_TYPE_DIALOGUE),
            "nothing is said"
        );
        assert!(due.iter().any(|(_, e)| {
            e.kind == crate::game::commands::COMMAND_COMPLETE
                && e.ints.get(..2) == Some(&[crate::game::commands::START_CONVERSATION, FAILED][..])
        }));
    }

    /// `CSSubActionHandler::Talk` (0x007A3700): the first run sets flag 0 (`SetFlag(0,1)` at 0x007A3769) and answers 0: in
    /// that step nothing is said and the command goes on.
    #[test]
    fn talk_0x007a3700_waits_one_step_before_it_speaks() {
        let (mut w, c, _, _) = talk_begun();
        assert!(dialogues(&mut w).is_empty());
        assert!(!w.finished(c));
        let (w, _, t) = talker(Vec3::ZERO, 1.0, Vec3::Y);
        let mut started = false;
        assert_eq!(talk_waits(&w, t, &mut started), Ok(true), "the first run waits");
        assert_eq!(talk_waits(&w, t, &mut started), Ok(false), "the next speaks");
    }

    /// `CSSubActionHandler::Talk` (0x007A3700): the next run sends EVENT_TYPE_DIALOGUE (0x12, 0x007A37C0) at once to the
    /// target (`RunEventScript` on it, 0x007A37DA), its creator the speaker (0x007A37D4), and answers 1: the command ends
    /// with success.
    #[test]
    fn talk_0x007a3700_speaks_to_the_target_and_is_done() {
        let (mut w, c, t, mut host) = talk_begun();
        step_on(&mut w, &mut host, c, 0.1, &mut open_ground());
        let said = dialogues(&mut w);
        assert_eq!(said.len(), 1);
        let (to, e) = &said[0];
        assert_eq!((*to, e.target, e.creator), (t, t, c));
        assert!(w.finished(c));
        w.advance_step();
        assert_eq!(
            ends(&mut w, c),
            [(crate::game::commands::START_CONVERSATION, SUCCESSFUL)]
        );
    }

    /// `CSSubActionHandler::Talk` (0x007A3700): the event is built on a copy of the command's data (`CScriptEvent` 0x0069BB30
    /// over `CDataArrays_copy` 0x00A5B4A0): object 0 the target, string 0 the dialog, and the ints and floats the command
    /// came with.
    #[test]
    fn talk_0x007a3700_the_event_carries_the_commands_data() {
        let (mut w, c, t) = talker(Vec3::new(0.0, 1.0, 0.0), 1.0, Vec3::new(0.0, -1.0, 0.0));
        let o = w.get_mut(c).unwrap();
        let command = o.current.as_mut().or(o.commands.front_mut()).unwrap();
        command.ints = vec![7, 8];
        command.floats = vec![1.5];
        let mut host = Bare::default();
        step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
        assert!(dialogues(&mut w).is_empty(), "the first step waits");
        step_on(&mut w, &mut host, c, 0.1, &mut open_ground());
        let said = dialogues(&mut w);
        let e = &said[0].1;
        assert_eq!(e.objects, [t]);
        assert_eq!(e.strings, ["d"]);
        assert_eq!(e.ints, [7, 8]);
        assert_eq!(e.floats, [1.5]);
    }

    /// `CSSubActionHandler::Talk` (0x007A3700): the event's resources are none (+0x48 left null by 0x0069BB83, which
    /// `CScriptEvent::GetResource` 0x0069C0F0 reads): the dialog is its string 0, not its resource 0.
    #[test]
    fn talk_0x007a3700_the_event_has_no_resources() {
        let (mut w, c, _, mut host) = talk_begun();
        step_on(&mut w, &mut host, c, 0.1, &mut open_ground());
        let said = dialogues(&mut w);
        assert!(said[0].1.resources.is_empty());
    }

    /// The talk's second step speaks only for the command it began (sub-action 12 goes with its command): a talk the scripts
    /// cleared between its steps says nothing.
    #[test]
    fn talk_0x007a3700_a_cleared_talk_says_nothing() {
        let (mut w, c, _, mut host) = talk_begun();
        assert!(w.clear_current_command(c, true, false));
        step_on(&mut w, &mut host, c, 0.1, &mut open_ground());
        assert!(dialogues(&mut w).is_empty());
    }

    /// 0x007453EC..0x007454A5: the spot is the target's place plus its orientation (+0x130..+0x138, the whole 3-D vector)
    /// normalised (`Vector3::Normalized` 0x00451A30), times radius + the speaker's PersonalSpace (slot 0x9C). A tilted
    /// orientation tilts the spot, and one too short to have a direction points along +x.
    #[test]
    fn start_conversation_start_0x007452a0_puts_the_spot_along_the_targets_orientation() {
        let far = Vec3::new(30.0, 30.0, 0.0);
        let spot = |facing: Vec3| match talk_approach(1.0, 0.5, Vec3::ZERO, facing, far) {
            TalkApproach::ToSpot { spot, .. } => spot,
            other => panic!("{other:?}"),
        };
        let near = |a: Vec3, b: Vec3| (a - b).length() < 1e-5;
        assert!(near(spot(Vec3::new(0.0, 2.0, 0.0)), Vec3::new(0.0, 1.5, 0.0)));
        assert!(near(spot(Vec3::new(0.0, 3.0, 4.0)), Vec3::new(0.0, 0.9, 1.2)));
        assert!(near(spot(Vec3::ZERO), Vec3::new(1.5, 0.0, 0.0)));

        // Through the start: the speaker's PerSpace 0.6 and a radius of 1.0 put the spot 1.6 out.
        let out = 1.0 + crate::game::combat::attack::reach::APPEARANCE_RADIUS;
        for (orientation, expected) in [
            (Vec3::new(0.0, -3.0, 0.0), Vec2::new(0.0, 3.0 - out)),
            (Vec3::new(0.0, -3.0, 4.0), Vec2::new(0.0, 3.0 - 0.6 * out)),
            (Vec3::ZERO, Vec2::new(out, 3.0)),
        ] {
            let (mut w, c, _) = talker(Vec3::new(0.0, 3.0, 0.0), 1.0, orientation);
            let mut host = Bare::default();
            step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
            let goal = talk_goal(&w, c).expect("a walk to the spot");
            assert!(goal.distance(expected) < 1e-5, "{orientation:?}: {goal:?}");
        }
    }

    /// 0x00745512..0x007455A9: with a radius the speaker walks only from strictly farther from the target than the spot
    /// (squared, in 3-D): sub-action 14 to the spot with float 0 the speaker's PerSpace, then sub-action 40 turned to the
    /// target's place.
    #[test]
    fn start_conversation_start_0x007452a0_walks_to_the_spot_from_farther_and_turns_to_the_target() {
        match talk_approach(1.0, 0.5, Vec3::ZERO, Vec3::Y, Vec3::new(0.0, 0.0, 1.6)) {
            TalkApproach::ToSpot { range, face, .. } => assert_eq!((range, face), (0.5, Vec3::ZERO)),
            other => panic!("{other:?}"),
        }
        let at = Vec3::new(0.0, 3.0, 0.0);
        let (mut w, c, _) = talker(at, 1.0, Vec3::new(0.0, -1.0, 0.0));
        let mut host = Bare::default();
        step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
        assert_eq!(turn_point(&w, c), Some(at));
        assert!(follow_walk(&w, c).is_none(), "a walk to a place, not a follow");
        assert!(
            talk_step(&w, c).is_some_and(|(_, waited)| !waited),
            "the talk waits for the walk and the turn"
        );
        let range = searching(&w, c).map(|s| s.range);
        assert!(
            range.is_none_or(|r| r == (crate::game::combat::attack::reach::APPEARANCE_RADIUS, 0.0)),
            "{range:?}"
        );
    }

    /// 0x00745516 (`test ah, 5; jp 0x007455ae`): a speaker no farther from the target than the spot, the same distance
    /// included, neither walks nor turns: the talk (sub-action 12 on a copy of the command's data, 0x007455AE..0x00745601)
    /// is begun where it stands, toward the target with the command's dialog.
    #[test]
    fn start_conversation_start_0x007452a0_talks_in_place_from_no_farther_than_the_spot() {
        assert_eq!(
            talk_approach(
                1.0,
                0.5,
                Vec3::new(0.0, 1.5, 0.0),
                Vec3::new(0.0, -1.0, 0.0),
                Vec3::ZERO
            ),
            TalkApproach::Here
        );
        let (mut w, c, t) = talker(Vec3::new(0.0, 1.0, 0.0), 1.0, Vec3::new(0.0, -1.0, 0.0));
        let mut host = Bare::default();
        step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
        assert!(turn_point(&w, c).is_none() && front_walk(&w, c).is_none());
        assert_eq!(talk_step(&w, c), Some((t, true)));
        assert!(!w.finished(c), "the talk is under way");
    }

    /// 0x0074534A `SetFlag(1, 1)` on the data both approach walks take (sub-actions 15 and 14): a conversation's walk runs.
    #[test]
    fn start_conversation_start_0x007452a0_sets_the_run_flag_of_its_walks() {
        assert!(crate::game::performing::run_flag(&talk_to(1)));
    }

    /// 0x00745606 `MOV EAX, 1`: the start answers 1 on each of its paths, the command going on as its sub-actions say.
    #[test]
    fn start_conversation_start_0x007452a0_answers_one_on_every_path() {
        for (at, radius, orientation) in [
            (Vec3::new(4.0, 0.0, 0.0), 0.0, Vec3::Y),
            (Vec3::new(0.0, 3.0, 0.0), 1.0, Vec3::new(0.0, -1.0, 0.0)),
            (Vec3::new(0.0, 1.0, 0.0), 1.0, Vec3::new(0.0, -1.0, 0.0)),
        ] {
            let (mut w, c, _) = talker(at, radius, orientation);
            let outcome = step_on(&mut w, &mut Bare::default(), c, 0.0, &mut open_ground());
            assert_eq!(outcome, Outcome::Done, "{at:?}");
            assert!(ends(&mut w, c).is_empty(), "{at:?}: not ended by its start");
        }
    }

    /// `GetInteractionRadius` (0x006953D0) returns +0x3CC as it is: the constructor's 0 for a new object, so
    /// StartConversationStart's radius test (0x00745368) follows the target to max(3, PerSpace + 1).
    #[test]
    fn get_interaction_radius_0x006953d0_is_0_for_a_new_object_so_a_talk_follows() {
        let (w, door, _) = door_and_user();
        let o = w.get(door).unwrap();
        assert_eq!(o.interaction_radius, 0.0);
        assert_eq!(
            talk_approach(
                o.interaction_radius,
                0.5,
                o.position,
                Vec3::new(0.0, 1.0, 0.0),
                Vec3::new(9.0, 0.0, 0.0)
            ),
            TalkApproach::Follow {
                reach: TALK_REACH.max(1.5)
            }
        );
    }

    /// `GetInteractionRadius` (0x006953D0) returns the radius the object holds, unchanged: the talk's spot is that radius
    /// plus PerSpace out along the target's facing (0x00745357).
    #[test]
    fn get_interaction_radius_0x006953d0_returns_the_set_radius_for_the_talk_spot() {
        let (mut w, door, _) = door_and_user();
        w.get_mut(door).unwrap().interaction_radius = 2.0;
        let o = w.get(door).unwrap();
        assert_eq!(o.interaction_radius, 2.0);
        match talk_approach(
            o.interaction_radius,
            0.5,
            o.position,
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(0.0, 20.0, 0.0),
        ) {
            TalkApproach::ToSpot { spot, range, face } => {
                assert!((spot - Vec3::new(0.0, 3.5, 0.0)).length() < 1e-6, "{spot:?}");
                assert_eq!((range, face), (0.5, o.position));
            }
            other => panic!("{other:?}"),
        }
    }

    fn sub(kind: u32, elapsed_ms: i32, length_ms: i32) -> Subaction {
        Subaction {
            kind,
            elapsed_ms,
            length_ms,
            ..Subaction::default()
        }
    }

    fn flagged(s: Subaction) -> Subaction {
        Subaction { flags: vec![true], ..s }
    }

    fn of(kind: i32) -> CommandData {
        CommandData {
            kind,
            ..CommandData::default()
        }
    }

    /// What the save layout makes of an animation command's data: the app's `saved_from_command`, here as the test needs it
    /// (ints 5, 1, 0, 1: animation 5, one loop, not play-next).
    fn saved(command: &CommandData) -> DataArrays {
        let int = |i: usize| command.ints.get(i).copied().unwrap_or(0);
        DataArrays {
            ints: vec![
                int(0),
                0,
                int(1),
                0,
                0,
                0,
                0,
                if command.ints.len() > 3 && int(3) == 0 { 2 } else { 0 },
            ],
            flags: vec![0, 0, 0, 0, i32::from(int(2) != 0)],
            ..DataArrays::default()
        }
    }

    /// `Commands::MoveToLocationStart` (0x00745630) puts a wait of the command's delay first (sub-action 36, its int 0 the
    /// command's), then the walk (14) and the turn (42): a group move's member with 300 ms waits 300 ms of its steps before
    /// it sets off; one with none has a wait of nothing, done at its first run.
    #[test]
    fn a_group_moves_member_waits_out_its_delay_before_its_walk() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let moving = |delay: i32| {
            let mut c = of(crate::game::commands::MOVE_TO_LOCATION);
            c.ints = vec![0; crate::game::party::follow::MOVE_DELAY + 1];
            c.ints[crate::game::party::follow::MOVE_DELAY] = delay;
            c
        };
        for delay in [300, 0] {
            let list = sub_actions::started(&w, None, c, &moving(delay));
            let kinds: Vec<u32> = list.iter().map(|e| e.action.number()).collect();
            assert_eq!(kinds, [SUBACTION_WAIT, 14, 42], "{delay}");
            assert!(matches!(list[0].action, SubAction::Wait { ms } if ms == delay));
        }
    }

    /// A timed sub-action's time index goes up by the frame's time, never past its length (0x0073CBFE..0x0073CC1A): a wait
    /// of 1 s overdue keeps 1000 ms of 1000, one with 0.25 s left 750 ms.
    #[test]
    fn a_timed_sub_actions_time_never_passes_its_length() {
        let wait = CommandData {
            kind: WAIT,
            floats: vec![1.0],
            ..CommandData::default()
        };
        let subs = live_subactions(&wait, Some(10.0), None, None, 12.0, &saved).expect("a wait is kept");
        assert_eq!((subs[0].elapsed_ms, subs[0].length_ms), (1000, 1000));
        let subs = live_subactions(&wait, Some(10.0), None, None, 9.75, &saved).expect("a wait is kept");
        assert_eq!((subs[0].elapsed_ms, subs[0].length_ms), (750, 1000));
    }

    /// What a save keeps of a wait and an animation under way is what `resume_of` reads back (SubAction::Write 0x00743C70).
    #[test]
    fn a_wait_and_an_animation_under_way_are_kept_for_a_save() {
        let wait = CommandData {
            kind: WAIT,
            floats: vec![2.0],
            ..CommandData::default()
        };
        // 2 s from t = 10 s, now 10.5: 500 ms gone.
        let subs = live_subactions(&wait, Some(12.0), None, None, 10.5, &saved).expect("a wait is kept");
        assert_eq!(
            (subs[0].kind, subs[0].length_ms, subs[0].elapsed_ms),
            (SUBACTION_WAIT, 2000, 500)
        );
        assert_eq!(resume_of(&wait, &subs), Resume::Timed(1.5));
        // A wait with no end set (not yet begun) is none: it begins again.
        assert_eq!(live_subactions(&wait, None, None, None, 1.0, &saved), None);
        let play = CommandData {
            kind: PLAY_ANIMATION,
            ints: vec![5, 1, 0, 1],
            ..CommandData::default()
        };
        // The tail (phase 2) of animation 9, its step began at 11 s and lasts 2 s, now 12.25 s: the record keeps the
        // animation now playing (int 0) and the phase (int 3), flag 0 set and the play-next flag (4) as it was.
        let playing = PlayingAnimation::resumed(&play, 9, 2);
        let subs = live_subactions(&play, Some(13.0), Some((&playing, (11.0, 2.0))), None, 12.25, &saved)
            .expect("an animation is kept");
        assert_eq!(
            (subs[0].kind, subs[0].length_ms, subs[0].elapsed_ms),
            (SUBACTION_ANIMATION, 2000, 1250)
        );
        assert_eq!((subs[0].ints[0], subs[0].ints[3]), (9, 2));
        assert!(subs[0].flags[0]);
        assert_eq!(
            resume_of(&play, &subs),
            Resume::Animation {
                animation: 9,
                phase: 2,
                saved: subs[0].clone()
            }
        );
        assert_eq!(live_subactions(&of(ATTACK), None, None, None, 0.0, &saved), None);
    }

    /// `PlayAnimationStart` (0x00744870) passes GetFlag(7) == 0 as `AddSubAction`'s (0x0073D4D0) byte, stored at +4: a new
    /// animation's record has its core byte set, and the rest of its own fields as `SubAction::SubAction` (0x00742120)
    /// cleared them.
    #[test]
    fn add_sub_action_0x0073d4d0_a_new_animation_has_its_core_byte_set() {
        let play = CommandData {
            kind: PLAY_ANIMATION,
            ints: vec![5, 1, 0, 1],
            ..CommandData::default()
        };
        let playing = PlayingAnimation::resumed(&play, 5, 0);
        let subs = live_subactions(&play, None, Some((&playing, (1.0, 2.0))), None, 1.0, &saved)
            .expect("an animation is kept");
        assert_eq!(subs[0].kind, SUBACTION_ANIMATION);
        assert!(subs[0].flag);
        assert_eq!((subs[0].interruptable, subs[0].last_ms, subs[0].delay_ms), (0, 0, 0));
    }

    /// `Commands::PlayAnimationStart` (0x00744870): the play's sub-action data is a new array given the command's ints 0, 2, 4,
    /// 5 and 7 (0x007448E5 to 0x0074493F), float 3 (0x00744956) and flag 4 (0x0074496A) alone, each set growing its array:
    /// 8 ints (1, 3 and 6 left 0), 4 floats, 5 flags. A field past the command's array is read as 0.
    #[test]
    fn play_animation_start_0x00744870_copies_ints_0_2_4_5_7_float_3_and_flag_4() {
        let record = DataArrays {
            ints: vec![10, 11, 12, 13, 14, 15, 16, 17, 18],
            floats: vec![1.0, 2.0, 3.0, 4.5, 6.0],
            flags: vec![1, 1, 1, 1, 1, 1, 1, 1],
            strings: vec!["tree".into()],
            ..DataArrays::default()
        };
        let (ints, floats, flags) = play_animation_start(&record);
        assert_eq!(ints, [10, 0, 12, 0, 14, 15, 0, 17]);
        assert_eq!(floats, [0.0, 0.0, 0.0, 4.5]);
        assert_eq!(flags, [0, 0, 0, 0, 1]);
        let (ints, floats, flags) = play_animation_start(&DataArrays::default());
        assert_eq!(ints, [0; 8]);
        assert_eq!(floats, [0.0; 4]);
        assert_eq!(flags, [0; 5]);
    }

    /// `Commands::PlayAnimationStart` (0x00744870): the sub-action's byte +4 is GetFlag(7) == 0 (`SETZ` at 0x0074497B): set for
    /// a script's PlayAnimation, clear for one with flag 7 (the idle twitch's), and a twitch under way gives way to a soft
    /// clear where a script's play does not.
    #[test]
    fn play_animation_start_0x00744870_core_byte_is_flag_7_clear() {
        let script = CommandData {
            kind: PLAY_ANIMATION,
            ints: vec![5, 0, 0, 1],
            ..CommandData::default()
        };
        let mut twitch = script.clone();
        twitch.set_flag(crate::game::commands::queue::PLAY_INTERRUPTIBLE_FLAG, true);
        let core = |c: &CommandData| {
            let playing = PlayingAnimation::resumed(c, 5, 0);
            live_subactions(c, None, Some((&playing, (0.0, 1.0))), None, 0.5, &|c: &CommandData| {
                c.to_saved().data
            })
            .expect("an animation is kept")[0]
                .flag
        };
        assert!(core(&script));
        assert!(!core(&twitch));
        for (command, gives_way) in [(script, false), (twitch, true)] {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            w.add_command(c, command);
            assert!(w.start_next(c, None).is_some());
            w.clear_current_command(c, false, false);
            assert_eq!(w.get(c).unwrap().current.is_none(), gives_way);
        }
    }

    /// A PlayAnimation command with the tree `name` (string 0) and the tree `kind` (the exe's int 1).
    /// The animation row [`tree_play`] plays, and the seconds of a body's clip for it ([`tree_player`]).
    const TREE_PLAY_ROW: i32 = 5;
    const TREE_PLAY_SECONDS: f32 = 1.0;
    /// The animation table naming [`TREE_PLAY_ROW`], so that its play is a valid one (`GdaTables::HasAnimName` 0x005CAAF0).
    const TREE_PLAY_ROWS: crate::test_support::Tables = crate::test_support::Tables {
        strings: &[(
            crate::game::commands::animation::TABLE_ANIMATIONS,
            "AnimName",
            TREE_PLAY_ROW,
            "clip",
        )],
        ..crate::test_support::Tables::NONE
    };

    /// A body with a clip for [`TREE_PLAY_ROW`].
    fn tree_player() -> Bare {
        let mut body = Bare::default();
        body.clips.insert(TREE_PLAY_ROW, TREE_PLAY_SECONDS);
        body
    }

    fn tree_play(name: &str, kind: i32) -> CommandData {
        CommandData {
            kind: PLAY_ANIMATION,
            ints: crate::game::commands::animation::command_ints(TREE_PLAY_ROW, kind),
            strings: vec![name.into()],
            ..CommandData::default()
        }
    }

    /// `Commands::PlayAnimationStart` (0x00744870): with a tree name, kinds 0 and 1 add sub-action 5 at the front (`PUSH 1` at
    /// 0x00744A2F), carried out as the command starts; kind 2 at the back (`PUSH 0` at 0x00744A17), when the animation is done.
    #[test]
    fn play_animation_start_0x00744870_puts_the_tree_first_for_kinds_0_and_1_and_last_for_2() {
        use crate::animation::trees::{APPLY, APPLY_FIRST, REMOVE};
        use crate::world::properties::TreeOrder;
        for (kind, first) in [(APPLY, true), (APPLY_FIRST, true), (REMOVE, false)] {
            assert_eq!(
                crate::game::performing::animation_tree_order(&tree_play("t", kind)),
                Some((TreeOrder::Apply { kind, name: "t".into() }, first)),
                "kind {kind}"
            );
        }
    }

    /// `Commands::PlayAnimationStart` (0x00744870): an empty tree name (`JZ` at 0x007449C2) or a kind other than 0, 1 or 2
    /// (`JNZ` at 0x00744A11) adds no tree sub-action.
    #[test]
    fn play_animation_start_0x00744870_adds_no_tree_for_an_empty_name_or_another_kind() {
        use crate::animation::trees::{APPLY_FIRST, REMOVE};
        assert_eq!(
            crate::game::performing::animation_tree_order(&tree_play("", APPLY_FIRST)),
            None
        );
        for kind in [-1, REMOVE + 1, 7] {
            assert_eq!(
                crate::game::performing::animation_tree_order(&tree_play("t", kind)),
                None,
                "kind {kind}"
            );
        }
    }

    /// `Commands::PlayAnimationStart` (0x00744870) then `CSSubActionHandler::PlayAnimation` (0x007A4390): a new play's saved
    /// sub-action is the start's copy (8 ints, 4 floats, the play-next flag 4) with the handler's writes over it, int 0 the
    /// animation playing, int 3 the phase and flag 0 set. The command's tree kind (its int 1) is not in it.
    #[test]
    fn play_animation_start_0x00744870_a_new_plays_saved_data_is_the_starts_copy() {
        use crate::animation::trees::REMOVE;
        let mut play = tree_play("t", REMOVE);
        play.ints[2] = 1;
        let playing = PlayingAnimation::resumed(&play, 9, 2);
        let subs = live_subactions(
            &play,
            None,
            Some((&playing, (0.0, 1.0))),
            None,
            0.5,
            &|c: &CommandData| c.to_saved().data,
        )
        .expect("an animation is kept");
        let s = &subs[0];
        assert_eq!(s.ints.len(), 8);
        assert_eq!((s.ints[0], s.ints[1], s.ints[3]), (9, 0, 2));
        assert_eq!(s.floats, [0.0; 4]);
        assert_eq!(s.flags, [true, false, false, false, true]);
        assert!(s.strings.is_empty());
    }

    /// `Commands::PlayAnimationStart` (0x00744870): the command's ints 4, 5 and 7 are copied (0x00744917, 0x0074492B,
    /// 0x0074493F), so the idle twitch's lead (`SetInteger(5, 0x190)` at 0x006AB890, with nLoops -1 and flag 4) and a queued
    /// block's blend of 1 reach the play's sub-action; a script's play has 0 at 4 and 5, and 0 or 2 (no blend-in) at 7.
    #[test]
    fn play_animation_start_0x00744870_copies_the_twitchs_lead_and_a_blocks_blend() {
        use crate::game::commands::animation::{BLOCK_BLEND_FOLLOW_ON, block_ints};
        let data = |c: &CommandData| {
            let playing = PlayingAnimation::resumed(c, c.ints[0], 0);
            let s = live_subactions(c, None, Some((&playing, (0.0, 1.0))), None, 0.5, &|c: &CommandData| {
                c.to_saved().data
            })
            .expect("an animation is kept")
            .remove(0);
            (s.ints, s.flags)
        };
        let twitch = crate::animation::idle_twitch::queued_commands(false, 640).remove(0);
        let (ints, flags) = data(&twitch);
        assert_eq!(ints, [640, 0, -1, 0, 0, 400, 0, 0]);
        assert_eq!(flags, [true, false, false, false, true]);
        let block = CommandData {
            kind: PLAY_ANIMATION,
            ints: block_ints(181, 1, BLOCK_BLEND_FOLLOW_ON),
            ..CommandData::default()
        };
        assert_eq!(data(&block).0, [181, 0, 0, 0, 0, 0, 0, BLOCK_BLEND_FOLLOW_ON]);
        let script = |blend_in: i32| CommandData {
            kind: PLAY_ANIMATION,
            ints: vec![5, 3, 0, blend_in],
            ..CommandData::default()
        };
        assert_eq!(data(&script(1)).0, [5, 0, 3, 0, 0, 0, 0, 0]);
        assert_eq!(data(&script(0)).0, [5, 0, 3, 0, 0, 0, 0, 2]);
    }

    /// A resumed animation is saved again as it was read but for the time that has passed: its Length stays, its TimeIndex
    /// goes on from the record's, and the other fields stand (the file kept CoreSubaction 1 and LastTimeIndex 0).
    #[test]
    fn a_resumed_animation_is_kept_whole_for_the_next_save() {
        let play = CommandData {
            kind: PLAY_ANIMATION,
            ints: vec![5, 1, 0, 1],
            ..CommandData::default()
        };
        let record = Subaction {
            flag: true,
            interruptable: 1,
            last_ms: 0,
            delay_ms: 0,
            ints: vec![9, 0, 0, 1],
            floats: vec![1.0, 0.0, 0.0, 0.5],
            ..flagged(sub(SUBACTION_ANIMATION, 10_888, 13_299))
        };
        let playing = PlayingAnimation::resumed(&play, 9, 1);
        // Resumed at t = 100 s: the step began 10.888 s before, and 2 s later 12 888 ms of 13 299 have gone.
        let kept = live_subactions(
            &play,
            None,
            Some((&playing, (100.0 - 10.888, 13.299))),
            Some(&record),
            102.0,
            &saved,
        )
        .expect("an animation is kept");
        let back = &kept[0];
        assert_eq!((back.length_ms, back.elapsed_ms), (13_299, 12_888));
        assert_eq!((back.flag, back.interruptable, back.last_ms), (true, 1, 0));
        assert_eq!(back.floats, record.floats);
    }

    #[test]
    fn only_a_loops_clip_is_shown_after_a_load() {
        assert!(!resumed_clip_plays(0), "a one-shot is not played again");
        assert!(resumed_clip_plays(1), "the loader plays the saved loop");
        assert!(!resumed_clip_plays(2), "a tail is not played again");
    }

    /// A command put back by a load resumes from its saved sub-actions (DAOLib dev/SAVES.md :92): an empty list ends it
    /// with success (the queue's), a wait and an animation keep their time left, the rest begins again.
    #[test]
    fn a_resumed_command_goes_on_from_its_sub_actions() {
        assert_eq!(
            resume_of(&of(WAIT), &[sub(SUBACTION_WAIT, 400, 1000)]),
            Resume::Timed(0.6)
        );
        assert_eq!(
            resume_of(&of(WAIT), &[sub(SUBACTION_WAIT, 2000, 1000)]),
            Resume::Timed(0.0)
        );
        let untimed = Subaction {
            ints: vec![1500],
            ..sub(SUBACTION_WAIT, 500, 0)
        };
        assert_eq!(
            resume_of(&of(WAIT), &[untimed]),
            Resume::Timed(1.5),
            "the duration from the data where none is kept, none of it spent (the runner counts only a timed one)"
        );
        let record = Subaction {
            ints: vec![7, 0, 0, 1],
            ..flagged(sub(SUBACTION_ANIMATION, 1250, 3000))
        };
        assert_eq!(
            resume_of(&of(PLAY_ANIMATION), std::slice::from_ref(&record)),
            Resume::Animation {
                animation: 7,
                phase: 1,
                saved: record
            }
        );
        assert_eq!(
            resume_of(&of(PLAY_ANIMATION), &[sub(SUBACTION_ANIMATION, 1250, 3000)]),
            Resume::Begin,
            "flag 0 clear: set up from the top"
        );
        assert_eq!(
            resume_of(&of(PLAY_ANIMATION), &[sub(SUBACTION_WAIT, 0, 0)]),
            Resume::Begin
        );
        assert_eq!(resume_of(&of(ATTACK), &[sub(SUBACTION_PENDING, 0, 0)]), Resume::Begin);
    }

    /// A swing or a conjure saved after its first step only counts its time down, with no impact; before it, it runs
    /// normally (DAOLib dev/SAVES.md :98).
    #[test]
    fn a_swing_or_conjure_waits_out_its_time_with_no_impact() {
        assert_eq!(
            resume_of(&of(ATTACK), &[flagged(sub(SUBACTION_SWING, 300, 1000))]),
            Resume::Timed(0.7)
        );
        assert_eq!(
            resume_of(&of(USE_ABILITY), &[flagged(sub(SUBACTION_CONJURE, 2500, 2000))]),
            Resume::Timed(0.0)
        );
        assert_eq!(
            resume_of(&of(ATTACK), &[sub(SUBACTION_SWING, 0, 0)]),
            Resume::Begin,
            "saved before its first step: PENDING and the clip, as new"
        );
        // A one-tick step in front of it is not a swing; the swing behind it decides.
        assert_eq!(
            resume_of(
                &of(ATTACK),
                &[sub(SUBACTION_PENDING, 0, 0), flagged(sub(SUBACTION_SWING, 100, 400))]
            ),
            Resume::Timed(0.3)
        );
        for one_tick in [50, 8, 2, 48] {
            assert_eq!(resume_of(&of(USE_ABILITY), &[sub(one_tick, 0, 0)]), Resume::Begin);
        }
    }

    /// `SubAction::RemainingMs` (0x007A1AE0, 0x007A1AEF): a timed sub-action has its length less its time index left: a
    /// swing of 1000 ms with 400 gone resumes with 600 ms.
    #[test]
    fn remaining_ms_0x007a1ae0_a_timed_step_has_length_less_time_index_left() {
        assert_eq!(
            resume_of(&of(ATTACK), &[flagged(sub(SUBACTION_SWING, 400, 1000))]),
            Resume::Timed(0.6)
        );
        assert_eq!(
            resume_of(&of(USE_ABILITY), &[flagged(sub(SUBACTION_CONJURE, 0, 1500))]),
            Resume::Timed(1.5)
        );
    }

    /// 0x007A1AED `JLE`: a length of 0 is untimed, nothing left whatever its time index.
    #[test]
    fn remaining_ms_0x007a1ae0_an_untimed_step_has_nothing_left() {
        assert_eq!(
            resume_of(&of(ATTACK), &[flagged(sub(SUBACTION_SWING, 0, 0))]),
            Resume::Timed(0.0)
        );
        assert_eq!(
            resume_of(&of(USE_ABILITY), &[flagged(sub(SUBACTION_CONJURE, 700, 0))]),
            Resume::Timed(0.0)
        );
    }

    /// 0x007A1AED `JLE` is signed: a negative length is untimed too, with nothing left, not a negative length less the
    /// time index.
    #[test]
    fn remaining_ms_0x007a1ae0_a_negative_length_is_untimed() {
        assert_eq!(
            resume_of(&of(ATTACK), &[flagged(sub(SUBACTION_SWING, -500, -100))]),
            Resume::Timed(0.0)
        );
    }

    /// 0x007A1AEF `SUB` with no floor: a time index past the length leaves a negative remainder, which the swing's and the
    /// conjure's resume floor at 0 themselves; it never wraps into a long wait.
    #[test]
    fn remaining_ms_0x007a1ae0_a_time_index_past_the_length_leaves_no_time() {
        assert_eq!(
            resume_of(&of(ATTACK), &[flagged(sub(SUBACTION_SWING, 1300, 1000))]),
            Resume::Timed(0.0)
        );
    }

    /// `CurrentActionQueue::Read` (0x00747100) appends each saved step as it was: the walks come back not begun (their flag
    /// 0 is written cleared, `SubAction::Write` 0x00743C70 at 0x00743C9F) and are set up again from where the creature
    /// stands; the turn keeps its flag and turns on from the present facing; the walk through places goes on from the
    /// place it was walking to (its int 5), with the mode its start asked (int 2).
    #[test]
    fn walks_are_set_up_again_turns_go_on_and_points_keep_their_place() {
        let begun = |kind: u32, command: i32| -> Option<bool> {
            let saved = Subaction {
                flags: vec![true],
                ..sub(kind, 700, 0)
            };
            let (list, _) = sub_actions::loaded(&of(command), vec![saved]);
            Some(match &list.first()?.action {
                SubAction::MoveToLocation(step) => step.walk.begun,
                SubAction::ApproachMelee(step) => step.walk.begun,
                SubAction::ApproachRanged(step) => step.walk.begun,
                SubAction::Turn(turning) => turning.begun,
                _ => return None,
            })
        };
        let cases = [
            ("a walk to a place", MOVE_TO_LOCATION, 14, Some(false)),
            ("a walk to a use spot", MOVE_TO_OBJECT, 4, Some(false)),
            ("a walk to an object", MOVE_TO_OBJECT, 15, Some(false)),
            ("a turn", crate::game::commands::TURN, 42, Some(true)),
        ];
        for (name, command, kind, expected) in cases {
            assert_eq!(begun(kind, command), expected, "{name}");
        }
        let mut through = of(MOVE_TO_POINTS);
        through.locations = vec![crate::game::commands::Location::default(); 3];
        let points = Subaction {
            ints: vec![0, 0, 1, 0, 0, 2],
            ..sub(SUBACTION_MOVE_POINTS, 0, 0)
        };
        let (list, _) = sub_actions::loaded(&through, vec![points]);
        let Some(SubAction::MoveToMultiLocations(walk)) = list.first().map(|e| &e.action) else {
            panic!("the walk through places comes back as its step");
        };
        assert_eq!((walk.points.walk.current, walk.points.mode), (2, 1));
    }

    /// A creature at `at` whose orientation vector is `facing`, in a world of its own.
    fn flyer(at: Vec3, facing: Vec3) -> (World, u32) {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), at);
        let o = w.get_mut(c).unwrap();
        o.position = at;
        o.orientation = facing;
        (w, c)
    }

    /// A place at `position` with the bearing `facing` (degrees).
    fn place(position: Vec3, facing: f32) -> crate::game::commands::Location {
        crate::game::commands::Location {
            position,
            facing,
            orientation: None,
            ..crate::game::commands::Location::default()
        }
    }

    /// `fly_at` with the walk test answered by `walks`, every turn clip had and no clip events.
    fn fly_with(
        w: &World,
        c: u32,
        to: &crate::game::commands::Location,
        skip_walk_test: bool,
        personal_space: f32,
        walks: bool,
    ) -> Fly {
        fly_at(
            w,
            c,
            to,
            skip_walk_test,
            personal_space,
            &|_, _| walks,
            &|_| true,
            &|_| None,
        )
    }

    fn clip_and_facing(f: Fly) -> (i32, f32) {
        match f {
            Fly::Play { clip, facing, .. } => (clip, facing),
            other => panic!("a flight plays, not {other:?}"),
        }
    }

    /// 0x007A2BA3: an owner whose creature cast is null answers -1 (0x007A3075), as does an id with no object.
    #[test]
    fn fly_answers_minus_one_for_an_owner_not_a_creature() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        let to = place(Vec3::new(5.0, 0.0, 0.0), 0.0);
        assert_eq!(fly_with(&w, p, &to, true, 1.0, true), Fly::Failed(FLY_NOT_A_CREATURE));
        assert_eq!(
            fly_with(&w, 999_999, &to, true, 1.0, true),
            Fly::Failed(FLY_NOT_A_CREATURE)
        );
    }

    /// The distance is on the ground (z multiplied out as 0 * 0 at 0x007A2C1A): a creature 5 m above the point, facing its
    /// bearing, is there; one at (3, 4) and 100 m up is 5 m off, within a personal space of 6 and beyond one of 4.
    #[test]
    fn fly_measures_the_distance_on_the_ground() {
        let (w, c) = flyer(Vec3::new(0.0, 0.0, 5.0), Vec3::new(0.0, 1.0, 0.0));
        assert_eq!(fly_with(&w, c, &place(Vec3::ZERO, 0.0), true, 1.0, true), Fly::Done);
        let (w, c) = flyer(Vec3::new(3.0, 4.0, 100.0), Vec3::new(0.0, 1.0, 0.0));
        let to = place(Vec3::ZERO, 0.0);
        assert_eq!(clip_and_facing(fly_with(&w, c, &to, true, 4.0, true)).0, FLY_TURN_CLIP);
        assert_eq!(
            clip_and_facing(fly_with(&w, c, &to, true, 6.0, true)).0,
            0x172,
            "5 m is within 6"
        );
    }

    /// At the point and facing the bearing: done, 1, before any test (0x007A2C96 to 0x007A2CC7): a refused straight walk with
    /// flag 0 clear does not fail it.
    #[test]
    fn fly_is_done_at_the_point_facing_the_bearing_before_the_walk_test() {
        let (w, c) = flyer(Vec3::new(2.0, 3.0, 0.0), Vec3::new(0.0, 1.0, 0.0));
        assert_eq!(
            fly_with(&w, c, &place(Vec3::new(2.0, 3.0, 0.0), 0.0), false, 1.0, false),
            Fly::Done
        );
    }

    /// At the point but turned away from the bearing (the angle not under 1e-6): not done, the turn in place plays.
    #[test]
    fn fly_at_the_point_turned_away_turns() {
        let (w, c) = flyer(Vec3::ZERO, Vec3::new(-1.0, 0.0, 0.0));
        let (clip, facing) = clip_and_facing(fly_with(&w, c, &place(Vec3::ZERO, 0.0), true, 1.0, true));
        assert_eq!((clip, facing), (0x120, 90.0));
    }

    /// Past s_flyMaxDistance (30 m, 0x00C0F6AC) on the ground: -4. Exactly 30 m is flown, with the flight's clip.
    #[test]
    fn fly_fails_past_its_range_and_flies_at_it() {
        let (w, c) = flyer(Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0));
        assert_eq!(
            fly_with(&w, c, &place(Vec3::new(0.0, 31.0, 0.0), 0.0), true, 1.0, true),
            Fly::Failed(-4)
        );
        assert_eq!(
            fly(FLY_MAX_DISTANCE + 0.5, 0.0, 0.0, 1.0, false, false, &|_| true, &|_| {
                None
            }),
            Fly::Failed(-4)
        );
        let at_range = fly_with(
            &w,
            c,
            &place(Vec3::new(FLY_MAX_DISTANCE, 0.0, 0.0), 0.0),
            true,
            1.0,
            true,
        );
        assert_eq!(clip_and_facing(at_range), (FLY_CLIP, 0.0));
    }

    /// With the data's flag 0 clear (0x007A2D19), no straight walk from the creature to the point fails with -4; the test is
    /// asked from the creature's position to the point. With flag 0 set it is not asked.
    #[test]
    fn fly_asks_the_straight_walk_only_with_flag_0_clear() {
        let (w, c) = flyer(Vec3::new(1.0, 2.0, 3.0), Vec3::new(0.0, 1.0, 0.0));
        let to = place(Vec3::new(1.0, 12.0, 0.0), 0.0);
        let asked = std::cell::RefCell::new(Vec::new());
        let refuse = |a: Vec3, b: Vec3| {
            asked.borrow_mut().push((a, b));
            false
        };
        let failed = fly_at(&w, c, &to, false, 1.0, &refuse, &|_| true, &|_| None);
        assert_eq!(failed, Fly::Failed(-4));
        assert_eq!(
            asked.borrow().as_slice(),
            [(Vec3::new(1.0, 2.0, 3.0), Vec3::new(1.0, 12.0, 0.0))]
        );
        asked.borrow_mut().clear();
        let flown = fly_at(&w, c, &to, true, 1.0, &refuse, &|_| true, &|_| None);
        assert_eq!(clip_and_facing(flown), (FLY_TURN_CLIP, 0.0));
        assert!(asked.borrow().is_empty(), "flag 0 set: no walk test");
        assert_eq!(clip_and_facing(fly_with(&w, c, &to, false, 1.0, true)).0, FLY_TURN_CLIP);
    }

    /// `CSSubActionHandler::Fly` (0x007A2B60) asks `World::CanWalkStraight` (0x00A46710, flags 1 and 1): with no walk grid
    /// for the creature's area it answers false (`JZ` 0x00A46728), so a flight with flag 0 clear fails with -4 (`JZ`
    /// 0x007A2D8B). With flag 0 set the test is not asked (`JNZ` 0x007A2D20) and the flight plays.
    #[test]
    fn can_walk_straight_0x00a46710_a_flight_with_no_grid_fails() {
        let (w, c) = flyer(Vec3::new(1.0, 2.0, 0.0), Vec3::new(0.0, 1.0, 0.0));
        let to = place(Vec3::new(1.0, 12.0, 0.0), 0.0);
        let mover = crate::ai::pathfinding::Mover {
            size: 0.5,
            class: 0,
            budget: None,
        };
        let walks =
            |a: Vec3, b: Vec3| crate::ai::pathfinding::grid::WalkGrid::can_walk_straight(None, a, b, mover, true, true);
        assert_eq!(
            fly_at(&w, c, &to, false, 1.0, &walks, &|_| true, &|_| None),
            Fly::Failed(-4)
        );
        let flown = fly_at(&w, c, &to, true, 1.0, &walks, &|_| true, &|_| None);
        assert_eq!(clip_and_facing(flown), (FLY_TURN_CLIP, 0.0));
    }

    /// `World::CanWalkStraight` (0x00A46710) finds its grid by the from location's area (+0x20 at 0x00A46717), which Fly
    /// (0x007A2B60) fills with the creature's own (+0x254 at 0x007A2D29, stored at 0x007A2D51), not the command location's.
    /// A flight to a location naming another area is tested on the creature's area's grid all the same: it plays over a
    /// clear line and fails with -4 over a wall.
    #[test]
    fn can_walk_straight_0x00a46710_a_flight_is_tested_on_its_creatures_areas_grid() {
        use crate::ai::pathfinding::Mover;
        use crate::ai::pathfinding::grid::WalkGrid;
        let mut grid = WalkGrid::test_grid(vec![0u8; 100], 10);
        let (from, goal) = (grid.centre(4, 1), grid.centre(4, 8));
        let (mut w, c) = flyer(from, Vec3::new(0.0, 1.0, 0.0));
        let elsewhere = w.add(ObjectType::Area, "elsewhere", "elsewhere", w.module(), Vec3::ZERO);
        assert_ne!(w.get(c).unwrap().area, elsewhere);
        let to = crate::game::commands::Location {
            area: elsewhere,
            ..place(goal, 0.0)
        };
        let mover = Mover {
            size: 0.5,
            class: 0,
            budget: None,
        };
        let fly_on = |grid: &WalkGrid| {
            let walks = |a: Vec3, b: Vec3| WalkGrid::can_walk_straight(Some(grid), a, b, mover, true, true);
            fly_at(&w, c, &to, false, 1.0, &walks, &|_| true, &|_| None)
        };
        assert_eq!(clip_and_facing(fly_on(&grid)).0, FLY_TURN_CLIP);
        grid.set_kind(4, 4, 7);
        assert_eq!(fly_on(&grid), Fly::Failed(-4));
    }

    /// At s_flyTurnMaxDistance (15 m, 0x00C0F6A8) or further the clip is the flight's (252), whatever the angle and the
    /// personal space, and the facing the bearing.
    #[test]
    fn fly_from_15_m_plays_the_flight() {
        let any = |_: i32| true;
        let none = |_: i32| None;
        for distance in [FLY_TURN_MAX_DISTANCE, 20.0] {
            let f = fly(distance, 100.0, 10.0, 50.0, false, false, &any, &none);
            assert_eq!(clip_and_facing(f), (FLY_CLIP, 10.0), "at {distance} m");
        }
    }

    /// Under 15 m but not under the personal space (slot 0x9C, 0x007A2DC2): the turn in place (251), the bearing unturned.
    #[test]
    fn fly_beyond_the_personal_space_plays_the_plain_turn() {
        let any = |_: i32| true;
        let none = |_: i32| None;
        for distance in [2.0, 10.0] {
            let f = fly(distance, 100.0, 10.0, 2.0, false, false, &any, &none);
            assert_eq!(clip_and_facing(f), (FLY_TURN_CLIP, 10.0), "at {distance} m");
        }
    }

    /// Within the personal space the turn is by the angle (s_flySmallTurnMaxDegrees 45, s_flyMediumTurnMaxDegrees 120): the
    /// edges as the compares at 0x007A2DD1 to 0x007A2F34 take them, 0 with the negatives, 45 and 120 with the middle band.
    #[test]
    fn fly_turns_by_the_angle_band() {
        let any = |_: i32| true;
        let none = |_: i32| None;
        let small = FLY_SMALL_TURN_DEGREES;
        let medium = FLY_MEDIUM_TURN_DEGREES;
        for (angle, clip, turn) in [
            (10.0, 0x171, 30.0),
            (small, 0x120, 90.0),
            (medium, 0x120, 90.0),
            (medium + 1.0, 0x16F, 180.0),
            (0.0, 0x172, -30.0),
            (-10.0, 0x172, -30.0),
            (-small, 0x121, -90.0),
            (-medium, 0x121, -90.0),
            (-medium - 1.0, 0x170, -180.0),
        ] {
            let f = fly(0.5, angle, 10.0, 1.0, false, false, &any, &none);
            assert_eq!(clip_and_facing(f), (clip, 10.0 + turn), "at {angle} degrees");
        }
    }

    /// A turn clip the creature lacks (`HasAnimation` 0x00694E70) leaves the plain turn and the bearing; the clip asked is the band's.
    #[test]
    fn fly_without_the_turn_clip_plays_the_plain_turn() {
        let asked = std::cell::Cell::new(0);
        let lacks = |c: i32| {
            asked.set(c);
            false
        };
        let f = fly(0.5, 130.0, 10.0, 1.0, false, false, &lacks, &|_| None);
        assert_eq!(clip_and_facing(f), (FLY_TURN_CLIP, 10.0));
        assert_eq!(asked.get(), 0x16F);
    }

    /// The angle is the creature's orientation against the bearing's flat direction, counter-clockwise positive: facing 90
    /// degrees left of the bearing turns by the positive clip, right of it by the negative.
    #[test]
    fn fly_reads_the_angle_counter_clockwise_from_the_bearing() {
        let to = place(Vec3::ZERO, 0.0);
        let (w, c) = flyer(Vec3::ZERO, Vec3::new(-1.0, 0.0, 0.0));
        assert_eq!(clip_and_facing(fly_with(&w, c, &to, true, 1.0, true)), (0x120, 90.0));
        let (w, c) = flyer(Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(clip_and_facing(fly_with(&w, c, &to, true, 1.0, true)), (0x121, -90.0));
        // The bearing is the place's: facing 90 (toward -x), a creature facing +y is 90 degrees right of it.
        let (w, c) = flyer(Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0));
        let (clip, _) = clip_and_facing(fly_with(&w, c, &place(Vec3::ZERO, 90.0), true, 1.0, true));
        assert_eq!(clip, 0x121);
    }

    /// The controller collision goes off where the clip has no node or no event 35 (0x007A2F72 to 0x007A2F86), and stays with one.
    #[test]
    fn fly_switches_collision_off_without_event_35() {
        let any = |_: i32| true;
        let no_collision = |events: Option<FlyClip>| match fly(20.0, 0.0, 0.0, 1.0, false, false, &any, &|_| events) {
            Fly::Play { no_collision, .. } => no_collision,
            other => panic!("a flight plays, not {other:?}"),
        };
        let clip = |collision_ms| FlyClip {
            collision_ms,
            impact_ms: -1,
            length_ms: 1000,
        };
        assert!(no_collision(None));
        assert!(no_collision(Some(clip(-1))));
        assert!(!no_collision(Some(clip(100))));
    }

    /// The impact fraction is event 36's time over the clip's length where the event is there and the length above 0
    /// (0x007A2FB0 to 0x007A2FC5), else s_flyDefaultEventFraction (0.7, 0x00C0F6B0).
    #[test]
    fn fly_takes_the_impact_fraction_from_event_36() {
        let any = |_: i32| true;
        let fraction = |events: Option<FlyClip>| match fly(20.0, 0.0, 0.0, 1.0, false, false, &any, &|_| events) {
            Fly::Play { fraction, .. } => fraction,
            other => panic!("a flight plays, not {other:?}"),
        };
        let clip = |impact_ms, length_ms| FlyClip {
            collision_ms: 0,
            impact_ms,
            length_ms,
        };
        assert_eq!(fraction(Some(clip(300, 1000))), 0.3);
        assert_eq!(fraction(Some(clip(-1, 1000))), FLY_DEFAULT_EVENT_FRACTION);
        assert_eq!(fraction(Some(clip(300, 0))), FLY_DEFAULT_EVENT_FRACTION);
        assert_eq!(fraction(None), FLY_DEFAULT_EVENT_FRACTION);
    }

    /// A flight that plays answers with its sub-action 37's data: the clip, the facing and the fraction, the clip's events
    /// read for the clip chosen.
    #[test]
    fn fly_plays_the_chosen_clip_with_its_facing_and_fraction() {
        let asked = std::cell::Cell::new(0);
        let events = |c: i32| {
            asked.set(c);
            Some(FlyClip {
                collision_ms: 10,
                impact_ms: 250,
                length_ms: 1000,
            })
        };
        let f = fly(0.5, 10.0, 20.0, 1.0, false, false, &|_| true, &events);
        assert_eq!(
            f,
            Fly::Play {
                clip: 0x171,
                facing: 50.0,
                fraction: 0.25,
                no_collision: false,
            }
        );
        assert_eq!(asked.get(), 0x171);
    }

    /// A wait of `seconds` as CommandWait (0x0066FDB0) makes it.
    fn wait_of(seconds: f32) -> CommandData {
        CommandData {
            kind: WAIT,
            floats: vec![seconds],
            ..CommandData::default()
        }
    }

    /// `Commands::WaitStart` (0x00742950) answers 1 (0x007429BE): the wait started is the command under way, not ended at
    /// its start, and it ends its seconds on from when it began.
    #[test]
    fn wait_start_0x00742950_starts_the_wait_under_way() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.add_command(c, wait_of(1.5));
        let started = w.start_next(c, None).cloned().expect("the wait starts");
        assert_eq!(started.kind, WAIT);
        assert_eq!(w.get(c).unwrap().current.as_ref().map(|q| q.kind), Some(WAIT));
        assert!(w.get(c).unwrap().previous.is_none(), "not ended at its start");
        assert_eq!(wait_end(&started, 10.0), Some(11.5));
    }

    /// `Commands::WaitStart` (0x00742950): one sub-action of type 36 (`PUSH 0x24` at 0x007429AD) whose data is a copy of the
    /// command's (0x00A5B4A0): int 0 the wait's whole milliseconds, as a save writes it.
    #[test]
    fn wait_start_0x00742950_adds_one_wait_sub_action_with_the_milliseconds() {
        let subs = live_subactions(&wait_of(2.0), Some(12.0), None, None, 10.0, &saved).expect("a wait is kept");
        assert_eq!(subs.len(), 1);
        assert_eq!((subs[0].kind, subs[0].ints.clone()), (SUBACTION_WAIT, vec![2000]));
    }

    /// `Commands::WaitStart` (0x00742950) passes 0 as `AddSubAction`'s byte (stored at +4 by 0x0073D4FE): a wait under way
    /// gives way to a soft clear (`ClearCurrentCommand` without the hard flag), ending as cleared.
    #[test]
    fn wait_start_0x00742950_makes_the_wait_give_way_to_a_soft_clear() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.add_command(c, wait_of(5.0));
        assert!(w.start_next(c, None).is_some());
        assert!(w.clear_current_command(c, false, false), "a soft clear ends it");
        assert!(w.get(c).unwrap().current.is_none());
        assert_eq!(w.get(c).unwrap().previous.as_ref().map(|q| q.kind), Some(WAIT));
        let subs = live_subactions(&wait_of(5.0), Some(15.0), None, None, 10.0, &saved).expect("a wait is kept");
        assert!(!subs[0].flag, "byte +4 clear");
    }

    /// `Commands::WaitStart` (0x00742950) adds the sub-action untimed (Length 0, `PUSH 0` stored at +0x14 by 0x0073D506), so
    /// the runner (0x007A20C0) takes its length from data int 0: a save in progress keeps the whole wait as Length and the
    /// time gone as TimeIndex, and an untimed one read back has all of its milliseconds left.
    #[test]
    fn wait_start_0x00742950_takes_the_length_from_the_milliseconds() {
        let wait = wait_of(3.0);
        let subs = live_subactions(&wait, Some(13.0), None, None, 11.0, &saved).expect("a wait is kept");
        assert_eq!((subs[0].length_ms, subs[0].elapsed_ms), (3000, 1000));
        let untimed = Subaction {
            kind: SUBACTION_WAIT,
            ints: vec![3000],
            ..Subaction::default()
        };
        assert_eq!(resume_of(&wait, &[untimed]), Resume::Timed(3.0));
    }

    /// `CSSubActionHandler::Wait` (0x007A20C0): a sub-action whose Length is 0 takes its Length from its data int 0 (`CMP
    /// [ESI+0x14],0 / JNZ` at 0x007A20D2, the store at 0x007A20D8): an untimed wait of 2500 ms read back has all of them left.
    #[test]
    fn wait_0x007a20c0_an_untimed_wait_takes_its_length_from_int_0() {
        let untimed = Subaction {
            kind: SUBACTION_WAIT,
            ints: vec![2500],
            ..Subaction::default()
        };
        assert_eq!(resume_of(&wait_of(2.5), &[untimed]), Resume::Timed(2.5));
    }

    /// `CSSubActionHandler::Wait` (0x007A20C0): a Length already set is kept (`JNZ 0x007a20db` past the store), so a wait
    /// saved in progress has its Length less its TimeIndex left (`RemainingMs` 0x007A1AE0), not its int 0.
    #[test]
    fn wait_0x007a20c0_a_length_already_set_is_kept() {
        let timed = Subaction {
            kind: SUBACTION_WAIT,
            length_ms: 2000,
            elapsed_ms: 500,
            ints: vec![3000],
            ..Subaction::default()
        };
        assert_eq!(resume_of(&wait_of(3.0), &[timed]), Resume::Timed(1.5));
    }

    /// `CSSubActionHandler::Wait` (0x007A20C0): while Length - TimeIndex is above 0 the wait answers 0 (`SETLE` at 0x007A20F9
    /// clear) and its command goes on, not finished.
    #[test]
    fn wait_0x007a20c0_goes_on_while_time_is_left() {
        let (mut w, c) = waiting(&[(1.0, false)]);
        let mut host = Bare::default();
        step(&mut w, &mut host, c, 0.0);
        step(&mut w, &mut host, c, 0.5);
        step(&mut w, &mut host, c, 0.95);
        assert!(!w.finished(c));
        assert_eq!(current(&w, c), Some(1.0));
        w.advance_step();
        assert!(ends(&mut w, c).is_empty());
    }

    /// `CSSubActionHandler::Wait` (0x007A20C0): once Length - TimeIndex is 0 or less the wait answers 1, at its time's end,
    /// and the command then ends with success.
    #[test]
    fn wait_0x007a20c0_is_done_at_its_time_s_end() {
        let (mut w, c) = waiting(&[(1.0, false)]);
        let mut host = Bare::default();
        step(&mut w, &mut host, c, 0.0);
        step(&mut w, &mut host, c, 1.0);
        assert!(w.finished(c));
        w.advance_step();
        assert_eq!(ends(&mut w, c), [(WAIT, SUCCESSFUL)]);
    }

    /// A live creature with a PlayAnimation of the tree "t" and `kind` queued.
    fn tree_playing(kind: i32) -> (World, u32) {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        set_health(&mut w, c, 10.0);
        w.add_command(c, tree_play("t", kind));
        events(&mut w);
        (w, c)
    }

    /// `CSSubActionHandler::RemoveTemporaryTrees` (0x007A2110): for a creature, with flag 0 clear (`PlayAnimationStart`
    /// 0x00744870 sets none), the tree named by string 0 is applied with int 1 as its kind (`ApplyAnimationTree` 0x006B5B30 at
    /// 0x007A21BE), its flag 1 false: the order is the name and the kind and nothing else.
    #[test]
    fn remove_temporary_trees_0x007a2110_applies_the_named_tree_with_the_data_s_kind() {
        use crate::animation::trees::{APPLY, APPLY_FIRST};
        use crate::world::properties::TreeOrder;
        for kind in [APPLY, APPLY_FIRST] {
            let (mut w, c) = tree_playing(kind);
            step(&mut w, &mut Bare::default(), c, 0.0);
            assert_eq!(
                w.get(c).unwrap().creature.tree_orders,
                [TreeOrder::Apply { kind, name: "t".into() }],
                "kind {kind}"
            );
        }
    }

    /// `CSSubActionHandler::RemoveTemporaryTrees` (0x007A2110) answers 1 (`MOV EAX,1` at 0x007A21DD), so the runner (0x0073CB60)
    /// goes on to the play (sub-action 37) in the same run: in the step that starts the command the tree is on and the clip
    /// begins.
    #[test]
    fn remove_temporary_trees_0x007a2110_is_done_and_the_clip_begins_in_the_same_step() {
        let (mut w, c) = tree_playing(crate::animation::trees::APPLY_FIRST);
        let mut host = tree_player();
        step_with_tables(&mut w, &mut host, c, 0.0, Some(&TREE_PLAY_ROWS));
        assert_eq!(w.get(c).unwrap().creature.tree_orders.len(), 1);
        assert!(host.carrying.animation.is_some(), "the clip begins");
        assert_eq!(w.get(c).unwrap().current.as_ref().map(|q| q.kind), Some(PLAY_ANIMATION));
        assert!(!w.finished(c), "the command goes on with its clip");
    }

    /// `CSSubActionHandler::RemoveTemporaryTrees` (0x007A2110) linked at the back (kind 2, `PUSH 0` at 0x00744A17) runs only
    /// once the play before it answers 1: nothing comes off as the command starts.
    #[test]
    fn remove_temporary_trees_0x007a2110_at_the_back_waits_for_the_clip() {
        let (mut w, c) = tree_playing(crate::animation::trees::REMOVE);
        let mut host = tree_player();
        step_with_tables(&mut w, &mut host, c, 0.0, Some(&TREE_PLAY_ROWS));
        assert!(host.carrying.animation.is_some(), "the clip plays first");
        assert!(w.get(c).unwrap().creature.tree_orders.is_empty());
    }

    /// `CSSubActionHandler::Wait` (0x007A20C0): a wait of no milliseconds (`RemainingMs` 0x007A1AE0 answering 0 for a Length
    /// not above 0) is done on its first run, which `StepCommands` (0x0073D320) makes in the step that starts it.
    #[test]
    fn wait_0x007a20c0_a_wait_of_0_ms_is_done_on_its_first_run() {
        let (mut w, c) = waiting(&[(0.0, false)]);
        let mut host = Bare::default();
        step(&mut w, &mut host, c, 0.0);
        assert!(w.finished(c));
        w.advance_step();
        assert_eq!(ends(&mut w, c), [(WAIT, SUCCESSFUL)]);
    }

    // `CCObject::StepCommands` (0x0073D320): the head's end of a finished command (`end_finished_command`, run by
    // `World::advance_step`), then the next command begun or the one under way run ([`step_commands`]), a failure ended at once.

    use crate::ai::movement::movement_controller::MovementController;
    use crate::ai::pathfinding::Mover;
    use crate::ai::pathfinding::grid::WalkGrid;
    use crate::test_support::{creature, events, set_health, world};
    use crate::{
        game::{
            combat::attack::FAILED,
            commands::{COMMAND_COMPLETE, SUCCESSFUL, SWITCH_WEAPON_SETS, WAIT},
        },
        scripting::commands::Functions,
        world::World,
    };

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
        fn table_speed(&self, _in_combat: bool) -> f32 {
            if self.controller.running {
                self.controller.run_speed
            } else {
                self.controller.walk_speed
            }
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
        fn sheathing(&mut self, world: &mut World, object: u32, command: &CommandData, now: f32) {
            self.sheathed.push((command.ints.clone(), now));
            let set = world
                .get(object)
                .and_then(|o| o.state.get(crate::world::state::object::WEAPON_SET).copied());
            self.drew.push((command.clone(), set));
            // The draw's clip runs a second, as the app's carrier's `until` holds it.
            self.carrying.until = Some(now + 1.0);
        }
        fn fly_played(&mut self, _: i32, _: f32, _: crate::game::sync::Placement) {}
        fn controller_off_at(&mut self, _: f32) {}
        fn end_commands(&mut self, _: &mut World, _: u32) {}
        fn place(&mut self, _: Vec3, _: Option<Vec3>) {}
        fn say(&mut self, _: String) {}
        fn log(&mut self, _: &str) {}
        fn info(&mut self, _: &str) {}
        fn debug(&mut self, _: &str) {}
    }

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

    /// The object's command step at `now` (seconds), its body `host`.
    fn step(w: &mut World, host: &mut Bare, c: u32, now: f32) -> Outcome {
        step_with_tables(w, host, c, now, None)
    }

    /// [`step`] with the game's tables as `data` gives them.
    fn step_with_tables(
        w: &mut World,
        host: &mut Bare,
        c: u32,
        now: f32,
        data: Option<&dyn crate::world::game::Data>,
    ) -> Outcome {
        let mut f = Functions::new(w);
        f.data = data;
        // The owner's timer step: the time since its last step here, a frame's for its first.
        let update_ms = host
            .stepped_at
            .replace(now)
            .map_or(FRAME_MS, |then| (now - then) * 1000.0);
        let mut cx = StepCx {
            f: &mut f,
            ctx: crate::ai::move_update::PathContext {
                data: None,
                scene: None,
                focus: None,
                safe_spot: &nowhere,
            },
            grid: None,
            object: c,
            now,
            frame_ms: FRAME_MS,
            update_ms,
        };
        step_commands(&mut cx, host)
    }

    /// The harness's frame, milliseconds: a creature's first step is told it.
    const FRAME_MS: f32 = 50.0;

    /// A live creature with waits of `seconds` queued, each static as given.
    fn waiting(waits: &[(f32, bool)]) -> (World, u32) {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        set_health(&mut w, c, 10.0);
        for &(seconds, is_static) in waits {
            w.add_command(
                c,
                CommandData {
                    kind: WAIT,
                    floats: vec![seconds],
                    is_static,
                    ..CommandData::default()
                },
            );
        }
        events(&mut w);
        (w, c)
    }

    /// The COMMAND_COMPLETEs queued to `c`: (type, status).
    fn ends(w: &mut World, c: u32) -> Vec<(i32, i32)> {
        events(w)
            .into_iter()
            .filter(|e| e.0 == c && e.1 == COMMAND_COMPLETE)
            .map(|e| (e.3[0], e.3[1]))
            .collect()
    }

    /// The seconds of the wait under way.
    fn current(w: &World, c: u32) -> Option<f32> {
        w.get(c)?.current.as_ref().map(|q| q.floats[0])
    }

    /// A live creature with a Sheathing command of these ints queued (int 0 the state asked, int 1 the delay in ms).
    fn sheathing_queued(ints: &[i32]) -> (World, u32) {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        set_health(&mut w, c, 10.0);
        w.add_command(
            c,
            CommandData {
                kind: SHEATHING,
                ints: ints.to_vec(),
                ..CommandData::default()
            },
        );
        events(&mut w);
        (w, c)
    }

    /// `Commands::SheathingStart` (0x007429F0): a positive int 1 is a wait first (sub-action 36, its int 0 the command's
    /// int 1 ms). Nothing is drawn or sheathed at the start or before the wait is out, and the draw or sheathe (48) begins in
    /// the step in which the wait runs out with time left, else at the step after (`RunCurrentCommand` 0x0073CB60 runs
    /// nothing once the step's time is used, `JNC` at 0x0073CBEE).
    #[test]
    fn sheathing_start_0x007429f0_waits_int_1_ms_before_the_draw_or_sheathe() {
        let (mut w, c) = sheathing_queued(&[1, 500]);
        let mut host = Bare::default();
        step(&mut w, &mut host, c, 0.0);
        assert_eq!(w.get(c).unwrap().current.as_ref().map(|q| q.kind), Some(SHEATHING));
        assert!(host.sheathed.is_empty(), "not drawn at its start");
        step(&mut w, &mut host, c, 0.25);
        assert!(host.sheathed.is_empty(), "not drawn within the wait");
        step(&mut w, &mut host, c, 0.5);
        assert!(
            host.sheathed.is_empty(),
            "the wait ran out with the step's last millisecond"
        );
        step(&mut w, &mut host, c, 1.0);
        assert_eq!(host.sheathed, [(vec![1, 500], 1.0)]);
        step(&mut w, &mut host, c, 1.5);
        assert_eq!(host.sheathed.len(), 1, "drawn once");
    }

    /// `Commands::SheathingStart` (0x007429F0): a wait of 0 ms or less is done on its first run (`CSSubActionHandler::Wait`
    /// 0x007A20C0, `RemainingMs` 0x007A1AE0 answering 0 for a Length not above 0), and the runner (0x0073CB60) goes on to
    /// sub-action 48 in the same run: the draw or sheathe begins in the step that starts the command.
    #[test]
    fn sheathing_start_0x007429f0_no_delay_draws_or_sheathes_in_the_starting_step() {
        for delay in [0, -200] {
            let (mut w, c) = sheathing_queued(&[0, delay]);
            let mut host = Bare::default();
            step(&mut w, &mut host, c, 0.0);
            assert_eq!(host.sheathed, [(vec![0, delay], 0.0)], "delay {delay}");
        }
    }

    /// `Commands::SheathingStart` (0x007429F0) adds the wait with byte +4 0 (`PUSH 0` at 0x00742A5C): while it runs, a soft
    /// clear (`ClearCurrentCommand` 0x0073C77F, the front sub-action's byte 0) ends the command as cleared, and the draw or
    /// sheathe never comes.
    #[test]
    fn sheathing_start_0x007429f0_gives_way_to_a_soft_clear_while_it_waits() {
        let (mut w, c) = sheathing_queued(&[1, 500]);
        let mut host = Bare::default();
        step(&mut w, &mut host, c, 0.0);
        assert!(w.clear_current_command(c, false, false), "a soft clear ends it");
        assert!(w.get(c).unwrap().current.is_none());
        assert_eq!(w.get(c).unwrap().previous.as_ref().map(|q| q.kind), Some(SHEATHING));
        assert_eq!(ends(&mut w, c), [(SHEATHING, crate::game::commands::CLEARED)]);
        step(&mut w, &mut host, c, 1.0);
        assert!(host.sheathed.is_empty(), "the cleared wait draws nothing");
    }

    /// `Commands::SheathingStart` (0x007429F0) adds the draw or sheathe (48) with byte +4 1 (`PUSH 0x1` at 0x00742A99): once
    /// it is the front sub-action a soft clear leaves the command under way (0x0073C77F), and a hard one (0x0073C776) ends it.
    #[test]
    fn sheathing_start_0x007429f0_the_draw_or_sheathe_does_not_give_way_to_a_soft_clear() {
        for delay in [0, 500] {
            let (mut w, c) = sheathing_queued(&[1, delay]);
            let mut host = Bare::default();
            step(&mut w, &mut host, c, 0.0);
            step(&mut w, &mut host, c, 0.6);
            assert_eq!(host.sheathed.len(), 1, "delay {delay}");
            assert!(
                !w.clear_current_command(c, false, false),
                "delay {delay}: a soft clear leaves it"
            );
            assert_eq!(w.get(c).unwrap().current.as_ref().map(|q| q.kind), Some(SHEATHING));
            assert!(
                w.clear_current_command(c, true, false),
                "delay {delay}: a hard clear ends it"
            );
            assert!(w.get(c).unwrap().current.is_none());
        }
    }

    /// `Commands::SheathingStart` (0x007429F0) hands sub-action 48 a copy of the command's own data (`CDataArrays_copy`
    /// 0x00A5B4A0 at 0x00742A8E), whose int 0 decides it: 0 sheathes, 1 draws, any other toggles (`sheathing_drawn`).
    #[test]
    fn sheathing_start_0x007429f0_the_draw_or_sheathe_reads_the_commands_own_int_0() {
        for (int0, was, drawn) in [
            (0, true, false),
            (1, false, true),
            (2, false, true),
            (2, true, false),
            (-1, true, false),
        ] {
            let (mut w, c) = sheathing_queued(&[int0, 0]);
            let mut host = Bare::default();
            step(&mut w, &mut host, c, 0.0);
            let (ints, _) = host.sheathed[0].clone();
            assert_eq!(ints, [int0, 0]);
            let handed = CommandData {
                kind: SHEATHING,
                ints,
                ..CommandData::default()
            };
            assert_eq!(
                crate::game::performing::sheathing_drawn(&handed, was),
                drawn,
                "int 0 {int0}, was {was}"
            );
        }
    }

    /// A Sheathing's wait is its own: a wait mark left by a Sheathing a hard clear took does not make a later command give way
    /// to a soft clear, nor turn its timer's end into a draw (0x0073C77F reads the current command's own front sub-action).
    #[test]
    fn sheathing_start_0x007429f0_a_cleared_waits_mark_does_not_reach_the_next_command() {
        let (mut w, c) = sheathing_queued(&[1, 500]);
        let mut host = Bare::default();
        step(&mut w, &mut host, c, 0.0);
        assert!(w.clear_current_command(c, true, false));
        host.carrying.until = None;
        w.add_command(
            c,
            CommandData {
                kind: SHEATHING,
                ints: vec![0, 0],
                ..CommandData::default()
            },
        );
        step(&mut w, &mut host, c, 1.0);
        assert_eq!(host.sheathed, [(vec![0, 0], 1.0)]);
        assert!(
            !w.clear_current_command(c, false, false),
            "the second is drawing, not waiting"
        );
    }

    /// `CCObject::StepCommands` (0x0073D320): an object whose active byte (+0x2C5) is clear does nothing (`JZ 0x0073d44f` at
    /// 0x0073D354): the queued command is not begun, and a finished one is not ended by the head.
    #[test]
    fn step_commands_0x0073d320_does_nothing_for_an_inactive_object() {
        let (mut w, c) = waiting(&[(1.0, false)]);
        w.get_mut(c).unwrap().active = false;
        assert_eq!(step(&mut w, &mut Bare::default(), c, 0.0), Outcome::Done);
        assert_eq!(current(&w, c), None);
        assert_eq!(w.get(c).unwrap().commands.len(), 1);
        let (mut w, c) = waiting(&[(1.0, false)]);
        let mut host = Bare::default();
        step(&mut w, &mut host, c, 0.0);
        w.complete(c, SUCCESSFUL);
        w.get_mut(c).unwrap().active = false;
        w.advance_step();
        assert!(w.finished(c));
        assert!(ends(&mut w, c).is_empty());
        // Nor is the sub-action under way run: a wait whose time is out stays under way.
        let (mut w, c) = waiting(&[(1.0, false)]);
        let mut host = Bare::default();
        step(&mut w, &mut host, c, 0.0);
        w.get_mut(c).unwrap().active = false;
        assert_eq!(step(&mut w, &mut host, c, 2.0), Outcome::Done);
        assert_eq!(current(&w, c), Some(1.0));
        assert!(!w.finished(c));
        w.get_mut(c).unwrap().active = true;
        step(&mut w, &mut host, c, 3.1);
        assert!(w.finished(c));
    }

    /// `CCObject::StepCommands` (0x0073D320): at the head, a current command with no sub-action left (+0x14 == 0) is ended by
    /// `ClearCurrentCommand(1, 1, 1, 0)` (0x0073D377), COMMAND_COMPLETE with SUCCESSFUL; its a5 of 1 ends a static one too.
    #[test]
    fn step_commands_0x0073d320_head_ends_a_finished_command_in_success_static_or_not() {
        for is_static in [false, true] {
            let (mut w, c) = waiting(&[(1.0, is_static)]);
            let mut host = Bare::default();
            step(&mut w, &mut host, c, 0.0);
            step(&mut w, &mut host, c, 2.0);
            assert!(w.finished(c));
            w.advance_step();
            assert_eq!(ends(&mut w, c), [(WAIT, SUCCESSFUL)]);
            assert_eq!(current(&w, c), None);
        }
    }

    /// `CCObject::StepCommands` (0x0073D320): a wait run out in this step (RunCurrentCommand answering 1, 0x0073D3B3) is not
    /// ended in it: it stays current, and the next step of the same frame begins nothing behind it.
    #[test]
    fn step_commands_0x0073d320_a_command_finished_in_a_step_is_not_ended_in_it() {
        let (mut w, c) = waiting(&[(1.0, false), (2.0, false)]);
        let mut host = Bare::default();
        step(&mut w, &mut host, c, 0.0);
        step(&mut w, &mut host, c, 2.0);
        assert!(w.finished(c));
        assert!(ends(&mut w, c).is_empty());
        step(&mut w, &mut host, c, 2.1);
        assert_eq!(current(&w, c), Some(1.0));
        assert_eq!(w.get(c).unwrap().commands.len(), 1);
        assert!(ends(&mut w, c).is_empty());
    }

    /// `CCObject::StepCommands` (0x0073D320): with nothing under way and the queue's count (+0x2D4) 0 (0x0073D383), nothing is
    /// begun and nothing is sent.
    #[test]
    fn step_commands_0x0073d320_begins_nothing_with_an_empty_queue() {
        let (mut w, c) = waiting(&[]);
        assert_eq!(step(&mut w, &mut Bare::default(), c, 0.0), Outcome::Done);
        assert!(w.idle(c));
        assert_eq!(current(&w, c), None);
        assert!(events(&mut w).is_empty());
    }

    /// `CCObject::StepCommands` (0x0073D320): with nothing under way and a command queued, `StartNextCommand` (0x0073D38B)
    /// makes the head of the queue current, and only the head.
    #[test]
    fn step_commands_0x0073d320_begins_the_head_of_the_queue() {
        let (mut w, c) = waiting(&[(1.0, false), (2.0, false)]);
        step(&mut w, &mut Bare::default(), c, 0.0);
        assert_eq!(current(&w, c), Some(1.0));
        assert_eq!(w.get(c).unwrap().commands.len(), 1);
    }

    /// `CCObject::StepCommands` (0x0073D320): the head's end (0x0073D377) comes before `StartNextCommand` (0x0073D38B): the
    /// finished wait's COMMAND_COMPLETE is queued, then the next wait is begun in the same step.
    #[test]
    fn step_commands_0x0073d320_ends_the_finished_command_then_begins_the_next() {
        let (mut w, c) = waiting(&[(1.0, false), (2.0, false)]);
        let mut host = Bare::default();
        step(&mut w, &mut host, c, 0.0);
        step(&mut w, &mut host, c, 2.0);
        w.advance_step();
        assert_eq!(current(&w, c), None);
        assert_eq!(ends(&mut w, c), [(WAIT, SUCCESSFUL)]);
        step(&mut w, &mut host, c, 2.1);
        assert_eq!(current(&w, c), Some(2.0));
        assert!(w.get(c).unwrap().commands.is_empty());
    }

    /// `CCObject::StepCommands` (0x0073D320): RunCurrentCommand's 0 (a wait not run out, 0x0073D3BE) ends nothing and leaves the
    /// command under way; its 1 leaves the command current and finished, for the next step's head.
    #[test]
    fn step_commands_0x0073d320_answers_0_and_1_end_nothing_in_the_step() {
        let (mut w, c) = waiting(&[(1.0, false)]);
        let mut host = Bare::default();
        step(&mut w, &mut host, c, 0.0);
        assert_eq!(step(&mut w, &mut host, c, 0.5), Outcome::Done);
        assert_eq!(current(&w, c), Some(1.0));
        assert!(!w.finished(c));
        assert!(ends(&mut w, c).is_empty());
        w.complete(c, SUCCESSFUL);
        assert_eq!(current(&w, c), Some(1.0));
        assert!(w.finished(c));
        assert!(ends(&mut w, c).is_empty());
    }

    /// `CCObject::StepCommands` (0x0073D320): any other answer of RunCurrentCommand ends the command at once, in the step, by
    /// `ClearCurrentCommand(result, 1, 1, 0)` (0x0073D436): its COMMAND_COMPLETE carries the status, static or not.
    #[test]
    fn step_commands_0x0073d320_a_failure_ends_the_command_at_once_with_its_status() {
        for is_static in [false, true] {
            let (mut w, c) = waiting(&[(1.0, is_static)]);
            let mut host = Bare::default();
            step(&mut w, &mut host, c, 0.0);
            w.complete(c, FAILED);
            assert_eq!(current(&w, c), None);
            assert!(!w.finished(c));
            assert_eq!(ends(&mut w, c), [(WAIT, FAILED)]);
        }
    }

    // `Commands::TurnStart` (0x00742200): sub-action 42 (`PUSH 0x2A` at 0x00742259, TurnToward 0x007A51F0) added with a copy
    // of the command's data (`CDataArrays_copy` 0x00A5B4A0 of command+4), and 1 answered.

    /// A live creature with a turn command queued whose vectors are `vectors`.
    fn turning_to(vectors: Vec<Vec3>) -> (World, u32) {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        set_health(&mut w, c, 10.0);
        w.add_command(
            c,
            CommandData {
                kind: crate::game::commands::TURN,
                vectors,
                ..CommandData::default()
            },
        );
        events(&mut w);
        (w, c)
    }

    /// 0x00742259: the start adds sub-action 42, a turn toward the command's way: a creature facing elsewhere is left turning
    /// toward it, the command under way and not done.
    #[test]
    fn turn_start_0x00742200_adds_the_turn_toward_sub_action() {
        let (mut w, c) = turning_to(vec![Vec3::X]);
        let mut host = Bare::default();
        assert_eq!(step(&mut w, &mut host, c, 0.0), Outcome::Done);
        assert_eq!(host.controller.turning, Some(Vec3::X));
        assert_eq!(
            w.get(c).unwrap().current.as_ref().map(|q| q.kind),
            Some(crate::game::commands::TURN)
        );
        assert!(!w.finished(c));
        assert!(ends(&mut w, c).is_empty());
    }

    /// 0x00742245: the sub-action's data is a copy of the command's, so the way turned toward is the command's vector 0, not
    /// any other of its vectors.
    #[test]
    fn turn_start_0x00742200_turns_toward_the_commands_vector_0() {
        let (mut w, c) = turning_to(vec![-Vec3::X, Vec3::X]);
        let mut host = Bare::default();
        step(&mut w, &mut host, c, 0.0);
        assert_eq!(host.controller.turning, Some(-Vec3::X));
    }

    /// 0x00742268 `MOV EAX, 0x1`: the start itself never fails the command. A creature already facing the way has nothing to
    /// turn, and the command ends in success; only the sub-action's own run fails it, -8 for a creature whose turning is
    /// disabled (0x007A5301).
    #[test]
    fn turn_start_0x00742200_answers_1_and_only_the_turn_fails_it() {
        let (mut w, c) = turning_to(vec![Vec3::Y]);
        let mut host = Bare::default();
        step(&mut w, &mut host, c, 0.0);
        assert_eq!(host.controller.turning, None);
        assert!(ends(&mut w, c).is_empty(), "the start ends nothing");
        step(&mut w, &mut host, c, 0.05);
        w.advance_step();
        assert_eq!(ends(&mut w, c), [(crate::game::commands::TURN, SUCCESSFUL)]);

        let (mut w, c) = turning_to(vec![Vec3::X]);
        w.get_mut(c).unwrap().effects.push(crate::game::effects::EffectData {
            flags: crate::game::combat::attack::turn_toward::FLAG_TURN_DISABLED,
            ..crate::game::effects::EffectData::default()
        });
        step(&mut w, &mut Bare::default(), c, 0.0);
        assert_eq!(
            ends(&mut w, c),
            [(
                crate::game::commands::TURN,
                crate::game::combat::attack::turn_toward::TURN_DISABLED
            )]
        );
    }

    // `Commands::JumpToObjectStart` (0x007426D0): sub-action 32 (`PUSH 0x20` at 0x0074272D, JumpToObject 0x007A3C80) added
    // with a copy of the command's data (`CDataArrays_copy` 0x00A5B4A0 of command+4), and 1 answered.

    /// A live creature at the origin with a jump queued to waypoints at `at`, in order: the creature and the waypoints.
    fn jumping_to(at: &[Vec3]) -> (World, u32, Vec<u32>) {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        set_health(&mut w, c, 10.0);
        let objects: Vec<u32> = at
            .iter()
            .map(|&p| w.add(ObjectType::Waypoint, "wp", "wp", area, p))
            .collect();
        w.add_command(
            c,
            CommandData {
                kind: crate::game::commands::JUMP_TO_OBJECT,
                objects: objects.clone(),
                ..CommandData::default()
            },
        );
        events(&mut w);
        (w, c, objects)
    }

    /// 0x0074272D: the start adds sub-action 32, the jump: the creature is put at the object (no walk grid to ask for a safe
    /// spot), and the command ends in success.
    #[test]
    fn jump_to_object_start_0x007426d0_adds_the_jump_sub_action() {
        let there = Vec3::new(3.0, 4.0, 0.0);
        let (mut w, c, _) = jumping_to(&[there]);
        let mut host = Bare::default();
        step(&mut w, &mut host, c, 0.0);
        assert_eq!(w.get(c).unwrap().position, there);
        assert!(searching(&w, c).is_none(), "a jump does not walk");
        w.advance_step();
        assert_eq!(ends(&mut w, c), [(crate::game::commands::JUMP_TO_OBJECT, SUCCESSFUL)]);
    }

    /// 0x00742713..0x0074271D: the sub-action's data is a copy of the command's, so the jump goes to the command's object 0,
    /// not any other of its objects.
    #[test]
    fn jump_to_object_start_0x007426d0_jumps_to_the_commands_object_0() {
        let (first, second) = (Vec3::new(3.0, 0.0, 0.0), Vec3::new(-5.0, 2.0, 0.0));
        let (mut w, c, _) = jumping_to(&[first, second]);
        step(&mut w, &mut Bare::default(), c, 0.0);
        assert_eq!(w.get(c).unwrap().position, first);
    }

    /// 0x0074273E `MOV EAX, 0x1`: the start itself ends nothing; the command's end is the jump's own, queued by the head
    /// of the next step, and there is one.
    #[test]
    fn jump_to_object_start_0x007426d0_answers_1_and_ends_nothing_itself() {
        let (mut w, c, _) = jumping_to(&[Vec3::new(1.0, 1.0, 0.0)]);
        step(&mut w, &mut Bare::default(), c, 0.0);
        assert!(ends(&mut w, c).is_empty(), "the start ends nothing");
        w.advance_step();
        assert_eq!(ends(&mut w, c), [(crate::game::commands::JUMP_TO_OBJECT, SUCCESSFUL)]);
    }

    // `Commands::JumpToLocationStart` (0x00742770): sub-action 33 (`PUSH 0x21` at 0x007427CD, JumpToLocation 0x007A4100)
    // added with a copy of the command's data (`CDataArrays_copy` 0x00A5B4A0 of command+4), and 1 answered.

    /// A live creature at the origin with a jump queued to `position` facing `orientation` in its own area (or in `area` where
    /// given): the world and the creature.
    fn jumping_to_location(position: Vec3, orientation: Vec3, area: Option<u32>) -> (World, u32) {
        let (mut w, own) = world();
        let c = creature(&mut w, own, 0, Vec3::ZERO);
        set_health(&mut w, c, 10.0);
        w.add_command(
            c,
            CommandData {
                kind: JUMP_TO_LOCATION,
                location: Some(crate::game::commands::Location {
                    area: area.unwrap_or(own),
                    position,
                    facing: 0.0,
                    orientation: Some(orientation),
                }),
                ..CommandData::default()
            },
        );
        events(&mut w);
        (w, c)
    }

    /// 0x007427CD..0x007427D9: the start adds sub-action 33, the jump: the creature is put at the location (no walk grid to
    /// ask for a safe spot) without walking, and the command ends in success.
    #[test]
    fn jump_to_location_start_0x00742770_adds_the_jump_sub_action() {
        let there = Vec3::new(3.0, 4.0, 0.0);
        let (mut w, c) = jumping_to_location(there, Vec3::X, None);
        let mut host = Bare::default();
        step(&mut w, &mut host, c, 0.0);
        assert_eq!(w.get(c).unwrap().position, there);
        assert!(searching(&w, c).is_none(), "a jump does not walk");
        w.advance_step();
        assert_eq!(ends(&mut w, c), [(JUMP_TO_LOCATION, SUCCESSFUL)]);
    }

    /// 0x007427B3..0x007427BD: the sub-action's data is a copy of the command's, so the jump lands on the command's location
    /// and takes its orientation vector as it is.
    #[test]
    fn jump_to_location_start_0x00742770_jumps_to_the_commands_location_and_orientation() {
        let (there, way) = (Vec3::new(-2.0, 5.0, 0.0), Vec3::Y);
        let (mut w, c) = jumping_to_location(there, way, None);
        step(&mut w, &mut Bare::default(), c, 0.0);
        let o = w.get(c).unwrap();
        assert_eq!(o.position, there);
        assert_eq!(o.orientation, way);
    }

    /// 0x007427DE `MOV EAX, 0x1`: the start itself ends nothing; the jump ends the command, and its own refusals are its: a
    /// location in no area (`GetAreaById` null, 0x007A41AD) fails it, the creature left where it stood.
    #[test]
    fn jump_to_location_start_0x00742770_answers_1_and_only_the_jump_fails_it() {
        let (mut w, c) = jumping_to_location(Vec3::new(1.0, 1.0, 0.0), Vec3::X, None);
        step(&mut w, &mut Bare::default(), c, 0.0);
        assert!(ends(&mut w, c).is_empty(), "the start ends nothing");
        w.advance_step();
        assert_eq!(ends(&mut w, c), [(JUMP_TO_LOCATION, SUCCESSFUL)]);

        let (mut w, c) = jumping_to_location(
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::X,
            Some(crate::scripting::value::OBJECT_INVALID),
        );
        step(&mut w, &mut Bare::default(), c, 0.0);
        w.advance_step();
        assert_eq!(ends(&mut w, c), [(JUMP_TO_LOCATION, FAILED)]);
        assert_eq!(w.get(c).unwrap().position, Vec3::ZERO);
    }

    // `CSSubActionHandler::SwitchWeaponSet` (0x007A1ED0), sub-action 22 of `CommandSwitchWeaponSets`: the command's int 0 to
    // `CCCreature::ForScript_SwitchWeaponSet` (0x006A8FA0), then 1, the command done.

    /// A live creature with a script, a sword worn in set 0 and another stored in set 1, and a weapon switch to `set` queued.
    fn armed_switch(set: i32) -> (World, u32, u32, u32) {
        use crate::game::items::{ItemData, ItemTemplate, SLOT_MAIN};
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        set_health(&mut w, c, 10.0);
        w.get_mut(c).unwrap().script = "creature_core".into();
        let sword = |w: &mut World| {
            let id = w.add(
                ObjectType::Item,
                "i",
                "i",
                crate::scripting::value::OBJECT_INVALID,
                Vec3::ZERO,
            );
            let mut data = ItemData::of(&ItemTemplate {
                base_item: 2,
                stack: 1,
                ability: -1,
                ..ItemTemplate::default()
            });
            // No item ability (200000, the shipped items' none).
            data.ability = 200_000;
            w.get_mut(id).unwrap().item = Some(data);
            id
        };
        let (first, second) = (sword(&mut w), sword(&mut w));
        {
            let mut f = Functions::new(&mut w);
            assert!(f.equip(c, first, SLOT_MAIN, -1));
            assert!(f.equip(c, second, SLOT_MAIN, 1));
        }
        w.add_command(
            c,
            CommandData {
                kind: SWITCH_WEAPON_SETS,
                ints: vec![set],
                ..CommandData::default()
            },
        );
        events(&mut w);
        (w, c, first, second)
    }

    /// One command step of `c` at time 0, answering what its scripts' deliveries logged.
    fn step_logged(w: &mut World, c: u32) -> Vec<String> {
        w.take_raised_now();
        let mut f = Functions::new(w);
        let mut cx = StepCx {
            f: &mut f,
            ctx: crate::ai::move_update::PathContext {
                data: None,
                scene: None,
                focus: None,
                safe_spot: &nowhere,
            },
            grid: None,
            object: c,
            now: 0.0,
            frame_ms: 50.0,
            update_ms: 50.0,
        };
        step_commands(&mut cx, &mut Bare::default());
        let mut log = f.log;
        // The events delivered at once in the step, a line each.
        log.extend(
            w.take_raised_now()
                .into_iter()
                .map(|(to, e)| format!("event {} of {to}:", e.kind)),
        );
        log
    }

    fn active(w: &World, c: u32) -> i32 {
        w.get(c)
            .unwrap()
            .state
            .get(crate::world::state::object::WEAPON_SET)
            .copied()
            .unwrap_or(0)
    }

    fn main_hand(w: &World, c: u32) -> Option<u32> {
        w.get(c).unwrap().equipped.get(&crate::game::items::SLOT_MAIN).copied()
    }

    /// 0x007A1EEB..0x007A1EF8: a creature's sub-action switches to the set of the command's int 0 and answers 1, so the
    /// command ends in success.
    #[test]
    fn switch_weapon_set_0x007a1ed0_switches_to_the_commands_set_and_ends_in_success() {
        let (mut w, c, first, second) = armed_switch(1);
        step_logged(&mut w, c);
        assert_eq!(active(&w, c), 1);
        assert_eq!(main_hand(&w, c), Some(second));
        assert_eq!(
            w.get(c).unwrap().weapon_sets.get(&(0, crate::game::items::SLOT_MAIN)),
            Some(&first)
        );
        assert!(w.finished(c));
        w.advance_step();
        assert_eq!(ends(&mut w, c), [(SWITCH_WEAPON_SETS, SUCCESSFUL)]);
    }

    /// `ForScript_SwitchWeaponSet` (0x006A8FB4..0x006A8FD4): an int 0 of -1 is the set after the active one, wrapping from the
    /// last back to 0.
    #[test]
    fn switch_weapon_set_0x007a1ed0_minus_one_is_the_next_set_wrapping() {
        let (mut w, c, first, second) = armed_switch(-1);
        step_logged(&mut w, c);
        assert_eq!(active(&w, c), 1);
        assert_eq!(main_hand(&w, c), Some(second));
        w.advance_step();
        w.add_command(
            c,
            CommandData {
                kind: SWITCH_WEAPON_SETS,
                ints: vec![-1],
                ..CommandData::default()
            },
        );
        step_logged(&mut w, c);
        assert_eq!(active(&w, c), 0);
        assert_eq!(main_hand(&w, c), Some(first));
    }

    /// `ForScript_SwitchWeaponSet` (the unsigned `JNC` at 0x006A8FDF): a set at or past the two, or a negative one other than
    /// -1, switches nothing; the sub-action still answers 1 (0x007A1EF8) and the command ends in success.
    #[test]
    fn switch_weapon_set_0x007a1ed0_a_set_out_of_range_changes_nothing_and_still_succeeds() {
        for set in [2, 7, -5] {
            let (mut w, c, first, second) = armed_switch(set);
            let log = step_logged(&mut w, c);
            assert_eq!(active(&w, c), 0, "set {set}");
            assert_eq!(main_hand(&w, c), Some(first), "set {set}");
            assert_eq!(
                w.get(c).unwrap().weapon_sets.get(&(1, crate::game::items::SLOT_MAIN)),
                Some(&second)
            );
            assert!(
                !log.iter().any(|l| l.starts_with(&format!("event 11 of {c}:"))),
                "{log:?}"
            );
            assert!(
                !log.iter().any(|l| l.starts_with(&format!("event 12 of {c}:"))),
                "{log:?}"
            );
            assert!(w.finished(c), "set {set}");
            w.advance_step();
            assert_eq!(ends(&mut w, c), [(SWITCH_WEAPON_SETS, SUCCESSFUL)], "set {set}");
        }
    }

    /// `ForScript_SwitchWeaponSet` calls `SwitchToSet` directly (0x006A8FE4): the old sword's UNEQUIP (12) and the new one's
    /// EQUIP (11) are delivered to the creature's script within the step itself, not queued.
    #[test]
    fn switch_weapon_set_0x007a1ed0_the_switch_events_reach_the_creatures_script_in_the_step() {
        let (mut w, c, ..) = armed_switch(1);
        let log = step_logged(&mut w, c);
        let sent = |kind: i32| {
            log.iter()
                .filter(|l| l.starts_with(&format!("event {kind} of {c}:")))
                .count()
        };
        assert_eq!(sent(12), 1, "{log:?}");
        assert_eq!(sent(11), 1, "{log:?}");
    }

    /// `armed_switch` with the creature's weapons drawn (both hands) or sheathed.
    fn armed_switch_drawn(set: i32, drawn: bool) -> (World, u32, u32, u32) {
        let (mut w, c, first, second) = armed_switch(set);
        crate::world::creature::drawn_weapons::set_weapons_drawn(
            w.get_mut(c).unwrap(),
            drawn,
            crate::world::creature::drawn_weapons::DrawnHand::Both,
        );
        (w, c, first, second)
    }

    /// `Commands::SwitchWeaponSetsStart` (0x00743570): an owner whose creature cast (slot +0x10) is null answers 0 with no
    /// sub-action (JZ at 0x007435A6): nothing is switched or drawn, and the command ends in success at the next step.
    #[test]
    fn switch_weapon_sets_start_0x00743570_adds_nothing_for_an_object_not_a_creature() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.add_command(
            p,
            CommandData {
                kind: SWITCH_WEAPON_SETS,
                ints: vec![1],
                ..CommandData::default()
            },
        );
        events(&mut w);
        let mut host = Bare::default();
        step(&mut w, &mut host, p, 0.0);
        assert!(host.sheathed.is_empty(), "no draw");
        assert!(
            !w.get(p)
                .unwrap()
                .state
                .contains_key(crate::world::state::object::WEAPON_SET)
        );
        assert!(w.finished(p));
        w.advance_step();
        assert_eq!(ends(&mut w, p), [(SWITCH_WEAPON_SETS, SUCCESSFUL)]);
    }

    /// `Commands::SwitchWeaponSetsStart` (0x00743570): WeaponsDrawn false (JNZ at 0x00743608) adds no sub-action 48: the set
    /// is switched (sub-action 22), nothing is drawn, and the command ends in success in the step.
    #[test]
    fn switch_weapon_sets_start_0x00743570_sheathed_switches_with_no_draw() {
        let (mut w, c, _, second) = armed_switch_drawn(1, false);
        let mut host = Bare::default();
        step(&mut w, &mut host, c, 0.0);
        assert_eq!(active(&w, c), 1);
        assert_eq!(main_hand(&w, c), Some(second));
        assert!(host.sheathed.is_empty(), "no draw");
        assert!(!crate::world::creature::drawn_weapons::weapons_drawn(w.get(c).unwrap()));
        assert!(w.finished(c));
        w.advance_step();
        assert_eq!(ends(&mut w, c), [(SWITCH_WEAPON_SETS, SUCCESSFUL)]);
    }

    /// `Commands::SwitchWeaponSetsStart` (0x00743570): with the weapons drawn when the command begins (CALL 0x00743601),
    /// sub-action 48 follows the switch (`PUSH 0x30` at 0x0074364B): the draw is asked after the new set is active, in the
    /// same step, and the command lasts until the draw ends, then ends in success.
    #[test]
    fn switch_weapon_sets_start_0x00743570_drawn_draws_after_the_switch() {
        let (mut w, c, _, second) = armed_switch_drawn(1, true);
        let mut host = Bare::default();
        step(&mut w, &mut host, c, 0.0);
        assert_eq!(main_hand(&w, c), Some(second));
        assert_eq!(host.sheathed, [(vec![1], 0.0)]);
        assert_eq!(host.drew[0].1, Some(1), "drawn after the switch");
        assert!(!w.finished(c), "the draw is under way");
        step(&mut w, &mut host, c, 0.5);
        assert!(!w.finished(c), "the draw is still under way");
        step(&mut w, &mut host, c, 1.0);
        assert!(w.finished(c));
        assert_eq!(host.sheathed.len(), 1, "drawn once");
        w.advance_step();
        assert_eq!(ends(&mut w, c), [(SWITCH_WEAPON_SETS, SUCCESSFUL)]);
    }

    /// `Commands::SwitchWeaponSetsStart` (0x00743570): the draw's data is a new CDataArrays (0x0074360A..0x00743626) whose only
    /// entry is int 0 of 1 (0x00743631..0x0074363F): not the command's ints (here -1), no flag (so no in-combat skip) and no
    /// string.
    #[test]
    fn switch_weapon_sets_start_0x00743570_the_draw_has_fresh_data_of_int_0_one() {
        let (mut w, c, ..) = armed_switch_drawn(-1, true);
        let mut host = Bare::default();
        step(&mut w, &mut host, c, 0.0);
        assert_eq!(host.drew.len(), 1);
        let draw = &host.drew[0].0;
        assert_eq!(draw.ints, [1]);
        assert!(draw.flags.is_empty() && draw.strings.is_empty() && draw.floats.is_empty());
        assert!(!crate::game::performing::stance_skipped(
            draw.flags.first().copied().unwrap_or(false),
            1
        ));
        assert!(crate::game::performing::sheathing_drawn(draw, false), "a draw");
    }

    /// `Commands::SwitchWeaponSetsStart` (0x00743570): WeaponsDrawn is read at the start, so a switch to an out-of-range set
    /// (nothing switched) still asks the draw where the weapons are drawn.
    #[test]
    fn switch_weapon_sets_start_0x00743570_drawn_asks_the_draw_even_with_no_switch() {
        let (mut w, c, first, _) = armed_switch_drawn(5, true);
        let mut host = Bare::default();
        step(&mut w, &mut host, c, 0.0);
        assert_eq!(main_hand(&w, c), Some(first));
        assert_eq!(host.sheathed, [(vec![1], 0.0)]);
    }

    // `CCObject::MeleeRingSpot` (0x0069A0E0) as `ApproachMelee` (0x007AA560, sub-action 4 of `Commands::UseObjectStart`
    // 0x00745920) asks it of a use's target that is no creature nor placeable.

    /// The steps on `c`'s list, the front first.
    fn steps(w: &World, c: u32) -> Vec<&SubAction> {
        w.get(c)
            .map(|o| o.sub_actions.entries().iter().map(|e| &e.action).collect())
            .unwrap_or_default()
    }

    /// The walk at the front of `c`'s list (sub-action 14, 15 or 4).
    fn front_walk(w: &World, c: u32) -> Option<&Walk> {
        match steps(w, c).first()? {
            SubAction::MoveToLocation(step) => Some(&step.walk),
            SubAction::ApproachRanged(step) => Some(&step.walk),
            SubAction::ApproachMelee(step) => Some(&step.walk),
            _ => None,
        }
    }

    /// The search the front walk of `c` has under way.
    fn searching(w: &World, c: u32) -> Option<&Searching> {
        front_walk(w, c)?.searching.as_ref()
    }

    /// Whether the front walk of `c` walks a path.
    fn walking(w: &World, c: u32) -> bool {
        front_walk(w, c).is_some_and(|k| k.moving)
    }

    /// The walk to a use spot at the front of `c`'s list once its path is walked.
    fn use_walk(w: &World, c: u32) -> Option<&ApproachMelee> {
        match steps(w, c).first()? {
            SubAction::ApproachMelee(step) if step.walk.moving => Some(step),
            _ => None,
        }
    }

    /// [`use_walk`], to be changed.
    fn use_walk_mut(w: &mut World, c: u32) -> Option<&mut ApproachMelee> {
        match &mut w.get_mut(c)?.sub_actions.entries_mut().first_mut()?.action {
            SubAction::ApproachMelee(step) if step.walk.moving => Some(step),
            _ => None,
        }
    }

    /// The walk to an object (sub-action 15) at the front of `c`'s list.
    fn follow_walk(w: &World, c: u32) -> Option<&ApproachRanged> {
        match steps(w, c).first()? {
            SubAction::ApproachRanged(step) => Some(step),
            _ => None,
        }
    }

    /// The talk on `c`'s list: its listener and whether its first run has waited.
    fn talk_step(w: &World, c: u32) -> Option<(u32, bool)> {
        steps(w, c).into_iter().find_map(|s| match s {
            SubAction::Talk { target, waited } => Some((*target, *waited)),
            _ => None,
        })
    }

    /// The point the turn to a point (sub-action 40) on `c`'s list faces.
    fn turn_point(w: &World, c: u32) -> Option<Vec3> {
        steps(w, c).into_iter().find_map(|s| match s {
            SubAction::Turn(Turning {
                toward: Toward::Point(p),
                ..
            }) => Some(*p),
            _ => None,
        })
    }

    /// Whether `c`'s move waits out its start's delay: its delay's wait at the front, the walk behind it.
    fn waiting_to_set_off(w: &World, c: u32) -> bool {
        matches!(
            steps(w, c)[..],
            [SubAction::Wait { .. }, SubAction::MoveToLocation(_), ..]
        )
    }

    /// The walk through places at the front of `c`'s list.
    fn points_walk(w: &World, c: u32) -> Option<&PointsWalk> {
        match steps(w, c).first()? {
            SubAction::MoveToMultiLocations(walk) => Some(walk),
            _ => None,
        }
    }

    /// An open walk grid of half-metre cells about the origin, its floor at height 0: 10 m by 10 m.
    fn open_ground() -> WalkGrid {
        WalkGrid::new(crate::ai::pathfinding::grid::Grid {
            columns: 20,
            rows: 20,
            cell_size: 0.5,
            base: Vec2::new(-5.0, -5.0),
            padding: 0.25,
            cells: vec![0; 400],
            heights: vec![0; 400],
            ..Default::default()
        })
    }

    /// The object's command step at `now` (seconds) over `grid`, its body `host`.
    fn step_on(w: &mut World, host: &mut Bare, c: u32, now: f32, grid: &mut WalkGrid) -> Outcome {
        let mut f = Functions::new(w);
        let mut cx = StepCx {
            f: &mut f,
            ctx: crate::ai::move_update::PathContext {
                data: None,
                scene: None,
                focus: None,
                safe_spot: &nowhere,
            },
            grid: Some(grid),
            object: c,
            now,
            frame_ms: 50.0,
            update_ms: 50.0,
        };
        step_commands(&mut cx, host)
    }

    /// A live creature at the origin (the [`Bare`] body's place) with a use of a new object of `kind` at `at` queued.
    fn using(kind: ObjectType, at: Vec3) -> (World, u32, u32) {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        set_health(&mut w, c, 10.0);
        let target = w.add(kind, "t", "t", area, at);
        w.add_command(
            c,
            CommandData {
                kind: crate::game::commands::USE_OBJECT,
                ints: vec![0],
                objects: vec![target],
                ..CommandData::default()
            },
        );
        events(&mut w);
        (w, c, target)
    }

    /// The use's walk steps over `grid` until its spot is set (the path found), at most 50 updates: the spot.
    fn use_spot_walked(w: &mut World, c: u32, grid: &mut WalkGrid) -> Option<Vec3> {
        let mut host = Bare::default();
        for i in 0..50 {
            step_on(w, &mut host, c, i as f32 * 0.05, grid);
            if let Some(u) = use_walk(w, c) {
                return Some(u.spot);
            }
            if w.finished(c) {
                return None;
            }
        }
        None
    }

    /// `CCObject::MeleeRingSpot` (0x0069A0E0): the use's walk goes to a waypoint's own position, x, y and z (+0x120..+0x128),
    /// its height the waypoint's own and not the ground's under it (the walk grid's floor is 0 here), the asker's place apart.
    #[test]
    fn melee_ring_spot_0x0069a0e0_a_use_walks_to_the_objects_own_position() {
        let at = Vec3::new(3.0, 2.0, 1.5);
        let (mut w, c, _) = using(ObjectType::Waypoint, at);
        let mut grid = open_ground();
        assert_eq!(use_spot_walked(&mut w, c, &mut grid), Some(at));
    }

    /// `CCObject::MeleeRingSpot` (0x0069A0E0) answers 1 always (0x0069A0F3 `MOV AL, 0x1`): a use of a waypoint over a walk
    /// grid is never COMMAND_FAILED_NO_SPACE_IN_MELEE_RING, where a placeable's own spot (slot 0x98, `CCPlaceable::MeleeRingSpot`
    /// 0x0074F240, none from this host) fails the use -5.
    #[test]
    fn melee_ring_spot_0x0069a0e0_a_use_of_a_waypoint_always_finds_its_spot() {
        // The waypoint's spot is found: the use goes on to its walk, the command not ended.
        let at = Vec3::new(3.0, 0.0, 0.0);
        let (mut w, c, _) = using(ObjectType::Waypoint, at);
        let mut grid = open_ground();
        step_on(&mut w, &mut Bare::default(), c, 0.0, &mut grid);
        assert!(!w.finished(c));
        // A placeable's spot is its own slot's, and none fails the use.
        let (mut w, c, p) = using(ObjectType::Placeable, at);
        w.get_mut(p).unwrap().state.insert("health", 1);
        step_on(&mut w, &mut Bare::default(), c, 0.0, &mut grid);
        w.advance_step();
        assert_eq!(
            ends(&mut w, c),
            [(crate::game::commands::USE_OBJECT, crate::game::swing::NO_SPACE)]
        );
    }

    /// `CCObject::MeleeRingSpot` (0x0069A0E0) is the base slot: a waypoint (health 1) answers its own position. An item, a
    /// trigger and a store have health -1, so `ApproachTargetValid` (0x007A59C0, dead not allowed) fails their walk -7 before
    /// any spot is asked ([`approach_melee_0x007aa560_a_dead_target_fails_minus_7`]).
    #[test]
    fn melee_ring_spot_0x0069a0e0_a_waypoint_walks_to_its_position() {
        let at = Vec3::new(-3.0, 2.5, 0.25);
        let (mut w, c, _) = using(ObjectType::Waypoint, at);
        let mut grid = open_ground();
        assert_eq!(use_spot_walked(&mut w, c, &mut grid), Some(at));
    }

    // `CSSubActionHandler::ApproachMelee` (0x007AA560) toward an object that is no creature (sub-action 4 of a use or of a move
    // to a placeable).

    /// The use's command ends of `c` after one more step.
    fn ended(w: &mut World, c: u32) -> Vec<(i32, i32)> {
        w.advance_step();
        ends(w, c)
    }

    /// 0x007AA5D3 `CALL ApproachTargetValid(target, creature, 0.0, 0)`, 0x007AA5DC `MOV EAX, 0xfffffff9`: a target whose health
    /// is at or below 0 (an item's, a trigger's and a store's -1, a placeable's 0) fails the walk -7 on its first run, nothing
    /// walked.
    #[test]
    fn approach_melee_0x007aa560_a_dead_target_fails_minus_7() {
        for kind in [
            ObjectType::Item,
            ObjectType::Trigger,
            ObjectType::Store,
            ObjectType::Placeable,
        ] {
            let (mut w, c, _) = using(kind, Vec3::new(3.0, 0.0, 0.0));
            let mut host = Bare {
                spot: Some(Vec2::new(2.0, 0.0)),
                ..Bare::default()
            };
            step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
            assert!(searching(&w, c).is_none() && use_walk(&w, c).is_none(), "{kind:?}");
            assert_eq!(
                ended(&mut w, c),
                [(
                    crate::game::commands::USE_OBJECT,
                    crate::game::combat::attack::TARGET_DESTROYED
                )],
                "{kind:?}"
            );
        }
    }

    /// ApproachTargetValid's area test (0x007A59F2): a target in another area than the walker fails -7 on the first run.
    #[test]
    fn approach_melee_0x007aa560_a_target_in_another_area_fails_minus_7() {
        let (mut w, c, p) = use_fixture(ObjectType::Creature, Vec3::new(3.0, 0.0, 0.0), |t| use_of(t, 0.0));
        w.get_mut(p).unwrap().area += 1;
        let mut host = Bare {
            spot: Some(Vec2::new(2.0, 0.0)),
            ..Bare::default()
        };
        step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
        assert_eq!(
            ended(&mut w, c),
            [(
                crate::game::commands::USE_OBJECT,
                crate::game::combat::attack::TARGET_DESTROYED
            )]
        );
    }

    /// A use of a live placeable at (3, 0) whose spot this host answers at (2, 0), stepped until its walk is under way: the
    /// world, the user, the placeable, the host, the grid and the time reached.
    fn use_walking() -> (World, u32, u32, Bare, WalkGrid, f32) {
        walking_to_placeable(|t| use_of(t, 0.0))
    }

    /// As [`use_walking`], the creature's command toward the placeable `command`'s.
    fn walking_to_placeable(command: impl Fn(u32) -> CommandData) -> (World, u32, u32, Bare, WalkGrid, f32) {
        let (mut w, c, p) = use_fixture(ObjectType::Creature, Vec3::new(3.0, 0.0, 0.0), command);
        let mut host = Bare {
            spot: Some(Vec2::new(2.0, 0.0)),
            ..Bare::default()
        };
        let mut grid = open_ground();
        let mut now = 0.0;
        while use_walk(&w, c).is_none() {
            assert!(now < 2.5 && !w.finished(c), "the walk begins");
            step_on(&mut w, &mut host, c, now, &mut grid);
            now += 0.05;
        }
        (w, c, p, host, grid, now)
    }

    /// The first run of a walk to an object that is no creature sets int 3 to 1500 (0x007AA71D) and vector 3 to the target's
    /// place (0x007AA6E6), which the walk keeps.
    #[test]
    fn approach_melee_0x007aa560_the_first_run_arms_the_spots_renewal() {
        let (w, c, _, _, _, _) = use_walking();
        let u = use_walk(&w, c).expect("the walk");
        assert_eq!(u.seen, Vec2::new(3.0, 0.0));
        assert!(u.renew_ms <= crate::game::approach::USE_SPOT_RENEW_MS && u.renew_ms > 0);
        assert_eq!(u.spot.xy(), Vec2::new(2.0, 0.0));
    }

    /// A later run (0x007AA684 `JNZ`) with EFFECT_FLAG_DISABLE_MOVEMENT (bit 0 of `GetEffectsFlags`, 0x007AA875) fails -8.
    #[test]
    fn approach_melee_0x007aa560_a_later_run_with_movement_disabled_fails_minus_8() {
        let (mut w, c, _, mut host, mut grid, now) = use_walking();
        w.get_mut(c).unwrap().effects.push(crate::game::effects::EffectData {
            flags: crate::game::combat::attack::swing::FLAG_MOVEMENT_DISABLED,
            ..crate::game::effects::EffectData::default()
        });
        step_on(&mut w, &mut host, c, now, &mut grid);
        assert!(use_walk(&w, c).is_none());
        assert_eq!(
            ended(&mut w, c),
            [(
                crate::game::commands::USE_OBJECT,
                crate::game::combat::attack::turn_toward::TURN_DISABLED
            )]
        );
    }

    /// A later run tests the target again (0x007AA5D3): a placeable dead since the walk began fails it -7.
    #[test]
    fn approach_melee_0x007aa560_a_later_run_fails_minus_7_for_a_target_dead_since() {
        let (mut w, c, p, mut host, mut grid, now) = use_walking();
        w.get_mut(p).unwrap().state.insert("health", 0);
        step_on(&mut w, &mut host, c, now, &mut grid);
        assert_eq!(
            ended(&mut w, c),
            [(
                crate::game::commands::USE_OBJECT,
                crate::game::combat::attack::TARGET_DESTROYED
            )]
        );
    }

    /// 0x007AA8DD..0x007AA92D, 0x007AA96E: once int 3 has run out the spot is asked again; none found fails -5.
    #[test]
    fn approach_melee_0x007aa560_a_spot_asked_again_and_not_found_fails_minus_5() {
        let (mut w, c, _, mut host, mut grid, now) = use_walking();
        use_walk_mut(&mut w, c).unwrap().renew_ms = 0;
        host.spot = None;
        step_on(&mut w, &mut host, c, now, &mut grid);
        assert_eq!(
            ended(&mut w, c),
            [(crate::game::commands::USE_OBJECT, crate::game::swing::NO_SPACE)]
        );
    }

    /// Data whose every placeable has a 20 m walk patch about it (for `CCCreature::PathBlocker` 0x006A7E10's cover test).
    struct Covering;

    impl crate::world::game::Data for Covering {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn walk_patch(&self, _: i32, _: i32) -> Option<crate::ai::pathfinding::placeable_patch::WalkPatch> {
            Some(crate::ai::pathfinding::placeable_patch::WalkPatch {
                columns: 20,
                rows: 20,
                cell: 1.0,
                base: Vec2::new(-9.5, -9.5),
                padding: 0.0,
                cells: vec![0; 400],
            })
        }
    }

    /// 0x007AA7D1..0x007AA862: the move update's -9 whose blocker (PathBlocker) is the use's own target asks the spot again
    /// with the retry argument and answers 0, the walk going on to it, on every such -9 (the spot behind barred again asks
    /// again), int 3 set to 1500 (0x007AA846); a retry that finds no spot fails -5 (0x007AA822).
    #[test]
    fn approach_melee_0x007aa560_a_path_barred_by_its_target_asks_the_spot_again_each_time() {
        // A wall of blocked cells across column 12 (x 1.25), its middle rows a shut door (kind 7), the placeable on the door.
        let barred = || {
            let mut g = open_ground();
            for row in 0..20 {
                g.set_kind(row, 12, if (9..=11).contains(&row) { 7 } else { 8 });
            }
            g
        };
        let run = |spot_on_retry: Option<Vec2>| {
            let (mut w, c, p) = use_fixture(ObjectType::Creature, Vec3::new(1.25, 0.25, 0.0), |t| use_of(t, 0.0));
            let mut host = Bare {
                spot: Some(Vec2::new(2.0, 0.25)),
                ..Bare::default()
            };
            let mut grid = barred();
            let mut retries = 0;
            for i in 0..60 {
                let mut f = Functions::new(&mut w);
                f.data = Some(&Covering);
                let mut cx = StepCx {
                    f: &mut f,
                    ctx: crate::ai::move_update::PathContext {
                        data: Some(&Covering),
                        scene: None,
                        focus: None,
                        safe_spot: &nowhere,
                    },
                    grid: Some(&mut grid),
                    object: c,
                    now: i as f32 * 0.05,
                    frame_ms: 50.0,
                    update_ms: 50.0,
                };
                step_commands(&mut cx, &mut host);
                let respot = match steps(&w, c).first() {
                    Some(SubAction::ApproachMelee(step)) => step
                        .walk
                        .searching
                        .as_ref()
                        .filter(|s| s.calls == 0 && s.kind == Search::Respot)
                        .map(|_| step.renew_ms),
                    _ => None,
                };
                if let Some(renew_ms) = respot {
                    assert_eq!(renew_ms, crate::game::approach::USE_SPOT_RENEW_MS);
                    retries += 1;
                    host.spot = spot_on_retry;
                }
                if w.finished(c) {
                    break;
                }
            }
            (w, c, p, retries)
        };
        let (mut w, c, p, retries) = run(Some(Vec2::new(2.0, 0.25)));
        assert_eq!(w.path_blockers.get(&c), Some(&p), "the target bars the path");
        assert!(retries >= 2, "asked again on each -9: {retries}");
        assert!(ended(&mut w, c).is_empty(), "the walk goes on");

        let (mut w, c, _, retries) = run(None);
        assert_eq!(retries, 1);
        assert_eq!(
            ended(&mut w, c),
            [(crate::game::commands::USE_OBJECT, crate::game::swing::NO_SPACE)]
        );
    }

    /// 0x007AA976..0x007AA9A4: a spot asked again more than 0.1 m from the walk's own is the new goal, searched afresh with
    /// no stop asked (flag 0 set), vector 3 the target's place; within 0.1 m nothing changes but int 3, back to 1500.
    #[test]
    fn approach_melee_0x007aa560_a_spot_asked_again_moves_the_goal_only_past_a_tenth() {
        let (mut w, c, _, mut host, mut grid, now) = use_walking();
        use_walk_mut(&mut w, c).unwrap().renew_ms = 0;
        host.spot = Some(Vec2::new(2.05, 0.0));
        step_on(&mut w, &mut host, c, now, &mut grid);
        assert!(searching(&w, c).is_none(), "no new search for 0.05 m");
        let u = use_walk(&w, c).expect("the walk goes on");
        assert_eq!(u.spot.xy(), Vec2::new(2.0, 0.0));
        assert_eq!(u.renew_ms, crate::game::approach::USE_SPOT_RENEW_MS);

        let (mut w, c, _, mut host, mut grid, now) = use_walking();
        use_walk_mut(&mut w, c).unwrap().renew_ms = 0;
        host.spot = Some(Vec2::new(2.0, 1.0));
        step_on(&mut w, &mut host, c, now, &mut grid);
        assert!(!w.finished(c));
        let goal = searching(&w, c)
            .map(|s| s.goal.xy())
            .or(use_walk(&w, c).map(|u| u.spot.xy()));
        assert_eq!(goal, Some(Vec2::new(2.0, 1.0)), "the new spot is the goal");
    }

    /// A move to the placeable `target` with float 5 `timeout`: sub-action 4 alone (`MoveToObjectStart` 0x00746F00), its data
    /// the command's.
    fn move_to_placeable(target: u32, timeout: f32) -> CommandData {
        CommandData {
            kind: MOVE_TO_OBJECT,
            ..use_of(target, timeout)
        }
    }

    /// 0x007AA713..0x007AA717 `JZ 0x007aa654`: the first run's ask of the spot (slot 0x98, 5th argument 0) that finds none
    /// fails the walk -5, before any weapon state is set.
    #[test]
    fn approach_melee_0x007aa560_a_first_run_that_finds_no_spot_fails_minus_5() {
        let (mut w, c, _) = use_fixture(ObjectType::Creature, Vec3::new(3.0, 0.0, 0.0), |t| use_of(t, 0.0));
        let mut host = Bare::default();
        step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
        assert!(host.weapon_modes.is_empty());
        assert_eq!(
            ended(&mut w, c),
            [(crate::game::commands::USE_OBJECT, crate::game::swing::NO_SPACE)]
        );
    }

    /// 0x007AA749..0x007AA74F: a first run whose walker slot 33 finds in reach (0.5 m from the placeable's centre) answers 1
    /// before `SetWeaponState` (0x007AA76E) and the move update: no weapon state, no search, the command done.
    #[test]
    fn approach_melee_0x007aa560_a_first_run_in_reach_answers_1_and_sets_no_weapon_state() {
        let (mut w, c, _) = use_fixture(ObjectType::Creature, Vec3::new(0.0, 0.5, 0.0), |t| {
            move_to_placeable(t, 0.0)
        });
        let mut host = Bare {
            spot: Some(Vec2::new(0.0, 0.25)),
            ..Bare::default()
        };
        step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
        assert!(host.weapon_modes.is_empty());
        assert!(searching(&w, c).is_none() && use_walk(&w, c).is_none());
        assert_eq!(ended(&mut w, c), [(MOVE_TO_OBJECT, SUCCESSFUL)]);
    }

    /// 0x007AA75D..0x007AA76E `SetWeaponState(creature, int 2, 1)`: a first run that walks sets the weapon state from the
    /// start's int 2 (`GetMovementMode` 0x00745250, stored at 0x00745A1B: 1 in combat, else 2 with no WeaponsDrawn), once; the
    /// later runs set none. Float 2 is 0 (0x007AA7A5): the band is the spot's alone.
    #[test]
    fn approach_melee_0x007aa560_a_first_run_that_walks_sets_the_weapon_state_from_int_2() {
        for (combat, mode) in [(false, 2), (true, 1)] {
            let (mut w, c, _) = use_fixture(ObjectType::Creature, Vec3::new(3.0, 0.0, 0.0), |t| use_of(t, 0.0));
            if combat {
                w.get_mut(c).unwrap().state.insert("combat_state", 1);
            }
            let mut host = Bare {
                spot: Some(Vec2::new(2.0, 0.0)),
                ..Bare::default()
            };
            let mut grid = open_ground();
            step_on(&mut w, &mut host, c, 0.0, &mut grid);
            assert_eq!(host.weapon_modes, [mode], "combat {combat}");
            let mut now = 0.05;
            while use_walk(&w, c).is_none() {
                assert!(now < 2.5 && !w.finished(c), "the walk begins");
                step_on(&mut w, &mut host, c, now, &mut grid);
                now += 0.05;
            }
            step_on(&mut w, &mut host, c, now, &mut grid);
            assert_eq!(host.weapon_modes, [mode], "the first run's alone");
            assert_eq!(
                front_walk(&w, c).and_then(|k| k.band).expect("the walk's band").float2,
                0.0
            );
        }
    }

    /// 0x007AA684 `JNZ 0x007aa86d`: the effects' flags are read on the later runs only; a first run with movement disabled
    /// goes on to its walk.
    #[test]
    fn approach_melee_0x007aa560_the_first_run_does_not_test_movement_disabled() {
        let (mut w, c, _) = use_fixture(ObjectType::Creature, Vec3::new(3.0, 0.0, 0.0), |t| use_of(t, 0.0));
        w.get_mut(c).unwrap().effects.push(crate::game::effects::EffectData {
            flags: crate::game::combat::attack::swing::FLAG_MOVEMENT_DISABLED,
            ..crate::game::effects::EffectData::default()
        });
        let mut host = Bare {
            spot: Some(Vec2::new(2.0, 0.0)),
            ..Bare::default()
        };
        step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
        assert!(w.get(c).unwrap().current.is_some(), "the command goes on");
        assert!(searching(&w, c).is_some() || use_walk(&w, c).is_some());
    }

    /// 0x007AA893..0x007AA8D7: on a later run toward a placeable that is no door, slot 33 at vector 1 answers 1 before the spot
    /// is asked again (int 3 run out, and no spot to find: the -5 of 0x007AA970 is not reached). A door (BaseType 1,
    /// 0x007AA8A9) is not asked: its run goes on to the ask and fails -5.
    #[test]
    fn approach_melee_0x007aa560_a_later_run_in_reach_answers_1_before_the_spot_is_asked_again() {
        for (door, status) in [(false, SUCCESSFUL), (true, crate::game::swing::NO_SPACE)] {
            let (mut w, c, p, mut host, mut grid, now) = walking_to_placeable(|t| move_to_placeable(t, 0.0));
            let o = w.get_mut(p).unwrap();
            // Within 1.0 of the walker, which stands at the origin.
            o.position = Vec3::new(0.5, 0.0, 0.0);
            if door {
                o.state.insert("base_type", 1);
            }
            use_walk_mut(&mut w, c).unwrap().renew_ms = 0;
            host.spot = None;
            step_on(&mut w, &mut host, c, now, &mut grid);
            assert_eq!(ended(&mut w, c), [(MOVE_TO_OBJECT, status)], "door {door}");
        }
    }

    /// 0x007AA8DD..0x007AA920: a later run takes the update's milliseconds (50 here) off int 3 and, with it not below 0 and
    /// the target where vector 3 has it, asks no spot: the walk goes on with what is left.
    #[test]
    fn approach_melee_0x007aa560_a_later_run_counts_int_3_down_and_asks_nothing() {
        let (mut w, c, _, mut host, mut grid, now) = use_walking();
        let left = use_walk(&w, c).unwrap().renew_ms;
        // No spot to find: an ask would fail the walk.
        host.spot = None;
        step_on(&mut w, &mut host, c, now, &mut grid);
        assert!(w.get(c).unwrap().current.is_some(), "nothing asked");
        assert_eq!(use_walk(&w, c).expect("the walk").renew_ms, left - 50);
    }

    /// 0x007AA90C..0x007AA92D: with int 3 not run out, a target moved from vector 3 (ApproachGoalMoved 0x007A50F0: the walker
    /// 3 m from it, so any move) has the spot asked again; none found fails -5.
    #[test]
    fn approach_melee_0x007aa560_a_target_moved_has_the_spot_asked_again() {
        let (mut w, c, p, mut host, mut grid, now) = use_walking();
        w.get_mut(p).unwrap().position = Vec3::new(3.0, 2.0, 0.0);
        host.spot = None;
        step_on(&mut w, &mut host, c, now, &mut grid);
        assert_eq!(
            ended(&mut w, c),
            [(crate::game::commands::USE_OBJECT, crate::game::swing::NO_SPACE)]
        );
    }

    /// 0x007AAA25..0x007AAA32: a later run whose countdown (float 5, a move to a placeable's) has run out fails -10, also on
    /// the run that takes a new spot as its goal (the timeout follows SetApproachGoal 0x007AA9BD).
    #[test]
    fn approach_melee_0x007aa560_a_later_run_out_of_time_fails_minus_10() {
        for regoals in [false, true] {
            let (mut w, c, _, mut host, mut grid, now) = walking_to_placeable(|t| move_to_placeable(t, 5.0));
            host.carrying
                .approach_timer
                .as_mut()
                .expect("the countdown")
                .countdown_ms = 0;
            if regoals {
                use_walk_mut(&mut w, c).unwrap().renew_ms = 0;
                host.spot = Some(Vec2::new(2.0, 1.0));
            }
            step_on(&mut w, &mut host, c, now, &mut grid);
            assert_eq!(
                ended(&mut w, c),
                [(MOVE_TO_OBJECT, crate::game::approach::TIMEOUT)],
                "regoals {regoals}"
            );
        }
    }

    /// 0x007AAA40..0x007AAA44: an answer of the move update that is no -9 barred by the target is the sub-action's as it
    /// stands: a walker that stands (this body never moves) is failed by the update's standing count, -4
    /// (COMMAND_FAILED_INVALID_PATH), the spot's re-asks changing nothing.
    #[test]
    fn approach_melee_0x007aa560_the_move_updates_failure_is_its_answer() {
        /// COMMAND_FAILED_INVALID_PATH, the move update's answer for a walker stood too long (0x007A9130).
        const INVALID_PATH: i32 = -4;
        let (mut w, c, _, mut host, mut grid, mut now) = use_walking();
        // The standing count runs above AI level 1 only (0x007A97DA).
        w.get_mut(c).unwrap().state.insert("ai_level", 3);
        while w.get(c).unwrap().current.is_some() {
            assert!(now < 10.0, "the standing count ends the walk");
            step_on(&mut w, &mut host, c, now, &mut grid);
            now += 0.05;
        }
        assert_eq!(ended(&mut w, c), [(crate::game::commands::USE_OBJECT, INVALID_PATH)]);
    }

    // `Commands::UseObjectStart` (0x00745920): for a creature, sub-action 4 (the walk to the use spot) on fresh data, then
    // sub-action 21 (the use) on a copy of the command's; for anything else sub-action 21 alone.

    /// A placeable that can be used (alive, its state's actions the default 0) at `at`, and `user` of `kind` at the origin
    /// (the [`Bare`] body's place) with `command` toward it queued.
    fn use_fixture(kind: ObjectType, at: Vec3, command: impl Fn(u32) -> CommandData) -> (World, u32, u32) {
        let (mut w, area) = world();
        let user = w.add(kind, "u", "u", area, Vec3::ZERO);
        set_health(&mut w, user, 10.0);
        let target = w.add(ObjectType::Placeable, "p", "p", area, at);
        w.get_mut(target).unwrap().state.insert("health", 1);
        w.add_command(user, command(target));
        events(&mut w);
        (w, user, target)
    }

    /// A use of `target` with action 0 and float 5 `timeout`.
    fn use_of(target: u32, timeout: f32) -> CommandData {
        CommandData {
            kind: crate::game::commands::USE_OBJECT,
            ints: vec![0],
            floats: vec![0.0, 0.0, 0.0, 0.0, 0.0, timeout],
            objects: vec![target],
            ..CommandData::default()
        }
    }

    /// 0x00745970..0x00745A2B: a creature's use is sub-action 4 toward object 0 with floats 0 and 1 both 0: a walk to the
    /// target's use spot whose band is nothing about it (float 2 0), the use following its arrival.
    #[test]
    fn use_object_start_0x00745920_walks_a_creature_to_the_use_spot_with_no_band() {
        let at = Vec3::new(3.0, 0.0, 0.0);
        let (mut w, c, target) = using(ObjectType::Waypoint, at);
        let mut grid = open_ground();
        let mut host = Bare::default();
        let mut walking = None;
        for i in 0..50 {
            step_on(&mut w, &mut host, c, i as f32 * 0.05, &mut grid);
            if let Some(u) = use_walk(&w, c).cloned() {
                walking = Some(u);
                break;
            }
        }
        let walk = walking.expect("a walk to the spot");
        assert_eq!((walk.target, walk.spot), (target, at));
        assert!(
            matches!(steps(&w, c)[..], [SubAction::ApproachMelee(_), SubAction::UseObject { target: used }] if *used == target),
            "the use follows the walk"
        );
        let band = front_walk(&w, c).and_then(|k| k.band).expect("the walk's band");
        assert_eq!((band.goal, band.float2), (at.xy(), 0.0));
        assert!(!w.finished(c), "the use waits for the walk");
    }

    /// 0x007459C8 `SetFlag(1, 1)` on the walk's data: a use's walk runs.
    #[test]
    fn use_object_start_0x00745920_sets_the_run_flag_of_its_walk() {
        assert!(crate::game::performing::run_flag(&use_of(1, 0.0)));
    }

    /// 0x007459D3 `SetFlag(2, 1)` on the walk's data: the move update's walk part (`GetFlag(2)` at 0x007A93F6, `JNZ
    /// 0x007a9482`) does not ask `IsWithinCombatApproachRange` (0x006A8380) and clears the move target (`ClearMoveTarget`
    /// 0x00742D30): a fighter walking to use an object beside its attack target, where the range would answer the target,
    /// keeps no move target.
    #[test]
    fn use_object_start_0x00745920_a_uses_walk_takes_no_move_target() {
        let at = Vec3::new(1.2, 0.0, 0.0);
        let (mut w, c, _) = using(ObjectType::Waypoint, at);
        let area = w.get(c).unwrap().area;
        let foe = w.add(ObjectType::Creature, "foe", "", area, Vec3::new(0.0, 1.0, 0.0));
        w.get_mut(c).unwrap().creature.attack_target = Some(foe);
        w.get_mut(c).unwrap().state.insert("combat_state", 1);
        let mut grid = open_ground();
        let mut host = Bare {
            strafes: true,
            ..Bare::default()
        };
        let mut now = 0.0;
        while use_walk(&w, c).is_none() {
            assert!(now < 2.5 && !w.finished(c), "the walk begins");
            step_on(&mut w, &mut host, c, now, &mut grid);
            now += 0.05;
        }
        assert_eq!(
            crate::ai::strafe::within_approach_range(&Functions::new(&mut w), c, at, false, false),
            Some(foe),
            "the range would answer the target"
        );
        host.controller.move_target = Some(foe);
        step_on(&mut w, &mut host, c, now, &mut grid);
        assert!(!w.finished(c), "the walk is under way");
        assert_eq!(host.controller.move_target, None);
    }

    /// 0x0074597A..0x00745A02: the walk's float 3 is the user's PersonalSpace (its slot 0x9C, `CCCreature::PersonalSpace`
    /// 0x006A21A0), the radius `ApproachMelee` asks the placeable's use spot with (its slot 0x98 at 0x007AA64E).
    #[test]
    fn use_object_start_0x00745920_asks_the_use_spot_with_the_users_personal_space() {
        let (mut w, c, _) = use_fixture(ObjectType::Creature, Vec3::new(3.0, 0.0, 0.0), |t| use_of(t, 0.0));
        let mut host = Bare {
            spot: Some(Vec2::new(2.0, 0.0)),
            ..Bare::default()
        };
        step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
        let space = crate::game::combat::attack::reach::per_space(&Functions::new(&mut w), c);
        assert_eq!(host.asked_radius.get(), Some(space));
    }

    /// 0x007459A5: the use's walk is made on fresh data (`CDataArrays::CDataArrays`), its float 5 never set, so a use's walk
    /// arms no countdown (`ApproachMelee` 0x007AA6A8) whatever the command's float 5; a move to a placeable
    /// (`MoveToObjectStart` 0x00746F00) walks on a copy of its command's data and keeps it.
    #[test]
    fn use_object_start_0x00745920_a_uses_walk_never_times_out() {
        let at = Vec3::new(3.0, 0.0, 0.0);
        let spot = Some(Vec2::new(2.0, 0.0));
        let (mut w, c, _) = use_fixture(ObjectType::Creature, at, |t| use_of(t, 1.0));
        let mut host = Bare {
            spot,
            ..Bare::default()
        };
        step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
        assert!(!w.finished(c), "the walk is under way");
        assert!(!host.carrying.approach_timer.is_some(), "a use's walk has no countdown");

        let move_to = |t: u32| CommandData {
            kind: crate::game::commands::MOVE_TO_OBJECT,
            ..use_of(t, 1.0)
        };
        let (mut w, c, _) = use_fixture(ObjectType::Creature, at, move_to);
        let mut host = Bare {
            spot,
            ..Bare::default()
        };
        step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
        assert!(!w.finished(c), "the walk is under way");
        assert!(
            host.carrying.approach_timer.is_some(),
            "a move to a placeable keeps its float 5"
        );
    }

    // `Commands::MoveToObjectStart` (0x00746F00): for a creature whose target is there, sub-action 4 (a placeable's use spot
    // walk) or 15 (the ranged approach) on a copy of the command's data, byte +4 0; else no sub-action at all.

    /// A move to `target` within float 0 `range`, float 5 `timeout`.
    fn move_to_object(target: u32, range: f32, timeout: f32) -> CommandData {
        CommandData {
            kind: MOVE_TO_OBJECT,
            floats: vec![range, 0.0, 0.0, 0.0, 0.0, timeout],
            objects: vec![target],
            ..CommandData::default()
        }
    }

    /// 0x00746F42 `JZ 0x007470b9`: a mover whose creature cast (slot 0x10) is null adds no sub-action, so the command ends
    /// with COMMAND_RESULT_SUCCESS (`StepCommands` 0x0073D320), nothing walked.
    #[test]
    fn move_to_object_start_0x00746f00_a_non_creature_adds_nothing_and_succeeds() {
        let at = Vec3::new(3.0, 0.0, 0.0);
        let (mut w, c, _) = use_fixture(ObjectType::Placeable, at, |t| move_to_object(t, 1.0, 0.0));
        let mut host = Bare {
            spot: Some(Vec2::new(2.0, 0.0)),
            ..Bare::default()
        };
        step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
        assert!(use_walk(&w, c).is_none() && searching(&w, c).is_none(), "no walk");
        assert!(follow_walk(&w, c).is_none(), "no approach");
        w.advance_step();
        assert_eq!(ends(&mut w, c), [(MOVE_TO_OBJECT, SUCCESSFUL)]);
    }

    /// 0x00747082 `JZ 0x007470d9`: an object 0 that names no object (`GetObjectById` 0x005D5BE0 null) adds no sub-action, and
    /// the command with none ends with COMMAND_RESULT_SUCCESS.
    #[test]
    fn move_to_object_start_0x00746f00_a_target_not_there_adds_nothing_and_succeeds() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        set_health(&mut w, c, 10.0);
        w.add_command(c, move_to_object(9999, 1.0, 0.0));
        events(&mut w);
        let mut host = Bare::default();
        step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
        assert!(searching(&w, c).is_none() && follow_walk(&w, c).is_none(), "no walk");
        w.advance_step();
        assert_eq!(ends(&mut w, c), [(MOVE_TO_OBJECT, SUCCESSFUL)]);
    }

    /// 0x0074709A `PUSH 0x4`: a target whose placeable cast (slot 0x24) is not null gets sub-action 4, the walk to its use
    /// spot, and no sub-action 21 after it: the walk uses nothing.
    #[test]
    fn move_to_object_start_0x00746f00_walks_to_a_placeables_use_spot_without_using_it() {
        let at = Vec3::new(3.0, 0.0, 0.0);
        let (mut w, c, target) = use_fixture(ObjectType::Creature, at, |t| move_to_object(t, 1.0, 0.0));
        let mut host = Bare {
            spot: Some(Vec2::new(2.0, 0.0)),
            ..Bare::default()
        };
        let mut grid = open_ground();
        let mut walking = None;
        for i in 0..50 {
            step_on(&mut w, &mut host, c, i as f32 * 0.05, &mut grid);
            if let Some(u) = use_walk(&w, c).cloned() {
                walking = Some(u);
                break;
            }
        }
        let walk = walking.expect("a walk to the use spot");
        assert_eq!(walk.target, target);
        assert!(
            !steps(&w, c).iter().any(|s| matches!(s, SubAction::UseObject { .. })),
            "no use follows the walk"
        );
        assert!(follow_walk(&w, c).is_none(), "not the ranged approach");
    }

    /// 0x0074709A: a creature already in reach of the placeable ends the walk at once (ApproachMelee's answer 1), and with no
    /// sub-action 21 no EVENT_TYPE_USE is queued: the move succeeds, nothing used.
    #[test]
    fn move_to_object_start_0x00746f00_in_reach_of_a_placeable_succeeds_using_nothing() {
        let (mut w, c, _) = use_fixture(ObjectType::Creature, Vec3::new(0.0, 0.5, 0.0), |t| {
            move_to_object(t, 1.0, 0.0)
        });
        let mut host = Bare::default();
        step(&mut w, &mut host, c, 0.0);
        w.advance_step();
        let all = events(&mut w);
        assert!(all.iter().all(|e| e.1 != 14), "no EVENT_TYPE_USE");
        let ended: Vec<_> = all
            .iter()
            .filter(|e| e.0 == c && e.1 == COMMAND_COMPLETE)
            .map(|e| (e.3[0], e.3[1]))
            .collect();
        assert_eq!(ended, [(MOVE_TO_OBJECT, SUCCESSFUL)]);
    }

    /// 0x0074709E `PUSH 0xF`: a target that is no placeable (slot 0x24 null) gets sub-action 15, the ranged approach that
    /// follows it within float 0's range, not a use spot's walk.
    #[test]
    fn move_to_object_start_0x00746f00_approaches_a_creature_within_range() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        set_health(&mut w, c, 10.0);
        let target = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        set_health(&mut w, target, 10.0);
        w.add_command(c, move_to_object(target, 1.0, 0.0));
        events(&mut w);
        let mut host = Bare {
            spot: Some(Vec2::new(2.0, 0.0)),
            ..Bare::default()
        };
        step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
        assert!(!w.finished(c), "the approach is under way");
        let follow = follow_walk(&w, c).expect("the ranged approach");
        assert_eq!((follow.target, follow.range), (target, (1.0, 0.0)));
        assert!(use_walk(&w, c).is_none(), "no use spot's walk");
        assert!(
            searching(&w, c).is_none_or(|s| s.kind == Search::First),
            "a walk's first search"
        );
    }

    /// 0x0074703F `CDataArrays_copy` of the command's data: a move to a placeable keeps the command's float 5, its walk timed
    /// by it (`ApproachMelee` 0x007AA6A8), and one with float 5 at 0 has no countdown.
    #[test]
    fn move_to_object_start_0x00746f00_walks_on_a_copy_of_the_commands_data() {
        let at = Vec3::new(3.0, 0.0, 0.0);
        for (timeout, timed) in [(1.0, true), (0.0, false)] {
            let (mut w, c, _) = use_fixture(ObjectType::Creature, at, |t| move_to_object(t, 1.0, timeout));
            let mut host = Bare {
                spot: Some(Vec2::new(2.0, 0.0)),
                ..Bare::default()
            };
            step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
            assert!(!w.finished(c), "the walk is under way");
            assert_eq!(host.carrying.approach_timer.is_some(), timed, "float 5 {timeout}");
        }
    }

    /// 0x00747093 `PUSH 0x0`: the sub-action's byte +4 is 0, so a soft clear (`ClearCurrentCommand` without the hard flag)
    /// ends the move under way as cleared, to a creature or to a placeable.
    #[test]
    fn move_to_object_start_0x00746f00_gives_way_to_a_soft_clear() {
        let at = Vec3::new(3.0, 0.0, 0.0);
        let (mut w, c, _) = use_fixture(ObjectType::Creature, at, |t| move_to_object(t, 1.0, 0.0));
        let mut host = Bare {
            spot: Some(Vec2::new(2.0, 0.0)),
            ..Bare::default()
        };
        step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
        assert!(!w.finished(c), "the walk is under way");
        assert!(w.clear_current_command(c, false, false), "a soft clear ends it");
        assert_eq!(ends(&mut w, c), [(MOVE_TO_OBJECT, crate::game::commands::CLEARED)]);

        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        set_health(&mut w, c, 10.0);
        let target = creature(&mut w, area, 0, at);
        set_health(&mut w, target, 10.0);
        w.add_command(c, move_to_object(target, 1.0, 0.0));
        events(&mut w);
        let mut host = Bare::default();
        step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
        assert!(!w.finished(c), "the approach is under way");
        assert!(w.clear_current_command(c, false, false), "a soft clear ends it");
        assert_eq!(ends(&mut w, c), [(MOVE_TO_OBJECT, crate::game::commands::CLEARED)]);
    }

    /// 0x00745A30..0x00745A6C: sub-action 21 follows the walk on a copy of the command's data: a creature already within
    /// reach of the placeable (within 1.0 of its centre) uses it at once with the command's action, EVENT_TYPE_USE queued
    /// to it, and the command is done.
    #[test]
    fn use_object_start_0x00745920_a_creature_within_reach_uses_the_target() {
        let (mut w, c, target) = use_fixture(ObjectType::Creature, Vec3::new(0.0, 0.5, 0.0), |t| use_of(t, 0.0));
        let mut host = Bare::default();
        step(&mut w, &mut host, c, 0.0);
        assert!(use_walk(&w, c).is_none() && searching(&w, c).is_none(), "no walk");
        assert_eq!(uses(&mut w), 1);
        assert_eq!(
            w.get(target)
                .unwrap()
                .state
                .get(crate::world::objects::PLACEABLE_ACTION),
            Some(&0)
        );
        assert!(w.finished(c));
    }

    /// 0x0074596A `JZ 0x00745a30`: a user whose creature cast (slot 0x10) is null gets no walk, only sub-action 21: the
    /// placeable is used from where the user stands, however far, and the command ends in success at the next step.
    #[test]
    fn use_object_start_0x00745920_a_user_not_a_creature_uses_the_target_without_a_walk() {
        let (mut w, p, _) = use_fixture(ObjectType::Placeable, Vec3::new(4.0, 0.0, 0.0), |t| use_of(t, 0.0));
        let mut host = Bare::default();
        step_on(&mut w, &mut host, p, 0.0, &mut open_ground());
        assert!(use_walk(&w, p).is_none() && searching(&w, p).is_none(), "no walk");
        assert_eq!(uses(&mut w), 1);
        assert!(w.finished(p));
        assert!(ends(&mut w, p).is_empty(), "not ended in its own step");
        w.advance_step();
        assert_eq!(ends(&mut w, p), [(crate::game::commands::USE_OBJECT, SUCCESSFUL)]);
    }

    /// 0x00745A71 `MOV EAX, 1`: the start answers 1 for any user, a creature's walk or a placeable's use: the command goes
    /// on as its sub-actions say, nothing ended by the start.
    #[test]
    fn use_object_start_0x00745920_answers_one_for_any_user() {
        for kind in [ObjectType::Creature, ObjectType::Placeable] {
            let (mut w, u, _) = use_fixture(kind, Vec3::new(3.0, 0.0, 0.0), |t| use_of(t, 0.0));
            let mut host = Bare {
                spot: Some(Vec2::new(2.0, 0.0)),
                ..Bare::default()
            };
            assert_eq!(
                step_on(&mut w, &mut host, u, 0.0, &mut open_ground()),
                Outcome::Done,
                "{kind:?}"
            );
            assert!(ends(&mut w, u).is_empty(), "{kind:?}: not ended by its start");
        }
    }

    // `Commands::MoveToLocationStart` (0x00745630): for a creature, sub-actions 36 (the wait of int 0 ms), 14 (the walk, on a
    // copy of the command's data) and 42 (the turn to vector 1), then +0x421 = 1 where flag 10 is set.

    /// A move to a location at the creature's own place (the origin), its location's orientation vector `way`, `delay` ms
    /// before it sets off ([`crate::game::party::follow::MOVE_DELAY`]) and `flags` set.
    fn move_here(way: Vec3, delay: i32, flags: &[usize]) -> CommandData {
        let mut command = CommandData {
            kind: crate::game::commands::MOVE_TO_LOCATION,
            ints: vec![0; crate::game::party::follow::MOVE_DELAY + 1],
            location: Some(crate::game::commands::Location {
                position: Vec3::ZERO,
                orientation: Some(way),
                ..crate::game::commands::Location::default()
            }),
            ..CommandData::default()
        };
        command.ints[crate::game::party::follow::MOVE_DELAY] = delay;
        for &flag in flags {
            command.set_flag(flag, true);
        }
        command
    }

    /// A live creature at the origin with `command` queued.
    fn mover(command: CommandData) -> (World, u32) {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        set_health(&mut w, c, 10.0);
        w.add_command(c, command);
        events(&mut w);
        (w, c)
    }

    /// 0x00745661..0x00745669: an object whose creature cast is null (a placeable) gets no sub-action, so its move ends in
    /// success at the next step having done nothing, and flag 10 marks no deactivation (0x00745780 is not reached).
    #[test]
    fn move_to_location_start_0x00745630_adds_nothing_for_an_object_not_a_creature() {
        let (mut w, area) = world();
        let p = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "p",
            "p",
            area,
            Vec3::ZERO,
        );
        w.add_command(p, move_here(Vec3::X, 0, &[crate::game::commands::FLAG_DEACTIVATE]));
        events(&mut w);
        assert!(w.start_next(p, None).is_none(), "nothing to carry out");
        assert!(w.finished(p));
        assert!(!w.get(p).unwrap().deactivating);
        assert!(ends(&mut w, p).is_empty(), "not ended in its own step");
        w.advance_step();
        assert_eq!(ends(&mut w, p), [(crate::game::commands::MOVE_TO_LOCATION, SUCCESSFUL)]);
    }

    /// A Fly command to `position` turned to `toward` (its vector 1), its flag 0 (skip the straight-walk test) as given.
    fn fly_to(position: Vec3, toward: Vec3, skip_walk_test: bool) -> CommandData {
        CommandData {
            kind: crate::game::commands::FLY,
            flags: vec![skip_walk_test],
            location: Some(crate::game::commands::Location {
                position,
                orientation: Some(toward),
                ..crate::game::commands::Location::default()
            }),
            ..CommandData::default()
        }
    }

    /// A live creature at the origin facing +y with `command` queued.
    fn flier(command: CommandData) -> (World, u32) {
        let (mut w, c) = mover(command);
        w.get_mut(c).unwrap().orientation = Vec3::Y;
        (w, c)
    }

    /// `Commands::FlyStart` (0x00742C30): an object whose creature cast (slot +0x10) is null answers 0 with no sub-action (JZ
    /// at 0x00742C60), so the flight ends in success at the next step, the object not moved nor its controller touched.
    #[test]
    fn fly_start_0x00742c30_adds_nothing_for_an_object_not_a_creature() {
        let (mut w, area) = world();
        let p = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "p",
            "p",
            area,
            Vec3::ZERO,
        );
        w.add_command(p, fly_to(Vec3::new(0.0, 5.0, 0.0), Vec3::Y, true));
        events(&mut w);
        step(&mut w, &mut Bare::default(), p, 0.0);
        assert!(w.finished(p));
        assert_eq!(w.get(p).unwrap().position, Vec3::ZERO);
        assert!(
            !w.get(p)
                .unwrap()
                .state
                .contains_key(crate::ai::movement::MANUAL_PLACEMENT)
        );
        w.advance_step();
        assert_eq!(ends(&mut w, p), [(crate::game::commands::FLY, SUCCESSFUL)]);
    }

    /// `Commands::FlyStart` (0x00742C30): a creature's flight is sub-action 47 of the command's data (0x00742C86, 0x00742CA2)
    /// toward its vector 0: a point 5 m off is flown, the command under way for the clip's step; one where the creature stands,
    /// facing the command's orientation, is done in success at once.
    #[test]
    fn fly_start_0x00742c30_flies_a_creature_to_the_commands_point() {
        let (mut w, c) = flier(fly_to(Vec3::new(0.0, 5.0, 0.0), Vec3::Y, true));
        let mut host = Bare::default();
        step(&mut w, &mut host, c, 2.0);
        assert!(!w.finished(c), "the flight plays");
        assert_eq!(host.carrying.until, Some(2.0));
        assert!(
            w.get(c)
                .unwrap()
                .state
                .contains_key(crate::ai::movement::MANUAL_PLACEMENT)
        );

        let (mut w, c) = flier(fly_to(Vec3::ZERO, Vec3::Y, true));
        step(&mut w, &mut Bare::default(), c, 0.0);
        assert!(w.finished(c));
        w.advance_step();
        assert_eq!(ends(&mut w, c), [(crate::game::commands::FLY, SUCCESSFUL)]);
    }

    /// `Commands::FlyStart` (0x00742C30) copies the command's data whole (`CDataArrays_copy` 0x00A5B4A0 at 0x00742C86): its
    /// flag 0 and vector 1 are the sub-action's. With flag 0 clear and no straight way (no walk grid), the flight fails with -4;
    /// with flag 0 set it plays; over open ground with flag 0 clear it plays. At the creature's own point but turned away from
    /// its vector 1, it is not done: it turns.
    #[test]
    fn fly_start_0x00742c30_gives_the_sub_action_the_commands_flag_0_and_orientation() {
        let to = Vec3::new(0.0, 3.0, 0.0);
        // A failure ends the command in its own step (`World::complete`, 0x0073D3C3): none is left current.
        let (mut w, c) = flier(fly_to(to, Vec3::Y, false));
        step(&mut w, &mut Bare::default(), c, 0.0);
        assert!(w.get(c).unwrap().current.is_none());
        assert_eq!(ends(&mut w, c), [(crate::game::commands::FLY, -4)]);

        let (mut w, c) = flier(fly_to(to, Vec3::Y, true));
        step(&mut w, &mut Bare::default(), c, 0.0);
        assert!(!w.finished(c), "flag 0 set: no walk test");

        let (mut w, c) = flier(fly_to(to, Vec3::Y, false));
        step_on(&mut w, &mut Bare::default(), c, 0.0, &mut open_ground());
        assert!(!w.finished(c), "a straight way: the flight plays");

        let (mut w, c) = flier(fly_to(Vec3::ZERO, Vec3::X, true));
        step(&mut w, &mut Bare::default(), c, 0.0);
        assert!(!w.finished(c), "turned away from vector 1: the turn plays");
    }

    /// `Commands::FlyStart` (0x00742C30) answers 1 whatever the place: the flight's end is its sub-action's (`Fly` 0x007A2B60).
    /// A point past the reach (30 m) fails the command with -4.
    #[test]
    fn fly_start_0x00742c30_leaves_the_end_to_the_sub_action() {
        let far = Vec3::new(0.0, FLY_MAX_DISTANCE + 1.0, 0.0);
        let (mut w, c) = flier(fly_to(far, Vec3::Y, true));
        step(&mut w, &mut Bare::default(), c, 0.0);
        // A failure ends the command in its own step (`World::complete`, 0x0073D3C3): none is left current.
        assert!(w.get(c).unwrap().current.is_none());
        assert_eq!(ends(&mut w, c), [(crate::game::commands::FLY, -4)]);
    }

    /// Sub-action 36 first (`PUSH 0x24` at 0x007456B5, its int 0 the command's int 0): a move with a delay does not walk until
    /// the delay is out; one with none walks in the step it starts (here with no grid its search fails at once).
    #[test]
    fn move_to_location_start_0x00745630_waits_out_the_delay_before_the_walk() {
        let (mut w, c) = mover(move_here(Vec3::X, 300, &[]));
        let mut host = Bare::default();
        step(&mut w, &mut host, c, 10.0);
        assert!(waiting_to_set_off(&w, c), "the walk put off");
        let length = w.get(c).unwrap().sub_actions.entries()[0].length_ms;
        assert_eq!(length, 300, "the wait's length, its int 0");
        step(&mut w, &mut host, c, 10.2);
        assert!(waiting_to_set_off(&w, c), "still waiting");
        assert_eq!(
            w.under_way(c).map(|q| q.kind),
            Some(crate::game::commands::MOVE_TO_LOCATION)
        );
        assert!(ends(&mut w, c).is_empty());

        // A place off the creature's own, which sub-action 14's first run would find arrived (0x007A9B53).
        let (mut w, c) = mover(move_to(Vec3::new(3.0, 0.0, 0.0), &[]));
        let mut host = Bare::default();
        step(&mut w, &mut host, c, 10.0);
        assert!(!waiting_to_set_off(&w, c));
        assert!(w.under_way(c).is_none(), "the walk ran in the start's step");
    }

    // `CSSubActionHandler::MoveToLocation` (0x007A99B0), sub-action 14 of a move to a location, its first run in the start's
    // own step.

    /// A move to `at` with the zero orientation vector (no turn follows, as `QueueMoveToLocation`'s moves), no delay and the
    /// floats given (float 0 the most, float 1 the least).
    fn move_to(at: Vec3, floats: &[f32]) -> CommandData {
        let mut command = move_here(Vec3::ZERO, 0, &[]);
        command.location = Some(
            crate::game::commands::Location {
                position: at,
                ..crate::game::commands::Location::default()
            }
            .unoriented(),
        );
        command.floats = floats.to_vec();
        command
    }

    /// The abilities table with every mode's `AutoCancel` bit 0 set and its `BlendTree` `t<mode>`, and the ground's height
    /// as given.
    struct Modes {
        ground: Option<f32>,
    }

    impl crate::world::game::Data for Modes {
        fn m2da_int(&self, table: i32, column: &str, _: i32, _: &str) -> Option<i32> {
            (table == crate::TABLE_ABILITIES && column == "AutoCancel").then_some(1)
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            (table == crate::TABLE_ABILITIES && column == "BlendTree").then(|| format!("t{row}"))
        }
        fn ground_height(&self, _: Vec3) -> Option<f32> {
            self.ground
        }
    }

    /// The object's command step at `now` with the install's data `data`, over `grid` where there is one.
    fn step_with<'a>(
        w: &'a mut World,
        host: &mut Bare,
        c: u32,
        now: f32,
        grid: Option<&'a mut WalkGrid>,
        data: &'a dyn crate::world::game::Data,
    ) -> Outcome {
        let mut f = Functions::new(w);
        f.data = Some(data);
        let mut cx = StepCx {
            f: &mut f,
            ctx: crate::ai::move_update::PathContext {
                data: Some(data),
                scene: None,
                focus: None,
                safe_spot: &nowhere,
            },
            grid,
            object: c,
            now,
            frame_ms: 50.0,
            update_ms: 50.0,
        };
        step_commands(&mut cx, host)
    }

    /// The COMMAND_COMPLETEs of this step and the next: a failure ends the command in its own step, a success at the next.
    fn ends_by_next(w: &mut World, c: u32) -> Vec<(i32, i32)> {
        let mut all = ends(w, c);
        w.advance_step();
        all.extend(ends(w, c));
        all
    }

    /// A live creature at the origin with a move to `at` of `floats` queued and auto-cancel mode 5 on.
    fn moder(at: Vec3, floats: &[f32]) -> (World, u32) {
        let (mut w, c) = mover(move_to(at, floats));
        w.get_mut(c).unwrap().creature.modal = vec![5];
        (w, c)
    }

    /// The trees the creature's modes were switched off with since last asked: the modes cancelled.
    fn cancelled(w: &mut World, c: u32) -> Vec<String> {
        std::mem::take(&mut w.get_mut(c).unwrap().creature.blend_tree_changes)
            .into_iter()
            .map(|t| t.tree)
            .collect()
    }

    /// 0x007A9B53..0x007A9B66: a creature already within float 0 + 0.05 of vector 0 (`WithinBand` 0x007A3090) answers 1 on the
    /// first run: no search, no walk, and the move ends in success.
    #[test]
    fn move_to_location_0x007a99b0_a_creature_in_the_band_has_arrived_without_a_walk() {
        for (at, floats) in [
            (Vec3::new(0.04, 0.0, 0.0), vec![]),
            (Vec3::new(3.0, 0.0, 0.0), vec![3.0]),
            (Vec3::new(0.0, 2.04, 0.0), vec![2.0, 1.0]),
        ] {
            let (mut w, c) = mover(move_to(at, &floats));
            let mut host = Bare::default();
            step(&mut w, &mut host, c, 0.0);
            assert!(searching(&w, c).is_none(), "{at:?}: no search");
            assert!(!walking(&w, c), "{at:?}: no walk");
            assert!(host.controller.path.is_empty(), "{at:?}");
            assert_eq!(
                ends_by_next(&mut w, c),
                [(crate::game::commands::MOVE_TO_LOCATION, SUCCESSFUL)],
                "{at:?}"
            );
        }
    }

    /// The band's bounds are WithinBand's (0x007A3090): out past float 0 + 0.05, or nearer than float 1 - 0.05, the first run
    /// goes on to the move update; with no walk grid its search finds no way and the move does not end in success.
    #[test]
    fn move_to_location_0x007a99b0_a_creature_outside_the_band_searches() {
        for (at, floats) in [
            (Vec3::new(0.06, 0.0, 0.0), vec![]),
            (Vec3::new(1.2, 0.0, 0.0), vec![1.0]),
            (Vec3::new(0.5, 0.0, 0.0), vec![3.0, 1.0]),
        ] {
            let (mut w, c) = mover(move_to(at, &floats));
            step(&mut w, &mut Bare::default(), c, 0.0);
            let ended = ends_by_next(&mut w, c);
            assert_eq!(ended.len(), 1, "{at:?}");
            assert_ne!(ended[0].1, SUCCESSFUL, "{at:?}: no way, so not arrived");
        }
    }

    /// 0x007A9B5D past 0x007A9B74: an arrived first run returns before `SetWeaponState`, `CheckModalAbilities(1, 0, 0)`
    /// (0x007A9B96) and `SetApproachGoal`, so an auto-cancel mode stays on.
    #[test]
    fn move_to_location_0x007a99b0_an_arrived_first_run_cancels_no_mode() {
        let (mut w, c) = moder(Vec3::new(0.03, 0.0, 0.0), &[]);
        step_with(&mut w, &mut Bare::default(), c, 0.0, None, &Modes { ground: None });
        assert!(cancelled(&mut w, c).is_empty());
    }

    /// 0x007A9B83..0x007A9B96: a first run not in its band switches off the modes whose `AutoCancel` has bit 0 as the creature
    /// sets off.
    #[test]
    fn move_to_location_0x007a99b0_a_first_run_that_walks_cancels_the_auto_modes() {
        let (mut w, c) = moder(Vec3::new(3.0, 0.0, 0.0), &[]);
        step_with(&mut w, &mut Bare::default(), c, 0.0, None, &Modes { ground: None });
        assert_eq!(cancelled(&mut w, c), ["t5"]);
    }

    /// `ClampRangeFloats` (0x007A2270 at 0x007A9A94) before the band test: a negative float 0 is 0, then raised to float 1, so
    /// floats (-1, 0.5) make a band of 0.5 about the place.
    #[test]
    fn move_to_location_0x007a99b0_clamps_floats_0_and_1_before_the_band() {
        let (mut w, c) = mover(move_to(Vec3::new(0.5, 0.0, 0.0), &[-1.0, 0.5]));
        let mut host = Bare::default();
        step(&mut w, &mut host, c, 0.0);
        assert!(searching(&w, c).is_none() && !walking(&w, c));
        assert_eq!(
            ends_by_next(&mut w, c),
            [(crate::game::commands::MOVE_TO_LOCATION, SUCCESSFUL)]
        );
    }

    /// 0x007A9AAF..0x007A9AEC: float 2, the walk's band, is float 0 - float 1 (here 1.5); the goal is the place brought float
    /// 1 toward the creature (`PlainApproachGoal` 0x007A31C0, no safe spot found).
    #[test]
    fn move_to_location_0x007a99b0_the_walks_band_is_float_0_less_float_1() {
        let (mut w, c) = mover(move_to(Vec3::new(4.0, 0.0, 0.0), &[2.0, 0.5]));
        let mut grid = open_ground();
        let mut host = Bare::default();
        for i in 0..50 {
            step_on(&mut w, &mut host, c, i as f32 * 0.05, &mut grid);
            if walking(&w, c) {
                break;
            }
        }
        let band = front_walk(&w, c).and_then(|k| k.band).expect("the walk's band");
        assert_eq!(band.goal, Vec2::new(3.5, 0.0));
        assert!((band.float2 - 1.5).abs() < 1e-6, "{}", band.float2);
    }

    /// `CCArea::GroundHeight` (0x00685430 at 0x007A9A6C): vectors 0 and 1 are the place on the ground, its z the ground's
    /// height there, not the z the command was given.
    #[test]
    fn move_to_location_0x007a99b0_puts_the_place_on_the_ground() {
        let (mut w, c) = mover(move_to(Vec3::new(3.0, 0.0, 7.0), &[]));
        let mut grid = open_ground();
        let mut host = Bare::default();
        let data = Modes { ground: Some(2.0) };
        for i in 0..50 {
            step_with(&mut w, &mut host, c, i as f32 * 0.05, Some(&mut grid), &data);
            if walking(&w, c) {
                break;
            }
        }
        assert_eq!(front_walk(&w, c).and_then(|k| k.asked), Some(Vec3::new(3.0, 0.0, 2.0)));
    }

    /// The JNZ at 0x007A9A10: a later run (flag 0 set) goes straight to the move update, so the modes are cancelled and the
    /// weapon state set once, by the first run alone.
    #[test]
    fn move_to_location_0x007a99b0_a_later_run_cancels_no_mode() {
        let (mut w, c) = moder(Vec3::new(4.0, 0.0, 0.0), &[]);
        let mut grid = open_ground();
        let mut host = Bare::default();
        let data = Modes { ground: None };
        step_with(&mut w, &mut host, c, 0.0, Some(&mut grid), &data);
        assert_eq!(cancelled(&mut w, c), ["t5"]);
        for i in 1..10 {
            step_with(&mut w, &mut host, c, i as f32 * 0.05, Some(&mut grid), &data);
        }
        assert_eq!(
            w.under_way(c).map(|q| q.kind),
            Some(crate::game::commands::MOVE_TO_LOCATION)
        );
        assert!(cancelled(&mut w, c).is_empty());
        assert_eq!(host.weapon_modes.len(), 1, "the first run's alone");
    }

    /// 0x007A9B74..0x007A9B7E: a first run not in its band calls `SetWeaponState(creature, int 2, 1)` with the mode the
    /// start stored (`GetMovementMode` 0x00745250, CALL at 0x007456FB): 2 (sheathe) out of combat, 1 (draw) in combat.
    #[test]
    fn move_to_location_0x007a99b0_a_first_run_that_walks_sets_the_weapon_state_from_the_starts_mode() {
        for (combat, mode) in [(false, 2), (true, 1)] {
            let (mut w, c) = mover(move_to(Vec3::new(3.0, 0.0, 0.0), &[]));
            if combat {
                w.get_mut(c).unwrap().state.insert("combat_state", 1);
            }
            let mut host = Bare::default();
            step(&mut w, &mut host, c, 0.0);
            assert_eq!(host.weapon_modes, [mode], "combat {combat}");
        }
    }

    /// 0x007A9B5D..0x007A9B66: an arrived first run returns 1 before `SetWeaponState` (0x007A9B7E).
    #[test]
    fn move_to_location_0x007a99b0_an_arrived_first_run_sets_no_weapon_state() {
        let (mut w, c) = mover(move_to(Vec3::new(0.03, 0.0, 0.0), &[]));
        let mut host = Bare::default();
        step(&mut w, &mut host, c, 0.0);
        assert!(host.weapon_modes.is_empty());
    }

    /// Sub-action 36 before 14 (`Commands::MoveToLocationStart` 0x00745630): the first run after the delay is the same first
    /// run, its int 2 the mode asked at the start (0x007456FB), not the creature's when the delay runs out; it sets the
    /// weapon state and cancels the modes then, not while the delay runs, and in its band it arrives with neither.
    #[test]
    fn move_to_location_0x007a99b0_the_first_run_after_the_starts_delay_is_the_same_first_run() {
        let delayed = |at: Vec3| {
            let mut command = move_to(at, &[]);
            command.ints[crate::game::party::follow::MOVE_DELAY] = 300;
            let (mut w, c) = mover(command);
            w.get_mut(c).unwrap().creature.modal = vec![5];
            (w, c)
        };
        let data = Modes { ground: None };
        /// The most steps of 50 ms the delay's wait of 300 ms takes, its first run's included.
        const DELAY_STEPS: usize = 7;
        // Steps of 50 ms until the delay's wait is out (sub-action 36 counts the owner's steps from the one after its
        // first run), the creature in combat from the second: whether nothing was set or cancelled while it waited.
        let wait_out = |w: &mut World, host: &mut Bare, c: u32| {
            let mut quiet = true;
            for i in 0..DELAY_STEPS {
                if !waiting_to_set_off(w, c) {
                    return quiet;
                }
                quiet &= host.weapon_modes.is_empty() && cancelled(w, c).is_empty();
                // In combat by the time the delay is out: the mode is still the start's.
                w.get_mut(c).unwrap().state.insert("combat_state", 1);
                step_with(w, host, c, 10.0 + 0.05 * (i + 1) as f32, None, &data);
            }
            panic!("the delay never ran out");
        };

        let (mut w, c) = delayed(Vec3::new(3.0, 0.0, 0.0));
        let mut host = Bare::default();
        step_with(&mut w, &mut host, c, 10.0, None, &data);
        assert!(waiting_to_set_off(&w, c));
        assert!(wait_out(&mut w, &mut host, c), "nothing while it waits");
        // The wait ran out with the whole of its last step: the walk's first run is the next step's (`RunCurrentCommand` 0x0073CB60).
        step_with(&mut w, &mut host, c, 11.0, None, &data);
        assert_eq!(host.weapon_modes, [2]);
        assert_eq!(cancelled(&mut w, c), ["t5"]);

        let (mut w, c) = delayed(Vec3::new(0.03, 0.0, 0.0));
        let mut host = Bare::default();
        step_with(&mut w, &mut host, c, 10.0, None, &data);
        assert!(ends(&mut w, c).is_empty(), "still waiting");
        wait_out(&mut w, &mut host, c);
        step_with(&mut w, &mut host, c, 11.0, None, &data);
        assert!(host.weapon_modes.is_empty() && cancelled(&mut w, c).is_empty());
        assert!(searching(&w, c).is_none() && !walking(&w, c));
        assert_eq!(
            ends_by_next(&mut w, c),
            [(crate::game::commands::MOVE_TO_LOCATION, SUCCESSFUL)]
        );
    }

    /// The first run as a conversation's walk to its spot (`Commands::StartConversationStart` 0x007452A0 adds sub-action 14
    /// at 0x00745556 with float 0 the speaker's PerSpace and no int 2): a speaker within PerSpace + 0.05 of the spot has
    /// arrived (0x007A9B66) with no search, and the turn or the talk follows; one outside it searches, and with int 2 0
    /// `SetWeaponState` does nothing (0x007A4FBD).
    #[test]
    fn move_to_location_0x007a99b0_a_talks_walk_to_its_spot_arrives_in_the_band_about_the_spot() {
        // The spot is the target's place and its facing times (radius 1 + PerSpace 0.6): (0, 0.4), 0.4 from the speaker.
        let (mut w, c, t) = talker(Vec3::new(0.0, 2.0, 0.0), 1.0, Vec3::new(0.0, -1.0, 0.0));
        let mut host = Bare::default();
        host.controller.orientation = Vec3::X;
        step(&mut w, &mut host, c, 0.0);
        assert!(searching(&w, c).is_none(), "no search");
        assert!(
            matches!(steps(&w, c).first(), Some(SubAction::Turn(_) | SubAction::Talk { .. })),
            "the turn or the talk follows"
        );
        assert_eq!(talk_step(&w, c).map(|(target, _)| target), Some(t));
        assert!(host.weapon_modes.is_empty());

        // The spot (0, 3.4) is out of the band: the search is asked, and the weapon state's mode is the unset int 2, 0.
        let (mut w, c, _) = talker(Vec3::new(0.0, 5.0, 0.0), 1.0, Vec3::new(0.0, -1.0, 0.0));
        let mut grid = open_ground();
        let mut host = Bare::default();
        step_on(&mut w, &mut host, c, 0.0, &mut grid);
        assert!(searching(&w, c).is_some() || walking(&w, c), "the walk's search");
        assert!(talk_step(&w, c).is_some_and(|(_, waited)| !waited));
        assert_eq!(host.weapon_modes, [0]);
    }

    /// An arrived first run is sub-action 14 done (0x007A9B66), so sub-action 42 follows: the creature turns to the
    /// location's orientation and the move is not ended with no walk.
    #[test]
    fn move_to_location_0x007a99b0_an_arrived_first_run_goes_on_to_the_turn() {
        let (mut w, c) = mover(move_here(Vec3::X, 0, &[]));
        let mut host = Bare::default();
        host.controller.orientation = Vec3::Y;
        step(&mut w, &mut host, c, 0.0);
        assert!(searching(&w, c).is_none());
        assert_eq!(host.controller.turning, Some(Vec3::X));
        assert_eq!(
            w.under_way(c).map(|q| q.kind),
            Some(crate::game::commands::MOVE_TO_LOCATION)
        );
    }

    /// Sub-action 14 is a copy of the command's data (`CDataArrays_copy` at 0x007456DE): its flag 1 is the command's, so the
    /// walk runs where the command's run flag is set and walks where it is not.
    #[test]
    fn move_to_location_start_0x00745630_walks_by_the_commands_run_flag() {
        assert!(crate::game::performing::run_flag(&move_here(
            Vec3::X,
            0,
            &[crate::game::commands::FLAG_RUN]
        )));
        assert!(!crate::game::performing::run_flag(&move_here(Vec3::X, 0, &[])));
    }

    /// A MoveToMultiLocations command (type 22, `CommandMoveToMultiLocations` 0x00673280) through two places on open ground.
    fn through_points() -> CommandData {
        CommandData {
            kind: crate::game::commands::MOVE_TO_POINTS,
            ints: vec![0, 0, 0, 0, 2, 0, 0],
            locations: [2.0, 3.0]
                .iter()
                .map(|x| crate::game::commands::Location {
                    position: Vec3::new(*x, 0.0, 0.0),
                    ..crate::game::commands::Location::default()
                })
                .collect(),
            flags: vec![false; 16],
            ..CommandData::default()
        }
    }

    /// The walk `MoveToPointsStart` (0x007457C0) began for `c` in a step at `now` over open ground.
    fn points_started(w: &mut World, c: u32) -> Bare {
        let mut host = Bare::default();
        step_on(w, &mut host, c, 0.0, &mut open_ground());
        host
    }

    /// `Commands::MoveToPointsStart` (0x007457C0): an object whose creature cast (slot +0x10) is null gets no sub-action (JZ at
    /// 0x007457F7) and the start answers 1, so the command ends in success at the next step, nothing walked.
    #[test]
    fn move_to_points_start_0x007457c0_adds_nothing_for_an_object_not_a_creature() {
        let (mut w, area) = world();
        let p = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "p",
            "p",
            area,
            Vec3::ZERO,
        );
        w.add_command(p, through_points());
        events(&mut w);
        points_started(&mut w, p);
        assert!(points_walk(&w, p).is_none(), "no walk through the places");
        assert!(w.finished(p));
        assert_eq!(w.get(p).unwrap().position, Vec3::ZERO);
        assert!(ends(&mut w, p).is_empty(), "not ended in its own step");
        w.advance_step();
        assert_eq!(ends(&mut w, p), [(crate::game::commands::MOVE_TO_POINTS, SUCCESSFUL)]);
    }

    /// `Commands::MoveToPointsStart` (0x007457C0): a creature's walk is sub-action 52 (`PUSH 0x34` at 0x00745846) on a copy of
    /// the command's data, so the walk carries out that command, through its places.
    #[test]
    fn move_to_points_start_0x007457c0_walks_a_creature_through_the_commands_places() {
        let (mut w, c) = mover(through_points());
        points_started(&mut w, c);
        let id = w.get(c).unwrap().current.as_ref().map(|q| (q.kind, q.id));
        let walk = points_walk(&w, c).expect("the walk under way");
        assert_eq!(id, Some((crate::game::commands::MOVE_TO_POINTS, walk.points.command)));
        assert_eq!(walk.points.walk.places.len(), 2);
        let saved = walk.saved(w.get(c).unwrap().current.as_ref().unwrap());
        assert_eq!(saved.kind, crate::game::commands::SUBACTION_MOVE_POINTS);
    }

    /// `Commands::MoveToPointsStart` (0x007457C0) stores `GetMovementMode(creature, 22)` (0x00745250) as the sub-action's int 2
    /// (0x0074583A): 1 in combat (the state exactly 1), else 1 with the template's WeaponsDrawn, else 2.
    #[test]
    fn move_to_points_start_0x007457c0_int_2_is_the_movement_mode() {
        let mode = |combat: Option<i32>, drawn: bool| {
            let (mut w, c) = mover(through_points());
            let o = w.get_mut(c).unwrap();
            if let Some(s) = combat {
                o.state.insert("combat_state", s);
            }
            if drawn {
                o.state.insert(crate::world::creature::drawn_weapons::TEMPLATE_DRAWN, 1);
            }
            points_started(&mut w, c);
            let walk = points_walk(&w, c).expect("the walk under way");
            let saved = walk.saved(w.get(c).unwrap().current.as_ref().unwrap());
            assert_eq!(saved.ints[2], walk.points.mode);
            walk.points.mode
        };
        assert_eq!(mode(None, false), 2);
        assert_eq!(mode(None, true), 1);
        assert_eq!(mode(Some(1), false), 1);
        assert_eq!(mode(Some(1), true), 1);
        // A combat state other than exactly 1 is not `IsInCombat` (0x006A2580).
        assert_eq!(mode(Some(2), false), 2);
    }

    /// `Commands::MoveToPointsStart` (0x007457C0) adds its sub-action with byte +4 0 (`PUSH 0x0` at 0x0074583F): the walk
    /// gives way to a soft clear, ending as cleared.
    #[test]
    fn move_to_points_start_0x007457c0_makes_the_walk_give_way_to_a_soft_clear() {
        let (mut w, c) = mover(through_points());
        points_started(&mut w, c);
        assert!(
            w.get(c)
                .unwrap()
                .sub_actions
                .entries()
                .first()
                .is_some_and(|e| !e.uninterruptible),
            "byte +4 clear"
        );
        assert!(w.clear_current_command(c, false, false), "a soft clear ends it");
        assert!(w.get(c).unwrap().current.is_none());
        assert_eq!(
            w.get(c).unwrap().previous.as_ref().map(|q| q.kind),
            Some(crate::game::commands::MOVE_TO_POINTS)
        );
    }

    /// `Commands::MoveToPointsStart` (0x007457C0) answers 1 (`MOV EAX, 1` at 0x0074584F): its start ends nothing, the walk
    /// left under way for its sub-action.
    #[test]
    fn move_to_points_start_0x007457c0_answers_one_and_ends_nothing_itself() {
        let (mut w, c) = mover(through_points());
        points_started(&mut w, c);
        assert!(!w.finished(c));
        assert!(ends(&mut w, c).is_empty());
        assert_eq!(
            w.get(c).unwrap().current.as_ref().map(|q| q.kind),
            Some(crate::game::commands::MOVE_TO_POINTS)
        );
    }

    /// Sub-action 42 after the walk (`PUSH 0x2A` at 0x00745764, vector 0 = the command's vector 1): the walk arrived, the
    /// creature turns to the location's orientation and the command is not ended with the walk; a location with no
    /// orientation turns not at all and the move ends in success on its arrival.
    #[test]
    fn move_to_location_start_0x00745630_turns_to_the_orientation_after_the_walk() {
        let arrived = |way: Vec3| {
            let (mut w, c) = mover(move_here(way, 0, &[]));
            assert!(w.start_next(c, None).is_some());
            let mut host = Bare::default();
            host.controller.orientation = Vec3::Y;
            // The walk set off and in its band about the creature's place: its next run arrives.
            for e in w.get_mut(c).unwrap().sub_actions.entries_mut() {
                if let SubAction::MoveToLocation(step) = &mut e.action {
                    step.walk.begun = true;
                    step.walk.moving = true;
                    step.walk.band = Some(crate::game::approach::Band::ranged(Vec2::ZERO, 1.0, 0.0));
                }
            }
            step(&mut w, &mut host, c, 10.0);
            (w, c, host)
        };
        let (w, c, host) = arrived(Vec3::X);
        assert_eq!(host.controller.turning, Some(Vec3::X), "turning to the orientation");
        assert_eq!(
            w.under_way(c).map(|q| q.kind),
            Some(crate::game::commands::MOVE_TO_LOCATION)
        );
        assert!(!w.finished(c), "not ended with the walk");

        let (mut w, c, host) = arrived(Vec3::ZERO);
        assert_eq!(host.controller.turning, None);
        assert!(w.finished(c), "the walk's end is the command's");
        w.advance_step();
        assert_eq!(ends(&mut w, c), [(crate::game::commands::MOVE_TO_LOCATION, SUCCESSFUL)]);
    }

    /// 0x0074576D..0x00745780: flag 10 (bDeactivateAtEnd) sets the creature's +0x421 as the move starts, so it answers
    /// inactive while it walks; without it the byte is not written, a pending deactivation kept as it was.
    #[test]
    fn move_to_location_start_0x00745630_flag_10_marks_the_deactivation_pending() {
        let (mut w, c) = mover(move_here(Vec3::X, 0, &[crate::game::commands::FLAG_DEACTIVATE]));
        assert!(w.start_next(c, None).is_some());
        let o = w.get(c).unwrap();
        assert!(o.deactivating && !o.is_active());

        let (mut w, c) = mover(move_here(Vec3::X, 0, &[]));
        assert!(w.start_next(c, None).is_some());
        assert!(!w.get(c).unwrap().deactivating, "not set without flag 10");

        let (mut w, c) = mover(move_here(Vec3::X, 0, &[]));
        w.get_mut(c).unwrap().deactivating = true;
        assert!(w.start_next(c, None).is_some());
        assert!(w.get(c).unwrap().deactivating, "not cleared either");
    }

    // `CSSubActionHandler::JumpToObject` (0x007A3C80), sub-action 32 of `CommandJumpToObject`, run in the start's own step.

    /// A live creature at the origin with a jump queued to a new object of `kind` at `at` in its area: (world, creature,
    /// target, area).
    fn jumping(kind: ObjectType, at: Vec3) -> (World, u32, u32, u32) {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        set_health(&mut w, c, 10.0);
        let target = w.add(kind, "t", "t", area, at);
        w.add_command(
            c,
            CommandData {
                kind: crate::game::commands::JUMP_TO_OBJECT,
                objects: vec![target],
                ..CommandData::default()
            },
        );
        events(&mut w);
        (w, c, target, area)
    }

    /// The jump's status once the step that ran it is ended by the head.
    fn jump_status(w: &mut World, c: u32) -> Vec<(i32, i32)> {
        w.advance_step();
        ends(w, c)
    }

    /// 0x007A3D0C-0x007A3D20: a jump to itself (the two ids equal) answers -3 (0x007A40D2) and the creature stays; nothing is
    /// drawn (the check comes before `RandomSymmetric`).
    #[test]
    fn jump_to_object_0x007a3c80_a_jump_to_itself_answers_invalid_data() {
        let (mut w, c, _, _) = jumping(ObjectType::Waypoint, Vec3::new(3.0, 0.0, 0.0));
        w.get_mut(c).unwrap().commands[0].objects = vec![c];
        let stream = w.random;
        step(&mut w, &mut Bare::default(), c, 0.0);
        assert_eq!(
            jump_status(&mut w, c),
            [(
                crate::game::commands::JUMP_TO_OBJECT,
                crate::game::commands::INVALID_DATA
            )]
        );
        assert_eq!(w.get(c).unwrap().position, Vec3::ZERO);
        assert_eq!(w.random, stream, "no RandomSymmetric draw");
    }

    /// 0x007A3EE4-0x007A3EF2: the area is the target's (`CCObject::Area` of the target); a target in none answers -1 and the
    /// creature stays.
    #[test]
    fn jump_to_object_0x007a3c80_a_target_in_no_area_fails() {
        let (mut w, c, t, _) = jumping(ObjectType::Waypoint, Vec3::new(3.0, 0.0, 0.0));
        let module = w.module();
        w.get_mut(t).unwrap().area = module;
        step(&mut w, &mut Bare::default(), c, 0.0);
        assert_eq!(
            jump_status(&mut w, c),
            [(crate::game::commands::JUMP_TO_OBJECT, FAILED)]
        );
        assert_eq!(w.get(c).unwrap().position, Vec3::ZERO);
    }

    /// 0x007A3F00-0x007A3F43: the movement path is cleared (`MovementPath::Clear`) before GetSafeLocation; a search that finds
    /// no safe spot answers -1 and the creature stays.
    #[test]
    fn jump_to_object_0x007a3c80_no_safe_spot_clears_the_path_and_fails() {
        let (mut w, c, _, _) = jumping(ObjectType::Waypoint, Vec3::new(3.0, 0.0, 0.0));
        let mut host = Bare::default();
        host.controller.path = vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)];
        let mut grid = open_ground();
        step_on(&mut w, &mut host, c, 0.0, &mut grid);
        assert_eq!(
            jump_status(&mut w, c),
            [(crate::game::commands::JUMP_TO_OBJECT, FAILED)]
        );
        assert_eq!(w.get(c).unwrap().position, Vec3::ZERO);
        assert!(host.controller.path.is_empty(), "the path is cleared");
    }

    /// 0x007A3F45-0x007A3FAB: on a safe spot the creature lets go of its pair (sync effects, `SetRate(0)` 0x007A3F5B,
    /// `StopPartnerRate` 0x007A3F62), then in its own area is put on the spot (`SetPosition`) and given its branch's
    /// orientation (`SetOrientation`, a waypoint's own here), and the jump answers 1.
    #[test]
    fn jump_to_object_0x007a3c80_lands_lets_go_of_the_pair_and_turns() {
        let at = Vec3::new(3.0, -2.0, 0.0);
        let (mut w, c, t, area) = jumping(ObjectType::Waypoint, at);
        let turned = Vec3::new(0.0, -1.0, 0.0);
        w.get_mut(t).unwrap().orientation = turned;
        let partner = creature(&mut w, area, 0, Vec3::new(9.0, 9.0, 0.0));
        w.sync_align_mut(c).partner = Some(partner);
        let r = w.sync_align_mut(c).record_mut();
        (r.creature, r.rate) = (Some(partner), 3.0);
        let r = w.sync_align_mut(partner).record_mut();
        (r.creature, r.rate) = (Some(c), 3.0);
        assert!(w.sync_rate_runs(c) && w.sync_rate_runs(partner));
        step(&mut w, &mut Bare::default(), c, 0.0);
        assert_eq!(
            jump_status(&mut w, c),
            [(crate::game::commands::JUMP_TO_OBJECT, SUCCESSFUL)]
        );
        let o = w.get(c).unwrap();
        assert_eq!((o.position, o.orientation), (at, turned));
        assert!(!w.sync_rate_runs(c), "its own rate");
        assert!(!w.sync_rate_runs(partner), "its partner's rate");
    }

    /// 0x007A3F75, 0x007A40B7-0x007A40C9: a creature that is not the controlled one, sent to a target in another area, is added
    /// to that area at the spot through slot 0xF8 with the spot alone: its orientation is left as it was. That SetLocation
    /// takes the creature out of its area first (`CCCreature::RemoveFromArea` 0x006B6E60), whose hard `ClearAllCommands`
    /// (CALL 0x006B6EB6) ends the jump under way as cleared (-2), before the sub-action's own 1 (0x007A40CB).
    #[test]
    fn jump_to_object_0x007a3c80_a_target_in_another_area_moves_the_creature_there() {
        let at = Vec3::new(3.0, -2.0, 0.0);
        let (mut w, c, t, _) = jumping(ObjectType::Waypoint, at);
        let elsewhere = w.add(ObjectType::Area, "elsewhere", "elsewhere", w.module(), Vec3::ZERO);
        let o = w.get_mut(t).unwrap();
        o.area = elsewhere;
        o.orientation = Vec3::new(0.0, -1.0, 0.0);
        let before = w.get(c).unwrap().orientation;
        step(&mut w, &mut Bare::default(), c, 0.0);
        assert_eq!(
            jump_status(&mut w, c),
            [(crate::game::commands::JUMP_TO_OBJECT, crate::game::commands::CLEARED)]
        );
        let o = w.get(c).unwrap();
        assert_eq!((o.area, o.position), (elsewhere, at));
        assert_eq!(o.orientation, before, "no orientation is set");
    }

    // `CSSubActionHandler::JumpToLocation` (0x007A4100), sub-action 33 of `CommandJumpToLocation`, run in the start's own step.

    /// `c` bound to a new creature, each one's record at a running rate: the partner.
    fn paired(w: &mut World, c: u32) -> u32 {
        let area = w.get(c).unwrap().area;
        let partner = creature(w, area, 0, Vec3::new(9.0, 9.0, 0.0));
        w.sync_align_mut(c).partner = Some(partner);
        let r = w.sync_align_mut(c).record_mut();
        (r.creature, r.rate) = (Some(partner), 3.0);
        let r = w.sync_align_mut(partner).record_mut();
        (r.creature, r.rate) = (Some(c), 3.0);
        assert!(w.sync_rate_runs(c) && w.sync_rate_runs(partner));
        partner
    }

    /// 0x007A41A0-0x007A41A5: a dead creature (slot 0x1D0 answering 1) is refused (-1) before anything is played or moved.
    #[test]
    fn jump_to_location_0x007a4100_a_dead_creature_is_not_moved() {
        let (mut w, c) = jumping_to_location(Vec3::new(3.0, 0.0, 0.0), Vec3::X, None);
        set_health(&mut w, c, 0.0);
        step(&mut w, &mut Bare::default(), c, 0.0);
        assert_eq!(w.get(c).unwrap().position, Vec3::ZERO);
        assert!(w.pause_plays.is_empty(), "no pause played");
    }

    /// 0x007A41AB-0x007A41AD: a location whose area is none (`GetAreaById` null) answers -1 before the pause's play: the jump
    /// fails, the creature where it stood, nothing played.
    #[test]
    fn jump_to_location_0x007a4100_a_location_in_no_area_fails_unplayed() {
        let (mut w, c) = jumping_to_location(
            Vec3::new(3.0, 0.0, 0.0),
            Vec3::X,
            Some(crate::scripting::value::OBJECT_INVALID),
        );
        step(&mut w, &mut Bare::default(), c, 0.0);
        assert_eq!(jump_status(&mut w, c), [(JUMP_TO_LOCATION, FAILED)]);
        assert_eq!(w.get(c).unwrap().position, Vec3::ZERO);
        assert!(w.pause_plays.is_empty(), "no pause played");
    }

    /// 0x007A41B3-0x007A41D2: a hero (+0x7D4 1) in no area (slot 0xA0 answering 0) answers 0: the jump is left under way, not
    /// ended, and nothing is played or moved.
    #[test]
    fn jump_to_location_0x007a4100_a_hero_in_no_area_is_left_under_way() {
        let (mut w, c) = jumping_to_location(Vec3::new(3.0, 0.0, 0.0), Vec3::X, None);
        let o = w.get_mut(c).unwrap();
        o.state.insert(crate::world::creature::char_type::CHAR_TYPE, 1);
        o.area = 9999;
        step(&mut w, &mut Bare::default(), c, 0.0);
        assert!(jump_status(&mut w, c).is_empty(), "not ended");
        let o = w.get(c).unwrap();
        assert_eq!(o.current.as_ref().map(|q| q.kind), Some(JUMP_TO_LOCATION));
        assert_eq!(o.position, Vec3::ZERO);
        assert!(w.pause_plays.is_empty(), "no pause played");
    }

    /// 0x007A41D5-0x007A41F5: past its refusals the jump plays the pause (slot 0xB0, `Play(1, 1.0, -2.0, 1)`) before the safe
    /// spot is asked: on a landing, and on a jump that finds no safe spot and fails.
    #[test]
    fn jump_to_location_0x007a4100_plays_the_pause_before_the_safe_spot() {
        let (mut w, c) = jumping_to_location(Vec3::new(3.0, 0.0, 0.0), Vec3::X, None);
        step(&mut w, &mut Bare::default(), c, 0.0);
        assert_eq!(jump_status(&mut w, c), [(JUMP_TO_LOCATION, SUCCESSFUL)]);
        assert_eq!(w.pause_plays, [c]);

        let (mut w, c) = jumping_to_location(Vec3::new(3.0, 0.0, 0.0), Vec3::X, None);
        step_on(&mut w, &mut Bare::default(), c, 0.0, &mut open_ground());
        assert_eq!(jump_status(&mut w, c), [(JUMP_TO_LOCATION, FAILED)]);
        assert_eq!(w.pause_plays, [c], "played though no spot is found");
    }

    /// 0x007A41F3 `PUSH 0x1`, the play's fourth argument: `CCCreature::Play` lets go of the pair (`SetRate(0)` and
    /// `StopPartnerRate`, 0x006AA83B), so a jump that then finds no safe spot has still let go of it.
    #[test]
    fn jump_to_location_0x007a4100_the_pause_lets_go_of_the_pair_even_on_a_failure() {
        let (mut w, c) = jumping_to_location(Vec3::new(3.0, 0.0, 0.0), Vec3::X, None);
        let partner = paired(&mut w, c);
        step_on(&mut w, &mut Bare::default(), c, 0.0, &mut open_ground());
        assert_eq!(jump_status(&mut w, c), [(JUMP_TO_LOCATION, FAILED)]);
        assert!(!w.sync_rate_runs(c), "its own rate");
        assert!(!w.sync_rate_runs(partner), "its partner's rate");
    }

    /// 0x007A420F-0x007A426A: a party member (its party byte set) that is not the controlled creature, sent onto the
    /// controlled creature's spot (squared distance in x and y under 0.01), is aimed at its formation place instead.
    #[test]
    fn jump_to_location_0x007a4100_a_party_member_onto_the_controlled_spot_takes_its_formation_place() {
        let mut w = World::default();
        let hero = w.hero();
        let area = w.add(ObjectType::Area, "area", "", w.module(), Vec3::ZERO);
        let on = Vec3::new(5.0, 5.0, 0.0);
        let h = w.get_mut(hero).unwrap();
        (h.area, h.position) = (area, on);
        let f = creature(&mut w, area, 0, Vec3::ZERO);
        set_health(&mut w, f, 10.0);
        crate::game::party::membership::restore_follower_state(&mut w, f, crate::game::party::membership::ACTIVE);
        w.get_mut(hero).unwrap().creature.perceived.push(f);
        w.get_mut(f).unwrap().creature.timers.party_byte = true;
        assert_eq!(crate::game::party::selection::controlled(&w), hero);
        w.add_command(
            f,
            CommandData {
                kind: JUMP_TO_LOCATION,
                location: Some(crate::game::commands::Location {
                    area,
                    position: on,
                    facing: 0.0,
                    orientation: Some(Vec3::Y),
                }),
                ..CommandData::default()
            },
        );
        events(&mut w);
        let slot =
            crate::game::party::follow::place_in_party_formation(&Functions::new(&mut w), f, hero).expect("a slot");
        assert_ne!(slot, on);
        step(&mut w, &mut Bare::default(), f, 0.0);
        assert_eq!(jump_status(&mut w, f), [(JUMP_TO_LOCATION, SUCCESSFUL)]);
        assert_eq!(w.get(f).unwrap().position, slot);
    }

    /// 0x007A426F-0x007A429C: GetSafeLocation is asked about the location within 20 m (the float at 0xAE72FC), reachable as
    /// the command's flag 0 says (kept at 0x007A4178, pushed at 0x007A4272), the other creatures' discs tested (creatureCheck
    /// 1, `PUSH 0x1` at 0x007A427B).
    #[test]
    fn jump_to_location_0x007a4100_asks_the_safe_spot_within_20_m_as_flag_0_says() {
        let there = Vec3::new(3.0, 0.0, 0.0);
        for reachable in [true, false] {
            let (mut w, c) = jumping_to_location(there, Vec3::X, None);
            w.get_mut(c).unwrap().commands[0].flags = vec![reachable];
            let area = w.get(c).unwrap().area;
            let other = creature(&mut w, area, 0, Vec3::new(-3.0, -3.0, 0.0));
            set_health(&mut w, other, 10.0);
            let o = w.get_mut(other).unwrap();
            (o.active, o.shown_in_room) = (true, true);
            let mut host = Bare::default();
            step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
            let (at, reach, asked_reachable, discs) = host.jump_asked.take().expect("the safe spot asked");
            assert_eq!((at, reach, asked_reachable), (there, JUMP_TO_LOCATION_REACH, reachable));
            assert!(discs.contains(&other), "the other creatures' discs");
        }
    }

    /// 0x007A42A4 `JNZ 0x007a436c`: no safe spot: the movement path is cleared (`MovementPath::Clear` at 0x007A4375) and the
    /// jump answers -1, the creature where it stood.
    #[test]
    fn jump_to_location_0x007a4100_no_safe_spot_clears_the_path_and_fails() {
        let (mut w, c) = jumping_to_location(Vec3::new(3.0, 0.0, 0.0), Vec3::X, None);
        let mut host = Bare::default();
        host.controller.path = vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)];
        step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
        assert_eq!(jump_status(&mut w, c), [(JUMP_TO_LOCATION, FAILED)]);
        assert_eq!(w.get(c).unwrap().position, Vec3::ZERO);
        assert!(host.controller.path.is_empty(), "the path is cleared");
    }

    /// 0x007A42AA-0x007A42D5: on a safe spot the creature lets go of its pair (`SetRate(0)` 0x007A42C0, `StopPartnerRate`
    /// 0x007A42C7) and its movement path is cleared (`MovementPath::Clear` at 0x007A42D5).
    #[test]
    fn jump_to_location_0x007a4100_a_landing_lets_go_of_the_pair_and_clears_the_path() {
        let (mut w, c) = jumping_to_location(Vec3::new(3.0, 0.0, 0.0), Vec3::X, None);
        let partner = paired(&mut w, c);
        let mut host = Bare {
            landing: Some(Vec3::new(3.5, 0.5, 0.0)),
            ..Bare::default()
        };
        host.controller.path = vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)];
        step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
        assert_eq!(jump_status(&mut w, c), [(JUMP_TO_LOCATION, SUCCESSFUL)]);
        assert!(host.controller.path.is_empty(), "the path is cleared");
        assert!(!w.sync_rate_runs(c), "its own rate");
        assert!(!w.sync_rate_runs(partner), "its partner's rate");
    }

    /// 0x007A42F1-0x007A4306: a location in the creature's own area: the creature is set on the safe spot GetSafeLocation
    /// wrote, not the location asked, and the jump answers 1.
    #[test]
    fn jump_to_location_0x007a4100_lands_on_the_safe_spot_in_its_own_area() {
        let spot = Vec3::new(3.5, 0.5, 0.0);
        let (mut w, c) = jumping_to_location(Vec3::new(3.0, 0.0, 0.0), Vec3::X, None);
        let mut host = Bare {
            landing: Some(spot),
            ..Bare::default()
        };
        step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
        assert_eq!(jump_status(&mut w, c), [(JUMP_TO_LOCATION, SUCCESSFUL)]);
        assert_eq!(w.get(c).unwrap().position, spot);
    }

    /// 0x007A4352-0x007A4359: the orientation vector is the location's vector 1 stored as it is (`SetOrientation`), not made
    /// unit, in the creature's own area and on a jump into another area alike.
    #[test]
    fn jump_to_location_0x007a4100_stores_the_locations_orientation_vector_raw() {
        let way = Vec3::new(0.0, 2.0, 0.0);
        let (mut w, c) = jumping_to_location(Vec3::new(3.0, 0.0, 0.0), way, None);
        step(&mut w, &mut Bare::default(), c, 0.0);
        assert_eq!(w.get(c).unwrap().orientation, way);

        let (mut w, _) = world();
        let elsewhere = w.add(ObjectType::Area, "elsewhere", "elsewhere", w.module(), Vec3::ZERO);
        let own = w.get(w.hero()).unwrap().area;
        let c = creature(&mut w, own, 0, Vec3::ZERO);
        set_health(&mut w, c, 10.0);
        let at = Vec3::new(3.0, -2.0, 0.0);
        w.add_command(
            c,
            CommandData {
                kind: JUMP_TO_LOCATION,
                location: Some(crate::game::commands::Location {
                    area: elsewhere,
                    position: at,
                    facing: 0.0,
                    orientation: Some(way),
                }),
                ..CommandData::default()
            },
        );
        events(&mut w);
        step(&mut w, &mut Bare::default(), c, 0.0);
        let o = w.get(c).unwrap();
        assert_eq!((o.area, o.position), (elsewhere, at));
        assert_eq!(o.orientation, way);
    }

    /// The sync table with one row, ability 1's: its effects are sync.
    const SYNC_ROWS: crate::test_support::Tables = crate::test_support::Tables {
        floats: &[(crate::game::sync::TABLE_SYNC_ABILITIES, "Percentage", 1, 0.5)],
        ..crate::test_support::Tables::NONE
    };

    /// 0x007A42AA-0x007A42AD: on a safe spot the creature's sync effects are ended (`EffectsHolder::RemoveSyncEffects` on its
    /// holder +0x70); an effect that is not sync stays.
    #[test]
    fn jump_to_location_0x007a4100_a_landing_ends_the_creatures_sync_effects() {
        let (mut w, c) = jumping_to_location(Vec3::new(3.0, 0.0, 0.0), Vec3::X, None);
        let held = |id, ability| crate::game::effects::EffectData {
            id,
            kind: crate::game::sync::TYPE_GRABBED,
            duration_type: crate::game::effects::DURATION_TEMPORARY,
            ability,
            animation: 148,
            priority: 981,
            ..crate::game::effects::EffectData::default()
        };
        w.get_mut(c).unwrap().effects = vec![held(1, 1), held(2, 2)].into();
        let rows = SYNC_ROWS;
        let mut f = Functions::new(&mut w);
        f.data = Some(&rows);
        let mut cx = StepCx {
            f: &mut f,
            ctx: crate::ai::move_update::PathContext {
                data: None,
                scene: None,
                focus: None,
                safe_spot: &nowhere,
            },
            grid: None,
            object: c,
            now: 0.0,
            frame_ms: 50.0,
            update_ms: 50.0,
        };
        step_commands(&mut cx, &mut Bare::default());
        assert_eq!(jump_status(&mut w, c), [(JUMP_TO_LOCATION, SUCCESSFUL)]);
        let kept: Vec<i32> = w
            .get(c)
            .unwrap()
            .effects
            .iter()
            .filter(|e| !e.invalid)
            .map(|e| e.id)
            .collect();
        assert_eq!(kept, [2]);
    }

    /// 0x007A4303-0x007A434D: in its own area the creature's areas of effect are re-attached where it landed
    /// (`CCCreature::ReattachAreasOfEffect` with the spot and the area's id): one it owns is set at its new place.
    #[test]
    fn jump_to_location_0x007a4100_a_landing_carries_the_creatures_areas_of_effect() {
        let there = Vec3::new(3.0, 0.0, 0.0);
        let (mut w, c) = jumping_to_location(there, Vec3::X, None);
        w.get_mut(c).unwrap().active = true;
        let area = w.get(c).unwrap().area;
        let aoe = w.add(ObjectType::AreaOfEffect, "", "", area, Vec3::ZERO);
        w.get_mut(aoe).unwrap().aoe = Some(crate::game::combat::aoe::AoeData {
            shape: b'S',
            radius: 3.0,
            heartbeat_pending: false,
            owner: c,
            ..crate::game::combat::aoe::AoeData::default()
        });
        step(&mut w, &mut Bare::default(), c, 0.0);
        assert_eq!(jump_status(&mut w, c), [(JUMP_TO_LOCATION, SUCCESSFUL)]);
        assert_eq!(w.get(c).unwrap().position, there);
        assert_eq!(w.get(aoe).unwrap().position, there);
    }

    /// 0x007A42F3, 0x007A4325-0x007A4337: a location in another area: the creature is added to that area at the spot through
    /// slot 0xF8, not set in its own.
    #[test]
    fn jump_to_location_0x007a4100_a_location_in_another_area_moves_the_creature_there() {
        let (mut w, _) = world();
        let elsewhere = w.add(ObjectType::Area, "elsewhere", "elsewhere", w.module(), Vec3::ZERO);
        let own = w.get(w.hero()).unwrap().area;
        let c = creature(&mut w, own, 0, Vec3::ZERO);
        set_health(&mut w, c, 10.0);
        let at = Vec3::new(3.0, -2.0, 0.0);
        w.add_command(
            c,
            CommandData {
                kind: JUMP_TO_LOCATION,
                location: Some(crate::game::commands::Location {
                    area: elsewhere,
                    position: at,
                    facing: 0.0,
                    orientation: Some(Vec3::X),
                }),
                ..CommandData::default()
            },
        );
        events(&mut w);
        step(&mut w, &mut Bare::default(), c, 0.0);
        let o = w.get(c).unwrap();
        assert_eq!((o.area, o.position), (elsewhere, at));
        assert_eq!(w.pause_plays, [c], "the pause is played before the move");
    }
}

#[cfg(test)]
mod subaction_tests {
    use super::*;

    #[test]
    fn a_flight_further_than_its_range_never_starts_and_one_in_place_turns_by_the_angle() {
        // 0x007A2B60: past 30 m, or with no straight way on the first step, -4; at the point and facing it, done; close in, the
        // turn clip follows the angle (45/120 degrees) and the facing turns with it.
        let any = |_: i32| true;
        let none = |_: i32| None;
        assert_eq!(fly(31.0, 0.0, 0.0, 1.0, true, true, &any, &none), Fly::Failed(-4));
        assert_eq!(fly(5.0, 0.0, 0.0, 1.0, true, false, &any, &none), Fly::Failed(-4));
        assert_eq!(fly(0.0, 0.0, 10.0, 1.0, true, true, &any, &none), Fly::Done);
        let Fly::Play { clip, facing, .. } = fly(0.5, 100.0, 10.0, 1.0, false, true, &any, &none) else {
            panic!("a turn in place plays");
        };
        assert_eq!((clip, facing), (0x120, 100.0));
        let Fly::Play { clip, .. } = fly(0.5, -170.0, 10.0, 1.0, false, true, &|c| c != 0x170, &none) else {
            panic!("a turn plays");
        };
        assert_eq!(
            clip, FLY_TURN_CLIP,
            "a turn clip the creature lacks leaves the plain turn"
        );
        let Fly::Play {
            clip,
            fraction,
            no_collision,
            ..
        } = fly(10.0, 0.0, 0.0, 1.0, false, true, &any, &none)
        else {
            panic!("a flight plays");
        };
        assert_eq!(
            (clip, fraction, no_collision),
            (FLY_TURN_CLIP, FLY_DEFAULT_EVENT_FRACTION, true)
        );
    }

    #[test]
    fn a_talk_to_the_dead_fails_and_waits_one_step_otherwise() {
        // 0x007A3700.
        let mut w = World::default();
        let area = w.add(
            crate::world::state::object::ObjectType::Area,
            "a",
            "a",
            w.module(),
            Vec3::ZERO,
        );
        let c = w.add(
            crate::world::state::object::ObjectType::Creature,
            "c",
            "c",
            area,
            Vec3::ZERO,
        );
        let mut started = false;
        assert_eq!(talk_waits(&w, c, &mut started), Ok(true));
        assert_eq!(talk_waits(&w, c, &mut started), Ok(false));
        w.set_dead_for_test(c, true);
        assert_eq!(talk_waits(&w, c, &mut false), Err(crate::game::combat::attack::FAILED));
    }

    fn seen(humanoid: bool) -> CombatSeen {
        CombatSeen {
            humanoid,
            weapons_drawn: false,
            has_current: false,
            moving: false,
            kept: false,
        }
    }
    fn none(_: i32) -> bool {
        false
    }

    const TREES_ONLY: CombatChange = CombatChange {
        draw: Draw::None,
        trees: Some(true),
    };

    /// 0x006ABB75..0x006ABBE0: a non-humanoid with no command queues row 100 and returns without SetCombatTrees.
    #[test]
    fn enter_combat_idle_non_humanoid_queues_enter_without_trees() {
        assert_eq!(
            enter_combat(seen(false), none),
            CombatChange {
                draw: Draw::Animation(ENTER),
                trees: None
            }
        );
        // Weapons drawn or moving change nothing for a non-humanoid (no WeaponsDrawn read on its path).
        let drawn = CombatSeen {
            weapons_drawn: true,
            moving: true,
            ..seen(false)
        };
        assert_eq!(enter_combat(drawn, none).draw, Draw::Animation(ENTER));
    }

    /// 0x006ABB9C..0x006ABBC9: the data's only writes are SetInteger(0, 100) and SetInteger(3, 1), which `PlayAnimationStart`
    /// (0x00744870) never reads: nLoops (the exe's int 2) and bBlendIn (int 7) stay 0, flag 4 clear. No loops, no play next,
    /// blending in; static, not the player's (QueueNewCommand's 1, 0).
    #[test]
    fn enter_command_is_row_100_with_no_loops_blending_in_static() {
        let c = enter_command();
        assert_eq!(c.kind, PLAY_ANIMATION);
        assert_eq!(ENTER, 100);
        assert_eq!(c.ints, vec![ENTER, 0, 0, 1]);
        assert!(c.is_static);
        assert!(!c.player_issued);
    }

    /// 0x006ABBC9: QueueNewCommand(0xE, data, front 1, static 1, player 0, override -1): in front of what is queued, the add
    /// behaviour commands.gda's.
    #[test]
    fn enter_command_queues_in_front() {
        let mut w = World::default();
        let area = w.add(
            crate::world::state::object::ObjectType::Area,
            "a",
            "a",
            w.module(),
            Vec3::ZERO,
        );
        let cr = w.add(
            crate::world::state::object::ObjectType::Creature,
            "c",
            "c",
            area,
            Vec3::ZERO,
        );
        w.add_command(
            cr,
            CommandData {
                kind: WAIT,
                ..CommandData::default()
            },
        );
        assert!(crate::game::commands::queue::queue_new_command(
            &mut crate::scripting::commands::Functions::new(&mut w),
            cr,
            enter_command(),
            -1,
            true
        ));
        assert_eq!(
            w.get(cr).unwrap().commands.front().map(|c| c.kind),
            Some(PLAY_ANIMATION)
        );
    }

    /// 0x006ABB73: a non-humanoid with a command current queues nothing and calls SetCombatTrees(1).
    #[test]
    fn enter_combat_busy_non_humanoid_only_sets_trees() {
        let busy = CombatSeen {
            has_current: true,
            ..seen(false)
        };
        assert_eq!(enter_combat(busy, none), TREES_ONLY);
    }

    /// 0x006ABA80: a humanoid with weapons drawn goes straight to SetCombatTrees(1), whatever its command or movement.
    #[test]
    fn enter_combat_drawn_humanoid_only_sets_trees() {
        for (has_current, moving) in [(false, false), (true, true)] {
            let drawn = CombatSeen {
                weapons_drawn: true,
                has_current,
                moving,
                ..seen(true)
            };
            assert_eq!(enter_combat(drawn, none), TREES_ONLY);
        }
    }

    /// 0x006ABA8F..0x006ABB14: undrawn with no command, the Sheathing queued and then SetCombatTrees(1).
    #[test]
    fn enter_combat_idle_undrawn_humanoid_queues_draw_and_sets_trees() {
        assert_eq!(
            enter_combat(seen(true), none),
            CombatChange {
                draw: Draw::Sheathing,
                trees: Some(true)
            }
        );
    }

    /// 0x006ABAE3..0x006ABB0F: SetInteger(0, 1), SetInteger(1, delay), QueueNewCommand(0x27, data, 0, 0, 0, 0, 0): at the back, not
    /// static, not the player's, override 0 (clears nothing).
    #[test]
    fn draw_command_is_a_sheathing_with_draw_flag_queued_at_the_back() {
        let c = sheathing_command(true, || 7);
        assert_eq!(c.kind, SHEATHING);
        assert_eq!(c.ints, vec![1, 7]);
        assert!(!c.is_static);
        assert!(!c.player_issued);
        let mut w = World::default();
        let area = w.add(
            crate::world::state::object::ObjectType::Area,
            "a",
            "a",
            w.module(),
            Vec3::ZERO,
        );
        let cr = w.add(
            crate::world::state::object::ObjectType::Creature,
            "c",
            "c",
            area,
            Vec3::ZERO,
        );
        w.add_command(
            cr,
            CommandData {
                kind: WAIT,
                ..CommandData::default()
            },
        );
        assert!(crate::game::commands::queue::queue_new_command(
            &mut crate::scripting::commands::Functions::new(&mut w),
            cr,
            c,
            0,
            false
        ));
        let kinds: Vec<i32> = w.get(cr).unwrap().commands.iter().map(|c| c.kind).collect();
        assert_eq!(
            kinds,
            vec![WAIT, SHEATHING],
            "override 0 clears nothing; the draw goes behind"
        );
    }

    /// 0x006ABA95..0x006ABABA: delay = max(min, 0) + rand() % (max - min), the draw's bounds 0 and 100.
    #[test]
    fn draw_delay_is_min_plus_rand_modulo_the_span() {
        let span = (WEAPON_DRAW_DELAY_MAX_MS - WEAPON_DRAW_DELAY_MIN_MS) as u32;
        for r in [0u32, 1, 99, 100, 12345, 0x7FFF] {
            let c = sheathing_command(true, || r);
            assert_eq!(c.ints[1], WEAPON_DRAW_DELAY_MIN_MS.max(0) + (r % span) as i32);
        }
        assert_eq!(sheathing_command(true, || 12345).ints[1], 45);
        assert_eq!(sheathing_command(true, || 0x7FFF).ints[1], 67);
    }

    /// 0x006ABAB2: one rand() from the C runtime's shared stream (0x008E6A8E) per draw, and none else.
    #[test]
    fn draw_delay_draws_once_from_the_crt_stream() {
        let mut stream = crate::random::Randoms::default();
        let mut other = stream;
        let want = other.crt_rand();
        let mut calls = 0;
        let c = sheathing_command(true, || {
            calls += 1;
            stream.crt_rand()
        });
        assert_eq!(calls, 1);
        assert_eq!(c.ints[1], (want % 100) as i32);
        assert_eq!(stream, other, "the stream stepped exactly once");
        // The first draw of an unseeded runtime is 41.
        assert_eq!(
            sheathing_command(true, || crate::random::Randoms::default().crt_rand()).ints[1],
            41
        );
    }

    /// 0x006ABB30: undrawn, a command current and moving, rows 100 and 0x6D inactive: the 0x6C overlay, then SetCombatTrees(1).
    #[test]
    fn enter_combat_moving_busy_humanoid_plays_draw_overlay() {
        let going = CombatSeen {
            has_current: true,
            moving: true,
            ..seen(true)
        };
        assert_eq!(
            enter_combat(going, none),
            CombatChange {
                draw: Draw::Overlay(OVERLAY_DRAW),
                trees: Some(true)
            }
        );
        assert_eq!(OVERLAY_DRAW, 0x6C);
        // Other rows active do not stop it.
        assert_eq!(
            enter_combat(going, |r| r == EXIT || r == OVERLAY_DRAW).draw,
            Draw::Overlay(OVERLAY_DRAW)
        );
    }

    /// 0x006ABB30: not moving, or row 100 or 0x6D active: nothing played, SetCombatTrees(1) still called.
    #[test]
    fn enter_combat_busy_humanoid_without_overlay_only_sets_trees() {
        let still = CombatSeen {
            has_current: true,
            ..seen(true)
        };
        assert_eq!(enter_combat(still, none), TREES_ONLY);
        let going = CombatSeen { moving: true, ..still };
        assert_eq!(enter_combat(going, |r| r == ENTER), TREES_ONLY);
        assert_eq!(enter_combat(going, |r| r == OVERLAY_SHEATHE), TREES_ONLY);
        assert_eq!(OVERLAY_SHEATHE, 0x6D);
    }

    const TREES_OFF: CombatChange = CombatChange {
        draw: Draw::None,
        trees: Some(false),
    };
    const NOTHING: CombatChange = CombatChange {
        draw: Draw::None,
        trees: None,
    };
    fn drawn_humanoid() -> CombatSeen {
        CombatSeen {
            weapons_drawn: true,
            ..seen(true)
        }
    }

    /// 0x006ABD38..0x006ABDA3: a non-humanoid with no command queues row 0x65 and returns without SetCombatTrees.
    #[test]
    fn leave_combat_idle_non_humanoid_queues_exit_without_trees() {
        assert_eq!(
            leave_combat(seen(false), none),
            CombatChange {
                draw: Draw::Animation(EXIT),
                trees: None
            }
        );
        // Byte +0xA, weapons and movement are a humanoid's alone: they change nothing here.
        let any = CombatSeen {
            weapons_drawn: true,
            moving: true,
            kept: true,
            ..seen(false)
        };
        assert_eq!(leave_combat(any, none).draw, Draw::Animation(EXIT));
    }

    /// 0x006ABD5F..0x006ABD8C: SetInteger(0, 0x65), SetInteger(3, 1), QueueNewCommand(0xE, data, front 1, static 1, player 0, -1).
    #[test]
    fn exit_command_is_a_static_play_animation_of_row_0x65_in_front() {
        assert_eq!(EXIT, 0x65);
        let c = exit_command();
        assert_eq!(c.kind, PLAY_ANIMATION);
        // The data's only writes are int 0 and the unread int 3 (0x00744870): no loops.
        assert_eq!(c.ints, vec![EXIT, 0, 0, 1]);
        assert!(c.is_static);
        assert!(!c.player_issued);
        let mut w = World::default();
        let area = w.add(
            crate::world::state::object::ObjectType::Area,
            "a",
            "a",
            w.module(),
            Vec3::ZERO,
        );
        let cr = w.add(
            crate::world::state::object::ObjectType::Creature,
            "c",
            "c",
            area,
            Vec3::ZERO,
        );
        w.add_command(
            cr,
            CommandData {
                kind: WAIT,
                ..CommandData::default()
            },
        );
        assert!(crate::game::commands::queue::queue_new_command(
            &mut crate::scripting::commands::Functions::new(&mut w),
            cr,
            exit_command(),
            -1,
            true
        ));
        assert_eq!(
            w.get(cr).unwrap().commands.front().map(|c| c.kind),
            Some(PLAY_ANIMATION)
        );
    }

    /// 0x006ABD36: a non-humanoid with a command current queues nothing and calls SetCombatTrees(0).
    #[test]
    fn leave_combat_busy_non_humanoid_turns_trees_off() {
        let busy = CombatSeen {
            has_current: true,
            ..seen(false)
        };
        assert_eq!(leave_combat(busy, none), TREES_OFF);
    }

    /// 0x006ABC3B: a humanoid whose combat record's byte +0xA is set ends there: no trees, no sheathe, no overlay.
    #[test]
    fn leave_combat_kept_humanoid_does_nothing() {
        for (weapons_drawn, moving) in [(true, false), (true, true), (false, false)] {
            let kept = CombatSeen {
                weapons_drawn,
                moving,
                kept: true,
                ..seen(true)
            };
            assert_eq!(leave_combat(kept, none), NOTHING);
        }
    }

    /// 0x006ABC48: a humanoid with weapons not drawn calls SetCombatTrees(0) and nothing else, whatever its movement.
    #[test]
    fn leave_combat_undrawn_humanoid_turns_trees_off() {
        assert_eq!(leave_combat(seen(true), none), TREES_OFF);
        let going = CombatSeen {
            moving: true,
            has_current: true,
            ..seen(true)
        };
        assert_eq!(leave_combat(going, none), TREES_OFF);
    }

    /// 0x006ABC55..0x006ABD2C: drawn and standing, the Sheathing queued and no SetCombatTrees; a command current does not matter.
    #[test]
    fn leave_combat_standing_drawn_humanoid_queues_sheathe_without_trees() {
        let sheathe = CombatChange {
            draw: Draw::Sheathing,
            trees: None,
        };
        assert_eq!(leave_combat(drawn_humanoid(), none), sheathe);
        let busy = CombatSeen {
            has_current: true,
            ..drawn_humanoid()
        };
        assert_eq!(leave_combat(busy, none), sheathe);
    }

    /// 0x006ABCE9..0x006ABD15: SetInteger(0, 0), SetInteger(1, delay), QueueNewCommand(0x27, data, 0, 0, 0, 0, 0): at the back, not
    /// static, not the player's, override 0 (clears nothing).
    #[test]
    fn sheathe_command_is_a_sheathing_without_draw_flag_queued_at_the_back() {
        let c = sheathing_command(false, || 0);
        assert_eq!(c.kind, SHEATHING);
        assert_eq!(c.ints, vec![0, WEAPON_SHEATHE_DELAY_MIN_MS]);
        assert!(!c.is_static);
        assert!(!c.player_issued);
        let mut w = World::default();
        let area = w.add(
            crate::world::state::object::ObjectType::Area,
            "a",
            "a",
            w.module(),
            Vec3::ZERO,
        );
        let cr = w.add(
            crate::world::state::object::ObjectType::Creature,
            "c",
            "c",
            area,
            Vec3::ZERO,
        );
        w.add_command(
            cr,
            CommandData {
                kind: WAIT,
                ..CommandData::default()
            },
        );
        assert!(crate::game::commands::queue::queue_new_command(
            &mut crate::scripting::commands::Functions::new(&mut w),
            cr,
            c,
            0,
            false
        ));
        let kinds: Vec<i32> = w.get(cr).unwrap().commands.iter().map(|c| c.kind).collect();
        assert_eq!(kinds, vec![WAIT, SHEATHING]);
    }

    /// 0x006ABCA1..0x006ABCC6: delay = max(min, 0) + rand() % (max - min), the sheathe's bounds 1000 and 3000; one draw of the C
    /// runtime's shared stream.
    #[test]
    fn sheathe_delay_is_min_plus_one_crt_rand_modulo_the_span() {
        let span = (WEAPON_SHEATHE_DELAY_MAX_MS - WEAPON_SHEATHE_DELAY_MIN_MS) as u32;
        for r in [0u32, 1, 1999, 2000, 12345, 0x7FFF] {
            assert_eq!(
                sheathing_command(false, || r).ints[1],
                WEAPON_SHEATHE_DELAY_MIN_MS + (r % span) as i32
            );
        }
        assert_eq!(sheathing_command(false, || 12345).ints[1], 1345);
        assert_eq!(sheathing_command(false, || 0x7FFF).ints[1], 1767);
        let mut stream = crate::random::Randoms::default();
        let mut other = stream;
        let want = other.crt_rand();
        let mut calls = 0;
        let c = sheathing_command(false, || {
            calls += 1;
            stream.crt_rand()
        });
        assert_eq!(calls, 1);
        assert_eq!(c.ints[1], 1000 + (want % 2000) as i32);
        assert_eq!(stream, other);
    }

    /// 0x006ABC4E..0x006ABC89: drawn and moving, rows 0x65 and 0x6C inactive: the 0x6D overlay, no command and no SetCombatTrees.
    #[test]
    fn leave_combat_moving_drawn_humanoid_plays_sheathe_overlay() {
        let going = CombatSeen {
            moving: true,
            ..drawn_humanoid()
        };
        assert_eq!(
            leave_combat(going, none),
            CombatChange {
                draw: Draw::Overlay(OVERLAY_SHEATHE),
                trees: None
            }
        );
        // Rows the leave does not test (100, 0x6D) do not stop it.
        assert_eq!(
            leave_combat(going, |r| r == ENTER || r == OVERLAY_SHEATHE).draw,
            Draw::Overlay(OVERLAY_SHEATHE)
        );
    }

    /// 0x006ABC62, 0x006ABC73: drawn and moving with row 0x65 or 0x6C active: nothing at all, no trees.
    #[test]
    fn leave_combat_moving_drawn_humanoid_with_exit_or_draw_active_does_nothing() {
        let going = CombatSeen {
            moving: true,
            ..drawn_humanoid()
        };
        assert_eq!(leave_combat(going, |r| r == EXIT), NOTHING);
        assert_eq!(leave_combat(going, |r| r == OVERLAY_DRAW), NOTHING);
    }
}
