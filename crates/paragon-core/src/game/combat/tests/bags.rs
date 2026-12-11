//! Tests of the body bag: what is loot, when a bag is spawned, reused or named, and its decay and marker.

use super::*;

/// A bag spawned for a dead creature with loot is empty and plot (its slot 0x164, `ForScript_SetPlot` 0x00699FD0, at
/// 0x006A9343: IsPlot answers TRUE): the items stay on the creature until the bag is opened or the corpse decays.
#[test]
fn a_new_bag_is_empty_and_plot_and_the_loot_stays_on_the_creature() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.set_dead_for_test(c, true);
    let kept = item(&mut w, c, false);
    let loot = item(&mut w, c, true);
    let bag = spawn(&mut w, c, 0).unwrap();
    assert!(w.holdings(bag).unwrap().inventory.is_empty());
    assert_eq!(call(&mut w, c, IS_PLOT, &[O(bag)]), [I(1)]);
    assert_eq!(w.item(loot).unwrap().owner, c);
    assert_eq!(w.holdings(c).unwrap().inventory, [kept, loot]);
}

/// `ScriptCommand::GETCREATUREBODYBAG` (0x0065F3D0): a creature's recorded bag (+0x790, read at 0x0065F407), one object
/// pushed; no lookup of the bag between the read and the push (0x0065F414), so a destroyed bag's id is answered still.
#[test]
fn get_creature_body_bag_0x0065f3d0_answers_the_recorded_bag_even_destroyed() {
    let mut w = World::default();
    let c = creature(&mut w);
    let bag = spawn(&mut w, c, 1).unwrap();
    assert_eq!(call(&mut w, c, GET_CREATURE_BODY_BAG, &[O(c)]), [O(bag)]);
    w.destroy(bag);
    assert!(w.get(bag).is_none());
    assert_eq!(call(&mut w, c, GET_CREATURE_BODY_BAG, &[O(c)]), [O(bag)]);
}

/// `ScriptCommand::GETCREATUREBODYBAG` (0x0065F3D0) answers OBJECT_INVALID for a creature with no bag recorded
/// (+0x790's -1), and where `GetCreatureById` (0x005D58C0) finds no creature (`JZ` at 0x0065F405, `OR ESI,-1` at
/// 0x0065F3DD): a placeable, the bag itself included, or an id that is no object.
#[test]
fn get_creature_body_bag_0x0065f3d0_answers_none_without_a_creature_or_a_bag() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert_eq!(
        call(&mut w, c, GET_CREATURE_BODY_BAG, &[O(c)]),
        [O(OBJECT_INVALID)],
        "no bag recorded"
    );
    let bag = spawn(&mut w, c, 1).unwrap();
    let area = w.place(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    for o in [bag, p, OBJECT_INVALID, 0x12345] {
        assert_eq!(
            call(&mut w, c, GET_CREATURE_BODY_BAG, &[O(o)]),
            [O(OBJECT_INVALID)],
            "object {o:#x}"
        );
    }
}

/// SpawnBodyBag (0x006A91E0) with `force` (0 or 1) on `c`, then the bag the creature records (+0x790), stored or not.
fn spawn(w: &mut World, c: u32, force: i32) -> Option<u32> {
    crate::test_support::call_bag(w, c, SPAWN_BODY_BAG, &[O(c), I(force)]);
    w.creature_data(c).corpse.body_bag
}

/// The body bags in the world.
fn bags(w: &World) -> usize {
    w.ids()
        .into_iter()
        .filter(|&i| w.get(i).is_some_and(|o| o.resref == BODY_BAG))
        .count()
}

/// SpawnBodyBag (0x006A91E0) unforced makes a bag only for a dead creature outside the pool with loot, its money
/// counting (`HasLootableItems` 0x006A90D0 asks it first).
#[test]
fn unforced_a_bag_needs_a_dead_creature_out_of_the_pool_with_loot() {
    struct Row {
        case: &'static str,
        dead: bool,
        droppable: bool,
        money: i32,
        pooled: bool,
        bag: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "living, with loot", dead: false, droppable: true, money: 0, pooled: false, bag: false },
        Row { case: "dead, no loot", dead: true, droppable: false, money: 0, pooled: false, bag: false },
        Row { case: "dead, money alone", dead: true, droppable: false, money: 5, pooled: false, bag: true },
        Row { case: "dead with loot, in the pool", dead: true, droppable: true, money: 0, pooled: true, bag: false },
    ];
    for row in rows {
        let mut w = World::default();
        let c = creature(&mut w);
        item(&mut w, c, row.droppable);
        if row.dead {
            w.set_dead_for_test(c, true);
        }
        if row.money != 0 {
            w.set_money(c, row.money);
        }
        if row.pooled {
            w.creature_data_mut(c).pool = Some(crate::world::pool::PoolRef {
                name: "pool".into(),
                available: false,
            });
        }
        assert_eq!(spawn(&mut w, c, 0).is_some(), row.bag, "{}", row.case);
        assert_eq!(bags(&w), usize::from(row.bag), "{}", row.case);
    }
}

/// `ScriptCommand::SPAWNBODYBAG` (0x0065E3A0): the object popped first, then bForce; a dead creature with loot gets its
/// bag (`ForScript_SpawnBodyBag` called at 0x0065E40A), and the handler pushes nothing.
#[test]
fn spawn_body_bag_0x0065e3a0_pops_the_object_then_bforce() {
    let mut w = World::default();
    let c = creature(&mut w);
    item(&mut w, c, true);
    w.set_dead_for_test(c, true);
    assert!(crate::test_support::call_bag(&mut w, c, SPAWN_BODY_BAG, &[O(c), I(0)]).is_empty());
    assert_ne!(body_bag_of(&w, c), None);
    assert_eq!(bags(&w), 1);
}

/// Runs SpawnBodyBag with the object alone as its one argument, over `under` already on the stack; the stack it leaves.
fn spawn_one_argument(w: &mut World, c: u32, under: Value) -> Vec<Value> {
    let ops = vec![
        Op::Const(under),
        Op::Const(O(c)),
        Op::Action {
            command: SPAWN_BODY_BAG,
            args: 1,
        },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = c;
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = &crate::test_support::BodyBagInstall::BARE;
    machine.run(&script, &mut f).unwrap();
    machine.stack().to_vec()
}

fn body_bag_of(w: &World, c: u32) -> Option<u32> {
    w.creature_data(c).corpse.body_bag
}

/// 0x0065E3D1 `CMP argc,1 / JLE`: with one argument bForce is not popped and stays 0 (0x0065E3B5). The cell under the
/// object stays on the stack and bForce is the 0 stored at 0x0065E3B5: a living creature gets no bag, a dead one with
/// loot still gets one.
#[test]
fn spawn_body_bag_0x0065e3a0_with_one_argument_is_unforced() {
    let mut w = World::default();
    let living = creature(&mut w);
    item(&mut w, living, true);
    assert_eq!(spawn_one_argument(&mut w, living, I(1)), [I(1)]);
    assert_eq!(body_bag_of(&w, living), None);
    assert_eq!(bags(&w), 0);
    let dead = creature(&mut w);
    item(&mut w, dead, true);
    w.set_dead_for_test(dead, true);
    assert_eq!(spawn_one_argument(&mut w, dead, I(0)), [I(0)]);
    assert_ne!(body_bag_of(&w, dead), None);
}

/// `SETNZ` at 0x0065E404: any nonzero bForce forces the bag, 2 and -1 as well as 1, a living creature without loot
/// getting one.
#[test]
fn spawn_body_bag_0x0065e3a0_takes_any_nonzero_bforce_as_forced() {
    let mut w = World::default();
    for force in [1, 2, -1] {
        let c = creature(&mut w);
        let bag = spawn(&mut w, c, force).expect("forced");
        assert_eq!(w.get(bag).unwrap().kind, ObjectType::Placeable, "bForce {force}");
    }
    assert_eq!(bags(&w), 3);
}

/// `GetCreatureById` (0x005D58C0) answers null for anything not a creature (`JZ` at 0x0065E3FD): forced or not, a
/// placeable gets no bag and is left as it was; for no object nothing is done, nothing pushed, and the script runs on
/// (0 at 0x0065E40F, not the -639 of a failed pop).
#[test]
fn spawn_body_bag_0x0065e3a0_ignores_an_object_not_a_creature() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.place(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let before = w.object_records(p).unwrap();
    assert!(crate::test_support::call_bag(&mut w, c, SPAWN_BODY_BAG, &[O(p), I(1)]).is_empty());
    assert_eq!(w.object_records(p).unwrap(), before);
    assert!(crate::test_support::call_bag(&mut w, c, SPAWN_BODY_BAG, &[O(OBJECT_INVALID), I(1)]).is_empty());
    assert_eq!(bags(&w), 0);
}

/// SpawnBodyBag gives the bag its creature's orientation vector as it stands (`SetOrientation` 0x00694CE0 copies the
/// four words at +0x130 whole, no normalising): a tilted vector of length 2 stays tilted and of length 2.
#[test]
fn set_orientation_0x00694ce0_the_body_bag_takes_the_creatures_vector_whole() {
    let mut w = World::default();
    let c = creature(&mut w);
    let facing = Vec3::new(0.0, 1.6, 1.2);
    w.place_mut(c).unwrap().orientation = facing;
    item(&mut w, c, true);
    w.set_dead_for_test(c, true);
    crate::test_support::call_bag(&mut w, c, SPAWN_BODY_BAG, &[O(c), I(0)]);
    let [O(bag)] = call(&mut w, c, GET_CREATURE_BODY_BAG, &[O(c)])[..] else {
        panic!()
    };
    assert_eq!(w.place(bag).unwrap().orientation, facing);
}

/// The new bag: a placeable `gen_ip_bodybag` in the creature's area at its place, its orientation vector copied as it
/// is (`SetOrientation` 0x00694CE0), plot, interactive, a body bag, named as the creature; each linked to the other.
#[test]
fn a_dead_creature_with_loot_gets_a_new_bag_linked_both_ways() {
    let mut w = World::default();
    let c = creature(&mut w);
    item(&mut w, c, true);
    let o = w.place_mut(c).unwrap();
    o.position = Vec3::new(1.0, 2.0, 3.0);
    o.orientation = Vec3::new(0.0, 2.0, 0.0);
    w.get_mut(c).unwrap().name.text = Some("Genlock".into());
    w.set_dead_for_test(c, true);
    let bag = spawn(&mut w, c, 0).unwrap();
    let area = w.place(c).unwrap().area;
    let b = w.get(bag).unwrap();
    let b_place = w.place(bag).unwrap();
    assert_eq!(
        (
            b.kind,
            b.resref.as_str(),
            b_place.area,
            b_place.position,
            b_place.orientation
        ),
        (
            ObjectType::Placeable,
            BODY_BAG,
            area,
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(0.0, 2.0, 0.0)
        )
    );
    assert!(w.standing(bag).unwrap().protection.plot);
    assert!(w.standing(bag).unwrap().interaction.interactive);
    assert_eq!(w.placeable(bag).map(|h| h.container.is_body_bag), Some(1));
    assert_eq!(
        w.placeable(bag)
            .and_then(|h| h.container.lootable_object.map(|o| o as i32))
            .as_ref(),
        Some(&(c as i32))
    );
    assert_eq!(b.name.text.as_deref(), Some("Genlock"));
}

/// A bag recorded is taken again (`GetPlaceableById` 0x005D5B40), none made, whatever the loot: moved to the creature
/// and made interactive again.
#[test]
fn a_recorded_bag_is_used_again_and_moved_to_the_creature() {
    let mut w = World::default();
    let c = creature(&mut w);
    let i = item(&mut w, c, true);
    w.set_dead_for_test(c, true);
    let bag = spawn(&mut w, c, 0).unwrap();
    // No loot left: the recorded bag still passes the test (0x006A9255).
    w.item_mut(i).unwrap().droppable = false;
    let o = w.place_mut(c).unwrap();
    o.position = Vec3::new(7.0, 8.0, 9.0);
    o.orientation = Vec3::new(1.0, 0.0, 0.0);
    w.standing_mut(bag).unwrap().interaction.interactive = false;
    assert_eq!(spawn(&mut w, c, 0), Some(bag));
    assert_eq!(bags(&w), 1);
    let b_place = w.place(bag).unwrap();
    assert_eq!(
        (b_place.position, b_place.orientation),
        (Vec3::new(7.0, 8.0, 9.0), Vec3::new(1.0, 0.0, 0.0))
    );
    assert!(w.standing(bag).unwrap().interaction.interactive);
}

/// +0x790 is read as it stands: a recorded bag since destroyed still passes the test, `GetPlaceableById` answers null
/// and nothing is made (0x006A92EA).
#[test]
fn a_recorded_bag_that_is_gone_makes_no_new_one() {
    let mut w = World::default();
    let c = creature(&mut w);
    item(&mut w, c, true);
    w.set_dead_for_test(c, true);
    let bag = spawn(&mut w, c, 0).unwrap();
    w.destroy(bag);
    assert_eq!(spawn(&mut w, c, 0), Some(bag));
    assert_eq!(bags(&w), 0);
    // Forced, the same.
    assert_eq!(spawn(&mut w, c, 1), Some(bag));
    assert_eq!(bags(&w), 0);
}

/// `GetArea` (slot 0xA0) answering null ends it (0x006A927E), forced or not.
#[test]
fn a_creature_in_no_area_gets_no_bag_even_forced() {
    let mut w = World::default();
    let c = creature(&mut w);
    item(&mut w, c, true);
    w.set_dead_for_test(c, true);
    w.put_in_area(c, OBJECT_INVALID);
    assert_eq!(spawn(&mut w, c, 1), None);
    assert_eq!(spawn(&mut w, c, 0), None);
    assert_eq!(bags(&w), 0);
}

/// A reused bag is only placed (`SetPosition` 0x00695540 and the rest): its area and its activity stay as they are.
#[test]
fn a_reused_bag_keeps_its_area_and_activity() {
    let mut w = World::default();
    let c = creature(&mut w);
    item(&mut w, c, true);
    w.set_dead_for_test(c, true);
    let bag = spawn(&mut w, c, 0).unwrap();
    let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    w.put_in_area(bag, elsewhere);
    w.activity_mut(bag).unwrap().active = false;
    assert_eq!(spawn(&mut w, c, 0), Some(bag));
    let b_place = w.place(bag).unwrap();
    assert_eq!((b_place.area, w.activity(bag).unwrap().active), (elsewhere, false));
}

/// `CCItem::IsDroppableByte` (0x006A4440) answers the item's byte +0x4B0: a creature with no money whose one item has
/// it set, in its backpack or worn (`HasLootableItems` 0x006A90D0 asks it of both), has loot.
#[test]
fn an_item_with_its_droppable_byte_set_is_loot_in_the_backpack_or_worn() {
    let mut w = World::default();
    let c = creature(&mut w);
    let i = item(&mut w, c, true);
    assert!(crate::game::combat::body_bag::has_loot(&w, w.get(c).unwrap()));
    // The same item worn, not in the backpack.
    let o = w.holdings_mut(c).unwrap();
    o.inventory.retain(|&x| x != i);
    o.equipped.insert(0, i);
    assert!(crate::game::combat::body_bag::has_loot(&w, w.get(c).unwrap()));
}

/// With the byte clear (MakeAmmunition 0x006A0750 clears it; SetItemDroppable FALSE too), the item is no loot: a
/// creature with no money and only such items, carried and worn, has none, and setting the byte on one makes it loot.
#[test]
fn an_item_with_its_droppable_byte_clear_is_no_loot() {
    let mut w = World::default();
    let c = creature(&mut w);
    let carried = item(&mut w, c, false);
    let worn = item(&mut w, c, false);
    let o = w.holdings_mut(c).unwrap();
    o.inventory.retain(|&x| x != worn);
    o.equipped.insert(0, worn);
    assert_eq!(w.money(c), 0);
    assert!(!crate::game::combat::body_bag::has_loot(&w, w.get(c).unwrap()));
    w.item_mut(carried).unwrap().droppable = true;
    assert!(crate::game::combat::body_bag::has_loot(&w, w.get(c).unwrap()));
}

/// `HasLootableItems` (0x006A90D0): money above 0 in the purse (+0xBF0 -> +0x28 -> +0x90, the signed JLE at
/// 0x006A90FA) is loot with no droppable item, and with no item at all; none, or a purse below 0, is not.
#[test]
fn has_lootable_items_0x006a90d0_money_above_zero_alone_is_loot() {
    let mut w = World::default();
    let c = creature(&mut w);
    item(&mut w, c, false);
    for (money, loot) in [(0, false), (-5, false), (1, true)] {
        w.set_money(c, money);
        assert_eq!(
            crate::game::combat::body_bag::has_loot(&w, w.get(c).unwrap()),
            loot,
            "money {money}"
        );
    }
    let bare = creature(&mut w);
    assert!(
        !super::body_bag::has_loot(&w, w.get(bare).unwrap()),
        "no item and no money"
    );
    w.set_money(bare, 1);
    assert!(super::body_bag::has_loot(&w, w.get(bare).unwrap()), "no item, money 1");
}

/// `HasLootableItems` (0x006A90D0) reads the creature's +0xBF0 inventory, which a pool member shares with the party:
/// the party's money, or a droppable item in the shared backpack, is the member's loot.
#[test]
fn has_lootable_items_0x006a90d0_a_pool_members_purse_and_backpack_are_the_partys() {
    let mut w = World::default();
    let hero = w.hero();
    let party = w.party();
    assert!(crate::game::party::membership::in_pool(&w, hero));
    assert!(w.holdings(hero).unwrap().inventory.is_empty());
    assert!(!crate::game::combat::body_bag::has_loot(&w, w.get(hero).unwrap()));
    let shared = item(&mut w, party, true);
    assert!(crate::game::combat::body_bag::has_loot(&w, w.get(hero).unwrap()));
    w.holdings_mut(party).unwrap().inventory.retain(|&x| x != shared);
    assert!(!crate::game::combat::body_bag::has_loot(&w, w.get(hero).unwrap()));
    w.set_money(hero, 3);
    assert_eq!(Some(w.holdings(party).unwrap().purse.money), Some(3));
    assert!(crate::game::combat::body_bag::has_loot(&w, w.get(hero).unwrap()));
}

/// The loot panel of a corpse is titled with the dead creature's name, which the bag holds itself (so it outlives the
/// corpse): SpawnBodyBag's slot 0x130 (0x0074CFC0) copies the creature's LocString whole: its text (SetName's), its
/// strref (SetLocName's, which SetName leaves), or both (the dword at +4, 0x0074CFF5, and the wstring at +8,
/// 0x0074CFFC).
#[test]
fn the_body_bag_takes_its_creatures_name_whole() {
    for (text, strref) in [
        (Some("Bandit Leader"), None),
        (None, Some(1234)),
        (Some("Hurlock"), Some(55)),
    ] {
        let mut w = World::default();
        let c = creature(&mut w);
        let name = &mut w.get_mut(c).unwrap().name;
        name.text = text.map(Into::into);
        name.strref = strref;
        item(&mut w, c, true);
        w.set_dead_for_test(c, true);
        let bag = spawn(&mut w, c, 0).unwrap();
        let name = &w.get(bag).unwrap().name;
        assert_eq!((name.text.as_deref(), name.strref), (text, strref));
    }
}

/// A recorded bag taken again is renamed whole by slot 0x130 (0x0074CFC0): the creature's current name, the bag's old
/// text gone.
#[test]
fn a_recorded_bag_takes_the_creatures_current_name() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().name.text = Some("Genlock".into());
    item(&mut w, c, true);
    w.set_dead_for_test(c, true);
    let bag = spawn(&mut w, c, 0).unwrap();
    let o = w.get_mut(c).unwrap();
    o.name.text = None;
    o.name.strref = Some(77);
    assert_eq!(spawn(&mut w, c, 0), Some(bag));
    let b = w.get(bag).unwrap();
    assert_eq!((b.name.strref.as_ref(), b.name.text.as_ref()), (Some(&77), None));
}

/// A body bag in the creature's area, flagged as one (+0x600) and linked to it (+0x664), as `ForScript_SpawnBodyBag`
/// leaves it.
fn add_body_bag_of(w: &mut World, c: u32) -> u32 {
    let area = w.place(c).unwrap().area;
    let bag = w.add(ObjectType::Placeable, "bag", "gen_ip_bodybag", area, Vec3::ZERO);
    if let Some(h) = w.placeable_mut(bag) {
        h.container.lootable_object = Some(c);
    }
    crate::world::objects::placeables::set_is_body_bag(w, bag, 1);
    bag
}

/// `ScriptCommand::SetObjectProperty` (0x0066BE50), case 0x2BA, a placeable's alone (slot 0x24 at 0x0066C11F): a body
/// bag (+0x600 set) whose creature (+0x664) is found has that creature's decay delay set (`SetDecayDelay` 0x0069F360 at
/// 0x0066C153). A creature given directly is not a bag, and its own cases do not take 0x2BA; a placeable whose body-bag
/// flag is clear (`JZ` at 0x0066C134) sets nothing, though it still names a creature.
#[test]
fn set_object_property_0x0066be50_bodybag_decay_delay_sets_the_bags_creatures_delay() {
    // (case, the bag given (else the creature), its flag cleared, the delay set)
    for (case, bag_given, flag_cleared, set) in [
        ("a body bag", true, false, true),
        ("the creature itself", false, false, false),
        ("a bag with its flag clear", true, true, false),
    ] {
        let mut w = World::default();
        let c = creature(&mut w);
        let bag = add_body_bag_of(&mut w, c);
        if flag_cleared {
            crate::world::objects::placeables::set_is_body_bag(&mut w, bag, 0);
        }
        let o = if bag_given { bag } else { c };
        call(
            &mut w,
            c,
            crate::scripting::commands::names::SET_BODYBAG_DECAY_DELAY,
            &[O(o), I(500)],
        );
        assert_eq!(w.creature_data(c).decay.delay_set, set, "{case}");
    }
}

/// ClearCreatureProperties (case 0x14D) is a creature's alone: a placeable's properties are left as they are.
#[test]
fn set_object_property_0x0066be50_clear_creature_properties_leaves_a_placeable() {
    let mut w = World::default();
    let c = creature(&mut w);
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    w.properties_mut(p)
        .unwrap()
        .store(11, crate::world::properties::BASE, 4.0);
    call(&mut w, c, CLEAR_CREATURE_PROPERTIES, &[O(p)]);
    assert_eq!(
        w.properties(p)
            .map(|o| o.value(11, crate::world::properties::BASE))
            .as_ref(),
        Some(&4.0)
    );
}

/// The valid innate effects of type 2 on an object: the interactive marker.
fn interactive_markers(w: &World, o: u32) -> usize {
    let listed = w.effects(o).unwrap();
    listed
        .iter()
        .filter(|e| {
            e.kind == crate::game::effects::shimmer::TYPE_INTERACTIVE_MARKER
                && e.duration_type == crate::game::effects::DURATION_INNATE
                && !e.invalid
        })
        .count()
}

/// `CCCreature::ForScript_SpawnBodyBag` (0x006A91E0) with a bag made or found calls `CCObject::AddInteractiveEffect` on
/// the creature (0x006A92F2): a dead, interactive creature with something to loot (its slot 0x94,
/// `CCCreature::ShouldShowInteractiveEffect` 0x006BA840) carries the interactive marker after SpawnBodyBag, once
/// however often it is spawned; a living one spawned by force carries none.
#[test]
fn for_script_spawn_body_bag_0x006a91e0_gives_the_lootable_corpse_the_interactive_marker() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.set_dead_for_test(c, true);
    item(&mut w, c, true);
    assert_eq!(interactive_markers(&w, c), 0);
    crate::test_support::call_bag(&mut w, c, SPAWN_BODY_BAG, &[O(c), I(0)]);
    assert_eq!(interactive_markers(&w, c), 1);
    crate::test_support::call_bag(&mut w, c, SPAWN_BODY_BAG, &[O(c), I(0)]);
    assert_eq!(interactive_markers(&w, c), 1, "one already held: none added");
    let living = creature(&mut w);
    item(&mut w, living, true);
    crate::test_support::call_bag(&mut w, living, SPAWN_BODY_BAG, &[O(living), I(1)]);
    assert_eq!(interactive_markers(&w, living), 0);
}

/// The bag is made interactive by `CCObject::SetObjectInteractive(1)` (0x0069BA70, CALL at 0x006A9353), the whole
/// function: after the byte the bag's slot 0x94 (`CCPlaceable::ShouldShowInteractiveEffect` 0x0074E940) decides its
/// marker. The bag holds nothing when it is spawned (the items move when it is opened), so the slot answers no and an
/// innate type 2 effect a recorded bag still carried is ended (`RemoveInnateType2Effects` 0x0069B830).
#[test]
fn for_script_spawn_body_bag_0x006a91e0_makes_the_bag_interactive_through_set_object_interactive() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.set_dead_for_test(c, true);
    item(&mut w, c, true);
    crate::test_support::call_bag(&mut w, c, SPAWN_BODY_BAG, &[O(c), I(0)]);
    let [O(bag)] = call(&mut w, c, GET_CREATURE_BODY_BAG, &[O(c)])[..] else {
        panic!()
    };
    assert_eq!(i32::from(w.standing(bag).unwrap().interaction.interactive), 1);
    assert_eq!(interactive_markers(&w, bag), 0, "an empty bag shows none");
    *w.effects_mut(bag).unwrap() = vec![crate::game::effects::EffectData {
        id: 9001,
        kind: crate::game::effects::shimmer::TYPE_INTERACTIVE_MARKER,
        duration_type: crate::game::effects::DURATION_INNATE,
        ..Default::default()
    }]
    .into();
    crate::test_support::call_bag(&mut w, c, SPAWN_BODY_BAG, &[O(c), I(0)]);
    assert_eq!(
        interactive_markers(&w, bag),
        0,
        "the recorded bag's stale marker is ended"
    );
}

/// When a body bag is made for a dead creature with loot, the bag shall be the template's living, useable placeable, so
/// that a use of it passes `ApproachTargetValid` (0x007A59C0) and UseObject's test (0x007A78F0) and its fill (0x006B9620)
/// moves the creature's loot into it (#596: a bag made bare had the constructor's health 0, was dead, and every use
/// failed before the fill, so a body placed dead, which never decays, could not be looted).
/// [CCCreature::ForScript_SpawnBodyBag 0x006A91E0: CCArea::CreateObject 0x00687830; CCPlaceable::ReadFields 0x00750370]
#[test]
fn a_new_bag_is_alive_so_its_use_reaches_the_fill() {
    let mut w = World::default();
    let c = creature(&mut w);
    let user = creature(&mut w);
    w.set_dead_for_test(c, true);
    let loot = item(&mut w, c, true);
    let bag = spawn(&mut w, c, 0).unwrap();
    assert_eq!(
        w.placeable(bag).map(|p| p.durability.health),
        Some(1),
        "the template's Health"
    );
    assert!(!w.is_dead(bag));
    assert_eq!(crate::game::carry_out::use_check(&w, bag, user, true), Ok(true));
    crate::game::items::loot::fill_body_bag(&mut crate::scripting::delivery::functions(&mut w).game, bag);
    assert_eq!(w.item(loot).unwrap().owner, bag);
    assert_eq!(w.holdings(bag).unwrap().inventory, [loot]);
}

/// `ForScript_SpawnBodyBag` loads `gen_ip_bodybag.utp` so the spawned bag receives its template appearance (`16`) and
/// state metadata, making `placeable_action` non-zero and `lootable_body_bag` return `Some(bag)` for looting.
#[test]
fn for_script_spawn_body_bag_loads_template_appearance_so_corpse_is_lootable() {
    use crate::world::game::{Data, ObjectTemplate};

    struct BodyBagTables;

    impl Data for BodyBagTables {
        fn object_template(&self, name: &str) -> Option<ObjectTemplate> {
            (name == "gen_ip_bodybag.utp").then(|| ObjectTemplate {
                tag: "gen_ip_bodybag".into(),
                appearance: 16,
                script: "placeable_core".into(),
                state: vec![("placeable.base_type", 3)],
                ..ObjectTemplate::default()
            })
        }

        fn placeable_state(&self, appearance: i32, state: i32) -> Option<[i32; 7]> {
            (appearance == 16 && state == 0).then_some([11, 0, 0, 0, 0, 0, 0])
        }
    }

    let mut w = World::default();
    let c = creature(&mut w);
    w.set_dead_for_test(c, true);
    item(&mut w, c, true);

    let mut game = crate::game::Game::new(&mut w, &BodyBagTables, None);
    crate::game::combat::body_bag::spawn_body_bag(&mut game, c, false);

    let bag = crate::game::combat::body_bag::body_bag(&w, c);
    assert_eq!(w.model_state(bag).unwrap().appearance, 16);
    assert_eq!(
        crate::world::objects::placeable::placeable_action(&w, &BodyBagTables, bag, 0),
        11
    );
    assert_eq!(
        crate::game::items::loot::lootable_body_bag(&w, &BodyBagTables, c),
        Some(bag)
    );
}
