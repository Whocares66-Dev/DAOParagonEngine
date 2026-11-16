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
//! - the places taken are at most the capacity (`LightList` +0x4, set by [`apply_quality`]: three static lamps, two dynamic
//!   lights, one probe; at graphics detail 0 one static lamp and no dynamic light);
//!   a slot still chosen stays, one fading out turns to fade in (`SetFadeState` 0x0046A430); a slot not chosen turns to
//!   fade out (0x00464106);
//! - the held slots are then ordered by their lights' `LightBefore` (`LightSlotVector::Sort` 0x0046AE60, at 0x004641D7),
//!   best first;
//! - only a forced or marked choice advances the fades at its end (0x00464135).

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

/// The lights a static list holds at most above graphics detail 0: `LEA EBX, [EDI + 0x1]` at 0x00462221, EDI being 2.
pub const STATIC_LIMIT: usize = 3;
/// The lights a dynamic list holds at most above graphics detail 0 (`MOV EDI, 0x2` at 0x0046221A).
pub const DYNAMIC_LIMIT: usize = 2;
/// A static list's limit at graphics detail 0 (`XOR EDI, EDI` then `LEA EBX, [EDI + 0x1]` at 0x00462226..0x00462228).
pub const LOW_DETAIL_STATIC_LIMIT: usize = 1;
/// A dynamic list's limit at graphics detail 0 (`XOR EDI, EDI` at 0x00462226): no dynamic light is held.
pub const LOW_DETAIL_DYNAMIC_LIMIT: usize = 0;
/// The probes and the ambient lights a list holds at most, whatever the detail (`PUSH 0x1` at 0x0046226B and 0x0046227A).
pub const ONE_LIMIT: usize = 1;

/// The capacity of each of the light manager's lists (`LightList` +0x4), the level's (`ChooseForLevel` 0x00464310) and the
/// moving objects' (`ChooseForMoving` 0x00464560) alike: what `LightManagerDefault::ApplyQuality` sets. `ChooseFor`
/// (0x00463E40) holds a group to its list's limit ([`LightGroup::new`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LightLimits {
    /// The static lamps' lists: the level's +0x24 and the figures' +0x6C.
    pub statics: usize,
    /// The dynamic (effect) lights' lists: the level's +0xC and the figures' +0x84.
    pub dynamic: usize,
    /// The probes' list (+0x3C).
    pub probes: usize,
    /// The ambient lights' list (+0x54).
    pub ambient: usize,
}

/// `LightManagerDefault::ApplyQuality` (0x00462210): each list's limit by the graphics detail (`g_graphicsDetailLevel`
/// 0x00BF22C8, `CMP ..., 0x0` at 0x00462210): at 0 one static lamp and no dynamic light, else three and two; one probe and
/// one ambient light at any detail. The comparator it hands each list with the limit is `ScoreGreater` (0x004621D0) for all.
pub fn apply_quality(detail: i32) -> LightLimits {
    let (statics, dynamic) = if detail == 0 {
        (LOW_DETAIL_STATIC_LIMIT, LOW_DETAIL_DYNAMIC_LIMIT)
    } else {
        (STATIC_LIMIT, DYNAMIC_LIMIT)
    };
    LightLimits {
        statics,
        dynamic,
        probes: ONE_LIMIT,
        ambient: ONE_LIMIT,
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

/// The light manager's lights stamp (`LightManagerDefault` +0xD0): `MarkChanged` (0x00461F40) raises it where lights are
/// added to the scene or taken from it (`AddLights` 0x00464E30, `RemoveLights` 0x00465190), and a level object's state whose
/// last-seen stamp differs chooses its static lamps, probe and ambient light afresh (`ChooseForLevel` 0x00464411).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LightsStamp(u32);

impl Default for LightsStamp {
    /// The constructor's 1 (`MOV dword ptr [ESI + 0xd0], EBX` at 0x00464D1A, EBX 1).
    fn default() -> Self {
        Self(LAYOUT_STAMP_START)
    }
}

impl LightsStamp {
    /// `MarkChanged` (0x00461F40): the stamp plus one (0x00461F4B), but a stamp of -1 becomes 1 (`CMP EAX, -0x1` / `JNC`
    /// at 0x00461F46, 0x00461F55). Unlike `MarkLayoutChanged` the test is before the add, so -1 itself is taken once.
    pub fn mark_changed(&mut self) {
        self.0 = match self.0.checked_add(1) {
            Some(next) => next,
            None => LAYOUT_STAMP_START,
        };
    }
}

/// A light state's last-seen lights stamp (`LightState` +0x210), 0 when the state is made (0x0046C470).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SeenLights(u32);

impl SeenLights {
    /// Whether the manager's lights changed since the state last chose (`CMP ECX, [ESI + 0xd0]` at 0x00464417).
    pub fn changed(self, stamp: LightsStamp) -> bool {
        self.0 != stamp.0
    }

    /// The state takes the manager's stamp (0x00464534).
    pub fn see(&mut self, stamp: LightsStamp) {
        self.0 = stamp.0;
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

/// A light list's lights as `LightList::ChooseFor` (0x00463E40) leaves them for a body: sorted by `LightBefore`
/// (0x00461EB0, the `std::sort` at 0x00463FCC over the list's own vector, +0xC to +0x10): marked first, the lower version,
/// the higher score, an exact tie keeping the order given. The list stays so sorted after the call, which is the order
/// `ChooseForMoving` (0x00464560) reads its second light from at 0x0046477A.
pub fn light_before_order(candidates: &[Candidate]) -> Vec<Candidate> {
    let mut sorted = candidates.to_vec();
    sorted.sort_by(|a, b| {
        b.marked
            .cmp(&a.marked)
            .then(a.version.cmp(&b.version))
            .then(b.score.total_cmp(&a.score))
    });
    sorted
}

/// A state's group of held lights (`LightList`'s slot vector).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LightGroup {
    capacity: usize,
    slots: Vec<Slot>,
}

impl LightGroup {
    /// An empty group held to that capacity: its list's limit (`LightList` +0x4, [`apply_quality`]).
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            slots: Vec::new(),
        }
    }

    /// `LightList::SetLimits` (0x00461F10, its store at 0x00461F18), as `ApplyQuality` (0x00462210) calls it again for a
    /// scene's lists where the graphics detail changes (`ApplySceneLightQuality` 0x005272F0): the limit the next
    /// [`Self::choose_for`] holds the group to (it reads the list's +0x4 each call, 0x00464035 and 0x00464110). The held
    /// slots are left: one past a lowered limit is no longer chosen and fades out there.
    pub fn set_limits(&mut self, capacity: usize) {
        self.capacity = capacity;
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
        let sorted = light_before_order(candidates);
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
                // `LightSlotVector::AddLight` (0x0046B150) through `LightSlot::LightSlot` (0x0046B0E0): the light held
                // by id (its weak `SafePointer`), the time 0 (0x0046B127), the chosen flag at +0x10 (0x0046B130) and the
                // fade 2 - fadingIn (0x0046B12E..0x0046B13A): state 1 (in) when fading in, else 2 (full).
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
        self.sort(candidates); // CALL 0x0046AE60 at 0x004641D7, the group holding more than one slot (0x004641D3)
        if marked || force {
            self.advance_fades(force, dt);
        }
    }

    /// `LightSlotVector::Sort` (0x0046AE60): the held slots ordered by their lights' [`light_before`], with the
    /// `std::sort` (0x0046AC50) it calls. A group is at most three slots ([`apply_quality`]), never past the sort's 32
    /// (`CMP EAX, 0x20` at 0x0046AC66), so it is always the insertion sort (0x0046AAA0): each slot in turn goes to the
    /// front when its light is before the first's (0x0046AADF), else back past each slot its light is before
    /// (0x0046AB28, 0x0046AB52), so of lights neither before the other the earlier slot stays first. A slot's light is
    /// its candidate here (`SafePointer::Get` 0x004621C0, its +0x18): every light of the list is a candidate.
    fn sort(&mut self, candidates: &[Candidate]) {
        let light = |slot: &Slot| candidates.iter().find(|c| c.id == slot.id);
        let before = |a: &Slot, b: &Slot| match (light(a), light(b)) {
            (Some(a), Some(b)) => light_before(a, b),
            _ => false,
        };
        for i in 1..self.slots.len() {
            if before(&self.slots[i], &self.slots[0]) {
                self.slots[..=i].rotate_right(1);
                continue;
            }
            let mut j = i;
            while before(&self.slots[i], &self.slots[j - 1]) {
                j -= 1;
            }
            self.slots[j..=i].rotate_right(1);
        }
    }
}

/// `LightList::LightBefore` (0x00461EB0): whether light `a` goes before `b`. A marked light (+0x194) before an unmarked
/// one (0x00461EC1..0x00461ECA), an unmarked never before a marked (0x00461EDB); else the lower `Version` (+0x197,
/// 0x00461EEB), and of the same the higher score (+0x184, 0x00461EFB: false where either is NaN).
pub fn light_before(a: &Candidate, b: &Candidate) -> bool {
    if a.marked && !b.marked {
        return true;
    }
    if !a.marked && b.marked {
        return false;
    }
    a.version < b.version || (a.version == b.version && b.score < a.score)
}

/// The light subset a cut actor's model holds, which `LightSubsetOf` (0x004622C0) gives a figure while the manager's switch is on and which
/// only `Actor::SetModelPlace` (0x007CF450) sets for the actor: the walk grid's subset of the cell it places the actor in
/// (`Pathfinding::World::GetCellData` 0x00A46870's last out parameter, -1 where there is no cell, the local at 0x007CF450's start), but
/// only while the cut's `CutsceneLightOcclusion` (the player's +0x28, the byte `SetModelPlace` loads at 0x007CF47A) is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CutActorSubset {
    /// The subset index the actor's model holds, None while the cut has set none (the model's own, from where it stands, applies).
    pub held: Option<i32>,
    /// The cell's subset the actor last placed its model in (`Actor` +0x514), `0xFFFFFFFE` from the constructor (0x007DFC60).
    cache: i32,
}

/// The value of `Actor` +0x514 the constructor stores (0x007DFC60), different from any cell's subset (-1 or an index).
pub const ACTOR_SUBSET_CACHE_START: i32 = -2;
/// The subset `SetModelPlace` takes where `GetCellData` finds no cell (its local at ESP + 0x18, stored as -1 at 0x007CF48B).
pub const NO_CELL_SUBSET: i32 = -1;

impl Default for CutActorSubset {
    fn default() -> Self {
        Self {
            held: None,
            cache: ACTOR_SUBSET_CACHE_START,
        }
    }
}

impl CutActorSubset {
    /// `Actor::SetModelPlace` (0x007CF450), the subset's part, for the cell the new place is in (`cell` None where `GetCellData` finds
    /// none). An actor that drives an area's creature (`mapped`, +0x1C0 not -1: the `CMP` at 0x007CF4EF) gives it the cell's index
    /// whenever the cut's light occlusion is on (the test at 0x007CF524, then `CCCreature::SetLightSubsetIndex` 0x0069E550, which keeps the creature's own index when
    /// it is the same). An actor with a model of its own (the first branch) gives it the index only where the cell was found, differs
    /// from the cache and the occlusion is on (`bVar7` and `cVar4`, the tests at 0x007CF4F6..0x007CF50B and 0x007CF549), and the cache
    /// then takes it (0x007CF5CA).
    ///
    /// The slot behind the index is the model's +0x38 (`AnimBase::SetFlaggedMeshValue` 0x00A61920, `AnimBaseWield`'s 0x00A67180 for a
    /// wielding model), which writes the index into each mesh the model has that is flagged for it (the mesh's +0x24 bit 0x4000, or any
    /// mesh while the model's state bit 16 is set, `AnimBase::SetMeshes28` 0x00A61500) and answers whether it wrote one.
    /// INFERRED: the cut actor's model has a mesh flagged for the subset (the tests at 0x00A61571 and 0x00A615CC), so the slot answers true and the cache takes the index.
    pub fn set_model_place(&mut self, mapped: bool, occlusion: bool, cell: Option<i32>) {
        let index = cell.unwrap_or(NO_CELL_SUBSET);
        if mapped {
            if occlusion {
                self.held = Some(index);
            }
            return;
        }
        if occlusion && cell.is_some() && index != self.cache {
            self.held = Some(index);
            self.cache = index;
        }
    }
}

/// The ambient light a flagged object takes, from the level's ambient lights (one per room layout): `ChooseForLevel`
/// (0x00464310) asks the whole list, which scores each by the mean of |r|, |g|, |b| (`ObjectNodeAmbientLight::Score`,
/// 0x0053D040; alpha left out), drops the scores not above 0 and keeps the best up to the group's capacity, 1
/// (`ApplyQuality`, 0x00462210). The candidates are sorted by `LightBefore` (0x00461EB0, a strict order: the score, among other
/// keys) with MSVC's `std::sort` that `LightList::ChooseFor` (0x00463E40) calls: a list of 32 or fewer (`cmp eax, 0x20` in the
/// sort) goes to its insertion sort, which moves an element only past a strictly worse one, so of equal scores the first in the
/// list's order stays.
/// A list over 32 takes the introsort's partitions, whose order among equals is not kept here.
pub fn best_ambient(lights: impl IntoIterator<Item = [f32; 3]>) -> Option<[f32; 3]> {
    let mut best: Option<(f32, [f32; 3])> = None;
    for colour in lights {
        let score = (colour[0].abs() + colour[1].abs() + colour[2].abs()) / 3.0;
        if score > 0.0 && best.is_none_or(|(b, _)| score > b) {
            best = Some((score, colour));
        }
    }
    best.map(|(_, c)| c)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `ApplyQuality` (0x00462210): at graphics detail 0 (0x00462224 falls through to `XOR EDI, EDI` at 0x00462226) a static
    /// list holds one lamp and a dynamic list none.
    #[test]
    fn apply_quality_0x00462210_detail_zero_holds_one_static_lamp_and_no_dynamic_light() {
        let limits = apply_quality(0);
        assert_eq!(limits.statics, LOW_DETAIL_STATIC_LIMIT);
        assert_eq!(limits.dynamic, LOW_DETAIL_DYNAMIC_LIMIT);
        assert_eq!((limits.statics, limits.dynamic), (1, 0));
    }

    /// 0x00462210: any detail but 0 (the only test is `CMP ..., 0x0`, `JNZ` at 0x00462224) keeps EDI 2 and EBX 3: three
    /// static lamps, two dynamic lights, a value past 3 or below 0 too.
    #[test]
    fn apply_quality_0x00462210_any_other_detail_holds_three_static_and_two_dynamic() {
        for detail in [1, 2, 3, 4, -1] {
            let limits = apply_quality(detail);
            assert_eq!(limits.statics, STATIC_LIMIT, "detail {detail}");
            assert_eq!(limits.dynamic, DYNAMIC_LIMIT, "detail {detail}");
            assert_eq!((limits.statics, limits.dynamic), (3, 2), "detail {detail}");
        }
    }

    /// 0x00462210: the probes' (+0x3C) and the ambient (+0x54) lists take 1 whatever the detail (`PUSH 0x1` at 0x0046226B and
    /// 0x0046227A).
    #[test]
    fn apply_quality_0x00462210_one_probe_and_one_ambient_at_every_detail() {
        for detail in [0, 1, 2, 3] {
            let limits = apply_quality(detail);
            assert_eq!(
                (limits.probes, limits.ambient),
                (ONE_LIMIT, ONE_LIMIT),
                "detail {detail}"
            );
            assert_eq!((limits.probes, limits.ambient), (1, 1), "detail {detail}");
        }
    }

    /// 0x0046222B..0x00462261: the level's static list (+0x24) and the figures' (+0x6C) both take EBX, so a level prop's choice
    /// (`light_choice::choose`, ChooseForLevel) and a figure's group (ChooseForMoving) hold as many lamps at a detail.
    #[test]
    fn apply_quality_0x00462210_the_levels_and_the_figures_lists_share_a_limit() {
        use crate::math::Vec3;
        use crate::rendering::light_choice::{PointLightNode, choose};
        struct Lamp(f32);
        impl PointLightNode for Lamp {
            fn position(&self) -> Vec3 {
                Vec3::new(self.0, 0.0, 0.0)
            }
            fn reach(&self) -> f32 {
                10.0
            }
            fn version(&self) -> u8 {
                0
            }
            fn color(&self) -> Vec3 {
                Vec3::new(1.0, 1.0, 1.0)
            }
            fn intensity(&self) -> f32 {
                1.0
            }
            fn room(&self) -> Option<i32> {
                None
            }
        }
        let lamps: Vec<Lamp> = (0..5).map(|i| Lamp(i as f32)).collect();
        let no_lists = |_: i32| -> Option<&'static [i32]> { None };
        for detail in [0, 1, 3] {
            let limits = apply_quality(detail);
            let level = choose(&lamps, no_lists, Vec3::ZERO, 0.0, None, limits.statics);
            let mut figure = LightGroup::new(limits.statics);
            figure.choose_for(
                &crate::rendering::light_choice::candidates(&lamps, no_lists, Vec3::ZERO, 0.0, None),
                true,
                0.0,
            );
            assert_eq!(level.len(), limits.statics, "detail {detail}");
            assert_eq!(figure.slots().len(), level.len(), "detail {detail}");
        }
    }

    /// `ChooseFor` (0x00463E40) holds a group to its list's limit (+0x4, read at 0x00464035 and 0x00464110), which ApplyQuality
    /// sets: at detail 0 a static group takes only the best of three scoring lamps and a dynamic group none; above it three
    /// and two.
    #[test]
    fn apply_quality_0x00462210_choose_for_holds_a_group_to_the_limit() {
        let three = [lamp(0, 0, 3.0), lamp(1, 0, 2.0), lamp(2, 0, 1.0)];
        let low = apply_quality(0);
        let mut statics = LightGroup::new(low.statics);
        statics.choose_for(&three, true, 0.0);
        assert_eq!(ids(&statics), [0]);
        let mut dynamic = LightGroup::new(low.dynamic);
        dynamic.choose_for(&three, true, 0.0);
        assert!(dynamic.slots().is_empty());
        let full = apply_quality(1);
        let mut statics = LightGroup::new(full.statics);
        statics.choose_for(&three, true, 0.0);
        assert_eq!(ids(&statics), [0, 1, 2]);
        let mut dynamic = LightGroup::new(full.dynamic);
        dynamic.choose_for(&three, true, 0.0);
        assert_eq!(ids(&dynamic), [0, 1]);
    }

    /// `ObjectNodeAmbientLight::Score` (0x0053D040): the mean of |r|, |g| and |b| (divided by 3.0, 0x0053D088), not the
    /// brightest channel: a grey of 0.2 (mean 0.2) beats a red of 0.5 (mean 1/6), and a red of 0.3 (mean 0.1) beats a dimmer
    /// mix (mean 1/12).
    #[test]
    fn score_0x0053d040_is_the_mean_of_the_channels() {
        assert_eq!(best_ambient([[0.5, 0.0, 0.0], [0.2, 0.2, 0.2]]), Some([0.2, 0.2, 0.2]));
        assert_eq!(best_ambient([[0.1, 0.1, 0.05], [0.3, 0.0, 0.0]]), Some([0.3, 0.0, 0.0]));
    }

    /// 0x0053D05E..0x0053D07A: only the colour's first three floats are read, so a light is scored by its rgb alone; the
    /// choice takes rgb triples and a light's alpha has no say in it.
    #[test]
    fn score_0x0053d040_reads_no_alpha() {
        let chooser: fn(Vec<[f32; 3]>) -> Option<[f32; 3]> = best_ambient;
        assert_eq!(chooser(vec![[0.0, 0.0, 0.0], [0.0, 0.0, 0.3]]), Some([0.0, 0.0, 0.3]));
    }

    /// 0x0053D062..0x0053D07E (`FABS`): a negative channel counts by its size, so a colour of (-0.3, 0, 0) scores above 0, is
    /// chosen alone and beats a dimmer positive one.
    #[test]
    fn score_0x0053d040_a_negative_channel_counts_by_its_size() {
        assert_eq!(best_ambient([[-0.3, 0.0, 0.0]]), Some([-0.3, 0.0, 0.0]));
        assert_eq!(
            best_ambient([[0.2, 0.0, 0.0], [-0.3, 0.0, 0.0]]),
            Some([-0.3, 0.0, 0.0])
        );
    }

    /// 0x0053D040 reads none of its four arguments (the body's place, size and rooms): the level's best ambient light is
    /// every flagged body's, whatever its room.
    /// 0x00462210 called again on a live manager (`ApplySceneLightQuality` 0x005272F0): `SetLimits` (0x00461F10) stores the
    /// new limit only (0x00461F18), the held lights are left. The next `ChooseFor` (0x00463E40) reads it (0x00464035): a
    /// light past a lowered limit is not chosen and turns to fade out (0x00464106), its slot dropped once the fade ends;
    /// a raised limit lets the others in again (0x00464110).
    #[test]
    fn apply_quality_0x00462210_applied_again_holds_the_next_choice_to_the_new_limit() {
        let three = [lamp(0, 0, 3.0), lamp(1, 0, 2.0), lamp(2, 0, 1.0)];
        let mut statics = LightGroup::new(apply_quality(3).statics);
        statics.choose_for(&three, true, 0.0);
        assert_eq!(ids(&statics), [0, 1, 2]);

        statics.set_limits(apply_quality(0).statics);
        assert_eq!(ids(&statics), [0, 1, 2], "setting the limit drops no held light");
        statics.choose_for(&three, false, 0.0);
        let fade_of = |group: &LightGroup, id: usize| group.slots().iter().find(|s| s.id == id).map(|s| s.fade);
        assert_eq!(fade_of(&statics, 0), Some(Fade::Full));
        assert_eq!(fade_of(&statics, 1), Some(Fade::Out));
        assert_eq!(fade_of(&statics, 2), Some(Fade::Out));
        statics.choose_for(&three, false, FADE_SECONDS * 2.0);
        assert_eq!(ids(&statics), [0]);

        statics.set_limits(apply_quality(3).statics);
        statics.choose_for(&three, false, 0.0);
        assert_eq!(ids(&statics), [0, 1, 2]);
    }

    /// SetGraphicsDetailLevel 0x00458EB0: the graphics object's slot +0x14 (0x00458FF4, `ApplyLightQuality` 0x00528450)
    /// runs after the level's store (0x00458ED3), so the lists' limits are the applied level's: one static lamp and no
    /// dynamic light once the level is 0, three and two at any other.
    #[test]
    fn set_graphics_detail_level_0x00458eb0_applies_the_light_limits_of_the_level_stored() {
        let mut maps = crate::rendering::shadow_maps::ShadowMaps::at_start(&Default::default());
        for level in [3, 0, 1, 2, 0] {
            maps.set_graphics_detail_level(level);
            let limits = apply_quality(maps.detail());
            let want = if level == 0 {
                (LOW_DETAIL_STATIC_LIMIT, LOW_DETAIL_DYNAMIC_LIMIT)
            } else {
                (STATIC_LIMIT, DYNAMIC_LIMIT)
            };
            assert_eq!((limits.statics, limits.dynamic), want, "level {level}");
            assert_eq!((limits.probes, limits.ambient), (ONE_LIMIT, ONE_LIMIT), "level {level}");
        }
    }

    #[test]
    fn the_brightest_ambient_light_is_the_levels_whatever_its_room() {
        let dim = [0.1, 0.1, 0.1];
        let bright = [0.3, 0.2, 0.1];
        assert_eq!(best_ambient([dim, bright, dim]), Some(bright));
    }

    #[test]
    fn a_black_light_is_never_chosen_and_a_tie_keeps_the_first() {
        assert_eq!(best_ambient([[0.0; 3]]), None);
        let (a, b) = ([0.3, 0.0, 0.0], [0.0, 0.3, 0.0]);
        assert_eq!(best_ambient([a, b]), Some(a));
    }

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

    /// ChooseForMoving 0x00464560: the choice is at once when the state's stamp (+0x214) is not the manager's (+0xD4,
    /// SETNZ 0x004645D5), and the state takes the manager's (0x004648DF), so the next under the same stamp is not; a new
    /// state's 0 (0x0046C476) is not the manager's first stamp.
    #[test]
    fn choose_for_moving_0x00464560_a_stamp_not_seen_chooses_at_once_and_is_then_seen() {
        let stamp = LayoutStamp::default();
        let mut seen = SeenLayout::default();
        assert!(seen.at_once(stamp));
        assert!(!seen.at_once(stamp));
        assert!(!seen.at_once(stamp));
        let mut changed = stamp;
        changed.mark_layout_changed();
        assert!(seen.at_once(changed));
        // Any difference, not only a later stamp: back to the first is at once too.
        assert!(seen.at_once(stamp));
        assert!(!seen.at_once(stamp));
    }

    /// ChooseFor 0x00463E40 leaves the list sorted by LightBefore (the sort at 0x00463FCC is over the list's own vector),
    /// every light kept, the ones scoring nothing after the scoring ones of their mark and version.
    #[test]
    fn choose_for_0x00463e40_leaves_the_whole_list_in_light_before_order() {
        let list = [
            lamp(0, 1, 9.0),
            lamp(1, 0, 0.0),
            lamp(2, 0, 2.0),
            marked_lamp(3, 2, 0.5),
            lamp(4, 0, 5.0),
        ];
        let order: Vec<usize> = light_before_order(&list).iter().map(|c| c.id).collect();
        assert_eq!(order, [3, 4, 2, 1, 0]);
    }

    /// `MarkChanged` (0x00461F40) tests before it adds (0x00461F46): -2 goes to -1, and -1 to 1. The manager starts at 1
    /// (0x00464D1A) and a state at 0 (0x0046C470), so a new state has not seen the first stamp; once seen, a raise is
    /// not seen.
    #[test]
    fn mark_changed_0x00461f40_reaches_minus_one_then_one() {
        let mut stamp = LightsStamp(u32::MAX - 1);
        stamp.mark_changed();
        assert_eq!(stamp, LightsStamp(u32::MAX));
        stamp.mark_changed();
        assert_eq!(stamp, LightsStamp(LAYOUT_STAMP_START));
        let mut seen = SeenLights::default();
        let start = LightsStamp::default();
        assert_eq!(start, LightsStamp(1));
        assert!(seen.changed(start));
        seen.see(start);
        assert!(!seen.changed(start));
        let mut raised = start;
        raised.mark_changed();
        assert!(seen.changed(raised));
    }

    /// The stamp never takes -1 (0x00461F69): past it, it is 1 again.
    #[test]
    fn mark_layout_changed_0x00461f60_skips_minus_one() {
        let mut stamp = LayoutStamp(LAYOUT_STAMP_SKIPPED - 1);
        stamp.mark_layout_changed();
        assert_eq!(stamp, LayoutStamp(LAYOUT_STAMP_START));
    }

    /// `SetModelPlace` (0x007CF450): a creature-driving actor (+0x1C0 not -1) gives its creature the cell's subset while the cut's
    /// light occlusion is on (0x007CF524, `SetLightSubsetIndex` CALL 0x007CF532), each time, with no cache to stop it.
    #[test]
    fn set_model_place_0x007cf450_gives_a_creature_the_cells_subset_while_occlusion_is_on() {
        let mut creature = CutActorSubset::default();
        creature.set_model_place(true, true, Some(3));
        assert_eq!(creature.held, Some(3));
        creature.set_model_place(true, true, Some(5));
        assert_eq!(creature.held, Some(5));
        creature.held = None;
        creature.set_model_place(true, true, Some(5));
        assert_eq!(
            creature.held,
            Some(5),
            "the same subset again is set again: the creature's branch keeps no cache"
        );
    }

    /// 0x007CF48B: a creature-driving actor placed where no cell is found gives its creature -1, the local's start, while
    /// occlusion is on.
    #[test]
    fn set_model_place_0x007cf450_gives_a_creature_minus_one_where_no_cell_is_found() {
        let mut creature = CutActorSubset::default();
        creature.set_model_place(true, true, None);
        assert_eq!(creature.held, Some(NO_CELL_SUBSET));
        let mut placed = CutActorSubset::default();
        placed.set_model_place(true, true, Some(3));
        placed.set_model_place(true, true, None);
        assert_eq!(placed.held, Some(NO_CELL_SUBSET), "a held subset is replaced by -1");
    }

    /// 0x007CF493, 0x007CF529, 0x007CF575, 0x007CF5A7: with the cut's light occlusion off no actor's subset is set, the
    /// creature's or the model's, whatever cell it stands in.
    #[test]
    fn set_model_place_0x007cf450_sets_no_subset_while_occlusion_is_off() {
        for mapped in [true, false] {
            let mut actor = CutActorSubset::default();
            actor.set_model_place(mapped, false, Some(3));
            actor.set_model_place(mapped, false, None);
            assert_eq!(actor.held, None, "mapped {mapped}");
            actor.set_model_place(mapped, true, Some(3));
            actor.set_model_place(mapped, false, Some(4));
            assert_eq!(
                actor.held,
                Some(3),
                "mapped {mapped}: off keeps what an earlier placement set"
            );
        }
    }

    /// 0x007CF4E6, 0x007CF5CA: an actor with a model of its own gives it a found cell's subset that differs from its cache,
    /// and the cache takes it; the first placement differs from the constructor's -2 (0x007DFC60), even a cell's -1.
    #[test]
    fn set_model_place_0x007cf450_gives_a_model_a_found_cells_subset_that_differs_from_its_cache() {
        let mut model = CutActorSubset::default();
        model.set_model_place(false, true, Some(3));
        assert_eq!(model.held, Some(3));
        model.set_model_place(false, true, Some(4));
        assert_eq!(model.held, Some(4));
        let mut fresh = CutActorSubset::default();
        fresh.set_model_place(false, true, Some(NO_CELL_SUBSET));
        assert_eq!(
            fresh.held,
            Some(NO_CELL_SUBSET),
            "a found cell without a subset differs from the start's -2"
        );
    }

    /// 0x007CF5AE, 0x007CF57C: a model placed again in a cell of its cached subset is not set again; the cache is the last set
    /// one, so a third cell back to the first sets it again.
    #[test]
    fn set_model_place_0x007cf450_does_not_set_a_models_cached_subset_again() {
        let mut model = CutActorSubset::default();
        model.set_model_place(false, true, Some(3));
        model.held = None;
        model.set_model_place(false, true, Some(3));
        assert_eq!(model.held, None, "the cached subset: not set");
        model.set_model_place(false, true, Some(4));
        model.held = None;
        model.set_model_place(false, true, Some(3));
        assert_eq!(model.held, Some(3), "the cache moved on to 4");
    }

    /// 0x007CF4DA, 0x007CF4C5: a model's actor placed where no cell is found keeps its subset and its cache.
    #[test]
    fn set_model_place_0x007cf450_leaves_a_models_subset_and_cache_where_no_cell_is_found() {
        let mut model = CutActorSubset::default();
        model.set_model_place(false, true, None);
        assert_eq!(model.held, None);
        model.set_model_place(false, true, Some(3));
        model.set_model_place(false, true, None);
        assert_eq!(model.held, Some(3), "kept");
        model.held = None;
        model.set_model_place(false, true, Some(3));
        assert_eq!(model.held, None, "the cache still holds 3");
    }

    /// Fixture: a held light in that fade, its fade having run `time` seconds.
    fn slot(fade: Fade, time: f32) -> Slot {
        Slot {
            id: 0,
            fade,
            time,
            chosen: false,
        }
    }

    /// `LightSlot::Weight` (0x0046A470): fading in, the time times `s_fadeRate` while that is below 1 (0x0046A4C3).
    #[test]
    fn weight_0x0046a470_fading_in_is_the_time_times_the_rate() {
        assert_eq!(slot(Fade::In, 0.0).weight(), 0.0);
        assert_eq!(slot(Fade::In, 0.0625).weight(), 0.0625 * FADE_RATE);
        assert_eq!(slot(Fade::In, 0.125).weight(), 0.5);
    }

    /// Fading in, a product of 1 or more is 1 (0x0046A4C1 to 0x0046A4CD keeps the 1.0).
    #[test]
    fn weight_0x0046a470_fading_in_stops_at_one() {
        assert_eq!(slot(Fade::In, 1.0 / FADE_RATE).weight(), 1.0);
        assert_eq!(slot(Fade::In, 1.0).weight(), 1.0);
        assert_eq!(slot(Fade::In, 100.0).weight(), 1.0);
    }

    /// Full, the weight is 1 whatever the time (0x0046A4AB).
    #[test]
    fn weight_0x0046a470_full_is_one() {
        assert_eq!(slot(Fade::Full, 0.0).weight(), 1.0);
        assert_eq!(slot(Fade::Full, 0.125).weight(), 1.0);
        assert_eq!(slot(Fade::Full, 5.0).weight(), 1.0);
    }

    /// Fading out, one less the time times the rate while that is below 1 (0x0046A487..0x0046A4A1).
    #[test]
    fn weight_0x0046a470_fading_out_is_one_less_the_time_times_the_rate() {
        assert_eq!(slot(Fade::Out, 0.0).weight(), 1.0);
        assert_eq!(slot(Fade::Out, 0.0625).weight(), 1.0 - 0.0625 * FADE_RATE);
        assert_eq!(slot(Fade::Out, 0.125).weight(), 0.5);
    }

    /// Fading out, a product of 1 or more gives 0 (0x0046A499..0x0046A4A1 subtract the 1.0 from itself).
    #[test]
    fn weight_0x0046a470_fading_out_ends_at_zero() {
        assert_eq!(slot(Fade::Out, 1.0 / FADE_RATE).weight(), 0.0);
        assert_eq!(slot(Fade::Out, 2.0).weight(), 0.0);
    }

    /// A NaN product compares unordered, which sets C0 and C3 (the TEST of 0x41 at 0x0046A4BE and 0x0046A496): fading in
    /// gives 1, fading out 0.
    #[test]
    fn weight_0x0046a470_a_nan_time_is_full_in_and_none_out() {
        assert_eq!(slot(Fade::In, f32::NAN).weight(), 1.0);
        assert_eq!(slot(Fade::Out, f32::NAN).weight(), 0.0);
    }

    /// `ChooseFor` (0x00463E40) through `SetFadeState` (0x0046A430): a light fading out that is chosen again fades in
    /// from the weight it had reached, not from 0 or from full.
    #[test]
    fn weight_0x0046a470_a_fade_turned_back_in_keeps_its_weight() {
        let mut group = LightGroup::new(1);
        let lit = Candidate {
            id: 7,
            version: 0,
            score: 1.0,
            marked: false,
        };
        let unlit = Candidate { score: 0.0, ..lit };
        group.choose_for(&[lit], true, 0.0);
        assert_eq!(group.slots()[0].weight(), 1.0, "a forced first choice is full");
        group.choose_for(&[unlit], false, 0.0);
        assert_eq!(group.slots()[0].fade, Fade::Out);
        assert_eq!(group.slots()[0].weight(), 1.0, "fading out from full starts at 1");
        group.choose_for(&[lit], false, 0.125);
        let slot = group.slots()[0];
        assert_eq!(slot.fade, Fade::In);
        assert_eq!(
            slot.weight(),
            1.0 - 0.125 * FADE_RATE,
            "the weight it had reached fading out"
        );
    }

    fn lamp(id: usize, version: u8, score: f32) -> Candidate {
        Candidate {
            id,
            version,
            score,
            marked: false,
        }
    }

    /// The held lights' ids in ascending order, for a test that pins which lights are held and not their order
    /// (`LightSlotVector::Sort` 0x0046AE60's order is pinned by [`order`]).
    fn ids(group: &LightGroup) -> Vec<usize> {
        let mut ids: Vec<usize> = group.slots().iter().map(|s| s.id).collect();
        ids.sort_unstable();
        ids
    }

    /// LightList::ChooseFor 0x00463E40, the count taken (0x00463FF7, 0x00464002): every candidate is sorted by LightBefore
    /// (lower version first, 0x00463FA9 and on) and the ones scoring above 0 are counted over all of them, so the head of the sorted
    /// list that many long is taken, a lower-version lamp that scores nothing before a scoring one of a higher version
    /// (0x00463FF9 counts the scoring over all of them; the scoring and counting loops, 0x00463F65, 0x00464002, 0x0046415D, go over every candidate; the take is 0x00464058's order:
    /// the advance first, then the choice).
    #[test]
    fn choose_for_0x00463e40_takes_as_many_from_the_sorted_head_as_score_above_zero() {
        let mut group = LightGroup::new(3);
        group.choose_for(&[lamp(0, 1, 5.0), lamp(1, 0, 0.0), lamp(2, 0, 2.0)], false, 0.0);
        // Sorted: 2 (v0, 2.0), 1 (v0, 0.0), 0 (v1, 5.0); two score, so two are taken: 2 and 1.
        assert_eq!(ids(&group), [1, 2]);
    }

    /// `SetFadeState` (0x0046A430, 0x0046A44B..0x0046A457): a light fading out that is chosen again (state 3 to 1) takes a
    /// time of a quarter second less the time it had run.
    #[test]
    fn set_fade_state_0x0046a430_out_to_in_takes_a_quarter_second_less_the_time_run() {
        let mut group = LightGroup::new(1);
        group.choose_for(&[lamp(0, 0, 1.0)], false, 0.0);
        group.choose_for(&[lamp(0, 0, 0.0)], false, 0.0);
        group.choose_for(&[lamp(0, 0, 0.0)], false, 0.0625);
        assert_eq!((group.slots()[0].fade, group.slots()[0].time), (Fade::Out, 0.0625));
        group.choose_for(&[lamp(0, 0, 1.0)], false, 0.0);
        assert_eq!(group.slots()[0].fade, Fade::In);
        assert_eq!(group.slots()[0].time, FADE_SECONDS - 0.0625);
    }

    /// 0x0046A441..0x0046A457: a light fading in that is dropped (state 1 to 3) likewise takes a quarter second less the
    /// time it had run, so its weight goes on from where it had reached.
    #[test]
    fn set_fade_state_0x0046a430_in_to_out_takes_a_quarter_second_less_the_time_run() {
        let mut group = LightGroup::new(1);
        group.choose_for(&[lamp(0, 0, 1.0), lamp(1, 0, 0.0)], false, 0.0);
        group.choose_for(&[lamp(0, 0, 0.0), lamp(1, 0, 1.0)], false, 0.0);
        // 0's fade ends past a quarter second, freeing its place: 1 fades in.
        group.choose_for(&[lamp(0, 0, 0.0), lamp(1, 0, 1.0)], false, 0.3);
        assert_eq!((ids(&group), group.slots()[0].fade), (vec![1], Fade::In));
        // 1 runs 0.0625 s in, then is dropped.
        group.choose_for(&[lamp(0, 0, 0.0), lamp(1, 0, 0.0)], false, 0.0625);
        let slot = group.slots()[0];
        assert_eq!(slot.fade, Fade::Out);
        assert_eq!(slot.time, FADE_SECONDS - 0.0625);
        assert_eq!(slot.weight(), 0.0625 * FADE_RATE, "the weight it had reached fading in");
    }

    /// 0x0046A45D..0x0046A462: any other change (a full light dropped, state 2 to 3) starts the time at 0.
    #[test]
    fn set_fade_state_0x0046a430_full_to_out_starts_at_zero() {
        let mut group = LightGroup::new(1);
        group.choose_for(&[lamp(0, 0, 1.0)], false, 0.0);
        assert_eq!(group.slots()[0].fade, Fade::Full);
        group.choose_for(&[lamp(0, 0, 0.0)], false, 0.5);
        assert_eq!((group.slots()[0].fade, group.slots()[0].time), (Fade::Out, 0.0));
    }

    /// 0x0046A451: the turned time is a plain subtraction, not clamped. Through `ChooseFor` a fade out is turned at the most
    /// a quarter second in (`AdvanceFades` 0x0046AD90 drops it strictly past that first), which turns to exactly 0, a fade
    /// in with weight 0.
    #[test]
    fn set_fade_state_0x0046a430_a_fade_turned_at_a_quarter_second_starts_at_zero() {
        let mut group = LightGroup::new(1);
        group.choose_for(&[lamp(0, 0, 1.0)], false, 0.0);
        group.choose_for(&[lamp(0, 0, 0.0)], false, 0.0);
        group.choose_for(&[lamp(0, 0, 1.0)], false, FADE_SECONDS);
        let slot = group.slots()[0];
        assert_eq!((slot.fade, slot.time, slot.weight()), (Fade::In, 0.0, 0.0));
    }

    fn marked_lamp(id: usize, version: u8, score: f32) -> Candidate {
        Candidate {
            marked: true,
            ..lamp(id, version, score)
        }
    }

    /// The one light a group of one takes of `candidates` when the choice is forced: the first of them as
    /// `LightList::ChooseFor` (0x00463E40) sorts them by `LightBefore` (0x00461EB0).
    fn first_sorted(candidates: &[Candidate]) -> Vec<usize> {
        let mut group = LightGroup::new(1);
        group.choose_for(candidates, true, 0.0);
        ids(&group)
    }

    /// LightBefore 0x00461EB9..0x00461ECF: a marked light (+0x194 == 1) is before an unmarked one (+0x194 == 0), however
    /// much higher the unmarked one's Version and score.
    #[test]
    fn light_before_0x00461eb0_a_marked_light_comes_before_an_unmarked_one() {
        assert_eq!(first_sorted(&[marked_lamp(3, 2, 0.5), lamp(0, 0, 9.0)]), [3]);
        assert_eq!(
            first_sorted(&[marked_lamp(3, 2, 0.5), lamp(0, 0, 9.0), lamp(1, 1, 8.0)]),
            [3],
            "before all of the unmarked"
        );
    }

    /// LightBefore 0x00461ED0..0x00461EDB: an unmarked light is never before a marked one (the false return, 0x00461F04),
    /// however much lower its Version or higher its score, so a marked light later in the list still sorts first.
    #[test]
    fn light_before_0x00461eb0_an_unmarked_light_never_comes_before_a_marked_one() {
        assert_eq!(first_sorted(&[lamp(0, 0, 9.0), marked_lamp(3, 2, 0.5)]), [3]);
        assert_eq!(
            first_sorted(&[lamp(0, 0, 9.0), lamp(1, 1, 8.0), marked_lamp(3, 2, 0.5)]),
            [3],
            "after all of the unmarked in the list"
        );
    }

    /// LightBefore 0x00461EE9..0x00461EED: of one mark, the lower Version (+0x197) comes first (JC), the higher after (JA),
    /// whatever their scores.
    #[test]
    fn light_before_0x00461eb0_of_one_mark_the_lower_version_comes_first() {
        assert_eq!(first_sorted(&[lamp(0, 1, 9.0), lamp(1, 0, 1.0)]), [1], "unmarked");
        assert_eq!(
            first_sorted(&[lamp(1, 0, 1.0), lamp(0, 1, 9.0)]),
            [1],
            "unmarked, either order"
        );
        assert_eq!(
            first_sorted(&[marked_lamp(0, 1, 9.0), marked_lamp(1, 0, 1.0)]),
            [1],
            "both marked"
        );
        assert_eq!(
            first_sorted(&[lamp(0, 200, 9.0), lamp(1, 100, 1.0)]),
            [1],
            "the byte is compared unsigned"
        );
    }

    /// LightBefore 0x00461EEF..0x00461F02: of one mark and one Version, the higher score (+0x184) comes first (true only
    /// when b's score is below a's).
    #[test]
    fn light_before_0x00461eb0_of_one_mark_and_version_the_higher_score_comes_first() {
        assert_eq!(first_sorted(&[lamp(0, 0, 1.0), lamp(1, 0, 2.0)]), [1]);
        assert_eq!(first_sorted(&[lamp(1, 0, 2.0), lamp(0, 0, 1.0)]), [1], "either order");
        assert_eq!(
            first_sorted(&[marked_lamp(0, 1, 1.0), marked_lamp(1, 1, 2.0)]),
            [1],
            "both marked"
        );
    }

    /// LightBefore 0x00461EFB..0x00461F04: an equal score of one mark and Version is not before (false both ways), so the
    /// insertion sort that std::sort runs over a list of 32 or fewer (0x004636B0) keeps the list's order.
    #[test]
    fn light_before_0x00461eb0_an_exact_tie_keeps_the_lists_order() {
        assert_eq!(first_sorted(&[lamp(5, 0, 2.0), lamp(2, 0, 2.0)]), [5]);
        assert_eq!(first_sorted(&[lamp(2, 0, 2.0), lamp(5, 0, 2.0)]), [2]);
        assert_eq!(
            first_sorted(&[marked_lamp(5, 1, 2.0), marked_lamp(2, 1, 2.0)]),
            [5],
            "both marked"
        );
    }

    /// 0x00463FEC..0x00463FF9: a NaN score compares unordered with 0 (C0 and C2 set, `JP` taken), so it is not counted.
    #[test]
    fn choose_for_0x00463e40_a_nan_score_is_not_counted() {
        let mut group = LightGroup::new(3);
        group.choose_for(&[lamp(0, 0, f32::NAN)], false, 0.0);
        assert!(group.slots().is_empty());
        group.choose_for(&[lamp(0, 0, f32::NAN), lamp(1, 0, 1.0)], false, 0.0);
        assert_eq!(group.slots().len(), 1, "one counted, so one taken");
    }

    /// 0x004641A6..0x004641B2: a held light no longer chosen turns to fade out (state 3) and keeps its slot, at full weight
    /// when its fade starts.
    #[test]
    fn choose_for_0x00463e40_a_light_not_chosen_fades_out_holding_its_slot() {
        let mut group = LightGroup::new(2);
        group.choose_for(&[lamp(0, 0, 1.0), lamp(1, 0, 1.0)], false, 0.0);
        group.choose_for(&[lamp(0, 0, 1.0), lamp(1, 0, 0.0)], false, 0.0);
        assert_eq!(ids(&group), [0, 1]);
        let out = group.slots().iter().find(|s| s.id == 1).unwrap();
        assert_eq!((out.fade, out.weight()), (Fade::Out, 1.0));
        let kept = group.slots().iter().find(|s| s.id == 0).unwrap();
        assert_eq!(kept.fade, Fade::Full);
    }

    /// 0x00464110: a newcomer needs the group's slot count, fading slots included, below the limit: a light fading out
    /// keeps a newcomer out until its fade ends.
    #[test]
    fn choose_for_0x00463e40_a_fading_slot_counts_against_the_limit() {
        let mut group = LightGroup::new(2);
        group.choose_for(&[lamp(0, 0, 2.0), lamp(1, 0, 1.0), lamp(2, 0, 0.0)], false, 0.0);
        group.choose_for(&[lamp(0, 0, 2.0), lamp(1, 0, 0.0), lamp(2, 0, 1.0)], false, 0.0);
        assert_eq!(ids(&group), [0, 1], "2 finds no place while 1 fades out");
        group.choose_for(&[lamp(0, 0, 2.0), lamp(1, 0, 0.0), lamp(2, 0, 1.0)], false, 0.3);
        assert_eq!(ids(&group), [0, 2]);
    }

    /// 0x0046411A..0x00464142: each slot this call's advance freed lets one newcomer fade in; a newcomer past them appears at
    /// full strength.
    #[test]
    fn choose_for_0x00463e40_each_freed_slot_lets_one_newcomer_fade_in() {
        let mut group = LightGroup::new(2);
        group.choose_for(&[lamp(0, 0, 1.0)], false, 0.0);
        group.choose_for(&[lamp(0, 0, 0.0)], false, 0.0);
        assert_eq!(group.slots()[0].fade, Fade::Out);
        // The advance ends 0's fade: one slot freed; two newcomers.
        group.choose_for(&[lamp(0, 0, 0.0), lamp(1, 0, 2.0), lamp(2, 0, 1.0)], false, 0.3);
        assert_eq!(ids(&group), [1, 2]);
        let fade = |id| group.slots().iter().find(|s| s.id == id).unwrap().fade;
        assert_eq!(fade(1), Fade::In, "the first takes the freed slot's fade");
        assert_eq!(fade(2), Fade::Full, "none left for the second");
    }

    /// 0x00463F91..0x00463F94: a lone candidate is not sorted and its mark is not tested, so a lone marked light does not
    /// clear the group: the held light fades out and the newcomer takes a free slot at full strength.
    #[test]
    fn choose_for_0x00463e40_a_lone_marked_candidate_does_not_clear_the_group() {
        let mut group = LightGroup::new(2);
        group.choose_for(&[lamp(0, 0, 1.0)], false, 0.0);
        let mut marked = lamp(1, 0, 1.0);
        marked.marked = true;
        group.choose_for(&[marked], false, 0.016);
        assert_eq!(ids(&group), [0, 1]);
        let fade = |id| group.slots().iter().find(|s| s.id == id).unwrap().fade;
        assert_eq!(fade(0), Fade::Out);
        assert_eq!(fade(1), Fade::Full);
        let mut marked = lamp(2, 0, 0.0);
        marked.marked = true;
        let mut empty = LightGroup::new(2);
        empty.choose_for(&[marked], false, 0.0);
        assert!(
            empty.slots().is_empty(),
            "a lone candidate scoring 0 is not taken, marked or not"
        );
    }

    /// 0x00463E40 an empty candidate list clears the group at once (0x00463E55, 0x00463E63, 0x00463E7B, 0x00463E87: no vector, or
    /// none in it), with no fade out.
    #[test]
    fn choose_for_0x00463e40_an_empty_list_clears_the_group_at_once() {
        let mut group = LightGroup::new(3);
        group.choose_for(&[lamp(0, 0, 1.0)], false, 0.0);
        group.choose_for(&[], false, 0.016);
        assert!(group.slots().is_empty());
    }

    /// 0x00463E40, the group's capacity (0x0046403A: the count taken is held to +0x4; 0x00464113: a newcomer needs a free slot).
    #[test]
    fn choose_for_0x00463e40_holds_the_group_to_its_capacity() {
        let mut group = LightGroup::new(2);
        group.choose_for(&[lamp(0, 0, 3.0), lamp(1, 0, 2.0), lamp(2, 0, 1.0)], false, 0.0);
        assert_eq!(ids(&group), [0, 1]);
    }

    /// 0x00463E40 a newcomer fades in only when this call's advance freed a slot (0x0046411A: freed <= 0 leaves the fade off;
    /// 0x00464121: force; 0x0046412D: marked): the first choice and a lamp that takes a free slot appear at full strength.
    #[test]
    fn choose_for_0x00463e40_a_newcomer_into_a_free_slot_appears_at_full_strength() {
        let mut group = LightGroup::new(3);
        group.choose_for(&[lamp(0, 0, 3.0)], false, 0.0);
        group.choose_for(&[lamp(0, 0, 3.0), lamp(1, 0, 2.0)], false, 0.016);
        assert!(group.slots().iter().all(|s| s.fade == Fade::Full && s.weight() == 1.0));
    }

    /// 0x00463E40 a slot not chosen fades out (0x004641AA, 0x004641AF) holding its place; the advance at the start of the
    /// next call (0x0046404E, run before the choice: 0x00464058) counts the time; the fades it starts are not advanced in the call that
    /// starts them (0x004641E1, 0x004641E8: only a forced or marked choice advances at its end). A fade out past a quarter second drops the slot, and a
    /// newcomer that takes the place that call fades in (0x0046411A taken the other way).
    #[test]
    fn choose_for_0x00463e40_a_dropped_light_fades_out_and_its_place_goes_to_a_newcomer_fading_in() {
        let mut group = LightGroup::new(1);
        group.choose_for(&[lamp(0, 0, 3.0), lamp(1, 0, 1.0)], false, 0.0);
        assert_eq!(ids(&group), [0]);
        // 1 now outscores 0: 0 turns to fade out this call, and 1 finds no free place.
        group.choose_for(&[lamp(0, 0, 1.0), lamp(1, 0, 3.0)], false, 0.1);
        assert_eq!(group.slots().len(), 1);
        assert_eq!(group.slots()[0].fade, Fade::Out);
        // The advance at the start of the next call runs the fade to 0.2 s, still short of a quarter second.
        group.choose_for(&[lamp(0, 0, 1.0), lamp(1, 0, 3.0)], false, 0.2);
        assert_eq!(ids(&group), [0]);
        // Then to 0.4 s: it ends, the place is freed, 1 takes it fading in.
        group.choose_for(&[lamp(0, 0, 1.0), lamp(1, 0, 3.0)], false, 0.2);
        assert_eq!(ids(&group), [1]);
        assert_eq!(group.slots()[0].fade, Fade::In);
        assert_eq!(group.slots()[0].weight(), 0.0);
    }

    /// 0x00463E40 a held slot (0x004640F9: the same light as the candidate) fading out that is chosen again turns to fade in
    /// (0x00464192) and runs on from where it was:
    /// SetFadeState 0x0046A430 gives it the quarter second less the time it had run.
    #[test]
    fn choose_for_0x00463e40_a_light_chosen_again_while_fading_out_fades_back_in_from_where_it_was() {
        let mut group = LightGroup::new(2);
        group.choose_for(&[lamp(0, 0, 3.0), lamp(1, 0, 2.0)], false, 0.0);
        group.choose_for(&[lamp(0, 0, 3.0), lamp(1, 0, 0.0)], false, 0.0);
        assert_eq!(group.slots()[1].fade, Fade::Out);
        group.choose_for(&[lamp(0, 0, 3.0), lamp(1, 0, 0.0)], false, 0.1);
        let before = group.slots()[1].weight();
        assert!((before - 0.6).abs() < 1e-5);
        group.choose_for(&[lamp(0, 0, 3.0), lamp(1, 0, 2.0)], false, 0.0);
        let slot = group.slots()[1];
        assert_eq!(slot.fade, Fade::In);
        assert!(
            (slot.weight() - before).abs() < 1e-5,
            "the weight goes on from {before}: {slot:?}"
        );
    }

    /// 0x00463E40 a forced choice (0x0046404E: the at-once flag) clears the group and ends every fade at once: the lights
    /// taken are full and nothing fades.
    #[test]
    fn choose_for_0x00463e40_a_forced_choice_is_at_once() {
        let mut group = LightGroup::new(2);
        group.choose_for(&[lamp(0, 0, 3.0), lamp(1, 0, 2.0)], false, 0.0);
        group.choose_for(&[lamp(2, 0, 3.0), lamp(3, 0, 2.0)], true, 0.016);
        assert_eq!(ids(&group), [2, 3]);
        assert!(group.slots().iter().all(|s| s.fade == Fade::Full));
    }

    /// 0x00463E40 a marked first candidate (0x00464017) takes the cleared, at-once path with no advance before it.
    #[test]
    fn choose_for_0x00463e40_a_marked_light_clears_the_group() {
        let mut group = LightGroup::new(2);
        group.choose_for(&[lamp(0, 0, 3.0), lamp(1, 0, 2.0)], false, 0.0);
        let mut marked = lamp(2, 0, 1.0);
        marked.marked = true;
        group.choose_for(&[lamp(0, 0, 3.0), marked], false, 0.016);
        assert_eq!(ids(&group), [0, 2]);
        assert!(group.slots().iter().all(|s| s.fade == Fade::Full));
    }

    /// 0x00463E40 a lone candidate takes no sort (0x00463F94) and is taken when its score is above 0 (0x00463F86) and not when it is
    /// not.
    #[test]
    fn choose_for_0x00463e40_a_lone_candidate_is_taken_when_it_scores() {
        let mut group = LightGroup::new(3);
        group.choose_for(&[lamp(0, 0, 0.0)], false, 0.0);
        assert!(group.slots().is_empty());
        group.choose_for(&[lamp(0, 0, 0.5)], false, 0.0);
        assert_eq!(ids(&group), [0]);
    }

    /// LightList::AdvanceFades 0x0046AD90: a fade in that has run exactly a quarter second is still a fade in, one past it ends
    /// (0x0046AE1D: the test is strict, 0.25 < time), becomes full (0x0046AE26) and its time is set back to 0 (0x0046AE2A).
    #[test]
    fn advance_fades_0x0046ad90_a_fade_in_ends_past_a_quarter_second_with_its_time_reset() {
        // One place: its light is dropped, fades out, and the call that ends the fade gives the place to a newcomer fading in.
        let mut group = LightGroup::new(1);
        group.choose_for(&[lamp(0, 0, 1.0)], false, 0.0);
        group.choose_for(&[lamp(0, 0, 0.0), lamp(1, 0, 1.0)], false, 0.0);
        assert_eq!(group.slots()[0].fade, Fade::Out);
        group.choose_for(&[lamp(0, 0, 0.0), lamp(1, 0, 1.0)], false, 0.3);
        assert_eq!(ids(&group), [1]);
        assert_eq!(group.slots()[0].fade, Fade::In);
        assert_eq!(group.advance_fades(false, 0.25), 0);
        assert_eq!(group.slots()[0].fade, Fade::In);
        group.advance_fades(false, 0.001);
        assert_eq!((group.slots()[0].fade, group.slots()[0].time), (Fade::Full, 0.0));
    }

    /// 0x0046AD90 the force flag (0x0046AE10) ends every fade at once whatever its time: a fade in becomes full, a fade out drops its
    /// slot and is counted, and a slot that is full is left alone (0x0046ADF6), as is its time; a group nothing re-chose is advanced
    /// on its own (0x0046ADE4, through `AdvanceLightGroupFades` 0x00461F20).
    #[test]
    fn advance_fades_0x0046ad90_forced_ends_every_fade() {
        let mut group = LightGroup::new(2);
        group.choose_for(&[lamp(0, 0, 1.0), lamp(1, 0, 1.0)], false, 0.0);
        group.choose_for(&[lamp(0, 0, 1.0), lamp(1, 0, 0.0)], false, 0.0);
        assert_eq!(group.slots()[1].fade, Fade::Out);
        assert_eq!(group.advance_fades(true, 0.0), 1);
        assert_eq!(ids(&group), [0]);
        assert_eq!(group.slots()[0].fade, Fade::Full);
        assert_eq!(group.advance_fades(true, 5.0), 0);
    }

    /// Fixture: a group of one slot, fading out from full with its time at 0.
    fn fading_out() -> LightGroup {
        let mut group = LightGroup::new(1);
        group.choose_for(&[lamp(0, 0, 1.0)], false, 0.0);
        group.choose_for(&[lamp(0, 0, 0.0)], false, 0.0);
        assert_eq!((group.slots()[0].fade, group.slots()[0].time), (Fade::Out, 0.0));
        group
    }

    /// Fixture: a group of one slot, a newcomer fading in with its time at 0 (it took the place a fade out freed).
    fn fading_in() -> LightGroup {
        let mut group = fading_out();
        group.choose_for(&[lamp(0, 0, 0.0), lamp(1, 0, 1.0)], false, 0.3);
        assert_eq!(
            (ids(&group), group.slots()[0].fade, group.slots()[0].time),
            (vec![1], Fade::In, 0.0)
        );
        group
    }

    /// 0x0046ADF3..0x0046ADF6: a full slot (state 2) is skipped: its time does not run and it never ends.
    #[test]
    fn advance_fades_0x0046ad90_a_full_slot_is_left() {
        let mut group = LightGroup::new(1);
        group.choose_for(&[lamp(0, 0, 1.0)], false, 0.0);
        assert_eq!(group.advance_fades(false, 1.0), 0);
        assert_eq!((group.slots()[0].fade, group.slots()[0].time), (Fade::Full, 0.0));
    }

    /// 0x0046ADFA..0x0046AE0D: a fading slot's time runs on by the frame's time, call after call.
    #[test]
    fn advance_fades_0x0046ad90_a_fading_slots_time_runs_on() {
        let mut group = fading_out();
        group.advance_fades(false, 0.0625);
        assert_eq!(group.slots()[0].time, 0.0625);
        group.advance_fades(false, 0.125);
        assert_eq!(group.slots()[0].time, 0.1875);
    }

    /// 0x0046AE12..0x0046AE1D (`TEST AH, 0x41`): a fade ends only strictly past `s_fadeOutSeconds`: a fade out at exactly a
    /// quarter second stays, and a NaN time (unordered: C0, C2 and C3 set) never ends.
    #[test]
    fn advance_fades_0x0046ad90_ends_only_strictly_past_a_quarter_second() {
        let mut group = fading_out();
        assert_eq!(group.advance_fades(false, FADE_SECONDS), 0);
        assert_eq!(group.slots()[0].fade, Fade::Out);
        let mut group = fading_out();
        assert_eq!(group.advance_fades(false, f32::NAN), 0);
        assert_eq!(group.slots()[0].fade, Fade::Out);
        let mut group = fading_in();
        assert_eq!(group.advance_fades(false, f32::NAN), 0);
        assert_eq!(group.slots()[0].fade, Fade::In);
    }

    /// 0x0046AE28..0x0046AE31: a fade in that ends becomes full with its time 0, and is not counted as freed.
    #[test]
    fn advance_fades_0x0046ad90_an_ended_fade_in_is_full_and_not_counted() {
        let mut group = fading_in();
        assert_eq!(group.advance_fades(false, 0.3), 0);
        assert_eq!(
            (ids(&group), group.slots()[0].fade, group.slots()[0].time),
            (vec![1], Fade::Full, 0.0)
        );
    }

    /// 0x0046AE3B..0x0046AE43: each fade out that ends drops its slot and is counted; the count is returned (0x0046AE51).
    #[test]
    fn advance_fades_0x0046ad90_each_ended_fade_out_is_dropped_and_counted() {
        let mut group = LightGroup::new(3);
        group.choose_for(&[lamp(0, 0, 1.0), lamp(1, 0, 1.0), lamp(2, 0, 1.0)], false, 0.0);
        group.choose_for(&[lamp(0, 0, 0.0), lamp(1, 0, 0.0), lamp(2, 0, 1.0)], false, 0.0);
        assert_eq!(group.advance_fades(false, 0.3), 2);
        assert_eq!(ids(&group), [2]);
    }

    /// LightList::RemoveSlot 0x0046AD40, as AdvanceFades calls it for an ended fade out (0x0046AE3E): the slot at that index
    /// leaves the list (`RemoveAt` at 0x0046AD81) and the slots on either side stay, with their fades and times as they were.
    #[test]
    fn remove_slot_0x0046ad40_drops_only_that_slot() {
        let mut group = LightGroup::new(3);
        group.choose_for(&[lamp(0, 0, 3.0), lamp(1, 0, 2.0), lamp(2, 0, 1.0)], false, 0.0);
        group.choose_for(&[lamp(0, 0, 3.0), lamp(1, 0, 0.0), lamp(2, 0, 1.0)], false, 0.0);
        assert_eq!(group.slots().len(), 3);
        assert_eq!(group.advance_fades(false, 0.3), 1);
        assert_eq!(ids(&group), [0, 2]);
        assert!(group.slots().iter().all(|s| (s.fade, s.time) == (Fade::Full, 0.0)));
    }

    /// 0x0046AD90 an empty group has nothing to advance (0x0046AD98, 0x0046ADA2).
    #[test]
    fn advance_fades_0x0046ad90_an_empty_group_frees_nothing() {
        assert_eq!(LightGroup::new(3).advance_fades(false, 1.0), 0);
    }

    /// The held lights' ids in the slots' order.
    fn order(group: &LightGroup) -> Vec<usize> {
        group.slots().iter().map(|s| s.id).collect()
    }

    fn marked(id: usize, version: u8, score: f32) -> Candidate {
        Candidate {
            marked: true,
            ..lamp(id, version, score)
        }
    }

    /// LightBefore 0x00461EB0, as the slot sort's insertion sort (0x0046AAA0) asks it: a marked light is before an
    /// unmarked one whatever their Versions and scores (0x00461EC1..0x00461ECA), an unmarked never before a marked
    /// (0x00461EDB); two marked lights go on to the Version and the score.
    #[test]
    fn light_slot_vector_sort_0x0046ae60_a_marked_light_goes_first() {
        assert!(light_before(&marked(0, 1, 0.5), &lamp(1, 0, 9.0)));
        assert!(!light_before(&lamp(1, 0, 9.0), &marked(0, 1, 0.5)));
        assert!(light_before(&marked(0, 0, 1.0), &marked(1, 1, 9.0)));
        assert!(light_before(&marked(0, 0, 2.0), &marked(1, 0, 1.0)));
        assert!(!light_before(&marked(0, 0, 1.0), &marked(1, 0, 2.0)));
    }

    /// LightSlotVector::Sort 0x0046AE60 (CALL at 0x004641D7): a slot added after another is moved before it when its
    /// light has the lower Version (0x00461EEB), though its score is lower.
    #[test]
    fn light_slot_vector_sort_0x0046ae60_the_lower_version_goes_first() {
        let mut group = LightGroup::new(3);
        group.choose_for(&[lamp(0, 1, 5.0)], false, 0.0);
        group.choose_for(&[lamp(0, 1, 5.0), lamp(1, 0, 1.0)], false, 0.0);
        assert_eq!(order(&group), [1, 0]);
    }

    /// 0x0046AE60: of the same mark and Version, the slot whose light scores higher this call goes first (0x00461EFB),
    /// not the one held first.
    #[test]
    fn light_slot_vector_sort_0x0046ae60_the_higher_score_goes_first() {
        let mut group = LightGroup::new(3);
        group.choose_for(&[lamp(0, 0, 1.0)], false, 0.0);
        assert_eq!(order(&group), [0]);
        group.choose_for(&[lamp(0, 0, 1.0), lamp(1, 0, 2.0)], false, 0.0);
        assert_eq!(order(&group), [1, 0]);
        // The scores change: the order follows them this call.
        group.choose_for(&[lamp(0, 0, 3.0), lamp(1, 0, 2.0)], false, 0.0);
        assert_eq!(order(&group), [0, 1]);
    }

    /// 0x0046AE60's insertion sort (0x0046AB28, 0x0046AB52) moves a slot only past one its light is strictly before:
    /// of equal lights the slot held first stays first, though its light is later in the list.
    #[test]
    fn light_slot_vector_sort_0x0046ae60_equal_lights_keep_their_order() {
        let mut group = LightGroup::new(1);
        group.choose_for(&[lamp(0, 0, 1.0), lamp(1, 0, 2.0)], false, 0.0);
        assert_eq!(order(&group), [1]);
        group.set_limits(2);
        group.choose_for(&[lamp(0, 0, 2.0), lamp(1, 0, 2.0)], false, 0.0);
        assert_eq!(order(&group), [1, 0]);
    }

    /// 0x0046AE60 moves the slots only (0x0046AE94 hands the sort the vector's begin and end): a newcomer fading in that
    /// goes first keeps its fade and time, and the full slot it passes keeps its own.
    #[test]
    fn light_slot_vector_sort_0x0046ae60_moves_slots_with_their_fades() {
        let mut group = LightGroup::new(2);
        group.choose_for(&[lamp(0, 0, 2.0), lamp(1, 0, 1.0)], false, 0.0);
        group.choose_for(&[lamp(0, 0, 2.0), lamp(1, 0, 0.0)], false, 0.0);
        group.choose_for(&[lamp(0, 0, 2.0), lamp(1, 0, 0.0), lamp(2, 0, 3.0)], false, 0.3);
        let slots = group.slots();
        assert_eq!(order(&group), [2, 0]);
        assert_eq!((slots[0].fade, slots[0].time), (Fade::In, 0.0));
        assert_eq!((slots[1].fade, slots[1].time), (Fade::Full, 0.0));
    }

    /// 0x0046AE60 sorts a slot fading out by its light's score this call (+0x184) like any other: a held light dropped to
    /// 0 goes after the chosen one, keeping its fade and the time it has run.
    #[test]
    fn light_slot_vector_sort_0x0046ae60_a_fading_out_slot_sorts_by_its_score_now() {
        let mut group = LightGroup::new(2);
        group.choose_for(&[lamp(0, 0, 1.0), lamp(1, 0, 2.0)], false, 0.0);
        assert_eq!(order(&group), [1, 0]);
        group.choose_for(&[lamp(0, 0, 1.0), lamp(1, 0, 0.0)], false, 0.0);
        assert_eq!(order(&group), [0, 1]);
        assert_eq!((group.slots()[1].fade, group.slots()[1].time), (Fade::Out, 0.0));
        group.choose_for(&[lamp(0, 0, 1.0), lamp(1, 0, 0.0)], false, 0.1);
        assert_eq!(order(&group), [0, 1]);
        assert_eq!((group.slots()[1].fade, group.slots()[1].time), (Fade::Out, 0.1));
    }

    /// 0x0046AE60 runs on a forced choice too, before its final advance (0x004641D7 before 0x004641F6): the slots are
    /// best first and the advance that ends their fades leaves that order.
    #[test]
    fn light_slot_vector_sort_0x0046ae60_a_forced_choice_is_best_first() {
        let mut group = LightGroup::new(3);
        group.choose_for(&[lamp(0, 0, 1.0)], false, 0.0);
        group.choose_for(&[lamp(0, 0, 1.0), lamp(1, 1, 5.0), lamp(2, 0, 2.0)], true, 0.016);
        assert_eq!(order(&group), [2, 0, 1]);
        assert!(group.slots().iter().all(|s| s.fade == Fade::Full));
    }

    /// LightBefore 0x00461EB0's score test is an FCOMPP (0x00461EFB) that is false on a NaN either way, so 0x0046AE60
    /// leaves a slot whose light scores NaN behind the slot held before it, whatever that one's score.
    #[test]
    fn light_slot_vector_sort_0x0046ae60_a_nan_score_is_not_before_another() {
        assert!(!light_before(&lamp(0, 0, f32::NAN), &lamp(1, 0, 1.0)));
        assert!(!light_before(&lamp(1, 0, 1.0), &lamp(0, 0, f32::NAN)));
        let mut group = LightGroup::new(3);
        group.choose_for(&[lamp(0, 0, 2.0), lamp(1, 0, 1.0)], false, 0.0);
        assert_eq!(order(&group), [0, 1]);
        group.choose_for(&[lamp(0, 0, 2.0), lamp(1, 0, f32::NAN)], false, 0.0);
        assert_eq!(order(&group), [0, 1]);
    }

    /// The held slot of that light.
    fn held(group: &LightGroup, id: usize) -> Slot {
        *group.slots().iter().find(|s| s.id == id).expect("held")
    }

    /// A group holding lamp 0 at full strength that then lets it go: its slot fades out with time 0.
    fn group_letting_go_of_lamp_0(capacity: usize) -> LightGroup {
        let mut group = LightGroup::new(capacity);
        group.choose_for(&[lamp(0, 0, 1.0)], false, 0.0);
        group.choose_for(&[lamp(0, 0, 0.0)], false, 0.0);
        assert_eq!(held(&group, 0).fade, Fade::Out);
        group
    }

    /// `LightSlot::LightSlot` (0x0046B0E0), through `AddLight` (0x0046B150): the SafePointer copied from `ref`
    /// (0x0046B10D) is the light of the new slot, the candidate chosen.
    #[test]
    fn light_slot_0x0046b0e0_holds_the_light_it_is_made_for() {
        let mut group = LightGroup::new(2);
        group.choose_for(&[lamp(4, 0, 1.0), lamp(9, 0, 0.0)], false, 0.0);
        assert_eq!(order(&group), [4]);
    }

    /// 0x0046B121..0x0046B127: a new slot's time is 0, so on the call that adds it a slot fading in weighs 0 and a
    /// full one 1.
    #[test]
    fn light_slot_0x0046b0e0_starts_its_time_at_zero() {
        let mut group = LightGroup::new(1);
        group.choose_for(&[lamp(0, 0, 1.0)], false, 0.0);
        let full = held(&group, 0);
        assert_eq!((full.fade, full.time, full.weight()), (Fade::Full, 0.0, 1.0));

        let mut group = group_letting_go_of_lamp_0(1);
        // Lamp 0's fade out ends in this call's advance (0.5 past FADE_SECONDS), freeing its place for lamp 1.
        group.choose_for(&[lamp(0, 0, 0.0), lamp(1, 0, 1.0)], false, 0.5);
        let fading = held(&group, 1);
        assert_eq!((fading.fade, fading.time, fading.weight()), (Fade::In, 0.0, 0.0));
    }

    /// 0x0046B12E..0x0046B13A: the fade is 2 - (fadingIn != 0), state 1 (in) when fading in and 2 (full) otherwise.
    /// `ChooseFor` asks a newcomer to fade in only for each slot freed this call (0x0046411A): the first newcomer
    /// takes the freed place fading in, the next appears full.
    #[test]
    fn light_slot_0x0046b0e0_fades_in_when_asked_and_is_full_otherwise() {
        let mut group = group_letting_go_of_lamp_0(2);
        group.choose_for(&[lamp(0, 0, 0.0), lamp(1, 0, 2.0), lamp(2, 0, 1.0)], false, 0.5);
        assert_eq!(order(&group), [1, 2]);
        assert_eq!(held(&group, 1).fade, Fade::In, "the freed place: fading in");
        assert_eq!(held(&group, 2).fade, Fade::Full, "no place freed for it: full");
    }

    /// A choice that is forced frees nothing by fading (the group is cleared, 0x00464058 not taken), so its newcomer
    /// is made with fadingIn 0 and is full (0x0046B137).
    #[test]
    fn light_slot_0x0046b0e0_a_forced_newcomer_is_full() {
        let mut group = group_letting_go_of_lamp_0(1);
        group.choose_for(&[lamp(0, 0, 0.0), lamp(1, 0, 1.0)], true, 0.5);
        assert_eq!(order(&group), [1]);
        assert_eq!(held(&group, 1).fade, Fade::Full);
    }

    /// 0x0046B130: the new slot keeps the flag `AddLight` passes at +0x10, the chosen mark, so a newcomer is not turned to
    /// fade out in the call that adds it, while a held light the call does not choose is.
    #[test]
    fn light_slot_0x0046b0e0_a_newcomer_is_marked_chosen() {
        let mut group = LightGroup::new(2);
        group.choose_for(&[lamp(0, 0, 1.0)], false, 0.0);
        group.choose_for(&[lamp(0, 0, 0.0), lamp(1, 0, 1.0)], false, 0.0);
        assert_eq!(held(&group, 1).fade, Fade::Full, "the newcomer: chosen, left full");
        assert_eq!(held(&group, 0).fade, Fade::Out, "lamp 0: not chosen, fading out");
    }

    /// `LightSlotVector::AddLight` (0x0046B150): the new slot is pushed after the held ones (0x0046B1BB), so of two lights
    /// neither before the other (same mark, Version and score) the held one stays first through the sort (0x0046AE60),
    /// even where the newcomer comes first in the list.
    #[test]
    fn add_light_0x0046b150_appends_after_the_held_slots() {
        let mut group = LightGroup::new(2);
        group.choose_for(&[lamp(0, 0, 1.0)], false, 0.0);
        group.choose_for(&[lamp(1, 0, 1.0), lamp(0, 0, 1.0)], false, 0.0);
        assert_eq!(order(&group), [0, 1]);
    }

    /// 0x0046B18E..0x0046B19F: one slot a call, made from the caller's light and flags; the held slots are left as they
    /// were.
    #[test]
    fn add_light_0x0046b150_adds_one_slot_and_leaves_the_held_ones() {
        let mut group = LightGroup::new(3);
        group.choose_for(&[lamp(0, 0, 2.0)], false, 0.0);
        let before = held(&group, 0);
        group.choose_for(&[lamp(0, 0, 2.0), lamp(1, 0, 1.0)], false, 0.0);
        assert_eq!(group.slots().len(), 2);
        assert_eq!(held(&group, 0), before, "the held slot untouched");
        let added = held(&group, 1);
        assert_eq!((added.id, added.fade, added.time), (1, Fade::Full, 0.0));
    }
}
