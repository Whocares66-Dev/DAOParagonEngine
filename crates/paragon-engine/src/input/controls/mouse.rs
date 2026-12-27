//! Mouse options, the camera's look latch and window pointer coordinates.

use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use paragon_core::input::tables::NumberedInput;

/// Which button acts and which selects.
#[derive(Resource, Clone, Copy)]
pub struct MouseButtons {
    pub act: MouseButton,
    pub select: MouseButton,
}

impl Default for MouseButtons {
    fn default() -> Self {
        Self::from_options(&paragon_core::gui::panels::options::Options::default())
    }
}

impl MouseButtons {
    pub(super) fn from_options(options: &paragon_core::gui::panels::options::Options) -> Self {
        let swapped = options.number("ControlOptions.SwapMouseButtons") != 0.0;
        if swapped {
            Self {
                act: MouseButton::Left,
                select: MouseButton::Right,
            }
        } else {
            Self {
                act: MouseButton::Right,
                select: MouseButton::Left,
            }
        }
    }
}

/// The mouse's options as the camera's input read takes them (`CameraControllerBase::ReadInput` 0x007EDC60): the
/// sensitivity scaling the orbit's mickeys (ClientOptions +0x360, `MouseSensitivity`), and the turn and the tilt turned
/// the other way (+0x330 `InvertXAxis`, +0x340 `InvertYAxis`, 0x007EE482 and 0x007EE4A4); the zoom's (+0x370,
/// `MouseZoomSensitivity`: the wheel's step, `CameraControllerExplore::Update` 0x007714B0, and the zoom keys' rate,
/// 0x007EE1E0); the screen's edge panning the tactical view (+0x1F8, `GameOptions.ScreenEdgePanning`, 0x007EE53D).
#[derive(Resource, Clone, Copy)]
pub struct MouseOptions {
    pub sensitivity: f32,
    pub invert_x: bool,
    pub invert_y: bool,
    pub zoom_sensitivity: f32,
    pub edge_panning: bool,
}

impl Default for MouseOptions {
    fn default() -> Self {
        Self::from_options(&paragon_core::gui::panels::options::Options::default())
    }
}

impl MouseOptions {
    pub(super) fn from_options(options: &paragon_core::gui::panels::options::Options) -> Self {
        Self {
            sensitivity: options.number("ControlOptions.MouseSensitivity"),
            invert_x: options.number("ControlOptions.InvertXAxis") != 0.0,
            invert_y: options.number("ControlOptions.InvertYAxis") != 0.0,
            zoom_sensitivity: options.number("ControlOptions.MouseZoomSensitivity"),
            edge_panning: options.number("GameOptions.ScreenEdgePanning") != 0.0,
        }
    }
}

/// The mouse's hold on the camera (`CameraControllerBase::ReadInput` 0x007EDC60, its +0x10 latch and +0x18 travel): the
/// act button (input 14, `CameraControlMode`) or the middle button (input 16, `CameraPanMode`) held. The middle button,
/// or both buttons together (input 6, `LookAndRunForward`), latch at once (0x007EDE74); the act button alone once its
/// travel passes `DelayCameraLookOffset` (0x007EDF31); with neither held the latch goes (0x007EE00E; the travel
/// of a press that never latched stays, 0x007EE008). Latched, the act button turns the camera and the middle one alone
/// pans the tactical view (camera.rs).
#[derive(Resource, Default, Deref, DerefMut)]
pub struct Orbit {
    /// The latch and its travel (`ReadInput`'s +0x10 and +0x18, core's rule): the camera takes the mouse only while
    /// `latched` is set (camera.rs).
    #[deref]
    pub look: paragon_core::camera::look_latch::LookLatch,
}

/// Part of `CameraControllerBase::ReadInput` (0x007EDC60): the latch moved by the mapped inputs `CameraControlMode`
/// (14), `CameraPanMode` (16) and `LookAndRunForward` (6), as the player bound them, with the frame's motion. This is the base update's read; the tactical
/// view's second, `TacticalStep`'s (0x00771060), is the camera's frame's (camera/explore.rs). The camera's buttons
/// (`CameraControlMode` 14, `CameraPanMode` 16, `LookAndRunForward` 6) are allowed by the explore and combat modes'
/// groups alone (input/tables.rs): in a conversation or over a screen they latch nothing.
pub(crate) fn read_look(
    inputs: Res<crate::input::Inputs>,
    motion: Res<AccumulatedMouseMotion>,
    mut orbit: ResMut<Orbit>,
    controller: Res<paragon_core::game_modes::game_mode_controller::GameModeController>,
    camera: Option<Res<crate::camera::GameCamera>>,
) {
    let camera_mode = controller.mode().is_explore_or_combat();
    let down = |input| camera_mode && inputs.is_down(input);
    let look = down(NumberedInput::CameraControlMode);
    let pan = down(NumberedInput::CameraPanMode);
    let both = down(NumberedInput::LookAndRunForward);
    let tactical = camera.as_ref().is_some_and(|c| c.controller.is_tactical_view());
    orbit.look.read_input(look, pan, both, tactical, motion.delta.into());
}

/// The pointer in the window's logical pixels: the remote control's when it has set one (a test's, which must not move
/// the player's mouse, #311), else the window's.
#[derive(bevy::ecs::system::SystemParam)]
pub struct Pointer<'w, 's> {
    window: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    #[cfg(feature = "gui")]
    remote: Option<Res<'w, crate::ui::gui::remote_hooks::GuiInput>>,
}

impl Pointer<'_, '_> {
    /// Unlike keyboard and mouse input, gamepad events also arrive while another app has focus.
    pub(crate) fn focused(&self) -> bool {
        // The remote's hands are at the window whatever application is in front.
        #[cfg(feature = "gui")]
        if self.remote.as_ref().is_some_and(|remote| remote.at_window()) {
            return true;
        }
        self.window.single().is_ok_and(|window| window.focused)
    }

    pub fn position(&self) -> Option<Vec2> {
        let window = self.window.single().ok()?;
        #[cfg(feature = "gui")]
        if let Some((x, y)) = self.remote.as_ref().and_then(|r| r.cursor) {
            return Some(Vec2::new(x as f32, y as f32) / window.scale_factor());
        }
        window.cursor_position()
    }

    /// Center of the primary window in logical pixels (used for controller AoE aiming).
    pub fn center(&self) -> Option<Vec2> {
        let window = self.window.single().ok()?;
        Some(Vec2::new(window.width() * 0.5, window.height() * 0.5))
    }

    /// A physical pixel as the window's logical position the camera's projection takes.
    pub fn logical(&self, x: i32, y: i32) -> Vec2 {
        Vec2::new(x as f32, y as f32) / self.scale_factor()
    }

    /// A logical position's whole physical pixel, each axis truncated toward zero as `ProjectToScreenInt` (0x00465700)
    /// makes the projection's (`_ftol2_sse` 0x008E34F0): the inverse of [`Self::logical`].
    pub fn pixel(&self, logical: Vec2) -> Vec2 {
        (logical * self.scale_factor()).trunc()
    }

    pub(super) fn scale_factor(&self) -> f32 {
        self.window.single().map_or(1.0, Window::scale_factor)
    }

    /// The pointer in the window's physical pixels, the integers the cursor axes answer (`Input::AxisPair` 0x00892670).
    pub fn physical(&self) -> Option<IVec2> {
        let window = self.window.single().ok()?;
        #[cfg(feature = "gui")]
        if let Some((x, y)) = self.remote.as_ref().and_then(|r| r.cursor) {
            return Some(IVec2::new(x as i32, y as i32));
        }
        window.physical_cursor_position().map(Vec2::as_ivec2)
    }
}
