//! An effect applied to its holder and removed: made, kept, its events raised, its properties modified, and an item's
//! visual effects.

use super::animation::{DEATH_PRIORITY, PARALYZE_FLAGS, PARALYZE_PRIORITY, TYPE_PARALYZE};
use super::death::{TYPE_SIMULATE_DEATH, death_animation};
use super::manager::{EffectFilter, Test};
use super::{
    DURATION_DEATH, DURATION_INNATE, DURATION_INSTANT, DURATION_PERMANENT, DURATION_TEMPORARY, EffectData, LAST_NATIVE,
    TABLE_EFFECTS, TYPE_AOE, TYPE_DEATH, TYPE_UPKEEP, TYPE_VISUAL_EFFECT, VALUE_MODIFIER, put,
};
use crate::vm::events::EventData;
use crate::vm::functions::Functions;
use crate::vm::value::OBJECT_INVALID;
use crate::world::{ObjectType, World};

/// script.ldf's `EVENT_TYPE_APPLY_EFFECT` and `EVENT_TYPE_REMOVE_EFFECT`.
pub(super) const EVENT_APPLY: i32 = 33;
pub(super) const EVENT_REMOVE: i32 = 34;

/// How deep effect events may raise one another before the next is dropped.
const DEPTH: u32 = 32;

/// effect_modify_property_h's `EFFECT_MODIFY_PROPERTY_ATTRIBUTE_ALL`: the six attributes, 1 to 6.
pub(super) const ALL_ATTRIBUTES: i32 = -1000;

/// The native visual effect's start (0x007A00A0, effect_access.md): its row (int 0) also in engine int 2, its holder (an
/// area for one at a location) in object 0.
fn start_visual(e: &mut EffectData, holder: u32) {
    let row = e.ints.first().copied().unwrap_or(0);
    put(&mut e.engine.ints, 2, 0, row);
    put(&mut e.objects, 0, OBJECT_INVALID, holder);
}

/// The manager's type 2, whose apply (`ApplyEffectType2` 0x007A01A0) writes this in the effect's engine int 0.
const TYPE_2: i32 = 2;
const TYPE_2_ENGINE_INT: i32 = 0x47B;

/// `SEffectsHolder::HasTopDeathEffect(requireFlag3)` (0x0079F4A0): the holder's top effect (its slot 17's list, +0x158),
/// chosen over every effect listed, invalid ones too, is there (0x0079F4B4), of the death duration (0x0079F4BA, +0x28 == 6)
/// and valid (0x0079F4C0, +0x48 == 0); with `require_flag3` (0x0079F4C9) its flag 3 must also be 1 (0x0079F4CB
/// `CDataArrays::GetFlag(+0x54, 3)`), which the death's end sets as DEATH is raised ([`super::death::DEATH_RAISED_MARK`]).
pub fn has_top_death_effect(o: &crate::world::Object, require_flag3: bool) -> bool {
    super::animation::top_animation_effect(o).is_some_and(|t| {
        t.duration_type == DURATION_DEATH
            && !t.invalid
            && (!require_flag3 || t.marks.get(super::death::DEATH_RAISED_MARK) == Some(&1))
    })
}

/// [`has_top_death_effect`] or a simulated death held: the apply of a SimulateDeath calls the holder's death hook only without
/// them (0x007A0E30: `!HasTopDeathEffect(holder, false) && !HasSimulateDeath(0)`).
fn holds_death_state(o: &crate::world::Object) -> bool {
    has_top_death_effect(o, false) || o.effects.iter().any(|x| x.kind == TYPE_SIMULATE_DEATH && !x.invalid)
}

/// Whether the effects manager has handlers for a type (`InitHandlerTables` 0x007A1820: apply and remove entries for 1, 2 and
/// 4 to 11; 0 and 3 have none, and a type above 11 is a script's). A type with a handler is applied by it (RaiseApplyEffect
/// is that handler's own business) and removed by it alone; one without raises APPLY_EFFECT and REMOVE_EFFECT.
pub(super) fn has_handler(kind: i32) -> bool {
    matches!(kind, 1 | 2 | 4..=11)
}

/// What `EffectsManager::RemoveEffect` (0x007A08E0) does around the handler for any effect removed, kept or ended: the
/// follow list and the revive.
pub(super) fn remove_effect_tail(world: &mut World, holder: u32, e: &EffectData) {
    // `EffectsManager::RemoveEffect` (0x007A08E0): an effect with its flag 3 set (a death's, once DEATH was raised) takes its
    // holder off the explore camera's follow list (0x007A0928, `SetObjectFollowed(id, false)`).
    if e.marks.get(super::death::DEATH_RAISED_MARK) == Some(&1) {
        world.interface.camera_followed.retain(|&c| c != holder);
    }
    // A SIMULATE_DEATH effect removed with no top death effect and no other simulated death left calls the holder's slot 0x7C
    // (0x007A09B0, the holder's OnRevive): its part the script world holds is the AI level (the look-at, obstacle and physics
    // controller are the host's, from state), as the revive of a health change has it (combat.rs `revive`).
    if e.kind == TYPE_SIMULATE_DEATH && world.get(holder).is_some_and(|o| !holds_death_state(o)) {
        crate::party::update_ai_level(world, holder);
    }
}

impl Functions<'_> {
    /// A new effect of a type, its id the next of the game's (0 for type 0): `CGameEffect::CGameEffect` (0x00A652A0), which
    /// takes `s_nextEffectId`, 1 where it was -1, and reads the row of effects.gda.
    pub(crate) fn new_effect(&mut self, kind: i32, creator: u32) -> EffectData {
        let id = if kind == 0 {
            0
        } else {
            let running = &mut self.world.effect_events;
            running.last_id = match running.last_id.wrapping_add(1) {
                -1 | 0 => 1,
                n => n,
            };
            running.last_id
        };
        // The effect's constructor reads its row of effects.gda (`CGameEffect::ReadEffectRow` 0x00A650C0, CALL at 0x00A6533E) only for a type of 12 and
        // up (`JL` at 0x00A650E2 skips the native types, 0 to 11): `Priority` into +0x38 (0x00A650F5), `Animation` into +0x34 and `Flags` into
        // +0x3C. A native type keeps the constructor's 0 and its handler sets what it sets (the paralysis's 0xFF and 998, the
        // death's animation and 999), so `GetEffectsFlags` and the engine's own refusals see the row's of a scripted effect
        // only, the scripts' EffectStun as the native paralysis.
        let row = |column: &str| {
            self.data
                .and_then(|d| d.m2da_int(TABLE_EFFECTS, column, kind, ""))
                .unwrap_or(0)
        };
        let (flags, animation, priority) = if kind <= LAST_NATIVE {
            (0, 0, 0)
        } else {
            (row("Flags"), row("Animation"), row("Priority"))
        };
        EffectData {
            id,
            kind,
            creator,
            flags,
            animation,
            priority,
            ..EffectData::default()
        }
    }

    /// The tail of the script command ApplyEffectOnObject (handler 0x0065CA20, 0x0065CAFB..0x0065CB07): the object's type
    /// gate, then the effect given to its holder ([`Self::hold_effect`], `EffectsManager::AddEffect` 0x007A1920). Not the
    /// exe's `EffectsManager::ApplyEffect` (0x007A0E30, [`Self::apply_effect`]), which hold_effect calls: that one runs the
    /// effect's handler, this one chooses whether the holder takes it. Callers that apply an effect without the command (an
    /// item's property, a party member) use it too. Puts an effect on an object: on a creature, placeable, item or area of effect
    /// alone, the rest dropped. Given its id; a
    /// scripted type's APPLY_EFFECT run on the target's script, and dropped if that marked it
    /// invalid; a native type handled here. An instant effect is then gone, the rest kept.
    pub(crate) fn apply_effect_on_object(&mut self, target: u32, e: EffectData) {
        let Some(o) = self.world.get(target) else { return };
        if !matches!(
            o.kind,
            ObjectType::Creature | ObjectType::Placeable | ObjectType::Item | ObjectType::AreaOfEffect
        ) {
            return;
        }
        self.hold_effect(target, e);
    }

    /// Puts an effect on whatever holds it (an object, or an area for one applied at a location), as
    /// `EffectsManager::AddEffect` (0x007A1920) does: its result `r` starts as the effect's invalid word (+0x48); a second
    /// valid effect of duration type 6 makes it 1 (`EffectList::CollectMatchingEffects` 0x00A64950 over duration type 6, the
    /// invalid ones left out: includeInvalid 0); with `r` still 0 the effect is applied ([`Self::apply_effect`],
    /// `EffectsManager::ApplyEffect` 0x007A0E30); a 1 marks it invalid (`SetInvalidWord(1)`); and then, whatever the result,
    /// it is put in the holder's list (`EffectList::AddEffect` 0x00A64900). So a refused or instant effect is listed too,
    /// invalid or not, until the holder's next age drops it ([`crate::effects::expire_effects`], `AgeEffect` 0x007A0B10).
    /// The type-6 test comes before the death's rewrite of the duration type below: it is the duration the caller gave.
    pub(super) fn hold_effect(&mut self, target: u32, mut e: EffectData) {
        if self.world.get(target).is_none() {
            return;
        }
        let death_held = e.duration_type == DURATION_DEATH
            && self.world.get(target).is_some_and(|o| {
                o.effects
                    .iter()
                    .any(|x| x.duration_type == DURATION_DEATH && !x.invalid)
            });
        let kept = if e.invalid || death_held {
            e.invalid = true;
            false
        } else {
            self.apply_effect(target, &mut e)
        };
        let (id, kind) = (e.id, e.kind);
        let Some(o) = self.world.get_mut(target) else { return };
        o.effects.push(e);
        // What follows the add for an effect the apply kept: the host's visual and pose, and the upkeep sum.
        if kept {
            self.world.effect_poses.push((target, id, true));
            self.upkeep_sum(target, kind, None);
        }
    }

    /// `EffectsManager::ApplyEffect` (0x007A0E30) on an effect about to be listed: whether it was applied and stands (its
    /// answer 0 on a valid effect that is not INSTANT; an instant one is played and listed, then dropped by its first age).
    /// Its first test (0x007A0E58..0x007A0E85): an effect already invalid, or of type 0, is marked invalid and answers 3,
    /// applied in no part. Then a type whose row has effects.gda's `CameraFollow` (the column hash 0xB996F185, read with
    /// `CRules::GetBool(0x88, …)` at 0x007A0EA4) has the effect's flag 3 set (`CDataArrays::SetFlag(3, 1)`, 0x007A0ED7); the
    /// explore camera's follow of the holder (`SetObjectFollowed`) is the host's (camera/explore.rs).
    fn apply_effect(&mut self, target: u32, e: &mut EffectData) -> bool {
        let now = self.world.now;
        if e.kind == 0 {
            e.invalid = true;
            return false;
        }
        let follows = self
            .data
            .and_then(|d| d.m2da_int(TABLE_EFFECTS, "CameraFollow", e.kind, ""))
            .is_some_and(|f| f != 0);
        if follows {
            put(&mut e.marks, super::death::DEATH_RAISED_MARK, 0, 1);
        }
        if e.kind == TYPE_PARALYZE {
            // The paralysis handler (`EffectsManager::ApplyParalyze` 0x007A05B0) sets the effect's flags and priority itself, the
            // constructor having read no row for a native type.
            e.flags = PARALYZE_FLAGS; // 0x007A05C9
            e.priority = PARALYZE_PRIORITY; // 0x007A05D0
        }
        if e.kind == TYPE_DEATH {
            e.priority = DEATH_PRIORITY; // `EffectsManager::ApplyDeathEffectHandler` 0x007A1326
            // The exe's native death handler (0x007A12E0) makes it a death effect first, then
            // raises its APPLY_EFFECT itself, so the scripts' Effects_HandleApplyEffectDeath runs.
            e.duration_type = DURATION_DEATH;
            // Its step 2 (DAOLib dev/COMBAT.md, "The type-7 apply handler"): the death's animation (+0x34) from
            // 0x005CA740(int 0, int 1 == 0); an unsync death (int 1 is 0) has its engine int 3 (the +0x54 array) set to
            // 1, which sub-action 51 (0x007AAC10) reads to tell it from a deathblow's sync death.
            let row = e.ints.first().copied().unwrap_or(0);
            let unsync = e.ints.get(1).copied().unwrap_or(0) == 0;
            e.animation = death_animation(self.data, row, unsync);
            if unsync {
                put(&mut e.engine.ints, 3, 0, 1);
            }
        }
        if e.kind == TYPE_VISUAL_EFFECT {
            start_visual(e, target);
        }
        // A temporary effect's age is the manager's update step added to its elapsed time (`EffectsManager::Update` 0x007A1500 runs
        // `AgeEffect` 0x007A0B10 over every effect, which here is the end time on the world's clock, so no pass is made; `CGameEffect::AddElapsed`
        // 0x0079F2A0 clamping it to the duration), and it ends when the two are equal: the same as an end time on the world's clock.
        if e.duration_type == DURATION_TEMPORARY {
            e.ends = Some(now + f64::from(e.duration));
        }
        let scripted = !has_handler(e.kind) || e.kind == TYPE_DEATH;
        // A refused sync effect is marked invalid (0x007A0F21..0x007A10FA) and raises no APPLY_EFFECT (the raise is gated on
        // +0x48 at 0x007A1104); a script that marks it invalid in its APPLY_EFFECT leaves it so. Either way the apply goes on
        // to the upkeep sum and the lengthening below and answers 3 at the invalid test (0x007A1260).
        if scripted && self.sync_refused(target, e) {
            e.invalid = true;
        } else if scripted && !self.raise_effect_event(EVENT_APPLY, target, e) {
            e.invalid = true;
            // The sum still counts the refused effect (no test of the invalid word after the script, 0x007A1114).
            self.upkeep_sum(target, e.kind, Some(e));
        }
        if e.invalid {
            self.animate_effect(target, e);
            return false;
        }
        if e.kind == TYPE_DEATH {
            self.apply_death_natively(target, e.creator);
        }
        // The handler's result for a type with a handler in the manager's table (0x007A0E30 returns it, and
        // `EffectsManager::AddEffect` 0x007A1920 marks the effect invalid on a 1 and lists it all the same): a screen shake
        // answers 1 unless it is temporary (`ApplyCameraShake` 0x0079F300); the other handlers answer 0. The handlers that
        // change a holder's numbers (movement rate, alpha: 0x007A0610, 0x007A06F0) or hand the host a shake (manager.rs) run
        // here, before the effect is listed; type 2's (0x007A01A0) sets engine int 0 and starts its visual as type 4's does.
        if e.kind == TYPE_2 {
            put(&mut e.engine.ints, 0, 0, TYPE_2_ENGINE_INT);
            // The LootShimmer option's byte, zero at 0x007A01CD: the handler answers 0 and starts no visual.
            if self.world.interface.loot_shimmer {
                start_visual(e, target);
            }
        }
        if self.world.apply_native_numbers(target, e) == 1 {
            e.invalid = true;
            return false;
        }
        // An instant effect with an animation whose type the holder already holds is marked invalid (0x007A11F0..0x007A1203).
        if !self.animate_effect(target, e) {
            e.invalid = true;
            return false;
        }
        // EFFECT_TYPE_SIMULATE_DEATH (0x415), with no top death effect and no simulated death held: the holder's slot 0x78,
        // `SEffectsHolder_OnDeath` 0x006B3620 (the look-at neutral, the movement stopped, the corpse no obstacle: the host's, from
        // `World::death_notices`), before the effect is queued (0x007A1226).
        if e.kind == TYPE_SIMULATE_DEATH && self.world.get(target).is_some_and(|o| !holds_death_state(o)) {
            self.world.death_notices.push(target);
            // The holder's slot 0x78 ends in `RefreshTriggerMembership` (0x006B367D), inside the call.
            if self
                .world
                .get(target)
                .is_some_and(|o| o.kind == crate::world::ObjectType::Creature)
            {
                crate::combat::aoe::refresh_trigger_membership(self.world, target);
            }
        }
        // The apply's last step for an effect still valid (0x007A0E30: +0x48 tested at 0x007A1260, the call at 0x007A129E), and
        // the death handler's (0x007A12E0, at 0x007A13EC): the holder's slot 0x1C, which may queue ExecuteEffect. It comes
        // before the effect is listed: the manager's apply 0x007A0E30 has no list add (0x0079F180 at 0x007A12A2 is
        // `TryStartEffectAnimation`, which starts a sync animation through holder slots 0x68 and 0x70, the host's); the add is the
        // caller's (`EffectsManager::AddEffect` 0x007A1920, after the apply returns), so the top effect it compares with is another.
        self.execute_effect(target, e);
        // EFFECT_TYPE_AOE's native handler (0x007A0230): its area of effect made, its id in the effect's object 0 (aoe.rs).
        if e.kind == TYPE_AOE {
            self.apply_area_of_effect(target, e);
        }
        // An instant effect is listed like any other and dropped silently by the holder's first age after it (`AgeEffect`
        // 0x007A0B10 answers 1 for an INSTANT effect started); its visual is the host's to play once, never held.
        if e.duration_type == DURATION_INSTANT {
            if e.kind == TYPE_VISUAL_EFFECT {
                self.world.instant_visuals.push((target, e.clone()));
            }
            return false;
        }
        // A visual effect's own row (its int 0), else the row any held effect carries in its engine int 2
        // (EffectsHolder::RaiseApplyEffect 0x0079FE90, `EffectData::visual_row`).
        let row = if e.kind == TYPE_VISUAL_EFFECT {
            e.ints.first().copied()
        } else {
            e.visual_row()
        };
        if let Some(row) = row {
            self.world.applied_visuals.push((target, e.id, row));
        }
        true
    }

    /// After an apply or removal of an upkeep effect (type 0x3F8) the engine sums float 0 of the holder's upkeep effects and
    /// hands the sum to holder slot 0x80, `AbilityUpkeepCost` (0x007A1114-0x007A11C9 on apply, 0x007A09B2-0x007A0A63 on
    /// removal; DAOLib CB readings, 2026-11-02). `refused` is an applied effect the script refused: not listed, yet counted.
    /// An effect whose id is the changed one's is not summed twice.
    /// The sum as the removal of effect `id` computes it (0x007A09B2: that one's id left out), the effect still listed.
    pub(super) fn upkeep_sum_without(&mut self, holder: u32, id: i32) {
        let Some(o) = self.world.get_mut(holder) else { return };
        o.creature.ability_upkeep_cost = o
            .effects
            .iter()
            .filter(|e| e.kind == TYPE_UPKEEP && e.id != id)
            .map(|e| e.floats.first().copied().unwrap_or(0.0))
            .sum();
    }

    fn upkeep_sum(&mut self, holder: u32, kind: i32, refused: Option<&EffectData>) {
        if kind != TYPE_UPKEEP {
            return;
        }
        let Some(o) = self.world.get_mut(holder) else { return };
        let float0 = |e: &EffectData| e.floats.first().copied().unwrap_or(0.0);
        let sum = refused.map_or(0.0, float0)
            + o.effects
                .iter()
                .filter(|e| e.kind == TYPE_UPKEEP && refused.is_none_or(|r| r.id != e.id))
                .map(float0)
                .sum::<f32>();
        o.creature.ability_upkeep_cost = sum;
    }

    /// Takes an effect off its holder by its id, its REMOVE_EFFECT run first on the holder's
    /// script; one not there, or whose REMOVE_EFFECT is already running, is left alone.
    pub(crate) fn remove_effect(&mut self, holder: u32, id: i32) {
        self.end_effect(holder, id, true);
    }

    /// `EffectsManager::EndEffect` (0x007A0A90) with the holder's events byte given: `events` off (a holder being destroyed,
    /// 0x007A16F0) raises no REMOVE_EFFECT, the native handler still running.
    pub(super) fn end_effect(&mut self, holder: u32, id: i32, events: bool) {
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
        // Its invalid word set as its removal begins (0x007A0A90, effect_access.md): in its
        // REMOVE_EFFECT it reads invalid, and GetHasEffects passes over it.
        let mut e = e;
        e.invalid = true;
        if let Some(o) = self.world.get_mut(holder) {
            for x in o.effects.iter_mut().filter(|x| x.id == id) {
                x.invalid = true;
            }
        }
        // RemoveEffect (0x007A08E0, at 0x007A0950-0x007A096C): a type with a handler in the manager's table (1, 2, 4 to 11) is
        // removed by that handler alone and raises nothing (the stubs of 1 and 6 answer 1; 2, 4 and 8 stop the visual,
        // 0x007A0150; 5 asks its area of effect to end, below; 9 to 11 recompute the movement rate or the alpha without
        // the effect, 0x007A0690, 0x0079FA30, whose holder slots are the host's here). The death effect's handler
        // (0x007A1410) raises REMOVE_EFFECT itself, first. Any other type, type 3 included, has the event raised
        // (RaiseRemoveEffect 0x007A0840, at 0x007A0975).
        self.raise_remove_effect(holder, &e, events);
        self.world.remove_native_numbers(holder, &e);
        if let Some(o) = self.world.get_mut(holder) {
            o.effects.retain(|x| x.id != id);
        }
        self.world.effect_poses.push((holder, id, false));
        self.upkeep_sum(holder, e.kind, None);
        remove_effect_tail(self.world, holder, &e);
        // The death effect's remove handler (0x007A1410, table entry 7) walks the three matchers (duration type 5, type 4,
        // not invalid) with the apply 0x007A0E30 as callback: each innate visual effect applied again, its start
        // (0x007A00A0, since +0x74 is -1) making a new visual. The removal 0x007A0A90 marked the death effect invalid
        // first (above), so the "dead" refusal 0x0079F4A0 does not hold. The handler raises REMOVE_EFFECT first, then
        // restarts the visuals. Inferred: "applied again" is `start_visual` and a new `applied_visuals` entry for the host.
        if e.kind == TYPE_DEATH {
            self.restart_innate_visuals(holder);
        }
        // EFFECT_TYPE_AOE's remove handler (0x007A0520, from the manager's table at 0x007A1840; DAOLib
        // dev/script_commands/aoe.md) asks the area of effect its apply made, the effect's object 0, to be destroyed.
        if e.kind == TYPE_AOE
            && let Some(&aoe) = e.objects.first()
        {
            self.area_of_effect_effect_removed(aoe);
        }
    }

    /// `EffectsManager::RaiseRemoveEffect` (0x007A0840): the event raised for a type the manager has no handler for (the death
    /// effect's own handler, 0x007A1410, raises it as well), unless the holder's events byte is off (+4, 0x007A0852).
    pub(super) fn raise_remove_effect(&mut self, holder: u32, e: &EffectData, events: bool) {
        if events && (!has_handler(e.kind) || e.kind == TYPE_DEATH) {
            self.world.effect_events.removing.push((holder, e.id));
            self.raise_effect_event(EVENT_REMOVE, holder, e);
            self.world.effect_events.removing.retain(|&r| r != (holder, e.id));
        }
    }

    /// The death effect's removal putting a creature's crust back (0x007A1410): each valid innate visual effect applied
    /// again, its stopped mark cleared and its visual started.
    pub(super) fn restart_innate_visuals(&mut self, holder: u32) {
        let Some(o) = self.world.get_mut(holder) else { return };
        let mut started = Vec::new();
        for e in o
            .effects
            .iter_mut()
            .filter(|e| e.kind == TYPE_VISUAL_EFFECT && e.duration_type == DURATION_INNATE && !e.invalid)
        {
            e.visual_stopped = false;
            e.visual_fitted = false;
            start_visual(e, holder);
            started.push((holder, e.id, e.ints.first().copied().unwrap_or(0)));
        }
        self.world.applied_visuals.extend(started);
    }

    /// The apply's sync rules (`crate::sync::refusal`, 0x007A0E30 at 0x007A0F21..0x007A10FA), before the APPLY_EFFECT:
    /// a refused sync effect is made invalid, not kept and raises nothing, and its creator's effects of its ability by it
    /// are removed (0x007A0C90; a victim's GRABBED refused ends the grabber's GRABBING, and with it the grab).
    fn sync_refused(&mut self, holder: u32, e: &EffectData) -> bool {
        let Some(data) = self.data else { return false };
        let Some((why, outranked)) = crate::sync::refusal(self.world, data, holder, e) else {
            return false;
        };
        self.log.push(format!(
            "effect {} of ability {} on {holder} refused: {why}",
            e.kind, e.ability
        ));
        // The two refusals end the same pair of effects from different ends (0x007A0E30): an effect outranked by the
        // holder's top has its creator's effects of its ability and creator removed (0x007A0FD1: the object of +0x40); one
        // whose partner stands too far has the partner's (0x007A1096: the object of `SyncPartner`).
        let (creator, ability) = (e.creator, e.ability);
        let ends = if outranked {
            creator
        } else {
            crate::sync::partner(holder, e)
        };
        self.remove_effects_where(ends, |x| x.ability == ability && x.creator == creator);
        true
    }

    /// Takes off an object's effects a test picks, each with its REMOVE_EFFECT: never one the
    /// removals by filter leave be (`remove_matching_effects`: not one ended already, nor an equipped, innate or death effect).
    pub(super) fn remove_effects_where(&mut self, holder: u32, pick: impl Fn(&EffectData) -> bool) {
        let pick = |e: &EffectData| pick(e);
        let filter = EffectFilter::default()
            .require(Test::Invalid(false))
            .require(Test::When(&pick));
        self.remove_matching_effects(holder, filter, false);
    }

    /// AddItemVisualEffect (0x0065D4A0, DAOLib dev/script_commands/effect_access.md, read 2026-10-29 by lib-agent-2): a
    /// permanent visual effect of the row, the item its own creator; on an equipped item applied at once through its
    /// holder (0x007A1A20; the exe's test is the item's owner +0x4A8, set when equipped), else only stored in the item's
    /// effect record (+0x158, 0x00A64900 at 0x0065D59B), not run: the record is the object's ordinary one (`effects`),
    /// which the on-equip replays ([`Self::replay_item_effects`]). Not an item: nothing. The row is not checked.
    pub(crate) fn add_item_visual_effect(&mut self, item: u32, vfx: i32) {
        let Some(owner) = self.world.get(item).and_then(|o| o.item.as_ref()).map(|i| i.owner) else {
            return;
        };
        let mut e = self.new_effect(TYPE_VISUAL_EFFECT, item);
        e.duration_type = DURATION_PERMANENT;
        e.ints = vec![vfx];
        // ADDITEMVFX (0x0065D4A0) makes a type-4 effect of duration type 3 and tests the item's +0x4A8, its owner
        // (the CCItem virtual 0x00753E70 answers it): its only stores are the on-equip's creature id (0x006C17B0) and -1
        // from the on-unequip (0x006C1A28) and the item's set-up (0x00752F5C, 0x00758B7F). The on-equip and on-unequip
        // run for the active set alone, so an item stored in another weapon set has -1 and its effect is pending.
        let equipped = self
            .world
            .get(owner)
            .is_some_and(|o| o.equipped.values().any(|&x| x == item));
        if equipped {
            self.hold_effect(item, e);
        } else if let Some(o) = self.world.get_mut(item) {
            o.effects.push(e);
        }
    }

    /// The item holder's slot 5 (0x007A17D0), which the on-equip (0x006C16E0, at 0x006C1859-0x006C1864) calls for a slot
    /// other than the weapons' 0, 1 and 2, after the owner, the appearance and the wield and before the stats' recompute
    /// and EQUIP (effect_access.md, AddItemVisualEffect's State): every effect of the item's record replayed through
    /// 0x007A1650 and the apply 0x007A0E30, so a visual effect's start (the type-4 handler 0x007A00A0) runs again, the item
    /// its holder. The record is not added to. The on-unequip's slot 6 (0x007A1710) stops the visual effects and keeps
    /// them, which here is the host's: it draws an item's effects only while it is drawn on its wearer.
    pub(crate) fn replay_item_effects(&mut self, item: u32) {
        let Some(o) = self.world.get_mut(item) else { return };
        let mut started = Vec::new();
        for e in o.effects.iter_mut().filter(|e| e.kind == TYPE_VISUAL_EFFECT) {
            start_visual(e, item);
            started.push((item, e.id, e.ints.first().copied().unwrap_or(0)));
        }
        self.world.applied_visuals.extend(started);
    }

    /// RemoveItemVisualEffect (0x006747F0) by an effect's id (not a row: the ids
    /// GetItemVisualEffectsIDs gives), or RemoveAllItemVisualEffects (0x006748E0) with none: the
    /// item's visual effects of duration 1 to 3, each with its REMOVE_EFFECT; the walk starts from the item's one record
    /// (+0x158), so an effect stored while unequipped goes too (inferred: effect_access.md, the filter walk not stepped
    /// through). Not an item: nothing.
    pub(crate) fn remove_item_visual_effects(&mut self, item: u32, id: Option<i32>) {
        if self.world.get(item).is_some_and(|o| o.item.is_some()) {
            self.remove_effects_where(item, |e| e.kind == TYPE_VISUAL_EFFECT && id.is_none_or(|id| e.id == id));
        }
    }

    /// Runs an APPLY_EFFECT or REMOVE_EFFECT event at once on an object's own script, the effect
    /// as its effect 0, and says whether the effect still holds after (TRUE unless the script
    /// called `SetIsCurrentEffectValid(FALSE)`). A failing script is logged, not passed on: the
    /// script that applied or removed the effect goes on. Too deep, the event is dropped and the
    /// effect does not hold.
    pub(super) fn raise_effect_event(&mut self, kind: i32, object: u32, effect: &EffectData) -> bool {
        if self.world.effect_events.depth >= DEPTH {
            self.log.push(format!(
                "effect {} ({}) on {object}: event {kind} raised {DEPTH} deep, not run",
                effect.id, effect.kind
            ));
            return false;
        }
        let mut event = EventData::new(kind);
        // The exe's APPLY_EFFECT and REMOVE_EFFECT (0x0079FE90, 0x007A0840) are made by the CScriptEvent
        // constructor (0x0069BAC0), whose creator and target are OBJECT_INVALID: the effect's creator is
        // not copied (a script reads it with GetEffectCreator). The runner, slot 0x28 of the holder (the object's
        // +0x70: 0x0069A130, a thunk to CCObject::RunEventScript 0x00698960), ends in 0x006985F0, which sets an
        // OBJECT_INVALID target to the object before the script runs (events.md), as `deliver` does.
        event.creator = OBJECT_INVALID;
        event.target = OBJECT_INVALID;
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
    pub(super) fn current_effect(&self) -> Option<&EffectData> {
        self.event
            .as_ref()
            .filter(|e| e.kind == EVENT_APPLY || e.kind == EVENT_REMOVE)
            .and_then(|e| e.effects.first())
    }

    /// A modify property effect's changes made to (or, `sign` -1, taken from) a creature's
    /// property modifiers, as the exe's ApplyEffectModifyProperty does: the first pair always,
    /// the second and third while their property is not 0; -1000 for all six attributes. The
    /// totals follow, worked out on each read (properties.rs).
    pub(super) fn modify_properties(&mut self, object: u32, e: &EffectData, sign: f32) {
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
    pub(super) fn effects_on(&self, object: u32, kind: i32, ability: i32, creator: u32) -> Vec<EffectData> {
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
}
