//! Effects (dev/plan.md, workstream 8): engine structure 3 (script.ldf), an effect's type, its
//! creator, ability, duration, flags and animation, and its arguments by index, made by `Effect`
//! and its setters and kept on the object it is applied to. Applying one is the scripts' business
//! in Dragon Age (the effect's script answers `EVENT_TYPE_APPLY_EFFECT`, 33, and says whether it
//! holds with `SetIsCurrentEffectValid`); that event and the effects' expiry are not raised yet:
//! an applied effect is kept until removed.

use crate::functions::Functions;
use crate::machine::Machine;
use crate::value::{Engine, OBJECT_INVALID, Value};
use crate::world::EngineData;

/// The type byte of an effect's handle (ENGINE_STRUCTURE_3, 0x10 up).
pub const EFFECT: u8 = 0x13;

/// script.ldf's `EFFECT_DURATION_TYPE_DEATH`.
const DURATION_DEATH: i32 = 6;

/// An effect's contents.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EffectData {
    /// Which effect this is once applied (`GetEffectID`, `RemoveEffect`).
    pub id: i32,
    pub kind: i32,
    pub creator: u32,
    pub ability: i32,
    pub duration_type: i32,
    pub duration: f32,
    pub flags: i32,
    pub animation: i32,
    pub ints: Vec<i32>,
    pub floats: Vec<f32>,
    pub objects: Vec<u32>,
    pub strings: Vec<String>,
}

fn put<T: Clone>(list: &mut Vec<T>, index: usize, zero: T, value: T) {
    if list.len() <= index {
        list.resize(index + 1, zero);
    }
    list[index] = value;
}

impl Functions<'_> {
    fn keep_effect(&mut self, e: EffectData) -> Value {
        let id = self.world.keep(EngineData::Effect(e));
        Value::Engine(Engine { kind: EFFECT, id })
    }

    fn pop_effect(&mut self, m: &mut Machine) -> Result<EffectData, String> {
        match m.pop()? {
            Value::Engine(Engine { kind: EFFECT, id }) => Ok(match self.world.engine(id) {
                Some(EngineData::Effect(e)) => e.clone(),
                _ => EffectData::default(),
            }),
            v => Err(format!("an effect wanted, {v:?} found")),
        }
    }

    /// The effects on an object a filter takes (0 or invalid for any).
    fn effects_on(&self, object: u32, kind: i32, ability: i32, creator: u32) -> Vec<EffectData> {
        self.world.get(object).map_or(Vec::new(), |o| {
            o.effects
                .iter()
                .filter(|e| kind == 0 || e.kind == kind)
                .filter(|e| ability <= 0 || e.ability == ability)
                .filter(|e| creator == OBJECT_INVALID || e.creator == creator)
                .cloned()
                .collect()
        })
    }

    pub(crate) fn effect_function(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        match command {
            19 => {
                let kind = m.pop_int()?;
                let v = self.keep_effect(EffectData {
                    kind,
                    creator: m.caller,
                    ..EffectData::default()
                });
                m.push(v);
            }
            595 | 604 | 612 | 608 | 620 | 605 | 607 | 614 => {
                let e = self.pop_effect(m)?;
                m.push(match command {
                    595 => Value::Int((e.kind != 0).into()),
                    604 => Value::Int(e.kind),
                    612 => Value::Object(e.creator),
                    608 => Value::Int(e.duration_type),
                    620 => Value::Int(e.ability),
                    605 => Value::Int(e.flags),
                    607 => Value::Int(e.animation),
                    _ => Value::Int(e.id),
                });
            }
            613 | 621 | 609 | 611 => {
                let mut e = self.pop_effect(m)?;
                match command {
                    613 => e.creator = m.pop_object()?,
                    621 => e.ability = m.pop_int()?,
                    609 => e.flags = m.pop_int()?,
                    _ => e.animation = m.pop_int()?,
                }
                let v = self.keep_effect(e);
                m.push(v);
            }
            683 | 685 | 687 | 689 => {
                let e = self.pop_effect(m)?;
                let i = usize::try_from(m.pop_int()?).unwrap_or(usize::MAX);
                m.push(match command {
                    683 => Value::Int(e.ints.get(i).copied().unwrap_or(0)),
                    685 => Value::Float(e.floats.get(i).copied().unwrap_or(0.0)),
                    687 => Value::Object(e.objects.get(i).copied().unwrap_or(OBJECT_INVALID)),
                    _ => Value::String(e.strings.get(i).cloned().unwrap_or_default().into()),
                });
            }
            684 | 686 | 688 | 690 | 655 | 761 | 762 => {
                // The engine's own arguments (SetEffectEngine*) are kept with the script's: what
                // the engine reads of them is not read.
                let mut e = self.pop_effect(m)?;
                let i = usize::try_from(m.pop_int()?).map_err(|_| "a negative effect index")?;
                match (command, m.pop()?) {
                    (684 | 655, Value::Int(v)) => put(&mut e.ints, i, 0, v),
                    (686 | 761, Value::Float(v)) => put(&mut e.floats, i, 0.0, v),
                    (688 | 762, Value::Object(v)) => put(&mut e.objects, i, OBJECT_INVALID, v),
                    (690, Value::String(v)) => put(&mut e.strings, i, String::new(), v.to_string()),
                    (_, v) => return Err(format!("SetEffect ({command}) given {v:?}")),
                }
                let v = self.keep_effect(e);
                m.push(v);
            }
            727 => {
                let mut e = self.pop_effect(m)?;
                let i = usize::try_from(m.pop_int()?).map_err(|_| "a negative effect index")?;
                let v = m.pop_vector()?;
                for (k, c) in v.into_iter().enumerate() {
                    put(&mut e.floats, i * 3 + k, 0.0, c);
                }
                let v = self.keep_effect(e);
                m.push(v);
            }
            597 => {
                let duration_type = m.pop_int()?;
                let mut e = self.pop_effect(m)?;
                let target = m.pop_object()?;
                e.duration = m.pop_float()?;
                e.creator = m.pop_object()?;
                e.ability = m.pop_int()?;
                e.duration_type = duration_type;
                if let Some(o) = self.world.get_mut(target) {
                    // An instant effect does its work and is gone; the rest are kept.
                    if duration_type != 1 {
                        o.next_effect += 1;
                        e.id = o.next_effect;
                        o.effects.push(e);
                    }
                }
            }
            596 => {
                // At a location: an area of effect, not made yet.
                for _ in 0..6 {
                    m.pop()?;
                }
            }
            598 => {
                let target = m.pop_object()?;
                let e = self.pop_effect(m)?;
                if let Some(o) = self.world.get_mut(target) {
                    o.effects.retain(|x| x.id != e.id);
                }
            }
            593 => {
                let target = m.pop_object()?;
                let kind = m.pop_int()?;
                let ability = m.pop_int()?;
                let creator = m.pop_object()?;
                if let Some(o) = self.world.get_mut(target) {
                    o.effects.retain(|e| {
                        !((kind == 0 || e.kind == kind)
                            && (ability <= 0 || e.ability == ability)
                            && (creator == OBJECT_INVALID || e.creator == creator))
                    });
                }
            }
            594 => {
                let target = m.pop_object()?;
                m.pop_int()?;
                m.pop_int()?;
                if let Some(o) = self.world.get_mut(target) {
                    o.effects.clear();
                }
            }
            139 => {
                let creator = m.pop_object()?;
                let ability = m.pop_int()?;
                for id in self.world.ids() {
                    if let Some(o) = self.world.get_mut(id) {
                        o.effects
                            .retain(|e| !(e.creator == creator && (ability <= 0 || e.ability == ability)));
                    }
                }
            }
            712 => {
                let object = m.pop_object()?;
                let kind = m.pop_int()?;
                let ability = m.pop_int()?;
                let creator = m.pop_object()?;
                let duration_type = m.pop_int()?;
                let id = m.pop_int()?;
                let found: Vec<EffectData> = self
                    .effects_on(object, kind, ability, creator)
                    .into_iter()
                    .filter(|e| duration_type == 0 || e.duration_type == duration_type)
                    .filter(|e| id < 0 || e.id == id)
                    .collect();
                let handles = found.into_iter().map(|e| self.keep_effect(e)).collect();
                m.push(Value::Array(0x53, handles));
            }
            177 => {
                let object = m.pop_object()?;
                let kind = m.pop_int()?;
                let ability = m.pop_int()?;
                let any = !self.effects_on(object, kind, ability, OBJECT_INVALID).is_empty();
                m.push(Value::Int(any.into()));
            }
            713 => {
                let creator = m.pop_object()?;
                let ability = m.pop_int()?;
                let kind = m.pop_int()?;
                let mut found = Vec::new();
                for id in self.world.ids() {
                    found.extend(self.effects_on(id, kind, ability, creator));
                }
                let handles = found.into_iter().map(|e| self.keep_effect(e)).collect();
                m.push(Value::Array(0x53, handles));
            }
            326 => {
                let object = m.pop_object()?;
                m.pop_int()?;
                let dying = self
                    .world
                    .get(object)
                    .is_some_and(|o| o.dead || o.effects.iter().any(|e| e.duration_type == DURATION_DEATH));
                m.push(Value::Int(dying.into()));
            }
            192 => {
                let object = m.pop_object()?;
                let flags = self
                    .world
                    .get(object)
                    .map_or(0, |o| o.effects.iter().fold(0, |f, e| f | e.flags));
                m.push(Value::Int(flags));
            }
            635 => {
                // A visual effect: not drawn yet.
                for _ in 0..6 {
                    m.pop()?;
                }
            }
            90 => {
                let object = m.pop_object()?;
                let name = m.pop_string()?;
                let e = self
                    .world
                    .get(object)
                    .and_then(|o| o.locals.effects.get(&*name))
                    .cloned()
                    .unwrap_or_default();
                let v = self.keep_effect(e);
                m.push(v);
            }
            91 => {
                let object = m.pop_object()?;
                let name = m.pop_string()?.to_string();
                let e = self.pop_effect(m)?;
                if let Some(o) = self.world.get_mut(object) {
                    o.locals.effects.insert(name, e);
                }
            }
            681 => {
                // The effect an effect's script is handling: none until EVENT_TYPE_APPLY_EFFECT
                // is raised.
                let v = self.keep_effect(EffectData::default());
                m.push(v);
            }
            682 => {
                m.pop_int()?;
            }
            _ => unreachable!("arity() lists only these"),
        }
        Ok(())
    }
}

pub(crate) fn arity(command: u16) -> Option<u8> {
    Some(match command {
        19 | 595 | 604 | 612 | 608 | 620 | 605 | 607 | 614 | 682 => 1,
        613 | 621 | 609 | 611 | 683 | 685 | 687 | 689 | 598 | 139 | 90 | 192 => 2,
        684 | 686 | 688 | 690 | 655 | 761 | 762 | 727 | 177 | 713 | 91 | 594 => 3,
        593 => 4,
        597 | 596 | 635 | 712 => 6,
        326 => 2,
        681 => 0,
        _ => return None,
    })
}
