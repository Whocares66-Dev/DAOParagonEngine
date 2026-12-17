//! Using the world's rules as plain data (issue #392), moved out of the app's world/interact.rs: whether an object can
//! be used, the use order a click or E gives, and a trigger's outline test. Positions are the game's x and y.

mod geometry;
mod highlight;
mod hover;
mod orders;

pub use geometry::{contains_point, point_in_polygon_2d};
pub use highlight::{
    CREATURE_GLOW_FRIENDLY, CREATURE_GLOW_HOSTILE, GlowLevel, GlowMarks, PLACEABLE_GLOW_LIT, PLACEABLE_GLOW_TRAPPED,
    can_glow, creature_can_glow, interactive, object_glow_colour, placeable_set_glow, set_drag_select_highlight,
    set_glow, set_mouse_over, update_glow,
};
pub use hover::update_hover_object;
pub use orders::use_order;

#[cfg(test)]
mod tests;
