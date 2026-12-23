//! A character's models from its template, by core's resolver (DAOLib #161, lib-agent:
//! `character::Resolve`, through the shim's `paragon_assets::Resolved`): the appearance's row of
//! apr_base, each equipped item's model through bitm_base's variation worksheets by its inventory
//! slot, the bare body where a slot is empty (naked_variation), what the chest leaves to the other
//! slots, the helmet and what it hides of the head, the neck, and the weapons with the nodes they
//! hang from and the back's push (DAOLib dev/CHARACTERS.md). This was Paragon's own stopgap reading
//! of the same until core read it. The head's own models are its morph's (the template's
//! HeadMorph), filtered here by what the helmet leaves.

use paragon_assets::Morph;
use paragon_core::rendering::model_node::LodUndrawn;

mod assemble;
mod look;
mod morph;
#[cfg(test)]
mod tests;

pub use assemble::{assemble, assemble_look, assemble_weapons, has_template, lod_file};
pub use look::{
    hero_look, hero_look_from_parts, saved_look, slot_heraldry, template_look, visual_equipped, worn_in_cut,
    worn_items, worn_items_from_parts, worn_items_with_looks,
};
pub use morph::HeroMorphs;

/// What a character is drawn with.
#[derive(Debug, Default)]
pub struct CharacterParts {
    /// Its row of apr_base: its speeds and animation sets.
    pub appearance: Option<i32>,
    /// 1 male, 2 female, 3 other: which of its animation trees it takes.
    pub gender: i32,
    /// The model whose bones drive the rest: the chest part for an assembled character, the whole
    /// model for a monster.
    pub skeleton: Option<String>,
    /// The other parts (gloves, boots, the helmet, the neck), skinned to the skeleton's bones by
    /// name.
    pub pieces: Vec<String>,
    /// Base items for the animation trees, in main and off hand order.
    pub hand_bases: [Option<i32>; 2],
    /// Weapons and shields: each model, and where it hangs sheathed and is held drawn.
    pub weapons: Vec<WeaponPart>,
    /// The head's morph: its parts' models (those the helmet leaves) and vertices.
    pub head: Option<Morph>,
    /// The face model a full-face helmet leaves off the figure, whose crust hooks visual effects still attach to
    /// ([`HiddenFaceHook`](crate::creature::model_parts::HiddenFaceHook), an improvement over the exe).
    pub hidden_face: Option<String>,
    /// The tint files `CAppearance::SetupHeadParts` (0x006BFCD0) reads, from the template's rows of the tint tables
    /// (core's Character::tints, DAOLib #172): the skin's, the hair's, the eyes', the tattoo's, the tattoo mask, the
    /// body's and the body tint mask; empty for none.
    pub head_tints: [String; 7],
    /// The body's and helmet's items' own tints by model: their material's row of materialtypes (lib-agent-2, from the
    /// exe: the item's MaterialType), its TintFile, or the item's tint override's where it has one. A weapon carries
    /// its own ([`WeaponPart::tint`]). The third is the appearance slot whose tint block it is (0 chest, 1 gloves, 2
    /// boots, 5 helmet), which names the one mesh of the model it tints
    /// (`paragon_core::animation::character::tinted_node`). A whole body has none: its body tint is its `mesh1` node's
    /// (`head_tints`).
    pub tints: Vec<(String, String, Option<usize>)>,
    /// The model names its holder draws nothing for at a level of detail (`AnimBase` +0x168, four lists by level,
    /// each 0x10 apart): [`LodUndrawn::add_lod_model_name`] fills them, [`lod_file`] asks them.
    pub lod_undrawn: LodUndrawn,
}

/// A weapon or shield and its two places: the node it hangs from sheathed and the one it is held
/// by drawn (weaponparts: Prop10 on the back, Prop01 in the hand).
#[derive(Clone, Debug)]
pub struct WeaponPart {
    pub model: String,
    pub sheathed: String,
    pub drawn: String,
    pub sheathed_offset: f32,
    pub drawn_offset: f32,
    /// The appearance slot: 3 the main hand, 4 the off hand.
    pub slot: i32,
    /// Its tint file, as a body part's: its slot's (EquipWeaponModel 0x006A6940, through LoadSlotTints).
    pub tint: Option<String>,
    /// The heraldry's texture on it: the HeraldryFile of its item's heraldry row, none for a row with none, which
    /// leaves the material's own (core's `apply_heraldry`, ApplyHeraldry 0x006A1290; the map set by 0x00A675D0 on a
    /// weapon's every material).
    pub heraldry: Option<String>,
    /// Its item's `.uti` name in lower case, without its extension, which the item's own PBR maps are named after;
    /// empty for one made without a template.
    pub item: String,
}
