//! The engine's input as rules (#392): its input word, its registrations as data, the modes' gate and the movies'
//! commands on it; the app's input/ reads the devices and runs the systems.

pub mod bindings;
pub mod contexts;
pub mod cursor;
pub mod modes;
pub mod pick;
pub mod tables;
pub mod word;

use tables::NumberedInput;

/// The inputs whose being down pauses the game in an explore or combat frame: input 0x3D (`RadialTargetMode`) or 0x46
/// (`LinearAnalogTargetMode`), the pad's targeting modes (`Input::IsDown` 0x00892340 at 0x00713105 and 0x00713122 of
/// `GameModeExplore::Update` 0x00712F90).
const PAUSING_INPUTS: [NumberedInput; 2] = [NumberedInput::RadialTargetMode, NumberedInput::LinearAnalogTargetMode];

/// Whether either pausing input is down (0x0071310C, 0x00713129).
pub fn target_mode_down(is_down: impl Fn(NumberedInput) -> bool) -> bool {
    PAUSING_INPUTS.into_iter().any(is_down)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `GameModeExplore::Update` (0x00712F90, 0x0071310C and 0x00713129): input 0x3D or input 0x46 down pauses; neither does not.
    #[test]
    fn explore_update_pauses_while_either_target_mode_input_is_down() {
        assert!(target_mode_down(|i| i == NumberedInput::RadialTargetMode));
        assert!(target_mode_down(|i| i == NumberedInput::LinearAnalogTargetMode));
        assert!(!target_mode_down(|i| i == NumberedInput::MoveCharacterForward));
    }
}
