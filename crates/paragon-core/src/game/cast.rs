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

/// The impacts a cast raises, on the creature clock, in time order, and how many are raised: each event of the clip
/// that raises one (`CCCreature::OnAnimationEvent` 0x006C0BF0 handles every event 7, with no count to stop at;
/// #304: Assault's four, Werewolf A's Overwhelm six).
#[derive(Clone, Default)]
pub struct Impacts {
    at: Vec<f32>,
    raised: usize,
}

impl Impacts {
    pub fn at(times: impl IntoIterator<Item = f32>) -> Self {
        Self {
            at: times.into_iter().collect(),
            raised: 0,
        }
    }

    /// How many fall due by `now` that are not raised yet, taken as raised.
    pub fn due(&mut self, now: f32) -> usize {
        let before = self.raised;
        while self.at.get(self.raised).is_some_and(|&at| at <= now) {
            self.raised += 1;
        }
        self.raised - before
    }

    /// Every impact `lost` seconds later (a creature out of the scene did not run its animation).
    pub(crate) fn postpone(&mut self, lost: f32) {
        for at in &mut self.at {
            *at += lost;
        }
    }

    /// The impacts' times, raised or not.
    pub fn times(&self) -> &[f32] {
        &self.at
    }
}

/// The clip event a cast's impact comes at beside its event 7s: with a projectile its launch (10), only once a load (9)
/// made one (`RaiseProjectileLaunched` 0x006AFA40 launches the creature's first loaded projectile, none without a
/// load: CCCreature.cpp:7617-7639); with none, its load, where `OnAnimEventProjectileLoad` (0x006B6F60,
/// CCCreature.cpp:9618-9619) raises the impact itself for want of a projectile.
pub fn impact_event(flight: bool, events: [Option<f32>; 3]) -> Option<f32> {
    if flight { events[1].and(events[2]) } else { events[1] }
}

/// The impacts of a cast clip begun at `now`, from its events alone (`CCObject::OnAnimationEvent` 0x00694EE0 and
/// `CCCreature::OnAnimationEvent` 0x006C0BF0, CCCreature.cpp:12610-12631): each event 7 (`marks`, seconds into the
/// clip, as the creature's own clip has them; else the clip's one event 7) raises one (`RaiseAbilityImpact` 0x006AF430,
/// CCCreature.cpp:7500-7547), and the [`impact_event`] one more; a projectile's launch is its only one. A clip with no
/// such event raises none: the exe has no impact timed by the clip's length.
///
/// Not ported: an event 7 of a projectile's cast clip before its load, which would raise an impact from the cast record
/// still the caster's (the shipped cast clips with a projectile mark no event 7, inferred).
pub(crate) fn cast_impacts(marks: Option<&[f32]>, flight: bool, events: [Option<f32>; 3], now: f32) -> Impacts {
    let marks = if flight { &[][..] } else { marks.unwrap_or(events[0].as_slice()) };
    let mut times: Vec<f32> = marks.iter().copied().chain(impact_event(flight, events)).collect();
    times.sort_by(f32::total_cmp);
    Impacts::at(times.into_iter().map(|t| now + t))
}

/// An aimed ability's shot (abi_base `Flags` & 1, a bow talent), its steps as a ranged attack's (`swing::plan_shot`):
/// Aim for its step's seconds ([`crate::game::swing::aim_step`], `QueueAimFireIfSeen` 0x007A4DD0), the aim's loop for
/// SetAimLoopDuration's seconds (`wait`) where the talent's scripts set one, Fire, its impact at Fire's ProjectileFire
/// event (`fire_launch`), then Withdraw. Each of the aim's loop, Fire and Withdraw begins at a time,
/// none where the creature has no clip. Its impact is Fire's ProjectileFire event alone: a Fire with none, or no Fire,
/// launches nothing (`CCObject::OnAnimationEvent` 0x00694EE0 dispatches the launch on event 10 only).
#[derive(Debug, PartialEq)]
pub struct AimedPlan {
    /// The aim's wait, sub-action 6, from when until when.
    pub wait: (f32, f32),
    pub loop_at: Option<f32>,
    pub fire_at: Option<f32>,
    pub withdraw_at: Option<f32>,
    pub impact_at: Option<f32>,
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
    AimedPlan {
        wait: (now + aim_length, fire_at),
        loop_at: (wait > 0.0 && has_loop).then_some(now + aim_length),
        fire_at: fire.map(|_| fire_at),
        withdraw_at: withdraw.map(|_| fire_at + fire_length),
        impact_at: fire.and(fire_launch).map(|launch| fire_at + launch),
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
