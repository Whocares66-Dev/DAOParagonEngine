//! The creature's attack records (`AttackRecordList`, behind `CCCreature` +0xB54): each hand's result, target and damage
//! effect as `SetAttackResult` leaves them for the swing under way.

use crate::game::combat::attack::RESULT_MISS;
use crate::scripting::value::OBJECT_INVALID;

/// One hand's record of an attack, as `SetAttackResult` leaves it: the result (`COMBAT_RESULT_*`, 0 for no attack with
/// the hand), the target (the attack command's object 0), and the id of its damage effect (-1 for none: a miss keeps the
/// effect id the record held).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hand {
    pub result: i32,
    /// The target's object id; `AttackRecord::GetTarget` (0x006A0480) is the object by this id (none for no record), here `World::get`.
    pub target: u32,
    pub effect: i32,
}

impl Hand {
    /// A hand's record holding no attack: result 0, target and effect -1. `AttackRecordList::Get` (0x00697220) makes a
    /// record so on its first use (0x0069725B-0x00697261), and every command's end leaves both hands so
    /// (`Commands::EndShared` 0x00746900, 0x00746A97-0x00746AB5), so an impact that comes after raises nothing.
    pub const RESET: Hand = Hand {
        result: 0,
        target: OBJECT_INVALID,
        effect: -1,
    };
}

impl Default for Hand {
    /// The record as it is made on first use, the same as a command's end leaves it ([`Hand::RESET`]).
    fn default() -> Self {
        Self::RESET
    }
}

/// An attacker's two hand records (`GetMainHandAttackRecord` 0x006A0160 and `GetOffHandAttackRecord` 0x006A0170). The
/// times the scripts set and the kept damage effects are the combat record's
/// ([`crate::game::combat::combat_data::CombatData`]).
#[derive(Clone, Debug, Default)]
pub struct AttackRecord {
    pub hands: [Hand; 2],
}

/// What `COMMAND_PENDING` decided: each hand's record.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Swing {
    pub hands: [Hand; 2],
    /// The impact event's string has "|Left" in it ([`swing_is_main_hand`](crate::game::combat::attack::swing::swing_is_main_hand) false, `0x0069E690` testing the string at the
    /// event's +0x1C): its on-hit weapon is the off hand's item ([`crate::game::items::item_props::landed_blow`]).
    pub left: bool,
}

impl AttackRecord {
    /// The records a command's end leaves (`Commands::EndShared` 0x00746900, 0x00746A97-0x00746AB5): both hands reset.
    pub fn end_command(&mut self) {
        self.hands = [Hand::RESET; 2];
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
}

/// A test of the effects area's script apply (`ForScript_ApplyEffectOnObject` 0x0065CA20), not the attack's: theirs to
/// take.
#[cfg(test)]
mod combat_tests {
    use crate::math::Vec3;
    use crate::scripting::commands::names::ENGINE_APPLY_EFFECT_ON_OBJECT;
    use crate::test_support::call;
    use crate::test_support::creature;
    use crate::test_support::world;
    use crate::world::World;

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
}
