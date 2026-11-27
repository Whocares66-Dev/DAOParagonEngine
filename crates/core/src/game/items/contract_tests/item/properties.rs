//! An item's properties and what they do while it is worn: the effects they put on the wearer, the visuals they put on the item,
//! the events an on-hit property raises, the visual effects a script gives an item, and the model its effects are made over.

use super::*;
use crate::game::effects::property_vfx::NO_PROPERTY_VFX;
use crate::game::effects::{DURATION_EQUIPPED, DURATION_PERMANENT, EffectData, STEALTH_ABILITY, TYPE_VISUAL_EFFECT};
use crate::game::items::item_props::{IP_ON_HIT, IP_PASSIVE};
use crate::game::items::model_object::{ItemModelObject, WearerModel, get_model_object};
use crate::scripting::commands::names::{
    ADD_ITEM_PROPERTY, ADD_ITEM_VISUAL_EFFECT, GET_ITEM_PROPERTIES, GET_ITEM_PROPERTY_POWER,
    GET_ITEM_VISUAL_EFFECTS_IDS, REMOVE_ALL_ITEM_VISUAL_EFFECTS, REMOVE_ITEM_PROPERTY, REMOVE_ITEM_VISUAL_EFFECT,
    UNEQUIP_ITEM,
};
use crate::scripting::event_types::item_onhit::KIND as EVENT_ITEM_ONHIT;
use crate::scripting::events::{EventData, Queued};
use crate::tables::itemprps;
use std::collections::BTreeMap;

/// The effect type itemprps' `Effect` gives the passive rows of the cases (modify property).
const MODIFY_PROPERTY: i32 = 1012;
/// The rows of itemprps the cases use, with what `property_rows` gives them: 10, 11 and 13 on hit (13 with no visual), 12 passive with a visual,
/// 14 passive with an effect and no visual; 20 to 23 and 26 passive, 24 on hit, 25 a restriction (IPType 3); 20 has every column.
const ON_HIT: i32 = 10;
const STRONGER_ON_HIT: i32 = 11;
const PASSIVE_VISUAL: i32 = 12;
const ON_HIT_NO_VISUAL: i32 = 13;
const PASSIVE_EFFECT: i32 = 14;
/// The itemprps row that has every column, and the visual rows the ones with a `VFX` have.
const FULL_ROW: i32 = 20;
/// The base item row whose bitm_base `SuppressPropertyVFX` is 1 and that fits the main hand.
const SUPPRESSING: i32 = 8;
/// The visual row the on-hit properties 10 and 11 put on an item.
const ON_HIT_VFX: i32 = 5000;
const STRONGER_VFX: i32 = 5001;
/// What an effect on a wearer or an item is when it is kept at an index before an equip: a stale id.
const STALE: i32 = 100;

/// The itemprps rows of the cases, in the equip bench's tables.
fn property_rows(b: &mut Bench) {
    let d = &mut b.data;
    for (row, ip) in [(10, 2), (11, 2), (13, 2), (12, 1), (14, 1)] {
        d.ints.insert((itemprps::ID, "iptype".into(), row), ip);
    }
    for (row, vfx) in [(10, ON_HIT_VFX), (11, STRONGER_VFX), (12, 5002)] {
        d.ints.insert((itemprps::ID, "vfx".into(), row), vfx);
    }
    d.ints.insert((itemprps::ID, "effect".into(), 14), MODIFY_PROPERTY);
    d.ints.insert((itemprps::ID, "int0".into(), 14), 3);
    for row in [20, 21, 22, 23, 26] {
        d.ints.insert((itemprps::ID, "iptype".into(), row), IP_PASSIVE);
    }
    d.ints.insert((itemprps::ID, "iptype".into(), 24), IP_ON_HIT);
    d.ints.insert((itemprps::ID, "iptype".into(), 25), 3);
    for row in [20, 21, 22, 24, 25, 26] {
        d.ints.insert((itemprps::ID, "effect".into(), row), MODIFY_PROPERTY);
    }
    d.ints.insert((itemprps::ID, "int0".into(), FULL_ROW), 3);
    d.ints.insert((itemprps::ID, "int1".into(), FULL_ROW), 4);
    for (row, vfx) in [(20, 6000), (23, 6001), (24, 6002), (25, 6003)] {
        d.ints.insert((itemprps::ID, "vfx".into(), row), vfx);
    }
    for row in [20, 21, 22] {
        d.floats.insert((itemprps::ID, "float0".into(), row), 1.5);
        d.floats.insert((itemprps::ID, "float1".into(), row), 2.0);
    }
    for (row, name) in [(20, "Float1"), (21, "FLOAT0"), (22, "power"), (26, "float0")] {
        d.strings
            .insert((itemprps::ID, "scalingvector".into(), row), name.into());
    }
    d.ints.insert((BITM_BASE, "equippableslots".into(), SUPPRESSING), 1);
    d.ints.insert((BITM_BASE, "suppresspropertyvfx".into(), SUPPRESSING), 1);
}

/// The bench with `property_rows`.
fn property_bench() -> Bench {
    let mut b = bench();
    property_rows(&mut b);
    b
}

/// An item of `base` made with the properties (ids with powers), each with the stale effect id and no visual, held by no one.
fn with_properties(b: &mut Bench, base: i32, props: &[(i32, i32)]) -> u32 {
    let item = b.item_of(base);
    let d = b.data(item);
    d.props.properties = props.iter().map(|p| p.0).collect();
    d.props.powers = props.iter().map(|p| p.1).collect();
    d.props.property_effects = vec![STALE; props.len()];
    d.property_vfx.effects = vec![-1; props.len()];
    item
}

/// The abilities (the properties) of the holder's effects that have not ended.
fn shown(b: &Bench, holder: u32) -> Vec<i32> {
    b.w.get(holder)
        .unwrap()
        .effects
        .iter()
        .filter(|e| !e.invalid)
        .map(|e| e.ability)
        .collect()
}

/// The ids of the effects on the hero made by the item and kept while it is worn (duration type 4).
fn made_by(b: &Bench, wearer: u32, item: u32) -> Vec<i32> {
    let effects = &b.w.get(wearer).unwrap().effects;
    effects
        .iter()
        .filter(|e| e.creator == item && e.duration_type == DURATION_EQUIPPED && !e.invalid)
        .map(|e| e.id)
        .collect()
}

/// The effect on the wearer whose id the item keeps at an index.
fn kept_effect(b: &mut Bench, wearer: u32, item: u32, at: usize) -> EffectData {
    let id = b.data(item).props.property_effects[at];
    b.w.get(wearer)
        .unwrap()
        .effects
        .iter()
        .find(|e| e.id == id)
        .cloned()
        .unwrap()
}

/// The property shown on an item and its power.
fn current(b: &mut Bench, item: u32) -> (i32, i32) {
    (b.data(item).property_vfx.current, b.data(item).property_vfx.power)
}

/// The creator's passive effects of the robe: (duration, ints, floats) of each modify-property effect on the creature that has not ended.
fn willpower_effects(b: &Bench, c: u32) -> Vec<(i32, Vec<i32>, Vec<f32>)> {
    let effects = &b.w.get(c).unwrap().effects;
    effects
        .iter()
        .filter(|e| e.kind == MODIFY_PROPERTY && !e.invalid)
        .map(|e| (e.duration_type, e.script.ints().to_vec(), e.script.floats().to_vec()))
        .collect()
}

/// The power GetItemPropertyPower answers for an item and a property.
fn power_of(b: &mut Bench, c: u32, item: u32, id: i32) -> Vec<Value> {
    b.call(c, GET_ITEM_PROPERTY_POWER, &[O(item), I(id), I(0)])
}

/// When an item is made from a template, the item script commands shall answer its properties and powers as the template lists them, dropping only
/// a repeated id. [`ScriptCommand::GETITEMPROPERTIES` 0x00674260, `GETITEMPROPERTYPOWER` 0x00665570; `CCItem::ReadFields` 0x007572D0 at 0x007577A8]
#[test]
fn an_items_properties_are_listed_as_its_template_gave_them() {
    let mut b = bench();
    let c = b.stranger();
    let robe = b.create("wise_robe", c, 1);
    assert_eq!(
        power_of(&mut b, c, robe, 1002),
        [I(2)],
        "the first of a repeated id keeps its power"
    );
    let Value::Array(_, ids) = b.call(c, GET_ITEM_PROPERTIES, &[O(robe), I(0)]).remove(0) else {
        panic!("not an array")
    };
    assert_eq!(ids.to_vec(), [I(1002), I(4001), I(1003)]);
    assert_eq!(
        power_of(&mut b, c, robe, 7),
        [I(0)],
        "an id the item and its runes do not hold"
    );
}

/// While an item is worn, the creature shall hold one effect of each of its passive properties, created by the item with duration
/// type 4, and none once it is taken off. [`CCItem::ApplyProperty` 0x00759190 at 0x0075949C, 0x00759314, 0x0075931B,
/// `SetPropertyEffectId` 0x007594C7; `RemoveCreatedEffects` 0x00757B90]
#[test]
fn a_worn_items_passive_property_is_an_effect_on_the_wearer_until_it_is_taken_off() {
    let mut b = bench();
    let c = b.stranger();
    let robe = b.create("wise_robe", c, 1);
    assert!(
        willpower_effects(&b, c).is_empty(),
        "in the backpack: nothing on the wearer"
    );
    assert_eq!(
        b.call(
            c,
            crate::scripting::commands::names::EQUIP_ITEM,
            &[O(c), O(robe), I(CHOOSE), I(ACTIVE)]
        ),
        [I(1)]
    );
    assert_eq!(
        willpower_effects(&b, c),
        [(DURATION_EQUIPPED, vec![3, 0], vec![2.0, 0.0])]
    );
    let kept = b.data(robe).props.property_effects.clone();
    assert_eq!(kept.len(), 3);
    assert!(
        kept[0] > 0 && kept[1] == -1 && kept[2] == -1,
        "the passive row's id kept, the on-hit row's not"
    );
    assert_eq!(b.w.get(c).unwrap().effects[0].id, kept[0]);
    assert_eq!(b.call(c, UNEQUIP_ITEM, &[O(c), O(robe)]), [I(1)]);
    assert!(willpower_effects(&b, c).is_empty());
    assert_eq!(power_of(&mut b, c, robe, 1002), [I(2)]);
}

/// When a script adds or removes a property of a worn item, the item script commands shall immediately put its effect on the wearer
/// or take it off. [`ADDITEMPROPERTY` 0x00665290 calling `ForScript_AddItemProperty` 0x006AC9A0; `CCItem::AddProperty` 0x00756800;
/// `RemoveProperty` 0x007562E0]
#[test]
fn a_property_added_or_removed_on_a_worn_item_takes_effect_at_once() {
    let mut b = bench();
    let c = b.stranger();
    let robe = b.create("wise_robe", c, 1);
    assert!(b.equip(c, robe, CHEST, ACTIVE));
    b.call(c, ADD_ITEM_PROPERTY, &[O(robe), I(1002), I(9)]);
    assert_eq!(
        power_of(&mut b, c, robe, 1002),
        [I(2)],
        "an existing one keeps its power"
    );
    b.call(c, REMOVE_ITEM_PROPERTY, &[O(robe), I(1002)]);
    assert!(willpower_effects(&b, c).is_empty());
    assert_eq!(power_of(&mut b, c, robe, 1002), [I(0)]);
    b.call(c, ADD_ITEM_PROPERTY, &[O(robe), I(1002), I(3)]);
    assert_eq!(
        willpower_effects(&b, c),
        [(DURATION_EQUIPPED, vec![3, 0], vec![3.0, 0.0])]
    );
    b.call(c, ADD_ITEM_PROPERTY, &[O(robe), I(0), I(1)]);
    b.call(c, ADD_ITEM_PROPERTY, &[O(robe), I(1003), I(0)]);
    assert_eq!(
        power_of(&mut b, c, robe, 1003),
        [I(0)],
        "a power or an id not above 0 adds nothing"
    );
}

/// When a script adds a property to an item no one wears, the item script commands shall immediately store it and put its effect on the wearer
/// only when the item is put on, no visual shown meanwhile. [`ADDITEMPROPERTY` 0x00665290 (the wearer's test before 0x006AC9A0);
/// `CCItem::ApplyProperties` 0x00759A40]
#[test]
fn a_property_added_to_an_unworn_item_is_stored_and_applied_when_it_is_worn() {
    let mut b = bench();
    let c = b.stranger();
    let robe = b.create("wise_robe", c, 1);
    b.call(c, REMOVE_ITEM_PROPERTY, &[O(robe), I(1002)]);
    b.call(c, ADD_ITEM_PROPERTY, &[O(robe), I(1002), I(5)]);
    assert_eq!(power_of(&mut b, c, robe, 1002), [I(5)]);
    assert!(willpower_effects(&b, c).is_empty());
    assert!(shown(&b, robe).is_empty());
    assert!(b.equip(c, robe, CHEST, ACTIVE));
    assert_eq!(
        willpower_effects(&b, c),
        [(DURATION_EQUIPPED, vec![3, 0], vec![5.0, 0.0])]
    );
}

/// A case of a property removed from an item the hero holds: the properties (ids with powers) and the visual ids it keeps, the id removed, and
/// what is left of the four lists.
struct Removal {
    case: &'static str,
    props: &'static [(i32, i32)],
    vfx: &'static [i32],
    remove: i32,
    left: &'static [(i32, i32)],
    effects: &'static [i32],
    vfx_left: &'static [i32],
}

/// When a script removes a property from an item, the item shall immediately drop the first entry with the id from the ids, powers and both
/// effect-id lists alike, and none where it has no such id. [`CCItem::RemoveProperty` 0x007562E0 at 0x0075631F, 0x0075633A, 0x00756354,
/// 0x00756373, 0x00756388, 0x00756394]
#[test]
fn a_property_removed_leaves_the_four_lists_in_step() {
    let cases = [
        Removal {
            case: "an id the item lacks",
            props: &[(13, 1), (12, 2)],
            vfx: &[200, 201],
            remove: 14,
            left: &[(13, 1), (12, 2)],
            effects: &[100, 101],
            vfx_left: &[200, 201],
        },
        Removal {
            case: "only the first entry with the id",
            props: &[(13, 1), (12, 2), (13, 3)],
            vfx: &[200, 201, 202],
            remove: 13,
            left: &[(12, 2), (13, 3)],
            effects: &[101, 102],
            vfx_left: &[201, 202],
        },
        Removal {
            case: "the one index from all four lists",
            props: &[(13, 1), (12, 2), (14, 3)],
            vfx: &[200, 201, 202],
            remove: 12,
            left: &[(13, 1), (14, 3)],
            effects: &[100, 102],
            vfx_left: &[200, 202],
        },
    ];
    for Removal {
        case,
        props,
        vfx,
        remove,
        left,
        effects,
        vfx_left,
    } in cases
    {
        let mut b = property_bench();
        let c = b.stranger();
        let item = with_properties(&mut b, LONGSWORD, props);
        let d = b.data(item);
        d.props.property_effects = (100..).take(props.len()).collect();
        d.property_vfx.effects = vfx.to_vec();
        b.call(c, REMOVE_ITEM_PROPERTY, &[O(item), I(remove)]);
        let d = b.data(item);
        let kept: Vec<(i32, i32)> = d
            .props
            .properties
            .iter()
            .copied()
            .zip(d.props.powers.iter().copied())
            .collect();
        assert_eq!(kept, left, "{case}");
        assert_eq!(
            (&d.props.property_effects[..], &d.property_vfx.effects[..]),
            (effects, vfx_left),
            "{case}"
        );
    }
}

/// When an item is taken off, the item shall immediately forget the ids of the effects and visuals its properties made, show no property and keep its
/// properties and powers. [`CCItem::RemoveCreatedEffects` 0x00757B90 at 0x00757C53; `ClearPropertyEffectIds` 0x00753BE0 at 0x00753C1E, 0x00753C40;
/// `RemovePropertyVfx` 0x007579F0]
#[test]
fn taking_an_item_off_forgets_the_ids_of_its_effects_and_visuals_and_keeps_its_properties() {
    let mut b = property_bench();
    let hero = b.w.hero();
    let props = [(PASSIVE_EFFECT, 1), (PASSIVE_VISUAL, 2), (ON_HIT, 3)];
    let item = with_properties(&mut b, LONGSWORD, &props);
    assert!(b.equip(hero, item, MAIN, ACTIVE));
    assert!(b.data(item).props.property_effects[0] > 0);
    assert_eq!(shown(&b, item), [PASSIVE_VISUAL, ON_HIT]);
    assert!(b.unequip(hero, item));
    assert_eq!(b.data(item).props.property_effects, [-1, -1, -1]);
    assert_eq!(b.data(item).property_vfx.effects, [-1, -1, -1]);
    assert!(shown(&b, item).is_empty());
    assert_eq!(current(&mut b, item), (NO_PROPERTY_VFX, 0));
    let d = b.data(item);
    let kept: Vec<_> = d
        .props
        .properties
        .iter()
        .copied()
        .zip(d.props.powers.iter().copied())
        .collect();
    assert_eq!(kept, props);
}

/// A case of the effect a passive row puts on its wearer: the row, its power, and the effect's ints and floats.
struct Passive {
    case: &'static str,
    row: i32,
    ints: [i32; 2],
    floats: [f32; 2],
}

impl Passive {
    const fn new(case: &'static str, row: i32, ints: [i32; 2], floats: [f32; 2]) -> Self {
        Self {
            case,
            row,
            ints,
            floats,
        }
    }
}

/// When an item with a passive property that has an effect is worn, the creature shall immediately hold an effect of the row's type
/// with its ints and floats, one float scaled by the power. [`CCItem::ApplyProperty` 0x00759190 at 0x0075945F, 0x0075946D,
/// 0x00759319, 0x007593B3, 0x007593DA, 0x00759419]
#[test]
fn a_passive_property_is_an_effect_of_the_rows_type_scaled_by_its_power() {
    const POWER: i32 = 2;
    let cases = [
        Passive::new("a scaling vector of Float1", FULL_ROW, [3, 4], [1.5, 4.0]),
        Passive::new("FLOAT0 in any case", 21, [0, 0], [3.0, 2.0]),
        Passive::new("a name that is no float", 22, [0, 0], [1.5, 2.0]),
        Passive::new("a row with only an Effect", 26, [0, 0], [0.0, 0.0]),
    ];
    for Passive {
        case,
        row,
        ints,
        floats,
    } in cases
    {
        let mut b = property_bench();
        let hero = b.w.hero();
        let item = with_properties(&mut b, LONGSWORD, &[(row, POWER)]);
        assert!(b.equip(hero, item, MAIN, ACTIVE));
        assert_eq!(made_by(&b, hero, item).len(), 1, "{case}");
        let e = kept_effect(&mut b, hero, item, 0);
        assert_eq!(
            (e.kind, e.creator, e.duration_type),
            (MODIFY_PROPERTY, item, DURATION_EQUIPPED),
            "{case}"
        );
        assert_eq!(
            (e.script.ints().to_vec(), e.script.floats().to_vec()),
            (ints.to_vec(), floats.to_vec()),
            "{case}"
        );
    }
}

/// When an item with a passive property is worn, the item shall immediately keep the id of the effect it put on the wearer at the
/// property's index, or -1 where the row has no effect. [`CCItem::ApplyProperty` 0x00759190 at 0x007594C7, 0x007592B5]
#[test]
fn a_passive_propertys_effect_id_is_kept_at_its_index_or_minus_one() {
    let mut b = property_bench();
    let hero = b.w.hero();
    let item = with_properties(&mut b, LONGSWORD, &[(FULL_ROW, 2), (23, 1)]);
    assert!(b.equip(hero, item, MAIN, ACTIVE));
    let ids = b.data(item).props.property_effects.clone();
    assert_eq!(made_by(&b, hero, item), [ids[0]]);
    assert_ne!(ids[0], STALE);
    assert_eq!(ids[1], -1);
}

/// When an item with a passive property that has a visual is worn, the item shall immediately hold a visual effect of duration type
/// 4 made by itself, not the wearer. [`CCItem::ApplyProperty` 0x00759190 at 0x007594F0, 0x0075950F, 0x00759539, 0x00759545,
/// 0x0075954F]
#[test]
fn a_passive_propertys_visual_is_on_the_item_made_by_the_item() {
    let mut b = property_bench();
    let hero = b.w.hero();
    let item = with_properties(&mut b, LONGSWORD, &[(FULL_ROW, 2)]);
    assert!(b.equip(hero, item, MAIN, ACTIVE));
    let effects = b.w.get(item).unwrap().effects.clone();
    assert_eq!(effects.len(), 1);
    let e = &effects[0];
    assert_eq!(
        (e.kind, e.duration_type, e.script.ints().to_vec()),
        (TYPE_VISUAL_EFFECT, DURATION_EQUIPPED, vec![6000])
    );
    assert_eq!((e.ability, e.creator), (FULL_ROW, item));
}

/// When an item with a rune that has a passive property is worn, the rune shall immediately hold the visual made by the outer item,
/// its id kept in the rune's own list. [`CCItem::ApplyProperty` 0x00759190 at 0x0075955B, 0x0075956E; `ApplyProperties` 0x00759A40
/// passing the outer item down]
#[test]
fn a_runes_visual_is_on_the_rune_and_its_effects_are_the_outer_items() {
    let mut b = property_bench();
    let hero = b.w.hero();
    let item = with_properties(&mut b, LONGSWORD, &[]);
    let rune = with_properties(&mut b, RUNE_BASE, &[(FULL_ROW, 2), (26, 1)]);
    b.data(rune).props.property_effects = vec![-1, -1];
    b.data(item).runes = vec![rune];
    assert!(b.equip(hero, item, MAIN, ACTIVE));
    assert!(b.w.get(item).unwrap().effects.is_empty());
    let on_rune = b.w.get(rune).unwrap().effects.clone();
    assert_eq!(on_rune.len(), 1);
    assert_eq!((on_rune[0].ability, on_rune[0].creator), (FULL_ROW, item));
    assert_eq!(b.data(rune).property_vfx.effects, [on_rune[0].id, -1]);
    let made = made_by(&b, hero, item).len();
    assert_eq!(made, 2, "the rune's effects are the outer item's");
}

/// A case of an on-hit or restricting row worn: the row, its power, whether it shows a visual on the item and the property shown after.
struct OnlyVisual {
    case: &'static str,
    row: i32,
    power: i32,
    shown: &'static [i32],
    current: (i32, i32),
}

/// When an item with an on-hit property is worn, the creature shall hold no effect of it and the item only its visual, and for a property of
/// another type nothing at all, the stale effect id left. [`CCItem::ApplyProperties` 0x00759A40 into `ApplyProperty` 0x00759190 at 0x00759252,
/// 0x00759255, 0x00759299]
#[test]
fn an_on_hit_property_applies_only_its_visual_and_another_type_nothing() {
    let cases = [
        OnlyVisual {
            case: "an on-hit row with an effect",
            row: 24,
            power: 3,
            shown: &[24],
            current: (24, 3),
        },
        OnlyVisual {
            case: "a restriction",
            row: 25,
            power: 1,
            shown: &[],
            current: (NO_PROPERTY_VFX, 0),
        },
    ];
    for OnlyVisual {
        case,
        row,
        power,
        shown: want,
        current: shown_current,
    } in cases
    {
        let mut b = property_bench();
        let (hero, item) = hand_item(&mut b, LONGSWORD, &[(row, power)]);
        let before = b.w.get(hero).unwrap().effects.len();
        b.with(|f| crate::game::items::item_props::apply_item_properties(&mut f.game, hero, item));
        assert!(made_by(&b, hero, item).is_empty(), "{case}");
        assert_eq!(b.w.get(hero).unwrap().effects.len(), before, "{case}");
        assert_eq!(b.data(item).props.property_effects, [STALE], "{case}");
        assert_eq!(shown(&b, item), want, "{case}");
        assert_eq!(current(&mut b, item), shown_current, "{case}");
    }
}

/// What the item of a case of [`which_on_hit_property_is_shown`] is and who wears it.
#[derive(Clone, Copy)]
enum Setup {
    /// A longsword on the hero, in plain sight.
    Plain,
    /// An item of a base item that suppresses property visuals.
    Suppressing,
    /// A longsword on the hero in stealth: a party member whose party byte the engine sets from it (`ApplyPropertyVfx` 0x00758FD0 at
    /// 0x00759020..0x00759032).
    Stealthy,
}

/// A case of the on-hit visual an item shows: the setup, the properties, the properties shown and the one held as shown.
struct Shows {
    case: &'static str,
    setup: Setup,
    props: &'static [(i32, i32)],
    shown: &'static [i32],
    current: (i32, i32),
}

impl Shows {
    const fn new(
        case: &'static str,
        setup: Setup,
        props: &'static [(i32, i32)],
        shown: &'static [i32],
        current: (i32, i32),
    ) -> Self {
        Self {
            case,
            setup,
            props,
            shown,
            current,
        }
    }
}

/// When an item with on-hit properties is worn, the item shall immediately show the visual of the strongest, an equal power
/// replacing the shown one. [`CCItem::ApplyPropertyVfx` 0x00758FD0 at 0x0075903C, 0x00759079, 0x0075907F, 0x007590DA, 0x00759006,
/// 0x00759020 to 0x00759032]
#[test]
fn which_on_hit_property_is_shown() {
    use Setup::{Plain, Stealthy, Suppressing};
    const NONE: (i32, i32) = (NO_PROPERTY_VFX, 0);
    const STEALTH_ONLY: &[i32] = &[STEALTH_ABILITY];
    let cases = [
        Shows::new("stronger replaces", Plain, &[(10, 3), (11, 4)], &[11], (11, 4)),
        Shows::new("equal power replaces", Plain, &[(10, 3), (11, 3)], &[11], (11, 3)),
        Shows::new("weaker shows none", Plain, &[(10, 3), (11, 2)], &[10], (10, 3)),
        Shows::new("no visual row", Plain, &[(10, 3), (13, 5)], &[10], (10, 3)),
        Shows::new("property already shown", Plain, &[(10, 3), (10, 9)], &[10], (10, 3)),
        Shows::new("suppressing base item", Suppressing, &[(10, 3)], &[], NONE),
        Shows::new("hero in stealth", Stealthy, &[(10, 3)], STEALTH_ONLY, NONE),
    ];
    for Shows {
        case,
        setup,
        props,
        shown: want,
        current: held,
    } in cases
    {
        let mut b = property_bench();
        let hero = b.w.hero();
        let base = if let Suppressing = setup {
            SUPPRESSING
        } else {
            LONGSWORD
        };
        if let Stealthy = setup {
            crate::test_support::creature_data_mut(b.w.get_mut(hero).unwrap())
                .concealment
                .stealth_mode = 1;
            crate::game::creature_update::refresh_party_byte(&mut b.w, hero);
        }
        let item = with_properties(&mut b, base, props);
        assert!(b.equip(hero, item, MAIN, ACTIVE), "{case}");
        assert_eq!(shown(&b, item), want, "{case}");
        assert_eq!(current(&mut b, item), held, "{case}");
    }
}

/// When an item with two on-hit properties is worn, the item shall hold one visual effect of duration type 4 for the stronger, made
/// by itself, the old one taken off. [`CCItem::ApplyPropertyVfx` 0x00758FD0 at 0x00759110 to 0x00759143]
#[test]
fn an_on_hit_visual_is_a_visual_effect_on_the_item_and_the_old_one_is_taken_off() {
    let mut b = property_bench();
    let hero = b.w.hero();
    let before = b.w.get(hero).unwrap().effects.len();
    let item = with_properties(&mut b, LONGSWORD, &[(ON_HIT, 3), (STRONGER_ON_HIT, 4)]);
    assert!(b.equip(hero, item, MAIN, ACTIVE));
    let valid: Vec<EffectData> =
        b.w.get(item)
            .unwrap()
            .effects
            .iter()
            .filter(|e| !e.invalid)
            .cloned()
            .collect();
    assert_eq!(valid.len(), 1, "the old visual is taken off");
    let e = &valid[0];
    assert_eq!(
        (e.kind, e.duration_type, e.script.ints().to_vec()),
        (TYPE_VISUAL_EFFECT, DURATION_EQUIPPED, vec![STRONGER_VFX])
    );
    assert_eq!((e.ability, e.creator), (STRONGER_ON_HIT, item));
    assert_eq!(b.w.get(hero).unwrap().effects.len(), before);
}

/// When an item with a rune that has an on-hit property is worn, the outer item shall show the visual, the id kept at the index of the rune's own
/// list, and hold the property and power as shown. [`CCItem::ApplyPropertyVfx` 0x00758FD0 at 0x0075916C, 0x00759154, 0x0075915A]
#[test]
fn a_runes_on_hit_visual_is_shown_on_the_outer_item_and_kept_in_the_runes_list() {
    let mut b = property_bench();
    let hero = b.w.hero();
    let item = with_properties(&mut b, LONGSWORD, &[]);
    let rune = with_properties(&mut b, RUNE_BASE, &[(PASSIVE_VISUAL, 1), (ON_HIT, 3)]);
    b.data(rune).props.property_effects = vec![-1, -1];
    b.data(item).runes = vec![rune];
    assert!(b.equip(hero, item, MAIN, ACTIVE));
    assert_eq!(shown(&b, item), [ON_HIT]);
    let outer = b.w.get(item).unwrap().effects[0].id;
    assert_eq!(b.data(rune).property_vfx.effects[1], outer);
    assert_eq!(current(&mut b, item), (ON_HIT, 3));
    assert_eq!(
        shown(&b, rune),
        [PASSIVE_VISUAL],
        "the rune's own visual is its passive one"
    );
}

/// When a script removes a property of a worn item, the creature shall immediately lose the effect that property put on it by id, its other effects
/// staying. [`CCItem::RemovePropertyEffects` 0x00757CF0 at 0x00757D6E, 0x00757D77, 0x00757DAE]
#[test]
fn removing_a_property_takes_its_effect_off_the_wearer_by_id() {
    let mut b = property_bench();
    let hero = b.w.hero();
    let item = with_properties(&mut b, LONGSWORD, &[(PASSIVE_EFFECT, 1), (PASSIVE_VISUAL, 1)]);
    assert!(b.equip(hero, item, MAIN, ACTIVE));
    let other = b.item_of(LONGSWORD);
    let foreign = EffectData {
        id: 901,
        kind: MODIFY_PROPERTY,
        creator: other,
        duration_type: DURATION_EQUIPPED,
        ..Default::default()
    };
    b.w.get_mut(hero).unwrap().effects.push(foreign);
    assert_eq!(made_by(&b, hero, item).len(), 1);
    b.call(hero, REMOVE_ITEM_PROPERTY, &[O(item), I(PASSIVE_EFFECT)]);
    assert!(made_by(&b, hero, item).is_empty());
    assert!(
        b.w.get(hero).unwrap().effects.iter().any(|e| e.id == 901),
        "the wearer's other effects stay"
    );
}

/// When a script removes a property of a worn item, the item shall immediately take that property's visual off and stop its picture
/// at once, with no cessation. [`CCItem::RemovePropertyEffects` 0x00757CF0 at 0x00757DFA, 0x00757E04 to 0x00757E0D, 0x00757E3B,
/// 0x00757E6E to 0x00757E80]
#[test]
fn removing_a_property_takes_its_visual_off_the_item_at_once() {
    let mut b = property_bench();
    let hero = b.w.hero();
    let item = with_properties(&mut b, LONGSWORD, &[(ON_HIT, 3), (PASSIVE_VISUAL, 1)]);
    assert!(b.equip(hero, item, MAIN, ACTIVE));
    let on_hit_id = b.data(item).property_vfx.effects[0];
    assert_eq!(shown(&b, item), [ON_HIT, PASSIVE_VISUAL]);
    b.call(hero, REMOVE_ITEM_PROPERTY, &[O(item), I(PASSIVE_VISUAL)]);
    assert_eq!(shown(&b, item), [ON_HIT], "the passive visual goes, protected as it is");
    assert_eq!(
        current(&mut b, item),
        (ON_HIT, 3),
        "another property's removal keeps the shown one"
    );
    b.w.visuals.forget_stops();
    b.call(hero, REMOVE_ITEM_PROPERTY, &[O(item), I(ON_HIT)]);
    assert!(shown(&b, item).is_empty());
    assert_eq!(b.w.visuals.stops(), [(item, on_hit_id, true)], "stopped at once");
    assert_eq!(current(&mut b, item), (NO_PROPERTY_VFX, 0));
}

/// A case of a landed blow's on-hit events: the item's properties and what the events carry as (item to, ints).
struct Blow {
    case: &'static str,
    props: &'static [(i32, i32)],
    ints: &'static [[i32; 2]],
}

/// When an item lands a blow, the item shall queue one ITEM_ONHIT event to itself for each on-hit property, in list order, the
/// property and its power as ints 0 and 1. [`CCItem::BuildOnHitEvents` 0x00757FC0 at 0x00758089, 0x007580CD, 0x007580D0,
/// 0x0075812E, 0x0075813E, 0x007580DA, 0x00758118, 0x00758046 to 0x0075815B; `QueueOnHitEvents` 0x00758180 at 0x00758210]
#[test]
fn a_landed_blow_queues_one_event_to_the_item_for_each_on_hit_property() {
    let cases = [
        Blow {
            case: "passive and unknown rows build none",
            props: &[(12, 1), (10, 3), (99, 4), (13, 2)],
            ints: &[[10, 3], [13, 2]],
        },
        Blow {
            case: "ints are the id and its power only",
            props: &[(12, 9), (11, 7)],
            ints: &[[11, 7]],
        },
        Blow {
            case: "an id listed twice builds two events",
            props: &[(10, 3), (11, 1), (10, 5)],
            ints: &[[10, 3], [11, 1], [10, 5]],
        },
    ];
    for Blow { case, props, ints } in cases {
        let mut b = property_bench();
        let hero = b.w.hero();
        let target = b.stranger();
        let item = b.item_of(LONGSWORD);
        let d = b.data(item);
        d.props.properties = props.iter().map(|p| p.0).collect();
        d.props.powers = props.iter().map(|p| p.1).collect();
        b.w.take_due_for_test();
        b.with(|f| crate::game::items::item_props::item_on_hit(f.game.world, f.game.tables(), hero, target, item));
        let events = b.w.take_due_for_test();
        let got: Vec<(u32, i32, u32, u32, Vec<u32>, Vec<i32>)> = events
            .into_iter()
            .map(|(to, e)| {
                (
                    to,
                    e.kind,
                    e.creator,
                    e.target,
                    e.data.objects().to_vec(),
                    e.data.ints().to_vec(),
                )
            })
            .collect();
        let want: Vec<_> = ints
            .iter()
            .map(|i| (item, EVENT_ITEM_ONHIT, hero, target, vec![hero, item], i.to_vec()))
            .collect();
        assert_eq!(got, want, "{case}");
    }
}

/// When an item lands a blow while other events are due, the item shall queue its events behind them, and wait while the world is held. [`CCItem::
/// QueueOnHitEvents` 0x00758180 at 0x00758210 (`AddEventDeltaTime` with a delay of 0)]
#[test]
fn a_landed_blows_events_wait_behind_the_events_due_and_while_the_world_is_held() {
    let mut b = property_bench();
    let hero = b.w.hero();
    let target = b.stranger();
    let item = with_properties(&mut b, LONGSWORD, &[(ON_HIT, 1), (ON_HIT_NO_VISUAL, 2)]);
    let at = b.w.world_ms();
    b.w.queue_to(
        hero,
        Queued {
            at,
            event: EventData::new(1),
            script: None,
        },
    );
    b.with(|f| crate::game::items::item_props::item_on_hit(f.game.world, f.game.tables(), hero, target, item));
    let order: Vec<(u32, i32)> =
        b.w.take_due_for_test()
            .into_iter()
            .map(|(to, e)| (to, e.data.ints().first().copied().unwrap_or(0)))
            .collect();
    assert_eq!(order, [(hero, 0), (item, ON_HIT), (item, ON_HIT_NO_VISUAL)]);
    b.w.set_held(true);
    b.with(|f| crate::game::items::item_props::item_on_hit(f.game.world, f.game.tables(), hero, target, item));
    assert!(b.w.next_due_to().is_none());
    assert_eq!(b.w.waiting(), 2);
    b.w.set_held(false);
    let (to, q) = b.w.next_due_to().unwrap();
    assert_eq!((to, q.event.kind), (item, EVENT_ITEM_ONHIT));
}

/// When an item lands a blow, the item shall queue each of its events as their caller, whoever the event's creator.
/// [`CCItem::QueueOnHitEvents` 0x00758180 at 0x00758210: `AddEventDeltaTime(0, 0, item, item, 10, ev)`]
#[test]
fn a_landed_blows_events_are_queued_by_the_item() {
    let mut b = property_bench();
    let hero = b.w.hero();
    let target = b.stranger();
    let item = with_properties(&mut b, LONGSWORD, &[(ON_HIT, 1), (ON_HIT_NO_VISUAL, 2)]);
    b.w.take_due_for_test();
    b.with(|f| crate::game::items::item_props::item_on_hit(f.game.world, f.game.tables(), hero, target, item));
    let entries: Vec<(u32, u32, u32)> =
        b.w.write_event_queue()
            .iter()
            .filter_map(|e| e.data.map(|q| (e.caller, e.target, q.event.creator)))
            .collect();
    assert_eq!(entries, [(item, item, hero), (item, item, hero)]);
}

/// When an item lands a blow, the item shall queue the same events for each rune in slot order after its own, a rune's own runes included, passing over
/// a slot that is no item. [`CCItem::QueueOnHitEvents` 0x00758180 at 0x00758288, 0x0075827A, 0x007581D0 to 0x007581E3, 0x0075824B]
#[test]
fn a_landed_blow_queues_the_runes_events_after_the_items_own() {
    let mut b = property_bench();
    let hero = b.w.hero();
    let target = b.stranger();
    let rune = |b: &mut Bench, props: &[(i32, i32)]| with_properties(b, RUNE_BASE, props);
    let item = with_properties(&mut b, LONGSWORD, &[(10, 1)]);
    let first = rune(&mut b, &[(11, 2)]);
    let nested = rune(&mut b, &[(13, 3)]);
    let second = rune(&mut b, &[(10, 4)]);
    b.data(first).runes = vec![nested];
    b.data(item).runes = vec![first, target, second];
    b.w.take_due_for_test();
    b.with(|f| crate::game::items::item_props::item_on_hit(f.game.world, f.game.tables(), hero, target, item));
    let got: Vec<(u32, u32, u32, Vec<i32>)> =
        b.w.take_due_for_test()
            .into_iter()
            .map(|(to, e)| (to, e.creator, e.target, e.data.ints().to_vec()))
            .collect();
    assert_eq!(
        got,
        [
            (item, hero, target, vec![10, 1]),
            (first, hero, target, vec![11, 2]),
            (nested, hero, target, vec![13, 3]),
            (second, hero, target, vec![10, 4]),
        ]
    );
}

/// A case of a visual effect a script gives an item: where the item is, the row asked, and what the item then holds.
enum Placed {
    /// In no place.
    Loose,
    /// In the other weapon set, which is not active.
    Stowed,
    /// Worn in the active set.
    Worn,
}

/// A case of AddItemVisualEffect: the item's place and the row.
struct Added {
    case: &'static str,
    placed: Placed,
    row: i32,
}

impl Added {
    const fn new(case: &'static str, placed: Placed, row: i32) -> Self {
        Self { case, placed, row }
    }
}

/// When a script adds a visual effect to an item, the item script commands shall immediately give it a permanent one of the row,
/// started at once only on an item worn in the active set. [`ADDITEMVFX` 0x0065D4A0 at 0x0065D524, 0x0065D53B, 0x0065D54B,
/// 0x0065D556, 0x0065D589, 0x0065D58E, 0x0065D595, 0x0065D59B; `SEffectsHolder::AddEffect` 0x007A1A20]
#[test]
fn a_visual_effect_added_by_a_script_is_permanent_and_started_only_on_a_worn_item() {
    let cases = [
        Added::new("an item in no place", Placed::Loose, 123_456),
        Added::new("a row below 0 as given", Placed::Loose, -3),
        Added::new("an item in the other weapon set", Placed::Stowed, 77),
        Added::new("an item worn in the active set", Placed::Worn, 78),
    ];
    for Added { case, placed, row } in cases {
        let mut b = bench();
        let c = b.stranger();
        let item = b.create("sword", c, 1);
        match placed {
            Placed::Loose => {}
            Placed::Stowed => assert!(b.equip(c, item, MAIN, 1)),
            Placed::Worn => assert!(b.equip(c, item, MAIN, ACTIVE)),
        }
        b.w.visuals.forget_shown();
        assert!(
            b.call(c, ADD_ITEM_VISUAL_EFFECT, &[O(item), I(row)]).is_empty(),
            "{case}"
        );
        let effects = b.w.get(item).unwrap().effects.clone();
        assert_eq!(effects.len(), 1, "{case}");
        let e = &effects[0];
        assert_eq!(
            (e.kind, e.duration_type, e.creator, e.script.ints().to_vec()),
            (TYPE_VISUAL_EFFECT, DURATION_PERMANENT, item, vec![row]),
            "{case}"
        );
        if matches!(placed, Placed::Worn) {
            assert_eq!((e.script.objects().to_vec(), e.invalid), (vec![item], false), "{case}");
            assert_eq!(b.w.visuals.shown(), [(item, e.id, row)], "{case}");
            assert!(
                b.w.get(c).unwrap().effects.iter().all(|e| e.kind != TYPE_VISUAL_EFFECT),
                "{case}: none on the wearer"
            );
        } else {
            assert!(
                e.script.objects().is_empty() && b.w.visuals.shown().is_empty(),
                "{case}: stored, not started"
            );
        }
    }
}

/// If a script adds a visual effect to an object that is no item, then the item script commands shall make no effect and start no visual.
/// [`ADDITEMVFX` 0x0065D4A0 at 0x0065D572, 0x0065D57F, 0x0065D5AA]
#[test]
fn a_visual_effect_added_to_what_is_no_item_is_made_nowhere() {
    let mut b = bench();
    let c = b.stranger();
    b.w.visuals.forget_shown();
    for o in [c, ABSENT_ID] {
        b.call(c, ADD_ITEM_VISUAL_EFFECT, &[O(o), I(77)]);
    }
    assert!(b.w.get(c).unwrap().effects.is_empty() && b.w.visuals.shown().is_empty());
}

/// When an item with stored visual effects is put on, the item shall immediately start them again, and keep them when it is taken
/// off. [`CCItem:: OnItemEquipped` replaying the record (0x006C16E0 through holder slot 5); `CCItem::OnItemUnequipped` 0x006C19F0
/// at 0x006C1A6B; `REMOVEITEMVFX`, `REMOVEALLITEMVFX`]
#[test]
fn an_items_stored_visual_effects_are_replayed_on_equip_and_removed_by_id() {
    let mut b = bench();
    let c = b.stranger();
    let boots = b.create("boots", c, 1);
    b.call(c, ADD_ITEM_VISUAL_EFFECT, &[O(boots), I(77)]);
    let first = b.w.get(boots).unwrap().effects[0].id;
    assert!(b.w.get(boots).unwrap().effects[0].script.objects().is_empty() && b.w.visuals.shown().is_empty());
    assert!(b.equip(c, boots, BOOTS_SLOT, ACTIVE));
    assert_eq!(b.w.get(boots).unwrap().effects.len(), 1);
    assert_eq!(
        b.w.get(boots).unwrap().effects[0].script.objects(),
        [boots],
        "the item the effect's holder"
    );
    assert_eq!(b.w.visuals.shown(), [(boots, first, 77)]);
    b.w.visuals.forget_shown();
    assert!(b.unequip(c, boots));
    assert_eq!(b.w.get(boots).unwrap().effects.len(), 1, "kept on its record");
    assert_eq!(b.w.get(boots).unwrap().effects[0].id, first);
    assert!(b.equip(c, boots, BOOTS_SLOT, ACTIVE));
    assert_eq!(b.w.visuals.shown(), [(boots, first, 77)], "played again");
    b.call(c, ADD_ITEM_VISUAL_EFFECT, &[O(boots), I(78)]);
    let second = b.w.get(boots).unwrap().effects[1].id;
    b.call(c, REMOVE_ITEM_VISUAL_EFFECT, &[O(boots), I(78)]);
    assert_eq!(b.w.get(boots).unwrap().effects.len(), 2, "not removed by its row");
    b.call(c, REMOVE_ITEM_VISUAL_EFFECT, &[O(boots), I(second)]);
    assert_eq!(b.w.get(boots).unwrap().effects.len(), 1);
    b.call(c, REMOVE_ALL_ITEM_VISUAL_EFFECTS, &[O(boots)]);
    assert!(b.w.get(boots).unwrap().effects.is_empty());
}

/// When a script lists an item's visual effects, the item script commands shall immediately answer the ids its own record holds,
/// worn or stored, never the wearer's. [`ScriptCommand::GETITEMVFXS` 0x00673BE0; `ADDITEMVFX` 0x0065D4A0 writing the item's own
/// record, +0x158]
#[test]
fn an_items_visual_effects_are_listed_by_id_from_its_own_record_worn_or_stored() {
    let mut b = bench();
    let c = b.stranger();
    let boots = b.create("boots", c, 1);
    let listed = |b: &mut Bench| match b.call(c, GET_ITEM_VISUAL_EFFECTS_IDS, &[O(boots)]).remove(0) {
        Value::Array(_, ids) => ids.to_vec(),
        other => panic!("{other:?}"),
    };
    assert!(listed(&mut b).is_empty());
    b.call(c, ADD_ITEM_VISUAL_EFFECT, &[O(boots), I(77)]);
    let stored = b.w.get(boots).unwrap().effects[0].id;
    assert_eq!(listed(&mut b), [I(stored)], "by the id it was given, not the row");
    assert!(b.equip(c, boots, BOOTS_SLOT, ACTIVE));
    assert_eq!(listed(&mut b), [I(stored)]);
    b.call(c, ADD_ITEM_VISUAL_EFFECT, &[O(boots), I(78)]);
    let worn = b.w.get(boots).unwrap().effects[1].id;
    let mut on_wearer = b.w.get(boots).unwrap().effects[0].clone();
    on_wearer.id = stored + 1000;
    b.w.get_mut(c).unwrap().effects.push(on_wearer);
    assert_eq!(
        listed(&mut b),
        [I(stored), I(worn)],
        "the wearer's own record is not the item's"
    );
    assert!(b.unequip(c, boots));
    assert_eq!(listed(&mut b), [I(stored), I(worn)]);
}

/// The item the model cases look for, another, and a third.
const ITEM: u32 = 1;
const OTHER: u32 = 2;
const SECOND: u32 = 3;
/// The ranged ammunition's inventory slot (script.ldf's `INVENTORY_SLOT_RANGEDAMMO`).
const RANGED_AMMO: i32 = 2;

/// The equipped items of a wearer by inventory slot.
fn worn_slots(items: &[(i32, u32)]) -> BTreeMap<i32, u32> {
    items.iter().copied().collect()
}

/// A case of the model an item's effects are made over: the wearer's equipped items (none for no wearer), the wearer's model and the answer.
struct Model {
    case: &'static str,
    wearer: Option<Vec<(i32, u32)>>,
    model: WearerModel,
    answer: ItemModelObject,
}

impl Model {
    fn new(case: &'static str, wearer: Option<Vec<(i32, u32)>>, model: WearerModel, answer: ItemModelObject) -> Self {
        Self {
            case,
            wearer,
            model,
            answer,
        }
    }
}

/// When an item's effects are made over a model, the item shall give the wearer's weapon model for a wielded hand slot, the
/// wearer's own for other slots, and none for no wearer or model. [`CCItem::GetModelObject` 0x00753E70 at 0x00753E79, 0x00753E82,
/// 0x00753ED7 to 0x00753F43, 0x00753EFF, 0x00753F45, 0x00753F58, 0x00753F63, 0x00753F6D, 0x00753F76, 0x00753F8C]
#[test]
fn an_items_effects_are_made_over_its_weapon_model_or_its_wearers() {
    use ItemModelObject::{None as NoModel, Weapon, Wearer as OwnModel};
    use WearerModel::{None as NoWearerModel, Other, Wields};
    let main = vec![(MAIN, ITEM)];
    let off = vec![(MAIN, OTHER), (1, ITEM)];
    let ammo = vec![(MAIN, OTHER), (RANGED_AMMO, ITEM)];
    let ammo_beside_off = vec![(MAIN, OTHER), (1, SECOND), (RANGED_AMMO, ITEM)];
    let chest = vec![(CHEST, ITEM)];
    let cases = [
        Model::new("no wearer, a wielding model", None, Wields, NoModel),
        Model::new("no wearer, another model", None, Other, NoModel),
        Model::new("a wearer with no model", Some(main.clone()), NoWearerModel, NoModel),
        Model::new("worn elsewhere, no model", Some(chest.clone()), NoWearerModel, NoModel),
        Model::new("the main hand", Some(main.clone()), Wields, Weapon(3)),
        Model::new("the off hand", Some(off.clone()), Wields, Weapon(4)),
        Model::new("the ammunition", Some(ammo), Wields, Weapon(4)),
        Model::new("ammo beside an off hand", Some(ammo_beside_off), Wields, Weapon(4)),
        Model::new("worn elsewhere", Some(chest.clone()), Wields, OwnModel),
        Model::new("worn elsewhere, no wielding", Some(chest), Other, OwnModel),
        Model::new("not worn at all", Some(vec![]), Wields, OwnModel),
        Model::new("the main hand, no wielding", Some(main), Other, OwnModel),
        Model::new("the off hand, no wielding", Some(off), Other, OwnModel),
    ];
    for Model {
        case,
        wearer,
        model,
        answer,
    } in cases
    {
        let slots = wearer.map(|w| worn_slots(&w));
        assert_eq!(get_model_object(ITEM, slots.as_ref(), model), answer, "{case}");
    }
    for slot in [MAIN, 1, RANGED_AMMO] {
        let slots = worn_slots(&[(slot, ITEM)]);
        let appearance = crate::animation::character::slot_of_inventory_slot(slot);
        assert_eq!(
            get_model_object(ITEM, Some(&slots), Wields),
            Weapon(appearance),
            "slot {slot}"
        );
    }
}

/// The hero wearing, by hand, an item of `base` with the properties in its main hand: the hero and the item.
fn hand_item(b: &mut Bench, base: i32, props: &[(i32, i32)]) -> (u32, u32) {
    let hero = b.w.hero();
    let item = with_properties(b, base, props);
    b.data(item).owner = hero;
    b.w.get_mut(hero).unwrap().equipped.insert(MAIN, item);
    (hero, item)
}

/// A case of the visual an item shows when it is put on: the item's own properties, the properties shown and the one held as shown.
struct LastOnHit {
    case: &'static str,
    props: &'static [(i32, i32)],
    shown: &'static [i32],
    current: (i32, i32),
}

impl LastOnHit {
    const fn new(case: &'static str, props: &'static [(i32, i32)], shown: &'static [i32], current: (i32, i32)) -> Self {
        Self {
            case,
            props,
            shown,
            current,
        }
    }
}

/// When an item's last on-hit visual is put back, the item shall immediately apply the last on-hit property of its own list with
/// its own power, no other. [`CCItem::ApplyLastOnHitPropertyVfx` 0x00759880 at 0x007598C2, 0x00759935, 0x00759965, 0x00759997]
#[test]
fn an_item_put_on_shows_the_visual_of_its_last_on_hit_property() {
    let none = (NO_PROPERTY_VFX, 0);
    let cases = [
        LastOnHit::new("the last, with its power", &[(10, 3), (11, 2)], &[11], (11, 2)),
        LastOnHit::new("only the last is tried", &[(10, 3), (13, 1)], &[], none),
        LastOnHit::new("passives passed over", &[(10, 3), (12, 1), (99, 1)], &[10], (10, 3)),
        LastOnHit::new("an own on-hit property leaves the runes", &[(10, 3)], &[10], (10, 3)),
    ];
    for LastOnHit {
        case,
        props,
        shown: want,
        current: held,
    } in cases
    {
        let mut b = property_bench();
        let (_, item) = hand_item(&mut b, LONGSWORD, props);
        let rune = with_properties(&mut b, RUNE_BASE, &[(11, 5)]);
        b.data(item).runes = vec![rune];
        assert!(
            b.with(|f| crate::game::effects::property_vfx::apply_last_on_hit_property_vfx(&mut f.game, item, item)),
            "{case}"
        );
        assert_eq!(shown(&b, item), want, "{case}");
        assert_eq!(current(&mut b, item), held, "{case}");
        assert_eq!(b.data(rune).property_vfx.effects, [-1], "{case}: the rune untouched");
    }
}

/// When an item has no on-hit property of its own, the item shall apply the first rune's that shows one, a slot that is no item skipped, and answer
/// false with what it showed left where it has none. [`CCItem::ApplyLastOnHitPropertyVfx` 0x00759880 at 0x007599C3 to 0x00759A11, 0x007599F8, 0x00759A1F]
#[test]
fn an_item_with_no_on_hit_property_shows_its_first_runes_that_has_one() {
    let mut b = property_bench();
    let (_, item) = hand_item(&mut b, LONGSWORD, &[(12, 1)]);
    let inner = with_properties(&mut b, RUNE_BASE, &[(11, 4)]);
    let first = with_properties(&mut b, RUNE_BASE, &[(12, 1)]);
    let second = with_properties(&mut b, RUNE_BASE, &[(10, 9)]);
    b.data(first).runes = vec![inner];
    b.data(item).runes = vec![ABSENT_ID, first, second];
    assert!(b.with(|f| crate::game::effects::property_vfx::apply_last_on_hit_property_vfx(&mut f.game, item, item)));
    assert_eq!(shown(&b, item), [11], "the visual is on the outer item");
    let id = b.w.get(item).unwrap().effects[0].id;
    assert_eq!(
        b.data(inner).property_vfx.effects[0],
        id,
        "kept in the inner rune's list"
    );
    assert_eq!(b.data(second).property_vfx.effects, [-1], "a later rune untouched");
    assert_eq!(current(&mut b, item), (11, 4));
    let (_, bare) = hand_item(&mut b, LONGSWORD, &[(12, 1)]);
    let passive_rune = with_properties(&mut b, RUNE_BASE, &[(12, 1)]);
    b.data(bare).runes = vec![passive_rune];
    assert!(!b.with(|f| crate::game::effects::property_vfx::apply_last_on_hit_property_vfx(&mut f.game, bare, bare)));
    assert!(shown(&b, bare).is_empty());
}

/// When a party member's stealth ends and its hand item's last on-hit property is put back, the item shall show that visual, none
/// while the stealth lasts. Lodged here, the effects' (open item I3). [`CCCreature::ClearHandItemStealth` 0x006BC340;
/// `CCItem::ApplyPropertyVfx` 0x00758FD0 at 0x0075907F]
#[test]
fn stealth_hides_the_on_hit_visual_until_it_ends() {
    let mut b = property_bench();
    let (_, plain) = hand_item(&mut b, SUPPRESSING, &[(10, 3)]);
    assert!(b.with(|f| crate::game::effects::property_vfx::apply_last_on_hit_property_vfx(&mut f.game, plain, plain)));
    assert!(shown(&b, plain).is_empty());
    let (hero, item) = hand_item(&mut b, LONGSWORD, &[(13, 1), (10, 3)]);
    crate::test_support::creature_data_mut(b.w.get_mut(hero).unwrap())
        .concealment
        .stealth_mode = 1;
    crate::game::creature_update::refresh_party_byte(&mut b.w, hero);
    assert!(b.with(|f| crate::game::effects::property_vfx::apply_last_on_hit_property_vfx(&mut f.game, item, item)));
    assert!(shown(&b, item).is_empty(), "the hero is in the party and in stealth");
    crate::test_support::creature_data_mut(b.w.get_mut(hero).unwrap())
        .concealment
        .stealth_mode = 0;
    b.with(|f| crate::game::effects::property_vfx::apply_last_on_hit_property_vfx(&mut f.game, item, item));
    assert_eq!(shown(&b, item), [10]);
}

/// When a ghost's hand item is given the ghost visual, the item shall hold one more visual effect of duration type 4 made by
/// itself. Lodged here, the effects' at their rollout (open item I3). [`ApplyGhostVfxToItem` 0x006A6690 at 0x006A66CD, 0x006A66F1,
/// 0x006A670B to 0x006A6712, 0x006A671E]
#[test]
fn a_ghosts_hand_item_wears_the_ghost_visual_beside_what_it_holds() {
    use crate::game::effects::GHOST_ABILITY;
    /// The visual row of the ghost's hand-item visual (`GHOST_VFX`, effects/hand_items.rs).
    const GHOST_VFX: i32 = 3007;
    let mut b = bench();
    let (hero, item) = hand_item(&mut b, LONGSWORD, &[]);
    b.with(|f| crate::game::effects::hand_items::apply_ghost_vfx_to_item(&mut f.game, item));
    b.w.visuals.forget_shown();
    b.with(|f| crate::game::effects::hand_items::apply_ghost_vfx_to_item(&mut f.game, item));
    let effects = b.w.get(item).unwrap().effects.clone();
    assert_eq!(effects.len(), 2, "beside what the item holds");
    for e in &effects {
        assert_eq!(
            (e.kind, e.duration_type, e.script.ints().first().copied()),
            (TYPE_VISUAL_EFFECT, DURATION_EQUIPPED, Some(GHOST_VFX))
        );
        assert_eq!((e.ability, e.creator), (GHOST_ABILITY, item));
    }
    assert_eq!(b.w.visuals.shown(), [(item, effects[1].id, GHOST_VFX)]);
    assert!(b.w.get(hero).unwrap().effects.is_empty());
}
