//! Effects (dev/plan.md, workstream 8): engine structure 3 (script.ldf), an effect's type, its
//! creator, ability, duration, flags and animation, and its arguments by index, made by `Effect`
//! and its setters and kept on the object it is applied to.
//!
//! Applying and removing, as the exe does it (DAOLib's dev/COMBAT.md, "Effects"): an effect of the
//! engine's own types with a handler in the manager's table (1, 2 and 4 to 11; `apply::has_handler`) is handled natively and
//! raises no event (the death effect, 7, raises its own); any other type, 3 included, raises
//! `EVENT_TYPE_APPLY_EFFECT` (33) at once on the target's own event script, the effect as the
//! event's effect 0 (`GetCurrentEffect`), and is kept on the target's list after it unless the
//! script said it does not hold (`SetIsCurrentEffectValid(FALSE)`): during the event the effect is
//! not yet in `GetEffects`. Removing one of those (`RemoveEffect` and kin, or its time running out) raises
//! `EVENT_TYPE_REMOVE_EFFECT` (34) at once the same way, then takes it out; a native type's removal raises none. Every effect applied is
//! listed (`EffectsManager::AddEffect` 0x007A1920), a refused one invalid; an instant one, and any invalid one, is dropped by
//! its holder's next age; one of duration type 2 ends at its duration; both when the host calls [`expire_effects`].

use crate::math::Vec3;
pub mod animation;
pub(crate) mod apply;
pub(crate) use apply::{
    apply_all_effects, has_top_death_effect, request_equipped_items_effects_active, request_resume_effects,
    set_equipped_items_effects_active, stop_all_effect_visuals,
};
pub use apply::{apply_requested_effects, select_top_effect_visual, set_effects_active};
pub mod death;
mod hand_items;
pub(crate) mod script_commands;
#[cfg(test)]
pub(crate) use hand_items::{GHOST_ABILITY, STEALTH_ABILITY};
pub(crate) use hand_items::{
    build_model_effects, reapply_hand_item_effects, refresh_hand_item_stealth, set_stealth_enabled,
};
pub(crate) mod manager;
pub mod paperdoll;
mod property_vfx;

pub mod holder;
pub mod projectiles;

#[cfg(test)]
mod contract_tests;
#[cfg(test)]
mod tests;

use crate::scripting::commands::Functions;
use crate::world::World;
use crate::world::state::object::ObjectType;
use death::finish_death;

/// The type byte of an effect's handle (ENGINE_STRUCTURE_3, 0x10 up).
pub const EFFECT: u8 = 0x13;

/// script.ldf's `EFFECT_DURATION_TYPE_INSTANT`, `_TEMPORARY` and `_DEATH`.
pub const DURATION_INSTANT: i32 = 1;
pub const DURATION_TEMPORARY: i32 = 2;
pub const DURATION_DEATH: i32 = 6;

/// The last of the engine's native effect types (1 to 11: VISUAL_EFFECT 4, AOE 5, CAMERA_SHAKE 6,
/// DEATH 7, PARALYZE 8, MOVEMENT_RATE 9, ALPHA 10, MOVEMENT_RATE_DEBUFF 11), which raise no
/// APPLY_EFFECT event.
const LAST_NATIVE: i32 = 11;

/// effects.gda's number among the m2da tables.
const TABLE_EFFECTS: i32 = 136;

use crate::TABLE_APPEARANCE;

/// script.ldf's `EFFECT_FLAG_*`: what an effect disables in its holder (`GetEffectsFlags`; effects.gda's `Flags`).
pub const FLAG_DISABLE_COMBAT: i32 = 4;
pub const FLAG_DISABLE_TALENTS: i32 = 8;
pub const FLAG_DISABLE_SPELLS: i32 = 16;
pub const FLAG_DISABLE_SKILLS: i32 = 32;
pub const FLAG_DISABLE_ITEMS: i32 = 64;
pub const FLAG_DISABLE_INPUT: i32 = 128;

/// `CGameEffect::ConsidersHostile` (0x00A653B0): whether an effect of type `kind` counts as hostile, its effects.gda
/// (table 0x88) `BConsiderHostile` (column hash 0x1F420294) at the type's row not 0, through `GetEffectsTableInt`
/// (0x00A65260) with the default 0: false with no tables, no row or no cell.
pub fn considers_hostile(data: Option<&dyn crate::world::game::Data>, kind: i32) -> bool {
    data.and_then(|d| d.m2da_int(TABLE_EFFECTS, "BConsiderHostile", kind, ""))
        .unwrap_or(0)
        != 0
}

/// The flags of an object's valid effects together (the exe's 0x00A64740 over the effects holder, `EffectList::GetEffectFlags`
/// 0x00A646E0 OR-ing each listed effect's +0x3C and skipping the invalid ones, +0x48 not 0) with, for a creature, its base flags (0x006A9000: its appearance record's row +0xA0 of the table at
/// 0x00C0CB78, effect_access.md, "GetEffectsFlags"): 0 for an area, the module or an object not there. The word is
/// apr_base's `DefaultEffectFlags`: the appearance entry's loader (`AppearanceCache::AppearanceEntry` vfunction2) reads
/// the column hash 0x88D2A3E7 into +0xA0 at 0x0074842D-0x0074843C.
pub fn effects_flags(world: &World, data: Option<&dyn crate::world::game::Data>, object: u32) -> i32 {
    world
        .get(object)
        .filter(|o| !matches!(o.kind, ObjectType::Area | ObjectType::Module))
        .map_or(0, |o| {
            let base = if o.kind == ObjectType::Creature {
                data.and_then(|d| d.m2da_int(TABLE_APPEARANCE, "DefaultEffectFlags", o.appearance, ""))
                    .unwrap_or(0)
            } else {
                0
            };
            o.effects
                .list
                .iter()
                .filter(|e| !e.invalid)
                .fold(base, |f, e| f | e.flags)
        })
}

/// `CCParty::GetCommonEffectFlags` (0x0062FFC0): the flags every selected creature has, the AND of each one's
/// [`effects_flags`] (`EffectsHolder::GetEffectsFlags` 0x00A64740: its apr_base `DefaultEffectFlags` OR its valid effects'
/// flags) over the selection (`CCParty` +0x194), from 0xFFFFFFFF: with nobody selected it is all ones (DAOLib dev/GUI.md,
/// "The cursor"). The attack cursor tests its bit 4 ([`FLAG_DISABLE_COMBAT`], `test bl, 4` at 0x0070CE4A).
pub fn common_effect_flags(world: &World, data: Option<&dyn crate::world::game::Data>) -> i32 {
    crate::game::party::selection::selection(world)
        .into_iter()
        .fold(-1, |all, o| all & effects_flags(world, data, o))
}

/// How long a death left to the default takes, in seconds: a host that plays no death animation
/// has its creatures' deaths finished this long after the death effect took them (a stand-in for
/// the animation's length, not the game's).
pub const DEATH_DELAY: f64 = 2.0;

/// The `EFFECT_TYPE_*` the engine's own constructors make (effect_constants_h.nss; the exe's
/// ScriptCommand::EFFECT* give the same numbers).
pub(crate) const TYPE_DEATH: i32 = 7;
pub(crate) const TYPE_AOE: i32 = 5;
/// script.ldf's `EFFECT_TYPE_UPKEEP` (0x3F8, as the effects manager tests it).
pub(crate) const TYPE_UPKEEP: i32 = 1016;
pub(crate) const TYPE_MODIFY_PROPERTY: i32 = 1012;
pub(crate) const TYPE_DAMAGE: i32 = 1013;
pub(crate) const TYPE_IMPACT: i32 = 1024;
pub(crate) const TYPE_DECREASE_PROPERTY: i32 = 1058;

/// script.ldf's `PROPERTY_VALUE_TOTAL` and `PROPERTY_VALUE_MODIFIER`.
#[cfg(test)]
const VALUE_TOTAL: i32 = 1;
#[cfg(test)]
const VALUE_BASE: i32 = 2;
const VALUE_MODIFIER: i32 = 4;

/// script.ldf's `EFFECT_DURATION_TYPE_PERMANENT`, `_EQUIPPED`, `_INNATE`: what the exe's Prepare
/// makes an unknown duration type, and the kinds (with DEATH) the removals leave be.
pub(crate) const DURATION_PERMANENT: i32 = 3;
pub(crate) const DURATION_EQUIPPED: i32 = 4;
/// The `itemprps` id an item holds as its shown property visual when it has none (`CCItem::InitDefaults` 0x00752E90).
pub(crate) const NO_PROPERTY_VFX: i32 = 200_000;
/// An effect of what the object is: a creature's crust effect, creature_core's on spawn.
pub const DURATION_INNATE: i32 = 5;

/// script.ldf's `EFFECT_TYPE_VISUAL_EFFECT`: its row of the visual effects table in int 0.
pub const TYPE_VISUAL_EFFECT: i32 = 4;

/// The engine's own arguments of an effect (`SetEffectEngine*`), kept apart from the scripts'
/// (the exe's second `CDataArrays` at effect+0x54: DAOLib dev/script_commands/effect_access.md).
/// Nothing here reads them yet but the visual effect's row (int 2).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EngineArguments {
    pub ints: Vec<i32>,
    pub floats: Vec<f32>,
    pub objects: Vec<u32>,
    pub vectors: Vec<Vec3>,
}

/// The arrays of an effect no script command or handler here reads or writes, kept as a save has them so that a saved effect is
/// written back whole (the record's writer 0x00A65490 writes all seven arrays of each of its two sets at 0x00A655B7): the
/// strings and the quaternions of the engine's arguments, and the bools and quaternions of the script's. The engine's bools
/// are not here: they are the flag list the rules read and write ([`EffectData::marks`]). Boxed on the effect: nearly every
/// effect has none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeptArrays {
    pub engine_strings: Vec<String>,
    pub engine_quaternions: Vec<[f32; 4]>,
    pub bools: Vec<i32>,
    pub quaternions: Vec<[f32; 4]>,
}

/// One holder's effects in the order added: the exe's `EffectList` (0x14 bytes, 0x00A64880; an object's at +0x158, an
/// area's behind its holder at +0xCC). An effect stays listed after it is refused or ended, invalid (+0x48), until its
/// holder's update drops it (`AgeEffect` 0x007A0B10), so a reader chooses what it walks: [`Self::valid`], as the exe's
/// walks with the matcher `InvalidWordIs` 0 (0x006953E0) and its collections with includeInvalid 0
/// (`CollectMatchingEffects` 0x00A64950) do, or [`Self::with_invalid`], every effect listed, for the few of the exe's
/// readers that ask no validity. The list itself is the effects code's alone.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EffectList {
    pub(crate) list: Vec<EffectData>,
}

impl EffectList {
    /// The holder's valid effects, in list order: what the scripts' queries, the flags and every rule that asks whether
    /// an effect is on the holder see.
    pub fn valid(&self) -> impl Iterator<Item = &EffectData> {
        self.list.iter().filter(|e| !e.invalid)
    }

    /// [`Self::valid`], to change them in place.
    pub fn valid_mut(&mut self) -> impl Iterator<Item = &mut EffectData> {
        self.list.iter_mut().filter(|e| !e.invalid)
    }

    /// The holder's valid effect of an id (`EffectMatcher::IdIs` 0x006517B0 with `InvalidWordIs` 0): an ended twin of the
    /// id still listed is passed over.
    pub fn valid_of(&self, id: i32) -> Option<&EffectData> {
        self.valid().find(|e| e.id == id)
    }

    /// [`Self::valid_of`], to change it in place.
    pub fn valid_of_mut(&mut self, id: i32) -> Option<&mut EffectData> {
        self.valid_mut().find(|e| e.id == id)
    }

    /// Every effect listed, the invalid ones too (refused, or ended and waiting for the holder's update): for a reader
    /// that asks no validity in the exe, and for looking at the list itself.
    pub fn with_invalid(&self) -> &[EffectData] {
        &self.list
    }

    /// The list itself, to be written: a load's fill (`EffectList::ReadFromSave` 0x00A64B10), a tool's.
    pub fn with_invalid_mut(&mut self) -> &mut Vec<EffectData> {
        &mut self.list
    }
}

impl From<Vec<EffectData>> for EffectList {
    fn from(list: Vec<EffectData>) -> Self {
        Self { list }
    }
}

impl FromIterator<EffectData> for EffectList {
    fn from_iter<I: IntoIterator<Item = EffectData>>(effects: I) -> Self {
        Self {
            list: effects.into_iter().collect(),
        }
    }
}

/// A test sets up and looks at the list itself.
#[cfg(test)]
impl std::ops::Deref for EffectList {
    type Target = Vec<EffectData>;
    fn deref(&self) -> &Vec<EffectData> {
        &self.list
    }
}

#[cfg(test)]
impl std::ops::DerefMut for EffectList {
    fn deref_mut(&mut self) -> &mut Vec<EffectData> {
        &mut self.list
    }
}

#[cfg(test)]
impl<'a> IntoIterator for &'a EffectList {
    type Item = &'a EffectData;
    type IntoIter = std::slice::Iter<'a, EffectData>;
    fn into_iter(self) -> Self::IntoIter {
        self.list.iter()
    }
}

#[cfg(test)]
impl PartialEq<Vec<EffectData>> for EffectList {
    fn eq(&self, other: &Vec<EffectData>) -> bool {
        &self.list == other
    }
}

/// An effect's contents.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EffectData {
    /// Which effect this is (`GetEffectID`, `RemoveEffect`): given when it is made, from one
    /// counter for the game (the exe's 0x00C1CF10, from 1, never -1), 0 for a type-0 effect; a
    /// copy keeps it, so every copy of one effect, applied or not, has the same id
    /// (effect_access.md).
    pub id: i32,
    pub kind: i32,
    pub creator: u32,
    pub ability: i32,
    pub duration_type: i32,
    pub duration: f32,
    pub flags: i32,
    /// The effect's animation priority (+0x38): read from effects.gda's `Priority` column for a type of 12 and up
    /// (`CGameEffect::ReadEffectRow` 0x00A650C0, `JL` at 0x00A650E2 skipping the native types), set by the paralysis handler
    /// (998, 0x007A05D0) and the death handler (999, 0x007A1326), read back as a save has it (0x40EC into +0x38, 0x00A656F0);
    /// [`animation::animation_priority`] answers from it.
    pub priority: i32,
    /// The effect's engine flag list (the `CDataArrays` at +0x54, its +0xC: `CDataArrays::SetFlag` 0x00A5B890 and `GetFlag`
    /// 0x00A5A280; not the flags word): the sync flags at 0 to 2, the camera and death flag at 3, the spawned-dead mark at 4,
    /// the held flag at 5. The one list: a save writes it as the engine set's bools (`CDataArrays::WriteToSave` 0x00A5AA60
    /// writes +0xC) and a load fills it from them.
    pub marks: Vec<i32>,
    pub animation: i32,
    pub ints: Vec<i32>,
    pub floats: Vec<f32>,
    pub objects: Vec<u32>,
    pub strings: Vec<String>,
    /// Its script vectors: an effect applied at a location has the location's position in 0 and
    /// its orientation in 1 (here `[facing, 0, 0]`, a location keeping a facing).
    pub vectors: Vec<Vec3>,
    /// The arrays no script command reaches, kept as a save has them (see [`KeptArrays`]); none where all are empty.
    pub kept: Option<Box<KeptArrays>>,
    /// The engine's arguments (`SetEffectEngine*`).
    pub engine: EngineArguments,
    /// Its invalid word (+0x48): set by `SetIsCurrentEffectValid(FALSE)` and by its removal, as
    /// its REMOVE_EFFECT begins; `IsEffectValid` and `GetHasEffects` pass over an invalid one.
    pub invalid: bool,
    /// The effect was invalid (+0x48 not 0) when `EffectList::AddEffect` (0x00A64900) listed it, so it did not become the list's
    /// top (`JNZ` at 0x00A6492B): [`animation::top_animation_effect`] passes over it until the top is found again
    /// ([`animation::remove_effect`], `EffectList::RemoveEffect` 0x00A64840 of the top).
    pub top_skipped: bool,
    /// A visual effect's visual stopped while the effect stays listed and valid: +0x74's handle killed by the type-4
    /// remove handler (0x007A0150), which the death effect's apply runs on the innate ones through the walker's callback
    /// 0x007A0C50 (it returns 3: kept). The host draws nothing of a stopped effect ([`Self::visual_row`] is `None`); the
    /// death effect's removal (0x007A1410) starts it again. The holder's `StopAllEffectVisuals` (0x007A0750) stops the visual of
    /// any type so, and `StartEffectVisual` (0x0079FC10, [`Self::start_effect_visual`]) makes it again.
    pub visual_stopped: bool,
    /// Whether its visual's length has been fitted to it (+0x50: cleared where the visual is made, 0x007A00A0, set by its
    /// first age, 0x007A0B71). The host does the fit, having the clips (vfx.rs, FitDurationToVisual 0x0079FA70).
    pub visual_fitted: bool,
    /// When a temporary effect ends, on the world's clock (`World::now`, seconds): set when it is
    /// applied, its duration on.
    pub ends: Option<f64>,
}

impl EffectData {
    /// How far into its duration a save says the effect is (its TimeIndex): the duration less the time it has left on
    /// the world's clock, never below 0; 0 for one with no end.
    pub fn saved_time_index(&self, now: f64) -> f32 {
        self.ends
            .map_or(0.0, |end| (f64::from(self.duration) - (end - now)).max(0.0) as f32)
    }

    /// When an effect a save holds ends on the world's clock: a temporary one what is left of its duration from `now`
    /// (the duration less its TimeIndex, never below 0); any other never.
    pub fn loaded_ends(duration_type: i32, duration: f32, time_index: f32, now: f64) -> Option<f64> {
        (duration_type == DURATION_TEMPORARY).then(|| now + f64::from((duration - time_index).max(0.0)))
    }

    /// The visual effects table's row this effect shows while it is held, if any: its engine int 2
    /// (`EFFECT_INTEGER_VFX`), made a visual by 0x0079FC10 when above 0 on a valid effect (+0x48 clear): the row, scale
    /// and tint read by 0x0079F540, the visual made through the holder's slot 0x40, its handle kept at +0x74; otherwise
    /// engine int 2 is set to 0 (DAOLib dev/COMBAT.md, "Which effects reach it", 8cc56dc). It is reached by every type
    /// without an apply handler, the scripted types 1000 and up (0x007A0E30 → `EffectsHolder::RaiseApplyEffect`
    /// 0x0079FE90 → 0x0079FC10): a damage over time's crust (fire's 10, `_EffectDOT`), a cone's (`EffectConeCasting`,
    /// type 1030); and by the handlers of types 5 (0x007A0348) and 8, paralysis (0x007A05D7; spell_cone's
    /// CONE_OF_COLD_FROZEN_VFX); type 4's start writes its row there itself (0x007A00A0); and by type 7's, the death
    /// (0x007A12E0 calls RaiseApplyEffect 0x0079FE90 at 0x007A1371 for any non-null effect, and 0x0079FE90 always ends in
    /// 0x0079FC10 at 0x007A0078; its only callers are 0x007A110F, no handler, and 0x007A1371; lib-agent-2), though a death
    /// draws nothing unless its engine int 2 was set: the engine's own death, `ApplyDeathEffect` (0x007A1A40), writes only int 0
    /// (`CDataArrays::SetInteger(0, 1)`, 0x007A1A89), and the engine ints a script's effect carries are the script's. Types 2, 6, 9, 10 and 11 never reach it (so a movement rate's, type 9, spell_cone's SLOW_VFX, shows nothing); type 1's handler is not
    /// read and shows none here. 0x007C4A60's refusal (an INSTANT effect on a
    /// target whose slot 0x64 answers above 2) is [`should_start_effect_visual`], applied where the host makes an instant's picture.
    pub fn visual_row(&self) -> Option<i32> {
        let shows = self.reaches_start_effect_visual();
        self.engine
            .ints
            .get(START_VISUAL_INT)
            .copied()
            .filter(|&row| shows && row > 0 && !self.invalid && !self.visual_stopped && !self.held())
    }

    /// The scale its visual is made at (`CGameEffect::GetVisualParams` 0x0079F540: engine float 3, CALL 0x00A5A250 at 0x0079F582,
    /// stored at params+8): 1.0 where it is below 1e-6 (0x00B21160, the `FCOMP`/`JP` at 0x0079F592-0x0079F59D; an unset float
    /// reads 0).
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

    /// Whether the apply of its type reaches `StartEffectVisual` (0x0079FC10): a visual effect, types 5, 8 and the death, and
    /// the scripted types above the native ones (see [`Self::visual_row`]).
    pub fn reaches_start_effect_visual(&self) -> bool {
        matches!(
            self.kind,
            TYPE_VISUAL_EFFECT | TYPE_AOE | animation::TYPE_PARALYZE | TYPE_DEATH
        ) || self.kind > LAST_NATIVE
    }

    /// `EffectsManager::StartEffectVisual` (0x0079FC10), the refusal half: the row an effect's visual is made of, else engine int 2
    /// written 0 (`CDataArrays::SetInteger(2, 0)` at 0x0079FCD5, reached by the jumps at 0x0079FC4B for a row of 0 or less, at 0x0079FC55
    /// for an invalid effect and at 0x0079FC67 for `ShouldStartEffectVisual`'s refusal, `refused`), so a later read of the effect's
    /// engine int 2 answers 0. The host makes the picture from the row ([`Self::visual_row`]). A visual made writes its new handle
    /// at +0x74 (the holder's slot 0x40's answer), whatever handle was there (no test of +0x74 first), so a visual stopped
    /// (`RemoveVisualEffect` 0x007A0150, as `StopAllEffectVisuals` 0x007A0750 runs it) is made again: [`Self::visual_stopped`] cleared.
    pub fn start_effect_visual(&mut self, refused: bool) -> Option<i32> {
        let row = self.engine.ints.get(START_VISUAL_INT).copied().unwrap_or(0);
        if row > 0 && !self.invalid && !refused {
            self.visual_stopped = false;
            return Some(row);
        }
        put(&mut self.engine.ints, START_VISUAL_INT, 0, 0);
        None
    }

    /// Whether its visual is held (its engine int 5 is 1, [`HELD`]): made, not yet started. The visual's maker
    /// (`EffectsManager::StartEffectVisual` 0x0079FC10) passes engine int 5 to the visual's creation as its held argument
    /// (`CGameEffect::GetVisualParams` 0x0079F540), so an effect with it set shows nothing until started. A use's conjure
    /// effect is held from the use's start until its conjure begins ([`add_conjure_effect`], [`start_held_visual_effect`]).
    pub fn held(&self) -> bool {
        self.engine.ints.get(HELD).copied() == Some(1)
    }

    /// `EffectsManager::IsHeldOrNonVisualEffect` (0x0079F380): false only for a visual effect (type, +0x24, of
    /// [`TYPE_VISUAL_EFFECT`]: `CMP ESI,4` at 0x0079F398) whose engine flag [`HELD`] (`GetFlag(5)` of +0x54, CALL at
    /// 0x0079F38D) is not 1 (`CMP EAX,1; SETZ` at 0x0079F392); a flag never set reads 0. `AgeEffect` (0x007A0B10) fits
    /// the duration to the visual (`FitDurationToVisual` 0x0079FA70) only where this is false.
    pub fn is_held_or_non_visual_effect(&self) -> bool {
        self.kind != TYPE_VISUAL_EFFECT || self.marks.get(HELD).copied() == Some(1)
    }
}

/// The engine float holding a visual's scale: `PUSH 0x3` at 0x0079F57E before `GetFloat` (0x0079F582).
const VISUAL_SCALE_FLOAT: usize = 3;

/// The scale below which `GetVisualParams` uses 1.0: the float at 0x00B21160 (1e-6), compared at 0x0079F592.
const VISUAL_SCALE_MINIMUM: f32 = 1e-6;

/// The engine integer that says a visual has a tint: `GetInteger(4)` tested at 0x0079F55B.
const VISUAL_TINT_INT: usize = 4;

/// The engine vector holding a visual's tint: `PUSH 0x3` at 0x0079F563 before `GetVector` (0x0079F567).
const VISUAL_TINT_VECTOR: usize = 3;

/// The engine integer holding an effect's visual row: `PUSH 0x2` at 0x0079FCD7, the `SetInteger` of `StartEffectVisual`'s refusal.
const START_VISUAL_INT: usize = 2;

/// The model level of detail above which an instant effect's visual is refused (`EffectsHolder::ShouldStartEffectVisual` 0x007C4A60:
/// `CMP EAX, 0x2` at 0x007C4A75, `JLE` at 0x007C4A78 keeps the visual for a level of 2 or less).
pub const INSTANT_VISUAL_LAST_LEVEL: i32 = 2;

/// `EffectsHolder::ShouldStartEffectVisual` (0x007C4A60): false only for an INSTANT effect (duration type, +0x28, 1: 0x007C4A64)
/// on a holder whose slot 0x64 (`GetModelLodLevel` 0x00695DE0: -1 for no model) answers above 2 (0x007C4A75); true for any
/// other. Called by `StartEffectVisual` (CALL 0x0079FC5D) and `ApplyVisualEffect` (CALL 0x007A00DA).
pub fn should_start_effect_visual(duration_type: i32, model_level: i32) -> bool {
    !(duration_type == DURATION_INSTANT && model_level > INSTANT_VISUAL_LAST_LEVEL)
}

/// The index of the engine arguments' flag and integer that hold an effect's visual (+0x54's flag 5 and int 5, both set
/// to 1 by `Commands::UseAbilityStart` 0x00743F50 at 0x00744775 and 0x00744780; the int cleared by the start,
/// `StartHeldVisualCallback` 0x0079F3B0).
pub const HELD: usize = 5;

/// The effect events being run at once, kept on the world because each runs in its own nested
/// `Functions` (and through `HandleEvent`, which hands a copy of the event on to rules_core), so
/// nothing on the script's own `Functions` or event reaches back to the code that raised it.
///
/// `valid` is the validity of the effect whose APPLY_EFFECT (or REMOVE_EFFECT) event is running:
/// set TRUE before the event, written by `SetIsCurrentEffectValid` (the exe writes the effect's
/// own invalid word, `ScriptCommand::SETISCURRENTEFFECTVALID` 0x00660580), read after it. Each raise
/// saves the one before and restores it, so an effect applied from inside another's handler has its
/// own. None while no effect event runs: then `SetIsCurrentEffectValid` marks only the effect of the
/// caller's own current event, which no raise reads.
#[derive(Debug, Default)]
pub(crate) struct Running {
    pub(crate) valid: Option<bool>,
    /// The effects whose REMOVE_EFFECT is running (holder, id): a handler removing its own effect
    /// again raises nothing more.
    removing: Vec<(u32, i32)>,
    /// The holders whose keep byte (+5) is set: `SEffectsHolder::RemoveAllEffects` (0x007A1710) sets it round its walk
    /// (0x007A171F, cleared at 0x007A1730), and RemoveItemVisualEffect and RemoveAllItemVisualEffects (0x006748B1, 0x00674953:
    /// the item's +0x75) round theirs. `RemoveVisualEffect` (0x007A0150) hands it to the visual's removal as `immediate`.
    keeping: Vec<u32>,
    depth: u32,
    /// The last effect id given (`EffectData::id`).
    pub(crate) last_id: i32,
}

/// The effect counter a save keeps (`SavegameEffectStartingID` 16626, in the game's state: the id the next effect made takes).
pub fn effect_counter(world: &World) -> i32 {
    match world.effect_events.last_id.wrapping_add(1) {
        -1 | 0 => 1,
        n => n,
    }
}

/// The effect counter put back from a save (DAOLib dev/SAVES.md, load step 5: 1 when the save has none): the next effect
/// made takes `next`, so it does not number from 1 beside the restored effects under their saved ids.
pub fn restore_effect_counter(world: &mut World, next: i32) {
    world.effect_events.last_id = next.max(1).wrapping_sub(1);
}

/// An effect's creator as Prepare (0x0065C760) and ApplyEffectVisualEffect (0x0079F410) store it: an area of effect
/// stands for its own creator (+0x4AC; effect_access.md), anything else as given.
pub(crate) fn creator_of(world: &World, creator: u32) -> u32 {
    world
        .get(creator)
        .and_then(|o| o.aoe.as_ref())
        .map_or(creator, |a| a.creator)
}

/// A visual effect the engine applies itself, not a script: an ability's conjure effect
/// (abi_base's ConjureVFX), a temporary type-4 effect on the caster for the conjure's length,
/// made as the use begins and running with its conjure (0x007445A7 in 0x00743F50, 0x007A66A0;
/// lib-agent-2's reading, DAOLib's dev/EFFECTS.md). The host draws it while it is kept.
pub fn apply_visual_effect(
    functions: &mut Functions<'_>,
    target: u32,
    row: i32,
    duration_type: i32,
    duration: f32,
    ability: i32,
) {
    let e = EffectData {
        kind: TYPE_VISUAL_EFFECT,
        creator: target,
        ability,
        duration_type,
        duration,
        ints: vec![row],
        ..EffectData::default()
    };
    functions.apply_effect_on_object(target, e);
}

/// A use's conjure effect as its builder adds it (`Commands::UseAbilityStart` 0x00743F50, 0x007446DA..0x0074479A): for
/// a `ConjureVFX` above 0, a new visual effect (`CGameEffect(4)` 0x00A652A0, taking the next effect id) of duration type 2
/// and `duration_ms` (the conjure's ms over its speed, truncated: [`crate::game::combat::ability::conjure_effect_ms`]; the
/// effect's +0x2C is milliseconds, `CGameEffect::AddElapsed` 0x0079F2A0), its creator the caster (0x0079F410), its ability,
/// its int 0 the row, and its visual held (flag and int [`HELD`] of its engine arguments 1); added to the caster's effects
/// at once (`SEffectsHolder::AddEffect`, the call at 0x0074479A), so the scripts see it from the command's start, before
/// the approach and COMMAND_PENDING. Answers its id, which the use's sub-action 50 keeps as its int 3, 0 for none.
pub fn add_conjure_effect(f: &mut Functions<'_>, caster: u32, row: i32, ability: i32, duration_ms: i32) -> i32 {
    if row <= 0 {
        return 0;
    }
    let mut e = f.new_effect(TYPE_VISUAL_EFFECT, caster);
    e.duration_type = DURATION_TEMPORARY;
    e.duration = duration_ms as f32 / crate::ai::ai_slice::MS_PER_SECOND;
    e.ability = ability;
    e.ints = vec![row];
    put(&mut e.marks, HELD, 0, 1);
    put(&mut e.engine.ints, HELD, 0, 1);
    let id = e.id;
    f.apply_effect_on_object(caster, e);
    id
}

/// The visual effects row of a deathblow's blood when the event names none (`OnAnimEventDeathblowDamage` 0x006A62F0, 0x3F7).
const DEATHBLOW_BLOOD_EFFECT: i32 = 0x3F7;

/// `CCCreature::OnAnimEventDeathblowDamage` (0x006A62F0), the animation event 30 of a deathblow's clip: a creature that
/// can bleed (`CanBleed` 0x006A3A30, asked at 0x006A632E) is given a visual effect, as the event 38's: a type-4 effect of
/// duration type 1 and duration 0 (0x006A63B5, 0x006A63BC), its int 0 the row (`SetInteger(0, row)`) and the creature its
/// creator, added to its effects holder (`SEffectsHolder::AddEffect`). The row is [`DEATHBLOW_BLOOD_EFFECT`] unless the
/// event's string (an event given, 0x006A633B) parses (`ForScript_StringToInt`, `wcstol` base 0) to a non-zero one
/// (0x006A635D). The effect is instant, so it goes to the host to play once (`World::instant_visuals`).
pub fn on_anim_event_deathblow_damage(f: &mut Functions<'_>, object: u32, text: &str) {
    let Some(appearance) = f
        .world
        .get(object)
        .filter(|o| o.kind == crate::world::state::object::ObjectType::Creature)
        .map(|o| o.appearance)
    else {
        return;
    };
    if f.data
        .is_some_and(|d| !crate::world::creature::effect_queries::can_bleed(d, appearance))
    {
        return;
    }
    // 0x006A6390: CanBleed false returns; 0x006A63C9: the effect is made and added to the creature's holder.
    let row = match crate::scripting::strings::wcstol(text) {
        0 => DEATHBLOW_BLOOD_EFFECT,
        parsed => parsed,
    };
    let mut e = f.new_effect(TYPE_VISUAL_EFFECT, object);
    e.duration_type = DURATION_INSTANT;
    e.duration = 0.0;
    e.ints = vec![row];
    f.apply_effect_on_object(object, e);
}

/// The visual effects row of a decapitation's blood (`OnAnimEventDecapitateVFX` 0x006A5C10: `MOV dword ptr [ESP + 0xc], 0x402` at
/// 0x006A5C59, the request's row).
pub const DECAPITATE_BLOOD_VFX: i32 = 0x402;

/// `CCCreature::OnAnimEventDecapitateVFX` (0x006A5C10; the animation event 29, `OnAnimationEvent` 0x006C0BF0's case 0x1D, the call
/// at 0x006C0C8D): a creature that can bleed (`CanBleed`, CALL 0x006A5C37, `JZ` at 0x006A5C3E) has the blood
/// [`DECAPITATE_BLOOD_VFX`] placed on it (`VfxManager::Get`, CALL 0x006A5C79, then `Place`, CALL 0x006A5C80), no effect behind
/// it; one that cannot bleed, nothing. Not for a thing that is not a creature.
pub fn on_anim_event_decapitate_vfx(f: &mut Functions<'_>, object: u32) {
    let Some(appearance) = f
        .world
        .get(object)
        .filter(|o| o.kind == crate::world::state::object::ObjectType::Creature)
        .map(|o| o.appearance)
    else {
        return;
    };
    if f.data
        .is_some_and(|d| !crate::world::creature::effect_queries::can_bleed(d, appearance))
    {
        return;
    }
    f.world.vfx_places.push((object, DECAPITATE_BLOOD_VFX));
}

/// `SEffectsHolder::StartHeldVisualEffect(id)` (0x0079FD00), as the conjure's first run calls it with the use's int 3
/// (`CSSubActionHandler::Conjure` 0x007A66A0, 0x007A671B: not for 0): the holder's effect of that id whose engine int 2
/// (its visual's row) is set and whose int [`HELD`] is 1 has its visual started and the int cleared
/// (`StartHeldVisualCallback` 0x0079F3B0); nothing else changes and nothing is removed.
pub fn start_held_visual_effect(world: &mut World, holder: u32, id: i32) {
    let Some(o) = world.get_mut(holder) else { return };
    for e in o.effects.list.iter_mut().filter(|e| e.id == id) {
        if e.engine.ints.get(2).copied().unwrap_or(0) != 0 && e.held() {
            e.engine.ints[HELD] = 0;
        }
    }
}

/// The engine integer `EffectMatcher::VfxIs` (0x00742D10) reads: `PUSH 0x2` before `CDataArrays::GetInteger` (0x00742D14).
const VFX_IS_INT: usize = 2;

/// Takes off an object's visual effects of a row and ability: a use's end takes its conjure
/// effect with it, interrupted or not (0x00746BA0, whose matchers are the effect type, the ability and `EffectMatcher::VfxIs`
/// 0x00742D10: `CDataArrays::GetInteger(2)` on the effect's engine arguments (+0x54, `00742d16 ADD ECX,0x54`), compared with the row at `00742d20 CMP EAX,[ESP+8]`: the engine int 2 the native visual's start wrote its row in
/// (`start_visual`, 0x007A00A0), 0 for an array without one)).
pub fn remove_visual_effects(functions: &mut Functions<'_>, target: u32, row: i32, ability: i32) {
    functions.remove_effects_where(target, |e| {
        e.kind == TYPE_VISUAL_EFFECT
            && e.ability == ability
            && e.engine.ints.get(VFX_IS_INT).copied().unwrap_or(0) == row
    });
}

/// One holder's update of its effects at its turn in the world pass (`SEffectsHolder::UpdateEffects` 0x007A1800 running
/// `EffectsManager::Update` 0x007A1500, from `CCCreature::Update` 0x006BE4B0 or `CCPlaceable::Update` 0x0074DA40, through
/// the holder +0x70's slot +0x10). `Update` walks the list with `AgeEffect` (0x007A0B10) through `ForEachMatchingEffect`
/// (0x0079F5D0) and takes off, silently (`EffectList::RemoveEffect`, no REMOVE_EFFECT), each effect it answers 1 for: one
/// listed invalid (`+0x48 == 1`: refused by its apply or by its script), and an INSTANT one once started (`+0x28 == 1` with
/// +0x50 set), which its first age starts. One of duration type 2 whose time is up ends with its REMOVE_EFFECT (`EndEffect`
/// 0x007A0A90), by the world's clock (`World::now`). Then, for a creature dying, its death ([`advance_death`]).
///
/// A holder's effects age in its own update alone (`AgeEffect` adding the update's `ObjectTimer` milliseconds): one the
/// update does not reach this frame (sliced out, at level -1, inactive, a conversation's participant) keeps its effects,
/// listed invalid and instant ones too, and its next update ends every one whose time has passed meanwhile, as the elapsed
/// time it is given is all the time since its last. A creature's death's step and DEATH are its ExecuteEffect's (sub-action
/// 51, 0x007AAC10, run by that same update), so a creature not updated (frozen by a conversation, `World::is_frozen`) gets
/// its DEATH at its first update after.
///
/// An effect's first age starts it (+0x50 = 1, 0x007A0B71) unless its visual is not yet started (`IsVisualUnstarted`
/// 0x0079F330: the handle +0x74 found in the VfxManager and the visual's +0x444 still 0); an INSTANT effect waits so for
/// its visual before it is dropped. The host starts a visual on the frame it is asked (`World::instant_visuals`), so its
/// first age finds it started.
pub fn age_effects(functions: &mut Functions<'_>, holder: u32) {
    if !crate::game::creature_update::object_updates(functions.world, holder) {
        return;
    }
    age_listed(functions, holder);
    if functions
        .world
        .get(holder)
        .is_some_and(|o| o.kind == ObjectType::Creature)
    {
        advance_death(functions, holder);
    }
}

/// An area's effects holder updated (`CCArea::UpdateTimerAndEffects`: `ObjectTimer::Update`, then slot 0x10 of the
/// holder at area+0xCC, the same walk an object's holder makes). The area is no creature and has no update gate of its own:
/// the call is unconditional.
pub(crate) fn update_timer_and_effects(functions: &mut Functions<'_>, area: u32) {
    age_listed(functions, area);
}

/// `EffectsManager::Update` (0x007A1500): the manager's walk over the holder's list with no matcher (`ForEachMatchingEffect`
/// 0x0079F5D0, the list as it stood when the walk began) and `AgeEffect` (0x007A0B10, [`age_effect`]) as its callback: each
/// effect's whole update at its turn, in list order, the walk taking off at once each one answered 1.
fn age_listed(functions: &mut Functions<'_>, holder: u32) {
    functions.for_each_matching_effect(holder, &manager::EffectFilter::default(), manager::Callback::Age, true);
}

/// `EffectsManager::AgeEffect` (0x007A0B10) on the holder's effect at `at`, in the exe's order:
/// - an effect listed invalid (+0x48 == 1, 0x007A0B28) is answered 1 with nothing done: the walk drops it, silently;
/// - a temporary effect whose time is up (0x007A0BA6) is ended (`EndEffect` 0x007A0A90, CALL at 0x007A0BAC), its
///   REMOVE_EFFECT run now, with the list as the walk has left it so far;
/// - a type 2 effect's visual is shown or hidden (0x007A0BB1, [`apply::age_type_2_visual`]);
/// - the answer is 1 for an effect invalid by now (0x007A0BF6: the one just ended leaves in this same update) and for a
///   started instant one (0x007A0C02), else 3.
///
/// The start (+0x50, 0x007A0B36..0x007A0B71) is the host's: it starts a visual on the frame it is asked and fits the duration
/// to it (`EffectData::visual_fitted`), so an instant effect's first age finds it started. The time is the world clock's
/// end time ([`EffectData::ends`]) where the exe adds the holder's timer step to the elapsed time (0x007A0B8E).
///
/// Not ported: the type 2 step is not asked of an effect this age has just ended (the exe tests no validity at 0x007A0BB1, so
/// a temporary type 2 effect would have its visual made again as it ends); the engine's type 2 effects are innate
/// (`AddInteractiveEffect` 0x0069B900), which never end here.
pub(crate) fn age_effect(functions: &mut Functions<'_>, holder: u32, id: i32, at: usize) -> manager::Walked {
    use manager::Walked;
    // What the age reads of the listed effect: its invalid word, type, duration type and end time.
    let read = |world: &World| {
        let p = manager::place_of(world, holder, id, at)?;
        let e = &world.get(holder)?.effects.list[p];
        Some((e.invalid, e.kind, e.duration_type, e.ends))
    };
    let Some((invalid, kind, _, ends)) = read(functions.world) else {
        return Walked::Keep;
    };
    if invalid {
        return Walked::Drop; // 0x007A0B28
    }
    if ends.is_some_and(|t| t <= functions.world.now) {
        functions.end_effect(holder, id, true); // CALL 0x007A0BAC
    }
    if kind == apply::TYPE_2 {
        apply::age_type_2_visual(functions.world, holder, id); // 0x007A0BB1
    }
    match read(functions.world) {
        // 0x007A0BF6 (invalid by now), 0x007A0C02 (a started instant one).
        Some((invalid, _, duration_type, _)) if invalid || duration_type == DURATION_INSTANT => Walked::Drop,
        _ => Walked::Keep,
    }
}

/// A dying creature's death after its effects' ageing: brought down to health 0 ([`Functions::drop_dying_health`]) where
/// time runs for it, and finished ([`finish_death`]) once its step is out and its own update runs.
fn advance_death(functions: &mut Functions<'_>, creature: u32) {
    let Some(due) = functions
        .world
        .dying
        .iter()
        .find(|d| d.creature == creature)
        .map(|d| d.due)
    else {
        return;
    };
    if !functions.world.update_held(creature) {
        functions.drop_dying_health(creature);
    }
    let runs = crate::game::creature_update::object_updates(functions.world, creature); // the tick 0x007AB313
    if due.is_some_and(|t| functions.world.now >= t) && runs {
        finish_death(functions, creature);
    }
}

/// Every holder's ageing in the pass's order so far, then the rest by id, then every death: what a test of the effects runs
/// in place of the whole loop ([`crate::world_update`]).
#[cfg(test)]
pub(crate) fn expire_effects(functions: &mut Functions<'_>) {
    for holder in functions.world.update_order() {
        if crate::game::creature_update::object_updates(functions.world, holder) {
            age_listed(functions, holder);
        }
    }
    let dying: Vec<u32> = functions.world.dying.iter().map(|d| d.creature).collect();
    for creature in dying {
        advance_death(functions, creature);
    }
}

/// An inactive creature's effects held for the frame's `seconds`: its update does not run (+0x2C5 clear) and
/// `CCObject::SetActive` (0x00698CD0) runs `ObjectTimer::Update` on each change of the byte, so the timer counts from the
/// reactivation and the time it spends inactive is never added to its effects' elapsed time (`AgeEffect` 0x007A0B10). The
/// ends are kept on the world clock, so they move on with it. Not in a held world, whose clock stands.
pub fn hold_inactive_effects(world: &mut World, seconds: f32) {
    if world.world_held() || seconds <= 0.0 {
        return;
    }
    for id in world.ids() {
        if let Some(o) = world
            .get_mut(id)
            .filter(|o| o.kind == ObjectType::Creature && !o.active)
        {
            for ends in o.effects.list.iter_mut().filter_map(|e| e.ends.as_mut()) {
                *ends += f64::from(seconds);
            }
        }
    }
}

/// An effect list's index as the exe's `CDataArrays::Set*` takes it (effect_access.md): -1 empties the list and loses the
/// write; any other negative index asks for a resize past memory (effect_access.md:92, 0x00C2A8D4 the static dummy [C]): the
/// exe's resize (0x005AE960 → 0x004A66D0) is asked for 2^31 entries or more, which it cannot make, and here nothing is written.
pub(crate) fn put<T: Clone>(list: &mut Vec<T>, index: usize, zero: T, value: T) {
    if list.len() <= index {
        list.resize(index + 1, zero);
    }
    list[index] = value;
}

/// The pictures an object's held effects make when its graphics are placed, it is made active (`ResumeEffects` 0x006978F0) or
/// a weapon of it is wielded: each held effect with a row ([`visual_of`]), by its id.
pub fn held_pictures(world: &crate::world::World, object: u32) -> Vec<(i32, i64)> {
    world
        .get(object)
        .map(|o| {
            o.effects
                .list
                .iter()
                .filter_map(|e| visual_of(e).map(|row| (e.id, row)))
                .collect()
        })
        .unwrap_or_default()
}

/// `CCObject::SEffectsHolder_CreateVisual` (0x00697830): whether an object's held effect makes its picture on the object.
/// It needs an area the object is in (slot 0xA0, tested at 0x0069786C) and the object's graphics placed
/// (`HasAnimationModel` 0x00694FC0 on +0x154, or its slot +0x14; tested at 0x00697879). Then the row is placed on the
/// object itself, its own id as the owner (0x0069788B) and with no location (VfxManager::Get with 0 places, 0x00697887).
///
/// Slot 0xA0 is `CCObject::GetArea` (0x00695CD0, [`crate::world::World::area`]: the area the object's own area id names) for
/// every kind but an item, whose `CCItem::GetArea` (0x00753030) never reads the item's own area id: it asks the slot
/// 0xA0 of the object holding it (the holder link +0x4E8, found by `GetObjectById` at 0x00753047), and answers none
/// for an item nobody holds (0x0075303B) or whose holder is no game object (the party's pool, 0x0075304E). So a
/// wielded weapon's effect is drawn where its wielder is in an area, whatever area the item itself was made in.
///
/// Not ported: the area's +0x234 refusal (0x0069786E), which holds only while a save is read (0x0068B36D), when
/// Paragon asks for no pictures; and the answer (0x006978A3 the place's, 0x006978AC the id passed in), which no
/// caller in Paragon reads.
pub fn s_effects_holder_create_visual(world: &crate::world::World, object: u32, graphics_placed: bool) -> bool {
    let Some(o) = world.get(object) else { return false };
    let area = match (o.kind, &o.item) {
        (crate::world::state::object::ObjectType::Item, Some(item)) => {
            world.object(item.owner).and_then(|_| world.area(item.owner))
        }
        (crate::world::state::object::ObjectType::Item, None) => None,
        _ => world.area(object),
    };
    area.is_some() && graphics_placed
}

/// The scripts' EFFECT_TYPE_AOE: an area of effect.
pub const EFFECT_TYPE_AOE: i32 = 5;

/// The visual effects' row an effect draws: a visual effect's own (its int 0), a type 2's (the interactive shimmer's: the
/// row its made visual has in engine int 2, which its apply and each age of its holder make, `AgeEffect` 0x007A0B10 at
/// 0x007A0BE6; the exe's age asks again while the handle +0x74 is -1, so a holder whose graphics were not placed or that
/// was inactive when it was asked gets it at a later age, which here is the held pictures' doing), or an area of effect's (its int 2, where
/// EffectAreaOfEffect is given one): the area of effect's apply (0x007A0230) has 0x0079FC10 make that row's effect
/// through its holder's slot 0x40 at the area's place (the location's vector 0, or its object's position), keeping
/// its handle on the effect (+0x74). That it is stopped with the area of effect's removal (0x007A0520, not read) is
/// inferred.
///
/// Any other held effect that carries a visual is drawn from its engine int 2 (`EFFECT_INTEGER_VFX`;
/// `EffectData::visual_row`): the effects manager's apply (0x007A1920 -> 0x007A0E30) sends a type with no native
/// handler to EffectsHolder::RaiseApplyEffect (0x0079FE90), which raises its APPLY_EFFECT and then calls 0x0079FC10, which
/// reads that int (effect +0x54, `GetInteger(2)` at 0x0079FC44) and, above 0 on an effect still valid, makes that row on
/// the holder (its slot +0x40), keeping the handle at +0x74. So the cones' EffectConeCasting (1030, its vfx the ability's
/// VFX_Impact0) is drawn on the caster, its crust row at the caster's hooks (#225), and a DOT's fire on its target.
pub fn visual_of(e: &crate::game::effects::EffectData) -> Option<i64> {
    // An effect listed invalid (refused by its apply, `EffectsManager::AddEffect` 0x007A1920 lists it all the same) started no
    // visual (0x007A0E30 answers 3 before any handler), and an instant one's visual is played once from
    // `World::instant_visuals`: neither is held, though each stays listed until its holder's next age.
    if e.invalid || e.duration_type == crate::game::effects::DURATION_INSTANT {
        return None;
    }
    // An innate visual stopped by its holder's death draws nothing: its stop (`Pictures::stops`) plays its cessation, and its
    // restart at revival starts it fresh (death's apply 0x007A12E0 / 0x007A0C50, its removal 0x007A1410; DAOLib
    // EFFECTS.md 06c6d5b).
    if e.visual_stopped {
        return None;
    }
    match e.kind {
        crate::game::effects::TYPE_VISUAL_EFFECT => e.ints.first().map(|&r| i64::from(r)),
        EFFECT_TYPE_AOE => e.ints.get(2).filter(|&&r| r > 0).map(|&r| i64::from(r)),
        // The shimmer's, where its visual is made (engine int 2 the row `ApplyVisualEffect` 0x007A00A0 copied there): with the
        // LootShimmer option off none is, though its int 0 holds the row all the same (`ApplyEffectType2` 0x007A01A0).
        apply::TYPE_2 => e
            .engine
            .ints
            .get(START_VISUAL_INT)
            .filter(|&&r| r > 0)
            .map(|&r| i64::from(r)),
        _ => None,
    }
    .or_else(|| e.visual_row().map(i64::from))
}
