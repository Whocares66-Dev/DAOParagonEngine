//! Creatures standing about, as the game keeps them (lib-agent-2's reading, 2026-10-17): a
//! humanoid at rest loops its blend tree's "pause" (anim_base's animation 1, mh_m.p.ani), and the
//! engine starts it at a random phase, rand() % 90 / 100 - 0.45 seconds (the client creature's
//! PlayAnimation), so a crowd does not breathe in step.
//!
//! A creature whose template enables the ambient system (its VarTable's AMBIENT_SYSTEM_STATE,
//! bit 1 enabled, bit 2 started on spawn) is given more by the scripts (sys_ambient_h.nss's
//! Ambient_DoSomething, on the engine's EVENT_TYPE_AMBIENT_CONTINUE): a batch of animations drawn
//! from its pattern (AMBIENT_ANIM_PATTERN, a row of ambient_anim_patterns.gda; row 1,
//! "ambient_twitches", unless said), between three and five of them in a random order
//! (frequency 3.5), each an action `id.loops` (1.02: the pause twice; 640 to 644 the one-shot
//! pausetwitch_v1 to v5), and back to the pause after. Paragon runs no scripts yet, so it does
//! the same here. Not read: how often the engine raises AMBIENT_CONTINUE (a batch every 6 to 14 s
//! here). An animation's clip is its node in the creature's trees (core's anb::ClipOf, DAOLib
//! #163, through the shim's `Index::anim_clip`), in an order of trees not yet read.

use crate::scripting::{ScriptObject, ScriptWorld};
use bevy::prelude::*;
use paragon_script::{CommandData, PLAY_ANIMATION};

/// A pattern's actions as (anim_base ID, how many times): `id.loops`, 1.02 the pause twice, a
/// whole number once; a negative one (a placeable's) left out.
pub fn actions(install: &daolib_sys::Index, pattern: i32) -> Vec<(i32, u32)> {
    let cell = |column: &str| {
        install
            .table_cell("ambient_anim_patterns.gda", pattern, column)
            .ok()
            .and_then(|c| c.number())
    };
    let total = cell("ActionTotal").unwrap_or(0.0) as usize;
    (0..total.min(13))
        .filter_map(|i| cell(&format!("Action{i}")))
        .filter(|a| *a > 0.0)
        .map(|a| {
            let id = a.trunc() as i32;
            let loops = ((a - a.trunc()) * 100.0).round() as u32;
            (id, loops.max(1))
        })
        .collect()
}

/// A small generator of its own (xorshift), so each creature draws its own.
#[derive(Clone, Copy)]
pub struct Draw(pub u64);

impl Draw {
    fn next(&mut self) -> u64 {
        let mut x = self.0.max(1);
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    /// From 0 to 1.
    pub fn unit(&mut self) -> f32 {
        (self.next() % 10_000) as f32 / 10_000.0
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    /// The engine's start of a pause: rand() % 90 / 100 - 0.45 seconds.
    pub fn pause_phase(&mut self) -> f32 {
        (self.next() % 90) as f32 / 100.0 - 0.45
    }
}

/// An ambient creature's batches: its pattern's animations (their rows of the animation tables,
/// and times each), when the next batch is due, and whether one is under way.
#[derive(Component)]
pub struct Ambient {
    pub actions: Vec<(i32, u32)>,
    pub next_batch: f32,
    pub busy: bool,
    pub draw: Draw,
}

pub struct AmbientPlugin;

impl Plugin for AmbientPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, ambient);
    }
}

/// The stand-in for `Ambient_DoSomething` until the scripts run: when a creature is idle and its
/// batch is due, three to five of its pattern's animations in a random order, each given as
/// `CommandPlayAnimation(id, loops)` as the script gives them; the next batch 6 to 14 s after the
/// last ends.
fn ambient(time: Res<Time>, mut world: ResMut<ScriptWorld>, mut creatures: Query<(&ScriptObject, &mut Ambient)>) {
    let now = time.elapsed_secs();
    for (object, mut ambient) in &mut creatures {
        if !world.0.idle(object.0) {
            continue;
        }
        if ambient.busy {
            ambient.busy = false;
            ambient.next_batch = now + 6.0 + 8.0 * ambient.draw.unit();
            continue;
        }
        if now < ambient.next_batch || ambient.actions.is_empty() {
            continue;
        }
        let count = 3 + ambient.draw.below(3);
        for _ in 0..count {
            let choices = ambient.actions.len();
            let pick = ambient.draw.below(choices);
            let (animation, times) = ambient.actions[pick];
            // Loops past AMBIENT_LOOP_FOREVER (90, sys_ambient_h) loop for ever, as -1.
            let loops = if times >= 90 { -1 } else { times as i32 };
            world.0.add_command(
                object.0,
                CommandData {
                    kind: PLAY_ANIMATION,
                    ints: vec![animation, loops, 0, 1],
                    ..CommandData::default()
                },
            );
        }
        ambient.busy = true;
    }
}
