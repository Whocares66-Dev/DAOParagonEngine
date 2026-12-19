//! Apply movement requests and tick the client movement controllers.

use super::step::UndrawnBody;
use crate::scripting::ScriptTrace;
use crate::scripting::objects::Draws;
use crate::scripting::performer::Performer;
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
/// dropped where it stands, no stop asked (`Walker::clear_path`). Drains the message buffer so both the pre-step run
/// inside `CreatureStep` and the post-`world_frame` run consume each record exactly once, preventing an earlier clear
/// from clobbering a walk started later in the same frame.
pub(in crate::scripting) fn clear_paths(
    cleared: Option<ResMut<Messages<PathCleared>>>,
    mut creatures: Query<(&Draws, &mut crate::world::level::Walker)>,
    mut undrawn: Query<(&ObjectId, &mut UndrawnBody)>,
    ids: Query<&ObjectId>,
    mut asked: Local<Vec<u32>>,
) {
    let Some(mut cleared) = cleared else {
        return;
    };
    asked.clear();
    asked.extend(cleared.drain().map(|c| c.creature));
    if asked.is_empty() {
        return;
    }
    for (draws, mut walker) in &mut creatures {
        if draws.id_in(&ids).is_some_and(|id| asked.contains(&id)) {
            walker.clear_path();
        }
    }
    for (&ObjectId(id), mut body) in &mut undrawn {
        if asked.contains(&id) {
            body.controller.clear_path();
        }
    }
}

/// The movement controllers the rules stopped hard (told [`HardStopped`]: `MovementController::HardStop` 0x00A63AF0,
/// which `GameModeLoading::PlaceParty` 0x006C73C0 runs on each creature of the party pool at 0x006C74C9): idle at once,
/// no stop clip (`performer::hard_stop`). Drains the message buffer so pre-step and post-`world_frame` runs consume
/// each stop exactly once.
pub(in crate::scripting) fn hard_stops(
    mut commands: Commands,
    stopped: Option<ResMut<Messages<HardStopped>>>,
    mut creatures: Query<(Entity, &Draws, &mut crate::world::level::Walker), With<Performer>>,
    mut undrawn: Query<(&ObjectId, &mut UndrawnBody)>,
    ids: Query<&ObjectId>,
    mut asked: Local<Vec<u32>>,
) {
    let Some(mut stopped) = stopped else {
        return;
    };
    asked.clear();
    asked.extend(stopped.drain().map(|s| s.creature));
    if asked.is_empty() {
        return;
    }
    for (entity, draws, mut walker) in &mut creatures {
        if draws.id_in(&ids).is_some_and(|id| asked.contains(&id)) {
            crate::scripting::performer::stops::hard_stop(&mut commands, entity, &mut walker);
        }
    }
    for (&ObjectId(id), mut body) in &mut undrawn {
        if asked.contains(&id) {
            body.controller.hard_stop();
        }
    }
}

/// The movement paths the rules set up (told [`MovementPathSetUp`]: `CCCreature::SetupMovementPath` 0x006A2A40, from
/// `CCCreature::SetLocation` 0x006B6BC0): the walker takes the model level read then (0x006A2AB5), the last told where
/// a creature was set up more than once. Drains the message buffer so `RequestPath` inside `CreatureStep` sees the
/// updated level on the same frame.
pub(in crate::scripting) fn setup_movement_paths(
    set_up: Option<ResMut<Messages<MovementPathSetUp>>>,
    mut creatures: Query<(&Draws, &mut crate::world::level::Walker)>,
    mut undrawn: Query<(&ObjectId, &mut UndrawnBody)>,
    ids: Query<&ObjectId>,
    mut asked: Local<Vec<MovementPathSetUp>>,
) {
    let Some(mut set_up) = set_up else {
        return;
    };
    asked.clear();
    asked.extend(set_up.drain());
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
    for (&ObjectId(object), mut body) in &mut undrawn {
        if let Some(last) = asked.iter().rev().find(|s| s.creature == object) {
            body.controller.model_lod = last.model_level;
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
        mut trace_lines,
    }) = frame
    else {
        return;
    };
    let now = clock.now as f32;
    let held = !mode.runs_world() || clock.world_clocks_stopped();
    for (draws, mut performer, mut walker, gate) in &mut creatures {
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
        // counting; only stopped world clocks (the app's byte +0x100, the test at 0x0064A2FC, set by the pause and by a
        // cut's hold alike) or a mode that does not run the world stops it.
        let tick_dt = (!held)
            .then(|| crate::creature::update_gate::UpdateGate::dt(gate, time.delta_secs()))
            .flatten();
        if let Some(dt) = tick_dt
            && performer
                .carrying
                .movement_tick(&mut walker.controller, paragon_core::ai::movement::controller_ms(dt))
        {
            trace_lines.push_with(|| format!("{now:.2} s: object {object} waits for a creature in its way"));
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
            &'static Draws,
            &'static mut Performer,
            &'static mut crate::world::level::Walker,
            Option<&'static crate::creature::update_gate::UpdateGate>,
        ),
    >,
    objects: Query<'w, 's, (&'static Object, Option<&'static CreatureProperties>)>,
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

#[cfg(test)]
mod tests {
    use super::carry_out_frame;
    use crate::creature::clipset::ClipSet;
    use crate::scripting::ScriptTrace;
    use crate::scripting::performer::Performer;
    use bevy::platform::collections::HashMap;
    use bevy::prelude::*;
    use paragon_core::ai::in_way::Blocked;
    use paragon_core::gui::GameMode;
    use paragon_core::world::state::object::ObjectType;
    use paragon_core::world::state::timer::WorldClock;

    /// Fixture: a wait's milliseconds, more than the test's frames count down.
    const WAIT_MS: i32 = 1_000;

    /// The movement tick is the head of `CCCreature::UpdateMovement` (0x006BB890, slot 0x160 of `ClientAIMaster::Update`
    /// 0x0064A2D0), which the stopped byte (app +0x100, the test at 0x0064A2FC) holds: a wait for a creature in the way
    /// stands while the pause stops the clocks, and counts down once a cut's leave has let them go
    /// (`GameModeCutscene::Leave` 0x00692450 at 0x006925F5) with the pause flag still set.
    #[test]
    fn the_movement_tick_counts_by_the_stopped_byte_and_not_by_the_pause_flag() {
        let mut made = paragon_core::world::World::default();
        made.game_mode_controller_mut().set_mode_for_test(GameMode::Explore);
        let creature = made.add(
            ObjectType::Creature,
            "walker",
            "",
            made.module(),
            paragon_core::math::Vec3::ZERO,
        );
        assert!(made.set_paused(true, false));

        let mut app = App::new();
        app.init_resource::<Time>().init_resource::<ScriptTrace>();
        crate::scripting::rules::rules_into(app.world_mut(), made);
        let mut performer = Performer::new(AnimationNodeIndex::new(1), HashMap::default());
        performer.carrying.blocked = Blocked::Waiting(WAIT_MS);
        let drawing = crate::scripting::objects::spawn_drawing(
            app.world_mut(),
            creature,
            (
                performer,
                crate::world::level::Walker::default(),
                AnimationPlayer::default(),
                ClipSet::new(),
            ),
        );
        app.add_systems(Update, carry_out_frame);
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_millis(16));
        let wait = |app: &App| app.world().get::<Performer>(drawing).unwrap().carrying.blocked;

        app.update();
        assert_eq!(
            wait(&app),
            Blocked::Waiting(WAIT_MS),
            "paused: the stopped clocks hold the wait"
        );

        // A cut entered and left under the pause: its leave starts the clocks, the pause flag standing.
        let mut clock = app.world_mut().resource_mut::<WorldClock>();
        clock.set_held(true);
        clock.set_held(false);
        assert!(clock.paused() && !clock.world_clocks_stopped());
        app.update();
        assert!(
            matches!(wait(&app), Blocked::Waiting(left) if left < WAIT_MS),
            "the clocks run under the pause flag: the wait counts down, {:?}",
            wait(&app)
        );
    }
}
