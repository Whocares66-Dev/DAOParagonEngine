//! The visual an effect shows.
//!
//! Much of what is on a creature can be seen: the frost over a frozen one, the flames on a burning one, the ring under
//! a sustained spell, the glitter on a chest. Each is the visual of an effect the creature holds: a row of the visual
//! effects table, which the effect names. This module says when an effect has its visual and when it has none, and
//! tells the host, which draws it. The host decides nothing: it makes the picture it is told to make, stops the one it
//! is told to stop, and says when a picture is made and how long its clips last.
//!
//! What this holds: one value on the effect, its [`Visual`] (none, asked of the host, playing), beside the effect's
//! started mark ([`EffectData::started`]), which waits for the visual; and one list on the world, the [`Orders`] to
//! the host (`World::visuals`), each put there in the order it was given.
//!
//! What happens, in order:
//! 1. **Made**, at the effect's apply. A visual effect and the interactive marker name their row themselves and have
//!    it made by [`make`]: not twice, not for an innate one while its holder is dead, not for an instant one on a
//!    holder drawn too far off to matter. Any other effect that names a row in its engine arguments (a scripted
//!    type's, a paralysis's, an area of effect's, the death's) has it made by [`start_effect_visual`] once its
//!    holder's script has heard of the effect, unless the script refused it. The host keeps a lasting effect's visual
//!    while the effect shows it ([`Order::Show`]) and plays an instant visual effect's once ([`Order::PlayOnce`]).
//! 2. **Begun**. A visual begins as it is made, but for a held one: a spell's conjure visual is made when the cast is
//!    ordered and begins when the caster starts to conjure ([`start_held_visual_effect`]). Nothing of a held visual
//!    is drawn, and the host is told of it only at its start.
//! 3. **The effect started with it** ([`start`], at its holder's first update of it): an effect whose visual has not
//!    begun waits, counting no time. And when the host says the picture is made ([`picture_made`]), a visual effect's
//!    duration is fitted to the picture's clips: it ends early by the length of the clip that fades the visual out,
//!    so that the fade is over when the effect is.
//! 4. **Stopped** ([`stop`]): when the effect is removed; under its holder's death, for the innate ones; while a
//!    conversation runs, for the markers; with every other when the holder is made inactive
//!    ([`stop_all_effect_visuals`]). The effect stays as it is, and applying it again makes its visual again (1).
//! 5. **Chosen**: among a holder's visuals the one of highest priority lays its material over the holder
//!    ([`select_top_effect_visual`], which the host asks as visuals come and go).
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
//! host's question). The exe makes the visual inside the apply and has its clips in hand at the effect's first update;
//! the host here draws at its own turn in the frame, so between [`Visual::Asked`] and [`Visual::Playing`] stands the
//! host's word, and the fit is made when that word comes.

use super::apply::has_top_death_effect;
use super::life::EngineType;
use super::manager::{EffectFilter, Test};
use super::{DURATION_INNATE, DURATION_INSTANT, EffectData, TYPE_VISUAL_EFFECT, put};
use crate::math::Vec3;
use crate::rendering::visual_effect::{DONE, fitted_duration};
use crate::scripting::commands::Functions;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::object::{Object, ObjectType};

/// The visual of an effect: the exe's handle (+0x74), which is -1 or names a visual the visual effects manager plays.
/// Neither a script nor a save sees it: a copy of an effect keeps it (`CGameEffect_copy` 0x00A65130), a save does not
/// write it, and a loaded effect has none until [`make_loaded`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Visual {
    /// The effect shows nothing: it names no visual, its visual was refused, or it was stopped (the handle -1).
    #[default]
    None,
    /// Its visual is made, and the host has not yet said that it plays: the order is on its way, the holder is not
    /// drawn, or the visual is held for its start.
    Asked,
    /// The host plays it, and the effect's duration has been fitted to its clips.
    Playing,
}

impl Visual {
    /// Whether the effect has a visual (the handle is not -1).
    pub fn is_made(self) -> bool {
        self != Visual::None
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

/// The orders to the host since it last took them, in the order they were given: the one way the host hears of an
/// effect's visual.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Orders(Vec<Order>);

impl Orders {
    /// Every order given since the last take, in the order given; none are left.
    pub fn take(&mut self) -> Vec<Order> {
        std::mem::take(&mut self.0)
    }

    /// Whether no order waits for the host.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Forgets the orders that wait.
    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// The visuals the host is told to make and keep: the holder, the effect's id, the row.
    pub fn shown(&self) -> Vec<(u32, i32, i32)> {
        self.0
            .iter()
            .filter_map(|order| match *order {
                Order::Show { holder, id, row } => Some((holder, id, row)),
                _ => None,
            })
            .collect()
    }

    /// The visuals the host is told to play once: the holder and the instant effect.
    pub fn played_once(&self) -> Vec<(u32, &EffectData)> {
        self.0
            .iter()
            .filter_map(|order| match order {
                Order::PlayOnce { holder, effect } => Some((*holder, &**effect)),
                _ => None,
            })
            .collect()
    }

    /// The visuals the host is told to stop: the holder, the effect's id, whether at once.
    pub fn stops(&self) -> Vec<(u32, i32, bool)> {
        self.0
            .iter()
            .filter_map(|order| match *order {
                Order::Stop { holder, id, immediate } => Some((holder, id, immediate)),
                _ => None,
            })
            .collect()
    }

    /// Tells the host of an effect's visual that has begun: played once for an instant visual effect, kept for any
    /// other. A held visual has not begun, and nothing is told of it.
    fn show(&mut self, holder: u32, e: &EffectData) {
        if e.held() {
            return;
        }
        if e.kind == TYPE_VISUAL_EFFECT && e.duration_type == DURATION_INSTANT {
            self.0.push(Order::PlayOnce {
                holder,
                effect: Box::new(e.clone()),
            });
        } else {
            self.0.push(Order::Show {
                holder,
                id: e.id,
                row: e.visual_row_named(),
            });
        }
    }

    /// A test forgets the visuals shown so far, or the stops.
    #[cfg(test)]
    pub(crate) fn forget_shown(&mut self) {
        self.0.retain(|order| !matches!(order, Order::Show { .. }));
    }

    #[cfg(test)]
    pub(crate) fn forget_stops(&mut self) {
        self.0.retain(|order| !matches!(order, Order::Stop { .. }));
    }
}

/// The engine integer in which an effect names the row of its visual (script.ldf's `EFFECT_INTEGER_VFX`): read by
/// `StartEffectVisual` (0x0079FC44), by `AgeEffect` (0x007A0B41), by `EffectMatcher::VfxIs` 0x00742D10 and by
/// `SelectTopEffectVisual`; written by `ApplyVisualEffect` from the script integer 0 (0x007A00EA).
pub(super) const VISUAL_ROW: usize = 2;

/// The engine float holding a visual's scale: `PUSH 0x3` at 0x0079F57E before `GetFloat` (0x0079F582).
const VISUAL_SCALE_FLOAT: usize = 3;

/// The scale below which `GetVisualParams` uses 1.0: the float at 0x00B21160 (1e-6), compared at 0x0079F592.
const VISUAL_SCALE_MINIMUM: f32 = 1e-6;

/// The engine integer that says a visual has a tint: `GetInteger(4)` tested at 0x0079F55B.
const VISUAL_TINT_INT: usize = 4;

/// The engine vector holding a visual's tint: `PUSH 0x3` at 0x0079F563 before `GetVector` (0x0079F567).
const VISUAL_TINT_VECTOR: usize = 3;

/// The index of the engine arguments' flag and integer that hold an effect's visual (+0x54's flag 5 and int 5, both set
/// to 1 by `Commands::UseAbilityStart` 0x00743F50 at 0x00744775 and 0x00744780; the int cleared by the start,
/// `StartHeldVisualCallback` 0x0079F3B0).
pub const HELD: usize = 5;

/// The model level of detail above which an instant effect's visual is refused (`EffectsHolder::ShouldStartEffectVisual`
/// 0x007C4A60: `CMP EAX, 0x2` at 0x007C4A75, `JLE` at 0x007C4A78 keeps the visual for a level of 2 or less).
pub const INSTANT_VISUAL_LAST_LEVEL: i32 = 2;

/// Whether a visual may be made for an effect of a duration type on a holder whose model is drawn at a level of detail
/// (`EffectsHolder::ShouldStartEffectVisual` 0x007C4A60): not for an instant effect on a holder drawn above level 2
/// (the holder's slot 0x64, `GetModelLodLevel` 0x00695DE0: -1 for no model); for any other, yes.
pub fn should_start_effect_visual(duration_type: i32, model_level: i32) -> bool {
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
struct Onto {
    /// A valid death effect owns the holder's animation (`HasTopDeathEffect` 0x0079F4A0, called at 0x007A00CF).
    dead: bool,
    /// The level of detail its model is drawn at (the holder's slot 0x64).
    model_level: i32,
}

impl Onto {
    fn holder(world: &World, holder: u32) -> Onto {
        Onto {
            dead: world.get(holder).is_some_and(|o| has_top_death_effect(o, false)),
            model_level: world.get_model_lod_level(holder),
        }
    }
}

/// The visual an effect shows, as the effect itself holds it.
impl EffectData {
    /// The row its engine arguments name for its visual, 0 for none.
    fn visual_row_named(&self) -> i32 {
        self.engine.ints.get(VISUAL_ROW).copied().unwrap_or(0)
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
        let scale = self.engine.floats.get(VISUAL_SCALE_FLOAT).copied().unwrap_or(0.0);
        if scale < VISUAL_SCALE_MINIMUM { 1.0 } else { scale }
    }

    /// The tint its visual is made with (`GetVisualParams`, the branch at 0x0079F55B): engine vector 3 with w = 1.0
    /// (`SetFromVector3W`, CALL 0x004D4E90 at 0x0079F571) when engine int 4 is not 0, else none.
    pub fn visual_tint(&self) -> Option<[f32; 4]> {
        if self.engine.ints.get(VISUAL_TINT_INT).copied().unwrap_or(0) == 0 {
            return None;
        }
        let Vec3 { x: r, y: g, z: b } = self
            .engine
            .vectors
            .get(VISUAL_TINT_VECTOR)
            .copied()
            .unwrap_or(Vec3::ZERO);
        Some([r, g, b, 1.0])
    }

    /// Whether its visual is held (its engine int 5 is 1, [`HELD`]): made, not yet begun. The visual's makers hand
    /// engine int 5 to the visual's creation as its held argument (`GetVisualParams` 0x0079F540), and the start
    /// clears it ([`start_held_visual_effect`]).
    pub fn held(&self) -> bool {
        self.engine.ints.get(HELD).copied() == Some(1)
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
    /// false only for a visual effect (the type test at 0x0079F398) whose engine flag [`HELD`] is not 1 (`GetFlag(5)`,
    /// CALL at 0x0079F38D; a flag never set reads 0).
    pub fn is_held_or_non_visual_effect(&self) -> bool {
        self.kind != TYPE_VISUAL_EFFECT || self.marks.get(HELD).copied() == Some(1)
    }

    /// The effect's share of [`make`]: its visual made unless it has one, is innate under its holder's death, or is
    /// refused for the holder's level of detail. A visual made takes its row from the script integer 0 (0x007A00EA),
    /// has the effect started again with it (the started byte cleared, 0x007A0104) and names the holder in the
    /// script object 0 (0x007A0119).
    fn make_visual(&mut self, holder: u32, onto: Onto) -> VisualApplied {
        if self.visual.is_made() {
            return VisualApplied::Kept;
        }
        // The death test is for a visual effect only (the type test at 0x007A00C9), so a marker goes on.
        if self.kind == TYPE_VISUAL_EFFECT && self.duration_type == DURATION_INNATE && onto.dead {
            return VisualApplied::LeftUnderDeath;
        }
        if !should_start_effect_visual(self.duration_type, onto.model_level) {
            return VisualApplied::Refused;
        }
        let row = self.ints.first().copied().unwrap_or(0);
        put(&mut self.engine.ints, VISUAL_ROW, 0, row);
        self.visual = Visual::Asked;
        self.started = false;
        put(&mut self.objects, 0, OBJECT_INVALID, holder);
        VisualApplied::Made
    }

    /// The effect's share of [`start_effect_visual`]: the row its visual is made of, where it names one above 0, is
    /// valid and is not `refused` for the holder's level of detail; else its engine arguments are made to name none
    /// (`SetInteger(2, 0)` at 0x0079FCD5, reached from 0x0079FC4B, 0x0079FC55 and 0x0079FC67), so that it never has
    /// one. An effect that has its visual already keeps it (`VfxManager::Place` 0x0079EDC0 answers the handle it is
    /// given while that visual lives).
    pub fn start_effect_visual(&mut self, refused: bool) -> Option<i32> {
        let row = self.visual_row_named();
        if row > 0 && !self.invalid && !refused {
            if !self.visual.is_made() {
                self.visual = Visual::Asked;
            }
            return Some(row);
        }
        put(&mut self.engine.ints, VISUAL_ROW, 0, 0);
        None
    }
}

/// Makes the visual of a visual effect or a marker and tells the host of it (`EffectsManager::ApplyVisualEffect`
/// 0x007A00A0): step 1 of the module's head, for the two types that name their row in the script integer 0. The
/// effect is the one being applied, on its holder's list or not yet.
pub(super) fn make(world: &mut World, holder: u32, e: &mut EffectData) -> VisualApplied {
    let applied = e.make_visual(holder, Onto::holder(world, holder));
    if applied == VisualApplied::Made {
        world.visuals.show(holder, e);
    }
    applied
}

/// Tells the host of the visual of an effect that was handed to this holder with its visual made already.
pub(super) fn show_kept(world: &mut World, holder: u32, e: &EffectData) {
    world.visuals.show(holder, e);
}

/// [`make`] for the valid effect of an id and a type that the holder lists: the marker's turn in its holder's update,
/// which makes its visual again after a conversation (`ApplyVisualEffect` called from `AgeEffect` at 0x007A0BE6).
pub(super) fn make_listed(world: &mut World, holder: u32, id: i32, effect_type: i32) {
    let onto = Onto::holder(world, holder);
    let listed = world
        .get_mut(holder)
        .and_then(|o| o.effects.valid_mut().find(|e| e.id == id && e.kind == effect_type));
    let Some(e) = listed else {
        return;
    };
    if e.make_visual(holder, onto) != VisualApplied::Made {
        return;
    }
    let mut orders = Orders::default();
    orders.show(holder, e);
    world.visuals.0.extend(orders.0);
}

/// Makes the visual an effect names in its engine arguments and tells the host of it
/// (`EffectsManager::StartEffectVisual` 0x0079FC10): step 1 of the module's head, for every type but the two of
/// [`make`]. Called at each apply of the effect, the first and the later ones: a visual the host plays already is
/// left, and one it has lost is made again. The answer is the row, none where the effect shows nothing.
///
/// Not ported: the visual of an instant effect of these types. The exe makes it and, unless its tree has only an
/// impact, takes it away again at the effect's first update (`FitDurationToVisual` 0x0079FA70, the branch for a held
/// or non-visual effect); the host is told of none.
pub(super) fn start_effect_visual(world: &mut World, holder: u32, e: &mut EffectData) -> Option<i32> {
    let level = world.get_model_lod_level(holder);
    let row = e.start_effect_visual(!should_start_effect_visual(e.duration_type, level))?;
    if e.duration_type != DURATION_INSTANT {
        world.visuals.show(holder, e);
    }
    Some(row)
}

impl Functions<'_> {
    /// [`start_effect_visual`], for the steps of an apply that hold the functions.
    pub(crate) fn start_effect_visual(&mut self, holder: u32, e: &mut EffectData) -> Option<i32> {
        start_effect_visual(self.world, holder, e)
    }
}

/// Begins the held visual of a holder's effect: step 2 of the module's head (`SEffectsHolder::StartHeldVisualEffect`
/// 0x0079FD00, as the conjure's first run calls it with the id the use kept, `CSSubActionHandler::Conjure` 0x007A66A0
/// at 0x007A671B). The holder's effect of that id that names a visual and holds it has the hold cleared
/// (`StartHeldVisualCallback` 0x0079F3B0) and, where its visual is made, the host told (`VfxManager::StartHeldEffect`
/// 0x0079D810 on the effect's handle). Nothing else changes and nothing is removed.
pub fn start_held_visual_effect(world: &mut World, holder: u32, id: i32) {
    let Some(o) = world.get_mut(holder) else { return };
    let mut begun = Orders::default();
    for e in o.effects.list.iter_mut().filter(|e| e.id == id) {
        if e.visual_row_named() != 0 && e.held() {
            e.engine.ints[HELD] = 0;
            if e.visual.is_made() {
                begun.show(holder, e);
            }
        }
    }
    world.visuals.0.extend(begun.0);
}

/// Starts an effect at its holder's first update of it, and says whether it is started now: step 3 of the module's
/// head (`AgeEffect` 0x007A0B10 from 0x007A0B2E: the started byte +0x50 tested, set at 0x007A0B71). An effect that
/// names a visual (the test at 0x007A0B46) whose visual is made and has not begun is left as it is, to be asked
/// again at the next update (`IsVisualUnstarted`, the jump at 0x007A0B55). An effect that is not started counts no
/// time and, instant, is not dropped.
///
/// Not here: the fit of the effect's duration to its visual, which the exe makes at this start (the call at
/// 0x007A0B6C); it is made when the host says the picture is made ([`picture_made`]).
pub(super) fn start(e: &mut EffectData) -> bool {
    if !e.started {
        if e.visual_row_named() != 0 && e.visual_unstarted() {
            return false;
        }
        e.started = true;
    }
    true
}

/// The lengths in seconds of a visual's clips by phase, as its files give them, 0 for a phase its tree lacks.
pub type Clips = [f32; DONE];

/// The host's word that it has made the picture of a holder's effect, with the lengths of the picture's clips: the
/// visual plays, and a visual effect's duration is fitted to it, once for each making of the visual
/// (`EffectsManager::FitDurationToVisual` 0x0079FA70, [`fitted_duration`]: asked for an effect
/// [`EffectData::is_held_or_non_visual_effect`] answers false of). A word for an effect that is gone, ended, or whose
/// visual was stopped meanwhile changes nothing.
pub fn picture_made(world: &mut World, holder: u32, id: i32, clips: Clips) {
    let Some(e) = world.get_mut(holder).and_then(|o| o.effects.valid_of_mut(id)) else {
        return;
    };
    if e.visual != Visual::Asked {
        return;
    }
    e.visual = Visual::Playing;
    if !e.is_held_or_non_visual_effect()
        && let Some((duration_type, seconds)) = fitted_duration(clips, e.duration_type, e.duration)
    {
        e.duration_type = duration_type;
        e.duration = seconds;
    }
}

/// Stops the visual of a holder's effect of an id, the effect staying as it is: step 4 of the module's head
/// (`EffectsManager::RemoveVisualEffect` 0x007A0150). Only an effect whose visual is made has anything stopped (the
/// test at 0x007A0162); the host is told (the holder's slot 0x44, `CCObject::RemoveVfx` 0x00695360, called at
/// 0x007A0176) and the effect has no visual from then on (0x007A017E). The choice of the holder's top visual that
/// follows in the exe (0x007A0185) is made by the host as it takes the picture off ([`select_top_effect_visual`]).
pub(crate) fn stop(world: &mut World, holder: u32, id: i32) {
    // The holder's effect of the id whose visual is made: an ended twin of the id still listed has none.
    let Some(e) = world
        .get_mut(holder)
        .and_then(|o| o.effects.list.iter_mut().find(|e| e.id == id && e.visual.is_made()))
    else {
        return;
    };
    e.visual = Visual::None;
    stop_picture(world, holder, id);
}

/// Tells the host to stop the picture of a holder's effect: at once where the holder's immediate byte (+5) is set, as
/// it is while a holder is emptied or suspended and while an item's visual effects are taken off it. For [`stop`],
/// and for an effect the list has dropped with its visual still made.
pub(super) fn stop_picture(world: &mut World, holder: u32, id: i32) {
    let immediate = world.effect_events.keeping.contains(&holder);
    world.visuals.0.push(Order::Stop { holder, id, immediate });
}

/// Stops the visual of every valid effect a holder lists, the effects staying (`SEffectsHolder::StopAllEffectVisuals`
/// 0x007A0750, the holder's part of `CCObject::RemoveVisualEffects` 0x006978C0: the walk over the effects not marked
/// invalid with `RemoveVisualEffectKeep` 0x007A0210). The holder's effects applied again, as its activation does
/// (`CCObject::ResumeEffects` 0x006978F0), make them again.
pub(crate) fn stop_all_effect_visuals(world: &mut World, holder: u32) {
    let Some(o) = world.get(holder) else { return };
    let ids: Vec<i32> = o.effects.valid().map(|e| e.id).collect();
    for id in ids {
        stop(world, holder, id);
    }
}

/// The effect of a holder's list whose visual lays its material over the holder, none where none does: step 5 of the
/// module's head (`EffectsManager::SelectTopEffectVisual` 0x0079F7A0; the laying itself, `VfxManager::ApplyRemoteMaterial`
/// 0x0079ECA0, is the host's).
///
/// Of the holder's valid effects that name a visual (`EffectMatcher::VfxIs` row 0 excluded, 0x0079F7E8; `InvalidWordIs`
/// 0 required, 0x0079F80B), the one whose row's Priority (`CCVisualEffect::GetRowPriority` 0x007E9CA0, 0x0079F8A8) is
/// highest and above the bar, the first of equals in list order (`JLE` at 0x0079F8BD). `applying` says `effect`'s
/// visual has just been made: the bar is then its own Priority (0x0079F86C), so it and its equals cannot win.
/// Otherwise its visual is going: the bar is 0 and `effect` is passed over by its id (0x0079F82F). A top whose visual
/// is not made is answered as none: the manager finds no visual of its handle (0x0079ECB4) and nothing is laid.
pub fn select_top_effect_visual(
    data: &dyn crate::world::game::Data,
    world: &World,
    holder: u32,
    effect: Option<&EffectData>,
    applying: bool,
) -> Option<i32> {
    let effects = &world.get(holder)?.effects.list;
    let rowless = |e: &EffectData| e.visual_row_named() == 0;
    let mut filter = EffectFilter::default()
        .exclude(Test::When(&rowless))
        .require(Test::Invalid(false));
    if let Some(e) = effect.filter(|_| !applying) {
        filter = filter.exclude(Test::Id(e.id));
    }
    let priority = |e: &EffectData| crate::rendering::emitter::get_row_priority(data, e.visual_row_named() as u32);
    let mut best = effect.filter(|_| applying).map_or(0, priority);
    let mut top = None;
    for e in effects.iter().filter(|e| filter.matches_all(e)) {
        let p = priority(e);
        if p > best {
            best = p;
            top = Some(e);
        }
    }
    top.filter(|e| e.visual.is_made()).map(|e| e.id)
}

/// The pictures an object's effects make when its graphics are placed, when it is made active or when a weapon of it
/// is wielded: for each lasting effect that shows a visual ([`EffectData::shown_row`]), its id and the row. An
/// instant effect's visual is played once from its apply and is not among them.
pub fn held_pictures(world: &World, object: u32) -> Vec<(i32, i64)> {
    world.get(object).map_or_else(Vec::new, |o| {
        o.effects
            .list
            .iter()
            .filter(|e| e.duration_type != DURATION_INSTANT)
            .filter_map(|e| e.shown_row().map(|row| (e.id, i64::from(row))))
            .collect()
    })
}

/// Whether an object's effect makes its picture on the object (`CCObject::SEffectsHolder_CreateVisual` 0x00697830):
/// the object must be in an area (its slot 0xA0, tested at 0x0069786C) and have its graphics placed
/// (`HasAnimationModel` 0x00694FC0, or its slot +0x14; tested at 0x00697879).
///
/// The area is the object's own (`CCObject::GetArea` 0x00695CD0) for every kind but an item, whose `CCItem::GetArea`
/// (0x00753030) asks the object holding it, and answers none for an item nobody holds (0x0075303B) or whose holder is
/// no game object (the party's pool, 0x0075304E). So a wielded weapon's effect is drawn where its wielder is in an
/// area, whatever area the item itself was made in.
///
/// Not ported: the area's +0x234 refusal (0x0069786E), which holds only while a save is read (0x0068B36D), when the
/// host asks for no pictures; and the answer (the visual's handle), which no caller here reads.
pub fn s_effects_holder_create_visual(world: &World, object: u32, graphics_placed: bool) -> bool {
    let Some(o) = world.get(object) else { return false };
    let area = match (o.kind, &o.item) {
        (ObjectType::Item, Some(item)) => world.object(item.owner).and_then(|_| world.area(item.owner)),
        (ObjectType::Item, None) => None,
        _ => world.area(object),
    };
    area.is_some() && graphics_placed
}

/// The visuals of the effects a load has just filled an object's list with. A load only fills the list
/// (`EffectList::ReadFromSave` 0x00A64B10); in the exe the loaded object's placement then applies every effect again
/// (`SEffectsHolder::ApplyAllEffects` 0x007A17D0), and that apply makes each visual. Of that apply this is the
/// visual's share, by what a save keeps of a visual: each valid, lasting effect that names a row in its engine
/// arguments, where its maker left it when the effect was applied, shows that row again; but not an innate visual
/// effect of a dead holder (`ApplyVisualEffect` 0x007A00A0 makes none, 0x007A00D6). The effect itself is left as the
/// save has it. The host draws the visuals when the object's graphics are placed ([`held_pictures`]).
///
/// Left to others: a marker's visual, which its holder's first update makes; an instant effect's, which was played
/// before the save; the visual of an effect that was never applied (one stored on an item that is not worn), which
/// its apply makes. Not ported: the fit of a loaded effect's duration to its visual, which the exe makes again at the
/// first update after a load (the started byte is not saved); the duration a save holds is kept as it is.
pub fn make_loaded(holder: &mut Object) {
    let dead = has_top_death_effect(holder, false);
    for e in holder
        .effects
        .valid_mut()
        .filter(|e| e.duration_type != DURATION_INSTANT)
    {
        let is_marker = EngineType::of(e.kind) == Some(EngineType::Marker);
        let left_under_death = e.kind == TYPE_VISUAL_EFFECT && e.duration_type == DURATION_INNATE && dead;
        if e.visual_row_named() > 0 && !is_marker && !left_under_death {
            e.visual = Visual::Playing;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::effects::shimmer::TYPE_INTERACTIVE_MARKER;
    use crate::game::effects::{
        DURATION_DEATH, DURATION_PERMANENT, DURATION_TEMPORARY, EngineArguments, TYPE_DAMAGE, TYPE_DEATH,
    };
    use crate::rendering::visual_effect::{CESSATION, DURATION, IMPACT};
    use crate::test_support::{creature, world};

    /// The row the effects of these tests name.
    const ROW: i32 = 77;

    /// A scripted effect type, which names its visual in its engine arguments.
    const SCRIPTED: i32 = TYPE_DAMAGE;

    /// How the holder is when a visual is made for one of its effects.
    #[derive(Clone, Copy, PartialEq)]
    enum Holder {
        Near,
        /// Drawn at the last level of detail at which an instant effect's visual is made.
        AtTheLastLevel,
        /// Drawn at a level of detail past it.
        Far,
        /// A valid death effect owns its animation.
        Dead,
        /// The death effect that owns its animation has been ended, and is still listed.
        DeathEnded,
    }

    fn holder(how: Holder) -> (World, u32) {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        match how {
            Holder::Near => {}
            Holder::AtTheLastLevel => {
                w.model_levels.insert(c, INSTANT_VISUAL_LAST_LEVEL);
            }
            Holder::Far => {
                w.model_levels.insert(c, INSTANT_VISUAL_LAST_LEVEL + 1);
            }
            Holder::Dead | Holder::DeathEnded => {
                let death = EffectData {
                    id: 99,
                    kind: TYPE_DEATH,
                    duration_type: DURATION_DEATH,
                    priority: crate::game::effects::animation::DEATH_PRIORITY,
                    invalid: how == Holder::DeathEnded,
                    ..EffectData::default()
                };
                w.get_mut(c).unwrap().effects = vec![death].into();
            }
        }
        (w, c)
    }

    /// An effect that names its row as a visual effect and a marker do, in the script integer 0.
    fn names_its_row(effect_type: i32, duration_type: i32) -> EffectData {
        EffectData {
            id: 1,
            kind: effect_type,
            duration_type,
            duration: 10.0,
            ints: vec![ROW],
            ..EffectData::default()
        }
    }

    /// An effect that names a row in its engine arguments, as every other type does.
    fn names_in_engine_arguments(row: i32, duration_type: i32) -> EffectData {
        EffectData {
            id: 1,
            kind: SCRIPTED,
            duration_type,
            duration: 10.0,
            engine: EngineArguments {
                ints: vec![0, 0, row],
                ..Default::default()
            },
            ..EffectData::default()
        }
    }

    fn held(mut e: EffectData) -> EffectData {
        put(&mut e.engine.ints, HELD, 0, 1);
        e
    }

    /// What the host was told, for the tables: kept, played once, or nothing.
    #[derive(Debug, PartialEq)]
    enum Told {
        Nothing,
        Keep,
        PlayOnce,
    }

    fn told(w: &World) -> Told {
        match (w.visuals.shown().len(), w.visuals.played_once().len()) {
            (0, 0) => Told::Nothing,
            (1, 0) => Told::Keep,
            (0, 1) => Told::PlayOnce,
            other => panic!("the host was told of {other:?} visuals"),
        }
    }

    /// Each case: a visual effect or a marker has its visual made on a holder; then the answer, whether the effect has
    /// a visual, and what the host was told (`ApplyVisualEffect` 0x007A00A0: the handle test at 0x007A00B0, the death
    /// test at 0x007A00CF for type 4 alone, `ShouldStartEffectVisual` at 0x007A00DA). A visual made names its row in
    /// the engine arguments and its holder in the script object 0, and the effect is to be started again.
    #[test]
    fn what_making_the_visual_of_a_visual_effect_answers() {
        let visual = |duration_type| names_its_row(TYPE_VISUAL_EFFECT, duration_type);
        let already = || EffectData {
            visual: Visual::Playing,
            ..visual(DURATION_PERMANENT)
        };
        let stopped = || {
            let mut e = visual(DURATION_PERMANENT);
            e.engine.ints = vec![0, 0, ROW];
            e.objects = vec![OBJECT_INVALID];
            e
        };
        let cases = [
            (
                "a lasting visual effect's visual is made, for the host to keep",
                Holder::Near,
                visual(DURATION_PERMANENT),
                VisualApplied::Made,
                Told::Keep,
            ),
            (
                "an instant one's is made, for the host to play once",
                Holder::Near,
                visual(DURATION_INSTANT),
                VisualApplied::Made,
                Told::PlayOnce,
            ),
            (
                "a held one's is made unbegun, and the host is told nothing",
                Holder::Near,
                held(visual(DURATION_TEMPORARY)),
                VisualApplied::Made,
                Told::Nothing,
            ),
            (
                "an effect that has its visual is left as it is",
                Holder::Near,
                already(),
                VisualApplied::Kept,
                Told::Nothing,
            ),
            (
                "an innate one makes none while its holder is dead",
                Holder::Dead,
                visual(DURATION_INNATE),
                VisualApplied::LeftUnderDeath,
                Told::Nothing,
            ),
            (
                "a lasting one that is not innate is made on a dead holder",
                Holder::Dead,
                visual(DURATION_PERMANENT),
                VisualApplied::Made,
                Told::Keep,
            ),
            (
                "an innate marker is made on a dead holder: the death test is the visual effect's",
                Holder::Dead,
                names_its_row(TYPE_INTERACTIVE_MARKER, DURATION_INNATE),
                VisualApplied::Made,
                Told::Keep,
            ),
            (
                "an instant one is refused on a holder drawn far off",
                Holder::Far,
                visual(DURATION_INSTANT),
                VisualApplied::Refused,
                Told::Nothing,
            ),
            (
                "an instant one is made on a holder drawn at the last level that shows one",
                Holder::AtTheLastLevel,
                visual(DURATION_INSTANT),
                VisualApplied::Made,
                Told::PlayOnce,
            ),
            (
                "an innate one is made once the death that owned its holder's animation has ended",
                Holder::DeathEnded,
                visual(DURATION_INNATE),
                VisualApplied::Made,
                Told::Keep,
            ),
            (
                "one whose visual was stopped is made again",
                Holder::Near,
                stopped(),
                VisualApplied::Made,
                Told::Keep,
            ),
            (
                "a lasting one is made however far off the holder is drawn",
                Holder::Far,
                visual(DURATION_PERMANENT),
                VisualApplied::Made,
                Told::Keep,
            ),
        ];
        for (name, how, mut e, answer, host) in cases {
            let (mut w, c) = holder(how);
            let before = e.clone();
            e.started = true;
            assert_eq!(make(&mut w, c, &mut e), answer, "{name}");
            assert_eq!(told(&w), host, "{name}");
            if answer == VisualApplied::Made {
                assert_eq!(e.visual, Visual::Asked, "{name}");
                assert_eq!(
                    e.engine.ints[VISUAL_ROW], ROW,
                    "{name}: the row named in the engine arguments"
                );
                assert_eq!(e.objects, [c], "{name}: the holder named");
                assert!(!e.started, "{name}: to be started again with its visual");
            } else {
                assert_eq!(e.visual, before.visual, "{name}");
                assert_eq!((&e.engine, &e.objects), (&before.engine, &before.objects), "{name}");
                assert!(e.started, "{name}: its start is left");
            }
        }
    }

    /// Each case: an effect of a type that names its visual in its engine arguments has it made on a holder; then the
    /// row answered, whether it has a visual, the row its engine arguments name after, and what the host was told
    /// (`StartEffectVisual` 0x0079FC10: the row tested at 0x0079FC4B, the invalid mark at 0x0079FC55,
    /// `ShouldStartEffectVisual` at 0x0079FC5D; an effect refused there names no row from then on, 0x0079FCD5).
    #[test]
    fn what_becomes_of_the_visual_an_effect_names_in_its_engine_arguments() {
        let named = names_in_engine_arguments;
        let invalid = || EffectData {
            invalid: true,
            ..named(ROW, DURATION_PERMANENT)
        };
        let playing = || EffectData {
            visual: Visual::Playing,
            ..named(ROW, DURATION_PERMANENT)
        };
        let cases = [
            (
                "a lasting effect's visual is made of the row, for the host to keep",
                Holder::Near,
                named(ROW, DURATION_PERMANENT),
                Some(ROW),
                Visual::Asked,
                Told::Keep,
            ),
            (
                "an effect that names no row has none",
                Holder::Near,
                named(0, DURATION_PERMANENT),
                None,
                Visual::None,
                Told::Nothing,
            ),
            (
                "a lasting effect's visual is made however far off the holder is drawn",
                Holder::Far,
                named(ROW, DURATION_TEMPORARY),
                Some(ROW),
                Visual::Asked,
                Told::Keep,
            ),
            (
                "a row of 1 is a row",
                Holder::Near,
                named(1, DURATION_PERMANENT),
                Some(1),
                Visual::Asked,
                Told::Keep,
            ),
            (
                "an effect with no engine arguments names none, and is given the row 0",
                Holder::Near,
                EffectData {
                    id: 1,
                    kind: SCRIPTED,
                    ..EffectData::default()
                },
                None,
                Visual::None,
                Told::Nothing,
            ),
            (
                "an instant effect's visual is made on a holder drawn at the last level that shows one",
                Holder::AtTheLastLevel,
                named(ROW, DURATION_INSTANT),
                Some(ROW),
                Visual::Asked,
                Told::Nothing,
            ),
            (
                "a row below 0 is none, and is cleared",
                Holder::Near,
                named(-3, DURATION_PERMANENT),
                None,
                Visual::None,
                Told::Nothing,
            ),
            (
                "an invalid effect's row is cleared: it never shows",
                Holder::Near,
                invalid(),
                None,
                Visual::None,
                Told::Nothing,
            ),
            (
                "an instant effect's row is cleared on a holder drawn far off",
                Holder::Far,
                named(ROW, DURATION_INSTANT),
                None,
                Visual::None,
                Told::Nothing,
            ),
            (
                "an instant effect's visual is made near, and the host is told of none",
                Holder::Near,
                named(ROW, DURATION_INSTANT),
                Some(ROW),
                Visual::Asked,
                Told::Nothing,
            ),
            (
                "a held visual is made unbegun, and the host is told nothing",
                Holder::Near,
                held(named(ROW, DURATION_TEMPORARY)),
                Some(ROW),
                Visual::Asked,
                Told::Nothing,
            ),
            (
                "a visual that plays is kept, and the host told again in case it lost the picture",
                Holder::Near,
                playing(),
                Some(ROW),
                Visual::Playing,
                Told::Keep,
            ),
            (
                "a dead holder's effect shows its visual: the death test is the visual effect's",
                Holder::Dead,
                named(ROW, DURATION_INNATE),
                Some(ROW),
                Visual::Asked,
                Told::Keep,
            ),
        ];
        for (name, how, mut e, row, visual, host) in cases {
            let (mut w, c) = holder(how);
            assert_eq!(start_effect_visual(&mut w, c, &mut e), row, "{name}");
            assert_eq!(e.visual, visual, "{name}");
            assert_eq!(
                e.engine.ints[VISUAL_ROW],
                row.unwrap_or(0),
                "{name}: the row named after"
            );
            assert_eq!(told(&w), host, "{name}");
        }
    }

    /// A holder with one listed effect, and the effect's id.
    fn holding(e: EffectData) -> (World, u32, i32) {
        let (mut w, c) = holder(Holder::Near);
        let id = e.id;
        w.get_mut(c).unwrap().effects = vec![e].into();
        (w, c, id)
    }

    fn listed(w: &World, holder: u32) -> &EffectData {
        &w.get(holder).unwrap().effects.with_invalid()[0]
    }

    /// Each case: the visual of a listed effect is stopped; then what the host was told to stop, and the effect, which
    /// stays listed and valid, has no visual (`RemoveVisualEffect` 0x007A0150: only for a visual that is made,
    /// 0x007A0162; at once where the holder's immediate byte is set, 0x007A0169).
    #[test]
    fn what_stopping_an_effects_visual_tells_the_host() {
        let with = |visual| EffectData {
            visual,
            ..names_in_engine_arguments(ROW, DURATION_PERMANENT)
        };
        let ended = || EffectData {
            invalid: true,
            ..with(Visual::Playing)
        };
        // (the case, the effect, whether its holder is being emptied, what the host is told to stop)
        let cases = [
            (
                "a visual that plays is stopped, to fade out",
                with(Visual::Playing),
                false,
                Some(false),
            ),
            (
                "one the host has not yet made is stopped too",
                with(Visual::Asked),
                false,
                Some(false),
            ),
            (
                "an effect with no visual has nothing stopped",
                with(Visual::None),
                false,
                None,
            ),
            (
                "on a holder being emptied the visual goes at once",
                with(Visual::Playing),
                true,
                Some(true),
            ),
            (
                "an ended effect's visual is stopped as a valid one's is",
                ended(),
                false,
                Some(false),
            ),
        ];
        for (name, e, emptied, stopped) in cases {
            let was_invalid = e.invalid;
            let (mut w, c, id) = holding(e);
            if emptied {
                w.effect_events.keeping.push(c);
            }
            stop(&mut w, c, id);
            let expected: Vec<(u32, i32, bool)> = stopped.map(|immediate| (c, id, immediate)).into_iter().collect();
            assert_eq!(w.visuals.stops(), expected, "{name}");
            assert_eq!(listed(&w, c).visual, Visual::None, "{name}");
            let effects = w.get(c).unwrap().effects.with_invalid();
            assert_eq!(
                (effects.len(), effects[0].invalid),
                (1, was_invalid),
                "{name}: the effect stays as it is"
            );
            stop(&mut w, c, id);
            assert_eq!(
                w.visuals.stops(),
                expected,
                "{name}: a visual stopped is not stopped again"
            );
        }
    }

    /// Each case: an effect of a type that names a row in its engine arguments is handed to a creature; then the row it
    /// shows. Only the types whose apply reaches `StartEffectVisual` 0x0079FC10 show it: the scripted types (from
    /// `RaiseApplyEffect`, 0x007A0078) and the paralysis (0x007A05D7); a camera shake's, a movement rate's and a fade's
    /// applies make no visual, whatever row the effect names (a slowed creature's SLOW_VFX shows nothing).
    #[test]
    fn which_types_show_the_visual_they_name_in_their_engine_arguments() {
        use crate::game::effects::animation::TYPE_PARALYZE;
        use crate::game::effects::life::TYPE_CAMERA_SHAKE;
        use crate::game::effects::totals::{TYPE_ALPHA, TYPE_MOVEMENT_RATE, TYPE_MOVEMENT_RATE_DEBUFF};
        let cases = [
            ("a scripted type shows it", SCRIPTED, Some(ROW)),
            ("a paralysis shows it", TYPE_PARALYZE, Some(ROW)),
            ("a camera shake shows none", TYPE_CAMERA_SHAKE, None),
            ("a movement rate shows none", TYPE_MOVEMENT_RATE, None),
            ("a fade shows none", TYPE_ALPHA, None),
            ("a movement rate's debuff shows none", TYPE_MOVEMENT_RATE_DEBUFF, None),
        ];
        for (name, effect_type, row) in cases {
            let (mut w, c) = holder(Holder::Near);
            let e = EffectData {
                kind: effect_type,
                ..names_in_engine_arguments(ROW, DURATION_TEMPORARY)
            };
            Functions::new(&mut w).hold_effect(c, e);
            assert_eq!(listed(&w, c).shown_row(), row, "{name}");
            let shown: Vec<(u32, i32, i32)> = row.map(|row| (c, 1, row)).into_iter().collect();
            assert_eq!(w.visuals.shown(), shown, "{name}");
        }
    }

    /// The lengths of a picture's clips: an impact of 1 s, a duration clip of 4 s, a fade of 2 s.
    fn clips() -> Clips {
        let mut clips = [0.0; DONE];
        clips[IMPACT] = 1.0;
        clips[DURATION] = 4.0;
        clips[CESSATION] = 2.0;
        clips
    }

    /// Each case: the host says it has made the picture of a listed temporary effect of 10 s; then the effect's visual
    /// and its duration (`FitDurationToVisual` 0x0079FA70, made for a visual effect that is not held: a temporary one
    /// ends the fade's length early).
    #[test]
    fn what_the_hosts_word_that_a_picture_is_made_changes() {
        let visual = |state| EffectData {
            visual: state,
            ..names_its_row(TYPE_VISUAL_EFFECT, DURATION_TEMPORARY)
        };
        let held_for_the_fit = || {
            let mut e = visual(Visual::Asked);
            put(&mut e.marks, HELD, 0, 1);
            e
        };
        let scripted = || EffectData {
            visual: Visual::Asked,
            ..names_in_engine_arguments(ROW, DURATION_TEMPORARY)
        };
        let ended = || EffectData {
            invalid: true,
            ..visual(Visual::Asked)
        };
        // (the case, the effect, its visual after, its duration in seconds after)
        let cases = [
            (
                "a visual effect's visual plays, and it ends the fade's length early",
                visual(Visual::Asked),
                Visual::Playing,
                8.0,
            ),
            (
                "a second word fits nothing again",
                visual(Visual::Playing),
                Visual::Playing,
                10.0,
            ),
            (
                "a visual stopped meanwhile stays stopped",
                visual(Visual::None),
                Visual::None,
                10.0,
            ),
            (
                "a conjure's visual effect, marked held, plays and keeps its duration",
                held_for_the_fit(),
                Visual::Playing,
                10.0,
            ),
            (
                "an effect of another type plays and keeps its duration",
                scripted(),
                Visual::Playing,
                10.0,
            ),
            ("an ended effect is left as it is", ended(), Visual::Asked, 10.0),
        ];
        for (name, e, visual_after, duration_after) in cases {
            let (mut w, c, id) = holding(e);
            picture_made(&mut w, c, id, clips());
            assert_eq!(listed(&w, c).visual, visual_after, "{name}");
            assert_eq!(listed(&w, c).duration, duration_after, "{name}");
            assert_eq!(listed(&w, c).duration_type, DURATION_TEMPORARY, "{name}");
        }
    }

    /// Each case: a load has filled an object's list with one effect, as a save holds it: valid, with no visual, the
    /// row a made visual had still named in its engine arguments. Then whether the effect shows a visual once the
    /// load's visuals are made (the visual's share of the placement's `ApplyAllEffects` 0x007A17D0), and so whether
    /// the host draws it when the object's graphics are placed. The effect is otherwise left as the save has it.
    #[test]
    fn which_loaded_effects_show_a_visual() {
        let saved_visual = |duration_type| {
            let mut e = names_its_row(TYPE_VISUAL_EFFECT, duration_type);
            e.engine.ints = vec![0, 0, ROW];
            e
        };
        // (the case, the holder, the effect, the row it shows)
        let cases = [
            (
                "a visual effect shows its row",
                Holder::Near,
                saved_visual(DURATION_PERMANENT),
                Some(ROW),
            ),
            (
                "a scripted effect that names a row shows it",
                Holder::Near,
                names_in_engine_arguments(ROW, DURATION_TEMPORARY),
                Some(ROW),
            ),
            (
                "a scripted effect that names none shows nothing",
                Holder::Near,
                names_in_engine_arguments(0, DURATION_TEMPORARY),
                None,
            ),
            (
                "an innate visual effect of a dead holder shows nothing",
                Holder::Dead,
                saved_visual(DURATION_INNATE),
                None,
            ),
            (
                "an instant effect's visual was played before the save",
                Holder::Near,
                saved_visual(DURATION_INSTANT),
                None,
            ),
            (
                "a marker's is left to its holder's first update",
                Holder::Near,
                EffectData {
                    kind: TYPE_INTERACTIVE_MARKER,
                    ..saved_visual(DURATION_INNATE)
                },
                None,
            ),
            (
                "a visual effect that was never applied (stored on an item not worn) shows nothing until it is",
                Holder::Near,
                names_its_row(TYPE_VISUAL_EFFECT, DURATION_PERMANENT),
                None,
            ),
        ];
        for (name, how, e, row) in cases {
            let (mut w, c) = holder(how);
            let id = e.id;
            let saved = e.clone();
            let o = w.get_mut(c).unwrap();
            o.effects.with_invalid_mut().push(e);
            make_loaded(o);
            let pictures: Vec<(i32, i64)> = row.map(|row| (id, i64::from(row))).into_iter().collect();
            assert_eq!(held_pictures(&w, c), pictures, "{name}");
            let loaded = EffectData {
                visual: Visual::None,
                ..w.get(c).unwrap().effects.with_invalid().last().unwrap().clone()
            };
            assert_eq!(loaded, saved, "{name}: nothing of the effect but its visual is written");
            assert!(w.visuals.is_empty(), "{name}: the host is told nothing by a load");
        }
    }

    /// A loaded visual effect's duration is the save's: the host's word that its picture is made fits nothing, the
    /// save having kept the fitted duration (the exe fits it again, its started byte not being saved: left as it was,
    /// to be checked against the running game).
    #[test]
    fn a_loaded_effects_duration_is_not_fitted_again() {
        let (mut w, c) = holder(Holder::Near);
        let mut e = names_its_row(TYPE_VISUAL_EFFECT, DURATION_TEMPORARY);
        e.engine.ints = vec![0, 0, ROW];
        let o = w.get_mut(c).unwrap();
        o.effects.with_invalid_mut().push(e);
        make_loaded(o);
        picture_made(&mut w, c, 1, clips());
        assert_eq!(listed(&w, c).duration, 10.0);
    }

    /// The pictures a holder's graphics make when they are placed are those of its valid, lasting effects whose
    /// visual is made and begun: not an ended effect's, not an instant one's (played once from its apply), not a held
    /// one's, not a stopped one's.
    #[test]
    fn the_pictures_a_holders_graphics_make_when_placed() {
        let with = |id, visual| EffectData {
            id,
            visual,
            ..names_in_engine_arguments(ROW, DURATION_PERMANENT)
        };
        let (mut w, c) = holder(Holder::Near);
        w.get_mut(c).unwrap().effects = vec![
            with(1, Visual::Playing),
            with(2, Visual::Asked),
            with(3, Visual::None),
            EffectData {
                invalid: true,
                ..with(4, Visual::Playing)
            },
            EffectData {
                duration_type: DURATION_INSTANT,
                ..with(5, Visual::Asked)
            },
            held(with(6, Visual::Asked)),
        ]
        .into();
        assert_eq!(held_pictures(&w, c), [(1, i64::from(ROW)), (2, i64::from(ROW))]);
    }
}
