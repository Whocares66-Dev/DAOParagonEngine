//! The player's hands: the keyboard and mouse as the engine reads them (#352, DAOLib dev/INPUT.md), the mouse in
//! the world, the cursor and aiming an ability.
//!
//! The engine's input is read whole and built here as one plugin ([`InputPlugin`]), each frame in `PreUpdate` after
//! Bevy's own input:
//!
//! 1. [`InputSet::Read`]: each key event's messages through the gate, sent as [`KeyMessage`]s, and each numbered
//!    input's state through the gate, kept in [`Inputs`] (bindings.rs, from tables.rs, the exe's registrations). The
//!    gate is the groups as the last frame's end left them.
//! 2. The mode's update reads them: the cursor's pick and the drag box (`GameModeExplore::Update` 0x00712F90 calls
//!    `UpdateCursor` and `UpdateDragSelect`, which read `AxisPair(CursorPosition)` and `IsDown`).
//! 3. [`InputSet::Contexts`]: which of the gate's groups are on (contexts.rs, modes.rs): the game mode's, the cursor's,
//!    the overlays', from what the pick and the drag found; the next frame's gate (`GameMode::Update`'s
//!    `UpdateInputContext`, slot 0x74, comes after the explore update's own work).
//!
//! Systems read [`Inputs`] and [`KeyMessage`] in place of the keyboard and mouse.

pub(crate) mod aim;
pub(crate) mod bindings;
pub(crate) mod contexts;
pub(crate) mod controls;
pub(crate) mod cursor;
pub(crate) mod modes;
pub(crate) mod tables;
pub(crate) mod target_cycle;
pub(crate) mod word;

pub use bindings::{ActionKeys, Inputs, KeyMessage};
pub use tables::NumberedInput;

use bevy::prelude::*;

/// The input's two steps, in `PreUpdate` after Bevy's input.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum InputSet {
    /// The frame's messages and numbered inputs, through the gate.
    Read,
    /// Which groups are on, after the mode's reads.
    Contexts,
}

/// The actions' keys are inserted by the caller ([`ActionKeys::load`], which needs the install).
pub struct InputPlugin;

impl Plugin for InputPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<modes::InputModes>()
            .init_resource::<contexts::ModeContext>()
            .init_resource::<contexts::ContextCommands>()
            .init_resource::<bindings::Registered>()
            .init_resource::<Inputs>()
            .add_message::<KeyMessage>()
            .init_resource::<target_cycle::SelectedTarget>()
            .init_resource::<target_cycle::PendingTarget>()
            .add_systems(
                Update,
                (
                    target_cycle::track_pending_target,
                    target_cycle::cycle,
                    target_cycle::perform_actions,
                )
                    .chain()
                    .run_if(resource_exists::<crate::world::level::Install>),
            )
            // The order above: Read, then the mode's update (controls.rs runs it after Read), then Contexts. Read itself
            // can't come after the mode's update, which reads it: that cycle stopped the app at start (bf81490e).
            .configure_sets(PreUpdate, InputSet::Read.after(bevy::input::InputSystems))
            .configure_sets(
                PreUpdate,
                InputSet::Contexts
                    .after(InputSet::Read)
                    .after(controls::update_cursor)
                    // `UpdateInputContext` runs in the mode's update, after the frame's input has been dealt with: the release's
                    // messages saw the byte `s_movePressed` as the last update left it.
                    .after(controls::act_button)
                    .after(controls::drag_box),
            )
            .add_systems(
                PreUpdate,
                (
                    contexts::interface,
                    contexts::game_mode,
                    contexts::effect_groups,
                    contexts::cursor,
                )
                    .chain()
                    .in_set(InputSet::Contexts),
            )
            .add_systems(
                PreUpdate,
                (bindings::register, bindings::read).chain().in_set(InputSet::Read),
            )
            .add_systems(
                Update,
                game_mode_explore::update
                    .in_set(crate::frame::ModeUpdateSet)
                    .before(crate::movement::steer::drive_leader),
            )
            .add_systems(Update, user_pause);
    }
}

mod game_mode_explore {
    use super::*;

    /// The inputs whose being down pauses the game in an explore or combat frame: input 0x3D (`RadialTargetMode`) or 0x46
    /// (`LinearAnalogTargetMode`), the pad's targeting modes (`Input::IsDown` 0x00892340 at 0x00713105 and 0x00713122).
    const PAUSING_INPUTS: [NumberedInput; 2] = [NumberedInput::RadialTargetMode, NumberedInput::LinearAnalogTargetMode];

    /// Whether either pausing input is down (0x0071310C, 0x00713129).
    pub(super) fn target_mode_down(is_down: impl Fn(NumberedInput) -> bool) -> bool {
        PAUSING_INPUTS.into_iter().any(is_down)
    }

    /// `GameModeExplore::Update` (0x00712F90, which combat's update runs too): after the interaction markers and before the
    /// drag select and the steering, `CClientExoApp::SetPaused(1, 0)` (the call at 0x00713135, byPlayer 0) every frame an input of
    /// [`PAUSING_INPUTS`] is down. It only pauses (a held key does not toggle) and the world's training-mode refusal is of an unpause.
    pub(super) fn update(
        inputs: Res<Inputs>,
        mut time: ResMut<Time<Virtual>>,
        mut world: ResMut<crate::scripting::ScriptWorld>,
    ) {
        if world.0.interface.game_mode.is_explore_or_combat()
            && target_mode_down(|input| inputs.is_down(input))
            && world.0.set_paused(true)
        {
            time.pause();
        }
    }
}

/// `UserTogglePauseMessage` (`GameModeController::HandleMessage` 0x006403C0): `CClientExoApp::SetPaused(!paused, user)`
/// (0x005D6740), one flag for the game whoever paused, so the game's clock stops or goes on (the pause's sound event,
/// `OnGamePause`, is ducking.rs's). The gate lets it through in the modes that take it.
/// It is the one caller that passes byPlayer (0x006403C7): the world takes the unpause (or refuses it, in a training mode
/// whose step does not wait for event 1069; the popup is refreshed from the world's list, not here), and the clock follows.
fn user_pause(
    mut messages: MessageReader<KeyMessage>,
    mut time: ResMut<Time<Virtual>>,
    mut world: ResMut<crate::scripting::ScriptWorld>,
    install: Res<crate::world::level::Install>,
    mut cache: ResMut<crate::scripting::ScriptCache>,
    talks: Option<Res<crate::conversation::dialogue::Talks>>,
) {
    for m in messages.read() {
        if *m == KeyMessage::UserTogglePause {
            let pause = !time.is_paused();
            let taken = crate::scripting::with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
                f.user_set_paused(pause)
            });
            if taken {
                if pause {
                    time.pause();
                } else {
                    time.unpause();
                }
            }
            info!("user pause: {}", time.is_paused());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::game_mode_explore::target_mode_down;
    use super::*;

    /// `GameModeExplore::Update` (0x00712F90, 0x0071310C and 0x00713129): input 0x3D or input 0x46 down pauses; neither does not.
    #[test]
    fn explore_update_pauses_while_either_target_mode_input_is_down() {
        assert!(target_mode_down(|i| i == NumberedInput::RadialTargetMode));
        assert!(target_mode_down(|i| i == NumberedInput::LinearAnalogTargetMode));
        assert!(!target_mode_down(|i| i == NumberedInput::MoveCharacterForward));
    }
}
