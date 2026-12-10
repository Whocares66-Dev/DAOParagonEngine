//! Per-frame cursor selection (`GameModeExplore::UpdateCursorShape` 0x0070F600) and resolution.

use super::ResetCursor;
use super::assets::CursorWindow;
use crate::input::controls::UnderCursor;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::input::InputState;
use paragon_core::input::cursor::{
    Early, Idle, ModeCursor, Picked, STANDARD, early, explore_pick, set_cursor, update_cursor_shape,
};
use paragon_core::world::state::object::{Object, ObjectType};
use paragon_core::world::state::object_table::Objects;

/// What the cursor reads from the input, the current mode and the pointer.
#[derive(SystemParam)]
pub(super) struct ChooseFrame<'w, 's> {
    window: CursorWindow<'w, 's>,
    time: Res<'w, Time>,
    idle: Local<'s, Idle>,
    under: Res<'w, UnderCursor>,
    over: ResMut<'w, crate::ui::hud::PointerOverGui>,
    buttons: Res<'w, crate::input::controls::MouseButtons>,
    mouse: Res<'w, ButtonInput<MouseButton>>,
    inputs: Res<'w, crate::input::Inputs>,
    camera: Option<Res<'w, crate::camera::GameCamera>>,
    install: Res<'w, crate::world::level::Install>,
    mode: Res<'w, GameModeController>,
    input: ResMut<'w, InputState>,
    table: Res<'w, Objects>,
    objects: Query<'w, 's, &'static Object>,
    resets: MessageReader<'w, 's, ResetCursor>,
    switches: MessageReader<'w, 's, StateTransitionEvent<paragon_core::gui::GameMode>>,
    focused: MessageReader<'w, 's, bevy::window::WindowFocused>,
    moved: MessageReader<'w, 's, bevy::window::WindowMoved>,
    resized: MessageReader<'w, 's, bevy::window::WindowResized>,
    was_in_client: Local<'s, bool>,
    was_held: Local<'s, bool>,
}

/// What the explore and combat modes' choice (0x0070F600) reads of the inputs and the pointer.
struct PickInputs {
    under: UnderCursor,
    over_gui: bool,
    portrait: Option<u32>,
    panning: Option<bool>,
    selecting: bool,
    pressed: bool,
    secondary: bool,
    act_down: bool,
}

enum CursorRequest {
    Name(&'static str),
    Object(u32),
    Aim {
        aim: paragon_core::input::aim::Aim,
        portrait: Option<u32>,
    },
}

struct CursorActionHost<'a> {
    data: crate::scripting::install_data::InstallData<'a>,
    talker: Option<u32>,
}

impl paragon_core::gui::explore_actions::ActionHost for CursorActionHost<'_> {
    fn data(&self) -> Option<&dyn paragon_core::world::game::Data> {
        Some(&self.data)
    }

    fn has_conversation(&self, creature: u32) -> bool {
        self.talker == Some(creature)
    }
}

/// The frame's cursor (0x0070F600), set on the window whenever the requested image changes (0x00415490).
pub(super) fn choose(frame: Option<ChooseFrame>) {
    use paragon_core::input::tables::NumberedInput;

    let Some(mut f) = frame else { return };
    f.window.begin_frame();
    let shape = update_cursor_shape(f.mode.mode());
    let entered = f
        .switches
        .read()
        .filter(|switch| switch.entered.is_some_and(paragon_core::gui::GameMode::has_enter))
        .count();
    let at = f.inputs.axis_pair(NumberedInput::CursorPosition);
    if entered > 0 {
        f.idle.enter(at);
    }
    let in_client = f
        .window
        .windows
        .iter()
        .any(|(_, window)| window.cursor_position().is_some());
    let held = f.camera.as_ref().is_some_and(|c| c.cursor_held);
    let regained_focus = f.focused.read().any(|event| event.focused);
    let window_moved = f.moved.read().next().is_some();
    let window_resized = f.resized.read().next().is_some();
    if (in_client && !*f.was_in_client)
        || (!held && *f.was_held)
        || regained_focus
        || window_moved
        || window_resized
        || entered > 0
    {
        f.window.mark_stale();
    }
    *f.was_in_client = in_client;
    *f.was_held = held;
    let ended = f.input.bypass_change_detection().aim.take_ended_cursor();
    if ended.is_some() {
        f.input.set_changed();
    }
    let interface = &f.over.cursor;
    for name in ended.into_iter().chain(f.resets.read().map(|_| STANDARD)) {
        f.window.apply(set_cursor(name, interface), in_client, held);
    }
    if !f.over.asked.is_empty() {
        let over = &mut *f.over;
        for name in over.asked.drain(..) {
            f.window.apply(set_cursor(&name, &over.cursor), in_client, held);
        }
    }

    let inputs = PickInputs {
        under: *f.under,
        over_gui: f.over.over,
        portrait: f.over.targeted_player,
        panning: panning(&f.inputs, f.camera.as_deref()),
        selecting: f.inputs.is_down(NumberedInput::PreSelection),
        pressed: f.inputs.is_down(NumberedInput::PrePerformAbility),
        secondary: f.inputs.is_down(NumberedInput::ShowSecondaryInteraction),
        act_down: f.mouse.pressed(f.buttons.act),
    };
    let request = match shape {
        ModeCursor::Pick => pick_cursor(&f, &inputs, in_client && !held),
        ModeCursor::Idle => f.idle.step(at, f.time.delta_secs()).map(CursorRequest::Name),
        _ => Some(CursorRequest::Name("")),
    };
    match request {
        Some(CursorRequest::Object(id)) => {
            let install = f.install.0.clone();
            f.window.commands.queue(move |world: &mut World| {
                // The action rule also refreshes placeable labels (0x006A8860).
                let rules = paragon_core::world::World::from_ecs_mut(world);
                let host = CursorActionHost {
                    data: crate::scripting::install_data::InstallData::new(&install, None),
                    talker: paragon_core::conversation::asking::conversation_resref(rules, id).map(|_| id),
                };
                let name = paragon_core::gui::explore_actions::get_object_cursor_name(
                    rules,
                    &host,
                    id,
                    inputs.secondary,
                    inputs.act_down,
                );
                let _ = world.run_system_cached_with(apply_resolved_cursor, (name, in_client, held));
            });
        }
        Some(CursorRequest::Aim { aim, portrait }) => {
            f.window.commands.queue(move |world: &mut World| {
                let name = crate::input::aim::cursor_name(
                    paragon_core::world::World::from_ecs(world),
                    &aim,
                    &inputs.under,
                    portrait,
                    inputs.pressed,
                );
                let _ = world.run_system_cached_with(apply_resolved_cursor, (name, in_client, held));
            });
        }
        Some(CursorRequest::Name(name)) => f.window.apply(set_cursor(name, &f.over.cursor), in_client, held),
        None => f.window.reapply_current(in_client, held),
    }
}

fn pick_cursor(f: &ChooseFrame, inputs: &PickInputs, can_apply: bool) -> Option<CursorRequest> {
    let object = |id| f.table.entity(id).and_then(|entity| f.objects.get(entity).ok());
    let aim = f.input.aim.aim();
    match early(
        inputs.panning,
        inputs.over_gui,
        inputs.under.object().is_some(),
        aim.is_some(),
    ) {
        Early::Name(name) => Some(CursorRequest::Name(name)),
        Early::Interface => Some(CursorRequest::Name("")),
        Early::Pick => {
            if let Some(aim) = aim.filter(|_| !inputs.selecting) {
                return can_apply.then(|| CursorRequest::Aim {
                    aim: aim.clone(),
                    portrait: inputs.portrait.filter(|id| object(*id).is_some()),
                });
            }
            match explore_pick(
                inputs.selecting,
                inputs.under.object().map(|id| (id, object(id).is_some())),
                inputs.under.walkable_ground(),
                f.input.explore.move_armed(),
            ) {
                Picked::Name(name) => Some(CursorRequest::Name(name)),
                Picked::Object(id) => match object(id).map(|o| o.kind) {
                    Some(ObjectType::Creature | ObjectType::Placeable) => Some(CursorRequest::Object(id)),
                    _ => Some(CursorRequest::Name(STANDARD)),
                },
                Picked::Nothing => None,
            }
        }
    }
}

fn apply_resolved_cursor(
    In((name, in_client, held)): In<(String, bool, bool)>,
    mut window: CursorWindow,
    over: Res<crate::ui::hud::PointerOverGui>,
) {
    window.apply(set_cursor(&name, &over.cursor), in_client, held);
}

/// 0x0070F600's pan test: input 0x10 `CameraPanMode` down (the pan's button, through the groups' gate, 0x0070F651) with
/// the tactical camera (slot 0x44), and whether its grab is under way (slot 0x48); none when the pan's branch is not
/// taken.
pub(crate) fn panning(inputs: &crate::input::Inputs, camera: Option<&crate::camera::GameCamera>) -> Option<bool> {
    let down = inputs.is_down(paragon_core::input::tables::NumberedInput::CameraPanMode);
    (down && camera.is_some_and(|c| c.is_on() && c.is_tactical_view()))
        .then(|| camera.is_some_and(crate::camera::GameCamera::grabbing))
}
