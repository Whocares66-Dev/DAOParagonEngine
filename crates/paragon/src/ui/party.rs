//! The party picker (#147): the game's partypicker.gfx (scene 0x1B, GameModePartyPicker, game mode 12), opened where the
//! scripts call ShowPartyPickerGUI. The picker's rules (who is offered and locked, a click, Accept's states and events)
//! are paragon-script's `screens` module, read from the exe's handlers; this file is the screen: the movie's paths, the
//! scene's pointer, the messages routed.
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
//! The scene: the engine shows the followers on the stage area (`char_stage`, their `char_<tag>` marks); gui_picker_stage.rs
//! makes their figures and the camera, and the pointer here picks among them by a ray (DAOLib 403427d, 0x007675B0).

use crate::scripting::ScriptWorld;
use crate::ui::gui::SharedTree;
use crate::ui::tree::Screen;
use crate::world::level::Install;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use paragon_script::GameMode;
use paragon_script::screens::PARTYPICKER_INIT;

/// What the picker's screen shows: the chosen in order (the hero first), the locked, the follower under the pointer.
#[derive(Clone, Debug, Default)]
pub struct PickerView {
    pub chosen: Vec<u32>,
    pub locked: Vec<u32>,
    /// The follower under the pointer: its id, name and description.
    pub over: Option<(u32, String, String)>,
    /// Each follower's name, tag, portrait token and portrait tint, for the movie's paths.
    pub names: std::collections::HashMap<u32, (String, String, Option<String>, i32)>,
    /// The `partypicker` 2DA's tags in its ID order: the entries' order (paragon-script's `picker_offered`).
    pub order: Vec<String>,
    /// PanCameraLeft (-1) and PanCameraRight (1), queued for the stage's camera (gui_picker_stage.rs).
    pub pans: Vec<f32>,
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

/// Whether the mode controller takes a request for the picker's mode now (0x00640C60, DAOLib dev/CUTSCENES.md "Who takes
/// it"): the current mode is a base mode (slot 10: explore, combat, dead, fixed, fly-cam), or GameModeGUI, which is
/// interruptible while a full-screen screen is up (slot 12, 0x00718740) and finished once it is closed (slot 11). Under
/// any other (a conversation, a cutscene, loading, a movie, character creation) the request waits (inferred, as DAOLib
/// dev/script_commands/inventory.md has it, "ShowPartyPickerGUI").
fn mode_takes_picker(mode: GameMode) -> bool {
    mode.is_base() || mode == GameMode::Gui
}

/// ShowPartyPickerGUI's request (0x006635E0: `ShowPartyPickerMessage` to explore, whose handler 0x007183A0 only asks
/// `SetGameMode(12, 0, 0)`; nothing else is tested), taken as the controller takes the mode ([`mode_takes_picker`]). From
/// GameModeGUI the switch is that mode's leave first (0x007188C0): every full-screen screen popped
/// ([`crate::ui::gui::pop_full_screens`]) and the game unpaused unless it was paused when the screens came
/// (+0x94); then the picker's enter (0x0076CF40), which pauses nothing. The module's PARTYPICKER_INIT is run first, then
/// the screen up over the party as it stands, in game mode 12.
pub(crate) fn open(
    tree: Res<SharedTree>,
    mut world: ResMut<ScriptWorld>,
    install: Res<Install>,
    mut cache: ResMut<crate::scripting::ScriptCache>,
    talks: Res<crate::conversation::dialogue::Talks>,
    mut time: ResMut<Time<Virtual>>,
) {
    if !world.0.interface.party_picker_asked
        || tree.0.lock().unwrap().front_end != 2
        || !mode_takes_picker(world.0.interface.game_mode)
    {
        return;
    }
    world.0.interface.party_picker_asked = false;
    if world.0.interface.game_mode == GameMode::Gui {
        crate::ui::gui::pop_full_screens(&mut tree.0.lock().unwrap());
        if !world.0.interface.gui_was_paused {
            time.unpause();
        }
    }
    let module = world.0.module();
    let mut e = paragon_script::EventData::new(PARTYPICKER_INIT);
    e.creator = module;
    e.target = module;
    if let Err(err) = crate::scripting::event_now(&mut world, &install.0, &mut cache, Some(&talks), module, e) {
        warn!("party picker: PARTYPICKER_INIT: {err}");
    }
    let w = &world.0;
    let (chosen, locked) = paragon_script::screens::picker_start(w);
    let order = picker_order(&install.0);
    info!(
        "party picker: open (status {}), chosen {chosen:?}, locked {locked:?}, offered {:?}",
        w.interface.party_picker,
        paragon_script::screens::picker_offered(w, &order)
    );
    world.0.set_game_mode(GameMode::PartyPicker, false);
    let mut t = tree.0.lock().unwrap();
    t.screen = Screen::PartyPicker;
    t.pushed.clear();
    t.closing = false;
    t.finished = false;
    t.picker = Some(PickerView {
        chosen,
        locked,
        order,
        ..PickerView::default()
    });
}

/// The `partypicker` table's (158) tags in the order of its ID column.
fn picker_order(install: &daolib_sys::Index) -> Vec<String> {
    let mut rows: Vec<(i64, String)> = (0..64)
        .map_while(|row| {
            let cell = |c: &str| install.worksheet_cell(158, row, c).ok();
            let tag = cell("Tag")?.text().map(str::to_owned)?;
            Some((cell("ID").and_then(|c| c.number()).map_or(i64::MAX, |n| n as i64), tag))
        })
        .collect();
    rows.sort_by_key(|r| r.0);
    rows.into_iter().map(|r| r.1).collect()
}

/// The followers' names and portraits for the movie, and the one under the pointer (the area's own figures: the engine's
/// stage is not made, #152); a left click the movie did not take chooses or unchooses it, as the scene's click does.
#[allow(clippy::too_many_arguments)]
pub(crate) fn pointer(
    tree: Res<SharedTree>,
    world: Res<ScriptWorld>,
    install: Res<Install>,
    talks: Res<crate::conversation::dialogue::Talks>,
    portraits: Res<crate::ui::portrait::PortraitNames>,
    mut gui: ResMut<crate::ui::hud::GuiTaken>,
    mut remote: ResMut<crate::ui::gui::GuiInput>,
    mouse: Res<ButtonInput<MouseButton>>,
    window: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform), With<crate::render::render_path::PathCamera>>,
    clones: Query<(&crate::ui::picker_stage::PickerClone, &GlobalTransform)>,
) {
    let mut t = tree.0.lock().unwrap();
    t.picker_status = world.0.interface.party_picker;
    let Some(picker) = t.picker.as_mut() else {
        remote.last_press = None;
        return;
    };
    let w = &world.0;
    let offered = paragon_script::screens::picker_offered(w, &picker.order);
    for &o in offered.iter().chain(&picker.chosen) {
        let Some(obj) = w.get(o) else { continue };
        let name = obj.strings.get("name").cloned().unwrap_or_else(|| {
            install
                .0
                .read(&format!("{}.utc", obj.resref))
                .ok()
                .and_then(|b| daolib_sys::Creature::parse(&b).ok())
                .and_then(|g| talks.text_of(|strings| g.name_text(strings)))
                .unwrap_or_else(|| obj.tag.clone())
        });
        let tint = match picker.names.get(&o) {
            Some(n) => n.3,
            None => crate::ui::portrait::tint_of(&install.0, &obj.tag),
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
        clones
            .iter()
            .filter(|(o, _)| offered.contains(&o.0))
            .filter_map(|(o, at)| {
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
        // The description (GameModePartyPicker's update, 0x0076C9E2): string 0x4F7B7 ("Level"), a space, the creature's level
        // (its property 15, the one the vector's sixteenth element of 0x00630460 holds: inferred), a space and the class's
        // name (CCCreatureStats' +0x7C, the class's NameStrRef as gui.rs's `Stats.ClassName`).
        let level = paragon_script::property(w, o, 15, 1) as i32;
        let class = install
            .0
            .worksheet_cell(3, paragon_script::property(w, o, 27, 1) as i32, "NameStrRef")
            .ok()
            .and_then(|c| c.number())
            .and_then(|n| talks.string(n as u32))
            .unwrap_or_default();
        let label = talks.string(0x4F7B7).unwrap_or_default();
        (o, name, format!("{label} {level} {class}"))
    });
    // A click on the world, not on the movie: SelectPartyMemberUnderCursorMessage.
    let clicked = (mouse.just_pressed(MouseButton::Left) && !gui.0) || remote.last_press.take().is_some();
    gui.0 = true;
    if clicked && let Some(o) = over {
        let status = t.picker_status;
        let picker = t.picker.as_mut().unwrap();
        toggle(&world.0, picker, o, status);
    }
}

/// A follower clicked (paragon-script's `picker_toggle`).
fn toggle(w: &paragon_script::World, picker: &mut PickerView, o: u32, status: i32) {
    if paragon_script::screens::picker_toggle(w, &mut picker.chosen, status, o) {
        info!("party picker: {o} toggled, chosen {:?}", picker.chosen);
    }
}

/// The picker's messages. True where it was one.
pub(crate) fn message(message: &str, tree: &SharedTree, world: &mut ScriptWorld) -> bool {
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    let name = name.strip_prefix("GameModeController.").unwrap_or(name);
    // The HUD's Change Party button (navbar's PartyPickerButton, enabled while `Party.PartyPickerGUIStatus` is 2) sends
    // `GameModeController.ShowPartyPicker`: the engine's ShowPartyPickerMessage (messages.csv; the explore mode's and
    // GameModeGUI's handler 0x007183A0), the same message ShowPartyPickerGUI sends (0x006635E0), so the same request [the
    // movie's name being that message's is inferred, as for SubmitPartyChanges]. The handler tests no status.
    if matches!(name, "ShowPartyPicker" | "ShowPartyPickerMessage") {
        world.0.interface.party_picker_asked = true;
        return true;
    }
    let mut t = tree.0.lock().unwrap();
    let status = world.0.interface.party_picker;
    let Some(picker) = t.picker.as_mut() else {
        return false;
    };
    match name {
        "UnselectPartyMember" | "UnselectPartyMemberMessage" => {
            if let Ok(slot) = args.trim().parse::<usize>() {
                paragon_script::screens::picker_unselect_slot(&world.0, &mut picker.chosen, status, slot);
            }
        }
        "ClearPartyPicker" | "ClearPartyPickerMessage" => {
            paragon_script::screens::picker_clear(&world.0, &mut picker.chosen, status);
        }
        "PanCameraLeft" | "PanCameraLeftMessage" => picker.pans.push(-1.0),
        "PanCameraRight" | "PanCameraRightMessage" => picker.pans.push(1.0),
        "SelectPartyMemberUnderCursorMessage" => {
            if let Some((o, _, _)) = picker.over.clone() {
                toggle(&world.0, picker, o, status);
            }
        }
        "SubmitPartyChanges" | "SubmitPartyChangesMessage" => {
            let picker = t.picker.take().unwrap();
            t.closing = false;
            t.screen = Screen::None;
            drop(t);
            // The states and events (DROPPED, ADDED, CLOSED, queued in the engine's order), then the mode left.
            let offered = paragon_script::screens::picker_offered(&world.0, &picker.order);
            paragon_script::screens::picker_submit(&mut world.0, &offered, &picker.chosen);
            close(world);
        }
        "ExitPartyPickerMessage" => {
            t.picker = None;
            t.screen = Screen::None;
            drop(t);
            // Escape raises no event at all (DAOLib PARTY.md:403).
            close(world);
        }
        _ => return false,
    }
    true
}

/// The picker's mode finished: the controller, its stack empty, takes the base slot (+0x8C), the standing explore or combat
/// (DAOLib dev/CUTSCENES.md "Who takes it": the base slot is not cleared when taken, so a finished stack mode falls back to
/// it), whatever mode the picker was asked from.
fn close(world: &mut ScriptWorld) {
    let w = &mut world.0;
    let base = w.interface.base_mode;
    w.set_game_mode(base, false);
    info!("party picker: closed, the party {:?}", paragon_script::party_members(w));
}

/// GameModePartyPicker has no world pass (its slot 18 is the false stub 0x005C5E80, where explore's and GUI's answer true),
/// so the area stands while it is up; here the virtual clock is held for it, and given back at its close unless it was
/// held already (inferred: the world pass's effect taken for the clock's hold).
pub(crate) fn hold(tree: Res<SharedTree>, mut time: ResMut<Time<Virtual>>, mut ours: Local<bool>) {
    let up = tree.0.lock().unwrap().picker.is_some();
    if up && !*ours && !time.is_paused() {
        time.pause();
        *ours = true;
    } else if !up && std::mem::take(&mut *ours) {
        time.unpause();
    }
}

/// Escape: ExitPartyPickerMessage (the picker's own binding), the picker closed with the party unchanged.
pub(crate) fn keys(keys: Res<ButtonInput<KeyCode>>, tree: Res<SharedTree>, mut world: ResMut<ScriptWorld>) {
    if keys.just_pressed(KeyCode::Escape) && tree.0.lock().unwrap().picker.is_some() {
        message("ExitPartyPickerMessage", &tree, &mut world);
    }
}
