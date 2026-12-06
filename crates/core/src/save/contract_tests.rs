//! The saves' requirements (saving and loading a game as the exe has it, GOG 1.05), each the description of the one test
//! that checks it, a file a mechanism under `contract_tests/`. A test sends the save proxy a save, a load or a resume
//! message (`ask_for_save`, `load_game_message`, `resume_game`), runs the controller's update that hands a save or a load
//! to the loading mode (`World::tick`), steps the save's worker, or makes a saved game's load's steps the host makes
//! (the save's events held, the party placed), and reads what a script, the player or the host is given: the save begun
//! and its slot, the clicks heard, the events the scripts hear and their order, the marks the holders read, the mode the
//! game is handed back in, the ids, the clocks.
//!
//! Each requirement is one sentence, `[scope] [condition] the <component> shall <timing> <response>.`, with the exe
//! functions it stands for in brackets at its end. The timing is one of: `immediately` (inside the call, before it
//! returns), `at the next update`, `within N updates`, `until`, `before`, `after`, `never`, `in this order`. Several cases
//! of one requirement are one test with a named case table, its rows' fields named.
//!
//! # Components
//!
//! A sentence's subject is one of these, each the exe's class that holds the rule:
//! - the save proxy (`SaveLoadProxy`): whether a save, a load or a resume begins, its slot, its click, PRESAVE;
//! - the loading mode (`GameModeLoading`): the save's worker (`Worker`), a saved game's load (`UpdateGameLoad`), the
//!   marks of its state (`GameModeLoadingState`);
//! - the save screen (`GUISaveLoad`): the slots a kind's save is put in and the folders' names;
//! - the player (`CCPlayer`) and the world database (`WorldDatabase`, with `EC::WorldTimer`): what a load gives back.
//!
//! This file is the area's one set of fixtures: every test builds its world through [`world`] or [`world_in`] and runs
//! the controller's update through [`update`].
//!
//! # Lodged here
//!
//! Requirements whose rule is another area's module, to move whole at that area's rollout: the creatures a load
//! lists in an area effect in silence (combat's area effects, in `loading.rs`). The saved selection's restore after
//! the placement (`CCParty::RestoreSelection`) is the party's tree's (party/contract_tests/selection.rs).
//!
//! # Open list
//!
//! Behaviours that cannot yet be put as an exact requirement, or where Paragon departs from the exe, with the evidence;
//! none of them is a test until it is settled. Each is from the saves page's part 7.
//!
//! 1. The order of the queue after a load: the app's `world_from_save` restores the saved events before the area build
//!    queues MODULE_LOAD and the hero's ENTER, so the saved events stand in front of them, where the exe has them behind
//!    (steps 8 and 0xB before step 0x12, `AIMaster::Load` 0x0064AAD0). The requirement in `loading.rs` states the exe's
//!    order through core's steps, which keep it; the app's call order is not core's.
//! 2. A queued event's caller is dropped by core's queue (`World::load`), where the exe saves and reads it back (0x40F9,
//!    `CAIEvent` 0x0079BF60).
//! 3. A save's current command's sub-actions are not restored (the app's `savegame.rs`, `capture.rs`), where the exe
//!    appends them as saved.
//! 4. An item's cost after a load is the saved one (`game/items/saved.rs`) where the exe recomputes it without the
//!    runes (0x00758340); a loaded effect is marked fitted where the exe's started byte is clear. Both to be checked in
//!    the running game.
//! 5. The selection is restored by the app's `world_from_save` before the area exists, where the exe applies it after
//!    the placement (step 0x15, 0x00638560); core's `place_party_after_load` has the exe's order.
//! 6. The add-ins list is not written at a save (ledger: `AddInList::WriteToSave` replaced). The story so far is
//!    (`save::story_so_far`, written by the host over the typed writer's bytes); its export beside the save is not
//!    (`ExportStorySoFar` not-needed).
//! 7. A creature's combat state across a save: no requirement states what a load makes of it. The creature's writer
//!    (`CCCreature::WriteToSave` 0x006B2470, DAOLib dev/SAVE_WRITER.md section B) writes no field of its combat data
//!    (`CCCombatData` at +0xC60), so a loaded creature would hold the made creature's state 0 (`InitMembers` 0x006B4070,
//!    combat's `a_creature_is_made_out_of_combat_unarmed_and_with_no_times`); Paragon's capture writes none either
//!    (paragon/src/save/capture/object_records.rs). Combat's open item 5 hands the save's side here. A reading to make:
//!    the creature's loader (`LoadFromStruct` 0x006BE980) and what of it sets the state again, then a fight saved and
//!    loaded in the running game. Tests: none; the game's flows leave it unasked (flows/contract_tests.rs, its open
//!    item 6).

use crate::gui::GameMode;
use crate::math::Vec3;
use crate::scripting::events::{EventData, Queued};
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::ai_master::{ReadEvent, ReadScriptEvent};
use crate::world::state::object::ObjectType;

pub(super) use crate::save::ask::SaveKind;

/// script.ldf's event numbers a load raises.
pub(super) const ENTER: i32 = 8;
pub(super) const MODULE_START: i32 = 19;
pub(super) const MODULE_LOAD: i32 = 20;
/// A saved queue record's id for a script event (`CAIEvent::ReadFromSave` 0x0079C0C0).
const SCRIPT_EVENT_RECORD: i32 = 10;

/// A new game's world: the module and the hero in an area, Explore current.
pub(super) fn world() -> World {
    World::default()
}

/// The controller's update of a frame whose host clock reads `now` seconds (`GameModeController::Update` 0x00641F90).
pub(super) fn update(w: &mut World, now: f64) {
    w.tick(now);
}

/// The game a message arrives in.
#[derive(Clone, Copy, Debug)]
pub(super) enum Setting {
    Explore,
    /// A mode that turns saving off: combat, a conversation, a cutscene, the death screen, a movie.
    Mode(GameMode),
    /// A training session running in explore.
    Training,
    /// A save under way (the loading mode's kind 3): the controller's gate is shut.
    SaveUnderWay,
    /// A saved game's load under way (the loading mode's kind 2).
    LoadUnderWay,
    /// An area transition asked and not yet taken.
    TransitionAsked,
}

/// A world in `setting`, entered as the game enters it.
pub(super) fn world_in(setting: Setting) -> World {
    let mut w = world();
    match setting {
        Setting::Explore => {}
        Setting::Mode(mode) => {
            match mode {
                GameMode::Dialog => crate::world::state::tests_support::ask_conversation(&mut w),
                GameMode::Cutscene => w.load_cutscene("cut".to_owned(), Vec::new()),
                GameMode::Movie => w.play_movie(""),
                other => w.set_game_mode(other, true),
            }
            w.update_game_mode(&mut crate::game_modes::game_mode_controller::NoHost);
            assert_eq!(w.game_mode_controller().mode(), mode, "fixture: {mode:?}");
        }
        Setting::Training => w.interface_mut().training_mode = 3,
        Setting::SaveUnderWay => w.begin_loading(crate::gui::mode_effects::LoadKind::Save as i32),
        Setting::LoadUnderWay => w.begin_loading(crate::gui::mode_effects::LoadKind::GameLoad as i32),
        Setting::TransitionAsked => w.ask_area_transition("a", "b", OBJECT_INVALID),
    }
    w
}

/// A save message of `kind` for `slot`, the proxy's next slot `proxy_slot`, with no description: the save begun, none
/// where refused.
pub(super) fn ask(w: &mut World, kind: SaveKind, slot: i32, proxy_slot: i32) -> Option<crate::save::ask::SaveAsked> {
    crate::save::ask::ask_for_save(w, kind.number(), slot, proxy_slot, String::new())
}

/// A world read from a save: an area with the hero in it, the save's script events (to, kind) due now and the
/// selection `selected` makes held, the loading mode taking the load.
pub(crate) fn loaded(saved: &[(u32, i32)], selected: impl FnOnce(&mut World, u32) -> u32) -> (World, u32) {
    let mut w = world();
    let module = w.module();
    let area = w.add(ObjectType::Area, "area", "area", module, Vec3::ZERO);
    crate::world::area::enter_area(&mut w, area);
    let (day, time) = w.world_timer();
    let events = saved
        .iter()
        .map(|&(target, kind)| ReadEvent {
            day,
            time,
            caller: target,
            target,
            id: SCRIPT_EVENT_RECORD,
            data: Some(ReadScriptEvent {
                event: EventData::new(kind),
                script: None,
            }),
        })
        .collect();
    let selected = selected(&mut w, area);
    w.hold_for_game_load(events, selected);
    w.truncate_queue(0);
    w.ask_game_load();
    w.update_game_mode(&mut crate::game_modes::game_mode_controller::NoHost);
    (w, area)
}

/// The area's ENTER as the placement queues it (`CCArea::AddObject` 0x0068BF90).
pub(super) fn arrive(area: u32) -> impl FnOnce(&mut World) {
    move |w: &mut World| {
        let mut e = EventData::new(ENTER);
        e.target = area;
        e.creator = crate::game::party::selection::controlled(w.party_state());
        let at = w.world_ms();
        w.queue_delayed(Queued {
            at,
            event: e,
            script: None,
        });
    }
}

/// A creature standing in `area` at `x`, alive and active.
pub(crate) fn standing(w: &mut World, area: u32, x: f32) -> u32 {
    let c = w.add(ObjectType::Creature, "c", "c", OBJECT_INVALID, Vec3::new(x, 0.0, 0.0));
    w.put_in_area(c, area);
    w.set_dead_for_test(c, false);
    c
}

/// A sphere area of effect of radius 2 at the origin of `area`.
pub(super) fn sphere(w: &mut World, area: u32) -> u32 {
    let aoe = w.add(ObjectType::AreaOfEffect, "e", "e", area, Vec3::ZERO);
    w.insert_part(
        aoe,
        crate::game::combat::aoe::AoeData {
            shape: b'S',
            radius: 2.0,
            ..Default::default()
        },
    );
    aoe
}

/// The kinds of the events waiting for `region`.
pub(super) fn region_events(w: &World, region: u32) -> Vec<i32> {
    w.pending_events()
        .into_iter()
        .filter(|(to, _)| *to == region)
        .map(|(_, q)| q.event.kind)
        .collect()
}

mod asking;
mod loading;
mod writing;
