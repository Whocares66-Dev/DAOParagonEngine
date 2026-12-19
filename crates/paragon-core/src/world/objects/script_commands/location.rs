use crate::game::Game;
use crate::game::commands::{CommandData, JUMP_TO_LOCATION, Location};
use crate::math::Vec3;
use crate::world::World;
use crate::world::game::Data;
use crate::world::placement;

/// What `ScriptCommand::SETLOCATIONFACING` (0x0065B6F0) multiplies the direction's y by (`FMUL double ptr [0x00AF0E48]`
/// at 0x0065B74E): the script facing's mirror of the engine's `Vector3::FromAngle`.
pub const SET_LOCATION_FACING_Y_SCALE: f32 = -1.0;

/// `ScriptCommand::SETLOCATIONFACING` (0x0065B6F0): the location with its orientation vector (+0x10) replaced by the
/// script facing's direction, `Vector3::FromAngle(fFacing)` (CALL 0x004EAE30 at 0x0065B745, (-sin a, cos a, 0)) with
/// its y times [`SET_LOCATION_FACING_Y_SCALE`] (0x0065B74E), so (-sin a, -cos a, 0): any z the orientation had is lost
/// (`MOVAPS` at 0x0065B764). The position and the area are kept.
pub fn set_location_facing(l: Location, facing: f32) -> Location {
    let Vec3 { x, y, .. } = Vec3::from_angle(facing);
    l.with_vector(Vec3::new(x, y * SET_LOCATION_FACING_Y_SCALE, 0.0))
}

/// `ScriptCommand::SETLOCATIONORIENTATION` (0x0065B860): the location with its orientation vector (+0x10) replaced by
/// the vector given, made unit by `Vector3::Normalized` (CALL 0x00451A30 at 0x0065B8C0) and stored whole (`MOVAPS` at
/// 0x0065B8D1): a z is kept, the length is not, and one of squared length 1e-6 or less is (1, 0, 0). The position and
/// the area are kept.
pub fn set_location_orientation(l: Location, v: Vec3) -> Location {
    l.with_vector(v.normalized())
}

/// The radius of the movement path `ISLOCATIONSAFE` (0x0065AF40) builds, `MovementPath::SetRadius(0.5, -1)`: a literal,
/// no creature's PerSpace (the script command has no object).
pub(crate) const LOCATION_SAFE_RADIUS: f32 = 0.5;
/// GetSafeLocation's search radius (0x0065B0D0 pushes the float at 0x00AE72FC).
pub(crate) const GET_SAFE_LOCATION_RADIUS: f32 = 20.0;

/// How far a safe SetPosition searches for a safe spot (0xAE7308).
pub(crate) const SAFE_POSITION_REACH: f32 = 5.0;
/// The squared move a creature's body is put back on the ground after: the double at 0x00AF70B0, which holds the float
/// 0.05 widened (its bytes 0x3FA99999A0000000, 0.05000000074505806) and which `CCCreature::OnPositionChanged`
/// (0x006B5F51, `FCOMP qword`) compares `DistanceSquared` (0x0045B080) with: a squared move of exactly the float 0.05
/// is not above it.
pub(crate) const SNAP_MOVE_SQUARED: f32 = 0.05;
impl World {
    /// `CCObject::QueueJumpToLocation` (0x0073D080): a JumpToLocation (command 10) for an object, queued as
    /// `QueueNewCommand` (0x0073D000) does with its type's add behaviour (`commands::queue`). Its place is `position`
    /// in `area`, its second vector the object's own orientation now (+0x130: the facing it holds), flag 0 `reachable`
    /// (the jump's safe spot is asked reachable, 0x007A4100; `CommandJumpToLocation` 0x00670010 sets it too), at the
    /// front of the queue or the back (its fourth argument, QueueNewCommand's third: `MOV EDX,[ESP+0x2C]` at
    /// 0x0073D112), static or not (its fifth, the command's +0xC: `MOV ECX,[ESP+0x30]` at 0x0073D10E), never the
    /// player's (`PUSH 0x0` at 0x0073D11A). The party follow's far-behind jump asks (spot, area, 1, 1, 0): reachable,
    /// in front, not static (0x00761133, DAOLib dev/PARTY.md). False where there is no such object.
    pub(crate) fn queue_jump_to_location(
        &mut self,
        tables: &dyn Data,
        object: u32,
        position: Vec3,
        area: u32,
        reachable: bool,
        front: bool,
        is_static: bool,
    ) -> bool {
        let Some(orientation) = self.place(object).map(|o| o.orientation) else {
            return false;
        };
        let mut command = CommandData {
            kind: JUMP_TO_LOCATION,
            // Vector 0 the position, vector 1 the object's orientation, object 0 the area (0x0073D080).
            vectors: vec![position, orientation],
            objects: vec![area],
            is_static,
            ..CommandData::default()
        };
        command.set_flag(0, reachable);
        // Override -1: commands.gda's add behaviour of the jump's row, read through `data` as QueueCommand reads it
        // (0x0073CD10).
        let mut game = Game::new(self, tables, None);
        crate::game::commands::queue::queue_new_command(&mut game, object, command, -1, front)
    }

    /// CCCreature::DestroyPhysicsController (0x0069EDC0) releases the capsule, keeping the creature's
    /// interaction count. If the next build is blocked it still has no controller.
    pub(crate) fn destroy_physics_controller(&mut self, o: u32) {
        if let Some(c) = self.creature_mut(o) {
            c.controller.released = true;
            c.controller.extents = None;
            c.controller.built = None;
        }
    }

    /// `CCCreature::CreatePhysicsController` (0x006B1ED0), which every maker of a creature's capsule calls: its
    /// revival (`SEffectsHolder_OnRevive` 0x006B3690), its activation (`SetActive` 0x006B5D90), its placement
    /// (`SetLocation` 0x006B6BC0), its model built for a changed appearance (`RebuildPhysicsAtPosition` 0x006B7530),
    /// its un-ghosting (`SetGhost` 0x006BBFC0), the script's SetPhysicsController (0x0066BE50, case 0x347) and a
    /// scene's release (0x007F2800). A newly made capsule starts at epsilon, including on revival. The
    /// controller's interaction is refreshed at 0x006B21A4, its forced snap skipped only during loading
    /// (0x006B21B8), and UpdateControllerExtents grows it at its new location before the call returns.
    pub(crate) fn create_physics_controller(&mut self, data: &dyn Data, o: u32) {
        let Some(at) = self.place(o).map(|x| x.position) else {
            return;
        };
        let Some(wanted) = placement::ControllerState::for_creation(self, data, o) else {
            return;
        };
        if let Some(c) = self.creature_mut(o) {
            c.controller.released = false;
            c.controller.built = Some(wanted);
            c.controller.extents = Some(crate::world::creature::records::Extents {
                radius: placement::EXTENTS_AS_MADE,
                height: placement::EXTENTS_AS_MADE,
            });
        }
        crate::ai::movement::refresh_controller_interaction(self, o);
        if self.game_mode_controller().mode() != crate::gui::GameMode::Loading {
            let landed = placement::snap_placement_forced(self, data, o, at);
            placement::apply_snap(self, data, o, landed);
        }
        placement::update_controller_extents(&mut Game::new(self, data, None), o);
    }

    /// `CCCreature::RebuildPhysicsAtPosition` (0x006B7530), which `BuildModel` (0x006BDC70) runs for a changed
    /// appearance: the physics controller made again ([`Self::create_physics_controller`]), then the creature put on
    /// the ground under its own place (`SnapToGround(&p)` 0x006A5DE0, `GroundHeight` asked from its own z, for one in
    /// an area) by `CCObject::SetPosition(p, 0)`.
    ///
    /// Left: `SnapToGround(&p)`'s walk ray where the ground found is further than the creature's height from the
    /// cached one (0x006A5E5B on), which keeps the cached height.
    pub(crate) fn rebuild_physics_at_position(&mut self, data: &dyn Data, o: u32) {
        self.create_physics_controller(data, o);
        if let Some(at) = self.area(o).and(self.place(o)).map(|x| x.position) {
            let ground = Vec3::new(at.x, at.y, data.ground_height(self, at).unwrap_or(at.z));
            placement::set_position(self, data, o, ground, false);
        }
    }
}
