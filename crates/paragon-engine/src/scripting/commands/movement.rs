//! Apply movement requests and tick the client movement controllers.

use crate::creature::clipset::{ClipSet, PAUSE_ROW};
use crate::scripting::ScriptTrace;
use crate::scripting::objects::Draws;
use crate::scripting::performer::{BLEND, Performer};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::game::carry_out;
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::world::properties::{is_dead_creature, set::CreatureProperties};
use paragon_core::world::resources::ReleasedWalkers;
use paragon_core::world::state::movement_controller::{HardStopped, MovementPathSetUp, PathCleared};
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object_table::ObjectId;
use paragon_core::world::state::timer::WorldClock;

/// The movement paths the rules cleared (told [`PathCleared`]: `MovementPath::Clear` 0x00A62F30, which
/// `CCCreature::RemoveFromArea` 0x006B6E60 runs on a creature's `Movement` at 0x006B6E93): the walker's path and search
/// dropped where it stands, no stop asked (`Walker::clear_path`). A creature with no walker here (not drawn) has no
/// path to clear.
pub(in crate::scripting) fn clear_paths(
    mut cleared: MessageReader<PathCleared>,
    mut creatures: Query<(&Draws, &mut crate::world::level::Walker)>,
    ids: Query<&ObjectId>,
    mut asked: Local<Vec<u32>>,
) {
    asked.clear();
    asked.extend(cleared.read().map(|c| c.creature));
    if asked.is_empty() {
        return;
    }
    for (draws, mut walker) in &mut creatures {
        if draws.id_in(&ids).is_some_and(|id| asked.contains(&id)) {
            walker.clear_path();
        }
    }
}

/// The movement controllers the rules stopped hard (told [`HardStopped`]: `MovementController::HardStop` 0x00A63AF0,
/// which `GameModeLoading::PlaceParty` 0x006C73C0 runs on each creature of the party pool at 0x006C74C9): idle at once,
/// no stop clip (`performer::hard_stop`). A creature with no walker here (not drawn) has no controller to stop.
pub(in crate::scripting) fn hard_stops(
    mut commands: Commands,
    mut stopped: MessageReader<HardStopped>,
    mut creatures: Query<(Entity, &Draws, &mut crate::world::level::Walker), With<Performer>>,
    ids: Query<&ObjectId>,
    mut asked: Local<Vec<u32>>,
) {
    asked.clear();
    asked.extend(stopped.read().map(|s| s.creature));
    if asked.is_empty() {
        return;
    }
    for (entity, draws, mut walker) in &mut creatures {
        if draws.id_in(&ids).is_some_and(|id| asked.contains(&id)) {
            crate::scripting::performer::stops::hard_stop(&mut commands, entity, &mut walker);
        }
    }
}

/// The movement paths the rules set up (told [`MovementPathSetUp`]: `CCCreature::SetupMovementPath` 0x006A2A40, from
/// `CCCreature::SetLocation` 0x006B6BC0): the walker takes the model level read then (0x006A2AB5), the last told where
/// a creature was set up more than once. A creature with no walker here has no movement controller to set up
/// (`Movement` null, 0x006A2A4E).
pub(in crate::scripting) fn setup_movement_paths(
    mut set_up: MessageReader<MovementPathSetUp>,
    mut creatures: Query<(&Draws, &mut crate::world::level::Walker)>,
    ids: Query<&ObjectId>,
    mut asked: Local<Vec<MovementPathSetUp>>,
) {
    asked.clear();
    asked.extend(set_up.read().copied());
    if asked.is_empty() {
        return;
    }
    for (draws, mut walker) in &mut creatures {
        let Ok(&ObjectId(object)) = ids.get(draws.0) else {
            continue;
        };
        if let Some(last) = asked.iter().rev().find(|s| s.creature == object) {
            walker.model_lod = last.model_level;
        }
    }
}

/// The parts of `carry_out` that are not the creature's update, for every creature each frame before the creatures'
/// updates: the living's movement tick, the client pass's (`ClientAIMaster::Update` 0x0064A2D0, slot 0x160's
/// `UpdateMovement` 0x006BB890), which `GameModeController::Update` (0x00641F90) runs before `World_Update`. The tick
/// is the head of `UpdateMovement` (0x006BB8C6-0x006BB909), so it runs before the walk (movement/walk.rs), the
/// controller's update after it (0x006BB9CA): a walk the tick drops is not stepped that frame.
pub(crate) fn carry_out_frame(frame: Option<super::ClientFrame>, mut released: Option<ResMut<ReleasedWalkers>>) {
    let released = released
        .as_mut()
        .filter(|r| !r.0.is_empty())
        .map_or_else(Vec::new, |r| std::mem::take(&mut r.0));
    let Some(ClientFrame {
        time,
        clock,
        mode,
        mut creatures,
        objects,
        mut rows,
        mut trace_lines,
    }) = frame
    else {
        return;
    };
    let now = clock.now as f32;
    let held = !mode.runs_world() || clock.world_held() || clock.paused();
    for (entity, draws, mut performer, mut player, mut transitions, mut walker, gate) in &mut creatures {
        let Ok((obj, properties)) = objects.get(draws.0) else {
            continue;
        };
        let object = obj.id;
        if released.contains(&object) {
            performer.carrying.blocked.release();
        }
        if is_dead_creature(obj, properties) {
            continue;
        }
        // The creature's movement tick (`CCCreature::UpdateMovement` 0x006BB890, `Carrying::movement_tick`), counted in
        // the update's whole milliseconds (`ftol(dt x 1000)` at 0x006BB8B0, which truncates; the dt is the throttle's,
        // `ThrottleUpdate` 0x006A5200: all the time since the last passing frame). Slot 0x160 is the client update of
        // every listed object, so a conversation's participant (`Frozen`), whom `CCCreature::Update` skips, goes on
        // counting; only a held world, a pause or a mode that does not run the world stops it.
        let tick_dt = (!held)
            .then(|| crate::creature::update_gate::UpdateGate::dt(gate, time.delta_secs()))
            .flatten();
        if let Some(dt) = tick_dt
            && performer
                .carrying
                .movement_tick(&mut walker.controller, paragon_core::ai::movement::controller_ms(dt))
        {
            trace_lines.push_with(|| format!("{now:.2} s: object {object} waits for a creature in its way"));
            let pause = performer.pause;
            if let Some(mut recorded) = rows.of_mut(entity) {
                transitions
                    .play(&mut recorded, &mut player, PAUSE_ROW, pause, BLEND)
                    .repeat();
            }
        }
    }
}

/// What the client pass's movement tick reads and writes of the app ([`carry_out_frame`]).
#[derive(SystemParam)]
pub(crate) struct ClientFrame<'w, 's> {
    time: Res<'w, Time>,
    clock: Res<'w, WorldClock>,
    mode: Res<'w, GameModeController>,
    creatures: Query<
        'w,
        's,
        (
            Entity,
            &'static Draws,
            &'static mut Performer,
            &'static mut AnimationPlayer,
            &'static mut ClipSet,
            &'static mut crate::world::level::Walker,
            Option<&'static crate::creature::update_gate::UpdateGate>,
        ),
    >,
    objects: Query<'w, 's, (&'static Object, Option<&'static CreatureProperties>)>,
    rows: crate::creature::clipset::RowsMut<'w, 's>,
    trace_lines: ResMut<'w, ScriptTrace>,
}
/// PARAGON_MOVE="tag,x,y": the creature of that tag is given CommandMoveToLocation to (x, y) in the
/// game's coordinates once the area is up, for trying moves where no script asks for one: ordered to the rules (core's
/// `HostOrders`), which give it at the next frame's head and say what they did.
pub(in crate::scripting) fn test_move(
    mut orders: ResMut<paragon_core::app::host_orders::HostOrders>,
    time: Res<Time>,
    mut done: Local<bool>,
    settings: Option<Res<crate::settings::Settings>>,
) {
    if *done || time.elapsed_secs() < 3.0 {
        return;
    }
    *done = true;
    let Some(spec) = settings.as_ref().and_then(|s| s.startup.move_order.as_deref()) else {
        return;
    };
    let Some((tag, x, y)) = carry_out::parse_move(spec) else {
        warn!("PARAGON_MOVE wants \"tag,x,y\"");
        return;
    };
    orders.test_move(tag, x, y);
}
