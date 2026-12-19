//! Tests of the map, inventory, item upgrade, fade map and slideshow commands.

use super::*;

/// SetMapPinState sets a waypoint's alone, any non-zero as 1; GetMapPinState is -1 for anything
/// else. SetMapPatchState aborts the script, as the exe's null function does (waypatches.md).
#[test]
fn map_pins_are_waypoints_and_patches_abort() {
    use crate::test_support::call;
    use Value::{Int as I, Object as O};
    let mut world = World::default();
    let pin = world.add(ObjectType::Waypoint, "wp", "wp", world.module(), Vec3::ZERO);
    let c = world.add(ObjectType::Creature, "c", "c", world.module(), Vec3::ZERO);
    assert_eq!(call(&mut world, c, GET_MAP_PIN_STATE, &[O(pin)]), [I(0)]);
    call(&mut world, c, SET_MAP_PIN_STATE, &[O(pin), I(5)]);
    assert_eq!(call(&mut world, c, GET_MAP_PIN_STATE, &[O(pin)]), [I(1)]);
    call(&mut world, c, SET_MAP_PIN_STATE, &[O(c), I(1)]);
    assert_eq!(call(&mut world, c, GET_MAP_PIN_STATE, &[O(c)]), [I(-1)]);
    assert!(world.waypoint(c).is_none());
    let ops = vec![
        int(1),
        Op::Const(Value::Object(pin)),
        action(SET_MAP_PATCH_STATE, 2),
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let error = Machine::default()
        .run(&script, &mut crate::scripting::delivery::functions(&mut world))
        .unwrap_err();
    assert!(error.what.contains("-642"), "{error}");
}

/// OpenInventory(oObject, oPlayer, bCanAddItems), pushed last argument first: the stack left.
fn open_inventory(world: &mut World, object: u32, player: u32, can_add: i32) -> Vec<Value> {
    let o = |o: u32| Op::Const(Value::Object(o));
    call(world, vec![int(can_add), o(player), o(object)], OPEN_INVENTORY, 3).unwrap()
}

/// A placeable's cannot-add-items byte (+0x618): `None` for an object that is no placeable.
fn cannot_add(world: &World, object: u32) -> Option<i32> {
    world.placeable(object).map(|h| i32::from(h.container.cannot_add_items))
}

/// The constructor's +0x618 is 1 (`CCPlaceable::InitFields` 0x0074EA90, 0x0074EC94); OpenInventory with bCanAddItems
/// clears it, so the container emptied after stays usable, while one opened read-only is made not interactive
/// (0x0074E710).
#[test]
fn init_fields_0x0074ea90_cannot_add_is_cleared_only_by_open_inventory_with_can_add() {
    let mut world = World::default();
    let hero = world.hero();
    let chest = world.add(ObjectType::Placeable, "chest", "", OBJECT_INVALID, Vec3::ZERO);
    assert_eq!(cannot_add(&world, chest), Some(1));
    open_inventory(&mut world, chest, hero, 1);
    assert_eq!(cannot_add(&world, chest), Some(0));
    crate::game::items::loot::emptied(&mut crate::scripting::delivery::functions(&mut world).game, chest);
    assert!(world.standing(chest).unwrap().interaction.interactive);
    let other = world.add(ObjectType::Placeable, "other", "", OBJECT_INVALID, Vec3::ZERO);
    open_inventory(&mut world, other, hero, 0);
    assert_eq!(cannot_add(&world, other), Some(1));
    crate::game::items::loot::emptied(&mut crate::scripting::delivery::functions(&mut world).game, other);
    assert!(!world.standing(other).unwrap().interaction.interactive);
}

/// OpenInventory (0x0065FA40) sends the container and the can-add flag (0x0064DC00).
/// The host sees the latest request, including read-only after writable and vice versa.
#[test]
fn for_script_open_inventory_0x0064dc00_replaces_the_container_and_can_add_flag() {
    let mut world = World::default();
    let hero = world.hero();
    let chest = world.add(ObjectType::Placeable, "chest", "", OBJECT_INVALID, Vec3::ZERO);
    let store = world.add(ObjectType::Store, "store", "", OBJECT_INVALID, Vec3::ZERO);
    let other = world.add(ObjectType::Creature, "other", "", OBJECT_INVALID, Vec3::ZERO);
    for (container, given, can_add) in [
        (chest, 1, true),
        (store, 0, false),
        (chest, 1, true),
        (store, 1, true),
        (other, 1, true),
        (hero, 1, true),
        (store, 7, true),
        (store, -1, true),
        (store, 256, true),
        (store, 0, false),
    ] {
        assert!(open_inventory(&mut world, container, hero, given).is_empty());
        let ui = world.interface();
        assert_eq!(
            (ui.open_container, ui.open_container_can_add),
            (Some(container), can_add),
            "flag {given}"
        );
    }
}

/// OPENINVENTORY 0x0065FA40: a placeable's +0x618 is `bCanAddItems == 0` (`SETZ CL` at 0x0065FB24), so any non-zero
/// flag clears it and 0 sets it.
#[test]
fn open_inventory_0x0065fa40_a_placeable_s_cannot_add_is_the_flag_s_zero_test() {
    let mut world = World::default();
    let hero = world.hero();
    let chest = world.add(ObjectType::Placeable, "chest", "", OBJECT_INVALID, Vec3::ZERO);
    for (given, cannot, can_add) in [(5, 0, true), (0, 1, false), (-3, 0, true), (0, 1, false), (1, 0, true)] {
        open_inventory(&mut world, chest, hero, given);
        assert_eq!(cannot_add(&world, chest), Some(cannot), "bCanAddItems {given}");
        assert_eq!(world.interface().open_container, Some(chest));
        assert_eq!(world.interface().open_container_can_add, can_add);
    }
}

/// OPENINVENTORY 0x0065FA40: a creature or a store opened as the container has an inventory (vtable +0x34) but is no
/// placeable (vtable +0x24 null, the JZ at 0x0065FB1C): it is opened and gets no cannot-add mark.
#[test]
fn open_inventory_0x0065fa40_a_creature_container_opens_without_the_mark() {
    let mut world = World::default();
    let hero = world.hero();
    let other = world.add(ObjectType::Creature, "other", "", OBJECT_INVALID, Vec3::ZERO);
    open_inventory(&mut world, other, hero, 0);
    assert_eq!(world.interface().open_container, Some(other));
    assert!(!world.interface().open_container_can_add);
    assert_eq!(cannot_add(&world, other), None);
    // A store has an inventory too; the flag is a placeable's alone.
    let store = world.add(ObjectType::Store, "store", "", OBJECT_INVALID, Vec3::ZERO);
    open_inventory(&mut world, store, hero, 0);
    assert_eq!(world.interface().open_container, Some(store));
    assert_eq!(cannot_add(&world, store), None);
}

/// OPENINVENTORY 0x0065FA40 does nothing for a missing object (0x0065FADB) or one
/// without an inventory (0x0065FB0F), even when a different container is open.
#[test]
fn open_inventory_0x0065fa40_an_object_without_an_inventory_opens_nothing() {
    let mut world = World::default();
    let hero = world.hero();
    let item = world.add(ObjectType::Item, "item", "", OBJECT_INVALID, Vec3::ZERO);
    let waypoint = world.add(ObjectType::Waypoint, "wp", "", OBJECT_INVALID, Vec3::ZERO);
    for o in [item, waypoint, OBJECT_INVALID, 9999] {
        assert!(open_inventory(&mut world, o, hero, 1).is_empty());
        assert_eq!(world.interface().open_container, None);
        assert!(!world.interface().open_container_can_add);
        assert_eq!(cannot_add(&world, o), None);
    }
    open_inventory(&mut world, hero, hero, 0);
    for o in [item, waypoint, OBJECT_INVALID, 9999] {
        assert!(open_inventory(&mut world, o, hero, 1).is_empty());
        assert_eq!(world.interface().open_container, Some(hero));
        assert!(!world.interface().open_container_can_add);
    }
}

/// `CCObject::GetItemContainer` 0x00750EC0: the container is the object's own (`LEA EAX,[ECX+0x440]` at 0x00750EC4), so
/// two placeables are two containers: each opens as itself, and the mark OpenInventory puts on one is not on the other.
#[test]
fn get_item_container_0x00750ec0_each_object_is_its_own_container() {
    let mut world = World::default();
    let hero = world.hero();
    let a = world.add(ObjectType::Placeable, "chest", "", OBJECT_INVALID, Vec3::ZERO);
    let b = world.add(ObjectType::Placeable, "chest", "", OBJECT_INVALID, Vec3::ZERO);
    open_inventory(&mut world, a, hero, 1);
    assert_eq!(world.interface().open_container, Some(a));
    assert_eq!((cannot_add(&world, a), cannot_add(&world, b)), (Some(0), Some(1)));
    open_inventory(&mut world, b, hero, 1);
    assert_eq!(world.interface().open_container, Some(b));
    open_inventory(&mut world, a, hero, 0);
    assert_eq!(world.interface().open_container, Some(a));
    assert_eq!((cannot_add(&world, a), cannot_add(&world, b)), (Some(1), Some(0)));
}

/// OPENINVENTORY 0x0065FA40: a player that is no creature (GetCreatureById null, the JZ at 0x0065FAF3) leaves a
/// placeable unmarked and opens nothing, the placeable's mark as its constructor left it.
#[test]
fn open_inventory_0x0065fa40_a_player_that_is_no_creature_changes_nothing() {
    let mut world = World::default();
    let chest = world.add(ObjectType::Placeable, "chest", "", OBJECT_INVALID, Vec3::ZERO);
    let store = world.add(ObjectType::Store, "store", "", OBJECT_INVALID, Vec3::ZERO);
    let before = cannot_add(&world, chest);
    for player in [store, chest, OBJECT_INVALID] {
        assert!(open_inventory(&mut world, chest, player, 1).is_empty());
    }
    assert_eq!(world.interface().open_container, None);
    assert_eq!(cannot_add(&world, chest), before);
}

/// OPENINVENTORY 0x0065FA40: a first or second cell that is no object fails the command (-639, 0x0065FA80) before
/// anything is opened.
#[test]
fn open_inventory_0x0065fa40_a_cell_that_is_no_object_fails_the_command() {
    let o = |o: u32| Op::Const(Value::Object(o));
    let mut world = World::default();
    let hero = world.hero();
    let chest = world.add(ObjectType::Placeable, "chest", "", OBJECT_INVALID, Vec3::ZERO);
    for ops in [vec![int(1), o(hero), int(7)], vec![int(1), int(7), o(chest)]] {
        assert!(call(&mut world, ops, OPEN_INVENTORY, 3).is_err());
        assert_eq!(world.interface().open_container, None);
    }
}

/// RevealCurrentMap: no arguments; its result (0) is the command's status, nothing pushed.
fn reveal_current_map(world: &mut World) -> Vec<Value> {
    call(world, vec![], REVEAL_CURRENT_MAP, 0).unwrap()
}

/// `ScriptCommand::REVEALCURRENTMAP` 0x00665030: the controlled creature's area is filled (SetAllExplored(1) at
/// 0x0066504B), for the host to fill its grid. A second reveal of the same area leaves it fully explored: one record,
/// as filling every cell again changes nothing.
#[test]
fn revealcurrentmap_0x00665030_reveals_the_controlled_creatures_area_once() {
    let mut world = World::default();
    let hero = world.hero();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    world.put_in_area(hero, area);
    reveal_current_map(&mut world);
    assert_eq!(world.interface().revealed_maps, [area]);
    reveal_current_map(&mut world);
    assert_eq!(world.interface().revealed_maps, [area]);
}

/// The area is the controlled creature's (GetControlledCreatureArea 0x005D6B30), not the hero's, and no other.
#[test]
fn revealcurrentmap_0x00665030_reveals_the_controlled_not_the_heros_area() {
    let mut world = World::default();
    let hero = world.hero();
    let heros = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let theirs = world.add(ObjectType::Area, "b", "b", world.module(), Vec3::ZERO);
    world.put_in_area(hero, heros);
    let alf = world.add(ObjectType::Creature, "alf", "alf", theirs, Vec3::ZERO);
    crate::game::party::selection::set_selection(&mut world, alf, false);
    reveal_current_map(&mut world);
    assert_eq!(world.interface().revealed_maps, [theirs]);
}

/// No controlled creature, or an area id that is no area object (GetAreaById 0x005D5960 null): nothing (JZ at
/// 0x0066503D).
#[test]
fn revealcurrentmap_0x00665030_needs_a_controlled_creature_in_an_area() {
    let mut world = World::default();
    let hero = world.hero();
    // The hero's area id names a placeable: no area.
    let chest = world.add(ObjectType::Placeable, "chest", "chest", world.module(), Vec3::ZERO);
    world.put_in_area(hero, chest);
    reveal_current_map(&mut world);
    // An id that is no object.
    world.put_in_area(hero, 9999);
    reveal_current_map(&mut world);
    // Nobody controlled.
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    world.put_in_area(hero, area);
    world.party_state_mut().selection.put(&[]);
    reveal_current_map(&mut world);
    assert!(world.interface().revealed_maps.is_empty());
}

/// It pops nothing and pushes nothing (the return 0 at 0x00665050 is the command's status): a value the script had on
/// the stack stays, alone.
#[test]
fn revealcurrentmap_0x00665030_pops_and_pushes_nothing() {
    let mut world = World::default();
    let (_, stack) = run(&mut world, vec![int(7), action(REVEAL_CURRENT_MAP, 0), Op::Retn]);
    assert_eq!(stack, [Value::Int(7)]);
    assert!(reveal_current_map(&mut world).is_empty());
}

/// OpenItemUpgradeGUI (0x0065AC40) sends its screen request unconditionally. OpenFadeMap
/// (0x00665010) sends its request only when GetWorldMap (0x005D57E0) finds a module.
/// The requests reach the host in call order.
#[test]
fn item_upgrade_and_fade_map_requests_depend_on_the_module() {
    use crate::gui::panels::openers::ScreenAsk::FullScreen;
    for with_module in [true, false] {
        let mut world = World::default();
        if !with_module {
            let module = world.module();
            world.destroy(module);
        }
        let (_, stack) = run(
            &mut world,
            vec![
                int(7),
                action(OPEN_ITEM_UPGRADE_GUI, 0),
                action(OPEN_FADE_MAP, 0),
                Op::Retn,
            ],
        );
        assert_eq!(stack, [I(7)]);
        let mut expected = vec![FullScreen(Screen::ItemUpgrade)];
        if with_module {
            expected.push(FullScreen(Screen::FadeMap));
        }
        assert_eq!(world.interface().screen_asks, expected);
    }
}

/// `ForScript_OpenFadeMap` (0x007000A0) sends one SetFullScreenGUIMessage("FadeMap") (Messages::Send at 0x00700112) and
/// nothing else: no game mode is filed by it, the open container stays, no other screen is asked for.
#[test]
fn for_script_open_fade_map_0x007000a0_asks_nothing_but_the_fade_map() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Explore, true);
    world.interface_mut().open_container = Some(5);
    run(&mut world, vec![action(OPEN_FADE_MAP, 0), Op::Retn]);
    assert!(asked(&world, Screen::FadeMap));
    assert_eq!(world.interface().open_container, Some(5));
    assert!(!asked(&world, Screen::ItemUpgrade));
    assert_eq!(world.interface().store, None);
    world.tick(world.clock().now);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
    assert!(asked(&world, Screen::FadeMap), "kept until the host takes it");
}

/// OpenFadeMap pops nothing and pushes nothing (`XOR EAX,EAX` at 0x00665026 is the command's status, `RET 0x8`): a
/// value the script had on the stack stays below the following push, with a module and without one.
#[test]
fn openfademap_0x00665010_pops_and_pushes_nothing() {
    for with_module in [true, false] {
        let mut world = World::default();
        if !with_module {
            let module = world.module();
            world.destroy(module);
        }
        let (_, stack) = run(&mut world, vec![int(7), action(OPEN_FADE_MAP, 0), int(3), Op::Retn]);
        assert_eq!(stack, [I(7), I(3)], "with module: {with_module}");
        assert_eq!(asked(&world, Screen::FadeMap), with_module);
    }
}

/// A host whose install has two conversations that open.
struct Slides;

impl crate::world::game::Data for Slides {
    fn conversation_opens(&self, name: &str) -> bool {
        matches!(name, "epi_slides" | "cir_slides")
    }
}

/// Runs BeginSlideshow over `arg` with the `Slides` install, a 7 under it: the stack left, or the run's error.
fn begin_slideshow(world: &mut World, arg: Value) -> Result<Vec<Value>, String> {
    execute(
        world,
        Some(&Slides),
        vec![int(7), Op::Const(arg), action(BEGIN_SLIDESHOW, 1), Op::Retn],
    )
    .map(|(_, stack)| stack)
}

/// The conversations filed with the game mode controller (`SetGameMode(4, 1, data)` 0x006414A0), in the order asked.
fn conversations_asked(world: &World) -> Vec<crate::gui::ConversationRequest> {
    world
        .game_mode_controller()
        .requests()
        .iter()
        .filter_map(|r| match &r.data {
            Some(crate::gui::ModeData::Conversation(c)) => Some(c.clone()),
            _ => None,
        })
        .collect()
}

/// BeginSlideshow (0x0065DC30): a cell that is no resource fails the command (-639 at 0x0065DC94), and no conversation
/// is asked for.
#[test]
fn beginslideshow_0x0065dc30_fails_without_a_resource() {
    let mut world = World::default();
    assert!(begin_slideshow(&mut world, Value::Int(3)).is_err());
    assert!(world.game_mode_controller().requests().is_empty());
}

/// BeginSlideshow (0x0065DC30): the name is cut before its first '.' (find at 0x0065DCB5, Left at 0x0065DCC4); a name
/// with no '.' is kept whole (find answers npos, Left(npos) keeps it all).
#[test]
fn beginslideshow_0x0065dc30_cuts_the_name_at_its_first_dot() {
    for (given, asked) in [
        ("cir_slides.dlg.x", "cir_slides"),
        ("epi_slides.dlg.bak", "epi_slides"),
        ("epi_slides.dlg", "epi_slides"),
        ("epi_slides", "epi_slides"),
    ] {
        let mut world = World::default();
        assert_eq!(begin_slideshow(&mut world, slides(given)).unwrap(), [I(7)]);
        let files: Vec<String> = conversations_asked(&world).into_iter().map(|c| c.file).collect();
        assert_eq!(files, [asked], "{given}");
    }
}

/// BeginSlideshow (0x0065DC30): a conversation that does not open (Create null, JZ at 0x0065DCFB, answering null at
/// 0x0068CF81 in `GameModeDialogData::Create` 0x0068CEE0) asks for nothing, and the command still succeeds; an earlier
/// request is not touched.
#[test]
fn beginslideshow_0x0065dc30_asks_nothing_for_a_conversation_that_does_not_open() {
    let mut world = World::default();
    let stack = begin_slideshow(&mut world, slides("nothing_here.dlg")).unwrap();
    assert_eq!(stack, [Value::Int(7)]);
    assert!(world.game_mode_controller().requests().is_empty());
    begin_slideshow(&mut world, slides("cir_slides")).unwrap();
    begin_slideshow(&mut world, slides("nothing_here")).unwrap();
    let files: Vec<String> = conversations_asked(&world).into_iter().map(|c| c.file).collect();
    assert_eq!(files, ["cir_slides"]);
}

/// `GameModeDialogData::Create` (0x0068CEE0): the force byte is the caller's (0x0068CF6A). BeginSlideshow passes 1 and
/// no participants (`Create(-1, -1, name, 1)`), and files the request itself before it returns (`SetGameMode(4, 1,
/// data)` 0x006414A0, the CALL inside 0x0065DC30): the controller's queue holds the forced dialogue request as soon as
/// the command has run, with no step of the host between, and a second slideshow is queued behind the first.
#[test]
fn game_mode_dialog_data_create_0x0068cee0_files_a_slideshow_forced() {
    let mut world = World::default();
    begin_slideshow(&mut world, slides("epi_slides")).unwrap();
    begin_slideshow(&mut world, slides("cir_slides.dlg")).unwrap();
    let slideshow = |file: &str| {
        crate::gui::ModeData::Conversation(crate::gui::ConversationRequest {
            owner: OBJECT_INVALID,
            other: OBJECT_INVALID,
            tag: String::new(),
            file: file.to_owned(),
            forced: true,
        })
    };
    let filed: Vec<(GameMode, bool, Option<crate::gui::ModeData>)> = world
        .game_mode_controller()
        .requests()
        .iter()
        .map(|r| (r.mode, r.force, r.data.clone()))
        .collect();
    assert_eq!(
        filed,
        [
            (GameMode::Dialog, true, Some(slideshow("epi_slides"))),
            (GameMode::Dialog, true, Some(slideshow("cir_slides"))),
        ]
    );
}
