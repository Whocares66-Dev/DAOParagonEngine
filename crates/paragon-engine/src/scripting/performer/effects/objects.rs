//! ECS writes to the rules objects while effect clips play.

use crate::scripting::ScriptTrace;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::animation::looking::LookAtWrites;
use paragon_core::animation::sync_align::{SyncAlign, SyncRequest};
use paragon_core::game::combat::CreatureData;
use paragon_core::game::commands::queue::Orders;
use paragon_core::game::effects::animation::{effect_command_running, has_pose_effect};
use paragon_core::world::resources::{EventQueue, SyncRequests};
use paragon_core::world::state::effects_holder::Effects;
use paragon_core::world::state::object::{Object, ObjectType};
use paragon_core::world::state::object_table::Objects;

/// Rules components written by a pose. Placement calculations borrow the core read view separately.
#[derive(SystemParam)]
pub(in crate::scripting) struct PoseObjects<'w, 's> {
    pub(super) objects: Query<'w, 's, &'static Object>,
    pub(super) effects: Query<'w, 's, &'static mut Effects>,
    pub(super) orders: Query<'w, 's, (Entity, &'static Object, &'static mut Orders)>,
    pub(super) creatures: Query<'w, 's, &'static mut CreatureData>,
    looks: Query<'w, 's, &'static mut LookAtWrites>,
    items: Query<'w, 's, &'static mut paragon_core::game::items::ItemData>,
    pub(super) align: Query<'w, 's, &'static mut SyncAlign>,
    pub(super) sync: ResMut<'w, SyncRequests>,
    events: ResMut<'w, EventQueue>,
    pub(super) trace: Option<ResMut<'w, ScriptTrace>>,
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

    pub(super) fn shows_effect(&self, holder: Entity) -> bool {
        self.effects
            .get(holder)
            .is_ok_and(|effects| has_pose_effect(&effects.0))
    }

    // Successful completion releases sub-action 51. The next command step still owns EndShared and its event.
    pub(super) fn end_effect(&mut self, holder: Entity, object: u32, now: f32) {
        if let Ok((_, _, mut orders)) = self.orders.get_mut(holder)
            && effect_command_running(&orders)
        {
            orders.sub_actions.release();
            if let Some(trace) = self.trace.as_deref_mut() {
                trace.push_with(|| format!("{now:.2} s: object {object} finishes command 32"));
            }
        }
    }

    pub(super) fn take_sync_flags(&mut self, holder: Entity, kind: i32, looping: bool) {
        use paragon_core::game::effects::sync_pair::Taken;
        if !self.objects.get(holder).is_ok_and(|o| o.kind == ObjectType::Creature) {
            return;
        }
        let Ok(mut effects) = self.effects.get_mut(holder) else {
            return;
        };
        let Some(effect) = effects.0.valid_mut().find(|e| e.kind == kind) else {
            return;
        };
        if effect.took(Taken::Tree) {
            effect.engine.set_flag(Taken::Tree as usize, 0);
        }
        if !looping {
            let clip = Taken::Clip as usize;
            if effect.engine.is_flag_set(clip) {
                effect.engine.set_flag(clip, 0);
            }
            if effect.took(Taken::Controller) {
                effect.engine.set_flag(Taken::Controller as usize, 0);
            }
        }
    }

    pub(super) fn stop_sync_pair(&mut self, table: &Objects, owner: u32, holder: Entity) {
        self.stop_sync_rate(table, owner, holder);
        if let Some(partner) = self.align.get(holder).ok().and_then(|align| align.partner)
            && let Some(entity) = table.entity(partner)
            && self.objects.get(entity).is_ok_and(|o| o.kind == ObjectType::Creature)
            && self.align.get(entity).is_ok_and(|align| align.partner_bound_to(owner))
        {
            self.stop_sync_rate(table, partner, entity);
        }
    }

    fn stop_sync_rate(&mut self, table: &Objects, owner: u32, entity: Entity) {
        let Ok(mut align) = self.align.get_mut(entity) else {
            return;
        };
        let effects = align.set_rate(0.0);
        if let Some(partner) = effects.unlink.and_then(|id| table.entity(id))
            && let Ok(mut partner) = self.align.get_mut(partner)
        {
            partner.partner = None;
        }
        if effects.clear_root_motion_flags {
            self.sync.0.push(SyncRequest::ClearRootMotionFlags(owner));
        }
    }

    pub(super) fn raise_impacts(
        &mut self,
        table: &Objects,
        holder: Entity,
        object: u32,
        data: &dyn paragon_core::world::game::Data,
        at: i64,
        now: f32,
        row: i32,
        impacts: &[Option<i32>],
    ) {
        use paragon_core::game::combat::ability::{ABILITY_CORE, ITEM_TYPE};
        use paragon_core::scripting::event_types::ability_cast_impact::{Cast, animation};
        use paragon_core::scripting::{events::Queued, value::OBJECT_INVALID};
        let Ok(mut creature) = self.creatures.get_mut(holder) else {
            return;
        };
        let cast = &mut creature.cast;
        if cast.ability == 0 {
            return;
        }
        let item = if data.m2da_int(
            paragon_core::animation::idle_twitch::ABILITIES_TABLE,
            "AbilityType",
            cast.ability,
            "",
        ) == Some(ITEM_TYPE)
        {
            if cast.item != OBJECT_INVALID
                && let Some(entity) = table.entity(cast.item)
                && let Ok(mut item) = self.items.get_mut(entity)
            {
                item.reservations.retain(|owner| *owner != object);
            }
            cast.item
        } else {
            OBJECT_INVALID
        };
        let payload = || Cast {
            caster: object,
            item,
            target: cast.target,
            ability: cast.ability,
            result: cast.resistance,
            at: cast.point,
        };
        // AddEventNow inserts before the first strictly later time. Restored out-of-range times are passed over.
        let index = self
            .events
            .0
            .iter()
            .position(|(_, q, _, off)| off.is_none() && q.at > at)
            .unwrap_or(self.events.0.len());
        let raised = impacts.iter().copied().map(|not_left| {
            let event = animation(payload(), cast.hits, not_left);
            cast.hits += 1;
            debug!("{now:.2} s: object {object}'s effect clip (row {row}) raises its ability impact");
            (
                object,
                Queued {
                    at,
                    event,
                    script: Some(ABILITY_CORE.to_owned()),
                },
                object,
                None,
            )
        });
        for (offset, item) in raised.enumerate() {
            self.events.0.insert(index + offset, item);
        }
    }
}
