use super::ScriptTarget;
use crate::gui::GameMode;
use crate::world::state::object::ObjectType;
use crate::{math::Vec3, world::World};

pub(super) const PLACEABLE_AT: Vec3 = Vec3::new(2.0, 0.0, 0.0);

/// A world with one placeable, which [`super::TARGET_PLACEABLE`] takes and [`super::TARGET_HOSTILE`] does not.
pub(super) fn with_placeable() -> (World, u32) {
    let mut w = World::default();
    let area = w.module();
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    (w, p)
}

/// A script's request of `radius`, as `request_target` records it.
pub(super) fn request_of(radius: f32) -> ScriptTarget {
    let mut aim = crate::input::aim::CursorTarget::default();
    assert!(aim.request_target(
        GameMode::Explore,
        1,
        crate::game::combat::ability::TARGET_GROUND,
        radius,
        1001,
        2,
        String::new()
    ));
    aim.aim().and_then(|a| a.script.clone()).unwrap()
}

/// A world with an area and the controlled creature in it, far from the aims below.
pub(super) fn aimed_world() -> (World, u32, u32) {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let me = w.add(ObjectType::Creature, "me", "me", area, Vec3::new(-50.0, 0.0, 0.0));
    w.party_state_mut().selection.put(&[me]);
    (w, area, me)
}
