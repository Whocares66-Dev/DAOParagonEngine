//! `CCCombatData`'s attack records: each hand's result and the swing they make.

use crate::game::combat::attack::RESULT_MISS;
use crate::game::effects::EffectData;
use crate::scripting::value::OBJECT_INVALID;

/// How many impact effects an attacker keeps for `GetAttackImpactDamageEffect`: `CCCombatData::StoreImpactEffect`
/// (0x007C3840, read 2026-11-06) drops the oldest once a push leaves more than 5.
pub(crate) const KEPT_EFFECTS: usize = 5;

/// One hand's record of an attack, as `SetAttackResult` leaves it: the result (`COMBAT_RESULT_*`,
/// 0 for no attack with the hand), the target (the attack command's object 0), and the id of its
/// damage effect (0 for a miss, which keeps none).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hand {
    pub result: i32,
    /// The target's object id; `AttackRecord::GetTarget` (0x006A0480) is the object by this id (none for no record), here `World::get`.
    pub target: u32,
    pub effect: i32,
}

impl Hand {
    /// A hand's record as every command's end leaves it (`Commands::EndShared` 0x00746900, 0x00746A97-0x00746AB5): result 0,
    /// target and effect -1, so a later impact frame raises nothing (DAOLib dev/TURN_BASED.md, "A soft ClearAllCommands
    /// mid-swing").
    pub const RESET: Hand = Hand {
        result: 0,
        target: OBJECT_INVALID,
        effect: -1,
    };
}

impl Default for Hand {
    fn default() -> Self {
        Self {
            result: 0,
            target: OBJECT_INVALID,
            effect: 0,
        }
    }
}

/// An attacker's record of its swing (the exe's combat record, `0x006A0160` and `0x006A0170`
/// for the main and off hand), the times the scripts set, and the damage effects kept for the
/// impacts by id.
#[derive(Clone, Debug, Default)]
pub struct AttackRecord {
    pub hands: [Hand; 2],
    /// `SetAttackDuration`'s seconds, and `SetAimLoopDuration`'s.
    pub duration: Option<f32>,
    pub aim_loop: Option<f32>,
    pub effects: Vec<(i32, EffectData)>,
}

/// What `COMMAND_PENDING` decided: each hand's record and the swing's times.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Swing {
    pub hands: [Hand; 2],
    pub duration: Option<f32>,
    pub aim_loop: Option<f32>,
    /// The impact event's string has "|Left" in it ([`swing_is_main_hand`] false, `0x0069E690` testing the string at the
    /// event's +0x1C): its on-hit weapon is the off hand's item ([`crate::game::items::item_props::landed_blow`]).
    pub left: bool,
}

impl AttackRecord {
    /// The record a command's end leaves (`Commands::EndShared` 0x00746900): both hands reset and the combat data's two
    /// times (+0x60 the aim loop's, +0x64 the attack's: `SetAimLoopDuration`, `SetAttackDuration`, 0x00659D30) zeroed
    /// (0x00746A74-0x00746A85). The kept damage effects stay: the impacts take them by id.
    pub fn end_command(&mut self) {
        self.hands = [Hand::RESET; 2];
        self.duration = None;
        self.aim_loop = None;
    }
}

impl Swing {
    /// Whether every hand that attacks misses (the swing animation of a miss).
    pub fn missed(&self) -> bool {
        self.hands
            .iter()
            .filter(|h| h.result != 0)
            .all(|h| h.result == RESULT_MISS)
    }

    /// The swing as one animation event of its clip strikes it: only the hand that event is for keeps its record (an
    /// impact event raises the blow of its own hand, `0x006A6230`; a hand with no record, result 0, raises none). Which
    /// hand's weapon the blow's on-hit events take is the event's own test, [`swing_is_main_hand`], not this hand.
    pub fn of_hand(&self, hand: usize) -> Swing {
        let mut one = self.clone();
        for (i, h) in one.hands.iter_mut().enumerate() {
            if i != hand {
                *h = Hand::default();
            }
        }
        one
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::combat::attack::COMMAND_PENDING;
    use crate::game::combat::attack::tests_support::fight;
    use crate::game::combat::attack::tests_support::impact_effect;
    use crate::game::combat::attack::tests_support::kept_effect;
    use crate::game::combat::attack::tests_support::pending;
    use crate::game::effects::EFFECT;
    use crate::scripting::commands::Functions;
    use crate::scripting::commands::names::SET_ATTACK_RESULT;
    use crate::scripting::events::EventData;
    use crate::scripting::value::Engine;
    use crate::scripting::value::Value;
    use crate::world::World;
    use crate::world::state::engine_structures::EngineData;

    /// `GetOffHandAttackRecord` (0x006A0170) is `AttackRecordList::Get(1)`, `GetMainHandAttackRecord` (0x006A0160)
    /// `Get(0)`: two records apart, so writing one hand's leaves the other's as it was.
    #[test]
    fn off_hand_record_is_hand_one_apart_from_the_main_hand() {
        let mut record = AttackRecord::default();
        record.hands[1] = Hand {
            result: 1,
            target: 7,
            effect: 3,
        };
        assert_eq!(record.hands[0], Hand::default(), "the main hand's record is untouched");
        record.hands[0] = Hand {
            result: 2,
            target: 9,
            effect: 4,
        };
        assert_eq!(
            record.hands[1],
            Hand {
                result: 1,
                target: 7,
                effect: 3
            },
            "the off hand's record is untouched"
        );
    }

    /// `AttackRecordList::Get` (0x00697220) makes a hand's record on first read with result 0 and target -1
    /// (0x0069725B-0x00697261): an unwritten off hand holds no attack.
    #[test]
    fn unwritten_off_hand_record_holds_no_attack() {
        let record = AttackRecord::default();
        assert_eq!((record.hands[1].result, record.hands[1].target), (0, OBJECT_INVALID));
    }

    /// `CCCombatData::FindImpactEffect` (0x007C36E0): the kept effect whose own id (+0x20) is the one asked for is found
    /// (0x007C3721, returned at 0x007C3743), and GetAttackImpactDamageEffect (0x007C3770) hands it over.
    #[test]
    fn find_impact_effect_0x007c36e0_finds_the_effect_of_the_id() {
        let (mut world, _, attacker, _) = fight(1, 0);
        let e = kept_effect(7, 5.0);
        world.get_mut(attacker).unwrap().creature.attack.effects = vec![(7, e.clone())];
        assert_eq!(impact_effect(&mut world, attacker, 7), e);
    }

    /// `CCCombatData::FindImpactEffect` (0x007C36E0): with no kept effect of the id the search runs out (0x007C3701) and
    /// finds none (0x007C375A), so the script gets an empty effect and the kept one stays.
    #[test]
    fn find_impact_effect_0x007c36e0_an_id_not_kept_finds_none() {
        let (mut world, _, attacker, _) = fight(1, 0);
        let e = kept_effect(7, 5.0);
        world.get_mut(attacker).unwrap().creature.attack.effects = vec![(7, e.clone())];
        assert_eq!(impact_effect(&mut world, attacker, 8), EffectData::default());
        assert_eq!(world.get(attacker).unwrap().creature.attack.effects, vec![(7, e)]);
    }

    /// `CCCombatData::FindImpactEffect` (0x007C36E0): with no kept effects at all (the array null or empty, 0x007C36F5 and
    /// 0x007C3701) none is found.
    #[test]
    fn find_impact_effect_0x007c36e0_no_kept_effects_finds_none() {
        let (mut world, _, attacker, _) = fight(1, 0);
        world.get_mut(attacker).unwrap().creature.attack.effects.clear();
        assert_eq!(impact_effect(&mut world, attacker, 7), EffectData::default());
    }

    /// `CCCombatData::FindImpactEffect` (0x007C36E0) walks up from index 0 (0x007C36EC, 0x007C3726) and stops at the first
    /// match: of two kept effects of one id the earlier is found, and the later, left kept, answers the next ask.
    #[test]
    fn find_impact_effect_0x007c36e0_finds_the_earliest_of_one_id() {
        let (mut world, _, attacker, _) = fight(1, 0);
        let (first, second) = (kept_effect(7, 1.0), kept_effect(7, 2.0));
        world.get_mut(attacker).unwrap().creature.attack.effects = vec![(7, first.clone()), (7, second.clone())];
        assert_eq!(impact_effect(&mut world, attacker, 7), first);
        assert_eq!(
            world.get(attacker).unwrap().creature.attack.effects,
            vec![(7, second.clone())]
        );
        assert_eq!(impact_effect(&mut world, attacker, 7), second);
        assert_eq!(impact_effect(&mut world, attacker, 7), EffectData::default());
    }

    /// `CCCombatData::FindImpactEffect` (0x007C36E0) finds only the matching effect: the others around it stay kept and are
    /// each found by their own id.
    #[test]
    fn find_impact_effect_0x007c36e0_leaves_the_others_kept() {
        let (mut world, _, attacker, _) = fight(1, 0);
        let (a, b, c) = (kept_effect(3, 1.0), kept_effect(7, 2.0), kept_effect(9, 3.0));
        world.get_mut(attacker).unwrap().creature.attack.effects = vec![(3, a.clone()), (7, b.clone()), (9, c.clone())];
        assert_eq!(impact_effect(&mut world, attacker, 7), b);
        assert_eq!(
            world.get(attacker).unwrap().creature.attack.effects,
            vec![(3, a.clone()), (9, c.clone())]
        );
        assert_eq!(impact_effect(&mut world, attacker, 9), c);
        assert_eq!(impact_effect(&mut world, attacker, 3), a);
    }

    /// SetAttackResult(attacker, 1, main, result2, off): a hit with `main`, and `off` with `result2` (the null effect for none).
    fn set_attack_result(world: &mut World, attacker: u32, main: EffectData, result2: i32, off: Option<EffectData>) {
        let mut handle = |e: Option<EffectData>| {
            let id = e.map_or(0, |e| world.keep(EngineData::Effect(e)));
            Value::Engine(Engine { kind: EFFECT, id })
        };
        let (main, off) = (handle(Some(main)), handle(off));
        crate::game::combat::tests::call(
            world,
            attacker,
            SET_ATTACK_RESULT,
            &[Value::Object(attacker), Value::Int(1), main, Value::Int(result2), off],
        );
    }

    /// The ids of the attacker's kept impact effects, oldest first.
    fn kept_ids(world: &World, attacker: u32) -> Vec<i32> {
        world
            .get(attacker)
            .unwrap()
            .creature
            .attack
            .effects
            .iter()
            .map(|(id, _)| *id)
            .collect()
    }

    /// `CCCombatData::StoreImpactEffect` (0x007C3840) puts the effect at the back of the kept list (0x007C3852 push_back),
    /// where GetAttackImpactDamageEffect finds it by its id.
    #[test]
    fn store_impact_effect_0x007c3840_keeps_it_at_the_back() {
        let (mut world, _, attacker, _) = fight(1, 0);
        world.get_mut(attacker).unwrap().creature.attack.effects =
            vec![(1, kept_effect(1, 1.0)), (2, kept_effect(2, 2.0))];
        let e = kept_effect(3, 3.0);
        set_attack_result(&mut world, attacker, e.clone(), RESULT_MISS, None);
        assert_eq!(kept_ids(&world, attacker), [1, 2, 3]);
        assert_eq!(impact_effect(&mut world, attacker, 3), e);
    }

    /// `CCCombatData::StoreImpactEffect` (0x007C3840) drops nothing while the push leaves 5 or fewer (0x007C3866
    /// `CMP EAX, 5; JBE`).
    #[test]
    fn store_impact_effect_0x007c3840_keeps_up_to_five() {
        let (mut world, _, attacker, _) = fight(1, 0);
        world.get_mut(attacker).unwrap().creature.attack.effects.clear();
        for id in 1..=5 {
            set_attack_result(&mut world, attacker, kept_effect(id, 0.0), RESULT_MISS, None);
        }
        assert_eq!(kept_ids(&world, attacker), [1, 2, 3, 4, 5]);
        assert_eq!(KEPT_EFFECTS, 5);
    }

    /// `CCCombatData::StoreImpactEffect` (0x007C3840): a push that leaves 6 removes the oldest, index 0 (0x007C38BB
    /// `RemoveAt(0)`): it is found no more, the five newest are.
    #[test]
    fn store_impact_effect_0x007c3840_a_sixth_drops_the_oldest() {
        let (mut world, _, attacker, _) = fight(1, 0);
        world.get_mut(attacker).unwrap().creature.attack.effects.clear();
        for id in 1..=6 {
            set_attack_result(&mut world, attacker, kept_effect(id, id as f32), RESULT_MISS, None);
        }
        assert_eq!(kept_ids(&world, attacker), [2, 3, 4, 5, 6]);
        assert_eq!(impact_effect(&mut world, attacker, 1), EffectData::default());
        assert_eq!(impact_effect(&mut world, attacker, 2), kept_effect(2, 2.0));
    }

    /// `CCCombatData::StoreImpactEffect` (0x007C3840) drops at most the front one a store: the list stays the five stored
    /// last, in the order they were stored.
    #[test]
    fn store_impact_effect_0x007c3840_keeps_the_five_latest_in_order() {
        let (mut world, _, attacker, _) = fight(1, 0);
        world.get_mut(attacker).unwrap().creature.attack.effects.clear();
        for id in 1..=8 {
            set_attack_result(&mut world, attacker, kept_effect(id, 0.0), RESULT_MISS, None);
        }
        assert_eq!(kept_ids(&world, attacker), [4, 5, 6, 7, 8]);
    }

    /// SETATTACKRESULT (0x0065DE40) stores the main hand's effect (0x0065DFA0), then the off hand's, each through
    /// `CCCombatData::StoreImpactEffect` (0x007C3840): with 4 kept the off hand's store is the sixth and drops the oldest.
    #[test]
    fn store_impact_effect_0x007c3840_both_hands_store_main_first() {
        let (mut world, _, attacker, _) = fight(1, 0);
        world.get_mut(attacker).unwrap().creature.attack.effects =
            (1..=4).map(|id| (id, kept_effect(id, 0.0))).collect();
        set_attack_result(&mut world, attacker, kept_effect(5, 0.0), 1, Some(kept_effect(6, 0.0)));
        assert_eq!(kept_ids(&world, attacker), [2, 3, 4, 5, 6]);
    }

    /// SetAttackResult writes nothing for a creature with no command under way, or one whose command names no object
    /// (0x0065DE40: 0x0065DF25, 0x0065DF3B); a miss keeps no effect and leaves the hand's id as the last command's end left it
    /// (0x0065DFBA `CMP result, 0x3; JZ`).
    #[test]
    fn an_attack_result_is_kept_only_for_a_command_with_a_target() {
        let (mut world, mut scripts, attacker, target) = fight(1, RESULT_MISS);
        let done = world.get_mut(attacker).unwrap().current.take().unwrap();
        world.end_shared_creature(attacker, &done);
        let mut f = Functions::new(&mut world);
        f.scripts = Some(&mut scripts);
        let mut e = EventData::new(COMMAND_PENDING);
        e.objects = vec![attacker, target];
        let _ = f.run_on_object(attacker, e);
        assert_eq!(world.get(attacker).unwrap().creature.attack.hands, [Hand::RESET; 2]);
        // With the command under way the miss hand's id stays the reset's -1.
        let (mut world, mut scripts, attacker, target) = fight(1, RESULT_MISS);
        world.get_mut(attacker).unwrap().creature.attack.end_command();
        let swing = pending(&mut world, &mut scripts, attacker, target).unwrap();
        assert_eq!(swing.hands[1].effect, -1);
        assert!(swing.hands[0].effect > 0);
    }
}

/// The attack command's contracts: how `Commands::AttackStart` (0x00742FD0) chooses the approach and its range
/// (`CCCreature::HasRangedWeapon` 0x006A2AD0), a creature's personal space (`CCCreature::PersonalSpace` 0x006A21A0), the turn to
/// face (`CSSubActionHandler::TurnToward` 0x007A51F0), the swing's every-run tests (`CSSubActionHandler::Swing` 0x007A87C0) and
/// the melee ring's claim (`CCCreature::MeleeRingSpot` 0x006A8EE0).
#[cfg(test)]
mod combat_tests {
    use crate::game::combat::attack::tests_support::KIT;
    use crate::game::combat::attack::tests_support::armed;
    use crate::game::combat::attack::tests_support::start_with;
    use crate::game::commands::CommandData;
    use crate::math::Vec3;
    use crate::scripting::commands::names::ENGINE_APPLY_EFFECT_ON_OBJECT;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::test_support::call;
    use crate::test_support::creature;
    use crate::test_support::set_health;
    use crate::test_support::world;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// `Commands::AttackStart` (0x00742FD0): an attacker that is no creature (the vslot +0x10 cast null, `JZ` at 0x00743006)
    /// starts nothing.
    #[test]
    fn attack_start_0x00742fd0_starts_nothing_for_an_attacker_that_is_no_creature() {
        let (mut w, area) = world();
        let foe = armed(&mut w, area, 5, None);
        let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::new(1.0, 0.0, 0.0));
        assert!(start_with(&mut w, &KIT, chest, foe, &CommandData::default()).is_none());
    }

    /// `Commands::AttackStart` (0x00742FD0): a target id naming no object (`GetObjectById` null, `JZ` at 0x0074302C) starts
    /// nothing; one naming an object that is no creature starts the attack.
    #[test]
    fn attack_start_0x00742fd0_starts_nothing_for_a_target_naming_no_object() {
        let (mut w, area) = world();
        let me = armed(&mut w, area, 1, Some(13));
        let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::new(1.0, 0.0, 0.0));
        assert!(start_with(&mut w, &KIT, me, 9999, &CommandData::default()).is_none());
        assert!(start_with(&mut w, &KIT, me, OBJECT_INVALID, &CommandData::default()).is_none());
        assert!(start_with(&mut w, &KIT, me, chest, &CommandData::default()).is_some());
    }

    /// `Commands::AttackStart` (0x00742FD0) answers 1 (0x0074326E) for a creature at an object: the attack is under way, the
    /// command's own, none of its steps begun.
    #[test]
    fn attack_start_0x00742fd0_starts_the_attack_for_a_creature_at_an_object() {
        let (mut w, area) = world();
        let me = armed(&mut w, area, 1, Some(13));
        let foe = armed(&mut w, area, 5, None);
        let command = CommandData {
            id: 7,
            ..CommandData::default()
        };
        let state = start_with(&mut w, &KIT, me, foe, &command).expect("the attack starts");
        assert_eq!((state.command, state.target), (7, foe));
        assert!(!state.turning && state.prepared.is_none() && state.swing.is_none());
    }

    /// `Commands::AttackStart` (0x00742FD0) writes the target at the creature's combat data +4 (0x00743038), before any
    /// sub-action and whether it lives or not; a target naming no object, or an attacker that is no creature, writes nothing.
    #[test]
    fn attack_start_0x00742fd0_writes_the_attack_target_alive_or_dead() {
        let (mut w, area) = world();
        let me = armed(&mut w, area, 1, Some(13));
        let foe = armed(&mut w, area, 5, None);
        set_health(&mut w, foe, 0.0);
        let attack = |target: u32| CommandData {
            kind: crate::game::commands::ATTACK,
            objects: vec![target],
            ..CommandData::default()
        };
        w.add_command(me, attack(foe));
        w.start_next(me);
        assert_eq!(w.get(me).unwrap().creature.attack_target, Some(foe));
        let other = armed(&mut w, area, 1, Some(13));
        w.add_command(other, attack(9999));
        w.start_next(other);
        assert_eq!(w.get(other).unwrap().creature.attack_target, None);
    }

    /// `Commands::AttackStart` (0x00742FD0): `HasRangedWeapon` (0x006A2AD0 at 0x0074304B) chooses sub-action 15, the ranged
    /// approach, for a bow, and 4, the melee one, for a sword or an empty hand (0x00743057).
    #[test]
    fn attack_start_0x00742fd0_chooses_ranged_for_a_bow_and_melee_otherwise() {
        let (mut w, area) = world();
        let foe = armed(&mut w, area, 5, None);
        let bow = armed(&mut w, area, 1, Some(10));
        let sword = armed(&mut w, area, 1, Some(13));
        let bare = armed(&mut w, area, 1, None);
        let ranged = |w: &mut World, c: u32| start_with(w, &KIT, c, foe, &CommandData::default()).unwrap().ranged;
        assert_eq!(ranged(&mut w, bow), Some(45.0));
        assert_eq!(ranged(&mut w, sword), None);
        assert_eq!(ranged(&mut w, bare), None);
    }

    /// `Commands::AttackStart` (0x00742FD0): the melee approach's float 3 is the attacker's own `PersonalSpace` (slot 0x9C at
    /// 0x007431AB), not the target's, taken at the start.
    #[test]
    fn attack_start_0x00742fd0_melee_space_is_the_attackers_own() {
        let (mut w, area) = world();
        let me = armed(&mut w, area, 1, Some(13));
        let foe = armed(&mut w, area, 5, None);
        let state = start_with(&mut w, &KIT, me, foe, &CommandData::default()).unwrap();
        assert_eq!(state.spaces, 0.35);
        w.get_mut(me).unwrap().appearance = 6;
        assert_eq!(state.spaces, 0.35);
        let state = start_with(&mut w, &KIT, me, foe, &CommandData::default()).unwrap();
        assert_eq!(state.spaces, 0.25);
    }

    /// `Commands::AttackStart` (0x00742FD0): either approach's float 5 is the command's float 5 (0x00743137, 0x007431DC), the
    /// approach's timeout; a command with none has none.
    #[test]
    fn attack_start_0x00742fd0_the_timeout_is_the_commands_float_5() {
        let (mut w, area) = world();
        let foe = armed(&mut w, area, 5, None);
        let bow = armed(&mut w, area, 1, Some(10));
        let sword = armed(&mut w, area, 1, Some(13));
        let timed = CommandData {
            floats: vec![0.0, 0.0, 0.0, 0.0, 0.0, 2.5],
            ..CommandData::default()
        };
        for c in [bow, sword] {
            let state = start_with(&mut w, &KIT, c, foe, &timed).unwrap();
            assert_eq!(state.approach.timeout, Some(2.5));
            let state = start_with(&mut w, &KIT, c, foe, &CommandData::default()).unwrap();
            assert_eq!(state.approach.timeout, None);
        }
    }

    /// `ForScript_ApplyEffectOnObject` (0x0065CA20): only an object whose type byte is 6 (a creature), 10 (a placeable), 12 (an area of
    /// effect) or 4 takes the effect (0x0065CAFB to 0x0065CB07); for another, an item here, it is freed and nothing is applied.
    #[test]
    fn apply_effect_on_object_0x0065ca20_drops_the_effect_for_a_target_of_another_type() {
        use crate::scripting::value::Value::{Engine as E, Float, Int, Object};
        let (mut w, area) = world();
        let hero = w.hero();
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        let item = w.add(
            crate::world::state::object::ObjectType::Item,
            "i",
            "i",
            area,
            Vec3::new(2.0, 0.0, 0.0),
        );
        let apply = |w: &mut World, target: u32| {
            let id = w.keep(crate::world::state::engine_structures::EngineData::Effect(
                crate::game::effects::EffectData {
                    kind: 1000,
                    ..Default::default()
                },
            ));
            let effect = E(crate::scripting::value::Engine { kind: 0x13, id });
            // The duration type, the effect, the target, the duration, the creator, the ability.
            call(
                w,
                hero,
                ENGINE_APPLY_EFFECT_ON_OBJECT,
                &[Int(1), effect, Object(target), Float(0.0), Object(hero), Int(0)],
            );
        };
        apply(&mut w, item);
        assert!(w.get(item).unwrap().effects.is_empty());
        apply(&mut w, c);
        assert!(
            w.get(c).unwrap().effects.iter().any(|e| e.kind == 1000),
            "a creature takes it"
        );
    }

    /// `EffectsManager::ApplyAreaOfEffect` (0x007A0230, 0x007A04BA): the effect's creator stays on the area of effect when no
    /// object has that id (a caster since destroyed); only a creator found that is not a CCObject (an area) is reset to -1.
    #[test]
    fn apply_area_of_effect_0x007a0230_keeps_a_creator_no_object_has() {
        use crate::scripting::value::Value::{Engine as E, Float, Int, Object};
        let (mut w, area) = world();
        let hero = w.hero();
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        let apply = |w: &mut World, creator: u32| {
            let id = w.keep(crate::world::state::engine_structures::EngineData::Effect(
                crate::game::effects::EffectData {
                    kind: 5,
                    creator,
                    ..Default::default()
                },
            ));
            let effect = E(crate::scripting::value::Engine { kind: 0x13, id });
            call(
                w,
                hero,
                ENGINE_APPLY_EFFECT_ON_OBJECT,
                &[Int(1), effect, Object(c), Float(0.0), Object(creator), Int(0)],
            );
            let ids = w.ids();
            ids.into_iter()
                .find_map(|i| w.get(i).and_then(|o| o.aoe.as_ref()).map(|a| a.creator))
                .expect("an area of effect was made")
        };
        let gone = 0x7ffe_0001;
        assert_eq!(apply(&mut w, gone), gone, "no such object: the id stays");
    }

    /// A dual wielder's off-hand swing (its swing record's off hand alone attacking) lands at its clip's "|Left" impact with the
    /// off hand's result: `CCCreature::OnAnimEventAttackImpact` (0x006A6230) raises the off-hand record for an event whose
    /// string has "Left", the main hand's otherwise. The impacts are the events of the clip played (mh_c.dw_atk_v3.evt's event 1
    /// at 0.7 s says "|Left"), not those of another arrangement's clip for the same row, whose plain impact would raise the
    /// main hand's empty record and strike nothing (#429: Daveth's drawn off-hand swings).
    #[test]
    fn an_off_hand_swing_strikes_with_its_off_hand_at_its_clips_left_impact() {
        use crate::game::swing::{SwingEvents, swing_impacts};
        /// Fixture: the result of the off hand's roll, a hit (COMBAT_RESULT_HIT).
        const HIT: i32 = 1;
        /// Fixture: the swing's target.
        const TARGET: u32 = 7;
        /// Fixture: the impact event of mh_c.dw_atk_v3.evt (id 1, 0.7 s, "|Left").
        const DW_LEFT_IMPACT: (u32, f64, &str) = (1, 0.7, "|Left");
        let swing = crate::game::combat::attack::combat_data::Swing {
            hands: [
                crate::game::combat::attack::combat_data::Hand::default(),
                crate::game::combat::attack::combat_data::Hand {
                    result: HIT,
                    target: TARGET,
                    effect: 0,
                },
            ],
            duration: None,
            aim_loop: None,
            left: true,
        };
        let events = SwingEvents::of([DW_LEFT_IMPACT]);
        let impacts = swing_impacts(Some(&events), 0.0, 1.0, 1.0);
        assert_eq!(impacts.len(), 1);
        let blow = swing.of_hand(impacts[0].hand.expect("an impact of its clip names its hand"));
        assert_eq!(blow.hands[1].result, HIT, "the off hand's record strikes");
        assert_eq!(blow.hands[0].result, 0);
    }
}
