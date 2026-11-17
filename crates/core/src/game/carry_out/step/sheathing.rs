//! A Sheathing command's draw or sheathe (sub-action 48, `CSSubActionHandler::DrawOrSheathe` 0x007A26E0).
//!
//! For the game: weapons drawn or put away, as the engine queues it on entering or leaving combat and as a script's
//! draw or sheathe asks. The command's start (`Commands::SheathingStart` 0x007429F0, [`crate::game::carry_out::sub_actions`])
//! puts a wait of its int 1 milliseconds and then this step on the list; in order: the wait runs out ([`super::wait`]),
//! this step's first run has the body draw or sheathe on the command's data, and its later runs answer done once the
//! body's clip time is out, the pause played.

use crate::game::carry_out::step::{CommandHost, StepCx, announce};
use crate::game::carry_out::sub_actions::Answer;

/// Sub-action 48's int 0 that draws (0 sheathes, any other toggles: [`crate::game::performing::sheathing_drawn`]), as
/// `Commands::SwitchWeaponSetsStart` sets it (`PUSH 0x1` at 0x00743631).
pub(super) const DRAW: i32 = 1;

/// One run of the draw or sheathe: the first (`begun` clear) hands the command's data to the body (`CommandHost::sheathing`,
/// whose clip time the body keeps in `Carrying::until`); a later one is done once that time is out, or at once where the
/// body keeps none (a draw a load put back begun), the pause played as the body's carrier played it at the command's end
/// before the list. A dead creature's draw waits, as the body's carrier did nothing for the dead before the list.
pub(super) fn draw_or_sheathe<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, begun: &mut bool) -> Answer {
    let (object, now) = (cx.object, cx.now);
    if cx.f.world.creature_dead(object) {
        return Answer::GoingOn;
    }
    if !*begun {
        *begun = true;
        if let Some(command) = cx.f.world.get(object).and_then(|o| o.current.clone()) {
            host.sheathing(cx.f.world, object, &command, now);
        }
        return Answer::GoingOn;
    }
    let c = host.parts().0;
    match c.until {
        Some(until) if now < until => Answer::GoingOn,
        _ => {
            c.until = None;
            announce(host, format!("{now:.2} s: object {object} completes its command"));
            host.play_pause();
            Answer::Done
        }
    }
}
