//! Effects (dev/plan.md, workstream 8): engine structure 3 (script.ldf), an effect's type, its
//! creator, ability, duration, flags and animation, and its arguments by index, made by `Effect`
//! and its setters and kept on the object it is applied to.
//!
//! Applying and removing, as the exe does it (DAOLib's dev/COMBAT.md, "Effects"): an effect of the
//! engine's own types (1 to 11) is handled natively and raises no event; any other type raises
//! `EVENT_TYPE_APPLY_EFFECT` (33) at once on the target's own event script, the effect as the
//! event's effect 0 (`GetCurrentEffect`), and is kept on the target's list after it unless the
//! script said it does not hold (`SetIsCurrentEffectValid(FALSE)`): during the event the effect is
//! not yet in `GetEffects`. Removing one (`RemoveEffect` and kin, or its time running out) raises
//! `EVENT_TYPE_REMOVE_EFFECT` (34) at once the same way, then takes it out. An instant effect runs
//! its APPLY and is never kept; a temporary one ends at its duration, when the host calls
//! [`expire_effects`].

use crate::events::EventData;
use crate::functions::Functions;
use crate::machine::Machine;
use crate::value::{Engine, OBJECT_INVALID, Value};
use crate::world::{EngineData, ObjectType, World};

/// The type byte of an effect's handle (ENGINE_STRUCTURE_3, 0x10 up).
pub const EFFECT: u8 = 0x13;

/// script.ldf's `EFFECT_DURATION_TYPE_INSTANT`, `_TEMPORARY` and `_DEATH`.
const DURATION_INSTANT: i32 = 1;
const DURATION_TEMPORARY: i32 = 2;
const DURATION_DEATH: i32 = 6;

/// script.ldf's `EVENT_TYPE_APPLY_EFFECT` and `EVENT_TYPE_REMOVE_EFFECT`.
const EVENT_APPLY: i32 = 33;
const EVENT_REMOVE: i32 = 34;

/// The last of the engine's native effect types (1 to 11: VISUAL_EFFECT 4, AOE 5, CAMERA_SHAKE 6,
/// DEATH 7, PARALYZE 8, MOVEMENT_RATE 9, ALPHA 10, MOVEMENT_RATE_DEBUFF 11), which raise no
/// APPLY_EFFECT event.
const LAST_NATIVE: i32 = 11;

/// How deep effect events may raise one another before the next is dropped.
const DEPTH: u32 = 32;

/// events_h's `EVENT_TYPE_DEATH`.
const EVENT_DEATH: i32 = 4;

/// 2da_constants_h's `ABILITY_TRAIT_GHOST`.
const ABILITY_TRAIT_GHOST: i32 = 150_004;

/// How long a death left to the default takes, in seconds: a host that plays no death animation
/// has its creatures' deaths finished this long after the death effect took them (a stand-in for
/// the animation's length, not the game's).
pub const DEATH_DELAY: f64 = 2.0;

/// The `EFFECT_TYPE_*` the engine's own constructors make (effect_constants_h.nss; the exe's
/// ScriptCommand::EFFECT* give the same numbers).
const TYPE_DEATH: i32 = 7;
const TYPE_AOE: i32 = 5;
const TYPE_MODIFY_PROPERTY: i32 = 1012;
const TYPE_DAMAGE: i32 = 1013;
const TYPE_IMPACT: i32 = 1024;
const TYPE_DECREASE_PROPERTY: i32 = 1058;

/// effect_modify_property_h's `EFFECT_MODIFY_PROPERTY_ATTRIBUTE_ALL`: the six attributes, 1 to 6.
const ALL_ATTRIBUTES: i32 = -1000;

/// script.ldf's `PROPERTY_VALUE_TOTAL` and `PROPERTY_VALUE_MODIFIER`.
#[cfg(test)]
const VALUE_TOTAL: i32 = 1;
#[cfg(test)]
const VALUE_BASE: i32 = 2;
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
    /// When a temporary effect ends, on the world's clock (`World::now`, seconds): set when it is
    /// applied, its duration on.
    pub ends: Option<f64>,
}

/// The effect events being run at once, kept on the world because each runs in its own nested
/// `Functions` (and through `HandleEvent`, which hands a copy of the event on to rules_core), so
/// nothing on the script's own `Functions` or event reaches back to the code that raised it.
///
/// `valid` is the validity of the effect whose APPLY_EFFECT (or REMOVE_EFFECT) event is running:
/// set TRUE before the event, written by `SetIsCurrentEffectValid` (the exe writes the effect's
/// own invalid word), read after it. Each raise saves the one before and restores it, so an
/// effect applied from inside another's handler has its own. None while no effect event runs:
/// then `SetIsCurrentEffectValid` writes nothing.
#[derive(Debug, Default)]
pub(crate) struct Running {
    valid: Option<bool>,
    /// The effects whose REMOVE_EFFECT is running (holder, id): a handler removing its own effect
    /// again raises nothing more.
    removing: Vec<(u32, i32)>,
    depth: u32,
}

/// Ends every temporary effect whose time is up by the world's clock (`World::now`), each with its
/// REMOVE_EFFECT event on its holder's script, and finishes each death left in `World::dying`
/// [`DEATH_DELAY`] or more ago ([`finish_death`]). The host calls this each frame, after moving
/// the clock on; nothing else expires effects.
pub fn expire_effects(functions: &mut Functions<'_>) {
    let now = functions.world.now;
    let mut due = Vec::new();
    for holder in functions.world.ids() {
        if functions.world.frozen.contains(&holder) {
            continue;
        }
        if let Some(o) = functions.world.get(holder) {
            due.extend(
                o.effects
                    .iter()
                    .filter(|e| e.ends.is_some_and(|t| t <= now))
                    .map(|e| (holder, e.id)),
            );
        }
    }
    for (holder, id) in due {
        functions.remove_effect(holder, id);
    }
    let finished: Vec<u32> = functions
        .world
        .dying
        .iter()
        .filter(|d| now - d.2 >= DEATH_DELAY)
        .map(|d| d.0)
        .collect();
    for creature in finished {
        finish_death(functions, creature);
    }
}

/// A death's animation begun by the host, `seconds` long: the death is finished
/// ([`finish_death`], by `expire_effects`) when it ends instead of [`DEATH_DELAY`] after it began.
/// A creature not dying is left alone.
pub fn play_death(world: &mut World, creature: u32, seconds: f32) {
    let now = world.now;
    if let Some(d) = world.dying.iter_mut().find(|d| d.0 == creature) {
        d.2 = now + f64::from(seconds) - DEATH_DELAY;
    }
}

/// A creature's death finished, as the exe's death sub-action does when its death animation ends:
/// EVENT_TYPE_DEATH (4) run at once on the creature's own script, its creator the killer (the
/// death effect's creator, as `World::dying` keeps it), and its entry taken out of
/// `World::dying`. `expire_effects` calls this when the death is due (after [`DEATH_DELAY`], or
/// when the animation the host gave [`play_death`] ends); a creature not there is finished with no
/// killer. What the engine does for a party member besides (the party's state) is not read.
pub fn finish_death(functions: &mut Functions<'_>, creature: u32) {
    let dying = &mut functions.world.dying;
    let killer = dying.iter().find(|d| d.0 == creature).map_or(OBJECT_INVALID, |d| d.1);
    dying.retain(|d| d.0 != creature);
    let mut event = EventData::new(EVENT_DEATH);
    event.creator = killer;
    event.target = creature;
    if let Err(error) = functions.run_on_object(creature, event) {
        functions.log.push(format!("death of {creature}: {error}"));
    }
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

    /// Puts an effect on an object, as ApplyEffectOnObject does: on a creature, placeable or item
    /// alone (an area of effect too, when there are any), the rest dropped. Given its id; a
    /// scripted type's APPLY_EFFECT run on the target's script, and dropped if that marked it
    /// invalid; a native type handled here. An instant effect is then gone, the rest kept.
    fn apply_effect(&mut self, target: u32, mut e: EffectData) {
        let now = self.world.now;
        let Some(o) = self.world.get_mut(target) else { return };
        if !matches!(o.kind, ObjectType::Creature | ObjectType::Placeable | ObjectType::Item) {
            return;
        }
        o.next_effect += 1;
        e.id = o.next_effect;
        if e.kind == TYPE_DEATH {
            // The exe's native death handler (0x007A12E0) makes it a death effect first, then
            // raises its APPLY_EFFECT itself, so the scripts' Effects_HandleApplyEffectDeath runs.
            e.duration_type = DURATION_DEATH;
        }
        if e.duration_type == DURATION_TEMPORARY {
            e.ends = Some(now + f64::from(e.duration));
        }
        let scripted = !(1..=LAST_NATIVE).contains(&e.kind) || e.kind == TYPE_DEATH;
        if scripted && !self.raise_effect_event(EVENT_APPLY, target, &e) {
            return;
        }
        if e.kind == TYPE_DEATH {
            self.apply_death_natively(target, e.creator);
        }
        // The other native types (visual effects, areas of effect, camera shakes, paralysis,
        // movement rates, alpha) are kept, so GetHasEffects sees them; what they show or do is
        // not played yet.
        if e.duration_type == DURATION_INSTANT {
            return;
        }
        if let Some(o) = self.world.get_mut(target) {
            o.effects.push(e);
        }
    }

    /// The engine's own work for a death effect (EFFECT_TYPE_DEATH, 7) its script left valid
    /// (the exe's 0x007A12E0, read by lib-agent-2): the target's health 0 (the exe's IsDead is
    /// health at or below 0; Paragon's dead flag follows it), a deathblow it was in ended, and,
    /// for a creature, its death handed to the host. What else the native side removes is not
    /// read: the scripts remove the effects they choose. A placeable's death and a ghost's the
    /// scripts send DEATH for themselves, so they are not handed on.
    fn apply_death_natively(&mut self, target: u32, killer: u32) {
        let now = self.world.now;
        let Some(o) = self.world.get_mut(target) else { return };
        o.properties
            .insert((crate::combat::HEALTH, crate::combat::CURRENT), 0.0);
        o.dead = true;
        if o.current.as_ref().is_some_and(|c| c.kind == crate::commands::DEATHBLOW) {
            o.current = None;
        }
        // The handler's last step queues the death command (ExecuteEffect, static, at the front),
        // which clears the queue (commands.gda's override 2, lib-agent-2's reading): what was
        // queued is dropped with no COMMAND_COMPLETE, and the command under way ends as cleared,
        // its COMMAND_COMPLETE queued with COMMAND_FAILED_COMMAND_CLEARED (-2). The dead do
        // nothing more until the scripts resurrect them.
        let cut_short = if o.kind == ObjectType::Creature {
            o.commands.clear();
            o.current.take()
        } else {
            None
        };
        // A ghost (effect_death_h: HasAbility(ABILITY_TRAIT_GHOST)) is sent DEATH by the script;
        // that the engine's death sub-action is skipped for it too is inferred from the scripts.
        let ghost = o.abilities.contains(&ABILITY_TRAIT_GHOST);
        let creature = o.kind == ObjectType::Creature;
        if let Some(done) = cut_short {
            if let Some(o) = self.world.get_mut(target) {
                o.previous = Some(done.clone());
            }
            self.world.command_completed(target, &done, crate::commands::CLEARED);
        }
        if creature && !ghost && !self.world.dying.iter().any(|d| d.0 == target) {
            self.world.dying.push((target, killer, now));
        }
    }

    /// Takes an effect off its holder by its id, its REMOVE_EFFECT run first on the holder's
    /// script; one not there, or whose REMOVE_EFFECT is already running, is left alone.
    pub(crate) fn remove_effect(&mut self, holder: u32, id: i32) {
        if self.world.effect_events.removing.contains(&(holder, id)) {
            return;
        }
        let Some(e) = self
            .world
            .get(holder)
            .and_then(|o| o.effects.iter().find(|e| e.id == id))
            .cloned()
        else {
            return;
        };
        self.world.effect_events.removing.push((holder, id));
        self.raise_effect_event(EVENT_REMOVE, holder, &e);
        self.world.effect_events.removing.retain(|&r| r != (holder, id));
        if let Some(o) = self.world.get_mut(holder) {
            o.effects.retain(|x| x.id != id);
        }
    }

    /// Takes off an object's effects a test picks, each with its REMOVE_EFFECT.
    fn remove_effects_where(&mut self, holder: u32, pick: impl Fn(&EffectData) -> bool) {
        let ids: Vec<i32> = self.world.get(holder).map_or(Vec::new(), |o| {
            o.effects.iter().filter(|e| pick(e)).map(|e| e.id).collect()
        });
        for id in ids {
            self.remove_effect(holder, id);
        }
    }

    /// Runs an APPLY_EFFECT or REMOVE_EFFECT event at once on an object's own script, the effect
    /// as its effect 0, and says whether the effect still holds after (TRUE unless the script
    /// called `SetIsCurrentEffectValid(FALSE)`). A failing script is logged, not passed on: the
    /// script that applied or removed the effect goes on. Too deep, the event is dropped and the
    /// effect does not hold.
    fn raise_effect_event(&mut self, kind: i32, object: u32, effect: &EffectData) -> bool {
        if self.world.effect_events.depth >= DEPTH {
            self.log.push(format!(
                "effect {} ({}) on {object}: event {kind} raised {DEPTH} deep, not run",
                effect.id, effect.kind
            ));
            return false;
        }
        let mut event = EventData::new(kind);
        // The event's creator as the effect's: inferred, not read.
        event.creator = effect.creator;
        event.target = object;
        event.effects = vec![effect.clone()];
        let previous = self.world.effect_events.valid.replace(true);
        self.world.effect_events.depth += 1;
        let result = self.run_on_object(object, event);
        self.world.effect_events.depth -= 1;
        let valid = std::mem::replace(&mut self.world.effect_events.valid, previous).unwrap_or(true);
        if let Err(error) = result {
            self.log.push(format!(
                "effect {} ({}) on {object}: event {kind}: {error}",
                effect.id, effect.kind
            ));
        }
        valid
    }

    /// The effect of the event running, where it is an effect's (APPLY_EFFECT or REMOVE_EFFECT).
    fn current_effect(&self) -> Option<&EffectData> {
        self.event
            .as_ref()
            .filter(|e| e.kind == EVENT_APPLY || e.kind == EVENT_REMOVE)
            .and_then(|e| e.effects.first())
    }

    /// A modify property effect's changes made to (or, `sign` -1, taken from) a creature's
    /// property modifiers, as the exe's ApplyEffectModifyProperty does: the first pair always,
    /// the second and third while their property is not 0; -1000 for all six attributes. The
    /// totals follow, worked out on each read (properties.rs).
    fn modify_properties(&mut self, object: u32, e: &EffectData, sign: f32) {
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
                self.update_property(object, p, VALUE_MODIFIER, change);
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
                self.remove_effect(target, e.id);
            }
            593 => {
                let target = m.pop_object()?;
                let kind = m.pop_int()?;
                let ability = m.pop_int()?;
                let creator = m.pop_object()?;
                self.remove_effects_where(target, |e| {
                    (kind == 0 || e.kind == kind)
                        && (ability <= 0 || e.ability == ability)
                        && (creator == OBJECT_INVALID || e.creator == creator)
                });
            }
            594 => {
                let target = m.pop_object()?;
                m.pop_int()?;
                m.pop_int()?;
                self.remove_effects_where(target, |_| true);
            }
            139 => {
                let creator = m.pop_object()?;
                let ability = m.pop_int()?;
                for id in self.world.ids() {
                    self.remove_effects_where(id, |e| e.creator == creator && (ability <= 0 || e.ability == ability));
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
                // GetCurrentEffect: the running APPLY_EFFECT or REMOVE_EFFECT event's effect 0;
                // in any other event, none.
                let e = self.current_effect().cloned().unwrap_or_default();
                let v = self.keep_effect(e);
                m.push(v);
            }
            682 => {
                // SetIsCurrentEffectValid: in an APPLY_EFFECT or REMOVE_EFFECT event alone, read
                // by the code that raised it once the event is done (`Running`).
                let valid = m.pop_int()? != 0;
                let running = self.current_effect().is_some();
                if let (true, Some(v)) = (running, self.world.effect_events.valid.as_mut()) {
                    *v = valid;
                }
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
        world.get_mut(c).unwrap().properties.insert((5, VALUE_BASE), 10.0);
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
        let o = world.get(c).unwrap();
        let total = crate::combat::property(o, 5, VALUE_TOTAL);
        assert_eq!((o.properties[&(5, VALUE_MODIFIER)], total), (2.0, 12.0));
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
        let o = world.get(c).unwrap();
        let p = &o.properties;
        assert_eq!(
            (
                p[&(5, VALUE_MODIFIER)],
                crate::combat::property(o, 5, VALUE_TOTAL),
                p[&(1, VALUE_MODIFIER)]
            ),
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

    struct Table(std::collections::HashMap<String, Arc<Script>>);

    impl crate::events::Scripts for Table {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            self.0.get(name).cloned()
        }
    }

    /// An object's event script: prints its event's type, the current effect's type, integer 0
    /// and id, and whether OBJECT_SELF has any effect (`GetHasEffects`); with `reject`, it then
    /// marks the effect invalid (`SetIsCurrentEffectValid(FALSE)`).
    fn handler(reject: bool) -> Arc<Script> {
        let int = |i| Op::Const(Value::Int(i));
        let print = |mut get: Vec<Op>| {
            let mut ops = vec![int(0)];
            ops.append(&mut get);
            ops.push(Op::Action { command: 0, args: 2 });
            ops
        };
        let current = Op::Action { command: 681, args: 0 };
        let mut ops = Vec::new();
        ops.extend(print(vec![
            Op::Action { command: 108, args: 0 },
            Op::Action { command: 111, args: 1 },
        ]));
        ops.extend(print(vec![current.clone(), Op::Action { command: 604, args: 1 }]));
        ops.extend(print(vec![
            int(0),
            current.clone(),
            Op::Action { command: 683, args: 2 },
        ]));
        ops.extend(print(vec![current, Op::Action { command: 614, args: 1 }]));
        ops.extend(print(vec![
            int(0),
            int(0),
            Op::Const(Value::Object(0)),
            Op::Action { command: 177, args: 3 },
        ]));
        if reject {
            ops.extend([int(0), Op::Action { command: 682, args: 1 }]);
        }
        ops.push(Op::Retn);
        Arc::new(Script::assemble("handler", ops))
    }

    fn table() -> Table {
        Table(
            [("keeper", handler(false)), ("rejecter", handler(true))]
                .into_iter()
                .map(|(n, s)| (n.to_string(), s))
                .collect(),
        )
    }

    /// `ApplyEffectOnObject(duration_type, e, target, duration)` by `caller`, `e` an `Effect(kind)`
    /// with integer 0 42; what the scripts printed.
    fn apply(world: &mut World, caller: u32, target: u32, kind: i32, duration_type: i32, duration: f32) -> Vec<String> {
        let ops = vec![
            Op::Const(Value::Int(0)),
            Op::Const(Value::Object(0)),
            Op::Const(Value::Float(duration)),
            Op::Const(Value::Object(target)),
            Op::Const(Value::Int(42)),
            Op::Const(Value::Int(0)),
            Op::Const(Value::Int(kind)),
            Op::Action { command: 19, args: 1 },
            Op::Action { command: 684, args: 3 },
            Op::Const(Value::Int(duration_type)),
            Op::Action { command: 597, args: 6 },
            Op::Retn,
        ];
        run_with(world, caller, ops)
    }

    fn run_with(world: &mut World, caller: u32, ops: Vec<Op>) -> Vec<String> {
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = caller;
        let mut scripts = table();
        let mut functions = Functions::new(world);
        functions.scripts = Some(&mut scripts);
        machine.run(&script, &mut functions).unwrap();
        functions.log
    }

    fn expire(world: &mut World) -> Vec<String> {
        let mut scripts = table();
        let mut functions = Functions::new(world);
        functions.scripts = Some(&mut scripts);
        expire_effects(&mut functions);
        functions.log
    }

    fn creature(world: &mut World, script: &str) -> u32 {
        let c = world.add(ObjectType::Creature, "c", "c", world.module(), [0.0; 3]);
        world.get_mut(c).unwrap().script = script.into();
        c
    }

    #[test]
    fn applied_through_the_targets_script() {
        let mut world = World::default();
        let keeper = creature(&mut world, "keeper");
        let rejecter = creature(&mut world, "rejecter");
        // Valid: the APPLY_EFFECT handler sees the effect, not yet on the list, and it is kept.
        let log = apply(&mut world, keeper, keeper, TYPE_DAMAGE, 3, 0.0);
        assert_eq!(log, ["33", "1013", "42", "1", "0"]);
        assert_eq!(world.get(keeper).unwrap().effects.len(), 1);
        // Marked invalid: dropped.
        let log = apply(&mut world, keeper, rejecter, TYPE_DAMAGE, 3, 0.0);
        assert_eq!(log, ["33", "1013", "42", "1", "0"]);
        assert!(world.get(rejecter).unwrap().effects.is_empty());
        // Instant: its APPLY_EFFECT runs, it is never kept.
        let log = apply(&mut world, keeper, keeper, TYPE_DAMAGE, DURATION_INSTANT, 0.0);
        assert_eq!(log, ["33", "1013", "42", "2", "1"]);
        assert_eq!(world.get(keeper).unwrap().effects.len(), 1);
        // A native type (a visual effect, 4): no event, kept.
        assert!(apply(&mut world, keeper, keeper, 4, 3, 0.0).is_empty());
        assert_eq!(world.get(keeper).unwrap().effects.len(), 2);
        // Not a creature, placeable or item: dropped.
        let module = world.module();
        assert!(apply(&mut world, keeper, module, TYPE_DAMAGE, 3, 0.0).is_empty());
        assert!(world.get(module).unwrap().effects.is_empty());
        // A target with no script: kept, nothing run.
        let bare = creature(&mut world, "");
        assert!(apply(&mut world, keeper, bare, TYPE_DAMAGE, 3, 0.0).is_empty());
        assert_eq!(world.get(bare).unwrap().effects.len(), 1);
        // GetCurrentEffect outside an effect's event: none.
        let log = run_with(
            &mut world,
            keeper,
            vec![
                Op::Const(Value::Int(0)),
                Op::Action { command: 681, args: 0 },
                Op::Action { command: 604, args: 1 },
                Op::Action { command: 0, args: 2 },
                Op::Retn,
            ],
        );
        assert_eq!(log, ["0"]);
    }

    #[test]
    fn removed_and_expired_through_the_holders_script() {
        let mut world = World::default();
        let keeper = creature(&mut world, "keeper");
        apply(&mut world, keeper, keeper, TYPE_DAMAGE, 3, 0.0);
        // RemoveEffect(keeper, the effect): REMOVE_EFFECT runs while it is still on, then it goes.
        let handle = Value::Engine(Engine {
            kind: EFFECT,
            id: world.keep(EngineData::Effect(EffectData {
                id: 1,
                ..EffectData::default()
            })),
        });
        let log = run_with(
            &mut world,
            keeper,
            vec![
                Op::Const(handle),
                Op::Const(Value::Object(keeper)),
                Op::Action { command: 598, args: 2 },
                Op::Retn,
            ],
        );
        assert_eq!(log, ["34", "1013", "42", "1", "1"]);
        assert!(world.get(keeper).unwrap().effects.is_empty());
        // Temporary, 5 s: kept until its time is up, then REMOVE_EFFECT and gone.
        world.now = 10.0;
        apply(&mut world, keeper, keeper, TYPE_DAMAGE, DURATION_TEMPORARY, 5.0);
        assert_eq!(world.get(keeper).unwrap().effects[0].ends, Some(15.0));
        world.now = 14.9;
        assert!(expire(&mut world).is_empty());
        world.now = 15.0;
        assert_eq!(expire(&mut world), ["34", "1013", "42", "2", "1"]);
        assert!(world.get(keeper).unwrap().effects.is_empty());
    }

    #[test]
    fn death_kills_and_hands_the_death_on() {
        let mut world = World::default();
        let killer = creature(&mut world, "");
        let victim = creature(&mut world, "keeper");
        world.now = 1.0;
        // What it was doing and had queued (a wait under way, another queued) is dropped.
        for _ in 0..2 {
            let wait = crate::commands::CommandData {
                kind: crate::commands::WAIT,
                floats: vec![1.0],
                ..Default::default()
            };
            world.add_command(victim, wait);
        }
        world.start_next(victim);
        let log = apply(&mut world, killer, victim, TYPE_DEATH, 3, 0.0);
        assert_eq!(log, ["33", "7", "42", "1", "0"]);
        let o = world.get(victim).unwrap();
        assert!(o.dead && o.current.is_none() && o.commands.is_empty());
        assert_eq!(
            crate::combat::property(o, crate::combat::HEALTH, crate::combat::CURRENT),
            0.0
        );
        // Made a death effect, and kept.
        assert_eq!((o.effects.len(), o.effects[0].duration_type), (1, DURATION_DEATH));
        assert_eq!(world.dying, [(victim, killer, 1.0)]);
        // Left to the default: DEATH runs on the creature's script after DEATH_DELAY, the killer
        // its creator; no effect is current in it.
        world.now = 2.9;
        assert!(expire(&mut world).is_empty());
        world.now = 3.0;
        assert_eq!(expire(&mut world), ["4", "0", "0", "0", "1"]);
        assert!(world.dying.is_empty());
        // A death whose animation the host plays (3.5 s from 4.0) is finished when it ends.
        let other = creature(&mut world, "keeper");
        world.now = 4.0;
        apply(&mut world, killer, other, TYPE_DEATH, 3, 0.0);
        play_death(&mut world, other, 3.5);
        world.now = 7.4;
        assert!(expire(&mut world).is_empty());
        world.now = 7.5;
        assert_eq!(expire(&mut world), ["4", "0", "0", "0", "1"]);
        // A death its script marks invalid kills no one.
        let spared = creature(&mut world, "rejecter");
        apply(&mut world, killer, spared, TYPE_DEATH, 3, 0.0);
        let o = world.get(spared).unwrap();
        assert!(!o.dead && o.effects.is_empty() && world.dying.is_empty());
    }
}
