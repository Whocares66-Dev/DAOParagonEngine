use super::*;
use bevy::ecs::schedule::ScheduleLabel;

/// Whether the schedule of `label` runs `system`, as the stage's plugin places it.
fn runs<M>(app: &mut App, label: impl ScheduleLabel, system: impl IntoSystem<(), (), M>) -> bool {
    let wanted = IntoSystem::into_system(system).system_type();
    app.world_mut()
        .try_schedule_scope(label, |world, schedule| {
            if let Err(error) = schedule.initialize(world) {
                panic!("the schedule does not build: {error}");
            }
            schedule
                .systems()
                .is_ok_and(|mut systems| systems.any(|(_, system)| system.system_type() == wanted))
        })
        .unwrap_or(false)
}

/// While the party picker's stage is up, the clones' look-at (`PartyPickerEntry::Update` 0x00765880,
/// `UpdateLookAt`) shall draw the world's random numbers in the mode's update (`GameModePartyPicker::Update`
/// 0x0076C720): in `Update`, in the frame's `ModeUpdateSet`, after the world pass and before the interface's update
/// (`UpdateGUI`), and in no other schedule of the frame; its parts' pose shall be drawn on the bones in
/// `PostUpdate`, after the animation, and draw nothing. A move of the draw changes which number every later draw of
/// the frame takes.
#[test]
fn a_figures_look_draws_in_the_modes_update_before_the_interfaces() {
    let mut app = App::new();
    app.add_plugins(crate::frame::FrameOrderPlugin);
    register(&mut app);
    assert!(runs(&mut app, Update, look), "drawn in Update");
    assert!(!runs(&mut app, First, look), "not drawn in First");
    assert!(!runs(&mut app, PreUpdate, look), "not drawn in PreUpdate");
    assert!(
        !runs(&mut app, PostUpdate, look),
        "not drawn in PostUpdate, after the interface"
    );
    assert!(!runs(&mut app, Last, look), "not drawn in Last");
    assert!(runs(&mut app, PostUpdate, pose_looks), "posed in PostUpdate");
    assert!(!runs(&mut app, Update, pose_looks), "not posed in Update");
    let world = app.world_mut();
    let mut schedules = world.remove_resource::<bevy::ecs::schedule::Schedules>().unwrap();
    let update = schedules.get_mut(Update).unwrap();
    update.initialize(world).unwrap();
    let look_key = *update
        .graph()
        .systems_in_set(look.into_system_set().intern())
        .unwrap()
        .iter()
        .next()
        .expect("the look is in Update");
    let in_mode = update
        .graph()
        .systems_in_set(crate::frame::ModeUpdateSet.intern())
        .unwrap();
    assert!(in_mode.contains(&look_key), "in the mode's update");
    let in_interface = update
        .graph()
        .systems_in_set(crate::frame::InterfaceUpdateSet.intern())
        .unwrap();
    assert!(!in_interface.contains(&look_key), "not in the interface's update");
    world.insert_resource(schedules);
}

#[test]
fn awakening_picker_reads_standalone_table_and_companion_marks() {
    let Some(game) = crate::test_support::game() else {
        return;
    };
    if !game.join("packages/core_ep1/data/2da.erf").exists() {
        return;
    }
    let Some(install) = crate::test_support::install_for_campaign("dao_prc_ep_1") else {
        return;
    };
    let table = "gxapartypicker";
    let order = picker_order(&install, table);
    let area = crate::world::area::Area::read(&install, "gxa_char_stage").unwrap();
    for tag in ["player", "gxa000fl_anders", "gxa000fl_oghren", "gxa000fl_nathaniel"] {
        assert!(order.iter().any(|t| t == tag), "{tag} missing from {order:?}");
        assert!(entries::entry_row(&install, table, Some(tag)).is_some());
        assert!(
            area.waypoints
                .iter()
                .any(|m| m.tag.eq_ignore_ascii_case(&format!("char_{tag}"))),
            "{tag} missing from stage"
        );
    }
    assert!(picker_order(&install, "absent_picker").is_empty());
}
