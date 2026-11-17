//! What the effect script commands' handlers (scripting/commands/effects) share: the null effect, `CGameEffect::Prepare`,
//! an effect popped and kept, a value put at an index of an effect's list.

use super::{DURATION_PERMANENT, DURATION_TEMPORARY};
use super::{EFFECT, EffectData, creator_of, put};
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::{Engine, OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::state::engine_structures::EngineData;

/// The creator argument of `RemoveEffectsByParameters` that adds no `CreatorIs` matcher: -1 (`CMP EAX,-1` at 0x00673A5C).
pub(crate) const CREATOR_ANY: u32 = u32::MAX;

/// The null effect handle, as RSADD reserves it for an `effect` variable (effect_access.md "The factory returns null").
pub(crate) fn null_effect() -> Value {
    Value::Engine(Engine { kind: EFFECT, id: 0 })
}

/// `CGameEffect::Prepare` (0x0065C760, effect_access.md), as each `Engine_Apply*` runs it: a
/// duration type of 1 to 4 or 6 kept, any other made PERMANENT (3); the duration set for a
/// TEMPORARY one alone, in whole milliseconds (seconds times the double 1000.0 at 0x00AEBC00, `ftol` at 0x0065C79A:
/// truncated toward zero, a negative one kept, [`crate::ai::ai_slice::ms_of`]); the creator through
/// `SetCreatorFromObjectId` (0x0079F410, called at 0x0065C7B4: an area of effect's own creator in place of the area,
/// [`creator_of`]); the ability as given.
pub(crate) fn prepare(
    world: &World,
    e: &mut EffectData,
    duration_type: i32,
    duration: f32,
    creator: u32,
    ability: i32,
) {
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

pub(crate) fn put_at<T: Clone>(list: &mut Vec<T>, index: i32, zero: T, value: T) {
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
    pub(crate) fn self_creator(&self, m: &Machine) -> u32 {
        if self.world.get(m.caller).is_some() {
            creator_of(self.world, m.caller)
        } else {
            OBJECT_INVALID
        }
    }

    pub(crate) fn keep_effect(&mut self, e: EffectData) -> Value {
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
    pub(crate) fn pop_effect_or_null(&mut self, m: &mut Machine) -> Result<Option<EffectData>, String> {
        match m.pop()? {
            Value::Engine(Engine { kind: EFFECT, id: 0 }) => Ok(None),
            Value::Engine(Engine { kind: EFFECT, id }) => Ok(Some(match self.world.engine(id) {
                Some(EngineData::Effect(e)) => e.clone(),
                _ => EffectData::default(),
            })),
            v => Err(format!("an effect wanted, {v:?} found")),
        }
    }
}
