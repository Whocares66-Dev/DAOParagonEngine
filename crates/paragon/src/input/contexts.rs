//! Which of the gate's groups are on (modes.rs), kept as the engine keeps them (read for #352):
//!
//! - **The game mode's** ([`Slot::GameMode`]): each mode's Enter puts its group and its Leave takes it if it is still
//!   there. The conversation's goes on at its first line (`Conversation::PlayLine` → 0x00691716), not on entering
//!   the mode. Loading has none. CharGen's Leave takes only `GameModeCharGen`, so the level-up's stays until the
//!   next mode's Enter replaces it; Paragon's level-up does not enter that mode yet, so its group is never put. The combat mode runs the explore mode's Enter and Leave.
//! - **`PostCutsceneInputFilter`**: the explore (or combat) mode's Enter after a conversation or a cutscene sets a timer
//!   of 2 s (0x00C35E78, 0x0070E9B4) and pushes the group; the mode's update pops it when the timer runs out
//!   (0x0071300F), and its Leave (0x00711640).
//! - **The cursor's** ([`Slot::Cursor`]), each frame: in the explore and combat modes `UpdateInputContext`
//!   (0x00710120) puts the first that holds of mouse-look, a box being dragged, the interface, the aim, nothing under
//!   the cursor, and what is under it; in the other modes 0x00694730 only puts `CursorOverGUI` over the interface and
//!   takes it off it, so what the explore mode left stays.
//! - **The interface's** ([`Slot::Interface`] and the set): what the movies ask by fscommand ([`ContextCommand`]),
//!   applied at the next frame's start.

use super::modes::InputModes;
use crate::input::controls::{DragBox, Orbit, UnderCursor};
use crate::scripting::ScriptWorld;
use bevy::prelude::*;
use paragon_core::GameMode;
use paragon_core::input::contexts::ContextCommand;
use paragon_core::input::contexts::{
    POST_CUTSCENE_FILTER_SECONDS, apply, explore_enter_clears_cursor, mode_group, training_group,
};
use paragon_core::input::modes::Slot;
use paragon_core::input::tables::Group;
use paragon_core::mode_effects::{enter_clears_pull_in, loading_enter_retargets_camera};
use std::sync::{Arc, Mutex};

/// The movies' commands since the last frame, shared with the interface's hosts (gui.rs), which run apart.
#[derive(Resource, Clone, Default)]
pub struct ContextCommands(Arc<Mutex<Vec<ContextCommand>>>);

#[cfg_attr(not(feature = "gui"), allow(dead_code))]
impl ContextCommands {
    pub fn send(&self, command: ContextCommand) {
        self.0.lock().unwrap().push(command);
    }
}

/// The movies' commands applied, in the order they came ([`apply`]).
pub fn interface(commands: Res<ContextCommands>, mut modes: ResMut<InputModes>) {
    let commands = std::mem::take(&mut *commands.0.lock().unwrap());
    for command in commands {
        debug!("input context: {command:?}");
        apply(&mut modes, command);
    }
}

/// The mode the slot last followed, and the post-cutscene filter's time left.
#[derive(Resource, Debug, Default)]
pub struct ModeContext {
    mode: Option<GameMode>,
    filter_left: f32,
    /// The tutorial's mode as the last frame saw it (`SetTrainingMode`'s session).
    training: i32,
}

/// The game mode's group, on the mode's change (`GameModeController::SwitchMode` 0x00641D30 calls the old mode's Leave at 0x00641DB0 and
/// the new one's Enter at 0x00641E8B); the conversation's on its first line; the post-cutscene filter.
pub fn game_mode(
    world: Res<ScriptWorld>,
    lines: Res<crate::conversation::dialogue::Dialogue>,
    time: Res<Time>,
    mut context: ResMut<ModeContext>,
    mut modes: ResMut<InputModes>,
    mut camera: MessageWriter<crate::camera::CameraTarget>,
    mut clip: ResMut<crate::camera::projection::SceneClip>,
    mut orbit: ResMut<Orbit>,
) {
    let w = &world.0;
    let mode = w.interface.game_mode;
    if context.mode != Some(mode) {
        let previous = context.mode;
        // The fly camera's Enter (0x0076D4A0) and Leave (0x0076D560) set the scene camera's clip planes.
        if let Some((near, far)) = paragon_core::mode_effects::fly_cam_clip_change(previous, mode) {
            *clip = crate::camera::projection::SceneClip { near, far };
        }
        // `GameModeMovie::Leave` 0x006DBE20 calls `GameModeController::RequestCameraReset` (0x006DBE46) before the mode's own
        // leave, and the cutscene's leave does too: the explore camera is reset behind its creature as an entered one is.
        if previous.is_some_and(paragon_core::mode_effects::leave_resets_camera) {
            camera.write(crate::camera::CameraTarget::Entered);
        }
        // The loading mode's, character creation's and the dialogue mode's enters turn the camera's collision off
        // (`CameraRig::SetCollisionMode(0, true)` 0x006C2890, at 0x006C596D, 0x00719675 and 0x0068FEDB), which clears the pull-in.
        if enter_clears_pull_in(mode) {
            camera.write(crate::camera::CameraTarget::ClearPullIn);
        }
        // `GameModeLoading::Enter` (0x006C5950): a load of kind 3 entered from a dialogue or a cutscene re-targets the camera at
        // the controlled creature (0x006C59BB).
        if mode == GameMode::Loading {
            let (left, kind) = (previous.unwrap_or(GameMode::Explore), w.interface.loading_kind);
            let retarget = loading_enter_retargets_camera(left, kind); // CALL SetTarget 0x007EE840 at 0x006C59C3, CameraRig::Update 0x006C4C60 at 0x006C59F5
            if retarget {
                camera.write(crate::camera::CameraTarget::Entered);
            }
        }
        // The old mode's Leave: its group taken if still there (CharGen's takes only `GameModeCharGen`, the name at 0x00B12FF0
        // pushed at 0x007196B7 for the `Deactivate` at 0x007196E6, so a level-up's group stays until the next enter replaces it).
        if let Some(group) = previous.and_then(|m| mode_group(m, false)) {
            modes.deactivate(Slot::GameMode, group);
        }
        if previous.is_some_and(GameMode::is_explore_or_combat) {
            // `GameModeExplore::Leave` (0x00711480) pops the group and leaves `s_postCutsceneInputFilterTimer` as it is.
            modes.pop(Group::PostCutsceneInputFilter);
        }
        // The new mode's Enter: its group, but the conversation's, which waits for its first line; character creation's is the
        // level-up's where its level-up byte is set (+0x84, the test at 0x00719575).
        if mode != GameMode::Dialog
            && let Some(group) = mode_group(mode, w.interface.chargen.level_up)
        {
            modes.activate(Slot::GameMode, group);
        }
        // Explore's Enter (0x0070E820): a previous mode of 4 or 5 (0x0070E96B, 0x0070E970) sets the timer, and the group is pushed
        // whenever the timer is above 0, so a timer left from an earlier entry pushes it again.
        if mode.is_explore_or_combat() {
            if previous.is_some_and(GameMode::is_dialog_or_cutscene) {
                context.filter_left = POST_CUTSCENE_FILTER_SECONDS;
            }
            if context.filter_left > 0.0 {
                modes.push(Group::PostCutsceneInputFilter); // CALL Push 0x00890D40 at 0x0070E9B4
            }
            // Entered from any other mode, the pre-move byte is cleared (0x0070E943). The look target it forgets there
            // (0x0070E93E) is already gone: leaving explore or combat cleared it (creature/lookat.rs, `controlled_look`).
            if explore_enter_clears_cursor(previous.unwrap_or(GameMode::Invalid)) {
                orbit.disarm();
            }
        }
        // Explore's Enter pushes it while the mode is set (`Push` 0x00890D40 at 0x00692FBE).
        let set = w.interface.training_mode;
        let enter = training_group(true, mode, set, context.training); // 0x00692E90 at 0x00692F7B
        if enter == Some(true) {
            modes.push(Group::TrainingTutorialMode); // 0x00890D40 at 0x00692FBE
        }
        context.mode = Some(mode);
    }
    let training = w.interface.training_mode;
    let edge = training_group(false, mode, training, context.training); // 0x00692E90 at 0x00692F7B
    match edge {
        Some(true) => modes.push(Group::TrainingTutorialMode), // Push 0x00890D40, called at 0x00692FBE
        Some(false) => modes.pop(Group::TrainingTutorialMode), // Pop 0x0088F8B0, called at 0x006930A2
        None => {}
    }
    context.training = training;
    // Paragon's conversation shows its first line as it starts playing.
    if mode == GameMode::Dialog && lines.is_playing() {
        modes.activate(Slot::GameMode, Group::GameModeDialog);
    }
    // The timer runs in `GameModeExplore::Update` (0x00712F90, which `GameModeCombat::Update` 0x0076E6C0 calls at 0x0076E6C8) only.
    if mode.is_explore_or_combat() && context.filter_left != 0.0 {
        context.filter_left -= time.delta_secs();
        if context.filter_left <= 0.0 {
            modes.pop(Group::PostCutsceneInputFilter);
            context.filter_left = 0.0; // stored back to 0 after the pop, as `Update` does
        }
    }
}

/// Runs `CCCreature::RefreshInputEffectGroups` (0x0069F200, [`paragon_core::refresh_input_effect_groups`]) on the input
/// modes for each creature core asks it of ([`paragon_core::take_input_group_refreshes`]). Between the asks the groups stay.
pub fn effect_groups(
    mut world: ResMut<ScriptWorld>,
    install: Option<Res<crate::world::level::Install>>,
    mut modes: ResMut<InputModes>,
) {
    let refreshes = paragon_core::take_input_group_refreshes(&mut world.0);
    let w = &world.0;
    let data = install
        .as_ref()
        .map(|i| crate::scripting::install_data::InstallData::new(&i.0, None));
    for id in refreshes {
        let data = data.as_ref().map(|d| d as &dyn paragon_core::Data);
        paragon_core::refresh_input_effect_groups(w, data, id, &mut modes.0);
    }
}

/// The cursor's group each frame (`UpdateInputContext` 0x00710120 in the explore and combat modes, 0x00694730 in the
/// others).
///
/// It also writes the pre-move byte `s_movePressed` as the exe does: cleared while the camera looks (0x0071016C) or a box is
/// dragged (0x00710191), while an ability is aimed (0x007101B6), and, after any other choice, when the pick's ground record
/// (+0xD0) is not there or not walkable (+0xD4: 0x007108D9), as [`UnderCursor::Ground`] says it is.
///
/// A creature's byte (+0x4E8)+0xC is read as its hostility to the controlled creature, and the interface's slot 0x11C as the
/// pointer being over it.
pub fn cursor(
    world: Res<ScriptWorld>,
    under: Res<UnderCursor>,
    over: Res<crate::ui::hud::PointerOverGui>,
    mut orbit: ResMut<Orbit>,
    drag: Res<DragBox>,
    targeting: Res<crate::input::aim::AbilityTargeting>,
    pick: crate::input::aim::PickPoint,
    mut modes: ResMut<InputModes>,
) {
    let w = &world.0;
    if !w.interface.game_mode.is_explore_or_combat() {
        orbit.move_context = false;
        if over.over {
            modes.activate(Slot::Cursor, Group::CursorOverGUI);
        } else {
            modes.deactivate(Slot::Cursor, Group::CursorOverGUI);
        }
        return;
    }
    let object = match *under {
        UnderCursor::Object(id) => w.get(id).map(|o| (id, o)),
        _ => None,
    };
    // The two early exits (0x00710161, 0x007101C1) clear the byte and leave it so; the rest end with the ground test below.
    let early = orbit.latched || drag.dragging();
    if early || targeting.is_in_targeting_mode() {
        // 0x0071016C, 0x00710191 and 0x007101B6: `s_movePressed = 0`.
        orbit.disarm();
    }
    let group = if orbit.latched {
        Group::CursorLookMode
    } else if drag.dragging() {
        Group::DragSelectMode
    } else if over.over && object.is_none() {
        if targeting.is_in_targeting_mode() {
            Group::TargetingModeOverGUI
        } else {
            Group::CursorOverGUI
        }
    } else if let Some(aim) = targeting.aim.as_ref() {
        // 0x007102F6: `AimRecordValid(pick record, TargetType)` first (walkable ground with the ground bit, or an object taken),
        // then `ValidTarget(object, TargetType)` (0x00710319).
        let portrait = over.targeted_player.filter(|id| w.get(*id).is_some());
        let valid = pick.record_valid(w, aim, portrait)
            || object.is_some_and(|(id, _)| paragon_core::targeting_rules::valid_target(w, id, aim.target_type));
        if valid {
            Group::TargetingModeOverValidTarget
        } else {
            Group::TargetingModeOverInvalidTarget
        }
    } else {
        match object {
            None => match *under {
                UnderCursor::Ground { walkable: true, .. } => Group::CursorOverStaticGeometry,
                _ => Group::CursorOverNull,
            },
            Some((id, o)) if o.kind == paragon_core::ObjectType::Creature => {
                let controlled = paragon_core::controlled(w);
                // 0x0071049D: a creature that is not the controlled one and is dead (slot 0x1D0, `CCCreature::IsDead`) is
                // `CursorOverUsableObject`, before the party and the hostility are asked.
                let party = id == controlled || paragon_core::members_in_order(w).contains(&id);
                if id != controlled && w.creature_dead(id) {
                    Group::CursorOverUsableObject
                } else if party {
                    if over.over {
                        Group::CursorOverPortrait
                    } else {
                        Group::CursorOverPartyMember
                    }
                } else if paragon_core::hostile_to(w, controlled, id) {
                    Group::CursorOverHostileNPC
                } else {
                    Group::CursorOverFriendlyNPC
                }
            }
            Some((_, o)) if o.kind == paragon_core::ObjectType::Placeable => {
                // 0x00710712: the placeable's byte +0x42C, which every object's constructor makes 1 (0x006999AF `MOV byte ptr
                // [ESI+0x42c], 1`) until a template or a script gives it another.
                if o.state.get("interactive").copied().unwrap_or(1) != 0 {
                    Group::CursorOverUsableObject
                } else {
                    Group::CursorOverNull
                }
            }
            Some(_) => Group::CursorOverNull,
        }
    };
    orbit.move_context = matches!(group, Group::CursorOverNull | Group::CursorOverStaticGeometry);
    // 0x007108D9: `s_movePressed = 0` unless both the ground record (+0xD0) and its walkable byte (+0xD4) are set.
    if !early && !matches!(*under, UnderCursor::Ground { walkable: true, .. }) {
        orbit.disarm();
    }
    modes.activate(Slot::Cursor, group);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: a training session's number.
    const SESSION: i32 = 3;

    /// The mode's group system alone, the frame's delta 0, the world in `mode`.
    fn app(mode: GameMode) -> App {
        let mut app = App::new();
        let mut world = paragon_core::World::default();
        world.interface.game_mode = mode;
        app.insert_resource(ScriptWorld(world))
            .init_resource::<crate::conversation::dialogue::Dialogue>()
            .init_resource::<Time>()
            .init_resource::<ModeContext>()
            .init_resource::<InputModes>()
            .init_resource::<crate::camera::projection::SceneClip>()
            .init_resource::<Orbit>()
            .add_message::<crate::camera::CameraTarget>()
            .add_systems(Update, game_mode);
        app.update();
        app
    }

    fn enter(app: &mut App, mode: GameMode) {
        app.world_mut().resource_mut::<ScriptWorld>().0.interface.game_mode = mode;
        app.update();
    }

    fn filtered(app: &App) -> bool {
        app.world()
            .resource::<InputModes>()
            .is_pushed(Group::PostCutsceneInputFilter)
    }

    /// `GameModeExplore::Enter` after a conversation (4, 0x0070E96B) sets the timer and pushes the filter (0x0070E9B4).
    #[test]
    fn game_mode_explore_enter_0x0070e820_pushes_the_filter_after_a_dialogue() {
        let mut app = app(GameMode::Dialog);
        enter(&mut app, GameMode::Explore);
        assert!(filtered(&app));
    }

    /// From a mode not 4 or 5 the filter is pushed only with the timer still above 0 (0x0070E983-0x0070E990): none left,
    /// none pushed; left from an earlier entry (the timer runs only in explore's update), pushed again.
    #[test]
    fn game_mode_explore_enter_0x0070e820_pushes_the_filter_again_while_its_timer_is_left() {
        let mut app = app(GameMode::Gui);
        enter(&mut app, GameMode::Explore);
        assert!(!filtered(&app), "no timer left");
        enter(&mut app, GameMode::Cutscene);
        enter(&mut app, GameMode::Explore);
        enter(&mut app, GameMode::Gui);
        assert!(!filtered(&app), "the leave pops it (0x00711640)");
        enter(&mut app, GameMode::Explore);
        assert!(filtered(&app), "the 2 s are still left");
    }

    /// `GameModeExplore::Update` (0x00712F90, 0x00712FD4 to 0x00713023): the filter's timer loses each frame's dt; while it is
    /// above 0 the filter stays, and the frame that leaves it at 0 pops the group.
    #[test]
    fn game_mode_explore_update_0x00712f90_pops_the_filter_when_its_timer_runs_out() {
        let mut app = app(GameMode::Cutscene);
        enter(&mut app, GameMode::Explore);
        assert!(filtered(&app));
        let half = std::time::Duration::from_secs_f32(POST_CUTSCENE_FILTER_SECONDS / 2.0);
        app.world_mut().resource_mut::<Time>().advance_by(half);
        app.update();
        assert!(filtered(&app), "half the time left");
        app.world_mut().resource_mut::<Time>().advance_by(half);
        app.update();
        assert!(!filtered(&app), "at 0 the group is popped");
        // Stored back at 0: a later frame, and a later entry from a mode not 4 or 5, push nothing.
        app.update();
        enter(&mut app, GameMode::Gui);
        enter(&mut app, GameMode::Explore);
        assert!(!filtered(&app));
    }

    /// The enter pushes `TrainingTutorialMode` while a training is under way (0x0070EA6D), the session begun in another mode.
    #[test]
    fn game_mode_explore_enter_0x0070e820_pushes_the_training_group() {
        let mut app = app(GameMode::Gui);
        app.world_mut().resource_mut::<ScriptWorld>().0.interface.training_mode = SESSION;
        app.update();
        assert!(
            !app.world()
                .resource::<InputModes>()
                .is_pushed(Group::TrainingTutorialMode)
        );
        enter(&mut app, GameMode::Explore);
        assert!(
            app.world()
                .resource::<InputModes>()
                .is_pushed(Group::TrainingTutorialMode)
        );
    }
}
