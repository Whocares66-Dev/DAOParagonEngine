//! A light state's group of held lights and how `LightList::ChooseFor` (0x00463E40) fills it: the slots a state keeps
//! (`LightSlotVector`), each fading in over a quarter of a second when a light comes into reach and out when it leaves.
//!
//! The rules, each at the instruction that sets it:
//! - an empty candidate list clears the group at once (`ClearKeepStorage`, 0x00463E4F);
//! - the candidates are sorted by `LightBefore` (0x00461EB0): marked first (+0x194, a cutscene model's lamps), the lower
//!   version (+0x197), the higher score; the number with a score above 0 is counted over all of them (0x00463FF9), so a
//!   lower-version candidate that scores nothing can take a place a scoring one of a higher version would have had;
//! - the fades are advanced first (`AdvanceFades` 0x0046AD90, 0x00464058), unless the choice is forced (the layout
//!   changed) or the first sorted candidate is marked, when the group is cleared instead; a fade that ends there frees
//!   its slot, and the number freed is what lets newcomers fade in (0x0046411A): a newcomer fades in only for each slot
//!   freed this call, any other appears at full strength;
//! - the places taken are at most the capacity (`LightList` +0x4: three static lamps, two dynamic lights, one probe);
//!   a slot still chosen stays, one fading out turns to fade in (`SetFadeState` 0x0046A430); a slot not chosen turns to
//!   fade out (0x00464106);
//! - only a forced or marked choice advances the fades at its end (0x00464135).
//!
//! The order of the slots (`LightSlotVector::Sort` sorts the slot pointers by address, the default
//! comparison) is not a thing a player sees: the registers a state fills add their lights' colours.

/// A slot's fade, the engine's state 1, 2 and 3 (`LightSlot` +0x8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fade {
    In,
    Full,
    Out,
}

/// A fade's length, `s_fadeOutSeconds` (0x00AE7FE0, 0.25), and `SetFadeState`'s (0x00AE7FE8, the double 0.25).
pub const FADE_SECONDS: f32 = 0.25;
/// `s_fadeRate` (0x00BF29AC): a weight's rate a second.
pub const FADE_RATE: f32 = 4.0;

/// The light manager's layout stamp (`LightManagerDefault` +0xD4): `MarkLayoutChanged` (0x00461F60) raises it, and a light
/// state whose last-seen stamp differs chooses its lights and its sun share at once, with no fade (the `atOnce` of
/// `ChooseForMoving` 0x004645C8 and `ChooseForLevel` 0x0046434E). Only the cutscene player raises it: when a cut starts
/// playing (`CutscenePlayer::Update`, CALL 0x00461F60 at 0x007E429C) and at its teardown (`CutscenePlayer::Teardown`, CALL
/// 0x00461F60 at 0x007E1759).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayoutStamp(u32);

/// The stamp the light manager starts with (its constructor: `MOV EBX, 0x1` at 0x00464C15, stored at 0x00464D20).
pub const LAYOUT_STAMP_START: u32 = 1;
/// The stamp `MarkLayoutChanged` never takes: -1 becomes 1 (`CMP EAX, -0x1` at 0x00461F69, `MOV EAX, 0x1` at 0x00461F6E).
const LAYOUT_STAMP_SKIPPED: u32 = u32::MAX;

impl Default for LayoutStamp {
    fn default() -> Self {
        Self(LAYOUT_STAMP_START)
    }
}

impl LayoutStamp {
    /// `MarkLayoutChanged` (0x00461F60): the stamp plus one (0x00461F66), past -1 to 1.
    pub fn mark_layout_changed(&mut self) {
        self.0 = self.0.wrapping_add(1);
        if self.0 == LAYOUT_STAMP_SKIPPED {
            self.0 = LAYOUT_STAMP_START;
        }
    }
}

/// A light state's last-seen layout stamp (`LightState` +0x214), 0 when the state is made (`LightState` constructor: `XOR
/// EBX, EBX` at 0x0046C46E, stored at 0x0046C476), so a state's first choice is at once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SeenLayout(u32);

impl SeenLayout {
    /// Whether this choice is at once (the state's stamp against the manager's, 0x004645C8), the state then taking the
    /// manager's stamp (0x004648DF).
    pub fn at_once(&mut self, stamp: LayoutStamp) -> bool {
        let at_once = self.0 != stamp.0;
        self.0 = stamp.0;
        at_once
    }
}

/// A held light: what it is, its fade and the time that fade has run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    pub id: usize,
    pub fade: Fade,
    pub time: f32,
    chosen: bool,
}

impl Slot {
    /// `LightSlot::Weight` (0x0046A470): the share of its colour the light gives.
    pub fn weight(&self) -> f32 {
        match self.fade {
            Fade::In => (self.time * FADE_RATE).min(1.0),
            Fade::Full => 1.0,
            Fade::Out => 1.0 - (self.time * FADE_RATE).min(1.0),
        }
    }

    /// `LightSlot::SetFadeState` (0x0046A430): a fade turned the other way runs on from where the first had reached
    /// (the time becomes a quarter second less what it had run, not limited), any other change starts at 0.
    fn set_fade_state(&mut self, fade: Fade) {
        self.time = if matches!((self.fade, fade), (Fade::Out, Fade::In) | (Fade::In, Fade::Out)) {
            FADE_SECONDS - self.time
        } else {
            0.0
        };
        self.fade = fade;
    }
}

/// A candidate of a light list: its id, its `Version` (+0x197), its score for the body this frame (+0x184) and whether it
/// is marked (+0x194).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Candidate {
    pub id: usize,
    pub version: u8,
    pub score: f32,
    pub marked: bool,
}

/// A state's group of held lights (`LightList`'s slot vector).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LightGroup {
    capacity: usize,
    slots: Vec<Slot>,
}

impl LightGroup {
    /// An empty group of that capacity (`LightState::Reset` 0x0046A4E0 gives it).
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            slots: Vec::new(),
        }
    }

    pub fn slots(&self) -> &[Slot] {
        &self.slots
    }

    /// `LightList::AdvanceFades` (0x0046AD90): each fading slot's time runs on by the frame's `dt` (0x0046ADD5, a slot
    /// that is full is left, 0x0046ADF6; a group nothing re-chose is advanced by this alone, 0x0046ADE4); a fade in whose
    /// time is past a quarter second (strictly: 0x0046AE1D), or any when `force` (0x0046AE10), becomes full with its time 0
    /// (0x0046AE2A); a fade out that has, or any when `force`, drops its slot. Returns the number of slots dropped.
    pub fn advance_fades(&mut self, force: bool, dt: f32) -> usize {
        let before = self.slots.len();
        self.slots.retain_mut(|slot| {
            if slot.fade == Fade::Full {
                return true;
            }
            slot.time += dt;
            if force || FADE_SECONDS < slot.time {
                match slot.fade {
                    Fade::In => {
                        slot.fade = Fade::Full;
                        slot.time = 0.0;
                    }
                    Fade::Out => return false,
                    Fade::Full => {}
                }
            }
            true
        });
        before - self.slots.len()
    }

    /// `LightList::ChooseFor` (0x00463E40) over `candidates`, all of the list's lights with their scores for the body,
    /// in the list's order (an exact tie keeps it; the engine's std::sort leaves ties in an order of its own). `force` is
    /// the call's at-once flag, `dt` the frame's time.
    pub fn choose_for(&mut self, candidates: &[Candidate], force: bool, dt: f32) {
        if candidates.is_empty() {
            self.slots.clear();
            return;
        }
        let mut sorted = candidates.to_vec();
        sorted.sort_by(|a, b| {
            b.marked
                .cmp(&a.marked)
                .then(a.version.cmp(&b.version))
                .then(b.score.total_cmp(&a.score))
        });
        let scoring = sorted.iter().filter(|c| c.score > 0.0).count();
        let marked = sorted.len() > 1 && sorted[0].marked;
        let mut freed = 0;
        if marked || force {
            self.slots.clear();
        } else {
            freed = self.advance_fades(false, dt);
        }
        for slot in &mut self.slots {
            slot.chosen = false;
        }
        for candidate in sorted.iter().take(scoring.min(self.capacity)) {
            if let Some(slot) = self.slots.iter_mut().find(|s| s.id == candidate.id) {
                slot.chosen = true;
                if slot.fade == Fade::Out {
                    slot.set_fade_state(Fade::In);
                }
            } else if self.slots.len() < self.capacity {
                let fade = freed > 0 && !force && !marked;
                freed = freed.saturating_sub(1);
                self.slots.push(Slot {
                    id: candidate.id,
                    fade: if fade { Fade::In } else { Fade::Full },
                    time: 0.0,
                    chosen: true,
                });
            }
        }
        for slot in &mut self.slots {
            if !slot.chosen && slot.fade != Fade::Out {
                slot.set_fade_state(Fade::Out);
            }
        }
        if marked || force {
            self.advance_fades(force, dt);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `MarkLayoutChanged` (0x00461F60) makes every light state's next choice at once, a new state's first included, and
    /// only the one after it eases again.
    #[test]
    fn mark_layout_changed_0x00461f60_makes_the_next_choice_at_once() {
        let mut stamp = LayoutStamp::default();
        let mut seen = SeenLayout::default();
        assert!(
            seen.at_once(stamp),
            "a new state's first choice is at once (0x0046C476)"
        );
        assert!(!seen.at_once(stamp));
        stamp.mark_layout_changed();
        assert!(seen.at_once(stamp));
        assert!(!seen.at_once(stamp));
    }

    /// The stamp never takes -1 (0x00461F69): past it, it is 1 again.
    #[test]
    fn mark_layout_changed_0x00461f60_skips_minus_one() {
        let mut stamp = LayoutStamp(LAYOUT_STAMP_SKIPPED - 1);
        stamp.mark_layout_changed();
        assert_eq!(stamp, LayoutStamp(LAYOUT_STAMP_START));
    }
}
