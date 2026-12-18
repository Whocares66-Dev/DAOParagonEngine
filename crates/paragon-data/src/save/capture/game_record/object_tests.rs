use crate::save::savegame;
use crate::save::test_support::{PARTY_AREA, area_in, captured, party_area, through_das};
use paragon_core::game::effects::visuals;
use paragon_core::game::items::saved::{Holding, SavedItem, restore_item};
use paragon_core::game::store::{Store, StoreFields, StoreTemplate};
use paragon_core::math::Vec3;
use paragon_core::scripting::delivery::functions;
use paragon_core::world::World;
use paragon_core::world::state::object::ObjectType;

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

/// CCObject::SaveToStruct (0x00697EE0) writes placement, template, and independent
/// Immortal and Plot flags. The tag and resref differ so swapping them would be visible.
#[test]
fn placed_object_records_keep_position_template_and_protection() {
    for (immortal, plot) in [(false, false), (true, false), (false, true), (true, true)] {
        let (mut world, area) = party_area();
        let door = world.add(ObjectType::Placeable, "door", "plc_x", area, Vec3::ZERO);
        world.place_mut(door).unwrap().position = Vec3::new(4.0, -5.0, 6.0);
        let protection = &mut world.standing_mut(door).unwrap().protection;
        protection.immortal = i32::from(immortal);
        protection.plot = plot;

        let save = captured(&world);
        let placed = &area_in(&save, PARTY_AREA).placeables[0];
        assert_eq!(placed.position, Some([4.0, -5.0, 6.0]));
        assert_eq!(
            (placed.tag.as_deref(), placed.template.as_deref()),
            (Some("door"), Some("plc_x"))
        );
        assert_eq!((placed.immortal, placed.plot), (Some(immortal), Some(plot)));
    }
}

#[test]
fn only_event_script_overrides_survive_capture_and_clearing_replaces_the_old_name() {
    let (mut world, area) = party_area();
    let door = world.add(ObjectType::Placeable, "door", "plc_x", area, Vec3::ZERO);
    let state = world.script_state_mut(door).unwrap();
    state.script = "placeable_core".into();
    state.restore_event_script("placeable_core");
    state.restore_event_script("");
    assert_eq!(state.script, "placeable_core");
    assert!(state.event_script_override().is_none());
    let script = |save: &paragon_formats::save::Save| area_in(save, PARTY_AREA).placeables[0].event_script.clone();
    assert_eq!(script(&captured(&world)).as_deref(), Some(""));

    world
        .script_state_mut(door)
        .unwrap()
        .restore_event_script("door_custom");
    let previous = captured(&world)
        .write_original(&paragon_formats::save::blank())
        .unwrap();
    let read = |bytes: &[u8]| script(&crate::savegame::parse(bytes).unwrap());
    assert_eq!(read(&previous.bytes).as_deref(), Some("door_custom"));

    let state = world.script_state_mut(door).unwrap();
    state.set_event_script("");
    assert_eq!(state.event_script_override().map(String::as_str), Some(""));
    let cleared = captured(&world).write_original(&previous.bytes).unwrap();
    assert_eq!(read(&cleared.bytes).as_deref(), Some(""));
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
    world
        .script_state_mut(store)
        .unwrap()
        .set_event_script("store_override");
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
    assert_eq!(d.will_not_buy, [5, 7], "template and saved restrictions merged once");
    let second = captured(&again);
    let s2 = &area_in(&second, PARTY_AREA).stores[0];
    assert_eq!(s2.items, s.items, "the stock under the same ids");
    assert_eq!(s2.event_script.as_deref(), Some("store_override"));
    assert_eq!((s2.markup, s2.markdown, s2.gold), (s.markup, s.markdown, s.gold));
    assert_eq!(s2.will_not_buy, s.will_not_buy);
    assert_eq!(
        area_in(&through_das(&second), PARTY_AREA).stores[0].will_not_buy,
        s.will_not_buy
    );
}

/// A mixed sale passes through the same messages as the store movie, including
/// CloseStoreMessage (0x007EC8B0), which lets sold items merge into existing stock.
#[test]
fn mixed_store_sales_keep_both_inventories_and_purses_through_das() {
    use paragon_core::game::items::{ItemTemplate, inventory::create_items};
    use paragon_core::game::store::{trade, visit};

    struct Goods;
    impl paragon_core::world::game::Data for Goods {
        fn item_template(&self, name: &str) -> Option<ItemTemplate> {
            Some(ItemTemplate {
                base_item: if name == "salve" { 30 } else { 2 },
                tag: name.into(),
                cost: 10,
                ..Default::default()
            })
        }

        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (table == 6 && row == 30 && column.eq_ignore_ascii_case("StackSize")).then_some(10)
        }
    }

    let (mut world, area) = party_area();
    let store = add_store(
        &mut world,
        area,
        Vec3::ZERO,
        StoreFields {
            money: Some(500),
            ..Default::default()
        },
    );
    let hero = world.hero();
    world.set_money(hero, 30);
    let mut f = functions(&mut world);
    f.game.tables = &Goods;
    let stock = create_items(&mut f.game, "salve", store, 7, "", true);
    let goods: Vec<_> = (0..12)
        .map(|n| create_items(&mut f.game, &format!("trinket{n}"), hero, 1, "", true))
        .collect();
    let rings = create_items(&mut f.game, "ring", hero, 4, "", true);
    let salve = create_items(&mut f.game, "salve", hero, 9, "", true);
    assert!(visit::open(f.game.world, store));
    for &id in &goods {
        assert_eq!(
            trade::sell(&mut f.game, store, hero, id, 1),
            trade::TradeOutcome::completed(1, 10)
        );
    }
    assert_eq!(
        trade::sell(&mut f.game, store, hero, rings, 3),
        trade::TradeOutcome::completed(3, 30)
    );
    assert_eq!(
        trade::sell(&mut f.game, store, hero, salve, 4),
        trade::TradeOutcome::completed(4, 40)
    );
    visit::close(&mut f.game);

    let save = through_das(&captured(&world));
    let (mut loaded, area) = party_area();
    let merchant = add_store(&mut loaded, area, Vec3::ZERO, StoreFields::default());
    let party = loaded.party();
    let mut f = functions(&mut loaded);
    f.game.tables = &Goods;
    savegame::world_restore::restore_inventory(&mut f, party, save.party.as_ref().unwrap());
    assert!(savegame::saved_objects::apply_store(
        &mut f,
        merchant,
        Some(&StoreTemplate::default()),
        &area_in(&save, PARTY_AREA).stores[0],
    ));

    assert_eq!(loaded.backpack(merchant), world.backpack(store));
    assert_eq!(loaded.party_backpack(), world.party_backpack());
    for (w, shop) in [(&world, store), (&loaded, merchant)] {
        assert_eq!(w.money(w.party()), 220);
        assert_eq!(w.store(shop).unwrap().money(), 310);
        assert_eq!(w.party_backpack().len(), 2);
        assert_eq!(w.backpack(shop).len(), 17);
        for &id in &goods {
            assert_eq!(w.item(id).unwrap().owner, shop);
        }
        assert_eq!(w.item(salve).unwrap().stack, 5);
        assert_eq!(w.item(stock).unwrap().stack, 10);
        let stacks = |owner, name: &str| {
            w.backpack(owner)
                .iter()
                .filter(|&&id| w.get(id).unwrap().resref == name)
                .map(|&id| w.item(id).unwrap().stack)
                .collect::<Vec<_>>()
        };
        assert_eq!(stacks(shop, "salve"), [10, 1]);
        assert_eq!(stacks(shop, "ring"), [1, 1, 1]);
        assert_eq!(stacks(w.party(), "ring"), [1]);
    }
}

/// Store::SaveToStruct (0x007EB510) writes the two percentages and both buying limits
/// separately, followed by the ordered exclusion and inclusion lists. The repository
/// (0x007CA810) writes its capacity, -1 until a script sets a limit.
#[test]
fn store_records_keep_prices_limits_and_both_buy_lists() {
    for (money, max_buy_price, excluded, allowed, slots, capacity) in [
        (250, -1, vec![9, 2, 5], vec![], None, -1),
        (-1, 75, vec![1], vec![8, 3], Some(20), 20),
        (-1, -1, vec![], vec![], None, -1),
    ] {
        let (mut world, area) = party_area();
        let store = add_store(
            &mut world,
            area,
            Vec3::ZERO,
            StoreFields {
                markup: Some(130),
                markdown: Some(40),
                money: Some(money),
                max_buy_price: Some(max_buy_price),
                will_not_buy: excluded.clone(),
                will_only_buy: allowed.clone(),
            },
        );
        if let Some(slots) = slots {
            world.set_max_slots(store, slots);
        }
        let save = captured(&world);
        let record = &area_in(&save, PARTY_AREA).stores[0];
        assert_eq!((record.markdown, record.markup), (Some(40), Some(130)));
        assert_eq!((record.gold, record.max_buy_price), (Some(money), Some(max_buy_price)));
        let saved_ids = |ids: Vec<i32>| ids.into_iter().map(|id| u32::try_from(id).unwrap()).collect::<Vec<_>>();
        assert_eq!(record.will_not_buy, saved_ids(excluded));
        assert_eq!(record.will_only_buy, saved_ids(allowed));
        assert_eq!(record.max_items, Some(capacity));
    }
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
                radius: 1.060_660_1,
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
    assert!((a.radius - 1.060_660_1).abs() < 1e-6);
    assert!(!a.heartbeat_pending && a.effect == -1);
    let second = captured(&again);
    let s2 = &area_in(&second, PARTY_AREA).aoe_objects[0];
    // The saved turn is the same up to floating point round-off.
    for (original, reloaded) in s.orientation.unwrap().into_iter().zip(s2.orientation.unwrap()) {
        assert!((original - reloaded).abs() < 1e-6, "{original} vs {reloaded}");
    }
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

#[test]
fn combatant_type_controls_the_stats_record_even_without_property_edits() {
    let (mut world, area) = party_area();
    let id = world.add(ObjectType::Creature, "guard", "guard", area, Vec3::ZERO);
    assert!(world.properties(id).unwrap().is_empty());
    world.creature_mut(id).unwrap().modal.push(200);
    let save = through_das(&captured(&world));
    let guard = &area_in(&save, PARTY_AREA).creatures[0];
    assert!(guard.has_stats);
    assert_eq!(guard.modal_abilities, [200]);

    world.creature_mut(id).unwrap().profile.combatant = 1;
    let level = paragon_core::world::properties::property::SavedProperty {
        index: 15,
        base: 3.0,
        ..Default::default()
    };
    paragon_core::world::properties::save::load(&mut world, id, &[level], &[], &[]);
    assert!(!world.properties(id).unwrap().is_empty());
    let save = through_das(&captured(&world));
    assert!(!area_in(&save, PARTY_AREA).creatures[0].has_stats);

    // Some shipped NPC templates are noncombatants even though an earlier save
    // contains a stats record. Keep the record without changing combat behavior.
    let (mut loaded, area) = party_area();
    let id = loaded.add(ObjectType::Creature, "guard", "guard", area, Vec3::ZERO);
    loaded.creature_mut(id).unwrap().profile.combatant = 1;
    savegame::saved_objects::apply_creature(&mut functions(&mut loaded), id, guard);
    assert_eq!(loaded.creature(id).unwrap().profile.combatant, 1);
    let rewritten = through_das(&captured(&loaded));
    let again = &area_in(&rewritten, PARTY_AREA).creatures[0];
    assert!(again.has_stats);
    assert_eq!(again.modal_abilities, [200]);
}

#[test]
fn an_undrawn_creature_keeps_its_looping_row_through_a_save_and_world_transfer() {
    use crate::save::capture::looping::{LoopingNow, loaded_rows};

    let (mut world, area) = party_area();
    let id = world.add(ObjectType::Creature, "guard", "guard", area, Vec3::ZERO);
    let mut source = captured(&world);
    source.areas.iter_mut().find(|a| a.id == area).unwrap().creatures[0].looping_animation = Some(912);
    let source = through_das(&source);
    let stored_area = area_in(&source, PARTY_AREA);
    let mut kept = loaded_rows(&source, Some(stored_area));
    savegame::saved_objects::apply_creature(&mut functions(&mut world), id, &stored_area.creatures[0]);
    let mut ecs = bevy_ecs::world::World::new();
    World::install(&mut ecs);
    let world = world.move_into(&mut ecs);
    assert!(world.playing(id).is_none());
    let write = |world: &World, kept: &_| {
        let mut save = captured(world);
        LoopingNow::of(world.ecs(), kept).apply_save(&mut save);
        through_das(&save)
    };
    let save = write(world, &kept);
    assert_eq!(area_in(&save, PARTY_AREA).creatures[0].looping_animation, Some(912));

    // As in leave_areas, dropping the actor releases the stored row with it.
    world.destroy(id);
    kept.forget(id);
    let replacement = world.add_as(Some(id), ObjectType::Creature, "new", "new", area, Vec3::ZERO);
    assert_eq!(id, replacement);
    let save = write(world, &kept);
    assert_eq!(
        area_in(&save, PARTY_AREA).creatures[0].looping_animation,
        Some(paragon_core::animation::playing::PAUSE as u32)
    );
}
