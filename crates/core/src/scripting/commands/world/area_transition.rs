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
        // The tag is looked up as given, an empty one too (0x00600AA3): no test of it before.
        // ForScript_DoAreaTransition called at 0x0065F70D
        let ok = self.game.world.get(self.game.world.module()).is_some() && self.game.world.module_has_area(&area);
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
    use crate::scripting::contract_tests::st;
    use crate::scripting::value::Value::Int as I;
    use crate::test_support::{call, call_counted, creature, world};
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// A world whose module has the area tagged "far", and that area.
    fn with_far() -> (World, u32) {
        let (mut w, _) = world();
        let module = w.module();
        let far = w.add(ObjectType::Area, "far", "far", module, Vec3::ZERO);
        (w, far)
    }

    /// 0x0065F662 pops the area's tag first, 0x0065F6A0 the waypoint second: a tag the module has files (area,
    /// waypoint) and answers 1 (ForScript_DoAreaTransition's byte pushed at 0x0065F71C). ForScript_DoAreaTransition
    /// (0x00600A40) answers false for a tag the module does not hold: 0 pushed, no request; the same strings the other
    /// way round ask for an area "wp_gate", which the module does not have.
    #[test]
    fn do_area_transition_0x0065f5f0_files_a_known_area_with_its_waypoint() {
        for (case, area, waypoint, filed) in [
            ("known", "far", "wp_gate", true),
            ("the first argument is the area", "wp_gate", "far", false),
            ("unknown", "nowhere", "wp", false),
        ] {
            let (mut w, _) = with_far();
            let hero = w.hero();
            let before = w.transition_caller();
            assert_eq!(
                call(&mut w, hero, DO_AREA_TRANSITION, &[st(area), st(waypoint)]),
                [I(filed.into())],
                "{case}"
            );
            if filed {
                assert_eq!(w.transition_asked(), Some((area.into(), waypoint.into())), "{case}");
            } else {
                assert!(w.transition_asked().is_none(), "{case}");
                assert_eq!(w.transition_caller(), before, "{case}");
            }
        }
    }

    /// 0x0065F6E2: the command's +8, the object running the script, is the ArrivalPoint's caller (+0x7C).
    #[test]
    fn do_area_transition_0x0065f5f0_keeps_the_calling_object() {
        let (mut w, far) = with_far();
        // The caller stands in the destination area, not the hero's.
        let c = creature(&mut w, far, 0, Vec3::new(1.0, 0.0, 0.0));
        call(&mut w, c, DO_AREA_TRANSITION, &[st("far"), st("wp")]);
        assert_eq!(w.transition_caller(), c);
    }

    /// The two strings are popped and one int pushed (0x0065F71C): a value under the arguments stays under the answer.
    #[test]
    fn do_area_transition_0x0065f5f0_pushes_one_int_over_what_lies_under() {
        let (mut w, _) = with_far();
        let hero = w.hero();
        let stack = call_counted(&mut w, hero, DO_AREA_TRANSITION, &[st("far"), st("wp"), I(7)], 2);
        assert_eq!(stack, [I(7), I(1)]);
    }

    /// StackPopString (0x00A2F4C0) fails on a non-string: -639 (0x0065F68F), the script aborted, nothing filed.
    #[test]
    fn do_area_transition_0x0065f5f0_a_non_string_argument_aborts() {
        for cells in [[I(1), st("wp")], [st("far"), I(1)]] {
            let (mut w, _) = with_far();
            let hero = w.hero();
            assert!(
                !crate::scripting::contract_tests::call(&mut w, hero, DO_AREA_TRANSITION, &cells).ok(),
                "{cells:?}"
            );
            assert!(w.transition_asked().is_none(), "{cells:?}");
        }
    }
}
