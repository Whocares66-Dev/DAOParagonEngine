//! Player input decoding for [`CameraController`] (`CameraControllerBase::ReadInput` 0x007EDC60).

use super::CameraController;
use crate::camera_rig::CameraRig;
use crate::{
    Frame, KEY_TURN_GAIN, KEY_TURN_START, MICKEY, MIN_INPUT_STEP, ORBIT_RATE_MAX, TILT_KEY_RATE, ZOOM_KEY_RATE,
    edge_pan,
};

/// What `ReadInput` (0x007EDC60) answers: the yaw, pitch and zoom rates, and the pan with whether a key or the screen's
/// edge gives it (else a drag's movement).
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Read {
    pub(super) yaw: f32,
    pub(super) pitch: f32,
    pub(super) zoom: f32,
    pub(super) pan: [f32; 2],
    pub(super) pan_key: bool,
}

impl CameraController {
    /// `ReadInput` (0x007EDC60), the base update's without the pan and `TacticalStep`'s with it:
    /// 1. the pan keys (inputs 19 to 22: left wins over right, up over down);
    /// 2. latched with the look button down, the mouse's movement (its y not in the tactical view); latched with only
    ///    the pan button down and no pan key, the pan is the movement negated;
    /// 3. for a step above 1e-6 s: the yaw's rate clamp(dx x sensitivity x 0.04 x 0.05 / dt, +-20); with no y movement
    ///    the zoom is the held key's `MouseZoomSensitivity` x dt x 5 (in before out) or the wheel's notches, else the
    ///    pitch's rate as the yaw's; with no yaw, the turn keys' rate, -0.1 or 0.1 at once and 3 a second to 1 (left
    ///    before right, none while latched);
    /// 4. latched, or in the tactical view, the rig's trail is switched off;
    /// 5. the axes' inversions, then the pitch keys' 0.4;
    /// 6. with no pan key, the option on and the pan button up, the screen's edge ([`edge_pan`]); a cursor the input
    ///    does not have clears the pan.
    ///
    /// Its part kept beside the input, where the cursor's context and the steering read it: the look latch's step
    /// (0x007EDCB0..0x007EDF4D, [`crate::look_latch::LookLatch::read_input`]), whose `latched` is given here in the frame.
    pub(super) fn read_input(&mut self, rig: &mut CameraRig, frame: &Frame, dt: f32, pan_asked: bool) -> Read {
        let (input, options) = (&frame.input, &frame.options);
        let mut read = Read::default();
        if pan_asked {
            read.pan_key = input.pan_up || input.pan_down || input.pan_left || input.pan_right;
            read.pan = [
                if input.pan_left {
                    -1.0
                } else {
                    f32::from(u8::from(input.pan_right))
                },
                if input.pan_up {
                    1.0
                } else {
                    -f32::from(u8::from(input.pan_down))
                },
            ];
        }
        let (mut dx, mut dy) = (0, 0);
        if input.latched {
            if input.look {
                dx = input.mouse[0];
                if !self.tactical {
                    dy = input.mouse[1];
                }
            } else if input.pan && pan_asked && !read.pan_key {
                read.pan = [-(input.mouse[0] as f32), -(input.mouse[1] as f32)];
            }
        }
        if dt > MIN_INPUT_STEP {
            let rate = |d: i32| (d as f32 * options.sensitivity * MICKEY / dt).clamp(-ORBIT_RATE_MAX, ORBIT_RATE_MAX);
            read.yaw = rate(dx);
            if dy == 0 {
                read.zoom = if input.zoom_in {
                    options.zoom_sensitivity * dt * ZOOM_KEY_RATE
                } else if input.zoom_out {
                    -(dt * options.zoom_sensitivity * ZOOM_KEY_RATE)
                } else {
                    input.wheel as f32
                };
            } else {
                read.pitch = rate(dy);
            }
            if read.yaw == 0.0 {
                self.key_turn = if input.latched {
                    0.0
                } else if input.turn_left {
                    (self.key_turn - KEY_TURN_GAIN * dt).clamp(-1.0, -KEY_TURN_START)
                } else if input.turn_right {
                    (self.key_turn + KEY_TURN_GAIN * dt).clamp(KEY_TURN_START, 1.0)
                } else {
                    0.0
                };
                read.yaw = self.key_turn;
            }
        }
        if input.analog_yaw != 0.0 {
            read.yaw += input.analog_yaw;
            rig.trail.clear();
        }
        if input.analog_pitch != 0.0 && !self.tactical {
            read.pitch += input.analog_pitch;
        }
        if input.latched || self.tactical {
            rig.trail.clear();
        }
        if options.invert_x {
            read.yaw = -read.yaw;
        }
        if options.invert_y {
            read.pitch = -read.pitch;
        }
        if input.pitch_up {
            read.pitch += TILT_KEY_RATE;
        } else if input.pitch_down {
            read.pitch -= TILT_KEY_RATE;
        }
        if pan_asked && !read.pan_key && options.edge_panning && !input.pan {
            read.pan = input
                .cursor
                .and(input.edge)
                .map_or([0.0; 2], |(at, size)| edge_pan(at, size));
            read.pan_key = read.pan != [0.0; 2];
        }
        read
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera_rig::Around;
    use crate::{Input, Options, Party};

    #[test]
    fn analog_right_stick_orbits_yaw_and_pitch_and_respects_inversion() {
        let mut controller = CameraController::default();
        let mut rig = CameraRig::default();
        let party = Party::default();
        let ground = |_: [i32; 2], _: f32| None;
        let frame = Frame {
            input: Input {
                analog_yaw: 1.5,
                analog_pitch: -0.75,
                ..Input::default()
            },
            options: Options {
                sensitivity: 1.0,
                zoom_sensitivity: 1.0,
                invert_x: false,
                invert_y: true,
                edge_panning: false,
            },
            target: None,
            party: &party,
            near: 0.1,
            client: [1920.0, 1080.0],
            around: Around::nothing(),
            ground_under: &ground,
        };
        let read = controller.read_input(&mut rig, &frame, 1.0 / 60.0, false);
        assert!((read.yaw - 1.5).abs() < 1e-5);
        assert!((read.pitch - 0.75).abs() < 1e-5, "invert_y flips analog_pitch");
    }
}
