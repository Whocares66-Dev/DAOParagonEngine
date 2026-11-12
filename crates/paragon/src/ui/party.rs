//! The party picker (#147): the game's partypicker.gfx (scene 0x1B, GameModePartyPicker, game mode 12), opened where the
//! scripts call ShowPartyPickerGUI. The picker's rules (who is offered and locked, a click, Accept's states and events)
//! are paragon-core's `screens` module, read from the exe's handlers; this file is the screen: the movie's paths, the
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

use paragon_core::GameMode;
use paragon_core::screens::PARTYPICKER_INIT;

pub use paragon_core::panels::party::PickerView;

/// The picker's enter, run where the controller's update has taken the request ShowPartyPickerMessage filed (0x007183A0: only
/// `SetGameMode(12, 0, 0)`, CALL 0x007183B1; `World::tick`, CALL 0x00641F9A): the mode is 12 and was not last frame. From
/// GameModeGUI the switch was that mode's leave first (0x007188C0): every full-screen screen popped
/// ([`crate::ui::gui::pop_full_screens`]) and the game unpaused unless it was paused when the screens came
/// (+0x94); then the picker's enter (0x0076CF40), which pauses nothing: game mode 12 with the cover scene up. The module's
/// PARTYPICKER_INIT is run and the screen put up over the party as it stands by [`open_step`].
pub(crate) fn open(
    tree: Res<SharedTree>,
    mut world: ResMut<ScriptWorld>,
    mut time: ResMut<Time<Virtual>>,
    mut last: Local<GameMode>,
) {
    let mode = world.0.interface.game_mode;
    let entered = mode == GameMode::PartyPicker && *last != mode;
    *last = mode;
    if !entered {
        return;
    }
    if world.0.interface.previous_game_mode == GameMode::Gui {
        crate::ui::gui::pop_full_screens(&mut tree.0.lock().unwrap());
        if !world.0.interface.gui_was_paused {
            time.unpause();
        }
    }
    // `GameModePartyPicker::Enter` (0x0076CF40): the cover scene 0x22 shown (`ShowScene`, slot 0x34, CALL at 0x0076D156) and the
    // mode opening (+0xA0 set); the entries are built when the update's wait for the cover ends ([`open_step`]).
    let mut t = tree.0.lock().unwrap();
    if !t.up(Screen::FadeToBlackLoading) {
        t.pushed.push(Screen::FadeToBlackLoading);
    }
    t.fade_complete = false;
    t.picker_phase = paragon_core::mode_effects::PartyPickerPhase::entered();
}

/// The update's opening step (`GameModePartyPicker::Update` 0x0076C720, [`paragon_core::mode_effects::PartyPickerPhase::update`]):
/// once the cover is ready or 2 s have passed, the module's PARTYPICKER_INIT is run, the entries are built, scene 0x1B is shown
/// and the cover 0x22 hidden.
pub(crate) fn open_step(
    tree: Res<SharedTree>,
    mut world: ResMut<ScriptWorld>,
    install: Res<Install>,
    mut cache: ResMut<crate::scripting::ScriptCache>,
    talks: Res<crate::conversation::dialogue::Talks>,
    time: Res<Time<Real>>,
) {
    let mut t = tree.0.lock().unwrap();
    if world.0.interface.game_mode != GameMode::PartyPicker || !t.picker_phase.opening {
        return;
    }
    let ready = t.fade_complete;
    if t.picker_phase.update(time.delta_secs(), ready) != paragon_core::mode_effects::PickerStep::Open {
        return;
    }
    t.picker_phase = Default::default();
    t.fade_complete = false;
    t.pushed.retain(|s| *s != Screen::FadeToBlackLoading);
    drop(t);
    let module = world.0.module();
    let mut e = paragon_core::EventData::new(PARTYPICKER_INIT);
    e.creator = module;
    e.target = module;
    if let Err(err) = crate::scripting::event_now(&mut world, &install.0, &mut cache, Some(&talks), module, e) {
        warn!("party picker: PARTYPICKER_INIT: {err}");
    }
    let w = &world.0;
    let (chosen, locked) = paragon_core::screens::picker_start(w);
    let order = picker_order(&install.0);
    info!(
        "party picker: open (status {}), chosen {chosen:?}, locked {locked:?}, offered {:?}",
        w.interface.party_picker,
        paragon_core::screens::picker_offered(w, &order)
    );
    let mut t = tree.0.lock().unwrap();
    t.show_screen(Screen::PartyPicker);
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
    let offered = paragon_core::screens::picker_offered(w, &picker.order);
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
        // (`CCCreature::GetLevel` 0x00630460: the sixteenth attribute's total, +0x78, truncated: property 15), a space and the class's
        // name (CCCreatureStats' +0x7C, the class's NameStrRef as gui.rs's `Stats.ClassName`).
        let level = paragon_core::property(w, o, 15, 1) as i32;
        let class = install
            .0
            .worksheet_cell(3, paragon_core::property(w, o, 27, 1) as i32, "NameStrRef")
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

/// A follower clicked (paragon-core's `picker_toggle`).
fn toggle(w: &paragon_core::World, picker: &mut PickerView, o: u32, status: i32) {
    if paragon_core::screens::picker_toggle(w, &mut picker.chosen, status, o) {
        info!("party picker: {o} toggled, chosen {:?}", picker.chosen);
    }
}

pub(crate) mod scene {
    use crate::ui::gui::Cx;

    /// `GUIPartyPicker::OnShow` (0x0072B5B0), as the scene comes up: the list is built (`CCParty::BuildPartyPickerList`, `open`), the
    /// application's pause is kept and lifted (`SetPaused(0)`).
    pub(crate) fn on_show(cx: &mut Cx) {
        let kept = kept_pause_lifted(&mut cx.world.0);
        cx.tree.0.lock().unwrap().picker_was_paused = kept;
    }

    /// `GUIPartyPicker::Close` (0x0072B550), as the scene goes: the pause it kept is put back (`SetPaused`).
    pub(crate) fn close(cx: &mut Cx) {
        let kept = cx.tree.0.lock().unwrap().picker_was_paused;
        cx.world.0.set_paused(kept); // 0x0072B568
    }

    /// The pause the scene's show finds, which it lifts.
    pub(super) fn kept_pause_lifted(world: &mut paragon_core::World) -> bool {
        let kept = world.paused();
        world.set_paused(false); // 0x0072B5E6
        kept
    }
}

/// The picker's messages, each its handler's (ClearPartyPickerMessage's 0x00767230 among them). True where it was one.
pub(crate) fn message(message: &str, tree: &SharedTree, world: &mut ScriptWorld) -> bool {
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    let name = name.strip_prefix("GameModeController.").unwrap_or(name);
    // The HUD's Change Party button (navbar's PartyPickerButton, enabled while `Party.PartyPickerGUIStatus` is 2) sends
    // `GameModeController.ShowPartyPicker` (the string is in the install's navbar.gfx): the engine's ShowPartyPickerMessage (messages.csv;
    // the explore mode's and GameModeGUI's handler 0x007183A0), the same message ShowPartyPickerGUI sends (0x006635E0), so the
    // same request. The handler tests no status.
    if matches!(name, "ShowPartyPicker" | "ShowPartyPickerMessage") {
        world.0.interface.set_game_mode(GameMode::PartyPicker, false); // CALL 0x007183B1
        return true;
    }
    let mut t = tree.0.lock().unwrap();
    let status = world.0.interface.party_picker;
    let Some(picker) = t.picker.as_mut() else {
        return false;
    };
    match name {
        "UnselectPartyMember" | "UnselectPartyMemberMessage" => {
            if let Ok(slot) = args.trim().parse::<usize>()
                && !paragon_core::screens::picker_unselect_slot(&world.0, &mut picker.chosen, status, slot)
            {
                // Nothing deselected: the Click (0x00767100).
                t.gui_sounds.push(paragon_core::screens::PICKER_CLICK);
            }
        }
        "ClearPartyPicker" | "ClearPartyPickerMessage" => {
            // A Click for each slot that deselected nothing (0x00767284).
            let clicks = paragon_core::screens::picker_clear(&world.0, &mut picker.chosen, status);
            t.gui_sounds
                .extend(std::iter::repeat_n(paragon_core::screens::PICKER_CLICK, clicks));
        }
        "PanCameraLeft" | "PanCameraLeftMessage" => picker.pans.push(-1.0),
        "PanCameraRight" | "PanCameraRightMessage" => picker.pans.push(1.0),
        "SelectPartyMemberUnderCursorMessage" => {
            if let Some((o, _, _)) = picker.over.clone() {
                toggle(&world.0, picker, o, status);
            }
        }
        "SubmitPartyChanges" | "SubmitPartyChangesMessage" => {
            // Ignored while the mode opens (+0xA0, 0x0076708C) or leaves (+0xA1; 0x00767060).
            if t.picker_phase.opening || t.picker_phase.closing {
                return true;
            }
            // The states and events (DROPPED, ADDED, CLOSED, queued in the engine's order), then the exit.
            let picker = t.picker.as_ref().unwrap();
            let offered = paragon_core::screens::picker_offered(&world.0, &picker.order);
            paragon_core::screens::picker_submit(&mut world.0, &offered, &picker.chosen);
            handle_message_exit_party_picker_message(&mut t);
        }
        // Escape raises no event at all (DAOLib PARTY.md:403).
        "ExitPartyPickerMessage" => handle_message_exit_party_picker_message(&mut t),
        _ => return false,
    }
    true
}

/// `HandleMessage_ExitPartyPickerMessage` (0x00765960): the cover scene 0x22 shown (its byte cleared, OnShow 0x007281C0), the
/// closing flag set and its wait begun (+0xD4 = 0); the mode finishes in [`close_step`]. No test of the state: a second exit
/// shows the scene again and begins the wait again.
fn handle_message_exit_party_picker_message(t: &mut crate::ui::tree::Tree) {
    if !t.up(Screen::FadeToBlackLoading) {
        t.pushed.push(Screen::FadeToBlackLoading);
    }
    t.fade_complete = false;
    t.picker_phase = paragon_core::mode_effects::PartyPickerPhase {
        closing: true,
        ..Default::default()
    };
}

/// The cover's message: `GUIFadeToBlackLoading.FadeComplete` (the movie's fscommand, load_fade.gfx's string; the message
/// `FadeCompleteMessage`, handler 0x007281B0) sets the scene's byte at +0xC0. The movie is the sender: the string is in the install's
/// load_fade.gfx.
pub(crate) fn fade_message(message: &str, tree: &SharedTree) -> bool {
    let name = message.split_once(' ').map_or(message, |(n, _)| n);
    let name = name.strip_prefix("GUIFadeToBlackLoading.").unwrap_or(name);
    if matches!(name, "FadeComplete" | "FadeCompleteMessage") {
        tree.0.lock().unwrap().fade_complete = true;
        return true;
    }
    false
}

/// The update's closing step (`GameModePartyPicker::Update` 0x0076C720, [`paragon_core::mode_effects::PartyPickerPhase::update`]): the mode
/// waits for the cover, its byte or 2 s (0x00B1D0E4), then hides scene 0x1B and finishes; the controller's leave
/// (0x0076BEC0) hides the cover 0x22 and destroys the clones. The wait runs on the real clock (the picker holds the game's).
pub(crate) fn close_step(tree: Res<SharedTree>, mut world: ResMut<ScriptWorld>, time: Res<Time<Real>>) {
    let mut t = tree.0.lock().unwrap();
    if t.picker.is_none() || !t.picker_phase.closing {
        return;
    }
    let ready = t.fade_complete;
    if t.picker_phase.update(time.delta_secs(), ready) != paragon_core::mode_effects::PickerStep::Close {
        return;
    }
    t.picker = None;
    t.picker_phase = Default::default();
    t.fade_complete = false;
    t.pushed.retain(|s| *s != Screen::FadeToBlackLoading);
    t.closing = false;
    t.screen = Screen::None;
    drop(t);
    close(&mut world);
}

/// The picker's mode finished (`IsFinished` 0x0076AAB0): the controller's take (0x00640C60) serves the stack first, a
/// conversation or a cut a script asked for while the picker was up, and then the base slot (+0x8C), the standing explore or
/// combat (DAOLib dev/CUTSCENES.md "Who takes it": the base slot is not cleared when taken, so a finished stack mode falls
/// back to it), whatever mode the picker was asked from.
fn close(world: &mut ScriptWorld) {
    let w = &mut world.0;
    w.interface.finish_party_picker();
    info!("party picker: closed, the party {:?}", paragon_core::party_members(w));
}

/// GameModePartyPicker has no world pass (its slot 18 is the false stub 0x005C5E80, where explore's and GUI's answer true),
/// so the area stands while it is up. core's `GameMode::runs_world` holds the AI pass the same way; the app's other systems
/// have no such gate, so the virtual clock is held for them, and given back at its close unless it was held already (the
/// ledger's row for 0x005C5E80).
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

#[cfg(test)]
mod scene_tests {
    use super::*;

    /// ShowPartyPickerMessage's handler 0x007183A0 files `SetGameMode(12)` (CALL 0x007183B1) and the controller's update takes it
    /// (CALL 0x00641F9A): the picker's enter (0x0076CF40, the cover up, the mode opening) runs after the take, not at the filing.
    #[test]
    fn the_pickers_enter_runs_after_the_controller_takes_the_request() {
        let mut app = App::new();
        app.init_resource::<SharedTree>()
            .init_resource::<crate::scripting::ScriptWorld>()
            .init_resource::<Time<Virtual>>()
            .add_systems(Update, open);
        let opened = |app: &App| {
            app.world()
                .resource::<SharedTree>()
                .0
                .lock()
                .unwrap()
                .picker_phase
                .opening
        };
        let tree = app.world().resource::<SharedTree>().clone();
        let mut script = crate::scripting::ScriptWorld::default();
        assert!(message("ShowPartyPicker", &tree, &mut script));
        *app.world_mut().resource_mut::<crate::scripting::ScriptWorld>() = script;
        app.update();
        let world = &app.world().resource::<crate::scripting::ScriptWorld>().0;
        assert_eq!(world.interface.game_mode, GameMode::Explore, "filed, not switched");
        assert!(!opened(&app), "no enter before the take");
        app.world_mut()
            .resource_mut::<crate::scripting::ScriptWorld>()
            .0
            .tick(1.0);
        app.update();
        let world = &app.world().resource::<crate::scripting::ScriptWorld>().0;
        assert_eq!(world.interface.game_mode, GameMode::PartyPicker);
        assert!(opened(&app), "the enter ran after the take");
    }

    /// `GUIPartyPicker::OnShow` 0x0072B5B0 keeps the pause and lifts it; `Close` 0x0072B550 puts it back.
    #[test]
    fn the_pickers_scene_lifts_the_pause_and_gives_it_back() {
        let mut world = crate::scripting::ScriptWorld::default();
        world.0.set_paused(true);
        let kept = scene::kept_pause_lifted(&mut world.0);
        assert!(kept);
        assert!(!world.0.paused());
        world.0.set_paused(kept);
        assert!(world.0.paused());
    }
}
