//! The party picker (#147): the game's partypicker.gfx (scene 0x1B, GameModePartyPicker, game mode 12), opened where the
//! scripts call ShowPartyPickerGUI, its choice put on the party as the engine's ApplyPartyPickerChanges does.
//!
//! What was taken from where:
//! - The movie (partypicker.gfx's ActionScript, FFDec export of the install's): four portraits at the bottom, the chosen
//!   `PartyPicker.SelectedPartyMember.<0..3>` (`.ID`, `.Portrait`, `.PortraitProperties.PortraitTint`), a lock on each
//!   whose ID is in `PartyPicker.LockedPartyMembers`; a tooltip of `PartyPicker.MouseOverName` and
//!   `MouseOverDescription`; Accept sends `GameModeController.SubmitPartyChanges`, Remove All
//!   `GameModeController.ClearPartyPicker` (disabled unless `Party.PartyPickerGUIStatus` is PP_GUI_STATUS_USE, 2), a
//!   portrait's click `GameModeController.UnselectPartyMember <slot>`. A click on a follower in the scene is the binding
//!   SelectPartyMemberUnderCursorMessage (DAOLib message_handlers.csv; Eluvian's `party` tool drives it so, up to four
//!   chosen).
//! - The scripts (the toolset's): ShowPartyPickerGUI is called after a recruit (player_core's PARTY_MEMBER_HIRED, with
//!   SetPartyPickerGUIStatus(2)) and at the camp's exit; the module gets EVENT_TYPE_PARTYPICKER_INIT (104) just before the
//!   picker opens (sp_module_travel locks Alistair and Morrigan with FOLLOWER_STATE_LOCKEDACTIVE there before Lothering),
//!   EVENT_TYPE_PARTYMEMBER_ADDED (66) and DROPPED (67) with the follower as object 0 for each change the picker makes
//!   (module_core activates or deactivates it and sets its IN_PARTY or IN_CAMP flag), and EVENT_TYPE_PARTYPICKER_CLOSED
//!   (71) after (sp_module_ppicker_closed, which does nothing when the status is READ_ONLY).
//! - Follower states (DAOLib dev/PARTY.md): ACTIVE 1 and LOCKEDACTIVE 7 are the party, AVAILABLE 2 in the pool but not in
//!   it; the engine's own events (66, 67) are the picker's (0x00636F50, 0x00766AB0).
//!
//! Inferred, not read in the exe (GameModePartyPicker's handlers are only named): that the picker lists the pool's ACTIVE,
//! AVAILABLE and LOCKEDACTIVE followers, the hero chosen and locked first; that a chosen follower's click takes it out and
//! a locked one cannot be; that Accept sets each newly chosen ACTIVE and each left out AVAILABLE (a locked one kept) and
//! raises 66 and 67 for them, then 71; that the picker's Escape (ExitPartyPickerMessage) closes it unchanged, 71 still
//! raised. The scene: the engine shows the followers on the stage area (`char_stage`, their `char_<tag>` marks); here the
//! followers are clicked where they stand in the area itself (#152).

use crate::gui::SharedTree;
use crate::gui_tree::Screen;
use crate::level::Install;
use crate::scripting::ScriptWorld;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

const PARTYMEMBER_ADDED: i32 = 66;
const PARTYMEMBER_DROPPED: i32 = 67;
const PARTYPICKER_CLOSED: i32 = 71;
const PARTYPICKER_INIT: i32 = 104;
/// GM_PARTYPICKER.
const MODE: i32 = 12;
/// The party's size: the hero and three.
const MOST: usize = 4;

/// What the picker's screen shows: the chosen in order (the hero first), the locked, the follower under the pointer.
#[derive(Clone, Debug, Default)]
pub struct PickerView {
    pub chosen: Vec<u32>,
    pub locked: Vec<u32>,
    /// The follower under the pointer: its id, name and description.
    pub over: Option<(u32, String, String)>,
    /// Each follower's name, tag, portrait token and portrait tint, for the movie's paths.
    pub names: std::collections::HashMap<u32, (String, String, Option<String>, i32)>,
    /// The mode the game was in when the picker opened, given back when it closes.
    pub mode_before: i32,
}

impl PickerView {
    /// A path below `PartyPicker`.
    pub fn get(&self, rest: &[&str]) -> Option<String> {
        match rest {
            ["SelectedPartyMember", n, tail @ ..] => {
                let id = *self.chosen.get(n.parse::<usize>().ok()?)?;
                let (name, tag, portrait, tint) = self.names.get(&id)?;
                match tail {
                    [] | ["ID"] => Some(id.to_string()),
                    ["Name"] => Some(name.clone()),
                    ["Tag"] => Some(tag.clone()),
                    ["Portrait"] => portrait.clone(),
                    ["PortraitProperties", "PortraitTint"] => Some(tint.to_string()),
                    _ => None,
                }
            }
            ["SelectedPartyMember"] => Some(self.chosen.iter().map(u32::to_string).collect::<Vec<_>>().join(",")),
            ["LockedPartyMembers", n] => self.locked.get(n.parse::<usize>().ok()?).map(u32::to_string),
            ["LockedPartyMembers"] => Some(self.locked.len().to_string()),
            ["MouseOverName"] => Some(self.over.as_ref().map_or_else(String::new, |o| o.1.clone())),
            ["MouseOverDescription"] => Some(self.over.as_ref().map_or_else(String::new, |o| o.2.clone())),
            _ => None,
        }
    }
}

fn follower_state(world: &paragon_script::World, o: u32) -> i32 {
    world
        .get(o)
        .and_then(|o| o.state.get("follower_state"))
        .copied()
        .unwrap_or(0)
}

/// The followers the picker offers: the pool's ACTIVE, AVAILABLE and LOCKEDACTIVE, the hero not among them.
fn offered(world: &paragon_script::World) -> Vec<u32> {
    let hero = world.hero();
    paragon_script::party_pool(world)
        .into_iter()
        .filter(|&o| o != hero && matches!(follower_state(world, o), 1 | 2 | 7))
        .collect()
}

/// ShowPartyPickerGUI's request, taken when nothing else is up and no conversation or cutscene runs: the module's
/// PARTYPICKER_INIT run first, then the screen up over the party as it stands, in game mode 12.
pub(crate) fn open(
    tree: Res<SharedTree>,
    mut world: ResMut<ScriptWorld>,
    install: Res<Install>,
    mut cache: ResMut<crate::scripting::ScriptCache>,
    talks: Res<crate::dialogue::Talks>,
) {
    {
        let t = tree.0.lock().unwrap();
        if !world.0.interface.party_picker_asked
            || t.front_end != 2
            || t.popup
            || t.any_screen()
            || matches!(t.game_mode, 4 | 5)
        {
            return;
        }
    }
    world.0.interface.party_picker_asked = false;
    let module = world.0.module();
    let mut e = paragon_script::EventData::new(PARTYPICKER_INIT);
    e.creator = module;
    e.target = module;
    if let Err(err) = crate::scripting::event_now(&mut world, &install.0, &mut cache, Some(&talks), module, e) {
        warn!("party picker: PARTYPICKER_INIT: {err}");
    }
    let w = &world.0;
    let hero = w.hero();
    let mut chosen = vec![hero];
    let mut locked = vec![hero];
    for o in paragon_script::members_in_order(w) {
        if o != hero && chosen.len() < MOST && matches!(follower_state(w, o), 1 | 7) {
            chosen.push(o);
        }
        if o != hero && follower_state(w, o) == 7 {
            locked.push(o);
        }
    }
    let mode_before = w.interface.game_mode;
    info!(
        "party picker: open (status {}), chosen {chosen:?}, locked {locked:?}, offered {:?}",
        w.interface.party_picker,
        offered(w)
    );
    world.0.set_game_mode(MODE, false);
    let mut t = tree.0.lock().unwrap();
    t.screen = Screen::PartyPicker;
    t.pushed.clear();
    t.closing = false;
    t.finished = false;
    t.picker = Some(PickerView {
        chosen,
        locked,
        mode_before,
        ..PickerView::default()
    });
}

/// The followers' names and portraits for the movie, and the one under the pointer (the area's own figures: the engine's
/// stage is not made, #152); a left click the movie did not take chooses or unchooses it, as the scene's click does.
#[allow(clippy::too_many_arguments)]
pub(crate) fn pointer(
    tree: Res<SharedTree>,
    world: Res<ScriptWorld>,
    install: Res<Install>,
    talks: Res<crate::dialogue::Talks>,
    portraits: Res<crate::gui_portrait::PortraitNames>,
    mut gui: ResMut<crate::hud::GuiTaken>,
    mut remote: ResMut<crate::gui::GuiInput>,
    mouse: Res<ButtonInput<MouseButton>>,
    window: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform), With<crate::render_path::PathCamera>>,
    creatures: Query<(&crate::scripting::ScriptObject, &GlobalTransform, &Visibility)>,
) {
    let mut t = tree.0.lock().unwrap();
    t.picker_status = world.0.interface.party_picker;
    let Some(picker) = t.picker.as_mut() else {
        remote.last_press = None;
        return;
    };
    let w = &world.0;
    let offered = offered(w);
    for &o in offered.iter().chain(&picker.chosen) {
        let Some(obj) = w.get(o) else { continue };
        let name = obj.strings.get("name").cloned().unwrap_or_else(|| {
            install
                .0
                .read(&format!("{}.utc", obj.resref))
                .ok()
                .and_then(|b| daolib_sys::Gff3::parse(&b).ok())
                .and_then(|g| g.strref("LocName"))
                .and_then(|r| talks.string(r))
                .unwrap_or_else(|| obj.tag.clone())
        });
        let tint = match picker.names.get(&o) {
            Some(n) => n.3,
            None => crate::gui_portrait::tint_of(&install.0, &obj.tag),
        };
        picker
            .names
            .insert(o, (name, obj.tag.clone(), portraits.0.get(&o).cloned(), tint));
    }
    // The pointer: the window's, or the remote control's.
    let cursor = remote
        .cursor
        .map(|(x, y)| Vec2::new(x as f32, y as f32))
        .or_else(|| window.single().ok().and_then(|w| w.physical_cursor_position()));
    let scale = window.single().map_or(1.0, |w| w.scale_factor());
    let ray = cursor.and_then(|c| {
        let (camera, eye) = cameras.iter().find(|(c, _)| c.is_active)?;
        camera.viewport_to_world(eye, c / scale).ok()
    });
    let over = ray.and_then(|ray| {
        creatures
            .iter()
            .filter(|(o, _, v)| offered.contains(&o.0) && **v != Visibility::Hidden)
            .filter_map(|(o, at, _)| {
                let middle = at.translation() + Vec3::Y;
                let along = (middle - ray.origin).dot(*ray.direction);
                (along > 0.0).then(|| (o.0, (ray.origin + *ray.direction * along).distance(middle)))
            })
            .filter(|(_, d)| *d < 0.8)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(o, _)| o)
    });
    picker.over = over.map(|o| {
        let name = picker.names.get(&o).map_or_else(String::new, |n| n.0.clone());
        (o, name, String::new())
    });
    // A click on the world, not on the movie: SelectPartyMemberUnderCursorMessage.
    let clicked = (mouse.just_pressed(MouseButton::Left) && !gui.0) || remote.last_press.take().is_some();
    gui.0 = true;
    if clicked && let Some(o) = over {
        let status = t.picker_status;
        let picker = t.picker.as_mut().unwrap();
        toggle(picker, o, status);
    }
}

/// A follower clicked: out if chosen (unless locked), in if there is room.
fn toggle(picker: &mut PickerView, o: u32, status: i32) {
    if status != 2 {
        return;
    }
    if let Some(at) = picker.chosen.iter().position(|&c| c == o) {
        if !picker.locked.contains(&o) {
            picker.chosen.remove(at);
            info!("party picker: {o} unchosen");
        }
    } else if picker.chosen.len() < MOST {
        picker.chosen.push(o);
        info!("party picker: {o} chosen");
    }
}

/// The picker's messages. True where it was one.
pub(crate) fn message(message: &str, tree: &SharedTree, world: &mut ScriptWorld) -> bool {
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    let name = name.strip_prefix("GameModeController.").unwrap_or(name);
    let mut t = tree.0.lock().unwrap();
    let status = world.0.interface.party_picker;
    let Some(picker) = t.picker.as_mut() else {
        return false;
    };
    match name {
        "UnselectPartyMember" | "UnselectPartyMemberMessage" => {
            if let Some(&o) = args.trim().parse::<usize>().ok().and_then(|n| picker.chosen.get(n)) {
                toggle(picker, o, status);
            }
        }
        "ClearPartyPicker" | "ClearPartyPickerMessage" => {
            if status == 2 {
                let locked = picker.locked.clone();
                picker.chosen.retain(|o| locked.contains(o));
            }
        }
        "SelectPartyMemberUnderCursorMessage" => {
            if let Some((o, _, _)) = picker.over.clone() {
                toggle(picker, o, status);
            }
        }
        "SubmitPartyChanges" | "SubmitPartyChangesMessage" => {
            let picker = t.picker.take().unwrap();
            t.closing = false;
            t.screen = Screen::None;
            drop(t);
            apply(world, &picker, status == 2);
            close(world, picker.mode_before);
        }
        "ExitPartyPickerMessage" => {
            let picker = t.picker.take().unwrap();
            t.screen = Screen::None;
            drop(t);
            close(world, picker.mode_before);
        }
        _ => return false,
    }
    true
}

fn module_event(world: &mut paragon_script::World, kind: i32, object: Option<u32>) {
    let module = world.module();
    let mut e = paragon_script::EventData::new(kind);
    e.creator = module;
    e.target = module;
    e.objects = object.into_iter().collect();
    let at = world.now;
    world.queue(paragon_script::Queued {
        at,
        event: e,
        script: None,
    });
}

/// The choice put on the party (ApplyPartyPickerChanges): each newly chosen ACTIVE and ADDED, each left out AVAILABLE and
/// DROPPED; a locked one is not touched.
fn apply(world: &mut ScriptWorld, picker: &PickerView, can_change: bool) {
    if !can_change {
        return;
    }
    let w = &mut world.0;
    for o in offered(w) {
        let state = follower_state(w, o);
        let chosen = picker.chosen.contains(&o);
        if chosen && state == 2 {
            paragon_script::set_follower_state(w, o, 1);
            module_event(w, PARTYMEMBER_ADDED, Some(o));
            info!("party picker: {o} joins the party");
        } else if !chosen && state == 1 {
            paragon_script::set_follower_state(w, o, 2);
            module_event(w, PARTYMEMBER_DROPPED, Some(o));
            info!("party picker: {o} leaves the party");
        }
    }
}

fn close(world: &mut ScriptWorld, mode_before: i32) {
    let w = &mut world.0;
    w.set_game_mode(if mode_before == MODE { 0 } else { mode_before }, false);
    module_event(w, PARTYPICKER_CLOSED, None);
    info!("party picker: closed, the party {:?}", paragon_script::party_members(w));
}

/// Escape: ExitPartyPickerMessage (the picker's own binding), the picker closed with the party unchanged.
pub(crate) fn keys(keys: Res<ButtonInput<KeyCode>>, tree: Res<SharedTree>, mut world: ResMut<ScriptWorld>) {
    if keys.just_pressed(KeyCode::Escape) && tree.0.lock().unwrap().picker.is_some() {
        message("ExitPartyPickerMessage", &tree, &mut world);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_locked_follower_stays_and_four_are_the_most() {
        let mut p = PickerView {
            chosen: vec![1, 2],
            locked: vec![1, 2],
            ..PickerView::default()
        };
        toggle(&mut p, 2, 2);
        assert_eq!(p.chosen, vec![1, 2]);
        for o in [3, 4, 5] {
            toggle(&mut p, o, 2);
        }
        assert_eq!(p.chosen, vec![1, 2, 3, 4]);
        toggle(&mut p, 3, 2);
        assert_eq!(p.chosen, vec![1, 2, 4]);
        // Read only: nothing changes.
        toggle(&mut p, 4, 1);
        assert_eq!(p.chosen, vec![1, 2, 4]);
    }
}
