//! Placeable state, teams, and plot actions.

use super::{area_with, int, object, run};
use crate::math::Vec3;
use crate::scripting::commands::names::{
    GET_PLACEABLE_STATE, GET_PLOT_ACTION_STATE, GET_TEAM, IS_OBJECT_HOSTILE, SET_PLACEABLE_STATE, SET_PLOT_ACTION_STATE,
};
use crate::scripting::machine::Op;
use crate::scripting::value::{OBJECTS, Value};
use crate::world::World;
use crate::world::objects::plot_actions::PlotActions;
use crate::world::state::object::ObjectType;

/// ForScript_SetPlotActionSet 0x006FDB40 and ForScript_SetPlotActionState 0x006FD150: the list is the set's actions
/// that have a state, padded to five; a state raised puts an action in the first empty slot, lowered empties it.
#[test]
fn the_shown_plot_actions() {
    let mut p = PlotActions::default();
    assert!(p.enabled);
    // Row 2 has no ActionSet: it is never an action of the bar (0x006FDA30), whichever set is chosen.
    p.load_table((1..=12).map(|id| {
        (
            id,
            if id == 2 {
                0
            } else if id >= 9 {
                2
            } else {
                1
            },
        )
    }));
    p.set_state(2, 1);
    p.set_state(12, 1);
    p.set_state(10, 2);
    p.set_state(3, 1);
    assert!(p.shown.is_empty() && p.updated.contains(&12) && !p.updated.contains(&10));
    p.set_set(2);
    assert_eq!(p.shown, [10, 12, 0, 0, 0]);
    assert!(p.new_set);
    p.set_state(9, 1);
    assert_eq!(p.shown, [10, 12, 9, 0, 0]);
    p.set_state(10, 0);
    assert_eq!(p.shown, [0, 12, 9, 0, 0]);
    p.set_state(11, 3);
    assert_eq!(p.shown, [11, 12, 9, 0, 0]);
    p.set_set(0);
    assert!(p.shown.is_empty());
    p.set_set(1);
    assert_eq!(p.shown, [3, 0, 0, 0, 0], "the action with no set is not listed");
}

#[test]
fn placeables_teams_and_plot_actions() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let door = world.add(ObjectType::Placeable, "door", "door", area, Vec3::ZERO);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    world.change_team(c, 7);
    run(
        &mut world,
        door,
        vec![
            int(2),
            object(0),
            Op::Action {
                command: SET_PLACEABLE_STATE,
                args: 2,
            },
        ],
    );
    let got = run(
        &mut world,
        door,
        vec![
            object(0),
            Op::Action {
                command: GET_PLACEABLE_STATE,
                args: 1,
            },
        ],
    );
    assert_eq!(got, [Value::Int(2)]);
    let got = run(
        &mut world,
        door,
        vec![
            int(32),
            int(7),
            Op::Action {
                command: GET_TEAM,
                args: 2,
            },
        ],
    );
    assert_eq!(got, [Value::array(OBJECTS, vec![Value::Object(c)])]);
    // An action the list has takes a state; one it lacks takes none and answers 0 (FindArmyInfoById 0x006FCA50 finds
    // none).
    world.plots_mut().actions.load_table([(4, 1)]);
    for (id, want) in [(4, 3), (5, 0)] {
        run(
            &mut world,
            door,
            vec![
                int(3),
                int(id),
                Op::Action {
                    command: SET_PLOT_ACTION_STATE,
                    args: 2,
                },
            ],
        );
        let got = run(
            &mut world,
            door,
            vec![
                int(id),
                Op::Action {
                    command: GET_PLOT_ACTION_STATE,
                    args: 1,
                },
            ],
        );
        assert_eq!(got, [Value::Int(want)]);
    }
    // Hostile by groups: group 1 against the player's, 0.
    world.standing_mut(c).unwrap().allegiance.group = 1;
    let hero = world.hero();
    let got = run(
        &mut world,
        c,
        vec![
            object(hero),
            object(c),
            Op::Action {
                command: IS_OBJECT_HOSTILE,
                args: 2,
            },
        ],
    );
    assert_eq!(got, [Value::Int(1)]);
}
