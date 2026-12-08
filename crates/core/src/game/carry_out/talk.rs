//! Conversation approach, wait step, and dialogue event delivery (`StartConversationStart` 0x007452A0,
//! `CSSubActionHandler::Talk` 0x007A3700).

use crate::game::Game;
use crate::game::commands::{CommandData, SUCCESSFUL};
use crate::math::Vec3;
use crate::scripting::delivery;
use crate::scripting::events::EventData;
use crate::world::World;

/// The least reach of a conversation's walk to an object with no interaction radius ([`talk_approach`]: max(3, PerSpace
/// + 1)).
pub(crate) const TALK_REACH: f32 = 3.0;

/// What a conversation's start walks before it speaks (`Commands::StartConversationStart` 0x007452A0).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TalkApproach {
    /// The target has no interaction radius: sub-action 15 (move to the object) within `reach`, max(3, the speaker's
    /// PerSpace + 1) (the double 0x00AF0C38 = 3.0, the float 0x00B0F268 = 1.0).
    Follow { reach: f32 },
    /// The target has one, and the speaker is farther from it than its spot: sub-action 14 to `spot`, the target's
    /// place plus its facing times (radius + the speaker's PerSpace, `CCCreature::PersonalSpace`, slot 0x9C), float 0
    /// the speaker's PerSpace (`range`); then sub-action 40, the speaker turned to face the target's place (`face`).
    ToSpot { spot: Vec3, range: f32, face: Vec3 },
    /// The target has one and the speaker is no farther from it than its spot: no walk and no turn, it speaks where it
    /// stands.
    Here,
}

/// [`TalkApproach`] from the target's interaction radius (`GetInteractionRadius` 0x006953D0), the speaker's PerSpace,
/// the target's place and facing (its orientation vector as it stands, +0x130..+0x138, normalised here as the exe does
/// it at 0x00745414), and the speaker's place. The distances compared are squared and in 3D.
pub(crate) fn talk_approach(
    radius: f32,
    personal_space: f32,
    target: Vec3,
    facing: Vec3,
    speaker: Vec3,
) -> TalkApproach {
    // 0x00745357 `call GetInteractionRadius`; 0x00745368 `test ah, 0x44; jp radius_branch`: a radius of 0 follows.
    // 0x0074537A `fld [0x00b0f268]` (1.0) `fadd` PerSpace (+0x7B0 -> +0x60); 0x00745386 `fld double [0x00af0c38]`
    // (3.0), `fcom`, 0x00745392 `test ah, 0x41`: the larger is float 0.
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

/// `CSSubActionHandler::Talk` (sub-action 12, 0x007A3700), first step: the target must exist and be alive (else -1, the
/// command fails); the step sets flag 0 and answers 0, so the command waits one step before it speaks. True where it
/// must wait now (`started` is the sub-action's flag 0, set here).
pub(crate) fn talk_waits(world: &World, target: u32, started: &mut bool) -> Result<bool, i32> {
    if world.get(target).is_none() || world.is_dead(target) {
        return Err(crate::game::combat::attack::FAILED);
    }
    Ok(!std::mem::replace(started, true))
}

/// script.ldf's `EVENT_TYPE_DIALOGUE`, the type `CSSubActionHandler::Talk` (0x007A3700) gives its event (`MOV dword ptr
/// [EAX+0x20],0x12` at 0x007A37C0).
pub(crate) const EVENT_TYPE_DIALOGUE: i32 = 18;

/// `CSSubActionHandler::Talk` (sub-action 12, 0x007A3700), second step: EVENT_TYPE_DIALOGUE run on the target's script.
/// The event is built on a copy of the sub-action's data (`CScriptEvent::CScriptEvent` 0x0069BB30 over
/// `CDataArrays_copy` 0x00A5B4A0), which is the command's (`StartConversationStart` 0x007452A0): object 0 the target,
/// string 0 the dialog named (`COMMANDSTARTCONVERSATION` 0x0066E1F0: `SetObject(0)`, `SetString(0)`), and whatever ints
/// and floats the scripts set on it. Its creator is the speaker (`+0x24` from the owner's id, 0x007A37D4). Its
/// resources are none: the constructor leaves the list null (+0x48, 0x0069BB83), which `GetEventResource` reads
/// (`CScriptEvent::GetResource` 0x0069C0F0), so resource 0 reads empty. The event runs at once on the target's script
/// (`CCObject::RunEventScript`, the call at 0x007A37DA), and the step is then done with success (1, 0x007A37DF). A
/// target gone or dead by now fails it (-1, `JZ`/`JNZ 0x007a37f8` at 0x007A3741 and 0x007A3750) and nothing is said.
/// Answers the status. The data's flag 0, set by the first step ([`talk_waits`]), is not kept: an event's flags are
/// read by no script command. Nor are the data's two vector lists (+0x18, +0x1C), which the copy takes too: a
/// start-conversation command has none (its constructor sets object 0 and string 0 alone).
pub(crate) fn speak_to(game: &mut Game<'_>, target: u32, speaker: u32, command: &CommandData) -> i32 {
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
