//! The party's selection as a set, and the party's lists the exe keeps beside it: the box select's replacement of the
//! whole selection (`CCParty::SetSelection(list)` 0x00635630), the append (0x006355A0), select-all-controllable
//! (0x00635860), the selection less the creatures under a set of effect flags (0x006360C0), the rooms the active
//! members stand in (0x00635FD0, 0x00637460), the party picker's entries (0x00638580) and the controlled creature's area
//! (`CCPlayer::GetControlledCreatureAreaId` 0x0069D320). The single-creature entry (0x006368F0), the click's select and
//! the cycling are in `party.rs`.
//!
//! The exe keeps the selection twice (+0x184 the ids, +0x194 the creatures) and keeps them in step with
//! `RebuildSelectionIds` (0x00634260), `RebuildSelectedCreatures` (0x00635B40), `FillSelectedCreatures` (0x00635A90) and
//! `VectorUniqueDifference` (0x006353D0); here the selection is one list of ids ([`crate::game::party::selection::selection`] drops
//! the ones that no longer exist), so those four have nothing left to do.

use crate::game::party::follow;
use crate::game::party::membership::for_script_set_party_leader;
use crate::game::party::membership::in_party;
use crate::game::party::membership::is_creature;
use crate::game::party::membership::leader;
use crate::game::party::membership::members;
use crate::game::party::membership::members_in_order;
use crate::game::party::party_bar::BAR_SLOTS;
use crate::game::party::party_bar::party_bar;
use crate::game::party::player::set_controlled;
use crate::game::party::selection;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// The selection replaced by `ids` (`CCParty::SetSelection(list, clearFirst)` 0x00635630, the box select's release; its
/// caller keeps the order of the list). Nothing happens, and false, for an empty list or when any id has no creature
/// (checked before anything is touched). With `clear_first` the old selection is dropped; either way each id is
/// appended once, in the list's order. Then the selected creatures' observer runs (slot +0x24 of +0x194 at 0x00635849,
/// `CCParty::OnSelectionChanged` 0x00637220), whether or not the list changed anything: control is the selection's first,
/// with the old and new creature's AI levels given again and the new one's area made current where it differs
/// ([`crate::game::party::player::set_controlled`]). No ON_SELECT is raised.
pub fn set_selection_list(world: &mut World, ids: &[u32], clear_first: bool) -> bool {
    if ids.is_empty() || ids.iter().any(|&o| !is_creature(world, o)) {
        return false;
    }
    let old = crate::game::party::selection::controlled(world);
    if clear_first {
        world.party_state.selection.clear();
    }
    for &o in ids {
        if !world.party_state.selection.contains(&o) {
            world.party_state.selection.push(o);
        }
    }
    world.party_state.selection_changed = true;
    crate::game::party::player::set_controlled(world, old);
    true
}

/// One creature appended to the selection unless it is there (`CCParty::AppendToSelection` 0x006355A0): false for an id
/// with no creature. Control stays with the first selected.
pub fn append_to_selection(world: &mut World, o: u32) -> bool {
    if !is_creature(world, o) {
        return false;
    }
    if !world.party_state.selection.contains(&o) {
        world.party_state.selection.push(o);
        world.party_state.selection_changed = true;
    }
    true
}

/// Every controllable, living member of the active party not yet selected appended, in the party's order
/// (`CCParty::SelectAllControllable` 0x00635860: the active list +0x234, a creature with +0x7F9 set and slot +0x1D0 = 0).
pub fn select_all_controllable(world: &mut World) {
    for o in members_in_order(world) {
        if !world.party_state.selection.contains(&o) && selectable(world, o) {
            append_to_selection(world, o);
        }
    }
}

/// The selected creatures whose effect flags do not meet `mask` (`CCParty::GetSelectionFiltered` 0x006360C0 over
/// +0x194; `EffectsHolder::GetEffectsFlags` 0x00A64740): the movers of a group order (mask 0x81) and the primary click's
/// (0x80).
pub fn selection_filtered(world: &World, data: Option<&dyn Data>, mask: i32) -> Vec<u32> {
    crate::game::party::selection::selection(world)
        .into_iter()
        .filter(|&o| crate::game::effects::effects_flags(world, data, o) & mask == 0)
        .collect()
}

/// The rooms the active members stand in, each once and none of -1 (`CCParty::GatherMemberRooms` 0x00635FD0; with its
/// flag the exe first refreshes each member's room, the host's to do before asking). The room of an object is the
/// host's ([`Data::object_rooms`]); the member's own is the first it answers.
pub fn member_rooms(world: &World, data: &dyn Data) -> Vec<i32> {
    crate::world::rooms::gather_member_rooms(&members_in_order(world), |o| {
        data.object_rooms(world, o).first().copied().filter(|&r| r != -1)
    })
}

/// Whether an object is in a room an active member stands in (`CCParty::IsObjectInMemberRoom` 0x00637460): its own room
/// (+0x150) is one of theirs, or the object its slot 0x24 answers has either of its two rooms (+0x6A8, +0x6AC) among
/// them. Slot 0x24 is `AsPlaceable`: only `CCPlaceable`'s vtable (0x00B1C084) has `Stub::ReturnThis` 0x0079AF30 there (at
/// 0x00B1C0A8), every other class read (creature, item, trigger, waypoint, area, module, sound, effects) the null stub
/// 0x004137B0, so the two rooms are a placeable's. [`Data::object_rooms`] answers the object's own room first and those two
/// after it.
pub fn is_object_in_member_room(world: &World, data: &dyn Data, o: u32) -> bool {
    let rooms = member_rooms(world, data);
    data.object_rooms(world, o).iter().any(|r| rooms.contains(r))
}

/// `CCModule::CurrentArea` (0x005FE470): the module's shared character stage while it is switched to ([`World::stage_area`]: +0x388 set
/// and its byte +0x45C nonzero, 0x005FE481), else the area of the player's controlled creature (0x005FE49A through slot 0xA0), and 0
/// (none) with no player or no controlled creature (0x005FE4A7).
pub fn current_area(world: &World) -> Option<u32> {
    world.stage_area.or_else(|| {
        world
            .get(crate::game::party::selection::controlled(world))
            .map(|c| c.area)
    })
}

/// `CClientExoApp::GetControlledCreatureArea` (0x005D6B30): the controlled creature (`GetControlledCreature` 0x005D5CC0,
/// a creature alone), its area id (+0x254, `GetControlledCreatureAreaId` 0x005D5CD0) and that id as an area
/// (`GetAreaById` 0x005D5960: an object of the area type, else null). None where any of them is missing.
pub fn get_controlled_creature_area(world: &World) -> Option<u32> {
    world
        .get(controlled(world))
        .filter(|c| c.kind == crate::world::state::object::ObjectType::Creature)
        .map(|c| c.area)
        .filter(|&a| {
            world
                .get(a)
                .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Area)
        })
}

/// `ScriptBackend::GetControlledArea` (0x0062FD10): the controlled creature's area, none with an empty party list (the
/// active list's `JZ`s at 0x0062FD19 and 0x0062FD26), no such creature (`GetCreatureById` 0x005D58C0, a creature alone:
/// `JZ` at 0x0062FD4A) or a creature in no area (`CCObject::Area` 0x00695180, the tail jump at 0x0062FD51: [`World::area`]).
/// The exe answers 0 for each, and the script commands then do nothing.
pub fn get_controlled_area(world: &World) -> Option<u32> {
    if members(world).is_empty() {
        return None;
    }
    let creature = controlled(world);
    world
        .get(creature)
        .filter(|c| c.kind == crate::world::state::object::ObjectType::Creature)?; // CALL 0x005D58C0 at 0x0062FD43
    world.area(creature) // JMP 0x00695180 at 0x0062FD51
}

// #34: control and selection, as lib-agent-2 read the exe (DAOLib dev/PARTY.md, "Control and
// selection, as the engine runs it", 2026-10-18): the selection is a list on the party (+0x184);
// control is its first entry, derived on every change (CCParty::SetSelection 0x006368F0 and its
// observer 0x00637220); the leader (+0x1E8) is apart and doesn't move with a switch. SetSelection
// takes any creature, in the party or not (SetPrimaryControlled's). A switch gives the new
// controlled creature AI level 4 and the old one 3 (2 in a fight) through
// CCCreature::UpdateAILevel, keeps both command queues, and focuses the camera (the host's).
// EVENT_TYPE_ON_SELECT (89) comes only from a click's select (Party::Select 0x00639E50). The
// selection is replaced where the engine replaces it: the controlled creature leaving the active
// party (0x006377E0: the first active member made the selection), a selected one dying (Deselect
// 0x00639DB0), made uncontrollable (0x00636C00).
// Departures: a destroyed creature drops out when the selection is read. An empty selection is the
// engine's: nobody controlled (-1), no hero in its place (lib-agent-2, 2026-10-19,
// scratch/lib-agent-2-sel-start.md: the selection starts as [hero] at a new game's join, the hero's
// SetFollowerState(hero, ACTIVE) -> 0x00637560 -> SetSelection 0x006376BB (`RestoreState` 0x006A8AC0 as the hero is made;
// 0x0069E015 in `CreateHeroFromChargen` 0x0069DF10 is the import's alone, its one caller 0x006D19E4), and at a load
// as the saved SavegameSelectedCharacter, 0x00638560 from 0x006C8276).

/// script.ldf's `EVENT_TYPE_ON_SELECT`.
pub const ON_SELECT: i32 = 89;

/// The selection as it stands: the selected creatures that still exist, in the order selected;
/// empty where none is (nobody controlled).
pub fn selection(world: &World) -> Vec<u32> {
    world
        .party_state
        .selection
        .iter()
        .copied()
        .filter(|&o| is_creature(world, o))
        .collect()
}

/// The creature the player controls (`GetMainControlled`, the observer's CCPlayer+0x5C 0x00637329; `ControlledCreatureId` 0x00606F10,
/// -1 with no client app, reads the same):
/// the selection's first, OBJECT_INVALID (the engine's -1) where none is selected. It is the party
/// follow's leader.
pub fn controlled(world: &World) -> u32 {
    selection(world).first().copied().unwrap_or(OBJECT_INVALID)
}

/// A load's restore of the selected character (0x00638560, from 0x006C8276 after the party is
/// placed): SetSelection(saved) unless it is -1, with no controllable or alive test; a saved -1
/// leaves what the roster's joins selected. The leader is `SavegamePartyLeader`'s, given to
/// `ForScript_SetPartyLeader` as a script's is (`CCParty::Load`, 0x00637ED3-0x00637EDD): an id naming no creature
/// changes nothing, and the talk table follows the restored leader's gender.
pub fn restore_selected(world: &mut World, saved: u32, leader: u32) {
    for_script_set_party_leader(world, leader); // CALL 0x00636180 at 0x00637EDD
    if saved != OBJECT_INVALID {
        set_selection(world, saved, false);
    }
}

/// The selection made one creature (`CCParty::SetSelection` 0x006368F0): false where it already is just that. Control passes
/// to it, each AI level given; no command is cleared, no event raised. With `click` (the callers `CycleSelection` 0x00636CD0, its
/// call at 0x00636DFB, and `Select` 0x00639E50, its call at 0x00639F02, pass 1) and the id's creature found, the Click is played
/// (`PlayGUISound(`[`SELECTION_CLICK`]`, "Click")`, 0x00636B9D: the found byte is 1 and the click argument is 1; a selection
/// that was already just that creature returns before it, 0x00636A41), asked of the host as the scripts' sounds are.
pub fn set_selection(world: &mut World, o: u32, click: bool) -> bool {
    if world.party_state.selection == [o] {
        return false;
    }
    let old = controlled(world);
    // Any creature (step 4: id not -1 and a creature), in the party or not.
    world.party_state.selection = if is_creature(world, o) { vec![o] } else { Vec::new() };
    world.party_state.selection_changed = true;
    // The old first creature's triggers are told it is no longer the controlled (slot 0x1E8 with 1, 0x00636A1B) and the new
    // one's that it is (slot 0x1E4 with 1, 0x00636B05): of the triggers a creature holds (+0xBA8) only the music volumes act
    // on it (`CCTriggerAudioMusicVolume` 0x00799A80 and 0x00799380; the script, trap and transition triggers' slots are
    // no-ops, 0x00455850), and those the host keeps, so it is told by this count.
    world.party_state.selection_serial += 1;
    // `RefreshInputEffectGroups` (0x0069F200) on the creature selected: only where the id's creature was found.
    if is_creature(world, o) {
        world.party_state.input_group_refreshes.push(o);
    }
    // The training session's step for taking another character (`TutorialControl::SendEvent(0x424, 0)`, CALL at 0x00636B73), when
    // the id is not -1 and not the leader (0x00636B4C-0x00636B6A).
    if o != crate::scripting::value::OBJECT_INVALID && o != leader(world) {
        crate::gui::tutorials::queue_training_event(world, SELECTED_ANOTHER);
    }
    set_controlled(world, old);
    // The follow's catch-up is reset (`PartyFollow::ResetCatchUp`, at 0x00636B91), whatever the id.
    follow::reset_catch_up(world);
    // 1 only where the id's creature was found (the byte set at 0x00636B1B, after 0x00636A9F; the answer returned at
    // 0x00636B9D): -1 or a non-creature clears the selection and answers 0.
    let found = is_creature(world, o);
    if found && click {
        world.interface.sounds.push(crate::gui::sound::SoundRequest::Gui {
            row: SELECTION_CLICK,
            column: "Click",
        });
    }
    found
}

/// The creatures `RefreshInputEffectGroups` (0x0069F200) was called on since the host last asked, in order: the host runs
/// [`crate::game::creature_update::refresh_input_effect_groups`] on its input modes for each.
pub fn take_input_group_refreshes(world: &mut World) -> Vec<u32> {
    std::mem::take(&mut world.party_state.input_group_refreshes)
}

/// The interface sound row `SetSelection` (0x006368F0) plays: `PlayGUISound(0x2B, "Click")`.
pub const SELECTION_CLICK: i32 = 0x2B;

/// `EVENT_TYPE_TRAINING_SELECT_CHARACTER`'s number (1060): what a selection other than the leader's sends the training mode.
const SELECTED_ANOTHER: i32 = 0x424;

/// Whether a creature may be selected (Party::Select's test, and the cycling's): controllable
/// (+0x7F9) and alive. Who is offered (the party's members) is the callers'.
fn selectable(world: &World, o: u32) -> bool {
    world.get(o).is_some_and(|c| {
        c.kind == ObjectType::Creature
            && !world.creature_dead(o)
            && c.state.get("controllable").copied().unwrap_or(1) != 0
    })
}

/// #34: a creature dead (the death's Deselect, 0x00639DB0, DAOLib dev/COMBAT.md): out of the
/// selection where several are selected; the only one selected gives way to the next character
/// (`select_next`), and with none such stays selected, the corpse controlled. The engine's gate
/// (0x007AB49D-0x007AB4C2) is the creature's `IsInParty` byte +0x504, set at 0x006BD51E-0x006BD52E to
/// `CCParty::IsInParty(id)` (0x00631830) == 1, the follower state ACTIVE (DAOLib dev/PARTY.md, "The run/walk
/// toggle, the creature flag byte +0x504 ..." 4d425e0): here [`in_party`] (the hero, ACTIVE and LOCKED_ACTIVE:
/// `IsInParty` is only "the active party's list +0x234 holds the id" (0x00631835-0x0063183B), and SetFollowerState
/// 0x0063B9A0 puts states 1 and 7 alike into that list, 0x00637560; DAOLib dev/PARTY.md, the follower states).
pub fn on_death(world: &mut World, o: u32) {
    if in_party(world, o) {
        deselect(world, o);
    }
}

/// A click's select (Party::Select 0x00639E50; `SelectCharacterMessage`'s handler 0x00639F90 is `Select(id, 0)`), of a controllable living creature: `add` false makes
/// it the selection, so controlled, and sends it ON_SELECT (89, the id its creator and its target, no object); `add`
/// true (Shift) appends it (`AppendToSelection` 0x006355A0), or takes it out where others are selected, control kept.
pub fn select(f: &mut crate::scripting::commands::Functions<'_>, o: u32, add: bool) -> bool {
    let world = &mut *f.world;
    // The Shift path takes a selected creature out whether or not it is still selectable (0x00639EB9, then 0x00639ED7),
    // where more than one is selected (+0x184's size, 0x00639EBB-0x00639ED4): the selection as read, the exe's list holding
    // no id whose creature is gone ([`deselect`]).
    let selected = selection(world);
    if add && selected.contains(&o) {
        if selected.len() > 1 {
            deselect(world, o);
        }
        return true;
    }
    if !selectable(world, o) {
        return false;
    }
    if add {
        selection::append_to_selection(world, o); // CALL 0x006355A0 at 0x00639EF0
        return true;
    }
    // SetSelection answering nonzero (0x00639F09 not taken) sends ON_SELECT, a new `CScriptEvent` (0x0069BAC0) with its
    // type (+0x20), creator (+0x24) and target (+0x28) set (0x00639F34-0x00639F4A) and its data arrays left empty.
    if set_selection(world, o, true) {
        let mut event = crate::scripting::events::EventData::new(ON_SELECT);
        event.creator = o;
        event.target = o;
        // `CCObject::RunEventScript` (0x00639F58, `CALL 0x00698960`): the script runs inside the select, not at the frame.
        f.run_event_script(o, event);
    }
    true
}

/// `GameModeExplore::HandleMessage_SelectPartyMemberUnderCursorMessage` (0x0070C0B0): the cursor's object (explore+0xCC,
/// the hover `UpdateCursor` 0x0070F270 keeps) is selected as a click selects it ([`select`], `CALL 0x00639E50`), the
/// message's byte (+4, the `1` of `SelectPartyMemberUnderCursorMessage 1`, bound with Shift) as `add`. The message is
/// handled whatever the select answers (`MOV AL,0x1` at 0x0070C0D2), so a member the select refuses is not passed on.
pub fn handle_message_select_party_member_under_cursor_message(
    f: &mut crate::scripting::commands::Functions<'_>,
    object: u32,
    add: bool,
) -> bool {
    select(f, object, add);
    true
}

/// `CCParty::Deselect` (0x00639DB0): nothing for a creature not selected (its own `VectorContains` test at 0x00639DC5, then
/// the creature looked up, 0x00639DD9); with more than one selected (0x00639DF5) it is taken out (0x00639E13, 0x00639E2C),
/// else the selection cycles to the next character (`CycleSelection(1)`, 0x00639DFE). Its callers need not test the
/// selection first. Taken out, the selected creatures' observer runs (slot +0x24 at 0x00639E38, `OnSelectionChanged`
/// 0x00637220): where it was the first, control passes to the next first ([`set_controlled`]).
///
/// The selection counted and kept is the one read ([`selection`]: the creatures that exist). The exe's two lists hold no
/// id whose creature is gone: a member destroyed is taken out of them (`~CCCreature` 0x006BAFE0 -> `CCParty::Remove`
/// 0x006377E0, [`remove_destroyed`]), and the observer rebuilds the ids from the creatures (`RebuildSelectionIds`
/// 0x00634260). Paragon's stored list drops the id of a selected creature outside the active party, which `Remove` does not
/// touch, only when read, so it is not counted here and goes as the list is written.
///
/// Not ported: its answer (AL 1 where it acted, 0x00639E05 and 0x00639E3C, else 0), which no caller reads (0x00639EE0,
/// 0x006A5F6A, 0x00712D81, 0x007AB4C7); the second list (+0x194, 0x00639E2C), the selection being kept once.
pub fn deselect(world: &mut World, o: u32) {
    let s = selection(world);
    if !s.contains(&o) {
        return;
    }
    if s.len() > 1 {
        let old = controlled(world);
        world.party_state.selection = s.into_iter().filter(|&c| c != o).collect();
        world.party_state.selection_changed = true;
        set_controlled(world, old);
    } else {
        select_next(world, 1);
    }
}

/// The step `SelectNextCharacterMessage`'s handler hands `CCParty::CycleSelection` (`MOV dword ptr [ESP + 0x4], 0x1` at 0x00636E20).
pub const CYCLE_NEXT: i32 = 1;
/// The step `SelectPreviousCharacterMessage`'s handler hands it (`MOV dword ptr [ESP + 0x4], 0xffffffff` at 0x00636E30).
pub const CYCLE_PREVIOUS: i32 = -1;

/// The next (`step` 1) or previous (-1) character made the selection (0x00636CD0, `CycleSelection(1)` / `(-1)` by the handlers of
/// `SelectNextCharacterMessage` 0x00636E20 and `SelectPreviousCharacterMessage` 0x00636E30), from the
/// controlled creature along the bar, past the uncontrollable and the dead; nothing where the
/// controlled creature is not on the bar (nobody controlled, or a fifth member), as the exe's
/// index of -1 (0x00636D35) returns. Wrapping round to the controlled creature itself changes
/// nothing: it stays selected, a corpse if it is one.
pub fn select_next(world: &mut World, step: i32) {
    let mut party = members_in_order(world);
    party.truncate(BAR_SLOTS);
    let n = party.len() as i32;
    let Some(at) = party.iter().position(|&o| o == controlled(world)) else {
        return;
    };
    let at = at as i32;
    // Wrapping round reaches the controlled creature itself, taken before any test (0x00636D98): the selection collapses to it.
    let controlled = controlled(world);
    if let Some(next) = (1..=n)
        .map(|i| party[(at + step * i).rem_euclid(n) as usize])
        .find(|&o| o == controlled || selectable(world, o))
    {
        set_selection(world, next, true);
    }
}

/// Select all, a toggle (`CCParty::HandleMessage_ToggleFullPartySelectMessage` 0x00636E40): where as many are selected
/// as the active party has living members, the selection collapses to its first (`SetSelection(first, 0, 1)`, no
/// Click), or stays empty where both are none; else every controllable living member is appended
/// (`SelectAllControllable` 0x00635860).
pub fn select_all(world: &mut World) {
    let living = members_in_order(world)
        .into_iter()
        .filter(|&o| world.get(o).is_some() && !world.creature_dead(o))
        .count();
    let s = selection(world);
    // The toggle compares the selection's size with the living count, not membership (CMP at 0x00636ECB, JNZ to
    // SelectAllControllable): a dead member selected, or no living member with someone selected, gives the append branch.
    if s.len() == living {
        if let Some(&first) = s.first() {
            set_selection(world, first, false); // ToggleFullPartySelect's call, 0x00636F0D
        }
        return;
    }
    selection::select_all_controllable(world); // 0x00636F39
}

/// F1 to F4 (`CCParty::HandleMessage_SelectPartyMemberIndexMessage` 0x00639FB0): the message's slot (its word at +4,
/// 0x00639FBA) names the party bar's member there (+0xC8, [`party_bar`]: a summoned creature or a missing one takes no
/// slot), which is selected as a click selects it ([`select`], `CALL 0x00639E50` at 0x0063A00C), the message's byte at +6
/// (0x0063A002, Shift's "Inclusive" bindings) adding it. A slot past the bar's members selects no one (`JNC` at
/// 0x00639FE3; the exe's empty slot holds -1, which `Select` finds no creature for). The message is always taken
/// (`MOV AL, 0x1` at 0x0063A014).
pub fn handle_message_select_party_member_index_message(
    f: &mut crate::scripting::commands::Functions<'_>,
    index: u16,
    add: bool,
) -> bool {
    if let Some(&member) = party_bar(&*f.world).members.get(usize::from(index)) {
        select(f, member, add);
    }
    true
}

/// `CCCreature::ForScript_SetControllable` (0x006A5F40), which the script command (0x00660FF0) and a save's load of a
/// creature (`CCCreature::LoadFromStruct` 0x006BE980, the call at 0x006BEEA1 with SavegameCreatureControllable) both call:
/// the creature's controllable byte (+0x7F9), and for one made uncontrollable the party's Deselect of it (0x006A5F65), then,
/// where nobody is controlled after it (0x006A5F79), the first living controllable member of the active party selected
/// (`SelectFirstControllable` 0x00636C00).
pub fn for_script_set_controllable(world: &mut World, o: u32, controllable: bool) {
    let Some(c) = world.get_mut(o) else { return };
    c.state.insert("controllable", controllable.into());
    if controllable {
        return;
    }
    // CCParty::Deselect with the id whenever the party exists: it tests the selection itself.
    deselect(world, o); // CALL 0x006A5F65
    if controlled(world) == OBJECT_INVALID {
        // SelectFirstControllable 0x00636C00: with none found the loop ends and returns at 0x00636C2B; the
        // SetSelection(-1) tail (0x00636CAE) cannot be reached, so nothing is selected or reset.
        if let Some(first) = members_in_order(world) // 0x00636C00, called at 0x006A5F80
            .into_iter()
            .find(|&p| selectable(world, p))
        {
            set_selection(world, first, true); // 0x00636CA6, SelectFirstControllable's SetSelection(id, 1, 1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::ai_level::AI_CONTROLLED;
    use crate::ai::ai_level::AI_MEMBER;
    use crate::ai::ai_level::ai_level;
    use crate::ai::ai_level::update_all_ai_levels;
    use crate::game::combat::tests::call;
    use crate::game::party::membership::ACTIVE;
    use crate::game::party::membership::AVAILABLE;
    use crate::game::party::membership::in_pool;
    use crate::game::party::membership::join_new_game;
    use crate::game::party::membership::set_follower_state;
    use crate::game::party::player::controlled_area;
    use crate::game::party::tests_support::hero_a_b;
    use crate::game::party::tests_support::party_of_three;
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::scripting::commands::names::GET_MAIN_CONTROLLED;
    use crate::scripting::commands::names::GET_PARTY_LEADER;
    use crate::scripting::commands::names::IS_CONTROLLED;
    use crate::scripting::commands::names::SET_CONTROLLABLE;
    use crate::scripting::commands::names::SET_FOLLOWER_STATE;
    use crate::scripting::commands::names::SET_PARTY_LEADER;
    use crate::scripting::commands::names::SET_PRIMARY_CONTROLLED;
    use crate::scripting::value::Value::Int as I;
    use crate::scripting::value::Value::Object as O;
    use crate::world::state::object::ObjectType;

    /// The hero and two more creatures in an area of their own, both made active members.
    fn hero_and_two(w: &mut World) -> (u32, u32, u32, u32) {
        use crate::math::Vec3;
        let hero = w.hero();
        let area = w.add(ObjectType::Area, "x", "x", w.module(), Vec3::ZERO);
        crate::world::area_objects::add_to_object_lists(w, hero, area);
        let a = w.add(ObjectType::Creature, "a", "", area, Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", area, Vec3::ZERO);
        set_follower_state(w, a, ACTIVE);
        set_follower_state(w, b, ACTIVE);
        (hero, a, b, area)
    }

    /// The hero controlled alone, in an area of its own: the area.
    fn hero_in_an_area(w: &mut World) -> u32 {
        use crate::math::Vec3;
        let area = w.add(ObjectType::Area, "x", "x", w.module(), Vec3::ZERO);
        let hero = w.hero();
        crate::world::area_objects::add_to_object_lists(w, hero, area);
        w.party_state.selection = vec![hero];
        area
    }

    /// `ScriptBackend::GetControlledArea` (0x0062FD10): with the party's active list empty (`JZ`s at 0x0062FD19 and
    /// 0x0062FD26) there is no area, though the controlled creature stands in one.
    #[test]
    fn get_controlled_area_0x0062fd10_is_none_with_an_empty_party() {
        let mut w = World::default();
        hero_in_an_area(&mut w);
        let hero = w.hero();
        w.get_mut(hero).unwrap().state.insert("follower_state", 0);
        assert!(members(&w).is_empty());
        assert_eq!(controlled(&w), hero);
        assert_eq!(get_controlled_area(&w), None);
    }

    /// `ScriptBackend::GetControlledArea` (0x0062FD10): a controlled id that names no creature (`GetCreatureById`
    /// 0x005D58C0, `JZ` at 0x0062FD4A), gone or an object of another kind, gives no area.
    #[test]
    fn get_controlled_area_0x0062fd10_is_none_without_a_controlled_creature() {
        use crate::math::Vec3;
        let mut w = World::default();
        let area = hero_in_an_area(&mut w);
        let placeable = w.add(ObjectType::Placeable, "p", "", area, Vec3::ZERO);
        for id in [placeable, 99_999, OBJECT_INVALID] {
            w.party_state.selection = vec![id];
            assert!(!members(&w).is_empty());
            assert_eq!(get_controlled_area(&w), None, "controlled {id}");
        }
    }

    /// `ScriptBackend::GetControlledArea` (0x0062FD10): with a party and a controlled creature, the area its area id
    /// names (`CCObject::Area` 0x00695180, the tail jump at 0x0062FD51), the controlled one's and not the hero's.
    #[test]
    fn get_controlled_area_0x0062fd10_is_the_controlled_creatures_area() {
        use crate::math::Vec3;
        let mut w = World::default();
        let (hero, a, _, area) = hero_and_two(&mut w);
        let other = w.add(ObjectType::Area, "y", "y", w.module(), Vec3::ZERO);
        crate::world::area_objects::add_to_object_lists(&mut w, a, other);
        w.party_state.selection = vec![hero];
        assert_eq!(get_controlled_area(&w), Some(area));
        w.party_state.selection = vec![a, hero];
        assert_eq!(get_controlled_area(&w), Some(other));
    }

    /// `ScriptBackend::GetControlledArea` (0x0062FD10): a controlled creature whose area id names nothing, or an object
    /// that is not an area, is in no area (`CCObject::Area`'s `JZ` at 0x0069518C).
    #[test]
    fn get_controlled_area_0x0062fd10_is_none_for_a_creature_in_no_area() {
        let mut w = World::default();
        hero_in_an_area(&mut w);
        let hero = w.hero();
        let module = w.module();
        for not_an_area in [99_999, module] {
            w.get_mut(hero).unwrap().area = not_an_area;
            assert_eq!(get_controlled_area(&w), None, "area id {not_an_area}");
        }
    }

    /// `CCPlayer::GetControlledCreature` (0x0069D2E0): the object behind the player's controlled id (+0x5C, read at
    /// 0x0069D2E0), the selection's first.
    #[test]
    fn get_controlled_creature_0x0069d2e0_is_the_selections_first() {
        let mut w = World::default();
        let (_, a, b, _) = hero_and_two(&mut w);
        assert!(crate::game::party::selection::set_selection_list(&mut w, &[b, a], true));
        assert_eq!(controlled(&w), b);
        assert!(crate::game::party::selection::set_selection_list(&mut w, &[a, b], true));
        assert_eq!(controlled(&w), a);
    }

    /// `CCPlayer::GetControlledCreature` (0x0069D2E0): with no controlled id, or one no object answers (`GetGameObjectById`
    /// null, `JZ` at 0x0069D2F4), there is none; a caller then does nothing for it: `CCArea::RemoveObject` (0x0068B050)
    /// queues no EXIT (0x0068B0FE).
    #[test]
    fn get_controlled_creature_0x0069d2e0_is_none_without_an_object() {
        let mut w = World::default();
        let (hero, _, _, area) = hero_and_two(&mut w);
        w.party_state.selection.clear();
        assert_eq!(controlled(&w), OBJECT_INVALID);
        w.party_state.selection.push(0x7fff_0000);
        assert_eq!(controlled(&w), OBJECT_INVALID);
        assert!(w.get(controlled(&w)).is_none());
        assert!(!crate::scripting::events::queue_exit_of_removed(&mut w, hero, area));
    }

    /// `CClientExoApp::GetControlledCreatureId` (0x005D5CA0): the player's controlled id (+0x5C, read at 0x005D5CAA),
    /// the controlled creature and not the hero where another member is controlled.
    #[test]
    fn get_controlled_creature_id_0x005d5ca0_is_the_controlled_creature() {
        let mut w = World::default();
        let (hero, a, _, _) = hero_and_two(&mut w);
        w.party_state.selection = vec![a, hero];
        assert_eq!(controlled(&w), a);
        w.party_state.selection = vec![hero];
        assert_eq!(controlled(&w), hero);
    }

    /// `CClientExoApp::GetControlledCreatureId` (0x005D5CA0): with none controlled, OBJECT_INVALID (`OR EAX, -1` at
    /// 0x005D5CAE), never the hero in its place, though the hero is in the party.
    #[test]
    fn get_controlled_creature_id_0x005d5ca0_is_invalid_with_none_controlled() {
        let mut w = World::default();
        let (hero, _, _, _) = hero_and_two(&mut w);
        w.party_state.selection.clear();
        assert!(w.get(hero).is_some());
        assert_eq!(controlled(&w), OBJECT_INVALID);
    }

    /// `CClientExoApp::GetControlledCreatureArea` (0x005D6B30): the area named by the controlled creature's +0x254
    /// (`GetControlledCreatureAreaId` 0x005D5CD0), that of the controlled member and not the hero's.
    #[test]
    fn get_controlled_creature_area_0x005d6b30_is_the_controlled_creatures_area() {
        use crate::math::Vec3;
        let mut w = World::default();
        let (hero, a, _, area) = hero_and_two(&mut w);
        w.party_state.selection = vec![hero];
        assert_eq!(get_controlled_creature_area(&w), Some(area));
        let other = w.add(ObjectType::Area, "y", "y", w.module(), Vec3::ZERO);
        w.get_mut(a).unwrap().area = other;
        w.party_state.selection = vec![a, hero];
        assert_eq!(get_controlled_creature_area(&w), Some(other));
    }

    /// `CClientExoApp::GetControlledCreatureArea` (0x005D6B30): with none controlled, the id is -1 (`OR ESI, -1` at
    /// 0x005D5CD1) and `GetAreaById` (0x005D5960) finds no object for it: none, though the hero stands in an area.
    #[test]
    fn get_controlled_creature_area_0x005d6b30_is_none_with_none_controlled() {
        let mut w = World::default();
        let (hero, _, _, area) = hero_and_two(&mut w);
        w.party_state.selection.clear();
        assert_eq!(w.get(hero).unwrap().area, area);
        assert_eq!(get_controlled_creature_area(&w), None);
    }

    /// `CClientExoApp::GetControlledCreatureArea` (0x005D6B30): `GetAreaById` (0x005D5960) answers 0 where the
    /// creature's area id names no object (0x005D598A) or an object of another type (+0x14 against the area type at
    /// 0x005D598F): none for an invalid id, an id never made and a placeable's.
    #[test]
    fn get_controlled_creature_area_0x005d6b30_is_none_where_the_id_names_no_area() {
        use crate::math::Vec3;
        let mut w = World::default();
        let (hero, _, _, area) = hero_and_two(&mut w);
        w.party_state.selection = vec![hero];
        w.get_mut(hero).unwrap().area = OBJECT_INVALID;
        assert_eq!(get_controlled_creature_area(&w), None);
        let placeable = w.add(ObjectType::Placeable, "p", "", area, Vec3::ZERO);
        w.get_mut(hero).unwrap().area = placeable;
        assert_eq!(get_controlled_creature_area(&w), None);
        let unmade = placeable + 1000;
        assert!(w.get(unmade).is_none());
        w.get_mut(hero).unwrap().area = unmade;
        assert_eq!(get_controlled_creature_area(&w), None);
    }

    /// `CCPlayer::GetControlledCreature` (0x0069D2E0) answers the controlled creature, not the hero: with another member
    /// selected first, `CCArea::RemoveObject` (0x0068B050) queues EXIT for that member's leaving (the id compared at
    /// 0x0068B115) and none for the hero's.
    #[test]
    fn get_controlled_creature_0x0069d2e0_is_the_controlled_member_not_the_hero() {
        let mut w = World::default();
        let (hero, a, _, area) = hero_and_two(&mut w);
        assert!(crate::game::party::selection::set_selection_list(&mut w, &[a], true));
        assert_eq!(controlled(&w), a);
        assert!(!crate::scripting::events::queue_exit_of_removed(&mut w, hero, area));
        assert!(crate::scripting::events::queue_exit_of_removed(&mut w, a, area));
    }

    /// The ON_SELECT events waiting (with no script runner `RunEventScript` leaves them queued, due now).
    fn on_selects(w: &World) -> Vec<crate::scripting::events::EventData> {
        w.pending_events()
            .into_iter()
            .filter(|(_, q)| q.event.kind == ON_SELECT)
            .map(|(_, q)| q.event.clone())
            .collect()
    }

    /// `CCParty::Select` 0x00639E50 (0x00639E83-0x00639EA6): an uncontrollable creature (+0x7F9 clear), a dead one (slot
    /// 0x1D0) and an id with no creature are neither selected nor appended, and nothing is sent.
    #[test]
    fn select_0x00639e50_refuses_what_cannot_be_selected() {
        let (mut w, hero, a, b) = hero_a_b();
        w.get_mut(a).unwrap().state.insert("controllable", 0);
        w.set_dead_for_test(b, true);
        /// Fixture: an id no object has.
        const GONE: u32 = 0x7FFF_0000;
        w.truncate_queue(0);
        for o in [a, b, GONE] {
            for add in [false, true] {
                select(&mut Functions::new(&mut w), o, add);
                assert_eq!(selection(&w), [hero], "{o} add {add}");
            }
        }
        assert!(on_selects(&w).is_empty());
    }

    /// 0x00639F02: a plain click makes the creature the whole selection, controlled, with the Click (SetSelection's click 1).
    #[test]
    fn select_0x00639e50_a_click_makes_the_creature_the_selection_with_a_click() {
        use crate::game::party::selection::SELECTION_CLICK;
        use crate::gui::sound::SoundRequest;
        let (mut w, hero, a, b) = hero_a_b();
        assert!(crate::game::party::selection::set_selection_list(
            &mut w,
            &[hero, b],
            true
        ));
        w.interface.sounds.clear();
        select(&mut Functions::new(&mut w), a, false);
        assert_eq!(selection(&w), [a]);
        assert_eq!(controlled(&w), a);
        assert_eq!(
            w.interface.sounds,
            [SoundRequest::Gui {
                row: SELECTION_CLICK,
                column: "Click"
            }]
        );
    }

    /// 0x00639F34-0x00639F58: ON_SELECT (89) to the creature, it the creator (+0x24) and the target (+0x28), no data at all.
    #[test]
    fn select_0x00639e50_on_select_names_the_creature_creator_and_target_with_no_data() {
        let (mut w, _, a, _) = hero_a_b();
        w.truncate_queue(0);
        select(&mut Functions::new(&mut w), a, false);
        let events = on_selects(&w);
        assert_eq!(events.len(), 1);
        let e = &events[0];
        assert_eq!((e.creator, e.target), (a, a));
        assert!(e.objects.is_empty());
        assert!(e.ints.is_empty());
        assert!(e.strings.is_empty());
    }

    /// `SelectPartyMemberUnderCursorMessage 0` (0x0070C0B0): the cursor's object selected alone (`Select(id, 0)`), so
    /// controlled and sent ON_SELECT; the message handled.
    #[test]
    fn select_party_member_under_cursor_0x0070c0b0_byte_0_selects_the_object_alone() {
        let (mut w, hero, a, b) = hero_a_b();
        assert!(crate::game::party::selection::set_selection_list(
            &mut w,
            &[hero, b],
            true
        ));
        w.truncate_queue(0);
        assert!(handle_message_select_party_member_under_cursor_message(
            &mut Functions::new(&mut w),
            a,
            false
        ));
        assert_eq!(selection(&w), [a]);
        assert_eq!(controlled(&w), a);
        let events = on_selects(&w);
        assert_eq!(events.len(), 1);
        assert_eq!((events[0].creator, events[0].target), (a, a));
    }

    /// `SelectPartyMemberUnderCursorMessage 1` (0x0070C0B0, the byte at +4 as Select's add): an unselected member is
    /// appended with control kept and no ON_SELECT; again on it, with others selected, it is taken out.
    #[test]
    fn select_party_member_under_cursor_0x0070c0b0_byte_1_appends_then_takes_out() {
        let (mut w, hero, a, _) = hero_a_b();
        w.truncate_queue(0);
        assert!(handle_message_select_party_member_under_cursor_message(
            &mut Functions::new(&mut w),
            a,
            true
        ));
        assert_eq!(selection(&w), [hero, a]);
        assert_eq!(controlled(&w), hero);
        assert!(on_selects(&w).is_empty());
        assert!(handle_message_select_party_member_under_cursor_message(
            &mut Functions::new(&mut w),
            a,
            true
        ));
        assert_eq!(selection(&w), [hero]);
        assert_eq!(controlled(&w), hero);
    }

    /// 0x0070C0D2 (`MOV AL,0x1`, Select's answer untested): a member Select refuses (not controllable) leaves the
    /// selection as it is, nothing sent, and the message is still handled.
    #[test]
    fn select_party_member_under_cursor_0x0070c0b0_is_handled_whatever_select_answers() {
        let (mut w, hero, a, _) = hero_a_b();
        w.get_mut(a).unwrap().state.insert("controllable", 0);
        w.truncate_queue(0);
        for add in [false, true] {
            assert!(handle_message_select_party_member_under_cursor_message(
                &mut Functions::new(&mut w),
                a,
                add
            ));
            assert_eq!(selection(&w), [hero], "add {add}");
            assert_eq!(controlled(&w), hero);
        }
        assert!(on_selects(&w).is_empty());
    }

    /// 0x00639F09: a click on the creature that is already the whole selection: SetSelection answers 0, no ON_SELECT.
    #[test]
    fn select_0x00639e50_no_on_select_for_the_selection_already_made() {
        let (mut w, hero, _, _) = hero_a_b();
        assert_eq!(w.party_state.selection, [hero]);
        w.truncate_queue(0);
        select(&mut Functions::new(&mut w), hero, false);
        assert_eq!(selection(&w), [hero]);
        assert!(on_selects(&w).is_empty());
    }

    /// 0x00639EE7-0x00639EF0: Shift on a creature not selected appends it after the others; control stays with the first,
    /// and no ON_SELECT.
    #[test]
    fn select_0x00639e50_shift_appends_control_kept() {
        let (mut w, hero, a, b) = hero_a_b();
        w.truncate_queue(0);
        select(&mut Functions::new(&mut w), b, true);
        select(&mut Functions::new(&mut w), a, true);
        assert_eq!(selection(&w), [hero, b, a]);
        assert_eq!(controlled(&w), hero);
        assert!(on_selects(&w).is_empty());
    }

    /// 0x00639ED7 (`JBE`): Shift on the only one selected does nothing: no cycle to the next, as a Deselect would make,
    /// and no ON_SELECT.
    #[test]
    fn select_0x00639e50_shift_on_the_only_one_selected_does_nothing() {
        let (mut w, hero, _, _) = hero_a_b();
        w.truncate_queue(0);
        select(&mut Functions::new(&mut w), hero, true);
        assert_eq!(selection(&w), [hero]);
        assert_eq!(controlled(&w), hero);
        assert!(on_selects(&w).is_empty());
    }

    /// `GameModeExplore::HandleMessage_CenterOnObjectUnderCursorMessage` 0x0070C100 is `Select(hover, 0)` (0x0070C106
    /// `PUSH 0x0`) and then the controller's slot 0x20 (`SnapToTarget` 0x0076FCE0): the member under the cursor replaces a
    /// selection of several, is controlled, and the camera's pan is cleared.
    #[test]
    fn center_on_object_under_cursor_0x0070c100_selects_the_hovered_member_alone_and_snaps() {
        let (mut w, hero, a, b) = hero_a_b();
        assert!(crate::game::party::selection::set_selection_list(
            &mut w,
            &[hero, b],
            true
        ));
        let mut cam = crate::camera::Camera {
            pan: crate::math::Vec2::new(3.0, -4.0),
            ..Default::default()
        };
        assert!(select(&mut Functions::new(&mut w), a, false));
        cam.snap_to_target(w.get(controlled(&w)).unwrap().position);
        assert_eq!(selection(&w), [a]);
        assert_eq!(controlled(&w), a);
        assert_eq!(cam.focus, w.get(a).map(|o| o.position));
        assert_eq!(cam.pan, crate::math::Vec2::ZERO);
    }

    /// 0x0070C116-0x0070C12E: nothing tests the select's answer before the snap, so a member the select refuses (dead,
    /// slot 0x1D0) leaves the selection with the controlled creature and the camera still snaps to it.
    #[test]
    fn center_on_object_under_cursor_0x0070c100_a_refused_member_still_snaps_to_the_controlled() {
        let (mut w, hero, a, _) = hero_a_b();
        w.set_dead_for_test(a, true);
        w.truncate_queue(0);
        let mut cam = crate::camera::Camera {
            pan: crate::math::Vec2::new(1.0, 2.0),
            ..Default::default()
        };
        assert!(!select(&mut Functions::new(&mut w), a, false));
        cam.snap_to_target(w.get(controlled(&w)).unwrap().position);
        assert_eq!(selection(&w), [hero]);
        assert_eq!(controlled(&w), hero);
        assert!(on_selects(&w).is_empty());
        assert_eq!(cam.focus, w.get(hero).map(|o| o.position));
        assert_eq!(cam.pan, crate::math::Vec2::ZERO);
    }

    /// 0x0070C130 (`MOV AL, 0x1`): the message is handled every time, even when the hovered creature is already the whole
    /// selection; the select sends no ON_SELECT then (0x00639F09), and the snap is made all the same.
    #[test]
    fn center_on_object_under_cursor_0x0070c100_the_selection_already_made_is_handled_and_snaps() {
        let (mut w, hero, _, _) = hero_a_b();
        w.truncate_queue(0);
        let mut cam = crate::camera::Camera {
            pan: crate::math::Vec2::new(-2.0, 5.0),
            ..Default::default()
        };
        assert!(select(&mut Functions::new(&mut w), hero, false));
        cam.snap_to_target(w.get(controlled(&w)).unwrap().position);
        assert_eq!(selection(&w), [hero]);
        assert!(on_selects(&w).is_empty());
        assert_eq!(cam.pan, crate::math::Vec2::ZERO);
    }

    /// `GameModeExplore::HandleMessage_CenterOnObjectMessage` 0x0070C140 is `Select(message +4, 0)` (0x0070C147 `PUSH 0x0`)
    /// and then the controller's slot 0x20 (`SnapToTarget` 0x0076FCE0): the member named replaces a selection of several,
    /// never joins it, is controlled, and the camera's pan is cleared.
    #[test]
    fn center_on_object_0x0070c140_selects_the_member_alone_and_snaps() {
        let (mut w, hero, a, b) = hero_a_b();
        assert!(crate::game::party::selection::set_selection_list(
            &mut w,
            &[hero, a],
            true
        ));
        let mut cam = crate::camera::Camera {
            pan: crate::math::Vec2::new(3.0, 1.0),
            ..Default::default()
        };
        assert!(select(&mut Functions::new(&mut w), b, false));
        cam.snap_to_target(w.get(controlled(&w)).unwrap().position);
        assert_eq!(selection(&w), [b]);
        assert_eq!(controlled(&w), b);
        assert_eq!(cam.pan, crate::math::Vec2::ZERO);
    }

    /// 0x0070C15C-0x0070C170: the select's answer is not tested before the snap, so an object it refuses (an
    /// uncontrollable member, or an id with no creature) leaves the selection and no ON_SELECT, and the camera still snaps
    /// to the controlled creature.
    #[test]
    fn center_on_object_0x0070c140_a_refused_object_still_snaps_to_the_controlled() {
        let (mut w, hero, a, _) = hero_a_b();
        w.get_mut(a).unwrap().state.insert("controllable", 0);
        /// Fixture: an id no object has.
        const GONE: u32 = 0x7FFF_0000;
        w.truncate_queue(0);
        for o in [a, GONE] {
            let mut cam = crate::camera::Camera {
                pan: crate::math::Vec2::new(1.0, 2.0),
                ..Default::default()
            };
            assert!(!select(&mut Functions::new(&mut w), o, false));
            cam.snap_to_target(w.get(controlled(&w)).unwrap().position);
            assert_eq!(selection(&w), [hero], "{o}");
            assert_eq!(controlled(&w), hero, "{o}");
            assert_eq!(cam.pan, crate::math::Vec2::ZERO, "{o}");
        }
        assert!(on_selects(&w).is_empty());
    }

    /// 0x0070C172 (`MOV AL, 0x1`): handled every time, also for the creature already the whole selection, where the select
    /// sends no ON_SELECT (0x00639F09) and the snap is made all the same.
    #[test]
    fn center_on_object_0x0070c140_the_selection_already_made_is_handled_and_snaps() {
        let (mut w, hero, _, _) = hero_a_b();
        w.truncate_queue(0);
        let mut cam = crate::camera::Camera {
            pan: crate::math::Vec2::new(0.0, -6.0),
            ..Default::default()
        };
        assert!(select(&mut Functions::new(&mut w), hero, false));
        cam.snap_to_target(w.get(controlled(&w)).unwrap().position);
        assert_eq!((selection(&w), controlled(&w)), (vec![hero], hero));
        assert!(on_selects(&w).is_empty());
        assert_eq!(cam.pan, crate::math::Vec2::ZERO);
    }

    /// `CCParty::HandleMessage_SelectCharacterMessage` 0x00639F90 is `Select(id, 0)` (0x00639F97 `PUSH 0x0`): the message's
    /// creature replaces a selection of several, never joins it, and is controlled.
    #[test]
    fn select_character_message_0x00639f90_replaces_the_selection() {
        let (mut w, hero, a, b) = hero_a_b();
        assert!(crate::game::party::selection::set_selection_list(
            &mut w,
            &[hero, a],
            true
        ));
        select(&mut Functions::new(&mut w), b, false);
        assert_eq!(selection(&w), [b]);
        assert_eq!(controlled(&w), b);
    }

    /// 0x00639F90 takes Select's plain path every time: one ON_SELECT to the message's creature, it the creator and the
    /// target, even where others were selected with it.
    #[test]
    fn select_character_message_0x00639f90_sends_one_on_select() {
        let (mut w, hero, a, _) = hero_a_b();
        assert!(crate::game::party::selection::set_selection_list(
            &mut w,
            &[hero, a],
            true
        ));
        w.truncate_queue(0);
        select(&mut Functions::new(&mut w), a, false);
        assert_eq!(selection(&w), [a]);
        let events = on_selects(&w);
        assert_eq!(events.len(), 1);
        assert_eq!((events[0].creator, events[0].target), (a, a));
    }

    /// 0x00639EBB-0x00639ED7: Shift's count is of the selected creatures. The exe's list holds no id whose creature is gone
    /// (`~CCCreature` 0x006BAFE0 -> `CCParty::Remove`; `RebuildSelectionIds` 0x00634260), so an id left in Paragon's stored
    /// list by a destroyed creature is not counted: the one creature selected stays, with no Deselect and no cycle.
    #[test]
    fn select_0x00639e50_shift_does_not_count_an_id_with_no_creature() {
        let (mut w, _, a, _) = hero_a_b();
        /// Fixture: an id no object has.
        const GONE: u32 = 0x7FFF_0000;
        w.party_state.selection = vec![a, GONE];
        select(&mut Functions::new(&mut w), a, true);
        assert_eq!(selection(&w), [a]);
        assert_eq!(controlled(&w), a);
    }

    /// `CCParty::HandleMessage_SelectPartyMemberIndexMessage` 0x00639FB0 with the message's slot and its add byte.
    fn select_slot(w: &mut World, slot: u16, add: bool) -> bool {
        handle_message_select_party_member_index_message(&mut Functions::new(w), slot, add)
    }

    /// 0x0063A00C (`Select(bar[k], 0)`): slot k without add makes the bar's k-th member the whole selection, controlled,
    /// with one ON_SELECT naming it creator and target.
    #[test]
    fn select_party_member_index_message_0x00639fb0_selects_the_slots_member() {
        let (mut w, hero, a, b) = hero_a_b();
        assert!(crate::game::party::selection::set_selection_list(
            &mut w,
            &[hero, a],
            true
        ));
        w.truncate_queue(0);
        select_slot(&mut w, 2, false);
        assert_eq!(selection(&w), [b]);
        assert_eq!(controlled(&w), b);
        let events = on_selects(&w);
        assert_eq!(events.len(), 1);
        assert_eq!((events[0].creator, events[0].target), (b, b));
    }

    /// The add byte (+6, 0x0063A002) set: the slot's member is appended to the selection, control kept, no ON_SELECT.
    #[test]
    fn select_party_member_index_message_0x00639fb0_add_appends_the_slots_member() {
        let (mut w, hero, a, _) = hero_a_b();
        w.truncate_queue(0);
        select_slot(&mut w, 1, true);
        assert_eq!(selection(&w), [hero, a]);
        assert_eq!(controlled(&w), hero);
        assert!(on_selects(&w).is_empty());
    }

    /// Add on a slot whose member is selected with others takes it out (Select's Shift path, 0x00639EB9-0x00639ED7).
    #[test]
    fn select_party_member_index_message_0x00639fb0_add_on_a_selected_member_takes_it_out() {
        let (mut w, hero, a, b) = hero_a_b();
        assert!(crate::game::party::selection::set_selection_list(
            &mut w,
            &[hero, a, b],
            true
        ));
        select_slot(&mut w, 1, true);
        assert_eq!(selection(&w), [hero, b]);
        assert_eq!(controlled(&w), hero);
    }

    /// The slot indexes the bar (+0xC8, `RebuildBar` 0x00635B60), not the active list: a summoned member
    /// (`IsSummonedCreature`, 0x00635D32) takes no slot, so slot 1 is the member after it.
    #[test]
    fn select_party_member_index_message_0x00639fb0_a_summoned_member_takes_no_slot() {
        let (mut w, hero, a, b) = hero_a_b();
        w.get_mut(a)
            .unwrap()
            .state
            .insert(crate::game::creature_update::IS_SUMMONED_CREATURE, 1);
        assert_eq!(members_in_order(&w), [hero, a, b]);
        select_slot(&mut w, 1, false);
        assert_eq!(selection(&w), [b]);
        assert_eq!(controlled(&w), b);
    }

    /// `JNC` at 0x00639FE3: a slot at or past the bar's members selects no one, with or without add, and sends nothing;
    /// with a summoned member the bar is one shorter than the active list.
    #[test]
    fn select_party_member_index_message_0x00639fb0_a_slot_past_the_bar_selects_no_one() {
        let (mut w, hero, a, _) = hero_a_b();
        w.truncate_queue(0);
        for add in [false, true] {
            select_slot(&mut w, 3, add);
            assert_eq!(selection(&w), [hero]);
        }
        w.get_mut(a)
            .unwrap()
            .state
            .insert(crate::game::creature_update::IS_SUMMONED_CREATURE, 1);
        select_slot(&mut w, 2, false);
        assert_eq!(selection(&w), [hero]);
        assert_eq!(controlled(&w), hero);
        assert!(on_selects(&w).is_empty());
    }

    /// A dead member keeps its slot (`RebuildBar` skips only a missing or summoned one): its slot selects no one, as
    /// `Select` refuses it, and the slot does not pass to the member after it.
    #[test]
    fn select_party_member_index_message_0x00639fb0_a_dead_members_slot_selects_no_one() {
        let (mut w, hero, a, _) = hero_a_b();
        w.set_dead_for_test(a, true);
        select_slot(&mut w, 1, false);
        assert_eq!(selection(&w), [hero]);
        assert_eq!(controlled(&w), hero);
    }

    /// `MOV AL, 0x1` at 0x0063A014: the message is taken whether a member was selected or none was.
    #[test]
    fn select_party_member_index_message_0x00639fb0_always_takes_the_message() {
        let (mut w, ..) = hero_a_b();
        assert!(select_slot(&mut w, 0, false));
        assert!(select_slot(&mut w, 3, true));
    }

    /// `CCParty::RestoreSelection` 0x00638560: a saved -1 (0x00638566 `CMP EAX,-1 / JZ`) calls nothing: a selection of
    /// several, its control and its serial stay as the joins left them.
    #[test]
    fn restore_selection_0x00638560_a_saved_none_changes_nothing() {
        let (mut w, hero, a, _) = hero_a_b();
        assert!(crate::game::party::selection::set_selection_list(
            &mut w,
            &[a, hero],
            true
        ));
        let serial = w.party_state.selection_serial;
        restore_selected(&mut w, OBJECT_INVALID, hero);
        assert_eq!(selection(&w), [a, hero]);
        assert_eq!(controlled(&w), a);
        assert_eq!(w.party_state.selection_serial, serial);
    }

    /// 0x00638570: any other id is SetSelection's, which takes any creature, in the active party or not: a creature out of
    /// the party is made the whole selection and controlled.
    #[test]
    fn restore_selection_0x00638560_takes_a_creature_outside_the_party() {
        let (mut w, hero, _, _) = hero_a_b();
        let area = w.get(hero).unwrap().area;
        let stranger = w.add(ObjectType::Creature, "s", "", area, Vec3::ZERO);
        assert!(!in_party(&w, stranger));
        restore_selected(&mut w, stranger, hero);
        assert_eq!(selection(&w), [stranger]);
        assert_eq!(controlled(&w), stranger);
    }

    /// 0x0063856D: the click argument pushed is 0, so a restored selection plays no Click.
    #[test]
    fn restore_selection_0x00638560_plays_no_click() {
        let (mut w, hero, a, _) = hero_a_b();
        w.interface.sounds.clear();
        restore_selected(&mut w, a, hero);
        assert_eq!(selection(&w), [a]);
        assert!(w.interface.sounds.is_empty());
    }

    /// A saved id no creature has is still SetSelection's, which then leaves the selection empty: nobody is controlled.
    #[test]
    fn restore_selection_0x00638560_an_id_with_no_creature_empties_the_selection() {
        let (mut w, hero, _, _) = hero_a_b();
        /// Fixture: an id no object has.
        const GONE: u32 = 0x7FFF_0000;
        restore_selected(&mut w, GONE, hero);
        assert!(selection(&w).is_empty());
        assert_eq!(controlled(&w), OBJECT_INVALID);
    }

    /// A saved id already the whole selection: SetSelection returns at once (0x00636A41), so nothing is told of a change.
    #[test]
    fn restore_selection_0x00638560_the_selection_already_made_is_left() {
        let (mut w, hero, _, _) = hero_a_b();
        assert_eq!(w.party_state.selection, [hero]);
        let serial = w.party_state.selection_serial;
        restore_selected(&mut w, hero, hero);
        assert_eq!(selection(&w), [hero]);
        assert_eq!(w.party_state.selection_serial, serial);
    }

    /// `CCParty::Deselect` (0x00639DB0): a creature not selected changes nothing, even where one other is selected (its own
    /// `VectorContains` test); a selected one is taken out of several, and the only one selected cycles to the next.
    #[test]
    fn deselect_0x00639db0_tests_the_selection_itself() {
        let mut w = World::default();
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let a = w.add(ObjectType::Creature, "a", "", here, Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(ACTIVE)]);
        assert_eq!(selection(&w), [hero]);
        w.party_state.selection_changed = false;
        deselect(&mut w, a);
        assert_eq!(selection(&w), [hero], "not selected: the selection stays");
        assert!(!w.party_state.selection_changed);
        // SetControllable(FALSE) on an unselected creature leaves the one selected (Deselect at 0x006A5F6A).
        call(&mut w, hero, SET_CONTROLLABLE, &[O(a), I(0)]);
        assert_eq!(selection(&w), [hero]);
    }

    /// 0x00639DD9: a selected id whose creature is gone (`GetCreatureById` null) changes nothing: the stored list keeps it
    /// and the others.
    #[test]
    fn deselect_0x00639db0_an_id_with_no_creature_changes_nothing() {
        let (mut w, hero, a, _) = hero_a_b();
        /// Fixture: an id no object has.
        const GONE: u32 = 0x7FFF_0000;
        w.party_state.selection = vec![a, GONE, hero];
        w.party_state.selection_changed = false;
        deselect(&mut w, GONE);
        assert_eq!(w.party_state.selection, [a, GONE, hero]);
        assert!(!w.party_state.selection_changed);
    }

    /// 0x00639E0C-0x00639E13: one of several selected, not the first, is taken out, the rest in their order; control stays
    /// with the first and the change is marked.
    #[test]
    fn deselect_0x00639db0_takes_one_of_several_out() {
        let (mut w, hero, a, b) = hero_a_b();
        assert!(crate::game::party::selection::set_selection_list(
            &mut w,
            &[hero, a, b],
            true
        ));
        w.party_state.selection_changed = false;
        deselect(&mut w, a);
        assert_eq!(selection(&w), [hero, b]);
        assert_eq!(controlled(&w), hero);
        assert!(w.party_state.selection_changed);
    }

    /// 0x00639E38: the observer run after the removal (`OnSelectionChanged` 0x00637220 -> `CCPlayer::SetControlled`
    /// 0x0069D540) passes control to the new first when the first was taken out: both AI levels are chosen again (slot 0x154
    /// at 0x0069D5C2 and 0x0069D5CE), the new first the controlled one's and the old a member's.
    #[test]
    fn deselect_0x00639db0_the_first_taken_out_passes_control_and_the_ai_levels() {
        let (mut w, hero, a, b) = hero_a_b();
        assert!(crate::game::party::selection::set_selection_list(
            &mut w,
            &[hero, a, b],
            true
        ));
        update_all_ai_levels(&mut w);
        assert_eq!(ai_level(&w, hero), AI_CONTROLLED);
        assert_eq!(ai_level(&w, a), AI_MEMBER);
        deselect(&mut w, hero);
        assert_eq!(selection(&w), [a, b]);
        assert_eq!(controlled(&w), a);
        assert_eq!(ai_level(&w, a), AI_CONTROLLED);
        assert_eq!(ai_level(&w, hero), AI_MEMBER);
    }

    /// 0x00639DFA-0x00639DFE: the only one selected is not dropped: `CycleSelection(1)` gives the selection to the next
    /// character; with none other it stays.
    #[test]
    fn deselect_0x00639db0_the_only_one_selected_cycles_on() {
        let (mut w, hero, a, _) = hero_a_b();
        deselect(&mut w, hero);
        assert_eq!(selection(&w), [a]);
        let mut alone = World::default();
        let h = alone.hero();
        deselect(&mut alone, h);
        assert_eq!(selection(&alone), [h]);
    }

    /// 0x00639DE6-0x00639DFE: the count is of the selected creatures. The exe's list holds no id whose creature is gone
    /// (`~CCCreature` 0x006BAFE0 -> `CCParty::Remove`; `RebuildSelectionIds` 0x00634260), so an id left in Paragon's stored
    /// list by a destroyed creature is not counted: the one creature selected cycles on, and somebody stays controlled.
    #[test]
    fn deselect_0x00639db0_does_not_count_an_id_with_no_creature() {
        let (mut w, _, a, b) = hero_a_b();
        /// Fixture: an id no object has.
        const GONE: u32 = 0x7FFF_0000;
        w.party_state.selection = vec![a, GONE];
        deselect(&mut w, a);
        assert_eq!(selection(&w), [b]);
        assert_eq!(controlled(&w), b);
    }

    /// The death's sub-action (0x007AAC10, CALL at 0x007AB4C2) deselects a creature of the party: [`on_death`] for the hero,
    /// the only one selected, hands control to the next character; a creature outside the party is left selected.
    #[test]
    fn deselect_0x00639db0_a_party_death_hands_control_on() {
        let (mut w, hero, a, _) = hero_a_b();
        on_death(&mut w, hero);
        assert_eq!(selection(&w), [a]);
        assert_eq!(controlled(&w), a);
        let area = w.get(hero).unwrap().area;
        let stranger = w.add(ObjectType::Creature, "stranger", "", area, Vec3::ZERO);
        assert!(crate::game::party::selection::set_selection_list(
            &mut w,
            &[a, stranger],
            true
        ));
        on_death(&mut w, stranger);
        assert_eq!(selection(&w), [a, stranger]);
    }

    #[test]
    fn selection_control_and_the_leader() {
        let mut w = World::default();
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let a = w.add(ObjectType::Creature, "a", "", here, Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", here, Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(ACTIVE)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(b), I(ACTIVE)]);
        assert_eq!(selection(&w), [hero]);
        // A click's select: control to it, AI levels 4 and 3, ON_SELECT to it; queues kept.
        w.add_command(hero, crate::game::commands::CommandData::default());
        assert!(select(
            &mut crate::scripting::commands::Functions::new(&mut w),
            a,
            false
        ));
        assert_eq!(controlled(&w), a);
        assert_eq!(w.get(a).unwrap().state.get("ai_level"), Some(&4));
        assert_eq!(w.get(hero).unwrap().state.get("ai_level"), Some(&3));
        assert_eq!(w.get(hero).unwrap().commands.len(), 1);
        let (to, q) = w.next_due_to().unwrap();
        assert_eq!(
            (to, q.event.kind, q.event.creator, q.event.target),
            (a, ON_SELECT, a, a)
        );
        assert!(
            q.event.objects.is_empty(),
            "no data: creator and target alone (0x00639F34-0x00639F4A)"
        );
        // SetPrimaryControlled: no ON_SELECT.
        call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(b)]);
        assert_eq!(controlled(&w), b);
        assert!(w.next_due_to().is_none());
        // Shift adds without moving control; IsControlled answers for every one selected.
        select(&mut crate::scripting::commands::Functions::new(&mut w), hero, true);
        assert_eq!(selection(&w), [b, hero]);
        assert_eq!(call(&mut w, hero, IS_CONTROLLED, &[O(hero)]), [I(1)]);
        assert_eq!(call(&mut w, hero, IS_CONTROLLED, &[O(a)]), [I(0)]);
        select(&mut crate::scripting::commands::Functions::new(&mut w), hero, true);
        assert_eq!(selection(&w), [b]);
        // Select all, and back to the first selected.
        select_all(&mut w);
        assert_eq!(selection(&w), [b, hero, a]);
        select_all(&mut w);
        assert_eq!(selection(&w), [b]);
        // The next character, past the uncontrollable; the only one deselected gives way.
        call(&mut w, hero, SET_CONTROLLABLE, &[O(hero), I(0)]);
        select_next(&mut w, 1);
        assert_eq!(controlled(&w), a);
        deselect(&mut w, a);
        assert_eq!(controlled(&w), b);
        // SetPartyLeader leads without control, and heads the party's order.
        call(&mut w, hero, SET_PARTY_LEADER, &[O(a)]);
        assert_eq!(call(&mut w, hero, GET_PARTY_LEADER, &[]), [O(a)]);
        assert_eq!(controlled(&w), b);
        assert_eq!(members_in_order(&w), [a, hero, b]);
    }

    #[test]
    fn the_selection_starts_as_the_hero_and_is_never_the_hero_by_default() {
        // A world started directly (the load's stand-in) selects the hero, led by it.
        let mut w = World::default();
        let hero = w.hero();
        assert_eq!(w.party_state.selection, [hero]);
        assert_eq!(controlled(&w), hero);
        assert_eq!(leader(&w), hero);
        // A new game's join, as chargen's end makes it, from an empty selection: [hero], leader hero.
        w.party_state.selection.clear();
        w.party_state.leader = OBJECT_INVALID;
        assert_eq!(selection(&w), Vec::<u32>::new());
        assert_eq!(controlled(&w), OBJECT_INVALID);
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(OBJECT_INVALID)]);
        join_new_game(&mut w);
        assert_eq!(selection(&w), [hero]);
        assert_eq!(controlled(&w), hero);
        assert_eq!(w.party_state.leader, hero);
        // A load's restore: the saved character, with none (-1) leaving the selection alone.
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        restore_selected(&mut w, OBJECT_INVALID, hero);
        assert_eq!(selection(&w), [hero]);
        restore_selected(&mut w, a, hero);
        assert_eq!(selection(&w), [a]);
        assert_eq!(leader(&w), hero);
    }

    #[test]
    fn the_hero_dying_selected_passes_control() {
        // A new game: the hero selected by the join. The hero falling with a member standing
        // gives the member control (the Korcari Wilds); the leader stays the hero.
        let mut w = World::default();
        let hero = w.hero();
        w.party_state.selection.clear();
        join_new_game(&mut w);
        let jory = w.add(ObjectType::Creature, "pre100cr_jory", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(jory), I(ACTIVE)]);
        assert_eq!(selection(&w), [hero]);
        w.set_dead_for_test(hero, true);
        on_death(&mut w, hero);
        assert_eq!(selection(&w), [jory]);
        assert_eq!(controlled(&w), jory);
        assert_eq!(leader(&w), hero);
    }

    #[test]
    fn with_everyone_dead_the_corpse_stays_selected() {
        let mut w = World::default();
        let hero = w.hero();
        let jory = w.add(ObjectType::Creature, "pre100cr_jory", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(jory), I(ACTIVE)]);
        // A member that is uncontrollable is passed over, so no one qualifies.
        call(&mut w, hero, SET_CONTROLLABLE, &[O(jory), I(0)]);
        w.set_dead_for_test(hero, true);
        on_death(&mut w, hero);
        assert_eq!(selection(&w), [hero]);
        assert_eq!(controlled(&w), hero);
        // Both dead, the last selected one stays selected.
        call(&mut w, hero, SET_CONTROLLABLE, &[O(jory), I(1)]);
        w.set_dead_for_test(jory, true);
        on_death(&mut w, hero);
        assert_eq!(controlled(&w), hero);
        // Several selected: the dead one is only taken out.
        w.party_state.selection = vec![hero, jory];
        on_death(&mut w, hero);
        assert_eq!(selection(&w), [jory]);
    }

    #[test]
    fn controlled_creature_id_0x00606f10_is_the_controlled_creature_not_the_hero() {
        let mut w = World::default();
        let hero = w.hero();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(ACTIVE)]);
        set_selection(&mut w, a, false);
        assert_eq!(controlled(&w), a);
        // GetMainControlled reads the same field the callers of 0x00606F10 do.
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(a)]);
        // Several selected: the first is the controlled one.
        w.party_state.selection = vec![a, hero];
        assert_eq!(controlled(&w), a);
    }

    #[test]
    fn controlled_creature_id_0x00606f10_is_minus_one_with_nobody_controlled() {
        let mut w = World::default();
        let hero = w.hero();
        w.party_state.selection.clear();
        assert_eq!(controlled(&w), OBJECT_INVALID);
        assert_eq!(controlled(&w), u32::MAX); // the engine's -1
        assert_eq!(call(&mut w, hero, GET_MAIN_CONTROLLED, &[]), [O(OBJECT_INVALID)]);
    }

    #[test]
    fn get_controlled_creature_0x00694990_is_the_selected_creature_not_the_hero() {
        let mut w = World::default();
        let hero = w.hero();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(ACTIVE)]);
        w.party_state.selection = vec![a, hero];
        assert_eq!(controlled(&w), a);
    }

    #[test]
    fn get_controlled_creature_0x00694990_is_null_with_nobody_selected() {
        let mut w = World::default();
        w.party_state.selection.clear();
        assert_eq!(controlled(&w), OBJECT_INVALID);
    }

    #[test]
    fn get_controlled_creature_0x00694990_is_a_creature_alone() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "", w.module(), Vec3::ZERO);
        // An id naming no creature (GetCreatureById 0x005D58C0 gives null for it): nobody.
        w.party_state.selection = vec![p];
        assert_eq!(controlled(&w), OBJECT_INVALID);
        // A selected creature since destroyed: nobody either.
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        w.party_state.selection = vec![a];
        w.destroy(a);
        assert_eq!(controlled(&w), OBJECT_INVALID);
    }

    #[test]
    fn an_empty_selection_means_nobody_is_controlled() {
        let mut w = World::default();
        let hero = w.hero();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(ACTIVE)]);
        // Both uncontrollable: the sole selected hero is kept by Deselect (it is the only one left).
        call(&mut w, hero, SET_CONTROLLABLE, &[O(a), I(0)]);
        call(&mut w, hero, SET_CONTROLLABLE, &[O(hero), I(0)]);
        assert_eq!(controlled(&w), hero);
        // A selection set empty (a load's saved none with no joiner): nobody, and no cycling.
        w.party_state.selection.clear();
        assert_eq!(controlled(&w), OBJECT_INVALID);
        assert!(selection(&w).is_empty());
        select_next(&mut w, 1);
        select_all(&mut w);
        assert_eq!(call(&mut w, hero, IS_CONTROLLED, &[O(hero)]), [I(0)]);
        // SetControllable(FALSE) on the sole selected: Deselect passes control to the next living controllable.
        let mut w = World::default();
        let hero = w.hero();
        w.party_state.selection = vec![hero];
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(ACTIVE)]);
        call(&mut w, hero, SET_CONTROLLABLE, &[O(hero), I(0)]);
        // a is controllable and alive: it is the controlled.
        assert_eq!(controlled(&w), a);
    }

    #[test]
    fn control_passes_on_leaving_the_party_and_dying() {
        let mut w = World::default();
        let hero = w.hero();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", w.module(), Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(ACTIVE)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(b), I(ACTIVE)]);
        // The controlled creature leaving the active party: the active party's first is selected.
        call(&mut w, hero, SET_PRIMARY_CONTROLLED, &[O(a)]);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(AVAILABLE)]);
        assert_eq!(selection(&w), [hero]);
        // A selected one dying is deselected; the only one selected gives way to the next.
        select(&mut crate::scripting::commands::Functions::new(&mut w), b, false);
        select(&mut crate::scripting::commands::Functions::new(&mut w), hero, true);
        on_death(&mut w, hero);
        assert_eq!(selection(&w), [b]);
        w.set_dead_for_test(b, true);
        on_death(&mut w, b);
        // The only one selected, dead: the next character alive (the hero) is selected.
        assert_eq!(controlled(&w), hero);
        // Joining the active party activates; the sole member can't be made INVALID.
        w.get_mut(a).unwrap().active = false;
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(ACTIVE)]);
        assert!(w.get(a).unwrap().active);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(hero), I(0)]);
        assert!(in_pool(&w, hero));
    }

    /// A box select replaces the whole selection in the order given, and a list naming something that is no creature
    /// changes nothing (0x00635630 checks every id before it touches the lists).
    #[test]
    fn a_box_select_replaces_the_selection_whole_or_not_at_all() {
        let (mut w, hero, a, b) = party_of_three();
        assert!(set_selection_list(&mut w, &[b, a, b], true));
        assert_eq!(crate::game::party::selection::selection(&w), [b, a]);
        assert_eq!(crate::game::party::selection::controlled(&w), b);
        assert!(!set_selection_list(&mut w, &[hero, 0x7fff_0000], true));
        assert!(!set_selection_list(&mut w, &[], true));
        assert_eq!(crate::game::party::selection::selection(&w), [b, a]);
    }

    /// 0x0063563C-0x00635657: an empty list answers false and touches neither list nor control, even with clearFirst.
    #[test]
    fn set_selection_0x00635630_an_empty_list_changes_nothing() {
        let (mut w, _, a, b) = party_of_three();
        assert!(set_selection_list(&mut w, &[b, a], true));
        w.party_state.selection_changed = false;
        assert!(!set_selection_list(&mut w, &[], true));
        assert!(!set_selection_list(&mut w, &[], false));
        assert_eq!(crate::game::party::selection::selection(&w), [b, a]);
        assert_eq!(crate::game::party::selection::controlled(&w), b);
        assert!(!w.party_state.selection_changed);
    }

    /// 0x00635668-0x00635697: every id is looked up before anything is touched; one with no creature answers false at
    /// 0x006356FC, so clearFirst's clear (0x006356AE) never runs and the ids before it are not appended.
    #[test]
    fn set_selection_0x00635630_an_id_with_no_creature_changes_nothing() {
        /// Fixture: an id no object has.
        const GONE: u32 = 0x7FFF_0000;
        let (mut w, hero, a, b) = party_of_three();
        assert!(set_selection_list(&mut w, &[a], true));
        w.party_state.selection_changed = false;
        assert!(!set_selection_list(&mut w, &[b, GONE], true));
        assert!(!set_selection_list(&mut w, &[hero, b, GONE], false));
        assert_eq!(crate::game::party::selection::selection(&w), [a]);
        assert_eq!(crate::game::party::selection::controlled(&w), a);
        assert!(!w.party_state.selection_changed);
    }

    /// 0x006356A7-0x006356CA then 0x0063572B: with clearFirst the old selection goes and each id is appended once, in the
    /// list's order (a repeat found by `VectorIndexOf` is skipped).
    #[test]
    fn set_selection_0x00635630_clear_first_replaces_with_each_id_once_in_order() {
        let (mut w, hero, a, b) = party_of_three();
        assert!(set_selection_list(&mut w, &[hero, a], true));
        assert!(set_selection_list(&mut w, &[b, a, b, a], true));
        assert_eq!(crate::game::party::selection::selection(&w), [b, a]);
    }

    /// 0x006356AC (clearFirst 0 skips the clear): the old selection stays in front and only the ids not already selected
    /// are appended, in the list's order.
    #[test]
    fn set_selection_0x00635630_without_clear_first_appends_the_new_ids_after_the_old() {
        let (mut w, hero, a, b) = party_of_three();
        assert!(set_selection_list(&mut w, &[a], true));
        assert!(set_selection_list(&mut w, &[b, a, hero], false));
        assert_eq!(crate::game::party::selection::selection(&w), [a, b, hero]);
        assert_eq!(crate::game::party::selection::controlled(&w), a);
    }

    /// 0x00635849 (slot +0x24 of +0x194, `OnSelectionChanged` 0x00637220 -> `CCPlayer::SetControlled` 0x0069D540): control
    /// passes to the new first and both creatures' AI levels are chosen again (0x0069D5C2, 0x0069D5CE).
    #[test]
    fn set_selection_0x00635630_control_passes_to_the_first_with_the_ai_levels() {
        let (mut w, hero, a, _) = party_of_three();
        w.set_dead_for_test(a, false);
        crate::ai::ai_level::update_all_ai_levels(&mut w);
        assert_eq!(
            crate::ai::ai_level::ai_level(&w, hero),
            crate::ai::ai_level::AI_CONTROLLED
        );
        assert_eq!(crate::ai::ai_level::ai_level(&w, a), crate::ai::ai_level::AI_MEMBER);
        assert!(set_selection_list(&mut w, &[a, hero], true));
        assert_eq!(crate::game::party::selection::controlled(&w), a);
        assert_eq!(crate::ai::ai_level::ai_level(&w, a), crate::ai::ai_level::AI_CONTROLLED);
        assert_eq!(crate::ai::ai_level::ai_level(&w, hero), crate::ai::ai_level::AI_MEMBER);
    }

    /// The observer's `SetControlled` (0x0069D5D2-0x0069D5DC): where the new first stands in another area, that area is made
    /// current (`CCArea::SetCurrent` 0x006880E0), so its placeable has its level chosen again: 1 in the controlled creature's.
    #[test]
    fn set_selection_0x00635630_control_in_another_area_makes_it_current() {
        let (mut w, _, _, b) = party_of_three();
        let there = w.add(ObjectType::Area, "there", "there", 0, Vec3::ZERO);
        w.get_mut(b).unwrap().area = there;
        let p = w.add(ObjectType::Placeable, "p", "", there, Vec3::ZERO);
        w.get_mut(p).unwrap().state.insert("health", 1);
        w.get_mut(p).unwrap().state.insert("ai_level", 0);
        assert!(set_selection_list(&mut w, &[b], true));
        assert_eq!(crate::game::party::selection::controlled(&w), b);
        assert_eq!(crate::ai::ai_level::ai_level(&w, p), 1);
    }

    /// 0x0063583A-0x00635849 runs on every list that passed the lookup: one that adds nothing still runs the observer
    /// (the selection marked changed) and answers true (0x0063584D), control left where it was.
    #[test]
    fn set_selection_0x00635630_a_list_adding_nothing_still_runs_the_observer() {
        let (mut w, hero, a, _) = party_of_three();
        assert!(set_selection_list(&mut w, &[hero, a], true));
        w.party_state.selection_changed = false;
        assert!(set_selection_list(&mut w, &[a, hero], false));
        assert!(w.party_state.selection_changed);
        assert_eq!(crate::game::party::selection::selection(&w), [hero, a]);
        assert_eq!(crate::game::party::selection::controlled(&w), hero);
    }

    /// 0x0063584D: a list whose every id is a creature answers true.
    #[test]
    fn set_selection_0x00635630_a_valid_list_answers_true() {
        let (mut w, hero, a, b) = party_of_three();
        assert!(set_selection_list(&mut w, &[hero], true));
        assert!(set_selection_list(&mut w, &[a, b], false));
    }

    /// The selected creatures are the selected ids in the order selected (`RebuildSelectedCreatures` 0x00635B40 through
    /// `FillSelectedCreatures` 0x00635A90, which walks the ids from the first and appends each).
    #[test]
    fn rebuild_selected_creatures_0x00635b40_keeps_the_ids_order() {
        let (mut w, hero, a, b) = party_of_three();
        assert!(set_selection_list(&mut w, &[b, hero, a], true));
        assert_eq!(crate::game::party::selection::selection(&w), [b, hero, a]);
    }

    /// An id whose creature is gone is left out, and the ids after it still come through (0x00635AF5 skips the push).
    #[test]
    fn rebuild_selected_creatures_0x00635b40_skips_an_id_with_no_creature() {
        let (mut w, hero, a, b) = party_of_three();
        assert!(set_selection_list(&mut w, &[a, b, hero], true));
        w.destroy(b);
        assert_eq!(crate::game::party::selection::selection(&w), [a, hero]);
    }

    /// The list is rebuilt whole, not added to: a creature no longer selected is not in it (the Clear at 0x00635AA5).
    #[test]
    fn rebuild_selected_creatures_0x00635b40_replaces_the_old_list() {
        let (mut w, hero, a, b) = party_of_three();
        assert!(set_selection_list(&mut w, &[a, b], true));
        assert!(set_selection_list(&mut w, &[hero], true));
        assert_eq!(crate::game::party::selection::selection(&w), [hero]);
    }

    /// With no ids selected the creatures are none (the size test at 0x00635AB9 after the Clear).
    #[test]
    fn rebuild_selected_creatures_0x00635b40_of_no_ids_is_empty() {
        let (mut w, _, _, _) = party_of_three();
        w.party_state.selection.clear();
        assert!(crate::game::party::selection::selection(&w).is_empty());
    }

    /// `CCModule::CurrentArea` 0x005FE470: the switched-to character stage first (0x005FE481), else the controlled creature's area.
    #[test]
    fn the_current_area_is_the_stage_while_it_is_switched_to_else_the_controlled_creatures() {
        let (mut w, hero, _, _) = party_of_three();
        let area = w.get(hero).unwrap().area;
        assert_eq!(current_area(&w), Some(area));
        let stage = w.add(
            crate::world::state::object::ObjectType::Area,
            "char_stage",
            "char_stage",
            0,
            Vec3::ZERO,
        );
        w.stage_area = Some(stage);
        assert_eq!(current_area(&w), Some(stage));
        w.stage_area = None;
        assert_eq!(current_area(&w), Some(area));
    }

    /// Select all adds the members that can be controlled and are alive, once each, and leaves control where it was.
    #[test]
    fn select_all_controllable_skips_the_uncontrollable_and_the_selected() {
        let (mut w, hero, a, b) = party_of_three();
        w.get_mut(a).unwrap().state.insert("controllable", 0);
        select_all_controllable(&mut w);
        assert_eq!(crate::game::party::selection::selection(&w), [hero, b]);
        select_all_controllable(&mut w);
        assert_eq!(crate::game::party::selection::selection(&w), [hero, b]);
        assert_eq!(controlled_area(&w), w.get(hero).unwrap().area);
    }

    struct Rooms(Vec<(u32, Vec<i32>)>);

    impl Data for Rooms {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn object_rooms(&self, _: &World, o: u32) -> Vec<i32> {
            self.0
                .iter()
                .find(|r| r.0 == o)
                .map(|r| r.1.clone())
                .unwrap_or_default()
        }
    }

    /// Slot 0x24 is the null stub 0x004137B0 on every class but `CCPlaceable` (0x0079AF30 at 0x00B1C0A8), so an object
    /// other than a placeable counts by its own room (+0x150) alone: a creature whose room no member stands in is out,
    /// while a placeable is in by either of its two rooms (+0x6A8, +0x6AC) (0x00637460).
    #[test]
    fn only_a_placeable_counts_by_its_two_rooms() {
        let (w, hero, a, b) = party_of_three();
        let (creature, placeable) = (900, 901);
        let data = Rooms(vec![
            (hero, vec![1]),
            (a, vec![2]),
            (b, vec![-1]),
            (creature, vec![9]),
            (placeable, vec![9, 5, 2]),
        ]);
        assert!(!is_object_in_member_room(&w, &data, creature));
        assert!(is_object_in_member_room(&w, &data, placeable));
        // The first of its two rooms (+0x6A8) counts as well as the second.
        let first = Rooms(vec![(hero, vec![1]), (a, vec![2]), (placeable, vec![9, 1, 5])]);
        assert!(is_object_in_member_room(&w, &first, placeable));
        // Its own room counts for any object.
        let own = Rooms(vec![(hero, vec![1]), (a, vec![2]), (creature, vec![2])]);
        assert!(is_object_in_member_room(&w, &own, creature));
        // A member's room of -1 is none: an object in room -1 is not in a member's room.
        let none = Rooms(vec![(hero, vec![1]), (b, vec![-1]), (creature, vec![-1])]);
        assert!(!is_object_in_member_room(&w, &none, creature));
    }

    /// `CCCreature::OnAnimationEvent` (0x006C0BF0, case 8) files the event string's integer at +0xCF4: a string reading
    /// 0 leaves the flag clear, so `PartyPickerEntry::Update` does not end the effect; any other sets it.
    #[test]
    fn an_event_string_of_zero_does_not_set_the_flag() {
        assert_eq!(crate::scripting::strings::wcstol("0"), 0);
        assert_eq!(crate::scripting::strings::wcstol(""), 0);
        assert_ne!(crate::scripting::strings::wcstol("1"), 0);
        assert_ne!(crate::scripting::strings::wcstol("0x10"), 0);
    }
}

#[cfg(test)]
// The party's contracts: a follower's slot behind its leader (`CCParty::GetFollowerSlot` 0x00631D90) and the place the
// party asks for it (`GetFollowerWouldBeLocation` 0x00632640); when a follower sets off (`PartyFollow::ShouldMove`
// 0x00760980, `PartyFollow::Update` 0x00760DC0); and a player's group move (`CCParty::MoveGroupTo` 0x006389F0).
mod party_tests {
    use crate::game::party::party_bar::party_bar;
    use crate::game::party::selection::select_all;
    use crate::game::party::selection::selection;
    use crate::game::party::tests_support::party_of;
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::scripting::commands::names::SET_CONTROLLABLE;
    use crate::scripting::commands::names::SET_LOCAL_INT;
    use crate::scripting::value::Value::Int as I;
    use crate::scripting::value::Value::Object as O;
    use crate::test_support::call;
    use crate::test_support::creature;
    use crate::test_support::world;

    /// `CCParty::Select` 0x00639E50 (0x00639EB9, 0x00639ED7): Shift on a selected creature takes it out of a larger selection
    /// whether or not it is still selectable (dead here), and does nothing where it is the only one selected.
    #[test]
    fn select_0x00639e50_shift_takes_a_selected_creature_out_even_if_dead() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        select_all(&mut w);
        assert_eq!(selection(&w).len(), 3);
        crate::test_support::set_health(&mut w, members[0], 0.0);
        crate::game::party::selection::select(&mut Functions::new(&mut w), members[0], true);
        assert!(!selection(&w).contains(&members[0]));
        assert_eq!(selection(&w), vec![hero, members[1]]);
    }

    /// `CCParty::CycleSelection` 0x00636CD0 (0x00636D98): with several selected and no other bar member selectable, the cycle
    /// wraps to the controlled creature itself and SetSelection collapses the selection to it.
    #[test]
    fn cycle_selection_0x00636cd0_wraps_to_the_controlled_creature_and_collapses_the_selection() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        select_all(&mut w);
        crate::test_support::set_health(&mut w, members[0], 0.0);
        crate::game::party::selection::select_next(&mut w, 1);
        assert_eq!(selection(&w), vec![hero]);
    }

    /// `SelectNextCharacterMessage` (0x00636E20) and `SelectPreviousCharacterMessage` (0x00636E30): `CCParty::CycleSelection` with 1
    /// or -1 (written over the message at 0x00636E20 and 0x00636E30), the next or the previous character along the bar, wrapping.
    #[test]
    fn select_next_and_previous_character_0x00636e20_cycle_along_the_bar() {
        /// Fixture: the members besides the hero.
        const MEMBERS: usize = 2;
        /// Fixture: where they stand.
        const AT: Vec3 = Vec3::new(0.0, -2.0, 0.0);
        let (mut w, members) = party_of(MEMBERS, AT);
        let hero = w.hero();
        crate::game::party::selection::select_next(&mut w, crate::game::party::selection::CYCLE_NEXT);
        assert_eq!(selection(&w), vec![members[0]]);
        crate::game::party::selection::select_next(&mut w, crate::game::party::selection::CYCLE_PREVIOUS);
        assert_eq!(selection(&w), vec![hero]);
        crate::game::party::selection::select_next(&mut w, crate::game::party::selection::CYCLE_PREVIOUS);
        assert_eq!(
            selection(&w),
            vec![members[1]],
            "the previous of the bar's first is its last"
        );
    }

    /// `SelectNextCharacterMessage` 0x00636E20: `CycleSelection` with a step of 1 (`MOV [ESP + 0x4], 0x1`; `JMP 0x00636CD0`),
    /// forward along the bar one member at a time, the bar's last wrapping round to its first.
    #[test]
    fn select_next_character_message_0x00636e20_steps_forward_along_the_bar_and_wraps() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        assert_eq!(crate::game::party::selection::CYCLE_NEXT, 1);
        crate::game::party::selection::select_next(&mut w, crate::game::party::selection::CYCLE_NEXT);
        assert_eq!(selection(&w), vec![members[0]]);
        crate::game::party::selection::select_next(&mut w, crate::game::party::selection::CYCLE_NEXT);
        assert_eq!(selection(&w), vec![members[1]]);
        crate::game::party::selection::select_next(&mut w, crate::game::party::selection::CYCLE_NEXT);
        assert_eq!(selection(&w), vec![hero], "the next of the bar's last is its first");
    }

    /// `SelectPreviousCharacterMessage` 0x00636E30: `CycleSelection` with a step of -1 (`MOV [ESP + 0x4], 0xffffffff`;
    /// `JMP 0x00636CD0`), backward along the bar one member at a time, the bar's first wrapping round to its last.
    #[test]
    fn select_previous_character_message_0x00636e30_steps_backward_along_the_bar_and_wraps() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        assert_eq!(crate::game::party::selection::CYCLE_PREVIOUS, -1);
        crate::game::party::selection::select_next(&mut w, crate::game::party::selection::CYCLE_PREVIOUS);
        assert_eq!(
            selection(&w),
            vec![members[1]],
            "the previous of the bar's first is its last"
        );
        crate::game::party::selection::select_next(&mut w, crate::game::party::selection::CYCLE_PREVIOUS);
        assert_eq!(selection(&w), vec![members[0]]);
        crate::game::party::selection::select_next(&mut w, crate::game::party::selection::CYCLE_PREVIOUS);
        assert_eq!(selection(&w), vec![hero]);
    }

    /// `CCParty::CycleSelection` 0x00636CD0 (0x00636DFB): the member reached is selected through `SetSelection(id, 1, 1)`: it is
    /// the selection alone and the Click (row `SELECTION_CLICK`) plays.
    #[test]
    fn cycle_selection_0x00636cd0_selects_the_next_member_with_a_click() {
        use crate::game::party::selection::SELECTION_CLICK;
        use crate::gui::sound::SoundRequest;
        let (mut w, members) = party_of(2, Vec3::new(0.0, -2.0, 0.0));
        assert_eq!(crate::game::party::selection::controlled(&w), w.hero());
        w.interface.sounds.clear();
        crate::game::party::selection::select_next(&mut w, crate::game::party::selection::CYCLE_NEXT);
        assert_eq!(selection(&w), vec![members[0]]);
        assert_eq!(
            w.interface.sounds,
            vec![SoundRequest::Gui {
                row: SELECTION_CLICK,
                column: "Click"
            }]
        );
    }

    /// 0x00636DCE (+0x7F9 controllable byte 0) and 0x00636DE2 (slot 0x1D0, dead): such a member is passed over for the one after
    /// it, in either direction.
    #[test]
    fn cycle_selection_0x00636cd0_passes_over_the_uncontrollable_and_the_dead() {
        let (mut w, members) = party_of(3, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        crate::test_support::set_health(&mut w, members[0], 0.0);
        w.get_mut(members[1]).unwrap().state.insert("controllable", 0);
        crate::game::party::selection::select_next(&mut w, crate::game::party::selection::CYCLE_NEXT);
        assert_eq!(selection(&w), vec![members[2]]);
        crate::game::party::selection::select_next(&mut w, crate::game::party::selection::CYCLE_PREVIOUS);
        assert_eq!(selection(&w), vec![hero], "back past both to the hero");
    }

    /// 0x00636D35: a controlled creature not on the bar (a fifth member), or nobody controlled, gives an index of -1 and the
    /// cycle returns: nothing is selected or changed, no Click.
    #[test]
    fn cycle_selection_0x00636cd0_does_nothing_when_the_controlled_creature_is_off_the_bar() {
        let (mut w, members) = party_of(4, Vec3::new(0.0, -2.0, 0.0));
        let off_bar = members[3];
        assert!(!party_bar(&w).members.contains(&off_bar));
        w.party_state.selection = vec![off_bar];
        w.party_state.selection_changed = false;
        w.interface.sounds.clear();
        crate::game::party::selection::select_next(&mut w, crate::game::party::selection::CYCLE_NEXT);
        assert_eq!(selection(&w), vec![off_bar]);
        assert!(!w.party_state.selection_changed);
        assert!(w.interface.sounds.is_empty());
        w.party_state.selection.clear();
        crate::game::party::selection::select_next(&mut w, crate::game::party::selection::CYCLE_PREVIOUS);
        assert!(selection(&w).is_empty());
        assert!(!w.party_state.selection_changed);
    }

    /// The cycle walks the bar (+0xC8) alone: with the bar's other members dead, the fifth member, living and controllable, is
    /// not reached; the walk wraps to the controlled creature.
    #[test]
    fn cycle_selection_0x00636cd0_never_reaches_a_member_off_the_bar() {
        let (mut w, members) = party_of(4, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        for &m in &members[..3] {
            crate::test_support::set_health(&mut w, m, 0.0);
        }
        w.party_state.selection = vec![hero, members[3]];
        crate::game::party::selection::select_next(&mut w, crate::game::party::selection::CYCLE_NEXT);
        assert_eq!(selection(&w), vec![hero]);
    }

    /// `CCParty::SetSelection` 0x006368F0 (0x00636B91): a changed selection resets the follow's catch-up, and the answer is 1
    /// only where the creature was found (0x00636A9F, set at 0x00636B1B, returned at 0x00636B9D); each change is counted for the
    /// host's music regions, which the old and the new creature's trigger loops (0x00636A1B, 0x00636B05) tell; the same
    /// selection again is not (0x0063697E returns 0).
    #[test]
    fn set_selection_0x006368f0_resets_the_catch_up_and_answers_for_a_found_creature() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        w.party_state.catch_up.insert(members[0], 1.0);
        let serial = w.party_state.selection_serial;
        assert!(crate::game::party::selection::set_selection(&mut w, members[0], false));
        assert_eq!(w.party_state.selection_serial, serial + 1);
        assert!(!crate::game::party::selection::set_selection(&mut w, members[0], false));
        assert_eq!(w.party_state.selection_serial, serial + 1);
        assert!(w.party_state.catch_up.is_empty());
        assert!(
            !crate::game::party::selection::set_selection(&mut w, u32::MAX, false),
            "not a creature: selection cleared, answer 0"
        );
        assert!(selection(&w).is_empty());
        let _ = hero;
    }

    /// `CCParty::SetSelection` 0x00636B73: taking a creature other than the leader tells the training mode
    /// (`TutorialControl::SendEvent(0x424, 0)`), which, waiting for it, gets the event on the controlled creature for `genev_tutorial`.
    #[test]
    fn set_selection_0x006368f0_sends_the_training_mode_its_select_another_event() {
        let (mut w, area) = world();
        let other = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        crate::game::party::membership::set_follower_state(&mut w, other, 1);
        w.interface.training_mode = 2;
        w.interface.tutorials.waiting = Some(crate::gui::tutorials::Waiting {
            step: 1,
            kind: 0x424,
            event: None,
        });
        let hero = w.hero();
        crate::game::party::selection::set_selection(&mut w, hero, false);
        assert_eq!(
            crate::test_support::events(&mut w)
                .iter()
                .filter(|e| e.1 == 0x424)
                .count(),
            0,
            "the leader is not another character"
        );
        crate::game::party::selection::set_selection(&mut w, other, false);
        let sent = crate::test_support::events(&mut w);
        assert_eq!(
            sent.iter()
                .filter(|e| e.1 == 0x424)
                .map(|e| (e.0, e.3.clone()))
                .collect::<Vec<_>>(),
            [(other, vec![2])]
        );
    }

    /// `CCPlayer::RaiseEntryEvents`: with no module the JZ at 0x0069DAA7 leaves the function, so the dead entrant's DEATH
    /// (0x0069DB27, 0x0069DB35) is not raised either. With a module (0x0069DABD not taken) ENTER is queued.
    #[test]
    fn raise_entry_events_raises_nothing_without_a_module_0x0069daa7() {
        let (mut w, _) = world();
        let hero = w.hero();
        crate::test_support::set_health(&mut w, hero, 0.0);
        let module = w.module();
        crate::game::party::player::raise_entry_events(&mut w, hero);
        assert!(w.next_due_to().is_some(), "with the module: ENTER");
        while w.next_due_to().is_some() {}
        w.destroy(module);
        crate::game::party::player::raise_entry_events(&mut w, hero);
        assert!(w.next_due_to().is_none(), "no module, no DEATH");
    }

    /// `CCCreature::IsControlled` (0x006A7D30), the term `CanGlow` ORs in: the creature's id equals the one controlled creature's
    /// (the selection's first), `controlled` answers OBJECT_INVALID, the engine's -1, where none is selected.
    #[test]
    fn is_controlled_is_the_one_controlled_creatures_id_0x006a7d30() {
        let (mut w, area) = world();
        let hero = w.hero();
        let other = creature(&mut w, area, 0, Vec3::ZERO);
        crate::game::party::selection::select(&mut Functions::new(&mut w), hero, false);
        let is_controlled = |w: &crate::world::World, id: u32| id == crate::game::party::selection::controlled(w);
        assert!(is_controlled(&w, hero));
        assert!(!is_controlled(&w, other));
        assert_ne!(crate::game::party::selection::controlled(&w), other);
    }

    /// `CCParty::SelectFirstControllable` 0x00636C00: with no living controllable member the loop ends at 0x00636C2B and
    /// returns; no SetSelection runs, so the selection is not marked changed and the follow's catch-up is not reset.
    #[test]
    fn select_first_controllable_0x00636c00_selects_nothing_when_no_member_can_be() {
        let (mut w, _) = world();
        let hero = w.hero();
        w.party_state.selection.clear();
        w.party_state.selection_changed = false;
        w.party_state.catch_up.insert(hero, 1.0);
        w.interface.sounds.clear();
        call(&mut w, hero, SET_CONTROLLABLE, &[O(hero), I(0)]);
        assert!(!w.party_state.selection_changed);
        assert!(w.party_state.catch_up.contains_key(&hero));
        assert!(w.party_state.selection.is_empty(), "the selection is left as it was");
        assert!(w.interface.sounds.is_empty(), "no SetSelection, no Click");
    }

    /// 0x00636C04-0x00636CA6: the walk starts at the active party's first; with all of them selectable the first is chosen,
    /// not a later one nor the creature made uncontrollable.
    #[test]
    fn select_first_controllable_0x00636c00_takes_the_first_member_in_the_partys_order() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        assert_eq!(crate::game::party::membership::members_in_order(&w)[0], hero);
        w.party_state.selection.clear();
        call(&mut w, hero, SET_CONTROLLABLE, &[O(members[1]), I(0)]);
        assert_eq!(selection(&w), vec![hero]);
    }

    /// 0x00636C62: a member whose controllable byte (+0x7F9) is 0 is passed over, though it is first: the next is chosen.
    #[test]
    fn select_first_controllable_0x00636c00_passes_over_an_uncontrollable_member() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        w.party_state.selection.clear();
        call(&mut w, hero, SET_CONTROLLABLE, &[O(hero), I(0)]);
        assert_eq!(selection(&w), vec![members[0]]);
    }

    /// 0x00636C77: a dead member (slot 0x1D0) is passed over, though it is first and controllable.
    #[test]
    fn select_first_controllable_0x00636c00_passes_over_a_dead_member() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        crate::test_support::set_health(&mut w, hero, 0.0);
        w.party_state.selection.clear();
        call(&mut w, hero, SET_CONTROLLABLE, &[O(members[1]), I(0)]);
        assert_eq!(selection(&w), vec![members[0]]);
    }

    /// 0x00636C9F-0x00636CA6: the choice goes through `SetSelection(id, 1, 1)`: it is the selection alone, controlled, the change
    /// flagged and the Click (row `SELECTION_CLICK`) played.
    #[test]
    fn select_first_controllable_0x00636c00_selects_with_a_click() {
        use crate::game::party::selection::SELECTION_CLICK;
        use crate::gui::sound::SoundRequest;
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        w.party_state.selection.clear();
        w.party_state.selection_changed = false;
        w.interface.sounds.clear();
        call(&mut w, hero, SET_CONTROLLABLE, &[O(members[0]), I(0)]);
        assert_eq!(selection(&w), vec![hero]);
        assert_eq!(crate::game::party::selection::controlled(&w), hero);
        assert!(w.party_state.selection_changed);
        assert_eq!(
            w.interface.sounds,
            vec![SoundRequest::Gui {
                row: SELECTION_CLICK,
                column: "Click"
            }]
        );
    }

    /// `CCParty::Select` 0x00639E50 (0x00639F58, `CALL 0x00698960`): the ON_SELECT script runs inside the select call, so what
    /// it writes is there when select returns, not at the next dispatch.
    #[test]
    fn select_0x00639e50_runs_on_select_inside_the_call() {
        struct Table(std::sync::Arc<crate::scripting::machine::Script>);
        impl crate::scripting::events::Scripts for Table {
            fn load(&mut self, name: &str) -> Option<std::sync::Arc<crate::scripting::machine::Script>> {
                (name == "sel").then(|| self.0.clone())
            }
        }
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        let member = members[0];
        // SetLocalInt(member, "picked", 1): command 64.
        let ops = vec![
            crate::scripting::machine::Op::Const(I(1)),
            crate::scripting::machine::Op::Const(crate::scripting::value::Value::String("picked".into())),
            crate::scripting::machine::Op::Const(O(member)),
            crate::scripting::machine::Op::Action {
                command: SET_LOCAL_INT,
                args: 3,
            },
            crate::scripting::machine::Op::Retn,
        ];
        let mut table = Table(std::sync::Arc::new(crate::scripting::machine::Script::assemble(
            "sel", ops,
        )));
        w.get_mut(member).unwrap().script = "sel".into();
        let mut f = Functions::new(&mut w);
        f.scripts = Some(&mut table);
        assert!(crate::game::party::selection::select(&mut f, member, false));
        assert_eq!(w.get(member).unwrap().locals.ints.get("picked").copied(), Some(1));
    }

    /// `CCParty::SetSelection` 0x006368F0: a click's select (`Select` 0x00639E50) and a cycle
    /// (`CycleSelection` 0x00636CD0) that take a creature play `PlayGUISound(0x2B, "Click")`; a selection that is already just
    /// that creature, and a Shift's append (`AppendToSelection`), play none.
    #[test]
    fn set_selection_0x006368f0_clicks_when_the_selection_took_a_creature() {
        use crate::game::party::selection::SELECTION_CLICK;
        use crate::gui::sound::SoundRequest;
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        let click = SoundRequest::Gui {
            row: SELECTION_CLICK,
            column: "Click",
        };
        assert_eq!(SELECTION_CLICK, 0x2B);
        crate::game::party::selection::select(
            &mut crate::scripting::commands::Functions::new(&mut w),
            members[0],
            false,
        );
        assert_eq!(w.interface.sounds, vec![click.clone()]);
        // Already just it: no second click.
        w.interface.sounds.clear();
        crate::game::party::selection::select(
            &mut crate::scripting::commands::Functions::new(&mut w),
            members[0],
            false,
        );
        assert!(w.interface.sounds.is_empty());
        // The cycle takes the hero: a click.
        crate::game::party::selection::select_next(&mut w, 1);
        assert_eq!(w.interface.sounds, vec![click]);
        // Shift appends, with no SetSelection.
        w.interface.sounds.clear();
        crate::game::party::selection::select(
            &mut crate::scripting::commands::Functions::new(&mut w),
            members[0],
            true,
        );
        assert!(w.interface.sounds.is_empty());
    }

    /// `CCParty::SetSelection` 0x006368F0 (0x00636955-0x00636982): a selection that is exactly the id asked for returns 0 at once:
    /// no Click though `click` is 1, no input-group refresh, no change flagged, the catch-up kept.
    #[test]
    fn set_selection_0x006368f0_of_the_selection_already_made_changes_nothing() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        let m = members[0];
        assert!(crate::game::party::selection::set_selection(&mut w, m, false));
        w.interface.sounds.clear();
        w.party_state.input_group_refreshes.clear();
        w.party_state.selection_changed = false;
        w.party_state.catch_up.insert(m, 1.0);
        let serial = w.party_state.selection_serial;
        assert!(!crate::game::party::selection::set_selection(&mut w, m, true));
        assert!(w.interface.sounds.is_empty());
        assert!(w.party_state.input_group_refreshes.is_empty());
        assert!(!w.party_state.selection_changed);
        assert_eq!(w.party_state.selection_serial, serial);
        assert_eq!(w.party_state.catch_up.get(&m), Some(&1.0));
        assert_eq!(selection(&w), vec![m]);
    }

    /// 0x00636A7D (the selection emptied) and 0x00636AAC (the id pushed): a creature selected is the whole selection, the others
    /// dropped, and so the controlled creature; the answer is 1 (0x00636B1B).
    #[test]
    fn set_selection_0x006368f0_replaces_the_whole_selection_with_the_creature() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        w.party_state.selection = vec![hero, members[0]];
        assert!(crate::game::party::selection::set_selection(&mut w, members[1], false));
        assert_eq!(selection(&w), vec![members[1]]);
        assert_eq!(crate::game::party::selection::controlled(&w), members[1]);
        assert!(w.party_state.selection_changed);
    }

    /// 0x00636A89 (-1 skips the push) and 0x00636A9F (no creature found): the selection is left empty, nobody controlled, and the
    /// answer is 0; an object that is no creature is no creature found.
    #[test]
    fn set_selection_0x006368f0_of_no_creature_empties_the_selection() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        w.party_state.selection = vec![hero, members[0]];
        assert!(!crate::game::party::selection::set_selection(
            &mut w,
            crate::scripting::value::OBJECT_INVALID,
            false
        ));
        assert!(selection(&w).is_empty());
        assert_eq!(
            crate::game::party::selection::controlled(&w),
            crate::scripting::value::OBJECT_INVALID
        );
        let area = w.get(hero).unwrap().area;
        let chest = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "chest",
            "",
            area,
            Vec3::new(1.0, 0.0, 0.0),
        );
        w.party_state.selection = vec![hero];
        assert!(!crate::game::party::selection::set_selection(&mut w, chest, false));
        assert!(w.party_state.selection.is_empty());
    }

    /// 0x00636952: the early return asks for a selection of one; where the id is selected among others, it is not refused but
    /// made the selection alone, answering 1.
    #[test]
    fn set_selection_0x006368f0_of_one_among_several_selected_narrows_to_it() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        w.party_state.selection = vec![members[0], hero];
        w.party_state.input_group_refreshes.clear();
        assert!(crate::game::party::selection::set_selection(&mut w, members[0], false));
        assert_eq!(selection(&w), vec![members[0]]);
        assert_eq!(w.party_state.input_group_refreshes, vec![members[0]]);
    }

    /// 0x00636B20: `RefreshInputEffectGroups` is run on the creature selected, once a call; for -1 on nobody.
    #[test]
    fn set_selection_0x006368f0_refreshes_the_input_groups_of_the_creature_found() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        let hero = w.hero();
        w.party_state.input_group_refreshes.clear();
        crate::game::party::selection::set_selection(&mut w, members[0], false);
        crate::game::party::selection::set_selection(&mut w, hero, false);
        assert_eq!(
            crate::game::party::selection::take_input_group_refreshes(&mut w),
            vec![members[0], hero]
        );
        crate::game::party::selection::set_selection(&mut w, crate::scripting::value::OBJECT_INVALID, false);
        assert!(crate::game::party::selection::take_input_group_refreshes(&mut w).is_empty());
    }

    /// 0x00636B25-0x00636B73: the training event goes by the party's leader (+0x1E8), not by the hero: with a follower made
    /// leader, selecting the hero is selecting another character and sends `SendEvent(0x424, 0)`.
    #[test]
    fn set_selection_0x006368f0_sends_the_training_event_for_anyone_but_the_leader() {
        let (mut w, area) = world();
        let other = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        crate::game::party::membership::set_follower_state(&mut w, other, 1);
        crate::game::party::membership::set_leader(&mut w, other);
        w.interface.training_mode = 2;
        w.interface.tutorials.waiting = Some(crate::gui::tutorials::Waiting {
            step: 1,
            kind: super::SELECTED_ANOTHER,
            event: None,
        });
        crate::game::party::selection::set_selection(&mut w, other, false);
        assert_eq!(
            crate::test_support::events(&mut w)
                .iter()
                .filter(|e| e.1 == super::SELECTED_ANOTHER)
                .count(),
            0,
            "the leader is not another character"
        );
        let hero = w.hero();
        crate::game::party::selection::set_selection(&mut w, hero, false);
        let sent: Vec<u32> = crate::test_support::events(&mut w)
            .iter()
            .filter(|e| e.1 == super::SELECTED_ANOTHER)
            .map(|e| e.0)
            .collect();
        assert_eq!(sent, vec![hero]);
    }

    /// 0x00636B9D-0x00636BA6: the Click wants both the creature found and `click` 1: a found creature with `click` 0, and -1
    /// with `click` 1, play nothing.
    #[test]
    fn set_selection_0x006368f0_clicks_only_for_a_found_creature_and_a_click() {
        use crate::game::party::selection::SELECTION_CLICK;
        use crate::gui::sound::SoundRequest;
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        w.interface.sounds.clear();
        crate::game::party::selection::set_selection(&mut w, members[0], false);
        assert!(w.interface.sounds.is_empty());
        crate::game::party::selection::set_selection(&mut w, crate::scripting::value::OBJECT_INVALID, true);
        assert!(w.interface.sounds.is_empty());
        let hero = w.hero();
        assert!(crate::game::party::selection::set_selection(&mut w, hero, true));
        assert_eq!(
            w.interface.sounds,
            vec![SoundRequest::Gui {
                row: SELECTION_CLICK,
                column: "Click"
            }]
        );
    }

    /// 0x00636B94: the follow's catch-up is reset whatever the id, -1 too.
    #[test]
    fn set_selection_0x006368f0_resets_the_catch_up_for_any_id() {
        let (mut w, members) = party_of(1, Vec3::new(0.0, -2.0, 0.0));
        w.party_state.catch_up.insert(members[0], 1.0);
        assert!(!crate::game::party::selection::set_selection(
            &mut w,
            crate::scripting::value::OBJECT_INVALID,
            false
        ));
        assert!(!w.party_state.catch_up.contains_key(&members[0]));
    }

    /// `CCParty::HandleMessage_ToggleFullPartySelectMessage` 0x00636E40 (0x00636EFE-0x00636F0D): as many selected as there are
    /// living members collapses the selection to its first, through `SetSelection(first, 0, 1)`: no Click.
    #[test]
    fn toggle_full_party_select_0x00636e40_collapses_to_the_first_selected_without_a_click() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.party_state.selection = vec![members[1], hero, members[0]];
        w.interface.sounds.clear();
        select_all(&mut w);
        assert_eq!(selection(&w), [members[1]]);
        assert!(w.interface.sounds.is_empty(), "click 0: no Click");
    }

    /// `CCParty::HandleMessage_ToggleFullPartySelectMessage` 0x00636E40 (0x00636F39): a selection smaller than the living count
    /// runs `SelectAllControllable`: the unselected members are appended in the party's order behind those already selected.
    #[test]
    fn toggle_full_party_select_0x00636e40_appends_every_controllable_member_when_sizes_differ() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.party_state.selection = vec![members[1]];
        select_all(&mut w);
        assert_eq!(selection(&w), [members[1], hero, members[0]]);
    }

    /// `CCParty::HandleMessage_ToggleFullPartySelectMessage` 0x00636E40 (CMP at 0x00636ECB): sizes, not membership. With a dead
    /// member selected beside every living one, 3 selected differ from 2 living: no collapse, and the append adds nobody.
    #[test]
    fn toggle_full_party_select_0x00636e40_a_dead_member_selected_keeps_it_from_collapsing() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        crate::test_support::set_health(&mut w, members[0], 0.0);
        w.party_state.selection = vec![hero, members[0], members[1]];
        select_all(&mut w);
        assert_eq!(selection(&w), [hero, members[0], members[1]]);
    }

    /// `CCParty::HandleMessage_ToggleFullPartySelectMessage` 0x00636E40 (0x00636E50-0x00636EAA): the living count has no
    /// controllable test, so a living uncontrollable member keeps every controllable one selected from collapsing (2 != 3),
    /// and the append (`SelectAllControllable`) passes it over.
    #[test]
    fn toggle_full_party_select_0x00636e40_counts_an_uncontrollable_living_member() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        w.get_mut(members[1]).unwrap().state.insert("controllable", 0);
        w.party_state.selection = vec![hero, members[0]];
        select_all(&mut w);
        assert_eq!(selection(&w), [hero, members[0]]);
    }

    /// `CCParty::OnSelectionChanged` 0x00637220 (0x00637329-0x0063736F): control is the selection's first, whatever order the
    /// selection was made in, and nobody (-1) once the selection is empty.
    #[test]
    fn on_selection_changed_0x00637220_controls_the_selections_first_or_nobody() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        assert!(crate::game::party::selection::set_selection_list(
            &mut w,
            &[members[1], hero],
            true
        ));
        assert_eq!(crate::game::party::selection::controlled(&w), members[1]);
        w.party_state.selection.clear();
        assert_eq!(
            crate::game::party::selection::controlled(&w),
            crate::scripting::value::OBJECT_INVALID
        );
    }

    /// `CCParty::OnSelectionChanged` 0x00637220 (+0xB70 slot +0x54: 1 at 0x006372BD for each selected, 0 at 0x00637322 for each
    /// active member outside the selection): the flag `IsControlled` answers is exactly membership of the selection.
    #[test]
    fn on_selection_changed_0x00637220_marks_the_selected_and_unmarks_the_rest() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -20.0, 0.0));
        let hero = w.hero();
        select_all(&mut w);
        for o in [hero, members[0], members[1]] {
            assert_eq!(
                call(&mut w, hero, crate::scripting::commands::names::IS_CONTROLLED, &[O(o)]),
                [I(1)]
            );
        }
        crate::game::party::selection::set_selection(&mut w, members[0], false);
        assert_eq!(
            call(
                &mut w,
                hero,
                crate::scripting::commands::names::IS_CONTROLLED,
                &[O(members[0])]
            ),
            [I(1)]
        );
        for o in [hero, members[1]] {
            assert_eq!(
                call(&mut w, hero, crate::scripting::commands::names::IS_CONTROLLED, &[O(o)]),
                [I(0)]
            );
        }
    }

    /// `CCParty::OnSelectionChanged` 0x00637220 (`RebuildBar` at 0x006373B5): the bar's selected count follows each change.
    #[test]
    fn on_selection_changed_0x00637220_rebuilds_the_bars_selected_count() {
        let (mut w, members) = party_of(2, Vec3::new(0.0, -20.0, 0.0));
        crate::game::party::selection::set_selection(&mut w, members[0], false);
        assert_eq!(party_bar(&w).selected, 1);
        select_all(&mut w);
        assert_eq!(party_bar(&w).selected, 3);
    }

    /// `CCParty::HandleMessage_ToggleFullPartySelectMessage` 0x00636E40 (JZ at 0x00636ED3): nobody selected and nobody living,
    /// 0 == 0, neither collapses nor appends: the selection stays empty.
    #[test]
    fn toggle_full_party_select_0x00636e40_does_nothing_with_nobody_selected_or_living() {
        let (mut w, _) = party_of(0, Vec3::ZERO);
        let hero = w.hero();
        crate::test_support::set_health(&mut w, hero, 0.0);
        w.party_state.selection.clear();
        w.party_state.selection_changed = false;
        select_all(&mut w);
        assert!(selection(&w).is_empty());
        assert!(!w.party_state.selection_changed);
    }
}
