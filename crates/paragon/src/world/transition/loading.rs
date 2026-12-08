use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::gui::mode_effects::{FAIL_LOAD_AREA, LOAD_KIND_NO_ARRIVAL, LoadFailure, LoadKind};
use paragon_core::gui::{GameMode, Interface, ModeData, PregameData};
use paragon_core::save::marks::SaveMarks;
use paragon_core::world::area::{AREALOAD_POSTLOADEXIT, AREALOAD_PRELOADEXIT, SAVED_LOAD_STEP};
use paragon_core::world::resources::EventQueue;

/// The final area load step runs after the frame's event drains have delivered the load events.
pub(crate) fn update_loading_mode(
    controller: Res<GameModeController>,
    mut interface: ResMut<Interface>,
    events: Res<EventQueue>,
) {
    if controller.mode() != GameMode::Loading
        || interface.loading.is_finished()
        || interface.loading_kind != LoadKind::AreaLoadSteps as i32
        || events.0.iter().any(|(_, queued, ..)| {
            let event = &queued.event;
            event.plain.is_none()
                && (AREALOAD_PRELOADEXIT..=AREALOAD_POSTLOADEXIT + SAVED_LOAD_STEP).contains(&event.kind)
        })
    {
        return;
    }
    interface.loading_lod = true;
    finish_load(&mut interface, LOAD_KIND_NO_ARRIVAL);
}

pub(super) fn world_load_pending(controller: Res<GameModeController>, interface: Res<Interface>) -> bool {
    controller.mode() == GameMode::Loading
        && !interface.loading.is_finished()
        && matches!(
            LoadKind::from_i32(interface.loading_kind),
            Some(LoadKind::AreaTransition | LoadKind::GameLoad | LoadKind::NewGame)
        )
}

#[derive(SystemParam)]
pub(super) struct Loading<'w> {
    interface: ResMut<'w, Interface>,
    controller: ResMut<'w, GameModeController>,
}

impl Loading<'_> {
    fn fail_area_load(&mut self) -> LoadFailure {
        let failure = paragon_core::gui::mode_effects::fail_load(self.interface.loading_kind, FAIL_LOAD_AREA);
        self.interface.loading_error = FAIL_LOAD_AREA;
        finish_load(&mut self.interface, 0);
        self.controller.set_game_mode(
            GameMode::Pregame,
            false,
            Some(ModeData::Pregame(PregameData {
                popup: failure.popup(),
                ..default()
            })),
        );
        failure
    }
}

pub(super) fn fail_area_load(mut loading: Loading) -> LoadFailure {
    loading.fail_area_load()
}

/// Advance into light loading or the list swap. A missing arrival ends the load in the current area.
pub(super) fn accept_arrival(
    In((empty_tag, same_list)): In<(bool, Option<bool>)>,
    mut loading: Loading,
    mut marks: ResMut<SaveMarks>,
) -> Option<LoadFailure> {
    if loading.interface.loading_error != 0 {
        return None;
    }
    if empty_tag {
        return Some(loading.fail_area_load());
    }
    if let Some(same_list) = same_list {
        paragon_core::world::transition::begin_transition_load(&mut loading.interface, marks.reborrow(), same_list);
    } else {
        finish_load(&mut loading.interface, LOAD_KIND_NO_ARRIVAL);
    }
    None
}

fn finish_load(interface: &mut Interface, kind: i32) {
    interface.loading_kind = kind;
    interface.loading.active = false;
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::game_modes::game_mode_controller::NoHost;
    use paragon_core::scripting::events::{EventData, Queued};

    #[test]
    fn area_load_steps_wait_for_saved_load_events_and_ignore_plain_events() {
        let mut rules = paragon_core::world::World::default();
        rules.ask_new_game();
        rules.update_game_mode(&mut NoHost);
        rules.begin_area_load_steps();

        let mut world = World::new();
        crate::scripting::rules::rules_into(&mut world, rules);
        let final_step = AREALOAD_POSTLOADEXIT + SAVED_LOAD_STEP;
        let mut queued = Queued {
            at: 0,
            event: EventData::new(final_step),
            script: None,
        };
        world.resource_mut::<EventQueue>().0.push((0, queued.clone(), 0, None));

        world.run_system_cached(update_loading_mode).unwrap();
        let interface = world.resource::<Interface>();
        assert_eq!(interface.loading_kind, LoadKind::AreaLoadSteps as i32);
        assert!(interface.loading.active);
        assert!(!interface.loading_lod);

        queued.event.plain = Some(final_step);
        world.resource_mut::<EventQueue>().0 = vec![(0, queued, 0, None)];
        world.run_system_cached(update_loading_mode).unwrap();
        let interface = world.resource::<Interface>();
        assert_eq!(interface.loading_kind, LOAD_KIND_NO_ARRIVAL);
        assert!(interface.loading.is_finished());
        assert!(interface.loading_lod);
    }
}
