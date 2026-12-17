//! A draw or sheathe (sub-action 48, `CSSubActionHandler::DrawOrSheathe` 0x007A26E0) as a step of a command.
//!
//! For the game: weapons drawn or put away, as the engine queues it on entering or leaving combat and as a script's
//! draw or sheathe asks, and the draw that follows a weapon switch made with weapons drawn. A Sheathing's start
//! (`Commands::SheathingStart` 0x007429F0, [`crate::game::carry_out::sub_actions`]) puts a wait of its int 1
//! milliseconds and then this step on the list, a weapon switch's (`Commands::SwitchWeaponSetsStart` 0x00743570) this
//! step on fresh data asking a draw after the switch. In order: this step's first run has the body draw or sheathe on
//! its data, and the step's length is the clip's time (none where the weapons are as asked already: done at once); its
//! later runs answer done once that time is out, the pause played.

use crate::game::carry_out::step::{CommandHost, StepCx, announce};
use crate::game::carry_out::sub_actions::Answer;
use crate::game::data_arrays::DataArrays;

/// Sub-action 48's int 0 that draws (0 sheathes, any other toggles: [`crate::game::performing::sheathing_drawn`]), as
/// `Commands::SwitchWeaponSetsStart` sets it (`PUSH 0x1` at 0x00743631).
pub(crate) const DRAW: i32 = 1;

/// The first run hands the step's request to the body. Only the clip timer runs afterward,
/// including when a save resumes a timed draw. A dead creature's draw waits.
pub(super) fn draw_or_sheathe<N>(
    cx: &mut StepCx<'_, '_>,
    host: &mut dyn CommandHost<N>,
    begun: &mut bool,
    request: &DataArrays,
    spent_ms: i32,
    length_ms: &mut i32,
) -> Answer {
    let (object, now) = (cx.object, cx.now);
    if cx.game.world.creature_dead(object) {
        return Answer::GoingOn;
    }
    if !*begun {
        *begun = true;
        // The handler's `RET` at 0x007A298A: done at once, its clip not played.
        let Some(seconds) = host.sheathing(cx.game.world, object, request) else {
            return Answer::Done;
        };
        *length_ms = (seconds * crate::ai::ai_slice::MS_PER_SECOND).round() as i32;
        return Answer::GoingOn;
    }
    if *length_ms > spent_ms {
        return Answer::GoingOn;
    }
    announce(host, format!("{now:.2} s: object {object} completes its command"));
    Answer::Done
}
