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

use crate::scripting::rules;
use crate::ui::gui::SharedTree;
use crate::world::level::Install;
use bevy::ecs::system::SystemState;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use paragon_core::gui::full_screen::Screen;
use paragon_data::tables::Tables;
use paragon_formats::template::Template;

use paragon_core::game_modes::screens::PARTYPICKER_INIT;
use paragon_core::gui::GameMode;

use paragon_core::gui::panels::party::PickerView;

/// The picker's enter, run where the controller's update has taken the request ShowPartyPickerMessage filed (0x007183A0: only
/// `SetGameMode(12, 0, 0)`, CALL 0x007183B1; the frame's head, CALL 0x00641F9A): `OnEnter` of mode 12, at the switch
/// (crate::modes). From GameModeGUI the switch was that mode's leave first (0x007188C0): every full-screen screen popped
/// ([`crate::ui::gui::pop_full_screens`]), the game's unpause being the leave's own in core; then the picker's enter
/// (0x0076CF40), which pauses nothing: game mode 12 with the cover scene up. The module's PARTYPICKER_INIT is run and the
/// screen put up over the party as it stands by [`open_step`].
pub(crate) fn open(tree: Res<SharedTree>, left: Option<Res<PreviousState<GameMode>>>) {
    if left.is_some_and(|left| *left.get() == GameMode::Gui) {
        tree.0.lock().unwrap().pop_full_screens();
    }
    // `GameModePartyPicker::Enter` (0x0076CF40): the cover scene 0x22 shown (`ShowScene`, slot 0x34, CALL at 0x0076D156) and the
    // mode opening (+0xA0 set); the entries are built when the update's wait for the cover ends ([`open_step`]).
    let mut t = tree.0.lock().unwrap();
    paragon_core::gui::panels::party::gui_fade_to_black_loading_on_show(&mut t);
    t.picker_phase = paragon_core::gui::mode_effects::PartyPickerPhase::entered();
}

/// The update's opening step (`GameModePartyPicker::Update` 0x0076C720, [`paragon_core::gui::mode_effects::PartyPickerPhase::update`]):
/// once the cover is ready or 2 s have passed, the module's PARTYPICKER_INIT is run, the entries are built, scene 0x1B is shown
/// and the cover 0x22 hidden. Run in mode 12 alone (its run condition, gui.rs). Exclusive: PARTYPICKER_INIT runs the rules
/// whole.
pub(crate) fn open_step(world: &mut World) {
    if !rules::has_rules(world) || !world.contains_resource::<crate::conversation::dialogue::talks::Talks>() {
        return;
    }
    let (Some(tree), Some(install)) = (
        world.get_resource::<SharedTree>().cloned(),
        world.get_resource::<Install>().map(|i| i.0.clone()),
    ) else {
        return;
    };
    let delta = world.resource::<Time<Real>>().delta_secs();
    let mut t = tree.0.lock().unwrap();
    if !t.picker_phase.opening {
        return;
    }
    let ready = t.fade_complete;
    if t.picker_phase.update(delta, ready) != paragon_core::gui::mode_effects::PickerStep::Open {
        return;
    }
    t.picker_phase = Default::default();
    t.fade_complete = false;
    // `CloseScene(0x22)` (0x0076C720): the cover was shown on no stack.
    t.full_screens.close(Screen::FadeToBlackLoading);
    drop(t);
    let module = rules::rules(world).module();
    let mut e = paragon_core::scripting::events::EventData::new(PARTYPICKER_INIT);
    e.creator = module;
    e.target = module;
    let ran = rules::with_scripts(world, |w, install, cache, talks| {
        crate::scripting::event_now_with(w, install, cache, talks, module, e, None)
    });
    if let Some(Err(err)) = ran {
        warn!("party picker: PARTYPICKER_INIT: {err}");
    }
    let w = rules::rules(world);
    // `BuildEntries` (0x0076C170, core's `build_entries`), which `Update` (0x0076C720) runs after PARTYPICKER_INIT: the
    // entries, the slots and the locks; none where the module's picker table is missing.
    let built =
        crate::ui::picker_stage::build_entries(&install, w, &w.interface().party_picker_table).unwrap_or_default();
    let order = picker_order(&install, &w.interface().party_picker_table);
    info!(
        "party picker: open (status {}), chosen {:?}, locked {:?}, entries {:?}, offered {:?}",
        w.interface().party_picker,
        built.chosen,
        built.locked,
        built.entries.iter().map(|e| e.creature).collect::<Vec<_>>(),
        paragon_core::game_modes::screens::picker_offered(w, &order)
    );
    let mut t = tree.0.lock().unwrap();
    t.full_screens.show_only(Screen::PartyPicker);
    t.picker = Some(PickerView {
        chosen: built.chosen,
        locked: built.locked,
        entries: built.entries,
        order,
        ..PickerView::default()
    });
}

/// The picker table's tags as `CCParty::BuildPartyPickerList` (0x00638580) reads them for paragon-core's
/// `party_picker_entries`: the table the module names (`CCModule::GetPartyPicker` 0x0062EE20, `table`, "partypicker"
/// unless a script's `SetPartyPickerStage` changed it) found by name (`GdaStore::FindTableByName` 0x004E0590, none and so no
/// tags where there is no such table, 0x00638705), every row by index (its row count, slot +0x14, 0x00638712; the merged
/// rows are by ID) and of each the string of column [`PICKER_TAG_COLUMN`] (slot +0x30, `M2DA::GetStringByIndices`
/// 0x004EC250, at 0x00638746). That getter refuses only a column past the row's fields (0x004EC2E2), the row then skipped
/// (0x0063874A) and the rows after it still read: a table without the column gives no tags here.
///
/// Left: a cell of the column that is no string. The exe reads it as whatever `ReadWStringById` (0x004EC010) answers and
/// seats it; here the row is skipped. partypicker.gda's third column is its Tag, a string in every row, and no shipped
/// module names another table (dev/ledger_notes.csv, 0x00767830).
fn picker_order(install: &daolib_sys::Index, table: &str) -> Vec<String> {
    let Some(worksheet) = paragon_data::install_data::worksheet_named(install, table) else {
        return Vec::new();
    };
    let Some(column) = install
        .worksheet_columns(worksheet)
        .ok()
        .and_then(|columns| columns.get(PICKER_TAG_COLUMN).copied())
    else {
        return Vec::new();
    };
    install
        .worksheet_rows(worksheet)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|row| {
            install
                .worksheet_cell_hashed(worksheet, row, column)
                .ok()?
                .text()
                .map(str::to_owned)
        })
        .collect()
}

/// The picker table's column of tags, by index (`PUSH 0x2` at 0x00638739, the string getter's column): the row's third
/// field (the getter reads field 0x2715 + the index, 0x004EC2EE), the ID column counted (`Index::worksheet_columns` lists
/// it first).
const PICKER_TAG_COLUMN: usize = 2;

/// The followers' names and portraits for the movie, and the one under the pointer (the area's own figures: the engine's
/// stage is not made, #152); a left click the movie did not take chooses or unchooses it, as the scene's click does.
/// Exclusive: the click chooses through the rules' world. The rules and the stage are read first ([`pointer_over`]), the
/// interface's flags and the pointer's press after, then the click made.
pub(crate) fn pointer(
    world: &mut World,
    read: &mut SystemState<PointerRead>,
    write: &mut SystemState<(
        ResMut<crate::ui::hud::GuiTaken>,
        ResMut<crate::ui::gui::remote_hooks::GuiInput>,
        Res<ButtonInput<MouseButton>>,
    )>,
) {
    if !rules::has_rules(world) {
        return;
    }
    let Ok((_, remote, _)) = write.get_mut(world) else {
        return;
    };
    let remote_cursor = remote.cursor;
    let Ok(read) = read.get(world) else {
        return;
    };
    let tree = SharedTree::clone(&read.tree);
    let over = pointer_over(read, rules::rules(world), remote_cursor);
    let Ok((mut gui, mut remote, mouse)) = write.get_mut(world) else {
        return;
    };
    let Some(over) = over else {
        remote.last_press = None;
        return;
    };
    // A click: SelectPartyMemberUnderCursorMessage (0x00768AE0), which picks its own entry under the cursor (`over`, the
    // call at 0x00768B2F). The interface's slot 0x11C (the pointer over it) is what the movie took; the remote's press is
    // over none.
    let remote_click = remote.last_press.take().is_some();
    let over_gui = gui.0 && !remote_click;
    gui.0 = true;
    if mouse.just_pressed(MouseButton::Left) || remote_click {
        let mut t = tree.0.lock().unwrap();
        let status = t.picker_status;
        let phase = t.picker_phase;
        let picker = t.picker.as_mut().unwrap();
        // paragon-core's `handle_message_select_party_member_under_cursor_message`.
        if paragon_core::game_modes::screens::handle_message_select_party_member_under_cursor_message(
            rules::rules_mut(world),
            &mut picker.chosen,
            &phase,
            status,
            over_gui,
            over,
        ) {
            info!("party picker: {over:?} toggled, chosen {:?}", picker.chosen);
        }
    }
}

/// What [`pointer`] reads of the app: the tree, the tables and the portraits' names, the window and the camera, and the
/// stage's clones and their bodies.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct PointerRead<'w, 's> {
    tree: Res<'w, SharedTree>,
    install: Res<'w, Install>,
    talks: Res<'w, crate::conversation::dialogue::talks::Talks>,
    portraits: Res<'w, crate::ui::portrait::PortraitNames>,
    window: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    cameras: Query<'w, 's, (&'static Camera, &'static GlobalTransform), With<crate::render::render_path::PathCamera>>,
    clones: Query<
        'w,
        's,
        (
            Entity,
            &'static crate::ui::picker_stage::PickerClone,
            &'static GlobalTransform,
        ),
    >,
    figures: Query<'w, 's, &'static crate::creature::figure::HasFigure>,
    shapes: Query<'w, 's, &'static crate::creature::body_shapes::BodyShapes>,
    globals: Query<'w, 's, &'static GlobalTransform>,
}

/// The followers' names and portraits kept for the movie, and the entry under the pointer (the window's, or the remote
/// control's `remote_cursor`): None where no picker is up, else the one the pointer is over.
fn pointer_over(
    read: PointerRead,
    w: &paragon_core::world::World,
    remote_cursor: Option<(f64, f64)>,
) -> Option<Option<u32>> {
    let PointerRead {
        tree,
        install,
        talks,
        portraits,
        window,
        cameras,
        clones,
        figures,
        shapes,
        globals,
    } = read;
    let mut t = tree.0.lock().unwrap();
    t.picker_status = w.interface().party_picker;
    // The update picks only while the picker is open (0x0076C720, core's `runs`): a closing one keeps the entry it had.
    let runs = t.picker_phase.runs();
    let picker = t.picker.as_mut()?;
    let offered = paragon_core::game_modes::screens::picker_offered(w, &picker.order);
    for &o in offered.iter().chain(&picker.chosen) {
        let Some(obj) = w.get(o) else { continue };
        let name = obj.name.text.clone().unwrap_or_else(|| {
            install
                .0
                .read(&format!("{}.utc", obj.resref))
                .ok()
                .and_then(|b| talks.text_of(Template::parse(&b).ok()?.creature().loc_name()))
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
    let cursor = remote_cursor
        .map(|(x, y)| Vec2::new(x as f32, y as f32))
        .or_else(|| window.single().ok().and_then(|w| w.physical_cursor_position()));
    let scale = window.single().map_or(1.0, |w| w.scale_factor());
    let ray = cursor.and_then(|c| {
        let (camera, eye) = cameras.iter().find(|(c, _)| c.is_active)?;
        camera.viewport_to_world(eye, c / scale).ok()
    });
    // The stage's pick (`PickEntryUnderCursor` 0x007675B0, core's `pick_entry_under_cursor`): what the ray meets under its
    // mask, Creatures with the selection group (0x007676A4, 0x007676A6), nearest first, matched to the entries. Of each
    // clone that is its coarse selection actor (`CreateCoarseSelectionActor` 0x006A1730 at 0x0076644E, a living creature's
    // capsule) and its model's body shapes, of which `World::Raycast` (core's `raycast`, the selection-volume flag set by
    // `PUSH 0x1` at 0x007676A4, a buffer of 0x20) keeps one for an object unless either is a selection actor's, taken as
    // the nearest as the cursor's pick does (controls.rs `creature_bodies`).
    let over = ray
        .and_then(|ray| {
            use crate::input::controls::{body_hit, body_size, selection_capsule};
            use paragon_core::gui::panels::party::{StageHit, pick_entry_under_cursor};
            let mut met: Vec<(f32, StageHit)> = Vec::new();
            for (clone, o, at) in &clones {
                let owner = Some(o.0);
                if let Some((_, model)) = w.get(o.0).zip(w.model_state(o.0)) {
                    let (ps, height) = body_size(&install.0, w.creature(o.0), model);
                    let (a, b, r) = selection_capsule(at.translation(), ps, height);
                    if let Some(t) = body_hit(ray, a, b, r) {
                        let groups = paragon_core::input::pick::SELECTION;
                        met.push((t, StageHit { owner, groups }));
                    }
                }
                let bodies = figures
                    .get(clone)
                    .ok()
                    .and_then(|f| shapes.get(f.entity()).ok())
                    .map_or_else(Vec::new, |s| s.capsules(&globals))
                    .into_iter()
                    .filter_map(|(a, b, r)| body_hit(ray, a, b, r));
                let groups = crate::creature::body_shapes::BODY_MASK;
                met.extend(bodies.map(|t| (t, StageHit { owner, groups })));
            }
            met.sort_by(|a, b| a.0.total_cmp(&b.0));
            // PickEntryUnderCursor's buffer of 0x20 records and its selection-volume flag (0x007676A4).
            let kept = paragon_core::input::pick::raycast(met, crate::movement::ground::CURSOR_HITS, true, |(_, h)| {
                (h.owner, h.groups)
            });
            let hits: Vec<StageHit> = kept.into_iter().map(|(_, hit)| hit).collect();
            pick_entry_under_cursor(&hits, &picker.entries).map(|i| picker.entries[i].creature)
        })
        .filter(|o| offered.contains(o));
    let described = over.map(|o| {
        let name = picker.names.get(&o).map_or_else(String::new, |n| n.0.clone());
        // The description (GameModePartyPicker's update, 0x0076C9E2): string 0x4F7B7 ("Level"), a space, the creature's level
        // (`CCCreature::GetLevel` 0x00630460: the sixteenth attribute's total, +0x78, truncated: property 15), a space and the class's
        // name (CCCreatureStats' +0x7C, the class's NameStrRef as gui.rs's `Stats.ClassName`).
        let level = w.property(o, 15, paragon_core::world::properties::PropertyValue::Total) as i32;
        let class = install
            .0
            .worksheet_cell(
                3,
                w.property(o, 27, paragon_core::world::properties::PropertyValue::Total) as i32,
                "NameStrRef",
            )
            .ok()
            .and_then(|c| c.number())
            .and_then(|n| talks.string(n as u32))
            .unwrap_or_default();
        let label = talks.string(0x4F7B7).unwrap_or_default();
        let description =
            paragon_core::gui::mode_effects::PartyPickerPhase::mouse_over_description(&label, level, &class);
        (o, name, description)
    });
    if runs {
        picker.over = described;
    }
    Some(over)
}

pub(crate) mod scene {
    use crate::ui::gui::dispatch::Cx;

    /// `GUIPartyPicker::OnShow` (0x0072B5B0), as the scene comes up: the list is built (`CCParty::BuildPartyPickerList`, `open`), the
    /// application's pause is kept and lifted (`SetPaused(0)`).
    pub(crate) fn on_show(cx: &mut Cx) {
        let kept = paragon_core::gui::panels::party::kept_pause_lifted(cx.world);
        cx.world.interface_mut().picker_was_paused = kept;
    }

    /// `GUIPartyPicker::Close` (0x0072B550), as the scene goes: the pause it kept is put back (`SetPaused`).
    pub(crate) fn close(cx: &mut Cx) {
        let kept = cx.world.interface().picker_was_paused;
        cx.world.set_paused(kept); // 0x0072B568
    }
}

/// The picker's messages (paragon-core's `panels::party::message`). True where it was one.
pub(crate) fn message(message: &str, tree: &SharedTree, world: &mut paragon_core::world::World) -> bool {
    let mut log = Vec::new();
    let taken = paragon_core::gui::panels::party::message(message, &mut tree.0.lock().unwrap(), world, &mut log);
    for line in log {
        info!("{line}");
    }
    taken
}

/// The cover's message (paragon-core's `panels::party::fade_message`). True where it was one.
pub(crate) fn fade_message(message: &str, tree: &SharedTree) -> bool {
    paragon_core::gui::panels::party::fade_message(message, &mut tree.0.lock().unwrap())
}

/// The update's closing step (`GameModePartyPicker::Update` 0x0076C720, [`paragon_core::gui::mode_effects::PartyPickerPhase::update`]): the mode
/// waits for the cover, its byte or 2 s (0x00B1D0E4), then hides scene 0x1B and finishes; the controller's leave
/// (0x0076BEC0) hides the cover 0x22 and destroys the clones. The wait runs on the real clock (the picker holds the game's).
/// Exclusive: the mode's finish is the rules' world's.
pub(crate) fn close_step(world: &mut World) {
    if !rules::has_rules(world) {
        return;
    }
    let Some(tree) = world.get_resource::<SharedTree>().cloned() else {
        return;
    };
    let delta = world.resource::<Time<Real>>().delta_secs();
    let mut t = tree.0.lock().unwrap();
    if t.picker.is_none() || !t.picker_phase.closing {
        return;
    }
    let ready = t.fade_complete;
    if t.picker_phase.update(delta, ready) != paragon_core::gui::mode_effects::PickerStep::Close {
        return;
    }
    t.picker = None;
    t.picker_phase = Default::default();
    t.fade_complete = false;
    // The leave's `CloseScene(0x22)` (0x0076BEC0): the cover was shown on no stack.
    t.full_screens.close(Screen::FadeToBlackLoading);
    t.full_screens.hide_and_unstack(Screen::PartyPicker);
    drop(t);
    close(rules::rules_mut(world));
}

/// The picker's mode finished (`IsFinished` 0x0076AAB0): the controller's take (0x00640C60) serves the stack first, a
/// conversation or a cut a script asked for while the picker was up, and then the base slot (+0x8C), the standing explore or
/// combat (DAOLib dev/CUTSCENES.md "Who takes it": the base slot is not cleared when taken, so a finished stack mode falls
/// back to it), whatever mode the picker was asked from.
fn close(w: &mut paragon_core::world::World) {
    w.finish_party_picker();
    info!(
        "party picker: closed, the party {:?}",
        paragon_core::game::party::membership::members(w)
    );
}

/// GameModePartyPicker has no world pass (its slot 18 is the false stub 0x005C5E80, where explore's and GUI's answer true),
/// so the area stands while it is up. core's `GameMode::runs_world` holds the AI pass the same way; the app's other systems
/// have no such gate, so the virtual clock is held for them while the picker is up (the ledger's row for 0x005C5E80). It is
/// no pause of the game's: the exe's picker calls no `SetPaused`, so the world's flag is left as it is.
pub(crate) fn hold(tree: Res<SharedTree>, holds: Option<ResMut<crate::frame::ClockHolds>>) {
    let up = tree.0.lock().unwrap().picker.is_some();
    if let Some(mut holds) = holds
        && holds.picker != up
    {
        holds.picker = up;
    }
}

/// Escape: ExitPartyPickerMessage (the picker's own binding), the picker closed with the party unchanged. Exclusive: the
/// message is the rules' world's.
pub(crate) fn keys(world: &mut World) {
    if !rules::has_rules(world) {
        return;
    }
    let (Some(keys), Some(tree)) = (
        world.get_resource::<ButtonInput<KeyCode>>(),
        world.get_resource::<SharedTree>().cloned(),
    ) else {
        return;
    };
    if keys.just_pressed(KeyCode::Escape) && tree.0.lock().unwrap().picker.is_some() {
        message("ExitPartyPickerMessage", &tree, rules::rules_mut(world));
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
        app.init_resource::<SharedTree>().init_resource::<Time<Virtual>>();
        rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        app.add_plugins(crate::modes::ModesPlugin);
        crate::ui::gui::add_mode_hooks(&mut app);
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
        let mut script = paragon_core::world::World::default();
        assert!(message("ShowPartyPicker", &tree, &mut script));
        rules::rules_into(app.world_mut(), script);
        app.update();
        let world = rules::rules(app.world());
        assert_eq!(
            world.game_mode_controller().mode(),
            GameMode::Explore,
            "filed, not switched"
        );
        assert!(!opened(&app), "no enter before the take");
        rules::rules_mut(app.world_mut()).advance_clock(1.0);
        crate::modes::update_for_test(app.world_mut());
        app.update();
        let world = rules::rules(app.world());
        assert_eq!(world.game_mode_controller().mode(), GameMode::PartyPicker);
        assert!(opened(&app), "the enter ran after the take");
    }

    /// The picker's enter from the GUI mode shall follow that mode's leave, which pops every full-screen screen
    /// (`GameModeGUI::Leave` 0x007188C0, then `GameModePartyPicker::Enter` 0x0076CF40, inside one switch); from explore no
    /// screen is popped.
    #[test]
    fn the_pickers_enter_from_the_gui_mode_pops_the_screens() {
        for (from, popped) in [(GameMode::Gui, true), (GameMode::Explore, false)] {
            let mut world = paragon_core::world::World::default();
            world.game_mode_controller_mut().set_mode_for_test(from);
            let mut app = App::new();
            app.init_resource::<SharedTree>();
            rules::rules_into(app.world_mut(), world);
            app.add_plugins(crate::modes::ModesPlugin);
            crate::ui::gui::add_mode_hooks(&mut app);
            app.update();
            let tree = app.world().resource::<SharedTree>().clone();
            tree.0.lock().unwrap().full_screens.show_only(Screen::Inventory);
            crate::modes::enter_for_test(app.world_mut(), GameMode::PartyPicker);
            let t = tree.0.lock().unwrap();
            assert_eq!(!t.up(Screen::Inventory), popped, "from {from:?}");
            assert!(t.picker_phase.opening, "from {from:?}: the enter ran");
        }
    }
}
