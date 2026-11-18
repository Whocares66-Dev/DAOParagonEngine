//! An item's restrictions: the script each runs on the creature with event 70, what it must leave for the can-use rule and for the
//! interface's question, and who hears the event.

use super::*;
use crate::game::items::ITEM_PROPERTIES;
use crate::game::items::can_use::meets_item_property_condition;
use crate::scripting::commands::names::SET_CAN_USE_ITEM;

/// What a restriction's script is, or is not.
#[derive(Clone, Copy)]
enum Condition {
    Sets(i32),
    SetsNothing,
    NoScriptNamed,
    ScriptNotThere,
    EventSwitchedOff,
}

/// A restriction's script and the answer.
struct Restricted {
    case: &'static str,
    condition: Condition,
    usable: bool,
}

const fn restricted(case: &'static str, condition: Condition, usable: bool) -> Restricted {
    Restricted {
        case,
        condition,
        usable,
    }
}

const RESTRICTED: [Restricted; 7] = [
    restricted("it sets 0", Condition::Sets(0), REFUSED),
    restricted("it sets 1", Condition::Sets(1), USABLE),
    restricted("it sets 2", Condition::Sets(2), USABLE),
    restricted("it sets nothing", Condition::SetsNothing, REFUSED),
    restricted("no script named", Condition::NoScriptNamed, REFUSED),
    restricted("script not there", Condition::ScriptNotThere, REFUSED),
    restricted("event 70 off", Condition::EventSwitchedOff, REFUSED),
];

/// The cell of itemprps that names the restriction's script in [`sheets`]: table, column, row.
const CONDITION_SCRIPT_CELL: (i32, &str, i32) = (ITEM_PROPERTIES, "ConditionScript", RESTRICTION_PROPERTY);
/// A can-use flag a script left behind, which the question clears.
const STALE_FLAG: i32 = 1;

/// When CanUseItem is asked of an item holding a restriction, the creature shall immediately refuse it exactly when the
/// script leaves 0 in its can-use flag, cleared first. [`CCCreature::ForScript_CanUseItem` 0x006AE8B0 at 0x006AEA16,
/// 0x006AEA27, 0x006AEB4C; `DeliverEventScript` 0x00698633, 0x0069865D]
#[test]
fn a_restriction_refuses_a_creature_when_its_script_leaves_0() {
    for Restricted {
        case,
        condition,
        usable,
    } in RESTRICTED
    {
        let mut g = usable_game();
        let (c, item) = stranger_and_item(&mut g, "plain");
        g.data(item).props.properties = vec![RESTRICTION_PROPERTY];
        g.call(c, SET_CAN_USE_ITEM, &[O(c), I(STALE_FLAG)]);
        let mut sheets = sheets();
        let mut conditions = Conditions::default();
        match condition {
            Condition::Sets(value) => conditions = conditions.with("cond_500", sets_can_use(c, value)),
            Condition::SetsNothing => conditions = conditions.with("cond_500", vec![]),
            Condition::NoScriptNamed => _ = sheets.strings.remove(&CONDITION_SCRIPT_CELL),
            Condition::ScriptNotThere => {}
            Condition::EventSwitchedOff => {
                conditions = conditions.with("cond_500", sets_can_use(c, 1));
                g.w.get_mut(c).unwrap().disabled_events.insert(EVENT_RESTRICTION);
            }
        }
        assert_eq!(can_use(&mut g, &sheets, &mut conditions, c, item), usable, "{case}");
    }
}

/// A creature outside the party asked about a sword holding the restriction, whose script notes the event it runs on in the
/// creature's locals and allows the use: the creature and the item, after the question.
fn noted_restriction() -> (Game, u32, u32) {
    let mut g = usable_game();
    let (c, item) = stranger_and_item(&mut g, "plain");
    g.data(item).props.properties = vec![RESTRICTION_PROPERTY];
    let mut ops = notes_event(c);
    ops.extend(sets_can_use(c, 1));
    let mut conditions = Conditions::default().with("cond_500", ops);
    assert!(can_use(&mut g, &sheets(), &mut conditions, c, item));
    (g, c, item)
}

/// When CanUseItem is asked of an item holding a restriction, the creature shall immediately run its script with event
/// 70: object 0 the item, object 1 the creature and int 0 the property. [`CCCreature::MeetsItemPropertyCondition`
/// 0x006ACF60 at 0x006AD05B..0x006AD0A4, 0x006AD0D3]
#[test]
fn a_restrictions_script_runs_with_event_70_naming_the_item_the_creature_and_the_property() {
    let (g, c, item) = noted_restriction();
    let locals = &g.w.get(c).unwrap().locals;
    assert_eq!(locals.ints.get("kind").copied(), Some(EVENT_RESTRICTION));
    assert_eq!(locals.ints.get("int0").copied(), Some(RESTRICTION_PROPERTY));
    assert_eq!(locals.objects.get("object0").copied(), Some(item));
    assert_eq!(locals.objects.get("object1").copied(), Some(c));
}

/// When CanUseItem runs an item's restriction script, the creature shall immediately give event 70 the creature as its
/// creator and its target. [`CCCreature::MeetsItemPropertyCondition` 0x006ACF60 at 0x006AD0A4; `DeliverEventScript`
/// 0x00698675..0x00698685]
#[test]
fn a_restrictions_event_has_the_creature_for_creator_and_target() {
    let (g, c, _) = noted_restriction();
    let locals = &g.w.get(c).unwrap().locals;
    assert_eq!(locals.objects.get("creator").copied(), Some(c));
    assert_eq!(locals.objects.get("target").copied(), Some(c));
}

/// After a restriction's script has run, the creature shall tell each listener of its event 70 with a listener event
/// whose creator is the creature. [`DeliverEventScript` 0x006985F0 at 0x006986B8..0x0069880E; `EVENT_TYPE_LISTENER` 21]
#[test]
fn a_restrictions_listeners_are_told_after_its_script() {
    let mut g = usable_game();
    let (c, item) = stranger_and_item(&mut g, "plain");
    let listener = g.stranger();
    g.w.get_mut(listener).unwrap().script = "hears".into();
    g.w.listen(c, listener, EVENT_RESTRICTION);
    g.data(item).props.properties = vec![RESTRICTION_PROPERTY];
    let mut conditions = Conditions::default()
        .with("cond_500", sets_can_use(c, 1))
        .with("hears", notes_event(listener));
    assert!(can_use(&mut g, &sheets(), &mut conditions, c, item));
    let locals = &g.w.get(listener).unwrap().locals;
    assert_eq!(
        locals.ints.get("kind").copied(),
        Some(crate::scripting::events::LISTENER)
    );
    assert_eq!(locals.objects.get("creator").copied(), Some(c));
}

/// When CanUseItem is asked of an item holding a property that is not a restriction, the creature shall run no script for
/// it. [`CCCreature::ForScript_CanUseItem` 0x006AE8B0 at 0x006AEA1B]
#[test]
fn a_property_of_another_type_runs_no_script() {
    let mut g = usable_game();
    let (c, item) = stranger_and_item(&mut g, "plain");
    g.data(item).props.properties = vec![NOT_A_RESTRICTION];
    let mut conditions = Conditions::default().with("cond_502", sets_can_use(c, 0));
    assert!(
        can_use(&mut g, &sheets(), &mut conditions, c, item),
        "a script that would refuse is not run"
    );
}

/// Whether the interface's question for the restriction [`RESTRICTION_PROPERTY`] is answered true, its script one of `conditions`.
fn meets(g: &mut Game, conditions: &mut Conditions, c: u32, item: u32) -> bool {
    let sheets = sheets();
    let mut f = crate::scripting::delivery::functions(&mut g.w);
    f.game.tables = Some(&sheets);
    f.game.scripts = Some(conditions);
    meets_item_property_condition(&mut f, c, item, RESTRICTION_PROPERTY)
}

/// What a restriction's script leaves and whether the interface's question is answered true.
struct Left {
    case: &'static str,
    value: i32,
    answer: bool,
}

const fn left(case: &'static str, value: i32, answer: bool) -> Left {
    Left { case, value, answer }
}

const LEFT: [Left; 4] = [
    left("1", 1, true),
    left("0", 0, false),
    left("2", 2, false),
    left("minus 1", -1, false),
];

/// When the interface asks whether a creature meets an item's restriction, the creature shall immediately answer true
/// exactly when the script left 1. [`CCCreature::MeetsItemPropertyCondition` 0x006ACF60 at 0x006AD0E6]
/// Lodged here, the interface's at its rollout.
#[test]
fn the_interfaces_question_for_a_restriction_is_true_only_for_1() {
    for Left { case, value, answer } in LEFT {
        let mut g = usable_game();
        let (c, item) = stranger_and_item(&mut g, "plain");
        let mut conditions = Conditions::default().with("cond_500", sets_can_use(c, value));
        assert_eq!(
            meets(&mut g, &mut conditions, c, item),
            answer,
            "the script leaves {case}"
        );
    }
}

/// When the interface asks again whether a creature meets an item's restriction, the creature shall not remember the last
/// answer. [`CCCreature::MeetsItemPropertyCondition` 0x006ACF60 at 0x006ACFE5]
/// Lodged here, the interface's at its rollout.
#[test]
fn the_interfaces_questions_do_not_carry_over() {
    let mut g = usable_game();
    let (c, item) = stranger_and_item(&mut g, "plain");
    let mut passes = Conditions::default().with("cond_500", sets_can_use(c, 1));
    let mut silent = Conditions::default().with("cond_500", vec![]);
    assert!(meets(&mut g, &mut passes, c, item));
    assert!(!meets(&mut g, &mut silent, c, item));
    assert!(meets(&mut g, &mut passes, c, item));
}
