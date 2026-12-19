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
//! - The entries are the pool, sorted by the `partypicker` 2DA's ID column by tag (a creature with no row goes last).
//!   The hero is an entry, always selected, never toggled. The lock is follower state 7. Entries in state 1 or 7, and
//!   the hero, are slotted automatically.
//! - A click (SelectPartyMemberUnderCursorMessage 0x00768AE0, UnselectPartyMemberMessage 0x00767100) works only while
//!   `Party.PartyPickerGUIStatus` is 2: state 1 deselects (to 2), state 2 selects (to 1) if fewer than 4 are chosen;
//!   states 3, 5 and 7 never toggle. Remove All (0x00767230) is the unselect of slots 0 to 3 in turn.
//! - Accept (SubmitPartyChangesMessage 0x00767060, then 0x00766C10): each entry in state 2 has SetFollowerState(2) and
//!   EVENT_TYPE_PARTYMEMBER_DROPPED (67) queued at once, the follower object 0; each entry picked (state 1, the hero
//!   too) has ADDED (66) queued in slot order 0 to 3; then PARTYPICKER_CLOSED (71), no object. Activation is the
//!   scripts': module_core handles 66 with WR_SetObjectActive(TRUE) and the IN_PARTY flag, 67 with IN_CAMP and
//!   WR_SetObjectActive(FALSE). All queued, the module creator and target.
//! - Exit / Escape (0x00765960) raises no event, not even 71.
//! - The entry's +8 is the picker's private copy of the state, and the click (0x0076605D) writes only that; no click
//!   handler calls SetFollowerState. A picked member becomes ACTIVE through the scripts: module_core.nss:484 handles 66
//!   with WR_SetObjectActive(TRUE) and WR_SetPlotFlag(GEN00PT_PARTY, GEN_<X>_IN_PARTY), whose plot script
//!   (gen00pt_party.nss SetFollowerInParty) clears IN_CAMP, activates it, WR_SetFollowerState(ACTIVE) and sends it to
//!   the leader. A dropped member is set AVAILABLE by the accept, then 67's IN_CAMP case runs Party_SetFollowerInCamp.
//!   The 67s are queued before the 66s.
//! - CCParty's ApplyPartyPickerChangesMessage (0x00636F50) is a second path that diffs states and queues 66, 67 and 71;
//!   who sends it is unread. Not used here.
//! - Event 104 (PARTYPICKER_INIT) is queued by the engine when the screen shows (0x0076C827), before the entries are
//!   built, and the list is never rebuilt (possibly a vanilla bug); the host runs it before it builds the entries
//!   (gui_party.rs).
//!
//! # The popup's answer (GUIPopupLayer, ScriptDialogResultMessage)
//!
//! ShowPopup (0x00663810) builds a callback per button, `GUIPopupLayer.ScriptDialogResult <row> <button> <owner>`, and
//! the popup layer's handler (0x007098C0, checked) makes EVENT_TYPE_POPUP_RESULT (76): object 0 the owner, int 0 the
//! row, int 1 the button, string 0 `GUIPopupLayer.InputText`, creator the main controlled creature
//! (`GetControlledCreatureId` 0x005D5CA0: CCPlayer+0x5C, which is not always the hero), target left unset, and delivers
//! it **at once** (0x0064AD80, SignalEvent's bProcessImmediate path: the target's script runs before the handler
//! returns), then tells the GUI system the box is done. [`popup_result`] makes the event; the host runs it on the
//! module.
//!
//! # The death screen (GameModeDead, game mode 2)
//!
//! Saving is off in the mode (the base enter sets `SaveLoadProxy`+0x58 to 0 because the mode's +0x68 is 1):
//! [`crate::save::ask::saving_enabled`]. DeathResurrectPartyMessage (0x0076E400, checked) queues
//! EVENT_TYPE_DEATH_RES_PARTY (61), creator and target the module, object 0 the controlled creature (0x00694990), and
//! nothing at all without one ([`death_resurrect`]). Nothing clears `Party.CapturedOnDeath`: its only setter
//! (0x0062EBA0) is called by ShowDeathScreen alone, and neither that handler nor the mode's leave (0x0076E2D0) writes
//! it, so it stays what ShowDeathScreen last gave it.

use crate::game::party::membership::ACTIVE;
use crate::game::party::membership::AVAILABLE;
use crate::game::party::membership::LOCKED_ACTIVE;
use crate::gui::{GameMode, Interface};
use crate::scripting::events::EventData;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;

/// PP_GUI_STATUS_USE: the picker may change the party.
pub const PP_GUI_STATUS_USE: i32 = 2;
/// The party's size, the hero and three, and the picker's four slots.
pub const PICKER_MOST: usize = 4;

/// EVENT_TYPE_PARTYMEMBER_ADDED, _DROPPED and _PARTYPICKER_CLOSED.
pub const PARTYMEMBER_ADDED: i32 = 66;
pub const PARTYMEMBER_DROPPED: i32 = 67;
pub const PARTYPICKER_CLOSED: i32 = 71;
/// EVENT_TYPE_PARTYPICKER_INIT (0x68): sent to the module when the party picker opens (`GameModePartyPicker::Update`
/// 0x0076C720, `MOV dword ptr [EAX + 0x20], 0x68` at 0x0076C807).
pub const PARTYPICKER_INIT: i32 = 104;
/// EVENT_TYPE_POPUP_RESULT and EVENT_TYPE_DEATH_RES_PARTY.
pub const POPUP_RESULT: i32 = crate::scripting::event_types::popup_result::KIND;
pub const DEATH_RES_PARTY: i32 = 61;

/// The picker's entries but the hero and the empty seats, in the engine's order: the list `party_picker_entries` builds
/// (`CCParty::BuildPartyPickerList` 0x00638580) from the `partypicker` table's tags (`order`), every pool member of
/// each tag in the table's order; a pool member whose tag has no row is not offered.
pub fn picker_offered(world: &World, order: &[String]) -> Vec<u32> {
    let hero = world.hero();
    crate::game::party::picker_entry::party_picker_entries(world, order)
        .into_iter()
        .map(|e| e.creature)
        .filter(|&o| o != hero && o != crate::scripting::value::OBJECT_INVALID)
        .collect()
}

/// An entry's state as the picker's stage shows it (the entry's +8, DAOLib PARTY.md "Entry layout"): 7 for a locked
/// one, 1 for a chosen, else the follower's own state when it is 3 (unavailable) or 5, else 2 (available).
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

/// The creatures the picker's stage makes entries for (`GameModePartyPicker::BuildEntries` 0x0076C170): the party's
/// pool (+0x244) in its order, but a summoned creature (its `IsSummonedCreature` byte, +0x604+0xC, tested at
/// 0x0076C2A9).
pub fn picker_pool(world: &World) -> Vec<u32> {
    crate::game::party::membership::pool(world)
        .into_iter()
        .filter(|&o| !world.creature(o).is_some_and(|c| c.summon_link.is_summoned))
        .collect()
}

/// Who is chosen as the picker opens, in slot order, and who is locked: the second pass of `BuildEntries` (0x0076C479
/// to 0x0076C5DE) over the entries ([`picker_pool`], in the pool's order). An entry in follower state LOCKEDACTIVE (7)
/// or the leader's (the hero byte, `GetPartyLeader`) goes in the locked list once (`IndexOf` 0x00768B80, `push_back`
/// where it is -1, 0x0076C530); one in state ACTIVE (1), 7 or the leader's takes the next of the four slots while fewer
/// than four are taken (`CMP AX, 0x4` at 0x0076C574). The state is `ForScript_GetFollowerState`'s (0x00632810 at
/// 0x0076C2C8).
///
/// Left: a fifth pick. The exe counts it (+0xA2 at 0x0076C5CE) without a slot, so its entry stays chosen and the count
/// stays above four until two are let go; here it is no chosen. The active party is four at most (the hero and three).
pub fn picker_start(world: &World) -> (Vec<u32>, Vec<u32>) {
    let leader = crate::game::party::membership::leader(world.party_state());
    let mut chosen = vec![PICKER_FREE; PICKER_MOST];
    let mut slot = 0;
    let mut locked = Vec::new();
    for o in picker_pool(world) {
        let state = crate::game::party::membership::follower_state(world, o);
        let hero = o == leader;
        if (state == LOCKED_ACTIVE || hero) && !locked.contains(&o) {
            locked.push(o);
        }
        if (matches!(state, ACTIVE | LOCKED_ACTIVE) || hero) && slot < PICKER_MOST {
            chosen[slot] = o;
            slot += 1;
        }
    }
    (chosen, locked)
}

fn is_active_or_available(world: &World, who: u32) -> bool {
    matches!(
        crate::game::party::membership::follower_state(world, who),
        ACTIVE | AVAILABLE
    )
}

/// Effective picker entry state (`StageEntry::state`, +8) at submit time (`GameModePartyPicker::ApplyPartyChanges`
/// 0x00766C10): non-leader entries that started `ACTIVE` or `AVAILABLE` reflect their toggled choice (`ACTIVE` if in
/// `chosen`, else `AVAILABLE`); the party leader (`party->leader`) and non-togglable entries (`UNAVAILABLE`,
/// `SUSPENDED`, `LOCKED_ACTIVE`) keep their original follower state.
fn submit_state(world: &World, chosen: &[u32], who: u32) -> i32 {
    let state = crate::game::party::membership::follower_state(world, who);
    let leader = crate::game::party::membership::leader(world.party_state());
    if who != leader && matches!(state, ACTIVE | AVAILABLE) {
        if chosen.contains(&who) { ACTIVE } else { AVAILABLE }
    } else {
        state
    }
}

/// A free slot of the picker's four (the slot array's -1, +0x124): `chosen` keeps a deselected entry's place as this,
/// so the entries after it do not move and the next selected takes it.
pub const PICKER_FREE: u32 = u32::MAX;

/// A follower clicked: chosen if not (fewer than four are), unchosen if chosen; the hero and the states 3, 5 and 7
/// never toggle; only while the status is USE. The choice is the picker's own copy of the entries' states (the entry's
/// +8): the click writes only that, never the follower's state (lib-agent-2, DAOLib PARTY.md:421 "A picked member
/// becomes ACTIVE through the party plot's script", and the movie's two messages at :458). True where it changed.
///
/// `GameModePartyPicker::SelectEntry` (0x00766040) takes the first free slot of the four, when fewer than four are
/// chosen (the count, +0xA2); `DeselectEntry` (0x007661B0) writes -1 in the entry's slot and leaves the others where
/// they are ([`PICKER_FREE`]): the portraits do not close up.
///
/// The entry's own tests are `HandleMessage_SelectPartyMemberUnderCursorMessage`'s (0x00768AE0): nothing for the party
/// leader's entry (its hero byte +0x10, `CMP byte ptr [ESI + 0x10], 0x0` at 0x00768B3A, which `BuildEntries` sets from
/// [`crate::game::party::membership::leader`]); a chosen one (+8 of 1, 0x00768B43) deselected, an available one (+8 of
/// 2, 0x00768B48) selected, any other state (3, 5, 7) left.
pub fn picker_toggle(world: &mut World, chosen: &mut Vec<u32>, status: i32, who: u32) -> bool {
    if status != PP_GUI_STATUS_USE
        || who == crate::game::party::membership::leader(world.party_state())
        || !is_active_or_available(world, who)
    {
        return false;
    }
    if chosen.contains(&who) {
        deselect_entry(chosen, who)
    } else {
        select_entry(world, chosen, who)
    }
}

/// `GameModePartyPicker::HandleMessage_SelectPartyMemberUnderCursorMessage` (0x00768AE0), a click on the picker's
/// stage: nothing while the mode opens (+0xA0, 0x00768AE3) or closes (+0xA1, 0x00768AF0) (`phase`), nothing unless the
/// party's `PartyPickerGUIStatus` (party +0x74, `status`) is [`PP_GUI_STATUS_USE`] (0x00768B0E), nothing while the
/// pointer is over the interface (`over_gui`, the GUI system's slot 0x11C at 0x00768B26), nothing where no entry is
/// under the cursor (`under`, `PickEntryUnderCursor` 0x007675B0 at 0x00768B2F,
/// [`crate::gui::panels::party::pick_entry_under_cursor`]); else the entry toggled ([`picker_toggle`]: `DeselectEntry`
/// 0x007661B0 at 0x00768B66, `SelectEntry` 0x00766040 at 0x00768B50). True where it changed; the handler answers
/// handled either way (`MOV AL, 0x1` at 0x00768B5D and 0x00768B73).
///
/// Left: the mouse-over tint redrawn after (`RedrawMouseOverTint` 0x007658E0 at 0x00768B57 and 0x00768B6D, for any
/// entry but the leader's): `SetTint` with an amount of 0, which puts back the pointed entry's untinted look after the
/// toggle's `RefreshTint`. An entry the click changes (state 1 or 2) has an amount of 0 from `RefreshTint` already
/// ([`crate::game::party::picker_entry::refresh_tint`]), so nothing shows; only an unavailable entry's (3) differs, and
/// that is the mouse-over tint the update gives the pointed entry, which the host's stage does not draw (it tints by
/// state alone).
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

/// `GameModePartyPicker::DeselectEntry` (0x007661B0): a chosen entry (its +8 of 1, 0x007661CE) made available (2), its
/// slot of the four given -1 ([`PICKER_FREE`]; the four-slot array does not shrink and the other slots do not move)
/// and the count (+0xA2) one less. Whether it was chosen. The pose, the sound set and the tint follow the entry's
/// state on the host's stage.
fn deselect_entry(chosen: &mut [u32], who: u32) -> bool {
    let Some(at) = chosen.iter().position(|&c| c == who) else {
        return false;
    };
    chosen[at] = PICKER_FREE;
    true
}

/// `GameModePartyPicker::SelectEntry` (0x00766040): nothing where four are chosen already (the count +0xA2, `JGE` at
/// 0x00766050); else the entry chosen (its +8 := 1, 0x0076605D), its creature's portrait rendered again unless the
/// party is in camp (`CCParty::IsInCamp` 0x0062F250 at 0x00766071, `CCCreature::UpdatePortrait` 0x006AE2D0 at
/// 0x0076608A: a [`crate::gui::PortraitRender`] told), and the first free slot of the four (the loop at 0x00766111, the
/// first -1) given it (0x00766173, the entry's +0x24 at 0x0076618A). `chosen` is the mode's four slots as
/// [`picker_start`] makes them, each free one [`PICKER_FREE`], so a count below four always finds a free slot there;
/// only a list handed in shorter than four (none the picker makes) has the entry put after its end. Whether it was
/// chosen. The pose (the clone's AddAnimation at blend -2.0, 0x007660B2), the AddSound at most once in 0.1 s
/// (0x007660F2), the crust effect (`PlaceEffect` 0x00765F90) and the tint (`RefreshTint` 0x00765830) follow the
/// entry's state on the host's stage.
pub fn select_entry(world: &mut World, chosen: &mut Vec<u32>, who: u32) -> bool {
    if chosen.iter().filter(|&&c| c != PICKER_FREE).count() >= PICKER_MOST {
        return false;
    }
    if !crate::game::party::membership::in_camp(world) {
        world.tell(crate::gui::PortraitRender { creature: who }); // CALL 0x006AE2D0 at 0x0076608A
    }
    match chosen.iter().position(|&c| c == PICKER_FREE) {
        Some(at) => chosen[at] = who,
        None => chosen.push(who),
    }
    true
}

/// `GameModePartyPicker::HandleMessage_UnselectPartyMemberMessage` (0x00767100), a portrait's click
/// (UnselectPartyMember `slot`): only while the status (`Party.PartyPickerGUIStatus`, party +0x74) is
/// [`PP_GUI_STATUS_USE`] (0x0076713E), the entry whose slot (+0x24) is the message's (+4, 0x007671B1), when it is not
/// the party leader's (the entry's +0x10, 0x007671BC, [`crate::game::party::membership::leader`] as `BuildEntries`
/// marks it) and its state (+8) is chosen (1, 0x007671C2: not locked, [`picker_state`]), is deselected
/// ([`deselect_entry`], `DeselectEntry` at 0x007671D3). True where one was; where none was the handler plays
/// [`PICKER_CLICK`] (0x007671FE), which the caller does. The handler answers handled either way (`MOV AL, 0x1` at
/// 0x00767214).
pub fn handle_message_unselect_party_member_message(
    world: &World,
    chosen: &mut [u32],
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
                && who != crate::game::party::membership::leader(world.party_state())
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

/// Remove All (`HandleMessage_ClearPartyPickerMessage` 0x00767230): the unselect of slots 0 to 3 in turn; the hero and
/// the locked stay, and the others' slots are left free. Answers how many slots deselected nothing, each of which plays
/// [`PICKER_CLICK`] (the unselect handler's, called per slot at 0x00767284).
pub fn picker_clear(world: &World, chosen: &mut [u32], locked: &[u32], status: i32) -> usize {
    (0..PICKER_MOST)
        .filter(|&slot| !handle_message_unselect_party_member_message(world, chosen, locked, status, slot))
        .count()
}

/// An event to the module, its creator, queued with no delay: `AIMaster::AddEventDeltaTime(0, 0, module, module, 10,
/// event)` (0x0064ACE0), as the party picker's accept makes its three (`GameModePartyPicker::ApplyPartyChanges`
/// 0x00766C10, the calls at 0x00766EC7, 0x00766FDA and 0x00767033) and the death screen its one (0x0076E4A3). A queued
/// event: only `AIMaster::Update` (0x0064AF00) delivers it, so it waits for a frame that runs the world.
fn queue_event(world: &mut World, kind: i32, object: Option<u32>) {
    let module = world.module();
    let e = super::game_mode_controller::module_event(module, kind, object.into_iter().collect(), Vec::new());
    world.add_event_now(module, e);
}

/// `GameModePartyPicker::ApplyPartyChanges` (0x00766C10), over the picker's own entry states (`StageEntry::state`):
/// each entry (`offered`, in its order) in state 2 is set AVAILABLE (`SetFollowerState`) and DROPPED queued; each
/// chosen slot (0..4) whose entry is in state 1 (`ACTIVE`, never `LOCKED_ACTIVE` 7) has ADDED queued in slot order;
/// then PARTYPICKER_CLOSED. The slots order the ADDED events alone: a member already active keeps its place, and
/// where a joining one goes is `CCParty::Add`'s (0x00637560, by rank).
/// Nothing is set on the picked: the scripts make them ACTIVE (module_core's 66 sets IN_PARTY, whose plot script runs
/// WR_SetFollowerState(ACTIVE)); the dropped are AVAILABLE here, and 67's IN_CAMP case puts them in camp. Each dropped
/// first lets its portrait go where the party is not in camp (`CCParty::IsInCamp` 0x0062F250,
/// `CCCreature::ReleasePortrait` 0x0069F470: a [`crate::gui::PortraitRelease`] told). Escape raises nothing.
pub fn picker_submit(world: &mut World, offered: &[u32], chosen: &[u32]) {
    for &o in offered {
        if submit_state(world, chosen, o) == AVAILABLE {
            if !crate::game::party::membership::in_camp(world) {
                world.tell(crate::gui::PortraitRelease { creature: o });
            }
            crate::game::party::membership::set_follower_state(world, o, AVAILABLE);
            queue_event(world, PARTYMEMBER_DROPPED, Some(o));
        }
    }
    for &o in chosen.iter().take(PICKER_MOST) {
        if o != PICKER_FREE && submit_state(world, chosen, o) == ACTIVE {
            queue_event(world, PARTYMEMBER_ADDED, Some(o));
        }
    }
    queue_event(world, PARTYPICKER_CLOSED, None);
}

/// Supply the receiver and EVENT_TYPE_POPUP_RESULT for the popup layer's script dialog handler (0x007098C0).
/// The host delivers the event at once on the module. None without a module (`GetModule` 0x005D4FC0
/// null, the JZ at 0x007098F8): the handler then does nothing at all, neither the event nor the box's closing
/// (`DialogBoxClosedMessage`, sent only after the delivery, 0x007099CA).
pub fn popup_result(world: &World, owner: u32, row: i32, button: i32, input: &str) -> Option<(u32, EventData)> {
    let module = world.module();
    if module == OBJECT_INVALID || world.get(module).is_none() {
        return None;
    }
    let creator = crate::game::party::selection::controlled(world.party_state());
    let event = crate::scripting::event_types::popup_result::script_dialog_result(creator, owner, row, button, input);
    Some((module, event))
}

/// What entering `mode` does to the save proxy's saving flag (`SaveLoadProxy` +0x58), read from each mode's
/// constructor, which sets its two bytes at +0x68 (off) and +0x69 (on), and `GameMode::Enter` (0x00694AE0), which sets
/// the flag to 0 if +0x68 is set, else to 1 if +0x69 is, else leaves it (then `PublishSavingEnabled`, 0x006CB6F0):
///
/// - off: combat (0x0076E9E8), dead (0x0076E0D6), dialogue (0x006910AD), cutscene (0x00692910), pregame (0x0064D5EA),
///   loading (0x006C5874) and movie (0x006DC619);
/// - on: explore (0x00713EAF);
/// - unchanged, so whatever the mode before left: the full-screen GUI, fly cam, fixed, character generation and the
///   party picker (none of their constructors writes either byte).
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

/// Captured's OK (`GameModeDead::HandleMessage_DeathResurrectPartyMessage`, 0x0076E400): DEATH_RES_PARTY (0x3D at
/// 0x0076E48D) queued with no delay (`AddEventDeltaTime(0, 0, …)` 0x0064ACE0 at 0x0076E4A3), creator and target the
/// module (0x0076E48B, 0x0076E48C), object 0 the controlled creature (`GetControlledCreature` 0x00694990 → 0x005D5CC0:
/// the selection's first, a creature alone, which is not always the hero; `SetObject(0, …)` at 0x0076E483); nothing at
/// all without one (`JZ` at 0x0076E442). True where it was queued. Only the death mode answers the message (the handler
/// is `GameModeDead`'s), and it answers handled either way (`MOV AL, 0x1` at 0x0076E4A8).
pub fn death_resurrect(world: &mut World) -> bool {
    if world.game_mode_controller().mode() != GameMode::Dead {
        return false;
    }
    let controlled = crate::game::party::selection::controlled(world.party_state());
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
/// 0x0076E309, `CloseDeathScreen` 0x00610A90, `CloseScene(0x13)`: the scene is up while the mode lasts, so its Close
/// runs, [`gui_death_close`], and the movie's hint text goes with it), then every full-screen screen popped (slot +0x40
/// at 0x0076E31C, `PopAllFullScreens` 0x0060F240, `crate::interface::tree::Tree::pop_all_full_screens`): a load screen
/// the death screen pushed over itself goes too. The scene is the mode's
/// ([`crate::interface::tree::Tree::screen_open`](crate::gui::tree::Tree::screen_open)'s `deathscreen`), down once the
/// mode is another.
///
/// Left: the input group `GameModeDead` taken from the game mode's slot (`InputModes::Deactivate` 0x00890DB0 at
/// 0x0076E347), which the host's switch does for every mode's leave ([`crate::input::contexts::mode_group`]); and
/// `GameMode::Leave` (0x006945A0 at 0x0076E364), the time-in-mode tally (`s_timeInModes` 0x00C35140) and the `GameMode`
/// token's clear, which nothing in play reads.
pub fn game_mode_dead_leave(interface: &mut Interface, tree: &mut crate::gui::tree::Tree) {
    gui_death_close(interface);
    tree.death_hint.clear();
    tree.full_screens.pop_all();
}

/// Whether the full-screen screens up are the death screen's own, which ask no GUI mode: the death movie's Load game
/// sends `PushGUIScreenMessage` (0x00610D20), whose `ShowAndPushScene` (0x00610CE0) shows the scene and pushes its id
/// and no more, where `SetFullScreenGUIMessage` (0x0060B260) asks `SetGameMode(3)`. So the mode stays `GameModeDead`
/// under the load screen, and its leave ([`game_mode_dead_leave`], 0x0076E2D0) runs only when the game goes on (a load,
/// the party raised), popping that screen. `kept` is the last answer: screens that came up under the dead mode stay its
/// own until none is up, through the close the leave gives them in the mode that follows.
pub fn pushed_over_death(kept: bool, mode: GameMode, any_screen: bool) -> bool {
    any_screen && (kept || mode == GameMode::Dead)
}
