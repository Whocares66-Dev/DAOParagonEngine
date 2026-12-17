use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;
use crate::world::state::standing::Standing;

/// Whether an object can be used or selected: SetObjectInteractive (676) off makes it neither, as
/// a placeable's state with no actions does (a door's Dead row), but leaves it drawn (lib-agent-2,
/// SetPlaceableState at 0x0074F9D0). The byte (+0x42C) is 1 as every object is made (`CCObject::CCObject` 0x00699670,
/// `MOV byte ptr [ESI + 0x42c], 0x1` at 0x006999AF) until something clears it; every reader of it reads it here.
pub fn interactive(standing: &Standing) -> bool {
    standing.interaction.interactive
}

/// `CCObject::CanGlow` (0x00695640, the slot 0x19C of a placeable through `CCPlaceable::CanGlow` 0x0074BCF0 and the
/// first test of `CCCreature::CanGlow` 0x006AD200): the shown-in-room byte (+0x23C) set, then the +0x70 holder's slot
/// 0x6C (`CCObject::IsActive` 0x00699FA0, [`Activity::is_active`](crate::world::state::activity::Activity::is_active))
/// true, then the interactive byte (+0x42C, [`interactive`]) set. False for an id naming no object. `shown_in_room` is
/// +0x23C as its owner keeps it:
/// [`ModelState::shown_in_room`](crate::world::state::object::model_state::ModelState::shown_in_room), which a
/// creature's update makes from its room; a placeable's is made by `CCPlaceable::AIUpdate` (0x0074D8C0, through
/// `SetShownInRoom` 0x0074BDC0, [`crate::world::objects::placeables::placeable_ai_update`]) from its rooms' state, set
/// for a state in view or seen before. Its glow asks slot 0x1A4 (in view,
/// [`crate::world::rooms::placeable_room_in_view`]) besides, so only the pad's pending target (0x0070C7D0) can tell the
/// two apart.
pub fn can_glow(world: &World, id: u32, shown_in_room: bool) -> bool {
    shown_in_room
        && world
            .activity(id)
            .is_some_and(crate::world::state::activity::Activity::is_active)
        && world.standing(id).is_some_and(interactive)
}

/// `CCCreature::CanGlow` (0x006AD200), a creature's slot 0x19C: [`can_glow`] (0x00695640) of its own shown-in-room byte
/// (+0x23C, [`ModelState::shown_in_room`](crate::world::state::object::model_state::ModelState::shown_in_room)) first,
/// false where that is. Then a dead one (slot 0x1D0, `CCCreature::IsDead` 0x006A3660, answering 1 at 0x006AD21A) glows
/// when it has a lootable body bag (the tail jump to `CCCreature::HasLootableBodyBag` 0x006AB100,
/// [`crate::game::items::loot::lootable_body_bag`]). A living one glows when it is the controlled creature
/// (`IsControlled` 0x006A7D30), its cached IsHostile byte is set (+0x4E8,
/// [`crate::interface::explore_actions::is_hostile`](crate::gui::explore_actions::is_hostile)), it is in the party (the
/// `isInParty` attribute at +0x4F8, whose value is the byte +0x504 its other readers name, `Attribute<bool>::Get`
/// 0x00838210 reading +0xC; [`crate::game::party::membership::in_party`]), the game mode (`CClientExoApp::GetGameMode`
/// 0x005D5E70) is not combat (the CMP with 1 at 0x006AD27E), or its combat word (`[[+0xC60]]`, the state
/// `combat_state`) is not 0: in combat a creature out of the fight, not hostile and not of the party, does not. The two
/// bytes are read a second time at 0x006AD25F and 0x006AD26A, a set one there answering false; the first reads having
/// found both clear, nothing between them writes either, so that answer is never given.
pub fn creature_can_glow(world: &World, data: &dyn Data, creature: u32) -> bool {
    let (Some(_), Some(model)) = (world.get(creature), world.model_state(creature)) else {
        return false;
    };
    if !can_glow(world, creature, model.shown_in_room) {
        return false;
    }
    if world.creature_dead(creature) {
        return crate::game::items::loot::lootable_body_bag(world, data, creature).is_some();
    }
    creature == crate::game::party::selection::controlled(world.party_state())
        || crate::gui::explore_actions::is_hostile(world, creature)
        || crate::game::party::membership::in_party(world, creature)
        || world.game_mode_controller().mode() != crate::gui::GameMode::Combat
        || world.creature(creature).is_some_and(|c| !c.combat.state().is_out())
}

/// The level `CCObject::UpdateGlow` (0x006965E0) hands the object's slot 0x1B8, which draws it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlowLevel {
    /// 0: not lit (black).
    None,
    /// 1: lit, the object's own colour.
    Lit,
    /// 2: a detected trap.
    Trapped,
}

/// What lights an object at level 1 in `UpdateGlow` (0x0069662B to 0x00696656).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GlowMarks {
    /// The `HighlightObjects` key's byte (0x00C3525C).
    pub key: bool,
    /// The mouse-over byte (+0x42F).
    pub mouse_over: bool,
    /// The drag box's byte (+0x430).
    pub drag_select: bool,
    /// Inside an aimed ability's area (+0x42E).
    pub aimed_area: bool,
}

/// The level decision in [`object_glow_colour`]. [`GlowLevel::None`] unless slot 0x19C (`can_glow`, the object's `CanGlow`) and
/// slot 0x1A4 (`in_view`: a placeable's rooms in view, +0x6E4 == 1, 0x0074CA70; a creature's true) answer true;
/// [`GlowLevel::Trapped`] when slot 0x24's object has its detected-trap word (+0x5EC) set (a placeable is its own,
/// 0x0079AF30; any other's is `Stub::ReturnZero` 0x004137B0, none); else [`GlowLevel::Lit`] with any of `marks`; else
/// none.
pub fn update_glow(
    placeable: Option<&crate::world::objects::placeable::Placeable>,
    can_glow: bool,
    in_view: bool,
    marks: GlowMarks,
) -> GlowLevel {
    if !can_glow || !in_view {
        return GlowLevel::None;
    }
    let trapped = placeable.is_some_and(|p| p.trap_detected() != 0);
    if trapped {
        GlowLevel::Trapped
    } else if marks.key || marks.mouse_over || marks.drag_select || marks.aimed_area {
        GlowLevel::Lit
    } else {
        GlowLevel::None
    }
}

/// Whether `id`'s mouse-over byte (+0x42F) is set while `hovered` is the hover object (0x00C36048, which 0x0070C040
/// hands its slot 0x1B4 with 1, the old one's with 0). `CCObject::SetMouseOver` (0x0069A110) sets the hovered object's
/// own byte; `CCCreature::SetMouseOver` (0x0069FFF0) sets a creature's and passes the same value on to its body bag
/// (+0x790, read by `GetPlaceableById` 0x005D5B40: a placeable still there) where the bag's body-bag flag (+0x600,
/// [`crate::world::objects::placeables::IS_BODY_BAG`]) is set (`CMP dword ptr [EAX + 0x600], 0x0` at 0x006A0019),
/// whether the creature is dead or not and whatever the bag holds.
pub fn set_mouse_over(world: &World, hovered: u32, id: u32) -> bool {
    if hovered == id {
        return true;
    }
    let is_creature = world.get(hovered).is_some_and(|h| h.kind == ObjectType::Creature);
    is_creature
        && crate::game::combat::body_bag::body_bag(world, hovered) == id
        && world.get(id).is_some_and(|b| b.kind == ObjectType::Placeable)
        && world.placeable(id).map_or(0, |h| h.container.is_body_bag) != 0
}

/// Whether `id`'s drag-select byte (+0x430) is set, `marked` being the list `UpdateDragSelect` (0x00712450) last handed
/// `GameModeExplore::SetDragSelectHighlight` (0x0070C900) with 1: it clears the old list (0) before it marks the
/// rebuilt one (0x007125AB-0x007125C5) and clears it at the release and while no drag is on (0x007125CF, 0x00712639),
/// so the caller hands an empty list then. Each id of the list that is a creature (`GetCreatureById`, 0x0070C940; any
/// other id is skipped, 0x0070C947) has its byte written (0x0070C94B); one outside the list is not touched.
pub fn set_drag_select_highlight(world: &World, marked: &[u32], id: u32) -> bool {
    marked.contains(&id) && world.get(id).is_some_and(|o| o.kind == ObjectType::Creature)
}

/// `CCCreature` slot 0x1B8's colour for a hostile creature (`SetGlow::s_glowColorHostile`, 0x00C0220C).
pub const CREATURE_GLOW_HOSTILE: [f32; 3] = [130.0 / 255.0, 40.0 / 255.0, 40.0 / 255.0];

/// `CCCreature` slot 0x1B8's colour for any other creature (`SetGlow::s_glowColorFriendly`, 0x00C02218).
pub const CREATURE_GLOW_FRIENDLY: [f32; 3] = [120.0 / 255.0, 100.0 / 255.0, 50.0 / 255.0];

/// `CCCreature::SetGlow` (0x006A1B80), the creature's slot 0x1B8: the colour its model is given for `level`. Level 0
/// gives `Vector3::Zero` (0x004D4F10), black. Level 1 gives [`CREATURE_GLOW_HOSTILE`] when the byte at +0x4E8 is set
/// (`Stub::GetByte_0xC` at 0x006A1BA9, `hostile`), else [`CREATURE_GLOW_FRIENDLY`]. Any other level returns at
/// 0x006A1BA1 with no colour set (`None`). A creature never gets level 2, because its slot 0x24 is `Stub::ReturnZero`
/// ([`update_glow`]).
pub fn set_glow(level: GlowLevel, hostile: bool) -> Option<[f32; 3]> {
    match level {
        GlowLevel::None => Some([0.0; 3]),
        GlowLevel::Lit if hostile => Some(CREATURE_GLOW_HOSTILE),
        GlowLevel::Lit => Some(CREATURE_GLOW_FRIENDLY),
        GlowLevel::Trapped => None,
    }
}

/// `CCPlaceable` slot 0x1B8's colour at level 1 (`SetGlow::s_glowColorMode1`, 0x00C0CBCC).
pub use paragon_types::PLACEABLE_GLOW_LIT;

/// `CCPlaceable` slot 0x1B8's colour at level 2, a detected trap (`SetGlow::s_glowColorMode2`, 0x00C0CBD8).
pub const PLACEABLE_GLOW_TRAPPED: [f32; 3] = [130.0 / 255.0, 40.0 / 255.0, 40.0 / 255.0];

/// `CCPlaceable::SetGlow` (0x0074BD00), the placeable's slot 0x1B8: the colour its model (+0x70's slot 0x60,
/// `GetAnimation`; with none nothing is set, as a placeable with no meshes here) is given through its slot 0x24 for
/// `level`. Level 0 gives `Vector3::Zero` (0x004D4F10), black; 1 [`PLACEABLE_GLOW_LIT`]; 2 [`PLACEABLE_GLOW_TRAPPED`].
/// The tint's alpha argument is 0 each time (`PUSH 0x0`); the model keeps the object's own alpha.
pub fn placeable_set_glow(level: GlowLevel) -> [f32; 3] {
    match level {
        GlowLevel::None => [0.0; 3],
        GlowLevel::Lit => PLACEABLE_GLOW_LIT,
        GlowLevel::Trapped => PLACEABLE_GLOW_TRAPPED,
    }
}

/// `CCObject::UpdateGlow` (0x006965E0) of an object, as the colour its slot 0x1B8 gives (black for none), from the
/// explore mode's marks: `key` the `HighlightObjects` key's byte (0x00C3525C), `hover` the hovered object (its
/// mouse-over byte +0x42F, and a hovered creature's body bag's, 0x0069FFF0), `drag` the box's members (+0x430,
/// 0x0070C900) and `aimed` the aimed area's (+0x42E). A placeable: slot 0x19C (`CCObject::CanGlow` 0x00695640) and slot
/// 0x1A4, its rooms in view (0x0074CA70), its colour by `placeable_set_glow` (0x0074BD00). A creature: slot 0x19C
/// (`CCCreature::CanGlow` 0x006AD200, `data` its state controllers), slot 0x1A4 true, its colour by `set_glow`
/// (0x006A1B80) over its cached hostility (+0x4E8). Any other kind: black.
pub fn object_glow_colour(
    world: &World,
    data: &dyn Data,
    (key, hover, drag, aimed): (bool, Option<u32>, &[u32], &[u32]),
    id: u32,
) -> [f32; 3] {
    let Some(o) = world.get(id) else { return [0.0; 3] };
    let (placeable, eligible, in_view) = match o.kind {
        ObjectType::Placeable => {
            let p = world.placeable(id);
            let shown = world.model_state(id).is_some_and(|m| m.shown_in_room);
            (
                p,
                can_glow(world, id, shown),
                crate::world::rooms::placeable_room_in_view(p),
            )
        }
        ObjectType::Creature => (None, creature_can_glow(world, data, id), true),
        _ => return [0.0; 3],
    };
    let marks = GlowMarks {
        key,
        mouse_over: hover.is_some_and(|h| set_mouse_over(world, h, id)),
        drag_select: set_drag_select_highlight(world, drag, id),
        aimed_area: aimed.contains(&id),
    };
    let level = update_glow(placeable, eligible, in_view, marks);
    if o.kind == ObjectType::Placeable {
        placeable_set_glow(level)
    } else {
        set_glow(level, crate::gui::explore_actions::is_hostile(world, id)).unwrap_or([0.0; 3])
    }
}
