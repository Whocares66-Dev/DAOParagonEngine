//! Diagnostic for unordered access to the rules world.

use bevy::prelude::*;

/// The pairs of systems of a schedule that both use the script world, one at least writing it, with no order between
/// them, by name: the frame of the exe is one chain of calls (`EclipseGame::Update` 0x00412EB0), so two such always
/// have an order there, and a pair without one here runs in whichever order the schedule's build happens to give. A
/// pair conflicts on a rules resource or component, or on the whole world. Bevy lists an exclusive conflict with no
/// component. In that case both systems must reach the rules, either through exclusive access or through one of the
/// registered resources or components.
pub fn unordered_world_writers(
    world: &mut World,
    label: impl bevy::ecs::schedule::ScheduleLabel,
) -> Vec<(String, String)> {
    world.schedule_scope(label, |world, schedule| {
        if let Err(error) = schedule.initialize(world) {
            panic!("the schedule does not build: {error}");
        }
        let rules: Vec<_> = paragon_core::world::World::rules_component_ids(world).collect();
        if rules.is_empty() {
            return Vec::new();
        }
        // Each system's name, and whether it reaches the rules: exclusive, or with access to one of their components.
        let systems: bevy::platform::collections::HashMap<_, _> =
            schedule.systems_with_access().map_or_default(|systems| {
                systems
                    .map(|(key, system)| {
                        let reaches = match system.access() {
                            bevy::ecs::system::SystemAccess::Exclusive => true,
                            bevy::ecs::system::SystemAccess::Shared(access) => {
                                rules.iter().any(|&c| access.combined_access().has_read(c))
                            }
                            bevy::ecs::system::SystemAccess::None => false,
                        };
                        (key, (system.name(), reaches))
                    })
                    .collect()
            });
        let reaches = |key: &bevy::ecs::schedule::SystemKey| systems.get(key).is_some_and(|(_, reaches)| *reaches);
        let name = |key: &bevy::ecs::schedule::SystemKey| systems.get(key).map_or_default(|(name, _)| name.to_string());
        schedule
            .graph()
            .conflicting_systems()
            .0
            .iter()
            .filter(|(a, b, on)| {
                if on.is_empty() {
                    reaches(a) && reaches(b)
                } else {
                    on.iter().any(|c| rules.contains(c))
                }
            })
            .map(|(a, b, _)| (name(a), name(b)))
            .collect()
    })
}
