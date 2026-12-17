use crate::gui::panels::item_list::{ItemFilter, refresh};
use crate::gui::tree::{Tree, tests_support::tree};
use crate::gui::views::{ContainerView, ItemView, Slot, StoreView};

/// The backpack list `Refresh` (0x007FB570) makes of `items`, each entry built by `Entry::Entry` (0x007F8800). Only
/// GUIInventory's backpack view has a creature (`SetCreatureId` 0x007FBBF0 from 0x007319E0), so only its entries
/// hold an instance (`Refresh` 0x007FB9CB); the store's and the plot items' views have none (0x007FBA35).
#[test]
fn only_the_inventorys_backpack_view_shows_the_entrys_instance() {
    let mut tree = backpack(vec![stacked(5, 0), stacked(8, 0)]);
    tree.plot_items = vec![stacked(6, 0)];
    tree.backpack_instances = vec![Some(Slot {
        ability: 7,
        status: 1,
        ..Slot::default()
    })];
    assert_eq!(
        tree.get("GUIInventory.PartyBackpackView.0.AbilityInstance").as_deref(),
        Some("7")
    );
    assert_eq!(
        tree.get("GUIInventory.PartyBackpackView.0.AbilityInstance.Status")
            .as_deref(),
        Some("1")
    );
    assert_eq!(
        tree.get("GUIInventory.PartyBackpackView.1.AbilityInstance").as_deref(),
        Some("0")
    );
    assert_eq!(
        tree.get("GUIInventory.PartyBackpackView.1.AbilityInstance.Status"),
        None
    );
    assert_eq!(
        tree.get("GUIInventory.PartyPlotItemsView.0.AbilityInstance").as_deref(),
        Some("0")
    );
    assert_eq!(
        tree.get("GUIInventory.PartyPlotItemsView.0.AbilityInstance.Status"),
        None
    );
    assert_eq!(
        tree.get("GUIStore.PartyBackpackView.0.AbilityInstance").as_deref(),
        Some("0")
    );
}

/// `GUIInventory::OnShow` (0x00731280) makes its backpack view over the backpack's location and its plot items'
/// view over the plot items' (0x007313A2): each view's entries and count are its own location's.
#[test]
fn the_plot_items_view_lists_the_plot_items_not_the_backpack() {
    let mut tree = backpack(vec![stacked(11, 0), stacked(12, 0)]);
    tree.plot_items = vec![stacked(21, 0)];
    assert_eq!(
        tree.get("GUIInventory.PartyPlotItemsView.0.Item.ID").as_deref(),
        Some("21")
    );
    assert_eq!(tree.get("GUIInventory.PartyPlotItemsView.1.Item.ID"), None);
    assert_eq!(tree.count("GUIInventory.PartyPlotItemsView"), 1);
    assert_eq!(tree.count("GUIInventory.PartyBackpackView"), 2);
}

fn backpack(items: Vec<ItemView>) -> Tree {
    Tree {
        backpack_items: refresh(items, ItemFilter::All, &[], 2, false),
        ..Tree::default()
    }
}

fn stacked(id: u32, group: i32) -> ItemView {
    ItemView {
        id,
        stacking_group: group,
        ..Default::default()
    }
}

/// `Entry::Entry` (0x007F8800) builds its `Item` member (+0x58, 0x0060C110) from the item it is given and
/// registers it under "Item" (0x007F88C2): the entry's `Item` path reads that item.
#[test]
fn an_entrys_item_is_the_item_it_was_built_for() {
    let tree = backpack(vec![stacked(11, 0)]);
    assert_eq!(
        tree.get("GUIInventory.PartyBackpackView.0.Item.ID").as_deref(),
        Some("11")
    );
    assert_eq!(tree.get("GUIStore.PartyBackpackView.0.Item.ID").as_deref(), Some("11"));
}

/// A store whose list is what `Refresh` (0x007FB570) makes of `items`.
fn store(items: Vec<ItemView>) -> Tree {
    Tree {
        store: Some(StoreView {
            items: refresh(items, ItemFilter::All, &[], 2, false),
            ..StoreView::default()
        }),
        ..Tree::default()
    }
}

/// Refresh 0x007FB570 walks newest first and folds equal stacking groups into their
/// newest entry. GetEntry 0x007F85C0 and GetEntryCount 0x007F89C0 expose those entries.
#[test]
fn store_indices_read_grouped_entries_in_order_and_stop_at_the_count() {
    for (tree, expected) in [
        (
            store(vec![stacked(11, 0), stacked(12, 3), stacked(13, 3), stacked(14, 0)]),
            &[("14", "1"), ("13", "2"), ("11", "1")][..],
        ),
        (store(vec![stacked(11, 0), stacked(12, 0)]), &[("12", "1"), ("11", "1")]),
        (store(Vec::new()), &[]),
        (Tree::default(), &[]),
    ] {
        assert_eq!(tree.count("GUIStore.StoreView"), expected.len());
        for (n, &(id, size)) in expected.iter().enumerate() {
            let path = format!("GUIStore.StoreView.{n}");
            assert_eq!(tree.get(&format!("{path}.Item.ID")).as_deref(), Some(id), "{path}");
            assert_eq!(tree.get(&format!("{path}.GroupSize")).as_deref(), Some(size), "{path}");
        }
        for n in [expected.len() as i32, 7, -1] {
            assert_eq!(tree.get(&format!("GUIStore.StoreView.{n}.Item.ID")), None);
            assert_eq!(tree.get(&format!("GUIStore.StoreView.{n}.GroupSize")), None);
        }
    }
}

/// Both backpack views expose the same entry counts and GroupSize (Entry 0x007F8800).
#[test]
fn backpack_views_count_groups_once_and_show_the_newest_item() {
    for (tree, expected) in [
        (
            backpack(vec![stacked(1, 7), stacked(2, 7), stacked(3, 7), stacked(4, 0)]),
            &[("4", "1"), ("3", "3")][..],
        ),
        (backpack(Vec::new()), &[]),
    ] {
        for root in ["GUIInventory.PartyBackpackView", "GUIStore.PartyBackpackView"] {
            assert_eq!(tree.count(root), expected.len(), "{root}");
            for (n, &(id, count)) in expected.iter().enumerate() {
                assert_eq!(tree.get(&format!("{root}.{n}.Item.ID")).as_deref(), Some(id), "{root}");
                assert_eq!(
                    tree.get(&format!("{root}.{n}.GroupSize")).as_deref(),
                    Some(count),
                    "{root}"
                );
            }
        }
    }
}

/// `Entry::Entry` (0x007F8800) builds its `AbilityInstance` member (+0x78, 0x00498650) from the 0 stored at
/// 0x007F8879: a null pointer, read as 0, which `Refresh` leaves null where it finds no instance.
#[test]
fn an_entrys_ability_instance_is_null_until_one_is_found() {
    let tree = backpack(vec![stacked(5, 0), stacked(6, 9)]);
    for n in 0..2 {
        assert_eq!(
            tree.get(&format!("GUIInventory.PartyBackpackView.{n}.AbilityInstance"))
                .as_deref(),
            Some("0")
        );
        assert_eq!(
            tree.get(&format!("GUIStore.PartyBackpackView.{n}.AbilityInstance"))
                .as_deref(),
            Some("0")
        );
    }
}

/// `Entry::Entry` (0x007F8800) registers exactly three members, Item, GroupSize and AbilityInstance (0x007F88AF,
/// 0x007F890D, 0x007F8969): any other name below an entry, or an entry past the list, finds nothing.
#[test]
fn an_entry_has_only_its_three_members() {
    let tree = backpack(vec![stacked(5, 0)]);
    assert_eq!(tree.get("GUIInventory.PartyBackpackView.0.Count"), None);
    assert_eq!(tree.get("GUIStore.PartyBackpackView.0.StackSize"), None);
    assert_eq!(tree.get("GUIInventory.PartyBackpackView.1.GroupSize"), None);
    assert_eq!(tree.get("GUIInventory.PartyBackpackView.1.AbilityInstance"), None);
}

/// `GUIInventory::OnShow` (0x00731280): ContainerHasPlotItems is the byte the show set, kept while the panel is up
/// even after its items change; with no container up it is the 0 written at 0x00731423.
#[test]
fn gui_inventory_on_show_0x00731280_container_has_plot_items_is_the_shows_byte() {
    let shown = |has_plot_items, plot| Tree {
        front_end: 2,
        container: Some(ContainerView {
            items: vec![crate::gui::views::ItemView {
                plot,
                ..Default::default()
            }],
            has_plot_items,
            ..Default::default()
        }),
        ..Default::default()
    };
    assert_eq!(
        shown(true, false).get("GUIInventory.ContainerHasPlotItems").as_deref(),
        Some("1")
    );
    assert_eq!(
        shown(false, true).get("GUIInventory.ContainerHasPlotItems").as_deref(),
        Some("0")
    );
    assert_eq!(
        Tree::default().get("GUIInventory.ContainerHasPlotItems").as_deref(),
        Some("0")
    );
}

#[test]
fn equipment_is_locked_by_the_scripts_switch_and_not_by_combat() {
    let mut t = tree();
    t.members[0].in_combat = true;
    assert_eq!(t.get("Party.Members.0.CanChangeEquipment").as_deref(), Some("1"));
    assert_eq!(t.get("Party.Members.0.InCombat").as_deref(), Some("1"));
    t.members[0].equipment_locked = true;
    assert_eq!(t.get("Party.Members.0.CanChangeEquipment").as_deref(), Some("0"));
}

/// The portrait's marks are the creature's attributes `Paralyzed` and `Poisoned` (`CCCreature::InitMembers` files them
/// under its token; `RefreshPoolMemberState` 0x006BBCB0 sets them).
#[test]
fn a_members_portrait_reads_its_paralysis_and_poison_marks() {
    let mut t = tree();
    for path in ["Party.Members.0.Paralyzed", "Party.Members.0.Poisoned"] {
        assert_eq!(t.get(path).as_deref(), Some("0"), "{path}");
    }
    (t.members[0].paralyzed, t.members[0].poisoned) = (true, true);
    for path in ["Party.Members.0.Paralyzed", "Party.Members.0.Poisoned"] {
        assert_eq!(t.get(path).as_deref(), Some("1"), "{path}");
    }
}

/// GetValue 0x0051EC60 goes through TokenPath::SplitText, which retains the first nine
/// nonempty segments (0x005C8070). Segment nine is ID, so the following suffix is ignored.
#[test]
fn popup_item_lookup_stops_at_nine_segments() {
    let mut item = stacked(14, 0);
    for id in (11..14).rev() {
        item = ItemView {
            runes: vec![Some(item)],
            ..stacked(id, 0)
        };
    }
    let mut tree = backpack(vec![item]);
    tree.set_value("GUIPopupLayer.ItemStack 11");
    let path = "GUIPopupLayer.ItemStack.RuneSlots.0.RuneSlots.0.RuneSlots.0.ID";
    assert_eq!(tree.get(path).as_deref(), Some("14"));
    assert_eq!(tree.get(&format!("{path}.Extra")).as_deref(), Some("14"));
}

/// `ItemUtils.as` reads an item's properties, property powers and rune slots by asking `GetNumMembers` on
/// `<token>.Properties`, `<token>.PropertyPowers` and `<token>.RuneSlots`, then indexing each member.
/// `Tree::count` must answer those counts under every token path that resolves to an item (equipped, backpack,
/// container, store, nested runes, camp outsider), and 0 where no item exists.
#[test]
fn item_property_and_rune_slot_counts_resolve_across_all_item_paths() {
    let rune = ItemView {
        id: 90,
        properties: vec![4001],
        powers: vec![3],
        ..Default::default()
    };
    let ring = ItemView {
        id: 42,
        properties: vec![1004, 1005],
        powers: vec![1, 1],
        runes: vec![None, Some(rune)],
        ..Default::default()
    };
    let mut t = tree();
    t.members[0].equipment.insert(7, ring.clone());
    t.backpack_items = vec![ring.clone()];
    t.plot_items = vec![ring.clone()];
    t.container = Some(ContainerView {
        items: vec![ring.clone()],
        ..Default::default()
    });
    t.store = Some(StoreView {
        items: vec![ring.clone()],
        ..Default::default()
    });

    for base in [
        "GUI.SelectedChar.Equipment.7",
        "SelectedChar.Equipment.7",
        "Party.Members.0.Equipment.7",
        "GUIInventory.PartyBackpackView.0.Item",
        "GUIInventory.PartyPlotItemsView.0.Item",
        "GUIInventory.ContainerView.0.Item",
        "GUIStore.StoreView.0.Item",
        "GUIStore.PartyBackpackView.0.Item",
    ] {
        assert_eq!(t.count(&format!("{base}.Properties")), 2, "{base}.Properties");
        assert_eq!(t.count(&format!("{base}.PropertyPowers")), 2, "{base}.PropertyPowers");
        assert_eq!(t.count(&format!("{base}.RuneSlots")), 2, "{base}.RuneSlots");
        assert_eq!(
            t.count(&format!("{base}.RuneSlots.1.Properties")),
            1,
            "{base}.RuneSlots.1.Properties"
        );
        assert_eq!(
            t.count(&format!("{base}.RuneSlots.0.Properties")),
            0,
            "{base}.RuneSlots.0.Properties (empty rune slot)"
        );
    }

    assert_eq!(t.count("GUI.SelectedChar.Equipment.8.Properties"), 0);
    assert_eq!(t.count("GUIInventory.PartyBackpackView.9.Item.Properties"), 0);
    assert_eq!(t.count("Properties"), 0);

    // Camp follower selected as outsider: both counts and Tree::item(id) find their equipped items.
    let mut camp = Tree::default();
    let mut outsider = crate::gui::views::Member {
        id: 77,
        ..Default::default()
    };
    outsider.equipment.insert(7, ring);
    camp.outsider = Some(outsider);
    assert_eq!(camp.count("GUI.SelectedChar.Equipment.7.Properties"), 2);
    assert_eq!(camp.count("GUI.SelectedChar.Equipment.7.RuneSlots"), 2);
    assert_eq!(camp.item(42).map(|i| i.id), Some(42));
}

/// GetValue 0x0051EC60 returns the array's empty GetText. GetNumMembers 0x0051BE40
/// reads the count separately (SmartData/Attribute.h, ECDynArray specialization).
#[test]
fn item_list_text_is_empty_even_for_nonempty_lists() {
    let tree = backpack(vec![ItemView {
        properties: vec![1004, 1005],
        powers: vec![2, 3],
        runes: vec![None, None],
        ..stacked(1, 0)
    }]);
    for field in ["Properties", "PropertyPowers", "RuneSlots"] {
        let path = format!("GUIInventory.PartyBackpackView.0.Item.{field}");
        assert_eq!(tree.get(&path).as_deref(), Some(""), "{field}");
    }
}

/// SetValue 0x0051BD40 calls the array's SetFromText. ArrayFromText 0x005E4B20
/// resets an array of int attributes regardless of the text (SmartData/Attribute.h).
#[test]
fn writing_item_properties_clears_the_list() {
    let mut tree = backpack(vec![ItemView {
        properties: vec![1004, 1005],
        ..stacked(1, 0)
    }]);
    let path = "GUIInventory.PartyBackpackView.0.Item.Properties";
    assert_eq!(tree.count(path), 2);
    tree.set_attribute(path, "7");
    assert_eq!(tree.count(path), 0);
    assert_eq!(tree.get(&format!("{path}.0")), None);
}
