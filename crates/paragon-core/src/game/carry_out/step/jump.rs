//! A jump as a step of its command (sub-actions 32 and 33, `CSSubActionHandler::JumpToObject` 0x007A3C80 and
//! `JumpToLocation` 0x007A4100).
//!
//! For the game: a creature put at once at a place or beside an object, as the party is gathered at an area's arrival
//! and scripts move a creature out of sight. The command's start (`Commands::JumpToObjectStart` 0x007426D0,
//! `JumpToLocationStart` 0x00742770) puts the one step on the list; its run ([`run`]) finds where the command aims,
//! then the safe spot about it, and places the creature there, done in that run, or fails.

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
    target_object: Option<u32>,
    reachable: bool,
}

/// One run of a jump on its command's data: to a location's place or to an object's; a target that is not there fails
/// the command (`crate::game::carry_out::no_target_status`).
pub(super) fn run<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>) -> Answer {
    let (object, now) = (cx.object, cx.now);
    let Some(args) = cx
        .game
        .world
        .orders(object)
        .and_then(|o| o.current.as_ref())
        .map(|c| JumpArgs {
            kind: c.kind,
            location: c.location,
            target_object: c.objects.first().copied(),
            reachable: carry_out::jump_reachable(c),
        })
    else {
        return Answer::GoingOn;
    };
    let target = match args.kind {
        JUMP_TO_LOCATION => args.location.map(|l| l.position),
        _ => args
            .target_object
            .and_then(|o| cx.game.world.place(o))
            .map(|o| o.position),
    };
    let Some(target) = target else {
        if let Some(objects) = cx
            .game
            .world
            .orders(object)
            .and_then(|o| o.current.as_ref())
            .map(|c| &c.objects)
        {
            host.log(&format!(
                "{now:.2} s: object {object} has no target to jump to ({objects:?})"
            ));
        }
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
    let jump_area = (kind == JUMP_TO_LOCATION).then(|| {
        args.location
            .map_or(crate::scripting::value::OBJECT_INVALID, |l| l.area)
    });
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
        // before the safe spot is asked, so a jump that finds none stands in it too; the host plays it (a `PausePlay`
        // told). Its fourth argument lets the creature go of its pair (`after_play`, 0x006AA83B).
        cx.game
            .world
            .tell(crate::animation::play::PausePlay { creature: object });
        // The play begins the creature's root motion anew (`CCObject::Play` 0x0069B3D0 calls `PlayOnAnimBase`
        // 0x006958F0 with its root motion byte set, so `PlayCurrentAnimation` 0x00A5F9C0 runs `RootMotion::Start`
        // 0x00A65BD0 and `RootMotion::Init` 0x00A65C80 follows): the pause's clip held only where it has a gob track,
        // the place and facing the creature's as the call is made, before the jump moves it (SetPosition at
        // 0x007A4319). A clip held before it (a walk's stop, a turn) is let go: left running, its place from before the
        // jump would carry the creature back toward where it jumped from (#604).
        restart_root_motion(cx.game.world, host, object, crate::game::performing::PAUSE_ROW);
        sync_align::after_play(cx.game.world, object, crate::game::performing::PAUSE_ROW, true);
    }
    let mut face = None;
    let mut jump_area = jump_area;
    let target = match (kind, args.target_object) {
        (JUMP_TO_OBJECT, Some(to)) => {
            // JumpToObject's refusal of a jump to itself (the two ids equal, 0x007A3D1E): -3 before anything is drawn.
            // Its refusal of a dead creature (slot 0x1D0 answering 1, 0x007A3CFB) is not reached: the dead step no
            // commands (`step_commands`).
            if to == object {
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
    // The grid asked is the creature's area's: a location in another area has none here to ask.
    let same_area = jump_area.is_none_or(|a| cx.game.world.place(object).is_some_and(|o| o.area == a));
    let target = match cx.game.world.walk_grid_of(object).filter(|_| same_area) {
        Some(g) => {
            // Reachable: a jump to a location asks its command's flag 0 (0x007A4166, kept 0x007A4178, pushed
            // 0x007A4272..0x007A427D), which CommandJumpToLocation sets (0x00670010); a jump to an object asks 0 (`push
            // 0` at 0x007A3F20). DAOLib PATHFINDING.md a91beef.
            if let Some(spot) = host.jump_spot(g, target, reach, args.reachable, &probe) {
                spot
            } else {
                // GetSafeLocation answered other than 1 (`JNZ` 0x007A42A4 to 0x007A436C): the movement path is
                // cleared (`MovementPath::Clear` 0x00A62F30 on `Movement`, no stop requested) and the sub-action
                // answers -1.
                if kind == JUMP_TO_LOCATION {
                    host.controller_mut().clear_path();
                }
                return Answer::Failed(crate::game::combat::attack::FAILED);
            }
        }
        None => target,
    };
    // The safe spot found (GetSafeLocation answered 1: 0x007A3F40 in JumpToObject 0x007A3C80, 0x007A42A1 in
    // JumpToLocation 0x007A4100), the creature's sync effects end before it is placed
    // (`EffectsHolder::RemoveSyncEffects` 0x007A0DC0, called at 0x007A3F48 and 0x007A42AD on its holder +0x70).
    sync_pair::remove_sync_effects(cx.game, object);
    // Then the creature lets go of its pair: `SyncAlign::SetRate(0)` (0x007A3F5B, 0x007A42C0) and `StopPartnerRate`
    // (0x007A3F62, 0x007A42C7), on the safe spot found (JumpToLocation's 0x007A42A4).
    sync_align::set_rate(cx.game.world, object, 0.0); // CALL 0x007C1690 at 0x007A42C0, 0x007A3F5B
    sync_align::stop_partner_rate(cx.game.world, object); // CALL 0x007C1EA0 at 0x007A42C7, 0x007A3F62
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
        host.controller_mut().stop_movement(true);
        return Answer::Done;
    }
    // The jump ends in SetPosition, whose snap (0x006B1790, placement.rs) moves the creature off a shape or another
    // creature's controller its capsule would overlap there.
    let target = placement::snap_placement(cx.game.world, cx.game.tables, object, target);
    // SetPositionBase stores the place at once: the next creature's jump this frame (a party sent to one waypoint)
    // reads it among the creatures' discs. A jump to a location then stores the location's orientation vector as it is
    // (`CCObject::SetOrientation` at 0x007A4359 in `CSSubActionHandler::JumpToLocation` 0x007A4100), (0, 0, 0) for one
    // never set; the model takes its yaw (0x00A5CBE0).
    if kind == JUMP_TO_LOCATION
        && let Some(l) = args.location
    {
        face = Some(l.vector());
    }
    if let Some(o) = cx.game.world.place_mut(object) {
        o.position = target;
        match (kind, args.location, face) {
            (JUMP_TO_LOCATION, Some(l), _) => o.orientation = l.vector(),
            (_, _, Some(facing)) => o.orientation = facing,
            _ => {}
        }
    }
    if let Some(facing) = face {
        host.controller_mut().orientation = facing;
    }
    // The jump commands re-attach the creature's own areas of effect (0x006B3070, DAOLib dev/script_commands/aoe.md):
    // they are set where it landed, as walking never does.
    aoe::carry_attached(cx.game, object);
    host.controller_mut().stop_movement(true);
    Answer::Done
}

/// The speed `CSSubActionHandler::JumpToLocation` (0x007A4100) plays the pause at: the 1.0 of `Play(1, 1.0, -2.0, 1)`
/// (0x007A41F5), the rate `RootMotion::Start` (0x00A65BD0) keeps. `CCObject::Play` (0x0069B3D0) first moves a pause's
/// speed by a draw of the C runtime's `rand()` (0x0069B478); that draw is the row player's, made as it plays the row,
/// and the rate it would give the record shows only for a pause clip holding a gob track.
const PAUSE_PLAY_SPEED: f32 = 1.0;

/// `RootMotion::Start` (0x00A65BD0) and `RootMotion::Init` (0x00A65C80) on a creature's record as a play of `row` makes
/// them (`PlayOnAnimBase` 0x006958F0 with its root motion byte set): the row's clip held where it has a gob track
/// ([`CommandHost::row_root_clip`]), else none; the time 0, the place and facing the creature's now, the rate the play's,
/// both scales 1; the placement's targets, its end time and the flags +0x68..+0x6A left as they were. A clip with a gob
/// track is named by its row, as the record's clip is (+0xC).
fn restart_root_motion<N>(world: &mut crate::world::World, host: &dyn CommandHost<N>, object: u32, row: i32) {
    let Some(&crate::world::state::object::place::Place {
        position, orientation, ..
    }) = world.place(object)
    else {
        return;
    };
    let clip = host.row_root_clip(world, row);
    let held = clip.is_some();
    if let Some(c) = world.creature_mut(object) {
        c.root_motion.play(clip, position, orientation, PAUSE_PLAY_SPEED);
        if held {
            c.root_motion.name_row(row);
        }
    }
}
