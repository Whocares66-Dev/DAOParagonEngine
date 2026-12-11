use super::items::item_of;
use super::{creature_of, items_of, partition_items_of};
use paragon_core::game::items::{ItemData, ItemTemplate};
use paragon_core::world::World;
use paragon_core::world::state::object::ObjectType;
use paragon_formats::save::SavedItem;

/// The engine's made ammunition is never written (item +0x5D0), a real item in the same slot is.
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

/// 0x00797497, 0x007974B1: an equipped item's Position x is its slot.
#[test]
fn location_to_position_0x00797490_x_is_the_slot() {
    let (worn, stowed, equipment) = saved_equipment(0, 4, 9);
    assert_eq!(position_of(&equipment, worn)[0], 4.0);
    assert_eq!(position_of(&equipment, stowed)[0], 9.0);
}

/// 0x007974B3, 0x007974BF: its Position y is its own weapon set: the stowed set's item is saved with that set, not
/// the active one.
#[test]
fn location_to_position_0x007974bf_y_is_the_items_own_weapon_set() {
    for active in [0, 1] {
        let (worn, stowed, equipment) = saved_equipment(active, 0, 1);
        assert_eq!(position_of(&equipment, worn)[1], active as f32, "active set {active}");
        assert_eq!(
            position_of(&equipment, stowed)[1],
            (1 - active) as f32,
            "active set {active}"
        );
    }
}

/// 0x007974C2: its Position z is 0.
#[test]
fn location_to_position_0x007974c2_z_is_zero() {
    let (worn, stowed, equipment) = saved_equipment(1, 3, 2);
    assert_eq!(position_of(&equipment, worn)[2], 0.0);
    assert_eq!(position_of(&equipment, stowed)[2], 0.0);
}

/// `PositionToLocation` (0x00797420) reads the Position written back as the same slot and set.
#[test]
fn location_to_position_0x00797490_reads_back_through_position_to_location_0x00797420() {
    let (worn, stowed, equipment) = saved_equipment(1, 5, 7);
    let back = |id: u32| {
        let p = position_of(&equipment, id);
        paragon_core::game::items::saved::position_to_location(paragon_core::math::Vec2::new(p[0], p[1]))
    };
    assert_eq!(back(worn), (5, 1));
    assert_eq!(back(stowed), (7, 0));
}

/// A container's or backpack's list is written with each item's Position x its place in the list
/// (`ItemLocation::SaveItemList` 0x00761D10 at 0x00761E83), so a diff of the save against the engine's shows the
/// same places.
#[test]
fn a_backpacks_items_are_saved_at_their_index_in_the_list() {
    let mut world = World::default();
    let c = world.add(ObjectType::Creature, "c", "c", u32::MAX, paragon_core::math::Vec3::ZERO);
    let ids: Vec<u32> = (0..3).map(|_| plain_item(&mut world)).collect();
    world.holdings_mut(c).unwrap().inventory = ids.clone();
    let saved = items_of(&world, &ids);
    let xs: Vec<f32> = saved.iter().map(|i| i.position.unwrap()[0]).collect();
    let indices: Vec<f32> = (0..ids.len()).map(|i| i as f32).collect();
    assert_eq!(xs, indices);
}

/// Items for a list location, each (made, stacking group), in the order given.
fn list_items(world: &mut World, items: &[(bool, f32)]) -> Vec<u32> {
    items
        .iter()
        .map(|&(made, group)| add_item(world, made, group, 0))
        .collect()
}

/// `ItemLocation::SaveItemList` (0x00761D10): the location's items in its order, each once (the loop 0x00761D86
/// on), whatever their ids' order.
#[test]
fn a_lists_items_are_saved_in_the_locations_order() {
    let mut world = World::default();
    let mut ids = list_items(&mut world, &[(false, 0.0); 3]);
    ids.reverse();
    let saved: Vec<u32> = items_of(&world, &ids).iter().filter_map(|i| i.id).collect();
    assert_eq!(saved, ids);
}

/// A made item (+0x5D0, 0x00761DBD) is not in the saved list.
#[test]
fn a_made_item_is_left_out_of_the_list() {
    let mut world = World::default();
    let ids = list_items(&mut world, &[(false, 0.0), (true, 0.0), (false, 0.0)]);
    let saved: Vec<u32> = items_of(&world, &ids).iter().filter_map(|i| i.id).collect();
    assert_eq!(saved, [ids[0], ids[2]]);
}

/// The Position x is the item's place in the location (0x007612E0, then 0x007CA730 at 0x00761E83), a made item
/// before it counted: the item after a made one is at 2, not 1.
#[test]
fn the_position_index_counts_the_made_items_before_it() {
    let mut world = World::default();
    let ids = list_items(&mut world, &[(false, 0.0), (true, 0.0), (false, 0.0)]);
    let xs: Vec<f32> = items_of(&world, &ids).iter().map(|i| i.position.unwrap()[0]).collect();
    assert_eq!(xs, [0.0, 2.0]);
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

/// A list location's Position is (index, stacking group, 0) (0x007CA730), set over the item's own (0x00761E90).
#[test]
fn the_position_is_the_index_the_stacking_group_and_zero() {
    let mut world = World::default();
    let ids = list_items(&mut world, &[(false, 7.0), (false, 3.0)]);
    let positions: Vec<[f32; 3]> = items_of(&world, &ids).iter().filter_map(|i| i.position).collect();
    assert_eq!(positions, [[0.0, 7.0, 0.0], [1.0, 3.0, 0.0]]);
}

/// An item in no area with three properties, which `set` changes; its record as `CCItem::SaveToStruct` (0x00754020)
/// writes it.
fn item_written(set: impl FnOnce(&mut ItemData)) -> SavedItem {
    let mut world = World::default();
    let id = add_item(&mut world, false, 0.0, 1);
    let data = world.item_mut(id).unwrap();
    data.props.properties = vec![10, 11, 12];
    data.props.powers = vec![1, 2, 3];
    data.props.property_effects = vec![-1, 70, -1];
    set(data);
    item_of(&world, id, world.item(id).expect("item data"), [0.0; 3]).expect("item")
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

/// `CCItem::SaveToStruct` (0x00754020): ItemProperties, their powers, their effect ids and their visual ids are
/// each written with one entry per property (all four resized to the property count, 0x0075431B to 0x0075433E), in
/// the list's order (the loop 0x00754360 to 0x00754436); a property with no visual writes -1.
#[test]
fn save_to_struct_0x00754020_writes_the_property_lists_one_entry_per_property() {
    let saved = item_written(|d| d.property_vfx.effects = vec![5]);
    assert_eq!(saved.properties, [10, 11, 12]);
    assert_eq!(saved.powers, [1, 2, 3]);
    assert_eq!(saved.property_effects, [-1, 70, -1]);
    assert_eq!(saved.property_vfx, [5, -1, -1]);
}

/// `CCItem::SaveToStruct` (0x00754020): the shown on-hit property (+0x6D8) and its power (+0x6DC) are written as
/// 16233 (0x0075445E) and 16234 (0x00754481).
#[test]
fn save_to_struct_0x00754020_writes_the_shown_on_hit_visual_and_its_power() {
    let saved = item_written(|d| {
        d.property_vfx.current = 11;
        d.property_vfx.power = 2;
    });
    assert_eq!((saved.current_vfx, saved.current_vfx_power), (Some(11), Some(2)));
}

/// `CCItem::SaveToStruct` (0x00754020): the heraldry field 16237 is the byte at +0x46C (MOV CL,byte ptr [EBP+0x46C]
/// at 0x007545A6, SetUInt8 at 0x007545BC): a heraldry past a byte writes its low byte.
#[test]
fn save_to_struct_0x00754020_writes_the_heraldry_low_byte() {
    assert_eq!(item_written(|d| d.heraldry = 0x1_07).heraldry, Some(7));
    assert_eq!(item_written(|d| d.heraldry = 9).heraldry, Some(9));
}

/// `CCItem::SaveToStruct` (0x00754020): the stack size (0x3EA) is the item's current stack (+0x5F0, 0x007540DA).
#[test]
fn save_to_struct_0x00754020_writes_the_current_stack() {
    assert_eq!(item_written(|d| d.stack = 4).stack, Some(4));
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
