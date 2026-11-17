//! A save as the engine makes it (#222): in the loading mode, under the Saving scene.
//!
//! Every save, a manual one from the save screen, the quicksave and an autosave, is a `SaveGameMessage` to the save proxy
//! (`SaveLoadProxy::HandleMessage_SaveGameMessage`, 0x006D1C60: kind 0 manual, 1 auto, 2 quick), which hands the slot,
//! kind and name to the application (0x005D7FC0). That asks `SetGameMode(9, force, GameModeLoadingData(3, ...))`: the
//! loading mode with a request of kind 3, saving. As a stack mode's request it waits while a script's cutscene plays
//! (`World::mode_request_waits`). Read in the GOG exe:
//!
//! - **The scene.** The loading mode's request kind 3 (`GameModeLoading` slot 15, 0x006C63F0) sets the worker to state 1
//!   and the mode's scene to 0x24, Saving (0x006C5FE0), which the mode's enter shows (slot 7, 0x006C5950: the GUI's
//!   slot 0x34) and its leave hides (slot 8, 0x006C5A00: slot 0x38). Saving's hide plays the movie's Outro (its scene
//!   flags have bit 4: `GUIScene` slot 6, 0x00A55910, `PlayOutro` 0x005119F0), and the movie closes itself at its end
//!   (`HideGuiScene("Saving")` at frame 31, `_root.WaitingToBeStopped`, 0x0051AE72). The HUD stays up under it.
//! - **The movie** (`savescreen.gfx`, 60 frames a second): a full-screen black at half alpha and the "Saving" text fade
//!   in over frames 2 to 10 (`intro`); frame 12 sends `SaveLoad.SaveKeyFrame <_root.nSlot>` and stops; `outro` is frames
//!   13 to 31. Nothing in the exe sets `_root.nSlot` (no such string), and the handler takes no argument.
//! - **The wait** (`GameModeLoading::Worker` 0x006C6520, state 1): the game is paused (`CClientExoApp::SetPaused(1)`,
//!   0x005D6740) and the frame's seconds are added to the proxy's +0x16C (0x006CB330), which the key frame zeroes
//!   (`HandleMessage_SaveKeyFrameMessage` 0x006CB370) and the constructor starts at 0 (0x006D23BD). Past 0.5 s it goes
//!   to 0 again and the worker goes on. So the save waits 0.5 s from the movie's key frame, or from the mode's start when
//!   no key frame comes; it does not wait for the key frame itself.
//! - **The write.** States 2 to 9: the module (0x005FEC00) and the area list (0x006FB3A0, one area a frame,
//!   0x006FA5C0), the party (0x006343A0), the hero's place, then `SaveGame::Write` (0x00646280) in state 9; state 10
//!   the picture (`SaveLoadProxy::ScreenshotPath` 0x006CB7A0, the graphics' slot 0x8C); state 11 unpauses
//!   (`SetPaused(0)`, whatever the pause was before, 0x006C6C79) and the mode is finished (slot 0x38), so the controller
//!   takes the standing base mode. Here the states are one step in one frame.
//!
//! `BeginSave` (0x005D7FC0) first makes the save's record and tells the module (`RaiseModulePresave` 0x005D6C40, event 62: core's
//! `screens::raise_module_presave`, at the ask).
//!
//! The picture is the world without the interface (`crate::ui::picture`: the engine's deferred screenshot with the hide-the-interface
//! flag, `RequestScreenshot` 0x00527F90 at 0x006C6BC0, taken by `EndFrame` 0x00528BB0 before the movies are drawn), asked for here as
//! the save begins: the world is paused from then, so the frame is the one the engine's state 10 takes. The quicksave key is
//! bound in the groups `RegisterInputMessages` (0x006DC900) gives it: allowed in GameModeExplore alone and barred in
//! TrainingTutorialMode (tables.rs's `GROUP_RULES`, applied by `input/modes.rs`), and the proxy refuses it in combat
//! (`screens::save_allowed`).

use crate::scripting::ScriptWorld;
use bevy::prelude::*;
use paragon_core::gui::mode_effects::counted;
use paragon_core::gui::{
    GameMode,
    mode_effects::{LoadKind, LoadRequest, accepts_load_request},
};
use std::sync::{Arc, Mutex};

/// The loading request's kind for a save (`GameModeLoadingData`'s first word, 0x005D7FC0).
const SAVING: i32 = LoadKind::Save as i32;

/// A save asked for: the proxy's kind (0 manual, 1 auto, 2 quick), the file it goes to among Paragon's saves and the
/// name the player gave it (none but a manual save's).
#[derive(Clone, Debug, PartialEq)]
pub struct SaveAsk {
    pub kind: i32,
    pub file: String,
    pub name: String,
}

/// The save under way and its scene.
#[derive(Resource, Default)]
pub struct Saving {
    /// A save asked for and not yet begun (the mode request on the controller's stack).
    pub asked: Option<SaveAsk>,
    run: Option<Run>,
    /// The movie sent `SaveLoad.SaveKeyFrame`.
    pub key_frame: bool,
    /// The Saving scene is up (from the mode's enter until the movie closes it).
    pub scene_up: bool,
    /// The mode has been left: the scene plays its Outro.
    pub outro: bool,
    /// The scene's movie is played (gui.rs); without it the scene goes with the mode.
    pub movie: bool,
}

impl Saving {
    /// Whether a save is asked for or under way (the proxy's gate 0x006CB740 refuses another then: the loading mode's
    /// state 3, or a switch to it waiting).
    pub fn busy(&self) -> bool {
        self.asked.is_some() || self.run.is_some()
    }
}

struct Run {
    what: SaveAsk,
    /// The proxy's +0x16C.
    count: f32,
    /// The world's picture, taken as the save begins.
    picture: Arc<Mutex<Option<Vec<u8>>>>,
    /// The first frame, the picture's: the scene is shown from the next.
    first: bool,
}

pub struct SavingPlugin;

impl Plugin for SavingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Saving>()
            .add_systems(Last, (run, crate::save::profile::write_at_exit));
    }
}

/// A `SaveGameMessage` of `kind` and `slot` sent to the proxy: `SaveLoadProxy::HandleMessage_SaveGameMessage` (0x006D1C60,
/// core's `screens::handle_message_save_game_message`) gates it and gives the slot from `slot` or the proxy's `proxy_slot`
/// for the kind (no manual or quick save in combat, a conversation, a cutscene, the death screen, a movie, loading or a
/// training session; no save but the post-campaign one while a save is asked for or under way, the controller's gate
/// 0x006CB740 here), and says nothing when it refuses (the player's cue is the greyed Save, `SaveLoad.SavingEnabled`).
/// `file` names the save's file for the slot given, `name` is the proxy's description (+0x10C), which a manual save alone
/// is begun with (`screens::save_game_description`). Once begun, the handler's
/// tail (`Tree::save_game_begun`): the description emptied and the proxy's mode 0. Whether it was asked for.
pub fn ask(
    world: &mut World,
    kind: i32,
    slot: i32,
    proxy_slot: i32,
    file: impl FnOnce(i32) -> String,
    name: String,
) -> bool {
    if kind != paragon_core::game_modes::screens::SAVE_KIND_POST_CAMPAIGN && world.resource::<Saving>().busy() {
        info!("save: refused (kind {kind}), a save is under way");
        return false;
    }
    let begun = {
        let mut script = world.resource_mut::<ScriptWorld>();
        paragon_core::game_modes::screens::handle_message_save_game_message(&mut script.0, kind, slot, proxy_slot)
    };
    let Some(slot) = begun else {
        info!("save: refused (kind {kind}, slot {slot}): the game does not allow it now");
        return false;
    };
    let what = SaveAsk {
        kind,
        file: file(slot),
        name: paragon_core::game_modes::screens::save_game_description(kind, name), // 0x006D1DEC
    };
    if !ask_ignoring_gate(world, what) {
        return false;
    }
    #[cfg(feature = "gui")]
    if let Some(tree) = world.get_resource::<crate::ui::gui::SharedTree>() {
        tree.0.lock().unwrap().save_game_begun(); // 0x006D1E1D, SetMode(0) at 0x006D1E23
    }
    true
}

/// [`ask`] without the handler's gate, for the remote control's tests (`paragon/save` with `ignore_save_gate`): a save in a
/// state the game never offers.
///
/// What the handler goes on to is `CClientExoApp::BeginSave` (0x005D7FC0): the module told (`RaiseModulePresave`, the CALL at
/// 0x005D8004), then the loading mode asked for with a save's request, forced (`SetGameMode(9, 1,
/// GameModeLoadingData_save(3, slot, kind, name, description))`, 0x005D803A to 0x005D8056), and true whatever the kind
/// (0x005D805B). The request is [`Saving::asked`], which [`run`] takes as the controller would. Two things of it are not here:
/// - The record made where the app has none (`NewSaveGame` 0x005D4770, at 0x005D7FE4): its one caller goes on only with a
///   record (0x006D1DCB), so the game never reaches it.
/// - The clock put in the record's first eight bytes (`Clock::Microseconds`, 0x005D7FF2 to 0x005D7FFF): nothing read
///   takes it back out. `SaveGame::SaveGame` (0x00642BA0) zeroes it, `SaveGame::Write` (0x00646280) and `WriteMetadata`
///   (0x00648110) read the record from +0x10 on, and every other user of the app's +0x14C hands the record to a `SaveGame`
///   method or reads its +0x18. A save's time in play is the world's own clock.
pub fn ask_ignoring_gate(world: &mut World, what: SaveAsk) -> bool {
    let mut saving = world.resource_mut::<Saving>();
    if saving.busy() {
        warn!("save: {} refused, a save is under way", what.file);
        return false;
    }
    info!("save: {} asked (kind {})", what.file, what.kind);
    saving.asked = Some(what);
    raise_module_presave(world);
    true
}

/// `BeginSave` (0x005D7FC0) tells the module before it asks for the loading mode: `RaiseModulePresave` (0x005D6C40, core's
/// `screens::raise_module_presave`), delivered at once from the controlled creature, whatever the kind of save.
fn raise_module_presave(world: &mut World) {
    world.resource_scope(|world, mut script: Mut<ScriptWorld>| {
        world.resource_scope(|world, mut cache: Mut<crate::scripting::ScriptCache>| {
            let Some(install) = world.get_resource::<crate::world::level::Install>() else {
                return;
            };
            crate::scripting::with_functions(&mut script, &install.0, &mut cache, None, |f| {
                paragon_core::game_modes::screens::raise_module_presave(f)
            });
        });
    });
}

/// The loading mode's save, a frame at a time. The controller's take (`TakeRequest` 0x00640C60) asks the mode's `AcceptData` through
/// slot 0x14 (CALL 0x00640DC4).
pub fn run(world: &mut World) {
    let dt = world.resource::<Time<Real>>().delta_secs();
    if world.resource::<Saving>().run.is_none() {
        let Some(what) = world.resource::<Saving>().asked.clone() else {
            return;
        };
        if world.resource::<ScriptWorld>().0.mode_request_waits(GameMode::Loading) {
            return;
        }
        // `GameModeLoading::AcceptData` (0x006C6D90) refuses the save while other requests wait on the controller's stack (unless
        // the post-campaign save, 0x006C6DEC) or the base request's mode does not allow saving (0x006C6DEE, 0x006C6DFE): the
        // request is dropped.
        let accepted = accepts_load_request(
            LoadRequest::for_kind(LoadKind::Save as i32, what.kind),
            &world.resource::<ScriptWorld>().0.game_mode_controller,
        );
        if !accepted {
            warn!("save: {} refused by the loading mode", what.file);
            world.resource_mut::<Saving>().asked = None;
            return;
        }
        // The mode entered (state 1): paused, the scene shown from the next frame, the picture of this one.
        {
            let w = &mut world.resource_mut::<ScriptWorld>().0;
            w.ask_loading(SAVING);
            w.switch_mode_now();
        }
        world.resource_mut::<Time<Virtual>>().pause();
        // State 10 (0x006C6B0B): a post-campaign save has no picture, so none is asked for and the slot keeps none.
        let picture = Arc::new(Mutex::new(None));
        #[cfg(feature = "gui")]
        if paragon_core::gui::mode_effects::game_mode_loading_worker_takes_picture(what.kind) {
            crate::ui::saves::shot_into(world, picture.clone());
        }
        let mut saving = world.resource_mut::<Saving>();
        saving.asked = None;
        saving.key_frame = false;
        saving.outro = false;
        saving.run = Some(Run {
            what,
            count: 0.0,
            picture,
            first: true,
        });
        return;
    }
    let mut saving = world.resource_mut::<Saving>();
    let key_frame = std::mem::take(&mut saving.key_frame);
    let Some(run) = saving.run.as_mut() else { return };
    if std::mem::take(&mut run.first) {
        saving.scene_up = true;
        return;
    }
    if !counted(&mut run.count, key_frame, dt) {
        return;
    }
    let Some(run) = saving.run.take() else { return };
    write(world, &run);
    // State 11: unpaused, the mode finished, the controller's base slot taken; the scene's hide plays its Outro.
    world.resource_mut::<Time<Virtual>>().unpause();
    {
        let w = &mut world.resource_mut::<ScriptWorld>().0;
        let base = w.game_mode_controller.base_request_mode();
        w.set_game_mode(base, true);
        w.mark_loading_finished();
        w.switch_mode_now();
    }
    let mut saving = world.resource_mut::<Saving>();
    saving.outro = true;
    if !saving.movie {
        saving.scene_up = false;
        saving.outro = false;
    }
}

/// Whether saves go in Paragon's JSON format, which they do unless `PARAGON_SAVE_FORMAT=das`. The `.das` writer
/// ([`savewrite::save_own`](crate::save::savewrite::save_own): the original's format with its `.das.met`, in Paragon's own
/// saves folder) is off until a `.das` save, reloaded in Paragon, loses nothing against the JSON writer.
pub(crate) fn json_format() -> bool {
    !std::env::var("PARAGON_SAVE_FORMAT").is_ok_and(|f| f.eq_ignore_ascii_case("das"))
}

/// States 2 to 10: the game written (`SaveGame::Write`), its sidecar and its picture.
fn write(world: &mut World, run: &Run) {
    if json_format() {
        write_json(world, run);
    } else {
        write_das(world, run);
    }
    // The last step of the engine's save (state 0xB, 0x006C6520) writes the profile (0x0048A030).
    crate::save::profile::write(&world.resource::<ScriptWorld>().0);
}

/// A save of the original's format in Paragon's own folder, with the picture the screens show beside it (`screen.dds` in
/// the slot's folder, where the engine's is: `SaveLoadProxy::ScreenshotPath` 0x006CB7A0).
fn write_das(world: &mut World, run: &Run) {
    let what = &run.what;
    match crate::save::savewrite::save_own(world, &what.file, what.name.trim(), what.kind) {
        Ok(made) => {
            #[cfg(feature = "gui")]
            {
                let picture = run.picture.lock().unwrap().take();
                let path = paragon_core::gui::panels::saves::screenshot_path(&made.folder, false, |_| true);
                crate::ui::saves::write_picture_to(&path, picture);
            }
            #[cfg(not(feature = "gui"))]
            let _ = &run.picture;
            info!(
                "save: {} ({:?}, kind {}) to {}",
                what.file,
                what.name,
                what.kind,
                made.das.display()
            );
        }
        Err(e) => error!("save: {}: {e}", what.file),
    }
}

/// A save of Paragon's older JSON format.
fn write_json(world: &mut World, run: &Run) {
    let what = &run.what;
    // An autosave is not gated by the proxy's +0x5C (GM_DEAD's); the kind is the module's to write (0x005FED7A).
    let written = crate::save::capture::save_slots::save_game_any(world, &what.file, what.kind);
    match written {
        Ok(path) => {
            #[cfg(feature = "gui")]
            {
                crate::ui::saves::write_meta(world, &what.file, what.name.trim().to_owned());
                let picture = run.picture.lock().unwrap().take();
                crate::ui::saves::write_picture(&what.file, picture);
            }
            #[cfg(not(feature = "gui"))]
            let _ = &run.picture;
            info!(
                "save: {} ({:?}, kind {}) to {}",
                what.file,
                what.name,
                what.kind,
                path.display()
            );
        }
        Err(e) => error!("save: {}: {e}", what.file),
    }
}

/// The quicksave key (keymap.gda's QuickSave, F5): `SaveGameMessage` slot -1, kind 2, no name (DAOLib dev/SAVES.md "A
/// quicksave"), gated by [`ask`] and the quicksave's one slot (+0x8C is 1: `QuickSave_1`). Whether it was asked for.
#[cfg_attr(not(any(feature = "gui", feature = "remote")), allow(dead_code))]
pub fn quicksave(world: &mut World) -> bool {
    let what = quicksave_ask(world);
    // The proxy's +0x8C as its listing leaves it: the quicksave's one slot.
    let one = paragon_core::game_modes::screens::SINGLE_SAVE_SLOT;
    ask(world, what.kind, -1, one, |_| what.file, what.name)
}

/// [`quicksave`] without the gate ([`ask_ignoring_gate`]).
#[cfg_attr(not(feature = "remote"), allow(dead_code))]
pub fn quicksave_ignoring_gate(world: &mut World) -> bool {
    let what = quicksave_ask(world);
    ask_ignoring_gate(world, what)
}

fn quicksave_ask(world: &World) -> SaveAsk {
    let w = &world.resource::<ScriptWorld>().0;
    let character = w
        .get(w.hero())
        .map(|h| h.strings.get("name").cloned().unwrap_or_else(|| h.tag.clone()))
        .unwrap_or_default();
    SaveAsk {
        kind: 2,
        file: paragon_core::gui::panels::saves::quicksave_name(&character),
        name: String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An app in explore with a save's resources and no install (the module's presave runs no script without one).
    fn app_world() -> World {
        let mut world = World::new();
        let mut script = paragon_core::world::World::default();
        script.game_mode_controller.set_mode_for_test(GameMode::Explore);
        world.insert_resource(ScriptWorld(script));
        world.insert_resource(crate::scripting::ScriptCache::default());
        world.insert_resource(Saving::default());
        world.insert_resource(Time::<Real>::default());
        world.insert_resource(Time::<Virtual>::default());
        world
    }

    fn what(kind: i32) -> SaveAsk {
        SaveAsk {
            kind,
            file: "slot".into(),
            name: "a name".into(),
        }
    }

    /// 0x006D1CF6 and 0x006D1E0C: a manual save of slot -1 is begun at the open slot, with the description it was given.
    #[test]
    fn handle_message_save_game_message_0x006d1c60_manual_save_begun_at_the_open_slot_with_its_name() {
        let mut world = app_world();
        let file = paragon_core::gui::panels::saves::stem;
        assert!(ask(&mut world, 0, -1, 3, file, "a name".into()));
        let want = SaveAsk {
            kind: 0,
            file: "slot_3".into(),
            name: "a name".into(),
        };
        assert_eq!(world.resource::<Saving>().asked, Some(want));
    }

    /// 0x006D1DEC: an autosave is begun at the proxy's autosave slot with an empty description, whatever the proxy held.
    #[test]
    fn handle_message_save_game_message_0x006d1c60_autosave_begun_with_an_empty_description() {
        let mut world = app_world();
        let file = |slot: i32| format!("auto_{slot}");
        assert!(ask(&mut world, 1, -1, 2, file, "a name".into()));
        let want = SaveAsk {
            kind: 1,
            file: "auto_2".into(),
            name: String::new(),
        };
        assert_eq!(world.resource::<Saving>().asked, Some(want));
    }

    /// 0x006D1D02: a refused save is not begun, and nothing is asked of the loading mode.
    #[test]
    fn handle_message_save_game_message_0x006d1c60_refused_save_is_not_begun() {
        let mut world = app_world();
        let file = paragon_core::gui::panels::saves::stem;
        assert!(!ask(&mut world, 0, -1, -1, file, "a name".into()));
        assert!(world.resource::<Saving>().asked.is_none());
    }

    /// 0x005D8004 before 0x005D8056: the presave runs while the save has not begun. BeginSave only files the request
    /// (SetGameMode 0x005D5E90 -> 0x006414A0): no loading mode and no pause inside the call.
    #[test]
    fn a_save_asked_has_not_begun_when_the_call_returns() {
        let mut world = app_world();
        assert!(ask_ignoring_gate(&mut world, what(0)));
        let w = &world.resource::<ScriptWorld>().0;
        assert_eq!(w.game_mode_controller.mode(), GameMode::Explore);
        assert!(!world.resource::<Time<Virtual>>().is_paused());
        assert_eq!(world.resource::<Saving>().asked, Some(what(0)));
    }

    /// 0x005D803A..0x005D8056: the request is the loading mode (9) with a save (kind 3), carrying the slot, the kind and
    /// the name, forced; the controller's take enters it.
    #[test]
    fn the_take_enters_the_loading_mode_with_a_save_request() {
        let mut world = app_world();
        assert!(ask_ignoring_gate(&mut world, what(1)));
        run(&mut world);
        let w = &world.resource::<ScriptWorld>().0;
        assert_eq!(w.game_mode_controller.mode(), GameMode::Loading);
        assert_eq!(w.interface.loading_kind, SAVING);
        let saving = world.resource::<Saving>();
        assert!(saving.asked.is_none());
        assert_eq!(
            saving.run.as_ref().map(|r| &r.what),
            Some(&what(1)),
            "the slot, the kind and the name as asked"
        );
        assert!(world.resource::<Time<Virtual>>().is_paused());
    }

    /// No branch on the kind (0x005D7FC0..0x005D805B) and the answer is always true (MOV AL, 1 at 0x005D805B): a manual, an
    /// auto, a quick and a post-campaign save are asked alike.
    #[test]
    fn every_kind_of_save_is_asked_alike() {
        for kind in [0, 1, 2, 3] {
            let mut world = app_world();
            assert!(ask_ignoring_gate(&mut world, what(kind)), "kind {kind}");
            assert_eq!(world.resource::<Saving>().asked, Some(what(kind)));
            run(&mut world);
            assert_eq!(
                world.resource::<ScriptWorld>().0.interface.loading_kind,
                SAVING,
                "kind {kind}"
            );
        }
    }
}
