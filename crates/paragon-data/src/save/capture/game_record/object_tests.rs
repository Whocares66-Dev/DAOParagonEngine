use crate::save::savegame;
use crate::save::test_support::{PARTY_AREA, area_in, captured, party_area, through_das};
use paragon_core::game::effects::visuals;
use paragon_core::game::items::saved::{Holding, SavedItem, restore_item};
use paragon_core::game::store::{Store, StoreFields, StoreTemplate};
use paragon_core::math::Vec3;
use paragon_core::scripting::delivery::functions;
use paragon_core::world::World;
use paragon_core::world::state::object::ObjectType;
use paragon_formats::save::{SavedPlaceable, SavedStore};

fn add_store(world: &mut World, area: u32, position: Vec3, fields: StoreFields) -> u32 {
    let store = world.add(ObjectType::Store, "store_tst", "store_tst", area, position);
    world.insert_part(store, Store::from_fields(&fields));
    store
}

pub(super) fn saved_item(id: u32, resref: &str, stack: i32) -> SavedItem {
    SavedItem {
        id,
        resref: resref.into(),
        stack,
        ..Default::default()
    }
}

/// The placeable saved, set first by `set` given the world and the placeable's id.
fn captured_placed(set: impl Fn(&mut World, u32)) -> SavedPlaceable {
    let (mut world, area) = party_area();
    // `World::add` takes the tag before the resref.
    let door = world.add(
        ObjectType::Placeable,
        "door",
        "plc_x",
        area,
        paragon_core::math::Vec3::ZERO,
    );
    set(&mut world, door);
    area_in(&captured(&world), PARTY_AREA)
        .placeables
        .iter()
        .find(|p| p.tag.as_deref() == Some("door"))
        .cloned()
        .expect("the placeable")
}

/// `CCObject::SaveToStruct` (0x00697EE0): field 4 is the object's position (+0x120) as it stands (0x00697F24 to
/// 0x00697F2F).
#[test]
fn save_to_struct_0x00697ee0_writes_the_position_as_it_stands() {
    let saved = captured_placed(|w, door| {
        w.place_mut(door).unwrap().position = paragon_core::math::Vec3::new(4.0, -5.0, 6.0);
    });
    assert_eq!(saved.position, Some([4.0, -5.0, 6.0]));
}

/// `CCObject::SaveToStruct` (0x00697EE0): the immortal byte (+0x2C0, field 0x3F5C at 0x0069805A) and the plot byte
/// (+0x2C4, field 0x3F7A at 0x00698085) are written each as it stands, and the resref (+0x1CC) as field 3
/// (0x006980CF).
#[test]
fn save_to_struct_0x00697ee0_writes_the_immortal_and_plot_bytes_and_the_resref() {
    let plain = captured_placed(|_, _| {});
    assert_eq!(
        (plain.immortal, plain.plot, plain.template.as_deref()),
        (Some(false), Some(false), Some("plc_x"))
    );
    let immortal = captured_placed(|w, door| {
        w.standing_mut(door).unwrap().protection.immortal = 1;
    });
    assert_eq!((immortal.immortal, immortal.plot), (Some(true), Some(false)));
    let plot = captured_placed(|w, door| {
        w.standing_mut(door).unwrap().protection.plot = true;
    });
    assert_eq!((plot.immortal, plot.plot), (Some(false), Some(true)));
}

/// A store goes into a save of Paragon's own and comes back as the engine's load gives it (#154): its money, marks
/// and max price as left, the buy lists appended to the template's, its stock in place of the
/// template's under the items' ids, an infinite item still so; save, `.das`, load, save.
#[test]
fn a_store_round_trips() {
    let (mut world, area) = party_area();
    let store = add_store(
        &mut world,
        area,
        Vec3::new(4.0, 5.0, 0.0),
        StoreFields {
            markup: Some(150),
            markdown: Some(50),
            money: Some(400),
            max_buy_price: Some(900),
            will_not_buy: vec![5, 7],
            will_only_buy: Vec::new(),
        },
    );
    let mut f = functions(&mut world);
    f.game.tables = &crate::save::test_support::AnyItem;
    for (resref, stack, infinite) in [("gen_im_wep_sword", 1, false), ("gen_im_potion", 3, true)] {
        let item = SavedItem {
            value: 70,
            base_cost: Some(70),
            props: paragon_core::game::items::ItemProps {
                infinite,
                ..Default::default()
            },
            ..saved_item(0, resref, stack)
        };
        restore_item(&mut f.game, store, &item, Holding::Pack);
    }
    let first = captured(&world);
    let placed = area_in(&first, PARTY_AREA);
    assert_eq!(placed.stores.len(), 1);
    let s = &placed.stores[0];
    assert_eq!(
        (s.tag.as_deref(), s.markup, s.markdown, s.gold, s.max_buy_price),
        (Some("store_tst"), Some(150), Some(50), Some(400), Some(900))
    );
    assert_eq!(s.will_not_buy, [5, 7]);
    assert_eq!(s.items.len(), 2);
    assert!(s.items[1].infinite == Some(true) && s.items[1].stack == Some(3));

    let read = through_das(&first);
    let saved = area_in(&read, PARTY_AREA).stores[0].clone();
    assert_eq!(&saved, s);

    // Loaded as level.rs places a saved store: a new id, its template's values, then the save's over them.
    let (mut again, area2) = party_area();
    let store2 = again.add(
        ObjectType::Store,
        "store_tst",
        "store_tst",
        area2,
        paragon_core::math::Vec3::from_array(saved.position.unwrap_or([0.0; 3])),
    );
    let template = StoreTemplate {
        fields: StoreFields {
            will_not_buy: vec![5],
            ..Default::default()
        },
        items: Vec::new(),
    };
    let mut f = functions(&mut again);
    f.game.tables = &crate::save::test_support::AnyItem;
    savegame::saved_objects::apply_store(&mut f, store2, Some(&template), &saved);
    let d = again.store(store2).cloned().unwrap().fields();
    assert_eq!(
        (d.markup, d.markdown, d.money, d.max_buy_price),
        (Some(150), Some(50), Some(400), Some(900))
    );
    assert_eq!(
        d.will_not_buy,
        [5, 5, 7],
        "the template's row, then the save's appended (0x007EC0B0)"
    );
    let second = captured(&again);
    let s2 = &area_in(&second, PARTY_AREA).stores[0];
    assert_eq!(s2.items, s.items, "the stock under the same ids");
    assert_eq!((s2.markup, s2.markdown, s2.gold), (s.markup, s.markdown, s.gold));
    assert_eq!(
        s2.will_not_buy,
        [5, 5, 7],
        "each load lists the template's rows once more"
    );
}

/// A store of `data` in an area, captured: its record, with `slots` set as a script's `SetMaxInventorySize` would.
fn captured_store(data: StoreFields, slots: Option<i32>) -> SavedStore {
    let (mut world, area) = party_area();
    let store = add_store(&mut world, area, Vec3::ZERO, data);
    if let Some(slots) = slots {
        world.set_max_slots(store, slots);
    }
    area_in(&captured(&world), PARTY_AREA).stores[0].clone()
}

/// 0x007EB546 / 0x007EB566: the markdown (+0x464) is written to 16150 and the markup (+0x454) to 16151, each its
/// own.
#[test]
fn store_save_to_struct_0x007eb510_writes_markdown_and_markup_apart() {
    let s = captured_store(
        StoreFields {
            markup: Some(130),
            markdown: Some(40),
            ..Default::default()
        },
        None,
    );
    assert_eq!((s.markdown, s.markup), (Some(40), Some(130)));
}

/// 0x007EB581 / 0x007EB59C: the gold (+0x474) to 16152 and the most it pays (+0x478) to 16153, as they stand: -1
/// too.
#[test]
fn store_save_to_struct_0x007eb510_writes_gold_and_max_buy_price_as_they_stand() {
    let s = captured_store(
        StoreFields {
            money: Some(250),
            max_buy_price: Some(-1),
            ..Default::default()
        },
        None,
    );
    assert_eq!((s.gold, s.max_buy_price), (Some(250), Some(-1)));
    let s = captured_store(
        StoreFields {
            money: Some(-1),
            max_buy_price: Some(75),
            ..Default::default()
        },
        None,
    );
    assert_eq!((s.gold, s.max_buy_price), (Some(-1), Some(75)));
}

/// 0x007EB5A1 to 0x007EB632: WillNotBuy (16154) is the list resized to its count and each row set at its index:
/// whole, in its order; empty, empty.
#[test]
fn store_save_to_struct_0x007eb510_writes_will_not_buy_whole_in_order() {
    let s = captured_store(
        StoreFields {
            will_not_buy: vec![9, 2, 5],
            ..Default::default()
        },
        None,
    );
    assert_eq!(s.will_not_buy, [9, 2, 5]);
    assert!(s.will_only_buy.is_empty());
    let s = captured_store(StoreFields::default(), None);
    assert!(s.will_not_buy.is_empty());
}

/// 0x007EB634 to 0x007EB6C5: WillOnlyBuy (16155), +0x490, written whole and in order, apart from WillNotBuy.
#[test]
fn store_save_to_struct_0x007eb510_writes_will_only_buy_apart() {
    let s = captured_store(
        StoreFields {
            will_not_buy: vec![1],
            will_only_buy: vec![8, 3],
            ..Default::default()
        },
        None,
    );
    assert_eq!(s.will_only_buy, [8, 3]);
    assert_eq!(s.will_not_buy, [1]);
}

/// 0x007EB6DF: the repository's own save (`ListItemLocation::SaveItemList` 0x007CA810) writes MaxItems (16226,
/// 0x007CA840) after the stock: -1 for a store's (`Store::ReadFields` 0x007EBDD0), a script's limit where it set
/// one.
#[test]
fn store_save_to_struct_0x007eb510_writes_the_repositorys_max_items() {
    let s = captured_store(StoreFields::default(), None);
    assert_eq!(s.max_items, Some(-1));
    let s = captured_store(StoreFields::default(), Some(20));
    assert_eq!(s.max_items, Some(20));
}

/// An area of effect goes into the save and comes back (#322): its fields as 0x007E4C70 writes them, captured,
/// written and read; restored under its id as its load reads it (no first heartbeat, no effect linked); the
/// creature standing in it, whose membership no save keeps, is listed again by its next crossing with ENTER.
#[test]
fn an_area_of_effect_round_trips() {
    /// The install's persistent.gda (table 96, aoe.rs's `TABLE_PERSISTENT`) as far as the load reads it: row 10's
    /// Label, the floor plate's tag (seen in the running game, aoe.rs's `AoeData::shaped`).
    struct Persistent;
    impl paragon_core::world::game::Data for Persistent {
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            (table == 96 && column == "Label" && row == 10).then(|| "AOE_PRESSURE_PLATE_SQR_DWF".to_owned())
        }
    }

    let (mut world, area) = party_area();
    let aoe = world.add(ObjectType::AreaOfEffect, "", "", area, Vec3::new(4.0, 5.0, 0.5));
    let pad = world.add(ObjectType::Placeable, "pad", "pad", area, Vec3::new(4.0, 5.0, 0.5));
    world.place_mut(aoe).unwrap().set_facing(90.0);
    world.script_state_mut(aoe).unwrap().script = "bdn200ip_floor_pad".into();
    {
        let o = world.get_mut(aoe).unwrap();
        o.tag = "AOE_PRESSURE_PLATE_SQR_DWF".into();
        world.insert_part(
            aoe,
            paragon_core::game::combat::aoe::AoeData {
                row: 10,
                shape: b'R',
                width: 1.5,
                length: 1.5,
                radius: 1.5f32.hypot(1.5) / 2.0,
                creator: pad,
                flags: 1,
                owner: pad,
                effect: 7,
                heartbeat_pending: false,
                ..Default::default()
            },
        );
    }
    let first = captured(&world);
    let placed = area_in(&first, PARTY_AREA);
    assert_eq!(placed.aoe_objects.len(), 1);
    let s = &placed.aoe_objects[0];
    assert_eq!(
        (
            s.id,
            s.row,
            s.shape,
            s.creator,
            s.flags,
            s.duration_type,
            s.event_script.as_deref()
        ),
        (
            Some(aoe),
            Some(10),
            Some(b'R'),
            Some(pad),
            Some(1),
            Some(3),
            Some("bdn200ip_floor_pad")
        )
    );

    let read = through_das(&first);
    let saved = area_in(&read, PARTY_AREA).aoe_objects[0].clone();
    assert_eq!(&saved, s);

    let (mut again, area2) = party_area();
    let mut f = functions(&mut again);
    f.game.tables = &Persistent;
    let id = savegame::area_overlay::restore_aoe(&mut f, area2, &saved);
    assert_eq!(id, aoe);
    let o = again.get(id).unwrap();
    let place = again.place(id).unwrap();
    let a = again.aoe(id).unwrap();
    assert_eq!(
        (
            place.area,
            place.position.to_array(),
            again.script_state(id).unwrap().script.as_str(),
            o.tag.as_str()
        ),
        (
            area2,
            [4.0, 5.0, 0.5],
            "bdn200ip_floor_pad",
            "AOE_PRESSURE_PLATE_SQR_DWF"
        )
    );
    assert!((place.facing() - 90.0).abs() < 1e-3);
    assert_eq!(
        (a.row, a.shape, a.width, a.length, a.creator, a.flags),
        (10, b'R', 1.5, 1.5, pad, 1)
    );
    assert!((a.radius - 1.5f32.hypot(1.5) / 2.0).abs() < 1e-6);
    assert!(!a.heartbeat_pending && a.effect == -1);
    let second = captured(&again);
    let s2 = &area_in(&second, PARTY_AREA).aoe_objects[0];
    // The facing through a quaternion and back: the same to a rounding.
    let unturned = paragon_formats::save::SavedAoe {
        orientation: s.orientation,
        ..s2.clone()
    };
    assert_eq!(&unturned, s);

    // A creature on it after the load: listed again by its crossing, with ENTER queued to the area of effect.
    let c = again.add(ObjectType::Creature, "c", "c", area2, Vec3::new(4.2, 5.1, 0.5));
    again.store_property(c, 7, paragon_core::world::properties::PropertyValue::Current, 50.0);
    paragon_core::game::combat::aoe::creatures_moved(&mut again);
    assert!(again.creature(c).unwrap().regions.contains(&id));
    assert!(
        again
            .pending_events()
            .iter()
            .any(|(to, q)| *to == id && q.event.kind == 8 && q.event.target == c)
    );
}

/// An item's effect record goes into the save and comes back (#318): a stored item's visual effect, captured,
/// written and read, restored under its id into the record and not applied; the same item restored worn outside
/// the weapons' slots has it replayed by the on-equip (holder slot 5, 0x006C1859).
#[test]
fn an_items_effect_record_round_trips() {
    let (mut world, area) = party_area();
    let store = add_store(&mut world, area, Vec3::new(4.0, 5.0, 0.0), StoreFields::default());
    let mut f = functions(&mut world);
    f.game.tables = &crate::save::test_support::AnyItem;
    let boots = saved_item(0, "gen_im_arm_boo", 1);
    let id = restore_item(&mut f.game, store, &boots, Holding::Pack).expect("item");
    let visual = paragon_core::game::effects::EffectData {
        id: 900,
        kind: 4,
        duration_type: 3,
        creator: id,
        script: paragon_core::game::data_arrays::DataArrays::from(paragon_core::game::data_arrays::Lists {
            ints: vec![77],
            ..paragon_core::game::data_arrays::Lists::default()
        }),
        ..Default::default()
    };
    world.effects_mut(id).unwrap().with_invalid_mut().push(visual.clone());
    let first = captured(&world);
    let saved = area_in(&first, PARTY_AREA).stores[0].items[0].clone();
    assert_eq!(saved.effects.len(), 1);
    assert_eq!((saved.effects[0].id, saved.effects[0].kind), (900, 4));

    let read = through_das(&first);
    let saved = area_in(&read, PARTY_AREA).stores[0].clone();

    // Into a store: back in the record under its id, not applied.
    let (mut again, area2) = party_area();
    let store2 = again.add(
        ObjectType::Store,
        "store_tst",
        "store_tst",
        area2,
        paragon_core::math::Vec3::from_array(saved.position.unwrap_or([0.0; 3])),
    );
    let mut f = functions(&mut again);
    f.game.tables = &crate::save::test_support::AnyItem;
    savegame::saved_objects::apply_store(&mut f, store2, Some(&StoreTemplate::default()), &saved);
    let item = again
        .effects(saved.items[0].id.unwrap())
        .expect("the item under its id");
    assert_eq!(item.with_invalid().len(), 1);
    assert_eq!(
        (item.with_invalid()[0].id, item.with_invalid()[0].script.ints().to_vec()),
        (900, vec![77])
    );
    let visual_orders = |w: &mut paragon_core::world::World| -> Vec<visuals::Order> {
        w.take_told::<visuals::VisualOrder>()
            .into_iter()
            .filter_map(|told| match told {
                visuals::VisualOrder::Visual(order) => Some(order),
                _ => None,
            })
            .collect()
    };
    assert!(visual_orders(&mut again).is_empty());

    // Worn in the boots' slot: the on-equip replays it.
    let hero = again.hero();
    let worn = SavedItem {
        effects: vec![visual],
        ..boots
    };
    let mut f = functions(&mut again);
    f.game.tables = &crate::save::test_support::AnyItem;
    let w = restore_item(&mut f.game, hero, &worn, Holding::Slot { slot: 6, set: 0 }).expect("worn");
    assert_eq!(
        visual_orders(&mut again),
        [visuals::Order::Show {
            holder: w,
            id: 900,
            row: 77
        }]
    );
}
