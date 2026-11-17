//! Sub-action 12, `CSSubActionHandler::Talk`, and CommandStartConversation's start.

use crate::game::carry_out::TalkApproach;
use crate::game::carry_out::carrying::Carrying;
use crate::game::carry_out::carrying::Follow;
use crate::game::carry_out::search::Searching;
use crate::game::carry_out::search::Then;
use crate::game::carry_out::search::step_search;
use crate::game::carry_out::step::CommandHost;
use crate::game::carry_out::step::StepCx;
use crate::game::carry_out::step::approach_ranged::FLAG_ALLOW_DEAD;
use crate::game::carry_out::step::move_to_location::arrive;
use crate::game::carry_out::step::move_to_location::move_to_location;
use crate::game::commands::CommandData;
use crate::world::World;

/// Sub-action 12's first step (`crate::game::carry_out::talk_waits`, Talk 0x007A3700): a target gone or dead fails the command (-1); else the
/// talk waits a step, and the next speaks ([`Carrying::talk_due`]).
pub(in crate::game::carry_out) fn begin_talk(world: &mut World, carrying: &mut Carrying, target: u32, speaker: u32) {
    let mut started = false;
    match crate::game::carry_out::talk_waits(world, target, &mut started) {
        Ok(_) => carrying.talk_due = Some(target),
        Err(answer) => world.complete(speaker, answer),
    }
}

/// A conversation, as CommandStartConversation's start does it ([`crate::game::carry_out::talk_approach`], 0x007452A0): the speaker walks within
/// reach of a target with no interaction radius (sub-action 15, reach max(3, PerSpace + 1)), or to the spot before one that
/// has a radius, if it is farther than that spot (sub-action 14, float 0 its PerSpace), else stays; then EVENT_TYPE_DIALOGUE
/// (18) is run on the target's script, its creator the speaker, on a copy of the command's data ([`crate::game::carry_out::speak_to`]: string 0
/// the dialog named, and no resources). After a walk to a spot the speaker first turns to face the target (sub-action 40: `talk_face`, taken at the walk's
/// end). The walk runs the move update 0x007A9130 from its first run (0x007AA200, 0x007A99B0): its search answers as a move's
/// ([`step_search`]), a door's 6 failing the command with -9 for the scripts to open the door.
/// Not kept: the follow's int 2 (`GetMovementMode` 0x00745250, stored at 0x007453D5), which only sub-action 15's first run
/// reads for its `SetWeaponState` (0x007AA200 at 0x007AA4AB), a part of that handler [`step_search`] does not model for any
/// walk.
pub(super) fn begin_conversation<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, command: &CommandData) {
    let object = cx.object;
    let target = command
        .objects
        .first()
        .copied()
        .unwrap_or(crate::scripting::value::OBJECT_INVALID);
    // The target's orientation as it stands, +0x130..+0x138 (0x007453EC..0x0074540A), tilted or zero as it may be:
    // `talk_approach` normalises it in 3-D (`Vector3::Normalized` 0x00451A30, CALL at 0x00745414).
    let Some((there, radius, facing)) =
        cx.f.world
            .get(target)
            .map(|o| (o.position, o.interaction_radius, o.orientation))
    else {
        // The exe faults on a missing target (no check at 0x00745355).
        cx.f.world.complete(object, crate::game::combat::attack::FAILED);
        return;
    };
    let personal_space = crate::game::combat::attack::reach::per_space(cx.f, object);
    let here = host.here();
    let c = host.parts().0;
    c.talk_face = None;
    let (goal, range, follows) =
        match crate::game::carry_out::talk_approach(radius, personal_space, there, facing, here) {
            TalkApproach::Follow { reach } => {
                if crate::game::carry_out::within_talk_reach(here.xy(), there.xy(), reach) {
                    begin_talk(cx.f.world, c, target, object);
                    return;
                }
                (there, (reach, 0.0), true)
            }
            TalkApproach::ToSpot { spot, range, face } => {
                c.talk_face = Some(face);
                // Sub-action 14's first run ([`move_to_location`]) on the start's fresh data (0x00745538..0x00745556: float 0 and vector 0,
                // no int 2, so no weapon state): a speaker already within its PerSpace of the spot has arrived, and the turn
                // (sub-action 40) and the talk follow as after the walk.
                let Some((spot, range)) = move_to_location(cx, host, spot, (range, 0.0), 0) else {
                    host.parts().0.talking = Some(target);
                    let update_ms = cx.update_ms;
                    arrive(cx, host, update_ms);
                    return;
                };
                (spot, range, false)
            }
            TalkApproach::Here => {
                begin_talk(cx.f.world, c, target, object);
                return;
            }
        };
    let c = host.parts().0;
    c.follow = follows.then_some(Follow {
        command: command.id,
        target,
        seen: there.xy(),
        range,
        allow_dead: command.flag(FLAG_ALLOW_DEAD),
    });
    c.searching = Some(Searching {
        command: command.id,
        goal,
        range,
        calls: 0,
        then: Then::Talk { target },
    });
    step_search(cx, host);
}
