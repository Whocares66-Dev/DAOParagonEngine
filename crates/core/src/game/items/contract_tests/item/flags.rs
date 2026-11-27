//! What the item script commands read and write of an item's own attributes: its flags, ability, stack, heraldry and value;
//! what they answer for an object that is no item; where the item location puts an item whose attribute changed; and what
//! happens to an item whose stack is used up.

use super::*;
use crate::scripting::commands::names::{
    ADD_ITEM_PROPERTY, ADD_ITEM_VISUAL_EFFECT, GET_BASE_ITEM_TYPE, GET_ITEM_ABILITY_ID, GET_ITEM_HERALDRY,
    GET_ITEM_MATERIAL_PROGRESSION, GET_ITEM_MATERIAL_TYPE, GET_ITEM_STACK_SIZE, GET_ITEM_STAT, GET_ITEM_SUB_ITEMS,
    GET_ITEM_VISUAL_EFFECTS_IDS, GET_MAX_ITEM_STACK_SIZE, IS_ITEM_DROPPABLE, IS_ITEM_INDESTRUCTIBLE,
    IS_ITEM_IRREMOVABLE, REMOVE_ITEM_PROPERTY, SET_ITEM_ABILITY_ID, SET_ITEM_DAMAGED, SET_ITEM_DROPPABLE,
    SET_ITEM_HERALDRY, SET_ITEM_INDESTRUCTIBLE, SET_ITEM_IRREMOVABLE, SET_ITEM_MATERIAL_TYPE, SET_ITEM_STACK_SIZE,
};

/// The type of the arrays GetItemSubItems (object[]) and GetItemVisualEffectsIDs (int[]) answer (`ScriptArray` 0x00A2E490,
/// 0x00A2E3E0).
const OBJECT_ARRAY: u8 = 0x43;
const INT_ARRAY: u8 = 0x40;
/// The effect type of a visual effect (`CGameEffect(4)`), and one that is not.
const VISUAL_EFFECT: i32 = crate::game::effects::TYPE_VISUAL_EFFECT;
const OTHER_EFFECT: i32 = 2;

/// A case of a flag a command sets: the command, how the item's flag is read, its reader command, the value set and the flag after.
struct Flag {
    case: &'static str,
    set: u16,
    read: u16,
    field: fn(&ItemData) -> bool,
    value: i32,
    want: bool,
}

impl Flag {
    const fn new(
        case: &'static str,
        (set, read): (u16, u16),
        field: fn(&ItemData) -> bool,
        value: i32,
        want: bool,
    ) -> Self {
        Self {
            case,
            set,
            read,
            field,
            value,
            want,
        }
    }
}

/// When a script sets an item's irremovable, indestructible or droppable flag, the item script commands shall immediately hold it
/// as whether the value is not 0, its reader answering 1 or 0. [`SetItemIrremovable` 0x006654B0 at 0x006654F8,
/// `SetItemIndestructible` 0x00665510 at 0x0066555D, `SetObjectProperty` 0x0066BE50 case 0x128 at 0x0066C0DB; `IsItemIrremovable`
/// 0x0066BD70, `IsItemIndestructible` 0x0066BDE0]
#[test]
fn a_flag_set_by_a_script_holds_whether_the_value_is_not_zero() {
    let irremovable = (SET_ITEM_IRREMOVABLE, IS_ITEM_IRREMOVABLE);
    let indestructible = (SET_ITEM_INDESTRUCTIBLE, IS_ITEM_INDESTRUCTIBLE);
    let droppable = (SET_ITEM_DROPPABLE, IS_ITEM_DROPPABLE);
    let cases = [
        Flag::new("irremovable on", irremovable, |i| i.irremovable, 1, true),
        Flag::new("irremovable off", irremovable, |i| i.irremovable, 0, false),
        Flag::new("irremovable by 5", irremovable, |i| i.irremovable, 5, true),
        Flag::new("irremovable by -1", irremovable, |i| i.irremovable, -1, true),
        Flag::new("indestructible on", indestructible, |i| i.indestructible, 1, true),
        Flag::new("indestructible by 7", indestructible, |i| i.indestructible, 7, true),
        Flag::new("indestructible by -1", indestructible, |i| i.indestructible, -1, true),
        Flag::new("indestructible off", indestructible, |i| i.indestructible, 0, false),
        Flag::new("droppable by 5", droppable, |i| i.droppable, 5, true),
        Flag::new("droppable by -1", droppable, |i| i.droppable, -1, true),
        Flag::new("droppable off", droppable, |i| i.droppable, 0, false),
    ];
    for Flag {
        case,
        set,
        read,
        field,
        value,
        want,
    } in cases
    {
        let mut b = bench();
        let c = b.stranger();
        let sword = b.loose("sword");
        let (on, off) = (want, !want);
        b.call(c, set, &[O(sword), I(i32::from(off))]);
        assert_eq!(field(b.data(sword)), off, "{case}");
        assert!(
            b.call(c, set, &[O(sword), I(value)]).is_empty(),
            "{case}: pushes nothing"
        );
        assert_eq!(field(b.data(sword)), on, "{case}");
        assert_eq!(b.call(c, read, &[O(sword)]), [I(i32::from(on))], "{case}");
    }
}

/// A case of what a getter answers: the command, an integer it is also given, and the answer for an object that is no item.
struct Getter {
    case: &'static str,
    command: u16,
    extra: Option<i32>,
    answer: fn() -> Value,
}

impl Getter {
    const fn new(case: &'static str, command: u16, extra: Option<i32>, answer: fn() -> Value) -> Self {
        Self {
            case,
            command,
            extra,
            answer,
        }
    }
}

/// If an item getter is given an object that is no item, then the item script commands shall immediately answer 0, 0.0 or an empty
/// array of the command's type. [`GetItemById` 0x005D5870 null at the jumps of 0x0066BE14, 0x0066BDA4, 0x0066BD34, 0x00669F5C,
/// 0x0066A09C, 0x0066A847, 0x0065E2FC, 0x0065D7A1, 0x006656CC, 0x00670C42, 0x00673C5E]
#[test]
fn a_getter_given_what_is_no_item_answers_nothing() {
    let cases = [
        Getter::new("indestructible", IS_ITEM_INDESTRUCTIBLE, None, || NO_INT),
        Getter::new("irremovable", IS_ITEM_IRREMOVABLE, None, || NO_INT),
        Getter::new("value", GET_ITEM_VALUE, None, || NO_INT),
        Getter::new("material type", GET_ITEM_MATERIAL_TYPE, None, || NO_INT),
        Getter::new("material progression", GET_ITEM_MATERIAL_PROGRESSION, None, || NO_INT),
        Getter::new("stack size", GET_ITEM_STACK_SIZE, None, || NO_INT),
        Getter::new("maximum stack size", GET_MAX_ITEM_STACK_SIZE, None, || NO_INT),
        Getter::new("base item type", GET_BASE_ITEM_TYPE, None, || NO_INT),
        Getter::new("heraldry", GET_ITEM_HERALDRY, None, || NO_INT),
        Getter::new("stat", GET_ITEM_STAT, Some(1), || NO_FLOAT),
        Getter::new("sub items", GET_ITEM_SUB_ITEMS, None, || {
            Value::array(OBJECT_ARRAY, vec![])
        }),
        Getter::new("visual effects", GET_ITEM_VISUAL_EFFECTS_IDS, None, || {
            Value::array(INT_ARRAY, vec![])
        }),
    ];
    let mut b = bench();
    let c = b.stranger();
    let area = b.area;
    for Getter {
        case,
        command,
        extra,
        answer,
    } in cases
    {
        for o in [c, area, OBJECT_INVALID, ABSENT_ID] {
            let mut args = vec![O(o)];
            args.extend(extra.map(I));
            assert_eq!(b.call(c, command, &args), [answer()], "{case} of {o:#x}");
        }
    }
}

/// A case of what a getter answers for an item the test has made: the command, the item (the sword or the arrows), and the answer.
struct Reads {
    case: &'static str,
    command: u16,
    of_arrows: bool,
    answer: fn(u32) -> Value,
}

impl Reads {
    const fn new(case: &'static str, command: u16, of_arrows: bool, answer: fn(u32) -> Value) -> Self {
        Self {
            case,
            command,
            of_arrows,
            answer,
        }
    }
}

/// When an item getter is run over a value on the stack, the item script commands shall immediately pop the one object and push the
/// one answer, the value under it left as it was and the item unchanged. [`GetItemValue` 0x0066BD00 at 0x0066BD0F, 0x0066BD4A;
/// `IsItemIrremovable` 0x0066BD70 at 0x0066BD7F, 0x0066BDBB; `GetItemStackSizes` 0x0066A810 at 0x0066A81F, 0x0066A884;
/// `GetBaseItemType` 0x0065E2C0; `GetItemHeraldry` 0x0065D770; `GetItemSubItems` 0x00670BE0; `GetItemVfxs` 0x00673BE0]
#[test]
fn a_getter_pops_the_object_and_pushes_the_answer_over_what_lies_under_it() {
    const UNDER: i32 = 77;
    const VALUE: i32 = 25;
    const HERALDRY: i32 = 4;
    const ARROWS_HELD: i32 = 40;
    const EFFECT_ID: i32 = 5;
    let cases = [
        Reads::new("irremovable", IS_ITEM_IRREMOVABLE, false, |_| I(1)),
        Reads::new("value", GET_ITEM_VALUE, false, |_| I(VALUE)),
        Reads::new("base item type", GET_BASE_ITEM_TYPE, false, |_| I(LONGSWORD)),
        Reads::new("heraldry", GET_ITEM_HERALDRY, false, |_| I(HERALDRY)),
        Reads::new("stack size", GET_ITEM_STACK_SIZE, true, |_| I(ARROWS_HELD)),
        Reads::new("maximum stack size", GET_MAX_ITEM_STACK_SIZE, true, |_| I(STACK_SIZE)),
        Reads::new("sub items", GET_ITEM_SUB_ITEMS, false, |arrows| {
            Value::array(OBJECT_ARRAY, vec![O(arrows)])
        }),
        Reads::new("visual effects", GET_ITEM_VISUAL_EFFECTS_IDS, false, |_| {
            Value::array(INT_ARRAY, vec![I(EFFECT_ID)])
        }),
    ];
    let mut b = bench();
    let c = b.stranger();
    let sword = b.loose("sword");
    let arrows = create(&mut b, "arrows", c, ARROWS_HELD, "");
    let [O(arrows)] = arrows[..] else { panic!("{arrows:?}") };
    let d = b.data(sword);
    (d.value, d.irremovable, d.heraldry, d.runes) = (VALUE, true, HERALDRY, vec![arrows]);
    b.w.get_mut(sword)
        .unwrap()
        .effects
        .push(crate::game::effects::EffectData {
            id: EFFECT_ID,
            kind: VISUAL_EFFECT,
            ..Default::default()
        });
    let before = (b.data(sword).clone(), b.data(arrows).clone());
    for Reads {
        case,
        command,
        of_arrows,
        answer,
    } in cases
    {
        let item = if of_arrows { arrows } else { sword };
        let left = b.call_over(Some(I(UNDER)), c, command, &[O(item)]);
        assert_eq!(left, [I(UNDER), answer(arrows)], "{case}");
    }
    assert_eq!((b.data(sword).clone(), b.data(arrows).clone()), before);
}

/// A case of what a setter does to what is no item: the command, the ints after the object, and the ints it leaves on the stack
/// (the ones it did not pop).
struct Setter {
    case: &'static str,
    command: u16,
    ints: &'static [i32],
    left: &'static [i32],
}

impl Setter {
    const fn new(case: &'static str, command: u16, ints: &'static [i32], left: &'static [i32]) -> Self {
        Self {
            case,
            command,
            ints,
            left,
        }
    }
}

/// If an item setter is given an object that is no item, then the item script commands shall immediately change no item, raise no
/// event and push nothing, a cell it does not pop staying on the stack. [`SetItemIrremovable` 0x006654B0 at 0x006654F6,
/// 0x00665508; `SetItemIndestructible` 0x00665510 at 0x00665556; `SetItemAbilityId` 0x0065E330 at 0x0065E386, 0x0065E394;
/// `SetItemMaterialType` 0x00669F90 at 0x00669FEB; `SetItemHeraldry` 0x0065D7D0 at 0x0065D81A]
#[test]
fn a_setter_given_what_is_no_item_changes_nothing() {
    let cases = [
        Setter::new("irremovable", SET_ITEM_IRREMOVABLE, &[1], &[]),
        Setter::new("indestructible", SET_ITEM_INDESTRUCTIBLE, &[1], &[]),
        Setter::new("ability id, which leaves nPower", SET_ITEM_ABILITY_ID, &[3, 8], &[8]),
        Setter::new("material type", SET_ITEM_MATERIAL_TYPE, &[82], &[]),
        Setter::new("heraldry", SET_ITEM_HERALDRY, &[4], &[]),
    ];
    let mut b = bench();
    let c = b.stranger();
    let sword = b.loose("sword");
    let before = b.data(sword).clone();
    let queued = b.w.pending_events().len();
    for Setter {
        case,
        command,
        ints,
        left,
    } in cases
    {
        for target in [c, OBJECT_INVALID] {
            let mut args = vec![O(target)];
            args.extend(ints.iter().copied().map(I));
            let want: Vec<Value> = left.iter().copied().map(I).collect();
            assert_eq!(b.call(c, command, &args), want, "{case}");
        }
    }
    assert!(b.w.get(c).unwrap().item.is_none());
    assert_eq!((b.data(sword).clone(), b.w.pending_events().len()), (before, queued));
}

/// When a script sets an item's ability, the item script commands shall immediately hold the value as it is given, 0 and a
/// negative one included, and leave nPower on the stack. [`ForScript_SetItemAbilityId` 0x00752D80 at 0x00752D97;
/// `SetItemAbilityId` 0x0065E330 at 0x0065E34D, 0x0065E36C, 0x0065E388]
#[test]
fn an_ability_set_by_a_script_is_held_as_given() {
    const POWER: i32 = 8;
    let mut b = bench();
    let c = b.stranger();
    let sword = b.loose("sword");
    for value in [300, 0, -5] {
        assert_eq!(
            b.call(c, SET_ITEM_ABILITY_ID, &[O(sword), I(value), I(POWER)]),
            [I(POWER)]
        );
        assert_eq!(b.call(c, GET_ITEM_ABILITY_ID, &[O(sword)]), [I(value)]);
    }
}

/// A case of a command that takes two arguments and is run with one or none: the command and the argument it has.
struct Short {
    case: &'static str,
    command: u16,
    given: Option<fn(u32) -> Value>,
}

impl Short {
    const fn new(case: &'static str, command: u16, given: Option<fn(u32) -> Value>) -> Self {
        Self { case, command, given }
    }
}

/// If an item command that takes an object and an int is run with the int missing, then the item script commands shall fail the
/// command and touch no item, make no effect and write no heraldry. [`SetItemHeraldry` 0x0065D7D0 at 0x0065D7E5, 0x0065D803;
/// `GetItemStat` 0x00665670 at 0x006656B3, 0x0066568E; `AddItemVfx` 0x0065D4A0 at 0x0065D504]
#[test]
fn an_item_command_short_of_its_int_fails_and_touches_nothing() {
    let cases = [
        Short::new("heraldry with nothing", SET_ITEM_HERALDRY, None),
        Short::new("heraldry with the item", SET_ITEM_HERALDRY, Some(O)),
        Short::new("stat with the item", GET_ITEM_STAT, Some(O)),
        Short::new("visual effect with the item", ADD_ITEM_VISUAL_EFFECT, Some(O)),
    ];
    for Short { case, command, given } in cases {
        let mut b = bench();
        let c = b.stranger();
        let boots = b.create("boots", c, 1);
        let before = b.data(boots).clone();
        let cells = given.into_iter().map(|g| g(boots)).collect();
        let (ran, stack) = b.run_command(cells, c, command, 2);
        assert!(ran.is_err(), "{case}");
        assert!(!stack.iter().any(|v| matches!(v, F(_))), "{case}: no float pushed");
        assert_eq!(b.data(boots).clone(), before, "{case}");
        assert!(b.w.get(boots).unwrap().effects.is_empty(), "{case}");
        assert!(b.w.visuals.shown().is_empty(), "{case}");
        assert_eq!(
            crate::test_support::creature_data(b.w.get(c).unwrap())
                .slot_looks
                .heraldry,
            [None; crate::animation::character::APPEARANCE_SLOTS]
        );
    }
}

/// The three sword-like items a case of the re-adds holds in a chest, in this order: a, b, c.
type Chest = [u32; 3];

/// A chest holding three longswords, each with the chest as its owner.
fn chest_of_swords(b: &mut Bench) -> (u32, Chest) {
    let chest = placeable(b, "chest");
    let items = [(); 3].map(|()| {
        let item = b.loose("sword");
        b.data(item).owner = chest;
        b.w.get_mut(chest).unwrap().inventory.push(item);
        item
    });
    (chest, items)
}

/// What a script changes on an item of the chest, and how the three are staged for it.
#[derive(Clone, Copy)]
enum Change {
    /// a and c made of material 1, b of leather; b is given the material.
    Material(i32),
    /// c indestructible; a is made so.
    Indestructible,
    /// c holds the ability; a is given it.
    Ability,
    /// b holds a property no other has; it is removed.
    PropertyRemoved,
    /// a is given a property.
    PropertyAdded,
    /// a is set damaged.
    Damaged,
    /// b damaged, then the interface's repair message reaches it.
    Repair,
}

/// The material a, c and the changed b alike share in the cases, one no entry has, the ability and the property the cases use.
const ALIKE: i32 = 1;
const NOWHERE: i32 = 3;
const ABILITY: i32 = 7;
const PROPERTY: i32 = 1003;
const POWER: i32 = 2;

impl Change {
    fn stage(self, t: &mut Bench, [a, b, c]: Chest) {
        match self {
            Change::Material(_) => {
                t.data(a).material = ALIKE;
                t.data(b).material = LEATHER;
                t.data(c).material = ALIKE;
            }
            Change::Indestructible => t.data(c).indestructible = true,
            Change::Ability => t.data(c).ability = ABILITY,
            Change::PropertyRemoved => {
                let p = &mut t.data(b).props;
                (p.properties, p.powers, p.property_effects) = (vec![PROPERTY], vec![POWER], vec![-1]);
            }
            Change::Repair => t.data(b).damaged = true,
            Change::PropertyAdded | Change::Damaged => {}
        }
    }

    fn apply(self, t: &mut Bench, chest: u32, [a, b, _]: Chest) {
        match self {
            Change::Material(to) => _ = t.call(chest, SET_ITEM_MATERIAL_TYPE, &[O(b), I(to)]),
            Change::Indestructible => _ = t.call(chest, SET_ITEM_INDESTRUCTIBLE, &[O(a), I(1)]),
            Change::Ability => _ = t.call(chest, SET_ITEM_ABILITY_ID, &[O(a), I(ABILITY), I(0)]),
            Change::PropertyRemoved => _ = t.call(chest, REMOVE_ITEM_PROPERTY, &[O(b), I(PROPERTY)]),
            Change::PropertyAdded => _ = t.call(chest, ADD_ITEM_PROPERTY, &[O(a), I(PROPERTY), I(POWER)]),
            Change::Damaged => _ = t.call(chest, SET_ITEM_DAMAGED, &[O(a), I(1)]),
            Change::Repair => _ = t.with(|f| crate::game::items::repair_item_gui(f.game.world, b)),
        }
    }
}

/// A case of an attribute changed on an item in a chest: the change and the places the items are in after (indexes into a, b, c).
struct Readd {
    case: &'static str,
    change: Change,
    order: [usize; 3],
}

impl Readd {
    const fn new(case: &'static str, change: Change, order: [usize; 3]) -> Self {
        Self { case, change, order }
    }
}

/// When a script changes an attribute an entry is compared by, the item location shall immediately take the item out and add it
/// again before the first entry now alike to it, or at the end, with no event. [`CCItem::SetMaterialType` 0x00756540 at 0x007566D8,
/// `RemoveProperty` 0x007562E0 at 0x007563AE, `AddProperty` 0x00756800 at 0x00756918, `SetItemIndestructible` 0x00752C30 at
/// 0x00752C5E, `SetItemAbilityId` 0x00752D80 at 0x00752DAE, `SetDamaged` 0x00753250; `ListItemLocation::ReAddItem` 0x007CA770,
/// `CanMergeWith` 0x00755A70, `FindLocationFor` 0x007CA5E0]
#[test]
fn an_attribute_changed_on_a_listed_item_takes_it_out_and_adds_it_again() {
    use Change::{Damaged, Indestructible, Material, PropertyAdded, PropertyRemoved, Repair};
    let cases = [
        Readd::new("a material another entry has", Material(ALIKE), [1, 0, 2]),
        Readd::new("a material no entry has", Material(NOWHERE), [0, 2, 1]),
        Readd::new("an indestructible flag another has", Indestructible, [1, 0, 2]),
        Readd::new("an ability another entry has", Change::Ability, [1, 0, 2]),
        Readd::new("a property removed, now alike", PropertyRemoved, [1, 0, 2]),
        Readd::new("a property added, now alike to none", PropertyAdded, [1, 2, 0]),
        Readd::new("damaged set, now alike to none", Damaged, [1, 2, 0]),
        Readd::new("a repair message, no holder told", Repair, [0, 1, 2]),
    ];
    for Readd { case, change, order } in cases {
        let mut b = bench();
        let (chest, items) = chest_of_swords(&mut b);
        change.stage(&mut b, items);
        let queued = b.w.pending_events().len();
        change.apply(&mut b, chest, items);
        let want: Vec<u32> = order.iter().map(|&n| items[n]).collect();
        assert_eq!(b.w.get(chest).unwrap().inventory, want, "{case}");
        assert!(
            items.iter().all(|&i| b.data(i).owner == chest),
            "{case}: the same holder"
        );
        assert_eq!(b.w.pending_events().len(), queued, "{case}: no event");
    }
}

/// A case of a change made to an item that is worn or held by no one: the command and its ints.
struct InPlace {
    case: &'static str,
    command: u16,
    ints: &'static [i32],
}

impl InPlace {
    const fn new(case: &'static str, command: u16, ints: &'static [i32]) -> Self {
        Self { case, command, ints }
    }
}

/// When a script sets the irremovable flag, indestructible flag or ability of an item worn or held by no one, the item script
/// commands shall immediately change that item alone. [`ForScript_SetItemIrremovable` 0x00752BF0 at 0x00752C10, 0x00752C1E;
/// `SetItemIndestructible` 0x00752C30 at 0x00752C50; `SetItemAbilityId` 0x00752D80 at 0x00752DA0, 0x00752DB7; slot 0x28 of an
/// equipment slot, a bare `ret` 0x00455850]
#[test]
fn an_attribute_set_on_a_worn_or_unheld_item_changes_the_item_alone() {
    let cases = [
        InPlace::new("irremovable", SET_ITEM_IRREMOVABLE, &[1]),
        InPlace::new("indestructible", SET_ITEM_INDESTRUCTIBLE, &[1]),
        InPlace::new("ability", SET_ITEM_ABILITY_ID, &[4, 0]),
    ];
    for InPlace { case, command, ints } in cases {
        let mut b = bench();
        let c = b.stranger();
        let loose = b.loose("sword");
        let worn = b.create("sword", c, 1);
        assert!(b.equip(c, worn, MAIN, ACTIVE));
        let effects = b.w.get(c).unwrap().effects.len();
        let queued = b.w.pending_events().len();
        for item in [loose, worn] {
            let before = b.data(item).clone();
            let mut args = vec![O(item)];
            args.extend(ints.iter().copied().map(I));
            b.call(c, command, &args);
            assert_ne!(b.data(item).clone(), before, "{case}: changed");
        }
        assert_eq!(b.data(loose).owner, OBJECT_INVALID, "{case}");
        assert_eq!(b.slot(c, MAIN), Some(worn), "{case}");
        assert!(!b.in_pack(c, worn), "{case}");
        assert_eq!(
            (b.w.get(c).unwrap().effects.len(), b.w.pending_events().len()),
            (effects, queued),
            "{case}"
        );
    }
}

/// When a script sets a worn item damaged, the item script commands shall leave the item undamaged. [`SetObjectProperty`
/// 0x0066BE50 case 0x285 into `CCItem::SetDamaged` 0x00753250 at 0x0075325A]
#[test]
fn a_worn_item_set_damaged_by_a_script_is_left_as_it_is() {
    let mut b = bench();
    let c = b.stranger();
    let sword = b.create("sword", c, 1);
    assert!(b.equip(c, sword, MAIN, ACTIVE));
    b.call(c, SET_ITEM_DAMAGED, &[O(sword), I(1)]);
    assert!(!b.data(sword).damaged);
}

/// A case of a repair message: whether the item was damaged.
struct Repair {
    case: &'static str,
    damaged: bool,
}

/// When the interface's repair message reaches an item, the item shall immediately be undamaged, whether it was or not, and answer
/// handled with the click row 0x4D and no full-pack flash. [`CCItem::HandleMessage_RepairItemMessage` 0x00752CD0 at 0x00752D3F,
/// 0x00752D1A, 0x00752D43]
#[test]
fn a_repair_message_mends_the_item_and_clicks() {
    let cases = [
        Repair {
            case: "a damaged item",
            damaged: true,
        },
        Repair {
            case: "an undamaged one",
            damaged: false,
        },
    ];
    for Repair { case, damaged } in cases {
        let mut b = bench();
        let sword = b.loose("sword");
        b.data(sword).damaged = damaged;
        let moved = b.with(|f| crate::game::items::repair_item_gui(f.game.world, sword));
        assert!(!b.data(sword).damaged, "{case}");
        assert_eq!(
            (moved.done, moved.sound_row, moved.flash_full),
            (true, Some(crate::game::items::REPAIR_SOUND_ROW), false),
            "{case}"
        );
    }
}

/// A case of SetItemStackSize: the template, whether the item is made ammunition, the stack it has, the size asked and the stack
/// it ends with.
struct Size {
    case: &'static str,
    resref: &'static str,
    made: bool,
    stack: i32,
    asked: i32,
    ends_with: i32,
}

impl Size {
    const fn new(
        case: &'static str,
        resref: &'static str,
        made: bool,
        (stack, asked): (i32, i32),
        ends_with: i32,
    ) -> Self {
        Self {
            case,
            resref,
            made,
            stack,
            asked,
            ends_with,
        }
    }
}

/// When a script sets an item's stack size, the item script commands shall immediately hold it clamped from 1 to the base item's
/// StackSize, an item that does not stack keeping its own. [`SetItemStackSize` 0x0066A8A0 at 0x0066A8F2, 0x0066A8FD, 0x0066A90C,
/// 0x0066A92F, 0x0066A938, 0x0066A94B, 0x0066A95F; `IsStackable` 0x00753C60]
#[test]
fn a_stack_size_set_by_a_script_is_held_within_the_stack_size() {
    let cases = [
        Size::new("a size in range", "arrows", false, (STACK_SIZE, 40), 40),
        Size::new("the size 1", "arrows", false, (40, 1), 1),
        Size::new("a size over the stack size", "arrows", false, (1, 500), STACK_SIZE),
        Size::new("exactly the stack size", "arrows", false, (1, STACK_SIZE), STACK_SIZE),
        Size::new("the same size, 0", "arrows", false, (0, 0), 0),
        Size::new("clamps to the size held", "arrows", false, (0, -3), 0),
        Size::new("an item that does not stack", "sword", false, (1, 5), 1),
        Size::new("an item that does not stack, asked 0", "sword", false, (1, 0), 1),
        Size::new("made ammunition, asked 0", "arrows", true, (1, 0), 1),
    ];
    for Size {
        case,
        resref,
        made,
        stack,
        asked,
        ends_with,
    } in cases
    {
        let mut b = bench();
        let c = b.stranger();
        let item = b.loose(resref);
        (b.data(item).made, b.data(item).stack) = (made, stack);
        b.call(c, SET_ITEM_STACK_SIZE, &[O(item), I(asked)]);
        assert_eq!(b.data(item).stack, ends_with, "{case}");
        assert!(!b.w.get(item).unwrap().destroy_pending, "{case}: not destroyed");
    }
}

/// When a script sets the stack size of an item that stacks to 0 or less, the item script commands shall immediately take it out of
/// its holder and queue its destruction. [`SetItemStackSize` 0x0066A8A0 at 0x0066A95A, 0x0066A969, 0x0066A96D into
/// `CCItem::ForScript_DestroyObject` 0x00752C90 at 0x00752CA7, 0x00752CBB]
#[test]
fn a_stack_size_of_zero_or_less_takes_the_item_out_and_queues_its_destruction() {
    for asked in [0, -4] {
        let mut b = bench();
        let c = b.stranger();
        let loose = b.loose("arrows");
        let held = b.loose("arrows");
        b.data(held).owner = c;
        b.w.get_mut(c).unwrap().inventory.push(held);
        for item in [loose, held] {
            b.call(c, SET_ITEM_STACK_SIZE, &[O(item), I(asked)]);
            let o = b.w.get(item).expect("still there until its event");
            assert!(o.destroy_pending, "asked {asked}");
            assert_eq!(o.item.as_ref().unwrap().owner, OBJECT_INVALID, "asked {asked}");
        }
        assert!(!b.w.get(c).unwrap().inventory.contains(&held));
        b.w.destroy_due();
        assert!(b.w.get(loose).is_none() && b.w.get(held).is_none(), "asked {asked}");
    }
}

/// If an item that cannot be destroyed has its stack set to 0, then the item script commands shall immediately take it out of its
/// holder and still keep the item when its destroy event is delivered. [`SetItemStackSize` 0x0066A8A0 into `ForScript_DestroyObject`
/// 0x00752C90 at 0x00752CA7; `CCObject::EventHandler` 0x00698A50 testing +0x2BC]
#[test]
fn an_item_that_cannot_be_destroyed_leaves_its_holder_and_is_kept() {
    let mut b = bench();
    let c = b.stranger();
    let held = b.loose("arrows");
    b.data(held).owner = c;
    b.w.get_mut(c).unwrap().inventory.push(held);
    b.w.get_mut(held).unwrap().removal.destroyable = false;
    b.call(c, SET_ITEM_STACK_SIZE, &[O(held), I(0)]);
    assert!(!b.w.get(c).unwrap().inventory.contains(&held));
    b.w.destroy_due();
    assert!(b.w.get(held).is_some());
}

/// A case of using one of an item's stack: the stack it has and what is left.
struct Used {
    case: &'static str,
    stack: i32,
    left: Option<i32>,
}

impl Used {
    const fn new(case: &'static str, stack: i32, left: Option<i32>) -> Self {
        Self { case, stack, left }
    }
}

/// When one of an item's stack is used, the item shall immediately hold a stack one lower while it has 2 or more, and else leave its
/// holder at once with its destroy queued, the stack never below 0. [`CCItem::EventHandler` 0x00753B10 event 0x10 at 0x00753B40,
/// 0x00753B43, 0x00753B68; `ForScript_DestroyObject` 0x00752C90 at 0x00752CA7, 0x00752CBB]
#[test]
fn using_one_of_a_stack_lowers_it_and_the_last_one_leaves_its_holder() {
    let cases = [
        Used::new("a stack of 3", 3, Some(2)),
        Used::new("a stack of 2", 2, Some(1)),
        Used::new("the last one", 1, None),
        Used::new("a stack of 0", 0, None),
    ];
    for Used { case, stack, left } in cases {
        let mut b = bench();
        let c = b.stranger();
        let item = b.loose("sword");
        b.data(item).stack = stack;
        b.with(|f| crate::game::items::inventory::put_in(&mut f.game, c, item));
        let before = b.data(item).clone();
        b.with(|f| crate::game::items::inventory::consume_one(&mut f.game, item));
        match left {
            Some(n) => {
                assert_eq!(b.data(item).clone(), ItemData { stack: n, ..before }, "{case}");
                assert!(b.w.get(c).unwrap().inventory.contains(&item), "{case}");
            }
            None => {
                assert!(
                    !b.w.get(c).unwrap().inventory.contains(&item),
                    "{case}: out of its holder"
                );
                let o = b.w.get(item).expect("not destroyed before its event");
                assert!(o.destroy_pending, "{case}");
                assert_eq!(
                    (o.item.as_ref().unwrap().owner, o.item.as_ref().unwrap().stack),
                    (OBJECT_INVALID, stack.max(0)),
                    "{case}"
                );
                assert_eq!(
                    crate::world::destroy::due_at(&b.w, item),
                    Some(b.w.world_ms()),
                    "{case}"
                );
                b.w.destroy_due();
                assert!(b.w.get(item).is_none(), "{case}");
            }
        }
    }
}

/// When the destroy event reaches an item, the item shall be destroyed with no INVENTORY_REMOVED when no one holds it, and stay with its
/// holder, nothing raised, when it cannot be destroyed. [`CCItem::EventHandler` 0x00753B10 event 0xB at 0x00753B7C, 0x00753B92;
/// `CCObject::EventHandler` 0x00698A50]
#[test]
fn a_destroy_event_destroys_an_unheld_item_and_leaves_one_that_cannot_be_destroyed() {
    let mut b = bench();
    let hero = b.w.hero();
    let unheld = b.loose("sword");
    let kept = b.loose("sword");
    b.with(|f| crate::game::items::inventory::put_in(&mut f.game, hero, kept));
    b.w.get_mut(kept).unwrap().removal.destroyable = false;
    b.w.take_due_events_for_test();
    for item in [unheld, kept] {
        crate::world::destroy::queue(&mut b.w, item, 0);
    }
    b.w.destroy_due();
    let holder = b.w.pack_of(hero);
    assert!(b.w.get(unheld).is_none(), "the unheld item is destroyed");
    assert!(b.w.get(holder).unwrap().inventory.contains(&kept), "still held");
    assert_eq!(b.data(kept).owner, holder);
    let removed =
        b.w.take_due_for_test()
            .into_iter()
            .filter(|(_, e)| e.kind == crate::game::items::EVENT_INVENTORY_REMOVED)
            .count();
    assert_eq!(removed, 0);
}

/// A case of heraldry written to a creature's appearance: the base item's EquippableSlots mask and the appearance slot written, if any.
struct Mask {
    case: &'static str,
    mask: u32,
    slot: Option<usize>,
}

impl Mask {
    const fn new(case: &'static str, mask: u32, slot: Option<usize>) -> Self {
        Self { case, mask, slot }
    }
}

/// When a script sets the heraldry of an item a creature holds, the item script commands shall immediately write it to the
/// creature's appearance slot of the lowest slot in the item's mask. [`SetItemHeraldry` 0x0065D7D0 at 0x0065D81C, 0x0065D826,
/// 0x0065D834, 0x0065D84E, 0x0065D854, 0x0065D85A; `CAppearance::SlotOfInventorySlot` 0x007480D0]
#[test]
fn heraldry_set_by_a_script_is_written_to_the_holders_appearance_slot_of_the_items_mask() {
    const HERALDRY_BASE: i32 = 300;
    const HERALDRY: i32 = 6;
    let cases = [
        Mask::new("the chest's slot", 1 << CHEST, Some(0)),
        Mask::new("the main hand's slot", 1 << MAIN, Some(3)),
        Mask::new("the lowest bit of the mask", (1 << 5) | (1 << CHEST), Some(0)),
        Mask::new("no slot in the mask", 0, None),
        Mask::new("a slot that is not drawn", 1 << 3, None),
        Mask::new("another slot that is not drawn", 1 << 9, None),
    ];
    for Mask { case, mask, slot } in cases {
        let mut b = bench();
        b.data
            .ints
            .insert((BITM_BASE, "equippableslots".into(), HERALDRY_BASE), mask as i32);
        let c = b.stranger();
        let item = b.item_of(HERALDRY_BASE);
        b.data(item).owner = c;
        assert!(
            !b.w.get(c).unwrap().equipped.values().any(|&i| i == item),
            "{case}: held, not worn"
        );
        assert!(
            b.call(c, SET_ITEM_HERALDRY, &[O(item), I(HERALDRY)]).is_empty(),
            "{case}"
        );
        let mut want = [None; crate::animation::character::APPEARANCE_SLOTS];
        if let Some(slot) = slot {
            want[slot] = Some(HERALDRY as u8);
        }
        assert_eq!(
            crate::test_support::creature_data(b.w.get(c).unwrap())
                .slot_looks
                .heraldry,
            want,
            "{case}"
        );
        assert_eq!(b.data(item).heraldry, HERALDRY, "{case}");
    }
}

/// When a script sets the heraldry of an item no creature holds, the item shall immediately keep the byte and no creature's appearance
/// slot take it. [`SetItemHeraldry` 0x0065D7D0 at 0x0065D83D]
#[test]
fn heraldry_set_on_an_item_no_creature_holds_is_kept_by_the_item_alone() {
    let mut b = bench();
    let c = b.stranger();
    let item = b.loose("boots");
    let chest = placeable(&mut b, "chest");
    for (holder, value) in [(OBJECT_INVALID, 9), (chest, 7)] {
        b.data(item).owner = holder;
        b.call(c, SET_ITEM_HERALDRY, &[O(item), I(value)]);
        assert_eq!(b.data(item).heraldry, value);
    }
    assert_eq!(
        crate::test_support::creature_data(b.w.get(c).unwrap())
            .slot_looks
            .heraldry,
        [None; crate::animation::character::APPEARANCE_SLOTS]
    );
}

/// A case of a heraldry value: what is set and the byte read back.
struct Byte {
    value: i32,
    read: i32,
}

/// When a script sets an item's heraldry to a value, the item script commands shall immediately answer the value's low byte, unsigned, to
/// GetItemHeraldry, with no range check. [`SetItemHeraldry` 0x0065D7D0 at 0x0065D81C to 0x0065D820; `GetItemHeraldry` 0x0065D770 at 0x0065D7A3]
#[test]
fn heraldry_is_the_low_byte_of_the_value_set() {
    let cases = [
        Byte { value: 0, read: 0 },
        Byte { value: 200, read: 200 },
        Byte {
            value: 0xFF,
            read: 0xFF,
        },
        Byte { value: -1, read: 0xFF },
        Byte { value: 0x105, read: 5 },
        Byte {
            value: 0x1234_5678,
            read: 0x78,
        },
    ];
    let mut b = bench();
    let c = b.stranger();
    let item = b.loose("boots");
    for Byte { value, read } in cases {
        b.call(c, SET_ITEM_HERALDRY, &[O(item), I(value)]);
        assert_eq!(b.call(c, GET_ITEM_HERALDRY, &[O(item)]), [I(read)], "value {value:#x}");
    }
}

/// A case of the rune slots GetItemSubItems lists: the slots as held (items of the case) and as listed.
struct Slots {
    case: &'static str,
    slots: fn(u32, u32) -> Vec<u32>,
}

/// When GetItemSubItems is run on an item, the item script commands shall immediately answer an object array of its rune slots in slot order, an
/// empty slot as OBJECT_INVALID. [`ScriptCommand::GETITEMSUBITEMS` 0x00670BE0 at 0x00670C44, `ScriptArray` 0x00A2E490 at 0x00A2E4B9, 0x00A2E4F7]
#[test]
fn get_item_sub_items_lists_the_rune_slots_in_order_with_empty_slots_as_invalid() {
    let cases = [
        Slots {
            case: "two runes",
            slots: |a, c| vec![a, c],
        },
        Slots {
            case: "an empty slot between",
            slots: |a, _| vec![OBJECT_INVALID, a, OBJECT_INVALID],
        },
        Slots {
            case: "no slot",
            slots: |_, _| vec![],
        },
    ];
    let mut b = bench();
    let c = b.stranger();
    let sword = b.loose("sword");
    let arrows = b.loose("arrows");
    for Slots { case, slots } in cases {
        let want = slots(arrows, c);
        b.data(sword).runes = want.clone();
        let listed = want.iter().copied().map(O).collect();
        assert_eq!(
            b.call(c, GET_ITEM_SUB_ITEMS, &[O(sword)]),
            [Value::array(OBJECT_ARRAY, listed)],
            "{case}"
        );
    }
}

/// When GetItemVisualEffectsIDs is run on an item, the item script commands shall immediately answer the ids of its record's visual
/// effects in the record's order, other types left out. [`ScriptCommand::GETITEMVFXS` 0x00673BE0 at 0x00673C84 to 0x00673CC0,
/// 0x00673C9E, 0x00673CA4, 0x00673C74]
#[test]
fn get_item_visual_effects_ids_lists_the_records_visual_effects_in_order() {
    let mut b = bench();
    let c = b.stranger();
    let boots = b.create("boots", c, 1);
    let plain = b.create("boots", c, 1);
    let put = |b: &mut Bench, item: u32, id: i32, kind: i32| {
        b.w.get_mut(item)
            .unwrap()
            .effects
            .push(crate::game::effects::EffectData {
                id,
                kind,
                ..Default::default()
            });
    };
    for (id, kind) in [
        (30, VISUAL_EFFECT),
        (1, OTHER_EFFECT),
        (10, VISUAL_EFFECT),
        (3, 5),
        (20, VISUAL_EFFECT),
    ] {
        put(&mut b, boots, id, kind);
    }
    put(&mut b, plain, 4, OTHER_EFFECT);
    let record = b.w.get(boots).unwrap().effects.clone();
    let ids = |b: &mut Bench, item| b.call(c, GET_ITEM_VISUAL_EFFECTS_IDS, &[O(item)]);
    let want = Value::array(INT_ARRAY, vec![I(30), I(10), I(20)]);
    assert_eq!(ids(&mut b, boots), std::slice::from_ref(&want));
    assert_eq!(ids(&mut b, boots), [want], "a second call answers the same");
    assert_eq!(b.w.get(boots).unwrap().effects, record);
    assert_eq!(ids(&mut b, plain), [Value::array(INT_ARRAY, vec![])]);
}

/// When a creature is restored, the creature shall immediately make every item the player's character carries droppable,
/// and none of another creature's. Lodged here, the creature's at its rollout. [`CCCreature::RestoreState` 0x006A8AC0]
#[test]
fn a_restored_player_character_has_every_item_droppable_and_others_do_not() {
    let mut b = bench();
    let hero = b.w.hero();
    let other = b.stranger();
    let worn = b.loose("sword");
    let packed = b.loose("sword");
    let theirs = b.loose("sword");
    assert!(b.equip(hero, worn, MAIN, ACTIVE));
    b.with(|f| {
        crate::game::items::inventory::put_in(&mut f.game, hero, packed);
        crate::game::items::inventory::put_in(&mut f.game, other, theirs);
    });
    for c in [hero, other] {
        crate::world::creature::restore_state::restore_state(&mut b.w, c);
    }
    assert!(b.data(worn).droppable && b.data(packed).droppable);
    assert!(!b.data(theirs).droppable);
}

/// A case of the stack getters: the template, whether the item is made ammunition, the stack it carries, the answers of GetMaxItemStackSize and of
/// GetItemStackSize.
struct Sizes {
    case: &'static str,
    resref: &'static str,
    made: bool,
    stack: i32,
    max: i32,
    size: i32,
}

impl Sizes {
    const fn new(
        case: &'static str,
        (resref, made): (&'static str, bool),
        stack: i32,
        (max, size): (i32, i32),
    ) -> Self {
        Self {
            case,
            resref,
            made,
            stack,
            max,
            size,
        }
    }
}

/// When a script reads an item's stack sizes, the item script commands shall immediately answer the stack carried and the
/// StackSize, 1 for both where the item does not stack. [`ScriptCommand::GetItemStackSizes` 0x0066A810 at 0x0066A854, 0x0066A86F,
/// 0x0066A878; `IsStackable` 0x00753C60; `CCItem::GetMaxStackSize` 0x00753070]
#[test]
fn the_stack_getters_answer_the_stack_carried_and_the_maximum_and_one_for_what_does_not_stack() {
    let cases = [
        Sizes::new("an item that stacks", ("arrows", false), 40, (STACK_SIZE, 40)),
        Sizes::new("a stack of 7", ("arrows", false), 7, (STACK_SIZE, 7)),
        Sizes::new("an item whose stack size is 1", ("sword", false), 5, (1, 1)),
        Sizes::new("made ammunition", ("arrows", true), 40, (1, 1)),
    ];
    for Sizes {
        case,
        resref,
        made,
        stack,
        max,
        size,
    } in cases
    {
        let mut b = bench();
        let c = b.stranger();
        let item = b.loose(resref);
        (b.data(item).made, b.data(item).stack) = (made, stack);
        assert_eq!(b.call(c, GET_MAX_ITEM_STACK_SIZE, &[O(item)]), [I(max)], "{case}");
        assert_eq!(b.call(c, GET_ITEM_STACK_SIZE, &[O(item)]), [I(size)], "{case}");
    }
}

/// When a script reads an item's base item type, the item script commands shall immediately answer the base item row the item has, whatever the row,
/// the word at +0x464. [`ScriptCommand::GETBASEITEMTYPE` 0x0065E2C0 at 0x0065E2FE]
#[test]
fn get_base_item_type_answers_the_items_base_item_whatever_the_row() {
    let mut b = bench();
    let c = b.stranger();
    for base in [1, LONGSWORD, ARROWS_BASE, 310, 0] {
        let item = b.item_of(base);
        assert_eq!(b.call(c, GET_BASE_ITEM_TYPE, &[O(item)]), [I(base)]);
    }
}
