use super::*;
use crate::gui::panels::map::{clamp_to_map_radius, creatures::MINIMAP_RADIUS};
use crate::world::World;

/// The message sent through the world's own script machine.
fn message(text: &str, t: &mut Tree, world: &mut World, log: &mut Vec<String>) -> bool {
    message_with(text, t, &mut crate::scripting::delivery::functions(world).game, log)
}

/// 0x0067A374-0x0067A379: the message's float becomes the area's minimap scale (+0x574), replacing the last one,
/// and (`MOV AL,1` at 0x0067A377) the message is always reported as handled.
#[test]
fn the_scale_message_stores_its_float_replacing_the_last() {
    let (mut t, mut w, mut log) = (Tree::default(), World::default(), Vec::new());
    assert!(message("Area.OnMinimapScaleChanged 2.5", &mut t, &mut w, &mut log));
    assert_eq!(t.minimap_scale, 2.5);
    assert!(message("Area.OnMinimapScaleChanged 0.75", &mut t, &mut w, &mut log));
    assert_eq!(t.minimap_scale, 0.75);
}

/// The stored scale multiplies a creature's distance from the centre before the minimap's rim test: 50 map pixels
/// is inside at a scale of 1 and past the rim (73 + 5) at a scale of 2.
#[test]
fn the_stored_scale_decides_the_minimap_rim() {
    let (mut t, mut w, mut log) = (Tree::default(), World::default(), Vec::new());
    message("Area.OnMinimapScaleChanged 1", &mut t, &mut w, &mut log);
    assert!(clamp_to_map_radius((50.0, 0.0), (0.0, 0.0), t.minimap_scale, MINIMAP_RADIUS).1);
    message("Area.OnMinimapScaleChanged 2", &mut t, &mut w, &mut log);
    assert!(!clamp_to_map_radius((50.0, 0.0), (0.0, 0.0), t.minimap_scale, MINIMAP_RADIUS).1);
}
