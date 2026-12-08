//! Read and animate the caster’s body.

use crate::creature::clipset::{ClipSet, Next, PAUSE_ROW};
use crate::scripting::performer::{
    BLEND, Performer,
    weapons::{play_stance, set_weapon_state},
};
use bevy::prelude::*;
use paragon_core::animation::playing::PlayingRows;
use paragon_core::world::World;
use std::time::Duration;

/// A carrier's creature's own components for the frame (a caster's, an attacker's): its clips and players where it has
/// them.
pub(in crate::scripting) struct Caster<'a> {
    pub(in crate::scripting) at: &'a Transform,
    /// The trees its animations are looked up by (its weapon set's among them), where it has a body.
    pub(in crate::scripting) tree: Option<crate::world::level::ClipTree>,
    pub(in crate::scripting) walker: &'a mut crate::world::level::Walker,
    pub(in crate::scripting) performer: Option<&'a mut Performer>,
    pub(in crate::scripting) player: Option<&'a mut AnimationPlayer>,
    pub(in crate::scripting) transitions: Option<&'a mut ClipSet>,
    /// The rows its plays record (core's `PlayingRows`, on its object), with its clip set.
    pub(in crate::scripting) rows: Option<&'a mut PlayingRows>,
}

impl Caster<'_> {
    /// The lengths of the clips the body was given, where it has them: a body with clips answers for the rows it was
    /// given them for; one with none (no `Performer`) has nothing loaded to say a row is missing by, and its step is
    /// read from its appearance's trees in the install.
    pub(super) fn loaded<'l>(&self, lengths: &'l dyn Fn(i32) -> Option<f32>) -> Option<&'l dyn Fn(i32) -> Option<f32>> {
        self.performer.is_some().then_some(lengths)
    }

    /// The clip of an animation row and its length, where the creature has one loaded.
    pub(in crate::scripting) fn clip(&self, row: i32) -> Option<(AnimationNodeIndex, f32)> {
        self.performer.as_ref()?.clips.get(&row).copied()
    }

    /// The events of a cast clip's row (`cast_events`).
    pub(super) fn cast_events(&self, row: i32) -> [Option<f32>; 3] {
        self.performer
            .as_ref()
            .and_then(|p| p.cast_events.get(&row).copied())
            .unwrap_or_default()
    }

    /// The animation table's `row` played, `node` its clip (its row recorded by [`ClipSet::play`]).
    pub(in crate::scripting) fn play(&mut self, row: i32, node: AnimationNodeIndex, repeat: bool) {
        self.play_with(row, node, repeat, BLEND);
    }

    /// `CSSubActionHandler::SetWeaponState` (0x007A4F90) with its overlay set ([`set_weapon_state`]: 1 draws, 2
    /// sheathes).
    pub(super) fn overlay_stance(&mut self, world: &mut World, object: u32, drawn: bool, now: f32) {
        match (self.performer.as_deref_mut(), self.player.as_deref_mut()) {
            (Some(performer), Some(player)) => {
                let mode = if drawn { 1 } else { 2 };
                set_weapon_state(world, performer, player, object, mode, now);
            }
            _ => {
                // No performer to play it: the bytes change at once, as the clipless change does (0x007A28E8).
                if let Some(o) = world.creature_mut(object) {
                    o.combat
                        .set_weapons_drawn(drawn, paragon_core::game::combat::combat_data::DrawnHand::Both);
                }
            }
        }
    }

    /// `0x007A4F90` with its overlay clear, as the use's sub-action 8 and the attack's `AttackPrepare` (0x007A6150)
    /// call it: weapons not as asked get sub-action 48 (`DrawOrSheathe` 0x007A26E0, done at once while the other half's
    /// overlay has weight: `stance_already`), whose clip's length is answered; weapons as asked only have the combat
    /// trees set to match, where the combat flag +0xB29 is not already the wanted state (0x007A509F, once
    /// `WeaponsDrawn` agrees with the wanted state, 0x007A4FDD) and the weapon set record is none (0x007A5099,
    /// 0x007A50CC, [`paragon_core::game::performing::as_asked_trees`]).
    pub(super) fn full_stance(&mut self, world: &mut World, object: u32, drawn: bool, now: f32) -> Option<f32> {
        let (was, combat_state, has_weapon_set) = world.creature(object).map_or(
            (drawn, paragon_core::game::combat::combat_data::CombatState::Out, false),
            |o| {
                (
                    o.combat.weapons_drawn(),
                    o.combat.state(),
                    // 0x007A50CC: the weapon set record (`CCCombatData` +0x1C) is not `s_weaponSetNone`.
                    o.combat.weapon_set() != paragon_core::game::combat::combat_data::WeaponSet::None,
                )
            },
        );
        if was == drawn {
            // 0x007A509F, 0x007A50CC: weapons as asked leave the trees alone where the combat flag already is
            // (`stance_wanted`) or the creature has a weapon set record, else the combat trees follow.
            if let Some(performer) = self.performer.as_deref_mut()
                && let Some(on) =
                    paragon_core::game::performing::as_asked_trees(performer.stance_wanted, drawn, has_weapon_set)
            {
                performer.stance_wanted = on;
            }
            return None;
        }
        let overlay = self
            .performer
            .as_ref()
            .and_then(|p| p.upper.and(p.drawing.map(|d| d.1)));
        if paragon_core::game::performing::stance_already(drawn, was, overlay) {
            return None;
        }
        if let (Some(performer), Some(player), Some(transitions), Some(rows)) = (
            self.performer.as_deref_mut(),
            self.player.as_deref_mut(),
            self.transitions.as_deref_mut(),
            self.rows.as_deref_mut(),
        ) {
            return play_stance(
                world,
                performer,
                player,
                transitions,
                rows,
                object,
                drawn,
                combat_state,
                now,
            );
        }
        if let Some(o) = world.creature_mut(object) {
            o.combat
                .set_weapons_drawn(drawn, paragon_core::game::combat::combat_data::DrawnHand::Both);
        }
        None
    }

    /// What the main clip hands to when it is done (`ClipSet::then`).
    pub(super) fn then(&mut self, next: Next) {
        if let Some(clips) = self.transitions.as_deref_mut() {
            clips.then(next);
        }
    }

    /// `play` at another blend: a TransitionTo's (`TRANSITION_BLEND`).
    pub(super) fn play_with(&mut self, row: i32, node: AnimationNodeIndex, repeat: bool, blend: Duration) {
        if let (Some(player), Some(transitions), Some(rows)) = (
            self.player.as_deref_mut(),
            self.transitions.as_deref_mut(),
            self.rows.as_deref_mut(),
        ) {
            let active = transitions.play(rows, player, row, node, blend);
            if repeat {
                active.repeat();
            }
        }
    }

    /// Stopped where it is, its pause playing (a Performer's; the hero's walk.rs plays its own).
    pub(super) fn stand(&mut self) {
        self.walker.stop_movement(true);
        if let Some(pause) = self.performer.as_ref().map(|p| p.pause) {
            self.play(PAUSE_ROW, pause, true);
        }
    }
}
