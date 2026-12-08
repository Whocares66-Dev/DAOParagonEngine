use crate::ai::movement::MoveFlags;

pub(super) fn flags(forward: bool, backward: bool, turn_left: bool, turn_right: bool) -> MoveFlags {
    MoveFlags {
        forward,
        backward,
        turn_left,
        turn_right,
        strafe_left: false,
        strafe_right: false,
        height_changed: false,
        strafe_weight: 1.0,
    }
}
