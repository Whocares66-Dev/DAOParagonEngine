//! A creature's two sound emitters, as `CCCreature::UpdateSoundEmitters` (0x006AA4D0) places them each update (DAOLib
//! dev/AUDIO.md, Q8 "The emitters"): the body's (+0x870) and the main-hand weapon's (+0x8D0), and the reverb preset of its
//! place that a creature not controlled gives both every 0.3 to 0.5 s. The cell's sound byte and the vegetation's rustle
//! the same function reads and plays are [`crate::Rustle`]'s and the host's walk grid's.

use crate::cutscene::player::{EMITTER_LIFT_NO_RECORD, EMITTER_LIFT_OF_HEIGHT};
use crate::math::Vec3;

/// The reverb countdown's draw: `rand() % 100` (`MOV ECX, 0x64` before the `IDIV` at 0x006AA709).
const REVERB_DRAWS: u32 = 100;
/// The double 0.002 at 0x00B0FC00 that scales the draw (`FMUL` at 0x006AA71D).
const REVERB_STEP_SECS: f64 = 0.002;
/// The double 0.3 at 0x00B0FBF8 added to it (`FADD` at 0x006AA723): the countdown is 0.3 to 0.498 s.
const REVERB_BASE_SECS: f64 = 0.3;

/// The body emitter's place (+0x8A0, 0x006AA628..0x006AA65B): the creature's place raised by its `GetHeight(0)`
/// (`CCCreature::GetHeight` 0x006A1A30, slot 0x1B0, [`crate::get_height`]) times the double 0.5 at 0x00AE70F8 (`FMUL` at
/// 0x006AA61E), or by the float 0.9 at 0x00AF91D0 (`FLD` at 0x006AA604) where the creature has no appearance object (+0x7B0
/// null, `height` none): the two constants a cut's actor lifts its emitter by ([`EMITTER_LIFT_OF_HEIGHT`],
/// [`EMITTER_LIFT_NO_RECORD`]). `InitMembers` (0x006B4070) makes the appearance with the creature, so only a failed
/// allocation reaches the 0.9. Halving is exact, so the rise is the same in the FPU's precision as in a float.
pub fn body_emitter_at(position: Vec3, height: Option<f32>) -> Vec3 {
    let rise = height.map_or(EMITTER_LIFT_NO_RECORD, |h| h * EMITTER_LIFT_OF_HEIGHT);
    Vec3::new(position.x, position.y, position.z + rise)
}

/// The weapon emitter's place (+0x900, 0x006AA65F..0x006AA6D4): the body emitter's, unless the creature's model wields
/// (`AnimBase` flag 2 at +0x10, 0x006AA686) and holds a model in slot 3, the main hand (`AnimBaseWield::GetWeapon(3)`
/// 0x00A66B40, PUSH 0x3 at 0x006AA68C), whose world place it then is (its slot 0x34, divided through by w,
/// `Math::Vector4f::NormalizedW` 0x00452EF0).
pub fn weapon_emitter_at(body: Vec3, main_hand: Option<Vec3>) -> Vec3 {
    main_hand.unwrap_or(body)
}

/// The clip events whose sounds `CCCreature::PlayAnimationEventSound` (0x006B6290) plays on the weapon's emitter: its second
/// switch on `id - 1` sends 0, 2 to 6, 8, 9, 0x12 and 0x14 to +0x8D0 (0x006B64BE, 0x006B64DC): the impact, the equips and
/// unequips, the cast, the projectile's load and fire, the swish and the weapon blocked. Every other id that plays is the
/// body's (+0x870, 0x006B66E0, 0x006B66FB), as are the footsteps' and the foley's slots.
const WEAPON_EMITTER_EVENTS: [u32; 10] = [1, 3, 4, 5, 6, 7, 9, 10, 19, 21];

/// Whether a clip event's sound plays on the weapon's emitter ([`WEAPON_EMITTER_EVENTS`]), else on the body's.
pub fn plays_on_weapon_emitter(event: u32) -> bool {
    WEAPON_EMITTER_EVENTS.contains(&event)
}

/// The countdown to the emitters' next reverb preset (+0xA04, 0 from `InitMembers` 0x006B4070, so the first update gives one).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EmitterReverbCountdown(pub f32);

impl EmitterReverbCountdown {
    /// One update of `elapsed` seconds (0x006AA6D8..0x006AA735). The countdown loses `elapsed`; once it is below 0 it is drawn
    /// again from the C runtime's `rand() % 100` (`draw`, asked only then, of every creature: the shared stream,
    /// [`crate::random::Randoms::crt_rand`]) as `0.3 + 0.002 * n`, and the answer is true: the emitters are to take the
    /// preset of the creature's place, where it has an area and is not the controlled creature
    /// ([`emitters_take_reverb`]). 0 is not below 0 (`FCOMPP`, `TEST AH, 0x41` at 0x006AA6F5).
    pub fn update(&mut self, elapsed: f32, draw: impl FnOnce() -> u32) -> bool {
        self.0 -= elapsed;
        if self.0 >= 0.0 {
            return false;
        }
        self.0 = (f64::from(draw() % REVERB_DRAWS) * REVERB_STEP_SECS + REVERB_BASE_SECS) as f32;
        true
    }
}

/// Whether a creature's emitters take the reverb preset of its place when the countdown runs out: where it has an area
/// (`GetArea`, slot 0xA0, 0x006AA733) and is not the controlled creature (0x006AA74C). Both emitters then take the area's
/// `GetReverbPresetAtPoint` (0x0067DCB0) at the body's place (`SoundEmitter::SetReverbPresetName` 0x005B76B0 on +0x870 and
/// +0x8D0), which hands it to every instance each holds (`SoundEventInstance::SetReverbPresetName` 0x005B69A0). An instance
/// attached later is not given it (`SoundEmitter::AttachInstance` 0x005B9520 copies the place, not the name).
pub fn emitters_take_reverb(has_area: bool, controlled: bool) -> bool {
    has_area && !controlled
}

#[cfg(test)]
mod tests {
    use super::*;

    // 0x006AA610..0x006AA632: z + GetHeight(0) * 0.5; 0x006AA604: 0.9 where the appearance is null.
    #[test]
    fn the_body_emitter_rises_by_half_the_creatures_height() {
        let at = Vec3::new(10.0, 20.0, 1.0);
        assert_eq!(body_emitter_at(at, Some(1.8)), Vec3::new(10.0, 20.0, 1.9));
        assert_eq!(body_emitter_at(at, Some(4.0)), Vec3::new(10.0, 20.0, 3.0));
        assert_eq!(body_emitter_at(at, None), Vec3::new(10.0, 20.0, 1.9));
    }

    // 0x006AA604: the float 0.9 at 0x00AF91D0 is the rise where the appearance object (+0x7B0) is null; x and y are kept.
    #[test]
    fn a_creature_with_no_appearance_raises_its_body_emitter_by_the_fixed_lift() {
        let at = Vec3::new(-3.0, 7.0, 2.0);
        assert_eq!(
            body_emitter_at(at, None),
            Vec3::new(-3.0, 7.0, 2.0 + EMITTER_LIFT_NO_RECORD)
        );
        assert_eq!(
            body_emitter_at(at, Some(0.0)),
            at,
            "a height of 0 raises nothing: the 0.9 is only for no appearance"
        );
    }

    // 0x006AA684..0x006AA6AC: the main hand's place where the model holds one, else the body emitter's (already raised).
    #[test]
    fn the_weapon_emitter_is_the_main_hands_place_else_the_bodys() {
        let body = body_emitter_at(Vec3::new(1.0, 2.0, 0.0), Some(2.0));
        let hand = Vec3::new(1.5, 2.5, 1.2);
        assert_eq!(weapon_emitter_at(body, Some(hand)), hand);
        assert_eq!(weapon_emitter_at(body, None), Vec3::new(1.0, 2.0, 1.0));
    }

    // 0x006B6290's second switch: the weapon's sounds on +0x8D0, the bodyfall, the clip's own sound and the movement sounds
    // on +0x870.
    #[test]
    fn the_weapons_sounds_play_on_its_emitter_and_the_rest_on_the_bodys() {
        for id in [1, 3, 4, 5, 6, 7, 9, 10, 19, 21] {
            assert!(plays_on_weapon_emitter(id), "{id}");
        }
        for id in [14, 17, 18, 20, 28] {
            assert!(!plays_on_weapon_emitter(id), "{id}");
        }
    }

    // 0x006AA6D8..0x006AA729: the first update runs out the 0 of InitMembers; the draw sets 0.3 + 0.002 * (rand % 100), and
    // nothing is drawn until it runs out again.
    #[test]
    fn the_reverb_countdown_draws_only_when_it_runs_out() {
        let mut c = EmitterReverbCountdown::default();
        assert!(c.update(0.016, || 150));
        assert!((c.0 - 0.4).abs() < 1e-6, "{}", c.0);
        let mut drawn = false;
        assert!(!c.update(0.3, || {
            drawn = true;
            0
        }));
        assert!(!drawn);
        assert!(c.update(0.2, || 99));
        assert!((c.0 - 0.498).abs() < 1e-6, "{}", c.0);
    }

    // InitMembers 0x006B4070 leaves +0xA04 at 0: the first update with any time passed runs it out and draws.
    #[test]
    fn the_first_update_runs_out_the_countdown_init_members_leaves() {
        let mut c = EmitterReverbCountdown::default();
        assert_eq!(c.0, 0.0);
        assert!(c.update(0.001, || 0));
        assert!((f64::from(c.0) - REVERB_BASE_SECS).abs() < 1e-6);
        // With no time passed the 0 is not below 0, so nothing is drawn yet.
        let mut still = EmitterReverbCountdown::default();
        assert!(!still.update(0.0, || panic!("not drawn")));
    }

    // 0x006AA6FE..0x006AA729: rand() % 100 (0x006AA709) times 0.002 (0x00B0FC00) plus 0.3 (0x00B0FBF8): 0.3 to 0.498 s.
    #[test]
    fn the_countdown_is_drawn_from_rand_mod_100() {
        let drawn = |n: u32| {
            let mut c = EmitterReverbCountdown(-1.0);
            assert!(c.update(0.0, || n));
            f64::from(c.0)
        };
        let secs = |n: u32| f64::from(n % REVERB_DRAWS) * REVERB_STEP_SECS + REVERB_BASE_SECS;
        for n in [0, 1, 50, 99, 100, 199, 0x7FFF] {
            assert!((drawn(n) - secs(n)).abs() < 1e-6, "{n}");
        }
        assert!((drawn(100) - 0.3).abs() < 1e-6, "100 wraps to 0");
        assert!((drawn(99) - 0.498).abs() < 1e-6);
    }

    // 0x006AA6F5: 0 is not below 0, so a countdown at exactly 0 waits for the next update.
    #[test]
    fn a_countdown_at_nought_is_not_run_out() {
        let mut c = EmitterReverbCountdown(0.5);
        assert!(!c.update(0.5, || 0));
        assert!(c.update(0.001, || 0));
        assert!((c.0 - 0.3).abs() < 1e-6);
    }

    // 0x006AA733 and 0x006AA74C: no area, or the controlled creature, takes no preset.
    #[test]
    fn only_a_creature_in_an_area_and_not_controlled_takes_the_preset() {
        assert!(emitters_take_reverb(true, false));
        assert!(!emitters_take_reverb(true, true));
        assert!(!emitters_take_reverb(false, false));
    }
}
