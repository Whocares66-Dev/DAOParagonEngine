//! The movement controller's run blend and motion class (`MovementAnimController`, #368; read for #351 as DAOLib dev/ANIMATION.md's
//! "movement tree" and the reconciled readings of the animation controllers).
//!
//! The tree's `Run` weight is the controller's run blend, and `Walk` the rest; the motion class is what the transitions,
//! the start and stop clips and the animation events ask for.

/// The run blend (`ComputeRunBlend`, 0x00A69B50): 0 going backward, 1 in combat, else the speed over Game_RunSpeed once
/// it is past Game_WalkSpeed and 0 below, not clamped.
pub fn run_blend(speed: f32, walk_speed: f32, run_speed: f32, combat: bool, backward: bool) -> f32 {
    if backward {
        0.0
    } else if combat {
        1.0
    } else if speed > walk_speed {
        speed / run_speed.max(0.01)
    } else {
        0.0
    }
}

/// The motion class (`ComputeMotionClass`, 0x00A6A7E0), what the controller's moving is called: backward 3; forward
/// running (the blend above 0.5, 0x00AE7104) 1, else walking 2; neither, 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MotionClass {
    None = 0,
    Run = 1,
    Walk = 2,
    Backward = 3,
}

pub fn motion_class(forward: bool, backward: bool, blend: f32) -> MotionClass {
    if backward {
        MotionClass::Backward
    } else if forward {
        if blend > 0.5 {
            MotionClass::Run
        } else {
            MotionClass::Walk
        }
    } else {
        MotionClass::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_blend_is_the_speed_over_the_run_speed_past_the_walk_speed() {
        assert_eq!(run_blend(1.0, 1.5, 4.0, false, false), 0.0);
        assert_eq!(run_blend(1.5, 1.5, 4.0, false, false), 0.0);
        assert!((run_blend(2.0, 1.5, 4.0, false, false) - 0.5).abs() < 1e-6);
        // Not clamped.
        assert!((run_blend(6.0, 1.5, 4.0, false, false) - 1.5).abs() < 1e-6);
        // Combat is the run; backward is the walk's, whatever the rest.
        assert_eq!(run_blend(0.0, 1.5, 4.0, true, false), 1.0);
        assert_eq!(run_blend(4.0, 1.5, 4.0, true, true), 0.0);
    }

    #[test]
    fn the_class_runs_above_half_a_blend() {
        assert_eq!(motion_class(true, false, 0.5), MotionClass::Walk);
        assert_eq!(motion_class(true, false, 0.51), MotionClass::Run);
        assert_eq!(motion_class(false, true, 1.0), MotionClass::Backward);
        assert_eq!(motion_class(false, false, 1.0), MotionClass::None);
    }
}
