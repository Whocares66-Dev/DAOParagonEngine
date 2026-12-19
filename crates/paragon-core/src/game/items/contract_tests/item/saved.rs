//! An item's save and load: what `SaveToStruct` writes (`CCObject::SaveToStruct` 0x00697EE0, `CCItem::SaveToStruct`
//! 0x00754020), what `LoadFromStruct` (0x00758340) reads back over the template's values, and what the party's
//! inventory load does (`Inventory::Load` 0x00740790).

use super::*;
use crate::game::items::runes::RUNE_ENABLED;
use crate::game::items::saved::{Holding, SavedInventory, SavedItem, saved_property_vfx, saved_subitems, tag_of};
use crate::game::items::{EVENT_INVENTORY_ADDED, ItemProps};
use crate::game::store::StoreMark;
use crate::tables::materialrules;
use crate::world::destroy;
use crate::world::state::script_variables::Locals;

/// A saved item of the template `resref`, a stack of 1 and no other field.
fn saved(resref: &str) -> SavedItem {
    SavedItem {
        resref: resref.into(),
        stack: 1,
        ..SavedItem::default()
    }
}

/// A saved potion with the tag, as a list of the inventory has it.
fn potion(tag: &str) -> SavedItem {
    SavedItem {
        tag: tag.into(),
        ..saved("gen_im_potion")
    }
}

/// `saved` restored into the backpack of the creature `c`: the item made.
fn restored(b: &mut Bench, c: u32, saved: &SavedItem) -> u32 {
    b.with(|f| crate::game::items::saved::restore_item(&mut f.game, c, saved, Holding::Pack))
        .unwrap()
}

/// The INVENTORY_ADDED events queued: (to whom, object 0).
fn queued_added(b: &Bench) -> Vec<(u32, u32)> {
    b.w.pending_events()
        .iter()
        .filter(|(_, q)| q.event.kind == EVENT_INVENTORY_ADDED)
        .filter_map(|(to, q)| q.event.data.objects().first().map(|&item| (*to, item)))
        .collect()
}

/// A case of the tag an item is saved with: its tag and its template's resref, and the tag written.
struct Tag {
    case: &'static str,
    tag: &'static str,
    resref: &'static str,
    written: &'static str,
}

/// When an item is saved, the item shall write an empty tag where its tag is exactly its resref and its tag as it is
/// otherwise, a difference of case included. [`CCObject::SaveToStruct` 0x00697EE0 at 0x00698197, 0x006981A9;
/// `std::operator==` 0x004C0DE0, `wstring::compare`]
#[test]
fn an_item_saves_an_empty_tag_where_its_tag_is_its_resref() {
    let cases = [
        Tag {
            case: "the tag equal to the resref",
            tag: "gen00fl_alistair",
            resref: "gen00fl_alistair",
            written: "",
        },
        Tag {
            case: "another tag",
            tag: "alistair",
            resref: "gen00fl_alistair",
            written: "alistair",
        },
        Tag {
            case: "a tag that differs only in case",
            tag: "GEN00FL_Alistair",
            resref: "gen00fl_alistair",
            written: "GEN00FL_Alistair",
        },
    ];
    for Tag {
        case,
        tag,
        resref,
        written,
    } in cases
    {
        assert_eq!(tag_of(tag, resref), written, "{case}");
    }
}

/// Four slots holding two runes with an empty slot before each, and the names written for them.
fn gapped(a: u32, b: u32) -> Vec<u32> {
    vec![OBJECT_INVALID, a, OBJECT_INVALID, b]
}

const GAPPED_NAMES: &[&str] = &["", "gen_im_rune_a", "", "gen_im_rune_b"];

/// A case of the rune templates an item saves: the slots (the ids of the two runes, a gone rune, or empty) and the
/// names written.
struct Subitems {
    case: &'static str,
    slots: fn(u32, u32) -> Vec<u32>,
    names: &'static [&'static str],
}

impl Subitems {
    const fn new(case: &'static str, slots: fn(u32, u32) -> Vec<u32>, names: &'static [&'static str]) -> Self {
        Self { case, slots, names }
    }
}

/// When an item with runes is saved, the item shall write one template name per slot in slot order, blank for an empty
/// slot or a gone rune, and none where every slot is empty. [`CCItem::SaveToStruct` 0x00754020 at 0x007541C2 to
/// 0x007541E9, 0x007541EB, 0x007541FB, 0x0075424A, 0x00754248]
#[test]
fn an_item_saves_its_runes_templates_slot_by_slot_or_none_where_all_are_empty() {
    let cases = [
        Subitems::new("every slot empty", |_, _| vec![OBJECT_INVALID; 3], &[]),
        Subitems::new("no slot", |_, _| vec![], &[]),
        Subitems::new("a name per slot", gapped, GAPPED_NAMES),
        Subitems::new("a rune that is gone", |_, _| vec![OBJECT_INVALID, ABSENT_ID], &["", ""]),
    ];
    let mut world = World::default();
    let rune = |w: &mut World, resref| w.add(ObjectType::Item, "rune", resref, OBJECT_INVALID, Vec3::ZERO);
    let (a, b) = (rune(&mut world, "gen_im_rune_a"), rune(&mut world, "gen_im_rune_b"));
    for Subitems { case, slots, names } in cases {
        assert_eq!(saved_subitems(&world, &slots(a, b)), names, "{case}");
    }
}

/// A case of the visual ids an item saves: the ids it holds, the properties it has and the list written.
struct VfxIds {
    case: &'static str,
    held: &'static [i32],
    properties: usize,
    written: &'static [i32],
}

impl VfxIds {
    const fn new(case: &'static str, held: &'static [i32], properties: usize, written: &'static [i32]) -> Self {
        Self {
            case,
            held,
            properties,
            written,
        }
    }
}

/// When an item is saved, the item shall write one visual id for each property, -1 for a property that put no visual
/// on, a longer list cut. [`CCItem:: SaveToStruct` 0x00754020 at 0x0075433E, 0x00754419; `SetPropertyVfxId` 0x007536C0]
#[test]
fn an_item_saves_one_visual_id_for_each_property_minus_one_for_none() {
    let cases = [
        VfxIds::new("none held", &[], 3, &[-1, -1, -1]),
        VfxIds::new("one held", &[41], 3, &[41, -1, -1]),
        VfxIds::new("as many as the properties", &[41, 42], 2, &[41, 42]),
        VfxIds::new("more than the properties", &[7, 8, 9], 2, &[7, 8]),
        VfxIds::new("no properties", &[], 0, &[]),
    ];
    for VfxIds {
        case,
        held,
        properties,
        written,
    } in cases
    {
        assert_eq!(saved_property_vfx(held, properties), written, "{case}");
    }
}

/// Who owns the list a saved item is loaded into.
#[derive(Clone, Copy, Debug)]
enum Owner {
    Party,
    Chest,
}

/// When a save puts an item back, the party's inventory or a placeable shall immediately hold it with no
/// INVENTORY_ADDED queued, and the placeable one added once the load is over. [`CCParty::Load` 0x00637D50 at 0x00637F4A
/// to 0x00637F7A; `CCPlaceable::LoadFromAreaInstance` 0x0074EFE0 at 0x0074F11C, 0x0074F1A3, 0x0074F1B6;
/// `ItemLocation::LoadItemList` 0x007626C0 under the flags 0x40]
#[test]
fn an_item_loaded_from_a_save_enters_its_owner_quietly() {
    for owner in [Owner::Party, Owner::Chest] {
        let mut b = bench();
        let (party, chest) = (b.w.party(), placeable(&mut b, "chest"));
        let to = match owner {
            Owner::Party => party,
            Owner::Chest => chest,
        };
        let later = b.item_of(LONGSWORD);
        b.data(later).ability = crate::game::items::can_use::NO_ITEM_ABILITY;
        b.w.truncate_queue(0);
        let loaded = restored(&mut b, to, &saved("gen_im_potion"));
        let held = match owner {
            Owner::Party => b.w.pack_of(party),
            Owner::Chest => chest,
        };
        assert!(b.w.holdings(held).unwrap().inventory.contains(&loaded), "{owner:?}");
        assert!(queued_added(&b).is_empty(), "{owner:?}");
        if let Owner::Chest = owner {
            assert!(b.with(|f| crate::game::items::inventory::add_item(&mut f.game, later, chest)));
            assert_eq!(queued_added(&b), [(chest, later)]);
        }
    }
}

/// When a save that lacks the item's material puts an item back, the item shall immediately hold the saved cost, no
/// newly-acquired mark and no store mark. [`ItemLocation::LoadItemList` 0x007626C0 under the flags 0x40;
/// `CCItem::LoadFromStruct` 0x00758340 at 0x007586DA]
#[test]
fn a_loaded_item_is_put_back_silently_with_its_saved_cost() {
    const SAVED_COST: i32 = 77;
    let mut b = bench();
    let hero = b.w.hero();
    let item = restored(
        &mut b,
        hero,
        &SavedItem {
            tag: "sword".into(),
            value: SAVED_COST,
            ..saved("sword")
        },
    );
    let data = b.data(item).clone();
    assert!(!data.newly_acquired);
    assert_eq!((data.store_mark, data.value), (StoreMark::Unmarked, SAVED_COST));
    assert!(queued_added(&b).is_empty());
    assert!(b.w.backpack(hero).contains(&item));
}

/// A case of a saved party inventory: the backpack's items, the plot items' and the tags the party's pack holds after.
struct Packed {
    case: &'static str,
    backpack: &'static [&'static str],
    plot: &'static [&'static str],
    pack: &'static [&'static str],
}

impl Packed {
    const fn new(
        case: &'static str,
        backpack: &'static [&'static str],
        plot: &'static [&'static str],
        pack: &'static [&'static str],
    ) -> Self {
        Self {
            case,
            backpack,
            plot,
            pack,
        }
    }
}

/// When the party's inventory is loaded, the inventory shall immediately put each item of the backpack's list into the
/// party's pack in the list's order, then each of the plot items' list. [`Inventory::Load` 0x00740790 at 0x007407CC,
/// 0x007407DE]
#[test]
fn the_partys_inventory_is_loaded_backpack_first_then_plot_items() {
    let cases = [
        Packed::new("the backpack in its order", &["a", "b", "c"], &[], &["a", "b", "c"]),
        Packed::new("plot items after", &["a", "b"], &["p", "q"], &["a", "b", "p", "q"]),
    ];
    for Packed {
        case,
        backpack,
        plot,
        pack,
    } in cases
    {
        let mut b = bench();
        let party = b.w.party();
        let backpack: Vec<SavedItem> = backpack.iter().map(|t| potion(t)).collect();
        let plot: Vec<SavedItem> = plot
            .iter()
            .map(|t| SavedItem {
                plot: true,
                ..potion(t)
            })
            .collect();
        let list = SavedInventory {
            backpack: Some(&backpack),
            plot_items: Some(&plot),
            ..SavedInventory::default()
        };
        b.with(|f| crate::game::items::saved::inventory_load(&mut f.game, party, &list));
        let held = b.w.holdings(b.w.pack_of(party)).unwrap().inventory.clone();
        let tags: Vec<String> = held.iter().map(|&i| b.w.get(i).unwrap().tag.clone()).collect();
        assert_eq!(tags, pack, "{case}");
    }
}

/// When the party's inventory is loaded, the inventory shall immediately hold the saved money as its total, without the
/// change byte only `Money::Add` and `Subtract` set. [`Inventory::Load` 0x00740790 at 0x007407F0; `Money::Load`
/// 0x007CA0C0 at 0x007CA0FA]
#[test]
fn the_partys_inventory_load_sets_the_purse_without_marking_it_changed() {
    const SAVED_MONEY: i32 = 1234;
    let mut b = bench();
    let party = b.w.party();
    b.w.set_money(party, 7);
    assert!(crate::game::party::member_gui_stats::take_money_changed(
        &mut b.w, party
    ));
    let list = SavedInventory {
        money: SAVED_MONEY,
        ..SavedInventory::default()
    };
    b.with(|f| crate::game::items::saved::inventory_load(&mut f.game, party, &list));
    assert_eq!(b.w.money(party), SAVED_MONEY);
    assert!(!crate::game::party::member_gui_stats::take_money_changed(
        &mut b.w, party
    ));
}

/// When the party's inventory is loaded, the inventory shall immediately hold the saved MaxItems as its limit, 0
/// included, and a record without it leave the limit. [`Inventory::Load` 0x00740790; `Backpack::Load` 0x0080D160;
/// `ListItemLocation::LoadItemList` 0x007CA990 at 0x007CA9C6]
#[test]
fn the_partys_inventory_load_sets_the_limit_to_the_saved_max_items() {
    let mut b = bench();
    let party = b.w.party();
    for (case, saved, limit) in [
        ("a saved limit", Some(125), 125),
        ("no saved limit", None, 125),
        ("a saved limit of 0", Some(0), 0),
    ] {
        let list = SavedInventory {
            max_items: saved,
            ..SavedInventory::default()
        };
        b.with(|f| crate::game::items::saved::inventory_load(&mut f.game, party, &list));
        assert_eq!(b.w.max_slots(party), limit, "{case}");
    }
}

/// A case of the recipes a saved inventory carries: the ones known before, the saved list (none where the save has not
/// the field) and the known after.
struct Recipes {
    case: &'static str,
    known: &'static [i32],
    saved: Option<&'static [i32]>,
    after: &'static [i32],
}

impl Recipes {
    const fn new(
        case: &'static str,
        known: &'static [i32],
        saved: Option<&'static [i32]>,
        after: &'static [i32],
    ) -> Self {
        Self {
            case,
            known,
            saved,
            after,
        }
    }
}

/// When the party's inventory is loaded with a recipe list, the inventory shall immediately know the saved recipes in
/// order, each once, the known ones cleared first. [`Inventory::Load` 0x00740790 at 0x00740800, 0x0074082C, 0x00740835,
/// 0x0074086D, 0x0074087E]
#[test]
fn the_partys_inventory_load_replaces_the_known_recipes_with_the_saved_list() {
    let cases = [
        Recipes::new("the saved list replaces", &[9, 4], Some(&[3, 5, 1]), &[3, 5, 1]),
        Recipes::new("a repeated id, once", &[], Some(&[3, 5, 3, 1, 5]), &[3, 5, 1]),
        Recipes::new("no list leaves them", &[9, 4], None, &[9, 4]),
        Recipes::new("an empty list clears them", &[9], Some(&[]), &[]),
    ];
    for Recipes {
        case,
        known,
        saved,
        after,
    } in cases
    {
        let mut b = bench();
        let party = b.w.party();
        *b.w.party_recipes_mut() = known.to_vec();
        let list = SavedInventory {
            recipes: saved,
            ..SavedInventory::default()
        };
        b.with(|f| crate::game::items::saved::inventory_load(&mut f.game, party, &list));
        assert_eq!(b.w.party_recipes(), after, "{case}");
    }
}

/// LoadFromStruct (0x00758340) reads the unsigned damage byte only if present.
#[test]
fn saved_damage_overrides_the_template_only_when_present() {
    let mut b = bench();
    let c = b.stranger();
    b.data.items.get_mut("bare").unwrap().damaged = 2;
    for (damaged, expected) in [(None, 2), (Some(0), 0), (Some(255), 255)] {
        let id = restored(
            &mut b,
            c,
            &SavedItem {
                damaged,
                ..saved("bare")
            },
        );
        assert_eq!(b.data(id).damaged, expected);
    }
}

/// The flags a restored item holds: droppable, stealable, damaged, irremovable, indestructible, infinite.
type Flags = [bool; 6];

/// When a save puts an item back, the item shall hold the saved droppable, stealable, damaged, irremovable,
/// indestructible and infinite flags, each as true or false, over the template's. [`CCItem::LoadFromStruct` 0x00758340
/// at 0x00758455, 0x007587CF]
#[test]
fn a_loaded_item_holds_the_saved_flags_over_the_templates() {
    let mut b = bench();
    b.data.items.insert(
        "ring".into(),
        ItemTemplate {
            damaged: 1,
            ..b.data.items["bare"].clone()
        },
    );
    let c = b.stranger();
    for on in [true, false] {
        let item = SavedItem {
            droppable: on,
            stealable: on,
            damaged: Some(u8::from(on)),
            irremovable: on,
            indestructible: on,
            props: ItemProps {
                infinite: on,
                ..ItemProps::default()
            },
            ..saved("ring")
        };
        let id = restored(&mut b, c, &item);
        let d = b.data(id);
        let flags: Flags = [
            d.droppable,
            d.stealable,
            d.damaged != 0,
            d.irremovable,
            d.indestructible,
            d.props.infinite,
        ];
        assert_eq!(flags, [on; 6], "saved {on}");
    }
}

/// When a save puts an item back, the item shall hold the saved stack, recipe and cost over the template's, the cost as
/// saved where the save lacks the item's material. [`CCItem::LoadFromStruct` 0x00758340 at 0x0075841D, 0x0075867D,
/// 0x007586DA]
#[test]
fn a_loaded_item_holds_the_saved_stack_recipe_and_cost() {
    let mut b = bench();
    b.data.items.insert(
        "plan".into(),
        ItemTemplate {
            cost: 100,
            crafting_recipe: 11,
            stack: 3,
            ..b.data.items["bare"].clone()
        },
    );
    let c = b.stranger();
    let item = SavedItem {
        stack: 34,
        value: 1320,
        props: ItemProps {
            crafting_recipe: 4,
            ..ItemProps::default()
        },
        ..saved("plan")
    };
    let id = restored(&mut b, c, &item);
    let d = b.data(id);
    assert_eq!((d.stack, d.props.crafting_recipe, d.value), (34, 4, 1320));
}

/// A case of a saved base cost: the saved field, where the save has it, and the base cost the item holds (the
/// template's where it is absent).
struct BaseCost {
    case: &'static str,
    saved: Option<i32>,
    held: i32,
}

/// When a save puts an item back, the item shall hold the saved base cost wherever the save has the field, 0 included,
/// and else the template's. [`CCItem:: LoadFromStruct` 0x00758340 reading BaseCost 0x3FD]
#[test]
fn a_loaded_item_holds_a_saved_base_cost_over_the_templates_zero_included() {
    const TEMPLATE_COST: i32 = 25;
    let cases = [
        BaseCost {
            case: "the field absent",
            saved: None,
            held: TEMPLATE_COST,
        },
        BaseCost {
            case: "a saved zero",
            saved: Some(0),
            held: 0,
        },
        BaseCost {
            case: "a saved cost",
            saved: Some(7),
            held: 7,
        },
    ];
    let mut b = bench();
    let c = b.stranger();
    for BaseCost {
        case,
        saved: field,
        held,
    } in cases
    {
        let item = SavedItem {
            base_cost: field,
            ..saved("plain")
        };
        let id = restored(&mut b, c, &item);
        assert_eq!(b.data(id).base_cost, held, "{case}");
    }
}

/// A case of a saved heraldry byte: the field where the save has it, and the heraldry held (the template's 3 where it
/// is absent).
struct Heraldry {
    case: &'static str,
    saved: Option<i32>,
    held: i32,
}

/// When a save puts an item back, the item shall hold the saved heraldry byte where the save has it and the template's
/// otherwise. [`CCItem::LoadFromStruct` 0x00758340 reading field 0x3F6D into +0x46C]
#[test]
fn a_loaded_item_holds_the_saved_heraldry_byte_where_the_save_has_it() {
    const TEMPLATE_HERALDRY: i32 = 3;
    let cases = [
        Heraldry {
            case: "a saved byte",
            saved: Some(7),
            held: 7,
        },
        Heraldry {
            case: "no field",
            saved: None,
            held: TEMPLATE_HERALDRY,
        },
    ];
    let mut b = bench();
    b.data.items.insert(
        "ring".into(),
        ItemTemplate {
            heraldry: TEMPLATE_HERALDRY,
            ..b.data.items["bare"].clone()
        },
    );
    let c = b.stranger();
    for Heraldry {
        case,
        saved: field,
        held,
    } in cases
    {
        let id = restored(
            &mut b,
            c,
            &SavedItem {
                heraldry: field,
                ..saved("ring")
            },
        );
        assert_eq!(b.data(id).heraldry, held, "{case}");
    }
}

/// When a save puts an item back, the item shall hold the saved ability as it is, 0 and a negative one included, over
/// the template's. [`CCItem::LoadFromStruct` 0x00758340 at 0x00758489 to 0x00758491 (SetItemAbilityId)]
#[test]
fn a_loaded_item_holds_the_saved_ability_as_it_is() {
    let mut b = bench();
    b.data.items.insert(
        "ring".into(),
        ItemTemplate {
            ability: 300,
            ..b.data.items["bare"].clone()
        },
    );
    let c = b.stranger();
    for ability in [7, 0, -1] {
        let id = restored(
            &mut b,
            c,
            &SavedItem {
                ability,
                ..saved("ring")
            },
        );
        assert_eq!(b.data(id).ability, ability);
    }
}

/// When a save puts an item back, the item shall hold the saved property lists with each property's visual id and the
/// shown on-hit property, a repeated id refused. [`CCItem::LoadFromStruct` 0x00758340 through `AddProperty` 0x00756800
/// and at 0x007585E9 to 0x00758651]
#[test]
fn a_loaded_items_property_lists_and_visuals_are_restored_together() {
    let mut b = bench();
    b.data.items.insert(
        "ring".into(),
        ItemTemplate {
            properties: vec![(1002, 2)],
            ..b.data.items["bare"].clone()
        },
    );
    let c = b.stranger();
    let item = SavedItem {
        props: ItemProps {
            properties: vec![10, 11, 10],
            powers: vec![1, 2, 3],
            property_effects: vec![5, 6, 7],
            ..ItemProps::default()
        },
        has_property_lists: true,
        property_vfx: vec![50, 60, 70],
        current_vfx: Some(11),
        current_vfx_power: Some(2),
        ..saved("ring")
    };
    let id = restored(&mut b, c, &item);
    let i = b.data(id).clone();
    assert_eq!(
        (i.props.properties, i.props.property_effects, i.property_vfx.effects),
        (vec![10, 11], vec![5, 6], vec![50, 60])
    );
    assert_eq!((i.property_vfx.current, i.property_vfx.power), (11, 2));
    let bare = restored(&mut b, c, &saved("ring"));
    assert_eq!(
        b.data(bare).props.properties,
        [1002],
        "missing list fields leave the template properties intact"
    );
    let lacking = ItemData::of(&b.data.items["ring"]);
    assert_eq!(
        (b.data(bare).property_vfx.current, b.data(bare).property_vfx.power),
        (lacking.property_vfx.current, lacking.property_vfx.power),
        "a save without the shown property leaves the template load's"
    );
}

/// When a save puts an item back with runes, the item shall hold each saved rune made from its template in its slot,
/// the slots sized by the saved material first. [`CCItem::LoadFromStruct` 0x00758340 at 0x00758778, 0x0075880C,
/// 0x00758877, 0x00758880, 0x007588E8, 0x0075892C]
#[test]
fn a_loaded_item_holds_its_saved_runes_in_their_slots_after_its_material_sized_them() {
    let mut b = bench();
    b.data.ints.insert((BITM_BASE, "runecount".into(), LONGSWORD), 0);
    b.data.ints.insert((materialrules::ID, "runecount".into(), 2), 2);
    let mut locals = Locals::default();
    locals.ints.insert(RUNE_ENABLED.into(), 1);
    b.data.items.insert(
        "blade".into(),
        ItemTemplate {
            material: LEATHER,
            locals,
            ..b.data.items["bare"].clone()
        },
    );
    b.data.items.insert(
        "gem".into(),
        ItemTemplate {
            tag: "gem".into(),
            ..b.data.items["bare"].clone()
        },
    );
    let c = b.stranger();
    let item = |material, subitems: &[&str]| SavedItem {
        material: Some(material),
        subitems: subitems.iter().map(ToString::to_string).collect(),
        ..saved("blade")
    };
    let id = restored(&mut b, c, &item(LEATHER, &["gem"]));
    let runes = b.data(id).runes.clone();
    assert_eq!(
        (runes.len(), runes[1]),
        (2, OBJECT_INVALID),
        "material 60 gives two slots, one rune fills the first"
    );
    assert_eq!(b.w.get(runes[0]).unwrap().resref, "gem");
    let id = restored(&mut b, c, &item(82, &["", "gem"]));
    let runes = b.data(id).runes.clone();
    assert_eq!(
        (runes.len(), runes[0]),
        (2, OBJECT_INVALID),
        "no slots at material 82, then the list grows them"
    );
    assert_eq!(b.w.get(runes[1]).unwrap().resref, "gem");
}

#[test]
fn empty_saved_lists_clear_template_properties_before_repricing() {
    let mut b = bench();
    b.data
        .ints
        .insert((crate::tables::itemprps::ID, "basecost".into(), 6113), 6000);
    b.data.items.insert(
        "rune".into(),
        ItemTemplate {
            cost: 7500,
            on_hit: (6113, 2),
            ..b.data.items["bare"].clone()
        },
    );
    let c = b.stranger();
    let item = SavedItem {
        material: Some(0),
        has_property_lists: true,
        ..saved("rune")
    };
    let id = restored(&mut b, c, &item);
    let rune = b.data(id);
    assert!(rune.props.properties.is_empty() && rune.props.powers.is_empty());
    assert!(rune.props.property_effects.is_empty() && rune.property_vfx.effects.is_empty());
    assert_eq!(rune.value, 7500);

    let old = SavedItem {
        has_property_lists: false,
        ..item
    };
    let id = restored(&mut b, c, &old);
    assert_eq!(b.data(id).props.properties, [6113]);
    assert_eq!(b.data(id).value, 19500);
}

/// Improvement over the exe. A load reprices the item with all its runes exactly once.
/// Without a saved material, the recorded cost already covers the whole item.
#[test]
fn a_loaded_item_includes_its_runes_when_recalculating_cost() {
    const SAVED_COST: i32 = 999;
    const GEM_COST: i32 = 10;
    let mut b = bench();
    b.data.items.insert(
        "gem".into(),
        ItemTemplate {
            tag: "gem".into(),
            cost: GEM_COST,
            ..b.data.items["plain"].clone()
        },
    );
    let c = b.stranger();
    let item = SavedItem {
        value: SAVED_COST,
        material: Some(PLAIN_MATERIAL),
        subitems: vec!["gem".into()],
        ..saved("plain")
    };
    let id = restored(&mut b, c, &item);
    let rune = b.data(id).runes[0];
    assert_eq!(
        b.data(rune).value,
        (GEM_COST as f32 * PLAIN_MULTIPLIER) as i32,
        "the rune has a worth of its own"
    );
    let rune_value = b.data(rune).value;
    assert_eq!(b.data(id).value, PLAIN_VALUE + rune_value);

    let old = SavedItem { material: None, ..item };
    let id = restored(&mut b, c, &old);
    assert_eq!(b.data(id).value, SAVED_COST);
}

/// When a save puts an item back, the item shall hold the save's material, the material 0 like any other, and the
/// save's stack size as it is, neither raised nor clamped. [`CCItem::LoadFromStruct` 0x00758340: `SetStackSize` with
/// the raw ItemStackSize, `SetMaterialType` at 0x00758778]
#[test]
fn a_loaded_item_holds_the_saved_material_and_stack_size_as_they_are() {
    let mut b = bench();
    let c = b.stranger();
    let item = SavedItem {
        material: Some(0),
        stack: 0,
        ..saved("plain")
    };
    let id = restored(&mut b, c, &item);
    assert_eq!((b.data(id).material, b.data(id).stack), (0, 0));
}

/// When a save puts a stackable item back into a list, the list shall take it onto a stack of its kind that has room
/// for all of it, and hold an item no stack takes as an item of its own. [`ItemLocation::LoadItemList` 0x007626C0 under
/// the flags 0x40; `ItemLocation::Add` 0x00762240's walk of the list; `CCItem::MergeStack` 0x00755D10]
#[test]
fn a_loaded_stackable_item_joins_a_stack_of_its_kind_that_has_room() {
    let mut b = bench();
    let c = b.stranger();
    let quiver = |stack| SavedItem {
        stack,
        ..saved("quiver")
    };
    let first = restored(&mut b, c, &quiver(20));
    let donor = restored(&mut b, c, &quiver(30));
    assert_eq!(b.w.backpack(c), [first]);
    assert_eq!(b.stack(first), 50);
    assert_eq!(b.owner(donor), OBJECT_INVALID, "still an object, outside the pack");
    assert_eq!(destroy::due_at(&b.w, donor), Some(b.w.world_ms()));
    assert!(b.w.next_due_to().is_none(), "the destroy runs without a script event");
    assert!(b.w.get(donor).is_none());
    assert_eq!(b.stack(first), 50);
    restored(&mut b, c, &saved("plain"));
    assert_eq!(b.w.backpack(c).len(), 2, "a sword stacks on nothing");
}

/// A partial `MergeStack` leaves the excess on the arriving item. Only a complete merge requests its destruction
/// (`ItemLocation::Add` 0x00762240).
#[test]
fn a_loaded_stackable_item_keeps_its_unmerged_remainder_in_the_pack() {
    let mut b = bench();
    let c = b.stranger();
    let first = restored(&mut b, c, &saved("quiver"));
    let full = SavedItem {
        stack: STACK_SIZE,
        ..saved("quiver")
    };
    let second = restored(&mut b, c, &full);
    assert_eq!(b.w.backpack(c), [first, second]);
    assert_eq!((b.stack(first), b.stack(second)), (STACK_SIZE, 1));
    assert_eq!(destroy::due_at(&b.w, second), None);
}

/// When a save puts an item back, the item shall be the object of its saved id under its saved tag, with the saved plot
/// flag and script variables. [`CCItem::LoadFromStruct` 0x00758340 at 0x0075838F (`CCObject::LoadFromStruct`
/// 0x00698ED0, the plot byte 0x3F7A) and 0x00758991 (`SetNamedSlot` 0x00602650)]
#[test]
fn a_loaded_item_is_the_object_of_its_saved_id_under_its_saved_tag() {
    const SAVED_ID: u32 = 0x00A0_0001;
    let mut b = bench();
    b.data.items.insert(
        "ring".into(),
        ItemTemplate {
            tag: "ring_tag".into(),
            ..b.data.items["bare"].clone()
        },
    );
    let c = b.stranger();
    let mut locals = Locals::default();
    locals.ints.insert("COUNTER".into(), 5);
    let item = SavedItem {
        id: SAVED_ID,
        tag: "kept".into(),
        plot: true,
        locals,
        ..saved("ring")
    };
    let id = restored(&mut b, c, &item);
    assert_eq!(id, SAVED_ID);
    let o = b.w.get(id).unwrap();
    let locals = &b.w.script_state(id).unwrap().locals;
    assert_eq!((&*o.tag, locals.ints.get("COUNTER").copied()), ("kept", Some(5)));
    assert!(b.w.item(id).unwrap().plot);
    assert!(b.w.standing(id).unwrap().protection.plot);
}

/// When an item's saved template of the exact name cannot be read, the load shall make no item: neither a shorter
/// name's template nor a placeholder. [`ItemLocation::LoadItemList` 0x007626C0 deletes the item when
/// `CCItem::LoadTemplate` 0x00755820 fails]
#[test]
fn a_saved_item_whose_template_cannot_be_read_is_not_made() {
    let mut b = bench();
    let owner = b.stranger();
    let ids = ["bare_missing", "missing"].map(|name| {
        b.with(|f| crate::game::items::saved::restore_item(&mut f.game, owner, &saved(name), Holding::Pack))
    });
    assert_eq!(ids, [None, None]);
}

#[test]
fn audit_save_item_lookup_reuses_a_live_saved_id() {
    // ItemLocation::LoadItemList 0x007626C0 uses GetItemById before creating an item.
    let mut b = bench();
    let first = b.stranger();
    let second = b.stranger();
    let id = restored(&mut b, first, &saved("plain"));
    let entry = SavedItem { id, ..saved("plain") };
    assert_eq!(restored(&mut b, second, &entry), id);
}

#[test]
fn audit_save_inventory_replaces_existing_backpack() {
    // Inventory::Load 0x00740790 -> ItemLocation::LoadItemList 0x007626C0
    // destroys every old item before reading the new, present list.
    let mut b = bench();
    let party = b.w.party();
    let old = restored(&mut b, party, &saved("plain"));
    let backpack = [saved("bare")];
    b.with(|f| {
        crate::game::items::saved::inventory_load(
            &mut f.game,
            party,
            &SavedInventory {
                backpack: Some(&backpack),
                ..Default::default()
            },
        );
    });
    assert_eq!((b.w.backpack(party).len(), b.w.get(old).is_some()), (1, false));
}

#[test]
fn restore_item_normalizes_sentinel_and_out_of_range_weapon_sets_to_active() {
    // Equipment::AddAt (0x00797AA0): set < 0 or set >= SETS maps to activeWeaponSet.
    for set in [-1, 99] {
        let mut b = bench();
        let owner = b.stranger();
        let id = b
            .with(|f| {
                crate::game::items::saved::restore_item(
                    &mut f.game,
                    owner,
                    &saved("plain"),
                    Holding::Slot { slot: MAIN, set },
                )
            })
            .unwrap();
        let h = b.w.holdings(owner).unwrap();
        assert_eq!(h.equipped.get(&MAIN), Some(&id), "set {set}");
        assert!(h.weapon_sets.is_empty(), "set {set}: no ghost weapon_sets entry");
    }
}

#[test]
fn set_plot_keeps_item_data_and_standing_plot_flag_in_sync() {
    use crate::game::items::loot::COPPER;
    use crate::scripting::commands::names::{IS_PLOT, SET_PLOT};

    let mut b = bench();
    let hero = b.w.hero();
    let party = b.w.party();
    let coin = b.loose("bare");
    b.w.item_mut(coin).unwrap().base_item = COPPER;
    b.w.item_mut(coin).unwrap().stack = 25;

    // SetPlot(coin, TRUE) updates Standing::protection.plot and ItemData::plot so party add keeps it as a plot item.
    b.call(hero, SET_PLOT, &[O(coin), I(1)]);
    assert_eq!(b.call(hero, IS_PLOT, &[O(coin)]), [I(1)]);
    assert!(b.w.item(coin).unwrap().plot);
    assert!(b.w.standing(coin).unwrap().protection.plot);
    assert!(b.with(|f| crate::game::items::inventory::move_into(&mut f.game, coin, hero)));
    assert!(b.w.get(coin).is_some(), "plot copper is kept as an item");
    assert_eq!(b.w.party_plot_items(), [coin]);
    assert_eq!(b.w.money(party), 0);

    // Clearing via SetPlot(coin, FALSE) updates both fields and moves it out of plot items.
    b.call(hero, SET_PLOT, &[O(coin), I(0)]);
    assert_eq!(b.call(hero, IS_PLOT, &[O(coin)]), [I(0)]);
    assert!(!b.w.item(coin).unwrap().plot);
    assert!(!b.w.standing(coin).unwrap().protection.plot);
    assert!(b.w.party_plot_items().is_empty());
}
