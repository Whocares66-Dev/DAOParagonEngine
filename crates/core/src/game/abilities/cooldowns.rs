//! How long until each ability may be used again.
//!
//! A creature has one timer for each ability it was given, and for an item's ability one for each item tag it came under
//! (`CooldownEntry` 0x0071A8F0, kept by the stats' `CooldownManager` 0x0071C660). The engine never starts a timer: the
//! ability's script does, at the use's impact (the scripts' SetCooldown). What happens, in order:
//! 1. an ability given makes its timer, idle ([`Cooldowns::find_or_create`], from `AddAbility`);
//! 2. the scripts' SetCooldown starts it, for the seconds given ([`Cooldowns::set`]); only a timer the creature still holds
//!    the ability for can be started;
//! 3. each client update of the creature takes the update's seconds off every running timer, to 0 and no further
//!    ([`Cooldowns::tick`]); at 0 it stops;
//! 4. an ability taken away lets go of its timer ([`Cooldowns::forget`]): an idle one goes, a running one runs on to 0,
//!    still readable but no longer settable, and is given back with its time left if the ability is given again first.
//!
//! The scripts (GetRemainingCooldown), the gate and the quickbar read the time left ([`Cooldowns::remaining`]); the
//! quickbar also reads the fraction left. Nothing of it is saved: a loaded creature's timers are all idle.

/// Where a timer stands: whether the creature still holds the ability it is for (the manager's known list) and whether
/// it runs (the running list). A timer neither known nor running is gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// Held and stopped: time left 0.
    Idle,
    /// Held and running.
    Running,
    /// Running for an ability taken away: it runs out, and nothing sets it again.
    Orphaned,
}

/// One timer (`CooldownEntry`, 0x44 bytes).
#[derive(Clone, Debug, PartialEq)]
pub struct CooldownEntry {
    ability: i32,
    /// Empty, or the tag of the item an item ability came from; compared without case.
    tag: String,
    /// The seconds last set (+0x20): the fraction left is measured against it.
    duration: f32,
    /// The seconds left (+0x24, the interface's "CooldownTime").
    left: f32,
    /// The fraction left (+0x34, the interface's "CooldownPercentage"): 1 as it is set, then each tick's time left over
    /// the duration.
    fraction: f32,
    standing: Standing,
}

impl CooldownEntry {
    pub fn ability(&self) -> i32 {
        self.ability
    }

    pub fn tag(&self) -> &str {
        &self.tag
    }

    pub fn left(&self) -> f32 {
        self.left
    }

    pub fn fraction(&self) -> f32 {
        self.fraction
    }

    pub fn standing(&self) -> Standing {
        self.standing
    }

    fn is(&self, ability: i32, tag: &str) -> bool {
        self.ability == ability && self.tag.eq_ignore_ascii_case(tag)
    }
}

/// A creature's timers (`CooldownManager`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cooldowns {
    entries: Vec<CooldownEntry>,
}

impl Cooldowns {
    /// The timer of an ability and a tag, held or orphaned (`CooldownManager::Find` 0x0071C250: the ability exactly,
    /// the tag without case).
    fn find(&self, ability: i32, tag: &str) -> Option<usize> {
        self.entries.iter().position(|e| e.is(ability, tag))
    }

    /// Every timer, for the interface and the remote control.
    pub fn entries(&self) -> &[CooldownEntry] {
        &self.entries
    }

    /// The seconds left on the timer of an ability and a tag, 0 for none
    /// (`ScriptBackend::ForScript_GetRemainingCooldown` 0x0071CE60).
    pub fn remaining(&self, ability: i32, tag: &str) -> f32 {
        self.find(ability, tag).map_or(0.0, |at| self.entries[at].left)
    }

    /// The timer of an ability given (`CooldownManager::FindOrCreate` 0x0071D6D0): an orphaned one is held again with its
    /// time left; none, a new idle one.
    pub(super) fn find_or_create(&mut self, ability: i32, tag: &str) {
        match self.find(ability, tag) {
            Some(at) => {
                let entry = &mut self.entries[at];
                if entry.standing == Standing::Orphaned {
                    entry.standing = Standing::Running;
                }
            }
            None => self.entries.push(CooldownEntry {
                ability,
                tag: tag.to_owned(),
                duration: 0.0,
                left: 0.0,
                fraction: 0.0,
                standing: Standing::Idle,
            }),
        }
    }

    /// The timer of a held ability started for `duration` seconds, a negative time taken as 0
    /// (`CooldownManager::SetCooldown` 0x0071D630); whether there was one. An orphaned timer is not started: the creature
    /// no longer holds its ability. A time of 0 still runs, and the next tick stops it.
    pub fn set(&mut self, ability: i32, tag: &str, duration: f32) -> bool {
        let Some(at) = self.find(ability, tag) else {
            return false;
        };
        let entry = &mut self.entries[at];
        if entry.standing == Standing::Orphaned {
            return false;
        }
        let duration = if duration < 0.0 { 0.0 } else { duration };
        entry.duration = duration;
        entry.left = duration;
        entry.fraction = 1.0;
        entry.standing = Standing::Running;
        true
    }

    /// One client update of the creature (`CooldownManager::Tick` 0x0071C840): `seconds` off each running timer, none
    /// below 0 and a NaN made 0, the fraction worked out again (0 for a timer of no duration); a timer at 0 stops, and an orphaned one goes.
    pub fn tick(&mut self, seconds: f32) {
        self.entries.retain_mut(|entry| {
            if entry.standing == Standing::Idle {
                return true;
            }
            // Below 0, at 0 or unordered (a NaN) gives 0 (`FCOM`, `TEST AH, 5`, `JP` at 0x0071C88C..0x0071C893).
            let after = entry.left - seconds;
            let left = if 0.0 < after { after } else { 0.0 };
            entry.left = left;
            entry.fraction = if 0.0 < entry.duration {
                left / entry.duration
            } else {
                0.0
            };
            if 0.0 < left {
                return true;
            }
            match entry.standing {
                Standing::Orphaned => false,
                _ => {
                    entry.standing = Standing::Idle;
                    true
                }
            }
        });
    }

    /// A test's timer already running, `left` of `duration` seconds left, for an ability held.
    #[cfg(test)]
    pub(crate) fn running(&mut self, ability: i32, tag: &str, left: f32, duration: f32) {
        self.find_or_create(ability, tag);
        if let Some(at) = self.find(ability, tag) {
            let entry = &mut self.entries[at];
            entry.duration = duration;
            entry.left = left;
            entry.fraction = left / duration;
            entry.standing = Standing::Running;
        }
    }

    /// The timer of an ability taken away let go (`CooldownManager::Remove` 0x0071C7E0): an idle one goes, a running one
    /// runs on orphaned.
    pub(super) fn forget(&mut self, ability: i32, tag: &str) {
        let Some(at) = self.find(ability, tag) else {
            return;
        };
        match self.entries[at].standing {
            Standing::Idle => {
                self.entries.remove(at);
            }
            Standing::Running => self.entries[at].standing = Standing::Orphaned,
            Standing::Orphaned => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Cooldowns, Standing};

    /// A timer's life, step by step, each step the case of a rule of `CooldownManager` (0x0071C250 `Find`, 0x0071D6D0
    /// `FindOrCreate`, 0x0071D630 `SetCooldown`, 0x0071C840 `Tick`, 0x0071C7E0 `Remove`): what is left after it, and
    /// the fraction left.
    #[test]
    fn a_timers_life() {
        let mut t = Cooldowns::default();
        let cases: &[(&str, &dyn Fn(&mut Cooldowns), f32, f32)] = &[
            (
                "never given: nothing is set",
                &|t| {
                    t.set(10, "", 6.0);
                },
                0.0,
                0.0,
            ),
            ("given: idle", &|t| t.find_or_create(10, ""), 0.0, 0.0),
            (
                "set: its time, the fraction 1",
                &|t| {
                    t.set(10, "", 6.0);
                },
                6.0,
                1.0,
            ),
            (
                "a tick: the time off, the fraction against the time set",
                &|t| t.tick(1.5),
                4.5,
                0.75,
            ),
            (
                "given again while held: as it was",
                &|t| t.find_or_create(10, ""),
                4.5,
                0.75,
            ),
            (
                "set anew: the new time",
                &|t| {
                    t.set(10, "", 8.0);
                },
                8.0,
                1.0,
            ),
            ("taken while running: still read", &|t| t.forget(10, ""), 8.0, 1.0),
            (
                "taken: not settable",
                &|t| {
                    t.set(10, "", 30.0);
                },
                8.0,
                1.0,
            ),
            (
                "given back running: its time kept",
                &|t| t.find_or_create(10, ""),
                8.0,
                1.0,
            ),
            ("run out: 0 and no further", &|t| t.tick(20.0), 0.0, 0.0),
            (
                "a negative time: 0",
                &|t| {
                    t.set(10, "", -3.0);
                },
                0.0,
                1.0,
            ),
            ("a time of 0 runs until the next tick", &|t| t.tick(0.1), 0.0, 0.0),
        ];
        for (case, step, left, fraction) in cases {
            step(&mut t);
            assert_eq!(t.remaining(10, ""), *left, "{case}");
            let found = t
                .entries()
                .iter()
                .find(|e| e.ability() == 10)
                .map_or(0.0, |e| e.fraction());
            assert_eq!(found, *fraction, "{case}");
        }
        t.forget(10, "");
        assert!(t.entries().is_empty(), "taken while idle: gone");
        t.find_or_create(10, "");
        t.set(10, "", 2.0);
        t.forget(10, "");
        t.tick(5.0);
        assert!(t.entries().is_empty(), "an orphan run out: gone");
        assert!(!t.set(10, "", 1.0));
    }

    /// `Find` (0x0071C250): the ability exactly and the tag without case; another tag is another timer. A NaN time is kept
    /// as it was set (0x0071D66E compares it with 0 and keeps it).
    #[test]
    fn a_timer_is_its_ability_and_its_tag() {
        let mut t = Cooldowns::default();
        t.find_or_create(20, "Ring");
        assert!(t.set(20, "RING", 4.0));
        assert_eq!(t.remaining(20, "ring"), 4.0);
        assert_eq!(t.remaining(20, ""), 0.0);
        assert_eq!(t.remaining(20, "amulet"), 0.0);
        assert_eq!(t.remaining(21, "ring"), 0.0);
        assert!(t.set(20, "ring", f32::NAN));
        assert!(t.remaining(20, "ring").is_nan());
        assert_eq!(t.entries()[0].standing(), Standing::Running);
    }
}
