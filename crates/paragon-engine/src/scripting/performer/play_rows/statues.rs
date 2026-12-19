//! Statue state on creatures (`CCCreature::SetIsStatue` 0x0069F4A0): replay, pause, and resume.

use crate::creature::clipset::ClipSet;
use bevy::prelude::*;
use paragon_core::animation::playing::PlayingRows;

use super::Statue;
use paragon_core::animation::play::RowPlay;

/// The statue changes each `SetIsStatue` (0x0069F4A0) told
/// ([`StatueChange`](paragon_core::world::creature::setters::StatueChange)), in the order of the calls: a new statue's
/// next animation (`GetNextAnimation` 0x00695700, AnimBase +0x140, nothing for 0) played again from its start, as slot
/// 0xB0's `Play(anim, 1.0, -2.0, 1)` at 0x0069F4F1 does ([`RowPlay`]'s fifth of the clip), and the creature marked
/// [`Statue`] for [`freeze_statues`]; a creature made one again unpaused (slot 0x4C at 0x0069F515). The calls' slot
/// 0x58 is the movement speed multiplier, core's (`set_movement_speed_multiplier`), not the clips' speed.
///
/// Runs both at the head of [`CreatureStep`](crate::scripting::world_pass::CreatureStep) (before `stance` and command
/// playback, so awakening a statue unpauses it before any clip plays) and after `world_frame` (for creatures that did
/// not get a step turn this frame). Drains the message buffer so each change is applied exactly once.
pub(in crate::scripting) fn statues(
    mut told: ResMut<Messages<paragon_core::world::creature::setters::StatueChange>>,
    mut commands: Commands,
    mut rows: MessageWriter<RowPlay>,
    mut creatures: Query<(Entity, &mut AnimationPlayer), With<ClipSet>>,
    bodies: crate::creature::clipset::Rows,
    objects: crate::scripting::ObjectDrawings,
) {
    if told.is_empty() {
        return;
    }
    for change in told.drain() {
        let object = change.creature;
        let Some((entity, mut player)) = objects.entity(object).and_then(|e| creatures.get_mut(e).ok()) else {
            continue;
        };
        if change.statue {
            let row = bodies
                .of(entity)
                .map_or(crate::creature::clipset::MOVEMENT_ANIMATION, PlayingRows::next);
            if row != crate::creature::clipset::MOVEMENT_ANIMATION {
                rows.write(RowPlay {
                    blend: paragon_core::game::performing::BLEND_CODE_FIFTH,
                    object,
                    row,
                }); // CALL [slot 0xB0] at 0x0069F4F1
            }
            commands.entity(entity).insert(Statue);
        } else {
            player.resume_all(); // SetAnimationPaused(false), 0x0069F515
            commands.entity(entity).remove::<Statue>();
        }
    }
}

/// A statue's clips, its replay or newly started rows among them, paused (slot 0x4C at 0x0069F4C9), after playback.
/// Inspects every `Statue` outside cutscenes and only mutates players with an unpaused clip so already-frozen statues
/// incur no spurious change detection while freshly started rows (`saved_animations`, `start_rows`, `show_played`, or
/// repeated `SetIsStatue(true)`) are always paused.
pub(in crate::scripting) fn freeze_statues(
    mut statues: Query<&mut AnimationPlayer, (With<Statue>, Without<crate::conversation::cutscene::Acting>)>,
) {
    for mut player in &mut statues {
        if player.as_ref().playing_animations().any(|(_, anim)| !anim.is_paused()) {
            player.pause_all();
        }
    }
}
