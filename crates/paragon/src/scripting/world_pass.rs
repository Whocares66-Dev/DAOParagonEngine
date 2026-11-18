//! The world's frame (`CClientExoApp::FrameUpdate` 0x005D7560 into `GameModeController::Update` 0x00641F90): one exclusive
//! system, [`world_frame`], that walks core's frame ([`paragon_core::frame::FrameRun`], its order declared once in
//! [`paragon_core::frame::FRAME`]) and runs each part only the app can run ([`paragon_core::frame::HostPart`]) as a
//! schedule of its own, holding nothing of the game between: core's steps run over the game the app lends each
//! [`paragon_core::frame::FrameRun::next`]. The host's parts, in the frame's order:
//! - [`FrameSwitched`], what the switch's Leave and Enter asked of the bodies: the party after a conversation
//!   (movement/follow.rs), the dialogue's entry acts, a release's clip;
//! - [`ClientPass`], the client pass's walk of the shown objects: the clip events' hand-out, the gate, the walk, the root
//!   motion, the tilt, the look-at, the fades and the blocked tick;
//! - [`ClientProjectiles`], the projectiles' flight over the level's rays, the client pass's last call;
//! - a creature's update's three, at its turn: [`CreatureTwitch`], the idle twitch, at whichever of its two places the
//!   update's ambient flag picks; [`CreatureStatue`], the statue block's host part (the approach timer, and the party's
//!   update for the controlled creature, movement/follow.rs); [`CreatureStep`], the host's command step (the combat trees a
//!   state change asks for, the place a script set, the abilities, the cast filed, the clips a PlayAnimation needs, the
//!   command carried out, and a 32 begun).
//!
//! The creature parts' systems act on [`PassCreature`], the creature whose turn it is. The mode's update the app holds (the
//! camera, the steering, the dialogue's update, the loading mode's routine) follows the system in `Update`
//! (`crate::frame::ModeUpdateSet`), as the mode's slot +0x20 follows World_Update.

use super::{ScriptCache, ScriptObject, ScriptTrace, ScriptWorld, log_slice, trace_ran, with_functions};
use crate::scripting::performer::Performer;
use bevy::ecs::schedule::ScheduleLabel;
use bevy::ecs::system::{SystemParam, SystemState};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::frame::{CreatureHost, FrameRun, HostPart};
use paragon_core::scripting::events::Dispatched;

/// The creature whose turn it is in the world pass, its entities (none for a creature with no body; more than one while an
/// area's stale drawing is kept beside the walked one), and its turn: what of its update runs, which the systems of its
/// schedules take as decided and do not test again.
#[derive(Resource, Default, Debug)]
pub(crate) struct PassCreature {
    pub id: u32,
    pub entities: Vec<Entity>,
    pub turn: paragon_core::frame::Turn,
    /// Every creature's bodies this frame, by id: a step that acts on another creature (an interaction's partner) finds its
    /// entities here, not by a search.
    pub bodies: std::sync::Arc<HashMap<u32, Vec<Entity>>>,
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

/// The idle twitch of a creature's turn (`UpdateIdleTwitch` 0x006AB6E0), run at one of its two places: after the ambient
/// branch (0x006BE6D2) where the update's ambient flag is set, at the statue block's end (0x006BE884) where it is clear.
#[derive(ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct CreatureTwitch;

/// The host's part of a creature's statue block, run at its turn (after the rings, before the twitch's second place).
#[derive(ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct CreatureStatue;

/// The host's command step of a creature, run at its turn after the step's head.
#[derive(ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct CreatureStep;

/// A turn's schedule: its systems are chained, and run once per creature, so on this thread, with no executor's tasks.
pub(crate) fn schedule(label: impl ScheduleLabel) -> Schedule {
    let mut schedule = Schedule::new(label);
    schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
    schedule
}

/// One of a creature's schedules run, its time kept for the slice's profile (`PARAGON_SLICE_PROFILE`) under the schedule's name.
fn run_timed(world: &mut World, id: u32, part: &'static str, label: impl ScheduleLabel) {
    let timed = world
        .get_resource::<ScriptWorld>()
        .and_then(|w| w.0.slice.time_part(id, part));
    world.run_schedule(label);
    drop(timed);
}

/// What the frame's head needs of the app: the clocks, the world, the install and the modes' parts the switch calls on.
#[derive(SystemParam)]
pub(crate) struct Head<'w, 's> {
    time: Res<'w, Time>,
    clock: ResMut<'w, Time<Virtual>>,
    agreed: ResMut<'w, super::AgreedPause>,
    world: ResMut<'w, ScriptWorld>,
    install: Res<'w, crate::world::level::Install>,
    cache: ResMut<'w, ScriptCache>,
    talks: Option<Res<'w, crate::conversation::dialogue::talks::Talks>>,
    modes: crate::conversation::mode_host::ModeParts<'w, 's>,
}

impl Head<'_, '_> {
    /// The frame's head (the clock advanced, the switch, the gate), the game's pause agreed with the clock before it and
    /// after it ([`super::agree_on_pause`]).
    fn begin(&mut self) -> FrameRun {
        let Head {
            time,
            clock,
            agreed,
            world,
            install,
            cache,
            talks,
            modes,
        } = self;
        super::agree_on_pause(&mut world.0, clock, &mut agreed.0);
        let run = modes.begin_frame(
            &mut world.0,
            &install.0,
            cache,
            talks.as_deref(),
            time.elapsed_secs_f64(),
            time.delta_secs(),
        );
        super::agree_on_pause(&mut world.0, clock, &mut agreed.0);
        run
    }
}

/// The bodies' query core's parts read the creatures' playing rows from.
type Bodies<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static ScriptObject,
        Option<&'static mut Performer>,
        Option<&'static crate::creature::clipset::ClipSet>,
    ),
>;

/// What core's steps need of the app.
#[derive(SystemParam)]
pub(crate) struct Core<'w, 's> {
    time: Res<'w, Time>,
    clock: ResMut<'w, Time<Virtual>>,
    agreed: ResMut<'w, super::AgreedPause>,
    world: ResMut<'w, ScriptWorld>,
    install: Res<'w, crate::world::level::Install>,
    cache: ResMut<'w, ScriptCache>,
    trace: ResMut<'w, ScriptTrace>,
    talks: Option<Res<'w, crate::conversation::dialogue::talks::Talks>>,
    ground: Option<Res<'w, crate::movement::ground::Ground>>,
    placeables: Option<Res<'w, crate::movement::ground::PlaceablesOnly>>,
    bodies: Bodies<'w, 's>,
}

/// The level's rooms and sight, and the creatures' playing rows, as core's parts ask them.
struct Host<'a, 'w, 's> {
    ground: Option<&'a crate::movement::ground::Ground>,
    /// The placeables' scene where the level has no shapes (ground.rs `sight`).
    placeables: Option<&'a crate::movement::ground::Ground>,
    doors: &'a [paragon_core::world::rooms::Door],
    bodies: &'a Bodies<'w, 's>,
    entities: &'a HashMap<u32, Vec<Entity>>,
}

impl CreatureHost for Host<'_, '_, '_> {
    // The perceiver's room sees the newcomer's (ground.rs `views`, asked of every newcomer); clear where the level has no
    // collision.
    fn views(&self, world: &paragon_core::world::World, a: u32, b: u32) -> bool {
        self.ground.is_none_or(|g| g.views(world, a, b))
    }
    // The rooms a creature's room sees (ground.rs `rooms_seen`); every room where the level has no collision.
    fn rooms_seen(&self, world: &paragon_core::world::World, id: u32) -> paragon_core::world::rooms::RoomMask {
        self.ground
            .map_or(paragon_core::world::rooms::RoomMask::ALL, |g| g.rooms_seen(world, id))
    }
    // Line of sight is the eye-to-eye ray (0x0067C530) through the level's collision, after the room walk (0x00687EC0, at
    // 0x006B88C8) through the doors registered in the hero's area (#213: a sentinel behind a closed door was perceived, and
    // the party tried and failed to reach it for ever). A level with no shapes of its own has the placeables' scene, which
    // the ray alone is cast through (ground.rs `sight`); its rooms are not walked, as before.
    fn sees(&self, world: &paragon_core::world::World, a: u32, b: u32) -> bool {
        match self.ground {
            Some(g) => {
                let blocked = |x: i32, y: i32| paragon_core::world::rooms::pair_blocked(self.doors, x, y);
                g.walks(world, a, b, &blocked) && g.sees(world, a, b)
            }
            None => self.placeables.is_none_or(|p| p.sees(world, a, b)),
        }
    }
    // The creature's playing animation row (`CCObject::GetPlayingAnimation` 0x006956B0), from its first body.
    fn playing(&self, id: u32) -> Option<i32> {
        let (_, _, performer, clips) = self.bodies.get(*self.entities.get(&id)?.first()?).ok()?;
        performer.and(Some(clips?.row())) // the recorded +0x13C, 0x006956B8
    }
}

impl Core<'_, '_> {
    /// The doors registered in the hero's area, each as it stands, which the room walk of perception's sight passes
    /// through (core's `World::area_doors`).
    fn doors(&self) -> Vec<paragon_core::world::rooms::Door> {
        let world = &self.world.0;
        let Some(hero_area) = world.get(world.hero()).map(|h| h.area) else {
            return Vec::new();
        };
        let data = crate::scripting::install_data::InstallData::new(&self.install.0, None);
        world.area_doors(hero_area, Some(&data))
    }

    /// Core's steps of the frame up to its next host part ([`FrameRun::next`]), over the game with the install's scripts
    /// and the level's rooms and sight; what they ran logged and traced, a death they finished traced as the queued events
    /// are, and the game's pause agreed with the clock after them.
    fn next(&mut self, run: &mut FrameRun, entities: &HashMap<u32, Vec<Entity>>) -> Option<HostPart> {
        let doors = self.doors();
        let dying: Vec<u32> = self.world.0.dying.iter().map(|d| d.creature).collect();
        let mut done = Dispatched::default();
        let part = {
            let Core {
                world,
                install,
                cache,
                talks,
                ground,
                placeables,
                bodies,
                ..
            } = self;
            let host = Host {
                ground: ground.as_deref(),
                placeables: placeables.as_deref().map(|p| &p.0),
                doors: &doors,
                bodies,
                entities,
            };
            with_functions(world, &install.0, cache, talks.as_deref(), |f| {
                run.next(f, &host, &mut done)
            })
        };
        // A death the update finished is DEATH (4) delivered by the host, not through the queue: traced as the queued ones are.
        let now = self.world.0.now;
        for id in dying {
            if !self.world.0.dying.iter().any(|d| d.creature == id) {
                let script = self.world.0.get(id).map(|o| o.script.clone()).unwrap_or_default();
                self.trace.push(format!("{now:.2} s: event 4 to {id}: {script}"));
            }
        }
        for line in done.log {
            info!("script: {line}");
        }
        trace_ran(&mut self.trace, now, done.ran);
        // A pause a script set or lifted (`CClientExoApp::SetPaused` 0x005D6740 from ToggleGamePause 0x0066A7A0 or
        // ShowStartMenu's unpause) is the clock's at once.
        super::agree_on_pause(&mut self.world.0, &mut self.clock, &mut self.agreed.0);
        part
    }

    /// CREATURE_SPAWN_DEAD for the creatures placed since the last frame (Functions::spawn_dead), read after their
    /// instance and before their SPAWN is delivered.
    fn spawn_dead(&mut self) {
        let Core {
            world,
            install,
            cache,
            talks,
            ..
        } = self;
        for object in std::mem::take(&mut world.0.spawn_dead_pending) {
            with_functions(world, &install.0, cache, talks.as_deref(), |f| {
                paragon_core::game::effects::death::spawn_dead(&mut f.game, object)
            });
        }
    }
}

/// A host part run as its schedule: a creature's with [`PassCreature`] made the creature whose turn it is.
fn host_part(world: &mut World, part: HostPart, entities: &std::sync::Arc<HashMap<u32, Vec<Entity>>>) {
    let turn = match part {
        HostPart::Switched => return world.run_schedule(FrameSwitched),
        HostPart::Client => return world.run_schedule(ClientPass),
        HostPart::Projectiles => return world.run_schedule(ClientProjectiles),
        HostPart::Twitch(turn) | HostPart::Statue(turn) | HostPart::Step(turn) => turn,
    };
    world.insert_resource(PassCreature {
        id: turn.id,
        entities: entities.get(&turn.id).cloned().unwrap_or_default(),
        turn,
        bodies: entities.clone(),
    });
    match part {
        HostPart::Twitch(_) => run_timed(world, turn.id, "twitch", CreatureTwitch),
        HostPart::Statue(_) => run_timed(world, turn.id, "statue", CreatureStatue),
        _ => run_timed(world, turn.id, "step", CreatureStep),
    }
}

/// The world's frame, walked: the head (the clock, the switch, the gate), then core's steps and the app's parts in core's
/// order until the frame is over (the module's head).
pub(crate) fn world_frame(world: &mut World, head: &mut SystemState<Head>, core: &mut SystemState<Core>) {
    if !world.contains_resource::<crate::world::level::Install>() || !world.contains_resource::<ScriptWorld>() {
        return;
    }
    let mut run = head.get_mut(world).expect("the frame head's resources").begin();
    head.apply(world);
    let entities = {
        let mut c = core.get_mut(world).expect("the world pass's resources");
        // PARAGON_SLICE_PROFILE: each pass logged, per level and per creature, as measured against the budgets.
        static SLICE_PROFILE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if *SLICE_PROFILE.get_or_init(|| std::env::var_os("PARAGON_SLICE_PROFILE").is_some()) {
            c.world.0.slice.set_profiling(true);
        }
        c.spawn_dead();
        let mut entities: HashMap<u32, Vec<Entity>> = HashMap::new();
        for (entity, object, ..) in c.bodies.iter() {
            entities.entry(object.0).or_default().push(entity);
        }
        std::sync::Arc::new(entities)
    };
    core.apply(world);
    world.init_resource::<PassCreature>();
    loop {
        let part = core
            .get_mut(world)
            .expect("the world pass's resources")
            .next(&mut run, &entities);
        core.apply(world);
        let Some(part) = part else { break };
        host_part(world, part, &entities);
    }
    let c = core.get_mut(world).expect("the world pass's resources");
    if let Some(report) = c.world.0.slice.report() {
        log_slice(report, c.time.elapsed_secs());
    }
    core.apply(world);
}
