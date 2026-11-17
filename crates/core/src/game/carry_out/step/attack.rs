//! An attack as steps of its command (`Commands::AttackStart` 0x00742FD0 and the handlers of its sub-actions 4 or 15, 50,
//! 39 and 1, 2 or 13), and its end on the attacker's body (`Commands::AttackEnd` 0x00746B30).
//!
//! For the game: a creature told to attack walks into reach, draws, turns and strikes once; the rule of each step is the
//! attack's ([`crate::game::swing::carry_out`]). In order: the command's start puts the approach and the preparation on
//! the list ([`attack_start`]); each run of one of its steps asks the attacker's body through the host's attack
//! questions ([`run`]); at the command's end, however it ended, the body stands, a ranged weapon's attacker whose
//! attack did not succeed with its pause ([`attack_end`]).

use crate::game::carry_out::step::{CommandHost, StepCx, stand};
use crate::game::carry_out::sub_actions::{Answer, Entry, SubAction};
use crate::game::commands::CommandData;
use crate::game::swing::carry_out::{approach_run, attack_steps, prepare_run, strike_run, turn_run};

/// `Commands::AttackStart` (0x00742FD0) for the creature's command: the approach and the preparation put on its list
/// ([`attack_steps`]); none for a target id naming no object, so the command, with no step, ends with success at its
/// next step. The approach's timeout is the command's float 5.
pub(super) fn attack_start(cx: &mut StepCx<'_, '_>, command: &CommandData) {
    let object = cx.object;
    let target = command
        .objects
        .first()
        .copied()
        .unwrap_or(crate::scripting::value::OBJECT_INVALID);
    let Some(order) = crate::game::swing::attack_start(cx.f, object, target) else {
        return;
    };
    let steps = attack_steps(order, crate::game::approach::approach_timeout(command), cx.now);
    if let Some(o) = cx.f.world.get_mut(object) {
        for step in steps {
            o.sub_actions.push(step);
        }
    }
}

/// One run of an attack's step by its kind, its questions of the body asked of the host's attack side
/// ([`CommandHost::attacking`]).
pub(super) fn run<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, entry: &mut Entry) -> Answer {
    let (object, now, ms) = (cx.object, cx.now, cx.update_ms);
    let mut answer = Answer::GoingOn;
    let Entry { action, length_ms, .. } = entry;
    let f = &mut *cx.f;
    host.attacking(cx.grid.as_deref_mut(), now, ms, &mut |attacker| {
        answer = match action {
            SubAction::AttackApproach(step) => approach_run(f, attacker, object, step),
            SubAction::AttackPrepare(order) => prepare_run(f, attacker, object, *order),
            SubAction::AttackTurn { order, turning } => turn_run(f, attacker, object, *order, turning),
            SubAction::Strike(strike) => strike_run(f, attacker, object, strike, length_ms),
            _ => Answer::GoingOn,
        };
    });
    answer
}

/// `Commands::AttackEnd` (0x00746B30) on the attacker's body, at every end of the command, a clear's too
/// (`CSCommandHandler::End` 0x00742190 stores the clear's -2 at the handler's +0x50 before the end handler runs): where
/// the status is not 1 and the creature has a ranged weapon now (`HasRangedWeapon` 0x006A2AD0, asked at 0x00746B50) its
/// pause (row 1 at the blend code -2.0, [`CommandHost::pause_at_end`]), else the shared end's stand. A command that has
/// taken its place and plays its own clips at once (a use of an ability, an effect's pose) has only the path let go.
pub(super) fn attack_end<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, status: i32, after: Option<i32>) {
    use crate::game::commands::{EXECUTE_EFFECT, USE_ABILITY};
    if after.is_some_and(|k| k == USE_ABILITY || k == EXECUTE_EFFECT) {
        let walker = host.parts().1;
        walker.path.clear();
        walker.next = 0;
        return;
    }
    let ranged = crate::game::combat::attack::reach::has_ranged_weapon(cx.f, cx.object);
    if crate::game::combat::attack::swing::attack_end(status, ranged) {
        host.pause_at_end();
    } else {
        stand(host);
    }
}

#[cfg(test)]
mod tests {
    use crate::game::carry_out::tests::{Bare, step_with_tables};
    use crate::game::carry_out::{Entry, SubAction, SubActionList};
    use crate::game::commands::{ATTACK, CommandData, SUCCESSFUL, USE_ABILITY};
    use crate::math::Vec3;
    use crate::world::state::object::ObjectType;

    /// Fixture tables: apr_base (2) names every row's CombatModelTree "combat_humanoid"; bitm_base (6) gives base item 10
    /// Type 6, a bow.
    const BOW_TABLES: crate::test_support::Tables = crate::test_support::Tables {
        ints: &[(6, "Type", 10, 6)],
        strings: &[(
            crate::TABLE_APPEARANCE,
            "CombatModelTree",
            crate::test_support::ANY,
            "combat_humanoid",
        )],
        ..crate::test_support::Tables::NONE
    };

    /// How the attack ended before the attacker's next step.
    #[derive(Clone, Copy, Debug)]
    enum Ended {
        /// A script's hard clear (status -2).
        Cleared,
        /// Its step failed with -7, its target gone.
        Failed,
        /// Its last step done: the step's head ends it with success.
        Succeeded,
        /// Cleared, a use of an ability put in its place.
        UseTookOver,
    }

    /// An attacker with an attack under way (its list a step that goes on), a bow in its main hand where `bow`, ended as
    /// `ended`; then its next step, with the bow's tables where `tables`. What the body was asked: the pause played
    /// (`AttackEnd`'s, 0x00746B50), and whether its path was let go with nothing else asked.
    fn attack_ended(bow: bool, tables: bool, ended: Ended) -> (usize, bool) {
        let (mut w, area) = crate::test_support::world();
        let attacker = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let target = crate::test_support::creature(&mut w, area, 0, Vec3::X);
        crate::test_support::set_health(&mut w, attacker, 10.0);
        if bow {
            let item = w.add(
                ObjectType::Item,
                "bow",
                "bow",
                crate::scripting::value::OBJECT_INVALID,
                Vec3::ZERO,
            );
            w.get_mut(item).unwrap().item = Some(crate::game::items::ItemData::of(&crate::game::items::ItemTemplate {
                base_item: 10,
                stack: 1,
                ..Default::default()
            }));
            w.get_mut(attacker)
                .unwrap()
                .equipped
                .insert(crate::game::items::SLOT_MAIN, item);
        }
        w.add_command(
            attacker,
            CommandData {
                kind: ATTACK,
                objects: vec![target],
                ..CommandData::default()
            },
        );
        w.start_next(attacker, None);
        w.get_mut(attacker).unwrap().sub_actions = SubActionList::of(vec![Entry::giving_way(SubAction::Drive)]);
        match ended {
            Ended::Cleared => w.clear_all_commands(attacker),
            Ended::Failed => w.complete(attacker, crate::game::combat::attack::TARGET_DESTROYED),
            Ended::Succeeded => {
                w.complete(attacker, SUCCESSFUL);
                crate::scripting::events::end_finished_command(&mut w, attacker);
            }
            Ended::UseTookOver => {
                w.clear_all_commands(attacker);
                w.add_command(
                    attacker,
                    CommandData {
                        kind: USE_ABILITY,
                        ints: vec![1],
                        objects: vec![target],
                        ..CommandData::default()
                    },
                );
            }
        }
        let mut host = Bare::default();
        host.controller.path = vec![Vec3::ZERO, Vec3::Y];
        host.controller.next = 1;
        let data: Option<&dyn crate::world::game::Data> = tables.then_some(&BOW_TABLES);
        step_with_tables(&mut w, &mut host, attacker, 0.0, data);
        (host.paused_at_end, host.controller.path.is_empty())
    }

    /// `Commands::AttackEnd` (0x00746B30) on the body at every end of the command, a clear's too (its status -2 stored
    /// before the end handler runs, `CSCommandHandler::End` 0x00742190), run by the attacker's next step: the pause for a
    /// ranged weapon's attacker (`HasRangedWeapon` 0x006A2AD0 asked as the attack ends, 0x00746B50) whose status is not 1
    /// (0x00746B4C), else the shared end's stand; a use put in the attack's place only has the path let go, its own clips
    /// playing. Named cases.
    #[test]
    fn an_attacks_end_on_the_body_pauses_a_ranged_attacker_that_did_not_succeed() {
        let cases = [
            (
                "a cleared ranged attacker plays its pause",
                true,
                true,
                Ended::Cleared,
                (1, false),
            ),
            (
                "a ranged attacker's failure plays its pause",
                true,
                true,
                Ended::Failed,
                (1, false),
            ),
            (
                "no ranged weapon without the tables, no pause",
                true,
                false,
                Ended::Failed,
                (0, false),
            ),
            (
                "a ranged attacker's success plays no pause",
                true,
                true,
                Ended::Succeeded,
                (0, false),
            ),
            (
                "a melee attacker cleared stands",
                false,
                true,
                Ended::Cleared,
                (0, false),
            ),
            (
                "a use that took over has the path let go",
                true,
                true,
                Ended::UseTookOver,
                (0, true),
            ),
        ];
        for (name, bow, tables, ended, (paused, dropped)) in cases {
            let (asked, path_gone) = attack_ended(bow, tables, ended);
            assert_eq!(asked, paused, "{name}");
            if dropped {
                assert!(path_gone, "{name}");
            }
        }
    }
}
