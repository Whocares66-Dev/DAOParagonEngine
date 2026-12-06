//! A door: a placeable of base type 1, whose state decides whether it cuts the sight between its two rooms, whether
//! it collides, and how opaque it is drawn.
//!
//! Whether a door blocks is asked live ([`door_blocks`], `CCPlaceable::DoorBlocks` 0x0074BCC0: active, and its state's
//! BlockVis). Its collision and its fade are written only at three moments, by `UpdateDoorCollision` (0x0074E850,
//! [`Functions::update_door_collision`]):
//! 1. a state change in an area (`ForScript_SetPlaceableState` 0x0074F9D0, the placeable's state machine);
//! 2. its model's entry to the scene (`AddToScene` 0x0074F7A0, which the host's drawing makes as the model is ready,
//!    [`Functions::on_model_ready`]);
//! 3. a conversation or a cutscene beginning or ending (`GameModeController::ShowRoofsForScene` 0x006403F0,
//!    [`Functions::show_doors_for_scene`], which the host calls as the scene's mode comes and goes).
//!
//! Between them an alpha effect may write the same fade scale, and keeps it until the next. The door's physics shapes
//! are the host's (`crates/paragon`'s `movement/ground.rs`), which follows [`door_blocks`] each frame.

use crate::gui::GameMode;
use crate::scripting::commands::Functions;
use crate::world::World;
use crate::world::game::Data;
use crate::world::objects::placeable::{base_type, state_row};

/// `placeable_types.BaseType` of a door (`CCPlaceable` +0x638).
pub const DOOR_BASE_TYPE: i32 = 1;

/// The fade scale of a door drawn open (`s_doorOpenModelValue` 0x00C0CBC8): the game draws Redcliffe's open gate at
/// this opacity, and the shut one opaque.
pub const OPEN_DOOR_ALPHA: f32 = 0.6;

/// Whether `o` is a door: a placeable whose BaseType byte (+0x638, [`base_type`]) is [`DOOR_BASE_TYPE`], the one test
/// the exe makes wherever it asks (`UpdateDoorCollision` 0x0074E850, `ApplyWalkPatch` 0x0074DBA0,
/// `UpdateInteractionMarker` 0x0074CABA, `HasLosMask` 0x0074D28E, `ForScript_SetPlaceableState` 0x0074F9FD, the trigger
/// report 0x007E979A, the LOD manager 0x00617240, ApproachMelee 0x007AA89C). False for anything not a placeable.
pub fn is_door(world: &World, data: Option<&dyn Data>, o: u32) -> bool {
    base_type(world, data, o) == DOOR_BASE_TYPE
}

/// `CCPlaceable::DoorBlocks` (0x0074BCC0): active (the byte, +0x2C5), with a state table, and its state's BlockVis set.
/// What the rooms' sight asks live, and what the door's collision and fade follow.
pub fn door_blocks(world: &World, data: Option<&dyn Data>, o: u32) -> bool {
    world.activity(o).is_some_and(|p| p.active) && state_row(world, data, o, None).is_some_and(|row| row.blocks_sight())
}

impl Functions<'_> {
    /// `CCPlaceable::UpdateDoorCollision(inScene)` (0x0074E850), for a door only: its fade scale (the object's one,
    /// `SetFadeScale` through the holder's slot 0x5C) becomes [`OPEN_DOOR_ALPHA`] when it does not block and either
    /// `in_scene` is set or the game is in neither a conversation nor a cutscene, else 1.0. The collision the same
    /// answer gives (`SetCollisionBlocking` 0x0074D350) is the host's physics.
    pub(crate) fn update_door_collision(&mut self, o: u32, in_scene: bool) {
        if !is_door(self.game.world, self.game.tables, o) {
            return;
        }
        let blocks = door_blocks(self.game.world, self.game.tables, o);
        let scene_mode = matches!(
            self.game.world.game_mode_controller().mode(),
            GameMode::Dialog | GameMode::Cutscene
        );
        let open = !blocks && (in_scene || !scene_mode);
        if let Some(p) = self.game.world.model_state_mut(o) {
            p.fade_scale = if open { OPEN_DOOR_ALPHA } else { 1.0 };
        }
    }

    /// `GameModeController::ShowRoofsForScene(restore)` (0x006403F0), the doors' side: every placeable of the
    /// controlled creature's area has its door collision and fade written again, with `in_scene` set only when the
    /// scene ends (`restore`) while the mode is still a conversation or a cutscene: so a door is drawn opaque through a
    /// scene and by its state after it. The host calls this as a conversation or a cutscene begins (`restore` false)
    /// and ends (true).
    pub fn show_doors_for_scene(&mut self, restore: bool) {
        let scene_mode = matches!(
            self.game.world.game_mode_controller().mode(),
            GameMode::Dialog | GameMode::Cutscene
        );
        let area = crate::game::party::player::controlled_area(self.game.world);
        let placeables: Vec<u32> = self
            .game
            .world
            .ids()
            .into_iter()
            .filter(|&id| {
                self.game
                    .world
                    .placeable(id)
                    .zip(self.game.world.place(id))
                    .is_some_and(|(_, p_place)| p_place.area == area)
            })
            .collect();
        for o in placeables {
            self.update_door_collision(o, scene_mode && restore);
        }
    }
}
