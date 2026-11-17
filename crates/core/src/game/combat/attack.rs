//! The attack command, the scripts' side (milestone S5; DAOLib dev/COMBAT.md, "The attack
//! command", read in the exe): one `CommandAttack` is one swing. The engine does not resolve the
//! blow: once the attacker is in reach and facing its target it runs `EVENT_TYPE_COMMAND_PENDING`
//! at once on the attacker's script, where `rules_core` (`Combat_HandleCommandAttack`) rolls each
//! hand and hands the results back with `SetAttackResult` (691), the swing's time with
//! `SetAttackDuration` (353). The swing played, its impact sends the attacker
//! `EVENT_TYPE_ATTACK_IMPACT` per hand, whose handler fetches the damage with
//! `GetAttackImpactDamageEffect` (695) and applies it. The host walks, turns and plays the swing
//! ([`attack_pending`] and [`attack_impact`] are its calls); the records are kept here.

use crate::scripting::commands::names::GET_ATTACK_IMPACT_DAMAGE_EFFECT;
use crate::scripting::commands::names::SET_AIM_LOOP_DURATION;
use crate::scripting::commands::names::SET_ATTACK_DURATION;
use crate::scripting::commands::names::SET_ATTACK_RESULT;

pub mod combat_anim_table;
pub mod combat_data;
pub mod deathblow_start;
pub mod deathblow_sync_position;
pub mod line_of_sight;
pub mod reach;
pub mod swing;
#[cfg(test)]
pub(crate) mod tests_support;
pub mod turn_toward;

pub(crate) use crate::TABLE_APPEARANCE;

/// script.ldf's `EVENT_TYPE_COMMAND_PENDING` and `EVENT_TYPE_ATTACK_IMPACT`.
pub const COMMAND_PENDING: i32 = 35;
pub const ATTACK_IMPACT: i32 = 29;

/// script.ldf's `COMBAT_RESULT_MISS` and `COMBAT_RESULT_DEATHBLOW`.
pub const RESULT_MISS: i32 = 3;
pub const RESULT_DEATHBLOW: i32 = 4;

/// script.ldf's `COMMAND_FAILED` and `COMMAND_FAILED_TARGET_DESTROYED`.
pub const FAILED: i32 = -1;
pub const TARGET_DESTROYED: i32 = -7;

/// The arguments the attack functions take (script.ldf).
pub(crate) fn arity(command: u16) -> Option<u8> {
    Some(match command {
        SET_ATTACK_RESULT => 5, // SetAttackResult
        SET_ATTACK_DURATION | SET_AIM_LOOP_DURATION | GET_ATTACK_IMPACT_DAMAGE_EFFECT => 2, // SetAttackDuration, SetAimLoopDuration, GetAttackImpactDamageEffect
        _ => return None,
    })
}

/// The attack command's contracts: how `Commands::AttackStart` (0x00742FD0) chooses the approach and its range
/// (`CCCreature::HasRangedWeapon` 0x006A2AD0), a creature's personal space (`CCCreature::PersonalSpace` 0x006A21A0), the turn to
/// face (`CSSubActionHandler::TurnToward` 0x007A51F0), the swing's every-run tests (`CSSubActionHandler::Swing` 0x007A87C0) and
/// the melee ring's claim (`CCCreature::MeleeRingSpot` 0x006A8EE0).
#[cfg(test)]
mod combat_tests {
    use crate::game::combat::melee_ring::melee_ring_spot;
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::scripting::commands::names::ADD_TACTIC_PRESET_ID;
    use crate::scripting::commands::names::SET_TACTIC_PRESET_ID;
    use crate::test_support::call;
    use crate::test_support::creature;
    use crate::test_support::set_health;
    use crate::test_support::world;

    /// `CCCreature::MeleeRingSpot` (0x006A8EE0): an attacker id naming no creature (0x006A8EFC) claims nothing. The lift of the
    /// attacker's own stamp around the claim (0x006A8F25, 0x006A8F30, 0x006A8F7D) is the host's walk grid's.
    #[test]
    fn melee_ring_spot_needs_its_attacker() {
        let (mut w, area) = world();
        let target = creature(&mut w, area, 1, Vec3::ZERO);
        /// Fixture: an id no object has.
        const NO_CREATURE: u32 = 9999;
        assert!(melee_ring_spot(&mut Functions::new(&mut w), NO_CREATURE, target, true, &|_| Some(0.0)).is_none());
    }

    /// `ForScript_SetTacticPresetID` (0x007ADB40): it stores the preset index and type (0x007ADCB4) and writes no dirty flag (+0xE4): a
    /// creature whose tactics were changed since the last load stays dirty.
    #[test]
    fn set_tactic_preset_id_0x007adb40_leaves_the_dirty_flag_as_it_was() {
        use crate::scripting::value::Value::Int;
        let (mut w, area) = world();
        let hero = w.hero();
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        crate::game::party::membership::restore_follower_state(&mut w, c, 1);
        call(
            &mut w,
            hero,
            ADD_TACTIC_PRESET_ID,
            &[crate::scripting::value::Value::Object(c), Int(7)],
        );
        w.get_mut(c).unwrap().creature.tactic_dirty = true;
        call(
            &mut w,
            hero,
            SET_TACTIC_PRESET_ID,
            &[crate::scripting::value::Value::Object(c), Int(7)],
        );
        let data = &w.get(c).unwrap().creature;
        assert_eq!(data.tactic_preset_type, 2);
        assert!(data.tactic_dirty, "no write to +0xE4");
    }

    /// `PartyTactics` ctor 0x007B1120 (0x007B1247: Dirty built as 0) and `PartyTactics::Load` 0x007AFBF0 (0x007AFDE0: the saved
    /// custom lists fill the three slots the object has): a new party member's tactics are not dirty, and a save's custom lists
    /// neither add slots nor remove them.
    #[test]
    fn party_tactics_ctor_0x007b1247_is_clean_and_load_0x007afde0_keeps_three_custom_slots() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        crate::game::party::membership::restore_follower_state(&mut w, c, 1);
        let fresh = crate::game::combat::tactics::tactics_of(&w, c).expect("a follower has tactics");
        assert!(!fresh.dirty, "Dirty 0 at 0x007B1247");
        assert_eq!(fresh.custom.len(), 3);
        for lists in [0, 2, 5] {
            let mut t = fresh.clone();
            t.custom = vec![Vec::new(); lists];
            assert!(crate::game::combat::tactics::restore_tactics(&mut w, c, t));
            assert_eq!(
                crate::game::combat::tactics::tactics_of(&w, c).unwrap().custom.len(),
                3,
                "{lists} saved lists"
            );
        }
    }

    /// `ScriptCommand::SETMAXHEALTH` 0x0065A330 on a creature is `CCCreature::SetHealth` 0x006AB5B0: the health property's own `SetCurrent`
    /// (slot +0x2C, 0x0079C8D0), not `CCCreatureStats::SetCurrent` 0x0071B320, so `NotifyPropertyChanged` does not run and a health set to
    /// 0 is no death (no death effect); `SetCreatureProperty` (0x00669890), which does notify with its flag 1, kills.
    #[test]
    fn set_max_health_0x0065a330_does_not_notify_a_health_change_as_set_creature_property_does() {
        use crate::scripting::commands::names::{SET_CREATURE_PROPERTY, SET_MAX_HEALTH};
        use crate::scripting::value::Value::{Float, Int, Object};
        /// Fixture: `PROPERTY_VALUE_CURRENT`, the value kind of a depletable's current.
        const CURRENT: i32 = 3;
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
                Int(CURRENT),
            ],
        );
        assert_eq!(w.health_of(killed), 0);
        assert!(
            !w.get(killed).unwrap().effects.is_empty(),
            "SetCreatureProperty notifies: the death effect"
        );
    }
}
