//! An item made from a template: what CreateItemOnObject makes and registers, what the template puts in the item, and the
//! item lists of a creature's, a placeable's and a store's template.

use super::*;
use crate::game::effects::property_vfx::NO_PROPERTY_VFX;
use crate::game::items::can_use::NO_ITEM_ABILITY;
use crate::game::items::runes::RUNE_ENABLED;
use crate::game::store::{StoreMark, StoreStock, StoreTemplate};
use crate::scripting::commands::names::LOAD_ITEMS_FROM_TEMPLATE;

/// If CreateItemOnObject is given a resource that has no template, then the item script commands shall immediately answer
/// OBJECT_INVALID, make no object and leave the global item flags as they were. [`ScriptCommand::CREATEITEMONOBJECT`
/// 0x00673630, the refusal at 0x006737DB; `CreateItemsFromTemplate` 0x007595A0 at 0x007595DF; `CreateFromTemplate` 0x00757EB0
/// at 0x00757F22, 0x00757FA8; `LoadTemplate` 0x00755820 at 0x00755909]
#[test]
fn create_item_on_object_with_no_template_makes_nothing() {
    let mut b = bench();
    let c = b.stranger();
    let chest = placeable(&mut b, "chest");
    let before = b.w.ids().len();
    for holder in [c, chest] {
        assert_eq!(create(&mut b, "nothing", holder, 3, "named"), [O(OBJECT_INVALID)]);
    }
    assert_eq!(b.w.ids().len(), before, "no object is left behind");
    assert!(b.w.backpack(c).is_empty() && b.w.by_tag("named", 0).is_none());
    assert!(
        b.with(|f| crate::game::items::inventory::make_item(&mut f.game, "missing"))
            .is_none()
    );
    assert!(b.w.standing(chest).unwrap().interaction.interactive);
    assert_eq!(b.w.inventory_flags, 0);
}

/// A case of the counts CreateItemOnObject asks for: the template, the count and the stack of each item made, in order.
struct Count {
    case: &'static str,
    resref: &'static str,
    count: i32,
    stacks: &'static [i32],
}

impl Count {
    const fn new(case: &'static str, resref: &'static str, count: i32, stacks: &'static [i32]) -> Self {
        Self {
            case,
            resref,
            count,
            stacks,
        }
    }
}

/// When CreateItemOnObject asks for a count above 1, the item script commands shall immediately make full stacks of the StackSize
/// and the rest, one item each where the item does not stack. [`CreateItemsFromTemplate` 0x007595A0 at 0x00759612, 0x0075963A,
/// 0x00759651, 0x007596BD, 0x00759621]
#[test]
fn create_item_on_object_makes_full_stacks_and_then_the_rest() {
    let cases = [
        Count::new("a count of 1 is the template's own stack", "quiver", 1, &[QUIVER_STACK]),
        Count::new("a count of 0 too", "quiver", 0, &[QUIVER_STACK]),
        Count::new("a count within the stack size", "quiver", 30, &[30]),
        Count::new("a count of 2", "quiver", 2, &[2]),
        Count::new("exactly one full stack", "quiver", STACK_SIZE, &[STACK_SIZE]),
        Count::new("exactly two", "quiver", 2 * STACK_SIZE, &[STACK_SIZE, STACK_SIZE]),
        Count::new("a rest after one full stack", "quiver", 150, &[STACK_SIZE, 51]),
        Count::new("a rest after two", "quiver", 250, &[STACK_SIZE, STACK_SIZE, 52]),
        Count::new("an item that does not stack", "sword", 3, &[1, 1, 1]),
    ];
    for Count {
        case,
        resref,
        count,
        stacks: want,
    } in cases
    {
        let mut b = bench();
        let made = b.with(|f| crate::game::items::inventory::items_from_template(&mut f.game, resref, count));
        assert_eq!(stacks(&b, &made), want, "{case}");
    }
}

/// When CreateItemOnObject makes more than one item, the item shall hold none of the script variables the template gave the
/// first, which keeps them. [`CreateItemsFromTemplate` 0x007595A0 at 0x00759698 and 0x00759706, `CopyFrom` 0x007589D0 with its
/// second argument 0]
#[test]
fn every_item_made_after_the_first_is_a_copy_without_the_templates_variables() {
    let mut b = bench();
    for resref in ["sword", "quiver"] {
        b.data.items.get_mut(resref).unwrap().locals.ints.insert("x".into(), 1);
    }
    for (resref, count) in [("sword", 3), ("quiver", 150)] {
        let items = b.with(|f| crate::game::items::inventory::items_from_template(&mut f.game, resref, count));
        assert!(items.len() > 1, "{resref}");
        assert_eq!(
            b.w.script_state(items[0]).unwrap().locals.ints.get("x"),
            Some(&1),
            "{resref}"
        );
        for &copy in &items[1..] {
            assert!(
                b.w.script_state(copy).unwrap().locals.ints.get("x").is_none(),
                "{resref}"
            );
        }
    }
}

/// When CreateItemOnObject is given a tag, the item script commands shall immediately give every item it makes that tag, of a
/// template that stacks and of one that does not. [`CreateFromTemplate` 0x00757EB0 at 0x00757F65; `CopyFrom` 0x007589D0 at
/// 0x00759698, 0x00759706]
#[test]
fn create_item_on_object_gives_every_item_it_makes_the_tag() {
    let mut b = bench();
    let c = b.stranger();
    create(&mut b, "sword", c, 3, "named");
    create(&mut b, "quiver", c, 150, "named");
    let held = b.w.backpack(c).to_vec();
    assert_eq!(held.len(), 5);
    for item in held {
        let o = b.w.get(item).unwrap();
        assert_eq!((o.kind, &*o.tag), (ObjectType::Item, "named"));
    }
}

/// A case of the tags CreateItemOnObject is given: the tag, and the tag the item ends with (the template's own, "sword", where the
/// tag is empty or refused).
struct Tagged {
    case: &'static str,
    given: &'static str,
    ends_as: &'static str,
}

impl Tagged {
    const fn new(case: &'static str, given: &'static str, ends_as: &'static str) -> Self {
        Self { case, given, ends_as }
    }
}

/// When CreateItemOnObject is given a tag, the item script commands shall immediately register the item under it as the newest of
/// that tag, "player" refused and an empty tag keeping the template's. [`CreateFromTemplate` 0x00757EB0 at 0x00757F28, 0x00757F59,
/// 0x00757F65, 0x00757F85; `CCObject::SetTag` 0x00696590]
#[test]
fn create_item_on_object_registers_the_item_under_its_tag_as_the_newest() {
    let cases = [
        Tagged::new("a tag given replaces the template's", "named", "named"),
        Tagged::new("no tag keeps the template's", "", "sword"),
        Tagged::new("player is refused for an item", "player", "sword"),
    ];
    for Tagged { case, given, ends_as } in cases {
        let mut b = bench();
        let c = b.stranger();
        let older = placeable(&mut b, ends_as);
        let made = create(&mut b, "sword", c, 1, given);
        let [O(item)] = made[..] else { panic!("{made:?}") };
        assert_eq!(&*b.w.get(item).unwrap().tag, ends_as, "{case}");
        assert_eq!(b.w.by_tag(ends_as, 0), Some(item), "{case}");
        assert_eq!(b.w.by_tag(ends_as, 1), Some(older), "{case}");
        assert!(b.w.tagged("player").iter().all(|&o| o != item), "{case}");
        if given == "named" {
            assert_eq!(b.w.by_tag("sword", 0), None, "{case}: the template's tag is let go");
        }
    }
}

/// When CreateItemOnObject makes several items, the item script commands shall immediately answer the last one made, the
/// first made being first in the backpack. [`CreateItemsFromTemplate` 0x007595A0 at 0x00759602, 0x007596A6, 0x00759712;
/// `VectorBackOrDefault` 0x0066DF50 at 0x0067385E]
#[test]
fn create_item_on_object_answers_the_last_item_made() {
    let mut b = bench();
    let c = b.stranger();
    let made = create(&mut b, "quiver", c, 150, "");
    let [O(last)] = made[..] else { panic!("{made:?}") };
    assert_eq!(stacks(&b, &[last]), [51]);
    let rest: Vec<u32> = b.w.backpack(c).iter().copied().filter(|&i| i != last).collect();
    assert_eq!(stacks(&b, &rest), [STACK_SIZE], "the full stack made first");
}

/// When a template makes an item, the item shall immediately hold the template's base item, variation, material, progression,
/// heraldry, recipe, subgroup, base cost, damaged and unique flags. [`CCItem::ReadFields` 0x007572D0 at 0x00757532, 0x00757558,
/// 0x007575A8, 0x0075760F, 0x00757433, 0x007578CD, 0x00757910, 0x007578FF, 0x00757875, 0x00757889]
#[test]
fn an_item_made_from_a_template_holds_the_templates_fields() {
    let mut b = bench();
    b.data.items.insert(
        "full".into(),
        ItemTemplate {
            base_item: GREATSWORD,
            variation: 3,
            material: PLAIN_MATERIAL,
            material_progress: 45,
            heraldry: 2,
            crafting_recipe: 11,
            sub_group: 4,
            damaged: true,
            unique: true,
            cost: PLAIN_COST,
            tag: "full_tag".into(),
            stack: 1,
            ability: -1,
            ..Default::default()
        },
    );
    let item = b.loose("full");
    let i = b.data(item).clone();
    assert_eq!(
        (i.base_item, i.variation, i.material, i.material_progress, i.heraldry),
        (GREATSWORD, 3, PLAIN_MATERIAL, 45, 2)
    );
    assert_eq!((i.props.crafting_recipe, i.sub_group, i.base_cost), (11, 4, PLAIN_COST));
    assert!(i.damaged && i.unique && !i.droppable && !i.stealable);
    assert_eq!(&*b.w.get(item).unwrap().tag, "full_tag");
}

/// When a template makes an item, the item shall immediately hold its base cost times its material's multiplier as its cost and one
/// empty rune slot for each slot its material gives. [`CCItem::ReadFields` 0x007572D0 at 0x0075795C, `RecalculateCost` 0x00755430;
/// `SetItemMaterialType` 0x00756540 at 0x00757558]
#[test]
fn an_item_made_from_a_template_is_counted_and_sized_for_runes_by_its_material() {
    let mut b = bench();
    let runic = {
        let mut t = b.data.items["plain"].clone();
        t.locals.ints.insert(RUNE_ENABLED.into(), 1);
        t
    };
    b.data.items.insert("runic".into(), runic);
    let plain = b.loose("plain");
    assert_eq!(
        (b.data(plain).base_cost, b.data(plain).value),
        (PLAIN_COST, PLAIN_VALUE)
    );
    assert!(b.data(plain).runes.is_empty(), "no slot without ITEM_RUNE_ENABLED");
    let runic = b.loose("runic");
    assert_eq!(b.data(runic).runes, [OBJECT_INVALID; PLAIN_RUNE_SLOTS]);
}

/// A case of the property lists a template gives: the list as read, and the ids and powers the item keeps.
struct Listed {
    case: &'static str,
    list: &'static [(i32, i32)],
    ids: &'static [i32],
    powers: &'static [i32],
}

impl Listed {
    const fn new(case: &'static str, list: &'static [(i32, i32)], ids: &'static [i32], powers: &'static [i32]) -> Self {
        Self {
            case,
            list,
            ids,
            powers,
        }
    }
}

/// When a template makes an item, the item shall immediately hold the template's properties in order, passing over an id or a power
/// of -1 and an id it already holds, and keeping a power of 0. [`CCItem::ReadFields` 0x007572D0 at 0x0075775E, 0x00757776,
/// 0x007577A0, 0x007577A8; `AddProperty` 0x00756800]
#[test]
fn an_item_made_from_a_template_holds_its_properties_but_the_ones_it_passes_over() {
    let cases = [
        Listed::new("an id of -1", &[(-1, 3), (1, 2)], &[1], &[2]),
        Listed::new("a power of -1", &[(4, -1), (1, 2)], &[1], &[2]),
        Listed::new("a power of 0 stays", &[(5, 0)], &[5], &[0]),
        Listed::new("a repeated id is refused", &[(1, 2), (1, 7), (6, 1)], &[1, 6], &[2, 1]),
    ];
    for Listed {
        case,
        list,
        ids,
        powers,
    } in cases
    {
        let mut b = bench();
        b.data.items.get_mut("bare").unwrap().properties = list.to_vec();
        let item = b.loose("bare");
        let d = b.data(item);
        assert_eq!((&d.props.properties[..], &d.props.powers[..]), (ids, powers), "{case}");
    }
}

/// When a template gives a negative ability, the item shall hold the no-ability value instead, any other ability as read.
/// [`CCItem::ReadFields` 0x007572D0 at 0x007575ED, 0x007575EF; `InitDefaults` 0x00752E90 at 0x00752ECC]
#[test]
fn an_item_made_from_a_template_holds_a_negative_ability_as_no_ability() {
    for (read, kept) in [(-1, NO_ITEM_ABILITY), (-7, NO_ITEM_ABILITY), (0, 0), (300, 300)] {
        let mut b = bench();
        b.data.items.get_mut("bare").unwrap().ability = read;
        let item = b.loose("bare");
        assert_eq!(b.data(item).ability, kept, "AbilityID {read}");
    }
}

/// A case of the name a template is asked for and the tag its item ends with.
struct Named {
    case: &'static str,
    name: &'static str,
    tag: &'static str,
}

impl Named {
    const fn new(case: &'static str, name: &'static str, tag: &'static str) -> Self {
        Self { case, name, tag }
    }
}

/// When a template is made with or without its extension, the item shall be the same template's, an item whose template has no
/// tag staying untagged. [`CCItem::LoadTemplate` 0x00755820 at 0x00755892 to 0x007558D1, 0x00755A45; the load given no tag at
/// 0x00757F0F; `CCObject::ReadFields` 0x0069AAD0]
#[test]
fn a_template_is_found_with_or_without_its_extension_and_its_empty_tag_stays_empty() {
    let cases = [
        Named::new("the bare name", "plain", "plain"),
        Named::new("with its extension", "plain.uti", "plain"),
        Named::new("a template with no tag", "untagged", ""),
    ];
    for Named { case, name, tag } in cases {
        let mut b = bench();
        let untagged = ItemTemplate {
            tag: String::new(),
            ..b.data.items["bare"].clone()
        };
        b.data.items.insert("untagged".into(), untagged);
        let item = b.loose(name);
        let o = b.w.get(item).unwrap();
        assert_eq!((&*o.tag, &*o.resref), (tag, name.trim_end_matches(".uti")), "{case}");
    }
}

/// When a template makes an item that lists properties, the item shall immediately hold no owner, no flag set, every count at 0
/// and no property visual shown. [`CCItem::InitDefaults` 0x00752E90 at 0x00752F5C, 0x00752FD8, 0x00752FE2 and the fields
/// +0x620, +0x5D0, +0x5E0, +0x5C0, +0x650, +0x5A8, +0x5B8, +0x5BC, +0x670]
#[test]
fn an_item_made_from_a_template_starts_with_the_defaults_of_a_new_item() {
    let mut b = bench();
    b.data.items.get_mut("bare").unwrap().properties = vec![(1, 2)];
    let item = b.loose("bare");
    let i = b.data(item).clone();
    assert_eq!(i.owner, OBJECT_INVALID);
    assert!(!i.newly_acquired && !i.made && !i.damaged && !i.props.infinite);
    assert_eq!(i.store_mark, StoreMark::Unmarked);
    assert_eq!(
        (i.value, i.base_cost, i.sub_group, i.props.crafting_recipe),
        (0, 0, 0, 0)
    );
    assert_eq!((i.property_vfx.current, i.property_vfx.power), (NO_PROPERTY_VFX, 0));
    assert!(i.property_vfx.effects.iter().all(|&id| id == -1));
}

/// A case of LoadItemsFromTemplate: the replace argument and the slots the creature wears and the backpack it holds after.
struct Load {
    case: &'static str,
    replace: i32,
    worn: &'static [i32],
    backpack: usize,
}

impl Load {
    const fn new(case: &'static str, replace: i32, worn: &'static [i32], backpack: usize) -> Self {
        Self {
            case,
            replace,
            worn,
            backpack,
        }
    }
}

/// When LoadItemsFromTemplate is given a creature, the item script commands shall immediately put the template's equipped items on
/// it, and its backpack's too for any flag but 0. [`ScriptCommand:: LOADITEMSFROMTEMPLATE` 0x0065D8A0 at 0x0065D8EA, 0x0065D912,
/// 0x0065D93E, 0x0065D964; `CCCreature::LoadItemsFromTemplate` 0x006C1E30]
#[test]
fn load_items_from_template_puts_the_templates_items_on_the_creature_given() {
    let cases = [
        Load::new("a flag of 0 loads the equipped list alone", 0, &[CHEST, BOOTS_SLOT], 0),
        Load::new("any other flag loads the backpack too", 2, &[CHEST, BOOTS_SLOT], 1),
    ];
    for Load {
        case,
        replace,
        worn,
        backpack,
    } in cases
    {
        let mut b = bench();
        let (c, caller) = (b.stranger(), b.stranger());
        let args = [O(c), S(Arc::from("mage")), I(replace)];
        assert!(b.call(caller, LOAD_ITEMS_FROM_TEMPLATE, &args).is_empty(), "{case}");
        let slots: Vec<i32> = b.w.holdings(c).unwrap().equipped.keys().copied().collect();
        assert_eq!((slots, b.w.backpack(c).len()), (worn.to_vec(), backpack), "{case}");
        assert!(
            b.w.holdings(caller).unwrap().equipped.is_empty(),
            "{case}: the caller wears nothing"
        );
    }
}

/// When LoadItemsFromTemplate is given a creature that wears items, the item script commands shall immediately destroy them and
/// wear the template's, their numbers counted once. [`CCCreature:: LoadItemsFromTemplate` 0x006C1E30; `ApplyItemStats` 0x0071B3C0]
#[test]
fn load_items_from_template_replaces_what_the_creature_wears() {
    let mut b = bench();
    let c = b.stranger();
    let old = b.create("sword", c, 1);
    assert!(b.equip(c, old, MAIN, ACTIVE));
    let load = |b: &mut Bench, replace| b.call(c, LOAD_ITEMS_FROM_TEMPLATE, &[O(c), S(Arc::from("mage")), I(replace)]);
    load(&mut b, 0);
    assert!(b.w.get(old).is_none(), "the sword worn is destroyed");
    let robe = b.w.holdings(c).unwrap().equipped[&CHEST];
    assert_eq!(b.w.get(robe).unwrap().resref, "robe");
    assert!(!b.data(robe).droppable);
    assert!(b.w.backpack(c).is_empty());
    assert!((crate::game::items::contract_tests::armour(&b.w, c) - LEATHER_BOOTS_ARMOUR).abs() < 1e-6);
    load(&mut b, 1);
    assert!(b.w.get(robe).is_none(), "the robe worn is destroyed");
    assert_eq!((b.w.holdings(c).unwrap().equipped.len(), b.w.backpack(c).len()), (2, 1));
    let held: Vec<u32> = b.w.holdings(c).unwrap().equipped.values().copied().collect();
    assert!((crate::game::items::contract_tests::armour(&b.w, c) - LEATHER_BOOTS_ARMOUR).abs() < 1e-6);
    b.w.destroy(c);
    assert!(held.iter().all(|i| b.w.get(*i).is_none()));
}

/// If LoadItemsFromTemplate is given an object that is no creature, then the item script commands shall immediately leave what
/// it holds, give it no items and push nothing. [`ScriptCommand::LOADITEMSFROMTEMPLATE` 0x0065D8A0 at 0x0065D959]
#[test]
fn load_items_from_template_given_no_creature_gives_nothing() {
    let mut b = bench();
    let c = b.stranger();
    let chest = placeable(&mut b, "chest");
    let kept = create(&mut b, "boots", chest, 1, "");
    let [O(kept)] = kept[..] else { panic!("{kept:?}") };
    for target in [chest, OBJECT_INVALID] {
        let args = [O(target), S(Arc::from("mage")), I(1)];
        assert!(b.call(c, LOAD_ITEMS_FROM_TEMPLATE, &args).is_empty());
    }
    assert_eq!(
        (
            b.w.holdings(chest).unwrap().inventory.clone(),
            b.w.holdings(chest).unwrap().equipped.len()
        ),
        (vec![kept], 0)
    );
    assert!(b.w.holdings(c).unwrap().equipped.is_empty() && b.w.backpack(c).is_empty());
}

/// How a case of the items a creature's template cannot have it use differs: the robe is damaged, or is armour asking 14 of
/// property 1 (as the tables give it), with or without the ignore-requirements property.
#[derive(Clone, Copy)]
enum Robe {
    Damaged,
    Heavy,
    HeavyIgnoring,
}

/// A case of the creature's template items it cannot use: who it is, what the robe is, and the slots it wears after.
struct CannotUse {
    case: &'static str,
    member: bool,
    robe: Robe,
    worn: &'static [i32],
}

impl CannotUse {
    const fn new(case: &'static str, member: bool, robe: Robe, worn: &'static [i32]) -> Self {
        Self {
            case,
            member,
            robe,
            worn,
        }
    }
}

/// If a creature's template gives it an item it cannot use, then the creature shall carry the item in its backpack and not wear
/// it, a requirement failing only for a member of the party's pool. [`CCCreature::LoadEquipItemList` 0x006BCC30,
/// `CanEquipItemInSlot` 0x006AF630, `CanUseItem` 0x006AE8B0; `CCItem::IgnoresRequirements` 0x00755E50]
#[test]
fn a_template_item_its_creature_cannot_use_is_carried_and_not_worn() {
    use Robe::{Damaged, Heavy, HeavyIgnoring};
    const HEAVY_BASE: i32 = 90;
    const REQUIRED_PROPERTY: i32 = 1;
    const REQUIRED_VALUE: f32 = 14.0;
    const HERO_VALUE: f32 = 11.0;
    const IGNORE_REQUIREMENTS: i32 = 10_000;
    const BOOTS_ONLY: &[i32] = &[BOOTS_SLOT];
    const BOTH: &[i32] = &[CHEST, BOOTS_SLOT];
    const MEMBER: bool = true;
    const OUTSIDER: bool = false;
    let cases = [
        CannotUse::new("damaged, an outsider", OUTSIDER, Damaged, BOOTS_ONLY),
        CannotUse::new("damaged, a member", MEMBER, Damaged, BOOTS_ONLY),
        CannotUse::new("too heavy, a member", MEMBER, Heavy, BOOTS_ONLY),
        CannotUse::new("too heavy, an outsider", OUTSIDER, Heavy, BOTH),
        CannotUse::new("ignores requirements", MEMBER, HeavyIgnoring, BOTH),
    ];
    for CannotUse {
        case,
        member,
        robe,
        worn,
    } in cases
    {
        let mut b = bench();
        let t = b.data.items.get_mut("robe").unwrap();
        match robe {
            Damaged => t.damaged = true,
            Heavy | HeavyIgnoring => {
                t.base_item = HEAVY_BASE;
                if let Heavy = robe {
                    t.properties.clear();
                } else {
                    t.properties = vec![(IGNORE_REQUIREMENTS, 0)];
                }
            }
        }
        for (column, v) in [
            ("equippableslots", 1 << CHEST),
            ("type", 4),
            ("stacksize", 1),
            ("reqprop1", REQUIRED_PROPERTY),
        ] {
            b.data.ints.insert((BITM_BASE, column.into(), HEAVY_BASE), v);
        }
        b.data
            .floats
            .insert((BITM_BASE, "reqprop1val".into(), HEAVY_BASE), REQUIRED_VALUE);
        let c = if member { b.w.hero() } else { b.stranger() };
        b.w.properties_mut(c)
            .unwrap()
            .store(REQUIRED_PROPERTY, crate::world::properties::BASE, HERO_VALUE);
        b.call(c, LOAD_ITEMS_FROM_TEMPLATE, &[O(c), S(Arc::from("mage")), I(1)]);
        let slots: Vec<i32> = b.w.holdings(c).unwrap().equipped.keys().copied().collect();
        assert_eq!(slots, worn, "{case}");
        let carried = b.w.backpack(c).iter().any(|i| b.w.get(*i).unwrap().resref == "robe");
        assert_eq!(carried, !worn.contains(&CHEST), "{case}");
    }
}

/// When a placeable is loaded from its template, the placeable shall immediately hold the template's items in the list's order,
/// each owned by it, an entry with no item skipped. [`CCPlaceable` load of its `ItemList` 0x007503A0 through the list loader
/// 0x00761EC0]
#[test]
fn a_placeable_loaded_from_its_template_holds_the_templates_items() {
    let mut b = bench();
    let chest = placeable(&mut b, "chest");
    b.with(|f| crate::game::items::give_placeable_items(&mut f.game, chest, "chest.utp"));
    let held = b.w.holdings(chest).unwrap().inventory.clone();
    assert_eq!(held.len(), 2, "the entry whose item is not there is skipped");
    let first = b.w.get(held[0]).unwrap();
    let i = b.w.item(held[0]).unwrap();
    assert_eq!(
        (&*first.resref, i.stack, i.droppable, i.owner),
        ("sword", 3, true, chest)
    );
    assert_eq!(b.w.get(held[1]).unwrap().resref, "robe");
    let c = b.stranger();
    b.with(|f| crate::game::items::give_placeable_items(&mut f.game, c, "chest"));
    assert!(b.w.backpack(c).is_empty());
}

/// What an item made from a list entry holds: its stack, and whether it is droppable, stealable and infinite.
#[derive(Debug, PartialEq)]
struct Held {
    stack: i32,
    droppable: bool,
    stealable: bool,
    infinite: bool,
}

/// What a made "quiver" holds before an entry changes it: its own `.uti`'s stack of 5, and no flag.
const OWN: Held = Held {
    stack: 5,
    droppable: false,
    stealable: false,
    infinite: false,
};

/// What an entry of a list gives the quiver it names.
#[derive(Clone, Copy)]
enum Given {
    Nothing,
    Stack(i32),
    Droppable(bool),
    /// Stealable on and droppable off, or the reverse.
    Apart(bool),
    Infinite(bool),
}

impl Given {
    fn entry(self) -> TemplateItem {
        let quiver = listed("quiver");
        match self {
            Given::Nothing => quiver,
            Given::Stack(n) => TemplateItem {
                stack: Some(n),
                ..quiver
            },
            Given::Droppable(on) => TemplateItem {
                droppable: Some(on),
                ..quiver
            },
            Given::Apart(stealable) => TemplateItem {
                stealable: Some(stealable),
                droppable: Some(!stealable),
                ..quiver
            },
            Given::Infinite(on) => TemplateItem {
                infinite: Some(on),
                ..quiver
            },
        }
    }
}

/// What the quiver holds after an entry gave it a field.
const STACK_150: Held = Held { stack: 150, ..OWN };
const STACK_0: Held = Held { stack: 0, ..OWN };
const DROPPABLE: Held = Held { droppable: true, ..OWN };
const STEALABLE: Held = Held { stealable: true, ..OWN };
const INFINITE: Held = Held { infinite: true, ..OWN };

/// A case of a list entry's fields: what it gives, and what the item holds after.
struct Entry {
    case: &'static str,
    given: Given,
    held: Held,
}

impl Entry {
    const fn new(case: &'static str, given: Given, held: Held) -> Self {
        Self { case, given, held }
    }
}

/// When an entry of an item list gives a field, the item shall immediately hold it over its own, each field apart and one the
/// entry lacks left as the item made it. [`CCItem::ReadEntryFields` 0x00753710 at 0x00753725, 0x0075378D, 0x007537A5, 0x007537E1;
/// `SetStackSize` 0x00752BA0]
#[test]
fn an_entry_of_an_item_list_sets_the_fields_it_gives_over_the_items_own() {
    use Given::{Apart, Droppable, Infinite, Nothing, Stack};
    let cases = [
        Entry::new("a stack over the stack size", Stack(150), STACK_150),
        Entry::new("a stack of 0", Stack(0), STACK_0),
        Entry::new("no field leaves the item's own", Nothing, OWN),
        Entry::new("droppable on", Droppable(true), DROPPABLE),
        Entry::new("droppable off", Droppable(false), OWN),
        Entry::new("stealable, droppable off", Apart(true), STEALABLE),
        Entry::new("droppable, stealable off", Apart(false), DROPPABLE),
        Entry::new("infinite on", Infinite(true), INFINITE),
        Entry::new("infinite off", Infinite(false), OWN),
    ];
    for Entry { case, given, held } in cases {
        let items = loaded_from_list(&[given.entry()]);
        assert_eq!(items.len(), 1, "{case}");
        let i = &items[0];
        let got = Held {
            stack: i.stack,
            droppable: i.droppable,
            stealable: i.stealable,
            infinite: i.props.infinite,
        };
        assert_eq!(got, held, "{case}");
    }
}

/// When two entries of an item list give a stack of one stackable item, the item shall immediately be one stack of both, the
/// stack set before the add. [`CCItem::ReadEntryFields` 0x00753710 at 0x00753800 before `Backpack::Add` 0x00762240]
#[test]
fn an_entrys_stack_is_set_before_the_add_merges_it() {
    let items = loaded_from_list(&[
        TemplateItem {
            stack: Some(3),
            ..listed("arrows")
        },
        TemplateItem {
            stack: Some(4),
            ..listed("arrows")
        },
    ]);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].stack, 7);
}

/// When a store is loaded, the store shall immediately stock each entry of its template as an item of the entry's Infinite flag and
/// the item's own stack. Lodged here, the store's at its rollout. [`Store::ReadFields` 0x007EBDD0 into the entry reader 0x00761EC0,
/// `CCItem::ReadEntryFields` 0x00753710]
#[test]
fn a_store_stocks_its_templates_entries_as_an_item_list_does() {
    let mut w = World::default();
    let store = w.add(ObjectType::Store, "store", "store", w.module(), Vec3::ZERO);
    let module = w.module();
    let template = StoreTemplate {
        items: vec![StoreStock {
            resref: "quiver".into(),
            stack: None,
            infinite: true,
        }],
        ..Default::default()
    };
    let mut b = Bench::over(w, module, stock_of(&[]));
    let area_fields = Default::default();
    b.with(|f| {
        crate::game::store::load::load(
            &mut f.game,
            store,
            Some(&template),
            crate::game::store::load::Source::Area(&area_fields),
        )
    });
    let w = &b.w;
    let held = w.holdings(store).unwrap().inventory.clone();
    assert_eq!(held.len(), 1);
    let i = w.item(held[0]).unwrap();
    let got = Held {
        stack: i.stack,
        droppable: i.droppable,
        stealable: i.stealable,
        infinite: i.props.infinite,
    };
    assert_eq!(got, Held { infinite: true, ..OWN });
}

/// The item template whose LocalizedName names [`SWORD_STRREF`].
const SWORD: &str = "sword";
/// The LocalizedName's string reference in [`SWORD`]'s template.
const SWORD_STRREF: i32 = 1357;
/// The talk table's text of [`SWORD_STRREF`].
const SWORD_TEXT: &str = "Longsword";

/// A host with the item templates [`SWORD`], whose fields by name hold its LocalizedName, and `plain`, whose hold no name,
/// and a talk table of the sword's one string.
struct NamedItems;

impl crate::world::game::Data for NamedItems {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn item_template(&self, resref: &str) -> Option<ItemTemplate> {
        matches!(resref, "sword" | "plain").then(|| ItemTemplate {
            tag: resref.to_owned(),
            ..Default::default()
        })
    }
    fn with_template_fields(
        &self,
        resref: &str,
        read: &mut dyn FnMut(&dyn crate::world::state::record::Source),
    ) -> bool {
        use crate::world::state::record::{Label, Value as Field};
        let name = crate::world::state::object::TlkString {
            strref: Some(SWORD_STRREF),
            text: None,
        };
        let fields = match resref {
            "sword.uti" => crate::test_support::Fields::of([(Label::Name("LocalizedName"), Field::Tlk(name))]),
            "plain.uti" => crate::test_support::Fields::default(),
            _ => return false,
        };
        read(&fields);
        true
    }
    fn string(&self, id: i32) -> Option<String> {
        (id == SWORD_STRREF).then(|| SWORD_TEXT.to_owned())
    }
}

/// When an item is made from its template, GetName shall immediately answer the talk table's text of its template's
/// LocalizedName and GetNameStrRef that strref; a template with no name leaves the text the read began with, `<CCItem>`,
/// and -1. [`CCItem::ReadFields` 0x007572D0: `SetText(L"<CCItem>")`, then `CCObject::ReadFields` 0x0069AAD0 (LocName), then
/// `ForScript_SetLocName` with LocalizedName read over the name as it stands; `GETNAME` 0x0066BBA0, `GETNAMESTRREF`
/// 0x00669370]
#[test]
fn an_item_made_from_its_template_is_named_by_its_localized_name() {
    use crate::game::items::inventory::UNREAD_ITEM_NAME;
    use crate::scripting::commands::names::{GET_NAME, GET_NAME_STRREF};
    let rows = [(SWORD, SWORD_TEXT, SWORD_STRREF), ("plain", UNREAD_ITEM_NAME, -1)];
    for (template, name, strref) in rows {
        let mut w = crate::world::World::default();
        let item = {
            let mut f = crate::scripting::delivery::functions(&mut w);
            f.game.tables = Some(&NamedItems);
            crate::game::items::inventory::make_item(&mut f.game, template).expect("the template loads")
        };
        let ask = |w: &mut crate::world::World, command| {
            crate::world::objects::placeable::contract_support::call_with(
                w,
                Some(&NamedItems),
                item,
                command,
                &[Value::Object(item)],
            )
        };
        assert_eq!(ask(&mut w, GET_NAME), [Value::String(Arc::from(name))], "{template}");
        assert_eq!(ask(&mut w, GET_NAME_STRREF), [Value::Int(strref)], "{template}");
    }
}
