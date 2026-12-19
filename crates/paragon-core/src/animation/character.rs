//! What is pure in resolving a character's looks (issue #392; creature/character.rs is the side that reads the
//! install): which slots a conversation's cut keeps on, head parts, model kind, tints, and weapon offsets.

mod equipment;
mod head;
mod model;
mod tint;
mod weapons;

pub use equipment::{
    APPEARANCE_SLOTS, CLEARED_HERALDRY, CLEARED_MATERIAL, NO_BASE_ITEM, NO_SLOT, NO_SLOT_MATERIAL, NO_VARIATION,
    SlotLooks, UNSET_HERALDRY, UNSET_MATERIAL, body_tint_with_items, cut_keeps, mask_to_slot, slot_of_inventory_slot,
    wears_otherwise,
};
pub use head::{
    BODY_MESH_NODE, HEAD_PART_NAMES, HELMET_NODE, HeadPartsSetup, HeadTintFiles, apply_head_morph, is_stump,
    on_decapitate_event, setup_head_parts, update_head_part_visibility,
};
pub use model::{
    MODEL_KIND_H, MODEL_KIND_P, MODEL_KIND_S, MODEL_KIND_W, UNIT_ANIMATION_SCALE, UNSAVED_MORPH_NAME,
    build_appearance_model_takes_head, build_appearance_model_takes_player_morph, clip_translation_scale,
    get_model_kind, hero_head_morph, model_kind_of_row, model_scale, saved_morph_name, set_morph_name,
};
pub use tint::{
    CHEST_NODES, FACIAL_HAIR_SLOTS, MATERIAL_TYPES, TATTOO_TINT_LABELS, TINT_BLOCK_DEFAULT, TINT_BLOCK_DEFAULT_COLOUR,
    TINT_MASK_SKIN_LABELS, TINT_OVERRIDE, TintColours, apply_facial_hair_color, apply_tattoo_tint_parameters,
    copy_other_colors, copy_skin_color, copy_tint_block_to_tint_mask_colors, load_material_type_tint, load_slot_tints,
    load_tint_override, takes_morph_skin, tint_mask_colour_nodes, tinted_node,
};
pub use weapons::{
    FEMALE_WEAPON_OFFSET, HERALDRY, NO_CHEST_WEAPON_OFFSET, WEAPON_OFFSET_SCALED_GENDER, WEAPON_PUSH_TOLERANCE,
    apply_heraldry, attach_weapon_to_node, weapon_offset,
};

#[cfg(test)]
mod tests;
