//! The move update's own step of a creature that is not drawn (`CSSubActionHandler::MoveUpdate` 0x007A9130's walk part),
//! which every walk runs (`crate::game::carry_out::step::move_to_location::walk_part`).

use crate::ai::movement;
use crate::ai::movement::movement_controller::MovementController;
use crate::ai::movement::undrawn_step::UndrawnFrame;
use crate::ai::strafe;
use crate::game::Game;
use crate::math::Vec3;
use crate::world::{objects::scene, placement};

/// The least a step must move the creature, squared metres, for the world to take its direction as the creature's
/// move direction: under it the direction of the last step that moved is kept.
const MOVED_SQUARED: f32 = 1e-10;

impl<N> MovementController<N> {
    /// The move update's own step of a creature that is not drawn (0x007A9130, 0x007A94EC to 0x007A9521): its movement
    /// controller is updated here, on the creature's own timer step (the frame's +0x30 from `ObjectTimer` +8, 0x007A9499),
    /// and the creature is put where the controller says (`CCObject::SetPosition` with no capsule step, 0x007A9516, which
    /// snaps a squared displacement over 0.05 m² to the ground) and faced as the controller faces (`CCObject::SetOrientation` 0x00694CE0,
    /// the call at 0x007A9521). A creature that is drawn is stepped by its own update in the client pass, not here. What
    /// the snap's search reads of a mover (`World::moving`, `World::move_direction`) is kept as the walk system keeps it
    /// for a creature drawn.
    pub(crate) fn step_undrawn(
        &mut self,
        game: &mut Game<'_>,
        object: u32,
        update_ms: f32,
        combat_speed: bool,
    ) -> Option<Vec3> {
        if scene::controller_drawn(game.world, object) || !game.world.movement_enabled(object) {
            return None;
        }
        let was = game.world.place(object)?.position;
        let pace = self.speed_column(combat_speed).map_or(0.0, |column| {
            movement::get_speed(game.world, game.tables, object, column)
        });
        let (moved, moving, facing) = {
            let world = &*game.world;
            let target = self.move_target;
            let aim = |from: Vec3| target.map(|t| strafe::direction_to_target(from, strafe::aim_point(world, t, from)));
            let mut frame = UndrawnFrame {
                ms: update_ms as i32,
                position: was,
                pace,
                in_combat: combat_speed,
                aim: &aim,
            };
            let updated = self.update_undrawn(&mut frame);
            (
                updated.then_some(frame.position),
                self.is_moving(true, false),
                self.orientation,
            )
        };
        let world = &mut *game.world;
        if moving {
            world.set_moving(object, true);
        } else {
            world.set_moving(object, false);
            world.remove_move_direction(object);
        }
        if let Some(to) = moved {
            let stepped = (to - was).xy();
            if stepped.length_squared() > MOVED_SQUARED {
                world.insert_move_direction(object, stepped);
            }
            placement::set_undrawn_position(game.world, game.tables, object, to, self.motion, &mut self.capsule);
        }
        if let Some(o) = game.world.place_mut(object) {
            o.orientation = facing;
        }
        game.world.place(object).map(|o| o.position)
    }
}
