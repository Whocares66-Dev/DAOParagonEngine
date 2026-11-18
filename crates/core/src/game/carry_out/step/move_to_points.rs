//! A walk through several places (sub-action 52, `CSSubActionHandler::MoveToMultiLocations` 0x007A9BD0).
//!
//! For the game: a script's CommandMoveToMultiLocations walks a creature through its places in turn, the way to the
//! next searched ahead, its own script told at each place but the last (EVENT_TYPE_REACHED_WAYPOINT), the first again
//! after the last where the walk loops.
//!
//! What this holds: [`PointsWalk`], the walk's data and its controller path slots ([`Points`]) and its standing count.
//!
//! What happens, in order: the start ([`move_to_points_start`]) puts the walk on the list; its first run makes each place
//! its approach goal from where the creature stands and runs the walk; each later run is the move update's walk part
//! (the move target, the step of a creature not drawn, who is in the way, a conversation's space kept) then one run of
//! the walk ([`crate::ai::multi_move`]), the events it raised run at once on the creature's script. The walk's answer 1
//! (the last place passed) is the step done; any other but 0 its failure, whose end drops the walk.
//!
//! In the exe: `Commands::MoveToPointsStart` 0x007457C0, `MoveToMultiLocations` 0x007A9BD0 over the move update
//! 0x007A9130.

use crate::ai::multi_move::MultiMoveWalker;
use crate::ai::multi_move::Points;
use crate::ai::multi_move::deliver_reached;
use crate::ai::multi_move::first_goals;
use crate::game::carry_out::step::CommandHost;
use crate::game::carry_out::step::StepCx;
use crate::game::carry_out::step::move_to_location::walk_part;
use crate::game::carry_out::sub_actions::{Answer, Entry, SubAction};
use crate::game::combat::melee_ring::Stall;
use crate::game::commands::CommandData;
use crate::game::commands::SUCCESSFUL;
use crate::game::commands::Subaction;
use crate::world::World;

/// The indices of the saved walk's place (int 5) and weapon-state mode (int 2): a load walks on from the place it was
/// walking to (DAOLib dev/SAVES.md: 52 resumes at its saved int 5).
const PLACE_INT: usize = 5;
const MODE_INT: usize = 2;

/// Sub-action 52's data: the walk through the places and the controller's path slots ([`Points`]), and its standing
/// count (int 1 and vector 2 of its move update, [`Stall`]).
#[derive(Clone, Debug)]
pub struct PointsWalk {
    pub points: Points,
    pub stall: Stall,
    /// Its first run made: the move update's walk part runs from the second on.
    pub begun: bool,
}

impl PointsWalk {
    /// The walk through `points`, its first run not yet made.
    fn new(points: Points) -> Self {
        Self {
            points,
            stall: Stall::default(),
            begun: false,
        }
    }
}

impl PointsWalk {
    /// The walk as a save writes it (`SubAction::Write` 0x00743C70, [`crate::ai::multi_move::MultiMove::saved`]): the
    /// command's data with int 2 the mode and ints 5 and 6 the places walked to and searched to; flag 0 written cleared, so
    /// a load makes the route again from where the creature stands.
    pub(in crate::game::carry_out) fn saved(&self, command: &CommandData) -> Subaction {
        self.points.walk.saved(command, self.points.mode)
    }

    /// The walk a save's record holds: the command's walk from the place it was walking to (its int 5), with the mode it
    /// was started with (int 2, kept as saved: a load does not call the start again, DAOLib dev/SAVES.md, "The command's
    /// start handler is not called"). None for a command with no place.
    pub(in crate::game::carry_out) fn read(command: &CommandData, record: &Subaction) -> Option<Self> {
        let mut from = command.clone();
        let place = record.ints.get(PLACE_INT).copied().unwrap_or(0).max(0);
        match from.ints.get_mut(1) {
            Some(first) => *first = place,
            None => {
                from.ints.resize(2, 0);
                from.ints[1] = place;
            }
        }
        let mode = record.ints.get(MODE_INT).copied().unwrap_or(0);
        Points::of(&from, mode).map(Self::new)
    }
}

/// `Commands::MoveToPointsStart` (0x007457C0) for a creature: the walk through the command's places (sub-action 52), int 2
/// the weapon-state mode (`GetMovementMode` 0x00745250); nothing for a command with no place, which then ends with
/// success.
pub(in crate::game::carry_out) fn move_to_points_start(
    world: &World,
    object: u32,
    command: &CommandData,
) -> Vec<Entry> {
    let mode = crate::ai::drive::creature_movement_mode(world, object);
    Points::of(command, mode)
        .map(|points| Entry::giving_way(SubAction::MoveToMultiLocations(Box::new(PointsWalk::new(points)))))
        .into_iter()
        .collect()
}

/// One run of the walk through places: its first run walks at once; a later one runs the move update's walk part first
/// (its in-the-way pass meeting the controlled creature or not). Its answer 1 is done, its creature going idle; 0 goes
/// on; any other fails the command.
pub(super) fn run<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, walk: &mut PointsWalk) -> Answer {
    let (object, now) = (cx.object, cx.now);
    let met = std::mem::replace(&mut walk.begun, true) && walk_part(cx, host);
    let answer = walk_points(cx, host, walk, met);
    if answer == 0 {
        return Answer::GoingOn;
    }
    host.say(format!(
        "{now:.2} s: object {object} ends its walk through places: {answer}"
    ));
    if answer == SUCCESSFUL {
        // The movement controller goes idle (`EnterIdle` 0x00A6ABF0: the pause over the movement tree, 0x00A6AC81).
        if host.parts().1.anim.held().is_none() {
            host.enter_idle();
        }
        return Answer::Done;
    }
    // Its end drops the walk with no stop clip (`Commands::MoveToPointsEnd` 0x00746DC0 → `CCCreature::DropWalk` 0x006A2A20);
    // the pause plays, as a move's failed end has it.
    host.parts().1.drop_walk();
    host.play_pause();
    Answer::Failed(answer)
}

/// One run of the walk (0x007A9BD0, once an update, [`crate::ai::multi_move`]): the sub-action's answer, 0 going on, 1
/// done (the last place passed), or a failure (-4, -8, -9). `met` is the in-the-way pass's meeting the controlled
/// creature this update. The walker's path goes into the controller's current slot for the run and is taken back after;
/// the events it raises run on the creature's script at once (`RunEventScript`, 0x007A9BD0), after the update's walk,
/// before the next update.
fn walk_points<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, walk: &mut PointsWalk, met: bool) -> i32 {
    let object = cx.object;
    let here = host.here();
    let PointsWalk { points, stall, .. } = walk;
    // The first run (flag 0 clear) makes each place its approach goal (`PlainApproachGoal` 0x007A31C0 with floats 1 and 0,
    // [`first_goals`]), from where the creature stands.
    let goals = (!points.walk.begun).then(|| {
        first_goals(
            cx.f.world,
            &cx.ctx,
            cx.grid.as_deref(),
            object,
            here.xy(),
            &points.walk.places,
            points.range,
        )
    });
    let Points { walk, slots, .. } = points;
    let (c, w) = host.parts();
    {
        let slot = slots.current();
        slot.path = std::mem::take(&mut w.path);
        slot.next = w.next;
        slot.search = w.search.take();
        slot.blocked = c.blocked;
    }
    let mut mover = MultiMoveWalker {
        world: &mut *cx.f.world,
        ctx: cx.ctx,
        grid: cx.grid.as_deref_mut(),
        object,
        here,
        walker: &mut *w,
        stall,
        slots: &mut *slots,
        ms: cx.frame_ms,
        met,
        reached: Vec::new(),
    };
    if let Some(goals) = goals {
        let mut goals = goals.into_iter();
        walk.first_run(&mut mover, |p| goals.next().unwrap_or(p));
    }
    let answer = walk.run(&mut mover);
    let reached = std::mem::take(&mut mover.reached);
    let slot = slots.current();
    w.path = std::mem::take(&mut slot.path);
    w.next = slot.next;
    w.search = slot.search.take();
    c.blocked = slot.blocked;
    deliver_reached(reached, object, |event| {
        cx.f.run_event_script(object, event);
    });
    answer
}

// The walk through places at the boundary a script sees (the commands page's property 8 for its event 0x4F), for a drawn
/// creature, which its controller's update walks in the client pass ([`crate::game::commands::contract_tests::Stage::animate`]).
#[cfg(test)]
mod tests {
    use super::super::move_to_location::tests::{MOST_FRAMES, away, drawn_walker};
    use crate::ai::multi_move::{EVENT_REACHED, PASS_RADIUS};
    use crate::game::commands::contract_tests::{FRAME_MS, Stage, on};
    use crate::game::commands::{CLEARED, COMMAND_COMPLETE, CommandData, Location, MOVE_TO_POINTS, SUCCESSFUL};
    use crate::math::Vec3;
    use crate::scripting::commands::names::{CLEAR_ALL_COMMANDS, GET_LOCAL_OBJECT};
    use crate::scripting::machine::Op;
    use crate::scripting::value::Value;

    /// The places walked through, 3 m apart along the walker's line from where it starts.
    const PLACES: [Vec3; 3] = [
        Vec3::new(8.0, 10.0, 0.0),
        Vec3::new(11.0, 10.0, 0.0),
        Vec3::new(14.0, 10.0, 0.0),
    ];

    /// A walk through [`PLACES`] queued on `c`, not looping, from the first.
    fn walk_through(s: &mut Stage, c: u32) {
        let area = s.area;
        s.w.add_command(
            c,
            CommandData {
                kind: MOVE_TO_POINTS,
                locations: PLACES
                    .iter()
                    .map(|&position| Location {
                        area,
                        position,
                        facing: 0.0,
                        orientation: None,
                    })
                    .collect(),
                ..CommandData::default()
            },
        );
    }

    /// `CSSubActionHandler::MoveToMultiLocations` (0x007A9BD0): at each place but the last of a walk that does not loop,
    /// once the creature is within the arrival radius of it (at least 1.5 m, the double at 0x00B03BE8, so it turns toward
    /// the next before it is on this one), it runs EVENT_TYPE_REACHED_WAYPOINT (0x4F) at once on its own script
    /// (`CCObject::RunEventScript` 0x00698960 at 0x007AA12D), creator itself, int 0 the place's index and int 1 the count,
    /// the walk still its command under way. The last place raises none: the move update's answer there is the
    /// sub-action's (0x007A9F4D), and the command ends with success.
    #[test]
    fn a_drawn_walker_through_places_tells_its_own_script_at_each_place_but_the_last_as_it_comes_near() {
        /// Within this of a place the walker has not yet come: it is told well before it stands there.
        const TOLD_BEFORE: f32 = 1.0;
        /// The band's slack past its radius (`WithinBand` 0x007A3090, the double at 0x00AF70B0).
        const BAND_SLACK: f32 = 0.05;
        let (mut s, c) = drawn_walker();
        s.listen(c, Vec::new());
        walk_through(&mut s, c);
        let mut frames = 0;
        while s.ran(c, EVENT_REACHED) == 0 {
            s.frame(FRAME_MS);
            frames += 1;
            assert!(frames < MOST_FRAMES, "never told");
        }
        let from_first = away(&s, c, PLACES[0]);
        assert!(
            from_first > TOLD_BEFORE && from_first <= PASS_RADIUS + BAND_SLACK,
            "told as it comes within a metre and a half: {from_first}"
        );
        let creator = s.cmd(
            c,
            GET_LOCAL_OBJECT,
            &[Value::Object(c), Value::String("creator".into())],
        );
        assert_eq!(
            (s.seen(c, "kind"), creator),
            (EVENT_REACHED, vec![Value::Object(c)]),
            "on its own script, from itself"
        );
        assert_eq!((s.seen(c, "i0"), s.seen(c, "i1")), (0, PLACES.len() as i32));
        assert_eq!(s.seen(c, "cur"), MOVE_TO_POINTS, "the walk still under way");
        while s.ran(c, EVENT_REACHED) == 1 {
            s.frame(FRAME_MS);
            frames += 1;
            assert!(frames < MOST_FRAMES, "never told of the second");
        }
        assert_eq!((s.seen(c, "i0"), s.seen(c, "i1")), (1, PLACES.len() as i32));
        while s.current(c) != 0 {
            s.frame(FRAME_MS);
            frames += 1;
            assert!(frames < MOST_FRAMES, "the walk never ended");
        }
        assert_eq!(s.ran(c, EVENT_REACHED), PLACES.len() as i32 - 1, "none at the last");
        assert!(away(&s, c, PLACES[2]) < 0.5);
        assert_eq!(s.completes(c), [(MOVE_TO_POINTS, SUCCESSFUL)]);
    }

    /// Commands' property 8 for the waypoint's event (`CCObject::RunCurrentCommand` 0x0073CB60: a command cleared during
    /// its sub-action's call answers -2, 0x0073CC4B, and the step ends nothing more; the clear's end queues its event,
    /// `ClearCurrentCommand` 0x0073C730 passing the immediate word 0): a walk through places whose event 0x4F's script
    /// clears its commands ends once, with -2 and a queued COMMAND_COMPLETE, and is told of no other place.
    #[test]
    fn a_waypoints_event_that_clears_its_walk_ends_it_once_with_minus_two() {
        let (mut s, c) = drawn_walker();
        // ClearAllCommands(OBJECT_SELF, TRUE).
        let clear = vec![
            Op::Const(Value::Int(1)),
            Op::SelfObject,
            Op::Action {
                command: CLEAR_ALL_COMMANDS,
                args: 2,
            },
        ];
        s.listen(c, on(EVENT_REACHED, clear));
        walk_through(&mut s, c);
        let mut frames = 0;
        while s.ran(c, EVENT_REACHED) == 0 {
            s.frame(FRAME_MS);
            frames += 1;
            assert!(frames < MOST_FRAMES, "never told");
        }
        assert_eq!((s.current(c), s.previous(c)), (0, MOVE_TO_POINTS));
        assert_eq!(s.ran(c, COMMAND_COMPLETE), 0, "its event queued, not run");
        s.frames(20);
        assert_eq!(s.ran(c, EVENT_REACHED), 1);
        assert_eq!(s.completes(c), [(MOVE_TO_POINTS, CLEARED)]);
    }
}
