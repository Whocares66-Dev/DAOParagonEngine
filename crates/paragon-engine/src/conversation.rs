//! Conversations and cutscenes.

pub mod cutscene;
pub mod dialogue;
pub mod line_camera;
pub mod mode_host;
pub mod shake;

/// What the conversation's schedule tests share: the order a schedule runs its systems in.
#[cfg(test)]
pub(crate) mod schedule_order {
    use bevy::ecs::schedule::ScheduleLabel;
    use bevy::prelude::*;
    use std::any::TypeId;

    /// The ids of the systems of `label`'s schedule in the order it runs them, the schedule built with no cycle.
    pub(crate) fn order_of(app: &mut App, label: impl ScheduleLabel) -> Vec<TypeId> {
        app.world_mut().schedule_scope(label, |world, schedule| {
            if let Err(error) = schedule.initialize(world) {
                panic!(
                    "the schedule must build with no cycle: {}",
                    error.to_string(schedule.graph(), world)
                );
            }
            schedule
                .systems()
                .expect("initialized")
                .map(|(_, system)| system.system_type())
                .collect()
        })
    }

    /// The id a system has in a schedule's order ([`order_of`]).
    pub(crate) fn id_of<M, F: IntoSystem<(), (), M>>(f: F) -> TypeId {
        use bevy::ecs::system::System as _;
        IntoSystem::into_system(f).system_type()
    }
}
