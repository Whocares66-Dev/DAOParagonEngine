use super::MovementController;
use crate::ai::movement::Motion;
use crate::ai::movement::anim_controller::Mode;
use crate::ai::movement::motion::Lean;
use crate::ai::movement::transition::Held;
use crate::ai::movement::transition::Kind;
use crate::math::Vec2;

/// Fixture: the row of a held transition clip.
const ROW: i32 = 3;

/// A controller in the state the anim controller's mode `kind` holds (mode 4 a start and 8 a stop with the
/// controller moving or stopping, 0x10 a turn while it turns), that clip held, and its lean off its rest.
fn holding(kind: Option<Kind>) -> MovementController {
    let motion = match kind {
        None | Some(Kind::Start) => Motion::Moving,
        Some(Kind::Stop) => Motion::Stopping,
        Some(Kind::Turn) => Motion::Turning,
    };
    let mut c = MovementController {
        motion,
        ..Default::default()
    };
    c.anim.set_mode(match kind {
        Some(kind) => Mode::Transition(Held {
            kind,
            row: ROW,
            node: (),
        }),
        None => Mode::Motion,
    });
    c.anim.lean.update(100, Vec2::X);
    c.anim.lean.update(100, Vec2::Y);
    assert_ne!(c.anim.lean, Lean::default());
    c
}

/// The modes the idle is entered from (motion 2 with nothing held, start 4, stop 8, turn 0x10).
const LEFT_MODES: [Option<Kind>; 4] = [None, Some(Kind::Start), Some(Kind::Stop), Some(Kind::Turn)];

/// 0x00A6B6CF, 0x00A6B6E6: from the modes 2, 4, 8 and 0x10 (the byte table at 0x00A6B700) `EnterIdle` (0x00A6ABF0)
/// runs (`HardStop`'s `SetMode(1, 0)` at 0x00A6BE1D among its callers), whose call at 0x00A6AC1D resets the lean
/// controller (`LeanController::Reset` 0x00A6E200).
#[test]
fn on_enter_idle_mode_0x00a6b6c0_from_each_moving_mode_resets_the_lean() {
    for kind in LEFT_MODES {
        let mut c = holding(kind);
        c.hard_stop();
        assert_eq!(c.anim.lean, Lean::default(), "{kind:?}");
    }
}
