use crate::input::modes::{InputModes, Slot};
use crate::input::tables::Group;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// `GameMode::UpdateInputContext` (0x00694730), the cursor's group in every mode but explore and combat: with the
/// pointer over the interface (its slot 0x11C, the CALL at 0x00694766) `CursorOverGUI` is activated in the cursor's
/// slot (0x0069479B), else deactivated from it (0x006947D0), so a cursor group the explore mode left stays.
pub fn update_input_context(modes: &mut InputModes, over_gui: bool) {
    if over_gui {
        modes.activate(Slot::Cursor, Group::CursorOverGUI);
    } else {
        modes.deactivate(Slot::Cursor, Group::CursorOverGUI);
    }
}

/// What the explore mode's cursor context is chosen from, each frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ExploreCursor {
    /// The camera's look latched (the explore camera controller's +0x10 is 1, 0x0071015D).
    pub look: bool,
    /// A drag-select box up (`s_dragSelecting` 0x00C35E75).
    pub dragging: bool,
    /// The pointer over the interface (its slot 0x11C).
    pub over_gui: bool,
    /// The cursor object (+0xCC), a portrait's creature among them; one with no object counts as none
    /// (`GetObjectById`).
    pub object: Option<u32>,
    /// The pick's record there (+0xD0, which `UpdateCursor` 0x0070F270 keeps for ground alone) and its walkable byte
    /// set (+0xD4).
    pub walkable_ground: bool,
    /// While an ability is aimed (`g_abilityTargeting`): `AimRecordValid`'s answer for the pick's record (+0xD0,
    /// 0x0070F030) and the aim's target type (`GetAimTargetType` 0x0070ABE0).
    pub aim: Option<(bool, i32)>,
}

/// The cursor's group and whether `s_movePressed` (0x00C35E77) is cleared this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CursorContext {
    pub group: Group,
    pub disarm: bool,
}

/// Whether a creature under the cursor makes the party's group (`CursorOverPartyMember`, or `CursorOverPortrait` over
/// the interface) in [`explore_update_input_context`] (0x00710120): the controlled creature, dead or alive, else a
/// living one in the party (`IsInParty` 0x00631830). Only these contexts bind `SelectPartyMemberUnderCursorMessage`
/// (0x0070C0B0).
pub fn is_cursor_party_member(w: &World, id: u32) -> bool {
    matches!(creature_status(w, id), CreatureStatus::PartyMember)
}

enum CreatureStatus {
    PartyMember,
    Dead,
    Other,
}

fn creature_status(w: &World, id: u32) -> CreatureStatus {
    if id == crate::game::party::selection::controlled(w.party_state()) {
        CreatureStatus::PartyMember
    } else if w.creature_dead(id) {
        CreatureStatus::Dead
    } else if crate::game::party::membership::in_party(w, id) {
        CreatureStatus::PartyMember
    } else {
        CreatureStatus::Other
    }
}

/// `GameModeExplore::UpdateInputContext` (0x00710120), the combat mode's too: the cursor's group, the first that holds
/// of
///
/// - the camera's look, `CursorLookMode`, and a box dragged, `DragSelectMode`: both clear the pre-move byte and end
///   there (0x0071016C, 0x007101CC, the JMPs to 0x007108EB);
/// - the interface with no cursor object: `TargetingModeOverGUI` while aiming, else `CursorOverGUI` (0x0071025B);
/// - the aim: `TargetingModeOverValidTarget` where `AimRecordValid` takes the pick's record or `ValidTarget` the cursor
///   object (0x00710312, 0x00710329; no object is refused, 0x0070D557), else `TargetingModeOverInvalidTarget`;
/// - no object: `CursorOverStaticGeometry` over walkable ground, else `CursorOverNull` (0x0071082F);
/// - a creature (type 6): the controlled one, then a living party member (`IsInParty` 0x00631830), `CursorOverPortrait`
///   over the interface else `CursorOverPartyMember`; any other dead one (slot 0x1D0) `CursorOverUsableObject`; a
///   hostile one (its cached IsHostile attribute, +0x4E8, read at 0x007105C0 and 0x00710621: the byte the group's
///   change and the hostility refresh write, not a hostility worked out now) `CursorOverHostileNPC`, else
///   `CursorOverFriendlyNPC`;
/// - a placeable (type 10): `CursorOverUsableObject` with its interactive byte (+0x42C, which the object's constructor
///   makes 1 at 0x006999AF until a template or a script changes it), else `CursorOverNull`; any other object
///   `CursorOverNull`.
///
/// An aim clears the byte (0x00710228), and every choice but the first two clears it unless the ground is walkable
/// (0x007108D2-0x007108E4). The byte is never set here.
pub fn explore_update_input_context(w: &World, c: &ExploreCursor) -> CursorContext {
    if c.look || c.dragging {
        let group = if c.look {
            Group::CursorLookMode
        } else {
            Group::DragSelectMode
        };
        return CursorContext { group, disarm: true };
    }
    let object = c.object.and_then(|id| w.get(id).map(|o| (id, o.kind)));
    let group = if c.over_gui && object.is_none() {
        if c.aim.is_some() {
            Group::TargetingModeOverGUI
        } else {
            Group::CursorOverGUI
        }
    } else if let Some((record_valid, target_type)) = c.aim {
        let valid = record_valid
            || object.is_some_and(|(id, _)| crate::gui::explore_targeting::valid_target(w, id, target_type));
        if valid {
            Group::TargetingModeOverValidTarget
        } else {
            Group::TargetingModeOverInvalidTarget
        }
    } else {
        match object {
            None if c.walkable_ground => Group::CursorOverStaticGeometry,
            None => Group::CursorOverNull,
            Some((id, ObjectType::Creature)) => match creature_status(w, id) {
                CreatureStatus::PartyMember if c.over_gui => Group::CursorOverPortrait,
                CreatureStatus::PartyMember => Group::CursorOverPartyMember,
                CreatureStatus::Dead => Group::CursorOverUsableObject,
                CreatureStatus::Other if crate::gui::explore_actions::is_hostile(w, id) => Group::CursorOverHostileNPC,
                CreatureStatus::Other => Group::CursorOverFriendlyNPC,
            },
            Some((id, ObjectType::Placeable)) => {
                if w.standing(id).is_some_and(crate::world::interact::interactive) {
                    Group::CursorOverUsableObject
                } else {
                    Group::CursorOverNull
                }
            }
            Some(_) => Group::CursorOverNull,
        }
    };
    CursorContext {
        group,
        disarm: c.aim.is_some() || !c.walkable_ground,
    }
}

#[cfg(test)]
mod tests;
