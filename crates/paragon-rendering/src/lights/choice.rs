//! A group of held lights and how a choice fills it (`LightList::ChooseFor` 0x00463E40): which of a list's lights a
//! body holds, and how each fades in and out.
//!
//! A drawn thing holds up to its list's capacity of lights in a group, each in a slot with a fade: fading in, held, or
//! fading out. A choice, in order:
//! 1. ranks the list's lights for the body ([`ranked`]): a priority light first, then the lower version, then the
//!    higher score; the number of places the group may fill is the number of lights that score above 0, at most the
//!    capacity, so a lower-version light that scores nothing can take a place from a scoring one;
//! 2. at once (the state's first choice, or the scene's layout changed) or with a priority light first, empties the
//!    group; else runs its fades on by the frame's time, a fade-out that ends freeing its slot and a slot whose light
//!    left the scene dropping;
//! 3. keeps each slot whose light is among the places (one fading out turns back from the weight it had), and adds the
//!    newcomers while the group has room: a newcomer fades in only into a slot freed in this very choice, else it is
//!    held at once;
//! 4. turns every slot not kept to fading out, and orders the slots as the lights are ranked, which is the order of the
//!    shader's registers.
//!
//! So a group emptied at once or for a priority light is refilled at full weight. (The exe runs the fades once more at
//! the end of such a choice, 0x00464135; every slot is then held, and the run changes nothing.)
//!
//! A fade lasts a quarter of a second; a slot's weight is how far its fade has gone (`LightSlot::Weight` 0x0046A470).

use super::LightId;
use std::fmt;

mod slots;
use slots::Slots;

/// The largest group capacity used by the light manager.
pub(super) const MAX_GROUP_LIGHTS: usize = 3;

/// A slot's fade (`LightSlot` +0x8: 1 in, 2 held, 3 out).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fade {
    In,
    Held,
    Out,
}

/// A fade's length in seconds (`s_fadeOutSeconds`, 0x00AE7FE0).
pub const FADE_SECONDS: f32 = 0.25;
/// A weight's rate a second (`s_fadeRate`, 0x00BF29AC): a fade's length the other way up; the sun's share eases by it
/// too.
pub const FADE_RATE: f32 = 4.0;

/// A held light: which, its fade and how long that fade has run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    pub light: LightId,
    pub fade: Fade,
    time: f32,
    chosen: bool,
}

impl Slot {
    /// `LightSlot::Weight` (0x0046A470): the share of its light's colour the slot gives: rising over a fade in, 1 held,
    /// falling over a fade out.
    pub fn weight(&self) -> f32 {
        let gone = (self.time * FADE_RATE).min(1.0);
        match self.fade {
            Fade::In => gone,
            Fade::Held => 1.0,
            Fade::Out => 1.0 - gone,
        }
    }

    /// `LightSlot::SetFadeState` (0x0046A430): a fade turned the other way runs on from the weight it had reached (its
    /// time becomes a fade's length less what it had run); any other change starts from 0.
    fn turn(&mut self, fade: Fade) {
        self.time = if matches!((self.fade, fade), (Fade::Out, Fade::In) | (Fade::In, Fade::Out)) {
            FADE_SECONDS - self.time
        } else {
            0.0
        };
        self.fade = fade;
    }
}

/// A light of a list as one choice sees it: its rank keys and its score for the body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Candidate {
    pub light: LightId,
    pub priority: bool,
    pub version: u8,
    pub score: f32,
}

/// `LightList::LightBefore` (0x00461EB0): whether `a` ranks before `b`: a priority light before any other, then the
/// lower version, then the strictly higher score, so a NaN score ranks neither before nor after another.
pub fn ranks_before(a: &Candidate, b: &Candidate) -> bool {
    a.priority && !b.priority || a.priority == b.priority && (b.version, a.score) > (a.version, b.score)
}

/// The list's lights in the order a choice ranks them ([`ranks_before`]); lights that rank alike keep the list's order.
pub fn ranked(candidates: &[Candidate]) -> Vec<Candidate> {
    let mut sorted = candidates.to_vec();
    sorted.sort_by(order);
    sorted
}

/// [`ranks_before`] as an order for Rust's sorts. A NaN score (degenerate data: the exe's compare ranks it before
/// nothing and leaves it where the sort finds it) ranks after every score of its version, which keeps the order total.
fn order(a: &Candidate, b: &Candidate) -> std::cmp::Ordering {
    let score = |c: &Candidate| if c.score.is_nan() { f32::NEG_INFINITY } else { c.score };
    b.priority
        .cmp(&a.priority)
        .then(a.version.cmp(&b.version))
        .then(score(b).total_cmp(&score(a)))
}

/// How a choice treats the slots it finds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    /// Fades run by the frame's time.
    Fading,
    /// The state's first choice, or the scene's layout changed: the group is emptied and refilled at full weight.
    AtOnce,
}

/// A drawn thing's group of held lights (`LightGroup`, a vector of `LightSlot`s), held to its list's capacity.
#[derive(Clone, Default)]
pub struct LightGroup {
    slots: Slots,
}

impl fmt::Debug for LightGroup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LightGroup").field("slots", &self.slots()).finish()
    }
}

impl PartialEq for LightGroup {
    fn eq(&self, other: &Self) -> bool {
        self.slots() == other.slots()
    }
}

impl LightGroup {
    /// The held lights in register order.
    pub fn slots(&self) -> &[Slot] {
        self.slots.as_slice()
    }

    /// `LightGroup::AdvanceFades` (0x0046AD90): each fading slot's time runs on by `dt`; a fade that has passed its
    /// length, or any when `ended` says so, ends: a fade in becomes held, a fade out drops its slot (`RemoveSlot`
    /// 0x0046AD40). A slot whose light
    /// has left the scene (`alive` false) drops first, without fading. Returns how many fade-outs ended.
    pub fn advance_fades(&mut self, alive: impl Fn(LightId) -> bool, ended: bool, dt: f32) -> usize {
        let mut freed = 0;
        self.slots.retain_mut(|slot| {
            if !alive(slot.light) {
                return false;
            }
            if slot.fade == Fade::Held {
                return true;
            }
            slot.time += dt;
            if !(ended || FADE_SECONDS < slot.time) {
                return true;
            }
            if slot.fade == Fade::Out {
                freed += 1;
                return false;
            }
            slot.fade = Fade::Held;
            slot.time = 0.0;
            true
        });
        freed
    }

    /// `LightList::ChooseFor` (0x00463E40): the group refilled from `candidates` (every light of its list, scored for
    /// the body, in the list's order) up to `capacity`, as the module's head says. `alive` tells which lights are still
    /// in the scene; `dt` is the frame's time. Returns all candidates in rank order.
    pub fn choose(
        &mut self,
        candidates: &[Candidate],
        capacity: usize,
        pace: Pace,
        alive: impl Fn(LightId) -> bool,
        dt: f32,
    ) -> Vec<Candidate> {
        if candidates.is_empty() {
            self.slots.clear();
            return Vec::new();
        }
        let ranked = ranked(candidates);
        let places = candidates.iter().filter(|c| c.score > 0.0).count().min(capacity);
        let refill = refill_group(pace, ranked[0], ranked.len());
        self.update_slots(&ranked[..places], capacity, refill, alive, dt);
        self.sort_slots(|id| candidates.iter().find(|c| c.light == id).copied());
        ranked
    }

    /// Choose from a manager list, retaining only the ranked prefix and the scores of any previously held lights.
    /// When `need_second` is set, the second-ranked light is returned for the low-detail figure sun, even when it
    /// scores zero.
    pub(super) fn choose_scored(
        &mut self,
        mut candidates: impl Iterator<Item = Candidate>,
        capacity: usize,
        pace: Pace,
        need_second: bool,
        alive: impl Fn(LightId) -> bool,
        dt: f32,
    ) -> Option<LightId> {
        debug_assert!(capacity <= MAX_GROUP_LIGHTS && self.slots().len() <= MAX_GROUP_LIGHTS);
        let Some(first) = candidates.next() else {
            self.slots.clear();
            return None;
        };
        let limit = if need_second { capacity.max(2) } else { capacity.max(1) };
        let mut top = [first; MAX_GROUP_LIGHTS];
        let mut count = 1usize;
        let mut positive = usize::from(first.score > 0.0);
        let track_held = pace != Pace::AtOnce && !self.slots().is_empty();
        let mut held = [None; MAX_GROUP_LIGHTS];
        if track_held {
            for (slot, rank) in self.slots().iter().zip(&mut held) {
                if slot.light == first.light {
                    *rank = Some(first);
                }
            }
        }
        for candidate in candidates {
            if track_held {
                for (slot, rank) in self.slots().iter().zip(&mut held) {
                    if slot.light == candidate.light {
                        *rank = Some(candidate);
                    }
                }
            }
            // Insert after equal ranks to keep the list's order.
            if count < limit {
                let position = top[..count].partition_point(|other| !ranks_before(&candidate, other));
                top.copy_within(position..count, position + 1);
                top[position] = candidate;
            } else if ranks_before(&candidate, &top[limit - 1]) {
                let position = top[..limit - 1].partition_point(|other| !ranks_before(&candidate, other));
                top.copy_within(position..limit - 1, position + 1);
                top[position] = candidate;
            }
            positive += usize::from(candidate.score > 0.0);
            count += 1;
        }
        // Positive scores determine how many places to fill. A higher-ranked zero can still fill one.
        let places = &top[..positive.min(capacity)];
        self.update_slots(places, capacity, refill_group(pace, top[0], count), alive, dt);
        self.sort_slots(|id| {
            places
                .iter()
                .chain(held.iter().flatten())
                .find(|c| c.light == id)
                .copied()
        });
        (need_second && count > 1).then_some(top[1].light)
    }

    fn update_slots(
        &mut self,
        places: &[Candidate],
        capacity: usize,
        refill: bool,
        alive: impl Fn(LightId) -> bool,
        dt: f32,
    ) {
        let mut freed = 0;
        if refill {
            self.slots.clear();
        } else {
            freed = self.advance_fades(&alive, false, dt);
        }
        for slot in self.slots.as_mut_slice() {
            slot.chosen = false;
        }
        for candidate in places {
            if let Some(slot) = self
                .slots
                .as_mut_slice()
                .iter_mut()
                .find(|s| s.light == candidate.light)
            {
                slot.chosen = true;
                if slot.fade == Fade::Out {
                    slot.turn(Fade::In);
                }
            } else if self.slots().len() < capacity {
                // `LightGroup::AddLight` (0x0046B150) and `LightSlot::LightSlot` (0x0046B0E0): fading in only into a
                // slot freed by this choice's fades, else held at once, its time 0.
                let fade_in = freed > 0 && !refill;
                freed = freed.saturating_sub(1);
                self.slots.push(Slot {
                    light: candidate.light,
                    fade: if fade_in { Fade::In } else { Fade::Held },
                    time: 0.0,
                    chosen: true,
                });
            }
        }
        for slot in self.slots.as_mut_slice() {
            if !slot.chosen && slot.fade != Fade::Out {
                slot.turn(Fade::Out);
            }
        }
    }

    /// `LightGroup::Sort` (0x0046AE60): the slots in the lights' rank, the order of the registers.
    fn sort_slots(&mut self, rank: impl Fn(LightId) -> Option<Candidate>) {
        let slots = self.slots.as_mut_slice();
        let len = slots.len();
        if len <= 1 {
            return;
        }
        if len == 2 {
            if let (Some(a), Some(b)) = (rank(slots[0].light), rank(slots[1].light))
                && order(&a, &b) == std::cmp::Ordering::Greater
            {
                slots.swap(0, 1);
            }
            return;
        }
        if len <= MAX_GROUP_LIGHTS {
            let mut paired = [(slots[0], None); MAX_GROUP_LIGHTS];
            for (pair, &slot) in paired[..len].iter_mut().zip(slots.iter()) {
                *pair = (slot, rank(slot.light));
            }
            paired[..len].sort_by(|a, b| match (a.1, b.1) {
                (Some(a), Some(b)) => order(&a, &b),
                _ => std::cmp::Ordering::Equal,
            });
            for (slot, (sorted, _)) in slots.iter_mut().zip(paired[..len].iter()) {
                *slot = *sorted;
            }
            return;
        }
        slots.sort_by(|a, b| match (rank(a.light), rank(b.light)) {
            (Some(a), Some(b)) => order(&a, &b),
            _ => std::cmp::Ordering::Equal,
        });
    }
}

fn refill_group(pace: Pace, first: Candidate, count: usize) -> bool {
    // A list of one is not sorted, and its light's priority is not asked (0x00463FC0).
    pace == Pace::AtOnce || (count > 1 && first.priority)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(light: u64, priority: bool, version: u8, score: f32) -> Candidate {
        Candidate {
            light: LightId(light),
            priority,
            version,
            score,
        }
    }

    fn lights(group: &LightGroup) -> Vec<u64> {
        group.slots().iter().map(|s| s.light.0).collect()
    }

    /// `LightBefore` (0x00461EB0): a priority light before any other, an unmarked one never before a marked one; then
    /// the lower version; then the higher score; alike lights in a short list keep their order.
    #[test]
    fn the_rank_is_priority_then_version_then_score() {
        let cases = [
            (
                "priority over a better score",
                candidate(0, true, 1, 0.0),
                candidate(1, false, 0, 9.0),
                true,
            ),
            (
                "no priority under one",
                candidate(0, false, 0, 9.0),
                candidate(1, true, 1, 0.0),
                false,
            ),
            (
                "the lower version",
                candidate(0, false, 0, 1.0),
                candidate(1, false, 1, 9.0),
                true,
            ),
            (
                "the higher score",
                candidate(0, false, 0, 2.0),
                candidate(1, false, 0, 1.0),
                true,
            ),
        ];
        for (case, a, b, before) in cases {
            assert_eq!(ranks_before(&a, &b), before, "{case}");
        }
        let alike = [candidate(4, false, 0, 1.0), candidate(2, false, 0, 1.0)];
        let mut group = LightGroup::default();
        group.choose_scored(alike.into_iter(), 2, Pace::AtOnce, false, |_| true, 0.0);
        assert_eq!(lights(&group), [4, 2]);
    }

    /// LightBefore 0x00461EB0 uses a strict greater-than test at equal priority and version.
    #[test]
    fn unordered_scores_do_not_rank_before_each_other() {
        let numeric = candidate(0, false, 0, -1.0);
        let unordered = candidate(1, false, 0, f32::NAN);
        assert!(!ranks_before(&unordered, &numeric));
        assert!(!ranks_before(&numeric, &unordered));
    }

    /// `LightSlot::Weight` (0x0046A470) and `SetFadeState` (0x0046A430): the weight over each fade, and a fade turned
    /// the other way keeps its weight; held to out starts from 0.
    #[test]
    fn a_slots_weight_follows_its_fade() {
        let slot = |fade, time| Slot {
            light: LightId(0),
            fade,
            time,
            chosen: false,
        };
        let cases = [
            ("in, a tenth of a second", slot(Fade::In, 0.1), 0.4),
            ("in, past its length", slot(Fade::In, 0.5), 1.0),
            ("held", slot(Fade::Held, 0.3), 1.0),
            ("out, a tenth of a second", slot(Fade::Out, 0.1), 0.6),
            ("out, past its length", slot(Fade::Out, 0.5), 0.0),
        ];
        for (case, slot, weight) in cases {
            assert!((slot.weight() - weight).abs() < 1e-6, "{case}");
        }
        let mut turned = slot(Fade::Out, 0.1);
        turned.turn(Fade::In);
        assert!((turned.weight() - 0.6).abs() < 1e-6);
        let mut held = slot(Fade::Held, 0.2);
        held.turn(Fade::Out);
        assert_eq!(held.weight(), 1.0);
    }

    /// `AdvanceFades` (0x0046AD90): a fade ends only strictly past its length; an ended fade out drops and counts;
    /// `ended` ends every fade; a slot whose light is gone drops uncounted.
    #[test]
    fn the_fades_run_on_and_end_past_a_quarter_second() {
        let mut group = LightGroup::default();
        let alive = |_| true;
        group.choose_scored(
            [candidate(0, false, 0, 1.0)].into_iter(),
            1,
            Pace::AtOnce,
            false,
            alive,
            0.0,
        );
        group.choose_scored(
            [candidate(0, false, 0, 0.0)].into_iter(),
            1,
            Pace::Fading,
            false,
            alive,
            0.0,
        );
        assert_eq!(group.advance_fades(alive, false, 0.25), 0, "at its length: not ended");
        assert_eq!(group.advance_fades(alive, false, 0.001), 1);
        assert!(group.slots().is_empty());
        group.choose_scored(
            [candidate(0, false, 0, 1.0)].into_iter(),
            1,
            Pace::AtOnce,
            false,
            alive,
            0.0,
        );
        group.choose_scored(
            [candidate(0, false, 0, 0.0)].into_iter(),
            1,
            Pace::Fading,
            false,
            alive,
            0.0,
        );
        assert_eq!(group.advance_fades(alive, true, 0.0), 1, "ended at once");
        group.choose_scored(
            [candidate(0, false, 0, 1.0)].into_iter(),
            1,
            Pace::AtOnce,
            false,
            alive,
            0.0,
        );
        assert_eq!(
            group.advance_fades(|_| false, false, 0.0),
            0,
            "a light gone drops, uncounted"
        );
        assert!(group.slots().is_empty());
    }

    /// `ChooseFor` (0x00463E40): a NaN score takes no place; an empty list empties the group; a lone priority light
    /// does not empty the group (a list of one is not sorted), so a light fading out turns back in.
    #[test]
    fn a_choice_fills_the_places_in_rank_order() {
        let alive = |_| true;
        let mut group = LightGroup::default();
        let three = [
            candidate(0, false, 0, 1.0),
            candidate(1, false, 0, 3.0),
            candidate(2, false, 0, f32::NAN),
        ];
        group.choose_scored(three.into_iter(), 3, Pace::AtOnce, false, alive, 0.0);
        assert_eq!(lights(&group), [1, 0], "the NaN takes no place");
        group.choose_scored(std::iter::empty(), 3, Pace::Fading, false, alive, 0.0);
        assert!(group.slots().is_empty());
        group.choose_scored(
            [candidate(5, false, 0, 1.0)].into_iter(),
            1,
            Pace::AtOnce,
            false,
            alive,
            0.0,
        );
        group.choose_scored(
            [candidate(5, false, 0, 0.0)].into_iter(),
            1,
            Pace::Fading,
            false,
            alive,
            0.0,
        );
        group.choose_scored(
            [candidate(5, true, 0, 1.0)].into_iter(),
            1,
            Pace::Fading,
            false,
            alive,
            0.0,
        );
        assert_eq!(group.slots()[0].fade, Fade::In, "turned back, not refilled");
    }

    /// ChooseFor (0x00463E40) and ChooseForMoving (0x00464560) use the ranked prefix for slots
    /// and the second-ranked light for the low-detail sun, even at a capacity of one.
    #[test]
    fn ranked_lights_keep_their_slots_until_the_old_lights_fade() {
        use Fade::{Held, In, Out};
        let candidates: [Candidate; 64] = std::array::from_fn(|i| candidate(i as u64, false, 0, i as f32));
        let mut changed = candidates;
        changed[63].score = 0.0;
        changed[62].version = 1;
        changed[6].score = 70.0;
        let mut priority = changed;
        priority[29].priority = true;
        priority[29].score = 0.0;
        let mut group = LightGroup::default();
        let mut check = |list: &[Candidate], capacity, pace, dt, second, slots: &[(u64, Fade)]| {
            let sun = group.choose_scored(list.iter().copied(), capacity, pace, true, |_| true, dt);
            assert_eq!(sun.map(|id| id.0), second);
            assert_eq!(
                group.slots().iter().map(|s| (s.light.0, s.fade)).collect::<Vec<_>>(),
                slots
            );
        };
        check(
            &candidates,
            3,
            Pace::AtOnce,
            0.0,
            Some(62),
            &[(63, Held), (62, Held), (61, Held)],
        );
        check(
            &changed,
            3,
            Pace::Fading,
            0.0,
            Some(61),
            &[(61, Held), (63, Out), (62, Out)],
        );
        check(
            &changed,
            3,
            Pace::Fading,
            0.26,
            Some(61),
            &[(6, In), (61, Held), (60, In)],
        );
        check(
            &changed,
            1,
            Pace::Fading,
            0.0,
            Some(61),
            &[(6, In), (61, Out), (60, Out)],
        );
        check(&priority, 1, Pace::Fading, 0.0, Some(6), &[(29, Held)]);
        check(&priority[29..30], 0, Pace::Fading, 0.0, None, &[(29, Out)]);
        check(&priority[29..30], 1, Pace::Fading, 0.0, None, &[(29, Out)]);
        check(&[], 1, Pace::Fading, 0.0, None, &[]);
    }
}
