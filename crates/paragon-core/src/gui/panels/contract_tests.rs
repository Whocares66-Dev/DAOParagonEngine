//! The panels' contract, asked at its boundary: what a script and a player observe of the panels a script opens (the
//! store, the Chanter's board, crafting, the item upgrade, the Fade map), from the script command to the scene shown
//! and closed.

use crate::gui::GameMode;
use crate::gui::full_screen::{GuiModeFollow, Screen};
use crate::gui::panels::openers::{ScreenAsk, take_screen_asks};
use crate::gui::tree::{IN_GAME, Tree};
use crate::scripting::commands::names::{
    OPEN_FADE_MAP, OPEN_INVENTORY, OPEN_ITEM_UPGRADE_GUI, OPEN_STORE, SHOW_CHANTERS_GUI, SHOW_CRAFTING_GUI,
};
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::test_support::call;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// A frame's host that asks nothing of the app: the switch alone.
struct NoHost;
impl crate::game_modes::game_mode_controller::FrameHost for NoHost {}

/// A world in explore, its request taken by the controller's update, with a store placed in it.
fn explore() -> (World, u32) {
    let (mut w, area) = crate::test_support::world();
    w.set_game_mode(GameMode::Explore, true);
    w.update_game_mode(&mut NoHost);
    let store = w.add(ObjectType::Store, "store", "store", area, crate::math::Vec3::ZERO);
    (w, store)
}

/// A tree in the game with no screen up.
fn in_game() -> Tree {
    Tree {
        front_end: IN_GAME,
        ..Default::default()
    }
}

/// Every message the scripts filed, handled in order, then the GUI mode they asked for entered: the scenes shown.
fn deliver(t: &mut Tree, w: &mut World) -> Vec<Screen> {
    let mut shown: Vec<Screen> = take_screen_asks(w)
        .into_iter()
        .filter_map(|ask| t.handle_screen_ask(w, ask))
        .collect();
    shown.extend(enter_gui(t, w));
    shown
}

/// The GUI mode as the host's frames make it: asked for by the screen kept as its own (`SetFullScreenGUIMessage`
/// 0x0060B260), entered where the current mode gives way, and that screen shown by its enter (`GameModeGUI::Enter`
/// 0x007187D0): the scene shown.
fn enter_gui(t: &mut Tree, w: &mut World) -> Option<Screen> {
    let mut follow = GuiModeFollow::default();
    t.follow_gui_mode(w, &mut follow);
    t.full_screens.take_changes();
    w.update_game_mode(t);
    t.full_screens
        .take_changes()
        .into_iter()
        .find_map(|(s, up)| up.then_some(s))
}

/// Each panel's command sends its scene's message once (OpenStore through OpenStoreMessage 0x007EB9D0, ShowChantersGUI
/// 0x00662F40, ShowCraftingGUI 0x00663AB0 through 0x0060B300, OpenItemUpgradeGUI 0x0065AC40, OpenFadeMap through
/// 0x007000A0): handled, the GUI mode's enter puts the scene up alone (`SetFullScreenGUIMessage` 0x0060B260,
/// `ShowOnlyFullScreen` 0x00611740);
/// closed by the player, it stays closed, as the message was handled once.
#[test]
fn each_panels_command_opens_its_scene_once() {
    let cases: [(&str, u16, Screen); 5] = [
        ("OpenStore", OPEN_STORE, Screen::Store),
        ("ShowChantersGUI", SHOW_CHANTERS_GUI, Screen::Chanters),
        ("ShowCraftingGUI", SHOW_CRAFTING_GUI, Screen::Crafting),
        ("OpenItemUpgradeGUI", OPEN_ITEM_UPGRADE_GUI, Screen::ItemUpgrade),
        ("OpenFadeMap", OPEN_FADE_MAP, Screen::FadeMap),
    ];
    for (name, command, screen) in cases {
        let (mut w, store) = explore();
        let hero = w.hero();
        let args = match command {
            OPEN_STORE => vec![O(store)],
            SHOW_CHANTERS_GUI => vec![I(3)],
            SHOW_CRAFTING_GUI => vec![I(100061)],
            _ => vec![],
        };
        call(&mut w, hero, command, &args);
        let mut t = in_game();
        assert_eq!(deliver(&mut t, &mut w), [screen], "{name}");
        assert_eq!(t.full_screens.ids(), [screen], "{name}: alone on the stack");
        let mut world = w;
        t.handle_message_hide_full_screen_gui_message(&mut world, true);
        assert!(!t.up(screen), "{name}: closed");
        assert!(deliver(&mut t, &mut world).is_empty(), "{name}: not asked again");
        assert!(!t.up(screen), "{name}: stays closed");
    }
}

/// A panel's message is `SetFullScreenGUIMessage`, which shows its scene alone (0x00611740): every screen up is closed,
/// the loot panel (the inventory's container view) with them.
#[test]
fn a_panel_opened_closes_every_screen_up() {
    let (mut w, store) = explore();
    let hero = w.hero();
    let mut t = in_game();
    t.full_screens.show_only(Screen::Inventory);
    w.interface_mut().open_container = Some(store);
    call(&mut w, hero, OPEN_STORE, &[O(store)]);
    assert_eq!(deliver(&mut t, &mut w), [Screen::Store]);
    assert_eq!(t.full_screens.ids(), [Screen::Store]);
    assert!(!t.up(Screen::Inventory));
    assert_eq!(w.interface().open_container, None);
    assert_eq!(
        w.interface().store,
        Some(store),
        "the store stays bound as the data tree's `Store`"
    );
}

/// A panel asked from a conversation's line (a merchant's "show me your wares") waits for the conversation: the GUI
/// mode's request is held while a conversation or a cutscene runs (`GameModeController::TakeRequest` 0x00640C60), and
/// the scene is kept as the mode's screen (`GameModeGUI::SetScreen` 0x007183C0), shown when that mode is over.
#[test]
fn a_panel_asked_in_a_conversation_shows_when_it_ends() {
    let (mut w, store) = explore();
    let hero = w.hero();
    w.ask_and_take(GameMode::Dialog, true);
    call(&mut w, hero, OPEN_STORE, &[O(store)]);
    let mut t = in_game();
    assert!(
        deliver(&mut t, &mut w).is_empty(),
        "nothing shown under the conversation"
    );
    assert!(!t.up(Screen::Store));
    assert_eq!(t.full_screens.take_waiting(), Some(Screen::Store));
}

/// A container opened from a conversation's line (the Aeducan shield's sarcophagus: a reply's plot action calls
/// OpenInventory) is the loot panel once the conversation is over. The message's handler sets the container as it is
/// asked (`HandleMessage_ShowInventoryGUIMessage` 0x0060C530) and the inventory is only kept as the GUI mode's screen
/// (`GameModeGUI::SetScreen` 0x007183C0); the mode's enter shows it (`GameModeGUI::Enter` 0x007187D0), which closes no
/// loot panel, so the container stays the panel's. Another screen shown alone over the panel pops it
/// (`ShowOnlyFullScreen` 0x00611740) and lets the container go.
#[test]
fn a_container_opened_in_a_conversation_is_the_loot_panel_when_it_ends() {
    use crate::gui::system::handle_message_show_container_gui_message;
    let (mut w, _) = explore();
    let hero = w.hero();
    let area = w.place(hero).unwrap().area;
    let chest = w.add(ObjectType::Placeable, "chest", "chest", area, crate::math::Vec3::ZERO);
    w.ask_and_take(GameMode::Dialog, true);
    call(&mut w, hero, OPEN_INVENTORY, &[O(chest), O(hero), I(0)]);
    let mut t = in_game();
    assert!(
        deliver(&mut t, &mut w).is_empty(),
        "nothing shown under the conversation"
    );
    assert_eq!(w.interface().open_container, Some(chest));
    // The conversation over, the GUI mode it held enters and shows the kept screen: the inventory was not up, so no
    // loot panel is closed.
    assert!(w.mark_dialogue_finished());
    w.update_game_mode(&mut t);
    assert_eq!(w.game_mode_controller().mode(), GameMode::Gui);
    assert_eq!(t.top(), Screen::Inventory);
    assert_eq!(w.interface().hud, crate::gui::views::Hud::Panel);
    assert_eq!(w.interface().open_container, Some(chest));
    assert_eq!(handle_message_show_container_gui_message(&w), Some((chest, false)));
    // Another screen shown alone pops the panel that is now up: its container is let go.
    let inventory_was_up = t.up(Screen::Inventory);
    let status = w.world_map().gui_status();
    let shown = t.handle_message_set_full_screen_gui_message(Screen::Journal.name(), status, GameMode::Gui);
    assert_eq!(shown, Some(Screen::Journal));
    assert!(Tree::shown_alone_lets_container_go(Screen::Journal, inventory_was_up));
    // The inventory shown again over itself as the panel closes the panel first.
    assert!(Tree::shown_alone_lets_container_go(Screen::Inventory, true));
}

/// ShowCraftingGUI's skill is the crafting scene's Skill, set before anything else (0x0060B34D): of two calls the later
/// skill is the one the screen shows, and a call while the screen is up changes its tab and opens nothing (0x0060B34F),
/// over the movie's own write of the tab. Closed, the scene's recipes are emptied and its Skill kept
/// (`GUICrafting::Close` 0x00727BF0).
#[test]
fn crafting_shows_the_last_skill_and_a_shown_screen_only_changes_its_tab() {
    let (mut w, _) = explore();
    let hero = w.hero();
    call(&mut w, hero, SHOW_CRAFTING_GUI, &[I(5)]);
    call(&mut w, hero, SHOW_CRAFTING_GUI, &[I(9)]);
    let mut t = in_game();
    assert_eq!(
        deliver(&mut t, &mut w),
        [Screen::Crafting],
        "the second call opens nothing"
    );
    assert_eq!(t.get("GUICrafting.Skill").as_deref(), Some("9"));
    t.written.insert("GUICrafting.Skill".into(), "100061".into());
    assert_eq!(
        t.handle_screen_ask(&mut w, ScreenAsk::Crafting { skill: 7 }),
        None,
        "up already"
    );
    assert_eq!(t.get("GUICrafting.Skill").as_deref(), Some("7"));
    t.crafting.recipes.push(Default::default());
    t.close_panel(Screen::Crafting);
    assert!(t.crafting.recipes.is_empty());
    assert_eq!(t.crafting.skill, 7);
}

/// The scenes' shows: the store's views and the inventory's backpack view are made anew, with the constructor's filter,
/// all items (`GUIStore::OnShow` 0x007296B0, `GUIInventory::OnShow` 0x00731280, 0x007FAEB0), whichever screen chose the
/// tab last; the Chanter's board shows the journal's, as ShowChantersGUI built it (0x00662F40), and is let go with its
/// scene.
#[test]
fn a_panels_show_reads_what_its_command_made() {
    let (mut w, _) = explore();
    let hero = w.hero();
    let mut t = in_game();
    t.category = 2;
    t.show_panel(&w, Screen::Store);
    assert_eq!(t.category, crate::gui::panels::item_list::ALL_ITEMS_KEY);
    t.category = 3;
    t.show_panel(&w, Screen::Inventory);
    assert_eq!(
        t.category,
        crate::gui::panels::item_list::ALL_ITEMS_KEY,
        "the inventory's"
    );
    call(&mut w, hero, SHOW_CHANTERS_GUI, &[I(3)]);
    assert_eq!(deliver(&mut t, &mut w), [Screen::Chanters]);
    t.show_panel(&w, Screen::Chanters);
    assert_eq!(t.chanters, *w.chanter_board());
    assert!(t.get("Journal.ChanterBoard.Header").is_some());
    t.close_panel(Screen::Chanters);
    assert_eq!(t.chanters, None);
}
