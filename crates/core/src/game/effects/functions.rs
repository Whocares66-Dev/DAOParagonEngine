//! The script functions of effects, by their numbers in script.ldf.

use super::{
    DURATION_DEATH, DURATION_INNATE, EFFECT, EffectData, TYPE_AOE, TYPE_DAMAGE, TYPE_DEATH, TYPE_DECREASE_PROPERTY,
    TYPE_IMPACT, TYPE_MODIFY_PROPERTY, TYPE_VISUAL_EFFECT, creator_of, effects_flags, put,
};
use super::{DURATION_PERMANENT, DURATION_TEMPORARY, has_top_death_effect};
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    APPLY_EFFECT_MODIFY_PROPERTY, APPLY_EFFECT_VISUAL_EFFECT, EFFECT as EFFECT_COMMAND, EFFECT_AREA_OF_EFFECT,
    EFFECT_DAMAGE, EFFECT_IMPACT, EFFECT_MODIFY_PROPERTY, EFFECT_MODIFY_PROPERTY_HOSTILE,
    ENGINE_APPLY_EFFECT_AT_LOCATION, ENGINE_APPLY_EFFECT_ON_OBJECT, ENGINE_APPLY_EFFECT_ON_PARTY,
    FIRE_HOMING_PROJECTILE, FIRE_PROJECTILE, GET_CURRENT_EFFECT, GET_EFFECT_ABILITY_ID, GET_EFFECT_ANIMATION,
    GET_EFFECT_CREATOR, GET_EFFECT_DURATION_TYPE, GET_EFFECT_FLAGS, GET_EFFECT_FLOAT, GET_EFFECT_ID,
    GET_EFFECT_INTEGER, GET_EFFECT_OBJECT, GET_EFFECT_STRING, GET_EFFECT_TYPE, GET_EFFECTS, GET_EFFECTS_BY_CREATOR,
    GET_EFFECTS_FLAGS, GET_HAS_EFFECTS, GET_LOCAL_EFFECT, HAS_DEATH_EFFECT, IS_EFFECT_VALID, REMOVE_ALL_EFFECTS,
    REMOVE_EFFECT, REMOVE_EFFECT_MODIFY_PROPERTY, REMOVE_EFFECTS_BY_CREATOR, REMOVE_EFFECTS_BY_PARAMETERS,
    SET_EFFECT_ABILITY_ID, SET_EFFECT_ANIMATION, SET_EFFECT_CREATOR, SET_EFFECT_ENGINE_FLOAT,
    SET_EFFECT_ENGINE_INTEGER, SET_EFFECT_ENGINE_OBJECT, SET_EFFECT_ENGINE_VECTOR, SET_EFFECT_FLAGS, SET_EFFECT_FLOAT,
    SET_EFFECT_INTEGER, SET_EFFECT_OBJECT, SET_EFFECT_STRING, SET_INDIVIDUAL_IMPACT_AOE_EVENT,
    SET_IS_CURRENT_EFFECT_VALID, SET_LOCAL_EFFECT, SET_PROJECTILE_IMPACT_EVENT, SIGNAL_DAMAGE,
};
use crate::scripting::events::EventData;
use crate::scripting::machine::Machine;
use crate::scripting::value::{Engine, OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::state::engine_structures::EngineData;
use crate::world::state::object::ObjectType;

/// The creator argument of `RemoveEffectsByParameters` that adds no `CreatorIs` matcher: -1 (`CMP EAX,-1` at 0x00673A5C).
const CREATOR_ANY: u32 = u32::MAX;

/// The null effect handle, as RSADD reserves it for an `effect` variable (effect_access.md "The factory returns null").
pub(super) fn null_effect() -> Value {
    Value::Engine(Engine { kind: EFFECT, id: 0 })
}

/// `CGameEffect::Prepare` (0x0065C760, effect_access.md), as each `Engine_Apply*` runs it: a
/// duration type of 1 to 4 or 6 kept, any other made PERMANENT (3); the duration set for a
/// TEMPORARY one alone, in whole milliseconds (seconds times the double 1000.0 at 0x00AEBC00, `ftol` at 0x0065C79A:
/// truncated toward zero, a negative one kept, [`crate::ai::ai_slice::ms_of`]); the creator through
/// `SetCreatorFromObjectId` (0x0079F410, called at 0x0065C7B4: an area of effect's own creator in place of the area,
/// [`creator_of`]); the ability as given.
fn prepare(world: &World, e: &mut EffectData, duration_type: i32, duration: f32, creator: u32, ability: i32) {
    e.duration_type = if matches!(duration_type, 1..=4 | 6) {
        duration_type
    } else {
        DURATION_PERMANENT
    };
    if duration_type == DURATION_TEMPORARY {
        e.duration = crate::ai::ai_slice::ms_of(duration) / crate::ai::ai_slice::MS_PER_SECOND;
    }
    e.creator = creator_of(world, creator);
    e.ability = ability;
}

fn put_at<T: Clone>(list: &mut Vec<T>, index: i32, zero: T, value: T) {
    match usize::try_from(index) {
        Ok(i) => put(list, i, zero, value),
        Err(_) if index == -1 => list.clear(),
        Err(_) => {}
    }
}

impl Functions<'_> {
    /// OBJECT_SELF as an engine constructor's creator (EffectDamage, whose caller test is at 0x00662999; EffectImpact
    /// 0x00662A00, at 0x00662B4E; EffectModifyProperty 0x00662BB0, at 0x00662D4C):
    /// `SetCreatorFromObjectId` (0x0079F410) when the caller is an object, which puts an area of
    /// effect's own creator in its place ([`creator_of`]); else the constructor's default, which the scripts see as
    /// OBJECT_INVALID (effect_access.md). EffectAreaOfEffect (0x00662610) does not take it: it stores the caller's id
    /// as it is (`CGameEffect::SetCreator` 0x00A65250 at 0x006627C1).
    fn self_creator(&self, m: &Machine) -> u32 {
        if self.world.get(m.caller).is_some() {
            creator_of(self.world, m.caller)
        } else {
            OBJECT_INVALID
        }
    }

    fn keep_effect(&mut self, e: EffectData) -> Value {
        let id = self.world.keep(EngineData::Effect(e));
        Value::Engine(Engine { kind: EFFECT, id })
    }

    /// An effect popped; the null handle as a default (type-0) effect, for the functions that have not been read for it.
    pub(crate) fn pop_effect(&mut self, m: &mut Machine) -> Result<EffectData, String> {
        Ok(self.pop_effect_or_null(m)?.unwrap_or_default())
    }

    /// An effect popped, or none for the null handle: what RSADD reserves for an `effect` variable (0x00A30700 →
    /// 0x00A2D920(type − 0x10, 0) → the structure factory's slot 8, 0x00674AF0, which returns 0 for an effect with
    /// argument 0, 0x00674C5B; DAOLib dev/script_commands/effect_access.md "The factory returns null"). Only `Effect()`
    /// makes a type-0 object.
    fn pop_effect_or_null(&mut self, m: &mut Machine) -> Result<Option<EffectData>, String> {
        match m.pop()? {
            Value::Engine(Engine { kind: EFFECT, id: 0 }) => Ok(None),
            Value::Engine(Engine { kind: EFFECT, id }) => Ok(Some(match self.world.engine(id) {
                Some(EngineData::Effect(e)) => e.clone(),
                _ => EffectData::default(),
            })),
            v => Err(format!("an effect wanted, {v:?} found")),
        }
    }

    pub(crate) fn effect_function(&mut self, m: &mut Machine, command: u16, args: u8) -> Result<(), String> {
        match command {
            // Effect 0x0065C460: handler (DAOLib dev/script_commands)
            EFFECT_COMMAND => {
                let kind = m.pop_int()?;
                // The creator is the caller's id only where it is a game object, an area of effect's replaced by its own
                // creator (SetCreatorFromObjectId 0x0079F410, reached at 0x0065C510, the caller's lookup at 0x0065C519); else it stays -1.
                let creator = match self.world.get(m.caller) {
                    None => OBJECT_INVALID,
                    Some(o) => o.aoe.as_ref().map_or(m.caller, |a| a.creator),
                };
                let e = self.new_effect(kind, creator); // EFFECT's CGameEffect constructor call, 0x0065C4DD
                let v = self.keep_effect(e);
                m.push(v);
            }
            IS_EFFECT_VALID
            | GET_EFFECT_TYPE
            | GET_EFFECT_CREATOR
            | GET_EFFECT_DURATION_TYPE
            | GET_EFFECT_ABILITY_ID
            | GET_EFFECT_FLAGS
            | GET_EFFECT_ANIMATION
            | GET_EFFECT_ID => {
                // IsEffectValid (0x0065D290): a type and not marked invalid. The getters read the
                // copy's fields (effect_access.md). An empty effect variable is the null handle (RSADD
                // pushes null, effect_access.md "The factory returns null"): IsEffectValid answers 0 and the
                // getters (0x0065C270's `or eax,-1` default) -1, OBJECT_INVALID for the creator; a type-0
                // effect from Effect() answers 0.
                let Some(e) = self.pop_effect_or_null(m)? else {
                    m.push(match command {
                        IS_EFFECT_VALID => Value::Int(0),
                        GET_EFFECT_CREATOR => Value::Object(OBJECT_INVALID),
                        _ => Value::Int(-1),
                    });
                    return Ok(());
                };
                m.push(match command {
                    IS_EFFECT_VALID => Value::Int((e.kind != 0 && !e.invalid).into()),
                    GET_EFFECT_TYPE => Value::Int(e.kind),
                    GET_EFFECT_CREATOR => Value::Object(e.creator),
                    GET_EFFECT_DURATION_TYPE => Value::Int(e.duration_type),
                    GET_EFFECT_ABILITY_ID => Value::Int(e.ability),
                    GET_EFFECT_FLAGS => Value::Int(e.flags),
                    GET_EFFECT_ANIMATION => Value::Int(e.animation),
                    _ => Value::Int(e.id),
                });
            }
            SET_EFFECT_CREATOR | SET_EFFECT_ABILITY_ID | SET_EFFECT_FLAGS | SET_EFFECT_ANIMATION => {
                // The setters (0x0065C360): on a null effect the value is popped, nothing written and the null pushed
                // back (effect_access.md, SetEffectCreator).
                let e = self.pop_effect_or_null(m)?;
                let value = if command == SET_EFFECT_CREATOR {
                    Value::Object(m.pop_object()?)
                } else {
                    Value::Int(m.pop_int()?)
                };
                let Some(mut e) = e else {
                    m.push(null_effect());
                    return Ok(());
                };
                match (command, value) {
                    (613, Value::Object(o)) => e.creator = o,
                    (621, Value::Int(v)) => e.ability = v,
                    (609, Value::Int(v)) => e.flags = v,
                    (_, Value::Int(v)) => e.animation = v,
                    _ => unreachable!("popped as the command wants"),
                }
                let v = self.keep_effect(e);
                m.push(v);
            }
            // GetEffectInteger 0x00651270: handler (DAOLib dev/script_commands)
            GET_EFFECT_INTEGER | GET_EFFECT_FLOAT | GET_EFFECT_OBJECT | GET_EFFECT_STRING => {
                // GetEffectInteger, Float, Object, String: a null effect gives -1, -1.0, OBJECT_INVALID and the empty
                // string (effect_access.md).
                let e = self.pop_effect_or_null(m)?;
                let i = usize::try_from(m.pop_int()?).unwrap_or(usize::MAX);
                let Some(e) = e else {
                    m.push(match command {
                        GET_EFFECT_INTEGER => Value::Int(-1),
                        GET_EFFECT_FLOAT => Value::Float(-1.0),
                        GET_EFFECT_OBJECT => Value::Object(OBJECT_INVALID),
                        _ => Value::String("".into()),
                    });
                    return Ok(());
                };
                m.push(match command {
                    GET_EFFECT_INTEGER => Value::Int(e.ints.get(i).copied().unwrap_or(0)),
                    GET_EFFECT_FLOAT => Value::Float(e.floats.get(i).copied().unwrap_or(0.0)),
                    GET_EFFECT_OBJECT => Value::Object(e.objects.get(i).copied().unwrap_or(OBJECT_INVALID)),
                    _ => Value::String(e.strings.get(i).cloned().unwrap_or_default().into()),
                });
            }
            // SetEffectInteger 0x00651430, SetEffectEngineInteger 0x00660650: handler (DAOLib dev/script_commands)
            SET_EFFECT_INTEGER
            | SET_EFFECT_FLOAT
            | SET_EFFECT_OBJECT
            | SET_EFFECT_STRING
            | SET_EFFECT_ENGINE_INTEGER
            | SET_EFFECT_ENGINE_FLOAT
            | SET_EFFECT_ENGINE_OBJECT => {
                // SetEffectInteger, Float, Object, String on the script's arguments;
                // SetEffectEngineInteger, Float, Object on the engine's, apart (effect+0x54,
                // effect_access.md). The list grows to the index; -1 empties it ([`put_at`]).
                // A null effect: the index and value popped, nothing written, the null pushed back.
                let e = self.pop_effect_or_null(m)?;
                let i = m.pop_int()?;
                let value = m.pop()?;
                // SetEffectEngineValue (ScriptCommand::SetEffectEngineValue 0x00660650) pops the value typed
                // (`StackPopInteger`, `StackPopFloat`, `StackPopObject`, 0x006606C7's table) before it tests the effect
                // (0x00660752), so a value of another type fails the command for a null effect too (0xFFFFFD81).
                let typed = match command {
                    SET_EFFECT_ENGINE_INTEGER => matches!(value, Value::Int(_)),
                    SET_EFFECT_ENGINE_FLOAT => matches!(value, Value::Float(_)),
                    SET_EFFECT_ENGINE_OBJECT => matches!(value, Value::Object(_)),
                    _ => true,
                };
                if !typed {
                    return Err(format!("SetEffectEngine ({command}) given {value:?}"));
                }
                let Some(mut e) = e else {
                    m.push(null_effect());
                    return Ok(());
                };
                let g = &mut e.engine;
                match (command, value) {
                    (684, Value::Int(v)) => put_at(&mut e.ints, i, 0, v),
                    (686, Value::Float(v)) => put_at(&mut e.floats, i, 0.0, v),
                    (688, Value::Object(v)) => put_at(&mut e.objects, i, OBJECT_INVALID, v),
                    (690, Value::String(v)) => put_at(&mut e.strings, i, String::new(), v.to_string()),
                    (655, Value::Int(v)) => put_at(&mut g.ints, i, 0, v),
                    (761, Value::Float(v)) => put_at(&mut g.floats, i, 0.0, v),
                    (762, Value::Object(v)) => put_at(&mut g.objects, i, OBJECT_INVALID, v),
                    (_, v) => return Err(format!("SetEffect ({command}) given {v:?}")),
                }
                let v = self.keep_effect(e);
                m.push(v);
            }
            SET_EFFECT_ENGINE_VECTOR => {
                // SetEffectEngineVector: the engine's vector list (effect_access.md).
                let e = self.pop_effect_or_null(m)?;
                let i = m.pop_int()?;
                let v = m.pop_vector()?;
                let Some(mut e) = e else {
                    m.push(null_effect());
                    return Ok(());
                };
                put_at(&mut e.engine.vectors, i, Vec3::ZERO, v);
                let v = self.keep_effect(e);
                m.push(v);
            }
            ENGINE_APPLY_EFFECT_ON_OBJECT => {
                let duration_type = m.pop_int()?;
                let e = self.pop_effect_or_null(m)?;
                let target = m.pop_object()?;
                let duration = m.pop_float()?;
                let creator = m.pop_object()?;
                // The ability is popped for more than 5 arguments alone (`5 < argc` at 0x0065CAB5), else it stays 0.
                let ability = if args >= 6 { m.pop_int()? } else { 0 };
                // A null effect: nothing applied (effect_access.md).
                let Some(mut e) = e else { return Ok(()) };
                // Only an object whose type byte (+0x14) is 6 (a creature), 10 (a placeable), 12 (an area of effect) or 4 (an
                // area, which GetObjectById 0x005D5BE0 never answers) takes it; for any other, or none, the effect is freed
                // (0x0065CAFB-0x0065CB07, 0x0065CB6B).
                if !self.world.get(target).is_some_and(|o| {
                    matches!(
                        o.kind,
                        ObjectType::Creature | ObjectType::Placeable | ObjectType::AreaOfEffect
                    )
                }) {
                    return Ok(());
                }
                // A death effect on any target taken (type 7, `CMP [local_18+0x24],7` at 0x0065CB34) whose slot 0x168
                // (`is_immortal`: a creature's, immortal or in a deathblow; another kind's stored int) answers non-zero
                // has slot 0x16C(0) called (0x0065CB52: `set_immortal` 0, whose Health minimum write is the exe's
                // property 7 write) so it dies. The exe does it after Prepare; Prepare reads neither the immortal flag
                // nor the health minimum, so the order shows nothing.
                let immortal = crate::world::creature::immortal::is_immortal(self.world, target) != 0; // slot 0x168 at 0x0065CB40
                if e.kind == TYPE_DEATH && immortal {
                    crate::world::creature::immortal::set_immortal(self.world, target, 0);
                }
                prepare(self.world, &mut e, duration_type, duration, creator, ability);
                self.apply_effect_on_object(target, e); // CALL 0x007A1A20 at 0x0065CB5C
            }
            ENGINE_APPLY_EFFECT_AT_LOCATION => {
                // Engine_ApplyEffectAtLocation (0x0065C830, effect_access.md): on the location's
                // area, the effect prepared, its vector 0 the position and 1 the orientation. The
                // creator none makes the area the creator; any other must be the area or an object
                // in it, else the effect is dropped. An area of effect made there is the world's (aoe.rs); a visual
                // effect is kept on the area for the host to draw.
                let duration_type = m.pop_int()?;
                let e = self.pop_effect_or_null(m)?;
                let l = self.pop_location(m)?;
                let duration = m.pop_float()?;
                let creator = m.pop_object()?;
                let ability = if args > 5 { m.pop_int()? } else { 0 };
                // A null effect copy: nothing (effect_access.md).
                let Some(mut e) = e else { return Ok(()) };
                if self.world.get(l.area).is_none_or(|a| a.kind != ObjectType::Area) {
                    return Ok(());
                }
                let creator = if creator == OBJECT_INVALID { l.area } else { creator };
                let in_area = creator == l.area
                    || self
                        .world
                        .get(creator)
                        .is_some_and(|o| o.kind != ObjectType::Module && o.area == l.area);
                if !in_area {
                    return Ok(());
                }
                prepare(self.world, &mut e, duration_type, duration, creator, ability);
                // The location's two vectors as they are: its position (+0x0, `SetVector(0)` at 0x0065C986) and its orientation
                // (+0x10, `SetVector(1)` at 0x0065C9AF), (0, 0, 0) for a location whose orientation was never set.
                e.vectors = vec![l.position, l.vector()];
                self.hold_effect(l.area, e);
            }
            REMOVE_EFFECT => {
                // RemoveEffect (ScriptCommand::REMOVEEFFECT 0x00674590): a null effect does nothing, and one whose own
                // duration type (+0x28) is 5 or 6, innate or death, is never removed (both skip to the free); else
                // what matches its id (+0x20) goes, through the holder's 0x007A0C90 with its flag 0 (pushed at
                // 0x00674635), which adds the matchers "duration type != 6, 5, 4" (0x00695400 negated,
                // 0x007A0CA2-0x007A0D0C) on the holder's own effects, and skips an already invalid one (0x007A0A90):
                // `removable`. So an equipped item's effect (4) stays, as when effect_death_h's
                // Effects_RemoveAllEffects (core_h) walks GetEffects and removes each at death (#305).
                let target = m.pop_object()?;
                if let Some(e) = self.pop_effect_or_null(m)?
                    && e.duration_type != DURATION_INNATE
                    && e.duration_type != DURATION_DEATH
                {
                    let id = e.id;
                    self.remove_effects_where(target, |held| held.id == id);
                }
            }
            REMOVE_EFFECTS_BY_PARAMETERS => {
                // RemoveEffectsByParameters (0x00673940, effect_access.md): by type unless 0, by
                // ability where above 0, by creator unless none; on any holder, an area too.
                let target = m.pop_object()?;
                let kind = m.pop_int()?;
                let ability = m.pop_int()?;
                let creator = m.pop_object()?;
                // CMP EAX,-1 / JZ at 0x00673A5C: only -1 omits CreatorIs, and OBJECT_INVALID is -1.
                self.remove_effects_where(target, |e| {
                    (kind == 0 || e.kind == kind)
                        && (ability <= 0 || e.ability == ability)
                        && (creator == CREATOR_ANY || e.creator == creator)
                });
            }
            REMOVE_ALL_EFFECTS => {
                // RemoveAllEffects (0x00673AB0, effect_access.md; `EffectMatcher::AbilityIsInjury` 0x00651850 is an ability above 500000 and below 0x7A184, `IgnoreDeathIs` 0x00651830 the effect's IgnoreDeath against the asked value): bIgnoreInjuries leaves the
                // injuries (abilities 500001 to 500099, `EffectMatcher::AbilityIsInjury` 0x00651850: above 500000 and below
                // 0x7A184); bDeath takes only the types whose
                // effects.gda (136) IgnoreDeath is 0 (`EffectMatcher::IgnoreDeathIs` 0x00651830; all, with no tables at hand;
                // `CGameEffect::GetIgnoreDeath` 0x00A653A0 reads
                // the column through `GetEffectsTableInt` 0x00A65260, whose default is 0).
                let target = m.pop_object()?;
                let ignore_injuries = m.pop_int()? != 0;
                let death = m.pop_int()? != 0;
                let data = self.data;
                let ignores_death =
                    |kind: i32| data.and_then(|d| d.m2da_int(136, "IgnoreDeath", kind, "")).unwrap_or(0) != 0;
                self.remove_effects_where(target, |e| {
                    !(ignore_injuries && (500_001..=500_099).contains(&e.ability)) && !(death && ignores_death(e.kind))
                });
            }
            REMOVE_EFFECTS_BY_CREATOR => {
                // RemoveEffectsByCreator (0x00674690, effect_access.md): the creator's effects, of
                // the ability unless 0 (a negative one is a filter too), on the objects of the
                // creator's area alone: not the area's own, nor any elsewhere. A creator in no area
                // makes the exe read through a null list (a crash); here nothing is done.
                let creator = m.pop_object()?;
                let ability = m.pop_int()?;
                let Some(area) = self
                    .world
                    .get(creator)
                    .filter(|o| !matches!(o.kind, ObjectType::Area | ObjectType::Module))
                    .map(|o| o.area)
                    .filter(|&a| self.world.get(a).is_some_and(|a| a.kind == ObjectType::Area))
                else {
                    return Ok(());
                };
                // The area's list (+0x690, `LEA ESI,[EAX+0x690]` at 0x0067471F) walked in its order, by x (`area_by_x`), so
                // the holders' removals, and the REMOVE_EFFECT events they raise, come in that order.
                let here = crate::world::creature::nearest::area_by_x(self.world, area);
                for id in here {
                    self.remove_effects_where(id, |e| e.creator == creator && (ability == 0 || e.ability == ability));
                }
            }
            GET_EFFECTS => {
                let object = m.pop_object()?;
                let kind = m.pop_int()?;
                let ability = m.pop_int()?;
                let creator = if args > 3 { m.pop_object()? } else { OBJECT_INVALID };
                let duration_type = if args > 4 { m.pop_int()? } else { 0 };
                let id = if args > 5 { m.pop_int()? } else { -1 };
                // GetEffects (`ScriptCommand::GetEffectsOrHasEffects` 0x00673D70, command 0x2C8): an ability of -1 is taken as 0
                // (0x00673DD0), then the holder's `EffectsHolder::CollectMatchingEffects` (0x00A64D10), which asks
                // `EffectList::CollectMatchingEffects` (0x00A64950) with includeInvalid 0: valid effects only, the type (0
                // any), the creator (-1 any), the ability (0 any), the id (-1 any) and the duration type (0 any), each
                // otherwise exactly. So an effect listed invalid, a refused one before its holder's next age among them, is
                // not given back.
                let ability = if ability == -1 { 0 } else { ability };
                let found: Vec<EffectData> = self.world.get(object).map_or_else(Vec::new, |o| {
                    o.effects
                        .list
                        .iter()
                        .filter(|e| {
                            !e.invalid
                                && (kind == 0 || e.kind == kind)
                                && (creator == OBJECT_INVALID || e.creator == creator)
                                && (ability == 0 || e.ability == ability)
                                && (id == -1 || e.id == id)
                                && (duration_type == 0 || e.duration_type == duration_type)
                        })
                        .cloned()
                        .collect()
                });
                let handles = found.into_iter().map(|e| self.keep_effect(e)).collect();
                m.push(Value::array(0x53, handles));
            }
            GET_HAS_EFFECTS => {
                // GetHasEffects (0x00673D70, effect_access.md): valid effects alone; type 0 any;
                // ability -1 or 0 any (so an effect of ability 0 cannot be asked for alone).
                let object = m.pop_object()?;
                let kind = m.pop_int()?;
                let ability = m.pop_int()?;
                // GetEffectsOrHasEffects 0x00673D70 pops the creator, the duration type and the id for more than 3, 4
                // and 5 arguments, whichever of its two commands runs.
                if args > 3 {
                    m.pop_object()?;
                }
                for above in [4, 5] {
                    if args > above {
                        m.pop_int()?;
                    }
                }
                let any = self.world.get(object).is_some_and(|o| {
                    o.effects.list.iter().any(|e| {
                        !e.invalid
                            && (kind == 0 || e.kind == kind)
                            && (matches!(ability, -1 | 0) || e.ability == ability)
                    })
                });
                m.push(Value::Int(any.into()));
            }
            GET_EFFECTS_BY_CREATOR => {
                // GetEffectsByCreator (COMMAND_GETEFFECTSBYCREATOR 0x00673FB0): pops the creator, nAbilityID and, with
                // three arguments, nType (0 any). The effects of every object in the creator's area (an area as
                // creator: itself) and then the area's own, each holder's list in order, collected by
                // `EffectList::CollectMatchingEffects` 0x00A64950: valid ones only, the type (0 any), the creator
                // (invalid any), the ability (+0x44; 0 any, any other value exactly, -1 too).
                // The area: the creator itself where it is one (slot +0x8 at 0x00674073), else a `CCObject`'s (slot +0x18 at
                // 0x00674087) area id +0x254 through `GetAreaById` (0x005D5960 at 0x0067409E), which answers only an area; the
                // module, or an object in no area, has none and the array is empty (`JZ` at 0x0067408B, 0x006740A7). The
                // area's objects are walked in its list's order (+0x690 at 0x006740AD, `area_by_x`), its own holder (+0xCC
                // at 0x00674135) last.
                // nType is popped only with more than 2 arguments (`JLE` at 0x00674044), else 0. A creator that is no game object is called through
                // unchecked (0x0067406C), a crash; here the array is empty. The -0x27F and -0x27E of a failed pop or
                // push (0x0067401D, 0x00674184): `?` here, `Machine::push` cannot fail.
                let creator = m.pop_object()?;
                let ability = m.pop_int()?;
                let kind = if args > 2 { m.pop_int()? } else { 0 };
                let area = self
                    .world
                    .get(creator)
                    .and_then(|c| match c.kind {
                        ObjectType::Area => Some(creator),
                        k if k.is_object() => Some(c.area),
                        _ => None,
                    })
                    .filter(|&a| self.world.get(a).is_some_and(|a| a.kind == ObjectType::Area));
                let mut holders: Vec<u32> = area.map_or_else(Vec::new, |area| {
                    crate::world::creature::nearest::area_by_x(self.world, area)
                });
                holders.extend(area);
                let found: Vec<EffectData> = holders
                    .into_iter()
                    .flat_map(|id| self.effects_on(id, kind, 0, creator))
                    .filter(|e| !e.invalid && (ability == 0 || e.ability == ability))
                    .collect();
                let handles = found.into_iter().map(|e| self.keep_effect(e)).collect();
                m.push(Value::array(0x53, handles));
            }
            HAS_DEATH_EFFECT => {
                // HasDeathEffect (0x00668A20, case 0x00668B85; DAOLib dev/script_commands/stats.md): the creature's top
                // effect a valid death-duration one (`HasTopDeathEffect` 0x0079F4A0, called at 0x00668B90 on the holder,
                // `ADD ECX,0x70`), and with the first int above 0 (`SETG`, 0x00668B89) its flag 3 set too; dead by health alone,
                // or anything not a creature, FALSE.
                let (object, flag, _) = Self::pop_object_property(m, args)?; // CALL 0x00A2F6D0 at 0x00668A2E
                let require_flag3 = flag > 0; // CALL 0x00A2F3C0 at 0x00668A5F
                let dying = self
                    .world
                    .get(object)
                    .is_some_and(|o| o.kind == ObjectType::Creature && has_top_death_effect(o, require_flag3)); // CALL 0x0079F4A0 at 0x00668B90
                m.push(Value::Int(dying.into()));
            }
            GET_EFFECTS_FLAGS => {
                // GetEffectsFlags (0x00668A20, effect_access.md): the flags of its valid effects
                // together with a creature's base flags (0x006A9000, apr_base's DefaultEffectFlags, 0x00748434); 0 for an
                // area or the module.
                let (object, _, _) = Self::pop_object_property(m, args)?;
                m.push(Value::Int(effects_flags(self.world, self.data, object)));
            }
            APPLY_EFFECT_VISUAL_EFFECT => {
                // ApplyEffectVisualEffect (ScriptCommand::EFFECTVISUALEFFECT 0x0065D300, effect_access.md): a new visual
                // effect (`CGameEffect(4)` at 0x0065D3D2), no Prepare: the duration type its low byte (`MOVZX` at
                // 0x0065D3ED, any value kept), the row in int 0 (`SetInteger(0)` at 0x0065D3FE), the duration in whole
                // milliseconds for any duration type (times the double 1000.0 at 0x00AEBC00, `FISTP` truncating at
                // 0x0065D423), the creator through `SetCreatorFromObjectId` (0x0079F410 at 0x0065D438, [`creator_of`]), the
                // ability as given (0x0065D441). It goes on whatever `GetObjectById` (0x005D5BE0 at 0x0065D452) answers,
                // anything but an area, the module or the party (`ObjectType::is_object`), through the holder's AddEffect
                // (0x007A1A20 at 0x0065D45F, [`Self::hold_effect`]), its type not tested; for any other id it is freed
                // (0x0065D481), made all the same: the constructor took the game's next effect id (0x00A65334) before
                // the target was looked up, so the effect made after has the id past it. The visual's own start, an
                // innate one under a death made no picture, is the type-4 handler's (`apply_visual_effect`,
                // 0x007A00A0). The host draws it from the list.
                // Not ported: the VM's error code for a failed pop (0x0065D338), which is `?` here; `operator new`
                // answering null (0x0065D3CC), which Rust's allocation never does; the free (0x0065D481), which
                // ownership does. Left: the duration's low dword alone stored (0x0065D427), which differs from the
                // whole only past 2^31 ms, some 24 days, a length no script gives a visual.
                let creator = m.pop_object()?;
                let target = m.pop_object()?;
                let vfx = m.pop_int()?;
                let duration_type = i32::from(m.pop_int()? as u8);
                let duration = m.pop_float()?;
                let ability = m.pop_int()?;
                let mut e = self.new_effect(TYPE_VISUAL_EFFECT, creator_of(self.world, creator));
                e.duration_type = duration_type;
                e.duration = crate::ai::ai_slice::ms_of(duration) / crate::ai::ai_slice::MS_PER_SECOND;
                e.ability = ability;
                e.ints = vec![vfx];
                if self.world.get(target).is_some_and(|o| o.kind.is_object()) {
                    self.hold_effect(target, e);
                }
            }
            // GetLocalEffect 0x00657670: handler (DAOLib dev/script_commands)
            GET_LOCAL_EFFECT => {
                // GetLocalEffect (`ScriptBackend::ForScript_GetLocalEffect` 0x00703210): the object popped, then the name.
                // No such object (GetGameObjectById null, `JZ` at 0x00657721), or one with no variable table: the null
                // effect pushed (EDI's 0 at 0x006576BC). Only three classes keep a table: an area by its type byte (4,
                // +0x260 at 0x00657733), the module (3, +0x394 at 0x00657746) and a `CCObject` by its cast (slot +0x18,
                // +0x2E0 at 0x00657760); the party, a world map or a pin has none (`JZ` at 0x00657755,
                // `ObjectType::has_script_state`). Else a copy of the variable's effect (`CGameEffect_copy` 0x00A65130),
                // or, with no variable of that name, a new `CGameEffect(0)` (0x00703287): type 0, id 0, its creator the
                // constructor's -1 (0x00A652FD).
                // Not ported: the VM's error codes for a failed pop or push (0x006576D8, 0x006577B7), which are `?` here;
                // `operator new` answering null (0x007032A3), which Rust's allocation never does; the key built from the
                // name (0x00657777) and the frees (0x006577CA, 0x004C0DB0), which the map and ownership do.
                let object = m.pop_object()?;
                let name = m.pop_string()?;
                let Some(o) = self.world.get(object).filter(|o| o.kind.has_script_state()) else {
                    m.push(null_effect());
                    return Ok(());
                };
                let e = match o.locals.effects.get(&*name).cloned() {
                    Some(e) => e,
                    None => self.new_effect(0, OBJECT_INVALID),
                };
                let v = self.keep_effect(e);
                m.push(v);
            }
            // SetLocalEffect 0x00657800: handler (DAOLib dev/script_commands)
            SET_LOCAL_EFFECT => {
                // SetLocalEffect (`ScriptBackend::ForScript_SetLocalEffect` 0x007040C0): the object popped, the name, then
                // the effect. No such object (GetGameObjectById null, `JZ` at 0x006578C4), or one with no variable table,
                // stores nothing: only an area by its type byte (4, +0x260 at 0x006578D6), the module (3, +0x394 at
                // 0x006578E7) and a `CCObject` by its cast (slot +0x18, +0x2E0 at 0x00657901) keep one; the party, a world
                // map or a pin has none (`JZ` at 0x006578F6, `ObjectType::has_script_state`).
                // Not ported: the VM's error codes for a failed pop (0x00657865, 0x00657890), which are `?` here; the key
                // built from the name (0x0065791D) and the frees (0x0065794A, 0x004C0DB0), which the map and ownership do.
                // Left: the null effect (an `effect` variable never assigned), which the exe hands on unchecked
                // (0x00657927) and both copies read through (`MOV EAX,[EDI+0x20]` at 0x00A65169, `MOV EDX,[ECX+0x4]` at
                // 0x007023D6): a crash under a name found. Here it is stored as an empty effect (`pop_effect`).
                let object = m.pop_object()?;
                let name = m.pop_string()?.to_string();
                let e = self.pop_effect(m)?;
                // ForScript_SetLocalEffect (0x007040C0): a declared name only (`FindOrCreateVariable` 0x00703BF0 with
                // create 0, `PUSH 0x0` at 0x0065792D), as the other setters; the effect stored as a copy
                // (`CGameEffect_copy` 0x00A65130 into a new one, `operator=` 0x007023D0 over one already there).
                let declared_first = self.data.is_some_and(|d| d.locals_declared_first());
                if let Some(o) = self.world.get_mut(object).filter(|o| o.kind.has_script_state()) {
                    crate::scripting::commands::store(&mut o.locals.effects, name, e, declared_first);
                }
            }
            // GetCurrentEffect 0x006604D0: handler (DAOLib dev/script_commands)
            GET_CURRENT_EFFECT => {
                // GetCurrentEffect (ScriptCommand::GETCURRENTEFFECT 0x006604D0): a copy of the effect 0 of the calling
                // object's own current event where that is an APPLY_EFFECT or REMOVE_EFFECT one ([`Self::current_effect`]),
                // so a script run on the object by no event of its own (Deprecated_ExecuteScript) inside one reads it too;
                // with no event, any other, or no such object, the null effect (the `edi = 0` default pushed through
                // structure 3 at 0x00660561; effect_access.md), which GetEffectType reads as -1 and IsEffectValid as 0.
                let v = match self.current_effect(m.caller).cloned() {
                    Some(e) => self.keep_effect(e),
                    None => null_effect(),
                };
                m.push(v);
            }
            // SetIsCurrentEffectValid 0x00660580: handler (DAOLib dev/script_commands)
            SET_IS_CURRENT_EFFECT_VALID => {
                // SetIsCurrentEffectValid (ScriptCommand::SETISCURRENTEFFECTVALID 0x00660580): the effect found as
                // GetCurrentEffect finds it (0x00660580's lookup is 0x006604D0's, [`Self::current_effect`]: effect 0 of the
                // caller's own APPLY_EFFECT or REMOVE_EFFECT event) has its invalid word set to "the value is 0" (`SETZ` at
                // 0x0066063A, `SetInvalidWord` 0x00424030 at 0x00660640), whatever ran the event: so GetCurrentEffect's copy
                // reads it after. Nothing is done with no such effect. The code that raised the event reads the word once it
                // is done; here that is the raise's own flag (`Running::valid`), set too while a raise is running.
                let valid = m.pop_int()? != 0;
                if self.current_effect(m.caller).is_some() {
                    if let Some(v) = self.world.effect_events.valid.as_mut() {
                        *v = valid;
                    }
                    if let Some(e) = self
                        .world
                        .get_mut(m.caller)
                        .and_then(|o| o.current_event.as_mut())
                        .and_then(|e| e.effects.first_mut())
                    {
                        e.invalid = !valid;
                    }
                }
            }
            // EffectDamage 0x00662870: handler (DAOLib dev/script_commands)
            EFFECT_DAMAGE => {
                // EffectDamage: the amount in float 0, the damage type, flags and impact effect in
                // ints 0 to 2 (effect_damage_h reads them so; the exe sets them so).
                let amount = m.pop_float()?;
                let ints = vec![m.pop_int()?, m.pop_int()?, m.pop_int()?];
                let e = EffectData {
                    ints,
                    floats: vec![amount],
                    ..self.new_effect(TYPE_DAMAGE, self.self_creator(m)) // EffectDamage 0x00662870: creator set at 0x006629A6
                };
                let v = self.keep_effect(e);
                m.push(v);
            }
            EFFECT_IMPACT => {
                // EffectImpact (0x00662A00, effect_access.md): the damage in float 0, the weapon
                // (unchecked) in object 0, the impact effect, ability and damage type in ints 0 to
                // 2 (combat_h reads them so); its creator OBJECT_SELF where that is an object.
                let damage = m.pop_float()?;
                let weapon = m.pop_object()?;
                let ints = vec![m.pop_int()?, m.pop_int()?, m.pop_int()?];
                let creator = self.self_creator(m);
                let e = EffectData {
                    ints,
                    floats: vec![damage],
                    objects: vec![weapon],
                    ..self.new_effect(TYPE_IMPACT, creator)
                };
                let v = self.keep_effect(e);
                m.push(v);
            }
            EFFECT_MODIFY_PROPERTY | EFFECT_MODIFY_PROPERTY_HOSTILE => {
                // EffectModifyProperty, and its hostile twin (EFFECT_TYPE_DECREASE_PROPERTY):
                // property i in int i, its change in float i; the second and third pairs only
                // while their property is above 0 (0x00662BB0, effect_access.md); its creator
                // OBJECT_SELF where that is an object.
                let kind = if command == EFFECT_MODIFY_PROPERTY_HOSTILE {
                    TYPE_DECREASE_PROPERTY
                } else {
                    TYPE_MODIFY_PROPERTY
                };
                let creator = self.self_creator(m);
                let mut e = self.new_effect(kind, creator);
                let mut taking = true;
                for slot in 0..3 {
                    let property = m.pop_int()?;
                    let change = m.pop_float()?;
                    taking &= slot == 0 || property > 0;
                    if taking {
                        e.ints.push(property);
                        e.floats.push(change);
                    }
                }
                let v = self.keep_effect(e);
                m.push(v);
            }
            // EffectAreaOfEffect 0x00662610: handler (DAOLib dev/script_commands)
            EFFECT_AREA_OF_EFFECT => {
                // EffectAreaOfEffect (effect_access.md): its id in int 0, its script in string 0 with the
                // first ".ncs" REMOVED (0x00662765 calls the replace 0x004C2FC0 on the script with the pattern
                // 0x00B00A38 ".ncs" first, its length taken for the cut, and 0x00ADEF14, "", second), its visual
                // effect in engine int 2 (EFFECT_INTEGER_VFX, the +0x54 arrays) where one is given. Its apply makes the
                // area (aoe.rs).
                // Not ported: the VM's error codes for a failed pop or push (0x0066268C, 0x006626BA, 0x0066280F), which
                // are `?` here, `Machine::push` never failing; `operator new` answering null (0x006626FA), which Rust's
                // allocation never does; the local effect's deleting destructor once the VM holds its copy (0x00662822)
                // and the wide strings' (0x004C0DB0), which ownership does.
                let id = m.pop_int()?;
                let script = m.stack_pop_resource()?; // StackPopResource, 0x0066269D
                // The visual effect is popped for more than 2 arguments alone (`006626cc CMP argc,2 / JLE`), else 0.
                let vfx = if args > 2 { m.pop_int()? } else { 0 };
                // The creator is the caller's id itself wherever `GetGameObjectById` (0x005D5840 at 0x006627B2) answers it,
                // an area and the module too but not the party, which the object array does not hold: `CGameEffect::SetCreator`
                // (0x00A65250 at 0x006627C1) stores it as given, so an area of effect calling stays the creator, not its own
                // creator as `SetCreatorFromObjectId` would make it. Else the constructor's -1.
                let creator = if self.world.get(m.caller).is_some_and(|o| o.kind != ObjectType::Party) {
                    m.caller
                } else {
                    OBJECT_INVALID
                };
                let mut e = EffectData {
                    ints: vec![id],
                    // String::ToLowerAscii first (0x0066271C), so a ".NCS" is cut too and the name is kept in lower case.
                    strings: vec![script.to_ascii_lowercase().replacen(".ncs", "", 1)],
                    ..self.new_effect(TYPE_AOE, creator)
                };
                if vfx > 0 {
                    put(&mut e.engine.ints, 2, 0, vfx);
                }
                let v = self.keep_effect(e);
                m.push(v);
            }
            APPLY_EFFECT_MODIFY_PROPERTY | REMOVE_EFFECT_MODIFY_PROPERTY => {
                // On OBJECT_SELF, the creature whose effect script runs, not the effect's target;
                // any other effect, or an OBJECT_SELF not a creature, is ignored (0x0066B3C0,
                // effect_access.md). Validity is not checked; twice applied is twice added.
                let e = self.pop_effect(m)?;
                let creature = self.world.get(m.caller).is_some_and(|o| o.kind == ObjectType::Creature);
                if creature && (e.kind == TYPE_MODIFY_PROPERTY || e.kind == TYPE_DECREASE_PROPERTY) {
                    let sign = if command == REMOVE_EFFECT_MODIFY_PROPERTY {
                        -1.0
                    } else {
                        1.0
                    };
                    self.modify_properties(m.caller, &e, sign);
                }
            }
            ENGINE_APPLY_EFFECT_ON_PARTY => {
                // Engine_ApplyEffectOnParty (0x00672200, effect_access.md): prepared once, then a
                // copy (one id for all) to each member of the active party, the creator left out
                // if asked; the pool outside the party gets none. No dead or area test.
                let duration_type = m.pop_int()?;
                let e = self.pop_effect_or_null(m)?;
                let duration = m.pop_float()?;
                let creator = m.pop_object()?;
                let ability = m.pop_int()?;
                let exclude_creator = m.pop_int()? != 0;
                // A null effect (an `effect` variable never assigned): nothing prepared, nothing applied (`JZ` at
                // 0x006722D4, past the members' walk).
                let Some(mut e) = e else { return Ok(()) };
                prepare(self.world, &mut e, duration_type, duration, creator, ability);
                for member in crate::game::party::membership::members(self.world) {
                    if self.world.get(member).is_some() && !(exclude_creator && member == creator) {
                        self.apply_effect_on_object(member, e.clone()); // ApplyEffectOnParty: CALL 0x007A1A20 at 0x006723C5
                    }
                }
            }
            SIGNAL_DAMAGE => {
                // SignalDamage (oDamager, oTarget), 0x00662310: popped in that order, both creatures (`GetCreatureById`,
                // 0x0066235B-0x0066236D) or nothing; the rest of its gates (the target in the party, the damager hostile,
                // the one on screen and the other not) and the off-screen arrow are the host's floaty layer's
                // (`FloatyRequest::Damage`).
                let damager = m.pop_object()?;
                let target = m.pop_object()?;
                let creature = |o: u32| {
                    self.world
                        .get(o)
                        .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature)
                };
                if creature(damager) && creature(target) {
                    self.world
                        .interface
                        .floaties
                        .push(crate::gui::FloatyRequest::Damage { damager, target });
                }
            }
            SET_PROJECTILE_IMPACT_EVENT => {
                // SetProjectileImpactEvent (0x00661E50, DAOLib dev/script_commands/objects.md): a
                // copy of the event kept on the projectile for its impact (land_projectiles), a
                // second call's in the first's place; nothing for anything not a projectile.
                let o = m.pop_object()?;
                let e = self.pop_event(m)?;
                if let Some(p) = self.world.get_mut(o).and_then(|o| o.projectile.as_mut()) {
                    p.impact = Some(e);
                }
            }
            FIRE_HOMING_PROJECTILE => {
                // FireHomingProjectile (0x00661C70's case 0x172): no wide angle, the target point
                // (0, 0, 0) and the target object as given, not checked.
                let kind = m.pop_int()?;
                let source = m.pop_vector()?;
                let target = m.pop_object()?;
                let crust = m.pop_int()?;
                let event_target = m.pop_object()?;
                let id = self.fire_projectile(kind, source, Vec3::ZERO, target, crust, false, event_target);
                m.push(Value::Object(id));
            }
            FIRE_PROJECTILE => {
                // FireProjectile (0x00661C70's case 0xC1): the target object none.
                let kind = m.pop_int()?;
                let source = m.pop_vector()?;
                let point = m.pop_vector()?;
                let crust = m.pop_int()?;
                let wide_angle = m.pop_int()? != 0;
                let event_target = m.pop_object()?;
                let id = self.fire_projectile(kind, source, point, OBJECT_INVALID, crust, wide_angle, event_target);
                m.push(Value::Object(id));
            }
            SET_INDIVIDUAL_IMPACT_AOE_EVENT => {
                // SetIndividualImpactAOEEvent (0x0065C580, DAOLib dev/script_commands/aoe.md):
                // EVENT_TYPE_SPELLSCRIPT_INDIVIDUAL_IMPACT (1066), creator OBJECT_SELF, int 0 the
                // ability, objects 0 and 1 the caster and target and 2 the location's area,
                // floats 0 to 2 its position, string 0 the running script's name; queued to
                // OBJECT_SELF nBaseDelay + Random(150) milliseconds on, to run that script (the
                // calling spell script, which reads the event back), not the object's own. Nothing
                // is checked. An OBJECT_SELF not there: the exe's event goes nowhere; none queued.
                // The due time is the world timer plus the delay (AddEventDeltaTime 0x0064ACE0 -> EC::WorldTimer::AddTime
                // 0x00A35B90): the delay compared SIGNED with a day's milliseconds (none queued at a day or more), added to
                // the time of day, a day carried when the sum is not below a day UNSIGNED, its milliseconds then the sum less
                // a day. So a negative delay whose sum stays at or above 0 is due already and goes on the next pass
                // (AddEventLater, the delay being non-zero). One that takes the time of day below 0 takes the carry and keeps
                // negative milliseconds: the compare 0x00A35BE0 answers -2 for it, so AddEventLater, which walks the queue
                // from its end for an entry it answers -1 to, puts it last, and every event queued after goes before it;
                // EventPending (0x0064A850) delivers it only once it is first, every other event delivered. With events
                // always waiting in play that never happens: none is queued here.
                // It is queued as the engine's event 0x1D (`PUSH 0x1d` at 0x0065C71C), not a script event (10): neither the
                // queue (0x0064ACE0, 0x00A35B90) nor ProcessEvent (0x0064A8C0: the object by id, then its handler, slot
                // 0xC8) tests the type, and the handler (0x00698A50 case 0x1D) stores the event and runs the script of its
                // string 0, the object's switched-off types and its listeners not consulted
                // (`events::event_handler_runs_named_script`).
                let caster = m.pop_object()?;
                let target = m.pop_object()?;
                let ability = m.pop_int()?;
                let l = self.pop_location(m)?;
                let delay = if args > 4 { m.pop_int()? } else { 0 };
                let me = m.caller;
                let delay = delay.wrapping_add(self.random(150));
                let (_, time_of_day) = self.world.world_timer();
                // The day's bound is AddEventDeltaTime's own ([`World::add_event_delta_time`]); a negative delay is due that
                // far in the past and, being non-zero, goes before the events due with it (0x0064AD56).
                if self.world.get(me).is_some() && i64::from(time_of_day) + i64::from(delay) >= 0 {
                    let mut e = EventData::new(1066);
                    (e.creator, e.target) = (me, me);
                    e.ints = vec![ability];
                    e.objects = vec![caster, target, l.area];
                    e.floats = l.position.to_array().to_vec();
                    e.strings = vec![m.script.clone()];
                    e.plain = Some(crate::world::state::ai_master::NAMED_SCRIPT_EVENT);
                    let script = Some(m.script.clone());
                    self.world.add_event_delta_time(me, 0, delay, e, script);
                }
            }
            _ => unreachable!("handles() lists only these"),
        }
        Ok(())
    }
}

pub(crate) fn handles(command: u16) -> bool {
    match command {
        EFFECT_COMMAND
        | IS_EFFECT_VALID
        | GET_EFFECT_TYPE
        | GET_EFFECT_CREATOR
        | GET_EFFECT_DURATION_TYPE
        | GET_EFFECT_ABILITY_ID
        | GET_EFFECT_FLAGS
        | GET_EFFECT_ANIMATION
        | GET_EFFECT_ID
        | SET_IS_CURRENT_EFFECT_VALID => true,
        SET_EFFECT_CREATOR
        | SET_EFFECT_ABILITY_ID
        | SET_EFFECT_FLAGS
        | SET_EFFECT_ANIMATION
        | GET_EFFECT_INTEGER
        | GET_EFFECT_FLOAT
        | GET_EFFECT_OBJECT
        | GET_EFFECT_STRING
        | REMOVE_EFFECT
        | REMOVE_EFFECTS_BY_CREATOR
        | GET_LOCAL_EFFECT => true,
        GET_EFFECTS_FLAGS => true, // GetEffectsFlags
        SET_EFFECT_INTEGER
        | SET_EFFECT_FLOAT
        | SET_EFFECT_OBJECT
        | SET_EFFECT_STRING
        | SET_EFFECT_ENGINE_INTEGER
        | SET_EFFECT_ENGINE_FLOAT
        | SET_EFFECT_ENGINE_OBJECT
        | SET_EFFECT_ENGINE_VECTOR
        | GET_HAS_EFFECTS
        | GET_EFFECTS_BY_CREATOR
        | SET_LOCAL_EFFECT
        | REMOVE_ALL_EFFECTS => true,
        REMOVE_EFFECTS_BY_PARAMETERS => true,
        ENGINE_APPLY_EFFECT_ON_OBJECT | ENGINE_APPLY_EFFECT_AT_LOCATION | APPLY_EFFECT_VISUAL_EFFECT | GET_EFFECTS => {
            true
        }
        HAS_DEATH_EFFECT => true,
        GET_CURRENT_EFFECT => true,
        EFFECT_DAMAGE => true,                                                // EffectDamage
        EFFECT_AREA_OF_EFFECT => true,                                        // EffectAreaOfEffect
        EFFECT_MODIFY_PROPERTY | EFFECT_MODIFY_PROPERTY_HOSTILE => true, // EffectModifyProperty, EffectModifyPropertyHostile
        EFFECT_IMPACT => true,                                           // EffectImpact
        APPLY_EFFECT_MODIFY_PROPERTY | REMOVE_EFFECT_MODIFY_PROPERTY => true, // ApplyEffectModifyProperty, RemoveEffectModifyProperty
        ENGINE_APPLY_EFFECT_ON_PARTY => true,                                 // Engine_ApplyEffectOnParty
        SIGNAL_DAMAGE | SET_PROJECTILE_IMPACT_EVENT => true,                  // SignalDamage, SetProjectileImpactEvent
        FIRE_HOMING_PROJECTILE => true,                                       // FireHomingProjectile
        FIRE_PROJECTILE => true,                                              // FireProjectile
        SET_INDIVIDUAL_IMPACT_AOE_EVENT => true,                              // SetIndividualImpactAOEEvent
        _ => false,
    }
}

#[cfg(test)]
mod tests {

    /// `ScriptCommand::EFFECTDAMAGE` (0x00662870): EffectDamage (fAmount, nType, nFlags, nImpact).
    mod effect_damage {
        use super::super::super::{EffectData, TYPE_DAMAGE};
        use crate::math::Vec3;
        use crate::scripting::commands::Functions;
        use crate::scripting::commands::names::EFFECT_DAMAGE;
        use crate::scripting::machine::{Machine, Op, Script};
        use crate::scripting::value::OBJECT_INVALID;
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
        use crate::test_support::{call, world};
        use crate::world::World;
        use crate::world::state::engine_structures::EngineData;
        use crate::world::state::object::ObjectType;
        use std::sync::Arc;

        fn made(w: &mut World, caller: u32) -> EffectData {
            let stack = call(w, caller, EFFECT_DAMAGE, &[F(12.5), I(3), I(4), I(5)]);
            assert_eq!(stack.len(), 1);
            let Value::Engine(e) = &stack[0] else {
                panic!("{stack:?}")
            };
            let Some(EngineData::Effect(e)) = w.engine(e.id) else {
                panic!("no effect")
            };
            e.clone()
        }

        /// CGameEffect(0x3F5) at 0x0066292D: a damage effect, a new id each call.
        #[test]
        fn effectdamage_0x00662870_pushes_a_new_damage_effect() {
            let (mut w, _) = world();
            let hero = w.hero();
            let a = made(&mut w, hero);
            let b = made(&mut w, hero);
            assert_eq!((a.kind, b.kind), (TYPE_DAMAGE, TYPE_DAMAGE));
            assert_ne!(a.id, 0);
            assert_ne!(a.id, b.id);
        }

        /// SetFloat(0) at 0x0066294B: the amount in float 0 alone.
        #[test]
        fn effectdamage_0x00662870_keeps_the_amount_in_float_0() {
            let (mut w, _) = world();
            let hero = w.hero();
            assert_eq!(made(&mut w, hero).floats, [12.5]);
        }

        /// SetInteger(0), (1), (2) at 0x00662958, 0x00662966, 0x00662974: the ints in the order popped.
        #[test]
        fn effectdamage_0x00662870_keeps_the_ints_in_pop_order() {
            let (mut w, _) = world();
            let hero = w.hero();
            let e = made(&mut w, hero);
            assert_eq!(e.ints, [3, 4, 5]);
            assert!(e.objects.is_empty() && e.strings.is_empty());
        }

        /// GetGameObject (0x0066298E) found: SetCreatorFromObjectId (0x006629A6) stores the caller's id, an area's and the
        /// module's too.
        #[test]
        fn effectdamage_0x00662870_the_creator_is_a_found_caller() {
            let (mut w, area) = world();
            let hero = w.hero();
            let module = w.module();
            let other = w.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
            for caller in [hero, other, area, module] {
                assert_eq!(made(&mut w, caller).creator, caller);
            }
        }

        /// SetCreatorFromObjectId (0x0079F43E): an area of effect stands for its own creator (+0x4AC).
        #[test]
        fn effectdamage_0x00662870_an_area_of_effect_gives_its_own_creator() {
            let (mut w, area) = world();
            let owner = w.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
            let aoe = w.add(ObjectType::AreaOfEffect, "", "", area, Vec3::ZERO);
            w.get_mut(aoe).unwrap().aoe = Some(crate::game::combat::aoe::AoeData {
                creator: owner,
                ..crate::game::combat::aoe::AoeData::default()
            });
            assert_eq!(made(&mut w, aoe).creator, owner);
        }

        /// `JNZ` at 0x00662999: no object, so the constructor's -1.
        #[test]
        fn effectdamage_0x00662870_no_object_leaves_the_creator_invalid() {
            let (mut w, _) = world();
            for caller in [9999, OBJECT_INVALID] {
                assert_eq!(made(&mut w, caller).creator, OBJECT_INVALID);
            }
        }

        /// 0x006628BA: any of the four pops of the wrong type fails the command, no effect pushed.
        #[test]
        fn effectdamage_0x00662870_a_failed_pop_fails_the_command() {
            for args in [
                [I(1), I(3), I(4), I(5)],
                [F(1.0), F(3.0), I(4), I(5)],
                [F(1.0), I(3), O(4), I(5)],
                [F(1.0), I(3), I(4), F(5.0)],
            ] {
                let (mut w, _) = world();
                let hero = w.hero();
                let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
                ops.push(Op::Action {
                    command: EFFECT_DAMAGE,
                    args: 4,
                });
                ops.push(Op::Retn);
                let script = Arc::new(Script::assemble("test", ops));
                let mut machine = Machine::default();
                machine.caller = hero;
                assert!(machine.run(&script, &mut Functions::new(&mut w)).is_err());
                assert!(!machine.stack().iter().any(|v| matches!(v, Value::Engine(_))));
            }
        }
    }

    /// `ScriptCommand::EFFECTIMPACT` (0x00662A00): EffectImpact (fDamage, oWeapon, nImpactVfx, nAbility, nDamageType).
    mod effect_impact {
        use super::super::super::{EffectData, TYPE_IMPACT};
        use crate::math::Vec3;
        use crate::scripting::commands::names::EFFECT_IMPACT;
        use crate::scripting::value::OBJECT_INVALID;
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
        use crate::test_support::{call, world};
        use crate::world::World;
        use crate::world::state::engine_structures::EngineData;
        use crate::world::state::object::ObjectType;

        fn made_with(w: &mut World, caller: u32, weapon: u32) -> EffectData {
            let stack = call(w, caller, EFFECT_IMPACT, &[F(7.5), O(weapon), I(8), I(9), I(2)]);
            assert_eq!(stack.len(), 1);
            let Value::Engine(e) = &stack[0] else {
                panic!("{stack:?}")
            };
            let Some(EngineData::Effect(e)) = w.engine(e.id) else {
                panic!("no effect")
            };
            e.clone()
        }

        fn made(w: &mut World, caller: u32) -> EffectData {
            made_with(w, caller, OBJECT_INVALID)
        }

        /// CGameEffect(0x400) at 0x00662AC5: an impact effect, a new id each call.
        #[test]
        fn effectimpact_0x00662a00_pushes_a_new_impact_effect() {
            let (mut w, _) = world();
            let hero = w.hero();
            let a = made(&mut w, hero);
            let b = made(&mut w, hero);
            assert_eq!((a.kind, b.kind), (TYPE_IMPACT, TYPE_IMPACT));
            assert_ne!(a.id, 0);
            assert_ne!(a.id, b.id);
        }

        /// SetFloat(0) at 0x00662AE4: the damage in float 0 alone.
        #[test]
        fn effectimpact_0x00662a00_keeps_the_damage_in_float_0() {
            let (mut w, _) = world();
            let hero = w.hero();
            assert_eq!(made(&mut w, hero).floats, [7.5]);
        }

        /// SetObject(0) at 0x00662AF2: the weapon in object 0 as given, an object that exists or not.
        #[test]
        fn effectimpact_0x00662a00_keeps_the_weapon_unchecked_in_object_0() {
            let (mut w, area) = world();
            let hero = w.hero();
            let weapon = w.add(ObjectType::Item, "w", "w", area, Vec3::ZERO);
            assert_eq!(made_with(&mut w, hero, weapon).objects, [weapon]);
            assert_eq!(made_with(&mut w, hero, 9999).objects, [9999]);
            assert_eq!(made_with(&mut w, hero, OBJECT_INVALID).objects, [OBJECT_INVALID]);
        }

        /// SetInteger(0), (1), (2) at 0x00662B00, 0x00662B0E, 0x00662B1C: the ints in the order popped.
        #[test]
        fn effectimpact_0x00662a00_keeps_the_ints_in_pop_order() {
            let (mut w, _) = world();
            let hero = w.hero();
            let e = made(&mut w, hero);
            assert_eq!(e.ints, [8, 9, 2]);
            assert!(e.strings.is_empty());
        }

        /// GetGameObject (0x00662B35) found: SetCreatorFromObjectId (0x00662B4E) stores the caller's id.
        #[test]
        fn effectimpact_0x00662a00_the_creator_is_a_found_caller() {
            let (mut w, area) = world();
            let hero = w.hero();
            let other = w.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
            for caller in [hero, other, area] {
                assert_eq!(made(&mut w, caller).creator, caller);
            }
        }

        /// SetCreatorFromObjectId (0x0079F43E): an area of effect calling stands for its own creator (+0x4AC).
        #[test]
        fn effectimpact_0x00662a00_an_area_of_effect_gives_its_own_creator() {
            let (mut w, area) = world();
            let owner = w.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
            let aoe = w.add(ObjectType::AreaOfEffect, "", "", area, Vec3::ZERO);
            w.get_mut(aoe).unwrap().aoe = Some(crate::game::combat::aoe::AoeData {
                creator: owner,
                ..crate::game::combat::aoe::AoeData::default()
            });
            assert_eq!(made(&mut w, aoe).creator, owner);
        }

        /// `JNZ` at 0x00662B40: no object, so the constructor's -1.
        #[test]
        fn effectimpact_0x00662a00_no_object_leaves_the_creator_invalid() {
            let (mut w, _) = world();
            for caller in [9999, OBJECT_INVALID] {
                assert_eq!(made(&mut w, caller).creator, OBJECT_INVALID);
            }
        }
    }

    /// `ScriptCommand::EffectModifyProperty` (0x00662BB0): EffectModifyProperty and EffectModifyPropertyHostile
    /// (nProperty, fChange, nProperty2, fChange2, nProperty3, fChange3).
    mod effect_modify_property {
        use super::super::super::{EffectData, TYPE_DECREASE_PROPERTY, TYPE_MODIFY_PROPERTY};
        use crate::math::Vec3;
        use crate::scripting::commands::names::{EFFECT_MODIFY_PROPERTY, EFFECT_MODIFY_PROPERTY_HOSTILE};
        use crate::scripting::value::OBJECT_INVALID;
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Float as F, Int as I};
        use crate::test_support::{call, world};
        use crate::world::World;
        use crate::world::state::engine_structures::EngineData;
        use crate::world::state::object::ObjectType;

        fn made_with(w: &mut World, caller: u32, command: u16, properties: [i32; 3]) -> EffectData {
            let [a, b, c] = properties;
            let stack = call(w, caller, command, &[I(a), F(1.5), I(b), F(2.5), I(c), F(3.5)]);
            assert_eq!(stack.len(), 1);
            let Value::Engine(e) = &stack[0] else {
                panic!("{stack:?}")
            };
            let Some(EngineData::Effect(e)) = w.engine(e.id) else {
                panic!("no effect")
            };
            e.clone()
        }

        fn made(w: &mut World, caller: u32) -> EffectData {
            made_with(w, caller, EFFECT_MODIFY_PROPERTY, [5, 6, 7])
        }

        /// CGameEffect(0x3F4) at 0x00662CAD: EffectModifyProperty's effect is a modify-property one, a new id each call.
        #[test]
        fn effectmodifyproperty_0x00662bb0_makes_a_modify_property_effect() {
            let (mut w, _) = world();
            let hero = w.hero();
            let a = made(&mut w, hero);
            let b = made(&mut w, hero);
            assert_eq!((a.kind, b.kind), (TYPE_MODIFY_PROPERTY, TYPE_MODIFY_PROPERTY));
            assert_ne!(a.id, 0);
            assert_ne!(a.id, b.id);
        }

        /// `CMP [ESP+0x38],0x34F` at 0x00662C72, CGameEffect(0x422) at 0x00662C93: the hostile command's is a
        /// decrease-property effect, with the same pairs.
        #[test]
        fn effectmodifyproperty_0x00662bb0_the_hostile_command_makes_a_decrease_property_effect() {
            let (mut w, _) = world();
            let hero = w.hero();
            let e = made_with(&mut w, hero, EFFECT_MODIFY_PROPERTY_HOSTILE, [5, 6, 7]);
            assert_eq!(e.kind, TYPE_DECREASE_PROPERTY);
            assert_eq!(
                (e.ints.as_slice(), e.floats.as_slice()),
                (&[5, 6, 7][..], &[1.5, 2.5, 3.5][..])
            );
        }

        /// SetInteger(0) at 0x00662CC9 and SetFloat(0) at 0x00662CDA: the first pair whatever its property, 0 or below too.
        #[test]
        fn effectmodifyproperty_0x00662bb0_always_takes_the_first_pair() {
            let (mut w, _) = world();
            let hero = w.hero();
            for first in [5, 0, -3] {
                let e = made_with(&mut w, hero, EFFECT_MODIFY_PROPERTY, [first, 0, 0]);
                assert_eq!((e.ints.as_slice(), e.floats.as_slice()), (&[first][..], &[1.5][..]));
            }
        }

        /// `JLE` at 0x00662CE5: a second property of 0 or below jumps to 0x00662D25, past the second pair's and the third
        /// pair's SetInteger and SetFloat, so the effect keeps the first pair alone.
        #[test]
        fn effectmodifyproperty_0x00662bb0_takes_the_second_pair_only_above_0() {
            let (mut w, _) = world();
            let hero = w.hero();
            let e = made_with(&mut w, hero, EFFECT_MODIFY_PROPERTY, [5, 6, 0]);
            assert_eq!((e.ints.as_slice(), e.floats.as_slice()), (&[5, 6][..], &[1.5, 2.5][..]));
            for second in [0, -1] {
                let e = made_with(&mut w, hero, EFFECT_MODIFY_PROPERTY, [5, second, 0]);
                assert_eq!((e.ints.as_slice(), e.floats.as_slice()), (&[5][..], &[1.5][..]));
            }
        }

        /// `JLE` at 0x00662D08, reached only past 0x00662CE5: the third pair when its property is above 0 and the second
        /// was taken; a positive third after a second of 0 is dropped.
        #[test]
        fn effectmodifyproperty_0x00662bb0_takes_the_third_pair_only_after_the_second() {
            let (mut w, _) = world();
            let hero = w.hero();
            let e = made_with(&mut w, hero, EFFECT_MODIFY_PROPERTY, [5, 6, 7]);
            assert_eq!(
                (e.ints.as_slice(), e.floats.as_slice()),
                (&[5, 6, 7][..], &[1.5, 2.5, 3.5][..])
            );
            let e = made_with(&mut w, hero, EFFECT_MODIFY_PROPERTY, [5, 6, -7]);
            assert_eq!((e.ints.as_slice(), e.floats.as_slice()), (&[5, 6][..], &[1.5, 2.5][..]));
            let e = made_with(&mut w, hero, EFFECT_MODIFY_PROPERTY, [5, 0, 7]);
            assert_eq!((e.ints.as_slice(), e.floats.as_slice()), (&[5][..], &[1.5][..]));
        }

        /// GetGameObject (0x00662D3A) found: SetCreatorFromObjectId (0x00662D53) stores the caller's id.
        #[test]
        fn effectmodifyproperty_0x00662bb0_the_creator_is_a_found_caller() {
            let (mut w, area) = world();
            let hero = w.hero();
            let other = w.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
            for caller in [hero, other, area] {
                assert_eq!(made(&mut w, caller).creator, caller);
                let hostile = made_with(&mut w, caller, EFFECT_MODIFY_PROPERTY_HOSTILE, [5, 6, 7]);
                assert_eq!(hostile.creator, caller);
            }
        }

        /// SetCreatorFromObjectId (0x0079F43E): an area of effect calling stands for its own creator (+0x4AC).
        #[test]
        fn effectmodifyproperty_0x00662bb0_an_area_of_effect_gives_its_own_creator() {
            let (mut w, area) = world();
            let owner = w.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
            let aoe = w.add(ObjectType::AreaOfEffect, "", "", area, Vec3::ZERO);
            w.get_mut(aoe).unwrap().aoe = Some(crate::game::combat::aoe::AoeData {
                creator: owner,
                ..crate::game::combat::aoe::AoeData::default()
            });
            assert_eq!(made(&mut w, aoe).creator, owner);
        }

        /// `JNZ` at 0x00662D45: no object, so the constructor's -1.
        #[test]
        fn effectmodifyproperty_0x00662bb0_no_object_leaves_the_creator_invalid() {
            let (mut w, _) = world();
            for caller in [9999, OBJECT_INVALID] {
                assert_eq!(made(&mut w, caller).creator, OBJECT_INVALID);
            }
        }
    }

    /// `ScriptCommand::ApplyOrRemoveEffectModifyProperty` (0x0066B3C0): ApplyEffectModifyProperty and
    /// RemoveEffectModifyProperty (eEffect), on OBJECT_SELF.
    mod apply_or_remove_effect_modify_property {
        use super::super::super::apply::ALL_ATTRIBUTES;
        use super::super::super::{EFFECT, EffectData, TYPE_DAMAGE, TYPE_DECREASE_PROPERTY, TYPE_MODIFY_PROPERTY};
        use super::super::null_effect;
        use crate::game::combat::HEALTH;
        use crate::math::Vec3;
        use crate::scripting::commands::names::{APPLY_EFFECT_MODIFY_PROPERTY, REMOVE_EFFECT_MODIFY_PROPERTY};
        use crate::scripting::value::Engine;
        use crate::scripting::value::Value;
        use crate::test_support::call;
        use crate::world::World;
        use crate::world::properties::{BASE, CURRENT, Kind, MODIFIER, Row, Rows, property};
        use crate::world::state::engine_structures::EngineData;
        use crate::world::state::object::ObjectType;
        use std::sync::Arc;

        /// A creature in an area with the hero.
        fn creature(w: &mut World) -> u32 {
            let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
            let hero = w.hero();
            w.get_mut(hero).unwrap().area = area;
            let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            w.get_mut(c).unwrap().state.insert("group", 0);
            c
        }

        fn effect(w: &mut World, kind: i32, ints: &[i32], floats: &[f32]) -> Value {
            let e = EffectData {
                kind,
                ints: ints.to_vec(),
                floats: floats.to_vec(),
                ..EffectData::default()
            };
            Value::Engine(Engine {
                kind: EFFECT,
                id: w.keep(EngineData::Effect(e)),
            })
        }

        fn modifier(w: &World, o: u32, p: i32) -> f32 {
            property(w, o, p, MODIFIER)
        }

        /// AddModifier (0x0066B55E): float 0 added to int 0's modifier on OBJECT_SELF.
        #[test]
        fn applyorremoveeffectmodifyproperty_0x0066b3c0_applies_the_first_pair_to_self() {
            let mut w = World::default();
            let c = creature(&mut w);
            let e = effect(&mut w, TYPE_MODIFY_PROPERTY, &[5], &[2.0]);
            call(&mut w, c, APPLY_EFFECT_MODIFY_PROPERTY, &[e]);
            assert_eq!(modifier(&w, c, 5), 2.0);
        }

        /// `CMP [ESP+0x28],0x357` at 0x0066B4BE, FCHS at 0x0066B4CC..0x0066B4E0: the remove adds each change negated, so
        /// it takes back what the apply added, all three pairs.
        #[test]
        fn applyorremoveeffectmodifyproperty_0x0066b3c0_remove_adds_the_changes_negated() {
            let mut w = World::default();
            let c = creature(&mut w);
            let e = effect(&mut w, TYPE_MODIFY_PROPERTY, &[5, 6, 9], &[2.0, 3.0, 4.0]);
            call(&mut w, c, REMOVE_EFFECT_MODIFY_PROPERTY, std::slice::from_ref(&e));
            assert_eq!(
                [modifier(&w, c, 5), modifier(&w, c, 6), modifier(&w, c, 9)],
                [-2.0, -3.0, -4.0]
            );
            call(&mut w, c, APPLY_EFFECT_MODIFY_PROPERTY, &[e]);
            assert_eq!(
                [modifier(&w, c, 5), modifier(&w, c, 6), modifier(&w, c, 9)],
                [0.0, 0.0, 0.0]
            );
        }

        /// 0x0066B3EE and 0x0066B3F7..0x0066B403: a null effect, or one of any type but 0x3F4 or 0x422, changes nothing.
        #[test]
        fn applyorremoveeffectmodifyproperty_0x0066b3c0_ignores_other_effects_and_the_null() {
            let mut w = World::default();
            let c = creature(&mut w);
            for kind in [TYPE_DAMAGE, 0, 1013] {
                let e = effect(&mut w, kind, &[5], &[2.0]);
                assert!(call(&mut w, c, APPLY_EFFECT_MODIFY_PROPERTY, &[e]).is_empty());
            }
            call(&mut w, c, APPLY_EFFECT_MODIFY_PROPERTY, &[null_effect()]);
            call(&mut w, c, REMOVE_EFFECT_MODIFY_PROPERTY, &[null_effect()]);
            assert_eq!(modifier(&w, c, 5), 0.0);
        }

        /// `CMP EAX,0x422` at 0x0066B3FE: a decrease-property effect is applied as stored, its change not negated.
        #[test]
        fn applyorremoveeffectmodifyproperty_0x0066b3c0_takes_a_decrease_property_effect() {
            let mut w = World::default();
            let c = creature(&mut w);
            let e = effect(&mut w, TYPE_DECREASE_PROPERTY, &[5], &[-3.0]);
            call(&mut w, c, APPLY_EFFECT_MODIFY_PROPERTY, &[e]);
            assert_eq!(modifier(&w, c, 5), -3.0);
        }

        /// The creature cast (slot 0x10 at 0x0066B448) and its stats (+0x7C4 at 0x0066B452): a placeable, an area or no
        /// object as OBJECT_SELF changes nothing, and the creature it would be meant for is not touched either.
        #[test]
        fn applyorremoveeffectmodifyproperty_0x0066b3c0_only_a_creature_self_is_changed() {
            let mut w = World::default();
            let c = creature(&mut w);
            let area = w.get(c).unwrap().area;
            let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
            for caller in [p, area, 9999] {
                let e = effect(&mut w, TYPE_MODIFY_PROPERTY, &[5], &[2.0]);
                call(&mut w, caller, APPLY_EFFECT_MODIFY_PROPERTY, &[e]);
            }
            assert_eq!((modifier(&w, p, 5), modifier(&w, c, 5)), (0.0, 0.0));
        }

        /// `TEST EBX,EBX` at 0x0066B563 and `TEST EBP,EBP` at 0x0066B5E8: the second pair while int 1 is not 0 (a negative
        /// one passes the test); the third only after the second, while int 2 is not 0.
        #[test]
        fn applyorremoveeffectmodifyproperty_0x0066b3c0_later_pairs_while_their_property_is_not_0() {
            let mut w = World::default();
            let c = creature(&mut w);
            let e = effect(&mut w, TYPE_MODIFY_PROPERTY, &[5, 0, 9], &[1.0, 2.0, 4.0]);
            call(&mut w, c, APPLY_EFFECT_MODIFY_PROPERTY, &[e]);
            assert_eq!((modifier(&w, c, 5), modifier(&w, c, 9)), (1.0, 0.0));
            let e = effect(&mut w, TYPE_MODIFY_PROPERTY, &[5, 6, 0], &[1.0, 2.0, 4.0]);
            call(&mut w, c, APPLY_EFFECT_MODIFY_PROPERTY, &[e]);
            assert_eq!((modifier(&w, c, 5), modifier(&w, c, 6)), (2.0, 2.0));
            let e = effect(&mut w, TYPE_MODIFY_PROPERTY, &[5, -6, 9], &[1.0, 2.0, 4.0]);
            call(&mut w, c, APPLY_EFFECT_MODIFY_PROPERTY, &[e]);
            // A negative second property is not 0: its call is made and the third pair follows.
            assert_eq!((modifier(&w, c, 5), modifier(&w, c, 9)), (3.0, 4.0));
        }

        /// 0x0066B4FA..0x0066B55B: -1000 adds the change to properties 1 to 6 alone, in any of the three slots.
        #[test]
        fn applyorremoveeffectmodifyproperty_0x0066b3c0_all_attributes_is_properties_1_to_6() {
            let mut w = World::default();
            let c = creature(&mut w);
            let e = effect(
                &mut w,
                TYPE_MODIFY_PROPERTY,
                &[ALL_ATTRIBUTES, 9, ALL_ATTRIBUTES],
                &[1.0, 4.0, 2.0],
            );
            call(&mut w, c, APPLY_EFFECT_MODIFY_PROPERTY, &[e]);
            let got: Vec<f32> = (0..=7).map(|p| modifier(&w, c, p)).collect();
            assert_eq!(got, [0.0, 3.0, 3.0, 3.0, 3.0, 3.0, 3.0, 0.0]);
            assert_eq!(modifier(&w, c, 9), 4.0);
            assert_eq!(modifier(&w, c, ALL_ATTRIBUTES), 0.0);
        }

        /// No validity test and no record of an earlier apply: the same effect twice adds twice, an invalid one too.
        #[test]
        fn applyorremoveeffectmodifyproperty_0x0066b3c0_twice_applied_is_twice_added() {
            let mut w = World::default();
            let c = creature(&mut w);
            let e = effect(&mut w, TYPE_MODIFY_PROPERTY, &[5], &[2.0]);
            call(&mut w, c, APPLY_EFFECT_MODIFY_PROPERTY, std::slice::from_ref(&e));
            call(&mut w, c, APPLY_EFFECT_MODIFY_PROPERTY, &[e]);
            assert_eq!(modifier(&w, c, 5), 4.0);
            let invalid = EffectData {
                kind: TYPE_MODIFY_PROPERTY,
                invalid: true,
                ints: vec![6],
                floats: vec![1.0],
                ..EffectData::default()
            };
            let v = Value::Engine(Engine {
                kind: EFFECT,
                id: w.keep(EngineData::Effect(invalid)),
            });
            call(&mut w, c, APPLY_EFFECT_MODIFY_PROPERTY, &[v]);
            assert_eq!(modifier(&w, c, 6), 1.0);
        }

        /// `PUSH 0x1` at 0x0066B4F0: AddModifier's flag 1 reaches OnHealthChanged (0x006BC4B0), so a health modifier that
        /// takes a creature that is not immortal from above 0 to 0 kills it with its death effect.
        #[test]
        fn applyorremoveeffectmodifyproperty_0x0066b3c0_a_killing_health_modifier_applies_the_death_effect() {
            let row = |kind| Row {
                kind,
                min: 0.0,
                max: 999.0,
                link: 0,
                regen: 0,
                regen_combat: 0,
            };
            let mut rows = Rows::new();
            rows.insert(HEALTH, row(Kind::Depletable));
            let mut w = World::default();
            w.property_rows = Some(Arc::new(rows));
            let c = creature(&mut w);
            {
                let props = &mut w.get_mut(c).unwrap().properties;
                props.insert((HEALTH, BASE), 50.0);
                props.insert((HEALTH, CURRENT), 50.0);
            }
            let e = effect(&mut w, TYPE_MODIFY_PROPERTY, &[HEALTH], &[-50.0]);
            call(&mut w, c, APPLY_EFFECT_MODIFY_PROPERTY, &[e]);
            assert!(w.creature_dead(c));
            let deaths = w
                .get(c)
                .unwrap()
                .effects
                .iter()
                .filter(|e| e.duration_type == crate::game::effects::DURATION_DEATH)
                .count();
            assert_eq!(deaths, 1);
        }

        /// No test of int 0 before its call (0x0066B55E): a first property of 0 does not stop the second pair, which is
        /// tested on int 1 alone (0x0066B563).
        #[test]
        fn applyorremoveeffectmodifyproperty_0x0066b3c0_a_first_property_of_0_does_not_stop_the_second() {
            let mut w = World::default();
            let c = creature(&mut w);
            let e = effect(&mut w, TYPE_MODIFY_PROPERTY, &[0, 5, 6], &[1.0, 2.0, 3.0]);
            call(&mut w, c, APPLY_EFFECT_MODIFY_PROPERTY, &[e]);
            assert_eq!((modifier(&w, c, 5), modifier(&w, c, 6)), (2.0, 3.0));
        }
    }

    /// `ScriptCommand::APPLYEFFECTONPARTY` (0x00672200): Engine_ApplyEffectOnParty (nDurationType, eEffect, fDuration,
    /// oCreator, nAbilityId, bExcludeCreator).
    mod apply_effect_on_party {
        use super::super::super::{DURATION_TEMPORARY, EFFECT, EffectData};
        use super::super::null_effect;
        use crate::game::party::membership::ACTIVE;
        use crate::game::party::membership::AVAILABLE;
        use crate::math::Vec3;
        use crate::scripting::commands::names::{ENGINE_APPLY_EFFECT_ON_PARTY, SET_FOLLOWER_STATE};
        use crate::scripting::value::Engine;
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
        use crate::test_support::call;
        use crate::world::World;
        use crate::world::state::engine_structures::EngineData;
        use crate::world::state::object::ObjectType;

        /// Fixture: an effect type with no engine handler of its own.
        const KIND: i32 = 1000;

        fn handle(w: &mut World) -> Value {
            let e = EffectData {
                kind: KIND,
                id: 77,
                ..EffectData::default()
            };
            Value::Engine(Engine {
                kind: EFFECT,
                id: w.keep(EngineData::Effect(e)),
            })
        }

        /// A world with the hero, one more active member and one in the pool alone.
        fn party() -> (World, u32, u32, u32) {
            let mut w = World::default();
            let hero = w.hero();
            let a = w.add(ObjectType::Creature, "a", "a", w.module(), Vec3::ZERO);
            let pooled = w.add(ObjectType::Creature, "p", "p", w.module(), Vec3::ZERO);
            call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(ACTIVE)]);
            call(&mut w, hero, SET_FOLLOWER_STATE, &[O(pooled), I(AVAILABLE)]);
            (w, hero, a, pooled)
        }

        fn held(w: &World, o: u32) -> Vec<EffectData> {
            w.get(o)
                .unwrap()
                .effects
                .iter()
                .filter(|e| e.kind == KIND)
                .cloned()
                .collect()
        }

        fn apply(w: &mut World, caller: u32, effect: Value, creator: u32, exclude: i32) {
            call(
                w,
                caller,
                ENGINE_APPLY_EFFECT_ON_PARTY,
                &[I(DURATION_TEMPORARY), effect, F(9.0), O(creator), I(7), I(exclude)],
            );
        }

        /// Prepare (0x00672312) then AddEffect (0x006723C5): each active member holds a copy of the duration type,
        /// duration, creator and ability given.
        #[test]
        fn applyeffectonparty_0x00672200_each_member_gets_a_prepared_copy() {
            let (mut w, hero, a, _) = party();
            let other = w.add(ObjectType::Creature, "o", "o", w.module(), Vec3::ZERO);
            let e = handle(&mut w);
            apply(&mut w, hero, e, other, 0);
            for m in [hero, a] {
                let on = held(&w, m);
                assert_eq!(on.len(), 1);
                assert_eq!(
                    (on[0].duration_type, on[0].duration, on[0].creator, on[0].ability),
                    (DURATION_TEMPORARY, 9.0, other, 7)
                );
            }
        }

        /// CGameEffect_copy (0x00A65130): one effect prepared and copied, so every member's copy keeps its id.
        #[test]
        fn applyeffectonparty_0x00672200_every_copy_has_the_same_id() {
            let (mut w, hero, a, _) = party();
            let e = handle(&mut w);
            apply(&mut w, hero, e, hero, 0);
            assert_eq!((held(&w, hero)[0].id, held(&w, a)[0].id), (77, 77));
        }

        /// 0x0067238C..0x00672394: with the exclude flag the member that is the creator gets nothing; without it, a copy.
        #[test]
        fn applyeffectonparty_0x00672200_the_creator_is_left_out_only_when_asked() {
            let (mut w, hero, a, _) = party();
            let e = handle(&mut w);
            apply(&mut w, hero, e.clone(), hero, 1);
            assert_eq!((held(&w, hero).len(), held(&w, a).len()), (0, 1));
            apply(&mut w, hero, e, hero, 0);
            assert_eq!((held(&w, hero).len(), held(&w, a).len()), (1, 2));
        }

        /// 0x0067238C compares the creator as popped: an area of effect given as creator, whose own creator is the hero,
        /// does not leave the hero out, though the hero's copy names the hero as its creator (Prepare).
        #[test]
        fn applyeffectonparty_0x00672200_the_left_out_creator_is_compared_as_given() {
            let (mut w, hero, a, _) = party();
            let aoe = w.add(ObjectType::AreaOfEffect, "", "", w.module(), Vec3::ZERO);
            w.get_mut(aoe).unwrap().aoe = Some(crate::game::combat::aoe::AoeData {
                creator: hero,
                ..crate::game::combat::aoe::AoeData::default()
            });
            let e = handle(&mut w);
            apply(&mut w, hero, e, aoe, 1);
            let on = held(&w, hero);
            assert_eq!((on.len(), on[0].creator, held(&w, a).len()), (1, hero, 1));
        }

        /// The active list (+0x234) alone: a pool member outside the active party and a creature in no party get nothing.
        #[test]
        fn applyeffectonparty_0x00672200_only_the_active_party_is_walked() {
            let (mut w, hero, _, pooled) = party();
            let stranger = w.add(ObjectType::Creature, "s", "s", w.module(), Vec3::ZERO);
            let e = handle(&mut w);
            apply(&mut w, stranger, e, stranger, 0);
            assert!(held(&w, pooled).is_empty() && held(&w, stranger).is_empty());
            assert_eq!(held(&w, hero).len(), 1);
        }

        /// `JZ` at 0x006722D4: a null effect is neither prepared nor applied; no member holds anything new.
        #[test]
        fn applyeffectonparty_0x00672200_a_null_effect_applies_nothing() {
            let (mut w, hero, a, _) = party();
            let before = (w.get(hero).unwrap().effects.len(), w.get(a).unwrap().effects.len());
            apply(&mut w, hero, null_effect(), hero, 0);
            assert_eq!(
                (w.get(hero).unwrap().effects.len(), w.get(a).unwrap().effects.len()),
                before
            );
        }

        /// GetObjectById (0x0067236E) is the only test on a member: one in another area than the caller's and the
        /// creator's gets its copy.
        #[test]
        fn applyeffectonparty_0x00672200_a_member_elsewhere_still_gets_it() {
            let (mut w, hero, a, _) = party();
            let here = w.add(ObjectType::Area, "h", "h", w.module(), Vec3::ZERO);
            let elsewhere = w.add(ObjectType::Area, "x", "x", w.module(), Vec3::ZERO);
            w.get_mut(hero).unwrap().area = here;
            w.get_mut(a).unwrap().area = elsewhere;
            let e = handle(&mut w);
            apply(&mut w, hero, e, hero, 1);
            assert_eq!((held(&w, hero).len(), held(&w, a).len()), (0, 1));
        }
    }

    /// `ScriptCommand::EFFECTAREAOFEFFECT` (0x00662610): EffectAreaOfEffect (nId, rScript, nVfx).
    mod effect_area_of_effect {
        use super::super::super::{EffectData, TYPE_AOE};
        use crate::math::Vec3;
        use crate::scripting::commands::Functions;
        use crate::scripting::commands::names::EFFECT_AREA_OF_EFFECT;
        use crate::scripting::machine::{Machine, Op, Script};
        use crate::scripting::value::OBJECT_INVALID;
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
        use crate::test_support::{call, call_counted, world};
        use crate::world::World;
        use crate::world::state::engine_structures::EngineData;
        use crate::world::state::object::ObjectType;
        use std::sync::Arc;

        fn res(s: &str) -> Value {
            Value::Resource(Arc::from(s))
        }

        fn effect(w: &World, v: &Value) -> EffectData {
            let Value::Engine(e) = v else { panic!("{v:?}") };
            let Some(EngineData::Effect(e)) = w.engine(e.id) else {
                panic!("no effect")
            };
            e.clone()
        }

        /// The effect made by `caller` with the three arguments.
        fn made(w: &mut World, caller: u32, script: &str, vfx: i32) -> EffectData {
            let stack = call(w, caller, EFFECT_AREA_OF_EFFECT, &[I(7), res(script), I(vfx)]);
            assert_eq!(stack.len(), 1);
            effect(w, &stack[0])
        }

        /// CGameEffect(5) at 0x00662700: an area-of-effect effect, with a new id of its own each time.
        #[test]
        fn effectareaofeffect_0x00662610_pushes_a_new_type_5_effect() {
            let (mut w, _) = world();
            let hero = w.hero();
            let a = made(&mut w, hero, "s", 0);
            let b = made(&mut w, hero, "s", 0);
            assert_eq!((a.kind, b.kind), (TYPE_AOE, TYPE_AOE));
            assert_ne!(a.id, 0);
            assert_ne!(a.id, b.id);
        }

        /// SetInteger(0) at 0x00662795: the id in int 0, alone.
        #[test]
        fn effectareaofeffect_0x00662610_keeps_the_id_in_int_0() {
            let (mut w, _) = world();
            let hero = w.hero();
            assert_eq!(made(&mut w, hero, "s", 0).ints, [7]);
        }

        /// ToLowerAscii (0x0066271C) before ReplaceFirst (0x00662765): string 0 the lower-cased name, its ".ncs" cut.
        #[test]
        fn effectareaofeffect_0x00662610_lowercases_then_cuts_the_ncs() {
            let (mut w, _) = world();
            let hero = w.hero();
            assert_eq!(made(&mut w, hero, "My_Script.NCS", 0).strings, ["my_script"]);
        }

        /// ReplaceFirst replaces one occurrence only; a name without one is kept, lower-cased.
        #[test]
        fn effectareaofeffect_0x00662610_cuts_only_the_first_ncs() {
            let (mut w, _) = world();
            let hero = w.hero();
            assert_eq!(made(&mut w, hero, "a.ncs.ncs", 0).strings, ["a.ncs"]);
            assert_eq!(made(&mut w, hero, "Fire_AoE", 0).strings, ["fire_aoe"]);
        }

        /// 0x006627CA `JLE`: a visual effect above 0 goes to engine int 2 (SetInteger(2) on +0x54 at 0x006627D4); 0 or below
        /// writes nothing, and the script's ints are not touched.
        #[test]
        fn effectareaofeffect_0x00662610_sets_engine_int_2_for_a_positive_vfx() {
            let (mut w, _) = world();
            let hero = w.hero();
            let e = made(&mut w, hero, "s", 9);
            assert_eq!(e.engine.ints.get(2), Some(&9));
            assert_eq!(e.ints, [7]);
            for vfx in [0, -3] {
                assert!(made(&mut w, hero, "s", vfx).engine.ints.is_empty());
            }
        }

        /// 0x006626C4 `CMP argc,2 / JLE`: with two arguments the third is not popped, what lies below stays, and the
        /// visual effect is the 0 of 0x0066264C: no engine int.
        #[test]
        fn effectareaofeffect_0x00662610_with_two_arguments_pops_no_vfx() {
            let (mut w, _) = world();
            let hero = w.hero();
            let stack = call_counted(&mut w, hero, EFFECT_AREA_OF_EFFECT, &[I(7), res("s"), I(77)], 2);
            assert_eq!(stack.len(), 2);
            assert_eq!(stack[0], I(77));
            let e = effect(&w, &stack[1]);
            assert_eq!(e.ints, [7]);
            assert!(e.engine.ints.is_empty());
        }

        /// GetGameObjectById (0x005D5840 at 0x006627B2) then SetCreator (0x00A65250): the caller's own id, an area, the
        /// module and an area of effect too (not the area of effect's creator).
        #[test]
        fn effectareaofeffect_0x00662610_the_creator_is_the_caller_as_it_is() {
            let (mut w, area) = world();
            let hero = w.hero();
            let module = w.module();
            let other = w.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
            let aoe = w.add(ObjectType::AreaOfEffect, "", "", area, Vec3::ZERO);
            w.get_mut(aoe).unwrap().aoe = Some(crate::game::combat::aoe::AoeData {
                creator: other,
                ..crate::game::combat::aoe::AoeData::default()
            });
            for caller in [hero, area, module, aoe] {
                assert_eq!(made(&mut w, caller, "s", 0).creator, caller);
            }
        }

        /// No object found (`JZ` at 0x006627B9): the constructor's -1; the party is not in the object array.
        #[test]
        fn effectareaofeffect_0x00662610_no_object_leaves_the_creator_invalid() {
            let (mut w, _) = world();
            let party = w.party();
            for caller in [9999, OBJECT_INVALID, party] {
                assert_eq!(made(&mut w, caller, "s", 0).creator, OBJECT_INVALID);
            }
        }

        /// A pop of the wrong type (0x0066268C, 0x006626BA): the command fails and pushes nothing.
        #[test]
        fn effectareaofeffect_0x00662610_a_failed_pop_fails_the_command() {
            for args in [[F(1.0), res("s"), I(0)], [I(1), O(3), I(0)], [I(1), res("s"), F(2.0)]] {
                let (mut w, _) = world();
                let hero = w.hero();
                let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
                ops.push(Op::Action {
                    command: EFFECT_AREA_OF_EFFECT,
                    args: 3,
                });
                ops.push(Op::Retn);
                let script = Arc::new(Script::assemble("test", ops));
                let mut machine = Machine::default();
                machine.caller = hero;
                assert!(machine.run(&script, &mut Functions::new(&mut w)).is_err());
                assert!(!machine.stack().iter().any(|v| matches!(v, Value::Engine(_))));
            }
        }
    }

    /// `ScriptCommand::SIGNALDAMAGE` (0x00662310): SignalDamage (oDamager, oTarget).
    mod signal_damage {
        use crate::gui::FloatyRequest;
        use crate::math::Vec3;
        use crate::scripting::commands::names::SIGNAL_DAMAGE;
        use crate::scripting::value::OBJECT_INVALID;
        use crate::scripting::value::Value::Object as O;
        use crate::test_support::{call, world};
        use crate::world::state::object::ObjectType;

        /// 0x00662327 then 0x00662346: the damager, then the target; nothing pushed (0x006623CE), and the request names
        /// each as popped.
        #[test]
        fn signaldamage_0x00662310_pops_damager_then_target_and_pushes_nothing() {
            let (mut w, area) = world();
            let foe = w.add(ObjectType::Creature, "foe", "", area, Vec3::ZERO);
            let hero = w.hero();
            assert!(call(&mut w, hero, SIGNAL_DAMAGE, &[O(foe), O(hero)]).is_empty());
            assert_eq!(
                w.interface.floaties,
                [FloatyRequest::Damage {
                    damager: foe,
                    target: hero
                }]
            );
        }

        /// GetCreatureById (0x005D58C0) at 0x0066235B and 0x0066236D, `JZ` at 0x00662376 and 0x0066237A: unless both are
        /// creatures nothing is signalled, either way round.
        #[test]
        fn signaldamage_0x00662310_signals_nothing_unless_both_are_creatures() {
            let (mut w, area) = world();
            let hero = w.hero();
            let chest = w.add(ObjectType::Placeable, "chest", "", area, Vec3::ZERO);
            let module = w.module();
            for other in [chest, area, module, 9999, OBJECT_INVALID] {
                assert!(call(&mut w, hero, SIGNAL_DAMAGE, &[O(other), O(hero)]).is_empty());
                assert!(call(&mut w, hero, SIGNAL_DAMAGE, &[O(hero), O(other)]).is_empty());
            }
            assert!(w.interface.floaties.is_empty());
        }
    }

    /// `ScriptCommand::SETPROJECTILEIMPACTEVENT` (0x00661E50): SetProjectileImpactEvent.
    mod set_projectile_impact_event {
        use crate::math::Vec3;
        use crate::scripting::commands::Functions;
        use crate::scripting::commands::names::SET_PROJECTILE_IMPACT_EVENT;
        use crate::scripting::events::EventData;
        use crate::scripting::machine::{Machine, Op, Script};
        use crate::scripting::value::OBJECT_INVALID;
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, world};
        use crate::world::World;
        use crate::world::state::object::ObjectType;
        use std::sync::Arc;

        fn projectile(w: &mut World, area: u32) -> u32 {
            Functions::new(w).add_projectile(1, area, Vec3::ZERO, |_| {})
        }

        fn event(w: &mut World, e: EventData) -> Value {
            Functions::new(w).event_value(e)
        }

        fn sample(kind: i32) -> EventData {
            let mut e = EventData::new(kind);
            e.creator = 11;
            e.target = 12;
            e.ints = vec![1, 2];
            e.floats = vec![0.5];
            e.objects = vec![13];
            e.strings = vec!["s".into()];
            e
        }

        fn impact(w: &World, p: u32) -> Option<EventData> {
            w.get(p)
                .and_then(|o| o.projectile.as_ref())
                .and_then(|p| p.impact.clone())
        }

        /// 0x00661E87 then 0x00661EBD: the object, then the event; nothing pushed (0x00661F2B).
        #[test]
        fn setprojectileimpactevent_0x00661e50_pops_object_then_event_and_pushes_nothing() {
            let (mut w, area) = world();
            let p = projectile(&mut w, area);
            let e = event(&mut w, sample(1066));
            let hero = w.hero();
            assert!(call(&mut w, hero, SET_PROJECTILE_IMPACT_EVENT, &[O(p), e]).is_empty());
            assert_eq!(impact(&w, p).map(|e| e.kind), Some(1066));
        }

        /// CScriptEvent_copy (0x0069CB10) stored at +0x4F4 (0x00661F15): the event whole, its type, creator, target and
        /// arguments.
        #[test]
        fn setprojectileimpactevent_0x00661e50_keeps_a_copy_of_the_event_on_the_projectile() {
            let (mut w, area) = world();
            let p = projectile(&mut w, area);
            let e = event(&mut w, sample(1066));
            let hero = w.hero();
            call(&mut w, hero, SET_PROJECTILE_IMPACT_EVENT, &[O(p), e]);
            assert_eq!(impact(&w, p), Some(sample(1066)));
        }

        /// 0x00661F15 overwrites +0x4F4: a second call's event in the first's place.
        #[test]
        fn setprojectileimpactevent_0x00661e50_a_second_call_replaces_the_first() {
            let (mut w, area) = world();
            let p = projectile(&mut w, area);
            let hero = w.hero();
            let first = event(&mut w, sample(1066));
            call(&mut w, hero, SET_PROJECTILE_IMPACT_EVENT, &[O(p), first]);
            let second = event(&mut w, sample(1067));
            call(&mut w, hero, SET_PROJECTILE_IMPACT_EVENT, &[O(p), second]);
            assert_eq!(impact(&w, p), Some(sample(1067)));
        }

        /// GetProjectileById (0x005D5AF0) answers only type 9: for a creature, a placeable, the area, the module or no
        /// object nothing is stored (`JZ` at 0x00661EDA), and the command succeeds.
        #[test]
        fn setprojectileimpactevent_0x00661e50_stores_nothing_for_anything_not_a_projectile() {
            let (mut w, area) = world();
            let p = projectile(&mut w, area);
            let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let chest = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
            let module = w.module();
            let hero = w.hero();
            for not_projectile in [c, chest, area, module, 9999, OBJECT_INVALID] {
                let e = event(&mut w, sample(1066));
                assert!(call(&mut w, hero, SET_PROJECTILE_IMPACT_EVENT, &[O(not_projectile), e]).is_empty());
            }
            assert_eq!(impact(&w, p), None);
            assert!(w.ids().into_iter().all(|id| {
                w.get(id)
                    .and_then(|o| o.projectile.as_ref())
                    .is_none_or(|p| p.impact.is_none())
            }));
        }

        /// The copy (a new 0x50 block, 0x00661EE5-0x00661F04) is the projectile's own: the script's event changed after
        /// leaves it as it was.
        #[test]
        fn setprojectileimpactevent_0x00661e50_the_projectiles_copy_is_its_own() {
            let (mut w, area) = world();
            let p = projectile(&mut w, area);
            let hero = w.hero();
            let e = event(&mut w, sample(1066));
            call(&mut w, hero, SET_PROJECTILE_IMPACT_EVENT, &[O(p), e.clone()]);
            // SetEventType on the script's event leaves the projectile's copy as it was.
            let changed = call(
                &mut w,
                hero,
                crate::scripting::commands::names::SET_EVENT_TYPE,
                &[e, I(5)],
            );
            assert_eq!(changed.len(), 1);
            assert_eq!(impact(&w, p), Some(sample(1066)));
        }

        /// 0x00661E90: a first argument not an object fails its pop and the command.
        #[test]
        fn setprojectileimpactevent_0x00661e50_fails_when_the_first_argument_is_not_an_object() {
            let (mut w, area) = world();
            let p = projectile(&mut w, area);
            let e = event(&mut w, sample(1066));
            let mut ops: Vec<Op> = [e, I(i32::try_from(p).unwrap())].into_iter().map(Op::Const).collect();
            ops.push(Op::Action {
                command: SET_PROJECTILE_IMPACT_EVENT,
                args: 2,
            });
            ops.push(Op::Retn);
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = w.hero();
            assert!(machine.run(&script, &mut Functions::new(&mut w)).is_err());
            assert_eq!(impact(&w, p), None);
        }
    }

    /// `ScriptCommand::SetEffectEngineValue` (0x00660650): SetEffectEngineInteger, Vector, Float and Object.
    mod set_effect_engine_value {
        use super::super::{EFFECT, null_effect};
        use crate::game::effects::EffectData;
        use crate::math::Vec3;
        use crate::scripting::commands::Functions;
        use crate::scripting::commands::names::{
            SET_EFFECT_ENGINE_FLOAT, SET_EFFECT_ENGINE_INTEGER, SET_EFFECT_ENGINE_OBJECT, SET_EFFECT_ENGINE_VECTOR,
        };
        use crate::scripting::machine::{Machine, Op, Script};
        use crate::scripting::value::Engine;
        use crate::scripting::value::OBJECT_INVALID;
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Engine as E, Float as F, Int as I, Object as O};
        use crate::test_support::{call, call_counted};
        use crate::world::World;
        use crate::world::state::engine_structures::EngineData;
        use std::sync::Arc;

        fn handle(w: &mut World, e: EffectData) -> Value {
            let id = w.keep(EngineData::Effect(e));
            E(Engine { kind: EFFECT, id })
        }

        fn read(w: &World, v: &Value) -> EffectData {
            match v {
                E(Engine { kind: EFFECT, id }) => match w.engine(*id) {
                    Some(EngineData::Effect(e)) => e.clone(),
                    other => panic!("{other:?}"),
                },
                other => panic!("{other:?}"),
            }
        }

        /// The command run on `cells` (top first), or the error that stopped the script.
        fn run(w: &mut World, command: u16, cells: &[Value], args: u8) -> Result<Vec<Value>, ()> {
            let mut ops: Vec<Op> = cells.iter().rev().cloned().map(Op::Const).collect();
            ops.push(Op::Action { command, args });
            ops.push(Op::Retn);
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = w.module();
            machine
                .run(&script, &mut Functions::new(w))
                .map(|_| machine.stack().to_vec())
                .map_err(|_| ())
        }

        /// 0x0066066F, 0x00660683, 0x006606C7: the effect, then the index, then the value of the command's type; the
        /// effect pushed back, alone.
        #[test]
        fn seteffectenginevalue_0x00660650_pops_effect_index_then_value() {
            let mut w = World::default();
            let me = w.module();
            let e = handle(&mut w, EffectData::default());
            let out = call(&mut w, me, SET_EFFECT_ENGINE_INTEGER, &[e, I(1), I(42)]);
            assert_eq!(out.len(), 1);
            assert_eq!(read(&w, &out[0]).engine.ints, [0, 42]);
            let e = handle(&mut w, EffectData::default());
            let out = call_counted(
                &mut w,
                me,
                SET_EFFECT_ENGINE_VECTOR,
                &[e, I(0), F(3.0), F(2.0), F(1.0)],
                3,
            );
            assert_eq!(out.len(), 1);
            assert_eq!(read(&w, &out[0]).engine.vectors, [Vec3::new(1.0, 2.0, 3.0)]);
        }

        /// SetInteger at 0x00660776 on effect+0x54: the engine's int list, the script's left as it was.
        #[test]
        fn seteffectenginevalue_0x00660650_sets_the_engine_integer() {
            let mut w = World::default();
            let me = w.module();
            let e = handle(
                &mut w,
                EffectData {
                    ints: vec![5],
                    ..EffectData::default()
                },
            );
            let out = call(&mut w, me, SET_EFFECT_ENGINE_INTEGER, &[e, I(0), I(9)]);
            let d = read(&w, &out[0]);
            assert_eq!((d.engine.ints.as_slice(), d.ints.as_slice()), (&[9][..], &[5][..]));
        }

        /// SetFloat at 0x0066078A on effect+0x54: the engine's float list, the script's left as it was.
        #[test]
        fn seteffectenginevalue_0x00660650_sets_the_engine_float() {
            let mut w = World::default();
            let me = w.module();
            let e = handle(
                &mut w,
                EffectData {
                    floats: vec![5.0],
                    ..EffectData::default()
                },
            );
            let out = call(&mut w, me, SET_EFFECT_ENGINE_FLOAT, &[e, I(0), F(2.5)]);
            let d = read(&w, &out[0]);
            assert_eq!(
                (d.engine.floats.as_slice(), d.floats.as_slice()),
                (&[2.5][..], &[5.0][..])
            );
        }

        /// SetObject at 0x0066079B on effect+0x54: the engine's object list, the script's left as it was.
        #[test]
        fn seteffectenginevalue_0x00660650_sets_the_engine_object() {
            let mut w = World::default();
            let me = w.module();
            let e = handle(
                &mut w,
                EffectData {
                    objects: vec![7],
                    ..EffectData::default()
                },
            );
            let out = call(&mut w, me, SET_EFFECT_ENGINE_OBJECT, &[e, I(0), O(33)]);
            let d = read(&w, &out[0]);
            assert_eq!(
                (d.engine.objects.as_slice(), d.objects.as_slice()),
                (&[33][..], &[7][..])
            );
        }

        /// SetVector at 0x006607AC on effect+0x54: the engine's vector list, the script's left as it was.
        #[test]
        fn seteffectenginevalue_0x00660650_sets_the_engine_vector() {
            let mut w = World::default();
            let me = w.module();
            let e = handle(
                &mut w,
                EffectData {
                    vectors: vec![Vec3::new(9.0, 9.0, 9.0)],
                    ..EffectData::default()
                },
            );
            let out = call_counted(
                &mut w,
                me,
                SET_EFFECT_ENGINE_VECTOR,
                &[e, I(0), F(6.0), F(5.0), F(4.0)],
                3,
            );
            let d = read(&w, &out[0]);
            assert_eq!(d.engine.vectors, [Vec3::new(4.0, 5.0, 6.0)]);
            assert_eq!(d.vectors, [Vec3::new(9.0, 9.0, 9.0)]);
        }

        /// SetSize(index + 1) (0x00A5AA28): past the end the list grows, the slots between the zero, earlier entries kept.
        #[test]
        fn seteffectenginevalue_0x00660650_grows_the_list_to_the_index() {
            let mut w = World::default();
            let me = w.module();
            let e = handle(&mut w, EffectData::default());
            let e = call(&mut w, me, SET_EFFECT_ENGINE_INTEGER, &[e, I(0), I(4)]).remove(0);
            let e = call(&mut w, me, SET_EFFECT_ENGINE_INTEGER, &[e, I(3), I(8)]).remove(0);
            assert_eq!(read(&w, &e).engine.ints, [4, 0, 0, 8]);
            let e = call(&mut w, me, SET_EFFECT_ENGINE_OBJECT, &[e, I(2), O(5)]).remove(0);
            assert_eq!(read(&w, &e).engine.objects, [OBJECT_INVALID, OBJECT_INVALID, 5]);
            let e = call(&mut w, me, SET_EFFECT_ENGINE_FLOAT, &[e, I(1), F(1.5)]).remove(0);
            assert_eq!(read(&w, &e).engine.floats, [0.0, 1.5]);
        }

        /// `JZ` at 0x00660754: a null effect has its index and value popped, nothing written, and the null pushed back
        /// (0x006607BE).
        #[test]
        fn seteffectenginevalue_0x00660650_pushes_a_null_effect_back_unchanged() {
            let mut w = World::default();
            let me = w.module();
            for (command, value) in [
                (SET_EFFECT_ENGINE_INTEGER, I(1)),
                (SET_EFFECT_ENGINE_FLOAT, F(1.0)),
                (SET_EFFECT_ENGINE_OBJECT, O(1)),
            ] {
                assert_eq!(
                    call(&mut w, me, command, &[null_effect(), I(0), value]),
                    [null_effect()]
                );
            }
            let out = call_counted(
                &mut w,
                me,
                SET_EFFECT_ENGINE_VECTOR,
                &[null_effect(), I(0), F(1.0), F(2.0), F(3.0)],
                3,
            );
            assert_eq!(out, [null_effect()]);
        }

        /// 0x006606E2 and the like: a value not of the command's type fails its pop and the command, a null effect's
        /// too, for the pops come before the effect is tested (0x00660752).
        #[test]
        fn seteffectenginevalue_0x00660650_fails_on_a_value_of_another_type() {
            let mut w = World::default();
            for (command, wrong) in [
                (SET_EFFECT_ENGINE_INTEGER, F(1.0)),
                (SET_EFFECT_ENGINE_FLOAT, I(1)),
                (SET_EFFECT_ENGINE_OBJECT, I(1)),
            ] {
                let e = handle(&mut w, EffectData::default());
                assert!(run(&mut w, command, &[e, I(0), wrong.clone()], 3).is_err(), "{command}");
                assert!(
                    run(&mut w, command, &[null_effect(), I(0), wrong], 3).is_err(),
                    "{command} null"
                );
            }
            let e = handle(&mut w, EffectData::default());
            assert!(run(&mut w, SET_EFFECT_ENGINE_VECTOR, &[e, I(0), I(1), I(2), I(3)], 3).is_err());
        }
    }

    /// `CGameEffect::Prepare` (0x0065C760), as the `Engine_Apply*` commands run it.
    mod prepare {
        use super::super::{DURATION_INNATE, DURATION_PERMANENT, DURATION_TEMPORARY, EFFECT};
        use crate::game::combat::aoe::AoeData;
        use crate::game::commands::Location;
        use crate::game::effects::EffectData;
        use crate::math::Vec3;
        use crate::scripting::commands::Functions;
        use crate::scripting::commands::names::{
            ENGINE_APPLY_EFFECT_AT_LOCATION, ENGINE_APPLY_EFFECT_ON_OBJECT, ENGINE_APPLY_EFFECT_ON_PARTY,
        };
        use crate::scripting::value::Engine;
        use crate::scripting::value::OBJECT_INVALID;
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Engine as E, Float as F, Int as I, Object as O};
        use crate::test_support::{call, world};
        use crate::world::World;
        use crate::world::state::engine_structures::EngineData;
        use crate::world::state::object::ObjectType;

        /// Fixture: an effect type with no engine handler of its own.
        const KIND: i32 = 1000;

        fn handle(w: &mut World, e: EffectData) -> Value {
            let id = w.keep(EngineData::Effect(e));
            E(Engine { kind: EFFECT, id })
        }

        /// The effect `Engine_ApplyEffectAtLocation` puts on `area` from `e`, prepared with the rest.
        fn at_location(
            w: &mut World,
            area: u32,
            e: EffectData,
            duration_type: i32,
            duration: f32,
            creator: u32,
            ability: i32,
        ) -> EffectData {
            let effect = handle(w, e);
            let l = Functions::new(w).keep_location(Location {
                area,
                position: Vec3::ZERO,
                facing: 0.0,
                orientation: None,
            });
            let hero = w.hero();
            call(
                w,
                hero,
                ENGINE_APPLY_EFFECT_AT_LOCATION,
                &[I(duration_type), effect, l, F(duration), O(creator), I(ability)],
            );
            w.get(area).unwrap().effects.last().cloned().unwrap()
        }

        fn kind() -> EffectData {
            EffectData {
                kind: KIND,
                ..EffectData::default()
            }
        }

        /// An area of effect in `area` whose own creator is `creator`.
        fn aoe(w: &mut World, area: u32, creator: u32) -> u32 {
            let a = w.add(ObjectType::Placeable, "aoe", "aoe", area, Vec3::ZERO);
            w.get_mut(a).unwrap().aoe = Some(AoeData {
                creator,
                ..AoeData::default()
            });
            a
        }

        /// 0x0065C767-0x0065C77A: a duration type of 1, 2, 3, 4 or 6 is stored as given.
        #[test]
        fn prepare_0x0065c760_keeps_duration_types_one_to_four_and_six() {
            for t in [1, 2, 3, 4, 6] {
                let (mut w, area) = world();
                let e = at_location(&mut w, area, kind(), t, 1.0, area, 0);
                assert_eq!(e.duration_type, t);
            }
        }

        /// 0x0065C783: any other duration type (0 or below, 5, 7 or above) is made PERMANENT.
        #[test]
        fn prepare_0x0065c760_makes_any_other_duration_type_permanent() {
            for t in [-1, 0, DURATION_INNATE, 7, 100] {
                let (mut w, area) = world();
                let e = at_location(&mut w, area, kind(), t, 1.0, area, 0);
                assert_eq!(e.duration_type, DURATION_PERMANENT, "type {t}");
            }
        }

        /// 0x0065C78F-0x0065C7AA: a TEMPORARY effect's duration is its seconds times 1000.0 (0x00AEBC00) truncated toward
        /// zero to whole milliseconds; a negative one is kept.
        #[test]
        fn prepare_0x0065c760_stores_a_temporary_duration_in_whole_milliseconds() {
            for (given, stored) in [(1.5, 1.5), (1.0009, 1.0), (0.0004, 0.0), (-0.0025, -0.002)] {
                let (mut w, area) = world();
                let e = at_location(&mut w, area, kind(), DURATION_TEMPORARY, given, area, 0);
                assert_eq!(e.duration, stored, "{given} seconds");
            }
        }

        /// 0x0065C78D: for a type other than TEMPORARY the duration given is not stored; the effect's own stays.
        #[test]
        fn prepare_0x0065c760_leaves_the_duration_of_any_other_type() {
            for t in [1, 3, 4, 6, 9] {
                let (mut w, area) = world();
                let e = EffectData {
                    duration: 7.0,
                    ..kind()
                };
                let e = at_location(&mut w, area, e, t, 2.0, area, 0);
                assert_eq!(e.duration, 7.0, "type {t}");
            }
        }

        /// 0x0065C7B4: the creator goes through SetCreatorFromObjectId (0x0079F410): an area of effect stands for its own
        /// creator, anything else is stored as given.
        #[test]
        fn prepare_0x0065c760_puts_an_area_of_effects_creator_in_its_place() {
            let (mut w, area) = world();
            let caster = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let a = aoe(&mut w, area, caster);
            assert_eq!(at_location(&mut w, area, kind(), 3, 0.0, a, 0).creator, caster);
            assert_eq!(at_location(&mut w, area, kind(), 3, 0.0, caster, 0).creator, caster);
            assert_eq!(at_location(&mut w, area, kind(), 3, 0.0, area, 0).creator, area);
        }

        /// 0x0065C7C0: the ability is stored as given.
        #[test]
        fn prepare_0x0065c760_stores_the_ability_as_given() {
            let (mut w, area) = world();
            assert_eq!(at_location(&mut w, area, kind(), 3, 0.0, area, 77).ability, 77);
            assert_eq!(at_location(&mut w, area, kind(), 3, 0.0, area, -5).ability, -5);
        }

        /// `Engine_ApplyEffectOnParty` (0x00672200) passes its creator to Prepare as given (0x00672312), so an area of effect
        /// is replaced by its own creator there too; the creator it leaves out is still compared as given (0x0067238C).
        #[test]
        fn prepare_0x0065c760_on_the_party_puts_an_area_of_effects_creator_in_its_place() {
            let (mut w, area) = world();
            let hero = w.hero();
            let a = aoe(&mut w, area, hero);
            let effect = handle(&mut w, kind());
            call(
                &mut w,
                hero,
                ENGINE_APPLY_EFFECT_ON_PARTY,
                &[I(3), effect, F(0.0), O(a), I(0), I(1)],
            );
            let on = &w.get(hero).unwrap().effects;
            let e = on
                .iter()
                .find(|e| e.kind == KIND)
                .expect("the hero is not the creator given, so is not left out");
            assert_eq!(e.creator, hero);
        }

        /// `Engine_ApplyEffectOnObject` (0x0065CA20) leaves the creator to Prepare, whose SetCreatorFromObjectId (0x0079F410)
        /// reads +0x4AC once: an area of effect made by another area of effect stands for that one, not for its creator in
        /// turn; an id of no object (GetObjectById null, `JZ` at 0x0079F426) is stored as given.
        #[test]
        fn prepare_0x0065c760_on_an_object_replaces_an_area_of_effect_once_and_keeps_an_unknown_id() {
            let (mut w, area) = world();
            let hero = w.hero();
            let caster = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let inner = aoe(&mut w, area, caster);
            let outer = aoe(&mut w, area, inner);
            let unknown = 0x7654_3210;
            assert!(w.get(unknown).is_none());
            for (given, stored) in [(outer, inner), (unknown, unknown), (OBJECT_INVALID, OBJECT_INVALID)] {
                let effect = handle(&mut w, kind());
                call(
                    &mut w,
                    hero,
                    ENGINE_APPLY_EFFECT_ON_OBJECT,
                    &[I(3), effect, O(caster), F(0.0), O(given), I(0)],
                );
                let e = w.get(caster).unwrap().effects.last().cloned().unwrap();
                assert_eq!((e.kind, e.creator), (KIND, stored));
            }
        }
    }

    /// `ScriptCommand::APPLYEFFECTONOBJECT` (0x0065CA20): Engine_ApplyEffectOnObject.
    mod apply_effect_on_object {
        use super::super::{DURATION_TEMPORARY, EFFECT, TYPE_DEATH, null_effect};
        use crate::game::effects::EffectData;
        use crate::math::Vec3;
        use crate::scripting::commands::Functions;
        use crate::scripting::commands::names::ENGINE_APPLY_EFFECT_ON_OBJECT;
        use crate::scripting::machine::Machine;
        use crate::scripting::machine::Op;
        use crate::scripting::machine::Script;
        use crate::scripting::value::Engine;
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Engine as E, Float as F, Int as I, Object as O};
        use crate::test_support::{call, call_counted, creature, world};
        use crate::world::World;
        use crate::world::creature::immortal::is_immortal;
        use crate::world::creature::immortal::set_immortal;
        use crate::world::state::engine_structures::EngineData;
        use crate::world::state::object::ObjectType;
        use std::sync::Arc;

        /// Fixture: an effect type with no engine handler of its own.
        const KIND: i32 = 1000;

        fn handle(w: &mut World, kind: i32) -> Value {
            let id = w.keep(EngineData::Effect(EffectData {
                kind,
                ..EffectData::default()
            }));
            E(Engine { kind: EFFECT, id })
        }

        /// The command run with `args` by the hero: the run's result, its stack where it ran through.
        fn run(w: &mut World, args: &[Value]) -> Result<Vec<Value>, crate::scripting::machine::Error> {
            let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
            ops.push(Op::Action {
                command: ENGINE_APPLY_EFFECT_ON_OBJECT,
                args: args.len() as u8,
            });
            ops.push(Op::Retn);
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = w.hero();
            machine.run(&script, &mut Functions::new(w))?;
            Ok(machine.stack().to_vec())
        }

        /// The fixture effects on `o`, by kind.
        fn kinds(w: &World, o: u32) -> Vec<i32> {
            w.get(o)
                .unwrap()
                .effects
                .iter()
                .map(|e| e.kind)
                .filter(|&k| k == KIND)
                .collect()
        }

        /// 0x0065CA41-0x0065CAAA: the duration type, the effect, the target, the duration and the creator popped in that
        /// order; a pop that fails (a value of another type) fails the command (0xFFFFFD81 at 0x0065CB85), nothing applied.
        #[test]
        fn apply_effect_on_object_0x0065ca20_a_failed_pop_fails_the_command() {
            let (mut w, area) = world();
            let hero = w.hero();
            let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
            let effect = handle(&mut w, KIND);
            let good = [I(1), effect, O(c), F(0.0), O(hero), I(0)];
            assert!(run(&mut w, &good).is_ok());
            assert_eq!(kinds(&w, c), [KIND]);
            for at in 0..good.len() {
                let mut bad = good.to_vec();
                // A string where each argument stands: no pop takes one.
                bad[at] = Value::String(Arc::from("x"));
                assert!(run(&mut w, &bad).is_err(), "argument {at}");
                assert_eq!(kinds(&w, c), [KIND], "argument {at}");
            }
        }

        /// 0x0065CAB0: the ability is popped only for more than 5 arguments; a call of 5 leaves it 0 (0x0065CA39) and leaves
        /// the value under its arguments, while one of 6 stores the ability given.
        #[test]
        fn apply_effect_on_object_0x0065ca20_pops_the_ability_only_for_six_arguments() {
            let (mut w, area) = world();
            let hero = w.hero();
            let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
            let effect = handle(&mut w, KIND);
            let left = call_counted(
                &mut w,
                hero,
                ENGINE_APPLY_EFFECT_ON_OBJECT,
                &[I(1), effect, O(c), F(0.0), O(hero), I(9)],
                5,
            );
            assert_eq!(left, [I(9)]);
            assert_eq!(w.get(c).unwrap().effects.last().unwrap().ability, 0);
            let effect = handle(&mut w, KIND);
            let left = call(
                &mut w,
                hero,
                ENGINE_APPLY_EFFECT_ON_OBJECT,
                &[I(1), effect, O(c), F(0.0), O(hero), I(9)],
            );
            assert!(left.is_empty());
            assert_eq!(w.get(c).unwrap().effects.last().unwrap().ability, 9);
        }

        /// 0x0065CACF: a null effect returns 0 with nothing applied, after every argument is popped.
        #[test]
        fn apply_effect_on_object_0x0065ca20_a_null_effect_applies_nothing_after_the_pops() {
            let (mut w, area) = world();
            let hero = w.hero();
            let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
            let before = w.get(c).unwrap().effects.len();
            let left = call_counted(
                &mut w,
                hero,
                ENGINE_APPLY_EFFECT_ON_OBJECT,
                &[I(1), null_effect(), O(c), F(0.0), O(hero), I(0), I(9)],
                6,
            );
            assert_eq!(left, [I(9)]);
            assert_eq!(w.get(c).unwrap().effects.len(), before);
        }

        /// 0x0065CAF4-0x0065CB07: a creature (6), a placeable (10) and an area of effect (12) take the effect; an item (7),
        /// an area (which GetObjectById 0x005D5BE0 never answers) and an id of no object have it freed (0x0065CB6B).
        #[test]
        fn apply_effect_on_object_0x0065ca20_only_a_creature_placeable_or_area_of_effect_takes_it() {
            let (mut w, area) = world();
            let hero = w.hero();
            let at = Vec3::new(1.0, 0.0, 0.0);
            let c = creature(&mut w, area, 0, at);
            let p = w.add(ObjectType::Placeable, "p", "p", area, at);
            let a = w.add(ObjectType::AreaOfEffect, "a", "a", area, at);
            let item = w.add(ObjectType::Item, "i", "i", area, at);
            let apply = |w: &mut World, target: u32| {
                let effect = handle(w, KIND);
                call(
                    w,
                    hero,
                    ENGINE_APPLY_EFFECT_ON_OBJECT,
                    &[I(1), effect, O(target), F(0.0), O(hero), I(0)],
                )
            };
            for taker in [c, p, a] {
                assert!(apply(&mut w, taker).is_empty());
                assert_eq!(kinds(&w, taker), [KIND], "{taker}");
            }
            for refused in [item, area] {
                assert!(apply(&mut w, refused).is_empty());
                assert!(!kinds(&w, refused).contains(&KIND), "{refused}");
            }
            let unknown = 0x7654_3210;
            assert!(w.get(unknown).is_none());
            assert!(apply(&mut w, unknown).is_empty());
        }

        /// 0x0065CB27 then 0x0065CB5C: a taken effect is prepared with the duration type, duration, creator and ability
        /// popped (Prepare 0x0065C760), and is then on the target.
        #[test]
        fn apply_effect_on_object_0x0065ca20_prepares_the_effect_it_adds() {
            let (mut w, area) = world();
            let hero = w.hero();
            let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
            let effect = handle(&mut w, KIND);
            call(
                &mut w,
                hero,
                ENGINE_APPLY_EFFECT_ON_OBJECT,
                &[I(DURATION_TEMPORARY), effect, O(c), F(2.0), O(hero), I(42)],
            );
            let e = w.get(c).unwrap().effects.last().cloned().unwrap();
            assert_eq!(
                (e.kind, e.duration_type, e.duration, e.creator, e.ability),
                (KIND, DURATION_TEMPORARY, 2.0, hero, 42)
            );
        }

        /// 0x0065CB34-0x0065CB52: a death effect on a taken target whose slot 0x168 answers non-zero has slot 0x16C(0)
        /// called, a creature's (Health's minimum back to 0) and a placeable's alike, so it is mortal when the death lands.
        #[test]
        fn apply_effect_on_object_0x0065ca20_a_death_effect_clears_an_immortal_target() {
            let (mut w, area) = world();
            let hero = w.hero();
            let at = Vec3::new(1.0, 0.0, 0.0);
            let c = creature(&mut w, area, 0, at);
            let p = w.add(ObjectType::Placeable, "p", "p", area, at);
            set_immortal(&mut w, c, 1);
            w.get_mut(p).unwrap().state.insert("immortal", 5);
            for target in [c, p] {
                let effect = handle(&mut w, TYPE_DEATH);
                call(
                    &mut w,
                    hero,
                    ENGINE_APPLY_EFFECT_ON_OBJECT,
                    &[I(1), effect, O(target), F(0.0), O(hero), I(0)],
                );
                assert_eq!(is_immortal(&w, target), 0, "{target}");
            }
            assert_eq!(
                w.get(c).unwrap().state[crate::world::creature::immortal::HEALTH_MINIMUM],
                0
            );
        }

        /// 0x0065CB34 `JNZ` and 0x0065CB44 `JZ`: another effect on an immortal target leaves it immortal, and a death effect
        /// on a mortal one calls no slot 0x16C (nothing is written).
        #[test]
        fn apply_effect_on_object_0x0065ca20_leaves_the_immortal_flag_otherwise() {
            let (mut w, area) = world();
            let hero = w.hero();
            let at = Vec3::new(1.0, 0.0, 0.0);
            let immortal = w.add(ObjectType::Placeable, "p", "p", area, at);
            let mortal = w.add(ObjectType::Placeable, "q", "q", area, at);
            w.get_mut(immortal).unwrap().state.insert("immortal", 5);
            for (target, kind) in [(immortal, KIND), (mortal, TYPE_DEATH)] {
                let effect = handle(&mut w, kind);
                call(
                    &mut w,
                    hero,
                    ENGINE_APPLY_EFFECT_ON_OBJECT,
                    &[I(1), effect, O(target), F(0.0), O(hero), I(0)],
                );
            }
            assert_eq!(w.get(immortal).unwrap().state.get("immortal").copied(), Some(5));
            assert_eq!(w.get(mortal).unwrap().state.get("immortal"), None);
        }

        /// 0x0065CB62, 0x0065CB7C, 0x0065CAD6: the command pushes nothing on any path that does not fail, a taken effect,
        /// a refused target and a null effect alike.
        #[test]
        fn apply_effect_on_object_0x0065ca20_pushes_nothing() {
            let (mut w, area) = world();
            let hero = w.hero();
            let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
            let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
            for (effect, target) in [(Some(c), c), (Some(item), item), (None, c)] {
                let effect = match effect {
                    Some(_) => handle(&mut w, KIND),
                    None => null_effect(),
                };
                let left = call(
                    &mut w,
                    hero,
                    ENGINE_APPLY_EFFECT_ON_OBJECT,
                    &[I(1), effect, O(target), F(0.0), O(hero), I(0)],
                );
                assert!(left.is_empty(), "{target}");
            }
        }
    }

    /// `ScriptCommand::APPLYEFFECTATLOCATION` (0x0065C830): Engine_ApplyEffectAtLocation.
    mod apply_effect_at_location {
        use super::super::{DURATION_TEMPORARY, EFFECT, null_effect};
        use crate::game::commands::Location;
        use crate::game::effects::EffectData;
        use crate::math::Vec3;
        use crate::scripting::commands::Functions;
        use crate::scripting::commands::names::ENGINE_APPLY_EFFECT_AT_LOCATION;
        use crate::scripting::value::Engine;
        use crate::scripting::value::OBJECT_INVALID;
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Engine as E, Float as F, Int as I, Object as O};
        use crate::test_support::{call, world};
        use crate::world::World;
        use crate::world::state::engine_structures::EngineData;
        use crate::world::state::object::ObjectType;

        /// Fixture: an effect type with no engine handler of its own.
        const KIND: i32 = 1000;

        fn effect(w: &mut World) -> Value {
            let id = w.keep(EngineData::Effect(EffectData {
                kind: KIND,
                ..EffectData::default()
            }));
            E(Engine { kind: EFFECT, id })
        }

        fn location(w: &mut World, area: u32, position: Vec3, orientation: Vec3) -> Value {
            Functions::new(w).keep_location(Location {
                area,
                position,
                facing: 0.0,
                orientation: Some(orientation),
            })
        }

        /// Calls the command with `effect` at a location in `area`, TEMPORARY for 1.5 seconds, ability 7; the stack after.
        fn apply(w: &mut World, effect: Value, area: u32, creator: u32) -> Vec<Value> {
            let l = location(w, area, Vec3::new(1.0, 2.0, 3.0), Vec3::new(0.0, 1.0, 0.0));
            let hero = w.hero();
            call(
                w,
                hero,
                ENGINE_APPLY_EFFECT_AT_LOCATION,
                &[I(DURATION_TEMPORARY), effect, l, F(1.5), O(creator), I(7)],
            )
        }

        /// Every effect of type KIND held by any object or area of the world.
        fn held(w: &World) -> Vec<(u32, EffectData)> {
            w.ids()
                .into_iter()
                .flat_map(|id| {
                    w.get(id)
                        .unwrap()
                        .effects
                        .iter()
                        .filter(|e| e.kind == KIND)
                        .map(move |e| (id, e.clone()))
                        .collect::<Vec<_>>()
                })
                .collect()
        }

        /// 0x0065C858-0x0065C8DA: duration type, effect, location, duration, creator, ability popped in that order;
        /// nothing pushed.
        #[test]
        fn applyeffectatlocation_0x0065c830_pops_its_six_arguments_in_order_and_pushes_nothing() {
            let (mut w, area) = world();
            let e = effect(&mut w);
            assert!(apply(&mut w, e, area, area).is_empty());
            let on = held(&w);
            assert_eq!(on.len(), 1);
            let (holder, e) = &on[0];
            assert_eq!(*holder, area);
            assert_eq!(
                (e.duration_type, e.duration, e.creator, e.ability),
                (DURATION_TEMPORARY, 1.5, area, 7)
            );
        }

        /// TEST ECX,ECX / JZ at 0x0065C8EB: a null effect, nothing applied anywhere.
        #[test]
        fn applyeffectatlocation_0x0065c830_does_nothing_for_a_null_effect() {
            let (mut w, area) = world();
            assert!(apply(&mut w, null_effect(), area, area).is_empty());
            assert!(w.get(area).unwrap().effects.is_empty());
            assert!(held(&w).is_empty());
        }

        /// GetAreaById (0x005D5960) null, `JZ` at 0x0065C912: a location whose area id is a placeable's or no object's
        /// drops the effect.
        #[test]
        fn applyeffectatlocation_0x0065c830_drops_the_effect_where_the_location_names_no_area() {
            let (mut w, area) = world();
            let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
            for not_area in [chest, 9999, OBJECT_INVALID] {
                let e = effect(&mut w);
                apply(&mut w, e, not_area, OBJECT_INVALID);
            }
            assert!(held(&w).is_empty());
        }

        /// `CMP EAX,-1` at 0x0065C91C: OBJECT_INVALID as creator makes the area's own id (0x0065C924) the creator.
        #[test]
        fn applyeffectatlocation_0x0065c830_makes_the_area_the_creator_of_none() {
            let (mut w, area) = world();
            let e = effect(&mut w);
            apply(&mut w, e, area, OBJECT_INVALID);
            let on = held(&w);
            assert_eq!(on.len(), 1);
            assert_eq!((on[0].0, on[0].1.creator), (area, area));
        }

        /// IsObjectInArea (0x0065C7D0): the area itself is accepted as creator.
        #[test]
        fn applyeffectatlocation_0x0065c830_accepts_the_area_itself_as_creator() {
            let (mut w, area) = world();
            let e = effect(&mut w);
            apply(&mut w, e, area, area);
            let on = held(&w);
            assert_eq!(on.len(), 1);
            assert_eq!((on[0].0, on[0].1.creator), (area, area));
        }

        /// IsObjectInArea (0x0065C7D0): an object whose area is the location's is accepted as creator.
        #[test]
        fn applyeffectatlocation_0x0065c830_accepts_an_object_in_the_area_as_creator() {
            let (mut w, area) = world();
            let caster = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let e = effect(&mut w);
            apply(&mut w, e, area, caster);
            let on = held(&w);
            assert_eq!(on.len(), 1);
            assert_eq!((on[0].0, on[0].1.creator), (area, caster));
        }

        /// `JZ` at 0x0065C93A: a creator in another area, another area, the module or no object drops the effect.
        #[test]
        fn applyeffectatlocation_0x0065c830_drops_the_effect_for_a_creator_not_in_the_area() {
            let (mut w, area) = world();
            let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
            let stranger = w.add(ObjectType::Creature, "s", "s", elsewhere, Vec3::ZERO);
            let module = w.module();
            for creator in [stranger, elsewhere, module, 9999] {
                let e = effect(&mut w);
                apply(&mut w, e, area, creator);
            }
            assert!(held(&w).is_empty());
        }

        /// Prepare (0x0065C760, called at 0x0065C95E) gets the duration type, duration, creator and ability popped.
        #[test]
        fn applyeffectatlocation_0x0065c830_prepares_the_effect_with_the_arguments() {
            let (mut w, area) = world();
            let caster = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let e = effect(&mut w);
            let l = location(&mut w, area, Vec3::ZERO, Vec3::ZERO);
            let hero = w.hero();
            call(
                &mut w,
                hero,
                ENGINE_APPLY_EFFECT_AT_LOCATION,
                &[I(DURATION_TEMPORARY), e, l, F(2.25), O(caster), I(-3)],
            );
            let e = w.get(area).unwrap().effects.last().cloned().unwrap();
            assert_eq!(
                (e.duration_type, e.duration, e.creator, e.ability),
                (DURATION_TEMPORARY, 2.25, caster, -3)
            );
        }

        /// SetVector(0) at 0x0065C986 and SetVector(1) at 0x0065C9AF: the location's position and orientation.
        #[test]
        fn applyeffectatlocation_0x0065c830_sets_vectors_to_the_position_and_orientation() {
            let (mut w, area) = world();
            let e = effect(&mut w);
            let l = location(&mut w, area, Vec3::new(4.0, 5.0, 6.0), Vec3::new(0.6, -0.8, 0.0));
            let hero = w.hero();
            call(
                &mut w,
                hero,
                ENGINE_APPLY_EFFECT_AT_LOCATION,
                &[I(DURATION_TEMPORARY), e, l, F(1.0), O(area), I(0)],
            );
            let e = w.get(area).unwrap().effects.last().cloned().unwrap();
            assert_eq!(e.vectors, vec![Vec3::new(4.0, 5.0, 6.0), Vec3::new(0.6, -0.8, 0.0)]);
        }

        /// AddEffect on the area's holder (area+0xCC, 0x0065C9BF): listed on the area, not on the creator.
        #[test]
        fn applyeffectatlocation_0x0065c830_lists_the_effect_on_the_area_not_the_creator() {
            let (mut w, area) = world();
            let caster = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let e = effect(&mut w);
            apply(&mut w, e, area, caster);
            assert!(w.get(caster).unwrap().effects.iter().all(|e| e.kind != KIND));
            assert_eq!(
                w.get(area).unwrap().effects.iter().filter(|e| e.kind == KIND).count(),
                1
            );
        }
    }

    /// `ScriptCommand::EFFECTVISUALEFFECT` (0x0065D300): ApplyEffectVisualEffect.
    mod effect_visual_effect {
        use super::super::{DURATION_DEATH, DURATION_INNATE, DURATION_PERMANENT, TYPE_VISUAL_EFFECT};
        use crate::game::combat::aoe::AoeData;
        use crate::game::effects::EffectData;
        use crate::math::Vec3;
        use crate::scripting::commands::names::APPLY_EFFECT_VISUAL_EFFECT;
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
        use crate::test_support::{call, set_health, world};
        use crate::world::World;
        use crate::world::state::object::ObjectType;

        /// ApplyEffectVisualEffect(creator, target, vfx, duration type, duration, ability) from the hero; the stack after.
        fn visual(
            w: &mut World,
            creator: u32,
            target: u32,
            vfx: i32,
            duration_type: i32,
            duration: f32,
            ability: i32,
        ) -> Vec<Value> {
            let hero = w.hero();
            call(
                w,
                hero,
                APPLY_EFFECT_VISUAL_EFFECT,
                &[O(creator), O(target), I(vfx), I(duration_type), F(duration), I(ability)],
            )
        }

        /// The type-4 effects listed on `o`.
        fn visuals(w: &World, o: u32) -> Vec<EffectData> {
            w.get(o)
                .map(|o| {
                    o.effects
                        .iter()
                        .filter(|e| e.kind == TYPE_VISUAL_EFFECT)
                        .cloned()
                        .collect()
                })
                .unwrap_or_default()
        }

        /// 0x0065D32F-0x0065D3AB: creator, target, row, duration type, duration, ability popped in that order; nothing pushed.
        #[test]
        fn effectvisualeffect_0x0065d300_pops_its_six_arguments_in_order_and_pushes_nothing() {
            let (mut w, area) = world();
            let caster = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let target = w.add(ObjectType::Creature, "t", "t", area, Vec3::ZERO);
            assert!(visual(&mut w, caster, target, 77, DURATION_PERMANENT, 2.5, 9).is_empty());
            let on = visuals(&w, target);
            assert_eq!(on.len(), 1);
            let e = &on[0];
            assert_eq!(
                (e.creator, e.ints.clone(), e.duration_type, e.duration, e.ability),
                (caster, vec![77], DURATION_PERMANENT, 2.5, 9)
            );
            assert!(visuals(&w, caster).is_empty());
        }

        /// CGameEffect(4) at 0x0065D3D2, SetInteger(0) at 0x0065D3FE: a type-4 effect with the row in int 0.
        #[test]
        fn effectvisualeffect_0x0065d300_makes_a_visual_effect_with_the_row_in_int_0() {
            let (mut w, area) = world();
            let target = w.add(ObjectType::Creature, "t", "t", area, Vec3::ZERO);
            visual(&mut w, target, target, 1514, DURATION_PERMANENT, 0.0, 0);
            let on = visuals(&w, target);
            assert_eq!(on.len(), 1);
            assert_eq!(
                (on[0].kind, on[0].ints.first().copied()),
                (TYPE_VISUAL_EFFECT, Some(1514))
            );
        }

        /// `MOVZX` at 0x0065D3ED, no Prepare: the duration type's low byte as it is, 7 kept and 0x105 stored as 5.
        #[test]
        fn effectvisualeffect_0x0065d300_stores_the_duration_types_low_byte_without_prepare() {
            for (given, stored) in [(7, 7), (0x105, DURATION_INNATE), (0x103, DURATION_PERMANENT)] {
                let (mut w, area) = world();
                let target = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
                visual(&mut w, target, target, 1, given, 0.0, 0);
                let on = visuals(&w, target);
                assert_eq!(on.len(), 1, "type {given}");
                assert_eq!(on[0].duration_type, stored, "type {given}");
            }
        }

        /// 0x0065D403-0x0065D42B: seconds times 1000.0 (0x00AEBC00), truncated toward zero (`FISTP` under control word
        /// 0xC00), for any duration type.
        #[test]
        fn effectvisualeffect_0x0065d300_stores_the_duration_in_whole_milliseconds_for_any_type() {
            for (given, stored) in [(1.5, 1.5), (1.0009, 1.0), (0.0004, 0.0), (-0.0025, -0.002)] {
                let (mut w, area) = world();
                let target = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
                visual(&mut w, target, target, 1, DURATION_PERMANENT, given, 0);
                assert_eq!(visuals(&w, target)[0].duration, stored, "{given} seconds");
            }
        }

        /// SetCreatorFromObjectId (0x0079F410 at 0x0065D438): an area of effect stands for its own creator; any other id,
        /// one of no object too, is stored as given.
        #[test]
        fn effectvisualeffect_0x0065d300_puts_an_area_of_effects_creator_in_its_place() {
            let (mut w, area) = world();
            let caster = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let target = w.add(ObjectType::Creature, "t", "t", area, Vec3::ZERO);
            let aoe = w.add(ObjectType::AreaOfEffect, "aoe", "aoe", area, Vec3::ZERO);
            w.get_mut(aoe).unwrap().aoe = Some(AoeData {
                creator: caster,
                ..AoeData::default()
            });
            for (given, stored) in [(aoe, caster), (caster, caster), (9999, 9999)] {
                visual(&mut w, given, target, 1, DURATION_PERMANENT, 0.0, 0);
                assert_eq!(visuals(&w, target).last().unwrap().creator, stored);
            }
        }

        /// 0x0065D441: the ability as given.
        #[test]
        fn effectvisualeffect_0x0065d300_stores_the_ability_as_given() {
            let (mut w, area) = world();
            let target = w.add(ObjectType::Creature, "t", "t", area, Vec3::ZERO);
            visual(&mut w, target, target, 1, DURATION_PERMANENT, 0.0, 200_254);
            visual(&mut w, target, target, 1, DURATION_PERMANENT, 0.0, -5);
            let abilities: Vec<i32> = visuals(&w, target).iter().map(|e| e.ability).collect();
            assert_eq!(abilities, [200_254, -5]);
        }

        /// GetObjectById (0x005D5BE0) then AddEffect (0x007A1A20 at 0x0065D45F), no type test: a placeable and an item
        /// take it as a creature does.
        #[test]
        fn effectvisualeffect_0x0065d300_lists_it_on_any_object_whatever_its_kind() {
            let (mut w, area) = world();
            for kind in [ObjectType::Creature, ObjectType::Placeable, ObjectType::Item] {
                let target = w.add(kind, "o", "o", area, Vec3::ZERO);
                visual(&mut w, target, target, 1, DURATION_PERMANENT, 0.0, 0);
                assert_eq!(visuals(&w, target).len(), 1, "{kind:?}");
            }
        }

        /// `JZ` at 0x0065D459, the free at 0x0065D481: an area, the module, the party or no object takes nothing.
        #[test]
        fn effectvisualeffect_0x0065d300_drops_it_for_an_area_the_module_the_party_or_no_object() {
            let (mut w, area) = world();
            let (module, party) = (w.module(), w.party());
            for target in [area, module, party, 9999] {
                visual(&mut w, area, target, 1, DURATION_PERMANENT, 0.0, 0);
            }
            for o in w.ids() {
                assert!(visuals(&w, o).is_empty(), "{o} holds one");
            }
        }

        /// CGameEffect(4) at 0x0065D3D2 comes before GetObjectById at 0x0065D452, and the constructor takes the game's next
        /// effect id (0x00A65321-0x00A65334): a call dropped for its target still uses one up.
        #[test]
        fn effectvisualeffect_0x0065d300_takes_an_effect_id_for_a_target_that_is_no_object() {
            let (mut w, area) = world();
            let target = w.add(ObjectType::Creature, "t", "t", area, Vec3::ZERO);
            visual(&mut w, target, target, 1, DURATION_PERMANENT, 0.0, 0);
            let first = visuals(&w, target)[0].id;
            visual(&mut w, target, area, 1, DURATION_PERMANENT, 0.0, 0);
            visual(&mut w, target, 9999, 1, DURATION_PERMANENT, 0.0, 0);
            visual(&mut w, target, target, 1, DURATION_PERMANENT, 0.0, 0);
            let ids: Vec<i32> = visuals(&w, target).iter().map(|e| e.id).collect();
            assert_eq!(ids, [first, first + 3]);
        }

        /// No death test in the command: an innate visual on a dead creature, or one holding a death effect, is listed on
        /// it all the same (AddEffect lists whatever the type-4 handler 0x007A00A0 answers).
        #[test]
        fn effectvisualeffect_0x0065d300_lists_an_innate_visual_on_a_dying_creature() {
            let (mut w, area) = world();
            let dead = w.add(ObjectType::Creature, "d", "d", area, Vec3::ZERO);
            set_health(&mut w, dead, 0.0);
            let dying = w.add(ObjectType::Creature, "y", "y", area, Vec3::ZERO);
            w.get_mut(dying).unwrap().effects.push(EffectData {
                kind: 1000,
                duration_type: DURATION_DEATH,
                ..EffectData::default()
            });
            for target in [dead, dying] {
                visual(&mut w, target, target, 3006, DURATION_INNATE, 0.0, 0);
                let on = visuals(&w, target);
                assert_eq!(on.len(), 1);
                assert_eq!((on[0].duration_type, on[0].ints.clone()), (DURATION_INNATE, vec![3006]));
            }
        }
    }

    /// `ScriptCommand::GETCURRENTEFFECT` (0x006604D0): GetCurrentEffect.
    mod get_current_effect {
        use super::super::{EFFECT, null_effect};
        use crate::game::effects::EffectData;
        use crate::game::effects::apply::{EVENT_APPLY, EVENT_REMOVE};
        use crate::math::Vec3;
        use crate::scripting::commands::names::{
            GET_CURRENT_EFFECT, GET_EFFECT_TYPE, IS_EFFECT_VALID, SET_IS_CURRENT_EFFECT_VALID,
        };
        use crate::scripting::events::EventData;
        use crate::scripting::value::Engine;
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Engine as E, Int as I};
        use crate::test_support::{call, world};
        use crate::world::World;
        use crate::world::state::engine_structures::EngineData;
        use crate::world::state::object::ObjectType;

        fn applied() -> EffectData {
            EffectData {
                kind: 1013,
                id: 42,
                ints: vec![3, 4],
                ..EffectData::default()
            }
        }

        /// `o`'s own current event: of `kind`, holding `effects`.
        fn with_event(w: &mut World, o: u32, kind: i32, effects: Vec<EffectData>) {
            let mut e = EventData::new(kind);
            e.effects = effects;
            w.get_mut(o).unwrap().current_event = Some(e);
        }

        /// GetCurrentEffect run by `caller`; the stack after.
        fn current(w: &mut World, caller: u32) -> Vec<Value> {
            call(w, caller, GET_CURRENT_EFFECT, &[])
        }

        fn read(w: &World, v: &Value) -> Option<EffectData> {
            let E(Engine { kind: EFFECT, id }) = v else {
                panic!("an effect wanted, {v:?} found")
            };
            match w.engine(*id) {
                Some(EngineData::Effect(e)) => Some(e.clone()),
                _ => None,
            }
        }

        fn is_null(w: &mut World, caller: u32, v: Value) -> bool {
            let ty = call(w, caller, GET_EFFECT_TYPE, std::slice::from_ref(&v));
            let valid = call(w, caller, IS_EFFECT_VALID, std::slice::from_ref(&v));
            v == null_effect() && ty == [I(-1)] && valid == [I(0)]
        }

        /// StackPushEngineStructure(3) at 0x00660561: nothing popped, one effect pushed.
        #[test]
        fn getcurrenteffect_0x006604d0_pops_nothing_and_pushes_one_effect() {
            let (mut w, area) = world();
            let me = w.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
            with_event(&mut w, me, EVENT_APPLY, vec![applied()]);
            let out = current(&mut w, me);
            assert_eq!(out.len(), 1);
            assert!(matches!(out[0], E(Engine { kind: EFFECT, .. })));
        }

        /// 0x00660545, GetIntegerAt(0) at 0x00660551: in an APPLY_EFFECT event, a copy of its effect 0.
        #[test]
        fn getcurrenteffect_0x006604d0_gives_the_apply_events_effect_0() {
            let (mut w, area) = world();
            let me = w.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
            let second = EffectData {
                kind: 7,
                ..EffectData::default()
            };
            with_event(&mut w, me, EVENT_APPLY, vec![applied(), second]);
            let out = current(&mut w, me);
            let e = read(&w, &out[0]).expect("an effect, not the null one");
            assert_eq!((e.kind, e.id, e.ints), (1013, 42, vec![3, 4]));
        }

        /// `CMP EAX,0x22` at 0x0066054A: a REMOVE_EFFECT event's effect 0 too.
        #[test]
        fn getcurrenteffect_0x006604d0_gives_the_remove_events_effect_0() {
            let (mut w, area) = world();
            let me = w.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
            with_event(&mut w, me, EVENT_REMOVE, vec![applied()]);
            let out = current(&mut w, me);
            assert_eq!(read(&w, &out[0]).map(|e| e.id), Some(42));
        }

        /// `JNZ` at 0x0066054D, `TEST ECX,ECX` at 0x0066053E: another event's type, or no event, the null effect.
        #[test]
        fn getcurrenteffect_0x006604d0_gives_null_in_another_event_or_none() {
            let (mut w, area) = world();
            let me = w.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
            let out = current(&mut w, me).remove(0);
            assert!(is_null(&mut w, me, out));
            for kind in [EVENT_APPLY - 1, EVENT_REMOVE + 1, 10] {
                with_event(&mut w, me, kind, vec![applied()]);
                let out = current(&mut w, me).remove(0);
                assert!(is_null(&mut w, me, out), "event {kind}");
            }
        }

        /// `GetGameObjectById` on the command's +8 (0x006604DE), then that object's own event (+0x2A8 at 0x00660503): a
        /// run with no event of its own (as Deprecated_ExecuteScript's) on an object inside an APPLY_EFFECT event gets that
        /// event's effect, and a caller with no event of its own gets the null effect while another object is in one.
        #[test]
        fn getcurrenteffect_0x006604d0_reads_the_callers_own_event() {
            let (mut w, area) = world();
            let me = w.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
            let other = w.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
            with_event(&mut w, other, EVENT_APPLY, vec![applied()]);
            let out = current(&mut w, me).remove(0);
            assert!(is_null(&mut w, me, out));
            let out = current(&mut w, other);
            assert_eq!(read(&w, &out[0]).map(|e| e.id), Some(42));
        }

        /// An area's event (+0x3C4) and the module's (+0x390) are read as an object's.
        #[test]
        fn getcurrenteffect_0x006604d0_reads_an_areas_and_the_modules_event() {
            let (mut w, area) = world();
            let module = w.module();
            for o in [area, module] {
                with_event(&mut w, o, EVENT_APPLY, vec![applied()]);
                let out = current(&mut w, o);
                assert_eq!(read(&w, &out[0]).map(|e| e.id), Some(42), "{o}");
            }
        }

        /// `JZ` at 0x006604E7, and the party, a map or a pin (no slot 0x18 cast, type byte neither 4 nor 3): the null
        /// effect, whatever event they are given.
        #[test]
        fn getcurrenteffect_0x006604d0_gives_null_for_no_object_or_one_with_no_event_slot() {
            let (mut w, _) = world();
            if w.get(w.party()).is_none() {
                w.create_party();
            }
            let party = w.party();
            let module = w.module();
            let map = w.add(ObjectType::Map, "m", "m", module, Vec3::ZERO);
            let pin = w.add(ObjectType::MapPatch, "p", "p", module, Vec3::ZERO);
            for o in [party, map, pin] {
                with_event(&mut w, o, EVENT_APPLY, vec![applied()]);
                let out = current(&mut w, o).remove(0);
                assert!(is_null(&mut w, o, out), "{o}");
            }
            let out = current(&mut w, 9999).remove(0);
            assert!(is_null(&mut w, 9999, out));
        }

        /// GetIntegerAt (0x0069BDB0) answers 0 for an empty list: an effect event with no effect gives the null effect.
        #[test]
        fn getcurrenteffect_0x006604d0_gives_null_for_an_effect_event_with_no_effect() {
            let (mut w, area) = world();
            let me = w.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
            with_event(&mut w, me, EVENT_APPLY, Vec::new());
            let out = current(&mut w, me).remove(0);
            assert!(is_null(&mut w, me, out));
        }

        /// SetIsCurrentEffectValid (0x00660580) writes the effect GetCurrentEffect reads: after FALSE, its copy is invalid.
        #[test]
        fn getcurrenteffect_0x006604d0_reads_what_setiscurrenteffectvalid_wrote() {
            let (mut w, area) = world();
            let me = w.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
            with_event(&mut w, me, EVENT_APPLY, vec![applied()]);
            w.effect_events.valid = Some(true);
            let before = current(&mut w, me).remove(0);
            assert_eq!(call(&mut w, me, IS_EFFECT_VALID, &[before]), [I(1)]);
            call(&mut w, me, SET_IS_CURRENT_EFFECT_VALID, &[I(0)]);
            let after = current(&mut w, me).remove(0);
            assert!(read(&w, &after).is_some_and(|e| e.invalid));
            assert_eq!(call(&mut w, me, IS_EFFECT_VALID, &[after]), [I(0)]);
            assert_eq!(w.effect_events.valid, Some(false));
        }
    }

    /// `ScriptCommand::SETISCURRENTEFFECTVALID` (0x00660580): SetIsCurrentEffectValid.
    mod set_is_current_effect_valid {
        use super::super::EFFECT;
        use crate::game::effects::EffectData;
        use crate::game::effects::apply::{EVENT_APPLY, EVENT_REMOVE};
        use crate::math::Vec3;
        use crate::scripting::commands::names::{GET_CURRENT_EFFECT, IS_EFFECT_VALID, SET_IS_CURRENT_EFFECT_VALID};
        use crate::scripting::events::EventData;
        use crate::scripting::value::Engine;
        use crate::scripting::value::Value::{Engine as E, Int as I};
        use crate::test_support::{call, world};
        use crate::world::World;
        use crate::world::state::engine_structures::EngineData;
        use crate::world::state::object::ObjectType;

        fn applied() -> EffectData {
            EffectData {
                kind: 1013,
                id: 42,
                ..EffectData::default()
            }
        }

        fn with_event(w: &mut World, o: u32, kind: i32, effects: Vec<EffectData>) {
            let mut e = EventData::new(kind);
            e.effects = effects;
            w.get_mut(o).unwrap().current_event = Some(e);
        }

        /// The invalid flag of effect 0 of `o`'s own current event.
        fn invalid(w: &World, o: u32) -> Option<bool> {
            w.get(o)?.current_event.as_ref()?.effects.first().map(|e| e.invalid)
        }

        fn set(w: &mut World, caller: u32, value: i32) -> Vec<crate::scripting::value::Value> {
            call(w, caller, SET_IS_CURRENT_EFFECT_VALID, &[I(value)])
        }

        fn creature(w: &mut World, area: u32) -> u32 {
            w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO)
        }

        /// StackPopInteger at 0x00660597: one int popped, nothing pushed.
        #[test]
        fn setiscurrenteffectvalid_0x00660580_pops_one_int_and_pushes_nothing() {
            let (mut w, area) = world();
            let me = creature(&mut w, area);
            with_event(&mut w, me, EVENT_APPLY, vec![applied()]);
            assert!(set(&mut w, me, 0).is_empty());
        }

        /// `SETZ` at 0x0066063A, SetInvalidWord at 0x00660640: FALSE marks the APPLY_EFFECT event's effect 0 invalid, which
        /// GetCurrentEffect's copy reads and the running raise's flag carries back.
        #[test]
        fn setiscurrenteffectvalid_0x00660580_false_marks_the_apply_events_effect_invalid() {
            let (mut w, area) = world();
            let me = creature(&mut w, area);
            with_event(&mut w, me, EVENT_APPLY, vec![applied()]);
            w.effect_events.valid = Some(true);
            set(&mut w, me, 0);
            assert_eq!(invalid(&w, me), Some(true));
            assert_eq!(w.effect_events.valid, Some(false));
            let copy = call(&mut w, me, GET_CURRENT_EFFECT, &[]).remove(0);
            let &E(Engine { kind: EFFECT, id }) = &copy else {
                panic!("an effect")
            };
            assert!(matches!(w.engine(id), Some(EngineData::Effect(e)) if e.invalid && e.id == 42));
            assert_eq!(call(&mut w, me, IS_EFFECT_VALID, &[copy]), [I(0)]);
        }

        /// `SETZ`: any non-zero value writes 0, valid; FALSE then TRUE leaves it valid.
        #[test]
        fn setiscurrenteffectvalid_0x00660580_any_non_zero_value_makes_it_valid_again() {
            for value in [1, 2, -1] {
                let (mut w, area) = world();
                let me = creature(&mut w, area);
                with_event(&mut w, me, EVENT_APPLY, vec![applied()]);
                w.effect_events.valid = Some(true);
                set(&mut w, me, 0);
                set(&mut w, me, value);
                assert_eq!(invalid(&w, me), Some(false), "{value}");
                assert_eq!(w.effect_events.valid, Some(true), "{value}");
            }
        }

        /// `CMP EAX,0x22` at 0x00660624: a REMOVE_EFFECT event's effect 0 is marked too.
        #[test]
        fn setiscurrenteffectvalid_0x00660580_marks_the_remove_events_effect_too() {
            let (mut w, area) = world();
            let me = creature(&mut w, area);
            with_event(&mut w, me, EVENT_REMOVE, vec![applied()]);
            set(&mut w, me, 0);
            assert_eq!(invalid(&w, me), Some(true));
        }

        /// `JNZ` at 0x00660627, `TEST ECX,ECX` at 0x00660618: another event's type, or none, writes nothing.
        #[test]
        fn setiscurrenteffectvalid_0x00660580_writes_nothing_in_another_event_or_none() {
            let (mut w, area) = world();
            let me = creature(&mut w, area);
            w.effect_events.valid = Some(true);
            set(&mut w, me, 0);
            assert_eq!(w.effect_events.valid, Some(true));
            for kind in [EVENT_APPLY - 1, EVENT_REMOVE + 1, 10] {
                with_event(&mut w, me, kind, vec![applied()]);
                set(&mut w, me, 0);
                assert_eq!(invalid(&w, me), Some(false), "event {kind}");
                assert_eq!(w.effect_events.valid, Some(true), "event {kind}");
            }
        }

        /// `JZ` at 0x006605BD, `JNZ` at 0x00660603: no object, the party, a map or a pin writes nothing.
        #[test]
        fn setiscurrenteffectvalid_0x00660580_writes_nothing_for_no_object_or_one_with_no_event_slot() {
            let (mut w, _) = world();
            if w.get(w.party()).is_none() {
                w.create_party();
            }
            let party = w.party();
            let module = w.module();
            let map = w.add(ObjectType::Map, "m", "m", module, Vec3::ZERO);
            let pin = w.add(ObjectType::MapPatch, "p", "p", module, Vec3::ZERO);
            w.effect_events.valid = Some(true);
            for o in [party, map, pin] {
                with_event(&mut w, o, EVENT_APPLY, vec![applied()]);
                set(&mut w, o, 0);
                assert_eq!(invalid(&w, o), Some(false), "{o}");
            }
            set(&mut w, 9999, 0);
            assert_eq!(w.effect_events.valid, Some(true));
        }

        /// `CMP AL,0x4` at 0x006605E8 (the area's event, +0x3C4), `CMP AL,0x3` at 0x00660601 (the module's, +0x390): an
        /// area's or the module's own effect event has its effect 0 marked as any object's.
        #[test]
        fn setiscurrenteffectvalid_0x00660580_marks_an_areas_and_the_modules_effect() {
            let (mut w, area) = world();
            let module = w.module();
            for o in [area, module] {
                with_event(&mut w, o, EVENT_APPLY, vec![applied()]);
                set(&mut w, o, 0);
                assert_eq!(invalid(&w, o), Some(true), "{o}");
            }
        }

        /// GetIntegerAt (0x0069BDB0) 0, `JZ` at 0x00660632: an effect event with no effect writes nothing.
        #[test]
        fn setiscurrenteffectvalid_0x00660580_writes_nothing_for_an_effect_event_with_no_effect() {
            let (mut w, area) = world();
            let me = creature(&mut w, area);
            with_event(&mut w, me, EVENT_APPLY, Vec::new());
            w.effect_events.valid = Some(true);
            set(&mut w, me, 0);
            assert_eq!(w.effect_events.valid, Some(true));
        }

        /// No raise running (the event handed on later): the effect is marked all the same, and the script's
        /// GetCurrentEffect reads it invalid.
        #[test]
        fn setiscurrenteffectvalid_0x00660580_marks_the_effect_outside_a_raise() {
            let (mut w, area) = world();
            let me = creature(&mut w, area);
            with_event(&mut w, me, EVENT_APPLY, vec![applied()]);
            assert_eq!(w.effect_events.valid, None);
            set(&mut w, me, 0);
            assert_eq!(invalid(&w, me), Some(true));
            let copy = call(&mut w, me, GET_CURRENT_EFFECT, &[]).remove(0);
            assert_eq!(call(&mut w, me, IS_EFFECT_VALID, &[copy]), [I(0)]);
        }

        /// The caller's own event alone: another object's current effect event is left as it was.
        #[test]
        fn setiscurrenteffectvalid_0x00660580_writes_only_the_callers_own_event() {
            let (mut w, area) = world();
            let me = creature(&mut w, area);
            let other = creature(&mut w, area);
            with_event(&mut w, other, EVENT_APPLY, vec![applied()]);
            set(&mut w, me, 0);
            assert_eq!(invalid(&w, other), Some(false));
            with_event(&mut w, me, EVENT_APPLY, vec![applied()]);
            set(&mut w, me, 0);
            assert_eq!((invalid(&w, me), invalid(&w, other)), (Some(true), Some(false)));
        }
    }

    /// `ScriptCommand::GETEFFECTVALID` (0x0065D290): IsEffectValid.
    mod get_effect_valid {
        use super::super::{EFFECT, null_effect};
        use crate::game::effects::EffectData;
        use crate::scripting::commands::names::IS_EFFECT_VALID;
        use crate::scripting::value::Engine;
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Engine as E, Int as I};
        use crate::test_support::{call, world};
        use crate::world::World;
        use crate::world::state::engine_structures::EngineData;

        fn handle(w: &mut World, e: EffectData) -> Value {
            let id = w.keep(EngineData::Effect(e));
            E(Engine { kind: EFFECT, id })
        }

        fn ask(w: &mut World, v: Value) -> Vec<Value> {
            let hero = w.hero();
            call(w, hero, IS_EFFECT_VALID, &[v])
        }

        /// StackPopEngineStructure(3) at 0x0065D2A5, StackPushInteger at 0x0065D2D7: one effect in, one int out.
        #[test]
        fn geteffectvalid_0x0065d290_pops_one_effect_and_pushes_one_int() {
            let (mut w, _) = world();
            let v = handle(
                &mut w,
                EffectData {
                    kind: 1000,
                    ..EffectData::default()
                },
            );
            let out = ask(&mut w, v);
            assert_eq!(out.len(), 1);
            assert!(matches!(out[0], I(_)));
        }

        /// `TEST EAX,EAX / JZ` at 0x0065D2BA: the null effect answers 0.
        #[test]
        fn geteffectvalid_0x0065d290_answers_0_for_the_null_effect() {
            let (mut w, _) = world();
            assert_eq!(ask(&mut w, null_effect()), [I(0)]);
        }

        /// `CMP [EAX+0x24],0` at 0x0065D2C3: type 0 answers 0, even not marked invalid.
        #[test]
        fn geteffectvalid_0x0065d290_answers_0_for_type_0() {
            let (mut w, _) = world();
            let v = handle(&mut w, EffectData::default());
            assert_eq!(ask(&mut w, v), [I(0)]);
        }

        /// `CMP [EAX+0x48],1` at 0x0065D2C9: an effect marked invalid answers 0 whatever its type.
        #[test]
        fn geteffectvalid_0x0065d290_answers_0_for_an_effect_marked_invalid() {
            let (mut w, _) = world();
            let v = handle(
                &mut w,
                EffectData {
                    kind: 1000,
                    invalid: true,
                    ..EffectData::default()
                },
            );
            assert_eq!(ask(&mut w, v), [I(0)]);
        }

        /// 0x0065D2BC: a non-zero type not marked invalid answers 1, a negative type too.
        #[test]
        fn geteffectvalid_0x0065d290_answers_1_for_a_typed_effect_not_marked_invalid() {
            for kind in [1, 1000, -1] {
                let (mut w, _) = world();
                let v = handle(
                    &mut w,
                    EffectData {
                        kind,
                        ..EffectData::default()
                    },
                );
                assert_eq!(ask(&mut w, v), [I(1)], "type {kind}");
            }
        }

        /// The popped copy is only read (and freed at 0x0065D2F6): the kept effect is unchanged and asks again the same.
        #[test]
        fn geteffectvalid_0x0065d290_changes_nothing_and_answers_the_same_again() {
            let (mut w, _) = world();
            let e = EffectData {
                kind: 1000,
                ability: 5,
                ints: vec![3],
                ..EffectData::default()
            };
            let v = handle(&mut w, e.clone());
            assert_eq!(ask(&mut w, v.clone()), [I(1)]);
            assert_eq!(ask(&mut w, v.clone()), [I(1)]);
            let E(Engine { id, .. }) = v else { unreachable!() };
            let Some(EngineData::Effect(kept)) = w.engine(id) else {
                panic!("the effect is still kept");
            };
            assert_eq!(
                (kept.kind, kept.ability, &kept.ints, kept.invalid),
                (e.kind, e.ability, &e.ints, false)
            );
        }
    }

    /// `ScriptCommand::GetEffectValue` (0x00651270): GetEffectInteger, Float, Object and String.
    mod get_effect_value {
        use super::super::{EFFECT, null_effect};
        use crate::game::effects::EffectData;
        use crate::scripting::commands::names::{
            GET_EFFECT_FLOAT, GET_EFFECT_INTEGER, GET_EFFECT_OBJECT, GET_EFFECT_STRING,
        };
        use crate::scripting::value::Engine;
        use crate::scripting::value::OBJECT_INVALID;
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Engine as E, Float as F, Int as I, Object as O};
        use crate::test_support::{call, world};
        use crate::world::World;
        use crate::world::state::engine_structures::EngineData;

        /// An effect holding ints [5, 6], floats [1.5, 2.5], objects [7, 8] and strings ["a", "b"], kept by the world.
        fn effect(w: &mut World) -> Value {
            let e = EffectData {
                kind: 1000,
                ints: vec![5, 6],
                floats: vec![1.5, 2.5],
                objects: vec![7, 8],
                strings: vec!["a".into(), "b".into()],
                ..EffectData::default()
            };
            let id = w.keep(EngineData::Effect(e));
            E(Engine { kind: EFFECT, id })
        }

        fn get(w: &mut World, command: u16, effect: Value, index: i32) -> Vec<Value> {
            let hero = w.hero();
            call(w, hero, command, &[effect, I(index)])
        }

        fn s(v: &str) -> Value {
            Value::String(v.into())
        }

        /// 0x006512B3 then 0x006512D1: the effect is popped first, the index second, and one value is pushed.
        #[test]
        fn get_effect_value_0x00651270_pops_the_effect_then_the_index() {
            let (mut w, _) = world();
            let e = effect(&mut w);
            assert_eq!(get(&mut w, GET_EFFECT_INTEGER, e, 1), [I(6)]);
        }

        /// 0x006512E9: GetEffectInteger on the null effect is -1.
        #[test]
        fn get_effect_value_0x00651270_null_integer_is_minus_one() {
            let (mut w, _) = world();
            for i in [0, 3] {
                assert_eq!(get(&mut w, GET_EFFECT_INTEGER, null_effect(), i), [I(-1)]);
            }
        }

        /// 0x00651323 (0x00AE2E00): GetEffectFloat on the null effect is -1.0.
        #[test]
        fn get_effect_value_0x00651270_null_float_is_minus_one() {
            let (mut w, _) = world();
            assert_eq!(get(&mut w, GET_EFFECT_FLOAT, null_effect(), 0), [F(-1.0)]);
        }

        /// 0x0065136F: GetEffectObject on the null effect is OBJECT_INVALID.
        #[test]
        fn get_effect_value_0x00651270_null_object_is_invalid() {
            let (mut w, _) = world();
            assert_eq!(get(&mut w, GET_EFFECT_OBJECT, null_effect(), 0), [O(OBJECT_INVALID)]);
        }

        /// 0x006513A2: GetEffectString on the null effect is the empty string.
        #[test]
        fn get_effect_value_0x00651270_null_string_is_empty() {
            let (mut w, _) = world();
            assert_eq!(get(&mut w, GET_EFFECT_STRING, null_effect(), 0), [s("")]);
        }

        /// 0x006512F5 (`CDataArrays::GetInteger` 0x00A5A220): the effect's int at the index.
        #[test]
        fn get_effect_value_0x00651270_reads_the_int_at_the_index() {
            let (mut w, _) = world();
            let e = effect(&mut w);
            assert_eq!(get(&mut w, GET_EFFECT_INTEGER, e.clone(), 0), [I(5)]);
            assert_eq!(get(&mut w, GET_EFFECT_INTEGER, e, 1), [I(6)]);
        }

        /// 0x00651336 (`CDataArrays::GetFloat` 0x00A5A250): the effect's float at the index.
        #[test]
        fn get_effect_value_0x00651270_reads_the_float_at_the_index() {
            let (mut w, _) = world();
            let e = effect(&mut w);
            assert_eq!(get(&mut w, GET_EFFECT_FLOAT, e.clone(), 0), [F(1.5)]);
            assert_eq!(get(&mut w, GET_EFFECT_FLOAT, e, 1), [F(2.5)]);
        }

        /// 0x0065137B (`CDataArrays::GetObject` 0x00A5A2B0): the effect's object at the index.
        #[test]
        fn get_effect_value_0x00651270_reads_the_object_at_the_index() {
            let (mut w, _) = world();
            let e = effect(&mut w);
            assert_eq!(get(&mut w, GET_EFFECT_OBJECT, e.clone(), 0), [O(7)]);
            assert_eq!(get(&mut w, GET_EFFECT_OBJECT, e, 1), [O(8)]);
        }

        /// 0x006513BC (`CDataArrays::GetString` 0x00A5A2E0): the effect's string at the index.
        #[test]
        fn get_effect_value_0x00651270_reads_the_string_at_the_index() {
            let (mut w, _) = world();
            let e = effect(&mut w);
            assert_eq!(get(&mut w, GET_EFFECT_STRING, e.clone(), 0), [s("a")]);
            assert_eq!(get(&mut w, GET_EFFECT_STRING, e, 1), [s("b")]);
        }

        /// Past an effect's array each getter's own default, not the null effect's: 0, 0.0 (FLDZ at 0x00A5A279),
        /// OBJECT_INVALID (0x00A5A2D9) and the empty string.
        #[test]
        fn get_effect_value_0x00651270_past_the_end_is_the_getters_default() {
            let (mut w, _) = world();
            let e = effect(&mut w);
            assert_eq!(get(&mut w, GET_EFFECT_INTEGER, e.clone(), 2), [I(0)]);
            assert_eq!(get(&mut w, GET_EFFECT_FLOAT, e.clone(), 2), [F(0.0)]);
            assert_eq!(get(&mut w, GET_EFFECT_OBJECT, e.clone(), 2), [O(OBJECT_INVALID)]);
            assert_eq!(get(&mut w, GET_EFFECT_STRING, e, 9), [s("")]);
        }

        /// The index compared unsigned (JNC at 0x00A5A26C, 0x00A5A2CC): a negative one is past the end.
        #[test]
        fn get_effect_value_0x00651270_a_negative_index_is_past_the_end() {
            let (mut w, _) = world();
            let e = effect(&mut w);
            assert_eq!(get(&mut w, GET_EFFECT_INTEGER, e.clone(), -1), [I(0)]);
            assert_eq!(get(&mut w, GET_EFFECT_FLOAT, e.clone(), -1), [F(0.0)]);
            assert_eq!(get(&mut w, GET_EFFECT_OBJECT, e.clone(), -1), [O(OBJECT_INVALID)]);
            assert_eq!(get(&mut w, GET_EFFECT_STRING, e, -1), [s("")]);
        }

        /// 0x0065140A: the getters read a copy; the kept effect's arrays are unchanged after them.
        #[test]
        fn get_effect_value_0x00651270_leaves_the_effect_as_it_was() {
            let (mut w, _) = world();
            let e = effect(&mut w);
            let E(Engine { id, .. }) = e.clone() else {
                unreachable!()
            };
            let before = match w.engine(id) {
                Some(EngineData::Effect(x)) => x.clone(),
                _ => panic!("kept"),
            };
            for c in [
                GET_EFFECT_INTEGER,
                GET_EFFECT_FLOAT,
                GET_EFFECT_OBJECT,
                GET_EFFECT_STRING,
            ] {
                get(&mut w, c, e.clone(), 0);
                get(&mut w, c, e.clone(), 5);
            }
            match w.engine(id) {
                Some(EngineData::Effect(x)) => assert_eq!(*x, before),
                _ => panic!("kept"),
            }
        }
    }

    /// `ScriptCommand::SetEffectValue` (0x00651430): SetEffectInteger, Float, Object and String.
    mod set_effect_value {
        use super::super::{EFFECT, null_effect};
        use crate::game::effects::EffectData;
        use crate::scripting::commands::names::{
            SET_EFFECT_FLOAT, SET_EFFECT_INTEGER, SET_EFFECT_OBJECT, SET_EFFECT_STRING,
        };
        use crate::scripting::value::Engine;
        use crate::scripting::value::OBJECT_INVALID;
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Engine as E, Float as F, Int as I, Object as O};
        use crate::test_support::{call, world};
        use crate::world::World;
        use crate::world::state::engine_structures::EngineData;

        /// An effect holding ints [5, 6], floats [1.5, 2.5], objects [7, 8] and strings ["a", "b"], kept by the world.
        fn effect(w: &mut World) -> Value {
            let e = EffectData {
                kind: 1000,
                ints: vec![5, 6],
                floats: vec![1.5, 2.5],
                objects: vec![7, 8],
                strings: vec!["a".into(), "b".into()],
                ..EffectData::default()
            };
            let id = w.keep(EngineData::Effect(e));
            E(Engine { kind: EFFECT, id })
        }

        /// The effect a handle stands for.
        fn read(w: &World, v: &Value) -> EffectData {
            let E(Engine { kind: EFFECT, id }) = v else {
                panic!("an effect handle wanted, {v:?} found")
            };
            match w.engine(*id) {
                Some(EngineData::Effect(e)) => e.clone(),
                _ => panic!("no effect kept for {id}"),
            }
        }

        /// The command run on `effect` with `index` and `value`; the one value it pushes.
        fn set(w: &mut World, command: u16, effect: Value, index: i32, value: Value) -> Value {
            let hero = w.hero();
            let mut out = call(w, hero, command, &[effect, I(index), value]);
            assert_eq!(out.len(), 1, "one value pushed");
            out.remove(0)
        }

        fn s(v: &str) -> Value {
            Value::String(v.into())
        }

        /// 0x00651473, 0x0065148B, then the value: the effect, the index, the value, in that order; one effect pushed
        /// back (0x006515CA).
        #[test]
        fn set_effect_value_0x00651430_pops_the_effect_the_index_then_the_value() {
            let (mut w, _) = world();
            let e = effect(&mut w);
            let out = set(&mut w, SET_EFFECT_INTEGER, e, 1, I(9));
            assert_eq!(read(&w, &out).ints, [5, 9]);
        }

        /// 0x006514D1 (`CDataArrays::SetInteger` 0x00A5B710): the int at the index.
        #[test]
        fn set_effect_value_0x00651430_sets_the_int_at_the_index() {
            let (mut w, _) = world();
            let e = effect(&mut w);
            let out = set(&mut w, SET_EFFECT_INTEGER, e, 0, I(-3));
            assert_eq!(read(&w, &out).ints, [-3, 6]);
        }

        /// 0x00651513 (`CDataArrays::SetFloat` 0x00A5B7D0): the float at the index.
        #[test]
        fn set_effect_value_0x00651430_sets_the_float_at_the_index() {
            let (mut w, _) = world();
            let e = effect(&mut w);
            let out = set(&mut w, SET_EFFECT_FLOAT, e, 1, F(4.25));
            assert_eq!(read(&w, &out).floats, [1.5, 4.25]);
        }

        /// 0x0065154A (`CDataArrays::SetObject` 0x00A5B950): the object at the index.
        #[test]
        fn set_effect_value_0x00651430_sets_the_object_at_the_index() {
            let (mut w, _) = world();
            let e = effect(&mut w);
            let out = set(&mut w, SET_EFFECT_OBJECT, e, 0, O(42));
            assert_eq!(read(&w, &out).objects, [42, 8]);
        }

        /// 0x006515A7 (`CDataArrays::SetString` 0x00A5BA10): the string at the index.
        #[test]
        fn set_effect_value_0x00651430_sets_the_string_at_the_index() {
            let (mut w, _) = world();
            let e = effect(&mut w);
            let out = set(&mut w, SET_EFFECT_STRING, e, 1, s("z"));
            assert_eq!(read(&w, &out).strings, ["a", "z"]);
        }

        /// The resize to index + 1 (0x00A5B84F): past the end the array grows, the entries between zeroed, those there kept.
        #[test]
        fn set_effect_value_0x00651430_past_the_end_grows_the_array_with_zeros() {
            let (mut w, _) = world();
            let e = effect(&mut w);
            let out = set(&mut w, SET_EFFECT_INTEGER, e.clone(), 4, I(1));
            assert_eq!(read(&w, &out).ints, [5, 6, 0, 0, 1]);
            let out = set(&mut w, SET_EFFECT_FLOAT, e.clone(), 3, F(1.0));
            assert_eq!(read(&w, &out).floats, [1.5, 2.5, 0.0, 1.0]);
            let out = set(&mut w, SET_EFFECT_OBJECT, e.clone(), 3, O(1));
            assert_eq!(read(&w, &out).objects, [7, 8, OBJECT_INVALID, 1]);
            let out = set(&mut w, SET_EFFECT_STRING, e, 3, s("d"));
            assert_eq!(read(&w, &out).strings, ["a", "b", "", "d"]);
        }

        /// An index inside the array (the JC at 0x00A5B849 skips the resize) replaces that entry alone.
        #[test]
        fn set_effect_value_0x00651430_inside_replaces_one_entry_and_keeps_the_length() {
            let (mut w, _) = world();
            let e = effect(&mut w);
            let out = set(&mut w, SET_EFFECT_OBJECT, e, 1, O(3));
            assert_eq!(read(&w, &out).objects, [7, 3]);
        }

        /// An index of -1: the resize to 0 empties the array; the value goes to the shared default slot (0x00A5B86F).
        #[test]
        fn set_effect_value_0x00651430_minus_one_empties_the_array() {
            let (mut w, _) = world();
            let e = effect(&mut w);
            let out = set(&mut w, SET_EFFECT_INTEGER, e.clone(), -1, I(9));
            assert!(read(&w, &out).ints.is_empty());
            let out = set(&mut w, SET_EFFECT_FLOAT, e.clone(), -1, F(9.0));
            assert!(read(&w, &out).floats.is_empty());
            let out = set(&mut w, SET_EFFECT_OBJECT, e.clone(), -1, O(9));
            assert!(read(&w, &out).objects.is_empty());
            let out = set(&mut w, SET_EFFECT_STRING, e, -1, s("x"));
            assert!(read(&w, &out).strings.is_empty());
        }

        /// The null effect: the value popped, nothing written (the JZ to 0x006515BD), the null pushed back (0x006515CA).
        #[test]
        fn set_effect_value_0x00651430_null_effect_pops_the_value_and_pushes_the_null() {
            let (mut w, _) = world();
            assert_eq!(set(&mut w, SET_EFFECT_INTEGER, null_effect(), 0, I(1)), null_effect());
            assert_eq!(set(&mut w, SET_EFFECT_FLOAT, null_effect(), 0, F(1.0)), null_effect());
            assert_eq!(set(&mut w, SET_EFFECT_OBJECT, null_effect(), 0, O(1)), null_effect());
            assert_eq!(set(&mut w, SET_EFFECT_STRING, null_effect(), 0, s("x")), null_effect());
        }

        /// CopyGameDefinedStructure (0x00674AF0): an effect (type 3) is copied whole into new memory (CGameEffect_copy
        /// 0x00A65130, called at 0x00674C42): a change to the copy leaves the original effect as it was.
        #[test]
        fn copy_game_defined_structure_0x00674af0_copies_an_effect_apart_from_the_original() {
            let (mut w, _) = world();
            let e = effect(&mut w);
            let before = read(&w, &e);
            let out = set(&mut w, SET_EFFECT_INTEGER, e.clone(), 0, I(42));
            assert_eq!(read(&w, &out).ints, [42, 6]);
            assert_eq!(read(&w, &e), before);
            assert_eq!(read(&w, &e).ints, [5, 6]);
        }

        /// Each command writes its own array alone.
        #[test]
        fn set_effect_value_0x00651430_writes_only_its_own_array() {
            let (mut w, _) = world();
            let e = effect(&mut w);
            let before = read(&w, &e);
            let out = set(&mut w, SET_EFFECT_INTEGER, e.clone(), 0, I(0));
            let out = read(&w, &out);
            assert_eq!(
                (&out.floats, &out.objects, &out.strings),
                (&before.floats, &before.objects, &before.strings)
            );
            let out = set(&mut w, SET_EFFECT_FLOAT, e.clone(), 0, F(0.0));
            let out = read(&w, &out);
            assert_eq!(
                (&out.ints, &out.objects, &out.strings),
                (&before.ints, &before.objects, &before.strings)
            );
            let out = set(&mut w, SET_EFFECT_OBJECT, e.clone(), 0, O(0));
            let out = read(&w, &out);
            assert_eq!(
                (&out.ints, &out.floats, &out.strings),
                (&before.ints, &before.floats, &before.strings)
            );
            let out = set(&mut w, SET_EFFECT_STRING, e, 0, s(""));
            let out = read(&w, &out);
            assert_eq!(
                (&out.ints, &out.floats, &out.objects),
                (&before.ints, &before.floats, &before.objects)
            );
        }

        /// The exe writes StackPopEngineStructure's copy and pushes that: the handle given still reads as it was.
        #[test]
        fn set_effect_value_0x00651430_leaves_the_given_effect_as_it_was() {
            let (mut w, _) = world();
            let e = effect(&mut w);
            let before = read(&w, &e);
            let out = set(&mut w, SET_EFFECT_INTEGER, e.clone(), 0, I(77));
            assert_eq!(read(&w, &e), before);
            assert_eq!(read(&w, &out).ints, [77, 6]);
        }
    }

    /// `ScriptCommand::GETLOCALEFFECT` (0x00657670).
    mod get_local_effect {
        use super::super::{EFFECT, null_effect};
        use crate::game::effects::EffectData;
        use crate::math::Vec3;
        use crate::scripting::commands::names::{
            GET_EFFECT_CREATOR, GET_EFFECT_ID, GET_EFFECT_TYPE, GET_LOCAL_EFFECT, IS_EFFECT_VALID, SET_EFFECT_INTEGER,
        };
        use crate::scripting::value::Engine;
        use crate::scripting::value::OBJECT_INVALID;
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Engine as E, Int as I, Object as O};
        use crate::test_support::{call, world};
        use crate::world::World;
        use crate::world::state::engine_structures::EngineData;
        use crate::world::state::object::ObjectType;

        /// A stored effect: type 1000, id 7, creator 5, ints [3].
        fn stored() -> EffectData {
            EffectData {
                id: 7,
                kind: 1000,
                creator: 5,
                ints: vec![3],
                ..EffectData::default()
            }
        }

        fn set_local(w: &mut World, o: u32, name: &str, e: EffectData) {
            w.get_mut(o).unwrap().locals.effects.insert(name.into(), e);
        }

        /// GetLocalEffect(object, name): the one value pushed.
        fn get(w: &mut World, object: u32, name: &str) -> Value {
            let hero = w.hero();
            let mut out = call(w, hero, GET_LOCAL_EFFECT, &[O(object), Value::String(name.into())]);
            assert_eq!(out.len(), 1, "one effect pushed");
            out.remove(0)
        }

        fn read(w: &World, v: &Value) -> EffectData {
            let E(Engine { kind: EFFECT, id }) = v else {
                panic!("an effect handle wanted, {v:?} found")
            };
            match w.engine(*id) {
                Some(EngineData::Effect(e)) => e.clone(),
                _ => panic!("no effect kept for {id}"),
            }
        }

        fn ask(w: &mut World, command: u16, v: Value) -> Value {
            let hero = w.hero();
            call(w, hero, command, &[v]).remove(0)
        }

        /// 0x006576BE then 0x006576E9: the object popped, then the name; one effect pushed (0x0065779D).
        #[test]
        fn get_local_effect_0x00657670_pops_the_object_then_the_name() {
            let (mut w, area) = world();
            let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            set_local(&mut w, c, "E", stored());
            let v = get(&mut w, c, "E");
            assert_eq!(read(&w, &v), stored());
        }

        /// No object of that id (`JZ` at 0x00657721): the null effect, which reads as not valid, type -1, creator invalid.
        #[test]
        fn get_local_effect_0x00657670_no_object_pushes_the_null_effect() {
            let (mut w, _) = world();
            let unknown = 0x7654_3210;
            assert!(w.get(unknown).is_none());
            let v = get(&mut w, unknown, "E");
            assert_eq!(v, null_effect());
            assert_eq!(ask(&mut w, IS_EFFECT_VALID, v.clone()), I(0));
            assert_eq!(ask(&mut w, GET_EFFECT_TYPE, v.clone()), I(-1));
            assert_eq!(ask(&mut w, GET_EFFECT_CREATOR, v), O(OBJECT_INVALID));
        }

        /// The party, a world map and a pin are neither an area nor the module and their slot +0x18 cast answers null (`JZ`
        /// at 0x00657755): no variable table, so the null effect, whatever is held under the name.
        #[test]
        fn get_local_effect_0x00657670_an_object_with_no_table_pushes_the_null_effect() {
            let (mut w, area) = world();
            for kind in [ObjectType::Party, ObjectType::Map, ObjectType::MapPatch] {
                let o = w.add(kind, "o", "o", area, Vec3::ZERO);
                set_local(&mut w, o, "E", stored());
                assert_eq!(get(&mut w, o, "E"), null_effect(), "{kind:?}: a held name");
                assert_eq!(get(&mut w, o, "NONE"), null_effect(), "{kind:?}: no such name");
            }
        }

        /// A stored effect variable: a copy of it (`CGameEffect_copy` 0x00A65130), type, id, creator and arrays as stored.
        #[test]
        fn get_local_effect_0x00657670_pushes_a_copy_of_the_stored_effect() {
            let (mut w, area) = world();
            let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            set_local(&mut w, c, "E", stored());
            let v = get(&mut w, c, "E");
            assert_eq!(ask(&mut w, GET_EFFECT_TYPE, v.clone()), I(1000));
            assert_eq!(ask(&mut w, GET_EFFECT_ID, v.clone()), I(7));
            assert_eq!(ask(&mut w, GET_EFFECT_CREATOR, v.clone()), O(5));
            assert_eq!(read(&w, &v).ints, [3]);
        }

        /// No variable of that name: a new `CGameEffect(0)` (0x0070328B), type 0, id 0 (no id taken, `JZ` at 0x00A6531F),
        /// its creator -1 (0x00A652FD); not null, so IsEffectValid 0 and GetEffectType 0.
        #[test]
        fn get_local_effect_0x00657670_no_variable_is_a_new_type_zero_effect() {
            let (mut w, area) = world();
            let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let last = w.effect_events.last_id;
            let v = get(&mut w, c, "NONE");
            assert_ne!(v, null_effect());
            assert_eq!(ask(&mut w, IS_EFFECT_VALID, v.clone()), I(0));
            assert_eq!(ask(&mut w, GET_EFFECT_TYPE, v.clone()), I(0));
            assert_eq!(ask(&mut w, GET_EFFECT_ID, v.clone()), I(0));
            assert_eq!(ask(&mut w, GET_EFFECT_CREATOR, v), O(OBJECT_INVALID));
            assert_eq!(w.effect_events.last_id, last, "no effect id taken");
        }

        /// The copy (`CGameEffect_copy` 0x00A65130 at 0x00703263) takes every field: id, type, duration type and length,
        /// creator, ability, flags, animation and the int, float, object, string and engine lists.
        #[test]
        fn get_local_effect_0x00657670_copies_every_field() {
            let (mut w, area) = world();
            let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let mut full = EffectData {
                id: 11,
                kind: 1002,
                creator: c,
                ability: 300,
                duration_type: 2,
                duration: 4.5,
                flags: 6,
                animation: 12,
                ints: vec![1, 2],
                floats: vec![0.5],
                objects: vec![area],
                strings: vec!["s".into()],
                ..EffectData::default()
            };
            full.engine.ints = vec![0, 0, 8];
            set_local(&mut w, c, "E", full.clone());
            let v = get(&mut w, c, "E");
            assert_eq!(read(&w, &v), full);
        }

        /// FindVariable asks type 10 (0x00703238): a local of the same name of another type is not an effect, so the new
        /// type-0 effect is answered as for a missing name.
        #[test]
        fn get_local_effect_0x00657670_reads_effect_variables_alone() {
            let (mut w, area) = world();
            let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let l = &mut w.get_mut(c).unwrap().locals;
            l.ints.declare("I".into(), 9);
            l.floats.insert("F".to_owned(), 3.0);
            l.strings.insert("S".to_owned(), "5".to_owned());
            l.objects.insert("O".to_owned(), area);
            for name in ["I", "F", "S", "O"] {
                let v = get(&mut w, c, name);
                assert_ne!(v, null_effect(), "{name}");
                let e = read(&w, &v);
                assert_eq!((e.kind, e.id, e.creator), (0, 0, OBJECT_INVALID), "{name}");
            }
        }

        /// The pushed effect is a copy: a SetEffectInteger on it leaves the variable, which reads back as stored.
        #[test]
        fn get_local_effect_0x00657670_the_copy_leaves_the_variable() {
            let (mut w, area) = world();
            let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            set_local(&mut w, c, "E", stored());
            let v = get(&mut w, c, "E");
            let hero = w.hero();
            call(&mut w, hero, SET_EFFECT_INTEGER, &[v, I(0), I(99)]);
            assert_eq!(w.get(c).unwrap().locals.effects["E"], stored());
            let again = get(&mut w, c, "E");
            assert_eq!(read(&w, &again).ints, [3]);
        }

        /// Each object its own table: a name set on one is not found on another.
        #[test]
        fn get_local_effect_0x00657670_variables_are_per_object() {
            let (mut w, area) = world();
            let a = w.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
            let b = w.add(ObjectType::Creature, "b", "b", area, Vec3::ZERO);
            set_local(&mut w, a, "E", stored());
            let v = get(&mut w, b, "E");
            assert_eq!(read(&w, &v).kind, 0);
        }

        /// An area (type 4, +0x260 at 0x00657733) and the module (type 3, +0x394 at 0x00657746) have their own tables.
        #[test]
        fn get_local_effect_0x00657670_reads_an_areas_and_the_modules_own() {
            let (mut w, area) = world();
            let module = w.module();
            set_local(&mut w, area, "E", stored());
            let in_module = EffectData { id: 8, ..stored() };
            set_local(&mut w, module, "E", in_module.clone());
            let v = get(&mut w, area, "E");
            assert_eq!(read(&w, &v), stored());
            let v = get(&mut w, module, "E");
            assert_eq!(read(&w, &v), in_module);
        }
    }

    /// `ScriptCommand::SETLOCALEFFECT` (0x00657800).
    mod set_local_effect {
        use super::super::EFFECT;
        use crate::game::effects::EffectData;
        use crate::math::Vec3;
        use crate::scripting::commands::Functions;
        use crate::scripting::commands::names::{GET_LOCAL_EFFECT, SET_EFFECT_INTEGER, SET_LOCAL_EFFECT};
        use crate::scripting::machine::{Machine, Op, Script};
        use crate::scripting::value::Engine;
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Engine as E, Int as I, Object as O};
        use crate::test_support::{call, world};
        use crate::world::World;
        use crate::world::state::engine_structures::EngineData;
        use crate::world::state::object::ObjectType;

        /// Game data whose objects' locals are declared first (`Data::locals_declared_first`), as the host's are.
        struct Declared;

        impl crate::world::game::Data for Declared {
            fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
                None
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                None
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
            fn locals_declared_first(&self) -> bool {
                true
            }
        }

        /// An effect: type 1000, id 7, creator 5, ints [3].
        fn effect() -> EffectData {
            EffectData {
                id: 7,
                kind: 1000,
                creator: 5,
                ints: vec![3],
                ..EffectData::default()
            }
        }

        fn handle(w: &mut World, e: EffectData) -> Value {
            let id = w.keep(EngineData::Effect(e));
            E(Engine { kind: EFFECT, id })
        }

        fn read(w: &World, v: &Value) -> EffectData {
            let E(Engine { kind: EFFECT, id }) = v else {
                panic!("an effect handle wanted, {v:?} found")
            };
            match w.engine(*id) {
                Some(EngineData::Effect(e)) => e.clone(),
                _ => panic!("no effect kept for {id}"),
            }
        }

        /// SetLocalEffect(object, name, effect) run with `data`, a 7 pushed under its arguments: the stack left.
        fn set(
            w: &mut World,
            object: u32,
            name: &str,
            effect: &Value,
            data: Option<&dyn crate::world::game::Data>,
        ) -> Vec<Value> {
            let ops = vec![
                Op::Const(I(7)),
                Op::Const(effect.clone()),
                Op::Const(Value::String(name.into())),
                Op::Const(O(object)),
                Op::Action {
                    command: SET_LOCAL_EFFECT,
                    args: 3,
                },
                Op::Retn,
            ];
            let script = std::sync::Arc::new(Script::assemble("test", ops));
            let mut m = Machine::default();
            m.caller = w.hero();
            let mut f = Functions::new(w);
            f.data = data;
            m.run(&script, &mut f).unwrap();
            m.stack().to_vec()
        }

        fn get(w: &mut World, object: u32, name: &str) -> EffectData {
            let hero = w.hero();
            let v = call(w, hero, GET_LOCAL_EFFECT, &[O(object), Value::String(name.into())]).remove(0);
            read(w, &v)
        }

        /// 0x0065784B, 0x00657876, 0x006578A7: the object, the name, then the effect popped; nothing pushed, the 7 under
        /// them left as it was.
        #[test]
        fn set_local_effect_0x00657800_pops_object_name_effect_and_pushes_nothing() {
            let (mut w, area) = world();
            let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let e = handle(&mut w, effect());
            assert_eq!(set(&mut w, c, "E", &e, None), [I(7)]);
            assert_eq!(w.get(c).unwrap().locals.effects["E"], effect());
        }

        /// An id `GetGameObjectById` (0x005D5840) does not find (`JZ` at 0x006578C4): nothing stored on any object.
        #[test]
        fn set_local_effect_0x00657800_an_id_not_found_stores_nothing() {
            let (mut w, area) = world();
            w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let unknown = 0x0012_3456;
            assert!(w.get(unknown).is_none());
            let e = handle(&mut w, effect());
            assert_eq!(set(&mut w, unknown, "E", &e, None), [I(7)]);
            assert!(w.get(unknown).is_none());
            for id in w.ids() {
                assert!(w.get(id).unwrap().locals.effects.is_empty(), "{id}");
            }
        }

        /// The party, a world map and a pin (slot +0x18 null, `JZ` at 0x006578F6) keep nothing, even under a held name;
        /// an area (type 4, +0x260), the module (type 3, +0x394) and a creature (+0x2E0) keep the effect.
        #[test]
        fn set_local_effect_0x00657800_only_objects_with_a_table_keep_it() {
            let (mut w, area) = world();
            let e = handle(&mut w, effect());
            for kind in [ObjectType::Party, ObjectType::Map, ObjectType::MapPatch] {
                let o = w.add(kind, "o", "o", area, Vec3::ZERO);
                w.get_mut(o)
                    .unwrap()
                    .locals
                    .effects
                    .insert("E".into(), EffectData::default());
                set(&mut w, o, "E", &e, Some(&Declared));
                set(&mut w, o, "OTHER", &e, None);
                let locals = &w.get(o).unwrap().locals.effects;
                assert_eq!(locals["E"], EffectData::default(), "{kind:?}");
                assert!(!locals.contains_key("OTHER"), "{kind:?}");
            }
            let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let module = w.module();
            for o in [area, module, c] {
                set(&mut w, o, "E", &e, None);
                assert_eq!(get(&mut w, o, "E"), effect(), "{o}");
            }
        }

        /// Create 0 (`PUSH 0x0` at 0x0065792D) to `FindOrCreateVariable` (0x00703BF0): with the locals declared first, an
        /// undeclared name is left alone and a declared one written; set again, the new value replaces the old
        /// (`operator=` 0x007023D0). The changed byte (0x00704142) is not kept: a save writes no effect variable
        /// (`Locals`, `GetSaveLabelForType` 0x007024A0).
        #[test]
        fn set_local_effect_0x00657800_writes_only_a_declared_name() {
            let (mut w, area) = world();
            let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            w.get_mut(c)
                .unwrap()
                .locals
                .effects
                .insert("KNOWN".into(), EffectData::default());
            let e = handle(&mut w, effect());
            set(&mut w, c, "NEW", &e, Some(&Declared));
            set(&mut w, c, "KNOWN", &e, Some(&Declared));
            let locals = &w.get(c).unwrap().locals.effects;
            assert!(!locals.contains_key("NEW"));
            assert_eq!(locals["KNOWN"], effect());
            let second = EffectData { id: 8, ..effect() };
            let e2 = handle(&mut w, second.clone());
            set(&mut w, c, "KNOWN", &e2, Some(&Declared));
            assert_eq!(w.get(c).unwrap().locals.effects["KNOWN"], second);
        }

        /// A copy is stored (`CGameEffect_copy` 0x00A65130): a SetEffectInteger on the script's effect after the set
        /// leaves the variable, which GetLocalEffect reads back as it was set.
        #[test]
        fn set_local_effect_0x00657800_stores_a_copy() {
            let (mut w, area) = world();
            let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let e = handle(&mut w, effect());
            set(&mut w, c, "E", &e, None);
            let hero = w.hero();
            call(&mut w, hero, SET_EFFECT_INTEGER, &[e, I(0), I(99)]);
            assert_eq!(get(&mut w, c, "E").ints, [3]);
        }

        /// ForScript_SetLocalEffect (0x007040C0): the copy (`CGameEffect_copy` 0x00A65130 at 0x00704120) keeps every
        /// field, read back whole by GetLocalEffect.
        #[test]
        fn set_local_effect_0x007040c0_stores_every_field() {
            let (mut w, area) = world();
            let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let mut full = EffectData {
                id: 11,
                kind: 1002,
                creator: c,
                ability: 300,
                duration_type: 2,
                duration: 4.5,
                flags: 6,
                animation: 12,
                ints: vec![1, 2],
                floats: vec![0.5],
                objects: vec![area],
                strings: vec!["s".into()],
                ..EffectData::default()
            };
            full.engine.ints = vec![0, 0, 8];
            let e = handle(&mut w, full.clone());
            set(&mut w, c, "E", &e, None);
            assert_eq!(w.get(c).unwrap().locals.effects["E"], full);
            assert_eq!(get(&mut w, c, "E"), full);
        }

        /// ForScript_SetLocalEffect (0x007040C0): over an effect already held, `operator=` (0x007023D0 at 0x00704136)
        /// copies every field, so nothing of the old effect is left, its lists neither.
        #[test]
        fn set_local_effect_0x007040c0_replaces_a_held_effect_whole() {
            let (mut w, area) = world();
            let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let old = EffectData {
                ability: 9,
                floats: vec![1.0, 2.0],
                strings: vec!["old".into()],
                ..effect()
            };
            let first = handle(&mut w, old);
            set(&mut w, c, "E", &first, None);
            let new = EffectData {
                id: 20,
                kind: 1001,
                ..EffectData::default()
            };
            let second = handle(&mut w, new.clone());
            set(&mut w, c, "E", &second, None);
            assert_eq!(get(&mut w, c, "E"), new);
        }

        /// ForScript_SetLocalEffect (0x007040C0): without the locals declared first, FindOrCreateVariable (0x00703BF0)
        /// makes a new name, and the effect is stored under it.
        #[test]
        fn set_local_effect_0x007040c0_makes_a_new_name_when_not_declared_first() {
            let (mut w, area) = world();
            let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            assert!(w.get(c).unwrap().locals.effects.is_empty());
            let e = handle(&mut w, effect());
            set(&mut w, c, "NEW", &e, None);
            assert_eq!(w.get(c).unwrap().locals.effects["NEW"], effect());
        }

        /// ForScript_SetLocalEffect (0x007040C0): the effect table alone (type 10, `PUSH 0xa` at 0x007040EA). An int of
        /// the same name is no declared effect, so with the locals declared first nothing is stored, and the int stays.
        #[test]
        fn set_local_effect_0x007040c0_writes_the_effect_table_alone() {
            let (mut w, area) = world();
            let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            w.get_mut(c).unwrap().locals.ints.declare("E".into(), 9);
            let e = handle(&mut w, effect());
            set(&mut w, c, "E", &e, Some(&Declared));
            let hero = w.hero();
            assert!(!w.get(c).unwrap().locals.effects.contains_key("E"));
            assert_eq!(
                call(
                    &mut w,
                    hero,
                    crate::scripting::commands::names::GET_LOCAL_INT,
                    &[O(c), Value::String("E".into())]
                ),
                [I(9)]
            );
        }
    }

    /// `ScriptCommand::GetEffectProperty` (0x0065C270), the handler of the seven effect getters.
    mod get_effect_property {
        use super::super::{EFFECT, null_effect};
        use crate::game::effects::EffectData;
        use crate::scripting::commands::names::{
            GET_EFFECT_ABILITY_ID, GET_EFFECT_ANIMATION, GET_EFFECT_CREATOR, GET_EFFECT_DURATION_TYPE,
            GET_EFFECT_FLAGS, GET_EFFECT_ID, GET_EFFECT_TYPE,
        };
        use crate::scripting::value::Engine;
        use crate::scripting::value::OBJECT_INVALID;
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Engine as E, Int as I, Object as O};
        use crate::test_support::{call, world};
        use crate::world::World;
        use crate::world::state::engine_structures::EngineData;

        /// The seven getters the handler serves.
        const GETTERS: [u16; 7] = [
            GET_EFFECT_TYPE,
            GET_EFFECT_FLAGS,
            GET_EFFECT_ANIMATION,
            GET_EFFECT_DURATION_TYPE,
            GET_EFFECT_CREATOR,
            GET_EFFECT_ID,
            GET_EFFECT_ABILITY_ID,
        ];

        /// An effect each of whose fields holds its own value.
        fn effect() -> EffectData {
            EffectData {
                kind: 11,
                flags: 22,
                animation: 33,
                duration_type: 2,
                creator: 55,
                id: 66,
                ability: 77,
                ..EffectData::default()
            }
        }

        fn handle(w: &mut World, e: EffectData) -> Value {
            let id = w.keep(EngineData::Effect(e));
            E(Engine { kind: EFFECT, id })
        }

        /// The getter run on `v`: the whole stack it leaves.
        fn ask(w: &mut World, command: u16, v: Value) -> Vec<Value> {
            let hero = w.hero();
            call(w, hero, command, &[v])
        }

        /// 0x0065C27D: the effect popped, one value pushed, for each getter.
        #[test]
        fn get_effect_property_0x0065c270_pops_the_effect_and_pushes_one_value() {
            let (mut w, _) = world();
            for command in GETTERS {
                let v = handle(&mut w, effect());
                assert_eq!(ask(&mut w, command, v).len(), 1, "{command}");
            }
        }

        /// The jump table at 0x0065C2B0: type +0x24, flags +0x3C, animation +0x34, duration type +0x28, creator +0x40,
        /// id +0x20, ability +0x44, each getter its own.
        #[test]
        fn get_effect_property_0x0065c270_each_getter_reads_its_own_field() {
            let (mut w, _) = world();
            let want = [
                (GET_EFFECT_TYPE, I(11)),
                (GET_EFFECT_FLAGS, I(22)),
                (GET_EFFECT_ANIMATION, I(33)),
                (GET_EFFECT_DURATION_TYPE, I(2)),
                (GET_EFFECT_CREATOR, O(55)),
                (GET_EFFECT_ID, I(66)),
                (GET_EFFECT_ABILITY_ID, I(77)),
            ];
            for (command, value) in want {
                let v = handle(&mut w, effect());
                assert_eq!(ask(&mut w, command, v), [value], "{command}");
            }
        }

        /// `CMP ESI,0x264` at 0x0065C2E2: GetEffectCreator alone pushes an object (0x0065C2FE), the rest an int (0x0065C2EC).
        #[test]
        fn get_effect_property_0x0065c270_only_the_creator_is_an_object() {
            let (mut w, _) = world();
            for command in GETTERS {
                let v = handle(&mut w, effect());
                let out = ask(&mut w, command, v);
                if command == GET_EFFECT_CREATOR {
                    assert!(matches!(out[0], O(_)), "{command}: {out:?}");
                } else {
                    assert!(matches!(out[0], I(_)), "{command}: {out:?}");
                }
            }
        }

        /// A null effect (`JZ` at 0x0065C29C) pushes the `OR EAX,-1` default (0x0065C292): -1, OBJECT_INVALID for the creator.
        #[test]
        fn get_effect_property_0x0065c270_a_null_effect_gives_minus_one() {
            let (mut w, _) = world();
            for command in GETTERS {
                let want = if command == GET_EFFECT_CREATOR {
                    O(OBJECT_INVALID)
                } else {
                    I(-1)
                };
                assert_eq!(ask(&mut w, command, null_effect()), [want], "{command}");
            }
        }
    }

    /// `ScriptCommand::EFFECT` (0x0065C460).
    mod effect_command {
        use super::super::{EFFECT, EFFECT_COMMAND};
        use crate::game::combat::aoe::AoeData;
        use crate::game::effects::EffectData;
        use crate::math::Vec3;
        use crate::scripting::commands::names::{GET_EFFECT_CREATOR, IS_EFFECT_VALID};
        use crate::scripting::value::Engine;
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Engine as E, Int as I, Object as O};
        use crate::test_support::{call, world};
        use crate::world::World;
        use crate::world::state::engine_structures::EngineData;
        use crate::world::state::object::ObjectType;

        fn read(w: &World, v: &Value) -> EffectData {
            let E(Engine { kind: EFFECT, id }) = v else {
                panic!("an effect handle wanted, {v:?} found")
            };
            match w.engine(*id) {
                Some(EngineData::Effect(e)) => e.clone(),
                _ => panic!("no effect kept for {id}"),
            }
        }

        /// Effect(kind) run as `caller`: the whole stack it leaves.
        fn effect(w: &mut World, caller: u32, kind: i32) -> Vec<Value> {
            call(w, caller, EFFECT_COMMAND, &[I(kind)])
        }

        /// 0x0065C49A, 0x0065C4DD, 0x0065C52F: the type popped, one effect of that type pushed.
        #[test]
        fn effect_0x0065c460_pops_the_type_and_pushes_one_effect_of_it() {
            let (mut w, _) = world();
            let hero = w.hero();
            let out = effect(&mut w, hero, 1013);
            assert_eq!(out.len(), 1);
            assert_eq!(read(&w, &out[0]).kind, 1013);
        }

        /// The constructor (0x00A652A0): a non-zero type takes the next id, so two in a row are consecutive; type 0 takes
        /// none, its id 0 and the counter left.
        #[test]
        fn effect_0x0065c460_a_typed_effect_takes_the_next_id_type_zero_none() {
            let (mut w, _) = world();
            let hero = w.hero();
            let a = effect(&mut w, hero, 1).remove(0);
            let b = effect(&mut w, hero, 2).remove(0);
            let (a, b) = (read(&w, &a).id, read(&w, &b).id);
            assert_eq!(b, a + 1);
            let last = w.effect_events.last_id;
            let z = effect(&mut w, hero, 0).remove(0);
            assert_eq!(read(&w, &z).id, 0);
            assert_eq!(w.effect_events.last_id, last);
        }

        /// SetCreatorFromObjectId (0x0079F410): an area of effect as caller makes its own creator (+0x4AC) the effect's;
        /// an area or the module (GetObjectById 0x005D5BE0 null) is the creator itself.
        #[test]
        fn effect_0x0065c460_an_area_of_effect_stands_for_its_creator() {
            let (mut w, area) = world();
            let hero = w.hero();
            let aoe = w.add(ObjectType::AreaOfEffect, "aoe", "aoe", area, Vec3::ZERO);
            w.get_mut(aoe).unwrap().aoe = Some(AoeData {
                creator: hero,
                ..AoeData::default()
            });
            let e = effect(&mut w, aoe, 1).remove(0);
            assert_eq!(call(&mut w, hero, GET_EFFECT_CREATOR, &[e]), [O(hero)]);
            let module = w.module();
            for caller in [area, module] {
                let e = effect(&mut w, caller, 1).remove(0);
                assert_eq!(call(&mut w, hero, GET_EFFECT_CREATOR, &[e]), [O(caller)], "{caller}");
            }
        }

        /// The new effect is valid for a non-zero type alone (IsEffectValid 0x0065D290), and nothing else is set: no
        /// duration type, ability or arguments.
        #[test]
        fn effect_0x0065c460_valid_for_a_non_zero_type_alone_nothing_else_set() {
            let (mut w, _) = world();
            let hero = w.hero();
            let zero = effect(&mut w, hero, 0).remove(0);
            assert_eq!(call(&mut w, hero, IS_EFFECT_VALID, &[zero]), [I(0)]);
            let typed = effect(&mut w, hero, 1013).remove(0);
            assert_eq!(
                call(&mut w, hero, IS_EFFECT_VALID, std::slice::from_ref(&typed)),
                [I(1)]
            );
            let e = read(&w, &typed);
            assert_eq!((e.duration_type, e.ability), (0, 0));
            assert!(e.ints.is_empty() && e.floats.is_empty() && e.objects.is_empty() && e.strings.is_empty());
        }
    }

    /// `ScriptCommand::SetEffectProperty` (0x0065C360), the handler of the four effect setters.
    mod set_effect_property {
        use super::super::{EFFECT, null_effect};
        use crate::game::effects::EffectData;
        use crate::scripting::commands::names::{
            GET_EFFECT_CREATOR, SET_EFFECT_ABILITY_ID, SET_EFFECT_ANIMATION, SET_EFFECT_CREATOR, SET_EFFECT_FLAGS,
        };
        use crate::scripting::value::Engine;
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Engine as E, Int as I, Object as O};
        use crate::test_support::{call, world};
        use crate::world::World;
        use crate::world::state::engine_structures::EngineData;

        /// An effect each of whose fields holds its own value.
        fn effect() -> EffectData {
            EffectData {
                kind: 11,
                flags: 22,
                animation: 33,
                duration_type: 2,
                creator: 55,
                id: 66,
                ability: 77,
                ints: vec![1],
                ..EffectData::default()
            }
        }

        fn handle(w: &mut World, e: EffectData) -> Value {
            let id = w.keep(EngineData::Effect(e));
            E(Engine { kind: EFFECT, id })
        }

        fn read(w: &World, v: &Value) -> EffectData {
            let E(Engine { kind: EFFECT, id }) = v else {
                panic!("an effect handle wanted, {v:?} found")
            };
            match w.engine(*id) {
                Some(EngineData::Effect(e)) => e.clone(),
                _ => panic!("no effect kept for {id}"),
            }
        }

        /// The setter run on `effect` with `value`: the whole stack it leaves.
        fn set(w: &mut World, command: u16, effect: Value, value: Value) -> Vec<Value> {
            let hero = w.hero();
            call(w, hero, command, &[effect, value])
        }

        /// 0x0065C36F then 0x0065C3BB / 0x0065C39B: the effect popped, then the value (an object for SetEffectCreator, an
        /// int for the rest); one effect pushed (0x0065C415).
        #[test]
        fn set_effect_property_0x0065c360_pops_effect_then_value_and_pushes_one_effect() {
            let (mut w, _) = world();
            for (command, value) in [
                (SET_EFFECT_FLAGS, I(1)),
                (SET_EFFECT_ANIMATION, I(2)),
                (SET_EFFECT_CREATOR, O(3)),
                (SET_EFFECT_ABILITY_ID, I(4)),
            ] {
                let e = handle(&mut w, effect());
                let out = set(&mut w, command, e, value);
                assert_eq!(out.len(), 1, "{command}");
                assert!(matches!(out[0], E(Engine { kind: EFFECT, .. })), "{command}: {out:?}");
            }
        }

        /// The jump table at 0x0065C3EC: flags +0x3C, animation +0x34, creator +0x40 (SetCreator 0x00A65250), ability +0x44;
        /// every other field as it was.
        #[test]
        fn set_effect_property_0x0065c360_each_setter_writes_its_own_field() {
            let (mut w, _) = world();
            let cases: [(u16, Value, EffectData); 4] = [
                (SET_EFFECT_FLAGS, I(101), EffectData { flags: 101, ..effect() }),
                (
                    SET_EFFECT_ANIMATION,
                    I(102),
                    EffectData {
                        animation: 102,
                        ..effect()
                    },
                ),
                (
                    SET_EFFECT_CREATOR,
                    O(103),
                    EffectData {
                        creator: 103,
                        ..effect()
                    },
                ),
                (
                    SET_EFFECT_ABILITY_ID,
                    I(104),
                    EffectData {
                        ability: 104,
                        ..effect()
                    },
                ),
            ];
            for (command, value, want) in cases {
                let e = handle(&mut w, effect());
                let out = set(&mut w, command, e, value);
                assert_eq!(read(&w, &out[0]), want, "{command}");
            }
        }

        /// StackPushEngineStructure (0x0065C415) pushes a copy: the handle given still reads its old creator, the one
        /// pushed the new, through GetEffectCreator.
        #[test]
        fn set_effect_property_0x0065c360_pushes_a_copy() {
            let (mut w, _) = world();
            let e = handle(&mut w, effect());
            let out = set(&mut w, SET_EFFECT_CREATOR, e.clone(), O(9)).remove(0);
            let hero = w.hero();
            assert_eq!(
                call(&mut w, hero, GET_EFFECT_CREATOR, std::slice::from_ref(&e)),
                [O(55)]
            );
            assert_eq!(call(&mut w, hero, GET_EFFECT_CREATOR, &[out]), [O(9)]);
            assert_eq!(read(&w, &e), effect());
        }

        /// A null effect (`JZ` at 0x0065C3D8): the value popped all the same, nothing written, the null pushed back.
        #[test]
        fn set_effect_property_0x0065c360_a_null_effect_pushes_the_null_back() {
            let (mut w, _) = world();
            for (command, value) in [
                (SET_EFFECT_FLAGS, I(1)),
                (SET_EFFECT_ANIMATION, I(2)),
                (SET_EFFECT_CREATOR, O(3)),
                (SET_EFFECT_ABILITY_ID, I(4)),
            ] {
                assert_eq!(set(&mut w, command, null_effect(), value), [null_effect()], "{command}");
            }
        }

        /// No test between the pop and the store: a negative ability or flags, and a creator naming no object, are kept.
        #[test]
        fn set_effect_property_0x0065c360_writes_any_value_unchecked() {
            let (mut w, _) = world();
            let unknown = 0x0012_3456;
            assert!(w.get(unknown).is_none());
            let e = handle(&mut w, effect());
            let out = set(&mut w, SET_EFFECT_ABILITY_ID, e, I(-5)).remove(0);
            assert_eq!(read(&w, &out).ability, -5);
            let e = handle(&mut w, effect());
            let out = set(&mut w, SET_EFFECT_FLAGS, e, I(-1)).remove(0);
            assert_eq!(read(&w, &out).flags, -1);
            let e = handle(&mut w, effect());
            let out = set(&mut w, SET_EFFECT_CREATOR, e, O(unknown)).remove(0);
            assert_eq!(read(&w, &out).creator, unknown);
        }
    }

    mod remove_effects_by_parameters {
        use crate::math::Vec3;
        /// The command's creator argument of -1 (`CMP EAX,-1` at 0x00673A5C) is the only one that adds no `CreatorIs`.
        const NO_CREATOR: u32 = u32::MAX;
        use super::super::super::{
            DURATION_DEATH, DURATION_EQUIPPED, DURATION_INNATE, DURATION_PERMANENT, DURATION_TEMPORARY,
        };
        use crate::scripting::commands::names::REMOVE_EFFECTS_BY_PARAMETERS;
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, creature, world};
        use crate::{game::effects::EffectData, scripting::value::OBJECT_INVALID};

        fn effect(id: i32, creator: u32) -> EffectData {
            EffectData {
                id,
                kind: 1013,
                duration_type: 3,
                creator,
                ..EffectData::default()
            }
        }

        /// The object's valid effects, what a script sees: an ended one stays listed, invalid, until the holder's update.
        fn ids(w: &crate::world::World, o: u32) -> Vec<i32> {
            w.get(o)
                .unwrap()
                .effects
                .iter()
                .filter(|e| !e.invalid)
                .map(|e| e.id)
                .collect()
        }

        /// 0x00673A5C: a creator of -1 matches any effect, and OBJECT_INVALID is -1 (0x00A301B0 case 4: CONST 1 pushes -1), which the
        /// game's scripts pass 38 times to mean any creator; another creator is a `CreatorIs`.
        #[test]
        fn remove_effects_by_parameters_0x00673940_skips_the_creator_filter_only_for_minus_one() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            /// Fixture: the id of the effect the creature made.
            const BY_C: i32 = 1;
            /// Fixture: the id of the effect with no creator.
            const BY_NONE: i32 = 2;
            w.get_mut(c).unwrap().effects = vec![effect(BY_C, c), effect(BY_NONE, OBJECT_INVALID)].into();
            call(&mut w, c, REMOVE_EFFECTS_BY_PARAMETERS, &[O(c), I(0), I(0), O(c)]);
            assert_eq!(
                ids(&w, c),
                [BY_NONE],
                "only the effect whose creator is the one given goes"
            );
            w.get_mut(c).unwrap().effects = vec![effect(BY_C, c), effect(BY_NONE, OBJECT_INVALID)].into();
            call(
                &mut w,
                c,
                REMOVE_EFFECTS_BY_PARAMETERS,
                &[O(c), I(0), I(0), O(NO_CREATOR)],
            );
            assert!(ids(&w, c).is_empty());
        }

        fn with(id: i32, kind: i32, ability: i32, creator: u32, duration_type: i32) -> EffectData {
            EffectData {
                id,
                kind,
                ability,
                creator,
                duration_type,
                ..EffectData::default()
            }
        }

        /// `TypeIs` pushed at 0x00673A2A only for a type not 0: a type removes its own effects alone, 0 any type.
        #[test]
        fn removeeffectsbyparameters_0x00673940_type_0_is_any_else_that_type() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let both = || vec![with(1, 1013, 0, OBJECT_INVALID, 3), with(2, 1014, 0, OBJECT_INVALID, 3)];
            w.get_mut(c).unwrap().effects = both().into();
            call(
                &mut w,
                c,
                REMOVE_EFFECTS_BY_PARAMETERS,
                &[O(c), I(1014), I(0), O(NO_CREATOR)],
            );
            assert_eq!(ids(&w, c), [1]);
            w.get_mut(c).unwrap().effects = both().into();
            call(
                &mut w,
                c,
                REMOVE_EFFECTS_BY_PARAMETERS,
                &[O(c), I(0), I(0), O(NO_CREATOR)],
            );
            assert!(ids(&w, c).is_empty());
        }

        /// `JLE` at 0x00673A35: an ability above 0 is an `AbilityIs`; 0 and a negative one match any ability.
        #[test]
        fn removeeffectsbyparameters_0x00673940_ability_above_0_filters_else_any() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let both = || {
                vec![
                    with(1, 1013, 5, OBJECT_INVALID, 3),
                    with(2, 1013, -2, OBJECT_INVALID, 3),
                ]
            };
            w.get_mut(c).unwrap().effects = both().into();
            call(
                &mut w,
                c,
                REMOVE_EFFECTS_BY_PARAMETERS,
                &[O(c), I(0), I(5), O(NO_CREATOR)],
            );
            assert_eq!(ids(&w, c), [2]);
            for any in [0, -2] {
                w.get_mut(c).unwrap().effects = both().into();
                call(
                    &mut w,
                    c,
                    REMOVE_EFFECTS_BY_PARAMETERS,
                    &[O(c), I(0), I(any), O(NO_CREATOR)],
                );
                assert!(ids(&w, c).is_empty(), "ability {any} matches any");
            }
        }

        /// `CreatorIs` pushed at 0x00673A77 for any creator but -1: only that creator's effects go.
        #[test]
        fn removeeffectsbyparameters_0x00673940_a_creator_filters_by_creator() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let d = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().effects = vec![with(1, 1013, 0, c, 3), with(2, 1013, 0, d, 3)].into();
            call(&mut w, c, REMOVE_EFFECTS_BY_PARAMETERS, &[O(c), I(0), I(0), O(d)]);
            assert_eq!(ids(&w, c), [1]);
        }

        /// The matchers together (0x00670A80 pushes each into one vector): an effect goes only when every given one matches.
        #[test]
        fn removeeffectsbyparameters_0x00673940_all_filters_must_match() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let d = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().effects = vec![
                with(1, 1013, 5, d, 3),
                with(2, 1014, 5, d, 3),
                with(3, 1013, 6, d, 3),
                with(4, 1013, 5, c, 3),
            ]
            .into();
            call(&mut w, c, REMOVE_EFFECTS_BY_PARAMETERS, &[O(c), I(1013), I(5), O(d)]);
            assert_eq!(ids(&w, c), [2, 3, 4]);
        }

        /// includeProtected 0 (`PUSH EBX` at 0x00673A7C into 0x007A0C90): an equipped, innate or death effect stays, though
        /// it matches; a temporary or permanent one goes.
        #[test]
        fn removeeffectsbyparameters_0x00673940_protected_durations_stay() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().effects = vec![
                with(1, 1013, 0, c, DURATION_TEMPORARY),
                with(2, 1013, 0, c, DURATION_PERMANENT),
                with(3, 1013, 0, c, DURATION_EQUIPPED),
                with(4, 1013, 0, c, DURATION_INNATE),
                with(5, 1013, 0, c, DURATION_DEATH),
            ]
            .into();
            call(
                &mut w,
                c,
                REMOVE_EFFECTS_BY_PARAMETERS,
                &[O(c), I(1013), I(0), O(NO_CREATOR)],
            );
            assert_eq!(ids(&w, c), [3, 4, 5]);
        }

        /// EndEffect (0x007A0A90, under RemoveMatchingEffects) passes over an effect already invalid: it is not ended again
        /// and stays listed until its holder's age.
        #[test]
        fn removeeffectsbyparameters_0x00673940_an_invalid_effect_is_passed_over() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let ended = EffectData {
                invalid: true,
                ..with(1, 1013, 0, c, 3)
            };
            w.get_mut(c).unwrap().effects = vec![ended, with(2, 1013, 0, c, 3)].into();
            call(
                &mut w,
                c,
                REMOVE_EFFECTS_BY_PARAMETERS,
                &[O(c), I(1013), I(0), O(NO_CREATOR)],
            );
            assert!(ids(&w, c).is_empty());
            assert_eq!(
                w.effect_poses,
                [(c, 2, false)],
                "the end ran for the valid effect alone"
            );
        }

        /// The target's own holder alone (slot 0x3C at 0x006739EF): another object's matching effects stay.
        #[test]
        fn removeeffectsbyparameters_0x00673940_only_the_targets_effects_go() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let d = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().effects = vec![with(1, 1013, 0, c, 3)].into();
            w.get_mut(d).unwrap().effects = vec![with(2, 1013, 0, c, 3)].into();
            call(&mut w, c, REMOVE_EFFECTS_BY_PARAMETERS, &[O(c), I(1013), I(0), O(c)]);
            assert_eq!((ids(&w, c), ids(&w, d)), (vec![], vec![2]));
        }

        /// `JZ` at 0x006739E2: no such target, nothing removed anywhere and the command still succeeds.
        #[test]
        fn removeeffectsbyparameters_0x00673940_no_target_removes_nothing() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().effects = vec![with(1, 1013, 0, c, 3)].into();
            for target in [9999, OBJECT_INVALID] {
                assert!(
                    call(
                        &mut w,
                        c,
                        REMOVE_EFFECTS_BY_PARAMETERS,
                        &[O(target), I(0), I(0), O(NO_CREATOR)]
                    )
                    .is_empty()
                );
            }
            assert_eq!(ids(&w, c), [1]);
        }
    }

    mod remove_all_effects {
        use super::super::super::{
            DURATION_DEATH, DURATION_EQUIPPED, DURATION_INNATE, DURATION_PERMANENT, DURATION_TEMPORARY,
        };
        use crate::math::Vec3;
        use crate::scripting::commands::names::REMOVE_ALL_EFFECTS;
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, creature, world};
        use crate::{game::effects::EffectData, scripting::value::OBJECT_INVALID};

        /// Fixture: an ability inside the injury range (500001..=500099, `AbilityIsInjury` 0x00651850).
        const INJURY: i32 = 500_050;

        fn with(id: i32, ability: i32, duration_type: i32) -> EffectData {
            EffectData {
                id,
                kind: 1013,
                ability,
                duration_type,
                ..EffectData::default()
            }
        }

        /// The object's valid effects, what a script sees: an ended one stays listed, invalid, until the holder's update.
        fn ids(w: &crate::world::World, o: u32) -> Vec<i32> {
            w.get(o)
                .unwrap()
                .effects
                .iter()
                .filter(|e| !e.invalid)
                .map(|e| e.id)
                .collect()
        }

        /// The object popped first (0x00673ADF), bIgnoreInjuries second (0x00673B13), bDeath third (0x00673B2F); nothing
        /// pushed. With no tables bDeath removes all, so only the second argument spares the injury.
        #[test]
        fn remove_all_effects_0x00673ab0_pops_object_then_ignore_injuries_then_death() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().effects =
                vec![with(1, INJURY, DURATION_PERMANENT), with(2, 7, DURATION_PERMANENT)].into();
            assert!(call(&mut w, c, REMOVE_ALL_EFFECTS, &[O(c), I(1), I(0)]).is_empty());
            assert_eq!(ids(&w, c), [1], "the second argument is bIgnoreInjuries");
            w.get_mut(c).unwrap().effects =
                vec![with(1, INJURY, DURATION_PERMANENT), with(2, 7, DURATION_PERMANENT)].into();
            assert!(call(&mut w, c, REMOVE_ALL_EFFECTS, &[O(c), I(0), I(1)]).is_empty());
            assert!(ids(&w, c).is_empty(), "the third argument is bDeath");
        }

        /// No flags: the empty matcher vector, and RemoveMatchingEffects' flag 0 (PUSH 0 at 0x00673BB1) alone: every
        /// temporary and permanent effect goes, whatever its ability.
        #[test]
        fn remove_all_effects_0x00673ab0_without_flags_removes_every_unprotected_effect() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().effects = vec![
                with(1, 0, DURATION_TEMPORARY),
                with(2, INJURY, DURATION_PERMANENT),
                with(3, -1, DURATION_PERMANENT),
            ]
            .into();
            call(&mut w, c, REMOVE_ALL_EFFECTS, &[O(c), I(0), I(0)]);
            assert!(ids(&w, c).is_empty());
        }

        /// RemoveMatchingEffects with flag 0 (0x007A0CA2-0x007A0D0C): equipped, innate and death effects stay under any flags.
        #[test]
        fn remove_all_effects_0x00673ab0_protected_durations_stay_under_any_flags() {
            for (ignore_injuries, death) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let (mut w, area) = world();
                let c = creature(&mut w, area, 0, Vec3::ZERO);
                w.get_mut(c).unwrap().effects = vec![
                    with(1, 7, DURATION_TEMPORARY),
                    with(2, 7, DURATION_EQUIPPED),
                    with(3, 7, DURATION_INNATE),
                    with(4, 7, DURATION_DEATH),
                    with(5, 7, DURATION_PERMANENT),
                ]
                .into();
                call(&mut w, c, REMOVE_ALL_EFFECTS, &[O(c), I(ignore_injuries), I(death)]);
                assert_eq!(ids(&w, c), [2, 3, 4], "flags ({ignore_injuries}, {death})");
            }
        }

        /// `AbilityIsInjury` pushed with expected byte 1 (0x00673BA7): with bIgnoreInjuries an injury stays, the rest go;
        /// any non-zero value is the flag (`CMP [ESP+0xC],0` at 0x00673B87).
        #[test]
        fn remove_all_effects_0x00673ab0_ignore_injuries_spares_injuries_only() {
            for flag in [1, -1, 2] {
                let (mut w, area) = world();
                let c = creature(&mut w, area, 0, Vec3::ZERO);
                w.get_mut(c).unwrap().effects = vec![
                    with(1, INJURY, DURATION_PERMANENT),
                    with(2, 7, DURATION_PERMANENT),
                    with(3, 500_001, DURATION_TEMPORARY),
                ]
                .into();
                call(&mut w, c, REMOVE_ALL_EFFECTS, &[O(c), I(flag), I(0)]);
                assert_eq!(ids(&w, c), [1, 3], "flag {flag}");
            }
        }

        /// JLE 0x7A120 at 0x0065185C and JGE 0x7A184 at 0x00651863: 500000 and 500100 are no injuries and go; 500001 and
        /// 500099 stay.
        #[test]
        fn remove_all_effects_0x00673ab0_injury_range_is_exclusive_at_both_ends() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().effects = vec![
                with(1, 500_000, DURATION_PERMANENT),
                with(2, 500_001, DURATION_PERMANENT),
                with(3, 500_099, DURATION_PERMANENT),
                with(4, 500_100, DURATION_PERMANENT),
            ]
            .into();
            call(&mut w, c, REMOVE_ALL_EFFECTS, &[O(c), I(1), I(0)]);
            assert_eq!(ids(&w, c), [2, 3]);
        }

        /// `JZ` at 0x00673B4A: an id that is no object removes nothing anywhere, and the command succeeds with nothing pushed.
        #[test]
        fn remove_all_effects_0x00673ab0_no_target_removes_nothing() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().effects = vec![with(1, 7, DURATION_PERMANENT)].into();
            for target in [9999, OBJECT_INVALID] {
                assert!(call(&mut w, c, REMOVE_ALL_EFFECTS, &[O(target), I(0), I(0)]).is_empty());
            }
            assert_eq!(ids(&w, c), [1]);
        }

        /// The target's own holder alone (slot 0x3C at 0x00673B53): the caller's and another object's effects stay.
        #[test]
        fn remove_all_effects_0x00673ab0_only_the_targets_effects_go() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let d = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().effects = vec![with(1, 7, DURATION_PERMANENT)].into();
            w.get_mut(d).unwrap().effects = vec![with(2, 7, DURATION_PERMANENT)].into();
            call(&mut w, c, REMOVE_ALL_EFFECTS, &[O(d), I(0), I(0)]);
            assert_eq!((ids(&w, c), ids(&w, d)), (vec![1], vec![]));
        }

        /// EndEffect (0x007A0A90, under RemoveMatchingEffects 0x007A0C90): a valid effect is ended and leaves the list; one
        /// already invalid is passed over and stays listed.
        #[test]
        fn remove_all_effects_0x00673ab0_ends_valid_effects_and_passes_over_invalid_ones() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let ended = EffectData {
                invalid: true,
                ..with(1, 7, DURATION_PERMANENT)
            };
            w.get_mut(c).unwrap().effects = vec![ended, with(2, 7, DURATION_PERMANENT)].into();
            call(&mut w, c, REMOVE_ALL_EFFECTS, &[O(c), I(0), I(0)]);
            assert!(ids(&w, c).is_empty());
            assert_eq!(
                w.effect_poses,
                [(c, 2, false)],
                "the end ran for the valid effect alone"
            );
        }
    }

    mod get_effects_or_has_effects {
        use crate::math::Vec3;
        use crate::scripting::commands::names::{GET_EFFECTS, GET_HAS_EFFECTS};
        use crate::scripting::value::Engine;
        use crate::scripting::value::Value::{self, Int as I, Object as O};
        use crate::test_support::{call, creature, world};
        use crate::world::state::engine_structures::EngineData;
        use crate::{game::effects::EffectData, scripting::value::OBJECT_INVALID, world::World};

        /// `ScriptArray::ScriptArray` (0x00A2E689): the array's type word is the element type 3 (an effect) plus 0x50.
        const EFFECT_ARRAY: u8 = 0x53;

        fn with(id: i32, kind: i32, ability: i32, creator: u32, duration_type: i32) -> EffectData {
            EffectData {
                id,
                kind,
                ability,
                creator,
                duration_type,
                ..EffectData::default()
            }
        }

        /// GetEffects(object, type, ability, creator, duration type, id): the ids of the effects it gives back, in order.
        fn get(
            w: &mut World,
            object: u32,
            kind: i32,
            ability: i32,
            creator: u32,
            duration_type: i32,
            id: i32,
        ) -> Vec<i32> {
            let caller = w.module();
            let stack = call(
                w,
                caller,
                GET_EFFECTS,
                &[O(object), I(kind), I(ability), O(creator), I(duration_type), I(id)],
            );
            match &stack[..] {
                [Value::Array(t, held)] => {
                    assert_eq!(*t, EFFECT_ARRAY);
                    held.to_vec()
                        .iter()
                        .map(|v| match v {
                            Value::Engine(Engine { id, .. }) => match w.engine(*id) {
                                Some(EngineData::Effect(e)) => e.id,
                                other => panic!("{other:?}"),
                            },
                            other => panic!("{other:?}"),
                        })
                        .collect()
                }
                other => panic!("{other:?}"),
            }
        }

        /// GetHasEffects(object, type, ability): the int pushed.
        fn has(w: &mut World, object: u32, kind: i32, ability: i32) -> Vec<Value> {
            let caller = w.module();
            call(w, caller, GET_HAS_EFFECTS, &[O(object), I(kind), I(ability)])
        }

        fn holder(effects: Vec<EffectData>) -> (World, u32) {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().effects = effects.into();
            (w, c)
        }

        /// Pops 0x00673DA1 to 0x00673E57: object, type, ability, creator, duration type, id; each argument lands on its own
        /// field (pushed into 0x00A64D10 and on to 0x00A64950 as type, creator, ability, id, duration type).
        #[test]
        fn get_effects_0x00673d70_pops_its_six_arguments_in_order() {
            let d = 77;
            let (mut w, c) = holder(vec![
                with(1, 1013, 5, d, 3),
                with(2, 1014, 5, d, 3),
                with(3, 1013, 6, d, 3),
                with(4, 1013, 5, 78, 3),
                with(5, 1013, 5, d, 2),
                with(6, 1013, 5, d, 3),
            ]);
            assert_eq!(get(&mut w, c, 1013, 5, d, 3, 6), [6]);
            assert_eq!(get(&mut w, c, 1013, 5, d, 3, -1), [1, 6]);
        }

        /// GetHasEffects pops object, type, ability and pushes one int.
        #[test]
        fn get_has_effects_0x00673d70_pops_object_type_ability_and_pushes_an_int() {
            let (mut w, c) = holder(vec![with(1, 1013, 5, OBJECT_INVALID, 3)]);
            assert_eq!(has(&mut w, c, 1013, 5), [I(1)]);
            assert_eq!(has(&mut w, c, 1013, 6), [I(0)]);
            assert_eq!(has(&mut w, c, 1014, 5), [I(0)]);
        }

        /// 0x00673DEC-0x00673DF5: an ability of -1 is taken as 0, which matches any (0x00A649EA); -2 is matched exactly.
        #[test]
        fn get_effects_0x00673d70_ability_minus_one_and_zero_are_any_else_exact() {
            let (mut w, c) = holder(vec![
                with(1, 1013, 5, OBJECT_INVALID, 3),
                with(2, 1013, -2, OBJECT_INVALID, 3),
                with(3, 1013, -1, OBJECT_INVALID, 3),
            ]);
            assert_eq!(get(&mut w, c, 0, -1, OBJECT_INVALID, 0, -1), [1, 2, 3]);
            assert_eq!(get(&mut w, c, 0, 0, OBJECT_INVALID, 0, -1), [1, 2, 3]);
            assert_eq!(get(&mut w, c, 0, -2, OBJECT_INVALID, 0, -1), [2]);
            assert_eq!(has(&mut w, c, 0, -1), [I(1)]);
            let (mut w, c) = holder(vec![with(1, 1013, 5, OBJECT_INVALID, 3)]);
            assert_eq!(has(&mut w, c, 0, -2), [I(0)]);
        }

        /// TEST EBP at 0x00A649B9: type 0 matches any type, another only its own.
        #[test]
        fn get_effects_0x00673d70_type_zero_is_any_else_exact() {
            let (mut w, c) = holder(vec![
                with(1, 1013, 0, OBJECT_INVALID, 3),
                with(2, 1014, 0, OBJECT_INVALID, 3),
            ]);
            assert_eq!(get(&mut w, c, 0, 0, OBJECT_INVALID, 0, -1), [1, 2]);
            assert_eq!(get(&mut w, c, 1014, 0, OBJECT_INVALID, 0, -1), [2]);
        }

        /// 0x00A649D1: a creator of -1 (OBJECT_INVALID) matches any creator, another only its own.
        #[test]
        fn get_effects_0x00673d70_creator_invalid_is_any_else_exact() {
            let (mut w, c) = holder(vec![with(1, 1013, 0, 7, 3), with(2, 1013, 0, 8, 3)]);
            assert_eq!(get(&mut w, c, 0, 0, OBJECT_INVALID, 0, -1), [1, 2]);
            assert_eq!(get(&mut w, c, 0, 0, 8, 0, -1), [2]);
        }

        /// 0x00A64A02: an id of -1 matches any id, another only its own.
        #[test]
        fn get_effects_0x00673d70_id_minus_one_is_any_else_exact() {
            let (mut w, c) = holder(vec![
                with(1, 1013, 0, OBJECT_INVALID, 3),
                with(2, 1013, 0, OBJECT_INVALID, 3),
            ]);
            assert_eq!(get(&mut w, c, 0, 0, OBJECT_INVALID, 0, -1), [1, 2]);
            assert_eq!(get(&mut w, c, 0, 0, OBJECT_INVALID, 0, 1), [1]);
        }

        /// TEST EBX at 0x00A64A17: a duration type of 0 matches any, another only its own.
        #[test]
        fn get_effects_0x00673d70_duration_type_zero_is_any_else_exact() {
            let (mut w, c) = holder(vec![
                with(1, 1013, 0, OBJECT_INVALID, 2),
                with(2, 1013, 0, OBJECT_INVALID, 3),
            ]);
            assert_eq!(get(&mut w, c, 0, 0, OBJECT_INVALID, 0, -1), [1, 2]);
            assert_eq!(get(&mut w, c, 0, 0, OBJECT_INVALID, 3, -1), [2]);
        }

        /// includeInvalid 0 (PUSH 0 at 0x00A64D39): an effect marked invalid (+0x48) is left out of both answers, even asked
        /// for by its id.
        #[test]
        fn get_effects_0x00673d70_skips_invalid_effects() {
            let ended = EffectData {
                invalid: true,
                ..with(1, 1013, 0, OBJECT_INVALID, 3)
            };
            let (mut w, c) = holder(vec![ended, with(2, 1014, 0, OBJECT_INVALID, 3)]);
            assert_eq!(get(&mut w, c, 0, 0, OBJECT_INVALID, 0, -1), [2]);
            assert!(get(&mut w, c, 0, 0, OBJECT_INVALID, 0, 1).is_empty());
            assert_eq!(has(&mut w, c, 1013, 0), [I(0)]);
        }

        /// The AND chain 0x00A649B7-0x00A64A29: one filter that fails leaves the effect out, whatever the others.
        #[test]
        fn get_effects_0x00673d70_all_filters_must_match() {
            let (mut w, c) = holder(vec![
                with(1, 1013, 5, 7, 3),
                with(2, 1014, 5, 7, 3),
                with(3, 1013, 5, 8, 3),
                with(4, 1013, 5, 7, 2),
            ]);
            assert_eq!(get(&mut w, c, 1013, 5, 7, 3, -1), [1]);
        }

        /// The walk from index 0 up (0x00A64960): the list's order, and an array of type 0x53.
        #[test]
        fn get_effects_0x00673d70_keeps_the_holders_order() {
            let (mut w, c) = holder(vec![
                with(3, 1013, 0, OBJECT_INVALID, 3),
                with(1, 1013, 0, OBJECT_INVALID, 3),
                with(2, 1013, 0, OBJECT_INVALID, 3),
            ]);
            assert_eq!(get(&mut w, c, 0, 0, OBJECT_INVALID, 0, -1), [3, 1, 2]);
        }

        /// SBB/NEG at 0x00673F68: 1 for one match or more, 0 for none.
        #[test]
        fn get_has_effects_0x00673d70_is_one_for_any_match_zero_for_none() {
            let (mut w, c) = holder(vec![
                with(1, 1013, 0, OBJECT_INVALID, 3),
                with(2, 1013, 0, OBJECT_INVALID, 3),
            ]);
            assert_eq!(has(&mut w, c, 1013, 0), [I(1)]);
            assert_eq!(has(&mut w, c, 1015, 0), [I(0)]);
            let (mut w, c) = holder(vec![]);
            assert_eq!(has(&mut w, c, 0, 0), [I(0)]);
        }

        /// JZ at 0x00673E78: no such object, an empty array and 0, the command succeeding.
        #[test]
        fn get_effects_0x00673d70_no_target_gives_nothing() {
            let (mut w, c) = holder(vec![with(1, 1013, 0, OBJECT_INVALID, 3)]);
            for target in [9999, OBJECT_INVALID] {
                assert!(get(&mut w, target, 0, 0, OBJECT_INVALID, 0, -1).is_empty());
                assert_eq!(has(&mut w, target, 0, 0), [I(0)]);
            }
            assert_eq!(
                get(&mut w, c, 0, 0, OBJECT_INVALID, 0, -1),
                [1],
                "the effects held elsewhere stay unread"
            );
        }

        /// The target's own holder (slot 0x3C at 0x00673E81): another object's effects are not given.
        #[test]
        fn get_effects_0x00673d70_reads_only_the_targets_effects() {
            let (mut w, c) = holder(vec![with(1, 1013, 0, OBJECT_INVALID, 3)]);
            let area = w.get(c).unwrap().area;
            let d = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(d).unwrap().effects = vec![with(2, 1013, 0, OBJECT_INVALID, 3)].into();
            assert_eq!(get(&mut w, c, 0, 0, OBJECT_INVALID, 0, -1), [1]);
            assert_eq!(get(&mut w, d, 0, 0, OBJECT_INVALID, 0, -1), [2]);
        }
    }

    mod get_effects_by_creator {
        use super::super::super::{DURATION_DEATH, DURATION_EQUIPPED, DURATION_INNATE, DURATION_TEMPORARY};
        use crate::math::Vec3;
        use crate::scripting::commands::names::GET_EFFECTS_BY_CREATOR;
        use crate::scripting::value::Engine;
        use crate::scripting::value::Value::{self, Int as I, Object as O};
        use crate::test_support::{call, creature, world};
        use crate::world::state::engine_structures::EngineData;
        use crate::world::state::object::ObjectType;
        use crate::{game::effects::EffectData, scripting::value::OBJECT_INVALID, world::World};

        /// `ScriptArray::ScriptArray(3)` (0x00674161; 0x00A2E689 adds 0x50): an effect array.
        const EFFECT_ARRAY: u8 = 0x53;

        fn by(id: i32, creator: u32) -> EffectData {
            EffectData {
                id,
                kind: 1013,
                creator,
                duration_type: DURATION_TEMPORARY,
                ..EffectData::default()
            }
        }

        fn put(w: &mut World, o: u32, effects: Vec<EffectData>) {
            w.get_mut(o).unwrap().effects = effects.into();
        }

        /// GetEffectsByCreator(creator, ability, type): the ids given back, in order.
        fn get(w: &mut World, creator: u32, ability: i32, kind: i32) -> Vec<i32> {
            let caller = w.module();
            let stack = call(w, caller, GET_EFFECTS_BY_CREATOR, &[O(creator), I(ability), I(kind)]);
            match &stack[..] {
                [Value::Array(t, held)] => {
                    assert_eq!(*t, EFFECT_ARRAY);
                    held.to_vec()
                        .iter()
                        .map(|v| match v {
                            Value::Engine(Engine { id, .. }) => match w.engine(*id) {
                                Some(EngineData::Effect(e)) => e.id,
                                other => panic!("{other:?}"),
                            },
                            other => panic!("{other:?}"),
                        })
                        .collect()
                }
                other => panic!("{other:?}"),
            }
        }

        /// Pops at 0x00674014, 0x00674032, 0x00674051: the creator, then the ability, then the type; one array pushed.
        #[test]
        fn get_effects_by_creator_0x00673fb0_pops_creator_then_ability_then_type() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let a = EffectData { ability: 5, ..by(1, c) };
            let b = EffectData { kind: 1014, ..by(2, c) };
            put(&mut w, c, vec![a, b]);
            assert_eq!(get(&mut w, c, 5, 0), [1]);
            assert_eq!(get(&mut w, c, 0, 1014), [2]);
        }

        /// Slot +0x8 at 0x00674073: an area as creator searches itself, its objects and its own effects.
        #[test]
        fn get_effects_by_creator_0x00673fb0_an_area_creator_searches_itself() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            put(&mut w, c, vec![by(1, area)]);
            put(&mut w, area, vec![by(2, area)]);
            assert_eq!(get(&mut w, area, 0, 0), [1, 2]);
        }

        /// +0x254 through `GetAreaById` (0x0067409E): an object searches its own area alone, its list (+0x690) and its own
        /// holder (+0xCC); another area's objects and that area's own effects are left out.
        #[test]
        fn get_effects_by_creator_0x00673fb0_an_object_searches_its_own_area_alone() {
            let (mut w, area) = world();
            let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let near = creature(&mut w, area, 0, Vec3::ZERO);
            let far = creature(&mut w, elsewhere, 0, Vec3::ZERO);
            put(&mut w, near, vec![by(1, c)]);
            put(&mut w, far, vec![by(2, c)]);
            put(&mut w, elsewhere, vec![by(3, c)]);
            assert_eq!(get(&mut w, c, 0, 0), [1]);
        }

        /// `JZ` at 0x0067408B and 0x006740A7: the module, or an object whose area id is no area, finds no area and gives an
        /// empty array, though effects by it are held in the world.
        #[test]
        fn get_effects_by_creator_0x00673fb0_no_area_gives_an_empty_array() {
            let (mut w, area) = world();
            let module = w.module();
            let held = creature(&mut w, area, 0, Vec3::ZERO);
            let lost = creature(&mut w, area, 0, Vec3::ZERO);
            let other = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(lost).unwrap().area = OBJECT_INVALID;
            w.get_mut(other).unwrap().area = OBJECT_INVALID;
            put(&mut w, held, vec![by(1, module), by(2, lost)]);
            put(&mut w, other, vec![by(3, lost)]);
            put(&mut w, area, vec![by(4, module)]);
            assert!(get(&mut w, module, 0, 0).is_empty());
            assert!(get(&mut w, lost, 0, 0).is_empty());
        }

        /// The walk of +0x690 (0x006740AD): the area's list, by x, each holder's effects in its own order; the one at the
        /// lower x first though it joined later.
        #[test]
        fn get_effects_by_creator_0x00673fb0_walks_the_area_list_in_x_order() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::new(9.0, 0.0, 0.0));
            let right = creature(&mut w, area, 0, Vec3::new(5.0, 0.0, 0.0));
            let left = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
            put(&mut w, right, vec![by(1, c), by(2, c)]);
            put(&mut w, left, vec![by(4, c), by(3, c)]);
            put(&mut w, c, vec![by(5, c)]);
            assert_eq!(get(&mut w, c, 0, 0), [4, 3, 1, 2, 5]);
        }

        /// The area's own holder (+0xCC, 0x00674135) after every object's, whatever the objects' x.
        #[test]
        fn get_effects_by_creator_0x00673fb0_takes_the_areas_own_effects_last() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::new(-50.0, 0.0, 0.0));
            put(&mut w, area, vec![by(1, c)]);
            put(&mut w, c, vec![by(2, c)]);
            assert_eq!(get(&mut w, c, 0, 0), [2, 1]);
        }

        /// The creator passed at 0x00674109: another creator's effects, and those with no creator, are not taken.
        #[test]
        fn get_effects_by_creator_0x00673fb0_takes_only_the_creators_effects() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let d = creature(&mut w, area, 0, Vec3::ZERO);
            put(&mut w, d, vec![by(1, c), by(2, d), by(3, OBJECT_INVALID)]);
            assert_eq!(get(&mut w, c, 0, 0), [1]);
        }

        /// 0x00A649EA: ability 0 is any; -1 is not taken as 0 here and is matched exactly, as any other value.
        #[test]
        fn get_effects_by_creator_0x00673fb0_ability_zero_is_any_minus_one_exact() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            put(
                &mut w,
                c,
                vec![
                    by(1, c),
                    EffectData { ability: 7, ..by(2, c) },
                    EffectData {
                        ability: -1,
                        ..by(3, c)
                    },
                ],
            );
            assert_eq!(get(&mut w, c, 0, 0), [1, 2, 3]);
            assert_eq!(get(&mut w, c, 7, 0), [2]);
            assert_eq!(get(&mut w, c, -1, 0), [3]);
        }

        /// 0x00A649B9: type 0 is any, another exactly.
        #[test]
        fn get_effects_by_creator_0x00673fb0_type_zero_is_any_else_exact() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            put(&mut w, c, vec![by(1, c), EffectData { kind: 1014, ..by(2, c) }]);
            assert_eq!(get(&mut w, c, 0, 0), [1, 2]);
            assert_eq!(get(&mut w, c, 0, 1013), [1]);
        }

        /// includeInvalid 0 (0x00A64D39): an effect marked invalid is left out.
        #[test]
        fn get_effects_by_creator_0x00673fb0_skips_invalid_effects() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            put(
                &mut w,
                c,
                vec![
                    EffectData {
                        invalid: true,
                        ..by(1, c)
                    },
                    by(2, c),
                ],
            );
            assert_eq!(get(&mut w, c, 0, 0), [2]);
        }

        /// PUSH -1 and PUSH 0 (0x00674100, 0x0067412D): no id or duration filter, so the protected durations come too.
        #[test]
        fn get_effects_by_creator_0x00673fb0_any_id_and_duration_type() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            put(
                &mut w,
                c,
                vec![
                    by(-1, c),
                    EffectData {
                        duration_type: DURATION_EQUIPPED,
                        ..by(2, c)
                    },
                    EffectData {
                        duration_type: DURATION_INNATE,
                        ..by(3, c)
                    },
                    EffectData {
                        duration_type: DURATION_DEATH,
                        ..by(4, c)
                    },
                ],
            );
            assert_eq!(get(&mut w, c, 0, 0), [-1, 2, 3, 4]);
        }
    }

    mod remove_effect {
        use super::super::super::{
            DURATION_DEATH, DURATION_EQUIPPED, DURATION_INNATE, DURATION_PERMANENT, DURATION_TEMPORARY, EFFECT,
        };
        use super::super::null_effect;
        use crate::math::Vec3;
        use crate::scripting::commands::names::REMOVE_EFFECT;
        use crate::scripting::value::Engine;
        use crate::scripting::value::Value::{self, Object as O};
        use crate::test_support::{call, creature, world};
        use crate::world::state::engine_structures::EngineData;
        use crate::{game::effects::EffectData, world::World};

        fn held(id: i32, duration_type: i32) -> EffectData {
            EffectData {
                id,
                kind: 1013,
                duration_type,
                ..EffectData::default()
            }
        }

        /// A script's handle on a copy of `e`.
        fn handle(w: &mut World, e: EffectData) -> Value {
            Value::Engine(Engine {
                kind: EFFECT,
                id: w.keep(EngineData::Effect(e)),
            })
        }

        /// The object's valid effects, what a script sees: an ended one stays listed, invalid, until the holder's update.
        fn ids(w: &World, o: u32) -> Vec<i32> {
            w.get(o)
                .unwrap()
                .effects
                .iter()
                .filter(|e| !e.invalid)
                .map(|e| e.id)
                .collect()
        }

        /// The object popped first (0x006745C7), the effect second (0x006745F5); nothing pushed.
        #[test]
        fn remove_effect_0x00674590_pops_the_object_then_the_effect() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().effects = vec![held(1, DURATION_TEMPORARY), held(2, DURATION_TEMPORARY)].into();
            let h = handle(&mut w, held(1, DURATION_TEMPORARY));
            assert!(call(&mut w, c, REMOVE_EFFECT, &[O(c), h]).is_empty());
            assert_eq!(ids(&w, c), [2]);
        }

        /// `JZ` at 0x00674623: the null effect removes nothing.
        #[test]
        fn remove_effect_0x00674590_a_null_effect_removes_nothing() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().effects = vec![held(0, DURATION_TEMPORARY), held(1, DURATION_TEMPORARY)].into();
            assert!(call(&mut w, c, REMOVE_EFFECT, &[O(c), null_effect()]).is_empty());
            assert_eq!(ids(&w, c), [0, 1]);
        }

        /// 0x00674628-0x00674630: a handle whose own duration type is death (6) or innate (5) removes nothing, though the
        /// effect held under its id is temporary.
        #[test]
        fn remove_effect_0x00674590_an_innate_or_death_handle_removes_nothing() {
            for duration_type in [DURATION_DEATH, DURATION_INNATE] {
                let (mut w, area) = world();
                let c = creature(&mut w, area, 0, Vec3::ZERO);
                w.get_mut(c).unwrap().effects = vec![held(1, DURATION_TEMPORARY)].into();
                let h = handle(&mut w, held(1, duration_type));
                call(&mut w, c, REMOVE_EFFECT, &[O(c), h]);
                assert_eq!(ids(&w, c), [1], "duration type {duration_type}");
            }
        }

        /// `IdIs` (0x006517B0 through MakeEffectFilter at 0x00674641): the id alone is compared; the held effect goes though
        /// its type, ability and duration type differ from the handle's, and an effect of another id stays.
        #[test]
        fn remove_effect_0x00674590_matches_by_id_alone() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().effects = vec![
                EffectData {
                    kind: 1014,
                    ability: 9,
                    ..held(1, DURATION_PERMANENT)
                },
                held(2, DURATION_TEMPORARY),
            ]
            .into();
            let h = handle(&mut w, held(1, DURATION_TEMPORARY));
            call(&mut w, c, REMOVE_EFFECT, &[O(c), h]);
            assert_eq!(ids(&w, c), [2]);
        }

        /// Flag 0 into RemoveMatchingEffects (PUSH 0 at 0x00674646): a held effect of the id whose own duration type is
        /// equipped (4), innate (5) or death (6) stays, the handle being temporary.
        #[test]
        fn remove_effect_0x00674590_a_protected_held_effect_stays() {
            for duration_type in [DURATION_EQUIPPED, DURATION_INNATE, DURATION_DEATH] {
                let (mut w, area) = world();
                let c = creature(&mut w, area, 0, Vec3::ZERO);
                w.get_mut(c).unwrap().effects = vec![held(1, duration_type)].into();
                let h = handle(&mut w, held(1, DURATION_TEMPORARY));
                call(&mut w, c, REMOVE_EFFECT, &[O(c), h]);
                assert_eq!(ids(&w, c), [1], "duration type {duration_type}");
            }
        }

        /// EndEffect (0x007A0A90): a valid effect is ended and leaves the list; one already invalid is passed over and stays.
        #[test]
        fn remove_effect_0x00674590_ends_a_valid_effect_and_passes_over_an_invalid_one() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let ended = EffectData {
                invalid: true,
                ..held(1, DURATION_TEMPORARY)
            };
            w.get_mut(c).unwrap().effects = vec![ended, held(2, DURATION_TEMPORARY)].into();
            for id in [1, 2] {
                let h = handle(&mut w, held(id, DURATION_TEMPORARY));
                call(&mut w, c, REMOVE_EFFECT, &[O(c), h]);
            }
            assert!(ids(&w, c).is_empty());
            assert_eq!(
                w.effect_poses,
                [(c, 2, false)],
                "the end ran for the valid effect alone"
            );
        }

        /// Slot +0x3C at 0x00674615: the target's own holder alone; another object's effect of that id stays.
        #[test]
        fn remove_effect_0x00674590_only_the_targets_holder() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let d = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().effects = vec![held(1, DURATION_TEMPORARY)].into();
            w.get_mut(d).unwrap().effects = vec![held(1, DURATION_TEMPORARY)].into();
            let h = handle(&mut w, held(1, DURATION_TEMPORARY));
            call(&mut w, c, REMOVE_EFFECT, &[O(d), h]);
            assert_eq!((ids(&w, c), ids(&w, d)), (vec![1], vec![]));
        }
    }

    mod remove_effects_by_creator {
        use super::super::super::{
            DURATION_DEATH, DURATION_EQUIPPED, DURATION_INNATE, DURATION_PERMANENT, DURATION_TEMPORARY,
        };
        use crate::math::Vec3;
        use crate::scripting::commands::names::REMOVE_EFFECTS_BY_CREATOR;
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, creature, world};
        use crate::world::state::object::ObjectType;
        use crate::{game::effects::EffectData, scripting::value::OBJECT_INVALID, world::World};

        fn by(id: i32, creator: u32) -> EffectData {
            EffectData {
                id,
                kind: 1013,
                creator,
                duration_type: DURATION_TEMPORARY,
                ..EffectData::default()
            }
        }

        fn put(w: &mut World, o: u32, effects: Vec<EffectData>) {
            w.get_mut(o).unwrap().effects = effects.into();
        }

        /// The object's valid effects, what a script sees: an ended one stays listed, invalid, until the holder's update.
        fn ids(w: &World, o: u32) -> Vec<i32> {
            w.get(o)
                .unwrap()
                .effects
                .iter()
                .filter(|e| !e.invalid)
                .map(|e| e.id)
                .collect()
        }

        /// The creator popped first (0x006746C2), the ability second (0x006746E6); nothing pushed.
        #[test]
        fn remove_effects_by_creator_0x00674690_pops_creator_then_ability() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            put(&mut w, c, vec![EffectData { ability: 5, ..by(1, c) }, by(2, c)]);
            assert!(call(&mut w, c, REMOVE_EFFECTS_BY_CREATOR, &[O(c), I(5)]).is_empty());
            assert_eq!(ids(&w, c), [2]);
        }

        /// The creator's area id (+0x254) through `GetAreaById` (0x00674716): objects in another area keep their effects.
        #[test]
        fn remove_effects_by_creator_0x00674690_searches_the_creators_area_alone() {
            let (mut w, area) = world();
            let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let near = creature(&mut w, area, 0, Vec3::ZERO);
            let far = creature(&mut w, elsewhere, 0, Vec3::ZERO);
            put(&mut w, near, vec![by(1, c)]);
            put(&mut w, far, vec![by(2, c)]);
            call(&mut w, c, REMOVE_EFFECTS_BY_CREATOR, &[O(c), I(0)]);
            assert_eq!((ids(&w, near), ids(&w, far)), (vec![], vec![2]));
        }

        /// Only the listed objects' holders (+0x70 at 0x006747AD) are called: the area's own effects by the creator stay.
        #[test]
        fn remove_effects_by_creator_0x00674690_leaves_the_areas_own_effects() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            put(&mut w, area, vec![by(1, c)]);
            put(&mut w, c, vec![by(2, c)]);
            call(&mut w, c, REMOVE_EFFECTS_BY_CREATOR, &[O(c), I(0)]);
            assert_eq!((ids(&w, area), ids(&w, c)), (vec![1], vec![]));
        }

        /// `CreatorIs` (0x006517D0 at 0x00674778): another creator's effects, and those with none, stay.
        #[test]
        fn remove_effects_by_creator_0x00674690_removes_only_the_creators_effects() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let d = creature(&mut w, area, 0, Vec3::ZERO);
            put(&mut w, d, vec![by(1, c), by(2, d), by(3, OBJECT_INVALID)]);
            call(&mut w, c, REMOVE_EFFECTS_BY_CREATOR, &[O(c), I(0)]);
            assert_eq!(ids(&w, d), [2, 3]);
        }

        /// `JZ` at 0x00674787: an ability of 0 adds no filter; any other, -1 too, is matched exactly (`AbilityIs` 0x006517F0).
        #[test]
        fn remove_effects_by_creator_0x00674690_ability_zero_is_any_else_exact() {
            let all = |c: u32| {
                vec![
                    by(1, c),
                    EffectData { ability: 7, ..by(2, c) },
                    EffectData {
                        ability: -1,
                        ..by(3, c)
                    },
                ]
            };
            for (ability, left) in [(0, vec![]), (7, vec![1, 3]), (-1, vec![1, 2])] {
                let (mut w, area) = world();
                let c = creature(&mut w, area, 0, Vec3::ZERO);
                put(&mut w, c, all(c));
                call(&mut w, c, REMOVE_EFFECTS_BY_CREATOR, &[O(c), I(ability)]);
                assert_eq!(ids(&w, c), left, "ability {ability}");
            }
        }

        /// RemoveMatchingEffects with flag 0 (PUSH EBX at 0x006747A7): equipped, innate and death effects stay.
        #[test]
        fn remove_effects_by_creator_0x00674690_protected_durations_stay() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            put(
                &mut w,
                c,
                vec![
                    by(1, c),
                    EffectData {
                        duration_type: DURATION_PERMANENT,
                        ..by(2, c)
                    },
                    EffectData {
                        duration_type: DURATION_EQUIPPED,
                        ..by(3, c)
                    },
                    EffectData {
                        duration_type: DURATION_INNATE,
                        ..by(4, c)
                    },
                    EffectData {
                        duration_type: DURATION_DEATH,
                        ..by(5, c)
                    },
                ],
            );
            call(&mut w, c, REMOVE_EFFECTS_BY_CREATOR, &[O(c), I(0)]);
            assert_eq!(ids(&w, c), [3, 4, 5]);
        }

        /// EndEffect (0x007A0A90): a valid effect is ended and leaves its holder; one already invalid is passed over.
        #[test]
        fn remove_effects_by_creator_0x00674690_ends_valid_effects_and_passes_over_invalid_ones() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            put(
                &mut w,
                c,
                vec![
                    EffectData {
                        invalid: true,
                        ..by(1, c)
                    },
                    by(2, c),
                ],
            );
            call(&mut w, c, REMOVE_EFFECTS_BY_CREATOR, &[O(c), I(0)]);
            assert!(ids(&w, c).is_empty());
            assert_eq!(
                w.effect_poses,
                [(c, 2, false)],
                "the end ran for the valid effect alone"
            );
        }

        /// `JZ` at 0x00674701: a creator `GetObjectById` does not answer (no object, an area, the module, the party)
        /// removes nothing, and the command succeeds.
        #[test]
        fn remove_effects_by_creator_0x00674690_a_creator_not_a_game_object_removes_nothing() {
            let (mut w, area) = world();
            let module = w.module();
            let party = w.add(ObjectType::Party, "", "", OBJECT_INVALID, Vec3::ZERO);
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            for creator in [9999, area, module, party] {
                put(&mut w, c, vec![by(1, creator)]);
                assert!(call(&mut w, c, REMOVE_EFFECTS_BY_CREATOR, &[O(creator), I(0)]).is_empty());
                assert_eq!(ids(&w, c), [1], "creator {creator}");
            }
        }
    }
}
