//! A use of an ability's timing as plain data (DAOLib dev/ABILITIES.md, read in the exe by lib-agent-2;
//! dev/TURN_BASED.md, "A command's timed phases"): how long a cast's sub-action lasts over the creature's clips, the
//! impacts a cast raises, an aimed ability's shot and where a projectile flies to. The app (`paragon`,
//! scripting/abilities.rs) reads the creature's clips and trees, calls these, and plays the clips.

mod progress;
mod projectile;
pub mod use_ability;

#[cfg(test)]
mod tests;

pub use progress::{ActionBarSent, SubActionProgress};
pub(crate) use progress::{sub_action_begin, sub_action_end, sub_action_pending_done, wants_action_bar};
#[cfg(test)]
pub(crate) use projectile::FALLBACK_TARGET_HOOK;
pub(crate) use projectile::{PROJECTILE_HEIGHT, get_destination};

use crate::game::swing::IMPACT_AT;

/// A clip's length when the creature has none loaded for it (the hero's are not loaded): the
/// cast 246's 1,707 ms seen in play (dev/TURN_BASED.md).
pub const CAST_SECONDS: f32 = 1.707;
/// A node's length, in ms, where the creature's trees have none for a named animation row: 0x00A5F7A0 falls to
/// 0x00A5EE50, which asks the model (`GraphicsStructures::Object` slot 27, 0x00547210) by the row's AnimName with an
/// empty root tree's name, so each of its trees is asked (`ModelAnimationTree` 0x00813E60, which starts at -1.0 and
/// keeps it on a missing name); -1.0 s, times 1000 (0x00A5EEA0) (DAOLib 26f1d38, dev/ANIMATION.md "Its length"; the
/// trees are the Object's +0x180 array of ModelAnimationTree pointers, `Object::GetClipLength` 0x00547210 reading it at
/// 0x00547261, starting at -1.0 and stopping at the first answer other than -1.0). The arcane horror's Cast Area (247,
/// `c_rah.a_end` 2.267 s) runs on into Cast Area end (291), which its trees lack: 2267 - 1000 = 1267, so its casts last
/// 1014 ms, as vanilla's 1.05 to 1.15 s with the step's lag (#213).
#[cfg(test)]
pub(crate) use paragon_math::time::MISSING_NODE_MS;

/// How long a cast's sub-action 37 lasts (flag 3 set by sub-action 8, 0x007A767F), in seconds: `L - L * 20 / 100`
/// integer milliseconds (0x007A44AE..0x007A44C7, 0x00694FE0), `L` the cast row's
/// [`crate::animation::animation_step_length`].
pub fn cast_command_seconds(step_ms: i32) -> f32 {
    (step_ms - step_ms * 20 / 100) as f32 / 1000.0
}

/// The impacts a cast raises, on the creature clock, in time order, and how many are raised: one for a clip with one
/// event (or a stand-in's), each event 7 of a clip of the creature's own that has several (#304: Assault's four). Held
/// in place, so the use stays `Copy`; no cast clip read has more than six (Werewolf A's Overwhelm), and any past the
/// eighth would be dropped.
#[derive(Clone, Copy)]
pub struct Impacts {
    at: [f32; 8],
    len: u8,
    raised: u8,
}

impl Impacts {
    pub fn at(times: impl IntoIterator<Item = f32>) -> Self {
        let mut impacts = Self {
            at: [0.0; 8],
            len: 0,
            raised: 0,
        };
        for t in times.into_iter().take(8) {
            impacts.at[usize::from(impacts.len)] = t;
            impacts.len += 1;
        }
        impacts
    }

    /// How many fall due by `now` that are not raised yet, taken as raised.
    pub fn due(&mut self, now: f32) -> usize {
        let before = self.raised;
        while self.raised < self.len && self.at[usize::from(self.raised)] <= now {
            self.raised += 1;
        }
        usize::from(self.raised - before)
    }

    /// Every impact `lost` seconds later (a creature out of the scene did not run its animation).
    pub(crate) fn postpone(&mut self, lost: f32) {
        for at in &mut self.at[..usize::from(self.len)] {
            *at += lost;
        }
    }

    /// The impacts' times, raised or not.
    pub fn times(&self) -> &[f32] {
        &self.at[..usize::from(self.len)]
    }
}

/// The cast clip that follows a cast (the clip's TransitionTo: cast-end 290 and 291 after the direct and the area
/// cast), or 0.
pub(crate) fn cast_end_row(cast_anim: i32) -> i32 {
    match cast_anim {
        246 => 290,
        247 => 291,
        _ => 0,
    }
}

/// The clip event a cast's impact comes at (0x007A7440, DAOLib dev/ABILITIES.md) from the events 7, 9 and 10
/// (`events`): the projectile's launch (10), else its making (9), else the area's (7); with no projectile, its making
/// (9), else the area's (7).
pub fn impact_event(flight: bool, events: [Option<f32>; 3]) -> Option<f32> {
    if flight {
        events[2].or(events[1])
    } else {
        events[1].or(events[0])
    }
}

/// The impacts of a cast begun at `now` whose command lasts `seconds`: a clip of the creature's own trees with no
/// projectile raises each of its event 7s (`own`, seconds into the clip; #304: Assault's four), else one at the clip's
/// event (`at`) or at a fraction of the cast.
pub(crate) fn cast_impacts(
    own: Option<&[f32]>,
    flight: bool,
    events: [Option<f32>; 3],
    now: f32,
    seconds: f32,
) -> Impacts {
    match own {
        Some(own) if !flight && events[1].is_none() && !own.is_empty() => Impacts::at(own.iter().map(|t| now + t)),
        _ => Impacts::at([now + impact_event(flight, events).unwrap_or(seconds * IMPACT_AT)]),
    }
}

/// An aimed ability's shot (abi_base `Flags` & 1, a bow talent), its steps as a ranged attack's (`swing::plan_shot`):
/// Aim for its step's seconds ([`crate::game::swing::aim_step`], `QueueAimFireIfSeen` 0x007A4DD0), the aim's loop for
/// SetAimLoopDuration's seconds (`wait`) where the talent's scripts set one, Fire, its impact at Fire's ProjectileFire
/// event (`fire_launch`, else half of it), then Withdraw. Each of the aim's loop, Fire and Withdraw begins at a time,
/// none where the creature has no clip.
#[derive(Debug, PartialEq)]
pub struct AimedPlan {
    /// The aim's wait, sub-action 6, from when until when.
    pub wait: (f32, f32),
    pub loop_at: Option<f32>,
    pub fire_at: Option<f32>,
    pub withdraw_at: Option<f32>,
    pub impact_at: f32,
    pub until: f32,
}

/// The plan of an aimed ability begun at `now`: the Aim step's seconds (`aim_length`,
/// [`crate::game::swing::aim_step`]), the wait, and Fire's and Withdraw's lengths (none: no clip; a Withdraw counts
/// only with a Fire), whether the creature has the aim's loop clip.
pub(crate) fn plan_aimed(
    now: f32,
    aim_length: f32,
    wait: f32,
    fire: Option<f32>,
    withdraw: Option<f32>,
    has_loop: bool,
    fire_launch: Option<f32>,
) -> AimedPlan {
    let wait = wait.max(0.0);
    let fire_at = now + aim_length + wait;
    let fire_length = fire.unwrap_or(0.0);
    let withdraw = withdraw.filter(|_| fire.is_some());
    let launched = fire_launch.unwrap_or(fire_length * IMPACT_AT);
    AimedPlan {
        wait: (now + aim_length, fire_at),
        loop_at: (wait > 0.0 && has_loop).then_some(now + aim_length),
        fire_at: fire.map(|_| fire_at),
        withdraw_at: withdraw.map(|_| fire_at + fire_length),
        impact_at: fire_at + launched,
        until: fire_at + fire_length + withdraw.unwrap_or(0.0),
    }
}

/// The conjure's loop clip takes over from its start at this time: only where both clips exist and the start is shorter
/// than the conjure (`start`, the start clip's length; `looped` whether the loop clip is there).
pub(crate) fn conjure_loop_from(now: f32, seconds: f32, start: Option<f32>, looped: bool) -> Option<f32> {
    match (start, looped) {
        (Some(length), true) if length < seconds => Some(now + length),
        _ => None,
    }
}
