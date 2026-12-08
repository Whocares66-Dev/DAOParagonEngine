//! Update the visibility of drawings from scene, room, and cut state.

use crate::scripting::objects::Draws;
use bevy::prelude::*;
use paragon_core::game::{combat::CreatureData, party::PartyData};
use paragon_core::world::state::object::{Object, ObjectType, model_state::ModelState};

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
    party: Option<Res<PartyData>>,
    scene: Query<(&Object, &ModelState, Option<&CreatureData>)>,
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
    let Some(party) = party else { return Vec::new() };
    let script = paragon_core::world::World::from_ecs(world);
    // Every frame: a cut's ChangeVisibility (CutHidden) comes and goes without the world changing.
    objects
        .iter()
        .filter_map(|(entity, visibility, draws, cut_hidden, shot_hidden)| {
            let drawn = draws
                .and_then(|draws| scene.get(draws.0).ok())
                .is_some_and(|(object, model, creature)| {
                    let in_room = match object.kind {
                        ObjectType::Creature => {
                            model.shown_in_room
                                && (party.membership.active().contains(&object.id)
                                    || creature.is_none_or(|c| c.concealment.stealth_mode == 0))
                        }
                        ObjectType::Placeable => model.shown_in_room,
                        _ => !rooms.hidden.contains(&object.id),
                    };
                    paragon_core::world::objects::scene::drawn(script, object.id) && in_room
                });
            let wanted = if drawn && !cut_hidden && !shot_hidden {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            (*visibility != wanted).then_some((entity, wanted))
        })
        .collect()
}
