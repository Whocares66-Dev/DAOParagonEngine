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

/// script.ldf's `EFFECT_DURATION_TYPE_INSTANT` and `EFFECT_DURATION_TYPE_DEATH`.
const DURATION_INSTANT: i32 = 1;
const DURATION_DEATH: i32 = 6;

/// The `EFFECT_TYPE_*` the engine's own constructors make (effect_constants_h.nss; the exe's
/// ScriptCommand::EFFECT* give the same numbers).
const TYPE_AOE: i32 = 5;
const TYPE_MODIFY_PROPERTY: i32 = 1012;
const TYPE_DAMAGE: i32 = 1013;
const TYPE_IMPACT: i32 = 1024;
const TYPE_DECREASE_PROPERTY: i32 = 1058;

/// effect_modify_property_h's `EFFECT_MODIFY_PROPERTY_ATTRIBUTE_ALL`: the six attributes, 1 to 6.
const ALL_ATTRIBUTES: i32 = -1000;

/// script.ldf's `PROPERTY_VALUE_TOTAL` and `PROPERTY_VALUE_MODIFIER`.
const VALUE_TOTAL: i32 = 1;
const VALUE_MODIFIER: i32 = 4;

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

    /// Puts an effect on an object: an instant effect does its work and is gone; the rest are
    /// kept, each given its id.
    fn apply_effect(&mut self, target: u32, mut e: EffectData) {
        if e.duration_type == DURATION_INSTANT {
            return;
        }
        if let Some(o) = self.world.get_mut(target) {
            o.next_effect += 1;
            e.id = o.next_effect;
            o.effects.push(e);
        }
    }

    /// A modify property effect's changes made to (or, `sign` -1, taken from) a creature's
    /// property modifiers, as the exe's ApplyEffectModifyProperty does: the first pair always,
    /// the second and third while their property is not 0; -1000 for all six attributes. The
    /// total moves with the modifier where one is kept: how the engine derives it is not read.
    fn modify_properties(&mut self, object: u32, e: &EffectData, sign: f32) {
        let Some(o) = self.world.get_mut(object) else { return };
        for slot in 0..3 {
            let property = e.ints.get(slot).copied().unwrap_or(0);
            if slot > 0 && property == 0 {
                break;
            }
            let change = sign * e.floats.get(slot).copied().unwrap_or(0.0);
            let properties: Vec<i32> = if property == ALL_ATTRIBUTES {
                (1..=6).collect()
            } else {
                vec![property]
            };
            for p in properties {
                *o.properties.entry((p, VALUE_MODIFIER)).or_insert(0.0) += change;
                if let Some(total) = o.properties.get_mut(&(p, VALUE_TOTAL)) {
                    *total += change;
                }
            }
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
                self.apply_effect(target, e);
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
            833 => {
                // EffectDamage: the amount in float 0, the damage type, flags and impact effect in
                // ints 0 to 2 (effect_damage_h reads them so; the exe sets them so).
                let amount = m.pop_float()?;
                let ints = vec![m.pop_int()?, m.pop_int()?, m.pop_int()?];
                let v = self.keep_effect(EffectData {
                    kind: TYPE_DAMAGE,
                    creator: m.caller,
                    ints,
                    floats: vec![amount],
                    ..EffectData::default()
                });
                m.push(v);
            }
            834 => {
                // EffectImpact: the damage in float 0, the weapon in object 0, the impact effect,
                // ability and damage type in ints 0 to 2 (combat_h reads them so).
                let damage = m.pop_float()?;
                let weapon = m.pop_object()?;
                let ints = vec![m.pop_int()?, m.pop_int()?, m.pop_int()?];
                let v = self.keep_effect(EffectData {
                    kind: TYPE_IMPACT,
                    creator: m.caller,
                    ints,
                    floats: vec![damage],
                    objects: vec![weapon],
                    ..EffectData::default()
                });
                m.push(v);
            }
            835 | 847 => {
                // EffectModifyProperty, and its hostile twin (EFFECT_TYPE_DECREASE_PROPERTY):
                // property i in int i, its change in float i; the second and third pairs only
                // while their property is above 0 (the exe's ScriptCommand::EFFECTMODIFYPROPERTY).
                let mut e = EffectData {
                    kind: if command == 847 {
                        TYPE_DECREASE_PROPERTY
                    } else {
                        TYPE_MODIFY_PROPERTY
                    },
                    creator: m.caller,
                    ..EffectData::default()
                };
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
            634 => {
                // EffectAreaOfEffect: its id in int 0, its script in string 0 (with ".ncs", as the
                // exe appends it: inferred from ScriptCommand::EFFECTAREAOFEFFECT), its visual
                // effect in int 2 where one is given. The area itself is not made yet.
                let id = m.pop_int()?;
                let script = m.pop_string()?;
                let vfx = m.pop_int()?;
                let mut e = EffectData {
                    kind: TYPE_AOE,
                    creator: m.caller,
                    ints: vec![id],
                    strings: vec![if script.ends_with(".ncs") {
                        script.to_string()
                    } else {
                        format!("{script}.ncs")
                    }],
                    ..EffectData::default()
                };
                if vfx > 0 {
                    put(&mut e.ints, 2, 0, vfx);
                }
                let v = self.keep_effect(e);
                m.push(v);
            }
            854 | 855 => {
                // On OBJECT_SELF, the creature whose effect script runs; any other effect is
                // ignored.
                let e = self.pop_effect(m)?;
                if e.kind == TYPE_MODIFY_PROPERTY || e.kind == TYPE_DECREASE_PROPERTY {
                    let sign = if command == 855 { -1.0 } else { 1.0 };
                    self.modify_properties(m.caller, &e, sign);
                }
            }
            148 => {
                // Engine_ApplyEffectOnParty: each party member, the hero alone until followers
                // are recruited, but the creator if it is to be left out.
                let duration_type = m.pop_int()?;
                let mut e = self.pop_effect(m)?;
                e.duration = m.pop_float()?;
                e.creator = m.pop_object()?;
                e.ability = m.pop_int()?;
                let exclude_creator = m.pop_int()? != 0;
                e.duration_type = duration_type;
                let member = self.world.hero();
                if !(exclude_creator && member == e.creator) {
                    self.apply_effect(member, e);
                }
            }
            695 => {
                // The damage effect an attack carries: no attacks are played yet, so none.
                m.pop_object()?;
                m.pop_int()?;
                let v = self.keep_effect(EffectData::default());
                m.push(v);
            }
            359 | 371 => {
                // SignalDamage, SetProjectileImpactEvent: combat and projectiles are not played
                // yet.
                m.pop()?;
                m.pop()?;
            }
            370 => {
                // FireHomingProjectile: no projectile is made yet.
                m.pop_int()?;
                m.pop_vector()?;
                m.pop_object()?;
                m.pop_int()?;
                m.pop_object()?;
                m.push(Value::Object(OBJECT_INVALID));
            }
            193 => {
                // FireProjectile: no projectile is made yet.
                m.pop_int()?;
                m.pop_vector()?;
                m.pop_vector()?;
                m.pop_int()?;
                m.pop_int()?;
                m.pop_object()?;
                m.push(Value::Object(OBJECT_INVALID));
            }
            845 => {
                // SetIndividualImpactAOEEvent: an ability's impact on one target, not played yet.
                for _ in 0..5 {
                    m.pop()?;
                }
            }
            _ => unreachable!("arity() lists only these"),
        }
        Ok(())
    }
}

pub(crate) fn arity(command: u16) -> Option<u8> {
    Some(match command {
        19 | 595 | 604 | 612 | 608 | 620 | 605 | 607 | 614 | 682 => 1,
        613 | 621 | 609 | 611 | 683 | 685 | 687 | 689 | 598 | 139 | 90 => 2,
        192 => 1, // GetEffectsFlags
        684 | 686 | 688 | 690 | 655 | 761 | 762 | 727 | 177 | 713 | 91 | 594 => 3,
        593 => 4,
        597 | 596 | 635 | 712 => 6,
        326 => 2,
        681 => 0,
        833 => 4,       // EffectDamage
        634 => 3,       // EffectAreaOfEffect
        835 | 847 => 6, // EffectModifyProperty, EffectModifyPropertyHostile
        834 => 5,       // EffectImpact
        854 | 855 => 1, // ApplyEffectModifyProperty, RemoveEffectModifyProperty
        148 => 6,       // Engine_ApplyEffectOnParty
        695 => 2,       // GetAttackImpactDamageEffect
        359 | 371 => 2, // SignalDamage, SetProjectileImpactEvent
        370 => 5,       // FireHomingProjectile
        193 => 6,       // FireProjectile
        845 => 5,       // SetIndividualImpactAOEEvent
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::machine::{Op, Script};
    use crate::world::{ObjectType, World};

    /// Runs a script for a caller and returns what it left on the stack.
    fn run(world: &mut World, caller: u32, ops: Vec<Op>) -> Vec<Value> {
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = caller;
        machine.run(&script, &mut Functions::new(world)).unwrap();
        machine.stack().to_vec()
    }

    fn effect(world: &World, v: &Value) -> EffectData {
        match v {
            Value::Engine(Engine { kind: EFFECT, id }) => match world.engine(*id) {
                Some(EngineData::Effect(e)) => e.clone(),
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn engine_constructors_fill_the_scripts_fields() {
        let mut world = World::default();
        let c = world.add(ObjectType::Creature, "c", "c", world.module(), [0.0; 3]);
        let weapon = world.add(ObjectType::Item, "w", "w", world.module(), [0.0; 3]);
        // EffectDamage(12.5, 3, 4, 5); EffectImpact(7.0, weapon, 8, 9, 2);
        // EffectAreaOfEffect(11, R"aoe_test", 0); EffectModifyPropertyHostile(5, 1.0, 0, 2.0, 6, 3.0).
        let stack = run(
            &mut world,
            c,
            vec![
                Op::Const(Value::Int(5)),
                Op::Const(Value::Int(4)),
                Op::Const(Value::Int(3)),
                Op::Const(Value::Float(12.5)),
                Op::Action { command: 833, args: 4 },
                Op::Const(Value::Int(2)),
                Op::Const(Value::Int(9)),
                Op::Const(Value::Int(8)),
                Op::Const(Value::Object(weapon)),
                Op::Const(Value::Float(7.0)),
                Op::Action { command: 834, args: 5 },
                Op::Const(Value::Int(0)),
                Op::Const(Value::Resource(Arc::from("aoe_test"))),
                Op::Const(Value::Int(11)),
                Op::Action { command: 634, args: 3 },
                Op::Const(Value::Float(3.0)),
                Op::Const(Value::Int(6)),
                Op::Const(Value::Float(2.0)),
                Op::Const(Value::Int(0)),
                Op::Const(Value::Float(1.0)),
                Op::Const(Value::Int(5)),
                Op::Action { command: 847, args: 6 },
                Op::Retn,
            ],
        );
        let damage = effect(&world, &stack[0]);
        assert_eq!((damage.kind, damage.creator), (TYPE_DAMAGE, c));
        assert_eq!(
            (damage.floats.as_slice(), damage.ints.as_slice()),
            (&[12.5][..], &[3, 4, 5][..])
        );
        let impact = effect(&world, &stack[1]);
        assert_eq!(impact.kind, TYPE_IMPACT);
        assert_eq!(
            (
                impact.floats.as_slice(),
                impact.objects.as_slice(),
                impact.ints.as_slice()
            ),
            (&[7.0][..], &[weapon][..], &[8, 9, 2][..])
        );
        let aoe = effect(&world, &stack[2]);
        assert_eq!((aoe.kind, aoe.ints.as_slice()), (TYPE_AOE, &[11][..]));
        assert_eq!(aoe.strings, ["aoe_test.ncs"]);
        // The second pair's property is 0: it and the third are not taken.
        let hostile = effect(&world, &stack[3]);
        assert_eq!(hostile.kind, TYPE_DECREASE_PROPERTY);
        assert_eq!(
            (hostile.ints.as_slice(), hostile.floats.as_slice()),
            (&[5][..], &[1.0][..])
        );
    }

    #[test]
    fn modify_property_applied_and_removed() {
        let mut world = World::default();
        let c = world.add(ObjectType::Creature, "c", "c", world.module(), [0.0; 3]);
        world.get_mut(c).unwrap().properties.insert((5, VALUE_TOTAL), 10.0);
        // e = EffectModifyProperty(5, 2.0, -1000, 1.5, 0, 0.0); ApplyEffectModifyProperty(e).
        let stack = run(
            &mut world,
            c,
            vec![
                Op::Const(Value::Float(0.0)),
                Op::Const(Value::Int(0)),
                Op::Const(Value::Float(1.5)),
                Op::Const(Value::Int(-1000)),
                Op::Const(Value::Float(2.0)),
                Op::Const(Value::Int(5)),
                Op::Action { command: 835, args: 6 },
                Op::CpTopSp { offset: -4, size: 4 },
                Op::Action { command: 854, args: 1 },
                Op::Retn,
            ],
        );
        // -1000 is above 0 for none: the constructor keeps the first pair alone, as the exe does.
        assert_eq!(effect(&world, &stack[0]).ints, [5]);
        let p = &world.get(c).unwrap().properties;
        assert_eq!((p[&(5, VALUE_MODIFIER)], p[&(5, VALUE_TOTAL)]), (2.0, 12.0));
        // Applying the attributes' change by hand: every attribute's modifier moves.
        let mut all = effect(&world, &stack[0]);
        all.ints.push(ALL_ATTRIBUTES);
        all.floats.push(1.5);
        let all = Value::Engine(Engine {
            kind: EFFECT,
            id: world.keep(EngineData::Effect(all)),
        });
        run(
            &mut world,
            c,
            vec![Op::Const(all.clone()), Op::Action { command: 854, args: 1 }, Op::Retn],
        );
        let p = &world.get(c).unwrap().properties;
        assert_eq!(
            (
                p[&(5, VALUE_MODIFIER)],
                p[&(1, VALUE_MODIFIER)],
                p[&(6, VALUE_MODIFIER)]
            ),
            (5.5, 1.5, 1.5)
        );
        // And removed, both: back where they were.
        run(
            &mut world,
            c,
            vec![
                Op::Const(all),
                Op::Action { command: 855, args: 1 },
                Op::Const(stack[0].clone()),
                Op::Action { command: 855, args: 1 },
                Op::Retn,
            ],
        );
        let p = &world.get(c).unwrap().properties;
        assert_eq!(
            (p[&(5, VALUE_MODIFIER)], p[&(5, VALUE_TOTAL)], p[&(1, VALUE_MODIFIER)]),
            (0.0, 10.0, 0.0)
        );
    }

    #[test]
    fn applied_on_the_party() {
        let mut world = World::default();
        let hero = world.hero();
        // Engine_ApplyEffectOnParty(EFFECT_DURATION_TYPE_PERMANENT, Effect(1013), 0.0, OBJECT_SELF,
        // 0, FALSE), by a creature not in the party.
        let c = world.add(ObjectType::Creature, "c", "c", world.module(), [0.0; 3]);
        run(
            &mut world,
            c,
            vec![
                Op::Const(Value::Int(0)),
                Op::Const(Value::Int(0)),
                Op::Const(Value::Object(0)),
                Op::Const(Value::Float(0.0)),
                Op::Const(Value::Int(1013)),
                Op::Action { command: 19, args: 1 },
                Op::Const(Value::Int(3)),
                Op::Action { command: 148, args: 6 },
                Op::Retn,
            ],
        );
        let on = &world.get(hero).unwrap().effects;
        assert_eq!((on.len(), on[0].kind, on[0].creator, on[0].id), (1, 1013, c, 1));
        assert!(world.get(c).unwrap().effects.is_empty());
    }
}
