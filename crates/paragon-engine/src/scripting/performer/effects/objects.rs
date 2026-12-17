//! ECS writes to the rules objects while effect clips play.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::animation::looking::LookAtWrites;
use paragon_core::game::combat::CreatureData;
use paragon_core::game::commands::queue::Orders;
use paragon_core::world::resources::SyncRequests;
use paragon_core::world::state::effects_holder::Effects;
use paragon_core::world::state::object::{Object, ObjectType};

/// Rules components written by a pose. Placement calculations borrow the core read view separately.
#[derive(SystemParam)]
pub(in crate::scripting) struct PoseObjects<'w, 's> {
    pub(super) objects: Query<'w, 's, &'static Object>,
    pub(super) effects: Query<'w, 's, &'static mut Effects>,
    pub(super) orders: Query<'w, 's, &'static Orders>,
    pub(super) creatures: Query<'w, 's, &'static mut CreatureData>,
    looks: Query<'w, 's, &'static mut LookAtWrites>,
    pub(super) sync: ResMut<'w, SyncRequests>,
}

impl PoseObjects<'_, '_> {
    pub(super) fn set_paused(&mut self, commands: &mut Commands, holder: Entity, paused: bool) {
        if let Ok(mut creature) = self.creatures.get_mut(holder) {
            creature.animation_paused = paused;
            creature.root_motion.set_paused(paused);
        }
        let write = move |look: &mut LookAtWrites| {
            if paused {
                look.disable();
            } else {
                look.enable();
            }
        };
        if let Ok(mut look) = self.looks.get_mut(holder) {
            write(&mut look);
        } else {
            commands
                .entity(holder)
                .entry::<LookAtWrites>()
                .or_default()
                .and_modify(move |mut look| write(&mut look));
        }
    }

    pub(super) fn take_sync_flags(&mut self, holder: Entity, kind: i32, looping: bool) {
        use paragon_core::game::effects::sync_pair;
        if !self.objects.get(holder).is_ok_and(|o| o.kind == ObjectType::Creature) {
            return;
        }
        let Ok(mut effects) = self.effects.get_mut(holder) else {
            return;
        };
        if let Some(effect) = effects.0.valid_mut().find(|e| e.kind == kind) {
            sync_pair::taken_over_by_its_command(effect, looping);
        }
    }
}
