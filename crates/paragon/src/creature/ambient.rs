//! Creatures standing about, as the game keeps them (lib-agent-2's reading, 2026-10-17): a
//! humanoid at rest loops its blend tree's "pause" (anim_base's animation 1, mh_m.p.ani), and the
//! engine starts it at a random phase, rand() % 90 / 100 - 0.45 seconds (the client creature's
//! PlayAnimation), so a crowd does not breathe in step.
//!
//! A creature that has the ambient system on is given more by the scripts (sys_ambient_h.nss's
//! Ambient_DoSomething, on the engine's EVENT_TYPE_AMBIENT_CONTINUE, and Ambient_Start, which an
//! area's or a plot's script calls at run time: bhm000ar_generic_area starts Lily's prayer, pattern
//! 32, on first entering the tower's second floor, her template having none): a batch of animations
//! drawn from its pattern (AMBIENT_ANIM_PATTERN, a row of ambient_anim_patterns.gda), each given as
//! a PlayAnimation command. The scripts do this themselves (scripting.rs runs them), and the clip
//! of each animation is fetched when its command asks (scripting/performer.rs's `fetch_clips`), the pattern
//! being a variable the scripts may set at any time; what is here is the pause's phase.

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
