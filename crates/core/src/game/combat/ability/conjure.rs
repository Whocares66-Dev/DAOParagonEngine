//! Conjure timing and the first run of the conjure sub-action.

use super::{DISABLED, NOT_A_CREATURE};
use crate::ai::ai_slice::MS_PER_SECOND;
use crate::game::effects::queries;
use crate::game::{combat, effects};
use crate::world::World;
use crate::world::game::Data;

/// The conjure's seconds (the step's int 4; the builder `Commands::UseAbilityStart` 0x00743F50, read again 2026-11-07;
/// DAOLib dev/ABILITIES.md, "Conjure time arithmetic"). The whole of it is inside "ConjureAnim is not 0" (0x007445D6).
/// `looped` is the loop clip's length (0x005CA6B0 names the clip, 0x00694E50 measures it) where that clip loops on the
/// caster (`CCObject::IsAnimationLooping` 0x00695390, 0x0074462A), none where it does not: then the loop's length is
/// taken as 0 and the loops are not counted. With loops > 0 (0x00744659) it is `loops` of the loop clip's length plus
/// the start clip's, else 0 (IMUL then ADD, 0x0074465B). A command time T above 0 (0x00744693), the command's own FLOAT
/// 0 (`CDataArrays::GetFloat(0)`, 0x00744679), gives `start - (int)(T × −1000.0)` ms (the double at 0x00B0ECF8,
/// converted by the truncating 0x008E34F0): the start clip's length plus T in whole milliseconds, the loops' result
/// discarded. Times here are seconds.
pub fn conjure_seconds(start: f32, looped: Option<f32>, loops: i32, command_time: f32) -> f32 {
    let start_ms = (start * 1000.0) as i32;
    let mut ms = match looped {
        Some(l) if loops > 0 => (l * 1000.0) as i32 * loops + start_ms,
        _ => 0,
    };
    if command_time > 0.0 {
        ms = start_ms + (command_time as f64 * 1000.0) as i32;
    }
    ms as f32 / 1000.0
}

/// The conjure clip's speed, the step's float 0 (the builder 0x00743F50 at 0x007446AE..0x007446D1): 1, unless the start
/// clip is longer than the conjure (0x007446BC), the loop clip has no length (`looped` none or 0: 0x007446C3) and the
/// conjure is above 0 (0x007446C7), when it is the start clip's length over the conjure's, so the start clip is played
/// within a command time shorter than it. `seconds` is [`conjure_seconds`].
pub fn conjure_speed(start: f32, looped: Option<f32>, seconds: f32) -> f32 {
    let (start_ms, ms) = ((start * MS_PER_SECOND) as i32, (seconds * MS_PER_SECOND).round() as i32);
    let loop_ms = looped.map_or(0, |l| (l * MS_PER_SECOND) as i32);
    if start_ms > ms && loop_ms == 0 && ms > 0 {
        start_ms as f32 / ms as f32
    } else {
        1.0
    }
}

/// The milliseconds of the conjure's visual effect (0x00744709..0x0074473E): the conjure's ms over its speed, truncated
/// (the control word's rounding set to 0xC00, chop, around the `FISTP`).
pub fn conjure_effect_ms(seconds: f32, speed: f32) -> i32 {
    let ms = (seconds * MS_PER_SECOND).round() as i32;
    (ms as f32 / speed) as i32
}

/// Whether the conjure's run fails −8 (`CSSubActionHandler::Conjure` 0x007A66A0 at 0x007A66DA, on every run of the
/// sub-action, the first and each after): the use's int 2, `4 << AbilityType` ([`disabled_mask`]), meets the caster's
/// effects' flags now, so an effect that disables the caster after the use began ends it in its conjure.
pub fn conjure_disabled(world: &World, data: &dyn Data, caster: u32, ability_type: i32) -> bool {
    queries::effects_flags(world, Some(data), caster) & disabled_mask(ability_type) != 0
}

/// The conjure's first run (`CSSubActionHandler::Conjure` 0x007A66A0, its flag 0 not yet set: 0x007A66F5): Err(−3)
/// where the object is not a creature (its slot 0x10 answers none, 0x007A66B4, before anything); Err(−8) where
/// [`conjure_disabled`] (0x007A66DA, before anything else); with no `ConjureAnim` (the use's int 5, 0x007A6709) done
/// with nothing started, Ok(false); else the use's held visual effect started where it has one (its int 3, 0x007A671B:
/// [`crate::game::effects::start_held_visual_effect`]) and Ok(true): the caster's walk is to be dropped
/// (`CCCreature::DropWalk`, the call at 0x007A6728: its path cleared and its movement state 0, the host's walker), so a
/// caster still walking stops as its conjure begins.
pub fn conjure_first_run(
    world: &mut World,
    data: &dyn Data,
    caster: u32,
    ability_type: i32,
    conjure_anim: i32,
    effect: i32,
) -> Result<bool, i32> {
    if !combat::is_creature(world, caster) {
        return Err(NOT_A_CREATURE);
    }
    if conjure_disabled(world, data, caster, ability_type) {
        return Err(DISABLED);
    }
    if conjure_anim == 0 {
        return Ok(false);
    }
    if effect != 0 {
        effects::start_held_visual_effect(world, caster, effect);
    }
    Ok(true)
}

/// The `EFFECT_FLAG_DISABLE_*` bit that stops abilities of a type: the command's mask is `4 << AbilityType` (`MOV EDX,
/// 4; SHL EDX, CL` at 0x007447F8, ABILITIES.md "Sub-action 50", and CanUseAbility's own shift): talents 8, spells 16,
/// skills 32, items 64, and 4 (`EFFECT_FLAG_DISABLE_COMBAT`) for type 0, which an ability with no row reads as. SHL
/// takes the count modulo 32, as `wrapping_shl` does.
pub fn disabled_mask(ability_type: i32) -> i32 {
    4_i32.wrapping_shl(ability_type as u32)
}
