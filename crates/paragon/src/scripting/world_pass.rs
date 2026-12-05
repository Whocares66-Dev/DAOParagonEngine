//! The world's frame (`CClientExoApp::FrameUpdate` 0x005D7560 into `GameModeController::Update` 0x00641F90): one exclusive
//! system, [`world_frame`], that walks core's frame ([`paragon_core::frame::FrameRun`], its order declared once in
//! [`paragon_core::frame::FRAME`]) and runs each part only the app can run ([`paragon_core::frame::HostPart`]) as a
//! schedule of its own, holding nothing of the game between: core's steps run over the game the app lends each
//! [`paragon_core::frame::FrameRun::next`]. The host's parts, in the frame's order:
//! - the switch the head made published as the game mode's state (crate::modes), its hooks run; then [`FrameSwitched`],
//!   what the switch's Leave and Enter asked of the bodies: the party after a conversation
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

use super::{Objects, ScriptCache, ScriptObject, ScriptTrace, ScriptWorld, log_slice, rules, trace_ran};
use crate::scripting::performer::Performer;
use bevy::ecs::schedule::ScheduleLabel;
use bevy::ecs::system::{SystemParam, SystemState};
use bevy::prelude::*;
use paragon_core::frame::{CreatureHost, FrameRun, HostPart};
use paragon_core::scripting::events::Dispatched;

/// The creature whose turn it is in the world pass, its entity (none for a creature with no body), and its turn: what of its
/// update runs, which the systems of its schedules take as decided and do not test again. A step that acts on another
/// creature (an interaction's partner) finds its entity by id ([`Objects`]).
#[derive(Resource, Default, Debug)]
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
    let timed = rules::has_rules(world)
        .then(|| rules::rules(world).slice.time_part(id, part))
        .flatten();
    world.run_schedule(label);
    drop(timed);
}

/// What the frame's head needs of the app: the clocks, the world, the install and the modes' parts the switch calls on.
/// It holds the rules' world beside the modes' parts (conversation/mode_host.rs `ModeParts`: the dialogue, the barks,
/// the cutscenes and the `Commands` the switch's leave and enter use), which the switch's host borrows across core's call:
/// those become resources scoped out and a queue of their own with the conversation's step (plan-b2c step 5, CV) or the
/// switch, and the head then reaches the rules through the seam as the rest of the frame does.
#[derive(SystemParam)]
pub(crate) struct Head<'w, 's> {
    time: Res<'w, Time>,
    frame: Res<'w, Time<crate::frame::Frame>>,
    world: ResMut<'w, ScriptWorld>,
    install: Res<'w, crate::world::level::Install>,
    cache: ResMut<'w, ScriptCache>,
    talks: Option<Res<'w, crate::conversation::dialogue::talks::Talks>>,
    modes: crate::conversation::mode_host::ModeParts<'w, 's>,
    /// What the app's systems ordered of the rules since the last head (the options, the test switches).
    orders: Option<ResMut<'w, paragon_core::app::host_orders::HostOrders>>,
}

impl Head<'_, '_> {
    /// The frame's head (the clock advanced, the switch, the gate). A pause the switch's enters and leaves make is the
    /// world's, which the clock follows at the next frame's head ([`crate::frame::follow_pause`]).
    fn begin(&mut self) -> FrameRun {
        let Head {
            time,
            frame,
            world,
            install,
            cache,
            talks,
            modes,
            orders,
        } = self;
        // The frame clock as `FrameUpdate` reads it, the step the last `FrameStep` left: the time played's clock.
        world.0.set_frame_clock(frame.elapsed_secs_f64());
        // The host's orders made the world's before any rule of the frame reads them.
        if let Some(orders) = orders {
            for line in orders.apply(&mut world.0) {
                info!("{line}");
            }
        }
        modes.begin_frame(
            &mut world.0,
            &install.0,
            cache,
            talks.as_deref(),
            time.elapsed_secs_f64(),
            time.delta_secs(),
        )
    }
}

/// What core's steps need of the app beside the rules: the clock, and the bodies whose playing rows core's parts read.
#[derive(SystemParam)]
pub(crate) struct Core<'w, 's> {
    time: Res<'w, Time>,
    bodies: Query<
        'w,
        's,
        (
            Entity,
            &'static ScriptObject,
            &'static crate::creature::clipset::ClipSet,
        ),
        With<Performer>,
    >,
    objects: Objects<'w>,
}

impl Core<'_, '_> {
    /// Each drawn creature's playing animation row (`CCObject::GetPlayingAnimation` 0x006956B0, the recorded +0x13C at
    /// 0x006956B8) by its object, for a body with a performer and its clips: read out of the app's world before core's
    /// steps run over the whole world ([`CreatureHost::playing`]). Core's steps change no body, so the rows read are those
    /// the steps would have read.
    fn playing(&self) -> std::collections::HashMap<u32, i32> {
        self.bodies
            .iter()
            .filter(|(entity, object, _)| self.objects.entity(object.0) == Some(*entity))
            .map(|(_, object, clips)| (object.0, clips.row()))
            .collect()
    }
}

/// The level's rooms and sight, and the creatures' playing rows, as core's parts ask them.
struct Host<'a> {
    ground: Option<&'a crate::movement::ground::Ground>,
    /// The placeables' scene where the level has no shapes (ground.rs `sight`).
    placeables: Option<&'a crate::movement::ground::Ground>,
    doors: &'a [paragon_core::world::rooms::Door],
    /// The bodies' playing rows ([`Core::playing`]).
    playing: &'a std::collections::HashMap<u32, i32>,
}

impl CreatureHost for Host<'_> {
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
    // The creature's playing animation row (`CCObject::GetPlayingAnimation` 0x006956B0), from its body.
    fn playing(&self, id: u32) -> Option<i32> {
        self.playing.get(&id).copied()
    }
}

/// The doors registered in the hero's area, each as it stands, which the room walk of perception's sight passes through
/// (core's `World::area_doors`).
fn doors(world: &World) -> Vec<paragon_core::world::rooms::Door> {
    let rules = rules::rules(world);
    let Some(hero_area) = rules.get(rules.hero()).map(|h| h.area) else {
        return Vec::new();
    };
    let Some(install) = world.get_resource::<crate::world::level::Install>() else {
        return Vec::new();
    };
    let data = crate::scripting::install_data::InstallData::new(&install.0, None);
    rules.area_doors(hero_area, &data)
}

/// Core's steps of the frame up to its next host part ([`FrameRun::next`]), over the game with the install's scripts
/// and the level's rooms and sight; what they ran logged and traced, and a death they finished traced as the queued
/// events are.
fn next(world: &mut World, core: &mut SystemState<Core>, run: &mut FrameRun) -> Option<HostPart> {
    let playing = core.get_mut(world).expect("the world pass's resources").playing();
    let doors = doors(world);
    let dying: Vec<u32> = rules::rules(world).dying.iter().map(|d| d.creature).collect();
    // The level's scenes, shared (`Arc`), held for the call.
    let ground = world.get_resource::<crate::movement::ground::Ground>().cloned();
    let placeables = world
        .get_resource::<crate::movement::ground::PlaceablesOnly>()
        .map(|p| p.0.clone());
    let host = Host {
        ground: ground.as_ref(),
        placeables: placeables.as_ref(),
        doors: &doors,
        playing: &playing,
    };
    let mut done = Dispatched::default();
    let part = rules::with_game(world, |f| run.next(f, &host, &mut done)).flatten();
    // A death the update finished is DEATH (4) delivered by the host, not through the queue: traced as the queued ones are.
    let rules = rules::rules(world);
    let now = rules.now;
    let finished: Vec<(u32, String)> = dying
        .into_iter()
        .filter(|&id| !rules.dying.iter().any(|d| d.creature == id))
        .map(|id| (id, rules.get(id).map(|o| o.script.clone()).unwrap_or_default()))
        .collect();
    let Some(mut trace) = world.get_resource_mut::<ScriptTrace>() else {
        return part;
    };
    for (id, script) in finished {
        trace.push(format!("{now:.2} s: event 4 to {id}: {script}"));
    }
    for line in done.log {
        info!("script: {line}");
    }
    trace_ran(&mut trace, now, done.ran);
    part
}

/// CREATURE_SPAWN_DEAD for the creatures placed since the last frame (Functions::spawn_dead), read after their instance and
/// before their SPAWN is delivered.
fn spawn_dead(world: &mut World) {
    for object in std::mem::take(&mut rules::rules_mut(world).spawn_dead_pending) {
        rules::with_game(world, |f| {
            paragon_core::game::effects::death::spawn_dead(&mut f.game, object)
        });
    }
}

/// A host part run as its schedule: a creature's with [`PassCreature`] made the creature whose turn it is, its entity the
/// one the index has for it now.
fn host_part(world: &mut World, part: HostPart) {
    let turn = match part {
        HostPart::Switched => return world.run_schedule(FrameSwitched),
        HostPart::Client => return world.run_schedule(ClientPass),
        HostPart::Projectiles => return world.run_schedule(ClientProjectiles),
        HostPart::Twitch(turn) | HostPart::Statue(turn) | HostPart::Step(turn) => turn,
    };
    let entity = world
        .get_resource::<super::objects::ObjectEntities>()
        .and_then(|index| index.get(turn.id));
    world.insert_resource(PassCreature {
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

/// The world's frame, walked: the head (the clock, the switch, the gate), then core's steps and the app's parts in core's
/// order until the frame is over (the module's head).
pub(crate) fn world_frame(world: &mut World, head: &mut SystemState<Head>, core: &mut SystemState<Core>) {
    if !world.contains_resource::<crate::world::level::Install>() || !rules::has_rules(world) {
        return;
    }
    let mut run = head.get_mut(world).expect("the frame head's resources").begin();
    head.apply(world);
    // PARAGON_SLICE_PROFILE: each pass logged, per level and per creature, as measured against the budgets.
    static SLICE_PROFILE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *SLICE_PROFILE.get_or_init(|| std::env::var_os("PARAGON_SLICE_PROFILE").is_some()) {
        rules::rules_mut(world).slice.set_profiling(true);
    }
    spawn_dead(world);
    world.init_resource::<PassCreature>();
    loop {
        let Some(part) = next(world, core, &mut run) else {
            break;
        };
        if let (HostPart::Switched, Some(switch)) = (&part, run.switched()) {
            crate::modes::publish_switch(world, switch);
        }
        host_part(world, part);
    }
    let elapsed = core
        .get_mut(world)
        .expect("the world pass's resources")
        .time
        .elapsed_secs();
    if let Some(report) = rules::rules(world).slice.report() {
        log_slice(report, elapsed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A mark a host part's system leaves on the creature whose turn it is.
    #[derive(Component)]
    struct Marked;

    /// Fixture: the id of the creature whose turn it is.
    const ID: u32 = 7;

    /// When a creature's host part queues a change to the app's world (a command step's root motion, its controller let
    /// go), the change shall be made before the part hands back to core's walk of the frame, so that core's next step and
    /// every later part of the frame see it.
    #[test]
    fn a_host_parts_commands_are_applied_before_the_next_core_step() {
        let mut app = App::new();
        app.init_resource::<super::super::objects::ObjectEntities>();
        app.add_schedule(schedule(CreatureStep));
        app.add_systems(CreatureStep, |mut commands: Commands, pass: Res<PassCreature>| {
            if let Some(entity) = pass.entity {
                commands.entity(entity).insert(Marked);
            }
        });
        let creature = app.world_mut().spawn(ScriptObject(ID)).id();
        let turn = paragon_core::frame::Turn {
            id: ID,
            ..Default::default()
        };
        host_part(app.world_mut(), HostPart::Step(turn));
        assert!(
            app.world().get::<Marked>(creature).is_some(),
            "the part's change made before it returned"
        );
    }
}
