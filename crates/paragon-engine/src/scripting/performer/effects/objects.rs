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
    /// Whether the rules hold the creature's animation paused (`CreatureData::animation_paused`, the flag
    /// `AnimBase::SetAnimationPaused` 0x00A5D820 keeps as the animation's time scale): what the body's player is made
    /// to follow while a paralysis stands.
    pub(super) fn animation_paused(&self, holder: Entity) -> bool {
        self.creatures
            .get(holder)
            .is_ok_and(|creature| creature.animation_paused)
    }

    /// Part of `CCCreature::SetAnimationPaused` (0x0069F590), the pose pass's over its queries (core's
    /// `set_animation_paused` is the port, which `ExecuteEffect`'s own step has called by now for a creature the
    /// rules step): the pause, the root motion's and the look-at's call, made only where the creature's flag is not
    /// yet as asked, so one `SetAnimationPaused` of the exe is one disable or enable of the look-at here too.
    pub(super) fn set_paused(&mut self, commands: &mut Commands, holder: Entity, paused: bool) {
        if let Ok(mut creature) = self.creatures.get_mut(holder) {
            if creature.animation_paused == paused {
                return;
            }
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

    /// Hands `OnSyncEffectApplied`'s taken flags over to `ExecuteEffect`, returning `true` when the effect carried
    /// `Taken::Clip` with `dont_interpolate` set (so the host plays it with `0x006B9170:10323`'s `(1.0, -2.0, true)`
    /// rather than `ExecuteEffect`'s fallback `(1.0, 2.5, false)`).
    pub(super) fn take_sync_flags(&mut self, holder: Entity, kind: i32, looping: bool) -> bool {
        use paragon_core::game::effects::sync_pair;
        if !self.objects.get(holder).is_ok_and(|o| o.kind == ObjectType::Creature) {
            return false;
        }
        let Ok(mut effects) = self.effects.get_mut(holder) else {
            return false;
        };
        let Some(effect) = effects.0.valid_mut().find(|e| e.kind == kind) else {
            return false;
        };
        let immediate_sync = effect.took(sync_pair::Taken::Clip) && paragon_core::game::sync::dont_interpolate(effect);
        sync_pair::taken_over_by_its_command(effect, looping);
        immediate_sync
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scripting::rules;
    use paragon_core::math::Vec3;
    use paragon_core::world::creature::setters::set_animation_paused;
    use paragon_core::world::state::object_table::Objects;

    /// The pose pass's pause of `holder`, as its systems make it.
    fn pose_pause(In((holder, paused)): In<(Entity, bool)>, mut commands: Commands, mut objects: PoseObjects) {
        objects.set_paused(&mut commands, holder, paused);
    }

    fn pause(app: &mut App, holder: Entity, paused: bool) {
        app.world_mut()
            .run_system_cached_with(pose_pause, (holder, paused))
            .expect("the pose's objects are the rules' world's");
    }

    fn written(app: &App, holder: Entity) -> LookAtWrites {
        app.world().get::<LookAtWrites>(holder).cloned().unwrap_or_default()
    }

    /// When the pose pass pauses a creature the rules have already paused (`ExecuteEffect`'s own step, for a creature
    /// drawn or not), it shall write nothing more: the flag stands and the look-at hears one disable, not two; when it
    /// releases a pause the rules still hold, it shall write the flag and one enable.
    /// [CCCreature::SetAnimationPaused 0x0069F590: one call, one `LookAt::Disable` 0x006C9E60 or `Enable` 0x006CAB00]
    #[test]
    fn a_pause_the_rules_already_hold_is_not_made_again() {
        let mut app = App::new();
        rules::rules_into(app.world_mut(), default());
        let id = {
            let w = rules::rules_mut(app.world_mut());
            let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
            w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO)
        };
        let holder = app.world().resource::<Objects>().entity(id).unwrap();
        set_animation_paused(rules::rules_mut(app.world_mut()), id, true);
        let mut heard = LookAtWrites::default();
        heard.disable();
        assert_eq!(written(&app, holder), heard, "the rules' pause is one disable");

        pause(&mut app, holder, true);
        assert_eq!(written(&app, holder), heard, "no second disable");
        assert!(rules::rules(app.world()).creature(id).unwrap().animation_paused);

        pause(&mut app, holder, false);
        heard.enable();
        assert_eq!(written(&app, holder), heard, "the release is one enable");
        assert!(!rules::rules(app.world()).creature(id).unwrap().animation_paused);
    }
}
