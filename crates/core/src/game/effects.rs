//! Effects (dev/plan.md, workstream 8): engine structure 3 (script.ldf), an effect's type, its
//! creator, ability, duration, flags and animation, and its arguments by index, made by `Effect`
//! and its setters and kept on the object it is applied to.
//!
//! Applying and removing, as the exe does it (DAOLib's dev/COMBAT.md, "Effects"): an effect of the
//! engine's own types with a handler in the manager's table (1, 2 and 4 to 11; `life::EngineType`) is handled natively and
//! raises no event (the death effect, 7, raises its own); any other type, 3 included, raises
//! `EVENT_TYPE_APPLY_EFFECT` (33) at once on the target's own event script, the effect as the
//! event's effect 0 (`GetCurrentEffect`), and is kept on the target's list after it unless the
//! script said it does not hold (`SetIsCurrentEffectValid(FALSE)`): during the event the effect is
//! not yet in `GetEffects`. Removing one of those (`RemoveEffect` and kin, or its time running out) raises
//! `EVENT_TYPE_REMOVE_EFFECT` (34) at once the same way, then takes it out; a native type's removal raises none. Every effect applied is
//! listed (`EffectsManager::AddEffect` 0x007A1920), a refused one invalid; an instant one, and any invalid one, is dropped by
//! its holder's next age; one of duration type 2 ends at its duration; both when the host calls [`expire_effects`].

use crate::math::Vec3;
pub mod age;
pub mod animation;
pub(crate) mod apply;
pub(crate) use apply::{
    apply_all_effects, has_top_death_effect, request_equipped_items_effects_active, request_resume_effects,
    set_equipped_items_effects_active,
};
pub use apply::{apply_requested_effects, set_effects_active};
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
pub(crate) mod shimmer;
pub mod sync_pair;
pub(crate) mod totals;
pub mod visuals;
pub(crate) use visuals::stop_all_effect_visuals;
pub use visuals::{
    HELD, INSTANT_VISUAL_LAST_LEVEL, Visual, held_pictures, s_effects_holder_create_visual, select_top_effect_visual,
    should_start_effect_visual, start_held_visual_effect,
};

pub mod holder;
pub(crate) mod life;
pub mod projectiles;

#[cfg(test)]
mod contract_tests;
#[cfg(test)]
mod tests;

use crate::scripting::commands::Functions;
use crate::world::World;
use crate::world::state::object::ObjectType;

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
    /// The visual it shows now ([`visuals::Visual`]): none, asked of the host, or playing.
    pub visual: Visual,
    /// Whether its holder's update has started it (+0x50): clear on a new effect and after a load (the byte is not
    /// saved), cleared again where its visual is made (0x007A00A0), set by the holder's first update of it unless its
    /// visual is made and has not begun ([`visuals::start`]). An effect not started counts no time and, instant, is
    /// not dropped.
    pub started: bool,
    /// The milliseconds of its duration that have elapsed (+0x30): 0 when it is made, added to by its holder's updates
    /// while it is temporary ([`age`]), written to a save and read back as it is, kept by a copy.
    pub elapsed_ms: i32,
}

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
/// (0x006A635D). The effect is instant, so it goes to the host to play once ([`visuals::Order::PlayOnce`]).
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

/// An effect list's index as the exe's `CDataArrays::Set*` takes it (effect_access.md): -1 empties the list and loses the
/// write; any other negative index asks for a resize past memory (effect_access.md:92, 0x00C2A8D4 the static dummy [C]): the
/// exe's resize (0x005AE960 → 0x004A66D0) is asked for 2^31 entries or more, which it cannot make, and here nothing is written.
pub(crate) fn put<T: Clone>(list: &mut Vec<T>, index: usize, zero: T, value: T) {
    if list.len() <= index {
        list.resize(index + 1, zero);
    }
    list[index] = value;
}
