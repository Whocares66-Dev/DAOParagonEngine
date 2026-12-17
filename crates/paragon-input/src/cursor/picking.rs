/// The time between two cursor picks, seconds: the float 1/15 (0x3D888889) at 0x00B16148, which
/// `GameModeExplore::Update` (0x00712F90) loads at 0x0071305C into the pick's countdown (+0x6E4) as it picks.
pub const PICK_INTERVAL_SECONDS: f32 = 1.0 / 15.0;

/// The pointer's position while it has none in the world (`AxisPair(CursorPosition)` -1 on both: the cursor held or out
/// of the client area, `OnWindowMessage` 0x00414970), compared at 0x00713094 and 0x0071309A.
pub const NO_POINTER: (i32, i32) = (-1, -1);

/// `GameModeExplore::CastCursorRay` (0x0070B590), its first test: whether the ray is cast from
/// `AxisPair(CursorPosition)`'s pixel. Each coordinate is compared with -1 and one at or below it casts nothing
/// (0x0070B5CF..0x0070B5E0, `JLE`), so the window's first row and column (0) are cast and [`NO_POINTER`] is not.
pub fn cast_cursor_ray((x, y): (i32, i32)) -> bool {
    x > NO_POINTER.0 && y > NO_POINTER.1
}

/// The explore mode's countdown to its next cursor pick (`GameModeExplore` +0x6E4).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PickCountdown(f32);

impl PickCountdown {
    /// Part of `GameModeExplore::Update` (0x00712F90, 0x0071302D to 0x007130A6): the frame `dt` is taken off the
    /// countdown; where it is then below 0, or an ability is being aimed (`g_abilityTargeting`, 0x00713053), the cursor
    /// is picked (`UpdateCursor` 0x0070F270 and `UpdateHighlightedObject` 0x0070D6E0) and the countdown set to
    /// [`PICK_INTERVAL_SECONDS`]. After it, with the pointer at [`NO_POINTER`], the countdown is -1 (the float at
    /// 0x00AE2E00, 0x007130A6), so the next frame picks. Answers whether this frame picks.
    pub fn explore_update(&mut self, dt: f32, aiming: bool, pointer: (i32, i32)) -> bool {
        self.0 -= dt;
        let pick = self.0 < 0.0 || aiming;
        if pick {
            self.0 = PICK_INTERVAL_SECONDS;
        }
        if pointer == NO_POINTER {
            self.0 = -1.0;
        }
        pick
    }
}

/// The explore and combat modes' countdowns, one each: the controller makes them two mode objects
/// (`GameModeController::Initialize` 0x00641870, `modes[0]` a `GameModeExplore`, `modes[1]` a `GameModeCombat`), each
/// with its own +0x6E4, 0 as made (`GameModeExplore::GameModeExplore` 0x00713920) and not stored by `Enter`
/// (0x0070E820), so a switch between the two goes on with the entered mode's countdown as that mode left it. The host's
/// pick in any other mode runs on explore's.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PickCountdowns {
    explore: PickCountdown,
    combat: PickCountdown,
}

impl PickCountdowns {
    /// The countdown of `mode`'s object.
    pub fn of(&mut self, mode: paragon_types::GameMode) -> &mut PickCountdown {
        if mode == paragon_types::GameMode::Combat {
            &mut self.combat
        } else {
            &mut self.explore
        }
    }
}

#[cfg(test)]
mod tests;
