//! The creature's requirements: the script commands of its own state (its race, plot flag, the flags of
//! `SetObjectProperty`, its packages and combatant type, its rank, the equipment and map flags, its name, its first
//! entry into an area), what a failed pop does, and the two of its client update a script's change waits for.

use super::*;
use crate::scripting::commands::names::{
    GET_COMBATANT_TYPE, GET_NAME, GET_PACKAGE, GET_PACKAGE_AI, IS_CONTROLLED, SET_CAN_CHANGE_EQUIPMENT,
    SET_CAN_USE_ITEM, SET_CREATURE_CAN_BE_TRACKED, SET_CREATURE_IS_GHOST, SET_CREATURE_IS_STATUE,
    SET_CREATURE_RACIAL_TYPE, SET_CREATURE_RANK, SET_LOC_NAME, SET_OBJECT_ALWAYS_VISIBLE, SET_REACTION_OVERRIDE,
    SET_STEALTH_ENABLED, SHOW_AS_ALLY_ON_MAP,
};
use crate::scripting::machine::{Machine, Op, Script};
use crate::test_support::trace::Trace;
use std::sync::Arc;

/// One of an object's fields by its state key, as the engine's readers take it.
fn field(w: &World, o: u32, key: &str) -> Option<i32> {
    w.object_field(o, key)
        .or_else(|| w.model_state(o).unwrap().field(key))
        .and_then(|v| v.word())
}

/// The object kinds a case names, made in the area at the origin.
#[derive(Clone, Copy, Debug)]
enum Of {
    Creature,
    Placeable,
    Item,
    Trigger,
    Area,
    Module,
    Party,
    Gone,
    NeverMade,
    Invalid,
}

/// An object of `kind` (or an id naming none) in `area`.
fn of_kind(w: &mut World, area: u32, kind: Of) -> u32 {
    match kind {
        Of::Creature => template_creature(w, area, 0, Vec3::ZERO),
        Of::Placeable => placeable(w, area, Vec3::ZERO),
        Of::Item => object(w, area, ObjectType::Item, "i", Vec3::ZERO),
        Of::Trigger => object(w, area, ObjectType::Trigger, "t", Vec3::ZERO),
        Of::Area => area,
        Of::Module => w.module(),
        Of::Party => w.party(),
        Of::Gone => gone(w, area),
        Of::NeverMade => gone(w, area) + 100,
        Of::Invalid => OBJECT_INVALID,
    }
}

/// A script command run by `caller` with `args` as given cells (their types as given), the install's `data` at hand:
/// what it left on the stack, or the script's failure.
fn run(
    w: &mut World,
    caller: u32,
    command: u16,
    args: &[Value],
    data: Option<&dyn crate::world::game::Data>,
) -> Result<Vec<Value>, String> {
    let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command,
        args: args.len() as u8,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = data;
    machine.run(&script, &mut f).map_err(|e| format!("{e:?}"))?;
    Ok(machine.stack().to_vec())
}

/// A case of a new race: the race the creature holds, the race given, the LOD class it is filed under after.
struct Race {
    case: &'static str,
    held: i32,
    given: i32,
    lod_class: i32,
}

/// When a script gives a creature a race other than its own, the creature shall immediately rebuild its model, filed
/// under LOD class 1; its own race shall rebuild nothing. [SETCREATURERACIALTYPE 0x0065A600: SetAppearance 0x006C1400
/// at 0x0065A67E, the LOD class +0x240 at 0x006C1551]
#[test]
fn a_new_race_rebuilds_the_creatures_model() {
    use crate::rendering::model_lod_level::{LOD_CLASS_LEFT, LOD_CLASS_PARTY};
    #[rustfmt::skip]
    let cases = [
        Race { case: "another race", held: 1, given: 3, lod_class: LOD_CLASS_LEFT },
        Race { case: "its own race", held: 3, given: 3, lod_class: LOD_CLASS_PARTY },
    ];
    for case in cases {
        let (mut w, area) = world();
        let c = template_creature(&mut w, area, 0, Vec3::ZERO);
        template_field(&mut w, c, "creature.identity.race", case.held);
        drawn_at_lod(&mut w, c, LOD_CLASS_PARTY);
        assert!(
            call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(c), I(case.given)]).is_empty(),
            "{}",
            case.case
        );
        assert_eq!(w.model_state(c).unwrap().lod_class, case.lod_class, "{}", case.case);
        assert_eq!(
            field(&w, c, "creature.identity.race"),
            Some(case.given),
            "{}",
            case.case
        );
    }
}

/// If a script gives a race to an object that is no creature, or to no object, then the creature shall immediately
/// store no race and push nothing. [SETCREATURERACIALTYPE 0x0065A600: slot +0x10 0x0065A650, the JZ 0x0065A656, the
/// return 0x0065A684]
#[test]
fn a_race_given_to_no_creature_is_stored_nowhere() {
    for kind in [Of::Placeable, Of::Item, Of::Area, Of::Module] {
        let (mut w, area) = world();
        let caller = template_creature(&mut w, area, 0, Vec3::ZERO);
        let o = of_kind(&mut w, area, kind);
        assert!(
            call(&mut w, caller, SET_CREATURE_RACIAL_TYPE, &[O(o), I(3)]).is_empty(),
            "{kind:?}"
        );
        assert_eq!(field(&w, o, "creature.identity.race"), None, "{kind:?}");
    }
    let (mut w, area) = world();
    let caller = template_creature(&mut w, area, 0, Vec3::ZERO);
    assert!(call(&mut w, caller, SET_CREATURE_RACIAL_TYPE, &[O(OBJECT_INVALID), I(3)]).is_empty());
}

/// The values a requirement gives one object in turn, and the flag each leaves: any int but 0 is 1.
const FLAG_STEPS: [(i32, i32); 6] = [(9, 1), (-1, 1), (1, 1), (0, 0), (5, 1), (0, 0)];

/// When a script sets an object its id finds always visible, the creature shall immediately store the int as a flag,
/// any value but 0 as 1, the last call standing. [SetObjectAlwaysVisible 0x00661C00: the object 0x00661C16, the int
/// 0x00661C34, SETNZ at 0x00661C55]
#[test]
fn always_visible_is_stored_as_a_flag_on_any_object_found() {
    for kind in [Of::Creature, Of::Placeable, Of::Item, Of::Trigger] {
        let (mut w, area) = world();
        let caller = template_creature(&mut w, area, 0, Vec3::ZERO);
        let o = of_kind(&mut w, area, kind);
        for (value, flag) in FLAG_STEPS {
            assert!(call(&mut w, caller, SET_OBJECT_ALWAYS_VISIBLE, &[O(o), I(value)]).is_empty());
            assert_eq!(field(&w, o, "scene.always_visible"), Some(flag), "{kind:?} {value}");
        }
        assert_eq!(
            field(&w, caller, "scene.always_visible"),
            Some(0),
            "{kind:?}: the caller"
        );
    }
}

/// If a script sets always visible on an id GetObjectById does not find (the module, an area, the party, a destroyed
/// or never made id), then the creature shall immediately store nothing and push nothing. [SetObjectAlwaysVisible
/// 0x00661C00: GetObjectById 0x005D5BE0, the JZ at 0x00661C4F, XOR EAX at 0x00661C5E]
#[test]
fn always_visible_on_no_object_is_stored_nowhere() {
    let kinds = [Of::Module, Of::Area, Of::Party, Of::Gone, Of::NeverMade, Of::Invalid];
    for kind in kinds {
        let (mut w, area) = world();
        let caller = template_creature(&mut w, area, 0, Vec3::ZERO);
        let o = of_kind(&mut w, area, kind);
        assert!(
            call(&mut w, caller, SET_OBJECT_ALWAYS_VISIBLE, &[O(o), I(1)]).is_empty(),
            "{kind:?}"
        );
        if let Some(x) = w.model_state(o) {
            assert!(!x.scene.always_visible, "{kind:?}");
        }
        assert_eq!(
            field(&w, caller, "scene.always_visible"),
            Some(0),
            "{kind:?}: the caller"
        );
    }
}

/// A case of the plot flag: the flags set in turn, health and mana after one regeneration step (each 4 and 2 a step).
struct Plot {
    case: &'static str,
    flags: &'static [i32],
    health: f32,
    mana: f32,
}

/// Whenever a creature's plot flag is set to any int but 0, the properties shall immediately at each regeneration step
/// leave its health where it is, its mana regenerating. [ForScript_SetPlot 0x006AD1A0: Health alone, PUSH 0x7 at
/// 0x006AD1E3; SetRegenerationParameter 0x0079C4D0 kind 2, SETNZ 0x0079C4F6-0x0079C4FE; Regenerate 0x0079CAD0, +0x74 at
/// 0x0079CADA]
#[test]
fn a_plot_creatures_health_does_not_regenerate() {
    #[rustfmt::skip]
    let cases = [
        Plot { case: "never plot", flags: &[], health: 54.0, mana: 22.0 },
        Plot { case: "plot 1", flags: &[1], health: 50.0, mana: 22.0 },
        Plot { case: "plot 3", flags: &[3], health: 50.0, mana: 22.0 },
        Plot { case: "plot -2", flags: &[-2], health: 50.0, mana: 22.0 },
        Plot { case: "plot 1, then 0", flags: &[1, 0], health: 54.0, mana: 22.0 },
    ];
    for case in cases {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        set(&mut w, c, HEALTH_REGEN, BASE, 4.0);
        set(&mut w, c, MANA_REGEN, BASE, 2.0);
        for &flag in case.flags {
            call(&mut w, c, SET_PLOT, &[O(c), I(flag)]);
        }
        frames(&mut w, &Sight::default(), &[16.0, 3001.0]);
        let after = (get(&mut w, c, HEALTH, CURRENT), get(&mut w, c, MANA, CURRENT));
        assert_eq!(after, (case.health, case.mana), "{}", case.case);
    }
}

/// If a script sets the plot flag of an id naming no object, then the creature shall immediately change no object and
/// push nothing. [SetPlot 0x00659B70: no object, the return at 0x00659BCD]
#[test]
fn a_plot_flag_on_no_object_changes_nothing() {
    let (mut w, area) = world();
    let c = template_creature(&mut w, area, 0, Vec3::ZERO);
    let p = placeable(&mut w, area, Vec3::ZERO);
    let states = |w: &World| [c, p].map(|o| w.object_records(o).unwrap());
    let before = states(&w);
    for o in [p + 100, OBJECT_INVALID] {
        assert!(call(&mut w, c, SET_PLOT, &[O(o), I(1)]).is_empty(), "{o}");
    }
    assert_eq!(states(&w), before);
    assert!(
        call(&mut w, c, SET_PLOT, &[O(p), I(1)]).is_empty(),
        "a found object: nothing pushed either"
    );
}

/// A case of `SetObjectProperty`'s creature flags: the command, its state key, what a creature holds after a 5.
struct Flag {
    case: &'static str,
    command: u16,
    key: &'static str,
    on_a_creature: i32,
}

/// When a script sets a creature's statue, ghost, stealth, trackable or can-use-item value, the creature shall
/// immediately store the int whole, the statue as a flag, and store nothing on any other kind of object.
/// [SetObjectProperty 0x0066BE50: the creature cast slot 0x10 at 0x0066BEB8; the ghost 0x0066BF76, the statue SETNZ
/// 0x0066BF90, the stealth 0x0066BFA8, the trackable +0xB94 at 0x0066BFF7, the can-use +0xC70 at 0x0066C00C]
#[test]
fn the_creatures_own_values_are_stored_on_a_creature_alone() {
    #[rustfmt::skip]
    let cases = [
        Flag { case: "the ghost", command: SET_CREATURE_IS_GHOST, key: "creature.controller.ghost", on_a_creature: 5 },
        Flag { case: "the stealth", command: SET_STEALTH_ENABLED, key: "creature.concealment.stealth_mode", on_a_creature: 5 },
        Flag { case: "the trackable", command: SET_CREATURE_CAN_BE_TRACKED, key: "creature.concealment.trackable", on_a_creature: 5 },
        Flag { case: "the can-use-item", command: SET_CAN_USE_ITEM, key: "creature.gear.item_condition_result", on_a_creature: 5 },
        Flag { case: "the statue", command: SET_CREATURE_IS_STATUE, key: "creature.statue.is_statue", on_a_creature: 1 },
    ];
    for case in cases {
        let (mut w, area) = world();
        let c = template_creature(&mut w, area, 0, Vec3::ZERO);
        call(&mut w, c, case.command, &[O(c), I(5)]);
        assert_eq!(field(&w, c, case.key), Some(case.on_a_creature), "{}", case.case);
        for kind in [Of::Placeable, Of::Item] {
            let o = of_kind(&mut w, area, kind);
            assert!(
                call(&mut w, c, case.command, &[O(o), I(5)]).is_empty(),
                "{}: {kind:?}",
                case.case
            );
            assert_eq!(field(&w, o, case.key), None, "{}: {kind:?}", case.case);
        }
    }
}

/// A case of a template value asked: the command, the object, the value its template gave (0 none), the answer.
struct Asked {
    case: &'static str,
    command: u16,
    of: Of,
    held: i32,
    answer: i32,
}

/// When a script asks a creature's package, AI package or combatant type, the creature shall immediately answer the int
/// its template gave, and 0 for an object that is no creature or for no object. [GetPackage 0x00661430: +0x7E8 at
/// 0x00661466, the 0 at 0x0066143D, JZ 0x00661464; GetPackageAI 0x00661490: +0x7EC at 0x006614C6, JZ 0x006614C4;
/// GetCombatantType 0x00664640: +0xBD4 at 0x0066467E, JZ 0x0066467C; GetCreatureById 0x005D58C0]
#[test]
fn a_creatures_packages_and_combatant_type_are_answered_as_its_template_gave_them() {
    #[rustfmt::skip]
    let cases = [
        Asked { case: "a creature's package", command: GET_PACKAGE, of: Of::Creature, held: 7, answer: 7 },
        Asked { case: "a creature's package of 12", command: GET_PACKAGE, of: Of::Creature, held: 12, answer: 12 },
        Asked { case: "a placeable's package", command: GET_PACKAGE, of: Of::Placeable, held: 7, answer: 0 },
        Asked { case: "an item's package", command: GET_PACKAGE, of: Of::Item, held: 7, answer: 0 },
        Asked { case: "a trigger's package", command: GET_PACKAGE, of: Of::Trigger, held: 7, answer: 0 },
        Asked { case: "an area's package", command: GET_PACKAGE, of: Of::Area, held: 7, answer: 0 },
        Asked { case: "a creature's AI package", command: GET_PACKAGE_AI, of: Of::Creature, held: 9, answer: 9 },
        Asked { case: "a creature never given an AI package", command: GET_PACKAGE_AI, of: Of::Creature, held: 0, answer: 0 },
        Asked { case: "a placeable's AI package", command: GET_PACKAGE_AI, of: Of::Placeable, held: 7, answer: 0 },
        Asked { case: "an area's AI package", command: GET_PACKAGE_AI, of: Of::Area, held: 7, answer: 0 },
        Asked { case: "a creature's combatant type 1", command: GET_COMBATANT_TYPE, of: Of::Creature, held: 1, answer: 1 },
        Asked { case: "a creature's combatant type 7", command: GET_COMBATANT_TYPE, of: Of::Creature, held: 7, answer: 7 },
        Asked { case: "a creature's combatant type -1", command: GET_COMBATANT_TYPE, of: Of::Creature, held: -1, answer: -1 },
        Asked { case: "a creature never given a combatant type", command: GET_COMBATANT_TYPE, of: Of::Creature, held: 0, answer: 0 },
        Asked { case: "a trigger's combatant type", command: GET_COMBATANT_TYPE, of: Of::Trigger, held: 1, answer: 0 },
        Asked { case: "an area's combatant type", command: GET_COMBATANT_TYPE, of: Of::Area, held: 1, answer: 0 },
    ];
    // Each value's own key, the other two held at another value so a read of the wrong one shows.
    let keys = [
        (GET_PACKAGE, "creature.profile.package"),
        (GET_PACKAGE_AI, "creature.profile.package_ai"),
        (GET_COMBATANT_TYPE, "creature.profile.combatant"),
    ];
    for case in cases {
        let (mut w, area) = world();
        let o = of_kind(&mut w, area, case.of);
        for (command, key) in keys {
            let value = if command == case.command {
                case.held
            } else {
                case.held + 100
            };
            if value != 0 {
                template_field(&mut w, o, key, value);
            }
        }
        let hero = w.hero();
        assert_eq!(int(&mut w, hero, case.command, &[O(o)]), case.answer, "{}", case.case);
    }
    for command in [GET_PACKAGE, GET_PACKAGE_AI, GET_COMBATANT_TYPE] {
        for kind in [Of::Gone, Of::NeverMade, Of::Invalid] {
            let (mut w, area) = world();
            let o = of_kind(&mut w, area, kind);
            let hero = w.hero();
            assert_eq!(int(&mut w, hero, command, &[O(o)]), 0, "{command} of {kind:?}");
        }
    }
}

/// When a script sets a creature's rank, the creature shall immediately store it on the creature its id names, not the
/// caller, pushing nothing; an id naming nothing shall change nothing. [SetCreatureRank 0x00664520: the object
/// 0x0066453D, the int 0x0066455C, the JZ at 0x00664576, XOR EAX at 0x0066458A]
#[test]
fn a_rank_is_stored_on_the_creature_named() {
    let (mut w, area) = world();
    let caller = template_creature(&mut w, area, 0, Vec3::ZERO);
    let named = template_creature(&mut w, area, 0, Vec3::ZERO);
    assert!(call(&mut w, caller, SET_CREATURE_RANK, &[O(named), I(3)]).is_empty());
    assert_eq!(field(&w, named, "creature.profile.rank"), Some(3));
    for kind in [Of::Gone, Of::NeverMade, Of::Invalid] {
        let o = of_kind(&mut w, area, kind);
        assert!(
            call(&mut w, caller, SET_CREATURE_RANK, &[O(o), I(4)]).is_empty(),
            "{kind:?}"
        );
    }
    assert_eq!(field(&w, caller, "creature.profile.rank"), Some(0), "the caller");
}

/// When a script sets whether a creature can change its equipment, the creature shall immediately store the int as a
/// flag, any value but 0 as 1, the last call standing, on the creature named alone. [SetCanChangeEquipment 0x00665C80:
/// the object 0x00665C8E, the int 0x00665CB4, SETNZ DL at 0x00665CE0, the attribute's setter at 0x00665CE4]
#[test]
fn can_change_equipment_is_stored_as_a_flag_on_the_creature() {
    let (mut w, area) = world();
    let caller = template_creature(&mut w, area, 0, Vec3::ZERO);
    let c = template_creature(&mut w, area, 0, Vec3::ZERO);
    for (value, flag) in FLAG_STEPS {
        assert!(call(&mut w, caller, SET_CAN_CHANGE_EQUIPMENT, &[O(c), I(value)]).is_empty());
        assert_eq!(
            field(&w, c, "creature.gear.can_change_equipment"),
            Some(flag),
            "{value}"
        );
    }
    assert_eq!(
        field(&w, caller, "creature.gear.can_change_equipment"),
        Some(1),
        "the caller"
    );
}

/// If a script sets whether an object that is no creature, or no object, can change its equipment, then the creature
/// shall immediately store nothing and push nothing. [SetCanChangeEquipment 0x00665C80: GetCreatureById 0x005D58C0, the
/// JZ at 0x00665CCF, XOR EAX at 0x00665CE6]
#[test]
fn can_change_equipment_on_no_creature_is_stored_nowhere() {
    let kinds = [
        Of::Placeable,
        Of::Item,
        Of::Trigger,
        Of::Area,
        Of::Module,
        Of::Gone,
        Of::Invalid,
    ];
    for kind in kinds {
        let (mut w, area) = world();
        let caller = template_creature(&mut w, area, 0, Vec3::ZERO);
        let o = of_kind(&mut w, area, kind);
        assert!(
            call(&mut w, caller, SET_CAN_CHANGE_EQUIPMENT, &[O(o), I(0)]).is_empty(),
            "{kind:?}"
        );
        assert!(w.creature(o).is_none_or(|c| c.gear.can_change_equipment), "{kind:?}");
    }
}

/// Whenever a creature's quickbar is locked, the creature shall immediately answer its item abilities locked out
/// exactly while SetCanChangeEquipment last gave it 0. [SetCanChangeEquipment 0x00665C80, +0x5F4; the quickbar lock's
/// test 0x006AE93B]
#[test]
fn a_locked_quickbar_locks_out_a_creature_that_cannot_change_equipment() {
    /// A case: the values given in turn, whether its item abilities are locked out after.
    struct Lock {
        case: &'static str,
        values: &'static [i32],
        locked_out: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Lock { case: "never set", values: &[], locked_out: false },
        Lock { case: "set to 0", values: &[0], locked_out: true },
        Lock { case: "0, then 7", values: &[0, 7], locked_out: false },
    ];
    for Lock {
        case,
        values,
        locked_out,
    } in cases
    {
        let (mut w, area) = world();
        let c = template_creature(&mut w, area, 0, Vec3::ZERO);
        locked_quickbar(&mut w, c);
        for &v in values {
            call(&mut w, c, SET_CAN_CHANGE_EQUIPMENT, &[O(c), I(v)]);
        }
        assert_eq!(
            crate::game::items::can_use::quickbar_locked_out(&w, c),
            locked_out,
            "{case}"
        );
    }
}

/// ShowAsAllyOnMap(o, v) run by the hero; what it left on the stack.
fn show_as_ally(w: &mut World, o: u32, v: i32) -> Vec<Value> {
    let hero = w.hero();
    call(w, hero, SHOW_AS_ALLY_ON_MAP, &[O(o), I(v)])
}

/// When a script shows a creature as an ally on the map, the creature shall immediately store the int as a flag, any
/// value but 0 as 1, the last call standing; on no creature it shall store nothing. [ShowAsAllyOnMap 0x006665C0: SETNZ
/// DL at 0x00666635, the setter at 0x0066663F, GetCreatureById 0x005D58C0 and the JZ at 0x00666625, XOR EAX at
/// 0x00666641]
#[test]
fn show_as_ally_is_stored_as_a_flag_on_a_creature_alone() {
    let (mut w, area) = world();
    let c = template_creature(&mut w, area, 0, Vec3::ZERO);
    for (value, flag) in FLAG_STEPS {
        assert!(show_as_ally(&mut w, c, value).is_empty());
        assert_eq!(
            field(&w, c, "creature.ally_marker.show_as_ally_on_map"),
            Some(flag),
            "{value}"
        );
    }
    let kinds = [
        Of::Placeable,
        Of::Item,
        Of::Trigger,
        Of::Area,
        Of::Module,
        Of::Gone,
        Of::Invalid,
    ];
    for kind in kinds {
        let o = of_kind(&mut w, area, kind);
        assert!(show_as_ally(&mut w, o, 1).is_empty(), "{kind:?}");
        assert!(
            w.creature(o).is_none_or(|c| !c.ally_marker.show_as_ally_on_map),
            "{kind:?}"
        );
    }
}

/// Whenever a party member perceives a creature that is not hostile, the creature shall at the next update be listed on
/// the map exactly while it is shown as an ally. [ShowAsAllyOnMap 0x006665C0, +0xCB4; CCParty::UpdateHostileIndicators
/// 0x00633E10]
#[test]
fn a_perceived_friend_shown_as_an_ally_is_on_the_map() {
    /// A case: the values given in turn, whether the friend is listed after.
    struct Shown {
        case: &'static str,
        values: &'static [i32],
        listed: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Shown { case: "never shown", values: &[], listed: false },
        Shown { case: "shown with 2", values: &[2], listed: true },
        Shown { case: "shown, then 0", values: &[2, 0], listed: false },
    ];
    for Shown { case, values, listed } in cases {
        let (mut w, area) = world();
        let hero = leader(&mut w, Vec3::ZERO);
        perception_range(&mut w, hero, 35.0);
        let friend = creature(&mut w, area, 0, Vec3::new(10.0, 0.0, 0.0));
        frames(&mut w, &Sight::default(), &[16.0]);
        assert!(perceives(&mut w, hero, friend), "{case}: fixture");
        for &v in values {
            show_as_ally(&mut w, friend, v);
        }
        let expected = if listed { vec![friend, hero] } else { vec![hero] };
        assert_eq!(
            crate::gui::panels::map::map_creatures(&w, &[hero], hero),
            expected,
            "{case}"
        );
    }
}

/// The talk table's string 1234.
const NAME: i32 = 1234;

/// The install's talk table with [`NAME`]'s text.
fn talk_table() -> crate::test_support::Fixture {
    crate::test_support::Fixture::default().strings(crate::test_support::Strings::default().string(NAME, "Duncan"))
}

/// When a script asks the name of a creature given a name strref, or of an area, the creature shall immediately answer
/// the talk table's text of that strref (the area's `.are` Name), and "" for an area with none. [GETNAME 0x0066BBA0:
/// LocString::GetText at 0x0066BC33, the area's Name +0x158 at 0x0066BC58]
#[test]
fn a_name_is_the_talk_tables_text_of_its_strref() {
    let data = talk_table();
    let (mut w, area) = world();
    let c = template_creature(&mut w, area, 0, Vec3::ZERO);
    run(&mut w, c, SET_LOC_NAME, &[O(c), I(NAME)], Some(&data)).unwrap();
    let named = named_area(&mut w, "bhm500ar_tower_harrowing", Some(NAME));
    let unnamed = named_area(&mut w, "other", None);
    // (case, the object asked, the name)
    let cases = [
        ("a creature", c, "Duncan"),
        ("a named area, not its tag", named, "Duncan"),
        ("an area with no Name", unnamed, ""),
    ];
    for (case, o, name) in cases {
        let got = run(&mut w, c, GET_NAME, &[O(o)], Some(&data)).unwrap();
        assert_eq!(got, [Value::String(Arc::from(name))], "{case}");
    }
}

/// If a script asks IsControlled of no object or of an object that is no creature, then the creature shall immediately
/// answer 0, a creature selected or none. [ForScript_IsControlled 0x006316D0: -1 at 0x006316D5, the selection's lookup
/// 0x006316E2; IsControlled 0x00660C90, MOVZX at 0x00660CC9]
#[test]
fn is_controlled_of_no_creature_answers_0() {
    /// A case: whether a creature is selected, the object asked.
    struct Asking {
        case: &'static str,
        selected: bool,
        kind: Of,
    }
    #[rustfmt::skip]
    let cases = [
        Asking { case: "no object, a creature selected", selected: true, kind: Of::Invalid },
        Asking { case: "no object, none selected", selected: false, kind: Of::Invalid },
        Asking { case: "a placeable", selected: true, kind: Of::Placeable },
        Asking { case: "an area", selected: true, kind: Of::Area },
    ];
    for Asking { case, selected, kind } in cases {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        if selected {
            control(&mut w, c);
        } else {
            control_none(&mut w);
        }
        let o = of_kind(&mut w, area, kind);
        let hero = w.hero();
        assert_eq!(call(&mut w, hero, IS_CONTROLLED, &[O(o)]), [I(0)], "{case}");
    }
}

/// If a script's state command finds a cell of the wrong type where it pops its object or its int, then the creature
/// shall immediately fail the script and store nothing. [SETREACTIONOVERRIDE 0x0065BB70: -0x27F at 0x0065BB86;
/// SETCREATURERACIALTYPE 0x0065A600: the JNZ 0x0065A614, the JZ 0x0065A633, -0x27F at 0x0065A616]
#[test]
fn a_failed_pop_fails_the_script_and_stores_nothing() {
    /// The cell given the wrong type.
    #[derive(Clone, Copy)]
    enum Wrong {
        Object,
        Int,
    }
    /// A case: the command, the state key it would store, the cell of the wrong type.
    struct Pop {
        case: &'static str,
        command: u16,
        key: &'static str,
        wrong: Wrong,
    }
    #[rustfmt::skip]
    let cases = [
        Pop { case: "SetReactionOverride, an int for its object", command: SET_REACTION_OVERRIDE, key: "allegiance.reaction_override", wrong: Wrong::Object },
        Pop { case: "SetReactionOverride, a float for its int", command: SET_REACTION_OVERRIDE, key: "allegiance.reaction_override", wrong: Wrong::Int },
        Pop { case: "SetCreatureRacialType, an int for its object", command: SET_CREATURE_RACIAL_TYPE, key: "creature.identity.race", wrong: Wrong::Object },
        Pop { case: "SetCreatureRacialType, a float for its int", command: SET_CREATURE_RACIAL_TYPE, key: "creature.identity.race", wrong: Wrong::Int },
    ];
    for Pop {
        case,
        command,
        key,
        wrong,
    } in cases
    {
        let (mut w, area) = world();
        let c = template_creature(&mut w, area, 0, Vec3::ZERO);
        let args = match wrong {
            Wrong::Object => [I(1), I(3)],
            Wrong::Int => [O(c), F(3.0)],
        };
        let before = field(&w, c, key);
        assert!(run(&mut w, c, command, &args, None).is_err(), "{case}");
        assert_eq!(field(&w, c, key), before, "{case}");
    }
}

/// When the host shows or hides a creature, the creature shall immediately store its throttle's wake-up value for a show
/// and 0 for a hide, a later store in place of an earlier; a set to the state it holds shall store nothing.
/// [CCCreature::SetVisible 0x006AA890: the return at its head, -1.0 on a show at 0x006AA8B4, 0.0 on a hide at 0x006AA8AA,
/// the one accumulator +0xD00 stored at 0x006AA8BC]
#[test]
fn a_change_of_visibility_is_stored_for_the_throttle() {
    use crate::world::objects::scene::set_visible;
    let (mut w, area) = world();
    let c = template_creature(&mut w, area, 0, Vec3::ZERO);
    set_visible(
        &mut crate::scripting::delivery::functions(&mut w).game,
        c,
        true,
        0.0,
        0.0,
    );
    throttle_stored(&mut w, c);
    set_visible(
        &mut crate::scripting::delivery::functions(&mut w).game,
        c,
        true,
        0.0,
        0.0,
    );
    assert_eq!(throttle_stored(&mut w, c), None, "shown already: nothing");
    set_visible(
        &mut crate::scripting::delivery::functions(&mut w).game,
        c,
        false,
        0.0,
        0.0,
    );
    set_visible(
        &mut crate::scripting::delivery::functions(&mut w).game,
        c,
        true,
        0.0,
        0.0,
    );
    assert_eq!(throttle_stored(&mut w, c), Some(true), "a hide, a show: the show's");
    set_visible(
        &mut crate::scripting::delivery::functions(&mut w).game,
        c,
        false,
        0.0,
        0.0,
    );
    assert_eq!(throttle_stored(&mut w, c), Some(false), "a hide: 0.0");
}

/// After a script enables a party creature's stealth, the creature shall give its hand item the stealth effect at the
/// next client update, and not inside the call. [SetStealthEnabled's dirty byte +0x7F8;
/// CCCreature::RefreshHandItemStealth 0x006BC420, from AIUpdate 0x006BD4D0 at 0x006BD6E3; the in-party branch
/// 0x006BC439]
#[test]
fn a_hand_items_stealth_waits_for_the_client_update() {
    let (mut w, _) = world();
    let hero = leader(&mut w, Vec3::ZERO);
    let item = in_hand(&mut w, hero);
    join_party(&mut w, hero);
    let trace = Trace::run(
        &mut w,
        |w| vec![w.effects(item).unwrap().len()],
        |w| _ = call(w, hero, SET_STEALTH_ENABLED, &[O(hero), I(1)]),
        2,
        |w| _ = crate::game::creature_update::client_update(w, None, hero, None),
    );
    trace.at_next_update(&1);
    trace.never(&2);
}
