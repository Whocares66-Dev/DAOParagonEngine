//! Keep movement indicator area slots synchronized with the rules.
use crate::scripting::rules::{RulesReplaced, rules};
use bevy::ecs::{entity_disabling::Disabled, query::Allow};
use bevy::prelude::*;
use paragon_core::game::move_marker::destinations;
use paragon_core::gui::GameMode;
use paragon_core::math::Vec3 as Position;
use paragon_core::world::state::object_table::Objects;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Slot {
    pub(super) serial: u32,
    pub(super) at: Position,
}

/// CCCreature +0xA14. Keep the storage on the object even between move orders.
#[derive(Component)]
#[component(storage = "SparseSet")]
pub(crate) struct MoveReservation(Option<Slot>);

/// Host serials survive rules replacement. Only occupied slots enter the planner's ordered snapshot.
#[derive(Resource, Default)]
pub(crate) struct MoveMarkers {
    next: u32,
    occupied: Vec<(Entity, Slot)>,
}

impl MoveMarkers {
    pub(super) fn held(&self) -> impl Iterator<Item = (Entity, Slot)> + '_ {
        self.occupied.iter().copied()
    }
}

/// Read eligibility over the rules before borrowing presentation state. The previous snapshot also
/// finds owners that have left the selection, including a rekeyed creature under its original entity.
pub(crate) fn update_move_markers(
    mut access: ParamSet<(
        &World,
        (ResMut<MoveMarkers>, Query<&mut MoveReservation, Allow<Disabled>>),
    )>,
    mut switches: MessageReader<StateTransitionEvent<GameMode>>,
    replaced: Res<RulesReplaced>,
    mut commands: Commands,
    mut targets: Local<Vec<(u32, Entity, Position)>>,
    mut occupied: Local<Vec<(Entity, Slot)>>,
) {
    let world = access.p0();
    let objects = world.resource::<Objects>();
    targets.clear();
    targets.extend(destinations(rules(world)).filter_map(|(id, at)| Some((id, objects.entity(id)?, at))));
    targets.sort_unstable_by_key(|t| t.0);
    targets.dedup_by_key(|t| t.0);

    // RemoveMembersAreaEntries on every dialogue/cut entry, including consecutive cuts.
    // Consume the entire batch before reserving again in this same update.
    let release = switches
        .read()
        .filter(|s| s.entered.is_some_and(GameMode::releases_party_area_slots))
        .count()
        != 0
        || replaced.is_changed();
    let (mut markers, mut reservations) = access.p1();
    for (entity, _) in markers.held() {
        if (release || !targets.iter().any(|t| t.1 == entity))
            && let Ok(mut reservation) = reservations.get_mut(entity)
        {
            reservation.0 = None;
        }
    }
    occupied.clear();
    for &(_, entity, at) in &*targets {
        let reservation = reservations.get_mut(entity).ok();
        let slot = match reservation.as_ref().and_then(|r| r.0) {
            Some(slot) if slot.at == at => slot,
            _ => {
                markers.next += 1;
                let slot = Slot {
                    serial: markers.next,
                    at,
                };
                if let Some(mut reservation) = reservation {
                    reservation.0 = Some(slot);
                } else {
                    commands.entity(entity).insert(MoveReservation(Some(slot)));
                }
                slot
            }
        };
        occupied.push((entity, slot));
    }
    if *occupied != markers.occupied {
        std::mem::swap(&mut markers.occupied, &mut occupied);
    }
}
