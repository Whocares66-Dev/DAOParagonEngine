//! A jump as a step of its command (sub-actions 32 and 33, `CSSubActionHandler::JumpToObject` 0x007A3C80 and
//! `JumpToLocation` 0x007A4100).
//!
//! For the game: a creature put at once at a place or beside an object, as the party is gathered at an area's arrival
//! and scripts move a creature out of sight. The command's start (`Commands::JumpToObjectStart` 0x007426D0,
//! `JumpToLocationStart` 0x00742770) puts the one step on the list; its run ([`run`]) finds where the command aims,
//! then the safe spot about it, and places the creature there, done in that run, or fails.

use crate::ai::pathfinding::placement::SafeLocationAsk;
use crate::animation::sync_align;
use crate::game::carry_out;
use crate::game::carry_out::step::CommandHost;
use crate::game::carry_out::step::StepCx;
use crate::game::carry_out::sub_actions::Answer;
use crate::game::combat::aoe;
use crate::game::commands::JUMP_TO_LOCATION;
use crate::game::commands::JUMP_TO_OBJECT;
use crate::game::commands::Location;
use crate::game::commands::script_commands;
use crate::game::effects::sync_pair;
use crate::game::party::follow;
use crate::math::Vec3;
use crate::world::placement;

/// The `Copy` fields a jump reads off its command, extracted without cloning `CommandData`.
#[derive(Clone, Copy)]
struct JumpArgs {
    kind: i32,
    location: Option<Location>,
    /// Object 0: a jump to an object's target, a jump to a location's area.
    target_object: Option<u32>,
    reachable: bool,
}

/// One run of a jump on its command's data: to a location's place or to an object's; a target that is not there fails
/// the command (`crate::game::carry_out::no_target_status`).
pub(super) fn run<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>) -> Answer {
    let (object, now) = (cx.object, cx.now);
    let Some(command) = cx.current() else {
        return Answer::GoingOn;
    };
    let args = JumpArgs {
        kind: command.kind,
        location: command.location(),
        target_object: command.objects.first().copied(),
        reachable: carry_out::jump_reachable(command),
    };
    let target = match args.kind {
        JUMP_TO_LOCATION => args.location.map(|l| l.position),
        _ => args
            .target_object
            .and_then(|o| cx.game.world.place(o))
            .map(|o| o.position),
    };
    let Some(target) = target else {
        let objects = &command.objects;
        host.log(&format!(
            "{now:.2} s: object {object} has no target to jump to ({objects:?})"
        ));
        return Answer::Failed(carry_out::no_target_status(args.kind));
    };
    jump(cx, host, args, target)
}

/// A jump (`Commands::JumpToObjectStart` 0x007426D0 adds sub-action 32, `JumpToLocationStart` 0x00742770 sub-action 33,
/// and each answers 0 for no object; their reach is [`crate::game::carry_out::jump_reach`]; DAOLib dev/PATHFINDING.md,
/// B): to GetSafeLocation's point about the target, reachable, on the ground; with none the command fails and the
/// creature stays. Without a grid, the target as given. A jump to an object (`CSSubActionHandler::JumpToObject`
/// 0x007A3C80) aims where [`crate::game::party::follow::jump_spot`] puts it by the target's kind, turned as it says, in
/// the target's area. A jump to a location (`CSSubActionHandler::JumpToLocation` 0x007A4100) first plays the pause,
/// past its refusals and whether or not a safe spot is then found (0x007A41F5).
fn jump<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, args: JumpArgs, target: Vec3) -> Answer {
    let object = cx.object;
    let kind = args.kind;
    // JumpToLocation's own refusals (`CSSubActionHandler::JumpToLocation` 0x007A4100): the creature dead (slot 0x1D0
    // answering 1, 0x007A41A5) or the location's area none (`GetAreaById` null, 0x007A41AD) fails the command; a
    // creature in no area that is a hero (+0x7D4 is 1) answers 0, the sub-action left as it is (0x007A41CA).
    // The area is the command's object 0 (`GetObject(0)`, -1 where there is none).
    let jump_area =
        (kind == JUMP_TO_LOCATION).then(|| args.target_object.unwrap_or(crate::scripting::value::OBJECT_INVALID));
    if let Some(area) = jump_area {
        let world = &*cx.game.world;
        if world.creature_dead(object)
            || world
                .get(area)
                .is_none_or(|a| a.kind != crate::world::state::object::ObjectType::Area)
        {
            return Answer::Failed(crate::game::combat::attack::FAILED);
        }
        let in_area = world.place(object).and_then(|o| world.get(o.area)).is_some();
        if !in_area && world.is_hero(object) {
            return Answer::GoingOn;
        }
        // Past its refusals the jump plays the pause (slot 0xB0, `CCCreature::Play(1, 1.0, -2.0, 1)` at 0x007A41F5),
        // before the safe spot is asked, so a jump that finds none stands in it too ([`crate::animation::play::played`],
        // the host showing it): the creature's root motion begun anew, the place
        // and facing the creature's as the call is made, before the jump moves it (SetPosition at 0x007A4319), and
        // its pair let go (the fourth argument, 0x006AA83B). A clip held before it (a walk's stop, a turn) is let go:
        // left running, its place from before the jump would carry the creature back toward where it jumped from
        // (#604).
        let pause = crate::game::performing::PAUSE_ROW;
        let fifth = crate::game::performing::BLEND_CODE_FIFTH;
        crate::animation::play::played(cx.game.world, cx.game.tables, object, pause, 1.0, fifth, true);
    }
    let mut face = None;
    let mut jump_area = jump_area;
    let target = match (kind, args.target_object) {
        (JUMP_TO_OBJECT, Some(to)) => {
            // JumpToObject's refusals of a dead creature (slot 0x1D0 answering 1, 0x007A3CFB) and of a jump to itself
            // (the two ids equal, 0x007A3D1E): -3 before anything is drawn.
            if to == object || cx.game.world.creature_dead(object) {
                return Answer::Failed(crate::game::commands::INVALID_DATA);
            }
            // Where the target's kind puts the creature and the way it is turned there (`jump_spot`).
            let (spot, facing) = follow::jump_spot(cx.game, object, to).unwrap_or((target, None));
            face = facing;
            // The area is the target's (`CCObject::Area` 0x00695180 of the target at 0x007A3EE4); one in none answers
            // -1 (0x007A3EED).
            let world = &*cx.game.world;
            let area = world.place(to).map(|t| t.area).filter(|&a| {
                world
                    .get(a)
                    .is_some_and(|a| a.kind == crate::world::state::object::ObjectType::Area)
            });
            let Some(area) = area else {
                return Answer::Failed(crate::game::combat::attack::FAILED);
            };
            jump_area = Some(area);
            // `MovementPath::Clear` (0x00A62F30 on `Movement`, 0x007A3F00) before the safe-location search.
            host.controller_mut().clear_path();
            spot
        }
        // JumpToLocation (0x007A4100): a party member sent onto the controlled creature's own spot takes its slot of
        // the arrival formation (0x007A426A, `PlaceInPartyFormation` 0x006AA440).
        (JUMP_TO_LOCATION, _) => follow::place_near_controlled_in_formation(cx.game, object, target),
        _ => target,
    };
    let reach = carry_out::jump_reach(kind);
    // Both executors call GetSafeLocation with creatureCheck 1 (0x007A4100 and JumpToObject's, DAOLib
    // dev/PATHFINDING.md section 8B): the spot is clear of the other creatures' discs, so a party sent to one waypoint
    // stands apart, not stacked. Read 2026-11-01 (paragon-agent-2, two readings): the segment test 0x0073D780 returns
    // blocked where CreatureContactTest 0x0073D570 answers false for a disc it crosses, and with its modes 0 (the
    // trailing arguments here) it always does: any disc blocks.
    let probe = placement::safe_probe(cx.game.world, cx.game.tables, object, true);
    // The area asked is the destination's (`area->GetSafeLocation`, 0x007A3F20 and 0x007A4294: the target's area, the
    // location's object 0), the creature's own for a jump that names none; a destination with no walk grid loaded
    // takes the point as it is.
    let area = jump_area.or_else(|| cx.game.world.place(object).map(|o| o.area));
    // Reachable: a jump to a location asks its command's flag 0 (0x007A4166, kept 0x007A4178, pushed
    // 0x007A4272..0x007A427D), which CommandJumpToLocation sets (0x00670010); a jump to an object asks 0 (`push 0` at
    // 0x007A3F20). Both snap from a least radius of 0 (CSSubActionHandler.cpp's two calls). DAOLib PATHFINDING.md
    // a91beef.
    let ask = SafeLocationAsk {
        min_radius: 0.0,
        max_radius: reach,
        reachable: args.reachable,
        snap: true,
    };
    let grid = area.and_then(|a| cx.game.world.walk_grid(a));
    let target = match cx
        .game
        .tables
        .get_safe_location(cx.game.world, grid, target, ask, &probe)
    {
        Some(placement::SafeSearch::Found(spot)) => spot,
        None => target,
        Some(_) => {
            // GetSafeLocation answered other than 1 (`JNZ` 0x007A42A4 to 0x007A436C): the movement path is cleared
            // (`MovementPath::Clear` 0x00A62F30 on `Movement`, no stop requested) and the sub-action answers -1.
            if kind == JUMP_TO_LOCATION {
                host.controller_mut().clear_path();
            }
            return Answer::Failed(crate::game::combat::attack::FAILED);
        }
    };
    // The safe spot found (GetSafeLocation answered 1: 0x007A3F40 in JumpToObject 0x007A3C80, 0x007A42A1 in
    // JumpToLocation 0x007A4100), the creature's sync effects end before it is placed
    // (`EffectsHolder::RemoveSyncEffects` 0x007A0DC0, called at 0x007A3F48 and 0x007A42AD on its holder +0x70).
    sync_pair::remove_sync_effects(cx.game, object);
    // Then the creature lets go of its pair: `SyncAlign::SetRate(0)` (0x007A3F5B, 0x007A42C0) and `StopPartnerRate`
    // (0x007A3F62, 0x007A42C7), on the safe spot found (JumpToLocation's 0x007A42A4).
    sync_align::set_rate(cx.game.world, object, 0.0); // CALL 0x007C1690 at 0x007A42C0, 0x007A3F5B
    sync_align::stop_partner_rate(cx.game.world, object); // CALL 0x007C1EA0 at 0x007A42C7, 0x007A3F62
    if kind == JUMP_TO_LOCATION {
        host.controller_mut().clear_path();
    }
    // A location in another area (the creature's current area differing, 0x007A42F3): the creature is added to it
    // through slot 0xF8 (`SetLocation`, which carries the areas of effect it holds there), the orientation stored as it
    // is (0x007A4359). An object in another area (slot 0xA0 of the creature differing from the target's, 0x007A3F75):
    // the same slot 0xF8 with the spot alone (0x007A40C9), the orientation left. Left: the controlled creature's own
    // jump there, an area-list transition (`SetGameMode(9)` with the spot as its arrival point, 0x007A3FB0-0x007A4094),
    // which the host's transition (`World::ask_area_transition`, an area and a waypoint by tag) cannot carry; it is
    // moved as any other.
    if let Some(area) = jump_area
        && cx.game.world.place(object).is_some_and(|o| o.area != area)
    {
        let orientation = (kind == JUMP_TO_LOCATION)
            .then(|| args.location.map(|l| l.vector()))
            .flatten();
        script_commands::set_location(cx.game, object, area, target, orientation);
        return Answer::Done;
    }
    placement::set_position(cx.game.world, cx.game.tables, object, target, false);
    // JumpToLocation sets orientation after attaching the areas, JumpToObject before.
    if kind == JUMP_TO_LOCATION {
        aoe::carry_attached(cx.game, object);
        face = args.location.map(|l| l.vector());
    }
    if let Some(facing) = face {
        if let Some(place) = cx.game.world.place_mut(object) {
            place.orientation = facing;
        }
        host.controller_mut().orientation = facing;
    }
    if kind == JUMP_TO_OBJECT {
        aoe::carry_attached(cx.game, object);
    }
    Answer::Done
}
