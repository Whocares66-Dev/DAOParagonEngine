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
