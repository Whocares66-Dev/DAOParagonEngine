//! The party's selection as a set, and the party's lists the exe keeps beside it: the box select's replacement of the
//! whole selection (`CCParty::SetSelection(list)` 0x00635630), the append (0x006355A0), select-all-controllable
//! (0x00635860), the selection less the creatures under a set of effect flags (0x006360C0), the rooms the active
//! members stand in (0x00635FD0, 0x00637460), the party picker's entries (0x00638580) and the controlled creature's area
//! (`CCPlayer::GetControlledCreatureAreaId` 0x0069D320). The single-creature entry (0x006368F0), the click's select and
//! the cycling are in `party.rs`.
//!
//! The exe keeps the selection twice (+0x184 the ids, +0x194 the creatures) and keeps them in step with
//! `RebuildSelectionIds` (0x00634260), `RebuildSelectedCreatures` (0x00635B40), `FillSelectedCreatures` (0x00635A90) and
//! `VectorUniqueDifference` (0x006353D0); here the selection is one list of ids ([`crate::game::party::selection`] drops
//! the ones that no longer exist), so those four have nothing left to do.

use super::{is_creature, members_in_order, selectable};
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::game::Data;

/// The selection replaced by `ids` (`CCParty::SetSelection(list, clearFirst)` 0x00635630, the box select's release; its
/// caller keeps the order of the list). Nothing happens, and false, for an empty list or when any id has no creature
/// (checked before anything is touched). With `clear_first` the old selection is dropped; either way each id is
/// appended once, in the list's order. Then the selected creatures' observer runs (slot +0x24 of +0x194 at 0x00635849,
/// `CCParty::OnSelectionChanged` 0x00637220), whether or not the list changed anything: control is the selection's first,
/// with the old and new creature's AI levels given again and the new one's area made current where it differs
/// ([`super::set_controlled`]). No ON_SELECT is raised.
pub fn set_selection_list(world: &mut World, ids: &[u32], clear_first: bool) -> bool {
    if ids.is_empty() || ids.iter().any(|&o| !is_creature(world, o)) {
        return false;
    }
    let old = super::controlled(world);
    if clear_first {
        world.party_state.selection.clear();
    }
    for &o in ids {
        if !world.party_state.selection.contains(&o) {
            world.party_state.selection.push(o);
        }
    }
    world.party_state.selection_changed = true;
    super::set_controlled(world, old);
    true
}

/// The box select's list while a drag lasts (`GameModeExplore::RebuildDragSelection` 0x007121E0): the living members of the
/// active party, in its order (+0x234; `ForScript_IsDead` false, no controllable test), whose origin (+0x120), as `project`
/// puts it on the screen in whole pixels (the camera's slot +0x48 at 0x0071238E, its two ints; `None` where its flag is
/// clear, 0x007123A5: a point not in front of the camera, which is in no box), is in the box between the drag's `start` (`s_dragSelectStart` 0x00C36010) and the `cursor`
/// (`AxisPair(CursorPosition)` at 0x0071224C): its left and top the two points' least, its width and height their spans
/// (0x00712251-0x00712297), half-open ([`crate::camera::contains_point_with_margin`] with no margin, 0x007123B4). With
/// `inclusive` (input 49, `InclusiveDragSelect`: IsDown at 0x0071220F) those already selected are taken too
/// (`ForScript_IsControlled` 0x007123D0, a vector-contains on the selection), wherever they are. The host marks each one for
/// the glow (`SetDragSelectHighlight` 0x0070C900). The list is the answer: the caller's is replaced, as the exe clears it
/// first (0x0071222E), and with no party (0x007122A2) it is empty, as with no members here.
///
/// Left: the scratch vector reserved to 9 (0x007122DC-0x007122EB, freed at 0x00712431), never read; the `s_default`
/// element for an index past the list (0x00712319), the index being under the list's own size (0x00712425); the skip of
/// a member id with no creature (0x00712330), [`super::members_in_order`] holding only creatures that exist.
pub fn rebuild_drag_selection(
    world: &World,
    start: [i32; 2],
    cursor: [i32; 2],
    project: impl Fn(u32) -> Option<[i32; 2]>,
    inclusive: bool,
) -> Vec<u32> {
    let corner = [start[0].min(cursor[0]), start[1].min(cursor[1])];
    let size = [
        (start[0].max(cursor[0]) - corner[0]) as f32,
        (start[1].max(cursor[1]) - corner[1]) as f32,
    ];
    let corner = [corner[0] as f32, corner[1] as f32];
    // The exe's test is all in ints; whole numbers keep the floats' sums as exact.
    let in_box = |m| {
        project(m).is_some_and(|[x, y]| {
            crate::camera::contains_point_with_margin(corner, size, [x as f32, y as f32], [0.0; 2])
        })
    };
    let selected = super::selection(world);
    super::members_in_order(world)
        .into_iter()
        .filter(|&m| !world.creature_dead(m) && (in_box(m) || (inclusive && selected.contains(&m))))
        .collect()
}

/// The most twice the select hold's horizontal distance from its start may be without a box (`UpdateDragSelect`
/// 0x00712450: `CMP EAX, 0x7` at 0x00712589, `JLE` past the call at 0x0071258C).
pub const DRAG_SELECT_BEGIN: i32 = 7;

/// Whether the select hold, begun at `start` (`s_dragSelectStart` 0x00C36010) and now at `cursor`
/// (`AxisPair(CursorPosition)` at 0x00712575), begins the box: `UpdateDragSelect` (0x00712450) calls
/// `GameModeExplore::BeginDragSelect` (0x0070BDB0) once twice the horizontal distance exceeds [`DRAG_SELECT_BEGIN`] (4
/// pixels); x alone is loaded and compared (0x0071257A). BeginDragSelect sets the dragging flag (0x00C35E75), which holds until
/// the release (0x00712613); the box it puts at the start (0x0070BDE3) is given its corners ([`drag_select_corners`]) in the
/// same frame (0x00712654 -> 0x007126F2).
///
/// Left: the moved flag 0x00C35E76 it clears (0x0070BDBC), read only to set itself (0x007126B4-0x007126DF); the null box
/// test (0x0070BDD5), its one caller having returned on a null box (0x00712470).
pub fn begin_drag_select(start: [i32; 2], cursor: [i32; 2]) -> bool {
    (cursor[0] - start[0]).abs() * 2 > DRAG_SELECT_BEGIN
}

/// The drag box's corners while it lasts (`UpdateDragSelect` 0x00712450, 0x0071267C-0x007126BF, handed
/// `SelectionBox::SetCorners` 0x00554E80 at 0x007126F2): the least and the greatest of the drag's `start` and the `cursor`
/// on each axis, top-left then bottom-right.
pub fn drag_select_corners(start: [i32; 2], cursor: [i32; 2]) -> ([i32; 2], [i32; 2]) {
    (
        [start[0].min(cursor[0]), start[1].min(cursor[1])],
        [start[0].max(cursor[0]), start[1].max(cursor[1])],
    )
}

/// The drag's start while it has none (`UpdateDragSelect::s_noDragStart`, 0x00C361D0 and 0x00C361D4, both set to -1 at
/// 0x007124EB on the first call). A cursor at it (`AxisPair(CursorPosition)` with no pointer) is no start either
/// (0x0071251B-0x0071252E).
pub const NO_DRAG_START: [i32; 2] = [-1, -1];

/// The explore mode's box select between frames (`GameModeExplore`'s statics): the drag's start (`s_dragSelectStart`
/// 0x00C36010), the dragging flag (`s_dragSelecting` 0x00C35E75), the list (`s_dragSelection` 0x00C36018) and whether
/// its members' drag-select byte (+0x430, `SetDragSelectHighlight` 0x0070C900) is set.
#[derive(Clone, Debug, PartialEq)]
pub struct DragSelect {
    start: [i32; 2],
    dragging: bool,
    list: Vec<u32>,
    marked: bool,
}

impl Default for DragSelect {
    fn default() -> Self {
        Self {
            start: NO_DRAG_START,
            dragging: false,
            list: Vec::new(),
            marked: false,
        }
    }
}

impl DragSelect {
    /// A box being dragged (the dragging flag 0x00C35E75).
    pub fn dragging(&self) -> bool {
        self.dragging
    }

    /// The members whose drag-select byte is set (for the glow): the list as last marked, none once cleared.
    pub fn inside(&self) -> &[u32] {
        if self.marked { &self.list } else { &[] }
    }

    /// Whether the hold has a start (the start not [`NO_DRAG_START`]).
    pub fn has_start(&self) -> bool {
        self.start != NO_DRAG_START
    }

    /// One frame of `GameModeExplore::UpdateDragSelect` (0x00712450), given whether `DragSelect` (input 0x30) or
    /// `InclusiveDragSelect` (0x31) is `held`, the `cursor` (`AxisPair(CursorPosition)`, input 0x2B), whether the
    /// inclusive input is down and the members' screen pixels (`project`, for [`rebuild_drag_selection`]). Answers the
    /// box's corners where it is shown this frame (visible byte +0x78 set, 0x00712668), `None` where hidden (0x00712625).
    ///
    /// With no drag on, a hold with no start takes the cursor as its start (0x0071254C); one with a start begins the drag
    /// when [`begin_drag_select`] says so; no hold drops the start and clears the marks (0x00712630-0x0071264F). With a
    /// drag on, the hold rebuilds the list and marks it (0x007125AB-0x007125C5); the release clears the marks, gives the
    /// list to [`set_selection_list`] with the old selection dropped (0x00712603; an empty list changes nothing) and ends
    /// the drag with no start (0x00712608-0x0071261F). The list is kept after the release: a drag that begins and is
    /// released the next frame, never rebuilt, hands the last drag's list again.
    ///
    /// Left: the null selection box (0x00712470), the GUI system's constructor 0x00524240 always making it; the null party
    /// (0x007125E1), which [`set_selection_list`] meets as ids with no creature; the moved flag 0x00C35E76
    /// (0x007126B4-0x007126DF), set but never read to any end; the gate that only hides the box (0x0071248A-0x00712497:
    /// the camera controller's slot 0x40 false in a mode that is not combat), the explore controller's slot answering
    /// true and the caller running this in the explore and combat modes alone.
    pub fn update_drag_select(
        &mut self,
        world: &mut World,
        held: bool,
        cursor: [i32; 2],
        inclusive: bool,
        project: impl Fn(u32) -> Option<[i32; 2]>,
    ) -> Option<([i32; 2], [i32; 2])> {
        if !self.dragging {
            if !held {
                self.marked = false;
                self.start = NO_DRAG_START;
            } else if !self.has_start() {
                self.start = cursor;
            } else if begin_drag_select(self.start, cursor) {
                self.dragging = true;
            }
        } else if held {
            self.list = rebuild_drag_selection(world, self.start, cursor, project, inclusive);
            self.marked = true;
        } else {
            self.marked = false;
            set_selection_list(world, &self.list, true);
            self.dragging = false;
            self.start = NO_DRAG_START;
            return None;
        }
        self.dragging.then(|| drag_select_corners(self.start, cursor))
    }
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
    super::selection(world)
        .into_iter()
        .filter(|&o| crate::game::effects::effects_flags(world, data, o) & mask == 0)
        .collect()
}

/// The effects flag `GameModeExplore::UpdateSelectedTargetMarker` (0x00712700) leaves a selected member out for
/// (`CCParty::GetSelectionFiltered(0x80, ..)`, `PUSH 0x80` at 0x00712747).
pub const MARKER_FILTER: i32 = 0x80;

/// `GameModeExplore::AttackTarget` (0x0070B980): a creature's attack target (`[[creature+0xC60]+4]`), -1 (none here) for a dead one.
pub fn attack_target(world: &World, creature: u32) -> Option<u32> {
    if world.is_dead(creature) {
        None
    } else {
        world.get(creature).and_then(|o| o.creature.attack_target)
    }
}

/// The target every selected member attacks, as `UpdateSelectedTargetMarker` (0x00712700) finds it: over the selection with the members
/// that [`MARKER_FILTER`] bars left out (0x00712747), the first member's [`attack_target_unless_dead`] (0x00712787), none (-1)
/// as soon as any other's differs (0x007127A6), a dead member's counting as -1 so that it breaks the agreement; none with no
/// member left or no party.
pub fn common_attack_target(world: &World, data: Option<&dyn Data>) -> Option<u32> {
    let members = selection_filtered(world, data, MARKER_FILTER);
    let first = attack_target(world, *members.first()?);
    if members.iter().all(|&m| attack_target(world, m) == first) {
        first
    } else {
        None
    }
}

/// `GameModeExplore::UpdateSelectedTargetMarker` (0x00712700), each explore (and combat) update: where the
/// [`common_attack_target`] is not the one marked before (the static `s_markedTargetId` 0x00C06798, `marked_target`,
/// 0x007127D8), the new one, where it names a creature (`GetCreatureById` 0x005D58C0), has its cursor-targeted byte set
/// (`SetCursorTargeted(1)` 0x006AAE00, +0xA10, 0x007127FE), then the old one, where it names a creature, has it cleared
/// (0x0071280B), and the new is kept (0x00712810). The byte holds while no explore update runs.
pub fn update_selected_target_marker(world: &mut World, data: Option<&dyn Data>) {
    let target = common_attack_target(world, data);
    let marked = world.interface.marked_target;
    if marked == target {
        return;
    }
    for (id, on) in [(target, true), (marked, false)] {
        if let Some(c) = id.and_then(|id| world.get_mut(id))
            && c.kind == crate::world::ObjectType::Creature
        {
            c.creature.cursor_targeted = on;
        }
    }
    world.interface.marked_target = target;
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

/// The area the player's controlled creature is in (`CCPlayer::GetControlledCreatureAreaId` 0x0069D320, creature
/// +0x254), OBJECT_INVALID (-1) where none is controlled. `ScriptBackend::GetControlledArea` 0x0062FD10 (SetAtmosphere and its
/// kin, the arrival area, the portraits) answers 0 for no party or no creature, where this is -1: neither names an area.
pub fn controlled_area(world: &World) -> u32 {
    world.get(super::controlled(world)).map_or(OBJECT_INVALID, |c| c.area)
}

/// `CCModule::CurrentArea` (0x005FE470): the module's shared character stage while it is switched to ([`World::stage_area`]: +0x388 set
/// and its byte +0x45C nonzero, 0x005FE481), else the area of the player's controlled creature (0x005FE49A through slot 0xA0), and 0
/// (none) with no player or no controlled creature (0x005FE4A7).
pub fn current_area(world: &World) -> Option<u32> {
    world
        .stage_area
        .or_else(|| world.get(super::controlled(world)).map(|c| c.area))
}

/// One row of the party picker's list (`PartyPickerEntry`, 0xE4 bytes): the creature (-1 for an empty seat), its tag,
/// its follower state (the hero's 7, an empty seat's 0).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickerEntry {
    pub creature: u32,
    pub tag: String,
    pub state: i32,
}

/// The party picker's list (`CCParty::BuildPartyPickerList` 0x00638580): the hero first (state 7, LOCKED_ACTIVE), then for
/// each tag the module's picker table names, in its order, the entry of every pool member whose tag it is with that
/// member's follower state, or, if no pool member has it, an empty seat (creature -1, state 0). The table's tags (the
/// module's `PartyPicker` table, column 2) are the caller's.
pub fn party_picker_entries(world: &World, tags: &[String]) -> Vec<PickerEntry> {
    let mut entries = Vec::new();
    let hero = world.hero();
    if let Some(h) = world.get(hero) {
        entries.push(PickerEntry {
            creature: hero,
            tag: h.tag.clone(),
            state: super::LOCKED_ACTIVE,
        });
    }
    let pool = super::pool(world);
    for tag in tags {
        let mut found = false;
        for &o in &pool {
            if let Some(c) = world.get(o).filter(|c| c.tag == *tag) {
                found = true;
                entries.push(PickerEntry {
                    creature: o,
                    tag: c.tag.clone(),
                    state: super::follower_state(world, o),
                });
            }
        }
        if !found {
            entries.push(PickerEntry {
                creature: OBJECT_INVALID,
                tag: tag.clone(),
                state: 0,
            });
        }
    }
    entries
}

/// The colour `PartyPickerEntry::RefreshTint` (0x00765830) and `GameModePartyPicker::RedrawMouseOverTint` (0x007658E0, for an
/// entry in state 3 or 5) tint an entry with: the three floats at 0x00C374B0, which nothing writes (black).
pub const PICKER_TINT_COLOUR: [f32; 3] = [0.0; 3];

/// `PartyPickerEntry::SetTint` (0x00765470): the entry's clone's model (its slot +0x60) is given the colour, unforced (slot
/// +0x24 with 0: `AnimBaseWield::SetTintColor` 0x00A67010 hands it to the two wielded models, then `AnimBase::SetTintColor`
/// 0x00A5D730 to the body), then the alpha `amount` (slot +0x28: `AnimBaseWield::SetColorAlpha` 0x00A67080 to the wielded
/// models, then `AnimBase::SetColorAlpha` 0x00A5D780 to the body). So every mesh node of the body and the weapons
/// (`ApplyTintColor` 0x005452C0) holds `rgb` and `amount`. `held` is a model's tint before; the four floats applied after are
/// returned.
pub fn set_tint(held: &mut crate::rendering::scene_object::ObjectTint, rgb: [f32; 3], amount: f32) -> [f32; 4] {
    held.anim_base_set_tint_color(rgb);
    held.set_tint_alpha(amount)
}

/// The tint amount an unavailable picker entry is given (the float 0.85 at 0x00C0D700).
pub const PICKER_UNAVAILABLE_TINT: f32 = 0.85;

/// `PartyPickerEntry::RefreshTint` (0x00765830): an entry in state 3 (UNAVAILABLE) is tinted [`PICKER_UNAVAILABLE_TINT`],
/// any other (state 1 by its own test, 0x00765839) 0, both with [`PICKER_TINT_COLOUR`], through [`set_tint`]
/// (`PartyPickerEntry::SetTint` 0x00765470). `held` is a model's tint before; the four floats applied after are returned.
pub fn refresh_tint(held: &mut crate::rendering::scene_object::ObjectTint, state: i32) -> [f32; 4] {
    let amount = if state == super::UNAVAILABLE {
        PICKER_UNAVAILABLE_TINT
    } else {
        0.0
    };
    set_tint(held, PICKER_TINT_COLOUR, amount)
}

/// The sort key of a stage entry whose creature has no row in the `partypicker` table (`GameModePartyPicker::BuildEntries`
/// 0x0076C170 starts the entry's key at 0x7FFFFFFF and the row's ID replaces it).
pub const STAGE_NO_ROW_KEY: i32 = 0x7FFF_FFFF;

/// The order the picker's stage places its figures in (`GameModePartyPicker::SortAndPlaceEntries` 0x0076AE90 sorts the entries
/// by key before it gives each its mark; `operator<(PartyPickerEntry, PartyPickerEntry)` 0x007657C0 is `a.key < b.key`, and the
/// sort 0x00769F60 is an insertion sort for the few entries a pool has, so entries of one key keep their order). Each entry is
/// (creature, key), the key its `partypicker` row's ID or [`STAGE_NO_ROW_KEY`].
pub fn order_stage_entries(entries: &mut [(u32, i32)]) {
    entries.sort_by_key(|e| e.1);
}

/// Where a stored item came from (`PartyStoredItem`; the save's PTIT: owner, slot, weapon set), to be put back there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StoredItem {
    pub owner: u32,
    pub slot: u32,
    pub weapon_set: u32,
}

/// An item forgotten by the party (`CCParty::ForgetStoredItem` 0x00636250): its entry in the stored-items map erased if
/// it has one.
pub fn forget_stored_item(world: &mut World, item: u32) {
    world.party_state.stored_items.remove(&item);
}

/// script.ldf's `EVENT_TYPE_ENTER` and `EVENT_TYPE_DEATH`.
const ENTER: i32 = 8;
const DEATH: i32 = 4;

/// `CCPlayer::RaiseEntryEvents` (0x0069DA70), for the hero as a game's load or a new game places it: ENTER (8) to the
/// module, from the creature, unless the module has the event disabled (`CCModule::IsEventEnabled`), and the engine's own
/// DEATH (4) to the controlled creature when the creature is already dead and has its DEATH enabled (DAOLib dev/COMBAT.md
/// :304). Both go through `AIMaster::AddEventDeltaTime(0, 0, ..)` (0x0069DB18, 0x0069DB92): due now, behind the events
/// due with them, and waiting while the world is held. The DEATH has no creator (the event's own -1, `CScriptEvent`
/// 0x0069BAC0). The area's ENTER is the area's (`CCArea::AddObject` 0x0068BF90), not this function's.
pub fn raise_entry_events(world: &mut World, creature: u32) {
    let module = world.module();
    // No module: the exe's JZ at 0x0069DAA7 leaves the function, the DEATH check (0x0069DB27) with it.
    let Some(module_object) = world.get(module) else {
        return;
    };
    if !module_object.disabled_events.contains(&ENTER) {
        let mut event = crate::scripting::events::EventData::new(ENTER);
        event.creator = creature;
        event.target = module;
        world.add_event_delta_time(module, 0, 0, event, None);
    }
    if world.creature_dead(creature) && world.get(creature).is_some_and(|c| !c.disabled_events.contains(&DEATH)) {
        let to = super::controlled(world);
        let mut event = crate::scripting::events::EventData::new(DEATH);
        event.target = to;
        world.add_event_delta_time(to, 0, 0, event, None);
    }
}

/// The template a hero is made from when it has no saved record: `CCPlayer::CreateHero`'s `L"default_player"` (the wide
/// string at 0x00B0F21C, pushed at 0x0069D953).
pub const DEFAULT_PLAYER: &str = "default_player";

/// The resref of the template `CCPlayer::CreateHero` (0x0069D910) makes the hero from. With no record it is
/// [`DEFAULT_PLAYER`] (0x0069D968 taken). With a record it is the record's string field 3, empty included, made a `CResRef`
/// and lowered (`GetStringById` at 0x0069D97C, `CResRef::FromWString` 0x00A2A2B0, `CopyLowered` 0x00A2A090): lower case, at
/// most 32 characters, as [`crate::world::pool::pool_key`] makes it.
pub fn hero_template(record_template: Option<&str>) -> String {
    match record_template {
        None => DEFAULT_PLAYER.to_owned(),
        Some(t) => crate::world::pool::pool_key(t),
    }
}

/// `CCPlayer::CreateHero` (0x0069D910): a new creature made the hero ([`World::create_hero`]: `CCCreature(id, 1, 1)`,
/// `SetIsPlayerCharacter(true)` at 0x0069DA05), then `load` lays its template, and the record where there is one, over it
/// (`LoadCreatureFromTemplate` 0x0069D790, called at 0x0069DA1E), answering whether that worked. That load answers 0 when
/// `CCCreature::Load` succeeds (0x0069D8DC) and 0xF917 when the template cannot be opened or loaded (0x0069D8E8). On a failure
/// the hero is deleted (its deleting destructor, slot 0, at 0x0069DA38) and none is answered (0x0069DA3A). The
/// `SetControlled(NULL)` before it (0x0069DA2B) does nothing: `SetControlled` returns at once for no creature (0x0069D554).
pub fn create_hero(world: &mut World, load: impl FnOnce(&mut World, u32) -> bool) -> Option<u32> {
    let hero = world.create_hero();
    if load(world, hero) {
        Some(hero)
    } else {
        world.destroy(hero);
        None
    }
}

/// `CCPlayer::LoadFromSavegame` (0x0069DBB0), the game load's step 0xB (`GameModeLoading::UpdateGameLoad` 0x006C76F0, the
/// call at 0x006C7F2B), after the module's load (`CCModule::Load` 0x00605430, step 8) and the new party (`CreateParty`
/// 0x0069D200, step 10), before any area is loaded; once a game load, not on an area's.
/// - A saved game's PlayerChar struct gives the hero's id (field 0x17, 0x0069DC3C), the map's zoom and legend (16295,
///   16296: `restore_map_settings` in the app's savegame.rs) and the time played (16298, 0 where unset, with the clock's
///   whole seconds as its sample: [`World::set_clocks`]); a new game's load reads none of them (0x0069DBD9).
/// - The hero is made (`CreateHero` 0x0069D910, the world's hero with its template and save laid over it). It must be
///   the party's hero (`CCParty::GetHero` 0x0062F390 as an object, 0x0069DD3D and 0x0069DD41), else the load fails
///   (false; `UpdateGameLoad`'s `FailLoad(0x23)`) with no event raised.
/// - The hero's name is made its own plain text (`LocString::GetText` then `SetText` 0x004D1BB0 at 0x0069DD61), and its
///   observers told (slot +0x24, 0x0069DD6D): the name's string is the host's, not done here.
/// - The hero's entry events are raised ([`raise_entry_events`], 0x0069DD72) and the load goes on (true).
pub fn load_from_savegame(world: &mut World) -> bool {
    let hero = world.hero();
    if world.get(hero).is_none() {
        return false;
    }
    raise_entry_events(world, hero);
    true
}

/// script.ldf's `EVENT_TYPE_PARTY_MONEY_CHANGED`: module_core.nss tracks the new money value (`STATS_HandleMaxMoney`,
/// `STATS_TrackMoneySpent`) from the event's integer 0.
pub const PARTY_MONEY_CHANGED: i32 = 99;

/// Takes the change byte of a member's purse (`CCParty::UpdateMemberGuiStats` 0x0062FD60 at 0x0062FE98: the Money
/// attribute's +0x5C, tested and cleared): whether it was written since the pass last looked.
pub fn take_money_changed(world: &mut World, member: u32) -> bool {
    let purse = world.pack_of(member);
    world.party_state.money_changed.remove(&purse)
}

/// The money event of `CCParty::UpdateMemberGuiStats` (0x0062FD60, 0x0062FEEC onward): `EVENT_TYPE_PARTY_MONEY_CHANGED` (99)
/// queued to the module, created by it, with the member's purse as its integer 0 (the Money record's +0x90), as
/// `AddEventDeltaTime(0, 0, module, module, 10, event)` (the call at 0x0062FF57): a queued event, which waits for
/// `AIMaster::Update` (0x0064AF00), so money changed in a screen that pauses the game is told to the module's script once
/// the game runs again. The pass makes it once however many members have a change byte set (the once flag at 0x0062FEBB);
/// the caller keeps that flag.
pub fn announce_money(world: &mut World, member: u32) {
    let module = world.module();
    let mut event = crate::scripting::events::EventData::new(PARTY_MONEY_CHANGED);
    event.creator = module;
    event.target = module;
    event.ints = vec![world.money(member)];
    let at = world.now;
    world.queue_delayed(crate::scripting::events::Queued {
        at,
        event,
        script: None,
    });
}

/// The follower state that lets the walk stop on an entry of -1 (`GetFollowerState` at 0x0060EFE4, `CMP EAX, 0x3` at
/// 0x0060EFE9): script.ldf's `FOLLOWER_STATE_UNAVAILABLE`.
pub const WALK_STOPS_ON_FOLLOWER_STATE: i32 = 3;

/// The next or previous of the list from the one given, wrapping; nothing where it is not in the list (`SelectAdjacentCharacter`
/// 0x0060EE60). A step lands again on the next when the entry is one of the party's summons (`VectorContains` of `summons`, the
/// party's +0x100, 0x0060EF64); an entry of -1 is taken only when it is the selected creature (0x0060EFBB) or its follower
/// state is [`WALK_STOPS_ON_FOLLOWER_STATE`] (0x0060EFE9), any other entry at once (0x0060EF8A). The exe loops until one is
/// taken (back to 0x0060EF34), for ever where none is; the walk here goes round the list once and gives none.
pub fn adjacent_member(
    members: &[u32],
    from: u32,
    next: bool,
    summons: &[u32],
    follower_state: impl Fn(u32) -> i32,
) -> Option<u32> {
    let mut at = members.iter().position(|&m| m == from)?;
    let step = if next { 1 } else { members.len() - 1 };
    for _ in 0..members.len() {
        at = (at + step) % members.len();
        let candidate = members[at];
        if summons.contains(&candidate) {
            continue;
        }
        if candidate != u32::MAX || candidate == from || follower_state(candidate) == WALK_STOPS_ON_FOLLOWER_STATE {
            return Some(candidate);
        }
    }
    None
}

/// script.ldf's `EVENT_TYPE_CHAR_RECORD_OPENED`: the event `SelectAdjacentCharacter` sends with the record up
/// (`MOV dword ptr [EBX + 0x20], 0x5f` at 0x0060F07D) and the record's `OnShow` sends as it shows
/// (`MOV dword ptr [EDI + 0x20], 0x5f` at 0x0073C2AD).
pub const CHAR_RECORD_OPENED: i32 = 0x5F;

/// `GUI::DragonAgeGUISystem::SelectAdjacentCharacter` (0x0060EE60): the creature the screens' arrows select from `from`, the
/// one selected (+0x15C). In camp (`IsInCamp` 0x0062F250) the walk is the party's pool (+0x244), else the active party in
/// its order (+0x234); the summons it steps over are the bar's four slots (+0x100, [`super::PartyBar::summon_slots`]).
/// The rule of the walk is [`adjacent_member`].
pub fn select_adjacent_character(world: &World, in_camp: bool, from: u32, next: bool) -> Option<u32> {
    let members = if in_camp {
        super::pool(world)
    } else {
        members_in_order(world)
    };
    let summons = super::party_bar(world).summon_slots();
    adjacent_member(&members, from, next, &summons, |c| super::follower_state(world, c))
}

/// The module's event after `SelectAdjacentCharacter`'s `SetSelectedChar` (0x0060F01C-0x0060F0AD): with the character
/// record's scene (scene 0) shown, [`CHAR_RECORD_OPENED`] delivered at once to the module, created by it, object 0 the
/// creature selected; with the record not shown, none.
pub fn char_record_opened(
    world: &World,
    record_up: bool,
    selected: u32,
) -> Option<crate::scripting::events::EventData> {
    record_up.then(|| gui_character_record_on_show(world, Some(selected)))
}

/// `GUI::GUICharacterRecord::OnShow` (0x0073C1D0): the module's event as the record shows. The creature is the GUI
/// system's selected one (+0x15C, read at 0x0073C204): `selected_char`, the screens' creature where one was picked apart
/// from the controlled one, else the controlled creature. [`CHAR_RECORD_OPENED`] (0x0073C2AD) goes to the module at once,
/// created by it, object 0 that creature (`SetObject(0, …)` 0x0073C2B7, `DeliverNow` 0x0073C2D1): the same event the
/// arrows send with the record up ([`char_record_opened`]). The rest of the show (the paperdoll made anew, refreshed with
/// the creature, bound to the movie, mode 0) is the app's paperdoll (ui/paperdoll.rs, ui/stage.rs).
pub fn gui_character_record_on_show(world: &World, selected_char: Option<u32>) -> crate::scripting::events::EventData {
    let selected = selected_char.unwrap_or_else(|| super::controlled(world));
    let module = world.module();
    let mut event = crate::scripting::events::EventData::new(CHAR_RECORD_OPENED);
    event.creator = module;
    event.target = module;
    event.objects = vec![selected];
    event
}

/// The party picker's stage (the app's ui/picker_stage.rs): whether an event at `at` seconds was passed as a clip's time went from `before` to `after` (a looping clip's wrapping past its
/// end passes the events on both sides of it; one at the very start fires with the first step).
pub fn event_passed(before: f32, after: f32, len: f32, repeat: bool, at: f32) -> bool {
    if after > before {
        (before < at && at <= after) || (before == 0.0 && at == 0.0)
    } else {
        repeat && after < before && (at > before || at <= after) && at <= len
    }
}

/// What the entry's effect asks this frame.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct CrustStep {
    /// `PlaceEffect` (0x00765F90): make the entry's effect on the clone, held unstarted, if it has none.
    pub place: bool,
    /// `EndEffect` (0x00765400) of a picked or locked entry: `StartHeldEffect` (0x0079D810), starting it at its first phase.
    pub start: bool,
    /// `EndEffect` of any other state: the effect removed.
    pub remove: bool,
}

/// The effect's rules for one frame. `opening`: the clone's first frame (`SetOpeningPoses`, 0x00766AB0: a picked or locked entry
/// places its effect and ends it at once, `EndEffect(immediate)`). Else a pick places it (`SelectEntry`, 0x007660FD; a let-go
/// does nothing to it), and `flag` (+0xCF4, set by the pose's event 8) has the update call `EndEffect`, which starts it for a
/// picked entry and removes it for any other.
pub fn crust_step(
    has_row: bool,
    opening: bool,
    picked: bool,
    was_picked: bool,
    has_effect: bool,
    flag: bool,
) -> CrustStep {
    let mut step = CrustStep::default();
    if !has_row {
        return step;
    }
    if opening && picked {
        step.place = !has_effect;
        step.start = true;
    } else if picked && !was_picked {
        step.place = !has_effect;
    }
    if flag && (has_effect || step.place) {
        if picked {
            step.start = true;
        } else {
            step.remove = true;
        }
    }
    step
}

/// `GameModePartyPicker::SetOpeningPoses` (0x00766AB0), for one entry: the anim_base row its clone opens in. A chosen (1) or
/// locked (7) entry rests in the `TransitionTo` of its row's AddAnimation (+0x14, 0x00766B72), any other in that of its
/// RemoveAnimation (+0x18, 0x00766B4B), each read once (`GdaTables::GetAnimTransitionTo` 0x005CA6B0,
/// [`crate::game::performing::row_transition`]); a row with no `TransitionTo` (0) opens in the pause (0x00766BCC). The clone plays
/// the row at once (slot 0xB0 at 0x00766BF5: speed 1.0, blend -1.0 from 0x00AE2E00), which is the caller's. The tint
/// (`RefreshTint`, [`refresh_tint`]) and a chosen or locked entry's effect, placed and ended at once ([`crust_step`]'s
/// `opening`), are its other work.
///
/// Left: the move of the row's root tree to the front of the clone's tree list (`AnimBase::MoveTreeToPosition`, 0x00766BC7),
/// with the AddAnimation 100 that names the tree by itself rather than by its TransitionTo (0x00766B8B): a picker clone
/// here has no tree list, its rows 673 to 676 are read from the picker row's own blend tree and the pause from the
/// creature's clips, so which tree answers a row is fixed. The `ECDynArray` default entry (0x00766B32) is behind the bounds
/// test the loop has already passed (0x00766AF7).
pub fn set_opening_poses(data: &dyn Data, state: i32, add_animation: i32, remove_animation: i32) -> i32 {
    let from = if matches!(state, super::ACTIVE | super::LOCKED_ACTIVE) {
        add_animation
    } else {
        remove_animation
    };
    match crate::game::performing::row_transition(data, from) {
        0 => crate::game::performing::PAUSE_ROW,
        row => row,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::world::ObjectType;

    use crate::rendering::scene_object::ObjectTint;

    /// `PartyPickerEntry::SetTint` (0x00765470): the model's colour (slot +0x24, 0x00765493) and then its alpha (slot +0x28,
    /// 0x007654A4): the body's meshes hold (r, g, b, amount).
    #[test]
    fn set_tint_0x00765470_gives_the_body_the_colour_and_the_amount() {
        let mut body = ObjectTint {
            rgb: [0.5, 0.5, 0.5],
            alpha: 0.25,
        };
        assert_eq!(set_tint(&mut body, [0.1, 0.2, 0.3], 0.85), [0.1, 0.2, 0.3, 0.85]);
        assert_eq!(
            body,
            ObjectTint {
                rgb: [0.1, 0.2, 0.3],
                alpha: 0.85
            }
        );
    }

    /// 0x00765495 `FLD [ESP+0x14]`: the alpha is the fourth argument, `amount`, not `g` (as the decompile reads it).
    #[test]
    fn set_tint_0x00765470_the_alpha_is_the_amount_not_g() {
        let mut body = ObjectTint {
            rgb: [0.0; 3],
            alpha: 0.0,
        };
        let applied = set_tint(&mut body, [0.1, 0.2, 0.3], 0.85);
        assert_eq!(applied[3], 0.85);
        assert_ne!(applied[3], 0.2);
    }

    /// `AnimBaseWield::SetTintColor` (0x00A67010) and `SetColorAlpha` (0x00A67080) hand the colour and the amount to both
    /// wielded models (+0x230) before the body: each weapon, whatever it held, ends as the body does.
    #[test]
    fn set_tint_0x00765470_reaches_both_wielded_weapons() {
        let mut body = ObjectTint {
            rgb: [0.5; 3],
            alpha: 1.0,
        };
        let mut weapons = [
            ObjectTint {
                rgb: [0.9, 0.1, 0.1],
                alpha: 0.5,
            },
            ObjectTint {
                rgb: [0.0; 3],
                alpha: 0.0,
            },
        ];
        let body_applied = set_tint(&mut body, PICKER_TINT_COLOUR, 0.85);
        for weapon in &mut weapons {
            assert_eq!(set_tint(weapon, PICKER_TINT_COLOUR, 0.85), body_applied);
        }
        assert!(weapons.iter().all(|w| *w == body));
    }

    /// The colour is given unforced (0 pushed at 0x0076548A): a colour held already is not handed on (0x00A5D74E), but the
    /// alpha is set all the same, so a second call changing only the amount changes only the alpha.
    #[test]
    fn set_tint_0x00765470_a_held_colour_still_takes_the_new_amount() {
        let mut body = ObjectTint {
            rgb: PICKER_TINT_COLOUR,
            alpha: 0.85,
        };
        assert_eq!(set_tint(&mut body, PICKER_TINT_COLOUR, 0.0), [0.0, 0.0, 0.0, 0.0]);
        assert_eq!(body.rgb, PICKER_TINT_COLOUR);
        assert_eq!(body.alpha, 0.0);
    }

    /// `Object::SetTintColor` (0x00546920) keeps the alpha and `SetTintAlpha` (0x00546970) the colour: a call leaves nothing
    /// but the four floats given, and calling again with the same values changes nothing.
    #[test]
    fn set_tint_0x00765470_each_half_keeps_the_other() {
        let mut body = ObjectTint {
            rgb: [0.4, 0.4, 0.4],
            alpha: 0.6,
        };
        set_tint(&mut body, [0.4, 0.4, 0.4], 0.1);
        assert_eq!(
            body,
            ObjectTint {
                rgb: [0.4, 0.4, 0.4],
                alpha: 0.1
            }
        );
        set_tint(&mut body, [0.7, 0.8, 0.9], 0.1);
        assert_eq!(
            body,
            ObjectTint {
                rgb: [0.7, 0.8, 0.9],
                alpha: 0.1
            }
        );
        let again = body;
        set_tint(&mut body, [0.7, 0.8, 0.9], 0.1);
        assert_eq!(body, again);
    }

    fn untinted() -> ObjectTint {
        ObjectTint {
            rgb: [0.5, 0.6, 0.7],
            alpha: 0.25,
        }
    }

    /// `PartyPickerEntry::RefreshTint` (0x00765830): an entry in state 3 (UNAVAILABLE) takes the amount at 0x00C0D700
    /// (0x00765842).
    #[test]
    fn refresh_tint_0x00765830_an_unavailable_entry_takes_the_unavailable_amount() {
        let mut body = untinted();
        let applied = refresh_tint(&mut body, crate::game::party::UNAVAILABLE);
        assert_eq!(applied[3], PICKER_UNAVAILABLE_TINT);
        assert_eq!(body.alpha, PICKER_UNAVAILABLE_TINT);
    }

    /// 0x00765839: state 1 (ACTIVE, chosen) jumps straight to the FLDZ at 0x0076584C: amount 0.
    #[test]
    fn refresh_tint_0x00765830_a_chosen_entry_takes_no_amount() {
        let mut body = untinted();
        assert_eq!(refresh_tint(&mut body, crate::game::party::ACTIVE)[3], 0.0);
        assert_eq!(body.alpha, 0.0);
    }

    /// 0x0076583B-0x00765840: any state but 3 (available, suspended, locked, an empty seat's 0) falls to the FLDZ: amount 0.
    #[test]
    fn refresh_tint_0x00765830_every_other_state_takes_no_amount() {
        for state in [
            0,
            crate::game::party::AVAILABLE,
            crate::game::party::SUSPENDED,
            crate::game::party::LOCKED_ACTIVE,
        ] {
            let mut body = untinted();
            assert_eq!(refresh_tint(&mut body, state)[3], 0.0, "state {state}");
            assert_eq!(body.alpha, 0.0, "state {state}");
        }
    }

    /// 0x00765852-0x0076586C: whatever the state, the colour handed to `SetTint` (0x00765470) is the three floats at
    /// 0x00C374B0, and the model ends holding that colour and the amount, the four floats returned.
    #[test]
    fn refresh_tint_0x00765830_always_gives_the_picker_colour_through_set_tint() {
        for state in [
            0,
            crate::game::party::ACTIVE,
            crate::game::party::AVAILABLE,
            crate::game::party::UNAVAILABLE,
            crate::game::party::SUSPENDED,
            crate::game::party::LOCKED_ACTIVE,
        ] {
            let mut body = untinted();
            let applied = refresh_tint(&mut body, state);
            let amount = if state == crate::game::party::UNAVAILABLE {
                PICKER_UNAVAILABLE_TINT
            } else {
                0.0
            };
            let mut expected = untinted();
            assert_eq!(
                applied,
                set_tint(&mut expected, PICKER_TINT_COLOUR, amount),
                "state {state}"
            );
            assert_eq!(body, expected, "state {state}");
            assert_eq!(body.rgb, PICKER_TINT_COLOUR, "state {state}");
            assert_eq!(&applied[..3], &PICKER_TINT_COLOUR[..], "state {state}");
        }
    }

    /// The callers (`SelectEntry` 0x00766040, `DeselectEntry` 0x007661B0) refresh after the state changes: an entry tinted
    /// while unavailable that is refreshed in another state loses the amount, and its weapons with it.
    #[test]
    fn refresh_tint_0x00765830_a_later_refresh_clears_the_unavailable_amount() {
        let mut body = untinted();
        let mut weapon = untinted();
        refresh_tint(&mut body, crate::game::party::UNAVAILABLE);
        refresh_tint(&mut weapon, crate::game::party::UNAVAILABLE);
        assert_eq!(body.alpha, PICKER_UNAVAILABLE_TINT);
        assert_eq!(
            refresh_tint(&mut body, crate::game::party::AVAILABLE),
            [0.0, 0.0, 0.0, 0.0]
        );
        refresh_tint(&mut weapon, crate::game::party::AVAILABLE);
        assert_eq!(body.alpha, 0.0);
        assert_eq!(weapon, body);
    }

    fn party_of_three() -> (World, u32, u32, u32) {
        let mut w = World::default();
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let a = w.add(ObjectType::Creature, "a", "", here, Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", here, Vec3::ZERO);
        super::super::set_follower_state(&mut w, a, super::super::ACTIVE);
        super::super::set_follower_state(&mut w, b, super::super::ACTIVE);
        (w, hero, a, b)
    }

    /// A party of three with the hero and `a` selected, and two foes `x` and `y` in their area: (world, hero, a, b, x, y).
    fn marker_party() -> (World, u32, u32, u32, u32, u32) {
        let (mut w, hero, a, b) = party_of_three();
        let here = w.get(hero).unwrap().area;
        let x = w.add(ObjectType::Creature, "x", "", here, Vec3::ZERO);
        let y = w.add(ObjectType::Creature, "y", "", here, Vec3::ZERO);
        assert!(set_selection_list(&mut w, &[hero, a], true));
        (w, hero, a, b, x, y)
    }

    fn attack(w: &mut World, member: u32, target: u32) {
        w.get_mut(member).unwrap().creature.attack_target = Some(target);
    }

    fn marked(w: &World, c: u32) -> bool {
        w.get(c).unwrap().creature.cursor_targeted
    }

    /// 0x007127FE, 0x00712810: every selected member attacking one creature sets its +0xA10 and keeps it as the marked id.
    #[test]
    fn update_selected_target_marker_0x00712700_marks_the_common_target() {
        let (mut w, hero, a, _, x, y) = marker_party();
        attack(&mut w, hero, x);
        attack(&mut w, a, x);
        update_selected_target_marker(&mut w, None);
        assert!(marked(&w, x));
        assert!(!marked(&w, y));
        assert_eq!(w.interface.marked_target, Some(x));
    }

    /// 0x007127FE then 0x0071280B: a new common target is marked and the old one cleared.
    #[test]
    fn update_selected_target_marker_0x00712700_moves_the_mark_to_a_new_target() {
        let (mut w, hero, a, _, x, y) = marker_party();
        attack(&mut w, hero, x);
        attack(&mut w, a, x);
        update_selected_target_marker(&mut w, None);
        attack(&mut w, hero, y);
        attack(&mut w, a, y);
        update_selected_target_marker(&mut w, None);
        assert!(marked(&w, y));
        assert!(!marked(&w, x));
        assert_eq!(w.interface.marked_target, Some(y));
    }

    /// 0x007127BA (the targets differ): the common target is -1, the old mark is cleared and none is set.
    #[test]
    fn update_selected_target_marker_0x00712700_differing_targets_clear_the_mark() {
        let (mut w, hero, a, _, x, y) = marker_party();
        attack(&mut w, hero, x);
        attack(&mut w, a, x);
        update_selected_target_marker(&mut w, None);
        attack(&mut w, a, y);
        update_selected_target_marker(&mut w, None);
        assert!(!marked(&w, x) && !marked(&w, y), "they differ");
        assert_eq!(w.interface.marked_target, None);
    }

    /// 0x00712775 (no one selected): the common target is -1, the old mark is cleared and none is set.
    #[test]
    fn update_selected_target_marker_0x00712700_no_selection_clears_the_mark() {
        let (mut w, hero, a, _, x, _) = marker_party();
        attack(&mut w, hero, x);
        attack(&mut w, a, x);
        update_selected_target_marker(&mut w, None);
        assert!(marked(&w, x), "fixture: marked");
        w.party_state.selection.clear();
        update_selected_target_marker(&mut w, None);
        assert!(!marked(&w, x), "no one selected");
        assert_eq!(w.interface.marked_target, None);
    }

    /// `AttackTarget` (0x0070B980): a dead member's target is -1, which breaks the agreement.
    #[test]
    fn update_selected_target_marker_0x00712700_a_dead_members_target_is_none() {
        let (mut w, hero, a, _, x, _) = marker_party();
        attack(&mut w, hero, x);
        attack(&mut w, a, x);
        crate::test_support::set_health(&mut w, a, 0.0);
        update_selected_target_marker(&mut w, None);
        assert!(!marked(&w, x));
        assert_eq!(w.interface.marked_target, None);
    }

    /// `GetSelectionFiltered(MARKER_FILTER)` (0x00712750): a member whose effects carry the flag is left out, so the rest's
    /// target is marked though it attacks another.
    #[test]
    fn update_selected_target_marker_0x00712700_a_filtered_member_is_left_out() {
        let (mut w, hero, a, _, x, y) = marker_party();
        attack(&mut w, hero, x);
        attack(&mut w, a, y);
        update_selected_target_marker(&mut w, None);
        assert!(!marked(&w, x), "fixture: they differ");
        w.get_mut(a).unwrap().effects.push(crate::game::effects::EffectData {
            flags: MARKER_FILTER,
            ..crate::game::effects::EffectData::default()
        });
        update_selected_target_marker(&mut w, None);
        assert!(marked(&w, x));
        assert!(!marked(&w, y));
    }

    /// 0x007127DA: the target already marked writes nothing, so a byte cleared elsewhere stays clear.
    #[test]
    fn update_selected_target_marker_0x00712700_the_same_target_writes_nothing() {
        let (mut w, hero, a, _, x, _) = marker_party();
        attack(&mut w, hero, x);
        attack(&mut w, a, x);
        update_selected_target_marker(&mut w, None);
        w.get_mut(x).unwrap().creature.cursor_targeted = false;
        update_selected_target_marker(&mut w, None);
        assert!(!marked(&w, x));
        assert_eq!(w.interface.marked_target, Some(x));
    }

    /// 0x007127F8 (`GetCreatureById` null): a placeable target sets no byte but is kept as the marked id, the creature
    /// before cleared; back to that creature, it is marked again.
    #[test]
    fn update_selected_target_marker_0x00712700_a_placeable_target_is_kept_but_not_marked() {
        let (mut w, hero, a, _, x, _) = marker_party();
        let here = w.get(hero).unwrap().area;
        let chest = w.add(ObjectType::Placeable, "chest", "", here, Vec3::ZERO);
        attack(&mut w, hero, x);
        attack(&mut w, a, x);
        update_selected_target_marker(&mut w, None);
        attack(&mut w, hero, chest);
        attack(&mut w, a, chest);
        update_selected_target_marker(&mut w, None);
        assert!(!marked(&w, x));
        assert!(!marked(&w, chest));
        assert_eq!(w.interface.marked_target, Some(chest));
        attack(&mut w, hero, x);
        attack(&mut w, a, x);
        update_selected_target_marker(&mut w, None);
        assert!(marked(&w, x));
    }

    /// The byte is written only by the update (0x007127FE, 0x0071280B): between updates it holds, though the targets change.
    #[test]
    fn update_selected_target_marker_0x00712700_the_mark_holds_between_updates() {
        let (mut w, hero, a, _, x, y) = marker_party();
        attack(&mut w, hero, x);
        attack(&mut w, a, x);
        update_selected_target_marker(&mut w, None);
        attack(&mut w, hero, y);
        attack(&mut w, a, y);
        assert!(marked(&w, x));
        assert!(!marked(&w, y));
    }

    /// A box select replaces the whole selection in the order given, and a list naming something that is no creature
    /// changes nothing (0x00635630 checks every id before it touches the lists).
    #[test]
    fn a_box_select_replaces_the_selection_whole_or_not_at_all() {
        let (mut w, hero, a, b) = party_of_three();
        assert!(set_selection_list(&mut w, &[b, a, b], true));
        assert_eq!(super::super::selection(&w), [b, a]);
        assert_eq!(super::super::controlled(&w), b);
        assert!(!set_selection_list(&mut w, &[hero, 0x7fff_0000], true));
        assert!(!set_selection_list(&mut w, &[], true));
        assert_eq!(super::super::selection(&w), [b, a]);
    }

    /// 0x0063563C-0x00635657: an empty list answers false and touches neither list nor control, even with clearFirst.
    #[test]
    fn set_selection_0x00635630_an_empty_list_changes_nothing() {
        let (mut w, _, a, b) = party_of_three();
        assert!(set_selection_list(&mut w, &[b, a], true));
        w.party_state.selection_changed = false;
        assert!(!set_selection_list(&mut w, &[], true));
        assert!(!set_selection_list(&mut w, &[], false));
        assert_eq!(super::super::selection(&w), [b, a]);
        assert_eq!(super::super::controlled(&w), b);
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
        assert_eq!(super::super::selection(&w), [a]);
        assert_eq!(super::super::controlled(&w), a);
        assert!(!w.party_state.selection_changed);
    }

    /// 0x006356A7-0x006356CA then 0x0063572B: with clearFirst the old selection goes and each id is appended once, in the
    /// list's order (a repeat found by `VectorIndexOf` is skipped).
    #[test]
    fn set_selection_0x00635630_clear_first_replaces_with_each_id_once_in_order() {
        let (mut w, hero, a, b) = party_of_three();
        assert!(set_selection_list(&mut w, &[hero, a], true));
        assert!(set_selection_list(&mut w, &[b, a, b, a], true));
        assert_eq!(super::super::selection(&w), [b, a]);
    }

    /// 0x006356AC (clearFirst 0 skips the clear): the old selection stays in front and only the ids not already selected
    /// are appended, in the list's order.
    #[test]
    fn set_selection_0x00635630_without_clear_first_appends_the_new_ids_after_the_old() {
        let (mut w, hero, a, b) = party_of_three();
        assert!(set_selection_list(&mut w, &[a], true));
        assert!(set_selection_list(&mut w, &[b, a, hero], false));
        assert_eq!(super::super::selection(&w), [a, b, hero]);
        assert_eq!(super::super::controlled(&w), a);
    }

    /// 0x00635849 (slot +0x24 of +0x194, `OnSelectionChanged` 0x00637220 -> `CCPlayer::SetControlled` 0x0069D540): control
    /// passes to the new first and both creatures' AI levels are chosen again (0x0069D5C2, 0x0069D5CE).
    #[test]
    fn set_selection_0x00635630_control_passes_to_the_first_with_the_ai_levels() {
        let (mut w, hero, a, _) = party_of_three();
        w.set_dead_for_test(a, false);
        super::super::update_all_ai_levels(&mut w);
        assert_eq!(super::super::ai_level(&w, hero), super::super::AI_CONTROLLED);
        assert_eq!(super::super::ai_level(&w, a), super::super::AI_MEMBER);
        assert!(set_selection_list(&mut w, &[a, hero], true));
        assert_eq!(super::super::controlled(&w), a);
        assert_eq!(super::super::ai_level(&w, a), super::super::AI_CONTROLLED);
        assert_eq!(super::super::ai_level(&w, hero), super::super::AI_MEMBER);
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
        assert_eq!(super::super::controlled(&w), b);
        assert_eq!(super::super::ai_level(&w, p), 1);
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
        assert_eq!(super::super::selection(&w), [hero, a]);
        assert_eq!(super::super::controlled(&w), hero);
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
        assert_eq!(super::super::selection(&w), [b, hero, a]);
    }

    /// An id whose creature is gone is left out, and the ids after it still come through (0x00635AF5 skips the push).
    #[test]
    fn rebuild_selected_creatures_0x00635b40_skips_an_id_with_no_creature() {
        let (mut w, hero, a, b) = party_of_three();
        assert!(set_selection_list(&mut w, &[a, b, hero], true));
        w.destroy(b);
        assert_eq!(super::super::selection(&w), [a, hero]);
    }

    /// The list is rebuilt whole, not added to: a creature no longer selected is not in it (the Clear at 0x00635AA5).
    #[test]
    fn rebuild_selected_creatures_0x00635b40_replaces_the_old_list() {
        let (mut w, hero, a, b) = party_of_three();
        assert!(set_selection_list(&mut w, &[a, b], true));
        assert!(set_selection_list(&mut w, &[hero], true));
        assert_eq!(super::super::selection(&w), [hero]);
    }

    /// With no ids selected the creatures are none (the size test at 0x00635AB9 after the Clear).
    #[test]
    fn rebuild_selected_creatures_0x00635b40_of_no_ids_is_empty() {
        let (mut w, _, _, _) = party_of_three();
        w.party_state.selection.clear();
        assert!(super::super::selection(&w).is_empty());
    }

    /// 0x00712589: the box begins once twice the horizontal distance exceeds 7, 4 pixels either way across.
    #[test]
    fn begin_drag_select_0x0070bdb0_begins_four_pixels_across() {
        assert_eq!(DRAG_SELECT_BEGIN, 7);
        assert!(begin_drag_select([100, 50], [104, 50]));
        assert!(begin_drag_select([100, 50], [96, 50]));
        assert!(begin_drag_select([100, 50], [140, 90]));
    }

    /// 0x0071258C: three pixels across (twice is 6) is no drag, and the vertical distance is never read (0x0071257A).
    #[test]
    fn begin_drag_select_0x0070bdb0_not_under_four_pixels_nor_up_or_down() {
        assert!(!begin_drag_select([100, 50], [100, 50]));
        assert!(!begin_drag_select([100, 50], [103, 50]));
        assert!(!begin_drag_select([100, 50], [97, 50]));
        assert!(!begin_drag_select([100, 50], [100, 500]));
        assert!(!begin_drag_select([100, 50], [103, -400]));
    }

    /// The box begun is given its corners the same frame (0x007126F2): the least and greatest of the start and the cursor,
    /// whichever way the drag goes, not the zero-size box at the start BeginDragSelect sets (0x0070BDE3).
    #[test]
    fn begin_drag_select_0x0070bdb0_box_spans_the_start_and_cursor_the_same_frame() {
        let (start, cursor) = ([100, 50], [104, 20]);
        assert!(begin_drag_select(start, cursor));
        assert_eq!(drag_select_corners(start, cursor), ([100, 20], [104, 50]));
        assert_eq!(drag_select_corners([10, 90], [60, 30]), ([10, 30], [60, 90]));
        assert_eq!(drag_select_corners([60, 30], [10, 90]), ([10, 30], [60, 90]));
        // Through the caller: the frame that begins shows the box between the two points, and rebuilds no list
        // (0x00712599 jumps past 0x007125B7), a member inside it or not.
        let (mut w, hero, ..) = party_of_three();
        let points = [(hero, [102, 30])];
        let mut d = DragSelect::default();
        assert_eq!(d.update_drag_select(&mut w, true, start, false, seen_at(&points)), None);
        assert_eq!(
            d.update_drag_select(&mut w, true, cursor, false, seen_at(&points)),
            Some(([100, 20], [104, 50]))
        );
        assert!(d.dragging());
        assert!(d.inside().is_empty());
    }

    /// The dragging flag set (0x0070BDB5) holds while the hold lasts, the cursor back at the start or not: only the
    /// release clears it (0x00712613).
    #[test]
    fn begin_drag_select_0x0070bdb0_drag_holds_until_the_release() {
        let (mut w, ..) = party_of_three();
        let mut d = DragSelect::default();
        d.update_drag_select(&mut w, true, [100, 50], false, |_| None);
        assert!(!d.dragging());
        d.update_drag_select(&mut w, true, [104, 50], false, |_| None);
        assert!(d.dragging());
        assert!(!begin_drag_select([100, 50], [100, 50]));
        assert_eq!(
            d.update_drag_select(&mut w, true, [100, 50], false, |_| None),
            Some(([100, 50], [100, 50]))
        );
        assert!(d.dragging());
        assert_eq!(d.update_drag_select(&mut w, false, [100, 50], false, |_| None), None);
        assert!(!d.dragging());
    }

    /// The box the drag begins holds what `RebuildDragSelection` (0x007121E0) takes between the same two points.
    #[test]
    fn begin_drag_select_0x0070bdb0_box_is_the_one_the_list_is_built_from() {
        let (w, hero, a, b) = party_of_three();
        let (start, cursor) = ([90, 120], [10, 20]);
        assert!(begin_drag_select(start, cursor));
        let (low, high) = drag_select_corners(start, cursor);
        let points = [(hero, low), (a, [high[0] - 1, high[1] - 1]), (b, high)];
        assert_eq!(
            rebuild_drag_selection(&w, start, cursor, seen_at(&points), false),
            [hero, a]
        );
    }

    /// One frame of the box select, the inclusive input up.
    fn drag_frame(
        d: &mut DragSelect,
        w: &mut World,
        held: bool,
        cursor: [i32; 2],
        points: &[(u32, [i32; 2])],
    ) -> Option<([i32; 2], [i32; 2])> {
        d.update_drag_select(w, held, cursor, false, seen_at(points))
    }

    /// 0x0071254C: the first held frame with no start takes the cursor; the box stays hidden and, the start being that same
    /// cursor, no drag begins.
    #[test]
    fn update_drag_select_0x00712450_first_hold_takes_the_start() {
        let (mut w, ..) = party_of_three();
        let mut d = DragSelect::default();
        assert!(!d.has_start());
        assert_eq!(drag_frame(&mut d, &mut w, true, [100, 50], &[]), None);
        assert!(d.has_start() && !d.dragging());
        // The start is the first frame's cursor: 3 across from it is no drag, 4 is.
        assert_eq!(drag_frame(&mut d, &mut w, true, [103, 50], &[]), None);
        assert!(!d.dragging());
        assert_eq!(
            drag_frame(&mut d, &mut w, true, [104, 70], &[]),
            Some(([100, 50], [104, 70]))
        );
    }

    /// 0x00712589: once twice the horizontal distance exceeds 7 the drag begins, and the box is shown that frame between
    /// the start and the cursor (0x007126F2); under it, hidden with the start kept, x alone compared (0x0071257A).
    #[test]
    fn update_drag_select_0x00712450_begins_and_shows_the_box_four_pixels_across() {
        let (mut w, ..) = party_of_three();
        let mut d = DragSelect::default();
        drag_frame(&mut d, &mut w, true, [100, 50], &[]);
        assert_eq!(drag_frame(&mut d, &mut w, true, [101, 400], &[]), None);
        assert_eq!(drag_frame(&mut d, &mut w, true, [97, 0], &[]), None);
        assert!(!d.dragging());
        assert_eq!(
            drag_frame(&mut d, &mut w, true, [96, 10], &[]),
            Some(([96, 10], [100, 50]))
        );
        assert!(d.dragging());
        // The drag holds as the pointer comes back within the 4 pixels.
        assert_eq!(
            drag_frame(&mut d, &mut w, true, [100, 60], &[]),
            Some(([100, 50], [100, 60]))
        );
        assert!(d.dragging());
    }

    /// The begin frame takes the start-less branch (0x00712507 not taken): no rebuild, nothing marked; the next held frame
    /// rebuilds (0x007125B7) and marks (0x007125C5).
    #[test]
    fn update_drag_select_0x00712450_begin_frame_marks_nothing() {
        let (mut w, hero, a, _) = party_of_three();
        let points = [(hero, [10, 10]), (a, [20, 20])];
        let mut d = DragSelect::default();
        drag_frame(&mut d, &mut w, true, [0, 0], &points);
        assert!(drag_frame(&mut d, &mut w, true, [50, 50], &points).is_some());
        assert!(d.dragging());
        assert!(d.inside().is_empty());
        drag_frame(&mut d, &mut w, true, [50, 50], &points);
        assert_eq!(d.inside(), [hero, a]);
    }

    /// While held the list is rebuilt each frame from the start and the cursor, the old marks replaced (0x007125AB-0x007125C5).
    #[test]
    fn update_drag_select_0x00712450_rebuilds_and_marks_while_held() {
        let (mut w, hero, a, b) = party_of_three();
        let points = [(hero, [10, 10]), (a, [30, 30]), (b, [200, 200])];
        let mut d = DragSelect::default();
        drag_frame(&mut d, &mut w, true, [0, 0], &points);
        drag_frame(&mut d, &mut w, true, [20, 20], &points);
        drag_frame(&mut d, &mut w, true, [20, 20], &points);
        assert_eq!(d.inside(), [hero]);
        drag_frame(&mut d, &mut w, true, [40, 40], &points);
        assert_eq!(d.inside(), [hero, a]);
        // Back over a smaller box: the one left out is no longer marked.
        drag_frame(&mut d, &mut w, true, [5, 5], &points);
        assert!(d.inside().is_empty());
    }

    /// The release: marks cleared (0x007125CF), the list replaces the selection (0x00712603), the drag ends with no start
    /// (0x00712608-0x0071261F) and the box is hidden (0x00712625).
    #[test]
    fn update_drag_select_0x00712450_release_replaces_the_selection() {
        let (mut w, hero, a, b) = party_of_three();
        assert!(set_selection_list(&mut w, &[hero], true));
        let points = [(hero, [500, 500]), (a, [10, 10]), (b, [20, 20])];
        let mut d = DragSelect::default();
        drag_frame(&mut d, &mut w, true, [0, 0], &points);
        drag_frame(&mut d, &mut w, true, [50, 50], &points);
        drag_frame(&mut d, &mut w, true, [50, 50], &points);
        assert_eq!(drag_frame(&mut d, &mut w, false, [50, 50], &points), None);
        assert_eq!(super::super::selection(&w), [a, b]);
        assert_eq!(super::super::controlled(&w), a);
        assert!(!d.dragging() && !d.has_start());
        assert!(d.inside().is_empty());
    }

    /// An empty list at the release changes nothing (0x007125F8): a box never deselects.
    #[test]
    fn update_drag_select_0x00712450_empty_release_keeps_the_selection() {
        let (mut w, hero, a, _) = party_of_three();
        assert!(set_selection_list(&mut w, &[hero, a], true));
        let mut d = DragSelect::default();
        drag_frame(&mut d, &mut w, true, [0, 0], &[]);
        drag_frame(&mut d, &mut w, true, [50, 50], &[]);
        drag_frame(&mut d, &mut w, true, [50, 50], &[]);
        assert_eq!(drag_frame(&mut d, &mut w, false, [50, 50], &[]), None);
        assert_eq!(super::super::selection(&w), [hero, a]);
        assert!(!d.dragging());
    }

    /// The list outlives the release: a drag begun and released the next frame, never rebuilt, hands the last drag's list
    /// to SetSelection again (0x00712603 with 0x00C36018 as it was).
    #[test]
    fn update_drag_select_0x00712450_drag_released_unbuilt_gives_the_last_list() {
        let (mut w, hero, a, b) = party_of_three();
        let points = [(hero, [500, 500]), (a, [10, 10]), (b, [500, 500])];
        let mut d = DragSelect::default();
        drag_frame(&mut d, &mut w, true, [0, 0], &points);
        drag_frame(&mut d, &mut w, true, [50, 50], &points);
        drag_frame(&mut d, &mut w, true, [50, 50], &points);
        drag_frame(&mut d, &mut w, false, [50, 50], &points);
        assert_eq!(super::super::selection(&w), [a]);
        assert!(set_selection_list(&mut w, &[hero, b], true));
        // A second drag over nobody, begun and at once released.
        drag_frame(&mut d, &mut w, true, [300, 300], &[]);
        drag_frame(&mut d, &mut w, true, [350, 350], &[]);
        assert!(d.dragging());
        drag_frame(&mut d, &mut w, false, [350, 350], &[]);
        assert_eq!(super::super::selection(&w), [a]);
    }

    /// No drag and no hold: the marks are cleared (0x00712639) and the start dropped (0x0071263E-0x0071264F), so the next
    /// hold takes a new start.
    #[test]
    fn update_drag_select_0x00712450_no_hold_drops_the_start() {
        let (mut w, ..) = party_of_three();
        let mut d = DragSelect::default();
        drag_frame(&mut d, &mut w, true, [100, 50], &[]);
        assert_eq!(drag_frame(&mut d, &mut w, false, [100, 50], &[]), None);
        assert!(!d.has_start());
        // A new hold at 200: 4 across from the old start is now no drag.
        drag_frame(&mut d, &mut w, true, [200, 50], &[]);
        assert_eq!(
            drag_frame(&mut d, &mut w, true, [104, 50], &[]),
            Some(([104, 50], [200, 50]))
        );
        let mut e = DragSelect::default();
        drag_frame(&mut e, &mut w, true, [100, 50], &[]);
        drag_frame(&mut e, &mut w, false, [100, 50], &[]);
        drag_frame(&mut e, &mut w, true, [200, 50], &[]);
        assert_eq!(drag_frame(&mut e, &mut w, true, [202, 50], &[]), None);
        assert!(!e.dragging());
    }

    /// A start at the sentinel is no start (0x0071251B-0x0071252E): the next held frame takes the cursor again.
    #[test]
    fn update_drag_select_0x00712450_a_start_at_the_sentinel_is_taken_again() {
        let (mut w, ..) = party_of_three();
        let mut d = DragSelect::default();
        drag_frame(&mut d, &mut w, true, NO_DRAG_START, &[]);
        assert!(!d.has_start());
        // Taken as the start, not tested against the sentinel (which would begin: 2 * 101 > 7).
        assert_eq!(drag_frame(&mut d, &mut w, true, [100, -1], &[]), None);
        assert!(d.has_start() && !d.dragging());
    }

    /// With the inclusive input the rebuild keeps those already selected, wherever they are (0x007125B7 ->
    /// `RebuildDragSelection`'s IsDown(0x31) at 0x0071220F), and the release keeps them.
    #[test]
    fn update_drag_select_0x00712450_inclusive_keeps_the_selected() {
        let (mut w, hero, a, b) = party_of_three();
        assert!(set_selection_list(&mut w, &[b], true));
        let points = [(hero, [10, 10]), (a, [500, 500]), (b, [500, 500])];
        let mut d = DragSelect::default();
        for cursor in [[0, 0], [50, 50], [50, 50]] {
            d.update_drag_select(&mut w, true, cursor, true, seen_at(&points));
        }
        assert_eq!(d.inside(), [hero, b]);
        d.update_drag_select(&mut w, false, [50, 50], true, seen_at(&points));
        assert_eq!(super::super::selection(&w), [hero, b]);
    }

    /// A projection of the listed creatures to the given pixels; any other is unseen.
    fn seen_at(points: &[(u32, [i32; 2])]) -> impl Fn(u32) -> Option<[i32; 2]> + '_ {
        move |m| points.iter().find(|(o, _)| *o == m).map(|(_, p)| *p)
    }

    /// 0x0071222E clears the list before it is filled: with no member in the box and no inclusive key, the list is empty.
    #[test]
    fn rebuild_drag_selection_0x007121e0_with_none_in_the_box_is_empty() {
        let (mut w, hero, a, b) = party_of_three();
        assert!(set_selection_list(&mut w, &[hero, a, b], true));
        let far = [(hero, [500, 500]), (a, [600, 600]), (b, [700, 700])];
        assert!(rebuild_drag_selection(&w, [0, 0], [100, 100], seen_at(&far), false).is_empty());
    }

    /// The members come in the party's order (+0x234), not the order they are projected or selected, each once.
    #[test]
    fn rebuild_drag_selection_0x007121e0_keeps_the_partys_order_once_each() {
        let (mut w, hero, a, b) = party_of_three();
        assert!(set_selection_list(&mut w, &[b, a], true));
        let points = [(b, [10, 10]), (a, [20, 20]), (hero, [30, 30])];
        assert_eq!(
            rebuild_drag_selection(&w, [0, 0], [100, 100], seen_at(&points), true),
            [hero, a, b]
        );
    }

    /// A dead member (ForScript_IsDead, 0x00712338) is never taken: not in the box, not selected with the inclusive key.
    #[test]
    fn rebuild_drag_selection_0x007121e0_never_takes_a_dead_member() {
        let (mut w, hero, a, b) = party_of_three();
        assert!(set_selection_list(&mut w, &[a], true));
        w.set_dead_for_test(a, true);
        w.set_dead_for_test(b, true);
        let points = [(hero, [10, 10]), (a, [10, 10]), (b, [10, 10])];
        assert_eq!(
            rebuild_drag_selection(&w, [0, 0], [100, 100], seen_at(&points), true),
            [hero]
        );
    }

    /// The box is the two points' least corner and their spans (0x00712251-0x00712297): a drag in any direction makes it.
    #[test]
    fn rebuild_drag_selection_0x007121e0_makes_the_same_box_in_every_direction() {
        let (w, hero, a, b) = party_of_three();
        let points = [(hero, [50, 50]), (a, [5, 50]), (b, [50, 150])];
        for (start, cursor) in [
            ([10, 20], [90, 120]),
            ([90, 120], [10, 20]),
            ([10, 120], [90, 20]),
            ([90, 20], [10, 120]),
        ] {
            assert_eq!(
                rebuild_drag_selection(&w, start, cursor, seen_at(&points), false),
                [hero],
                "{start:?} to {cursor:?}"
            );
        }
    }

    /// The box is half-open (0x007123B4, no margin): the left and top edges are in it, left + width and top + height not.
    #[test]
    fn rebuild_drag_selection_0x007121e0_box_is_half_open() {
        let (w, hero, a, b) = party_of_three();
        let edges = [(hero, [10, 20]), (a, [90, 50]), (b, [50, 120])];
        assert_eq!(
            rebuild_drag_selection(&w, [90, 120], [10, 20], seen_at(&edges), false),
            [hero]
        );
        let inside = [(a, [89, 119]), (b, [89, 20])];
        assert_eq!(
            rebuild_drag_selection(&w, [10, 20], [90, 120], seen_at(&inside), false),
            [a, b]
        );
    }

    /// A box with no width or no height holds nothing (0x0070A9B0: left <= x < left + 0 is never so), its own corner neither.
    #[test]
    fn rebuild_drag_selection_0x007121e0_an_empty_box_holds_nothing() {
        let (w, hero, a, b) = party_of_three();
        let points = [(hero, [40, 40]), (a, [40, 60]), (b, [60, 40])];
        assert!(rebuild_drag_selection(&w, [40, 40], [40, 40], seen_at(&points), false).is_empty());
        assert!(rebuild_drag_selection(&w, [40, 40], [40, 90], seen_at(&points), false).is_empty());
        assert!(rebuild_drag_selection(&w, [40, 40], [90, 40], seen_at(&points), false).is_empty());
    }

    /// A living member seen in the box is taken (0x007123B4 to 0x007123F3), selected or not, with the inclusive input or
    /// without.
    #[test]
    fn rebuild_drag_selection_0x007121e0_takes_a_living_member_seen_in_the_box() {
        let (mut w, hero, a, b) = party_of_three();
        assert!(set_selection_list(&mut w, &[a], true));
        let points = [(hero, [500, 500]), (a, [30, 40]), (b, [50, 60])];
        for inclusive in [false, true] {
            assert_eq!(
                rebuild_drag_selection(&w, [0, 0], [100, 100], seen_at(&points), inclusive),
                [a, b],
                "inclusive {inclusive}"
            );
        }
    }

    /// A member the camera does not see (the projection's flag false, 0x007123A5) is in no box, wherever the box is.
    #[test]
    fn rebuild_drag_selection_0x007121e0_an_unseen_member_is_in_no_box() {
        let (w, hero, a, _) = party_of_three();
        let points = [(hero, [10, 10])];
        assert_eq!(
            rebuild_drag_selection(
                &w,
                [i32::MIN / 2, i32::MIN / 2],
                [i32::MAX / 2, i32::MAX / 2],
                seen_at(&points),
                false
            ),
            [hero]
        );
        assert!(!rebuild_drag_selection(&w, [0, 0], [100, 100], seen_at(&points), false).contains(&a));
    }

    /// With the inclusive input (49, 0x00712220) a selected member is kept off the box or unseen (ForScript_IsControlled,
    /// 0x007123EA); without it, it is not.
    #[test]
    fn rebuild_drag_selection_0x007121e0_the_inclusive_input_keeps_the_selected() {
        let (mut w, hero, a, b) = party_of_three();
        assert!(set_selection_list(&mut w, &[a, b], true));
        let points = [(hero, [10, 10]), (a, [500, 500])];
        assert_eq!(
            rebuild_drag_selection(&w, [0, 0], [100, 100], seen_at(&points), false),
            [hero]
        );
        assert_eq!(
            rebuild_drag_selection(&w, [0, 0], [100, 100], seen_at(&points), true),
            [hero, a, b],
            "a off the box, b unseen"
        );
    }

    /// A member neither selected nor in the box is not taken, with the inclusive input or without.
    #[test]
    fn rebuild_drag_selection_0x007121e0_skips_an_unselected_member_off_the_box() {
        let (mut w, hero, a, b) = party_of_three();
        assert!(set_selection_list(&mut w, &[hero], true));
        let points = [(hero, [500, 500]), (a, [500, 500]), (b, [10, 10])];
        for inclusive in [false, true] {
            let got = rebuild_drag_selection(&w, [0, 0], [100, 100], seen_at(&points), inclusive);
            assert!(!got.contains(&a), "inclusive {inclusive}");
        }
        assert_eq!(
            rebuild_drag_selection(&w, [0, 0], [100, 100], seen_at(&points), true),
            [hero, b]
        );
    }

    /// `CCModule::CurrentArea` 0x005FE470: the switched-to character stage first (0x005FE481), else the controlled creature's area.
    #[test]
    fn the_current_area_is_the_stage_while_it_is_switched_to_else_the_controlled_creatures() {
        let (mut w, hero, _, _) = party_of_three();
        let area = w.get(hero).unwrap().area;
        assert_eq!(current_area(&w), Some(area));
        let stage = w.add(
            crate::world::ObjectType::Area,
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
        assert_eq!(super::super::selection(&w), [hero, b]);
        select_all_controllable(&mut w);
        assert_eq!(super::super::selection(&w), [hero, b]);
        assert_eq!(controlled_area(&w), w.get(hero).unwrap().area);
    }

    /// The events waiting, as (to, kind, creator, target), front first.
    fn waiting(w: &World) -> Vec<(u32, i32, u32, u32)> {
        w.pending_events()
            .iter()
            .map(|(to, q)| (*to, q.event.kind, q.event.creator, q.event.target))
            .collect()
    }

    /// `RaiseEntryEvents` 0x0069DA70: with no module (`GetModule` null, the JZ at 0x0069DAA7) nothing is raised, not even
    /// the DEATH of a dead creature.
    #[test]
    fn raise_entry_events_0x0069da70_raises_nothing_without_a_module() {
        let (mut w, hero, _, _) = party_of_three();
        let module = w.module();
        w.destroy(module);
        w.set_dead_for_test(hero, true);
        let before = w.queue_len();
        raise_entry_events(&mut w, hero);
        assert_eq!(w.queue_len(), before);
    }

    /// 0x0069DAB6..0x0069DAF8: where the module has ENTER enabled, ENTER is queued to the module, the creature its creator.
    #[test]
    fn raise_entry_events_0x0069da70_queues_enter_to_the_module_from_the_creature() {
        let (mut w, hero, _, _) = party_of_three();
        w.truncate_queue(0);
        let module = w.module();
        raise_entry_events(&mut w, hero);
        assert_eq!(waiting(&w), [(module, ENTER, hero, module)]);
    }

    /// 0x0069DABD: a module with ENTER disabled gets none, and the DEATH test still runs (the jump goes to 0x0069DB1D).
    #[test]
    fn raise_entry_events_0x0069da70_skips_a_disabled_enter_but_not_the_death() {
        let (mut w, hero, _, _) = party_of_three();
        let module = w.module();
        w.get_mut(module).unwrap().disabled_events.insert(ENTER);
        w.truncate_queue(0);
        raise_entry_events(&mut w, hero);
        assert!(waiting(&w).is_empty(), "a living creature: nothing");
        w.set_dead_for_test(hero, true);
        raise_entry_events(&mut w, hero);
        assert_eq!(
            waiting(&w),
            [(hero, DEATH, crate::scripting::value::OBJECT_INVALID, hero)]
        );
    }

    /// `CCModule::IsEventEnabled` 0x005FFE90, asked with ENTER at 0x0069DAB6: enabled when the module's set at +0x178
    /// holds no entry of that exact type (`_Distance` over `equal_range` is 0). Other types switched off on the module
    /// leave ENTER enabled.
    #[test]
    fn is_event_enabled_0x005ffe90_tests_the_exact_type() {
        let (mut w, hero, _, _) = party_of_three();
        let module = w.module();
        w.set_event_enabled(module, DEATH, false);
        w.set_event_enabled(module, ENTER + 1, false);
        w.set_event_enabled(module, ENTER - 1, false);
        w.truncate_queue(0);
        raise_entry_events(&mut w, hero);
        assert_eq!(waiting(&w), [(module, ENTER, hero, module)]);
    }

    /// `CCModule::IsEventEnabled` 0x005FFE90 over the set `SetEventEnabled` 0x00601610 keeps: bEnable 0 inserts the
    /// type, so ENTER is disabled; bEnable nonzero erases it, so ENTER is enabled again.
    #[test]
    fn is_event_enabled_0x005ffe90_follows_set_event_enabled() {
        let (mut w, hero, _, _) = party_of_three();
        let module = w.module();
        w.set_event_enabled(module, ENTER, false);
        w.truncate_queue(0);
        raise_entry_events(&mut w, hero);
        assert!(waiting(&w).is_empty(), "switched off");
        w.set_event_enabled(module, ENTER, true);
        raise_entry_events(&mut w, hero);
        assert_eq!(waiting(&w), [(module, ENTER, hero, module)], "switched on again");
    }

    /// 0x0069DB1D..0x0069DB92: a dead creature with DEATH enabled gets DEATH queued to the controlled creature
    /// (`GetControlledCreature` 0x0069D2E0), not to itself, with no creator (`CScriptEvent` 0x0069BAC0's -1), after ENTER.
    #[test]
    fn raise_entry_events_0x0069da70_queues_death_to_the_controlled_creature() {
        let (mut w, hero, a, _) = party_of_three();
        let module = w.module();
        assert!(set_selection_list(&mut w, &[a], true));
        w.set_dead_for_test(hero, true);
        w.truncate_queue(0);
        raise_entry_events(&mut w, hero);
        assert_eq!(
            waiting(&w),
            [
                (module, ENTER, hero, module),
                (a, DEATH, crate::scripting::value::OBJECT_INVALID, a)
            ]
        );
    }

    /// 0x0069DB27 and 0x0069DB35: no DEATH for a living creature, nor for a dead one with DEATH disabled; it is the
    /// creature's own DEATH that is tested (`MOV ECX, EBX` at 0x0069DB2B), not the controlled one's.
    #[test]
    fn raise_entry_events_0x0069da70_raises_no_death_for_the_living_or_a_disabled_death() {
        let (mut w, hero, a, _) = party_of_three();
        let module = w.module();
        assert!(set_selection_list(&mut w, &[a], true));
        w.truncate_queue(0);
        raise_entry_events(&mut w, hero);
        assert_eq!(waiting(&w), [(module, ENTER, hero, module)], "alive");
        w.truncate_queue(0);
        w.set_dead_for_test(hero, true);
        w.get_mut(hero).unwrap().disabled_events.insert(DEATH);
        raise_entry_events(&mut w, hero);
        assert_eq!(
            waiting(&w),
            [(module, ENTER, hero, module)],
            "DEATH disabled on the creature"
        );
        w.truncate_queue(0);
        w.get_mut(hero).unwrap().disabled_events.remove(&DEATH);
        w.get_mut(a).unwrap().disabled_events.insert(DEATH);
        raise_entry_events(&mut w, hero);
        assert_eq!(
            waiting(&w).len(),
            2,
            "IsEventEnabled(4) is asked of the entering creature (ECX = EBX at 0x0069DB2B), whose DEATH is enabled"
        );
    }

    /// 0x0069DB18 and 0x0069DB92: both go through `AddEventDeltaTime(0, 0, ..)` (0x0064ACE0): due now, behind an event
    /// already due (`AddEventNow`), and held while the world is held, not delivered at once; ENTER comes out before DEATH.
    #[test]
    fn raise_entry_events_0x0069da70_queues_through_add_event_delta_time() {
        let (mut w, hero, _, _) = party_of_three();
        let module = w.module();
        w.truncate_queue(0);
        let at = w.now;
        let mut earlier = crate::scripting::events::EventData::new(1);
        earlier.target = module;
        w.queue(crate::scripting::events::Queued {
            at,
            event: earlier,
            script: None,
        });
        w.set_dead_for_test(hero, true);
        w.set_held(true);
        raise_entry_events(&mut w, hero);
        assert!(w.pending_events().iter().all(|(_, q)| q.at == at), "due now");
        let (_, first) = w.next_due_to().unwrap();
        assert_eq!(first.event.kind, 1, "the event queued earlier, not held");
        assert!(
            w.next_due_to().is_none(),
            "ENTER and DEATH wait while the world is held"
        );
        w.set_held(false);
        let (to, q) = w.next_due_to().unwrap();
        assert_eq!((to, q.event.kind), (module, ENTER));
        let (to, q) = w.next_due_to().unwrap();
        assert_eq!((to, q.event.kind), (hero, DEATH));
    }

    /// `CCPlayer::CreateHero` 0x0069D910 with no record (0x0069D968 taken): the template is default_player (0x00B0F21C).
    #[test]
    fn create_hero_0x0069d910_without_a_record_uses_default_player() {
        assert_eq!(hero_template(None), DEFAULT_PLAYER);
        assert_eq!(DEFAULT_PLAYER, "default_player");
    }

    /// With a record, its field 3 (0x0069D97C) made a `CResRef` and lowered (0x00A2A2B0, 0x00A2A090): lower case, at most
    /// 32 characters (`SetFromWString` 0x00A2A220 copies no more).
    #[test]
    fn create_hero_0x0069d910_takes_the_records_template_lowered() {
        assert_eq!(hero_template(Some("My_Hero")), "my_hero");
        let long = "A".repeat(40);
        assert_eq!(hero_template(Some(&long)), "a".repeat(crate::world::pool::RESREF_LEN));
    }

    /// A record whose field 3 is empty gives an empty template (the resref's bytes all 0, 0x00A2A230): default_player,
    /// made before the record is read (0x0069D95F), is written over, not kept.
    #[test]
    fn create_hero_0x0069d910_an_empty_record_template_stays_empty() {
        assert_eq!(hero_template(Some("")), "");
        assert_ne!(hero_template(Some("")), DEFAULT_PLAYER);
    }

    /// A load that works (`LoadCreatureFromTemplate` answers 0, 0x0069DA25 taken) answers the creature the load was given
    /// (0x0069DA3E), which stays the world's hero with what the load laid on it.
    #[test]
    fn create_hero_0x0069d910_answers_the_hero_whose_load_works() {
        let mut w = World::default();
        let mut given = None;
        let made = create_hero(&mut w, |w, h| {
            given = Some(h);
            w.get_mut(h).unwrap().script = "laid".into();
            true
        });
        assert_eq!(made, given);
        let hero = made.unwrap();
        assert_eq!(w.hero(), hero);
        assert_eq!(w.get(hero).map(|c| c.script.as_str()), Some("laid"));
    }

    /// A new creature (0x0069D9E6), made the world's hero with CharType 1 (0x0069DA05) before its template is loaded
    /// (0x0069DA1E): the load sees it as the hero already. A load that works answers it (0x0069DA3E).
    #[test]
    fn create_hero_0x0069d910_makes_a_new_creature_the_hero_before_the_load() {
        let mut w = World::default();
        let old = w.hero();
        let mut seen = None;
        let made = create_hero(&mut w, |w, h| {
            seen = Some((w.hero() == h, w.is_hero(h)));
            true
        });
        let hero = made.expect("a load that works answers the hero");
        assert_ne!(hero, old, "a new creature");
        assert_eq!(w.get(hero).map(|c| c.kind), Some(ObjectType::Creature));
        assert_eq!(w.hero(), hero);
        assert_eq!(
            seen,
            Some((true, true)),
            "the hero, with CharType 1, as its template is laid"
        );
    }

    /// A load that fails (0xF917 from `LoadCreatureFromTemplate`, 0x0069D8E8; tested at 0x0069DA25): the new hero is deleted
    /// (slot 0 at 0x0069DA38) and none is answered (0x0069DA3A).
    #[test]
    fn create_hero_0x0069d910_deletes_the_hero_whose_load_fails() {
        let mut w = World::default();
        let mut tried = None;
        let made = create_hero(&mut w, |_, h| {
            tried = Some(h);
            false
        });
        assert_eq!(made, None);
        let tried = tried.unwrap();
        assert!(w.get(tried).is_none(), "the hero made is deleted");
    }

    /// The callers after a failed load: creation's reset raises no ENTER (`LoadFromSavegame` 0x0069DD3D finds no hero), and
    /// an import answers false without giving the deleted hero player_core or ACTIVE (0x0069DFCA).
    #[test]
    fn create_hero_0x0069d910_failed_hero_leaves_its_callers_none() {
        let mut w = World::default();
        w.truncate_queue(0);
        let hero = crate::game_modes::chargen::reset_for_char_gen(&mut w, |_, _| false);
        assert!(w.get(hero).is_none());
        assert!(waiting(&w).iter().all(|e| e.1 != ENTER), "no ENTER");

        let mut w = World::default();
        w.truncate_queue(0);
        let saved = crate::game_modes::chargen::SavedHero {
            has_hero: true,
            has_party: true,
        };
        let mut party_loaded = false;
        let made = crate::game_modes::chargen::create_hero_from_chargen(
            &mut w,
            saved,
            false,
            |_, _| false,
            |_| party_loaded = true,
        );
        assert!(!made);
        assert!(
            !party_loaded,
            "an empty party fails before the party's load (0x0069E023)"
        );
        assert!(w.get(w.hero()).is_none());
        assert!(
            crate::game::party::members(&w).iter().all(|&m| w.get(m).is_none()),
            "no member made"
        );
        assert!(
            waiting(&w)
                .iter()
                .all(|e| e.1 != ENTER && e.1 != crate::game_modes::chargen::IMPORT_HERO),
            "no ENTER and no IMPORT_HERO"
        );
    }

    /// `CCPlayer::LoadFromSavegame` 0x0069DBB0: with the party's hero made (0x0069DD3D, 0x0069DD41) the load goes on (true,
    /// 0x0069DD7A) and the hero's entry events are raised (0x0069DD72): ENTER to the module, the hero its creator.
    #[test]
    fn load_from_savegame_0x0069dbb0_raises_the_heros_entry_and_succeeds() {
        let (mut w, hero, _, _) = party_of_three();
        w.truncate_queue(0);
        let module = w.module();
        assert!(load_from_savegame(&mut w));
        assert_eq!(waiting(&w), [(module, ENTER, hero, module)]);
    }

    /// 0x0069DD3D: no hero made, so no party's hero to match, fails the load (false, 0x0069DD89) and raises nothing.
    #[test]
    fn load_from_savegame_0x0069dbb0_fails_with_no_hero_and_raises_nothing() {
        let (mut w, hero, _, _) = party_of_three();
        w.destroy(hero);
        w.truncate_queue(0);
        assert!(!load_from_savegame(&mut w));
        assert!(waiting(&w).is_empty());
    }

    /// 0x0069DD6F: the entrant is the party's hero (`GetHero` 0x0062F390), not the controlled creature: with a follower
    /// controlled, ENTER's creator is the hero, and a dead hero's DEATH (DEATH enabled) goes to the controlled one, after ENTER.
    #[test]
    fn load_from_savegame_0x0069dbb0_enters_the_party_hero_not_the_controlled() {
        let (mut w, hero, a, _) = party_of_three();
        assert!(set_selection_list(&mut w, &[a], true));
        w.set_dead_for_test(hero, true);
        w.truncate_queue(0);
        let module = w.module();
        assert!(load_from_savegame(&mut w));
        assert_eq!(
            waiting(&w),
            [
                (module, ENTER, hero, module),
                (a, DEATH, crate::scripting::value::OBJECT_INVALID, a)
            ]
        );
    }

    /// 0x0069DBD9: a new game's load reads no save: the map's zoom, its legend and the time played are left as they were.
    #[test]
    fn load_from_savegame_0x0069dbb0_leaves_the_maps_settings_and_play_time() {
        let (mut w, _, _, _) = party_of_three();
        w.map_zoom = 0.5;
        w.legend_visible = true;
        w.tick(30.0);
        let played = w.play_time();
        assert!(load_from_savegame(&mut w));
        assert_eq!((w.map_zoom, w.legend_visible), (0.5, true));
        assert_eq!(w.play_time(), played);
    }

    /// A forgotten item is no longer stored; one never stored changes nothing (0x00636250).
    #[test]
    fn a_forgotten_item_is_no_longer_stored() {
        let (mut w, _, a, _) = party_of_three();
        w.party_state.stored_items.insert(
            5,
            StoredItem {
                owner: a,
                slot: 1,
                weapon_set: 0,
            },
        );
        forget_stored_item(&mut w, 9);
        assert_eq!(w.party_state.stored_items.len(), 1);
        forget_stored_item(&mut w, 5);
        assert!(w.party_state.stored_items.is_empty());
    }

    /// The picker lists the hero locked, then a seat per tag of the table: filled by a pool member with that tag, else empty.
    #[test]
    fn the_picker_fills_a_seat_from_the_pool_or_leaves_it_empty() {
        let (w, hero, a, _) = party_of_three();
        let tag_a = w.get(a).unwrap().tag.clone();
        let rows = party_picker_entries(&w, &[tag_a.clone(), "nobody_here".into()]);
        assert_eq!(rows[0].creature, hero);
        assert_eq!(rows[0].state, super::super::LOCKED_ACTIVE);
        assert_eq!((rows[1].creature, rows[1].state), (a, super::super::ACTIVE));
        assert_eq!((rows[2].creature, rows[2].state), (OBJECT_INVALID, 0));
    }

    /// The table's tags as plain strings.
    fn tags(t: &[&str]) -> Vec<String> {
        t.iter().map(|s| (*s).to_owned()).collect()
    }

    /// `party_of_three` with tags "a" and "b" on the two followers.
    fn tagged_party() -> (World, u32, u32, u32) {
        let (mut w, hero, a, b) = party_of_three();
        w.get_mut(a).unwrap().tag = "a".into();
        w.get_mut(b).unwrap().tag = "b".into();
        (w, hero, a, b)
    }

    /// 0x006385B8 (`ClearAttribute_0x270` 0x00636090): each build starts from an empty list, so building twice lists the
    /// same entries once.
    #[test]
    fn build_party_picker_list_0x00638580_starts_from_empty() {
        let (w, _, _, _) = tagged_party();
        let once = party_picker_entries(&w, &tags(&["a", "b"]));
        assert_eq!(party_picker_entries(&w, &tags(&["a", "b"])), once);
        assert_eq!(once.len(), 3);
    }

    /// 0x0063861C-0x00638684: the hero's entry is first, with its tag and state 7 (`PUSH 0x7` at 0x0063863F) whatever its
    /// own follower state.
    #[test]
    fn build_party_picker_list_0x00638580_lists_the_hero_first_locked_active() {
        let (mut w, hero, _, _) = tagged_party();
        w.get_mut(hero).unwrap().tag = "player".into();
        super::super::set_follower_state(&mut w, hero, super::super::ACTIVE);
        let rows = party_picker_entries(&w, &tags(&["b", "a"]));
        assert_eq!(
            rows[0],
            PickerEntry {
                creature: hero,
                tag: "player".into(),
                state: super::super::LOCKED_ACTIVE,
            }
        );
    }

    /// The hero is a pool member too (+0x244), and the walk at 0x00638790 leaves nobody out: a row with the hero's tag lists
    /// the hero a second time, with its own follower state from the map (0x00638869) and not the first entry's 7, and no
    /// empty seat.
    #[test]
    fn build_party_picker_list_0x00638580_lists_the_hero_again_under_its_own_row() {
        let (mut w, hero, _, _) = tagged_party();
        w.get_mut(hero).unwrap().tag = "player".into();
        super::super::set_follower_state(&mut w, hero, super::super::ACTIVE);
        let rows = party_picker_entries(&w, &tags(&["player"]));
        let seats: Vec<(u32, &str, i32)> = rows.iter().map(|e| (e.creature, e.tag.as_str(), e.state)).collect();
        assert_eq!(
            seats,
            [
                (hero, "player", super::super::LOCKED_ACTIVE),
                (hero, "player", super::super::ACTIVE)
            ]
        );
    }

    /// 0x00638790-0x006388D4: after the hero, the rows in the table's order, each filled by the pooled member of that tag
    /// with its own follower state (the map at +0x2A8).
    #[test]
    fn build_party_picker_list_0x00638580_fills_each_row_with_its_member_and_state() {
        let (mut w, hero, a, b) = tagged_party();
        super::super::set_follower_state(&mut w, b, super::super::AVAILABLE);
        let rows = party_picker_entries(&w, &tags(&["b", "a"]));
        let seats: Vec<(u32, &str, i32)> = rows.iter().map(|e| (e.creature, e.tag.as_str(), e.state)).collect();
        assert_eq!(seats[0].0, hero);
        assert_eq!(
            seats[1..],
            [(b, "b", super::super::AVAILABLE), (a, "a", super::super::ACTIVE)]
        );
    }

    /// 0x006388C9: the pool walk goes on after a match, so two pooled members of one tag each have an entry under its row,
    /// in the pool's order, and no empty seat follows.
    #[test]
    fn build_party_picker_list_0x00638580_lists_every_member_of_a_shared_tag() {
        let (mut w, _, a, b) = tagged_party();
        w.get_mut(b).unwrap().tag = "a".into();
        let rows = party_picker_entries(&w, &tags(&["a"]));
        let pool: Vec<u32> = super::super::pool(&w)
            .into_iter()
            .filter(|&o| o == a || o == b)
            .collect();
        assert_eq!(rows[1..].iter().map(|e| e.creature).collect::<Vec<_>>(), pool);
        assert_eq!(rows.len(), 3);
    }

    /// 0x006388ED-0x0063897C: a row whose tag no pooled member has is an empty seat: -1, the row's tag, state 0.
    #[test]
    fn build_party_picker_list_0x00638580_leaves_an_unmatched_row_an_empty_seat() {
        let (w, _, a, _) = tagged_party();
        let rows = party_picker_entries(&w, &tags(&["nobody", "a"]));
        assert_eq!(
            rows[1],
            PickerEntry {
                creature: OBJECT_INVALID,
                tag: "nobody".into(),
                state: 0,
            }
        );
        assert_eq!(rows[2].creature, a);
    }

    /// `std::operator==` (0x004C0DE0 at 0x006387DF) compares the tags exactly: a member whose tag differs in case matches
    /// no row, which stays an empty seat.
    #[test]
    fn build_party_picker_list_0x00638580_compares_tags_with_case() {
        let (w, _, _, _) = tagged_party();
        let rows = party_picker_entries(&w, &tags(&["A"]));
        assert_eq!(rows.len(), 2);
        assert_eq!(
            (rows[1].creature, rows[1].tag.as_str(), rows[1].state),
            (OBJECT_INVALID, "A", 0)
        );
    }

    /// Only the pool (+0x244) is walked, and only for a row's tag: a creature with a row's tag but no follower state is not
    /// listed, nor is a pooled member whose tag has no row.
    #[test]
    fn build_party_picker_list_0x00638580_lists_only_pooled_members_of_a_row() {
        let (mut w, hero, a, b) = tagged_party();
        let here = w.get(hero).unwrap().area;
        let stranger = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        w.get_mut(stranger).unwrap().tag = "c".into();
        let rows = party_picker_entries(&w, &tags(&["c", "a"]));
        let listed: Vec<u32> = rows.iter().map(|e| e.creature).collect();
        assert_eq!(listed, [hero, OBJECT_INVALID, a]);
        assert!(!listed.contains(&b));
    }

    /// 0x00638705 and 0x00638720: with no table (or no rows) the list is the hero alone.
    #[test]
    fn build_party_picker_list_0x00638580_with_no_tags_is_the_hero_alone() {
        let (w, hero, _, _) = tagged_party();
        let rows = party_picker_entries(&w, &[]);
        assert_eq!(rows.iter().map(|e| e.creature).collect::<Vec<_>>(), [hero]);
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

    /// Figures go to the stage's marks in table order, those without a row last, and creatures with equal keys in the order
    /// they were given (0x0076AE90 sorting by 0x007657C0).
    #[test]
    fn the_stage_places_figures_by_their_table_row_and_the_unlisted_last() {
        let mut entries = [
            (10, STAGE_NO_ROW_KEY),
            (11, 3),
            (12, 0),
            (13, STAGE_NO_ROW_KEY),
            (14, 1),
        ];
        order_stage_entries(&mut entries);
        assert_eq!(entries.map(|e| e.0), [12, 14, 11, 10, 13]);
    }

    /// 0x0060EE9A, 0x0060EF04: with nobody to walk, or the selected creature not in the list (`VectorIndexOf` -1), nothing
    /// is selected.
    #[test]
    fn select_adjacent_character_0x0060ee60_selects_nobody_where_the_selected_is_not_listed() {
        let state = |_: u32| 0;
        assert_eq!(adjacent_member(&[], 1, true, &[], state), None);
        assert_eq!(adjacent_member(&[1, 2, 3], 9, true, &[], state), None);
        let (w, _, _, _) = party_of_three();
        assert_eq!(select_adjacent_character(&w, false, 0x7fff_0000, true), None);
    }

    /// 0x0060EF34-0x0060EF45: `(count + direction + index) % count`, one forward for next and one back for previous,
    /// wrapping past either end.
    #[test]
    fn select_adjacent_character_0x0060ee60_steps_one_either_way_and_wraps() {
        let state = |_: u32| 0;
        assert_eq!(adjacent_member(&[1, 2, 3], 2, true, &[], state), Some(3));
        assert_eq!(adjacent_member(&[1, 2, 3], 2, false, &[], state), Some(1));
        assert_eq!(adjacent_member(&[1, 2, 3], 3, true, &[], state), Some(1));
        assert_eq!(adjacent_member(&[1, 2, 3], 1, false, &[], state), Some(3));
        assert_eq!(
            adjacent_member(&[1], 1, true, &[], state),
            Some(1),
            "a list of one wraps to itself"
        );
    }

    /// `HandleMessage_SelectNextCharacterMessage` (0x0060F3B0) is `SelectAdjacentCharacter(1)` (`PUSH 0x1` at 0x0060F3B0):
    /// the next of the active party from the one selected, never the previous, wrapping from the last to the first.
    #[test]
    fn handle_message_select_next_character_message_0x0060f3b0_steps_forward() {
        let (w, hero, a, b) = party_of_three();
        assert_eq!(select_adjacent_character(&w, false, hero, true), Some(a));
        assert_eq!(select_adjacent_character(&w, false, a, true), Some(b));
        assert_eq!(
            select_adjacent_character(&w, false, b, true),
            Some(hero),
            "the last wraps to the first"
        );
        assert_ne!(
            select_adjacent_character(&w, false, a, true),
            select_adjacent_character(&w, false, a, false),
            "next is not previous"
        );
    }

    /// 0x0060F3B7: the handler answers 1 whatever the step found; with the selected creature not in the walk, the step
    /// selects nobody (0x0060EF04) and nothing else changes.
    #[test]
    fn handle_message_select_next_character_message_0x0060f3b0_selects_nobody_off_the_list() {
        let (w, _, _, _) = party_of_three();
        assert_eq!(select_adjacent_character(&w, false, 0x7fff_0000, true), None);
    }

    /// 0x0060EF64-0x0060EF6B: an entry in the party's summons is stepped over, and the next one tried, whichever the way.
    #[test]
    fn select_adjacent_character_0x0060ee60_steps_over_a_summon() {
        let state = |_: u32| 0;
        assert_eq!(adjacent_member(&[1, 2, 3, 4], 1, true, &[2], state), Some(3));
        assert_eq!(adjacent_member(&[1, 2, 3, 4], 1, true, &[2, 3], state), Some(4));
        assert_eq!(adjacent_member(&[1, 2, 3, 4], 1, false, &[4], state), Some(3));
    }

    /// 0x0060EF8A: an entry that is not -1 (and no summon) is taken at once, whatever its follower state.
    #[test]
    fn select_adjacent_character_0x0060ee60_takes_any_other_entry_at_once() {
        let asked = std::cell::Cell::new(0);
        let state = |_: u32| {
            asked.set(asked.get() + 1);
            0
        };
        assert_eq!(adjacent_member(&[1, 2, 3], 1, true, &[], state), Some(2));
        assert_eq!(asked.get(), 0, "no follower state is asked of it");
    }

    /// 0x0060EFBB: an entry of -1 is taken where it is the selected creature itself, its follower state not asked.
    #[test]
    fn select_adjacent_character_0x0060ee60_takes_a_hole_that_is_the_selected_creature() {
        let state = |_: u32| 0;
        assert_eq!(
            adjacent_member(&[OBJECT_INVALID, 5], OBJECT_INVALID, true, &[5], state),
            Some(OBJECT_INVALID)
        );
    }

    /// 0x0060EFE4-0x0060EFEC: any other entry of -1 is taken only where `GetFollowerState` of the entry (-1 itself) answers
    /// [`WALK_STOPS_ON_FOLLOWER_STATE`]; else the walk goes on.
    #[test]
    fn select_adjacent_character_0x0060ee60_takes_a_hole_only_by_its_follower_state() {
        let stops = |c: u32| {
            if c == OBJECT_INVALID {
                WALK_STOPS_ON_FOLLOWER_STATE
            } else {
                0
            }
        };
        assert_eq!(
            adjacent_member(&[1, OBJECT_INVALID, 3], 1, true, &[], stops),
            Some(OBJECT_INVALID)
        );
        assert_eq!(adjacent_member(&[1, OBJECT_INVALID, 3], 1, true, &[], |_| 0), Some(3));
        assert_eq!(adjacent_member(&[1, OBJECT_INVALID, 3], 1, true, &[], |_| 2), Some(3));
    }

    /// The summons stepped over are the party's +0x100 as `RebuildBar` stores it (0x00635C27, 0x00635DB1): four slots,
    /// -1 in those with no summon, so a hole of -1 is stepped over as a summon though its follower state would stop the
    /// walk; only with all four slots holding a summon does the follower state decide.
    #[test]
    fn select_adjacent_character_0x0060ee60_steps_over_a_hole_while_a_bar_slot_has_no_summon() {
        let stops = |_: u32| WALK_STOPS_ON_FOLLOWER_STATE;
        let some = crate::game::party::PartyBar {
            summons: vec![7],
            ..Default::default()
        }
        .summon_slots();
        assert_eq!(adjacent_member(&[1, OBJECT_INVALID, 3], 1, true, &some, stops), Some(3));
        let full = crate::game::party::PartyBar {
            summons: vec![7, 8, 9, 10],
            ..Default::default()
        }
        .summon_slots();
        assert_eq!(
            adjacent_member(&[1, OBJECT_INVALID, 3], 1, true, &full, stops),
            Some(OBJECT_INVALID)
        );
    }

    /// A member's `SummonedCreatureID` (+0x614) puts its summon on the bar's +0x100, and the walk steps over it, the arrows
    /// going from the member to the one after the summon.
    #[test]
    fn select_adjacent_character_0x0060ee60_steps_over_a_members_summon_on_the_bar() {
        let (mut w, hero, a, b) = party_of_three();
        assert_eq!(
            select_adjacent_character(&w, false, a, true),
            Some(b),
            "no summon yet: b is the next"
        );
        w.get_mut(a)
            .unwrap()
            .state
            .insert(crate::game::creature_update::SUMMONED_CREATURE_ID, b as i32);
        assert_eq!(select_adjacent_character(&w, false, a, true), Some(hero));
        assert_eq!(
            select_adjacent_character(&w, false, hero, false),
            Some(a),
            "going back from the hero, the summon at the end is stepped over"
        );
    }

    /// 0x0060EEAF: in camp the walk is the party's pool (+0x244), which holds a follower available but not in the active
    /// party; out of camp it is the active party (+0x234), which does not.
    #[test]
    fn select_adjacent_character_0x0060ee60_walks_the_pool_in_camp_and_the_active_party_elsewhere() {
        let (mut w, _, a, _) = party_of_three();
        let here = w.get(a).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        super::super::set_follower_state(&mut w, c, super::super::AVAILABLE);
        let walk = |in_camp: bool| {
            let mut seen = Vec::new();
            let mut at = a;
            for _ in 0..8 {
                at = select_adjacent_character(&w, in_camp, at, true).unwrap();
                seen.push(at);
            }
            seen
        };
        assert!(walk(true).contains(&c));
        assert!(!walk(false).contains(&c));
    }

    /// 0x0060F003: the creature taken goes to `SetSelectedChar` (0x0060C830), the screens' creature; the controlled creature
    /// is not changed.
    #[test]
    fn select_adjacent_character_0x0060ee60_selects_for_the_screens_and_leaves_control() {
        let (w, hero, _, _) = party_of_three();
        let controlled = super::super::controlled(&w);
        let next = select_adjacent_character(&w, false, hero, true).unwrap();
        let mut tree = crate::gui::tree::Tree::default();
        tree.on_selection_changed(controlled);
        tree.set_selected_char(Some(next));
        assert_eq!(tree.selected_char, Some(next));
        assert_ne!(next, hero);
        assert_eq!(super::super::controlled(&w), controlled);
    }

    /// 0x0060F01C-0x0060F0AD: with the character record shown, event 0x5F goes to the module at once, created by it,
    /// object 0 the creature selected; with the record not shown, none.
    #[test]
    fn select_adjacent_character_0x0060ee60_tells_the_module_only_with_the_record_up() {
        let (w, _, a, _) = party_of_three();
        let event = char_record_opened(&w, true, a).unwrap();
        assert_eq!(event.kind, CHAR_RECORD_OPENED);
        assert_eq!(event.kind, 95);
        assert_eq!((event.creator, event.target), (w.module(), w.module()));
        assert_eq!(event.objects, vec![a]);
        assert!(char_record_opened(&w, false, a).is_none());
    }

    /// `GUICharacterRecord::OnShow` (0x0073C2AD-0x0073C2D1): the show tells the module at once with event 0x5F
    /// (`EVENT_TYPE_CHAR_RECORD_OPENED`), created by the module and delivered to it.
    #[test]
    fn gui_character_record_on_show_0x0073c1d0_tells_the_module_its_own_event_0x5f() {
        let (w, _, a, _) = party_of_three();
        let event = gui_character_record_on_show(&w, Some(a));
        assert_eq!(event.kind, CHAR_RECORD_OPENED);
        assert_eq!(event.kind, 0x5F);
        assert_ne!(w.module(), crate::scripting::value::OBJECT_INVALID);
        assert_eq!(event.creator, w.module(), "created by the module");
        assert_eq!(event.target, w.module(), "delivered to the module");
    }

    /// 0x0073C204, 0x0073C2B7: object 0 is the GUI system's selected creature (+0x15C), the one the screens picked, not the
    /// controlled one, and it is the event's only object.
    #[test]
    fn gui_character_record_on_show_0x0073c1d0_object_0_is_the_selected_creature() {
        let (mut w, hero, a, b) = party_of_three();
        assert!(set_selection_list(&mut w, &[hero], true));
        assert_eq!(super::super::controlled(&w), hero);
        assert_eq!(gui_character_record_on_show(&w, Some(a)).objects, vec![a]);
        assert_eq!(gui_character_record_on_show(&w, Some(b)).objects, vec![b]);
    }

    /// 0x0073C250: `GetCreatureById`'s answer goes only to the paperdoll's `Refresh` (0x0073C37E). The event's object 0 is
    /// the id as +0x15C holds it (EBP, pushed at 0x0073C2A0), sent whether or not a creature has it.
    #[test]
    fn gui_character_record_on_show_0x0073c1d0_sends_the_selected_id_with_no_creature_found() {
        /// Fixture: an id no object has.
        const GONE: u32 = 0x7FFF_0000;
        let (w, _, _, _) = party_of_three();
        assert!(w.get(GONE).is_none());
        let event = gui_character_record_on_show(&w, Some(GONE));
        assert_eq!(event.kind, CHAR_RECORD_OPENED);
        assert_eq!(event.target, w.module());
        assert_eq!(event.objects, vec![GONE]);
    }

    /// With nobody picked apart from the controlled creature, +0x15C is the controlled creature, and so is object 0.
    #[test]
    fn gui_character_record_on_show_0x0073c1d0_with_nobody_picked_object_0_is_the_controlled() {
        let (mut w, hero, a, _) = party_of_three();
        assert!(set_selection_list(&mut w, &[hero], true));
        assert_eq!(gui_character_record_on_show(&w, None).objects, vec![hero]);
        assert!(set_selection_list(&mut w, &[a], true));
        assert_eq!(super::super::controlled(&w), a);
        assert_eq!(gui_character_record_on_show(&w, None).objects, vec![a]);
    }

    /// The record's show (0x0073C2AD) and the arrows with the record up (0x0060F07D) send the same event.
    #[test]
    fn gui_character_record_on_show_0x0073c1d0_is_the_event_the_arrows_send_with_the_record_up() {
        let (w, _, a, _) = party_of_three();
        let shown = gui_character_record_on_show(&w, Some(a));
        let stepped = char_record_opened(&w, true, a).unwrap();
        assert_eq!(
            (shown.kind, shown.creator, shown.target, shown.objects),
            (stepped.kind, stepped.creator, stepped.target, stepped.objects)
        );
    }

    #[test]
    fn event_is_passed_once_per_crossing() {
        assert!(event_passed(0.1, 0.2, 1.0, false, 0.15));
        assert!(!event_passed(0.2, 0.3, 1.0, false, 0.15));
        // An event at the very start fires with the first step.
        assert!(event_passed(0.0, 0.016, 1.0, false, 0.0));
        // A loop's wrap passes events on both sides.
        assert!(event_passed(0.95, 0.02, 1.0, true, 0.98));
        assert!(event_passed(0.95, 0.02, 1.0, true, 0.01));
        assert!(!event_passed(0.95, 0.02, 1.0, true, 0.5));
        // A one-shot held at its end passes nothing.
        assert!(!event_passed(0.99, 0.99, 1.0, false, 0.99));
    }

    #[test]
    fn effect_follows_the_entry() {
        let place_start = CrustStep {
            place: true,
            start: true,
            remove: false,
        };
        let place_only = CrustStep {
            place: true,
            start: false,
            remove: false,
        };
        // Opening picked or locked: placed and started at once (SetOpeningPoses).
        assert_eq!(crust_step(true, true, true, true, false, false), place_start);
        // Opening available: nothing.
        assert_eq!(crust_step(true, true, false, false, false, false), CrustStep::default());
        // Picked later: placed, held until the event.
        assert_eq!(crust_step(true, false, true, false, false, false), place_only);
        // The event with a picked entry starts it; with a let-go entry removes it.
        assert!(crust_step(true, false, true, true, true, true).start);
        assert!(crust_step(true, false, false, true, true, true).remove);
        // The event with no effect does nothing (EndEffect on handle -1).
        assert_eq!(crust_step(true, false, false, false, false, true), CrustStep::default());
        // A row without a VFX has no effect.
        assert_eq!(crust_step(false, true, true, true, false, true), CrustStep::default());
        // A let-go alone leaves the effect until the event.
        assert_eq!(crust_step(true, false, false, true, true, false), CrustStep::default());
    }

    /// `PartyPickerEntry::PlaceEffect` (0x00765F90): an entry already holding an effect (+0x30 not -1, the JNZ at
    /// 0x00765FBA) places none, on a pick or on the opening frame.
    #[test]
    fn place_effect_places_nothing_over_an_effect_held() {
        assert!(!crust_step(true, false, true, false, true, false).place);
        assert!(!crust_step(true, true, true, true, true, false).place);
    }

    /// `PartyPickerEntry::PlaceEffect` (0x00765F90): a row naming no effect (+0x2C zero, the JZ at 0x00765FC1) places
    /// nothing, whatever the entry's state.
    #[test]
    fn place_effect_places_nothing_for_a_row_without_one() {
        for opening in [false, true] {
            for picked in [false, true] {
                for was_picked in [false, true] {
                    for flag in [false, true] {
                        assert_eq!(
                            crust_step(false, opening, picked, was_picked, false, flag),
                            CrustStep::default()
                        );
                    }
                }
            }
        }
    }

    /// `PartyPickerEntry::PlaceEffect` (0x00765F90): a row's effect with none held is placed and its id kept in +0x30
    /// (0x00766013), so the next call, with the effect held, places no second one.
    #[test]
    fn place_effect_places_once_and_keeps_it() {
        assert!(crust_step(true, false, true, false, false, false).place);
        assert!(crust_step(true, true, true, true, false, false).place);
        assert!(!crust_step(true, false, true, true, true, false).place);
    }

    /// `PartyPickerEntry::PlaceEffect` (0x00765F90): the effect placed is held unstarted. A pick (`SelectEntry`
    /// 0x00766040) leaves it held until the pose's event 8, while the opening frame (`SetOpeningPoses` 0x00766AB0)
    /// starts it at once by `EndEffect` (0x00765400).
    #[test]
    fn place_effect_holds_the_effect_until_end_effect() {
        let held = crust_step(true, false, true, false, false, false);
        assert!(held.place && !held.start && !held.remove);
        let opening = crust_step(true, true, true, true, false, false);
        assert!(opening.place && opening.start);
        assert!(crust_step(true, false, true, true, true, true).start);
    }

    /// The Animations table of the tests: TransitionTo sends 10 to 11, 11 to 12 and 20 to 21, row 40's cell is 0, row 30
    /// has other columns only and row 50 a TransitionTo in another table only.
    struct Transitions;

    impl Data for Transitions {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            use crate::game::commands::animation::TABLE_ANIMATIONS;
            match (table, column, row) {
                (TABLE_ANIMATIONS, "TransitionTo", 10) => Some(11),
                (TABLE_ANIMATIONS, "TransitionTo", 11) => Some(12),
                (TABLE_ANIMATIONS, "TransitionTo", 20) => Some(21),
                (TABLE_ANIMATIONS, "TransitionTo", 40) => Some(0),
                (TABLE_ANIMATIONS, "Type" | "State", 30) => Some(31),
                (t, "TransitionTo", 50) if t != TABLE_ANIMATIONS => Some(51),
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// `GameModePartyPicker::SetOpeningPoses` (0x00766AB0): a chosen or locked entry opens in its AddAnimation's (+0x14)
    /// TransitionTo (0x00766B72).
    #[test]
    fn set_opening_poses_a_chosen_or_locked_entry_rests_after_its_add_animation() {
        for state in [crate::game::party::ACTIVE, crate::game::party::LOCKED_ACTIVE] {
            assert_eq!(set_opening_poses(&Transitions, state, 10, 20), 11);
            assert_eq!(set_opening_poses(&Transitions, state, 10, 0), 11);
        }
    }

    /// 0x00766B4B: any other state opens in its RemoveAnimation's (+0x18) TransitionTo, whatever its AddAnimation.
    #[test]
    fn set_opening_poses_any_other_entry_rests_after_its_remove_animation() {
        for state in [
            0,
            crate::game::party::AVAILABLE,
            crate::game::party::UNAVAILABLE,
            crate::game::party::SUSPENDED,
        ] {
            assert_eq!(set_opening_poses(&Transitions, state, 10, 20), 21);
            assert_eq!(set_opening_poses(&Transitions, state, 0, 20), 21);
        }
    }

    /// 0x00766BCC: a row with no TransitionTo (`GetAnimTransitionTo` 0x005CA6B0 answers 0: a 0 cell, no cell, no row) opens
    /// in the pause, picked or not.
    #[test]
    fn set_opening_poses_a_row_without_a_transition_opens_in_the_pause() {
        use crate::game::party::{ACTIVE, AVAILABLE};
        use crate::game::performing::PAUSE_ROW;
        for none in [40, 30, 999, 0] {
            assert_eq!(set_opening_poses(&Transitions, ACTIVE, none, 20), PAUSE_ROW);
            assert_eq!(set_opening_poses(&Transitions, AVAILABLE, 10, none), PAUSE_ROW);
        }
    }

    /// One call of 0x005CA6B0 per entry, on the entry's own column (+0x14 or +0x18): the TransitionTo of the row played is
    /// not followed further, and only the Animations table's TransitionTo column answers.
    #[test]
    fn set_opening_poses_reads_one_transition_of_the_animations_table() {
        use crate::game::party::{ACTIVE, AVAILABLE};
        assert_eq!(set_opening_poses(&Transitions, ACTIVE, 10, 0), 11);
        assert_eq!(set_opening_poses(&Transitions, AVAILABLE, 0, 10), 11);
        assert_eq!(
            set_opening_poses(&Transitions, ACTIVE, 50, 0),
            crate::game::performing::PAUSE_ROW
        );
    }

    /// 0x00766BA3-0x00766BAC: a chosen or locked entry with an effect row places it and ends it at once on the opening
    /// frame, `EndEffect(1)` starting it then, with no event 8; an entry in any other state gets none.
    #[test]
    fn set_opening_poses_places_and_starts_a_picked_entrys_effect() {
        let step = crust_step(true, true, true, true, false, false);
        assert!(step.place && step.start && !step.remove);
        assert_eq!(crust_step(true, true, false, false, false, false), CrustStep::default());
    }

    /// 0x00766B39: every entry's tint is refreshed as its pose is set: an unavailable one tinted, a chosen one not.
    #[test]
    fn set_opening_poses_refreshes_every_entrys_tint() {
        let mut unavailable = untinted();
        assert_eq!(
            refresh_tint(&mut unavailable, crate::game::party::UNAVAILABLE)[3],
            PICKER_UNAVAILABLE_TINT
        );
        let mut chosen = untinted();
        assert_eq!(refresh_tint(&mut chosen, crate::game::party::ACTIVE)[3], 0.0);
    }

    /// An effect placed by a pick on the frame of the event 8 is the one `EndEffect` (0x00765400) starts: the place's
    /// id is in +0x30 before the update reads it.
    #[test]
    fn place_effect_on_the_events_frame_is_started() {
        let step = crust_step(true, false, true, false, false, true);
        assert!(step.place && step.start && !step.remove);
    }

    /// `PartyPickerEntry::Update` (0x00765880): a set +0xCF4 with a chosen or locked entry ends its effect by
    /// `EndEffect` (0x007658D4), which starts the held effect and neither places nor removes it.
    #[test]
    fn the_update_with_the_flag_set_starts_a_picked_entrys_effect() {
        let start = CrustStep {
            place: false,
            start: true,
            remove: false,
        };
        assert_eq!(crust_step(true, false, true, true, true, true), start);
    }

    /// `PartyPickerEntry::Update` (0x00765880): with the flag set, an entry in any state but chosen or locked has its
    /// effect removed by `EndEffect` (0x00765400).
    #[test]
    fn the_update_with_the_flag_set_removes_a_let_go_entrys_effect() {
        let remove = CrustStep {
            place: false,
            start: false,
            remove: true,
        };
        assert_eq!(crust_step(true, false, false, true, true, true), remove);
        assert_eq!(crust_step(true, false, false, false, true, true), remove);
    }

    /// `PartyPickerEntry::Update` (0x00765880): a clear flag skips `EndEffect` (the JZ at 0x007658C4), so a held
    /// effect is neither started nor removed, picked or not.
    #[test]
    fn the_update_with_the_flag_clear_leaves_the_effect() {
        assert_eq!(crust_step(true, false, true, true, true, false), CrustStep::default());
        assert_eq!(crust_step(true, false, false, true, true, false), CrustStep::default());
        assert_eq!(crust_step(true, false, false, false, true, false), CrustStep::default());
    }

    /// `PartyPickerEntry::Update` (0x00765880) zeroes +0xCF4 as it takes it (0x007658CA): the event's frame ends the
    /// effect, and the next frame, with no new event, asks nothing.
    #[test]
    fn the_flag_ends_the_effect_once() {
        assert!(crust_step(true, false, false, true, true, true).remove);
        assert_eq!(crust_step(true, false, false, false, true, false), CrustStep::default());
        assert!(crust_step(true, false, true, true, true, true).start);
        assert_eq!(crust_step(true, false, true, true, true, false), CrustStep::default());
    }

    /// `PartyPickerEntry::Update` (0x00765880) advances the clone's animation by dt (slot +0x110); an event 8 the
    /// advance passes sets the flag, one ahead of the new time or behind the old does not.
    #[test]
    fn the_advance_by_dt_passes_the_event_it_crosses() {
        let dt = 0.1;
        assert!(event_passed(0.5, 0.5 + dt, 2.0, false, 0.55));
        assert!(!event_passed(0.5, 0.5 + dt, 2.0, false, 0.7));
        assert!(!event_passed(0.5, 0.5 + dt, 2.0, false, 0.4));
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

    /// A living creature and a foe in one area, the creature's attack target set to the foe.
    fn attacker_and_foe() -> (World, u32, u32) {
        let mut w = World::default();
        let area = w.module();
        let attacker = w.add(ObjectType::Creature, "a", "", area, Vec3::ZERO);
        let foe = w.add(ObjectType::Creature, "f", "", area, Vec3::ZERO);
        w.set_dead_for_test(attacker, false);
        w.set_dead_for_test(foe, false);
        w.get_mut(attacker).unwrap().creature.attack_target = Some(foe);
        (w, attacker, foe)
    }

    /// `GameModeExplore::AttackTargetById` 0x0070C970: an id `GetCreatureById` (0x005D58C0) finds nothing for answers -1,
    /// none (the JZ at 0x0070C985 to `OR EAX,-1` at 0x0070C993).
    #[test]
    fn attack_target_by_id_0x0070c970_answers_none_for_no_object() {
        let (mut w, attacker, _) = attacker_and_foe();
        assert_eq!(attack_target(&w, OBJECT_INVALID), None);
        w.destroy(attacker);
        assert_eq!(attack_target(&w, attacker), None);
    }

    /// 0x0070C970: a living creature's id answers its attack target, the combat data's +4 (`AttackTarget` 0x0070B980, called
    /// at 0x0070C98A).
    #[test]
    fn attack_target_by_id_0x0070c970_answers_a_living_creatures_attack_target() {
        let (w, attacker, foe) = attacker_and_foe();
        assert_eq!(attack_target(&w, attacker), Some(foe));
    }

    /// 0x0070C970: a dead creature answers -1 whatever attack target it last had (`AttackTarget` 0x0070B980).
    #[test]
    fn attack_target_by_id_0x0070c970_answers_none_for_a_dead_creature() {
        let (mut w, attacker, _) = attacker_and_foe();
        w.set_dead_for_test(attacker, true);
        assert_eq!(attack_target(&w, attacker), None);
    }

    /// 0x0070C970: a living creature with no attack target (the combat data's +4 at -1) answers -1.
    #[test]
    fn attack_target_by_id_0x0070c970_answers_none_with_no_attack_target() {
        let (mut w, attacker, _) = attacker_and_foe();
        w.get_mut(attacker).unwrap().creature.attack_target = None;
        assert_eq!(attack_target(&w, attacker), None);
    }

    /// `GameModeExplore::AttackTarget` 0x0070B980: a living creature (slot 0x1D0 answering 0, the JZ at 0x0070B993) answers
    /// its combat data's +4 (0x0070B99C-0x0070B9A2), and none where that holds none.
    #[test]
    fn attack_target_0x0070b980_answers_a_living_creatures_combat_target() {
        let (mut w, attacker, foe) = attacker_and_foe();
        assert_eq!(attack_target(&w, attacker), Some(foe));
        w.get_mut(attacker).unwrap().creature.attack_target = None;
        assert_eq!(attack_target(&w, attacker), None);
    }

    /// 0x0070B980: a dead creature (slot 0x1D0 answering nonzero) answers -1 (`OR EAX,-1` at 0x0070B995) though its combat
    /// data still holds a target, and that target is its answer again once it lives.
    #[test]
    fn attack_target_0x0070b980_answers_none_for_a_dead_creature() {
        let (mut w, attacker, foe) = attacker_and_foe();
        w.set_dead_for_test(attacker, true);
        assert_eq!(attack_target(&w, attacker), None);
        w.set_dead_for_test(attacker, false);
        assert_eq!(attack_target(&w, attacker), Some(foe));
    }

    /// 0x0070B980 tests only the creature asked about: a dead target is still answered, as the combat data holds it.
    #[test]
    fn attack_target_0x0070b980_does_not_judge_the_target() {
        let (mut w, attacker, foe) = attacker_and_foe();
        w.set_dead_for_test(foe, true);
        assert_eq!(attack_target(&w, attacker), Some(foe));
    }
}
