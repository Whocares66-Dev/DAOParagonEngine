//! The rules behind the interface screens the host shows (#146, #147, the death screen): what the engine does with
//! their messages, over the script world, so the host keeps only the screens. Each rule says where it was read; the
//! readings are lib-agent-2's of the GOG exe (DAOLib dev/GUI.md, COMBAT.md "GM_DEAD", PARTY.md) and this session's own
//! disassembly with DAOLib's `tools/daoexe.py` (addresses below); each rule's comment says where the code was read.
//!
//! # The party picker (GameModePartyPicker, game mode 12)
//!
//! The mode keeps one entry per member of the party pool (0x34 bytes: the creature, its follower state at +8, a byte at
//! +0x10 that is "is the hero", its slot at +0x24) and four slots (+0x124, -1 for free), the count of those chosen at
//! +0xA2. lib-agent-2's second reading (DAOLib PARTY.md:403 "The party picker", C) corrects the first:
//! - The entries are the pool, sorted by the `partypicker` 2DA's ID column by tag (a creature with no row goes last). The
//!   hero is an entry, always selected, never toggled. The lock is follower state 7. Entries in state 1 or 7, and the hero,
//!   are slotted automatically.
//! - A click (SelectPartyMemberUnderCursorMessage 0x00768AE0, UnselectPartyMemberMessage 0x00767100) works only while
//!   `Party.PartyPickerGUIStatus` is 2: state 1 deselects (to 2), state 2 selects (to 1) if fewer than 4 are chosen; states
//!   3, 5 and 7 never toggle. Remove All (0x00767230) is the unselect of slots 0 to 3 in turn.
//! - Accept (SubmitPartyChangesMessage 0x00767060, then 0x00766C10): each entry in state 2 has SetFollowerState(2) and
//!   EVENT_TYPE_PARTYMEMBER_DROPPED (67) queued at once, the follower object 0; each entry picked (state 1, the hero too)
//!   has ADDED (66) queued in slot order 0 to 3; then PARTYPICKER_CLOSED (71), no object. Activation is the scripts':
//!   module_core handles 66 with WR_SetObjectActive(TRUE) and the IN_PARTY flag, 67 with IN_CAMP and
//!   WR_SetObjectActive(FALSE). All queued, the module creator and target.
//! - Exit / Escape (0x00765960) raises no event, not even 71.
//! - The entry's +8 is the picker's private copy of the state, and the click (0x0076605D) writes only that; no click handler
//!   calls SetFollowerState. A picked member becomes ACTIVE through the scripts: module_core.nss:484 handles 66 with
//!   WR_SetObjectActive(TRUE) and WR_SetPlotFlag(GEN00PT_PARTY, GEN_<X>_IN_PARTY), whose plot script (gen00pt_party.nss
//!   SetFollowerInParty) clears IN_CAMP, activates it, WR_SetFollowerState(ACTIVE) and sends it to the leader. A dropped member
//!   is set AVAILABLE by the accept, then 67's IN_CAMP case runs Party_SetFollowerInCamp. The 67s are queued before the 66s.
//! - CCParty's ApplyPartyPickerChangesMessage (0x00636F50) is a second path that diffs states and queues 66, 67 and 71;
//!   who sends it is unread. Not used here.
//! - Event 104 (PARTYPICKER_INIT) is queued by the engine when the screen shows (0x0076C827), before the entries are
//!   built, and the list is never rebuilt (possibly a vanilla bug); the host runs it before it builds the entries (gui_party.rs).
//!
//! # The popup's answer (GUIPopupLayer, ScriptDialogResultMessage)
//!
//! ShowPopup (0x00663810) builds a callback per button, `GUIPopupLayer.ScriptDialogResult <row> <button> <owner>`, and the
//! popup layer's handler (0x007098C0, checked) makes EVENT_TYPE_POPUP_RESULT (76): object 0 the owner, int 0 the row, int 1
//! the button, string 0 `GUIPopupLayer.InputText`, creator the main controlled creature (`GetControlledCreatureId` 0x005D5CA0: CCPlayer+0x5C, which is not always the hero),
//! target the module, and delivers it **at once** (0x0064AD80, SignalEvent's bProcessImmediate path: the target's script
//! runs before the handler returns), then tells the GUI system the box is done. [`popup_result`] makes the event; the host
//! runs it on the module.
//!
//! # The death screen (GameModeDead, game mode 2)
//!
//! Saving is off in the mode (the base enter sets `SaveLoadProxy`+0x58 to 0 because the mode's +0x68 is 1): [`saving_enabled`].
//! DeathResurrectPartyMessage (0x0076E400, checked) queues EVENT_TYPE_DEATH_RES_PARTY (61), creator and target the module,
//! object 0 the controlled creature (0x00694990), and nothing at all without one ([`death_resurrect`]). Nothing clears
//! `Party.CapturedOnDeath`: its only setter (0x0062EBA0) is called by ShowDeathScreen alone, and neither that handler nor
//! the mode's leave (0x0076E2D0) writes it, so it stays what ShowDeathScreen last gave it.

use crate::game::party::membership::ACTIVE;
use crate::game::party::membership::AVAILABLE;
use crate::game::party::membership::LOCKED_ACTIVE;
use crate::gui::{GameMode, Interface};
use crate::scripting::events::{EventData, Queued};
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;

/// PP_GUI_STATUS_USE: the picker may change the party.
pub const PP_GUI_STATUS_USE: i32 = 2;
/// The party's size, the hero and three, and the picker's four slots.
pub const PICKER_MOST: usize = 4;

/// EVENT_TYPE_PARTYMEMBER_ADDED, _DROPPED, _PARTYPICKER_CLOSED and _PARTYPICKER_INIT.
pub const PARTYMEMBER_ADDED: i32 = 66;
pub const PARTYMEMBER_DROPPED: i32 = 67;
pub const PARTYPICKER_CLOSED: i32 = 71;
pub const PARTYPICKER_INIT: i32 = 104;
/// EVENT_TYPE_POPUP_RESULT and EVENT_TYPE_DEATH_RES_PARTY.
pub const POPUP_RESULT: i32 = 76;
pub const DEATH_RES_PARTY: i32 = 61;

/// The picker's entries but the hero and the empty seats, in the engine's order: the list `party_picker_entries` builds
/// (`CCParty::BuildPartyPickerList` 0x00638580) from the `partypicker` table's tags (`order`), every pool member of each tag
/// in the table's order; a pool member whose tag has no row is not offered.
pub fn picker_offered(world: &World, order: &[String]) -> Vec<u32> {
    let hero = world.hero();
    crate::game::party::picker_entry::party_picker_entries(world, order)
        .into_iter()
        .map(|e| e.creature)
        .filter(|&o| o != hero && o != crate::scripting::value::OBJECT_INVALID)
        .collect()
}

/// An entry's state as the picker's stage shows it (the entry's +8, DAOLib PARTY.md "Entry layout"): 7 for a locked one, 1
/// for a chosen, else the follower's own state when it is 3 (unavailable) or 5, else 2 (available).
pub fn picker_state(world: &World, chosen: &[u32], locked: &[u32], who: u32) -> i32 {
    if locked.contains(&who) {
        7
    } else if chosen.contains(&who) {
        1
    } else {
        match crate::game::party::membership::follower_state(world, who) {
            s @ (3 | 5) => s,
            _ => 2,
        }
    }
}

/// The creatures the picker's stage makes entries for (`GameModePartyPicker::BuildEntries` 0x0076C170): the party's pool
/// (+0x244) in its order, but a summoned creature (its `IsSummonedCreature` byte, +0x604+0xC, tested at 0x0076C2A9).
pub fn picker_pool(world: &World) -> Vec<u32> {
    use crate::game::creature_update::IS_SUMMONED_CREATURE;
    crate::game::party::membership::pool(world)
        .into_iter()
        .filter(|&o| {
            !world
                .get(o)
                .is_some_and(|c| c.state.get(IS_SUMMONED_CREATURE).is_some_and(|&s| s != 0))
        })
        .collect()
}

/// Who is chosen as the picker opens, in slot order, and who is locked: the second pass of `BuildEntries` (0x0076C479 to
/// 0x0076C5DE) over the entries ([`picker_pool`], in the pool's order). An entry in follower state LOCKEDACTIVE (7) or the
/// leader's (the hero byte, `GetPartyLeader`) goes in the locked list once (`IndexOf` 0x00768B80, `push_back` where it is
/// -1, 0x0076C530); one in state ACTIVE (1), 7 or the leader's takes the next of the four slots while fewer than four are
/// taken (`CMP AX, 0x4` at 0x0076C574). The state is `ForScript_GetFollowerState`'s (0x00632810 at 0x0076C2C8).
///
/// Left: a fifth pick. The exe counts it (+0xA2 at 0x0076C5CE) without a slot, so its entry stays chosen and the count
/// stays above four until two are let go; here it is no chosen. The active party is four at most (the hero and three).
pub fn picker_start(world: &World) -> (Vec<u32>, Vec<u32>) {
    let leader = crate::game::party::membership::leader(world);
    let mut chosen = Vec::new();
    let mut locked = Vec::new();
    for o in picker_pool(world) {
        let state = crate::game::party::membership::follower_state(world, o);
        let hero = o == leader;
        if (state == LOCKED_ACTIVE || hero) && !locked.contains(&o) {
            locked.push(o);
        }
        if (matches!(state, ACTIVE | LOCKED_ACTIVE) || hero) && chosen.len() < PICKER_MOST {
            chosen.push(o);
        }
    }
    (chosen, locked)
}

/// Whether an entry can be toggled: not the hero, and in follower state ACTIVE (1) or AVAILABLE (2); 3, 5 and 7 never.
fn togglable(world: &World, who: u32) -> bool {
    who != world.hero()
        && matches!(
            crate::game::party::membership::follower_state(world, who),
            ACTIVE | AVAILABLE
        )
}

/// A free slot of the picker's four (the slot array's -1, +0x124): `chosen` keeps a deselected entry's place as this, so the
/// entries after it do not move and the next selected takes it.
pub const PICKER_FREE: u32 = u32::MAX;

/// A follower clicked: chosen if not (fewer than four are), unchosen if chosen; the hero and the states 3, 5 and 7 never
/// toggle; only while the status is USE. The choice is the picker's own copy of the entries' states (the entry's +8): the
/// click writes only that, never the follower's state (lib-agent-2, DAOLib PARTY.md:421 "A picked member becomes ACTIVE through the party plot's script", and the movie's two messages at :458). True where it changed.
///
/// `GameModePartyPicker::SelectEntry` (0x00766040) takes the first free slot of the four, when fewer than four are chosen
/// (the count, +0xA2); `DeselectEntry` (0x007661B0) writes -1 in the entry's slot and leaves the others where they are
/// ([`PICKER_FREE`]): the portraits do not close up.
///
/// The entry's own tests are `HandleMessage_SelectPartyMemberUnderCursorMessage`'s (0x00768AE0): nothing for the party
/// leader's entry (its hero byte +0x10, `CMP byte ptr [ESI + 0x10], 0x0` at 0x00768B3A, which `BuildEntries` sets from
/// [`crate::game::party::membership::leader`]); a chosen one (+8 of 1, 0x00768B43) deselected, an available one (+8 of 2, 0x00768B48)
/// selected, any other state (3, 5, 7) left.
pub fn picker_toggle(world: &mut World, chosen: &mut Vec<u32>, status: i32, who: u32) -> bool {
    if status != PP_GUI_STATUS_USE
        || who == crate::game::party::membership::leader(world)
        || !matches!(
            crate::game::party::membership::follower_state(world, who),
            ACTIVE | AVAILABLE
        )
    {
        return false;
    }
    if chosen.contains(&who) {
        deselect_entry(chosen, who)
    } else {
        select_entry(world, chosen, who)
    }
}

/// `GameModePartyPicker::HandleMessage_SelectPartyMemberUnderCursorMessage` (0x00768AE0), a click on the picker's stage:
/// nothing while the mode opens (+0xA0, 0x00768AE3) or closes (+0xA1, 0x00768AF0) (`phase`), nothing unless the party's
/// `PartyPickerGUIStatus` (party +0x74, `status`) is [`PP_GUI_STATUS_USE`] (0x00768B0E), nothing while the pointer is over
/// the interface (`over_gui`, the GUI system's slot 0x11C at 0x00768B26), nothing where no entry is under the cursor
/// (`under`, `PickEntryUnderCursor` 0x007675B0 at 0x00768B2F, [`crate::gui::panels::party::pick_entry_under_cursor`]); else
/// the entry toggled ([`picker_toggle`]: `DeselectEntry` 0x007661B0 at 0x00768B66, `SelectEntry` 0x00766040 at
/// 0x00768B50). True where it changed; the handler answers handled either way (`MOV AL, 0x1` at 0x00768B5D and 0x00768B73).
///
/// Left: the mouse-over tint redrawn after (`RedrawMouseOverTint` 0x007658E0 at 0x00768B57 and 0x00768B6D, for any entry
/// but the leader's): `SetTint` with an amount of 0, which puts back the pointed entry's untinted look after the toggle's
/// `RefreshTint`. An entry the click changes (state 1 or 2) has an amount of 0 from `RefreshTint` already
/// ([`crate::game::party::picker_entry::refresh_tint`]), so nothing shows; only an unavailable entry's (3) differs, and that is the mouse-over tint
/// the update gives the pointed entry, which the host's stage does not draw (it tints by state alone).
pub fn handle_message_select_party_member_under_cursor_message(
    world: &mut World,
    chosen: &mut Vec<u32>,
    phase: &crate::gui::mode_effects::PartyPickerPhase,
    status: i32,
    over_gui: bool,
    under: Option<u32>,
) -> bool {
    if phase.opening || phase.closing || over_gui {
        return false;
    }
    under.is_some_and(|who| picker_toggle(world, chosen, status, who))
}

/// `GameModePartyPicker::DeselectEntry` (0x007661B0): a chosen entry (its +8 of 1, 0x007661CE) made available (2), its slot of
/// the four given -1 ([`PICKER_FREE`]; the slots after it do not move, and free slots at the end are past the chosen
/// list's end) and the count (+0xA2) one less. Whether it was chosen. The pose, the sound set and the tint follow the entry's
/// state on the host's stage.
fn deselect_entry(chosen: &mut Vec<u32>, who: u32) -> bool {
    let Some(at) = chosen.iter().position(|&c| c == who) else {
        return false;
    };
    chosen[at] = PICKER_FREE;
    while chosen.last() == Some(&PICKER_FREE) {
        chosen.pop();
    }
    true
}

/// `GameModePartyPicker::SelectEntry` (0x00766040): nothing where four are chosen already (the count +0xA2, `JGE` at
/// 0x00766050); else the entry chosen (its +8 := 1, 0x0076605D), its creature's portrait rendered again unless the party
/// is in camp (`CCParty::IsInCamp` 0x0062F250 at 0x00766071, `CCCreature::UpdatePortrait` 0x006AE2D0 at 0x0076608A:
/// [`crate::gui::Interface::portraits_to_render`]), and the first free slot of the four (the loop at 0x00766111, the first -1)
/// given it (0x00766173, the entry's +0x24 at 0x0076618A); a chosen list shorter than four has its free slots past its end.
/// Whether it was chosen. The pose (the clone's AddAnimation at blend -2.0, 0x007660B2), the AddSound at most once in
/// 0.1 s (0x007660F2), the crust effect (`PlaceEffect` 0x00765F90) and the tint (`RefreshTint` 0x00765830) follow the entry's
/// state on the host's stage.
pub fn select_entry(world: &mut World, chosen: &mut Vec<u32>, who: u32) -> bool {
    if chosen.iter().filter(|&&c| c != PICKER_FREE).count() >= PICKER_MOST {
        return false;
    }
    if !crate::game::party::membership::in_camp(world) {
        world.interface.portraits_to_render.push(who); // CALL 0x006AE2D0 at 0x0076608A
    }
    match chosen.iter().position(|&c| c == PICKER_FREE) {
        Some(at) => chosen[at] = who,
        None => chosen.push(who),
    }
    true
}

/// `GameModePartyPicker::HandleMessage_UnselectPartyMemberMessage` (0x00767100), a portrait's click (UnselectPartyMember
/// `slot`): only while the status (`Party.PartyPickerGUIStatus`, party +0x74) is [`PP_GUI_STATUS_USE`] (0x0076713E), the
/// entry whose slot (+0x24) is the message's (+4, 0x007671B1), when it is not the party leader's (the entry's +0x10,
/// 0x007671BC, [`crate::game::party::membership::leader`] as `BuildEntries` marks it) and its state (+8) is chosen (1, 0x007671C2: not
/// locked, [`picker_state`]), is deselected ([`deselect_entry`], `DeselectEntry` at 0x007671D3). True where one was; where
/// none was the handler plays [`PICKER_CLICK`] (0x007671FE), which the caller does. The handler answers handled either way
/// (`MOV AL, 0x1` at 0x00767214).
pub fn handle_message_unselect_party_member_message(
    world: &World,
    chosen: &mut Vec<u32>,
    locked: &[u32],
    status: i32,
    slot: usize,
) -> bool {
    if status != PP_GUI_STATUS_USE {
        return false;
    }
    match chosen.get(slot).copied() {
        Some(who)
            if who != PICKER_FREE
                && who != crate::game::party::membership::leader(world)
                && picker_state(world, chosen, locked, who) == ACTIVE =>
        {
            deselect_entry(chosen, who)
        }
        _ => false,
    }
}

/// The interface sound row the picker's unselect plays where it deselects nothing (`PlayGUISound(0x40, "Click")`,
/// `HandleMessage_UnselectPartyMemberMessage` 0x00767100).
pub const PICKER_CLICK: i32 = 0x40;

/// Remove All (`HandleMessage_ClearPartyPickerMessage` 0x00767230): the unselect of slots 0 to 3 in turn; the hero and the
/// locked stay, and the others' slots are left free. Answers how many slots deselected nothing, each of which plays
/// [`PICKER_CLICK`] (the unselect handler's, called per slot at 0x00767284).
pub fn picker_clear(world: &World, chosen: &mut Vec<u32>, locked: &[u32], status: i32) -> usize {
    (0..PICKER_MOST)
        .filter(|&slot| !handle_message_unselect_party_member_message(world, chosen, locked, status, slot))
        .count()
}

/// An event to the module, its creator, queued with no delay: `AIMaster::AddEventDeltaTime(0, 0, module, module, 10, event)`
/// (0x0064ACE0), as the party picker's accept makes its three (`GameModePartyPicker::ApplyPartyChanges` 0x00766C10, the
/// calls at 0x00766EC7, 0x00766FDA and 0x00767033) and the death screen its one (0x0076E4A3). A queued event: only
/// `AIMaster::Update` (0x0064AF00) delivers it, so it waits for a frame that runs the world.
fn queue_event(world: &mut World, kind: i32, object: Option<u32>) {
    let module = world.module();
    let mut e = EventData::new(kind);
    e.creator = module;
    e.target = module;
    e.objects = object.into_iter().collect();
    let at = world.now;
    world.queue_delayed(Queued {
        at,
        event: e,
        script: None,
    });
}

/// Accept (0x00766C10), over the picker's own entry states (an entry is 1 if chosen, else 2, for the followers in world state 1
/// or 2): each entry (`offered`, in its order) in state 2 is set AVAILABLE (SetFollowerState) and DROPPED queued; each chosen
/// (the slots, the hero too) in state 1 has ADDED queued, in slot order; then PARTYPICKER_CLOSED. Nothing is set on the picked:
/// the scripts make them ACTIVE (module_core's 66 sets IN_PARTY, whose plot script runs WR_SetFollowerState(ACTIVE)); the
/// dropped are AVAILABLE here, and 67's IN_CAMP case puts them in camp. Escape raises nothing.
pub fn picker_submit(world: &mut World, offered: &[u32], chosen: &[u32]) {
    for &o in offered {
        if togglable(world, o) && !chosen.contains(&o) {
            crate::game::party::membership::set_follower_state(world, o, AVAILABLE);
            queue_event(world, PARTYMEMBER_DROPPED, Some(o));
        }
    }
    let hero = world.hero();
    for &o in chosen {
        if o != PICKER_FREE && (o == hero || togglable(world, o)) {
            queue_event(world, PARTYMEMBER_ADDED, Some(o));
        }
    }
    queue_event(world, PARTYPICKER_CLOSED, None);
}

/// A script box's button (the popup layer's ScriptDialogResultMessage handler, 0x007098C0): EVENT_TYPE_POPUP_RESULT for the
/// module, delivered at once by the host (`event_now`), not queued. None without a module (`GetModule` 0x005D4FC0 null, the
/// JZ at 0x007098F8): the handler then does nothing at all, neither the event nor the box's closing (`DialogBoxClosedMessage`,
/// sent only after the delivery, 0x007099CA).
pub fn popup_result(world: &World, owner: u32, row: i32, button: i32, input: &str) -> Option<EventData> {
    let module = world.module();
    if module == OBJECT_INVALID || world.get(module).is_none() {
        return None;
    }
    let mut e = EventData::new(POPUP_RESULT);
    e.creator = crate::game::party::selection::controlled(world);
    e.target = module;
    e.objects = vec![owner];
    e.ints = vec![row, button];
    e.strings = vec![input.to_owned()];
    Some(e)
}

/// What entering `mode` does to the save proxy's saving flag (`SaveLoadProxy` +0x58), read from each mode's constructor, which
/// sets its two bytes at +0x68 (off) and +0x69 (on), and `GameMode::Enter` (0x00694AE0), which sets the flag to 0 if +0x68 is
/// set, else to 1 if +0x69 is, else leaves it (then `PublishSavingEnabled`, 0x006CB6F0):
///
/// - off: combat (0x0076E9E8), dead (0x0076E0D6), dialogue (0x006910AD), cutscene (0x00692910), pregame (0x0064D5EA),
///   loading (0x006C5874) and movie (0x006DC619);
/// - on: explore (0x00713EAF);
/// - unchanged, so whatever the mode before left: the full-screen GUI, fly cam, fixed, character generation and the party
///   picker (none of their constructors writes either byte).
pub fn mode_saving(mode: GameMode) -> Option<bool> {
    match mode {
        GameMode::Explore => Some(true),
        GameMode::Combat
        | GameMode::Dead
        | GameMode::Dialog
        | GameMode::Cutscene
        | GameMode::Pregame
        | GameMode::Loading
        | GameMode::Movie => Some(false),
        GameMode::Invalid
        | GameMode::Gui
        | GameMode::FlyCam
        | GameMode::Fixed
        | GameMode::CharGen
        | GameMode::PartyPicker => None,
    }
}

/// The save proxy's `SavingEnabled` attribute (+0x5C, the data path `SaveLoad.SavingEnabled` the main menu greys Save by):
/// the flag the modes set, and off while a training session runs (`PublishSavingEnabled` 0x006CB6F0 writes 0 if the module's
/// +0x498 object has a value at +0x88 (not 0x00692EF0, which tests a CompletedTraining bit); that object is `SetTrainingMode`'s `ScriptBackend`: `SETTRAININGMODE` calls
/// `ForScript_SetTrainingMode` on the module's +0x498 (0x00692E90 keeps the mode at +0x88)).
pub fn saving_enabled(world: &World) -> bool {
    world.interface.saving_flag && world.interface.training_mode == 0
}

/// Whether a `SaveGameMessage` of `kind` is carried out (`SaveLoadProxy::HandleMessage_SaveGameMessage` 0x006D1C60): every
/// kind but 3 (the post-campaign save) asks the controller's gate first ([`crate::gui::may_autosave`], 0x006CB740), and a manual
/// (0) or quick (2) save also needs [`saving_enabled`]. An autosave (1) is gated by the first alone, so a script's
/// `DoAutoSave` is made in a conversation or in combat; a refusal is silent in the handler (the player sees the greyed button).
pub fn save_allowed(world: &World, kind: i32) -> bool {
    if kind == 3 {
        return true;
    }
    crate::gui::may_autosave(world) && (kind == 1 || saving_enabled(world))
}

/// The `sound_gui` row of a manual save's click (`PlayGUISound(0x46, "Click")`, `HandleMessage_SaveGameMessage`'s case 0:
/// the PUSH at 0x006D1CCD).
pub const MANUAL_SAVE_CLICK: i32 = 0x46;
/// The `sound_gui` row of a quick save's click (`PlayGUISound(0x47, "Click")`, its case 2: the PUSH at 0x006D1D62).
pub const QUICK_SAVE_CLICK: i32 = 0x47;
/// A `SaveGameMessage`'s kind for a manual save: case 0 of the handler's switch (`JMP [EBX*4 + 0x6D1E4C]` at 0x006D1CB3).
pub const SAVE_KIND_MANUAL: i32 = 0;
/// A `SaveGameMessage`'s kind for an autosave: case 1 of the handler's switch (`JMP [EBX*4 + 0x6D1E4C]` at 0x006D1CB3).
pub const SAVE_KIND_AUTO: i32 = 1;
/// A `SaveGameMessage`'s kind for a quick save: case 2 of the handler's switch (`JMP [EBX*4 + 0x6D1E4C]` at 0x006D1CB3).
pub const SAVE_KIND_QUICK: i32 = 2;
/// The last slot a manual save may go to (`CMP EBP, 0x1F4; JA` at 0x006D1D02, unsigned): a slot of 0 is taken (the free
/// slot [`crate::gui::panels::saves::free_manual_slot`] leaves where all 500 are used), a negative one is not.
pub const MANUAL_SAVE_SLOT_MAX: u32 = 0x1F4;
/// The one slot of the quick save and of the post-campaign save: the proxy's +0x8C must be it (`LEA EDX, [EBP - 1]` at
/// 0x006D1D9D) and its +0x9C too (0x006D1DBB), and kind 3 saves at it whatever +0x9C held.
pub const SINGLE_SAVE_SLOT: i32 = 1;
/// A `SaveGameMessage`'s kind for the post-campaign save (`SaveGamePostCampaign`, case 3 of the handler's switch), which
/// `CCModule::WriteToSave` tests in the loading mode's data (`CMP dword ptr [EAX + 0xc], 0x3` at 0x005FED7A).
pub const SAVE_KIND_POST_CAMPAIGN: i32 = 3;

/// `SaveLoadProxy::HandleMessage_SaveGameMessage` (0x006D1C60): the slot `CClientExoApp::BeginSave` (0x005D7FC0, the CALL
/// at 0x006D1E0C) is given for a `SaveGameMessage` of `kind` and `slot`, none where the save is refused. `proxy_slot` is the
/// proxy's slot attribute the kind reads once its saves are listed (`ChooseHeroAndRefreshSaves` 0x006D15D0 for the kinds 1
/// to 3): the open slot (+0x6C, [`crate::gui::views::SaveView::open_slot`]) for kind 0, the autosave's (+0x7C) for 1, the
/// quicksave's (+0x8C) for 2 and the post-campaign save's (+0x9C) for 3.
/// - Every kind but 3 asks the controller's gate first ([`crate::gui::may_autosave`], `CanSaveOrLoad` 0x006CB740, the `JNZ` at
///   0x006D1CA1): shut, nothing, not even the click.
/// - A manual save (0) and a quick save (2) then play `sound_gui`'s "Click" (rows [`MANUAL_SAVE_CLICK`] and
///   [`QUICK_SAVE_CLICK`]) before any of their own tests, so the click is heard where the save is then refused.
/// - Kind 0 takes the message's slot, or the open slot for a negative one (`JGE` at 0x006D1CF6), up to
///   [`MANUAL_SAVE_SLOT_MAX`] compared unsigned; kind 1 the autosave slot, 1 to [`crate::gui::panels::saves::AUTOSAVE_SLOTS`]
///   (0x006D1D38, 0x006D1D41); kind 2 the quicksave slot, which must be [`SINGLE_SAVE_SLOT`]; kind 3 that slot as well, where
///   +0x9C is it. Another kind does nothing (`JA` at 0x006D1CAD).
/// - The manual and quick saves last need [`saving_enabled`] (+0x5C, `GetByte_0xC` at 0x006D1D11).
///
/// The rest of the handler, once the slot passes, is the caller's: the save begun (`BeginSave` with the message's name and the
/// proxy's description, [`save_game_description`]), then [`crate::gui::tree::Tree::save_game_begun`].
pub fn handle_message_save_game_message(world: &mut World, kind: i32, slot: i32, proxy_slot: i32) -> Option<i32> {
    if kind != SAVE_KIND_POST_CAMPAIGN && !crate::gui::may_autosave(world) {
        return None;
    }
    let click = match kind {
        SAVE_KIND_MANUAL => Some(MANUAL_SAVE_CLICK),
        SAVE_KIND_QUICK => Some(QUICK_SAVE_CLICK),
        _ => None,
    };
    if let Some(row) = click {
        world
            .interface
            .sounds
            .push(crate::gui::sound::SoundRequest::Gui { row, column: "Click" });
    }
    let slot = match kind {
        SAVE_KIND_MANUAL => {
            let slot = if slot < 0 { proxy_slot } else { slot };
            (slot as u32 <= MANUAL_SAVE_SLOT_MAX).then_some(slot)
        }
        SAVE_KIND_AUTO => {
            let slots = 1..=crate::gui::panels::saves::AUTOSAVE_SLOTS as i32;
            slots.contains(&proxy_slot).then_some(proxy_slot)
        }
        SAVE_KIND_QUICK | SAVE_KIND_POST_CAMPAIGN => (proxy_slot == SINGLE_SAVE_SLOT).then_some(SINGLE_SAVE_SLOT),
        _ => None,
    }?;
    // The gate again with the +0x5C byte for the manual and quick saves (0x006D1D11); the autosave and the
    // post-campaign save pass as they reached here.
    save_allowed(world, kind).then_some(slot)
}

/// The description `SaveLoadProxy::HandleMessage_SaveGameMessage` (0x006D1C60) begins a save of `kind` with (`BeginSave`'s
/// last argument, the proxy's +0x10C read at 0x006D1DF6): `description`, what the save screen's movie wrote there
/// ([`crate::gui::tree::Tree::SAVE_NAME`]), for a manual save alone. Any other kind sets it to the empty string first
/// (`TEST EBX, EBX; JZ` at 0x006D1DD4, slot 0x54 at 0x006D1DEC), so an autosave, a quick save and the post-campaign save
/// never carry a description left from the screen.
pub fn save_game_description(kind: i32, description: String) -> String {
    if kind == SAVE_KIND_MANUAL {
        description
    } else {
        String::new()
    }
}

/// What dialogue mode does with the game's pause (`GameModeDialog::Enter` 0x0068FE40, `Leave` 0x006910D0): the enter keeps the
/// pause byte (the mode's +0x235, the app's +0xD8) and unpauses (`CClientExoApp::SetPaused(0)`), the leave pauses again if the
/// byte was set. The host's clock is the pause, so a host system asks [`DialogPause::step`] each frame with the mode and
/// whether the clock is paused, and sets the clock to the answer.
#[derive(Clone, Copy, Debug, Default)]
pub struct DialogPause {
    in_dialog: bool,
    was_paused: bool,
}

impl DialogPause {
    /// The clock's new state, if the mode's enter or leave changes it.
    pub fn step(&mut self, mode: GameMode, paused: bool) -> Option<bool> {
        let dialog = mode == GameMode::Dialog;
        match (self.in_dialog, dialog) {
            (false, true) => {
                self.in_dialog = true;
                self.was_paused = paused;
                paused.then_some(false)
            }
            (true, false) => {
                self.in_dialog = false;
                (self.was_paused && !paused).then_some(true)
            }
            _ => None,
        }
    }
}

/// Whether `SaveLoadProxy::HandleMessage_ResumeGameMessage` (0x006D15E0) does anything: the controller's gate
/// (`CanSaveOrLoad` 0x006CB740, [`crate::gui::may_autosave`]) is open and the proxy's mode is not the save screen's (1). Then it
/// chooses the hero, lists the saves and, if there are any, loads the one `FindResumePath` (0x006CC8C0) gives.
pub fn resume_game_allowed(world: &World, mode: i32) -> bool {
    crate::gui::may_autosave(world) && mode != crate::gui::panels::saves::MODE_SAVE // `CMP EAX, 0x1` at 0x006D1625
}

/// `SaveLoadProxy::HandleMessage_ResumeGameMessage` (0x006D15E0), the start menu's Resume, the death screen's Load last save
/// and the quickload's `LoadGameMessage -1 2`: nothing behind [`resume_game_allowed`] (the gate at 0x006D1618, the mode at
/// 0x006D1628); else the hero chosen and the saves listed into the proxy's own view (`ChooseHeroAndRefreshSaves` 0x006D15D0,
/// [`crate::gui::views::SaveView::choose_hero_and_refresh_saves`] with `party_hero` and `refresh_saves`), and only where that list has a save
/// (+0x134, the JZs at 0x006D1641 and 0x006D164B) the path [`find_resume_path`] gives, which the caller loads
/// (`CClientExoApp::LoadGameFromFile` 0x005DA7B0, the CALL at 0x006D1679). None where nothing is loaded.
pub fn handle_message_resume_game_message(
    world: &World,
    saves: &mut crate::gui::views::SaveView,
    party_hero: Option<crate::gui::views::PartyHero>,
    refresh_saves: impl FnOnce(&mut crate::gui::views::SaveView),
    last_played: impl FnOnce() -> Option<String>,
    can_open_for_read: impl Fn(&str) -> bool,
) -> Option<String> {
    if !resume_game_allowed(world, saves.mode) {
        return None;
    }
    saves.choose_hero_and_refresh_saves(party_hero, refresh_saves); // CALL 0x006D15D0 at 0x006D162C
    if saves.files.is_empty() {
        return None;
    }
    find_resume_path(saves, last_played, can_open_for_read) // CALL 0x006CC8C0 at 0x006D1665
}

/// `SaveLoadProxy::FindResumePath` (0x006CC8C0): the last game played (`ClientOptions` +0x1A0, LastPlayedGame) where it
/// opens for reading (`CanOpenForRead` 0x006CB910, the CALL at 0x006CC90E), of whatever character; else the head of the
/// listed saves (+0x134, its slot +0x60 and kind +0x70 found in the chosen hero's folder, `SaveGame::FindSave` 0x00645E00:
/// the entry's `load`) where that opens (0x006CC9DF); none else, and none with an empty list (0x006CC92F, 0x006CC93D).
pub fn find_resume_path(
    saves: &crate::gui::views::SaveView,
    last_played: impl FnOnce() -> Option<String>,
    can_open_for_read: impl Fn(&str) -> bool,
) -> Option<String> {
    if let Some(last) = last_played().filter(|l| can_open_for_read(l)) {
        return Some(last);
    }
    let head = saves.files.first()?;
    can_open_for_read(&head.load).then(|| head.load.clone())
}

/// What a `LoadGameMessage` (slot, kind) comes to (`SaveLoadProxy::HandleMessage_LoadGameMessage` 0x006D1E60).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadGameAsk {
    /// The controller's gate (`CanSaveOrLoad` 0x006CB740, [`crate::gui::may_autosave`]) is shut, or the slot is not one of the
    /// kind's: nothing is done and the handler still answers handled. No click is played for a shut gate.
    Nothing,
    /// Kind 2 with slot -1: the proxy's own ResumeGame (0x006D15E0).
    Resume,
    /// The save at `slot` of `kind` is loaded (`CClientExoApp::LoadGameFromSlot` 0x005DA500, the call at 0x006D1FCE). The
    /// handler's `SetMode(0)` after it (0x006D1FDB) is never run: it is behind `TEST AL, AL` / `JZ` (0x006D1FD3) on the
    /// load's answer, and `LoadGameFromSlot` answers 0 on every path (`XOR AL, AL` at 0x005DA784, its one exit), so the
    /// mode and the save list stay as they are, loaded or not.
    Slot(i32, i32),
}

/// The handler's rules for a `LoadGameMessage` in the proxy's `mode` (0x006D1E60): with the gate open the "Click" sound plays
/// (`click`, row 0x45 of `sound_gui`) and, unless the mode is 2 (loading), the hero is chosen and the saves listed again
/// (`choose_hero`, `ChooseHeroAndRefreshSaves` 0x006D15D0); then the slot must be one of the kind's: manual (0) 0 to 500,
/// auto (1) 0 to 4, quick (2) -1 (resume) or 0 to 1, the post-campaign save (3) 0 or 1; any other kind does nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoadGameMessage {
    pub click: bool,
    pub choose_hero: bool,
    pub ask: LoadGameAsk,
}

/// See [`LoadGameMessage`].
pub fn load_game_message(world: &World, mode: i32, slot: i32, kind: i32) -> LoadGameMessage {
    if !crate::gui::may_autosave(world) {
        return LoadGameMessage {
            click: false,
            choose_hero: false,
            ask: LoadGameAsk::Nothing,
        };
    }
    let ask = match kind {
        2 if slot == -1 => LoadGameAsk::Resume,
        0 if (0..=500).contains(&slot) => LoadGameAsk::Slot(slot, kind),
        1 if (0..=4).contains(&slot) => LoadGameAsk::Slot(slot, kind),
        2 | 3 if (0..=1).contains(&slot) => LoadGameAsk::Slot(slot, kind),
        _ => LoadGameAsk::Nothing,
    };
    LoadGameMessage {
        click: true,
        choose_hero: mode != 2,
        ask,
    }
}

/// The event `RaiseModulePresave` (0x005D6C40) sends the module before a save: type 0x3E (62).
pub const MODULE_PRESAVE: i32 = 62;

/// The event a save's start gives the module (`CClientExoApp::RaiseModulePresave` 0x005D6C40, from `BeginSave` 0x005D7FC0 for
/// every kind of save, before the loading mode is asked for): type 62 from the controlled creature (the event's +4), to the
/// module, delivered at once (`AIMaster::DeliverNow(module, 10)`). Nothing without a controlled creature or a module (the
/// app's +0x1AC, the module object), so a save in no game raises none. The script's name for type 62 is `EVENT_TYPE_MODULE_PRESAVE` (script.ldf, DAOLib's `EventType::ModulePresave`).
pub fn module_presave_event(world: &World) -> Option<EventData> {
    let player = crate::game::party::selection::controlled(world);
    let module = world.module();
    if player == OBJECT_INVALID
        || world.get(player).is_none()
        || module == OBJECT_INVALID
        || world.get(module).is_none()
    {
        return None;
    }
    let mut e = EventData::new(MODULE_PRESAVE);
    e.creator = player;
    e.target = module;
    Some(e)
}

/// Raises the module's presave event ([`module_presave_event`]); whether it was raised.
pub fn raise_module_presave(f: &mut crate::scripting::commands::Functions<'_>) -> bool {
    let Some(e) = module_presave_event(f.world) else {
        return false;
    };
    let module = e.target;
    if let Err(error) = f.run_on_object(module, e) {
        f.log.push(format!("MODULE_PRESAVE: {error}"));
    }
    true
}

/// Captured's OK (`GameModeDead::HandleMessage_DeathResurrectPartyMessage`, 0x0076E400): DEATH_RES_PARTY (0x3D at
/// 0x0076E48D) queued with no delay (`AddEventDeltaTime(0, 0, …)` 0x0064ACE0 at 0x0076E4A3), creator and target the module
/// (0x0076E48B, 0x0076E48C), object 0 the controlled creature (`GetControlledCreature` 0x00694990 → 0x005D5CC0: the
/// selection's first, a creature alone, which is not always the hero; `SetObject(0, …)` at 0x0076E483); nothing at all
/// without one (`JZ` at 0x0076E442). True where it was queued. Only the death mode answers the message (the handler is
/// `GameModeDead`'s), and it answers handled either way (`MOV AL, 0x1` at 0x0076E4A8).
pub fn death_resurrect(world: &mut World) -> bool {
    if world.game_mode_controller.mode() != GameMode::Dead {
        return false;
    }
    let controlled = crate::game::party::selection::controlled(world);
    if !world
        .get(controlled)
        .is_some_and(|c| c.kind == crate::world::state::object::ObjectType::Creature)
    {
        return false;
    }
    queue_event(world, DEATH_RES_PARTY, Some(controlled));
    true
}

/// `GUIDeath::Close` (0x0072E250): after the scene's own close (`GUIScene::Close` 0x00A55910, the host's), the screen's
/// hint is set to an empty LocString (slot +0x54 on the GUI's +0xC0 at 0x0072E29C, the setter SetDeathHint uses at
/// 0x00660EAE). The next death screen shows no hint unless SetDeathHint finds one again.
pub fn gui_death_close(interface: &mut Interface) {
    interface.death_hint = None;
}

/// `GameModeDead::Leave` (0x0076E2D0), as the mode is left: the death scene closed (the GUI system's slot +0x104 at
/// 0x0076E309, `CloseDeathScreen` 0x00610A90, `CloseScene(0x13)`: the scene is up while the mode lasts, so its Close runs,
/// [`gui_death_close`], and the movie's hint text goes with it), then every full-screen screen popped (slot +0x40 at
/// 0x0076E31C, `PopAllFullScreens` 0x0060F240, [`crate::interface::tree::Tree::pop_all_full_screens`]): a load screen
/// the death screen pushed over itself goes too. The scene is the mode's ([`crate::interface::tree::Tree::screen_open`]'s
/// `deathscreen`), down once the mode is another.
///
/// Left: the input group `GameModeDead` taken from the game mode's slot (`InputModes::Deactivate` 0x00890DB0 at 0x0076E347),
/// which the host's switch does for every mode's leave ([`crate::input::contexts::mode_group`]); and `GameMode::Leave`
/// (0x006945A0 at 0x0076E364), the time-in-mode tally (`s_timeInModes` 0x00C35140) and the `GameMode` token's clear, which
/// nothing in play reads.
pub fn game_mode_dead_leave(interface: &mut Interface, tree: &mut crate::gui::tree::Tree) {
    gui_death_close(interface);
    tree.death_hint.clear();
    tree.pop_all_full_screens();
}

/// Whether the full-screen screens up are the death screen's own, which ask no GUI mode: the death movie's Load game
/// sends `PushGUIScreenMessage` (0x00610D20), whose `ShowAndPushScene` (0x00610CE0) shows the scene and pushes its id and
/// no more, where `SetFullScreenGUIMessage` (0x0060B260) asks `SetGameMode(3)`. So the mode stays `GameModeDead` under the
/// load screen, and its leave ([`game_mode_dead_leave`], 0x0076E2D0) runs only when the game goes on (a load, the party
/// raised), popping that screen. `kept` is the last answer: screens that came up under the dead mode stay its own until
/// none is up, through the close the leave gives them in the mode that follows.
pub fn pushed_over_death(kept: bool, mode: GameMode, any_screen: bool) -> bool {
    any_screen && (kept || mode == GameMode::Dead)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::world::state::object::ObjectType;

    fn follower(world: &mut World, tag: &str, state: i32) -> u32 {
        let area = world.module();
        let o = world.add(ObjectType::Creature, tag, tag, area, Vec3::ZERO);
        crate::game::party::membership::set_follower_state(world, o, state);
        o
    }

    fn scene() -> (World, u32, [u32; 5]) {
        let mut w = World::default();
        let hero = w.hero();
        let alistair = follower(&mut w, "alistair", LOCKED_ACTIVE);
        let morrigan = follower(&mut w, "morrigan", ACTIVE);
        let leliana = follower(&mut w, "leliana", AVAILABLE);
        let sten = follower(&mut w, "sten", AVAILABLE);
        let jowan = follower(&mut w, "jowan", 3);
        (w, hero, [alistair, morrigan, leliana, sten, jowan])
    }

    fn events(w: &mut World) -> Vec<(i32, Vec<u32>)> {
        w.pending_events()
            .into_iter()
            .map(|(_, q)| (q.event.kind, q.event.objects.clone()))
            .collect()
    }

    /// `GUIDeath::Close` 0x0072E250: the hint is set to an empty LocString (0x0072E29C), so no hint is kept.
    #[test]
    fn gui_death_close_0x0072e250_empties_the_kept_hint() {
        let mut ui = Interface {
            death_hint: Some(20503),
            ..Interface::default()
        };
        gui_death_close(&mut ui);
        assert_eq!(ui.death_hint, None);
    }

    /// The close writes the hint alone: CapturedOnDeath and the mode stay as they were.
    #[test]
    fn gui_death_close_0x0072e250_changes_only_the_hint() {
        let mut ui = Interface {
            death_hint: Some(7),
            captured_on_death: true,
            ..Interface::default()
        };
        gui_death_close(&mut ui);
        assert!(ui.captured_on_death);
        assert_eq!(ui.death_hint, None);
    }

    #[test]
    fn the_picker_lists_the_pool_by_the_2da_and_locks_the_hero_and_the_locked() {
        let (w, hero, [alistair, morrigan, leliana, sten, _]) = scene();
        let order: Vec<String> = ["sten", "leliana", "alistair"]
            .iter()
            .map(|t| (*t).to_owned())
            .collect();
        // Sten, Leliana, Alistair by the 2DA; Morrigan and Jowan, with no row, are not offered (0x00638580). The hero is not
        // listed.
        assert_eq!(picker_offered(&w, &order), [sten, leliana, alistair]);
        let (chosen, locked) = picker_start(&w);
        assert_eq!(chosen[0], hero);
        assert!(chosen.contains(&alistair) && chosen.contains(&morrigan) && !chosen.contains(&leliana));
        assert_eq!(locked, [hero, alistair]);
    }

    #[test]
    fn a_click_toggles_states_1_and_2_only_while_the_status_is_use() {
        let (mut w, hero, [alistair, morrigan, leliana, sten, jowan]) = scene();
        let (mut chosen, locked) = picker_start(&w);
        for never in [alistair, hero, jowan] {
            assert!(!picker_toggle(&mut w, &mut chosen, 2, never));
        }
        // Read only: nothing changes.
        assert!(!picker_toggle(&mut w, &mut chosen, 1, morrigan));
        assert!(picker_toggle(&mut w, &mut chosen, 2, morrigan));
        // The click changed the picker's choice only, not the follower.
        assert_eq!(crate::game::party::membership::follower_state(&w, morrigan), ACTIVE);
        assert!(picker_toggle(&mut w, &mut chosen, 2, leliana));
        assert_eq!(crate::game::party::membership::follower_state(&w, leliana), AVAILABLE);
        assert!(picker_toggle(&mut w, &mut chosen, 2, morrigan));
        // Four are the most.
        assert_eq!(chosen.len(), 4);
        assert!(!picker_toggle(&mut w, &mut chosen, 2, sten));
        // A portrait's click, and Remove All leaving the hero and the locked.
        assert!(handle_message_unselect_party_member_message(
            &w,
            &mut chosen,
            &locked,
            2,
            2
        ));
        picker_clear(&w, &mut chosen, &locked, 2);
        assert_eq!(chosen, [hero, alistair]);
    }

    #[test]
    fn a_deselected_slot_stays_free_and_the_next_selected_takes_it() {
        // SelectEntry 0x00766040 takes the first free of four slots; DeselectEntry 0x007661B0 writes -1 and moves nothing.
        let (mut w, hero, [alistair, morrigan, leliana, sten, _]) = scene();
        let (mut chosen, locked) = picker_start(&w);
        assert_eq!(chosen, [hero, alistair, morrigan]);
        assert!(picker_toggle(&mut w, &mut chosen, 2, morrigan));
        assert!(picker_toggle(&mut w, &mut chosen, 2, leliana));
        assert!(picker_toggle(&mut w, &mut chosen, 2, sten));
        assert_eq!(chosen, [hero, alistair, leliana, sten]);
        // Leliana goes: her slot stays, and Morrigan, chosen again, takes it, not the end.
        assert!(handle_message_unselect_party_member_message(
            &w,
            &mut chosen,
            &locked,
            2,
            2
        ));
        assert_eq!(chosen, [hero, alistair, PICKER_FREE, sten]);
        assert!(!handle_message_unselect_party_member_message(
            &w,
            &mut chosen,
            &locked,
            2,
            2
        ));
        assert!(picker_toggle(&mut w, &mut chosen, 2, morrigan));
        assert_eq!(chosen, [hero, alistair, morrigan, sten]);
    }

    /// The party in camp: `who` controlled, in an area whose AREA_PARTY_CAMP is 1 (`CCParty::IsInCamp` 0x0062F250).
    fn camp(w: &mut World, who: u32) {
        let module = w.module();
        let area = w.add(ObjectType::Area, "camp", "camp", module, Vec3::ZERO);
        w.get_mut(who).unwrap().area = area;
        crate::game::party::selection::set_selection(w, who, false);
        w.get_mut(area).unwrap().locals.ints.insert("AREA_PARTY_CAMP".into(), 1);
        assert!(crate::game::party::membership::in_camp(w));
    }

    /// The JGE at 0x00766050: with four chosen nothing is done, no slot and no portrait.
    #[test]
    fn select_entry_0x00766040_does_nothing_with_four_chosen() {
        let (mut w, hero, [alistair, morrigan, leliana, sten, _]) = scene();
        let mut chosen = vec![hero, alistair, morrigan, leliana];
        assert!(!select_entry(&mut w, &mut chosen, sten));
        assert_eq!(chosen, [hero, alistair, morrigan, leliana]);
    }

    /// 0x0076605D: with fewer than four chosen the entry is chosen.
    #[test]
    fn select_entry_0x00766040_chooses_with_fewer_than_four() {
        let (mut w, hero, [alistair, _, leliana, _, _]) = scene();
        let mut chosen = vec![hero, alistair];
        assert!(select_entry(&mut w, &mut chosen, leliana));
        assert!(chosen.contains(&leliana));
    }

    /// `UpdatePortrait` (0x006AE2D0 at 0x0076608A) away from camp: the creature's portrait rendered again, on every selection.
    #[test]
    fn select_entry_0x00766040_renders_the_portrait_again_away_from_camp() {
        let (mut w, hero, [alistair, _, leliana, _, _]) = scene();
        assert!(!crate::game::party::membership::in_camp(&w));
        let mut chosen = vec![hero, alistair];
        assert!(select_entry(&mut w, &mut chosen, leliana));
        assert_eq!(w.interface.portraits_to_render, [leliana]);
        let mut again = vec![hero, alistair];
        assert!(select_entry(&mut w, &mut again, leliana));
        assert_eq!(w.interface.portraits_to_render, [leliana, leliana]);
    }

    /// The JNZ at 0x00766078: in camp no portrait is rendered, the entry chosen all the same.
    #[test]
    fn select_entry_0x00766040_renders_no_portrait_in_camp() {
        let (mut w, hero, [alistair, morrigan, leliana, _, _]) = scene();
        camp(&mut w, morrigan);
        let mut chosen = vec![hero, alistair];
        assert!(select_entry(&mut w, &mut chosen, leliana));
        assert!(w.interface.portraits_to_render.is_empty());
        assert!(chosen.contains(&leliana));
    }

    /// The loop at 0x00766111: the first free slot, even one before a taken slot; the others stay where they are.
    #[test]
    fn select_entry_0x00766040_takes_the_first_free_slot() {
        let (mut w, hero, [alistair, _, leliana, sten, _]) = scene();
        let mut chosen = vec![hero, PICKER_FREE, alistair, PICKER_FREE];
        assert!(select_entry(&mut w, &mut chosen, leliana));
        assert_eq!(chosen, [hero, leliana, alistair, PICKER_FREE]);
        assert!(select_entry(&mut w, &mut chosen, sten));
        assert_eq!(chosen, [hero, leliana, alistair, sten]);
    }

    /// No free slot among those so far: the next one after them.
    #[test]
    fn select_entry_0x00766040_takes_the_next_slot_with_none_free() {
        let (mut w, hero, [alistair, _, leliana, _, _]) = scene();
        let mut chosen = vec![hero, alistair];
        assert!(select_entry(&mut w, &mut chosen, leliana));
        assert_eq!(chosen, [hero, alistair, leliana]);
    }

    /// The count's gate (0x00766050) comes before `IsInCamp` (0x00766071): a refusal away from camp renders no portrait.
    #[test]
    fn select_entry_0x00766040_a_refusal_renders_no_portrait() {
        let (mut w, hero, [alistair, morrigan, leliana, sten, _]) = scene();
        assert!(!crate::game::party::membership::in_camp(&w));
        let mut chosen = vec![hero, alistair, morrigan, leliana];
        assert!(!select_entry(&mut w, &mut chosen, sten));
        assert!(w.interface.portraits_to_render.is_empty());
    }

    /// The click (`HandleMessage_SelectPartyMemberUnderCursorMessage` 0x00768AE0) on an unchosen follower is SelectEntry, with
    /// its portrait; one on a chosen follower is DeselectEntry (0x007661B0), which renders none.
    #[test]
    fn a_picker_click_selects_through_select_entry_and_a_deselect_renders_no_portrait() {
        let (mut w, hero, [alistair, morrigan, leliana, _, _]) = scene();
        let (mut chosen, _) = picker_start(&w);
        assert_eq!(chosen, [hero, alistair, morrigan]);
        assert!(picker_toggle(&mut w, &mut chosen, PP_GUI_STATUS_USE, morrigan));
        assert!(
            w.interface.portraits_to_render.is_empty(),
            "a deselect renders no portrait"
        );
        assert!(picker_toggle(&mut w, &mut chosen, PP_GUI_STATUS_USE, leliana));
        assert_eq!(chosen, [hero, alistair, leliana]);
        assert_eq!(w.interface.portraits_to_render, [leliana]);
    }

    /// 0x007661ED: a chosen entry (state 1) deselected is available (2), and the call answers it changed.
    #[test]
    fn deselect_entry_0x007661b0_makes_a_chosen_entry_available() {
        let (mut w, _, [_, morrigan, _, _, _]) = scene();
        let (mut chosen, locked) = picker_start(&w);
        assert_eq!(picker_state(&w, &chosen, &locked, morrigan), 1);
        assert!(picker_toggle(&mut w, &mut chosen, PP_GUI_STATUS_USE, morrigan));
        assert_eq!(picker_state(&w, &chosen, &locked, morrigan), 2);
    }

    /// 0x0076626D: the entry's slot becomes free and the others keep their entries.
    #[test]
    fn deselect_entry_0x007661b0_frees_the_slot_and_moves_no_other() {
        let (mut w, hero, [alistair, morrigan, leliana, _, _]) = scene();
        let (mut chosen, _) = picker_start(&w);
        assert!(picker_toggle(&mut w, &mut chosen, PP_GUI_STATUS_USE, leliana));
        assert_eq!(chosen, [hero, alistair, morrigan, leliana]);
        assert!(picker_toggle(&mut w, &mut chosen, PP_GUI_STATUS_USE, morrigan));
        assert_eq!(chosen, [hero, alistair, PICKER_FREE, leliana]);
    }

    /// 0x00766284: the count drops by one, so with four chosen a deselect makes room and the next chosen takes the freed slot.
    #[test]
    fn deselect_entry_0x007661b0_makes_room_for_the_next_selection_in_its_slot() {
        let (mut w, hero, [alistair, morrigan, leliana, sten, _]) = scene();
        let (mut chosen, locked) = picker_start(&w);
        assert!(picker_toggle(&mut w, &mut chosen, PP_GUI_STATUS_USE, leliana));
        assert!(
            !picker_toggle(&mut w, &mut chosen, PP_GUI_STATUS_USE, sten),
            "four chosen"
        );
        assert!(handle_message_unselect_party_member_message(
            &w,
            &mut chosen,
            &locked,
            PP_GUI_STATUS_USE,
            2
        ));
        assert!(picker_toggle(&mut w, &mut chosen, PP_GUI_STATUS_USE, sten));
        assert_eq!(chosen, [hero, alistair, sten, leliana]);
        assert!(!chosen.contains(&morrigan));
    }

    /// The JNZ at 0x007661D2: a slot with no chosen entry (freed, or past the chosen) is left alone.
    #[test]
    fn deselect_entry_0x007661b0_leaves_a_slot_with_no_chosen_entry_alone() {
        let (w, hero, [alistair, morrigan, _, _, _]) = scene();
        let (mut chosen, locked) = picker_start(&w);
        assert!(handle_message_unselect_party_member_message(
            &w,
            &mut chosen,
            &locked,
            PP_GUI_STATUS_USE,
            2
        ));
        assert_eq!(chosen, [hero, alistair]);
        assert!(!handle_message_unselect_party_member_message(
            &w,
            &mut chosen,
            &locked,
            PP_GUI_STATUS_USE,
            2
        ));
        assert!(!handle_message_unselect_party_member_message(
            &w,
            &mut chosen,
            &locked,
            PP_GUI_STATUS_USE,
            3
        ));
        assert_eq!(chosen, [hero, alistair]);
        assert!(!chosen.contains(&morrigan));
    }

    /// DeselectEntry calls no `UpdatePortrait` (SelectEntry's, at 0x0076608A, has no twin here): a deselect, by the click or by
    /// a slot's unselect, renders no portrait, away from camp too.
    #[test]
    fn deselect_entry_0x007661b0_renders_no_portrait() {
        let (mut w, _, [alistair, morrigan, leliana, _, _]) = scene();
        assert!(!crate::game::party::membership::in_camp(&w));
        let (mut chosen, locked) = picker_start(&w);
        assert!(picker_toggle(&mut w, &mut chosen, PP_GUI_STATUS_USE, leliana));
        w.interface.portraits_to_render.clear();
        assert!(picker_toggle(&mut w, &mut chosen, PP_GUI_STATUS_USE, morrigan));
        assert!(handle_message_unselect_party_member_message(
            &w,
            &mut chosen,
            &locked,
            PP_GUI_STATUS_USE,
            3
        ));
        assert!(w.interface.portraits_to_render.is_empty());
        assert!(!chosen.contains(&leliana) && chosen.contains(&alistair));
    }

    /// 0x0076713E: while the status is not USE (2) nothing is deselected, a chosen follower's slot included.
    #[test]
    fn unselect_party_member_0x00767100_deselects_nothing_unless_the_status_is_use() {
        let (w, hero, [alistair, morrigan, _, _, _]) = scene();
        let (mut chosen, locked) = picker_start(&w);
        for status in [0, 1, 3] {
            assert!(!handle_message_unselect_party_member_message(
                &w,
                &mut chosen,
                &locked,
                status,
                2
            ));
        }
        assert_eq!(chosen, [hero, alistair, morrigan]);
    }

    /// 0x007671B1 to 0x007671D3: the entry in the message's slot, chosen and not the leader's, is deselected (DeselectEntry):
    /// its slot is freed and the slots after it do not move.
    #[test]
    fn unselect_party_member_0x00767100_deselects_the_chosen_entry_in_the_slot() {
        let (mut w, hero, [alistair, morrigan, leliana, _, _]) = scene();
        let (mut chosen, locked) = picker_start(&w);
        assert!(picker_toggle(&mut w, &mut chosen, PP_GUI_STATUS_USE, leliana));
        assert_eq!(chosen, [hero, alistair, morrigan, leliana]);
        assert!(handle_message_unselect_party_member_message(
            &w,
            &mut chosen,
            &locked,
            PP_GUI_STATUS_USE,
            2
        ));
        assert_eq!(chosen, [hero, alistair, PICKER_FREE, leliana]);
    }

    /// The loop at 0x00767150 finds no entry in a free slot or one past the chosen: nothing is deselected.
    #[test]
    fn unselect_party_member_0x00767100_deselects_nothing_in_an_empty_slot() {
        let (w, hero, [alistair, morrigan, _, _, _]) = scene();
        let (mut chosen, locked) = picker_start(&w);
        assert!(!handle_message_unselect_party_member_message(
            &w,
            &mut chosen,
            &locked,
            PP_GUI_STATUS_USE,
            3
        ));
        assert!(handle_message_unselect_party_member_message(
            &w,
            &mut chosen,
            &locked,
            PP_GUI_STATUS_USE,
            2
        ));
        assert!(!handle_message_unselect_party_member_message(
            &w,
            &mut chosen,
            &locked,
            PP_GUI_STATUS_USE,
            2
        ));
        assert_eq!(chosen, [hero, alistair]);
        assert!(!chosen.contains(&morrigan));
    }

    /// 0x007671BC: the party leader's entry (its +0x10, set from GetPartyLeader) is never deselected; the hero is not
    /// spared by being the hero when another leads.
    #[test]
    fn unselect_party_member_0x00767100_spares_the_leader_not_the_hero() {
        let (mut w, hero, [alistair, morrigan, _, _, _]) = scene();
        // The hero leads: its slot deselects nothing.
        let (mut chosen, locked) = picker_start(&w);
        assert!(!handle_message_unselect_party_member_message(
            &w,
            &mut chosen,
            &locked,
            PP_GUI_STATUS_USE,
            0
        ));
        assert_eq!(chosen[0], hero);
        // Morrigan leads: her slot deselects nothing, the hero's does.
        w.party_state.leader = morrigan;
        let mut chosen = vec![hero, alistair, morrigan];
        let locked = [alistair];
        assert!(!handle_message_unselect_party_member_message(
            &w,
            &mut chosen,
            &locked,
            PP_GUI_STATUS_USE,
            2
        ));
        assert!(handle_message_unselect_party_member_message(
            &w,
            &mut chosen,
            &locked,
            PP_GUI_STATUS_USE,
            0
        ));
        assert_eq!(chosen, [PICKER_FREE, alistair, morrigan]);
    }

    /// 0x007671C2: a locked entry (state 7, not 1) is never deselected.
    #[test]
    fn unselect_party_member_0x00767100_spares_a_locked_entry() {
        let (w, hero, [alistair, morrigan, _, _, _]) = scene();
        let (mut chosen, locked) = picker_start(&w);
        assert!(locked.contains(&alistair));
        assert!(!handle_message_unselect_party_member_message(
            &w,
            &mut chosen,
            &locked,
            PP_GUI_STATUS_USE,
            1
        ));
        assert_eq!(chosen, [hero, alistair, morrigan]);
    }

    /// DeselectEntry writes only the picker's copy (+8): the follower's own state is unchanged and no portrait is rendered.
    #[test]
    fn unselect_party_member_0x00767100_changes_only_the_pickers_choice() {
        let (mut w, _, [_, morrigan, _, _, _]) = scene();
        let (mut chosen, locked) = picker_start(&w);
        w.interface.portraits_to_render.clear();
        assert!(handle_message_unselect_party_member_message(
            &w,
            &mut chosen,
            &locked,
            PP_GUI_STATUS_USE,
            2
        ));
        assert_eq!(crate::game::party::membership::follower_state(&w, morrigan), ACTIVE);
        assert!(w.interface.portraits_to_render.is_empty());
    }

    /// Remove All (0x00767230) runs this handler for slots 0 to 3: the hero (the leader) and the locked stay, and the
    /// three slots that deselect nothing are the clicks.
    #[test]
    fn clear_party_picker_0x00767230_runs_the_unselect_for_each_slot() {
        let (w, hero, [alistair, _, _, _, _]) = scene();
        let (mut chosen, locked) = picker_start(&w);
        assert_eq!(picker_clear(&w, &mut chosen, &locked, PP_GUI_STATUS_USE), 3);
        assert_eq!(chosen, [hero, alistair]);
    }

    /// 0x00767284 for each slot: a free slot is unselected too, deselects nothing and is counted as a Click.
    #[test]
    fn clear_party_picker_0x00767230_counts_a_free_slot_as_a_click() {
        let (w, hero, [alistair, morrigan, _, _, _]) = scene();
        let (_, locked) = picker_start(&w);
        let mut chosen = vec![hero, alistair, PICKER_FREE, morrigan];
        // The hero's, Alistair's and the free slot click; Morrigan's deselects.
        assert_eq!(picker_clear(&w, &mut chosen, &locked, PP_GUI_STATUS_USE), 3);
        assert_eq!(chosen, [hero, alistair]);
    }

    /// The loop's slots are the entries' own (+0x24), not their places after a deselect: with four chosen, both
    /// followers in slots 2 and 3 are deselected, the later after the earlier is freed.
    #[test]
    fn clear_party_picker_0x00767230_unselects_each_later_slot_after_a_deselect() {
        let (mut w, hero, [alistair, morrigan, leliana, _, _]) = scene();
        let (mut chosen, locked) = picker_start(&w);
        assert!(picker_toggle(&mut w, &mut chosen, PP_GUI_STATUS_USE, leliana));
        assert_eq!(chosen, [hero, alistair, morrigan, leliana]);
        assert_eq!(picker_clear(&w, &mut chosen, &locked, PP_GUI_STATUS_USE), 2);
        assert_eq!(chosen, [hero, alistair]);
    }

    fn tags(t: &[&str]) -> Vec<String> {
        t.iter().map(|t| (*t).to_owned()).collect()
    }

    /// 0x00766E64 and 0x00766EB0: an entry left available has its follower set AVAILABLE and DROPPED queued with it as object 0.
    #[test]
    fn apply_party_changes_0x00766c10_drops_an_entry_left_available() {
        let (mut w, hero, [alistair, morrigan, _, _, _]) = scene();
        let (mut chosen, _) = picker_start(&w);
        assert!(picker_toggle(&mut w, &mut chosen, PP_GUI_STATUS_USE, morrigan));
        assert_eq!(crate::game::party::membership::follower_state(&w, morrigan), ACTIVE);
        let offered = picker_offered(&w, &tags(&["morrigan"]));
        picker_submit(&mut w, &offered, &chosen);
        assert_eq!(crate::game::party::membership::follower_state(&w, morrigan), AVAILABLE);
        assert_eq!(
            events(&mut w),
            [
                (PARTYMEMBER_DROPPED, vec![morrigan]),
                (PARTYMEMBER_ADDED, vec![hero]),
                (PARTYPICKER_CLOSED, vec![]),
            ]
        );
        assert_eq!(chosen, [hero, alistair]);
    }

    /// 0x00766F2B: each chosen entry, the hero too, has ADDED with it as object 0, and its follower state is not changed.
    #[test]
    fn apply_party_changes_0x00766c10_adds_each_chosen_entry_without_setting_its_state() {
        let (mut w, hero, [_, morrigan, leliana, _, _]) = scene();
        let (mut chosen, _) = picker_start(&w);
        assert!(picker_toggle(&mut w, &mut chosen, PP_GUI_STATUS_USE, leliana));
        let offered = picker_offered(&w, &tags(&["morrigan", "leliana"]));
        picker_submit(&mut w, &offered, &chosen);
        assert_eq!(crate::game::party::membership::follower_state(&w, leliana), AVAILABLE);
        assert_eq!(crate::game::party::membership::follower_state(&w, morrigan), ACTIVE);
        assert_eq!(
            events(&mut w),
            [
                (PARTYMEMBER_ADDED, vec![hero]),
                (PARTYMEMBER_ADDED, vec![morrigan]),
                (PARTYMEMBER_ADDED, vec![leliana]),
                (PARTYPICKER_CLOSED, vec![]),
            ]
        );
    }

    /// The slot array at 0x00766F35 and the loop at 0x00766FBD: the ADDED go in slot order whatever the entries' order, and a
    /// free slot queues nothing.
    #[test]
    fn apply_party_changes_0x00766c10_adds_in_slot_order_skipping_a_free_slot() {
        let order = tags(&["leliana", "sten", "morrigan"]);
        let added = |w: &mut World| -> Vec<(i32, Vec<u32>)> {
            events(w).into_iter().filter(|e| e.0 == PARTYMEMBER_ADDED).collect()
        };
        // Slots [hero, alistair, sten, leliana], though the entries list Leliana before Sten.
        let (mut w, hero, [_, morrigan, leliana, sten, _]) = scene();
        let (mut chosen, _) = picker_start(&w);
        assert!(picker_toggle(&mut w, &mut chosen, PP_GUI_STATUS_USE, leliana));
        assert!(picker_toggle(&mut w, &mut chosen, PP_GUI_STATUS_USE, morrigan));
        assert!(picker_toggle(&mut w, &mut chosen, PP_GUI_STATUS_USE, sten));
        assert_eq!(chosen[2..], [sten, leliana]);
        let offered = picker_offered(&w, &order);
        picker_submit(&mut w, &offered, &chosen);
        assert_eq!(
            added(&mut w),
            [
                (PARTYMEMBER_ADDED, vec![hero]),
                (PARTYMEMBER_ADDED, vec![sten]),
                (PARTYMEMBER_ADDED, vec![leliana]),
            ]
        );

        // Slot 2 free: [hero, alistair, free, leliana] adds the hero and Leliana alone.
        let (mut w, hero, [_, morrigan, leliana, _, _]) = scene();
        let (mut chosen, _) = picker_start(&w);
        assert!(picker_toggle(&mut w, &mut chosen, PP_GUI_STATUS_USE, leliana));
        assert!(picker_toggle(&mut w, &mut chosen, PP_GUI_STATUS_USE, morrigan));
        assert_eq!(chosen[2], PICKER_FREE);
        let offered = picker_offered(&w, &order);
        picker_submit(&mut w, &offered, &chosen);
        assert_eq!(
            added(&mut w),
            [(PARTYMEMBER_ADDED, vec![hero]), (PARTYMEMBER_ADDED, vec![leliana])]
        );
    }

    /// DROPPED are queued during the walk, in the entries' order, and the ADDED only after it: every DROPPED comes first.
    #[test]
    fn apply_party_changes_0x00766c10_drops_in_entry_order_before_any_add() {
        let (mut w, hero, [_, morrigan, leliana, sten, _]) = scene();
        let (mut chosen, _) = picker_start(&w);
        assert!(picker_toggle(&mut w, &mut chosen, PP_GUI_STATUS_USE, morrigan));
        let offered = picker_offered(&w, &tags(&["sten", "leliana", "morrigan"]));
        assert_eq!(offered, [sten, leliana, morrigan]);
        picker_submit(&mut w, &offered, &chosen);
        assert_eq!(
            events(&mut w),
            [
                (PARTYMEMBER_DROPPED, vec![sten]),
                (PARTYMEMBER_DROPPED, vec![leliana]),
                (PARTYMEMBER_DROPPED, vec![morrigan]),
                (PARTYMEMBER_ADDED, vec![hero]),
                (PARTYPICKER_CLOSED, vec![]),
            ]
        );
    }

    /// 0x00767014: PARTYPICKER_CLOSED last, with no object, also where nothing is dropped or added.
    #[test]
    fn apply_party_changes_0x00766c10_closes_last_even_with_nothing_to_change() {
        let (mut w, _, _) = scene();
        picker_submit(&mut w, &[], &[]);
        assert_eq!(events(&mut w), [(PARTYPICKER_CLOSED, vec![])]);
    }

    /// The JNZ at 0x00766E20: an entry in another state (locked 7, 3, 5) raises nothing and keeps its follower state.
    #[test]
    fn apply_party_changes_0x00766c10_leaves_other_states_alone() {
        let (mut w, hero, [alistair, morrigan, _, _, jowan]) = scene();
        let suspended = follower(&mut w, "zevran", 5);
        let (chosen, _) = picker_start(&w);
        assert_eq!(chosen, [hero, alistair, morrigan]);
        let offered = picker_offered(&w, &tags(&["alistair", "jowan", "zevran", "morrigan"]));
        picker_submit(&mut w, &offered, &chosen);
        assert_eq!(
            crate::game::party::membership::follower_state(&w, alistair),
            LOCKED_ACTIVE
        );
        assert_eq!(crate::game::party::membership::follower_state(&w, jowan), 3);
        assert_eq!(crate::game::party::membership::follower_state(&w, suspended), 5);
        assert_eq!(
            events(&mut w),
            [
                (PARTYMEMBER_ADDED, vec![hero]),
                (PARTYMEMBER_ADDED, vec![morrigan]),
                (PARTYPICKER_CLOSED, vec![]),
            ]
        );
    }

    /// `AddEventDeltaTime(0, 0, module, module, 10, event)` (0x00766EC7, 0x00766FDA, 0x00767033): every event the module's,
    /// creator and target, queued due now and not run inside the call.
    #[test]
    fn apply_party_changes_0x00766c10_queues_the_modules_events_due_now() {
        let (mut w, _, [_, morrigan, _, _, _]) = scene();
        let (mut chosen, _) = picker_start(&w);
        assert!(picker_toggle(&mut w, &mut chosen, PP_GUI_STATUS_USE, morrigan));
        let offered = picker_offered(&w, &tags(&["morrigan"]));
        picker_submit(&mut w, &offered, &chosen);
        let module = w.module();
        let now = w.now;
        let queued = w.pending_events();
        assert_eq!(queued.len(), 3);
        for (_, q) in queued {
            assert_eq!((q.event.creator, q.event.target), (module, module));
            assert_eq!(q.at, now);
        }
    }

    #[test]
    fn accept_drops_then_adds_in_slot_order_then_closes() {
        let (mut w, hero, [alistair, morrigan, leliana, sten, _]) = scene();
        let (mut chosen, _) = picker_start(&w);
        picker_toggle(&mut w, &mut chosen, 2, morrigan);
        picker_toggle(&mut w, &mut chosen, 2, leliana);
        assert_eq!(chosen, [hero, alistair, leliana]);
        let order: Vec<String> = ["alistair", "morrigan", "leliana", "sten", "jowan"]
            .iter()
            .map(|t| (*t).to_owned())
            .collect();
        let offered = picker_offered(&w, &order);
        picker_submit(&mut w, &offered, &chosen);
        // The picked are left to the scripts (Leliana stays AVAILABLE until 66's plot script); the dropped are AVAILABLE.
        assert_eq!(crate::game::party::membership::follower_state(&w, leliana), AVAILABLE);
        assert_eq!(crate::game::party::membership::follower_state(&w, morrigan), AVAILABLE);
        assert_eq!(
            crate::game::party::membership::follower_state(&w, alistair),
            LOCKED_ACTIVE
        );
        // DROPPED for every entry in state 2 (Morrigan, Sten), ADDED for the hero and Leliana (the locked raise nothing),
        // then CLOSED.
        assert_eq!(
            events(&mut w),
            [
                (PARTYMEMBER_DROPPED, vec![morrigan]),
                (PARTYMEMBER_DROPPED, vec![sten]),
                (PARTYMEMBER_ADDED, vec![hero]),
                (PARTYMEMBER_ADDED, vec![leliana]),
                (PARTYPICKER_CLOSED, vec![]),
            ]
        );
        let module = w.module();
        assert!(
            w.pending_events()
                .iter()
                .all(|(to, q)| *to == module && q.event.creator == module)
        );
    }

    #[test]
    fn a_popup_answer_is_an_event_for_the_module_from_the_controlled_creature() {
        let (w, hero, _) = scene();
        let owner = w.module();
        let e = popup_result(&w, owner, 1, 2, "Barkspawn").expect("a module");
        assert_eq!((e.kind, e.target, e.creator), (POPUP_RESULT, w.module(), hero));
        assert_eq!(
            (e.objects, e.ints, e.strings),
            (vec![owner], vec![1, 2], vec!["Barkspawn".to_owned()])
        );
    }

    /// Manual (0) and quick (2) saves are refused in the modes that turn the proxy's flag off (combat, a conversation, a
    /// cutscene, the death screen, a movie, loading), and allowed again on re-entering explore (0x006D1C60, 0x00694AE0); an
    /// autosave (1) is refused by none of them and the post-campaign save (3) by nothing.
    #[test]
    fn no_manual_or_quick_save_is_taken_in_combat_a_conversation_or_a_cutscene() {
        let mut w = World::default();
        for kind in [0, 1, 2, 3] {
            assert!(save_allowed(&w, kind), "explore, kind {kind}");
        }
        for mode in [
            GameMode::Combat,
            GameMode::Dialog,
            GameMode::Cutscene,
            GameMode::Dead,
            GameMode::Movie,
        ] {
            w.switch_mode_at_once(GameMode::Explore, true);
            w.switch_mode_at_once(mode, true);
            assert_eq!(w.game_mode_controller.mode(), mode);
            assert!(!save_allowed(&w, 0) && !save_allowed(&w, 2), "{mode:?}");
            assert!(save_allowed(&w, 1) && save_allowed(&w, 3), "{mode:?}");
            // The click comes first, past the controller's gate alone: a manual save refused here is still heard.
            w.interface.sounds.clear();
            assert_eq!(handle_message_save_game_message(&mut w, SAVE_KIND_MANUAL, -1, 1), None);
            assert_eq!(handle_message_save_game_message(&mut w, SAVE_KIND_AUTO, -1, 1), Some(1));
            assert_eq!(
                w.interface.sounds,
                [crate::gui::sound::SoundRequest::Gui {
                    row: MANUAL_SAVE_CLICK,
                    column: "Click"
                }],
                "{mode:?}: the manual save clicks, the autosave does not"
            );
        }
    }

    /// The full-screen screen's mode writes neither byte: it keeps what the mode under it set, so a menu opened in combat
    /// stays refused and one opened in explore stays allowed. Training mode turns the attribute off (0x006CB6F0).
    #[test]
    fn a_screen_keeps_the_saving_flag_of_the_mode_under_it_and_training_turns_it_off() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Gui, true);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Gui);
        assert!(saving_enabled(&w));
        w.leave_gui_mode();
        w.switch_mode_at_once(GameMode::Combat, true);
        w.switch_mode_at_once(GameMode::Gui, true);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Gui);
        assert!(!saving_enabled(&w));
        w.leave_gui_mode();
        w.switch_mode_at_once(GameMode::Explore, true);
        assert!(saving_enabled(&w));
        w.interface.training_mode = 3;
        assert!(!saving_enabled(&w) && !save_allowed(&w, 0) && save_allowed(&w, 1));
    }

    /// With no training session, `PublishSavingEnabled` (0x006CB6F0) copies the +0x58 flag into the attribute as it is:
    /// on when set, off when clear (0x006CB6FA-0x006CB701).
    #[test]
    fn publish_saving_enabled_0x006cb6f0_copies_the_flag_outside_training() {
        let mut w = World::default();
        w.interface.training_mode = 0;
        w.interface.saving_flag = true;
        assert!(saving_enabled(&w));
        w.interface.saving_flag = false;
        assert!(!saving_enabled(&w));
    }

    /// Any session at the tutorial control's +0x88 writes 0 over the flag (0x006CB727-0x006CB739), so the attribute is off
    /// with the flag set; with the flag clear it stays off.
    #[test]
    fn publish_saving_enabled_0x006cb6f0_any_training_session_turns_it_off() {
        let mut w = World::default();
        for mode in [1, 3, 32] {
            w.interface.training_mode = mode;
            w.interface.saving_flag = true;
            assert!(!saving_enabled(&w), "session {mode}");
            w.interface.saving_flag = false;
            assert!(!saving_enabled(&w), "session {mode}");
        }
    }

    /// A conversation plays unpaused and a game that was paused when it began is paused again when it ends
    /// (`GameModeDialog::Enter` 0x0068FE40 keeps the pause and unpauses, `Leave` 0x006910D0 pauses again): a game that was
    /// running is left running.
    #[test]
    fn a_conversation_unpauses_the_game_and_gives_the_pause_back() {
        let mut p = DialogPause::default();
        assert_eq!(p.step(GameMode::Explore, true), None);
        assert_eq!(p.step(GameMode::Dialog, true), Some(false));
        assert_eq!(p.step(GameMode::Dialog, false), None);
        assert_eq!(p.step(GameMode::Explore, false), Some(true));
        assert_eq!(p.step(GameMode::Dialog, false), None);
        assert_eq!(p.step(GameMode::Explore, false), None);
    }

    /// Resume does nothing behind a shut controller gate or on the save screen (`HandleMessage_ResumeGameMessage` 0x006D15E0).
    #[test]
    fn resume_needs_the_controllers_gate_and_not_the_save_screen() {
        let mut w = World::default();
        assert!(resume_game_allowed(&w, 0) && resume_game_allowed(&w, 2));
        assert!(!resume_game_allowed(&w, 1));
        w.switch_mode_at_once(GameMode::Loading, true);
        w.interface.loading_kind = 3;
        assert!(!resume_game_allowed(&w, 2));
    }

    /// A proxy view in `mode` whose hero list is `heroes` (folders), the hero `chosen` and one stale save listed.
    fn resume_view(mode: i32, heroes: &[&str], chosen: &str) -> crate::gui::views::SaveView {
        crate::gui::views::SaveView {
            mode,
            hero: chosen.into(),
            heroes: heroes
                .iter()
                .map(|f| crate::gui::views::HeroEntry {
                    folder: (*f).into(),
                    ..Default::default()
                })
                .collect(),
            files: vec![save_listed("stale")],
            ..Default::default()
        }
    }

    fn save_listed(load: &str) -> crate::gui::views::SaveEntry {
        crate::gui::views::SaveEntry {
            load: load.into(),
            ..Default::default()
        }
    }

    /// `handle_message_resume_game_message` with the listing giving `listed` for the hero chosen (and recording that hero),
    /// the last game played `last` and the files in `opens` the only ones that open: the path loaded and the hero listed.
    fn resume(
        w: &World,
        view: &mut crate::gui::views::SaveView,
        party_hero: Option<&str>,
        listed: &[&str],
        last: Option<&str>,
        opens: &[&str],
    ) -> (Option<String>, Option<String>) {
        let mut listed_for = None;
        let load = handle_message_resume_game_message(
            w,
            view,
            party_hero.map(|folder| crate::gui::views::PartyHero {
                folder: folder.into(),
                name: folder.into(),
            }),
            |s| {
                listed_for = Some(s.hero.clone());
                s.files = listed.iter().map(|l| save_listed(l)).collect();
            },
            || last.map(str::to_owned),
            |p| opens.contains(&p),
        );
        (load, listed_for)
    }

    /// 0x006D1618: behind a shut controller gate (`CanSaveOrLoad` 0x006CB740) no hero is chosen, nothing is listed and
    /// nothing is loaded.
    #[test]
    fn resume_0x006d15e0_does_nothing_behind_a_shut_gate() {
        let mut w = World::default();
        w.begin_loading(crate::gui::mode_effects::LoadKind::Save as i32);
        let mut view = resume_view(crate::gui::panels::saves::MODE_LOAD, &["a"], "b");
        let (load, listed) = resume(&w, &mut view, Some("p"), &["x"], Some("x"), &["x"]);
        assert_eq!((load, listed), (None, None));
        assert_eq!(view.hero, "b");
        assert_eq!(view.files[0].load, "stale");
    }

    /// 0x006D1628: in the save screen's mode (1) nothing is done: the hero and the list stay, nothing is loaded.
    #[test]
    fn resume_0x006d15e0_does_nothing_in_the_save_mode() {
        let w = World::default();
        let mut view = resume_view(crate::gui::panels::saves::MODE_SAVE, &["a"], "b");
        let (load, listed) = resume(&w, &mut view, Some("p"), &["x"], Some("x"), &["x"]);
        assert_eq!((load, listed), (None, None));
        assert_eq!(view.hero, "b");
        assert_eq!(view.files[0].load, "stale");
    }

    /// `ChooseHeroAndRefreshSaves` (0x006D15D0 at 0x006D162C) in the modes 0 and 2: the party's hero where there is one, else
    /// the hero list's first, and that hero's saves become the proxy's own list.
    #[test]
    fn resume_0x006d15e0_chooses_the_hero_and_lists_its_saves_into_the_proxy() {
        let w = World::default();
        for mode in [
            crate::gui::panels::saves::MODE_NONE,
            crate::gui::panels::saves::MODE_LOAD,
        ] {
            let mut view = resume_view(mode, &["first", "second"], "old");
            let (_, listed) = resume(&w, &mut view, Some("party"), &["s1", "s2"], None, &[]);
            assert_eq!(listed.as_deref(), Some("party"), "mode {mode}");
            assert_eq!(view.hero, "party");
            let files: Vec<_> = view.files.iter().map(|e| e.load.as_str()).collect();
            assert_eq!(files, ["s1", "s2"]);

            let mut view = resume_view(mode, &["first", "second"], "old");
            let (_, listed) = resume(&w, &mut view, None, &["s1"], None, &[]);
            assert_eq!(listed.as_deref(), Some("first"), "mode {mode}");
            assert_eq!(view.hero, "first");
        }
    }

    /// The JZs at 0x006D1641 and 0x006D164B: with the chosen hero's list empty nothing is loaded, even where the last game
    /// played opens.
    #[test]
    fn resume_0x006d15e0_loads_nothing_with_no_save_listed() {
        let w = World::default();
        let mut view = resume_view(crate::gui::panels::saves::MODE_LOAD, &["a"], "");
        let (load, listed) = resume(&w, &mut view, None, &[], Some("last"), &["last"]);
        assert_eq!(listed.as_deref(), Some("a"));
        assert_eq!(load, None);
        assert!(view.files.is_empty());
    }

    /// `FindResumePath` (0x006CC8C0, CanOpenForRead at 0x006CC90E): with a save listed, the last game played is loaded where it
    /// opens, though it is not in the list (another character's).
    #[test]
    fn resume_0x006d15e0_loads_the_last_game_played_where_it_opens() {
        let w = World::default();
        let mut view = resume_view(crate::gui::panels::saves::MODE_LOAD, &["a"], "");
        let (load, _) = resume(
            &w,
            &mut view,
            None,
            &["head", "older"],
            Some("other/3"),
            &["other/3", "head"],
        );
        assert_eq!(load.as_deref(), Some("other/3"));
    }

    /// 0x006CC9DF: the last game played missing or not opening, the list's head is loaded where it opens; not a later entry.
    #[test]
    fn resume_0x006d15e0_falls_back_to_the_lists_head() {
        let w = World::default();
        for last in [None, Some("gone")] {
            let mut view = resume_view(crate::gui::panels::saves::MODE_LOAD, &["a"], "");
            let (load, _) = resume(&w, &mut view, None, &["head", "older"], last, &["head", "older"]);
            assert_eq!(load.as_deref(), Some("head"), "last {last:?}");
        }
    }

    /// The JZ at 0x006D166C: neither the last game played nor the head opening, nothing is loaded, though a later save would.
    #[test]
    fn resume_0x006d15e0_loads_nothing_where_neither_opens() {
        let w = World::default();
        let mut view = resume_view(crate::gui::panels::saves::MODE_LOAD, &["a"], "");
        let (load, _) = resume(&w, &mut view, None, &["head", "older"], Some("gone"), &["older"]);
        assert_eq!(load, None);
    }

    /// A view of the chosen hero `hero` whose listed saves load as `loads`, newest first.
    fn listed(hero: &str, loads: &[&str]) -> crate::gui::views::SaveView {
        crate::gui::views::SaveView {
            hero: hero.into(),
            files: loads
                .iter()
                .map(|l| crate::gui::views::SaveEntry {
                    load: (*l).into(),
                    hero: hero.into(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    /// `find_resume_path` run with the last game played `last` and the files that open `opens`: the path given and every
    /// path the file test (`CanOpenForRead` 0x006CB910) was asked about, in order.
    fn find(view: &crate::gui::views::SaveView, last: Option<&str>, opens: &[&str]) -> (Option<String>, Vec<String>) {
        let asked = std::cell::RefCell::new(Vec::new());
        let path = find_resume_path(
            view,
            || last.map(str::to_owned),
            |p| {
                asked.borrow_mut().push(p.to_owned());
                opens.contains(&p)
            },
        );
        (path, asked.into_inner())
    }

    /// 0x006CC90E, JNZ 0x006CC917: the last game played opening is given, and the list is not consulted, though its head
    /// opens too.
    #[test]
    fn find_resume_path_0x006cc8c0_the_last_game_played_that_opens_wins_without_testing_the_list() {
        let view = listed("a", &["a/1", "a/2"]);
        let (path, asked) = find(&view, Some("a/2"), &["a/1", "a/2"]);
        assert_eq!(path.as_deref(), Some("a/2"));
        assert_eq!(asked, ["a/2"]);
    }

    /// 0x006CC8F8-0x006CC917 read no hero: the last game played is given whatever character's it is.
    #[test]
    fn find_resume_path_0x006cc8c0_takes_the_last_game_played_of_another_character() {
        let view = listed("a", &["a/1"]);
        let (path, _) = find(&view, Some("b/7"), &["a/1", "b/7"]);
        assert_eq!(path.as_deref(), Some("b/7"));
    }

    /// 0x006CC9DF: no last game played, or one that does not open, gives the list's head where it opens.
    #[test]
    fn find_resume_path_0x006cc8c0_falls_back_to_the_head_that_opens() {
        let view = listed("a", &["a/1", "a/2"]);
        let (path, asked) = find(&view, None, &["a/1", "a/2"]);
        assert_eq!(path.as_deref(), Some("a/1"));
        assert_eq!(asked, ["a/1"]);
        let (path, asked) = find(&view, Some("gone"), &["a/1", "a/2"]);
        assert_eq!(path.as_deref(), Some("a/1"));
        assert_eq!(asked, ["gone", "a/1"]);
    }

    /// 0x006CC9DF's result is returned: the head not opening gives nothing, and no later save is tried though it opens.
    #[test]
    fn find_resume_path_0x006cc8c0_tries_only_the_head() {
        let view = listed("a", &["a/1", "a/2"]);
        let (path, asked) = find(&view, Some("gone"), &["a/2"]);
        assert_eq!(path, None);
        assert_eq!(asked, ["gone", "a/1"]);
    }

    /// 0x006CC92F, 0x006CC93D: an empty list gives nothing where the last game played fails, testing no other file; the
    /// last game played that opens is still given.
    #[test]
    fn find_resume_path_0x006cc8c0_gives_none_for_an_empty_list() {
        let view = crate::gui::views::SaveView::default();
        let (path, asked) = find(&view, Some("gone"), &[]);
        assert_eq!(path, None);
        assert_eq!(asked, ["gone"]);
        let (path, asked) = find(&view, None, &[]);
        assert_eq!(path, None);
        assert!(asked.is_empty());
        assert_eq!(find(&view, Some("x"), &["x"]).0.as_deref(), Some("x"));
    }

    /// A load is carried out only inside the kind's slots and with the controller's gate open, with the click and the hero
    /// chosen again unless the screen is the load screen (`HandleMessage_LoadGameMessage` 0x006D1E60); quick -1 is Resume.
    #[test]
    fn a_load_message_outside_its_kinds_slots_or_behind_a_shut_gate_does_nothing() {
        let mut w = World::default();
        let m = |w: &World, mode, slot, kind| load_game_message(w, mode, slot, kind);
        assert_eq!(m(&w, 2, 500, 0).ask, LoadGameAsk::Slot(500, 0));
        assert_eq!(m(&w, 2, 501, 0).ask, LoadGameAsk::Nothing);
        assert_eq!(m(&w, 2, 4, 1).ask, LoadGameAsk::Slot(4, 1));
        assert_eq!(m(&w, 2, 5, 1).ask, LoadGameAsk::Nothing);
        assert_eq!(m(&w, 2, -1, 2).ask, LoadGameAsk::Resume);
        assert_eq!(m(&w, 2, 2, 2).ask, LoadGameAsk::Nothing);
        assert_eq!(m(&w, 2, -1, 0).ask, LoadGameAsk::Nothing);
        assert_eq!(m(&w, 2, 0, 9).ask, LoadGameAsk::Nothing);
        assert!(m(&w, 1, 3, 0).choose_hero && !m(&w, 2, 3, 0).choose_hero);
        w.switch_mode_at_once(GameMode::Loading, true);
        w.interface.loading_kind = 2;
        let shut = m(&w, 2, 3, 0);
        assert!(!shut.click && shut.ask == LoadGameAsk::Nothing);
    }

    /// No save while a switch to loading waits or a save is under way, whatever the kind (0x006CB740), except kind 3.
    #[test]
    fn nothing_but_the_post_campaign_save_is_taken_while_loading_a_save() {
        let mut w = World::default();
        w.begin_loading(3);
        assert!(!save_allowed(&w, 0) && !save_allowed(&w, 1) && !save_allowed(&w, 2));
        assert!(save_allowed(&w, 3));
    }

    fn clicks(w: &World) -> Vec<i32> {
        w.interface
            .sounds
            .iter()
            .filter_map(|s| match s {
                crate::gui::sound::SoundRequest::Gui { row, column: "Click" } => Some(*row),
                _ => None,
            })
            .collect()
    }

    /// 0x006D1C9C / 0x006D1CA1: a shut gate (a save under way) leaves kinds 0 to 2 with no save and no click.
    #[test]
    fn handle_message_save_game_message_0x006d1c60_shut_gate_does_nothing_for_kinds_0_to_2() {
        let mut w = World::default();
        w.begin_loading(3);
        for kind in [SAVE_KIND_MANUAL, SAVE_KIND_AUTO, SAVE_KIND_QUICK] {
            assert_eq!(
                handle_message_save_game_message(&mut w, kind, 1, 1),
                None,
                "kind {kind}"
            );
        }
        assert!(clicks(&w).is_empty());
    }

    /// `CMP EBX, 3` at 0x006D1C9E: the post-campaign save passes a shut gate and is begun at slot 1.
    #[test]
    fn handle_message_save_game_message_0x006d1c60_post_campaign_save_skips_the_gate() {
        let mut w = World::default();
        w.begin_loading(3);
        let got = handle_message_save_game_message(&mut w, SAVE_KIND_POST_CAMPAIGN, -1, SINGLE_SAVE_SLOT);
        assert_eq!(got, Some(SINGLE_SAVE_SLOT));
        assert!(clicks(&w).is_empty());
    }

    /// 0x006D1CCD: the manual save's click comes before its tests: heard for a refused slot and with saving off.
    #[test]
    fn handle_message_save_game_message_0x006d1c60_manual_save_clicks_before_its_tests() {
        let mut w = World::default();
        assert_eq!(handle_message_save_game_message(&mut w, SAVE_KIND_MANUAL, -1, -1), None);
        w.switch_mode_at_once(GameMode::Explore, true);
        w.switch_mode_at_once(GameMode::Combat, true);
        assert_eq!(handle_message_save_game_message(&mut w, SAVE_KIND_MANUAL, 3, 1), None);
        assert_eq!(clicks(&w), [MANUAL_SAVE_CLICK, MANUAL_SAVE_CLICK]);
    }

    /// 0x006D1D62: the quick save's click comes before its tests; the autosave and the post-campaign save play none.
    #[test]
    fn handle_message_save_game_message_0x006d1c60_quick_save_clicks_and_others_do_not() {
        let mut w = World::default();
        assert_eq!(handle_message_save_game_message(&mut w, SAVE_KIND_QUICK, -1, -1), None);
        assert_eq!(clicks(&w), [QUICK_SAVE_CLICK]);
        w.interface.sounds.clear();
        handle_message_save_game_message(&mut w, SAVE_KIND_AUTO, -1, 2);
        handle_message_save_game_message(&mut w, SAVE_KIND_POST_CAMPAIGN, -1, 1);
        assert!(clicks(&w).is_empty());
    }

    /// `JGE` at 0x006D1CF6: the message's slot from 0 up is used as given; a negative one takes the open slot (+0x6C).
    #[test]
    fn handle_message_save_game_message_0x006d1c60_manual_slot_or_the_open_slot() {
        let mut w = World::default();
        assert_eq!(
            handle_message_save_game_message(&mut w, SAVE_KIND_MANUAL, 7, 3),
            Some(7)
        );
        assert_eq!(
            handle_message_save_game_message(&mut w, SAVE_KIND_MANUAL, 0, 3),
            Some(0)
        );
        assert_eq!(
            handle_message_save_game_message(&mut w, SAVE_KIND_MANUAL, -1, 3),
            Some(3)
        );
    }

    /// `CMP EBP, 0x1F4; JA` at 0x006D1D02, unsigned: 0 to 500 pass, 501 and a negative open slot do not.
    #[test]
    fn handle_message_save_game_message_0x006d1c60_manual_slot_up_to_500_unsigned() {
        let mut w = World::default();
        let max = MANUAL_SAVE_SLOT_MAX as i32;
        assert_eq!(
            handle_message_save_game_message(&mut w, SAVE_KIND_MANUAL, max, 1),
            Some(max)
        );
        assert_eq!(
            handle_message_save_game_message(&mut w, SAVE_KIND_MANUAL, max + 1, 1),
            None
        );
        assert_eq!(
            handle_message_save_game_message(&mut w, SAVE_KIND_MANUAL, -1, 0),
            Some(0)
        );
        assert_eq!(handle_message_save_game_message(&mut w, SAVE_KIND_MANUAL, -1, -1), None);
    }

    /// 0x006D1D11: the manual and quick saves need SavingEnabled (+0x5C); combat and training turn it off.
    #[test]
    fn handle_message_save_game_message_0x006d1c60_manual_and_quick_need_saving_enabled() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Explore, true);
        w.switch_mode_at_once(GameMode::Combat, true);
        assert_eq!(handle_message_save_game_message(&mut w, SAVE_KIND_MANUAL, 1, 1), None);
        assert_eq!(handle_message_save_game_message(&mut w, SAVE_KIND_QUICK, -1, 1), None);
        let mut w = World::default();
        w.interface.training_mode = 3;
        assert_eq!(handle_message_save_game_message(&mut w, SAVE_KIND_MANUAL, 1, 1), None);
        w.interface.training_mode = 0;
        assert_eq!(
            handle_message_save_game_message(&mut w, SAVE_KIND_MANUAL, 1, 1),
            Some(1)
        );
        assert_eq!(
            handle_message_save_game_message(&mut w, SAVE_KIND_QUICK, -1, 1),
            Some(1)
        );
    }

    /// 0x006D1D38, 0x006D1D41: the autosave takes +0x7C, 1 to 4, whatever SavingEnabled says.
    #[test]
    fn handle_message_save_game_message_0x006d1c60_autosave_slot_1_to_4() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Explore, true);
        w.switch_mode_at_once(GameMode::Combat, true);
        for slot in 1..=crate::gui::panels::saves::AUTOSAVE_SLOTS as i32 {
            assert_eq!(
                handle_message_save_game_message(&mut w, SAVE_KIND_AUTO, -1, slot),
                Some(slot)
            );
        }
        assert_eq!(handle_message_save_game_message(&mut w, SAVE_KIND_AUTO, -1, 0), None);
        assert_eq!(handle_message_save_game_message(&mut w, SAVE_KIND_AUTO, -1, 5), None);
        assert_eq!(handle_message_save_game_message(&mut w, SAVE_KIND_AUTO, -1, -1), None);
    }

    /// 0x006D1D9D: the quick save only where +0x8C is 1, at slot 1, whatever the message's slot.
    #[test]
    fn handle_message_save_game_message_0x006d1c60_quick_save_only_at_slot_1() {
        let mut w = World::default();
        assert_eq!(
            handle_message_save_game_message(&mut w, SAVE_KIND_QUICK, 9, 1),
            Some(SINGLE_SAVE_SLOT)
        );
        assert_eq!(handle_message_save_game_message(&mut w, SAVE_KIND_QUICK, -1, 2), None);
        assert_eq!(handle_message_save_game_message(&mut w, SAVE_KIND_QUICK, -1, -1), None);
    }

    /// 0x006D1DBB: the post-campaign save only where +0x9C is 1, at slot 1.
    #[test]
    fn handle_message_save_game_message_0x006d1c60_post_campaign_only_where_its_slot_is_1() {
        let mut w = World::default();
        assert_eq!(
            handle_message_save_game_message(&mut w, SAVE_KIND_POST_CAMPAIGN, 7, 1),
            Some(SINGLE_SAVE_SLOT)
        );
        assert_eq!(
            handle_message_save_game_message(&mut w, SAVE_KIND_POST_CAMPAIGN, -1, -1),
            None
        );
        assert_eq!(
            handle_message_save_game_message(&mut w, SAVE_KIND_POST_CAMPAIGN, -1, 2),
            None
        );
    }

    /// `JA` at 0x006D1CAD: a kind above 3 does nothing, not even a click.
    #[test]
    fn handle_message_save_game_message_0x006d1c60_kind_above_3_does_nothing() {
        let mut w = World::default();
        assert_eq!(handle_message_save_game_message(&mut w, 4, 1, 1), None);
        assert!(clicks(&w).is_empty());
    }

    /// `TEST EBX, EBX; JZ` at 0x006D1DD4, the call at 0x006D1DEC: a manual save is begun with the proxy's description, every
    /// other kind with the empty string.
    #[test]
    fn handle_message_save_game_message_0x006d1c60_only_a_manual_save_keeps_its_description() {
        let text = || "Before the Landsmeet".to_owned();
        assert_eq!(save_game_description(SAVE_KIND_MANUAL, text()), text());
        for kind in [SAVE_KIND_AUTO, SAVE_KIND_QUICK, SAVE_KIND_POST_CAMPAIGN] {
            assert_eq!(save_game_description(kind, text()), "", "kind {kind}");
        }
    }

    /// A dead scene: the death mode, the hero controlled.
    fn dead() -> (World, u32, [u32; 5]) {
        let (mut w, hero, others) = scene();
        w.game_mode_controller.set_mode_for_test(GameMode::Dead);
        w.party_state.selection.put(&[hero]);
        (w, hero, others)
    }

    /// `HandleMessage_DeathResurrectPartyMessage` 0x0076E400: one event of type DEATH_RES_PARTY (0x3D at 0x0076E48D).
    #[test]
    fn death_resurrect_0x0076e400_queues_one_death_res_party() {
        let (mut w, _, _) = dead();
        assert!(death_resurrect(&mut w));
        let kinds: Vec<i32> = events(&mut w).into_iter().map(|(k, _)| k).collect();
        assert_eq!(kinds, [DEATH_RES_PARTY]);
    }

    /// 0x0076E48B, 0x0076E48C: the module is the event's creator and its target.
    #[test]
    fn death_resurrect_0x0076e400_creator_and_target_are_the_module() {
        let (mut w, _, _) = dead();
        let module = w.module();
        assert!(death_resurrect(&mut w));
        let pending = w.pending_events();
        assert_eq!(pending.len(), 1);
        let e = &pending[0].1.event;
        assert_eq!((e.creator, e.target), (module, module));
    }

    /// `SetObject(0, …)` at 0x0076E483 of `GetControlledCreature` (0x00694990): the controlled member, not the hero.
    #[test]
    fn death_resurrect_0x0076e400_object_0_is_the_controlled_creature() {
        let (mut w, hero, _) = dead();
        assert!(death_resurrect(&mut w));
        assert_eq!(events(&mut w), [(DEATH_RES_PARTY, vec![hero])]);

        let (mut w, hero, [_, morrigan, _, _, _]) = dead();
        crate::game::party::selection::set_selection(&mut w, morrigan, false);
        assert!(death_resurrect(&mut w));
        assert_eq!(events(&mut w), [(DEATH_RES_PARTY, vec![morrigan])]);
        assert_ne!(morrigan, hero);
    }

    /// `AddEventDeltaTime(0, 0, …)` at 0x0076E4A3: queued, due now, not delivered at once.
    #[test]
    fn death_resurrect_0x0076e400_queues_with_no_delay() {
        let (mut w, _, _) = dead();
        w.now = 12.5;
        assert!(death_resurrect(&mut w));
        let pending = w.pending_events();
        assert_eq!(pending.len(), 1, "queued, still waiting");
        assert_eq!(pending[0].1.at, 12.5);
        assert_eq!(pending[0].1.script, None);
    }

    /// The `JZ` at 0x0076E442: with no controlled creature nothing is queued.
    #[test]
    fn death_resurrect_0x0076e400_without_a_controlled_creature_queues_nothing() {
        let (mut w, _, _) = dead();
        w.party_state.selection.put(&[]);
        assert!(!death_resurrect(&mut w));
        assert!(w.pending_events().is_empty());
        // A selection naming no object is none either.
        w.party_state.selection.put(&[OBJECT_INVALID]);
        assert!(!death_resurrect(&mut w));
        assert!(w.pending_events().is_empty());
        // An id that is no creature's is none (`GetCreatureById` 0x005D58C0 at 0x005D5CC6).
        w.party_state.selection.put(&[w.module()]);
        assert!(!death_resurrect(&mut w));
        assert!(w.pending_events().is_empty());
    }

    /// The handler is GameModeDead's: in any other mode the message queues nothing.
    #[test]
    fn death_resurrect_0x0076e400_only_in_the_death_mode() {
        for mode in [
            GameMode::Explore,
            GameMode::Combat,
            GameMode::Gui,
            GameMode::Dialog,
            GameMode::Loading,
        ] {
            let (mut w, _, _) = dead();
            w.game_mode_controller.set_mode_for_test(mode);
            assert!(!death_resurrect(&mut w), "{mode:?}");
            assert!(w.pending_events().is_empty(), "{mode:?}");
        }
    }

    /// 0x0076E46B to 0x0076E48D: object 0 alone is set; no int, float, string or other object, and the mode and the
    /// captured flag are left.
    #[test]
    fn death_resurrect_0x0076e400_sets_object_0_alone() {
        let (mut w, hero, _) = dead();
        w.interface.captured_on_death = true;
        assert!(death_resurrect(&mut w));
        let pending = w.pending_events();
        let e = &pending[0].1.event;
        assert_eq!(e.objects, [hero]);
        assert!(e.ints.is_empty() && e.floats.is_empty() && e.strings.is_empty());
        assert!(e.locations.is_empty() && e.resources.is_empty());
        assert_eq!(w.game_mode_controller.mode(), GameMode::Dead);
        assert!(w.interface.captured_on_death);
    }

    /// A save tells the module first (`RaiseModulePresave` 0x005D6C40), from the controlled creature.
    #[test]
    fn a_save_starts_by_telling_the_module_from_the_controlled_creature() {
        let mut w = World::default();
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let a = w.add(
            crate::world::state::object::ObjectType::Creature,
            "a",
            "",
            here,
            Vec3::ZERO,
        );
        assert!(crate::game::party::selection::set_selection(&mut w, a, false));
        let e = module_presave_event(&w).expect("a controlled creature");
        assert_eq!((e.kind, e.creator, e.target), (MODULE_PRESAVE, a, w.module()));
    }

    /// Scripts by name, from a table.
    struct Table(std::collections::HashMap<String, std::sync::Arc<crate::scripting::machine::Script>>);

    impl crate::scripting::events::Scripts for Table {
        fn load(&mut self, name: &str) -> Option<std::sync::Arc<crate::scripting::machine::Script>> {
            self.0.get(name).cloned()
        }
    }

    /// A module script printing its event's type, then its creator.
    fn module_printer() -> Table {
        use crate::scripting::commands::names::{
            GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_TYPE, INT_TO_STRING, PRINT_OBJECT, PRINT_STRING,
        };
        use crate::scripting::machine::{Op, Script};
        use crate::scripting::value::Value;
        let event = |command| Op::Action { command, args: 1 };
        let script = Script::assemble(
            "module_core",
            vec![
                Op::Const(Value::Int(0)),
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                event(GET_EVENT_TYPE),
                Op::Action {
                    command: INT_TO_STRING,
                    args: 1,
                },
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Const(Value::Int(0)),
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                event(GET_EVENT_CREATOR),
                Op::Action {
                    command: PRINT_OBJECT,
                    args: 2,
                },
                Op::Retn,
            ],
        );
        Table(
            [("module_core".to_owned(), std::sync::Arc::new(script))]
                .into_iter()
                .collect(),
        )
    }

    /// A world whose module runs `module_core`, with a creature `a` controlled (not the hero).
    fn presave_world() -> (World, u32) {
        let mut w = World::default();
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let a = w.add(ObjectType::Creature, "a", "", here, Vec3::ZERO);
        assert!(crate::game::party::selection::set_selection(&mut w, a, false));
        let module = w.module();
        w.get_mut(module).unwrap().script = "module_core".into();
        (w, a)
    }

    /// What the module's script printed, whether the event was raised, and the events left queued.
    fn raise(w: &mut World) -> (Vec<String>, bool, usize) {
        let mut scripts = module_printer();
        let mut f = crate::scripting::commands::Functions::new(w);
        f.scripts = Some(&mut scripts);
        let raised = raise_module_presave(&mut f);
        let log = std::mem::take(&mut f.log);
        drop(f);
        (log, raised, w.queue_len())
    }

    /// 0x005D6CA9 and 0x005D6CCE..0x005D6CEF: event 62 goes to the module, and DeliverNow (0x0064AD80 -> ProcessEvent
    /// 0x0064A8C0) runs the module's script inside the call: it has printed when the call returns, nothing is left queued.
    #[test]
    fn presave_runs_the_modules_script_with_event_62_at_once() {
        let (mut w, _) = presave_world();
        let before = w.queue_len();
        let (log, raised, queued) = raise(&mut w);
        assert!(raised);
        assert_eq!(
            log.first().map(String::as_str),
            Some(MODULE_PRESAVE.to_string().as_str())
        );
        assert_eq!(queued, before);
    }

    /// 0x005D6CB0..0x005D6CB5: the event's creator (+4) is the controlled creature's id, not the hero's.
    #[test]
    fn presave_creator_is_the_controlled_creature_not_the_hero() {
        let (mut w, a) = presave_world();
        assert_ne!(a, w.hero());
        let (log, _, _) = raise(&mut w);
        assert_eq!(log, [MODULE_PRESAVE.to_string(), format!("{a:x}")]);
    }

    /// 0x005D6C73: no controlled creature (GetControlledCreature 0x0069D2E0 null) raises nothing.
    #[test]
    fn presave_without_a_controlled_creature_raises_nothing() {
        let (mut w, _) = presave_world();
        w.party_state.selection.put(&[]);
        let before = w.queue_len();
        let (log, raised, queued) = raise(&mut w);
        assert!(!raised);
        assert!(log.is_empty());
        assert_eq!(queued, before);
    }

    /// 0x005D6CCA: no module (GetModule 0x005D4FC0 returns 0) raises nothing.
    #[test]
    fn presave_without_a_module_raises_nothing() {
        let (mut w, _) = presave_world();
        let module = w.module();
        w.destroy(module);
        let before = w.queue_len();
        let (log, raised, queued) = raise(&mut w);
        assert!(!raised);
        assert!(log.is_empty());
        assert_eq!(queued, before);
    }

    /// `SaveLoadProxy::HandleMessage_LoadGameMessage` 0x006D1E60: the quickload key's `LoadGameMessage -1 2` is the handler's own
    /// message. Behind the gate (`CanSaveOrLoad`, 0x006D1E8D) it does nothing and plays no click; with the gate open it plays the
    /// click, chooses the hero unless the mode is 2, and kind 2 with slot -1 asks the proxy's Resume (0x006D1EF6).
    #[test]
    fn load_game_message_0x006d1e60_quickload_is_gated_clicks_and_resumes() {
        use crate::game_modes::screens::{LoadGameAsk, load_game_message};
        let mut w = crate::world::World::default();
        let open = load_game_message(&w, 0, -1, 2);
        assert!(open.click, "the click plays");
        assert!(open.choose_hero);
        assert_eq!(open.ask, LoadGameAsk::Resume);
        w.area_transition = Some(("a".into(), "b".into()));
        let shut = load_game_message(&w, 0, -1, 2);
        assert!(!shut.click, "0x006D1E8D: the gate shut skips the click");
        assert_eq!(shut.ask, LoadGameAsk::Nothing);
    }

    /// 0x006D1E8D: with `CanSaveOrLoad` shut (a loading request, or a game load in the loading mode) the handler plays no
    /// click, chooses no hero and loads nothing, whatever the slot and kind.
    #[test]
    fn load_game_message_0x006d1e60_a_shut_gate_does_nothing_at_all() {
        use crate::gui::panels::saves::{MODE_LOAD, MODE_SAVE};
        let mut w = World::default();
        w.area_transition = Some(("a".into(), "b".into()));
        for mode in [0, MODE_SAVE, MODE_LOAD] {
            for (slot, kind) in [(3, 0), (2, 1), (-1, 2), (0, 2), (1, 3), (0, 9)] {
                let r = load_game_message(&w, mode, slot, kind);
                assert_eq!(
                    r,
                    LoadGameMessage {
                        click: false,
                        choose_hero: false,
                        ask: LoadGameAsk::Nothing
                    },
                    "mode {mode} slot {slot} kind {kind}"
                );
            }
        }
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Loading, true);
        w.interface.loading_kind = 3;
        let r = load_game_message(&w, 0, 3, 0);
        assert!(!r.click && !r.choose_hero && r.ask == LoadGameAsk::Nothing);
    }

    /// 0x006D1EB7: with the gate open the "Click" plays for every message, one whose slot is out of its kind's or whose
    /// kind is unknown too.
    #[test]
    fn load_game_message_0x006d1e60_an_open_gate_clicks_even_for_a_load_that_does_nothing() {
        let w = World::default();
        for (slot, kind) in [(3, 0), (501, 0), (-1, 0), (5, 1), (2, 2), (-1, 3), (0, 9), (0, -1)] {
            assert!(load_game_message(&w, 0, slot, kind).click, "slot {slot} kind {kind}");
        }
    }

    /// 0x006D1ED8: the hero is chosen again and the saves listed again in every mode but 2 (the load screen's), whether or
    /// not the slot then loads.
    #[test]
    fn load_game_message_0x006d1e60_chooses_the_hero_unless_the_mode_is_load() {
        use crate::gui::panels::saves::{MODE_LOAD, MODE_NONE, MODE_SAVE};
        let w = World::default();
        for (slot, kind) in [(3, 0), (501, 0), (-1, 2), (0, 9)] {
            assert!(load_game_message(&w, MODE_NONE, slot, kind).choose_hero);
            assert!(load_game_message(&w, MODE_SAVE, slot, kind).choose_hero);
            assert!(load_game_message(&w, 7, slot, kind).choose_hero);
            assert!(!load_game_message(&w, MODE_LOAD, slot, kind).choose_hero);
        }
    }

    /// 0x006D1EF3 to 0x006D1F1C: kind 2 with slot -1 is the proxy's ResumeGame, not a slot load; slot -1 of another kind
    /// is nothing.
    #[test]
    fn load_game_message_0x006d1e60_quick_slot_minus_one_resumes() {
        let w = World::default();
        assert_eq!(load_game_message(&w, 0, -1, 2).ask, LoadGameAsk::Resume);
        assert_eq!(load_game_message(&w, 2, -1, 2).ask, LoadGameAsk::Resume);
        for kind in [0, 1, 3] {
            assert_eq!(
                load_game_message(&w, 0, -1, kind).ask,
                LoadGameAsk::Nothing,
                "kind {kind}"
            );
        }
    }

    /// 0x006D1F4B, 0x006D1F53 (CMP 0x1F5): a manual load (kind 0) takes slots 0 to 500.
    #[test]
    fn load_game_message_0x006d1e60_manual_slots_are_0_to_500() {
        let w = World::default();
        for slot in [0, 1, 250, 500] {
            assert_eq!(load_game_message(&w, 0, slot, 0).ask, LoadGameAsk::Slot(slot, 0));
        }
        for slot in [-2, -1, 501, 10_000] {
            assert_eq!(
                load_game_message(&w, 0, slot, 0).ask,
                LoadGameAsk::Nothing,
                "slot {slot}"
            );
        }
    }

    /// 0x006D1F74, 0x006D1F78 (CMP 5): an autosave load (kind 1) takes slots 0 to 4.
    #[test]
    fn load_game_message_0x006d1e60_auto_slots_are_0_to_4() {
        let w = World::default();
        for slot in 0..=4 {
            assert_eq!(load_game_message(&w, 0, slot, 1).ask, LoadGameAsk::Slot(slot, 1));
        }
        for slot in [-1, 5, 500] {
            assert_eq!(
                load_game_message(&w, 0, slot, 1).ask,
                LoadGameAsk::Nothing,
                "slot {slot}"
            );
        }
    }

    /// 0x006D1F92, 0x006D1F96 (CMP 2): a quick load (kind 2) takes slots 0 and 1; a negative slot other than -1 is nothing.
    #[test]
    fn load_game_message_0x006d1e60_quick_slots_are_0_and_1() {
        let w = World::default();
        for slot in [0, 1] {
            assert_eq!(load_game_message(&w, 0, slot, 2).ask, LoadGameAsk::Slot(slot, 2));
        }
        for slot in [-2, 2, 4] {
            assert_eq!(
                load_game_message(&w, 0, slot, 2).ask,
                LoadGameAsk::Nothing,
                "slot {slot}"
            );
        }
    }

    /// 0x006D1FB0 to 0x006D1FB8 (JA, unsigned): kind 3 takes slots 0 and 1, a negative slot being nothing; any kind other
    /// than 0 to 3 is nothing (JNZ at 0x006D1FB3).
    #[test]
    fn load_game_message_0x006d1e60_kind_3_takes_0_and_1_and_other_kinds_nothing() {
        let w = World::default();
        for slot in [0, 1] {
            assert_eq!(load_game_message(&w, 0, slot, 3).ask, LoadGameAsk::Slot(slot, 3));
        }
        for slot in [-1, 2, i32::MIN] {
            assert_eq!(
                load_game_message(&w, 0, slot, 3).ask,
                LoadGameAsk::Nothing,
                "slot {slot}"
            );
        }
        for kind in [-1, 4, 9] {
            for slot in [-1, 0, 1] {
                assert_eq!(
                    load_game_message(&w, 0, slot, kind).ask,
                    LoadGameAsk::Nothing,
                    "kind {kind}"
                );
            }
        }
    }

    /// 0x006D1FBA to 0x006D1FCE: a slot of its kind goes to `LoadGameFromSlot` with the message's own slot and kind, in
    /// every mode. The answer asks nothing of the mode: the `SetMode(0)` at 0x006D1FDB is behind the load's answer
    /// (0x006D1FD3), which is 0 on every path (`XOR AL, AL` at 0x005DA784), so the load screen's mode and list stay.
    #[test]
    fn load_game_message_0x006d1e60_a_slot_load_carries_its_slot_and_kind_and_leaves_the_mode() {
        use crate::gui::panels::saves::{MODE_LOAD, MODE_NONE, MODE_SAVE};
        use crate::gui::views::{SaveEntry, SaveView};
        let w = World::default();
        let saves = SaveView {
            mode: MODE_LOAD,
            files: vec![SaveEntry::default(), SaveEntry::default()],
            open_slot: 3,
            ..SaveView::default()
        };
        for mode in [MODE_NONE, MODE_SAVE, MODE_LOAD] {
            for (slot, kind) in [(0, 0), (500, 0), (4, 1), (1, 2), (0, 3), (1, 3)] {
                let r = load_game_message(&w, mode, slot, kind);
                assert_eq!(r.ask, LoadGameAsk::Slot(slot, kind), "mode {mode}");
                assert_eq!(r.choose_hero, mode != MODE_LOAD);
            }
        }
        // The load screen's own load: no hero chosen again, and nothing in the answer touches the view.
        let r = load_game_message(&w, saves.mode, 1, 0);
        assert_eq!(
            r,
            LoadGameMessage {
                click: true,
                choose_hero: false,
                ask: LoadGameAsk::Slot(1, 0)
            }
        );
        assert_eq!(saves.mode, MODE_LOAD);
        assert_eq!(saves.files.len(), 2);
        assert_eq!(saves.open_slot, 3);
    }

    /// AL = 1 on every return (0x006D1F32, 0x006D1F5A, 0x006D1F7D, 0x006D1F9B, 0x006D1FE0): every message is answered,
    /// gate open or shut, whatever its slot, kind and mode; the three asks are all there is, each with the handler's
    /// "handled".
    #[test]
    fn load_game_message_0x006d1e60_every_message_is_answered() {
        let open = World::default();
        let mut shut = World::default();
        shut.area_transition = Some(("a".into(), "b".into()));
        for mode in [-1, 0, 1, 2, 3] {
            for kind in [i32::MIN, -1, 0, 1, 2, 3, 4, i32::MAX] {
                for slot in [i32::MIN, -2, -1, 0, 1, 2, 4, 5, 500, 501, i32::MAX] {
                    let r = load_game_message(&open, mode, slot, kind);
                    assert!(r.click, "mode {mode} slot {slot} kind {kind}");
                    match r.ask {
                        LoadGameAsk::Slot(s, k) => assert_eq!((s, k), (slot, kind)),
                        LoadGameAsk::Resume => assert_eq!((slot, kind), (-1, 2)),
                        LoadGameAsk::Nothing => {}
                    }
                    assert_eq!(load_game_message(&shut, mode, slot, kind).ask, LoadGameAsk::Nothing);
                }
            }
        }
    }

    /// `BuildEntries` 0x0076C4F6 to 0x0076C537: an entry in state LOCKEDACTIVE or the leader's goes in the locked list, once
    /// (`IndexOf` -1 at 0x0076C530): a leader in state 7 is listed once.
    #[test]
    fn build_entries_0x0076c170_locks_state_7_and_the_leader_once() {
        let mut w = World::default();
        let hero = w.hero();
        crate::game::party::membership::set_follower_state(&mut w, hero, LOCKED_ACTIVE);
        let alistair = follower(&mut w, "alistair", LOCKED_ACTIVE);
        follower(&mut w, "morrigan", ACTIVE);
        let (_, locked) = picker_start(&w);
        assert_eq!(locked, [hero, alistair]);
    }

    /// 0x0076C55A to 0x0076C5CE: entries in state ACTIVE, LOCKEDACTIVE or the leader's take the slots in the pool's order,
    /// not the active party's (a leader moved to the head of the party takes its pool place).
    #[test]
    fn build_entries_0x0076c170_slots_follow_the_pools_order() {
        let mut w = World::default();
        let hero = w.hero();
        let a = follower(&mut w, "alistair", ACTIVE);
        let b = follower(&mut w, "morrigan", LOCKED_ACTIVE);
        follower(&mut w, "leliana", AVAILABLE);
        let d = follower(&mut w, "sten", ACTIVE);
        crate::game::party::membership::for_script_set_party_leader(&mut w, d);
        let (chosen, locked) = picker_start(&w);
        assert_eq!(chosen, [hero, a, b, d]);
        assert_eq!(locked, [b, d]);
    }

    /// 0x0076C55A to 0x0076C56B: an entry in state AVAILABLE, UNAVAILABLE or SUSPENDED, not the leader's, is neither chosen
    /// nor locked.
    #[test]
    fn build_entries_0x0076c170_leaves_states_2_3_and_5_alone() {
        let mut w = World::default();
        let hero = w.hero();
        let mut out = Vec::new();
        for (tag, state) in [
            ("leliana", AVAILABLE),
            ("jowan", crate::game::party::membership::UNAVAILABLE),
            ("sten", crate::game::party::membership::SUSPENDED),
        ] {
            out.push(follower(&mut w, tag, state));
        }
        let (chosen, locked) = picker_start(&w);
        assert_eq!(chosen, [hero]);
        assert_eq!(locked, [hero]);
        for o in out {
            assert!(!chosen.contains(&o) && !locked.contains(&o));
        }
    }

    /// `ForScript_GetFollowerState` (0x00632810 at 0x0076C2C8): the hero, ACTIVE from its making, takes a slot
    /// though another creature leads, and is not locked.
    #[test]
    fn build_entries_0x0076c170_the_hero_with_no_state_is_active() {
        let mut w = World::default();
        let hero = w.hero();
        let a = follower(&mut w, "alistair", ACTIVE);
        crate::game::party::membership::for_script_set_party_leader(&mut w, a);
        let (chosen, locked) = picker_start(&w);
        assert!(chosen.contains(&hero));
        assert_eq!(locked, [a]);
    }

    /// 0x0076C2A9: a summoned pool creature is no entry, so it takes no slot and no lock whatever its state.
    #[test]
    fn build_entries_0x0076c170_a_summoned_creature_takes_no_slot() {
        let mut w = World::default();
        let hero = w.hero();
        let summoned = follower(&mut w, "summon", LOCKED_ACTIVE);
        w.get_mut(summoned)
            .unwrap()
            .state
            .insert(crate::game::creature_update::IS_SUMMONED_CREATURE, 1);
        assert_eq!(picker_pool(&w), [hero]);
        assert_eq!(picker_start(&w), (vec![hero], vec![hero]));
    }

    use crate::gui::tree::{Screen, Tree};

    /// `GameModeDead::Leave` 0x0076E2D0: `CloseDeathScreen` (slot +0x104, 0x0076E309) runs the scene's Close, which empties
    /// the kept hint (`GUIDeath::Close` 0x0072E250).
    #[test]
    fn game_mode_dead_leave_0x0076e2d0_empties_the_kept_hint() {
        let mut ui = Interface {
            death_hint: Some(20503),
            ..Interface::default()
        };
        let mut t = Tree::default();
        game_mode_dead_leave(&mut ui, &mut t);
        assert_eq!(ui.death_hint, None);
    }

    /// 0x0076E309: the hint text the movie reads (`GUIDeath.DeathHint`) goes with the scene's close.
    #[test]
    fn game_mode_dead_leave_0x0076e2d0_empties_the_movies_hint_text() {
        let mut ui = Interface {
            death_hint: Some(7),
            ..Interface::default()
        };
        let mut t = Tree {
            death_hint: "Use potions.".into(),
            ..Tree::default()
        };
        game_mode_dead_leave(&mut ui, &mut t);
        assert!(t.death_hint.is_empty());
    }

    /// Slot +0x40 at 0x0076E31C (`PopAllFullScreens` 0x0060F240): the load screen the death screen pushed is closed as the
    /// top (its FinishScene told through `closing`); one under it is taken off and told at once.
    #[test]
    fn game_mode_dead_leave_0x0076e2d0_pops_every_full_screen() {
        let mut ui = Interface::default();
        let mut t = Tree {
            pushed: vec![Screen::SaveLoad],
            ..Tree::default()
        };
        game_mode_dead_leave(&mut ui, &mut t);
        assert!(t.closing, "the top told its FinishScene");
        assert_eq!(t.top(), Screen::SaveLoad, "the top stays until its pop");
        assert!(t.pushed.is_empty());
        assert!(t.finishing.is_empty());

        let mut t = Tree {
            pushed: vec![Screen::SaveLoad, Screen::Options],
            ..Tree::default()
        };
        game_mode_dead_leave(&mut ui, &mut t);
        assert!(t.closing);
        assert_eq!(t.top(), Screen::Options);
        assert!(t.pushed.is_empty());
        assert_eq!(t.finishing, [Screen::SaveLoad]);
    }

    /// `PopAllFullScreens` 0x0060F240 with an empty stack: nothing closed, nothing told.
    #[test]
    fn game_mode_dead_leave_0x0076e2d0_with_no_screen_pops_nothing() {
        let mut ui = Interface::default();
        let mut t = Tree::default();
        game_mode_dead_leave(&mut ui, &mut t);
        assert!(!t.closing);
        assert!(t.finishing.is_empty());
        assert_eq!(t.top(), Screen::None);
    }

    /// 0x0076E2D0 writes neither `Party.CapturedOnDeath` (its only setter 0x0062EBA0 is ShowDeathScreen's) nor the game
    /// mode: the switch that called the leave sets it.
    #[test]
    fn game_mode_dead_leave_0x0076e2d0_keeps_captured_and_the_mode() {
        for captured in [false, true] {
            let mut ui = Interface {
                captured_on_death: captured,
                death_hint: Some(3),
                ..Interface::default()
            };
            let mut t = Tree::default();
            game_mode_dead_leave(&mut ui, &mut t);
            assert_eq!(ui.captured_on_death, captured);
        }
    }

    /// `InputModes::Deactivate` (0x00890DB0 at 0x0076E347) of "GameModeDead" (0x00B134E4) from slot 0: the dead mode's
    /// group leaves the game mode's slot, and another group there stays.
    #[test]
    fn game_mode_dead_leave_0x0076e2d0_deactivates_only_the_dead_group() {
        use crate::input::contexts::mode_group;
        use crate::input::modes::{InputModes, Slot};
        use crate::input::tables::Group;
        let group = mode_group(GameMode::Dead, false).unwrap();
        assert_eq!(group, Group::GameModeDead);
        assert_eq!(group.name(), "GameModeDead");
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, group);
        modes.deactivate(Slot::GameMode, group);
        assert_eq!(modes.slot(Slot::GameMode), None);
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeExplore);
        modes.deactivate(Slot::GameMode, group);
        assert_eq!(modes.slot(Slot::GameMode), Some(Group::GameModeExplore.into()));
    }

    /// `PushGUIScreenMessage` (0x00610D20 → `ShowAndPushScene` 0x00610CE0) asks no mode: a screen pushed under the dead
    /// mode is the death screen's own and stays so through the leave's close of it (0x0076E31C) in the mode that follows,
    /// until none is up. A screen up in another mode is not.
    #[test]
    fn game_mode_dead_leave_0x0076e2d0_alone_pops_the_screen_pushed_over_the_death_screen() {
        // Pushed in the dead mode.
        assert!(pushed_over_death(false, GameMode::Dead, true));
        // Still up while the load's mode closes it.
        assert!(pushed_over_death(true, GameMode::Loading, true));
        // Gone: no longer kept, in any mode.
        assert!(!pushed_over_death(true, GameMode::Loading, false));
        assert!(!pushed_over_death(true, GameMode::Dead, false));
        assert!(!pushed_over_death(false, GameMode::Dead, false));
        // A screen that came up in another mode asks its GUI mode as ever.
        assert!(!pushed_over_death(false, GameMode::Explore, true));
        assert!(!pushed_over_death(false, GameMode::Gui, true));

        // The pushed screen stays up, the mode dead, until the leave: then it is closed as the top.
        let mut ui = Interface::default();
        let mut t = Tree::default();
        t.handle_message_push_gui_screen_message(Screen::SaveLoad);
        assert!(pushed_over_death(false, GameMode::Dead, t.any_screen()));
        assert!(!t.closing);
        assert_eq!(t.top(), Screen::SaveLoad);
        game_mode_dead_leave(&mut ui, &mut t);
        assert!(t.closing);
    }

    use crate::gui::mode_effects::PartyPickerPhase;

    /// The picker running (neither +0xA0 nor +0xA1).
    fn running() -> PartyPickerPhase {
        PartyPickerPhase::default()
    }

    /// The click, with the pointer off the interface and the status USE.
    fn click(w: &mut World, chosen: &mut Vec<u32>, under: Option<u32>) -> bool {
        handle_message_select_party_member_under_cursor_message(w, chosen, &running(), PP_GUI_STATUS_USE, false, under)
    }

    /// 0x00768AE3: while the mode opens (+0xA0) the click changes nothing.
    #[test]
    fn handle_message_select_party_member_under_cursor_message_0x00768ae0_nothing_while_opening() {
        let (mut w, _, [_, morrigan, leliana, _, _]) = scene();
        let (mut chosen, _) = picker_start(&w);
        let before = chosen.clone();
        let phase = PartyPickerPhase::entered();
        for who in [morrigan, leliana] {
            assert!(!handle_message_select_party_member_under_cursor_message(
                &mut w,
                &mut chosen,
                &phase,
                PP_GUI_STATUS_USE,
                false,
                Some(who)
            ));
        }
        assert_eq!(chosen, before);
        assert!(w.interface.portraits_to_render.is_empty());
    }

    /// 0x00768AF0: while the mode closes (+0xA1) the click changes nothing.
    #[test]
    fn handle_message_select_party_member_under_cursor_message_0x00768ae0_nothing_while_closing() {
        let (mut w, _, [_, morrigan, leliana, _, _]) = scene();
        let (mut chosen, _) = picker_start(&w);
        let before = chosen.clone();
        let phase = PartyPickerPhase {
            closing: true,
            ..PartyPickerPhase::default()
        };
        for who in [morrigan, leliana] {
            assert!(!handle_message_select_party_member_under_cursor_message(
                &mut w,
                &mut chosen,
                &phase,
                PP_GUI_STATUS_USE,
                false,
                Some(who)
            ));
        }
        assert_eq!(chosen, before);
        assert!(w.interface.portraits_to_render.is_empty());
    }

    /// 0x00768B0E: a status other than PP_GUI_STATUS_USE (read only, 1) changes nothing.
    #[test]
    fn handle_message_select_party_member_under_cursor_message_0x00768ae0_nothing_unless_status_use() {
        let (mut w, _, [_, morrigan, leliana, _, _]) = scene();
        let (mut chosen, _) = picker_start(&w);
        let before = chosen.clone();
        for status in [0, 1, 3] {
            for who in [morrigan, leliana] {
                assert!(!handle_message_select_party_member_under_cursor_message(
                    &mut w,
                    &mut chosen,
                    &running(),
                    status,
                    false,
                    Some(who)
                ));
            }
        }
        assert_eq!(chosen, before);
        assert!(w.interface.portraits_to_render.is_empty());
    }

    /// 0x00768B28: with the pointer over the interface (the GUI system's slot 0x11C) the click changes nothing.
    #[test]
    fn handle_message_select_party_member_under_cursor_message_0x00768ae0_nothing_over_the_interface() {
        let (mut w, _, [_, morrigan, leliana, _, _]) = scene();
        let (mut chosen, _) = picker_start(&w);
        let before = chosen.clone();
        for who in [morrigan, leliana] {
            assert!(!handle_message_select_party_member_under_cursor_message(
                &mut w,
                &mut chosen,
                &running(),
                PP_GUI_STATUS_USE,
                true,
                Some(who)
            ));
        }
        assert_eq!(chosen, before);
        assert!(w.interface.portraits_to_render.is_empty());
    }

    /// 0x00768B36: no entry under the cursor, nothing changes.
    #[test]
    fn handle_message_select_party_member_under_cursor_message_0x00768ae0_nothing_with_no_entry() {
        let (mut w, _, _) = scene();
        let (mut chosen, _) = picker_start(&w);
        let before = chosen.clone();
        assert!(!click(&mut w, &mut chosen, None));
        assert_eq!(chosen, before);
        assert!(w.interface.portraits_to_render.is_empty());
    }

    /// 0x00768B3A: the leader's entry (the hero byte +0x10, set from the party's leader) is never toggled, whoever leads.
    #[test]
    fn handle_message_select_party_member_under_cursor_message_0x00768ae0_the_leader_is_never_toggled() {
        let (mut w, hero, [_, morrigan, leliana, _, _]) = scene();
        let (mut chosen, _) = picker_start(&w);
        assert!(!click(&mut w, &mut chosen, Some(hero)));
        // Morrigan, chosen and ACTIVE, made the leader: her click deselects nothing.
        crate::game::party::membership::set_leader(&mut w, morrigan);
        assert!(!click(&mut w, &mut chosen, Some(morrigan)));
        assert!(chosen.contains(&morrigan));
        // Leliana, AVAILABLE, made the leader: her click selects nothing.
        crate::game::party::membership::set_leader(&mut w, leliana);
        assert!(!click(&mut w, &mut chosen, Some(leliana)));
        assert!(!chosen.contains(&leliana));
        assert!(w.interface.portraits_to_render.is_empty());
    }

    /// 0x00768B46 then DeselectEntry (0x007661B0): a chosen entry's slot is freed, the later slots stay, no portrait.
    #[test]
    fn handle_message_select_party_member_under_cursor_message_0x00768ae0_a_chosen_entry_is_deselected() {
        let (mut w, hero, [alistair, morrigan, leliana, _, _]) = scene();
        let (mut chosen, _) = picker_start(&w);
        assert!(click(&mut w, &mut chosen, Some(leliana)));
        assert_eq!(chosen, [hero, alistair, morrigan, leliana]);
        w.interface.portraits_to_render.clear();
        assert!(click(&mut w, &mut chosen, Some(morrigan)));
        assert_eq!(chosen, [hero, alistair, PICKER_FREE, leliana]);
        assert!(w.interface.portraits_to_render.is_empty());
        // The click wrote the picker's choice only, not the follower.
        assert_eq!(crate::game::party::membership::follower_state(&w, morrigan), ACTIVE);
    }

    /// 0x00768B4B then SelectEntry (0x00766040): an available entry takes the first free slot and its portrait is rendered.
    #[test]
    fn handle_message_select_party_member_under_cursor_message_0x00768ae0_an_available_entry_is_selected() {
        let (mut w, hero, [alistair, morrigan, leliana, sten, _]) = scene();
        let (mut chosen, _) = picker_start(&w);
        assert!(click(&mut w, &mut chosen, Some(morrigan)));
        assert!(click(&mut w, &mut chosen, Some(leliana)));
        assert_eq!(chosen, [hero, alistair, leliana]);
        assert!(click(&mut w, &mut chosen, Some(sten)));
        assert_eq!(chosen, [hero, alistair, leliana, sten]);
        assert_eq!(w.interface.portraits_to_render, [leliana, sten]);
        assert_eq!(crate::game::party::membership::follower_state(&w, leliana), AVAILABLE);
    }

    /// SelectEntry's camp test (0x00766071) through the click: in camp the entry is chosen with no portrait.
    #[test]
    fn handle_message_select_party_member_under_cursor_message_0x00768ae0_selects_in_camp_with_no_portrait() {
        let (mut w, hero, [alistair, morrigan, leliana, _, _]) = scene();
        let (mut chosen, _) = picker_start(&w);
        camp(&mut w, hero);
        assert!(click(&mut w, &mut chosen, Some(leliana)));
        assert_eq!(chosen, [hero, alistair, morrigan, leliana]);
        assert!(w.interface.portraits_to_render.is_empty());
    }

    /// 0x00768B4B to 0x00768B6B: a locked (7) or unavailable (3, 5) entry is left as it is.
    #[test]
    fn handle_message_select_party_member_under_cursor_message_0x00768ae0_other_states_are_left() {
        let (mut w, _, [alistair, _, _, _, jowan]) = scene();
        let five = follower(&mut w, "five", 5);
        let (mut chosen, _) = picker_start(&w);
        let before = chosen.clone();
        for who in [alistair, jowan, five] {
            assert!(!click(&mut w, &mut chosen, Some(who)));
        }
        assert_eq!(chosen, before);
        assert!(w.interface.portraits_to_render.is_empty());
    }

    /// SelectEntry's JGE at 0x00766050 through the click: with four chosen an available entry is not taken.
    #[test]
    fn handle_message_select_party_member_under_cursor_message_0x00768ae0_no_fifth_is_selected() {
        let (mut w, hero, [alistair, morrigan, leliana, sten, _]) = scene();
        let (mut chosen, _) = picker_start(&w);
        assert!(click(&mut w, &mut chosen, Some(leliana)));
        w.interface.portraits_to_render.clear();
        assert!(!click(&mut w, &mut chosen, Some(sten)));
        assert_eq!(chosen, [hero, alistair, morrigan, leliana]);
        assert!(w.interface.portraits_to_render.is_empty());
    }
}
