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
//! pausetwitch_v1 to v5), and back to the pause after. The scripts do this themselves now
//! (scripting.rs runs them); what is here is the pattern's clips, loaded with the creature, and
//! the pause's phase. An animation's clip is its node in the creature's trees (core's
//! anb::ClipOf, DAOLib #163, through the shim's `Index::anim_clip`), in an order of trees not yet
//! read.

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

    /// The engine's start of a pause: rand() % 90 / 100 - 0.45 seconds.
    pub fn pause_phase(&mut self) -> f32 {
        (self.next() % 90) as f32 / 100.0 - 0.45
    }
}
