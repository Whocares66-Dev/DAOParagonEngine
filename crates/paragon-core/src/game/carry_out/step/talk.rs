//! A conversation's start: the speaker walks up to its listener, turns to it where it walked to a spot, and talks
//! (sub-action 12, `CSSubActionHandler::Talk` 0x007A3700).
//!
//! For the game: a click on someone to talk, or a script's CommandStartConversation. The speaker walks within reach of
//! a listener with no interaction radius (sub-action 15, reach max(3, its personal space + 1)), or to the spot before
//! one that has a radius if it is farther than that spot (sub-action 14, then 40, the turn to face the listener), else
//! stays; then EVENT_TYPE_DIALOGUE (18) is run on the listener's script, its creator the speaker, on a copy of the
//! command's data ([`crate::game::carry_out::speak_to`]: string 0 the dialog named, and no resources). The walk runs as
//! every walk does: a door's 6 fails the command with -9 for the scripts to open the door.
//!
//! What happens, in order: the start ([`start_conversation_start`]) chooses the approach
//! ([`crate::game::carry_out::talk_approach`]) and puts the walk, the turn and the talk on the list; the talk's first
//! run ([`run`]) tests the listener (gone or dead: -1) and waits a step; its second speaks.
//!
//! In the exe: `Commands::StartConversationStart` 0x007452A0, `Talk` 0x007A3700.

use crate::game::carry_out;
use crate::game::carry_out::TalkApproach;
use crate::game::carry_out::step::CommandHost;
use crate::game::carry_out::step::StepCx;
use crate::game::carry_out::step::approach_ranged::{ApproachRanged, FLAG_ALLOW_DEAD};
use crate::game::carry_out::step::move_to_location::MoveToLocation;
use crate::game::carry_out::step::turn::{Toward, Turning};
use crate::game::carry_out::sub_actions::{Answer, Entry, SubAction};
use crate::game::combat::attack::reach;
use crate::game::commands::CommandData;
use crate::game::commands::SUCCESSFUL;
use crate::world::World;
use crate::world::game::Data;

/// `Commands::StartConversationStart` (0x007452A0) for a creature: the walk the approach asks
/// ([`crate::game::carry_out::talk_approach`]: the listener's interaction radius `GetInteractionRadius` 0x006953D0, the
/// speaker's personal space, the listener's place and its orientation as it stands, +0x130..+0x138, tilted or zero as
/// it may be, which `talk_approach` normalises in 3-D, `Vector3::Normalized` 0x00451A30 at 0x00745414), then the talk
/// (sub-action 12 on a copy of the command's data, its flag 0 cleared, 0x007455F9). The walk to a listener is
/// sub-action 15 within the reach, flag 13 the command's; to a spot, sub-action 14 on fresh data
/// (0x00745538..0x00745556: float 0 the speaker's personal space and vector 0 the spot, no int 2, so no weapon state),
/// then sub-action 40, the turn to the listener's place. A listener that is not there gets the talk alone, whose first
/// run fails (-1: the exe faults on a missing target, no check at 0x00745355). The follow's int 2 is the weapon-state
/// mode (`GetMovementMode` 0x00745250, stored at 0x007453D5), which sub-action 15's first run hands to `SetWeaponState`
/// (0x007AA493).
pub(in crate::game::carry_out) fn start_conversation_start(
    world: &World,
    tables: &dyn Data,
    object: u32,
    command: &CommandData,
) -> Vec<Entry> {
    let target = command
        .objects
        .first()
        .copied()
        .unwrap_or(crate::scripting::value::OBJECT_INVALID);
    let talk = Entry::giving_way(SubAction::Talk { target, waited: false });
    let (Some(listener), Some(speaker), Some(speaker_place)) =
        (world.place(target), world.model_state(object), world.place(object))
    else {
        return vec![talk];
    };
    let personal_space = reach::per_space_of(tables, speaker.appearance);
    let approach = carry_out::talk_approach(
        listener.interaction_radius,
        personal_space,
        listener.position,
        listener.orientation,
        speaker_place.position,
    );
    match approach {
        TalkApproach::Follow { reach } => {
            let walk = ApproachRanged {
                mode: crate::ai::drive::creature_movement_mode(world, object),
                ..ApproachRanged::new(target, (reach, 0.0), command.flag(FLAG_ALLOW_DEAD))
            };
            vec![Entry::giving_way(SubAction::ApproachRanged(walk)), talk]
        }
        TalkApproach::ToSpot { spot, range, face } => vec![
            Entry::giving_way(SubAction::MoveToLocation(MoveToLocation::new(
                Some(spot),
                (range, 0.0),
                0,
            ))),
            Entry::giving_way(SubAction::Turn(Turning::new(Toward::Point(face)))),
            talk,
        ],
        TalkApproach::Here => vec![talk],
    }
}

/// One run of the talk (`CSSubActionHandler::Talk` 0x007A3700): the listener gone or dead fails the command (-1,
/// `JZ`/`JNZ 0x007a37f8` at 0x007A3741 and 0x007A3750); the first run sets flag 0 (`waited`) and waits a step
/// ([`crate::game::carry_out::talk_waits`]); the next runs EVENT_TYPE_DIALOGUE on the listener at once and is done
/// ([`crate::game::carry_out::speak_to`], 0x007A37DF).
pub(super) fn run<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, target: u32, waited: &mut bool) -> Answer {
    let speaker = cx.object;
    match carry_out::talk_waits(cx.game.world, target, waited) {
        Err(answer) => return Answer::Failed(answer),
        Ok(true) => return Answer::GoingOn,
        Ok(false) => {}
    }
    let Some(command) = cx.game.world.orders(speaker).and_then(|o| o.current.clone()) else {
        return Answer::GoingOn;
    };
    let now = cx.now;
    host.say(format!("{now:.2} s: object {speaker} talks to {target}"));
    match carry_out::speak_to(cx.game, target, speaker, &command) {
        SUCCESSFUL => Answer::Done,
        failure => Answer::Failed(failure),
    }
}
