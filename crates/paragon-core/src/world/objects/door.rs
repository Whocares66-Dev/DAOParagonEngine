//! A door: a placeable of base type 1, whose state decides whether it cuts the sight between its two rooms, whether
//! it collides, and how opaque it is drawn.
//!
//! Whether a door blocks is asked live ([`door_blocks`], `CCPlaceable::DoorBlocks` 0x0074BCC0: active, and its state's
//! BlockVis). Its collision and its fade are written only at three moments, by `UpdateDoorCollision` (0x0074E850,
//! [`update_door_collision`]):
//! 1. a state change in an area (`ForScript_SetPlaceableState` 0x0074F9D0, the placeable's state machine);
//! 2. its model's entry to the scene (`AddToScene` 0x0074F7A0, which the host's drawing makes as the model is ready,
//!    [`on_model_ready`](crate::world::objects::placeables::on_model_ready));
//! 3. a conversation or a cutscene beginning or ending (`GameModeController::ShowRoofsForScene` 0x006403F0,
//!    [`show_doors_for_scene`], which the host calls as the scene's mode comes and goes).
//!
//! Between them an alpha effect may write the same fade scale, and keeps it until the next. The door's physics shapes
//! are the host's (`crates/paragon`'s `movement/ground.rs`), which follows [`door_blocks`] each frame.

use crate::game::Game;
use crate::gui::GameMode;
use crate::world::World;
use crate::world::game::Data;
use crate::world::objects::placeable::{Placeable, StateRow, base_type};
use crate::world::state::activity::Activity;
use crate::world::state::object::Object;
use crate::world::state::object::model_state::ModelState;

/// `placeable_types.BaseType` of a door (`CCPlaceable` +0x638).
pub const DOOR_BASE_TYPE: i32 = 1;

/// The fade scale of a door drawn open (`s_doorOpenModelValue` 0x00C0CBC8): the game draws Redcliffe's open gate at
/// this opacity, and the shut one opaque.
pub const OPEN_DOOR_ALPHA: f32 = 0.6;

/// Whether `o` is a door: a placeable whose BaseType byte (+0x638, [`base_type`]) is [`DOOR_BASE_TYPE`], the one test
/// the exe makes wherever it asks (`UpdateDoorCollision` 0x0074E850, `ApplyWalkPatch` 0x0074DBA0,
/// `UpdateInteractionMarker` 0x0074CABA, `HasLosMask` 0x0074D28E, `ForScript_SetPlaceableState` 0x0074F9FD, the trigger
/// report 0x007E979A, the LOD manager 0x00617240, ApproachMelee 0x007AA89C). False for anything not a placeable.
pub fn is_door(world: &World, data: &dyn Data, o: u32) -> bool {
    base_type(world, data, o) == DOOR_BASE_TYPE
}

/// `CCPlaceable::DoorBlocks` (0x0074BCC0): active (the byte, +0x2C5), with a state table, and its 16-bit state's
/// (+0x658) BlockVis set. What the rooms' sight asks live, and what the door's collision and fade follow.
pub fn door_blocks(world: &World, data: &dyn Data, o: u32) -> bool {
    let Some(entity) = world.entity_of(o) else {
        return false;
    };
    let ecs = world.ecs();
    ecs.get::<Object>(entity).is_some() && door_blocks_sight(ecs.get(entity), ecs.get(entity), ecs.get(entity), data)
}

/// The live sight test for a registered door, from its placeable, activity and model components.
pub fn door_blocks_sight(
    placeable: Option<&Placeable>,
    activity: Option<&Activity>,
    model: Option<&ModelState>,
    data: &dyn Data,
) -> bool {
    let (Some(placeable), Some(model)) = (placeable, model) else {
        return false;
    };
    activity.is_some_and(|a| a.active)
        && data
            .placeable_state(model.appearance, i32::from(placeable.state() as u16))
            .is_some_and(|cells| StateRow::from_cells(cells).blocks_sight())
}

fn is_scene_mode(world: &World) -> bool {
    matches!(
        world.game_mode_controller().mode(),
        GameMode::Dialog | GameMode::Cutscene
    )
}

/// `CCPlaceable::UpdateDoorCollision(inScene)` (0x0074E850), for a door only: its fade scale (the object's one,
/// `SetFadeScale` through the holder's slot 0x5C) becomes [`OPEN_DOOR_ALPHA`] when it does not block and either
/// `in_scene` is set or the game is in neither a conversation nor a cutscene, else 1.0. The collision the same
/// answer gives (`SetCollisionBlocking` 0x0074D350) is the host's physics.
pub(crate) fn update_door_collision(game: &mut Game<'_>, o: u32, in_scene: bool) {
    if !is_door(game.world, game.tables, o) {
        return;
    }
    let blocks = door_blocks(game.world, game.tables, o);
    if let Some(p) = game.world.placeable_mut(o) {
        p.collision_opened_by_death = false; // `SetCollisionBlocking(DoorBlocks())`: the state's mask again
    }
    let scene_mode = is_scene_mode(game.world);
    let open = !blocks && (in_scene || !scene_mode);
    if let Some(p) = game.world.model_state_mut(o) {
        p.fade_scale = if open { OPEN_DOOR_ALPHA } else { 1.0 };
    }
}

/// Part of `GameModeController::ShowRoofsForScene` (0x006403F0), the doors' side (the roofs' is
/// [`crate::game_modes::roof_fade::RoofFade::show_roofs_for_scene`]): every placeable of the controlled creature's
/// area has its door collision and fade written again, with `in_scene` set only when the scene ends (`restore`) while
/// the mode is still a conversation or a cutscene: so a door is drawn opaque through a scene and by its state after
/// it. The host runs this for each [`crate::game_modes::roof_fade::ShowRoofsForScene`] told, where the scene modes
/// call it.
pub fn show_doors_for_scene(game: &mut Game<'_>, restore: bool) {
    let scene_mode = is_scene_mode(game.world);
    let area = crate::game::party::player::controlled_area(game.world);
    if game
        .world
        .get(area)
        .is_none_or(|o| o.kind != crate::world::state::object::ObjectType::Area)
    {
        return;
    }
    for o in game.world.ids() {
        if game.world.placeable(o).is_some() && game.world.place(o).is_some_and(|p| p.area == area) {
            update_door_collision(game, o, scene_mode && restore);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::carry_out::use_object;
    use crate::math::Vec3;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::world::objects::placeable::contract_support::{
        CHEST, CLOSE, CLOSED, DESTROY, DESTROYED, DOOR, DOORS, EVENT_USE, LOCKED, OPEN, OPENED, OPENED_AWAY,
        REMOVED_DOOR, action_result, destroy_due, doors, events, interactive, placeable, set_state, stage, standing_of,
    };
    use crate::world::objects::placeable::{placeable_action, placeable_animation_done};
    use crate::world::objects::placeables::set_placeable_current_health;
    use crate::world::state::object::ObjectType;

    /// When a door's sight-blocking state is queried, it shall block only when active (`+0x2C5 == 1`, ignoring
    /// `deactivating`), on a placeable with a state table, and with its 16-bit state's `BlockVis` set.
    /// [`CCPlaceable::DoorBlocks` 0x0074BCC0: 0x0074BCC0, 0x0074BCC9, 0x0074BCD3, 0x0074BCDD;
    /// `PlaceableStateTable::BlocksSight` 0x00A3BAC0]
    #[test]
    fn door_blocks_0x0074bcc0_checks_active_byte_and_16_bit_state_row_on_placeables_only() {
        for (state, active, deactivating, blocks) in [
            (CLOSED, true, false, true),
            (CLOSED, true, true, true),
            (CLOSED, false, false, false),
            (LOCKED, true, false, true),
            (OPENED, true, false, false),
            (0x1_0000, true, false, true),
            (0x1_0002, true, false, false),
            (-1, true, false, false),
        ] {
            let (mut w, door, _) = stage(DOOR, state);
            let activity = w.activity_mut(door).unwrap();
            activity.active = active;
            activity.deactivating = deactivating;
            assert_eq!(
                door_blocks(&w, &DOORS, door),
                blocks,
                "{state:#x} active={active} deactivating={deactivating}"
            );
        }

        let (mut w, door, user) = stage(DOOR, CLOSED);
        // Non-placeable (creature) or missing state table never blocks.
        w.model_state_mut(user).unwrap().appearance = DOOR;
        assert!(!door_blocks(&w, &DOORS, user));
        assert!(!door_blocks(&w, &crate::game::NO_TABLES, door));
    }

    /// When door collision/fade updates or a scene begins/ends, only doors (`BaseType == 1`) in the controlled
    /// creature's valid area shall update `fade_scale` to `0.6` when open outside Dialog/Cutscene (or `in_scene` set)
    /// and `1.0` otherwise, doing nothing when no area is controlled. [`CCPlaceable::UpdateDoorCollision` 0x0074E850:
    /// 0x0074E854, 0x0074E85E, 0x0074E87B..0x0074E8BF; `s_doorOpenModelValue` 0x00C0CBC8;
    /// `GameModeController::ShowRoofsForScene` 0x006403F0: 0x00640456..0x00640480]
    #[test]
    fn update_door_collision_0x0074e850_and_show_doors_0x006403f0_respect_base_type_mode_and_area() {
        let (mut w, area) = crate::test_support::world();
        let other_area = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let door_here = placeable(&mut w, area, DOOR, OPENED);
        let door_elsewhere = placeable(&mut w, other_area, DOOR, OPENED);
        let unplaced_door = placeable(&mut w, OBJECT_INVALID, DOOR, OPENED);
        let chest = placeable(&mut w, area, CHEST, OPENED);

        w.model_state_mut(chest).unwrap().fade_scale = 0.25;
        w.model_state_mut(door_elsewhere).unwrap().fade_scale = 0.25;
        w.model_state_mut(unplaced_door).unwrap().fade_scale = 0.25;

        // An open door in Explore fades to 0.6 (s_doorOpenModelValue).
        show_doors_for_scene(&mut doors(&mut w).game, false);
        assert_eq!(w.model_state(door_here).unwrap().fade_scale, 0.6);
        assert_eq!(w.model_state(chest).unwrap().fade_scale, 0.25, "not a door");
        assert_eq!(w.model_state(door_elsewhere).unwrap().fade_scale, 0.25, "other area");
        assert_eq!(w.model_state(unplaced_door).unwrap().fade_scale, 0.25, "unplaced");

        set_state(&mut w, chest, CLOSED);
        assert_eq!(w.model_state(chest).unwrap().fade_scale, 0.25, "a chest changing state");

        // Dialog / Cutscene mode: restore=false sets opaque 1.0, restore=true restores 0.6.
        for mode in [GameMode::Dialog, GameMode::Cutscene] {
            w.game_mode_controller_mut().set_mode_for_test(mode);
            show_doors_for_scene(&mut doors(&mut w).game, false);
            assert_eq!(w.model_state(door_here).unwrap().fade_scale, 1.0, "{mode:?} start");
            show_doors_for_scene(&mut doors(&mut w).game, true);
            assert_eq!(w.model_state(door_here).unwrap().fade_scale, 0.6, "{mode:?} end");
        }

        // No controlled creature (`controlled_area == OBJECT_INVALID`): GetControlledCreatureArea is null,
        // so even an unplaced door whose area is OBJECT_INVALID is left untouched.
        w.party_state_mut().selection.put(&[]);
        w.game_mode_controller_mut().set_mode_for_test(GameMode::Explore);
        show_doors_for_scene(&mut doors(&mut w).game, false);
        assert_eq!(w.model_state(unplaced_door).unwrap().fade_scale, 0.25);
    }

    /// When a door is opened and closed through `UseObject` and `SetPlaceableActionResult`, it shall mark `door_moving`
    /// (`+0x6B0`) during the transition, clear it on animation done, update `door_blocks` and `fade_scale` while in an
    /// area, and skip `UpdateDoorCollision` when outside an area. [`CSSubActionHandler::UseObject` 0x007A78F0;
    /// `CCPlaceable::ForScript_SetPlaceableActionResult` 0x0074FC10; `CCPlaceable::ForScript_SetPlaceableState`
    /// 0x0074F9D0: 0x0074F9FD, 0x0074FA06, 0x0074FB33..0x0074FB3D; `CCPlaceable::OnAnimationEvent` 0x0074C360 case 13
    /// at 0x0074C6DD]
    #[test]
    fn door_open_close_0x0074f9d0_transitions_state_blocking_fade_and_moving() {
        let (mut w, door, user) = stage(DOOR, CLOSED);
        assert!(is_door(&w, &DOORS, door));
        assert!(door_blocks(&w, &DOORS, door));
        assert_eq!(placeable_action(&w, &DOORS, door, 0), OPEN);

        // User opens the door (with variation = false -> OPENED, variation = true -> OPENED_AWAY).
        assert_eq!(use_object(&mut w, &DOORS, door, user, OPEN), 1);
        assert_eq!(events(&mut w, EVENT_USE).len(), 1);
        action_result(&mut w, door, OPEN, true, false);
        assert_eq!(w.placeable(door).unwrap().state(), OPENED);
        assert!(w.placeable(door).unwrap().door_moving());
        assert!(w.placeable(door).unwrap().transition_playing());
        assert!(!door_blocks(&w, &DOORS, door));
        assert_eq!(w.model_state(door).unwrap().fade_scale, 0.6);
        assert_eq!(placeable_action(&w, &DOORS, door, 0), CLOSE);

        // Animation done (event 13) clears door_moving and transition_playing.
        placeable_animation_done(&mut w, &DOORS, door);
        assert!(!w.placeable(door).unwrap().door_moving());
        assert!(!w.placeable(door).unwrap().transition_playing());

        w.model_state_mut(door).unwrap().fade_scale = 0.25;
        // Closing the door restores blocking and opaque fade_scale.
        assert_eq!(use_object(&mut w, &DOORS, door, user, CLOSE), 1);
        action_result(&mut w, door, CLOSE, true, false);
        assert_eq!(w.placeable(door).unwrap().state(), CLOSED);
        assert!(door_blocks(&w, &DOORS, door));
        assert_eq!(w.model_state(door).unwrap().fade_scale, 1.0);

        // Opening with variation swings to OPENED_AWAY.
        assert_eq!(use_object(&mut w, &DOORS, door, user, OPEN), 1);
        action_result(&mut w, door, OPEN, true, true);
        assert_eq!(w.placeable(door).unwrap().state(), OPENED_AWAY);
        assert!(!door_blocks(&w, &DOORS, door));

        // Outside an area (GetArea() == NULL at 0x0074FB33), SetPlaceableState skips UpdateDoorCollision.
        let mut w_out = World::default();
        let unplaced = placeable(&mut w_out, OBJECT_INVALID, DOOR, CLOSED);
        w_out.model_state_mut(unplaced).unwrap().fade_scale = 0.25;
        set_state(&mut w_out, unplaced, OPENED);
        assert_eq!(w_out.placeable(unplaced).unwrap().state(), OPENED);
        assert_eq!(w_out.model_state(unplaced).unwrap().fade_scale, 0.25);
    }

    /// When a door is bashed (`DESTROY = 4`) or reduced to health `<= 0`, non-plot doors shall allow `DESTROY`, become
    /// non-blocking/non-interactive with `fade_scale = 0.6` in the destroyed state, and `RemoveWhenDead` doors shall
    /// become non-interactive at health `<= 0` and queue destruction `3000 ms` after animation done, while plot doors
    /// suppress `DESTROY`. [`CCPlaceable::GetAction` 0x0074C720: 0x0074C744; `ForScript_SetPlaceableState` 0x0074F9D0:
    /// 0x0074FB8E..0x0074FBA1; `CCPlaceable::SetCurrentHealth` 0x0074E8E0; `CCPlaceable::OnAnimEventAnimationDone`
    /// 0x0074D200: 0x0074D22D]
    #[test]
    fn door_bash_0x0074c744_and_0x0074e8e0_destroys_non_plot_doors_and_clears_collision() {
        // Plot door hides DESTROY (action index 1) and rejects bash use.
        let (mut w, plot_door, user) = stage(DOOR, CLOSED);
        standing_of(&mut w, plot_door).protection.plot = true;
        assert_eq!(placeable_action(&w, &DOORS, plot_door, 1), 0);
        assert_eq!(use_object(&mut w, &DOORS, plot_door, user, DESTROY), -1);

        // Non-plot door allows bash (DESTROY) -> DESTROYED state: non-blocking, fade 0.6, non-interactive.
        let (mut w, door, user) = stage(DOOR, CLOSED);
        assert_eq!(placeable_action(&w, &DOORS, door, 1), DESTROY);
        assert_eq!(use_object(&mut w, &DOORS, door, user, DESTROY), 1);
        action_result(&mut w, door, DESTROY, true, false);
        assert_eq!(w.placeable(door).unwrap().state(), DESTROYED);
        assert!(!door_blocks(&w, &DOORS, door));
        assert_eq!(w.model_state(door).unwrap().fade_scale, 0.6);
        assert!(!interactive(&w, door), "no actions offered -> non-interactive");

        // Bashing health <= 0 on a RemoveWhenDead door clears interactive and schedules 3000ms (3.0 s) destroy on anim done.
        let (mut w, removable, _) = stage(REMOVED_DOOR, CLOSED);
        set_placeable_current_health(&mut doors(&mut w).game, removable, 0);
        assert_eq!(w.health_of(removable), 0);
        assert!(!interactive(&w, removable));
        assert!(destroy_due(&w, removable).is_none());
        placeable_animation_done(&mut w, &DOORS, removable);
        assert_eq!(destroy_due(&w, removable), Some(3.0));
    }
}
