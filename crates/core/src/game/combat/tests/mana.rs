//! Tests of the script commands that read and write mana, stamina and the attributes, and the depletion they raise.

use super::*;

/// GetCreatureManaOrStamina (0x0066CC30) answers property 8's current (slot +0x24, 0x0066CCBC), not its total,
/// truncated toward zero (`_ftol2_sse` at 0x0066CCCA): 7.9 answers 7, by either command. Mana is held to its total:
/// 0 before a maximum is given.
#[test]
fn get_creature_mana_or_stamina_0x0066cc30_answers_the_current_truncated_not_the_total() {
    let mut w = World::default();
    let c = creature(&mut w);
    call(&mut w, c, SET_CREATURE_MANA, &[O(c), I(15)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_MANA, &[O(c)]), [I(0)], "no maximum");
    call(&mut w, c, SET_CREATURE_MAX_MANA, &[O(c), I(40)]);
    call(&mut w, c, SET_CREATURE_MANA, &[O(c), I(12)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_MANA, &[O(c)]), [I(12)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_MAX_MANA, &[O(c)]), [I(40)]);
    w.properties_mut(c).unwrap().store(MANA_STAMINA, CURRENT, 7.9);
    assert_eq!(call(&mut w, c, GET_CREATURE_MANA, &[O(c)]), [I(7)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_STAMINA, &[O(c)]), [I(7)]);
}

/// GetCreatureMana and GetCreatureStamina are one handler: both answer property 8, a warrior's and a mage's alike.
#[test]
fn get_creature_mana_or_stamina_0x0066cc30_is_one_property_whatever_the_class() {
    for class in [1.0, 2.0] {
        let mut w = World::default();
        let c = creature(&mut w);
        w.properties_mut(c).unwrap().store(27, BASE, class);
        call(&mut w, c, SET_CREATURE_MAX_STAMINA, &[O(c), I(30)]);
        call(&mut w, c, SET_CREATURE_STAMINA, &[O(c), I(18)]);
        assert_eq!(call(&mut w, c, GET_CREATURE_STAMINA, &[O(c)]), [I(18)], "class {class}");
        assert_eq!(call(&mut w, c, GET_CREATURE_MANA, &[O(c)]), [I(18)], "class {class}");
    }
}

/// Anything `GetCreatureById` (0x005D58C0) finds no creature for answers -1 (EDI's `OR -1` at 0x0066CC5E).
#[test]
fn get_creature_mana_or_stamina_0x0066cc30_answers_minus_1_for_anything_not_a_creature() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.place(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    for o in [p, OBJECT_INVALID] {
        assert_eq!(call(&mut w, c, GET_CREATURE_MANA, &[O(o)]), [I(-1)]);
        assert_eq!(call(&mut w, c, GET_CREATURE_STAMINA, &[O(o)]), [I(-1)]);
    }
}

/// `CCCreature::OnManaStaminaChanged` (0x006AFB90) queues EVENT_TYPE_MANA_STAM_DEPLETED (0x40) once, no delay, the
/// creature its creator (0x006AFC96), for a current above 0 before the write and at or below 0 after it:
/// - the old value must be above 0 (FCOM / TEST AH,5 / JP at 0x006AFC21): from 0, or from below 0, nothing;
/// - a current left above 0 (FCOMP / TEST AH,1 / JNZ at 0x006AFC30) raises nothing, however far it fell;
/// - a creature with event 64 switched off (`IsEventEnabled` 0x00698490 not 1, 0x006AFC48) gets nothing;
/// - a set with no property 8 (0x006AFBF1, 0x006AFBFB) reads its current as 0.0 (FLDZ at 0x006AFC11), so an old value
///   above 0 raises it;
/// - an old value that is NaN compares unordered with 0 (C0, C2 and C3 set, the JP at 0x006AFC2A taken): nothing;
/// - a current that is NaN compares unordered with 0, which sets C0, so the JNZ at 0x006AFC39 is taken: it is not at or
///   below 0, nothing.
#[test]
fn on_mana_stamina_changed_0x006afb90_raises_depleted_when_the_current_falls_to_zero() {
    struct Row {
        case: &'static str,
        with_mana: bool,
        current: f32,
        old: f32,
        event_off: bool,
        raised: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "from 30 to 0", with_mana: true, current: 0.0, old: 30.0, event_off: false, raised: true },
        Row { case: "from 0 to 0", with_mana: true, current: 0.0, old: 0.0, event_off: false, raised: false },
        Row { case: "from below 0", with_mana: true, current: 0.0, old: -4.0, event_off: false, raised: false },
        Row { case: "left above 0", with_mana: true, current: 0.5, old: 30.0, event_off: false, raised: false },
        Row { case: "the event off", with_mana: true, current: 0.0, old: 30.0, event_off: true, raised: false },
        Row { case: "no property 8", with_mana: false, current: 0.0, old: 10.0, event_off: false, raised: true },
        Row { case: "a NaN old value", with_mana: true, current: 0.0, old: f32::NAN, event_off: false, raised: false },
        Row { case: "a NaN current", with_mana: true, current: f32::NAN, old: 10.0, event_off: false, raised: false },
    ];
    for row in rows {
        let (mut w, c) = mana_world(row.with_mana);
        if row.with_mana {
            w.properties_mut(c).unwrap().store(MANA_STAMINA, CURRENT, row.current);
        }
        if row.event_off {
            w.script_state_mut(c)
                .unwrap()
                .disabled_events
                .insert(life::MANA_STAM_DEPLETED);
        }
        depleted_creators(&mut w, c);
        life::mana_changed(&mut w, &crate::game::NoTables, c, MANA_STAMINA, row.old);
        let raised = if row.raised { vec![c] } else { Vec::new() };
        assert_eq!(depleted_creators(&mut w, c), raised, "{}", row.case);
    }
}

/// SetCreatureManaOrStamina (0x0066CD00) on a creature: property 8's current becomes the int (FILD, 0x0066CD5A), as
/// GetCreatureMana reads it back, held by the depletable's own SetCurrent (slot +0x2C, 0x0066CDAA) within 0 and the
/// total: above the maximum stores the maximum, a negative value 0; the base and modifier stay.
#[test]
fn set_creature_mana_or_stamina_0x0066cd00_sets_the_current_within_the_minimum_and_the_total() {
    let (mut w, c) = mana_world(true);
    for (given, current) in [(12, 12), (55, 30), (-5, 0)] {
        call(&mut w, c, SET_CREATURE_MANA, &[O(c), I(given)]);
        assert_eq!(
            call(&mut w, c, GET_CREATURE_MANA, &[O(c)]),
            [I(current)],
            "given {given}"
        );
        assert_eq!(
            w.properties(c).map(|o| o.value(MANA_STAMINA, CURRENT)),
            Some(current as f32),
            "given {given}"
        );
    }
    let o = w.properties(c).unwrap();
    assert_eq!(o.value(MANA_STAMINA, BASE), 30.0);
    assert_eq!(o.value(MANA_STAMINA, MODIFIER), 0.0);
}

/// SetCreatureManaOrStamina (0x0066CD00) and SetCreatureMaxManaOrStamina (0x0066CE90) call the property's own slot (its
/// SetCurrent; its SetBase, slot +0x10, 0x0066CF3A), not `CCCreatureStats::SetCurrent` (0x0071B320) or `SetBase`
/// (0x0071B230): no `NotifyPropertyChanged`, so taking the current from above 0 to 0 queues no MANA_STAM_DEPLETED, by
/// any of the four commands, though the event is enabled.
#[test]
fn setting_mana_or_its_maximum_to_0_raises_no_mana_stam_depleted() {
    for command in [
        SET_CREATURE_MANA,
        SET_CREATURE_STAMINA,
        SET_CREATURE_MAX_MANA,
        SET_CREATURE_MAX_STAMINA,
    ] {
        let (mut w, c) = mana_world(true);
        set_property(&mut w, c, MANA_STAMINA, CURRENT, 30.0);
        depleted_creators(&mut w, c);
        call(&mut w, c, command, &[O(c), I(0)]);
        assert_eq!(call(&mut w, c, GET_CREATURE_MANA, &[O(c)]), [I(0)]);
        assert!(depleted_creators(&mut w, c).is_empty(), "command {command}");
    }
}

/// SetCreatureManaOrStamina (0x0066CD00, the `JZ` at 0x0066CD46) and SetCreatureMaxManaOrStamina (0x0066CE90, the `JZ`
/// at 0x0066CED6) leave anything `GetCreatureById` (0x005D58C0) finds no creature for as it is, a placeable with a
/// property 8 of its own too, and push nothing.
#[test]
fn setting_mana_or_its_maximum_leaves_anything_not_a_creature() {
    let (mut w, c) = mana_world(true);
    let area = w.place(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    w.properties_mut(p).unwrap().store(MANA_STAMINA, BASE, 30.0);
    w.properties_mut(p).unwrap().store(MANA_STAMINA, CURRENT, 20.0);
    for command in [
        SET_CREATURE_MANA,
        SET_CREATURE_STAMINA,
        SET_CREATURE_MAX_MANA,
        SET_CREATURE_MAX_STAMINA,
    ] {
        for o in [p, item, OBJECT_INVALID] {
            assert!(
                call(&mut w, c, command, &[O(o), I(5)]).is_empty(),
                "command {command}, object {o:#x}"
            );
        }
    }
    let o = w.properties(p).unwrap();
    assert_eq!(o.value(MANA_STAMINA, BASE), 30.0);
    assert_eq!(o.value(MANA_STAMINA, CURRENT), 20.0);
    assert!(w.properties(item).unwrap().is_empty());
    assert_eq!(call(&mut w, c, GET_CREATURE_MAX_MANA, &[O(c)]), [I(30)]);
}

/// SetCreatureMana and SetCreatureStamina are one handler: either writes property 8, which both getters read.
#[test]
fn set_creature_mana_or_stamina_0x0066cd00_is_one_property_for_both_commands() {
    let (mut w, c) = mana_world(true);
    call(&mut w, c, SET_CREATURE_STAMINA, &[O(c), I(9)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_MANA, &[O(c)]), [I(9)]);
    call(&mut w, c, SET_CREATURE_MANA, &[O(c), I(21)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_STAMINA, &[O(c)]), [I(21)]);
}

/// GetCreatureMaxManaOrStamina (0x0066CDC0) answers property 8's total (slot +0xC, `GetTotal`, 0x0066CE4C): the base
/// and the modifier, whatever the current, truncated toward zero (`_ftol2_sse` at 0x0066CE5A): 30.7 answers 30.
#[test]
fn get_creature_max_mana_or_stamina_0x0066cdc0_answers_the_total_truncated_not_the_current() {
    let (mut w, c) = mana_world(true);
    call(&mut w, c, SET_CREATURE_MANA, &[O(c), I(4)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_MAX_MANA, &[O(c)]), [I(30)]);
    call(
        &mut w,
        c,
        SET_CREATURE_PROPERTY,
        &[O(c), I(MANA_STAMINA), F(6.0), I(MODIFIER.number())],
    );
    assert_eq!(call(&mut w, c, GET_CREATURE_MAX_MANA, &[O(c)]), [I(36)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_MANA, &[O(c)]), [I(4)]);
    let (mut w, c) = mana_world(true);
    w.properties_mut(c).unwrap().store(MANA_STAMINA, BASE, 30.7);
    assert_eq!(call(&mut w, c, GET_CREATURE_MAX_MANA, &[O(c)]), [I(30)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_MAX_STAMINA, &[O(c)]), [I(30)]);
}

/// GetCreatureMaxMana and GetCreatureMaxStamina are one handler: both answer property 8's total, a warrior's and a
/// mage's alike.
#[test]
fn get_creature_max_mana_or_stamina_0x0066cdc0_is_one_property_whatever_the_class() {
    for class in [1.0, 2.0] {
        let (mut w, c) = mana_world(true);
        w.properties_mut(c).unwrap().store(27, BASE, class);
        call(&mut w, c, SET_CREATURE_MAX_STAMINA, &[O(c), I(25)]);
        assert_eq!(
            call(&mut w, c, GET_CREATURE_MAX_STAMINA, &[O(c)]),
            [I(25)],
            "class {class}"
        );
        assert_eq!(
            call(&mut w, c, GET_CREATURE_MAX_MANA, &[O(c)]),
            [I(25)],
            "class {class}"
        );
    }
}

/// Anything `GetCreatureById` (0x005D58C0) finds no creature for answers -1 (EDI's `OR -1` at 0x0066CDEE), a placeable
/// with a property 8 of its own too.
#[test]
fn get_creature_max_mana_or_stamina_0x0066cdc0_answers_minus_1_for_anything_not_a_creature() {
    let (mut w, c) = mana_world(true);
    let area = w.place(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    w.properties_mut(p).unwrap().store(MANA_STAMINA, BASE, 30.0);
    for o in [p, OBJECT_INVALID] {
        assert_eq!(call(&mut w, c, GET_CREATURE_MAX_MANA, &[O(o)]), [I(-1)]);
        assert_eq!(call(&mut w, c, GET_CREATURE_MAX_STAMINA, &[O(o)]), [I(-1)]);
    }
}

/// The helper's jump table (0x0066CFEF): 1 the total (0x006435C0), 2 the base (0x006436B0), 3 the current (0x006437A0),
/// 4 the modifier (0x00643890). GetCreatureAttribute (0x0066D0A0) pops the object, the property, then the value type
/// (0x0066CF6E, 0x0066CF8C, 0x0066CFA8 in the helper 0x0066CF60) and pushes one int (0x0066D0C7).
#[test]
fn get_creature_attribute_0x0066d0a0_answers_total_base_current_modifier_by_type() {
    use crate::world::properties::MODIFIER;
    let (mut w, c) = mana_world(true);
    let x = w.properties_mut(c).unwrap();
    x.store(MANA_STAMINA, MODIFIER, 6.0);
    x.store(MANA_STAMINA, CURRENT, 11.0);
    let ask = |w: &mut World, kind: crate::world::properties::PropertyValue| {
        call(w, c, GET_CREATURE_ATTRIBUTE, &[O(c), I(MANA_STAMINA), I(kind.number())])
    };
    assert_eq!(ask(&mut w, TOTAL), [I(36)]);
    assert_eq!(ask(&mut w, BASE), [I(30)]);
    assert_eq!(ask(&mut w, CURRENT), [I(11)]);
    assert_eq!(ask(&mut w, MODIFIER), [I(6)]);
}

/// The float is truncated toward zero (`_ftol2_sse` at 0x0066D0BB): 7.9 answers 7, -2.5 answers -2.
#[test]
fn get_creature_attribute_0x0066d0a0_truncates_toward_zero() {
    use crate::world::properties::MODIFIER;
    let (mut w, c) = mana_world(true);
    let x = w.properties_mut(c).unwrap();
    x.store(MANA_STAMINA, CURRENT, 7.9);
    x.store(MANA_STAMINA, MODIFIER, -2.5);
    assert_eq!(
        call(
            &mut w,
            c,
            GET_CREATURE_ATTRIBUTE,
            &[O(c), I(MANA_STAMINA), I(CURRENT.number())]
        ),
        [I(7)]
    );
    assert_eq!(
        call(
            &mut w,
            c,
            GET_CREATURE_ATTRIBUTE,
            &[O(c), I(MANA_STAMINA), I(MODIFIER.number())]
        ),
        [I(-2)]
    );
}

/// A value type outside 1 to 4 leaves the helper's -1.0 (0x00AE2E00, the JA at 0x0066CFE9): -1.
#[test]
fn get_creature_attribute_0x0066d0a0_answers_minus_1_for_a_type_outside_1_to_4() {
    let (mut w, c) = mana_world(true);
    for kind in [0, 5, -1, 100] {
        assert_eq!(
            call(&mut w, c, GET_CREATURE_ATTRIBUTE, &[O(c), I(MANA_STAMINA), I(kind)]),
            [I(-1)],
            "type {kind}"
        );
    }
}

/// Anything `GetCreatureById` (0x005D58C0) finds no creature for answers -1 (the JZ at 0x0066CFC3), a placeable holding
/// property 8 too.
#[test]
fn get_creature_attribute_0x0066d0a0_answers_minus_1_for_anything_not_a_creature() {
    let (mut w, c) = mana_world(true);
    let area = w.place(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    w.properties_mut(p).unwrap().store(MANA_STAMINA, BASE, 30.0);
    for o in [p, item, OBJECT_INVALID] {
        for kind in [TOTAL, BASE, CURRENT] {
            assert_eq!(
                call(
                    &mut w,
                    c,
                    GET_CREATURE_ATTRIBUTE,
                    &[O(o), I(MANA_STAMINA), I(kind.number())]
                ),
                [I(-1)]
            );
        }
    }
}

/// GetCreatureAttribute pushes the helper's value as an int; GetCreatureProperty (0x0066D0E0) pushes the same helper's
/// float: a total of 12.75 is 12 here and 12.75 there.
#[test]
fn get_creature_attribute_0x0066d0a0_is_the_int_of_get_creature_property() {
    let (mut w, c) = mana_world(true);
    w.properties_mut(c).unwrap().store(MANA_STAMINA, BASE, 12.75);
    assert_eq!(
        call(
            &mut w,
            c,
            GET_CREATURE_ATTRIBUTE,
            &[O(c), I(MANA_STAMINA), I(TOTAL.number())]
        ),
        [I(12)]
    );
    assert_eq!(
        call(
            &mut w,
            c,
            GET_CREATURE_PROPERTY,
            &[O(c), I(MANA_STAMINA), I(TOTAL.number())]
        ),
        [F(12.75)]
    );
}

/// On a creature, property 8's base becomes the int (FILD at 0x0066CEEA, the property's SetBase, slot +0x10, at
/// 0x0066CF3A); the modifier held stays and adds to the total. SetCreatureMaxManaOrStamina (0x0066CE90) pops the object
/// (0x0066CE9D), then the int (0x0066CEBC), and pushes nothing.
#[test]
fn set_creature_max_mana_or_stamina_0x0066ce90_sets_the_base_and_keeps_the_modifier() {
    use crate::world::properties::MODIFIER;
    let (mut w, c) = mana_world(true);
    call(
        &mut w,
        c,
        SET_CREATURE_PROPERTY,
        &[O(c), I(MANA_STAMINA), F(6.0), I(MODIFIER.number())],
    );
    assert!(call(&mut w, c, SET_CREATURE_MAX_MANA, &[O(c), I(40)]).is_empty());
    let o = w.properties(c).unwrap();
    assert_eq!(Some(&o.value(MANA_STAMINA, BASE)), Some(&40.0));
    assert_eq!(Some(&o.value(MANA_STAMINA, MODIFIER)), Some(&6.0));
    assert_eq!(call(&mut w, c, GET_CREATURE_MAX_MANA, &[O(c)]), [I(46)]);
}

/// The depletable's SetBase (0x0079C860) sets its current again within the new total: a lower maximum pulls the current
/// down to it, a higher one leaves the current where it was.
#[test]
fn set_creature_max_mana_or_stamina_0x0066ce90_pulls_the_current_down_but_does_not_fill_it() {
    let (mut w, c) = mana_world(true);
    call(&mut w, c, SET_CREATURE_MANA, &[O(c), I(20)]);
    call(&mut w, c, SET_CREATURE_MAX_MANA, &[O(c), I(15)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_MANA, &[O(c)]), [I(15)]);
    call(&mut w, c, SET_CREATURE_MAX_MANA, &[O(c), I(50)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_MAX_MANA, &[O(c)]), [I(50)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_MANA, &[O(c)]), [I(15)]);
}

/// SetCreatureMaxMana and SetCreatureMaxStamina are one handler: either sets property 8's base, a warrior's and a
/// mage's alike, and both getters read it.
#[test]
fn set_creature_max_mana_or_stamina_0x0066ce90_is_one_property_for_both_commands_whatever_the_class() {
    for class in [1.0, 2.0] {
        let (mut w, c) = mana_world(true);
        w.properties_mut(c).unwrap().store(27, BASE, class);
        call(&mut w, c, SET_CREATURE_MAX_STAMINA, &[O(c), I(22)]);
        assert_eq!(
            call(&mut w, c, GET_CREATURE_MAX_MANA, &[O(c)]),
            [I(22)],
            "class {class}"
        );
        call(&mut w, c, SET_CREATURE_MAX_MANA, &[O(c), I(17)]);
        assert_eq!(
            call(&mut w, c, GET_CREATURE_MAX_STAMINA, &[O(c)]),
            [I(17)],
            "class {class}"
        );
    }
}
