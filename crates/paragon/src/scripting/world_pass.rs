//! The creatures' updates of a frame, each creature's whole before the next's (`World_Update` 0x0064B010, #435): one
//! exclusive system in the world pass's place, after the frame's head (`run_scripts`: the drain, the client pass's parts).
//!
//! For each creature the time slice takes ([`paragon_core::ai::ai_slice::next_creature`], the budget measured between the
//! creatures, so it includes the host's parts), in vanilla's order (`CCCreature::Update` 0x006BE4B0), as its turn
//! ([`paragon_core::world_update::Turn`], decided once at the head) says: nothing at all where the update returns at its head,
//! else:
//! 1. the core's part up to the statue block's rings ([`paragon_core::world_update::ambient_part`], then
//!    [`paragon_core::world_update::statue_block`]: the effects and the death, the pending effect, a hidden corpse's decay, perception, the party byte, the threat table, the
//!    roam check, `ClearTargetIfGone`, regeneration, the rings);
//! 2. [`CreatureTwitch`] after the ambient branch where the update's ambient flag is set; in the statue block,
//!    [`CreatureStatue`], its host part (the approach timer, and the party's update for the controlled creature,
//!    movement/follow.rs), then [`CreatureTwitch`] there where the flag is clear;
//! 3. the heartbeat and the head of the commands' step ([`paragon_core::world_update::after_statue_block`]), whose
//!    COMMAND_COMPLETE runs at once;
//! 4. [`CreatureStep`], the host's command step: the combat trees a state change asks for, the place a script set, the
//!    abilities, the cast filed, the clips a PlayAnimation needs, the command carried out, and a 32 begun.
//!
//! A placeable, a trigger or an area of effect of level 0 runs its own update in its turn
//! ([`paragon_core::world_update::object_update`]), with no host part.
//!
//! The systems of the two schedules act on [`PassCreature`], the creature whose turn it is. What is not a creature's update
//! stays where it was: the client pass (the walker, the root motion, the tilt, the blocked tick, cooldowns, shown corpses),
//! the projectiles, and the host side of what the world asked (the clips' plays, the deaths' clips, the places mirrored).

use super::{ScriptCache, ScriptObject, ScriptTrace, ScriptWorld, log_slice, trace_ran, with_functions};
use crate::scripting::performer::Performer;
use crate::vector::{ToCore, ToGlam};
use bevy::ecs::schedule::ScheduleLabel;
use bevy::ecs::system::{SystemParam, SystemState};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::frame::CreatureHost;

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

/// What the core's parts of a turn need of the app.
#[derive(SystemParam)]
pub(crate) struct Core<'w, 's> {
    time: Res<'w, Time>,
    world: ResMut<'w, ScriptWorld>,
    install: Res<'w, crate::world::level::Install>,
    cache: ResMut<'w, ScriptCache>,
    trace: ResMut<'w, ScriptTrace>,
    talks: Option<Res<'w, crate::conversation::dialogue::talks::Talks>>,
    ground: Option<Res<'w, crate::movement::ground::Ground>>,
    placeables: Option<Res<'w, crate::movement::ground::PlaceablesOnly>>,
    grid: Option<Res<'w, crate::movement::walk::Grid>>,
    bodies: Query<
        'w,
        's,
        (
            Entity,
            &'static ScriptObject,
            Option<&'static mut Performer>,
            Option<&'static crate::creature::clipset::ClipSet>,
        ),
    >,
    door_kinds: Local<'s, HashMap<(i32, i32), Option<bool>>>,
}

/// The level's rooms, sight and walk grid, and the creature's playing row, as the core's parts ask them.
struct Host<'a> {
    ground: Option<&'a crate::movement::ground::Ground>,
    /// The placeables' scene where the level has no shapes (ground.rs `sight`).
    placeables: Option<&'a crate::movement::ground::Ground>,
    doors: &'a [paragon_core::world::rooms::Door],
    grid: Option<&'a crate::movement::walk::Grid>,
    playing: Option<i32>,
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
    // The walls of a melee ring as `CCCreature::RefreshMeleeRing` (0x006AC510) asks the walk grid for them: the whole ring
    // clear (0x00A46FC0 with the ring's radius and flags 0 and 0) and a place's wedge clear (0x00A471E0); neither is clear
    // where the area has no walk grid (0x00A46FE0, 0x00A4720E: no entry in the area's grid map), so every open place is
    // near-only there.
    fn ring_clear(&self, centre: paragon_core::math::Vec2, radius: f32) -> bool {
        self.grid
            .is_some_and(|g| g.0.is_free_with(centre.glam().core(), radius, false, false))
    }
    fn wedge_clear(&self, wedge: [paragon_core::math::Vec2; 3]) -> bool {
        self.grid.is_some_and(|g| g.0.triangle_clear(wedge))
    }
    // `GetCellHeight` (0x00A473A0): the cell the point is in (`RowOfPoint`, `ColumnOfPoint`) and its height (`CellHeight`);
    // 0 where the area has no walk grid (0x00A473EA).
    fn cell_height(&self, at: paragon_core::math::Vec2) -> f32 {
        self.grid.map_or(0.0, |g| g.0.cell_height(at.glam().core()))
    }
    fn playing(&self, _id: u32) -> Option<i32> {
        self.playing
    }
}

impl Core<'_, '_> {
    /// The doors registered in the hero's area, which the room walk of perception's sight passes through.
    fn doors(&mut self) -> Vec<paragon_core::world::rooms::Door> {
        let world = &self.world.0;
        let hero_area = world.get(world.hero()).map(|h| h.area);
        world
            .ids()
            .into_iter()
            .filter_map(|id| world.get(id))
            .filter(|o| {
                o.kind == paragon_core::world::state::object::ObjectType::Placeable && Some(o.area) == hero_area
            })
            .filter_map(|o| crate::world::rooms::door_of(o, &self.install.0, &mut self.door_kinds))
            .collect()
    }

    /// The creature's playing animation row (`CCObject::GetPlayingAnimation` 0x006956B0), from its first body.
    fn playing(&mut self, entities: &[Entity]) -> Option<i32> {
        let (_, _, performer, clips) = self.bodies.get_mut(*entities.first()?).ok()?;
        performer.and(Some(clips?.row())) // the recorded +0x13C, 0x006956B8
    }

    /// A part of a creature's turn run with the world's functions, its scripts traced.
    fn turn(
        &mut self,
        part: impl FnOnce(
            &mut paragon_core::scripting::commands::Functions<'_>,
            &mut paragon_core::scripting::events::Dispatched,
        ),
    ) {
        let mut done = paragon_core::scripting::events::Dispatched::default();
        with_functions(
            &mut self.world,
            &self.install.0,
            &mut self.cache,
            self.talks.as_deref(),
            |f| part(f, &mut done),
        );
        for line in done.log {
            info!("script: {line}");
        }
        let now = self.world.0.now;
        trace_ran(&mut self.trace, now, done.ran);
    }
}

/// One creature's update, whole (`CCCreature::Update` 0x006BE4B0): the core's parts and the host's schedules in the
/// function's order. `owed` is an update called out of the pass's order
/// ([`paragon_core::world_update::update_out_of_turn`]), whose head was passed at the call; with none it is the pass's turn.
fn creature_update(
    world: &mut World,
    core: &mut SystemState<Core>,
    frame: &paragon_core::frame::Frame,
    doors: &[paragon_core::world::rooms::Door],
    entities: &std::sync::Arc<HashMap<u32, Vec<Entity>>>,
    id: u32,
    owed: Option<&paragon_core::frame::Owed>,
) {
    // V8b: the turn decided at the update's head, the ambient branch, then the twitch's first place. With no turn the
    // update returns at its head (0x006BE4D9-0x006BE51C): none of it runs, the host's parts and the step included.
    let mut turn = None;
    core.get_mut(world)
        .expect("the world pass's resources")
        .turn(|f, done| {
            turn = match owed {
                Some(owed) => paragon_core::frame::owed_part(f, frame, owed, done),
                None => paragon_core::frame::ambient_part(f, frame, id, done), // CALL 0x0064B169
            }
        });
    core.apply(world);
    let Some(turn) = turn else {
        return;
    };
    let bodies = entities.get(&id).cloned().unwrap_or_default();
    let mut c = core.get_mut(world).expect("the world pass's resources");
    let playing = c.playing(&bodies);
    let dying = c.world.0.dying.iter().any(|d| d.creature == id);
    world.insert_resource(PassCreature {
        id,
        entities: bodies,
        turn,
        bodies: entities.clone(),
    });
    let twitch_first = turn.twitch_in_ambient(); // CALL 0x006BE6D2
    if twitch_first {
        run_timed(world, id, "twitch", CreatureTwitch);
    }
    // V8c to V8f: the effects, the decay, perception and the statue block to its rings.
    {
        let mut c = core.get_mut(world).expect("the world pass's resources");
        let Core {
            world: sw,
            install,
            cache,
            talks,
            ground,
            placeables,
            grid,
            ..
        } = &mut c;
        let host = Host {
            ground: ground.as_deref(),
            placeables: placeables.as_deref().map(|p| &p.0),
            doors,
            grid: grid.as_deref(),
            playing,
        };
        with_functions(sw, &install.0, cache, talks.as_deref(), |f| match owed {
            Some(owed) => paragon_core::frame::owed_statue_block(f, frame, owed, turn, &host),
            None => paragon_core::frame::statue_block(f, frame, turn, &host),
        });
        // The deaths the turn finished are DEATH (4) delivered by the host, not through the queue: traced as the queued
        // ones are.
        if dying && !c.world.0.dying.iter().any(|d| d.creature == id) {
            let script = c.world.0.get(id).map(|o| o.script.clone()).unwrap_or_default();
            let now = c.world.0.now;
            c.trace.push(format!("{now:.2} s: event 4 to {id}: {script}"));
        }
    }
    core.apply(world);
    // The statue block's host part (the approach timer, the party's update), then the twitch's second place.
    if turn.statue_block {
        run_timed(world, id, "statue", CreatureStatue);
    }
    let twitch_second = turn.twitch_in_statue_block(); // CALL 0x006BE884
    if twitch_second {
        run_timed(world, id, "twitch", CreatureTwitch);
    }
    core.get_mut(world)
        .expect("the world pass's resources")
        .turn(|f, done| paragon_core::frame::after_statue_block(f, frame, id, done));
    core.apply(world);
    run_timed(world, id, "step", CreatureStep);
}

/// The world pass's creatures, each updated whole in turn (the module's head).
pub(crate) fn update_creatures(world: &mut World, core: &mut SystemState<Core>) {
    if !world.contains_resource::<crate::world::level::Install>() || !world.contains_resource::<ScriptWorld>() {
        return;
    }
    let (frame, doors) = {
        let mut c = core.get_mut(world).expect("the world pass's resources");
        // PARAGON_SLICE_PROFILE: each pass logged, per level and per creature, as measured against the budgets.
        static SLICE_PROFILE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if *SLICE_PROFILE.get_or_init(|| std::env::var_os("PARAGON_SLICE_PROFILE").is_some()) {
            c.world.0.slice.set_profiling(true);
        }
        let doors = c.doors();
        let ms = c.time.delta_secs() * paragon_core::ai::ai_slice::MS_PER_SECOND;
        let mode = c.world.0.game_mode_controller.mode();
        let host = Host {
            ground: c.ground.as_deref(),
            placeables: c.placeables.as_deref().map(|p| &p.0),
            doors: &doors,
            grid: c.grid.as_deref(),
            playing: None,
        };
        // Perception stops for all while a conversation plays (dialogue mode, 4); the creature trees are rebuilt in every
        // mode (World_Update's, 0x0064B05F).
        let frame = paragon_core::frame::begin(
            &mut c.world.0,
            ms,
            mode == paragon_core::gui::GameMode::Loading,
            mode != paragon_core::gui::GameMode::Dialog,
            &host,
        );
        (frame, doors)
    };
    let Some(frame) = frame else {
        core.apply(world);
        return;
    };
    let mut entities: HashMap<u32, Vec<Entity>> = HashMap::new();
    for (entity, object, ..) in core.get_mut(world).expect("the world pass's resources").bodies.iter() {
        entities.entry(object.0).or_default().push(entity);
    }
    let entities = std::sync::Arc::new(entities);
    world.init_resource::<PassCreature>();
    // The updates called out of the pass's order since the last pass (a release's, `SendAmbientContinue` 0x007F26F0 at
    // 0x007F27B3), each whole with the time its timer read at the call, before the levels' walk.
    let owed = paragon_core::frame::take_owed(&mut core.get_mut(world).expect("the world pass's resources").world.0);
    for owed in owed {
        creature_update(world, core, &frame, &doors, &entities, owed.id, Some(&owed));
        paragon_core::frame::end_owed(
            &mut core.get_mut(world).expect("the world pass's resources").world.0,
            &owed,
        );
        core.apply(world);
    }
    loop {
        let mut c = core.get_mut(world).expect("the world pass's resources");
        let Some(id) = paragon_core::ai::ai_slice::next_creature(&mut c.world.0) else {
            break;
        };
        // A placeable, a trigger, an area of effect or an item a script gave a level: its own update, with no host part.
        if c.world
            .0
            .get(id)
            .is_some_and(|o| o.kind != paragon_core::world::state::object::ObjectType::Creature)
        {
            c.turn(|f, done| paragon_core::frame::object_update(f, &frame, id, done));
            core.apply(world);
            continue;
        }
        creature_update(world, core, &frame, &doors, &entities, id, None);
    }
    // The module's area list steps one area (`CCModule::UpdateAreaList` calls `CSAreaList::UpdateStep` at 0x005FE20D, after the
    // levels' walk).
    core.get_mut(world)
        .expect("the world pass's resources")
        .turn(|f, _| _ = paragon_core::frame::update_step(f)); // CALL 0x005FE20D
    core.apply(world);
    let c = core.get_mut(world).expect("the world pass's resources");
    if let Some(report) = c.world.0.slice.report() {
        log_slice(report, c.time.elapsed_secs());
    }
    core.apply(world);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vector::ToCore;

    /// Where the area has no walk grid, `CircleClear` and `TriangleClear` are not clear (0x00A46FE0 and 0x00A46FEA, no entry or
    /// no grid in the area's grid map; 0x00A4720E and 0x00A47218), so a melee ring there has every open place near-only.
    #[test]
    fn no_walk_grid_is_not_clear() {
        let host = Host {
            ground: None,
            placeables: None,
            doors: &[],
            grid: None,
            playing: None,
        };
        assert!(!host.ring_clear(Vec2::new(0.0, 0.0).core(), 1.0));
        assert!(!host.wedge_clear([
            Vec2::new(0.0, 0.0).core(),
            Vec2::new(0.0, 1.0).core(),
            Vec2::new(1.0, 0.0).core()
        ]));
    }
}
