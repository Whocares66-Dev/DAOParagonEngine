//! The projectile script commands' handlers (FireProjectile, FireHomingProjectile, the impact events), each a slot of
//! the exe's `CVirtualMachineCommands` table.

use crate::game::commands::script_commands;
use crate::game::effects::projectiles;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::commands::machine::helpers::opt_int;
use crate::scripting::commands::names::{FIRE_HOMING_PROJECTILE, FIRE_PROJECTILE};
use crate::scripting::events::EventData;
use crate::scripting::machine::Machine;
use crate::scripting::value::{OBJECT_INVALID, Value};

/// EVENT_TYPE_SPELLSCRIPT_INDIVIDUAL_IMPACT: the event SetIndividualImpactAOEEvent queues.
const INDIVIDUAL_IMPACT: i32 = 1066;

/// The modulus `CVirtualMachineCommands::SetIndividualImpactAOEEvent` (0x0065C580, `ScriptCommand.cpp:7520`) applies
/// to CRT `rand()` (`rand() % 0x96`, 0..150 ms) when spreading the impact delay.
const IMPACT_SPREAD_MS: i32 = 150;

impl Functions<'_> {
    pub(crate) fn set_projectile_impact_event(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetProjectileImpactEvent (0x00661E50, DAOLib dev/script_commands/objects.md): a
        // copy of the event kept on the projectile for its impact (land_projectiles), a
        // second call's in the first's place; nothing for anything not a projectile or a null event handle.
        let o = m.pop_object()?;
        let e = Self::pop_event_or_null(m)?;
        if let (Some(p), Some(e)) = (self.game.world.projectile_mut(o), e) {
            p.impact = Some(e);
        }
        Ok(())
    }

    pub(crate) fn set_individual_impact_aoe_event(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // SetIndividualImpactAOEEvent (0x0065C580, DAOLib dev/script_commands/aoe.md):
        // EVENT_TYPE_SPELLSCRIPT_INDIVIDUAL_IMPACT (1066), creator OBJECT_SELF, int 0 the ability, objects 0 and 1 the
        // caster and target and 2 the location's area, floats 0 to 2 its position, string 0 the running script's name;
        // queued to OBJECT_SELF nBaseDelay + rand() % 0x96 milliseconds on, to run that script (the calling spell script,
        // which reads the event back), not the object's own. Nothing is checked. An OBJECT_SELF not there: the exe's
        // event goes nowhere; none queued. The due time is the world timer plus the delay (AddEventDeltaTime 0x0064ACE0
        // -> EC::WorldTimer::AddTime 0x00A35B90): the delay compared SIGNED with a day's milliseconds (none queued at a
        // day or more), added to the time of day, a day carried when the sum is not below a day UNSIGNED, its
        // milliseconds then the sum less a day. So a negative delay whose sum stays at or above 0 is due already and
        // goes on the next pass (AddEventLater, the delay being non-zero). One that takes the time of day below 0 takes
        // the carry and keeps negative milliseconds: the compare 0x00A35BE0 answers -2 for it, so AddEventLater
        // (0x0064A740), which walks the queue from its back for an entry it answers -1 to, finds none and puts it at
        // the front (`PushFront` 0x0064A580, the CALL at 0x0064A82E), where EventPending (0x0064A850: due where the
        // compare is not above 0, and -2 is not) has it delivered first at the next drain. The queue keeps such a time
        // apart (`World::add_event_delta_time_by`): the compare answers -2 against it for the events queued after it as
        // well, so one with other milliseconds and nothing earlier behind it goes in front of it and holds it back
        // until due itself. It is queued as the engine's event 0x1D (`PUSH 0x1d` at 0x0065C71C), not a script event
        // (10): neither the queue (0x0064ACE0, 0x00A35B90) nor ProcessEvent (0x0064A8C0: the object by id, then its
        // handler, slot 0xC8) tests the type, and the handler (0x00698A50 case 0x1D) stores the event and runs the
        // script of its string 0, the object's switched-off types and its listeners not consulted
        // (`events::deliver`).
        let caster = m.pop_object()?;
        let target = m.pop_object()?;
        let ability = m.pop_int()?;
        let l = script_commands::pop_location(m)?;
        let delay = opt_int(m, args, 5, 0)?;
        let me = m.caller;
        let delay = delay.wrapping_add((self.game.world.random_mut().crt_rand() % IMPACT_SPREAD_MS as u32) as i32);
        // The day's bound is AddEventDeltaTime's own ([`World::add_event_delta_time`]); a negative delay is due that
        // far in the past and, being non-zero, goes before the events due with it (0x0064AD56).
        if self.game.world.get(me).is_some() {
            let mut e = EventData::new(INDIVIDUAL_IMPACT);
            e.creator = me;
            e.data.set_ints(vec![ability]);
            e.data.set_objects(vec![caster, target, l.area]);
            e.data.set_floats(l.position.to_array().to_vec());
            e.data.set_strings(vec![m.script.clone()]);
            e.plain = Some(crate::world::state::ai_master::NAMED_SCRIPT_EVENT);
            let script = Some(m.script.clone());
            self.game.world.add_event_delta_time(me, 0, delay, e, script);
        }
        Ok(())
    }

    /// FireProjectile (193) and FireHomingProjectile (370): one handler in the exe (`ScriptCommand::FireProjectile`
    /// 0x00661C70), which pops by the number: the type and the source position; the target position for FireProjectile
    /// alone, the target object for FireHomingProjectile alone (else (0, 0, 0) and none); the crust effect; the
    /// wide-angle flag for FireProjectile alone (else 0); the event's target. A type of 0 makes no projectile and
    /// pushes no object; else the projectile is made in the area, flying, and its id pushed
    /// ([`Self::fire_projectile`](crate::game::effects::projectiles::fire_projectile)). The target object is not
    /// checked.
    pub(crate) fn fire_projectile_command(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        let kind = m.pop_int()?;
        let source = m.pop_vector()?;
        let point = if command == FIRE_PROJECTILE {
            m.pop_vector()?
        } else {
            Vec3::ZERO
        };
        let target = if command == FIRE_HOMING_PROJECTILE {
            m.pop_object()?
        } else {
            OBJECT_INVALID
        };
        let crust = m.pop_int()?;
        let wide_angle = command == FIRE_PROJECTILE && m.pop_int()? != 0;
        let event_target = m.pop_object()?;
        let id = projectiles::fire_projectile(
            self.game.world,
            self.game.tables,
            kind,
            source,
            point,
            target,
            crust,
            wide_angle,
            event_target,
        );
        m.push(Value::Object(id));
        Ok(())
    }
}

#[cfg(test)]
mod tests {

    /// `ScriptCommand::SETPROJECTILEIMPACTEVENT` (0x00661E50): SetProjectileImpactEvent.
    mod set_projectile_impact_event {
        use crate::math::Vec3;
        use crate::scripting::commands::names::SET_PROJECTILE_IMPACT_EVENT;
        use crate::scripting::events::EventData;
        use crate::scripting::value::OBJECT_INVALID;
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, world};
        use crate::world::World;
        use crate::world::state::object::ObjectType;

        fn projectile(w: &mut World, area: u32) -> u32 {
            crate::game::effects::projectiles::add_projectile(w, &crate::game::NO_TABLES, 1, area, Vec3::ZERO, |_| {})
        }

        fn event(e: EventData) -> Value {
            crate::scripting::commands::Functions::event_value(e)
        }

        fn sample(kind: i32) -> EventData {
            let mut e = EventData::new(kind);
            e.creator = 11;
            e.target = 12;
            e.data.set_ints(vec![1, 2]);
            e.data.set_floats(vec![0.5]);
            e.data.set_objects(vec![13]);
            e.data.set_strings(vec!["s".into()]);
            e
        }

        fn impact(w: &World, p: u32) -> Option<EventData> {
            w.projectile(p).and_then(|p| p.impact.clone())
        }

        /// 0x00661E87 then 0x00661EBD: the object, then the event; nothing pushed (0x00661F2B). CScriptEvent_copy
        /// (0x0069CB10) stored at +0x4F4 (0x00661F15): the event whole, its type, creator, target and arguments.
        #[test]
        fn setting_a_projectiles_impact_event_replaces_the_previous_copy() {
            let (mut w, area) = world();
            let p = projectile(&mut w, area);
            let hero = w.hero();
            for kind in [1066, 1067] {
                let e = event(sample(kind));
                assert!(call(&mut w, hero, SET_PROJECTILE_IMPACT_EVENT, &[O(p), e]).is_empty());
                assert_eq!(impact(&w, p), Some(sample(kind)));
            }
        }

        /// GetProjectileById (0x005D5AF0) answers only type 9: for a creature, a placeable, the area, the module or no
        /// object nothing is stored (`JZ` at 0x00661EDA), and the command succeeds.
        #[test]
        fn setprojectileimpactevent_0x00661e50_stores_nothing_for_anything_not_a_projectile() {
            let (mut w, area) = world();
            let p = projectile(&mut w, area);
            let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let chest = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
            let module = w.module();
            let hero = w.hero();
            for not_projectile in [c, chest, area, module, 9999, OBJECT_INVALID] {
                let e = event(sample(1066));
                assert!(call(&mut w, hero, SET_PROJECTILE_IMPACT_EVENT, &[O(not_projectile), e]).is_empty());
            }
            assert_eq!(impact(&w, p), None);
            assert!(
                w.ids()
                    .into_iter()
                    .all(|id| { w.projectile(id).is_none_or(|p| p.impact.is_none()) })
            );
        }

        /// The copy (a new 0x50 block, 0x00661EE5-0x00661F04) is the projectile's own: the script's event changed after
        /// leaves it as it was.
        #[test]
        fn setprojectileimpactevent_0x00661e50_the_projectiles_copy_is_its_own() {
            let (mut w, area) = world();
            let p = projectile(&mut w, area);
            let hero = w.hero();
            let e = event(sample(1066));
            call(&mut w, hero, SET_PROJECTILE_IMPACT_EVENT, &[O(p), e.clone()]);
            // SetEventType on the script's event leaves the projectile's copy as it was.
            let changed = call(
                &mut w,
                hero,
                crate::scripting::commands::names::SET_EVENT_TYPE,
                &[e, I(5)],
            );
            assert_eq!(changed.len(), 1);
            assert_eq!(impact(&w, p), Some(sample(1066)));
        }

        /// 0x00661E90: a first argument not an object fails its pop and the command.
        #[test]
        fn setprojectileimpactevent_0x00661e50_fails_when_the_first_argument_is_not_an_object() {
            let (mut w, area) = world();
            let p = projectile(&mut w, area);
            let e = event(sample(1066));
            let hero = w.hero();
            let cells = [I(i32::try_from(p).unwrap()), e];
            assert!(!crate::scripting::contract_tests::call(&mut w, hero, SET_PROJECTILE_IMPACT_EVENT, &cells).ok());
            assert_eq!(impact(&w, p), None);
        }

        /// 0x00661E50 (`if (p != 0 && ev != 0)`): a null event handle skips the assignment, leaving both an unset
        /// impact event and a previously set impact event intact.
        #[test]
        fn setprojectileimpactevent_0x00661e50_skips_null_event_handle() {
            let (mut w, area) = world();
            let p = projectile(&mut w, area);
            let hero = w.hero();
            let null_event = Value::Engine(crate::scripting::value::Engine::null(0x10));

            assert!(call(&mut w, hero, SET_PROJECTILE_IMPACT_EVENT, &[O(p), null_event.clone()]).is_empty());
            assert_eq!(impact(&w, p), None);

            let valid = sample(1066);
            assert!(call(&mut w, hero, SET_PROJECTILE_IMPACT_EVENT, &[O(p), event(valid.clone())]).is_empty());
            assert!(call(&mut w, hero, SET_PROJECTILE_IMPACT_EVENT, &[O(p), null_event]).is_empty());
            assert_eq!(impact(&w, p), Some(valid));
        }

        /// `SetIndividualImpactAOEEvent` (0x0065C580) sets `ev->creator = selfId` and leaves `ev->target` at
        /// `CScriptEvent`'s constructor default (`OBJECT_INVALID`).
        #[test]
        fn set_individual_impact_aoe_event_leaves_event_target_invalid() {
            use crate::game::commands::{Location, script_commands::location_value};
            use crate::scripting::commands::names::SET_INDIVIDUAL_IMPACT_AOE_EVENT;

            let (mut w, area) = world();
            let me = w.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
            let target = w.add(ObjectType::Creature, "t", "t", area, Vec3::ZERO);
            let loc = location_value(Location {
                area,
                position: Vec3::new(1.0, 2.0, 3.0),
                ..Location::default()
            });
            call(
                &mut w,
                me,
                SET_INDIVIDUAL_IMPACT_AOE_EVENT,
                &[O(me), O(target), I(12), loc, I(0)],
            );
            w.clock_mut().now = 0.2;
            let (to, queued) = w.next_due_to().expect("queued impact");
            assert_eq!(
                (to, queued.event.kind, queued.event.creator, queued.event.target),
                (me, super::super::INDIVIDUAL_IMPACT, me, OBJECT_INVALID)
            );
        }

        /// `CVirtualMachineCommands::SetIndividualImpactAOEEvent` (0x0065C580, `ScriptCommand.cpp:7520`) computes
        /// `rand() % 0x96 + delay` using the CRT `rand()` stream, leaving the script `Random` stream untouched.
        #[test]
        fn set_individual_impact_aoe_event_draws_delay_from_crt_rand_stream() {
            use crate::game::commands::{Location, script_commands::location_value};
            use crate::scripting::commands::names::SET_INDIVIDUAL_IMPACT_AOE_EVENT;

            const BASE_DELAY_MS: i32 = 500;
            let (mut w, area) = world();
            let me = w.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
            let target = w.add(ObjectType::Creature, "t", "t", area, Vec3::ZERO);
            let loc = location_value(Location {
                area,
                position: Vec3::ZERO,
                ..Location::default()
            });
            let mut expected_rng = *w.random();
            let expected_jitter = (expected_rng.crt_rand() % super::super::IMPACT_SPREAD_MS as u32) as i32;
            let start_ms = w.world_ms();

            call(
                &mut w,
                me,
                SET_INDIVIDUAL_IMPACT_AOE_EVENT,
                &[O(me), O(target), I(12), loc, I(BASE_DELAY_MS)],
            );

            assert_eq!(
                *w.random(),
                expected_rng,
                "only the CRT rand() stream advances by one draw"
            );
            w.clock_mut().now += 1.0;
            let queued = w.next_due().expect("queued impact");
            assert_eq!((queued.at - start_ms) as i32, BASE_DELAY_MS + expected_jitter);
        }
    }
}
