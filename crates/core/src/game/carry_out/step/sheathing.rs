//! `Commands::SheathingStart`: sub-actions 36 and 48.

use crate::game::carry_out::step::CommandHost;
use crate::game::commands::CommandData;
use crate::world::World;

/// Sub-action 48's int 0 that draws (0 sheathes, any other toggles: [`crate::game::performing::sheathing_drawn`]), as
/// `Commands::SwitchWeaponSetsStart` sets it (`PUSH 0x1` at 0x00743631).
pub(super) const DRAW: i32 = 1;

/// `Commands::SheathingStart` (0x007429F0): two sub-actions, the wait (36, `PUSH 0x24` at 0x00742A65) of the command's int 1
/// milliseconds (`GetInteger(1)` set as the wait's int 0, 0x00742A4B..0x00742A55), then the draw or sheathe (48, `PUSH 0x30`
/// at 0x00742A9E) on a copy of the command's data, both linked at the back (`PUSH 0` at 0x00742A5E and 0x00742A9B) and
/// untimed (Length 0, `PUSH 0` at 0x00742A5A and 0x00742A97: the wait takes its length from its int 0). The wait gives way
/// to a soft clear (byte +4 0, `PUSH 0` at 0x00742A5C), the draw or sheathe does not (byte +4 1, `PUSH 0x1` at 0x00742A99;
/// `Object::sheathing_wait`). A wait of no time left is done on
/// its first run (`CSSubActionHandler::Wait` 0x007A20C0: `RemainingMs` <= 0) and the runner (0x0073CB60) goes on to the next
/// sub-action in the same run, so the draw or sheathe begins at once.
pub(super) fn sheathing_start<N>(
    world: &mut World,
    host: &mut dyn CommandHost<N>,
    object: u32,
    command: &CommandData,
    now: f32,
) {
    let wait = crate::game::performing::sheathing_wait(command);
    if wait > 0.0 {
        if let Some(o) = world.get_mut(object) {
            o.sheathing_wait = Some(command.id);
        }
        host.parts().0.until = Some(now + wait);
        return;
    }
    host.sheathing(world, object, command, now);
}

/// The Sheathing command under way whose wait (sub-action 36, [`sheathing_start`]) has just run out, its mark taken: the draw
/// or sheathe (48) is now its front sub-action. None where the command under way is not one waiting.
pub(super) fn sheathing_waited(world: &mut World, object: u32) -> Option<CommandData> {
    let o = world.get_mut(object)?;
    let waiting = o.sheathing_wait.take()?;
    o.current.as_ref().filter(|c| c.id == waiting).cloned()
}
