//! The frame's order for the systems that write the script world.

use super::*;
use crate::scripting::ScriptWorld;

fn one_writer(_world: ResMut<ScriptWorld>) {}

fn another_writer(_world: ResMut<ScriptWorld>) {}

fn a_reader(_world: Res<ScriptWorld>) {}

fn another_reader(_world: Res<ScriptWorld>) {}

fn app() -> App {
    let mut app = App::new();
    app.insert_resource(Time::<()>::default()).add_plugins(FrameOrderPlugin);
    app
}

/// While two systems of a frame both use the script world, one of them at least writing it, and neither is ordered
/// against the other, the order check shall name the pair, since the exe's frame is one chain of calls in which any two
/// such have an order (`EclipseGame::Update` 0x00412EB0); two systems that only read the world make no pair.
#[test]
fn two_users_of_the_world_one_writing_with_no_order_between_them_are_found() {
    let mut writers = app();
    writers.add_systems(Update, (one_writer, another_writer));
    assert_eq!(unordered_world_writers(writers.world_mut(), Update).len(), 1);

    let mut writer_and_reader = app();
    writer_and_reader.add_systems(Update, (one_writer, a_reader));
    assert_eq!(unordered_world_writers(writer_and_reader.world_mut(), Update).len(), 1);

    let mut readers = app();
    readers.add_systems(Update, (a_reader, another_reader));
    assert!(unordered_world_writers(readers.world_mut(), Update).is_empty());
}

/// Where each writer of the script world has its place in the frame (the input's dispatch, the world pass, the mode's
/// update, the interface's update, or after the world pass), the order check shall find no pair.
#[test]
fn world_writers_placed_in_the_frame_are_ordered() {
    let mut app = app();
    app.add_systems(Update, one_writer.in_set(InputDispatchSet))
        .add_systems(Update, another_writer.in_set(WorldPassSet))
        .add_systems(Update, one_writer.after(WorldPassSet).before(ModeUpdateSet))
        .add_systems(Update, another_writer.in_set(ModeUpdateSet))
        .add_systems(Update, one_writer.in_set(InterfaceUpdateSet));
    let pairs = unordered_world_writers(app.world_mut(), Update);
    assert!(pairs.is_empty(), "{pairs:?}");
}

#[derive(Resource, Default)]
struct Ran(Vec<&'static str>);

fn ran(what: &'static str) -> impl Fn(ResMut<Ran>) {
    move |mut log| log.0.push(what)
}

/// When a frame runs, the interface's update shall follow the mode's update, which follows the world pass, which
/// follows the input's dispatch (`DispatchInput`, `FrameUpdate` 0x005D7560, then `UpdateGUI` 0x0052A470 of
/// `UpdateFrame`), in whatever order the systems were added.
#[test]
fn the_interfaces_update_follows_the_modes() {
    let mut app = app();
    app.init_resource::<Ran>()
        .add_systems(Update, ran("interface").in_set(InterfaceUpdateSet))
        .add_systems(Update, ran("mode").in_set(ModeUpdateSet))
        .add_systems(Update, ran("world").in_set(WorldPassSet))
        .add_systems(Update, ran("input").in_set(InputDispatchSet));
    app.update();
    assert_eq!(app.world().resource::<Ran>().0, ["input", "world", "mode", "interface"]);
}
