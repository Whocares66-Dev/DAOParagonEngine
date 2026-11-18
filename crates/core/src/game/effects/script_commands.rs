//! What the effect script commands' handlers (scripting/commands/effects) share: the null effect, an effect popped and
//! kept, a value put at an index of an effect's list. `CGameEffect::Prepare` is the record's ([`super::record::prepare`]).

use super::{EFFECT, EffectData, creator_of, put};
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::{Engine, OBJECT_INVALID, Value};
use crate::world::state::engine_structures::EngineData;

/// The creator argument of `RemoveEffectsByParameters` that adds no `CreatorIs` matcher: -1 (`CMP EAX,-1` at 0x00673A5C).
pub(crate) const CREATOR_ANY: u32 = u32::MAX;

/// The null effect handle, as RSADD reserves it for an `effect` variable (effect_access.md "The factory returns null").
pub(crate) fn null_effect() -> Value {
    Value::Engine(Engine { kind: EFFECT, id: 0 })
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
        if self.game.world.get(m.caller).is_some() {
            creator_of(self.game.world, m.caller)
        } else {
            OBJECT_INVALID
        }
    }

    pub(crate) fn keep_effect(&mut self, e: EffectData) -> Value {
        let id = self.game.world.keep(EngineData::Effect(e));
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
            Value::Engine(Engine { kind: EFFECT, id }) => Ok(Some(match self.game.world.engine(id) {
                Some(EngineData::Effect(e)) => e.clone(),
                _ => EffectData::default(),
            })),
            v => Err(format!("an effect wanted, {v:?} found")),
        }
    }
}
