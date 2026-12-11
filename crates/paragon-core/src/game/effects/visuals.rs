//! The visual an effect shows.
//!
//! Much of what is on a creature can be seen: the frost over a frozen one, the flames on a burning one, the ring under
//! a sustained spell, the glitter on a chest. Each is the visual of an effect the creature holds: a row of the visual
//! effects table, which the effect names. This module says when an effect has its visual and when it has none, and
//! tells the host, which draws it. The host decides nothing: it makes the picture it is told to make and stops the
//! one it is told to stop.
//!
//! What this holds: one value on the effect, its [`Visual`] (made, or none), beside the effect's
//! started mark ([`EffectData::started`]), which waits for the visual; and one message to the host, a [`VisualOrder`]
//! told for each order (`World::tell`), which the host reads in the order given.
//!
//! What happens, in order:
//! 1. **Made**, at the effect's apply. A visual effect and the interactive marker name their row themselves and have
//!    it made by [`make`]: not twice, not for an innate one while its holder is dead, not for an instant one on a
//!    holder drawn too far off to matter. Any other effect that names a row in its engine arguments (a scripted
//!    type's, a paralysis's, an area of effect's, the death's) has it made by [`make_named`] once its
//!    holder's script has heard of the effect, unless the script refused it. The host keeps a lasting effect's visual
//!    while the effect shows it ([`Order::Show`]) and plays an instant visual effect's once ([`Order::PlayOnce`]).
//! 2. **Begun**. A visual begins as it is made, but for a held one: a spell's conjure visual is made when the cast is
//!    ordered and begins when the caster starts to conjure ([`start_held_visual_effect`]). Nothing of a held visual
//!    is drawn, and the host is told of it only at its start.
//! 3. **The effect started with it** ([`start`], at its holder's first update of it): an effect whose visual has not
//!    begun waits, counting no time. At that start a visual effect's duration is fitted to its visual's clips, whose
//!    lengths the game's files give: a temporary one ends early by the length of the clip that fades the visual out,
//!    so that the fade is over when the effect is; an instant one whose visual lasts becomes temporary, for as long
//!    as the visual's impact and duration clips play.
//! 4. **Stopped** ([`stop`]): when the effect is removed; under its holder's death, for the innate ones; while a
//!    conversation runs, for the markers; with every other when the holder is made inactive
//!    ([`stop_all_effect_visuals`]). The effect stays as it is, and applying it again makes its visual again (1).
//! 5. **Chosen**: among a holder's visuals the one of highest priority lays its material over the holder
//!    ([`covering_visual`], which the host asks as visuals come and go).
//!
//! The host also asks, as it places a holder's graphics, which visuals the holder's effects show
//! ([`held_pictures`]), and a load, which only fills a holder's list, has the visuals of what it filled made
//! ([`make_loaded`]).
//!
//! In the exe: the effect's visual handle (`CGameEffect` +0x74, -1 for none) and started byte (+0x50);
//! `EffectsManager::ApplyVisualEffect` 0x007A00A0 and `StartEffectVisual` 0x0079FC10, with
//! `EffectsHolder::ShouldStartEffectVisual` 0x007C4A60 and `CGameEffect::GetVisualParams` 0x0079F540 (1);
//! `SEffectsHolder::StartHeldVisualEffect` 0x0079FD00 with `StartHeldVisualCallback` 0x0079F3B0 (2); the start of
//! `AgeEffect` 0x007A0B10 with `IsVisualUnstarted` 0x0079F330, `IsHeldOrNonVisualEffect` 0x0079F380 and
//! `FitDurationToVisual` 0x0079FA70 (3); `RemoveVisualEffect` 0x007A0150 and `SEffectsHolder::StopAllEffectVisuals`
//! 0x007A0750 (4); `SelectTopEffectVisual` 0x0079F7A0 (5); `CCObject::SEffectsHolder_CreateVisual` 0x00697830 (the
//! host's question). The exe makes the visual inside the apply; the host here draws it at its own turn in the frame,
//! from the orders. What the fit needs of a visual is not its picture but the lengths of its clips, which the game's
//! files give ([`crate::world::game::Data::visual_clip_seconds`]): so the fit is made where the exe makes it, and
//! the host reports nothing back.

mod pictures;

#[cfg(test)]
mod tests;

pub use pictures::{covering_visual, draws_its_visuals, held_pictures, make_loaded};

use super::death::has_top_death_effect;
use super::{DURATION_INNATE, DURATION_INSTANT, EffectData, TYPE_VISUAL_EFFECT};
use crate::game::data_arrays::{Flag, Float, Int, Vector};
use crate::math::Vec3;
use crate::world::World;

/// The visual of an effect: the exe's handle (+0x74), which is -1 or names a visual the visual effects manager plays.
/// Neither a script nor a save sees it: a copy of an effect keeps it (`CGameEffect_copy` 0x00A65130), a save does not
/// write it, and a loaded effect has none until [`make_loaded`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Visual {
    /// The effect shows nothing: it names no visual, its visual was refused, or it was stopped (the handle -1).
    #[default]
    None,
    /// Its visual is made (the handle names it): the host is told to show it, or it is held for its start.
    Made,
}

impl Visual {
    /// Whether the effect has a visual (the handle is not -1).
    pub fn is_made(self) -> bool {
        self != Self::None
    }
}

/// What the host is told to do with an effect's visual.
#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    /// Make the visual of the row for the holder's effect of the id, and keep it until told to stop it. An order for
    /// a visual the host already plays changes nothing.
    Show { holder: u32, id: i32, row: i32 },
    /// Play once the visual of an instant visual effect, which leaves its holder at the holder's next update: the
    /// effect itself is handed over, for its row, its place and its look.
    PlayOnce { holder: u32, effect: Box<EffectData> },
    /// Stop the visual of the holder's effect of the id: its fading clip played, or, `immediate`, taken away at once
    /// (the holder's immediate byte +5, which `RemoveVisualEffect` hands on at 0x007A0169).
    Stop { holder: u32, id: i32, immediate: bool },
}

/// What the host's effect pictures are told, one message in the order told: the one way the host hears of an effect's
/// visual, of an object's change of activity, of an object destroyed and of the engine's own placements. One type for
/// the four, as the order across them is seen within a frame: an object made inactive and active again has its
/// pictures taken off and made again, and a stop of a picture made in the same frame waits for it (#137).
#[derive(Clone, Debug, PartialEq, bevy_ecs::message::Message)]
pub enum VisualOrder {
    /// A visual effect the engine places on an object itself, with no effect behind it, played once
    /// ([`crate::game::effects::engine_adds::VfxPlace`]).
    Place(crate::game::effects::engine_adds::VfxPlace),
    /// What to do with an effect's visual.
    Visual(Order),
    /// An object's activity changed while the game runs (`CCObject::SetActive` 0x00698CD0): an object made inactive has
    /// its effects' pictures taken off at once (slot +0x8C, 0x0079EC20, no cessation), one made active has them made
    /// again (`ResumeEffects` 0x006978F0).
    Activity(crate::world::state::effect_pictures::ActivityChange),
    /// An object destroyed whose visual effects the host removes, told as it is destroyed
    /// (`VfxManager::RemoveEffectsOfObject` 0x0079EC20): gracefully, each effect's cessation played (`~CCObject`
    /// 0x0069A140 at 0x0069A440), but a creature's, destroyed at once (`~CCCreature` 0x006BAFE0 at 0x006BB37C).
    Removal(crate::world::state::effect_pictures::VfxRemoval),
}

/// The order that tells the host of an effect's visual that has begun: played once for an instant visual effect, kept
/// for any other. A held visual has not begun, and nothing is told of it.
fn shown(holder: u32, e: &EffectData) -> Option<Order> {
    if e.held() {
        return None;
    }
    Some(if e.kind == TYPE_VISUAL_EFFECT && e.duration_type == DURATION_INSTANT {
        Order::PlayOnce {
            holder,
            effect: Box::new(e.clone()),
        }
    } else {
        Order::Show {
            holder,
            id: e.id,
            row: e.visual_row_named(),
        }
    })
}

/// Tells the host of an effect's visual that has begun ([`shown`]): one just made, or one handed to this holder with
/// its visual made already.
pub(super) fn show(world: &mut World, holder: u32, e: &EffectData) {
    if let Some(order) = shown(holder, e) {
        world.tell(VisualOrder::Visual(order));
    }
}

/// The engine integer in which an effect names the row of its visual (script.ldf's `EFFECT_INTEGER_VFX`): read by
/// `StartEffectVisual` (0x0079FC44), by `AgeEffect` (0x007A0B41), by `EffectMatcher::VfxIs` 0x00742D10 and by
/// `SelectTopEffectVisual`; written by `ApplyVisualEffect` from the script integer 0 (0x007A00EA).
pub(super) const VISUAL_ROW: Int = Int::at(2);

/// A visual effect's script integer 0: the row of visualeffects.gda it shows (script.ldf's `EFFECT_INTEGER_VFX` for
/// the scripts' `EffectVisualEffect`), which `ApplyVisualEffect` copies to the engine's [`VISUAL_ROW`] (0x007A00EA).
pub(crate) const VFX_ROW: Int = Int::at(0);

/// A visual effect's script object 0: its holder, named as its visual is made (0x007A0119).
const VISUAL_HOLDER: crate::game::data_arrays::Object = crate::game::data_arrays::Object::at(0);

/// The engine float holding a visual's scale: `PUSH 0x3` at 0x0079F57E before `GetFloat` (0x0079F582).
const VISUAL_SCALE_FLOAT: Float = Float::at(3);

/// The scale below which `GetVisualParams` uses 1.0: the float at 0x00B21160 (1e-6), compared at 0x0079F592.
const VISUAL_SCALE_MINIMUM: f32 = 1e-6;

/// The engine integer that says a visual has a tint: `GetInteger(4)` tested at 0x0079F55B.
const VISUAL_TINT_INT: Int = Int::at(4);

/// The engine vector holding a visual's tint: `PUSH 0x3` at 0x0079F563 before `GetVector` (0x0079F567).
const VISUAL_TINT_VECTOR: Vector = Vector::at(3);

/// The index of the engine arguments' flag and integer that hold an effect's visual (+0x54's flag 5 and int 5, both set
/// to 1 by `Commands::UseAbilityStart` 0x00743F50 at 0x00744775 and 0x00744780; the int cleared by the start,
/// `StartHeldVisualCallback` 0x0079F3B0).
pub const HELD: Int = Int::at(5);

/// The engine flag beside [`HELD`] (flag 5), set with it by the use's start and read by
/// `IsHeldOrNonVisualEffect` (0x0079F380).
pub const HELD_MARK: Flag = Flag::at(5);

/// The model level of detail above which an instant effect's visual is refused
/// (`EffectsHolder::ShouldStartEffectVisual` 0x007C4A60: `CMP EAX, 0x2` at 0x007C4A75, `JLE` at 0x007C4A78 keeps the
/// visual for a level of 2 or less).
pub const INSTANT_VISUAL_LAST_LEVEL: i32 = 2;

/// Whether a visual may be made for an effect of a duration type on a holder whose model is drawn at a level of detail
/// (`EffectsHolder::ShouldStartEffectVisual` 0x007C4A60): not for an instant effect on a holder drawn above level 2
/// (the holder's slot 0x64, `GetModelLodLevel` 0x00695DE0: -1 for no model); for any other, yes.
pub fn near_enough_to_show(duration_type: i32, model_level: i32) -> bool {
    !(duration_type == DURATION_INSTANT && model_level > INSTANT_VISUAL_LAST_LEVEL)
}

/// What the making of a visual effect's or a marker's visual answered (`ApplyVisualEffect` 0x007A00A0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum VisualApplied {
    /// The visual is made (the answer 0).
    Made,
    /// An innate visual effect on a dead holder: nothing is made, and the effect stands (the answer 0 at 0x007A00D6).
    LeftUnderDeath,
    /// The holder is drawn too far off for an instant effect's visual: nothing is made, and the apply refuses the
    /// effect (the answer 1 at 0x007A00E4).
    Refused,
    /// The effect has its visual already: nothing is done (the answer 3 at 0x007A00B4).
    Kept,
}

/// What the making of a visual reads of the holder.
#[derive(Clone, Copy)]
struct HolderNow {
    /// A valid death effect owns the holder's animation (`HasTopDeathEffect` 0x0079F4A0, called at 0x007A00CF).
    dead: bool,
    /// The level of detail its model is drawn at (the holder's slot 0x64).
    model_level: i32,
}

impl HolderNow {
    fn of(world: &World, holder: u32, e: &EffectData) -> Self {
        Self {
            dead: e.is_innate_visual() && world.effects(holder).is_some_and(|o| has_top_death_effect(o, false)),
            model_level: if e.duration_type == DURATION_INSTANT {
                world.get_model_lod_level(holder)
            } else {
                -1
            },
        }
    }
}

/// The visual an effect shows, as the effect itself holds it.
impl EffectData {
    /// The row its engine arguments name for its visual, 0 for none.
    fn visual_row_named(&self) -> i32 {
        self.engine.get(VISUAL_ROW)
    }

    /// The row of the visual the host draws for it while it is on its holder, none where it shows nothing: its visual
    /// is made and begun, and the effect is valid.
    pub fn shown_row(&self) -> Option<i32> {
        let shows = self.visual.is_made() && !self.invalid && !self.held();
        Some(self.visual_row_named()).filter(|&row| shows && row > 0)
    }

    /// The scale its visual is made at (`CGameEffect::GetVisualParams` 0x0079F540: engine float 3, stored at
    /// params+8): 1.0 where it is below 1e-6 (the compare at 0x0079F592; an unset float reads 0).
    pub fn visual_scale(&self) -> f32 {
        let scale = self.engine.get(VISUAL_SCALE_FLOAT);
        if scale < VISUAL_SCALE_MINIMUM { 1.0 } else { scale }
    }

    /// The tint its visual is made with (`GetVisualParams`, the branch at 0x0079F55B): engine vector 3 with w = 1.0
    /// (`SetFromVector3W`, CALL 0x004D4E90 at 0x0079F571) when engine int 4 is not 0, else none.
    pub fn visual_tint(&self) -> Option<[f32; 4]> {
        if self.engine.get(VISUAL_TINT_INT) == 0 {
            return None;
        }
        let Vec3 { x: r, y: g, z: b } = self.engine.get(VISUAL_TINT_VECTOR);
        Some([r, g, b, 1.0])
    }

    /// Whether its visual is held (its engine int 5 is 1, [`HELD`]): made, not yet begun. The visual's makers hand
    /// engine int 5 to the visual's creation as its held argument (`GetVisualParams` 0x0079F540), and the start
    /// clears it ([`start_held_visual_effect`]).
    pub fn held(&self) -> bool {
        self.engine.get(HELD) == 1
    }

    /// Whether its visual is made and has not begun (`EffectsManager::IsVisualUnstarted` 0x0079F330: the handle not -1,
    /// 0x0079F338, and the visual's phase word +0x444 still 0, 0x0079F350). A visual is made unbegun only when it is
    /// held.
    ///
    /// Not ported: the remake of a visual whose handle the manager no longer finds (0x0079F369); the host keeps the
    /// picture of every visual it is told to show.
    fn visual_unstarted(&self) -> bool {
        self.visual.is_made() && self.held()
    }

    /// Whether its duration is not one to fit to its visual (`EffectsManager::IsHeldOrNonVisualEffect` 0x0079F380):
    /// false only for a visual effect (the type test at 0x0079F398) whose engine flag [`HELD_MARK`] is not 1
    /// (`GetFlag(5)`, CALL at 0x0079F38D; a flag never set reads 0).
    pub fn keeps_its_duration(&self) -> bool {
        self.kind != TYPE_VISUAL_EFFECT || self.engine.get(HELD_MARK) == 1
    }

    /// Whether it is an innate visual effect (type 4, duration type 5): a creature's crust, which a death stops and
    /// makes no visual for (`ApplyVisualEffect` 0x007A00A0, the type test at 0x007A00C9 and the answer 0 at 0x007A00D6;
    /// `ApplyDeathEffectHandler` 0x007A12E0's matchers).
    pub(super) fn is_innate_visual(&self) -> bool {
        self.kind == TYPE_VISUAL_EFFECT && self.duration_type == DURATION_INNATE
    }

    /// The effect's share of [`make`]: its visual made unless it has one, is innate under its holder's death, or is
    /// refused for the holder's level of detail. A visual made takes its row from the script integer 0 (0x007A00EA),
    /// has the effect started again with it (the started byte cleared, 0x007A0104) and names the holder in the
    /// script object 0 (0x007A0119).
    fn make_visual(&mut self, holder: u32, now: HolderNow) -> VisualApplied {
        if self.visual.is_made() {
            return VisualApplied::Kept;
        }
        // The death test is for a visual effect only, so a marker goes on.
        if self.is_innate_visual() && now.dead {
            return VisualApplied::LeftUnderDeath;
        }
        if !near_enough_to_show(self.duration_type, now.model_level) {
            return VisualApplied::Refused;
        }
        let row = self.script.get(VFX_ROW);
        self.engine.set(VISUAL_ROW, row);
        self.visual = Visual::Made;
        self.started = false;
        self.script.set(VISUAL_HOLDER, holder);
        VisualApplied::Made
    }
}

/// Makes the visual of a visual effect or a marker and tells the host of it (`EffectsManager::ApplyVisualEffect`
/// 0x007A00A0): step 1 of the module's head, for the two types that name their row in the script integer 0. The
/// effect is the one being applied, on its holder's list or not yet.
pub(super) fn make(world: &mut World, holder: u32, e: &mut EffectData) -> VisualApplied {
    if e.visual.is_made() {
        return VisualApplied::Kept;
    }
    let applied = e.make_visual(holder, HolderNow::of(world, holder, e));
    if applied == VisualApplied::Made {
        show(world, holder, e);
    }
    applied
}

/// [`make`] for the valid effect of an id and a type that the holder lists: the marker's turn in its holder's update,
/// which makes its visual again after a conversation (`ApplyVisualEffect` called from `AgeEffect` at 0x007A0BE6).
pub(super) fn make_listed(world: &mut World, holder: u32, id: i32, effect_type: i32) {
    let Some((at, e)) = world.effects(holder).and_then(|o| {
        o.list
            .iter()
            .enumerate()
            .find(|(_, e)| !e.invalid && e.id == id && e.kind == effect_type)
    }) else {
        return;
    };
    if e.visual.is_made() {
        return;
    }
    let onto = HolderNow::of(world, holder, e);
    let Some(e) = world.effects_mut(holder).and_then(|o| o.list.get_mut(at)) else {
        return;
    };
    if e.make_visual(holder, onto) != VisualApplied::Made {
        return;
    }
    if let Some(order) = shown(holder, e) {
        world.tell(VisualOrder::Visual(order));
    }
}

/// Makes the visual an effect names in its engine arguments and tells the host of it
/// (`EffectsManager::StartEffectVisual` 0x0079FC10): step 1 of the module's head, for every type but the two of
/// [`make`]. Called at each apply of the effect, the first and the later ones: a visual the host plays already is
/// left (`VfxManager::Place` 0x0079EDC0 answers the handle it is given while that visual lives), and one it has
/// lost is made again. The answer is the row, none where the effect shows nothing.
///
/// An effect that names no row above 0, is invalid, or is instant on a holder drawn too far off has its engine
/// arguments made to name none (`SetInteger(2, 0)` at 0x0079FCD5, reached from 0x0079FC4B, 0x0079FC55 and
/// 0x0079FC67), so that it never has a visual.
///
/// An instant effect of these types shows its visual at apply as well; at its first update
/// (`FitDurationToVisual` 0x0079FA70, from 0x0079FBDC), a visual whose tree is not impact-only is stopped so it does
/// not outlive the dropped instant effect, while an impact-only visual plays out to completion.
pub(crate) fn make_named(world: &mut World, holder: u32, e: &mut EffectData) -> Option<i32> {
    let row = e.visual_row_named();
    if row <= 0
        || e.invalid
        || (e.duration_type == DURATION_INSTANT
            && !near_enough_to_show(e.duration_type, world.get_model_lod_level(holder)))
    {
        e.engine.set(VISUAL_ROW, 0);
        return None;
    }
    e.visual = Visual::Made;
    show(world, holder, e);
    Some(row)
}

/// Begins the held visual of a holder's effect: step 2 of the module's head (`SEffectsHolder::StartHeldVisualEffect`
/// 0x0079FD00, as the conjure's first run calls it with the id the use kept, `CSSubActionHandler::Conjure` 0x007A66A0
/// at 0x007A671B). The holder's effect of that id that names a visual and holds it has the hold cleared
/// (`StartHeldVisualCallback` 0x0079F3B0) and, where its visual is made, the host told (`VfxManager::StartHeldEffect`
/// 0x0079D810 on the effect's handle). Nothing else changes and nothing is removed.
pub fn start_held_visual_effect(world: &mut World, holder: u32, id: i32) {
    // Writing a message does not run a callback or change the list.
    let mut next = 0;
    while let Some(at) = world.effects(holder).and_then(|o| {
        o.list[next..]
            .iter()
            .position(|e| e.id == id && e.visual_row_named() != 0 && e.held())
            .map(|offset| next + offset)
    }) {
        let Some(e) = world.effects_mut(holder).and_then(|o| o.list.get_mut(at)) else {
            break;
        };
        next = at + 1;
        e.engine.set(HELD, 0);
        if e.visual.is_made()
            && let Some(order) = shown(holder, e)
        {
            world.tell(VisualOrder::Visual(order));
        }
    }
}

/// Outcome of [`start`]: whether the effect is now started, and whether its visual must be stopped immediately
/// (`FitDurationToVisual` 0x0079FBDC for an instant non-visual or held effect whose visual is not impact-only).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct StartOutcome {
    pub(super) started: bool,
    pub(super) stop_visual: bool,
}

/// Starts an effect at its holder's first update of it, and says whether it is started now: step 3 of the module's
/// head (`AgeEffect` 0x007A0B10 from 0x007A0B2E: the started byte +0x50 tested, set at 0x007A0B71). An effect that
/// names a visual (the test at 0x007A0B46) whose visual is made and has not begun is left as it is, to be asked
/// again at the next update (`IsVisualUnstarted`, the jump at 0x007A0B55); any other that names one has its duration
/// fitted to the visual ([`fit_duration`], the call at 0x007A0B6C) and is started. An effect that is not started
/// counts no time and, instant, is not dropped.
pub(super) fn start(data: &dyn crate::world::game::Data, e: &mut EffectData) -> StartOutcome {
    let mut stop_visual = false;
    if !e.started {
        if e.visual_row_named() != 0 {
            if e.visual_unstarted() {
                return StartOutcome {
                    started: false,
                    stop_visual: false,
                };
            }
            stop_visual = fit_duration(data, e);
        }
        e.started = true;
    }
    StartOutcome {
        started: true,
        stop_visual,
    }
}

/// Fits a visual effect's duration to the clips of its visual, as it is started (`EffectsManager::FitDurationToVisual`
/// 0x0079FA70, [`fitted_duration`](crate::rendering::visual_effect::phases::ClipLengths::fitted_duration)): for an
/// effect whose visual is made (the visual's object found by the handle, 0x0079FA88) and whose duration is one to fit
/// (a visual effect that is not marked held, [`EffectData::keeps_its_duration`]). An instant one whose visual has more
/// than an impact becomes temporary for the impact and duration clips; a lasting one whose visual is an impact alone
/// becomes temporary for it; a temporary one ends the cessation's length early. The lengths are the files' of the row
/// the effect's engine arguments name; without them (no files, no such row) nothing is fitted.
///
/// For an effect that keeps its duration (from 0x0079FBDC), an instant effect whose visual is not impact-only has its
/// visual cleared and returns `true` so the caller tells the host to stop it; an impact-only visual plays out.
fn fit_duration(data: &dyn crate::world::game::Data, e: &mut EffectData) -> bool {
    if !e.visual.is_made() {
        return false;
    }
    if e.keeps_its_duration() {
        if e.duration_type == DURATION_INSTANT
            && !data
                .visual_clip_seconds(e.visual_row_named())
                .is_some_and(|clips| clips.impact_only())
        {
            e.visual = Visual::None;
            return true;
        }
        return false;
    }
    let Some(clips) = data.visual_clip_seconds(e.visual_row_named()) else {
        return false;
    };
    // The clips' lengths are seconds as the files give them; the effect's duration is whole milliseconds, and the fit
    // works in them, as the exe's `AnimationLength` (0x00694E50) answers each clip (0x0079FA70).
    if let Some((duration_type, fitted)) = clips.fitted_duration(e.duration_type, e.duration_ms) {
        e.duration_type = duration_type;
        e.duration_ms = fitted;
    }
    false
}

/// Stops the visual of a holder's effect of an id, the effect staying as it is: step 4 of the module's head
/// (`EffectsManager::RemoveVisualEffect` 0x007A0150). Only an effect whose visual is made has anything stopped (the
/// test at 0x007A0162); the host is told (the holder's slot 0x44, `CCObject::RemoveVfx` 0x00695360, called at
/// 0x007A0176) and the effect has no visual from then on (0x007A017E). The choice of the holder's top visual that
/// follows in the exe (0x007A0185) is made by the host as it takes the picture off ([`covering_visual`]).
pub(crate) fn stop(world: &mut World, holder: u32, id: i32) {
    // The holder's effect of the id whose visual is made: an ended twin of the id still listed has none.
    let Some(e) = world
        .effects_mut(holder)
        .and_then(|o| o.list.iter_mut().find(|e| e.id == id && e.visual.is_made()))
    else {
        return;
    };
    e.visual = Visual::None;
    stop_picture(world, holder, id);
}

/// [`stop`] for the effect the holder lists at `at` under `id` ([`super::manager::place_of`]): the removal of one
/// listed effect stops that effect's visual (`RemoveVisualEffect` 0x007A0150 is given the effect and clears its own
/// handle, +0x74, at 0x007A017E), never the visual of another copy listed under the same id. An effect whose visual
/// is not made has nothing stopped (0x007A0162).
pub(super) fn stop_listed(world: &mut World, holder: u32, id: i32, at: usize) {
    let Some(e) = super::manager::effect_at_mut(world, holder, id, at) else {
        return;
    };
    if !e.visual.is_made() {
        return;
    }
    e.visual = Visual::None;
    stop_picture(world, holder, id);
}

/// Tells the host to stop the picture of a holder's effect: at once where the holder's immediate byte (+5) is set, as
/// it is while a holder is emptied or suspended and while an item's visual effects are taken off it. For [`stop`],
/// and for an effect the list has dropped with its visual still made.
pub(super) fn stop_picture(world: &mut World, holder: u32, id: i32) {
    let immediate = world.effect_events().keeping.contains(&holder);
    world.tell(VisualOrder::Visual(Order::Stop { holder, id, immediate }));
}

/// Stops the visual of every valid effect a holder lists, the effects staying (`SEffectsHolder::StopAllEffectVisuals`
/// 0x007A0750, the holder's part of `CCObject::RemoveVisualEffects` 0x006978C0: the walk over the effects not marked
/// invalid with `RemoveVisualEffectKeep` 0x007A0210). The holder's effects applied again, as its activation does
/// (`CCObject::ResumeEffects` 0x006978F0), make them again.
pub(crate) fn stop_all_effect_visuals(world: &mut World, holder: u32) {
    let Some(listed) = world.effects(holder) else { return };
    // Stopping only clears a visual. The positions and validity of the listed effects stay fixed.
    for at in 0..listed.list.len() {
        if let Some(e) = world
            .effects(holder)
            .and_then(|o| o.list.get(at))
            .filter(|e| !e.invalid)
        {
            stop(world, holder, e.id);
        }
    }
}
