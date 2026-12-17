use super::items::item_of;
use super::{creature_of, items_of, partition_items_of};
use paragon_core::game::items::{ItemData, ItemTemplate};
use paragon_core::world::World;
use paragon_core::world::state::object::ObjectType;
use paragon_formats::save::SavedItem;

/// ItemLocation::SaveItemList (0x00761D10) excludes made ammunition and keeps real equipment.
#[test]
fn made_ammunition_is_not_saved() {
    let mut world = World::default();
    let c = world.add(ObjectType::Creature, "c", "c", u32::MAX, paragon_core::math::Vec3::ZERO);
    for (made, slot) in [(true, 2), (false, 0)] {
        let id = add_item(&mut world, made, 0.0, 0);
        world.holdings_mut(c).unwrap().equipped.insert(slot, id);
    }
    let saved = creature_of(&world, c, false, &|_, _| None).expect("creature");
    let equipment = saved.equipment.as_deref().unwrap_or_default();
    assert_eq!(equipment.len(), 1);
    assert_eq!(equipment[0].position.unwrap()[0], 0.0);
}

/// A creature with an item in `slot` of the active set (the creature's `weapon_set` `active`) and one in
/// `stowed_slot` of the other set; the saved equipment by item id.
fn saved_equipment(active: i32, slot: i32, stowed_slot: i32) -> (u32, u32, Vec<SavedItem>) {
    let mut world = World::default();
    let c = world.add(ObjectType::Creature, "c", "c", u32::MAX, paragon_core::math::Vec3::ZERO);
    let worn = plain_item(&mut world);
    let stowed = plain_item(&mut world);
    world.creature_mut(c).unwrap().gear.active_weapon_set = active;
    let o = world.holdings_mut(c).unwrap();
    o.equipped.insert(slot, worn);
    o.weapon_sets.insert((1 - active, stowed_slot), stowed);
    let saved = creature_of(&world, c, false, &|_, _| None).expect("creature");
    (worn, stowed, saved.equipment.unwrap_or_default())
}

fn position_of(equipment: &[SavedItem], id: u32) -> [f32; 3] {
    equipment
        .iter()
        .find(|i| i.id == Some(id))
        .expect("saved")
        .position
        .expect("position")
}

/// `SlotItemLocation::LocationToPosition` (0x00797490) stores each item's own slot and set,
/// with zero Z. `PositionToLocation` (0x00797420) must recover both values.
#[test]
fn equipment_positions_round_trip_for_active_and_stowed_sets() {
    for (active, worn_slot, stowed_slot, worn_pos, stowed_pos) in [
        (0, 4, 9, [4.0, 0.0, 0.0], [9.0, 1.0, 0.0]),
        (0, 0, 1, [0.0, 0.0, 0.0], [1.0, 1.0, 0.0]),
        (1, 0, 1, [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]),
        (1, 3, 2, [3.0, 1.0, 0.0], [2.0, 0.0, 0.0]),
        (1, 5, 7, [5.0, 1.0, 0.0], [7.0, 0.0, 0.0]),
    ] {
        let (worn, stowed, equipment) = saved_equipment(active, worn_slot, stowed_slot);
        assert_eq!(equipment.len(), 2);
        for (id, expected) in [(worn, worn_pos), (stowed, stowed_pos)] {
            let position = position_of(&equipment, id);
            assert_eq!(position, expected, "active set {active}, item {id}");
            let back = paragon_core::game::items::saved::position_to_location(paragon_core::math::Vec2::new(
                position[0],
                position[1],
            ));
            assert_eq!(back, (expected[0] as i32, expected[1] as i32));
        }
    }
}

/// `ItemLocation::SaveItemList` (0x00761D10) skips made items but preserves the locations
/// of the others. `ListItemLocation::LocationToPosition` (0x007CA730) writes index, group and zero.
#[test]
fn saved_inventory_keeps_list_order_and_original_positions() {
    let mut world = World::default();
    let [a, b, c] = std::array::from_fn(|_| plain_item(&mut world));
    let made = add_item(&mut world, true, 0.0, 0);
    let high = add_item(&mut world, false, 7.0, 0);
    let low = add_item(&mut world, false, 3.0, 0);
    for (ids, expected) in [
        (
            vec![a, b, c],
            vec![(a, [0.0, 0.0, 0.0]), (b, [1.0, 0.0, 0.0]), (c, [2.0, 0.0, 0.0])],
        ),
        (
            vec![c, b, a],
            vec![(c, [0.0, 0.0, 0.0]), (b, [1.0, 0.0, 0.0]), (a, [2.0, 0.0, 0.0])],
        ),
        (vec![a, made, c], vec![(a, [0.0, 0.0, 0.0]), (c, [2.0, 0.0, 0.0])]),
        (vec![high, low], vec![(high, [0.0, 7.0, 0.0]), (low, [1.0, 3.0, 0.0])]),
    ] {
        let saved: Vec<_> = items_of(&world, &ids)
            .iter()
            .map(|i| (i.id.unwrap(), i.position.unwrap()))
            .collect();
        assert_eq!(saved, expected, "inventory {ids:?}");
    }
}

#[test]
fn partitioned_inventory_keeps_each_lists_positions_when_entries_are_skipped() {
    let mut world = World::default();
    let made_plot = add_item(&mut world, true, 0.0, 1);
    let plot = add_item(&mut world, false, 3.0, 1);
    let plain = add_item(&mut world, false, 5.0, 1);
    for id in [made_plot, plot] {
        world.item_mut(id).unwrap().plot = true;
    }
    let missing = paragon_core::scripting::value::OBJECT_INVALID;
    let (plot_items, plain_items) = partition_items_of(&world, &[made_plot, missing, plot, plain]);
    assert_eq!(plot_items.len(), 1);
    assert_eq!(plain_items.len(), 1);
    assert_eq!(
        (plot_items[0].id, plot_items[0].position),
        (Some(plot), Some([1.0, 3.0, 0.0]))
    );
    assert_eq!(
        (plain_items[0].id, plain_items[0].position),
        (Some(plain), Some([1.0, 5.0, 0.0]))
    );
}

/// `CCItem::SaveToStruct` (0x00754020): the object's own record comes first (CCObject::SaveToStruct 0x00697EE0,
/// called at 0x0075406C), so an item's changed script variable is in its record.
#[test]
fn save_to_struct_0x00754020_writes_the_objects_own_record() {
    let mut world = World::default();
    let id = add_item(&mut world, false, 0.0, 1);
    world.script_state_mut(id).unwrap().locals.ints.insert("SET".into(), 3);
    let saved = item_of(&world, id, world.item(id).expect("item data"), [0.0; 3]).expect("item");
    assert_eq!(saved.vars.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(), ["SET"]);
}

/// `CCItem::SaveToStruct` (0x00754020) writes the current stack, the low heraldry byte (0x007545BC)
/// and one entry per property in all four lists. Absent visuals use -1. The shown visual and its
/// power occupy separate fields (16233 and 16234).
#[test]
fn item_record_keeps_stack_heraldry_and_parallel_property_lists() {
    for (heraldry, byte) in [(0x107, 7), (9, 9)] {
        let mut world = World::default();
        let id = add_item(&mut world, false, 0.0, 1);
        let data = world.item_mut(id).unwrap();
        data.stack = 4;
        data.heraldry = heraldry;
        data.props.properties = vec![10, 11, 12];
        data.props.powers = vec![1, 2, 3];
        data.props.property_effects = vec![-1, 70, -1];
        data.property_vfx.effects = vec![5];
        data.property_vfx.current = 11;
        data.property_vfx.power = 2;

        let saved = item_of(&world, id, world.item(id).unwrap(), [0.0; 3]).unwrap();
        assert_eq!(saved.stack, Some(4));
        assert_eq!(saved.heraldry, Some(byte));
        assert_eq!(saved.properties, [10, 11, 12]);
        assert_eq!(saved.powers, [1, 2, 3]);
        assert_eq!(saved.property_effects, [-1, 70, -1]);
        assert_eq!(saved.property_vfx, [5, -1, -1]);
        assert_eq!((saved.current_vfx, saved.current_vfx_power), (Some(11), Some(2)));
    }
}

fn add_item(world: &mut World, made: bool, stacking_group: f32, stack: i32) -> u32 {
    let id = world.add(
        ObjectType::Item,
        "it",
        "gen_im_it",
        u32::MAX,
        paragon_core::math::Vec3::ZERO,
    );
    let mut data = ItemData::of(&ItemTemplate {
        stack,
        ..ItemTemplate::default()
    });
    data.made = made;
    data.props.stacking_group = stacking_group;
    world.insert_part(id, data);
    id
}

/// A plain item object.
pub(super) fn plain_item(world: &mut World) -> u32 {
    add_item(world, false, 0.0, 0)
}
