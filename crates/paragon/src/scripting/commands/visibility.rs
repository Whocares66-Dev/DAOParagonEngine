//! Update the visibility of drawings from scene, room, and cut state.

use crate::scripting::{objects::Draws, rules};
use bevy::prelude::*;

/// What the scripts made active (SetObjectActive) is drawn, the inactive hidden; what they
/// destroyed (DestroyObject) hidden too (sf-creatures: the entity is kept, only not drawn).
pub(crate) fn show_active(
    In(wanted): In<Vec<(Entity, Visibility)>>,
    mut objects: Query<(&mut Visibility, Option<&mut crate::creature::update_gate::UpdateGate>)>,
) {
    for (entity, wanted) in wanted {
        let Ok((mut visibility, gate)) = objects.get_mut(entity) else {
            continue;
        };
        if *visibility != wanted {
            // `SetVisible(true)` stores the throttle's wake-up value: the next update runs at once (0x006A5200).
            if wanted == Visibility::Inherited
                && let Some(mut gate) = gate
            {
                gate.wake();
            }
            *visibility = wanted;
        }
    }
}

/// [`show_active`]'s reading of the rules: each drawn object's visibility as the world and its room have it now.
pub(crate) fn active_wanted(
    world: &World,
    rooms: Res<crate::world::rooms::RoomVisibility>,
    objects: Query<
        (
            Entity,
            &Visibility,
            Option<&Draws>,
            Has<crate::conversation::cutscene::CutHidden>,
            Has<crate::conversation::line_camera::ShotHidden>,
        ),
        crate::scripting::objects::Drawing,
    >,
) -> Vec<(Entity, Visibility)> {
    if !rules::has_rules(world) {
        return Vec::new();
    }
    let rules = rules::rules(world);
    // Every frame: a cut's ChangeVisibility (CutHidden) comes and goes without the world changing.
    objects
        .iter()
        .filter_map(|(entity, visibility, draws, cut_hidden, shot_hidden)| {
            // A drawing of no object (the walked entity before the hero is made) is out of the scene.
            let object = draws
                .and_then(|d| d.id(world))
                .unwrap_or(paragon_core::scripting::value::OBJECT_INVALID);
            // Out of the scene (the band pass's show distance, or a deactivation, `SetActive` 0x00698CD0 hiding it as
            // the pass does, once its fade is over: `paragon_core::world::objects::scene::drawn`), or hidden by its
            // room, it is not drawn; its scripts and AI run on.
            let wanted = if paragon_core::world::objects::scene::drawn(rules, object)
                && paragon_core::world::creature::room_visibility::shown_in_its_room(rules, &rooms, object)
                && !cut_hidden
                && !shot_hidden
            {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            (*visibility != wanted).then_some((entity, wanted))
        })
        .collect()
}
