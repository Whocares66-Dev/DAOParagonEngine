//! Statue state on creatures (`CCCreature::SetIsStatue` 0x0069F4A0): replay, pause at speed 0, and resume.

use crate::creature::clipset::ClipSet;
use bevy::prelude::*;
use paragon_core::animation::playing::PlayingRows;

use super::{PlayRow, Statue};

/// The statue changes each `SetIsStatue` (0x0069F4A0) told
/// ([`StatueChange`](paragon_core::world::creature::setters::StatueChange)), in the order of the calls: a new statue's
/// next animation (`GetNextAnimation` 0x00695700, AnimBase +0x140, nothing for 0) played again from its start, as slot
/// 0xB0's `Play(anim, 1.0, -2.0, 1)` at 0x0069F4F1 does ([`PlayRow`]'s fifth of the clip), and the creature marked
/// [`Statue`] for [`freeze_statues`]; a creature made one again unpaused (slot 0x4C at 0x0069F515) at speed 1 (slot
/// 0x58 at 0x0069F524).
///
/// Runs both at the head of [`CreatureStep`](crate::scripting::world_pass::CreatureStep) (before `stance` and command
/// playback, so awakening a statue unpauses it before any clip plays) and after `world_frame` (for creatures that did
/// not get a step turn this frame). Drains the message buffer so each change is applied exactly once.
pub(in crate::scripting) fn statues(
    mut told: ResMut<Messages<paragon_core::world::creature::setters::StatueChange>>,
    mut commands: Commands,
    mut rows: MessageWriter<PlayRow>,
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
                rows.write(PlayRow { object, row }); // CALL [slot 0xB0] at 0x0069F4F1
            }
            commands.entity(entity).insert(Statue);
        } else {
            player.resume_all(); // SetAnimationPaused(false), 0x0069F515
            for (_, active) in player.playing_animations_mut() {
                active.set_speed(1.0); // SetAnimationSpeed(1.0), 0x0069F524
            }
            commands.entity(entity).remove::<Statue>();
        }
    }
}

/// A statue's clips, its replay among them, paused (slot 0x4C at 0x0069F4C9) at speed 0 (slot 0x58 at 0x0069F500),
/// after the replay's play. Uses `Changed<Statue>` so a repeated `SetIsStatue(true)` also re-freezes its replay.
pub(in crate::scripting) fn freeze_statues(mut statues: Query<&mut AnimationPlayer, Changed<Statue>>) {
    for mut player in &mut statues {
        player.pause_all();
        for (_, active) in player.playing_animations_mut() {
            active.set_speed(0.0);
        }
    }
}
