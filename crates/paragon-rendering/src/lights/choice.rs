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
/// lower version, then the higher score.
pub fn ranks_before(a: &Candidate, b: &Candidate) -> bool {
    order(a, b) == std::cmp::Ordering::Less
}

/// The list's lights in the order a choice ranks them ([`ranks_before`]); lights that rank alike keep the list's order.
pub fn ranked(candidates: &[Candidate]) -> Vec<Candidate> {
    let mut sorted = candidates.to_vec();
    sorted.sort_by(order);
    sorted
}

/// The rank as an order. A NaN score (degenerate data: the exe's compare ranks it before nothing and leaves it where
/// the sort finds it, an order of the renderer's own) ranks after every score of its version, which keeps the order
/// total.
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
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LightGroup {
    slots: Vec<Slot>,
}

impl LightGroup {
    /// The held lights in register order.
    pub fn slots(&self) -> &[Slot] {
        &self.slots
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
    /// in the scene; `dt` is the frame's time. Answers the candidates as the choice ranked them, the list's order the
    /// exe's sort leaves (`ChooseForMoving`'s low-detail sun reads it).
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
        let places = ranked.iter().filter(|c| c.score > 0.0).count().min(capacity);
        // A list of one is not sorted, and its light's priority is not asked (0x00463FC0).
        let refill = pace == Pace::AtOnce || (ranked.len() > 1 && ranked[0].priority);
        let mut freed = 0;
        if refill {
            self.slots.clear();
        } else {
            freed = self.advance_fades(&alive, false, dt);
        }
        for slot in &mut self.slots {
            slot.chosen = false;
        }
        for candidate in &ranked[..places] {
            if let Some(slot) = self.slots.iter_mut().find(|s| s.light == candidate.light) {
                slot.chosen = true;
                if slot.fade == Fade::Out {
                    slot.turn(Fade::In);
                }
            } else if self.slots.len() < capacity {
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
        for slot in &mut self.slots {
            if !slot.chosen && slot.fade != Fade::Out {
                slot.turn(Fade::Out);
            }
        }
        // `LightGroup::Sort` (0x0046AE60): the slots in the lights' rank, the order of the registers.
        let rank = |slot: &Slot| candidates.iter().find(|c| c.light == slot.light).copied();
        self.slots.sort_by(|a, b| match (rank(a), rank(b)) {
            (Some(a), Some(b)) => order(&a, &b),
            _ => std::cmp::Ordering::Equal,
        });
        ranked
    }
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
    /// the lower version; then the higher score; a NaN score after every score; alike lights keep the list's order.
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
            (
                "a NaN score after a score",
                candidate(0, false, 0, f32::NAN),
                candidate(1, false, 0, -1.0),
                false,
            ),
            (
                "a score before a NaN",
                candidate(0, false, 0, -1.0),
                candidate(1, false, 0, f32::NAN),
                true,
            ),
        ];
        for (case, a, b, before) in cases {
            assert_eq!(ranks_before(&a, &b), before, "{case}");
        }
        let alike = [candidate(4, false, 0, 1.0), candidate(2, false, 0, 1.0)];
        assert_eq!(ranked(&alike).iter().map(|c| c.light.0).collect::<Vec<_>>(), [4, 2]);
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
        group.choose(&[candidate(0, false, 0, 1.0)], 1, Pace::AtOnce, alive, 0.0);
        group.choose(&[candidate(0, false, 0, 0.0)], 1, Pace::Fading, alive, 0.0);
        assert_eq!(
            group.advance_fades(alive, false, FADE_SECONDS),
            0,
            "at its length: not ended"
        );
        assert_eq!(group.advance_fades(alive, false, 0.001), 1);
        assert!(group.slots().is_empty());
        group.choose(&[candidate(0, false, 0, 1.0)], 1, Pace::AtOnce, alive, 0.0);
        group.choose(&[candidate(0, false, 0, 0.0)], 1, Pace::Fading, alive, 0.0);
        assert_eq!(group.advance_fades(alive, true, 0.0), 1, "ended at once");
        group.choose(&[candidate(0, false, 0, 1.0)], 1, Pace::AtOnce, alive, 0.0);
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
        group.choose(&three, 3, Pace::AtOnce, alive, 0.0);
        assert_eq!(lights(&group), [1, 0], "the NaN takes no place");
        group.choose(&[], 3, Pace::Fading, alive, 0.0);
        assert!(group.slots().is_empty());
        group.choose(&[candidate(5, false, 0, 1.0)], 1, Pace::AtOnce, alive, 0.0);
        group.choose(&[candidate(5, false, 0, 0.0)], 1, Pace::Fading, alive, 0.0);
        group.choose(&[candidate(5, true, 0, 1.0)], 1, Pace::Fading, alive, 0.0);
        assert_eq!(group.slots()[0].fade, Fade::In, "turned back, not refilled");
    }
}
