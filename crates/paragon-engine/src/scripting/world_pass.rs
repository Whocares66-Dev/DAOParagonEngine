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
use bevy::platform::collections::HashSet;
use bevy::prelude::*;
use paragon_core::ai::ai_slice::SliceState;
use paragon_core::app::host_orders::HostOrders;
use paragon_core::frame::{CreatureHost, FrameRun, HostPart};
use paragon_core::scripting::events::Dispatched;
use paragon_core::world::objects::door::door_blocks_sight;
use paragon_core::world::properties::{is_dead_creature, set::CreatureProperties};
use paragon_core::world::resources::{AreaObjects, ReleasedWalkers};
use paragon_core::world::rooms::Door;
use paragon_core::world::state::death_effect::Deaths;
use paragon_core::world::state::object::{Object, place::Place};
use paragon_core::world::state::object_table::{ObjectId, Objects};
use paragon_core::world::state::script_variables::ScriptState;
use paragon_core::world::state::timer::WorldClock;
use paragon_core::world::{ActiveHero, ActiveModule};

/// The creature whose turn it is in the world pass, its entity (none for a creature with no body), and its turn: what
/// of its update runs, which the systems of its schedules take as decided and do not test again. A step that acts on
/// another creature (an interaction's partner) finds its entity by id ([`super::ObjectDrawings`]).
#[derive(Resource, Default, Debug, PartialEq, Eq)]
pub(crate) struct PassCreature {
    pub id: u32,
    pub entity: Option<Entity>,
    pub turn: paragon_core::frame::Turn,
}

/// Core's health reading and the released waits needed by the client movement tick.
#[derive(Resource, Default)]
pub(crate) struct ClientWalkers {
    pub(crate) released: Vec<u32>,
    pub(crate) dead: HashSet<u32>,
}

/// Whether the creature whose stance is about to change has died.
#[derive(Resource)]
pub(super) struct StanceDead(pub(super) bool);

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
    if label == ClientPass.intern() {
        schedule.add_systems(
            client_walkers
                .after(crate::creature::update_gate::UpdateGateSet)
                .after(crate::movement::command_end::apply_command_ends)
                .before(super::commands::carry_out_frame)
                .before(crate::creature::root_motion::RootMotionSet),
        );
    } else {
        schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
        if label == CreatureStep.intern() {
            schedule.add_systems(stance_health.before(super::commands::stance));
        }
    }
    schedule
}

fn client_walkers(
    mut commands: Commands,
    time: Option<Res<Time>>,
    has_rules: Option<Res<ActiveModule>>,
    table: Option<Res<Objects>>,
    drawings: Query<&super::Draws, With<crate::world::level::Walker>>,
    ids: Query<&ObjectId>,
    objects: Query<(&Object, Option<&CreatureProperties>)>,
    mut released: Option<ResMut<ReleasedWalkers>>,
    walkers: Option<ResMut<ClientWalkers>>,
    mut dead: Local<HashSet<u32>>,
) {
    // A client pass run on its own can place drawings without advancing the game clock.
    if time.is_none() {
        commands.init_resource::<Time>();
    }
    if has_rules.is_none() {
        return;
    }
    let Some(table) = table else {
        return;
    };
    dead.clear();
    dead.extend(drawings.iter().filter_map(|draws| {
        let id = draws.id_in(&ids)?;
        let entity = table.entity(id)?;
        let (object, properties) = objects.get(entity).ok()?;
        is_dead_creature(object, properties).then_some(id)
    }));
    let released = released
        .as_mut()
        .filter(|released| !released.0.is_empty())
        .map_or_else(Vec::new, |released| std::mem::take(&mut released.0));
    if let Some(mut walkers) = walkers {
        if !released.is_empty() || !walkers.released.is_empty() {
            walkers.released = released;
        }
        if walkers.dead != *dead {
            std::mem::swap(&mut walkers.dead, &mut dead);
        }
    } else {
        commands.insert_resource(ClientWalkers {
            released,
            dead: std::mem::take(&mut *dead),
        });
    }
}

fn stance_health(
    mut commands: Commands,
    has_rules: Option<Res<ActiveModule>>,
    table: Option<Res<Objects>>,
    pass: Option<Res<PassCreature>>,
    drawings: Query<&super::Draws>,
    ids: Query<&ObjectId>,
    objects: Query<(&Object, Option<&CreatureProperties>)>,
    stance: Option<ResMut<StanceDead>>,
) {
    let dead = has_rules.is_some()
        && table.is_some_and(|table| {
            pass.and_then(|pass| pass.entity)
                .and_then(|entity| drawings.get(entity).ok())
                .and_then(|draws| draws.id_in(&ids))
                .and_then(|id| table.entity(id))
                .and_then(|entity| objects.get(entity).ok())
                .is_some_and(|(object, properties)| is_dead_creature(object, properties))
        });
    if let Some(stance) = stance {
        stance.map_unchanged(|stance| &mut stance.0).set_if_neq(dead);
    } else {
        commands.insert_resource(StanceDead(dead));
    }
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
    let frame = world.resource::<Time<crate::frame::Frame>>().elapsed_secs_f64();
    let (elapsed, seconds) = {
        let time = world.resource::<Time>();
        (time.elapsed_secs_f64(), time.delta_secs())
    };
    world.resource_mut::<WorldClock>().set_frame_clock(frame);
    if let Some(orders) = world.get_resource_mut::<HostOrders>() {
        let mut orders = std::mem::take(orders.into_inner());
        for line in orders.apply(rules::rules_mut(world)) {
            info!("{line}");
        }
    }
    crate::conversation::mode_host::begin_frame(world, elapsed, seconds).expect("the frame head's resources")
}

/// Storage reused across the script dispatches within and between frames.
#[derive(Default)]
pub(crate) struct FrameTrace {
    doors: Vec<Door>,
    dying: Vec<u32>,
    finished: Vec<(u32, String)>,
}

/// The level's rooms and sight, as core's parts ask them.
struct Host<'a> {
    /// The area's scene where its static physics is loaded (ground.rs `Ground::walk`).
    ground: Option<&'a crate::movement::ground::Ground>,
    /// The area's scene whatever it holds, its placeables' shapes alone where the level has no static physics.
    scene: Option<&'a crate::movement::ground::Ground>,
    doors: &'a [paragon_core::world::rooms::Door],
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
    fn sees(&self, world: &paragon_core::world::World, a: u32, b: u32) -> bool {
        match self.ground {
            Some(g) => {
                let blocked = |x: i32, y: i32| paragon_core::world::rooms::pair_blocked(self.doors, x, y);
                g.walks(world, a, b, &blocked) && g.sees(world, a, b)
            }
            None => self.scene.is_none_or(|p| p.sees(world, a, b)),
        }
    }
}

/// The doors registered in the hero's area, each as it stands, which the room walk of perception's sight passes through
/// (core's `World::area_doors`).
fn read_doors(world: &World, doors: &mut Vec<Door>) {
    let Some(install) = world.get_resource::<crate::world::level::Install>() else {
        doors.clear();
        return;
    };
    let objects = world.resource::<Objects>();
    let hero = objects.entity(world.resource::<ActiveHero>().0);
    let rooms = hero
        .and_then(|entity| world.get::<Place>(entity))
        .and_then(|place| world.resource::<AreaObjects>().rooms(place.area));
    let data = crate::scripting::install_data::InstallData::new(&install.0, None);
    paragon_core::world::rooms::collect_doors(rooms, doors, |id| {
        let entity = objects.entity(id)?;
        world.get::<Object>(entity)?;
        Some(door_blocks_sight(
            world.get(entity),
            world.get(entity),
            world.get(entity),
            Some(&data),
        ))
    });
}

/// Core's steps of the frame up to its next host part ([`FrameRun::next`]), over the game with the install's scripts
/// and the level's rooms and sight; what they ran logged and traced, and a death they finished traced as the queued
/// events are.
fn next(world: &mut World, run: &mut FrameRun, trace: &mut FrameTrace) -> Option<HostPart> {
    read_doors(world, &mut trace.doors);
    let tracing = world.contains_resource::<ScriptTrace>();
    if tracing {
        trace.dying.clear();
        trace
            .dying
            .extend(world.resource::<Deaths>().dying.iter().map(|d| d.creature));
    }
    // The area's scene, shared (`Arc`), held for the call.
    let scene = world.get_resource::<crate::movement::ground::Ground>().cloned();
    let host = Host {
        ground: scene.as_ref().and_then(crate::movement::ground::Ground::walk),
        scene: scene.as_ref(),
        doors: &trace.doors,
    };
    let mut done = Dispatched::default();
    let part = rules::with_game(world, |f| run.next(f, &host, &mut done)).flatten();
    if !tracing {
        return part;
    }
    // A death the update finished is DEATH (4) delivered by the host, not through the queue: traced as the queued ones
    // are.
    let now = world.resource::<WorldClock>().now;
    let dying = &world.resource::<Deaths>().dying;
    let objects = world.resource::<Objects>();
    trace.finished.clear();
    trace.finished.extend(
        trace
            .dying
            .iter()
            .copied()
            .filter(|&id| !dying.iter().any(|d| d.creature == id))
            .map(|id| {
                let script = objects
                    .entity(id)
                    .and_then(|entity| world.get::<ScriptState>(entity))
                    .map_or_default(|state| state.script.clone());
                (id, script)
            }),
    );
    let Some(mut lines) = world.get_resource_mut::<ScriptTrace>() else {
        return part;
    };
    for (id, script) in trace.finished.drain(..) {
        lines.push(format!("{now:.2} s: event 4 to {id}: {script}"));
    }
    for line in done.log {
        info!("script: {line}");
    }
    trace_ran(&mut lines, now, done.ran);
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
    static SLICE_PROFILE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

    if !world.contains_resource::<crate::world::level::Install>() || !rules::has_rules(world) {
        return;
    }
    let mut run = begin(world);
    if *SLICE_PROFILE.get_or_init(|| std::env::var_os("PARAGON_SLICE_PROFILE").is_some()) {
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

    #[test]
    fn movement_sees_released_walkers_in_the_same_pass() {
        let mut made = paragon_core::world::World::default();
        let creature = made.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "walker",
            "",
            made.module(),
            paragon_core::math::Vec3::ZERO,
        );
        let dead = made.creature_dead(creature);
        made.ecs_mut().resource_mut::<ReleasedWalkers>().0.push(creature);

        let mut app = App::new();
        rules::rules_into(app.world_mut(), made);
        super::super::objects::spawn_drawing(app.world_mut(), creature, crate::world::level::Walker::default());
        let read = move |walkers: Res<ClientWalkers>, _time: Res<Time>, mut first: Local<bool>| {
            assert_eq!(walkers.dead.contains(&creature), dead);
            if *first {
                assert!(walkers.released.is_empty());
            } else {
                assert_eq!(walkers.released, [creature]);
                *first = true;
            }
        };
        app.add_systems(Update, (client_walkers, read).chain());
        app.update();
        app.update();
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
}
