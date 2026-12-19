//! The character creation's appearance page: the groups and sliders the movie reads (`GUICharGen.AppearanceSliders`),
//! the race and gender index, and the morph sliders' weights (0x007FDD00, 0x007FEBB0, 0x007FE9E0, 0x00808510,
//! 0x00805F20). Moved from the app's ui/appearance.rs (#392), which reads the morph config and composes the head.

mod presets;
mod recipe;
mod sliders;
mod targets;
mod tattoos;
mod view;

pub use presets::{Edit, Lists, PresetHead, entry_of, load_head_preset_by_name, preset};
pub use recipe::{build_morph_recipe, makeup_strength, reset_morph_editor};
pub use sliders::{TATTOO_SLIDER, bearded, command_create_morph_execute, moved, race_gender, sliders};
pub use targets::{
    apply_slider_values, flags, is_weight, read_back, scales, shown, slider_base_of, slider_base_weight, weight,
};
pub use tattoos::{
    DEFAULT_TATTOO, RESET_TATTOO, RESET_TATTOO_INTENSITY, TATTOO_PARAMETERS, TATTOO_TINT_SLOTS, TattooEntry,
    default_tattoo, set_tattoo, set_tattoo_color, set_tattoo_intensity, tattoo_list,
};
pub use view::{AppearanceView, GROUPS, Slider, count, get, groups};

pub use sliders::slider_value_path;

#[cfg(test)]
mod tests;
