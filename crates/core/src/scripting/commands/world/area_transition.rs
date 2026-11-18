//! DoAreaTransition's handler, a slot of the exe's `CVirtualMachineCommands` table.

use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;

impl Functions<'_> {
    pub(crate) fn do_area_transition(&mut self, m: &mut Machine) -> Result<(), String> {
        // DoAreaTransition: a request for the loading mode, which the controller takes at its next update.
        let area = m.pop_string()?;
        let waypoint = m.pop_string()?;
        // CCModule::ForScript_DoAreaTransition (0x00600A40) looks the tag up in the module's areas (map +0x2D0,
        // then each area list +0x300) and returns false at 0x00600B66 for a tag none has: no request, no
        // loading mode, the waypoint never read; command 745's wrapper (0x0065F5F0) answers the script 0
        // (DAOLib dev/LOAD_EVENTS.md:207, lib-agent-2). The bhm200 stair's "none" ends here.
        // The wrapper asks the module first (`CCModule::GetModule` null at 0x0065F6F9: the call skipped, the
        // answer 0); a world always has one, so only a module object gone answers so.
        let known = self.game.world.get(self.game.world.module()).is_some() && self.game.world.module_has_area(&area); // ForScript_DoAreaTransition called at 0x0065F70D
        // The tag is looked up as given, an empty one too (0x00600AA3): no test of it before.
        let ok = known;
        if ok {
            // `SetGameMode(9, 1, data)` at 0x00600B9F; ArrivalPoint+0x7C from the command's +0x8 (0x0065F6E2).
            self.game.world.ask_area_transition(&area, &waypoint, m.caller);
        }
        m.push(Value::Int(ok.into()));
        Ok(())
    }
}

/// `ScriptCommand::DOAREATRANSITION` (0x0065F5F0) over `CCModule::ForScript_DoAreaTransition` (0x00600A40).
#[cfg(test)]
mod do_area_transition_tests {
    use crate::math::Vec3;
    use crate::scripting::commands::names::DO_AREA_TRANSITION;
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::Value;
    use crate::test_support::{call, call_counted, creature, world};
    use crate::world::World;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    fn s(t: &str) -> Value {
        Value::String(Arc::from(t))
    }

    /// A world whose module has the area tagged "far".
    fn with_far() -> (World, u32) {
        let (mut w, _) = world();
        let module = w.module();
        let far = w.add(ObjectType::Area, "far", "far", module, Vec3::ZERO);
        (w, far)
    }

    /// 0x0065F662 pops the area's tag first, 0x0065F6A0 the waypoint second: a tag the module has files (area,
    /// waypoint) and answers 1 (ForScript_DoAreaTransition's byte pushed at 0x0065F71C).
    #[test]
    fn do_area_transition_0x0065f5f0_files_the_known_area_with_its_waypoint_and_answers_1() {
        let (mut w, _) = with_far();
        let hero = w.hero();
        assert_eq!(
            call(&mut w, hero, DO_AREA_TRANSITION, &[s("far"), s("wp_gate")]),
            [Value::Int(1)]
        );
        assert_eq!(w.transition_asked(), Some(("far".into(), "wp_gate".into())));
    }

    /// The first argument is the area: the same strings the other way round ask for an area "wp_gate", which the module
    /// does not have, and answer 0 with nothing filed.
    #[test]
    fn do_area_transition_0x0065f5f0_the_first_argument_is_the_area() {
        let (mut w, _) = with_far();
        let hero = w.hero();
        assert_eq!(
            call(&mut w, hero, DO_AREA_TRANSITION, &[s("wp_gate"), s("far")]),
            [Value::Int(0)]
        );
        assert!(w.transition_asked().is_none());
    }

    /// ForScript_DoAreaTransition (0x00600A40) answers false for a tag the module does not hold: 0 pushed, no request.
    #[test]
    fn do_area_transition_0x0065f5f0_unknown_area_answers_0_and_files_nothing() {
        let (mut w, _) = with_far();
        let hero = w.hero();
        let before = w.transition_caller();
        assert_eq!(
            call(&mut w, hero, DO_AREA_TRANSITION, &[s("nowhere"), s("wp")]),
            [Value::Int(0)]
        );
        assert!(w.transition_asked().is_none());
        assert_eq!(w.transition_caller(), before);
    }

    /// 0x0065F6E2: the command's +8, the object running the script, is the ArrivalPoint's caller (+0x7C).
    #[test]
    fn do_area_transition_0x0065f5f0_keeps_the_calling_object() {
        let (mut w, area) = with_far();
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        call(&mut w, c, DO_AREA_TRANSITION, &[s("far"), s("wp")]);
        assert_eq!(w.transition_caller(), c);
    }

    /// The two strings are popped and one int pushed (0x0065F71C): a value under the arguments stays under the answer.
    #[test]
    fn do_area_transition_0x0065f5f0_pushes_one_int_over_what_lies_under() {
        let (mut w, _) = with_far();
        let hero = w.hero();
        let stack = call_counted(&mut w, hero, DO_AREA_TRANSITION, &[s("far"), s("wp"), Value::Int(7)], 2);
        assert_eq!(stack, [Value::Int(7), Value::Int(1)]);
    }

    /// StackPopString (0x00A2F4C0) fails on a non-string: -639 (0x0065F68F), the script aborted, nothing filed.
    #[test]
    fn do_area_transition_0x0065f5f0_a_non_string_argument_aborts() {
        for args in [[Value::Int(1), s("wp")], [s("far"), Value::Int(1)]] {
            let (mut w, _) = with_far();
            let hero = w.hero();
            let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
            ops.push(Op::Action {
                command: DO_AREA_TRANSITION,
                args: 2,
            });
            ops.push(Op::Retn);
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = hero;
            assert!(
                machine
                    .run(&script, &mut crate::scripting::delivery::functions(&mut w))
                    .is_err(),
                "{args:?}"
            );
            assert!(w.transition_asked().is_none(), "{args:?}");
        }
    }
}
