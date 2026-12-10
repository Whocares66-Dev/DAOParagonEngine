use crate::gui::tutorials::send_training_event;
use crate::scripting::commands::Functions;
use crate::scripting::events::EventData;

/// script.ldf's `EVENT_TYPE_GUI_OPENED`, raised with the scene's `GUI_*` id as int 0.
pub const GUI_OPENED: i32 = 84;
pub(super) const TRAINING_GUI_TACTICS_OPENED: i32 = 1061;
pub(super) const TRAINING_GUI_LEVELUP_OPENED: i32 = 1062;
pub(super) const TRAINING_GUI_INVENTORY_OPENED: i32 = 1063;
/// script.ldf's `GUI_INVENTORY`, `GUI_LEVEL_UP` and `GUI_TACTICS`.
pub(super) const GUI_INVENTORY: i32 = 8;
pub(super) const GUI_LEVEL_UP: i32 = 46;
pub(super) const GUI_TACTICS: i32 = 23;

/// The training event a scene raises after EVENT_TYPE_GUI_OPENED, to the player's object
/// (`ShowScene`, 0x0060AEB0, DAOLib dev/GUI.md): the inventory's unless it is a container view, the level-up's,
/// the tactics'.
pub(in crate::gui) fn training_event(scene: i32, container: bool) -> Option<i32> {
    match scene {
        GUI_INVENTORY if !container => Some(TRAINING_GUI_INVENTORY_OPENED),
        GUI_LEVEL_UP => Some(TRAINING_GUI_LEVELUP_OPENED),
        GUI_TACTICS => Some(TRAINING_GUI_TACTICS_OPENED),
        _ => None,
    }
}

/// The int 0 of EVENT_TYPE_GUI_OPENED: the scene's id, except the inventory (8) as a container's view, which sends 2
/// (`ShowScene` 0x0060AEB0, GUI.md).
pub(in crate::gui) fn gui_opened_int(scene: i32, container: bool) -> i32 {
    if scene == GUI_INVENTORY && container { 2 } else { scene }
}

/// A GUI scene has been shown: the one place a screen opening is told to the scripts. The host calls this where its
/// screen goes up (the engine's `ShowScene(id)`, 0x0060AEB0, which every opening goes through: a script's
/// ShowChantersGUI/OpenStore/OpenInventory, a key's toggle, a mode's own screen). Does nothing for a scene already
/// shown; otherwise raises EVENT_TYPE_GUI_OPENED (84), `scene` its int 0 (script.ldf's `GUI_*`, 22 for the Chanter's
/// board), delivered at once (`AIMaster::DeliverNow`, 0x0064AD80) with the module as sender and receiver and the
/// event's field +4 the module (DAOLib dev/GUI.md, "ShowScene"), then the scene's training event through the tutorial
/// control ([`send_training_event`]). Scene 8 (the inventory) as a container view sends int 0 = 2, not 8
/// ([`gui_opened_int`]). `container` says the inventory is a container's view. Returns whether it was raised.
pub fn gui_opened(f: &mut Functions<'_>, scene: i32, container: bool) -> bool {
    if scene < 0 || !f.game.world.interface_mut().gui_shown.insert(scene) {
        return false;
    }
    let module = f.game.world.module();
    let mut e = EventData::new(GUI_OPENED);
    e.creator = module;
    e.target = module;
    e.data.set_ints(vec![super::gui_opened_int(scene, container)]);
    if let Err(error) = f.run_on_object(module, e) {
        f.game.print(format!("GUI_OPENED {scene}: {error}"));
    }
    // The scene's training event goes through the tutorial control (`TutorialControl::SendEvent(kind, 0)` at
    // 0x0060AEB0's tail), so only a training step waiting for it hears it, on the controlled creature.
    if let Some(kind) = super::training_event(scene, container) {
        send_training_event(&mut f.game, kind, None);
    }
    true
}

/// A GUI scene has been closed or hidden: its shown byte is clear, so opening it again raises the event again.
pub fn gui_closed(world: &mut crate::world::World, scene: i32) {
    world.interface_mut().gui_shown.remove(&scene);
}

/// `GUI::DragonAgeGUISystem::HandleMessage_GoToGuiWithFollowerMessage` (0x0060B430), from the message's text `<scene>
/// <follower>` (the fscommand's argument order: the scene's name, +4, then the creature's id, +0x20, which the movie
/// passes as a number). Only for a creature of the party's pool (`CCParty::IsInPartyPool` 0x006316F0, the test at
/// 0x0060B46C): the answer is the scene to make the full-screen GUI (a `SetFullScreenGUIMessage` of the name, sent at
/// 0x0060B4A0) and the follower the next GUI mode opens on (`SetFollowerForGui` 0x00606C60, the GUI system's +0x1F4,
/// set first at 0x0060B47A). None, nothing done, for a creature outside the pool or a text with no creature. The
/// message is answered handled either way.
pub fn go_to_gui_with_follower<'a>(text: &'a str, pool: &[u32]) -> Option<(&'a str, u32)> {
    let mut words = text.split_whitespace();
    let scene = words.next()?;
    let follower = words.next()?.parse::<f64>().ok()? as i64 as u32;
    pool.contains(&follower).then_some((scene, follower))
}

/// `GUI::DragonAgeGUISystem::HandleMessage_ShowContainerGUIMessage` 0x0060C670: OpenInventory's container message
/// becomes a ShowInventoryGUIMessage with its container flag set (0x0060C6B3), so the inventory (scene 8) opens as the
/// container's view. The panel gets the message's own canAdd byte (+8, copied to +0xC at 0x0060C6BC, which 0x0060C530
/// hands scene 8's +0x24C) for any container, a creature or a store as well as a placeable, and not the placeable's
/// +0x618. Here: the container OpenInventory opened, while it is still there, with that byte.
pub fn handle_message_show_container_gui_message(w: &crate::world::World) -> Option<(u32, bool)> {
    w.interface()
        .open_container
        .filter(|c| w.get(*c).is_some())
        .map(|c| (c, w.interface().open_container_can_add))
}

/// Whether a creation screen's message raises an event that changes the hero (its choices, points and abilities).
pub fn changes_hero(message: &str) -> bool {
    matches!(
        message.split_once(' ').map_or(message, |(name, _)| name),
        "GUICharGen.CharGenStart"
            | "GUICharGen.CharGenSelectGender"
            | "GUICharGen.CharGenSelectRace"
            | "GUICharGen.CharGenSelectClass"
            | "GUICharGen.CharGenSelectSpecialization"
            | "GUICharGen.CharGenSelectBackground"
            | "GUICharGen.CharGenAssignAttribute"
            | "GUICharGen.CharGenAssignAbility"
    )
}

/// The creature `GoToLevelUp` (0x0060C700) raises its event for: the controlled one where the message's flag is set and
/// that creature's +0xB84 says it may, else the message's where it can level up.
pub fn levelup_target(
    controlled: u32,
    controlled_may: bool,
    flagged: bool,
    asked: Option<u32>,
    can_level_up: impl Fn(u32) -> bool,
) -> Option<u32> {
    if controlled_may && flagged {
        return Some(controlled);
    }
    asked.filter(|c| can_level_up(*c))
}

/// Whether a load leaves GameModeGUI's `+0x95` cleared: `GameModeLoading::SetLoadKind` (0x006C63F0, for the kinds 4, 5
/// and 7 at 0x006C647A, 0x006C64AC and 0x006C64CF) calls `UseWorldMapAsScreen` (0x006C6060), which clears it only with
/// the world map's scene shown (+0xBC, 0x006C6077) and a travel state (`WorldMap::GetTravelState`) that is not 0
/// (0x006C6092): then the leave pops nothing. Any other load's pops every screen. The same answer is
/// `UseWorldMapAsScreen`'s own (1 at 0x006C60DA, else 0 at 0x006C60DE). When it is true, the world map is the load's
/// screen (`SetScreen(0x10)` 0x006C60B3; the host's load screen asks this function) and the book backing's ShowBlack is
/// set (0x006C60D5, [`crate::interface::tree::Tree::book_scene`](crate::gui::tree::Tree::book_scene)).
pub fn keeps_world_map_up(world_map_kind: bool, map_shown: bool, travel_state: u8) -> bool {
    world_map_kind && map_shown && travel_state != 0
}

/// The rows of the screens that went and that came between `was` and `now`, which becomes `was`.
pub fn edges(was: &mut [bool], now: &[bool]) -> (Vec<usize>, Vec<usize>) {
    let (mut gone, mut came) = (Vec::new(), Vec::new());
    for (i, (w, n)) in was.iter_mut().zip(now).enumerate() {
        if *w && !n {
            gone.push(i);
        } else if !*w && *n {
            came.push(i);
        }
        *w = *n;
    }
    (gone, came)
}
