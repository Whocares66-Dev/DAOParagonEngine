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
//! Saving is off in the mode (the base enter sets `SaveLoadProxy`+0x58 to 0 because the mode's +0x68 is 1): [`crate::save::ask::saving_enabled`].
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
