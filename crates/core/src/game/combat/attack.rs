//! The attack command, the scripts' side (milestone S5; DAOLib dev/COMBAT.md, "The attack
//! command", read in the exe): one `CommandAttack` is one swing. The engine does not resolve the
//! blow: once the attacker is in reach and facing its target it runs `EVENT_TYPE_COMMAND_PENDING`
//! at once on the attacker's script, where `rules_core` (`Combat_HandleCommandAttack`) rolls each
//! hand and hands the results back with `SetAttackResult` (691), the swing's time with
//! `SetAttackDuration` (353). The swing played, its impact sends the attacker
//! `EVENT_TYPE_ATTACK_IMPACT` per hand, whose handler fetches the damage with
//! `GetAttackImpactDamageEffect` (695) and applies it. The host walks, turns and plays the swing
//! ([`attack_pending`](crate::game::combat::attack::swing::attack_pending) and [`attack_impact`](crate::game::combat::attack::swing::attack_impact) are its calls); the records are kept here.

pub mod attack_record;
pub mod combat_anim_table;
#[cfg(test)]
mod contract_tests;
pub mod deathblow_start;
pub mod deathblow_sync_position;
pub mod line_of_sight;
pub mod reach;
pub mod swing;
pub mod swing_row;
#[cfg(test)]
pub(crate) mod tests_support;
pub mod turn_toward;

pub(crate) use crate::TABLE_APPEARANCE;

/// script.ldf's `EVENT_TYPE_COMMAND_PENDING` and `EVENT_TYPE_ATTACK_IMPACT`.
pub const COMMAND_PENDING: i32 = crate::scripting::event_types::command_pending::KIND;
pub const ATTACK_IMPACT: i32 = crate::scripting::event_types::attack_impact::KIND;

/// script.ldf's `COMBAT_RESULT_MISS` and `COMBAT_RESULT_DEATHBLOW`.
pub const RESULT_MISS: i32 = 3;
pub const RESULT_DEATHBLOW: i32 = 4;

/// script.ldf's `COMMAND_FAILED` and `COMMAND_FAILED_TARGET_DESTROYED`.
pub const FAILED: i32 = -1;
pub const TARGET_DESTROYED: i32 = -7;

/// A test of the health's script set (`SETMAXHEALTH` 0x0065A330), not the attack's: the creature's to take.
#[cfg(test)]
mod combat_tests {
    use crate::math::Vec3;
    use crate::test_support::call;
    use crate::test_support::creature;
    use crate::test_support::set_health;
    use crate::test_support::world;

    /// `ScriptCommand::SETMAXHEALTH` 0x0065A330 on a creature is `CCCreature::SetHealth` 0x006AB5B0: the health property's own `SetCurrent`
    /// (slot +0x2C, 0x0079C8D0), not `CCCreatureStats::SetCurrent` 0x0071B320, so `NotifyPropertyChanged` does not run and a health set to
    /// 0 is no death (no death effect); `SetCreatureProperty` (0x00669890), which does notify with its flag 1, kills.
    #[test]
    fn set_max_health_0x0065a330_does_not_notify_a_health_change_as_set_creature_property_does() {
        use crate::scripting::commands::names::{SET_CREATURE_PROPERTY, SET_MAX_HEALTH};
        use crate::scripting::value::Value::{Float, Int, Object};
        /// Fixture: `PROPERTY_VALUE_CURRENT`, the value kind of a depletable's current.
        const CURRENT: crate::world::properties::PropertyValue = crate::world::properties::CURRENT;
        /// Fixture: health before.
        const HEALTH_BEFORE: f32 = 25.0;
        const QUIET_AT: Vec3 = Vec3::new(1.0, 0.0, 0.0);
        /// Fixture: killed at.
        const KILLED_AT: Vec3 = Vec3::new(2.0, 0.0, 0.0);
        let (mut w, area) = world();
        let hero = w.hero();
        let quiet = creature(&mut w, area, 0, QUIET_AT);
        set_health(&mut w, quiet, HEALTH_BEFORE);
        call(&mut w, hero, SET_MAX_HEALTH, &[Object(quiet), Int(0)]);
        assert_eq!(w.health_of(quiet), 0);
        assert!(
            w.get(quiet).unwrap().effects.is_empty(),
            "no OnHealthChanged: no death effect"
        );
        let killed = creature(&mut w, area, 0, KILLED_AT);
        set_health(&mut w, killed, HEALTH_BEFORE);
        call(
            &mut w,
            hero,
            SET_CREATURE_PROPERTY,
            &[
                Object(killed),
                Int(crate::game::combat::HEALTH),
                Float(0.0),
                Int(CURRENT.number()),
            ],
        );
        assert_eq!(w.health_of(killed), 0);
        assert!(
            !w.get(killed).unwrap().effects.is_empty(),
            "SetCreatureProperty notifies: the death effect"
        );
    }
}
