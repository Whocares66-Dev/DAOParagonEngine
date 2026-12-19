//! Clip event delivery and the loop phase carried across transitions.

use super::{Mode, MovementAnimController};
use crate::ai::movement::transition::{RUN_LOOP_ROWS, WALK_LOOP_ROWS, takes_set_transition};
use crate::animation::clip_events::ClipEventKind;
use crate::world::World;

/// `MovementController::OnAnimEvent` (0x00A631F0), reached from `CCCreature::ForwardAnimationEventToMovementController`
/// (0x006A05B0): whether a clip event of the creature reaches its anim controller
/// (`MovementAnimController::OnAnimEvent` 0x00A6BFA0, the JMP at 0x00A631FA). Only while the byte +0x74 is set (`CMP
/// byte ptr [ECX+0x74]` / `JZ` at 0x00A631F2): the one `CCCreature::SetVisible` (0x006AA890) stores at 0x006AA8E2
/// ([`crate::world::objects::scene::controller_drawn`]), as the walk's `SetDesiredFacing` reads it. A creature not
/// drawn, or gone, drops the event: a hidden one from the hide itself, its fade still running. `XOR AL, AL`
/// (0x00A631F0) only makes the zero the byte is compared with: the function returns nothing.
pub fn on_anim_event(world: &World, creature: u32) -> bool {
    crate::world::objects::scene::controller_drawn(world, creature)
}

/// Where the walk and run loops next restart: a clip's event 26 (`MvmtSetOffset`) leaves a frame's phase (`OnAnimEvent`
/// 0x00A6BFA0 case 0x1A: the text's integer over 30, in seconds, replacing any before it), and `StartLeafClips`
/// (0x00A69AD0) restarts the loops at it and forgets it. The run's start clips name where their cycle picks up. The
/// value is in seconds (the tree's `ForwardClipGroup40` 0x00A5F010 starts the loops that far into the clip;
/// `StartLeafClips`' argument is 0 at every site read, so the phase is all there is), and the mode-4 enter (0x00A6B710,
/// [`LeafPhase::clear`]) zeroes it first. Only three vanilla clips carry the event (mh_m.mov_p_l180_rf "34",
/// mov_p_l90_rf "21", mov_p_r90_rf "4"); it does not shift the clip that carries it, only the loops at the next mode-2
/// enter.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LeafPhase(f32);

impl LeafPhase {
    /// Event 26's text (`ForScript_StringToInt`: no number is 0).
    pub fn set_from_text(&mut self, text: &str) {
        let frames = crate::scripting::strings::wcstol(text);
        self.0 = frames as f32 / 30.0;
    }

    /// The mode-4 enter (0x00A6B710) sets the phase to 0.0 before the start clip plays.
    pub fn clear(&mut self) {
        self.0 = 0.0;
    }

    /// `StartLeafClips`: with the loops armed (running) and the `Motion` weight at 0.01 or more they stay as they are
    /// (None); otherwise they restart `arg` plus the phase in, which is cleared.
    pub fn restart(&mut self, armed: bool, motion_weight: f32, arg: f32) -> Option<f32> {
        if armed && motion_weight >= 0.01 {
            return None;
        }
        Some(arg + std::mem::take(&mut self.0))
    }
}

impl<N> MovementAnimController<N> {
    /// Whether the clip held has raised its Done or BlendStart since its mode was entered ([`Self::on_anim_event`]):
    /// its transition is over.
    pub fn ended(&self) -> bool {
        self.ended
    }

    /// `OnEnterStartMode` (0x00A6B710)'s head, whatever mode it is entered from: the loops' phase (+0x64, 0x00A6B719)
    /// and the stop clip named (+0x60, 0x00A6B71F) forgotten, before `EnterStart` (0x00A6AE30) plays the start.
    pub fn enter_start_mode(&mut self) {
        self.stop_row = 0;
        self.leaf_phase.clear();
    }

    /// The phase the loops restart at (`StartLeafClips` 0x00A69AD0 with its argument 0, as every caller passes), taken:
    /// the restart uses it once. Returns `None` when the loops are already armed and `Motion` weight is at least 0.01.
    pub fn restart_loops_phase(&mut self, armed: bool, motion_weight: f32) -> Option<f32> {
        self.leaf_phase.restart(armed, motion_weight, 0.0)
    }

    /// `MovementAnimController::OnAnimEvent` (0x00A6BFA0): a clip event the creature's movement controller hands on
    /// ([`on_anim_event`], `MovementController::OnAnimEvent` 0x00A631F0, the creature drawn), by its kind; any other kind
    /// is not its. `raised_by(row)` answers whether the clip raising it is the row's own (the exe compares the event's
    /// clip name, +0x18, with `GetAnimName` 0x005CB720 of a row, and finds the raising row by `GetAnimId` 0x005CB780 of
    /// it); `named` the row an event 25's text (+0x1C) names, 0 for none.
    /// - 0xB (BlendStart) and 0xD (Done) raised by the clip held (+0x5C): the start's lock cleared and the transition
    ///   ended (`EndTransition` 0x00A6BF70), a start to the loops and a stop or a turn to the pause. The movement
    ///   controller's next update carries the end out with the creature's clips ([`Self::ended`]); with none held, or
    ///   another clip's, nothing.
    /// - 0x1A, event 26 (`MvmtSetOffset`): the phase the loops next restart at, from its text, whichever clip raises it.
    /// - 0x19, event 25 (`MvmtSetTransition`): the row its text names (0 for none) becomes the stop clip to play next
    ///   (+0x60, the store at 0x00A6C262) where [`takes_set_transition`] lets the clip raising it (the first of the run
    ///   loops' rows, then the walk loops', whose clip raised it; 0 for any other clip) name it, by the mode (the loops,
    ///   2) and the tree's weights.
    /// - 0x17 and 0x18, events 23 (`MvmtLock`) and 24 (`MvmtUnlock`): the start's lock (+0x6E) set (0x00A6C073) or
    ///   cleared (0x00A6C0B0), only where the clip raising it is the row held. These cases load no mode (+0x54): a stop
    ///   or a turn raising one sets the byte as a start does. With no clip held none is its own.
    pub fn on_anim_event(
        &mut self,
        kind: ClipEventKind,
        text: &str,
        mut raised_by: impl FnMut(i32) -> bool,
        named: impl FnOnce(&str) -> i32,
    ) {
        match kind {
            ClipEventKind::BlendStart | ClipEventKind::AnimationDone => {
                if self.held().is_some_and(|held| raised_by(held.row)) {
                    self.start_locked = false;
                    self.ended = true;
                }
            }
            ClipEventKind::MovementLock | ClipEventKind::MovementUnlock => {
                if self.held().is_some_and(|held| raised_by(held.row)) {
                    self.start_locked = kind == ClipEventKind::MovementLock;
                }
            }
            ClipEventKind::MovementSetTransition => {
                let raising = RUN_LOOP_ROWS
                    .into_iter()
                    .chain(WALK_LOOP_ROWS)
                    .find(|&row| raised_by(row))
                    .unwrap_or(0);
                let in_loops = matches!(self.mode, Mode::Motion);
                if takes_set_transition(raising, in_loops, self.loop_weights()) {
                    self.stop_row = named(text);
                }
            }
            ClipEventKind::MovementSetOffset => self.leaf_phase.set_from_text(text),
            _ => {}
        }
    }
}
