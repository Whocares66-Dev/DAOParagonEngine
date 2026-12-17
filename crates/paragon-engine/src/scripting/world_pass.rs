//! The world's frame (`CClientExoApp::FrameUpdate` 0x005D7560 into `GameModeController::Update` 0x00641F90): one
//! exclusive system, [`world_frame`], that walks core's frame ([`paragon_core::frame::FrameRun`], its order declared
//! once in [`paragon_core::frame::FRAME`]) and runs each part only the app can run ([`paragon_core::frame::HostPart`])
//! as a schedule of its own, holding nothing of the game between: core's steps run over the game the app lends each
//! [`paragon_core::frame::FrameRun::next`]. The host's parts, in the frame's order:
//! - the switch the head made published as the game mode's state (crate::modes), its hooks run; then [`FrameSwitched`],
//!   what the switch's Leave and Enter asked of the bodies: the party after a conversation
//!   (movement/follow.rs), the dialogue's entry acts, a release's clip;
//! - [`ClientPass`], the client pass's walk of the shown objects: the clip events' hand-out, the fades, the gate, the
//!   blocked tick, the walk, the root motion, the movement sounds (audio/creature_sound.rs), the tilt and the look-at;
//! - [`ClientProjectiles`], the projectiles' flight over the level's rays, the client pass's last call;
//! - a creature's update's three, at its turn: [`CreatureTwitch`], the idle twitch, at whichever of its two places the
//!   update's ambient flag picks; [`CreatureStatue`], the statue block's host part (the approach timer, and the party's
//!   update for the controlled creature, movement/follow.rs); [`CreatureStep`], the host's command step (the combat
//!   trees a state change asks for, the place a script set, the abilities, the cast filed, the clips a PlayAnimation
//!   needs, the command carried out, and a 32 begun).
//!
//! The creature parts' systems act on [`PassCreature`], the creature whose turn it is. The mode's update the app holds
//! (the camera, the steering, the dialogue's update, the loading mode's routine) follows the system in `Update`
//! (`crate::frame::ModeUpdateSet`), as the mode's slot +0x20 follows World_Update.

use super::{ScriptTrace, log_slice, rules, trace_ran};
use bevy::ecs::schedule::ScheduleLabel;
use bevy::prelude::*;
use paragon_core::ai::ai_slice::SliceState;
use paragon_core::app::host_orders::HostOrders;
use paragon_core::frame::{CreatureHost, FrameRun, HostPart};
use paragon_core::scripting::events::Dispatched;
use paragon_core::world::objects::door::door_blocks_sight;
use paragon_core::world::state::death_effect::PendingDeath;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object_table::Objects;
use paragon_core::world::state::script_variables::ScriptState;
use paragon_core::world::state::timer::WorldClock;

/// The creature whose turn it is in the world pass, its entity (none for a creature with no body), and its turn: what
/// of its update runs, which the systems of its schedules take as decided and do not test again. A step that acts on
/// another creature (an interaction's partner) finds its entity by id ([`super::ObjectDrawings`]).
#[derive(Resource, Default, Debug, PartialEq, Eq)]
pub(crate) struct PassCreature {
    pub id: u32,
    pub entity: Option<Entity>,
    pub turn: paragon_core::frame::Turn,
}

/// What the frame's switch asked of the bodies ([`HostPart::Switched`]), right after it.
#[derive(ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct FrameSwitched;

/// The client pass's walk of the shown objects as the app holds them ([`HostPart::Client`]).
#[derive(ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct ClientPass;

/// The projectiles' flight, the client pass's last call ([`HostPart::Projectiles`]).
#[derive(ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct ClientProjectiles;

/// The idle twitch of a creature's turn (`UpdateIdleTwitch` 0x006AB6E0), run at one of its two places: after the
/// ambient branch (0x006BE6D2) where the update's ambient flag is set, at the statue block's end (0x006BE884) where it
/// is clear.
#[derive(ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct CreatureTwitch;

/// The host's part of a creature's statue block, run at its turn (after the rings, before the twitch's second place).
#[derive(ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct CreatureStatue;

/// The host's command step of a creature, run at its turn after the step's head.
#[derive(ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct CreatureStep;

/// A schedule for a host part of the world frame. Per-creature micro-schedules (`CreatureTwitch`, `CreatureStatue`,
/// `CreatureStep`, `FrameSwitched`, `ClientProjectiles`) run single-threaded to avoid thread-pool wakeup overhead for
/// tiny sequential passes; [`ClientPass`] runs once per frame across all shown creatures and uses Bevy's default
/// multi-threaded executor so independent client systems run in parallel.
pub(crate) fn schedule(label: impl ScheduleLabel) -> Schedule {
    let label = label.intern();
    let mut schedule = Schedule::new(label);
    if label != ClientPass.intern() {
        schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
    }
    schedule
}

/// One of a creature's schedules run, its time kept for the slice's profile (`PARAGON_SLICE_PROFILE`) under the
/// schedule's name.
fn run_timed(world: &mut World, id: u32, part: &'static str, label: impl ScheduleLabel) {
    let timed = world.get_resource::<SliceState>().and_then(|s| s.time_part(id, part));
    world.run_schedule(label);
    drop(timed);
}

/// The frame's head (the clock advanced, the switch, the gate) over the app's world, which is the rules' world: the
/// frame clock as `FrameUpdate` reads it, the step the last `FrameStep` left (the time played's clock); the host's
/// orders, what the app's systems ordered of the rules since the last head (the options, the test switches), made the
/// world's before any rule of the frame reads them; then the switch, with the modes' parts out of the world for core's
/// call (conversation/mode_host.rs). A pause the switch's enters and leaves make is the world's, which the clock
/// follows at the next frame's head ([`crate::frame::follow_pause`]).
fn begin(world: &mut World) -> FrameRun {
    let frame = world.resource::<Time<crate::frame::Frame>>();
    let (frame, frame_seconds) = (frame.elapsed_secs_f64(), frame.delta_secs());
    let (elapsed, seconds) = {
        let time = world.resource::<Time>();
        (time.elapsed_secs_f64(), time.delta_secs())
    };
    world.resource_mut::<WorldClock>().set_frame_clock(frame);
    if let Some(orders) = world.get_resource_mut::<HostOrders>() {
        let mut orders = std::mem::take(orders.into_inner());
        for line in orders.apply(rules::rules_mut(world)) {
            debug!("{line}");
        }
    }
    crate::conversation::mode_host::begin_frame(world, elapsed, seconds, frame_seconds)
        .expect("the frame head's resources")
}

/// Storage reused across the script dispatches within and between frames.
#[derive(Default)]
pub(crate) struct FrameTrace {
    done: Dispatched,
    dying: Vec<(u64, u32)>,
    finished: Vec<(u32, String)>,
}

/// The level's rooms and sight, as core's parts ask them.
struct Host<'a> {
    /// The area's scene where its static physics is loaded (ground.rs `Ground::walk`).
    ground: Option<&'a crate::movement::ground::Ground>,
    /// The area's scene whatever it holds, its placeables' shapes alone where the level has no static physics.
    scene: Option<&'a crate::movement::ground::Ground>,
    /// The install's tables, used lazily when a sight room-walk crosses a room pair with registered doors.
    install: Option<&'a paragon_assets::Index>,
}

impl CreatureHost for Host<'_> {
    // The perceiver's room sees the newcomer's (ground.rs `views`, asked of every newcomer); clear where the level has
    // no collision.
    fn views(&self, world: &paragon_core::world::World, a: u32, b: u32) -> bool {
        self.ground.is_none_or(|g| g.views(world, a, b))
    }
    // The rooms a creature's room sees (ground.rs `rooms_seen`); every room where the level has no collision.
    fn rooms_seen(&self, world: &paragon_core::world::World, id: u32) -> paragon_core::world::rooms::RoomMask {
        self.ground
            .map_or(paragon_core::world::rooms::RoomMask::ALL, |g| g.rooms_seen(world, id))
    }
    // Line of sight is the eye-to-eye ray (0x0067C530) through the level's collision, after the room walk (0x00687EC0,
    // at 0x006B88C8) through the doors registered in the hero's area (#213: a sentinel behind a closed door was
    // perceived, and the party tried and failed to reach it for ever). A level with no shapes of its own has the scene
    // of its placeables alone, which the ray alone is cast through; its rooms are not walked, as before.
    // Door blocking is evaluated lazily against the live `world` only for room pairs that have registered doors.
    fn sees(&self, world: &paragon_core::world::World, a: u32, b: u32) -> bool {
        match self.ground {
            Some(g) => {
                let rooms = self.install.and_then(|_| {
                    let area = world.place(world.hero())?.area;
                    world.area_rooms(area)
                });
                let data = std::cell::OnceCell::new();
                let blocked = |x: i32, y: i32| {
                    let (Some(rooms), Some(install)) = (rooms, self.install) else {
                        return false;
                    };
                    let ids = rooms.doors_between(x, y);
                    if ids.is_empty() {
                        return false;
                    }
                    let data = data.get_or_init(|| crate::scripting::install_data::InstallData::new(install, None));
                    let ecs = world.ecs();
                    let mut any = false;
                    for &id in ids {
                        let Some(entity) = world.entity_of(id) else {
                            continue;
                        };
                        if ecs.get::<Object>(entity).is_none() {
                            continue;
                        }
                        any = true;
                        if !door_blocks_sight(ecs.get(entity), ecs.get(entity), ecs.get(entity), data) {
                            return false;
                        }
                    }
                    any
                };
                g.walks(world, a, b, &blocked) && g.sees(world, a, b)
            }
            None => self.scene.is_none_or(|p| p.sees(world, a, b)),
        }
    }
}

/// Core's steps of the frame up to its next host part ([`FrameRun::next`]), over the game with the install's scripts
/// and the level's rooms and sight; what they ran logged and traced, and a death they finished traced as the queued
/// events are.
fn next(world: &mut World, run: &mut FrameRun, trace: &mut FrameTrace) -> Option<HostPart> {
    let tracing = world.get_resource::<ScriptTrace>().is_some_and(ScriptTrace::is_enabled);
    if tracing {
        rules::rules_mut(world).snapshot_pending_deaths(&mut trace.dying);
    }
    // The area's scene and install, shared (`Arc`), held for the call.
    let install = crate::world::level::Install::of(world);
    let scene = world.get_resource::<crate::movement::ground::Ground>().cloned();
    let host = Host {
        ground: scene.as_ref().and_then(crate::movement::ground::Ground::walk),
        scene: scene.as_ref(),
        install: install.as_deref(),
    };
    trace.done.ran.clear();
    trace.done.log.clear();
    let part = rules::with_game(world, |f| run.next(&mut f.game, &host, &mut trace.done)).flatten();
    for line in trace.done.log.drain(..) {
        debug!("script: {line}");
    }
    let now = world.resource::<WorldClock>().now;
    if tracing {
        // A death the update finished is DEATH (4) delivered by the host, not through the queue: traced as the queued
        // ones are.
        let objects = world.resource::<Objects>();
        trace.finished.clear();
        trace.finished.extend(trace.dying.iter().filter_map(|&(_, id)| {
            let entity = objects.entity(id);
            if entity.is_some_and(|e| world.get::<PendingDeath>(e).is_some()) {
                return None;
            }
            let script = entity
                .and_then(|e| world.get::<ScriptState>(e))
                .map_or_default(|state| state.script.clone());
            Some((id, script))
        }));
        let mut lines = world.get_resource_mut::<ScriptTrace>();
        if let Some(lines) = lines.as_deref_mut() {
            for (id, script) in trace.finished.drain(..) {
                lines.push(format!("{now:.2} s: event 4 to {id}: {script}"));
            }
        }
        trace_ran(lines.as_deref_mut(), now, trace.done.ran.drain(..));
    } else {
        trace_ran(None, now, trace.done.ran.drain(..));
    }
    part
}

/// A host part run as its schedule: a creature's with [`PassCreature`] made the creature whose turn it is, its entity
/// the drawing its id finds now (`objects::drawing_in`).
fn host_part(world: &mut World, part: HostPart) {
    let turn = match part {
        HostPart::Switched => return world.run_schedule(FrameSwitched),
        HostPart::Client => return world.run_schedule(ClientPass),
        HostPart::Projectiles => return world.run_schedule(ClientProjectiles),
        HostPart::Twitch(turn) | HostPart::Statue(turn) | HostPart::Step(turn) => turn,
    };
    let entity = super::objects::drawing_in(world, turn.id);
    world.get_resource_or_init::<PassCreature>().set_if_neq(PassCreature {
        id: turn.id,
        entity,
        turn,
    });
    match part {
        HostPart::Twitch(_) => run_timed(world, turn.id, "twitch", CreatureTwitch),
        HostPart::Statue(_) => run_timed(world, turn.id, "statue", CreatureStatue),
        _ => run_timed(world, turn.id, "step", CreatureStep),
    }
}

/// The world's frame, walked: the head (the clock, the switch, the gate), then core's steps and the app's parts in
/// core's order until the frame is over (the module's head).
pub(crate) fn world_frame(world: &mut World, mut trace: Local<FrameTrace>) {
    // PARAGON_SLICE_PROFILE: each pass logged, per level and per creature, as measured against the budgets.

    if !world.contains_resource::<crate::world::level::Install>() || !rules::has_rules(world) {
        return;
    }
    // While a multi-frame world load is running, never run client updates, projectiles, or event drains against a
    // half-torn-down or half-spawned area (#93). During `LoadPhase::NewSave`, when the loading mode is interruptible
    // (#463), still run the frame head so a queued request can switch out of `GameMode::Loading`.
    if crate::world::transition::has_active_load(world) {
        if world
            .get_resource::<paragon_core::gui::Interface>()
            .is_some_and(|ui| ui.loading.is_interruptible())
        {
            let run = begin(world);
            if let Some(switch) = run.switched() {
                crate::modes::publish_switch(world, switch);
            }
        }
        return;
    }
    let mut run = begin(world);
    if crate::settings::Settings::in_world(world).diagnostics.slice_profile {
        world.resource_mut::<SliceState>().set_profiling(true);
    }
    world.init_resource::<PassCreature>();
    while let Some(part) = next(world, &mut run, &mut trace) {
        if let (HostPart::Switched, Some(switch)) = (&part, run.switched()) {
            crate::modes::publish_switch(world, switch);
        }
        host_part(world, part);
    }
    let elapsed = world.resource::<Time>().elapsed_secs();
    if let Some(report) = world.resource::<SliceState>().report() {
        log_slice(report, elapsed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// FrameUpdate (0x005D7560) passes the frame timer's step to GameModeController::Update
    /// (0x00641F90). GameModeExplore::Update (0x00712F90) fades colour even while paused.
    #[test]
    fn ecs_proof_paused_explore_colour_fade_uses_frame_delta() {
        let mut made = paragon_core::world::World::default();
        made.set_paused(true, false);
        made.frame_effects_mut().set_colour_fade(1.0);
        made.frame_effects_mut().explore_colour_fade(2.0);
        let mut frame = Time::<crate::frame::Frame>::default();
        frame.advance_by(std::time::Duration::from_millis(250));
        let index = paragon_assets::Index::build(&std::env::temp_dir().join("ecs-proof"), None, None).unwrap();
        let mut app = App::new();
        rules::rules_into(app.world_mut(), made);
        app.init_resource::<Time>()
            .insert_resource(frame)
            .init_resource::<crate::scripting::ScriptCache>()
            .insert_resource(crate::world::level::Install(index.into()))
            .init_schedule(FrameSwitched)
            .init_schedule(ClientPass)
            .init_schedule(ClientProjectiles)
            .add_systems(Update, world_frame);
        app.update();
        let world = rules::rules(app.world());
        assert!(world.paused());
        assert_eq!(world.frame_effects().colour_fade(), 0.875);
    }

    #[test]
    fn movement_sees_released_walkers_in_the_same_pass() {
        use crate::creature::clipset::ClipSet;
        use crate::scripting::performer::Performer;
        use bevy::platform::collections::HashMap;
        use paragon_core::gui::GameMode;
        use paragon_core::world::resources::ReleasedWalkers;

        let mut made = paragon_core::world::World::default();
        made.game_mode_controller_mut().set_mode_for_test(GameMode::Explore);
        let creature = made.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "walker",
            "",
            made.module(),
            paragon_core::math::Vec3::ZERO,
        );
        made.ecs_mut().resource_mut::<ReleasedWalkers>().0.push(creature);

        let mut app = App::new();
        app.init_resource::<Time>().init_resource::<ScriptTrace>();
        rules::rules_into(app.world_mut(), made);
        let mut performer = Performer::new(AnimationNodeIndex::new(1), HashMap::default());
        performer.carrying.blocked.keep();
        let drawing = super::super::objects::spawn_drawing(
            app.world_mut(),
            creature,
            (
                performer,
                crate::world::level::Walker::default(),
                AnimationPlayer::default(),
                ClipSet::new(),
            ),
        );
        app.add_systems(Update, super::super::commands::carry_out_frame);
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_millis(16));
        app.update();
        assert!(app.world().resource::<ReleasedWalkers>().0.is_empty());
        assert_eq!(
            app.world().get::<Performer>(drawing).unwrap().carrying.blocked.state(),
            2,
            "released walker transitioned to Repath in the same pass"
        );
    }

    /// A mark a host part's system leaves on the creature whose turn it is.
    #[derive(Component)]
    struct Marked;

    /// When a creature's host part queues a change to the app's world (a command step's root motion, its controller let
    /// go), the change shall be made before the part hands back to core's walk of the frame, so that core's next step
    /// and every later part of the frame see it.
    #[test]
    fn a_host_parts_commands_are_applied_before_the_next_core_step() {
        let mut made = paragon_core::world::World::default();
        let id = made.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "turn",
            "",
            made.module(),
            paragon_core::math::Vec3::ZERO,
        );
        let mut app = App::new();
        rules::rules_into(app.world_mut(), made);
        app.add_schedule(schedule(CreatureStep));
        app.add_systems(CreatureStep, |mut commands: Commands, pass: Res<PassCreature>| {
            if let Some(entity) = pass.entity {
                commands.entity(entity).insert(Marked);
            }
        });
        let creature = crate::scripting::objects::spawn_drawing(app.world_mut(), id, ());
        let turn = paragon_core::frame::Turn {
            id,
            ..Default::default()
        };
        host_part(app.world_mut(), HostPart::Step(turn));
        assert!(
            app.world().get::<Marked>(creature).is_some(),
            "the part's change made before it returned"
        );
    }

    /// While a multi-frame world load (`ActiveLoad`) is in progress, `world_frame` must not drain queued script
    /// events even if `loading_kind` has already transitioned to `AreaLoadSteps` (Phase 5 -> Phase 6 window).
    #[test]
    fn world_frame_does_not_drain_events_while_active_load_is_running() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let mut made = paragon_core::world::World::default();
        made.ask_new_game();
        made.update_game_mode(&mut paragon_core::game_modes::game_mode_controller::NoHost);
        made.begin_area_load_steps();
        let mut event = paragon_core::scripting::events::EventData::new(1001);
        event.target = made.module();
        made.add_event_now(event.target, event);

        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Time<crate::frame::Frame>>()
            .init_resource::<crate::scripting::ScriptCache>()
            .init_resource::<crate::conversation::dialogue::open_conversation::Dialogue>()
            .init_resource::<crate::conversation::cutscene::Cutscenes>()
            .insert_resource(crate::world::level::Install(install));
        rules::rules_into(app.world_mut(), made);
        crate::world::transition::insert_test_active_load(app.world_mut());

        app.add_systems(Update, world_frame);
        app.update();

        assert!(
            rules::rules(app.world()).has_queued(1001),
            "queued script event must wait while ActiveLoad is in progress"
        );
    }
}
