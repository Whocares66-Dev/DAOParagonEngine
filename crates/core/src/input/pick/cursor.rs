use super::selection::Picked;

/// `GameModeExplore::UpdateCursor` (0x0070F270): what is under the cursor after a pick, built anew each time (+0xCC to
/// -1, +0xD0 and +0xD4 to 0 at 0x0070F287-0x0070F29B). A portrait's creature (`GUITargetedPlayer`, neither 0 nor -1:
/// [`crate::gui::system::targeted_player`]) is the object whatever the pick met (0x0070F2A7-0x0070F2C0). Otherwise an
/// object the pick took is the object (kind 2, 0x0070F2B7). Ground the pick took (kind 1, 0x0070F2C8) is kept, with
/// `GameModeExplore::CanMoveTo`'s (0x0070C840) answer for it as its walkable byte (+0xD4, 0x0070F2DB), not the record's
/// own; `can_move_to` gets the point and the record's byte. Nothing picked is nothing.
pub fn update_cursor(
    targeted_player: Option<u32>,
    picked: Picked,
    can_move_to: impl FnOnce([f32; 3], bool) -> bool,
) -> Picked {
    if let Some(id) = targeted_player {
        return Picked::Object(id);
    }
    match picked {
        Picked::Ground { walkable, at } => Picked::Ground {
            walkable: can_move_to(at, walkable),
            at,
        },
        other => other,
    }
}

/// `GameModeExplore::UpdateHighlightedObject` (0x0070D6E0), after each pick (0x00713071, right on `UpdateCursor`):
/// where the object last highlighted (+0x6F0) and the cursor object (+0xCC), each as `GetObjectById` (0x005D5BE0) finds
/// it, are not the same, the old one is given `SetHighlighted(0)` (slot 0x1AC) and +0x6F0 set to -1, then the new one
/// `SetHighlighted(1)` and +0x6F0 its id. Neither found, nothing is done: +0x6F0 keeps the id of one since gone.
pub fn update_highlighted_object(world: &mut crate::world::World, cursor: Option<u32>) {
    let old = world.interface().highlighted_object;
    if old == cursor {
        return;
    }
    if let Some(old) = old.filter(|&id| world.get(id).is_some()) {
        set_highlighted(world, old, false);
        world.interface_mut().highlighted_object = None;
    }
    if let Some(new) = cursor.filter(|&id| world.get(id).is_some()) {
        set_highlighted(world, new, true);
        world.interface_mut().highlighted_object = Some(new);
    }
}

/// Slot 0x1AC: `CCObject::SetHighlighted` (0x00694E10) writes the object's byte (+0x42D); a creature's
/// (`CCCreature::SetHighlighted` 0x0069FFB0) also gives the same to its recorded body bag (+0x790) where
/// `GetPlaceableById` (0x005D5B40) finds it and it is still a body bag (+0x600, 0x0069FFD4).
fn set_highlighted(world: &mut crate::world::World, id: u32, on: bool) {
    let Some(m) = world.model_state_mut(id) else { return };
    m.highlighted = on;
    let Some(c) = world
        .get(id)
        .filter(|o| o.kind == crate::world::state::object::ObjectType::Creature)
        .and_then(|_| world.creature(id))
    else {
        return;
    };
    let bag = crate::game::combat::body_bag::recorded_body_bag(c);
    let is_bag = world
        .get(bag)
        .is_some_and(|b| b.kind == crate::world::state::object::ObjectType::Placeable)
        && world.placeable(bag).map_or(0, |h| h.container.is_body_bag) != 0;
    if is_bag && let Some(b) = world.model_state_mut(bag) {
        b.highlighted = on;
    }
}

#[cfg(test)]
mod tests;
