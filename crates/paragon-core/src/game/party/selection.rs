//! Who the player has selected, and the creature the player controls, which is derived from it.
//!
//! The selection (`CCParty` +0x184) is a list of creatures in the order they were selected; an order a click gives goes
//! to all of them. The controlled creature, whom the camera follows and the keys drive, is the selection's first: every
//! change of the selection ends in its observer (`CCParty::OnSelectionChanged` 0x00637220), which hands the first to
//! `CCPlayer::SetControlled` (0x0069D540, player.rs). Nothing else sets the controlled creature, and nothing clears it:
//! when the selection empties the last controlled creature stays the controlled one.
//!
//! The ways the selection changes, each here:
//! - made one creature (`SetSelection` 0x006368F0): a click's select, a script's SetPrimaryControlled, a member joining
//!   an empty party or the controlled one leaving it, a load's restore;
//! - a click's select (`Select` 0x00639E50), which alone raises ON_SELECT, and the F-keys' select by the bar's slot;
//! - cycled along the bar (`CycleSelection` 0x00636CD0) by the keys, and by a selected creature dying or made
//!   uncontrollable (`Deselect` 0x00639DB0);
//! - added to, by Shift and the box (0x006355A0, 0x00635630), all selected or back to one (0x00636E40).
//!
//! The exe keeps the selection twice (+0x184 the ids, +0x194 the creatures, kept in step by `RebuildSelectionIds`
//! 0x00634260, `RebuildSelectedCreatures` 0x00635B40, `FillSelectedCreatures` 0x00635A90 and `VectorUniqueDifference`
//! 0x006353D0); here it is one list of ids, and those four have nothing to do.

use crate::game::Game;
use crate::game::combat::is_creature;
use crate::game::effects::queries;
use crate::game::party::follow;
use crate::game::party::membership::for_script_set_party_leader;
use crate::game::party::membership::in_party;
use crate::game::party::membership::leader;
use crate::game::party::membership::members;
use crate::game::party::party_bar::party_bar;
use crate::game::party::player::set_controlled;
use crate::gui::tutorials::send_training_event;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// The selection and the controlled creature, and what the host is to be told of their changes.
#[derive(Clone, Debug, bevy_reflect::Reflect)]
pub struct Selection {
    /// The selected creatures in the order selected (+0x184).
    ids: Vec<u32>,
    /// The controlled creature (`CCPlayer` +0x5C, `GetMainControlled`): the selection's first as the observer last
    /// found it; OBJECT_INVALID (the constructor's -1, 0x0069D668) until anyone is selected, and never cleared after.
    controlled: u32,
    /// The creatures `CCCreature::RefreshInputEffectGroups` (0x0069F200) is to be run on, in order, until the host
    /// takes them: `SetSelection`'s for the creature it selected (after 0x00636B05) and `RefreshPoolMemberState`'s for
    /// a pool member that is the controlled one (0x006BBDCB).
    #[reflect(ignore)]
    input_group_refreshes: Vec<u32>,
}

impl Default for Selection {
    fn default() -> Self {
        Self {
            ids: Vec::new(),
            controlled: OBJECT_INVALID,
            input_group_refreshes: Vec::new(),
        }
    }
}

impl Selection {
    /// The selected ids in the order selected.
    pub fn ids(&self) -> &[u32] {
        &self.ids
    }

    /// `RefreshInputEffectGroups` asked for a creature (`RefreshPoolMemberState` 0x006BBDCB).
    pub(crate) fn ask_input_group_refresh(&mut self, o: u32) {
        self.input_group_refreshes.push(o);
    }

    pub(in crate::game::party) fn controlled(&self) -> u32 {
        self.controlled
    }

    pub(in crate::game::party) fn store_controlled(&mut self, o: u32) {
        self.controlled = o;
        self.ask_input_group_refresh(o);
    }

    /// An object given the id a save had for it (`World::rekey`).
    pub(crate) fn rekey(&mut self, old: u32, new: u32) {
        for id in self.ids.iter_mut().chain(&mut self.input_group_refreshes) {
            if *id == old {
                *id = new;
            }
        }
        if self.controlled == old {
            self.controlled = new;
        }
    }

    /// A test's selection, set as it stands with none of the observer's work: the creatures given, the first of them
    /// controlled, nobody controlled for none (the state before anyone is selected).
    #[cfg(test)]
    pub(crate) fn put(&mut self, ids: &[u32]) {
        self.ids = ids.to_vec();
        self.controlled = ids.first().copied().unwrap_or(OBJECT_INVALID);
    }
}

/// The selection as it stands: the selected creatures that still exist, in the order selected. A member destroyed
/// leaves it as the exe's does (`CCParty::Remove` 0x006377E0, forced, from `~CCCreature` 0x006BAFE0); any other
/// creature selected and destroyed is passed over here.
pub fn selection(world: &World) -> Vec<u32> {
    selected_creatures(world).collect()
}

pub(crate) fn selected_creatures(world: &World) -> impl Iterator<Item = u32> + '_ {
    world
        .party_state()
        .selection
        .ids()
        .iter()
        .copied()
        .filter(|&o| is_creature(world, o))
}

/// The creature the player controls (`GetMainControlled`, `CCPlayer` +0x5C; `ControlledCreatureId` 0x00606F10 reads the
/// same): the selection's first as its observer last saw it, kept when the selection empties (`CCPlayer::SetControlled`
/// returns at once for none, 0x0069D554); OBJECT_INVALID before anyone was selected. It is the follow's leader.
pub fn controlled(party: &crate::game::party::PartyData) -> u32 {
    party.selection.controlled
}

/// `CCParty::OnSelectionChanged` (0x00637220), the selection's observer, which every change of the selection runs: the
/// first selected, or none, is handed to `CCPlayer::SetControlled` ([`set_controlled`]); then its last call,
/// `SetSelectedChar(GetControlledCreatureId())` (0x00637432-0x0063743A), the GUI system's, is told the host
/// ([`SelectionChanged`]), which carries it out on the screens' creature in the order told. The selected flags (+0xB70)
/// it writes are read from the selection; the `SelectedChar` token (0x00637420) is the controlled creature, read live.
pub(crate) fn on_selection_changed(world: &mut World) {
    let current = selection(world);
    let first = current.first().copied().unwrap_or(OBJECT_INVALID);
    set_controlled(world, first);
    let controlled = controlled(world.party_state());
    world.tell(SelectionChanged { controlled });
}

/// The end of a selection's observer (`CCParty::OnSelectionChanged` 0x00637220) told the host: its
/// `SetSelectedChar(GetControlledCreatureId())` (0x0063743A), `controlled` the creature controlled then
/// ([`crate::gui::tree::Tree::on_selection_changed`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct SelectionChanged {
    pub controlled: u32,
}

/// The selection made one creature (`CCParty::SetSelection` 0x006368F0): false where it already is just that. In order:
/// - the old first creature's triggers are left (`OnExit(1)` of each in its set, 0x00636A1B) and, once the list holds
///   the new one, its triggers entered (`OnEnter(1)`, 0x00636B05): the music regions each stands in are crossed again
///   for the creature now controlled ([`crate::game::combat::aoe::trigger_entered_or_exited`]); between them the host
///   is told ([`SelectionSet`]) for the old creature's steering;
/// - the list is emptied and, for a creature, holds the id; its triggers told and its input groups refreshed
///   (`RefreshInputEffectGroups` 0x0069F200); the training mode hears of a selection other than the leader's
///   (`TutorialControl::SendEvent(0x424, 0)` 0x00636B73);
/// - the observer runs ([`on_selection_changed`]): control passes to it, each AI level given again; no command is
///   cleared;
/// - the follow's catch-up is reset (`PartyFollow::ResetCatchUp` 0x00760C60, at 0x00636B91);
/// - with `click` and the creature found, the Click is played (`PlayGUISound(`[`SELECTION_CLICK`]`, "Click")`
///   0x00636B9D).
///
/// Any creature may be selected, in the party or not (SetPrimaryControlled's). True where the id's creature was found.
pub fn set_selection(world: &mut World, o: u32, click: bool) -> bool {
    if world.party_state().selection.ids == [o] {
        return false;
    }
    let previous = selection(world);
    let crossed = |world: &mut World, creature: Option<&u32>, enter: bool| {
        let regions = creature
            .and_then(|&c| world.creature(c))
            .map_or_default(|c| c.regions.clone());
        for trigger in regions {
            crate::game::combat::aoe::trigger_entered_or_exited(world, trigger, enter, true);
        }
    };
    crossed(world, previous.first(), false); // 0x00636A1B
    let found = is_creature(world, o);
    world.party_state_mut().selection.ids = if found { vec![o] } else { Vec::new() };
    world.tell(SelectionSet {
        from: previous.first().copied().unwrap_or(OBJECT_INVALID),
        to: if found { o } else { OBJECT_INVALID },
    });
    crossed(world, found.then_some(&o), true); // 0x00636B05
    let s = &mut world.party_state_mut().selection;
    // A change of control requests the refresh in store_controlled, including box selection.
    // Single selection also refreshes when narrowing a group to its existing controller.
    if found && s.controlled == o {
        s.ask_input_group_refresh(o);
    }
    if o != OBJECT_INVALID && o != leader(world.party_state()) {
        world.with_script_host(|f| send_training_event(f, SELECTED_ANOTHER, 0));
    }
    on_selection_changed(world);
    follow::reset_catch_up(world);
    if found && click {
        world.tell(crate::gui::sound::SoundRequest::Gui {
            row: SELECTION_CLICK,
            column: "Click",
        });
    }
    found
}

/// A `SetSelection` (0x006368F0) that changed the selection, told the host at each call: where `from` is not `to`, its
/// steering reset (`PlayerSteering::Reset` 0x00763830) and its look-at offset zeroed (0x00636A61); the triggers each
/// stands in are left and entered by [`set_selection`] itself. Either is OBJECT_INVALID for none (an empty selection
/// before, no creature found).
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct SelectionSet {
    pub from: u32,
    pub to: u32,
}

/// The interface sound row `SetSelection` (0x006368F0) plays: `PlayGUISound(0x2B, "Click")`.
pub(crate) const SELECTION_CLICK: i32 = 0x2B;

/// `EVENT_TYPE_TRAINING_SELECT_CHARACTER`'s number (1060): what a selection other than the leader's sends the training
/// mode.
const SELECTED_ANOTHER: i32 = 0x424;

/// The creatures `RefreshInputEffectGroups` (0x0069F200) was asked for since the host last asked, in order: the host
/// runs [`crate::game::creature_update::refresh_input_effect_groups`] on its input modes for each.
pub fn take_input_group_refreshes(world: &mut World) -> Vec<u32> {
    std::mem::take(&mut world.party_state_mut().selection.input_group_refreshes)
}

/// A load's restore of the selected character (`CCParty::Load` 0x00637D50 then `RestoreSelection` 0x00638560, from
/// 0x006C8276 after the party is placed): the leader first, given to `ForScript_SetPartyLeader` as a script's is
/// (0x00637ED3-0x00637EDD: an id naming no creature changes nothing, and the talk tables follow the leader's gender);
/// then `SetSelection(saved)` unless it is -1, with no controllable or alive test; a saved -1 leaves what the joins
/// selected.
pub fn restore_selected(world: &mut World, saved: u32, leader: u32) {
    for_script_set_party_leader(world, leader); // CALL 0x00636180 at 0x00637EDD
    if saved != OBJECT_INVALID {
        set_selection(world, saved, false);
    }
}

/// The selection replaced by `ids` (`CCParty::SetSelection(list, clearFirst)` 0x00635630, the box select's release; its
/// caller keeps the order of the list). Nothing happens, and false, for an empty list or when any id has no creature
/// (checked before anything is touched). With `clear_first` the old selection is dropped; either way each id is
/// appended once, in the list's order. Then the observer runs (slot +0x24 of +0x194 at 0x00635849), whether or not the
/// list changed anything. No ON_SELECT is raised.
pub fn set_selection_list(world: &mut World, ids: &[u32], clear_first: bool) -> bool {
    if ids.is_empty() || ids.iter().any(|&o| !is_creature(world, o)) {
        return false;
    }
    let s = &mut world.party_state_mut().selection;
    if clear_first {
        s.ids.clear();
    }
    for &o in ids {
        if !s.ids.contains(&o) {
            s.ids.push(o);
        }
    }
    on_selection_changed(world);
    true
}

/// One creature appended to the selection unless it is there (`CCParty::AppendToSelection` 0x006355A0): false for an id
/// with no creature. The observer runs for every creature, appended or already there (`NotifyObservers` after both
/// pushes, daodecomp `src/Game/CCParty.cpp:1585`), so control passes to the first selected.
pub(crate) fn append_to_selection(world: &mut World, o: u32) -> bool {
    set_selection_list(world, &[o], false)
}

/// A creature taken out of the selection where it is in it, as a member leaving the active party is (`CCParty::Remove`
/// 0x006377E0 at 0x00637980), the observer told (slot +0x24): where it was the first, control passes to the next first.
pub(in crate::game::party) fn take_out(world: &mut World, o: u32) {
    let ids = &mut world.party_state_mut().selection.ids;
    if let Some(at) = ids.iter().position(|&s| s == o) {
        ids.remove(at);
        on_selection_changed(world);
    }
}

/// Every controllable, living member of the active party not yet selected appended, in the party's order
/// (`CCParty::SelectAllControllable` 0x00635860: the active list +0x234, a creature with +0x7F9 set and slot +0x1D0 =
/// 0).
pub(crate) fn select_all_controllable(world: &mut World) {
    for o in members(world) {
        if !world.party_state().selection.ids.contains(&o) && selectable(world, o) {
            append_to_selection(world, o);
        }
    }
}

/// Select all, a toggle (`CCParty::HandleMessage_ToggleFullPartySelectMessage` 0x00636E40): where as many are selected
/// as the active party has living members, the selection collapses to its first (`SetSelection(first, 0, 1)`, no
/// Click), or stays empty where both are none; else every controllable living member is appended
/// (`SelectAllControllable` 0x00635860). The toggle compares the counts, not who (CMP at 0x00636ECB).
pub fn select_all(world: &mut World) {
    let living = members(world)
        .into_iter()
        .filter(|&o| world.get(o).is_some() && !world.creature_dead(o))
        .count();
    let s = selection(world);
    if s.len() == living {
        if let Some(&first) = s.first() {
            set_selection(world, first, false); // 0x00636F0D
        }
        return;
    }
    select_all_controllable(world); // 0x00636F39
}

/// Whether a creature may be selected (Party::Select's test, and the cycling's): controllable (+0x7F9) and alive. Who
/// is offered (the party's members) is the callers'.
fn selectable(world: &World, o: u32) -> bool {
    world
        .creature(o)
        .is_some_and(|c| !world.creature_dead(o) && c.control.controllable)
}

/// script.ldf's `EVENT_TYPE_ON_SELECT`.
pub const ON_SELECT: i32 = crate::scripting::event_types::on_select::KIND;

/// A click's select (`CCParty::Select` 0x00639E50; `SelectCharacterMessage`'s handler 0x00639F90 is `Select(id, 0)`),
/// of a controllable living creature: `add` false makes it the selection, so controlled, and where that changed the
/// selection runs ON_SELECT (89) on it at once, the id its creator and its target (`CCObject::RunEventScript`
/// 0x00639F58); `add` true (Shift) appends it (`AppendToSelection` 0x006355A0), or takes it out where others are
/// selected, control kept. Only this select raises ON_SELECT.
pub fn select(game: &mut Game<'_>, o: u32, add: bool) -> bool {
    let world = &mut *game.world;
    // The Shift path takes a selected creature out whether or not it is still selectable (0x00639EB9, then 0x00639ED7),
    // where more than one is selected (+0x184's size, 0x00639EBB-0x00639ED4).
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
        append_to_selection(world, o); // CALL 0x006355A0 at 0x00639EF0
        return true;
    }
    // SetSelection answering nonzero (0x00639F09 not taken) sends ON_SELECT.
    if set_selection(world, o, true) {
        let event = crate::scripting::event_types::on_select::party_select(o);
        crate::scripting::delivery::run_event_script(game, o, event); // CALL 0x00698960 at 0x00639F58
    }
    true
}

/// `GameModeExplore::HandleMessage_SelectPartyMemberUnderCursorMessage` (0x0070C0B0): the cursor's object
/// (explore+0xCC, the hover `UpdateCursor` 0x0070F270 keeps) is selected as a click selects it ([`select`], `CALL
/// 0x00639E50`), the message's byte (+4, Shift's binding) as `add`. The message is handled whatever the select answers
/// (`MOV AL,0x1` at 0x0070C0D2).
pub fn handle_message_select_party_member_under_cursor_message(game: &mut Game<'_>, object: u32, add: bool) -> bool {
    select(game, object, add);
    true
}

/// F1 to F4 (`CCParty::HandleMessage_SelectPartyMemberIndexMessage` 0x00639FB0): the message's slot (its word at +4,
/// 0x00639FBA) names the party bar's member there (+0xC8, [`party_bar`]: a summoned creature or a missing one takes no
/// slot), which is selected as a click selects it ([`select`], `CALL 0x00639E50` at 0x0063A00C), the message's byte at
/// +6 (Shift's "Inclusive" bindings) adding it. A slot past the bar's members selects no one (`JNC` at 0x00639FE3). The
/// message is always taken (`MOV AL, 0x1` at 0x0063A014).
pub fn handle_message_select_party_member_index_message(game: &mut Game<'_>, index: u16, add: bool) -> bool {
    if let Some(&member) = party_bar(&*game.world).members.get(usize::from(index)) {
        select(game, member, add);
    }
    true
}

/// The step `SelectNextCharacterMessage`'s handler hands `CCParty::CycleSelection` (`MOV dword ptr [ESP + 0x4], 0x1` at
/// 0x00636E20).
pub const CYCLE_NEXT: i32 = 1;
/// The step `SelectPreviousCharacterMessage`'s handler hands it (`MOV dword ptr [ESP + 0x4], 0xffffffff` at
/// 0x00636E30).
pub const CYCLE_PREVIOUS: i32 = -1;

/// The next (`step` 1) or previous (-1) character made the selection (`CCParty::CycleSelection` 0x00636CD0): from the
/// controlled creature's slot on the party bar (+0xC8: the first four active members that are not summoned creatures,
/// [`party_bar`]), by the step, wrapping, past the uncontrollable and the dead (+0x7F9, slot +0x1D0), and made the
/// selection with the Click (`SetSelection(that, 1, 1)` 0x00636DFB). Nothing where the controlled creature is not on
/// the bar (0x00636D35). Wrapping round to the controlled creature itself takes it whatever it is (0x00636D98): it
/// stays selected, a corpse if it is one.
pub fn select_next(world: &mut World, step: i32) {
    let bar = party_bar(world).members;
    let me = controlled(world.party_state());
    let Some(at) = bar.iter().position(|&o| o == me) else {
        return;
    };
    let n = bar.len() as i32;
    let next = (1..=n)
        .map(|i| bar[(at as i32 + step * i).rem_euclid(n) as usize])
        .find(|&o| o == me || selectable(world, o));
    if let Some(next) = next {
        set_selection(world, next, true);
    }
}

/// `CCParty::Deselect` (0x00639DB0): nothing for a creature not selected (0x00639DC5); with more than one selected
/// (0x00639DF5) it is taken out (0x00639E13, 0x00639E2C) and the observer runs, so where it was the first control
/// passes to the next first; else the selection cycles to the next character (`CycleSelection(1)`, 0x00639DFE), and
/// with nobody to take it the creature stays selected.
pub fn deselect(world: &mut World, o: u32) {
    let s = selection(world);
    if !s.contains(&o) {
        return;
    }
    if s.len() > 1 {
        world.party_state_mut().selection.ids = s.iter().copied().filter(|&c| c != o).collect();
        on_selection_changed(world);
    } else {
        select_next(world, CYCLE_NEXT);
    }
}

/// A creature dead (the death's Deselect, 0x00639DB0, DAOLib dev/COMBAT.md): out of the selection where several are
/// selected; the only one selected gives way to the next character, and with none such stays selected, the corpse
/// controlled. The engine's gate (0x007AB49D-0x007AB4C2) is the creature's `IsInParty` byte +0x504, set at
/// 0x006BD51E-0x006BD52E to `CCParty::IsInParty(id)` (0x00631830): the active list holds it ([`in_party`]).
pub fn on_death(world: &mut World, o: u32) {
    if in_party(world, o) {
        deselect(world, o);
    }
}

/// `CCCreature::ForScript_SetControllable` (0x006A5F40), which the script command (0x00660FF0) and a save's load of a
/// creature (`CCCreature::LoadFromStruct` 0x006BE980, the call at 0x006BEEA1) both call: the creature's controllable
/// byte (+0x7F9), and, where there is a party, for one made uncontrollable the party's Deselect of it (0x006A5F65),
/// then, where nobody has ever been controlled (`GetControlledCreatureId` -1, 0x006A5F79), the first living
/// controllable member of the active party selected (`SelectFirstControllable` 0x00636C00, `SetSelection(id, 1, 1)`);
/// with none found its loop ends (0x00636C2B) and nothing is selected or cleared.
pub fn for_script_set_controllable(world: &mut World, o: u32, controllable: bool) {
    let Some(c) = world.creature_mut(o) else { return };
    c.control.controllable = controllable;
    if controllable || world.get(world.party()).is_none() {
        return;
    }
    deselect(world, o); // CALL 0x006A5F65
    if controlled(world.party_state()) == OBJECT_INVALID
        && let Some(first) = members(world).into_iter().find(|&p| selectable(world, p))
    {
        set_selection(world, first, true); // 0x00636CA6
    }
}

/// The selected creatures whose effect flags do not meet `mask` (`CCParty::GetSelectionFiltered` 0x006360C0 over
/// +0x194; `EffectsHolder::GetEffectsFlags` 0x00A64740): the movers of a group order (mask 0x81) and the primary
/// click's (0x80).
pub fn selection_filtered(world: &World, tables: &dyn Data, mask: i32) -> Vec<u32> {
    selected_creatures(world)
        .filter(|&o| queries::effects_flags(world, tables, o) & mask == 0)
        .collect()
}

/// Whether an object is in a room a member stands in (`CCParty::IsObjectInMemberRoom` 0x00637460, called by
/// `CCPlaceable::IsWithinCameraRange` 0x0074CA20 alone): the rooms of `members` (`GatherMemberRooms` 0x00635FD0, none
/// of -1; with its flag the exe first refreshes each member's room, the host's to do before asking), and the object's
/// own room (+0x150) is one of them, or, for a placeable (the only class whose slot 0x24 `AsPlaceable` answers itself),
/// either of its RoomIDs (+0x6A8, +0x6AC, [`crate::world::rooms::ROOM_1`] and `ROOM_2`), so a RoomID of -1 matches
/// none. `room_of` is the host's room of an object (+0x150), none where it stands in none.
pub fn is_object_in_member_room(world: &World, members: &[u32], room_of: impl Fn(u32) -> Option<i32>, o: u32) -> bool {
    let rooms = crate::world::rooms::gather_member_rooms(members, &room_of);
    let ids = world.get(o).map_or([None, None], |_| {
        [crate::world::rooms::ROOM_1, crate::world::rooms::ROOM_2]
            .map(|k| world.object_field(o, k).and_then(|v| v.word()))
    });
    std::iter::once(room_of(o))
        .chain(ids)
        .flatten()
        .any(|r| r != -1 && rooms.contains(&r))
}

/// `CCModule::CurrentArea` (0x005FE470): the module's shared character stage while it is switched to
/// ([`crate::world::area_list::ModuleLists::stage_area`]: +0x388 set and its byte +0x45C nonzero, 0x005FE481), else the
/// area of the player's controlled creature (0x005FE49A through slot 0xA0), and none with no player or no controlled
/// creature (0x005FE4A7).
pub fn current_area(world: &World) -> Option<u32> {
    world
        .module_lists()
        .stage_area
        .or_else(|| world.place(controlled(world.party_state())).map(|c| c.area))
}

/// `CClientExoApp::GetControlledCreatureArea` (0x005D6B30): the controlled creature (`GetControlledCreature`
/// 0x005D5CC0, a creature alone), its area id (+0x254, `GetControlledCreatureAreaId` 0x005D5CD0) and that id as an area
/// (`GetAreaById` 0x005D5960: an object of the area type, else null). None where any of them is missing.
pub fn get_controlled_creature_area(world: &World) -> Option<u32> {
    world
        .get(controlled(world.party_state()))
        .filter(|c| c.kind == ObjectType::Creature)
        .and(world.place(controlled(world.party_state())))
        .map(|c| c.area)
        .filter(|&a| world.get(a).is_some_and(|o| o.kind == ObjectType::Area))
}

/// `ScriptBackend::GetControlledArea` (0x0062FD10): the controlled creature's area, none with an empty active party
/// (the `JZ`s at 0x0062FD19 and 0x0062FD26), no such creature (`GetCreatureById` 0x005D58C0, a creature alone: `JZ` at
/// 0x0062FD4A) or a creature in no area (`CCObject::Area` 0x00695180, the tail jump at 0x0062FD51: [`World::area`]).
/// The exe answers 0 for each, and the script commands then do nothing.
pub fn get_controlled_area(world: &World) -> Option<u32> {
    if world.party_state().membership.active().is_empty() {
        return None;
    }
    let creature = controlled(world.party_state());
    world.get(creature).filter(|c| c.kind == ObjectType::Creature)?; // CALL 0x005D58C0 at 0x0062FD43
    world.area(creature) // JMP 0x00695180 at 0x0062FD51
}
