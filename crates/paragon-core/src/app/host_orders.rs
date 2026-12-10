//! The host's orders to the rules: what the app's options and Paragon's own test switches ask of the world, kept here
//! until the world's frame takes them at its head ([`HostOrders::apply`], before the clock and the mode controller's
//! update: `CClientExoApp::FrameUpdate` 0x005D7560 into `GameModeController::Update` 0x00641F90), so that an app system
//! that gives one holds no borrow of the world. Each order is the rules' write, made where the rules run; an order
//! given twice before the head takes it is the later one (the options, the hero's place), or both in turn (the test
//! moves).
//!
//! The client options are the engine's one options object (`g_ClientOptions` 0x00C32938), which a script's getter reads
//! at its call (`GetGraphicsDetailLevel` 0x00654CE0 and the rest, [`ScriptRead`]): the world's copy is made current at
//! each frame's head from the options as the options screen has them then, so every rule of the frame reads them as
//! they were at its start.

use crate::game::carry_out;
use crate::gui::panels::options::ScriptRead;
use crate::math::Vec3;
use crate::world::World;
use bevy_ecs::resource::Resource;

/// The orders the host has given since the world's frame last took them.
#[derive(Resource, Default, Debug)]
pub struct HostOrders {
    /// The client options a script reads, as the options screen has them now.
    client_options: Option<ScriptRead>,
    /// The client option `ShowTutorials` (DragonAge.ini's `[GameOptions]` section), handed to the tutorials' control.
    show_tutorials: Option<bool>,
    /// The training modes the player's options file says were seen (`CompletedTraining`, ClientOptions +0x1C8), added
    /// to the world's.
    completed_training: u32,
    /// Where the hero stands in a level shown with no creature walked (Paragon's own view: the camera's place), which
    /// the ambient check measures from.
    hero_at: Option<Vec3>,
    /// PARAGON_MOVE's moves, in the order asked.
    moves: Vec<TestMove>,
}

/// A creature, by tag, given CommandMoveToLocation to (x, y) in the game's coordinates (PARAGON_MOVE).
#[derive(Debug, Clone, PartialEq)]
struct TestMove {
    tag: String,
    x: f32,
    y: f32,
}

impl HostOrders {
    /// The client options a script reads, as the options screen has them now
    /// ([`crate::gui::panels::options::Options::script_read`]).
    pub fn set_client_options(&mut self, read: ScriptRead) {
        self.client_options = Some(read);
    }

    /// The client option `ShowTutorials`.
    pub fn set_show_tutorials(&mut self, show: bool) {
        self.show_tutorials = Some(show);
    }

    /// Training modes seen, as the player's options file keeps them, added to the world's.
    pub fn add_completed_training(&mut self, seen: u32) {
        self.completed_training |= seen;
    }

    /// The training modes added and not yet taken: what the world's `CompletedTraining` is joined with at the next
    /// head.
    pub fn completed_training_waiting(&self) -> u32 {
        self.completed_training
    }

    /// The hero placed at `at`, the game's coordinates (a level shown with no creature walked).
    pub fn place_hero(&mut self, at: Vec3) {
        self.hero_at = Some(at);
    }

    /// Drops any pending level-viewer camera hero placement (e.g. on level teardown / area transition).
    pub fn clear_hero_placement(&mut self) {
        self.hero_at = None;
    }

    /// PARAGON_MOVE: the first object tagged `tag` given CommandMoveToLocation to (x, y), its queue cleared first.
    pub fn test_move(&mut self, tag: &str, x: f32, y: f32) {
        self.moves.push(TestMove {
            tag: tag.to_owned(),
            x,
            y,
        });
    }

    /// The orders made the world's, each taken: the client options and `ShowTutorials` set, the training seen added,
    /// the hero placed, the test moves given in the order asked. Answers what the test moves did, for the log.
    pub fn apply(&mut self, world: &mut World) -> Vec<String> {
        let ui = world.interface_mut();
        if let Some(read) = self.client_options.take() {
            ui.graphics_detail_level = read.graphics_detail_level;
            ui.auto_pause_combat = read.auto_pause_combat;
            ui.show_special_move_floaties = read.show_special_move_floaties;
            ui.plot_assist = read.plot_assist;
        }
        if let Some(show) = self.show_tutorials.take() {
            ui.tutorials.show = show;
        }
        ui.completed_training |= std::mem::take(&mut self.completed_training);
        if let Some(at) = self.hero_at.take() {
            let hero = world.hero();
            if let Some(h) = world.place_mut(hero) {
                h.position = at;
            }
        }
        let mut told = Vec::new();
        for TestMove { tag, x, y } in std::mem::take(&mut self.moves) {
            let Some(object) = world.by_tag(&tag, 0) else {
                told.push(format!("PARAGON_MOVE: no object tagged {tag}"));
                continue;
            };
            let area = world.place(object).map_or(0, |o| o.area);
            if let Some(o) = world.orders_mut(object) {
                o.commands.clear();
            }
            world.add_command(object, carry_out::test_move_command(area, x, y));
            told.push(format!("PARAGON_MOVE: {tag} (object {object}) to {x}, {y}"));
        }
        told
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::commands::MOVE_TO_LOCATION;
    use crate::world::state::object::ObjectType;

    fn options(graphics_detail_level: i32, plot_assist: i32) -> ScriptRead {
        ScriptRead {
            graphics_detail_level,
            auto_pause_combat: true,
            show_special_move_floaties: false,
            plot_assist,
        }
    }

    /// The client options a script reads at its call (`GetGraphicsDetailLevel` 0x00654CE0, `GetAutoPauseCombatStatus`
    /// 0x0065E520, `GetShowSpecialMoveFloaties` 0x00666340, `GetGamePlotAssist` 0x00666B10) are the options as the
    /// options screen had them at the frame's head: of two given before the head, the later.
    #[test]
    fn the_client_options_a_script_reads_are_the_last_given_before_the_frames_head() {
        let mut w = World::default();
        let mut orders = HostOrders::default();
        orders.set_client_options(options(1, 0));
        orders.set_client_options(options(3, 2));
        orders.apply(&mut w);
        let ui = w.interface();
        assert_eq!(
            (
                ui.graphics_detail_level,
                ui.auto_pause_combat,
                ui.show_special_move_floaties,
                ui.plot_assist
            ),
            (3, true, false, 2)
        );
    }

    /// A frame's head with no order leaves the options the world reads as the last head made them.
    #[test]
    fn a_head_with_no_order_leaves_the_client_options_as_they_were() {
        let mut w = World::default();
        let mut orders = HostOrders::default();
        orders.set_client_options(options(3, 2));
        orders.apply(&mut w);
        orders.apply(&mut w);
        assert_eq!((w.interface().graphics_detail_level, w.interface().plot_assist), (3, 2));
    }

    /// `ShowTutorials` is handed to the tutorials' control; the training modes the options file says were seen
    /// (`CompletedTraining`, ClientOptions +0x1C8) are joined with the world's, never taking one away, and are not
    /// added again by a later head.
    #[test]
    fn the_tutorials_option_is_handed_on_and_the_training_seen_is_joined_with_the_worlds() {
        let mut w = World::default();
        w.interface_mut().completed_training = 0b001;
        let mut orders = HostOrders::default();
        orders.set_show_tutorials(false);
        orders.add_completed_training(0b100);
        assert_eq!(orders.completed_training_waiting(), 0b100);
        orders.apply(&mut w);
        assert!(!w.interface().tutorials.show);
        assert_eq!(w.interface().completed_training, 0b101);
        assert_eq!(orders.completed_training_waiting(), 0);
        w.interface_mut().completed_training = 0b010;
        orders.apply(&mut w);
        assert_eq!(w.interface().completed_training, 0b010);
    }

    /// In a level shown with no creature walked, the hero stands where the host placed it, which the ambient check
    /// measures from.
    #[test]
    fn the_hero_stands_where_the_host_placed_it() {
        let mut w = World::default();
        let mut orders = HostOrders::default();
        let at = Vec3::new(4.0, -2.0, 1.5);
        orders.place_hero(at);
        orders.apply(&mut w);
        assert_eq!(w.place(w.hero()).map(|h| h.position), Some(at));
    }

    /// PARAGON_MOVE: the first object of the tag has its queue cleared and CommandMoveToLocation to (x, y) in its own
    /// area given; a tag no object has gives nothing, and says so.
    #[test]
    fn a_test_move_gives_the_tagged_creature_a_move_in_its_area_after_clearing_its_queue() {
        let mut w = World::default();
        let area = w.module();
        let c = w.add(ObjectType::Creature, "walker", "walker", area, Vec3::ZERO);
        w.add_command(c, crate::game::commands::CommandData::default());
        let mut orders = HostOrders::default();
        orders.test_move("nobody", 1.0, 2.0);
        orders.test_move("walker", 5.0, 6.0);
        let told = orders.apply(&mut w);
        assert_eq!(told.len(), 2);
        assert!(told[0].contains("no object tagged nobody"));
        let commands = &w.orders(c).unwrap().commands;
        assert_eq!(commands.len(), 1);
        let move_to = &commands[0];
        assert_eq!(move_to.kind, MOVE_TO_LOCATION);
        let location = move_to.location.as_ref().unwrap();
        assert_eq!((location.area, location.position), (area, Vec3::new(5.0, 6.0, 0.0)));
    }
}
