//! Sub-action 21, `CSSubActionHandler::UseObject`, and `ApproachMelee`'s walk to a use spot.

use crate::game::approach;
use crate::game::approach::Approach;
use crate::game::carry_out::carrying::Using;
use crate::game::carry_out::search::Searching;
use crate::game::carry_out::search::Then;
use crate::game::carry_out::search::step_search;
use crate::game::carry_out::search::use_spot_floor;
use crate::game::carry_out::step::CommandHost;
use crate::game::carry_out::step::Outcome;
use crate::game::carry_out::step::StepCx;
use crate::game::carry_out::step::current_id;
use crate::game::carry_out::step::move_to_location::arrive;
use crate::game::carry_out::step::move_to_location::fail_walk;
use crate::game::commands::CommandData;
use crate::game::commands::SUCCESSFUL;
use crate::game::commands::USE_OBJECT;
use crate::math::Vec2;
use crate::math::Vec3;
use crate::world::World;

/// The use itself, sub-action 21 (`CSSubActionHandler::UseObject` 0x007A78F0) on arrival: the target gone or dead (-3) or out
/// of the user's line of sight (-1, `Combat::LineOfSight`: the placeable branch's ray) fails the command at once
/// ([`crate::game::carry_out::use_check`]); a target that is not a placeable is done with no event; a body bag whose creature is still there
/// is filled (0x006B9620, [`crate::game::items::loot::fill_body_bag`]); then the command's action must be one the placeable's state offers (-1
/// else), is kept as its +0x68C, and EVENT_TYPE_USE (14) or the trap follows ([`crate::game::carry_out::use_object`]). A failure ends the
/// command here (its sub-action's answer, 0x0073D3C3), so the callers' success after it finds no command to end.
pub(in crate::game::carry_out) fn use_placeable<N>(
    cx: &mut StepCx<'_, '_>,
    host: &mut dyn CommandHost<N>,
    target: u32,
) {
    let user = cx.object;
    let ray = crate::game::combat::attack::line_of_sight::attack_sight_ray(cx.f, user, target);
    let sees = host.sees(ray, target);
    let answer = match crate::game::carry_out::use_check(cx.f.world, target, user, sees) {
        Err(failure) => failure,
        Ok(false) => SUCCESSFUL,
        Ok(true) => {
            crate::game::items::loot::fill_body_bag(cx.f, target);
            let action =
                cx.f.world
                    .get(user)
                    .and_then(|o| o.current.as_ref())
                    .filter(|c| c.kind == USE_OBJECT)
                    .and_then(|c| c.ints.first().copied())
                    .unwrap_or(0);
            crate::game::carry_out::use_object(cx.f.world, cx.f.data, target, user, action)
        }
    };
    let tag = cx.f.world.get(target).map_or("?", |o| o.tag.as_str()).to_owned();
    host.info(&format!("use {tag}: {answer}"));
    if answer != SUCCESSFUL {
        cx.f.world.complete(user, answer);
    }
}

/// A use of an object (CommandUseObject, a click on a placeable), as lib-agent-2 read the engine (sub-actions 4 and 21): a walk
/// to its melee-ring spot (the placeable's patch for its state turned by its facing, a 0.5 m margin, the user's PersonalSpace
/// and its InteractRadius out), then EVENT_TYPE_USE queued to it, the user its creator, int 0 whether the user is on its front
/// side; no animation, and the command done once USE is queued. Arrival is any of: within 1.0 of the placeable's centre, no
/// farther from it than the spot is, or on the spot (0x0074D0A0). A path barred by a door (answer 6) ends the command with -9
/// and the blocker, the scripts' to answer. The use's checks (sight, the state's actions) and the action kept for
/// GetPlaceableAction are the arrival's ([`use_placeable`]). A move to a placeable is the same walk: `MoveToObjectStart`
/// (0x00746F00) adds sub-action 4 where the target's slot 0x24 (its placeable cast) is not null, ApproachMelee, which asks the
/// placeable's use spot (its slot 0x98, `GetUseSpot` 0x0074F240) and ends on slot 33's arrival; no sub-action 21 follows it,
/// so nothing is used.
///
/// `Commands::UseObjectStart` (0x00745920) builds the use's walk on fresh data, not the command's: object 0 the target, flag 1
/// (the run, [`run_flag`]), flag 2 (no move target, [`crate::ai::strafe::walk_takes_no_move_target`]), floats 0 and 1 at 0 and
/// float 3 the user's PersonalSpace (its slot 0x9C), so the command's float 5 arms no countdown. A user that is no creature
/// (its slot 0x10 cast null, `JZ 0x00745a30`) gets sub-action 21 alone: the use from where it stands.
/// The walk's int 2 (`GetMovementMode` 0x00745250, stored at 0x00745A1B) is asked here, where ApproachMelee's first run hands
/// it to `SetWeaponState` (0x007AA76E).
/// Not kept: the null user's answer 0 (`JZ 0x00745a78`), which `CSCommandHandler::Start` (0x00742DA0) never passes; and the data's
/// allocations and their nulls (`operator_new` 0x0074598F, 0x00745A32), as the data is values here.
pub(super) fn begin_use<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, command: &CommandData) {
    let (object, now) = (cx.object, cx.now);
    let uses = command.kind == USE_OBJECT;
    let Some(target) = command.objects.first().copied() else {
        cx.f.world.complete(object, crate::game::combat::attack::FAILED);
        return;
    };
    // `Commands::UseObjectStart` (0x00745920): a user whose creature cast (slot 0x10, 0x00745960) is null gets no walk (JZ
    // 0x00745a30 past sub-action 4), only the use itself, sub-action 21 (0x00745A6C), whose checks are the arrival's.
    let creature =
        cx.f.world
            .get(object)
            .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature);
    if uses && !creature {
        use_placeable(cx, host, target);
        cx.f.world.complete(object, SUCCESSFUL);
        return;
    }
    // ApproachTargetValid (0x007A59C0, called with no away distance and dead not allowed, 0x007AA5C3..0x007AA5D3): a target
    // gone, dead (any object whose health is at or below 0), in another area or the user itself fails -7 (0x007AA5DC).
    if use_target_gone(cx.f.world, object, target) {
        cx.f.world
            .complete(object, crate::game::combat::attack::TARGET_DESTROYED);
        return;
    }
    let Some(there) = cx.f.world.get(target).map(|o| o.position) else {
        return;
    };
    let here = host.here();
    let personal_space = crate::game::combat::attack::reach::per_space(cx.f, object);
    // A body bag's use radius asks for the appearance it holds (`GetBodyBagPersonalSpace` 0x0074CC30, from `MeleeRingSpot`
    // 0x0074F305), which is cached at the first ask (`CacheBodyBagAppearanceType` 0x0074CB30).
    crate::world::doors::cache_body_bag_appearance_type(cx.f.world, target, None);
    let Some(spot) = ask_use_spot(cx, host, target, personal_space) else {
        // COMMAND_FAILED_NO_SPACE_IN_MELEE_RING.
        cx.f.world.complete(object, crate::game::swing::NO_SPACE);
        return;
    };
    // ApproachMelee's first run answers 1 where slot 33 says the creature is in reach (`CALL EDX` of [vtable + 0x84] at
    // 0x007AA749, `MOV EAX, 0x1` at 0x007AA74F).
    if approach::in_melee_reach(there, here, spot) {
        if uses {
            use_placeable(cx, host, target);
        }
        cx.f.world.complete(object, SUCCESSFUL);
        return;
    }
    // A first run that walks sets the weapon state over the legs (`SetWeaponState(creature, int 2, 1)`, 0x007AA75D..0x007AA76E)
    // from the mode the start stored as int 2 (`GetMovementMode` 0x00745250 for the command's type, both listed: CALL at
    // 0x00745A11 for a use, at 0x0074705C for a move to an object), asked in this same step.
    let mode = crate::ai::drive::creature_movement_mode(cx.f.world, object);
    host.set_weapon_state(cx.f.world, object, mode, now);
    // The countdown, armed at the approach's first run where float 5 is above 0 (0x007AA6A8). A use's sub-action 4 has
    // fresh data (`CDataArrays::CDataArrays` at 0x007459A5, floats 0, 1 and 3 alone set), so its float 5 is 0 and it never
    // times out; a move to a placeable's (0x00746F00) is a copy of the command's, which may carry one.
    let timer = (!uses)
        .then(|| approach::approach_timeout(command))
        .flatten()
        .map(|t| Approach::new(now, Some(t)));
    // ApproachMelee's first run goes on to the move update 0x007A9130 (0x007AA7BA), whose search answers as a move's
    // ([`step_search`]); a -9 there whose blocker is the target asks the spot again.
    host.parts().0.searching = Some(Searching {
        command: command.id,
        goal: spot.xy().extend(0.0),
        range: (0.0, 0.0),
        calls: 0,
        then: Then::Use {
            target,
            personal_space,
            retried: false,
            uses,
            timer,
            // The first run of a walk to an object that is no creature: vector 3 the target's place (0x007AA6E6) and int 3
            // 1500 (0x007AA726).
            renew_ms: approach::USE_SPOT_RENEW_MS,
            seen: there.xy(),
        },
    });
    step_search(cx, host);
}

/// `CSSubActionHandler::ApproachTargetValid` (0x007A59C0) as `ApproachMelee` asks it of its target on every run (no away
/// distance, dead not allowed): false is the target gone ([`approach::target_gone`]).
fn use_target_gone(world: &World, object: u32, target: u32) -> bool {
    world.get(target).is_none_or(|t| {
        approach::target_gone(
            world.is_dead(target),
            false,
            Some(t.area) != world.get(object).map(|o| o.area),
            target == object,
            0.0,
        )
    })
}

/// The use spot `ApproachMelee` asks of its target (its slot 0x98, at 0x007AA64E and 0x007AA96C, 5th argument 0) for the user
/// at its place: an object that is no placeable nor creature answers its own place (`CCObject::MeleeRingSpot` 0x0069A0E0),
/// its height its own; a placeable its use spot on the ground under it (`CCPlaceable::GetUseSpot` 0x0074F240). None where the
/// melee ring has no room.
fn ask_use_spot<N>(
    cx: &mut StepCx<'_, '_>,
    host: &mut dyn CommandHost<N>,
    target: u32,
    personal_space: f32,
) -> Option<Vec3> {
    let object = cx.object;
    let here = host.here();
    let t = cx.f.world.get(target)?;
    let base = crate::world::objects::melee_ring_spot(t);
    // The user's IsLocationSafe probe for the spot's GetSafeLocation calls (creature check 0, 0x0074F56A and 0x0074F5F3).
    let probe = cx.f.safe_probe(object, false);
    match (base, cx.grid.as_deref()) {
        (Some(base), _) => Some(base),
        (None, None) => Some(t.position.xy().extend(0.0)),
        (None, Some(g)) => {
            // The user's `GetHeight(1)` (0x006A1A30), its eye for the spot's sight test.
            let eye = cx.f.world.get(object).map_or(
                crate::game::combat::attack::line_of_sight::DEFAULT_HEAD,
                crate::game::combat::attack::line_of_sight::head_height,
            );
            host.use_spot(g, t, here, personal_space, eye, false, &probe)
                .map(|s| s.extend(g.grid_height_at(s)))
        }
    }
}

/// The later runs of a walk to a use spot (`ApproachMelee` 0x007AA560 with its flag 0 set, toward an object that is no
/// creature: a search under way or a path walked), before the move update's own tests and in the exe's order: the target
/// tested valid, else -7 ([`use_target_gone`], 0x007AA5D3); a creature whose effects stop its movement fails -8 (0x007AA870,
/// `TEST AL, 0x1`); slot 33's arrival at the walk's spot (vector 1) answers 1 for a placeable that is no door
/// ([`approach::use_arrived`], 0x007AA893..0x007AA8D7), the walk done ([`arrive`]); the spot asked again where it is due
/// ([`approach::use_spot_due`]: each 1500 ms, or the target moved from where the spot became the goal), none found -5
/// (0x007AA970); a spot more than 0.1 m from the walk's own is the new goal (vector 1, SetApproachGoal 0x007A6CA0 and its
/// flag 3: searched afresh from where the walker is, no stop asked) and the target's place now is vector 3 (0x007AAA1A). The
/// timeout after them (0x007AAA25) is the walk's ([`walk`]) and the search's ([`step_search`]). Some where the step ends
/// here.
///
/// Left out: the -3 for a null creature, sub-action or data (0x007AA585, 0x007AA5A1) and for a creature in no area
/// (0x007AA5F7), which no start passes (`Commands::UseObjectStart` 0x00745920 and `MoveToObjectStart` 0x00746F00 add
/// sub-action 4 for a creature they have, with data they made) and no command's step meets (it runs for the creatures of
/// the world's areas, and ApproachTargetValid has held the target's area to the walker's by then).
pub(super) fn use_walk<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>) -> Option<Outcome> {
    let object = cx.object;
    let command = current_id(cx.f.world, object)?;
    let c = host.parts().0;
    // The walk's own state: its search's while one is under way (a later run: called once already, or a spot asked again),
    // else its path's.
    let (mut using, searching) = match c.searching.as_ref() {
        Some(Searching {
            command: asked,
            goal,
            calls,
            then:
                Then::Use {
                    target,
                    personal_space,
                    retried,
                    uses,
                    renew_ms,
                    seen,
                    ..
                },
            ..
        }) if *asked == command && (*calls > 0 || *retried) => (
            Using {
                target: *target,
                spot: *goal,
                uses: *uses,
                personal_space: *personal_space,
                renew_ms: *renew_ms,
                seen: *seen,
            },
            true,
        ),
        Some(_) => return None,
        None if c.moving => (c.using?, false),
        None => return None,
    };
    if searching {
        // The search's goal is flat: vector 1's height is the spot's own.
        let floor = use_spot_floor(cx, using.target, using.spot.xy());
        using.spot = using.spot.xy().extend(floor);
    }
    let target = using.target;
    let failure = if use_target_gone(cx.f.world, object, target) {
        Some((
            crate::game::combat::attack::TARGET_DESTROYED,
            "loses the target of its walk to a use spot",
        ))
    } else if crate::game::combat::attack::swing::movement_disabled(cx.f, object) {
        Some((
            crate::game::combat::attack::turn_toward::TURN_DISABLED,
            "cannot move on its walk to a use spot",
        ))
    } else {
        None
    };
    if let Some((status, line)) = failure {
        fail_use_walk(cx, host, status, line);
        return Some(Outcome::Done);
    }
    // Slot 33 at vector 1 (0x007AA8D3), before the spot is asked again and before the timeout: the answer 1 (0x007AA74F).
    let here = host.here();
    if approach::use_arrived(cx.f.world, target, here, using.spot) {
        let (c, w) = host.parts();
        c.searching = None;
        c.growing = None;
        c.using = Some(using);
        w.stop_movement(true);
        let update_ms = cx.update_ms;
        return arrive(cx, host, update_ms).then_some(Outcome::Done);
    }
    let there = cx.f.world.get(target).map_or(Vec2::ZERO, |t| t.position.xy());
    let stop_left = host.stop_left(cx.f.world, object);
    // ApproachGoalMoved (0x007A50F0) of vector 3 to vector 0 (the target's place), int 3 less the update's milliseconds.
    let seen = using.seen;
    let due = approach::use_spot_due(&mut using.renew_ms, cx.update_ms as i32, || {
        approach::goal_moved(Some(seen), here.xy(), there, stop_left)
    });
    let mut asked = None;
    if due {
        let Some(new) = ask_use_spot(cx, host, target, using.personal_space) else {
            fail_use_walk(cx, host, crate::game::swing::NO_SPACE, "finds no use spot");
            return Some(Outcome::Done);
        };
        asked = approach::use_spot_moved(using.spot.xy(), new.xy()).then_some(new);
    }
    let c = host.parts().0;
    if let Some(search) = c.searching.as_mut() {
        if let Then::Use {
            retried,
            renew_ms,
            seen,
            ..
        } = &mut search.then
        {
            *renew_ms = using.renew_ms;
            // A search under way searched afresh to the new spot.
            if let Some(new) = asked {
                search.goal = new.xy().extend(0.0);
                search.calls = 0;
                *retried = true;
                *seen = there;
            }
        }
        return None;
    }
    match asked {
        // A walk under way: its path searched afresh to the new spot, the walker going on to the waypoint it was walking to.
        Some(new) => {
            c.searching = Some(Searching {
                command,
                goal: new.xy().extend(0.0),
                range: (0.0, 0.0),
                calls: 0,
                then: Then::Use {
                    target,
                    personal_space: using.personal_space,
                    retried: true,
                    uses: using.uses,
                    timer: c.approach_timer.take(),
                    renew_ms: using.renew_ms,
                    seen: there,
                },
            });
        }
        None => c.using = Some(using),
    }
    None
}

/// A walk to a use spot failed on a later run of `ApproachMelee` (0x007AA560: -7, -8 or -5): its state let go, the walk
/// dropped and the command ended with `status`.
fn fail_use_walk<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, status: i32, line: &str) {
    let c = host.parts().0;
    c.approach_timer = None;
    c.moving = false;
    c.band = None;
    c.using = None;
    c.searching = None;
    c.growing = None;
    fail_walk(cx, host, status, line);
}
