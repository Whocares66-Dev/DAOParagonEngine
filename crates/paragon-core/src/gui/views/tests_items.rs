use super::super::ItemView;

fn attribute_item() -> ItemView {
    ItemView {
        id: 7,
        tag: "gen_im_wep_swd".into(),
        name: "Sword".into(),
        description: "Sharp.".into(),
        icon: "icon_sword".into(),
        base_item: 1,
        slots: 3,
        stack: 2,
        ability: 10,
        cost: 50,
        store_flag: 1,
        damaged: true,
        rune_mask: 12,
        runes: vec![None, None],
        newly_acquired: true,
        irremovable: false,
        indestructible: true,
        ..Default::default()
    }
}

/// bitm_base (table 6) with one sized base item: InvSlotWidth 2 and InvSlotHeight 3 at row 1, nothing else.
const SIZED_BASE: crate::test_support::Tables = crate::test_support::Tables {
    ints: &[(6, "InvSlotWidth", 1, 2), (6, "InvSlotHeight", 1, 3)],
    ..crate::test_support::Tables::NONE
};

/// `CCItem::RegisterDataTree` (0x007546F0): SizeX and SizeY are `CItem::GetInventorySize` (0x00A66570, the call at
/// 0x0075473A) of the base item, stored at 0x00754771 and 0x00754787: the row's width and height, -1 each where
/// bitm_base lacks the row.
#[test]
fn register_data_tree_0x007546f0_sizes_are_the_base_items_inventory_size() {
    let sized = ItemView {
        size: crate::game::items::get_inventory_size(&SIZED_BASE, 1),
        ..attribute_item()
    };
    assert_eq!(sized.field(&["SizeX"]).as_deref(), Some("2"));
    assert_eq!(sized.field(&["SizeY"]).as_deref(), Some("3"));
    let rowless = ItemView {
        size: crate::game::items::get_inventory_size(&SIZED_BASE, 9),
        ..attribute_item()
    };
    assert_eq!(rowless.field(&["SizeX"]).as_deref(), Some("-1"));
    assert_eq!(rowless.field(&["SizeY"]).as_deref(), Some("-1"));
}

/// 0x00754C48: AbilityID is the attribute +0x660 as the item holds it: `NO_ITEM_ABILITY` for none, and 0 or any
/// other value as it is, not turned into 200000.
#[test]
fn register_data_tree_0x007546f0_ability_id_is_the_items_own() {
    for ability in [crate::game::items::can_use::NO_ITEM_ABILITY, 0, 10, -3] {
        let item = ItemView {
            ability,
            ..attribute_item()
        };
        assert_eq!(item.field(&["AbilityID"]), Some(ability.to_string()));
    }
}

/// `CCItem::RegisterDataTree` (0x007546F0) names these members, each reading the item's own value:
/// MaterialProgression (+0x50C, 0x00754914) and StackingGroupID (+0x600, 0x00754BE1); BaseItemID (from +0x464,
/// 0x0075473F), MaterialType (+0x4FC, 0x007548AD) and EquippableSlots (0x007547B3, registered at 0x00754B17);
/// RuneSlotMask (+0x4D8, registered at 0x00754FE7), the mask the view was given from bitm_base's RuneSlots
/// (0x007547D6); the flags read 0 or 1 and the numbers as they are: Damaged, Unique, NewlyAcquired, Irremovable,
/// Indestructible, InfiniteStock, DefaultAmmo (0x00754DE4 to 0x00755183), StackSize, Cost, StoreFlag, RecipeID;
/// Description (+0x51C, 0x0075497B) and Icon (+0x570, set from the icon string +0x48C at 0x0075479F and registered
/// at 0x00754AB0), the item's description and its icon's name.
#[test]
fn register_data_tree_0x007546f0_scalar_members_read_as_the_item_holds_them() {
    let item = ItemView {
        material: 8,
        material_progress: 4,
        stacking_group: 17,
        unique: true,
        infinite: false,
        default_ammo: true,
        recipe: 33,
        ..attribute_item()
    };
    for (member, value) in [
        ("MaterialProgression", "4"),
        ("StackingGroupID", "17"),
        ("BaseItemID", "1"),
        ("MaterialType", "8"),
        ("EquippableSlots", "3"),
        ("RuneSlotMask", "12"),
        ("Damaged", "1"),
        ("Unique", "1"),
        ("NewlyAcquired", "1"),
        ("Irremovable", "0"),
        ("Indestructible", "1"),
        ("InfiniteStock", "0"),
        ("DefaultAmmo", "1"),
        ("StackSize", "2"),
        ("Cost", "50"),
        ("StoreFlag", "1"),
        ("RecipeID", "33"),
        ("Description", "Sharp."),
        ("Icon", "icon_sword"),
    ] {
        assert_eq!(item.field(&[member]).as_deref(), Some(value), "{member}");
    }
}

/// Properties (+0x680, 0x00754EB2), PropertyPowers (+0x69C, 0x00754F19) and RuneSlots (+0x4BC, 0x00754F80) are
/// lists: a count, then each member by its index; an empty rune slot reads nothing.
#[test]
fn register_data_tree_0x007546f0_lists_read_by_index() {
    let item = ItemView {
        properties: vec![1003, 1010],
        powers: vec![2, 5],
        runes: vec![
            None,
            Some(ItemView {
                id: 40,
                ..Default::default()
            }),
        ],
        ..attribute_item()
    };
    assert_eq!(item.field(&["Properties"]).as_deref(), Some("2"));
    assert_eq!(item.field(&["Properties", "1"]).as_deref(), Some("1010"));
    assert_eq!(item.field(&["PropertyPowers", "0"]).as_deref(), Some("2"));
    assert_eq!(item.field(&["RuneSlots"]).as_deref(), Some("2"));
    assert_eq!(item.field(&["RuneSlots", "0"]), None);
    assert_eq!(item.field(&["RuneSlots", "1"]).as_deref(), Some("40"));
}

/// The registrations end with RecipeID (0x0075523C): the base item's Type and ShowMaterial, cached at 0x007547FF
/// and 0x00754822 under no name, and any other name are no members, nor is anything below a scalar member.
#[test]
fn register_data_tree_0x007546f0_names_no_other_member() {
    let item = attribute_item();
    for name in ["Type", "ShowMaterial", "Plot", "sizex", "Size"] {
        assert_eq!(item.field(&[name]), None, "{name}");
    }
    assert_eq!(item.field(&["SizeX", "0"]), None);
    assert_eq!(item.field(&[]), None);
}
