//! `PartyPickerEntry`: the party picker's rows and their tints.

use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// One row of the party picker's list (`PartyPickerEntry`, 0xE4 bytes): the creature (-1 for an empty seat), its tag,
/// its follower state (the hero's 7, an empty seat's 0).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickerEntry {
    pub creature: u32,
    pub tag: String,
    pub state: i32,
}

/// The party picker's list (`CCParty::BuildPartyPickerList` 0x00638580): the hero first (state 7, LOCKED_ACTIVE), then
/// for each tag the module's picker table names, in its order, the entry of every pool member whose tag it is with that
/// member's follower state, or, if no pool member has it, an empty seat (creature -1, state 0). The table's tags (the
/// module's `PartyPicker` table, column 2) are the caller's. The hero and each pool member count only as creatures (the
/// hero by `GetCreatureById`, a member by `GetObjectById(id)->GetCreature()`).
pub fn party_picker_entries(world: &World, tags: &[String]) -> Vec<PickerEntry> {
    let creature = |o: u32| world.get(o).filter(|c| c.kind == ObjectType::Creature);
    let mut entries = Vec::new();
    let hero = world.hero();
    if let Some(h) = creature(hero) {
        entries.push(PickerEntry {
            creature: hero,
            tag: h.tag.clone(),
            state: crate::game::party::membership::LOCKED_ACTIVE,
        });
    }
    let pool = crate::game::party::membership::pool(world);
    for tag in tags {
        let mut found = false;
        for &o in &pool {
            if let Some(c) = creature(o).filter(|c| c.tag == *tag) {
                found = true;
                entries.push(PickerEntry {
                    creature: o,
                    tag: c.tag.clone(),
                    state: crate::game::party::membership::follower_state(world, o),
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

/// The colour `PartyPickerEntry::RefreshTint` (0x00765830) and `GameModePartyPicker::RedrawMouseOverTint` (0x007658E0,
/// for an entry in state 3 or 5) tint an entry with: the three floats at 0x00C374B0, which nothing writes (black).
pub(crate) const PICKER_TINT_COLOUR: [f32; 3] = [0.0; 3];

/// The warm-gold highlight colour `GameModePartyPicker::RedrawMouseOverTint` (0x007658E0) applies to a hovered entry
/// whose state is neither `UNAVAILABLE` (3) nor `SUSPENDED` (5): the three floats at 0x00C3759C..0x00C375A4,
/// initialised by 0x00AD29E0 from 0x00C02218..0x00C02220 (`[120/255, 100/255, 50/255]`). Because character and static
/// shaders divide colour by `(1 - tint.rgb)`, this brightens the hovered figure with a warm golden glow.
pub const PICKER_MOUSE_OVER_TINT_COLOUR: [f32; 3] = [120.0 / 255.0, 100.0 / 255.0, 50.0 / 255.0];

/// `PartyPickerEntry::SetTint` (0x00765470): the entry's clone's model (its slot +0x60) is given the colour, unforced
/// (slot +0x24 with 0: `AnimBaseWield::SetTintColor` 0x00A67010 hands it to the two wielded models, then
/// `AnimBase::SetTintColor` 0x00A5D730 to the body), then the alpha `amount` (slot +0x28:
/// `AnimBaseWield::SetColorAlpha` 0x00A67080 to the wielded models, then `AnimBase::SetColorAlpha` 0x00A5D780 to the
/// body). So every mesh node of the body and the weapons (`ApplyTintColor` 0x005452C0) holds `rgb` and `amount`. `held`
/// is a model's tint before; the four floats applied after are returned.
pub fn set_tint(held: &mut crate::rendering::scene_object::ObjectTint, rgb: [f32; 3], amount: f32) -> [f32; 4] {
    held.anim_base_set_tint_color(rgb);
    held.set_tint_alpha(amount)
}

/// The tint amount an unavailable picker entry is given (the float 0.85 at 0x00C0D700).
pub const PICKER_UNAVAILABLE_TINT: f32 = 0.85;

/// `PartyPickerEntry::RefreshTint` (0x00765830): an entry in state 3 (UNAVAILABLE) is tinted
/// [`PICKER_UNAVAILABLE_TINT`], any other (state 1 by its own test, 0x00765839) 0, both with [`PICKER_TINT_COLOUR`],
/// through [`set_tint`] (`PartyPickerEntry::SetTint` 0x00765470). `held` is a model's tint before; the four floats
/// applied after are returned.
pub fn refresh_tint(held: &mut crate::rendering::scene_object::ObjectTint, state: i32) -> [f32; 4] {
    let amount = if state == crate::game::party::membership::UNAVAILABLE {
        PICKER_UNAVAILABLE_TINT
    } else {
        0.0
    };
    set_tint(held, PICKER_TINT_COLOUR, amount)
}

/// `GameModePartyPicker::RedrawMouseOverTint` (0x007658E0): a hovered entry in state 3 (`UNAVAILABLE`) or 5
/// (`SUSPENDED`) is cleared to [`PICKER_TINT_COLOUR`] with alpha 0 (removing the 0.85 unavailable dim); any other state
/// (`ACTIVE`, `AVAILABLE`, `LOCKED_ACTIVE`, etc.) is highlighted with [`PICKER_MOUSE_OVER_TINT_COLOUR`] at alpha 0,
/// through [`set_tint`] (`PartyPickerEntry::SetTint` 0x00765470).
pub fn redraw_mouse_over_tint(held: &mut crate::rendering::scene_object::ObjectTint, state: i32) -> [f32; 4] {
    use crate::game::party::membership::{SUSPENDED, UNAVAILABLE};

    let rgb = if matches!(state, UNAVAILABLE | SUSPENDED) {
        PICKER_TINT_COLOUR
    } else {
        PICKER_MOUSE_OVER_TINT_COLOUR
    };
    set_tint(held, rgb, 0.0)
}
