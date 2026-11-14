//! The host side of a walk through several places (sub-action 52, `CSSubActionHandler::MoveToMultiLocations` 0x007A9BD0, which
//! `CommandMoveToMultiLocations` 0x00673280 carries out): core's [`MultiMove`] run once an update over its move update
//! (`paragon_core::multi_move::MultiMoveWalker`, `CSSubActionHandler::MoveUpdate` 0x007A9130), and the events it raises run on
//! the creature's script. The rules are paragon-core's; this puts the walker's path into the controller's slot for the run and
//! takes it back after.

use super::attack::Body;
use super::performer::{BLEND, MOVE_BLEND};
use super::route::Area;
use super::{ScriptCache, ScriptWorld};
use crate::creature::clipset::PAUSE_ROW;
use crate::vector::ToCore;
use paragon_core::multi_move::{MultiMove, MultiMoveWalker, PathSlots, SlotPath, deliver_reached, first_goals};
use paragon_core::{CommandData, SUCCESSFUL};

/// A walk through several places under way: its command, the sub-action's data and the controller's path slots.
#[derive(Debug)]
pub(super) struct Points {
    pub(super) command: u64,
    walk: MultiMove,
    slots: PathSlots<SlotPath>,
    /// Floats 0 and 1 (the band's most and least) as the command gives them, for the first run's goals.
    range: (f32, f32),
    /// Int 2, the weapon-state argument the start stored (`Commands::MoveToPointsStart` 0x007457C0), which a save writes.
    mode: i32,
}

impl Points {
    /// The sub-action as the command makes it (0x00673280, core's `MultiMove::of_command`), with the controller's path slots
    /// and `mode`, its int 2. None for a command with no place.
    pub(super) fn of(command: &CommandData, mode: i32) -> Option<Self> {
        let (walk, range) = MultiMove::of_command(command)?;
        Some(Points {
            command: command.id,
            walk,
            slots: PathSlots::new(SlotPath::default()),
            range,
            mode,
        })
    }

    /// The sub-action as a save keeps it (`SubAction::Write` 0x00743C70, core's `MultiMove::saved`), where `command` is the one
    /// this walk carries out; none for another.
    pub(super) fn saved(&self, command: &CommandData) -> Option<paragon_core::Subaction> {
        (command.id == self.command).then(|| self.walk.saved(command, self.mode))
    }
}

/// One run of the walk through places of the creature's command under way (0x007A9BD0, once an update): the sub-action's answer,
/// 0 going on, 1 done (the last place passed), or a failure (-4, -8, -9); none where the creature has no such walk for its
/// command. `met` is the in-the-way pass's meeting the controlled creature this update.
pub(super) fn step(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    grid: Option<&mut crate::movement::walk::Grid>,
    object: u32,
    body: &mut Body<'_>,
    ms: f32,
    met: bool,
) -> Option<i32> {
    let mut points = body.performer.points.take()?;
    let live = world
        .0
        .get(object)
        .and_then(|o| o.current.as_ref())
        .is_some_and(|c| c.id == points.command);
    if !live {
        return None;
    }
    let area = Area::new(install);
    let scene = area.scene();
    let here = body.at.translation;
    // The first run (flag 0 clear) makes each place its approach goal (`PlainApproachGoal` 0x007A31C0 with floats 1 and 0, core's
    // `first_goals`), from where the creature stands.
    let goals = (!points.walk.begun).then(|| {
        first_goals(
            &mut world.0,
            &area.context(&scene),
            grid.as_deref().map(|g| &g.0),
            object,
            here.truncate().core(),
            &points.walk.places,
            points.range,
        )
    });
    let Points { walk, slots, .. } = &mut points;
    {
        let slot = slots.current();
        slot.path = std::mem::take(&mut body.walker.path);
        slot.next = body.walker.next;
        slot.search = body.walker.search.take();
        slot.blocked = body.performer.blocked;
    }
    let mut host = MultiMoveWalker {
        world: &mut world.0,
        ctx: area.context(&scene),
        grid: grid.map(|g| &mut g.0),
        object,
        here: here.core(),
        walker: &mut body.walker.controller,
        stall: &mut body.performer.stall,
        slots,
        ms,
        met,
        reached: Vec::new(),
    };
    if let Some(goals) = goals {
        let mut goals = goals.into_iter();
        walk.first_run(&mut host, |p| goals.next().unwrap_or(p));
    }
    let answer = walk.run(&mut host);
    let reached = std::mem::take(&mut host.reached);
    let slot = slots.current();
    body.walker.path = std::mem::take(&mut slot.path);
    body.walker.next = slot.next;
    body.walker.search = slot.search.take();
    body.performer.blocked = slot.blocked;
    // `RunEventScript` runs the script at once (0x007A9BD0), here after the update's walk, before the next update.
    deliver_reached(reached, object, |event| {
        crate::scripting::with_world_functions(&mut world.0, install, cache, talks, |f| {
            f.run_event_script(object, event);
        });
    });
    if answer == 0 {
        body.performer.points = Some(points);
    }
    Some(answer)
}

/// The command ended with the sub-action's answer: 1 done; any other its failure, whose end drops the walk with no stop clip
/// (`Commands::MoveToPointsEnd` 0x00746DC0 → `CCCreature::DropWalk` 0x006A2A20). The creature's pause plays, as a move's end
/// has it.
pub(super) fn end(world: &mut ScriptWorld, object: u32, body: &mut Body<'_>, answer: i32) {
    body.performer.moving = false;
    body.performer.points = None;
    let pause = body.performer.pause;
    if answer == SUCCESSFUL {
        world.0.complete(object, SUCCESSFUL);
        // The movement controller goes idle (`EnterIdle` 0x00A6ABF0: the pause over the movement tree, 0x00A6AC81).
        if body.walker.held.is_none()
            && let Some(pause) = body.transitions.enter_idle(body.player, pause, MOVE_BLEND)
        {
            pause.repeat();
        }
    } else {
        body.walker.drop_walk();
        world.0.complete(object, answer);
        body.transitions.play(body.player, PAUSE_ROW, pause, BLEND).repeat();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use bevy::prelude::Vec3;
    use paragon_core::{Location, MOVE_TO_POINTS};

    fn command(first: i32, looped: bool) -> CommandData {
        let mut flags = vec![false; 16];
        flags[15] = looped;
        CommandData {
            kind: MOVE_TO_POINTS,
            ints: vec![0, first, 0, 0, 3, first, first],
            locations: (0..3)
                .map(|i| Location {
                    position: Vec3::new(i as f32, 0.0, 0.0).core(),
                    ..Location::default()
                })
                .collect(),
            flags,
            ..CommandData::default()
        }
    }

    /// A walk through places takes every place the command holds and starts at the one asked, so a load's resume (which sets
    /// int 1 from the saved int 5) walks on from that place, and the loop flag (15) carries into the sub-action (0x00673280).
    #[test]
    fn a_walk_starts_at_the_asked_place_and_keeps_its_loop() {
        let p = Points::of(&command(2, true), 2).expect("a walk");
        assert_eq!(p.walk.places.len(), 3);
        assert_eq!(p.walk.current, 2);
        assert!(p.walk.looped);
        let p = Points::of(&command(0, false), 2).expect("a walk");
        assert_eq!(p.walk.current, 0);
        assert!(!p.walk.looped);
        assert!(Points::of(&CommandData::default(), 2).is_none());
    }

    /// #360: a save taken while a creature walks through places keeps the walk as its sub-action 52 (`SubAction::Write`
    /// 0x00743C70), so the load walks on from the place it was walking to, as the original's saves do (DAOLib dev/SAVES.md: 52
    /// resumes at its saved int 5). The save had put the command back at the front of the queue with no sub-action, and the
    /// load began the walk again at the command's first place.
    #[test]
    fn a_save_keeps_a_walk_through_places_at_its_place() {
        use bevy::animation::graph::AnimationNodeIndex;
        use paragon_core::carry_out::{Resume, resume_of};
        let mut script = paragon_core::World::default();
        let walker = script.add(
            paragon_core::ObjectType::Creature,
            "walker",
            "walker",
            script.module(),
            Vec3::ZERO.core(),
        );
        let mut walking = command(0, false);
        walking.id = 7;
        script.get_mut(walker).expect("the walker").current = Some(walking.clone());
        let mut points = Points::of(&walking, 2).expect("a walk");
        // It has passed the first two places and walks to the third.
        points.walk.current = 2;
        points.walk.ahead = 2;
        points.walk.begun = true;
        let mut performer = super::super::performer::Performer::new(AnimationNodeIndex::new(0), Default::default());
        performer.points = Some(points);
        let mut app = bevy::ecs::world::World::new();
        app.insert_resource(ScriptWorld(script));
        app.spawn((super::super::ScriptObject(walker), performer));
        let live = super::super::commands::live_of(&app);
        let script = &app.resource::<ScriptWorld>().0;
        let (queue, current, subs) = script.saved_commands(walker, &live);
        assert!(queue.is_empty(), "the walk is under way, not queued again");
        let current = CommandData::from_saved(&current.expect("the walk under way"), script.module(), 0.0);
        let subs = subs.expect("its sub-action");
        assert_eq!(resume_of(&current, &subs), Resume::Waypoint { index: 2, mode: 2 });
        // Another command's save is not given this walk's sub-action.
        let other = CommandData { id: 8, ..walking };
        assert_eq!(live(walker, &other), None);
    }
}
