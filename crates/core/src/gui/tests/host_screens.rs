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

/// The constructor's +0x618 is 1 (`CCPlaceable::InitFields` 0x0074EA90, 0x0074EC94); OpenInventory with bCanAddItems clears
/// it, so the container emptied after stays usable, while one opened read-only is made not interactive (0x0074E710).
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

/// `ShowContainerGUIMessage::ForScript_OpenInventory` 0x0064DC00: the message carries the container as given (+4,
/// 0x0064DC10), whichever object with an inventory it is.
#[test]
fn for_script_open_inventory_0x0064dc00_carries_the_container_as_given() {
    let mut world = World::default();
    let hero = world.hero();
    let chest = world.add(ObjectType::Placeable, "chest", "", OBJECT_INVALID, Vec3::ZERO);
    let store = world.add(ObjectType::Store, "store", "", OBJECT_INVALID, Vec3::ZERO);
    let other = world.add(ObjectType::Creature, "other", "", OBJECT_INVALID, Vec3::ZERO);
    for container in [chest, store, other, hero] {
        open_inventory(&mut world, container, hero, 1);
        assert_eq!(world.interface().open_container, Some(container));
    }
}

/// 0x0064DC00 stores the canAdd byte (+8, 0x0064DC19) that OpenInventory makes of bCanAddItems != 0: any non-zero int
/// is can-add, 0 read-only, for every kind of container.
#[test]
fn for_script_open_inventory_0x0064dc00_carries_can_add_as_any_non_zero() {
    let mut world = World::default();
    let hero = world.hero();
    let store = world.add(ObjectType::Store, "store", "", OBJECT_INVALID, Vec3::ZERO);
    for (given, can_add) in [(1, true), (7, true), (-1, true), (256, true), (0, false)] {
        open_inventory(&mut world, store, hero, given);
        assert_eq!(
            world.interface().open_container_can_add,
            can_add,
            "bCanAddItems {given}"
        );
    }
}

/// A later message replaces the earlier: the container and its flag are the last OpenInventory's, not kept from before.
#[test]
fn for_script_open_inventory_0x0064dc00_a_later_message_replaces_the_earlier() {
    let mut world = World::default();
    let hero = world.hero();
    let chest = world.add(ObjectType::Placeable, "chest", "", OBJECT_INVALID, Vec3::ZERO);
    let store = world.add(ObjectType::Store, "store", "", OBJECT_INVALID, Vec3::ZERO);
    open_inventory(&mut world, chest, hero, 1);
    open_inventory(&mut world, store, hero, 0);
    assert_eq!(world.interface().open_container, Some(store));
    assert!(!world.interface().open_container_can_add);
    open_inventory(&mut world, chest, hero, 1);
    assert_eq!(world.interface().open_container, Some(chest));
    assert!(world.interface().open_container_can_add);
}

/// OPENINVENTORY 0x0065FA40: a placeable's +0x618 is `bCanAddItems == 0` (`SETZ CL` at 0x0065FB24), so any non-zero
/// flag clears it and 0 sets it.
#[test]
fn open_inventory_0x0065fa40_a_placeable_s_cannot_add_is_the_flag_s_zero_test() {
    let mut world = World::default();
    let hero = world.hero();
    let chest = world.add(ObjectType::Placeable, "chest", "", OBJECT_INVALID, Vec3::ZERO);
    for (given, cannot) in [(5, 0), (0, 1), (-3, 0), (0, 1), (1, 0)] {
        open_inventory(&mut world, chest, hero, given);
        assert_eq!(cannot_add(&world, chest), Some(cannot), "bCanAddItems {given}");
        assert_eq!(world.interface().open_container, Some(chest));
        assert_eq!(world.interface().open_container_can_add, given != 0);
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

/// OPENINVENTORY 0x0065FA40: an item and a waypoint have no inventory (vtable +0x34 null, the JZ at 0x0065FB0F): nothing is
/// opened and an open container stays.
#[test]
fn open_inventory_0x0065fa40_an_object_without_an_inventory_opens_nothing() {
    let mut world = World::default();
    let hero = world.hero();
    let item = world.add(ObjectType::Item, "item", "", OBJECT_INVALID, Vec3::ZERO);
    let waypoint = world.add(ObjectType::Waypoint, "wp", "", OBJECT_INVALID, Vec3::ZERO);
    for o in [item, waypoint] {
        open_inventory(&mut world, o, hero, 1);
        assert_eq!(world.interface().open_container, None);
        assert_eq!(cannot_add(&world, o), None);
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

/// OPENINVENTORY 0x0065FA40: an id that is no object (GetObjectById null, the JZ at 0x0065FADB) opens nothing.
#[test]
fn open_inventory_0x0065fa40_no_object_opens_nothing() {
    let mut world = World::default();
    let hero = world.hero();
    open_inventory(&mut world, OBJECT_INVALID, hero, 1);
    open_inventory(&mut world, 9999, hero, 1);
    assert_eq!(world.interface().open_container, None);
    assert!(!world.interface().open_container_can_add);
}

/// OPENINVENTORY 0x0065FA40: a player that is no creature (GetCreatureById null, the JZ at 0x0065FAF3) leaves a placeable
/// unmarked and opens nothing, the placeable's mark as its constructor left it.
#[test]
fn open_inventory_0x0065fa40_a_player_that_is_no_creature_changes_nothing() {
    let mut world = World::default();
    let chest = world.add(ObjectType::Placeable, "chest", "", OBJECT_INVALID, Vec3::ZERO);
    let store = world.add(ObjectType::Store, "store", "", OBJECT_INVALID, Vec3::ZERO);
    let before = cannot_add(&world, chest);
    for player in [store, chest, OBJECT_INVALID] {
        open_inventory(&mut world, chest, player, 1);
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

/// OPENINVENTORY 0x0065FA40 answers 0 and pushes nothing (`XOR EAX,EAX` at 0x0065FB73), whether it opens or not.
#[test]
fn open_inventory_0x0065fa40_pushes_nothing() {
    let mut world = World::default();
    let hero = world.hero();
    let chest = world.add(ObjectType::Placeable, "chest", "", OBJECT_INVALID, Vec3::ZERO);
    for (object, player) in [(chest, hero), (9999, hero), (chest, OBJECT_INVALID)] {
        assert!(open_inventory(&mut world, object, player, 1).is_empty());
    }
}

/// RevealCurrentMap: no arguments; its result (0) is the command's status, nothing pushed.
fn reveal_current_map(world: &mut World) -> Vec<Value> {
    call(world, vec![], REVEAL_CURRENT_MAP, 0).unwrap()
}

/// `ScriptCommand::REVEALCURRENTMAP` 0x00665030: the controlled creature's area is filled (SetAllExplored(1) at
/// 0x0066504B), for the host to fill its grid. A second reveal of the same area leaves it fully explored: one record, as
/// filling every cell again changes nothing.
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
    assert_eq!(crate::game::party::selection::controlled(world.party_state()), alf);
    reveal_current_map(&mut world);
    assert_eq!(world.interface().revealed_maps, [theirs]);
}

/// No controlled creature, or an area id that is no area object (GetAreaById 0x005D5960 null): nothing (JZ at 0x0066503D).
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
    assert_eq!(
        crate::game::party::selection::controlled(world.party_state()),
        OBJECT_INVALID
    );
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

#[test]
fn item_upgrade_and_fade_map_are_asked_of_the_host() {
    let mut world = World::default();
    let (log, stack) = run(
        &mut world,
        vec![action(OPEN_ITEM_UPGRADE_GUI, 0), action(OPEN_FADE_MAP, 0), Op::Retn],
    );
    assert!(stack.is_empty());
    assert!(asked(&world, Screen::ItemUpgrade));
    assert!(asked(&world, Screen::FadeMap));
    assert_eq!(log, ["gui: item upgrade", "gui: fade map"]);
}

/// OpenItemUpgradeGUI (0x0065AC40) pops nothing and pushes nothing (the return 0 at 0x0065ACC1 is the command's status):
/// a value the script had on the stack stays, alone.
#[test]
fn openitemupgradegui_0x0065ac40_pops_and_pushes_nothing() {
    let mut world = World::default();
    let (_, stack) = run(&mut world, vec![int(7), action(OPEN_ITEM_UPGRADE_GUI, 0), Op::Retn]);
    assert_eq!(stack, [Value::Int(7)]);
    assert!(asked(&world, Screen::ItemUpgrade));
}

/// The SetFullScreenGUIMessage("ItemUpgrade") is sent with no test of anything (Messages::Send, CALL at 0x0065AC9A):
/// even with no module, unlike OpenFadeMap, the screen is asked for.
#[test]
fn openitemupgradegui_0x0065ac40_asks_the_screen_unconditionally() {
    let mut world = World::default();
    let module = world.module();
    world.destroy(module);
    let (_, stack) = run(
        &mut world,
        vec![action(OPEN_ITEM_UPGRADE_GUI, 0), action(OPEN_FADE_MAP, 0), Op::Retn],
    );
    assert!(stack.is_empty());
    assert!(asked(&world, Screen::ItemUpgrade));
    assert!(!asked(&world, Screen::FadeMap));
}

/// OpenFadeMap (0x00665010) with a module: `GetWorldMap` (0x005D57E0) answers the module's map, the `JZ` at 0x0066501D
/// is not taken and `ForScript_OpenFadeMap` (0x007000A0) asks for the full-screen GUI FadeMap.
#[test]
fn openfademap_0x00665010_asks_the_fade_map_with_a_module() {
    let mut world = World::default();
    assert!(world.get(world.module()).is_some());
    assert!(!asked(&world, Screen::FadeMap));
    run(&mut world, vec![action(OPEN_FADE_MAP, 0), Op::Retn]);
    assert!(asked(&world, Screen::FadeMap));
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

/// Without a module `GetWorldMap` answers null (0x005D57ED..0x005D57FF) and the `JZ` at 0x0066501D skips
/// `ForScript_OpenFadeMap`: no screen is asked for, and the command still returns 0, so the script goes on.
#[test]
fn openfademap_0x00665010_asks_nothing_without_a_module() {
    let mut world = World::default();
    let module = world.module();
    world.destroy(module);
    let (_, stack) = run(&mut world, vec![action(OPEN_FADE_MAP, 0), int(3), Op::Retn]);
    assert!(!asked(&world, Screen::FadeMap));
    assert_eq!(stack, [Value::Int(3)]);
}

/// OpenFadeMap pops nothing and pushes nothing (`XOR EAX,EAX` at 0x00665026 is the command's status, `RET 0x8`): a
/// value the script had on the stack stays, alone, with a module and without one.
#[test]
fn openfademap_0x00665010_pops_and_pushes_nothing() {
    for with_module in [true, false] {
        let mut world = World::default();
        if !with_module {
            let module = world.module();
            world.destroy(module);
        }
        let (_, stack) = run(&mut world, vec![int(7), action(OPEN_FADE_MAP, 0), Op::Retn]);
        assert_eq!(stack, [Value::Int(7)], "with module: {with_module}");
        assert_eq!(asked(&world, Screen::FadeMap), with_module);
    }
}

/// A host whose install has two conversations that open.
struct Slides;

impl crate::world::game::Data for Slides {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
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

/// BeginSlideshow (0x0065DC30): a cell that is no resource fails the command (-639 at 0x0065DC94), and no conversation is
/// asked for.
#[test]
fn beginslideshow_0x0065dc30_fails_without_a_resource() {
    let mut world = World::default();
    assert!(begin_slideshow(&mut world, Value::Int(3)).is_err());
    assert_eq!(world.interface().slideshow, None);
}

/// BeginSlideshow (0x0065DC30): the name is cut before its first '.' (find at 0x0065DCB5, Left at 0x0065DCC4); a name
/// with no '.' is kept whole (find answers npos, Left(npos) keeps it all).
#[test]
fn beginslideshow_0x0065dc30_cuts_the_name_at_its_first_dot() {
    for (given, asked) in [
        ("cir_slides.dlg.x", "cir_slides"),
        ("epi_slides.dlg.bak", "epi_slides"),
        ("epi_slides", "epi_slides"),
    ] {
        let mut world = World::default();
        begin_slideshow(&mut world, slides(given)).unwrap();
        assert_eq!(world.interface().slideshow.as_deref(), Some(asked), "{given}");
    }
}

/// BeginSlideshow (0x0065DC30): a conversation that opens is asked for (Create, then SetGameMode(4, 1, data) at
/// 0x0065DD0E); the command answers 0 and pushes nothing, the value under it left alone.
#[test]
fn beginslideshow_0x0065dc30_asks_for_a_conversation_that_opens_and_pushes_nothing() {
    let mut world = World::default();
    let stack = begin_slideshow(&mut world, slides("epi_slides.dlg")).unwrap();
    assert_eq!(stack, [Value::Int(7)]);
    assert_eq!(world.interface().slideshow.as_deref(), Some("epi_slides"));
}

/// BeginSlideshow (0x0065DC30): a conversation that does not open (Create null, JZ at 0x0065DCFB, answering null at
/// 0x0068CF81 in `GameModeDialogData::Create` 0x0068CEE0) asks for nothing, and the command still succeeds; an earlier
/// request is not touched.
#[test]
fn beginslideshow_0x0065dc30_asks_nothing_for_a_conversation_that_does_not_open() {
    let mut world = World::default();
    let stack = begin_slideshow(&mut world, slides("nothing_here.dlg")).unwrap();
    assert_eq!(stack, [Value::Int(7)]);
    assert_eq!(world.interface().slideshow, None);
    world.interface_mut().slideshow = Some("cir_slides".into());
    begin_slideshow(&mut world, slides("nothing_here")).unwrap();
    assert_eq!(world.interface().slideshow.as_deref(), Some("cir_slides"));
}

/// `GameModeDialogData::Create` (0x0068CEE0): the force byte is the caller's (0x0068CF6A). BeginSlideshow passes 1, so its
/// conversation is filed as the forced slideshow request, never as an unforced BeginConversation one (`world.conversation`).
#[test]
fn game_mode_dialog_data_create_0x0068cee0_files_a_slideshow_forced() {
    let mut world = World::default();
    begin_slideshow(&mut world, slides("epi_slides")).unwrap();
    assert_eq!(world.interface().slideshow.as_deref(), Some("epi_slides"));
    world.ask_slideshow();
    let filed: Vec<bool> = world
        .game_mode_controller()
        .requests()
        .iter()
        .map(|r| matches!(&r.data, Some(crate::gui::ModeData::Conversation(c)) if c.forced))
        .collect();
    assert_eq!(filed, [true], "one request, forced");
}
