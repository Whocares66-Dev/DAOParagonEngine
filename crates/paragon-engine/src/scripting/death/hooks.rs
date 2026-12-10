//! Death notifications and their movement and look-at hooks.

use super::{DeathNoticed, DeathRestarted};
use crate::scripting::objects::{Drawings, Draws};
use crate::scripting::performer::{Performer, stops::hard_stop};
use bevy::prelude::*;
use paragon_core::game::effects::death::{DeathNotice, DeathRestart};

/// A creature's death hook told ([`DeathNotice`], `SEffectsHolder_OnDeath` 0x006B3620): its drawings marked for
/// [`death_hooks`], which carries out the host's part where the frame took the rules' notices.
pub(in crate::scripting) fn death_noticed(notice: On<DeathNotice>, objects: Query<&Drawings>, mut commands: Commands) {
    let Ok(drawings) = objects.get(notice.entity) else {
        return;
    };
    for drawing in drawings.iter() {
        commands.entity(drawing).try_insert(DeathNoticed);
    }
}

/// A dying creature's ExecuteEffect begun again told ([`DeathRestart`], core's `death_command_started`): its drawings
/// marked for [`die`](super::die), which plays the step's first tick again.
pub(in crate::scripting) fn death_restarted(
    restart: On<DeathRestart>,
    objects: Query<&Drawings>,
    mut commands: Commands,
) {
    let Ok(drawings) = objects.get(restart.entity) else {
        return;
    };
    for drawing in drawings.iter() {
        commands.entity(drawing).try_insert(DeathRestarted);
    }
}

/// The death hooks the script world asked the host for. A death with no SimulateDeath held (the health handler) or a
/// SimulateDeath applied to a creature with no death on top (a [`DeathNotice`] told, 0x007A0E30, marked by
/// [`death_noticed`]) runs the holder's slot 0x78, `SEffectsHolder_OnDeath` 0x006B3620: its look-at back to
/// neutral and its movement controller hard-stopped (`MovementController::HardStop` 0x00A63AF0, [`hard_stop`]); its
/// `LiftObstacle` and `RefreshTriggerMembership` are not done here (the stamps and triggers follow a creature's life
/// and position, not this event: a playing-dead creature keeps its stamp, which the exe's hook lifts: left to the
/// movement side).
///
/// A creature's DEATH with a decay behaviour other than 2 (`DestroyPhysicsController`, core's `PhysicsReleased` told)
/// has no observer here: the creature's collision body is its walker's, which the other walkers take as an obstacle and
/// which lives in walk.rs's controller (a corpse is dropped as an obstacle there by `creature_dead`, not by this
/// release). A change that makes the release exact is inside that controller.
pub(in crate::scripting) fn death_hooks(
    mut commands: Commands,
    marked: Query<Entity, With<DeathNoticed>>,
    mut creatures: Query<
        (Entity, &mut crate::world::level::Walker),
        (With<DeathNoticed>, With<Draws>, With<Performer>),
    >,
    mut figures: Query<(&crate::creature::figure::FigureOf, &mut crate::creature::lookat::LookAt)>,
) {
    // Every mark taken, whether or not its drawing is a walking creature's, as the notices were.
    for entity in &marked {
        commands.entity(entity).remove::<DeathNoticed>();
    }
    for (entity, mut walker) in &mut creatures {
        hard_stop(&mut commands, entity, &mut walker);
    }
    if !creatures.is_empty() {
        for (of, mut look) in &mut figures {
            if creatures.contains(of.0) {
                look.neutral();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::death_hooks;
    use crate::scripting::death::die;
    use bevy::prelude::*;

    /// `death_hooks` runs before `die` in `Update` so its `hard_stop` (which queues a root-motion reset) executes
    /// before `start_death` queues the death clip's root motion.
    #[test]
    fn death_hooks_runs_before_die_in_update() {
        let mut app = App::new();
        app.add_plugins((crate::frame::FrameOrderPlugin, crate::scripting::ScriptPlugin));
        let (hooks_at, die_at) = app.world_mut().schedule_scope(Update, |world, schedule| {
            schedule.initialize(world).unwrap();
            let only = |set| {
                let mut keys = schedule.graph().systems_in_set(set).unwrap().iter();
                let key = *keys.next().expect("system registered");
                assert!(keys.next().is_none(), "system registered once");
                key
            };
            let hooks = only(death_hooks.into_system_set().intern());
            let dying = only(die.into_system_set().intern());
            let order: Vec<_> = schedule.systems().unwrap().map(|(k, _)| k).collect();
            (
                order.iter().position(|&k| k == hooks).unwrap(),
                order.iter().position(|&k| k == dying).unwrap(),
            )
        });
        assert!(
            hooks_at < die_at,
            "death_hooks ({hooks_at}) must run before die ({die_at})"
        );
    }
}
