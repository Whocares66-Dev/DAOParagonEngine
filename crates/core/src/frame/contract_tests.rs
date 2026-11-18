//! The frame's requirements, each the order of a step against the host's parts, read over one walk of the frame
//! ([`walk_frame`]): what the host saw of the game at each part it was handed.

use super::*;
use crate::game_modes::game_mode_controller::NoHost;
use crate::gui::GameMode;
use crate::math::Vec3;
use crate::world::state::object::ObjectType;

/// Fixture: the host's clock at the frame, seconds since the start.
const ELAPSED: f64 = 1.0;
/// Fixture: the frame's seconds.
const SECONDS: f32 = 0.05;

/// One frame walked with no scripts, `at` told the game as it stands at each host part.
fn walk(w: &mut World, at: &mut dyn FnMut(&World, HostPart)) -> Dispatched {
    let mut f = crate::scripting::delivery::functions(w);
    walk_frame(&mut f, &mut NoHost, ELAPSED, SECONDS, &OpenHost, &mut |f, part| {
        at(f.game.world, part)
    })
}

/// When a frame begins, the game shall in this order advance the world clock, switch the mode, run the switch's host
/// part, then the client pass's host part, both under the mode entered and the frame's clock.
/// [FrameUpdate 0x005D7560: WorldTimer::Advance 0x00A35A10 before GameModeController::Update 0x00641F90; SwitchMode
/// at 0x00641F9A before ClientAIMaster::Update at 0x00641FC0]
#[test]
fn the_host_parts_run_under_the_mode_the_switch_entered_and_the_frames_clock() {
    let mut w = World::default();
    w.set_game_mode(GameMode::PartyPicker, false);
    let mut seen = Vec::new();
    walk(&mut w, &mut |w, part| {
        seen.push((part, w.game_mode_controller.mode(), w.now))
    });
    assert_eq!(
        seen[..2],
        [
            (HostPart::Switched, GameMode::PartyPicker, ELAPSED),
            (HostPart::Client, GameMode::PartyPicker, ELAPSED)
        ],
        "{seen:?}"
    );
}

/// An active creature of `level` in the hero's area.
fn creature(w: &mut World, level: i32) -> u32 {
    let area = w.get(w.hero()).expect("the hero").area;
    let id = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
    w.get_mut(id).expect("made").active = true;
    crate::ai::ai_level::store_ai_level(w, id, level);
    id
}

/// An event due now, queued for `to`.
fn queue_due(w: &mut World, to: u32) {
    let mut event = crate::scripting::events::EventData::new(crate::scripting::event_types::heartbeat2::KIND);
    event.target = to;
    let at = w.now;
    w.queue_delayed(crate::scripting::events::Queued {
        at,
        event,
        script: None,
    });
}

/// When a frame runs the world, the game shall run the client pass's host part and then the projectiles before the
/// drain, and the drain before the first object's update: an event due at the frame's head is still queued at both
/// host parts of the client pass and delivered by the creature's update. [GameModeController::Update 0x00641F90:
/// ClientAIMaster::Update 0x0064A2D0 at 0x00641FC0, its walk's slot +0x160 at 0x0064A463 and CProjectileManager::Update
/// 0x00679D20 last (0x0064A4D2..0x0064A4F2), then World_Update 0x0064B010 at 0x00641FD1, its drain at 0x0064B047 before
/// the levels' walk at 0x0064B064]
#[test]
fn the_client_pass_and_the_projectiles_run_before_the_drain() {
    let mut w = World::default();
    let c = creature(&mut w, 0);
    queue_due(&mut w, c);
    let mut seen = Vec::new();
    walk(&mut w, &mut |w, part| match part {
        HostPart::Client | HostPart::Projectiles => seen.push((part, w.queue_len())),
        HostPart::Step(turn) if turn.id == c => seen.push((part, w.queue_len())),
        _ => {}
    });
    let kinds: Vec<(&str, usize)> = seen
        .iter()
        .map(|(part, queued)| {
            let name = match part {
                HostPart::Client => "client",
                HostPart::Projectiles => "projectiles",
                _ => "step",
            };
            (name, *queued)
        })
        .collect();
    assert_eq!(kinds, [("client", 1), ("projectiles", 1), ("step", 0)]);
}
