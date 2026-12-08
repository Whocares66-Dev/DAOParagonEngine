use crate::math::Vec3;

/// The draw's modulus (`MOV ECX, 0x64` before the `IDIV` in 0x006A5510).
pub(super) const RUSTLE_DRAWS: u32 = 100;
/// The double 0.004 at 0x00B0F838 that scales the draw (`FMUL` at 0x006A5676).
pub(super) const RUSTLE_STEP: f64 = 0.004;
/// The double 0.8 at 0x00B0F830 added to it (`FADD` at 0x006A567C).
pub(super) const RUSTLE_BASE: f64 = 0.8;

/// A creature's vegetation rustle state (`CCCreature::UpdateVegetationSound` 0x006A5510): where it last rustled
/// (+0x9F0) and the squared distance past which it rustles again (+0xA00). The creature's member initialiser begins
/// them at the origin and 1.0, so the first step in vegetation far from the origin rustles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rustle {
    pub last: Vec3,
    pub threshold: f32,
}

impl Default for Rustle {
    fn default() -> Self {
        Self {
            last: Vec3::ZERO,
            threshold: 1.0,
        }
    }
}

impl Rustle {
    /// Whether a call of 0x006A5510 for a creature at `position` over ground whose vegetation row is `row` (the high
    /// nibble of the ground's byte, +0xB6C) goes on to look a sound up (and, once `Audio::ShouldPlayMovementSound`
    /// (0x006A5557) lets it, to [`Self::rustled`]).
    /// - The squared 3-D distance from the last rustle (0x006A55C9) must be above the threshold: not the path walked,
    ///   nor the horizontal distance alone, so a climb counts and a creature going to and fro rustles nowhere.
    /// - A row of 0 or less (0x006A55DA) ends the call with the place and the threshold as they were: on bare ground
    ///   the next step asks again, and the first one in vegetation rustles.
    pub fn due(&self, position: Vec3, row: i32) -> bool {
        let squared = position.distance_squared(self.last); // 0x006A55C9
        squared > self.threshold && row > 0
    }

    /// The end of a call that went on (0x006A5655), whether the table had a sound for the row or not: the place stored
    /// and the threshold drawn from the C runtime's `rand() % 100` (`draw`, the CRT stream, `crt_rand`) as `0.8 +
    /// 0.004 * n`.
    pub fn rustled(&mut self, position: Vec3, draw: u32) {
        self.last = position;
        self.threshold = (f64::from(draw % RUSTLE_DRAWS) * RUSTLE_STEP + RUSTLE_BASE) as f32;
    }
}

/// `CCCreature::UpdateVegetationSound` (0x006A5510) for a creature at `position` (its own place: both callers pass
/// none, 0x006A557D) over ground whose vegetation row is `row` (`GetVegetationSoundRow` 0x006A05A0, the high nibble
/// of +0xB6C). It needs `Audio::ShouldPlayMovementSound` (0x006A554D, `allowed`), then the squared distance past the
/// threshold and a row above 0 ([`Rustle::due`]). Then it looks the row up in sound_vegetation_type under the
/// creature's sound size (`sound`, the table's slot 0x20 at 0x006A5629) and renews the place and the threshold whether
/// or not a sound was found (0x006A5649, one `rand()` of `random`'s C runtime stream). The answer is the event to play
/// at `position` (`ForScript_PlaySound(name, &position, 0, 0)` 0x006A5644), none for no sound.
pub fn update_vegetation_sound(
    rustle: &mut Rustle,
    position: Vec3,
    row: i32,
    random: &mut crate::random::Randoms,
    allowed: bool,
    sound: impl FnOnce(i32) -> Option<String>,
) -> Option<String> {
    if !allowed || !rustle.due(position, row) {
        return None;
    }
    let path = sound(row);
    rustle.rustled(position, random.crt_rand());
    path
}

/// The model level `Audio::ShouldPlayMovementSound` (0x007C4A80) quiets a medium or small creature at (`CMP EAX, 0x3`
/// at 0x007C4AA3): the farthest of the four.
pub const MOVEMENT_SOUND_QUIET_LEVEL: i32 = 3;

/// Whether a creature's footsteps, foley and vegetation sounds play (`Audio::ShouldPlayMovementSound` 0x007C4A80,
/// called by `BuildMovementSoundKey` 0x0069E818, `UpdateVegetationSound` 0x006A554D and `BuildFootDownSoundKey`
/// 0x006AAADD): never refused for a creature whose `Sound_Monster_Size` (+0x934) is not Medium or Small (the hashes
/// 0x0D0ED12A and 0xCE0A5368, DAOLib dev/AUDIO.md 8.3), nor for one whose `model_level` is not
/// [`MOVEMENT_SOUND_QUIET_LEVEL`]: what its slot 0x64 on its +0x70 interface answers (`CCObject::GetModelLodLevel`
/// 0x00695DE0, [`crate::world::World::get_model_lod_level`]: the model's +0x150, -1 for no model). At that level such a
/// creature is heard only in a conversation or a cutscene (`GetGameMode` 0x005D5E70 answering 4 or 5; its -1 for no
/// mode object is neither): the party's own footsteps are not played from the far lod of an explore frame.
///
/// Left: the null `g_clientExoApp` (0x00C327EC, `JZ` at 0x007C4AB0), which answers false; the app exists for the whole
/// of play.
pub fn should_play_movement_sound(size: &str, model_level: i32, mode: crate::gui::GameMode) -> bool {
    let medium_or_small = size.eq_ignore_ascii_case("Medium") || size.eq_ignore_ascii_case("Small");
    if medium_or_small && model_level == MOVEMENT_SOUND_QUIET_LEVEL {
        return matches!(mode, crate::gui::GameMode::Dialog | crate::gui::GameMode::Cutscene);
    }
    true
}

/// The appearance (apr_base row, the word at [+0x7B0]+0x58) whose controlled creature `BuildFootDownSoundKey`
/// (0x006AAAA0) gives no footstep while its movement-sound gait is above 0 (`CMP AX, 0xC` at 0x006AAB02).
pub const FOOT_DOWN_SILENT_APPEARANCE: i32 = 12;

/// `CCCreature::BuildFootDownSoundKey` (0x006AAAA0), after `ShouldPlayMovementSound` agreed: whether it builds the
/// footstep key: it does not for the controlled creature (`IsControlled` 0x006A7D30, `JZ` 0x006AAAF6) of appearance 12
/// (`JNZ` 0x006AAB06) whose gait (+0x954) is above 0 (`JNP` 0x006AAB15, taken for 0 < gait; a NaN gait builds the key).
pub fn build_foot_down_sound_key(controlled: bool, appearance: i32, gait: f32) -> bool {
    !(controlled && appearance == FOOT_DOWN_SILENT_APPEARANCE && gait > 0.0)
}

/// The movement-sound state's gait, +0x954 (`CCCreature::UpdateMovementSoundState` 0x006AD8F0, after
/// `UpdateSoundEmitters`): by the mover's state byte (+0xB20, copied to +0x958) it is 0 for states 0 and 3, runs down
/// by the frame's seconds to 0 for states 1 and 4, and builds up by them to 1 for state 2; any other state leaves it.
/// The footstep key (`BuildFootDownSoundKey` 0x006AAAA0) plays none for the controlled creature of appearance 12 while
/// it is above 0. The states are `MovementController::SetState`'s (0x00A63800): 0 idle, 1 walk, 2 run, 3 stopping, 4
/// turning in place; `SetMoving` 0x00A639C0 takes its argument as the run flag, nonzero to state 2 and zero to state 1
/// (its callers 0x007A8C20 and 0x007A9130 pass the command's flag). The bounds are the exe's compares, not a clamp: the
/// run-down takes 0 only for `sum < 0` and keeps the sum otherwise, a NaN too (`TEST AH, 0x41` / `JNZ` at 0x006AD93B,
/// taken for C0 or C3, which an unordered compare sets); the build-up takes 1 only for `1 < sum` and keeps the sum
/// otherwise, a NaN too (`TEST AH, 0x5` / `JNP` at 0x006AD976, taken for C0 alone).
pub fn movement_sound_gait(state: u8, gait: f32, dt: f32) -> f32 {
    match state {
        0 | 3 => 0.0,
        1 | 4 => {
            let gait = gait - dt;
            if gait < 0.0 { 0.0 } else { gait }
        }
        2 => {
            let gait = gait + dt;
            if 1.0 < gait { 1.0 } else { gait }
        }
        _ => gait,
    }
}
