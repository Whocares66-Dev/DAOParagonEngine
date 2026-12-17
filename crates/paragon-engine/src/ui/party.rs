//! The party picker (#147): the game's partypicker.gfx (scene 0x1B, GameModePartyPicker, game mode 12), opened where
//! the scripts call ShowPartyPickerGUI. The picker's rules (who is offered and locked, a click, Accept's states and
//! events) are paragon-core's `screens` module, read from the exe's handlers; this file is the screen: the movie's
//! paths, the scene's pointer, the messages routed.
//!
//! What was taken from where:
//! - The movie (partypicker.gfx's ActionScript, FFDec export of the install's): four portraits at the bottom, the
//!   chosen `PartyPicker.SelectedPartyMember.<0..3>` (`.ID`, `.Portrait`, `.PortraitProperties.PortraitTint`), a lock
//!   on each whose ID is in `PartyPicker.LockedPartyMembers`; a tooltip of `PartyPicker.MouseOverName` and
//!   `MouseOverDescription`; Accept sends `GameModeController.SubmitPartyChanges`, Remove All
//!   `GameModeController.ClearPartyPicker` (disabled unless `Party.PartyPickerGUIStatus` is PP_GUI_STATUS_USE, 2), a
//!   portrait's click `GameModeController.UnselectPartyMember <slot>`. A click on a follower in the scene is the
//!   binding SelectPartyMemberUnderCursorMessage (DAOLib message_handlers.csv; Eluvian's `party` tool drives it so, up
//!   to four chosen).
//! - The scripts (the toolset's): ShowPartyPickerGUI is called after a recruit (player_core's PARTY_MEMBER_HIRED, with
//!   SetPartyPickerGUIStatus(2)) and at the camp's exit; the module gets EVENT_TYPE_PARTYPICKER_INIT (104) just before
//!   the picker opens (sp_module_travel locks Alistair and Morrigan with FOLLOWER_STATE_LOCKEDACTIVE there before
//!   Lothering), EVENT_TYPE_PARTYMEMBER_ADDED (66) and DROPPED (67) with the follower as object 0 for each change the
//!   picker makes (module_core activates or deactivates it and sets its IN_PARTY or IN_CAMP flag), and
//!   EVENT_TYPE_PARTYPICKER_CLOSED (71) after (sp_module_ppicker_closed, which does nothing when the status is
//!   READ_ONLY).
//! - Follower states (DAOLib dev/PARTY.md): ACTIVE 1 and LOCKEDACTIVE 7 are the party, AVAILABLE 2 in the pool but not
//!   in it; the engine's own events (66, 67) are the picker's (0x00636F50, 0x00766AB0).
//!
//! The scene: the engine shows the followers on the stage area (`char_stage`, their `char_<tag>` marks);
//! gui_picker_stage.rs makes their figures and the camera, and the pointer here picks among them by a ray (DAOLib
//! 403427d, 0x007675B0).

use crate::scripting::rules;
use crate::ui::gui::SharedTree;
use crate::world::level::Install;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use paragon_core::game::combat::CreatureData;
use paragon_core::game::party::{PartyData, selection::controlled};
use paragon_core::gui::full_screen::Screen;
use paragon_core::gui::panels::party::{PickerView, StageHit, pick_entry_under_cursor};
use paragon_core::input::pick::SELECTION;
use paragon_core::world::ActiveModule;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::object_table::Objects;
use paragon_core::world::state::{object::place::Place, script_variables::ScriptState};
use std::collections::HashMap;
use std::sync::{Arc, Weak};

use paragon_core::game_modes::screens::PARTYPICKER_INIT;
use paragon_core::gui::GameMode;

/// The picker's enter, run where the controller's update has taken the request ShowPartyPickerMessage filed
/// (0x007183A0: only `SetGameMode(12, 0, 0)`, CALL 0x007183B1; the frame's head, CALL 0x00641F9A): `OnEnter` of mode
/// 12, at the switch (crate::modes). From GameModeGUI the switch was that mode's leave first (0x007188C0): every
/// full-screen screen popped ([`crate::ui::gui::pop_full_screens`]), the game's unpause being the leave's own in core;
/// then the picker's enter (0x0076CF40), which pauses nothing: game mode 12 with the cover scene up. The module's
/// PARTYPICKER_INIT is run and the screen put up over the party as it stands by [`open_step`].
pub(crate) fn open(tree: Res<SharedTree>, left: Option<Res<PreviousState<GameMode>>>) {
    if left.is_some_and(|left| *left.get() == GameMode::Gui) {
        tree.lock().pop_full_screens();
    }
    // `GameModePartyPicker::Enter` (0x0076CF40): the cover scene 0x22 shown (`ShowScene`, slot 0x34, CALL at
    // 0x0076D156) and the mode opening (+0xA0 set); the entries are built when the update's wait for the cover ends
    // ([`open_step`]).
    let mut t = tree.lock();
    paragon_core::gui::panels::party::gui_fade_to_black_loading_on_show(&mut t);
    t.picker_phase = paragon_core::gui::mode_effects::PartyPickerPhase::entered();
}

/// The update's opening step (`GameModePartyPicker::Update` 0x0076C720,
/// [`paragon_core::gui::mode_effects::PartyPickerPhase::update`]): once the cover is ready or 2 s have passed, the
/// module's PARTYPICKER_INIT is run, the entries are built, scene 0x1B is shown and the cover 0x22 hidden. Run in mode
/// 12 alone (its run condition, gui.rs).
pub(crate) fn open_step(
    object_table: Option<Res<Objects>>,
    tree: Option<Res<SharedTree>>,
    install: Option<Res<Install>>,
    talks: Option<Res<crate::conversation::dialogue::talks::Talks>>,
    time: Res<Time<Real>>,
    mut commands: Commands,
) {
    let (Some(_), Some(tree), Some(install), Some(_)) = (object_table, tree, install, talks) else {
        return;
    };
    let delta = time.delta_secs();
    let mut t = tree.lock();
    if !t.picker_phase.opening {
        return;
    }
    let ready = t.fade_complete;
    // The update answers Open once per enter, and clears the opening flag (+0xA0) as it does: the step's own part is
    // done here, where it answered, and only the world's part waits for the queue (#601, #152: a queued part that
    // tested the flag again found it cleared and never opened the picker).
    if t.picker_phase.update(delta, ready) != paragon_core::gui::mode_effects::PickerStep::Open {
        return;
    }
    t.picker_phase = Default::default();
    t.fade_complete = false;
    // `CloseScene(0x22)` (0x0076C720): the cover was shown on no stack.
    t.full_screens.close(Screen::FadeToBlackLoading);
    drop(t);
    let tree = SharedTree::clone(&tree);
    let install = install.0.clone();
    commands.queue(move |world: &mut World| finish_opening(world, &tree, &install));
}

/// The opening's world part, after [`open_step`] closed the cover: the module's PARTYPICKER_INIT, then the entries
/// built and the picker's view made.
fn finish_opening(world: &mut World, tree: &SharedTree, install: &paragon_assets::Index) {
    let module = world.resource::<ActiveModule>().0;
    let mut e = paragon_core::scripting::events::EventData::new(PARTYPICKER_INIT);
    e.creator = module;
    e.target = module;
    let ran = rules::with_scripts(world, |w, install, cache, talks| {
        crate::scripting::event_now_with(w, install, cache, talks, module, e, None)
    });
    if let Some(Err(err)) = ran {
        warn!("party picker: PARTYPICKER_INIT: {err}");
    }
    let w = paragon_core::world::World::from_ecs(world);
    // `BuildEntries` (0x0076C170, core's `build_entries`), which `Update` (0x0076C720) runs after PARTYPICKER_INIT: the
    // entries, the slots and the locks; none where the module's picker table is missing.
    let built =
        crate::ui::picker_stage::build_entries(install, w, &w.interface().party_picker_table).unwrap_or_default();
    let order = crate::ui::picker_stage::picker_order(install, &w.interface().party_picker_table);
    info!(
        "party picker: open (status {}), chosen {:?}, locked {:?}, entries {:?}, offered {:?}",
        w.interface().party_picker,
        built.chosen,
        built.locked,
        built.entries.iter().map(|e| e.creature).collect::<Vec<_>>(),
        paragon_core::game_modes::screens::picker_offered(w, &order)
    );
    let mut t = tree.lock();
    t.full_screens.show_only(Screen::PartyPicker);
    t.picker = Some(PickerView {
        chosen: built.chosen,
        locked: built.locked,
        entries: built.entries,
        order,
        ..PickerView::default()
    });
}

/// Refreshes the picker and tests its stage ray. Only a click needs to apply core's picker transition.
pub(crate) fn pointer(
    read: PointerRead,
    interface: Res<paragon_core::gui::Interface>,
    mut input: ParamSet<(&World, PointerInput)>,
    mut scratch: Local<PointerScratch>,
    mut commands: Commands,
) {
    let (over, click) = {
        let mut input = input.p1();
        let Some(over) = pointer_over(&read, &interface, input.remote.cursor, &mut scratch) else {
            if input.remote.last_press.is_some() {
                input.remote.last_press = None;
            }
            return;
        };
        let remote_click = input.remote.last_press.is_some();
        if remote_click {
            input.remote.last_press = None;
        }
        if !input.gui.0 {
            input.gui.0 = true;
        }
        let pressed = input.mouse.just_pressed(MouseButton::Left) || remote_click;
        (over, stage_takes_press(pressed, input.over_interface.over))
    };
    let mut t = read.tree.lock();
    let runs = t.picker_phase.runs();
    let Some(picker) = t.picker.as_mut() else { return };
    if runs {
        if let Some(o) = over {
            update_hover(
                picker,
                o,
                paragon_core::world::World::from_ecs(input.p0()),
                &read,
                &mut scratch,
            );
        } else {
            picker.over = None;
            scratch.hover = None;
        }
    }
    drop(t);
    if click && let Some(over) = over {
        commands.run_system_cached_with(select_under_cursor, over);
    }
}

/// Whether a left press is the stage's SelectPartyMemberUnderCursorMessage: the handler (0x00768AE0) does nothing while
/// the pointer is over the interface, `MouseOverInterface` (0x00511420 through the GUI system's slot 0x11C, the test at
/// 0x00768B26): a movie's visible shape under the pointer or a movie holding the capture
/// ([`crate::ui::hud::PointerOverGui`], what the movies' frame found). Not whether a movie's button took the press:
/// partypicker.gfx's Accept and Remove All answer clicks from their listeners, so a press on them is not "taken", and the
/// figure lying behind Accept was toggled by it. A press from the remote control's `paragon/gui` is the same press.
fn stage_takes_press(pressed: bool, mouse_over_interface: bool) -> bool {
    pressed && !mouse_over_interface
}

/// A stage click only changes the picker's slots. Selecting outside camp requests a portrait only
/// when the follower does not already have a rendered portrait, avoiding a token-swap flicker.
fn select_under_cursor(
    In(who): In<u32>,
    tree: Res<SharedTree>,
    party: Res<PartyData>,
    table: Res<Objects>,
    places: Query<&Place>,
    scripts: Query<&ScriptState>,
    portrait_names: Option<Res<crate::ui::portrait::PortraitNames>>,
    mut portraits: MessageWriter<paragon_core::gui::PortraitRender>,
) {
    use paragon_core::game::party::membership::{ACTIVE, AVAILABLE, leader};
    use paragon_core::game_modes::screens::{PICKER_FREE, PICKER_MOST, PP_GUI_STATUS_USE};

    let mut t = tree.lock();
    if !t.picker_phase.runs() || t.picker_status != PP_GUI_STATUS_USE {
        return;
    }
    let Some(picker) = t.picker.as_mut() else { return };
    let state = party.membership.record(who).map(|follower| follower.state.script());
    if who == leader(&party) || !matches!(state, Some(ACTIVE | AVAILABLE)) {
        return;
    }
    let chosen = &mut picker.chosen;
    if let Some(slot) = chosen.iter_mut().find(|slot| **slot == who) {
        *slot = PICKER_FREE;
        while chosen.last() == Some(&PICKER_FREE) {
            chosen.pop();
        }
    } else {
        if chosen.iter().filter(|&&id| id != PICKER_FREE).count() >= PICKER_MOST {
            return;
        }
        let in_camp = table
            .entity(controlled(&party))
            .and_then(|entity| places.get(entity).ok())
            .and_then(|place| table.entity(place.area))
            .and_then(|area| scripts.get(area).ok())
            .and_then(|script| script.locals.ints.get("AREA_PARTY_CAMP"))
            .is_some_and(|camp| *camp != 0);
        let has_portrait = portrait_names.is_some_and(|names| names.0.contains_key(&who));
        if !in_camp && !has_portrait {
            portraits.write(paragon_core::gui::PortraitRender { creature: who });
        }
        if let Some(slot) = chosen.iter_mut().find(|slot| **slot == PICKER_FREE) {
            *slot = who;
        } else {
            chosen.push(who);
        }
    }
    info!("party picker: {who} toggled, chosen {chosen:?}");
}

#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct PointerInput<'w> {
    gui: ResMut<'w, crate::ui::hud::GuiTaken>,
    over_interface: Res<'w, crate::ui::hud::PointerOverGui>,
    remote: ResMut<'w, crate::ui::gui::remote_hooks::GuiInput>,
    mouse: Res<'w, ButtonInput<MouseButton>>,
}

#[derive(Default)]
pub(crate) struct PointerScratch {
    offered: Vec<u32>,
    hits: Vec<(f32, StageHit)>,
    strings: Option<Weak<paragon_assets::Strings>>,
    names: HashMap<u32, String>,
    install: Option<Weak<paragon_assets::Index>>,
    hover: Option<(u32, i32, i32)>,
}

fn update_hover(
    picker: &mut PickerView,
    who: u32,
    world: &paragon_core::world::World,
    read: &PointerRead,
    scratch: &mut PointerScratch,
) {
    use paragon_core::gui::mode_effects::PartyPickerPhase;
    use paragon_core::world::properties::PropertyValue::Total;

    let level = world.property(who, paragon_core::game::creature_update::LEVEL, Total) as i32;
    let class = world.property(who, paragon_core::game::abilities::gate::CURRENT_CLASS, Total) as i32;
    let key = (who, level, class);
    let name = picker.names.get(&who).map_or("", |n| n.0.as_str());
    if scratch.hover != Some(key) || picker.over.as_ref().is_none_or(|entry| entry.0 != who) {
        let data = crate::scripting::install_data::InstallData::new(&read.install.0, Some(&read.talks));
        let description = PartyPickerPhase::entry_description(world, &data, who);
        picker.over = Some((who, name.to_owned(), description));
        scratch.hover = Some(key);
    } else if let Some((_, shown, _)) = &mut picker.over
        && shown != name
    {
        name.clone_into(shown);
    }
}

/// What [`pointer`] reads of the app: the tree, the tables and the portraits' names, the window and the camera, and the
/// stage's clones and their bodies.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct PointerRead<'w, 's> {
    hero: Res<'w, paragon_core::world::ActiveHero>,
    tree: Res<'w, SharedTree>,
    install: Res<'w, Install>,
    talks: Res<'w, crate::conversation::dialogue::talks::Talks>,
    portraits: Res<'w, crate::ui::portrait::PortraitNames>,
    party: Res<'w, PartyData>,
    table: Res<'w, Objects>,
    objects: Query<
        'w,
        's,
        (
            &'static Object,
            Option<&'static ModelState>,
            Option<&'static CreatureData>,
        ),
    >,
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
    read: &PointerRead,
    interface: &paragon_core::gui::Interface,
    remote_cursor: Option<(f64, f64)>,
    scratch: &mut PointerScratch,
) -> Option<Option<u32>> {
    let PointerRead {
        hero,
        tree,
        install,
        talks,
        portraits,
        party,
        table,
        objects,
        window,
        cameras,
        clones,
        figures,
        shapes,
        globals,
    } = read;
    let mut t = tree.lock();
    t.picker_status = interface.party_picker;
    // The update picks only while the picker is open (0x0076C720, core's `runs`): a closing one keeps the entry it had.
    let picker = t.picker.as_mut()?;
    let hero = hero.0;
    let strings = talks.strings();
    if scratch.strings.as_ref().map(Weak::as_ptr) != strings.as_ref().map(Arc::as_ptr) {
        scratch.strings = strings.as_ref().map(Arc::downgrade);
        scratch.names.clear();
        scratch.hover = None;
    }
    if scratch.install.as_ref().map(Weak::as_ptr) != Some(Arc::as_ptr(&install.0)) {
        scratch.install = Some(Arc::downgrade(&install.0));
        scratch.hover = None;
    }
    let object = |id| objects.get(table.entity(id)?).ok();
    scratch.offered.clear();
    scratch.offered.extend(picker.order.iter().flat_map(|tag| {
        party.membership.pool().iter().copied().filter(move |&id| {
            id != hero
                && id != paragon_core::scripting::value::OBJECT_INVALID
                && object(id).is_some_and(|(o, _, _)| {
                    o.kind == paragon_core::world::state::object::ObjectType::Creature && o.tag == *tag
                })
        })
    }));
    for &o in scratch.offered.iter().chain(&picker.chosen) {
        let Some((obj, _, _)) = object(o) else { continue };
        // Its `.ObjectID.Name` (`LocString::GetText` 0x004D1EB0 of the creature's +0xD4).
        let name = match (
            obj.name.text.as_deref(),
            obj.name.strref.and_then(|id| u32::try_from(id).ok()),
        ) {
            (Some(text), _) => text,
            (None, Some(id)) => scratch
                .names
                .entry(id)
                .or_insert_with(|| {
                    strings
                        .as_ref()
                        .and_then(|strings| strings.lookup(id))
                        .unwrap_or_default()
                })
                .as_str(),
            (None, None) => "",
        };
        let (shown, tag, portrait, _) = picker.names.entry(o).or_insert_with(|| {
            (
                String::new(),
                String::new(),
                None,
                crate::ui::portrait::tint_of(&install.0, &obj.tag),
            )
        });
        if shown != name {
            name.clone_into(shown);
        }
        if *tag != obj.tag {
            tag.clone_from(&obj.tag);
        }
        let token = portraits.0.get(&o);
        if portrait.as_ref() != token {
            match (portrait.as_mut(), token) {
                (Some(shown), Some(token)) => shown.clone_from(token),
                _ => *portrait = token.cloned(),
            }
        }
    }
    // The pointer: the window's, or the remote control's.
    let cursor = remote_cursor
        .map(|(x, y)| Vec2::new(x as f32, y as f32))
        .or_else(|| window.single().ok().and_then(Window::physical_cursor_position));
    let scale = window.single().map_or(1.0, Window::scale_factor);
    let ray = cursor.and_then(|c| {
        let (camera, eye) = cameras.iter().find(|(c, _)| c.is_active)?;
        camera.viewport_to_world(eye, c / scale).ok()
    });
    // The stage's pick (`PickEntryUnderCursor` 0x007675B0, core's `pick_entry_under_cursor`): what the ray meets under
    // its mask, Creatures with the selection group (0x007676A4, 0x007676A6), nearest first, matched to the entries. Of
    // each clone that is its coarse selection actor (`CreateCoarseSelectionActor` 0x006A1730 at 0x0076644E, a living
    // creature's capsule) and its model's body shapes, of which `World::Raycast` (the selection-volume flag set by
    // `PUSH 0x1` at 0x007676A4, a buffer of 0x20) keeps one for an object unless either is a selection actor's, the
    // body's nearest shape as the cursor's pick takes it (controls.rs `creature_bodies`) ([`stage_buffer`]).
    let over = ray
        .and_then(|ray| {
            use crate::input::controls::{body_hit, body_size, selection_capsule};
            let met = &mut scratch.hits;
            met.clear();
            for (clone, o, at) in clones {
                let owner = Some(o.0);
                if let Some((_, Some(model), creature)) = object(o.0) {
                    let (ps, height) = body_size(&install.0, creature, model);
                    let (a, b, r) = selection_capsule(at.translation(), ps, height);
                    if let Some(t) = body_hit(ray, a, b, r) {
                        let groups = SELECTION;
                        met.push((t, StageHit { owner, groups }));
                    }
                }
                let body = figures
                    .get(clone)
                    .ok()
                    .and_then(|f| shapes.get(f.entity()).ok())
                    .into_iter()
                    .flat_map(|shapes| shapes.shapes_iter(globals))
                    .filter_map(|shape| shape.ray_hit(ray.origin, *ray.direction, f32::MAX))
                    .min_by(f32::total_cmp);
                if let Some(t) = body {
                    let groups = crate::creature::body_shapes::BODY_MASK;
                    met.push((t, StageHit { owner, groups }));
                }
            }
            pick_entry_under_cursor(&stage_buffer(met), &picker.entries).map(|i| picker.entries[i].creature)
        })
        .filter(|o| scratch.offered.contains(o));
    Some(over)
}

/// Part of `GameModePartyPicker::PickEntryUnderCursor` (0x007675B0): the buffer `World::Raycast` (0x006497A0, core's
/// `raycast`, the selection-volume flag set) keeps of the report, its 0x20 records, sorted nearest the camera first
/// (`_qsort` with `World::CompareHitsByCameraDistance` 0x0070B1A0; ties in report order, INFERRED).
fn stage_buffer(hits: &[(f32, StageHit)]) -> Vec<StageHit> {
    let mut kept = paragon_core::input::pick::raycast(
        hits.iter().copied(),
        crate::movement::ground::CURSOR_HITS,
        true,
        |(_, hit)| (hit.owner, hit.groups),
    );
    kept.sort_by(|a, b| a.0.total_cmp(&b.0));
    kept.into_iter().map(|(_, hit)| hit).collect()
}

pub(crate) mod scene {
    use crate::ui::gui::dispatch::Cx;

    /// `GUIPartyPicker::OnShow` (0x0072B5B0), as the scene comes up: the list is built
    /// (`CCParty::BuildPartyPickerList`, `open`), the application's pause is kept and lifted (`SetPaused(0)`).
    pub(crate) fn on_show(cx: &mut Cx) {
        let kept = paragon_core::gui::panels::party::kept_pause_lifted(cx.world);
        cx.world.interface_mut().picker_was_paused = kept;
    }

    /// `GUIPartyPicker::Close` (0x0072B550), as the scene goes: the pause it kept is put back (`SetPaused`).
    pub(crate) fn close(cx: &mut Cx) {
        let kept = cx.world.interface().picker_was_paused;
        cx.world.set_paused(kept, false); // 0x0072B568
    }
}

/// The picker's messages (paragon-core's `panels::party::message`). True where it was one.
pub(crate) fn message(message: &str, tree: &SharedTree, world: &mut paragon_core::world::World) -> bool {
    let mut log = Vec::new();
    let taken = paragon_core::gui::panels::party::message(message, &mut tree.lock(), world, &mut log);
    for line in log {
        info!("{line}");
    }
    taken
}

/// The cover's message (paragon-core's `panels::party::fade_message`). True where it was one.
pub(crate) fn fade_message(message: &str, tree: &SharedTree) -> bool {
    paragon_core::gui::panels::party::fade_message(message, &mut tree.lock())
}

/// The update's closing step (`GameModePartyPicker::Update` 0x0076C720,
/// [`paragon_core::gui::mode_effects::PartyPickerPhase::update`]): the mode waits for the cover, its byte or 2 s
/// (0x00B1D0E4), then hides scene 0x1B and finishes; the controller's leave (0x0076BEC0) hides the cover 0x22 and
/// destroys the clones. The wait runs on the real clock (the picker holds the game's).
pub(crate) fn close_step(
    tree: Option<Res<SharedTree>>,
    time: Res<Time<Real>>,
    mode: Res<paragon_core::game_modes::game_mode_controller::GameModeController>,
    mut interface: ResMut<paragon_core::gui::Interface>,
    party: Res<paragon_core::game::party::PartyData>,
) {
    let Some(tree) = tree else { return };
    let delta = time.delta_secs();
    let mut t = tree.lock();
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
    if mode.mode() == GameMode::PartyPicker && !interface.picker_finished {
        interface.picker_finished = true;
    }
    info!("party picker: closed, the party {:?}", party.membership.active());
}

/// GameModePartyPicker has no world pass (its slot 18 is the false stub 0x005C5E80, where explore's and GUI's answer
/// true), so the area stands while it is up. core's `GameMode::runs_world` holds the AI pass the same way; the app's
/// other systems have no such gate, so the virtual clock is held for them while the picker is up (the ledger's row for
/// 0x005C5E80). It is no pause of the game's: the exe's picker calls no `SetPaused`, so the world's flag is left as it
/// is.
pub(crate) fn hold(tree: Res<SharedTree>, holds: Option<ResMut<crate::frame::ClockHolds>>) {
    let up = tree.lock().picker.is_some();
    if let Some(mut holds) = holds
        && holds.picker != up
    {
        holds.picker = up;
    }
}

/// Escape starts the picker's closing cover without changing the party.
pub(crate) fn keys(
    keys: Option<Res<ButtonInput<KeyCode>>>,
    tree: Option<Res<SharedTree>>,
    rules: Option<Res<Objects>>,
) {
    let (Some(keys), Some(tree), Some(_)) = (keys, tree, rules) else {
        return;
    };
    let mut t = tree.lock();
    if keys.just_pressed(KeyCode::Escape) && t.picker.is_some() {
        paragon_core::gui::panels::party::handle_message_exit_party_picker_message(&mut t);
    }
}

#[cfg(test)]
mod scene_tests {
    use super::*;

    #[test]
    fn a_stage_click_reuses_a_free_slot_and_requests_a_portrait_only_when_selecting() {
        use paragon_core::game::party::membership::{AVAILABLE, set_follower_state};
        use paragon_core::game_modes::screens::{PICKER_FREE, PP_GUI_STATUS_USE};
        use paragon_core::gui::PortraitRender;
        use paragon_core::world::state::object::ObjectType;

        let mut app = App::new();
        app.init_resource::<SharedTree>();
        let world = paragon_core::world::World::install(app.world_mut());
        let follower = world.add(ObjectType::Creature, "follower", "", world.module(), Default::default());
        set_follower_state(world, follower, AVAILABLE);
        let hero = world.hero();
        let tree = app.world().resource::<SharedTree>().clone();
        {
            let mut tree = tree.lock();
            tree.picker_status = PP_GUI_STATUS_USE;
            tree.picker = Some(PickerView {
                chosen: vec![hero, PICKER_FREE, 100],
                ..default()
            });
        }

        let before = app.world().resource::<Messages<PortraitRender>>().len();
        app.world_mut()
            .run_system_cached_with(select_under_cursor, follower)
            .unwrap();
        assert_eq!(tree.lock().picker.as_ref().unwrap().chosen, [hero, follower, 100]);
        assert_eq!(
            app.world()
                .resource::<Messages<PortraitRender>>()
                .iter_current_update_messages()
                .last()
                .unwrap()
                .creature,
            follower
        );

        assert_eq!(app.world().resource::<Messages<PortraitRender>>().len(), before + 1);
        app.world_mut()
            .run_system_cached_with(select_under_cursor, follower)
            .unwrap();
        assert_eq!(tree.lock().picker.as_ref().unwrap().chosen, [hero, PICKER_FREE, 100]);
        assert_eq!(app.world().resource::<Messages<PortraitRender>>().len(), before + 1);

        // Selecting a follower whose portrait is already registered does not trigger a redundant re-render.
        let mut names = crate::ui::portrait::PortraitNames::default();
        names.0.insert(follower, "portrait_follower0".into());
        app.insert_resource(names);
        app.world_mut()
            .run_system_cached_with(select_under_cursor, follower)
            .unwrap();
        assert_eq!(tree.lock().picker.as_ref().unwrap().chosen, [hero, follower, 100]);
        assert_eq!(app.world().resource::<Messages<PortraitRender>>().len(), before + 1);
    }

    /// A press over a movie's drawing (the Accept button, its frame) shall not reach the stage, whether or not a
    /// movie's button takes it and whether it came from the window or the remote control; off the interface it does
    /// (`HandleMessage_SelectPartyMemberUnderCursorMessage` 0x00768AE0's `MouseOverInterface` test at 0x00768B26).
    #[test]
    fn a_press_over_the_interface_does_not_reach_the_stage() {
        assert!(!stage_takes_press(true, true), "over the movie: the movie's alone");
        assert!(stage_takes_press(true, false), "off the movies: the stage's");
        assert!(!stage_takes_press(false, false), "no press");
    }

    #[test]
    fn the_stage_ray_keeps_selection_hits_ahead_of_the_body_in_its_buffer() {
        use crate::movement::ground::CURSOR_HITS;

        let selection = StageHit {
            owner: Some(1),
            groups: SELECTION,
        };
        let body = StageHit {
            owner: Some(2),
            groups: crate::creature::body_shapes::BODY_MASK,
        };
        let mut hits = vec![(1.0, selection); CURSOR_HITS];
        hits.push((1.0, body));
        assert!(!stage_buffer(&hits).contains(&body), "the buffer full before the body");

        // At the same distance, a body earlier in the report takes the last slot, and a nearer one after it is dropped.
        hits.swap(CURSOR_HITS - 1, CURSOR_HITS);
        assert!(stage_buffer(&hits).contains(&body));
        hits.push((0.5, body));
        assert_eq!(stage_buffer(&hits).len(), CURSOR_HITS);
        assert_ne!(stage_buffer(&hits)[0], body);
    }

    /// ShowPartyPickerMessage's handler 0x007183A0 files `SetGameMode(12)` (CALL 0x007183B1) and the controller's
    /// update takes it (CALL 0x00641F9A): the picker's enter (0x0076CF40, the cover up, the mode opening) runs after
    /// the take, not at the filing.
    #[test]
    fn the_pickers_enter_runs_after_the_controller_takes_the_request() {
        let mut app = App::new();
        app.init_resource::<SharedTree>().init_resource::<Time<Virtual>>();
        paragon_core::world::World::install(app.world_mut());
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
        script.move_into(app.world_mut());
        app.update();
        let mode = app
            .world()
            .resource::<paragon_core::game_modes::game_mode_controller::GameModeController>();
        assert_eq!(mode.mode(), GameMode::Explore, "filed, not switched");
        assert!(!opened(&app), "no enter before the take");
        app.world_mut()
            .resource_mut::<paragon_core::world::state::timer::WorldClock>()
            .advance(1.0);
        crate::modes::update_for_test(app.world_mut());
        app.update();
        let mode = app
            .world()
            .resource::<paragon_core::game_modes::game_mode_controller::GameModeController>();
        assert_eq!(mode.mode(), GameMode::PartyPicker);
        assert!(opened(&app), "the enter ran after the take");
    }

    /// The picker's opening step shall, once the cover is ready (`GameModePartyPicker::Update` 0x0076C720: the wait
    /// for scene 0x22 ends, +0xA0 cleared), close the cover and open the picker in that frame: the phase runs, the
    /// cover is down, scene 0x1B is shown, and the picker's view is populated from the `partypicker` worksheet (#601,
    /// #152).
    #[test]
    fn the_opening_step_closes_the_cover_and_opens_the_picker_once_the_cover_is_ready() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let mut app = App::new();
        app.init_resource::<SharedTree>()
            .init_resource::<Time<Real>>()
            .init_resource::<crate::conversation::dialogue::talks::Talks>()
            .insert_resource(Install(install));
        paragon_core::world::World::install(app.world_mut());
        app.add_systems(Update, open_step);
        let tree = app.world().resource::<SharedTree>().clone();
        {
            let mut t = tree.lock();
            paragon_core::gui::panels::party::gui_fade_to_black_loading_on_show(&mut t);
            t.picker_phase = paragon_core::gui::mode_effects::PartyPickerPhase::entered();
        }
        app.update();
        assert!(
            tree.lock().up(Screen::FadeToBlackLoading),
            "the cover waits while it is not ready"
        );
        assert!(tree.lock().picker.is_none());
        tree.lock().fade_complete = true;
        app.update();
        let t = tree.lock();
        assert!(!t.up(Screen::FadeToBlackLoading), "the cover is closed");
        assert!(t.up(Screen::PartyPicker), "the party picker screen is shown");
        assert!(!t.fade_complete, "the cover flag is cleared");
        assert!(t.picker_phase.runs(), "the picker runs");
        let view = t.picker.as_ref().expect("the picker's view is made");
        assert!(
            !view.order.is_empty(),
            "partypicker worksheet rows populate the picker order"
        );
    }

    /// The picker's enter from the GUI mode shall follow that mode's leave, which pops every full-screen screen
    /// (`GameModeGUI::Leave` 0x007188C0, then `GameModePartyPicker::Enter` 0x0076CF40, inside one switch); from explore
    /// no screen is popped.
    #[test]
    fn the_pickers_enter_from_the_gui_mode_pops_the_screens() {
        for (from, popped) in [(GameMode::Gui, true), (GameMode::Explore, false)] {
            let mut world = paragon_core::world::World::default();
            world.game_mode_controller_mut().set_mode_for_test(from);
            let mut app = App::new();
            app.init_resource::<SharedTree>();
            world.move_into(app.world_mut());
            app.add_plugins(crate::modes::ModesPlugin);
            crate::ui::gui::add_mode_hooks(&mut app);
            app.update();
            let tree = app.world().resource::<SharedTree>().clone();
            tree.lock().full_screens.show_only(Screen::Inventory);
            crate::modes::enter_for_test(app.world_mut(), GameMode::PartyPicker);
            let t = tree.lock();
            assert_eq!(!t.up(Screen::Inventory), popped, "from {from:?}");
            assert!(t.picker_phase.opening, "from {from:?}: the enter ran");
        }
    }

    #[test]
    fn proof_stage_discards_late_body_before_sorting() {
        // PickEntryUnderCursor 0x007675B0 calls World::Raycast 0x006497A0 with capacity 32,
        // then sorts only the returned records. The 33rd report cannot displace the first 32.
        let mut hits: Vec<_> = (1..=32)
            .map(|id| {
                let selection = StageHit {
                    owner: Some(id),
                    groups: SELECTION,
                };
                (id as f32, selection)
            })
            .collect();
        let body = StageHit {
            owner: Some(33),
            groups: crate::creature::body_shapes::BODY_MASK,
        };
        hits.push((0.5, body));
        assert_eq!(stage_buffer(&hits).first(), Some(&hits[0].1));
    }
}
